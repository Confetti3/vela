//! Shared drawing helpers: elided text, links, cells, buttons, meters and the
//! waveform seek bar. Everything has square corners and sits on hairlines.

use crate::icons::{self, Icon};
use crate::pixel;
use crate::theme::{self, Palette, alpha, mix};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, FontId, Galley, Id, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

pub fn galley(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    ui.painter().layout_job(job)
}

/// One line of text, vertically centred on `pos.y` and elided to `width`.
pub fn text(ui: &Ui, pos: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let galley = galley(ui, text, font, color, width);
    let rect = Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

/// A small pixel caption in capitals.
pub fn caption(ui: &Ui, pos: Pos2, label: &str, color: Color32, width: f32) -> Rect {
    text(ui, pos, &label.to_uppercase(), theme::label(), color, width)
}

pub fn hline(ui: &Ui, rect: Rect, y: f32, palette: &Palette) {
    line(ui, Rect::from_x_y_ranges(rect.x_range(), y..=y), palette.outline);
}

/// An edge that can be dragged. Lights up under the pointer. The response
/// tells how far it went.
pub fn grip(ui: &Ui, edge: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, palette: &Palette) -> Response {
    let upright = edge.height() > edge.width();
    let reach = if upright { vec2(4.0, 0.0) } else { vec2(0.0, 4.0) };
    let grip = ui.interact(edge.expand2(reach), ui.scope_id().with(id), Sense::drag());
    describe(&grip, Role::Splitter, label);
    if grip.hovered() || grip.dragged() {
        let icon = if upright { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical };
        ui.set_cursor_icon(icon);
        let line = if upright { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) };
        ui.painter().rect_filled(edge.expand2(line), 0.0, palette.accent);
    }
    grip
}

pub fn vline(ui: &Ui, rect: Rect, x: f32, palette: &Palette) {
    line(ui, Rect::from_x_y_ranges(x..=x, rect.y_range()), palette.outline);
}

/// One screen pixel wide whatever the scale, so the grid never blurs.
fn line(ui: &Ui, rect: Rect, color: Color32) {
    let scale = ui.ctx().pixels_per_point();
    let snap = |value: f32| (value * scale).round() / scale;
    let min = pos2(snap(rect.left()), snap(rect.top()));
    let size = vec2(rect.width().max(1.0 / scale), rect.height().max(1.0 / scale));
    ui.painter()
        .rect_filled(Rect::from_min_size(min, size), 0.0, color);
}

/// Text that underlines on hover and can be clicked.
pub fn link(
    ui: &Ui,
    id: Id,
    pos: Pos2,
    label: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Response {
    let galley = galley(ui, label, font, color, width);
    let rect = Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    let response = ui.interact(rect, id, Sense::click());
    describe(&response, Role::Link, label);
    if response.hovered() || response.has_focus() {
        let y = rect.bottom() - 1.0;
        ui.painter()
            .hline(rect.x_range(), y, Stroke::new(1.0, color));
    }
    ui.painter().galley(rect.min, galley, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Name a painted control for screen readers.
pub fn describe(response: &Response, kind: Role, label: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), label));
}

pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, palette: &Palette) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            0.0,
            Stroke::new(2.0, palette.accent),
            StrokeKind::Inside,
        );
    }
}

pub struct IconButton<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub size: f32,
    pub color: Option<Color32>,
    pub active: bool,
    pub enabled: bool,
}

impl<'a> IconButton<'a> {
    pub fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            size: 18.0,
            color: None,
            active: false,
            enabled: true,
        }
    }
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }
    /// Tint with the accent and underline, so state never relies on colour
    /// alone.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show_at(self, ui: &Ui, center: Pos2, id: impl std::hash::Hash + std::fmt::Debug, palette: &Palette) -> Response {
        let rect = Rect::from_center_size(center, Vec2::splat(self.size + 14.0));
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, ui.scope_id().with(id), sense);
        self.paint(ui, response, palette)
    }

    pub fn show(self, ui: &mut Ui, palette: &Palette) -> Response {
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (_, response) = ui.allocate_exact_size(Vec2::splat(self.size + 14.0), sense);
        self.paint(ui, response, palette)
    }

    fn paint(self, ui: &Ui, response: Response, palette: &Palette) -> Response {
        describe(&response, Role::Button, self.label);
        let rest = self.color.unwrap_or(palette.secondary);
        let hover = ui
            .ctx()
            .animate_bool_with_time(response.id, self.enabled && response.hovered(), 0.1);
        let color = if !self.enabled {
            alpha(palette.muted, 0.45)
        } else if self.active {
            palette.accent
        } else {
            mix(rest, palette.text, hover)
        };
        if hover > 0.0 {
            ui.painter()
                .rect_filled(response.rect, 0.0, alpha(palette.text, 0.10 * hover));
        }
        icons::paint(ui, self.icon, response.rect.center(), self.size, color);
        if self.active {
            let foot = response.rect.center_bottom() - vec2(0.0, 1.0);
            ui.painter()
                .rect_filled(Rect::from_center_size(foot, vec2(12.0, 2.0)), 0.0, palette.accent);
        }
        focus_ring(ui, &response, response.rect, palette);
        response.on_hover_text(self.label)
    }
}

/// A cell of a bordered bar: an icon, a caption, or both, filling its space.
pub struct Cell<'a> {
    pub icon: Option<Icon>,
    pub text: Option<&'a str>,
    pub label: &'a str,
    pub active: bool,
    pub filled: bool,
    pub enabled: bool,
}

impl<'a> Cell<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            icon: None,
            text: None,
            label,
            active: false,
            filled: false,
            enabled: true,
        }
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn text(mut self, text: &'a str) -> Self {
        self.text = Some(text);
        self
    }
    /// Accent glyph and a bar along the foot.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// A solid accent block.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Room the caption and icon need.
    pub fn width(&self, ui: &Ui) -> f32 {
        let text = self.text.map_or(0.0, |text| {
            galley(ui, &text.to_uppercase(), theme::label(), Color32::WHITE, 400.0).size().x + 14.0
        });
        text + if self.icon.is_some() { 40.0 } else { 18.0 }
    }

    pub fn show(self, ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, palette: &Palette) -> Response {
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with(id), sense);
        response.widget_info(|| {
            WidgetInfo::selected(Role::Button, self.enabled, self.active, crate::system::keys(self.label))
        });
        let hovered = self.enabled && response.hovered();
        let (fill, color) = if self.filled {
            let fill = if hovered { palette.ramp[1] } else { palette.accent };
            (fill, if hovered { Color32::from_rgb(14, 16, 22) } else { palette.accent_text })
        } else if hovered {
            (palette.surface_hover, palette.text)
        } else if self.active {
            (palette.surface_raised, palette.accent)
        } else if self.enabled {
            (Color32::TRANSPARENT, palette.secondary)
        } else {
            (Color32::TRANSPARENT, alpha(palette.muted, 0.45))
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        if self.active && !self.filled {
            let foot = rect.with_min_y(rect.bottom() - 3.0);
            ui.painter().rect_filled(foot, 0.0, palette.accent);
        }
        let y = rect.center().y;
        match (self.icon, self.text) {
            (Some(icon), None) => icons::paint(ui, icon, rect.center(), 20.0, color),
            (icon, Some(text)) => {
                let lead = if icon.is_some() { 32.0 } else { 0.0 };
                let words = galley(ui, &text.to_uppercase(), theme::label(), color, rect.width() - lead - 8.0);
                let left = rect.center().x - (words.size().x + lead) / 2.0;
                if let Some(icon) = icon {
                    icons::paint(ui, icon, pos2(left + 12.0, y), 20.0, color);
                }
                let at = pos2((left + lead).round(), (y - words.size().y / 2.0).round());
                ui.painter().galley(at, words, color);
            }
            _ => {}
        }
        focus_ring(ui, &response, rect, palette);
        if self.text.is_some_and(|text| text.eq_ignore_ascii_case(self.label)) {
            response
        } else {
            response.on_hover_text(crate::system::keys(self.label))
        }
    }
}

/// The square play button.
pub fn play_button(
    ui: &Ui,
    center: Pos2,
    side: f32,
    playing: bool,
    enabled: bool,
    id: impl std::hash::Hash + std::fmt::Debug,
    palette: &Palette,
) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    play_cell(ui, rect, playing, enabled, id, palette)
}

/// Play or pause as a solid block, with a glyph sized to it.
pub fn play_cell(
    ui: &Ui,
    rect: Rect,
    playing: bool,
    enabled: bool,
    id: impl std::hash::Hash + std::fmt::Debug,
    palette: &Palette,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, ui.scope_id().with(id), sense);
    let label = if playing { "Pause" } else { "Play" };
    describe(&response, Role::Button, label);
    let (fill, glyph) = if !enabled {
        (palette.surface_raised, palette.muted)
    } else if response.hovered() {
        (palette.ramp[1], Color32::from_rgb(14, 16, 22))
    } else {
        (palette.accent, palette.accent_text)
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    let icon = if playing { Icon::PauseFilled } else { Icon::PlayFilled };
    let size = (rect.height() * 0.54).max(20.0);
    let press = if response.is_pointer_button_down_on() { 2.0 } else { 0.0 };
    icons::paint(ui, icon, rect.center() + vec2(0.0, press), size, glyph);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(3.0),
            0.0,
            Stroke::new(2.0, glyph),
            StrokeKind::Inside,
        );
    }
    response.on_hover_text(label)
}

/// A bordered caption, used for filters and choices.
pub fn chip(ui: &mut Ui, label: &str, selected: bool, palette: &Palette) -> Response {
    let color = if selected { palette.background } else { palette.text };
    let galley = galley(ui, &label.to_uppercase(), theme::label(), color, 320.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2((galley.size().x + 24.0).ceil(), 30.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    if selected {
        ui.painter().rect_filled(rect, 0.0, palette.text);
    } else {
        let fill = if response.hovered() { palette.surface_hover } else { palette.background };
        ui.painter().rect_filled(rect, 0.0, fill);
        ui.painter()
            .rect_stroke(rect, 0.0, Stroke::new(1.0, palette.track_fill), StrokeKind::Inside);
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(pos2(at.x.round(), at.y.round()), galley, color);
    focus_ring(ui, &response, rect, palette);
    response
}

/// A labelled button. `primary` fills it with the accent.
pub fn button(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    primary: bool,
    palette: &Palette,
) -> Response {
    let words = galley(ui, &label.to_uppercase(), theme::label(), palette.text, 400.0);
    let lead = if icon.is_some() { 30.0 } else { 0.0 };
    let size = vec2((words.size().x + lead + 30.0).ceil(), 38.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    describe(&response, Role::Button, label);
    let hovered = response.hovered();
    let (fill, color) = match (primary, hovered) {
        (true, true) => (palette.ramp[1], Color32::from_rgb(14, 16, 22)),
        (true, false) => (palette.accent, palette.accent_text),
        (false, true) => (palette.surface_hover, palette.text),
        (false, false) => (palette.background, palette.text),
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    if !primary {
        ui.painter()
            .rect_stroke(rect, 0.0, Stroke::new(1.0, palette.track_fill), StrokeKind::Inside);
    }
    if let Some(icon) = icon {
        icons::paint(ui, icon, pos2(rect.left() + 25.0, rect.center().y), 20.0, color);
    }
    let at = pos2(rect.left() + 15.0 + lead, (rect.center().y - words.size().y / 2.0).round());
    ui.painter().galley_with_override_text_color(at, words, color);
    focus_ring(ui, &response, rect, palette);
    response
}

/// An on/off switch with its label and an explanation.
pub fn toggle(ui: &mut Ui, value: &mut bool, label: &str, detail: &str, palette: &Palette) -> bool {
    let width = ui.available_width();
    let height = if detail.is_empty() { 42.0 } else { 56.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if response.clicked() {
        *value = !*value;
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *value, label));
    let y = rect.center().y;
    let text_width = width - 64.0;
    if detail.is_empty() {
        text(ui, pos2(rect.left(), y), label, theme::medium(14.5), palette.text, text_width);
    } else {
        text(ui, pos2(rect.left(), y - 10.0), label, theme::medium(14.5), palette.text, text_width);
        text(ui, pos2(rect.left(), y + 10.0), detail, theme::regular(13.0), palette.muted, text_width);
    }
    let track = Rect::from_center_size(pos2(rect.right() - 24.0, y), vec2(44.0, 22.0));
    let on = ui
        .ctx()
        .animate_bool_with_time(response.id.with("on"), *value, 0.1);
    ui.painter()
        .rect_filled(track, 0.0, mix(palette.surface_raised, palette.accent, on));
    if !*value {
        ui.painter()
            .rect_stroke(track, 0.0, Stroke::new(1.0, palette.muted), StrokeKind::Inside);
    }
    let x = egui::lerp(track.left() + 11.0..=track.right() - 11.0, on);
    let knob = Rect::from_center_size(pos2(x, y), Vec2::splat(14.0));
    ui.painter()
        .rect_filled(knob, 0.0, mix(palette.secondary, palette.accent_text, on));
    focus_ring(ui, &response, rect, palette);
    response.clicked()
}

/// A stair of blocks that also answers to the wheel. Returns the new value.
pub fn level_slider(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: f32,
    label: &str,
    palette: &Palette,
) -> Option<f32> {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::slider(true, f64::from(value), label));
    let active = response.hovered() || response.dragged();
    let step = 7.0;
    let count = (rect.width() / step).floor().max(2.0) as usize;
    let lit = value.clamp(0.0, 1.0) * count as f32;
    for index in 0..count {
        let height = 4.0 + ((rect.height() - 4.0) * index as f32 / (count - 1) as f32 / 2.0).round() * 2.0;
        let x = rect.left() + index as f32 * step;
        let bar = Rect::from_min_max(pos2(x, rect.bottom() - height), pos2(x + step - 2.0, rect.bottom()));
        let share = (lit - index as f32).clamp(0.0, 1.0);
        let full = if active { palette.accent } else { palette.text };
        ui.painter()
            .rect_filled(bar, 0.0, mix(palette.track_fill, full, share));
    }
    focus_ring(ui, &response, rect.expand(3.0), palette);
    if response.clicked() || response.dragged() {
        let pointer = response.interact_pointer_pos()?;
        return Some(((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    }
    if response.hovered() {
        let wheel = ui.input(|input| input.smooth_scroll_delta().y);
        if wheel != 0.0 {
            return Some((value + wheel * 0.0015).clamp(0.0, 1.0));
        }
    }
    None
}

/// The seek bar, drawn as the song's own waveform in stacked blocks once it is
/// known. Returns the chosen fraction on release: seeking during the drag
/// would restart the decoder on every pointer move.
pub fn seek_bar(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    waveform: Option<&[u8]>,
    progress: f32,
    duration: f32,
    palette: &Palette,
) -> Option<f32> {
    let enabled = duration > 0.0;
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.scope_id().with(id), sense);
    response.widget_info(|| WidgetInfo::slider(enabled, f64::from(progress * duration), "Position"));
    let pointer = ui
        .input(|input| input.pointer.latest_pos())
        .map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    let hovered = enabled && (response.hovered() || response.dragged());
    let shown = if response.dragged() {
        pointer.unwrap_or(progress)
    } else {
        progress.clamp(0.0, 1.0)
    };
    let wave = waveform.filter(|wave| !wave.is_empty());
    let grow = ui
        .ctx()
        .animate_bool_with_time(response.id.with("wave"), wave.is_some(), 0.35);

    // Pairs of cells: a lit one and the gap beside it.
    let mut canvas = pixel::Canvas::new(ui, rect, 1.0);
    let unit = if rect.height() > 34.0 { 5 } else { 4 };
    let columns = (canvas.columns / unit).max(1);
    // An odd number of rows keeps one on the middle line.
    let reach = ((canvas.rows / unit).max(1) - 1) / 2;
    let middle = canvas.rows / 2;
    for column in 0..columns {
        let at = (column as f32 + 0.5) / columns as f32;
        let level = wave.map_or(0.0, |wave| {
            let from = column as usize * wave.len() / columns as usize;
            let to = ((column as usize + 1) * wave.len() / columns as usize).clamp(from + 1, wave.len().max(from + 1));
            wave.get(from..to.min(wave.len()))
                .and_then(|part| part.iter().max())
                .map_or(0.0, |level| f32::from(*level) / 255.0)
        });
        let height = (level * grow * reach as f32).round() as i32;
        let played = enabled && at <= shown;
        let ahead = hovered && pointer.is_some_and(|p| at <= p);
        for row in -height..=height {
            let step = row.unsigned_abs() as usize * palette.ramp.len() / (reach as usize + 1);
            let color = if played {
                palette.ramp[step.min(palette.ramp.len() - 1)]
            } else if ahead {
                mix(palette.track_fill, palette.text, 0.5)
            } else {
                palette.track_fill
            };
            canvas.block(column * unit, middle + row * unit - unit / 2, unit - 1, unit - 1, color);
        }
    }
    canvas.paint(ui);

    let painter = ui.painter();
    if enabled {
        let x = rect.left() + rect.width() * shown;
        let head = Rect::from_center_size(pos2(x, rect.center().y), vec2(2.0, rect.height()));
        painter.rect_filled(head, 0.0, palette.text);
        for y in [rect.top(), rect.bottom()] {
            painter.rect_filled(Rect::from_center_size(pos2(x, y), Vec2::splat(6.0)), 0.0, palette.text);
        }
    }
    if let Some(fraction) = pointer.filter(|_| hovered) {
        let time = format_time((fraction * duration) as u64);
        let galley = galley(ui, &time, theme::label(), palette.background, 80.0);
        let center = pos2(rect.left() + rect.width() * fraction, rect.top() - 16.0);
        let tag = Rect::from_center_size(center, galley.size() + vec2(12.0, 8.0));
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            response.id.with("time"),
        ));
        painter.rect_filled(tag, 0.0, palette.text);
        painter.galley(tag.min + vec2(6.0, 4.0), galley, palette.background);
    }
    if response.clicked() || response.drag_stopped() {
        return pointer;
    }
    None
}

/// Three stacks of blocks that mark the playing row.
pub fn playing_bars(ui: &Ui, center: Pos2, playing: bool, color: Color32) {
    let time = ui.input(|input| input.time) as f32;
    for bar in 0..3 {
        let phase = bar as f32 * 1.7;
        let blocks = if playing {
            1 + (((time * 5.5 + phase).sin() * 0.5 + 0.5) * 3.99) as i32
        } else {
            1 + bar % 2
        };
        for block in 0..blocks {
            let min = center + vec2(bar as f32 * 5.0 - 7.0, 4.0 - block as f32 * 4.0);
            ui.painter()
                .rect_filled(Rect::from_min_size(min, vec2(4.0, 3.0)), 0.0, color);
        }
    }
    if playing {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
}

pub fn format_time(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// "43 hr 53 min", for totals.
pub fn format_total(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} hr {minutes} min"),
    }
}

pub fn count(n: usize, noun: &str) -> String {
    format!("{} {noun}{}", number(n), if n == 1 { "" } else { "s" })
}

/// `1349` as `1,349`.
pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    #[test]
    fn times_and_counts_read_naturally() {
        assert_eq!(format_time(183), "3:03");
        assert_eq!(format_time(3661), "1:01:01");
        assert_eq!(format_total(157_980), "43 hr 53 min");
        assert_eq!(count(1, "song"), "1 song");
        assert_eq!(count(1349, "song"), "1,349 songs");
        assert_eq!(count(1_234_567, "play"), "1,234,567 plays");
    }

    #[test]
    fn scrubbing_seeks_once_on_release() {
        let ctx = egui::Context::default();
        let palette = Palette::new(true, Color32::RED);
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(200.0, 24.0));
        let frame = |events: Vec<Event>| {
            let mut result = None;
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    theme::install_fonts(ui.ctx(), Default::default());
                    if ui.ctx().cumulative_pass_nr() > 0 {
                        result = seek_bar(ui, rect, "seek", None, 0.0, 100.0, &palette);
                    }
                },
            )
            .drop_without_applying_deltas();
            result
        };
        let button = |x: f32, pressed| Event::PointerButton {
            pos: pos2(x, 62.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![]);
        frame(vec![]);
        frame(vec![Event::PointerMoved(pos2(120.0, 62.0))]);
        assert_eq!(frame(vec![button(120.0, true)]), None);
        assert_eq!(frame(vec![Event::PointerMoved(pos2(250.0, 62.0))]), None);
        let chosen = frame(vec![button(250.0, false)]).unwrap();
        assert!((chosen - 0.75).abs() < 0.01);
    }
}
