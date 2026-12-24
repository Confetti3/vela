// Without this Windows opens a console behind the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use vela::app::{AppConfig, Page, VelaApp};
use vela::settings::{Settings, settings_path};

/// Look for an exported collection near the executable or project, never the
/// caller's working directory. Without one, Vela asks where the music is.
fn default_data_root() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        for ancestor in executable.ancestors() {
            candidates.push(ancestor.to_path_buf());
        }
    }
    candidates.into_iter().find(|candidate| is_data_root(candidate))
}

fn is_data_root(path: &Path) -> bool {
    path.join("library").is_dir() && path.join("catalog").is_dir()
}

/// Keep eframe's window state beside an explicitly isolated settings file.
/// Without the override, eframe retains its normal per-user storage behavior.
fn isolated_eframe_path() -> Option<PathBuf> {
    let settings = std::env::var_os("VELA_SETTINGS").map(PathBuf::from)?;
    if !settings.is_absolute() {
        return None;
    }
    let path = settings
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())?
        .join("eframe-state.ron");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    Some(path)
}

struct LaunchOptions {
    data_root: Option<PathBuf>,
    library: Option<PathBuf>,
    catalog: Option<PathBuf>,
    view: Option<Page>,
    track: Option<String>,
    track_index: Option<usize>,
    query: Option<String>,
    selection: Option<String>,
    playback_log: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    show: Option<String>,
    import: Option<PathBuf>,
}

impl LaunchOptions {
    fn parse() -> Result<Option<Self>, String> {
        let mut options = Self {
            data_root: None,
            library: None,
            catalog: None,
            view: None,
            track: None,
            track_index: None,
            query: None,
            selection: None,
            playback_log: None,
            screenshot: None,
            show: None,
            import: None,
        };
        let mut args = std::env::args().skip(1);
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--help" | "-h" => {
                    print_help();
                    return Ok(None);
                }
                "--version" => {
                    println!("Vela {}", env!("CARGO_PKG_VERSION"));
                    return Ok(None);
                }
                "--data-root" => {
                    options.data_root = Some(PathBuf::from(required_value(&mut args, &argument)?));
                }
                "--library" => {
                    options.library = Some(PathBuf::from(required_value(&mut args, &argument)?));
                }
                "--catalog" => {
                    options.catalog = Some(PathBuf::from(required_value(&mut args, &argument)?));
                }
                "--view" => {
                    let value = required_value(&mut args, &argument)?;
                    options.view =
                        Some(Page::parse(&value).ok_or_else(|| format!("unknown view: {value}"))?);
                }
                "--track" => {
                    options.track = Some(required_value(&mut args, &argument)?);
                }
                "--track-index" => {
                    let value = required_value(&mut args, &argument)?;
                    options.track_index = Some(
                        value
                            .parse::<usize>()
                            .map_err(|_| format!("invalid track index: {value}"))?,
                    );
                }
                "--query" => {
                    options.query = Some(required_value(&mut args, &argument)?);
                }
                "--select" => {
                    options.selection = Some(required_value(&mut args, &argument)?);
                }
                "--playback-log" => {
                    options.playback_log =
                        Some(PathBuf::from(required_value(&mut args, &argument)?));
                }
                "--screenshot" => {
                    options.screenshot = Some(PathBuf::from(required_value(&mut args, &argument)?));
                }
                "--show" => {
                    options.show = Some(required_value(&mut args, &argument)?);
                }
                "--import" => {
                    options.import = Some(PathBuf::from(required_value(&mut args, &argument)?));
                }
                _ => return Err(format!("unknown option: {argument}")),
            }
        }
        if options.track.is_some() && options.track_index.is_some() {
            return Err("--track and --track-index are mutually exclusive".to_string());
        }
        Ok(Some(options))
    }
}

fn required_value(args: &mut impl Iterator<Item = String>, option: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn print_help() {
    println!(
        "Vela - local-first music player\n\n\
         Usage: vela [--view VIEW] [--track TEXT | --track-index N] [OPTIONS]\n\n\
         Views: home, songs, liked, artists, albums, playlists, search, sky, logbook, import,\n\
         folders, hidden, missing, settings\n\n\
         Options:\n\
           --data-root PATH   Folder containing library/ and catalog/\n\
           --library PATH     Override the audio library folder\n\
           --catalog PATH     Override the catalog folder\n\
           --query TEXT       Pre-fill search and show matching tracks\n\
           --select TEXT      Open a matching artist, album, or playlist\n\
           --import PATH      Import playlists from a .zip, .csv, .json, .m3u or .m3u8 file\n\
           --playback-log PATH  Write playback state/position events to a file\n\
           --screenshot PATH    Capture this view once and close the app\n\
           --show NAME        Open stage, mini, palette, queue, lyrics, shortcuts,\n\
                              all-music or milkdrop-settings\n\
           --help             Show this help\n\n\
         Press ? in Vela for the keyboard shortcuts."
    );
}

fn main() -> eframe::Result {
    vela::system::use_console();
    let options = match LaunchOptions::parse() {
        Ok(Some(options)) => options,
        Ok(None) => return Ok(()),
        Err(error) => {
            eprintln!("Vela: {error}\n\nUse --help for usage.");
            std::process::exit(2);
        }
    };
    let settings = Settings::load();
    let library = options
        .library
        .or_else(|| std::env::var_os("VELA_LIBRARY").map(PathBuf::from));
    let catalog = options
        .catalog
        .or_else(|| std::env::var_os("VELA_CATALOG").map(PathBuf::from));
    // What was asked for goes first, then the folder chosen in Vela.
    let named = options.data_root.or_else(|| std::env::var_os("VELA_DATA_ROOT").map(PathBuf::from));
    let look = settings.music.is_none() || library.is_some();
    let config = AppConfig {
        data_root: named.or_else(|| default_data_root().filter(|_| look)).unwrap_or_default(),
        library,
        catalog,
        initial_page: options.view,
        initial_track: options.track,
        initial_track_index: options.track_index,
        initial_query: options.query,
        initial_selection: options.selection,
        playback_log: options.playback_log,
        screenshot: options.screenshot,
        show: options.show,
        import: options.import,
    };
    let icon = egui::IconData {
        rgba: vela::logo::rgba(128),
        width: 128,
        height: 128,
    };
    let options = eframe::NativeOptions {
        persistence_path: isolated_eframe_path(),
        viewport: egui::ViewportBuilder::default()
            .with_title("Vela")
            .with_app_id("vela")
            .with_icon(icon)
            .with_inner_size(egui::vec2(settings.window_width, settings.window_height))
            .with_min_inner_size(egui::vec2(720.0, 520.0)),
        ..Default::default()
    };
    eframe::run_native(
        "Vela",
        options,
        Box::new(move |cc| {
            let mut app = VelaApp::new(config, settings, settings_path())?;
            app.attach(cc);
            Ok(Box::new(app))
        }),
    )
}
