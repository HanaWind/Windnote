//! QQ Music is a separate trust domain. Only public catalogue metadata is
//! requested by Rust. Tencent's own view handles sign-in and media playback.
pub mod cache;
mod catalog;
pub mod download;
mod favorites;
pub mod playback;
pub mod session;

use crate::library::Result;
use futures_util::future::{AbortHandle, Abortable};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, State};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Artwork {
    pub cover: String,
    pub description: String,
}

impl Artwork {
    fn sanitize(&mut self) {
        self.cover = favorites::avatar(&self.cover).unwrap_or_default();
        self.description = self
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(500)
            .collect();
    }
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Membership {
    Green,
    Super,
    Regular,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Song {
    pub id: i64,
    pub mid: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub album_mid: String,
    pub vip: bool,
    pub vip_download: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<Box<Artwork>>,
}

pub(super) fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Song {
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.mid)
            || self.title.trim().is_empty()
            || [&self.title, &self.artist, &self.album]
                .iter()
                .any(|s| s.len() > 2048)
            || (!self.album_mid.is_empty() && !valid_id(&self.album_mid))
            || !self.duration.is_finite()
            || !(0.0..=604800.0).contains(&self.duration)
        {
            return Err("qqFormat".into());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Chart,
    Song,
    Album,
    Playlist,
    Singer,
    Detail,
    AlbumSongs,
    SingerSongs,
}

impl Kind {
    fn songs(self) -> bool {
        matches!(
            self,
            Self::Chart | Self::Song | Self::Detail | Self::AlbumSongs | Self::SingerSongs
        )
    }
    fn validate(self, keyword: &str, page: u16) -> Result<()> {
        if keyword.is_empty()
            || keyword.chars().count() > 100
            || !(1..=200).contains(&page)
            || matches!(self, Self::Detail | Self::SingerSongs | Self::AlbumSongs)
                && !valid_id(keyword)
            || self == Self::Detail && keyword.parse::<u64>().is_err()
            || self == Self::Chart && !matches!(keyword, "26" | "27" | "62")
        {
            return Err("invalidQuery".into());
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Page {
    items: Vec<Song>,
    name: String,
    has_more: bool,
    limited: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    art: Option<Artwork>,
}

#[derive(Default)]
struct Registry {
    last_id: i64,
    songs: HashMap<i64, Song>,
    ids: HashMap<String, i64>,
}

impl Registry {
    // Temporary negative IDs never alias positive IDs in the user's SQLite library.
    fn register(&mut self, items: &mut [Song]) -> Result<()> {
        for song in items {
            song.art = None;
            song.validate()?;
            let id = match self.ids.get(&song.mid) {
                Some(id) => *id,
                None => {
                    if self.ids.len() >= 50000 {
                        return Err("qqLimit".into());
                    }
                    self.last_id -= 1;
                    self.ids.insert(song.mid.clone(), self.last_id);
                    self.last_id
                }
            };
            song.id = id;
            if let Some(previous) = self.songs.get(&id) {
                if song.duration == 0.0 {
                    song.duration = previous.duration
                }
                if song.album.is_empty() {
                    song.album.clone_from(&previous.album)
                }
                if song.album_mid.is_empty() {
                    song.album_mid.clone_from(&previous.album_mid)
                }
            }
            self.songs.insert(id, song.clone());
        }
        Ok(())
    }
    fn clear(&mut self) {
        // Release the old account's allocation, but never reuse its IDs.
        self.ids = HashMap::new();
        self.songs = HashMap::new();
    }
}

// Each surface has one owner at a time. A new search cancels the old one,
// and logging out need not wait for a large profile to finish paginating.
#[derive(Default)]
struct Surface {
    owner: tokio::sync::Mutex<()>,
    pending: Mutex<Option<AbortHandle>>,
}
impl Surface {
    fn replace(&self, next: Option<AbortHandle>) -> Result<()> {
        let mut pending = self.pending.lock().map_err(|_| "qqUnavailable")?;
        if let Some(old) = pending.take() {
            old.abort();
        }
        *pending = next;
        Ok(())
    }

    async fn run<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        let (handle, registration) = AbortHandle::new_pair();
        self.replace(Some(handle))?;
        Abortable::new(
            async {
                let _owner = self.owner.lock().await;
                work.await
            },
            registration,
        )
        .await
        .map_err(|_| "qqClosed")?
    }

    async fn stop(&self) -> Result<()> {
        self.replace(None)?;
        drop(self.owner.lock().await);
        Ok(())
    }
}

pub struct Service {
    client: Client,
    registry: Mutex<Registry>,
    account: AtomicBool,
    auth: tokio::sync::Mutex<()>,
    profile: Surface,
    catalog: Surface,
    exports: Surface,
    download_lock: tokio::sync::Mutex<()>,
    playback: tokio::sync::Mutex<()>,
}
impl Service {
    pub fn new() -> reqwest::Result<Self> {
        Ok(Self {
            client: Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .pool_max_idle_per_host(2)
                .pool_idle_timeout(Duration::from_secs(25))
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(14))
                .build()?,
            registry: Mutex::default(),
            account: AtomicBool::default(),
            auth: tokio::sync::Mutex::new(()),
            profile: Surface::default(),
            catalog: Surface::default(),
            exports: Surface::default(),
            download_lock: tokio::sync::Mutex::new(()),
            playback: tokio::sync::Mutex::new(()),
        })
    }
    pub fn track(&self, id: i64) -> Result<Song> {
        self.registry
            .lock()
            .map_err(|_| "qqUnavailable")?
            .songs
            .get(&id)
            .cloned()
            .ok_or_else(|| "qqExpired".into())
    }
    pub(crate) fn register(&self, items: &mut [Song]) -> Result<()> {
        self.registry
            .lock()
            .map_err(|_| "qqUnavailable")?
            .register(items)
    }
}

#[tauri::command]
pub async fn qq_sidebar_art(
    service: State<'_, Service>,
    ids: Vec<String>,
) -> Result<HashMap<String, Artwork>> {
    catalog::sidebar_art(&service.client, &ids).await
}

#[tauri::command]
pub async fn qq_query(
    app: AppHandle,
    service: State<'_, Service>,
    kind: Kind,
    keyword: String,
    page: u16,
) -> Result<Page> {
    let keyword = keyword.trim();
    kind.validate(keyword, page)?;
    let connected = service.account.load(Ordering::Acquire);
    let mut result = match kind {
        Kind::Chart => catalog::chart(&service.client, keyword, page).await?,
        Kind::Detail => match catalog::playlist(&service.client, keyword, page).await {
            Ok(p) if !p.items.is_empty() || !connected => p,
            _ if connected => session::browse(&app, &service, kind, keyword, page).await?,
            Ok(p) => p,
            Err(e) => return Err(e),
        },
        Kind::AlbumSongs | Kind::SingerSongs => {
            match catalog::collection(&service.client, kind, keyword, page).await {
                Ok(p) if !p.items.is_empty() => p,
                _ => session::browse(&app, &service, kind, keyword, page).await?,
            }
        }
        _ if connected => session::browse(&app, &service, kind, keyword, page).await?,
        _ => match catalog::search(&service.client, kind, keyword, page).await {
            Ok(p) => p,
            Err(e) if page > 1 => return Err(e),
            Err(_) if kind == Kind::Playlist => return Err("qqSignIn".into()),
            Err(_) => catalog::suggest(&service.client, kind, keyword).await?,
        },
    };
    if kind.songs() {
        service.register(&mut result.items)?
    } else {
        for item in &mut result.items {
            if let Some(art) = &mut item.art {
                art.sanitize();
            }
        }
    }
    if let Some(art) = &mut result.art {
        art.sanitize();
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_request_or_logout_releases_a_busy_surface() {
        tauri::async_runtime::block_on(async {
            let surface = std::sync::Arc::new(Surface::default());
            for stop in [false, true] {
                let worker = surface.clone();
                let (tx, rx) = tokio::sync::oneshot::channel();
                let task = tauri::async_runtime::spawn(async move {
                    worker
                        .run(async {
                            let _ = tx.send(());
                            std::future::pending::<Result<()>>().await
                        })
                        .await
                });
                rx.await.unwrap();
                tokio::time::timeout(Duration::from_secs(2), async {
                    if stop {
                        surface.stop().await.unwrap();
                    } else {
                        assert_eq!(surface.run(async { Ok(7) }).await.unwrap(), 7);
                    }
                    assert_eq!(task.await.unwrap().unwrap_err(), "qqClosed");
                })
                .await
                .unwrap();
            }
        });
    }
    #[test]
    fn identifiers_are_not_urls() {
        assert!(Kind::Song.validate("红 / Blue", 1).is_ok());
        assert!(Kind::Detail.validate("12/3", 1).is_err());
        for bad in ["", "../evil", "https://y.qq.com", "x?y", "abc\n", "id'"] {
            assert!(!valid_id(bad))
        }
        assert!(Kind::AlbumSongs.validate("003Wyj", 0).is_err());
    }
    #[test]
    fn remote_registry_keeps_rich_metadata_and_never_reuses_signed_out_ids() {
        let mut registry = Registry::default();
        let mut row = Song {
            mid: "m123".into(),
            title: "Test".into(),
            duration: 207.,
            ..Default::default()
        };
        registry.register(std::slice::from_mut(&mut row)).unwrap();
        assert_eq!(row.id, -1);
        row.duration = 0.;
        registry.register(std::slice::from_mut(&mut row)).unwrap();
        assert_eq!(row.duration, 207.);
        registry.clear();
        registry.register(std::slice::from_mut(&mut row)).unwrap();
        assert_eq!(row.id, -2);
    }
}
