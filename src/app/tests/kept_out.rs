//! Files that look like songs and are not, and songs nobody wants to hear.

use super::*;
use crate::files::tests::silence;

/// Two songs with files that cannot be read between two that play.
fn broken_run() -> (Rig, Vec<usize>) {
    let mut rig = rig(Settings::default());
    let order = ["One", "Two", "Three", "Four"].map(|title| rig.track(title)).to_vec();
    for at in [0, 3] {
        let path = rig._folder.path().join(format!("good-{at}.wav"));
        silence(&path, 60, None);
        rig.app.library.tracks[order[at]].path = path;
    }
    rig.app.player.set_volume(0.0);
    (rig, order)
}

#[test]
fn a_queue_goes_on_past_files_that_cannot_be_read() {
    let (mut rig, order) = broken_run();
    rig.app.play_list(&order, 0, Origin::default(), false);
    rig.app.advance(Duration::ZERO);
    assert_eq!(rig.app.current(), Some(order[3]), "stopped at a broken file");
}

#[test]
fn every_way_on_passes_broken_files_and_ends_when_nothing_is_left() {
    let (mut rig, order) = broken_run();
    let ctx = rig.ctx.clone();
    rig.app.settings.drift = false;
    // It starts at the next that plays, which leaves the broken ones out.
    rig.app.play_list(&order, 1, Origin::default(), false);
    assert_eq!((rig.app.current(), rig.app.queue.tracks()), (Some(order[3]), &[order[0], order[3]][..]));
    assert!(!rig.app.playable(order[1]) && !rig.app.playable(order[2]));
    rig.app.apply(Action::Previous, &ctx);
    assert_eq!(rig.app.current(), Some(order[0]));

    let (mut rig, order) = broken_run();
    rig.app.settings.drift = false;
    rig.app.play_list(&order, 0, Origin::default(), false);
    rig.app.apply(Action::Next, &ctx);
    assert_eq!(rig.app.current(), Some(order[3]));

    let (mut rig, order) = broken_run();
    rig.app.settings.drift = false;
    rig.app.play_list(&order[..3], 0, Origin::default(), false);
    rig.app.advance(Duration::ZERO);
    assert_eq!((rig.app.queue.tracks(), rig.app.is_active()), (&order[..1], false));
    rig.app.play_list(&order[1..3], 0, Origin::default(), false);
    assert_eq!(rig.app.queue.tracks(), &order[..1], "nothing to start leaves the queue");
}

#[test]
fn a_file_that_is_gone_stays_in_its_lists() {
    let (mut rig, order) = broken_run();
    rig.app.library.tracks[order[1]].path = rig._folder.path().join("unplugged.mp3");
    rig.app.play_list(&order[..2], 1, Origin::default(), false);
    assert!(rig.app.library.tracks[order[1]].here(), "a drive can come back");
}

#[test]
fn broken_files_leave_the_lists_once_they_have_been_read() {
    let (mut rig, order) = broken_run();
    rig.app.durations = Some(rig.app.library.probe_missing_durations());
    let begun = Instant::now();
    while (rig.app.durations.is_some() || rig.app.stale_since.is_some()) && begun.elapsed() < Duration::from_secs(20) {
        rig.frame(vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rig.app.files, [order[0], order[3]]);
    assert_eq!(rig.app.library.tracks[order[0]].duration_seconds, 60);
    assert!(rig.titles(&rig.trip()).iter().eq(&["One"]));
    assert!(rig.app.settings.hidden.is_empty(), "nobody hid them");
    rig.app.open(Page::Hidden);
    rig.frame(vec![]);
    assert_eq!(rig.app.list.rows.len(), 4);
}

#[test]
fn a_hidden_song_is_gone_everywhere_and_comes_back_to_its_place() {
    let mut rig = rig(Settings::default());
    let (ctx, five) = (rig.ctx.clone(), rig.track("Five"));
    rig.app.apply(Action::Like(vec![five], true), &ctx);
    rig.app.apply(Action::Hide(vec![five], true), &ctx);
    let undo = rig.app.toast.as_ref().unwrap().undo.clone().unwrap();
    assert!(!rig.app.files.contains(&five) && rig.app.liked_rows.is_empty() && rig.app.missing_rows.is_empty());
    assert!(rig.app.shelf.albums.iter().all(|album| album.name != "Alone"));
    assert!(rig.app.search_index.search("five").is_empty());
    assert_eq!(rig.titles(&rig.trip()), ["One", "Six"]);
    assert_eq!(rig.app.tracks_of(&Page::Hidden), [five]);

    // Editing the playlist meanwhile does not lose the song.
    rig.app.apply(Action::MoveRows(rig.trip(), vec![1], 0), &ctx);
    assert_eq!(rig.titles(&rig.trip()), ["Six", "One"]);

    rig.app.save_now();
    let settings = rig.app.paths.settings.clone();
    let config = AppConfig { data_root: rig._folder.path().to_owned(), ..Default::default() };
    let again = VelaApp::new(config, Settings::load_from(&settings), settings).unwrap();
    assert_eq!(again.tracks_of(&Page::Hidden), [five], "still hidden after a restart");

    rig.app.apply(undo, &ctx);
    assert_eq!(rig.titles(&rig.trip()), ["Six", "One", "Five"]);
    assert_eq!(rig.app.liked_rows, [five]);
    assert!(rig.app.files.contains(&five) && rig.app.settings.hidden.is_empty());
}

#[test]
fn hiding_the_song_that_plays_moves_on() {
    let (mut rig, order) = broken_run();
    let ctx = rig.ctx.clone();
    rig.app.settings.drift = false;
    rig.app.play_list(&[order[0], order[3], order[0]], 0, Origin::default(), false);
    rig.app.apply(Action::Hide(vec![order[0]], true), &ctx);
    assert_eq!((rig.app.queue.tracks(), rig.app.is_active()), (&order[3..], true));
    rig.app.apply(Action::Hide(vec![order[3]], true), &ctx);
    assert_eq!((rig.app.queue.tracks(), rig.app.is_active(), rig.app.resume_at), (&[][..], false, None));
}

#[test]
fn a_song_that_plays_from_youtube_does_not_need_its_file() {
    let (mut rig, order) = broken_run();
    let error = crate::player::length(&rig.app.library.tracks[order[1]].path).unwrap_err();
    rig.app.settings.through = Through::YouTube;
    assert!(!rig.app.leave_out(order[1], &error));
    rig.app.listen_through(Through::Files);
    assert!(rig.app.leave_out(order[1], &error) && !rig.app.playable(order[1]));
    rig.app.listen_through(Through::YouTube);
    assert!(rig.app.playable(order[1]), "tried again from elsewhere");
}

#[test]
fn a_broken_song_under_the_play_button_is_passed() {
    let (mut rig, order) = broken_run();
    rig.app.queue.start_with_seed_at(order[1], &order, 1, false, 1);
    rig.app.resume_at = Some(42.0);
    rig.app.toggle_playback();
    assert_eq!((rig.app.current(), rig.app.is_active()), (Some(order[3]), true));
    assert!(rig.app.position() < 5.0, "the place was in another song");
}
