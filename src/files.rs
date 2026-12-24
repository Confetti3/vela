//! Files that fill gaps: music found through a CSV or in a folder, matched to
//! the songs an import could not find. Files are only read, never moved.

use crate::import::{self, Line};
use crate::index::{TrackRef, is_audio, metadata_from_path};
use crate::wanted::{Found, Matcher, Song};
use anyhow::{Context, Result, bail};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey, StandardVisualKey};
use symphonia::core::probe::Hint;
use walkdir::WalkDir;

/// Extensions offered when choosing one file by hand.
pub const PLAYABLE: &[&str] = &["mp3", "flac", "m4a", "ogg", "wav", "aac"];

/// A missing song and the file that is it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub key: String,
    pub path: PathBuf,
    pub seconds: u64,
}

/// What a search through files came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Haul {
    pub links: Vec<Link>,
    /// Files looked at.
    pub files: usize,
    /// Songs whose only file has another length: a live take or an edit.
    pub similar: usize,
    /// Rows of a CSV whose file is not where the row says.
    pub gone: usize,
}

pub(crate) fn plays(path: &Path) -> bool {
    is_audio(path) && !path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("opus"))
}

/// What a file says about itself.
#[derive(Default)]
pub(crate) struct Tags {
    pub title: Option<String>,
    pub artists: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub disc: u32,
    pub number: u32,
    pub seconds: u64,
    pub picture: Option<Box<[u8]>>,
}

impl Tags {
    fn take(&mut self, tags: &MetadataRevision) {
        for tag in tags.tags() {
            // Several values, and padding, both come as zero bytes.
            let value = tag.value.to_string();
            let values: Vec<&str> = value.split('\0').map(str::trim).filter(|part| !part.is_empty()).collect();
            if values.is_empty() {
                continue;
            }
            let value = values.join("; ");
            // Numbers can come as `3/12`.
            let digits = value.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default();
            let number = digits.parse().unwrap_or(0);
            match tag.std_key {
                Some(StandardTagKey::TrackTitle) => self.title = Some(value),
                Some(StandardTagKey::Artist) => self.artists = Some(value),
                Some(StandardTagKey::Album) => self.album = Some(value),
                Some(StandardTagKey::AlbumArtist) => self.album_artist = Some(value),
                Some(StandardTagKey::DiscNumber) => self.disc = number,
                Some(StandardTagKey::TrackNumber) => self.number = number,
                _ => {}
            }
        }
        let pictures = tags.visuals();
        let front = pictures.iter().find(|picture| picture.usage == Some(StandardVisualKey::FrontCover));
        if let Some(picture) = front.or(pictures.first()) {
            self.picture = Some(picture.data.clone());
        }
    }
}

/// Read a file's tags and length. A damaged header gives empty tags, as the
/// name can still tell what the file is.
pub(crate) fn tags(path: &Path) -> Option<Tags> {
    let mut out = Tags::default();
    let mut hint = Hint::new();
    if let Some(kind) = path.extension().and_then(|kind| kind.to_str()) {
        hint.with_extension(kind);
    }
    let stream = MediaSourceStream::new(Box::new(File::open(path).ok()?), Default::default());
    let options = FormatOptions::default();
    let Ok(mut probed) =
        symphonia::default::get_probe().format(&hint, stream, &options, &MetadataOptions::default())
    else {
        return Some(out);
    };
    if let Some(tags) = probed.metadata.get().as_ref().and_then(|log| log.current()) {
        out.take(tags);
    }
    if let Some(tags) = probed.format.metadata().current() {
        out.take(tags);
    }
    if let Some(sound) = probed.format.default_track()
        && let (Some(base), Some(frames)) = (sound.codec_params.time_base, sound.codec_params.n_frames)
    {
        out.seconds = base.calc_time(frames).seconds;
    }
    Some(out)
}

/// What a file says it is: its tags, or else its folders and name.
pub(crate) fn describe(path: &Path) -> Option<TrackRef> {
    let (title, artists, album) = metadata_from_path(path);
    let tags = tags(path)?;
    Some(TrackRef {
        path: path.to_owned(),
        title: tags.title.unwrap_or(title),
        artists: tags.artists.unwrap_or(artists),
        album: tags.album.unwrap_or(album),
        duration_seconds: tags.seconds,
        ..TrackRef::default()
    })
}

/// Every song file in a folder and those inside it.
pub fn in_folder(folder: &Path, cancel: &AtomicBool, tell: &dyn Fn(&str)) -> Result<Vec<TrackRef>> {
    let mut out = Vec::new();
    for entry in WalkDir::new(folder).follow_links(false).into_iter().filter_map(Result::ok) {
        if cancel.load(Relaxed) {
            bail!("stopped looking");
        }
        if entry.file_type().is_file() && plays(entry.path()) {
            out.extend(describe(entry.path()));
            if out.len().is_multiple_of(50) {
                tell(&format!("Read {} files", crate::widgets::number(out.len())));
            }
        }
    }
    if out.is_empty() {
        bail!("no music files in {}", folder.display());
    }
    Ok(out)
}

/// A path as other programs write it, such as the `file://localhost/D:/A%20B`
/// of an iTunes library.
pub(crate) fn plain_path(text: &str) -> PathBuf {
    let text = text.trim().trim_matches('"');
    let Some(address) = text.strip_prefix("file://") else {
        return PathBuf::from(text);
    };
    let address = address.strip_prefix("localhost").unwrap_or(address);
    let mut bytes = Vec::new();
    let mut rest = address.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let code = (byte == b'%')
            .then(|| after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok()))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(code.unwrap_or(byte));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    let path = String::from_utf8_lossy(&bytes).into_owned();
    // `/D:/Music` on Windows starts with a drive, not a root.
    let drive = path.as_bytes().get(2) == Some(&b':');
    PathBuf::from(if drive { &path[1..] } else { &path })
}

/// Files a CSV points at, and how many of its rows point nowhere. Needs a
/// path column; title and artist are used where the CSV has them. Paths may
/// be relative to the CSV or to the library.
pub fn in_csv(path: &Path, library: &Path, cancel: &AtomicBool) -> Result<(Vec<TrackRef>, usize)> {
    let bytes = import::load(path)?;
    let table = import::table(&bytes)?;
    let lines: Vec<Line> = if table.has_file {
        table.lines
    } else {
        // A bare list of paths, such as `dir /s /b` makes, has no header.
        let text = String::from_utf8_lossy(&bytes);
        let lines = text.lines().map(|line| line.trim().trim_matches('"').to_owned());
        lines
            .filter(|line| plays(Path::new(line)))
            .map(|file| Line { file, ..Line::default() })
            .collect()
    };
    if lines.is_empty() {
        bail!("this list needs a column with file paths, called Path, File or Location");
    }
    let bases = [path.parent().unwrap_or(Path::new("")), library];
    let (mut out, mut gone) = (Vec::new(), 0);
    for line in lines.into_iter().filter(|line| !line.file.trim().is_empty()) {
        if cancel.load(Relaxed) {
            bail!("stopped looking");
        }
        let named = plain_path(&line.file);
        let file = bases.iter().map(|base| base.join(&named)).find(|file| file.is_file());
        let Some(file) = file.filter(|file| plays(file)) else {
            gone += 1;
            continue;
        };
        if line.song.title.is_empty() || line.song.artists.is_empty() {
            out.extend(describe(&file));
        } else {
            out.push(TrackRef { path: file, ..line.song.as_track() });
        }
    }
    Ok((out, gone))
}

/// Pair missing songs with files. A file whose length is unknown is measured
/// before it is believed.
pub fn pair(songs: &[Song], files: &[TrackRef], gone: usize) -> Haul {
    let matcher = Matcher::new(files);
    let mut haul = Haul { files: files.len(), gone, ..Haul::default() };
    for song in songs {
        let at = match matcher.find(song) {
            Found::Owned(at) => at,
            Found::Similar(_) => {
                haul.similar += 1;
                continue;
            }
            Found::Missing => continue,
        };
        let path = files[at].path.clone();
        let seconds = match files[at].duration_seconds {
            0 => length(&path),
            known => known,
        };
        haul.links.push(Link { key: song.key(), path, seconds });
    }
    haul
}

/// Length in seconds, 0 when the file does not tell.
pub fn length(path: &Path) -> u64 {
    crate::player::length(path).unwrap_or(0)
}

/// Check a file chosen by hand: it has to be one Vela can play.
pub fn check(path: &Path) -> Result<()> {
    crate::player::open_decoder(path).map(|_| ()).context("Vela cannot play this file")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A silent WAV file of the given length, with tags when named.
    pub(crate) fn silence(path: &Path, seconds: u32, tags: Option<(&str, &str)>) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut info = Vec::new();
        if let Some((title, artist)) = tags {
            info.extend(b"INFO");
            for (id, text) in [(b"INAM", title), (b"IART", artist)] {
                let mut text = text.as_bytes().to_vec();
                text.resize((text.len() + 2) & !1, 0);
                info.extend(id);
                info.extend((text.len() as u32).to_le_bytes());
                info.extend(text);
            }
        }
        let data = 8000 * seconds;
        let list = if info.is_empty() { 0 } else { info.len() as u32 + 8 };
        let mut out = b"RIFF".to_vec();
        out.extend((36 + list + data).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend([1, 0, 1, 0]);
        out.extend(8000u32.to_le_bytes());
        out.extend(8000u32.to_le_bytes());
        out.extend([1, 0, 8, 0]);
        if !info.is_empty() {
            out.extend(b"LIST");
            out.extend((info.len() as u32).to_le_bytes());
            out.extend(info);
        }
        out.extend(b"data");
        out.extend(data.to_le_bytes());
        out.resize(out.len() + data as usize, 128);
        std::fs::write(path, out).unwrap();
    }

    fn song(title: &str, artists: &str, seconds: u64) -> Song {
        Song { title: title.into(), artists: artists.into(), seconds, ..Song::default() }
    }

    #[test]
    fn a_folder_is_matched_by_tags_and_by_names() {
        let folder = tempfile::tempdir().unwrap();
        silence(&folder.path().join("a/x1.wav"), 20, Some(("Myth", "Beach House")));
        silence(&folder.path().join("Ada/First/03 - Lost.wav"), 5, None);
        silence(&folder.path().join("b/live.wav"), 60, Some(("Creep", "Radiohead")));
        std::fs::write(folder.path().join("cover.jpg"), b"no music").unwrap();
        let files = in_folder(folder.path(), &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!(files.len(), 3);
        let wanted = [song("Myth", "Beach House", 22), song("Lost", "Ada", 0), song("Creep", "Radiohead", 20), song("None", "Ada", 0)];
        let haul = pair(&wanted, &files, 0);
        assert_eq!((haul.links.len(), haul.files, haul.similar), (2, 3, 1));
        assert!(haul.links[0].path.ends_with("a/x1.wav"));
        assert_eq!(haul.links[0].seconds, 20);
        assert!(haul.links[1].path.ends_with("Ada/First/03 - Lost.wav"));
    }

    #[test]
    fn a_csv_of_files_finds_them_by_any_kind_of_path() {
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("library");
        silence(&library.join("One Two.wav"), 3, None);
        silence(&folder.path().join("near.wav"), 3, Some(("Near", "Bo")));
        let address = format!("file://localhost/{}", library.join("One Two.wav").display()).replace('\\', "/").replace(' ', "%20");
        let list = folder.path().join("files.csv");
        let rows = format!(
            "Name,Artist,Album,Location\nFar,Ada,X,{address}\n,,,near.wav\nInside,Cy,,One Two.wav\nLost,Di,,nowhere.wav\n"
        );
        std::fs::write(&list, rows).unwrap();
        let (files, gone) = in_csv(&list, &library, &AtomicBool::new(false)).unwrap();
        let names: Vec<_> = files.iter().map(|file| (file.title.as_str(), file.artists.as_str())).collect();
        assert_eq!((names, gone), (vec![("Far", "Ada"), ("Near", "Bo"), ("Inside", "Cy")], 1));
        assert!(files.iter().all(|file| file.path.is_file()));

        // A list of paths with no header at all.
        std::fs::write(&list, format!("\"{}\"\r\nnear.wav\r\n", library.join("One Two.wav").display())).unwrap();
        assert_eq!(in_csv(&list, &library, &AtomicBool::new(false)).unwrap().0.len(), 2);
        std::fs::write(&list, "Title,Artist\nA,B\n").unwrap();
        let error = in_csv(&list, &library, &AtomicBool::new(false)).unwrap_err();
        assert!(error.to_string().contains("column with file paths"));
    }
}
