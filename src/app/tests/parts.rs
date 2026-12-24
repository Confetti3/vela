//! Hiding parts of the window.

use super::*;
use crate::parts::{GROUPS, LIBRARY, Part};
use crate::settings::LibraryFilter;

fn every_part() -> Vec<Part> {
    GROUPS.iter().flat_map(|group| group.parts).map(|(part, _)| *part).collect()
}

impl Rig {
    /// Click a row of the open menu, which opens a frame late and may have to
    /// be pointed at first.
    fn pick(&mut self, words: &str) {
        self.frame(vec![]);
        let at = self.look(words, vec![]).0.expect(words);
        self.button(at, PointerButton::Primary);
        self.frame(vec![]);
    }
}

#[test]
fn every_part_can_go_alone_and_all_at_once() {
    let mut rig = rig(Settings::default());
    let ctx = rig.ctx.clone();
    let parts = every_part();
    assert_eq!(parts.iter().collect::<std::collections::BTreeSet<_>>().len(), parts.len(), "listed twice");
    rig.app.queue.start_with_seed_at(0, &[0, 1, 2, 3], 0, false, 1);
    let pages = [Page::Home, Page::Songs, Page::Missing];
    for away in parts.iter().map(|part| vec![*part]).chain([parts.clone()]) {
        rig.app.apply(Action::ShowParts(away.clone(), false), &ctx);
        for size in [vec2(720.0, 520.0), vec2(1280.0, 800.0)] {
            rig.size = size;
            for page in &pages {
                rig.app.open(page.clone());
                rig.frame(vec![]);
                rig.frame(vec![]);
            }
        }
        rig.app.apply(Action::ShowParts(away, true), &ctx);
    }
    assert!(rig.app.settings.put_away.is_empty());

    // With nothing on it, Home says how to get it back.
    rig.app.apply(Action::ShowParts(parts, false), &ctx);
    rig.app.open(Page::Home);
    rig.pick("CHOOSE WHAT TO SHOW");
    rig.pick("Show everything");
    assert!(rig.app.settings.put_away.is_empty());
}

#[test]
fn a_right_click_hides_a_part_and_undo_brings_it_back() {
    let mut rig = rig(Settings::default());
    let ctx = rig.ctx.clone();
    rig.app.open(Page::Songs);
    rig.frame(vec![]);
    let at = rig.look("FOLDERS", vec![]).0.unwrap();
    rig.button(at, PointerButton::Secondary);
    rig.pick("Hide Folders");
    assert!(!rig.app.settings.shows(Part::FolderTab));
    assert!(rig.look("Hide Folders", vec![]).0.is_none(), "the menu closed");
    let undo = rig.app.toast.as_ref().unwrap().undo.clone().unwrap();
    rig.app.apply(undo, &ctx);
    assert!(rig.app.settings.put_away.is_empty());
}

#[test]
fn view_turns_several_parts_off_in_one_go() {
    let mut rig = rig(Settings::default());
    rig.app.open(Page::Songs);
    rig.frame(vec![]);
    // Opened on a tab that goes: the menu stays.
    let at = rig.look("ALBUMS", vec![]).0.unwrap();
    rig.button(at, PointerButton::Secondary);
    rig.pick("View");
    rig.pick("Library");
    rig.pick("Albums");
    rig.pick("Artists");
    assert!(!rig.app.settings.shows(Part::AlbumTab) && !rig.app.settings.shows(Part::ArtistTab));
    rig.pick("Albums");
    assert!(rig.app.settings.shows(Part::AlbumTab));
    rig.button(pos2(640.0, 700.0), PointerButton::Primary);
    rig.frame(vec![]);
    assert!(rig.look("View", vec![]).0.is_none(), "a click outside closes it");

    // The headings of a list have their columns first.
    let at = rig.look("TITLE", vec![]).0.unwrap();
    rig.button(at, PointerButton::Secondary);
    rig.pick("Time");
    rig.pick("Covers");
    assert!(!rig.app.settings.shows(Part::Time) && !rig.app.settings.shows(Part::Covers));
}

#[test]
fn menus_are_as_wide_as_what_is_in_them() {
    let mut rig = rig(Settings::default());
    rig.app.open(Page::Settings);
    rig.frame(vec![]);
    // On nothing in particular.
    rig.button(pos2(1240.0, 400.0), PointerButton::Secondary);
    rig.frame(vec![]);
    let layers = rig.ctx.memory(|memory| memory.areas().visible_layer_ids());
    let menu = layers.iter().filter(|layer| layer.order == egui::Order::Foreground);
    let widths: Vec<f32> = menu.filter_map(|layer| rig.ctx.memory(|memory| memory.area_rect(layer.id))).map(|rect| rect.width()).collect();
    assert!(!widths.is_empty() && widths.iter().all(|width| *width < 300.0), "{widths:?}");
}

#[test]
fn the_library_goes_with_its_last_tab_and_comes_back() {
    let mut rig = rig(Settings::default());
    let ctx = rig.ctx.clone();
    rig.app.settings.library_filter = LibraryFilter::Folders;
    rig.app.apply(Action::ShowParts(vec![Part::PlaylistTab, Part::FolderTab], false), &ctx);
    assert_eq!(rig.app.settings.library_filter, LibraryFilter::Albums);
    rig.app.open(Page::Settings);
    rig.frame(vec![]);
    assert!(rig.look("Alone", vec![]).0.is_some(), "the albums are listed");

    rig.app.apply(Action::ShowParts(LIBRARY.parts.iter().map(|(part, _)| *part).collect(), false), &ctx);
    rig.frame(vec![]);
    rig.app.save_now();
    let kept = Settings::load_from(&rig.app.paths.settings);
    assert_eq!(kept.put_away.len(), 4, "remembered");
    rig.key(Key::B, Modifiers::COMMAND);
    assert!(rig.app.settings.put_away.is_empty() && !rig.app.settings.sidebar_collapsed);
}
