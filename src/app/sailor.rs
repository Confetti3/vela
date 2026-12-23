//! The profile: level, badges and who sails along, all worked out from the
//! listening history on this computer.

use super::*;
use crate::icons::{self, Icon};
use crate::mates::Mate;
use crate::pixel;
use crate::profile::{Badge, Progress, Tally, rank};
use egui::{Align2, ScrollArea, Sense};

fn emblem(badge: Badge) -> Icon {
    match badge {
        Badge::FirstEntry => Icon::PlayFilled,
        Badge::ChartMaker => Icon::Music,
        Badge::WideWater => Icon::Disc3,
        Badge::OldFriend => Icon::HeartFilled,
        Badge::NightWatch => Icon::Telescope,
        Badge::EarlyTide => Icon::Sparkles,
        Badge::FullWeek => Icon::Repeat,
        Badge::FullMoon => Icon::History,
        Badge::LongHaul => Icon::Timer,
        Badge::HundredHours => Icon::AudioLines,
        Badge::ThousandPlays => Icon::ListMusic,
        Badge::AllWeathers => Icon::Sailboat,
    }
}

/// A row of blocks, `share` of them lit.
fn blocks(ui: &Ui, rect: Rect, share: f32, palette: &Palette) {
    let step = (rect.height() + 2.0).max(6.0);
    let count = (rect.width() / step).floor().max(1.0) as usize;
    // Anything begun shows, and only a full one looks full.
    let lit = if share >= 1.0 { count } else { ((share * count as f32).ceil() as usize).min(count - 1) };
    for block in 0..count {
        let min = pos2(rect.left() + block as f32 * step, rect.top());
        let color = if block < lit { palette.ramp[4 - (block * 5 / count).min(4)] } else { palette.track_fill };
        ui.painter().rect_filled(Rect::from_min_size(min, vec2(step - 2.0, rect.height())), 0.0, color);
    }
}

impl VelaApp {
    /// Who sails along: the one chosen, if the level still allows it.
    pub(super) fn mate(&self) -> Mate {
        let mate = self.settings.mate;
        if mate.level() <= self.tally.level() { mate } else { Mate::default() }
    }

    /// Who is on deck, unless levels are switched off.
    pub(super) fn aboard(&self) -> Option<Mate> {
        self.settings.levels.then(|| self.mate())
    }

    /// Count the history again, and say so when a play brought something.
    pub(super) fn grow(&mut self) {
        let before = std::mem::replace(&mut self.tally, Tally::of(&self.history.plays));
        if !self.settings.levels {
            return;
        }
        let (old, level) = (before.level(), self.tally.level());
        if level > old {
            let joined = Mate::ALL.into_iter().find(|mate| (old + 1..=level).contains(&mate.level()));
            let news = match joined {
                Some(mate) => format!("The {} has come aboard.", mate.name().to_lowercase()),
                None if rank(old) != rank(level) => format!("You sail as {} now.", rank(level).to_lowercase()),
                None => format!("{} XP so far.", widgets::number(self.tally.xp as usize)),
            };
            self.toast(format!("Level {level}. {news}"));
            return;
        }
        let earned = self.tally.badges.iter().zip(&before.badges).find(|(now, then)| now.earned() && !then.earned());
        if let Some((progress, _)) = earned {
            self.toast(format!("New badge: {}", progress.badge.name()));
        }
    }

    pub(super) fn draw_profile(&mut self, ui: &mut Ui, palette: &Palette) {
        ScrollArea::vertical().id_salt("page-profile").auto_shrink(false).show(ui, |ui| {
            self.draw_sailor_card(ui, palette);
            self.section_title(ui, "On deck", palette);
            self.draw_mates(ui, palette);
            let earned = self.tally.badges.iter().filter(|badge| badge.earned()).count();
            let title = format!("Badges, {earned} of {}", Badge::ALL.len());
            self.section_title(ui, &title, palette);
            self.draw_badges(ui, palette);
            ui.add_space(60.0);
        });
    }

    fn draw_sailor_card(&mut self, ui: &mut Ui, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, theme::alpha(palette.surface, palette.veil));
        let mate = self.mate();
        let picture = Rect::from_min_size(rect.min, vec2(199.0, 199.0));
        ui.painter().rect_filled(picture, 0.0, theme::mix(palette.ramp[4], Color32::from_rgb(20, 23, 32), 0.35));
        pixel::sprite(ui, picture.shrink(34.0), mate.art(), |code| mate.color(code));
        widgets::vline(ui, rect, picture.right(), palette);

        let left = picture.right() + 28.0;
        let width = (rect.right() - left - 28.0).max(80.0);
        let field = Rect::from_min_size(pos2(left, rect.top() + 26.0), vec2(width.min(520.0), 44.0));
        let edit = egui::TextEdit::singleline(&mut self.settings.sailor)
            .id(ui.scope_id().with("sailor"))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(theme::display(33.0))
            .text_color(palette.text)
            .hint_text(egui::RichText::new("Your name").font(theme::display(33.0)).color(palette.muted))
            .char_limit(24);
        // Its own place, so the page below does not move up to it.
        let named = ui.new_child(UiBuilder::new().max_rect(field)).put(field, edit);
        widgets::describe(&named, egui::Role::TextInput, "Your name");
        if named.changed() {
            self.persist();
        }
        if named.hovered() || named.has_focus() {
            widgets::hline(ui, field, field.bottom(), palette);
        }

        let (level, (have, need)) = (self.tally.level(), self.tally.within());
        let line = format!("Level {level}  /  {}", self.tally.rank());
        widgets::caption(ui, pos2(left, rect.top() + 92.0), &line, palette.accent, width);
        let bar = Rect::from_min_size(pos2(left, rect.top() + 110.0), vec2(width.min(640.0), 14.0));
        blocks(ui, bar, have as f32 / need.max(1) as f32, palette);
        let number = |n: u64| widgets::number(n as usize);
        let left_over = format!("{} XP  /  {} to level {}", number(self.tally.xp), number(need.saturating_sub(have)), level + 1);
        widgets::caption(ui, pos2(left, rect.top() + 142.0), &left_over, palette.secondary, width);
        let rules = "1 XP a minute, 10 for a song you had not heard, 25 for a day with music.";
        widgets::text(ui, pos2(left, rect.top() + 168.0), rules, theme::regular(13.0), palette.muted, width);
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    fn draw_mates(&mut self, ui: &mut Ui, palette: &Palette) {
        let across = ui.available_width();
        let columns = if across > 900.0 { 8 } else { 4 };
        let (body, _) = ui.allocate_exact_size(vec2(across, (8 / columns) as f32 * 132.0), Sense::hover());
        let (width, level, chosen) = (across / columns as f32, self.tally.level(), self.mate());
        for (index, mate) in Mate::ALL.into_iter().enumerate() {
            let min = body.min + vec2((index % columns) as f32 * width, (index / columns) as f32 * 132.0);
            let cell = Rect::from_min_size(min, vec2(width - 1.0, 131.0));
            let open = mate.level() <= level;
            let sense = if open { Sense::click() } else { Sense::hover() };
            let response = ui.interact(cell, ui.scope_id().with(("mate", index)), sense);
            let label = if open { mate.name().to_owned() } else { format!("Level {}", mate.level()) };
            widgets::describe(&response, egui::Role::Button, &label);
            if open && (response.hovered() || response.has_focus()) {
                ui.painter().rect_filled(cell, 0.0, palette.surface_hover);
            }
            let art = Rect::from_center_size(cell.center() - vec2(0.0, 14.0), vec2(72.0, 72.0));
            // Until then only the outline is known.
            pixel::sprite(ui, art, mate.art(), |code| {
                let color = mate.color(code)?;
                Some(if open { color } else { palette.track_fill })
            });
            let color = if open { palette.text } else { palette.muted };
            let foot = pos2(cell.center().x, cell.bottom() - 20.0);
            ui.painter().text(foot, Align2::CENTER_CENTER, label.to_uppercase(), theme::label(), color);
            if open && mate == chosen {
                pixel::handles(ui, cell.shrink(4.0), palette.accent);
            }
            widgets::vline(ui, cell, cell.right(), palette);
            widgets::hline(ui, cell, cell.bottom(), palette);
            if response.clicked() {
                self.settings.mate = mate;
                self.persist();
            }
        }
    }

    fn draw_badges(&self, ui: &mut Ui, palette: &Palette) {
        let across = ui.available_width();
        let columns = ((across / 270.0) as usize).clamp(1, 4);
        let rows = self.tally.badges.len().div_ceil(columns);
        let (body, _) = ui.allocate_exact_size(vec2(across, rows as f32 * 96.0), Sense::hover());
        let width = across / columns as f32;
        for (index, progress) in self.tally.badges.iter().enumerate() {
            let min = body.min + vec2((index % columns) as f32 * width, (index / columns) as f32 * 96.0);
            draw_badge(ui, Rect::from_min_size(min, vec2(width - 1.0, 95.0)), progress, palette);
        }
    }

    /// The way in from the masthead: who sails along, and the level.
    pub(super) fn draw_sailor_cell(&mut self, ui: &Ui, rect: Rect, palette: &Palette) {
        let level = self.tally.level();
        let label = format!("Profile, level {level}");
        let here = self.page == Page::Profile && !self.stage;
        if widgets::Cell::new(&label).active(here).show(ui, rect, "profile", palette).clicked() {
            self.act(Action::Open(Page::Profile));
        }
        let mate = self.mate();
        let art = Rect::from_center_size(rect.center(), vec2(30.0, 28.0));
        pixel::sprite(ui, art, mate.art(), |code| mate.color(code));
    }
}

fn draw_badge(ui: &Ui, cell: Rect, progress: &Progress, palette: &Palette) {
    let earned = progress.earned();
    let tile = Rect::from_min_size(cell.min + vec2(20.0, 22.0), vec2(50.0, 50.0));
    ui.painter().rect_filled(tile, 0.0, if earned { palette.accent } else { palette.surface_raised });
    pixel::notch(ui, tile, palette.page());
    let ink = if earned { palette.accent_text } else { palette.muted };
    icons::paint(ui, emblem(progress.badge), tile.center(), 24.0, ink);
    let x = tile.right() + 16.0;
    let width = cell.right() - x - 14.0;
    let color = if earned { palette.text } else { palette.secondary };
    widgets::text(ui, pos2(x, cell.top() + 28.0), progress.badge.name(), theme::medium(14.5), color, width);
    widgets::text(ui, pos2(x, cell.top() + 48.0), progress.badge.detail(), theme::regular(13.0), palette.muted, width);
    if !earned {
        let share = progress.have as f32 / progress.need.max(1) as f32;
        let count = format!("{} / {}", widgets::number(progress.have as usize), widgets::number(progress.need as usize));
        let room = 84.0;
        blocks(ui, Rect::from_min_size(pos2(x, cell.top() + 64.0), vec2((width - room).max(20.0), 6.0)), share, palette);
        ui.painter().text(pos2(cell.right() - 14.0, cell.top() + 67.0), Align2::RIGHT_CENTER, count, theme::label(), palette.muted);
    }
    widgets::vline(ui, cell, cell.right(), palette);
    widgets::hline(ui, cell, cell.bottom(), palette);
}
