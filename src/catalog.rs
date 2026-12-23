//! Read-only import of the existing local Spotify exports.
//!
//! The JSON export contains album IDs that are absent from the flattened CSV.
//! Both formats are accepted so Vela can use an existing export without
//! contacting Spotify or changing any source files.

use crate::catalog;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artists: String,
    pub album: String,
    pub album_id: String,
    pub track_id: String,
    pub duration_seconds: u64,
    /// When the track was added to its playlist, in Unix seconds.
    #[serde(default)]
    pub added: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Playlist {
    pub name: String,
    pub spotify_id: String,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub playlists: Vec<Playlist>,
}

#[derive(Debug, Deserialize)]
struct PlaylistRow {
    name: String,
    #[serde(default)]
    spotify_id: String,
}

#[derive(Debug, Deserialize)]
struct TrackRow {
    playlist_name: String,
    position: String,
    track: String,
    artists: String,
    album: String,
    duration: String,
    track_id: String,
}

#[derive(Debug, Deserialize)]
struct UniqueTrackRow {
    track: String,
    artists: String,
    album: String,
    duration: String,
    track_id: String,
    #[serde(default)]
    album_id: String,
}

#[derive(Debug, Deserialize)]
struct JsonExport {
    #[serde(default)]
    liked_songs: Option<JsonGroup>,
    #[serde(default)]
    playlists: Vec<JsonPlaylist>,
}

#[derive(Debug, Deserialize)]
struct JsonGroup {
    metadata: JsonMetadata,
    tracks: Vec<JsonTrack>,
}

#[derive(Debug, Deserialize)]
struct JsonPlaylist {
    playlist: JsonMetadata,
    tracks: Vec<JsonTrack>,
}

#[derive(Debug, Deserialize)]
struct JsonMetadata {
    name: String,
    #[serde(default)]
    id: String,
}

#[derive(Debug, Deserialize)]
struct JsonTrack {
    track: String,
    artists: Vec<JsonArtist>,
    album: String,
    #[serde(default)]
    album_id: String,
    duration: String,
    track_id: String,
    #[serde(default)]
    date_added: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JsonArtist {
    name: String,
}

impl Catalog {
    /// Import playlist membership from the existing local Spotify CSV export.
    /// No network request or Spotify credentials are involved.
    pub fn from_csv(tracks_path: &Path, playlists_path: &Path) -> Result<Self> {
        let mut playlist_info = BTreeMap::<String, String>::new();
        let mut playlist_reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(playlists_path)
            .with_context(|| format!("could not read playlist catalog {}", playlists_path.display()))?;
        for row in playlist_reader.deserialize::<PlaylistRow>() {
            let row = row?;
            playlist_info.insert(row.name, row.spotify_id);
        }

        let mut grouped = BTreeMap::<String, Vec<(u64, Track)>>::new();
        let mut track_reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(tracks_path)
            .with_context(|| format!("could not read track catalog {}", tracks_path.display()))?;
        for row in track_reader.deserialize::<TrackRow>() {
            let row = row?;
            let position = row.position.parse::<u64>().unwrap_or(u64::MAX);
            grouped.entry(row.playlist_name).or_default().push((
                position,
                Track {
                    title: row.track,
                    artists: row.artists,
                    album: row.album,
                    album_id: String::new(),
                    track_id: row.track_id,
                    duration_seconds: parse_duration(&row.duration),
                added: None,
                },
            ));
        }

        let mut playlists = Vec::new();
        for (name, mut tracks) in grouped {
            tracks.sort_by_key(|(position, _)| *position);
            playlists.push(Playlist {
                name: name.clone(),
                spotify_id: playlist_info.remove(&name).unwrap_or_default(),
                tracks: tracks.into_iter().map(|(_, track)| track).collect(),
            });
        }
        Ok(Self { playlists })
    }

    /// Import the richer local JSON export, including album IDs for the
    /// existing cover cache. This function only reads the supplied file.
    pub fn from_json(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("could not read Spotify export {}", path.display()))?;
        let export: JsonExport = serde_json::from_slice(&bytes)
            .with_context(|| format!("could not parse Spotify export {}", path.display()))?;
        let mut groups = Vec::new();
        if let Some(liked) = export.liked_songs {
            groups.push((liked.metadata, liked.tracks));
        }
        for playlist in export.playlists {
            groups.push((playlist.playlist, playlist.tracks));
        }

        let mut playlists = Vec::new();
        for (metadata, tracks) in groups {
            let tracks = tracks
                .into_iter()
                .map(|track| Track {
                    title: track.track,
                    artists: track.artists.into_iter().map(|artist| artist.name).collect::<Vec<_>>().join("; "),
                    album: track.album,
                    album_id: track.album_id,
                    track_id: track.track_id,
                    duration_seconds: parse_duration(&track.duration),
                    // Shared playlists have an extra "added by" column, which
                    // shifted the date into the duration field on export.
                    added: track
                        .date_added
                        .as_deref()
                        .and_then(crate::dates::parse_export)
                        .or_else(|| crate::dates::parse_export(&track.duration)),
                })
                .collect::<Vec<_>>();
            playlists.push(Playlist {
                name: metadata.name,
                spotify_id: metadata.id,
                tracks,
            });
        }
        Ok(Self { playlists })
    }

    /// Read the deduplicated track catalog. The returned vector's position is
    /// the numeric prefix used by the existing download/tagging scripts.
    pub fn unique_tracks(path: &Path) -> Result<Vec<Track>> {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)
            .with_context(|| format!("could not read unique track catalog {}", path.display()))?;
        let mut tracks = Vec::new();
        for row in reader.deserialize::<UniqueTrackRow>() {
            let row = row?;
            tracks.push(Track {
                title: row.track,
                artists: row.artists,
                album: row.album,
                album_id: row.album_id,
                track_id: row.track_id,
                duration_seconds: parse_duration(&row.duration),
                added: None,
            });
        }
        Ok(tracks)
    }

    /// Add album IDs from a JSON export to tracks read from the flattened CSV.
    /// Matching is by Spotify track ID, never by fuzzy title matching.
    pub fn enrich_album_ids(&mut self, json_path: &Path) -> Result<usize> {
        let rich = Self::from_json(json_path)?;
        let mut ids = BTreeMap::<String, String>::new();
        for playlist in rich.playlists {
            for track in playlist.tracks {
                if !track.album_id.is_empty() {
                    ids.insert(track.track_id, track.album_id);
                }
            }
        }
        let mut enriched = 0;
        for playlist in &mut self.playlists {
            for track in &mut playlist.tracks {
                if let Some(album_id) = ids.get(&track.track_id) {
                    track.album_id = album_id.clone();
                    enriched += 1;
                }
            }
        }
        Ok(enriched)
    }

    pub fn playlist(&self, name: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.name == name)
    }

    pub fn track_index(&self) -> BTreeMap<String, Vec<(usize, usize)>> {
        let mut index = BTreeMap::new();
        for (playlist_index, playlist) in self.playlists.iter().enumerate() {
            for (track_index, track) in playlist.tracks.iter().enumerate() {
                index
                    .entry(catalog::normalize(&track.title))
                    .or_insert_with(Vec::new)
                    .push((playlist_index, track_index));
            }
        }
        index
    }
}

/// Accent-insensitive, case-insensitive matching for user-facing search.
pub fn normalize(value: &str) -> String {
    unicode_normalization::UnicodeNormalization::nfkd(value)
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn parse_duration(value: &str) -> u64 {
    let mut parts = value.split(':');
    let Some(minutes) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
        return 0;
    };
    let Some(seconds) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
        return 0;
    };
    if parts.next().is_some() {
        return 0;
    }
    minutes.saturating_mul(60).saturating_add(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_parsed_without_overflow() {
        assert_eq!(parse_duration("3:03"), 183);
        assert_eq!(parse_duration("12:59"), 779);
        assert_eq!(parse_duration("not a duration"), 0);
    }

    #[test]
    fn search_normalization_handles_accents() {
        assert_eq!(normalize("  Björk  "), "  bjork  ");
    }
}
