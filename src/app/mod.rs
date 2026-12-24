//! Vela's desktop application: state, navigation and playback. Drawing lives
//! in the submodules, which queue `Action`s that are applied after the frame.

mod accounts;
mod actions;
mod discover;
mod folders;
mod harbour;
mod home;
mod kept_out;
mod landing;
mod loading;
mod look;
mod logbook;
mod menus;
mod milk;
mod online;
mod page;
mod pages;
mod palette;
mod parts;
mod panels;
mod playback;
mod player_bar;
mod preferences;
mod session;
mod sidebar;
mod sky;
mod stage;
mod table;
#[cfg(test)]
mod tests;
mod topbar;
mod update;
mod drifts;
mod sailor;
mod voyage;
mod weather;

use crate::affinity::Affinity;
use crate::analysis::Analyses;
use crate::artwork::{ArtworkCache, Size};
use crate::catalog::{Catalog, normalize};
use crate::index::{KeptOut, Library, TrackRef};
use crate::lyrics::Lyrics;
use crate::milkdrop::Choices;
use crate::player::Player;
use crate::queue::{Queue, RepeatMode};
use crate::search::SearchIndex;
use crate::settings::{DataPaths, Settings, SidePanel, Through};
use crate::shelf::{self, Playlist, Shelf};
use crate::spectrum::Analyzer;
use crate::store::{History, Play, PlaylistStore};
use crate::system::{Command, System};
use crate::season::{self, Dress, Season};
use crate::theme::{self, Accent, Palette, Theme};
use crate::wanted::{Found, Matcher, Wanted};
use crate::widgets;
use crate::{dates, lyrics_source};
use anyhow::Result;
use egui::{Color32, Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Room after the last row of a list, so what the season piles up on the
/// player never covers it.
const SHORE: egui::Margin = egui::Margin { left: 0, right: 0, top: 0, bottom: 30 };

use loading::{files_of, listed, load_collection, relate, settle, take_places};
pub use actions::Action;
pub use milk::MilkAction;
pub use page::Page;
use online::SearchIn;
pub use sky::Sky;

/// Paths and optional automation hooks supplied by the executable. An empty
/// `data_root` leaves it to the folder in the settings.
#[derive(Default)]
pub struct AppConfig {
    pub data_root: PathBuf,
    pub library: Option<PathBuf>,
    pub catalog: Option<PathBuf>,
    pub initial_page: Option<Page>,
    pub initial_track: Option<String>,
    pub initial_track_index: Option<usize>,
    pub initial_query: Option<String>,
    pub initial_selection: Option<String>,
    pub playback_log: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    /// Open an overlay for screenshots: `stage`, `mini`, `palette`, `queue` or `lyrics`.
    pub show: Option<String>,
    /// A file to import, as if it had been dropped on the window.
    pub import: Option<PathBuf>,
}

/// Where the queue came from, shown above it and stored in the history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Column {
    #[default]
    Order,
    Title,
    Album,
    Added,
    Time,
}

/// Per-list view state, reset when another list opens.
#[derive(Default)]
struct ListState {
    page: Option<Page>,
    filter: String,
    column: Column,
    descending: bool,
    selected: HashSet<usize>,
    anchor: Option<usize>,
    /// Filtered and sorted rows, with the inputs they were made from.
    rows: Vec<usize>,
    rows_key: u64,
}

impl ListState {
    /// All songs in the list's own order.
    fn untouched(&self) -> bool {
        self.filter.is_empty() && self.column == Column::Order && !self.descending
    }
}

enum LyricsState {
    Idle,
    Loading,
    Missing,
    Ready(Lyrics),
}

struct Listening {
    track: usize,
    origin: String,
    started: i64,
    heard: f32,
    last: Instant,
}

struct Toast {
    text: String,
    until: Instant,
    undo: Option<Action>,
}

/// A small dialog over the window.
enum Dialog {
    Name {
        title: &'static str,
        text: String,
        /// Rename this playlist, or create one holding `tracks`.
        key: Option<String>,
        tracks: Vec<usize>,
    },
    Shortcuts,
    ClearHistory,
}

pub struct VelaApp {
    library: Library,
    shelf: Shelf,
    affinity: Affinity,
    search_index: SearchIndex,
    durations: Option<std::sync::mpsc::Receiver<(usize, Result<u64>)>>,
    /// Since when the lists show songs that were left out.
    stale_since: Option<Instant>,
    ids: HashMap<String, usize>,
    playlists: Vec<Playlist>,
    store: PlaylistStore,
    history: History,
    /// Latest play per page key, and per-track counts, from the history.
    last_opened: HashMap<String, i64>,
    plays: Vec<(u32, i64)>,
    player: Player,
    analyses: Analyses,
    artwork: ArtworkCache,
    settings: Settings,
    paths: DataPaths,
    dirty_since: Option<Instant>,
    liked: HashSet<usize>,
    liked_rows: Vec<usize>,
    /// The tracks that are files. Others are known from imports only.
    files: Vec<usize>,
    wanted: Wanted,
    missing_rows: Vec<usize>,
    harbour: harbour::Harbour,
    online: online::Online,
    discover: discover::Discover,
    milk: milk::Milk,
    updates: update::Updates,

    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    list: ListState,
    query: String,
    results: Vec<usize>,
    search_in: SearchIn,
    focus_search: bool,
    view: Option<parts::ViewMenu>,
    /// The open list has to scroll to the song that plays.
    find_playing: bool,
    /// Where the search box was last drawn.
    search_box: Rect,
    sidebar: sidebar::SidebarState,
    home: home::HomeData,
    logbook: logbook::LogbookState,
    sky: Sky,
    palette_state: palette::PaletteState,
    tally: crate::profile::Tally,
    drifts: drifts::Drifts,
    /// Clicks on the sea that are still to be seen.
    touches: Vec<voyage::Touch>,
    stage: bool,
    mini: Option<egui::Vec2>,
    dialog: Option<Dialog>,
    toast: Option<Toast>,

    queue: Queue,
    origin: Origin,
    resume_at: Option<f32>,
    muted: bool,
    listening: Option<Listening>,
    sleep_at: Option<Instant>,
    sleep_after_track: bool,
    lyrics: LyricsState,
    lyrics_for: Option<usize>,
    lyrics_rx: Option<std::sync::mpsc::Receiver<(usize, Option<Lyrics>)>>,
    analyzer: Analyzer,
    samples: Vec<f32>,
    devices: Vec<String>,
    system: System,

    actions: Vec<Action>,
    tint: Color32,
    page_tint: Color32,
    style_key: Option<(bool, Color32, u32)>,
    playback_log: Option<PathBuf>,
    last_logged: (String, u64),
    screenshot: Option<PathBuf>,
    frames: u32,
    started: Instant,
    meter: crate::pace::Meter,
    quitting: bool,
    place: landing::Place,
    /// What to do once there is a library. Until then the window shows where
    /// the music comes from.
    waiting: Option<AppConfig>,
}

impl VelaApp {
    pub fn new(config: AppConfig, settings: Settings, settings_path: PathBuf) -> Result<Self> {
        let place = landing::Place::of(&config, &settings);
        // An export is read at once, as it needs no look into the files.
        let problem = match &place {
            landing::Place::Export { .. } => match place.read_export() {
                Ok(library) => return Ok(Self::with_library(config, library, place, settings, settings_path)),
                Err(error) => Some(format!("{error:#}")),
            },
            _ => None,
        };
        let empty = AppConfig { playback_log: config.playback_log.clone(), ..AppConfig::default() };
        let mut app = Self::with_library(empty, Library::default(), place, settings, settings_path);
        app.wait(config, problem);
        Ok(app)
    }

    fn with_library(
        config: AppConfig,
        mut library: Library,
        place: landing::Place,
        mut settings: Settings,
        settings_path: PathBuf,
    ) -> Self {
        settings.sanitize();
        let paths = DataPaths::new(settings_path);
        let mut store = PlaylistStore::load(&paths.playlists());
        let wanted = Wanted::load(&paths.wanted());
        let (found, arrived) = settle(&mut library, &wanted, &mut store, &mut settings);
        let history = History::load(paths.history());
        let ids: HashMap<String, usize> = library
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| (track.id.clone(), index))
            .chain(found)
            .collect();
        for (key, video) in &wanted.videos {
            if let Some(track) = ids.get(key).filter(|track| library.tracks[**track].video.is_empty()) {
                library.tracks[*track].video.clone_from(video);
            }
        }
        for track in settings.hidden.iter().filter_map(|id| ids.get(id)) {
            library.tracks[*track].kept_out = Some(KeptOut::Hidden);
        }
        let shelf = Shelf::new(&library);
        let tube = wanted.tube || settings.through == Through::YouTube;
        let playlists = shelf::playlists(&library, &store, &ids, &|track| listed(track, tube));
        let affinity = relate(&library, &shelf, &playlists);
        let mut player = Player::default();
        player.set_volume(settings.volume);
        player.set_eq(&settings.eq);
        player.set_device(settings.device.clone());
        let page = config
            .initial_page
            .clone()
            .or_else(|| config.initial_query.as_ref().map(|_| Page::Search))
            .or_else(|| Page::parse(&settings.last_view))
            .unwrap_or(Page::Home);
        let accent = settings.accent.color();
        crate::artwork::forget_old(&paths.covers());
        crate::discover::forget_old(&paths.catalog());
        online::keep_played(&paths, settings.keep);
        let _ = std::fs::remove_dir_all(paths.updates());
        let mut app = Self {
            files: files_of(&library),
            durations: Some(library.probe_missing_durations()),
            stale_since: None,
            search_index: SearchIndex::new(&library),
            artwork: ArtworkCache::new(&library.root.join("_covers"), &paths.covers()),
            analyses: Analyses::new(paths.analyses()),
            sky: Sky::new(&shelf, &playlists),
            plays: vec![(0, 0); library.tracks.len()],
            library,
            shelf,
            affinity,
            ids,
            playlists,
            store,
            history,
            last_opened: HashMap::new(),
            player,
            milk: milk::Milk::new(Choices::load(&paths.milkdrop())),
            settings,
            paths,
            dirty_since: None,
            liked: HashSet::new(),
            liked_rows: Vec::new(),
            wanted,
            missing_rows: Vec::new(),
            harbour: Default::default(),
            online: Default::default(),
            discover: Default::default(),
            updates: Default::default(),
            page: Page::Home,
            back: Vec::new(),
            forward: Vec::new(),
            list: ListState::default(),
            query: String::new(),
            results: Vec::new(),
            search_in: SearchIn::default(),
            focus_search: false,
            view: None,
            find_playing: false,
            search_box: Rect::NOTHING,
            sidebar: Default::default(),
            home: Default::default(),
            logbook: Default::default(),
            palette_state: Default::default(),
            tally: crate::profile::Tally::default(),
            drifts: drifts::Drifts::default(),
            touches: Vec::new(),
            stage: false,
            mini: None,
            dialog: None,
            toast: None,
            queue: Queue::default(),
            origin: Origin::default(),
            resume_at: None,
            muted: false,
            listening: None,
            sleep_at: None,
            sleep_after_track: false,
            lyrics: LyricsState::Idle,
            lyrics_for: None,
            lyrics_rx: None,
            analyzer: Analyzer::new(56),
            samples: Vec::new(),
            devices: Vec::new(),
            system: System::default(),
            actions: Vec::new(),
            tint: accent,
            page_tint: accent,
            style_key: None,
            playback_log: config.playback_log.clone(),
            last_logged: Default::default(),
            screenshot: config.screenshot.clone(),
            frames: 0,
            started: Instant::now(),
            meter: Default::default(),
            quitting: false,
            place,
            waiting: None,
        };
        for song in &app.wanted.songs {
            app.artwork.offer(&song.album_id, &song.cover);
        }
        app.index_history();
        app.import_likes();
        app.index_likes();
        app.resume_accounts();
        app.restore_session();
        app.home = home::HomeData::build(&app);
        if let Some(query) = config.initial_query {
            app.set_query(query);
        }
        app.page = match page {
            Page::Mix(index) if index >= app.home.mixes.len() => Page::Home,
            Page::Playlist(key) if app.playlist(&key).is_none() => Page::Home,
            Page::Album(key) if app.shelf.find(&key).is_none() => Page::Home,
            Page::Artist(name) if app.shelf.artist(&name).is_none() => Page::Home,
            Page::Folder(path) if app.shelf.folders.find(&path).is_none() => Page::Home,
            page => page,
        };
        if let Some(selection) = config.initial_selection {
            app.apply_launch_selection(&selection);
        }
        if let Some(track) = config.initial_track_index.or_else(|| {
            let wanted = normalize(config.initial_track.as_deref()?);
            app.library
                .tracks
                .iter()
                .position(|track| normalize(&track.search_text()).contains(&wanted))
        })
            && track < app.library.tracks.len() {
                let list = app.page_tracks();
                match list.iter().position(|t| *t == track) {
                    Some(at) => app.play_list(&list, at, app.page_origin(), false),
                    None => app.play_list(&[track], 0, Origin::default(), false),
                }
            }
        match config.show.as_deref() {
            Some("stage") => app.stage = true,
            Some("mini") => app.act(Action::Mini(true)),
            Some("palette") => app.palette_state.open(""),
            Some("queue") => app.settings.panel = SidePanel::Queue,
            Some("lyrics") => app.settings.panel = SidePanel::Lyrics,
            Some("all-music") => app.search_in = SearchIn::Catalog,
            Some("milkdrop-settings") => app.milk.show_settings(),
            Some("shortcuts") => app.dialog = Some(Dialog::Shortcuts),
            _ => {}
        }
        if arrived > 0 {
            app.save_store();
            app.persist();
            let verb = if arrived == 1 { "has" } else { "have" };
            let songs = widgets::count(arrived, "missing song");
            app.toast(format!("{songs} {verb} joined your library"));
        }
        if let Some(path) = config.import {
            app.act(Action::Import(path));
        }
        app
    }

    /// Everything that needs a window.
    pub fn attach(&mut self, cc: &eframe::CreationContext<'_>) {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        self.load_fonts(&cc.egui_ctx);
        self.system = System::new(cc);
    }

    /// Fonts for the scripts the library is written in.
    fn load_fonts(&self, ctx: &egui::Context) {
        let names = self
            .library
            .tracks
            .iter()
            .flat_map(|track| [&track.title, &track.artists, &track.album])
            .map(String::as_str)
            .chain(self.playlists.iter().map(|p| p.name.as_str()));
        theme::install_fonts(ctx, theme::Scripts::scan(names));
    }

    // ---- Lookups -------------------------------------------------------

    fn playlist(&self, key: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|playlist| playlist.key == key)
    }

    fn current(&self) -> Option<usize> {
        self.queue.current()
    }

    fn cover(&self, track: usize) -> &str {
        self.library
            .tracks
            .get(track)
            .map_or("", |track| track.album_id.as_str())
    }

    /// Up to four different covers, for a playlist's mosaic.
    fn covers_of(&self, tracks: &[usize]) -> Vec<String> {
        let mut covers: Vec<String> = Vec::new();
        for track in tracks {
            let cover = self.cover(*track);
            if !cover.is_empty() && !covers.iter().any(|seen| seen == cover) {
                covers.push(cover.to_owned());
                if covers.len() == 4 {
                    break;
                }
            }
        }
        if (2..4).contains(&covers.len()) {
            covers.truncate(1);
        }
        covers
    }

    /// How much a song says about someone's taste.
    fn fondness(&self, track: usize) -> u64 {
        u64::from(self.plays[track].0) * 4 + u64::from(self.liked.contains(&track)) + 1
    }

    /// Every track of the open page in its own order, before filtering.
    fn page_tracks(&self) -> Vec<usize> {
        match &self.page {
            Page::Search => match self.search_in {
                SearchIn::Library => self.results.clone(),
                SearchIn::Catalog => Vec::new(),
                SearchIn::YouTube(_) => self.online.songs.clone(),
            },
            Page::Album(key) => self.album_rows(key),
            // Those inside it are behind their own folders.
            Page::Folder(path) => self.shelf.folders.find(path).map(|folder| folder.songs.clone()).unwrap_or_default(),
            page => self.tracks_of(page),
        }
    }

    /// What the open page plays as a whole. A folder has more than its list.
    fn page_songs(&self) -> Vec<usize> {
        match &self.page {
            page @ Page::Folder(_) => self.tracks_of(page),
            _ => self.page_tracks(),
        }
    }

    /// All songs of an album in its order, as far as they are known, and then
    /// what else is here: what plays first.
    fn album_rows(&self, key: &str) -> Vec<usize> {
        let mut rows = self.discover.whole(key).cloned().unwrap_or_default();
        if let Some(album) = self.shelf.find(key) {
            let mut rest = album.rest.clone();
            rest.sort_by_key(|track| !self.playable(*track));
            for track in album.tracks.iter().copied().chain(rest) {
                if !rows.contains(&track) {
                    rows.push(track);
                }
            }
        }
        rows
    }

    fn page_name(&self, page: &Page) -> String {
        match page {
            Page::Home => "Home".into(),
            Page::Discover => "Discover".into(),
            Page::Release(id) => self.discover.release(id).map_or_else(|| "Album".into(), |release| release.title.clone()),
            Page::Person(id) => self.discover.person(id).into(),
            Page::Search => "Search results".into(),
            Page::Liked => "Liked Songs".into(),
            Page::Songs => "All songs".into(),
            Page::Playlists => "Playlists".into(),
            Page::Artists => "Artists".into(),
            Page::Albums => "Albums".into(),
            Page::Artist(name) => name.clone(),
            Page::Album(key) => self
                .shelf
                .find(key)
                .map_or_else(String::new, |album| album.name.clone()),
            Page::Playlist(key) => self
                .playlist(key)
                .map_or_else(String::new, |playlist| playlist.name.clone()),
            Page::Mix(index) => self
                .home
                .mixes
                .get(*index)
                .map_or_else(String::new, |mix| mix.name.clone()),
            Page::Folder(path) if path.is_empty() => "Folders".into(),
            Page::Folder(path) => path.rsplit('/').next().unwrap_or(path).to_owned(),
            Page::Sky => "Sky".into(),
            Page::Logbook => "Logbook".into(),
            Page::Profile => "Profile".into(),
            Page::Import => "Import".into(),
            Page::Missing => "Missing songs".into(),
            Page::Hidden => "Hidden songs".into(),
            Page::Milkdrop => "MilkDrop".into(),
            Page::Settings => "Settings".into(),
        }
    }

    fn page_origin(&self) -> Origin {
        Origin {
            key: self.page.key(),
            name: self.page_name(&self.page),
        }
    }

    // ---- Navigation ----------------------------------------------------

    fn open(&mut self, page: Page) {
        self.stage = false;
        if page == self.page {
            return;
        }
        let old = std::mem::replace(&mut self.page, page);
        self.back.push(old);
        if self.back.len() > 60 {
            self.back.remove(0);
        }
        self.forward.clear();
        self.opened();
    }

    fn opened(&mut self) {
        self.settings.last_view = self.page.key();
        if self.page == Page::Home {
            self.home = home::HomeData::build(self);
        }
        self.persist();
    }

    fn go_back(&mut self) {
        if let Some(page) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.page, page));
            self.opened();
        }
    }

    fn go_forward(&mut self) {
        if let Some(page) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.page, page));
            self.opened();
        }
    }

    fn set_query(&mut self, query: String) {
        self.results = self.search_index.search(&query);
        self.query = query;
        self.list.rows_key = 0;
    }

    fn apply_launch_selection(&mut self, selection: &str) {
        let wanted = normalize(selection);
        let matches = |name: &str| normalize(name).contains(&wanted);
        let playlist = || {
            let found = self.playlists.iter().find(|p| matches(&p.name))?;
            Some(Page::Playlist(found.key.clone()))
        };
        let album = || {
            let found = self.shelf.albums.iter().find(|a| matches(&a.name))?;
            Some(Page::Album(found.key.clone()))
        };
        let artist = || {
            let found = self.shelf.artists.iter().find(|a| matches(&a.name))?;
            Some(Page::Artist(found.name.clone()))
        };
        if self.page == Page::Sky {
            if let Some(Page::Playlist(key)) = playlist() {
                self.sky.playlist = Some(key);
            }
            return;
        }
        let found = match self.page {
            Page::Albums => album(),
            Page::Artists => artist(),
            _ => playlist().or_else(artist).or_else(album),
        };
        match found {
            Some(page) => self.open(page),
            None => self.toast(format!("Nothing matches {selection}")),
        }
    }

    // ---- Lyrics --------------------------------------------------------

    fn update_lyrics(&mut self, ctx: &egui::Context) {
        if let Some(receiver) = &self.lyrics_rx
            && let Ok((track, lyrics)) = receiver.try_recv()
        {
            self.lyrics_rx = None;
            if Some(track) == self.lyrics_for {
                self.lyrics = lyrics.map_or(LyricsState::Missing, LyricsState::Ready);
            }
        }
        let visible = self.stage || self.settings.panel == SidePanel::Lyrics;
        if !visible || self.lyrics_for == self.current() {
            return;
        }
        self.lyrics_for = self.current();
        self.lyrics = LyricsState::Idle;
        if self.lyrics_for.is_some() {
            self.load_lyrics(self.settings.online_lyrics, ctx);
        }
    }

    fn load_lyrics(&mut self, online: bool, ctx: &egui::Context) {
        let Some(track) = self.lyrics_for else { return };
        self.lyrics = LyricsState::Loading;
        let song = self.library.tracks[track].clone();
        let folder = self.paths.lyrics();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.lyrics_rx = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send((track, lyrics_source::find(&song, &folder, online)));
            ctx.request_repaint();
        });
    }

    // ---- Frame -----------------------------------------------------------

    fn render(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.artwork.poll(&ctx);
        self.update_durations();
        self.settle_lists(&ctx);
        self.update_harbour(&ctx);
        self.update_discover(&ctx);
        self.update_tints(&ctx);
        self.update_lyrics(&ctx);
        let mut palette = self.palette(&ctx);
        self.apply_style(&ctx, &palette);
        if self.waiting.is_some() {
            self.capture_window_size(&ctx);
            self.draw_landing(ui, &palette);
            self.frames = self.frames.saturating_add(1);
            self.take_screenshot(&ctx);
            return;
        }
        if self.milk_behind() {
            self.paint_milk(ui, ui.max_rect(), false);
            palette.veil = 1.0 - self.milk.choices.strength;
        }
        self.handle_shortcuts(&ctx);
        if self.mini.is_some() {
            self.draw_mini(ui, &palette);
        } else {
            self.capture_window_size(&ctx);
            if self.stage {
                let night = self.stage_palette();
                self.draw_player_bar(ui, &night);
                self.draw_side_panel(ui, &night);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(night.background))
                    .show(ui, |ui| self.draw_stage(ui, &night));
            } else {
                // Behind everything, for right clicks that hit nothing else.
                let window = ui.interact(ui.max_rect(), ui.scope_id().with("window"), egui::Sense::CLICK);
                self.part_menu(&window, None);
                self.draw_topbar(ui, &palette);
                self.draw_player_bar(ui, &palette);
                self.draw_sidebar(ui, &palette);
                self.draw_side_panel(ui, &palette);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(palette.page()))
                    .show(ui, |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        self.draw_falling(ui, &palette);
                        self.draw_page(ui, &palette);
                    });
                self.draw_view_menu(&window, &palette);
            }
        }
        if self.mini.is_none() {
            self.draw_drifts(ui, &palette);
        }
        self.draw_palette(&ctx, &palette);
        self.draw_dialog(&ctx, &palette);
        self.draw_toast(&ctx, &palette);
        self.draw_milk_window(&ctx);
        for action in std::mem::take(&mut self.actions) {
            self.apply(action, &ctx);
        }
        self.frames = self.frames.saturating_add(1);
        self.take_screenshot(&ctx);
    }

    fn capture_window_size(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        let (size, maximized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                input.viewport_rect().size() * zoom,
                viewport.maximized.unwrap_or(false) || viewport.fullscreen.unwrap_or(false),
            )
        });
        if !maximized && size.x >= 720.0 && size.y >= 520.0 {
            self.settings.window_width = size.x.round();
            self.settings.window_height = size.y.round();
        }
    }

    /// Capture once covers, fonts and the opening animations have settled.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_none() {
            return;
        }
        ctx.request_repaint();
        let waited = self.started.elapsed();
        let lyrics_ready = !matches!(self.lyrics, LyricsState::Loading);
        let settled = self.artwork.idle() && self.sky.ready() && lyrics_ready && !self.discover.busy();
        if self.frames < 20
            || waited < Duration::from_millis(2500)
            || (!settled && waited < Duration::from_secs(100))
        {
            return;
        }
        let Some(path) = self.screenshot.take() else {
            return;
        };
        self.quitting = true;
        let close = ctx.clone();
        ctx.request_screenshot(move |frame| {
            let [width, height] = frame.resolution();
            let bytes: Vec<u8> = frame.pixels().iter().flat_map(|p| p.to_array()).collect();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Some(image) = image::RgbaImage::from_raw(width as u32, height as u32, bytes)
                && let Err(error) = image.save(&path)
            {
                eprintln!("Vela screenshot: {error}");
            }
            close.send_viewport_cmd(egui::ViewportCommand::Close);
        });
    }

    /// Work that must go on while the window is hidden or minimised.
    fn tick(&mut self, ctx: &egui::Context) {
        for command in self.system.commands() {
            match command {
                Command::Toggle => self.toggle_playback(),
                Command::Play if !self.is_active() => self.toggle_playback(),
                Command::Pause if self.is_active() => self.toggle_playback(),
                Command::Play | Command::Pause => {}
                Command::Next => self.next(),
                Command::Previous => self.previous(),
                Command::Seek(seconds) => self.seek_to(seconds),
                Command::SeekBy(seconds) => self.seek_to(self.position() + seconds),
                Command::Show => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Command::Quit => self.quit(ctx),
            }
        }
        self.poll_updates(ctx);
        self.update_online(ctx);
        self.update_playback(ctx);
        self.publish_now_playing();
        if self
            .dirty_since
            .is_some_and(|since| since.elapsed() > Duration::from_millis(1200))
        {
            self.save_now();
        } else if self.dirty_since.is_some() {
            ctx.request_repaint_after(Duration::from_millis(1300));
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            if self.settings.close_to_tray && !self.quitting && self.system.has_tray() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.save_now();
            } else {
                self.finish_listening();
                self.save_now();
            }
        }
    }

    /// Close for good, even when Vela is kept in the tray.
    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn publish_now_playing(&mut self) {
        let now = self.current().map(|index| {
            let track = &self.library.tracks[index];
            crate::system::NowPlaying {
                track: index,
                title: track.title.clone(),
                artist: track.artists.replace(';', ","),
                album: track.album.clone(),
                cover: self.artwork.path(&track.album_id),
                duration: self.duration(),
                position: self.position(),
                playing: self.is_active(),
            }
        });
        self.system.publish(now);
    }
}

impl eframe::App for VelaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let start = Instant::now();
        self.update_milk(&ui.ctx().clone(), frame);
        self.render(ui);
        self.meter.frame(ui.ctx(), start.elapsed(), frame.info().cpu_usage);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.milk.close();
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_now();
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |time| time.as_nanos() as u64)
}

/// The part of a page the pointer and painter may use.
fn content_rect(ui: &Ui) -> Rect {
    let rect = ui.max_rect();
    let pad = if rect.width() < 620.0 { 16.0 } else { 24.0 };
    Rect::from_min_max(
        pos2(rect.left() + pad, rect.top()),
        pos2(rect.right() - pad, rect.bottom()),
    )
}
