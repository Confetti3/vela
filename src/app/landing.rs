//! Where the music is: finding it, reading it, and the window's first page
//! while there is none.

use super::harbour::{News, progress};
use super::voyage::Voyage;
use super::*;
use crate::folder;
use crate::icons::Icon;
use egui::{RichText, Sense};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;

const CREAM: Color32 = Color32::from_rgb(245, 241, 228);
const UNIQUE: &str = "spotify_unique_tracks.csv";

/// The two kinds of library, or none yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Place {
    /// Numbered files that an exported catalog describes.
    Export { root: PathBuf, catalog: PathBuf },
    /// Any folder. Its files describe themselves.
    Folder(PathBuf),
    #[default]
    Unknown,
}

impl Place {
    pub(super) fn of(config: &AppConfig, settings: &Settings) -> Self {
        let told = !config.data_root.as_os_str().is_empty();
        let below = |name: &str| told.then(|| config.data_root.join(name));
        match (config.library.clone().or_else(|| below("library")), &settings.music) {
            (Some(root), _) => Self::with(root, config.catalog.clone().or_else(|| below("catalog"))),
            (None, Some(chosen)) => Self::chosen(chosen),
            (None, None) => Self::Unknown,
        }
    }

    fn with(root: PathBuf, catalog: Option<PathBuf>) -> Self {
        match catalog.filter(|catalog| catalog.join(UNIQUE).is_file()) {
            Some(catalog) => Self::Export { root, catalog },
            None => Self::Folder(root),
        }
    }

    /// A folder picked by hand can be an export too, or the library in one.
    fn chosen(folder: &Path) -> Self {
        let inner = folder.join("library");
        if inner.is_dir() && folder.join("catalog").join(UNIQUE).is_file() {
            return Self::with(inner, Some(folder.join("catalog")));
        }
        let beside = folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case("library"));
        Self::with(folder.to_owned(), folder.parent().filter(|_| beside).map(|parent| parent.join("catalog")))
    }

    pub(super) fn read_export(&self) -> Result<Library> {
        let Self::Export { root, catalog } = self else {
            anyhow::bail!("no exported catalog");
        };
        load_collection(root, &catalog.join(UNIQUE), &catalog.join("spotify_library.json"))
    }

    fn read(&self, paths: &DataPaths, news: &Sender<News>, cancel: &AtomicBool) -> Result<Library> {
        match self {
            Self::Folder(root) => {
                folder::read(root, &paths.songs(), &paths.covers(), cancel, &|text| progress(news, text))
            }
            _ => self.read_export(),
        }
    }
}

impl VelaApp {
    /// Hold back what the launch asked for until there is a library.
    pub(super) fn wait(&mut self, mut config: AppConfig, problem: Option<String>) {
        if self.place == Place::Unknown || problem.is_some() {
            // Nothing is on its way, so this page is what a picture shows.
            self.screenshot = config.screenshot.take();
        }
        self.waiting = Some(config);
        if problem.is_none() && self.place != Place::Unknown {
            self.read_music(self.place.clone(), None);
        }
        self.harbour.set_problem(problem);
    }

    fn read_music(&mut self, place: Place, chosen: Option<PathBuf>) {
        let paths = self.paths.clone();
        self.start("Looking through the folder", move |news, cancel| {
            let library = place.read(&paths, news, cancel)?;
            Ok(News::Library(Box::new(library), place, chosen))
        });
    }

    /// Look for new and changed files.
    pub(super) fn read_again(&mut self) {
        self.read_music(self.place.clone(), None);
    }

    pub(super) fn choose_music(&mut self, folder: PathBuf) {
        self.read_music(Place::chosen(&folder), Some(folder));
    }

    pub(super) fn pick_music(&mut self) {
        let paths = self.paths.clone();
        self.start("Choose a folder", move |news, cancel| {
            let Some(folder) = rfd::FileDialog::new().set_title("Choose your music folder").pick_folder() else {
                return Ok(News::Nothing);
            };
            progress(news, "Looking through the folder");
            let place = Place::chosen(&folder);
            let library = place.read(&paths, news, cancel)?;
            Ok(News::Library(Box::new(library), place, Some(folder)))
        });
    }

    /// Start over with another library. The window, the tray and MilkDrop stay.
    pub(super) fn land(&mut self, ctx: &egui::Context, library: Library, place: Place, chosen: Option<PathBuf>) {
        let first = self.waiting.take();
        let running = first.is_none();
        if running {
            self.finish_listening();
            self.save_now();
            self.player.stop();
        }
        let mut settings = self.settings.clone();
        let mut config = first.unwrap_or_default();
        config.playback_log = self.playback_log.take();
        if chosen.is_some() {
            settings.music.clone_from(&chosen);
            config.initial_page.get_or_insert(Page::Home);
        }
        let mut app = Self::with_library(config, library, place, settings, self.paths.settings.clone());
        app.system = std::mem::take(&mut self.system);
        app.load_fonts(ctx);
        if running {
            std::mem::swap(&mut app.milk, &mut self.milk);
            app.muted = self.muted;
            app.player.set_volume(if app.muted { 0.0 } else { app.settings.volume });
        }
        if chosen.is_some() || running {
            app.toast(format!("Loaded {}", widgets::count(app.files.len(), "song")));
        }
        if chosen.is_some() {
            app.save_now();
        }
        *self = app;
        ctx.request_repaint();
    }

    /// The sea, and below it the one question there is.
    pub(super) fn draw_landing(&mut self, ui: &mut Ui, palette: &Palette) {
        let page = ui.max_rect();
        ui.painter().rect_filled(page, 0.0, palette.background);
        let sea = page.with_max_y((page.top() + page.height() * 0.56).round());
        self.touch_sea(ui, sea);
        let mut scene = Voyage::at_hour(dates::clock(), palette);
        scene.dress = self.dress();
        scene.mate = self.aboard();
        scene.touches = &self.touches;
        scene.time = ui.input(|i| i.time) as f32;
        scene.progress = 0.62;
        let area = content_rect(ui);
        let title = widgets::galley(ui, "Vela", theme::display(44.0), CREAM, area.width());
        scene.clear = (area.left() - page.left() + title.size().x + 16.0) / page.width();
        scene.paint(ui, sea, (page.width() / 280.0).max(4.0).round(), palette);
        ui.painter().galley(pos2(area.left(), (sea.top() + sea.height() * 0.2).round()), title, CREAM);
        widgets::hline(ui, sea, sea.bottom() - 1.0, palette);
        ui.ctx().request_repaint_after(Duration::from_millis(50));

        let work = self.harbour.work().map(str::to_owned);
        // Most starts take a blink. Only a longer one needs words.
        if work.is_some() && self.started.elapsed() < Duration::from_millis(600) {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        let below = Rect::from_min_max(pos2(area.left(), sea.bottom() + 30.0), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(below), |ui| {
            ui.set_max_width(below.width().min(680.0));
            ui.spacing_mut().item_spacing = vec2(10.0, 12.0);
            if let Some(work) = work {
                ui.label(RichText::new(work).font(theme::display(22.0)).color(palette.text));
                ui.label(RichText::new("Only the first time takes this long.").color(palette.secondary));
                ui.add_space(6.0);
                if widgets::button(ui, Some(Icon::X), "Stop", false, palette).clicked() {
                    self.cancel_job();
                }
                return;
            }
            ui.label(RichText::new("Choose your music folder").font(theme::display(22.0)).color(palette.text));
            let line = "Vela plays the songs in it, including the folders inside it. It never changes your files.";
            ui.label(RichText::new(line).color(palette.secondary));
            if let Some(problem) = self.harbour.problem() {
                let problem = problem.replace(r"\\?\", "");
                ui.label(RichText::new(problem).color(palette.accent));
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, Some(Icon::Folder), "Choose a folder", true, palette).clicked() {
                    self.pick_music();
                }
                if self.place != Place::Unknown {
                    if widgets::button(ui, Some(Icon::Repeat), "Try again", false, palette).clicked() {
                        self.read_again();
                    }
                } else if let Some(usual) = crate::system::music().filter(|folder| folder.is_dir()) {
                    let label = format!("Use {}", usual.display());
                    if widgets::button(ui, None, &label, false, palette).clicked() {
                        self.choose_music(usual);
                    }
                }
            });
        });
        ui.allocate_rect(page, Sense::hover());
    }

    /// The Library part of Settings.
    pub(super) fn music_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        if let Some(work) = self.harbour.work().map(str::to_owned) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(work).color(palette.text));
                if widgets::button(ui, Some(Icon::X), "Stop", false, palette).clicked() {
                    self.cancel_job();
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            if widgets::button(ui, Some(Icon::Folder), "Choose another folder", false, palette).clicked() {
                self.pick_music();
            }
            if widgets::button(ui, Some(Icon::Repeat), "Look for new songs", false, palette).clicked() {
                self.read_again();
            }
        });
    }
}
