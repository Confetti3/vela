//! Pixel drawing: sprites, dithered scenes and the grid they sit on.
//!
//! Every cell is a whole number of screen pixels, so edges stay hard at any
//! display scale.

use crate::theme::{Ramp, mix};
use egui::{Color32, Mesh, Pos2, Rect, Ui, Vec2, pos2, vec2};

/// Coloured cells gathered into one mesh.
pub struct Canvas {
    mesh: Mesh,
    clip: Rect,
    origin: Pos2,
    /// Side of a cell in points.
    pub cell: f32,
    pub columns: i32,
    pub rows: i32,
}

impl Canvas {
    pub fn new(ui: &Ui, rect: Rect, cell: f32) -> Self {
        let scale = ui.ctx().pixels_per_point();
        let snap = |value: f32| (value * scale).round() / scale;
        let cell = (cell * scale).round().max(1.0) / scale;
        Self {
            mesh: Mesh::default(),
            clip: rect,
            origin: pos2(snap(rect.left()), snap(rect.top())),
            cell,
            columns: (rect.width() / cell).ceil() as i32,
            rows: (rect.height() / cell).ceil() as i32,
        }
    }

    pub fn block(&mut self, column: i32, row: i32, width: i32, height: i32, color: Color32) {
        let min = self.origin + vec2(column as f32, row as f32) * self.cell;
        let size = vec2(width as f32, height as f32) * self.cell;
        let rect = Rect::from_min_size(min, size).intersect(self.clip);
        if rect.is_positive() {
            self.mesh.add_colored_rect(rect, color);
        }
    }

    pub fn put(&mut self, column: i32, row: i32, color: Color32) {
        self.block(column, row, 1, 1, color);
    }

    /// Draw rows of characters, each looked up in `colors`.
    pub fn sprite(&mut self, column: i32, row: i32, art: &[&str], colors: impl Fn(u8) -> Option<Color32>) {
        for (y, line) in art.iter().enumerate() {
            for (x, code) in line.bytes().enumerate() {
                if let Some(color) = colors(code) {
                    self.put(column + x as i32, row + y as i32, color);
                }
            }
        }
    }

    pub fn paint(self, ui: &Ui) {
        ui.painter().add(self.mesh);
    }
}

/// A picture of cells that is worked out anew only when its frame changes.
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
    cells: Vec<Color32>,
}

#[derive(Clone)]
struct Shown {
    texture: egui::TextureHandle,
    key: (i32, i32, i64),
}

impl Grid {
    pub fn filled(columns: i32, rows: i32, color: Color32) -> Self {
        let (columns, rows) = (columns.max(1), rows.max(1));
        Self { columns, rows, cells: vec![color; (columns * rows) as usize] }
    }

    fn at(&self, column: i32, row: i32) -> Option<usize> {
        let inside = (0..self.columns).contains(&column) && (0..self.rows).contains(&row);
        inside.then_some((row * self.columns + column) as usize)
    }

    pub fn get(&self, column: i32, row: i32) -> Option<Color32> {
        self.at(column, row).map(|at| self.cells[at])
    }

    pub fn put(&mut self, column: i32, row: i32, color: Color32) {
        if let Some(at) = self.at(column, row) {
            self.cells[at] = color;
        }
    }

    pub fn block(&mut self, column: i32, row: i32, width: i32, height: i32, color: Color32) {
        for y in row..row + height {
            for x in column..column + width {
                self.put(x, y, color);
            }
        }
    }

    pub fn cells(&self) -> &[Color32] {
        &self.cells
    }

    /// Fill `rect` with cells of about `cell` points, each a whole number of
    /// screen pixels. `draw` runs when `frame` or the size is a new one.
    pub fn show(ui: &Ui, rect: Rect, cell: f32, name: &str, frame: i64, draw: impl FnOnce(&mut Self)) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let scale = ui.ctx().pixels_per_point();
        let snap = |value: f32| (value * scale).round() / scale;
        let cell = (cell * scale).round().max(1.0) / scale;
        let columns = ((rect.width() / cell).ceil() as i32).clamp(1, 2048);
        let rows = ((rect.height() / cell).ceil() as i32).clamp(1, 2048);
        let id = ui.scope_id().with(("grid", name));
        let key = (columns, rows, frame);
        let shown: Option<Shown> = ui.data(|data| data.get_temp(id));
        let texture = match shown {
            Some(shown) if shown.key == key => shown.texture,
            old => {
                let mut grid = Self::filled(columns, rows, Color32::BLACK);
                draw(&mut grid);
                let image = egui::ColorImage::new([columns as usize, rows as usize], grid.cells);
                let texture = match old {
                    Some(mut old) => {
                        old.texture.set(image, egui::TextureOptions::NEAREST);
                        old.texture
                    }
                    None => ui.ctx().load_texture(name, image, egui::TextureOptions::NEAREST),
                };
                ui.data_mut(|data| data.insert_temp(id, Shown { texture: texture.clone(), key }));
                texture
            }
        };
        let place = Rect::from_min_size(
            pos2(snap(rect.left()), snap(rect.top())),
            vec2(columns as f32, rows as f32) * cell,
        );
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).image(texture.id(), place, whole, Color32::WHITE);
    }
}

/// A steady pseudo-random value in 0..1.
pub fn noise(a: i32, b: i32, seed: u32) -> f32 {
    let mut v = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ seed;
    v = (v ^ (v >> 15)).wrapping_mul(0x2C1B_3C6D);
    v = (v ^ (v >> 12)).wrapping_mul(0x297A_2D39);
    ((v ^ (v >> 15)) >> 8) as f32 / 16_777_216.0
}

pub fn hash(text: &str) -> u32 {
    text.bytes()
        .fold(0x811C_9DC5, |sum, byte| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// Ordered dithering threshold in 0..1 for a cell.
pub fn threshold(column: i32, row: i32) -> f32 {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (f32::from(BAYER[(row & 3) as usize][(column & 3) as usize]) + 0.5) / 16.0
}

/// The colour `level` (0..1) falls on in `colors`, dithered between steps.
pub fn dither(colors: &[Color32], level: f32, column: i32, row: i32) -> Color32 {
    let place = level.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let step = place.floor();
    let up = place - step > threshold(column, row);
    colors[(step as usize + usize::from(up)).min(colors.len() - 1)]
}

/// Smooth noise along one axis.
fn ridge(x: f32, seed: u32) -> f32 {
    let at = x.floor();
    let t = x - at;
    let t = t * t * (3.0 - 2.0 * t);
    egui::lerp(noise(at as i32, 0, seed)..=noise(at as i32 + 1, 0, seed), t)
}

fn terrain(x: f32, y: f32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - fx), ease(y - fy));
    let at = |dx: i32, dy: i32| noise(fx as i32 + dx, fy as i32 + dy, seed);
    let top = egui::lerp(at(0, 0)..=at(1, 0), tx);
    let bottom = egui::lerp(at(0, 1)..=at(1, 1), tx);
    egui::lerp(top..=bottom, ty)
}

/// How bright a poster is at `x`, `y`, both in 0..1 with `wide` = width over
/// height. Five subjects, picked by the seed.
fn poster_level(seed: u32, x: f32, y: f32, wide: f32) -> f32 {
    let across = x * wide;
    let place = 0.35 + 0.4 * noise(7, 7, seed);
    match seed % 5 {
        // Sun over water.
        0 => {
            let horizon = 0.64;
            let from = vec2(across - place * wide, y - horizon + 0.12).length();
            if y < horizon {
                if from < 0.27 { 1.0 } else { (0.12 + y * 0.75 - from * 0.12).max(0.05) }
            } else {
                let row = (y * 22.0) as i32;
                let glint = 0.10 + 0.24 * noise(row, 1, seed);
                if (across - place * wide).abs() < glint { 0.92 } else { 0.30 - (y - horizon) * 0.5 }
            }
        }
        // Waves, the nearest one brightest.
        1 => {
            let mut level = 0.06 + y * 0.12;
            for layer in 0..5 {
                let n = layer as f32;
                let phase = noise(layer, 3, seed) * 6.3;
                let crest = 0.24 + n * 0.16 + (across * (3.4 + n * 0.5) + phase).sin() * 0.055;
                if y > crest {
                    level = 0.26 + n * 0.17 - (y - crest) * 0.9;
                }
            }
            level.max(0.04)
        }
        // Three ranges of hills under a moon.
        2 => {
            if vec2(across - place * wide, y - 0.27).length() < 0.15 {
                return 1.0;
            }
            let mut level = 0.10 + y * 0.45;
            for layer in 0..3 {
                let n = layer as f32;
                let top = 0.44 + n * 0.17 - ridge(across * (4.0 - n * 0.6), seed ^ layer) * 0.24;
                if y > top {
                    level = 0.72 - n * 0.26 - (y - top) * 0.35;
                }
            }
            level
        }
        // Rays from below the edge.
        3 => {
            let from = vec2(across - place * wide, y - 1.12);
            let beam = ((from.x.atan2(-from.y) * 11.0 + noise(1, 1, seed) * 6.0).sin() + 1.0) / 2.0;
            let far = (from.length() / 1.3).min(1.0);
            if beam > 0.5 { 1.0 - far * 0.55 } else { 0.38 - far * 0.32 }
        }
        // Depth contours from a sea chart.
        _ => {
            let height = terrain(across * 2.6, y * 2.6, seed) * 0.7
                + terrain(across * 5.2, y * 5.2, seed ^ 9) * 0.3;
            let bands = (height * 9.0).floor() / 9.0;
            if (height * 9.0).fract() < 0.16 { 0.08 } else { (bands * 1.25 - 0.08).clamp(0.05, 1.0) }
        }
    }
}

/// A dithered scene in the ramp's colours. With `dissolve` it breaks up into
/// the background toward its left edge.
pub fn poster(ui: &Ui, rect: Rect, cell: f32, seed: u32, ramp: &Ramp, background: Color32, dissolve: bool) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut canvas = Canvas::new(ui, rect, cell);
    let deep = mix(background, ramp[4], 0.35);
    let colors = [deep, ramp[4], ramp[3], ramp[2], ramp[1], ramp[0]];
    let (columns, rows) = (canvas.columns, canvas.rows);
    let wide = columns as f32 / rows.max(1) as f32;
    for row in 0..rows {
        // Runs of one colour become one block.
        let mut run: Option<(i32, Color32)> = None;
        for column in 0..=columns {
            let color = (column < columns)
                .then(|| {
                    let x = (column as f32 + 0.5) / columns as f32;
                    let y = (row as f32 + 0.5) / rows as f32;
                    if dissolve && x * 2.1 - 0.12 < threshold(column, row) {
                        return None;
                    }
                    Some(dither(&colors, poster_level(seed, x, y, wide), column, row))
                })
                .flatten();
            if run.map(|(_, c)| c) != color {
                if let Some((from, color)) = run {
                    canvas.block(from, row, column - from, 1, color);
                }
                run = color.map(|color| (column, color));
            }
        }
    }
    canvas.paint(ui);
}

/// Draw a sprite as large as fits in `rect`, centred, in whole-pixel cells.
pub fn sprite(ui: &Ui, rect: Rect, art: &[&str], colors: impl Fn(u8) -> Option<Color32>) {
    let size = vec2(art[0].len() as f32, art.len() as f32);
    let scale = ui.ctx().pixels_per_point();
    let cell = ((rect.width() / size.x).min(rect.height() / size.y) * scale).floor().max(1.0) / scale;
    let area = Rect::from_center_size(rect.center(), size * cell);
    let mut canvas = Canvas::new(ui, area.expand(cell), cell);
    canvas.sprite(1, 1, art, colors);
    canvas.paint(ui);
}

/// Four corner handles and a thin frame, the mark of whatever is selected.
pub fn handles(ui: &Ui, rect: Rect, color: Color32) {
    let painter = ui.painter();
    painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, color), egui::StrokeKind::Inside);
    for corner in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()] {
        painter.rect_filled(Rect::from_center_size(corner, Vec2::splat(6.0)), 0.0, color);
    }
}

/// Step the corners off a square with the colour around it. Marks a person,
/// where a square is a record.
pub fn notch(ui: &Ui, rect: Rect, around: Color32) {
    const CUTS: [f32; 5] = [5.0, 3.0, 2.0, 1.0, 1.0];
    let scale = ui.ctx().pixels_per_point();
    let snap = |value: f32| (value * scale).round() / scale;
    let cell = (rect.width() / 16.0 * scale).round().max(1.0) / scale;
    // Reach a little past the edge, where the picture's own edge is blended.
    let past = 1.0 / scale;
    let (left, right) = (snap(rect.left()), snap(rect.right()));
    let (top, bottom) = (snap(rect.top()), snap(rect.bottom()));
    for (row, cut) in CUTS.into_iter().enumerate() {
        let (near, far) = (row as f32 * cell, (row + 1) as f32 * cell);
        for (from, to) in [(top + near, top + far), (bottom - far, bottom - near)] {
            for (start, end) in [(left - past, left + cut * cell), (right - cut * cell, right + past)] {
                let block = Rect::from_min_max(pos2(start, from), pos2(end, to));
                ui.painter().rect_filled(block, 0.0, around);
            }
        }
    }
}

pub const HEART: [&str; 11] = [
    "..ww...ww..",
    ".wwww.wwww.",
    "wwwwwwwwwww",
    "wwwwwwwwwww",
    "wwwwwwwwwww",
    "wwwwwwwwwww",
    ".wwwwwwwww.",
    "..wwwwwww..",
    "...wwwww...",
    "....www....",
    ".....w.....",
];

/// `w` jib, `m` mainsail, `k` mast, `h` hull, `f` pennant.
pub const BOAT: [&str; 14] = [
    "......kff......",
    "......k........",
    ".....wk........",
    ".....wkm.......",
    "....wwkmm......",
    "....wwkmmm.....",
    "...wwwkmmmm....",
    "...wwwkmmmmm...",
    "..wwwwkmmmmmm..",
    ".wwwwwkmmmmmmm.",
    "......k........",
    "hhhhhhhhhhhhhhh",
    ".hhhhhhhhhhhhh.",
    "..hhhhhhhhhhh..",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dithering_reaches_both_ends_and_mixes_neighbours_only() {
        let colors = [Color32::BLACK, Color32::GRAY, Color32::WHITE];
        for cell in 0..16 {
            let (x, y) = (cell % 4, cell / 4);
            assert_eq!(dither(&colors, 0.0, x, y), Color32::BLACK);
            assert_eq!(dither(&colors, 1.0, x, y), Color32::WHITE);
            assert_ne!(dither(&colors, 0.25, x, y), Color32::WHITE);
        }
        let grey = (0..16).filter(|c| dither(&colors, 0.25, c % 4, c / 4) == Color32::GRAY).count();
        assert_eq!(grey, 8);
    }

    #[test]
    fn posters_stay_in_range_and_sprites_are_even() {
        for seed in 0..40 {
            for step in 0..200 {
                let (x, y) = (noise(step, 0, 1), noise(step, 1, 1));
                assert!((-0.5..=1.5).contains(&poster_level(seed, x, y, 1.6)), "{seed}");
            }
        }
        assert!(HEART.iter().all(|row| row.len() == 11));
        assert!(BOAT.iter().all(|row| row.len() == 15));
    }
}
