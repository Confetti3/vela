//! Local library discovery and conservative Spotify cross-referencing.

use crate::catalog::{Catalog, Track};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "wav", "m4a", "aac", "opus"];

/// Why a song stays out of the lists and the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptOut {
    /// The listener does not want to hear it.
    Hidden,
    /// Its file holds no music Vela can read. Found out anew at each start.
    Unreadable,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackRef {
    pub id: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub album_id: String,
    /// Spotify track ID from the export, empty for other files.
    pub track_id: String,
    /// YouTube video ID, for songs that are heard from there.
    pub video: String,
    pub duration_seconds: u64,
    /// Place on its album, discs included, or 0 where nothing says so.
    pub number: u32,
    /// Earliest known date the track joined the collection, in Unix seconds.
    pub added: Option<i64>,
    pub path: PathBuf,
    pub relative_path: PathBuf,
    pub kept_out: Option<KeptOut>,
}

impl TrackRef {
    /// Known from an import, but not a file in the library.
    pub fn missing(&self) -> bool {
        self.path.as_os_str().is_empty()
    }

    /// A file that belongs in the library's lists.
    pub fn here(&self) -> bool {
        !self.missing() && self.kept_out.is_none()
    }

    pub fn search_text(&self) -> String {
        format!("{} {} {}", self.title, self.artists, self.album)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Library {
    pub root: PathBuf,
    pub tracks: Vec<TrackRef>,
    pub artists: BTreeMap<String, Vec<usize>>,
    pub albums: BTreeMap<String, Vec<usize>>,
    pub playlists: Vec<PlaylistRef>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PlaylistRef {
    pub name: String,
    pub tracks: Vec<usize>,
    /// When each row was added, where the export knows it.
    pub added: Vec<Option<i64>>,
}

impl Library {
    /// Scan a library without modifying it. The optional catalog is used only
    /// when the existing numeric filename convention identifies a track.
    pub fn scan(
        root: &Path,
        catalog: Option<&Catalog>,
        unique_tracks: Option<&[Track]>,
    ) -> Result<Self> {
        let root = root
            .canonicalize()
            .with_context(|| format!("music library does not exist: {}", root.display()))?;
        let mut library = Self {
            root: root.clone(),
            ..Self::default()
        };
        let mut seen = BTreeSet::new();
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                // Dot-prefixed album names are valid music folders. Only the
                // two known cache directories are excluded from the scan.
                entry.depth() == 0
                    || !matches!(
                        entry.file_name().to_string_lossy().as_ref(),
                        "_playlists" | "_covers" | "$RECYCLE.BIN" | "System Volume Information"
                    )
            })
        {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) if error.depth() == 0 => return Err(error.into()),
                // One closed folder should not hide all the others.
                Err(error) => {
                    library.warnings.push(error.to_string());
                    continue;
                }
            };
            if !entry.file_type().is_file() || !is_audio(entry.path()) {
                continue;
            }
            let relative = entry.path().strip_prefix(&root)?.to_path_buf();
            if !is_safe_relative(&relative) || !seen.insert(relative.clone()) {
                continue;
            }
            let (title, artists, album) = metadata_from_path(&relative);
            let mut track = TrackRef {
                id: relative.to_string_lossy().into_owned(),
                title,
                artists,
                album,
                album_id: String::new(),
                track_id: String::new(),
                video: String::new(),
                duration_seconds: 0,
                number: 0,
                added: None,
                path: entry.path().to_path_buf(),
                relative_path: relative,
                kept_out: None,
            };
            if let Some(tracks) = unique_tracks
                && let Some(index) = filename_index(&track.relative_path)
                && let Some(metadata) = tracks.get(index)
            {
                track.title = metadata.title.clone();
                track.artists = metadata.artists.clone();
                track.album = metadata.album.clone();
                track.album_id = metadata.album_id.clone();
                track.track_id = metadata.track_id.clone();
                track.added = metadata.added;
                track.duration_seconds = metadata.duration_seconds;
            }
            library.tracks.push(track);
        }
        library.arrange();
        if let Some(catalog) = catalog {
            library.import_playlists(catalog)?;
        }
        Ok(library)
    }

    /// Put the songs in order and note where each artist and album is.
    pub(crate) fn arrange(&mut self) {
        self.tracks.sort_by(|a, b| {
            a.artists
                .to_lowercase()
                .cmp(&b.artists.to_lowercase())
                .then(a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                .then(a.number.cmp(&b.number))
                .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        self.rebuild_indices();
    }

    /// Some export rows contain a date instead of a duration, and a file that
    /// is no music has none. Read those files in the background so a cold
    /// drive cannot stall the UI.
    pub fn probe_missing_durations(&self) -> std::sync::mpsc::Receiver<(usize, Result<u64>)> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let pending: Vec<_> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.duration_seconds == 0 && !track.missing())
            .map(|(index, track)| (index, track.path.clone()))
            .collect();
        if !pending.is_empty() {
            std::thread::spawn(move || {
                for (index, path) in pending {
                    if sender.send((index, crate::player::length(&path))).is_err() {
                        break;
                    }
                }
            });
        }
        receiver
    }

    fn rebuild_indices(&mut self) {
        self.artists.clear();
        self.albums.clear();
        for (index, track) in self.tracks.iter().enumerate() {
            self.artists
                .entry(track.artists.clone())
                .or_default()
                .push(index);
            self.albums
                .entry(format!("{}\u{1f}{}", track.artists, track.album))
                .or_default()
                .push(index);
        }
    }

    /// Import the already-generated M3U8 files. Paths are resolved relative to
    /// the playlist directory and must remain inside the library root.
    pub fn import_m3u8_directory(&mut self, directory: &Path) -> Result<usize> {
        if !directory.is_dir() {
            return Ok(0);
        }
        // Resolve each indexed track once. This also makes playlist lookup
        // work with the `../` paths used by the existing M3U8 files.
        let mut track_paths = BTreeMap::<PathBuf, usize>::new();
        for (index, track) in self.tracks.iter().enumerate() {
            if let Ok(path) = track.path.canonicalize() {
                track_paths.insert(path, index);
            }
        }
        let mut imported = 0;
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("m3u8"))
                != Some(true)
            {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
                .to_string();
            let contents = std::fs::read_to_string(&path)
                .with_context(|| format!("could not read playlist {}", path.display()))?;
            let mut tracks = Vec::new();
            for line in contents.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let candidate = path.parent().unwrap_or(directory).join(line);
                let Ok(canonical) = candidate.canonicalize() else {
                    self.warnings
                        .push(format!("Ignored missing playlist path: {line}"));
                    continue;
                };
                if !canonical.starts_with(&self.root) {
                    self.warnings
                        .push(format!("Ignored playlist path outside library: {line}"));
                    continue;
                }
                // M3U8 playlists may intentionally contain the same song more
                // than once. Preserve both order and duplicates.
                if let Some(index) = track_paths.get(&canonical) {
                    tracks.push(*index);
                }
            }
            let added = vec![None; tracks.len()];
            self.playlists.push(PlaylistRef {
                name,
                tracks,
                added,
            });
            imported += 1;
        }
        self.playlists
            .sort_by_key(|playlist| playlist.name.to_lowercase());
        Ok(imported)
    }

    /// Fill in when tracks were added, from the richer export.
    pub fn apply_dates(&mut self, catalog: &Catalog) {
        let mut earliest = BTreeMap::<&str, i64>::new();
        let mut rows = BTreeMap::<(&str, &str), i64>::new();
        for playlist in &catalog.playlists {
            for track in &playlist.tracks {
                let Some(added) = track.added else { continue };
                rows.insert((&playlist.name, &track.track_id), added);
                earliest
                    .entry(&track.track_id)
                    .and_modify(|at| *at = added.min(*at))
                    .or_insert(added);
            }
        }
        for track in &mut self.tracks {
            track.added = earliest.get(track.track_id.as_str()).copied();
        }
        for playlist in &mut self.playlists {
            for (index, added) in playlist.tracks.iter().zip(&mut playlist.added) {
                let id = self.tracks[*index].track_id.as_str();
                *added = rows.get(&(playlist.name.as_str(), id)).copied();
            }
        }
    }

    fn import_playlists(&mut self, catalog: &Catalog) -> Result<()> {
        // The CSV catalog is useful for metadata, but M3U8 files are the local
        // playlist source of truth. This method intentionally does not create
        // playlists with unavailable tracks.
        let _ = catalog;
        Ok(())
    }

    pub fn track(&self, index: usize) -> Option<&TrackRef> {
        self.tracks.get(index)
    }

    pub fn album_tracks(&self, key: &str) -> Vec<usize> {
        self.albums.get(key).cloned().unwrap_or_default()
    }

    pub fn artist_tracks(&self, artist: &str) -> Vec<usize> {
        self.artists.get(artist).cloned().unwrap_or_default()
    }
}

/// Judged by the name. A Mac leaves a `._Song.mp3` beside each song it copies
/// to another system's drive, which holds notes about the file and no sound.
pub(crate) fn is_audio(path: &Path) -> bool {
    if path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(b"._")) {
        return false;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
        .unwrap_or(false)
}

fn is_safe_relative(path: &Path) -> bool {
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn filename_index(path: &Path) -> Option<usize> {
    let stem = path.file_stem()?.to_string_lossy();
    let prefix = stem.split('.').next()?;
    prefix.trim().parse::<usize>().ok()
}

pub(crate) fn metadata_from_path(path: &Path) -> (String, String, String) {
    let parts = path.components().collect::<Vec<_>>();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown track");
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    let title = stem
        .split_once(". ")
        .map(|(_, title)| title)
        .unwrap_or(stem)
        .to_string();
    let artist = if parts.len() >= 3 {
        parts[parts.len() - 3]
            .as_os_str()
            .to_string_lossy()
            .into_owned()
    } else {
        "Unknown artist".to_string()
    };
    let album = if parts.len() >= 2 {
        parts[parts.len() - 2]
            .as_os_str()
            .to_string_lossy()
            .into_owned()
    } else {
        "Unknown album".to_string()
    };
    (title, artist, album)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_catalog_times_use_audio_headers_without_overriding_valid_times() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("tracks.csv");
        std::fs::write(
            &csv,
            concat!(
                "track,artists,album,duration,track_id\n",
                "A,Artist,Album,Jul 2024,id1\n",
                "B,Artist,Album,4:15,id2\n",
                "C,Artist,Album,,id3\n"
            ),
        )
        .unwrap();
        let tracks = Catalog::unique_tracks(&csv).unwrap();
        // One second of mono 8 kHz unsigned PCM.
        let mut wav = b"RIFF\x64\x1f\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x40\x1f\0\0".to_vec();
        wav.resize(8044, 128);
        std::fs::write(temp.path().join("0. A.wav"), &wav).unwrap();
        std::fs::write(temp.path().join("1. B.wav"), &wav).unwrap();
        std::fs::write(temp.path().join("2. C.wav"), []).unwrap();
        let mut library = Library::scan(temp.path(), None, Some(&tracks)).unwrap();
        assert_eq!(library.tracks[0].duration_seconds, 0);
        for (index, seconds) in library.probe_missing_durations() {
            library.tracks[index].duration_seconds = seconds.unwrap_or(0);
        }
        let times: Vec<_> = library.tracks.iter().map(|t| t.duration_seconds).collect();
        assert_eq!(times, [1, 255, 0]);
    }

    #[test]
    fn filename_index_uses_existing_convention() {
        assert_eq!(
            filename_index(Path::new("Artist/Album/12. Song.mp3")),
            Some(12)
        );
        assert_eq!(filename_index(Path::new("Artist/Album/Song.mp3")), None);
    }

    #[test]
    fn relative_paths_cannot_escape_library() {
        assert!(!is_safe_relative(Path::new("../outside.mp3")));
        assert!(is_safe_relative(Path::new("Artist/Album/Song.mp3")));
    }

    #[test]
    fn folder_metadata_has_fallbacks() {
        let (title, artist, album) = metadata_from_path(Path::new("Artist/Album/1. Song.mp3"));
        assert_eq!(title, "Song");
        assert_eq!(artist, "Artist");
        assert_eq!(album, "Album");
    }

    #[test]
    fn dot_album_folders_are_indexed_but_cache_folders_are_not() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let album = root.join("...Album");
        std::fs::create_dir_all(&album).unwrap();
        std::fs::write(album.join("1. Song.mp3"), b"not decoded during scanning").unwrap();
        std::fs::create_dir_all(root.join("_covers")).unwrap();
        std::fs::write(root.join("_covers/cover.mp3"), b"cache").unwrap();
        std::fs::create_dir_all(root.join("_playlists")).unwrap();
        std::fs::write(root.join("_playlists/list.mp3"), b"cache").unwrap();

        let library = Library::scan(root, None, None).unwrap();
        assert_eq!(library.tracks.len(), 1);
        assert!(library.tracks[0].relative_path.starts_with("...Album"));
    }

    #[test]
    fn playlist_import_preserves_duplicates_and_rejects_escape_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("library");
        let album = root.join("Artist/Album");
        std::fs::create_dir_all(&album).unwrap();
        std::fs::create_dir_all(root.join("_playlists")).unwrap();
        let song = album.join("1. Song.mp3");
        std::fs::write(&song, b"not decoded during scanning").unwrap();
        std::fs::write(temp.path().join("outside.mp3"), b"outside").unwrap();
        std::fs::write(
            root.join("_playlists/test.m3u8"),
            "#EXTM3U\n../Artist/Album/1. Song.mp3\n../Artist/Album/1. Song.mp3\n../../outside.mp3\n",
        )
        .unwrap();

        let mut library = Library::scan(&root, None, None).unwrap();
        library
            .import_m3u8_directory(&root.join("_playlists"))
            .unwrap();
        assert_eq!(library.playlists.len(), 1);
        assert_eq!(library.playlists[0].tracks.len(), 2);
        assert_eq!(
            library.playlists[0].tracks[0],
            library.playlists[0].tracks[1]
        );
        assert!(
            library
                .warnings
                .iter()
                .any(|warning| warning.contains("outside library"))
        );
    }
}
