//! MilkDrop in Vela: in the scene at the top of a page or behind all of it, on
//! the Stage, in a window of its own, and the page where presets are kept or blocked.

use super::preferences::heading;
use super::*;
use crate::app::harbour::{News, progress, step};
use crate::icons::{self, Icon};
use crate::milkdrop::{self, Backdrop, Choices, Engine, PACKS, Pack, Preset};
use crate::pixel;
use crate::widgets::Cell;
use egui::{Key, ScrollArea, Sense, TextureId, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel};
use std::sync::mpsc::{Receiver, TryRecvError};

const BAR: f32 = 48.0;
const ROW: f32 = 48.0;
/// How long the picture settles after a change while no music plays.
const SETTLE: Duration = Duration::from_secs(4);
/// An engine nobody looks at is let go after this long.
const IDLE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Shown {
    #[default]
    All,
    Saved,
    Blocked,
    /// Not presets, but where to get some.
    More,
    /// How and where they are shown.
    Settings,
}

struct Reading {
    name: String,
    smooth: bool,
    text: Receiver<Result<String>>,
}

pub(super) struct Milk {
    pub(super) choices: Choices,
    engine: Option<Engine>,
    /// Why there is no engine.
    pub(super) trouble: Option<String>,
    presets: Vec<Preset>,
    scan: Option<Receiver<Vec<Preset>>>,
    scanned: bool,
    reading: Option<Reading>,
    /// The preset the engine has.
    loaded: String,
    earlier: Vec<String>,
    /// Presets that would not load. They are passed over until a restart.
    broken: HashSet<String>,
    /// Failures in a row, so a bad pack cannot keep Vela busy.
    failures: usize,
    since: Instant,
    drawn: Instant,
    settle: Instant,
    /// Asked for by the views of this frame, in pixels, and since when.
    room: Vec2,
    /// One of them deserves more than 30 pictures a second.
    quick: bool,
    resize: Option<([u32; 2], Instant)>,
    seen: Instant,
    pointer: Instant,
    shown: Shown,
    filter: String,
    rows: Vec<usize>,
    rows_key: u32,
}

impl Milk {
    pub(super) fn new(choices: Choices) -> Self {
        let now = Instant::now();
        Self {
            choices,
            engine: None,
            trouble: None,
            presets: Vec::new(),
            scan: None,
            scanned: false,
            reading: None,
            loaded: String::new(),
            earlier: Vec::new(),
            broken: HashSet::new(),
            failures: 0,
            since: now,
            drawn: now,
            settle: now + SETTLE,
            room: Vec2::ZERO,
            quick: false,
            resize: None,
            seen: now,
            pointer: now,
            shown: Shown::All,
            filter: String::new(),
            rows: Vec::new(),
            rows_key: 0,
        }
    }

    /// Let go of the engine, which needs the window's graphics context.
    pub(super) fn close(&mut self) {
        self.engine = None;
    }

    pub(super) fn show_settings(&mut self) {
        self.shown = Shown::Settings;
    }

    pub(super) fn rescan(&mut self) {
        self.scanned = false;
    }

    /// The picture, once there is one.
    fn picture(&self) -> Option<(TextureId, Vec2)> {
        let engine = self.engine.as_ref().filter(|engine| engine.size[0] > 0 && !self.loaded.is_empty())?;
        Some((engine.id, vec2(engine.size[0] as f32, engine.size[1] as f32)))
    }

    /// Fill `rect` with the picture, cut to its shape.
    fn paint(&self, ui: &Ui, rect: Rect) -> bool {
        let Some((id, size)) = self.picture() else {
            return false;
        };
        let scale = (rect.width() / size.x).max(rect.height() / size.y).max(f32::EPSILON);
        let part = rect.size() / (size * scale) / 2.0;
        // OpenGL's pictures start at the bottom.
        let uv = Rect::from_min_max(pos2(0.5 - part.x, 0.5 + part.y), pos2(0.5 + part.x, 0.5 - part.y));
        ui.painter().image(id, rect, uv, Color32::WHITE);
        true
    }
}

/// A picture size for a view: in steps, so dragging a window's edge does not
/// remake it constantly, and never larger than is worth its cost.
fn fitting(room: Vec2) -> [u32; 2] {
    let scale = (1600.0 / room.x.max(room.y).max(1.0)).min(1.0);
    let side = |length: f32| (((length * scale) / 16.0).round() as u32 * 16).max(160);
    [side(room.x), side(room.y)]
}

impl VelaApp {
    pub(super) fn milk_behind(&self) -> bool {
        self.milk.choices.backdrop == Backdrop::Whole && !self.stage && self.mini.is_none() && self.milk.trouble.is_none()
    }

    pub(super) fn save_milk(&mut self) {
        if let Err(error) = self.milk.choices.save(&self.paths.milkdrop()) {
            self.toast(format!("Could not save the MilkDrop choices: {error:#}"));
        }
    }

    /// Draw the next picture, before the interface that shows it.
    pub(super) fn update_milk(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let quick = std::mem::take(&mut self.milk.quick);
        let room = std::mem::replace(&mut self.milk.room, Vec2::ZERO);
        if room.x < 1.0 {
            if self.milk.engine.is_some() && self.milk.seen.elapsed() > IDLE {
                self.milk.engine = None;
                self.milk.loaded.clear();
            }
            return;
        }
        self.milk.seen = Instant::now();
        if self.milk.trouble.is_some() {
            return;
        }
        self.find_presets(ctx);
        if self.milk.engine.is_none() {
            match Engine::new(frame) {
                Ok(engine) => {
                    self.milk.engine = Some(engine);
                    self.milk.loaded.clear();
                }
                Err(error) => {
                    let trouble = format!("{error:#}");
                    // At the top of a page the boat simply stays.
                    if quick || self.milk_behind() {
                        self.toast(format!("MilkDrop is not available: {trouble}"));
                    }
                    self.milk.trouble = Some(trouble);
                    self.milk.choices.window = false;
                    return;
                }
            }
        }
        self.change_preset(ctx);

        let playing = self.player.is_playing();
        let milk = &mut self.milk;
        let Some(engine) = milk.engine.as_mut().filter(|_| !milk.loaded.is_empty()) else {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        };
        let mut size = fitting(room);
        if engine.size[0] > 0 && size != engine.size {
            // Wait until the window has kept its new size for a moment.
            match milk.resize {
                Some((to, since)) if to == size => {
                    if since.elapsed() < Duration::from_millis(250) {
                        size = engine.size;
                    }
                }
                _ => {
                    milk.resize = Some((size, Instant::now()));
                    size = engine.size;
                }
            }
            ctx.request_repaint_after(Duration::from_millis(260));
        }
        let now = Instant::now();
        if !playing && now > milk.settle && size == engine.size {
            return;
        }
        let pace = Duration::from_millis(if quick { 16 } else { 33 });
        let elapsed = milk.drawn.elapsed();
        // A little early is better than a whole screen refresh late.
        if elapsed + Duration::from_millis(4) >= pace || size != engine.size {
            let rate = self.player.samples(&mut self.samples);
            if !playing {
                self.samples.clear();
            }
            let fresh = (elapsed.as_secs_f32().min(0.1) * rate as f32) as usize;
            let from = self.samples.len().saturating_sub(fresh);
            engine.draw(size, &self.samples[from..]);
            milk.drawn = now;
        }
        ctx.request_repaint_after(pace.saturating_sub(milk.drawn.elapsed()));
    }

    fn find_presets(&mut self, ctx: &egui::Context) {
        if !self.milk.scanned {
            self.milk.scanned = true;
            let (sender, receiver) = std::sync::mpsc::channel();
            let (folder, ctx) = (self.paths.presets(), ctx.clone());
            std::thread::spawn(move || {
                let _ = sender.send(milkdrop::presets(&folder));
                ctx.request_repaint();
            });
            self.milk.scan = Some(receiver);
        }
        if let Some(presets) = self.milk.scan.as_ref().and_then(|scan| scan.try_recv().ok()) {
            self.milk.presets = presets;
            self.milk.scan = None;
            self.milk.rows_key = 0;
        }
    }

    /// Move on when it is time, and take over a preset that has been read.
    fn change_preset(&mut self, ctx: &egui::Context) {
        let playing = self.player.is_playing();
        let milk = &mut self.milk;
        if milk.presets.is_empty() {
            return;
        }
        if let Some(reading) = &milk.reading {
            let text = match reading.text.try_recv() {
                Ok(text) => text,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("not read")),
            };
            let Some((reading, engine)) = milk.reading.take().zip(milk.engine.as_mut()) else {
                return;
            };
            milk.since = Instant::now();
            milk.settle = milk.since + SETTLE;
            match text.and_then(|text| engine.load(text, reading.smooth && !milk.loaded.is_empty())) {
                Ok(()) => {
                    milk.failures = 0;
                    milk.loaded.clone_from(&reading.name);
                    if milk.choices.current != reading.name {
                        milk.choices.current = reading.name;
                        self.save_milk();
                    }
                }
                Err(error) => {
                    eprintln!("Vela MilkDrop: {}: {error:#}", reading.name);
                    milk.broken.insert(reading.name);
                    milk.failures += 1;
                    if milk.failures < 8 {
                        self.next_preset(true, ctx);
                    }
                }
            }
            return;
        }
        if milk.loaded.is_empty() {
            let current = milk.choices.current.clone();
            let known = !milk.choices.blocked.contains(&current) && milk.presets.iter().any(|preset| preset.name == current);
            if known && milk.failures == 0 {
                self.read_preset(&current, false, ctx);
            } else if milk.failures < 8 {
                self.next_preset(false, ctx);
            }
        } else if !playing {
            // Time stands still with the music.
            milk.since += ctx.input(|i| Duration::from_secs_f32(i.unstable_dt.clamp(0.0, 1.0))).min(milk.since.elapsed());
        } else if !milk.choices.hold && milk.since.elapsed().as_secs() >= u64::from(milk.choices.seconds) {
            self.next_preset(true, ctx);
        }
    }

    fn read_preset(&mut self, name: &str, smooth: bool, ctx: &egui::Context) {
        let Some(preset) = self.milk.presets.iter().find(|preset| preset.name == name).cloned() else {
            return;
        };
        let (sender, text) = std::sync::mpsc::channel();
        self.milk.reading = Some(Reading { name: preset.name.clone(), smooth, text });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(preset.read());
            ctx.request_repaint();
        });
    }

    fn next_preset(&mut self, smooth: bool, ctx: &egui::Context) {
        let milk = &self.milk;
        let mut pick = None;
        for attempt in 0..20 {
            pick = milk.choices.another(&milk.presets, seed().wrapping_add(attempt * 7919)).map(|preset| preset.name.clone());
            if pick.as_ref().is_none_or(|name| !milk.broken.contains(name)) {
                break;
            }
        }
        match pick {
            Some(name) if name != self.milk.loaded => {
                self.remember_preset();
                self.read_preset(&name, smooth, ctx);
            }
            _ => self.milk.since = Instant::now(),
        }
    }

    fn remember_preset(&mut self) {
        let milk = &mut self.milk;
        if !milk.loaded.is_empty() && milk.earlier.last() != Some(&milk.loaded) {
            milk.earlier.push(milk.loaded.clone());
            if milk.earlier.len() > 100 {
                milk.earlier.remove(0);
            }
        }
    }

    pub(super) fn milk_action(&mut self, action: MilkAction, ctx: &egui::Context) {
        let current = self.milk.choices.current.clone();
        match action {
            MilkAction::Next => self.next_preset(true, ctx),
            MilkAction::Previous => {
                if let Some(name) = self.milk.earlier.pop() {
                    self.read_preset(&name, true, ctx);
                }
            }
            MilkAction::Show(name) => {
                self.remember_preset();
                self.read_preset(&name, true, ctx);
            }
            MilkAction::Save(name) => {
                let name = name.unwrap_or(current);
                if !self.milk.choices.saved.remove(&name) {
                    self.milk.choices.blocked.remove(&name);
                    self.milk.choices.saved.insert(name);
                }
            }
            MilkAction::Block(name) => {
                let name = name.unwrap_or_else(|| current.clone());
                if !self.milk.choices.blocked.remove(&name) {
                    self.milk.choices.saved.remove(&name);
                    let title = name.rsplit('/').next().unwrap_or(&name).to_owned();
                    self.toast(format!("{title} will not come up again"));
                    self.milk.choices.blocked.insert(name.clone());
                    if name == current {
                        self.next_preset(true, ctx);
                    }
                    self.milk.earlier.retain(|earlier| *earlier != name);
                }
            }
            MilkAction::Hold => self.milk.choices.hold = !self.milk.choices.hold,
            MilkAction::OnlySaved => self.milk.choices.only_saved = !self.milk.choices.only_saved,
            MilkAction::Backdrop(to) => {
                let choices = &mut self.milk.choices;
                let at = Backdrop::ALL.iter().position(|backdrop| *backdrop == choices.backdrop).unwrap_or(0);
                choices.backdrop = to.unwrap_or(Backdrop::ALL[(at + 1) % 3]);
                if to.is_none() {
                    let text = match choices.backdrop {
                        Backdrop::Off => "MilkDrop is off, the boat is back",
                        Backdrop::Scene => "MilkDrop at the top of the page",
                        Backdrop::Whole => "MilkDrop behind the whole window",
                    };
                    self.toast(text);
                }
                self.milk.trouble = None;
                self.milk.settle = Instant::now() + SETTLE;
            }
            MilkAction::Window => {
                self.milk.choices.window = !self.milk.choices.window;
                self.milk.trouble = None;
                self.milk.settle = Instant::now() + SETTLE;
            }
            MilkAction::OnTop => self.milk.choices.on_top = !self.milk.choices.on_top,
            MilkAction::Download(pack) => {
                let folder = self.paths.presets();
                self.milk.shown = Shown::More;
                self.open(Page::Milkdrop);
                self.start(&format!("Downloading {}", pack.name), move |news, cancel| {
                    let tell = |size: u64| progress(news, &format!("Downloading {}: {size} MB", pack.name));
                    pack.download(&folder, cancel, &tell)?;
                    Ok(News::Presets)
                });
                return;
            }
            MilkAction::Folder => {
                let folder = self.paths.presets();
                if let Err(error) = std::fs::create_dir_all(&folder) {
                    self.toast(format!("Could not make the folder: {error}"));
                } else {
                    crate::system::open_folder(&folder);
                    // Whatever is put there shows up on the next visit.
                    self.milk.rescan();
                }
                return;
            }
        }
        self.milk.rows_key = 0;
        self.save_milk();
    }

    // ---- Showing it ------------------------------------------------------

    /// Ask for a picture of this size, in points.
    fn want_milk(&mut self, ui: &Ui, size: Vec2, quick: bool) {
        let room = size * ui.ctx().pixels_per_point();
        if room.x * room.y > self.milk.room.x * self.milk.room.y {
            self.milk.room = room;
        }
        self.milk.quick |= quick;
        if self.milk.picture().is_none() && self.milk.trouble.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }

    /// The scene at the top of a page, while music plays. Without one the
    /// page paints its own.
    pub(super) fn paint_scene(&mut self, ui: &Ui, rect: Rect, palette: &Palette) -> bool {
        let here = self.milk.choices.backdrop == Backdrop::Scene && self.page != Page::Milkdrop;
        if !here || self.milk.trouble.is_some() || !self.player.is_playing() || !ui.is_rect_visible(rect) {
            return false;
        }
        // Presets are made for screens, so a strip shows the middle of one.
        self.want_milk(ui, vec2(rect.width(), rect.height().max(rect.width() * 0.42)), false);
        if !self.milk.paint(ui, rect) {
            return false;
        }
        if !ui.rect_contains_pointer(rect) {
            return true;
        }
        let saved = self.milk.choices.saved.contains(&self.milk.choices.current);
        let side = 38.0;
        for (index, (icon, label, action)) in [
            (Icon::Image, "All presets", Action::Open(Page::Milkdrop)),
            (Icon::EyeOff, "Never show this preset again", Action::Milk(MilkAction::Block(None))),
            (
                if saved { Icon::HeartFilled } else { Icon::Heart },
                if saved { "Remove from saved presets" } else { "Save this preset" },
                Action::Milk(MilkAction::Save(None)),
            ),
            (Icon::ChevronRight, "Another preset", Action::Milk(MilkAction::Next)),
        ]
        .into_iter()
        .enumerate()
        {
            let key = Rect::from_min_size(
                pos2(rect.right() - (index + 1) as f32 * (side + 1.0), rect.bottom() - side - 1.0),
                egui::Vec2::splat(side),
            );
            ui.painter().rect_filled(key, 0.0, palette.background);
            if Cell::new(label).icon(icon).active(index == 2 && saved).show(ui, key, ("scene", index), palette).clicked() {
                self.act(action);
            }
        }
        true
    }

    /// Show the picture and ask for one of this size.
    pub(super) fn paint_milk(&mut self, ui: &Ui, rect: Rect, quick: bool) {
        self.want_milk(ui, rect.size(), quick);
        if !self.milk.paint(ui, rect) {
            ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        }
    }

    /// Cells to steer it with: previous, next, the name, save, block, hold.
    pub(super) fn draw_milk_bar(&mut self, ui: &Ui, bar: Rect, palette: &Palette) {
        ui.painter().rect_filled(bar, 0.0, palette.background);
        let current = self.milk.choices.current.clone();
        let saved = self.milk.choices.saved.contains(&current);
        let mut x = bar.left();
        for (icon, label, action, on) in [
            (Icon::ChevronLeft, "Previous preset", MilkAction::Previous, !self.milk.earlier.is_empty()),
            (Icon::ChevronRight, "Another preset", MilkAction::Next, true),
        ] {
            let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(BAR, bar.height()));
            if Cell::new(label).icon(icon).enabled(on).show(ui, rect, ("milk", label), palette).clicked() {
                self.act(Action::Milk(action));
            }
            widgets::vline(ui, bar, rect.right(), palette);
            x = rect.right() + 1.0;
        }
        let mut right = bar.right();
        for (icon, label, action, on) in [
            (
                Icon::Lock,
                if self.milk.choices.hold { "Let presets change" } else { "Stay with this preset" },
                MilkAction::Hold,
                self.milk.choices.hold,
            ),
            (Icon::EyeOff, "Never show this preset again", MilkAction::Block(None), false),
            (
                if saved { Icon::HeartFilled } else { Icon::Heart },
                if saved { "Remove from saved presets" } else { "Save this preset" },
                MilkAction::Save(None),
                saved,
            ),
        ] {
            let rect = Rect::from_min_size(pos2(right - BAR, bar.top()), vec2(BAR, bar.height()));
            if Cell::new(label).icon(icon).active(on).show(ui, rect, ("milk-keep", icon as usize), palette).clicked() {
                self.act(Action::Milk(action));
            }
            right = rect.left();
            widgets::vline(ui, bar, right, palette);
        }
        let title = current.rsplit('/').next().unwrap_or(&current);
        let width = right - x - 28.0;
        if width > 40.0 {
            widgets::text(ui, pos2(x + 14.0, bar.center().y), title, theme::medium(14.0), palette.text, width);
        }
    }

    /// The window of its own. Everything but the picture hides until the
    /// pointer moves.
    pub(super) fn draw_milk_window(&mut self, ctx: &egui::Context) {
        if !self.milk.choices.window {
            return;
        }
        let builder = ViewportBuilder::default()
            .with_title("MilkDrop · Vela")
            .with_inner_size(vec2(960.0, 540.0))
            .with_min_inner_size(vec2(420.0, 240.0))
            .with_window_level(if self.milk.choices.on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
        let palette = self.stage_palette();
        ctx.show_viewport_immediate(ViewportId::from_hash_of("vela-milkdrop"), builder, |ui, _| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(ui, |ui| self.draw_flyout(ui, &palette));
        });
    }

    fn draw_flyout(&mut self, ui: &mut Ui, palette: &Palette) {
        let area = ui.max_rect();
        ui.visuals_mut().override_text_color = Some(palette.text);
        self.paint_milk(ui, area, true);
        let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let toggle_full = |ui: &Ui| ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_down());
        if moved {
            self.milk.pointer = Instant::now();
        }
        let body = ui.interact(area, ui.scope_id().with("milk-body"), Sense::click());
        if body.double_clicked() {
            toggle_full(ui);
        }
        for (key, action) in [
            (Key::Space, Action::Toggle),
            (Key::ArrowRight, Action::Milk(MilkAction::Next)),
            (Key::ArrowLeft, Action::Milk(MilkAction::Previous)),
            (Key::S, Action::Milk(MilkAction::Save(None))),
            (Key::B, Action::Milk(MilkAction::Block(None))),
            (Key::H, Action::Milk(MilkAction::Hold)),
        ] {
            if ui.input(|i| i.key_pressed(key)) {
                self.act(action);
            }
        }
        if ui.input(|i| i.key_pressed(Key::F)) || (full && ui.input(|i| i.key_pressed(Key::Escape))) {
            toggle_full(ui);
        }
        if ui.input(|i| i.viewport().close_requested()) {
            self.act(Action::Milk(MilkAction::Window));
        }
        if self.milk.pointer.elapsed() > Duration::from_millis(2200) {
            if ui.rect_contains_pointer(area) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(300));
        let bar = area.with_min_y(area.bottom() - BAR);
        self.draw_milk_bar(ui, bar.with_max_x(bar.right() - BAR * 2.0 - 2.0), palette);
        ui.painter().rect_filled(bar.with_min_x(bar.right() - BAR * 2.0 - 2.0), 0.0, palette.background);
        let top = self.milk.choices.on_top;
        for (index, icon, label) in [
            (0, if full { Icon::Minimize2 } else { Icon::Maximize2 }, "Full screen (F)"),
            (1, if top { Icon::PinFilled } else { Icon::Pin }, "Keep above other windows"),
        ] {
            let right = bar.right() - index as f32 * (BAR + 1.0);
            let rect = Rect::from_min_max(pos2(right - BAR, bar.top()), pos2(right, bar.bottom()));
            if Cell::new(label).icon(icon).active(index == 1 && top).show(ui, rect, ("flyout", index), palette).clicked() {
                if index == 0 {
                    toggle_full(ui);
                } else {
                    self.act(Action::Milk(MilkAction::OnTop));
                }
            }
            widgets::vline(ui, bar, rect.left() - 1.0, palette);
        }
        widgets::hline(ui, bar, bar.top(), palette);
        if let Some(track) = self.current() {
            let track = &self.library.tracks[track];
            let line = format!("{}  ·  {}", track.title, track.artists.replace(';', ", "));
            pages::plate(ui, area.min + vec2(24.0, 28.0), &line, theme::medium(15.0), palette.text, area.width() - 48.0, palette);
        }
    }

    /// The pointer moved over it a moment ago.
    pub(super) fn milk_steered(&self) -> bool {
        self.milk.pointer.elapsed() < Duration::from_millis(2200)
    }

    /// The same cells on the Stage, while the pointer moves.
    pub(super) fn draw_stage_milk(&mut self, ui: &Ui, area: Rect, palette: &Palette) {
        if ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_down()) {
            self.milk.pointer = Instant::now();
        }
        if !self.milk_steered() {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(300));
        let bar = area.with_min_y(area.bottom() - BAR);
        let mut right = bar.right();
        for (icon, label, action, on) in [
            (Icon::ListMusic, "All presets", Action::Open(Page::Milkdrop), false),
            (Icon::AppWindows, "In a window of its own (D)", Action::Milk(MilkAction::Window), self.milk.choices.window),
            (Icon::Image, "Behind the pages: at the top, everywhere or off (B)", Action::Milk(MilkAction::Backdrop(None)), false),
        ] {
            let rect = Rect::from_min_max(pos2(right - BAR, bar.top()), pos2(right, bar.bottom()));
            ui.painter().rect_filled(rect, 0.0, palette.background);
            if Cell::new(label).icon(icon).active(on).show(ui, rect, ("stage-milk", icon as usize), palette).clicked() {
                self.act(action);
            }
            right = rect.left() - 1.0;
            widgets::vline(ui, bar, right, palette);
        }
        self.draw_milk_bar(ui, bar.with_max_x(right), palette);
        widgets::hline(ui, bar, bar.top(), palette);
    }

    // ---- The presets page ------------------------------------------------

    pub(super) fn draw_milkdrop(&mut self, ui: &mut Ui, palette: &Palette) {
        self.draw_banner(ui, "MilkDrop", "Presets that move with the music", palette);
        let whole = ui.available_rect_before_wrap();
        // The picture beside the list, or above it in a narrow window.
        let wide = whole.width() > 820.0;
        let (view, list) = if wide {
            let split = (whole.left() + whole.width() * 0.52).round();
            (whole.with_max_x(split), whole.with_min_x(split + 1.0))
        } else {
            let split = (whole.top() + (whole.width() * 0.4).min(whole.height() * 0.45)).round();
            (whole.with_max_y(split), whole.with_min_y(split + 1.0))
        };
        let bar = view.with_min_y(view.bottom() - BAR);
        let picture = view.with_max_y(bar.top());
        if let Some(trouble) = self.milk.trouble.clone() {
            ui.painter().rect_filled(picture, 0.0, palette.surface);
            icons::paint(ui, Icon::EyeOff, picture.center() - vec2(0.0, 24.0), 32.0, palette.muted);
            let words = widgets::galley(ui, &trouble, theme::regular(14.0), palette.secondary, picture.width() - 40.0);
            let at = picture.center() - vec2(words.size().x / 2.0, -10.0);
            ui.painter().galley(at, words, palette.secondary);
        } else {
            self.paint_milk(ui, picture, true);
        }
        self.draw_milk_bar(ui, bar, palette);
        widgets::hline(ui, bar, bar.top(), palette);
        widgets::hline(ui, bar, bar.bottom(), palette);
        if wide {
            widgets::vline(ui, whole, view.right(), palette);
        }
        self.draw_presets(ui, list, palette);
    }

    fn draw_presets(&mut self, ui: &mut Ui, area: Rect, palette: &Palette) {
        let head = area.with_max_y(area.top() + BAR);
        let mut x = head.left();
        let tabs = [
            ("All", Shown::All),
            ("Saved", Shown::Saved),
            ("Blocked", Shown::Blocked),
            ("Get more", Shown::More),
            ("Settings", Shown::Settings),
        ]
        .map(|(name, shown)| {
            let cell = Cell::new(name).text(name).filled(self.milk.shown == shown).active(self.milk.shown == shown);
            let width = cell.width(ui);
            (name, shown, cell, width)
        });
        // They share the row, so that none is cut off in a small window.
        let spare = (head.width() - tabs.iter().map(|tab| tab.3 + 1.0).sum::<f32>()) / tabs.len() as f32;
        for (name, shown, cell, width) in tabs {
            let rect = Rect::from_min_size(pos2(x, head.top()), vec2((width + spare.min(24.0)).floor(), BAR));
            if cell.show(ui, rect, ("milk-tab", name), palette).clicked() {
                self.milk.shown = shown;
                self.milk.rows_key = 0;
            }
            widgets::vline(ui, head, rect.right(), palette);
            x = rect.right() + 1.0;
        }
        widgets::hline(ui, head, head.bottom(), palette);
        let area = area.with_min_y(head.bottom() + 1.0);
        if self.milk.shown == Shown::More {
            self.draw_packs(ui, area, palette);
            return;
        }
        if self.milk.shown == Shown::Settings {
            let mut child = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(20.0, 0.0))));
            child.set_clip_rect(area);
            child.spacing_mut().item_spacing = vec2(8.0, 0.0);
            ScrollArea::vertical().id_salt("milk-choices").content_margin(SHORE).auto_shrink(false).show(&mut child, |ui| {
                ui.add_space(10.0);
                self.milk_toggles(ui, true, palette);
            });
            return;
        }
        let head = area.with_max_y(area.top() + BAR);
        icons::paint(ui, Icon::Search, pos2(head.left() + 24.0, head.center().y), 18.0, palette.muted);
        let field = Rect::from_min_max(pos2(head.left() + 44.0, head.top() + 4.0), head.max - vec2(8.0, 4.0));
        let edit = egui::TextEdit::singleline(&mut self.milk.filter)
            .id(ui.scope_id().with("milk-filter"))
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new("Filter").color(palette.muted))
            .align(egui::Align2::LEFT_CENTER);
        ui.put(field, edit);
        widgets::hline(ui, head, head.bottom(), palette);

        self.index_presets();
        let rows = self.milk.rows.len();
        let body = area.with_min_y(head.bottom() + 1.0);
        // Vela's own few fill no list, so the way to more goes below them.
        let few = self.milk.shown == Shown::All && self.milk.filter.is_empty() && self.milk.scan.is_none() && rows < 10;
        if few {
            self.draw_packs(ui, body.with_min_y(body.top() + rows as f32 * ROW), palette);
        }
        let body = if few { body.with_max_y(body.top() + rows as f32 * ROW) } else { body };
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
        child.spacing_mut().item_spacing = Vec2::ZERO;
        if rows == 0 {
            let text = match self.milk.shown {
                _ if self.milk.scan.is_some() => "Looking for presets",
                Shown::Saved => "Save a preset with the heart and it stays here.",
                Shown::Blocked => "Presets you never want to see again end up here.",
                _ => "No preset has that name.",
            };
            widgets::text(&child, body.min + vec2(20.0, 32.0), text, theme::regular(14.0), palette.muted, body.width() - 40.0);
            return;
        }
        ScrollArea::vertical().id_salt("milk-rows").content_margin(SHORE).auto_shrink(false).show_rows(&mut child, ROW, rows, |ui, range| {
            for row in range {
                let preset = self.milk.presets[self.milk.rows[row]].clone();
                self.draw_preset(ui, &preset, palette);
            }
        });
    }

    /// The libraries there are, each with its download.
    fn draw_packs(&mut self, ui: &mut Ui, area: Rect, palette: &Palette) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(20.0, 0.0))));
        child.set_clip_rect(area);
        child.spacing_mut().item_spacing = vec2(8.0, 0.0);
        ScrollArea::vertical().id_salt("milk-packs").content_margin(SHORE).auto_shrink(false).show(&mut child, |ui| {
            self.draw_job(ui, palette);
            self.pack_steps(ui, palette);
            let detail = "Drop .milk files or a .zip of them on this page";
            if step(ui, None, "Your own presets", detail, Some((Icon::Folder, "Open folder")), palette) {
                self.act(Action::Milk(MilkAction::Folder));
            }
        });
    }

    fn pack_steps(&mut self, ui: &mut Ui, palette: &Palette) {
        let folder = self.paths.presets();
        for pack in &PACKS {
            let here = pack.is_here(&folder);
            let button = (!here).then_some((Icon::Download, "Download"));
            let detail = if here { "Downloaded" } else { pack.detail };
            if step(ui, None, pack.name, detail, button, palette) {
                self.act(Action::Milk(MilkAction::Download(pack)));
            }
        }
    }

    /// Files dropped on the presets page.
    pub(super) fn add_presets(&mut self, paths: &[PathBuf]) {
        let folder = self.paths.presets();
        let results = paths.iter().map(|path| milkdrop::add(&folder, path));
        match results.collect::<Result<Vec<_>>>() {
            Ok(added) => self.toast(format!("Added {}", widgets::count(added.len(), "file"))),
            Err(error) => self.toast(format!("{error:#}")),
        }
        self.milk.rescan();
    }

    fn index_presets(&mut self) {
        let milk = &mut self.milk;
        let key = pixel::hash(&format!("{:?}{}", milk.shown, milk.filter)) | 1;
        if milk.rows_key == key {
            return;
        }
        milk.rows_key = key;
        let filter = normalize(&milk.filter);
        let choices = &milk.choices;
        let presets = milk.presets.iter().enumerate();
        milk.rows = presets
            .filter(|(_, preset)| match milk.shown {
                Shown::All => true,
                Shown::More | Shown::Settings => false,
                Shown::Saved => choices.saved.contains(&preset.name),
                Shown::Blocked => choices.blocked.contains(&preset.name),
            })
            .filter(|(_, preset)| {
                filter.is_empty() || {
                    let name = normalize(&preset.name);
                    filter.split_whitespace().all(|word| name.contains(word))
                }
            })
            .map(|(index, _)| index)
            .collect();
    }

    fn draw_preset(&mut self, ui: &mut Ui, preset: &Preset, palette: &Palette) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        widgets::describe(&response, egui::Role::Button, preset.title());
        let current = self.milk.choices.current == preset.name;
        let blocked = self.milk.choices.blocked.contains(&preset.name);
        let saved = self.milk.choices.saved.contains(&preset.name);
        let pointed = ui.rect_contains_pointer(rect);
        if pointed {
            ui.painter().rect_filled(rect, 0.0, palette.surface_hover);
        }
        if current {
            ui.painter().rect_filled(rect.with_max_x(rect.left() + 4.0), 0.0, palette.accent);
        }
        let mut right = rect.right() - 8.0;
        for (icon, label, action, on) in [
            (Icon::EyeOff, if blocked { "Allow again" } else { "Never show this preset" }, MilkAction::Block(Some(preset.name.clone())), blocked),
            (
                if saved { Icon::HeartFilled } else { Icon::Heart },
                if saved { "Remove from saved presets" } else { "Save this preset" },
                MilkAction::Save(Some(preset.name.clone())),
                saved,
            ),
        ] {
            if pointed || on {
                let button = widgets::IconButton::new(icon, label).active(on);
                if button.show_at(ui, pos2(right - 16.0, rect.center().y), (&preset.name, icon as usize), palette).clicked() {
                    self.act(Action::Milk(action));
                }
            }
            right -= 36.0;
        }
        let color = if blocked { palette.muted } else if current { palette.accent } else { palette.text };
        let (x, width) = (rect.left() + 20.0, right - rect.left() - 28.0);
        let y = rect.center().y;
        widgets::text(ui, pos2(x, y - 9.0), preset.title(), theme::medium(14.0), color, width);
        let folder = preset.folder().replace('/', "  ·  ");
        widgets::text(ui, pos2(x, y + 10.0), &folder, theme::regular(12.0), palette.muted, width);
        widgets::hline(ui, rect, rect.bottom() - 1.0, palette);
        if response.clicked() {
            self.act(Action::Milk(MilkAction::Show(preset.name.clone())));
        }
    }

    // ---- Settings ----------------------------------------------------------

    pub(super) fn milk_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        heading(ui, "MilkDrop", palette);
        let detail = "Look through them, keep the good ones and block the others";
        if step(ui, None, "Presets", detail, Some((Icon::Image, "Open")), palette) {
            self.act(Action::Open(Page::Milkdrop));
        }
        self.pack_steps(ui, palette);
        self.milk_toggles(ui, false, palette);
    }

    /// The choices; on the presets page all of them.
    fn milk_toggles(&mut self, ui: &mut Ui, all: bool, palette: &Palette) {
        let choices = self.milk.choices.clone();
        preferences::choice(ui, "Behind Vela", palette, |ui| {
            for backdrop in Backdrop::ALL {
                if widgets::chip(ui, backdrop.label(), choices.backdrop == backdrop, palette).clicked() {
                    self.act(Action::Milk(MilkAction::Backdrop(Some(backdrop))));
                }
            }
        });
        for (mut value, label, detail, action) in [
            (choices.window, "In a window of its own", "For a second screen, or full screen with F", MilkAction::Window),
            (choices.only_saved, "Only saved presets", "Otherwise any that is not blocked can come up", MilkAction::OnlySaved),
            (choices.hold, "Stay with one preset", "", MilkAction::Hold),
        ]
        .into_iter()
        .take(if all { 3 } else { 1 })
        {
            if widgets::toggle(ui, &mut value, label, detail, palette) {
                self.act(Action::Milk(action));
            }
        }
        for (label, detail, share) in [
            ("How much shows through", format!("{:.0}%", choices.strength * 100.0), (choices.strength - 0.05) / 0.65),
            ("Change every", format!("{} seconds", choices.seconds), (choices.seconds as f32 - 5.0) / 115.0),
        ] {
            let whole = label != "Change every";
            if (whole && choices.backdrop != Backdrop::Whole) || (!whole && !all) {
                continue;
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
            let y = rect.center().y;
            widgets::text(ui, pos2(rect.left(), y - 10.0), label, theme::medium(14.5), palette.text, rect.width() - 200.0);
            widgets::text(ui, pos2(rect.left(), y + 10.0), &detail, theme::regular(13.0), palette.muted, rect.width() - 200.0);
            let slider = Rect::from_center_size(pos2(rect.right() - 95.0, y), vec2(180.0, 22.0));
            if let Some(value) = widgets::level_slider(ui, slider, label, share, label, palette) {
                if label == "Change every" {
                    self.milk.choices.seconds = 5 + ((value * 23.0).round() as u32) * 5;
                } else {
                    self.milk.choices.strength = ((0.05 + value * 0.65) * 20.0).round() / 20.0;
                }
                self.save_milk();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MilkAction {
    Next,
    Previous,
    Show(String),
    /// Save or block a preset, or the current one; again undoes it.
    Save(Option<String>),
    Block(Option<String>),
    Hold,
    OnlySaved,
    /// Where to show it, or the next place.
    Backdrop(Option<Backdrop>),
    Window,
    OnTop,
    Download(&'static Pack),
    Folder,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape_and_stay_small_enough() {
        assert_eq!(fitting(vec2(1280.0, 720.0)), [1280, 720]);
        assert_eq!(fitting(vec2(3840.0, 2160.0)), [1600, 896]);
        assert_eq!(fitting(vec2(40.0, 30.0)), [160, 160]);
        // A pixel more or less does not remake the picture.
        assert_eq!(fitting(vec2(1281.0, 722.0)), fitting(vec2(1280.0, 720.0)));
    }
}
