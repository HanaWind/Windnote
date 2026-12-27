use crate::player::{Action, Player};
use tauri::{
    App, AppHandle, Manager,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

pub fn main_window(app: &App, migrate: bool) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    let builder = tauri::WebviewWindowBuilder::from_config(app, config)?;
    #[cfg(windows)]
    let builder = if !migrate
        && tauri::webview_version()
            .ok()
            .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
            .is_some_and(|v| v >= 101)
    {
        // Preserve Tencent's existing default WebView2 profile. The local UI
        // runs in an isolated named profile sharing only the browser runtime.
        builder
            .data_directory(app.path().app_local_data_dir()?.join("TencentWeb"))
            .profile_identifier(*b"WindnoteDesktop1")
    } else {
        builder
    };
    builder.build()?;
    Ok(())
}

pub(crate) fn show(app: &AppHandle) {
    if let Some(window) = app.get_window("main") {
        set_background(&window, false);
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[derive(Default)]
pub(crate) struct Transport {
    pub(crate) enabled: std::sync::atomic::AtomicBool,
    pub(crate) playing: std::sync::atomic::AtomicBool,
}
fn tray(app: &App) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon() else {
        return Ok(());
    };
    app.manage(Transport::default());
    let builder = TrayIconBuilder::with_id("windnote")
        .icon(icon.clone())
        .tooltip("Windnote")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
            else {
                return;
            };
            let app = tray.app_handle();
            match button {
                MouseButton::Left => show(app),
                #[cfg(windows)]
                MouseButton::Right => {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || crate::tray::popup(&handle));
                }
                _ => (),
            }
        });
    #[cfg(not(windows))]
    let builder = builder
        .menu(
            &tauri::menu::MenuBuilder::new(app)
                .text("previous", "Previous")
                .text("toggle", "Play / Pause")
                .text("next", "Next")
                .separator()
                .text("quit", "Quit")
                .build()?,
        )
        .on_menu_event(|app, event| {
            let action = match event.id().as_ref() {
                "previous" => Action::Previous,
                "toggle" => Action::Toggle,
                "next" => Action::Next,
                "quit" => return app.exit(0),
                _ => return,
            };
            let _ = app.state::<Player>().dispatch(action);
        });
    builder.build(app)?;
    Ok(())
}

#[tauri::command]
pub fn hide(window: tauri::Window) -> Result<(), String> {
    window.hide().map_err(|_| "failure".to_string())?;
    set_background(&window, true);
    Ok(())
}

#[tauri::command]
pub fn background(window: tauri::Window, hidden: bool) {
    set_background(&window, hidden);
}

fn set_background(window: &tauri::Window, hidden: bool) {
    let _ = window
        .state::<Player>()
        .dispatch(Action::Background { hidden });
    memory_target(window, hidden);
}

#[tauri::command]
pub fn memory_idle(window: tauri::Window, idle: bool) {
    memory_target(&window, idle);
}

fn memory_target(window: &tauri::Window, hidden: bool) {
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL, ICoreWebView2_19,
        };
        use windows::core::Interface;
        let Some(main) = window.get_webview("main") else {
            return;
        };
        let _ = main.with_webview(move |webview| {
            // SAFETY: Tauri runs this closure on the WebView's UI thread. The controller
            // is live here. Older WebView2 builds simply skip this optional hint.
            unsafe {
                if let Ok(view) = webview.controller().CoreWebView2()
                    && let Ok(v19) = view.cast::<ICoreWebView2_19>()
                {
                    let _ = v19.SetMemoryUsageTargetLevel(if hidden { LOW } else { NORMAL });
                }
            }
        });
    }
}

pub fn install(app: &App) {
    if let Err(err) = tray(app) {
        eprintln!("托盘不可用：{err}");
    }
    #[cfg(windows)]
    if let Some(window) = app.get_window("main") {
        crate::tray::frameless(&window);
        let prefs = crate::preferences::Preferences::read(&app.state::<crate::library::Database>());
        crate::glass::set(&window, prefs.glass, prefs.blur);
    }
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window("main") {
        match media::Controls::new(&window, app.state::<Player>().inner().clone()) {
            Ok(session) => {
                app.manage(session);
            }
            Err(e) => eprintln!("系统媒体控件不可用：{e}"),
        }
    }
}

pub fn update(app: &AppHandle, track: Option<(String, String)>, playing: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(state) = handle.try_state::<Transport>() {
            use std::sync::atomic::Ordering::Release;
            state.enabled.store(track.is_some(), Release);
            state.playing.store(playing, Release);
            #[cfg(windows)]
            crate::tray::refresh();
        }
        if let Some(tray) = handle.tray_by_id("windnote") {
            let name = track
                .as_ref()
                .map(|(title, artist)| format!("{title} · {artist}"))
                .unwrap_or_else(|| "Windnote".into());
            let _ = tray.set_tooltip(Some(name.chars().take(60).collect::<String>()));
        }
        #[cfg(windows)]
        if let Some(controls) = handle.try_state::<media::Controls>()
            && let Err(err) = controls.update(track, playing)
        {
            eprintln!("无法更新系统媒体状态：{err}");
        }
    });
}

pub fn shutdown(app: &AppHandle) {
    #[cfg(windows)]
    crate::glass::shutdown();
    #[cfg(windows)]
    if let Some(controls) = app.try_state::<media::Controls>() {
        controls.disconnect();
    }
}

#[cfg(windows)]
mod media {
    use super::*;
    use windows::{
        Foundation::TypedEventHandler,
        Media::{
            MediaPlaybackStatus as Status, MediaPlaybackType,
            SystemMediaTransportControls as Session, SystemMediaTransportControlsButton as Button,
            SystemMediaTransportControlsButtonPressedEventArgs as Press,
        },
        Win32::System::WinRT::ISystemMediaTransportControlsInterop,
        core::{HSTRING, Result, factory},
    };

    pub struct Controls {
        session: Session,
        token: i64,
    }

    impl Controls {
        pub fn new(
            window: &tauri::WebviewWindow,
            player: Player,
        ) -> std::result::Result<Self, Box<dyn std::error::Error>> {
            let factory = factory::<Session, ISystemMediaTransportControlsInterop>()?;
            let hwnd = window.hwnd()?;
            // SAFETY: this is our live top-level Tauri window on its owning UI thread.
            // GetForWindow returns an owned WinRT interface. No HWND is retained.
            let session: Session = unsafe { factory.GetForWindow(hwnd)? };
            session.SetIsEnabled(false)?;
            session.SetIsNextEnabled(true)?;
            session.SetIsPreviousEnabled(true)?;
            session.SetIsPlayEnabled(true)?;
            session.SetIsPauseEnabled(true)?;
            let handler = TypedEventHandler::<Session, Press>::new(move |_, args| {
                let Some(event) = args.as_ref() else {
                    return Ok(());
                };
                let action = match event.Button()? {
                    Button::Play => Action::SetPlaying { value: true },
                    Button::Pause => Action::SetPlaying { value: false },
                    Button::Next => Action::Next,
                    Button::Previous => Action::Previous,
                    _ => return Ok(()),
                };
                let _ = player.dispatch(action);
                Ok(())
            });
            let token = session.ButtonPressed(&handler)?;
            Ok(Self { session, token })
        }

        pub fn update(&self, track: Option<(String, String)>, playing: bool) -> Result<()> {
            let Some((title, artist)) = track else {
                self.session.SetPlaybackStatus(Status::Stopped)?;
                return self.session.SetIsEnabled(false);
            };
            self.session.SetIsEnabled(true)?;
            let updater = self.session.DisplayUpdater()?;
            updater.SetType(MediaPlaybackType::Music)?;
            let properties = updater.MusicProperties()?;
            properties.SetTitle(&HSTRING::from(title))?;
            properties.SetArtist(&HSTRING::from(artist))?;
            updater.Update()?;
            self.session.SetPlaybackStatus(if playing {
                Status::Playing
            } else {
                Status::Paused
            })
        }

        pub fn disconnect(&self) {
            let _ = self.session.RemoveButtonPressed(self.token);
            let _ = self.session.SetIsEnabled(false);
        }
    }
}
