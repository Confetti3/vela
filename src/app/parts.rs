//! Hiding the parts of the window a listener does not use, from one
//! right-click menu.

use super::*;
use crate::icons::Icon;
use crate::parts::{GROUPS, LIBRARY, LISTS, Part};
use egui::{Popup, PopupCloseBehavior, Response, SetOpenCommand};

/// What the menu was opened on.
#[derive(Clone, Copy)]
pub(super) enum Spot {
    /// Nothing in particular.
    Window,
    Part(Part),
    /// The headings of a song list.
    Columns,
    /// A button for this menu, so its groups come first.
    Button,
}

/// The last menu that was asked for, and the frame it was asked in.
pub(super) struct ViewMenu {
    spot: Spot,
    frame: u32,
}

impl VelaApp {
    pub(super) fn show_parts(&mut self, parts: &[Part], show: bool) {
        for part in parts {
            if show {
                self.settings.put_away.remove(part);
            } else {
                self.settings.put_away.insert(*part);
            }
        }
        // The library may have lost the tab that was open.
        let tabs = self.library_tabs();
        if let Some((first, ..)) = tabs.first()
            && tabs.iter().all(|(filter, ..)| *filter != self.settings.library_filter)
        {
            self.settings.library_filter = *first;
        }
        self.sidebar.dirty = true;
        self.persist();
    }

    /// Make the library small or wide, or bring it back.
    pub(super) fn toggle_library(&mut self) {
        if self.library_tabs().is_empty() {
            self.settings.sidebar_collapsed = false;
            self.show_parts(&LIBRARY.parts.iter().map(|(part, _)| *part).collect::<Vec<_>>(), true);
        } else {
            self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
            self.persist();
        }
    }

    /// Open the menu on a right click. Without a part, on something that
    /// always stays.
    pub(super) fn part_menu(&mut self, response: &Response, part: Option<Part>) {
        if response.secondary_clicked() {
            self.open_view(part.map_or(Spot::Window, Spot::Part));
        }
    }

    pub(super) fn open_view(&mut self, spot: Spot) {
        self.view = Some(ViewMenu { spot, frame: self.frames });
    }

    /// The menu belongs to the window, so it stays open when the part it was
    /// opened on goes. `window` is what lies behind everything.
    pub(super) fn draw_view_menu(&mut self, window: &Response, palette: &Palette) {
        let Some(ViewMenu { spot, frame }) = self.view else { return };
        let asked = (frame == self.frames).then_some(SetOpenCommand::Bool(true));
        // Another menu each time, which opens where the pointer is now.
        Popup::context_menu(window)
            .id(egui::Id::unique(("vela-view", frame)))
            .open_memory(asked)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                match spot {
                    Spot::Window => {}
                    Spot::Part(part) => self.hide_item(ui, part, palette),
                    Spot::Columns => {
                        self.part_checks(ui, LISTS.parts, palette);
                        ui.separator();
                    }
                    Spot::Button => return self.view_items(ui, palette),
                }
                branch(ui, Some(Icon::Settings), "View", palette, |ui| self.view_items(ui, palette));
            });
    }

    /// The menu row that hides one part, with a way back.
    pub(super) fn hide_item(&mut self, ui: &mut Ui, part: Part, palette: &Palette) {
        if menus::item(ui, Icon::EyeOff, &format!("Hide {}", part.name()), palette) {
            self.act(Action::ShowParts(vec![part], false));
            let text = format!("Hidden: {}. Right-click and choose View to show it again", part.name());
            self.toast_with(text, Some(Action::ShowParts(vec![part], true)));
        }
    }

    fn view_items(&mut self, ui: &mut Ui, palette: &Palette) {
        for group in &GROUPS {
            branch(ui, None, group.name, palette, |ui| self.part_checks(ui, group.parts, palette));
        }
        ui.separator();
        // Always there, so the menu does not move under the pointer.
        if menus::item(ui, Icon::History, "Show everything", palette) {
            self.act(Action::ShowParts(self.settings.put_away.iter().copied().collect(), true));
        }
    }

    fn part_checks(&mut self, ui: &mut Ui, parts: &[(Part, &str)], palette: &Palette) {
        for (part, name) in parts {
            let shown = self.settings.shows(*part);
            if menus::check(ui, shown, name, palette) {
                self.act(Action::ShowParts(vec![*part], !shown));
            }
        }
    }
}

/// A branch that stays open for several clicks.
fn branch(ui: &mut Ui, icon: Option<Icon>, name: &str, palette: &Palette, content: impl FnOnce(&mut Ui)) {
    menus::branch(ui, icon, name, PopupCloseBehavior::CloseOnClickOutside, palette, content);
}
