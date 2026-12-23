//! The Logbook: what was played, when, and how much.

use super::*;
use crate::icons::{self, Icon};
use crate::widgets::Cell;
use egui::{Align2, ScrollArea, Sense};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Period {
    Week,
    #[default]
    Month,
    Year,
    All,
}

impl Period {
    const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Year, Self::All];
    fn label(self) -> &'static str {
        match self {
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::Year => "12 months",
            Self::All => "All time",
        }
    }
    fn days(self) -> i64 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Year => 365,
            Self::All => i64::MAX,
        }
    }
}

#[derive(Default)]
struct Summary {
    plays: usize,
    seconds: u64,
    songs: usize,
    streak: usize,
    /// Seconds heard in each hour of the day.
    hours: [u32; 24],
    /// The same, for each day of the week from Monday.
    week: [[u32; 24]; 7],
    /// Seconds heard per bucket, oldest first, and what the ends are called.
    timeline: Vec<u32>,
    top_songs: Vec<(usize, u32)>,
    top_artists: Vec<(usize, u32)>,
    top_albums: Vec<(usize, u32)>,
}

pub(super) struct LogbookState {
    pub dirty: bool,
    period: Period,
    summary: Summary,
}

impl Default for LogbookState {
    fn default() -> Self {
        Self {
            dirty: true,
            period: Period::default(),
            summary: Summary::default(),
        }
    }
}

/// Days in a row with a play, ending today or yesterday.
fn streak(days: &std::collections::BTreeSet<i64>, today: i64) -> usize {
    let mut day = if days.contains(&today) { today } else { today - 1 };
    let mut length = 0;
    while days.contains(&day) {
        length += 1;
        day -= 1;
    }
    length
}

fn ranked(counts: HashMap<usize, u32>, keep: usize) -> Vec<(usize, u32)> {
    let mut list: Vec<_> = counts.into_iter().collect();
    list.sort_by_key(|(index, count)| (std::cmp::Reverse(*count), *index));
    list.truncate(keep);
    list
}

impl VelaApp {
    fn summarise(&self, period: Period) -> Summary {
        let today = dates::day(dates::now());
        let mut summary = Summary::default();
        let days: std::collections::BTreeSet<i64> =
            self.history.plays.iter().map(|play| dates::day(play.at)).collect();
        summary.streak = streak(&days, today);
        let span = match period {
            Period::All => days.first().map_or(30, |first| (today - first + 1).max(30)),
            _ => period.days(),
        };
        let buckets = span.min(if period == Period::Week { 7 } else { 30 }) as usize;
        summary.timeline = vec![0; buckets];
        let (mut songs, mut artists, mut albums) = (HashMap::new(), HashMap::new(), HashMap::new());
        for play in &self.history.plays {
            let age = today - dates::day(play.at);
            if age >= span || age < 0 {
                continue;
            }
            summary.plays += 1;
            summary.seconds += u64::from(play.seconds);
            let hour = dates::hour(play.at) as usize % 24;
            summary.hours[hour] += play.seconds;
            summary.week[dates::weekday(play.at)][hour] += play.seconds;
            let bucket = buckets - 1 - (age * buckets as i64 / span) as usize;
            summary.timeline[bucket] += play.seconds;
            if let Some(track) = self.ids.get(&play.track) {
                *songs.entry(*track).or_insert(0) += 1;
                if let Some(album) = self.shelf.album_of[*track] {
                    *albums.entry(album).or_insert(0) += 1;
                }
                for artist in &self.shelf.artists_of[*track] {
                    *artists.entry(*artist).or_insert(0) += 1;
                }
            }
        }
        summary.songs = songs.len();
        summary.top_songs = ranked(songs, 10);
        summary.top_artists = ranked(artists, 12);
        summary.top_albums = ranked(albums, 12);
        summary
    }

    pub(super) fn draw_logbook(&mut self, ui: &mut Ui, palette: &Palette) {
        if std::mem::take(&mut self.logbook.dirty) {
            self.logbook.summary = self.summarise(self.logbook.period);
        }
        ScrollArea::vertical()
            .id_salt("page-logbook")
            .auto_shrink(false)
            .show(ui, |ui| {
                self.draw_banner(ui, "Logbook", "What you played, kept on this computer", palette);
                let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let width = (strip.width() / Period::ALL.len() as f32).min(170.0);
                for (index, period) in Period::ALL.into_iter().enumerate() {
                    let min = pos2(strip.left() + index as f32 * width, strip.top());
                    let rect = Rect::from_min_size(min, vec2(width - 1.0, strip.height() - 1.0));
                    let on = self.logbook.period == period;
                    let cell = Cell::new(period.label()).text(period.label()).active(on);
                    if cell.show(ui, rect, ("period", index), palette).clicked() {
                        self.logbook.period = period;
                        self.logbook.dirty = true;
                    }
                    widgets::vline(ui, strip, rect.right(), palette);
                }
                widgets::hline(ui, strip, strip.bottom() - 1.0, palette);
                if self.logbook.summary.plays == 0 {
                    self.draw_empty_log(ui, palette);
                } else {
                    self.draw_log(ui, palette);
                }
                ui.add_space(40.0);
            });
    }

    fn draw_empty_log(&mut self, ui: &mut Ui, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
        let center = rect.center();
        icons::paint(ui, Icon::ChartColumn, center - vec2(0.0, 46.0), 48.0, palette.accent);
        let title = if self.history.plays.is_empty() {
            "No entries yet."
        } else {
            "Nothing played in this time."
        };
        for (offset, text, font, color) in [
            (12.0, title, theme::display(22.0), palette.text),
            (42.0, "A song counts after 30 seconds. The log stays on this computer.", theme::regular(14.5), palette.muted),
        ] {
            ui.painter()
                .text(center + vec2(0.0, offset), Align2::CENTER_CENTER, text, font, color);
        }
        // The biggest artists in the library fill the page until then.
        let mut artists: Vec<usize> = (0..self.shelf.artists.len()).collect();
        artists.sort_by_key(|a| std::cmp::Reverse(self.shelf.artists[*a].tracks.len()));
        let cards = artists.iter().take(12).map(|a| self.artist_card(*a)).collect();
        self.draw_shelf(ui, "Most songs in your library", None, cards, palette);
    }

    fn draw_log(&mut self, ui: &mut Ui, palette: &Palette) {
        let area = content_rect(ui);
        let summary = std::mem::take(&mut self.logbook.summary);
        let across = ui.available_width();
        let (row, _) = ui.allocate_exact_size(vec2(across, 104.0), Sense::hover());
        let figures = [
            (widgets::format_total(summary.seconds), "listened"),
            (widgets::number(summary.plays), "plays"),
            (widgets::number(summary.songs), "different songs"),
            (widgets::count(summary.streak, "day"), "in a row"),
        ];
        let step = across / 4.0;
        for (index, (value, label)) in figures.iter().enumerate() {
            let left = row.left() + index as f32 * step;
            let x = if index == 0 { area.left() } else { left + 20.0 };
            let size = if step < 260.0 { 22.0 } else { 33.0 };
            widgets::text(ui, pos2(x, row.center().y - 12.0), value, theme::display(size), palette.text, left + step - x - 8.0);
            widgets::caption(ui, pos2(x, row.center().y + 22.0), label, palette.muted, left + step - x - 8.0);
            if index > 0 {
                widgets::vline(ui, row, left, palette);
            }
        }
        widgets::hline(ui, row, row.bottom() - 1.0, palette);

        let (charts, _) = ui.allocate_exact_size(vec2(across, 250.0), Sense::hover());
        let split = charts.right() - 270.0;
        self.draw_timeline(ui, charts.with_max_x(split), &summary, palette);
        draw_clock(ui, charts.with_min_x(split), &summary.hours, palette);
        widgets::vline(ui, charts, split, palette);
        widgets::hline(ui, charts, charts.bottom() - 1.0, palette);
        let (week, _) = ui.allocate_exact_size(vec2(across, 246.0), Sense::hover());
        draw_week(ui, week, &summary.week, palette);
        widgets::hline(ui, week, week.bottom() - 1.0, palette);

        self.section_title(ui, "Most played songs", palette);
        let list: Vec<usize> = summary.top_songs.iter().map(|(track, _)| *track).collect();
        let most = summary.top_songs.first().map_or(1, |(_, plays)| *plays).max(1);
        for (at, (track, plays)) in summary.top_songs.iter().enumerate() {
            self.draw_log_song(ui, at, *track, *plays, most, &list, palette);
        }
        let artists = summary
            .top_artists
            .iter()
            .map(|(artist, plays)| {
                let mut card = self.artist_card(*artist);
                card.detail = widgets::count(*plays as usize, "play");
                card
            })
            .collect();
        self.draw_shelf(ui, "Most played artists", None, artists, palette);
        let albums = summary
            .top_albums
            .iter()
            .map(|(album, plays)| {
                let mut card = self.album_card(*album);
                card.detail = widgets::count(*plays as usize, "play");
                card
            })
            .collect();
        self.draw_shelf(ui, "Most played albums", None, albums, palette);
        self.logbook.summary = summary;
    }

    fn draw_timeline(&self, ui: &Ui, rect: Rect, summary: &Summary, palette: &Palette) {
        let left = content_rect(ui).left() - ui.max_rect().left();
        let inner = Rect::from_min_max(rect.min + vec2(left, 52.0), rect.max - vec2(24.0, 42.0));
        widgets::caption(ui, pos2(inner.left(), rect.top() + 26.0), "Listening time", palette.secondary, inner.width());
        let most = summary.timeline.iter().copied().max().unwrap_or(1).max(1);
        let step = inner.width() / summary.timeline.len() as f32;
        let width = (step - 3.0).clamp(2.0, 40.0);
        let floors = (inner.height() / 10.0) as usize;
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p) && ui.clip_rect().contains(*p));
        for (index, seconds) in summary.timeline.iter().enumerate() {
            let x = inner.left() + index as f32 * step;
            let share = *seconds as f32 / most as f32;
            let lit = (share * floors as f32).ceil() as usize;
            let hovered = pointer.is_some_and(|p| p.x >= x && p.x < x + step);
            for floor in 0..lit.max(1) {
                let y = inner.bottom() - (floor + 1) as f32 * 10.0;
                let color = if lit == 0 {
                    palette.track_fill
                } else if hovered {
                    palette.text
                } else {
                    palette.ramp[4 - (floor * 5 / floors.max(1)).min(4)]
                };
                let block = Rect::from_min_size(pos2(x, y), vec2(width, 8.0));
                ui.painter().rect_filled(block, 0.0, color);
            }
            if hovered {
                let text = widgets::format_total(u64::from(*seconds));
                ui.painter().text(
                    pos2(inner.right(), rect.top() + 26.0),
                    Align2::RIGHT_CENTER,
                    text.to_uppercase(),
                    theme::label(),
                    palette.text,
                );
            }
        }
        let first = match self.logbook.period {
            Period::All => "First entry".to_owned(),
            period => format!("{} ago", period.label()),
        };
        for (x, align, text) in [
            (inner.left(), Align2::LEFT_CENTER, first.as_str()),
            (inner.right(), Align2::RIGHT_CENTER, "Today"),
        ] {
            ui.painter()
                .text(pos2(x, rect.bottom() - 22.0), align, text.to_uppercase(), theme::label(), palette.muted);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_log_song(
        &mut self,
        ui: &mut Ui,
        at: usize,
        track: usize,
        plays: u32,
        most: u32,
        list: &[usize],
        palette: &Palette,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        let response = ui.interact(rect, ui.scope_id().with(("log-song", at)), Sense::click());
        let song = self.library.tracks[track].clone();
        widgets::describe(&response, egui::Role::Button, &format!("Play {}", song.title));
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(rect, 0.0, palette.surface_raised);
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        let y = rect.center().y;
        ui.painter().text(
            pos2(rect.left() + 28.0, y),
            Align2::CENTER_CENTER,
            format!("{:02}", at + 1),
            theme::label(),
            palette.muted,
        );
        let art = Rect::from_min_size(pos2(rect.left() + 56.0, rect.top()), vec2(53.0, 53.0));
        self.paint_cover(ui, art, &song.album_id);
        let x = art.right() + 12.0;
        let bar_space = (rect.width() * 0.3).min(260.0);
        let width = rect.right() - x - bar_space - 80.0;
        widgets::text(ui, pos2(x, y - 9.0), &song.title, theme::medium(14.5), palette.text, width);
        self.artist_links(ui, track, pos2(x, y + 10.0), width, 13.0, palette.muted, ("log", at));
        let blocks = (bar_space / 9.0) as u32;
        let lit = (plays * blocks).div_ceil(most);
        for block in 0..blocks {
            let min = pos2(rect.right() - bar_space - 60.0 + block as f32 * 9.0, y - 5.0);
            let color = if block < lit {
                palette.ramp[(block * 5 / blocks).min(4) as usize]
            } else {
                palette.surface_raised
            };
            ui.painter()
                .rect_filled(Rect::from_min_size(min, vec2(7.0, 10.0)), 0.0, color);
        }
        ui.painter().text(
            pos2(rect.right() - 24.0, y),
            Align2::RIGHT_CENTER,
            plays.to_string(),
            theme::label(),
            palette.text,
        );
        egui::Popup::context_menu(&response).show(|ui| self.track_menu(ui, &[track], None, palette));
        if response.clicked() {
            self.act(Action::Play {
                tracks: list.to_vec(),
                at,
                origin: Origin {
                    key: String::new(),
                    name: "your most played".into(),
                },
                shuffle: false,
            });
        }
    }
}

/// Listening by hour on a 24-hour dial of blocks, midnight at the top.
fn draw_clock(ui: &Ui, rect: Rect, hours: &[u32; 24], palette: &Palette) {
    widgets::caption(ui, rect.min + vec2(20.0, 26.0), "Time of day", palette.secondary, 180.0);
    let center = rect.center() + vec2(0.0, 14.0);
    let most = hours.iter().copied().max().unwrap_or(1).max(1);
    let rings = 5;
    for (hour, seconds) in hours.iter().enumerate() {
        let angle = (hour as f32 + 0.5) / 24.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let direction = egui::Vec2::angled(angle);
        let lit = (*seconds as f32 / most as f32 * rings as f32).ceil() as usize;
        for ring in 0..rings {
            let at = center + direction * (34.0 + ring as f32 * 12.0);
            let at = pos2(at.x.round(), at.y.round());
            let color = if ring < lit { palette.ramp[4 - ring] } else { palette.surface_raised };
            let side = 6.0 + ring as f32;
            ui.painter()
                .rect_filled(Rect::from_center_size(at, vec2(side, side)), 0.0, color);
        }
    }
    for (offset, text) in [
        (vec2(0.0, -15.0), "0"),
        (vec2(15.0, 0.0), "6"),
        (vec2(0.0, 15.0), "12"),
        (vec2(-15.0, 0.0), "18"),
    ] {
        ui.painter()
            .text(center + offset, Align2::CENTER_CENTER, text, theme::label(), palette.muted);
    }
}

/// Every hour of the week, brighter where more was heard.
fn draw_week(ui: &Ui, rect: Rect, week: &[[u32; 24]; 7], palette: &Palette) {
    let left = content_rect(ui).left();
    widgets::caption(ui, pos2(left, rect.top() + 26.0), "Your week, hour by hour", palette.secondary, 300.0);
    let grid = Rect::from_min_max(pos2(left + 48.0, rect.top() + 50.0), rect.max - vec2(24.0, 36.0));
    let (width, height) = (grid.width() / 24.0, (grid.height() / 7.0).floor());
    let most = week.iter().flatten().copied().max().unwrap_or(1).max(1);
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| ui.clip_rect().contains(*p));
    for (day, hours) in week.iter().enumerate() {
        let name = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][day];
        let y = grid.top() + day as f32 * height;
        widgets::caption(ui, pos2(left, y + height / 2.0), name, palette.muted, 44.0);
        for (hour, seconds) in hours.iter().enumerate() {
            let min = pos2((grid.left() + hour as f32 * width).round(), y);
            let cell = Rect::from_min_size(min, vec2((width - 2.0).round(), height - 2.0));
            let color = if *seconds == 0 {
                palette.surface_raised
            } else {
                super::home::heat(*seconds as f32 / most as f32, palette)
            };
            ui.painter().rect_filled(cell, 0.0, color);
            if pointer.is_some_and(|p| cell.contains(p)) {
                crate::pixel::handles(ui, cell.expand(1.0), palette.text);
                let text = format!("{name} {hour:02}:00  {}", widgets::format_total(u64::from(*seconds)));
                ui.painter().text(
                    pos2(grid.right(), rect.top() + 26.0),
                    Align2::RIGHT_CENTER,
                    text.to_uppercase(),
                    theme::label(),
                    palette.text,
                );
            }
        }
    }
    for hour in (0..24).step_by(6) {
        let at = pos2(grid.left() + hour as f32 * width, rect.bottom() - 22.0);
        widgets::caption(ui, at, &format!("{hour:02}:00"), palette.muted, 60.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_streak_survives_until_the_day_is_over() {
        let days = [10, 11, 12, 8].into_iter().collect();
        assert_eq!(streak(&days, 12), 3);
        assert_eq!(streak(&days, 13), 3);
        assert_eq!(streak(&days, 14), 0);
    }

    #[test]
    fn ranking_is_stable_for_equal_counts() {
        let counts = [(4, 2), (1, 2), (9, 5)].into_iter().collect();
        assert_eq!(ranked(counts, 2), [(9, 5), (1, 2)]);
    }
}
