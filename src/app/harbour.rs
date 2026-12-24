//! Where music comes aboard: importing playlists, and finding files for the
//! songs that are still missing.

use super::accounts::Accounts;
use super::preferences::heading;
use super::*;
use crate::files::{self, Haul};
use crate::icons::{self, Icon};
use crate::google::{Client, YouTube};
use crate::import::{self, Account, List};
use crate::export::{self, Format};
use crate::m3u;
use crate::store::Entry;
use crate::wanted::{self, Found, Matcher, Row, Song};
use crate::youtube::Match;
use egui::{ScrollArea, Sense, Stroke, StrokeKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

/// What a worker thread reports.
pub(super) enum News {
    Progress(String),
    /// Lists to choose from, and the account their songs are still in. Lists
    /// from files bring their songs along.
    Lists(Vec<List>, Option<Arc<dyn Account>>),
    Fetched(Vec<List>, Vec<String>),
    YouTube(Arc<YouTube>),
    /// Where downloaded songs go from now on.
    DownloadsTo(PathBuf),
    /// Files of downloaded songs, their matches, and the names of those that
    /// did not come.
    Downloaded(Vec<files::Link>, Vec<(String, Match)>, Vec<String>),
    /// Songs from YouTube with their details read again.
    Renewed(Vec<Song>),
    Saved(PathBuf),
    Hauled(Haul),
    /// A library was read. The folder is one just chosen, to be remembered.
    Library(Box<Library>, landing::Place, Option<PathBuf>),
    /// New MilkDrop presets.
    Presets,
    /// A file dialog that was closed.
    Nothing,
    Failed(String),
}

pub(super) fn progress(news: &Sender<News>, text: &str) {
    let _ = news.send(News::Progress(text.to_owned()));
}

struct Job {
    news: Receiver<News>,
    label: String,
    cancel: Arc<AtomicBool>,
}

struct Offer {
    list: List,
    on: bool,
    /// Counted once the songs are known.
    missing: Option<usize>,
}

#[derive(Default)]
pub(super) struct Harbour {
    job: Option<Job>,
    offers: Vec<Offer>,
    from: Option<Arc<dyn Account>>,
    pub(super) accounts: Accounts,
    problem: Option<String>,
}

impl Harbour {
    /// What is being done, if anything.
    pub(super) fn work(&self) -> Option<&str> {
        self.job.as_ref().map(|job| job.label.as_str())
    }

    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub(super) fn set_problem(&mut self, problem: Option<String>) {
        self.problem = problem;
    }

}

impl VelaApp {
    pub(super) fn missing(&self, track: usize) -> bool {
        self.library.track(track).is_none_or(|track| track.missing())
    }

    /// Files always play; other songs from where the listener chose.
    pub(super) fn playable(&self, track: usize) -> bool {
        self.source(track).is_some()
    }

    #[cfg(test)]
    pub(super) fn importing(&self) -> bool {
        self.harbour.job.is_some()
    }

    #[cfg(test)]
    pub(super) fn offered(&self) -> Vec<(String, usize, Option<usize>)> {
        let offers = self.harbour.offers.iter();
        offers.map(|offer| (offer.list.name.clone(), offer.list.total, offer.missing)).collect()
    }

    /// What can play decides what the lists show.
    pub(super) fn refresh_sources(&mut self) {
        self.refresh_playlists();
        self.index_likes();
    }

    pub(super) fn save_wanted(&mut self) {
        if let Err(error) = self.wanted.save(&self.paths.wanted()) {
            self.toast(format!("Could not save the import: {error:#}"));
        }
    }

    // ---- Work in the background ----------------------------------------

    pub(super) fn start(&mut self, label: &str, work: impl FnOnce(&Sender<News>, &AtomicBool) -> Result<News> + Send + 'static) {
        if self.harbour.job.is_some() {
            return;
        }
        let (sender, news) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.harbour.problem = None;
        self.harbour.job = Some(Job {
            news,
            label: label.to_owned(),
            cancel: cancel.clone(),
        });
        std::thread::spawn(move || {
            let last = work(&sender, &cancel).unwrap_or_else(|error| News::Failed(format!("{error:#}")));
            let _ = sender.send(last);
        });
    }

    pub(super) fn cancel_job(&mut self) {
        if let Some(job) = &self.harbour.job {
            job.cancel.store(true, Relaxed);
        }
    }

    pub(super) fn update_harbour(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect());
        if self.page == Page::Milkdrop && !dropped.is_empty() {
            self.add_presets(&dropped);
        } else if let Some(path) = dropped.into_iter().next() {
            if path.is_dir() {
                self.take_folder(path);
            } else if self.waiting.is_none() {
                self.act(Action::Import(path));
            }
        }
        let Some(job) = &mut self.harbour.job else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(150));
        let news = match job.news.try_recv() {
            Ok(News::Progress(text)) => {
                job.label = text;
                return;
            }
            Ok(news) => news,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => News::Failed("the work stopped unexpectedly".into()),
        };
        self.harbour.job = None;
        match news {
            News::Progress(_) | News::Nothing => {}
            News::Lists(lists, from) => self.offer(lists, from),
            News::Fetched(lists, closed) => {
                self.bring_aboard(&lists);
                if !closed.is_empty() {
                    let names = closed.join(", ");
                    self.harbour.problem = Some(format!("These could not be read: {names}"));
                }
            }
            News::YouTube(account) => self.youtube_signed_in(account),
            News::DownloadsTo(folder) => {
                self.settings.downloads = Some(folder);
                self.persist();
            }
            News::Downloaded(links, matches, failed) => self.downloaded(links, matches, &failed),
            News::Renewed(songs) => self.take_details(&songs),
            News::Library(library, place, chosen) => self.land(ctx, *library, place, chosen),
            News::Presets => self.milk.rescan(),
            News::Hauled(haul) => {
                let found = self.fill(&haul);
                self.tell_haul(&haul, found);
            }
            News::Saved(path) => self.toast(format!("Saved {}", path.display())),
            News::Failed(problem) => {
                if self.waiting.is_none() {
                    self.toast(problem.clone());
                }
                self.harbour.problem = Some(problem);
            }
        }
    }

    /// Playlists, or the client file that signing in to YouTube needs.
    pub(super) fn import_file(&mut self, path: PathBuf) {
        self.open(Page::Import);
        if let Ok(client) = Client::read(&path) {
            self.youtube_sign_in(client);
            return;
        }
        self.start("Reading the file", move |_, _| Ok(News::Lists(import::read(&path)?, None)));
    }

    pub(super) fn choose_file(&mut self) {
        self.start("Choose a file", |_, _| {
            let picked = rfd::FileDialog::new()
                .set_title("Import playlists")
                .add_filter("Playlists", &["zip", "csv", "json", "m3u8", "m3u"])
                .pick_file();
            match picked {
                Some(path) => Ok(News::Lists(import::read(&path)?, None)),
                None => Ok(News::Nothing),
            }
        });
    }

    /// Show lists for the listener to choose from.
    pub(super) fn offer(&mut self, lists: Vec<List>, from: Option<Arc<dyn Account>>) {
        let matcher = Matcher::new(&self.library.tracks);
        self.harbour.offers = lists
            .into_iter()
            .map(|list| Offer {
                on: list.total > 0,
                missing: from.is_none().then(|| {
                    let songs = list.songs.iter();
                    songs.filter(|song| !matches!(matcher.find(song), Found::Owned(_))).count()
                }),
                list,
            })
            .collect();
        self.harbour.from = from;
        self.open(Page::Import);
    }

    pub(super) fn accept_offers(&mut self) {
        let offers = std::mem::take(&mut self.harbour.offers);
        let mut lists: Vec<List> = offers.into_iter().filter(|offer| offer.on).map(|offer| offer.list).collect();
        let Some(account) = self.harbour.from.take() else {
            self.bring_aboard(&lists);
            return;
        };
        self.start("Reading your playlists", move |news, cancel| {
            let closed = import::fetch(&*account, &mut lists, cancel, &|text| progress(news, text))?;
            Ok(News::Fetched(lists, closed))
        });
    }

    // ---- The import itself ---------------------------------------------

    /// Take lists over: songs in the library become ordinary entries, the
    /// others are remembered as missing. Nothing already here is removed.
    /// Returns how many songs there were, how many entries are new, and how
    /// many songs have no file.
    pub(super) fn merge_lists(&mut self, lists: &[List]) -> (usize, usize, usize) {
        let matcher = Matcher::new(&self.library.tracks);
        let mut known: HashMap<String, usize> =
            self.wanted.songs.iter().enumerate().map(|(at, song)| (song.key(), at)).collect();
        // One recording may be on both services, or on one under two IDs.
        let kin = Matcher::among(&self.wanted.songs);
        let (mut all, mut absent) = (HashSet::new(), HashSet::new());
        let mut added = 0;
        for list in lists {
            let mut rows: Vec<(String, Entry)> = Vec::new();
            for song in &list.songs {
                let key = song.key();
                all.insert(key.clone());
                let track = match matcher.find(song) {
                    Found::Owned(index) => self.library.tracks[index].id.clone(),
                    _ => {
                        let held = known.get(&key).copied().or_else(|| match kin.find(song) {
                            Found::Owned(at) => Some(at),
                            _ => None,
                        });
                        let at = held.unwrap_or_else(|| {
                            self.wanted.songs.push(song.clone());
                            self.wanted.songs.len() - 1
                        });
                        known.insert(key.clone(), at);
                        let home = self.wanted.songs[at].key();
                        if held.is_some() {
                            // Its key is what lists refer to, so only what
                            // the key is not made of may be filled in.
                            let kept = &mut self.wanted.songs[at];
                            if kept.isrc.is_empty() {
                                kept.isrc.clone_from(&song.isrc);
                            }
                            if kept.video == song.video && song.read.is_some() {
                                kept.read = song.read;
                            }
                            if kept.cover.is_empty() && kept.album_id.is_empty() {
                                kept.cover.clone_from(&song.cover);
                                kept.album_id.clone_from(&song.album_id);
                            }
                            if kept.video.is_empty() && !song.video.is_empty() {
                                self.wanted.videos.entry(home.clone()).or_insert_with(|| song.video.clone());
                            }
                        }
                        absent.insert(home.clone());
                        home
                    }
                };
                rows.push((key, Entry { track, at: song.added }));
            }
            added += if list.liked { self.merge_likes(rows) } else { self.merge_playlist(list, rows) };
        }
        for song in &self.wanted.songs {
            let last = self.library.tracks.len();
            let track = *self.ids.entry(song.key()).or_insert(last);
            if track == last {
                self.library.tracks.push(song.as_track());
                self.artwork.offer(&song.album_id, &song.cover);
            }
            if let Some(video) = self.wanted.videos.get(&song.key()) {
                self.library.tracks[track].video.clone_from(video);
            }
        }
        self.save_wanted();
        self.save_store();
        self.reindex();
        self.persist();
        (all.len(), added, absent.len())
    }

    /// Take over lists the listener chose, and show what came of it.
    pub(super) fn bring_aboard(&mut self, lists: &[List]) {
        let (all, added, absent) = self.merge_lists(lists);
        // Files a playlist points at outside the library.
        let songs = lists.iter().flat_map(|list| &list.songs).filter(|song| !song.file.as_os_str().is_empty());
        let links = songs.map(|song| files::Link { key: song.key(), path: song.file.clone(), seconds: song.seconds });
        let absent = absent - self.fill(&Haul { links: links.collect(), ..Haul::default() });
        self.wanted.synced_at = Some(dates::now());
        self.save_wanted();
        let songs = widgets::count(all, "song");
        self.toast(match (added, absent) {
            (0, _) => format!("Nothing new: all {songs} were here already"),
            (_, 0) => format!("Imported {songs}. You own every one of them"),
            (_, n) if self.wanted.tube => format!("Imported {songs}. {} have no file and play from YouTube", widgets::number(n)),
            (_, n) => format!("Imported {songs}. {} have no file yet: see Settings", widgets::number(n)),
        });
        let only = lists.iter().filter(|list| !list.liked).collect::<Vec<_>>();
        let one = self.store.playlists.iter().find(|playlist| {
            only.len() == 1 && lists.len() == 1 && playlist.spotify.as_ref() == Some(&only[0].id)
        });
        self.open(one.map_or(Page::Playlists, |playlist| Page::Playlist(format!("own:{}", playlist.id))));
    }

    fn merge_likes(&mut self, rows: Vec<(String, Entry)>) -> usize {
        let mut held: HashSet<String> = self.settings.favorites.iter().cloned().collect();
        let dated = rows.iter().all(|(_, entry)| entry.at.is_some());
        let mut added = 0;
        // Lists have the newest first; likes here are oldest first.
        for (key, entry) in rows.into_iter().rev() {
            if self.wanted.liked.insert(key) && held.insert(entry.track.clone()) {
                if let Some(at) = entry.at {
                    self.settings.liked_at.insert(entry.track.clone(), at);
                }
                self.settings.favorites.push(entry.track);
                added += 1;
            }
        }
        if added > 0 && dated {
            let at = &self.settings.liked_at;
            self.settings.favorites.sort_by_key(|id| at.get(id).copied().unwrap_or(i64::MIN));
        }
        added
    }

    fn merge_playlist(&mut self, list: &List, rows: Vec<(String, Entry)>) -> usize {
        let plain = normalize(&list.name);
        let original = self
            .playlists
            .iter()
            .find(|playlist| playlist.stored.is_none() && normalize(&playlist.name) == plain)
            .map(|playlist| (playlist.name.clone(), shelf::entries(&self.library, &playlist.name)));
        self.store.merge(&list.name, &list.id, original, rows)
    }

    /// Songs still to find: missing, in a list, and not waved off.
    pub(super) fn index_missing(&mut self) {
        let listed = self.playlists.iter().flat_map(|playlist| playlist.tracks.iter().chain(&playlist.absent));
        let liked = self.settings.favorites.iter().filter_map(|id| self.ids.get(id));
        let mut rows: Vec<usize> = listed
            .chain(liked)
            .copied()
            .filter(|track| self.missing(*track) && self.library.tracks[*track].kept_out.is_none())
            .filter(|track| !self.wanted.skipped.contains(&self.library.tracks[*track].id))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        // By album, the way they would be bought.
        rows.sort_by_cached_key(|track| {
            let track = &self.library.tracks[*track];
            (normalize(&track.artists), normalize(&track.album), normalize(&track.title))
        });
        self.missing_rows = rows;
    }

    pub(super) fn skip_missing(&mut self, tracks: &[usize]) {
        let ids = tracks.iter().map(|track| self.library.tracks[*track].id.clone());
        self.wanted.skipped.extend(ids);
        self.index_missing();
        self.list.selected.clear();
        self.save_wanted();
    }

    pub(super) fn unskip(&mut self) {
        self.wanted.skipped.clear();
        self.index_missing();
        self.save_wanted();
    }

    // ---- Filling the gaps ------------------------------------------------

    /// The songs still to find, for a worker thread.
    fn gaps(&self) -> Vec<Song> {
        self.missing_rows.iter().map(|track| self.song_of(*track)).collect()
    }

    pub(super) fn fill_from_csv(&mut self) {
        let (songs, library) = (self.gaps(), self.library.root.clone());
        self.start("Choose a CSV of your files", move |news, cancel| {
            let dialog = rfd::FileDialog::new().set_title("A list of your music files");
            let Some(path) = dialog.add_filter("Lists", &["csv", "txt", "tsv"]).pick_file() else {
                return Ok(News::Nothing);
            };
            let _ = news.send(News::Progress("Matching your files".into()));
            let (found, gone) = files::in_csv(&path, &library, cancel)?;
            Ok(News::Hauled(files::pair(&songs, &found, gone)))
        });
    }

    pub(super) fn fill_from_folder(&mut self) {
        let songs = self.gaps();
        self.start("Choose a folder", move |news, cancel| {
            let dialog = rfd::FileDialog::new().set_title("Look for missing songs in");
            let Some(folder) = dialog.pick_folder() else {
                return Ok(News::Nothing);
            };
            let tell = |text: &str| {
                let _ = news.send(News::Progress(text.to_owned()));
            };
            tell("Reading the folder");
            let found = files::in_folder(&folder, cancel, &tell)?;
            Ok(News::Hauled(files::pair(&songs, &found, 0)))
        });
    }

    pub(super) fn fill_by_hand(&mut self, track: usize) {
        let song = self.song_of(track);
        self.start("Choose the file", move |_, _| {
            let title = format!("Choose the file for {}", song.title);
            let dialog = rfd::FileDialog::new().set_title(title);
            let Some(path) = dialog.add_filter("Music", files::PLAYABLE).pick_file() else {
                return Ok(News::Nothing);
            };
            files::check(&path)?;
            let seconds = files::length(&path);
            let link = files::Link { key: song.key(), path, seconds };
            Ok(News::Hauled(Haul { links: vec![link], files: 1, ..Haul::default() }))
        });
    }

    /// Give missing songs their files, and say for how many. Track numbers in
    /// use stay valid.
    pub(super) fn fill(&mut self, haul: &Haul) -> usize {
        let known: HashMap<&Path, usize> =
            self.library.tracks.iter().enumerate().map(|(at, track)| (track.path.as_path(), at)).collect();
        let (mut names, mut joined) = (HashMap::new(), Vec::new());
        for link in &haul.links {
            let Some(&track) = self.ids.get(&link.key).filter(|track| self.missing(**track)) else {
                continue;
            };
            self.wanted.found.insert(link.key.clone(), link.path.clone());
            match known.get(link.path.as_path()) {
                // In the library already, under a name that did not match.
                Some(file) => {
                    names.insert(link.key.clone(), self.library.tracks[*file].id.clone());
                    joined.push((link, *file, true));
                }
                None => joined.push((link, track, false)),
            }
        }
        let found = joined.len();
        for (link, track, held) in joined {
            if !held {
                let song = &mut self.library.tracks[track];
                song.path.clone_from(&link.path);
                song.duration_seconds = if link.seconds > 0 { link.seconds } else { song.duration_seconds };
            }
            self.ids.insert(link.key.clone(), track);
        }
        take_places(&names, &mut self.store, &mut self.settings);
        if found > 0 {
            self.save_wanted();
            self.save_store();
            self.reindex();
            self.persist();
        }
        found
    }

    pub(super) fn tell_haul(&mut self, haul: &Haul, found: usize) {
        let mut text = match (found, haul.files) {
            (0, files) => format!("No missing song among {}", widgets::count(files, "file")),
            (found, _) => format!("Found {}. {} to go", widgets::count(found, "song"), widgets::number(self.missing_rows.len())),
        };
        if haul.similar > 0 {
            text.push_str(&format!(". {} only in another length", widgets::number(haul.similar)));
        }
        if haul.gone > 0 {
            text.push_str(&format!(". {} not where the list says", widgets::count(haul.gone, "file")));
        }
        self.toast(text);
    }

    /// Undo a link to a file. The song goes back on the missing list.
    pub(super) fn unlink(&mut self, track: usize) {
        let song = &mut self.library.tracks[track];
        if self.wanted.found.remove(&song.id).is_none() {
            return;
        }
        song.path = PathBuf::new();
        self.drop_from_queue(&HashSet::from([track]));
        self.save_wanted();
        self.reindex();
        self.persist();
    }

    // ---- The list to take along ----------------------------------------

    pub(super) fn song_of(&self, track: usize) -> Song {
        if let Some(song) = self.seen_song(track) {
            return song.clone();
        }
        let track = &self.library.tracks[track];
        let known = self.wanted.songs.iter().find(|song| track.missing() && song.key() == track.id);
        known.cloned().map(|song| Song { video: track.video.clone(), ..song }).unwrap_or_else(|| Song {
            id: track.track_id.clone(),
            title: track.title.clone(),
            artists: track.artists.clone(),
            album: track.album.clone(),
            album_id: track.album_id.clone(),
            seconds: track.duration_seconds,
            added: track.added,
            video: track.video.clone(),
            ..Song::default()
        })
    }

    pub(super) fn export_rows(&self, tracks: &[usize]) -> Vec<Row> {
        let mut lists: HashMap<usize, Vec<String>> = HashMap::new();
        for track in self.whole(&Page::Liked) {
            lists.entry(track).or_default().push("Liked Songs".into());
        }
        for playlist in &self.playlists {
            for track in playlist.tracks.iter().chain(&playlist.absent) {
                let names = lists.entry(*track).or_default();
                if !names.contains(&playlist.name) {
                    names.push(playlist.name.clone());
                }
            }
        }
        let matcher = Matcher::new(&self.library.tracks);
        let row = |track: &usize| {
            let song = self.song_of(*track);
            let owned = !self.missing(*track);
            let note = match matcher.find(&song) {
                Found::Similar(other) if !owned => {
                    let length = widgets::format_time(self.library.tracks[other].duration_seconds);
                    format!("Your library has a version of {length}")
                }
                _ => String::new(),
            };
            Row {
                owned,
                lists: lists.get(track).cloned().unwrap_or_default(),
                note,
                song,
                file: self.library.tracks[*track].path.clone(),
            }
        };
        tracks.iter().map(row).collect()
    }

    pub(super) fn export(&mut self, tracks: &[usize], name: &str, format: Format) {
        let rows = self.export_rows(tracks);
        let name = name.to_owned();
        let safe = |c: char| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c };
        let (kind, extension) = match format {
            Format::Csv => ("Spreadsheet", "csv"),
            Format::M3u8 => ("Playlist", "m3u8"),
        };
        let file = format!("{}.{extension}", name.chars().map(safe).collect::<String>());
        self.start("Saving the list", move |_, _| {
            let picked = rfd::FileDialog::new()
                .set_title("Export songs")
                .add_filter(kind, &[extension])
                .set_file_name(file)
                .save_file();
            let Some(path) = picked else {
                return Ok(News::Nothing);
            };
            // The dialog has already asked about replacing a file.
            let bytes = match format {
                Format::Csv => wanted::to_csv(&rows)?,
                Format::M3u8 => m3u::write(&path, &name, &rows).into_bytes(),
            };
            std::fs::write(&path, bytes)?;
            Ok(News::Saved(path))
        });
    }

    // ---- Sharing with other players --------------------------------------

    /// Likes and playlists with everything in them, playable here or not.
    pub(super) fn all_lists(&self) -> Vec<(String, Vec<export::Entry>)> {
        let known: HashMap<String, &Song> = self.wanted.songs.iter().map(|song| (song.key(), song)).collect();
        let entry = |id: &str, added: Option<i64>| {
            let track = self.ids.get(id).map(|track| &self.library.tracks[*track])?;
            let song = known.get(id).filter(|_| track.missing()).map(|song| (*song).clone()).unwrap_or_else(|| Song {
                id: track.track_id.clone(),
                title: track.title.clone(),
                artists: track.artists.clone(),
                album: track.album.clone(),
                seconds: track.duration_seconds,
                ..Song::default()
            });
            let song = Song { video: track.video.clone(), ..song };
            (song.title != super::accounts::FORGOTTEN).then(|| export::Entry { song, added, file: track.path.clone() })
        };
        let likes = self.settings.favorites.iter().rev();
        let likes: Vec<_> = likes.filter_map(|id| entry(id, self.settings.liked_at.get(id).copied())).collect();
        let mut out = vec![("Liked Songs".to_owned(), likes)];
        for playlist in &self.playlists {
            let stored = self.store.playlists.iter().find(|stored| Some(stored.id) == playlist.stored);
            // A stored playlist has its own order, with songs not shown here.
            let entries = stored.map_or_else(|| shelf::entries(&self.library, &playlist.name), |stored| stored.entries.clone());
            out.push((playlist.name.clone(), entries.iter().filter_map(|e| entry(&e.track, e.at)).collect()));
        }
        out.retain(|(_, entries)| !entries.is_empty());
        out
    }

    pub(super) fn export_all(&mut self) {
        let lists = self.all_lists();
        self.start("Saving your playlists", move |_, _| {
            let dialog = rfd::FileDialog::new().set_title("Export playlists and likes").add_filter("Spreadsheet", &["csv"]);
            let Some(path) = dialog.set_file_name("Playlists.csv").save_file() else {
                return Ok(News::Nothing);
            };
            std::fs::write(&path, export::to_csv(&lists)?)?;
            Ok(News::Saved(path))
        });
    }

    fn draw_export(&mut self, ui: &mut Ui, palette: &Palette) {
        let detail = "One CSV file with everything. Vela and most transfer services can read it";
        if step(ui, None, "Export playlists and likes", detail, Some((Icon::Download, "Export")), palette) {
            self.act(Action::ExportAll);
        }
    }

    /// The list as text, one song a line.
    pub(super) fn songs_as_text(&self, tracks: &[usize]) -> String {
        let line = |track: &usize| {
            let track = &self.library.tracks[*track];
            format!("{} – {}", track.artists.replace(';', ","), track.title)
        };
        tracks.iter().map(line).collect::<Vec<_>>().join("\r\n")
    }

    // ---- The page --------------------------------------------------------

    pub(super) fn draw_import(&mut self, ui: &mut Ui, palette: &Palette) {
        ScrollArea::vertical()
            .id_salt("page-import")
            .auto_shrink(false)
            .show(ui, |ui| {
                self.draw_banner(ui, "Come aboard", "Playlists and liked songs from YouTube, or from a file", palette);
                let area = content_rect(ui);
                let indent = area.left() - ui.max_rect().left();
                ui.horizontal_top(|ui| {
                    ui.add_space(indent);
                    ui.vertical(|ui| {
                        ui.set_width(area.width().min(760.0));
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        self.draw_job(ui, palette);
                        if self.harbour.offers.is_empty() {
                            self.draw_youtube(ui, palette);
                            self.draw_from_file(ui, palette);
                        } else {
                            self.draw_offers(ui, palette);
                        }
                        ui.add_space(50.0);
                    });
                });
            });
    }

    pub(super) fn draw_job(&mut self, ui: &mut Ui, palette: &Palette) {
        if let Some(job) = &self.harbour.job {
            let label = job.label.clone();
            ui.add_space(24.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
            ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            // A row of blocks with a lit one travelling along it.
            let steps = (rect.width() / 12.0) as usize;
            let at = (ui.input(|i| i.time) * 14.0) as usize % steps.max(1);
            for step in 0..steps {
                let behind = (at + steps - step) % steps;
                let color = palette.ramp.get(behind).copied().unwrap_or(palette.outline);
                let block = Rect::from_min_size(pos2(rect.left() + step as f32 * 12.0, rect.bottom() - 6.0), vec2(10.0, 6.0));
                ui.painter().rect_filled(block, 0.0, color);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(60));
            widgets::text(ui, pos2(rect.left() + 18.0, rect.center().y - 3.0), &label, theme::medium(15.0), palette.text, rect.width() - 150.0);
            let cancel = Rect::from_min_max(pos2(rect.right() - 110.0, rect.top()), rect.max - vec2(0.0, 6.0));
            if widgets::Cell::new("Cancel").text("Cancel").show(ui, cancel, "cancel-job", palette).clicked() {
                self.act(Action::CancelJob);
            }
        } else if let Some(problem) = self.harbour.problem.clone() {
            ui.add_space(24.0);
            egui::Frame::new()
                .stroke(Stroke::new(1.0, palette.danger))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(problem).color(palette.text));
                });
        }
    }

    fn draw_from_file(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "From a file", palette);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), Sense::click());
        widgets::describe(&response, egui::Role::Button, "Choose a file to import");
        let over = ui.input(|i| !i.raw.hovered_files.is_empty());
        let lit = over || response.hovered() || response.has_focus();
        let color = if lit { palette.accent } else { palette.track_fill };
        ui.painter().rect_filled(rect, 0.0, if lit { palette.surface_raised } else { palette.surface });
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, color), StrokeKind::Inside);
        if lit {
            crate::pixel::handles(ui, rect, palette.accent);
        }
        icons::paint(ui, Icon::Download, pos2(rect.left() + 56.0, rect.center().y), 48.0, palette.accent);
        let x = rect.left() + 104.0;
        let width = rect.width() - 120.0;
        let title = if over { "Let go to import" } else { "Drop a file, or click to choose" };
        widgets::text(ui, pos2(x, rect.center().y - 12.0), title, theme::display(22.0), palette.text, width);
        widgets::text(ui, pos2(x, rect.center().y + 16.0), "Reads .zip, .csv, .json, .m3u and .m3u8", theme::regular(14.0), palette.secondary, width);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.act(Action::ChooseFile);
        }
        for (name, detail, button, link) in [
            (
                "Exportify",
                "Runs in your browser. “Export All” saves playlists and liked songs in one file",
                "Open Exportify",
                "https://exportify.app/",
            ),
            (
                "Spotify's own copy",
                "Ask Spotify for your account data. It arrives by email some days later",
                "Request it",
                "https://www.spotify.com/account/privacy/",
            ),
        ] {
            if step(ui, None, name, detail, Some((Icon::ExternalLink, button)), palette) {
                self.act(Action::Link(link.into()));
            }
        }
        step(ui, None, "Any other CSV", "Needs a title and an artist column. A playlist column is used when there is one", None, palette);
        heading(ui, "Take them with you", palette);
        self.draw_export(ui, palette);
    }

    pub(super) fn import_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Playlists from elsewhere", palette);
        let detail = "With your YouTube account, by a link, or from a file";
        if step(ui, None, "Import playlists and liked songs", detail, Some((Icon::Download, "Import")), palette) {
            self.act(Action::Open(Page::Import));
        }
        self.draw_export(ui, palette);
    }

    /// The one place that speaks of songs without a file.
    pub(super) fn missing_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Missing songs", palette);
        self.draw_job(ui, palette);
        let left = self.missing_rows.len();
        if left == 0 {
            step(ui, None, "Nothing is missing", "Songs you import that have no file here are listed in this place", None, palette);
        } else {
            let title = format!("{} to find", widgets::count(left, "song"));
            let detail = "In playlists you imported, without a file. Right-click one to choose its file";
            if step(ui, None, &title, detail, Some((Icon::ListMusic, "See the list")), palette) {
                self.act(Action::Open(Page::Missing));
            }
            let detail = "Any list of your files with a Path, File or Location column";
            if step(ui, None, "Fill the gaps from a CSV", detail, Some((Icon::Download, "Choose a CSV")), palette) {
                self.act(Action::FillFromCsv);
            }
            let detail = "Matches the music in it by its tags. Files stay where they are";
            if step(ui, None, "Fill the gaps from a folder", detail, Some((Icon::Folder, "Choose a folder")), palette) {
                self.act(Action::FillFromFolder);
            }
            let detail = "A spreadsheet with lengths, playlists and links to shops";
            if step(ui, None, "Buy what is missing", detail, Some((Icon::ShoppingCart, "Export CSV")), palette) {
                self.act(Action::Export(self.missing_rows.clone(), "Missing songs".into(), Format::Csv));
            }
        }
        if !self.wanted.skipped.is_empty() {
            let title = format!("{} taken off the list", widgets::count(self.wanted.skipped.len(), "song"));
            if step(ui, None, &title, "You said you do not need these", Some((Icon::History, "Put back")), palette) {
                self.act(Action::Unskip);
            }
        }
    }

    fn draw_offers(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Choose what to bring", palette);
        let chosen = self.harbour.offers.iter().filter(|offer| offer.on).count();
        let all = chosen == self.harbour.offers.len();
        let mut toggled = None;
        for (at, offer) in self.harbour.offers.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, offer.on, &offer.list.name));
            if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            }
            let y = rect.center().y;
            let mark = Rect::from_center_size(pos2(rect.left() + 22.0, y), vec2(20.0, 20.0));
            if offer.on {
                ui.painter().rect_filled(mark, 0.0, palette.accent);
                icons::paint(ui, Icon::Check, mark.center(), 12.0, palette.accent_text);
            } else {
                ui.painter().rect_stroke(mark, 0.0, Stroke::new(1.0, palette.muted), StrokeKind::Inside);
            }
            let color = if offer.on { palette.text } else { palette.muted };
            let wide = rect.width() > 520.0;
            let right = if wide { 250.0 } else { 90.0 };
            widgets::text(ui, pos2(rect.left() + 46.0, y), &offer.list.name, theme::medium(15.0), color, rect.width() - 46.0 - right);
            let songs = widgets::count(offer.list.total, "song");
            widgets::caption(ui, pos2(rect.right() - right + 10.0, y), &songs, palette.muted, 90.0);
            if wide && let Some(missing) = offer.missing {
                let (text, color) = match missing {
                    0 => ("All here".to_owned(), palette.accent),
                    n => (format!("{} of them here", widgets::number(offer.list.total - n)), palette.muted),
                };
                widgets::caption(ui, pos2(rect.right() - 140.0, y), &text, color, 136.0);
            }
            widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
            if response.clicked() {
                toggled = Some(at);
            }
        }
        if let Some(offer) = toggled.and_then(|at| self.harbour.offers.get_mut(at)) {
            offer.on = !offer.on;
        }
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            let label = format!("Import {}", widgets::count(chosen, "list"));
            if widgets::button(ui, Some(Icon::Download), &label, chosen > 0, palette).clicked() && chosen > 0 {
                self.act(Action::AcceptOffers);
            }
            if widgets::button(ui, None, if all { "Choose none" } else { "Choose all" }, false, palette).clicked() {
                for offer in &mut self.harbour.offers {
                    offer.on = !all;
                }
            }
            if widgets::button(ui, None, "Back", false, palette).clicked() {
                self.harbour.offers.clear();
            }
        });
        ui.add_space(14.0);
        ui.label(
            egui::RichText::new("Playlists you already have get their new songs. Nothing is removed, here or there.")
                .color(palette.muted),
        );
    }

    /// A small cart over the cover of a song that is not here.
    pub(super) fn paint_missing(&self, ui: &Ui, rect: Rect, covered: bool, palette: &Palette) {
        // Over a cover it is a veil. A placeholder is hidden whole.
        let veil = if covered { 0.72 } else { 1.0 };
        ui.painter().rect_filled(rect, 0.0, theme::alpha(palette.background, veil));
        ui.painter().rect_stroke(rect.shrink(4.0), 0.0, Stroke::new(1.0, palette.outline), StrokeKind::Inside);
        icons::paint(ui, Icon::ShoppingCart, rect.center(), if rect.width() > 60.0 { 36.0 } else { 18.0 }, palette.muted);
    }
}

/// A ruled line with an explanation and one thing to do. Returns whether
/// the button was clicked.
pub(super) fn step(ui: &mut Ui, number: Option<usize>, title: &str, detail: &str, button: Option<(Icon, &str)>, palette: &Palette) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
    let y = rect.center().y;
    let mut x = rect.left();
    if let Some(number) = number {
        widgets::text(ui, pos2(x + 4.0, y), &number.to_string(), theme::display(33.0), palette.accent, 30.0);
        x += 44.0;
    }
    let mut right = rect.right();
    let mut clicked = false;
    if let Some((icon, label)) = button {
        let place = rect.with_min_x((rect.right() - 230.0).max(rect.center().x));
        let builder = UiBuilder::new()
            .max_rect(place)
            .layout(egui::Layout::right_to_left(egui::Align::Center));
        let mut child = ui.new_child(builder);
        let response = widgets::button(&mut child, Some(icon), label, false, palette);
        right = response.rect.left() - 16.0;
        clicked = response.clicked();
    }
    widgets::text(ui, pos2(x, y - 11.0), title, theme::medium(15.0), palette.text, right - x);
    widgets::text(ui, pos2(x, y + 11.0), detail, theme::regular(13.0), palette.secondary, right - x);
    widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    clicked
}
