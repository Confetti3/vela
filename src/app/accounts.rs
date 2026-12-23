//! The listener's YouTube account: signing in through their own browser, and
//! keeping what it said no longer than Google allows.

use super::harbour::{News, progress, step};
use super::preferences::heading;
use super::*;
use crate::google::{self, Client, YouTube};
use crate::icons::Icon;
use crate::import::Account;
use crate::system::open_link;
use crate::wanted::Song;
use std::sync::Arc;

/// Stands for a song whose details had to go.
pub(super) const FORGOTTEN: &str = "A song from YouTube";

#[derive(Default)]
pub(super) struct Accounts {
    youtube: Option<Arc<YouTube>>,
}

impl VelaApp {
    /// Pick up a saved account.
    pub(super) fn resume_accounts(&mut self) {
        self.harbour.accounts.youtube = YouTube::resume(&self.paths.youtube_login()).map(Arc::new);
        // Imports from before this was written down carry the date they were
        // added to a playlist, which only the account knows.
        let synced = self.wanted.synced_at;
        for song in self.wanted.songs.iter_mut().filter(|song| song.read.is_none()) {
            if song.id.is_empty() && !song.video.is_empty() && song.added.is_some() {
                song.read = synced;
            }
        }
        self.renew_details();
    }

    /// Details from Google's interface are read again before they are 30 days
    /// old, or else forgotten. The videos themselves stay in the playlists.
    fn renew_details(&mut self) {
        let now = dates::now();
        let old = |song: &&Song| song.read.is_some_and(|read| now - read > google::RENEW);
        let videos: Vec<String> = self.wanted.songs.iter().filter(old).map(|song| song.video.clone()).collect();
        if videos.is_empty() {
            return;
        }
        let Some(account) = self.harbour.accounts.youtube.clone() else {
            self.take_details(&[]);
            return;
        };
        self.start("Looking at your YouTube songs again", move |_, cancel| {
            let songs = account.renew(&videos, cancel).unwrap_or_else(|error| {
                eprintln!("Vela accounts: {error:#}");
                Vec::new()
            });
            Ok(News::Renewed(songs))
        });
    }

    /// Put new details in place and forget those that are too old.
    pub(super) fn take_details(&mut self, fresh: &[Song]) {
        let now = dates::now();
        let fresh: HashMap<&str, &Song> = fresh.iter().map(|song| (song.video.as_str(), song)).collect();
        let mut changed = false;
        for song in &mut self.wanted.songs {
            let Some(read) = song.read else { continue };
            if let Some(new) = fresh.get(song.video.as_str()) {
                *song = Song { added: song.added, id: song.id.clone(), ..(*new).clone() };
            } else if now - read > google::FORGET && !song.title.is_empty() && song.title != FORGOTTEN {
                let kept = Song { video: song.video.clone(), id: song.id.clone(), added: song.added, ..Song::default() };
                *song = Song { title: FORGOTTEN.into(), album_id: song.album_id.clone(), read: Some(read), ..kept };
            } else {
                continue;
            }
            changed = true;
            let song = song.clone();
            if let Some(track) = self.ids.get(&song.key()).filter(|track| self.library.tracks[**track].missing()) {
                self.library.tracks[*track] = song.as_track();
                self.artwork.offer(&song.album_id, &song.cover);
            }
        }
        if changed {
            self.save_wanted();
            self.reindex();
        }
    }

    // ---- YouTube ---------------------------------------------------------

    pub(super) fn youtube_sign_in(&mut self, client: Client) {
        let file = self.paths.youtube_login();
        self.start("Finish signing in with your browser", move |_, cancel| {
            Ok(News::YouTube(Arc::new(YouTube::sign_in(client, &file, cancel, open_link)?)))
        });
    }

    /// Sign in with the client Vela came with, or ask for the file of one.
    pub(super) fn open_youtube(&mut self) {
        if let Some(client) = Client::built_in() {
            self.youtube_sign_in(client);
            return;
        }
        let file = self.paths.youtube_login();
        self.start("Choose the file from Google", move |news, cancel| {
            let dialog = rfd::FileDialog::new().set_title("The file from Google").add_filter("Client file", &["json"]);
            let Some(path) = dialog.pick_file() else { return Ok(News::Nothing) };
            let client = Client::read(&path)?;
            progress(news, "Finish signing in with your browser");
            Ok(News::YouTube(Arc::new(YouTube::sign_in(client, &file, cancel, open_link)?)))
        });
    }

    pub(super) fn youtube_signed_in(&mut self, account: Arc<YouTube>) {
        self.harbour.accounts.youtube = Some(account);
        self.play_from_tube(true);
        self.read_youtube();
    }

    pub(super) fn read_youtube(&mut self) {
        let Some(account) = self.harbour.accounts.youtube.clone() else { return };
        self.start("Looking at your playlists", move |_, cancel| Ok(News::Lists(account.lists(cancel)?, Some(account))));
    }

    /// Forget the account. Imported playlists stay.
    pub(super) fn leave_youtube(&mut self) {
        if let Some(account) = self.harbour.accounts.youtube.take() {
            account.sign_out();
        }
    }

    pub(super) fn play_from_tube(&mut self, on: bool) {
        self.wanted.tube = on;
        self.save_wanted();
        self.refresh_sources();
    }

    pub(super) fn draw_youtube(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "YouTube", palette);
        if self.harbour.accounts.youtube.is_some() {
            let detail = "Bring your playlists and liked music up to date";
            if step(ui, None, "You are signed in", detail, Some((Icon::Download, "Choose playlists")), palette) {
                self.act(Action::ReadYouTube);
            }
            if step(ui, None, "Sign out", "Playlists stay. Google wants their song names forgotten after 30 days", Some((Icon::X, "Sign out")), palette) {
                self.act(Action::LeaveYouTube);
            }
        } else if Client::built_in().is_some() {
            let detail = "Brings your playlists and liked music. Google's page opens in your browser";
            if step(ui, None, "Sign in to YouTube", detail, Some((Icon::ExternalLink, "Sign in")), palette) {
                self.act(Action::OpenYouTube);
            }
        } else {
            let first = "In a free project of your own at Google";
            if step(ui, Some(1), "Turn on the YouTube Data API, once", first, Some((Icon::ExternalLink, "Open Google Cloud")), palette) {
                self.act(Action::Link(google::LIBRARY_PAGE.into()));
            }
            let second = "Choose “Desktop app”, then download its JSON file";
            if step(ui, Some(2), "Create a client for Vela", second, Some((Icon::ExternalLink, "Open clients")), palette) {
                self.act(Action::Link(google::CLIENTS_PAGE.into()));
            }
            let third = "Then sign in with your browser. You can also drop the file here";
            if step(ui, Some(3), "Choose that file", third, Some((Icon::Folder, "Choose and sign in")), palette) {
                self.act(Action::OpenYouTube);
            }
        }
        self.draw_link_field(ui, palette);
        self.tube_toggle(ui, palette);
    }

    pub(super) fn tube_toggle(&mut self, ui: &mut Ui, palette: &Palette) {
        let mut on = self.wanted.tube;
        let detail = "Songs you have no file for then show in your playlists and play";
        if widgets::toggle(ui, &mut on, "Play missing songs from YouTube", detail, palette) {
            self.act(Action::PlayFromTube(on));
        }
    }
}
