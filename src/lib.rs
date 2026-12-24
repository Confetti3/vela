//! Vela, a local-first music player.
//!
//! The indexer never changes audio files or the exported playlists. Vela's
//! own data (likes, edited playlists, history) lives in its settings folder.

// Signal and layout code reads best with the index in sight.
#![allow(clippy::needless_range_loop)]

pub mod affinity;
pub mod analysis;
pub mod app;
pub mod artwork;
pub mod catalog;
pub mod dates;
pub mod discover;
pub mod eq;
pub mod export;
pub mod fetch;
pub mod files;
pub mod folder;
pub mod folders;
pub mod google;
pub mod icons;
pub mod import;
pub mod index;
pub mod logo;
pub mod lyrics;
pub mod lyrics_source;
pub mod m3u;
pub mod mates;
pub mod milkdrop;
pub mod oauth;
pub mod pace;
pub mod parts;
pub mod pixel;
pub mod player;
pub mod profile;
pub mod queue;
pub mod search;
pub mod season;
pub mod settings;
pub mod shelf;
pub mod spectrum;
pub mod starmap;
pub mod store;
pub mod system;
pub mod theme;
pub mod tube;
pub mod update;
pub mod wanted;
pub mod widgets;
pub mod youtube;

pub use catalog::{Catalog, Playlist, Track};
pub use index::{Library, TrackRef};
