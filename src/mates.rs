//! The small company a listener earns: who they are, when they come aboard
//! and how they look.

use egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mate {
    #[default]
    Duck,
    Crab,
    Cat,
    Parrot,
    Frog,
    Penguin,
    Octopus,
    Ghost,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Mate {
    pub const ALL: [Self; 8] =
        [Self::Duck, Self::Crab, Self::Cat, Self::Parrot, Self::Frog, Self::Penguin, Self::Octopus, Self::Ghost];

    pub fn name(self) -> &'static str {
        match self {
            Self::Duck => "Duck",
            Self::Crab => "Crab",
            Self::Cat => "Cat",
            Self::Parrot => "Parrot",
            Self::Frog => "Frog",
            Self::Penguin => "Penguin",
            Self::Octopus => "Octopus",
            Self::Ghost => "Ghost",
        }
    }

    /// The level that brings them aboard.
    pub fn level(self) -> u32 {
        match self {
            Self::Duck => 1,
            Self::Crab => 3,
            Self::Cat => 6,
            Self::Parrot => 10,
            Self::Frog => 15,
            Self::Penguin => 21,
            Self::Octopus => 28,
            Self::Ghost => 40,
        }
    }

    /// Ten cells by nine. `a` is the coat, `b` its shade, `c` the trim.
    pub fn art(self) -> &'static [&'static str; 9] {
        match self {
            Self::Duck => &[
                ".....aaa..",
                "....aakac.",
                "....aaaacc",
                "a....aaa..",
                "aaaaaaaa..",
                "aabbaaaa..",
                ".aabbbaa..",
                "..aaaaa...",
                "...c.c....",
            ],
            Self::Crab => &[
                "aa......aa",
                "a........a",
                "aa..aa..aa",
                ".aaaaaaaa.",
                "..akaaka..",
                ".aaaaaaaa.",
                "..abbbba..",
                ".a.a..a.a.",
                "a........a",
            ],
            Self::Cat => &[
                ".a....a...",
                ".aa..aa...",
                ".aaaaaa...",
                ".akaaka..b",
                ".aaccaa..b",
                "..aaaa...a",
                ".aaccaa.a.",
                ".aaccaaaa.",
                ".aabbaa...",
            ],
            Self::Parrot => &[
                "...aaaa...",
                "..aawkacc.",
                "..aawwacc.",
                "..aaaaa.c.",
                ".bbaaaa...",
                ".bbbaaa...",
                "..bbbaa...",
                "..bb.c.c..",
                ".bb.......",
            ],
            Self::Frog => &[
                ".aaa..aaa.",
                ".aka..aka.",
                ".aaaaaaaa.",
                "aaaaaaaaaa",
                "aabbbbbbaa",
                ".aaccccaa.",
                "aaccccccaa",
                "a.accccaca",
                "aa.a..a.aa",
            ],
            Self::Penguin => &[
                "...aaaa...",
                "..aaaaaa..",
                "..wkaakw..",
                "..aaccaa..",
                ".aawwwwaa.",
                ".aawwwwaa.",
                ".a.wwww.a.",
                "..awwwwa..",
                "..cc..cc..",
            ],
            Self::Octopus => &[
                "...aaaa...",
                "..aaaaaa..",
                ".acaaaaaa.",
                ".awkaawka.",
                ".aaaaaaaa.",
                "..abbbba..",
                ".a.aa.aa.a",
                "a.a..a..a.",
                ".a..a...a.",
            ],
            Self::Ghost => &[
                "...aaaa...",
                "..aaaaaa..",
                ".aakaakaa.",
                ".aakaakaa.",
                ".accaacca.",
                ".aaakkaaa.",
                "aaaaaaaaaa",
                ".aaaaaaab.",
                ".a.ab.ab..",
            ],
        }
    }

    pub fn color(self, code: u8) -> Option<Color32> {
        let [coat, shade, trim] = match self {
            Self::Duck => [0xFFD23F, 0xE0A126, 0xF07A2B],
            Self::Crab => [0xE8513D, 0xFFA07A, 0xE8513D],
            Self::Cat => [0xE79A4B, 0xB9692B, 0xFFF0DC],
            Self::Parrot => [0x43B66A, 0xE0483E, 0xFFC23C],
            Self::Frog => [0x6CBF4B, 0x2F6B38, 0xDDF0A8],
            Self::Penguin => [0x49699A, 0x2F466B, 0xF59A33],
            Self::Octopus => [0xB072E0, 0x7B46AB, 0xDDB4F7],
            Self::Ghost => [0xEEF3FF, 0xB5C1E0, 0xF5B5C8],
        };
        match code {
            b'a' => Some(rgb(coat)),
            b'b' => Some(rgb(shade)),
            b'c' => Some(rgb(trim)),
            b'w' => Some(rgb(0xF8F5EA)),
            b'k' => Some(rgb(0x1B1A24)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_is_drawn_to_size_and_comes_in_order() {
        for mate in Mate::ALL {
            assert!(mate.art().iter().all(|row| row.len() == 10), "{}", mate.name());
        }
        assert!(Mate::ALL.windows(2).all(|pair| pair[0].level() < pair[1].level()));
        assert_eq!(Mate::ALL[0].level(), 1);
    }
}
