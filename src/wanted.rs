//! Songs from imports and YouTube that are not in the library: how they are recognised
//! when they are, where they are remembered, and the list for buying them.

use crate::catalog::normalize;
use crate::index::TrackRef;
use crate::shelf::credited;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    /// Spotify track ID, empty when the source has none.
    pub id: String,
    pub title: String,
    /// Credits separated by `;`, as everywhere in Vela.
    pub artists: String,
    pub album: String,
    pub album_id: String,
    pub seconds: u64,
    pub isrc: String,
    pub added: Option<i64>,
    /// YouTube video ID, empty when the song comes from elsewhere.
    pub video: String,
    /// Address of a picture for songs that are online.
    pub cover: String,
    /// When YouTube's own interface last described it. Google wants such
    /// details renewed or forgotten within 30 days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<i64>,
    /// The file a playlist names, for as long as that is being imported.
    #[serde(skip)]
    pub file: PathBuf,
}

impl Song {
    /// Stands in for the path inside the library that `TrackRef::id` holds.
    pub fn key(&self) -> String {
        if !self.id.is_empty() {
            format!("spotify:track:{}", self.id)
        } else if !self.video.is_empty() {
            format!("youtube:{}", self.video)
        } else {
            format!("wanted:{}\u{1f}{}", title_key(&self.title), words(&self.artists))
        }
    }

    pub fn as_track(&self) -> TrackRef {
        TrackRef {
            id: self.key(),
            title: self.title.clone(),
            artists: self.artists.clone(),
            album: self.album.clone(),
            album_id: self.album_id.clone(),
            track_id: self.id.clone(),
            video: self.video.clone(),
            duration_seconds: self.seconds,
            added: self.added,
            ..TrackRef::default()
        }
    }
}

/// Letters and digits only, so punctuation a file name cannot hold does not
/// matter.
fn words(text: &str) -> String {
    let mut out = String::new();
    for c in normalize(text).chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if c == '&' {
            out.push_str(" and ");
        } else if !matches!(c, '\'' | '’' | '‘' | '`') && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() { normalize(text.trim()) } else { out }
}

pub fn same_title(one: &str, other: &str) -> bool {
    title_key(one) == title_key(other)
}

/// Guest credits and remaster notes differ between shops. Anything else in
/// a title, such as "Live", names another recording and stays.
fn title_key(title: &str) -> String {
    let title = normalize(title);
    let extra = |part: &str| {
        let part = part.trim();
        ["feat. ", "feat ", "ft. ", "ft ", "featuring ", "with "]
            .iter()
            .any(|start| part.starts_with(start))
            || part.contains("remaster")
    };
    let mut kept = String::new();
    let mut rest = title.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') { ')' } else { ']' };
        let Some(end) = rest[open..].find(close).map(|at| open + at) else {
            break;
        };
        kept.push_str(&rest[..open]);
        if !extra(&rest[open + 1..end]) {
            kept.push_str(&rest[open..=end]);
        }
        rest = &rest[end + 1..];
    }
    kept.push_str(rest);
    let mut parts = kept.split(" - ");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts.filter(|part| !extra(part)) {
        out.push(' ');
        out.push_str(part);
    }
    for mark in [" feat. ", " ft. ", " featuring "] {
        if let Some(at) = out.find(mark) {
            out.truncate(at);
        }
    }
    let key = words(&out);
    if key.is_empty() { words(&title) } else { key }
}

/// True when any one credit of either side appears whole in the other.
fn same_artist(a: &str, b: &str) -> bool {
    let inside = |credits: &str, whole: &str| {
        let whole = format!(" {} ", words(whole));
        credited(credits)
            .map(words)
            .any(|name| !name.is_empty() && whole.contains(&format!(" {name} ")))
    };
    inside(a, b) || inside(b, a)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Owned(usize),
    /// Same song and artist, but another length: a radio edit, say.
    Similar(usize),
    Missing,
}

/// Seconds two copies of one recording may differ by.
const SLACK: u64 = 8;

/// Finds songs in the library: by Spotify ID or file where the export left
/// one, or else by title, artist and length together.
#[derive(Default)]
pub struct Matcher {
    by_id: HashMap<String, usize>,
    by_file: HashMap<PathBuf, usize>,
    by_title: HashMap<String, Vec<(usize, String, u64)>>,
}

impl Matcher {
    pub fn new(tracks: &[TrackRef]) -> Self {
        let mut matcher = Self::default();
        for (index, track) in tracks.iter().enumerate().filter(|(_, track)| !track.missing()) {
            if !track.track_id.is_empty() {
                matcher.by_id.insert(track.track_id.clone(), index);
            }
            matcher.by_file.insert(track.path.clone(), index);
            // Bought files are often called "01 - Artist - Title".
            let bare = track
                .title
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches([' ', '-', '.', '_']);
            let mut names = vec![(title_key(&track.title), track.artists.clone())];
            if bare.len() < track.title.len() && !bare.is_empty() {
                names.push((title_key(bare), track.artists.clone()));
            }
            if let Some((artist, title)) = bare.split_once(" - ") {
                names.push((title_key(title), format!("{};{artist}", track.artists)));
            }
            names.dedup();
            for (title, artists) in names {
                let entry = matcher.by_title.entry(title).or_default();
                entry.push((index, artists, track.duration_seconds));
            }
        }
        matcher
    }

    /// Finds songs among others that need not be files.
    pub fn among(songs: &[Song]) -> Self {
        let track = |song: &Song| TrackRef { path: "-".into(), ..song.as_track() };
        Self::new(&songs.iter().map(track).collect::<Vec<_>>())
    }

    pub fn find(&self, song: &Song) -> Found {
        if let Some(index) = self.by_id.get(&song.id).filter(|_| !song.id.is_empty()) {
            return Found::Owned(*index);
        }
        if let Some(index) = self.by_file.get(&song.file) {
            return Found::Owned(*index);
        }
        let apart = |seconds: u64| {
            if seconds == 0 || song.seconds == 0 { 0 } else { seconds.abs_diff(song.seconds) }
        };
        let best = self
            .by_title
            .get(&title_key(&song.title))
            .into_iter()
            .flatten()
            .filter(|(_, artists, _)| same_artist(artists, &song.artists))
            .min_by_key(|(_, _, seconds)| apart(*seconds));
        match best {
            Some((index, _, seconds)) if apart(*seconds) <= SLACK => Found::Owned(*index),
            Some((index, ..)) => Found::Similar(*index),
            None => Found::Missing,
        }
    }
}

/// `spotify.json`, beside Vela's other files.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wanted {
    /// Every imported song that was not in the library at the time.
    pub songs: Vec<Song>,
    /// Files chosen or found for songs, by song key.
    pub found: BTreeMap<String, PathBuf>,
    /// Where songs known from elsewhere are on YouTube, by song key.
    pub videos: BTreeMap<String, String>,
    /// Those of them that may be another recording.
    pub doubtful: BTreeSet<String>,
    /// Videos the listener turned down, by song key.
    pub rejected: BTreeMap<String, Vec<String>>,
    /// Not wanted on the missing list.
    pub skipped: BTreeSet<String>,
    /// Liked songs already taken over, so removing one here is final.
    pub liked: BTreeSet<String>,
    pub synced_at: Option<i64>,
    /// Play missing songs from YouTube.
    pub tube: bool,
}

impl Wanted {
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            // On from the start, or a first import would look empty.
            return Self { tube: true, ..Self::default() };
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            eprintln!("Vela imports: {error}; keeping the old file as .damaged");
            let _ = std::fs::rename(path, path.with_extension("damaged"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        crate::store::write_atomic(path, &serde_json::to_vec_pretty(self)?)
    }
}

/// One line of an exported list.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub song: Song,
    pub owned: bool,
    pub lists: Vec<String>,
    pub note: String,
    /// Where the file is, when there is one.
    pub file: PathBuf,
}

/// Percent-encode everything but unreserved characters.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Shops that sell files to keep, with a search for one song.
pub fn shops(song: &Song) -> [(&'static str, String); 2] {
    let artist = credited(&song.artists).next().unwrap_or_default();
    let what = encode(format!("{artist} {}", song.title).trim());
    [
        ("Bandcamp", format!("https://bandcamp.com/search?q={what}&item_type=t")),
        ("Amazon Music", format!("https://www.amazon.com/s?k={what}&i=digital-music")),
    ]
}

/// Spreadsheets run cells that start like a formula, and song titles come
/// from outside.
pub(crate) fn plain(text: &str) -> String {
    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

/// A list for a spreadsheet or a shop. Starts with a byte order mark, which
/// Excel needs to read accents.
pub fn to_csv(rows: &[Row]) -> Result<Vec<u8>> {
    let album = |song: &Song| (words(&song.album), words(credited(&song.artists).next().unwrap_or("")));
    let mut from_album: HashMap<(String, String), usize> = HashMap::new();
    for row in rows.iter().filter(|row| !row.owned && !row.song.album.is_empty()) {
        *from_album.entry(album(&row.song)).or_default() += 1;
    }
    let mut writer = csv::Writer::from_writer(b"\xef\xbb\xbf".to_vec());
    writer.write_record([
        "Title", "Artist", "Album", "Length", "ISRC", "In library", "Missing from this album",
        "Playlists", "Note", "Added", "Spotify", "Bandcamp", "Amazon Music", "File",
    ])?;
    for row in rows {
        let song = &row.song;
        let [bandcamp, amazon] = shops(song).map(|(_, link)| if row.owned { String::new() } else { link });
        let missing = from_album.get(&album(song)).filter(|_| !row.owned);
        writer.write_record([
            plain(&song.title),
            plain(&credited(&song.artists).collect::<Vec<_>>().join("; ")),
            plain(&song.album),
            if song.seconds > 0 { crate::widgets::format_time(song.seconds) } else { String::new() },
            plain(&song.isrc),
            if row.owned { "yes" } else { "no" }.into(),
            missing.map_or_else(String::new, usize::to_string),
            plain(&row.lists.join("; ")),
            plain(&row.note),
            song.added.map_or_else(String::new, crate::dates::iso),
            if song.id.is_empty() { String::new() } else { format!("https://open.spotify.com/track/{}", song.id) },
            bandcamp,
            amazon,
            plain(&row.file.to_string_lossy()),
        ])?;
    }
    writer.into_inner().ok().context("could not write the list")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artists: &str, seconds: u64) -> Song {
        Song {
            title: title.into(),
            artists: artists.into(),
            seconds,
            ..Song::default()
        }
    }

    fn file(title: &str, artists: &str, seconds: u64) -> TrackRef {
        TrackRef {
            path: "somewhere".into(),
            ..song(title, artists, seconds).as_track()
        }
    }

    #[test]
    fn the_same_recording_matches_across_spellings() {
        let matcher = Matcher::new(&[
            file("Don't Stop (feat. Someone)", "Björk; Arca", 200),
            file("03 - What_ Again", "Folder", 0),
            file("01 - Beach House - Myth", "Unknown artist", 258),
            file("Come Together - Remastered 2009", "The Beatles", 259),
            file("???", "Ado", 100),
        ]);
        for (wanted, index) in [
            (song("Dont Stop", "Bjork", 203), 0),
            (song("What? Again", "Folder", 90), 1),
            (song("Myth", "Beach House", 257), 2),
            (song("Come Together (2019 Remaster)", "The Beatles", 260), 3),
            (song("???", "Ado, Friend", 100), 4),
        ] {
            assert_eq!(matcher.find(&wanted), Found::Owned(index), "{}", wanted.title);
        }
    }

    #[test]
    fn other_recordings_and_artists_do_not_match() {
        let matcher = Matcher::new(&[file("Creep", "Radiohead", 238), file("Hello", "Adele", 295)]);
        assert_eq!(matcher.find(&song("Creep - Live", "Radiohead", 238)), Found::Missing);
        assert_eq!(matcher.find(&song("Creep (Acoustic)", "Radiohead", 238)), Found::Missing);
        assert_eq!(matcher.find(&song("Hello", "Lionel Richie", 295)), Found::Missing);
        assert_eq!(matcher.find(&song("Hello", "Adele", 215)), Found::Similar(1));
        assert_eq!(matcher.find(&song("", "", 0)), Found::Missing);
    }

    #[test]
    fn an_id_decides_before_anything_else_and_missing_songs_never_count() {
        let mut owned = file("Renamed", "Someone", 10);
        owned.track_id = "abc".into();
        let ghost = song("Ghost", "Nobody", 10).as_track();
        let matcher = Matcher::new(&[owned, ghost]);
        let mut wanted = song("Original name", "Band", 300);
        wanted.id = "abc".into();
        assert_eq!(matcher.find(&wanted), Found::Owned(0));
        assert_eq!(matcher.find(&song("Ghost", "Nobody", 10)), Found::Missing);
    }

    #[test]
    fn the_list_survives_a_spreadsheet() {
        let row = |title: &str, owned| Row {
            song: Song { album: "Same, \"album\"".into(), id: "x1".into(), ..song(title, "Björk; Arca", 65) },
            owned,
            lists: vec!["Trip".into(), "Liked Songs".into()],
            note: String::new(),
            file: PathBuf::new(),
        };
        let bytes = to_csv(&[row("=HYPERLINK(1)", false), row("Two", false), row("Three", true)]).unwrap();
        assert!(bytes.starts_with(b"\xef\xbb\xbf"));
        let mut reader = csv::Reader::from_reader(&bytes[3..]);
        let rows: Vec<_> = reader.records().map(Result::unwrap).collect();
        assert_eq!(&rows[0][0], "'=HYPERLINK(1)");
        assert_eq!(&rows[0][2], "Same, \"album\"");
        assert_eq!((&rows[0][3], &rows[0][5], &rows[0][6]), ("1:05", "no", "2"));
        assert_eq!(&rows[0][7], "Trip; Liked Songs");
        assert_eq!(&rows[0][10], "https://open.spotify.com/track/x1");
        assert_eq!(&rows[1][11], "https://bandcamp.com/search?q=Bj%C3%B6rk%20Two&item_type=t");
        assert_eq!((&rows[2][5], &rows[2][6], &rows[2][11]), ("yes", "", ""));
    }
}
