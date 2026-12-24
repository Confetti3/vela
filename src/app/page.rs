//! The places the main area can show.

/// A place in the main area. Its string form is used by the command line,
/// the saved last view and the play history.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    /// Music that is not here yet.
    Discover,
    Search,
    Liked,
    Songs,
    Playlists,
    Artists,
    Albums,
    Artist(String),
    Album(String),
    /// An album from the catalog, by its ID there.
    Release(String),
    /// An artist from the catalog.
    Person(String),
    Playlist(String),
    /// A folder by its place in the music folder, or all of them.
    Folder(String),
    Mix(usize),
    Sky,
    Logbook,
    Profile,
    Import,
    Missing,
    /// Songs that are kept out of everything else.
    Hidden,
    Milkdrop,
    Settings,
}

impl Page {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if let Some((kind, name)) = value.split_once(':') {
            return match kind {
                "artist" => Some(Self::Artist(name.into())),
                "album" => Some(Self::Album(name.into())),
                "release" => Some(Self::Release(name.into())),
                "person" => Some(Self::Person(name.into())),
                "playlist" | "own" => Some(Self::Playlist(value.into())),
                "folder" => Some(Self::Folder(name.into())),
                "mix" => name.parse().ok().map(Self::Mix),
                _ => None,
            };
        }
        match value.to_ascii_lowercase().replace('_', "-").as_str() {
            "home" => Some(Self::Home),
            "discover" => Some(Self::Discover),
            "library" | "songs" => Some(Self::Songs),
            "artists" => Some(Self::Artists),
            "albums" => Some(Self::Albums),
            "playlists" => Some(Self::Playlists),
            "folders" => Some(Self::Folder(String::new())),
            "search" => Some(Self::Search),
            "favorites" | "liked" => Some(Self::Liked),
            "sky" => Some(Self::Sky),
            "logbook" | "stats" => Some(Self::Logbook),
            "profile" => Some(Self::Profile),
            "import" => Some(Self::Import),
            "missing" => Some(Self::Missing),
            "hidden" => Some(Self::Hidden),
            "milkdrop" => Some(Self::Milkdrop),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Home => "home".into(),
            Self::Discover => "discover".into(),
            Self::Search => "search".into(),
            Self::Liked => "liked".into(),
            Self::Songs => "songs".into(),
            Self::Playlists => "playlists".into(),
            Self::Artists => "artists".into(),
            Self::Albums => "albums".into(),
            Self::Artist(name) => format!("artist:{name}"),
            Self::Album(key) => format!("album:{key}"),
            Self::Release(id) => format!("release:{id}"),
            Self::Person(id) => format!("person:{id}"),
            Self::Playlist(key) => key.clone(),
            Self::Folder(path) => format!("folder:{path}"),
            Self::Mix(index) => format!("mix:{index}"),
            Self::Sky => "sky".into(),
            Self::Logbook => "logbook".into(),
            Self::Profile => "profile".into(),
            Self::Import => "import".into(),
            Self::Missing => "missing".into(),
            Self::Hidden => "hidden".into(),
            Self::Milkdrop => "milkdrop".into(),
            Self::Settings => "settings".into(),
        }
    }
}
