//! Frosted glass is clipped to a rounded visual behind WebView2. Do not attach
//! a whole-window Acrylic or Blur effect: those paint the transparent corners
//! and can strobe while a layered Win32 window is being dragged.
use std::cell::RefCell;
use windows::{
    System::{DispatcherQueue, DispatcherQueueController},
    UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
        },
    },
    core::{Interface, Result},
};
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{GetClientRect, IsIconic, IsZoomed},
    },
};

thread_local! {
    static SURFACE: RefCell<Option<Glass>> = const {RefCell::new(None)};
    static QUEUE: RefCell<Option<DispatcherQueueController>> = const {RefCell::new(None)};
}

// Run only on the main Win32 thread. Reuse a queue created by the runtime.
fn dispatcher() -> Result<()> {
    if DispatcherQueue::GetForCurrentThread().is_ok() {
        return Ok(());
    }
    let options = DispatcherQueueOptions {
        dwSize: size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    };
    // SAFETY: Tauri owns the current STA thread and pumps its message loop.
    let controller = unsafe { CreateDispatcherQueueController(options) }?;
    QUEUE.with_borrow_mut(|q| *q = Some(controller));
    Ok(())
}

struct Glass {
    window: HWND,
    target: DesktopWindowTarget,
    geometry: CompositionRoundedRectangleGeometry,
    visual: SpriteVisual,
    _compositor: Compositor,
}

fn backdrop(window: HWND, on: bool) -> Result<()> {
    let value = i32::from(on);
    // SAFETY: window is the live main HWND, and DWM reads the BOOL synchronously.
    let hr = unsafe {
        DwmSetWindowAttribute(
            window.0,
            DWMWA_USE_HOSTBACKDROPBRUSH as u32,
            (&value as *const i32).cast(),
            4,
        )
    };
    windows::core::HRESULT(hr).ok()
}

impl Glass {
    fn create(window: HWND) -> Result<Self> {
        dispatcher()?;
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY: the target is owned by the same STA as our top-level HWND.
        // false puts this visual below all WebView2 child windows.
        let target = unsafe { interop.CreateDesktopWindowTarget(window, false) }?;
        let visual = compositor.CreateSpriteVisual()?;
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        visual.SetClip(&compositor.CreateGeometricClipWithGeometry(&geometry)?)?;
        visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        target.SetRoot(&visual)?;
        Ok(Self {
            window,
            target,
            geometry,
            visual,
            _compositor: compositor,
        })
    }
    fn update(&self) -> Result<()> {
        let handle = self.window.0;
        let mut rect = RECT::default();
        // SAFETY: read the client rect on the UI thread. Never resize a minimized target.
        let (dpi, maximized) = unsafe {
            if IsIconic(handle) != 0 || GetClientRect(handle, &mut rect) == 0 {
                return Ok(());
            }
            (GetDpiForWindow(handle).max(96), IsZoomed(handle) != 0)
        };
        let density = dpi as f32 / 96.;
        let radius = if maximized {
            0.
        } else if (rect.bottom as f32) < 150. * density {
            20. * density
        } else {
            18. * density
        };
        let size = Vector2::new(rect.right.max(1) as f32, rect.bottom.max(1) as f32);
        self.geometry
            .SetCornerRadius(Vector2::new(radius, radius))?;
        self.geometry.SetSize(size)?;
        self.visual.SetSize(size)?;
        Ok(())
    }
}
impl Drop for Glass {
    fn drop(&mut self) {
        let _ = self.visual.SetIsVisible(false);
        let _ = self.target.Close();
        let _ = backdrop(self.window, false);
    }
}

pub fn resize() {
    SURFACE.with(|slot| {
        if let Ok(guard) = slot.try_borrow()
            && let Some(glass) = guard.as_ref()
        {
            let _ = glass.update();
        }
    });
}

pub fn set(window: &tauri::Window, enabled: bool, amount: u8) {
    let Ok(hwnd) = window.hwnd() else { return };
    if !enabled || amount == 0 {
        SURFACE.with_borrow_mut(Option::take);
        return;
    }
    let result = SURFACE.with(|slot| -> Result<()> {
        let Ok(mut glass) = slot.try_borrow_mut() else {
            return Ok(());
        };
        if glass.is_none() {
            backdrop(hwnd, true)?;
            match Glass::create(hwnd) {
                Ok(surface) => *glass = Some(surface),
                Err(error) => {
                    let _ = backdrop(hwnd, false);
                    return Err(error);
                }
            }
        }
        if let Some(surface) = glass.as_ref() {
            surface.update()?;
            surface.visual.SetOpacity((amount as f32 / 85.).min(1.))?;
        }
        Ok(())
    });
    if result.is_err() {
        SURFACE.with_borrow_mut(Option::take);
        // Older Windows builds still get WebView transparency and local blur.
    }
}

pub fn shutdown() {
    SURFACE.with_borrow_mut(Option::take);
    if let Some(controller) = QUEUE.with_borrow_mut(Option::take) {
        let _ = controller.ShutdownQueueAsync();
    }
}
