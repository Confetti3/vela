//! The library as the folders its files are in.

use crate::catalog::normalize;
use crate::index::Library;
use std::collections::HashMap;
use std::path::{Component, Path};

#[derive(Debug, Clone, Default)]
pub struct Folder {
    /// Its place in the music folder with `/` between names, empty for the
    /// music folder itself.
    pub path: String,
    pub name: String,
    /// Songs right in it, by file name.
    pub songs: Vec<usize>,
    /// Folders right in it, by name.
    pub inside: Vec<usize>,
    /// Songs in it and everything inside.
    pub total: usize,
    /// When the newest of those was added.
    pub added: i64,
}

/// Every folder with music somewhere in it. The music folder comes first.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    list: Vec<Folder>,
    paths: HashMap<String, usize>,
}

/// The names on the way to a file or folder, the last one included.
fn names(path: &Path) -> impl Iterator<Item = String> {
    path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    })
}

/// A place in the music folder the way `Folder::path` has it.
pub fn path_of(relative: &Path) -> String {
    names(relative).collect::<Vec<_>>().join("/")
}

/// The folder a folder is in. The music folder is in none that Vela shows.
pub fn above(path: &str) -> Option<&str> {
    (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |(above, _)| above))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Number(u64),
    Text(String),
}

/// Sorts `Disc 2` before `Disc 10`.
fn natural(name: &str) -> Vec<Piece> {
    let name = normalize(name);
    let mut pieces = Vec::new();
    let mut rest = name.as_str();
    while let Some(first) = rest.chars().next() {
        let digits = first.is_ascii_digit();
        let end = rest.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        pieces.push(match piece.parse() {
            Ok(number) if digits => Piece::Number(number),
            _ => Piece::Text(piece.to_owned()),
        });
        rest = after;
    }
    pieces
}

impl Folders {
    pub fn new(library: &Library) -> Self {
        let mut folders = Self::default();
        for (index, track) in library.tracks.iter().enumerate() {
            // A file from elsewhere has no place in the music folder.
            if !track.here() || track.relative_path.as_os_str().is_empty() {
                continue;
            }
            let added = track.added.unwrap_or(0);
            let mut at = folders.reach(None, String::new());
            folders.list[at].count(added);
            for name in names(track.relative_path.parent().unwrap_or(Path::new(""))) {
                at = folders.reach(Some(at), name);
                folders.list[at].count(added);
            }
            folders.list[at].songs.push(index);
        }
        let order: Vec<Vec<Piece>> = folders.list.iter().map(|folder| natural(&folder.name)).collect();
        for folder in &mut folders.list {
            folder.inside.sort_by(|a, b| order[*a].cmp(&order[*b]));
            folder.songs.sort_by_cached_key(|song| {
                natural(&library.tracks[*song].relative_path.file_name().unwrap_or_default().to_string_lossy())
            });
        }
        folders
    }

    /// The folder of this name in another, made when it is new.
    fn reach(&mut self, parent: Option<usize>, name: String) -> usize {
        let path = match parent.map(|parent| self.list[parent].path.as_str()) {
            None | Some("") => name.clone(),
            Some(above) => format!("{above}/{name}"),
        };
        if let Some(at) = self.paths.get(&path) {
            return *at;
        }
        let at = self.list.len();
        self.paths.insert(path.clone(), at);
        self.list.push(Folder { path, name, ..Folder::default() });
        if let Some(parent) = parent {
            self.list[parent].inside.push(at);
        }
        at
    }

    pub fn find(&self, path: &str) -> Option<&Folder> {
        self.paths.get(path).map(|at| &self.list[*at])
    }

    /// The folders right in this one.
    pub fn inside<'a>(&'a self, folder: &'a Folder) -> impl ExactSizeIterator<Item = &'a Folder> {
        folder.inside.iter().map(|at| &self.list[*at])
    }

    /// Every folder but the music folder itself.
    pub fn all(&self) -> impl Iterator<Item = &Folder> {
        self.list.iter().skip(1)
    }

    /// Songs of a folder and of those inside it, in order.
    pub fn songs<'a>(&'a self, folder: &'a Folder) -> impl Iterator<Item = usize> + 'a {
        let mut next = vec![folder];
        std::iter::from_fn(move || {
            let folder = next.pop()?;
            next.extend(folder.inside.iter().rev().map(|at| &self.list[*at]));
            Some(folder.songs.iter().copied())
        })
        .flatten()
    }
}

impl Folder {
    fn count(&mut self, added: i64) {
        self.total += 1;
        self.added = self.added.max(added);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{KeptOut, TrackRef};

    fn library(files: &[&str]) -> Library {
        let track = |file: &&str| TrackRef {
            path: file.into(),
            relative_path: file.into(),
            title: (*file).into(),
            ..TrackRef::default()
        };
        Library { tracks: files.iter().map(track).collect(), ..Library::default() }
    }

    #[test]
    fn folders_hold_what_is_inside_them_in_the_order_people_count() {
        let mut library = library(&["Fest/2010/10 b.mp3", "Fest/2010/2 a.mp3", "Fest/2009/CD 10/x.mp3", "Fest/2009/CD 2/y.mp3", "loose.mp3", "Gone/z.mp3"]);
        library.tracks[5].kept_out = Some(KeptOut::Hidden);
        let folders = Folders::new(&library);
        let root = folders.find("").unwrap();
        assert_eq!((root.total, root.songs.as_slice()), (5, &[4][..]));
        assert_eq!(folders.songs(root).collect::<Vec<_>>(), [4, 3, 2, 1, 0]);
        let fest = folders.find("Fest").unwrap();
        assert_eq!(folders.inside(fest).map(|folder| folder.name.as_str()).collect::<Vec<_>>(), ["2009", "2010"]);
        let year = folders.find("Fest/2009").unwrap();
        assert_eq!(folders.inside(year).map(|folder| folder.name.as_str()).collect::<Vec<_>>(), ["CD 2", "CD 10"]);
        assert_eq!((folders.all().count(), folders.find("Gone").is_none()), (5, true));
        assert_eq!((above("Fest/2009"), above("Fest"), above("")), (Some("Fest"), Some(""), None));
        assert!(Folders::new(&Library::default()).find("").is_none());
    }
}
