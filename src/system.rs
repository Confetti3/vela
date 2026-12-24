//! What the system does for Vela: folders, the browser, media keys, the
//! now-playing overlay, and the tray on Windows.

use std::borrow::Cow;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tray::Tray;

/// Opens a folder or a web page the way a double click would.
const OPENER: &str = if cfg!(windows) {
    "explorer.exe"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};
/// What the system and its file manager are called.
pub const NAME: &str = if cfg!(windows) {
    "Windows"
} else if cfg!(target_os = "macos") {
    "macOS"
} else {
    "the system"
};
pub const FILES: &str = if cfg!(windows) {
    "Explorer"
} else if cfg!(target_os = "macos") {
    "Finder"
} else {
    "the file manager"
};

/// The Music folder, wherever the system has it.
#[cfg(windows)]
pub fn music() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Music, SHGetKnownFolderPath};
    let mut text = std::ptr::null_mut();
    // SAFETY: Windows fills in a string that ends in a zero, which is copied
    // and then given back in every case, as its documentation asks.
    unsafe {
        let answer = SHGetKnownFolderPath(&FOLDERID_Music, 0, std::ptr::null_mut(), &mut text);
        let path = (answer == 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|at| *text.add(*at) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, length)).into()
        });
        CoTaskMemFree(text.cast());
        path
    }
}

#[cfg(not(windows))]
pub fn music() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| Path::new(&home).join("Music"))
}

/// Where programs keep their data for this user.
pub fn data() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return var("LOCALAPPDATA").or_else(|| var("APPDATA"));
    }
    let home = var("HOME")?;
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"))
    })
}

/// Open a web page in the browser.
pub fn open_link(address: &str) {
    if !address.starts_with("https://") {
        return;
    }
    #[cfg(windows)]
    {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, address) = (wide("open"), wide(address));
        // SAFETY: both strings end in a zero and outlive the call.
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                address.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new(OPENER).arg(address).spawn();
}

/// Show a folder in the file manager.
pub fn open_folder(folder: &Path) {
    let _ = std::process::Command::new(OPENER).arg(folder).spawn();
}

/// Show a file in the file manager.
pub fn reveal(file: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path = file.to_string_lossy();
        // Explorer parses its own quoting.
        let path = plain(&path);
        let _ = std::process::Command::new(OPENER).raw_arg(format!("/select,\"{path}\"")).spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new(OPENER).arg("-R").arg(file).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    if let Some(folder) = file.parent() {
        open_folder(folder);
    }
}

/// A path without the \\?\ that canonicalize puts before it on Windows, which
/// Explorer and the now-playing overlay reject.
fn plain(path: &str) -> Cow<'_, str> {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}").into(),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).into(),
    }
}

/// A shortcut as this system's keyboard has it.
pub fn keys(text: &str) -> Cow<'_, str> {
    if cfg!(target_os = "macos") { text.replace("Ctrl", "Cmd").replace("Alt", "Option").into() } else { text.into() }
}

/// Vela has no console of its own. Started from one, it writes there.
pub fn use_console() {
    #[cfg(windows)]
    // SAFETY: takes no pointers, and fails harmlessly without a console.
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek(f32),
    SeekBy(f32),
    Show,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub track: usize,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<PathBuf>,
    pub duration: f32,
    pub position: f32,
    pub playing: bool,
}

/// What other programs were last told, and when.
struct Shown {
    now: NowPlaying,
    at: Instant,
}

impl Shown {
    /// Where they think the song is after this long: they let it run by itself.
    fn expected(&self, after: Duration) -> f32 {
        self.now.position + if self.now.playing { after.as_secs_f32() } else { 0.0 }
    }

    /// Whether they have to be told again. Windows wants to hear the position
    /// every few seconds, for programs that only read the last one.
    fn is_stale(&self, now: &NowPlaying, after: Duration) -> bool {
        self.now.playing != now.playing
            || (self.expected(after) - now.position).abs() > 1.0
            || (cfg!(windows) && now.playing && after > Duration::from_secs(4))
    }
}

#[derive(Default)]
pub struct System {
    controls: Option<MediaControls>,
    tray: Tray,
    receiver: Option<Receiver<Command>>,
    shown: Option<Shown>,
}

impl System {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (sender, receiver) = channel();
        let ctx = cc.egui_ctx.clone();
        let tell = move |command| {
            let _ = sender.send(command);
            ctx.request_repaint();
        };
        Self {
            controls: media(cc, tell.clone()),
            tray: Tray::new(tell),
            receiver: Some(receiver),
            shown: None,
        }
    }

    pub fn commands(&self) -> Vec<Command> {
        self.receiver.iter().flat_map(|receiver| receiver.try_iter()).collect()
    }

    pub fn has_tray(&self) -> bool {
        self.tray.is_there()
    }

    /// Update the system only on a real change. Position runs by itself, so
    /// only a jump or a song that waits for its sound counts.
    pub fn publish(&mut self, now: Option<NowPlaying>) {
        let Some(controls) = &mut self.controls else {
            return;
        };
        let Some(now) = now else {
            if self.shown.take().is_some() {
                let _ = controls.set_playback(MediaPlayback::Stopped);
                self.tray.say("Vela");
            }
            return;
        };
        let changed = self
            .shown
            .as_ref()
            .is_none_or(|old| old.now.track != now.track || old.now.duration != now.duration);
        if changed {
            let cover = now
                .cover
                .as_ref()
                .map(|path| format!("file://{}", plain(&path.to_string_lossy())));
            let mut about = MediaMetadata {
                title: Some(&now.title),
                artist: Some(&now.artist),
                album: Some(&now.album),
                cover_url: cover.as_deref(),
                duration: Some(Duration::from_secs_f32(now.duration.max(0.0))),
            };
            // Windows takes nothing at all when it cannot read the cover.
            if controls.set_metadata(about.clone()).is_err() {
                about.cover_url = None;
                let _ = controls.set_metadata(about);
            }
            self.tray.say(&format!("{}\n{}", now.title, now.artist));
        }
        let moved = self.shown.as_ref().is_none_or(|old| old.is_stale(&now, old.at.elapsed()));
        if changed || moved {
            let progress = Some(MediaPosition(Duration::from_secs_f32(
                now.position.max(0.0),
            )));
            let _ = controls.set_playback(if now.playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            });
            self.shown = Some(Shown { now, at: Instant::now() });
        }
    }
}

/// The media keys and the system's now-playing overlay.
fn media(cc: &eframe::CreationContext<'_>, tell: impl Fn(Command) + Send + 'static) -> Option<MediaControls> {
    #[cfg(windows)]
    let hwnd = {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::Win32(window) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(window.hwnd.get() as *mut std::ffi::c_void)
    };
    #[cfg(not(windows))]
    let (hwnd, _) = (None, cc);
    let mut controls = MediaControls::new(PlatformConfig { dbus_name: "vela", display_name: "Vela", hwnd }).ok()?;
    controls
        .attach(move |event| {
            let command = match event {
                MediaControlEvent::Play => Command::Play,
                MediaControlEvent::Pause | MediaControlEvent::Stop => Command::Pause,
                MediaControlEvent::Toggle => Command::Toggle,
                MediaControlEvent::Next => Command::Next,
                MediaControlEvent::Previous => Command::Previous,
                MediaControlEvent::SetPosition(MediaPosition(at)) => {
                    Command::Seek(at.as_secs_f32())
                }
                MediaControlEvent::Seek(direction) => {
                    Command::SeekBy(seek(direction, 10.0))
                }
                MediaControlEvent::SeekBy(direction, by) => {
                    Command::SeekBy(seek(direction, by.as_secs_f32()))
                }
                MediaControlEvent::Raise => Command::Show,
                MediaControlEvent::Quit => Command::Quit,
                _ => return,
            };
            tell(command);
        })
        .ok()?;
    Some(controls)
}

fn seek(direction: SeekDirection, seconds: f32) -> f32 {
    match direction {
        SeekDirection::Forward => seconds,
        SeekDirection::Backward => -seconds,
    }
}

#[cfg(not(windows))]
mod tray {
    use super::Command;

    /// Only Windows has one.
    #[derive(Default)]
    pub struct Tray;

    impl Tray {
        pub fn new(_: impl Fn(Command)) -> Self {
            Self
        }
        pub fn is_there(&self) -> bool {
            false
        }
        pub fn say(&self, _: &str) {}
    }
}

#[cfg(windows)]
mod tray {
    use super::Command;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    #[derive(Default)]
    pub struct Tray(Option<TrayIcon>);

    impl Tray {
        pub fn new(tell: impl Fn(Command) + Clone + Send + Sync + 'static) -> Self {
            let menu = Menu::new();
            let entries = [
                (MenuItem::new("Show Vela", true, None), Command::Show),
                (MenuItem::new("Play or pause", true, None), Command::Toggle),
                (MenuItem::new("Next", true, None), Command::Next),
                (MenuItem::new("Previous", true, None), Command::Previous),
                (MenuItem::new("Quit", true, None), Command::Quit),
            ];
            for (index, (item, _)) in entries.iter().enumerate() {
                if index == 1 || index == 4 {
                    let _ = menu.append(&PredefinedMenuItem::separator());
                }
                let _ = menu.append(item);
            }
            let ids: Vec<_> = entries.iter().map(|(i, c)| (i.id().clone(), *c)).collect();
            let from_menu = tell.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
                if let Some((_, command)) = ids.iter().find(|(id, _)| *id == event.id) {
                    from_menu(*command);
                }
            })));
            TrayIconEvent::set_event_handler(Some(move |event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    tell(Command::Show);
                }
            }));
            let logo = crate::logo::rgba(32);
            let icon = tray_icon::Icon::from_rgba(logo, 32, 32)
                .ok()
                .and_then(|icon| {
                    TrayIconBuilder::new()
                        .with_menu(Box::new(menu))
                        .with_menu_on_left_click(false)
                        .with_tooltip("Vela")
                        .with_icon(icon)
                        .build()
                        .map_err(|error| eprintln!("Vela tray: {error}"))
                        .ok()
                });
            Self(icon)
        }

        pub fn is_there(&self) -> bool {
            self.0.is_some()
        }

        pub fn say(&self, text: &str) {
            if let Some(icon) = &self.0 {
                // Windows cuts tray text at 127 characters.
                let _ = icon.set_tooltip(Some(text.chars().take(120).collect::<String>()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(position: f32, playing: bool) -> NowPlaying {
        NowPlaying {
            track: 0,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover: None,
            duration: 200.0,
            position,
            playing,
        }
    }

    #[test]
    fn paths_are_plain_for_other_programs() {
        assert_eq!(plain(r"\\?\D:\Music\a.jpg"), r"D:\Music\a.jpg");
        assert_eq!(plain(r"\\?\UNC\nas\music\a.jpg"), r"\\nas\music\a.jpg");
        assert_eq!(plain(r"\\nas\music\a.jpg"), r"\\nas\music\a.jpg");
        assert_eq!(plain("/home/me/a.jpg"), "/home/me/a.jpg");
    }

    #[test]
    fn position_is_told_again_only_when_it_is_off() {
        let second = Duration::from_secs;
        let shown = |position, playing| Shown { now: song(position, playing), at: Instant::now() };
        // It runs along by itself.
        assert!(!shown(10.0, true).is_stale(&song(12.0, true), second(2)));
        assert!(!shown(10.0, false).is_stale(&song(10.0, false), second(60)));
        // Seeks both ways, a short one as well, and one while paused.
        assert!(shown(10.0, true).is_stale(&song(14.0, true), second(2)));
        assert!(shown(10.0, true).is_stale(&song(10.0, true), second(2)));
        assert!(shown(10.0, false).is_stale(&song(30.0, false), second(2)));
        // Pause and play.
        assert!(shown(10.0, true).is_stale(&song(12.0, false), second(2)));
        assert!(shown(10.0, false).is_stale(&song(10.0, true), second(2)));
    }
}
