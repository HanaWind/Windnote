use crate::library::{Database, Result};
use serde::{Deserialize, Serialize};
use tauri::State;

pub const BOOKMARKS: &str = "pinnedPlaylists";

#[derive(Serialize, Deserialize)]
pub struct Bookmark {
    id: String,
    name: String,
}

fn store_bookmarks(db: &Database, links: &[Bookmark]) -> Result<()> {
    if links.iter().any(|item| {
        item.id.is_empty()
            || item.id.len() > 19
            || !item.id.bytes().all(|b| b.is_ascii_digit())
            || item.name.trim().is_empty()
            || item.name.chars().count() > 150
    }) {
        return Err("invalidList".into());
    }
    db.save(
        BOOKMARKS,
        &serde_json::to_string(links).map_err(|_| "dbFailed")?,
    )
}

#[tauri::command]
pub fn bookmarks(db: State<'_, Database>, legacy: Vec<Bookmark>) -> Result<Vec<Bookmark>> {
    if let Some(saved) = db.setting(BOOKMARKS)? {
        return serde_json::from_str(&saved).map_err(|_| "dbFailed".into());
    }
    store_bookmarks(&db, &legacy)?;
    Ok(legacy)
}

#[tauri::command]
pub fn save_bookmarks(db: State<'_, Database>, links: Vec<Bookmark>) -> Result<()> {
    store_bookmarks(&db, &links)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    #[default]
    Standard,
    Hq,
    Sq,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
    Glass,
    System,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Zh,
    En,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    #[serde(alias = "honey")]
    Space,
    #[serde(alias = "garnet", alias = "iris")]
    Glow,
    #[serde(alias = "pine")]
    North,
    Cold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Artwork {
    #[default]
    Square,
    Disc,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Fluid,
    Calm,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LocalOrder {
    #[default]
    Newest,
    Oldest,
    TitleAsc,
    TitleDesc,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub language: Language,
    pub theme: Theme,
    pub accent: Accent,
    pub motion: Motion,
    pub quality: Quality,
    pub local_order: LocalOrder,
    pub min_seconds: u16,
    pub glass: bool,
    pub blur: u8,
    pub artwork: Artwork,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::Zh,
            theme: Theme::Light,
            accent: Accent::Space,
            motion: Motion::Fluid,
            quality: Quality::Standard,
            local_order: LocalOrder::Newest,
            min_seconds: 0,
            glass: false,
            blur: 58,
            artwork: Artwork::Square,
        }
    }
}

impl Preferences {
    pub fn read(db: &Database) -> Self {
        let mut prefs: Self = db
            .setting("preferences")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if prefs.theme == Theme::Glass {
            prefs.theme = Theme::System;
            prefs.glass = true;
        }
        // M3 used to allow arbitrary thresholds. Round down so migration
        // never silently excludes more tracks than the previous setting.
        prefs.min_seconds = match prefs.min_seconds {
            0..30 => 0,
            30..60 => 30,
            _ => 60,
        };
        prefs.blur = prefs.blur.min(100);
        prefs
    }

    pub fn write(&self, db: &Database) -> Result<()> {
        if !matches!(self.min_seconds, 0 | 30 | 60) || self.blur > 100 || self.theme == Theme::Glass
        {
            return Err("invalidSettings".into());
        }
        db.save(
            "preferences",
            &serde_json::to_string(self).map_err(|_| "invalidSettings")?,
        )
    }
}

#[tauri::command]
pub fn preferences(db: State<'_, Database>) -> Preferences {
    Preferences::read(&db)
}

/// Preview the compositor value while dragging. Persist once on release.
#[tauri::command]
pub fn preview_blur(window: tauri::Window, amount: u8) {
    #[cfg(windows)]
    if window.label() == "main" {
        crate::glass::set(&window, true, amount.min(100));
    }
    #[cfg(not(windows))]
    let _ = (window, amount);
}

#[tauri::command]
pub fn configure(window: tauri::Window, db: State<'_, Database>, value: Preferences) -> Result<()> {
    #[cfg(windows)]
    let previous = Preferences::read(&db);
    value.write(&db)?;
    #[cfg(windows)]
    if (value.glass, value.blur) != (previous.glass, previous.blur) {
        crate::glass::set(&window, value.glass, value.blur);
    }
    #[cfg(windows)]
    crate::glass::transitions(&window, value.motion);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrating_links_validates_ids_and_preserves_the_previous_value_on_failure() {
        let db = Database::open(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut link = Bookmark {
            id: "112233".into(),
            name: "My list".into(),
        };
        store_bookmarks(&db, std::slice::from_ref(&link)).unwrap();
        let saved = db.setting(BOOKMARKS).unwrap().unwrap();
        let links: Vec<Bookmark> = serde_json::from_str(&saved).unwrap();
        assert_eq!(links[0].name, link.name);
        link.id = "../invalid".into();
        assert!(store_bookmarks(&db, &[link]).is_err());
        assert_eq!(db.setting(BOOKMARKS).unwrap().unwrap(), saved);
        store_bookmarks(&db, &[]).unwrap();
        assert_eq!(db.setting(BOOKMARKS).unwrap().unwrap(), "[]");
    }

    #[test]
    fn preferences_roundtrip_and_filter_limits() {
        let db = Database::open(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        db.save("preferences", r#"{"language":"en","theme":"glass","accent":"garnet","quality":"sq","minSeconds":60,"closeToTray":false}"#).unwrap();
        let mut p = Preferences::read(&db);
        assert!(p.glass);
        assert_eq!(p.accent, Accent::Glow);
        assert_eq!(p.theme, Theme::System);
        assert_eq!(p.blur, 58);
        assert_eq!(p.local_order, LocalOrder::Newest);
        p.local_order = LocalOrder::TitleAsc;
        p.artwork = Artwork::Disc;
        p.blur = 101;
        assert!(p.write(&db).is_err());
        p.blur = 75;
        assert_eq!(p.motion, Motion::Fluid);
        p.write(&db).unwrap();
        assert_eq!(p, Preferences::read(&db));
        p.min_seconds = 45;
        assert!(p.write(&db).is_err());
        db.save("preferences", r#"{"minSeconds":45}"#).unwrap();
        assert_eq!(Preferences::read(&db).min_seconds, 30);
        p.min_seconds = 60;
        p.write(&db).unwrap();
        p.min_seconds = 3601;
        assert!(p.write(&db).is_err());
        assert_eq!(Preferences::read(&db).min_seconds, 60);
    }
}
