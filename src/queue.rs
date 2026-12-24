//! Playback queue state, independent of audio and UI.
//!
//! Keeping this state machine separate makes boundary, repeat, shuffle, and
//! editing behavior testable without an audio device. Each queue row has a
//! unique occurrence ID internally: two playlist rows may contain the same
//! track, but removing or restoring one row must not affect the other.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat off",
            Self::All => "Repeat queue",
            Self::One => "Repeat one",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QueueEntry {
    id: u64,
    track: usize,
}

#[derive(Debug, Clone)]
pub struct Queue {
    // `source` is the restore order and `order` is the playback list. Shuffle
    // changes only `order`; an explicit manual reorder moves the same occurrence
    // relative to the same target in both lists.
    source: Vec<QueueEntry>,
    order: Vec<QueueEntry>,
    track_order: Vec<usize>,
    position: usize,
    shuffle: bool,
    repeat: RepeatMode,
    next_id: u64,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            source: Vec::new(),
            order: Vec::new(),
            track_order: Vec::new(),
            position: 0,
            shuffle: false,
            repeat: RepeatMode::Off,
            next_id: 1,
        }
    }
}

impl Queue {
    fn new_entry(&mut self, track: usize) -> QueueEntry {
        let id = self.next_id.max(1);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        QueueEntry { id, track }
    }

    fn sync_tracks(&mut self) {
        self.track_order = self.order.iter().map(|entry| entry.track).collect();
    }

    /// Start at a track in a list. In shuffle mode the chosen track plays
    /// first, followed by a shuffled order of every other entry.
    pub fn start(&mut self, track: usize, tracks: &[usize], shuffle: bool) {
        self.start_with_seed(track, tracks, shuffle, 0x564c_4141);
    }

    /// Deterministic-seed variant useful for tests and reproducible debugging.
    pub fn start_with_seed(&mut self, track: usize, tracks: &[usize], shuffle: bool, seed: u64) {
        self.start_internal(track, tracks, None, shuffle, seed);
    }

    /// Start at a specific row of a list. The row identifies an occurrence,
    /// which matters when the same track appears more than once.
    pub fn start_with_seed_at(
        &mut self,
        track: usize,
        tracks: &[usize],
        occurrence: usize,
        shuffle: bool,
        seed: u64,
    ) {
        self.start_internal(track, tracks, Some(occurrence), shuffle, seed);
    }

    fn start_internal(
        &mut self,
        track: usize,
        tracks: &[usize],
        occurrence: Option<usize>,
        shuffle: bool,
        seed: u64,
    ) {
        // Starting a new queue discards all previous occurrence IDs.
        self.next_id = 1;
        let mut source = Vec::with_capacity(tracks.len() + 1);
        for track in tracks {
            source.push(self.new_entry(*track));
        }
        if !tracks.contains(&track) {
            source.push(self.new_entry(track));
        }

        // Prefer the requested row only when it actually contains the chosen
        // track. Otherwise fall back to the first matching row, as the old API
        // did, or the sole newly-added track.
        let selected = match occurrence {
            Some(index) if index < source.len() && source[index].track == track => index,
            _ => source
                .iter()
                .position(|entry| entry.track == track)
                .unwrap_or(source.len() - 1),
        };
        self.source = source;
        self.shuffle = shuffle;
        if shuffle {
            let current = self.source[selected];
            let mut remaining = self.source.clone();
            remaining.remove(selected);
            remaining = shuffled(remaining, seed);
            self.order = std::iter::once(current).chain(remaining).collect();
            self.position = 0;
        } else {
            self.order = self.source.clone();
            self.position = selected;
        }
        self.sync_tracks();
    }

    /// Load a saved order as it was, including a shuffled one.
    pub fn restore(&mut self, tracks: &[usize], at: usize, shuffle: bool, repeat: RepeatMode) {
        self.next_id = 1;
        self.source = Vec::with_capacity(tracks.len());
        for track in tracks {
            let entry = self.new_entry(*track);
            self.source.push(entry);
        }
        self.order = self.source.clone();
        self.position = at.min(tracks.len().saturating_sub(1));
        self.shuffle = shuffle;
        self.repeat = repeat;
        self.sync_tracks();
    }

    pub fn current(&self) -> Option<usize> {
        self.order.get(self.position).map(|entry| entry.track)
    }

    /// Original row IDs are assigned in order and survive edits and shuffle.
    /// In a different view, highlight the first match if that row isn't present.
    pub fn current_list_row(&self, tracks: &[usize]) -> Option<usize> {
        let current = self.order.get(self.position)?;
        let original = (current.id - 1) as usize;
        if tracks.get(original) == Some(&current.track) {
            Some(original)
        } else {
            tracks.iter().position(|&track| track == current.track)
        }
    }

    pub fn durations(&self, elapsed: u64, mut seconds: impl FnMut(usize) -> u64) -> (u64, u64) {
        let mut total = 0u64;
        let mut remaining = 0u64;
        for (row, entry) in self.order.iter().enumerate() {
            let duration = seconds(entry.track);
            total = total.saturating_add(duration);
            if row == self.position {
                remaining = duration.saturating_sub(elapsed);
            } else if row > self.position {
                remaining = remaining.saturating_add(duration);
            }
        }
        (total, remaining)
    }

    pub fn tracks(&self) -> &[usize] {
        &self.track_order
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn shuffle_enabled(&self) -> bool {
        self.shuffle
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = self.repeat.next();
        self.repeat
    }

    /// Change shuffle while keeping the currently selected occurrence selected.
    /// Turning shuffle off restores the exact original occurrence order.
    pub fn set_shuffle(&mut self, enabled: bool) {
        if self.shuffle == enabled || self.order.is_empty() {
            self.shuffle = enabled;
            return;
        }
        let Some(current) = self.order.get(self.position).copied() else {
            self.shuffle = enabled;
            return;
        };
        self.shuffle = enabled;
        if enabled {
            let current_position = self.position;
            let mut remaining = self.order.clone();
            remaining.remove(current_position);
            remaining = shuffled(remaining, 0x5348_5546);
            self.order = std::iter::once(current).chain(remaining).collect();
            self.position = 0;
        } else {
            self.order = self.source.clone();
            self.position = self
                .source
                .iter()
                .position(|entry| entry.id == current.id)
                .unwrap_or(0);
        }
        self.sync_tracks();
    }

    /// Manual next ignores repeat-one (as music players normally do), but
    /// repeat-all wraps at the end.
    pub fn next_manual(&mut self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        let next = if self.position + 1 < self.order.len() {
            self.position + 1
        } else if self.repeat == RepeatMode::All {
            0
        } else {
            return None;
        };
        self.position = next;
        self.current()
    }

    /// Automatic advance honors repeat-one by returning the current track.
    pub fn auto_next(&mut self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        if self.repeat == RepeatMode::One {
            return self.current();
        }
        self.next_manual()
    }

    pub fn previous(&mut self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        if self.position > 0 {
            self.position -= 1;
        } else if self.repeat == RepeatMode::All {
            self.position = self.order.len() - 1;
        } else {
            return None;
        }
        self.current()
    }

    /// Add an entry without disturbing the current position.
    pub fn add(&mut self, track: usize) {
        let entry = self.new_entry(track);
        self.source.push(entry);
        self.order.push(entry);
        if self.order.len() == 1 {
            self.position = 0;
        }
        self.sync_tracks();
    }

    /// Insert an entry directly after the current one, the "play next"
    /// action. With an empty queue it starts playback at the new entry.
    pub fn add_next(&mut self, track: usize) {
        if self.order.is_empty() {
            self.add(track);
            return;
        }
        let current_id = self.order.get(self.position).map(|entry| entry.id);
        let entry = self.new_entry(track);
        let at = (self.position + 1).min(self.order.len());
        self.order.insert(at, entry);
        // Insert after the current occurrence in the restore list too. The
        // new entry is not in source yet, so looking up its ID here would
        // always fall back to the end and break shuffle restoration.
        let source_at = current_id
            .and_then(|id| {
                self.source
                    .iter()
                    .position(|existing| existing.id == id)
                    .map(|index| index + 1)
            })
            .unwrap_or(self.source.len());
        self.source.insert(source_at, entry);
        self.sync_tracks();
    }

    /// Move one queue entry from `from` to `to`, keeping every occurrence id
    /// in both lists and keeping the current entry the current one. In shuffle
    /// mode the target identifies an occurrence, not a restore-list index.
    pub fn move_entry(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.order.len() || to >= self.order.len() {
            return false;
        }
        let moved_id = self.order[from].id;
        let target_id = self.order[to].id;
        let Some(source_from) = self.source.iter().position(|entry| entry.id == moved_id) else {
            return false;
        };
        if !self.source.iter().any(|entry| entry.id == target_id) {
            return false;
        }
        let current_id = self.order.get(self.position).map(|entry| entry.id);
        let moved = self.order.remove(from);
        self.order.insert(to, moved);
        let entry = self.source.remove(source_from);
        let target_source = self
            .source
            .iter()
            .position(|existing| existing.id == target_id)
            .expect("target occurrence must remain in the restore list");
        let source_to = target_source + if from < to { 1 } else { 0 };
        self.source.insert(source_to, entry);
        if let Some(current_id) = current_id {
            self.position = self
                .order
                .iter()
                .position(|entry| entry.id == current_id)
                .unwrap_or(self.position)
                .min(self.order.len().saturating_sub(1));
        }
        self.sync_tracks();
        true
    }

    /// Remove exactly one queue occurrence and keep the position pointing at
    /// the same entry when possible. The return value is the removed track
    /// index, retained for the existing UI callback.
    pub fn remove(&mut self, at: usize) -> Option<usize> {
        if at >= self.order.len() {
            return None;
        }
        let removed = self.order.remove(at);
        if let Some(source_position) = self.source.iter().position(|entry| entry.id == removed.id) {
            self.source.remove(source_position);
        }
        if self.order.is_empty() {
            self.position = 0;
        } else if at < self.position {
            self.position -= 1;
        } else if at == self.position && self.position >= self.order.len() {
            self.position = self.order.len() - 1;
        }
        self.sync_tracks();
        Some(removed.track)
    }

    /// Drop every entry of the tracks `keep` turns down. The position stays on
    /// its entry, or moves to the next one left. Returns whether it stayed.
    pub fn retain(&mut self, keep: impl Fn(usize) -> bool) -> bool {
        let stays = self.current().is_none_or(&keep);
        let before = self.order.iter().take(self.position).filter(|entry| keep(entry.track)).count();
        self.order.retain(|entry| keep(entry.track));
        self.source.retain(|entry| keep(entry.track));
        self.position = before.min(self.order.len().saturating_sub(1));
        self.sync_tracks();
        stays
    }

    /// Restore a position after a failed audio start.
    pub fn set_position(&mut self, position: usize) {
        if position < self.order.len() {
            self.position = position;
        }
    }

    pub fn clear(&mut self) {
        self.source.clear();
        self.order.clear();
        self.track_order.clear();
        self.position = 0;
        self.shuffle = false;
        self.repeat = RepeatMode::Off;
        self.next_id = 1;
    }
}

fn shuffled<T>(mut values: Vec<T>, seed: u64) -> Vec<T> {
    let mut state = seed.max(1);
    for index in (1..values.len()).rev() {
        // A tiny local PRNG is sufficient for queue ordering; it is not used
        // for security or catalog matching.
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let other = (state as usize) % (index + 1);
        values.swap(index, other);
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_row_follows_the_selected_duplicate_through_edits() {
        let mut queue = Queue::default();
        let tracks = [1, 2, 1, 3];
        queue.start_with_seed_at(1, &tracks, 2, true, 42);
        queue.move_entry(0, 3);
        queue.remove(0);
        queue.set_shuffle(false);
        assert_eq!(queue.current_list_row(&tracks), Some(2));
        assert_eq!(queue.current_list_row(&[3, 1]), Some(1));
        assert_eq!(queue.current_list_row(&[2, 3]), None);
    }

    #[test]
    fn remaining_time_excludes_history_and_preserves_future_duplicates() {
        let mut queue = Queue::default();
        queue.start(2, &[1, 2, 1], false);
        assert_eq!(queue.durations(7, |i| i as u64 * 10), (40, 23));
        assert_eq!(queue.durations(25, |i| i as u64 * 10), (40, 10));
    }

    #[test]
    fn next_stops_at_the_end_without_repeat() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1], false);
        assert_eq!(queue.current(), Some(0));
        assert_eq!(queue.next_manual(), Some(1));
        assert_eq!(queue.next_manual(), None);
        assert_eq!(queue.current(), Some(1));
    }

    #[test]
    fn repeat_all_wraps_and_repeat_one_repeats_automatically() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1], false);
        queue.set_repeat(RepeatMode::All);
        assert_eq!(queue.next_manual(), Some(1));
        assert_eq!(queue.next_manual(), Some(0));
        queue.set_repeat(RepeatMode::One);
        assert_eq!(queue.auto_next(), Some(0));
    }

    #[test]
    fn shuffle_keeps_every_entry_and_starts_with_choice() {
        let mut queue = Queue::default();
        queue.start_with_seed(2, &[0, 1, 2, 3], true, 42);
        assert_eq!(queue.current(), Some(2));
        let mut tracks = queue.tracks().to_vec();
        tracks.sort_unstable();
        assert_eq!(tracks, vec![0, 1, 2, 3]);
    }

    #[test]
    fn removing_before_current_preserves_current_track() {
        let mut queue = Queue::default();
        queue.start(2, &[0, 1, 2, 3], false);
        assert_eq!(queue.remove(0), Some(0));
        assert_eq!(queue.current(), Some(2));
        assert_eq!(queue.position(), 1);
    }

    #[test]
    fn duplicate_rows_have_distinct_occurrences() {
        let mut queue = Queue::default();
        queue.start_with_seed(1, &[1, 2, 1, 3], true, 42);
        assert_eq!(queue.len(), 4);
        let mut ids: Vec<u64> = queue.order.iter().map(|entry| entry.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 4);
        let mut tracks = queue.tracks().to_vec();
        tracks.sort_unstable();
        assert_eq!(tracks, vec![1, 1, 2, 3]);
    }

    #[test]
    fn removing_one_duplicate_does_not_corrupt_shuffle_restore() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1, 0, 2], false);
        assert_eq!(queue.remove(2), Some(0));
        assert_eq!(queue.tracks(), &[0, 1, 2]);
        queue.set_shuffle(true);
        queue.set_shuffle(false);
        assert_eq!(queue.tracks(), &[0, 1, 2]);
        assert_eq!(queue.current(), Some(0));
        assert_eq!(queue.position(), 0);
    }

    #[test]
    fn disabling_shuffle_restores_the_same_duplicate_occurrence() {
        let mut queue = Queue::default();
        queue.start(1, &[1, 2, 1, 3], false);
        assert_eq!(queue.next_manual(), Some(2));
        assert_eq!(queue.next_manual(), Some(1));
        assert_eq!(queue.position(), 2);
        queue.set_shuffle(true);
        queue.set_shuffle(false);
        assert_eq!(queue.tracks(), &[1, 2, 1, 3]);
        assert_eq!(queue.position(), 2);
        assert_eq!(queue.current(), Some(1));
    }

    #[test]
    fn start_can_choose_a_specific_duplicate_row() {
        let mut queue = Queue::default();
        queue.start_with_seed_at(1, &[1, 2, 1, 3], 2, false, 42);
        assert_eq!(queue.position(), 2);
        assert_eq!(queue.current(), Some(1));
    }

    #[test]
    fn play_next_inserts_directly_after_the_current_track() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1, 2], false);
        queue.next_manual();
        queue.add_next(9);
        assert_eq!(queue.tracks(), &[0, 1, 9, 2]);
        assert_eq!(queue.current(), Some(1));
        assert_eq!(queue.position(), 1);
    }

    #[test]
    fn play_next_updates_restore_order_after_current_occurrence() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1, 2], false);
        queue.next_manual();
        queue.add_next(9);
        assert_eq!(queue.tracks(), &[0, 1, 9, 2]);
        queue.set_shuffle(true);
        queue.set_shuffle(false);
        assert_eq!(queue.tracks(), &[0, 1, 9, 2]);
        assert_eq!(queue.current(), Some(1));
        assert_eq!(queue.position(), 1);
    }

    #[test]
    fn play_next_on_an_empty_queue_starts_playback() {
        let mut queue = Queue::default();
        queue.add_next(4);
        assert_eq!(queue.tracks(), &[4]);
        assert_eq!(queue.current(), Some(4));
    }

    #[test]
    fn reordering_moves_the_entry_and_keeps_the_current_track() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1, 2, 3], false);
        queue.next_manual();
        assert!(queue.move_entry(0, 2));
        assert_eq!(queue.tracks(), &[1, 2, 0, 3]);
        assert_eq!(queue.current(), Some(1));
        assert_eq!(queue.position(), 0);
        queue.set_shuffle(true);
        queue.set_shuffle(false);
        assert_eq!(queue.tracks(), &[1, 2, 0, 3]);
    }

    #[test]
    fn shuffled_reorder_preserves_restore_order_and_current() {
        let mut queue = Queue::default();
        queue.start_with_seed_at(1, &[1, 2, 1, 3], 0, true, 42);
        let original_source = queue.source.clone();
        let current_id = queue.order[queue.position].id;
        let moved_id = queue.order[0].id;
        let target_id = queue.order[3].id;
        assert!(queue.move_entry(0, 3));
        assert_eq!(queue.order[3].id, moved_id);
        assert_eq!(queue.order[queue.position].id, current_id);
        let mut ids: Vec<u64> = queue.order.iter().map(|entry| entry.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 4);

        let source_from = original_source
            .iter()
            .position(|entry| entry.id == moved_id)
            .unwrap();
        let mut expected = original_source;
        let entry = expected.remove(source_from);
        let target = expected
            .iter()
            .position(|existing| existing.id == target_id)
            .unwrap();
        expected.insert(target + 1, entry);
        queue.set_shuffle(false);
        assert_eq!(queue.source, expected);
        assert_eq!(queue.order[queue.position].id, current_id);
    }

    #[test]
    fn shuffled_reorder_backwards_preserves_restore_order_and_current() {
        let mut queue = Queue::default();
        queue.start_with_seed_at(1, &[1, 2, 1, 3], 0, true, 42);
        let original_source = queue.source.clone();
        let current_id = queue.order[queue.position].id;
        let moved_id = queue.order[3].id;
        let target_id = queue.order[0].id;
        assert!(queue.move_entry(3, 0));
        assert_eq!(queue.order[0].id, moved_id);
        assert_eq!(queue.order[queue.position].id, current_id);

        let source_from = original_source
            .iter()
            .position(|entry| entry.id == moved_id)
            .unwrap();
        let mut expected = original_source;
        let entry = expected.remove(source_from);
        let target = expected
            .iter()
            .position(|existing| existing.id == target_id)
            .unwrap();
        expected.insert(target, entry);
        queue.set_shuffle(false);
        assert_eq!(queue.source, expected);
        assert_eq!(queue.order[queue.position].id, current_id);
    }

    #[test]
    fn reordering_out_of_range_is_rejected() {
        let mut queue = Queue::default();
        queue.start(0, &[0, 1], false);
        assert!(!queue.move_entry(0, 5));
        assert!(!queue.move_entry(1, 1));
        assert_eq!(queue.tracks(), &[0, 1]);
    }
}
