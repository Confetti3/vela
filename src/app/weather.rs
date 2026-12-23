//! Seasonal weather for the voyage, drawn into its pixel grid.

use super::voyage::{Painter, event};
use crate::pixel::noise;
use crate::season::{Occasion, Season};
use crate::theme::mix;
use egui::Color32;
use std::f32::consts::{PI, TAU};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const PLANKTON: Color32 = rgb(0x5CF2D6);
const SNOW: Color32 = rgb(0xF4F8FF);
const WARM_WHITE: Color32 = rgb(0xFFE8B0);

fn ease(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn shower(time: f32) -> Option<(f32, f32)> {
    let (along, _) = event(time, 47.0, 16.0, 47)?;
    let fade = ease((along / 0.2).min((1.0 - along) / 0.2));
    Some((along, fade))
}

impl Painter<'_, '_> {
    /// How large things are drawn: about 1 on Home, 3 on a tall Stage.
    fn unit(&self) -> f32 {
        (self.grid.rows as f32 / 56.0).clamp(0.6, 3.2)
    }

    pub(super) fn season_sky(&mut self, water: i32) {
        let dress = self.scene.dress;
        let night = self.scene.stars > 0.0;
        if night && dress.occasion == Some(Occasion::Fireworks) {
            self.fireworks(water);
        }
        match dress.season {
            Some(Season::Spring) => self.spring_sky(water),
            Some(Season::Autumn) => self.geese(water),
            _ => {}
        }
    }

    pub(super) fn season_water(&mut self, layer: usize, water: i32) {
        let dress = self.scene.dress;
        let night = self.scene.stars > 0.0;
        match dress.season {
            Some(Season::Winter) if layer == 1 || layer == 3 => self.ice(layer, water),
            Some(Season::Spring) if layer == 1 || layer == 3 => self.rain_rings(layer, water),
            Some(Season::Summer) if !night && layer == 2 => self.flying_fish(water),
            Some(Season::Summer) if night && (2..=4).contains(&layer) => self.plankton(layer, water),
            Some(Season::Autumn) if layer == 0 || layer == 2 => self.fog(layer, water),
            _ => {}
        }
    }

    pub(super) fn season_front(&mut self, water: i32) {
        if self.scene.dress.season == Some(Season::Winter) {
            self.snow(water);
        }
    }

    fn snow(&mut self, water: i32) {
        let (columns, rows) = (self.grid.columns as f32, self.grid.rows as f32);
        let unit = self.unit();
        // More of a fixed fall shows as the song gets louder.
        let base = (columns * rows / (75.0 * unit * unit.sqrt())).clamp(4.0, 700.0);
        let shown = (base * (1.0 + 0.6 * self.band(0.0..1.0).clamp(0.0, 1.0))) as i32;
        let (across, down) = (columns + 12.0, rows + 6.0);
        for flake in 0..shown {
            let pick = |what: i32| noise(flake, what, 101);
            let depth = (flake % 3) as f32;
            let sway = (self.time * (0.7 + pick(5) * 0.8) + pick(6) * TAU).sin() * (0.6 + depth * 0.7) * unit;
            let drift = (0.8 + pick(3) * 1.2 + depth * 1.4) * unit;
            let fall = (2.2 + pick(4) * 1.6 + depth * 2.6) * unit;
            let x = (pick(0) * across + drift * self.time).rem_euclid(across) - 6.0 + sway;
            let y = (pick(1) * down + fall * self.time).rem_euclid(down) - 3.0;
            let (column, row) = (x.round() as i32, y.round() as i32);
            // Only faint flakes cross the words.
            if row < water && x < self.scene.clear * columns && flake % 3 != 0 {
                continue;
            }
            let near = flake % 15 == 2;
            if !near && y >= self.surface(1, x, water) {
                continue;
            }
            let strength = [0.38, 0.66, 0.95][(flake % 3) as usize];
            let side = if flake % 3 == 2 && unit > 1.7 { 2 } else { 1 };
            for (right, below) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                if right < side && below < side {
                    self.glaze(column + right, row + below, SNOW, 2.0, strength);
                }
            }
        }
    }

    fn ice(&mut self, layer: usize, water: i32) {
        let unit = self.unit() * (0.7 + layer as f32 * 0.13);
        let span = self.grid.columns as f32 + 60.0 * unit;
        let foot = mix(self.scene.sea[1], rgb(0x8FC3E0), 0.55);
        let shade = mix(SNOW, foot, 0.4);
        for floe in 0..3 {
            let pick = |what: i32| noise(floe + layer as i32 * 10, what, 112);
            let half = (3.5 + pick(1) * 5.0) * unit;
            let x = (pick(2) * span + (floe as f32 + pick(4) * 0.5) * span / 3.0 + self.time * (0.5 + pick(3) * 0.5) * unit).rem_euclid(span)
                - 30.0 * unit;
            // A slab stays level and only rises and falls.
            let level = (self.surface(layer, x - half * 0.6, water) + self.surface(layer, x + half * 0.6, water)) / 2.0;
            for column in (x - half) as i32..=(x + half) as i32 {
                let away = (column as f32 - x) / half;
                let hump = (1.0 - (away - (pick(5) - 0.5)).powi(2)).max(0.2) * (0.7 + 0.5 * noise((column - x as i32) / 3, floe, 113));
                let top = (level - hump * 1.9 * unit).round() as i32;
                let bottom = (level + (1.0 - away * away) * 0.9 * unit).round() as i32;
                for row in top..=bottom.max(top) {
                    let color = if row as f32 > level { foot } else if row > top && away > 0.35 { shade } else { SNOW };
                    self.grid.put(column, row, color);
                }
            }
        }
    }

    fn spring_sky(&mut self, water: i32) {
        if self.scene.stars <= 0.0 {
            self.swallows(water);
        }
        let Some((_, fade)) = shower(self.time) else { return };
        if fade <= 0.0 {
            return;
        }
        let (columns, rows) = (self.grid.columns, self.grid.rows);
        if columns <= 0 || rows <= 0 {
            return;
        }
        let unit = self.unit();
        let count = ((columns * rows) as f32 / (95.0 * unit)).clamp(2.0, 420.0) as i32;
        let span_x = columns as f32 + 12.0;
        let span_y = rows as f32 + 8.0;
        let rain = mix(self.scene.sky[3], self.scene.foam, 0.7);
        for drop in 0..count {
            let pick = |what| noise(drop, what, 120);
            let length = ((2.0 + pick(2) * 2.5) * unit.sqrt()) as i32 + 1;
            let speed = (26.0 + pick(3) * 12.0) * unit;
            let x = (pick(0) * span_x + self.time * (7.0 + pick(4) * 3.0) * unit).rem_euclid(span_x) - 6.0;
            let y = (pick(1) * span_y + speed * self.time).rem_euclid(span_y) - 4.0;
            for step in 0..length {
                let column = (x + step as f32 * 0.35) as i32;
                let row = (y + step as f32) as i32;
                if row < water {
                    self.glaze(column, row, rain, 2.0, (0.3 + 0.35 * pick(5)) * fade);
                }
            }
        }
    }

    fn rain_rings(&mut self, layer: usize, water: i32) {
        let Some((_, fade)) = shower(self.time) else { return };
        let columns = self.grid.columns;
        if columns <= 0 || fade <= 0.0 {
            return;
        }
        let count = (columns / 35 + 2).clamp(2, 12);
        let foam = self.scene.foam;
        for ring in 0..count {
            let pick = |what| noise(ring, what, 121);
            let x = pick(0) * columns as f32;
            let phase = (pick(1) * 10.0 + self.time * (0.65 + pick(2) * 0.50)).rem_euclid(1.0);
            let alpha = (1.0 - phase).clamp(0.0, 1.0) * (phase / 0.12).clamp(0.0, 1.0);
            let row = self.surface(layer, x, water).round() as i32;
            let spread = (phase * 3.5 * self.unit()).round() as i32;
            let strength = 0.8 * alpha * fade;
            if phase < 0.45 {
                for offset in -spread..=spread {
                    self.glaze(x as i32 + offset, row, foam, 2.0, strength);
                }
            } else {
                self.glaze(x as i32 - spread, row, foam, 2.0, strength);
                self.glaze(x as i32 + spread, row, foam, 2.0, strength);
            }
        }
    }

    fn swallows(&mut self, water: i32) {
        let columns = self.grid.columns;
        if columns <= 0 {
            return;
        }
        let count = 2 + (noise(0, 0, 130) * 2.0) as i32;
        let span = columns as f32 + 16.0;
        let ink = mix(self.scene.sky[0], rgb(0x14161F), 0.65);
        for bird in 0..count {
            let pick = |what| noise(bird, what, 131);
            let speed = 8.0 + pick(1) * 3.0;
            let x = (pick(0) * span + self.time * speed).rem_euclid(span) - 8.0;
            if x < self.scene.clear * columns as f32 + 3.0 {
                continue;
            }
            let base = water as f32 * (0.25 + pick(2) * 0.30);
            let y = base
                + (self.time * (0.9 + pick(3) * 0.5) + bird as f32 * 2.0).sin()
                    * water as f32
                    * 0.12;
            let wing = (self.time * 6.5 + bird as f32).sin();
            for (dx, dy) in [(0_i32, 0_i32), (-1, 0), (1, 0), (-2, -1), (2, -1)] {
                let lift = if dx.abs() == 2 { (wing * 1.5).round() as i32 } else { 0 };
                self.grid.put(x.round() as i32 + dx, y.round() as i32 + dy + lift, ink);
            }
        }
    }

    fn flying_fish(&mut self, water: i32) {
        if self.scene.stars > 0.0 {
            return;
        }
        let Some((along, turn)) = event(self.time, 11.0, 2.2, 151) else { return };
        let columns = self.grid.columns;
        if columns <= 0 {
            return;
        }
        let count = 3 + (noise(turn, 0, 152) * 3.0) as i32;
        let silver = mix(self.scene.foam, Color32::WHITE, 0.50);
        let back = mix(self.scene.sea[2], rgb(0x0E1016), 0.3);
        for fish in 0..count {
            let stagger = along - fish as f32 * 0.045;
            if !(0.0..1.0).contains(&stagger) {
                continue;
            }
            let pick = |what| noise(fish, what, 153);
            let length = 3 + (pick(0) * 2.0) as i32;
            let direction = if noise(turn, 1, 154) > 0.5 { 1.0 } else { -1.0 };
            let place = 0.12 + 0.76 * stagger;
            let x = columns as f32 * if direction > 0.0 { place } else { 1.0 - place };
            let arc = (stagger * PI).sin();
            let size = (4.0 + pick(1) * 3.0) * self.unit();
            let fade = ease((stagger / 0.12).min((1.0 - stagger) / 0.12));
            for body in 0..length {
                let bx = x - direction * body as f32 * 0.8;
                let by = self.surface(2, bx, water) - 2.0 - arc * size + body as f32 * 0.15;
                self.glaze(bx.round() as i32, by.round() as i32, back, 2.0, 0.95 * fade);
                self.glaze(bx.round() as i32, by.round() as i32 + 1, silver, 2.0, 0.7 * fade);
            }
            let wing_x = x - direction * 0.5;
            let wing_y = self.surface(2, wing_x, water) - 3.0 - arc * size;
            self.glaze(wing_x.round() as i32, wing_y.round() as i32, silver, 2.0, 0.65 * fade);
        }
    }

    fn plankton(&mut self, layer: usize, water: i32) {
        let columns = self.grid.columns;
        if columns <= 0 {
            return;
        }
        let bass = self.band(0.0..0.15).clamp(0.0, 1.0);
        let available = (columns / 12 + 4).clamp(2, 48);
        let shown = (available as f32 * (0.25 + bass * 0.75)) as i32;
        for spark in 0..shown {
            let pick = |what| noise(spark + layer as i32 * 97, what, 161);
            let x = pick(0) * columns as f32;
            let phase = (pick(1) * 10.0 + self.time * (0.35 + pick(2) * 0.45)).rem_euclid(1.0);
            let fade = (phase * PI).sin().max(0.0);
            let row = self.surface(layer, x, water).round() as i32;
            let bright = fade * (0.25 + bass * 0.75);
            self.glaze(x.round() as i32, row, PLANKTON, 2.0, bright);
            if bass > 0.55 && spark % 4 == 0 {
                self.glaze(x.round() as i32, row - 1, PLANKTON, 1.0, bright * 0.45);
            }
        }
    }

    fn geese(&mut self, water: i32) {
        let unit = self.unit().clamp(0.8, 1.7);
        let count = 7;
        let span = self.grid.columns as f32 + 90.0 * unit;
        let lead = (0.55 * span + self.time * span / 44.0).rem_euclid(span) - 20.0 * unit;
        let base = water as f32 * 0.2;
        let night = self.scene.stars > 0.0;
        let ink = if night { mix(self.scene.sky[2], self.scene.foam, 0.42) } else { mix(self.scene.sky[0], rgb(0x14161F), 0.6) };
        for goose in 0..count {
            // One arm of the V is longer, and nobody keeps the line exactly.
            let place = (goose + 1) / 2;
            let arm = if goose % 2 == 0 { 1.0 } else { -0.75 };
            let stray = (self.time * 0.5 + goose as f32 * 1.9).sin() * 0.7;
            let x = lead - place as f32 * 5.5 * unit + stray;
            let y = base + place as f32 * arm * 2.6 * unit + stray * 0.5;
            let lift = ((self.time * 5.0 + goose as f32 * 0.9).sin() * 1.3 * unit).round() as i32;
            if x < self.scene.clear * self.grid.columns as f32 + 3.0 {
                continue;
            }
            let (x, y) = (x.round() as i32, y.round() as i32);
            for (across, up) in [(-1, 0), (0, 0), (1, 0), (-2, lift), (2, lift)] {
                self.grid.put(x + across, y - up, ink);
            }
        }
    }

    fn fog(&mut self, layer: usize, water: i32) {
        let columns = self.grid.columns as f32;
        let deep = (self.grid.rows - water) as f32;
        let height = deep * (0.2 + layer as f32 * 0.04) + 1.5;
        let half = columns * 0.42;
        let span = columns + half * 2.0;
        let middle = (columns * (0.75 - layer as f32 * 0.2) + half + self.time * (1.2 + layer as f32 * 0.5)).rem_euclid(span) - half;
        let color = mix(self.scene.foam, self.scene.sky[3], 0.35);
        for column in ((middle - half) as i32).max(0)..=((middle + half) as i32).min(self.grid.columns - 1) {
            let along = column as f32 - middle;
            let ends = 1.0 - (along / half).powi(2);
            // Slow swells in the bank, so its top is never a straight line.
            let puff = 0.62 + 0.24 * (along / (9.0 * self.unit()) + layer as f32).sin() + 0.14 * (along / (3.7 * self.unit()) - self.time * 0.2).sin();
            let level = self.surface(layer, column as f32, water);
            let top = level - height * puff * ends;
            for row in top as i32..=(level + height * 0.35) as i32 {
                let inside = ((row as f32 - top) / height * 1.6).min((level + height * 0.35 - row as f32) / height * 2.2);
                self.glaze(column, row, color, inside * ends * 1.1, 0.55);
            }
        }
    }

    fn fireworks(&mut self, water: i32) {
        let columns = self.grid.columns as f32;
        // Clear of the greeting on Home and of the cover on the Stage.
        let left = (self.scene.clear.clamp(0.0, 0.8) + 0.06).max(0.36) * columns;
        let (room, sky) = (columns * 0.94 - left, water as f32);
        let bass = self.band(0.0..0.15).clamp(0.0, 1.0);
        for shell in 0..3 {
            let seed = 200 + shell;
            let lasts = 3.6;
            let Some((along, turn)) = event(self.time, 5.2 + shell as f32 * 1.3, lasts, seed) else { continue };
            let pick = |what: i32| noise(turn, what, seed);
            let (burst_x, burst_y) = (left + pick(1) * room, sky * (0.16 + pick(2) * 0.26));
            let start_x = burst_x + (pick(3) - 0.5) * sky * 0.35;
            const RISE: f32 = 0.24;
            if along < RISE {
                for step in 0..6 {
                    let at = ((along - step as f32 * 0.012) / RISE).max(0.0);
                    let climb = 1.0 - (1.0 - at).powi(2);
                    let (x, y) = (start_x + (burst_x - start_x) * at, sky + (burst_y - sky) * climb);
                    self.glaze(x as i32, y as i32, WARM_WHITE, 2.0, 0.9 - step as f32 * 0.15);
                }
                continue;
            }
            let age = (along - RISE) / (1.0 - RISE);
            let reach = sky * (0.2 + pick(4) * 0.1 + bass * 0.03);
            // Each shell burns in one colour of the ramp, with white among it.
            let color = self.palette.ramp[(pick(5) * 3.0) as usize % 3];
            let count = ((reach * 3.4) as i32).clamp(16, 80);
            for spark in 0..count {
                let own = |what: i32| noise(spark + turn * 101, what, seed + 20);
                let angle = (spark as f32 + own(0)) / count as f32 * TAU;
                let far = if spark % 3 == 0 { 0.35 + own(1) * 0.4 } else { 0.8 + own(1) * 0.2 };
                let fade = (1.0 - age * (0.8 + own(2) * 0.4)).clamp(0.0, 1.0).sqrt();
                let paint = if spark % 5 == 0 { WARM_WHITE } else { color };
                for tail in 0..3 {
                    let age = (age - tail as f32 * 0.03).max(0.0);
                    let out = (1.0 - (-5.0 * age).exp()) * far * reach;
                    let (x, y) = (burst_x + angle.cos() * out, burst_y + angle.sin() * out + age * age * reach * 0.55);
                    self.glaze(x.round() as i32, y.round() as i32, paint, 2.0, fade * (1.0 - tail as f32 * 0.32));
                }
            }
            if age < 0.06 {
                self.glow(burst_x, burst_y, reach * 0.6, WARM_WHITE, 0.6);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::voyage::{LAYERS, Voyage};
    use crate::pixel::Grid;
    use crate::season::Dress;
    use crate::theme::{Accent, Palette};

    #[test]
    fn every_season_day_night_and_size_can_be_painted_without_panicking() {
        let palette = Palette::new(true, Accent::Ember.color());
        let hole = Color32::from_rgb(1, 2, 3);
        let loud = [1.0; 56];
        for (columns, rows) in [(280, 44), (40, 20), (3, 3)] {
            for season in [Season::Spring, Season::Summer, Season::Autumn, Season::Winter] {
                for night in [false, true] {
                    for step in 0..40 {
                        let mut scene = Voyage::at_hour(if night { 23.0 } else { 13.0 }, &palette);
                        scene.bars = &loud[..];
                        scene.clear = 0.25;
                        scene.dress = Dress { season: Some(season), occasion: Some(Occasion::Fireworks) };
                        let mut grid = Grid::filled(columns, rows, hole);
                        let water = (rows as f32 * scene.horizon) as i32;
                        let mut painter = Painter { scene: &scene, time: step as f32 * 1.7, palette: &palette, grid: &mut grid };
                        painter.season_sky(water);
                        for layer in 0..LAYERS {
                            painter.season_water(layer, water);
                        }
                        painter.season_front(water);
                    }
                }
            }
        }
    }
}
