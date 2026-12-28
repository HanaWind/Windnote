#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
#[cfg(windows)]
mod glass;
#[cfg(windows)]
mod instance;
mod library;
mod player;
mod preferences;
mod qq;
#[cfg(windows)]
mod tray;

use library::Database;
use player::Player;
use tauri::{Emitter, Manager};

fn main() {
    let mut context = tauri::generate_context!();
    // Exclusivity must precede SQLite, the audio thread and the browser profile.
    #[cfg(windows)]
    let Some(_primary) =
        instance::acquire(&context.config().identifier).expect("无法初始化 Windnote 实例")
    else {
        return;
    };
    // Build the main view after opening SQLite, so upgrades can finish the
    // one-time migration from the original browser storage first.
    context.config_mut().app.windows[0].create = false;
    let commands: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        desktop::background,
        desktop::memory_idle,
        desktop::hide,
        preferences::preferences,
        preferences::configure,
        preferences::preview_blur,
        preferences::bookmarks,
        preferences::save_bookmarks,
        library::library,
        library::import_audio,
        library::cancel_scan,
        library::set_liked,
        library::cover,
        library::audio_info,
        library::reveal_file,
        library::lyrics,
        library::pin_song,
        library::create_playlist,
        library::delete_playlist,
        library::add_online_to_list,
        library::membership,
        player::player,
        qq::qq_query,
        qq::qq_sidebar_art,
        qq::cache::qq_cache_size,
        qq::cache::qq_clear_cache,
        qq::playback::qq_lyrics,
        qq::download::qq_download,
        qq::session::qq_login,
        qq::session::qq_login_status,
        qq::session::qq_close_login,
        qq::session::qq_resume,
        qq::session::qq_sync,
        qq::session::qq_logout,
    ];
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let path = dir.join("library.sqlite3");
            let existing = path.is_file();
            let db = Database::open(rusqlite::Connection::open(path)?)?;
            let migrate = existing && db.setting(preferences::BOOKMARKS).ok().flatten().is_none();
            app.manage(qq::Service::new()?);
            app.manage(library::Scanner::default());
            app.manage(Player::start(app.handle().clone(), db.clone()));
            app.manage(db);
            desktop::main_window(app, migrate)?;
            desktop::install(app);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            #[cfg(windows)]
            if matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. }) {
                glass::resize();
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && desktop::ensure_tray(window.app_handle())
                && desktop::hide(window.clone()).is_ok()
            {
                api.prevent_close();
                return;
            }
            // Destruction (explicit quit, or a missing system tray) ends the
            // provider windows too. Ordinary close requests only hide the UI.
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
                return;
            }
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                let folders: Vec<_> = paths.iter().filter(|p| p.is_dir()).cloned().collect();
                let app = window.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    let result = if folders.is_empty() {
                        Err("foldersOnly".to_string())
                    } else {
                        library::scan_folders(app.clone(), folders, false).await
                    };
                    let _ = app.emit_to(
                        tauri::EventTarget::webview("main"),
                        "import-finished",
                        result,
                    );
                });
            }
        })
        .invoke_handler(move |invoke| {
            // Provider views are untrusted, even if they navigate between pages.
            if invoke.message.webview_ref().label() != "main" {
                invoke.resolver.reject("Unavailable");
                return true;
            }
            commands(invoke)
        })
        .build(context)
        .expect("Windnote 无法启动")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                desktop::shutdown(app);
                app.state::<Player>().shutdown();
            }
        });
}
