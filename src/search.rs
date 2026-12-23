//! Precomputed, accent-insensitive search and deterministic library sorting.
//!
//! The index is built once when the app starts. A keystroke then only scans
//! compact normalized strings; it never reads audio or catalog files again.

use crate::catalog::normalize;
use crate::index::Library;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Artist,
    Album,
    Title,
    Duration,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Title => "Title",
            Self::Duration => "Duration",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Artist => Self::Album,
            Self::Album => Self::Title,
            Self::Title => Self::Duration,
            Self::Duration => Self::Artist,
        }
    }
}

#[derive(Debug, Clone)]
struct SearchEntry {
    track_index: usize,
    normalized_title: String,
    normalized_artists: String,
    normalized_album: String,
    normalized_all: String,
    duration_seconds: u64,
}

/// A read-only index over an already scanned library.
#[derive(Debug, Clone)]
pub struct SearchIndex {
    entries: Vec<SearchEntry>,
}

impl SearchIndex {
    pub fn new(library: &Library) -> Self {
        let entries = library
            .tracks
            .iter()
            .enumerate()
            .map(|(track_index, track)| {
                let normalized_title = normalize(&track.title);
                let normalized_artists = normalize(&track.artists);
                let normalized_album = normalize(&track.album);
                let normalized_all = format!(
                    "{} {} {}",
                    normalized_title, normalized_artists, normalized_album
                );
                SearchEntry {
                    track_index,
                    normalized_title,
                    normalized_artists,
                    normalized_album,
                    normalized_all,
                    duration_seconds: track.duration_seconds,
                }
            })
            .collect();
        Self { entries }
    }

    pub(crate) fn update_duration(&mut self, index: usize, seconds: u64) {
        self.entries[index].duration_seconds = seconds;
    }

    /// Find tracks containing every whitespace-separated query term. Exact
    /// title matches rank first, followed by title prefixes and other fields.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let query = normalize(query);
        let terms = query.split_whitespace().collect::<Vec<_>>();
        if terms.is_empty() {
            return Vec::new();
        }
        let query = terms.join(" ");
        let mut matches = self
            .entries
            .iter()
            .filter(|entry| terms.iter().all(|term| entry.normalized_all.contains(term)))
            .map(|entry| (search_score(entry, &query), entry))
            .collect::<Vec<_>>();
        matches.sort_by(|(score_a, a), (score_b, b)| {
            score_a
                .cmp(score_b)
                .then_with(|| a.normalized_artists.cmp(&b.normalized_artists))
                .then_with(|| a.normalized_title.cmp(&b.normalized_title))
                .then_with(|| a.track_index.cmp(&b.track_index))
        });
        matches
            .into_iter()
            .map(|(_, entry)| entry.track_index)
            .collect()
    }

    /// Sort track indices using the same normalized keys as search. The input
    /// is never mutated, which makes playlist ordering easy to preserve.
    pub fn sort(&self, indices: &[usize], mode: SortMode) -> Vec<usize> {
        let mut keyed = indices
            .iter()
            .filter_map(|index| self.entries.get(*index).map(|entry| (entry, *index)))
            .collect::<Vec<_>>();
        keyed.sort_by(|(a, index_a), (b, index_b)| {
            let ordering = match mode {
                SortMode::Artist => a
                    .normalized_artists
                    .cmp(&b.normalized_artists)
                    .then_with(|| a.normalized_album.cmp(&b.normalized_album))
                    .then_with(|| a.normalized_title.cmp(&b.normalized_title)),
                SortMode::Album => a
                    .normalized_album
                    .cmp(&b.normalized_album)
                    .then_with(|| a.normalized_artists.cmp(&b.normalized_artists))
                    .then_with(|| a.normalized_title.cmp(&b.normalized_title)),
                SortMode::Title => a
                    .normalized_title
                    .cmp(&b.normalized_title)
                    .then_with(|| a.normalized_artists.cmp(&b.normalized_artists)),
                SortMode::Duration => a
                    .duration_seconds
                    .cmp(&b.duration_seconds)
                    .then_with(|| a.normalized_title.cmp(&b.normalized_title)),
            };
            ordering.then_with(|| index_a.cmp(index_b))
        });
        keyed.into_iter().map(|(_, index)| index).collect()
    }
}

fn search_score(entry: &SearchEntry, query: &str) -> u8 {
    if entry.normalized_title.trim() == query {
        0
    } else if entry.normalized_title.trim_start().starts_with(query) {
        1
    } else if entry.normalized_title.contains(query) {
        2
    } else if entry.normalized_artists.contains(query) {
        3
    } else if entry.normalized_album.contains(query) {
        4
    } else {
        5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::TrackRef;
    use std::path::PathBuf;

    fn library() -> Library {
        let tracks = vec![
            TrackRef {
                id: "0".into(),
                title: "Björk Song".into(),
                artists: "Björk".into(),
                album: "Album".into(),
                album_id: String::new(),
                duration_seconds: 200,
                path: PathBuf::from("a.mp3"),
                relative_path: PathBuf::from("a.mp3"),
                ..TrackRef::default()
            },
            TrackRef {
                id: "1".into(),
                title: "Another Song".into(),
                artists: "Artist".into(),
                album: "Second Album".into(),
                album_id: String::new(),
                duration_seconds: 100,
                path: PathBuf::from("b.mp3"),
                relative_path: PathBuf::from("b.mp3"),
                ..TrackRef::default()
            },
        ];
        Library {
            tracks,
            ..Library::default()
        }
    }

    #[test]
    fn search_is_accent_insensitive_and_multi_term() {
        let index = SearchIndex::new(&library());
        assert_eq!(index.search("bjork song"), vec![0]);
        assert_eq!(index.search("artist second"), vec![1]);
        assert!(index.search("   ").is_empty());
    }

    #[test]
    fn sorting_does_not_mutate_the_source_list() {
        let index = SearchIndex::new(&library());
        let source = vec![0, 1];
        let sorted = index.sort(&source, SortMode::Duration);
        assert_eq!(sorted, vec![1, 0]);
        assert_eq!(source, vec![0, 1]);
    }
}
