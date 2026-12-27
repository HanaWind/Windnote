use super::{
    Service, Song,
    session::{allowed, close, evaluate, profile_dir, url},
};
use crate::{library::Result, preferences::Quality};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    sync::atomic::Ordering,
    sync::mpsc,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, EventTarget, LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl,
    WebviewWindowBuilder,
    webview::{NewWindowResponse, PermissionResponse, WebviewBuilder},
};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::{sleep, timeout},
};

const TRANSPORT: &str = include_str!("transport.js");
const SOURCE: &str = "qq-source";
const PLAYER: &str = "qq-player";

#[derive(Clone, Default, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Snapshot {
    ready: bool,
    started: bool,
    login: bool,
    failed: bool,
    mid: String,
    pub playing: bool,
    pub ended: bool,
    pub position: f64,
    pub duration: f64,
    pub actual: Option<Quality>,
    pub options: Vec<Quality>,
    listed: bool,
    selected: bool,
    can_inspect: bool,
}

impl Snapshot {
    fn check(&self) -> Result<()> {
        if self.login {
            return Err("qqSignIn".into());
        }
        if self.failed {
            return Err("qqRestricted".into());
        }
        Ok(())
    }
}

pub enum Control {
    Playing(bool),
    Seek(f64),
    Volume(f32),
    Quality(Quality),
    Inspect,
}

#[derive(Deserialize, Serialize)]
pub struct LyricLine {
    text: String,
    time: Option<f64>,
}

#[derive(Deserialize, Serialize)]
pub struct Lyrics {
    active: i32,
    count: usize,
    lines: Vec<LyricLine>,
}

#[tauri::command]
pub async fn qq_lyrics(app: AppHandle, mid: String, cursor_only: bool) -> Result<Option<Lyrics>> {
    if !super::valid_id(&mid) || !app.state::<Service>().account.load(Ordering::Acquire) {
        return Ok(None);
    }
    let Some(view) = app.get_webview(PLAYER).or_else(|| app.get_webview(SOURCE)) else {
        return Ok(None);
    };
    if !view.url().is_ok_and(|u| player_target(&u)) {
        return Ok(None);
    }
    let Some(result) = evaluate::<Option<Lyrics>>(
        &view,
        TRANSPORT,
        json!({"op":"lyrics","mid":mid,"cursorOnly":cursor_only}),
    )
    .await?
    else {
        return Ok(None);
    };
    if result.count > 1200
        || result.lines.len() > 1200
        || result.lines.iter().any(|line| {
            line.text.len() > 2048 || line.time.is_some_and(|t| !(0.0..=604800.).contains(&t))
        })
    {
        return Err("qqFormat".into());
    }
    Ok(Some(result))
}
pub struct Connection {
    control: UnboundedSender<Control>,
    pub updates: mpsc::Receiver<Result<Snapshot>>,
}

impl Connection {
    pub fn open(
        app: AppHandle,
        song: Song,
        position: f64,
        volume: f32,
        quality: Quality,
    ) -> Result<Self> {
        song.validate()?;
        if !app.state::<Service>().account.load(Ordering::Acquire) {
            return Err("qqSignIn".into());
        }
        let (tx, rx) = unbounded_channel();
        let (updates, events) = mpsc::channel();
        tauri::async_runtime::spawn(async move {
            let service = app.state::<Service>();
            let _only = service.playback.lock().await;
            if rx.is_closed() || !service.account.load(Ordering::Acquire) {
                return;
            }
            let result = run(&app, song, position, volume, quality, rx, &updates).await;
            close_player(&app);
            if let Err(e) = result {
                let _ = updates.send(Err(e));
            }
        });
        Ok(Self {
            control: tx,
            updates: events,
        })
    }
    pub fn send(&self, cmd: Control) -> Result<()> {
        self.control.send(cmd).map_err(|_| "qqUnavailable".into())
    }
}

pub fn close_player(app: &AppHandle) {
    close(app, SOURCE);
    if let Some(w) = app.get_webview_window(PLAYER) {
        let _ = w.destroy();
    }
}

fn player_target(url: &tauri::Url) -> bool {
    allowed(url)
        && matches!(
            url.path().trim_end_matches('/'),
            "/n/ryqq_v2/player" | "/n/ryqq/player"
        )
}

fn launch(app: &AppHandle, song: &Song) -> Result<Webview> {
    let route = url(&format!("songDetail/{}", song.mid))?;
    let dir = profile_dir(app)?;
    let handle = app.clone();
    let builder = WebviewBuilder::new(SOURCE, WebviewUrl::External(route))
        .data_directory(dir.clone())
        .focused(false)
        .devtools(false)
        .disable_drag_drop_handler()
        .on_navigation(allowed)
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .on_new_window(move |target, features| {
            // Only QQ Music's own player can open, with the opener's WebView2
            // environment. No OS browser, arbitrary popup or protocol handler.
            if !player_target(&target) || handle.get_webview(PLAYER).is_some() {
                return NewWindowResponse::Deny;
            }
            let child = WebviewWindowBuilder::new(
                &handle,
                PLAYER,
                WebviewUrl::External("about:blank".parse().unwrap()),
            )
            .window_features(features)
            .data_directory(dir.clone())
            .title("Windnote · QQ Music")
            .visible(false)
            .focused(false)
            .skip_taskbar(true)
            .devtools(false)
            .disable_drag_drop_handler()
            .on_navigation(|u| u.as_str() == "about:blank" || player_target(u))
            .on_download(|_, _| false)
            .on_permission_request(|_, _| PermissionResponse::Deny)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .build();
            match child {
                Ok(window) => NewWindowResponse::Create { window },
                Err(_) => NewWindowResponse::Deny,
            }
        });
    let win = app.get_window("main").ok_or("qqUnavailable")?;
    let v = win
        .add_child(
            builder,
            LogicalPosition::new(-2000., -1500.),
            LogicalSize::new(1280., 800.),
        )
        .map_err(|_| "qqUnavailable")?;
    v.hide().map_err(|_| "qqUnavailable")?;
    Ok(v)
}

async fn quality_menu(view: &Webview, requested: Option<Quality>) -> Result<Snapshot> {
    let mut state: Snapshot = evaluate(view, TRANSPORT, json!({"op":"inspect"})).await?;
    state.check()?;
    if state.can_inspect && !state.listed {
        for _ in 0..4 {
            sleep(Duration::from_millis(110)).await;
            state = evaluate(view, TRANSPORT, json!({"op":"state"})).await?;
            state.check()?;
            if state.listed {
                break;
            }
        }
    }
    if let Some(quality) = requested
        && state.actual != Some(quality)
    {
        if !state.options.contains(&quality) {
            return Err("qualityLocked".into());
        }
        let after: Snapshot = evaluate(
            view,
            TRANSPORT,
            json!({"op":"selectQuality","quality":quality}),
        )
        .await?;
        if !after.selected {
            return Err("qualityLocked".into());
        }
    }
    Ok(state)
}

async fn control(view: &Webview, control: Control) -> Result<()> {
    let request = match control {
        Control::Playing(play) => json!({"op":"toggle","play":play}),
        Control::Seek(seconds) => json!({"op":"seek","value":seconds}),
        Control::Volume(value) => json!({"op":"volume","value":value}),
        Control::Quality(quality) => return quality_menu(view, Some(quality)).await.map(|_| ()),
        Control::Inspect => return quality_menu(view, None).await.map(|_| ()),
    };
    evaluate::<Snapshot>(view, TRANSPORT, request)
        .await?
        .check()
}

async fn run(
    app: &AppHandle,
    song: Song,
    position: f64,
    volume: f32,
    quality: Quality,
    mut input: UnboundedReceiver<Control>,
    updates: &mpsc::Sender<Result<Snapshot>>,
) -> Result<()> {
    let mut source = Some(launch(app, &song)?);
    let start = Instant::now();
    let mut clicked = false;
    let mut initialized = false;
    let mut running = false;
    let mut previous = Snapshot::default();
    let mut failures = 0;
    let mut available = Vec::new();
    let mut requested_quality = None;
    loop {
        if input.is_closed() {
            return Ok(());
        }
        if !running && start.elapsed() > Duration::from_secs(24) {
            return Err(if clicked { "qqRestricted" } else { "qqNetwork" }.into());
        }
        if !initialized {
            sleep(Duration::from_millis(220)).await;
            if input.is_closed() {
                return Ok(());
            }
            let op = if clicked { "landing" } else { "start" };
            if let Some(view) = source.as_ref()
                && let Ok(status) =
                    evaluate::<Snapshot>(view, TRANSPORT, json!({"op":op,"mid":song.mid})).await
            {
                status.check()?;
                clicked |= status.started;
            }
        }
        let player = if let Some(p) = app.get_webview(PLAYER) {
            p
        } else if let Some(view) = source.as_ref()
            && view.url().is_ok_and(|u| player_target(&u))
        {
            view.clone()
        } else if !initialized {
            continue;
        } else {
            return Err("qqUnavailable".into());
        };
        let mut state = match evaluate::<Snapshot>(&player, TRANSPORT, json!({"op":"state"})).await
        {
            Ok(state) => {
                failures = 0;
                state
            }
            Err(_) if !initialized || failures < 3 => {
                failures += 1;
                sleep(Duration::from_millis(220)).await;
                continue;
            }
            Err(e) => return Err(e),
        };
        state.check()?;
        if state.listed {
            available.clone_from(&state.options);
        } else {
            state.options.clone_from(&available);
        }
        if let Some((target, when)) = requested_quality {
            if state.actual == Some(target) {
                requested_quality = None;
            } else if Instant::now().duration_since(when) > Duration::from_secs(4) {
                requested_quality = None;
                let _ = app.emit_to(
                    EventTarget::webview("main"),
                    "player-error",
                    "qualityLocked",
                );
            }
        }
        if !initialized {
            if !state.ready || state.duration == 0. && !state.playing {
                continue;
            }
            if !state.mid.is_empty() && state.mid != song.mid {
                // The provider may still be restoring its previous queue.
                // Never operate the transport for a different recording.
                continue;
            }
            control(&player, Control::Volume(volume)).await?;
            if (state.can_inspect || state.listed)
                && let Ok(menu) = quality_menu(&player, None).await
            {
                available = menu.options;
                state.options.clone_from(&available);
                if state.actual != Some(quality) && available.contains(&quality) {
                    let _: Result<Snapshot> = evaluate(
                        &player,
                        TRANSPORT,
                        json!({"op":"selectQuality","quality":quality}),
                    )
                    .await;
                }
            }
            if position > 0. {
                control(&player, Control::Seek(position)).await?
            }
            if !state.playing && !state.ended && state.mid == song.mid {
                control(&player, Control::Playing(true)).await?;
            }
            initialized = true;
        }
        let changed = !state.mid.is_empty() && state.mid != song.mid;
        if changed && !running {
            return Err("qqRestricted".into());
        }
        state.ended |= changed
            || (previous.playing
                && !state.playing
                && previous.duration > 0.
                && previous.position >= previous.duration - 1.2);
        if state.ended {
            let _ = updates.send(Ok(state));
            return Ok(());
        }
        // Once the dedicated provider player actually plays, the song-detail
        // page has no further function. Keep it only for same-view playback.
        if !running
            && state.playing
            && player.label() == PLAYER
            && let Some(origin) = source.take()
        {
            let _ = origin.close();
        }
        running |= state.playing;
        if running && updates.send(Ok(state.clone())).is_err() {
            return Ok(());
        }
        previous = state;
        let delay = if running && !previous.playing {
            1300
        } else {
            360
        };
        match timeout(Duration::from_millis(delay), input.recv()).await {
            Ok(Some(command @ (Control::Inspect | Control::Quality(_)))) => {
                let target = if let Control::Quality(q) = command {
                    Some(q)
                } else {
                    None
                };
                match quality_menu(&player, target).await {
                    Ok(menu) => {
                        available = menu.options;
                        requested_quality = target.map(|q| (q, Instant::now()));
                    }
                    Err(_) if target.is_some() => {
                        let _ = app.emit_to(
                            EventTarget::webview("main"),
                            "player-error",
                            "qualityLocked",
                        );
                    }
                    Err(_) => (),
                }
            }
            Ok(Some(command)) => control(&player, command).await?,
            Ok(None) => return Ok(()),
            Err(_) => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_player_popup_and_expired_sessions() {
        assert!(player_target(&url("player").unwrap()));
        assert!(!player_target(&url("player/subpage").unwrap()));
        assert!(!player_target(&url("profile").unwrap()));
        assert_eq!(
            Snapshot {
                login: true,
                ..Default::default()
            }
            .check()
            .unwrap_err(),
            "qqSignIn"
        );
        assert_eq!(
            Snapshot {
                failed: true,
                ..Default::default()
            }
            .check()
            .unwrap_err(),
            "qqRestricted"
        );
    }
}
