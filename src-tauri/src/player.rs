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
        self.current()?;
        Some(match self.mode {
            Mode::One if automatic => self.index,
            Mode::Shuffle if n > 1 => (self.index + fastrand::usize(1..n)) % n,
            _ if backwards => (self.index + n - 1) % n,
            _ => (self.index + 1) % n,
        })
    }

    // Returns true if the active entry was removed. Keep local playback and
    // its position intact when a mixed queue loses its provider entries.
    fn reconcile(&mut self, db: &Database, local_only: bool) -> Result<bool> {
        let current = self.current();
        let members = db.queue_members(&self.queue, local_only)?;
        self.queue.retain(|id| members.contains(id));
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
        self.paused_since = None;
        self.sink = None;
        self.state.playing = false;
        self.state.buffering = false;
        self.state.duration = 0.;
        self.state.actual_quality = None;
        self.state.available_qualities.clear();
    }

    fn start_track(&mut self, id: i64, position: f64, play: bool) -> Result<()> {
        if let Some(song) = self.online(id)? {
            let duration = song.duration;
            let connection = if play {
                Some(Connection::open(
                    self.app.clone(),
                    song,
                    position,
                    self.state.volume,
                    Preferences::read(&self.db).quality,
                )?)
            } else {
                None
            };
            self.reset_source();
            self.stream = None;
            self.remote = connection;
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
        sink.set_volume(self.state.volume);
        sink.append(decoder);
        let position = if position > 0.
            && position < duration
            && sink.try_seek(Duration::from_secs_f64(position)).is_ok()
        {
            position
        } else {
            0.
        };
        self.reset_source();
        self.state.duration = duration;
        self.sink = Some(sink);
        if play {
            self.sink.as_ref().unwrap().play();
        }
        self.state.playing = play;
        self.state.position = position;
        Ok(())
    }

    fn select(&mut self, index: usize, play: bool) -> Result<()> {
        let id = *self.state.queue.get(index).ok_or("queueChanged")?;
        self.start_track(id, 0., play)?;
        self.state.index = index;
        Ok(())
    }

    fn step(&mut self, backwards: bool, automatic: bool) -> Result<()> {
        let index = self.state.advance(backwards, automatic).ok_or("pickSong")?;
        self.select(index, true)
    }

    fn clear(&mut self) {
        self.reset_source();
        self.stream = None;
        self.state.queue.clear();
        self.state.restored = None;
        self.state.index = 0;
        self.state.position = 0.;
        self.state.playing = false;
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
                if self.remote.is_some() {
                    self.reset_source();
                }
                if self.state.reconcile(&self.db, true)? {
                    self.reset_source();
                    self.stream = None;
                }
            }
            Action::Sync => (),
            Action::Background { hidden } => self.hidden = hidden,
            Action::Play { ids, index } => {
                let id = *ids.get(index).ok_or("pickSong")?;
                self.start_track(id, 0., true)?;
                self.state.restored = None;
                self.state.queue = ids;
                self.state.index = index;
            }
            Action::Enqueue { id, next } => {
                if id < 0 {
                    self.app.state::<Service>().track(id)?;
                } else {
                    self.db.metadata(id)?;
                }
                self.state.enqueue(id, next);
            }
            Action::Jump { index } => self.select(index, true)?,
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
                } else if let Some(conn) = &self.remote {
                    conn.send(Control::Playing(!self.state.playing))?;
                } else if let Some(sink) = &self.sink {
                    if self.state.playing {
                        sink.pause();
                        self.state.position = sink.get_pos().as_secs_f64();
                    } else {
                        sink.play();
                    }
                    self.state.playing = !self.state.playing;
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
                    conn.send(Control::Seek(seconds))?
                }
                if let Some(sink) = &self.sink {
                    sink.try_seek(Duration::from_secs_f64(seconds))
                        .map_err(|_| "noSeek".to_string())?;
                }
                self.state.position = seconds;
            }
            Action::Volume { value } => {
                self.state.volume = value.clamp(0., 1.);
                if let Some(conn) = &self.remote {
                    conn.send(Control::Volume(self.state.volume))?
                }
                if let Some(sink) = &self.sink {
                    sink.set_volume(self.state.volume);
                }
            }
            Action::Mode { mode } => self.state.mode = mode,
            Action::Clear => self.clear(),
            Action::Forget { id } => {
                self.db.forget(id)?;
                if let Some(index) = self.state.queue.iter().position(|&t| t == id) {
                    self.state.queue.remove(index);
                    if self.state.queue.is_empty() {
                        self.clear();
                    } else if index == self.state.index {
                        self.reset_source();
                        self.stream = None;
                        self.state.playing = false;
                        self.state.position = 0.;
                        self.state.index %= self.state.queue.len();
                    } else if index < self.state.index {
                        self.state.index -= 1;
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
                    self.select((index + 1) % n, self.state.playing || self.state.buffering)?;
                }
                self.state.queue.remove(index);
                if index < self.state.index {
                    self.state.index -= 1;
                }
            }
        }
        Ok(())
    }

    fn notify(&mut self) {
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
            Ok(e) => e,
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
                if status.playing {
                    self.paused_since = None;
                } else if self.paused_since.get_or_insert_with(Instant::now).elapsed()
                    >= Duration::from_secs(60)
                {
                    // Preserve the cue point and queue. A later user play
                    // action reopens the same provider track at this position.
                    self.state.position = status.position;
                    self.reset_source();
                    self.notify();
                    self.save();
                    return;
                }
                let changed = self.state.buffering
                    || self.state.playing != status.playing
                    || self.state.actual_quality != status.actual
                    || self.state.available_qualities != status.options
                    || status.duration > 0. && (self.state.duration - status.duration).abs() > 0.25;
                self.state.playing = status.playing;
                self.state.buffering = false;
                self.state.position = status.position;
                self.state.actual_quality = status.actual;
                self.state.available_qualities = status.options;
                if status.duration > 0. {
                    self.state.duration = status.duration
                }
                if !changed {
                    if !self.hidden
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
            if self.remote.is_some()
                && self.state.playing
                && saved.elapsed() > Duration::from_secs(15)
            {
                self.save();
                saved = Instant::now();
            }
            let wait = if self.remote.is_some() {
                Duration::from_millis(200)
            } else if self.state.playing {
                Duration::from_millis(300)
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
                    self.notify();
                    if persist {
                        self.save();
                        saved = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.remote.is_some() {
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
