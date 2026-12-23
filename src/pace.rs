//! How long frames take, for finding what makes Vela slow. Off unless
//! `VELA_FRAMES` is set; then a line goes to stderr every two seconds.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub struct Meter {
    since: Option<Instant>,
    /// Milliseconds of building each frame, and of all its work.
    built: Vec<f32>,
    whole: Vec<f32>,
    /// Who asked for the frames, and how often.
    causes: HashMap<String, usize>,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            since: std::env::var_os("VELA_FRAMES").map(|_| Instant::now()),
            built: Vec::new(),
            whole: Vec::new(),
            causes: HashMap::new(),
        }
    }
}

impl Meter {
    /// `whole` is what eframe measured for the frame before.
    pub fn frame(&mut self, ctx: &egui::Context, built: Duration, whole: Option<f32>) {
        let Some(since) = self.since else { return };
        for cause in ctx.repaint_causes() {
            *self.causes.entry(cause.to_string()).or_default() += 1;
        }
        self.built.push(built.as_secs_f32() * 1000.0);
        self.whole.extend(whole.map(|seconds| seconds * 1000.0));
        let elapsed = since.elapsed().as_secs_f32();
        if elapsed < 2.0 {
            return;
        }
        let rate = self.built.len() as f32 / elapsed;
        eprintln!("Vela frames: {rate:.1}/s, build {}, whole {}", spread(&mut self.built), spread(&mut self.whole));
        let mut causes: Vec<_> = self.causes.drain().collect();
        causes.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        for (cause, count) in causes.iter().take(4) {
            eprintln!("Vela frames asked for by {cause}: {count}");
        }
        self.built.clear();
        self.whole.clear();
        self.since = Some(Instant::now());
    }
}

/// Middle, 95th percentile and worst.
fn spread(times: &mut [f32]) -> String {
    times.sort_by(f32::total_cmp);
    let at = |part: f32| times.get(((times.len() as f32 - 1.0) * part) as usize).copied().unwrap_or(0.0);
    format!("{:.1}/{:.1}/{:.1} ms", at(0.5), at(0.95), at(1.0))
}
