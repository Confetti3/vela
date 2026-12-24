//! Ctrl+K: find and run anything.

use super::*;
use crate::icons::{self, Icon};
use egui::{Key, ScrollArea, Sense};

#[derive(Default)]
pub(super) struct PaletteState {
    open: bool,
    query: String,
    selected: usize,
    fresh: bool,
}

impl PaletteState {
    pub(super) fn open(&mut self, query: &str) {
        *self = Self {
            open: true,
            query: query.into(),
            selected: 0,
            fresh: true,
        };
    }
    pub(super) fn close(&mut self) {
        self.open = false;
    }
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

enum Look {
    Icon(Icon),
    Covers(Vec<String>, bool),
    Liked,
}

struct Hit {
    title: String,
    detail: String,
    look: Look,
    action: Action,
}

/// How well `text` answers `query`: a prefix beats a word start beats any
/// other match. Both are normalised already.
fn fit(text: &str, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(3);
    }
    if text.starts_with(query) {
        return Some(0);
    }
    if text.split_whitespace().any(|word| word.starts_with(query)) {
        return Some(1);
    }
    let every = query.split_whitespace().all(|term| text.contains(term));
    every.then_some(2)
}

impl VelaApp {
    fn commands(&self) -> Vec<Hit> {
        let playing = self.is_active();
        let command = |icon, title: &str, detail: &str, action| Hit {
            title: title.into(),
            detail: crate::system::keys(detail).into_owned(),
            look: Look::Icon(icon),
            action,
        };
        let mut hits = vec![
            command(
                if playing { Icon::PauseFilled } else { Icon::PlayFilled },
                if playing { "Pause" } else { "Play" },
                "Space",
                Action::Toggle,
            ),
            command(Icon::SkipForwardFilled, "Next song", "N", Action::Next),
            command(Icon::Stage, "Open the Stage", "F", Action::Stage(true)),
            command(Icon::Image, "MilkDrop at the top, everywhere or off", "B", Action::Milk(MilkAction::Backdrop(None))),
            command(Icon::AppWindows, "MilkDrop in a window", "D", Action::Milk(MilkAction::Window)),
            command(Icon::ChevronRight, "Another MilkDrop preset", "", Action::Milk(MilkAction::Next)),
            command(Icon::Image, "MilkDrop presets", "Save and block", Action::Open(Page::Milkdrop)),
            command(Icon::PictureInPicture2, "Mini player", "Ctrl M", Action::Mini(true)),
            command(Icon::ListMusic, "Show or hide the queue", "Q", Action::Panel(SidePanel::Queue)),
            command(Icon::MicVocal, "Show or hide lyrics", "K", Action::Panel(SidePanel::Lyrics)),
            command(Icon::Shuffle, "Turn shuffle on or off", "S", Action::Shuffle),
            command(Icon::Download, "Import playlists", "From YouTube or a file", Action::Open(Page::Import)),
            command(Icon::Plus, "New playlist", "Ctrl N", Action::NewPlaylist(Vec::new(), String::new())),
            command(Icon::Timer, "Sleep in 30 minutes", "", Action::SleepIn(Some(30))),
            command(Icon::Keyboard, "Keyboard shortcuts", "?", Action::Shortcuts),
            command(Icon::Mug, "Support Vela on Ko-fi", "", Action::Link(preferences::KOFI.into())),
        ];
        if let Some(track) = self.current() {
            hits.push(command(
                Icon::Sailboat,
                "Drift from this song",
                "Endless related songs",
                Action::DriftFrom(vec![track]),
            ));
            hits.push(command(Icon::ListMusic, "Show the list that is playing", "J", Action::ShowPlaying));
            hits.push(command(Icon::EyeOff, "Hide this song", "", Action::Hide(vec![track], true)));
        }
        for (icon, page) in [
            (Icon::House, Page::Home),
            (Icon::Compass, Page::Discover),
            (Icon::Music, Page::Songs),
            (Icon::UserRound, Page::Artists),
            (Icon::Disc3, Page::Albums),
            (Icon::Library, Page::Playlists),
            (Icon::Folder, Page::Folder(String::new())),
            (Icon::Telescope, Page::Sky),
            (Icon::ChartColumn, Page::Logbook),
            (Icon::UserRound, Page::Profile),
            (Icon::EyeOff, Page::Hidden),
            (Icon::Settings, Page::Settings),
        ] {
            hits.push(command(icon, &self.page_name(&page), "Go to", Action::Open(page)));
        }
        hits
    }

    fn find_anything(&self) -> Vec<Hit> {
        let query = normalize(self.palette_state.query.trim());
        if query.is_empty() {
            return self.commands();
        }
        // (rank, kind, length) puts exact, shorter names first and keeps
        // commands from burying music.
        let mut ranked: Vec<((usize, usize, usize), Hit)> = Vec::new();
        for hit in self.commands() {
            let title = normalize(&hit.title);
            if let Some(rank) = fit(&title, &query) {
                ranked.push(((rank, 3, title.len()), hit));
            }
        }
        if let Some(rank) = fit("liked songs", &query) {
            ranked.push((
                (rank, 0, 0),
                Hit {
                    title: "Liked Songs".into(),
                    detail: widgets::count(self.liked_rows.len(), "song"),
                    look: Look::Liked,
                    action: Action::Open(Page::Liked),
                },
            ));
        }
        let mut names: Vec<((usize, usize, usize), Page)> = Vec::new();
        for playlist in &self.playlists {
            let name = normalize(&playlist.name);
            if let Some(rank) = fit(&name, &query) {
                names.push(((rank, 0, name.len()), Page::Playlist(playlist.key.clone())));
            }
        }
        for artist in &self.shelf.artists {
            let name = normalize(&artist.name);
            if let Some(rank) = fit(&name, &query) {
                names.push(((rank, 1, name.len()), Page::Artist(artist.name.clone())));
            }
        }
        for album in &self.shelf.albums {
            let name = normalize(&album.name);
            if let Some(rank) = fit(&name, &query) {
                names.push(((rank, 2, name.len()), Page::Album(album.key.clone())));
            }
        }
        for folder in self.shelf.folders.all() {
            let name = normalize(&folder.name);
            if let Some(rank) = fit(&name, &query) {
                names.push(((rank, 3, name.len()), Page::Folder(folder.path.clone())));
            }
        }
        names.sort_by_key(|(rank, _)| *rank);
        for (rank, page) in names.into_iter().take(14) {
            let (kind, round) = match &page {
                Page::Artist(_) => ("Artist", true),
                Page::Album(_) => ("Album", false),
                Page::Folder(_) => ("Folder", false),
                _ => ("Playlist", false),
            };
            let covers = self.covers_of(&self.tracks_of(&page));
            ranked.push((
                rank,
                Hit {
                    title: self.page_name(&page),
                    detail: kind.into(),
                    look: Look::Covers(covers, round),
                    action: Action::Open(page),
                },
            ));
        }
        for track in self.search_index.search(&self.palette_state.query).into_iter().take(14) {
            let song = &self.library.tracks[track];
            let rank = fit(&normalize(&song.title), &query).unwrap_or(2);
            ranked.push((
                (rank, 2, song.title.len()),
                Hit {
                    title: song.title.clone(),
                    detail: format!("Song by {}", song.artists.replace(';', ", ")),
                    look: Look::Covers(vec![song.album_id.clone()], false),
                    action: Action::DriftFrom(vec![track]),
                },
            ));
        }
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked.into_iter().map(|(_, hit)| hit).take(24).collect()
    }

    pub(super) fn draw_palette(&mut self, ctx: &egui::Context, palette: &Palette) {
        if !self.palette_state.open {
            return;
        }
        let hits = self.find_anything();
        let count = hits.len();
        let state = &mut self.palette_state;
        state.selected = state.selected.min(count.saturating_sub(1));
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            (
                i.consume_key(none, Key::ArrowUp),
                i.consume_key(none, Key::ArrowDown),
                i.consume_key(none, Key::Enter),
                i.consume_key(none, Key::Escape),
            )
        });
        if down && count > 0 {
            state.selected = (state.selected + 1) % count;
        }
        if up && count > 0 {
            state.selected = (state.selected + count - 1) % count;
        }
        if escape {
            state.open = false;
            return;
        }
        let selected = state.selected;
        let mut chosen = enter.then_some(selected).filter(|_| count > 0);
        let moved = up || down;
        let screen = ctx.content_rect();
        let width = (screen.width() - 40.0).min(620.0);
        let height = (screen.height() * 0.62).min(500.0);
        let modal = egui::Modal::new(egui::Id::unique("vela-palette"))
            .area(
                egui::Modal::default_area(egui::Id::unique("vela-palette"))
                    .anchor(egui::Align2::CENTER_TOP, vec2(0.0, screen.height() * 0.13)),
            )
            .frame(
                egui::Frame::NONE
                    .fill(palette.background)
                    .stroke(egui::Stroke::new(1.0, palette.accent)),
            )
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let (field, _) = ui.allocate_exact_size(vec2(width, 58.0), Sense::hover());
                icons::paint(ui, Icon::Search, pos2(field.left() + 28.0, field.center().y), 24.0, palette.accent);
                let edit = ui.put(
                    Rect::from_min_max(field.min + vec2(50.0, 0.0), field.max - vec2(16.0, 0.0)),
                    egui::TextEdit::singleline(&mut self.palette_state.query)
                        .frame(egui::Frame::NONE)
                        .font(theme::medium(18.0))
                        .hint_text("Find a song, artist, playlist or command")
                        .align(egui::Align2::LEFT_CENTER),
                );
                if edit.changed() {
                    self.palette_state.selected = 0;
                }
                if std::mem::take(&mut self.palette_state.fresh) || !edit.has_focus() {
                    edit.request_focus();
                }
                widgets::hline(ui, field, field.bottom() - 1.0, palette);
                if count == 0 {
                    ui.add_space(26.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("Nothing found").color(palette.muted));
                    });
                    ui.add_space(26.0);
                    return;
                }
                ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    for (index, hit) in hits.iter().enumerate() {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(width, 50.0), Sense::click());
                        widgets::describe(&response, egui::Role::Button, &hit.title);
                        if index == selected && moved {
                            ui.scroll_to_rect(rect, None);
                        }
                        if response.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            self.palette_state.selected = index;
                        }
                        if index == selected {
                            ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
                            ui.painter()
                                .rect_filled(rect.with_max_x(rect.left() + 4.0), 0.0, palette.accent);
                        }
                        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
                        let art = Rect::from_min_size(
                            pos2(rect.left() + 4.0, rect.top()),
                            vec2(49.0, 49.0),
                        );
                        match &hit.look {
                            Look::Icon(icon) => {
                                icons::paint(ui, *icon, art.center(), 24.0, palette.secondary);
                            }
                            Look::Covers(covers, round) => {
                                self.paint_covers(ui, art, covers);
                                if *round {
                                    let around = if index == selected { palette.surface_raised } else { palette.background };
                                    crate::pixel::notch(ui, art, around);
                                }
                            }
                            Look::Liked => self.paint_liked_cover(ui, art, palette),
                        }
                        let y = rect.center().y;
                        let detail = widgets::galley(ui, &hit.detail.to_uppercase(), theme::label(), palette.muted, width * 0.42);
                        let at = pos2(rect.right() - 24.0 - detail.size().x, y - detail.size().y / 2.0);
                        let space = at.x - art.right() - 26.0;
                        ui.painter().galley(at, detail, palette.muted);
                        widgets::text(ui, pos2(art.right() + 14.0, y), &hit.title, theme::medium(15.0), palette.text, space);
                        if response.clicked() {
                            chosen = Some(index);
                        }
                    }
                });
            });
        if modal.backdrop_response.clicked() {
            self.palette_state.open = false;
        }
        if let Some(hit) = chosen.and_then(|index| hits.into_iter().nth(index)) {
            self.palette_state.open = false;
            self.act(hit.action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn closer_matches_rank_first() {
        assert_eq!(fit("tera melos", "tera"), Some(0));
        assert_eq!(fit("the tera", "tera"), Some(1));
        assert_eq!(fit("altera", "tera"), Some(2));
        assert_eq!(fit("melos and tera", "tera mel"), Some(2));
        assert_eq!(fit("nothing", "tera"), None);
    }
}
