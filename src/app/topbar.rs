//! The masthead: a row of cells with the mark, the places to go, search and
//! the window modes.

use super::*;
use crate::icons::{self, Icon};
use crate::parts::Part;
use crate::widgets::{Cell, IconButton};
use egui::{Key, Sense};

pub(super) const HEIGHT: f32 = 52.0;

impl VelaApp {
    pub(super) fn draw_topbar(&mut self, ui: &mut Ui, palette: &Palette) {
        egui::Panel::top("vela-masthead")
            .exact_size(HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(palette.page()))
            .show(ui, |ui| self.draw_masthead(ui, palette));
    }

    fn draw_masthead(&mut self, ui: &mut Ui, palette: &Palette) {
        let bar = ui.max_rect();
        let wide = bar.width() > 1480.0;
        let mut x = bar.left();
        let cell = |ui: &Ui, x: &mut f32, width: f32| {
            let rect = Rect::from_min_size(pos2(*x, bar.top()), vec2(width.ceil(), HEIGHT - 1.0));
            *x = rect.right() + 1.0;
            widgets::vline(ui, bar, rect.right(), palette);
            rect
        };

        let brand = cell(ui, &mut x, if wide { 128.0 } else { HEIGHT });
        let mark = Rect::from_min_size(pos2(brand.left() + 12.0, brand.top() + 12.0), vec2(26.0, 26.0));
        crate::logo::paint(ui, mark, palette);
        if wide {
            widgets::text(ui, pos2(mark.right() + 12.0, brand.center().y), "Vela", theme::display(22.0), palette.text, 80.0);
        }
        let shown = |part: Option<Part>, settings: &Settings| part.is_none_or(|part| settings.shows(part));
        for (icon, name, page, part) in [
            (Icon::House, "Home", Page::Home, None),
            (Icon::Compass, "Discover", Page::Discover, Some(Part::Discover)),
            (Icon::Telescope, "Sky", Page::Sky, Some(Part::Sky)),
            (Icon::ChartColumn, "Logbook", Page::Logbook, Some(Part::Logbook)),
            (Icon::ListMusic, "Playlists", Page::Playlists, Some(Part::Playlists)),
            (Icon::Disc3, "Albums", Page::Albums, Some(Part::Albums)),
            (Icon::Music, "Songs", Page::Songs, Some(Part::Songs)),
        ] {
            // The search needs the room more in a small window.
            let small = matches!(page, Page::Albums | Page::Playlists | Page::Logbook) && bar.width() < 860.0;
            if small || !shown(part, &self.settings) {
                continue;
            }
            let mut button = Cell::new(name).icon(icon).filled(self.page == page).active(self.page == page);
            if wide {
                button = button.text(name);
            }
            let width = if wide { button.width(ui) + 12.0 } else { HEIGHT };
            let rect = cell(ui, &mut x, width);
            let button = button.show(ui, rect, ("nav", name), palette);
            self.part_menu(&button, part);
            if button.clicked() {
                self.act(Action::Open(page));
            }
        }
        for (icon, label, action, enabled) in [
            (Icon::ChevronLeft, "Back (Alt ←)", Action::Back, !self.back.is_empty()),
            (Icon::ChevronRight, "Forward (Alt →)", Action::Forward, !self.forward.is_empty()),
        ] {
            if !self.settings.shows(Part::Travel) {
                break;
            }
            let rect = cell(ui, &mut x, 42.0);
            let button = Cell::new(label).icon(icon).enabled(enabled).show(ui, rect, label, palette);
            self.part_menu(&button, Some(Part::Travel));
            if button.clicked() {
                self.act(action);
            }
        }

        let mut right = bar.right();
        for (icon, label, action, part) in [
            (Icon::Settings, "Settings (Ctrl ,)", Action::Open(Page::Settings), None),
            (Icon::PictureInPicture2, "Mini player (Ctrl M)", Action::Mini(true), Some(Part::Mini)),
            (Icon::Stage, "Stage (F)", Action::Stage(!self.stage), Some(Part::Stage)),
            (Icon::Sparkles, "Find anything (Ctrl K)", Action::Palette, Some(Part::Find)),
            (Icon::Mug, "Support Vela on Ko-fi", Action::Link(preferences::KOFI.into()), Some(Part::Support)),
        ] {
            // The search needs the room more in a small window.
            let small = icon == Icon::Mug && bar.width() < 1000.0;
            if small || !shown(part, &self.settings) {
                continue;
            }
            let rect = Rect::from_min_max(pos2(right - HEIGHT, bar.top()), pos2(right, bar.bottom() - 1.0));
            let on = match icon {
                Icon::Settings => matches!(self.page, Page::Settings | Page::Import | Page::Missing | Page::Milkdrop | Page::Hidden),
                Icon::Stage => self.stage,
                _ => false,
            };
            let button = Cell::new(label).icon(icon).active(on).show(ui, rect, label, palette);
            self.part_menu(&button, part);
            if button.clicked() {
                self.act(action);
            }
            right = rect.left();
            widgets::vline(ui, bar, right, palette);
        }
        if self.settings.levels {
            let rect = Rect::from_min_max(pos2(right - HEIGHT, bar.top()), pos2(right, bar.bottom() - 1.0));
            self.draw_sailor_cell(ui, rect, palette);
            right = rect.left();
            widgets::vline(ui, bar, right, palette);
        }
        right = self.draw_update_cell(ui, bar, right, palette);
        let field = Rect::from_min_max(pos2(x, bar.top()), pos2(right, bar.bottom() - 1.0));
        self.draw_search_field(ui, field, palette);
        widgets::hline(ui, bar, bar.bottom() - 1.0, palette);
    }

    fn draw_search_field(&mut self, ui: &mut Ui, field: Rect, palette: &Palette) {
        let y = field.center().y;
        self.search_box = field;
        let id = ui.scope_id().with("search");
        let focused = ui.memory(|memory| memory.has_focus(id));
        // Around the line of text the whole cell takes the click: at once when
        // pressed, and again on letting go, which would take the focus away.
        let hit = ui.interact(field, ui.scope_id().with("search-cell"), Sense::click_and_drag());
        let pressed = hit.is_pointer_button_down_on() && ui.input(|input| input.pointer.any_pressed());
        let entered = pressed || hit.clicked() || hit.drag_stopped();
        if focused || ui.rect_contains_pointer(field) {
            ui.painter().rect_filled(field, 0.0, palette.surface_raised);
        }
        if focused {
            ui.painter()
                .rect_filled(field.with_min_y(field.bottom() - 3.0), 0.0, palette.accent);
        }
        icons::paint(ui, Icon::Search, pos2(field.left() + 26.0, y), 20.0, palette.muted);
        let clear = !self.query.is_empty();
        let text_rect = Rect::from_min_max(
            pos2(field.left() + 48.0, field.top() + 4.0),
            pos2(field.right() - if clear { 44.0 } else { 10.0 }, field.bottom() - 4.0),
        );
        let mut query = self.query.clone();
        let hint = if text_rect.width() > 230.0 { "Search songs, artists, albums" } else { "Search" };
        let edit = ui.put(
            text_rect,
            egui::TextEdit::singleline(&mut query)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(hint).color(palette.muted))
                .font(theme::regular(15.0))
                .align(egui::Align2::LEFT_CENTER),
        );
        if entered {
            edit.request_focus();
            // At the end, so a second click does not replace what is there.
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(query.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), id);
        }
        if std::mem::take(&mut self.focus_search) {
            edit.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(query.chars().count()),
                    )));
                state.store(ui.ctx(), id);
            }
        }
        if edit.changed() {
            self.set_query(query);
            if self.page != Page::Search {
                self.open(Page::Search);
            }
        } else if edit.lost_focus()
            && ui.input(|input| input.key_pressed(Key::Enter))
            && self.page == Page::Search
            && !self.results.is_empty()
        {
            self.act(Action::Play {
                tracks: self.results.clone(),
                at: 0,
                origin: self.page_origin(),
                shuffle: false,
            });
        } else if edit.gained_focus() && !self.query.is_empty() && self.page != Page::Search {
            self.open(Page::Search);
        }
        if clear
            && IconButton::new(Icon::X, "Clear the search")
                .size(16.0)
                .show_at(ui, pos2(field.right() - 24.0, y), "clear", palette)
                .clicked()
        {
            self.set_query(String::new());
            self.focus_search = true;
        }
    }
}
