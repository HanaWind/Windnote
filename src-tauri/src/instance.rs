//! One player per Windows session and app identifier. A second launch hands
//! foreground permission back to the existing UI, even while it is in the tray.
use std::{
    cell::RefCell,
    io,
    ptr::null,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
        },
        System::Threading::CreateMutexW,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW,
                RegisterWindowMessageW, WM_NCDESTROY,
            },
        },
    },
    core::w,
};

pub struct Primary(HANDLE);

impl Drop for Primary {
    fn drop(&mut self) {
        // SAFETY: this guard owns exactly one successful CreateMutexW handle.
        unsafe { CloseHandle(self.0) };
    }
}

pub fn class(identifier: &str) -> String {
    format!("{identifier}.WindnoteMain")
}

fn wake_message() -> io::Result<u32> {
    // SAFETY: fixed, terminated name. No cross-process pointers or parameters.
    let msg = unsafe { RegisterWindowMessageW(w!("Windnote.ShowMainWindow")) };
    if msg == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(msg)
}

pub fn acquire(identifier: &str) -> io::Result<Option<Primary>> {
    let class = class(identifier);
    let name: Vec<_> = format!("Local\\{class}\0").encode_utf16().collect();
    let window: Vec<_> = class.encode_utf16().chain([0]).collect();
    let message = wake_message()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // SAFETY: names live for this entire call. Existence, not ownership
        // of the mutex, elects the primary before any WebView initialization.
        unsafe {
            let handle = CreateMutexW(null(), 0, name.as_ptr());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Ok(Some(Primary(handle)));
            }
            CloseHandle(handle);
            let hwnd = FindWindowW(window.as_ptr(), null());
            if !hwnd.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != 0 {
                    AllowSetForegroundWindow(pid);
                    if PostMessageW(hwnd, message, 0, 0) != 0 {
                        return Ok(None);
                    }
                }
            }
        }
        // Only a simultaneous launch or shutdown normally needs a retry.
        // Never start another player against a still-locked profile.
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

thread_local! {
    static ACTIVATE: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

pub fn listen(hwnd: HWND, activate: impl Fn() + 'static) -> io::Result<()> {
    let id = wake_message()? as usize;
    // SAFETY: installed on the main window's UI thread just after creation.
    if unsafe { SetWindowSubclass(hwnd, Some(receiver), id, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    ACTIVATE.with_borrow_mut(|slot| *slot = Some(Rc::new(activate)));
    Ok(())
}

unsafe extern "system" fn receiver(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg as usize == id {
        // Showing the window may synchronously re-enter its message pump.
        if let Some(activate) = ACTIVATE.with_borrow(Clone::clone) {
            activate();
        }
        return 0;
    }
    // SAFETY: forward the original message unchanged; detach exactly once.
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(receiver), id);
            ACTIVATE.with_borrow_mut(Option::take);
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};

    #[test]
    fn another_launch_signals_only_the_matching_hidden_window() {
        const PARENT: &str = "WINDNOTE_TEST_PARENT_PID";
        if let Ok(id) = std::env::var(PARENT) {
            let id = id.parse::<u32>().unwrap();
            assert!(
                acquire(&format!("windnote.instance.test.{id}"))
                    .unwrap()
                    .is_none()
            );
            return;
        }
        let profile = format!("windnote.instance.test.{}", std::process::id());
        let primary = acquire(&profile).unwrap().unwrap();
        let other = acquire(&format!("{profile}.other")).unwrap().unwrap();
        let name: Vec<_> = class(&profile).encode_utf16().chain([0]).collect();
        // SAFETY: a private hidden window with no WebView, database or account.
        unsafe {
            let module = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: module,
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                name.as_ptr(),
                null(),
                WS_POPUP,
                -30000,
                -30000,
                20,
                20,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            assert!(!hwnd.is_null());
            listen(hwnd, move || {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            })
            .unwrap();
            assert_eq!(IsWindowVisible(hwnd), 0);
            // Run just this test in a separate process, never the player binary.
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "instance::tests::another_launch_signals_only_the_matching_hidden_window",
                ])
                .env(PARENT, std::process::id().to_string())
                .output()
                .unwrap();
            assert!(child.status.success(), "{child:?}");
            let id = wake_message().unwrap();
            let mut msg = MSG::default();
            assert_ne!(PeekMessageW(&mut msg, hwnd, id, id, PM_REMOVE), 0);
            assert_eq!(msg.message, id);
            DispatchMessageW(&msg);
            assert_ne!(IsWindowVisible(hwnd), 0);
            DestroyWindow(hwnd);
            assert!(ACTIVATE.with_borrow(Option::is_none));
            UnregisterClassW(name.as_ptr(), module);
        }
        drop(primary);
        assert!(acquire(&profile).unwrap().is_some());
        drop(other);
    }
}
