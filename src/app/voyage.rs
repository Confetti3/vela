//! The voyage: a small boat that crosses the sea as a song plays. The swell
//! follows the music and, on Home, the sky follows the clock.
//!
//! Everything is worked out per cell into one small picture, a few times a
//! second, so showing it costs next to nothing.

use crate::mates::Mate;
use crate::pixel::{Grid, dither, noise, threshold};
use crate::season::{Dress, Occasion, Season};
use crate::theme::{Palette, Ramp, mix};
use egui::{Color32, Rect, Ui};
use std::f32::consts::TAU;

/// Pictures a second: enough to glide, few enough to look drawn.
const PACE: f32 = 20.0;
const CREAM: Color32 = rgb(0xF5F1E4);
/// Rows of waves, far to near. The boat sails behind the last two.
pub(super) const LAYERS: usize = 5;
pub(super) const BOAT: usize = 3;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// A click on the scene: a place in shares of its sides, and when.
#[derive(Debug, Clone, Copy)]
pub(super) struct Touch {
    pub at: (f32, f32),
    pub born: f32,
    /// One of many left by dragging through the water.
    pub small: bool,
}

/// How long a click is seen, in seconds.
pub(super) const TOUCH: f32 = 2.4;

pub(super) struct Voyage<'a> {
    /// From the top of the window down to the horizon.
    pub(super) sky: Ramp,
    /// Far, middle and near water.
    pub(super) sea: [Color32; 3],
    pub(super) foam: Color32,
    /// 0 hides the stars, 1 shows them all.
    pub(super) stars: f32,
    /// Place across and height above the horizon, both 0..1, and its colour.
    light: Option<(f32, f32, Color32)>,
    moon: bool,
    /// Share of the rectangle above the water.
    pub(super) horizon: f32,
    /// No stars left of this share, where words are.
    pub clear: f32,
    pub bars: &'a [f32],
    pub progress: f32,
    pub time: f32,
    /// The season's weather and what the boat wears.
    pub dress: Dress,
    /// Who sits in the bow.
    pub mate: Option<Mate>,
    /// Where it was clicked lately.
    pub touches: &'a [Touch],
}

impl<'a> Voyage<'a> {
    /// Sky and water for an hour of the day.
    pub fn at_hour(hour: f32, palette: &Palette) -> Self {
        let night = [rgb(0x0B0D15), rgb(0x11152B), rgb(0x1B1D45), rgb(0x33265C), palette.ramp[4]];
        let dawn = [rgb(0x27305E), rgb(0x5B4785), rgb(0xB8607F), rgb(0xF0936A), rgb(0xFFD58E)];
        let day = [rgb(0x1F5E96), rgb(0x2F78AE), rgb(0x4F97C2), rgb(0x86BDD2), rgb(0xD6E7D3)];
        let dusk = [rgb(0x15152F), rgb(0x3F245C), rgb(0x9A3565), rgb(0xE8573C), rgb(0xFFB13D)];
        let keys = [
            (0.0, night),
            (5.0, night),
            (6.8, dawn),
            (9.5, day),
            (16.0, day),
            (18.3, dusk),
            (20.8, night),
            (24.0, night),
        ];
        let next = keys.iter().position(|(at, _)| *at > hour).unwrap_or(keys.len() - 1).max(1);
        let ((from, before), (to, after)) = (keys[next - 1], keys[next]);
        let t = ((hour - from) / (to - from)).clamp(0.0, 1.0);
        let mut sky = before;
        for (color, target) in sky.iter_mut().zip(after) {
            *color = mix(*color, target, t);
        }
        let sun = (6.0..19.5).contains(&hour);
        // The sun crosses by day and the moon by night.
        let along = if sun { (hour - 6.0) / 13.5 } else { ((hour + 4.5) % 24.0) / 10.5 };
        let arc = (along.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
        Self {
            sky,
            sea: [
                mix(sky[1], rgb(0x1C5C8E), 0.45),
                mix(sky[0], rgb(0x17497A), 0.55),
                mix(sky[0], rgb(0x0E2C54), 0.55),
            ],
            foam: mix(sky[4], rgb(0xF5F1E4), 0.45),
            stars: if sun { 0.0 } else { 1.0 },
            light: Some((
                0.56 + along * 0.38,
                0.10 + arc * 0.68,
                if sun { rgb(0xFFE9A8) } else { rgb(0xEFE9D2) },
            )),
            moon: !sun,
            horizon: 0.62,
            clear: 0.0,
            bars: &[],
            progress: 0.0,
            time: 0.0,
            dress: Dress::default(),
            mate: None,
            touches: &[],
        }
    }

    /// Night water lit in the colours of a cover.
    pub fn in_colors(ramp: &Ramp, night: Color32) -> Self {
        Self {
            sky: [
                night,
                mix(night, ramp[4], 0.45),
                ramp[4],
                mix(ramp[4], ramp[3], 0.7),
                ramp[2],
            ],
            sea: [
                mix(ramp[4], ramp[3], 0.45),
                mix(night, ramp[4], 0.85),
                mix(night, ramp[4], 0.45),
            ],
            foam: ramp[1],
            stars: 1.0,
            light: Some((0.76, 0.16, ramp[0])),
            moon: false,
            horizon: 0.66,
            clear: 0.0,
            bars: &[],
            progress: 0.0,
            time: 0.0,
            dress: Dress::default(),
            mate: None,
            touches: &[],
        }
    }

    pub fn paint(&self, ui: &Ui, rect: Rect, cell: f32, palette: &Palette) {
        let frame = (self.time * PACE) as i64;
        Grid::show(ui, rect, cell, "voyage", frame, |grid| {
            Painter { scene: self, time: frame as f32 / PACE, palette, grid }.paint();
        });
    }
}

/// One picture of the voyage under way.
pub(super) struct Painter<'a, 'b> {
    pub(super) scene: &'a Voyage<'b>,
    pub(super) time: f32,
    pub(super) palette: &'a Palette,
    pub(super) grid: &'a mut Grid,
}

/// Something that happens now and then: how far along it is, and which one.
pub(super) fn event(time: f32, every: f32, lasts: f32, seed: u32) -> Option<(f32, i32)> {
    let turn = (time / every).floor();
    let start = noise(turn as i32, 0, seed) * (every - lasts);
    let along = (time - turn * every - start) / lasts;
    (0.0..1.0).contains(&along).then_some((along, turn as i32))
}

impl Painter<'_, '_> {
    pub(super) fn paint(&mut self) {
        let (columns, rows) = (self.grid.columns, self.grid.rows);
        let water = (rows as f32 * self.scene.horizon) as i32;
        self.sky(water);
        self.stars(water);
        self.light(water);
        self.clouds(water);
        self.gulls(water);
        self.season_sky(water);
        for layer in 0..LAYERS {
            if layer == 1 {
                self.dolphin(water);
            }
            if layer == BOAT {
                self.boat(water);
            }
            self.wave(layer, water, columns, rows);
            self.season_water(layer, water);
        }
        self.touched(water);
        self.season_front(water);
    }

    /// Lay a colour over what is there. `amount` below one is dithered, so
    /// only whole steps of colour ever show.
    pub(super) fn glaze(&mut self, column: i32, row: i32, color: Color32, amount: f32, strength: f32) {
        if amount > threshold(column, row)
            && let Some(under) = self.grid.get(column, row)
        {
            self.grid.put(column, row, mix(under, color, strength));
        }
    }

    pub(super) fn band(&self, part: std::ops::Range<f32>) -> f32 {
        let bars = self.scene.bars;
        let at = |share: f32| (share * bars.len() as f32) as usize;
        let part = bars.get(at(part.start)..at(part.end)).filter(|part| !part.is_empty());
        part.map_or(0.0, |part| part.iter().sum::<f32>() / part.len() as f32)
    }

    fn sky(&mut self, water: i32) {
        // Down past the horizon, so no trough in the sea shows a gap.
        for row in 0..self.grid.rows {
            let level = (row as f32 / water as f32).min(1.0).powf(1.5);
            for column in 0..self.grid.columns {
                self.grid.put(column, row, dither(&self.scene.sky, level, column, row));
            }
        }
    }

    fn stars(&mut self, water: i32) {
        if self.scene.stars <= 0.0 {
            return;
        }
        let columns = self.grid.columns;
        for star in 0..(columns * water / 90) {
            let column = (noise(star, 1, 5) * columns as f32) as i32;
            if (column as f32) < self.scene.clear * columns as f32 {
                continue;
            }
            let height = noise(star, 2, 5).powf(1.4) * 0.86;
            let row = (height * water as f32) as i32;
            let twinkle = 0.72 + 0.28 * (self.time * (0.6 + noise(star, 3, 5) * 2.2) + star as f32).sin();
            // A snow sky lets only a few through.
            let sky = if self.scene.dress.season == Some(Season::Winter) { 0.4 } else { 1.0 };
            let bright = (0.2 + 0.7 * noise(star, 4, 5)) * twinkle * (1.0 - height * 0.7) * self.scene.stars * sky;
            // Each star listens to one of the high notes.
            let high = 0.45 + 0.5 * noise(star, 6, 5);
            let bright = (bright + self.band(high..high + 0.06) * 0.7 * self.scene.stars * sky).min(1.0);
            self.glaze(column, row, CREAM, 2.0, bright);
            // A few are close enough to have points.
            if star % 23 == 0 {
                for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    self.glaze(column + x, row + y, CREAM, 2.0, bright * 0.45);
                }
            }
        }
        if let Some((along, turn)) = event(self.time, 13.0, 0.9, 31) {
            let from = (columns as f32 * (0.35 + 0.5 * noise(turn, 1, 32)), water as f32 * 0.25 * noise(turn, 2, 32));
            let reach = water as f32 * 0.55;
            for step in 0..14 {
                let at = along - step as f32 * 0.022;
                if at > 0.0 {
                    let (x, y) = (from.0 + at * reach * 1.7, from.1 + at * reach);
                    let fade = (1.0 - step as f32 / 14.0) * (1.0 - along).sqrt();
                    self.glaze(x as i32, y as i32, CREAM, 2.0, fade);
                }
            }
        }
    }

    fn light(&mut self, water: i32) {
        let Some((x, height, color)) = self.scene.light else { return };
        let radius = (water as f32 * 0.15).clamp(3.0, 15.0);
        let center = (x * self.grid.columns as f32, water as f32 * (1.0 - height));
        // The halo breathes with the low notes.
        let radius = radius * (1.0 + self.beat() * 0.16 + self.poked(center, radius) * 0.3);
        let halo = radius * (2.1 + self.beat() * 1.6);
        for row in 0..water {
            for column in (center.0 - halo) as i32..=(center.0 + halo) as i32 {
                let (dx, dy) = (column as f32 - center.0, row as f32 - center.1);
                let far = dx.hypot(dy);
                let shaded = self.scene.moon && (dx - radius * 0.5).hypot(dy + radius * 0.3) <= radius * 0.9;
                if far <= radius && !shaded {
                    // Two seas on the full disc.
                    let mark = (dx + radius * 0.35).hypot((dy + radius * 0.2) * 1.3) < radius * 0.26
                        || (dx - radius * 0.3).hypot(dy - radius * 0.35) < radius * 0.18;
                    let shade = if mark && self.scene.stars > 0.0 { 0.12 } else { 0.0 };
                    self.grid.put(column, row, mix(color, self.scene.sky[2], shade));
                } else if far < halo && far > radius {
                    let glow = 1.0 - (far - radius) / (halo - radius);
                    self.glaze(column, row, color, glow * 0.8, 0.2 + self.beat() * 0.2);
                }
            }
        }
    }

    fn clouds(&mut self, water: i32) {
        let columns = self.grid.columns;
        let size = (water as f32 / 60.0).clamp(0.55, 1.5);
        for cloud in 0..4 {
            let pick = |what: i32| noise(cloud, what, 61);
            let (half, tall) = ((13.0 + pick(1) * 17.0) * size, (4.0 + pick(2) * 4.0) * size);
            let span = columns as f32 + half * 4.0;
            let drift = self.time * (0.5 + pick(3) * 0.7) * size;
            let left = (pick(4) * span + cloud as f32 * span / 4.0 + drift).rem_euclid(span) - half * 2.0;
            let foot = water as f32 * (0.36 + 0.46 * pick(5));
            if left + half < self.scene.clear * columns as f32 && foot < water as f32 * 0.6 {
                continue;
            }
            for row in (foot - tall * 1.6) as i32..=(foot + tall * 0.6) as i32 {
                let mut color = mix(dither(&self.scene.sky, (row as f32 / water as f32).clamp(0.0, 1.0), 0, 1), self.scene.foam, 0.34);
                if row as f32 > foot - tall * 0.3 {
                    color = mix(color, self.scene.sky[2], 0.35);
                }
                for column in (left - half * 1.1) as i32..=(left + half * 1.1) as i32 {
                    let mut thick = 0.0_f32;
                    for puff in 0..4 {
                        let at = left + (puff as f32 / 3.0 - 0.5) * half * 1.3;
                        let round = tall * (0.75 + 0.8 * noise(cloud, puff + 10, 61));
                        // Each puff hangs a little lower or higher, and is
                        // shallower below than above.
                        let drop = row as f32 - foot - tall * 0.3 * (noise(cloud, puff + 20, 61) - 0.5);
                        let (dx, dy) = ((column as f32 - at) / (half * 0.42), drop / if drop > 0.0 { round * 0.34 } else { round });
                        thick = thick.max(1.0 - dx * dx - dy * dy);
                    }
                    if thick > 0.0 {
                        let edge = if row as f32 > foot { 1.5 } else { 2.6 };
                        self.glaze(column, row, color, thick * edge, 0.62);
                    }
                }
            }
        }
    }

    fn gulls(&mut self, water: i32) {
        if self.scene.stars > 0.0 {
            return;
        }
        let columns = self.grid.columns as f32;
        for gull in 0..4 {
            let pick = |what: i32| noise(gull, what, 71);
            let x = (pick(1) * columns + self.time * (2.0 + pick(2) * 2.5)).rem_euclid(columns + 20.0) - 10.0;
            if x < self.scene.clear * columns + 4.0 {
                continue;
            }
            let y = water as f32 * (0.3 + 0.35 * pick(3)) + (self.time * 0.8 + gull as f32 * 2.0).sin() * 2.0;
            let up = (self.time * (5.0 + pick(4) * 2.0) + gull as f32).sin() * (self.time * 0.37 + gull as f32).sin().max(0.0);
            let ink = mix(self.scene.sky[0], rgb(0x14161F), 0.5);
            for reach in -3_i32..=3 {
                let lift = (reach.abs() as f32 * 0.55 * (0.5 + up)).round() as i32 - i32::from(reach.abs() == 3);
                self.grid.put(x as i32 + reach, y as i32 - lift, ink);
            }
        }
    }

    /// How hard the low notes hit just now.
    fn beat(&self) -> f32 {
        self.band(0.0..0.16)
    }

    /// Clicks still seen that fell on the water, with their age.
    fn wet(&self, water: i32) -> impl Iterator<Item = (Touch, f32)> {
        let (time, shore) = (self.time, water as f32 / self.grid.rows as f32);
        let ages = self.scene.touches.iter().map(move |touch| (*touch, time - touch.born));
        ages.filter(move |(touch, age)| (0.0..TOUCH).contains(age) && touch.at.1 > shore)
    }

    /// Height of the water, as a row that need not be whole.
    pub(super) fn surface(&self, layer: usize, column: f32, water: i32) -> f32 {
        let n = layer as f32;
        let (columns, deep) = (self.grid.columns as f32, (self.grid.rows - water) as f32);
        let time = self.time;
        // Crests are narrower than troughs, as water has it.
        let crest = |phase: f32| {
            let lift = (phase.sin() + 1.0) / 2.0;
            lift.powf(1.7) * 2.0 - 0.8
        };
        let near = 0.5 + n * 0.28;
        let length = 21.0 + n * 13.0;
        let roll = crest(column * TAU / length + time * (0.55 + n * 0.16) + n * 2.1)
            + 0.45 * crest(column * TAU / (length * 0.43) - time * (0.8 + n * 0.12) + n)
            + 0.7 * (column * TAU / (length * 3.7) + time * 0.21 + n * 1.3).sin();
        // Each row of waves listens to its own part of the spectrum.
        let span = self.scene.bars.len() / LAYERS;
        let push = if span > 1 {
            let place = (column / columns * (span - 1) as f32).clamp(0.0, (span - 1) as f32);
            let part = &self.scene.bars[(LAYERS - 1 - layer) * span..(LAYERS - layer) * span];
            let (low, share) = (place as usize, place.fract());
            let ease = share * share * (3.0 - 2.0 * share);
            egui::lerp(part[low]..=part[(low + 1).min(span - 1)], ease)
        } else {
            0.0
        };
        let base = water as f32 + deep * [0.05, 0.16, 0.32, 0.53, 0.77][layer.min(LAYERS - 1)];
        let size = (deep / 34.0).clamp(0.55, 1.5);
        // The drum lifts the whole sea a little, and a click sends a swell out
        // to both sides.
        let mut lift = push * deep * (0.34 + n * 0.02) + self.beat() * deep * 0.05;
        for (touch, age) in self.wet(water) {
            let front = (column - touch.at.0 * columns).abs() - age * columns * 0.16;
            let wide = 5.0 * size;
            let strength = if touch.small { 0.03 } else { 0.13 };
            lift += deep * strength * (1.0 - age / TOUCH) * (-(front / wide).powi(2)).exp();
        }
        // The highest crests are pressed down, not cut off.
        let most = deep * 0.3;
        let lift = most * (1.0 - (-lift / most).exp());
        (base - roll * near * size - lift).max(water as f32 - deep * 0.42)
    }

    fn wave(&mut self, layer: usize, water: i32, columns: i32, rows: i32) {
        let n = layer as f32 / (LAYERS - 1) as f32;
        let sea = &self.scene.sea;
        let body = if n < 0.5 { mix(sea[0], sea[1], n * 2.0) } else { mix(sea[1], sea[2], n * 2.0 - 1.0) };
        let lit = mix(body, self.scene.foam, 0.17);
        let depth = 3.0 + n * 9.0;
        let time = self.time;
        let light = self.scene.light.map(|(x, _, color)| (x * columns as f32, color));
        let loud = self.band(0.0..1.0);
        // A low sea has its rows close together and needs fewer flecks.
        let room = ((rows - water) as f32 / 40.0).clamp(0.3, 1.0);
        let bare = 0.62 + (1.0 - room) * 0.3;
        for column in 0..columns {
            let top = self.surface(layer, column as f32, water);
            let slope = self.surface(layer, column as f32 + 1.5, water) - self.surface(layer, column as f32 - 1.5, water);
            let first = top.round() as i32;
            for row in first.max(0)..rows {
                let below = (row - first) as f32;
                // Light in the shoulder of a wave, dark toward its foot.
                let shine = (1.0 - below / depth) * (0.75 - slope * 0.3);
                self.grid.put(column, row, if shine > threshold(column, row) { lit } else { body });
                if let Some((center, color)) = light {
                    // Broken light on the water under the sun or moon.
                    let down = (row - water) as f32;
                    let half = 3.0 + down * 0.42;
                    let away = (column as f32 - center).abs() / half;
                    let glitter = noise((column + (time * 2.0) as i32) / 3, row, (time * 3.0 + row as f32 * 0.37) as u32);
                    if away < 1.0 && row % 2 == 0 && glitter > 0.42 + away * 0.55 {
                        self.grid.put(column, row, mix(body, color, 0.72 - n * 0.22));
                    }
                }
            }
            // Foam rides on the crests and thickens as the music does.
            let drift = column as f32 + time * (3.0 + n * 5.0);
            let flecks = noise((drift / 3.0) as i32, layer as i32, 11);
            if flecks > bare - loud * 0.5 * room {
                self.grid.put(column, first, mix(body, self.scene.foam, 0.8 - n * 0.25));
                if slope > 0.35 && flecks > bare + 0.18 - loud * 0.4 * room {
                    self.grid.put(column, first + 1, mix(body, self.scene.foam, 0.45 - n * 0.15));
                }
            }
        }
    }

    /// Two backs that roll through the water: up, over and under again.
    fn dolphin(&mut self, water: i32) {
        let Some((along, turn)) = event(self.time, 19.0, 3.4, 41) else { return };
        let size = ((self.grid.rows - water) as f32 / 34.0).clamp(0.55, 1.5);
        let from = self.grid.columns as f32 * (0.25 + 0.45 * noise(turn, 1, 42));
        for (late, aside, scale) in [(0.0, 0.0, 1.0), (0.24, -13.0, 0.82)] {
            let along = (along - late) / 0.76;
            if (0.0..1.0).contains(&along) {
                self.porpoise(along, from + aside * size, size * scale, water);
            }
        }
    }

    fn porpoise(&mut self, along: f32, from: f32, size: f32, water: i32) {
        // Half thickness from nose to tail, and how far below the back the
        // pale belly starts.
        const SHAPE: [f32; 11] = [0.25, 0.55, 1.35, 1.8, 2.0, 1.9, 1.6, 1.2, 0.8, 0.45, 0.3];
        let ink = mix(self.scene.sea[2], rgb(0x0E1016), 0.35);
        let belly = mix(ink, self.scene.foam, 0.45);
        let level = self.surface(1, from + 13.0 * size, water);
        let path = |at: f32| (from + at * 26.0 * size, level + 3.2 * size - (at * std::f32::consts::PI).sin() * 7.0 * size);
        let steps = (22.0 * size) as i32 + 6;
        for step in 0..=steps {
            let part = step as f32 / steps as f32;
            let at = along * 1.6 - part * 0.6;
            if !(0.0..=1.0).contains(&at) {
                continue;
            }
            let (x, y) = path(at);
            let place = part * (SHAPE.len() - 1) as f32;
            let low = place as usize;
            let thick = egui::lerp(SHAPE[low]..=SHAPE[(low + 1).min(SHAPE.len() - 1)], place.fract()) * size;
            for row in (y - thick).round() as i32..=(y + thick * 0.8).round() as i32 {
                let pale = row as f32 > y + thick * 0.3 && part < 0.7;
                self.grid.put(x as i32, row, if pale { belly } else { ink });
            }
            // A swept fin on the back and flukes at the end.
            if (0.42..0.58).contains(&part) {
                let tall = (1.0 - (part - 0.54).abs() / 0.12).max(0.0) * 2.4 * size;
                for row in (y - thick - tall).round() as i32..(y - thick).round() as i32 {
                    self.grid.put(x as i32, row, ink);
                }
            }
            if part > 0.93 {
                self.grid.put(x as i32, (y - size).round() as i32, ink);
                self.grid.put(x as i32 - 1, (y - size * 1.4).round() as i32, ink);
            }
        }
        // White water where it comes up and where it goes under.
        for (at, when) in [(0.17, 0.12), (0.83, 0.72)] {
            let since = along - when;
            if (0.0..0.28).contains(&since) {
                let (x, fade) = (path(at).0, 1.0 - since / 0.28);
                for drop in 0..7 {
                    let out = (noise(drop, 1, 43) - 0.5) * (4.0 + since * 22.0) * size;
                    let up = (since / 0.28 * std::f32::consts::PI).sin() * (0.6 + noise(drop, 2, 43) * 2.4) * size;
                    let row = self.surface(1, x + out, water) - up - 1.0;
                    self.glaze((x + out) as i32, row as i32, self.scene.foam, 2.0, 0.85 * fade);
                }
            }
        }
    }

    /// A soft round light over what is there.
    pub(super) fn glow(&mut self, x: f32, y: f32, reach: f32, color: Color32, strength: f32) {
        for row in (y - reach) as i32..=(y + reach) as i32 {
            for column in (x - reach) as i32..=(x + reach) as i32 {
                let far = (column as f32 - x).hypot(row as f32 - y) / reach;
                self.glaze(column, row, color, 1.0 - far, strength);
            }
        }
    }

    /// Dressed for December: a line of lamps from the stern over the masthead
    /// to the bow. Each one shines with its own part of the song.
    fn lamps(&mut self, size: f32, place: impl Fn(f32, f32) -> (f32, f32)) {
        // Stern, masthead and bowsprit: stays that keep clear of the sails.
        let stay = |at: f32| {
            let (from, to, t, out) = if at < 0.52 {
                ((-0.62, 0.22), (0.03, 1.07), at / 0.52, -0.05)
            } else {
                ((0.03, 1.07), (0.78, 0.3), (at - 0.52) / 0.48, 0.03)
            };
            let bow = (t * std::f32::consts::PI).sin() * out;
            place(egui::lerp(from.0..=to.0, t) + bow, egui::lerp(from.1..=to.1, t))
        };
        let large = size > 24.0;
        if large {
            for step in 0..(size * 3.0) as i32 {
                let (x, y) = stay(step as f32 / (size * 3.0));
                self.glaze(x as i32, y as i32, rgb(0x2A1D1A), 2.0, 0.6);
            }
        }
        let count = ((size * 0.34) as i32).clamp(6, 15);
        let night = self.scene.stars > 0.0;
        for lamp in 0..count {
            let at = (lamp as f32 + 0.5) / count as f32;
            let (x, y) = stay(at);
            let level = self.band(at * 0.8..at * 0.8 + 0.12);
            let idle = 0.55 + 0.2 * (self.time * 1.1 + lamp as f32 * 2.4).sin();
            let bright = (idle + level * 0.6).min(1.0);
            let color = [rgb(0xFFC04A), rgb(0xF0503C), rgb(0x4FC98A), rgb(0x5AA2FF)][lamp as usize % 4];
            let reach = (size * 0.085 * (0.8 + level * 0.7)).max(1.8);
            self.glow(x, y, reach, color, bright * if night { 0.6 } else { 0.25 });
            let glass = mix(mix(color, rgb(0x2A1D1A), 0.35), mix(color, CREAM, 0.2), bright);
            let side = if large { 2 } else { 1 };
            self.grid.block(x as i32, y as i32, side, side, glass);
            if large && bright > 0.7 {
                self.grid.put(x as i32, y as i32, mix(color, CREAM, 0.7));
            }
        }
    }

    /// A carved lantern at the stern, its candle never quite still.
    fn lantern(&mut self, size: f32, (x, y): (f32, f32)) {
        let time = self.time;
        let candle = 0.8 + 0.12 * (time * 7.0).sin() * (time * 2.3).sin() + self.band(0.0..0.15) * 0.3;
        if self.scene.stars > 0.0 {
            self.glow(x, y, size * 0.3 * candle, rgb(0xFF9A3C), 0.42);
        }
        let round = (size * 0.075).max(1.3);
        let reach = round.ceil() as i32 + 1;
        for down in -reach..=reach {
            for across in -reach..=reach {
                let (dx, dy) = (across as f32 / (round * 1.15), down as f32 / round);
                if dx.hypot(dy) <= 1.0 {
                    let rib = round > 2.0 && across.rem_euclid(2) == 1;
                    let eye = round > 2.0 && down == -1 && across.abs() == 1;
                    let mouth = round > 2.0 && down == 1 && across.abs() <= 1;
                    let skin = if rib { rgb(0xC9561A) } else { rgb(0xE8732A) };
                    let color = if eye || mouth { mix(rgb(0xFFB43C), CREAM, (candle - 0.6).clamp(0.0, 0.8)) } else { skin };
                    self.grid.put(x as i32 + across, y as i32 + down, color);
                }
            }
        }
        self.grid.put(x as i32, y as i32 - round.ceil() as i32, rgb(0x4B6B35));
    }

    /// Goes up from whoever was clicked.
    fn heart(&mut self, x: f32, y: f32, size: f32, left: f32) {
        const HEART: [&str; 4] = [".#.#.", "#####", ".###.", "..#.."];
        let small = size < 30.0;
        for (row, line) in HEART.iter().enumerate() {
            for (column, code) in line.bytes().enumerate() {
                if code == b'#' && !(small && row == 0) {
                    let at = (x as i32 - 2 + column as i32, y as i32 - 3 + row as i32);
                    self.glaze(at.0, at.1, rgb(0xF0506E), left * 3.0, 1.0);
                }
            }
        }
    }

    /// Where the boat is across, and its size.
    fn berth(&self) -> (f32, f32) {
        let (columns, rows) = (self.grid.columns as f32, self.grid.rows as f32);
        let size = (rows * 0.27).clamp(13.0, 46.0);
        // Starts past the words, where there are any.
        let from = (self.scene.clear * columns + size * 0.6).min(columns * 0.55).max(size * 0.75);
        (from + self.scene.progress.clamp(0.0, 1.0) * (columns - size * 0.75 - from), size)
    }

    /// 1 just after a click within `reach` of a place, gone in a second.
    fn poked(&self, place: (f32, f32), reach: f32) -> f32 {
        let (columns, rows) = (self.grid.columns as f32, self.grid.rows as f32);
        let near = self.scene.touches.iter().filter(|touch| {
            let (x, y) = (touch.at.0 * columns - place.0, touch.at.1 * rows - place.1);
            !touch.small && x.hypot(y) < reach * 1.2
        });
        near.map(|touch| 1.0 - (self.time - touch.born)).filter(|left| (0.0..=1.0).contains(left)).fold(0.0, f32::max)
    }

    /// What clicks leave behind: a splash on the water, a falling star at
    /// night, a few startled birds by day.
    fn touched(&mut self, water: i32) {
        let (columns, rows) = (self.grid.columns as f32, self.grid.rows as f32);
        let unit = (rows / 165.0).clamp(0.45, 1.6);
        for index in 0..self.scene.touches.len() {
            let touch = self.scene.touches[index];
            let age = self.time - touch.born;
            if !(0.0..TOUCH).contains(&age) {
                continue;
            }
            let (x, y) = (touch.at.0 * columns, touch.at.1 * rows);
            let seed = (touch.born * 40.0) as i32;
            let left = 1.0 - age / TOUCH;
            if y > water as f32 {
                let rings = if touch.small { 1 } else { 3 };
                for ring in 0..rings {
                    let old = age - ring as f32 * 0.28;
                    if old <= 0.0 {
                        continue;
                    }
                    let wide = old * 24.0 * unit * if touch.small { 0.5 } else { 1.0 };
                    let steps = (wide * 5.0) as i32 + 6;
                    for step in 0..steps {
                        let turn = step as f32 / steps as f32 * TAU;
                        let (dx, dy) = (turn.cos() * wide, turn.sin() * wide * 0.32);
                        if y + dy > water as f32 {
                            self.glaze((x + dx) as i32, (y + dy) as i32, self.scene.foam, left * 1.3, 0.75 * left);
                        }
                    }
                }
                for drop in 0..if touch.small { 3 } else { 16 } {
                    let pick = |what: i32| noise(seed + drop, what, 401);
                    let (side, up) = ((pick(1) - 0.5) * 44.0 * unit, (30.0 + pick(2) * 42.0) * unit);
                    let fall = y - up * age + 62.0 * unit * age * age;
                    if fall < y {
                        let tall = if unit > 0.8 && drop % 3 == 0 { 2 } else { 1 };
                        self.grid.block((x + side * age) as i32, fall as i32, 1, tall, mix(self.scene.foam, CREAM, 0.5));
                    }
                }
            } else if touch.small {
                continue;
            } else if self.scene.stars > 0.0 {
                // A glint where it was touched, and then it falls.
                self.glow(x, y, (7.0 * unit).max(2.0) * (1.0 - age * 1.6).max(0.05), CREAM, 0.7);
                let away = if noise(seed, 1, 402) > 0.5 { 1.0 } else { -1.0 };
                for step in 0..18 {
                    let at = age - 0.12 - step as f32 * 0.018;
                    if at > 0.0 {
                        let (dx, dy) = (at * 95.0 * unit * away, at * 40.0 * unit);
                        let fade = (1.0 - step as f32 / 18.0) * (1.3 - age).clamp(0.0, 1.0);
                        if y + dy < water as f32 {
                            self.glaze((x + dx) as i32, (y + dy) as i32, CREAM, 2.0, fade);
                        }
                    }
                }
            } else {
                let ink = mix(self.scene.sky[0], rgb(0x14161F), 0.5);
                for bird in 0..5 {
                    let pick = |what: i32| noise(seed + bird, what, 403);
                    let (dx, dy) = ((pick(1) - 0.5) * 90.0 * age * unit, -(10.0 + pick(2) * 26.0) * age * unit);
                    let flap = i32::from((age * 11.0 + bird as f32).sin() > 0.0);
                    for reach in -2_i32..=2 {
                        self.glaze((x + dx) as i32 + reach, (y + dy) as i32 - reach.abs() * flap, ink, left * 2.0, 0.9);
                    }
                }
            }
        }
    }

    /// The companion in the bow, who hops to the bass and when clicked. On a small boat only
    /// the colours are left.
    fn mate(&mut self, mate: Mate, size: f32, (x, y): (f32, f32)) {
        let poked = self.poked((x, y - size * 0.3), size * 0.8);
        let jump = (poked * std::f32::consts::PI).sin() * size * 0.22;
        let hop = (self.beat() * size * 0.09).max(jump).round() as i32;
        let (x, y) = (x.round() as i32, y.round() as i32 - hop);
        if poked > 0.0 {
            self.heart(x as f32, y as f32 - size * 0.22 - (1.0 - poked) * size * 0.35, size, poked);
        }
        if size < 30.0 {
            let coat = mate.color(b'a').unwrap_or(CREAM);
            self.grid.block(x - 1, y - 2, 2, 2, coat);
            return;
        }
        for (row, line) in mate.art().iter().enumerate() {
            for (column, code) in line.bytes().enumerate() {
                if let Some(color) = mate.color(code) {
                    self.grid.put(x - 5 + column as i32, y - 9 + row as i32, color);
                }
            }
        }
    }

    /// Drawn from its outline, so it can lean at any size.
    fn boat(&mut self, water: i32) {
        let time = self.time;
        let (center, size) = self.berth();
        let reach = size * 0.45;
        let (aft, fore) = (self.surface(BOAT - 1, center - reach, water), self.surface(BOAT - 1, center + reach, water));
        let middle = self.surface(BOAT - 1, center, water);
        let lean = (((fore - aft) / (reach * 2.0)).atan() * 0.6 + (time * 0.9).sin() * 0.035).clamp(-0.24, 0.24);
        let keel = (aft + fore + middle) / 3.0 + size * 0.09;
        let wind = 0.75 + 0.25 * (time * 1.3).sin() + self.band(0.0..0.2) * 0.7;
        let (sin, cos) = lean.sin_cos();
        let thin = (0.52 / size).max(0.016);
        let palette = self.palette;
        let (hull, dark) = (rgb(0x6B3626), rgb(0x2A1D1A));
        let winter = self.scene.dress.season == Some(Season::Winter);
        let snow = if winter { thin * (0.8 + 2.6 * self.scene.progress.clamp(0.0, 1.0)) } else { 0.0 };

        let paint = |u: f32, v: f32| -> Option<Color32> {
            let rail = 0.13 + 0.11 * (u / 0.56).powi(2);
            if v <= rail && v > -0.1 && u > -(0.44 + 0.55 * v) && u < 0.45 + 0.85 * v {
                return Some(if v > rail - thin * 2.0 {
                    // Pale wood: a colour from the cover could match the sky.
                    rgb(0xD9B98C)
                } else if v < 0.02 {
                    mix(hull, dark, 0.55)
                } else {
                    hull
                });
            }
            // Snow settles on the rail and the boom as the song goes on.
            if snow > 0.0 {
                let on_rail = v > rail && v < rail + snow && (-0.5..0.62).contains(&u);
                let on_boom = v > 0.235 && v < 0.235 + thin + snow * 0.7 && u > -0.48 && u < 0.0;
                if on_rail || on_boom {
                    return Some(rgb(0xF4F8FF));
                }
            }
            // Whoever sails it.
            if (u + 0.33).abs() < thin * 1.7 && v < 0.27 && v > rail - 0.02 {
                return Some(palette.ramp[4]);
            }
            if (u + 0.33).hypot(v - 0.31) < thin * 1.9 {
                return Some(rgb(0xF2C79C));
            }
            if (u - 0.03).abs() < thin && v > 0.12 && v < 1.08 {
                return Some(dark);
            }
            if (v - 0.235).abs() < thin && u < 0.03 && u > -0.5 {
                return Some(dark);
            }
            let main = (v - 0.27) / 0.74;
            if (0.0..1.0).contains(&main) && u < 0.03 {
                let belly = 0.055 * wind * (main * std::f32::consts::PI).sin();
                let edge = 0.03 - 0.49 * (1.0 - main).powf(0.85) - belly;
                if u > edge {
                    let fold = [0.28, 0.55, 0.78].iter().any(|at| (main - at).abs() < thin * 0.8);
                    let shade = ((0.03 - u) / (0.03 - edge)).clamp(0.0, 1.0);
                    let cloth = mix(palette.ramp[1], palette.ramp[4], if shade < 0.35 { 0.38 } else { 0.0 });
                    return Some(if fold { mix(cloth, palette.ramp[3], 0.55) } else { cloth });
                }
            }
            let jib = (v - 0.27) / 0.64;
            if (0.0..1.0).contains(&jib) && u > 0.075 {
                let edge = 0.075 + 0.47 * (1.0 - jib) + 0.06 * wind * (jib * std::f32::consts::PI).sin();
                if u < edge {
                    let shade = (u - 0.075) / (edge - 0.075);
                    return Some(if shade < 0.3 { mix(CREAM, palette.ramp[4], 0.2) } else { CREAM });
                }
            }
            if (v - (0.22 + (u - 0.5) * 0.35)).abs() < thin && (0.45..0.7).contains(&u) {
                return Some(dark);
            }
            let flag = 1.04 + 0.03 * (u * 24.0 - time * 8.0).sin() * (u * 4.0).min(1.0);
            if (0.03..0.27).contains(&u) && (v - flag).abs() < 0.045 - u * 0.12 {
                return Some(palette.ramp[3]);
            }
            None
        };
        for row in (keel - size * 1.2) as i32..=(keel + size * 0.2) as i32 {
            for column in (center - size * 0.85) as i32..=(center + size * 0.95) as i32 {
                let (x, y) = ((column as f32 + 0.5 - center) / size, (keel - row as f32 - 0.5) / size);
                if let Some(color) = paint(x * cos - y * sin, x * sin + y * cos) {
                    self.grid.put(column, row, color);
                }
            }
        }
        // To the screen from a place on the boat.
        let place = |u: f32, v: f32| (center + (u * cos + v * sin) * size, keel - (v * cos - u * sin) * size);
        if let Some(mate) = self.scene.mate {
            self.mate(mate, size, place(0.36, 0.17));
        }
        match self.scene.dress.occasion {
            Some(Occasion::Lights | Occasion::Fireworks) => self.lamps(size, place),
            Some(Occasion::Lantern) => self.lantern(size, place(-0.5, 0.37)),
            None => {}
        }
        if self.scene.stars > 0.0 && self.scene.dress.occasion != Some(Occasion::Lantern) {
            let (x, y) = place(-0.47, 0.33);
            self.glow(x, y, size * 0.16, rgb(0xFFD88A), 0.45);
            self.grid.put(x as i32, y as i32, rgb(0xFFF0C2));
        }
        // Spray at the bow, and a wake that thins out behind.
        let loud = self.band(0.0..0.15);
        for drop in 0..(5.0 + loud * 16.0) as i32 {
            let pick = |what: i32| noise(drop, what, 91);
            let along = (time * (0.9 + pick(1) * 0.7) + pick(2)).fract();
            let (x, y) = place(0.5, 0.04);
            let up = (along * std::f32::consts::PI).sin() * size * (0.05 + 0.18 * pick(3) * (0.4 + loud));
            let out = (along - 0.15) * size * 0.32 * (0.4 + pick(4));
            self.glaze((x + out) as i32, (y - up) as i32, self.scene.foam, 1.2 - along, 0.85);
        }
        for step in 0..(size * 2.4) as i32 {
            let x = center - size * 0.42 - step as f32;
            let fade = 1.0 - step as f32 / (size * 2.4);
            let y = self.surface(BOAT - 1, x, water);
            for line in 0..2 {
                let fleck = noise(((x + time * 7.0) / 2.0) as i32, line, 95);
                if fleck < fade * 0.8 {
                    self.glaze(x as i32, y as i32 + line, self.scene.foam, 2.0, 0.75 * fade + 0.1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Accent;

    #[test]
    fn every_hour_and_size_can_be_painted_without_a_gap() {
        let palette = Palette::new(true, Accent::Ember.color());
        let hole = Color32::from_rgb(1, 2, 3);
        let loud = [1.0; 56];
        for (columns, rows) in [(280, 44), (213, 110), (40, 20), (3, 3)] {
            for (hour, bars) in [(1.0, &loud[..]), (7.0, &[]), (13.0, &loud[..4]), (23.9, &[])] {
                let mut scene = Voyage::at_hour(hour, &palette);
                scene.bars = bars;
                for step in 0..40 {
                    scene.progress = step as f32 / 39.0;
                    let mut grid = Grid::filled(columns, rows, hole);
                    Painter { scene: &scene, time: step as f32 * 1.7, palette: &palette, grid: &mut grid }.paint();
                    assert!(!grid.cells().contains(&hole), "{columns}x{rows} at {hour}");
                }
            }
        }
    }

    /// Renders the sea as pictures, to watch it move:
    /// `cargo test --lib film -- --ignored --nocapture`, with `VELA_FILM` as the
    /// folder and `VELA_FILM_ONLY` as part of a name.
    #[test]
    #[ignore = "writes pictures"]
    fn film() {
        use crate::season::{SeasonChoice, dress};
        let folder = std::path::PathBuf::from(std::env::var("VELA_FILM").unwrap());
        let only = std::env::var("VELA_FILM_ONLY").unwrap_or_default();
        // Every picture, or one in so many.
        let every: i32 = std::env::var("VELA_FILM_EVERY").ok().and_then(|text| text.parse().ok()).unwrap_or(1);
        let palette = Palette::new(true, Accent::Ember.color());
        let cover = Palette::new(true, Color32::from_rgb(130, 180, 230));
        let cover = cover.with_ramp(crate::theme::ramp_from(Color32::from_rgb(130, 180, 230)));
        let seasons = [
            ("plain", SeasonChoice::Off, 5, 1),
            ("winter", SeasonChoice::Winter, 2, 1),
            ("spring", SeasonChoice::Spring, 5, 1),
            ("summer", SeasonChoice::Summer, 7, 1),
            ("autumn", SeasonChoice::Autumn, 11, 5),
            ("lights", SeasonChoice::Winter, 12, 22),
            ("fireworks", SeasonChoice::Winter, 12, 31),
            ("lantern", SeasonChoice::Autumn, 10, 31),
        ];
        for (name, choice, month, day) in seasons {
            for (place, hour, columns, rows, height) in
                [("day", 13.0, 265, 52, 4), ("night", 22.0, 265, 52, 4), ("stage", 0.0, 320, 165, 3)]
            {
                let title = format!("{name}-{place}");
                if !title.contains(&only) {
                    continue;
                }
                let target = folder.join(&title);
                std::fs::create_dir_all(&target).unwrap();
                let palette = if place == "stage" { &cover } else { &palette };
                let mut scene = match place {
                    "stage" => Voyage::in_colors(&palette.ramp, palette.background),
                    _ => Voyage::at_hour(hour, palette),
                };
                scene.dress = dress(choice, true, month, day);
                scene.clear = if place == "stage" { 0.0 } else { 0.3 };
                let (mut last, mut changed) = (Vec::new(), Vec::new());
                let count = 20 * 20;
                // A song as raw mono samples at 44100, or a made-up drum.
                let song: Option<Vec<f32>> = std::env::var("VELA_FILM_SONG").ok().map(|path| {
                    let bytes = std::fs::read(path).unwrap();
                    bytes.as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)).collect()
                });
                let mut analyzer = crate::spectrum::Analyzer::new(56);
                let clicks = [((0.62, 0.86), 3.0), ((0.55, 0.2), 6.0), ((0.18, 0.62), 9.0)];
                let touches = clicks.map(|(at, born)| Touch { at, born: 40.0 + born, small: false });
                for frame in 0..count {
                    let time = 40.0 + frame as f32 / PACE;
                    // A drum twice a second over slowly moving higher notes.
                    let beat = (1.0 - (time * 2.0).fract()).powi(3);
                    let bars: Vec<f32> = (0..56)
                        .map(|bar| {
                            let slow = ((time * 0.7 + bar as f32 * 0.35).sin() + 1.0) * 0.22;
                            if bar < 9 { slow * 0.4 + beat * 0.7 } else { slow }
                        })
                        .collect();
                    if let Some(song) = &song {
                        for step in 1..=3 {
                            let end = (((frame * 3 + step) as f32 / 60.0) * 44100.0) as usize;
                            analyzer.update(&song[..end.min(song.len())], 44100, 1.0 / 60.0);
                        }
                    }
                    let bars = if song.is_some() { analyzer.lively().to_vec() } else { bars };
                    let mut now = Voyage { bars: &bars, touches: &touches, mate: Some(Mate::Cat), ..scene };
                    now.progress = 0.35 + 0.1 * frame as f32 / count as f32;
                    now.time = time;
                    let mut grid = Grid::filled(columns, rows, Color32::BLACK);
                    Painter { scene: &now, time, palette, grid: &mut grid }.paint();
                    let cells = grid.cells().to_vec();
                    if !last.is_empty() {
                        let moved = cells.iter().zip(&last).filter(|(a, b)| a != b).count();
                        changed.push(moved as f32 / cells.len() as f32);
                    }
                    if frame % every != 0 {
                        last = cells;
                        continue;
                    }
                    let picture = image::RgbImage::from_fn(columns as u32 * height, rows as u32 * height, |x, y| {
                        let [r, g, b, _] = cells[(y / height * columns as u32 + x / height) as usize].to_array();
                        image::Rgb([r, g, b])
                    });
                    picture.save(target.join(format!("{frame:04}.png"))).unwrap();
                    last = cells;
                }
                if let Some(song) = &song {
                    let mut levels = Vec::new();
                    for end in (735..song.len()).step_by(735) {
                        analyzer.update(&song[..end], 44100, 1.0 / 60.0);
                        levels.push(analyzer.lively().iter().sum::<f32>() / 56.0);
                    }
                    levels.sort_by(f32::total_cmp);
                    let at = |share: f32| levels[(levels.len() as f32 * share) as usize];
                    println!("{title}: level {:.2} / {:.2} / {:.2} at a tenth, half and nine tenths", at(0.1), at(0.5), at(0.9));
                }
                let mean = changed.iter().sum::<f32>() / changed.len() as f32;
                let most = changed.iter().copied().fold(0.0, f32::max);
                println!("{title}: {:.1}% of cells change per picture, {:.1}% at most", mean * 100.0, most * 100.0);
            }
        }
    }

    #[test]
    fn events_come_once_in_a_while() {
        let steps = (0..10_000).map(|step| event(step as f32 * 0.05, 17.0, 1.7, 41));
        let share = steps.flatten().inspect(|(along, _)| assert!((0.0..1.0).contains(along))).count();
        assert!((700..1300).contains(&share), "{share}");
    }
}
