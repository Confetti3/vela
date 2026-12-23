//! Vela's colours and style, and covers as they are drawn everywhere.

use super::*;

impl VelaApp {
    pub(super) fn palette(&self, ctx: &egui::Context) -> Palette {
        let dark = match self.settings.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => ctx.system_theme() != Some(egui::Theme::Light),
        };
        // MilkDrop is light on black, and muddy through anything pale.
        let dark = dark || self.milk_behind();
        let (accent, ramp) = match self.settings.accent {
            Accent::Artwork => {
                let ramp = theme::ramp_from(self.tint);
                (ramp[2], ramp)
            }
            Accent::Season => (self.season_now().color(), self.season_now().ramp()),
            fixed => (fixed.color(), fixed.ramp()),
        };
        Palette::new(dark, accent).with_ramp(ramp)
    }

    /// What the sea and the boat wear today.
    pub(super) fn dress(&self) -> Dress {
        let (month, day) = dates::month_day();
        season::dress(self.settings.season, self.settings.season_days, month, day)
    }

    /// The season for colours, which stay when the weather is off.
    pub(super) fn season_now(&self) -> Season {
        self.dress().season.unwrap_or_else(|| Season::of_month(dates::month_day().0))
    }

    pub(super) fn apply_style(&mut self, ctx: &egui::Context, palette: &Palette) {
        let key = (palette.dark, palette.accent, self.settings.zoom.to_bits());
        if self.style_key == Some(key) {
            return;
        }
        self.style_key = Some(key);
        ctx.set_zoom_factor(self.settings.zoom);
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        ctx.set_theme(if palette.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.all_styles_mut(|style| {
            let v = &mut style.visuals;
            v.dark_mode = palette.dark;
            v.override_text_color = Some(palette.text);
            v.panel_fill = palette.background;
            v.window_fill = palette.surface_raised;
            v.window_stroke = egui::Stroke::new(1.0, palette.track_fill);
            v.window_corner_radius = 0.into();
            v.window_shadow = egui::Shadow::NONE;
            v.popup_shadow = egui::Shadow::NONE;
            v.menu_corner_radius = 0.into();
            v.extreme_bg_color = palette.surface_raised;
            v.text_edit_bg_color = Some(palette.surface_raised);
            v.selection.bg_fill = theme::alpha(palette.accent, 0.35);
            v.selection.stroke = egui::Stroke::new(1.0, palette.text);
            v.hyperlink_color = palette.accent;
            v.error_fg_color = palette.danger;
            for (widget, fill) in [
                (&mut v.widgets.noninteractive, palette.surface),
                (&mut v.widgets.inactive, Color32::TRANSPARENT),
                (&mut v.widgets.hovered, palette.surface_hover),
                (&mut v.widgets.active, palette.surface_hover),
                (&mut v.widgets.open, palette.surface_hover),
            ] {
                widget.bg_fill = fill;
                widget.weak_bg_fill = fill;
                widget.fg_stroke = egui::Stroke::new(1.0, palette.text);
                widget.bg_stroke = egui::Stroke::NONE;
                widget.corner_radius = 0.into();
                widget.expansion = 0.0;
            }
            v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, palette.outline);
            style.spacing.item_spacing = vec2(8.0, 6.0);
            style.spacing.button_padding = vec2(12.0, 7.0);
            style.spacing.menu_margin = 1.into();
            style.spacing.scroll = egui::style::ScrollStyle::floating();
            style.spacing.scroll.fade.strength = 0.0;
            style.interaction.selectable_labels = false;
            style.interaction.tooltip_delay = 0.45;
            for (name, font) in [
                (egui::TextStyle::Body, theme::regular(14.0)),
                (egui::TextStyle::Button, theme::regular(14.0)),
                (egui::TextStyle::Small, theme::regular(12.0)),
                (egui::TextStyle::Heading, theme::bold(20.0)),
            ] {
                style.text_styles.insert(name, font);
            }
        });
    }

    /// Ease the player tint toward the playing cover, and the page tint
    /// toward the open page's cover.
    pub(super) fn update_tints(&mut self, ctx: &egui::Context) {
        let base = match self.settings.accent {
            Accent::Season => self.season_now().color(),
            accent => accent.color(),
        };
        let playing = self
            .current()
            .and_then(|track| self.artwork.color(self.cover(track)))
            .unwrap_or(base);
        let page = self.page_color().unwrap_or(base);
        let t = 1.0 - (-ctx.input(|i| i.stable_dt).min(0.1) * 7.0).exp();
        for (shown, target) in [(&mut self.tint, playing), (&mut self.page_tint, page)] {
            if *shown != target {
                *shown = theme::approach(*shown, target, t);
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
    }

    pub(super) fn page_color(&self) -> Option<Color32> {
        let cover = match &self.page {
            Page::Artist(name) => &self.shelf.artists[self.shelf.artist(name)?].cover,
            Page::Album(key) => &self.shelf.find(key)?.cover,
            Page::Playlist(key) => self.cover(*self.playlist(key)?.tracks.first()?),
            Page::Mix(index) => self.cover(*self.home.mixes.get(*index)?.tracks.first()?),
            Page::Release(id) => return self.artwork.color(&crate::discover::cover_name(id)),
            _ => return None,
        };
        self.artwork.color(cover)
    }

    /// A cover, or a drawn placeholder while it loads or when it is missing.
    pub(super) fn paint_cover(&mut self, ui: &Ui, rect: Rect, cover: &str) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let pixels = rect.width() * ui.ctx().pixels_per_point();
        let size = if pixels > 150.0 {
            Size::Full
        } else {
            Size::Thumb
        };
        if let Some(texture) = self.artwork.texture(ui.ctx(), cover, size) {
            egui::Image::from_texture(&texture).paint_at(ui, rect);
        } else {
            self.wish_cover(ui.ctx(), cover);
            let (fill, glyph) = if ui.visuals().dark_mode {
                (Color32::from_rgb(35, 40, 52), Color32::from_rgb(96, 104, 122))
            } else {
                (Color32::from_rgb(214, 206, 184), Color32::from_rgb(142, 134, 112))
            };
            ui.painter().rect_filled(rect, 0.0, fill);
            crate::icons::paint(
                ui,
                crate::icons::Icon::Music,
                rect.center(),
                (rect.width() * 0.5).min(96.0),
                glyph,
            );
        }
    }

    /// One cover, four in a square, or a placeholder.
    pub(super) fn paint_covers(&mut self, ui: &Ui, rect: Rect, covers: &[String]) {
        if covers.len() < 4 {
            let cover = covers.first().cloned().unwrap_or_default();
            self.paint_cover(ui, rect, &cover);
            return;
        }
        let half = rect.size() / 2.0;
        for (index, cover) in covers.iter().take(4).enumerate() {
            let offset = vec2((index % 2) as f32 * half.x, (index / 2) as f32 * half.y);
            self.paint_cover(ui, Rect::from_min_size(rect.min + offset, half), cover);
        }
    }

    /// The Liked Songs cover: a pixel heart over water.
    pub(super) fn paint_liked_cover(&self, ui: &Ui, rect: Rect, palette: &Palette) {
        let ramp = &palette.ramp;
        if rect.width() > 90.0 {
            crate::pixel::poster(ui, rect, rect.width() / 30.0, 1, ramp, ramp[4], false);
        } else {
            ui.painter().rect_filled(rect, 0.0, ramp[3]);
        }
        let side = rect.width() * if rect.width() > 90.0 { 0.52 } else { 0.68 };
        let heart = Rect::from_center_size(rect.center(), egui::Vec2::splat(side));
        crate::pixel::sprite(ui, heart, &crate::pixel::HEART, |code| {
            (code == b'w').then_some(Color32::from_rgb(245, 241, 228))
        });
    }
}
