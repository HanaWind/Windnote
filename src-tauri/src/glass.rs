//! Frosted glass is clipped to a rounded visual behind WebView2. Do not attach
//! a whole-window Acrylic or Blur effect: those paint the transparent corners
//! and can strobe while a layered Win32 window is being dragged.
use crate::preferences::Motion;
use std::cell::RefCell;
use windows::{
    System::{DispatcherQueue, DispatcherQueueController},
    UI::Composition::{
        CompositionEffectBrush, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
        },
    },
    core::{Interface, Result, h},
};
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, IsIconic, IsZoomed, SIZE_MINIMIZED, SWP_NOSIZE, WINDOWPOS, WM_NCDESTROY,
            WM_SHOWWINDOW, WM_SIZE, WM_WINDOWPOSCHANGING,
        },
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
    root: ContainerVisual,
    visual: SpriteVisual,
    applied: Option<(u8, u32)>,
    blur: Option<CompositionEffectBrush>,
    amount: u8,
    compositor: Compositor,
}

// Describe a Direct2D effect to the Windows compositor through its WinRT
// interface. Only the standard deviation changes; Windows keeps the compiled
// effect graph, backdrop and rounded clip for the lifetime of this material.
mod gaussian {
    use windows::{
        Foundation::{IPropertyValue, PropertyValue},
        Graphics::Effects::{
            IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource,
            IGraphicsEffectSource_Impl,
        },
        UI::Composition::{
            CompositionBackdropBrush, CompositionEffectBrush, CompositionEffectSourceParameter,
            Compositor,
        },
        Win32::{
            Foundation::{E_INVALIDARG, E_NOTIMPL},
            Graphics::Direct2D::{
                CLSID_D2D1GaussianBlur, Common::D2D1_BORDER_MODE_HARD,
                D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
            },
            System::WinRT::Graphics::Direct2D::{
                GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
                IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
            },
        },
        core::{GUID, HSTRING, Interface, PCWSTR, Result, h, implement},
    };
    use windows_collections::IIterable;

    #[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
    struct GaussianBlur(IGraphicsEffectSource);

    impl IGraphicsEffectSource_Impl for GaussianBlur_Impl {}

    impl IGraphicsEffect_Impl for GaussianBlur_Impl {
        fn Name(&self) -> Result<HSTRING> {
            Ok(h!("Frost").clone())
        }
        fn SetName(&self, _: &HSTRING) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
    }

    impl IGraphicsEffectD2D1Interop_Impl for GaussianBlur_Impl {
        fn GetEffectId(&self) -> Result<GUID> {
            Ok(CLSID_D2D1GaussianBlur)
        }
        fn GetNamedPropertyMapping(
            &self,
            name: &PCWSTR,
            index: *mut u32,
            mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
        ) -> Result<()> {
            if name.is_null() || index.is_null() || mapping.is_null() {
                return Err(E_INVALIDARG.into());
            }
            // SAFETY: the compositor passes a terminated property name and
            // two writable result slots for this synchronous COM call.
            unsafe {
                if name.as_wide() != windows::core::w!("Sigma").as_wide() {
                    return Err(E_INVALIDARG.into());
                }
                *index = 0;
                *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            }
            Ok(())
        }
        fn GetPropertyCount(&self) -> Result<u32> {
            Ok(3)
        }
        fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
            // D2D1_GAUSSIANBLUR_PROP order. Hard borders sample edge pixels
            // rather than pulling transparency into the mini player's rim.
            match index {
                0 => PropertyValue::CreateSingle(1.)?,
                1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?,
                2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?,
                _ => return Err(E_INVALIDARG.into()),
            }
            .cast()
        }
        fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
            if index != 0 {
                return Err(E_INVALIDARG.into());
            }
            Ok(self.0.clone())
        }
        fn GetSourceCount(&self) -> Result<u32> {
            Ok(1)
        }
    }

    pub fn create(
        compositor: &Compositor,
        desktop: &CompositionBackdropBrush,
    ) -> Result<CompositionEffectBrush> {
        let source = CompositionEffectSourceParameter::Create(h!("Desktop"))?;
        let graph: IGraphicsEffect = GaussianBlur(source.cast()?).into();
        let props: IIterable<HSTRING> = vec![h!("Frost.Sigma").clone()].into();
        let factory = compositor.CreateEffectFactoryWithProperties(&graph, &props)?;
        let brush = factory.CreateBrush()?;
        brush.SetSourceParameter(h!("Desktop"), desktop)?;
        Ok(brush)
    }
}

fn sigma(amount: u8, density: f32) -> f32 {
    (amount.min(100) as f32 * 0.36 * density).min(96.)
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

// Keep the system's taskbar and maximize animations in both materials. The
// window manager honours the user's OS animation preference and monitor DPI.
pub fn transitions(window: &tauri::Window, motion: Motion) {
    let Ok(hwnd) = window.hwnd() else { return };
    let disabled = i32::from(matches!(motion, Motion::Off));
    // SAFETY: DWM reads this BOOL synchronously on the live main HWND.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd.0,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&disabled as *const i32).cast(),
            4,
        );
    }
}

impl Glass {
    fn create(window: HWND) -> Result<Self> {
        dispatcher()?;
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY: the target is owned by the same STA as our top-level HWND.
        // false puts this visual below all WebView2 child windows.
        let target = unsafe { interop.CreateDesktopWindowTarget(window, false) }?;
        let root = compositor.CreateContainerVisual()?;
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        root.SetClip(&compositor.CreateGeometricClipWithGeometry(&geometry)?)?;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2::new(1., 1.))?;
        root.Children()?.InsertAtTop(&visual)?;
        let source = compositor.CreateHostBackdropBrush()?;
        let blur = gaussian::create(&compositor, &source).ok();
        if let Some(effect) = &blur {
            visual.SetBrush(effect)?;
        } else {
            // Not all drivers support the effect graph. Keep the clipped
            // backdrop and translucent UI instead of a square window effect.
            visual.SetBrush(&source)?;
        }
        target.SetRoot(&root)?;
        let glass = Self {
            window,
            target,
            geometry,
            root,
            visual,
            applied: None,
            blur,
            amount: 0,
            compositor,
        };
        // SAFETY: owned by this UI thread; the subclass holds no Rust pointer.
        unsafe { SetWindowSubclass(window.0, Some(visibility), 0, 0) };
        Ok(glass)
    }

    fn update(&mut self) -> Result<()> {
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
        if self.applied != Some((self.amount, dpi)) {
            if let Some(blur) = &self.blur {
                blur.Properties()?
                    .InsertScalar(h!("Frost.Sigma"), sigma(self.amount, density))?;
            }
            self.visual.SetOpacity((self.amount as f32 / 16.).min(1.))?;
            self.applied = Some((self.amount, dpi));
        }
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
        self.root.SetSize(size)?;
        Ok(())
    }
}
impl Drop for Glass {
    fn drop(&mut self) {
        // SAFETY: idempotent if the window already received WM_NCDESTROY.
        unsafe { RemoveWindowSubclass(self.window.0, Some(visibility), 0) };
        let _ = self.root.SetIsVisible(false);
        let _ = self.target.Close();
        let _ = backdrop(self.window, false);
    }
}

fn with_glass(action: impl FnOnce(&mut Glass) -> Result<()>) {
    SURFACE.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut()
            && let Some(glass) = guard.as_mut()
        {
            let _ = action(glass);
        }
    });
}

// WebView visibilitychange arrives too late and may itself be throttled while
// hidden. Observe native transitions without rebuilding the brush on drag.
unsafe extern "system" fn visibility(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // Keep a single live backdrop, without a colour cover or a delayed
    // fade on restore. Grow the clip before DWM presents the first larger
    // frame. WM_SIZE commits the final client size and corner radius.
    // SAFETY: WM_WINDOWPOSCHANGING supplies a valid WINDOWPOS for this call.
    unsafe {
        if msg == WM_WINDOWPOSCHANGING && lp != 0 {
            let pos = &*(lp as *const WINDOWPOS);
            if pos.flags & SWP_NOSIZE == 0 && pos.cx > 0 && pos.cy > 0 && IsIconic(hwnd) == 0 {
                with_glass(|glass| {
                    let old = glass.root.Size()?;
                    let size = Vector2::new(old.X.max(pos.cx as f32), old.Y.max(pos.cy as f32));
                    if size != old {
                        glass.geometry.SetSize(size)?;
                        glass.root.SetSize(size)?;
                        let _ = glass.compositor.RequestCommitAsync();
                    }
                    Ok(())
                });
            }
        }
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(visibility), id);
        }
        if (msg == WM_SIZE && wp as u32 != SIZE_MINIMIZED) || (msg == WM_SHOWWINDOW && wp != 0) {
            with_glass(|glass| {
                glass.update()?;
                let _ = glass.compositor.RequestCommitAsync();
                Ok(())
            });
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

pub fn resize() {
    with_glass(|glass| glass.update());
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
        if let Some(surface) = glass.as_mut() {
            surface.amount = amount;
            surface.update()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blur_tracks_density_without_saturating_early() {
        for dpi in [1., 1.25, 1.5, 2.] {
            assert_eq!(sigma(0, dpi), 0.);
            assert!(sigma(100, dpi) > sigma(90, dpi));
            assert_eq!(sigma(50, dpi), 18. * dpi);
        }
        assert_eq!(sigma(100, 4.), 96.);
    }

    #[test]
    #[ignore = "requires a Windows desktop with composition enabled"]
    fn host_brush_accepts_dynamic_gaussian_radius_and_restores_both_sizes() -> Result<()> {
        use std::ptr::{null, null_mut};
        use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
        use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

        // SAFETY: this test owns a private off-screen, non-activating Win32
        // tool window and apartment. It never creates a WebView or app profile.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let raw = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                null(),
                WS_POPUP,
                -30000,
                -30000,
                460,
                84,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!raw.is_null());
        let result = (|| {
            let hwnd = windows::Win32::Foundation::HWND(raw);
            backdrop(hwnd, true)?;
            let mut surface = Glass::create(hwnd)?;
            let props = surface.blur.as_ref().unwrap().Properties()?;
            let key = h!("Frost.Sigma");
            for amount in [1, 30, 75, 100] {
                let radius = sigma(amount, 1.25);
                props.InsertScalar(key, radius)?;
                let mut actual = 0.;
                props.TryGetScalar(key, &mut actual)?;
                assert_eq!(actual, radius);
            }
            surface.amount = 58;
            let original = surface.blur.clone().unwrap();
            surface.update()?;
            SURFACE.with_borrow_mut(|slot| *slot = Some(surface));
            // SAFETY: all messages are sent to this test's own UI thread.
            unsafe {
                for (width, height) in [(460, 84), (1140, 740)] {
                    SetWindowPos(
                        raw,
                        null_mut(),
                        0,
                        0,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
                    );
                    ShowWindow(raw, SW_SHOWNOACTIVATE);
                    // Simulate returning from a maximized window without
                    // moving this off-screen test window onto the desktop.
                    SendMessageW(raw, WM_SIZE, SIZE_RESTORED as usize, 0);
                    SURFACE.with_borrow(|slot| {
                        let glass = slot.as_ref().unwrap();
                        assert_eq!(glass.visual.Opacity().unwrap(), 1.);
                        assert!(glass.blur.is_some());
                    });
                    for action in [SW_SHOWMINNOACTIVE, SW_HIDE] {
                        ShowWindow(raw, action);
                        SURFACE.with_borrow(|slot| {
                            let glass = slot.as_ref().unwrap();
                            assert_eq!(glass.visual.Opacity().unwrap(), 1.);
                            assert_eq!(glass.blur.as_ref(), Some(&original));
                        });
                        ShowWindow(raw, SW_SHOWNOACTIVATE);
                        SURFACE.with_borrow(|slot| {
                            let glass = slot.as_ref().unwrap();
                            assert_eq!(glass.blur.as_ref(), Some(&original));
                            assert_eq!(glass.visual.Opacity().unwrap(), 1.);
                            assert_eq!(
                                glass.root.Size().unwrap(),
                                Vector2::new(width as f32, height as f32)
                            );
                            assert!(glass.blur.is_some());
                        });
                    }
                }
            }
            Ok(())
        })();
        shutdown();
        // SAFETY: destroy the private test window and balance RoInitialize.
        unsafe {
            DestroyWindow(raw);
            RoUninitialize();
        }
        result
    }
}
