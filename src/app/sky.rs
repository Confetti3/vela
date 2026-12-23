//! The Sky: every artist is a star, placed near the artists that share its
//! playlists. A playlist can be traced as a constellation.

use super::*;
use crate::icons::Icon;
use crate::pixel::{self, Canvas};
use crate::starmap::{self, Edge};
use crate::widgets::Cell;
use egui::{Align2, Pos2, Sense, Stroke, Vec2};
use std::sync::mpsc::{Receiver, channel};

const BAR: f32 = 56.0;

pub struct Sky {
    chart: Option<Chart>,
    receiver: Receiver<Chart>,
    /// Centre of the view in chart units, and the zoom.
    center: Vec2,
    zoom: f32,
    selected: Option<usize>,
    pub(super) playlist: Option<String>,
    lines: Vec<(usize, usize)>,
    members: HashSet<usize>,
}

struct Chart {
    points: Vec<[f32; 2]>,
    near: Vec<Vec<(usize, f32)>>,
}

impl Sky {
    pub fn new(shelf: &Shelf, playlists: &[Playlist]) -> Self {
        let count = shelf.artists.len();
        let members: Vec<Vec<usize>> = playlists
            .iter()
            .map(|playlist| {
                playlist
                    .tracks
                    .iter()
                    .flat_map(|track| shelf.artists_of[*track].iter().copied())
                    .collect()
            })
            // Artists on one song belong together even outside playlists.
            .chain(shelf.artists_of.iter().cloned())
            .collect();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let edges: Vec<Edge> = starmap::edges(count, &members, 5);
            let mut points = starmap::layout(count, &edges, 260);
            starmap::spread(&mut points, 0.6);
            let mut near = vec![Vec::new(); count];
            for edge in &edges {
                near[edge.a].push((edge.b, edge.weight));
                near[edge.b].push((edge.a, edge.weight));
            }
            for list in &mut near {
                list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            }
            let _ = sender.send(Chart { points, near });
        });
        Self {
            chart: None,
            receiver,
            center: Vec2::ZERO,
            zoom: 1.0,
            selected: None,
            playlist: None,
            lines: Vec::new(),
            members: HashSet::new(),
        }
    }

    pub(super) fn points(&self) -> &[[f32; 2]] {
        self.chart.as_ref().map_or(&[], |chart| &chart.points)
    }

    pub fn ready(&mut self) -> bool {
        if self.chart.is_none() {
            self.chart = self.receiver.try_recv().ok();
        }
        self.chart.is_some()
    }
}

/// A steady pseudo-random value in 0..1 for star number `n`.
fn twinkle(n: usize) -> f32 {
    let mixed = (n as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
    (mixed.wrapping_mul(0x9E37_79B1) >> 8) as f32 / 16_777_216.0
}

pub(super) fn star_color(n: usize, dark: bool) -> Color32 {
    // Real stars run from blue-white to orange.
    let colors = if dark {
        [
            Color32::from_rgb(190, 212, 255),
            Color32::from_rgb(255, 250, 240),
            Color32::from_rgb(255, 222, 170),
            Color32::from_rgb(255, 184, 130),
        ]
    } else {
        [
            Color32::from_rgb(52, 74, 122),
            Color32::from_rgb(70, 58, 50),
            Color32::from_rgb(140, 88, 36),
            Color32::from_rgb(168, 66, 40),
        ]
    };
    colors[(twinkle(n) * 3.99) as usize]
}

/// A square for a small star, a plus with a dim body for a big one.
fn paint_star(painter: &egui::Painter, at: Pos2, radius: f32, bright: Color32, dim: Color32) {
    let block = |w: f32, h: f32, color| {
        let size = vec2(w.round().max(1.0), h.round().max(1.0));
        let min = at - size / 2.0;
        let min = pos2(min.x.round(), min.y.round());
        painter.rect_filled(Rect::from_min_size(min, size), 0.0, color);
    };
    if radius < 2.6 {
        block(radius * 1.7, radius * 1.7, bright);
        return;
    }
    let arm = (radius / 2.4).round().max(1.0) * 2.0;
    block(radius * 1.8, radius * 1.8, dim);
    block(radius * 3.0, arm / 2.0, bright);
    block(arm / 2.0, radius * 3.0, bright);
    block(arm, arm, bright);
}

/// A dotted line of squares.
fn dots(painter: &egui::Painter, from: Pos2, to: Pos2, step: f32, size: f32, color: Color32) {
    let length = from.distance(to);
    let count = (length / step) as usize;
    // Lines that leave the window by miles would cost thousands of dots.
    for index in 1..count.min(600) {
        let at = from.lerp(to, index as f32 * step / length);
        let min = pos2((at.x - size / 2.0).round(), (at.y - size / 2.0).round());
        painter.rect_filled(Rect::from_min_size(min, Vec2::splat(size)), 0.0, color);
    }
}

impl VelaApp {
    /// Trace a playlist between its most frequent artists.
    fn trace_playlist(&mut self, key: Option<String>) {
        self.sky.lines.clear();
        self.sky.members.clear();
        self.sky.playlist = key.clone();
        let tracks = match key.as_deref() {
            Some("liked") => self.liked_rows.clone(),
            Some(key) => self.playlist(key).map(|p| p.tracks.clone()).unwrap_or_default(),
            None => return,
        };
        let Some(chart) = &self.sky.chart else {
            return;
        };
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for track in tracks {
            for artist in &self.shelf.artists_of[track] {
                *counts.entry(*artist).or_default() += 1;
            }
        }
        self.sky.members = counts.keys().copied().collect();
        let mut stars: Vec<(usize, usize)> = counts.into_iter().collect();
        stars.sort_by_key(|(artist, count)| (std::cmp::Reverse(*count), *artist));
        let stars: Vec<usize> = stars.into_iter().take(48).map(|(artist, _)| artist).collect();
        self.sky.lines = starmap::constellation(&chart.points, &stars);
    }

    pub(super) fn draw_sky(&mut self, ui: &mut Ui, palette: &Palette) {
        let whole = ui.max_rect();
        self.draw_sky_bar(ui, whole.with_max_y(whole.top() + BAR), palette);
        let area = whole.with_min_y(whole.top() + BAR);
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let night = if palette.dark { Color32::from_rgb(12, 14, 24) } else { palette.background };
        ui.painter().rect_filled(area, 0.0, night);
        self.draw_backdrop(ui, area, palette);
        if !self.sky.ready() {
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                "Charting the sky...",
                theme::display(22.0),
                palette.muted,
            );
            ui.ctx().request_repaint_after(Duration::from_millis(120));
            return;
        }
        if self.sky.playlist.is_some() && self.sky.members.is_empty() {
            // Chosen before the chart was ready.
            self.trace_playlist(self.sky.playlist.clone());
        }
        let response = ui.interact(area, ui.scope_id().with("sky"), Sense::click_and_drag());
        let scale = area.width().min(area.height()) * 0.49 * self.sky.zoom;
        // The chart is round but windows are wide, so it is stretched a little.
        let aspect = (area.width() / area.height()).clamp(1.0, 1.9);
        let origin = area.center();
        if response.dragged() {
            let delta = response.drag_delta();
            self.sky.center -= vec2(delta.x / (scale * aspect), delta.y / scale);
        }
        if ui.rect_contains_pointer(area) {
            let (wheel, pinch, pointer) = ui.input(|i| {
                (i.smooth_scroll_delta().y, i.zoom_delta(), i.pointer.hover_pos())
            });
            let factor = (wheel * 0.0028).exp() * pinch;
            let zoom = (self.sky.zoom * factor).clamp(0.7, 14.0);
            if zoom != self.sky.zoom
                && let Some(pointer) = pointer
            {
                // Keep the point under the pointer where it is.
                let from = (pointer - origin) / vec2(scale * aspect, scale);
                self.sky.center += from * (1.0 - self.sky.zoom / zoom);
                self.sky.zoom = zoom;
            }
        }
        self.sky.center = self.sky.center.clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
        let scale = area.width().min(area.height()) * 0.49 * self.sky.zoom;
        let center = self.sky.center;
        let Some(chart) = self.sky.chart.take() else {
            return;
        };
        let place = |star: usize| -> Pos2 {
            let [x, y] = chart.points[star];
            origin + vec2((x - center.x) * scale * aspect, (y - center.y) * scale)
        };
        let growth = self.sky.zoom.sqrt().min(2.4);
        let radius =
            |songs: usize| (0.8 + (songs as f32).sqrt() * 0.8).min(6.0) * (0.75 + 0.35 * growth);

        // Nearest star within reach of the pointer.
        let hovered = response
            .hover_pos()
            .filter(|_| response.hovered())
            .and_then(|pointer| {
                (0..chart.points.len())
                    .map(|star| {
                        let distance = place(star).distance(pointer);
                        (star, distance - radius(self.shelf.artists[star].tracks.len()))
                    })
                    .filter(|(_, distance)| *distance < 9.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(star, _)| star)
            });
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            self.sky.selected = hovered;
        }

        let painter = ui.painter_at(area);
        for (a, b) in &self.sky.lines {
            dots(&painter, place(*a), place(*b), 7.0, 3.0, palette.accent);
        }
        let focus = hovered.or(self.sky.selected);
        if let Some(star) = focus {
            for (other, _) in &chart.near[star] {
                dots(&painter, place(star), place(*other), 6.0, 2.0, palette.secondary);
            }
        }
        let playing: Vec<usize> = self
            .current()
            .map(|track| self.shelf.artists_of[track].clone())
            .unwrap_or_default();
        let traced = self.sky.playlist.is_some();
        let mut labels: Vec<(f32, usize, Pos2, f32, bool)> = Vec::new();
        for star in 0..chart.points.len() {
            let at = place(star);
            if !area.expand(20.0).contains(at) {
                continue;
            }
            let songs = self.shelf.artists[star].tracks.len();
            let r = radius(songs);
            let linked =
                focus.is_some_and(|f| f == star || chart.near[f].iter().any(|(o, _)| *o == star));
            let dim = traced && !self.sky.members.contains(&star) && !linked;
            let strength = if dim { 0.22 } else { 1.0 };
            let color = star_color(star, palette.dark);
            let bright = theme::alpha(color, (0.62 + 0.38 * twinkle(star + 7)) * strength);
            paint_star(&painter, at, r, bright, theme::alpha(color, 0.30 * strength));
            let now = playing.contains(&star);
            if now {
                let pulse = if self.player.is_playing() {
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                    ((ui.input(|i| i.time) * 3.0) as i64 % 3) as f32 * 3.0
                } else {
                    0.0
                };
                let frame = Rect::from_center_size(at, Vec2::splat((r + 7.0 + pulse) * 2.0));
                painter.rect_stroke(frame, 0.0, Stroke::new(2.0, palette.accent), egui::StrokeKind::Inside);
            }
            if self.sky.selected == Some(star) || hovered == Some(star) {
                pixel::handles(ui, Rect::from_center_size(at, Vec2::splat((r + 9.0) * 2.0)), palette.text);
            }
            let forced = now || linked;
            let importance = songs as f32 * if traced && !dim { 3.0 } else { 1.0 };
            if forced || (!dim && importance * self.sky.zoom * self.sky.zoom > 7.0) {
                let weight = if forced { 1.0e6 } else { importance };
                labels.push((weight, star, at, r, focus == Some(star) || now));
            }
        }
        // Bigger names first; one that would overlap another is left out.
        labels.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut taken: Vec<Rect> = Vec::new();
        for (weight, star, at, r, strong) in labels.into_iter().take(260) {
            let _ = weight;
            let color = if strong { palette.accent_text } else { palette.secondary };
            let name = self.shelf.artists[star].name.to_uppercase();
            let galley = painter.layout_no_wrap(name, theme::label(), color);
            let offset = vec2(r + if strong { 21.0 } else { 7.0 }, 0.0);
            let rect = Align2::LEFT_CENTER.anchor_size(at + offset, galley.size());
            let rect = Rect::from_min_size(pos2(rect.left().round(), rect.top().round()), rect.size());
            if !strong && taken.iter().any(|other| other.intersects(rect)) {
                continue;
            }
            taken.push(rect.expand2(vec2(4.0, 1.0)));
            let (margin, fill) = if strong {
                (vec2(6.0, 4.0), palette.accent)
            } else {
                (vec2(3.0, 0.0), theme::alpha(night, 0.7))
            };
            painter.rect_filled(rect.expand2(margin), 0.0, fill);
            painter.galley(rect.min, galley, color);
        }
        let near: Vec<usize> = self
            .sky
            .selected
            .map(|star| chart.near[star].iter().take(3).map(|(other, _)| *other).collect())
            .unwrap_or_default();
        self.sky.chart = Some(chart);
        if let Some(star) = self.sky.selected {
            self.draw_star_card(ui, area, star, &near, palette);
        }
    }

    /// A chart's grid, faint stars that drift slower than the chart, and a
    /// horizon of pixels along the bottom.
    fn draw_backdrop(&self, ui: &Ui, area: Rect, palette: &Palette) {
        let line = theme::alpha(palette.outline, if palette.dark { 0.42 } else { 0.7 });
        let step = 96.0;
        let shift = self.sky.center * -40.0;
        let mut x = area.left() + shift.x.rem_euclid(step);
        while x < area.right() {
            ui.painter().rect_filled(Rect::from_min_size(pos2(x.round(), area.top()), vec2(1.0, area.height())), 0.0, line);
            x += step;
        }
        let mut y = area.top() + shift.y.rem_euclid(step);
        while y < area.bottom() {
            ui.painter().rect_filled(Rect::from_min_size(pos2(area.left(), y.round()), vec2(area.width(), 1.0)), 0.0, line);
            y += step;
        }
        if !palette.dark {
            return;
        }
        for n in 0..220 {
            let x = (twinkle(n) * area.width() + shift.x).rem_euclid(area.width());
            let y = (twinkle(n + 1000) * area.height() + shift.y).rem_euclid(area.height());
            let at = area.min + vec2(x.round(), y.round());
            let color = Color32::from_white_alpha(18 + (twinkle(n + 3000) * 46.0) as u8);
            ui.painter().rect_filled(Rect::from_min_size(at, Vec2::splat(2.0)), 0.0, color);
        }
        let glow = area.with_min_y(area.bottom() - 90.0);
        let mut canvas = Canvas::new(ui, glow, 6.0);
        let deep = theme::mix(Color32::from_rgb(12, 14, 24), palette.ramp[4], 0.55);
        for row in 0..canvas.rows {
            let level = (row as f32 / canvas.rows as f32).powi(2) * 0.8;
            for column in 0..canvas.columns {
                if level > pixel::threshold(column, row) {
                    canvas.put(column, row, deep);
                }
            }
        }
        canvas.paint(ui);
    }

    fn draw_sky_bar(&mut self, ui: &mut Ui, bar: Rect, palette: &Palette) {
        let y = bar.center().y;
        let left = content_rect(ui).left();
        let title = widgets::text(ui, pos2(left, y), "Sky", theme::display(33.0), palette.text, 100.0);
        let traced = self.sky.playlist.is_some();
        let label = match self.sky.playlist.as_deref() {
            Some("liked") => "Liked Songs".to_owned(),
            Some(key) => self.playlist(key).map_or_else(String::new, |p| p.name.clone()),
            None => "Trace a playlist".to_owned(),
        };
        let mut right = bar.right();
        let moved = (self.sky.zoom - 1.0).abs() > 0.05 || self.sky.center.length() > 0.05;
        for (index, icon, name, shown) in [
            (0, Icon::X, "Stop tracing", traced),
            (1, Icon::Minimize2, "Show the whole sky", moved),
        ] {
            if !shown {
                continue;
            }
            let rect = Rect::from_min_max(pos2(right - BAR, bar.top()), pos2(right, bar.bottom() - 1.0));
            if Cell::new(name).icon(icon).show(ui, rect, ("sky-tool", index), palette).clicked() {
                if index == 0 {
                    self.trace_playlist(None);
                } else {
                    self.sky.zoom = 1.0;
                    self.sky.center = Vec2::ZERO;
                }
            }
            right = rect.left();
            widgets::vline(ui, bar, right, palette);
        }
        let trace = Cell::new(&label).icon(Icon::Telescope).text(&label).filled(traced).active(traced);
        let width = (trace.width(ui) + 24.0).min(300.0).ceil();
        let rect = Rect::from_min_max(pos2(right - width, bar.top()), pos2(right, bar.bottom() - 1.0));
        let button = trace.show(ui, rect, "trace", palette);
        widgets::vline(ui, bar, rect.left(), palette);
        widgets::hline(ui, bar, bar.bottom() - 1.0, palette);
        let space = rect.left() - title.right() - 50.0;
        if space > 200.0 {
            let detail = "Artists close together share your playlists";
            widgets::caption(ui, pos2(title.right() + 26.0, y + 2.0), detail, palette.muted, space);
        }
        egui::Popup::menu(&button).width(240.0).show(|ui| {
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if menus::item(ui, Icon::Heart, "Liked Songs", palette) {
                    self.trace_playlist(Some("liked".into()));
                }
                let playlists: Vec<(String, String)> = self
                    .playlists
                    .iter()
                    .map(|playlist| (playlist.key.clone(), playlist.name.clone()))
                    .collect();
                for (key, name) in playlists {
                    if menus::item(ui, Icon::Sparkles, &name, palette) {
                        self.trace_playlist(Some(key));
                    }
                }
            });
        });
    }

    fn draw_star_card(&mut self, ui: &mut Ui, area: Rect, star: usize, near: &[usize], palette: &Palette) {
        let rect = Rect::from_min_size(
            pos2(area.left() + 24.0, area.bottom() - 156.0),
            vec2((area.width() - 48.0).min(460.0), 132.0),
        );
        // Catches clicks so they do not fall through to the stars.
        ui.interact(rect, ui.scope_id().with("star-card"), Sense::click_and_drag());
        ui.painter().rect_filled(rect, 0.0, palette.background);
        ui.painter()
            .rect_stroke(rect, 0.0, Stroke::new(1.0, palette.track_fill), egui::StrokeKind::Inside);
        let artist = self.shelf.artists[star].clone();
        let art = Rect::from_min_size(rect.min + vec2(1.0, 1.0), Vec2::splat(rect.height() - 2.0));
        self.paint_cover(ui, art, &artist.cover);
        pixel::notch(ui, art, palette.background);
        let x = art.right() + 18.0;
        let width = rect.right() - x - 16.0;
        let name = widgets::link(
            ui,
            ui.scope_id().with("star-name"),
            pos2(x, rect.top() + 30.0),
            &artist.name,
            theme::display(22.0),
            palette.text,
            width,
        );
        if name.clicked() {
            self.act(Action::Open(Page::Artist(artist.name.clone())));
        }
        let neighbours: Vec<&str> = near.iter().map(|n| self.shelf.artists[*n].name.as_str()).collect();
        let detail = if neighbours.is_empty() {
            widgets::count(artist.tracks.len(), "song")
        } else {
            format!("{}, near {}", widgets::count(artist.tracks.len(), "song"), neighbours.join(", "))
        };
        widgets::text(ui, pos2(x, rect.top() + 55.0), &detail, theme::regular(13.5), palette.secondary, width);
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(pos2(x, rect.bottom() - 54.0), vec2(width, 38.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if widgets::button(&mut row, Some(Icon::PlayFilled), "Play", true, palette).clicked() {
            self.act(Action::Play {
                tracks: artist.tracks.clone(),
                at: 0,
                origin: Origin {
                    key: Page::Artist(artist.name.clone()).key(),
                    name: artist.name.clone(),
                },
                shuffle: false,
            });
        }
        if widgets::button(&mut row, Some(Icon::Sailboat), "Drift", false, palette).clicked() {
            self.act(Action::DriftFrom(artist.tracks));
        }
    }
}
