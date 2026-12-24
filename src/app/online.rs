//! YouTube inside Vela: its songs in the queue, its search beside the
//! library's, and playlists by their links.

use super::*;
use crate::import::List;
use crate::settings::Through;
use crate::tube::{self, Tube};
use crate::wanted::{Song, same_title};
use crate::youtube::{self, Kind, Results, Shown, Target};
use egui::Sense;
use std::sync::mpsc::Receiver;

/// Songs in a row that may fail before playback gives up.
const PATIENCE: usize = 4;

/// Where a song is heard from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    File,
    Tube,
}

type Answer = (String, Kind, Result<Results>);

/// Where the search page looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SearchIn {
    #[default]
    Library,
    /// Every album and artist the open catalog has.
    Catalog,
    YouTube(Kind),
}
/// The song it starts from, whether it was asked for by hand, and the songs.
type Radio = (usize, bool, Result<Vec<Song>>);

#[derive(Default)]
pub(super) struct Online {
    pub(super) tube: Tube,
    /// The current song, while its sound is on the way.
    pub(super) waiting: Option<usize>,
    failures: usize,
    /// Songs YouTube could not give, which play from elsewhere.
    denied: HashSet<usize>,
    /// The sound of the current song in a few letters.
    quality: Option<(usize, Source, String)>,
    /// Songs seen online that nothing here refers to yet.
    seen: HashMap<usize, Song>,

    /// The question on its way or answered, and when the text last changed.
    asked: Option<(String, Kind)>,
    typed: Option<(String, Instant)>,
    answer: Option<Receiver<Answer>>,
    pub(super) songs: Vec<usize>,
    lists: Vec<Shown>,
    problem: Option<String>,

    radio: Option<Receiver<Radio>>,
    /// The song whose radio was asked for last.
    radio_of: Option<usize>,

    pub(super) link: String,
}

/// Played songs stay on disk up to this many gigabytes. With none, those that
/// are there go.
pub(super) fn keep_played(paths: &DataPaths, gigabytes: u32) {
    let folder = paths.kept_songs();
    if gigabytes > 0 {
        tube::keep_in(Some((folder, u64::from(gigabytes) << 30)));
        return;
    }
    tube::keep_in(None);
    std::thread::spawn(move || std::fs::remove_dir_all(folder));
}

impl VelaApp {
    /// Everywhere a song can be heard from, best first.
    pub(super) fn sources(&self, track: usize) -> Vec<Source> {
        // Kept out of everything, or no such song.
        let Some(song) = self.library.track(track).filter(|song| song.kept_out.is_none()) else { return Vec::new() };
        let through = self.settings.through;
        let tube = !song.video.is_empty() || self.wanted.tube || through == Through::YouTube;
        let mut out = Vec::new();
        for (source, there) in [
            (Source::File, !song.missing()),
            (Source::Tube, tube && !self.online.denied.contains(&track)),
        ] {
            let first = matches!(
                (source, through),
                (Source::File, Through::Files) | (Source::Tube, Through::YouTube)
            );
            if there {
                out.insert(if first { 0 } else { out.len() }, source);
            }
        }
        out
    }

    pub(super) fn source(&self, track: usize) -> Option<Source> {
        self.sources(track).first().copied()
    }

    /// Listen through something else from now on, the current song included.
    pub(super) fn listen_through(&mut self, through: Through) {
        let (active, at, before) = (self.is_active(), self.position(), self.current().and_then(|track| self.source(track)));
        self.settings.through = through;
        self.online.denied.clear();
        self.retry_unreadable();
        self.refresh_sources();
        self.persist();
        if self.current().and_then(|track| self.source(track)) == before {
            return;
        }
        self.analyses.renew();
        self.online.waiting = None;
        self.player.stop();
        self.resume_at = Some(at);
        if active {
            self.toggle_playback();
        }
    }

    /// How the current song sounds: `FLAC 912`, or where it comes from.
    pub(super) fn quality(&mut self, track: usize) -> String {
        let Some(source) = self.source(track) else { return String::new() };
        if let Some((of, from, text)) = &self.online.quality
            && (*of, *from) == (track, source)
        {
            return text.clone();
        }
        let song = &self.library.tracks[track];
        let text = match source {
            Source::Tube => "YouTube".to_owned(),
            Source::File => {
                let kind = song.path.extension().map(|kind| kind.to_string_lossy().to_uppercase()).unwrap_or_default();
                let size = song.path.metadata().map_or(0, |meta| meta.len());
                match (size * 8 / 1000).checked_div(song.duration_seconds) {
                    // Covers inside a file blur its rate a little.
                    Some(rate) if rate > 0 => format!("{kind} {rate}"),
                    _ => kind,
                }
            }
        };
        self.online.quality = Some((track, source, text.clone()));
        text
    }

    /// What there is to choose from, with what each sounds like.
    pub(super) fn through_choices(&self) -> [(Through, &'static str, &'static str); 2] {
        [
            (Through::Files, "Your files", "As good as the files are"),
            (Through::YouTube, "YouTube", "AAC at 128 kbps. Songs take a few seconds to arrive"),
        ]
    }

    pub(super) fn listening_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        preferences::heading(ui, "Listen through", palette);
        for (through, name, detail) in self.through_choices() {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
            let on = self.settings.through == through;
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            }
            let mark = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), egui::Vec2::splat(14.0));
            ui.painter().rect_stroke(mark, 0.0, egui::Stroke::new(1.0, palette.track_fill), egui::StrokeKind::Inside);
            if on {
                ui.painter().rect_filled(mark.shrink(3.0), 0.0, palette.accent);
            }
            let x = rect.left() + 42.0;
            let width = rect.right() - x - 10.0;
            widgets::text(ui, pos2(x, rect.center().y - 10.0), name, theme::medium(14.5), palette.text, width);
            widgets::text(ui, pos2(x, rect.center().y + 10.0), detail, theme::regular(13.0), palette.muted, width);
            widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
            if response.clicked() {
                self.act(Action::Through(through));
            }
        }
        self.tube_toggle(ui, palette);
        self.download_settings(ui, palette);
    }

    /// What the player can open right now: a file, or a song from YouTube
    /// once it is here.
    pub(super) fn sound(&self, track: usize) -> Option<PathBuf> {
        let song = self.library.track(track)?;
        match self.source(track)? {
            Source::File => Some(song.path.clone()),
            Source::Tube if tube::is_held(&song.video) => Some(tube::path(&song.video)),
            _ => None,
        }
    }

    /// Playing, or about to.
    pub(super) fn is_active(&self) -> bool {
        self.player.is_playing() || self.online.waiting.is_some()
    }

    /// Hold the queue at a song until it has arrived.
    pub(super) fn wait_for(&mut self, track: usize) {
        self.player.stop();
        self.resume_at = Some(0.0);
        self.online.waiting = Some(track);
        let _ = self.online.tube.failure(&self.library.tracks[track].id);
    }

    /// Those that could be downloaded: no file yet, but on YouTube.
    pub(super) fn downloadable(&self, tracks: &[usize]) -> Vec<usize> {
        let mut out = tracks.to_vec();
        out.retain(|track| self.missing(*track) && self.source(*track) == Some(Source::Tube));
        out
    }

    pub(super) fn download(&mut self, tracks: &[usize]) {
        let tracks = self.downloadable(tracks);
        if self.harbour.work().is_some() {
            self.toast("Wait until the other work is done");
            return;
        }
        let song = |track: &usize| {
            let key = self.library.tracks[*track].id.clone();
            let not = self.wanted.rejected.get(&key).cloned().unwrap_or_default();
            (key, self.song_of(*track), not)
        };
        let songs: Vec<_> = tracks.iter().map(song).collect();
        let folder = self.settings.downloads.clone().unwrap_or_else(|| self.paths.downloads());
        self.toast(format!("Downloading {}", widgets::count(songs.len(), "song")));
        self.start("Downloading", move |news, cancel| {
            let (mut links, mut matches, mut failed) = (Vec::new(), Vec::new(), Vec::new());
            let count = songs.len();
            for (at, (key, song, not)) in songs.into_iter().enumerate() {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let title = song.title.clone();
                harbour::progress(news, &format!("Downloading {title}, {} of {count}", at + 1));
                match tube::save(song, &not, &folder) {
                    Ok((found, path)) => {
                        let seconds = crate::files::length(&path);
                        links.push(crate::files::Link { key: key.clone(), path, seconds });
                        matches.push((key, found));
                    }
                    Err(error) => {
                        eprintln!("Vela download: {title}: {error:#}");
                        failed.push(title);
                    }
                }
            }
            Ok(harbour::News::Downloaded(links, matches, failed))
        });
    }

    pub(super) fn downloaded(&mut self, links: Vec<crate::files::Link>, matches: Vec<(String, youtube::Match)>, failed: &[String]) {
        for (key, found) in matches {
            if found.doubtful {
                self.wanted.doubtful.insert(key.clone());
            }
            self.wanted.videos.entry(key).or_insert(found.video);
        }
        // A song only seen in a search has to be remembered with its file.
        for link in &links {
            if let Some(track) = self.ids.get(&link.key) {
                self.wanted.songs.extend(self.online.seen.remove(track));
            }
        }
        let found = self.fill(&crate::files::Haul { files: links.len(), links, ..Default::default() });
        self.discover.housed = false;
        let mut text = format!("Downloaded {}", widgets::count(found, "song"));
        if !failed.is_empty() {
            text.push_str(&format!(". These did not come: {}", failed.join(", ")));
        }
        self.toast(text);
    }

    pub(super) fn download_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        widgets::text(ui, rect.left_center(), "Kept songs", theme::medium(14.5), palette.text, rect.width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for size in [0, 1, 2, 5, 10, 25, 50, 100, 200] {
                let label = if size == 0 { "Off".to_owned() } else { format!("{size} GB") };
                if widgets::chip(ui, &label, self.settings.keep == size, palette).clicked() {
                    self.settings.keep = size;
                    keep_played(&self.paths, size);
                    self.persist();
                }
            }
        });
        let detail = "Songs you played from YouTube stay here and start at once the next time. The oldest go first when it is full";
        ui.label(egui::RichText::new(detail).color(palette.muted));
        let folder = self.settings.downloads.clone().unwrap_or_else(|| self.paths.downloads());
        let detail = format!("Right-click a song to download it. They go to {}", folder.display());
        if harbour::step(ui, None, "Downloads", &detail, Some((crate::icons::Icon::Folder, "Change")), palette) {
            self.start("Choose a folder", |_, _| {
                let picked = rfd::FileDialog::new().set_title("Where downloaded songs go").pick_folder();
                Ok(picked.map_or(harbour::News::Nothing, harbour::News::DownloadsTo))
            });
        }
    }

    /// The match for a song was right, or another one should be looked for.
    pub(super) fn judge(&mut self, track: usize, right: bool) {
        let key = self.library.tracks[track].id.clone();
        self.wanted.doubtful.remove(&key);
        if !right && let Some(video) = self.wanted.videos.remove(&key) {
            self.wanted.rejected.entry(key).or_default().push(video);
            self.library.tracks[track].video.clear();
            if self.current() == Some(track) {
                self.wait_for(track);
            }
        }
        self.save_wanted();
        self.refresh_sources();
    }

    /// Songs whose match on YouTube may be another recording.
    pub(super) fn doubtful_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        let tracks: Vec<usize> = self.wanted.doubtful.iter().filter_map(|key| self.ids.get(key).copied()).collect();
        if tracks.is_empty() {
            return;
        }
        preferences::heading(ui, "Worth a listen", palette);
        ui.label(egui::RichText::new("YouTube had these under another name or length. If one is wrong, right-click it and try another.").color(palette.muted));
        for track in tracks.iter().take(10) {
            let song = &self.library.tracks[*track];
            let (title, artists) = (song.title.clone(), song.artists.replace(';', ","));
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
            widgets::describe(&response, egui::Role::Button, &format!("Play {title}"));
            if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            }
            let (x, y, width) = (rect.left() + 10.0, rect.center().y, rect.width() - 20.0);
            widgets::text(ui, pos2(x, y - 10.0), &title, theme::medium(14.5), palette.text, width);
            widgets::text(ui, pos2(x, y + 10.0), &artists, theme::regular(13.0), palette.muted, width);
            widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
            egui::Popup::context_menu(&response).show(|ui| self.track_menu(ui, &[*track], None, palette));
            if response.clicked() {
                self.act(Action::Play { tracks: tracks.clone(), at: tracks.iter().position(|t| t == track).unwrap_or(0), origin: Origin::default(), shuffle: false });
            }
        }
    }

    fn fetch_song(&mut self, track: usize, ctx: &egui::Context) {
        let key = self.library.tracks[track].id.clone();
        if !self.online.tube.is_busy(&key) {
            let song = self.song_of(track);
            let not = self.wanted.rejected.get(&key).cloned().unwrap_or_default();
            self.online.tube.fetch(&key, song, not, ctx);
        }
    }

    /// Have the next song here before it is needed.
    pub(super) fn fetch_ahead(&mut self, next: usize, ctx: &egui::Context) {
        let settled = self.listening.as_ref().is_some_and(|listening| listening.heard > 3.0);
        if settled
            && self.source(next) == Some(Source::Tube)
            && self.sound(next).is_none()
            && !self.online.tube.has_failed(&self.library.tracks[next].id)
        {
            self.fetch_song(next, ctx);
        }
    }

    /// Go on for ever: at the end of the queue, YouTube knows more
    /// like its last song.
    pub(super) fn fetch_radio(&mut self, last: usize, ctx: &egui::Context) {
        let video = &self.library.tracks[last].video;
        if self.settings.drift
            && !video.is_empty()
            && self.online.radio_of != Some(last)
            && self.library.tracks[last].missing()
        {
            self.ask_radio(last, false, ctx);
        }
    }

    pub(super) fn ask_radio(&mut self, track: usize, fresh: bool, ctx: &egui::Context) {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.online.radio = Some(receiver);
        self.online.radio_of = Some(track);
        let (video, ctx) = (self.library.tracks[track].video.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send((track, fresh, youtube::radio(&mut youtube::ask, &video)));
            ctx.request_repaint();
        });
    }

    pub(super) fn update_online(&mut self, ctx: &egui::Context) {
        let arrived = self.online.tube.poll();
        for (key, found) in &arrived {
            if let Some(track) = self.ids.get(key)
                && self.library.tracks[*track].video.is_empty()
            {
                self.library.tracks[*track].video.clone_from(&found.video);
                self.wanted.videos.insert(key.clone(), found.video.clone());
                if found.doubtful {
                    self.wanted.doubtful.insert(key.clone());
                }
                self.save_wanted();
            }
        }
        if let Some((track, fresh, songs)) = self.online.radio.as_ref().and_then(|radio| radio.try_recv().ok()) {
            self.online.radio = None;
            match songs {
                Ok(songs) => self.join_radio(track, fresh, songs),
                Err(error) if fresh => self.toast(format!("{error:#}")),
                Err(_) => {}
            }
        }
        self.update_search(ctx);
        let Some(track) = self.online.waiting else { return };
        if self.current() != Some(track) {
            self.online.waiting = None;
            return;
        }
        let key = self.library.tracks[track].id.clone();
        if let Some(sound) = self.sound(track) {
            self.online.waiting = None;
            let from = self.resume_at.take().unwrap_or(0.0);
            match self.player.play(&sound, self.gain(track), Duration::ZERO) {
                Ok(()) => {
                    self.online.failures = 0;
                    self.listen_to(track);
                    if from > 1.0 {
                        self.seek_to(from);
                    }
                    self.log_event("play");
                }
                Err(error) => self.give_up(track, &format!("{error:#}")),
            }
        } else if let Some(problem) = self.online.tube.failure(&key) {
            self.give_up(track, &problem);
        } else {
            self.fetch_song(track, ctx);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// A song did not come. Move on, but not through a whole queue.
    fn give_up(&mut self, track: usize, problem: &str) {
        eprintln!("Vela online: {}: {problem}", self.library.tracks[track].title);
        self.online.waiting = None;
        self.player.clear_error();
        if self.sources(track).len() > 1 {
            // It is here in another form.
            self.online.denied.insert(track);
            let at = self.resume_at.unwrap_or(0.0);
            if self.start_track(track, Duration::ZERO) && at > 1.0 {
                self.seek_to(at);
            }
            return;
        }
        self.resume_at = Some(0.0);
        self.online.failures += 1;
        self.log_event("error");
        let title = self.library.tracks[track].title.clone();
        let next = self.upcoming().filter(|next| *next != track);
        if next.is_some() && self.online.failures < PATIENCE {
            self.next();
        } else {
            self.online.failures = 0;
        }
        self.toast(format!("Could not play {title}: {problem}"));
    }

    fn join_radio(&mut self, track: usize, fresh: bool, songs: Vec<Song>) {
        let mut tracks = self.place_songs(songs);
        if fresh {
            tracks.retain(|other| *other != track);
            tracks.insert(0, track);
            let name = format!("Radio of {}", self.library.tracks[track].title);
            self.play_list(&tracks, 0, Origin { key: String::new(), name }, false);
        } else if self.current() == Some(track) {
            let held: HashSet<usize> = self.queue.tracks().iter().copied().collect();
            for other in tracks.into_iter().filter(|other| !held.contains(other)) {
                self.queue.add(other);
            }
            self.persist();
        }
    }

    // ---- Songs without a home ------------------------------------------

    /// Tracks for songs seen online: the listener's own files where there
    /// are any, known songs, and new ones for the rest.
    pub(super) fn place_songs(&mut self, songs: Vec<Song>) -> Vec<usize> {
        self.place_beside(songs, &[])
    }

    /// The same for an album some songs of are here. Those need only the
    /// title, as their files may be another edition.
    pub(super) fn place_beside(&mut self, songs: Vec<Song>, own: &[usize]) -> Vec<usize> {
        let files = Matcher::new(&self.library.tracks);
        let known = Matcher::among(&self.wanted.songs);
        let mut out = Vec::new();
        for song in songs {
            let same = |track: &&usize| !out.contains(*track) && same_title(&self.library.tracks[**track].title, &song.title);
            let mine = own.iter().find(same).or_else(|| self.ids.get(&song.key()));
            let track = match (mine, files.find(&song), known.find(&song)) {
                (Some(track), ..) => *track,
                (_, Found::Owned(track), _) => track,
                (.., Found::Owned(at)) if self.ids.contains_key(&self.wanted.songs[at].key()) => {
                    self.ids[&self.wanted.songs[at].key()]
                }
                _ => self.adopt(song),
            };
            if !out.contains(&track) {
                out.push(track);
            }
        }
        out
    }

    fn adopt(&mut self, song: Song) -> usize {
        let track = self.library.tracks.len();
        self.artwork.offer(&song.album_id, &song.cover);
        self.ids.insert(song.key(), track);
        self.library.tracks.push(song.as_track());
        self.plays.push((0, 0));
        self.shelf.adopt(&self.library.tracks[track]);
        self.online.seen.insert(track, song);
        track
    }

    /// Remember the songs that something refers to by now.
    pub(super) fn keep_songs(&mut self) {
        if self.online.seen.is_empty() {
            return;
        }
        let entries = self.store.playlists.iter().flat_map(|playlist| &playlist.entries);
        let held: HashSet<&str> = entries
            .map(|entry| entry.track.as_str())
            .chain(self.settings.favorites.iter().map(String::as_str))
            .chain(self.queue.tracks().iter().map(|track| self.library.tracks[*track].id.as_str()))
            .collect();
        let mut kept: Vec<usize> = self.online.seen.keys().copied().collect();
        kept.retain(|track| self.plays[*track].0 > 0 || held.contains(self.library.tracks[*track].id.as_str()));
        kept.sort_unstable();
        if kept.is_empty() {
            return;
        }
        for track in kept {
            self.wanted.songs.extend(self.online.seen.remove(&track));
        }
        self.save_wanted();
    }

    pub(super) fn seen_song(&self, track: usize) -> Option<&Song> {
        self.online.seen.get(&track)
    }

    // ---- Search ----------------------------------------------------------

    fn update_search(&mut self, ctx: &egui::Context) {
        if let Some((query, kind, results)) = self.online.answer.as_ref().and_then(|answer| answer.try_recv().ok()) {
            self.online.answer = None;
            if self.online.asked == Some((query, kind)) {
                match results {
                    Ok(results) => {
                        self.online.songs = self.place_songs(results.songs);
                        for list in &results.lists {
                            self.artwork.offer(&cover_of(list), &list.cover);
                        }
                        self.online.lists = results.lists;
                        self.online.problem = None;
                    }
                    Err(error) => self.online.problem = Some(format!("{error:#}")),
                }
                self.list.rows_key = 0;
            }
        }
        let query = self.query.trim().to_owned();
        let SearchIn::YouTube(kind) = self.search_in else { return };
        if self.page != Page::Search || query.is_empty() {
            return;
        }
        let wanted = (query, kind);
        if self.online.asked.as_ref() == Some(&wanted) {
            return;
        }
        // Wait for a pause in the typing. Each question starts a program.
        let paused = match &self.online.typed {
            Some((text, at)) if *text == wanted.0 => at.elapsed(),
            Some(_) => {
                self.online.typed = Some((wanted.0.clone(), Instant::now()));
                Duration::ZERO
            }
            None => {
                self.online.typed = Some((wanted.0.clone(), Instant::now() - Duration::from_secs(1)));
                Duration::from_secs(1)
            }
        };
        if paused < Duration::from_millis(600) {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        self.online.asked = Some(wanted.clone());
        self.online.songs.clear();
        self.online.lists.clear();
        self.online.problem = None;
        let (sender, receiver) = std::sync::mpsc::channel();
        self.online.answer = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (query, kind) = wanted;
            let results = match youtube::read_link(&query) {
                Some(Target::Video(video)) => {
                    youtube::video(&mut youtube::ask, &video).map(|songs| Results { songs, lists: Vec::new() })
                }
                _ => youtube::search(&mut youtube::ask, &query, kind),
            };
            let _ = sender.send((query, kind, results));
            ctx.request_repaint();
        });
    }

    /// The library, or one of the kinds of things YouTube has.
    pub(super) fn search_tabs(&mut self, ui: &mut Ui, palette: &Palette) {
        let area = content_rect(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        let mut x = area.left();
        let tabs = [
            (SearchIn::Library, "Your library"),
            (SearchIn::Catalog, "All music"),
            (SearchIn::YouTube(Kind::Songs), "YouTube"),
            (SearchIn::YouTube(Kind::Playlists), "Playlists there"),
        ];
        for (at, (place, label)) in tabs.into_iter().enumerate() {
            let cell = widgets::Cell::new(label).text(label).active(self.search_in == place);
            let width = cell.width(ui).min(area.right() - x);
            if width < 40.0 {
                break;
            }
            let tab = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
            if cell.show(ui, tab, ("search-tab", at), palette).clicked() {
                self.search_in = place;
                self.list.selected.clear();
                self.list.rows_key = 0;
            }
            x += width;
            widgets::vline(ui, rect, x, palette);
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    pub(super) fn draw_online_results(&mut self, ui: &mut Ui, palette: &Palette) {
        let songs = self.online.songs.clone();
        if !songs.is_empty() {
            self.draw_table(ui, &songs, palette);
            return;
        }
        let lists = self.online.lists.clone();
        if !lists.is_empty() {
            self.draw_online_lists(ui, &lists, palette);
            return;
        }
        ui.add_space(90.0);
        ui.vertical_centered(|ui| {
            let (title, detail) = match &self.online.problem {
                Some(problem) => ("No connection.", problem.as_str()),
                None if self.online.answer.is_some() || self.online.asked.is_none() => ("Listening…", "Asking YouTube"),
                None => ("Nothing on the horizon.", "YouTube has nothing by that name"),
            };
            ui.label(egui::RichText::new(title).font(theme::display(22.0)));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(detail).color(palette.muted));
        });
    }

    fn draw_online_lists(&mut self, ui: &mut Ui, lists: &[Shown], palette: &Palette) {
        let area = content_rect(ui);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (at, list) in lists.iter().enumerate() {
            let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
            let rect = Rect::from_x_y_ranges(area.x_range(), full.y_range());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let response = ui.interact(rect, ui.scope_id().with(("online-list", at)), Sense::click());
            widgets::describe(&response, egui::Role::Button, &format!("Add {}", list.name));
            if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            }
            let art = Rect::from_min_size(rect.min, egui::Vec2::splat(rect.height() - 1.0));
            self.paint_cover(ui, art, &cover_of(list));
            let x = art.right() + 16.0;
            let width = rect.right() - x - 90.0;
            widgets::text(ui, pos2(x, rect.center().y - 11.0), &list.name, theme::medium(15.0), palette.text, width);
            widgets::text(ui, pos2(x, rect.center().y + 11.0), &list.detail, theme::regular(13.0), palette.secondary, width);
            widgets::caption(ui, pos2(rect.right() - 74.0, rect.center().y), "Add", palette.accent, 60.0);
            widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.act(Action::AddOnline(list.id.clone()));
            }
        }
    }

    /// Bring a public playlist aboard.
    pub(super) fn add_online(&mut self, id: String) {
        self.start("Reading the playlist", move |_, cancel| {
            let mut ask = |what: &str, most| tube::describe(what, most, cancel);
            let (name, songs) = youtube::playlist(&mut ask, &id)?;
            let name = if name.is_empty() { "From YouTube" } else { &name };
            Ok(harbour::News::Fetched(vec![List::new(name, &format!("youtube:{id}"), songs)], Vec::new()))
        });
    }

    pub(super) fn draw_link_field(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.online.link)
                    .hint_text("Or paste a link to any public playlist")
                    .font(theme::regular(15.0))
                    .background_color(palette.surface_raised)
                    .margin(vec2(12.0, 9.0))
                    .desired_width((ui.available_width() - 130.0).clamp(180.0, 460.0))
                    .char_limit(300),
            );
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if widgets::button(ui, None, "Add", false, palette).clicked() || entered {
                self.act(Action::AddLink);
            }
        });
    }

    pub(super) fn add_link(&mut self) {
        match youtube::read_link(&self.online.link) {
            Some(Target::List(id)) => {
                self.online.link.clear();
                self.add_online(id);
            }
            Some(Target::Video(_)) => {
                self.set_query(self.online.link.trim().to_owned());
                self.online.link.clear();
                self.search_in = SearchIn::YouTube(Kind::Songs);
                self.open(Page::Search);
            }
            None => self.toast("That is not a link to a song or playlist on YouTube"),
        }
    }

}

/// The name a playlist's cover is kept under.
fn cover_of(list: &Shown) -> String {
    format!("yt-{}", list.id)
}
