//! What the season leaves on the window itself: snow, leaves, shoots or sand
//! that gather on the player. How deep depends on how much has been played
//! today, and the pointer brushes it off.

use super::*;
use crate::pixel::{Canvas, noise};
use crate::season::Occasion;
use crate::theme::mix;
use egui::{LayerId, Order, Pos2};
use std::f32::consts::TAU;

/// Side of a cell in points, and how many cells the deepest pile has.
const CELL: f32 = 3.0;
const DEEP: f32 = 8.0;
/// Pictures a second while something falls.
const PACE: f32 = 15.0;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[derive(Default)]
pub(super) struct Drifts {
    /// How much of each column has been brushed away, 0..1.
    brushed: Vec<f32>,
    /// Seconds played today when Vela started, and since.
    before: Option<f32>,
    heard: f32,
    /// The day those seconds belong to.
    day: i64,
    pointer: Option<Pos2>,
    puffs: Vec<Puff>,
    /// Where the page begins, right of the library.
    pub page: f32,
    /// How far Home is scrolled. Lights and icicles hang there and nowhere
    /// else, and move away with the page, so they never cover its words.
    pub hang: Option<f32>,
}

/// A bit knocked off the pile: place, speed, age and which one it is.
struct Puff {
    at: Vec2,
    speed: Vec2,
    age: f32,
    seed: i32,
}

/// 0 for a dusting, 1 for a day of listening.
fn depth(seconds: f32) -> f32 {
    0.16 + 0.84 * (1.0 - (-seconds.max(0.0) / 60.0 / 50.0).exp())
}

/// The outline of the pile, 0..1, the same every day.
fn outline(column: i32) -> f32 {
    let x = column as f32;
    let rough = noise(column / 2, 1, 301) * 0.12;
    (0.52 + 0.24 * (x / 23.0 + 0.8).sin() + 0.16 * (x / 9.1).sin() + 0.08 * (x / 4.3).sin() + rough).clamp(0.12, 1.0)
}

impl VelaApp {
    /// Snow, leaves and petals in the air, behind everything on the page.
    pub(super) fn draw_falling(&mut self, ui: &Ui, palette: &Palette) {
        let area = ui.max_rect();
        self.drifts.page = area.left();
        let Some(season) = self.dress().season.filter(|_| self.settings.season_settles) else { return };
        if self.player.is_playing() {
            let time = (ui.input(|i| i.time) as f32 * PACE).floor() / PACE;
            let mut canvas = Canvas::new(ui, area, CELL);
            let rows = canvas.rows;
            fall(&mut canvas, 0, rows, season, time, palette);
            canvas.paint(ui);
        }
    }

    pub(super) fn draw_drifts(&mut self, ui: &mut Ui, palette: &Palette) {
        let dress = self.dress();
        let Some(season) = dress.season.filter(|_| self.settings.season_settles) else { return };
        let playing = self.player.is_playing();
        let whole = ui.input(|i| i.viewport_rect());
        let ledge = whole.bottom() - player_bar::HEIGHT;
        let (dt, now) = ui.input(|i| (i.stable_dt.min(0.1), i.time as f32));
        let time = (now * PACE).floor() / PACE;
        let today = self.home.days_today() as f32;
        let state = &mut self.drifts;
        let hang = state.hang.take();
        let day = dates::day(dates::now());
        if state.before.is_some() && state.day != day {
            // Past midnight a new pile begins.
            state.before = Some(0.0);
            state.heard = 0.0;
        }
        state.day = day;
        let before = *state.before.get_or_insert(today);
        if playing {
            state.heard += dt;
        }
        let deep = depth(today.max(before + state.heard));

        let layer = LayerId::new(Order::Middle, egui::Id::unique("drifts"));
        let inner = ui.new_child(UiBuilder::new().layer_id(layer).max_rect(whole));
        let area = whole.with_max_y(ledge);
        let mut canvas = Canvas::new(&inner, area, CELL);
        let (columns, floor) = (canvas.columns, ((ledge - whole.top()) / canvas.cell).round() as i32);
        state.brushed.resize(columns.max(0) as usize, 0.0);

        // Brushing: what the pointer passes over comes off, and comes back
        // slowly while music plays.
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let moved = pointer != state.pointer;
        if let (Some(at), Some(from)) = (pointer, state.pointer)
            && moved
            && (ledge - (DEEP + 2.0) * CELL..ledge + CELL).contains(&at.y)
        {
            let column = ((at.x - whole.left()) / canvas.cell) as i32;
            let push = (at.x - from.x).clamp(-24.0, 24.0);
            for near in column - 6..=column + 6 {
                if let Some(gone) = usize::try_from(near).ok().and_then(|near| state.brushed.get_mut(near)) {
                    let reach = 1.0 - (near - column).abs() as f32 / 7.0;
                    let loose = outline(near) * deep * (1.0 - *gone) * DEEP;
                    if reach > 0.4 && loose > 1.5 && state.puffs.len() < 70 {
                        let pick = |what: i32| noise(near, what, (now * 60.0) as u32);
                        state.puffs.push(Puff {
                            at: vec2(near as f32, floor as f32 - loose),
                            speed: vec2(push * 0.9 + (pick(0) - 0.5) * 14.0, -10.0 - pick(1) * 16.0),
                            age: 0.0,
                            seed: near,
                        });
                    }
                    *gone = gone.max(reach.sqrt());
                }
            }
        }
        state.pointer = pointer;
        if playing {
            for gone in &mut state.brushed {
                *gone = (*gone - dt / 100.0).max(0.0);
            }
        }
        for puff in &mut state.puffs {
            puff.age += dt;
            puff.speed.y += 70.0 * dt;
            puff.at += puff.speed * dt;
        }
        state.puffs.retain(|puff| puff.age < 0.9 && puff.at.y < floor as f32);

        let height = |column: i32| {
            let gone = usize::try_from(column).ok().and_then(|at| state.brushed.get(at)).copied().unwrap_or(0.0);
            outline(column) * deep * DEEP * (1.0 - gone)
        };
        let bars = self.analyzer.bars();
        match season {
            Season::Winter => snow(&mut canvas, floor, palette, height),
            Season::Autumn => leaves(&mut canvas, floor, season, height),
            Season::Spring => shoots(&mut canvas, floor, season, time, height),
            Season::Summer => sand(&mut canvas, floor, height),
        }
        for puff in &state.puffs {
            let (x, y) = (puff.at.x as i32, puff.at.y as i32);
            canvas.put(x, y, bit(season, puff.seed, palette));
        }
        canvas.paint(&inner);
        if let Some(scrolled) = hang.filter(|_| !self.stage) {
            let below = area.with_min_y(whole.top() + topbar::HEIGHT);
            let mut canvas = Canvas::new(&inner, below, CELL);
            let head = -(scrolled / canvas.cell).round() as i32;
            // Over the page only: the library has its tabs up there.
            let from = ((state.page - whole.left()) / canvas.cell).ceil() as i32;
            if season == Season::Winter {
                icicles(&mut canvas, head, from, deep, palette);
            }
            if matches!(dress.occasion, Some(Occasion::Lights | Occasion::Fireworks)) {
                garland(&mut canvas, head, from, time, bars);
            }
            canvas.paint(&inner);
        }
        if !state.puffs.is_empty() {
            ui.ctx().request_repaint();
        } else if playing {
            ui.ctx().request_repaint_after(Duration::from_secs_f32(1.0 / PACE));
        }
    }
}

/// The colour of one loose bit.
fn bit(season: Season, seed: i32, palette: &Palette) -> Color32 {
    let ramp = season.ramp();
    let pick = noise(seed, 5, 310);
    match season {
        Season::Winter if palette.dark => rgb(0xF4F8FF),
        Season::Winter => rgb(0xA9C6DE),
        Season::Autumn => ramp[(pick * 4.0) as usize % 4],
        Season::Spring => [rgb(0xF7B7CB), rgb(0xFBE3E8), rgb(0xF08FB0)][(pick * 3.0) as usize % 3],
        Season::Summer => [rgb(0xE9CF98), rgb(0xD9B877)][(pick * 2.0) as usize % 2],
    }
}

fn snow(canvas: &mut Canvas, floor: i32, palette: &Palette, height: impl Fn(i32) -> f32) {
    // On a pale page the snow needs an edge to be seen.
    let (body, edge, shade) = if palette.dark {
        (rgb(0xE6EEF8), rgb(0xFFFFFF), rgb(0xA9C1DC))
    } else {
        (rgb(0xFFFFFF), rgb(0x9DBAD3), rgb(0xD3E2EF))
    };
    for column in 0..canvas.columns {
        // A dusting is patchy; only a real pile has an even edge.
        let deep = height(column);
        let tall = (deep + (noise(column, 3, 303) - 0.5) * (2.4 - deep).max(0.0)).round() as i32;
        if tall <= 0 {
            continue;
        }
        canvas.block(column, floor - tall, 1, tall, body);
        canvas.put(column, floor - tall, edge);
        // Shadow along the foot and on the side away from the light.
        if tall > 2 {
            canvas.put(column, floor - 1, shade);
            if height(column + 1).round() as i32 + 1 < tall || (tall > 4 && (column + tall) % 2 == 0) {
                canvas.put(column, floor - 2, shade);
            }
        }
    }
}

fn icicles(canvas: &mut Canvas, head: i32, from: i32, deep: f32, palette: &Palette) {
    let (light, dark) = if palette.dark { (rgb(0xDDEBF8), rgb(0x86ABD0)) } else { (rgb(0xB5D0E6), rgb(0x7FA6C8)) };
    for spot in from / 5 + 1..canvas.columns / 5 {
        let pick = |what: i32| noise(spot, what, 320);
        // They come in groups, with bare stretches between.
        let group = (spot as f32 / 4.7).sin() + (spot as f32 / 11.0 + 2.0).sin();
        if group < 0.35 {
            continue;
        }
        let column = spot * 5 + (pick(0) * 4.0) as i32;
        let long = ((1.0 + pick(1) * 4.0) * deep * group.min(1.3)) as i32 + 1;
        if long < 3 {
            continue;
        }
        canvas.block(column - 1, head, 3, 1, light);
        canvas.block(column, head, 1, long, light);
        if long > 3 {
            canvas.block(column + 1, head, 1, long / 2, dark);
        }
    }
}

/// Lamps on a wire under the top bar, each lit by its part of the song.
fn garland(canvas: &mut Canvas, head: i32, from: i32, time: f32, bars: &[f32]) {
    const SPAN: i32 = 44;
    for column in from..canvas.columns {
        let along = (column % SPAN) as f32 / SPAN as f32;
        let sag = (along * (1.0 - along) * 4.0 * 3.0).round() as i32;
        canvas.put(column, head + sag, rgb(0x2F4A3A));
        if column % 11 != 5 {
            continue;
        }
        let lamp = column / 11;
        let level = if bars.is_empty() { 0.0 } else { bars[(lamp * 7) as usize % bars.len()] };
        let glow = (0.5 + 0.18 * (time * 1.3 + lamp as f32 * 2.1).sin() + level * 0.6).min(1.0);
        let color = [rgb(0xFFC04A), rgb(0xF0503C), rgb(0x4FC98A), rgb(0x5AA2FF)][lamp as usize % 4];
        let halo = theme::alpha(color, 0.28 * glow);
        canvas.block(column - 1, head + sag + 1, 4, 4, halo);
        canvas.block(column, head + sag + 1, 2, 1, rgb(0x2F4A3A));
        canvas.block(column, head + sag + 2, 2, 2, mix(mix(color, rgb(0x14161F), 0.5), mix(color, Color32::WHITE, 0.25), glow));
    }
}

const LEAVES: [&[&str]; 4] = [&[".a.", "aba", ".b."], &["aa.", ".bb"], &[".aa", "ab."], &["a.a", ".b.", "a.."]];

fn leaf(canvas: &mut Canvas, column: i32, row: i32, seed: i32, season: Season) {
    let ramp = season.ramp();
    let tone = (noise(seed, 5, 310) * 4.0) as usize % 4;
    canvas.sprite(column, row, LEAVES[seed as usize % 4], |code| match code {
        b'a' => Some(ramp[tone]),
        b'b' => Some(mix(ramp[tone], ramp[4], 0.45)),
        _ => None,
    });
}

fn leaves(canvas: &mut Canvas, floor: i32, season: Season, height: impl Fn(i32) -> f32) {
    let ramp = season.ramp();
    for column in 0..canvas.columns {
        let tall = (height(column) - 1.5).round() as i32;
        for up in 0..tall {
            let tone = 2 + (noise(column / 2, up, 331) * 3.0) as usize % 3;
            canvas.put(column, floor - 1 - up, mix(ramp[tone], ramp[4], 0.35));
        }
    }
    // Whole leaves lie on top.
    for spot in 0..canvas.columns / 2 {
        let column = spot * 2 + (noise(spot, 1, 332) * 2.0) as i32;
        let tall = height(column + 1);
        if tall > 0.9 + noise(spot, 2, 332) * 1.4 {
            leaf(canvas, column, floor - (tall.round() as i32).max(2) - 1 + (noise(spot, 3, 332) * 2.0) as i32, spot, season);
        }
    }
}

fn shoots(canvas: &mut Canvas, floor: i32, season: Season, time: f32, height: impl Fn(i32) -> f32) {
    let ramp = season.ramp();
    for column in 0..canvas.columns {
        let pick = |what: i32| noise(column, what, 340);
        let tall = height(column);
        // Grass first, and then stems that flower.
        let grass = (tall * (0.25 + 0.4 * pick(0))).round() as i32;
        canvas.block(column, floor - grass, 1, grass, if pick(1) > 0.5 { ramp[2] } else { ramp[3] });
        if column % 5 != (pick(2) * 2.0) as i32 || tall < 2.6 {
            continue;
        }
        let stem = (tall * (0.9 + pick(3) * 0.6)).round() as i32;
        let lean = ((time * 0.8 + column as f32 * 0.21).sin() * 0.9).round() as i32;
        for up in 0..stem {
            canvas.put(column + if up * 2 > stem { lean } else { 0 }, floor - 1 - up, ramp[3]);
        }
        let (x, y) = (column + lean, floor - stem - 1);
        let petal = [rgb(0xF7B7CB), rgb(0xFFF3D6), rgb(0xB9A5F0), rgb(0xF08FB0)][(pick(4) * 4.0) as usize % 4];
        if tall > 3.6 {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                canvas.put(x + dx, y + dy, petal);
            }
            canvas.put(x, y, rgb(0xF2B53C));
        } else {
            canvas.put(x, y, petal);
        }
    }
}

fn sand(canvas: &mut Canvas, floor: i32, height: impl Fn(i32) -> f32) {
    for column in 0..canvas.columns {
        let tall = (height(column) * 0.62).round() as i32;
        for up in 0..tall {
            let grain = noise(column, up, 350);
            let color = if up + 1 == tall {
                rgb(0xF6E3B4)
            } else if grain > 0.86 {
                rgb(0xB98F55)
            } else {
                rgb(0xE3C688)
            };
            canvas.put(column, floor - 1 - up, color);
        }
    }
    // Things the tide left, once there is enough to lie on.
    const FINDS: [&[&str]; 3] =
        [&["..s..", "sssss", ".sSs.", "s...s"], &[".pp.", "pPpP", ".pP."], &["g.g..", ".gg.g", "..gg."]];
    for spot in 0..canvas.columns / 46 {
        let column = spot * 46 + (noise(spot, 1, 351) * 34.0) as i32;
        let tall = height(column + 2) * 0.62;
        if tall > 1.4 {
            let find = FINDS[(noise(spot, 2, 351) * 3.0) as usize % 3];
            canvas.sprite(column, floor - tall.round() as i32 - find.len() as i32 + 1, find, |code| match code {
                b's' => Some(rgb(0xF0764F)),
                b'S' => Some(rgb(0xFFB08A)),
                b'p' => Some(rgb(0xFBE6DC)),
                b'P' => Some(rgb(0xE3A79A)),
                b'g' => Some(rgb(0x3F8F6B)),
                _ => None,
            });
        }
    }
}

/// A few bits in the air.
fn fall(canvas: &mut Canvas, head: i32, floor: i32, season: Season, time: f32, palette: &Palette) {
    let room = (floor - head).max(1) as f32;
    let across = canvas.columns as f32 + 12.0;
    let (every, speed, sway) = match season {
        Season::Winter => (1100.0, 9.0, 2.0),
        Season::Autumn => (4200.0, 8.0, 7.0),
        Season::Spring => (3800.0, 6.0, 6.0),
        Season::Summer => (5200.0, -3.0, 5.0),
    };
    let count = (across * room / every).clamp(4.0, 90.0) as i32;
    for index in 0..count {
        let pick = |what: i32| noise(index, what, 360);
        let swing = time * (0.5 + pick(3) * 0.6) + pick(4) * TAU;
        let x = (pick(0) * across + time * (1.0 + pick(5) * 2.5)).rem_euclid(across) - 6.0 + swing.sin() * sway * (0.5 + pick(6));
        let y = head as f32 + (pick(1) * room + time * speed * (0.6 + pick(2) * 0.8)).rem_euclid(room);
        let (column, row) = (x.round() as i32, y.round() as i32);
        let ends = ((y - head as f32) / 8.0).min((floor as f32 - y) / 6.0).clamp(0.0, 1.0);
        match season {
            Season::Autumn if ends >= 1.0 => leaf(canvas, column, row, index * 4 + (swing / 1.6).rem_euclid(4.0) as i32, season),
            Season::Summer => canvas.put(column, row, theme::alpha(rgb(0xFFF3C4), 0.6 * ends * (0.5 + 0.5 * swing.cos()))),
            _ => {
                let side = if season == Season::Spring && swing.sin() > 0.0 { 2 } else { 1 };
                canvas.block(column, row, side, 1, theme::alpha(bit(season, index, palette), (0.35 + pick(7) * 0.4) * ends));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pile_grows_with_the_day_and_never_past_full() {
        let day: Vec<f32> = (0..24).map(|hour| depth(hour as f32 * 3600.0)).collect();
        assert!(day.windows(2).all(|pair| pair[0] < pair[1] || pair[1] > 0.99));
        assert!(day[0] > 0.0 && day[23] <= 1.0);
        assert!((0..2000).all(|column| (0.0..=1.0).contains(&outline(column))));
    }
}
