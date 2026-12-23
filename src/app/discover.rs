//! Finding music that is not here yet: the Discover page, whole albums and
//! artists from the open catalog, and covers for albums that have none.

use super::pages::Card;
use super::*;
use crate::wanted::Song;
use crate::discover::{ALBUMS, Catalog, Later, Leaf, Person, Release, cover_address, cover_name, plain_title};
use egui::{ScrollArea, Sense};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Artists the front page starts from each day, out of the most played.
const SEEDS: usize = 4;

/// A question to the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Ask {
    /// The Discover page, on this day.
    Front(i64),
    Search(String),
    Release(String),
    Person(String),
    /// An artist of the library, by name.
    Named(String),
    /// An album of the library, by its key.
    Album(String),
    /// Which albums the downloaded songs are from that do not say.
    Homes,
}

enum News {
    Leaf(Leaf),
    Person(Person, Leaf),
    Release(Box<Release>, Vec<Song>),
    /// The album of the song with this key.
    Home(String, Release),
    Done(Option<anyhow::Error>),
}

/// How long to leave a server alone that has no time.
const REST: Duration = Duration::from_secs(60);

struct Problem {
    text: String,
    /// When it is worth another try without being told to.
    again: Option<Instant>,
}

#[derive(Default)]
struct Findings {
    leaves: Vec<Leaf>,
    /// Who it is about, for an artist.
    person: Person,
    done: bool,
    problem: Option<Problem>,
    /// To be asked anew. What is known stays until there is something new.
    again: bool,
    old: bool,
}

/// The cover ID of an album, and the address of its cover.
type Place = (String, String);
/// Titles of a few songs by an artist, under their normalized name.
type Titles = HashMap<String, Vec<String>>;
/// An album whose cover is looked for: its cover ID, artist, title and songs.
type Wish = (String, String, String, Titles);

pub(super) struct Discover {
    sender: Sender<(Ask, News)>,
    news: Receiver<(Ask, News)>,
    found: HashMap<Ask, Findings>,
    /// Albums that were shown or opened, for their names, and their songs.
    releases: HashMap<String, Release>,
    songs: HashMap<String, Vec<usize>>,
    people: HashMap<String, String>,
    /// Which albums those of the library are, by key.
    wholes: HashMap<String, String>,
    /// Every downloaded song was asked about that has no album.
    pub(super) housed: bool,
    /// Play this album as soon as its songs are known.
    pub(super) play: Option<String>,
    typed: Option<(String, Instant)>,
    wished: HashSet<String>,
    /// Newest last, as what is on screen now matters more. None while nobody
    /// works on them.
    wishes: std::sync::Arc<std::sync::Mutex<(Vec<Wish>, bool)>>,
    covers: (Sender<Place>, Receiver<Place>),
}

impl Default for Discover {
    fn default() -> Self {
        let (sender, news) = channel();
        Self {
            sender,
            news,
            found: HashMap::new(),
            releases: HashMap::new(),
            songs: HashMap::new(),
            people: HashMap::new(),
            wholes: HashMap::new(),
            housed: false,
            play: None,
            typed: None,
            wished: HashSet::new(),
            wishes: Default::default(),
            covers: channel(),
        }
    }
}

impl Discover {
    /// Answers or covers are still on their way.
    pub(super) fn busy(&self) -> bool {
        let covers = self.wishes.lock().is_ok_and(|wishes| wishes.1);
        covers || self.found.values().any(|found| !found.done)
    }
    pub(super) fn release(&self, id: &str) -> Option<&Release> {
        self.releases.get(id)
    }
    pub(super) fn songs(&self, id: &str) -> Option<&Vec<usize>> {
        self.songs.get(id)
    }
    /// All songs of an album of the library, once they are known.
    pub(super) fn whole(&self, key: &str) -> Option<&Vec<usize>> {
        self.songs.get(self.wholes.get(key)?)
    }
    pub(super) fn person(&self, id: &str) -> &str {
        self.people.get(id).map_or("", String::as_str)
    }
}

impl VelaApp {
    // ---- Asking ------------------------------------------------------------

    /// Ask the catalog, unless that was done already.
    pub(super) fn look_up(&mut self, ask: Ask, ctx: &egui::Context) {
        if !self.settings.look_up || self.discover.found.get(&ask).is_some_and(|found| !found.again) {
            return;
        }
        let before = self.discover.found.remove(&ask).unwrap_or_default();
        self.discover.found.insert(ask.clone(), Findings { leaves: before.leaves, person: before.person, old: true, ..Findings::default() });
        let (played, seeds, known) = match ask {
            Ask::Front(day) => self.taste(day),
            _ => Default::default(),
        };
        let album = match &ask {
            Ask::Album(key) => self.shelf.find(key).map(|album| (self.lead_of(album), album.name.clone(), album.cover.clone())),
            _ => None,
        }
        .unwrap_or_default();
        let titles = match &ask {
            Ask::Front(_) => self.titles_by(&seeds),
            Ask::Named(name) => self.titles_by(std::slice::from_ref(name)),
            Ask::Album(_) => self.titles_by(std::slice::from_ref(&album.0)),
            _ => Titles::new(),
        };
        let homeless = if ask == Ask::Homes { self.homeless() } else { Vec::new() };
        let (sender, ctx, folder) = (self.discover.sender.clone(), ctx.clone(), self.paths.catalog());
        std::thread::spawn(move || {
            let mut catalog = Catalog::new(folder, ask != Ask::Homes);
            catalog.songs = titles;
            let send = |news| {
                let _ = sender.send((ask.clone(), news));
                ctx.request_repaint();
            };
            let mut person = |person: &Person, leaf| send(News::Person(person.clone(), leaf));
            let result = match &ask {
                Ask::Front(_) => catalog.front(&played, &seeds, &known, &mut |leaf| send(News::Leaf(leaf))),
                Ask::Search(text) => catalog.search(text).map(|leaf| send(News::Leaf(leaf))),
                Ask::Release(id) => catalog.release(id).map(|(about, songs)| send(News::Release(Box::new(about), songs))),
                Ask::Person(id) => catalog.person(id, &mut person),
                Ask::Homes => {
                    let mut result = Ok(());
                    for (key, artist, title) in homeless {
                        match catalog.home_of(&artist, &title) {
                            Ok(album) => album.into_iter().for_each(|album| send(News::Home(key.clone(), album))),
                            Err(error) => result = Err(error),
                        }
                    }
                    result
                }
                Ask::Album(_) => {
                    let (artist, name, cover) = &album;
                    // Songs from the catalog say themselves which album it is.
                    let whole = match cover.strip_prefix("mb-") {
                        Some(id) => catalog.release(id).map(Some),
                        None if artist.is_empty() || name.is_empty() => Ok(None),
                        None => catalog.whole(artist, name),
                    };
                    whole.map(|whole| whole.into_iter().for_each(|(about, songs)| send(News::Release(Box::new(about), songs))))
                }
                Ask::Named(name) => catalog.person_named(name, &mut person),
            };
            send(News::Done(result.err()));
        });
    }

    /// Downloaded songs that do not say which album they are from, as those
    /// found on YouTube: their key, artist and title.
    fn homeless(&self) -> Vec<(String, String, String)> {
        let songs = self.wanted.songs.iter().map(|song| (song.key(), song));
        let lost = songs.filter(|(key, song)| song.album.is_empty() && !song.artists.is_empty() && self.wanted.found.contains_key(key));
        lost.map(|(key, song)| (key, song.artists.clone(), song.title.clone())).collect()
    }

    /// Put songs on the albums they turned out to be from.
    fn house(&mut self, homes: Vec<(String, Release)>) {
        let mut moved: HashMap<String, String> = HashMap::new();
        for (key, album) in homes {
            let Some(track) = self.ids.get(&key).copied() else { continue };
            let cover = album.cover();
            self.artwork.offer(&cover, &cover_address(&album.id));
            for song in self.wanted.songs.iter_mut().filter(|song| song.key() == key) {
                (song.album, song.album_id, song.cover) = (album.title.clone(), cover.clone(), cover_address(&album.id));
            }
            let track = &mut self.library.tracks[track];
            track.album = album.title;
            moved.insert(std::mem::replace(&mut track.album_id, cover.clone()), cover);
        }
        if moved.is_empty() {
            return;
        }
        self.save_wanted();
        self.reindex();
        // Whoever looks at such an album goes along with it.
        for page in self.back.iter_mut().chain(&mut self.forward).chain([&mut self.page]) {
            if let Page::Album(key) = page
                && let Some(cover) = moved.get(key)
            {
                key.clone_from(cover);
            }
        }
    }

    /// Whose album it is: the first name that is on every song.
    fn lead_of(&self, album: &shelf::Album) -> String {
        let Some(track) = album.tracks.iter().chain(&album.rest).next() else { return album.artist.clone() };
        let mut names = shelf::credited(&self.library.tracks[*track].artists);
        names.find(|name| album.artist.contains(name)).unwrap_or(&album.artist).to_owned()
    }

    /// Titles of a few songs these artists made alone.
    fn titles_by(&self, names: &[String]) -> Titles {
        let mut titles: Titles = names.iter().map(|name| (normalize(name), Vec::new())).collect();
        for track in &self.library.tracks {
            if let Some(titles) = titles.get_mut(&normalize(&track.artists)).filter(|titles| titles.len() < 3) {
                titles.push(track.title.clone());
            }
        }
        titles
    }

    /// The listener's artists, those to start from today, and all names here.
    fn taste(&self, day: i64) -> (Vec<String>, Vec<String>, HashSet<String>) {
        // Songs without a file count too: most of an imported library.
        let mut played: HashMap<String, (String, u64)> = HashMap::new();
        for (index, track) in self.library.tracks.iter().enumerate() {
            if self.discover_only(index) {
                continue;
            }
            for name in shelf::credited(&track.artists) {
                let entry = played.entry(normalize(name)).or_insert_with(|| (name.to_owned(), 0));
                entry.1 += self.fondness(index);
            }
        }
        let known = played.keys().cloned().collect();
        let mut ranked: Vec<(String, u64)> = played.into_values().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let names: Vec<String> = ranked.into_iter().map(|(name, _)| name).filter(|name| normalize(name) != "various artists").take(40).collect();
        // Other artists each day, from the sixteen most played.
        let circle = names.len().min(16);
        let start = usize::try_from(day).unwrap_or(0) * SEEDS;
        let seeds = (0..SEEDS.min(circle)).map(|at| names[(start + at) % circle].clone()).collect();
        (names, seeds, known)
    }

    /// A song that was only looked at here.
    fn discover_only(&self, track: usize) -> bool {
        self.seen_song(track).is_some()
    }

    pub(super) fn update_discover(&mut self, ctx: &egui::Context) {
        if self.settings.look_up && !std::mem::replace(&mut self.discover.housed, true) && !self.homeless().is_empty() {
            self.discover.found.remove(&Ask::Homes);
            self.look_up(Ask::Homes, ctx);
        }
        let mut homes = Vec::new();
        while let Ok((cover, address)) = self.discover.covers.1.try_recv() {
            self.artwork.offer(&cover, &address);
        }
        while let Ok((ask, news)) = self.discover.news.try_recv() {
            match news {
                News::Leaf(leaf) => self.take_leaf(&ask, leaf),
                News::Home(key, album) => homes.push((key, album)),
                News::Person(person, leaf) => {
                    self.discover.people.insert(person.id.clone(), person.name.clone());
                    if let Some(found) = self.discover.found.get_mut(&ask) {
                        found.person = person;
                    }
                    self.take_leaf(&ask, leaf);
                }
                News::Release(about, songs) => {
                    let id = about.id.clone();
                    self.take_releases(std::slice::from_ref(&*about));
                    let own = match &ask {
                        Ask::Album(key) => self.shelf.find(key).map(|album| [&album.tracks[..], &album.rest].concat()),
                        _ => None,
                    }
                    .unwrap_or_default();
                    let tracks = self.place_beside(songs, &own);
                    // An album with none of these songs is another one.
                    if let Ask::Album(key) = &ask
                        && own.iter().any(|track| tracks.contains(track))
                    {
                        self.discover.wholes.insert(key.clone(), id.clone());
                    }
                    self.discover.songs.insert(id.clone(), tracks.clone());
                    self.list.rows_key = 0;
                    if self.discover.play.take_if(|wanted| *wanted == id).is_some() {
                        let origin = Origin { key: Page::Release(id).key(), name: about.title.clone() };
                        self.act(Action::Play { tracks, at: 0, origin, shuffle: false });
                    }
                }
                News::Done(problem) => {
                    let problem = problem.map(|error| {
                        let again = error.downcast_ref::<Later>().map(|later| (later.to_string(), Instant::now() + REST));
                        let (text, again) = again.map_or_else(|| (format!("{error:#}"), None), |(text, at)| (text, Some(at)));
                        eprintln!("Vela catalog: {ask:?}: {error:#}");
                        Problem { text, again }
                    });
                    if let (Some(problem), Ask::Release(id)) = (&problem, &ask)
                        && self.discover.play.take_if(|wanted| wanted == id).is_some()
                    {
                        self.toast(problem.text.clone());
                    }
                    if let Some(found) = self.discover.found.get_mut(&ask) {
                        found.done = true;
                        found.problem = problem;
                    }
                }
            }
            ctx.request_repaint();
        }
        if !homes.is_empty() {
            self.house(homes);
        }
    }

    fn take_leaf(&mut self, ask: &Ask, leaf: Leaf) {
        self.take_releases(&leaf.releases);
        for person in &leaf.people {
            self.discover.people.insert(person.id.clone(), person.name.clone());
            if let Some(id) = person.cover.strip_prefix("mb-") {
                self.artwork.offer(&person.cover, &cover_address(id));
            }
        }
        if let Some(found) = self.discover.found.get_mut(ask) {
            if std::mem::take(&mut found.old) {
                found.leaves.clear();
            }
            found.leaves.push(leaf);
        }
    }

    fn take_releases(&mut self, releases: &[Release]) {
        for release in releases {
            self.artwork.offer(&release.cover(), &cover_address(&release.id));
            self.discover.releases.insert(release.id.clone(), release.clone());
        }
    }

    // ---- Covers --------------------------------------------------------------

    /// Look for the cover of an album that is on screen without one.
    pub(super) fn wish_cover(&mut self, ctx: &egui::Context, cover: &str) {
        let own = ["mb-", "yt-"].iter().any(|start| cover.starts_with(start));
        if !self.settings.look_up || cover.is_empty() || own || !self.artwork.absent(cover) || !self.discover.wished.insert(cover.to_owned()) {
            return;
        }
        let Some(track) = self.library.tracks.iter().find(|track| track.album_id == cover) else { return };
        let album = self.shelf.album(cover).map(|album| &self.shelf.albums[album]);
        // One guest on the first song does not make it the guest's album.
        let artist = album.map(|album| self.lead_of(album)).filter(|artist| artist != "Various artists");
        let artist = artist.unwrap_or_else(|| track.artists.clone());
        let titles = Titles::from([(normalize(shelf::credited(&artist).next().unwrap_or_default()), vec![track.title.clone()])]);
        let wish = (cover.to_owned(), artist, track.album.clone(), titles);
        if wish.1.is_empty() || wish.2.is_empty() {
            return;
        }
        let wishes = self.discover.wishes.clone();
        {
            let mut list = wishes.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            list.0.push(wish);
            if std::mem::replace(&mut list.1, true) {
                return;
            }
        }
        let (sender, ctx, folder) = (self.discover.covers.0.clone(), ctx.clone(), self.paths.catalog());
        std::thread::spawn(move || {
            let mut catalog = Catalog::new(folder, false);
            loop {
                let next = {
                    let mut list = wishes.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let next = list.0.pop();
                    list.1 = next.is_some();
                    next
                };
                let Some((cover, artist, album, titles)) = next else { return };
                catalog.songs = titles;
                match catalog.cover_of(&artist, &album) {
                    Ok(Some(address)) => {
                        if sender.send((cover, address)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    Ok(None) => {}
                    Err(error) => eprintln!("Vela covers: {error:#}"),
                }
            }
        });
    }

    // ---- Pages ---------------------------------------------------------------

    fn release_card(&self, release: &Release) -> Card {
        let year = release.year();
        let artists = release.artists.replace(';', ",");
        Card {
            page: Page::Release(release.id.clone()),
            title: release.title.clone(),
            detail: if year.is_empty() { artists } else { format!("{year}  /  {artists}") },
            covers: vec![release.cover()],
            round: false,
        }
    }

    fn release_cards(&self, releases: &[Release]) -> Vec<Card> {
        releases.iter().map(|release| self.release_card(release)).collect()
    }

    fn person_cards(&self, people: &[Person]) -> Vec<Card> {
        let card = |person: &Person| Card {
            // An artist who is here has a page with the listener's own songs.
            page: match self.shelf.artist(&person.name) {
                Some(artist) => Page::Artist(self.shelf.artists[artist].name.clone()),
                None => Page::Person(person.id.clone()),
            },
            title: person.name.clone(),
            detail: "Artist".into(),
            covers: vec![person.cover.clone()],
            round: true,
        };
        people.iter().map(card).collect()
    }

    fn leaf_cards(&self, leaf: &Leaf) -> Vec<Card> {
        [self.person_cards(&leaf.people), self.release_cards(&leaf.releases)].concat()
    }

    pub(super) fn draw_discover(&mut self, ui: &mut Ui, palette: &Palette) {
        let ask = Ask::Front(dates::day(dates::now()));
        self.look_up(ask.clone(), ui.ctx());
        ScrollArea::vertical().id_salt("page-discover").content_margin(SHORE).auto_shrink(false).show(ui, |ui| {
            self.draw_banner(ui, "Discover", "Albums and artists that are not in your library", palette);
            self.catalog_switches(ui, palette);
            let leaves = self.leaves(&ask);
            for leaf in &leaves {
                let cards = self.leaf_cards(leaf);
                self.draw_shelf(ui, &leaf.title, None, cards, palette);
            }
            let empty = leaves.iter().all(|leaf| leaf.releases.is_empty() && leaf.people.is_empty());
            self.draw_progress(ui, &ask, empty, "Play or like a few songs first, and there is something to start from", palette);
        });
    }

    pub(super) fn draw_person(&mut self, ui: &mut Ui, id: &str, palette: &Palette) {
        let ask = Ask::Person(id.to_owned());
        self.look_up(ask.clone(), ui.ctx());
        let name = self.discover.person(id).to_owned();
        ScrollArea::vertical().id_salt(("page-person", id)).content_margin(SHORE).auto_shrink(false).show(ui, |ui| {
            self.draw_banner(ui, &name, "Artist", palette);
            self.catalog_switches(ui, palette);
            let leaves = self.leaves(&ask);
            self.draw_leaves(ui, &leaves, palette);
            self.draw_progress(ui, &ask, leaves.is_empty(), "MusicBrainz has no albums by them", palette);
        });
    }

    /// Below an album's songs: more by whoever made it.
    pub(super) fn draw_release_rest(&mut self, ui: &mut Ui, id: &str, palette: &Palette) {
        let ask = Ask::Release(id.to_owned());
        self.look_up(ask.clone(), ui.ctx());
        self.catalog_switches(ui, palette);
        let ready = self.discover.songs(id).is_some();
        self.draw_progress(ui, &ask, !ready, "MusicBrainz has no songs for this album", palette);
        self.draw_more_by(ui, id, palette);
    }

    /// Below the songs of an album of the library: what is left to find out,
    /// and more by whoever made it.
    pub(super) fn draw_album_rest(&mut self, ui: &mut Ui, key: &str, palette: &Palette) {
        let ask = Ask::Album(key.to_owned());
        self.look_up(ask.clone(), ui.ctx());
        self.draw_progress(ui, &ask, false, "", palette);
        if let Some(id) = self.discover.wholes.get(key).cloned() {
            self.draw_more_by(ui, &id, palette);
        }
    }

    fn draw_more_by(&mut self, ui: &mut Ui, id: &str, palette: &Palette) {
        let ready = self.discover.songs(id).is_some();
        let Some(release) = self.discover.release(id).filter(|release| ready && !release.artist_id.is_empty()).cloned() else { return };
        let more = Ask::Person(release.artist_id.clone());
        self.look_up(more.clone(), ui.ctx());
        let leaves = self.leaves(&more);
        let person = Page::Person(release.artist_id.clone());
        let name = shelf::credited(&release.artists).next().unwrap_or_default().to_owned();
        self.discover.people.entry(release.artist_id.clone()).or_insert_with(|| name.clone());
        for (at, leaf) in leaves.iter().enumerate() {
            let mut cards = self.leaf_cards(leaf);
            cards.retain(|card| card.page != Page::Release(id.to_owned()));
            let title = if at == 0 && leaf.people.is_empty() { format!("More by {name}") } else { leaf.title.clone() };
            self.draw_shelf(ui, &title, (at == 0).then(|| person.clone()), cards, palette);
        }
        self.draw_progress(ui, &more, false, "", palette);
    }

    /// Below an artist's songs here: the albums that are not.
    pub(super) fn draw_artist_rest(&mut self, ui: &mut Ui, name: &str, palette: &Palette) {
        let ask = Ask::Named(name.to_owned());
        self.look_up(ask.clone(), ui.ctx());
        let person = self.discover.found.get(&ask).map(|found| found.person.id.clone()).unwrap_or_default();
        let index = self.shelf.artist(name);
        let here: HashSet<String> = index
            .iter()
            .flat_map(|artist| &self.shelf.artists[*artist].albums)
            .map(|album| normalize(plain_title(&self.shelf.albums[*album].name)))
            .collect();
        for (at, mut leaf) in self.leaves(&ask).into_iter().enumerate() {
            leaf.releases.retain(|release| !here.contains(&normalize(plain_title(&release.title))));
            let title = if leaf.title == ALBUMS { "Albums you do not have" } else { &leaf.title };
            let cards = self.leaf_cards(&leaf);
            self.draw_shelf(ui, title, (at == 0).then(|| Page::Person(person.clone())), cards, palette);
        }
        if self.settings.look_up {
            self.draw_progress(ui, &ask, false, "", palette);
        }
    }

    /// The search page's look at the whole catalog.
    pub(super) fn draw_found(&mut self, ui: &mut Ui, palette: &Palette) {
        self.catalog_switches(ui, palette);
        let text = self.query.trim().to_owned();
        let ask = Ask::Search(normalize(&text));
        // Wait for a pause in the typing.
        if self.discover.typed.as_ref().is_none_or(|(typed, _)| *typed != text) {
            self.discover.typed = Some((text, Instant::now()));
        }
        let settled = self.discover.typed.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(600));
        if settled {
            self.look_up(ask.clone(), ui.ctx());
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        let leaves = self.leaves(&ask);
        self.draw_leaves(ui, &leaves, palette);
        let empty = leaves.iter().all(|leaf| leaf.releases.is_empty() && leaf.people.is_empty());
        self.draw_progress(ui, &ask, empty, "No album or artist has that name", palette);
    }

    fn leaves(&self, ask: &Ask) -> Vec<Leaf> {
        self.discover.found.get(ask).map(|found| found.leaves.clone()).unwrap_or_default()
    }

    /// Artists in a row, then albums as a wall of covers.
    fn draw_leaves(&mut self, ui: &mut Ui, leaves: &[Leaf], palette: &Palette) {
        for leaf in leaves {
            let title = if leaf.title.is_empty() { "Artists" } else { &leaf.title };
            let cards = self.person_cards(&leaf.people);
            self.draw_shelf(ui, title, None, cards, palette);
            if !leaf.releases.is_empty() {
                let title = if leaf.title.is_empty() { "Albums" } else { &leaf.title };
                self.section_title(ui, title, palette);
                let cards = self.release_cards(&leaf.releases);
                self.draw_wall(ui, cards.len(), palette, |_, at| cards[at].clone());
            }
        }
    }

    /// A line while the catalog is asked, or about what went wrong.
    fn draw_progress(&mut self, ui: &mut Ui, ask: &Ask, empty: bool, nothing: &str, palette: &Palette) {
        if !self.settings.look_up {
            return;
        }
        let state = self.discover.found.get(ask).map(|found| (found.done, &found.problem));
        let (text, again) = match state {
            Some((true, Some(Problem { text, again: None }))) => (text.clone(), true),
            Some((true, Some(Problem { text, again: Some(at) }))) => {
                let left = at.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    // Asked anew with the next picture.
                    self.ask_again(ask);
                    ui.ctx().request_repaint();
                    return;
                }
                ui.ctx().request_repaint_after(left.min(Duration::from_secs(1)));
                (format!("{text}. Vela tries again in {} seconds", left.as_secs() + 1), true)
            }
            Some((true, None)) if empty => (nothing.to_owned(), false),
            Some((true, None)) => return,
            _ => ("Asking MusicBrainz. This can take a moment the first time".to_owned(), false),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
        let area = content_rect(ui);
        widgets::text(ui, pos2(area.left(), rect.center().y), &text, theme::regular(14.0), palette.muted, area.width() - 140.0);
        if again {
            let place = Rect::from_center_size(pos2(area.right() - 60.0, rect.center().y), vec2(120.0, 38.0));
            if widgets::Cell::new("Try again").text("Try again").show(ui, place, ("again", ask), palette).clicked() {
                self.ask_again(ask);
            }
        }
    }

    fn ask_again(&mut self, ask: &Ask) {
        if let Some(found) = self.discover.found.get_mut(ask) {
            found.again = true;
        }
    }

    /// What has to be on before albums from the catalog can be shown and heard.
    fn catalog_switches(&mut self, ui: &mut Ui, palette: &Palette) {
        let tube = self.wanted.tube || self.settings.through == Through::YouTube;
        if self.settings.look_up && tube {
            return;
        }
        let area = content_rect(ui);
        let indent = area.left() - ui.max_rect().left();
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            ui.add_space(indent);
            ui.vertical(|ui| {
                ui.set_width(area.width().min(720.0));
                if !self.settings.look_up {
                    self.catalog_toggle(ui, palette);
                }
                if !tube {
                    self.tube_toggle(ui, palette);
                }
            });
        });
    }

    pub(super) fn catalog_toggle(&mut self, ui: &mut Ui, palette: &Palette) {
        let mut on = self.settings.look_up;
        let detail = "Names of artists, albums and songs go to MusicBrainz, the Cover Art Archive and ListenBrainz";
        if widgets::toggle(ui, &mut on, "Look up covers and new music", detail, palette) {
            self.settings.look_up = on;
            self.discover.wished.clear();
            self.persist();
        }
    }

    /// Play an album as soon as its songs are known.
    pub(super) fn play_release(&mut self, id: String, ctx: &egui::Context) {
        let ask = Ask::Release(id.clone());
        if self.discover.found.get(&ask).is_some_and(|found| found.problem.is_some()) {
            self.discover.found.remove(&ask);
        }
        self.discover.play = Some(id);
        self.look_up(ask, ctx);
        self.toast("Getting the songs of this album");
    }

    pub(super) fn release_hero(&self, id: &str) -> (String, Vec<String>) {
        let detail = self.discover.release(id).map(|release| {
            let year = if release.year().is_empty() { String::new() } else { format!("  ·  {}", release.year()) };
            format!("{}{year}", release.artists.replace(';', ","))
        });
        (detail.unwrap_or_default(), vec![cover_name(id)])
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::rig;
    use super::*;

    #[test]
    fn an_album_from_the_catalog_opens_and_plays_like_any_other() {
        let mut rig = rig(Settings { look_up: false, ..Settings::default() });
        rig.app.wanted.tube = true;
        let ask = Ask::Search("record".into());
        rig.app.discover.found.insert(ask.clone(), Findings::default());
        let release = Release { id: "g".into(), title: "Record".into(), artists: "Ada; Bo".into(), date: "2010".into(), ..Release::default() };
        let send = |rig: &super::super::tests::Rig, ask: &Ask, news| rig.app.discover.sender.send((ask.clone(), news)).unwrap();
        send(&rig, &ask, News::Leaf(Leaf { releases: vec![release.clone()], ..Leaf::default() }));
        send(&rig, &ask, News::Done(None));
        rig.frame(vec![]);
        assert_eq!(rig.app.page_name(&Page::Release("g".into())), "Record");
        let song = |title: &str| Song { title: title.into(), artists: "Ada".into(), album: "Record".into(), album_id: "mb-g".into(), seconds: 200, ..Song::default() };
        rig.app.discover.play = Some("g".into());
        send(&rig, &Ask::Release("g".into()), News::Release(Box::new(release), vec![song("New"), song("Newer")]));
        rig.app.open(Page::Release("g".into()));
        rig.frame(vec![]);
        rig.frame(vec![]);
        let tracks = rig.app.page_tracks();
        assert_eq!(tracks.len(), 2);
        assert_eq!((rig.app.queue.tracks(), rig.app.origin.name.as_str()), (&tracks[..], "Record"));
        // Only what was heard or kept is remembered.
        assert!(rig.app.discover_only(tracks[1]));
    }

    #[test]
    fn a_busy_catalog_is_asked_again_by_itself() {
        let mut rig = rig(Settings::default());
        rig.app.settings.look_up = true;
        let ask = Ask::Front(dates::day(dates::now()));
        let problem = |again| Some(Problem { text: "Busy".into(), again: Some(again) });
        let found = |again| Findings { done: true, problem: problem(again), ..Findings::default() };
        rig.app.discover.found.insert(ask.clone(), found(Instant::now() + REST));
        rig.app.open(Page::Discover);
        rig.frame(vec![]);
        assert!(rig.app.discover.found[&ask].done);
        rig.app.discover.found.insert(ask.clone(), found(Instant::now()));
        rig.frame(vec![]);
        assert!(rig.app.discover.found[&ask].again);
    }

    #[test]
    fn a_song_from_youtube_moves_to_its_album() {
        let mut rig = rig(Settings::default());
        let song = Song { title: "Seven".into(), artists: "Dee".into(), video: "video-00002".into(), album_id: "yt-video-00002".into(), seconds: 200, ..Song::default() };
        let track = rig.app.place_songs(vec![song])[0];
        let key = rig.app.library.tracks[track].id.clone();
        let file = rig._folder.path().join("data/downloads/Dee - Seven.wav");
        crate::files::tests::silence(&file, 200, None);
        rig.app.downloaded(vec![crate::files::Link { key: key.clone(), path: file, seconds: 200 }], Vec::new(), &[]);
        assert_eq!(rig.app.homeless(), [(key.clone(), "Dee".to_owned(), "Seven".to_owned())]);
        rig.app.open(Page::Album("yt-video-00002".into()));
        rig.frame(vec![]);
        let album = Release { id: "h".into(), title: "Harbour".into(), artists: "Dee".into(), ..Release::default() };
        rig.app.discover.sender.send((Ask::Homes, News::Home(key, album))).unwrap();
        rig.frame(vec![]);
        assert_eq!(rig.app.page, Page::Album("mb-h".into()));
        assert_eq!((rig.app.page_name(&rig.app.page), rig.app.page_tracks()), ("Harbour".to_owned(), vec![track]));
        assert!(rig.app.homeless().is_empty());
        assert_eq!(Wanted::load(&rig.app.paths.wanted()).songs.iter().filter(|song| song.album == "Harbour").count(), 1);
    }

    #[test]
    fn an_album_with_some_songs_here_shows_all_of_them() {
        let mut rig = rig(Settings::default());
        rig.app.wanted.tube = true;
        let artist = rig.app.shelf.artist("Ada").unwrap();
        let first = rig.app.shelf.artists[artist].albums.iter().find(|album| rig.app.shelf.albums[**album].name == "First").copied().unwrap();
        let (key, own) = (rig.app.shelf.albums[first].key.clone(), rig.app.shelf.albums[first].tracks.clone());
        let ask = Ask::Album(key.clone());
        let song = |title: &str| Song { title: title.into(), artists: "Ada".into(), album: "First".into(), album_id: "mb-f".into(), seconds: 200, ..Song::default() };
        let about = Release { id: "f".into(), title: "First".into(), artists: "Ada".into(), ..Release::default() };
        let mut tell = |songs: Vec<Song>| {
            rig.app.discover.sender.send((ask.clone(), News::Release(Box::new(about.clone()), songs))).unwrap();
            rig.app.open(Page::Album(key.clone()));
            rig.frame(vec![]);
            rig.frame(vec![]);
            rig.app.page_tracks()
        };
        // Another album of the same name changes nothing.
        assert_eq!(tell(vec![song("Else")]), own);
        let rows = tell(vec![song("Zero"), song("Two"), song("Three more")]);
        let titles: Vec<&str> = rows.iter().map(|track| rig.app.library.tracks[*track].title.as_str()).collect();
        // In the album's order, and what only the listener has at the end.
        assert_eq!(titles, ["Zero", "Two", "Three more", "One"]);
        assert!(own.iter().all(|track| rows.contains(track)));
        assert_eq!(rig.app.tracks_of(&Page::Album(key)), own);
    }

    /// From the catalog to sound, muted.
    #[test]
    #[ignore = "needs the network and yt-dlp"]
    fn an_album_plays_live() {
        let mut rig = rig(Settings { volume: 0.0, ..Settings::default() });
        rig.app.settings.look_up = true;
        rig.app.wanted.tube = true;
        let page = Page::Release("f1390eec-a192-4d96-9943-bbc42a819588".into());
        let ctx = rig.ctx.clone();
        rig.app.apply(Action::PlayPage(page.clone()), &ctx);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(150) && !(rig.app.player.is_playing() && rig.app.position() > 1.0) {
            rig.app.tick(&ctx);
            rig.frame(vec![]);
            std::thread::sleep(Duration::from_millis(30));
        }
        let current = rig.app.current().map(|track| rig.app.library.tracks[track].clone());
        println!("{:.0} s: {} songs, {current:?}", start.elapsed().as_secs_f32(), rig.app.queue.tracks().len());
        assert!(rig.app.player.is_playing());
    }

    #[test]
    fn other_artists_every_day_out_of_the_most_played() {
        let rig = rig(Settings::default());
        let (names, seeds, known) = rig.app.taste(0);
        assert_eq!((names[0].as_str(), known.len()), ("Ada", 3));
        assert_eq!(seeds.len(), 3);
        assert_ne!(seeds[0], rig.app.taste(1).1[0]);
    }
}
