//! The panel on the right: what plays next, or the lyrics.

use super::sidebar::DraggedTracks;
use super::*;
use crate::icons::{self, Icon};
use crate::widgets::{Cell, IconButton};
use egui::{Align2, ScrollArea, Sense, Stroke};

const TABS: f32 = 48.0;

/// A queue row being moved.
struct DraggedEntry(usize);

impl VelaApp {
    pub(super) fn draw_side_panel(&mut self, ui: &mut Ui, palette: &Palette) {
        let panel = self.settings.panel;
        if panel == SidePanel::Closed {
            return;
        }
        let room = ui.available_width();
        let width = (room * 0.32).clamp(270.0, 360.0);
        egui::Panel::right("vela-side")
            .default_size(width)
            .size_range(260.0..=(room * 0.5).clamp(270.0, 720.0))
            .resizable(true)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(palette.page()))
            .show(ui, |ui| {
                // Without this a panel shrinks back to what is in it.
                ui.expand_to_include_rect(ui.max_rect());
                let area = ui.max_rect();
                widgets::vline(ui, area, area.left(), palette);
                let area = area.with_min_x(area.left() + 1.0);
                let tabs = area.with_max_y(area.top() + TABS);
                let half = ((tabs.width() - TABS) / 2.0).floor();
                for (index, (label, tab)) in [("Queue", SidePanel::Queue), ("Lyrics", SidePanel::Lyrics)]
                    .into_iter()
                    .enumerate()
                {
                    let min = pos2(tabs.left() + index as f32 * half, tabs.top());
                    let rect = Rect::from_min_size(min, vec2(half - 1.0, TABS - 1.0));
                    let cell = Cell::new(label).text(label).active(panel == tab);
                    if cell.show(ui, rect, ("panel", label), palette).clicked() && panel != tab {
                        self.act(Action::Panel(tab));
                    }
                    widgets::vline(ui, tabs, rect.right(), palette);
                }
                let close = Rect::from_min_max(pos2(tabs.left() + half * 2.0, tabs.top()), tabs.max - vec2(0.0, 1.0));
                if Cell::new("Close panel").icon(Icon::X).show(ui, close, "close-panel", palette).clicked() {
                    self.act(Action::Panel(panel));
                }
                widgets::hline(ui, tabs, tabs.bottom() - 1.0, palette);
                let body = area.with_min_y(tabs.bottom());
                let mut body = ui.new_child(UiBuilder::new().max_rect(body));
                body.set_clip_rect(body.max_rect().intersect(ui.clip_rect()));
                if panel == SidePanel::Queue {
                    self.draw_queue(&mut body, palette);
                } else {
                    self.draw_lyrics(&mut body, 21.0, palette);
                }
            });
    }

    fn draw_queue(&mut self, ui: &mut Ui, palette: &Palette) {
        let area = ui.max_rect();
        self.accept_songs(ui, area, palette);
        if self.queue.is_empty() {
            self.panel_message(ui, Icon::ListMusic, "Nothing queued", "Play something, or drag songs here.", palette);
            return;
        }
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let position = self.queue.position();
        let tracks = self.queue.tracks().to_vec();
        let elapsed = self.position() as u64;
        let (_, left) = self
            .queue
            .durations(elapsed, |track| self.library.tracks[track].duration_seconds);
        let height = 52.0;
        ScrollArea::vertical()
            .id_salt("queue")
            .content_margin(SHORE)
            .auto_shrink(false)
            .show(ui, |ui| {
                let label = if self.origin.name.is_empty() {
                    "Now playing".to_owned()
                } else {
                    format!("Playing from {}", self.origin.name)
                };
                self.queue_heading(ui, &label, palette);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                self.draw_queue_row(ui, rect, position, tracks[position], position, palette);

                let next = tracks.len() - position - 1;
                ui.add_space(6.0);
                let heading = if next == 0 {
                    "Next up".to_owned()
                } else {
                    format!(
                        "Next up  ·  {}, {}",
                        widgets::number(next),
                        widgets::format_total(left)
                    )
                };
                let heading = self.queue_heading(ui, &heading, palette);
                if next > 0 {
                    let clear = widgets::link(
                        ui,
                        ui.scope_id().with("clear"),
                        pos2(heading.right() - 52.0, heading.center().y),
                        "Clear",
                        theme::medium(13.0),
                        palette.secondary,
                        50.0,
                    );
                    if clear.clicked() {
                        self.act(Action::QueueClear);
                    }
                }
                let (body, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), next as f32 * height),
                    Sense::hover(),
                );
                let clip = ui.clip_rect();
                let first = ((clip.top() - body.top()) / height).floor().max(0.0) as usize;
                let last =
                    (((clip.bottom() - body.top()) / height).ceil().max(0.0) as usize).min(next);
                for row in first..last {
                    let at = position + 1 + row;
                    let rect = Rect::from_min_size(
                        pos2(body.left(), body.top() + row as f32 * height),
                        vec2(body.width(), height),
                    );
                    self.draw_queue_row(ui, rect, at, tracks[at], position, palette);
                }
                self.draw_after_queue(ui, palette);
            });
    }

    fn queue_heading(&self, ui: &mut Ui, text: &str, palette: &Palette) -> Rect {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let inner = rect.shrink2(vec2(18.0, 0.0));
        widgets::text(
            ui,
            inner.left_center(),
            &text.to_uppercase(),
            theme::label(),
            palette.muted,
            inner.width() - 56.0,
        );
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        inner
    }

    /// What happens when the queue runs out.
    fn draw_after_queue(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 18.0);
                let mut drift = self.settings.drift;
                let detail = match self.queue.repeat_mode() {
                    RepeatMode::Off => "Keep going with related songs",
                    _ => "Waits while repeat is on",
                };
                if widgets::toggle(ui, &mut drift, "Drift when the queue ends", detail, palette) {
                    self.settings.drift = drift;
                    self.act(Action::Changed);
                }
            });
        });
        ui.add_space(24.0);
    }

    fn draw_queue_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        at: usize,
        index: usize,
        position: usize,
        palette: &Palette,
    ) {
        let track = self.library.tracks[index].clone();
        let id = ui.scope_id().with(("queue-row", at));
        let sense = if at == position { Sense::click() } else { Sense::click_and_drag() };
        let row = rect.with_max_y(rect.bottom() - 1.0);
        let response = ui.interact(row, id, sense);
        widgets::describe(&response, egui::Role::Button, &format!("Play {}", track.title));
        let hovered = ui.rect_contains_pointer(row);
        if hovered || response.has_focus() {
            ui.painter().rect_filled(row, 0.0, palette.surface_raised);
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        let y = row.center().y;
        let art = Rect::from_min_size(row.min, vec2(row.height(), row.height()));
        self.paint_cover(ui, art, &track.album_id);
        if at == position {
            ui.painter().rect_filled(art, 0.0, palette.accent);
            widgets::playing_bars(ui, art.center(), self.player.is_playing(), palette.accent_text);
        }
        let x = art.right() + 12.0;
        let width = row.right() - x - if hovered { 40.0 } else { 10.0 };
        let color = if at == position { palette.accent } else { palette.text };
        widgets::text(ui, pos2(x, y - 9.0), &track.title, theme::medium(14.0), color, width);
        self.artist_links(ui, index, pos2(x, y + 10.0), width, 12.5, palette.muted, ("queue", at));
        let mut removed = false;
        if hovered && at != position {
            removed = IconButton::new(Icon::X, "Remove from the queue")
                .size(15.0)
                .show_at(ui, pos2(row.right() - 20.0, y), ("remove", at), palette)
                .clicked();
        }
        egui::Popup::context_menu(&response).show(|ui| self.track_menu(ui, &[index], None, palette));
        if removed {
            self.act(Action::QueueRemove(at));
        } else if response.clicked() {
            self.act(if at == position { Action::Toggle } else { Action::QueueJump(at) });
        }
        if response.drag_started() {
            response.dnd_set_drag_payload(DraggedEntry(at));
            ui.data_mut(|data| {
                data.insert_temp(egui::Id::unique("vela-drag-label"), track.title.clone());
            });
        }
        if response.dragged() {
            self.draw_drag_label(ui, palette);
        }
        if at == position {
            return;
        }
        let Some(from) = egui::DragAndDrop::payload::<DraggedEntry>(ui.ctx()) else {
            return;
        };
        let Some(pointer) = ui.ctx().pointer_latest_pos().filter(|p| rect.contains(*p)) else {
            return;
        };
        let below = pointer.y > rect.center().y;
        let line = if below { rect.bottom() } else { rect.top() };
        ui.painter()
            .hline(row.x_range(), line, Stroke::new(2.0, palette.accent));
        if ui.input(|i| i.pointer.any_released()) {
            let slot = at + usize::from(below);
            // Taking the row out first moves later slots up by one.
            let to = if slot > from.0 { slot - 1 } else { slot };
            self.act(Action::QueueMove(from.0, to));
            egui::DragAndDrop::clear_payload(ui.ctx());
        }
    }

    fn accept_songs(&mut self, ui: &Ui, area: Rect, palette: &Palette) {
        let Some(dragged) = egui::DragAndDrop::payload::<DraggedTracks>(ui.ctx()) else {
            return;
        };
        if !ui.ctx().pointer_latest_pos().is_some_and(|p| area.contains(p)) {
            return;
        }
        ui.painter().rect_stroke(
            area.shrink(6.0),
            0.0,
            Stroke::new(2.0, palette.accent),
            egui::StrokeKind::Inside,
        );
        if ui.input(|i| i.pointer.any_released()) {
            self.act(Action::Enqueue(dragged.tracks.clone()));
            egui::DragAndDrop::clear_payload(ui.ctx());
        }
    }

    fn panel_message(&self, ui: &Ui, icon: Icon, title: &str, detail: &str, palette: &Palette) {
        let area = ui.max_rect();
        let center = area.center() - vec2(0.0, 50.0);
        icons::paint(ui, icon, center - vec2(0.0, 40.0), 48.0, palette.accent);
        ui.painter().text(
            center + vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            format!("{title}."),
            theme::display(22.0),
            palette.text,
        );
        let mut job = egui::text::LayoutJob::simple(
            detail.to_owned(),
            theme::regular(14.0),
            palette.muted,
            area.width() - 60.0,
        );
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(center + vec2(0.0, 28.0), galley, palette.muted);
    }

    /// Lyrics that follow the song. Used by the side panel and the Stage.
    pub(super) fn draw_lyrics(&mut self, ui: &mut Ui, size: f32, palette: &Palette) {
        if self.current().is_none() {
            self.panel_message(ui, Icon::MicVocal, "No song playing", "Lyrics appear here with the music.", palette);
            return;
        }
        let lyrics = match &self.lyrics {
            LyricsState::Ready(lyrics) => lyrics.clone(),
            LyricsState::Missing => {
                self.draw_missing_lyrics(ui, palette);
                return;
            }
            LyricsState::Loading | LyricsState::Idle => {
                self.panel_message(ui, Icon::MicVocal, "Looking for lyrics", "One moment.", palette);
                return;
            }
        };
        let now = (self.position().max(0.0) * 1000.0) as u64;
        let current = lyrics.synced.then(|| lyrics.current(now)).flatten();
        let track = self.current();
        let memory = ui.scope_id().with("lyrics-line");
        let last: Option<(Option<usize>, Option<usize>)> = ui.data(|data| data.get_temp(memory));
        let moved = last != Some((track, current));
        if moved {
            ui.data_mut(|data| data.insert_temp(memory, (track, current)));
        }
        let area = ui.max_rect();
        let mut scroll = ScrollArea::vertical()
            .id_salt(("lyrics", track))
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if moved && current.is_none() {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(if lyrics.synced { area.height() * 0.28 } else { 12.0 });
            for (index, line) in lyrics.lines.iter().enumerate() {
                let sung = current.is_some_and(|c| index < c);
                let here = current == Some(index);
                let glow = ui
                    .ctx()
                    .animate_bool_with_time(ui.scope_id().with(("glow", track, index)), here, 0.25);
                let rest = match (lyrics.synced, sung) {
                    (false, _) => 1.0,
                    (true, true) => 0.42,
                    (true, false) => 0.62,
                };
                let text = if line.text.trim().is_empty() { "♪" } else { line.text.trim() };
                let font = if lyrics.synced { theme::bold(size) } else { theme::medium(size * 0.8) };
                let color = theme::alpha(palette.text, egui::lerp(rest..=1.0, glow));
                let galley = ui.painter().layout(
                    text.to_owned(),
                    font,
                    color,
                    area.width() - 44.0,
                );
                let gap = if lyrics.synced { size * 0.75 } else { size * 0.35 };
                let sense = if line.at_ms.is_some() { Sense::click() } else { Sense::hover() };
                let (rect, response) =
                    ui.allocate_exact_size(vec2(area.width(), galley.size().y + gap), sense);
                let color = if response.hovered() && line.at_ms.is_some() {
                    palette.text
                } else {
                    color
                };
                ui.painter().galley_with_override_text_color(
                    pos2(area.left() + 22.0, rect.top() + gap / 2.0),
                    galley,
                    color,
                );
                if here && moved {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
                if let Some(at) = line.at_ms {
                    widgets::describe(&response, egui::Role::Button, text);
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.act(Action::Seek(at as f32 / 1000.0));
                    }
                }
            }
            ui.add_space(if lyrics.synced { area.height() * 0.5 } else { 40.0 });
        });
        // Wake exactly when the next line starts.
        if self.player.is_playing()
            && let Some(next) = lyrics.lines.iter().filter_map(|line| line.at_ms).find(|at| *at > now)
        {
            ui.ctx()
                .request_repaint_after(Duration::from_millis((next - now).clamp(15, 500)));
        }
    }

    fn draw_missing_lyrics(&mut self, ui: &mut Ui, palette: &Palette) {
        let detail = if self.settings.online_lyrics {
            "Neither a .lrc file beside the song nor LRCLIB has them."
        } else {
            "There is no .lrc file beside this song. Vela can ask LRCLIB, a free lyrics site. It sends the title, artist, album and length."
        };
        self.panel_message(ui, Icon::MicVocal, "No lyrics here", detail, palette);
        if self.settings.online_lyrics {
            return;
        }
        let area = ui.max_rect();
        let row = Rect::from_center_size(area.center() + vec2(0.0, 84.0), vec2(area.width().min(300.0) - 40.0, 90.0));
        let mut buttons = ui.new_child(UiBuilder::new().max_rect(row));
        buttons.vertical_centered(|ui| {
            if widgets::button(ui, None, "Look for this song", true, palette).clicked() {
                self.act(Action::FindLyrics);
            }
            ui.add_space(4.0);
            if widgets::button(ui, None, "Always look online", false, palette).clicked() {
                self.settings.online_lyrics = true;
                self.act(Action::FindLyrics);
                self.act(Action::Changed);
            }
        });
    }
}
