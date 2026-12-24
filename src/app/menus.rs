//! Right-click menus and dialogs.

use super::*;
use crate::export::Format;
use crate::icons::{self, Icon};
use crate::widgets;
use egui::containers::menu::{MenuConfig, MenuState, SubMenu};
use egui::{Align2, Key, PopupCloseBehavior, Sense, pos2};

/// A menu row with an icon. Closes the menu when clicked.
pub(super) fn item(ui: &mut Ui, icon: Icon, label: &str, palette: &Palette) -> bool {
    let clicked = row(ui, Some(icon), label, false, palette).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// A menu row to turn on or off. The menu stays open for the next one.
pub(super) fn check(ui: &mut Ui, on: bool, label: &str, palette: &Palette) -> bool {
    let response = row(ui, on.then_some(Icon::Check), label, false, palette);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    response.clicked()
}

/// A menu row that opens more rows beside it.
pub(super) fn branch(ui: &mut Ui, icon: Option<Icon>, label: &str, close: PopupCloseBehavior, palette: &Palette, content: impl FnOnce(&mut Ui)) {
    let response = row(ui, icon, label, true, palette);
    let config = MenuConfig::new().close_behavior(close);
    SubMenu::new().config(config).show(ui, &response, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        content(ui);
    });
}

/// `more` marks a row that opens others, and stays lit while they are open.
fn row(ui: &mut Ui, icon: Option<Icon>, label: &str, more: bool, palette: &Palette) -> egui::Response {
    let galley = widgets::galley(ui, label, theme::regular(14.0), palette.text, 260.0);
    // As wide as the widest row: what is available first is only a guess.
    let room = if ui.is_sizing_pass() { 0.0 } else { ui.available_width() };
    let arrow = if more { 24.0 } else { 0.0 };
    let width = (galley.size().x + 52.0 + arrow).max(room).max(190.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    widgets::describe(&response, egui::Role::Button, label);
    let open = more && MenuState::from_ui(ui, |state, _| state.open_item == Some(SubMenu::id_from_widget_id(response.id)));
    if open || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 0.0, palette.surface_hover);
    }
    if more {
        icons::paint(ui, Icon::ChevronRight, pos2(rect.right() - 16.0, rect.center().y), 12.0, palette.secondary);
    }
    if let Some(icon) = icon {
        icons::paint(ui, icon, pos2(rect.left() + 18.0, rect.center().y), 16.0, palette.secondary);
    }
    let at = pos2(rect.left() + 38.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, palette.text);
    response
}

/// A branch that may be long, such as every playlist.
fn submenu(ui: &mut Ui, label: &str, palette: &Palette, content: impl FnOnce(&mut Ui)) {
    branch(ui, None, label, PopupCloseBehavior::CloseOnClick, palette, |ui| {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, content);
    });
}

impl VelaApp {
    /// Menu for one or more songs. `rows` are their places in the open
    /// playlist, when it is one that can be edited.
    pub(super) fn track_menu(
        &mut self,
        ui: &mut Ui,
        tracks: &[usize],
        rows: Option<(&str, &[usize])>,
        palette: &Palette,
    ) {
        let Some(&first) = tracks.first() else { return };
        ui.spacing_mut().item_spacing.y = 0.0;
        if tracks.iter().any(|track| self.library.tracks[*track].kept_out.is_some()) {
            self.kept_out_menu(ui, tracks, palette);
            return;
        }
        let missing: Vec<usize> = tracks.iter().copied().filter(|track| self.missing(*track)).collect();
        if self.page == Page::Missing && !missing.is_empty() {
            self.missing_menu(ui, &missing, palette);
        }
        if tracks.iter().all(|track| !self.playable(*track)) {
            self.list_menu(ui, tracks, rows, palette);
            return;
        }
        if item(ui, Icon::ListStart, "Play next", palette) {
            self.act(Action::PlayNext(tracks.to_vec()));
        }
        if item(ui, Icon::ListEnd, "Add to queue", palette) {
            self.act(Action::Enqueue(tracks.to_vec()));
        }
        if item(ui, Icon::Sailboat, "Drift from here", palette) {
            self.act(Action::DriftFrom(tracks.to_vec()));
        }
        let there = self.downloadable(tracks);
        if !there.is_empty() && item(ui, Icon::Download, "Download", palette) {
            self.act(Action::Download(there));
        }
        if let [track] = tracks
            && !self.library.tracks[*track].video.is_empty()
        {
            if item(ui, Icon::AudioLines, "Play its radio", palette) {
                self.act(Action::Radio(*track));
            }
            if item(ui, Icon::ExternalLink, "Open in YouTube", palette) {
                self.act(Action::Link(crate::youtube::link(&self.library.tracks[*track].video)));
            }
            // Only where Vela chose the video itself.
            if self.wanted.videos.contains_key(&self.library.tracks[*track].id) {
                if self.wanted.doubtful.contains(&self.library.tracks[*track].id) && item(ui, Icon::Check, "This is the right song", palette) {
                    self.act(Action::Judge(*track, true));
                }
                if item(ui, Icon::Search, "Wrong song, try another", palette) {
                    self.act(Action::Judge(*track, false));
                }
            }
        }
        ui.separator();
        self.list_menu(ui, tracks, rows, palette);
        if tracks.len() > 1 || !missing.is_empty() {
            return;
        }
        self.place_menu(ui, first, palette);
    }

    /// How to fill the gap, or where to buy the song.
    fn missing_menu(&mut self, ui: &mut Ui, missing: &[usize], palette: &Palette) {
        if let [track] = missing {
            if item(ui, Icon::Folder, "Choose the file", palette) {
                self.act(Action::FillByHand(*track));
            }
            ui.separator();
            let song = self.song_of(*track);
            for (shop, link) in crate::wanted::shops(&song) {
                if item(ui, Icon::ShoppingCart, &format!("Find on {shop}"), palette) {
                    self.act(Action::Link(link));
                }
            }
        }
        if item(ui, Icon::Copy, "Copy title and artist", palette) {
            self.act(Action::Copy(self.songs_as_text(missing)));
        }
        if item(ui, Icon::X, "Take off this list", palette) {
            self.act(Action::Skip(missing.to_vec()));
        }
        ui.separator();
    }

    fn list_menu(&mut self, ui: &mut Ui, tracks: &[usize], rows: Option<(&str, &[usize])>, palette: &Palette) {
        let all_liked = tracks.iter().all(|track| self.liked.contains(track));
        let (icon, label) = if all_liked {
            (Icon::HeartFilled, "Remove from Liked Songs")
        } else {
            (Icon::Heart, "Add to Liked Songs")
        };
        if item(ui, icon, label, palette) {
            self.act(Action::Like(tracks.to_vec(), !all_liked));
        }
        self.add_to_menu(ui, tracks, "", palette);
        if let Some((key, rows)) = rows
            && item(ui, Icon::Trash2, "Remove from this playlist", palette)
        {
            self.act(Action::RemoveRows(key.to_owned(), rows.to_vec()));
        }
        if item(ui, Icon::EyeOff, "Hide", palette) {
            self.act(Action::Hide(tracks.to_vec(), true));
        }
    }

    /// The playlists to add songs to, and a new one with a name to suggest.
    fn add_to_menu(&mut self, ui: &mut Ui, tracks: &[usize], name: &str, palette: &Palette) {
        let lists: Vec<(String, String)> =
            self.playlists.iter().map(|playlist| (playlist.key.clone(), playlist.name.clone())).collect();
        submenu(ui, "Add to playlist", palette, |ui| {
            if item(ui, Icon::Plus, "New playlist", palette) {
                self.act(Action::NewPlaylist(tracks.to_vec(), name.to_owned()));
            }
            ui.separator();
            for (key, name) in lists {
                if item(ui, Icon::ListMusic, &name, palette) {
                    self.act(Action::AddTo(key, tracks.to_vec()));
                }
            }
        });
    }

    fn place_menu(&mut self, ui: &mut Ui, first: usize, palette: &Palette) {
        ui.separator();
        let credits = self.shelf.artists_of[first].clone();
        if let [artist] = credits.as_slice() {
            if item(ui, Icon::UserRound, "Go to artist", palette) {
                let name = self.shelf.artists[*artist].name.clone();
                self.act(Action::Open(Page::Artist(name)));
            }
        } else {
            submenu(ui, "Go to artist", palette, |ui| {
                for artist in credits {
                    let name = self.shelf.artists[artist].name.clone();
                    if item(ui, Icon::UserRound, &name, palette) {
                        self.act(Action::Open(Page::Artist(name)));
                    }
                }
            });
        }
        if let Some(album) = self.shelf.album_of[first]
            && item(ui, Icon::Disc3, "Go to album", palette)
        {
            let key = self.shelf.albums[album].key.clone();
            self.act(Action::Open(Page::Album(key)));
        }
        if let Some(folder) = self.folder_of(first)
            && item(ui, Icon::Folder, "Go to folder", palette)
        {
            self.act(Action::Open(folder));
        }
        ui.separator();
        if item(ui, Icon::Copy, "Copy title and artist", palette) {
            let track = &self.library.tracks[first];
            let text = format!("{} – {}", track.title, track.artists.replace(';', ","));
            self.act(Action::Copy(text));
        }
        if item(ui, Icon::Folder, &format!("Show in {}", crate::system::FILES), palette) {
            self.act(Action::Reveal(first));
        }
        if self.wanted.found.contains_key(&self.library.tracks[first].id)
            && item(ui, Icon::X, "This is the wrong file", palette)
        {
            self.act(Action::Unlink(first));
        }
    }

    /// Menu for a playlist, album or artist, in the sidebar or on its page.
    pub(super) fn page_menu(&mut self, ui: &mut Ui, page: &Page, palette: &Palette) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let tracks = self.tracks_of(page);
        if !matches!(page, Page::Person(_)) && item(ui, Icon::PlayFilled, "Play", palette) {
            self.act(Action::PlayPage(page.clone()));
        }
        // Only its name is known so far.
        if tracks.is_empty() && matches!(page, Page::Release(_) | Page::Person(_)) {
            if item(ui, Icon::Compass, "Open", palette) {
                self.act(Action::Open(page.clone()));
            }
            return;
        }
        let key = page.key();
        let origin = Origin {
            key: key.clone(),
            name: self.page_name(page),
        };
        if item(ui, Icon::Shuffle, "Shuffle", palette) && !tracks.is_empty() {
            self.act(Action::Play {
                at: seed() as usize % tracks.len(),
                tracks: tracks.clone(),
                origin,
                shuffle: true,
            });
        }
        if item(ui, Icon::ListEnd, "Add to queue", palette) {
            self.act(Action::Enqueue(tracks.clone()));
        }
        if item(ui, Icon::Sailboat, "Drift from here", palette) {
            self.act(Action::DriftFrom(tracks.iter().copied().take(25).collect()));
        }
        ui.separator();
        let files = tracks.iter().any(|track| !self.missing(*track));
        for (label, format, on) in [("Export as CSV", Format::Csv, !tracks.is_empty()), ("Export as M3U8", Format::M3u8, files)] {
            if on && item(ui, Icon::Download, label, palette) {
                self.act(Action::Export(self.whole(page), self.page_name(page), format));
            }
        }
        let pinned = self.settings.pins.contains(&key);
        let (icon, label) = if pinned {
            (Icon::PinOff, "Unpin")
        } else {
            (Icon::Pin, "Pin to the top")
        };
        // The sidebar knows only what is in the library.
        if !matches!(page, Page::Release(_)) && item(ui, icon, label, palette) {
            self.act(Action::Pin(key.clone()));
        }
        if let Page::Playlist(_) = page
            && let Some(playlist) = self.playlist(&key)
        {
            let edited = playlist.stored.is_some() && playlist.source.is_some();
            if item(ui, Icon::Pencil, "Rename", palette) {
                self.act(Action::AskRename(key.clone()));
            }
            if edited && item(ui, Icon::History, "Restore imported version", palette) {
                self.act(Action::RevertPlaylist(key.clone()));
            }
            if item(ui, Icon::Trash2, "Delete playlist", palette) {
                self.act(Action::DeletePlaylist(key));
            }
        } else {
            let name = self.page_name(page);
            if item(ui, Icon::ListPlus, "Save as playlist", palette) {
                self.act(Action::NewPlaylist(tracks.clone(), name.clone()));
            }
            self.add_to_menu(ui, &tracks, &name, palette);
        }
    }

    /// The songs of a page, with those that have no file.
    pub(super) fn whole(&self, page: &Page) -> Vec<usize> {
        let mut tracks = self.tracks_of(page);
        match page {
            Page::Playlist(key) => tracks.extend(self.playlist(key).into_iter().flat_map(|list| &list.absent)),
            Page::Liked => {
                let ids = self.settings.favorites.iter().rev().filter_map(|id| self.ids.get(id).copied());
                tracks = ids.collect();
            }
            _ => {}
        }
        tracks
    }

    pub(super) fn tracks_of(&self, page: &Page) -> Vec<usize> {
        match page {
            Page::Liked => self.liked_rows.clone(),
            Page::Missing => self.missing_rows.clone(),
            Page::Hidden => self.kept_out(),
            Page::Folder(path) => self.folder_songs(path),
            Page::Songs => self.files.clone(),
            Page::Artist(name) => self
                .shelf
                .artist(name)
                .map(|index| self.shelf.artists[index].tracks.clone())
                .unwrap_or_default(),
            Page::Album(key) => self
                .shelf
                .find(key)
                .map(|album| if album.tracks.is_empty() { album.rest.clone() } else { album.tracks.clone() })
                .unwrap_or_default(),
            Page::Release(id) => self.discover.songs(id).cloned().unwrap_or_default(),
            Page::Playlist(key) => self
                .playlist(key)
                .map(|playlist| playlist.tracks.clone())
                .unwrap_or_default(),
            Page::Mix(index) => self
                .home
                .mixes
                .get(*index)
                .map(|mix| mix.tracks.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub(super) fn draw_dialog(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut close = false;
        let frame = egui::Frame::new()
            .fill(palette.background)
            .stroke(egui::Stroke::new(1.0, palette.accent))
            .inner_margin(24);
        let response = egui::Modal::new(egui::Id::unique("vela-dialog"))
            .frame(frame)
            .show(ctx, |ui| match &mut dialog {
                Dialog::Name {
                    title,
                    text,
                    key,
                    tracks,
                } => {
                    ui.set_width(360.0);
                    ui.label(egui::RichText::new(format!("{title}.")).font(theme::display(22.0)));
                    ui.add_space(12.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(text)
                            .hint_text("Name")
                            .font(theme::regular(16.0))
                            .background_color(palette.surface_raised)
                            .margin(vec2(12.0, 10.0))
                            .desired_width(f32::INFINITY)
                            .char_limit(120),
                    );
                    if !edit.has_focus() && !edit.lost_focus() {
                        edit.request_focus();
                    }
                    ui.add_space(16.0);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let mut save = false;
                    ui.horizontal(|ui| {
                        let label = if key.is_some() { "Rename" } else { "Create" };
                        save = widgets::button(ui, None, label, true, palette).clicked();
                        close = widgets::button(ui, None, "Cancel", false, palette).clicked();
                    });
                    if (save || enter) && !text.trim().is_empty() {
                        self.actions.push(match key.take() {
                            Some(key) => Action::Rename(key, text.clone()),
                            None => Action::CreatePlaylist(text.clone(), std::mem::take(tracks)),
                        });
                        close = true;
                    }
                }
                Dialog::ClearHistory => {
                    ui.set_width(380.0);
                    ui.label(egui::RichText::new("Clear play history?").font(theme::display(22.0)));
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(
                            "The Logbook, recently played and play counts start over. \
                             Likes and playlists stay.",
                        )
                        .color(palette.secondary),
                    );
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, Some(Icon::Trash2), "Clear history", true, palette)
                            .clicked()
                        {
                            self.actions.push(Action::ClearHistory);
                            close = true;
                        }
                        close |= widgets::button(ui, None, "Keep it", false, palette).clicked();
                    });
                }
                Dialog::Shortcuts => {
                    ui.set_width(660.0_f32.min(ctx.content_rect().width() - 80.0));
                    ui.label(egui::RichText::new("Shortcuts.").font(theme::display(22.0)));
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .max_height(ctx.content_rect().height() - 180.0)
                        .show(ui, |ui| {
                            ui.columns(2, |columns| {
                                for (index, (group, keys)) in
                                    actions::SHORTCUTS.iter().enumerate()
                                {
                                    let ui = &mut columns[index % 2];
                                    ui.label(
                                        egui::RichText::new(group.to_uppercase())
                                            .font(theme::label())
                                            .color(palette.accent),
                                    );
                                    for (key, what) in *keys {
                                        ui.horizontal(|ui| {
                                            ui.add_sized(
                                                [116.0, 22.0],
                                                egui::Label::new(
                                                    egui::RichText::new(crate::system::keys(key))
                                                        .font(theme::label()),
                                                )
                                                .halign(egui::Align::LEFT),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(*what)
                                                        .color(palette.secondary),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    }
                                    ui.add_space(14.0);
                                }
                            });
                        });
                }
            });
        if !close && !response.should_close() {
            self.dialog = Some(dialog);
        }
    }

    pub(super) fn draw_toast(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(toast) = &self.toast else { return };
        let now = Instant::now();
        if now >= toast.until || toast.text.is_empty() {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(toast.until - now);
        let (text, undo) = (toast.text.clone(), toast.undo.clone());
        let lift = if self.mini.is_some() { 8.0 } else { player_bar::HEIGHT + 16.0 };
        egui::Area::new(egui::Id::unique("vela-toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -lift))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(palette.text)
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let width = (ctx.content_rect().width() - 220.0).clamp(160.0, 520.0);
                            let galley = widgets::galley(
                                ui,
                                &text,
                                theme::medium(14.0),
                                palette.background,
                                width,
                            );
                            let (rect, _) =
                                ui.allocate_exact_size(galley.size(), Sense::hover());
                            ui.painter().galley(rect.min, galley, palette.background);
                            if let Some(undo) = undo {
                                let label = egui::RichText::new("Undo")
                                    .font(theme::bold(14.0))
                                    .color(palette.background)
                                    .underline();
                                if ui
                                    .add(egui::Label::new(label).sense(Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.actions.push(undo);
                                }
                            }
                        });
                    });
            });
    }
}
