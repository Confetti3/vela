//! Music that is not here yet: albums, artists and covers from MusicBrainz and
//! the Cover Art Archive, and artists that go together from ListenBrainz.
//!
//! All three are open and need no account. MusicBrainz takes one request a
//! second, so answers are kept on disk and what is on screen goes first.

use crate::catalog::normalize;
use crate::wanted::{Song, encode};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

const DAY: u64 = 86_400;
/// How long an answer is good for.
const MONTH: Duration = Duration::from_secs(30 * DAY);
const TODAY: Duration = Duration::from_secs(DAY);
/// MusicBrainz turns many requests away when it is busy, and asks to be tried
/// again a second later. Often enough that this rarely runs out.
const TRIES: u32 = 20;
/// Artists asked about in one question.
const TOGETHER: usize = 40;
/// How ListenBrainz should compare artists. It knows them by this name only.
const ALGORITHM: &str = "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";

/// The server cannot be had right now, which passes by itself.
#[derive(Debug)]
pub struct Later(String);

impl std::fmt::Display for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Later {}

/// When MusicBrainz was last asked, by anyone here.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
/// Questions somebody is waiting for.
static URGENT: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release {
    pub id: String,
    pub title: String,
    /// Credits separated by `;`, as everywhere in Vela.
    pub artists: String,
    pub artist_id: String,
    /// As much of the first date as is known: `2015-08-28` or `2015`.
    pub date: String,
    /// An EP or a single.
    pub short: bool,
    /// Live, a collection, a soundtrack and the like.
    pub other: bool,
    /// How many editions there are, which tells the well-known ones.
    pub editions: u64,
}

impl Release {
    pub fn cover(&self) -> String {
        cover_name(&self.id)
    }
    pub fn year(&self) -> &str {
        self.date.get(..4).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// The album that stands for them, as there are no portraits.
    pub cover: String,
}

/// The heading of what an artist is best known for.
pub const ALBUMS: &str = "Albums";

/// Some findings under a heading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaf {
    pub title: String,
    pub people: Vec<Person>,
    pub releases: Vec<Release>,
}

/// The name an album's cover is kept under.
pub fn cover_name(id: &str) -> String {
    format!("mb-{id}")
}

pub fn cover_address(id: &str) -> String {
    format!("https://coverartarchive.org/release-group/{id}/front-500")
}

pub struct Catalog {
    folder: PathBuf,
    music: String,
    similar: String,
    pause: Duration,
    /// Somebody is looking at the page this is for.
    urgent: bool,
}

/// Counts a question as waited for until it is dropped.
struct Waiting;

impl Drop for Waiting {
    fn drop(&mut self) {
        URGENT.fetch_sub(1, Relaxed);
    }
}

impl Catalog {
    pub fn new(folder: PathBuf, urgent: bool) -> Self {
        Self {
            folder,
            music: "https://musicbrainz.org/ws/2/".into(),
            similar: "https://labs.api.listenbrainz.org/similar-artists/json".into(),
            pause: Duration::from_millis(1100),
            urgent,
        }
    }

    fn ask(&self, address: &str, good: Duration) -> Result<Value> {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in address.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        let kept = self.folder.join(format!("{hash:016x}.json"));
        let age = kept.metadata().and_then(|about| about.modified()).ok().and_then(|at| at.elapsed().ok());
        let read = || serde_json::from_slice(&std::fs::read(&kept).ok()?).ok();
        if age.is_some_and(|age| age < good)
            && let Some(answer) = read()
        {
            return Ok(answer);
        }
        match self.fetch(address) {
            Ok(answer) => {
                if let Err(error) = crate::store::write_atomic(&kept, &serde_json::to_vec(&answer)?) {
                    eprintln!("Vela catalog: {error:#}");
                }
                Ok(answer)
            }
            // An old answer is better than none.
            Err(error) => read().ok_or(error),
        }
    }

    fn fetch(&self, address: &str) -> Result<Value> {
        let _waiting = self.urgent.then(|| {
            URGENT.fetch_add(1, Relaxed);
            Waiting
        });
        let host = address.split('/').nth(2).unwrap_or(address).to_owned();
        for _ in 0..TRIES {
            if address.starts_with(&self.music) {
                self.queue();
            }
            let answer = crate::fetch::agent().get(address).call();
            let mut answer = answer.with_context(|| Later(format!("Could not reach {host}")))?;
            match answer.status().as_u16() {
                200 => return answer.body_mut().read_json().with_context(|| format!("{host} sent something else")),
                429 | 500..=599 => std::thread::sleep(self.pause),
                code => bail!("{host} answered {code}"),
            }
        }
        Err(Later(format!("{host} has too many visitors right now")).into())
    }

    /// Wait until it is this question's turn.
    fn queue(&self) {
        loop {
            if self.urgent || URGENT.load(Relaxed) == 0 {
                let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let wait = last.map_or(Duration::ZERO, |at| self.pause.saturating_sub(at.elapsed()));
                if wait.is_zero() {
                    *last = Some(Instant::now());
                    return;
                }
            }
            std::thread::sleep(self.pause / 10);
        }
    }

    fn groups(&self, query: &str, most: usize, good: Duration) -> Result<Vec<Release>> {
        let address = format!("{}release-group?query={}&limit={most}&fmt=json", self.music, encode(query));
        Ok(releases(&self.ask(&address, good)?))
    }

    /// Albums and artists for words somebody typed.
    pub fn search(&self, text: &str) -> Result<Leaf> {
        let words = words(text);
        if words.is_empty() {
            return Ok(Leaf::default());
        }
        let each: Vec<String> = words.iter().map(|word| format!("(releasegroup:{word} OR artist:{word})")).collect();
        let mut albums = self.groups(&format!("{} AND primarytype:(album OR ep)", each.join(" AND ")), 100, MONTH)?;
        // The best-known first; the sort keeps their order otherwise.
        albums.sort_by_key(|album| (album.other, std::cmp::Reverse(album.editions)));
        once_each(&mut albums);
        albums.truncate(60);
        let address = format!("{}artist?query={}&limit=8&fmt=json", self.music, encode(&format!("artist:({})", words.join(" AND "))));
        let mut people = people(&self.ask(&address, MONTH)?);
        for person in &mut people {
            if let Some(album) = albums.iter().find(|album| album.artist_id == person.id) {
                person.cover = album.cover();
            }
        }
        // Many bands share a word. Those with an album here are meant.
        people.sort_by_key(|person| person.cover.is_empty());
        Ok(Leaf { people, releases: albums, ..Leaf::default() })
    }

    /// The artist of exactly this name.
    fn named(&self, name: &str) -> Result<Option<Person>> {
        let address = format!("{}artist?query={}&limit=5&fmt=json", self.music, encode(&format!("artist:{}", phrase(name))));
        let found = people(&self.ask(&address, MONTH)?);
        Ok(found.into_iter().find(|person| normalize(&person.name) == normalize(name)))
    }

    pub fn person_named(&self, name: &str, tell: &mut dyn FnMut(&Person, Leaf)) -> Result<()> {
        let person = self.named(name)?.with_context(|| format!("MusicBrainz does not know {name}"))?;
        self.person(&person.id, tell)
    }

    /// Everything an artist made, and who is like them, told as it comes in.
    pub fn person(&self, id: &str, tell: &mut dyn FnMut(&Person, Leaf)) -> Result<()> {
        let mut made = Vec::new();
        for page in 0..3 {
            let address = format!(
                "{}release-group?artist={}&type=album%7Cep&release-group-status=website-default&inc=artist-credits&limit=100&offset={}&fmt=json",
                self.music,
                encode(id),
                page * 100
            );
            let answer = self.ask(&address, MONTH / 4)?;
            made.extend(releases(&answer));
            if answer["release-group-count"].as_u64().unwrap_or(0) <= (page + 1) * 100 {
                break;
            }
        }
        made.sort_by(|a, b| b.date.cmp(&a.date));
        let name = made.iter().find(|release| release.artist_id == id).map(|release| first(&release.artists).to_owned());
        let cover = made.iter().find(|release| !release.short && !release.other).map(Release::cover).unwrap_or_default();
        let person = Person { id: id.to_owned(), name: name.unwrap_or_default(), cover };
        // An EP of the album's name is most often a part of it.
        made.sort_by_key(|release| (release.other, release.short));
        once_each(&mut made);
        for (title, short, other) in [(ALBUMS, false, false), ("EPs", true, false), ("Live, collections and more", false, true)] {
            let fits = |release: &&Release| release.other == other && (other || release.short == short);
            let releases: Vec<Release> = made.iter().filter(fits).cloned().collect();
            if !releases.is_empty() {
                tell(&person, Leaf { title: title.into(), releases, ..Leaf::default() });
            }
        }
        // Without this the page is still worth showing.
        let alike = self.alike(id).unwrap_or_default();
        let known = self.best_known(&alike).unwrap_or_default();
        let mut like = Leaf { title: "People also play".into(), ..Leaf::default() };
        like.people = alike.into_iter().take(16).collect();
        for person in &mut like.people {
            person.cover = known.get(&person.id).map(Release::cover).unwrap_or_default();
        }
        if !like.people.is_empty() {
            tell(&person, like);
        }
        Ok(())
    }

    /// Artists the same people listen to, the closest first.
    fn alike(&self, id: &str) -> Result<Vec<Person>> {
        let answer = self.ask(&format!("{}?artist_mbids={}&algorithm={ALGORITHM}", self.similar, encode(id)), MONTH)?;
        let read = |value: &Value| {
            Some(Person { id: value["artist_mbid"].as_str()?.into(), name: value["name"].as_str()?.into(), ..Person::default() })
        };
        Ok(answer.as_array().into_iter().flatten().filter_map(read).filter(|person| person.id != id).collect())
    }

    /// The album with the most editions, for each artist.
    fn best_known(&self, artists: &[Person]) -> Result<HashMap<String, Release>> {
        let ids: Vec<&str> = artists.iter().take(TOGETHER / 2).map(|artist| artist.id.as_str()).collect();
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let query = format!("arid:({}) AND primarytype:album AND NOT secondarytype:*", ids.join(" OR "));
        let mut out: HashMap<String, Release> = HashMap::new();
        for album in self.groups(&query, 100, MONTH)? {
            let best = out.entry(album.artist_id.clone()).or_insert_with(|| album.clone());
            if album.editions > best.editions {
                *best = album;
            }
        }
        Ok(out)
    }

    /// An album and its songs, from the edition most others agree with.
    pub fn release(&self, id: &str) -> Result<(Release, Vec<Song>)> {
        let address = |status: &str| {
            let what = "inc=recordings+artist-credits+release-groups";
            format!("{}release?release-group={}&{what}{status}&limit=12&fmt=json", self.music, encode(id))
        };
        let mut answer = self.ask(&address("&status=official"), MONTH)?;
        if answer["releases"].as_array().is_none_or(Vec::is_empty) {
            answer = self.ask(&address(""), MONTH)?;
        }
        let editions: Vec<(&Value, Vec<Song>)> =
            answer["releases"].as_array().into_iter().flatten().map(|release| (release, songs(release))).collect();
        let alike = |count: usize| editions.iter().filter(|(_, songs)| songs.len() == count).count();
        let best = editions.iter().filter(|(_, songs)| !songs.is_empty()).max_by_key(|(release, songs)| {
            let timed = songs.iter().all(|song| song.seconds > 0);
            let date = release["date"].as_str().filter(|date| !date.is_empty()).unwrap_or("9999");
            (timed, alike(songs.len()), std::cmp::Reverse(songs.len()), std::cmp::Reverse(date))
        });
        let (release, songs) = best.context("MusicBrainz has no songs for this album")?;
        let mut about = read_release(&release["release-group"]).unwrap_or_default();
        about.id = id.to_owned();
        if about.artists.is_empty() {
            (about.artists, about.artist_id) = credits(release);
        }
        let place = |song: &Song| Song {
            album: about.title.clone(),
            album_id: about.cover(),
            cover: cover_address(id),
            ..song.clone()
        };
        Ok((about.clone(), songs.iter().map(place).collect()))
    }

    /// What to look into today. `played` are the listener's artists, most
    /// played first, `seeds` those to start from, and `known` all there are here.
    /// Findings are told as they come in.
    pub fn front(&self, played: &[String], seeds: &[String], known: &HashSet<String>, tell: &mut dyn FnMut(Leaf)) -> Result<()> {
        let mut trouble = None;
        if !played.is_empty() {
            match self.fresh(played) {
                Ok(releases) => tell(Leaf { title: "New from artists you play".into(), releases, ..Leaf::default() }),
                Err(error) if error.is::<Later>() => return Err(error),
                Err(error) => trouble = Some(error),
            }
        }
        let mut shown = HashSet::new();
        for seed in seeds {
            let mut look = || -> Result<Vec<Release>> {
                let Some(person) = self.named(seed)? else { return Ok(Vec::new()) };
                let mut alike = self.alike(&person.id)?;
                alike.retain(|other| !known.contains(&normalize(&other.name)) && shown.insert(other.id.clone()));
                let best = self.best_known(&alike)?;
                Ok(alike.iter().filter_map(|other| best.get(&other.id).cloned()).collect())
            };
            match look() {
                Ok(releases) => tell(Leaf { title: format!("Because you play {seed}"), releases, ..Leaf::default() }),
                Err(error) if error.is::<Later>() => return Err(error),
                Err(error) => trouble = Some(error),
            }
        }
        trouble.map_or(Ok(()), Err)
    }

    fn fresh(&self, played: &[String]) -> Result<Vec<Release>> {
        let names: Vec<String> = played.iter().take(TOGETHER).map(|name| phrase(name)).collect();
        let day = |back: i64| crate::dates::iso(crate::dates::now() - back * DAY as i64)[..10].to_owned();
        let query = format!(
            "artist:({}) AND firstreleasedate:[{} TO {}] AND primarytype:(album OR ep) AND NOT secondarytype:*",
            names.join(" OR "),
            day(240),
            day(0)
        );
        let theirs: HashSet<String> = played.iter().map(|name| normalize(name)).collect();
        let mut out = self.groups(&query, 100, TODAY)?;
        out.retain(|release| crate::shelf::credited(&release.artists).any(|name| theirs.contains(&normalize(name))));
        out.sort_by(|a, b| b.date.cmp(&a.date));
        once_each(&mut out);
        out.truncate(30);
        Ok(out)
    }

    /// Where the cover of an album somebody has can be found.
    pub fn cover_of(&self, artist: &str, album: &str) -> Result<Option<String>> {
        let bare = plain_title(album);
        let query = format!("releasegroup:{} AND artist:{}", phrase(bare), phrase(first(artist)));
        let mut found = self.groups(&query, 10, MONTH)?;
        let same = |release: &Release| normalize(plain_title(&release.title)) == normalize(bare);
        found.retain(same);
        found.sort_by_key(|release| (release.other, std::cmp::Reverse(release.editions)));
        Ok(found.first().map(|release| cover_address(&release.id)))
    }
}

/// Delete answers nobody has asked for in a while.
pub fn forget_old(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let age = entry.metadata().and_then(|about| about.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > MONTH * 2) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn first(artists: &str) -> &str {
    crate::shelf::credited(artists).next().unwrap_or(artists)
}

/// Without "(Deluxe Edition)" and the like.
pub fn plain_title(title: &str) -> &str {
    let end = title.find([' ', '(', '[']).and_then(|_| title.find(" (").into_iter().chain(title.find(" [")).min());
    end.map_or(title, |end| &title[..end]).trim()
}

/// Words the search cannot mistake for its own signs.
fn words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    // In small letters, as AND, OR and NOT are signs too.
    words.map(str::to_lowercase).take(12).collect()
}

fn phrase(text: &str) -> String {
    format!("\"{}\"", text.replace(['"', '\\'], " ").trim())
}

/// One of each title and artist, the first one.
fn once_each(releases: &mut Vec<Release>) {
    let mut seen = HashSet::new();
    releases.retain(|release| seen.insert((normalize(&release.title), normalize(first(&release.artists)))));
}

fn credits(value: &Value) -> (String, String) {
    let credits = value["artist-credit"].as_array();
    let names: Vec<&str> = credits.into_iter().flatten().filter_map(|credit| credit["name"].as_str()).collect();
    (names.join("; "), value["artist-credit"][0]["artist"]["id"].as_str().unwrap_or_default().to_owned())
}

fn read_release(value: &Value) -> Option<Release> {
    let (artists, artist_id) = credits(value);
    Some(Release {
        id: value["id"].as_str()?.into(),
        title: value["title"].as_str()?.into(),
        artists,
        artist_id,
        date: value["first-release-date"].as_str().unwrap_or_default().into(),
        short: value["primary-type"].as_str() != Some("Album"),
        other: value["secondary-types"].as_array().is_some_and(|types| !types.is_empty()),
        editions: value["count"].as_u64().unwrap_or(0),
    })
}

fn releases(answer: &Value) -> Vec<Release> {
    answer["release-groups"].as_array().into_iter().flatten().filter_map(read_release).collect()
}

fn people(answer: &Value) -> Vec<Person> {
    let read = |value: &Value| Some(Person { id: value["id"].as_str()?.into(), name: value["name"].as_str()?.into(), ..Person::default() });
    answer["artists"].as_array().into_iter().flatten().filter_map(read).collect()
}

/// The songs on every disc that is not a film.
fn songs(release: &Value) -> Vec<Song> {
    let discs = release["media"].as_array().into_iter().flatten();
    let heard = discs.filter(|disc| !["DVD", "Blu-ray", "VHS"].iter().any(|film| disc["format"].as_str().is_some_and(|kind| kind.contains(film))));
    let read = |track: &Value| {
        Some(Song {
            title: track["title"].as_str()?.into(),
            artists: credits(track).0,
            seconds: track["length"].as_u64().unwrap_or(0).div_ceil(1000),
            ..Song::default()
        })
    };
    heard.flat_map(|disc| disc["tracks"].as_array().into_iter().flatten()).filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth::tests::server;

    fn catalog(base: &str, folder: &Path) -> Catalog {
        Catalog { music: format!("{base}/"), similar: format!("{base}/alike"), pause: Duration::from_millis(5), ..Catalog::new(folder.into(), true) }
    }

    fn group(id: &str, title: &str, artist: &str, date: &str, count: u32) -> String {
        format!(
            r#"{{"id":"{id}","title":"{title}","first-release-date":"{date}","primary-type":"Album","count":{count},
            "artist-credit":[{{"name":"{artist}","artist":{{"id":"id-{artist}","name":"{artist}"}}}}]}}"#
        )
    }

    #[test]
    fn a_busy_server_is_asked_again_and_an_answer_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let (base, _) = server(move |_, _| match count.fetch_add(1, Relaxed) {
            0 | 1 => (503, "", String::new()),
            _ => (200, "", format!(r#"{{"release-groups":[{},{}]}}"#, group("live", "Bloom (Live)", "Ada", "2013", 9), group("b", "Bloom", "Ada", "2012", 3))),
        });
        let catalog = catalog(&base, folder.path());
        let cover = catalog.cover_of("Ada; Bo", "Bloom (Deluxe Edition)").unwrap();
        assert!(cover.is_some());
        assert_eq!(catalog.cover_of("Ada; Bo", "Bloom (Deluxe Edition)").unwrap(), cover);
        assert_eq!(asked.load(Relaxed), 3);
        assert_eq!(catalog.cover_of("Ada", "Another").unwrap(), None);
    }

    #[test]
    fn a_server_that_stays_busy_is_left_for_later() {
        let folder = tempfile::tempdir().unwrap();
        let (base, _) = server(|_, _| (503, "", String::new()));
        let front = |base: &str| catalog(base, folder.path()).front(&["Ada".into()], &["Ada".into()], &HashSet::new(), &mut |_| {});
        assert!(front(&base).unwrap_err().is::<Later>());
        let away = front("http://127.0.0.1:9").unwrap_err();
        assert!(away.is::<Later>(), "{away:#}");
    }

    #[test]
    fn the_front_leaves_out_who_is_known_and_takes_each_ones_best() {
        let folder = tempfile::tempdir().unwrap();
        let today = crate::dates::iso(crate::dates::now())[..10].to_owned();
        let (base, _) = server(move |what, _| {
            let body = if what.contains("/artist?") {
                r#"{"artists":[{"id":"id-Ada","name":"Ada"}]}"#.to_owned()
            } else if what.contains("/alike") {
                r#"[{"artist_mbid":"id-Bo","name":"Bo"},{"artist_mbid":"id-Cy","name":"Cy"}]"#.to_owned()
            } else if what.contains("firstreleasedate") {
                format!(r#"{{"release-groups":[{},{}]}}"#, group("n", "New", "Ada", &today, 1), group("x", "Else", "Ada Band", &today, 1))
            } else {
                format!(r#"{{"release-groups":[{},{}]}}"#, group("c1", "Small", "Cy", "1999", 2), group("c2", "Big", "Cy", "2001", 20))
            };
            (200, "", body)
        });
        let mut leaves = Vec::new();
        let known = HashSet::from(["ada".to_owned(), "bo".to_owned()]);
        catalog(&base, folder.path()).front(&["Ada".into()], &["Ada".into()], &known, &mut |leaf| leaves.push(leaf)).unwrap();
        let titles = |leaf: &Leaf| leaf.releases.iter().map(|release| release.title.clone()).collect::<Vec<_>>();
        assert_eq!((leaves[0].title.as_str(), titles(&leaves[0])), ("New from artists you play", vec!["New".to_owned()]));
        assert_eq!((leaves[1].title.as_str(), titles(&leaves[1])), ("Because you play Ada", vec!["Big".to_owned()]));
    }

    #[test]
    fn an_album_has_the_songs_most_editions_agree_on() {
        let folder = tempfile::tempdir().unwrap();
        let (base, _) = server(|_, _| {
            let track = |title: &str, ms: &str| format!(r#"{{"title":"{title}","length":{ms},"artist-credit":[{{"name":"Ada"}},{{"name":"Bo"}}]}}"#);
            let edition = |date: &str, tracks: &[String]| {
                format!(
                    r#"{{"date":"{date}","release-group":{},"media":[{{"format":"CD","tracks":[{}]}},{{"format":"DVD-Video","tracks":[{}]}}]}}"#,
                    group("g", "Record", "Ada", "2010", 1),
                    tracks.join(","),
                    track("Film", "1")
                )
            };
            let (a, b, c) = (track("One", "60400"), track("Two", "61000"), track("Extra", "1000"));
            let body = [edition("2020", &[a.clone(), b.clone(), c]), edition("2011", &[a.clone(), b.clone()]), edition("2010", &[a, track("Two", "null")]), ];
            (200, "", format!(r#"{{"releases":[{},{}]}}"#, body.join(","), edition("2012", &[track("One", "60400"), b])))
        });
        let (about, songs) = catalog(&base, folder.path()).release("g").unwrap();
        assert_eq!((about.title.as_str(), about.year(), about.artist_id.as_str()), ("Record", "2010", "id-Ada"));
        assert_eq!(songs.iter().map(|song| (song.title.as_str(), song.seconds)).collect::<Vec<_>>(), [("One", 61), ("Two", 61)]);
        assert_eq!((songs[0].artists.as_str(), songs[0].album.as_str(), songs[0].album_id.as_str()), ("Ada; Bo", "Record", "mb-g"));
    }

    #[test]
    fn what_is_typed_cannot_steer_the_search() {
        assert_eq!(words("AC/DC: NOT (live)*"), ["ac", "dc", "not", "live"]);
        assert_eq!(phrase("The \"Best\" \\"), "\"The  Best\"");
        assert_eq!([plain_title("Bloom (Deluxe)"), plain_title("(What's the Story)"), plain_title("X [EP] (a)")], ["Bloom", "(What's the Story)", "X"]);
    }

    /// The real thing: `cargo test --lib discover_live -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network"]
    fn discover_live() {
        let folder = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(folder.path().into(), true);
        let start = Instant::now();
        let show = |leaf: &Leaf| {
            let albums: Vec<String> = leaf.releases.iter().take(8).map(|r| format!("{} - {} {}", r.artists, r.title, r.year())).collect();
            let people: Vec<&str> = leaf.people.iter().take(8).map(|person| person.name.as_str()).collect();
            println!("[{:.0} s] {} ({}): {}; {}", start.elapsed().as_secs_f32(), leaf.title, leaf.releases.len(), albums.join(" | "), people.join(", "));
        };
        show(&catalog.search("beach house bloom").unwrap());
        let mut leaves = Vec::new();
        let mut tell = |_: &Person, leaf: Leaf| {
            show(&leaf);
            leaves.push(leaf);
        };
        catalog.person_named("Beach House", &mut tell).unwrap();
        let album = leaves[0].releases.iter().find(|release| release.title == "Bloom").unwrap();
        let (about, songs) = catalog.release(&album.id).unwrap();
        println!("[{:.0} s] {about:?}", start.elapsed().as_secs_f32());
        songs.iter().for_each(|song| println!("  {} {}", song.title, song.seconds));
        let played = ["Beach House", "Mac DeMarco", "Portishead"].map(String::from);
        catalog.front(&played, &played[1..], &HashSet::new(), &mut |leaf| show(&leaf)).unwrap();
        println!("[{:.0} s] {:?}", start.elapsed().as_secs_f32(), catalog.cover_of("Portishead", "Dummy").unwrap());
        assert!(songs.len() > 8);
    }
}
