//! Playlists and liked songs from files: Spotify's own data download,
//! Exportify, and any CSV with a title and an artist column.

use crate::catalog::Catalog;
use crate::wanted::Song;
use crate::{catalog, dates, m3u};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// More than any export needs, and a stop for archives that unpack forever.
const LARGEST: u64 = 200 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct List {
    pub name: String,
    /// Stable identity for later imports: the Spotify ID, or the name.
    pub id: String,
    pub liked: bool,
    pub songs: Vec<Song>,
    /// Songs in it, also before they are fetched.
    pub total: usize,
}

impl List {
    pub fn new(name: &str, id: &str, songs: Vec<Song>) -> Self {
        let name = name.trim();
        let plain = catalog::normalize(name);
        Self {
            name: name.to_owned(),
            id: if id.is_empty() { format!("name:{plain}") } else { id.to_owned() },
            liked: matches!(plain.as_str(), "liked songs" | "liked" | "favorites" | "your library"),
            total: songs.len(),
            songs,
        }
    }
}

/// An account elsewhere whose playlists can be read.
pub trait Account: Send + Sync {
    /// Liked songs and playlists by name and size, without their songs.
    fn lists(&self, cancel: &AtomicBool) -> Result<Vec<List>>;
    /// The songs of one of them. `tell` hears how many were read so far.
    fn songs(&self, list: &List, cancel: &AtomicBool, tell: &dyn Fn(usize)) -> Result<Vec<Song>>;
}

/// Fill in the songs. Returns the names of lists the service keeps to itself.
pub fn fetch(account: &dyn Account, lists: &mut [List], cancel: &AtomicBool, progress: &dyn Fn(&str)) -> Result<Vec<String>> {
    let mut closed = Vec::new();
    let count = lists.len();
    for (at, list) in lists.iter_mut().enumerate() {
        let tell = |done: usize| progress(&format!("{}: {done} of {}  ·  list {} of {count}", list.name, list.total.max(done), at + 1));
        tell(0);
        match account.songs(list, cancel, &tell) {
            Ok(songs) => {
                list.total = songs.len();
                list.songs = songs;
            }
            Err(error) if error.is::<Closed>() => closed.push(list.name.clone()),
            Err(error) => return Err(error),
        }
    }
    Ok(closed)
}

/// A list the service does not share with other apps.
#[derive(Debug)]
pub struct Closed;

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("this list is not shared with other apps")
    }
}

impl std::error::Error for Closed {}

pub fn read(path: &Path) -> Result<Vec<List>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let file = std::fs::File::open(path).with_context(|| format!("could not open {name}"))?;
    let lists = if name.to_lowercase().ends_with(".zip") {
        let mut archive = zip::ZipArchive::new(file).with_context(|| format!("could not read {name}"))?;
        let mut lists = Vec::new();
        let mut budget = LARGEST;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let inner = entry.name()?.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
            let kind = inner.to_lowercase();
            // The data download also holds years of plays, which are not lists.
            let wanted = kind.ends_with(".csv")
                || kind == "yourlibrary.json"
                || (kind.starts_with("playlist") && kind.ends_with(".json"));
            if !entry.is_file() || !wanted {
                continue;
            }
            let mut bytes = Vec::new();
            budget -= entry.by_ref().take(budget).read_to_end(&mut bytes)? as u64;
            if budget == 0 {
                bail!("{name} holds more than Vela can import at once");
            }
            // One odd file should not lose the rest.
            match parse(&inner, &bytes) {
                Ok(found) => lists.extend(found),
                Err(error) => eprintln!("Vela import: {inner}: {error:#}"),
            }
        }
        lists
    } else {
        let mut bytes = Vec::new();
        file.take(LARGEST).read_to_end(&mut bytes)?;
        if m3u::is(path) {
            vec![m3u::read(path, &bytes)]
        } else if name.to_lowercase().ends_with(".json")
            && let Some(lists) = from_catalog(path, &bytes)
        {
            lists
        } else {
            parse(&name, &bytes)?
        }
    };
    let lists = join(lists);
    if lists.is_empty() {
        bail!("no songs found in {name}");
    }
    Ok(lists)
}

/// Lists that came in pieces, and liked songs first.
fn join(lists: Vec<List>) -> Vec<List> {
    let mut out: Vec<List> = Vec::new();
    for list in lists.into_iter().filter(|list| !list.songs.is_empty()) {
        match out.iter_mut().find(|seen| seen.id == list.id || (seen.liked && list.liked)) {
            Some(seen) => {
                seen.songs.extend(list.songs);
                seen.total = seen.songs.len();
            }
            None => out.push(list),
        }
    }
    out.sort_by_cached_key(|list| (!list.liked, catalog::normalize(&list.name)));
    out
}

/// The JSON export Vela's own catalog uses.
fn from_catalog(path: &Path, bytes: &[u8]) -> Option<Vec<List>> {
    let shape: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    shape.get("liked_songs")?;
    let catalog = Catalog::from_json(path).ok()?;
    let lists = catalog.playlists.into_iter().map(|playlist| {
        let songs = playlist.tracks.into_iter().map(|track| Song {
            id: track.track_id,
            title: track.title,
            artists: track.artists,
            album: track.album,
            album_id: track.album_id,
            seconds: track.duration_seconds,
            isrc: String::new(),
            added: track.added,
            ..Song::default()
        });
        List::new(&playlist.name, &playlist.spotify_id, songs.collect())
    });
    Some(lists.collect())
}

fn parse(name: &str, bytes: &[u8]) -> Result<Vec<List>> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if name.to_lowercase().ends_with(".json") {
        from_account_data(bytes)
    } else if name.to_lowercase().ends_with(".csv") {
        from_csv(name, bytes)
    } else {
        bail!("Vela can read .csv, .json, .m3u, .m3u8 and .zip files")
    }
}

/// The ID in `spotify:track:ID` or an open.spotify.com link.
fn track_id(text: &str) -> String {
    let text = text.trim();
    let id = text
        .strip_prefix("spotify:track:")
        .or_else(|| text.split_once("/track/").map(|(_, id)| id))
        .unwrap_or(text);
    let id = id.split(['?', '/', '#']).next().unwrap_or_default();
    let valid = id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric());
    if valid { id.to_owned() } else { String::new() }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountData {
    #[serde(default)]
    playlists: Vec<DataPlaylist>,
    #[serde(default)]
    tracks: Vec<DataSaved>,
}

#[derive(Deserialize)]
struct DataPlaylist {
    name: String,
    #[serde(default)]
    items: Vec<DataItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DataItem {
    track: Option<DataTrack>,
    added_date: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DataTrack {
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    album_name: String,
    #[serde(default)]
    track_uri: String,
}

#[derive(Deserialize)]
struct DataSaved {
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    track: String,
    #[serde(default)]
    uri: String,
}

/// `Playlist1.json` and `YourLibrary.json` from Spotify's privacy page.
fn from_account_data(bytes: &[u8]) -> Result<Vec<List>> {
    let data: AccountData =
        serde_json::from_slice(bytes).context("this is not a playlist file from Spotify")?;
    let mut lists: Vec<List> = data
        .playlists
        .into_iter()
        .map(|playlist| {
            let songs = playlist.items.into_iter().filter_map(|item| {
                let track = item.track?;
                Some(Song {
                    id: track_id(&track.track_uri),
                    title: track.track_name,
                    artists: track.artist_name,
                    album: track.album_name,
                    added: item.added_date.as_deref().and_then(dates::parse_any),
                    ..Song::default()
                })
            });
            List::new(&playlist.name, "", songs.collect())
        })
        .collect();
    let saved = data.tracks.into_iter().map(|track| Song {
        id: track_id(&track.uri),
        title: track.track,
        artists: track.artist,
        album: track.album,
        ..Song::default()
    });
    lists.push(List::new("Liked Songs", "", saved.collect()));
    Ok(lists)
}

/// Undo the quote `wanted::to_csv` puts before what looks like a formula.
fn cell(text: &str) -> String {
    let text = text.trim();
    match text.strip_prefix('\'') {
        Some(rest) if rest.starts_with(['=', '+', '-', '@']) => rest.to_owned(),
        _ => text.to_owned(),
    }
}

/// Split a credit only where that is certain: "Tyler, The Creator" is one.
fn credits(text: &str, count: Option<usize>) -> String {
    if text.contains(';') {
        return catalog_join(text.split(';'));
    }
    // Exportify writes a comma inside a name as `\,`.
    let marked = text.replace("\\,", "\u{1f}");
    let parts: Vec<&str> = marked.split(',').collect();
    let sure = marked != text || count == Some(parts.len());
    let joined = if sure { catalog_join(parts.into_iter()) } else { marked.clone() };
    joined.replace('\u{1f}', ",")
}

fn catalog_join<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.map(str::trim).filter(|name| !name.is_empty()).collect::<Vec<_>>().join("; ")
}

/// One row of a CSV with songs in it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Line {
    pub song: Song,
    /// Names of the playlists it is in.
    pub lists: Vec<String>,
    /// Where its file is, as written.
    pub file: String,
}

pub(crate) struct Table {
    pub has_song: bool,
    pub has_file: bool,
    pub lines: Vec<Line>,
}

pub(crate) fn load(path: &Path) -> Result<Vec<u8>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let file = std::fs::File::open(path).with_context(|| format!("could not open {name}"))?;
    let mut bytes = Vec::new();
    file.take(LARGEST).read_to_end(&mut bytes)?;
    if bytes.starts_with(b"\xef\xbb\xbf") {
        bytes.drain(..3);
    }
    Ok(bytes)
}

/// Read any CSV by the names its columns go by in common programs.
pub(crate) fn table(bytes: &[u8]) -> Result<Table> {
    let text = String::from_utf8_lossy(bytes);
    let first = text.lines().next().unwrap_or_default();
    let delimiter = b",;\t"
        .iter()
        .copied()
        .max_by_key(|d| first.bytes().filter(|b| b == d).count())
        .unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()?
        .iter()
        .map(|header| catalog::normalize(header).replace(['_', '-'], " ").trim().to_owned())
        .collect();
    let column = |names: &[&str]| names.iter().find_map(|name| headers.iter().position(|h| h == name));
    let title = column(&["track name", "title", "track", "song", "song name", "name"]);
    let artist = column(&["artist name(s)", "artist name", "artist", "artists", "artist(s)", "track artist"]);
    let artist_ids = column(&["artist uri(s)", "artist ids", "artist id(s)"]);
    let album = column(&["album name", "album", "album title"]);
    let album_uri = column(&["album uri", "album id"]);
    let uri = column(&["track uri", "spotify uri", "uri", "spotify id", "spotify   id", "track id", "spotify", "url", "track url"]);
    let millis = column(&["track duration (ms)", "duration (ms)", "duration ms"]);
    let length = column(&["length", "duration", "time"]);
    let isrc = column(&["isrc"]);
    let added = column(&["added at", "added", "date added"]);
    let list = column(&["playlist name", "playlist", "playlists"]);
    // Only a column for several holds several.
    let many = list.is_some_and(|at| headers[at] == "playlists");
    let video = column(&["video id"]);
    let file = column(&[
        "file path", "filepath", "full path", "path", "file location", "location", "local file", "local path",
        "relative path", "file", "file name", "filename",
    ]);

    let mut lines = Vec::new();
    for record in reader.records() {
        let Ok(record) = record else { continue };
        let get = |at: Option<usize>| at.and_then(|at| record.get(at)).map(cell).unwrap_or_default();
        let count = Some(get(artist_ids)).filter(|ids| !ids.is_empty()).map(|ids| ids.split(',').count());
        let song = Song {
            id: track_id(&get(uri)),
            title: get(title),
            artists: credits(&get(artist), count),
            album: get(album),
            album_id: get(album_uri).trim_start_matches("spotify:album:").to_owned(),
            seconds: match get(millis).parse::<f64>() {
                Ok(ms) => (ms / 1000.0).round() as u64,
                // A bare number this large can only be milliseconds.
                Err(_) => match get(length).parse::<u64>() {
                    Ok(ms) if ms > 10_000 => (ms + 500) / 1000,
                    _ => catalog::parse_duration(&get(length)),
                },
            },
            isrc: get(isrc),
            added: dates::parse_any(&get(added)),
            video: Some(get(video)).filter(|id| crate::youtube::is_video(id)).unwrap_or_default(),
            ..Song::default()
        };
        let names = get(list);
        let lists = match many {
            true => names.split("; ").map(str::to_owned).collect(),
            false => vec![names],
        };
        let lists = lists.into_iter().filter(|name: &String| !name.is_empty()).collect();
        lines.push(Line { song, lists, file: get(file) });
    }
    Ok(Table { has_song: title.is_some() && artist.is_some(), has_file: file.is_some(), lines })
}

fn from_csv(name: &str, bytes: &[u8]) -> Result<Vec<List>> {
    let table = table(bytes)?;
    if !table.has_song {
        bail!("{name} needs a title and an artist column");
    }
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let mut lists: Vec<List> = Vec::new();
    for line in table.lines.into_iter().filter(|line| !line.song.title.is_empty()) {
        let names: Vec<String> = if line.lists.is_empty() {
            vec![stem.replace('_', " ")]
        } else {
            line.lists
        };
        for name in names {
            match lists.iter_mut().find(|list| list.name == name.trim()) {
                Some(list) => list.songs.push(line.song.clone()),
                None => lists.push(List::new(&name, "", vec![line.song.clone()])),
            }
        }
    }
    for list in &mut lists {
        list.total = list.songs.len();
    }
    Ok(lists)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const ID: &str = "2FBDABOo6i20pbaqMcuxAb";

    fn save(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        (folder, path)
    }

    fn exportify() -> String {
        format!(
            "\u{feff}\"Track URI\",\"Track Name\",\"Artist URI(s)\",\"Artist Name(s)\",\"Album URI\",\"Album Name\",\"Track Duration (ms)\",\"ISRC\",\"Added At\"\n\
             \"spotify:track:{ID}\",\"One, Two\",\"spotify:artist:a\",\"Tyler, The Creator\",\"spotify:album:alb\",\"Album\",\"183400\",\"USX\",\"2026-08-13T09:00:00Z\"\n\
             \"spotify:local:x\",\"Local\",\"spotify:artist:a, spotify:artist:b\",\"A, B\",\"\",\"\",\"\",\"\",\"\"\n"
        )
    }

    #[test]
    fn exportify_files_keep_ids_credits_and_dates() {
        let (_folder, path) = save("road_trip.csv", exportify().as_bytes());
        let lists = read(&path).unwrap();
        assert_eq!((lists.len(), lists[0].name.as_str(), lists[0].total), (1, "road trip", 2));
        let [one, local] = lists[0].songs.as_slice() else { panic!() };
        assert_eq!((one.id.as_str(), one.title.as_str(), one.seconds), (ID, "One, Two", 183));
        assert_eq!((one.artists.as_str(), one.album_id.as_str()), ("Tyler, The Creator", "alb"));
        assert_eq!(one.added.map(dates::iso).as_deref(), Some("2026-08-13"));
        assert_eq!((local.id.as_str(), local.artists.as_str()), ("", "A; B"));
    }

    #[test]
    fn the_columns_of_a_short_export_are_enough() {
        let text = format!(
            "Track URI,Track Name,Artist Name(s),Album Name,Release Date,Duration,ISRC,Added At\n\
             spotify:track:{ID},One,\"Ada, Bo\",First,2020-01-02,183400,USX,2026-08-13T09:00:00Z\n\
             ,Two,Cy,First,2020,3:05,,\n"
        );
        let (_folder, path) = save("short.csv", text.as_bytes());
        let songs = read(&path).unwrap().remove(0).songs;
        let shape: Vec<_> = songs.iter().map(|s| (s.id.as_str(), s.title.as_str(), s.seconds, s.isrc.as_str())).collect();
        assert_eq!(shape, [(ID, "One", 183, "USX"), ("", "Two", 185, "")]);
    }

    #[test]
    fn a_zip_brings_every_list_and_skips_what_is_not_one() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("my_spotify_data.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            ("Account/Playlist1.json", format!(
                r#"{{"playlists":[{{"name":"Trip","lastModifiedDate":"2026-01-02","items":[
                {{"track":{{"trackName":"One","artistName":"Ada","albumName":"First","trackUri":"spotify:track:{ID}"}},"episode":null,"localTrack":null,"addedDate":"2026-01-02"}},
                {{"track":null,"episode":{{"episodeName":"Talk"}},"localTrack":null,"addedDate":"2026-01-02"}}]}}]}}"#
            )),
            ("Account/YourLibrary.json", r#"{"tracks":[{"artist":"Bo","album":"Alone","track":"Five","uri":"spotify:track:x"}],"albums":[],"shows":[]}"#.into()),
            ("Account/StreamingHistory_music_0.json", "[]".into()),
            ("saved_albums.csv", "\"Album Name\",\"Album Artist Name(s)\"\n\"A\",\"B\"\n".into()),
            ("liked.csv", exportify()),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let lists = read(&path).unwrap();
        let shape: Vec<_> = lists.iter().map(|l| (l.name.as_str(), l.liked, l.total)).collect();
        assert_eq!(shape, [("Liked Songs", true, 3), ("Trip", false, 1)]);
        assert_eq!(lists[1].songs[0].id, ID);
    }

    #[test]
    fn a_csv_can_name_its_playlists_and_vela_reads_its_own_export() {
        let (_folder, path) = save(
            "all.csv",
            "Track name;Artist name;Playlist name\nOne;Ada;Trip\nTwo;Bo;Home\nThree;Cy;Trip\n".as_bytes(),
        );
        let lists = read(&path).unwrap();
        let shape: Vec<_> = lists.iter().map(|l| (l.name.as_str(), l.total)).collect();
        assert_eq!(shape, [("Home", 1), ("Trip", 2)]);

        let song = Song { id: ID.into(), title: "=1".into(), artists: "A; B".into(), album: "C".into(), seconds: 65, ..Song::default() };
        let row = crate::wanted::Row { song: song.clone(), lists: vec!["Trip".into(), "Home".into()], ..Default::default() };
        let (_folder, path) = save("missing.csv", &crate::wanted::to_csv(&[row]).unwrap());
        let lists = read(&path).unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].songs, [song]);
    }

    #[test]
    fn other_files_say_what_is_wrong() {
        for (name, text, problem) in [
            ("a.csv", "x,y\n1,2\n", "title and an artist"),
            ("a.txt", "hello", ".csv, .json, .m3u"),
            ("a.json", "[1]", "not a playlist file"),
            ("a.csv", "title,artist\n", "no songs found"),
        ] {
            let (_folder, path) = save(name, text.as_bytes());
            let error = format!("{:#}", read(&path).unwrap_err());
            assert!(error.contains(problem), "{error}");
        }
    }
}
