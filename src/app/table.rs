//! The song table: virtual rows, sorting, filtering, selection and dragging.

use super::sidebar::DraggedTracks;
use super::*;
use crate::icons::{self, Icon};
use crate::parts::Part;
use crate::widgets::IconButton;
use egui::{Align2, Key, Modifiers, Sense, Stroke};
use std::hash::{Hash, Hasher};

const HEADER: f32 = 34.0;

struct Columns {
    number: f32,
    title: f32,
    title_width: f32,
    album: Option<(f32, f32)>,
    added: Option<(f32, f32)>,
    heart: Option<f32>,
    time: Option<f32>,
    more: f32,
}

impl Columns {
    fn new(rect: Rect, dated: bool, albums: bool, settings: &Settings) -> Self {
        let width = rect.width();
        let more = rect.right() - 26.0;
        let mut right = more - 26.0;
        let mut take = |part, width: f32| {
            let at = right;
            settings.shows(part).then(|| {
                right -= width;
                at
            })
        };
        let time = take(Part::Time, 66.0);
        let heart = take(Part::Likes, 26.0);
        let title = rect.left() + 56.0;
        let space = right - title;
        let show_album = albums && width > 600.0 && settings.shows(Part::Album);
        let show_added = dated && width > 800.0 && settings.shows(Part::Added);
        let added_width = if show_added { 130.0 } else { 0.0 };
        let album_width = if show_album {
            (space - added_width) * settings.album_share
        } else {
            0.0
        };
        let title_width = space - added_width - album_width - 16.0;
        let album = title + title_width + 16.0;
        Self {
            number: rect.left() + 28.0,
            title,
            title_width,
            album: show_album.then_some((album, album_width - 16.0)),
            added: show_added.then_some((album + album_width, added_width - 12.0)),
            heart,
            time,
            more,
        }
    }
}

impl VelaApp {
    /// Dates shown beside each row of the open page.
    fn row_dates(&self, base: &[usize]) -> Vec<Option<i64>> {
        match &self.page {
            Page::Playlist(key) => self
                .playlist(key)
                .map(|playlist| playlist.added.clone())
                .unwrap_or_default(),
            Page::Liked => base
                .iter()
                .map(|track| {
                    let id = &self.library.tracks[*track].id;
                    self.settings.liked_at.get(id).copied()
                })
                .collect(),
            _ => base
                .iter()
                .map(|track| self.library.tracks[*track].added)
                .collect(),
        }
    }

    /// Recompute the visible order only when something it depends on moved.
    fn update_rows(&mut self, base: &[usize], dates: &[Option<i64>]) {
        let list = &self.list;
        let mut hasher = std::hash::DefaultHasher::new();
        (base, &list.filter, list.column as u8, list.descending).hash(&mut hasher);
        let key = hasher.finish().max(1);
        if key == list.rows_key {
            return;
        }
        let terms: Vec<String> = normalize(&list.filter)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let tracks = &self.library.tracks;
        let mut rows: Vec<usize> = (0..base.len())
            .filter(|row| {
                terms.is_empty() || {
                    let text = normalize(&tracks[base[*row]].search_text());
                    terms.iter().all(|term| text.contains(term))
                }
            })
            .collect();
        match list.column {
            Column::Order => {}
            Column::Title => rows.sort_by_cached_key(|row| normalize(&tracks[base[*row]].title)),
            Column::Album => rows.sort_by_cached_key(|row| {
                let track = &tracks[base[*row]];
                (normalize(&track.album), normalize(&track.title))
            }),
            Column::Added => {
                rows.sort_by_key(|row| std::cmp::Reverse(dates.get(*row).copied().flatten()));
            }
            Column::Time => rows.sort_by_key(|row| tracks[base[*row]].duration_seconds),
        }
        if list.descending {
            rows.reverse();
        }
        self.list.rows = rows;
        self.list.rows_key = key;
        // Row numbers changed meaning if the list itself changed.
        self.list.selected.retain(|row| *row < base.len());
    }

    pub(super) fn draw_filter(&mut self, ui: &mut Ui, rect: Rect, palette: &Palette) {
        let y = rect.center().y;
        ui.painter()
            .rect_filled(rect, 0.0, if ui.rect_contains_pointer(rect) { palette.surface_raised } else { palette.background });
        icons::paint(ui, Icon::Search, pos2(rect.left() + 24.0, y), 20.0, palette.muted);
        ui.put(
            Rect::from_min_max(pos2(rect.left() + 44.0, rect.top() + 2.0), rect.max - vec2(10.0, 2.0)),
            egui::TextEdit::singleline(&mut self.list.filter)
                .frame(egui::Frame::NONE)
                .hint_text("Filter")
                .align(egui::Align2::LEFT_CENTER),
        );
    }

    pub(super) fn draw_table(&mut self, ui: &mut Ui, base: &[usize], palette: &Palette) {
        let dates = self.row_dates(base);
        self.update_rows(base, &dates);
        let row_height = if self.settings.compact_rows { 36.0 } else { 54.0 };
        let on_album = matches!(self.page, Page::Album(_) | Page::Release(_));
        let dated = dates.iter().any(Option::is_some);
        let area = ui.max_rect();

        let (header, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
        let header = Rect::from_x_y_ranges(area.x_range(), header.y_range());
        let columns = Columns::new(header, dated, !on_album, &self.settings);
        self.draw_header(ui, header, &columns, palette);

        let find = std::mem::take(&mut self.find_playing);
        let count = self.list.rows.len();
        let (body, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), count as f32 * row_height + 28.0),
            Sense::hover(),
        );
        if count == 0 {
            let text = if self.list.filter.is_empty() {
                match &self.page {
                    Page::Missing => "Nothing is missing",
                    Page::Hidden => "Nothing is hidden",
                    Page::Playlist(key) if self.playlist(key).is_some_and(|list| !list.absent.is_empty()) => {
                        "None of these songs has a file yet. Settings lists them"
                    }
                    _ => "No songs here yet",
                }
            } else {
                "No songs match this filter"
            };
            ui.painter().text(
                pos2(area.center().x, body.top() + 16.0),
                Align2::CENTER_TOP,
                text,
                theme::regular(15.0),
                palette.muted,
            );
            return;
        }
        self.table_keys(ui, base);

        let clip = ui.clip_rect();
        let first = ((clip.top() - body.top()) / row_height).floor().max(0.0) as usize;
        let last = (((clip.bottom() - body.top()) / row_height).ceil().max(0.0) as usize).min(count);
        let current_row = self.playing_row(base);
        let now = dates::now();
        let place = |shown: usize| {
            Rect::from_min_size(
                pos2(area.left(), body.top() + shown as f32 * row_height),
                vec2(area.width(), row_height),
            )
        };
        if find && let Some(shown) = self.list.rows.iter().position(|row| current_row == Some(*row)) {
            ui.scroll_to_rect(place(shown), Some(egui::Align::Center));
        }
        for shown in first..last {
            let row = self.list.rows[shown];
            let rect = place(shown);
            let date = dates.get(row).copied().flatten().map(|at| dates::relative(at, now));
            self.draw_row(ui, rect, base, shown, row, current_row == Some(row), date, &columns, palette);
        }
    }

    /// The row being played, if the queue came from this page.
    fn playing_row(&self, base: &[usize]) -> Option<usize> {
        let current = self.current()?;
        if self.origin.key == self.page.key()
            && let Some(row) = self.queue.current_list_row(base)
        {
            return Some(row);
        }
        base.iter().position(|track| *track == current)
    }

    fn draw_header(&mut self, ui: &Ui, rect: Rect, columns: &Columns, palette: &Palette) {
        let y = rect.center().y;
        // A right click anywhere along the top chooses the columns.
        let mut all = ui.interact(rect, ui.scope_id().with("columns"), Sense::CLICK);
        let mut heading = |app: &mut Self, column: Column, x: f32, label: &str, centered: bool| {
            let on = app.list.column == column
                && (column != Column::Order || app.list.descending);
            let color = if on { palette.accent } else { palette.muted };
            let galley = widgets::galley(ui, &label.to_uppercase(), theme::label(), color, 200.0);
            let left = if centered { x - galley.size().x / 2.0 } else { x };
            let hit = Rect::from_min_size(
                pos2(left - 6.0, rect.top()),
                vec2(galley.size().x + 28.0, rect.height()),
            );
            let response = ui.interact(hit, ui.scope_id().with(("sort", label)), Sense::click());
            widgets::describe(&response, egui::Role::Button, &format!("Sort by {label}"));
            let color = if response.hovered() { palette.text } else { color };
            let size = galley.size();
            ui.painter().galley_with_override_text_color(
                pos2(left.round(), (y - size.y / 2.0).round()),
                galley,
                color,
            );
            if on {
                let arrow = if app.list.descending { Icon::ChevronDown } else { Icon::ChevronUp };
                icons::paint(ui, arrow, pos2(left + size.x + 11.0, y), 12.0, color);
            }
            all |= response.clone();
            if response.clicked() {
                // Third click returns to the list's own order.
                if app.list.column != column {
                    app.list.column = column;
                    app.list.descending = false;
                } else if app.list.descending {
                    app.list.column = Column::Order;
                    app.list.descending = false;
                } else {
                    app.list.descending = true;
                }
                app.list.selected.clear();
            }
        };
        if let Some((x, wide)) = columns.album {
            let edge = Rect::from_min_size(pos2(x - 10.0, rect.top()), vec2(1.0, rect.height()));
            let grip = widgets::grip(ui, edge, "album-edge", "Width of the album column", palette);
            if let Some(at) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
                let space = x + wide + 16.0 - columns.title;
                self.settings.album_share = ((x + wide + 6.0 - at.x) / space).clamp(0.15, 0.7);
            }
            if grip.drag_stopped() {
                self.persist();
            }
        }
        heading(self, Column::Order, columns.number, "#", true);
        heading(self, Column::Title, columns.title, "Title", false);
        if let Some((x, _)) = columns.album {
            heading(self, Column::Album, x, "Album", false);
        }
        if let Some((x, _)) = columns.added {
            heading(self, Column::Added, x, "Added", false);
        }
        if let Some(x) = columns.time {
            heading(self, Column::Time, x - 16.0, "Time", true);
        }
        if all.secondary_clicked() {
            self.open_view(parts::Spot::Columns);
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    fn table_keys(&mut self, ui: &Ui, base: &[usize]) {
        let ctx = ui.ctx();
        if ctx.text_edit_focused() || self.dialog.is_some() || self.palette_state.is_open() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.list.selected = self.list.rows.iter().copied().collect();
        }
        if self.list.selected.is_empty() {
            return;
        }
        let focused = ctx.memory(|memory| memory.focused().is_some());
        if !focused && ctx.input(|i| i.key_pressed(Key::Enter)) {
            let rows = self.selected_rows();
            if let [one] = rows.as_slice() {
                self.play_row(base, *one);
            } else {
                self.act(Action::Play {
                    tracks: rows.iter().map(|row| base[*row]).collect(),
                    at: 0,
                    origin: self.page_origin(),
                    shuffle: false,
                });
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Delete)) {
            let rows = self.selected_rows();
            match self.page.clone() {
                Page::Playlist(key) => self.act(Action::RemoveRows(key, rows)),
                Page::Liked => {
                    let tracks = rows.iter().map(|row| base[*row]).collect();
                    self.act(Action::Like(tracks, false));
                    self.list.selected.clear();
                }
                _ => {}
            }
        }
    }

    /// Selected rows in the order they are shown.
    fn selected_rows(&self) -> Vec<usize> {
        self.list
            .rows
            .iter()
            .copied()
            .filter(|row| self.list.selected.contains(row))
            .collect()
    }

    /// Play a row with everything shown after and before it as the queue.
    fn play_row(&mut self, base: &[usize], row: usize) {
        if !self.playable(base[row]) {
            self.explain_absent(base[row]);
            return;
        }
        let at = self.list.rows.iter().position(|r| *r == row).unwrap_or(0);
        self.act(Action::Play {
            tracks: self.list.rows.iter().map(|row| base[*row]).collect(),
            at,
            origin: self.page_origin(),
            shuffle: self.queue.shuffle_enabled(),
        });
    }

    fn select(&mut self, shown: usize, row: usize, modifiers: Modifiers) {
        if modifiers.shift
            && let Some(anchor) = self.list.anchor
        {
            let range = anchor.min(shown)..=anchor.max(shown);
            if !modifiers.command {
                self.list.selected.clear();
            }
            let rows: Vec<_> = range.filter_map(|at| self.list.rows.get(at)).copied().collect();
            self.list.selected.extend(rows);
            return;
        }
        if modifiers.command {
            if !self.list.selected.remove(&row) {
                self.list.selected.insert(row);
            }
        } else {
            self.list.selected.clear();
            self.list.selected.insert(row);
        }
        self.list.anchor = Some(shown);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        base: &[usize],
        shown: usize,
        row: usize,
        current: bool,
        date: Option<String>,
        columns: &Columns,
        palette: &Palette,
    ) {
        let index = base[row];
        let track = self.library.tracks[index].clone();
        let compact = self.settings.compact_rows;
        let ghost = self.page == Page::Missing;
        let id = ui.scope_id().with(("row", row));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::ListItem,
                true,
                self.list.selected.contains(&row),
                format!("{}, {}", track.title, track.artists),
            )
        });
        let hovered = ui.rect_contains_pointer(rect) && !egui::DragAndDrop::has_any_payload(ui.ctx());
        let selected = self.list.selected.contains(&row);
        if selected || hovered || current {
            let fill = if selected {
                theme::mix(palette.surface_raised, palette.accent, 0.16)
            } else if hovered {
                palette.surface_raised
            } else {
                palette.surface
            };
            ui.painter().rect_filled(rect, 0.0, fill);
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        if current {
            ui.painter()
                .rect_filled(rect.with_max_x(rect.left() + 4.0), 0.0, palette.accent);
        }
        let y = rect.center().y;
        let absent = !self.playable(index);
        let playing = current && self.player.is_playing();

        // Number, playing marker, or play button.
        let number = Rect::from_center_size(pos2(columns.number, y), vec2(44.0, rect.height()));
        let play = ui.interact(number, id.with("play"), Sense::click());
        widgets::describe(
            &play,
            egui::Role::Button,
            &format!("Play {}", track.title),
        );
        if hovered {
            let icon = if playing { Icon::PauseFilled } else { Icon::PlayFilled };
            icons::paint(ui, icon, number.center(), 20.0, palette.accent);
        } else if current {
            widgets::playing_bars(ui, number.center(), playing, palette.accent);
        } else {
            ui.painter().text(
                number.center(),
                Align2::CENTER_CENTER,
                format!("{:02}", shown + 1),
                theme::label(),
                palette.muted,
            );
        }

        // Cover, title and artists.
        let art_size = rect.height() - 1.0;
        let mut x = columns.title;
        if !matches!(self.page, Page::Album(_)) && self.settings.shows(Part::Covers) {
            let art = Rect::from_min_size(pos2(x, rect.top()), vec2(art_size, art_size));
            self.paint_cover(ui, art, &track.album_id);
            if ghost {
                let covered = self.artwork.path(&track.album_id).is_some();
                self.paint_missing(ui, art, covered, palette);
            }
            x = art.right() + 14.0;
        }
        let width = columns.title + columns.title_width - x;
        let title_color = if current {
            palette.accent
        } else if absent {
            palette.muted
        } else {
            palette.text
        };
        if compact {
            let title = widgets::text(ui, pos2(x, y), &track.title, theme::medium(14.5), title_color, width * 0.62);
            let at = title.right() + 10.0;
            self.artist_links(ui, index, pos2(at, y), x + width - at, 13.0, palette.muted, ("row", row));
        } else {
            widgets::text(ui, pos2(x, y - 9.5), &track.title, theme::medium(15.0), title_color, width);
            self.artist_links(ui, index, pos2(x, y + 11.0), width, 13.0, palette.muted, ("row", row));
        }
        if let Some((x, width)) = columns.album {
            let link = widgets::link(
                ui,
                id.with("album"),
                pos2(x, y),
                &track.album,
                theme::regular(14.0),
                palette.secondary,
                width,
            );
            if link.clicked()
                && let Some(album) = self.shelf.album_of[index]
            {
                let key = self.shelf.albums[album].key.clone();
                self.act(Action::Open(Page::Album(key)));
            }
        }
        if let (Some((x, width)), Some(date)) = (columns.added, date) {
            widgets::caption(ui, pos2(x, y), &date, palette.muted, width);
        }

        let liked = self.liked.contains(&index);
        if let Some(x) = columns.heart.filter(|_| liked || hovered) {
            let heart = IconButton::new(
                if liked { Icon::HeartFilled } else { Icon::Heart },
                if liked { "Remove from Liked Songs" } else { "Add to Liked Songs" },
            )
            .size(18.0)
            .color(if liked { palette.accent } else { palette.secondary })
            .show_at(ui, pos2(x, y), ("heart", row), palette);
            if heart.clicked() {
                self.act(Action::Like(vec![index], !liked));
            }
        }
        if let Some(x) = columns.time {
            let time = widgets::format_time(track.duration_seconds);
            ui.painter().text(pos2(x, y), Align2::RIGHT_CENTER, time, theme::label(), palette.muted);
        }
        let targets = if selected { self.selected_rows() } else { vec![row] };
        let tracks: Vec<usize> = targets.iter().map(|row| base[*row]).collect();
        let key = match &self.page {
            Page::Playlist(key) => Some(key.clone()),
            _ => None,
        };
        let place = key.as_deref().map(|key| (key, targets.as_slice()));
        if hovered || selected {
            let more = IconButton::new(Icon::Ellipsis, "More")
                .size(18.0)
                .show_at(ui, pos2(columns.more, y), ("more", row), palette);
            egui::Popup::menu(&more).show(|ui| self.track_menu(ui, &tracks, place, palette));
        }

        if response.secondary_clicked() && !selected {
            self.select(shown, row, Modifiers::NONE);
        }
        egui::Popup::context_menu(&response).show(|ui| self.track_menu(ui, &tracks, place, palette));
        if play.clicked() {
            if current {
                self.act(Action::Toggle);
            } else {
                self.play_row(base, row);
            }
        } else if response.double_clicked() {
            self.play_row(base, row);
        } else if response.clicked() {
            self.select(shown, row, ui.input(|i| i.modifiers));
        }

        if response.drag_started() {
            let label = self.describe_tracks(&tracks);
            response.dnd_set_drag_payload(DraggedTracks {
                tracks: tracks.clone(),
                rows: key.clone().map(|key| (key, targets.clone())),
                label,
            });
        }
        if response.dragged() {
            self.draw_drag_label(ui, palette);
        }
        if selected && targets.len() == 1 {
            crate::pixel::handles(ui, rect.shrink(1.0), palette.accent);
        }
        self.drop_on_row(ui, rect, shown, row, key, palette);
    }

    pub(super) fn draw_drag_label(&self, ui: &Ui, palette: &Palette) {
        let Some(pointer) = ui.ctx().pointer_latest_pos() else {
            return;
        };
        let Some(dragged) = egui::DragAndDrop::payload::<DraggedTracks>(ui.ctx()) else {
            return;
        };
        let galley = widgets::galley(ui, &dragged.label, theme::medium(13.5), palette.accent_text, 240.0);
        let rect = Rect::from_min_size(pointer + vec2(14.0, 8.0), galley.size() + vec2(20.0, 10.0));
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("vela-drag"),
        ));
        painter.rect_filled(rect, 0.0, palette.accent);
        painter.galley(rect.min + vec2(10.0, 5.0), galley, palette.accent_text);
    }

    /// Reordering works only while the list shows its own order.
    fn drop_on_row(&mut self, ui: &Ui, rect: Rect, shown: usize, row: usize, key: Option<String>, palette: &Palette) {
        let Some(key) = key.filter(|_| self.list.untouched()) else {
            return;
        };
        let Some(dragged) = egui::DragAndDrop::payload::<DraggedTracks>(ui.ctx()) else {
            return;
        };
        let Some(pointer) = ui.ctx().pointer_latest_pos().filter(|p| rect.contains(*p)) else {
            return;
        };
        let Some((source, rows)) = &dragged.rows else {
            return;
        };
        if *source != key {
            return;
        }
        let below = pointer.y > rect.center().y;
        let y = if below { rect.bottom() } else { rect.top() };
        ui.painter()
            .hline(rect.x_range(), y, Stroke::new(2.0, palette.accent));
        if ui.input(|i| i.pointer.any_released()) {
            let _ = shown;
            self.act(Action::MoveRows(key, rows.clone(), row + usize::from(below)));
            egui::DragAndDrop::clear_payload(ui.ctx());
        }
    }
}
