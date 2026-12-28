//! A user-initiated, provider-owned browser export. No stream interception,
//! URL construction or file conversion. An absent web offer stays unavailable.
use super::{
    Service,
    session::{evaluate, profile_dir, url},
};
use crate::{
    library::{Database, Result},
    preferences::Quality,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, State, Url, Webview, WebviewUrl,
    webview::{DownloadEvent, NewWindowResponse, PermissionResponse, WebviewBuilder},
};
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};

const SCRIPT: &str = include_str!("download.js");
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Offer {
    ready: bool,
    login: bool,
    options: Vec<Quality>,
    opened: bool,
    submitted: bool,
    needs_confirmation: bool,
    client_only: bool,
}
struct Dialog(Webview);
impl Drop for Dialog {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

fn permitted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            host == "y.qq.com"
                || host.ends_with(".y.qq.com")
                || host.ends_with(".music.qq.com")
                || host.ends_with(".gtimg.cn")
        })
}

fn destination(folder: &Path, title: &str, suggested: &Path) -> Option<PathBuf> {
    if !folder.is_absolute() {
        return None;
    }
    let ext = suggested.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "mp3" | "m4a" | "ogg" | "flac" | "wav" | "aac") {
        return None;
    }
    let name: String = title
        .chars()
        .take(80)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_matches([' ', '.']);
    (0..100)
        .map(|i| {
            let suffix = if i == 0 {
                String::new()
            } else {
                format!(" ({i})")
            };
            folder.join(format!("Windnote - {name}{suffix}.{ext}"))
        })
        .find(|path| matches!(path.try_exists(), Ok(false)))
}

async fn offers(view: &Webview, mid: &str) -> Result<Vec<Quality>> {
    let start = Instant::now();
    let mut opened = None;
    while start.elapsed() < Duration::from_secs(10) {
        sleep(Duration::from_millis(200)).await;
        let op = if opened.is_some() { "list" } else { "open" };
        let Ok(check) = evaluate::<Offer>(view, SCRIPT, json!({"op":op,"mid":mid})).await else {
            continue;
        };
        if !check.ready {
            continue;
        }
        if check.login {
            return Err("qqSignIn".into());
        }
        if !check.options.is_empty() {
            return Ok(check.options);
        }
        if check.client_only && opened.is_none() {
            return Err("downloadClientOnly".into());
        }
        if check.opened {
            opened = Some(Instant::now());
        }
        if opened.is_some_and(|at| at.elapsed() > Duration::from_millis(1500))
            || start.elapsed() > Duration::from_secs(4)
        {
            return Ok(vec![]);
        }
    }
    Err("qqNetwork".into())
}

#[tauri::command]
pub async fn qq_download(
    app: AppHandle,
    service: State<'_, Service>,
    id: i64,
    quality: Option<Quality>,
) -> Result<Vec<Quality>> {
    if !service.account.load(Ordering::Acquire) {
        return Err("qqSignIn".into());
    }
    let song = if id < 0 {
        service.track(id)?
    } else {
        app.state::<Database>()
            .remote(id)?
            .ok_or("downloadUnavailable")?
    };
    song.validate()?;
    let _busy = service
        .download_lock
        .try_lock()
        .map_err(|_| "downloadBusy")?;
    service
        .exports
        .run(async {
            let folder = if quality.is_some() {
                let Some(dir) = rfd::AsyncFileDialog::new().pick_folder().await else {
                    return Err("downloadCancelled".into());
                };
                Some(dir.path().to_owned())
            } else {
                None
            };
            if !service.account.load(Ordering::Acquire) {
                return Err("qqSignIn".into());
            }
            let route = url(&format!("songDetail/{}", song.mid))?;
            let expected = route.path().to_string();
            let permit = Arc::new(Mutex::new(None::<PathBuf>));
            let guard = permit.clone();
            let (tx, mut rx) = mpsc::channel(2);
            let name = format!("{} - {}", song.title, song.artist);
            let builder = WebviewBuilder::new("qq-export", WebviewUrl::External(route))
                .data_directory(profile_dir(&app)?)
                .focused(false)
                .devtools(false)
                .disable_drag_drop_handler()
                .on_navigation(move |u| {
                    super::session::allowed(u) && u.path().trim_end_matches('/') == expected
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_permission_request(|_, _| PermissionResponse::Deny)
                .on_download(move |_, event| match event {
                    DownloadEvent::Requested {
                        url,
                        destination: dest,
                        ..
                    } => {
                        if !permitted(&url) {
                            return false;
                        }
                        let Some(folder) = guard.lock().ok().and_then(|mut g| g.take()) else {
                            return false;
                        };
                        if let Some(path) = destination(&folder, &name, dest) {
                            *dest = path;
                            let _ = tx.try_send(None);
                            true
                        } else {
                            let _ = tx.try_send(Some(false));
                            false
                        }
                    }
                    DownloadEvent::Finished { success, .. } => {
                        let _ = tx.try_send(Some(success));
                        true
                    }
                    _ => false,
                });
            let win = app.get_window("main").ok_or("qqUnavailable")?;
            let view = Dialog(
                win.add_child(
                    builder,
                    LogicalPosition::new(-2000., -1500.),
                    LogicalSize::new(1280., 800.),
                )
                .map_err(|_| "qqUnavailable")?,
            );
            view.0.hide().map_err(|_| "qqUnavailable")?;
            super::session::suppress_art(&view.0);
            crate::desktop::webview_memory(&view.0, true);
            let options = offers(&view.0, &song.mid).await?;
            let Some(quality) = quality else {
                return Ok(options);
            };
            if !options.contains(&quality) {
                return Err("downloadUnavailable".into());
            }
            *permit.lock().map_err(|_| "downloadUnavailable")? = folder;
            let confirm: Offer = evaluate(
                &view.0,
                SCRIPT,
                json!({"op":"save","quality":quality,"mid":song.mid}),
            )
            .await?;
            if !confirm.submitted {
                return Err("downloadUnavailable".into());
            }
            // Radios sometimes initiate an export immediately. Only try a
            // separate confirmation if no download has taken the permit.
            if confirm.needs_confirmation {
                for _ in 0..6 {
                    sleep(Duration::from_millis(150)).await;
                    if permit.lock().map_err(|_| "downloadUnavailable")?.is_none() {
                        break;
                    }
                    let step: Offer = evaluate(
                        &view.0,
                        SCRIPT,
                        json!({"op":"confirm","quality":quality,"mid":song.mid}),
                    )
                    .await?;
                    if step.submitted || step.login {
                        break;
                    }
                }
            }
            match timeout(Duration::from_secs(9), rx.recv()).await {
                Ok(Some(None)) => (),
                _ => return Err("downloadUnavailable".into()),
            }
            match timeout(Duration::from_secs(300), rx.recv()).await {
                Ok(Some(Some(true))) => Ok(vec![quality]),
                _ => Err("downloadFailed".into()),
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_only_accepts_explicit_download_hosts_and_audio_filenames() {
        assert!(permitted(&Url::parse("https://y.qq.com/download").unwrap()));
        for value in [
            "https://y.qq.com.example.org/a",
            "https://foo@y.qq.com/d",
            "file:///C:/test",
            "http://y.qq.com/d",
        ] {
            assert!(!permitted(&Url::parse(value).unwrap()));
        }
        let dir = std::env::temp_dir();
        for name in ["bad.mp3.exe", "file.qmc", "file.bat", "bare"] {
            assert!(destination(&dir, "x", Path::new(name)).is_none());
        }
        let file = destination(&dir, "../a:b", Path::new("ok.flac")).unwrap();
        assert_eq!(file.parent(), Some(dir.as_path()));
        assert_eq!(file.extension().unwrap(), "flac");
    }
}
