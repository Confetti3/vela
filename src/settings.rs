//! Settings, likes and the last session.
//!
//! They live in the normal per-user application-data directory, not in the
//! music library or catalog. `VELA_SETTINGS` isolates tests and portable
//! installations; everything else Vela writes sits beside that file.

use crate::eq::EqSettings;
use crate::mates::Mate;
use crate::parts::Part;
use crate::season::SeasonChoice;
use crate::theme::{Accent, Theme};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SidePanel {
    #[default]
    Closed,
    Queue,
    Lyrics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LibraryFilter {
    #[default]
    Playlists,
    Albums,
    Artists,
    Folders,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySort {
    #[default]
    Recent,
    Added,
    Name,
    Size,
}

impl LibrarySort {
    pub const ALL: [Self; 4] = [Self::Recent, Self::Added, Self::Name, Self::Size];
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recently played",
            Self::Added => "Recently added",
            Self::Name => "A to Z",
            Self::Size => "Most songs",
        }
    }
}

/// Where a song is heard from when there is a choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Through {
    #[default]
    #[serde(alias = "spotify")]
    Files,
    YouTube,
}

/// Enough to carry on where the last session stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Session {
    pub tracks: Vec<String>,
    pub position: usize,
    pub seconds: f32,
    pub shuffle: bool,
    pub repeat: u8,
    pub source: String,
    pub source_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The folder the music is in, once the listener has chosen one.
    pub music: Option<PathBuf>,
    pub volume: f32,
    pub window_width: f32,
    pub window_height: f32,
    pub last_view: String,
    pub theme: Theme,
    pub accent: Accent,
    /// Weather over the sea by the time of year.
    pub season: SeasonChoice,
    /// Dress the boat for Halloween, December and New Year.
    pub season_days: bool,
    /// Snow, leaves, shoots or sand gather on the player.
    pub season_settles: bool,
    /// Levels, badges and a companion on the boat.
    pub levels: bool,
    /// The name on the profile.
    pub sailor: String,
    pub mate: Mate,
    pub zoom: f32,
    pub compact_rows: bool,
    /// Parts of the window the listener does not use.
    pub put_away: BTreeSet<Part>,
    /// Liked track ids, oldest like first.
    pub favorites: Vec<String>,
    pub liked_at: BTreeMap<String, i64>,
    /// IDs of songs the listener does not want to hear or see.
    pub hidden: BTreeSet<String>,
    /// How many files that cannot be read the listener has been told of.
    pub unreadable: usize,
    /// The exported Liked Songs have been merged into `favorites`.
    pub likes_imported: bool,
    pub eq: EqSettings,
    pub through: Through,
    pub crossfade: f32,
    pub level_loudness: bool,
    /// Keep playing related songs when the queue ends.
    pub drift: bool,
    /// Where downloaded songs go, when it is not the usual place.
    pub downloads: Option<PathBuf>,
    /// Gigabytes of played songs that stay on disk, or 0 for none.
    pub keep: u32,
    pub online_lyrics: bool,
    /// Look up covers, albums and artists in the open catalogs.
    pub look_up: bool,
    /// Ask for new versions of Vela.
    pub updates: bool,
    pub device: Option<String>,
    pub close_to_tray: bool,
    pub sidebar_collapsed: bool,
    /// Height of the sea on Home, or 0 to follow the window.
    pub sea_height: f32,
    /// Share of the Stage left of the lyrics.
    pub stage_split: f32,
    /// Share of a song table given to the album column.
    pub album_share: f32,
    pub sidebar_grid: bool,
    pub library_filter: LibraryFilter,
    pub library_sort: LibrarySort,
    pub pins: Vec<String>,
    pub panel: SidePanel,
    pub visual: usize,
    /// Lines float over the scenes of the Stage.
    pub stage_lyrics: bool,
    pub mini_on_top: bool,
    pub session: Session,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            music: None,
            volume: 0.8,
            window_width: 1280.0,
            window_height: 800.0,
            last_view: "home".into(),
            theme: Theme::default(),
            accent: Accent::default(),
            season: SeasonChoice::default(),
            season_days: true,
            season_settles: true,
            levels: true,
            sailor: String::new(),
            mate: Mate::default(),
            zoom: 1.0,
            compact_rows: false,
            put_away: BTreeSet::new(),
            favorites: Vec::new(),
            liked_at: BTreeMap::new(),
            hidden: BTreeSet::new(),
            unreadable: 0,
            likes_imported: false,
            eq: EqSettings::default(),
            through: Through::default(),
            crossfade: 0.0,
            level_loudness: true,
            drift: true,
            downloads: None,
            keep: 2,
            online_lyrics: false,
            look_up: true,
            updates: true,
            device: None,
            close_to_tray: false,
            sidebar_collapsed: false,
            sea_height: 0.0,
            stage_split: 0.58,
            album_share: 0.38,
            sidebar_grid: false,
            library_filter: LibraryFilter::default(),
            library_sort: LibrarySort::default(),
            pins: Vec::new(),
            panel: SidePanel::default(),
            visual: 0,
            stage_lyrics: true,
            mini_on_top: true,
            session: Session::default(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(&settings_path())
    }

    /// A damaged file is set aside, since it also holds the likes.
    pub fn load_from(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            eprintln!("Vela settings: {error}; keeping the old file as .damaged");
            let _ = std::fs::rename(path, path.with_extension("damaged"));
            Self::default()
        });
        settings.sanitize();
        settings
    }

    pub fn shows(&self, part: Part) -> bool {
        !self.put_away.contains(&part)
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        let mut settings = self.clone();
        settings.sanitize();
        crate::store::write_atomic(path, &serde_json::to_vec_pretty(&settings)?)
    }

    pub fn sanitize(&mut self) {
        let clean = |value: &mut f32, low: f32, high: f32, fallback: f32| {
            *value = if value.is_finite() {
                value.clamp(low, high)
            } else {
                fallback
            };
        };
        clean(&mut self.volume, 0.0, 1.0, 0.8);
        clean(&mut self.window_width, 720.0, 3840.0, 1280.0);
        clean(&mut self.window_height, 520.0, 2160.0, 800.0);
        clean(&mut self.zoom, 0.7, 1.8, 1.0);
        clean(&mut self.sea_height, 0.0, 900.0, 0.0);
        clean(&mut self.stage_split, 0.35, 0.75, 0.58);
        clean(&mut self.album_share, 0.15, 0.7, 0.38);
        clean(&mut self.crossfade, 0.0, 12.0, 0.0);
        clean(&mut self.session.seconds, 0.0, 1.0e6, 0.0);
        self.eq = self.eq.sanitized();
        if self.last_view.trim().is_empty() {
            self.last_view = "home".into();
        }
        for list in [&mut self.favorites, &mut self.pins] {
            let mut seen = BTreeSet::new();
            list.retain_mut(|id| {
                *id = id.trim().to_owned();
                !id.is_empty() && seen.insert(id.clone())
            });
        }
    }
}

/// Where Vela keeps its own files.
#[derive(Debug, Clone)]
pub struct DataPaths {
    pub settings: PathBuf,
}

impl DataPaths {
    pub fn new(settings: PathBuf) -> Self {
        Self { settings }
    }
    fn beside(&self, name: &str) -> PathBuf {
        self.settings.with_file_name(name)
    }
    pub fn playlists(&self) -> PathBuf {
        self.beside("playlists.json")
    }
    /// Songs from imports. The name is from a time when they all came from there.
    pub fn wanted(&self) -> PathBuf {
        self.beside("spotify.json")
    }
    pub fn youtube_login(&self) -> PathBuf {
        self.beside("youtube-login.bin")
    }
    /// What the songs in the chosen folder say about themselves.
    pub fn songs(&self) -> PathBuf {
        self.beside("songs.json")
    }
    /// Covers of songs that are online, or inside music files.
    pub fn covers(&self) -> PathBuf {
        self.beside("covers")
    }
    /// Songs that were played, for the next time.
    pub fn kept_songs(&self) -> PathBuf {
        self.beside("youtube")
    }
    fn usual(&self) -> bool {
        std::env::var_os("VELA_SETTINGS").is_none() && self.settings == settings_path()
    }
    /// Where downloaded songs go unless the listener chose a folder.
    pub fn downloads(&self) -> PathBuf {
        let music = self.usual().then(crate::system::music).flatten();
        music.map_or_else(|| self.beside("downloads"), |folder| folder.join("Vela"))
    }
    pub fn milkdrop(&self) -> PathBuf {
        self.beside("milkdrop.json")
    }
    /// MilkDrop presets, loose or in packs.
    pub fn presets(&self) -> PathBuf {
        self.beside("milkdrop")
    }
    pub fn history(&self) -> PathBuf {
        self.beside("history.jsonl")
    }
    pub fn analyses(&self) -> PathBuf {
        self.beside("analysis")
    }
    /// Answers from the open catalogs.
    pub fn catalog(&self) -> PathBuf {
        self.beside("catalog")
    }
    /// A new version on its way in.
    pub fn updates(&self) -> PathBuf {
        self.beside("update")
    }
    pub fn lyrics(&self) -> PathBuf {
        self.beside("lyrics")
    }
    pub fn folder(&self) -> &Path {
        self.settings.parent().unwrap_or(Path::new("."))
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(path) = std::env::var_os("VELA_SETTINGS") {
        return PathBuf::from(path);
    }
    crate::system::data().unwrap_or_else(std::env::temp_dir).join("Vela").join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_repair_bad_values() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let settings = Settings {
            volume: 0.25,
            theme: Theme::Light,
            accent: Accent::Lagoon,
            favorites: (0..5001).map(|n| format!("{n}.mp3")).collect(),
            liked_at: [("1.mp3".to_owned(), 7)].into(),
            device: Some("Headphones".into()),
            ..Settings::default()
        };
        settings.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), settings);

        let mut invalid = Settings {
            volume: f32::NAN,
            window_width: 1.0,
            window_height: f32::INFINITY,
            zoom: 40.0,
            last_view: " ".into(),
            favorites: [" a ", "a", "", "b"].map(String::from).to_vec(),
            ..Settings::default()
        };
        invalid.sanitize();
        assert_eq!((invalid.volume, invalid.window_width), (0.8, 720.0));
        assert_eq!((invalid.window_height, invalid.zoom), (800.0, 1.8));
        assert_eq!(invalid.last_view, "home");
        assert_eq!(invalid.favorites, ["a", "b"]);
    }

    #[test]
    fn version_one_settings_keep_their_likes() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"volume":0.5,"window_width":1280.0,"window_height":800.0,"last_view":"library","theme":"light","favorites":["x.mp3"]}"#,
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!((loaded.theme, loaded.volume), (Theme::Light, 0.5));
        assert_eq!(loaded.favorites, ["x.mp3"]);
        assert!(!loaded.likes_imported);
        // A choice that is gone falls back instead of losing the file.
        let old: Settings = serde_json::from_str(r#"{"through":"spotify","keep_songs":true}"#).unwrap();
        assert_eq!(old.through, Through::Files);
        assert_eq!((loaded.season, loaded.season_days), (SeasonChoice::Calendar, true));
    }

    #[test]
    fn a_damaged_file_is_kept_for_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        std::fs::write(&path, "{\"favorites\": [\"x").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        assert!(path.with_extension("damaged").is_file());
    }
}
