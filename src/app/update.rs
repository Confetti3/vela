//! Tells of a new version of Vela and puts it in place.

use super::*;
use crate::icons::Icon;
use crate::update::{self, Ready, Update};
use crate::widgets::Cell;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};

const HOUR: Duration = Duration::from_secs(60 * 60);

enum News {
    Looked(Result<Option<Update>>),
    /// Megabytes downloaded so far.
    Size(u64),
    Fetched(Result<Ready>),
}

#[derive(Default)]
enum State {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    Looking,
    Newest,
    Found(Update),
    Fetching(u64),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Updates {
    state: State,
    looked: Option<Instant>,
    news: Option<Receiver<News>>,
}

impl Updates {
    fn start(&mut self, state: State, ctx: &egui::Context, work: impl FnOnce(&Sender<News>) -> News + Send + 'static) {
        let (sender, news) = channel();
        (self.state, self.news) = (state, Some(news));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let last = work(&sender);
            let _ = sender.send(last);
            ctx.request_repaint();
        });
    }

    fn look(&mut self, ctx: &egui::Context) {
        self.looked = Some(Instant::now());
        self.start(State::Looking, ctx, |_| News::Looked(update::look()));
    }
}

impl VelaApp {
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        let updates = &mut self.updates;
        let Some(news) = &updates.news else {
            // Sooner when it did not work, which is mostly for want of a network.
            let wait = if matches!(updates.state, State::Failed(_)) { HOUR } else { HOUR * 24 };
            let due = updates.looked.is_none_or(|at| at.elapsed() > wait);
            if self.settings.updates && due && self.screenshot.is_none() && !matches!(updates.state, State::Found(_)) {
                updates.look(ctx);
            }
            return;
        };
        let Some(news) = news.try_iter().last() else { return };
        if !matches!(news, News::Size(_)) {
            updates.news = None;
        }
        updates.state = match news {
            News::Size(size) => State::Fetching(size),
            News::Looked(Ok(Some(update))) => State::Found(update),
            News::Looked(Ok(None)) => State::Newest,
            News::Looked(Err(error)) => State::Failed(format!("{error:#}")),
            News::Fetched(ready) => return self.replace(ready, ctx),
        };
        if update::on_trial() {
            self.take_update(ctx);
        }
    }

    /// Everything is saved first, since the new version reads it.
    fn replace(&mut self, ready: Result<Ready>, ctx: &egui::Context) {
        self.finish_listening();
        self.save_now();
        match ready.and_then(Ready::go) {
            Ok(()) => self.quit(ctx),
            Err(error) => {
                let problem = format!("Could not update: {error:#}");
                self.toast(problem.clone());
                self.updates.state = State::Failed(problem);
            }
        }
    }

    fn take_update(&mut self, ctx: &egui::Context) {
        let State::Found(update) = &self.updates.state else { return };
        if !update.by_itself() {
            self.act(Action::Link(update::PAGE.into()));
            return;
        }
        let (update, folder, awake) = (update.clone(), self.paths.updates(), ctx.clone());
        self.updates.start(State::Fetching(0), ctx, move |news| {
            let tell = |size| {
                let _ = news.send(News::Size(size));
                awake.request_repaint();
            };
            News::Fetched(update.fetch(&folder, &AtomicBool::new(false), &tell))
        });
    }

    /// In the bar at the top, only when there is something to get. Returns
    /// where the room left of it ends.
    pub(super) fn draw_update_cell(&mut self, ui: &Ui, bar: Rect, right: f32, palette: &Palette) -> f32 {
        let (text, label) = match &self.updates.state {
            State::Found(update) if update.by_itself() => {
                ("Update".to_owned(), format!("Get Vela {} and restart", update.version))
            }
            State::Found(update) => ("Update".to_owned(), format!("Vela {} is out. Opens the download page", update.version)),
            State::Fetching(size) => (format!("{size} MB"), "Downloading the new version. Vela restarts when it is here".to_owned()),
            _ => return right,
        };
        let button = Cell::new(&label).icon(Icon::Download).text(&text).filled(true);
        let rect = Rect::from_min_max(pos2(right - button.width(ui) - 12.0, bar.top()), pos2(right, bar.bottom() - 1.0));
        if button.show(ui, rect, "update", palette).clicked() {
            self.take_update(ui.ctx());
        }
        rect.left()
    }

    pub(super) fn update_settings(&mut self, ui: &mut Ui, palette: &Palette) {
        preferences::heading(ui, "Updates", palette);
        let ours = concat!("You have Vela ", env!("CARGO_PKG_VERSION"), ".");
        let (line, button) = match &self.updates.state {
            State::Unknown => (ours.to_owned(), Some("Look for a new version")),
            State::Looking => (format!("{ours} Looking for a new one"), None),
            State::Newest => (format!("{ours} That is the newest."), Some("Look again")),
            State::Found(update) => {
                let button = if update.by_itself() { "Update and restart" } else { "Open the download page" };
                (format!("{ours} {} is out.", update.version), Some(button))
            }
            State::Fetching(size) => (format!("Downloading the new version: {size} MB"), None),
            State::Failed(problem) => (format!("{ours} {problem}."), Some("Look again")),
        };
        ui.label(egui::RichText::new(line).color(palette.secondary));
        ui.add_space(10.0);
        if let Some(button) = button
            && widgets::button(ui, Some(Icon::Download), button, false, palette).clicked()
        {
            match self.updates.state {
                State::Found(_) => self.take_update(ui.ctx()),
                _ => self.updates.look(ui.ctx()),
            }
        }
        let mut on = self.settings.updates;
        let detail = "Asks GitHub once a day. Nothing is installed until you say so";
        if widgets::toggle(ui, &mut on, "Look for new versions", detail, palette) {
            self.settings.updates = on;
            self.persist();
        }
    }
}
