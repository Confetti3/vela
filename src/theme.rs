//! Palettes, accent colours and type shared by every Vela surface.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System if cfg!(windows) => "Match Windows",
            Self::System => "Match system",
        }
    }
}

/// `Artwork` follows the playing cover and `Season` the calendar; the others are
/// fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Ember,
    Coral,
    Gold,
    Lagoon,
    Iris,
    Rose,
    /// The colours of the time of year.
    Season,
    Artwork,
}

impl Accent {
    pub const ALL: [Self; 8] = [
        Self::Ember,
        Self::Coral,
        Self::Gold,
        Self::Lagoon,
        Self::Iris,
        Self::Rose,
        Self::Season,
        Self::Artwork,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ember => "Ember",
            Self::Coral => "Coral",
            Self::Gold => "Gold",
            Self::Lagoon => "Lagoon",
            Self::Iris => "Iris",
            Self::Rose => "Rose",
            Self::Season => "Season",
            Self::Artwork => "From artwork",
        }
    }

    /// Five steps from the brightest pixel to the deepest.
    pub fn ramp(self) -> Ramp {
        match self {
            Self::Ember | Self::Season | Self::Artwork => steps([0xFFD23F, 0xFF9F1C, 0xFF6B1A, 0xE0393E, 0x8F2D56]),
            Self::Coral => steps([0xFFE0A3, 0xFFB088, 0xFF806C, 0xD9527A, 0x7C3A78]),
            Self::Gold => steps([0xFFF0A8, 0xFFD84D, 0xF0B840, 0xC98A1B, 0x7A5A1E]),
            Self::Lagoon => steps([0xD9F99D, 0x6EE7A8, 0x40C4B4, 0x1E88B5, 0x27408B]),
            Self::Iris => steps([0xF5C2FF, 0xC4A1FF, 0x9C8CFF, 0x6A5AE0, 0x3B3390]),
            Self::Rose => steps([0xFFD1DC, 0xFF9EBF, 0xF478A8, 0xC2478F, 0x6B2C70]),
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Ember | Self::Season | Self::Artwork => Color32::from_rgb(255, 107, 26),
            Self::Coral => Color32::from_rgb(255, 128, 108),
            Self::Gold => Color32::from_rgb(240, 184, 64),
            Self::Lagoon => Color32::from_rgb(64, 196, 180),
            Self::Iris => Color32::from_rgb(156, 140, 255),
            Self::Rose => Color32::from_rgb(244, 120, 168),
        }
    }
}

pub type Ramp = [Color32; 5];

pub(crate) fn steps(hex: [u32; 5]) -> Ramp {
    hex.map(|v| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// The same hue at poster strength. Covers often average out to mud; near
/// greys stay grey.
fn vivid(color: Color32) -> Color32 {
    let mut hsva = egui::ecolor::Hsva::from(color);
    let hue = ((hsva.s - 0.08) / 0.18).clamp(0.0, 1.0);
    hsva.s = egui::lerp(hsva.s..=hsva.s.max(0.72), hue);
    hsva.v = hsva.v.max(0.45 + 0.35 * hue);
    readable_accent(Color32::from(hsva), true)
}

/// Steps around any one colour, for scenes that follow a cover. Bright steps
/// lean toward yellow and deep ones toward violet, like a sunset does.
pub fn ramp_from(color: Color32) -> Ramp {
    let base = vivid(color);
    [
        mix(mix(base, Color32::from_rgb(255, 222, 130), 0.45), Color32::WHITE, 0.35),
        mix(base, Color32::from_rgb(255, 206, 120), 0.38),
        base,
        mix(base, Color32::from_rgb(110, 30, 90), 0.38),
        mix(base, Color32::from_rgb(34, 24, 72), 0.70),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub background: Color32,
    pub surface: Color32,
    pub surface_raised: Color32,
    pub surface_hover: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub accent: Color32,
    /// Glyphs drawn on top of an accent fill.
    pub accent_text: Color32,
    pub danger: Color32,
    /// Unfilled part of seek and volume bars.
    pub track_fill: Color32,
    pub outline: Color32,
    /// Colours of pixel scenes and meters, brightest first.
    pub ramp: Ramp,
    /// How solid the panels are, when something shows behind them.
    pub veil: f32,
}

impl Palette {
    pub fn new(dark: bool, accent: Color32) -> Self {
        let ramp = ramp_from(accent);
        let accent = readable_accent(accent, dark);
        let accent_text = if luminance(accent) > 0.2 {
            Color32::from_rgb(14, 16, 22)
        } else {
            Color32::WHITE
        };
        let hex = |v: u32| steps([v; 5])[0];
        // Ink and sailcloth: a night-blue page with warm text, or the reverse.
        if dark {
            Self {
                dark,
                background: hex(0x0E1016),
                surface: hex(0x141720),
                surface_raised: hex(0x1D212C),
                surface_hover: hex(0x282D3A),
                text: hex(0xF5F1E4),
                secondary: hex(0xBDBAAE),
                muted: hex(0x918F86),
                accent,
                accent_text,
                danger: hex(0xFF7666),
                track_fill: hex(0x39404E),
                outline: hex(0x2B303D),
                ramp,
                veil: 1.0,
            }
        } else {
            Self {
                dark,
                background: hex(0xF4F0E3),
                surface: hex(0xEAE5D5),
                surface_raised: hex(0xDFD9C5),
                surface_hover: hex(0xD3CCB5),
                text: hex(0x15171E),
                secondary: hex(0x47474A),
                muted: hex(0x656259),
                accent,
                accent_text,
                danger: hex(0xB42E22),
                track_fill: hex(0xBFB79F),
                outline: hex(0xCBC4AE),
                ramp,
                veil: 1.0,
            }
        }
    }

    /// What a whole panel is filled with.
    pub fn page(&self) -> Color32 {
        alpha(self.background, self.veil)
    }

    pub fn with_ramp(mut self, ramp: Ramp) -> Self {
        self.ramp = ramp;
        self
    }
}

pub fn luminance(color: Color32) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

/// Shift a colour toward white or black until it stands out from the page.
/// Cover colours can be nearly black or nearly white, so text and buttons
/// drawn in them need a contrast floor.
pub fn readable_accent(color: Color32, dark: bool) -> Color32 {
    let mut out = color;
    for _ in 0..24 {
        let value = luminance(out);
        if dark && value < 0.22 {
            out = mix(out, Color32::WHITE, 0.08);
        } else if !dark && value > 0.20 {
            out = mix(out, Color32::BLACK, 0.08);
        } else {
            break;
        }
    }
    out
}

/// A step from one colour toward another that always gets there: rounding
/// would stop short steps on fast screens before the end.
pub fn approach(from: Color32, to: Color32, t: f32) -> Color32 {
    let step = |from: u8, to: u8| {
        let left = f32::from(to) - f32::from(from);
        let step = (left * t).abs().ceil().min(left.abs()) * left.signum();
        (f32::from(from) + step) as u8
    };
    Color32::from_rgb(step(from.r(), to.r()), step(from.g(), to.g()), step(from.b(), to.b()))
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

pub fn alpha(color: Color32, a: f32) -> Color32 {
    color.gamma_multiply(a.clamp(0.0, 1.0))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
/// The pixel face, in whole multiples of the grid it was drawn on.
pub fn display(size: f32) -> FontId {
    let size = (size / 11.0).round().max(1.0) * 11.0;
    FontId::new(size, FontFamily::Name("pixel".into()))
}
/// Captions, times and figures.
pub fn label() -> FontId {
    display(11.0)
}

/// Which large system fonts a library's names need.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scripts {
    pub japanese: bool,
    pub hangul: bool,
}

impl Scripts {
    pub fn scan<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut found = Self::default();
        for c in texts.into_iter().flat_map(str::chars) {
            match c as u32 {
                0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => {
                    found.japanese = true;
                }
                0x1100..=0x11FF | 0xA960..=0xA97F | 0xAC00..=0xD7FF => found.hangul = true,
                _ => {}
            }
        }
        found
    }
}

/// A font that came with the system, mapped rather than read: these are up to
/// 15 MB each, and only the few pages with the letters in use get loaded.
/// Every one is mapped once and stays, because egui keeps using it.
fn system_font(path: &Path) -> Option<&'static [u8]> {
    static MAPPED: Mutex<BTreeMap<PathBuf, &'static [u8]>> = Mutex::new(BTreeMap::new());
    let mut mapped = MAPPED.lock().ok()?;
    if let Some(bytes) = mapped.get(path) {
        return Some(bytes);
    }
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: Windows does not let programs write to its installed fonts
    // while they are open. Elsewhere they belong to the system, and an update
    // puts a new file in place of the old one. The map is never undone.
    let bytes: &'static [u8] = Box::leak(Box::new(unsafe { memmap2::Mmap::map(&file) }.ok()?));
    // egui gives up on anything that is not an outline font.
    if ![&b"\0\x01\0\0"[..], b"OTTO", b"ttcf", b"true"].iter().any(|kind| bytes.starts_with(kind)) {
        return None;
    }
    mapped.insert(path.to_owned(), bytes);
    Some(bytes)
}

/// Font files of the system for what the bundled ones lack: symbols, Japanese
/// and Korean. Any that are missing are left out.
#[cfg(any(windows, target_os = "macos"))]
fn system_fonts(scripts: Scripts) -> Vec<PathBuf> {
    let (folder, symbols, japanese, hangul) = if cfg!(windows) {
        let windows = std::env::var_os("WINDIR").map_or_else(|| "C:/Windows".into(), PathBuf::from);
        (windows.join("Fonts"), ["segoeui.ttf", "seguisym.ttf"], "YuGothM.ttc", "malgun.ttf")
    } else {
        let symbols = ["Supplemental/Arial Unicode.ttf", "Apple Symbols.ttf"];
        ("/System/Library/Fonts".into(), symbols, "Hiragino Sans GB.ttc", "AppleSDGothicNeo.ttc")
    };
    let asked = [(scripts.japanese, japanese), (scripts.hangul, hangul)];
    let scripts = asked.into_iter().filter(|(on, _)| *on).map(|(_, file)| file);
    symbols.into_iter().chain(scripts).map(|file| folder.join(file)).collect()
}

/// Every distribution keeps other fonts in other places, so ask fontconfig,
/// the way other programs there do.
#[cfg(not(any(windows, target_os = "macos")))]
fn system_fonts(scripts: Scripts) -> Vec<PathBuf> {
    let asked = [(true, "DejaVu Sans"), (scripts.japanese, "sans:lang=ja"), (scripts.hangul, "sans:lang=ko")];
    let best = |pattern: &str| {
        let found = std::process::Command::new("fc-match").args(["--format=%{file}", pattern]).output().ok()?;
        Some(PathBuf::from(String::from_utf8(found.stdout).ok()?))
    };
    asked.into_iter().filter(|(on, _)| *on).filter_map(|(_, pattern)| best(pattern)).collect()
}

/// Bundled Hanken Grotesk and Departure Mono, with the system's fonts behind them
/// for symbols and scripts they do not cover.
pub fn install_fonts(ctx: &egui::Context, scripts: Scripts) {
    let mut fonts = FontDefinitions::default();
    let bundled: [(&str, &'static [u8]); 4] = [
        (
            "hanken",
            include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"),
        ),
        (
            "hanken-medium",
            include_bytes!("../assets/fonts/HankenGrotesk-Medium.ttf"),
        ),
        (
            "hanken-bold",
            include_bytes!("../assets/fonts/HankenGrotesk-Bold.ttf"),
        ),
        (
            "departure",
            include_bytes!("../assets/fonts/DepartureMono-Regular.otf"),
        ),
    ];
    for (name, bytes) in bundled {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let mut fallbacks = Vec::new();
    for path in system_fonts(scripts) {
        let name = path.to_string_lossy().into_owned();
        if !fonts.font_data.contains_key(&name)
            && let Some(bytes) = system_font(&path)
        {
            fonts.font_data.insert(name.clone(), Arc::new(FontData::from_static(bytes)));
            fallbacks.push(name);
        }
    }
    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, first) in [
        (FontFamily::Proportional, "hanken"),
        (FontFamily::Name("medium".into()), "hanken-medium"),
        (FontFamily::Name("bold".into()), "hanken-bold"),
        (FontFamily::Name("pixel".into()), "departure"),
        (FontFamily::Monospace, "departure"),
    ] {
        let chain = std::iter::once(first.to_owned())
            .chain(fallbacks.iter().cloned())
            .chain(defaults.iter().cloned())
            .collect();
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_cover_colours_become_readable_in_both_themes() {
        for color in [Color32::BLACK, Color32::WHITE, Color32::from_rgb(10, 0, 60)] {
            assert!(luminance(readable_accent(color, true)) >= 0.2);
            assert!(luminance(readable_accent(color, false)) <= 0.25);
        }
    }

    #[test]
    fn scripts_are_detected_from_names() {
        assert_eq!(Scripts::scan(["Björk", "$NOT"]), Scripts::default());
        assert!(Scripts::scan(["初音ミク"]).japanese);
        assert!(Scripts::scan(["방탄소년단"]).hangul);
    }
}

#[cfg(test)]
mod approach_tests {
    use super::*;

    #[test]
    fn a_fade_ends_on_the_fastest_screens() {
        let (from, to) = (Color32::from_rgb(10, 200, 90), Color32::from_rgb(16, 183, 90));
        for rate in [30.0, 60.0, 240.0, 1000.0] {
            let mut shown = from;
            let steps = (0..10_000).take_while(|_| {
                let going = shown != to;
                shown = approach(shown, to, 1.0 - (-7.0f32 / rate).exp());
                going
            });
            assert!(steps.count() < 60, "{rate} frames a second");
            assert_eq!(shown, to);
        }
    }
}
