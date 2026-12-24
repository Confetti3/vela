//! Folder pages, playlists from folders and files, and the way back to the
//! song that plays.

use super::*;
use crate::files::tests::silence;

fn names(rig: &Rig) -> Vec<&str> {
    rig.app.playlists.iter().map(|playlist| playlist.name.as_str()).collect()
}

#[test]
fn a_folder_shows_its_own_songs_and_plays_everything_inside() {
    let mut rig = rig(Settings::default());
    let ada = Page::Folder("Ada".into());
    rig.app.open(ada.clone());
    rig.frame(vec![]);
    let all = [rig.track("One"), rig.track("Two"), rig.track("Three")];
    assert!(rig.app.page_tracks().is_empty());
    assert_eq!(rig.app.tracks_of(&ada), all);
    assert_eq!(Page::parse(&ada.key()), Some(ada));
    assert!(rig.look("First", vec![]).0.is_some(), "a card for the folder inside");
    assert_eq!(rig.app.folder_of(all[0]), Some(Page::Folder("Ada/First".into())));

    // The filter picks folders too, and does not follow to the next page.
    rig.app.list.filter = "sec".into();
    rig.frame(vec![]);
    assert!(rig.look("First", vec![]).0.is_none() && rig.look("Second", vec![]).0.is_some());
    rig.app.open(Page::Folder(String::new()));
    rig.frame(vec![]);
    assert!(rig.look("Cy", vec![]).0.is_some() && rig.app.list.filter.is_empty());
}

#[test]
fn each_folder_becomes_a_playlist_unless_the_name_is_taken() {
    let mut rig = rig(Settings::default());
    let ctx = rig.ctx.clone();
    rig.app.apply(Action::PlaylistsFromFolders("Ada".into()), &ctx);
    assert_eq!(names(&rig), ["First", "Second", "Trip"]);
    let key = rig.app.playlists[0].key.clone();
    assert_eq!(rig.titles(&key), ["One", "Two"]);
    let undo = rig.app.toast.as_ref().unwrap().undo.clone().unwrap();
    rig.app.apply(Action::PlaylistsFromFolders("Ada".into()), &ctx);
    assert_eq!(rig.app.playlists.len(), 3, "once is enough");
    rig.app.apply(undo, &ctx);
    assert_eq!(names(&rig), ["Trip"]);
}

#[test]
fn a_folder_of_the_library_dropped_on_the_window_becomes_a_playlist() {
    let mut rig = rig(Settings::default());
    let folder = rig._folder.path().join("library/Ada/First");
    rig.app.take_folder(folder);
    rig.frame(vec![]);
    assert_eq!(rig.app.page, Page::Folder("Ada/First".into()));
    let Some(Dialog::Name { text, tracks, .. }) = &rig.app.dialog else { panic!("no dialog") };
    assert_eq!((text.as_str(), tracks.len()), ("First", 2));
    assert!(!rig.app.importing(), "the library stays");
}

#[test]
fn a_card_can_be_carried_to_a_playlist() {
    let mut rig = rig(Settings::default());
    rig.app.settings.library_filter = crate::settings::LibraryFilter::Folders;
    rig.app.open(Page::Folder("Ada".into()));
    rig.frame(vec![]);
    let card = rig.look("Second", vec![]).0.unwrap() - vec2(0.0, 80.0);
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    rig.frame(vec![Event::PointerMoved(card)]);
    rig.frame(vec![press(card, true)]);
    rig.frame(vec![Event::PointerMoved(card - vec2(40.0, 0.0))]);
    // Over the tab the playlists come up, and one of them takes the songs.
    let tab = rig.look("PLAYLISTS", vec![]).0.or(rig.look("Playlists", vec![]).0).unwrap();
    rig.frame(vec![Event::PointerMoved(tab)]);
    rig.frame(vec![]);
    let trip = rig.look("Trip", vec![]).0.unwrap();
    rig.frame(vec![Event::PointerMoved(trip)]);
    rig.frame(vec![press(trip, false)]);
    rig.frame(vec![]);
    assert_eq!(rig.titles(&rig.trip()), ["One", "Five", "Six", "Three"]);
}

#[test]
fn the_song_that_plays_is_found_in_its_list() {
    let mut rig = rig(Settings::default());
    let ctx = rig.ctx.clone();
    let five = rig.track("Five");
    rig.app.queue.start_with_seed_at(five, &[five], 0, false, 1);
    for (origin, page) in [
        (rig.trip(), Page::Playlist(rig.trip())),
        ("folder:Bo".into(), Page::Folder("Bo/Alone".into())),
        // It is no longer in that list, or came from none.
        ("artist:Cy".into(), Page::Album(rig.app.shelf.albums[rig.app.shelf.album_of[five].unwrap()].key.clone())),
    ] {
        rig.app.open(Page::Home);
        rig.app.origin = Origin { key: origin, name: String::new() };
        rig.app.apply(Action::ShowPlaying, &ctx);
        assert_eq!(rig.app.page, page);
        rig.frame(vec![]);
        assert!(!rig.app.find_playing);
    }
}

#[test]
fn an_m3u_brings_songs_by_their_files_wherever_those_are() {
    let mut rig = rig(Settings::default());
    let folder = rig._folder.path();
    let outside = folder.join("usb/Far away.wav");
    silence(&outside, 3, Some(("Elsewhere", "Nobody")));
    let list = folder.join("Mixed.m3u8");
    std::fs::write(&list, "#EXTM3U\nlibrary/Bo/Alone/Five.mp3\nusb/Far away.wav\n#EXTINF:90,Ada - Gone\nnowhere.mp3\n").unwrap();
    rig.app.bring_aboard(&crate::import::read(&list).unwrap());
    assert!(rig.app.toast.as_ref().unwrap().text.contains("1 have no file"), "{}", rig.app.toast.as_ref().unwrap().text);
    let mixed = rig.app.playlists.iter().find(|playlist| playlist.name == "Mixed").unwrap();
    let titles: Vec<_> = mixed.tracks.iter().map(|track| rig.app.library.tracks[*track].title.as_str()).collect();
    assert_eq!((titles, mixed.absent.len()), (vec!["Five", "Elsewhere"], 1));
}
