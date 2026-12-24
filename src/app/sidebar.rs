//! The library index: playlists, albums or artists, one ruled line each.

use super::pages::Card;
use super::*;
use crate::icons::{self, Icon};
use crate::parts::Part;
use crate::pixel;
use crate::settings::{LibraryFilter, LibrarySort};
use crate::widgets::Cell;
use egui::{Sense, Stroke, StrokeKind};

const ROW: f32 = 46.0;
const RAIL: f32 = 56.0;
const TABS: f32 = 40.0;

#[derive(Clone)]
struct Item {
    page: Page,
    key: String,
    name: String,
    detail: String,
    covers: Vec<String>,
    pinned: bool,
    round: bool,
}

impl Item {
    fn new(card: Card) -> Self {
        Self {
            key: card.page.key(),
            page: card.page,
            name: card.title,
            detail: card.detail,
            covers: card.covers,
            pinned: false,
            round: card.round,
        }
    }
}

#[derive(Default)]
pub(super) struct SidebarState {
    items: Vec<Item>,
    query: String,
    searching: bool,
    /// The list has to be rebuilt.
    pub dirty: bool,
    built_for: Option<(LibraryFilter, LibrarySort, String)>,
}

/// Songs being dragged, from any list.
#[derive(Clone)]
pub(super) struct DraggedTracks {
    pub tracks: Vec<usize>,
    /// Playlist and rows they came from, for reordering.
    pub rows: Option<(String, Vec<usize>)>,
    /// What the pointer carries: a song, a folder, or how many songs.
    pub label: String,
}

impl VelaApp {
    fn build_items(&mut self) {
        let state = (
            self.settings.library_filter,
            self.settings.library_sort,
            self.sidebar.query.clone(),
        );
        if !self.sidebar.dirty && self.sidebar.built_for.as_ref() == Some(&state) {
            return;
        }
        let query = normalize(&state.2);
        struct Row {
            item: Item,
            added: i64,
            size: usize,
        }
        let row = |card: Card, added: i64, size: usize| Row { item: Item::new(card), added, size };
        let shelf = &self.shelf;
        let mut rows: Vec<Row> = match state.0 {
            LibraryFilter::Playlists => {
                let newest = |playlist: &Playlist| playlist.added.iter().flatten().copied().max().unwrap_or(0);
                let lists = self.playlists.iter();
                lists.map(|playlist| row(self.playlist_card(playlist), newest(playlist), playlist.tracks.len())).collect()
            }
            LibraryFilter::Albums => {
                let albums = shelf.albums.iter().enumerate();
                albums.map(|(index, album)| row(self.album_card(index), album.added, album.tracks.len())).collect()
            }
            LibraryFilter::Artists => {
                let newest = |artist: &shelf::Artist| artist.albums.iter().map(|album| shelf.albums[*album].added).max().unwrap_or(0);
                let artists = shelf.artists.iter().enumerate();
                artists.map(|(index, artist)| row(self.artist_card(index), newest(artist), artist.tracks.len())).collect()
            }
            LibraryFilter::Folders => {
                let folders = &shelf.folders;
                let top = folders.find("").filter(|_| query.is_empty());
                // A search looks inside them as well.
                let listed: Vec<_> = top.map_or_else(|| folders.all().collect(), |top| folders.inside(top).collect());
                listed.into_iter().map(|folder| row(self.folder_card(folder), folder.added, folder.total)).collect()
            }
        };
        rows.retain(|row| {
            query.is_empty()
                || normalize(&row.item.name).contains(&query)
                || normalize(&row.item.detail).contains(&query)
        });
        let opened = |key: &str| self.last_opened.get(key).copied().unwrap_or(0);
        rows.sort_by_cached_key(|row| {
            let name = normalize(&row.item.name);
            let rank = match state.1 {
                LibrarySort::Recent => (-opened(&row.item.key), -row.added),
                LibrarySort::Added => (-row.added, 0),
                LibrarySort::Name => (0, 0),
                LibrarySort::Size => (-(row.size as i64), 0),
            };
            (rank, name)
        });
        let mut items: Vec<Item> = rows.into_iter().map(|row| row.item).collect();
        if state.0 == LibraryFilter::Folders
            && query.is_empty()
            && let Some(top) = shelf.folders.find("")
        {
            let all = Item::new(self.folder_card(top));
            items.insert(0, Item { name: "All folders".into(), pinned: true, ..all });
        }
        if state.0 == LibraryFilter::Playlists && self.settings.shows(Part::Likes) && (query.is_empty() || "liked songs".contains(&query))
        {
            items.insert(
                0,
                Item {
                    page: Page::Liked,
                    key: "liked".into(),
                    name: "Liked Songs".into(),
                    detail: widgets::count(self.liked_rows.len(), "song"),
                    covers: Vec::new(),
                    pinned: true,
                    round: false,
                },
            );
        }
        for item in &mut items {
            item.pinned |= self.settings.pins.contains(&item.key);
        }
        items.sort_by_key(|item| !item.pinned);
        self.sidebar.items = items;
        self.sidebar.dirty = false;
        self.sidebar.built_for = Some(state);
    }

    /// The tabs that are shown.
    pub(super) fn library_tabs(&self) -> Vec<(LibraryFilter, &'static str, Part)> {
        let mut tabs = vec![
            (LibraryFilter::Playlists, "Playlists", Part::PlaylistTab),
            (LibraryFilter::Albums, "Albums", Part::AlbumTab),
            (LibraryFilter::Artists, "Artists", Part::ArtistTab),
            (LibraryFilter::Folders, "Folders", Part::FolderTab),
        ];
        tabs.retain(|(.., part)| self.settings.shows(*part));
        tabs
    }

    pub(super) fn draw_sidebar(&mut self, ui: &mut Ui, palette: &Palette) {
        if self.library_tabs().is_empty() {
            return;
        }
        self.build_items();
        let narrow = self.settings.sidebar_collapsed || ui.available_width() < 860.0;
        let panel = if narrow {
            egui::Panel::left("vela-rail").exact_size(RAIL).resizable(false)
        } else {
            egui::Panel::left("vela-sidebar")
                .default_size(272.0)
                .size_range(220.0..=(ui.available_width() * 0.45).clamp(260.0, 640.0))
                .resizable(true)
        };
        panel
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(palette.page()))
            .show(ui, |ui| {
                // Without this a panel shrinks back to what is in it.
                ui.expand_to_include_rect(ui.max_rect());
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let area = ui.max_rect();
                widgets::vline(ui, area, area.right() - 1.0, palette);
                if narrow {
                    self.draw_rail(ui, palette);
                } else {
                    self.draw_full_sidebar(ui, palette);
                }
            });
    }

    fn draw_rail(&mut self, ui: &mut Ui, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(RAIL, TABS), Sense::hover());
        let expand = Cell::new("Expand the library (Ctrl B)").icon(Icon::PanelLeft);
        if expand.show(ui, rect.with_max_x(rect.right() - 1.0), "expand", palette).clicked() {
            self.settings.sidebar_collapsed = false;
            self.persist();
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        let items = std::mem::take(&mut self.sidebar.items);
        let side = RAIL - 1.0;
        egui::ScrollArea::vertical()
            .id_salt("vela-rail-list")
            .content_margin(SHORE)
            .auto_shrink(false)
            .show_rows(ui, side, items.len(), |ui, range| {
                for item in &items[range] {
                    let (art, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
                    widgets::describe(&response, egui::Role::Button, &item.name);
                    self.item_art(ui, item, art, palette);
                    let here = self.page == item.page;
                    if here || response.hovered() || response.has_focus() {
                        let color = if here { palette.accent } else { palette.text };
                        pixel::handles(ui, art.shrink(3.0), color);
                    }
                    self.after_item(ui, item, &response, palette);
                    response.on_hover_text(&item.name);
                }
            });
        self.sidebar.items = items;
    }

    fn draw_full_sidebar(&mut self, ui: &mut Ui, palette: &Palette) {
        let width = ui.available_width() - 1.0;
        let (tabs, _) = ui.allocate_exact_size(vec2(width, TABS), Sense::hover());
        let names = self.library_tabs();
        // Each as wide as its name needs, with the rest shared out.
        let widths: Vec<f32> = names.iter().map(|(_, label, _)| Cell::new(label).text(label).width(ui)).collect();
        let spare = (width - widths.iter().sum::<f32>()) / widths.len() as f32;
        let mut left = tabs.left();
        for (index, (filter, label, part)) in names.into_iter().enumerate() {
            let last = index + 1 == widths.len();
            let right = if last { tabs.right() } else { (left + widths[index] + spare).floor() };
            let rect = Rect::from_min_max(pos2(left, tabs.top()), pos2(right, tabs.bottom() - 1.0));
            let on = self.settings.library_filter == filter;
            let tab = Cell::new(label).text(label).active(on).show(ui, rect, label, palette);
            self.part_menu(&tab, Some(part));
            // Songs carried here from another tab are on their way to a playlist.
            let carried = filter == LibraryFilter::Playlists && tab.dnd_hover_payload::<DraggedTracks>().is_some();
            if (tab.clicked() || carried) && !on {
                self.settings.library_filter = filter;
                self.persist();
            }
            if !last {
                widgets::vline(ui, tabs, right, palette);
            }
            left = right;
        }
        widgets::hline(ui, tabs, tabs.bottom() - 1.0, palette);
        self.draw_library_tools(ui, width, palette);
        if self.sidebar.searching {
            self.draw_library_search(ui, width, palette);
        }

        let list = ui.available_rect_before_wrap();
        let mut ui = ui.new_child(UiBuilder::new().max_rect(list));
        let ui = &mut ui;
        let items = std::mem::take(&mut self.sidebar.items);
        if items.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Nothing matches.").color(palette.muted));
            });
        } else if self.settings.sidebar_grid {
            self.draw_items_grid(ui, &items, palette);
        } else {
            self.draw_items_list(ui, &items, palette);
        }
        self.sidebar.items = items;
    }

    fn draw_library_tools(&mut self, ui: &mut Ui, width: f32, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, TABS), Sense::hover());
        let grid = self.settings.sidebar_grid;
        let mut right = rect.right();
        for (id, icon, label) in [
            (0, Icon::PanelLeft, "Collapse the library (Ctrl B)"),
            (
                1,
                if grid { Icon::LayoutList } else { Icon::LayoutGrid },
                if grid { "Show as a list" } else { "Show as covers" },
            ),
            (2, Icon::Plus, "New playlist (Ctrl N)"),
            (3, Icon::Search, "Search your library"),
        ] {
            let cell = Rect::from_min_max(pos2(right - 37.0, rect.top()), pos2(right, rect.bottom() - 1.0));
            let on = id == 3 && self.sidebar.searching;
            let button = Cell::new(label).icon(icon).active(on).show(ui, cell, ("library", id), palette);
            if id == 2 && let Some(dragged) = button.dnd_release_payload::<DraggedTracks>() {
                self.act(Action::NewPlaylist(dragged.tracks.clone(), String::new()));
            }
            if button.clicked() {
                match id {
                    0 => self.settings.sidebar_collapsed = true,
                    1 => self.settings.sidebar_grid = !grid,
                    2 => self.act(Action::NewPlaylist(Vec::new(), String::new())),
                    _ => {
                        self.sidebar.searching = !self.sidebar.searching;
                        self.sidebar.query.clear();
                    }
                }
                self.persist();
            }
            right = cell.left() - 1.0;
            widgets::vline(ui, rect, right, palette);
        }
        let sort = self.settings.library_sort;
        let cell = Rect::from_min_max(rect.min, pos2(right, rect.bottom() - 1.0));
        let label = format!("Sorted by {}", sort.label().to_lowercase());
        let button = Cell::new(&label)
            .text(sort.label())
            .show(ui, cell, "library-sort", palette);
        egui::Popup::menu(&button).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for option in LibrarySort::ALL {
                let icon = if option == sort { Icon::Check } else { Icon::ArrowDownUp };
                if menus::item(ui, icon, option.label(), palette) {
                    self.settings.library_sort = option;
                    self.persist();
                }
            }
            let youtube = self.settings.shows(Part::PlaylistTab) && self.playlists.iter().any(|playlist| playlist.youtube);
            if youtube && menus::item(ui, Icon::Search, "Only from YouTube", palette) {
                self.settings.library_filter = LibraryFilter::Playlists;
                self.sidebar.searching = true;
                self.sidebar.query = "YouTube".into();
                self.persist();
            }
        });
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    fn draw_library_search(&mut self, ui: &mut Ui, width: f32, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, TABS), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, palette.surface_raised);
        let edit = ui.put(
            rect.shrink2(vec2(14.0, 4.0)),
            egui::TextEdit::singleline(&mut self.sidebar.query)
                .frame(egui::Frame::NONE)
                .hint_text("Name of a playlist, album, artist or folder")
                .align(egui::Align2::LEFT_CENTER),
        );
        if self.sidebar.query.is_empty() && !edit.has_focus() && !edit.lost_focus() {
            edit.request_focus();
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.sidebar.searching = false;
            self.sidebar.query.clear();
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    fn draw_items_list(&mut self, ui: &mut Ui, items: &[Item], palette: &Palette) {
        let playing_key = self.origin.key.clone();
        egui::ScrollArea::vertical()
            .id_salt(("vela-library", self.settings.library_filter as u8))
            .content_margin(SHORE)
            .auto_shrink(false)
            .show_rows(ui, ROW, items.len(), |ui, range| {
                for item in &items[range] {
                    let width = ui.available_width() - 1.0;
                    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
                    widgets::describe(&response, egui::Role::Button, &item.name);
                    let selected = self.page == item.page;
                    if selected || response.hovered() || response.has_focus() {
                        let fill = if selected { palette.surface_hover } else { palette.surface_raised };
                        ui.painter().rect_filled(rect, 0.0, fill);
                    }
                    let art = Rect::from_min_size(rect.min, vec2(ROW - 1.0, ROW - 1.0));
                    self.item_art(ui, item, art, palette);
                    let playing = !playing_key.is_empty() && playing_key == item.key;
                    let y = rect.center().y;
                    let mut right = rect.right() - 14.0;
                    if playing {
                        widgets::playing_bars(ui, pos2(right - 6.0, y), self.player.is_playing(), palette.accent);
                        right -= 24.0;
                    }
                    if item.pinned && item.page != Page::Liked {
                        icons::paint(ui, Icon::PinFilled, pos2(right - 5.0, y), 12.0, palette.muted);
                        right -= 22.0;
                    }
                    let x = art.right() + 12.0;
                    let color = if playing { palette.accent } else { palette.text };
                    widgets::text(ui, pos2(x, y - 8.0), &item.name, theme::medium(14.0), color, right - x);
                    widgets::caption(ui, pos2(x, y + 10.0), &item.detail, palette.muted, right - x);
                    if selected {
                        ui.painter()
                            .rect_filled(rect.with_min_x(rect.right() - 3.0), 0.0, palette.accent);
                    }
                    widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
                    self.after_item(ui, item, &response, palette);
                }
            });
    }

    /// Covers edge to edge, named when pointed at.
    fn draw_items_grid(&mut self, ui: &mut Ui, items: &[Item], palette: &Palette) {
        let width = ui.available_width() - 1.0;
        let columns = (width / 88.0).floor().max(2.0) as usize;
        let side = width / columns as f32;
        egui::ScrollArea::vertical()
            .id_salt(("vela-library-grid", self.settings.library_filter as u8))
            .content_margin(SHORE)
            .auto_shrink(false)
            .show_rows(ui, side, items.len().div_ceil(columns), |ui, range| {
                for row in range {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, side), Sense::hover());
                    for column in 0..columns {
                        let Some(item) = items.get(row * columns + column) else {
                            break;
                        };
                        let min = pos2(rect.left() + column as f32 * side, rect.top());
                        let art = Rect::from_min_size(min, vec2(side - 1.0, side - 1.0));
                        let response =
                            ui.interact(art, ui.scope_id().with(("card", &item.key)), Sense::click());
                        widgets::describe(&response, egui::Role::Button, &item.name);
                        self.item_art(ui, item, art, palette);
                        let here = self.page == item.page;
                        if here || response.hovered() || response.has_focus() {
                            let strip = art.with_min_y(art.bottom() - 24.0);
                            ui.painter().rect_filled(strip, 0.0, palette.background);
                            widgets::text(
                                ui,
                                pos2(strip.left() + 7.0, strip.center().y),
                                &item.name,
                                theme::medium(12.0),
                                palette.text,
                                strip.width() - 10.0,
                            );
                            let color = if here { palette.accent } else { palette.text };
                            pixel::handles(ui, art.shrink(3.0), color);
                        }
                        self.after_item(ui, item, &response, palette);
                    }
                }
            });
    }

    fn item_art(&mut self, ui: &Ui, item: &Item, rect: Rect, palette: &Palette) {
        if item.page == Page::Liked {
            self.paint_liked_cover(ui, rect, palette);
        } else {
            self.paint_covers(ui, rect, &item.covers);
            if item.round {
                pixel::notch(ui, rect, palette.background);
            }
        }
    }

    /// Clicks, the menu, and dropping songs onto a playlist.
    fn after_item(&mut self, ui: &Ui, item: &Item, response: &egui::Response, palette: &Palette) {
        if response.clicked() {
            self.act(Action::Open(item.page.clone()));
        }
        if response.double_clicked() {
            let tracks = self.tracks_of(&item.page);
            self.act(Action::Play {
                tracks,
                at: 0,
                origin: Origin {
                    key: item.key.clone(),
                    name: item.name.clone(),
                },
                shuffle: false,
            });
        }
        egui::Popup::context_menu(response).show(|ui| self.page_menu(ui, &item.page, palette));
        if !matches!(item.page, Page::Playlist(_) | Page::Liked) {
            return;
        }
        if response.dnd_hover_payload::<DraggedTracks>().is_some() {
            ui.painter().rect_stroke(
                response.rect,
                0.0,
                Stroke::new(2.0, palette.accent),
                StrokeKind::Inside,
            );
        }
        if let Some(dragged) = response.dnd_release_payload::<DraggedTracks>() {
            let tracks = dragged.tracks.clone();
            self.act(match &item.page {
                Page::Liked => Action::Like(tracks, true),
                _ => Action::AddTo(item.key.clone(), tracks),
            });
        }
    }
}
