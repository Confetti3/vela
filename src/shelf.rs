//! The library grouped the way people browse it: individual artists rather
//! than credit strings, whole albums, and one list of playlists.

use crate::catalog::normalize;
use crate::folders::Folders;
use crate::index::{Library, TrackRef};
use crate::store::{Entry, PlaylistStore};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct Artist {
    pub name: String,
    pub tracks: Vec<usize>,
    pub albums: Vec<usize>,
    /// Album whose cover represents the artist.
    pub cover: String,
}

#[derive(Debug, Clone, Default)]
pub struct Album {
    pub key: String,
    pub name: String,
    pub artist: String,
    pub cover: String,
    pub tracks: Vec<usize>,
    /// Songs of it that are known from an import, but are not here.
    pub rest: Vec<usize>,
    pub added: i64,
}

#[derive(Default)]
pub struct Shelf {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    /// Albums with no song here, only known from an import.
    pub far: Vec<Album>,
    pub folders: Folders,
    far_keys: HashMap<String, usize>,
    pub artists_of: Vec<Vec<usize>>,
    /// Empty for a missing song whose album is not here either.
    pub album_of: Vec<Option<usize>>,
    artist_names: HashMap<String, usize>,
    album_keys: HashMap<String, usize>,
    /// Albums by lead artist and title.
    titles: HashMap<String, usize>,
}

/// Names in a credit such as `$NOT; Maggie Lindemann`.
pub fn credited(credit: &str) -> impl Iterator<Item = &str> {
    credit.split(';').map(str::trim).filter(|s| !s.is_empty())
}

impl Shelf {
    fn places(&self, track: &TrackRef) -> (Option<usize>, Vec<usize>) {
        let lead = credited(&track.artists).next().unwrap_or_default();
        let title = format!("{}\u{1f}{}", normalize(lead), normalize(&track.album));
        let album = self.album_keys.get(&track.album_id).or_else(|| self.titles.get(&title));
        (album.copied(), credited(&track.artists).filter_map(|name| self.artist(name)).collect())
    }

    /// Take in one more song that is not a file, at the end.
    pub fn adopt(&mut self, track: &TrackRef) {
        let (album, artists) = self.places(track);
        self.album_of.push(album);
        self.artists_of.push(artists);
    }

    pub fn new(library: &Library) -> Self {
        let mut shelf = Self { folders: Folders::new(library), ..Self::default() };
        let mut titles: HashMap<String, usize> = HashMap::new();
        for (index, track) in library.tracks.iter().enumerate() {
            if !track.here() {
                shelf.album_of.push(None);
                shelf.artists_of.push(Vec::new());
                continue;
            }
            // The album ID groups compilations whose tracks have different
            // credits; without one, artist and title have to do.
            let key = if track.album_id.is_empty() {
                format!("{}\u{1f}{}", track.artists, track.album)
            } else {
                track.album_id.clone()
            };
            let album = *shelf.album_keys.entry(key.clone()).or_insert_with(|| {
                // Spotify lists reissues of one album under several IDs.
                let lead = credited(&track.artists).next().unwrap_or_default();
                let title = format!("{}\u{1f}{}", normalize(lead), normalize(&track.album));
                *titles.entry(title).or_insert_with(|| {
                    shelf.albums.push(Album {
                        key,
                        name: track.album.clone(),
                        artist: track.artists.clone(),
                        cover: track.album_id.clone(),
                        ..Album::default()
                    });
                    shelf.albums.len() - 1
                })
            });
            let entry = &mut shelf.albums[album];
            entry.tracks.push(index);
            entry.added = entry.added.max(track.added.unwrap_or(0));
            shelf.album_of.push(Some(album));

            let mut credits = Vec::new();
            for name in credited(&track.artists) {
                let artist = *shelf
                    .artist_names
                    .entry(normalize(name))
                    .or_insert_with(|| {
                        shelf.artists.push(Artist {
                            name: name.to_owned(),
                            cover: track.album_id.clone(),
                            ..Artist::default()
                        });
                        shelf.artists.len() - 1
                    });
                if credits.contains(&artist) {
                    continue;
                }
                credits.push(artist);
                let entry = &mut shelf.artists[artist];
                entry.tracks.push(index);
                if !entry.albums.contains(&album) {
                    entry.albums.push(album);
                }
            }
            shelf.artists_of.push(credits);
        }
        shelf.titles = titles;
        // Missing songs point at artists and albums that are here, without
        // making new ones or counting as their songs.
        let away = |track: &TrackRef| track.missing() && track.kept_out.is_none();
        for (index, track) in library.tracks.iter().enumerate().filter(|(_, track)| away(track)) {
            (shelf.album_of[index], shelf.artists_of[index]) = shelf.places(track);
            if let Some(album) = shelf.album_of[index] {
                shelf.albums[album].rest.push(index);
            } else if !track.album.is_empty() {
                let lead = credited(&track.artists).next().unwrap_or_default();
                let key = format!("far:{}\u{1f}{}", normalize(lead), normalize(&track.album));
                let far = *shelf.far_keys.entry(key.clone()).or_insert_with(|| {
                    shelf.far.push(Album {
                        key,
                        name: track.album.clone(),
                        artist: lead.to_owned(),
                        cover: track.album_id.clone(),
                        ..Album::default()
                    });
                    shelf.far.len() - 1
                });
                shelf.far[far].rest.push(index);
            }
        }
        for album in &mut shelf.albums {
            // Name a compilation after whoever is on every track.
            let mut shared: Vec<&str> = credited(&album.artist).collect();
            for track in &album.tracks {
                let names: Vec<&str> = credited(&library.tracks[*track].artists).collect();
                shared.retain(|name| names.contains(name));
            }
            album.artist = if shared.is_empty() {
                "Various artists".into()
            } else {
                shared.join(", ")
            };
            // The export's numeric prefix is not an album order, so its songs
            // have no number and stay in library order, which is alphabetical.
            album.tracks.sort_by_key(|track| library.tracks[*track].number);
        }
        shelf
    }

    pub fn artist(&self, name: &str) -> Option<usize> {
        self.artist_names.get(&normalize(name)).copied()
    }

    /// An album by its key, here or not.
    pub fn find(&self, key: &str) -> Option<&Album> {
        let far = || self.far_keys.get(key).map(|index| &self.far[*index]);
        self.album(key).map(|index| &self.albums[index]).or_else(far)
    }

    pub fn album(&self, key: &str) -> Option<usize> {
        self.album_keys.get(key).copied()
    }
}

/// A playlist as shown: imported, or stored by Vela.
#[derive(Debug, Clone, Default)]
pub struct Playlist {
    /// Stable identity used by pages, pins and history.
    pub key: String,
    pub name: String,
    pub stored: Option<u64>,
    pub source: Option<String>,
    /// It came from the listener's YouTube account.
    pub youtube: bool,
    pub tracks: Vec<usize>,
    pub added: Vec<Option<i64>>,
    /// Row to entry in the stored playlist, which can also hold tracks that
    /// are missing from the library right now.
    pub entries: Vec<usize>,
    /// Songs in it that are not shown: hidden, or nothing to play.
    pub absent: Vec<usize>,
}

impl Playlist {
    /// Take in one row, in view or not.
    fn push(&mut self, row: usize, track: usize, added: Option<i64>, shown: bool) {
        if shown {
            self.tracks.push(track);
            self.added.push(added);
            self.entries.push(row);
        } else {
            self.absent.push(track);
        }
    }
}

/// Imported playlists, with edited copies standing in for their originals.
pub fn playlists(
    library: &Library,
    store: &PlaylistStore,
    ids: &HashMap<String, usize>,
    shown: &dyn Fn(&TrackRef) -> bool,
) -> Vec<Playlist> {
    let mut out: Vec<Playlist> = library
        .playlists
        .iter()
        .filter(|imported| {
            !store.hidden.contains(&imported.name)
                && !store
                    .playlists
                    .iter()
                    .any(|stored| stored.source.as_ref() == Some(&imported.name))
        })
        .map(|imported| {
            let mut playlist = Playlist {
                key: format!("playlist:{}", imported.name),
                name: imported.name.clone(),
                ..Playlist::default()
            };
            for (row, (track, added)) in imported.tracks.iter().zip(&imported.added).enumerate() {
                playlist.push(row, *track, *added, shown(&library.tracks[*track]));
            }
            playlist
        })
        .collect();
    for stored in &store.playlists {
        let mut playlist = Playlist {
            // An edited import keeps its identity, so pins still work.
            key: stored.source.as_ref().map_or_else(
                || format!("own:{}", stored.id),
                |source| format!("playlist:{source}"),
            ),
            name: stored.name.clone(),
            stored: Some(stored.id),
            source: stored.source.clone(),
            youtube: stored.spotify.as_ref().is_some_and(|id| id.starts_with("youtube:")),
            ..Playlist::default()
        };
        for (row, entry) in stored.entries.iter().enumerate() {
            if let Some(track) = ids.get(&entry.track) {
                playlist.push(row, *track, entry.at, shown(&library.tracks[*track]));
            }
        }
        out.push(playlist);
    }
    out.sort_by_cached_key(|playlist| normalize(&playlist.name));
    out
}

/// Entries for storing an imported playlist when it is first edited, with the
/// songs that are not shown right now.
pub fn entries(library: &Library, name: &str) -> Vec<Entry> {
    let imported = library.playlists.iter().find(|playlist| playlist.name == name);
    imported
        .into_iter()
        .flat_map(|playlist| playlist.tracks.iter().zip(&playlist.added))
        .map(|(track, at)| Entry {
            track: library.tracks[*track].id.clone(),
            at: *at,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::PlaylistRef;

    fn track(title: &str, artists: &str, album_id: &str) -> TrackRef {
        TrackRef {
            id: title.into(),
            path: title.into(),
            title: title.into(),
            artists: artists.into(),
            album: "Album".into(),
            album_id: album_id.into(),
            ..TrackRef::default()
        }
    }

    fn library() -> Library {
        Library {
            tracks: vec![
                track("a", "Björk; Arca", "x"),
                track("b", "Arca", "x"),
                track("c", "bjork", ""),
            ],
            playlists: vec![PlaylistRef {
                name: "P".into(),
                tracks: vec![0, 1, 0],
                added: vec![Some(5), None, None],
            }],
            ..Library::default()
        }
    }

    #[test]
    fn collaborations_count_for_every_artist_and_albums_stay_whole() {
        let mut library = library();
        library.tracks[2].album = "Other".into();
        let shelf = Shelf::new(&library);
        assert_eq!(shelf.artists.len(), 2);
        assert_eq!(shelf.artists[shelf.artist("BJÖRK").unwrap()].tracks, [0, 2]);
        assert_eq!(shelf.artists[shelf.artist("Arca").unwrap()].tracks, [0, 1]);
        let album = &shelf.albums[shelf.album("x").unwrap()];
        assert_eq!((album.tracks.as_slice(), album.artist.as_str()), (&[0, 1][..], "Arca"));
        assert_eq!(shelf.albums.len(), 2);
    }

    #[test]
    fn a_reissue_with_its_own_id_joins_the_same_album() {
        let mut library = library();
        library.tracks = vec![track("a", "Arca; Björk", "x"), track("b", "Arca", "y"), track("c", "Björk", "z")];
        let shelf = Shelf::new(&library);
        assert_eq!(shelf.album("x"), shelf.album("y"));
        assert_ne!(shelf.album("x"), shelf.album("z"), "same title, other artist");
        assert_eq!(shelf.albums[0].tracks, [0, 1]);
    }

    #[test]
    fn an_edited_import_replaces_the_original_and_missing_tracks_keep_their_place() {
        let library = library();
        let ids: HashMap<_, _> = [("a", 0), ("b", 1), ("c", 2)].map(|(k, v)| (k.into(), v)).into();
        let mut store = PlaylistStore::default();
        let before = playlists(&library, &store, &ids, &|_| true);
        assert_eq!((before.len(), before[0].stored), (1, None));
        let mut copied = entries(&library, &before[0].name);
        copied.insert(1, Entry { track: "gone".into(), at: None });
        let id = store.create("P", Some("P".into()), copied);
        let after = playlists(&library, &store, &ids, &|_| true);
        assert_eq!((after.len(), after[0].stored), (1, Some(id)));
        assert_eq!(after[0].key, before[0].key);
        assert_eq!(after[0].tracks, [0, 1, 0]);
        assert_eq!(after[0].entries, [0, 2, 3]);
        assert_eq!(after[0].added[0], Some(5));
    }
}
