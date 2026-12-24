//! Songs kept out of the lists and the queue: those the listener hides, and
//! files with no music in them that Vela can read.

use super::*;
use crate::icons::Icon;
use menus::item;

/// Broken files are often found many at a time, so the lists wait this long
/// before they are rebuilt.
const SETTLE: Duration = Duration::from_secs(1);

impl VelaApp {
    /// Leave out a song when this error says there is nothing in its file to
    /// play. The lists follow a little later. Returns whether it is out.
    pub(super) fn leave_out(&mut self, track: usize, error: &anyhow::Error) -> bool {
        let out = crate::player::unreadable(error) && self.source(track) == Some(online::Source::File);
        if out {
            self.library.tracks[track].kept_out = Some(KeptOut::Unreadable);
            self.stale_since.get_or_insert_with(Instant::now);
        }
        out
    }

    /// Songs with files that cannot be read may play from somewhere else.
    pub(super) fn retry_unreadable(&mut self) {
        for track in &mut self.library.tracks {
            if track.kept_out == Some(KeptOut::Unreadable) {
                track.kept_out = None;
                self.stale_since.get_or_insert_with(Instant::now);
            }
        }
    }

    pub(super) fn settle_lists(&mut self, ctx: &egui::Context) {
        let Some(since) = self.stale_since else { return };
        if since.elapsed() < SETTLE {
            ctx.request_repaint_after(SETTLE);
            return;
        }
        self.stale_since = None;
        self.reindex();
        let unreadable = |track: &&TrackRef| track.kept_out == Some(KeptOut::Unreadable);
        let broken = self.library.tracks.iter().filter(unreadable).count();
        // It is news once, not at every start.
        if self.durations.is_none() && broken != self.settings.unreadable {
            if broken > self.settings.unreadable {
                self.toast(format!("Left out {} Vela cannot read. Settings lists them", widgets::count(broken, "file")));
            }
            self.settings.unreadable = broken;
            self.persist();
        }
    }

    /// Hide songs everywhere, or let songs that were kept out back in. A file
    /// that could not be read is tried again.
    pub(super) fn hide(&mut self, tracks: &[usize], hide: bool) {
        for track in tracks {
            let song = &mut self.library.tracks[*track];
            song.kept_out = hide.then_some(KeptOut::Hidden);
            if hide {
                self.settings.hidden.insert(song.id.clone());
            } else {
                self.settings.hidden.remove(&song.id);
            }
        }
        if hide {
            self.drop_from_queue(&tracks.iter().copied().collect());
        }
        self.list.selected.clear();
        self.reindex();
        self.persist();
        let what = self.describe_tracks(tracks);
        if hide {
            self.toast_with(format!("Hidden: {what}"), Some(Action::Hide(tracks.to_vec(), false)));
        } else {
            self.toast(format!("Shown again: {what}"));
        }
    }

    /// Every song that is kept out, the hidden ones first.
    pub(super) fn kept_out(&self) -> Vec<usize> {
        let of = |why| {
            let tracks = self.library.tracks.iter().enumerate();
            tracks.filter(move |(_, track)| track.kept_out == Some(why)).map(|(index, _)| index)
        };
        of(KeptOut::Hidden).chain(of(KeptOut::Unreadable)).collect()
    }

    /// How many of these songs are out for which reason.
    pub(super) fn kept_out_detail(&self, tracks: &[usize]) -> String {
        let hidden = tracks.iter().filter(|track| self.library.tracks[**track].kept_out == Some(KeptOut::Hidden)).count();
        let broken = tracks.len() - hidden;
        let hid = format!("{} you hid", widgets::count(hidden, "song"));
        let unread = format!("{} Vela cannot read", widgets::count(broken, "file"));
        match (hidden, broken) {
            (_, 0) => hid,
            (0, _) => unread,
            _ => format!("{hid}, {unread}"),
        }
    }

    /// Menu for songs that are kept out.
    pub(super) fn kept_out_menu(&mut self, ui: &mut Ui, tracks: &[usize], palette: &Palette) {
        if item(ui, Icon::History, "Show again", palette) {
            self.act(Action::Hide(tracks.to_vec(), false));
        }
        if item(ui, Icon::Copy, "Copy title and artist", palette) {
            self.act(Action::Copy(self.songs_as_text(tracks)));
        }
        if let [track] = tracks
            && !self.missing(*track)
            && item(ui, Icon::Folder, &format!("Show in {}", crate::system::FILES), palette)
        {
            self.act(Action::Reveal(*track));
        }
    }
}
