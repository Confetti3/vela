//! Background track analysis: a waveform overview for the seek bar and a
//! loudness estimate for volume levelling. Results are cached on disk.

use crate::player::open_decoder;
use rodio::Source;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

pub const BUCKETS: usize = 480;
const MAGIC: &[u8; 4] = b"VLA1";
/// Loudness every track is moved toward when levelling is on.
const TARGET_DB: f32 = -14.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Bar heights, 0..=255, scaled so the loudest is 255.
    pub waveform: Vec<u8>,
    pub loudness_db: f32,
    pub peak: f32,
}

impl Analysis {
    /// Gain that moves the track to the target without clipping its peaks.
    pub fn gain(&self) -> f32 {
        let wanted = 10f32.powf((TARGET_DB - self.loudness_db) / 20.0);
        wanted.min(1.0 / self.peak.max(0.05)).clamp(0.05, 4.0)
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.loudness_db.to_le_bytes());
        out.extend(self.peak.to_le_bytes());
        out.extend(&self.waveform);
        out
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let body = bytes.strip_prefix(MAGIC)?;
        if body.len() != 8 + BUCKETS {
            return None;
        }
        let float = |at: usize| f32::from_le_bytes(body[at..at + 4].try_into().unwrap());
        let (loudness_db, peak) = (float(0), float(4));
        (loudness_db.is_finite() && peak.is_finite()).then(|| Self {
            waveform: body[8..].to_vec(),
            loudness_db,
            peak,
        })
    }
}

/// Measure decoded audio. Pure, so tests need no files.
fn measure(samples: impl Iterator<Item = f32>, channels: usize, rate: u32) -> Option<Analysis> {
    let channels = channels.max(1);
    let fine = 512 * channels;
    let gate = (rate as usize * channels * 2 / 5).max(1); // 400 ms
    let (mut levels, mut blocks) = (Vec::new(), Vec::new());
    let (mut fine_sum, mut fine_n, mut gate_sum, mut gate_n) = (0.0f64, 0, 0.0f64, 0);
    let mut peak = 0.0f32;
    for sample in samples {
        let square = f64::from(sample) * f64::from(sample);
        peak = peak.max(sample.abs());
        fine_sum += square;
        gate_sum += square;
        fine_n += 1;
        gate_n += 1;
        if fine_n == fine {
            levels.push((fine_sum / fine as f64).sqrt() as f32);
            (fine_sum, fine_n) = (0.0, 0);
        }
        if gate_n == gate {
            blocks.push(gate_sum / gate as f64);
            (gate_sum, gate_n) = (0.0, 0);
        }
    }
    if fine_n > 0 {
        levels.push((fine_sum / fine_n as f64).sqrt() as f32);
    }
    if gate_n > 0 && blocks.is_empty() {
        blocks.push(gate_sum / gate_n as f64);
    }
    if levels.is_empty() {
        return None;
    }
    // Gated like EBU R128, so long quiet passages do not skew the level.
    let mean = |floor: f64| {
        let kept: Vec<f64> = blocks.iter().copied().filter(|b| *b > floor).collect();
        (!kept.is_empty()).then(|| kept.iter().sum::<f64>() / kept.len() as f64)
    };
    let loudness_db = mean(1e-7)
        .and_then(|first| mean((first * 0.1).max(1e-7)))
        .map_or(TARGET_DB, |power| (10.0 * power.log10()) as f32);
    let bars: Vec<f32> = (0..BUCKETS)
        .map(|bucket| {
            let from = bucket * levels.len() / BUCKETS;
            let to = ((bucket + 1) * levels.len() / BUCKETS).max(from + 1);
            let slice = &levels[from..to.min(levels.len())];
            slice.iter().sum::<f32>() / slice.len().max(1) as f32
        })
        .collect();
    let top = bars.iter().copied().fold(1e-6, f32::max);
    Some(Analysis {
        waveform: bars
            .iter()
            .map(|bar| ((bar / top).powf(0.8) * 255.0) as u8)
            .collect(),
        loudness_db,
        peak,
    })
}

fn analyse(path: &Path) -> Option<Analysis> {
    let decoder = open_decoder(path).ok()?;
    let (channels, rate) = (usize::from(decoder.channels()), decoder.sample_rate());
    measure(decoder, channels, rate)
}

/// Cache name from the file's identity, so a replaced file is measured again.
fn cache_file(folder: &Path, path: &Path) -> Option<PathBuf> {
    let meta = path.metadata().ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let name = path.to_string_lossy();
    let tail = [meta.len().to_le_bytes(), modified.to_le_bytes()].concat();
    for byte in name.bytes().chain(tail) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    Some(folder.join(format!("{hash:016x}.vla")))
}

type Job = (usize, PathBuf);
/// Songs to measure, and whether to stop.
type Jobs = (Mutex<(Vec<Job>, bool)>, Condvar);

pub struct Analyses {
    folder: PathBuf,
    done: HashMap<usize, Option<Arc<Analysis>>>,
    jobs: Arc<Jobs>,
    results: Receiver<(usize, Option<Analysis>)>,
    sender: Sender<(usize, Option<Analysis>)>,
    asked: std::collections::HashSet<usize>,
    started: bool,
}

impl Analyses {
    pub fn new(folder: PathBuf) -> Self {
        let (sender, results) = channel();
        Self {
            folder,
            done: HashMap::new(),
            jobs: Arc::default(),
            results,
            sender,
            asked: Default::default(),
            started: false,
        }
    }

    pub fn get(&self, track: usize) -> Option<&Arc<Analysis>> {
        self.done.get(&track)?.as_ref()
    }

    /// Measure songs again when they are next asked for: they may sound
    /// different where they come from now.
    pub fn renew(&mut self) {
        self.asked.clear();
    }

    /// Queue a track. The newest request runs first.
    pub fn request(&mut self, track: usize, path: &Path, ctx: &egui::Context) {
        if !self.asked.insert(track) {
            return;
        }
        if !std::mem::replace(&mut self.started, true) {
            let (jobs, sender) = (self.jobs.clone(), self.sender.clone());
            let (folder, ctx) = (self.folder.clone(), ctx.clone());
            std::thread::spawn(move || worker(&jobs, &sender, &folder, &ctx));
        }
        self.jobs.0.lock().unwrap().0.push((track, path.to_owned()));
        self.jobs.1.notify_one();
    }

    /// Collect results; true when something new arrived.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((track, analysis)) = self.results.try_recv() {
            self.done.insert(track, analysis.map(Arc::new));
            any = true;
        }
        any
    }
}

impl Drop for Analyses {
    fn drop(&mut self) {
        if let Ok(mut jobs) = self.jobs.0.lock() {
            jobs.1 = true;
        }
        self.jobs.1.notify_all();
    }
}

fn worker(
    jobs: &Jobs,
    sender: &Sender<(usize, Option<Analysis>)>,
    folder: &Path,
    ctx: &egui::Context,
) {
    loop {
        let (track, path) = {
            let mut guard = jobs.0.lock().unwrap();
            loop {
                if guard.1 {
                    return;
                }
                if let Some(job) = guard.0.pop() {
                    break job;
                }
                guard = jobs.1.wait(guard).unwrap();
            }
        };
        let cache = cache_file(folder, &path);
        let cached = cache
            .as_ref()
            .and_then(|file| Analysis::decode(&std::fs::read(file).ok()?));
        let analysis = cached.or_else(|| {
            let fresh = analyse(&path)?;
            if let Some(file) = &cache {
                let _ = std::fs::create_dir_all(folder);
                let _ = std::fs::write(file, fresh.encode());
            }
            Some(fresh)
        });
        if sender.send((track, analysis)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(level: f32, seconds: usize) -> impl Iterator<Item = f32> {
        (0..seconds * 8000).map(move |n| (n as f32 * 0.7).sin() * level)
    }

    #[test]
    fn levelling_moves_quiet_and_loud_tracks_together_without_clipping() {
        let loud = measure(tone(0.9, 4), 1, 8000).unwrap();
        let quiet = measure(tone(0.2, 4), 1, 8000).unwrap();
        assert!(loud.gain() < 1.0 && quiet.gain() > 1.0);
        let level = |a: &Analysis| a.loudness_db + 20.0 * a.gain().log10();
        assert!((level(&loud) - level(&quiet)).abs() < 0.1);
        for analysis in [&loud, &quiet] {
            assert!(analysis.peak * analysis.gain() <= 1.0001);
        }
    }

    #[test]
    fn silence_and_a_long_quiet_passage_do_not_skew_the_level() {
        let silent = measure(std::iter::repeat_n(0.0, 8000), 1, 8000).unwrap();
        assert!(silent.gain().is_finite());
        let plain = measure(tone(0.5, 4), 1, 8000).unwrap();
        let padded = measure(tone(0.5, 4).chain(tone(0.001, 8)), 1, 8000).unwrap();
        assert!((plain.loudness_db - padded.loudness_db).abs() < 0.5);
        assert!(measure(std::iter::empty(), 2, 44100).is_none());
    }

    #[test]
    fn waveform_follows_the_song_and_survives_the_cache() {
        let analysis = measure(tone(0.1, 5).chain(tone(0.8, 5)), 1, 8000).unwrap();
        assert_eq!(analysis.waveform.len(), BUCKETS);
        assert!(analysis.waveform[60] < 80 && analysis.waveform[420] > 230);
        assert_eq!(Analysis::decode(&analysis.encode()), Some(analysis));
        assert_eq!(Analysis::decode(b"VLA1short"), None);
    }
}
