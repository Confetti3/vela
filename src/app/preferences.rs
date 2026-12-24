//! The settings page.

use super::*;
use crate::eq::{BANDS, MAX_GAIN_DB, PRESETS};
use crate::icons::Icon;
use crate::season::SeasonChoice;
use egui::{Align2, ScrollArea, Sense, Stroke};

/// Where to buy the maker of Vela a coffee.
pub(super) const KOFI: &str = "https://ko-fi.com/confetti3";
const TWITTER: &str = "https://x.com/kabiefox";
const GITHUB: &str = "https://github.com/Confetti3";

impl VelaApp {
    pub(super) fn draw_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        ScrollArea::vertical()
            .id_salt("page-settings")
            .auto_shrink(false)
            .show(ui, |ui| {
                let area = content_rect(ui);
                let width = area.width().min(720.0);
                let indent = area.left() - ui.max_rect().left();
                let version = concat!("Vela ", env!("CARGO_PKG_VERSION"));
                self.draw_banner(ui, "Settings", version, palette);
                ui.horizontal_top(|ui| {
                    ui.add_space(indent);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        self.appearance_settings(ui, palette);
                        self.listening_settings(ui, palette);
                        self.playback_settings(ui, palette);
                        self.equalizer_settings(ui, palette);
                        self.milk_settings(ui, palette);
                        self.privacy_settings(ui, palette);
                        self.import_settings(ui, palette);
                        self.missing_settings(ui, palette);
                        self.doubtful_settings(ui, palette);
                        self.about_settings(ui, palette);
                        self.support_settings(ui, palette);
                        ui.add_space(50.0);
                    });
                });
            });
    }

    fn appearance_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Look", palette);
        choice(ui, "Theme", palette, |ui| {
            for theme in Theme::ALL {
                if widgets::chip(ui, theme.label(), self.settings.theme == theme, palette).clicked() {
                    self.settings.theme = theme;
                    self.persist();
                }
            }
        });
        choice(ui, "Accent", palette, |ui| {
            for accent in Accent::ALL {
                let selected = self.settings.accent == accent;
                let (rect, response) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        true,
                        selected,
                        accent.label(),
                    )
                });
                let swatch = rect.shrink(5.0);
                if accent == Accent::Artwork {
                    // Follows the cover, shown as four of the other colours.
                    let half = swatch.size() / 2.0;
                    for (corner, color) in Accent::ALL.iter().step_by(2).take(4).enumerate() {
                        let offset = vec2((corner % 2) as f32 * half.x, (corner / 2) as f32 * half.y);
                        let part = Rect::from_min_size(swatch.min + offset, half);
                        ui.painter().rect_filled(part, 0.0, color.color());
                    }
                } else {
                    // The five steps, stacked like a small flag.
                    let step = swatch.height() / 5.0;
                    let ramp = if accent == Accent::Season { self.season_now().ramp() } else { accent.ramp() };
                    for (at, color) in ramp.into_iter().enumerate() {
                        let min = pos2(swatch.left(), swatch.top() + at as f32 * step);
                        let part = Rect::from_min_size(min, vec2(swatch.width(), step + 0.5));
                        ui.painter().rect_filled(part, 0.0, color);
                    }
                }
                if selected || response.has_focus() {
                    crate::pixel::handles(ui, rect.shrink(2.0), palette.text);
                }
                if response.on_hover_text(accent.label()).clicked() {
                    self.settings.accent = accent;
                    self.persist();
                }
            }
        });
        choice(ui, "Season", palette, |ui| {
            for season in SeasonChoice::ALL {
                if widgets::chip(ui, season.label(), self.settings.season == season, palette).clicked() {
                    self.settings.season = season;
                    self.persist();
                }
            }
        });
        if self.settings.season != SeasonChoice::Off {
            let mut days = self.settings.season_days;
            let detail = "Lights in December, fireworks at New Year, a lantern for Halloween";
            if widgets::toggle(ui, &mut days, "Mark the holidays", detail, palette) {
                self.settings.season_days = days;
                self.persist();
            }
            let mut settles = self.settings.season_settles;
            let detail = "Snow, leaves, flowers or sand gather as you listen. Brush them off with the pointer";
            if widgets::toggle(ui, &mut settles, "Let the season settle on the player", detail, palette) {
                self.settings.season_settles = settles;
                self.persist();
            }
        }
        let mut levels = self.settings.levels;
        let detail = "XP for listening, badges, and a companion on the boat. Counted on this computer";
        if widgets::toggle(ui, &mut levels, "Levels and badges", detail, palette) {
            self.settings.levels = levels;
            self.persist();
        }
        let zoom = self.settings.zoom;
        let label = format!("{:.0}%", zoom * 100.0);
        choice(ui, "Zoom", palette, |ui| {
            for (sign, step) in [("−", -0.1), ("+", 0.1)] {
                if widgets::chip(ui, sign, false, palette).clicked() {
                    self.settings.zoom = ((zoom + step) * 10.0).round() / 10.0;
                    self.settings.zoom = self.settings.zoom.clamp(0.7, 1.8);
                    self.persist();
                }
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new(&label).color(palette.secondary));
        });
        choice(ui, "View", palette, |ui| {
            if widgets::chip(ui, "Choose what to show", false, palette).clicked() {
                self.open_view(parts::Spot::Button);
            }
        });
        let mut compact = self.settings.compact_rows;
        if widgets::toggle(ui, &mut compact, "Compact song lists", "More rows with smaller covers", palette) {
            self.settings.compact_rows = compact;
            self.persist();
        }
    }

    fn playback_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Playback", palette);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        let y = rect.center().y;
        let fade = self.settings.crossfade;
        widgets::text(ui, pos2(rect.left(), y - 10.0), "Crossfade", theme::medium(14.5), palette.text, 300.0);
        let detail = if fade < 0.5 {
            "Off: songs follow each other without a gap".to_owned()
        } else {
            format!("Songs overlap by {fade:.0} seconds")
        };
        widgets::text(ui, pos2(rect.left(), y + 10.0), &detail, theme::regular(13.0), palette.muted, rect.width() - 220.0);
        let slider = Rect::from_center_size(pos2(rect.right() - 95.0, y), vec2(180.0, 22.0));
        if let Some(value) = widgets::level_slider(ui, slider, "crossfade", fade / 12.0, "Crossfade", palette) {
            self.settings.crossfade = (value * 12.0).round();
            self.persist();
        }
        let mut level = self.settings.level_loudness;
        if widgets::toggle(ui, &mut level, "Level loudness", "Quiet and loud songs play at a similar volume", palette) {
            self.settings.level_loudness = level;
            self.act(Action::Changed);
        }
        let mut drift = self.settings.drift;
        if widgets::toggle(ui, &mut drift, "Drift when the queue ends", "Keep going with related songs from your library", palette) {
            self.settings.drift = drift;
            self.act(Action::Changed);
        }
    }

    fn equalizer_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Equalizer", palette);
        let mut enabled = self.settings.eq.enabled;
        if widgets::toggle(ui, &mut enabled, "Use the equalizer", "", palette) {
            self.settings.eq.enabled = enabled;
            self.act(Action::EqChanged);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for preset in PRESETS {
                let selected = self.settings.eq.bands == preset.bands;
                if widgets::chip(ui, preset.name, selected && enabled, palette).clicked() {
                    self.settings.eq.bands = preset.bands;
                    self.settings.eq.enabled = true;
                    self.act(Action::EqChanged);
                }
            }
        });
        ui.add_space(14.0);
        self.draw_equalizer(ui, palette);
    }

    /// Preamp and ten bands as faders, with the curve they make behind them.
    fn draw_equalizer(&mut self, ui: &mut Ui, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::hover());
        ui.painter()
            .rect_stroke(rect, 0.0, Stroke::new(1.0, palette.outline), egui::StrokeKind::Inside);
        let on = self.settings.eq.enabled;
        let inner = Rect::from_min_max(rect.min + vec2(14.0, 22.0), rect.max - vec2(14.0, 40.0));
        let step = inner.width() / 11.0;
        let to_y = |gain: f32| egui::remap(gain, -MAX_GAIN_DB..=MAX_GAIN_DB, inner.bottom()..=inner.top());
        let zero = to_y(0.0);
        ui.painter()
            .hline(inner.x_range(), zero, Stroke::new(1.0, palette.outline));
        let accent = if on { palette.accent } else { palette.muted };
        let x_of = |slot: usize| inner.left() + (slot as f32 + 0.5) * step;
        let bands = self.settings.eq.bands;

        for slot in 0..=BANDS.len() {
            let value = if slot == 0 { self.settings.eq.preamp_db } else { bands[slot - 1] };
            let x = x_of(slot);
            let label = match slot {
                0 => "Pre".to_owned(),
                slot if BANDS[slot - 1] >= 1000.0 => format!("{:.0}k", BANDS[slot - 1] / 1000.0),
                slot => format!("{:.0}", BANDS[slot - 1]),
            };
            let hit = Rect::from_center_size(pos2(x, inner.center().y), vec2(step, inner.height() + 16.0));
            let response = ui.interact(hit, ui.scope_id().with(("eq", slot)), Sense::click_and_drag());
            response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), format!("{label} hertz")));
            let active = response.hovered() || response.dragged();
            // Blocks from the middle line out to the gain, like a level meter.
            let y = to_y(value);
            let width = (step * 0.5).round();
            let unit = 8.0;
            let floors = (inner.height() / 2.0 / unit) as i32;
            for floor in -floors..floors {
                let top = zero + floor as f32 * unit;
                let middle = top + unit / 2.0;
                let lit = (middle > zero.min(y)) && (middle < zero.max(y));
                let far = (floor * 2 + 1).unsigned_abs() as usize * 5 / (floors as usize * 2);
                let color = if !lit {
                    palette.surface_raised
                } else if on {
                    palette.ramp[far.min(4)]
                } else {
                    accent
                };
                let block = Rect::from_min_size(pos2(x - width / 2.0, top + 1.0), vec2(width, unit - 2.0));
                ui.painter().rect_filled(block, 0.0, color);
            }
            let grip = vec2(width + if active { 10.0 } else { 6.0 }, 6.0);
            let color = if on { palette.text } else { palette.muted };
            ui.painter()
                .rect_filled(Rect::from_center_size(pos2(x, y), grip), 0.0, color);
            let shown = if active { format!("{value:+.1}") } else { label };
            ui.painter().text(
                pos2(x, rect.bottom() - 18.0),
                Align2::CENTER_CENTER,
                shown.to_uppercase(),
                theme::label(),
                if active { palette.text } else { palette.muted },
            );
            let mut new = None;
            if response.double_clicked() {
                new = Some(0.0);
            } else if response.dragged() || response.clicked() {
                new = response.interact_pointer_pos().map(|p| {
                    let gain = egui::remap_clamp(p.y, inner.top()..=inner.bottom(), MAX_GAIN_DB..=-MAX_GAIN_DB);
                    // Settle on zero when close to it.
                    if gain.abs() < 0.6 { 0.0 } else { (gain * 2.0).round() / 2.0 }
                });
            }
            if let Some(new) = new
                && new != value
            {
                if slot == 0 {
                    self.settings.eq.preamp_db = new;
                } else {
                    self.settings.eq.bands[slot - 1] = new;
                }
                self.settings.eq.enabled = true;
                self.act(Action::EqChanged);
            }
        }
    }

    fn privacy_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Look-ups and window", palette);
        self.catalog_toggle(ui, palette);
        let mut online = self.settings.online_lyrics;
        if widgets::toggle(
            ui,
            &mut online,
            "Look for lyrics online",
            "Sends title, artist, album and length to LRCLIB when no .lrc file exists",
            palette,
        ) {
            self.settings.online_lyrics = online;
            self.lyrics_for = None;
            self.persist();
        }
        let mut tray = self.settings.close_to_tray;
        if self.system.has_tray()
            && widgets::toggle(ui, &mut tray, "Keep playing in the tray", "Closing the window leaves Vela running", palette)
        {
            self.settings.close_to_tray = tray;
            self.persist();
        }
        let mut top = self.settings.mini_on_top;
        if widgets::toggle(ui, &mut top, "Mini player stays on top", "", palette) {
            self.settings.mini_on_top = top;
            self.persist();
        }
    }

    fn about_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        self.update_settings(ui, palette);
        heading(ui, "Library", palette);
        let folder = self.library.root.display().to_string();
        let lines = [
            format!(
                "{}, {}, {}",
                widgets::count(self.files.len(), "song"),
                widgets::count(self.shelf.albums.len(), "album"),
                widgets::count(self.shelf.artists.len(), "artist"),
            ),
            format!("Music: {}", folder.trim_start_matches(r"\\?\")),
            format!("Vela's own files: {}", self.paths.folder().display()),
        ];
        for line in lines {
            ui.label(egui::RichText::new(line).color(palette.secondary));
            ui.add_space(5.0);
        }
        ui.label(
            egui::RichText::new("Vela never changes your music files or the exported playlists.")
                .color(palette.muted),
        );
        ui.add_space(14.0);
        self.music_settings(ui, palette);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            let hidden = self.store.hidden.iter().filter(|name| *name != "Liked Songs").count();
            if hidden > 0 {
                let label = format!("Restore {}", widgets::count(hidden, "deleted playlist"));
                if widgets::button(ui, Some(Icon::History), &label, false, palette).clicked() {
                    self.act(Action::RestoreHidden);
                }
            }
            let out = self.kept_out().len();
            if out > 0 {
                let label = format!("Hidden songs ({})", widgets::number(out));
                if widgets::button(ui, Some(Icon::EyeOff), &label, false, palette).clicked() {
                    self.act(Action::Open(Page::Hidden));
                }
            }
            if widgets::button(ui, Some(Icon::Keyboard), "Shortcuts", false, palette).clicked() {
                self.act(Action::Shortcuts);
            }
            if widgets::button(ui, Some(Icon::ExternalLink), "velakelpie.com", false, palette).clicked() {
                self.act(Action::Link(env!("CARGO_PKG_HOMEPAGE").into()));
            }
            if widgets::button(ui, Some(Icon::Trash2), "Clear listening history", false, palette).clicked() {
                self.act(Action::AskClearHistory);
            }
        });
    }

    fn support_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "Support Vela", palette);
        let line = "Vela is free. If you like it, you can buy me a coffee.";
        ui.label(egui::RichText::new(line).color(palette.secondary));
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for (icon, name, link) in [
                (Icon::Mug, "Ko-fi", KOFI),
                (Icon::ExternalLink, "Twitter", TWITTER),
                (Icon::ExternalLink, "GitHub", GITHUB),
            ] {
                if widgets::button(ui, Some(icon), name, link == KOFI, palette).clicked() {
                    self.act(Action::Link(link.into()));
                }
            }
        });
    }
}

pub(super) fn heading(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.add_space(30.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let mark = Rect::from_center_size(pos2(rect.left() + 5.0, rect.center().y), vec2(10.0, 10.0));
    ui.painter().rect_filled(mark, 0.0, palette.accent);
    widgets::text(ui, pos2(mark.right() + 12.0, rect.center().y), text, theme::display(22.0), palette.text, rect.width() - 30.0);
    widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    ui.add_space(8.0);
}

pub(super) fn choice(ui: &mut Ui, label: &str, palette: &Palette, content: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    widgets::text(ui, rect.left_center(), label, theme::medium(14.5), palette.text, 140.0);
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.with_min_x(rect.left() + 130.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 8.0;
    content(&mut row);
}
