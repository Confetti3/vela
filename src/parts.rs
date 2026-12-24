//! The parts of the window that can be hidden.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    // The top bar.
    Discover,
    Sky,
    Logbook,
    Playlists,
    Albums,
    Songs,
    Travel,
    Support,
    Find,
    Stage,
    Mini,
    // The tabs of the library.
    PlaylistTab,
    AlbumTab,
    ArtistTab,
    FolderTab,
    // Home.
    Sea,
    Drift,
    Recent,
    Mixes,
    Lately,
    Fresh,
    Lost,
    Artists,
    // Song lists.
    Covers,
    Album,
    Added,
    Likes,
    Time,
    // The player.
    Queue,
    Lyrics,
    Output,
}

/// Parts that are found in one place.
pub struct Group {
    pub name: &'static str,
    pub parts: &'static [(Part, &'static str)],
}

pub const LIBRARY: Group = Group {
    name: "Library",
    parts: &[
        (Part::PlaylistTab, "Playlists"),
        (Part::AlbumTab, "Albums"),
        (Part::ArtistTab, "Artists"),
        (Part::FolderTab, "Folders"),
    ],
};

pub const LISTS: Group = Group {
    name: "Song lists",
    parts: &[
        (Part::Covers, "Covers"),
        (Part::Album, "Album"),
        (Part::Added, "Added"),
        (Part::Likes, "Likes"),
        (Part::Time, "Time"),
    ],
};

pub const GROUPS: [Group; 5] = [
    Group {
        name: "Top bar",
        parts: &[
            (Part::Discover, "Discover"),
            (Part::Sky, "Sky"),
            (Part::Logbook, "Logbook"),
            (Part::Playlists, "Playlists"),
            (Part::Albums, "Albums"),
            (Part::Songs, "Songs"),
            (Part::Travel, "Back and forward"),
            (Part::Support, "Ko-fi"),
            (Part::Find, "Find anything"),
            (Part::Stage, "Stage"),
            (Part::Mini, "Mini player"),
        ],
    },
    LIBRARY,
    Group {
        name: "Home",
        parts: &[
            (Part::Sea, "The sea"),
            (Part::Drift, "Drift"),
            (Part::Recent, "Recent lists"),
            (Part::Mixes, "Today's currents"),
            (Part::Lately, "Played lately"),
            (Part::Fresh, "New in your library"),
            (Part::Lost, "Lost at sea"),
            (Part::Artists, "Your artists"),
        ],
    },
    LISTS,
    Group {
        name: "Player",
        parts: &[(Part::Queue, "Queue"), (Part::Lyrics, "Lyrics"), (Part::Output, "Output and sleep timer")],
    },
];

impl Part {
    pub fn name(self) -> &'static str {
        let mut parts = GROUPS.iter().flat_map(|group| group.parts);
        parts.find(|(part, _)| *part == self).map_or("", |(_, name)| name)
    }
}
