//! Folder pages, and playlists made from folders.

use super::pages::Card;
use super::*;
use crate::folders::{Folder, path_of};

impl VelaApp {
    pub(super) fn folder_songs(&self, path: &str) -> Vec<usize> {
        let folders = &self.shelf.folders;
        folders.find(path).map(|folder| folders.songs(folder).collect()).unwrap_or_default()
    }

    pub(super) fn folder_card(&self, folder: &Folder) -> Card {
        // Enough songs to find four covers among, however large it is.
        let some: Vec<usize> = self.shelf.folders.songs(folder).take(200).collect();
        Card {
            page: Page::Folder(folder.path.clone()),
            title: folder.name.clone(),
            detail: widgets::count(folder.total, "song"),
            covers: self.covers_of(&some),
            round: false,
        }
    }

    /// The folders right in this one, above its own songs.
    pub(super) fn draw_folders(&mut self, ui: &mut Ui, path: &str, palette: &Palette) {
        let filter = normalize(&self.list.filter);
        let folders = &self.shelf.folders;
        let Some(folder) = folders.find(path) else { return };
        let inside: Vec<Folder> = folders.inside(folder).filter(|folder| normalize(&folder.name).contains(&filter)).cloned().collect();
        let songs = !folder.songs.is_empty();
        if inside.is_empty() {
            return;
        }
        if self.section_action(ui, "Folders", "Make playlists", "Make a playlist from each folder in here", palette) {
            self.act(Action::PlaylistsFromFolders(path.to_owned()));
        }
        self.draw_wall(ui, inside.len(), palette, |app, at| app.folder_card(&inside[at]));
        if songs {
            self.section_title(ui, "Songs", palette);
        }
    }

    /// One playlist for each folder in this one, with everything inside it.
    /// Names that are taken stay as they are.
    pub(super) fn playlists_from_folders(&mut self, path: &str) {
        let folders = &self.shelf.folders;
        let Some(folder) = folders.find(path) else { return };
        let taken: HashSet<String> = self.playlists.iter().map(|playlist| normalize(&playlist.name)).collect();
        let fresh: Vec<(String, Vec<usize>)> = folders
            .inside(folder)
            .filter(|folder| !taken.contains(&normalize(&folder.name)))
            .map(|folder| (folder.name.clone(), folders.songs(folder).collect()))
            .collect();
        let held = folders.inside(folder).len() - fresh.len();
        if fresh.is_empty() {
            self.toast("These folders have playlists already");
            return;
        }
        self.prepare_undo();
        for (name, songs) in &fresh {
            let entries = self.new_entries(songs);
            self.store.create(name, None, entries);
        }
        self.save_store();
        self.refresh_playlists();
        let mut text = format!("Made {}", widgets::count(fresh.len(), "playlist"));
        if held > 0 {
            text.push_str(&format!(" ({held} already there)"));
        }
        self.offer_undo(text);
    }

    /// A folder from the desktop. One that is in the library already is
    /// offered as a playlist, and any other becomes the library.
    pub(super) fn take_folder(&mut self, folder: PathBuf) {
        let place = folder.canonicalize().ok().and_then(|real| real.strip_prefix(&self.library.root).ok().map(path_of));
        match place.filter(|path| !path.is_empty() && self.shelf.folders.find(path).is_some()) {
            Some(path) => {
                let page = Page::Folder(path);
                self.act(Action::NewPlaylist(self.tracks_of(&page), self.page_name(&page)));
                self.act(Action::Open(page));
            }
            None => self.choose_music(folder),
        }
    }

    /// The folder a song's file is in, when that is in the library.
    pub(super) fn folder_of(&self, track: usize) -> Option<Page> {
        let path = path_of(self.library.tracks[track].relative_path.parent()?);
        self.shelf.folders.find(&path).map(|folder| Page::Folder(folder.path.clone()))
    }

    /// Open the list that is playing, at the song that plays.
    pub(super) fn show_playing(&mut self) {
        let Some(track) = self.current() else { return };
        let from = Page::parse(&self.origin.key).filter(|page| self.tracks_of(page).contains(&track));
        let page = match from {
            // Its songs may be further inside.
            Some(Page::Folder(_)) => self.folder_of(track),
            Some(page) => Some(page),
            None => self.shelf.album_of[track].map(|album| Page::Album(self.shelf.albums[album].key.clone())),
        };
        let Some(page) = page else {
            self.toast("This song is in no list here");
            return;
        };
        self.open(page);
        self.list.filter.clear();
        self.find_playing = true;
    }
}

/// Where a folder is, for the line below its name.
pub(super) fn place(path: &str) -> &str {
    crate::folders::above(path).filter(|above| !above.is_empty()).unwrap_or("Music folder")
}
