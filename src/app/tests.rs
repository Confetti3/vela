//! Interface tests, driven without a window.

use super::*;
use arrivals::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Vec2};

mod arrivals;
mod folders;
mod kept_out;
mod parts;

pub(super) struct Rig {
    pub(super) app: VelaApp,
    pub(super) ctx: egui::Context,
    size: Vec2,
    pub(super) _folder: tempfile::TempDir,
}

/// Six songs by three artists, one shared credit, and one imported playlist.
pub(super) fn rig(settings: Settings) -> Rig {
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("library");
    let songs = [
        "Ada/First/One.mp3",
        "Ada/First/Two.mp3",
        "Ada/Second/Three.mp3",
        "Bo; Ada/Shared/Four.mp3",
        "Bo/Alone/Five.mp3",
        "Cy/Far/Six.mp3",
    ];
    for song in songs {
        let path = library.join(song);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, []).unwrap();
    }
    std::fs::create_dir_all(library.join("_playlists")).unwrap();
    std::fs::write(
        library.join("_playlists/Trip.m3u8"),
        "#EXTM3U\n../Ada/First/One.mp3\n../Bo/Alone/Five.mp3\n../Cy/Far/Six.mp3\n",
    )
    .unwrap();
    let catalog = folder.path().join("catalog");
    std::fs::create_dir_all(&catalog).unwrap();
    std::fs::write(
        catalog.join("spotify_unique_tracks.csv"),
        "track,artists,album,duration,track_id,album_id\n",
    )
    .unwrap();
    let config = AppConfig {
        data_root: folder.path().to_owned(),
        ..Default::default()
    };
    let paths = folder.path().join("data/settings.json");
    let mut app = VelaApp::new(config, settings, paths).unwrap();
    assert!(app.wanted.tube, "on for a new listener");
    // Off here, so that a test says so when it wants songs from there.
    app.wanted.tube = false;
    // No test asks a server for anything.
    app.settings.look_up = false;
    app.settings.updates = false;
    // The songs are empty files, which would be left out once they are read.
    app.durations = None;
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, theme::Scripts::default());
    egui_extras::install_image_loaders(&ctx);
    Rig {
        app,
        ctx,
        size: vec2(1280.0, 800.0),
        _folder: folder,
    }
}

impl Rig {
    pub(super) fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ctx
            .run_ui(input, |ui| app.render(ui))
            .drop_without_applying_deltas();
    }

    /// Where a piece of text is drawn, and what the frame puts on the clipboard.
    fn look(&mut self, words: &str, events: Vec<Event>) -> (Option<Pos2>, Vec<String>) {
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == words => Some(text.visual_bounding_rect().center()),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, words)),
                _ => None,
            }
        }
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let output = self.ctx.run_ui(input, |ui| app.render(ui));
        let place = output.shapes.iter().find_map(|clipped| find(&clipped.shape, words));
        let copied = output.platform_output.commands.iter().filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
        let copied = copied.collect();
        output.drop_without_applying_deltas();
        (place, copied)
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    fn button(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn track(&self, title: &str) -> usize {
        let find = |track: &crate::TrackRef| track.title == title;
        self.app.library.tracks.iter().position(find).unwrap()
    }

    fn trip(&self) -> String {
        self.app.playlists[0].key.clone()
    }

    fn titles(&self, key: &str) -> Vec<&str> {
        let playlist = self.app.playlist(key).unwrap();
        playlist
            .tracks
            .iter()
            .map(|track| self.app.library.tracks[*track].title.as_str())
            .collect()
    }
}

#[test]
fn every_page_draws_at_every_size_and_theme() {
    let mut rig = rig(Settings::default());
    let pages = [
        Page::Home,
        Page::Discover,
        Page::Release("none".into()),
        Page::Person("none".into()),
        Page::Search,
        Page::Liked,
        Page::Songs,
        Page::Playlists,
        Page::Artists,
        Page::Albums,
        Page::Artist("Ada".into()),
        Page::Album(rig.app.shelf.albums[0].key.clone()),
        Page::Playlist(rig.trip()),
        Page::Sky,
        Page::Logbook,
        Page::Profile,
        Page::Import,
        Page::Missing,
        Page::Hidden,
        Page::Folder(String::new()),
        Page::Folder("Ada".into()),
        Page::Folder("Ada/First".into()),
        Page::Settings,
    ];
    rig.app.queue.start_with_seed_at(0, &[0, 1, 2, 3], 0, false, 1);
    for theme in [Theme::Dark, Theme::Light] {
        rig.app.settings.theme = theme;
        for size in [vec2(720.0, 520.0), vec2(1280.0, 800.0), vec2(2560.0, 1300.0)] {
            rig.size = size;
            for panel in [SidePanel::Closed, SidePanel::Queue, SidePanel::Lyrics] {
                rig.app.settings.panel = panel;
                for page in &pages {
                    rig.app.open(page.clone());
                    rig.frame(vec![]);
                    rig.frame(vec![]);
                    assert_eq!(rig.app.page, *page);
                }
            }
            for visual in 0..stage::VISUALS.len() {
                rig.app.settings.visual = visual;
                rig.app.stage = true;
                rig.frame(vec![]);
            }
            rig.app.stage = false;
        }
    }
    rig.app.mini = Some(rig.size);
    rig.size = stage::MINI_SIZE;
    rig.frame(vec![]);
}

#[test]
fn shared_credits_belong_to_each_artist() {
    let rig = rig(Settings::default());
    let shelf = &rig.app.shelf;
    let shared = rig.track("Four");
    for name in ["Ada", "Bo"] {
        let artist = shelf.artist(name).unwrap();
        assert!(shelf.artists[artist].tracks.contains(&shared), "{name}");
    }
    assert!(shelf.artist("Bo; Ada").is_none());
}

#[test]
fn navigation_keeps_a_history() {
    let mut rig = rig(Settings::default());
    rig.frame(vec![]);
    rig.key(Key::Num3, Modifiers::COMMAND);
    assert_eq!(rig.app.page, Page::Songs);
    rig.key(Key::Num7, Modifiers::COMMAND);
    assert_eq!(rig.app.page, Page::Sky);
    rig.key(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(rig.app.page, Page::Songs);
    rig.key(Key::ArrowRight, Modifiers::ALT);
    assert_eq!(rig.app.page, Page::Sky);
}

#[test]
fn editing_an_imported_playlist_leaves_its_file_alone_and_can_be_undone() {
    let mut rig = rig(Settings::default());
    let file = rig._folder.path().join("library/_playlists/Trip.m3u8");
    let original = std::fs::read(&file).unwrap();
    let key = rig.trip();
    let ctx = rig.ctx.clone();
    let two = rig.track("Two");

    rig.app.apply(Action::AddTo(key.clone(), vec![two]), &ctx);
    assert_eq!(rig.titles(&key), ["One", "Five", "Six", "Two"]);
    rig.app.apply(Action::MoveRows(key.clone(), vec![3], 0), &ctx);
    assert_eq!(rig.titles(&key), ["Two", "One", "Five", "Six"]);
    rig.app.apply(Action::RemoveRows(key.clone(), vec![1, 2]), &ctx);
    assert_eq!(rig.titles(&key), ["Two", "Six"]);
    assert_eq!(rig.app.playlists.len(), 1, "the original is replaced, not doubled");

    let undo = rig.app.toast.as_ref().unwrap().undo.clone().unwrap();
    rig.app.apply(undo, &ctx);
    assert_eq!(rig.titles(&key), ["Two", "One", "Five", "Six"]);
    rig.app.apply(Action::RevertPlaylist(key.clone()), &ctx);
    assert_eq!(rig.titles(&rig.trip()), ["One", "Five", "Six"]);

    rig.app.apply(Action::DeletePlaylist(rig.trip()), &ctx);
    assert!(rig.app.playlists.is_empty());
    rig.app.apply(Action::RestoreHidden, &ctx);
    assert_eq!(rig.app.playlists.len(), 1);
    assert_eq!(std::fs::read(&file).unwrap(), original);
}

#[test]
fn likes_are_newest_first_and_survive_a_restart() {
    let mut rig = rig(Settings::default());
    let ctx = rig.ctx.clone();
    let (one, six) = (rig.track("One"), rig.track("Six"));
    rig.app.apply(Action::Like(vec![one], true), &ctx);
    rig.app.apply(Action::Like(vec![six], true), &ctx);
    assert_eq!(rig.app.liked_rows, [six, one]);
    rig.app.save_now();
    let saved = Settings::load_from(&rig.app.paths.settings);
    assert_eq!(saved.favorites.len(), 2);
    rig.app.apply(Action::Like(vec![six], false), &ctx);
    assert_eq!(rig.app.liked_rows, [one]);
}

#[test]
fn filter_and_sort_change_the_view_but_not_the_playlist() {
    let mut rig = rig(Settings::default());
    let key = rig.trip();
    rig.app.open(Page::Playlist(key.clone()));
    rig.frame(vec![]);
    assert_eq!(rig.app.list.rows, [0, 1, 2]);
    rig.app.list.column = Column::Title;
    rig.frame(vec![]);
    assert_eq!(rig.app.list.rows, [1, 0, 2], "Five, One, Six");
    rig.app.list.filter = "cy".into();
    rig.frame(vec![]);
    assert_eq!(rig.app.list.rows, [2]);
    assert_eq!(rig.titles(&key), ["One", "Five", "Six"]);
}

#[test]
fn keys_select_and_remove_playlist_rows() {
    let mut rig = rig(Settings::default());
    let key = rig.trip();
    rig.app.open(Page::Playlist(key.clone()));
    rig.frame(vec![]);
    rig.key(Key::A, Modifiers::COMMAND);
    assert_eq!(rig.app.list.selected.len(), 3);
    rig.app.list.selected.remove(&0);
    rig.key(Key::Delete, Modifiers::NONE);
    assert_eq!(rig.titles(&key), ["One"]);
}

#[test]
fn typing_in_the_palette_does_not_trigger_player_keys() {
    let mut rig = rig(Settings::default());
    rig.frame(vec![]);
    rig.key(Key::K, Modifiers::COMMAND);
    assert!(rig.app.palette_state.is_open());
    rig.frame(vec![]);
    let shuffle = rig.app.queue.shuffle_enabled();
    rig.frame(vec![
        Event::Text("sky".into()),
        Event::Key {
            key: Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
    ]);
    assert_eq!(rig.app.queue.shuffle_enabled(), shuffle);
    rig.key(Key::Enter, Modifiers::NONE);
    assert_eq!(rig.app.page, Page::Sky);
    assert!(!rig.app.palette_state.is_open());
}

#[test]
fn right_click_opens_a_menu_and_selects_the_row() {
    let mut rig = rig(Settings::default());
    rig.app.open(Page::Songs);
    rig.frame(vec![]);
    rig.frame(vec![]);
    // The first row starts below the header, buttons and column titles.
    let row = topbar::HEIGHT + 224.0 + 48.0 + 34.0 + 27.0;
    rig.button(pos2(700.0, row), PointerButton::Secondary);
    assert_eq!(rig.app.list.selected.len(), 1);
    assert!(egui::Popup::is_any_open(&rig.ctx));
}

#[test]
fn a_song_that_cannot_play_keeps_the_queue() {
    let mut rig = rig(Settings::default());
    rig.app.queue.start_with_seed_at(0, &[0, 1], 0, false, 1);
    let ctx = rig.ctx.clone();
    rig.app.apply(
        Action::Play {
            tracks: vec![2, 3],
            at: 0,
            origin: Origin::default(),
            shuffle: false,
        },
        &ctx,
    );
    assert_eq!(rig.app.queue.tracks(), [0, 1]);
    assert!(rig.app.toast.is_some());
}

#[test]
fn the_queue_returns_after_a_restart() {
    let mut rig = rig(Settings::default());
    rig.app.queue.start_with_seed_at(1, &[0, 1, 2], 1, false, 1);
    rig.app.origin = Origin {
        key: "songs".into(),
        name: "All songs".into(),
    };
    rig.app.resume_at = Some(42.0);
    rig.app.save_now();
    rig.app.queue.clear();
    rig.app.settings = Settings::load_from(&rig.app.paths.settings);
    rig.app.restore_session();
    assert_eq!(rig.app.queue.tracks(), [0, 1, 2]);
    assert_eq!((rig.app.queue.position(), rig.app.position()), (1, 42.0));
    assert_eq!(rig.app.origin.name, "All songs");
}

#[test]
fn drift_extends_a_finished_queue_without_repeating() {
    let mut rig = rig(Settings::default());
    rig.app.queue.start_with_seed_at(0, &[0], 0, false, 1);
    for length in 2..=6 {
        assert!(rig.app.extend_with_drift());
        assert_eq!(rig.app.queue.len(), length);
    }
    let unique: HashSet<_> = rig.app.queue.tracks().iter().collect();
    assert_eq!(unique.len(), 6);
    assert!(!rig.app.extend_with_drift(), "every song was used");
    rig.app.settings.drift = false;
    assert!(!rig.app.extend_with_drift());
}

#[test]
fn a_broken_library_export_does_not_block_loading() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    std::fs::create_dir(&root).unwrap();
    let unique = temp.path().join("unique.csv");
    let json = temp.path().join("library.json");
    std::fs::write(
        &unique,
        "track,artists,album,duration,track_id,album_id\nSong,Artist,Album,3:00,id,\n",
    )
    .unwrap();
    std::fs::write(&json, "not valid JSON").unwrap();
    let library = load_collection(&root, &unique, &json).unwrap();
    assert!(library.tracks.is_empty() && library.playlists.is_empty());
}

/// Press, let go and type, each in its own frame as a hand would.
#[test]
fn a_click_anywhere_in_the_search_box_lets_you_type() {
    let mut failed = Vec::new();
    for (width, slip) in [(1280.0, 0.0), (760.0, 0.0), (1280.0, 12.0)] {
        for across in [0.03, 0.2, 0.5, 0.7] {
            for y in [4.0, 26.0, 46.0] {
                let mut rig = rig(Settings::default());
                rig.size = vec2(width, 700.0);
                rig.frame(vec![]);
                rig.frame(vec![]);
                let field = rig.app.search_box;
                let at = Pos2::new(field.left() + field.width() * across, y);
                let click = |rig: &mut Rig| {
                    // Long enough after the last one not to be a double click.
                    for _ in 0..60 {
                        rig.frame(vec![]);
                    }
                    let end = at + vec2(slip, 0.0);
                    let button = |pos, pressed| Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    rig.frame(vec![Event::PointerMoved(at)]);
                    rig.frame(vec![button(at, true)]);
                    rig.frame(vec![Event::PointerMoved(end)]);
                    rig.frame(vec![button(end, false)]);
                };
                click(&mut rig);
                for letter in ["a", "d", "a"] {
                    rig.frame(vec![Event::Text(letter.into())]);
                }
                let first = rig.app.query.clone();
                // Clicking again keeps what is there.
                click(&mut rig);
                rig.frame(vec![Event::Text("x".into())]);
                let second = rig.app.query.clone();
                if first != "ada" || (slip == 0.0 && second.len() != 4) {
                    failed.push((width, slip, across, y, first, second));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn dragged_edges_stay_where_they_are_let_go() {
    let mut rig = rig(Settings::default());
    rig.frame(vec![]);
    rig.frame(vec![]);
    let drag = |rig: &mut Rig, from: Pos2, to: Pos2| {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        rig.frame(vec![Event::PointerMoved(from)]);
        rig.frame(vec![button(from, true)]);
        for step in 1..=6 {
            rig.frame(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 6.0))]);
        }
        rig.frame(vec![button(to, false)]);
        rig.frame(vec![]);
        rig.frame(vec![]);
    };
    // The library, by its right edge.
    let edge = rig.app.drifts.page;
    drag(&mut rig, Pos2::new(edge, 400.0), Pos2::new(edge + 110.0, 400.0));
    assert!((rig.app.drifts.page - edge - 110.0).abs() < 8.0, "{edge} to {}", rig.app.drifts.page);
    // The sea on Home, by its foot.
    let x = rig.app.drifts.page + 300.0;
    let window = 800.0 - topbar::HEIGHT - player_bar::HEIGHT;
    let foot = topbar::HEIGHT + (window * 0.32_f32).clamp(150.0, 260.0) - 0.5;
    drag(&mut rig, Pos2::new(x, foot), Pos2::new(x, foot + 90.0));
    assert!((rig.app.settings.sea_height - (foot + 90.0 - topbar::HEIGHT)).abs() < 8.0, "{}", rig.app.settings.sea_height);
}

#[test]
fn the_catalogue_lists_what_is_here_before_the_rest() {
    let mut rig = rig(Settings::default());
    rig.app.bring_aboard(&cargo());
    let (gone, lost) = (rig.track("Gone"), rig.track("Lost"));
    // A song of an album that is here comes after those with files.
    let (key, album) = rig.app.shelf.albums.iter().map(|a| (a.key.clone(), a)).find(|(_, a)| a.rest.contains(&lost)).unwrap();
    let here = album.tracks.len();
    rig.app.open(Page::Album(key));
    let tracks = rig.app.page_tracks();
    assert!(tracks[..here].iter().all(|track| rig.app.playable(*track)));
    assert_eq!(tracks[here..], [lost]);
    // An album with nothing here has a page of its own, and is no album of
    // the library.
    let far = rig.app.shelf.far.iter().find(|a| a.rest.contains(&gone)).unwrap().key.clone();
    assert!(rig.app.shelf.album(&far).is_none());
    for page in [Page::Albums, Page::Album(far)] {
        rig.app.open(page);
        rig.frame(vec![]);
        rig.frame(vec![]);
    }
    assert_eq!((rig.app.page_tracks(), rig.app.page_name(&rig.app.page)), (vec![gone], "First".to_owned()));
}

#[test]
fn any_folder_can_be_the_library() {
    use crate::files::tests::silence;
    let folder = tempfile::tempdir().unwrap();
    let music = folder.path().join("My music");
    silence(&music.join("Ada/First/01 - One.wav"), 2, None);
    silence(&music.join("Ada/First/02 - Two.wav"), 2, None);
    let paths = folder.path().join("data/settings.json");
    let mut settings = Settings::default();
    settings.session.tracks = vec!["kept".into()];
    let app = VelaApp::new(AppConfig::default(), settings, paths.clone()).unwrap();
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, theme::Scripts::default());
    egui_extras::install_image_loaders(&ctx);
    let mut rig = Rig { app, ctx, size: vec2(1280.0, 800.0), _folder: folder };
    let settle = |rig: &mut Rig| {
        for _ in 0..400 {
            rig.frame(vec![]);
            if rig.app.harbour.work().is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the folder was never read");
    };

    // Nothing is known at first, and asking does not lose the last session.
    assert!(rig.look("Choose your music folder", vec![]).0.is_some());
    rig.app.save_now();
    assert_eq!(Settings::load_from(&paths).session.tracks, ["kept"]);

    // A folder without music is refused, and not remembered.
    rig.app.choose_music(rig._folder.path().join("data"));
    settle(&mut rig);
    assert!(rig.app.waiting.is_some() && rig.app.harbour.problem().unwrap().contains("no music"));
    assert_eq!(rig.app.settings.music, None);

    rig.app.choose_music(music.clone());
    settle(&mut rig);
    assert!(rig.app.waiting.is_none());
    assert_eq!((rig.app.files.len(), rig.app.page.clone()), (2, Page::Home));
    assert_eq!(rig.app.library.tracks[0].artists, "Ada");
    assert_eq!(Settings::load_from(&paths).music, Some(music.clone()));

    // New songs join when asked for, and at the next start.
    silence(&music.join("Bo/Next/Three.wav"), 2, None);
    rig.app.read_again();
    settle(&mut rig);
    assert_eq!(rig.app.files.len(), 3);
    silence(&music.join("Bo/Next/Four.wav"), 2, None);
    rig.app = VelaApp::new(AppConfig::default(), Settings::load_from(&paths), paths.clone()).unwrap();
    settle(&mut rig);
    assert_eq!(rig.app.files.len(), 4);

    // With the folder gone Vela asks again, and still knows where it was.
    std::fs::rename(&music, music.with_file_name("Elsewhere")).unwrap();
    rig.app = VelaApp::new(AppConfig::default(), Settings::load_from(&paths), paths.clone()).unwrap();
    settle(&mut rig);
    assert!(rig.app.waiting.is_some() && rig.app.harbour.problem().is_some());
    rig.app.save_now();
    assert_eq!(Settings::load_from(&paths).music, Some(music));
}

#[test]
fn an_export_picked_by_hand_is_still_an_export() {
    let rig = rig(Settings::default());
    let root = rig._folder.path();
    let export = landing::Place::Export { root: root.join("library"), catalog: root.join("catalog") };
    assert_eq!(rig.app.place, export);
    for picked in [root.to_owned(), root.join("library")] {
        let settings = Settings { music: Some(picked), ..Settings::default() };
        assert_eq!(landing::Place::of(&AppConfig::default(), &settings), export);
    }
}

/// How long pages of a real library take to open and to redraw. Only reads.
/// `VELA_LOOK=<folder> cargo test --release --lib pages_live -- --ignored --nocapture`
#[test]
#[ignore = "needs a library in VELA_LOOK"]
fn pages_live() {
    let mut rig = rig(Settings::default());
    let config = AppConfig { data_root: std::env::var_os("VELA_LOOK").unwrap().into(), ..Default::default() };
    let start = Instant::now();
    rig.app = VelaApp::new(config, Settings::default(), rig._folder.path().join("look/settings.json")).unwrap();
    println!("start {:.0} ms, {} songs", start.elapsed().as_secs_f32() * 1000.0, rig.app.library.tracks.len());
    let bare = |cover: &String| (cover.is_empty(), rig.app.artwork.path(cover).is_none());
    let covers: Vec<(bool, bool)> = rig.app.shelf.albums.iter().map(|album| bare(&album.cover)).collect();
    let count = |test: fn(&(bool, bool)) -> bool| covers.iter().filter(|cover| test(cover)).count();
    println!("{} albums, {} without a cover, {} of them without an ID", covers.len(), count(|c| c.1), count(|c| c.0));
    let artist = rig.app.shelf.artists[0].name.clone();
    let album = rig.app.shelf.albums[0].key.clone();
    let list = rig.app.playlists[0].key.clone();
    let pages = [
        Page::Home, Page::Songs, Page::Liked, Page::Albums, Page::Artists, Page::Playlists, Page::Artist(artist), Page::Album(album),
        Page::Playlist(list), Page::Sky, Page::Logbook, Page::Profile, Page::Import, Page::Missing, Page::Settings, Page::Search,
    ];
    let time = |rig: &mut Rig| {
        let start = Instant::now();
        rig.frame(Vec::new());
        start.elapsed().as_secs_f32() * 1000.0
    };
    for page in pages {
        rig.app.open(page.clone());
        if page == Page::Search {
            rig.app.set_query("a".into());
        }
        let first = time(&mut rig);
        let mut rest: Vec<f32> = (0..60).map(|_| time(&mut rig)).collect();
        rest.sort_by(f32::total_cmp);
        println!("{:<44} opens {first:6.1} ms, then {:5.2}, worst {:6.1}", page.key(), rest[30], rest[59]);
    }
    for (name, act) in [("play", 0), ("next", 1), ("save", 2), ("reindex", 3)] {
        let start = Instant::now();
        match act {
            0 => rig.app.play_list(&(0..rig.app.library.tracks.len()).collect::<Vec<_>>(), 5, Origin::default(), false),
            1 => rig.app.next(),
            2 => rig.app.save_now(),
            _ => rig.app.reindex(),
        }
        println!("{name}: {:.1} ms", start.elapsed().as_secs_f32() * 1000.0);
    }
}

/// The pile on the player must not hide the last playlist.
#[test]
fn the_library_scrolls_clear_of_the_player() {
    let mut rig = rig(Settings::default());
    use crate::import::List;
    let lists: Vec<List> = (0..40)
        .map(|at| List::new(&format!("List {at:02}"), &format!("youtube:{at}"), vec![online_song("Same", "Zed", "video-00001")]))
        .collect();
    rig.app.bring_aboard(&lists);
    rig.app.settings.library_sort = crate::settings::LibrarySort::Name;
    rig.frame(vec![Event::PointerMoved(pos2(100.0, 400.0))]);
    let turn = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    for _ in 0..60 {
        rig.frame(vec![turn.clone()]);
    }
    // Trip, from the library itself, sorts last.
    let last = rig.look("Trip", vec![]).0.expect("the end of the list");
    let ledge = rig.size.y - player_bar::HEIGHT;
    assert!(last.y < ledge - 30.0 && last.y > ledge - 90.0, "{last:?} above {ledge}");
}

#[test]
fn a_bigger_limit_for_kept_songs_is_one_click_and_stays() {
    let mut rig = rig(Settings::default());
    rig.app.open(Page::Settings);
    for width in [760.0, 1280.0] {
        rig.size = vec2(width, 7000.0);
        rig.frame(vec![]);
        for (label, size) in [("200 GB", 200), ("50 GB", 50)] {
            let at = rig.look(label, vec![]).0.expect(label);
            assert!(at.x < width, "{label} is cut off at {width}");
            rig.button(at, PointerButton::Primary);
            assert_eq!(rig.app.settings.keep, size, "at {width}");
        }
    }
    rig.app.save_now();
    assert_eq!(Settings::load_from(&rig.app.paths.settings).keep, 50);
}

#[test]
fn milkdrop_settings_sit_beside_the_presets() {
    let mut rig = rig(Settings::default());
    rig.app.open(Page::Milkdrop);
    for size in [vec2(720.0, 620.0), vec2(1100.0, 700.0), vec2(1900.0, 1000.0)] {
        rig.size = size;
        rig.app.milk.close();
        rig.frame(vec![]);
        let all = rig.look("ALL", vec![]).0.unwrap();
        rig.button(all, PointerButton::Primary);
        assert!(rig.look("Change every", vec![]).0.is_none());
        let tab = rig.look("SETTINGS", vec![]).0.expect("the tab fits");
        assert!(tab.x < size.x - 10.0);
        rig.button(tab, PointerButton::Primary);
        assert!(rig.look("Stay with one preset", vec![]).0.is_some(), "{size:?}");
    }
}
