use super::{
    Service, Song,
    session::{allowed, close, evaluate, profile_dir, url},
};
use crate::{library::Result, preferences::Quality};
use futures_util::future::{AbortHandle, Abortable};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, EventTarget, LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl,
    WebviewWindowBuilder,
    webview::{NewWindowResponse, PermissionResponse, WebviewBuilder},
};
use tokio::{
    sync::mpsc::{Receiver, Sender, channel},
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
    gain_pending: bool,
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

    // The provider sometimes omits "ended". A manual fade-out near the
    // last second must never be mistaken for auto-advance.
    fn stopped_at_end(&self, previous: &Self, pause_requested: bool) -> bool {
        !pause_requested
            && previous.playing
            && !self.playing
            && previous.duration > 0.
            && previous.position >= previous.duration - 1.2
    }
}

pub enum Control {
    Playing(bool),
    Seek(f64),
    Volume(f32),
    Quality(Quality),
    Inspect,
    Background(bool),
}

// Controls contain absolute targets. Retain only the latest request of each
// kind while a slow provider is starting, including the last volume change.
type Pending = Arc<Mutex<VecDeque<Control>>>;

struct Input {
    wake: Receiver<()>,
    pending: Pending,
    hidden: bool,
}

impl Input {
    async fn next(&mut self) -> Option<Control> {
        loop {
            if let Some(command) = self.pending.lock().ok()?.pop_front() {
                return Some(command);
            }
            self.wake.recv().await?;
        }
    }
}

fn queue_control(queue: &mut VecDeque<Control>, cmd: Control) {
    queue.retain(|old| std::mem::discriminant(old) != std::mem::discriminant(&cmd));
    queue.push_back(cmd);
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
    wake: Sender<()>,
    pending: Pending,
    cancel: AbortHandle,
    pub updates: mpsc::Receiver<Result<Snapshot>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Interrupt an outstanding script timeout or startup delay when skipping.
        // The task still owns the playback lock until both windows are closed.
        self.cancel.abort();
    }
}

impl Connection {
    pub fn open(
        app: AppHandle,
        song: Song,
        position: f64,
        volume: f32,
        quality: Quality,
        hidden: bool,
    ) -> Result<Self> {
        song.validate()?;
        if !app.state::<Service>().account.load(Ordering::Acquire) {
            return Err("qqSignIn".into());
        }
        let (wake, rx) = channel(1);
        let pending = Pending::default();
        let input = Input {
            wake: rx,
            pending: pending.clone(),
            hidden,
        };
        let (cancel, registration) = AbortHandle::new_pair();
        let (updates, events) = mpsc::channel();
        tauri::async_runtime::spawn(async move {
            let service = app.state::<Service>();
            let _only = service.playback.lock().await;
            if input.wake.is_closed() || !service.account.load(Ordering::Acquire) {
                return;
            }
            let result = Abortable::new(
                run(&app, song, position, volume, quality, input, &updates),
                registration,
            )
            .await;
            close_player(&app);
            if let Ok(Err(e)) = result {
                let _ = updates.send(Err(e));
            }
        });
        Ok(Self {
            wake,
            pending,
            cancel,
            updates: events,
        })
    }
    pub fn send(&self, cmd: Control) -> Result<()> {
        queue_control(&mut *self.pending.lock().map_err(|_| "qqUnavailable")?, cmd);
        match self.wake.try_send(()) {
            Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => Ok(()),
            Err(_) => Err("qqUnavailable".into()),
        }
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

// WebView2 may run a popup's creation scripts only on about:blank. Gate output
// before handing the popup to the provider, without changing system volume or
// the media element's muted flag. Each short-lived view owns its own gate.
#[derive(Clone, Default)]
struct StartupMute {
    #[cfg(windows)]
    source: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    popup: Arc<std::sync::atomic::AtomicBool>,
}

impl StartupMute {
    fn set(&self, view: &Webview, mute: bool) {
        #[cfg(not(windows))]
        let _ = (view, mute);
        #[cfg(windows)]
        {
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
            use windows::core::{BOOL, Interface};
            let owned = match view.label() {
                PLAYER => &self.popup,
                SOURCE => &self.source,
                _ => return,
            };
            if !mute && !owned.load(Ordering::Acquire) {
                return;
            }
            let owned = owned.clone();
            // SAFETY: all COM calls run on the controller's UI thread. Restore
            // only a mute that we successfully applied to an unmuted view.
            let _ = view.with_webview(move |wv| unsafe {
                if let Ok(browser) = wv.controller().CoreWebView2()
                    && let Ok(audio) = browser.cast::<ICoreWebView2_8>()
                {
                    if mute {
                        let mut was_muted = BOOL::default();
                        if audio.IsMuted(&mut was_muted).is_ok()
                            && !was_muted.as_bool()
                            && audio.SetIsMuted(true).is_ok()
                        {
                            owned.store(true, Ordering::Release);
                        }
                    } else if owned.load(Ordering::Acquire) && audio.SetIsMuted(false).is_ok() {
                        owned.store(false, Ordering::Release);
                    }
                }
            });
        }
    }
}

fn launch(app: &AppHandle, song: &Song, mute: &StartupMute) -> Result<Webview> {
    let route = url(&format!("songDetail/{}", song.mid))?;
    let startup = format!(
        "({})({});",
        include_str!("startup-gain.js").trim().trim_end_matches(';'),
        json!(route.origin().ascii_serialization())
    );
    let dir = profile_dir(app)?;
    let handle = app.clone();
    let popup_mute = mute.clone();
    let builder = WebviewBuilder::new(SOURCE, WebviewUrl::External(route))
        .initialization_script(startup.clone())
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
            .initialization_script(startup.clone())
            .data_directory(dir.clone())
            // Keep desktop-only controls in the DOM on compact main windows.
            .inner_size(1080., 420.)
            .title("Windnote · QQ Music")
            .visible(false)
            .decorations(false)
            .shadow(false)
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
                Ok(window) => {
                    popup_mute.set(window.as_ref(), true);
                    prepare_hidden_view(window.as_ref());
                    NewWindowResponse::Create { window }
                }
                Err(_) => NewWindowResponse::Deny,
            }
        });
    let win = app.get_window("main").ok_or("qqUnavailable")?;
    let v = win
        .add_child(
            builder,
            LogicalPosition::new(-2000., -1500.),
            LogicalSize::new(1080., 480.),
        )
        .map_err(|_| "qqUnavailable")?;
    mute.set(&v, true);
    prepare_hidden_view(&v);
    Ok(v)
}

fn prepare_hidden_view(view: &Webview) {
    let _ = view.hide();
    super::session::suppress_art(view);
    crate::desktop::webview_memory(view, true);
}

async fn quality_menu(view: &Webview, mid: &str, requested: Option<Quality>) -> Result<Snapshot> {
    let mut state: Snapshot = evaluate(view, TRANSPORT, json!({"op":"inspect","mid":mid})).await?;
    state.check()?;
    if state.can_inspect && !state.listed {
        for attempt in 0..6 {
            sleep(Duration::from_millis(if attempt < 3 { 100 } else { 180 })).await;
            let op = if attempt == 3 {
                "hoverQuality"
            } else {
                "state"
            };
            state = evaluate(view, TRANSPORT, json!({"op":op,"mid":mid})).await?;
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
            json!({"op":"selectQuality","quality":quality,"mid":mid}),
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
        Control::Quality(_) | Control::Inspect | Control::Background(_) => unreachable!(),
    };
    evaluate::<Snapshot>(view, TRANSPORT, request)
        .await?
        .check()
}

fn poll_delay(state: &Snapshot, hidden: bool, urgent: bool) -> Duration {
    let remaining = state.duration - state.position;
    let ms = if state.playing && remaining > 0. && remaining <= 0.36 {
        // Sample the short natural fade even in the tray. Never predict an
        // ending from elapsed wall time while a remote stream is stalled.
        20
    } else if urgent {
        180
    } else if !state.playing {
        3500
    } else if state.duration > 0. && remaining <= 0.9 {
        95
    } else if state.duration > 0. && remaining <= 2.5 {
        // Keep end-of-track changes prompt, also in the tray.
        210
    } else if hidden {
        if remaining > 5. { 2300 } else { 1100 }
    } else {
        750
    };
    Duration::from_millis(ms)
}

async fn run(
    app: &AppHandle,
    song: Song,
    position: f64,
    mut volume: f32,
    quality: Quality,
    mut input: Input,
    updates: &mpsc::Sender<Result<Snapshot>>,
) -> Result<()> {
    let mute = StartupMute::default();
    let mut source = Some(launch(app, &song, &mute)?);
    let start = Instant::now();
    let mut clicked = false;
    let mut initialized = false;
    let mut running = false;
    let mut previous = Snapshot::default();
    let mut pause_requested = false;
    let mut volume_update = None;
    let mut failures = 0;
    let mut available = Vec::new();
    let mut requested_quality = None;
    let mut inspect_after = None;
    let mut last_inspection = Instant::now();
    loop {
        if input.wake.is_closed() {
            return Ok(());
        }
        if !running && start.elapsed() > Duration::from_secs(24) {
            return Err(if clicked { "qqRestricted" } else { "qqNetwork" }.into());
        }
        if !initialized {
            sleep(Duration::from_millis(if start.elapsed().as_secs() < 2 {
                95
            } else {
                240
            }))
            .await;
            if input.wake.is_closed() {
                return Ok(());
            }
            let op = if clicked { "landing" } else { "start" };
            if app.get_webview(PLAYER).is_none()
                && let Some(view) = source.as_ref()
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
        let compact = running
            && requested_quality.is_none()
            && (input.hidden
                || !previous.playing
                || last_inspection.elapsed() < Duration::from_secs(15));
        if !compact {
            last_inspection = Instant::now();
        }
        // A volume command already returns a clock snapshot. During a fade,
        // combine the two operations instead of doubling WebView round trips.
        let request = match volume_update {
            Some(value) if compact => json!({"op":"volume","value":value}),
            update => {
                if let Some(value) = update {
                    control(&player, Control::Volume(value)).await?;
                }
                json!({"op": if compact { "tick" } else { "state" }})
            }
        };
        let mut state = match evaluate::<Snapshot>(&player, TRANSPORT, request).await {
            Ok(state) => {
                volume_update = None;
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
        if compact {
            state.actual = previous.actual;
        }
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
        if initialized && state.gain_pending && state.mid == song.mid {
            // A full page reload creates a new document. Restore the latest
            // requested level, including zero, without restarting the ramp.
            control(&player, Control::Volume(volume)).await?;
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
            // A verified recording in the dedicated player no longer needs
            // its song page, even while playback is buffering.
            if player.label() == PLAYER
                && state.mid == song.mid
                && let Some(origin) = source.take()
            {
                let _ = origin.close();
            }
            if position > 0. {
                control(&player, Control::Seek(position)).await?
            }
            if !state.playing && !state.ended && state.mid == song.mid {
                control(&player, Control::Playing(true)).await?;
            }
            initialized = true;
        }
        // The transport now owns gain. Failed UI dispatches retry on a later
        // snapshot, and cancelled connections always destroy both views.
        mute.set(&player, false);
        // Waiting on a lazy quality popup with volume at zero would swallow
        // the opening of the track. Let the volume ramp complete first.
        if !running && state.playing {
            inspect_after = Some(Instant::now() + Duration::from_millis(300));
        }
        if inspect_after.is_some_and(|at| Instant::now() >= at)
            && state.playing
            && state.mid == song.mid
            && (state.duration <= 0. || state.duration - state.position > 1.5)
        {
            inspect_after = None;
            if let Ok(menu) = quality_menu(&player, &song.mid, None).await {
                available = menu.options;
                state.actual = menu.actual.or(state.actual);
                state.options.clone_from(&available);
                if state.actual != Some(quality) && available.contains(&quality) {
                    let selected: Result<Snapshot> = evaluate(
                        &player,
                        TRANSPORT,
                        json!({"op":"selectQuality","quality":quality,"mid":song.mid}),
                    )
                    .await;
                    if selected.is_ok_and(|s| s.selected) {
                        requested_quality = Some((quality, Instant::now()));
                    }
                }
            }
        }
        let changed = !state.mid.is_empty() && state.mid != song.mid;
        if changed && !running {
            return Err("qqRestricted".into());
        }
        state.ended |= changed || state.stopped_at_end(&previous, pause_requested);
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
        let delay = poll_delay(
            &previous,
            input.hidden,
            !running || requested_quality.is_some(),
        );
        match timeout(delay, input.next()).await {
            Ok(Some(Control::Background(hidden))) => input.hidden = hidden,
            Ok(Some(Control::Volume(value))) => {
                volume = value;
                volume_update = Some(value);
            }
            Ok(Some(Control::Playing(play))) => {
                pause_requested = !play;
                control(&player, Control::Playing(play)).await?;
            }
            Ok(Some(command @ (Control::Inspect | Control::Quality(_)))) => {
                inspect_after = None;
                let target = if let Control::Quality(q) = command {
                    Some(q)
                } else {
                    None
                };
                match quality_menu(&player, &song.mid, target).await {
                    Ok(menu) => {
                        available = menu.options;
                        previous.actual = menu.actual.or(previous.actual);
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
    fn pausing_near_the_end_does_not_skip_to_the_next_song() {
        let previous = Snapshot {
            duration: 80.,
            position: 79.5,
            playing: true,
            ..Default::default()
        };
        let stopped = Snapshot::default();
        assert!(!stopped.stopped_at_end(&previous, true));
        assert!(stopped.stopped_at_end(&previous, false));
    }

    #[test]
    fn slider_drag_does_not_queue_stale_values_during_startup() {
        let mut queue = VecDeque::new();
        queue_control(&mut queue, Control::Volume(0.8));
        queue_control(&mut queue, Control::Playing(false));
        for n in 0..=500 {
            queue_control(&mut queue, Control::Volume(n as f32 / 500.));
            queue_control(&mut queue, Control::Seek(n as f64));
        }
        assert_eq!(queue.len(), 3);
        assert!(matches!(queue.pop_front(), Some(Control::Playing(false))));
        assert!(matches!(queue.pop_front(), Some(Control::Volume(1.0))));
        assert!(matches!(queue.pop_front(), Some(Control::Seek(500.0))));
    }

    #[test]
    fn idle_polling_relaxes_but_not_while_changing_quality_or_near_track_end() {
        let mut state = Snapshot {
            playing: true,
            duration: 50.,
            ..Default::default()
        };
        let normal = poll_delay(&state, false, false);
        let hidden = poll_delay(&state, true, false);
        assert!(hidden > normal);
        assert!(poll_delay(&state, true, true) < normal);
        state.position = 49.;
        assert!(poll_delay(&state, true, false) < normal);
        state.position = 49.79;
        for hidden in [false, true] {
            assert!(poll_delay(&state, hidden, false) <= Duration::from_millis(20));
            assert!(poll_delay(&state, hidden, true) <= Duration::from_millis(20));
        }
        state.playing = false;
        assert!(poll_delay(&state, false, false) > hidden);
    }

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
