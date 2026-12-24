//! Imports, songs from YouTube, and the files that take their place.

use super::*;

pub(super) fn wanted_song(title: &str, artists: &str, id: &str, added: i64) -> crate::wanted::Song {
    crate::wanted::Song {
        id: id.into(),
        title: title.into(),
        artists: artists.into(),
        album: "First".into(),
        seconds: 200,
        added: Some(added),
        ..Default::default()
    }
}

/// Two lists as an import would bring them: one song here, two missing.
pub(super) fn cargo() -> Vec<crate::import::List> {
    let one = wanted_song("One", "Ada", "id1", 30);
    let lost = wanted_song("Lost", "Ada; Nobody", "id2", 20);
    let gone = wanted_song("Gone", "Stranger", "id3", 10);
    vec![
        crate::import::List::new("Liked Songs", "liked", vec![one.clone(), lost.clone()]),
        crate::import::List::new("Trip", "p1", vec![one, gone, lost]),
    ]
}

#[test]
fn an_import_shows_what_can_play_and_leaves_the_rest_to_settings() {
    let mut rig = rig(Settings::default());
    let trip = rig.trip();
    rig.app.offer(cargo(), None);
    assert_eq!(rig.app.page, Page::Import);
    rig.frame(vec![]);
    rig.app.act(Action::AcceptOffers);
    rig.frame(vec![]);
    // The exported playlist of that name goes on, with its order kept.
    assert_eq!(rig.titles(&trip), ["One", "Five", "Six"]);
    assert_eq!(rig.app.page, Page::Playlists);
    assert_eq!(rig.app.playlist(&trip).unwrap().absent.len(), 2);
    assert!(rig.app.toast.as_ref().unwrap().text.contains("2 have no file yet: see Settings"));
    let titles = |rig: &Rig, rows: &[usize]| -> Vec<String> {
        rows.iter().map(|row| rig.app.library.tracks[*row].title.clone()).collect()
    };
    assert_eq!(titles(&rig, &rig.app.missing_rows.clone()), ["Lost", "Gone"]);
    assert_eq!(titles(&rig, &rig.app.liked_rows.clone()), ["One"]);
    // Missing songs are not part of the library itself.
    rig.app.open(Page::Songs);
    assert_eq!(rig.app.page_tracks().len(), 6);
    assert!(rig.app.shelf.artist("Stranger").is_none());
    let ada = rig.app.shelf.artist("Ada").unwrap();
    assert_eq!(rig.app.shelf.artists[ada].tracks.len(), 4);

    // They never reach the queue, and asking for one explains why.
    let (gone, lost) = (rig.track("Gone"), rig.track("Lost"));
    rig.app.apply(Action::Enqueue(vec![gone, lost]), &rig.ctx.clone());
    rig.app.play_list(&[gone, lost], 0, Origin::default(), false);
    assert!(rig.app.queue.is_empty());
    assert!(rig.app.toast.as_ref().unwrap().text.contains("has no file yet"));
    for page in [Page::Playlist(trip.clone()), Page::Liked, Page::Missing, Page::Settings, Page::Import, Page::Home, Page::Sky] {
        rig.app.open(page);
        rig.frame(vec![]);
        rig.frame(vec![]);
    }

    // Importing again adds nothing, and does not bring back what was removed.
    rig.app.apply(Action::RemoveRows(trip.clone(), vec![0]), &rig.ctx.clone());
    rig.app.apply(Action::Like(vec![rig.track("One")], false), &rig.ctx.clone());
    rig.app.bring_aboard(&cargo());
    assert_eq!(rig.titles(&trip), ["Five", "Six"]);
    assert!(rig.app.liked_rows.is_empty());
    assert_eq!(rig.app.missing_rows.len(), 2);
    assert!(rig.app.toast.as_ref().unwrap().text.contains("Nothing new"));
}

#[test]
fn the_missing_list_says_what_to_buy_and_where_it_belongs() {
    let mut rig = rig(Settings::default());
    rig.app.bring_aboard(&cargo());
    let missing = rig.app.missing_rows.clone();
    let rows = rig.app.export_rows(&missing);
    let shape: Vec<_> = rows.iter().map(|r| (r.song.title.as_str(), r.song.id.as_str(), r.owned, r.lists.join(","))).collect();
    assert_eq!(shape, [("Lost", "id2", false, "Liked Songs,Trip".into()), ("Gone", "id3", false, "Trip".into())]);
    assert_eq!(rig.app.songs_as_text(&missing), "Ada, Nobody – Lost\r\nStranger – Gone");
    let every = rig.app.whole(&Page::Playlist(rig.trip()));
    assert_eq!(every.len(), 5);
    assert_eq!(rig.app.export_rows(&every).iter().filter(|row| row.owned).count(), 3);

    rig.app.apply(Action::Skip(vec![missing[0]]), &rig.ctx.clone());
    assert_eq!(rig.app.missing_rows, [missing[1]]);
    rig.app.apply(Action::Unskip, &rig.ctx.clone());
    assert_eq!(rig.app.missing_rows, missing);
}

#[test]
fn gaps_are_filled_by_files_from_anywhere_and_stay_filled() {
    use crate::files::{Haul, Link, tests::silence};
    let mut rig = rig(Settings::default());
    rig.app.bring_aboard(&cargo());
    let trip = rig.trip();
    let folder = rig._folder.path().to_owned();
    let bought = folder.join("elsewhere/x.wav");
    silence(&bought, 200, Some(("Gone", "Stranger")));
    // "Lost" turns out to be a library file with a name nobody could match.
    let (six, inside) = (rig.track("Six"), rig.app.library.tracks[rig.track("Six")].path.clone());
    silence(&inside, 60, None);
    let link = |key: &str, path: &Path| Link { key: format!("spotify:track:{key}"), path: path.to_owned(), seconds: 200 };
    let haul = Haul { links: vec![link("nobody", &bought), link("id3", &bought), link("id2", &inside)], files: 9, ..Haul::default() };
    let found = rig.app.fill(&haul);
    rig.app.tell_haul(&haul, found);
    assert!(rig.app.toast.as_ref().unwrap().text.starts_with("Found 2 songs. 0 to go"));
    assert_eq!(rig.titles(&trip), ["One", "Five", "Six", "Gone", "Six"]);
    let gone = rig.track("Gone");
    assert_eq!(rig.app.files.len(), 7);
    assert!(rig.app.shelf.artist("Stranger").is_some());
    assert!(rig.app.liked_rows.contains(&six));
    rig.app.open(Page::Songs);
    rig.frame(vec![]);

    // The same after a restart.
    rig.app.save_now();
    let settings = folder.join("data/settings.json");
    let config = AppConfig { data_root: folder.clone(), ..Default::default() };
    rig.app = VelaApp::new(config, Settings::load_from(&settings), settings).unwrap();
    assert_eq!(rig.titles(&trip), ["One", "Five", "Six", "Gone", "Six"]);
    assert_eq!(rig.app.library.tracks[rig.track("Gone")].path, bought);
    assert!(rig.app.missing_rows.is_empty());

    // A wrong file can be taken away again, also while it is in the queue.
    let gone_now = rig.track("Gone");
    assert_eq!(rig.app.library.tracks[gone_now].title, rig.app.library.tracks[gone].title);
    rig.app.player.set_volume(0.0);
    rig.app.settings.drift = false;
    rig.app.apply(Action::Enqueue(vec![six, gone_now]), &rig.ctx.clone());
    rig.app.unlink(gone_now);
    assert!(!rig.app.queue.tracks().contains(&gone_now));
    assert_eq!(rig.titles(&trip), ["One", "Five", "Six", "Six"]);
    assert_eq!(rig.app.missing_rows, [gone_now]);
    assert!(bought.is_file());
}

#[test]
fn a_bought_song_takes_its_place_when_vela_starts_again() {
    let mut rig = rig(Settings::default());
    rig.app.bring_aboard(&cargo());
    rig.app.save_now();
    let folder = rig._folder.path().to_owned();
    let bought = folder.join("library/Stranger/First/01 - Gone.mp3");
    std::fs::create_dir_all(bought.parent().unwrap()).unwrap();
    std::fs::write(bought, []).unwrap();
    let start = || {
        let settings = folder.join("data/settings.json");
        let config = AppConfig { data_root: folder.clone(), ..Default::default() };
        VelaApp::new(config, Settings::load_from(&settings), settings).unwrap()
    };
    rig.app = start();
    assert!(rig.app.toast.as_ref().unwrap().text.starts_with("1 missing song has joined"));
    let titles = rig.titles(&rig.trip()).join(",");
    assert_eq!(titles, "One,Five,Six,01 - Gone");
    let gone = rig.app.playlist(&rig.trip()).unwrap().tracks[3];
    assert!(rig.app.playable(gone));
    assert_eq!(rig.app.missing_rows.len(), 1);
    // It is only news once.
    rig.app.save_now();
    rig.app = start();
    assert!(rig.app.toast.is_none());
    assert_eq!(rig.app.missing_rows.len(), 1);
}

#[test]
fn a_file_dropped_on_the_window_is_offered_and_a_bad_one_explained() {
    let mut rig = rig(Settings::default());
    let file = rig._folder.path().join("road.csv");
    std::fs::write(&file, "Title,Artist\nOne,Ada\nNew,Nobody\n").unwrap();
    let settle = |rig: &mut Rig| {
        for _ in 0..200 {
            rig.frame(vec![]);
            if !rig.app.importing() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        rig.frame(vec![]);
    };
    rig.app.act(Action::Import(file.clone()));
    rig.frame(vec![]);
    settle(&mut rig);
    assert_eq!(rig.app.offered(), [("road".to_owned(), 2, Some(1))]);
    std::fs::write(&file, "nothing,useful\n1,2\n").unwrap();
    rig.app.act(Action::Import(file));
    rig.frame(vec![]);
    settle(&mut rig);
    assert!(rig.app.toast.as_ref().unwrap().text.contains("title and an artist"));
}

/// Without this feature egui keeps a clipboard of its own, and nothing copied
/// in another program can be pasted into Vela.
#[test]
fn the_clipboard_is_the_one_windows_has() {
    let manifest = include_str!("../../../Cargo.toml");
    let eframe = manifest.lines().find(|line| line.starts_with("eframe")).unwrap();
    assert!(eframe.contains("\"clipboard\""), "{eframe}");
}

/// A song as YouTube lists it.
pub(super) fn online_song(title: &str, artists: &str, video: &str) -> crate::wanted::Song {
    crate::wanted::Song {
        title: title.into(),
        artists: artists.into(),
        album_id: format!("yt-{video}"),
        seconds: 200,
        video: video.into(),
        ..Default::default()
    }
}

#[test]
fn one_recording_on_two_services_is_one_song() {
    use crate::import::List;
    let mut rig = rig(Settings::default());
    let there = wanted_song("Gone - 2011 Remaster", "Zed", "z1", 5);
    rig.app.bring_aboard(&[List::new("Road", "p1", vec![there.clone()])]);
    // Without a source it stays out of the playlist.
    assert!(rig.app.playlists.iter().all(|list| list.name != "Road" || list.tracks.is_empty()));

    let here = crate::wanted::Song { seconds: there.seconds, ..online_song("Gone", "Zed", "video-00001") };
    let mix = vec![here.clone(), online_song("Only There", "Zed", "video-00002")];
    rig.app.bring_aboard(&[List::new("Mix", "youtube:PL1", mix.clone())]);
    let key = rig.app.playlists.iter().find(|list| list.name == "Mix").unwrap().key.clone();
    assert_eq!(rig.titles(&key), ["Gone - 2011 Remaster", "Only There"]);
    // Only the one from YouTube says so.
    let marked = rig.app.playlists.iter().filter(|list| pages::playlist_detail(list).ends_with("YouTube"));
    assert_eq!(marked.map(|list| list.name.as_str()).collect::<Vec<_>>(), ["Mix"]);
    assert_eq!(rig.app.wanted.songs.len(), 2);
    assert_eq!(rig.app.wanted.videos[&there.key()], "video-00001");
    // The playlist from Spotify plays it from there now.
    let road = rig.app.playlists.iter().find(|list| list.name == "Road").unwrap();
    assert_eq!(road.tracks.len(), 1);
    // A second import brings nothing new.
    rig.app.bring_aboard(&[List::new("Mix", "youtube:PL1", mix)]);
    assert_eq!(rig.titles(&key).len(), 2);
    // Both are still songs to find a file for.
    assert_eq!(rig.app.missing_rows.len(), 2);

    // All of it is there after a restart.
    let folder = rig._folder.path();
    let config = AppConfig { data_root: folder.to_owned(), ..Default::default() };
    let paths = folder.join("data/settings.json");
    let again = VelaApp::new(config, Settings::default(), paths).unwrap();
    let mix = again.playlists.iter().find(|list| list.name == "Mix").unwrap();
    assert_eq!(mix.tracks.len(), 2);
    assert!(mix.tracks.iter().all(|track| again.source(*track) == Some(online::Source::Tube)));
}

#[test]
fn songs_seen_online_are_kept_once_they_are_used() {
    let mut rig = rig(Settings::default());
    rig.frame(vec![]);
    let own = rig.track("Five");
    rig.app.library.tracks[own].duration_seconds = 200;
    let found = rig.app.place_songs(vec![
        online_song("Five", "Bo", "video-00001"),
        online_song("Seven", "Dee", "video-00002"),
        online_song("Eight", "Ada; Dee", "video-00003"),
    ]);
    // The listener's own file goes before a copy online.
    assert_eq!(found[0], own);
    rig.app.search_in = SearchIn::YouTube(crate::youtube::Kind::Songs);
    rig.app.online.songs = found.clone();
    rig.app.query = "e".into();
    rig.app.open(Page::Search);
    rig.frame(vec![]);
    rig.app.save_now();
    assert!(rig.app.wanted.songs.is_empty());

    rig.app.act(Action::Like(vec![found[1]], true));
    // Playing one waits for its sound and holds the place in the queue.
    let origin = rig.app.page_origin();
    rig.app.play_list(&found[2..], 0, origin, false);
    rig.frame(vec![]);
    assert_eq!((rig.app.current(), rig.app.online.waiting), (Some(found[2]), Some(found[2])));
    assert!(rig.app.is_active() && !rig.app.player.is_playing());
    rig.app.seek_to(42.0);
    assert_eq!(rig.app.position(), 42.0);
    rig.app.toggle_playback();
    assert!(!rig.app.is_active());

    rig.app.save_now();
    let kept: Vec<&str> = rig.app.wanted.songs.iter().map(|song| song.title.as_str()).collect();
    assert_eq!(kept, ["Seven", "Eight"]);
    assert_eq!(rig.app.liked_rows, [found[1]]);
    // Songs that are only played are not songs to buy.
    assert_eq!(rig.app.missing_rows, [found[1]]);
}

#[test]
fn any_song_can_be_heard_through_youtube_and_falls_back_to_its_file() {
    use online::Source;
    let mut rig = rig(Settings::default());
    let (one, two) = (rig.track("One"), rig.track("Two"));
    rig.app.queue.start_with_seed_at(one, &[one, two], 0, false, 1);
    crate::files::tests::silence(&rig.app.library.tracks[one].path, 200, None);
    rig.app.player.set_volume(0.0);
    rig.app.library.tracks[one].duration_seconds = 200;
    rig.app.resume_at = Some(12.0);
    assert_eq!(rig.app.sources(one), [Source::File]);

    rig.app.listen_through(Through::YouTube);
    assert_eq!(rig.app.sources(one), [Source::Tube, Source::File]);
    assert_eq!(rig.app.position(), 12.0);
    rig.frame(vec![]);
    rig.app.toggle_playback();
    assert_eq!((rig.app.online.waiting, rig.app.position()), (Some(one), 12.0));
    // Library files are never taken for missing ones.
    assert!(rig.app.missing_rows.is_empty() && !rig.app.missing(one));

    rig.app.listen_through(Through::Files);
    assert_eq!(rig.app.source(one), Some(Source::File));
    assert_eq!(rig.app.online.waiting, None);
}

#[test]
fn a_downloaded_song_is_a_file_from_then_on() {
    use crate::files::tests::silence;
    let mut rig = rig(Settings::default());
    let found = rig.app.place_songs(vec![online_song("Seven", "Dee", "video-00002")]);
    let key = rig.app.library.tracks[found[0]].id.clone();
    let file = rig._folder.path().join("data/downloads/Dee - Seven.wav");
    silence(&file, 200, None);
    let link = crate::files::Link { key, path: file.clone(), seconds: 200 };
    rig.app.downloaded(vec![link], Vec::new(), &["Eight".into()]);
    let text = &rig.app.toast.as_ref().unwrap().text;
    assert_eq!(text, "Downloaded 1 song. These did not come: Eight");
    assert_eq!(rig.app.source(found[0]), Some(online::Source::File));
    // It is there after a restart too.
    rig.app.save_now();
    let folder = rig._folder.path();
    let config = AppConfig { data_root: folder.to_owned(), ..Default::default() };
    let again = VelaApp::new(config, Settings::default(), folder.join("data/settings.json")).unwrap();
    assert!(again.library.tracks.iter().any(|track| track.title == "Seven" && track.path == file));
}

#[test]
fn a_wrong_match_makes_room_for_another() {
    let mut rig = rig(Settings::default());
    rig.app.wanted.tube = true;
    rig.app.bring_aboard(&cargo());
    let gone = rig.track("Gone");
    let key = rig.app.library.tracks[gone].id.clone();
    rig.app.wanted.videos.insert(key.clone(), "video-00001".into());
    rig.app.wanted.doubtful.insert(key.clone());
    rig.app.library.tracks[gone].video = "video-00001".into();
    rig.app.open(Page::Settings);
    rig.size = vec2(1280.0, 4000.0);
    rig.frame(vec![]);
    assert!(rig.look("Worth a listen", vec![]).0.is_some());
    rig.app.judge(gone, false);
    assert!(rig.app.library.tracks[gone].video.is_empty() && rig.app.wanted.doubtful.is_empty());
    assert_eq!(rig.app.wanted.rejected[&key], ["video-00001"]);
    assert_eq!(rig.app.source(gone), Some(online::Source::Tube));
}

#[test]
fn details_from_google_are_renewed_or_forgotten_in_time() {
    let day = 86_400;
    let mut rig = rig(Settings::default());
    let read = |song: crate::wanted::Song, days: i64| crate::wanted::Song { read: Some(dates::now() - days * day), ..song };
    let songs = vec![
        read(online_song("Fresh", "Zed", "video-00001"), 3),
        read(online_song("Due", "Zed", "video-00002"), 27),
        read(online_song("Late", "Zed", "video-00003"), 31),
        online_song("Not from there", "Zed", "video-00004"),
    ];
    rig.app.bring_aboard(&[crate::import::List::new("Mix", "youtube:PL1", songs)]);
    let key = rig.app.playlists.iter().find(|list| list.name == "Mix").unwrap().key.clone();
    rig.app.take_details(&[read(online_song("Due, renamed", "Zed", "video-00002"), 0)]);
    assert_eq!(rig.titles(&key), ["Fresh", "Due, renamed", accounts::FORGOTTEN, "Not from there"]);
    assert!(rig.app.shelf.artists_of.len() == rig.app.library.tracks.len());
    // It is still the same video, and its name comes back with the account.
    rig.app.take_details(&[read(online_song("Late", "Zed", "video-00003"), 0)]);
    assert_eq!(rig.titles(&key)[2], "Late");
}

#[test]
fn an_import_is_whole_when_missing_songs_play_from_youtube() {
    let mut rig = rig(Settings::default());
    rig.app.wanted.tube = true;
    let trip = rig.trip();
    rig.app.bring_aboard(&cargo());
    assert_eq!(rig.titles(&trip), ["One", "Five", "Six", "Gone", "Lost"]);
    assert!(rig.app.toast.as_ref().unwrap().text.contains("2 have no file and play from YouTube"));
}

#[test]
fn an_export_brings_everything_to_another_computer() {
    let (mut one, mut two) = (rig(Settings::default()), rig(Settings::default()));
    one.app.bring_aboard(&cargo());
    let path = one._folder.path().join("Playlists.csv");
    std::fs::write(&path, crate::export::to_csv(&one.app.all_lists()).unwrap()).unwrap();
    let lists = crate::import::read(&path).unwrap();
    two.app.bring_aboard(&lists);
    let trip = two.trip();
    assert_eq!(two.app.whole(&Page::Playlist(trip)).len(), one.app.whole(&Page::Playlist(one.trip())).len());
    assert_eq!(two.app.whole(&Page::Liked).len(), one.app.whole(&Page::Liked).len());
    // Read again where it came from, it adds nothing.
    let entries = |store: &PlaylistStore| store.playlists.iter().map(|list| list.entries.len()).collect::<Vec<_>>();
    let before = entries(&one.app.store);
    one.app.bring_aboard(&lists);
    assert_eq!(before, entries(&one.app.store));
}
