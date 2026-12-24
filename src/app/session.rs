//! What outlives a restart, and the log of what was played.

use super::*;

impl VelaApp {
    /// Save soon; many changes in a row become one write.
    pub(super) fn persist(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    pub(super) fn save_now(&mut self) {
        self.dirty_since = None;
        self.keep_songs();
        self.capture_session();
        if let Err(error) = self.settings.save_to(&self.paths.settings) {
            eprintln!("Vela settings: {error:#}");
        }
    }

    pub(super) fn save_store(&mut self) {
        self.keep_songs();
        if let Err(error) = self.store.save(&self.paths.playlists()) {
            self.toast(format!("Could not save playlists: {error:#}"));
        }
    }

    pub(super) fn capture_session(&mut self) {
        // Without a library the queue is empty, and the last one still counts.
        if self.waiting.is_some() {
            return;
        }
        let session = &mut self.settings.session;
        session.tracks = self
            .queue
            .tracks()
            .iter()
            .map(|track| self.library.tracks[*track].id.clone())
            .collect();
        session.position = self.queue.position();
        session.seconds = self
            .resume_at
            .unwrap_or_else(|| self.player.position().as_secs_f32());
        session.shuffle = self.queue.shuffle_enabled();
        session.repeat = match self.queue.repeat_mode() {
            RepeatMode::Off => 0,
            RepeatMode::All => 1,
            RepeatMode::One => 2,
        };
        session.source = self.origin.key.clone();
        session.source_name = self.origin.name.clone();
    }

    pub(super) fn restore_session(&mut self) {
        let session = self.settings.session.clone();
        let mut position = session.position;
        let mut tracks = Vec::new();
        for (row, id) in session.tracks.iter().enumerate() {
            match self.ids.get(id).filter(|track| self.playable(**track)) {
                Some(track) => tracks.push(*track),
                None if row < session.position => position -= 1,
                None => {}
            }
        }
        let repeat = match session.repeat {
            1 => RepeatMode::All,
            2 => RepeatMode::One,
            _ => RepeatMode::Off,
        };
        self.queue.restore(&tracks, position, session.shuffle, repeat);
        if !self.queue.is_empty() {
            self.resume_at = Some(session.seconds);
            self.origin = Origin {
                key: session.source,
                name: session.source_name,
            };
        }
    }

    pub(super) fn toast(&mut self, text: impl Into<String>) {
        self.toast_with(text, None);
    }

    /// Say what was done, with a way to take it back.
    pub(super) fn toast_with(&mut self, text: impl Into<String>, undo: Option<Action>) {
        let seconds = if undo.is_some() { 8 } else { 4 };
        self.toast = Some(Toast {
            text: text.into(),
            until: Instant::now() + Duration::from_secs(seconds),
            undo,
        });
    }

    pub(super) fn log_position(&mut self) {
        let state = if self.player.is_paused() {
            "paused"
        } else if self.player.is_playing() {
            "playing"
        } else {
            "stopped"
        };
        let now = (state.to_owned(), self.player.position().as_secs());
        if self.playback_log.is_some() && now != self.last_logged {
            self.last_logged = now;
            self.log_event("playback");
        }
    }

    pub(super) fn log_event(&self, event: &str) {
        let Some(path) = &self.playback_log else {
            return;
        };
        let track = self.current().map_or_else(
            || "none".to_owned(),
            |index| {
                let track = &self.library.tracks[index];
                format!("{} - {}", track.artists, track.title)
            },
        );
        let state = if self.player.is_paused() {
            "paused"
        } else if self.player.is_playing() {
            "playing"
        } else {
            "stopped"
        };
        let line = format!(
            "unix={} event={event} state={state} position={} queue={}/{} track={}\n",
            dates::now(),
            self.player.position().as_secs(),
            self.queue.position() + 1,
            self.queue.len(),
            track.replace(['\n', '\r'], " ")
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}
