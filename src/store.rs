//! Vela's own files: editable playlists and the play history. They live next
//! to the settings; the music library is never written to.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Write through a temporary file, so a crash cannot leave half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)
        .and_then(|()| std::fs::rename(&temporary, path))
        .with_context(|| format!("could not write {}", path.display()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// `TrackRef::id`: the path inside the library.
    pub track: String,
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPlaylist {
    pub id: u64,
    pub name: String,
    /// Name of the imported playlist this one replaced when it was edited.
    #[serde(default)]
    pub source: Option<String>,
    pub entries: Vec<Entry>,
    /// Identity on Spotify, for playlists imported from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify: Option<String>,
    /// Songs already taken over, so one removed here is not added again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synced: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistStore {
    #[serde(default)]
    pub playlists: Vec<StoredPlaylist>,
    /// Imported playlists removed from the sidebar.
    #[serde(default)]
    pub hidden: Vec<String>,
}

impl PlaylistStore {
    /// A missing file is an empty store. A damaged one is set aside rather
    /// than overwritten by the next save.
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            eprintln!("Vela playlists: {error}; keeping the old file as .damaged");
            let _ = std::fs::rename(path, path.with_extension("damaged"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut StoredPlaylist> {
        self.playlists.iter_mut().find(|playlist| playlist.id == id)
    }

    pub fn create(&mut self, name: &str, source: Option<String>, entries: Vec<Entry>) -> u64 {
        let id = self.playlists.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        self.playlists.push(StoredPlaylist {
            id,
            name: name.trim().to_owned(),
            source,
            entries,
            spotify: None,
            synced: Vec::new(),
        });
        id
    }

    /// Bring in a playlist from Spotify. The first time it is copied whole;
    /// after that only songs that are new there are added, and nothing is
    /// removed. `original` is an exported playlist of the same name, which
    /// this one continues. Each song comes with its key on Spotify.
    pub fn merge(
        &mut self,
        name: &str,
        spotify: &str,
        original: Option<(String, Vec<Entry>)>,
        songs: Vec<(String, Entry)>,
    ) -> usize {
        let plain = crate::catalog::normalize(name);
        let known = self
            .playlists
            .iter()
            .position(|p| p.spotify.as_deref() == Some(spotify))
            // By name only where an identity is not known on both sides: two
            // playlists on Spotify may share one.
            .or_else(|| {
                let loose = |id: Option<&str>| id.is_none_or(|id| id.starts_with("name:"));
                self.playlists.iter().position(|p| {
                    (loose(Some(spotify)) || loose(p.spotify.as_deref())) && crate::catalog::normalize(&p.name) == plain
                })
            });
        let original = original
            .filter(|(name, _)| self.playlists.iter().all(|p| p.source.as_ref() != Some(name)));
        let fresh = known.is_none() && original.is_none();
        let at = known.unwrap_or_else(|| {
            let (source, entries) = original.map_or((None, Vec::new()), |(name, entries)| (Some(name), entries));
            self.create(name, source, entries);
            self.playlists.len() - 1
        });
        let playlist = &mut self.playlists[at];
        let taken: BTreeSet<String> = playlist.synced.iter().cloned().collect();
        let mut held: BTreeSet<String> = playlist.entries.iter().map(|e| e.track.clone()).collect();
        let mut added = 0;
        for (key, entry) in songs {
            if fresh || (!taken.contains(&key) && !held.contains(&entry.track)) {
                held.insert(entry.track.clone());
                playlist.entries.push(entry);
                added += 1;
            }
            if !playlist.synced.contains(&key) {
                playlist.synced.push(key);
            }
        }
        // A name says less than the identity it may have already.
        if playlist.spotify.is_none() || !spotify.starts_with("name:") {
            playlist.spotify = Some(spotify.to_owned());
        }
        added
    }

    /// Point entries at files that have joined the library. Returns how many
    /// different songs that concerned.
    pub fn replace(&mut self, found: &HashMap<String, String>) -> BTreeSet<String> {
        let mut replaced = BTreeSet::new();
        for entry in self.playlists.iter_mut().flat_map(|playlist| &mut playlist.entries) {
            if let Some(id) = found.get(&entry.track) {
                replaced.insert(std::mem::replace(&mut entry.track, id.clone()));
            }
        }
        replaced
    }
}

impl StoredPlaylist {
    /// Move the entries at `rows` so they sit before the entry now at `to`.
    pub fn move_rows(&mut self, rows: &[usize], to: usize) {
        let mut rows: Vec<_> = rows
            .iter()
            .copied()
            .filter(|row| *row < self.entries.len())
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let target = to.min(self.entries.len()) - rows.iter().filter(|row| **row < to).count();
        let moved: Vec<_> = rows
            .iter()
            .rev()
            .map(|row| self.entries.remove(*row))
            .collect();
        for entry in moved {
            self.entries.insert(target, entry);
        }
    }

    pub fn remove_rows(&mut self, rows: &[usize]) {
        let mut index = 0;
        self.entries.retain(|_| {
            index += 1;
            !rows.contains(&(index - 1))
        });
    }
}

/// One finished or abandoned play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Play {
    #[serde(rename = "t")]
    pub track: String,
    #[serde(rename = "a")]
    pub at: i64,
    /// Seconds actually heard.
    #[serde(rename = "s")]
    pub seconds: u32,
    /// Page it was played from, such as `playlist:Tera`.
    #[serde(rename = "c", default, skip_serializing_if = "String::is_empty")]
    pub context: String,
}

/// Append-only, one JSON object per line.
pub struct History {
    path: PathBuf,
    pub plays: Vec<Play>,
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let plays = std::fs::read_to_string(&path)
            .map(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect()
            })
            .unwrap_or_default();
        Self { path, plays }
    }

    pub fn push(&mut self, play: Play) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .with_context(|| format!("could not write {}", self.path.display()))?;
        let mut line = serde_json::to_string(&play)?;
        line.push('\n');
        file.write_all(line.as_bytes())?;
        self.plays.push(play);
        Ok(())
    }

    pub fn clear(&mut self) -> Result<()> {
        self.plays.clear();
        match std::fs::remove_file(&self.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &str) -> StoredPlaylist {
        StoredPlaylist {
            id: 1,
            name: "x".into(),
            source: None,
            entries: names
                .chars()
                .map(|c| Entry {
                    track: c.into(),
                    at: None,
                })
                .collect(),
            spotify: None,
            synced: Vec::new(),
        }
    }
    fn names(playlist: &StoredPlaylist) -> String {
        playlist.entries.iter().map(|e| e.track.as_str()).collect()
    }

    #[test]
    fn rows_move_together_and_keep_their_order() {
        for (rows, to, expected) in [
            (vec![0], 3, "bcade"),
            (vec![3, 1], 0, "bdace"),
            (vec![0, 1], 5, "cdeab"),
            (vec![2], 2, "abcde"),
            (vec![2], 3, "abcde"),
            (vec![9], 1, "abcde"),
            (vec![4], 99, "abcde"),
        ] {
            let mut playlist = list("abcde");
            playlist.move_rows(&rows, to);
            assert_eq!(names(&playlist), expected, "{rows:?} to {to}");
        }
        let mut playlist = list("abca");
        playlist.remove_rows(&[0, 2]);
        assert_eq!(names(&playlist), "ba");
    }

    #[test]
    fn playlists_round_trip_and_a_damaged_file_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("playlists.json");
        let mut store = PlaylistStore::default();
        let id = store.create(" Mine ", None, list("ab").entries);
        store.get_mut(id).unwrap().name.push('!');
        store.save(&path).unwrap();
        assert_eq!(PlaylistStore::load(&path), store);
        assert_eq!(store.playlists[0].name, "Mine!");
        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(PlaylistStore::load(&path), PlaylistStore::default());
        assert!(path.with_extension("damaged").is_file());
    }

    #[test]
    fn history_appends_and_skips_damaged_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let mut history = History::load(path.clone());
        for at in 0..3 {
            history
                .push(Play {
                    track: "a".into(),
                    at,
                    seconds: 60,
                    context: String::new(),
                })
                .unwrap();
        }
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("{\"t\":\"half");
        std::fs::write(&path, text).unwrap();
        let mut again = History::load(path.clone());
        assert_eq!(again.plays, history.plays);
        again.clear().unwrap();
        again.clear().unwrap();
        assert!(!path.exists());
    }
}
