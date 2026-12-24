//! M3U and M3U8 playlists, which most players read and write.

use crate::files;
use crate::import::List;
use crate::index::metadata_from_path;
use crate::wanted::{Row, Song};
use std::path::Path;

pub fn is(path: &Path) -> bool {
    path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("m3u8") || kind.eq_ignore_ascii_case("m3u"))
}

/// Read a playlist that is at `path`. A song whose file is there is what the
/// file says it is. For any other the playlist has to tell.
pub fn read(path: &Path, bytes: &[u8]) -> List {
    // Older players write their system's own letters, mostly these.
    let text = String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|byte| char::from(*byte)).collect());
    let mut name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (mut told, mut songs) = (Song::default(), Vec::new());
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(title) = line.strip_prefix("#PLAYLIST:") {
            name = title.trim().to_owned();
        } else if let Some(about) = line.strip_prefix("#EXTINF:") {
            told = described(about);
        } else if !line.is_empty() && !line.starts_with('#') {
            songs.extend(song(path, line, std::mem::take(&mut told)));
        }
    }
    List::new(&name, "", songs)
}

/// `123,Artist - Title`
fn described(about: &str) -> Song {
    let (seconds, name) = about.split_once(',').unwrap_or((about, ""));
    let (artists, title) = name.split_once(" - ").unwrap_or(("", name));
    let seconds = seconds.split_whitespace().next().and_then(|seconds| seconds.parse::<f64>().ok());
    Song {
        title: title.trim().to_owned(),
        artists: artists.trim().to_owned(),
        seconds: seconds.unwrap_or(0.0) as u64,
        ..Song::default()
    }
}

fn song(playlist: &Path, line: &str, told: Song) -> Option<Song> {
    // A station or a stream is not a song.
    if line.contains("://") && !line.starts_with("file://") {
        return None;
    }
    let line = if cfg!(windows) { line.to_owned() } else { line.replace('\\', "/") };
    let place = playlist.parent().unwrap_or(Path::new("")).join(files::plain_path(&line));
    if let Ok(file) = place.canonicalize()
        && let Some(track) = files::describe(&file).filter(|_| files::plays(&file))
    {
        return Some(Song {
            title: track.title,
            artists: track.artists,
            album: track.album,
            seconds: track.duration_seconds,
            file,
            ..Song::default()
        });
    }
    if !told.title.is_empty() {
        return Some(told);
    }
    let (title, artists, album) = metadata_from_path(&place);
    Some(Song { title, artists, album, ..Song::default() })
}

/// Write a playlist for `path`. Files beside it or below are named from
/// there, so that a folder can move with its playlist.
pub fn write(path: &Path, name: &str, rows: &[Row]) -> String {
    let line = |text: &str| text.replace(['\r', '\n'], " ");
    let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
    let mut out = format!("#EXTM3U\n#PLAYLIST:{}\n", line(name));
    for Row { song, file, .. } in rows.iter().filter(|row| !row.file.as_os_str().is_empty()) {
        let near = folder.as_ref().and_then(|folder| file.strip_prefix(folder).ok());
        let place = near.unwrap_or(file).to_string_lossy();
        let artists = line(&song.artists.replace(';', ","));
        out.push_str(&format!("#EXTINF:{},{artists} - {}\n", song.seconds, line(&song.title)));
        out.push_str(place.trim_start_matches(r"\\?\"));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::silence;

    #[test]
    fn a_playlist_comes_back_the_way_it_was_written() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let file = root.join("Fest/01 Öl, one.wav");
        silence(&file, 2, Some(("Loud", "Ada")));
        let song = Song { title: "Loud".into(), artists: "Ada".into(), seconds: 2, ..Song::default() };
        let row = |file: &Path| Row { song: song.clone(), file: file.into(), ..Row::default() };
        let path = root.join("Road.m3u8");
        let text = write(&path, "On the road", &[row(&file), row(Path::new(""))]);
        assert!(text.contains("#EXTINF:2,Ada - Loud\nFest"), "{text}");
        let list = read(&path, text.as_bytes());
        assert_eq!((list.name.as_str(), list.songs.len()), ("On the road", 1));
        assert_eq!((list.songs[0].title.as_str(), &list.songs[0].file), ("Loud", &file));
    }

    #[test]
    fn what_other_players_write_is_understood() {
        let text = b"#EXTM3U\r\n#EXTINF:215 tag=\"x\",Ann\xe9 - Far - Live\r\nD:\\gone\\x.mp3\r\n\r\nhttp://radio.example/live\r\nBo/Alone/5. Five.mp3\r\n";
        let list = read(Path::new("nowhere/Mix.m3u"), text);
        let songs: Vec<_> = list.songs.iter().map(|song| (song.artists.as_str(), song.title.as_str(), song.seconds)).collect();
        assert_eq!((list.name.as_str(), songs), ("Mix", vec![("Ann\u{e9}", "Far - Live", 215), ("Bo", "Five", 0)]));
        assert!(is(Path::new("a.M3U")) && !is(Path::new("m3u")));
    }
}
