//! Playing songs: from the queue, from files and from elsewhere.

use super::*;

/// Broken files to pass in one go. A library full of them should not hold up
/// the window.
const MOST_BROKEN: usize = 200;

impl VelaApp {
    pub(super) fn gain(&self, track: usize) -> f32 {
        if !self.settings.level_loudness {
            return 1.0;
        }
        // Unmeasured tracks start slightly quiet, so the correction that
        // follows a moment later is small.
        self.analyses.get(track).map_or(0.8, |a| a.gain())
    }

    pub(super) fn play_list(&mut self, tracks: &[usize], at: usize, origin: Origin, shuffle: bool) {
        if !tracks.iter().any(|track| self.playable(*track)) {
            if let Some(track) = tracks.get(at) {
                self.explain_absent(*track);
            }
            return;
        }
        // Songs that cannot play are left out; start at the next one that can.
        let Some(start) = self.start_first(tracks, at) else { return };
        let track = tracks[start];
        let at = tracks[..start].iter().filter(|track| self.playable(**track)).count();
        let tracks: Vec<usize> = tracks.iter().copied().filter(|track| self.playable(*track)).collect();
        self.queue.start_with_seed_at(track, &tracks, at, shuffle, seed());
        self.origin = origin;
        if !self.origin.key.is_empty() {
            self.last_opened.insert(self.origin.key.clone(), dates::now());
            self.sidebar.dirty = true;
        }
        self.log_event("play");
        self.persist();
    }

    /// Start the first of these that plays, from `at` on and around.
    fn start_first(&mut self, tracks: &[usize], at: usize) -> Option<usize> {
        for start in (at..tracks.len()).chain(0..at) {
            let track = tracks[start];
            if self.playable(track) && self.start_track(track, Duration::ZERO) {
                return Some(start);
            }
            if self.playable(track) {
                return None; // the song is fine, but the output is not
            }
        }
        None
    }

    /// Why a song does not play.
    pub(super) fn explain_absent(&mut self, track: usize) {
        let song = &self.library.tracks[track];
        let title = &song.title;
        self.toast(match song.kept_out {
            Some(KeptOut::Hidden) => format!("{title} is hidden. Right-click it to show it again"),
            Some(KeptOut::Unreadable) => format!("Vela cannot read the file of {title}"),
            None => format!("{title} has no file yet. Right-click it to choose one or find it in a shop"),
        });
    }

    /// Hand a file to the player. The queue is not touched, so a failure
    /// leaves the previous track and position as they were. A song that is
    /// not playable afterwards has nothing in it to play.
    pub(super) fn start_track(&mut self, track: usize, fade: Duration) -> bool {
        if !self.playable(track) {
            self.explain_absent(track);
            return false;
        }
        self.finish_listening();
        self.online.waiting = None;
        let gain = self.gain(track);
        let started = match self.sound(track) {
            Some(sound) => self.player.play(&sound, gain, fade),
            None => {
                self.wait_for(track);
                return true;
            }
        };
        match started {
            Ok(()) => {
                self.resume_at = None;
                self.listen_to(track);
                true
            }
            Err(error) => {
                self.player.clear_error();
                if self.leave_out(track, &error) {
                    self.explain_absent(track);
                } else {
                    self.toast(format!("Could not play this song: {error:#}"));
                }
                self.log_event("error");
                false
            }
        }
    }

    pub(super) fn listen_to(&mut self, track: usize) {
        self.listening = Some(Listening {
            track,
            origin: String::new(),
            started: dates::now(),
            heard: 0.0,
            last: Instant::now(),
        });
    }

    pub(super) fn play_queue_at(&mut self, position: usize, fade: Duration) -> bool {
        let previous = self.queue.position();
        let Some(&track) = self.queue.tracks().get(position) else {
            return false;
        };
        // First, so that the songs after it are known.
        self.queue.set_position(position);
        let started = self.start_track(track, fade);
        if started {
            self.log_event("play");
        } else {
            self.queue.set_position(previous);
            if !self.playable(track) {
                self.queue.retain(|other| other != track);
            }
        }
        self.persist();
        started
    }

    /// Play the song the queue is at, or the first after it that plays.
    fn play_here(&mut self) -> bool {
        self.travel(Duration::ZERO, |app| !app.queue.is_empty())
    }

    /// Move through the queue until a song starts. `step` takes the queue to
    /// the next place to try. Songs with nothing to play leave it on the way.
    fn travel(&mut self, fade: Duration, step: impl Fn(&mut Self) -> bool) -> bool {
        for _ in 0..MOST_BROKEN {
            let here = self.queue.position();
            let more = step(self);
            let there = self.queue.position();
            self.queue.set_position(here);
            if !more {
                return false;
            }
            let track = self.queue.tracks()[there];
            if self.play_queue_at(there, fade) {
                return true;
            }
            if self.playable(track) {
                return false; // the song is fine, but the output is not
            }
        }
        false
    }

    /// Take songs out of the queue. When the one that plays goes, the next
    /// that stays carries on.
    pub(super) fn drop_from_queue(&mut self, gone: &HashSet<usize>) {
        if self.is_active() && self.current().is_some_and(|track| gone.contains(&track)) {
            self.advance(Duration::ZERO);
        }
        if !self.queue.retain(|track| !gone.contains(&track)) {
            // It was paused, or nothing followed.
            self.finish_listening();
            self.player.stop();
            self.online.waiting = None;
            self.resume_at = (!self.queue.is_empty()).then_some(0.0);
        }
        self.persist();
    }

    pub(super) fn toggle_playback(&mut self) {
        if self.queue.is_empty() {
            // Nothing queued: play what the page shows, or the liked songs.
            let mut tracks = self.page_songs();
            let mut origin = self.page_origin();
            if tracks.is_empty() {
                tracks = self.liked_rows.clone();
                origin = Origin {
                    key: "liked".into(),
                    name: "Liked Songs".into(),
                };
            }
            self.play_list(&tracks, 0, origin, false);
        } else if self.online.waiting.take().is_some() {
            self.log_event("pause");
        } else if self.player.is_paused() {
            self.player.resume();
            self.log_event("resume");
        } else if self.player.is_playing() {
            self.player.pause();
            self.log_event("pause");
            self.persist();
        } else {
            let (resume, song) = (self.resume_at.unwrap_or(0.0), self.current());
            if self.play_here() && resume > 1.0 && self.current() == song {
                self.seek_to(resume);
            }
        }
    }

    pub(super) fn next(&mut self) {
        self.travel(Duration::ZERO, |app| app.queue.next_manual().is_some() || app.extend_with_drift());
    }

    pub(super) fn previous(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.position() > 3.0 || !self.travel(Duration::ZERO, |app| app.queue.previous().is_some()) {
            self.seek_to(0.0);
        }
    }

    /// Add a related song after the queue and move onto it.
    pub(super) fn extend_with_drift(&mut self) -> bool {
        if !self.settings.drift || self.queue.is_empty() {
            return false;
        }
        let tracks = self.queue.tracks();
        let recent: Vec<usize> = tracks.iter().rev().take(5).copied().collect();
        // With nothing alike left it takes any song, so name those it cannot.
        let absent = (0..self.library.tracks.len()).filter(|track| !self.library.tracks[*track].here());
        let exclude: HashSet<usize> = tracks.iter().rev().take(200).copied().chain(absent).collect();
        let Some(track) = self.affinity.drift(&recent, &exclude, seed()) else {
            return false;
        };
        self.queue.add(track);
        self.queue.set_position(self.queue.len() - 1);
        true
    }

    /// What will play after this track, without changing anything.
    pub(super) fn upcoming(&self) -> Option<usize> {
        self.queue.clone().auto_next()
    }

    pub(super) fn update_playback(&mut self, ctx: &egui::Context) {
        if self.player.recover_device() {
            self.toast("The audio device changed. Playback moved to the new one.");
        }
        if let Some(listening) = &mut self.listening {
            let elapsed = listening.last.elapsed().as_secs_f32();
            listening.last = Instant::now();
            if self.player.is_playing() {
                listening.heard += elapsed.min(2.0);
            }
            if listening.origin.is_empty() {
                listening.origin = self.origin.key.clone();
            }
        }
        if let Some(at) = self.sleep_at
            && Instant::now() >= at
        {
            self.sleep_at = None;
            self.player.pause();
            self.toast("Sleep timer: paused");
        }
        let Some(current) = self.current() else {
            return;
        };
        if self.analyses.poll()
            && self.settings.level_loudness
            && let Some(analysis) = self.analyses.get(current)
        {
            self.player.set_gain(analysis.gain());
        }
        let sound = self.sound(current);
        if let Some(sound) = &sound {
            self.analyses.request(current, sound, ctx);
        }

        if self.player.is_finished() {
            self.advance(Duration::ZERO);
        } else if self.player.is_playing() {
            let remaining = self.duration() - self.position();
            let next = self.upcoming();
            let ready = next.and_then(|next| Some((next, self.sound(next)?)));
            let here = sound.is_some() && (next.is_none() || ready.is_some());
            let fade = if here { self.settings.crossfade } else { 0.0 };
            let can_fade = fade > 0.0
                && self.duration() > fade * 3.0
                && self.queue.repeat_mode() != RepeatMode::One
                && !self.sleep_after_track;
            if can_fade && remaining <= fade && remaining > 0.2 {
                self.advance(Duration::from_secs_f32(remaining));
            } else if remaining < 8.0 + fade
                && let Some((next, path)) = ready
            {
                match self.player.prepare(&path) {
                    Err(error) if self.leave_out(next, &error) => {
                        self.queue.retain(|track| track != next);
                    }
                    _ => self.analyses.request(next, &path, ctx),
                }
            } else if let Some(next) = next {
                self.fetch_ahead(next, ctx);
            } else {
                self.fetch_radio(current, ctx);
            }
            // Wake often enough near the end to start the next song on time.
            let wait = if remaining - fade < 0.4 { 8 } else { 100 };
            ctx.request_repaint_after(Duration::from_millis(wait));
        }
        self.log_position();
    }

    pub(super) fn advance(&mut self, fade: Duration) {
        if std::mem::take(&mut self.sleep_after_track) {
            self.finish_listening();
            self.player.stop();
            self.resume_at = Some(0.0);
            self.toast("Sleep timer: stopped after the song");
            return;
        }
        if self.travel(fade, |app| app.queue.auto_next().is_some() || app.extend_with_drift()) {
            return;
        }
        if !fade.is_zero() {
            return; // nothing to fade into: let the song finish
        }
        self.finish_listening();
        self.player.stop();
        self.resume_at = Some(0.0);
        self.log_event("stop");
    }

    /// Store a play once enough of the song was heard.
    pub(super) fn finish_listening(&mut self) {
        let Some(done) = self.listening.take() else {
            return;
        };
        let length = self.library.tracks[done.track].duration_seconds as f32;
        if done.heard < 30.0 && (length <= 0.0 || done.heard < length * 0.5) {
            return;
        }
        let entry = &mut self.plays[done.track];
        *entry = (entry.0 + 1, done.started);
        self.logbook.dirty = true;
        let play = Play {
            track: self.library.tracks[done.track].id.clone(),
            at: done.started,
            seconds: done.heard as u32,
            context: done.origin,
        };
        if let Err(error) = self.history.push(play) {
            eprintln!("Vela history: {error:#}");
        }
        self.grow();
    }

    pub(super) fn duration(&self) -> f32 {
        self.player.duration().map_or_else(
            || {
                self.current()
                    .and_then(|index| self.library.track(index))
                    .map_or(0.0, |track| track.duration_seconds as f32)
            },
            |time| time.as_secs_f32(),
        )
    }

    pub(super) fn position(&self) -> f32 {
        self.resume_at
            .unwrap_or_else(|| self.player.position().as_secs_f32())
    }

    pub(super) fn seek_to(&mut self, seconds: f32) {
        let length = self.duration();
        let seconds = seconds.clamp(0.0, (length - 0.5).max(0.0));
        if !self.player.is_loaded() {
            // Not started yet: remember where to begin.
            if self.resume_at.is_some() {
                self.resume_at = Some(seconds);
            }
            return;
        }
        if let Err(error) = self.player.seek(Duration::from_secs_f32(seconds)) {
            self.toast(format!("{error:#}"));
            self.player.clear_error();
        }
        self.log_event("seek");
    }

    pub(super) fn remove_from_queue(&mut self, at: usize) {
        let current = at == self.queue.position();
        let paused = !self.is_active();
        if self.queue.remove(at).is_none() {
            return;
        }
        if current {
            self.finish_listening();
            self.player.stop();
            if self.queue.is_empty() {
                self.resume_at = None;
            } else if paused {
                self.resume_at = Some(0.0);
            } else {
                self.play_here();
            }
        }
        self.persist();
    }

    pub(super) fn clear_queue(&mut self) {
        // Clearing what comes next should not cut off the current song.
        let current = self.current();
        let repeat = self.queue.repeat_mode();
        let shuffle = self.queue.shuffle_enabled();
        let keep: Vec<usize> = current.into_iter().collect();
        self.queue.restore(&keep, 0, shuffle, repeat);
        self.persist();
    }
}
