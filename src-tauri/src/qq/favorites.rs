//! Read the signed-in user's favourites in pages. Keep the rendered preview as
//! a fallback on network failure, access limitations or changed provider fields.
use super::{Song, session::evaluate};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tauri::{Url, Webview};
use tokio::time::{sleep, timeout};

const API: &str = include_str!("favorites.js");
const MAX_TRACKS: usize = 10000;

#[derive(Deserialize)]
struct ListInfo {
    mid: String,
    #[serde(flatten)]
    art: super::Artwork,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Batch {
    artwork: Vec<ListInfo>,
    membership: super::Membership,
    phase: String,
    name: String,
    avatar: String,
    items: Vec<Song>,
    total: usize,
    more: bool,
    limited: bool,
}

#[derive(Default)]
pub(super) struct Favorites {
    pub artwork: std::collections::HashMap<String, super::Artwork>,
    pub membership: super::Membership,
    pub name: String,
    pub avatar: String,
    pub items: Vec<Song>,
    pub total: usize,
    pub limited: bool,
    pub verified: bool,
    seen: HashSet<String>,
}

impl Favorites {
    fn push(&mut self, packet: Batch) -> bool {
        for mut item in packet.artwork.into_iter().take(500) {
            if super::valid_id(&item.mid) {
                item.art.sanitize();
                self.artwork.insert(item.mid, item.art);
            }
        }
        if packet.membership != super::Membership::Unknown {
            self.membership = packet.membership;
        }
        if !packet.name.is_empty() {
            self.name = packet.name.chars().take(80).collect();
        }
        if let Some(url) = avatar(&packet.avatar) {
            self.avatar = url;
        }
        if packet.phase != "ok" {
            self.limited = true;
            return false;
        }
        self.verified = true;
        self.total = self.total.max(packet.total);
        self.limited |= packet.limited;
        let before = self.items.len();
        for song in packet.items {
            if song.validate().is_err() || self.items.len() >= MAX_TRACKS {
                self.limited = true;
                continue;
            }
            if self.seen.insert(song.mid.clone()) {
                self.items.push(song);
            }
        }
        if packet.more && self.items.len() > before && self.items.len() < MAX_TRACKS {
            return true;
        }
        self.limited |= packet.more || self.total > self.items.len();
        false
    }
    pub fn merge(&mut self, preview: Vec<Song>, preview_limited: bool) {
        if !self.verified {
            self.limited = preview_limited;
            self.items = preview;
            return;
        }
        // Keep playable preview items even when the service omits a row
        // further down a restricted or partially loaded list.
        for item in preview {
            if self.seen.insert(item.mid.clone()) {
                self.items.push(item);
                self.limited = true;
            }
        }
    }
}

pub(super) fn avatar(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > 2048 {
        return None;
    }
    let mut url = Url::parse("https://y.qq.com/").ok()?.join(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if !matches!(host, "y.gtimg.cn" | "qpic.y.qq.com")
        && !["qlogo.cn", "qpic.cn"]
            .iter()
            .any(|h| host == *h || host.ends_with(&format!(".{h}")))
    {
        return None;
    }
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    Some(url.into())
}

async fn page(view: &Webview, request: Value) -> Option<Batch> {
    let mut response: Batch = evaluate(view, API, request).await.ok()?;
    while response.phase == "waiting" {
        sleep(Duration::from_millis(150)).await;
        response = evaluate(view, API, json!({"op":"poll"})).await.ok()?;
    }
    Some(response)
}

pub(super) async fn load(
    view: &Webview,
    preview: Vec<Song>,
    partial: bool,
    created: Option<&Song>,
    name: &str,
) -> Favorites {
    let mut out = Favorites::default();
    let mut request = json!({"op":"favorites","profile":true,"created":created.map(|p|p.mid.as_str()),"name":name,
        "preview":preview.iter().take(10).map(|s|s.mid.as_str()).collect::<Vec<_>>()});
    loop {
        let Ok(Some(batch)) = timeout(Duration::from_secs(18), page(view, request)).await else {
            out.limited = true;
            break;
        };
        if !out.push(batch) {
            break;
        }
        request = json!({"op":"next"});
    }
    out.merge(preview, partial);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(id: usize) -> Song {
        Song {
            mid: format!("id{id}"),
            title: format!("Track {id}"),
            ..Default::default()
        }
    }
    fn page_of(start: usize, end: usize, more: bool) -> Batch {
        Batch {
            phase: "ok".into(),
            items: (start..end).map(song).collect(),
            total: 217,
            more,
            ..Default::default()
        }
    }
    #[test]
    fn pages_replace_a_ten_track_preview_without_duplicates() {
        let mut out = Favorites::default();
        assert!(out.push(page_of(0, 100, true)));
        assert!(out.push(page_of(99, 199, true)));
        assert!(!out.push(page_of(199, 217, false)));
        out.merge((0..10).map(song).collect(), true);
        assert_eq!(out.items.len(), 217);
        assert_eq!(out.items.last().unwrap().mid, "id216");
        assert!(!out.limited);
    }
    #[test]
    fn repeated_or_failed_pages_stop_and_preserve_available_tracks() {
        let mut out = Favorites::default();
        assert!(out.push(page_of(0, 100, true)));
        assert!(!out.push(page_of(0, 100, true)));
        out.merge(vec![song(0), song(199)], true);
        assert_eq!(out.items.len(), 101);
        assert!(out.limited);
        let mut fallback = Favorites::default();
        assert!(!fallback.push(Batch::default()));
        fallback.merge(vec![song(1)], true);
        assert_eq!(fallback.items.len(), 1);
        assert!(fallback.limited);
    }
    #[test]
    fn avatars_must_be_https_images_from_qq_image_hosts() {
        assert!(avatar("https://qpic.y.qq.com/music_cover/sample/300").is_some());
        assert!(avatar("https://qpic.y.qq.com.untrusted.invalid/file").is_none());
        assert_eq!(
            avatar("//thirdqq.qlogo.cn/avatar").as_deref(),
            Some("https://thirdqq.qlogo.cn/avatar")
        );
        assert_eq!(
            avatar("http://y.gtimg.cn/example.jpg").as_deref(),
            Some("https://y.gtimg.cn/example.jpg")
        );
        for url in [
            "",
            "data:image/gif;base64,x",
            "https://qlogo.cn.other.net/img",
            "https://fakeqlogo.cn/",
            "https://else@q.qlogo.cn/",
            "https://q.qlogo.cn:444/pic",
        ] {
            assert!(avatar(url).is_none());
        }
    }
}
