//! Experience, levels and badges from the listening history.

use std::collections::HashMap;

use crate::season::Season;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    pub xp: u64,
    pub plays: usize,
    pub songs: usize,
    pub days: usize,
    pub streak: usize,
    pub badges: Vec<Progress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub badge: Badge,
    pub have: u32,
    pub need: u32,
}

impl Progress {
    pub fn earned(&self) -> bool {
        self.have >= self.need
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    FirstEntry,
    ChartMaker,
    WideWater,
    OldFriend,
    NightWatch,
    EarlyTide,
    FullWeek,
    FullMoon,
    LongHaul,
    HundredHours,
    ThousandPlays,
    AllWeathers,
}

impl Badge {
    pub const ALL: [Self; 12] = [
        Self::FirstEntry,
        Self::ChartMaker,
        Self::WideWater,
        Self::OldFriend,
        Self::NightWatch,
        Self::EarlyTide,
        Self::FullWeek,
        Self::FullMoon,
        Self::LongHaul,
        Self::HundredHours,
        Self::ThousandPlays,
        Self::AllWeathers,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FirstEntry => "First entry",
            Self::ChartMaker => "Chart maker",
            Self::WideWater => "Wide water",
            Self::OldFriend => "Old friend",
            Self::NightWatch => "Night watch",
            Self::EarlyTide => "Early tide",
            Self::FullWeek => "Seven seas",
            Self::FullMoon => "Full moon",
            Self::LongHaul => "Long haul",
            Self::HundredHours => "Hundred hours",
            Self::ThousandPlays => "Thousand plays",
            Self::AllWeathers => "All weathers",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::FirstEntry => "Play a song",
            Self::ChartMaker => "100 different songs",
            Self::WideWater => "500 different songs",
            Self::OldFriend => "One song 50 times",
            Self::NightWatch => "25 plays between midnight and 5",
            Self::EarlyTide => "25 plays between 5 and 8 in the morning",
            Self::FullWeek => "7 days in a row",
            Self::FullMoon => "30 days in a row",
            Self::LongHaul => "6 hours in one day",
            Self::HundredHours => "100 hours in all",
            Self::ThousandPlays => "1,000 plays",
            Self::AllWeathers => "A play in every season",
        }
    }
}

impl Tally {
    pub fn of(plays: &[crate::store::Play]) -> Self {
        let mut seconds = 0_u64;
        let mut songs: HashMap<&str, u64> = HashMap::new();
        let mut day_list = Vec::new();
        let mut day_seconds: HashMap<i64, u64> = HashMap::new();
        let mut night = 0_u64;
        let mut early = 0_u64;
        let mut weathers = [false; 4];

        for play in plays {
            seconds = seconds.saturating_add(u64::from(play.seconds));
            let count = songs.entry(play.track.as_str()).or_insert(0);
            *count = (*count).saturating_add(1);

            let day = crate::dates::day(play.at);
            day_list.push(day);
            let day_total = day_seconds.entry(day).or_insert(0);
            *day_total = (*day_total).saturating_add(u64::from(play.seconds));

            match crate::dates::hour(play.at) {
                0..=4 => night = night.saturating_add(1),
                5..=7 => early = early.saturating_add(1),
                _ => {}
            }

            let weather = match Season::of_month(crate::dates::month(play.at)) {
                Season::Spring => 0,
                Season::Summer => 1,
                Season::Autumn => 2,
                Season::Winter => 3,
            };
            weathers[weather] = true;
        }

        day_list.sort_unstable();
        day_list.dedup();
        let song_count = songs.len();
        let best_song = songs.values().copied().max().unwrap_or(0);
        let day_count = day_list.len();
        let streak = longest_run(&day_list);
        let best_day = day_seconds.values().copied().max().unwrap_or(0);
        let play_count = plays.len();
        let weather_count = weathers.into_iter().filter(|weather| *weather).count() as u64;
        let xp = (seconds / 60)
            .saturating_add(10_u64.saturating_mul(song_count as u64))
            .saturating_add(25_u64.saturating_mul(day_count as u64));

        let badges = Badge::ALL
            .into_iter()
            .map(|badge| {
                let (have, need): (u64, u32) = match badge {
                    Badge::FirstEntry => (play_count as u64, 1),
                    Badge::ChartMaker => (song_count as u64, 100),
                    Badge::WideWater => (song_count as u64, 500),
                    Badge::OldFriend => (best_song, 50),
                    Badge::NightWatch => (night, 25),
                    Badge::EarlyTide => (early, 25),
                    Badge::FullWeek => (streak as u64, 7),
                    Badge::FullMoon => (streak as u64, 30),
                    Badge::LongHaul => (best_day / 60, 360),
                    Badge::HundredHours => (seconds / 3_600, 100),
                    Badge::ThousandPlays => (play_count as u64, 1_000),
                    Badge::AllWeathers => (weather_count, 4),
                };
                Progress {
                    badge,
                    have: have.min(u64::from(need)) as u32,
                    need,
                }
            })
            .collect();

        Self {
            xp,
            plays: play_count,
            songs: song_count,
            days: day_count,
            streak,
            badges,
        }
    }

    pub fn level(&self) -> u32 {
        level_for(self.xp)
    }

    pub fn rank(&self) -> &'static str {
        crate::profile::rank(self.level())
    }

    /// XP gained in this level, and the size of the level.
    pub fn within(&self) -> (u64, u64) {
        let level = self.level();
        let start = threshold(level);
        let end = level.checked_add(1).map_or(u64::MAX, threshold);
        (self.xp.saturating_sub(start), end.saturating_sub(start))
    }
}

/// Total XP at which a level begins.
pub fn threshold(level: u32) -> u64 {
    let level = u64::from(level);
    50_u64
        .saturating_mul(level)
        .saturating_mul(level.saturating_sub(1))
}

pub fn rank(level: u32) -> &'static str {
    match level {
        0..=2 => "Stowaway",
        3..=5 => "Deckhand",
        6..=9 => "Lookout",
        10..=14 => "Bosun",
        15..=20 => "Navigator",
        21..=27 => "First mate",
        28..=39 => "Captain",
        40..=54 => "Commodore",
        _ => "Old salt",
    }
}

fn level_for(xp: u64) -> u32 {
    let mut low = 1;
    let mut high = u32::MAX;
    while low < high {
        let middle = low + (high - low) / 2 + 1;
        if threshold(middle) <= xp {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

fn longest_run(days: &[i64]) -> usize {
    let mut longest = 0;
    let mut run = 0;
    let mut previous = None;
    for &day in days {
        if previous == Some(day - 1) {
            run += 1;
        } else {
            run = 1;
        }
        longest = longest.max(run);
        previous = Some(day);
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Play;

    fn play(track: &str, at: i64, seconds: u32) -> Play {
        Play {
            track: track.into(),
            at,
            seconds,
            context: String::new(),
        }
    }

    #[test]
    fn thresholds_and_levels_agree_on_both_sides_of_boundaries() {
        assert_eq!(threshold(1), 0);
        assert_eq!(threshold(2), 100);
        assert_eq!(threshold(3), 300);
        assert_eq!(threshold(10), 4_500);
        for level in 1..=60 {
            let start = threshold(level);
            assert_eq!(level_for(start), level);
            if level > 1 {
                assert_eq!(level_for(start - 1), level - 1);
            }
            let end = threshold(level + 1);
            assert_eq!(level_for(end - 1), level);
            assert_eq!(level_for(end), level + 1);
        }
    }

    #[test]
    fn an_empty_history_starts_at_level_one() {
        let tally = Tally::of(&[]);
        assert_eq!(tally.xp, 0);
        assert_eq!(tally.level(), 1);
        assert_eq!(tally.plays, 0);
        assert_eq!(tally.songs, 0);
        assert_eq!(tally.days, 0);
        assert_eq!(tally.streak, 0);
        assert_eq!(tally.badges.len(), 12);
        assert!(tally.badges.iter().all(|progress| progress.have == 0));
        assert!(!tally.badges.iter().any(Progress::earned));
    }

    #[test]
    fn a_small_history_has_known_xp() {
        let plays = [play("a", 0, 30), play("b", 0, 30)];
        let tally = Tally::of(&plays);
        assert_eq!(tally.xp, 46);
        assert_eq!(tally.plays, 2);
        assert_eq!(tally.songs, 2);
        assert_eq!(tally.days, 1);
        assert_eq!(tally.streak, 1);
    }

    #[test]
    fn streak_counts_days_in_a_row() {
        assert_eq!(longest_run(&[4, 5, 6, 9, 10, 20]), 3);
        assert_eq!(longest_run(&[]), 0);
    }

    #[test]
    fn badge_progress_is_capped_at_its_need() {
        let plays = [play("a", 0, 30), play("a", 0, 30)];
        let tally = Tally::of(&plays);
        let first = tally
            .badges
            .iter()
            .find(|progress| progress.badge == Badge::FirstEntry)
            .unwrap();
        assert_eq!((first.have, first.need), (1, 1));
        assert!(first.earned());
        assert!(tally.badges.iter().all(|progress| progress.have <= progress.need));
    }
}
