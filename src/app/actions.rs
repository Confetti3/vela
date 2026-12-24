//! Everything a click or key can do, applied once the frame is drawn.

use super::*;
use crate::export::Format;
use crate::parts::Part;
use crate::shelf::entries;
use crate::store::Entry;
use egui::{Key, Modifiers};

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Open(Page),
    Back,
    Forward,
    /// From its first song, which may have to be looked up first.
    PlayPage(Page),
    Play {
        tracks: Vec<usize>,
        at: usize,
        origin: Origin,
        shuffle: bool,
    },
    Toggle,
    Next,
    Previous,
    Seek(f32),
    Volume(f32),
    Mute,
    Shuffle,
    Repeat,
    PlayNext(Vec<usize>),
    Enqueue(Vec<usize>),
    /// Endless related songs, starting from these.
    DriftFrom(Vec<usize>),
    QueueJump(usize),
    QueueRemove(usize),
    QueueMove(usize, usize),
    QueueClear,
    Like(Vec<usize>, bool),
    /// Songs and the name to suggest.
    NewPlaylist(Vec<usize>, String),
    /// One for each folder in this one.
    PlaylistsFromFolders(String),
    /// Hide songs everywhere, or let them back in.
    Hide(Vec<usize>, bool),
    /// Show parts of the window, or put them away.
    ShowParts(Vec<Part>, bool),
    /// Open the list that is playing, at the song that plays.
    ShowPlaying,
    CreatePlaylist(String, Vec<usize>),
    AddTo(String, Vec<usize>),
    RemoveRows(String, Vec<usize>),
    MoveRows(String, Vec<usize>, usize),
    AskRename(String),
    Rename(String, String),
    DeletePlaylist(String),
    RevertPlaylist(String),
    RestoreHidden,
    Undo(PlaylistStore),
    Pin(String),
    Panel(SidePanel),
    Stage(bool),
    Mini(bool),
    Palette,
    Shortcuts,
    Copy(String),
    Reveal(usize),
    SleepIn(Option<u64>),
    SleepAfterTrack,
    FindLyrics,
    Device(Option<String>),
    EqChanged,
    Changed,
    AskClearHistory,
    ClearHistory,
    Import(PathBuf),
    ChooseFile,
    AcceptOffers,
    CancelJob,
    /// Save all playlists and likes in one file.
    ExportAll,
    /// Songs and the name to suggest for the file.
    Export(Vec<usize>, String, Format),
    /// Take songs off the missing list, or put all of those back.
    Skip(Vec<usize>),
    Unskip,
    /// Fill gaps with files: from a CSV, a folder, or one chosen by hand.
    FillFromCsv,
    FillFromFolder,
    FillByHand(usize),
    Unlink(usize),
    /// Songs like this one, from YouTube.
    Radio(usize),
    /// Save songs from YouTube as files.
    Download(Vec<usize>),
    /// Whether a song's match on YouTube is right.
    Judge(usize, bool),
    /// A public playlist on YouTube, by its ID, or whatever the link
    /// field holds.
    AddOnline(String),
    AddLink,
    OpenYouTube,
    ReadYouTube,
    LeaveYouTube,
    PlayFromTube(bool),
    Through(Through),
    Link(String),
    Milk(MilkAction),
}

impl VelaApp {
    pub(super) fn act(&mut self, action: Action) {
        self.actions.push(action);
    }

    pub(super) fn apply(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Open(page) => self.open(page),
            Action::Back => self.go_back(),
            Action::Forward => self.go_forward(),
            Action::PlayPage(page) => {
                let tracks = self.tracks_of(&page);
                match page {
                    Page::Release(id) if tracks.is_empty() => self.play_release(id, ctx),
                    page => {
                        let origin = Origin { key: page.key(), name: self.page_name(&page) };
                        self.play_list(&tracks, 0, origin, false);
                    }
                }
            }
            Action::Play {
                tracks,
                at,
                origin,
                shuffle,
            } => self.play_list(&tracks, at, origin, shuffle),
            Action::Toggle => self.toggle_playback(),
            Action::Next => self.next(),
            Action::Previous => self.previous(),
            Action::Seek(seconds) => self.seek_to(seconds),
            Action::Volume(volume) => {
                self.muted = false;
                self.settings.volume = volume.clamp(0.0, 1.0);
                self.player.set_volume(self.settings.volume);
                self.persist();
            }
            Action::Mute => {
                self.muted = !self.muted;
                self.player
                    .set_volume(if self.muted { 0.0 } else { self.settings.volume });
            }
            Action::Shuffle => {
                self.queue.set_shuffle(!self.queue.shuffle_enabled());
                self.persist();
            }
            Action::Repeat => {
                self.queue.cycle_repeat();
                self.persist();
            }
            Action::PlayNext(mut tracks) => {
                tracks.retain(|track| self.playable(*track));
                let text = format!("Playing next: {}", self.describe_tracks(&tracks));
                if self.start_if_empty(&tracks) {
                    return;
                }
                for track in tracks.iter().rev() {
                    self.queue.add_next(*track);
                }
                self.persist();
                self.toast(text);
            }
            Action::Enqueue(mut tracks) => {
                tracks.retain(|track| self.playable(*track));
                let text = format!("Added to the queue: {}", self.describe_tracks(&tracks));
                if self.start_if_empty(&tracks) {
                    return;
                }
                for track in &tracks {
                    self.queue.add(*track);
                }
                self.persist();
                self.toast(text);
            }
            Action::DriftFrom(seeds) => self.drift_from(&seeds),
            Action::QueueJump(at) => {
                self.play_queue_at(at, Duration::ZERO);
            }
            Action::QueueRemove(at) => self.remove_from_queue(at),
            Action::QueueMove(from, to) => {
                self.queue.move_entry(from, to);
                self.persist();
            }
            Action::QueueClear => self.clear_queue(),
            Action::Like(tracks, like) => self.set_liked(&tracks, like),
            Action::PlaylistsFromFolders(path) => self.playlists_from_folders(&path),
            Action::Hide(tracks, hide) => self.hide(&tracks, hide),
            Action::ShowParts(parts, show) => self.show_parts(&parts, show),
            Action::ShowPlaying => self.show_playing(),
            Action::NewPlaylist(tracks, name) => {
                self.dialog = Some(Dialog::Name {
                    title: "New playlist",
                    text: name,
                    key: None,
                    tracks,
                });
            }
            Action::CreatePlaylist(name, tracks) => {
                let entries = self.new_entries(&tracks);
                let id = self.store.create(&name, None, entries);
                self.save_store();
                self.refresh_playlists();
                self.open(Page::Playlist(format!("own:{id}")));
            }
            Action::AddTo(key, tracks) => self.add_to_playlist(&key, &tracks),
            Action::RemoveRows(key, rows) => {
                let count = rows.len();
                self.edit(&key, |playlist, entry_of| {
                    let rows: Vec<_> = rows.iter().filter_map(|r| entry_of.get(*r)).copied().collect();
                    playlist.remove_rows(&rows);
                });
                self.list.selected.clear();
                self.offer_undo(format!("Removed {}", crate::widgets::count(count, "song")));
            }
            Action::MoveRows(key, rows, to) => {
                self.edit(&key, |playlist, entry_of| {
                    let rows: Vec<_> = rows.iter().filter_map(|r| entry_of.get(*r)).copied().collect();
                    let to = entry_of.get(to).copied().unwrap_or(playlist.entries.len());
                    playlist.move_rows(&rows, to);
                });
                self.list.selected.clear();
            }
            Action::AskRename(key) => {
                if let Some(playlist) = self.playlist(&key) {
                    self.dialog = Some(Dialog::Name {
                        title: "Rename playlist",
                        text: playlist.name.clone(),
                        key: Some(key),
                        tracks: Vec::new(),
                    });
                }
            }
            Action::Rename(key, name) => {
                self.edit(&key, |playlist, _| playlist.name = name.trim().to_owned());
            }
            Action::DeletePlaylist(key) => self.delete_playlist(&key),
            Action::RevertPlaylist(key) => {
                self.prepare_undo();
                if let Some(id) = self.playlist(&key).and_then(|playlist| playlist.stored) {
                    self.store.playlists.retain(|playlist| playlist.id != id);
                    self.save_store();
                    self.refresh_playlists();
                    self.offer_undo("Restored the imported version".into());
                }
            }
            Action::RestoreHidden => {
                self.store.hidden.retain(|name| name == "Liked Songs");
                self.save_store();
                self.refresh_playlists();
            }
            Action::Undo(store) => {
                self.store = store;
                self.save_store();
                self.refresh_playlists();
                self.toast = None;
            }
            Action::Pin(key) => {
                if let Some(at) = self.settings.pins.iter().position(|pin| *pin == key) {
                    self.settings.pins.remove(at);
                } else {
                    self.settings.pins.push(key);
                }
                self.sidebar.dirty = true;
                self.persist();
            }
            Action::Panel(panel) => {
                self.settings.panel = if self.settings.panel == panel {
                    SidePanel::Closed
                } else {
                    panel
                };
                self.persist();
            }
            Action::Stage(open) => {
                self.stage = open;
                if !open && ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
            Action::Mini(open) => self.set_mini(open, ctx),
            Action::Palette => self.palette_state.open(""),
            Action::Shortcuts => self.dialog = Some(Dialog::Shortcuts),
            Action::Copy(text) => {
                ctx.copy_text(text);
                self.toast("Copied");
            }
            Action::Reveal(track) => crate::system::reveal(&self.library.tracks[track].path),
            Action::SleepIn(minutes) => {
                self.sleep_after_track = false;
                self.sleep_at =
                    minutes.map(|minutes| Instant::now() + Duration::from_secs(minutes * 60));
                self.toast(match minutes {
                    Some(minutes) => format!("Pausing in {minutes} minutes"),
                    None => "Sleep timer off".into(),
                });
            }
            Action::SleepAfterTrack => {
                self.sleep_at = None;
                self.sleep_after_track = true;
                self.toast("Stopping after this song");
            }
            Action::FindLyrics => self.load_lyrics(true, ctx),
            Action::Device(device) => {
                self.settings.device.clone_from(&device);
                self.player.set_device(device);
                self.persist();
            }
            Action::EqChanged => {
                self.player.set_eq(&self.settings.eq);
                self.persist();
            }
            Action::Changed => {
                if let Some(current) = self.current() {
                    self.player.set_gain(self.gain(current));
                }
                self.sidebar.dirty = true;
                self.persist();
            }
            Action::Import(path) => self.import_file(path),
            Action::ChooseFile => self.choose_file(),
            Action::AcceptOffers => self.accept_offers(),
            Action::CancelJob => self.cancel_job(),
            Action::ExportAll => self.export_all(),
            Action::Download(tracks) => self.download(&tracks),
            Action::Judge(track, right) => self.judge(track, right),
            Action::Export(tracks, name, format) => self.export(&tracks, &name, format),
            Action::Radio(track) => self.ask_radio(track, true, ctx),
            Action::AddOnline(id) => self.add_online(id),
            Action::AddLink => self.add_link(),
            Action::OpenYouTube => self.open_youtube(),
            Action::ReadYouTube => self.read_youtube(),
            Action::LeaveYouTube => self.leave_youtube(),
            Action::Through(through) => self.listen_through(through),
            Action::PlayFromTube(on) => self.play_from_tube(on),
            Action::Skip(tracks) => self.skip_missing(&tracks),
            Action::Unskip => self.unskip(),
            Action::FillFromCsv => self.fill_from_csv(),
            Action::FillFromFolder => self.fill_from_folder(),
            Action::FillByHand(track) => self.fill_by_hand(track),
            Action::Unlink(track) => self.unlink(track),
            Action::Milk(action) => self.milk_action(action, ctx),
            Action::Link(address) => crate::system::open_link(&address),
            Action::AskClearHistory => self.dialog = Some(Dialog::ClearHistory),
            Action::ClearHistory => {
                if let Err(error) = self.history.clear() {
                    self.toast(format!("Could not clear the history: {error:#}"));
                }
                self.index_history();
                self.logbook.dirty = true;
                self.sidebar.dirty = true;
            }
        }
    }

    pub(super) fn describe_tracks(&self, tracks: &[usize]) -> String {
        match tracks {
            [one] => self.library.tracks[*one].title.clone(),
            many => crate::widgets::count(many.len(), "song"),
        }
    }

    fn start_if_empty(&mut self, tracks: &[usize]) -> bool {
        let empty = self.queue.is_empty();
        if empty {
            self.play_list(tracks, 0, Origin::default(), false);
        }
        empty || tracks.is_empty()
    }

    fn drift_from(&mut self, seeds: &[usize]) {
        let Some(first) = seeds.first().copied() else {
            return;
        };
        let name = match seeds {
            [one] => format!("Drift from {}", self.library.tracks[*one].title),
            _ => "Drift".to_owned(),
        };
        let mut tracks = vec![first];
        tracks.extend(self.affinity.mix(seeds, 30, seed()));
        let origin = Origin {
            key: String::new(),
            name,
        };
        self.play_list(&tracks, 0, origin, false);
    }

    fn set_liked(&mut self, tracks: &[usize], like: bool) {
        let now = dates::now();
        for track in tracks {
            let id = &self.library.tracks[*track].id;
            if like && !self.liked.contains(track) {
                self.settings.favorites.push(id.clone());
                self.settings.liked_at.insert(id.clone(), now);
            } else if !like {
                self.settings.favorites.retain(|liked| liked != id);
                self.settings.liked_at.remove(id);
            }
        }
        self.index_likes();
        self.persist();
        let what = self.describe_tracks(tracks);
        self.toast(if like {
            format!("Added to Liked Songs: {what}")
        } else {
            format!("Removed from Liked Songs: {what}")
        });
    }

    pub(super) fn new_entries(&self, tracks: &[usize]) -> Vec<Entry> {
        let now = Some(dates::now());
        tracks
            .iter()
            .map(|track| Entry {
                track: self.library.tracks[*track].id.clone(),
                at: now,
            })
            .collect()
    }

    /// Change a playlist. An imported one is copied into Vela's store first,
    /// because the original M3U8 file is never written to.
    fn edit(&mut self, key: &str, change: impl FnOnce(&mut crate::store::StoredPlaylist, &[usize])) {
        self.prepare_undo();
        let Some(playlist) = self.playlist(key).cloned() else {
            return;
        };
        let id = playlist.stored.unwrap_or_else(|| {
            let copied = entries(&self.library, &playlist.name);
            self.store
                .create(&playlist.name, Some(playlist.name.clone()), copied)
        });
        if let Some(stored) = self.store.get_mut(id) {
            change(stored, &playlist.entries);
        }
        self.save_store();
        self.refresh_playlists();
    }

    fn add_to_playlist(&mut self, key: &str, tracks: &[usize]) {
        let Some(playlist) = self.playlist(key) else {
            return;
        };
        let name = playlist.name.clone();
        let fresh: Vec<usize> = tracks
            .iter()
            .copied()
            .filter(|track| !playlist.tracks.contains(track))
            .collect();
        if fresh.is_empty() {
            self.toast(format!("Already in {name}"));
            return;
        }
        let added = self.new_entries(&fresh);
        self.edit(key, |playlist, _| playlist.entries.extend(added));
        let skipped = tracks.len() - fresh.len();
        let mut text = format!("Added to {name}: {}", self.describe_tracks(&fresh));
        if skipped > 0 {
            text.push_str(&format!(" ({skipped} already there)"));
        }
        self.offer_undo(text);
    }

    fn delete_playlist(&mut self, key: &str) {
        let Some(playlist) = self.playlist(key).cloned() else {
            return;
        };
        self.prepare_undo();
        if let Some(id) = playlist.stored {
            self.store.playlists.retain(|stored| stored.id != id);
        }
        // Without this the untouched original would come straight back.
        if let Some(name) = playlist
            .source
            .or_else(|| playlist.stored.is_none().then(|| playlist.name.clone()))
        {
            self.store.hidden.push(name);
        }
        self.save_store();
        self.refresh_playlists();
        let page = Page::Playlist(key.to_owned());
        self.back.retain(|p| *p != page);
        self.forward.retain(|p| *p != page);
        if self.page == page {
            self.page = self.back.pop().unwrap_or(Page::Home);
            self.opened();
        }
        self.offer_undo(format!("Deleted {}", playlist.name));
    }

    pub(super) fn prepare_undo(&mut self) {
        self.toast = Some(Toast {
            text: String::new(),
            until: Instant::now(),
            undo: Some(Action::Undo(self.store.clone())),
        });
    }

    pub(super) fn offer_undo(&mut self, text: String) {
        let undo = self.toast.take().and_then(|toast| toast.undo);
        self.toast_with(text, undo);
    }

    fn set_mini(&mut self, open: bool, ctx: &egui::Context) {
        use egui::{ViewportCommand as V, WindowLevel};
        if open == self.mini.is_some() {
            return;
        }
        if open {
            self.stage = false;
            self.palette_state.close();
            let size = vec2(self.settings.window_width, self.settings.window_height);
            self.mini = Some(size);
            ctx.send_viewport_cmd(V::Fullscreen(false));
            ctx.send_viewport_cmd(V::Maximized(false));
            ctx.send_viewport_cmd(V::MinInnerSize(stage::MINI_SIZE));
            ctx.send_viewport_cmd(V::Resizable(false));
            ctx.send_viewport_cmd(V::Decorations(false));
            ctx.send_viewport_cmd(V::InnerSize(stage::MINI_SIZE));
            if self.settings.mini_on_top {
                ctx.send_viewport_cmd(V::WindowLevel(WindowLevel::AlwaysOnTop));
            }
        } else if let Some(size) = self.mini.take() {
            ctx.send_viewport_cmd(V::WindowLevel(WindowLevel::Normal));
            ctx.send_viewport_cmd(V::Decorations(true));
            ctx.send_viewport_cmd(V::Resizable(true));
            ctx.send_viewport_cmd(V::MinInnerSize(vec2(720.0, 520.0)));
            ctx.send_viewport_cmd(V::InnerSize(size / ctx.zoom_factor()));
        }
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let command = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        let alt = |key| ctx.input_mut(|i| i.consume_key(Modifiers::ALT, key));
        if command(Key::K) {
            if self.palette_state.is_open() {
                self.palette_state.close();
            } else {
                self.palette_state.open("");
            }
        }
        if self.palette_state.is_open() || self.dialog.is_some() {
            return;
        }
        let numbered = [
            (Key::Num1, Page::Home),
            (Key::Num2, Page::Liked),
            (Key::Num3, Page::Songs),
            (Key::Num4, Page::Artists),
            (Key::Num5, Page::Albums),
            (Key::Num6, Page::Playlists),
            (Key::Num7, Page::Sky),
            (Key::Num8, Page::Logbook),
            (Key::Comma, Page::Settings),
        ];
        for (key, page) in numbered {
            if command(key) {
                self.act(Action::Open(page));
            }
        }
        for (key, action) in [
            (Key::ArrowRight, Action::Next),
            (Key::ArrowLeft, Action::Previous),
            (Key::ArrowUp, Action::Volume(self.settings.volume + 0.05)),
            (Key::ArrowDown, Action::Volume(self.settings.volume - 0.05)),
            (Key::N, Action::NewPlaylist(Vec::new(), String::new())),
            (Key::M, Action::Mini(self.mini.is_none())),
        ] {
            if command(key) {
                self.act(action);
            }
        }
        if command(Key::B) {
            self.toggle_library();
        }
        for (key, step) in [(Key::Plus, 0.1), (Key::Equals, 0.1), (Key::Minus, -0.1)] {
            if command(key) {
                self.settings.zoom = (self.settings.zoom + step).clamp(0.7, 1.8);
                self.persist();
            }
        }
        if command(Key::Num0) {
            self.settings.zoom = 1.0;
            self.persist();
        }
        if command(Key::F) {
            self.stage = false;
            self.focus_search = true;
        }
        if alt(Key::ArrowLeft) || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1))
        {
            self.act(Action::Back);
        }
        if alt(Key::ArrowRight)
            || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2))
        {
            self.act(Action::Forward);
        }
        let typing = ctx.text_edit_focused();
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !typing && !egui::Popup::is_any_open(ctx) {
            if self.stage {
                self.act(Action::Stage(false));
            } else if self.mini.is_some() {
                self.act(Action::Mini(false));
            } else {
                self.list.selected.clear();
            }
        }
        // Letters belong to a focused text field, and Space and Enter to a
        // focused button.
        if typing {
            return;
        }
        let focused = ctx.memory(|memory| memory.focused().is_some());
        let plain = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if !focused && plain(Key::Space) {
            self.act(Action::Toggle);
        }
        if plain(Key::ArrowRight) {
            self.act(Action::Seek(self.position() + 5.0));
        }
        if plain(Key::ArrowLeft) {
            self.act(Action::Seek(self.position() - 5.0));
        }
        for (key, action) in [
            (Key::N, Action::Next),
            (Key::P, Action::Previous),
            (Key::M, Action::Mute),
            (Key::S, Action::Shuffle),
            (Key::R, Action::Repeat),
            (Key::Q, Action::Panel(SidePanel::Queue)),
            (Key::K, Action::Panel(SidePanel::Lyrics)),
            (Key::J, Action::ShowPlaying),
            (Key::F, Action::Stage(!self.stage)),
            (Key::B, Action::Milk(MilkAction::Backdrop(None))),
            (Key::D, Action::Milk(MilkAction::Window)),
        ] {
            if plain(key) {
                self.act(action);
            }
        }
        if plain(Key::L)
            && let Some(track) = self.current()
        {
            self.act(Action::Like(vec![track], !self.liked.contains(&track)));
        }
        if self.stage && plain(Key::V) {
            self.settings.visual = (self.settings.visual + 1) % stage::VISUALS.len();
            self.persist();
        }
        if ctx.input(|i| i.key_pressed(Key::Questionmark)) {
            self.act(Action::Shortcuts);
        } else if plain(Key::Slash) {
            self.stage = false;
            self.focus_search = true;
        }
    }
}

/// Listed in the shortcuts dialog.
pub(super) const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Playback",
        &[
            ("Space", "Play or pause"),
            ("N / P", "Next or previous song"),
            ("← / →", "Back or forward 5 seconds"),
            ("Ctrl ↑ / ↓", "Volume"),
            ("M", "Mute"),
            ("S", "Shuffle"),
            ("R", "Repeat"),
            ("L", "Like the current song"),
        ],
    ),
    (
        "Go to",
        &[
            ("Ctrl K", "Find anything"),
            ("/ or Ctrl F", "Search"),
            ("J", "The list that is playing"),
            ("Ctrl 1 to 8", "Home, Liked, Songs, Artists, Albums, Playlists, Sky, Logbook"),
            ("Ctrl ,", "Settings"),
            ("Alt ← / →", "Back or forward"),
        ],
    ),
    (
        "Window",
        &[
            ("F", "Stage: full-window player"),
            ("V", "Change the Stage visual"),
            ("B", "MilkDrop at the top, everywhere or off"),
            ("D", "MilkDrop in a window of its own"),
            ("Q", "Queue"),
            ("K", "Lyrics"),
            ("Ctrl M", "Mini player"),
            ("Ctrl B", "Collapse the library, or bring it back"),
            ("Ctrl + / −", "Zoom"),
        ],
    ),
    (
        "Lists",
        &[
            ("Enter", "Play the selected songs"),
            ("Ctrl A", "Select all"),
            ("Shift or Ctrl click", "Select several"),
            ("Delete", "Remove from this playlist"),
            ("Ctrl N", "New playlist"),
        ],
    ),
];
