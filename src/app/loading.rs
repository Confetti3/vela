//! Reading a library and relating what is in it.

use super::*;

pub(super) fn files_of(library: &Library) -> Vec<usize> {
    let tracks = library.tracks.iter().enumerate();
    tracks.filter(|(_, track)| track.here()).map(|(index, _)| index).collect()
}

/// Whether playlists show a song: a file, or one YouTube stands in for.
pub(super) fn listed(track: &TrackRef, tube: bool) -> bool {
    track.kept_out.is_none() && (!track.missing() || tube || !track.video.is_empty())
}

/// Match the songs imports left missing against the library. Those that have
/// arrived since take their places; those with a file elsewhere follow as
/// tracks of their own, and the rest as tracks without a path. Returns names
/// for the arrived ones, and how many are new.
pub(super) fn settle(
    library: &mut Library,
    wanted: &Wanted,
    store: &mut PlaylistStore,
    settings: &mut Settings,
) -> (Vec<(String, usize)>, usize) {
    let matcher = Matcher::new(&library.tracks);
    let mut found = Vec::new();
    for song in &wanted.songs {
        match matcher.find(song) {
            Found::Owned(index) => found.push((song.key(), index)),
            _ => {
                let mut track = song.as_track();
                // A drive that is not plugged in leaves the song missing.
                if let Some(path) = wanted.found.get(&track.id).filter(|path| path.is_file()) {
                    track.path.clone_from(path);
                }
                library.tracks.push(track);
            }
        }
    }
    let names: HashMap<String, String> = found
        .iter()
        .map(|(key, index)| (key.clone(), library.tracks[*index].id.clone()))
        .collect();
    let arrived = take_places(&names, store, settings);
    (found, arrived)
}

/// Put files where the songs they are were kept, in playlists and likes.
/// Returns how many different songs that concerned.
pub(super) fn take_places(names: &HashMap<String, String>, store: &mut PlaylistStore, settings: &mut Settings) -> usize {
    let mut arrived = store.replace(names);
    let held: HashSet<String> = settings.favorites.iter().cloned().collect();
    settings.favorites.retain_mut(|id| {
        let Some(file) = names.get(id) else { return true };
        if let Some(at) = settings.liked_at.remove(id) {
            settings.liked_at.entry(file.clone()).or_insert(at);
        }
        arrived.insert(std::mem::replace(id, file.clone()));
        !held.contains(file)
    });
    arrived.len()
}

/// Learn which songs go together, from the files only: Drift should never
/// run into a song that is not there.
pub(super) fn relate(library: &Library, shelf: &Shelf, playlists: &[Playlist]) -> Affinity {
    let here = |track: &usize| library.tracks[*track].here();
    let artists: Vec<Vec<String>> = library
        .tracks
        .iter()
        .map(|track| match track.here() {
            false => Vec::new(),
            true => shelf::credited(&track.artists).map(normalize).collect(),
        })
        .collect();
    let albums: Vec<String> = (0..library.tracks.len())
        .map(|track| shelf.album_of[track].filter(|_| here(&track)))
        .map(|album| album.map_or_else(String::new, |album| shelf.albums[album].key.clone()))
        .collect();
    let lists: Vec<Vec<usize>> =
        playlists.iter().map(|p| p.tracks.iter().copied().filter(|track| here(track)).collect()).collect();
    Affinity::build(&artists, &albums, &lists)
}

pub(super) fn load_collection(root: &Path, unique_path: &Path, json_path: &Path) -> Result<Library> {
    // A library without an exported catalog goes by its folder names.
    let mut unique_tracks = match unique_path.is_file() {
        true => Catalog::unique_tracks(unique_path)?,
        false => Vec::new(),
    };
    let rich = json_path
        .is_file()
        .then(|| Catalog::from_json(json_path))
        .transpose()
        .unwrap_or_else(|error| {
            eprintln!("Vela: optional catalog enrichment skipped: {error:#}");
            None
        });
    if let Some(rich) = &rich {
        let album_ids: BTreeMap<&str, &str> = rich
            .playlists
            .iter()
            .flat_map(|playlist| &playlist.tracks)
            .filter(|track| !track.album_id.is_empty())
            .map(|track| (track.track_id.as_str(), track.album_id.as_str()))
            .collect();
        for track in &mut unique_tracks {
            if let Some(album_id) = album_ids.get(track.track_id.as_str()) {
                track.album_id = (*album_id).to_owned();
            }
        }
    }
    let mut library = Library::scan(root, None, Some(&unique_tracks))?;
    library.import_m3u8_directory(&root.join("_playlists"))?;
    if let Some(rich) = &rich {
        library.apply_dates(rich);
    }
    Ok(library)
}

impl VelaApp {
    pub(super) fn index_history(&mut self) {
        self.tally = crate::profile::Tally::of(&self.history.plays);
        self.last_opened.clear();
        self.plays.fill((0, 0));
        for play in &self.history.plays {
            if !play.context.is_empty() {
                self.last_opened.insert(play.context.clone(), play.at);
            }
            if let Some(track) = self.ids.get(&play.track) {
                let entry = &mut self.plays[*track];
                *entry = (entry.0 + 1, entry.1.max(play.at));
            }
        }
    }

    /// The export's Liked Songs become Vela's own likes, once, so there is a
    /// single list. Newest first in the export, oldest first here.
    pub(super) fn import_likes(&mut self) {
        if self.settings.likes_imported {
            return;
        }
        let Some(liked) = self
            .library
            .playlists
            .iter()
            .find(|playlist| playlist.name == "Liked Songs")
        else {
            return;
        };
        let existing = std::mem::take(&mut self.settings.favorites);
        for (track, at) in liked.tracks.iter().zip(&liked.added).rev() {
            let id = self.library.tracks[*track].id.clone();
            if !existing.contains(&id) {
                if let Some(at) = at {
                    self.settings.liked_at.insert(id.clone(), *at);
                }
                self.settings.favorites.push(id);
            }
        }
        self.settings.favorites.extend(existing);
        self.settings.likes_imported = true;
        if !self.store.hidden.iter().any(|name| name == "Liked Songs") {
            self.store.hidden.push("Liked Songs".into());
            self.save_store();
            self.refresh_playlists();
        }
        self.persist();
    }

    pub(super) fn index_likes(&mut self) {
        self.liked_rows = self
            .settings
            .favorites
            .iter()
            .rev()
            .filter_map(|id| self.ids.get(id).copied())
            .filter(|track| self.playable(*track))
            .collect();
        self.liked = self.liked_rows.iter().copied().collect();
        self.index_missing();
        self.sidebar.dirty = true;
        self.list.rows_key = 0;
    }

    /// Rebuild what is derived from the library, after songs were added at
    /// its end. Track numbers in use stay valid.
    pub(super) fn reindex(&mut self) {
        self.files = files_of(&self.library);
        self.shelf = Shelf::new(&self.library);
        self.search_index = SearchIndex::new(&self.library);
        self.refresh_playlists();
        self.affinity = relate(&self.library, &self.shelf, &self.playlists);
        self.sky = Sky::new(&self.shelf, &self.playlists);
        self.plays.resize(self.library.tracks.len(), (0, 0));
        self.index_history();
        self.index_likes();
        self.set_query(self.query.clone());
        self.home = home::HomeData::build(self);
    }

    pub(super) fn refresh_playlists(&mut self) {
        let tube = self.wanted.tube || self.settings.through == Through::YouTube;
        self.playlists = shelf::playlists(&self.library, &self.store, &self.ids, &|track| listed(track, tube));
        self.index_missing();
        self.sidebar.dirty = true;
        self.list.rows_key = 0;
    }

    pub(super) fn update_durations(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(receiver) = self.durations.take() else {
            return;
        };
        loop {
            match receiver.try_recv() {
                Ok((index, Ok(seconds))) if seconds > 0 => {
                    self.library.tracks[index].duration_seconds = seconds;
                    self.list.rows_key = 0;
                }
                Ok((index, Err(error))) => {
                    self.leave_out(index, &error);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => {
                    self.durations = Some(receiver);
                    break;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
    }
}
