//! What the time of year changes: the weather over the sea, how the boat is
//! dressed and the colours of the season accent.

use crate::theme::{Ramp, steps};
use egui::Color32;
use serde::{Deserialize, Serialize};

/// The setting: follow the calendar, keep one season, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SeasonChoice {
    #[default]
    Calendar,
    Off,
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl SeasonChoice {
    pub const ALL: [Self; 6] = [Self::Calendar, Self::Off, Self::Spring, Self::Summer, Self::Autumn, Self::Winter];

    pub fn label(self) -> &'static str {
        match self {
            Self::Calendar => "By the date",
            Self::Off => "Off",
            Self::Spring => "Spring",
            Self::Summer => "Summer",
            Self::Autumn => "Autumn",
            Self::Winter => "Winter",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub fn of_month(month: u32) -> Self {
        match month {
            3..=5 => Self::Spring,
            6..=8 => Self::Summer,
            9..=11 => Self::Autumn,
            _ => Self::Winter,
        }
    }

    /// Five steps from the brightest pixel to the deepest.
    pub fn ramp(self) -> Ramp {
        match self {
            Self::Spring => steps([0xF6F3B5, 0xC3DE6B, 0x7FBF5A, 0x3F8F6B, 0x2B4A5E]),
            Self::Summer => steps([0xFFF1A6, 0x7FE3D0, 0x2FBFC4, 0x2378B0, 0x2A3A7C]),
            Self::Autumn => steps([0xFFD98A, 0xE9A23B, 0xCF6A2E, 0x9A3B32, 0x4C2A3F]),
            Self::Winter => steps([0xF4FBFF, 0xBFE0F2, 0x86B9E0, 0x5677B8, 0x343C73]),
        }
    }

    pub fn color(self) -> Color32 {
        self.ramp()[2]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occasion {
    /// A carved lantern at the stern for Halloween.
    Lantern,
    /// Lamps along the rigging in December.
    Lights,
    /// The lamps, and fireworks over the horizon at New Year.
    Fireworks,
}

/// What the sea and the boat wear today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dress {
    pub season: Option<Season>,
    pub occasion: Option<Occasion>,
}

pub fn dress(choice: SeasonChoice, occasions: bool, month: u32, day: u32) -> Dress {
    let season = match choice {
        SeasonChoice::Off => return Dress::default(),
        SeasonChoice::Calendar => Season::of_month(month),
        SeasonChoice::Spring => Season::Spring,
        SeasonChoice::Summer => Season::Summer,
        SeasonChoice::Autumn => Season::Autumn,
        SeasonChoice::Winter => Season::Winter,
    };
    let occasion = match (month, day) {
        (10, 24..=31) => Some(Occasion::Lantern),
        (12, 31) | (1, 1) => Some(Occasion::Fireworks),
        (12, 10..) | (1, 2..=6) => Some(Occasion::Lights),
        _ => None,
    };
    Dress { season: Some(season), occasion: occasion.filter(|_| occasions) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_picks_season_and_holiday() {
        for (month, day, season, occasion) in [
            (2, 28, Season::Winter, None),
            (3, 1, Season::Spring, None),
            (6, 1, Season::Summer, None),
            (9, 1, Season::Autumn, None),
            (10, 23, Season::Autumn, None),
            (10, 24, Season::Autumn, Some(Occasion::Lantern)),
            (11, 1, Season::Autumn, None),
            (12, 9, Season::Winter, None),
            (12, 10, Season::Winter, Some(Occasion::Lights)),
            (12, 31, Season::Winter, Some(Occasion::Fireworks)),
            (1, 1, Season::Winter, Some(Occasion::Fireworks)),
            (1, 6, Season::Winter, Some(Occasion::Lights)),
            (1, 7, Season::Winter, None),
        ] {
            let expected = Dress { season: Some(season), occasion };
            assert_eq!(dress(SeasonChoice::Calendar, true, month, day), expected, "{day}/{month}");
        }
    }

    #[test]
    fn a_fixed_season_ignores_the_month_and_off_means_off() {
        let summer = dress(SeasonChoice::Summer, true, 12, 24);
        assert_eq!((summer.season, summer.occasion), (Some(Season::Summer), Some(Occasion::Lights)));
        assert_eq!(dress(SeasonChoice::Summer, false, 12, 24).occasion, None);
        assert_eq!(dress(SeasonChoice::Off, true, 12, 31), Dress::default());
    }
}
