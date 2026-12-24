//! Playlists and likes as one CSV file, with the columns Exportify uses and
//! one for the playlist, so that Vela and other programs can read it.

use crate::wanted::{Song, plain};
use anyhow::{Context, Result};
use std::path::PathBuf;

/// What a list can be saved as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// For a spreadsheet, with everything Vela knows.
    Csv,
    /// For other players: songs that are files.
    M3u8,
}

/// A song in a playlist, when it was added there, and its file.
pub struct Entry {
    pub song: Song,
    pub added: Option<i64>,
    pub file: PathBuf,
}

/// One row for each song of each playlist, in order.
pub fn to_csv(lists: &[(String, Vec<Entry>)]) -> Result<Vec<u8>> {
    let mut writer = csv::Writer::from_writer(b"\xef\xbb\xbf".to_vec());
    writer.write_record([
        "Track URI", "Track Name", "Artist Name(s)", "Album Name", "Track Duration (ms)", "ISRC", "Added At", "Playlist", "File Path",
        "Video ID",
    ])?;
    for (name, entries) in lists {
        for Entry { song, added, file } in entries {
            writer.write_record([
                if song.id.is_empty() { String::new() } else { format!("spotify:track:{}", song.id) },
                plain(&song.title),
                plain(&song.artists),
                plain(&song.album),
                if song.seconds > 0 { (song.seconds * 1000).to_string() } else { String::new() },
                plain(&song.isrc),
                added.map_or_else(String::new, crate::dates::iso),
                plain(name),
                plain(&file.to_string_lossy()),
                plain(&song.video),
            ])?;
        }
    }
    writer.into_inner().ok().context("could not write the list")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_comes_back_the_way_it_was_written() {
        let song = |title: &str, artists: &str| Song { title: title.into(), artists: artists.into(), seconds: 65, ..Song::default() };
        let entry = |song: Song| Entry { song, added: crate::dates::parse_any("2026-08-13"), file: "C:/a, b.mp3".into() };
        let three = Song { id: "2FBDABOo6i20pbaqMcuxAb".into(), isrc: "USX".into(), album: "C".into(), ..song("=1", "Tyler, The Creator") };
        let clip = Song { video: "-ideo-00001".into(), ..song("Two", "A; B") };
        let lists = [
            ("Liked Songs".to_owned(), vec![entry(clip.clone())]),
            ("Rain; or shine".to_owned(), vec![entry(three.clone()), entry(clip.clone()), entry(three.clone())]),
        ];
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Playlists.csv");
        std::fs::write(&path, to_csv(&lists).unwrap()).unwrap();
        let read = crate::import::read(&path).unwrap();
        let shape: Vec<_> = read.iter().map(|list| (list.name.as_str(), list.liked, list.total)).collect();
        assert_eq!(shape, [("Liked Songs", true, 1), ("Rain; or shine", false, 3)]);
        let read = &read[1].songs;
        assert_eq!(read[0], Song { added: crate::dates::parse_any("2026-08-13"), ..three });
        assert_eq!((read[1].artists.as_str(), read[1].video.as_str()), ("A; B", "-ideo-00001"));
    }
}
