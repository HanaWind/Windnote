//! QQ's provider views already share a persistent WebView2 profile. Let the
//! browser decide which responses may be cached and when to revalidate them.
//! Windnote only measures file lengths and requests profile-scoped eviction.
use crate::library::Result;
use tauri::AppHandle;

const UNAVAILABLE: &str = "cacheUnavailable";

#[tauri::command]
pub async fn qq_cache_size(app: AppHandle) -> Result<u64> {
    #[cfg(windows)]
    return disk::size(&disk::directory(&app)?).await;
    #[cfg(not(windows))]
    {
        let _ = app;
        Err(UNAVAILABLE.into())
    }
}

#[tauri::command]
pub async fn qq_clear_cache(app: AppHandle) -> Result<u64> {
    #[cfg(windows)]
    return disk::clear(&app).await;
    #[cfg(not(windows))]
    {
        let _ = app;
        Err(UNAVAILABLE.into())
    }
}

#[cfg(windows)]
mod disk {
    use super::*;
    use crate::qq::{Service, session};
    use std::{
        fs,
        io::ErrorKind,
        os::windows::fs::MetadataExt,
        path::{Path, PathBuf},
        time::Duration,
    };
    use tauri::{
        LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl,
        webview::{NewWindowResponse, PermissionResponse, WebviewBuilder},
    };
    use tokio::sync::{MutexGuard, oneshot};
    use webview2_com::{
        ClearBrowsingDataCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, ICoreWebView2, ICoreWebView2_13,
            ICoreWebView2Profile2,
        },
        take_pwstr,
    };
    use windows::core::{Interface, PWSTR};
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    const BUSY: &str = "cacheBusy";

    pub(super) fn directory(app: &AppHandle) -> Result<PathBuf> {
        session::profile_dir(app).map_err(|_| UNAVAILABLE.into())
    }

    // The Windnote UI has a separate named profile in this same data folder.
    // Never walk EBWebView itself, nor any sibling (cookies, IndexedDB, etc).
    fn profile(dir: &Path) -> PathBuf {
        dir.join("EBWebView").join("Default")
    }

    fn measure(dir: &Path) -> Result<u64> {
        let cache = profile(dir).join("Cache");
        let app_dir = dir.parent().ok_or(UNAVAILABLE)?;
        for path in [app_dir, dir, &dir.join("EBWebView"), &profile(dir), &cache] {
            match fs::symlink_metadata(path) {
                Ok(m) if m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {}
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
                _ => return Err(UNAVAILABLE.into()),
            }
        }
        let mut dirs = vec![cache];
        let mut bytes = 0u64;
        while let Some(folder) = dirs.pop() {
            let entries = match fs::read_dir(folder) {
                Ok(entries) => entries,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(_) => return Err(UNAVAILABLE.into()),
            };
            for entry in entries {
                let entry = entry.map_err(|_| UNAVAILABLE)?;
                // DirEntry::metadata does not follow links. Chromium may evict
                // a file in the middle of a read-only size query.
                let meta = match entry.metadata() {
                    Ok(meta) => meta,
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    Err(_) => return Err(UNAVAILABLE.into()),
                };
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(UNAVAILABLE.into());
                }
                if meta.is_dir() {
                    dirs.push(entry.path());
                } else if meta.is_file() {
                    bytes = bytes.saturating_add(meta.len());
                }
            }
        }
        Ok(bytes)
    }

    pub(super) async fn size(dir: &Path) -> Result<u64> {
        let dir = dir.to_owned();
        tauri::async_runtime::spawn_blocking(move || measure(&dir))
            .await
            .map_err(|_| UNAVAILABLE)?
    }

    fn reserve(service: &Service) -> Result<Vec<MutexGuard<'_, ()>>> {
        // Never stop a player or cancel a running query for maintenance.
        [
            &service.auth,
            &service.profile.owner,
            &service.catalog.owner,
            &service.download_lock,
            &service.exports.owner,
            &service.playback,
        ]
        .into_iter()
        .map(|lock| lock.try_lock().map_err(|_| BUSY.to_string()))
        .collect()
    }

    fn begin_clear(
        browser: &ICoreWebView2,
        dir: &Path,
        done: impl FnOnce(bool) + 'static,
    ) -> windows::core::Result<()> {
        // SAFETY: called on the controller's UI apartment. WebView2 returns
        // its own profile path as a CoTaskMem-allocated string.
        unsafe {
            let active = browser.cast::<ICoreWebView2_13>()?.Profile()?;
            let mut path = PWSTR::null();
            active.ProfilePath(&mut path)?;
            // A runtime override or an unexpected browser layout must never
            // cause eviction of an unrelated profile.
            if Path::new(&take_pwstr(path)) != profile(dir) {
                return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
            }
            let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |status| {
                done(status.is_ok());
                Ok(())
            }));
            active
                .cast::<ICoreWebView2Profile2>()?
                .ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, &handler)
        }
    }

    struct Temporary(Webview);
    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = self.0.close();
        }
    }

    pub(super) async fn clear(app: &AppHandle) -> Result<u64> {
        let service = app.state::<Service>();
        let _leases = reserve(&service)?;
        // Login can still be visible between two QR status polls.
        if app.webviews().keys().any(|label| label.starts_with("qq-")) {
            return Err(BUSY.into());
        }
        let dir = directory(app)?;
        if size(&dir).await? == 0 {
            return Ok(0);
        }
        // A temporary blank child uses the provider's default profile without
        // navigating to QQ or keeping a spare renderer alive after cleanup.
        let blank = WebviewUrl::External("about:blank".parse().map_err(|_| UNAVAILABLE)?);
        let builder = WebviewBuilder::new("qq-cache", blank)
            .data_directory(dir.clone())
            .focused(false)
            .devtools(false)
            .disable_drag_drop_handler()
            .on_navigation(|url| url.as_str() == "about:blank")
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_permission_request(|_, _| PermissionResponse::Deny)
            .on_download(|_, _| false);
        let view = Temporary(
            app.get_window("main")
                .ok_or(UNAVAILABLE)?
                .add_child(
                    builder,
                    LogicalPosition::new(-10., -10.),
                    LogicalSize::new(1., 1.),
                )
                .map_err(|_| UNAVAILABLE)?,
        );
        view.0.hide().map_err(|_| UNAVAILABLE)?;
        let (tx, rx) = oneshot::channel();
        let expected = dir.clone();
        view.0
            .with_webview(move |wv| {
                // SAFETY: Tauri runs this callback on the owning WebView2 thread.
                // Any setup failure drops the sender and fails the command.
                if let Ok(browser) = unsafe { wv.controller().CoreWebView2() } {
                    let _ = begin_clear(&browser, &expected, move |ok| {
                        let _ = tx.send(ok);
                    });
                }
            })
            .map_err(|_| UNAVAILABLE)?;
        if !matches!(
            tokio::time::timeout(Duration::from_secs(20), rx).await,
            Ok(Ok(true))
        ) {
            return Err(UNAVAILABLE.into());
        }
        drop(view);
        // The runtime can retain an empty index. Report observed bytes.
        size(&dir).await
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct Sandbox(PathBuf);
        impl Sandbox {
            fn new() -> Self {
                let root =
                    std::env::temp_dir().join(format!("windnote-cache-test-{}", fastrand::u64(..)));
                fs::create_dir(&root).unwrap();
                Self(root)
            }
        }
        impl Drop for Sandbox {
            fn drop(&mut self) {
                // A WebView2 process can briefly retain files after Close.
                let root = self.0.canonicalize().unwrap();
                assert_eq!(
                    root.parent(),
                    Some(std::env::temp_dir().canonicalize().unwrap().as_path())
                );
                assert_eq!(root.file_name(), self.0.file_name());
                for _ in 0..40 {
                    if fs::remove_dir_all(&root).is_ok() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                assert!(!root.exists());
            }
        }

        #[test]
        fn sizes_only_http_cache_in_the_provider_profile() {
            let sandbox = Sandbox::new();
            let root = sandbox.0.join("TencentWeb");
            assert_eq!(measure(&root).unwrap(), 0);
            let data = profile(&root).join("Cache").join("Cache_Data");
            fs::create_dir_all(&data).unwrap();
            fs::write(data.join("item"), [0u8; 17]).unwrap();
            fs::write(data.parent().unwrap().join("index"), [0u8; 3]).unwrap();
            for path in [
                profile(&root).join("Network"),
                profile(&root).join("Code Cache"),
                root.join("EBWebView")
                    .join("WindnoteDesktop1")
                    .join("Cache"),
            ] {
                fs::create_dir_all(&path).unwrap();
                fs::write(path.join("unrelated"), [0u8; 90]).unwrap();
            }
            assert_eq!(measure(&root).unwrap(), 20);
        }

        #[test]
        fn active_player_or_data_operation_prevents_eviction() {
            let service = Service::new().unwrap();
            for lock in [
                &service.auth,
                &service.profile.owner,
                &service.catalog.owner,
                &service.download_lock,
                &service.exports.owner,
                &service.playback,
            ] {
                let guard = lock.try_lock().unwrap();
                assert_eq!(reserve(&service).unwrap_err(), BUSY);
                drop(guard);
                assert!(reserve(&service).is_ok());
            }
        }

        #[test]
        #[ignore = "requires the WebView2 runtime and a Windows desktop"]
        fn validates_profile_before_blank_webview_eviction() {
            use std::{
                ptr::{null, null_mut},
                sync::mpsc,
            };
            use webview2_com::{
                CreateCoreWebView2ControllerCompletedHandler as Controller,
                CreateCoreWebView2EnvironmentCompletedHandler as Environment,
                Microsoft::Web::WebView2::Win32::CreateCoreWebView2EnvironmentWithOptions,
                wait_with_pump,
            };
            use windows::{
                Win32::{
                    Foundation::HWND,
                    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
                },
                core::{HSTRING, PCWSTR},
            };
            use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};
            let sandbox = Sandbox::new();
            let dir = sandbox.0.join("TencentWeb");
            // SAFETY: private blank WebView, no navigation or production state.
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
                let raw = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                );
                assert!(!raw.is_null());
                let (tx, rx) = mpsc::channel();
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    &HSTRING::from(dir.as_os_str()),
                    None,
                    &Environment::create(Box::new(move |_, env| {
                        let _ = tx.send(env);
                        Ok(())
                    })),
                )
                .unwrap();
                let env = wait_with_pump(rx).unwrap().unwrap();
                let (tx, rx) = mpsc::channel();
                env.CreateCoreWebView2Controller(
                    HWND(raw),
                    &Controller::create(Box::new(move |_, ctrl| {
                        let _ = tx.send(ctrl);
                        Ok(())
                    })),
                )
                .unwrap();
                let ctrl = wait_with_pump(rx).unwrap().unwrap();
                let browser = ctrl.CoreWebView2().unwrap();
                assert!(begin_clear(&browser, &sandbox.0, |_| {}).is_err());
                let (tx, rx) = mpsc::channel();
                begin_clear(&browser, &dir, move |ok| {
                    let _ = tx.send(ok);
                })
                .unwrap();
                assert!(wait_with_pump(rx).unwrap());
                assert!(profile(&dir).join("Cache").is_dir());
                drop(browser);
                ctrl.Close().unwrap();
                drop(ctrl);
                drop(env);
                DestroyWindow(raw);
                CoUninitialize();
            }
        }
    }
}
