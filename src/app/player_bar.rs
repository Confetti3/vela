//! The deck along the bottom: a play block, transport keys, the song, its
//! waveform, and output.

use super::*;
use crate::icons::Icon;
use crate::parts::Part;
use crate::widgets::Cell;
use egui::Sense;

pub(super) const HEIGHT: f32 = 92.0;

impl VelaApp {
    pub(super) fn waveform(&self) -> Option<std::sync::Arc<crate::analysis::Analysis>> {
        self.current()
            .and_then(|track| self.analyses.get(track))
            .cloned()
    }

    pub(super) fn draw_player_bar(&mut self, ui: &mut Ui, palette: &Palette) {
        egui::Panel::bottom("vela-player")
            .exact_size(HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::alpha(palette.surface, palette.veil)))
            .show(ui, |ui| {
                let bar = ui.max_rect();
                widgets::hline(ui, bar, bar.top(), palette);
                self.draw_deck(ui, bar.with_min_y(bar.top() + 1.0), palette);
            });
    }

    fn draw_deck(&mut self, ui: &mut Ui, bar: Rect, palette: &Palette) {
        let side = bar.height();
        let play = Rect::from_min_size(bar.min, vec2(side, side));
        let playing = self.is_active();
        if widgets::play_cell(ui, play, playing, true, "play", palette).clicked() {
            self.act(Action::Toggle);
        }
        let keys = Rect::from_min_size(play.right_top(), vec2(side, side));
        self.draw_transport_keys(ui, keys, palette);
        widgets::vline(ui, bar, keys.right(), palette);

        let art = Rect::from_min_size(keys.right_top() + vec2(1.0, 0.0), vec2(side, side));
        let name_width = (bar.width() * 0.19).clamp(128.0, 330.0);
        let name = Rect::from_min_size(art.right_top(), vec2(name_width, side));
        self.draw_now_playing(ui, art, name, palette);
        widgets::vline(ui, bar, name.right(), palette);

        let output = bar.with_min_x(bar.right() - 172.0);
        self.draw_output(ui, output, palette);
        widgets::vline(ui, bar, output.left() - 1.0, palette);

        let wave = Rect::from_min_max(name.right_top(), output.left_bottom());
        self.draw_seek(ui, wave.shrink2(vec2(18.0, 9.0)), palette);
    }

    fn draw_now_playing(&mut self, ui: &mut Ui, art: Rect, name: Rect, palette: &Palette) {
        let x = name.left() + 14.0;
        let y = name.center().y;
        let Some(index) = self.current() else {
            ui.painter().rect_filled(art, 0.0, palette.surface_raised);
            crate::icons::paint(ui, Icon::Sailboat, art.center(), 36.0, palette.muted);
            widgets::text(ui, pos2(x, y - 10.0), "Nothing playing.", theme::medium(14.5), palette.secondary, name.width() - 20.0);
            widgets::caption(ui, pos2(x, y + 11.0), "Space starts it", palette.muted, name.width() - 20.0);
            return;
        };
        let track = self.library.tracks[index].clone();
        self.paint_cover(ui, art, &track.album_id);
        let cover = ui.interact(art, ui.scope_id().with("art"), Sense::click());
        widgets::describe(&cover, egui::Role::Button, "Open the Stage");
        if cover.hovered() || cover.has_focus() {
            ui.painter()
                .rect_filled(art, 0.0, egui::Color32::from_black_alpha(120));
            crate::icons::paint(ui, Icon::Stage, art.center(), 24.0, egui::Color32::WHITE);
            crate::pixel::handles(ui, art.shrink(5.0), egui::Color32::WHITE);
        }
        if cover.on_hover_text("Stage (F)").clicked() {
            self.act(Action::Stage(!self.stage));
        }
        let width = name.right() - x - 10.0;
        let title = widgets::link(
            ui,
            ui.scope_id().with("title"),
            pos2(x, y - 21.0),
            &track.title,
            theme::bold(15.0),
            palette.text,
            width,
        );
        if title.clicked()
            && let Some(album) = self.shelf.album_of[index]
        {
            let key = self.shelf.albums[album].key.clone();
            self.act(Action::Open(Page::Album(key)));
        }
        egui::Popup::context_menu(&title).show(|ui| self.track_menu(ui, &[index], None, palette));
        self.artist_links(ui, index, pos2(x, y), width, 13.0, palette.secondary, "bar");
        let from = if self.online.waiting.is_some() {
            "Fetching it from YouTube".into()
        } else if self.origin.name.is_empty() {
            track.album.clone()
        } else {
            self.origin.name.clone()
        };
        // The sound itself, which is also the way to choose another.
        let quality = self.quality(index);
        let id = ui.scope_id().with("quality");
        let sound = widgets::link(ui, id, pos2(x, y + 22.0), &quality, theme::label(), palette.accent, width);
        let at = sound.rect.right() + 9.0;
        let id = ui.scope_id().with("origin");
        let list = widgets::link(ui, id, pos2(at, y + 22.0), &from, theme::label(), palette.muted, (x + width - at).max(0.0));
        if list.on_hover_text("Show it in its list (J)").clicked() {
            self.act(Action::ShowPlaying);
        }
        let choices = self.through_choices();
        egui::Popup::menu(&sound.on_hover_text("Listen through something else")).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (through, name, _) in choices {
                let icon = if self.settings.through == through { Icon::Check } else { Icon::AudioLines };
                if super::menus::item(ui, icon, name, palette) {
                    self.act(Action::Through(through));
                }
            }
        });
    }

    /// Each credited artist as its own link. Returns the width used.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn artist_links(
        &mut self,
        ui: &Ui,
        track: usize,
        at: egui::Pos2,
        width: f32,
        size: f32,
        color: Color32,
        salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    ) -> f32 {
        let mut x = at.x;
        let end = at.x + width;
        let artists = self.shelf.artists_of[track].clone();
        let credit = &self.library.tracks[track].artists;
        if artists.len() < shelf::credited(credit).count() && !self.library.tracks[track].here() {
            let credit = credit.replace(';', ",");
            return widgets::text(ui, at, &credit, theme::regular(size), color, width).width();
        }
        for (index, artist) in artists.iter().enumerate() {
            if x > end - 24.0 {
                break;
            }
            let name = self.shelf.artists[*artist].name.clone();
            if index > 0 {
                x = widgets::text(ui, pos2(x, at.y), ",", theme::regular(size), color, 10.0).right() + 4.0;
            }
            let id = ui.scope_id().with((salt, track, *artist));
            let link = widgets::link(ui, id, pos2(x, at.y), &name, theme::regular(size), color, end - x);
            x = link.rect.right();
            if link.clicked() {
                self.act(Action::Open(Page::Artist(name)));
            }
        }
        x - at.x
    }

    /// Previous and next over shuffle and repeat, as four keys.
    pub(super) fn draw_transport_keys(&mut self, ui: &Ui, rect: Rect, palette: &Palette) {
        let has = !self.queue.is_empty();
        let repeat = self.queue.repeat_mode();
        let half = rect.size() / 2.0;
        for (index, (icon, label, active, enabled, action)) in [
            (Icon::SkipBackFilled, "Previous (P)", false, has, Action::Previous),
            (Icon::SkipForwardFilled, "Next (N)", false, has, Action::Next),
            (Icon::Shuffle, "Shuffle (S)", self.queue.shuffle_enabled(), true, Action::Shuffle),
            (
                if repeat == RepeatMode::One { Icon::Repeat1 } else { Icon::Repeat },
                match repeat {
                    RepeatMode::Off => "Repeat is off (R)",
                    RepeatMode::All => "Repeating the queue (R)",
                    RepeatMode::One => "Repeating this song (R)",
                },
                repeat != RepeatMode::Off,
                true,
                Action::Repeat,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let offset = vec2((index % 2) as f32 * half.x, (index / 2) as f32 * half.y);
            let key = Rect::from_min_size(rect.min + offset, half);
            let cell = Cell::new(label).icon(icon).active(active).enabled(enabled);
            if cell.show(ui, key, ("transport", index), palette).clicked() {
                self.act(action);
            }
        }
        widgets::hline(ui, rect, rect.center().y, palette);
        widgets::vline(ui, rect, rect.center().x, palette);
    }

    /// The waveform with its times in the corners above it.
    pub(super) fn draw_seek(&mut self, ui: &Ui, rect: Rect, palette: &Palette) {
        if rect.width() < 40.0 {
            return;
        }
        let (position, duration) = (self.position().max(0.0), self.duration());
        let y = rect.top() + 6.0;
        let end = widgets::format_time(duration as u64);
        widgets::caption(ui, pos2(rect.left(), y), &widgets::format_time(position as u64), palette.text, 80.0);
        ui.painter().text(
            pos2(rect.right(), y),
            egui::Align2::RIGHT_CENTER,
            &end,
            theme::label(),
            palette.muted,
        );
        if rect.width() > 420.0
            && let Some(next) = self.upcoming()
        {
            let track = &self.library.tracks[next];
            let next = format!("Next: {}", track.title);
            let words = widgets::galley(ui, &next.to_uppercase(), theme::label(), palette.muted, rect.width() - 180.0);
            let at = pos2((rect.center().x - words.size().x / 2.0).round(), y - words.size().y / 2.0);
            ui.painter().galley(at, words, palette.muted);
        }
        let analysis = self.waveform();
        let progress = if duration > 0.0 { position / duration } else { 0.0 };
        if let Some(fraction) = widgets::seek_bar(
            ui,
            rect.with_min_y(rect.top() + 18.0),
            "seek",
            analysis.as_ref().map(|a| a.waveform.as_slice()),
            progress,
            if self.queue.is_empty() { 0.0 } else { duration },
            palette,
        ) {
            self.act(Action::Seek(fraction * duration));
        }
    }

    pub(super) fn draw_volume(&mut self, ui: &Ui, rect: Rect, palette: &Palette) {
        let volume = if self.muted { 0.0 } else { self.settings.volume };
        let icon = if volume == 0.0 {
            Icon::VolumeX
        } else if volume < 0.5 {
            Icon::Volume1
        } else {
            Icon::Volume2
        };
        let mute = rect.with_max_x(rect.left() + 43.0);
        let label = if self.muted { "Unmute (M)" } else { "Mute (M)" };
        if Cell::new(label).icon(icon).show(ui, mute, "mute", palette).clicked() {
            self.act(Action::Mute);
        }
        let slider = Rect::from_min_max(
            pos2(mute.right() + 10.0, rect.center().y - 10.0),
            pos2(rect.right() - 14.0, rect.center().y + 10.0),
        );
        if let Some(value) = widgets::level_slider(ui, slider, "volume", volume, "Volume", palette) {
            self.act(Action::Volume(value));
        }
    }

    fn draw_output(&mut self, ui: &mut Ui, rect: Rect, palette: &Palette) {
        let liked = self.current().is_some_and(|track| self.liked.contains(&track));
        let mut keys = vec![
            (
                Part::Likes,
                if liked { Icon::HeartFilled } else { Icon::Heart },
                if liked { "Remove from Liked Songs (L)" } else { "Add to Liked Songs (L)" },
                liked,
            ),
            (Part::Queue, Icon::ListMusic, "Queue (Q)", self.settings.panel == SidePanel::Queue),
            (Part::Lyrics, Icon::MicVocal, "Lyrics (K)", self.settings.panel == SidePanel::Lyrics),
            (
                Part::Output,
                Icon::Speaker,
                "Output, equalizer and sleep timer",
                self.settings.eq.enabled || self.sleep_at.is_some() || self.sleep_after_track,
            ),
        ];
        keys.retain(|(part, ..)| self.settings.shows(*part));
        if keys.is_empty() {
            self.draw_volume(ui, rect, palette);
            return;
        }
        let row = rect.height() / 2.0;
        let width = rect.width() / keys.len() as f32;
        for (index, (part, icon, label, active)) in keys.into_iter().enumerate() {
            let min = pos2(rect.left() + index as f32 * width, rect.top());
            let key = Rect::from_min_size(min, vec2(width, row));
            let enabled = part != Part::Likes || self.current().is_some();
            let button = Cell::new(label)
                .icon(icon)
                .active(active)
                .enabled(enabled)
                .show(ui, key, ("output", part), palette);
            self.part_menu(&button, Some(part));
            if index > 0 {
                widgets::vline(ui, key, key.left(), palette);
            }
            if part == Part::Output {
                if button.clicked() {
                    self.devices = Player::devices();
                }
                egui::Popup::menu(&button)
                    .width(250.0)
                    .show(|ui| self.output_menu(ui, palette));
            } else if button.clicked() {
                match (part, self.current()) {
                    (Part::Likes, Some(track)) => self.act(Action::Like(vec![track], !liked)),
                    (Part::Queue, _) => self.act(Action::Panel(SidePanel::Queue)),
                    _ => self.act(Action::Panel(SidePanel::Lyrics)),
                }
            }
        }
        widgets::hline(ui, rect, rect.center().y, palette);
        self.draw_volume(ui, rect.with_min_y(rect.top() + row + 1.0), palette);
    }

    fn output_menu(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let heading = |ui: &mut Ui, text: &str| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(text.to_uppercase()).font(theme::label()).color(palette.muted));
            ui.add_space(4.0);
        };
        let mark = |on: bool| if on { Icon::Check } else { Icon::Speaker };
        heading(ui, "Play on");
        let chosen = self.settings.device.clone();
        if menus::item(ui, mark(chosen.is_none()), &format!("Same as {}", crate::system::NAME), palette) {
            self.act(Action::Device(None));
        }
        for device in self.devices.clone() {
            let on = chosen.as_ref() == Some(&device);
            if menus::item(ui, mark(on), &device, palette) {
                self.act(Action::Device(Some(device)));
            }
        }
        heading(ui, "Sound");
        let eq = if self.settings.eq.enabled { "Equalizer is on" } else { "Equalizer is off" };
        if menus::item(ui, Icon::SlidersVertical, eq, palette) {
            self.act(Action::Open(Page::Settings));
        }
        heading(ui, "Sleep timer");
        for minutes in [15, 30, 60] {
            if menus::item(ui, Icon::Timer, &format!("{minutes} minutes"), palette) {
                self.act(Action::SleepIn(Some(minutes)));
            }
        }
        if menus::item(ui, Icon::Timer, "After this song", palette) {
            self.act(Action::SleepAfterTrack);
        }
        if self.sleep_at.is_some() || self.sleep_after_track {
            let label = match self.sleep_at {
                Some(at) => {
                    let left = at.saturating_duration_since(Instant::now()).as_secs();
                    format!("Turn off ({} left)", widgets::format_time(left))
                }
                None => "Turn off".into(),
            };
            if menus::item(ui, Icon::X, &label, palette) {
                self.act(Action::SleepIn(None));
            }
        }
    }
}
