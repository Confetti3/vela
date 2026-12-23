//! YouTube: searching it, and reading public playlists and radios.
//!
//! Every question goes to yt-dlp through an `Ask`, and comes back as the
//! JSON it prints. The listener's own playlists are read by `google`.

use crate::shelf::credited;
use crate::wanted::{Found, Matcher, Song, encode};
use anyhow::{Result, bail};
use serde_json::Value;
use std::sync::atomic::AtomicBool;

/// Songs in a radio.
const RADIO: usize = 40;
/// YouTube's own limit for a playlist.
const LONGEST: usize = 5000;
/// Seconds under which a video is a clip rather than a song.
const CLIP: u64 = 61;

/// Takes an address or a search, and how many entries are wanted at most.
pub type Ask<'a> = dyn FnMut(&str, usize) -> Result<Value> + 'a;

/// Ask yt-dlp.
pub fn ask(what: &str, most: usize) -> Result<Value> {
    crate::tube::describe(what, most, &AtomicBool::new(false))
}

/// Eleven letters, digits, dashes and underscores.
pub fn is_video(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

pub fn link(video: &str) -> String {
    format!("https://www.youtube.com/watch?v={video}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Kind {
    #[default]
    Songs,
    Playlists,
}

/// A playlist before its songs are read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub id: String,
    pub name: String,
    /// Who made it.
    pub detail: String,
    pub cover: String,
}

#[derive(Debug, Clone, Default)]
pub struct Results {
    pub songs: Vec<Song>,
    pub lists: Vec<Shown>,
}

pub fn search(ask: &mut Ask, query: &str, kind: Kind) -> Result<Results> {
    Ok(match kind {
        Kind::Songs => Results { songs: songs(&ask(&format!("ytsearch20:{query}"), 20)?), ..Results::default() },
        Kind::Playlists => {
            // The last part asks for playlists only.
            let page = format!("https://www.youtube.com/results?search_query={}&sp=EgIQAw%3D%3D", encode(query));
            Results { lists: lists(&ask(&page, 20)?), ..Results::default() }
        }
    })
}

/// A video that should be the song looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Match {
    pub video: String,
    /// Its name or length is not quite the same, so it is worth a check.
    pub doubtful: bool,
}

/// Find a song known from elsewhere. `not` are videos the listener turned
/// down for it.
pub fn find(ask: &mut Ask, song: &Song, not: &[String]) -> Result<Option<Match>> {
    let artist = credited(&song.artists).next().unwrap_or_default();
    let what = format!("ytsearch10:{}", format!("{artist} {}", song.title).trim());
    let mut found = songs(&ask(&what, 10)?);
    found.retain(|other| !not.contains(&other.video));
    let clip = |other: &Song| other.seconds > 0 && other.seconds < CLIP && song.seconds > 90;
    found.retain(|other| !clip(other));
    let bare = Song { id: String::new(), ..song.clone() };
    let hit = |at: usize, doubtful: bool| Some(Match { video: found[at].video.clone(), doubtful });
    Ok(match Matcher::among(&found).find(&bare) {
        // Without a length on both sides nothing speaks against another recording.
        Found::Owned(at) => hit(at, song.seconds == 0 || found[at].seconds == 0),
        Found::Similar(at) => hit(at, true),
        Found::Missing => found.iter().position(|other| near(other, song, artist)).and_then(|at| hit(at, true)),
    })
}

/// Words that name another recording than the one asked for.
const OTHERS: [&str; 12] =
    ["cover", "live", "karaoke", "instrumental", "remix", "reaction", "tutorial", "slowed", "sped up", "nightcore", "8d", "acoustic"];

/// All words of the title and the artist are there, in whatever order, and
/// nothing says it is a cover or a concert.
fn near(other: &Song, song: &Song, artist: &str) -> bool {
    let plain = |text: &str| {
        let text = crate::catalog::normalize(text);
        let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        format!(" {} ", words.join(" "))
    };
    let there = plain(&format!("{} {}", other.artists, other.title));
    let (title, artist) = (plain(&song.title), plain(artist));
    let has = |text: &str| text.split_whitespace().all(|word| there.contains(&format!(" {word} ")));
    let another = OTHERS.iter().any(|word| there.contains(&format!(" {word} ")) && !title.contains(&format!(" {word} ")));
    let close = song.seconds == 0 || other.seconds == 0 || other.seconds.abs_diff(song.seconds) <= 30;
    !title.trim().is_empty() && has(&title) && has(&artist) && !another && close
}

/// A playlist's name and all of its songs.
pub fn playlist(ask: &mut Ask, id: &str) -> Result<(String, Vec<Song>)> {
    let answer = ask(&format!("https://www.youtube.com/playlist?list={id}"), LONGEST)?;
    Ok((answer["title"].as_str().unwrap_or_default().to_owned(), songs(&answer)))
}

/// Songs that go well with one, starting with it.
pub fn radio(ask: &mut Ask, video: &str) -> Result<Vec<Song>> {
    let songs = songs(&ask(&format!("{}&list=RD{video}", link(video)), RADIO)?);
    if songs.is_empty() {
        bail!("YouTube has no radio for this song");
    }
    Ok(songs)
}

/// One video by its ID.
pub fn video(ask: &mut Ask, id: &str) -> Result<Vec<Song>> {
    Ok(read_song(&ask(&link(id), 1)?).into_iter().collect())
}

/// What a link pasted from YouTube points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    List(String),
    Video(String),
}

pub fn read_link(text: &str) -> Option<Target> {
    let text = text.trim();
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    if host != "youtu.be" && host != "youtube.com" && !host.ends_with(".youtube.com") {
        return None;
    }
    let value = |name: &str| {
        let query = path.split_once('?')?.1;
        query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned)
    };
    let plain = |id: &String| id.len() < 100 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
    // A song opened from a radio names the radio as its list.
    if let Some(list) = value("list").filter(plain).filter(|list| !list.starts_with("RD") || path.starts_with("playlist")) {
        return Some(Target::List(list));
    }
    let short = path.split(['?', '/']).next().map(str::to_owned).filter(|_| host == "youtu.be");
    value("v").or(short).filter(|id| is_video(id)).map(Target::Video)
}

// ---- Reading the answers -------------------------------------------------

fn songs(answer: &Value) -> Vec<Song> {
    answer["entries"].as_array().into_iter().flatten().filter_map(read_song).collect()
}

fn read_song(entry: &Value) -> Option<Song> {
    let id = entry["id"].as_str().filter(|id| is_video(id))?;
    let name = entry["title"].as_str().filter(|name| !matches!(*name, "[Private video]" | "[Deleted video]"))?;
    let channel = ["channel", "uploader"].iter().find_map(|key| entry[key].as_str()).unwrap_or_default();
    let (title, artists) = named(name, channel);
    Some(Song {
        title,
        artists,
        album_id: format!("yt-{id}"),
        seconds: entry["duration"].as_f64().unwrap_or(0.0).round() as u64,
        video: id.to_owned(),
        cover: picture(entry),
        ..Song::default()
    })
    .filter(|song| !song.title.is_empty())
}

fn lists(answer: &Value) -> Vec<Shown> {
    let list = |entry: &Value| {
        let id = entry["id"].as_str().filter(|id| !is_video(id))?;
        Some(Shown {
            id: id.to_owned(),
            name: entry["title"].as_str()?.to_owned(),
            detail: entry["channel"].as_str().unwrap_or_default().to_owned(),
            cover: picture(entry),
        })
    };
    answer["entries"].as_array().into_iter().flatten().filter_map(list).collect()
}

/// The largest picture on offer, which comes last.
fn picture(entry: &Value) -> String {
    let all = entry["thumbnails"].as_array();
    all.and_then(|all| all.last()?["url"].as_str()).unwrap_or_default().to_owned()
}

/// Title and artist of a video. Channels that end in "Topic" hold official
/// recordings, and nothing in their titles is noise.
pub fn named(title: &str, channel: &str) -> (String, String) {
    match channel.strip_suffix(" - Topic") {
        Some(artist) => (title.to_owned(), artist.to_owned()),
        None => tidy(title, channel),
    }
}

/// Title and artist of an ordinary video, which often holds both in its
/// title: "Artist - Song (Official Video)".
pub fn tidy(title: &str, channel: &str) -> (String, String) {
    const NOISE: [&str; 14] = [
        "official", "video", "audio", "lyric", "visuali", "hd", "hq", "4k", "mv", "m/v", "explicit", "full song", "color coded", "360",
    ];
    let noisy = |part: &str| {
        let part = part.to_lowercase();
        NOISE.iter().any(|word| match word.len() {
            // Short marks count only as whole words.
            0..=3 => part.split(|c: char| !c.is_alphanumeric() && c != '/').any(|piece| piece == *word),
            _ => part.contains(word),
        })
    };
    let (mut clean, mut rest) = (String::new(), title);
    while let Some(open) = rest.find(['(', '[', '【']) {
        let close = match rest[open..].chars().next() {
            Some('(') => ')',
            Some('[') => ']',
            _ => '】',
        };
        let Some(end) = rest[open..].find(close).map(|at| open + at + close.len_utf8()) else {
            break;
        };
        clean.push_str(&rest[..open]);
        if !noisy(&rest[open..end]) {
            clean.push_str(&rest[open..end]);
        }
        rest = &rest[end..];
    }
    clean.push_str(rest);
    let mut parts: Vec<&str> = clean.split('|').enumerate().filter(|(at, part)| *at == 0 || !noisy(part)).map(|(_, part)| part).collect();
    parts.retain(|part| !part.trim().is_empty());
    let clean = parts.join("|").split_whitespace().collect::<Vec<_>>().join(" ");
    let channel = channel.trim_end_matches(" - Topic").trim_end_matches("VEVO").trim_end_matches(" Official").trim();
    let quotes = ['"', '“', '”', ' '];
    let whole = |text: &str| if text.trim_matches(quotes).is_empty() { title.trim().to_owned() } else { text.trim_matches(quotes).to_owned() };
    for dash in [" - ", " – ", " — "] {
        if let Some((artist, song)) = clean.split_once(dash)
            && !artist.trim().is_empty()
            && !song.trim().is_empty()
        {
            return (whole(song), artist.trim().to_owned());
        }
    }
    (whole(&clean), channel.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(title: &str, channel: &str, id: &str, seconds: f64) -> Value {
        json!({"id": id, "title": title, "channel": channel, "duration": seconds,
            "thumbnails": [{"url": "https://i.ytimg.com/small.jpg"}, {"url": "https://i.ytimg.com/large.jpg"}]})
    }

    #[test]
    fn videos_become_songs_and_gone_ones_are_left_out() {
        let answer = json!({"title": "Fav", "entries": [
            entry("Low Roar - I'll Keep Coming (Official Video) [HD]", "Some Channel", "aU-qND5MqC8", 246.0),
            entry("Myth", "Beach House - Topic", "FuvWc3ToDHg", 258.6),
            {"id": "video-00001", "title": "[Deleted video]"},
        ]});
        let mut asked = String::new();
        let (name, songs) = playlist(&mut |what, _| { asked = what.to_owned(); Ok(answer.clone()) }, "PL1").unwrap();
        assert_eq!((name.as_str(), asked.as_str()), ("Fav", "https://www.youtube.com/playlist?list=PL1"));
        let shape: Vec<_> = songs.iter().map(|song| (song.title.as_str(), song.artists.as_str(), song.seconds)).collect();
        assert_eq!(shape, [("I'll Keep Coming", "Low Roar", 246), ("Myth", "Beach House", 259)]);
        assert_eq!((songs[1].cover.as_str(), songs[1].key().as_str()), ("https://i.ytimg.com/large.jpg", "youtube:FuvWc3ToDHg"));
    }

    #[test]
    fn names_lose_the_noise() {
        for (title, channel, want) in [
            ("Bad Apple!! (feat. nomico)", "Alstroemeria Records - Topic", ("Bad Apple!! (feat. nomico)", "Alstroemeria Records")),
            ("Song Name | Official Audio", "BandVEVO", ("Song Name", "Band")),
            ("(Official Video)", "Someone", ("(Official Video)", "Someone")),
            ("HDMI blues (live)", "Cables", ("HDMI blues (live)", "Cables")),
        ] {
            assert_eq!(named(title, channel), (want.0.to_owned(), want.1.to_owned()), "{title}");
        }
    }

    #[test]
    fn a_song_from_elsewhere_is_found_and_a_doubtful_one_marked() {
        let answer = json!({"entries": [
            entry("Dawn #shorts", "Ada", "video-00000", 31.0), entry("Dawn (Live)", "Ada", "video-00001", 180.0),
            entry("Dawn", "Ada", "video-00002", 211.0), entry("Dawn", "Ada - Topic", "video-00003", 181.0),
            entry("ADA-DAWN HQ sound", "Fan", "video-00004", 183.0), entry("Ada Dawn cover", "Bo", "video-00005", 180.0),
        ]});
        let song = Song { id: "abc".into(), title: "Dawn - 2011 Remaster".into(), artists: "Ada; Bo".into(), seconds: 180, ..Song::default() };
        let look = |song: &Song, not: &[&str]| {
            let not: Vec<String> = not.iter().map(|id| (*id).to_owned()).collect();
            find(&mut |_, _| Ok(answer.clone()), song, &not).unwrap().map(|found| (found.video, found.doubtful))
        };
        assert_eq!(look(&song, &[]), Some(("video-00003".into(), false)));
        // Turned down: the next best has another length.
        assert_eq!(look(&song, &["video-00003"]), Some(("video-00002".into(), true)));
        let plain = Song { title: "Dawn".into(), ..song.clone() };
        assert_eq!(look(&plain, &["video-00003", "video-00002"]), Some(("video-00004".into(), true)));
        assert_eq!(look(&plain, &["video-00003", "video-00002", "video-00004"]), None);
        assert_eq!(look(&Song { artists: "Cy".into(), ..song }, &[]), None);
    }

    #[test]
    fn links_are_told_apart() {
        let list = |id: &str| Some(Target::List(id.into()));
        let video = |id: &str| Some(Target::Video(id.into()));
        for (text, want) in [
            ("https://music.youtube.com/playlist?list=PLabc_1&si=x", list("PLabc_1")),
            ("https://www.youtube.com/watch?v=FuvWc3ToDHg&list=PLabc", list("PLabc")),
            ("https://music.youtube.com/watch?v=FuvWc3ToDHg&list=RDAMVMFuvWc3ToDHg", video("FuvWc3ToDHg")),
            ("youtu.be/FuvWc3ToDHg?si=1", video("FuvWc3ToDHg")),
            ("https://notyoutube.com/playlist?list=PLabc", None),
            ("beach house", None),
        ] {
            assert_eq!(read_link(text), want, "{text}");
        }
    }

    /// Asks the real service: `cargo test --lib youtube_live -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network and yt-dlp"]
    fn youtube_live() {
        let found = search(&mut ask, "Beach House Myth", Kind::Songs).unwrap().songs;
        println!("{:#?}", found[0]);
        assert!(found.len() > 5 && found[0].seconds > 60);
        let radio = radio(&mut ask, &found[0].video).unwrap();
        println!("radio of {}, second {} by {}", radio.len(), radio[1].title, radio[1].artists);
        println!("one: {:?}", video(&mut ask, &found[0].video).unwrap());
        let lists = search(&mut ask, "trip hop classics", Kind::Playlists).unwrap().lists;
        for list in lists.iter().take(2) {
            let (name, songs) = playlist(&mut ask, &list.id).unwrap();
            println!("{name}: {} songs, {}", songs.len(), list.detail);
        }
        for (title, artists, seconds) in [("Space Song", "Beach House", 320), ("Roads", "Portishead", 304), ("Creep", "Radiohead", 238), ("Joga", "Björk", 305)] {
            let song = Song { title: title.into(), artists: artists.into(), seconds, ..Song::default() };
            println!("{title}: {:?}", find(&mut ask, &song, &[]).unwrap());
        }
    }
}
