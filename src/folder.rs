//! An ordinary folder of music. Songs go by their tags, and by folder and
//! file names where those say nothing. What was read is kept with Vela's own
//! files, so later only new and changed songs are read. The folder itself is
//! never written to.

use crate::catalog::normalize;
use crate::files::{self, Tags};
use crate::index::{Library, TrackRef};
use crate::store::write_atomic;
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

/// Names pictures beside an album go by, best first.
const PICTURES: [&str; 5] = ["cover", "folder", "front", "album", "albumart"];
/// Side of a kept cover, as large as Vela ever draws one.
const SIDE: u32 = 640;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    size: u64,
    changed: i64,
    title: String,
    artists: String,
    album: String,
    album_id: String,
    number: u32,
    seconds: u64,
    /// A cover was kept for its album.
    covered: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    root: PathBuf,
    songs: HashMap<String, Known>,
}

fn seconds(time: std::io::Result<SystemTime>) -> Option<i64> {
    Some(time.ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// `03 - Lost` as 3 and `Lost`. A number that belongs to the title, as in
/// `99 Luftballons`, has no mark after it and stays.
fn numbered(stem: &str) -> (u32, &str) {
    let digits = stem.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = stem.split_at(digits);
    let title = rest.trim_start_matches([' ', '.', '-', '_']);
    let marked = rest[..rest.len() - title.len()].contains(['.', '-', '_']) || number.starts_with('0');
    match number.parse() {
        Ok(number) if digits <= 3 && marked && !title.is_empty() => (number, title),
        _ => (0, stem),
    }
}

/// Discs of one album are often in folders of their own.
fn is_disc(name: &str) -> bool {
    let name = name.to_lowercase();
    let number = ["disc", "disk", "cd"].iter().find_map(|word| name.strip_prefix(word));
    number.is_some_and(|rest| rest.trim().parse::<u32>().is_ok())
}

/// The folder an album is in, by its place in the library.
fn home(relative: &Path) -> &Path {
    let folder = relative.parent().unwrap_or(Path::new(""));
    match folder.file_name() {
        Some(name) if is_disc(&name.to_string_lossy()) => folder.parent().unwrap_or(folder),
        _ => folder,
    }
}

/// Give a song its names: tags first, then the file's name and folders.
fn name(track: &mut TrackRef, tags: &Tags) {
    let depth = track.relative_path.components().count();
    let stem = track.relative_path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (number, mut title) = numbered(&stem);
    let folder = home(&track.relative_path);
    let part = |path: Option<&Path>| {
        path.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned())
    };
    let mut artists = part(folder.parent());
    if let Some((artist, song)) = title.split_once(" - ").filter(|_| artists.is_none()) {
        artists = Some(artist.trim().to_owned());
        title = song.trim();
    }
    track.title = tags.title.clone().unwrap_or_else(|| title.to_owned());
    track.artists = tags
        .artists
        .clone()
        .or_else(|| tags.album_artist.clone())
        .or(artists)
        .unwrap_or_else(|| "Unknown artist".into());
    let album = tags.album.clone().or_else(|| part(Some(folder)).filter(|_| depth > 1));
    track.number = tags.disc.min(99) * 1000 + if tags.number > 0 { tags.number } else { number };

    // Songs of one album share an ID, whoever is on them. A song without an
    // album has its own, for its own picture.
    let owner = match (&album, &tags.album_artist) {
        (None, _) => format!("{}\u{1f}{}", track.artists, track.title),
        (_, Some(artist)) => normalize(artist),
        _ => folder.to_string_lossy().into_owned(),
    };
    track.album = album.unwrap_or_else(|| "Unknown album".into());
    let digest = Sha256::digest(format!("{owner}\u{1f}{}", normalize(&track.album)));
    let digits: String = digest.iter().take(10).map(|byte| format!("{byte:02x}")).collect();
    track.album_id = format!("own-{digits}");
}

/// A picture that lies beside the songs.
fn picture_in(folder: &Path) -> Option<Vec<u8>> {
    let mut found: Vec<(usize, PathBuf)> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter_map(|path| {
            let kind = path.extension()?.to_str()?.to_lowercase();
            let stem = path.file_stem()?.to_str()?.to_lowercase();
            let rank = PICTURES.iter().position(|name| *name == stem)?;
            matches!(kind.as_str(), "jpg" | "jpeg" | "png").then_some((rank, path))
        })
        .collect();
    found.sort();
    std::fs::read(&found.first()?.1).ok()
}

/// Keep a cover at the size Vela needs.
fn keep(picture: &[u8], to: &Path) -> Option<()> {
    let mut image = image::load_from_memory(picture).ok()?;
    if image.width().min(image.height()) > SIDE {
        let scale = f64::from(SIDE) / f64::from(image.width().min(image.height()));
        let side = |length: u32| (f64::from(length) * scale).round() as u32;
        image = image.thumbnail_exact(side(image.width()), side(image.height()));
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.to_rgb8().write_to(&mut bytes, image::ImageFormat::Jpeg).ok()?;
    write_atomic(to, bytes.get_ref()).ok()
}

/// Read a folder. `memory` is what is known from last time, and `covers` is
/// where pictures found in the files are kept.
pub fn read(root: &Path, memory: &Path, covers: &Path, cancel: &AtomicBool, tell: &dyn Fn(&str)) -> Result<Library> {
    let mut library = Library::scan(root, None, None)?;
    library.tracks.retain(|track| files::plays(&track.path));
    if library.tracks.is_empty() {
        bail!("There is no music Vela can play in {}", root.display());
    }
    let mut known: Memory =
        std::fs::read(memory).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    if known.root != library.root {
        known = Memory { root: library.root.clone(), ..Memory::default() };
    }
    let total = library.tracks.len();
    let mut covered: HashSet<String> = HashSet::new();
    let mut looked: HashSet<PathBuf> = HashSet::new();
    let mut songs = HashMap::with_capacity(total);
    let mut fresh = false;
    let mut stopped = false;
    for (at, track) in library.tracks.iter_mut().enumerate() {
        stopped = cancel.load(Relaxed);
        if stopped {
            break;
        }
        let file = std::fs::metadata(&track.path).ok();
        let size = file.as_ref().map_or(0, std::fs::Metadata::len);
        let changed = file.as_ref().and_then(|file| seconds(file.modified())).unwrap_or(0);
        track.added = file.and_then(|file| seconds(file.created())).or(Some(changed)).filter(|at| *at > 0);
        let kept = |id: &str| covers.join(format!("{id}.jpg"));
        let old = known.songs.remove(&track.id).filter(|old| {
            let whole = !old.covered || covered.contains(&old.album_id) || kept(&old.album_id).is_file();
            (old.size, old.changed) == (size, changed) && whole
        });
        let song = if let Some(old) = old {
            track.title.clone_from(&old.title);
            track.artists.clone_from(&old.artists);
            track.album.clone_from(&old.album);
            track.album_id.clone_from(&old.album_id);
            track.number = old.number;
            track.duration_seconds = old.seconds;
            if old.covered {
                covered.insert(old.album_id.clone());
            }
            old
        } else {
            fresh = true;
            if at.is_multiple_of(20) {
                tell(&format!("Reading song {} of {}", crate::widgets::number(at + 1), crate::widgets::number(total)));
            }
            let tags = files::tags(&track.path).unwrap_or_default();
            name(track, &tags);
            track.duration_seconds = tags.seconds;
            if !covered.contains(&track.album_id) {
                let to = kept(&track.album_id);
                let folder = track.path.parent().unwrap_or(root);
                let found = tags.picture.as_deref().and_then(|picture| keep(picture, &to)).or_else(|| {
                    // Loose songs have nothing to do with a picture near them.
                    let album = track.album != "Unknown album" && looked.insert(folder.to_owned());
                    let whole = library.root.join(home(&track.relative_path));
                    let picture = || picture_in(folder).or_else(|| picture_in(&whole));
                    keep(&album.then(picture)??, &to)
                });
                if found.is_some() {
                    covered.insert(track.album_id.clone());
                }
            }
            Known {
                size,
                changed,
                title: track.title.clone(),
                artists: track.artists.clone(),
                album: track.album.clone(),
                album_id: track.album_id.clone(),
                number: track.number,
                seconds: track.duration_seconds,
                covered: covered.contains(&track.album_id),
            }
        };
        songs.insert(track.id.clone(), song);
    }
    // Songs that went away are forgotten, unless the rest was not looked at.
    if stopped {
        songs.extend(known.songs.drain());
    }
    if fresh || !known.songs.is_empty() {
        let bytes = serde_json::to_vec(&Memory { root: library.root.clone(), songs })?;
        if let Err(error) = write_atomic(memory, &bytes) {
            library.warnings.push(format!("{error:#}"));
        }
    }
    if stopped {
        bail!("Stopped reading the folder");
    }
    library.arrange();
    library.import_m3u8_directory(&library.root.join("_playlists"))?;
    Ok(library)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::silence;

    fn load(folder: &Path) -> Library {
        let own = folder.join("own");
        read(&folder.join("Music"), &own.join("songs.json"), &own.join("covers"), &AtomicBool::new(false), &|_| {})
            .unwrap()
    }

    fn song<'a>(library: &'a Library, title: &str) -> &'a TrackRef {
        library.tracks.iter().find(|track| track.title == title).unwrap_or_else(|| panic!("no {title}"))
    }

    #[test]
    fn numbers_leave_names_but_not_titles() {
        assert_eq!(numbered("03 - Lost"), (3, "Lost"));
        assert_eq!(numbered("03 Lost"), (3, "Lost"));
        assert_eq!(numbered("12. Mr. Blue"), (12, "Mr. Blue"));
        for title in ["99 Luftballons", "1979", "Mr. Blue", "2000 Light Years"] {
            assert_eq!(numbered(title), (0, title));
        }
        assert!(is_disc("CD 2") && is_disc("disc1") && !is_disc("Discovery"));
    }

    #[test]
    fn a_plain_folder_becomes_a_library() {
        let folder = tempfile::tempdir().unwrap();
        let music = folder.path().join("Music");
        silence(&music.join("Ada/Harbour/CD1/02 - Zebra.wav"), 4, None);
        silence(&music.join("Ada/Harbour/CD1/01 - Yard.wav"), 3, None);
        silence(&music.join("Ada/Harbour/CD2/03 - Alone.wav"), 3, None);
        silence(&music.join("x/y.wav"), 5, Some(("Myth", "Beach House")));
        silence(&music.join("Bo - Loose.wav"), 2, None);
        image::RgbImage::from_pixel(900, 900, image::Rgb([200, 40, 40])).save(music.join("Ada/Harbour/CD1/Folder.png")).unwrap();
        std::fs::write(music.join("broken.mp3"), b"not music").unwrap();

        let library = load(folder.path());
        assert_eq!(library.tracks.len(), 6);
        let yard = song(&library, "Yard");
        assert_eq!((yard.artists.as_str(), yard.album.as_str(), yard.duration_seconds), ("Ada", "Harbour", 3));
        assert_eq!(yard.album_id, song(&library, "Alone").album_id);
        assert!(yard.added.is_some());
        assert_eq!(song(&library, "Myth").artists, "Beach House");
        assert_eq!(song(&library, "Loose").artists, "Bo");
        assert_eq!(song(&library, "broken").artists, "Unknown artist");
        // Albums play in their own order, not the alphabet's.
        let shelf = crate::shelf::Shelf::new(&library);
        let album = shelf.albums.iter().find(|album| album.name == "Harbour").unwrap();
        let titles: Vec<&str> = album.tracks.iter().map(|track| library.tracks[*track].title.as_str()).collect();
        assert_eq!(titles, ["Yard", "Zebra", "Alone"]);
        let cover = folder.path().join("own/covers").join(format!("{}.jpg", album.cover));
        assert_eq!(image::open(&cover).unwrap().width(), SIDE);

        // Next time only what changed is read, and a lost cover comes back.
        let memory = folder.path().join("own/songs.json");
        let text = std::fs::read_to_string(&memory).unwrap().replace("Zebra\"", "Remembered\"");
        std::fs::write(&memory, text).unwrap();
        silence(&music.join("x/y.wav"), 9, Some(("Myth", "Beach House")));
        silence(&music.join("x/new.wav"), 1, Some(("New", "Cy")));
        std::fs::remove_file(music.join("broken.mp3")).unwrap();
        let again = load(folder.path());
        assert_eq!(again.tracks.len(), 6);
        assert_eq!(song(&again, "Remembered").number, 2);
        assert_eq!(song(&again, "Myth").duration_seconds, 9);
        std::fs::remove_file(&cover).unwrap();
        load(folder.path());
        assert!(cover.is_file());
    }

    #[test]
    fn what_a_mac_leaves_beside_a_song_is_not_a_song() {
        let folder = tempfile::tempdir().unwrap();
        let music = folder.path().join("Music");
        silence(&music.join("Ada/Harbour/01 - Yard.wav"), 3, None);
        std::fs::write(music.join("Ada/Harbour/._01 - Yard.wav"), [0, 5, 0x16, 7]).unwrap();
        assert_eq!(load(folder.path()).tracks.len(), 1);
    }

    #[test]
    fn a_folder_without_music_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let read = |name: &str| {
            read(&folder.path().join(name), Path::new("-"), Path::new("-"), &AtomicBool::new(false), &|_| {}).unwrap_err()
        };
        std::fs::create_dir_all(folder.path().join("empty")).unwrap();
        assert!(read("empty").to_string().contains("no music"));
        assert!(read("gone").to_string().contains("does not exist"));
    }
}
