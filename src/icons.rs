//! Pixel icons, drawn as tinted SVG textures. Most come from Pixelarticons
//! (assets/icons/LICENSE.txt); the transport, pins, compass and boat are Vela's own.

use egui::{Color32, Pos2, Rect, Ui, Vec2, pos2};

macro_rules! icons {
    ($($name:ident => $file:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$name),*];

            fn source(self) -> egui::ImageSource<'static> {
                match self {
                    $(Self::$name => egui::ImageSource::Bytes {
                        uri: concat!("bytes://vela/", $file, ".svg").into(),
                        bytes: egui::load::Bytes::Static(include_bytes!(concat!("../assets/icons/", $file, ".svg"))),
                    }),*
                }
            }
        }
    };
}

icons! {
    AppWindows => "app-windows",
    ArrowDownUp => "arrow-down-up",
    AudioLines => "audio-lines",
    ChartColumn => "chart-column",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    Compass => "compass",
    Copy => "copy",
    Disc3 => "disc-3",
    Download => "download",
    Ellipsis => "ellipsis",
    Eq => "eq",
    ExternalLink => "external-link",
    EyeOff => "eye-off",
    Folder => "folder",
    Heart => "heart",
    HeartFilled => "heart-filled",
    History => "history",
    House => "house",
    Image => "image",
    Keyboard => "keyboard",
    LayoutGrid => "layout-grid",
    LayoutList => "layout-list",
    Library => "library",
    ListEnd => "list-end",
    ListMusic => "list-music",
    ListPlus => "list-plus",
    ListStart => "list-start",
    Lock => "lock",
    Maximize2 => "maximize-2",
    MicVocal => "mic-vocal",
    Minimize2 => "minimize-2",
    Mug => "mug",
    Music => "music",
    PanelLeft => "panel-left",
    PauseFilled => "pause-filled",
    Pencil => "pencil",
    PictureInPicture2 => "picture-in-picture-2",
    Pin => "pin",
    PinFilled => "pin-filled",
    PinOff => "pin-off",
    Play => "play",
    PlayFilled => "play-filled",
    Plus => "plus",
    Repeat => "repeat",
    Repeat1 => "repeat-1",
    Sailboat => "sailboat",
    Search => "search",
    Settings => "settings",
    ShoppingCart => "shopping-cart",
    Shuffle => "shuffle",
    SkipBackFilled => "skip-back-filled",
    SkipForwardFilled => "skip-forward-filled",
    SlidersVertical => "sliders-vertical",
    Sparkles => "sparkles",
    Speaker => "speaker",
    Stage => "stage",
    Telescope => "telescope",
    Timer => "timer",
    Trash2 => "trash-2",
    UserRound => "user-round",
    Volume1 => "volume-1",
    Volume2 => "volume-2",
    VolumeX => "volume-x",
    X => "x",
}

/// Paint an icon centred on `center`, near `size` points. The drawings sit on
/// a twelve-pixel grid, so the size settles on a whole multiple of that and
/// the corner on a whole screen pixel; anything else would blur them.
pub fn paint(ui: &Ui, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let scale = ui.ctx().pixels_per_point();
    let wanted = size * scale;
    let steps = if wanted < 15.0 { 1.0 } else { (wanted / 12.0).round().max(2.0) };
    let side = steps * 12.0 / scale;
    let snap = |value: f32| ((value - side / 2.0) * scale).round() / scale;
    let rect = Rect::from_min_size(pos2(snap(center.x), snap(center.y)), Vec2::splat(side));
    if !ui.is_rect_visible(rect) {
        return;
    }
    egui::Image::new(icon.source())
        .fit_to_exact_size(Vec2::splat(side))
        .tint(color)
        .paint_at(ui, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_white_so_tinting_works() {
        for icon in Icon::ALL {
            let egui::ImageSource::Bytes { bytes, .. } = icon.source() else {
                panic!("icons are embedded");
            };
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.contains("fill=\"#ffffff\""), "{icon:?}");
            assert!(!text.contains("currentColor"), "{icon:?}");
        }
    }
}
