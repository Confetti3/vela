//! Where lyrics come from: files beside the song, Vela's cache, and, only
//! when asked, the open LRCLIB database.

use crate::index::TrackRef;
use crate::lyrics::{Lyrics, load_sidecar};
use crate::shelf::credited;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    #[serde(default)]
    duration: f64,
}

impl Found {
    fn text(self) -> Option<String> {
        self.synced_lyrics
            .or(self.plain_lyrics)
            .filter(|text| !Lyrics::parse(text).is_empty())
    }
}

fn cache_file(folder: &Path, track: &TrackRef) -> PathBuf {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in track.id.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    folder.join(format!("{hash:016x}.lrc"))
}

/// Blocking; call it from a worker thread.
pub fn find(track: &TrackRef, folder: &Path, online: bool) -> Option<Lyrics> {
    if let Some(lyrics) = load_sidecar(&track.path) {
        return Some(lyrics);
    }
    let cache = cache_file(folder, track);
    if let Ok(text) = std::fs::read_to_string(&cache) {
        return Some(Lyrics::parse(&text)).filter(|lyrics| !lyrics.is_empty());
    }
    if !online {
        return None;
    }
    let text = lookup(track)?;
    if let Err(error) = crate::store::write_atomic(&cache, text.as_bytes()) {
        eprintln!("Vela lyrics: {error:#}");
    }
    Some(Lyrics::parse(&text))
}

fn lookup(track: &TrackRef) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent("Vela music player")
        .build()
        .into();
    let artist = credited(&track.artists).next()?;
    let exact = agent
        .get("https://lrclib.net/api/get")
        .query("track_name", &track.title)
        .query("artist_name", artist)
        .query("album_name", &track.album)
        .query("duration", track.duration_seconds.to_string())
        .call()
        .ok()
        .and_then(|mut response| response.body_mut().read_json::<Found>().ok())
        .and_then(Found::text);
    if exact.is_some() {
        return exact;
    }
    let found: Vec<Found> = agent
        .get("https://lrclib.net/api/search")
        .query("track_name", &track.title)
        .query("artist_name", artist)
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    pick(found, track.duration_seconds as f64)
}

/// Another recording's timing would drift, so the length has to agree.
fn pick(found: Vec<Found>, duration: f64) -> Option<String> {
    let mut close: Vec<Found> = found
        .into_iter()
        .filter(|f| duration <= 0.0 || (f.duration - duration).abs() <= 4.0)
        .collect();
    close.sort_by_key(|f| f.synced_lyrics.is_none());
    close.into_iter().find_map(Found::text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(synced: Option<&str>, plain: Option<&str>, duration: f64) -> Found {
        Found {
            synced_lyrics: synced.map(Into::into),
            plain_lyrics: plain.map(Into::into),
            duration,
        }
    }

    #[test]
    fn search_prefers_synced_lyrics_of_the_same_length() {
        let results = vec![
            found(Some("[00:01.00]wrong"), None, 300.0),
            found(None, Some("plain"), 200.0),
            found(Some("[00:01.00]right"), None, 202.0),
        ];
        assert_eq!(pick(results, 201.0).as_deref(), Some("[00:01.00]right"));
        assert_eq!(pick(vec![found(None, Some(" "), 1.0)], 1.0), None);
    }

    #[test]
    fn without_consent_only_local_files_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let track = TrackRef {
            id: "a/b.mp3".into(),
            path: dir.path().join("b.mp3"),
            title: "Title".into(),
            artists: "Artist".into(),
            ..TrackRef::default()
        };
        let folder = dir.path().join("lyrics");
        assert!(find(&track, &folder, false).is_none());
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(cache_file(&folder, &track), "[00:01.00]cached").unwrap();
        assert_eq!(find(&track, &folder, false).unwrap().lines[0].text, "cached");
        std::fs::write(dir.path().join("b.lrc"), "[00:01.00]beside").unwrap();
        assert_eq!(find(&track, &folder, false).unwrap().lines[0].text, "beside");
    }
}
