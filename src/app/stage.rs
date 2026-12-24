//! The Stage, a full-window player with pixel visuals, and the mini player.

use super::voyage::{TOUCH, Touch, Voyage};
use super::*;
use crate::icons::{self, Icon};
use crate::pixel::{self, Canvas};
use crate::widgets::Cell;
use egui::{Sense, Vec2, ViewportCommand};

pub(super) const MINI_SIZE: Vec2 = vec2(400.0, 132.0);
pub(super) const VISUALS: [&str; 5] = ["Voyage", "Halo", "Skyline", "Poster", "MilkDrop"];
pub(super) const MILKDROP: usize = 4;
const TOP: f32 = 48.0;

impl VelaApp {
    /// Bring the spectrum up to date and keep frames coming while it moves.
    pub(super) fn listen(&mut self, ui: &Ui, pace: Duration) {
        let rate = self.player.samples(&mut self.samples);
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        if !self.player.is_playing() {
            self.samples.fill(0.0);
        }
        self.analyzer.update(&self.samples, rate.max(1), dt);
        let settling = self.analyzer.bars().iter().any(|bar| *bar > 0.01);
        if self.player.is_playing() || settling {
            ui.ctx().request_repaint_after(pace);
        }
    }

    /// Take clicks and drags on the sea, and keep it moving until they are over.
    pub(super) fn touch_sea(&mut self, ui: &Ui, rect: Rect) -> egui::Response {
        let now = ui.input(|i| i.time) as f32;
        self.touches.retain(|touch| (0.0..TOUCH).contains(&(now - touch.born)));
        let sea = ui.interact(rect, ui.scope_id().with("sea"), Sense::click_and_drag());
        let pressed = sea.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
        if let Some(at) = sea.interact_pointer_pos() {
            let at = ((at.x - rect.left()) / rect.width(), (at.y - rect.top()) / rect.height());
            // Dragging leaves a wake, a step at a time.
            let far = |last: &Touch| (last.at.0 - at.0).hypot(last.at.1 - at.1) > 0.02;
            if pressed || (sea.dragged() && self.touches.last().is_none_or(far)) {
                if self.touches.len() >= 24 {
                    self.touches.remove(0);
                }
                self.touches.push(Touch { at, born: now, small: !pressed });
            }
        }
        if !self.touches.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        sea
    }

    /// Always dark, and coloured by the cover.
    pub(super) fn stage_palette(&self) -> Palette {
        let ramp = theme::ramp_from(self.tint);
        Palette::new(true, ramp[2]).with_ramp(ramp)
    }

    pub(super) fn draw_stage(&mut self, ui: &mut Ui, palette: &Palette) {
        // The sea is drawn 20 times a second; the bars want every frame.
        let calm = self.settings.visual.is_multiple_of(VISUALS.len());
        self.listen(ui, Duration::from_millis(if calm { 33 } else { 16 }));
        ui.visuals_mut().override_text_color = Some(palette.text);
        let whole = ui.max_rect();
        let area = whole.with_min_y(whole.top() + TOP);
        let visual = self.settings.visual % VISUALS.len();
        let seed = self.current().map_or(3, |track| pixel::hash(&self.library.tracks[track].id));
        match visual {
            0 => {
                self.touch_sea(ui, area);
                self.draw_voyage(ui, area, palette);
            }
            2 => self.draw_skyline(ui, area, palette),
            3 => {
                let cell = (area.width() / 150.0).max(6.0).round();
                pixel::poster(ui, area, cell, seed, &palette.ramp, palette.background, false);
            }
            MILKDROP => self.paint_milk(ui, area, true),
            _ => {}
        }
        self.draw_stage_bar(ui, whole.with_max_y(area.top()), palette);
        let Some(index) = self.current() else {
            pages::plate(ui, area.min + vec2(40.0, 70.0), "Play something.", theme::display(44.0), palette.text, area.width() - 80.0, palette);
            return;
        };

        let has_lyrics = matches!(&self.lyrics, LyricsState::Ready(lyrics) if !lyrics.is_empty()) && self.settings.stage_lyrics;
        // Lines that know their time float over a scene. Others, and those
        // beside a big cover, get a column.
        let timed = matches!(&self.lyrics, LyricsState::Ready(lyrics) if lyrics.synced);
        let float = has_lyrics && timed && visual.is_multiple_of(2);
        let split = has_lyrics && !float && area.width() > 860.0 && self.settings.panel != SidePanel::Lyrics;
        let main = if split { area.with_max_x(area.left() + area.width() * self.settings.stage_split) } else { area };
        if split {
            let column = Rect::from_min_max(pos2(main.right(), area.top()), area.max);
            ui.painter()
                .rect_filled(column, 0.0, theme::alpha(palette.background, 0.86));
            widgets::vline(ui, column, column.left(), palette);
            let edge = column.with_max_x(column.left() + 1.0);
            let grip = widgets::grip(ui, edge, "stage-split", "Width of the lyrics", palette);
            if let Some(at) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
                self.settings.stage_split = ((at.x - area.left()) / area.width()).clamp(0.35, 0.75);
            }
            if grip.drag_stopped() {
                self.persist();
            }
            let inner = column.shrink2(vec2(16.0, 0.0));
            let mut words = ui.new_child(UiBuilder::new().max_rect(inner));
            words.set_clip_rect(inner);
            self.draw_lyrics(&mut words, 28.0, palette);
        }
        if visual == MILKDROP {
            self.draw_stage_milk(ui, main, palette);
        }
        if float {
            self.draw_floating_lyrics(ui, main, palette);
        }
        // MilkDrop gets the whole picture once the song has introduced itself.
        let quiet = visual == MILKDROP && self.position() > 9.0 && !self.milk_steered();
        if quiet {
            return;
        }
        let track = self.library.tracks[index].clone();
        if visual.is_multiple_of(2) {
            // Cover and name in the corner, clear of the water.
            let side = (main.height() * 0.32).clamp(96.0, 260.0);
            let art = Rect::from_min_size(main.min + vec2(40.0, 40.0), Vec2::splat(side));
            self.paint_cover(ui, art, &track.album_id);
            let at = pos2(art.right() + 32.0, art.top() + 30.0);
            self.draw_stage_name(ui, index, at, main.right() - at.x - 30.0, false, palette);
        } else {
            let room = main.height() - 150.0;
            let share = if visual == 1 { 0.62 } else { 0.86 };
            let side = (room * share).min(main.width() * 0.6).max(110.0).floor();
            let center = pos2(main.center().x, main.top() + 20.0 + room / 2.0);
            let art = Rect::from_center_size(center, Vec2::splat(side));
            if visual == 1 {
                self.draw_halo(ui, main, art, room, palette);
            }
            self.paint_cover(ui, art, &track.album_id);
            let at = pos2(main.center().x, main.bottom() - 92.0);
            self.draw_stage_name(ui, index, at, main.width() - 60.0, true, palette);
        }
    }

    /// The line being sung, large over the scene, with its neighbours fainter
    /// above and below.
    fn draw_floating_lyrics(&self, ui: &Ui, area: Rect, palette: &Palette) {
        let LyricsState::Ready(lyrics) = &self.lyrics else { return };
        let now = (self.position().max(0.0) * 1000.0) as u64;
        let current = lyrics.current(now);
        if self.player.is_playing()
            && let Some(next) = lyrics.lines.iter().filter_map(|line| line.at_ms).find(|at| *at > now)
        {
            ui.ctx().request_repaint_after(Duration::from_millis((next - now).clamp(15, 500)));
        }
        let size = (area.width() / 26.0).clamp(24.0, 46.0).round();
        let width = area.width() * 0.82;
        let middle = area.top() + area.height() * 0.62;
        let line = |index: Option<usize>| index.and_then(|index| lyrics.lines.get(index)).map_or("", |line| line.text.trim());
        // A new line rises into place.
        let started = current.and_then(|index| lyrics.lines[index].at_ms).unwrap_or(0);
        let fresh = 1.0 - (now.saturating_sub(started) as f32 / 260.0).min(1.0);
        if fresh > 0.0 && self.player.is_playing() {
            ui.ctx().request_repaint();
        }
        let block = |text: &str, font: egui::FontId, color: Color32, solid: f32, top: f32, up: bool| -> Rect {
            let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
            job.halign = egui::Align::Center;
            let words = ui.painter().layout_job(job);
            let height = words.size().y;
            let top = if up { top - height } else { top };
            let rect = Rect::from_center_size(pos2(area.center().x, top + height / 2.0), words.size());
            if !text.is_empty() {
                // Each row sits on its own block, like the titles.
                for row in &words.rows {
                    let place = row.rect().translate(vec2(area.center().x, top)).expand2(vec2(12.0, 2.0));
                    ui.painter().rect_filled(place, 0.0, theme::alpha(palette.background, solid));
                }
                ui.painter().galley(pos2(area.center().x, top), words, color);
            }
            rect
        };
        let shift = (fresh * fresh * 14.0).round();
        let here = block(line(current), theme::bold(size), theme::alpha(palette.text, 1.0 - fresh * 0.6), 0.82, middle - size * 0.6 + shift, false);
        let small = theme::medium((size * 0.5).round());
        let before = current.and_then(|index| index.checked_sub(1));
        block(line(before), small.clone(), theme::alpha(palette.text, 0.68), 0.74, here.top() - 16.0, true);
        let after = current.map_or(0, |index| index + 1);
        block(line(Some(after)), small, theme::alpha(palette.text, 0.8), 0.74, here.bottom() + 16.0, false);
    }

    /// The title as a selected block, with who made it underneath.
    fn draw_stage_name(&self, ui: &Ui, index: usize, at: egui::Pos2, width: f32, centered: bool, palette: &Palette) {
        let track = &self.library.tracks[index];
        let mut size = 44.0;
        while size > 22.0 {
            let natural = ui
                .painter()
                .layout_no_wrap(track.title.clone(), theme::display(size), palette.text);
            if natural.size().x <= width - 24.0 {
                break;
            }
            size -= 11.0;
        }
        let title = widgets::galley(ui, &track.title, theme::display(size), palette.accent_text, width - 24.0);
        let left = |across: f32| {
            if centered { (at.x - across / 2.0).round() } else { at.x }
        };
        let block = Rect::from_min_size(
            pos2(left(title.size().x + 24.0), (at.y - title.size().y / 2.0 - 5.0).round()),
            title.size() + vec2(24.0, 10.0),
        );
        ui.painter().rect_filled(block, 0.0, palette.accent);
        ui.painter()
            .galley(block.min + vec2(12.0, 5.0), title, palette.accent_text);
        pixel::handles(ui, block.expand(4.0), palette.text);
        let artists = track.artists.replace(';', ", ");
        let names = widgets::galley(ui, &artists, theme::bold(18.0), palette.text, width - 20.0);
        let place = pos2(left(names.size().x) + if centered { 0.0 } else { 8.0 }, block.bottom() + 28.0);
        pages::plate(ui, place, &artists, theme::bold(18.0), palette.text, width - 20.0, palette);
    }

    fn draw_stage_bar(&mut self, ui: &mut Ui, bar: Rect, palette: &Palette) {
        ui.painter().rect_filled(bar, 0.0, palette.background);
        let home = Rect::from_min_size(bar.min, vec2(52.0, bar.height() - 1.0));
        if Cell::new("Back to Home").icon(Icon::House).show(ui, home, "stage-home", palette).clicked() {
            self.act(Action::Open(Page::Home));
        }
        widgets::vline(ui, bar, home.right(), palette);
        let mut x = home.right() + 1.0;
        for (index, name) in VISUALS.iter().enumerate() {
            let on = self.settings.visual % VISUALS.len() == index;
            let cell = Cell::new(name).text(name).filled(on).active(on);
            let width = (cell.width(ui) + 18.0).ceil();
            let rect = Rect::from_min_max(pos2(x, bar.top()), pos2(x + width, bar.bottom() - 1.0));
            if cell.show(ui, rect, ("visual", index), palette).clicked() {
                self.settings.visual = index;
                self.persist();
            }
            widgets::vline(ui, bar, rect.right(), palette);
            x = rect.right() + 1.0;
        }
        let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let mut right = bar.right();
        let words = self.settings.stage_lyrics;
        for (index, icon, label) in [
            (0, Icon::X, "Leave the Stage (Esc)"),
            (
                1,
                if full { Icon::Minimize2 } else { Icon::Maximize2 },
                if full { "Leave full screen" } else { "Full screen" },
            ),
            (2, Icon::MicVocal, if words { "Hide the lyrics" } else { "Show the lyrics" }),
        ] {
            let rect = Rect::from_min_max(pos2(right - 52.0, bar.top()), pos2(right, bar.bottom() - 1.0));
            if Cell::new(label).icon(icon).active(index == 2 && words).show(ui, rect, ("stage-window", index), palette).clicked() {
                if index == 0 {
                    self.act(Action::Stage(false));
                } else if index == 2 {
                    self.settings.stage_lyrics = !words;
                    self.persist();
                } else {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(!full));
                }
            }
            right = rect.left();
            widgets::vline(ui, bar, right, palette);
        }
        widgets::hline(ui, bar, bar.bottom() - 1.0, palette);
    }

    fn draw_voyage(&self, ui: &Ui, area: Rect, palette: &Palette) {
        let duration = self.duration();
        let mut scene = Voyage::in_colors(&palette.ramp, palette.background);
        scene.bars = self.analyzer.lively();
        scene.dress = self.dress();
        scene.mate = self.aboard();
        scene.touches = &self.touches;
        scene.time = ui.input(|i| i.time) as f32;
        scene.progress = if duration > 0.0 { self.position() / duration } else { 0.0 };
        scene.paint(ui, area, (area.width() / 300.0).max(3.0).round(), palette);
    }

    /// Blocks growing out of all four sides of the cover, low notes in the
    /// middle of each.
    fn draw_halo(&self, ui: &Ui, area: Rect, art: Rect, room: f32, palette: &Palette) {
        let bars = self.analyzer.bars();
        let across: i32 = 23;
        let mut canvas = Canvas::new(ui, area, art.width() / across as f32);
        let cell = canvas.cell;
        let left = ((art.left() - area.left()) / cell).round() as i32;
        let top = ((art.top() - area.top()) / cell).round() as i32;
        let reach = (((room - art.height()) / 2.0 / cell) as i32 - 1).max(2);
        for index in 0..across {
            let from_middle = (index - across / 2).unsigned_abs() as usize;
            let place = from_middle * (bars.len() - 1) / (across as usize / 2);
            let level = bars[place].max(*bars.get(place + 1).unwrap_or(&0.0));
            let length = 1 + (level * (reach - 1) as f32).round() as i32;
            for step in 0..length {
                let color = palette.ramp[(step as usize * 5 / reach as usize).min(4)];
                for (column, row) in [
                    (left + index, top - 2 - step),
                    (left + index, top + across + 1 + step),
                    (left - 2 - step, top + index),
                    (left + across + 1 + step, top + index),
                ] {
                    canvas.put(column, row, color);
                }
            }
        }
        canvas.paint(ui);
        // Gaps turn the solid shape into separate blocks.
        let thin = cell * 0.18;
        for index in 0..=across {
            let at = index as f32 * cell;
            let (x, y) = (area.left() + left as f32 * cell + at, area.top() + top as f32 * cell + at);
            let span = (reach + 2) as f32 * cell;
            let color = palette.background;
            for rect in [
                Rect::from_min_max(pos2(x - thin / 2.0, art.top() - span), pos2(x + thin / 2.0, art.top())),
                Rect::from_min_max(pos2(x - thin / 2.0, art.bottom()), pos2(x + thin / 2.0, art.bottom() + span)),
                Rect::from_min_max(pos2(art.left() - span, y - thin / 2.0), pos2(art.left(), y + thin / 2.0)),
                Rect::from_min_max(pos2(art.right(), y - thin / 2.0), pos2(art.right() + span, y + thin / 2.0)),
            ] {
                ui.painter().rect_filled(rect, 0.0, color);
            }
        }
    }

    /// Stacked blocks across the whole width, with falling peaks.
    fn draw_skyline(&self, ui: &Ui, area: Rect, palette: &Palette) {
        let bars = self.analyzer.bars();
        let peaks = self.analyzer.peaks();
        let mut canvas = Canvas::new(ui, area, 1.0);
        let step = canvas.columns as f32 / bars.len() as f32;
        let unit = (step.round() as i32).clamp(8, 26);
        let gap = (unit / 6).max(1);
        let floors = (canvas.rows as f32 * 0.9 / unit as f32) as i32;
        let ground = canvas.rows;
        for (index, (level, peak)) in bars.iter().zip(peaks).enumerate() {
            let left = (index as f32 * step) as i32;
            let width = ((index + 1) as f32 * step) as i32 - left - gap;
            let lit = (level * floors as f32).round() as i32;
            for floor in 0..floors {
                // Unlit floors stay faintly visible, like windows at night.
                let color = if floor < lit {
                    palette.ramp[4 - (floor * 5 / floors).clamp(0, 4) as usize]
                } else if floor == (peak * floors as f32) as i32 && *peak > 0.02 {
                    palette.text
                } else if floor < floors * 2 / 5 {
                    palette.surface
                } else {
                    continue;
                };
                canvas.block(left, ground - (floor + 1) * unit, width, unit - gap, color);
            }
        }
        canvas.paint(ui);
    }

    pub(super) fn draw_mini(&mut self, ui: &mut Ui, palette: &Palette) {
        self.listen(ui, Duration::from_millis(33));
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, palette.surface);
        // The window has no title bar, so any free spot moves it.
        let grab = ui.interact(area, ui.scope_id().with("mini-move"), Sense::click_and_drag());
        if grab.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if grab.double_clicked() {
            self.act(Action::Mini(false));
        }
        let split = area.top() + 84.0;
        let art = Rect::from_min_size(area.min, Vec2::splat(84.0));
        let current = self.current();
        let cover = current.map(|track| self.cover(track).to_owned()).unwrap_or_default();
        if current.is_some() {
            self.paint_cover(ui, art, &cover);
        } else {
            ui.painter().rect_filled(art, 0.0, palette.surface_raised);
            icons::paint(ui, Icon::Sailboat, art.center(), 36.0, palette.muted);
        }
        let keys = Rect::from_min_max(pos2(area.right() - 84.0, area.top()), pos2(area.right(), split));
        let play = Rect::from_min_max(pos2(keys.left() - 84.0, area.top()), pos2(keys.left(), split));
        let playing = self.player.is_playing();
        if widgets::play_cell(ui, play, playing, true, "play", palette).clicked() {
            self.act(Action::Toggle);
        }
        for (index, (icon, label)) in [
            (Icon::SkipBackFilled, "Previous (P)"),
            (Icon::SkipForwardFilled, "Next (N)"),
            (Icon::Maximize2, "Back to the full window"),
            (Icon::X, "Close Vela"),
        ]
        .into_iter()
        .enumerate()
        {
            let min = keys.min + vec2((index % 2) as f32 * 42.0, (index / 2) as f32 * 42.0);
            let key = Rect::from_min_size(min, Vec2::splat(42.0));
            if Cell::new(label).icon(icon).show(ui, key, ("mini", index), palette).clicked() {
                match index {
                    0 => self.act(Action::Previous),
                    1 => self.act(Action::Next),
                    2 => self.act(Action::Mini(false)),
                    _ => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                }
            }
        }
        widgets::hline(ui, keys, keys.center().y, palette);
        widgets::vline(ui, keys, keys.center().x, palette);

        let (title, artists) = current.map_or_else(
            || ("Nothing playing.".to_owned(), "Space starts it".to_owned()),
            |index| {
                let track = &self.library.tracks[index];
                (track.title.clone(), track.artists.replace(';', ", "))
            },
        );
        let x = art.right() + 12.0;
        let width = play.left() - x - 8.0;
        let y = art.center().y;
        widgets::text(ui, pos2(x, y - 10.0), &title, theme::bold(14.5), palette.text, width);
        widgets::text(ui, pos2(x, y + 11.0), &artists, theme::regular(13.0), palette.secondary, width);
        widgets::hline(ui, area, split, palette);
        let seek = Rect::from_min_max(pos2(area.left() + 12.0, split + 6.0), area.max - vec2(12.0, 5.0));
        self.draw_seek(ui, seek, palette);
    }
}
