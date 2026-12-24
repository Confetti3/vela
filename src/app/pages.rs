//! Song-list pages with their headers, the cover grids, and search. A page is
//! ruled edge to edge into cells; nothing floats.

use super::sidebar::DraggedTracks;
use super::*;
use crate::export::Format;
use crate::icons::{self, Icon};
use crate::pixel;
use crate::widgets::Cell;
use egui::{ScrollArea, Sense};

/// Height of a ruled strip of controls.
const ACTIONS: f32 = 48.0;
/// Room under a card's cover for its two lines.
const CARD_FOOT: f32 = 58.0;

/// What a header shows about the page.
struct Hero {
    kind: &'static str,
    title: String,
    detail: String,
    covers: Vec<String>,
    round: bool,
}

/// The space above a section, and the height of its heading.
pub(super) const SECTION_GAP: f32 = 34.0;
pub(super) const SECTION: f32 = 50.0;

/// A button of a ruled strip: icon, name, what it does.
type Button = (Icon, &'static str, &'static str, Action);

/// A clickable card with a cover.
#[derive(Clone)]
pub(super) struct Card {
    pub page: Page,
    pub title: String,
    pub detail: String,
    pub covers: Vec<String>,
    pub round: bool,
}

/// How long a playlist is, and where it is from when that is YouTube.
pub(super) fn playlist_detail(playlist: &Playlist) -> String {
    let songs = widgets::count(playlist.tracks.len(), "song");
    if playlist.youtube { format!("{songs}, YouTube") } else { songs }
}

impl VelaApp {
    pub(super) fn draw_page(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // Another page starts without the last one's filter and order.
        if self.list.page.as_ref() != Some(&self.page) {
            self.list = ListState { page: Some(self.page.clone()), ..ListState::default() };
        }
        match self.page.clone() {
            Page::Home => self.draw_home(ui, palette),
            Page::Discover => self.draw_discover(ui, palette),
            Page::Person(id) => self.draw_person(ui, &id, palette),
            Page::Search => self.draw_search(ui, palette),
            Page::Sky => self.draw_sky(ui, palette),
            Page::Logbook => self.draw_logbook(ui, palette),
            Page::Profile => self.draw_profile(ui, palette),
            Page::Settings => self.draw_settings(ui, palette),
            Page::Import => self.draw_import(ui, palette),
            Page::Milkdrop => self.draw_milkdrop(ui, palette),
            Page::Artists | Page::Albums | Page::Playlists => self.draw_grid_page(ui, palette),
            page => self.draw_collection(ui, &page, palette),
        }
    }

    fn hero(&self, page: &Page) -> Hero {
        let tracks = self.page_songs();
        let seconds: u64 = tracks
            .iter()
            .map(|track| self.library.tracks[*track].duration_seconds)
            .sum();
        let songs = widgets::count(tracks.len(), "song");
        let total = format!("{songs}, {}", widgets::format_total(seconds));
        let title = self.page_name(page);
        match page {
            Page::Liked => Hero {
                kind: "Playlist",
                title,
                detail: total,
                covers: Vec::new(),
                round: false,
            },
            Page::Missing => Hero {
                kind: "Settings",
                title,
                detail: total,
                covers: Vec::new(),
                round: false,
            },
            Page::Hidden => Hero {
                kind: "Settings",
                title,
                detail: self.kept_out_detail(&tracks),
                covers: Vec::new(),
                round: false,
            },
            Page::Folder(path) => Hero {
                kind: "Folder",
                title,
                detail: format!("{}  ·  {total}", folders::place(path)),
                covers: self.covers_of(&tracks),
                round: false,
            },
            Page::Artist(name) => {
                let artist = self.shelf.artist(name).map(|i| &self.shelf.artists[i]);
                let plays: u32 = tracks.iter().map(|track| self.plays[*track].0).sum();
                let mut detail = total;
                if plays > 0 {
                    detail.push_str(&format!("  ·  played {plays} times"));
                }
                Hero {
                    kind: "Artist",
                    title,
                    detail,
                    covers: artist.map(|a| vec![a.cover.clone()]).unwrap_or_default(),
                    round: true,
                }
            }
            Page::Album(key) => {
                let album = self.shelf.find(key);
                let away = tracks.iter().filter(|track| !self.playable(**track)).count();
                let total = if away == 0 { total } else { format!("{total}  ·  {away} not here yet") };
                Hero {
                    kind: "Album",
                    title,
                    detail: album.map_or(String::new(), |a| format!("{}  ·  {total}", a.artist)),
                    covers: album.map(|a| vec![a.cover.clone()]).unwrap_or_default(),
                    round: false,
                }
            }
            Page::Release(id) => {
                let (detail, covers) = self.release_hero(id);
                let detail = if tracks.is_empty() { detail } else { format!("{detail}  ·  {total}") };
                Hero { kind: "Album", title, detail, covers, round: false }
            }
            Page::Mix(index) => Hero {
                kind: "Made from your library",
                title,
                detail: self.home.mixes.get(*index).map_or(String::new(), |mix| {
                    format!("{}  ·  {total}", mix.detail)
                }),
                covers: self.covers_of(&tracks),
                round: false,
            },
            Page::Songs => Hero {
                kind: "Library",
                title,
                detail: format!(
                    "{}, {} and {}",
                    widgets::count(self.files.len(), "song"),
                    widgets::count(self.shelf.albums.len(), "album"),
                    widgets::count(self.shelf.artists.len(), "artist")
                ),
                covers: self.covers_of(&self.liked_rows),
                round: false,
            },
            _ => Hero {
                kind: "Playlist",
                title,
                detail: total,
                covers: self.covers_of(&tracks),
                round: false,
            },
        }
    }

    fn draw_collection(&mut self, ui: &mut Ui, page: &Page, palette: &Palette) {
        let hero = self.hero(page);
        let base = self.page_tracks();
        ScrollArea::vertical()
            .id_salt(("page", page.key()))
            .content_margin(SHORE)
            .auto_shrink(false)
            .show(ui, |ui| {
                self.draw_hero(ui, page, &hero, palette);
                self.draw_page_actions(ui, page, &base, palette);
                if let Page::Release(id) = page {
                    if !base.is_empty() {
                        self.draw_table(ui, &base, palette);
                    }
                    self.draw_release_rest(ui, id, palette);
                    return;
                }
                if let Page::Folder(path) = page {
                    self.draw_folders(ui, path, palette);
                    if base.is_empty() {
                        return;
                    }
                }
                self.draw_table(ui, &base, palette);
                if let Page::Album(key) = page {
                    self.draw_album_rest(ui, key, palette);
                }
                if let Page::Artist(name) = page
                    && let Some(index) = self.shelf.artist(name)
                {
                    let mut albums = self.shelf.artists[index].albums.clone();
                    albums.sort_by_key(|a| std::cmp::Reverse(self.shelf.albums[*a].tracks.len()));
                    let cards = albums.iter().map(|album| self.album_card(*album)).collect();
                    self.draw_shelf(ui, "Albums", None, cards, palette);
                    self.draw_artist_rest(ui, name, palette);
                    self.draw_similar_artists(ui, index, palette);
                    ui.add_space(30.0);
                }
            });
    }

    /// Cover, name and totals, with a scene in the cover's colours breaking up
    /// behind them. The scene belongs to the page: same page, same scene.
    fn draw_hero(&mut self, ui: &mut Ui, page: &Page, hero: &Hero, palette: &Palette) {
        // A short or narrow window keeps room for the songs.
        let wide = ui.available_width() > 640.0 && ui.clip_rect().height() > 480.0;
        let height = if wide { 224.0 } else { 128.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let ramp = match page {
            Page::Liked | Page::Songs | Page::Missing | Page::Hidden => palette.ramp,
            _ => theme::ramp_from(self.page_tint),
        };
        let art = Rect::from_min_size(rect.min, vec2(height, height - 1.0));
        let scene = Rect::from_min_max(art.right_top(), rect.right_bottom());
        if !self.paint_scene(ui, scene, palette) {
            pixel::poster(ui, scene, 8.0, pixel::hash(&page.key()), &ramp, palette.background, true);
        }
        match page {
            Page::Liked => self.paint_liked_cover(ui, art, palette),
            Page::Missing | Page::Hidden => {
                let icon = if *page == Page::Hidden { Icon::EyeOff } else { Icon::ShoppingCart };
                ui.painter().rect_filled(art, 0.0, palette.accent);
                icons::paint(ui, icon, art.center(), (height * 0.5 / 12.0).floor() * 12.0, palette.accent_text);
            }
            Page::Mix(index) => self.paint_mix(ui, art, *index, palette),
            _ => {
                self.paint_covers(ui, art, &hero.covers);
                if hero.round {
                    pixel::notch(ui, art, palette.background);
                }
            }
        }
        widgets::vline(ui, rect, art.right(), palette);
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);

        let x = art.right() + 24.0;
        let width = rect.right() - x - 24.0;
        // Long names step down in size before they are cut.
        let mut size = if wide { 55.0 } else { 33.0 };
        while size > 22.0 {
            let natural = ui.painter().layout_no_wrap(
                hero.title.clone(),
                theme::display(size),
                palette.text,
            );
            if natural.size().x <= width {
                break;
            }
            size -= 11.0;
        }
        let inset = if wide { 30.0 } else { 20.0 };
        plate(ui, pos2(x, rect.top() + inset), &hero.kind.to_uppercase(), theme::label(), palette.accent, width, palette);
        plate(ui, pos2(x, rect.center().y), &hero.title, theme::display(size), palette.text, width, palette);
        plate(ui, pos2(x, rect.bottom() - inset), &hero.detail.to_uppercase(), theme::label(), palette.secondary, width, palette);
    }

    /// What can be done with the page, and the filter, as one ruled strip.
    fn draw_page_actions(&mut self, ui: &mut Ui, page: &Page, base: &[usize], palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ACTIONS), Sense::hover());
        let songs = self.shown_songs(base);
        let ready = !songs.is_empty();
        let x = match page {
            Page::Missing => self.draw_strip(ui, rect, self.missing_actions(&songs), ready, palette),
            Page::Hidden => {
                let back = Action::Hide(songs, false);
                self.draw_strip(ui, rect, vec![(Icon::History, "Show again", "Let these songs back in", back)], ready, palette)
            }
            _ => self.draw_play_actions(ui, rect, page, &songs, palette),
        };
        let width = (rect.right() - x).min(300.0);
        if width > 110.0 {
            let filter = Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.right_bottom() - vec2(0.0, 1.0));
            widgets::vline(ui, rect, filter.left() - 1.0, palette);
            self.draw_filter(ui, filter, palette);
        }
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
    }

    /// Play, shuffle, Drift and more. Returns where they end.
    fn draw_play_actions(&mut self, ui: &mut Ui, rect: Rect, page: &Page, songs: &[usize], palette: &Palette) -> f32 {
        let here = self.origin.key == page.key() && !self.queue.is_empty();
        let playing = here && self.player.is_playing();
        let ready = !songs.is_empty();
        let roomy = rect.width() > 620.0;
        let mut x = rect.left();
        let play = if playing { "Pause" } else { "Play" };
        for (index, icon, name, label) in [
            (0, if playing { Icon::PauseFilled } else { Icon::PlayFilled }, play, play),
            (1, Icon::Shuffle, "Shuffle", "Shuffle these songs"),
            (2, Icon::Sailboat, "Drift", "Drift: endless songs like these"),
            (3, Icon::Ellipsis, "", "More"),
        ] {
            if index == 3 && *page == Page::Songs {
                continue;
            }
            let mut cell = Cell::new(label).icon(icon).filled(index == 0 && ready).enabled(ready || index == 3);
            if roomy && index < 3 {
                cell = cell.text(name);
            }
            let width = if roomy && index < 3 { cell.width(ui) + 26.0 } else { ACTIONS + 6.0 };
            let place = Rect::from_min_size(pos2(x, rect.top()), vec2(width.ceil(), rect.height() - 1.0));
            let button = cell.show(ui, place, ("page-action", index), palette);
            x = place.right() + 1.0;
            widgets::vline(ui, rect, place.right(), palette);
            if index == 3 {
                egui::Popup::menu(&button).show(|ui| self.page_menu(ui, page, palette));
            } else if button.clicked() {
                self.page_action(index, songs.to_vec(), here);
            }
        }
        x
    }

    /// The songs a page's buttons act on: what a filter or another order
    /// leaves of its list, or else all of it.
    fn shown_songs(&self, base: &[usize]) -> Vec<usize> {
        if self.list.untouched() {
            return self.page_songs();
        }
        self.list.rows.iter().filter_map(|row| base.get(*row)).copied().collect()
    }

    /// The missing songs are a list to take shopping.
    fn missing_actions(&self, songs: &[usize]) -> Vec<Button> {
        let mut buttons = vec![
            (Icon::ListMusic, "Match a CSV", "Fill gaps from a CSV that lists your files", Action::FillFromCsv),
            (Icon::Folder, "Look in a folder", "Fill gaps from a folder of music", Action::FillFromFolder),
            (Icon::Download, "Export CSV", "Save the list as a spreadsheet, with shop links", Action::Export(songs.to_vec(), "Missing songs".into(), Format::Csv)),
            (Icon::Copy, "Copy", "Copy the list as text", Action::Copy(self.songs_as_text(songs))),
        ];
        if self.wanted.tube {
            let play = Action::Play { tracks: songs.to_vec(), at: 0, origin: self.page_origin(), shuffle: false };
            buttons.push((Icon::PlayFilled, "Play", "Play these from YouTube", play));
        }
        buttons
    }

    /// Buttons from the left of a ruled strip, without their words where those
    /// do not fit. Returns where they end.
    fn draw_strip(&mut self, ui: &mut Ui, rect: Rect, buttons: Vec<Button>, ready: bool, palette: &Palette) -> f32 {
        let cell = |icon, name, label, words: bool| {
            let cell = Cell::new(label).icon(icon).enabled(ready);
            if words { cell.text(name) } else { cell }
        };
        let full: f32 = buttons.iter().map(|(icon, name, label, _)| cell(*icon, name, label, true).width(ui) + 27.0).sum();
        let words = full + 120.0 < rect.width();
        let mut x = rect.left();
        for (icon, name, label, action) in buttons {
            let cell = cell(icon, name, label, words);
            let width = if words { cell.width(ui) + 26.0 } else { ACTIONS + 6.0 };
            let place = Rect::from_min_size(pos2(x, rect.top()), vec2(width.ceil(), rect.height() - 1.0));
            if cell.show(ui, place, ("strip-action", name), palette).clicked() {
                self.act(action);
            }
            x = place.right() + 1.0;
            widgets::vline(ui, rect, place.right(), palette);
        }
        x
    }

    fn page_action(&mut self, index: usize, songs: Vec<usize>, here: bool) {
        match index {
            0 if here => self.act(Action::Toggle),
            0 => self.act(Action::Play {
                tracks: songs,
                at: 0,
                origin: self.page_origin(),
                shuffle: self.queue.shuffle_enabled(),
            }),
            1 => self.act(Action::Play {
                at: seed() as usize % songs.len(),
                tracks: songs,
                origin: self.page_origin(),
                shuffle: true,
            }),
            _ => {
                // A spread through the list describes it better than its start.
                let step = (songs.len() / 20).max(1);
                let offset = seed() as usize % step;
                let seeds = songs.iter().skip(offset).step_by(step).copied().collect();
                self.act(Action::DriftFrom(seeds));
            }
        }
    }

    /// The band at the top of Vela's own pages. Returns it for controls.
    pub(super) fn draw_banner(&mut self, ui: &mut Ui, title: &str, detail: &str, palette: &Palette) -> Rect {
        let height = 112.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let scene = rect.with_min_x(rect.left() + rect.width() * 0.35);
        if !self.paint_scene(ui, rect, palette) {
            pixel::poster(ui, scene, 8.0, pixel::hash(title), &palette.ramp, palette.background, true);
        }
        let area = content_rect(ui);
        let width = area.width();
        let headline = if title.ends_with(char::is_alphanumeric) { format!("{title}.") } else { title.to_owned() };
        plate(ui, pos2(area.left(), rect.center().y - 12.0), &headline, theme::display(44.0), palette.text, width, palette);
        plate(ui, pos2(area.left(), rect.center().y + 28.0), &detail.to_uppercase(), theme::label(), palette.secondary, width, palette);
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        rect
    }

    /// A ruled heading. Returns the band it sits in.
    pub(super) fn section_title(&self, ui: &mut Ui, title: &str, palette: &Palette) -> Rect {
        ui.add_space(SECTION_GAP);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), SECTION), Sense::hover());
        let area = content_rect(ui);
        widgets::hline(ui, rect, rect.top(), palette);
        let mark = Rect::from_center_size(pos2(area.left() + 5.0, rect.center().y), vec2(10.0, 10.0));
        ui.painter().rect_filled(mark, 0.0, palette.accent);
        widgets::text(
            ui,
            pos2(mark.right() + 12.0, rect.center().y),
            title,
            theme::display(22.0),
            palette.text,
            area.width() - 140.0,
        );
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        rect
    }

    /// A ruled heading with a button at its end. Returns whether it was used.
    pub(super) fn section_action(&self, ui: &mut Ui, title: &str, name: &str, label: &str, palette: &Palette) -> bool {
        let heading = self.section_title(ui, title, palette);
        let cell = Cell::new(label).text(name);
        let left = heading.right() - (cell.width(ui) + 26.0).max(120.0);
        let place = Rect::from_min_max(pos2(left, heading.top() + 1.0), heading.right_bottom() - vec2(0.0, 1.0));
        widgets::vline(ui, heading, place.left() - 1.0, palette);
        cell.show(ui, place, ("section", title), palette).clicked()
    }

    /// A titled row of cells that scrolls sideways, with an optional page
    /// showing all of them.
    pub(super) fn draw_shelf(
        &mut self,
        ui: &mut Ui,
        title: &str,
        all: Option<Page>,
        cards: Vec<Card>,
        palette: &Palette,
    ) {
        if cards.is_empty() {
            return;
        }
        match all {
            Some(page) => {
                if self.section_action(ui, title, "Show all", &format!("Show all: {title}"), palette) {
                    self.act(Action::Open(page));
                }
            }
            None => {
                self.section_title(ui, title, palette);
            }
        }
        let width = 176.0;
        let top = ui.cursor().top();
        ScrollArea::horizontal()
            .id_salt(("shelf", title))
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for card in &cards {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(width, width + CARD_FOOT), Sense::hover());
                        if ui.is_rect_visible(rect) {
                            self.draw_card(ui, rect, card, palette);
                        }
                    }
                });
            });
        let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        widgets::hline(ui, row, row.bottom() - 1.0, palette);
    }

    pub(super) fn draw_card(&mut self, ui: &mut Ui, rect: Rect, card: &Card, palette: &Palette) {
        let id = ui.scope_id().with(("card", card.page.key()));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        widgets::describe(&response, egui::Role::Button, &card.title);
        if response.drag_started() {
            let (tracks, label) = (self.tracks_of(&card.page), card.title.clone());
            if !tracks.is_empty() {
                response.dnd_set_drag_payload(DraggedTracks { tracks, rows: None, label });
            }
        }
        if response.dragged() {
            self.draw_drag_label(ui, palette);
        }
        let hovered = ui.rect_contains_pointer(rect);
        let lit = hovered || response.has_focus();
        let cell = rect.with_max_x(rect.right() - 1.0);
        let fill = if lit { palette.surface_raised } else { palette.background };
        ui.painter().rect_filled(cell, 0.0, fill);
        widgets::vline(ui, rect, rect.right() - 1.0, palette);
        let side = cell.width();
        let full = Rect::from_min_size(rect.min, vec2(side, side));
        let art = if card.round { full.shrink(18.0) } else { full };
        match card.page {
            Page::Liked => self.paint_liked_cover(ui, art, palette),
            Page::Mix(index) => self.paint_mix(ui, art, index, palette),
            _ => self.paint_covers(ui, art, &card.covers),
        }
        if card.round {
            pixel::notch(ui, art, fill);
        }
        let here = self.origin.key == card.page.key();
        let color = if here { palette.accent } else { palette.text };
        let x = cell.left() + 12.0;
        widgets::text(ui, pos2(x, full.bottom() + 20.0), &card.title, theme::bold(14.0), color, side - 20.0);
        widgets::caption(ui, pos2(x, full.bottom() + 40.0), &card.detail, palette.muted, side - 20.0);
        egui::Popup::context_menu(&response).show(|ui| self.page_menu(ui, &card.page, palette));
        let mut opened = response.clicked();
        if lit && matches!(card.page, Page::Person(_)) {
            pixel::handles(ui, art.shrink(4.0), palette.text);
        } else if lit {
            pixel::handles(ui, art.shrink(4.0), if card.round { palette.text } else { Color32::WHITE });
            let at = full.right_bottom() - vec2(23.0, 23.0);
            let playing = here && self.player.is_playing();
            if widgets::play_button(ui, at, 46.0, playing, true, ("card-play", card.page.key()), palette)
                .clicked()
            {
                opened = false;
                self.act(if here { Action::Toggle } else { Action::PlayPage(card.page.clone()) });
            }
        }
        if opened {
            self.act(Action::Open(card.page.clone()));
        }
    }

    /// A current's own poster, with the first few covers it holds.
    pub(super) fn paint_mix(&mut self, ui: &Ui, rect: Rect, index: usize, palette: &Palette) {
        let Some(mix) = self.home.mixes.get(index) else {
            return;
        };
        let (seed, tracks) = (pixel::hash(&mix.name), mix.tracks.clone());
        let lead = tracks.first().map(|track| self.cover(*track).to_owned()).unwrap_or_default();
        // Asking for the cover also loads the colour taken from it.
        let _ = self.artwork.texture(ui.ctx(), &lead, Size::Thumb);
        let ramp = self.artwork.color(&lead).map_or(palette.ramp, theme::ramp_from);
        let night = Color32::from_rgb(14, 16, 22);
        // Neighbouring posters never share a subject.
        pixel::poster(ui, rect, rect.width() / 30.0, seed / 5 * 5 + index as u32 % 5, &ramp, night, false);
        let side = (rect.width() / 4.0).floor();
        for (at, cover) in self.covers_of(&tracks).iter().take(3).enumerate() {
            let min = pos2(rect.left() + at as f32 * side, rect.bottom() - side);
            self.paint_cover(ui, Rect::from_min_size(min, vec2(side, side)), cover);
        }
    }

    pub(super) fn album_card(&self, index: usize) -> Card {
        let album = &self.shelf.albums[index];
        Card {
            page: Page::Album(album.key.clone()),
            title: album.name.clone(),
            detail: album.artist.clone(),
            covers: vec![album.cover.clone()],
            round: false,
        }
    }

    fn far_card(&self, index: usize) -> Card {
        let album = &self.shelf.far[index];
        Card {
            page: Page::Album(album.key.clone()),
            title: album.name.clone(),
            detail: format!("{}  /  {}", album.artist, widgets::count(album.rest.len(), "song")),
            covers: vec![album.cover.clone()],
            round: false,
        }
    }

    pub(super) fn artist_card(&self, index: usize) -> Card {
        let artist = &self.shelf.artists[index];
        Card {
            page: Page::Artist(artist.name.clone()),
            title: artist.name.clone(),
            detail: widgets::count(artist.tracks.len(), "song"),
            covers: vec![artist.cover.clone()],
            round: true,
        }
    }

    pub(super) fn playlist_card(&self, playlist: &Playlist) -> Card {
        Card {
            page: Page::Playlist(playlist.key.clone()),
            title: playlist.name.clone(),
            detail: playlist_detail(playlist),
            covers: self.covers_of(&playlist.tracks),
            round: false,
        }
    }

    fn draw_similar_artists(&mut self, ui: &mut Ui, index: usize, palette: &Palette) {
        let tracks = self.shelf.artists[index].tracks.clone();
        let mut seen = vec![index];
        let mut cards = Vec::new();
        for (track, _) in self.affinity.similar_to_all(&tracks, 80) {
            for artist in self.shelf.artists_of[track].clone() {
                if !seen.contains(&artist) && cards.len() < 12 {
                    seen.push(artist);
                    cards.push(self.artist_card(artist));
                }
            }
        }
        self.draw_shelf(ui, "Often beside them in your playlists", None, cards, palette);
    }

    fn draw_grid_page(&mut self, ui: &mut Ui, palette: &Palette) {
        let filter = normalize(&self.list.filter);
        let keep = |name: &str| filter.is_empty() || normalize(name).contains(&filter);
        let by_name = |names: Vec<(String, usize)>| {
            let mut names: Vec<_> = names.into_iter().filter(|(name, _)| keep(name)).collect();
            names.sort_by_cached_key(|(name, _)| normalize(name));
            names.into_iter().map(|(_, index)| index).collect::<Vec<_>>()
        };
        let mut parts = Vec::new();
        let indices = match self.page {
            Page::Artists => by_name(
                self.shelf.artists.iter().enumerate().map(|(i, a)| (a.name.clone(), i)).collect(),
            ),
            Page::Albums => {
                let named = |albums: &[shelf::Album], from: usize| {
                    by_name(albums.iter().enumerate().map(|(i, a)| (format!("{} {}", a.name, a.artist), from + i)).collect())
                };
                // Those with files, those that can be streamed, and the rest.
                let here = named(&self.shelf.albums, 0);
                let (streamed, away): (Vec<_>, Vec<_>) = named(&self.shelf.far, self.shelf.albums.len())
                    .into_iter()
                    .partition(|index| {
                        let album = &self.shelf.far[index - self.shelf.albums.len()];
                        album.rest.iter().any(|track| self.playable(*track))
                    });
                parts = vec![("Ready to play", here.len()), ("Ready to stream", streamed.len()), ("Not here yet", away.len())];
                [here, streamed, away].concat()
            }
            _ => {
                let from = |youtube: bool| {
                    let lists = self.playlists.iter().enumerate().filter(|(_, p)| p.youtube == youtube);
                    by_name(lists.map(|(i, p)| (p.name.clone(), i)).collect())
                };
                let (youtube, rest) = (from(true), from(false));
                if !youtube.is_empty() {
                    parts = vec![("From YouTube", youtube.len()), ("Other playlists", rest.len())];
                }
                [youtube, rest].concat()
            }
        };
        let title = self.page_name(&self.page);
        ScrollArea::vertical()
            .id_salt(("page", self.page.key()))
            .content_margin(SHORE)
            .auto_shrink(false)
            .show(ui, |ui| {
                parts.retain(|(_, count)| *count > 0);
                let count = if parts.len() < 2 {
                    parts = vec![("", indices.len())];
                    format!("{} in your library", widgets::number(indices.len()))
                } else {
                    let list = parts.iter().map(|(name, count)| format!("{} {}", widgets::number(*count), name.to_lowercase()));
                    list.collect::<Vec<_>>().join("  /  ")
                };
                let banner = self.draw_banner(ui, &title, &count, palette);
                let field = Rect::from_min_max(
                    pos2(banner.right() - 260.0, banner.bottom() - ACTIONS),
                    banner.right_bottom() - vec2(0.0, 1.0),
                );
                ui.painter().rect_filled(field, 0.0, palette.background);
                widgets::hline(ui, field, field.top(), palette);
                widgets::vline(ui, field, field.left(), palette);
                self.draw_filter(ui, field, palette);

                let mut from = 0;
                for (name, count) in &parts {
                    if !name.is_empty() {
                        self.section_title(ui, name, palette);
                    }
                    let indices = &indices[from..from + count];
                    from += count;
                    self.draw_wall(ui, indices.len(), palette, |app, at| match app.page {
                        Page::Artists => app.artist_card(indices[at]),
                        Page::Albums if indices[at] >= app.shelf.albums.len() => app.far_card(indices[at] - app.shelf.albums.len()),
                        Page::Albums => app.album_card(indices[at]),
                        _ => app.playlist_card(&app.playlists[indices[at]]),
                    });
                }
            });
    }

    /// Cards in rows, of which only those on screen are made.
    pub(super) fn draw_wall(&mut self, ui: &mut Ui, count: usize, palette: &Palette, card: impl Fn(&Self, usize) -> Card) {
        let across = ui.available_width();
        let columns = (across / 184.0).floor().max(2.0) as usize;
        let width = across / columns as f32;
        let height = width + CARD_FOOT;
        let rows = count.div_ceil(columns);
        let (body, _) = ui.allocate_exact_size(vec2(across, rows as f32 * height + 30.0), Sense::hover());
        let clip = ui.clip_rect();
        let first = ((clip.top() - body.top()) / height).floor().max(0.0) as usize;
        let last = (((clip.bottom() - body.top()) / height).ceil().max(0.0) as usize).min(rows);
        for row in first..last {
            let line = body.top() + (row + 1) as f32 * height - 1.0;
            for at in row * columns..((row + 1) * columns).min(count) {
                let min = pos2(body.left() + (at % columns) as f32 * width, body.top() + row as f32 * height);
                let cell = Rect::from_min_size(min, vec2(width, height - 1.0));
                let card = card(self, at);
                self.draw_card(ui, cell, &card, palette);
            }
            widgets::hline(ui, body, line, palette);
        }
    }

    fn draw_search(&mut self, ui: &mut Ui, palette: &Palette) {
        if self.query.trim().is_empty() {
            self.draw_empty_search(ui, palette);
            return;
        }
        let query = normalize(self.query.trim());
        // Names that start with the query come first.
        let rank = |name: &str| {
            let name = normalize(name);
            name.contains(&query).then(|| (!name.starts_with(&query), name.len()))
        };
        let mut artists: Vec<_> = (0..self.shelf.artists.len())
            .filter_map(|i| Some((rank(&self.shelf.artists[i].name)?, i)))
            .collect();
        let mut albums: Vec<_> = (0..self.shelf.albums.len())
            .filter_map(|i| Some((rank(&self.shelf.albums[i].name)?, i)))
            .collect();
        let mut playlists: Vec<_> = (0..self.playlists.len())
            .filter_map(|i| Some((rank(&self.playlists[i].name)?, i)))
            .collect();
        artists.sort();
        albums.sort();
        playlists.sort();
        let base = self.results.clone();
        ScrollArea::vertical()
            .id_salt("page-search")
            .auto_shrink(false)
            .show(ui, |ui| {
                let title = format!("“{}”", self.query.trim());
                let found = format!(
                    "{}, {}, {}, {}",
                    widgets::count(base.len(), "song"),
                    widgets::count(artists.len(), "artist"),
                    widgets::count(albums.len(), "album"),
                    widgets::count(playlists.len(), "playlist"),
                );
                let found = match self.search_in {
                    SearchIn::Library => found,
                    SearchIn::Catalog => "All albums and artists".to_owned(),
                    SearchIn::YouTube(_) => "On YouTube".to_owned(),
                };
                self.draw_banner(ui, &title, &found, palette);
                self.search_tabs(ui, palette);
                match self.search_in {
                    SearchIn::Library => {}
                    SearchIn::Catalog => return self.draw_found(ui, palette),
                    SearchIn::YouTube(_) => return self.draw_online_results(ui, palette),
                }
                if base.is_empty() && artists.is_empty() && albums.is_empty() && playlists.is_empty() {
                    ui.add_space(90.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("Nothing on the horizon.").font(theme::display(22.0)));
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("Check the spelling, or try fewer words.")
                                .color(palette.muted),
                        );
                    });
                    return;
                }
                let mut cards: Vec<Card> = Vec::new();
                cards.extend(playlists.iter().take(6).map(|(_, i)| self.playlist_card(&self.playlists[*i])));
                cards.extend(artists.iter().take(12).map(|(_, i)| self.artist_card(*i)));
                cards.extend(albums.iter().take(12).map(|(_, i)| self.album_card(*i)));
                self.draw_shelf(ui, "Artists, albums and playlists", None, cards, palette);
                if !base.is_empty() {
                    self.section_title(ui, "Songs", palette);
                    self.draw_table(ui, &base, palette);
                }
            });
    }

    fn draw_empty_search(&mut self, ui: &mut Ui, palette: &Palette) {
        let area = ui.max_rect();
        pixel::poster(ui, area, 10.0, 4, &palette.ramp, palette.background, true);
        let left = content_rect(ui).left() + 12.0;
        let y = area.center().y;
        icons::paint(ui, Icon::Telescope, pos2(left + 24.0, y - 70.0), 48.0, palette.accent);
        plate(ui, pos2(left, y - 14.0), "Look for something.", theme::display(33.0), palette.text, area.width() - 40.0, palette);
        plate(
            ui,
            pos2(left, y + 22.0),
            "Songs, artists, albums and playlists, here and everywhere else",
            theme::regular(15.0),
            palette.secondary,
            area.width() - 40.0,
            palette,
        );
    }
}

/// Text over a moving scene: an edge in the page colour and a soft shade keep
/// it readable while the scene still shows around it.
pub(super) fn plate(ui: &Ui, at: egui::Pos2, text: &str, font: egui::FontId, color: Color32, width: f32, palette: &Palette) -> Rect {
    let galley = widgets::galley(ui, text, font, color, width);
    let rect = egui::Align2::LEFT_CENTER.anchor_size(at, galley.size());
    let rect = Rect::from_min_size(pos2(rect.left(), rect.top().round()), rect.size());
    let shade = egui::Shadow {
        offset: [0, 0],
        blur: 28,
        spread: 2,
        color: theme::alpha(palette.background, 0.5),
    };
    ui.painter().add(shade.as_shape(rect, 0.0));
    let edge = if rect.height() > 30.0 { 2.0 } else { 1.0 };
    for (x, y) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
        ui.painter()
            .galley_with_override_text_color(rect.min + vec2(x, y) * edge, galley.clone(), palette.background);
    }
    ui.painter().galley(rect.min, galley, color);
    rect
}
