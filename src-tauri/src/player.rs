use crate::library::{Database, Result};
use crate::{
    preferences::{Preferences, Quality},
    qq::{
        Service, Song,
        playback::{Connection, Control, Snapshot},
    },
};
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::File,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State};

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    List,
    One,
    Shuffle,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Playback {
    queue: Vec<i64>,
    // Track IDs survive queue reordering. Provider IDs only live in this session.
    #[serde(skip)]
    history: VecDeque<i64>,
    index: usize,
    position: f64,
    volume: f32,
    mode: Mode,
    // The only ephemeral entry retained across launches. Never store session
    // identifiers or a URL, and never reuse a previous process's negative ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    restored: Option<Song>,
    // The UI needs the live state, but a restored session must start paused.
    #[serde(skip_deserializing)]
    playing: bool,
    #[serde(skip_deserializing)]
    buffering: bool,
    #[serde(skip_deserializing)]
    duration: f64,
    #[serde(skip_deserializing)]
    actual_quality: Option<Quality>,
    #[serde(skip_deserializing)]
    available_qualities: Vec<Quality>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            queue: vec![],
            history: VecDeque::new(),
            index: 0,
            position: 0.0,
            volume: 0.65,
            mode: Mode::List,
            restored: None,
            playing: false,
            buffering: false,
            duration: 0.,
            actual_quality: None,
            available_qualities: vec![],
        }
    }
}

impl Playback {
    fn current(&self) -> Option<i64> {
        self.queue.get(self.index).copied()
    }

    fn advance(&self, backwards: bool, automatic: bool) -> Option<usize> {
        let n = self.queue.len();
        let current = self.current()?;
        Some(match self.mode {
            Mode::One if automatic => self.index,
            Mode::Shuffle if backwards => {
                return self.history.iter().rev().find_map(|&id| {
                    if id == current {
                        return None;
                    }
                    self.queue.iter().position(|&entry| entry == id)
                });
            }
            Mode::Shuffle if n > 1 => {
                let draw = (self.index + fastrand::usize(1..n)) % n;
                // Even a queue with duplicate IDs must skip the current song.
                if self.queue[draw] == current {
                    let mut others = (0..n).filter(|&i| self.queue[i] != current);
                    let count = others.clone().count();
                    others
                        .nth(fastrand::usize(0..count.max(1)))
                        .unwrap_or(self.index)
                } else {
                    draw
                }
            }
            _ if backwards => (self.index + n - 1) % n,
            _ => (self.index + 1) % n,
        })
    }

    // Commit history only after opening the next track has succeeded. Going
    // backwards consumes history; there is deliberately no forward stack.
    fn selected(&mut self, index: usize, backwards: bool) {
        if self.mode == Mode::Shuffle
            && let Some(old) = self.current()
            && old != self.queue[index]
        {
            if backwards {
                if let Some(at) = self.history.iter().rposition(|&id| id == self.queue[index]) {
                    self.history.truncate(at);
                }
            } else {
                if self.history.len() >= 512 {
                    self.history.pop_front();
                }
                self.history.push_back(old);
            }
        }
        self.index = index;
    }

    fn remove_entry(&mut self, index: usize) {
        let removed = self.queue.remove(index);
        self.history.retain(|&id| id != removed);
        if index < self.index {
            self.index -= 1;
        }
    }

    // Returns true if the active entry was removed. Keep local playback and
    // its position intact when a mixed queue loses its provider entries.
    fn reconcile(&mut self, db: &Database, local_only: bool) -> Result<bool> {
        let current = self.current();
        let members = db.queue_members(&self.queue, local_only)?;
        self.queue.retain(|id| members.contains(id));
        self.history.retain(|id| members.contains(id));
        self.index = self
            .queue
            .iter()
            .position(|&id| Some(id) == current)
            .unwrap_or_default();
        let removed = self.current() != current;
        if removed || self.current().is_none() {
            self.position = 0.;
        }
        Ok(removed)
    }

    fn enqueue(&mut self, id: i64, next: bool) {
        if self.current() == Some(id) {
            return;
        }
        if let Some(old) = self.queue.iter().position(|x| *x == id) {
            if !next {
                return;
            }
            self.queue.remove(old);
            if old < self.index {
                self.index -= 1;
            }
        }
        let at = if next {
            (self.index + 1).min(self.queue.len())
        } else {
            self.queue.len()
        };
        self.queue.insert(at, id);
    }

    fn saved(&self, service: &Service) -> Self {
        let mut snapshot = self.clone();
        snapshot.restored = self
            .current()
            .filter(|&id| id < 0)
            .and_then(|id| service.track(id).ok());
        snapshot
    }

    fn restore(db: &Database, service: &Service) -> Self {
        let mut state: Self = db
            .setting("player")
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let original = state.current();
        let position = state.position;
        let restored = state.restored.take();
        if state.reconcile(db, false).is_err() {
            return Self::default();
        }
        if let Some(mut song) = restored
            && song.id < 0
            && Some(song.id) == original
            && service.register(std::slice::from_mut(&mut song)).is_ok()
        {
            state.queue.insert(0, song.id);
            state.index = 0;
            state.position = if song.duration > 0. {
                position.clamp(0., song.duration)
            } else {
                position.max(0.)
            };
            state.duration = song.duration;
            state.restored = Some(song);
        }
        state.volume = state.volume.clamp(0., 1.);
        state
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    Sync,
    Background {
        hidden: bool,
    },
    Play {
        ids: Vec<i64>,
        index: usize,
    },
    Enqueue {
        id: i64,
        next: bool,
    },
    Jump {
        index: usize,
    },
    Toggle,
    SetPlaying {
        value: bool,
    },
    Next,
    Previous,
    Seek {
        seconds: f64,
    },
    Volume {
        value: f32,
    },
    Mode {
        mode: Mode,
    },
    Clear,
    Remove {
        index: usize,
    },
    Forget {
        id: i64,
    },
    Quality {
        quality: Quality,
    },
    InspectQuality,
    #[serde(skip_deserializing)]
    Disconnect,
}

#[derive(Clone, Serialize)]
struct Progress {
    id: i64,
    seconds: f64,
}

enum Message {
    Command(Action),
    Quit(mpsc::Sender<()>),
}

// Normalized transport gain, independent of the user's persisted volume.
// Wall time makes the ramp reversible and keeps late ticks from stretching it.
#[derive(Clone, Copy, Debug, Default)]
enum Gain {
    #[default]
    Full,
    Paused,
    WaitingForStream,
    Moving {
        started: Instant,
        from: f32,
        play: bool,
    },
}

impl Gain {
    const DURATION: Duration = Duration::from_millis(220);

    fn start(play: bool, online: bool, now: Instant) -> Self {
        if !play {
            return Self::Paused;
        }
        if online {
            return Self::WaitingForStream;
        }
        let mut gain = Self::Paused;
        gain.transition(true, now);
        gain
    }

    fn outgoing(self, end_gain: f32, now: Instant) -> Self {
        Self::Moving {
            started: now,
            from: self.level(now) * end_gain,
            play: false,
        }
    }

    // Follow media time for natural endings, independent of pause/resume.
    // A seek away from the tail restores the normal level immediately.
    fn tail(remaining: Option<f64>) -> f32 {
        match remaining {
            Some(seconds) if seconds >= -0.3 => {
                (seconds / Self::DURATION.as_secs_f64()).clamp(0., 1.) as f32
            }
            _ => 1.,
        }
    }

    fn level(self, now: Instant) -> f32 {
        match self {
            Self::Full => 1.,
            Self::Paused | Self::WaitingForStream => 0.,
            Self::Moving {
                started,
                from,
                play,
            } => {
                let step = now.saturating_duration_since(started).as_secs_f32()
                    / Self::DURATION.as_secs_f32();
                if play {
                    (from + step).min(1.)
                } else {
                    (from - step).max(0.)
                }
            }
        }
    }

    fn transition(&mut self, play: bool, now: Instant) {
        if play && matches!(self, Self::Full) {
            return;
        }
        *self = Self::Moving {
            started: now,
            from: self.level(now),
            play,
        };
    }

    fn moving(self) -> bool {
        matches!(self, Self::Moving { .. })
    }

    fn sample(&mut self, now: Instant) -> Option<f32> {
        let Self::Moving { play, .. } = *self else {
            return None;
        };
        let level = self.level(now);
        if play && level >= 1. {
            *self = Self::Full;
        } else if !play && level <= 0. {
            *self = Self::Paused;
        }
        Some(level)
    }
}

// Keep at most one outgoing source alive for a manual crossfade. It can no
// longer publish progress, change the queue or trigger auto-advance.
enum Outgoing {
    Local(Sink),
    Online(Connection),
}

impl Outgoing {
    fn set_volume(&self, volume: f32) -> bool {
        match self {
            Self::Local(sink) => {
                sink.set_volume(volume);
                !sink.empty()
            }
            Self::Online(conn) => conn.send(Control::Volume(volume)).is_ok(),
        }
    }
}

#[derive(Clone)]
pub struct Player(mpsc::Sender<Message>);

impl Player {
    pub fn dispatch(&self, action: Action) -> Result<()> {
        self.0
            .send(Message::Command(action))
            .map_err(|_| "playerStopped".into())
    }

    pub fn start(app: AppHandle, db: Database) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("windnote-player".into())
            .spawn(move || {
                let state = Playback::restore(&db, &app.state::<Service>());
                let mut engine = Engine {
                    app,
                    db,
                    state,
                    stream: None,
                    sink: None,
                    remote: None,
                    gain: Gain::Full,
                    outgoing: None,
                    end_gain: 1.,
                    remote_remaining: None,
                    awaiting_toggle: None,
                    paused_since: None,
                    published: None,
                    hidden: false,
                };
                engine.run(rx);
            })
            .expect("无法启动音频线程");
        Self(tx)
    }

    pub fn shutdown(&self) {
        let (tx, rx) = mpsc::channel();
        if self.0.send(Message::Quit(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

#[tauri::command]
pub fn player(service: State<'_, Player>, action: Action) -> Result<()> {
    service.dispatch(action)
}

// The audio stream and sink live entirely on this thread. UI rendering and
// network requests never own an output device or block the audio callback.
struct Engine {
    app: AppHandle,
    db: Database,
    state: Playback,
    stream: Option<OutputStream>,
    sink: Option<Sink>,
    remote: Option<Connection>,
    gain: Gain,
    outgoing: Option<(Outgoing, Gain)>,
    end_gain: f32,
    remote_remaining: Option<f64>,
    awaiting_toggle: Option<Instant>,
    paused_since: Option<Instant>,
    published: Option<(i64, bool)>,
    hidden: bool,
}

impl Engine {
    fn online(&self, id: i64) -> Result<Option<Song>> {
        if id < 0 {
            return self.app.state::<Service>().track(id).map(Some);
        }
        self.db.remote(id)
    }

    fn reset_source(&mut self) {
        self.remote = None;
        self.outgoing = None;
        self.remote_remaining = None;
        self.end_gain = 1.;
        self.gain = Gain::Full;
        self.awaiting_toggle = None;
        self.paused_since = None;
        self.sink = None;
        self.state.playing = false;
        self.state.buffering = false;
        self.state.duration = 0.;
        self.state.actual_quality = None;
        self.state.available_qualities.clear();
    }

    fn replace_source(&mut self) {
        let now = Instant::now();
        let fade = self.gain.outgoing(self.end_gain, now);
        let outgoing = if fade.level(now) > 0. && (self.state.playing || self.gain.moving()) {
            self.sink
                .take()
                .map(Outgoing::Local)
                .or_else(|| self.remote.take().map(Outgoing::Online))
        } else {
            None
        };
        self.reset_source();
        if let Some(source) = outgoing {
            self.outgoing = Some((source, fade));
        }
    }

    fn start_track(&mut self, id: i64, position: f64, play: bool) -> Result<()> {
        if let Some(song) = self.online(id)? {
            let duration = song.duration;
            let connection = if play {
                Some(Connection::open(
                    self.app.clone(),
                    song,
                    position,
                    0.,
                    Preferences::read(&self.db).quality,
                    self.hidden,
                )?)
            } else {
                None
            };
            self.replace_source();
            if !matches!(self.outgoing, Some((Outgoing::Local(_), _))) {
                self.stream = None;
            }
            self.remote = connection;
            self.gain = Gain::start(play, true, Instant::now());
            self.state.position = position;
            self.state.duration = duration;
            self.state.buffering = play;
            return Ok(());
        }
        let (path, duration) = self.db.file(id)?;
        let file = File::open(path).map_err(|_| "moved".to_string())?;
        let decoder = Decoder::try_from(file).map_err(|_| "decode".to_string())?;
        if self.stream.is_none() {
            let mut stream =
                OutputStreamBuilder::open_default_stream().map_err(|_| "noDevice".to_string())?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        let sink = Sink::connect_new(self.stream.as_ref().unwrap().mixer());
        sink.pause();
        sink.set_volume(0.);
        sink.append(decoder);
        let position = if position > 0.
            && position < duration
            && sink.try_seek(Duration::from_secs_f64(position)).is_ok()
        {
            position
        } else {
            0.
        };
        self.replace_source();
        self.state.duration = duration;
        self.sink = Some(sink);
        self.gain = Gain::start(play, false, Instant::now());
        if play {
            self.sink.as_ref().unwrap().play();
        }
        self.state.playing = play;
        self.state.position = position;
        Ok(())
    }

    fn select(&mut self, index: usize, play: bool, backwards: bool) -> Result<()> {
        let id = *self.state.queue.get(index).ok_or("queueChanged")?;
        self.start_track(id, 0., play)?;
        self.state.selected(index, backwards);
        Ok(())
    }

    fn step(&mut self, backwards: bool, automatic: bool) -> Result<()> {
        let Some(index) = self.state.advance(backwards, automatic) else {
            // No older item in shuffle history.
            return Ok(());
        };
        self.select(index, true, backwards)
    }

    fn clear(&mut self) {
        self.reset_source();
        self.stream = None;
        self.state.queue.clear();
        self.state.history.clear();
        self.state.restored = None;
        self.state.index = 0;
        self.state.position = 0.;
        self.state.playing = false;
    }

    fn output_volume(&self, gain: f32) -> Result<()> {
        let volume = self.state.volume * gain * self.end_gain;
        if let Some(conn) = &self.remote {
            conn.send(Control::Volume(volume))?;
        } else if let Some(sink) = &self.sink {
            sink.set_volume(volume);
        }
        Ok(())
    }

    fn remaining(&self) -> Option<f64> {
        if let Some(sink) = &self.sink {
            return (self.state.duration > 0.)
                .then(|| self.state.duration - sink.get_pos().as_secs_f64());
        }
        self.remote_remaining
    }

    fn tick_gain(&mut self) -> Result<()> {
        let now = Instant::now();
        if let Some((old, fade)) = &mut self.outgoing {
            let level = fade.sample(now).unwrap_or_default();
            if !old.set_volume(level * self.state.volume) || level == 0. {
                self.outgoing = None;
                if self.sink.is_none() {
                    self.stream = None;
                }
            }
        }
        let tail = Gain::tail(self.remaining());
        let sample = self.gain.sample(now);
        if sample.is_none() && self.end_gain == tail {
            return Ok(());
        }
        self.end_gain = tail;
        self.output_volume(sample.unwrap_or_else(|| self.gain.level(now)))?;
        if sample.is_some() && matches!(self.gain, Gain::Paused) {
            if let Some(conn) = &self.remote {
                conn.send(Control::Playing(false))?;
                self.awaiting_toggle = Some(Instant::now());
            } else if let Some(sink) = &self.sink {
                sink.pause();
                self.state.position = sink.get_pos().as_secs_f64();
                self.notify();
            }
        }
        Ok(())
    }

    fn handle(&mut self, action: Action) -> Result<()> {
        if self.state.current().is_none()
            && matches!(
                action,
                Action::Toggle
                    | Action::Next
                    | Action::Previous
                    | Action::Seek { .. }
                    | Action::SetPlaying { .. }
            )
        {
            return Ok(());
        }
        match action {
            Action::InspectQuality => {
                if let Some(conn) = &self.remote {
                    conn.send(Control::Inspect)?;
                }
            }
            Action::Quality { quality } => {
                if let Some(conn) = &self.remote
                    && self.state.available_qualities.contains(&quality)
                {
                    conn.send(Control::Quality(quality))?;
                } else {
                    return Err("qualityLocked".into());
                }
            }
            Action::Disconnect => {
                self.state.restored = None;
                if matches!(self.outgoing, Some((Outgoing::Online(_), _))) {
                    self.outgoing = None;
                }
                if self.remote.is_some() {
                    self.reset_source();
                }
                if self.state.reconcile(&self.db, true)? {
                    self.reset_source();
                    self.stream = None;
                }
            }
            Action::Sync => (),
            Action::Background { hidden } => {
                if self.hidden != hidden
                    && let Some(remote) = &self.remote
                {
                    let _ = remote.send(Control::Background(hidden));
                }
                self.hidden = hidden;
            }
            Action::Play { ids, index } => {
                let id = *ids.get(index).ok_or("pickSong")?;
                self.start_track(id, 0., true)?;
                self.state.restored = None;
                if self.state.queue == ids {
                    self.state.selected(index, false);
                } else {
                    self.state.history.clear();
                    self.state.queue = ids;
                    self.state.index = index;
                }
            }
            Action::Enqueue { id, next } => {
                if id < 0 {
                    self.app.state::<Service>().track(id)?;
                } else {
                    self.db.metadata(id)?;
                }
                self.state.enqueue(id, next);
            }
            Action::Jump { index } => self.select(index, true, false)?,
            Action::SetPlaying { value } => {
                if value != (self.state.playing || self.state.buffering) {
                    self.handle(Action::Toggle)?;
                }
            }
            Action::Toggle => {
                let id = self.state.current().ok_or("pickLocal")?;
                if self.state.buffering {
                    self.remote = None;
                    self.state.buffering = false;
                    if matches!(self.gain, Gain::WaitingForStream) {
                        self.gain = Gain::Paused;
                    }
                } else if self.remote.is_some() || self.sink.is_some() {
                    let play = !self.state.playing;
                    let now = Instant::now();
                    if play {
                        self.output_volume(self.gain.level(now))?;
                        if let Some(conn) = &self.remote {
                            conn.send(Control::Playing(true))?;
                            self.awaiting_toggle = Some(now);
                            self.paused_since = None;
                        } else if let Some(sink) = &self.sink {
                            sink.play();
                        }
                    }
                    self.gain.transition(play, now);
                    // Publish intent immediately so the next toggle reverses
                    // the ramp, even before the provider reports the change.
                    self.state.playing = play;
                } else {
                    self.start_track(id, self.state.position, true)?;
                }
            }
            Action::Next => self.step(false, false)?,
            Action::Previous => self.step(true, false)?,
            Action::Seek { seconds } => {
                let id = self.state.current().ok_or("pickSong")?;
                let duration = if self.state.duration > 0. {
                    self.state.duration
                } else if let Some(song) = self.online(id)? {
                    song.duration
                } else {
                    self.db.file(id)?.1
                };
                let seconds = seconds.clamp(0., duration);
                if let Some(conn) = &self.remote {
                    conn.send(Control::Seek(seconds))?;
                    self.remote_remaining = Some(duration - seconds);
                }
                if let Some(sink) = &self.sink {
                    sink.try_seek(Duration::from_secs_f64(seconds))
                        .map_err(|_| "noSeek".to_string())?;
                }
                self.state.position = seconds;
            }
            Action::Volume { value } => {
                self.state.volume = value.clamp(0., 1.);
                self.output_volume(self.gain.level(Instant::now()))?;
            }
            Action::Mode { mode } => {
                if self.state.mode != mode {
                    self.state.history.clear();
                    self.state.mode = mode;
                }
            }
            Action::Clear => self.clear(),
            Action::Forget { id } => {
                self.db.forget(id)?;
                if let Some(index) = self.state.queue.iter().position(|&t| t == id) {
                    let was_current = index == self.state.index;
                    self.state.remove_entry(index);
                    if self.state.queue.is_empty() {
                        self.clear();
                    } else if was_current {
                        self.reset_source();
                        self.stream = None;
                        self.state.playing = false;
                        self.state.position = 0.;
                        self.state.index %= self.state.queue.len();
                    }
                }
                let _ = self
                    .app
                    .emit_to(EventTarget::webview("main"), "library-changed", ());
            }
            Action::Remove { index } => {
                let n = self.state.queue.len();
                if index >= n {
                    return Err("queueChanged".into());
                }
                if n == 1 {
                    self.clear();
                    return Ok(());
                }
                if index == self.state.index {
                    self.select(
                        (index + 1) % n,
                        self.state.playing || self.state.buffering,
                        false,
                    )?;
                }
                self.state.remove_entry(index);
            }
        }
        Ok(())
    }

    fn notify(&mut self) {
        #[cfg(windows)]
        crate::desktop::update_volume(&self.app, self.state.volume);
        if !self.hidden {
            let _ = self
                .app
                .emit_to(EventTarget::webview("main"), "playback", &self.state);
        }
        let current = self.state.current().map(|id| (id, self.state.playing));
        if current != self.published {
            let info = current.and_then(|(id, _)| {
                if id < 0 {
                    self.online(id).ok().flatten().map(|s| (s.title, s.artist))
                } else {
                    self.db.metadata(id).ok()
                }
            });
            crate::desktop::update(&self.app, info, self.state.playing);
            self.published = current;
        }
    }
    fn save(&self) {
        if let Ok(json) = serde_json::to_string(&self.state.saved(&self.app.state::<Service>()))
            && let Err(e) = self.db.save("player", &json)
        {
            let _ = self
                .app
                .emit_to(EventTarget::webview("main"), "player-error", e);
        }
    }

    fn consume_remote(&mut self) {
        let Some(remote) = &self.remote else { return };
        let event = match remote.updates.try_recv() {
            Ok(e) => remote.updates.try_iter().last().unwrap_or(e),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("qqUnavailable".into()),
        };
        match event {
            Err(error) => {
                self.reset_source();
                let _ = self
                    .app
                    .emit_to(EventTarget::webview("main"), "player-error", error);
            }
            Ok(Snapshot { ended: true, .. }) => {
                self.reset_source();
                self.state.position = 0.;
                if let Err(error) = self.step(false, true) {
                    let _ = self
                        .app
                        .emit_to(EventTarget::webview("main"), "player-error", error);
                }
            }
            Ok(status) => {
                // Ignore observations from before a rapid pause/resume. A
                // provider refusing a toggle still wins after a short grace.
                let now = Instant::now();
                if self.gain.moving() && self.state.playing != status.playing {
                    return;
                }
                if let Some(sent) = self.awaiting_toggle {
                    if self.state.playing != status.playing
                        && now.duration_since(sent) < Duration::from_secs(2)
                    {
                        return;
                    }
                    self.awaiting_toggle = None;
                }
                if status.playing {
                    self.paused_since = None;
                    if matches!(self.gain, Gain::WaitingForStream | Gain::Paused) {
                        self.gain.transition(true, now);
                    }
                } else if self.paused_since.get_or_insert_with(Instant::now).elapsed()
                    >= Duration::from_secs(60)
                {
                    // Preserve the cue point and queue. A later user play
                    // action reopens the same provider track at this position.
                    self.state.position = status.position;
                    self.reset_source();
                    self.gain = Gain::Paused;
                    self.notify();
                    self.save();
                    return;
                }
                let changed = self.state.buffering
                    || self.state.playing != status.playing
                    || self.state.actual_quality != status.actual
                    || self.state.available_qualities != status.options
                    || status.duration > 0. && (self.state.duration - status.duration).abs() > 0.25;
                let moved = (self.state.position - status.position).abs() > 0.001;
                self.state.playing = status.playing;
                self.state.buffering = false;
                self.state.position = status.position;
                self.remote_remaining =
                    (status.duration > 0.).then_some(status.duration - status.position);
                self.state.actual_quality = status.actual;
                self.state.available_qualities = status.options;
                if status.duration > 0. {
                    self.state.duration = status.duration
                }
                if !changed {
                    if moved
                        && !self.hidden
                        && !self.gain.moving()
                        && let Some(id) = self.state.current()
                    {
                        let _ = self.app.emit_to(
                            EventTarget::webview("main"),
                            "progress",
                            Progress {
                                id,
                                seconds: status.position,
                            },
                        );
                    }
                    return;
                }
            }
        }
        self.notify();
        self.save();
    }

    fn run(&mut self, rx: mpsc::Receiver<Message>) {
        let mut saved = Instant::now();
        loop {
            self.consume_remote();
            if let Err(error) = self.tick_gain() {
                self.reset_source();
                self.notify();
                let _ = self
                    .app
                    .emit_to(EventTarget::webview("main"), "player-error", error);
            }
            if self.remote.is_some()
                && self.state.playing
                && saved.elapsed() > Duration::from_secs(15)
            {
                self.save();
                saved = Instant::now();
            }
            let remaining = self.remaining();
            let near_end =
                self.state.playing && remaining.is_some_and(|left| left > 0. && left <= 0.65);
            let cruising = remaining.is_some_and(|left| left > 3.);
            let wait = if self.gain.moving() || self.outgoing.is_some() || near_end {
                Duration::from_millis(15)
            } else if self.state.buffering {
                Duration::from_millis(35)
            } else if self.remote.is_some() && !self.state.playing && self.awaiting_toggle.is_none()
            {
                Duration::from_millis(600)
            } else if self.state.playing && self.hidden && cruising {
                // Commands wake the receiver immediately. Near the end of a
                // track, resume short waits to preserve the audio ramp.
                Duration::from_millis(if self.remote.is_some() { 420 } else { 950 })
            } else if self.remote.is_some() {
                Duration::from_millis(200)
            } else if self.state.playing {
                Duration::from_millis(if cruising { 500 } else { 200 })
            } else if self.stream.is_some() {
                Duration::from_secs(30)
            } else {
                Duration::from_secs(3600)
            };
            match rx.recv_timeout(wait) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(Message::Quit(done)) => {
                    self.save();
                    let _ = done.send(());
                    break;
                }
                Ok(Message::Command(action)) => {
                    // Quality inspection only requests the provider's latest
                    // snapshot. Its reply publishes any change to the UI.
                    let inspect = matches!(action, Action::InspectQuality);
                    let volume_only = matches!(action, Action::Volume { .. });
                    let persist = !matches!(
                        action,
                        Action::Sync
                            | Action::Volume { .. }
                            | Action::Background { .. }
                            | Action::InspectQuality
                    );
                    if let Err(err) = self.handle(action) {
                        let _ = self
                            .app
                            .emit_to(EventTarget::webview("main"), "player-error", err);
                    }
                    if volume_only {
                        // A wheel or slider burst should never serialize the full queue.
                        #[cfg(windows)]
                        crate::desktop::update_volume(&self.app, self.state.volume);
                        if !self.hidden {
                            let _ = self.app.emit_to(
                                EventTarget::webview("main"),
                                "volume",
                                self.state.volume,
                            );
                        }
                    } else if !inspect {
                        self.notify();
                    }
                    if persist {
                        self.save();
                        saved = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.remote.is_some() || self.gain.moving() || self.outgoing.is_some() {
                        continue;
                    }
                    if !self.state.playing {
                        // Release an idle WASAPI device. Resume from the last position.
                        self.sink = None;
                        self.stream = None;
                        self.save();
                        continue;
                    }
                    if let (Some(sink), Some(id)) = (&self.sink, self.state.current()) {
                        if sink.empty() {
                            self.sink = None;
                            self.state.playing = false;
                            self.state.position = 0.;
                            if let Err(err) = self.step(false, true) {
                                let _ = self.app.emit_to(
                                    EventTarget::webview("main"),
                                    "player-error",
                                    err,
                                );
                            }
                            self.notify();
                            self.save();
                        } else {
                            let seconds = sink.get_pos().as_secs_f64();
                            self.state.position = seconds;
                            if !self.hidden {
                                let _ = self.app.emit_to(
                                    EventTarget::webview("main"),
                                    "progress",
                                    Progress { id, seconds },
                                );
                            }
                        }
                    }
                    if saved.elapsed() > Duration::from_secs(15) {
                        self.save();
                        saved = Instant::now();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_pause_and_resume_ramp_output_gain() {
        let now = Instant::now();
        let mut gain = Gain::start(true, false, now);
        assert_eq!(gain.sample(now), Some(0.));
        assert_eq!(gain.sample(now + Gain::DURATION / 2), Some(0.5));
        assert_eq!(gain.sample(now + Gain::DURATION), Some(1.));
        assert!(!gain.moving());
        let now = now + Duration::from_secs(1);
        gain.transition(false, now);
        let half = now + Gain::DURATION / 2;
        assert_eq!(gain.sample(half), Some(0.5));
        assert_eq!(gain.sample(now + Gain::DURATION), Some(0.));
        assert!(matches!(gain, Gain::Paused));
        let later = now + Duration::from_secs(120);
        assert_eq!(gain.level(later), 0.);
        gain.transition(true, later);
        assert_eq!(gain.sample(later), Some(0.));
        assert_eq!(gain.sample(later + Gain::DURATION / 2), Some(0.5));
        assert_eq!(gain.sample(later + Gain::DURATION), Some(1.));
        assert!(matches!(gain, Gain::Full));
    }

    #[test]
    fn rapid_reversals_start_at_the_live_gain_and_do_not_leave_a_delayed_pause() {
        let start = Instant::now();
        let mut gain = Gain::Full;
        gain.transition(false, start);
        let at = start + Gain::DURATION / 4;
        gain.transition(true, at);
        assert_eq!(gain.sample(at), Some(0.75));
        assert_eq!(gain.sample(at + Gain::DURATION / 4), Some(1.));
        assert!(gain.sample(start + Gain::DURATION).is_none());
        assert!(matches!(gain, Gain::Full));
        let mut remote = Gain::start(true, true, start);
        assert_eq!(remote.level(at), 0.);
        remote.transition(true, at);
        let mid = at + Gain::DURATION / 2;
        remote.transition(false, mid);
        assert_eq!(remote.sample(mid), Some(0.5));
        assert_eq!(remote.sample(mid + Gain::DURATION), Some(0.));
    }

    #[test]
    fn silence_until_remote_is_ready_and_repeating_or_shuffling_starts_fresh() {
        let now = Instant::now();
        let later = now + Duration::from_secs(8);
        let mut remote = Gain::start(true, true, now);
        assert_eq!(remote.level(later), 0.);
        remote.transition(true, later);
        assert_eq!(remote.sample(later + Gain::DURATION / 2), Some(0.5));
        assert_eq!(remote.sample(later + Gain::DURATION), Some(1.));
        for mode in [Mode::One, Mode::List, Mode::Shuffle] {
            let mut state = Playback {
                mode,
                queue: vec![23, 24],
                ..Default::default()
            };
            let next = state.advance(false, true).unwrap();
            state.selected(next, false);
            assert_eq!(state.index, usize::from(mode != Mode::One));
            assert_eq!(Gain::start(true, false, now).level(now), 0.);
        }
        assert_eq!(Gain::start(false, false, now).level(later), 0.);
    }

    #[test]
    fn natural_fade_follows_media_time_and_recovers_after_seek() {
        assert_eq!(Gain::tail(None), 1.);
        assert_eq!(Gain::tail(Some(f64::NAN)), 1.);
        assert_eq!(Gain::tail(Some(0.220)), 1.);
        assert_eq!(Gain::tail(Some(0.110)), 0.5);
        assert_eq!(Gain::tail(Some(0.055)), 0.25);
        assert_eq!(Gain::tail(Some(0.)), 0.);
        assert_eq!(Gain::tail(Some(32.)), 1.);
        // A bad duration estimate must not mute the rest of a long track.
        assert_eq!(Gain::tail(Some(-1.)), 1.);
    }

    #[test]
    fn outgoing_and_incoming_sinks_fade_independently_without_an_audio_device() {
        let (mixer, _output) = rodio::mixer::mixer(1, 48_000);
        let sink = Sink::connect_new(&mixer);
        sink.append(rodio::source::Zero::new(1, 48_000));
        let old = Outgoing::Local(sink);
        let new = Sink::connect_new(&mixer);
        let now = Instant::now();
        let mut outgoing = Gain::Full.outgoing(1., now);
        let mut incoming = Gain::start(true, false, now);
        for (i, volume) in [0.65, 0.4, 0., 0.8, 1.].into_iter().enumerate() {
            let at = now + Gain::DURATION * i as u32 / 4;
            assert!(old.set_volume(outgoing.sample(at).unwrap() * volume));
            new.set_volume(incoming.sample(at).unwrap() * volume);
            let Outgoing::Local(ref previous) = old else {
                unreachable!()
            };
            assert!((new.volume() + previous.volume() - volume).abs() < 0.0001);
        }
        let half = now + Gain::DURATION / 2;
        let early_switch = Gain::start(true, false, now).outgoing(0.5, half);
        assert_eq!(early_switch.level(half), 0.25);
        assert_eq!(early_switch.level(half + Gain::DURATION / 4), 0.);
    }

    #[test]
    fn shuffle_back_consumes_history_by_id_after_reordering_and_removal() {
        let mut state = Playback {
            queue: vec![10, 20, 30, 40],
            mode: Mode::Shuffle,
            ..Default::default()
        };
        assert_eq!(state.advance(true, false), None);
        state.selected(3, false);
        state.selected(2, false);
        state.selected(1, false);
        state.enqueue(10, true);
        assert_eq!(state.current(), Some(20));
        let previous = state.advance(true, false).unwrap();
        state.selected(previous, true);
        assert_eq!(state.current(), Some(30));
        let removed = state.queue.iter().position(|&id| id == 40).unwrap();
        state.remove_entry(removed);
        let previous = state.advance(true, false).unwrap();
        state.selected(previous, true);
        assert_eq!(state.current(), Some(10));
        assert_eq!(state.advance(true, false), None);
        assert!(state.history.is_empty());
        assert!(
            serde_json::to_value(state)
                .unwrap()
                .get("history")
                .is_none()
        );
    }

    #[test]
    fn shuffle_draws_skip_duplicate_ids_and_history_is_bounded() {
        let mut state = Playback {
            queue: vec![1, 1, 2, 3],
            mode: Mode::Shuffle,
            ..Default::default()
        };
        for i in 0..600 {
            let next = state.advance(false, i % 2 == 0).unwrap();
            assert_ne!(state.current(), Some(state.queue[next]));
            state.selected(next, false);
        }
        assert_eq!(state.history.len(), 512);
        state.queue = vec![7, 7];
        state.index = 1;
        assert_eq!(state.advance(false, false), Some(1));
    }

    #[test]
    fn sign_out_retains_local_entries_and_preserves_only_the_local_position() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE tracks(id INTEGER PRIMARY KEY, path TEXT, mid TEXT, album_mid TEXT);
          INSERT INTO tracks VALUES(1,'local-a',NULL,''),(2,NULL,'cloud',''),(3,'local-b',NULL,'');").unwrap();
        let db = Database::open(conn).unwrap();
        for index in [0, 1, 2, 3] {
            let mut state = Playback {
                queue: vec![-7, 1, 2, 3],
                index,
                position: 33.,
                ..Default::default()
            };
            let removed = state.reconcile(&db, true).unwrap();
            assert_eq!(state.queue, [1, 3]);
            assert_eq!(removed, matches!(index, 0 | 2));
            assert_eq!(state.index, usize::from(index == 3));
            assert_eq!(state.position, if removed { 0. } else { 33. });
        }
    }

    #[test]
    fn queue_wrap_repeat_and_shuffle() {
        let mut p = Playback::default();
        assert_eq!(p.advance(false, true), None);
        p.queue = vec![4, 1, 2];
        assert_eq!(p.advance(true, false), Some(2));
        p.index = 2;
        assert_eq!(p.advance(false, true), Some(0));
        p.mode = Mode::One;
        assert_eq!(p.advance(false, true), Some(2));
        assert_eq!(p.advance(false, false), Some(0));
        p.mode = Mode::Shuffle;
        for _ in 0..50 {
            assert!(p.advance(false, true).unwrap() < 2);
        }
    }

    #[test]
    fn restart_restores_but_never_autoplays() {
        let db = Database::open(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        db.save("player", r#"{"queue":[-2,4],"index":1,"position":12}"#)
            .unwrap();
        let service = Service::new().unwrap();
        assert!(Playback::restore(&db, &service).queue.is_empty());
        for name in ["a", "b"] {
            db.add_remote(Song {
                mid: name.into(),
                title: name.into(),
                ..Default::default()
            })
            .unwrap();
        }
        let state = Playback {
            queue: vec![1, 2],
            index: 1,
            position: 9.5,
            playing: true,
            ..Playback::default()
        };
        assert_eq!(serde_json::to_value(&state).unwrap()["playing"], true);
        db.save("player", &serde_json::to_string(&state).unwrap())
            .unwrap();
        let next = Playback::restore(&db, &service);
        assert_eq!(next.current(), Some(2));
        assert_eq!(next.position, 9.5);
        assert!(!next.playing);
    }

    #[test]
    fn enqueue_and_play_next_keep_the_active_song_and_cue() {
        let mut state = Playback::default();
        state.enqueue(5, false);
        state.enqueue(6, false);
        state.enqueue(7, false);
        state.index = 1;
        state.position = 30.;
        state.enqueue(5, true);
        state.enqueue(6, true);
        state.enqueue(7, false);
        assert_eq!(state.queue, vec![6, 5, 7]);
        assert_eq!(state.current(), Some(6));
        assert_eq!(state.position, 30.);
    }

    #[test]
    fn restart_remaps_only_the_current_provider_song_and_discard_stale_ids() {
        let db = Database::open(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let service = Service::new().unwrap();
        let mut songs = [
            Song {
                mid: "one".into(),
                title: "One".into(),
                ..Default::default()
            },
            Song {
                mid: "two".into(),
                title: "Two".into(),
                duration: 200.,
                ..Default::default()
            },
        ];
        service.register(&mut songs).unwrap();
        let old = Playback {
            queue: vec![-1, -2],
            index: 1,
            position: 45.,
            playing: true,
            ..Default::default()
        };
        db.save(
            "player",
            &serde_json::to_string(&old.saved(&service)).unwrap(),
        )
        .unwrap();
        let service = Service::new().unwrap();
        let mut new = Playback::restore(&db, &service);
        assert_eq!(new.queue, vec![-1]);
        assert_eq!(service.track(-1).unwrap().mid, "two");
        assert_eq!(new.position, 45.);
        assert!(!new.playing && !new.buffering);
        new.reconcile(&db, true).unwrap();
        assert!(new.saved(&service).restored.is_none());
    }
}
