//! Vela's mark: a sail, its star and one line of sea, twelve pixels square.

use crate::pixel;
use crate::theme::Palette;
use egui::{Color32, Rect, Ui};

const MARK: [&str; 12] = [
    ".....m....w.",
    ".....mm.....",
    "...w.mmm....",
    "..ww.mmmm...",
    "..ww.mmmmm..",
    ".www.mmmmmm.",
    ".www.mmmmmm.",
    "............",
    "wwwwwwwwwwww",
    ".wwwwwwwwww.",
    "............",
    "mm..mm..mm..",
];

pub fn paint(ui: &Ui, rect: Rect, palette: &Palette) {
    pixel::sprite(ui, rect, &MARK, |code| match code {
        b'm' => Some(palette.accent),
        b'w' => Some(palette.text),
        _ => None,
    });
}

/// The mark on a dark tile, for the window and tray icons.
pub fn rgba(side: u32) -> Vec<u8> {
    let cell = (side / 14).max(1);
    let margin = side.saturating_sub(cell * 12) / 2;
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let place = |v: u32| v.checked_sub(margin).map(|v| (v / cell) as usize);
            let code = place(y)
                .zip(place(x))
                .and_then(|(row, column)| MARK.get(row)?.as_bytes().get(column).copied());
            let color = match code {
                Some(b'm') => Color32::from_rgb(255, 107, 26),
                Some(b'w') => Color32::from_rgb(245, 241, 228),
                _ => Color32::from_rgb(20, 23, 32),
            };
            out.extend(color.to_array());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_a_dark_tile_with_an_orange_sail() {
        let pixels = super::rgba(32);
        let at = |x: usize, y: usize| &pixels[(y * 32 + x) * 4..][..3];
        assert_eq!(pixels.len(), 32 * 32 * 4);
        assert_eq!(at(0, 0), [20, 23, 32]);
        assert_eq!(at(4 + 6 * 2, 4 + 5 * 2), [255, 107, 26]);
        assert_eq!(at(4 + 6 * 2, 4 + 8 * 2), [245, 241, 228]);
    }
}
