use crate::{
    preferences::{Language, Preferences},
    qq::Song,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageReader;
use lofty::{prelude::*, read_from_path};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{
    collections::HashSet,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Emitter, Manager, State};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
pub struct Database(Arc<Mutex<Connection>>);

fn db_error(_: rusqlite::Error) -> String {
    "dbFailed".into()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    id: i64,
    title: String,
    artist: String,
    album: String,
    album_mid: String,
    duration: f64,
    liked: bool,
    mid: Option<String>,
    has_cover: bool,
    accent: Option<String>,
}

#[derive(Serialize)]
pub struct Playlist {
    id: i64,
    name: String,
    tracks: Vec<i64>,
}

#[derive(Serialize)]
pub struct Library {
    tracks: Vec<Track>,
    playlists: Vec<Playlist>,
}

#[derive(Default, Clone, Serialize)]
pub struct Report {
    added: usize,
    updated: usize,
    skipped: usize,
    filtered: usize,
    cancelled: bool,
}

#[derive(Default)]
pub struct Scanner {
    busy: AtomicBool,
    cancel: AtomicBool,
}

struct LocalFile {
    path: String,
    title: String,
    artist: String,
    album: String,
    duration: f64,
    cover: Option<Vec<u8>>,
    accent: Option<String>,
}

impl Database {
    pub fn open(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS tracks (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               path TEXT COLLATE NOCASE UNIQUE, mid TEXT UNIQUE,
               title TEXT NOT NULL, artist TEXT NOT NULL, album TEXT NOT NULL DEFAULT '',
               duration REAL NOT NULL DEFAULT 0, liked INTEGER NOT NULL DEFAULT 0,
               cover BLOB, accent TEXT, album_mid TEXT NOT NULL DEFAULT '',
               CHECK ((path IS NULL) <> (mid IS NULL))
             );
             CREATE TABLE IF NOT EXISTS playlists (
               id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE
             );
             CREATE TABLE IF NOT EXISTS members (
               list_id INTEGER REFERENCES playlists(id) ON DELETE CASCADE,
               track_id INTEGER REFERENCES tracks(id) ON DELETE CASCADE,
               PRIMARY KEY (list_id, track_id)
             );
             CREATE TRIGGER IF NOT EXISTS clean_remote_links AFTER DELETE ON members
             BEGIN
               DELETE FROM tracks WHERE id=OLD.track_id AND mid IS NOT NULL AND liked=0
                 AND NOT EXISTS (SELECT 1 FROM members WHERE track_id=OLD.track_id);
             END;
             CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        if !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('tracks') WHERE name='album_mid')",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            conn.execute(
                "ALTER TABLE tracks ADD COLUMN album_mid TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| "libraryBusy".into())
    }

    pub fn setting(&self, name: &str) -> Result<Option<String>> {
        self.lock()?
            .query_row("SELECT value FROM settings WHERE name=?1", [name], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_error)
    }

    pub fn save(&self, name: &str, value: &str) -> Result<()> {
        self.lock()?
            .execute(
                "INSERT OR REPLACE INTO settings(name, value) VALUES (?1,?2)",
                [name, value],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn file(&self, id: i64) -> Result<(PathBuf, f64)> {
        self.lock()?
            .query_row(
                "SELECT path,duration FROM tracks WHERE id=?1 AND path IS NOT NULL",
                [id],
                |row| Ok((PathBuf::from(row.get::<_, String>(0)?), row.get(1)?)),
            )
            .map_err(|_| "missingFile".into())
    }

    pub fn metadata(&self, id: i64) -> Result<(String, String)> {
        self.lock()?
            .query_row("SELECT title,artist FROM tracks WHERE id=?1", [id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(db_error)
    }

    pub fn remote(&self, id: i64) -> Result<Option<Song>> {
        self.lock()?.query_row("SELECT mid,title,artist,album,duration,album_mid FROM tracks WHERE id=?1 AND mid IS NOT NULL",[id],
            |row|Ok(Song {id,mid:row.get(0)?,title:row.get(1)?,artist:row.get(2)?,album:row.get(3)?,duration:row.get(4)?,album_mid:row.get(5)?,..Default::default()}))
            .optional().map_err(db_error)
    }

    pub fn queue_members(&self, ids: &[i64], local_only: bool) -> Result<HashSet<i64>> {
        let db = self.lock()?;
        let mut exists = db
            .prepare_cached("SELECT 1 FROM tracks WHERE id=?1 AND (?2=0 OR mid IS NULL)")
            .map_err(db_error)?;
        let mut members = HashSet::new();
        for &id in ids {
            if id > 0 && exists.exists(params![id, local_only]).map_err(db_error)? {
                members.insert(id);
            }
        }
        Ok(members)
    }

    fn library(&self) -> Result<Library> {
        let db = self.lock()?;
        let mut stmt = db
            .prepare(
                "SELECT id,title,artist,album,duration,liked,mid,cover IS NOT NULL,accent,album_mid
             FROM tracks ORDER BY id DESC",
            )
            .map_err(db_error)?;
        let tracks = stmt
            .query_map([], |row| {
                Ok(Track {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    artist: row.get(2)?,
                    album: row.get(3)?,
                    duration: row.get(4)?,
                    liked: row.get(5)?,
                    mid: row.get(6)?,
                    has_cover: row.get(7)?,
                    accent: row.get(8)?,
                    album_mid: row.get(9)?,
                })
            })
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        let mut stmt = db
            .prepare("SELECT id,name FROM playlists ORDER BY id DESC")
            .map_err(db_error)?;
        let mut members = db
            .prepare("SELECT track_id FROM members WHERE list_id=?1 ORDER BY rowid")
            .map_err(db_error)?;
        let playlists = stmt
            .query_map([], |row| {
                let id: i64 = row.get(0)?;
                let tracks = members
                    .query_map([id], |row| row.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(Playlist {
                    id,
                    name: row.get(1)?,
                    tracks,
                })
            })
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        Ok(Library { tracks, playlists })
    }

    fn upsert(&self, track: LocalFile, like: bool) -> Result<bool> {
        let db = self.lock()?;
        let p = params![
            track.path,
            track.title,
            track.artist,
            track.album,
            track.duration,
            like,
            track.cover,
            track.accent
        ];
        if db
            .execute(
                "INSERT INTO tracks(path,title,artist,album,duration,liked,cover,accent)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(path) DO NOTHING",
                p,
            )
            .map_err(db_error)?
            == 1
        {
            return Ok(true);
        }
        db.execute(
            "UPDATE tracks SET title=?2,artist=?3,album=?4,duration=?5,
            liked=(liked OR ?6),cover=?7,accent=?8 WHERE path=?1",
            p,
        )
        .map_err(db_error)?;
        Ok(false)
    }

    fn scan(
        &self,
        folders: Vec<PathBuf>,
        like: bool,
        min_seconds: u16,
        scanner: &Scanner,
        progress: impl Fn(&Report),
    ) -> Result<Report> {
        let mut report = Report::default();
        let mut pending = folders;
        let mut visited = HashSet::new();
        let mut tick = std::time::Instant::now();
        while let Some(file) = pending.pop() {
            if scanner.cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                break;
            }
            if tick.elapsed().as_millis() >= 220 {
                progress(&report);
                tick = std::time::Instant::now()
            }
            let Ok(info) = file.symlink_metadata() else {
                report.skipped += 1;
                continue;
            };
            // Junctions and symbolic links can lead outside the selected folder or back into it.
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&info) & 0x400 != 0 {
                continue;
            }
            if info.is_symlink() {
                continue;
            }
            if info.is_dir() {
                if !visited.insert(file.clone()) {
                    continue;
                }
                match std::fs::read_dir(&file) {
                    Ok(entries) => {
                        let start = pending.len();
                        for entry in entries {
                            if scanner.cancel.load(Ordering::Relaxed) {
                                report.cancelled = true;
                                break;
                            }
                            match entry {
                                Ok(e)
                                    if e.file_type().is_ok_and(|t| t.is_dir())
                                        || supported(&e.path()) =>
                                {
                                    pending.push(e.path())
                                }
                                Ok(_) => (),
                                Err(_) => report.skipped += 1,
                            }
                        }
                        pending[start..].sort_unstable();
                    }
                    Err(_) => report.skipped += 1,
                }
                continue;
            }
            if !info.is_file() || !supported(&file) {
                continue;
            }
            let track = match local_file(&file, min_seconds) {
                Ok(Some(track)) => track,
                Ok(None) => {
                    report.filtered += 1;
                    continue;
                }
                Err(()) => {
                    report.skipped += 1;
                    continue;
                }
            };
            if self.upsert(track, like)? {
                report.added += 1;
            } else {
                report.updated += 1;
            }
        }
        Ok(report)
    }

    fn favorite(&self, id: i64, liked: bool) -> Result<()> {
        let db = self.lock()?;
        db.execute("UPDATE tracks SET liked=?1 WHERE id=?2", params![liked, id])
            .map_err(db_error)?;
        db.execute(
            "DELETE FROM tracks WHERE id=?1 AND mid IS NOT NULL AND liked=0
          AND NOT EXISTS(SELECT 1 FROM members WHERE track_id=?1)",
            [id],
        )
        .map_err(db_error)?;
        Ok(())
    }

    // Only remove the index entry and its list memberships, never the source file.
    pub fn forget(&self, id: i64) -> Result<()> {
        self.lock()?
            .execute("DELETE FROM tracks WHERE id=?1 AND path IS NOT NULL", [id])
            .map_err(db_error)?;
        Ok(())
    }

    fn store_online(db: &Connection, song: &Song, liked: bool) -> Result<i64> {
        song.validate()?;
        db.query_row(
            "INSERT INTO tracks(mid,title,artist,album,duration,album_mid,liked)
             VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(mid) DO UPDATE SET title=?2, artist=?3,
             album=COALESCE(NULLIF(?4,''),album), duration=COALESCE(NULLIF(?5,0),duration),
             album_mid=COALESCE(NULLIF(?6,''),album_mid), liked=(liked OR ?7) RETURNING id",
            params![
                song.mid,
                song.title,
                song.artist,
                song.album,
                song.duration,
                song.album_mid,
                liked
            ],
            |row| row.get(0),
        )
        .map_err(db_error)
    }

    pub(crate) fn add_remote(&self, song: Song) -> Result<()> {
        let db = self.lock()?;
        Self::store_online(&db, &song, true)?;
        Ok(())
    }
}

const EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "mp4"];

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|t| t.eq_ignore_ascii_case(ext)))
}

fn local_file(path: &Path, min_seconds: u16) -> std::result::Result<Option<LocalFile>, ()> {
    let tag_file = read_from_path(path).map_err(|_| ())?;
    let tag = tag_file.primary_tag().or_else(|| tag_file.first_tag());
    let duration = tag_file.properties().duration().as_secs_f64();
    if duration <= 0.0 {
        return Err(());
    }
    if duration < f64::from(min_seconds) {
        return Ok(None);
    }
    let stem = path.file_stem().and_then(|v| v.to_str()).ok_or(())?;
    let (by, title) = stem.split_once(" - ").unwrap_or(("未知歌手", stem));
    let (cover, accent) = tag
        .and_then(|t| t.pictures().first())
        .and_then(|p| artwork(p.data()))
        .unzip();
    Ok(Some(LocalFile {
        path: path.to_str().ok_or(())?.to_string(),
        title: tag
            .and_then(|t| t.title())
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| title.into(), |s| s.into_owned()),
        artist: tag
            .and_then(|t| t.artist())
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| by.into(), |s| s.into_owned()),
        album: tag.and_then(|t| t.album()).unwrap_or_default().into_owned(),
        duration,
        cover,
        accent,
    }))
}

// Cache a bounded thumbnail, never the original artwork or audio bytes.
fn artwork(data: &[u8]) -> Option<(Vec<u8>, String)> {
    if data.len() > 12 * 1024 * 1024 {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(5000);
    limits.max_image_height = Some(5000);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let thumb = reader.decode().ok()?.thumbnail(480, 480).into_rgb8();
    let mut mean = [0u64; 3];
    for px in thumb.pixels() {
        for (sum, value) in mean.iter_mut().zip(px.0) {
            *sum += value as u64;
        }
    }
    let len = thumb.pixels().len().max(1) as u64;
    let [r, g, b] = mean.map(|v| (v / len).clamp(35, 225));
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 82)
        .encode_image(&thumb)
        .ok()?;
    Some((buf, format!("#{r:02x}{g:02x}{b:02x}")))
}

#[tauri::command]
pub fn library(db: State<'_, Database>) -> Result<Library> {
    db.library()
}

#[tauri::command]
pub async fn import_audio(window: tauri::Window, like: bool) -> Result<Option<Report>> {
    let prefs = Preferences::read(&window.state::<Database>());
    let folders = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title(if prefs.language == Language::En {
            "Choose music folders"
        } else {
            "选择音乐文件夹"
        })
        .pick_folders()
        .await;
    let Some(folders) = folders else {
        return Ok(None);
    };
    let paths = folders.into_iter().map(|f| f.path().to_owned()).collect();
    scan_folders(window.app_handle().clone(), paths, like)
        .await
        .map(Some)
}

#[tauri::command]
pub fn cancel_scan(scanner: State<'_, Scanner>) {
    scanner.cancel.store(true, Ordering::Relaxed);
}

pub async fn scan_folders(app: AppHandle, paths: Vec<PathBuf>, like: bool) -> Result<Report> {
    let scanner = app.state::<Scanner>();
    if scanner.busy.swap(true, Ordering::AcqRel) {
        return Err("scanBusy".into());
    }
    scanner.cancel.store(false, Ordering::Relaxed);
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db = worker.state::<Database>();
        let min = Preferences::read(&db).min_seconds;
        let _ = worker.emit_to(
            tauri::EventTarget::webview("main"),
            "scan-progress",
            Report::default(),
        );
        db.scan(paths, like, min, &worker.state::<Scanner>(), |report| {
            let _ = worker.emit_to(tauri::EventTarget::webview("main"), "scan-progress", report);
        })
    })
    .await
    .map_err(|_| "scanFailed".to_string());
    scanner.busy.store(false, Ordering::Release);
    result?
}

#[tauri::command]
pub fn cover(db: State<'_, Database>, id: i64) -> Result<String> {
    let bytes: Vec<u8> = db
        .lock()?
        .query_row("SELECT cover FROM tracks WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .map_err(db_error)?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    file_name: String,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration: f64,
    bitrate: Option<u32>,
    sample_rate: Option<u32>,
    bit_depth: Option<u8>,
}

// Read technical fields only on demand. Never send the local directory or
// substitute the scanner's filename-based title for a missing metadata tag.
fn inspect_audio(path: &Path) -> Result<AudioInfo> {
    let file = lofty::probe::Probe::open(path)
        .map_err(|_| "missingFile")?
        .options(lofty::config::ParseOptions::new().read_cover_art(false))
        .read()
        .map_err(|_| "decode")?;
    let tags = file.primary_tag().into_iter().chain(file.tags());
    let prop = file.properties();
    let value = |key: ItemKey| {
        tags.clone()
            .find_map(|tag| {
                tag.get_string(&key)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
            })
            .map(str::to_owned)
    };
    Ok(AudioInfo {
        file_name: path
            .file_name()
            .ok_or("missingFile")?
            .to_string_lossy()
            .into_owned(),
        title: value(ItemKey::TrackTitle),
        artist: value(ItemKey::TrackArtist),
        album: value(ItemKey::AlbumTitle),
        duration: prop.duration().as_secs_f64(),
        bitrate: prop
            .audio_bitrate()
            .or_else(|| prop.overall_bitrate())
            .filter(|v| *v > 0),
        sample_rate: prop.sample_rate().filter(|v| *v > 0),
        bit_depth: prop.bit_depth().filter(|v| *v > 0),
    })
}

#[tauri::command]
pub async fn reveal_file(db: State<'_, Database>, id: i64) -> Result<()> {
    // Only an existing local library entry may be revealed. The WebView
    // never supplies a path or receives the parent directory.
    let (path, _) = db.file(id)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_absolute() || !path.is_file() {
            return Err("missingFile".into());
        }
        #[cfg(windows)]
        return with_shell_item(&path, |item| {
            // SAFETY: the absolute item remains valid until the call returns.
            // With zero child IDs Explorer selects the file in its parent.
            unsafe {
                windows_sys::Win32::UI::Shell::SHOpenFolderAndSelectItems(
                    item,
                    0,
                    std::ptr::null(),
                    0,
                ) >= 0
            }
        });
        #[cfg(not(windows))]
        Err("desktopOnly".into())
    })
    .await
    .map_err(|_| "failure".to_string())?
}

#[cfg(windows)]
fn with_shell_item(
    path: &Path,
    select: impl FnOnce(*const windows_sys::Win32::UI::Shell::Common::ITEMIDLIST) -> bool,
) -> Result<()> {
    use std::{
        os::windows::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::SHParseDisplayName,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a blocking worker owns this COM apartment for the whole synchronous
    // operation. Both S_OK and S_FALSE require balancing CoUninitialize.
    unsafe {
        if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return Err("failure".into());
        }
        let mut item = null_mut();
        let parsed = SHParseDisplayName(wide.as_ptr(), null_mut(), &mut item, 0, null_mut());
        let ok = parsed >= 0 && !item.is_null() && select(item);
        CoTaskMemFree(item.cast());
        CoUninitialize();
        if ok { Ok(()) } else { Err("failure".into()) }
    }
}

#[tauri::command]
pub async fn audio_info(db: State<'_, Database>, id: i64) -> Result<AudioInfo> {
    let (path, _) = db.file(id)?;
    tauri::async_runtime::spawn_blocking(move || inspect_audio(&path))
        .await
        .map_err(|_| "decode".to_string())?
}

#[tauri::command]
pub async fn lyrics(db: State<'_, Database>, id: i64) -> Result<String> {
    let path = db.file(id)?.0.with_extension("lrc");
    tauri::async_runtime::spawn_blocking(move || {
        use std::io::Read;
        let mut text = String::new();
        if let Ok(file) = std::fs::File::open(path) {
            file.take(512 * 1024)
                .read_to_string(&mut text)
                .map_err(|_| "lyricsFormat".to_string())?;
        }
        Ok(text)
    })
    .await
    .map_err(|_| "lyricsFailed".to_string())?
}

#[tauri::command]
pub fn set_liked(db: State<'_, Database>, id: i64, liked: bool) -> Result<()> {
    db.favorite(id, liked)
}

#[tauri::command]
pub fn pin_song(db: State<'_, Database>, song: Song) -> Result<()> {
    db.add_remote(song)
}

#[tauri::command]
pub fn create_playlist(db: State<'_, Database>, name: String) -> Result<i64> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 50 {
        return Err("nameLength".into());
    }
    let db = db.lock()?;
    if db
        .execute("INSERT OR IGNORE INTO playlists(name) VALUES (?1)", [name])
        .map_err(db_error)?
        == 0
    {
        return Err("duplicateName".into());
    }
    Ok(db.last_insert_rowid())
}

#[tauri::command]
pub fn delete_playlist(db: State<'_, Database>, id: i64) -> Result<()> {
    db.lock()?
        .execute("DELETE FROM playlists WHERE id=?1", [id])
        .map_err(db_error)?;
    Ok(())
}

#[tauri::command]
pub fn add_online_to_list(db: State<'_, Database>, playlist: i64, song: Song) -> Result<i64> {
    song.validate()?;
    let mut conn = db.lock()?;
    let tx = conn.transaction().map_err(db_error)?;
    let id = Database::store_online(&tx, &song, false)?;
    tx.execute(
        "INSERT OR IGNORE INTO members(list_id,track_id) VALUES(?1,?2)",
        [playlist, id],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(id)
}

#[tauri::command]
pub fn membership(db: State<'_, Database>, playlist: i64, track: i64, add: bool) -> Result<()> {
    let query = if add {
        "INSERT OR IGNORE INTO members(list_id,track_id) VALUES(?1,?2)"
    } else {
        "DELETE FROM members WHERE list_id=?1 AND track_id=?2"
    };
    db.lock()?
        .execute(query, [playlist, track])
        .map_err(db_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open(Connection::open_in_memory().unwrap()).unwrap()
    }

    #[test]
    fn m0_library_gets_album_metadata_without_changing_saved_ids() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE tracks(id INTEGER PRIMARY KEY AUTOINCREMENT,path TEXT UNIQUE,mid TEXT UNIQUE,
            title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL DEFAULT '',duration REAL NOT NULL DEFAULT 0,
            liked INTEGER NOT NULL DEFAULT 0,cover BLOB,accent TEXT);
            INSERT INTO tracks(id,mid,title,artist,liked) VALUES(12,'m123','A','B',1);").unwrap();
        let db = Database::open(conn).unwrap();
        let mut song = db.remote(12).unwrap().unwrap();
        assert!(song.album_mid.is_empty());
        song.album_mid = "A12".to_string();
        song.duration = 165.;
        db.add_remote(song).unwrap();
        let library = db.library().unwrap();
        let row = &library.tracks[0];
        assert_eq!(library.tracks.len(), 1);
        assert_eq!(
            (row.id, row.album_mid.as_str(), row.duration, row.liked),
            (12, "A12", 165., true)
        );
    }

    fn silence(seconds: u32) -> Vec<u8> {
        let samples = 16000 * seconds;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(samples.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(samples.to_le_bytes());
        bytes.resize(bytes.len() + samples as usize, 0);
        bytes
    }

    #[test]
    fn folder_scan_recurses_filters_at_boundary_and_honors_cancellation() {
        let root = std::env::temp_dir().join(format!("windnote-scan-{}", fastrand::u64(..)));
        let nested = root.join("A").join("B");
        std::fs::create_dir_all(&nested).unwrap();
        let files = [
            (root.join("short.wav"), silence(59)),
            (nested.join("exact.WAV"), silence(60)),
            (nested.join("long.wav"), silence(61)),
            (nested.join("not-a-song.mp3"), vec![0, 1, 2]),
            (root.join("notes.txt"), vec![7, 8]),
        ];
        for (file, bytes) in &files {
            std::fs::write(file, bytes).unwrap();
        }
        let db = db();
        let scanner = Scanner::default();
        let report = db
            .scan(
                vec![root.clone(), nested.clone()],
                false,
                60,
                &scanner,
                |_| {},
            )
            .unwrap();
        assert_eq!(
            (
                report.added,
                report.updated,
                report.filtered,
                report.skipped
            ),
            (2, 0, 1, 1)
        );
        assert!(
            db.library()
                .unwrap()
                .tracks
                .iter()
                .all(|t| t.duration >= 60.)
        );
        scanner.cancel.store(true, Ordering::Relaxed);
        assert!(
            db.scan(vec![root.clone()], true, 0, &scanner, |_| {})
                .unwrap()
                .cancelled
        );
        assert_eq!(db.library().unwrap().tracks.len(), 2);
        // Import the short track on a second scan. Metadata refreshes must
        // retain the original insertion order, even for files scanned again.
        let ids = || {
            db.library()
                .unwrap()
                .tracks
                .into_iter()
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        let before = ids();
        let second = db
            .scan(vec![root.clone()], false, 0, &Scanner::default(), |_| {})
            .unwrap();
        assert_eq!((second.added, second.updated), (1, 2));
        let after = ids();
        assert!(after[0] > before[0]);
        assert_eq!(after[1..], before);
        for (file, _) in files {
            std::fs::remove_file(file).unwrap()
        }
        std::fs::remove_dir(nested).unwrap();
        std::fs::remove_dir(root.join("A")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn local_file_is_a_single_shell_item_even_with_spaces_and_commas() {
        let file = std::env::temp_dir().join(format!("Windnote 空白, {}.wav", fastrand::u64(..)));
        std::fs::write(&file, silence(1)).unwrap();
        let parsed = with_shell_item(&file, |item| !item.is_null());
        std::fs::remove_file(file).unwrap();
        parsed.unwrap();
    }

    #[test]
    fn audio_details_use_the_tag_title_not_the_filename() {
        use lofty::tag::{Accessor, Tag, TagExt, TagType};
        let file = std::env::temp_dir().join(format!("windnote-{}.wav", fastrand::u64(..)));
        std::fs::write(&file, silence(1)).unwrap();
        let mut tag = Tag::new(TagType::RiffInfo);
        tag.set_title("Recorded title".into());
        tag.set_artist("Test artist".into());
        tag.set_album("Test album".into());
        tag.save_to_path(&file, lofty::config::WriteOptions::default())
            .unwrap();
        let info = inspect_audio(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(info.title.as_deref(), Some("Recorded title"));
        assert_eq!(info.artist.as_deref(), Some("Test artist"));
        assert_eq!(info.album.as_deref(), Some("Test album"));
        assert!((info.duration - 1.0).abs() < 0.001);
    }

    #[test]
    fn wav_import_deduplicates_preserves_likes_and_leaves_original_intact() {
        let dir = std::env::temp_dir().join(format!("windnote-test-{}", fastrand::u64(..)));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("歌手 - 静音.wav");
        let bytes = silence(1);
        std::fs::write(&file, &bytes).unwrap();
        let info = inspect_audio(&file).unwrap();
        assert_eq!(info.file_name, "歌手 - 静音.wav");
        assert!(info.title.is_none() && info.artist.is_none());
        assert_eq!(info.sample_rate, Some(8000));
        assert_eq!(info.bit_depth, Some(16));
        assert_eq!(info.bitrate, Some(128));
        assert!(
            !serde_json::to_string(&info)
                .unwrap()
                .contains("windnote-test-")
        );
        let db = db();
        let first = db
            .scan(
                vec![dir.clone(), dir.join("absent.mp3"), dir.clone()],
                true,
                0,
                &Scanner::default(),
                |_| {},
            )
            .unwrap();
        assert_eq!((first.added, first.skipped), (1, 1));
        assert_eq!(
            db.scan(vec![dir.clone()], false, 1, &Scanner::default(), |_| {})
                .unwrap()
                .updated,
            1
        );
        let all = db.library().unwrap();
        assert_eq!(all.tracks.len(), 1);
        let t = &all.tracks[0];
        assert_eq!((&*t.title, &*t.artist, t.liked), ("静音", "歌手", true));
        assert!((t.duration - 1.0).abs() < 0.001);
        assert!(
            !serde_json::to_string(&all)
                .unwrap()
                .contains("windnote-test-")
        );
        let decoder = rodio::Decoder::try_from(std::fs::File::open(&file).unwrap()).unwrap();
        assert_eq!(decoder.count(), 8000);
        db.forget(t.id).unwrap();
        assert!(db.library().unwrap().tracks.is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn remote_pin_has_no_path_and_survives_while_on_a_playlist() {
        let db = db();
        let track = Song {
            mid: "q000a".into(),
            title: "收藏".into(),
            artist: "测试".into(),
            ..Default::default()
        };
        db.add_remote(track.clone()).unwrap();
        db.add_remote(track).unwrap();
        let all = db.library().unwrap();
        assert_eq!(all.tracks.len(), 1);
        let id = all.tracks[0].id;
        assert!(db.file(id).is_err());
        db.lock()
            .unwrap()
            .execute("INSERT INTO playlists(id,name) VALUES (1,'测试')", [])
            .unwrap();
        db.lock()
            .unwrap()
            .execute("INSERT INTO members VALUES (1,?1)", [id])
            .unwrap();
        db.favorite(id, false).unwrap();
        let all = db.library().unwrap();
        assert!(!all.tracks[0].liked);
        assert_eq!(all.playlists[0].tracks, vec![id]);
        db.lock()
            .unwrap()
            .execute("DELETE FROM playlists WHERE id=1", [])
            .unwrap();
        let all = db.library().unwrap();
        assert!(all.tracks.is_empty() && all.playlists.is_empty());
    }
    #[test]
    fn cover_is_resized_and_color_is_bounded() {
        let image = image::RgbImage::from_pixel(800, 600, image::Rgb([0, 100, 255]));
        let mut data = Cursor::new(vec![]);
        image.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let (thumb, color) = artwork(data.get_ref()).unwrap();
        assert_eq!(color, "#2364e1");
        let decoded = image::load_from_memory(&thumb).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (480, 360));
        assert!(artwork(&[0, 1, 2]).is_none());
    }
}
