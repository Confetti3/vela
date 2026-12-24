//! Home: the voyage under today's sky, four blocks for the things only Vela
//! does, then rows made from the library itself.

use super::pages::{Card, SECTION, SECTION_GAP};
use super::voyage::Voyage;
use super::*;
use crate::icons::{self, Icon};
use crate::parts::Part;
use crate::pixel;
use egui::{ScrollArea, Sense};

/// Weeks shown in the Logbook block.
const WEEKS: usize = 26;
const INK: Color32 = Color32::from_rgb(14, 16, 22);
const CREAM: Color32 = Color32::from_rgb(245, 241, 228);

pub(super) struct Mix {
    pub name: String,
    pub detail: String,
    pub tracks: Vec<usize>,
}

#[derive(Default)]
pub(super) struct HomeData {
    tiles: Vec<Page>,
    pub mixes: Vec<Mix>,
    albums: Vec<usize>,
    artists: Vec<usize>,
    lost: Vec<usize>,
    recent: Vec<usize>,
    /// Seconds heard per day, ending today.
    days: Vec<u32>,
}

impl HomeData {
    /// Seconds heard so far today.
    pub(super) fn days_today(&self) -> u32 {
        self.days.last().copied().unwrap_or(0)
    }

    pub(super) fn build(app: &VelaApp) -> Self {
        let now = dates::now();
        let today = dates::day(now) as u64;

        let mut opened: Vec<(&String, &i64)> = app.last_opened.iter().collect();
        opened.sort_by_key(|(key, at)| (-**at, *key));
        let mut tiles: Vec<Page> = Vec::new();
        let known = |page: &Page| match page {
            Page::Playlist(key) => app.playlist(key).is_some(),
            Page::Album(key) => app.shelf.album(key).is_some(),
            Page::Artist(name) => app.shelf.artist(name).is_some(),
            Page::Folder(path) => app.shelf.folders.find(path).is_some(),
            _ => false,
        };
        let pins = app.settings.pins.iter().chain(opened.iter().map(|(key, _)| *key));
        let mut lists: Vec<&Playlist> = app.playlists.iter().collect();
        lists.sort_by_key(|playlist| {
            std::cmp::Reverse(playlist.added.iter().flatten().copied().max())
        });
        for page in pins
            .filter_map(|key| Page::parse(key))
            .chain(lists.iter().map(|p| Page::Playlist(p.key.clone())))
        {
            if known(&page) && !tiles.contains(&page) {
                tiles.push(page);
            }
            if tiles.len() == 8 {
                break;
            }
        }

        // Artists weighted by what is actually played, then by what is liked.
        let weight = |artist: usize| app.shelf.artists[artist].tracks.iter().map(|track| app.fondness(*track)).sum::<u64>();
        let mut artists: Vec<usize> = (0..app.shelf.artists.len()).collect();
        artists.sort_by_cached_key(|artist| (std::cmp::Reverse(weight(*artist)), *artist));

        // Each mix starts from an artist the earlier mixes do not already
        // reach, so six mixes cover six corners of the library.
        let mut mixes: Vec<Mix> = Vec::new();
        for artist in artists.iter().take(60) {
            if mixes.len() == 6 {
                break;
            }
            let seeds = &app.shelf.artists[*artist].tracks;
            if seeds.len() < 2
                || mixes
                    .iter()
                    .any(|mix| seeds.iter().any(|seed| mix.tracks.contains(seed)))
            {
                continue;
            }
            let mut tracks: Vec<usize> = seeds.iter().take(6).copied().collect();
            tracks.extend(app.affinity.mix(seeds, 34, today));
            if tracks.len() < 15 {
                continue;
            }
            // Spread the seed artist through the list instead of opening
            // with six of their songs.
            let lead = seeds.len().min(6);
            let rest = tracks.split_off(lead);
            let mut spread = Vec::new();
            let mut rest = rest.into_iter();
            for seed in tracks {
                spread.push(seed);
                spread.extend(rest.by_ref().take(5));
            }
            spread.extend(rest);
            let mut others: Vec<&str> = Vec::new();
            for track in &spread {
                for other in &app.shelf.artists_of[*track] {
                    let name = app.shelf.artists[*other].name.as_str();
                    if other != artist && !others.contains(&name) {
                        others.push(name);
                    }
                }
            }
            others.truncate(3);
            mixes.push(Mix {
                name: format!("{} current", app.shelf.artists[*artist].name),
                detail: format!("With {}", others.join(", ")),
                tracks: spread,
            });
        }

        let mut albums: Vec<usize> = (0..app.shelf.albums.len()).collect();
        albums.sort_by_key(|album| std::cmp::Reverse(app.shelf.albums[*album].added));
        albums.truncate(16);

        // Liked songs that have gone longest without a play; a different
        // handful each day.
        let month = now - 30 * dates::DAY;
        let mut lost: Vec<usize> = app
            .liked_rows
            .iter()
            .copied()
            .filter(|track| app.plays[*track].1 < month && !app.missing(*track))
            .collect();
        lost.sort_by_key(|track| {
            let mixed = (*track as u64 ^ today.wrapping_mul(0x9E37_79B9)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            mixed >> 20
        });
        lost.truncate(12);

        let mut recent: Vec<usize> = Vec::new();
        for play in app.history.plays.iter().rev() {
            if let Some(track) = app.ids.get(&play.track)
                && !recent.contains(track)
                && app.playable(*track)
            {
                recent.push(*track);
            }
            if recent.len() == 12 {
                break;
            }
        }
        artists.truncate(16);
        // Whole weeks, so each row of the chart is one weekday.
        let mut days = vec![0; (WEEKS - 1) * 7 + dates::weekday(now) + 1];
        for play in &app.history.plays {
            let age = today as i64 - dates::day(play.at);
            if let Ok(age) = usize::try_from(age)
                && let Some(at) = (days.len() - 1).checked_sub(age)
            {
                days[at] += play.seconds;
            }
        }
        Self {
            tiles,
            mixes,
            albums,
            artists,
            lost,
            recent,
            days,
        }
    }
}

impl VelaApp {
    pub(super) fn draw_home(&mut self, ui: &mut Ui, palette: &Palette) {
        let page = ScrollArea::vertical()
            .id_salt("page-home")
            .content_margin(SHORE)
            .auto_shrink(false)
            .show(ui, |ui| {
                let top = ui.cursor().top();
                if self.settings.shows(Part::Sea) {
                    self.draw_harbour(ui, palette);
                }
                self.draw_blocks(ui, palette);
                if self.settings.shows(Part::Recent) {
                    self.draw_tiles(ui, palette);
                }
                self.home_section(ui, Part::Mixes, |app, ui| {
                    let mix = |(index, mix): (usize, &Mix)| Card {
                        page: Page::Mix(index),
                        title: mix.name.clone(),
                        detail: mix.detail.clone(),
                        covers: Vec::new(),
                        round: false,
                    };
                    let mixes = app.home.mixes.iter().enumerate().map(mix).collect();
                    app.draw_shelf(ui, "Today's currents", None, mixes, palette);
                });
                self.home_section(ui, Part::Lately, |app, ui| {
                    app.draw_song_shelf(ui, "Played lately", &app.home.recent.clone(), palette);
                });
                self.home_section(ui, Part::Fresh, |app, ui| {
                    let albums = app.home.albums.iter().map(|album| app.album_card(*album)).collect();
                    app.draw_shelf(ui, "New in your library", Some(Page::Albums), albums, palette);
                });
                self.home_section(ui, Part::Lost, |app, ui| {
                    app.draw_song_shelf(ui, "Lost at sea: liked, not played lately", &app.home.lost.clone(), palette);
                });
                self.home_section(ui, Part::Artists, |app, ui| {
                    let artists = app.home.artists.iter().map(|artist| app.artist_card(*artist)).collect();
                    app.draw_shelf(ui, "Your artists", Some(Page::Artists), artists, palette);
                });
                if ui.cursor().top() == top {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("Home is empty.").color(palette.muted));
                        ui.add_space(14.0);
                        if widgets::button(ui, Some(Icon::LayoutGrid), "Choose what to show", false, palette).clicked() {
                            self.open_view(parts::Spot::Button);
                        }
                    });
                }
                ui.add_space(36.0);
            });
        self.drifts.hang = Some(page.state.clamped_offset().y);
    }

    /// A titled part of Home. A right click on its heading hides it.
    fn home_section(&mut self, ui: &mut Ui, part: Part, draw: impl FnOnce(&mut Self, &mut Ui)) {
        if !self.settings.shows(part) {
            return;
        }
        // Under what is drawn next, so the heading's own button still works.
        let top = ui.cursor().min;
        let heading = Rect::from_min_size(top + vec2(0.0, SECTION_GAP), vec2(ui.available_width(), SECTION));
        let heading = ui.interact(heading, ui.scope_id().with(part), Sense::CLICK);
        draw(self, ui);
        if ui.cursor().top() > top.y {
            self.part_menu(&heading, Some(part));
        }
    }

    /// The sea under the current sky. The boat is as far across as the song.
    fn draw_harbour(&mut self, ui: &mut Ui, palette: &Palette) {
        let window = ui.clip_rect().height();
        let height = match self.settings.sea_height {
            0.0 => (window * 0.32).clamp(150.0, 260.0),
            chosen => chosen.clamp(120.0, (window - 60.0).max(120.0)),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let visual = self.paint_scene(ui, rect, palette);
        self.listen(ui, Duration::from_millis(50));
        if !visual {
            let sea = self.touch_sea(ui, rect);
            self.part_menu(&sea, Some(Part::Sea));
        }
        let edge = rect.with_min_y(rect.bottom() - 1.0);
        let grip = widgets::grip(ui, edge, "sea-edge", "Height of the sea", palette);
        if let Some(at) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
            self.settings.sea_height = (at.y - rect.top()).clamp(120.0, (window - 60.0).max(120.0));
        }
        if grip.drag_stopped() {
            self.persist();
        }
        let duration = self.duration();
        let mut scene = Voyage::at_hour(dates::clock(), palette);
        scene.bars = self.analyzer.lively();
        scene.dress = self.dress();
        scene.mate = self.aboard();
        scene.touches = &self.touches;
        scene.time = ui.input(|i| i.time) as f32;
        scene.progress = if self.current().is_none() {
            0.42
        } else if duration > 0.0 {
            self.position() / duration
        } else {
            0.0
        };
        let area = content_rect(ui);
        let y = rect.top() + height * 0.26;
        let greeting = dates::greeting();
        let greeting = if greeting.ends_with('?') { greeting.to_owned() } else { format!("{greeting}.") };
        let size = if area.width() > 620.0 { 44.0 } else { 33.0 };
        let detail = format!(
            "{}  /  {} aboard",
            dates::today(),
            widgets::count(self.files.len(), "song")
        );
        if visual {
            pages::plate(ui, pos2(area.left(), y), &greeting, theme::display(size), palette.text, area.width(), palette);
            let at = pos2(area.left(), y + size * 0.5 + 18.0);
            pages::plate(ui, at, &detail.to_uppercase(), theme::label(), palette.secondary, area.width(), palette);
            widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
            return;
        }
        let words = widgets::galley(ui, &greeting, theme::display(size), CREAM, area.width());
        scene.clear = (area.left() - rect.left() + words.size().x + 16.0) / rect.width();
        let cell = (rect.width() / 280.0).max(4.0).round();
        scene.paint(ui, rect, cell, palette);
        ui.painter()
            .galley(pos2(area.left(), (y - words.size().y / 2.0).round()), words, CREAM);
        widgets::caption(ui, pos2(area.left(), y + size * 0.5 + 18.0), &detail, CREAM, area.width());
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    /// Drift, the Sky, the Logbook and Liked Songs as blocks of colour.
    fn draw_blocks(&mut self, ui: &mut Ui, palette: &Palette) {
        let across = ui.available_width();
        let mut blocks = vec![Part::Drift, Part::Sky, Part::Logbook, Part::Likes];
        blocks.retain(|part| self.settings.shows(*part));
        // Four go in two rows when there is no room for one.
        let columns = if blocks.len() == 4 && across <= 900.0 { 2 } else { blocks.len().max(1) };
        let height = 168.0;
        let rows = blocks.len().div_ceil(columns);
        let (body, _) =
            ui.allocate_exact_size(vec2(across, rows as f32 * height), Sense::hover());
        let width = across / columns as f32;
        let streak = self.home.days.iter().rev().take(7).filter(|seconds| **seconds > 0).count();
        let logged = match streak {
            0 => "No entries this week".to_owned(),
            days => format!("{days} of the last 7 days"),
        };
        let liked = widgets::count(self.liked_rows.len(), "song");
        for (index, part) in blocks.into_iter().enumerate() {
            let (name, line, fill, ink, page) = match part {
                Part::Drift => ("Drift", "Set sail, no list needed", palette.accent, palette.accent_text, None),
                Part::Sky => ("Sky", "Your artists as stars", Color32::from_rgb(17, 21, 43), CREAM, Some(Page::Sky)),
                Part::Logbook => ("Logbook", logged.as_str(), palette.surface, palette.text, Some(Page::Logbook)),
                _ => ("Liked", liked.as_str(), palette.ramp[4], CREAM, Some(Page::Liked)),
            };
            let min = pos2(
                body.left() + (index % columns) as f32 * width,
                body.top() + (index / columns) as f32 * height,
            );
            let cell = Rect::from_min_size(min, vec2(width - 1.0, height - 1.0));
            let response = ui.interact(cell, ui.scope_id().with(("block", part)), Sense::click());
            widgets::describe(&response, egui::Role::Button, name);
            let lit = response.hovered() || response.has_focus();
            ui.painter().rect_filled(cell, 0.0, fill);
            match part {
                Part::Drift => self.paint_drift_block(ui, cell, palette),
                Part::Sky => self.paint_sky_block(ui, cell, palette),
                Part::Logbook => self.paint_log_block(ui, cell, palette),
                _ => paint_heart_block(ui, cell, palette),
            }
            for (y, words, font) in [
                (28.0, name.to_owned(), theme::display(22.0)),
                (54.0, line.to_uppercase(), theme::label()),
            ] {
                let words = widgets::galley(ui, &words, font, ink, cell.width() - 36.0);
                let min = pos2(cell.left() + 20.0, (cell.top() + y - words.size().y / 2.0).round());
                let block = Rect::from_min_size(min, words.size());
                ui.painter().rect_filled(block.expand2(vec2(6.0, 4.0)), 0.0, fill);
                ui.painter().galley(min, words, ink);
            }
            widgets::vline(ui, cell, cell.right(), palette);
            widgets::hline(ui, cell, cell.bottom(), palette);
            if lit {
                pixel::handles(ui, cell.shrink(5.0), ink);
            }
            if part == Part::Likes {
                egui::Popup::context_menu(&response).show(|ui| {
                    self.page_menu(ui, &Page::Liked, palette);
                    self.hide_item(ui, part, palette);
                });
            } else {
                self.part_menu(&response, Some(part));
            }
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if let Some(page) = page {
                    self.act(Action::Open(page));
                } else {
                    let from = if self.home.recent.is_empty() { &self.liked_rows } else { &self.home.recent };
                    let mut seeds: Vec<usize> = from.iter().take(12).copied().collect();
                    if seeds.is_empty() && !self.files.is_empty() {
                        seeds.push(self.files[seed() as usize % self.files.len()]);
                    }
                    self.act(Action::DriftFrom(seeds));
                }
            }
        }
    }

    fn paint_drift_block(&self, ui: &Ui, cell: Rect, palette: &Palette) {
        // Rows of swell in the ramp, with the boat riding on them.
        let mut canvas = pixel::Canvas::new(ui, cell, 5.0);
        let (columns, rows) = (canvas.columns, canvas.rows);
        let boat = &pixel::BOAT;
        let left = columns - boat[0].len() as i32 - 4;
        let water = rows - 9;
        canvas.sprite(left, water - boat.len() as i32, boat, |code| match code {
            b'w' => Some(CREAM),
            b'm' => Some(palette.ramp[0]),
            b'f' | b'k' | b'h' => Some(INK),
            _ => None,
        });
        for (layer, color) in [palette.ramp[3], palette.ramp[4]].into_iter().enumerate() {
            let layer = layer as i32;
            for column in 0..columns {
                let roll = ((column + layer * 9) as f32 * 0.32).sin() * 1.2;
                let top = water + layer * 4 + roll.round() as i32;
                canvas.block(column, top, 1, rows - top, color);
            }
        }
        canvas.paint(ui);
    }

    /// The real chart, small.
    fn paint_sky_block(&mut self, ui: &Ui, cell: Rect, palette: &Palette) {
        let playing: Vec<usize> = self
            .current()
            .map(|track| self.shelf.artists_of[track].clone())
            .unwrap_or_default();
        let ready = self.sky.ready();
        let mut canvas = pixel::Canvas::new(ui, cell, 3.0);
        if !ready {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
            return;
        }
        let (columns, rows) = (canvas.columns as f32, canvas.rows as f32);
        for (star, [x, y]) in self.sky.points().iter().enumerate() {
            let at = ((0.60 + x * 0.40) * columns, (0.62 + y * 0.52) * rows);
            let songs = self.shelf.artists[star].tracks.len();
            let color = sky::star_color(star, true);
            let (column, row) = (at.0 as i32, at.1 as i32);
            if playing.contains(&star) {
                canvas.block(column - 1, row, 3, 1, palette.ramp[0]);
                canvas.block(column, row - 1, 1, 3, palette.ramp[0]);
            } else if songs > 9 {
                canvas.block(column, row, 2, 2, color);
            } else {
                canvas.put(column, row, theme::alpha(color, 0.4 + 0.12 * songs.min(5) as f32));
            }
        }
        canvas.paint(ui);
    }

    /// Half a year of days, a week to each column.
    fn paint_log_block(&self, ui: &Ui, cell: Rect, palette: &Palette) {
        let days = &self.home.days;
        let step = ((cell.height() - 86.0) / 7.0).floor();
        let weeks = ((cell.width() - 40.0) / step).floor().clamp(1.0, WEEKS as f32) as usize;
        let most = days.iter().copied().max().unwrap_or(0).max(1);
        let last = days.len().div_ceil(7);
        for (day, seconds) in days.iter().enumerate() {
            let week = last - 1 - day / 7;
            if week >= weeks {
                continue;
            }
            let min = pos2(
                cell.right() - 16.0 - (week + 1) as f32 * step,
                cell.bottom() - 14.0 - step * 7.0 + (day % 7) as f32 * step,
            );
            let color = if *seconds == 0 {
                palette.surface_raised
            } else {
                heat(*seconds as f32 / most as f32, palette)
            };
            ui.painter()
                .rect_filled(Rect::from_min_size(min, vec2(step - 2.0, step - 2.0)), 0.0, color);
        }
    }

    fn draw_tiles(&mut self, ui: &mut Ui, palette: &Palette) {
        let across = ui.available_width();
        // Two or four, so the eight tiles always fill their rows.
        let columns = if across > 900.0 { 4 } else { 2 };
        let width = across / columns as f32;
        let tiles = self.home.tiles.clone();
        let height = 60.0;
        let rows = tiles.len().div_ceil(columns);
        let (body, _) = ui.allocate_exact_size(vec2(across, rows as f32 * height), Sense::hover());
        for (index, page) in tiles.iter().enumerate() {
            let min = pos2(
                body.left() + (index % columns) as f32 * width,
                body.top() + (index / columns) as f32 * height,
            );
            let rect = Rect::from_min_size(min, vec2(width - 1.0, height - 1.0));
            let key = page.key();
            let name = self.page_name(page);
            let response = ui.interact(rect, ui.scope_id().with(("tile", &key)), Sense::click());
            widgets::describe(&response, egui::Role::Button, &name);
            let hovered = ui.rect_contains_pointer(rect);
            if hovered || response.has_focus() {
                ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            }
            let art = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
            let covers = self.covers_of(&self.tracks_of(page));
            self.paint_covers(ui, art, &covers);
            if matches!(page, Page::Artist(_)) {
                pixel::notch(ui, art, palette.background);
            }
            let here = self.origin.key == key;
            let playing = here && self.player.is_playing();
            let color = if here { palette.accent } else { palette.text };
            let space = rect.right() - art.right() - 14.0 - 62.0;
            let y = rect.center().y;
            let count = widgets::count(self.tracks_of(page).len(), "song");
            widgets::text(ui, pos2(art.right() + 14.0, y - 9.0), &name, theme::bold(14.0), color, space);
            widgets::caption(ui, pos2(art.right() + 14.0, y + 11.0), &count, palette.muted, space);
            widgets::vline(ui, rect, rect.right(), palette);
            widgets::hline(ui, rect.with_max_x(rect.right() + 1.0), rect.bottom(), palette);
            egui::Popup::context_menu(&response).show(|ui| self.page_menu(ui, page, palette));
            let mut opened = response.clicked();
            if hovered {
                let side = rect.height();
                let at = pos2(rect.right() - side / 2.0, y);
                if widgets::play_button(ui, at, side, playing, true, ("tile-play", &key), palette).clicked()
                {
                    opened = false;
                    self.act(if here { Action::Toggle } else { Action::PlayPage(page.clone()) });
                }
            } else if here {
                widgets::playing_bars(ui, pos2(rect.right() - 28.0, y), playing, palette.accent);
            }
            if opened {
                self.act(Action::Open(page.clone()));
            }
        }
    }

    /// Songs in ruled columns of three, played as one list.
    fn draw_song_shelf(&mut self, ui: &mut Ui, title: &str, tracks: &[usize], palette: &Palette) {
        if tracks.is_empty() {
            return;
        }
        self.section_title(ui, title, palette);
        let across = ui.available_width();
        let columns = (across / 330.0).floor().clamp(1.0, 4.0) as usize;
        let shown = tracks.len().min(columns * 3);
        let width = across / columns as f32;
        let height = 60.0;
        let rows = shown.div_ceil(columns);
        let (body, _) = ui.allocate_exact_size(vec2(across, rows as f32 * height), Sense::hover());
        for (index, track) in tracks.iter().take(shown).copied().enumerate() {
            let min = pos2(
                body.left() + (index % columns) as f32 * width,
                body.top() + (index / columns) as f32 * height,
            );
            let rect = Rect::from_min_size(min, vec2(width - 1.0, height - 1.0));
            let id = ui.scope_id().with((title, track));
            let response = ui.interact(rect, id, Sense::click());
            let song = self.library.tracks[track].clone();
            widgets::describe(&response, egui::Role::Button, &format!("Play {}", song.title));
            let hovered = ui.rect_contains_pointer(rect);
            if hovered || response.has_focus() {
                ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
            }
            let art = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
            self.paint_cover(ui, art, &song.album_id);
            if hovered {
                ui.painter().rect_filled(art, 0.0, palette.accent);
                icons::paint(ui, Icon::PlayFilled, art.center(), 24.0, palette.accent_text);
            }
            let x = art.right() + 14.0;
            let space = rect.right() - x - 8.0;
            let color = if self.current() == Some(track) { palette.accent } else { palette.text };
            widgets::text(ui, pos2(x, rect.center().y - 9.5), &song.title, theme::medium(14.5), color, space);
            self.artist_links(ui, track, pos2(x, rect.center().y + 10.5), space, 13.0, palette.muted, title.len());
            widgets::vline(ui, rect, rect.right(), palette);
            widgets::hline(ui, rect.with_max_x(rect.right() + 1.0), rect.bottom(), palette);
            egui::Popup::context_menu(&response).show(|ui| self.track_menu(ui, &[track], None, palette));
            if response.clicked() {
                self.act(Action::Play {
                    tracks: tracks.to_vec(),
                    at: index,
                    origin: Origin { key: String::new(), name: title.split(':').next().unwrap_or(title).into() },
                    shuffle: false,
                });
            }
        }
    }
}

fn paint_heart_block(ui: &Ui, cell: Rect, palette: &Palette) {
    pixel::poster(
        ui,
        cell,
        5.0,
        1,
        &palette.ramp,
        palette.ramp[4],
        true,
    );
    let side = cell.height() * 0.62;
    let at = Rect::from_center_size(pos2(cell.right() - side * 0.72, cell.center().y), vec2(side, side));
    pixel::sprite(ui, at, &pixel::HEART, |code| (code == b'w').then_some(CREAM));
}

/// Deep for a little, bright for a lot.
pub(super) fn heat(share: f32, palette: &Palette) -> Color32 {
    let steps = [palette.ramp[4], palette.ramp[3], palette.ramp[2], palette.ramp[1], palette.ramp[0]];
    steps[((share.clamp(0.0, 1.0).powf(0.8) * 5.0).ceil() as usize).clamp(1, 5) - 1]
}
