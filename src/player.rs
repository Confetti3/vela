//! Audio output: two overlapping decks for crossfades, an equalizer, volume
//! levelling and a tap for the visualizers. The output device opens lazily,
//! so browsing works on machines without one.

use crate::eq::{EqSettings, Equalizer};
use anyhow::{Context, Result};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::decoder::DecoderError;
use rodio::source::SeekError;
use rodio::{ChannelCount, Decoder, OutputStream, OutputStreamBuilder, SampleRate, Sink, Source};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Mono samples kept for the visualizers.
const TAP: usize = 8192;
/// Frames between checks for changed settings.
const BLOCK: usize = 256;

/// State shared between the UI and every playing source.
struct Shared {
    eq: Mutex<EqSettings>,
    eq_version: AtomicU32,
    /// Only the newest deck feeds the visualizers.
    active: AtomicU64,
    tap: Mutex<VecDeque<f32>>,
    tap_rate: AtomicU32,
    device_lost: AtomicBool,
}

/// Per-deck controls. Floats are stored as bits.
struct Controls {
    gain: AtomicU32,
    /// Fade level the deck moves toward, 0 or 1.
    target: AtomicU32,
    fade_seconds: AtomicU32,
}

impl Controls {
    fn fade(&self, target: f32, time: Duration) {
        self.fade_seconds.store(time.as_secs_f32().to_bits(), Relaxed);
        self.target.store(target.to_bits(), Relaxed);
    }
}

struct Processor<S> {
    inner: S,
    id: u64,
    shared: Arc<Shared>,
    controls: Arc<Controls>,
    eq: Equalizer,
    eq_version: u32,
    channels: usize,
    channel: usize,
    frame: usize,
    level: f32,
    step: f32,
    target: f32,
    gain: f32,
    envelope: f32,
    mono: f32,
    block: Vec<f32>,
}

impl<S: Source<Item = f32>> Processor<S> {
    fn new(inner: S, id: u64, level: f32, shared: Arc<Shared>, controls: Arc<Controls>) -> Self {
        let channels = usize::from(inner.channels()).max(1);
        let gain = f32::from_bits(controls.gain.load(Relaxed));
        let mut processor = Self {
            eq: Equalizer::new(inner.sample_rate(), channels),
            inner,
            id,
            shared,
            controls,
            eq_version: u32::MAX,
            channels,
            channel: 0,
            frame: 0,
            level,
            step: 0.0,
            target: 1.0,
            gain,
            envelope: 0.0,
            mono: 0.0,
            block: Vec::with_capacity(BLOCK),
        };
        processor.refresh();
        processor
    }

    /// Pick up changed settings and hand a block to the visualizers. Uses
    /// `try_lock` throughout: the audio thread must never wait for the UI.
    fn refresh(&mut self) {
        let version = self.shared.eq_version.load(Relaxed);
        if version != self.eq_version
            && let Ok(settings) = self.shared.eq.try_lock()
        {
            self.eq.set(&settings);
            self.eq_version = version;
        }
        self.gain = f32::from_bits(self.controls.gain.load(Relaxed));
        self.target = f32::from_bits(self.controls.target.load(Relaxed));
        let seconds = f32::from_bits(self.controls.fade_seconds.load(Relaxed));
        self.step = 1.0 / (seconds.max(0.005) * self.inner.sample_rate() as f32);
        if self.shared.active.load(Relaxed) == self.id
            && let Ok(mut tap) = self.shared.tap.try_lock()
        {
            self.shared
                .tap_rate
                .store(self.inner.sample_rate(), Relaxed);
            tap.extend(self.block.iter().copied());
            let extra = tap.len().saturating_sub(TAP);
            tap.drain(..extra);
        }
        self.block.clear();
    }
}

impl<S: Source<Item = f32>> Iterator for Processor<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.channel == 0 {
            if self.frame == BLOCK {
                self.frame = 0;
                self.refresh();
            }
            self.frame += 1;
            if self.level < self.target {
                self.level = (self.level + self.step).min(self.target);
            } else if self.level > self.target {
                self.level = (self.level - self.step).max(self.target);
                if self.level <= 0.0 {
                    return None; // faded out: end this deck
                }
            }
            // Equal power, so a crossfade keeps a steady loudness.
            self.envelope = if self.level >= 1.0 {
                1.0
            } else {
                (self.level * std::f32::consts::FRAC_PI_2).sin()
            };
        }
        let sample = self.inner.next()?;
        let out = self.eq.process(sample * self.gain);
        self.mono += out;
        self.channel += 1;
        if self.channel == self.channels {
            self.channel = 0;
            self.block.push(self.mono / self.channels as f32);
            self.mono = 0.0;
        }
        Some(out * self.envelope)
    }
}

impl<S: Source<Item = f32>> Source for Processor<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(position)?;
        self.eq.reset();
        self.channel = 0;
        self.mono = 0.0;
        self.block.clear();
        Ok(())
    }
}

/// A file, or a song held in memory.
pub(crate) enum Input {
    File(std::fs::File),
    Held(std::io::Cursor<Arc<[u8]>>),
}

impl std::io::Read for Input {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(file) => file.read(buffer),
            Self::Held(bytes) => bytes.read(buffer),
        }
    }
}

impl std::io::Seek for Input {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(file) => file.seek(to),
            Self::Held(bytes) => bytes.seek(to),
        }
    }
}

pub(crate) fn open_decoder(path: &Path) -> Result<Decoder<Input>> {
    if let Some(bytes) = crate::tube::held(path) {
        let byte_len = bytes.len() as u64;
        return Decoder::builder()
            .with_data(Input::Held(std::io::Cursor::new(bytes)))
            .with_byte_len(byte_len)
            .with_seekable(true)
            .build()
            .context("could not decode the song from YouTube");
    }
    if !path.is_file() {
        anyhow::bail!("file not found: {}", path.display());
    }
    let file =
        std::fs::File::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let byte_len = file.metadata()?.len();
    // Symphonia needs the input length to enable random-access seeking.
    Decoder::builder()
        .with_data(Input::File(file))
        .with_byte_len(byte_len)
        .with_seekable(true)
        .build()
        .with_context(|| format!("could not decode {}", path.display()))
}

/// Seconds a file lasts, or 0 when it does not say. Opens no output device.
pub(crate) fn length(path: &Path) -> Result<u64> {
    Ok(open_decoder(path)?.total_duration().map_or(0, |time| time.as_secs().max(1)))
}

/// The file is there and holds no music Vela can read, as opposed to a drive
/// or an output that is gone.
pub(crate) fn unreadable(error: &anyhow::Error) -> bool {
    error.is::<DecoderError>()
}

struct Deck {
    sink: Sink,
    controls: Arc<Controls>,
    path: PathBuf,
    duration: Option<Duration>,
}

pub struct Player {
    // Declared before the stream so sinks drop first.
    deck: Option<Deck>,
    outgoing: Vec<Deck>,
    prepared: Option<(PathBuf, Decoder<Input>)>,
    stream: Option<OutputStream>,
    device: Option<String>,
    shared: Arc<Shared>,
    next_id: u64,
    volume: f32,
    last_error: Option<String>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            deck: None,
            outgoing: Vec::new(),
            prepared: None,
            stream: None,
            device: None,
            shared: Arc::new(Shared {
                eq: Mutex::default(),
                eq_version: AtomicU32::new(0),
                active: AtomicU64::new(0),
                tap: Mutex::default(),
                tap_rate: AtomicU32::new(44_100),
                device_lost: AtomicBool::new(false),
            }),
            next_id: 1,
            volume: 0.7,
            last_error: None,
        }
    }
}

impl Player {
    /// Names of the current output devices.
    pub fn devices() -> Vec<String> {
        rodio::cpal::default_host()
            .output_devices()
            .map(|devices| devices.filter_map(|device| device.name().ok()).collect())
            .unwrap_or_default()
    }

    fn open_stream(&self) -> Result<OutputStream> {
        let chosen = self.device.as_ref().and_then(|name| {
            rodio::cpal::default_host()
                .output_devices()
                .ok()?
                .find(|device| device.name().is_ok_and(|found| &found == name))
        });
        let builder = match chosen {
            Some(device) => OutputStreamBuilder::from_device(device),
            None => OutputStreamBuilder::from_default_device(),
        }
        .context("could not open the audio output")?;
        let shared = self.shared.clone();
        let mut stream = builder
            .with_error_callback(move |_| shared.device_lost.store(true, Relaxed))
            .open_stream_or_fallback()
            .context("could not open the audio output")?;
        stream.log_on_drop(false);
        Ok(stream)
    }

    /// Start a file. `gain` levels its loudness; `fade` overlaps it with
    /// whatever is playing now, and zero cuts straight over.
    pub fn play(&mut self, path: &Path, gain: f32, fade: Duration) -> Result<()> {
        let result = self.play_inner(path, gain, fade);
        self.last_error = result.as_ref().err().map(|error| format!("{error:#}"));
        result
    }

    fn play_inner(&mut self, path: &Path, gain: f32, fade: Duration) -> Result<()> {
        let decoder = match self.prepared.take() {
            Some((ready, decoder)) if ready == path => decoder,
            _ => open_decoder(path)?,
        };
        if self.stream.is_none() {
            self.stream = Some(self.open_stream()?);
        }
        let duration = decoder.total_duration();
        let id = self.next_id;
        self.next_id += 1;
        let overlap = !fade.is_zero() && self.is_playing();
        let controls = Arc::new(Controls {
            gain: AtomicU32::new(gain.to_bits()),
            target: AtomicU32::new(1.0f32.to_bits()),
            fade_seconds: AtomicU32::new(fade.as_secs_f32().to_bits()),
        });
        let source = Processor::new(
            decoder,
            id,
            if overlap { 0.0 } else { 1.0 },
            self.shared.clone(),
            controls.clone(),
        );
        // Everything that can fail has succeeded; only now touch the old deck.
        self.outgoing.clear();
        if let Some(old) = self.deck.take()
            && overlap
        {
            old.controls.fade(0.0, fade);
            self.outgoing.push(old);
        }
        self.shared.active.store(id, Relaxed);
        let stream = self.stream.as_ref().context("no audio output")?;
        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(self.amplitude());
        sink.append(source);
        self.deck = Some(Deck {
            sink,
            controls,
            path: path.to_path_buf(),
            duration,
        });
        Ok(())
    }

    /// Open the next file early so the change of track has no audible gap.
    pub fn prepare(&mut self, path: &Path) -> Result<()> {
        if self.prepared.as_ref().is_none_or(|(ready, _)| ready != path) {
            self.prepared = None;
            self.prepared = Some((path.to_path_buf(), open_decoder(path)?));
        }
        Ok(())
    }

    pub fn set_gain(&self, gain: f32) {
        if let Some(deck) = &self.deck {
            deck.controls.gain.store(gain.to_bits(), Relaxed);
        }
    }

    pub fn set_eq(&self, settings: &EqSettings) {
        if let Ok(mut eq) = self.shared.eq.lock() {
            *eq = settings.sanitized();
        }
        self.shared.eq_version.fetch_add(1, Relaxed);
    }

    /// Switch output, carrying on from the same place. None follows Windows.
    pub fn set_device(&mut self, device: Option<String>) {
        if self.device != device {
            self.device = device;
            self.reopen();
        }
    }

    /// Recover when the output device disappears. Returns true if it did.
    pub fn recover_device(&mut self) -> bool {
        let lost = self.shared.device_lost.swap(false, Relaxed);
        if lost {
            self.reopen();
        }
        lost
    }

    fn reopen(&mut self) {
        let resume = self.deck.as_ref().map(|deck| {
            (
                deck.path.clone(),
                f32::from_bits(deck.controls.gain.load(Relaxed)),
                deck.sink.get_pos(),
                deck.sink.is_paused(),
            )
        });
        self.stop();
        self.stream = None;
        self.shared.device_lost.store(false, Relaxed);
        if let Some((path, gain, position, paused)) = resume
            && self.play(&path, gain, Duration::ZERO).is_ok()
        {
            let _ = self.seek(position);
            if paused {
                self.pause();
            }
        }
    }

    pub fn pause(&mut self) {
        self.outgoing.clear();
        if let Some(deck) = &self.deck {
            deck.sink.pause();
        }
    }

    pub fn resume(&self) {
        if let Some(deck) = &self.deck {
            deck.sink.play();
        }
    }

    pub fn stop(&mut self) {
        self.outgoing.clear();
        self.deck = None;
        if let Ok(mut tap) = self.shared.tap.lock() {
            tap.clear();
        }
    }

    // Loudness is perceived roughly logarithmically; squaring the slider
    // position makes its lower half useful.
    fn amplitude(&self) -> f32 {
        self.volume * self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        for deck in self.deck.iter().chain(&self.outgoing) {
            deck.sink.set_volume(self.amplitude());
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn seek(&mut self, position: Duration) -> Result<()> {
        let result = (|| -> Result<()> {
            let deck = self.deck.as_ref().context("nothing is playing")?;
            if deck.sink.empty() {
                anyhow::bail!("playback has finished");
            }
            deck.sink
                .try_seek(position)
                .map_err(|error| anyhow::anyhow!("could not seek this audio file: {error:?}"))
        })();
        self.last_error = result.as_ref().err().map(|error| format!("{error:#}"));
        result
    }

    pub fn duration(&self) -> Option<Duration> {
        self.deck.as_ref()?.duration
    }

    pub fn position(&self) -> Duration {
        self.deck
            .as_ref()
            .map(|deck| deck.sink.get_pos())
            .unwrap_or_default()
    }

    pub fn is_paused(&self) -> bool {
        self.deck.as_ref().is_some_and(|deck| deck.sink.is_paused())
    }

    pub fn is_playing(&self) -> bool {
        self.deck
            .as_ref()
            .is_some_and(|deck| !deck.sink.empty() && !deck.sink.is_paused())
    }

    /// True only after an active track has ended.
    pub fn is_finished(&self) -> bool {
        self.deck.as_ref().is_some_and(|deck| deck.sink.empty())
    }

    /// A song is loaded, playing or not.
    pub fn is_loaded(&self) -> bool {
        self.deck.is_some()
    }

    /// Copy the newest samples for the visualizers and return their rate.
    pub fn samples(&self, out: &mut Vec<f32>) -> u32 {
        out.clear();
        if self.deck.is_some()
            && self.is_playing()
            && let Ok(tap) = self.shared.tap.lock()
        {
            out.extend(tap.iter());
        }
        self.shared.tap_rate.load(Relaxed)
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn clear_error(&mut self) {
        self.last_error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    fn processor(level: f32, frames: usize) -> (Processor<SamplesBuffer>, Arc<Controls>) {
        let controls = Arc::new(Controls {
            gain: AtomicU32::new(1.0f32.to_bits()),
            target: AtomicU32::new(1.0f32.to_bits()),
            fade_seconds: AtomicU32::new(0.1f32.to_bits()),
        });
        let shared = Player::default().shared;
        shared.active.store(7, Relaxed);
        let source = SamplesBuffer::new(2, 8000, vec![0.5; frames * 2]);
        (
            Processor::new(source, 7, level, shared, controls.clone()),
            controls,
        )
    }

    #[test]
    fn full_level_playback_is_untouched_and_feeds_the_visualizer() {
        let (mut processor, _) = processor(1.0, 2000);
        assert!(processor.by_ref().all(|sample| sample == 0.5));
        let tap = processor.shared.tap.lock().unwrap();
        assert!(tap.len() >= 1500 && tap.iter().all(|sample| *sample == 0.5));
    }

    #[test]
    fn fades_reach_full_level_and_fading_out_ends_the_deck() {
        let (processor, _) = processor(0.0, 2000);
        let samples: Vec<f32> = processor.collect();
        assert!(samples[0] < 0.01);
        assert!((samples[2 * 1000] - 0.5).abs() < 1e-3);

        let (mut processor, controls) = self::processor(1.0, 8000);
        controls.fade(0.0, Duration::from_millis(100));
        let count = processor.by_ref().count();
        assert!((1600..3000).contains(&count), "{count}");
    }

    #[test]
    fn gain_changes_reach_a_playing_deck() {
        let (mut processor, controls) = processor(1.0, 2000);
        controls.gain.store(0.5f32.to_bits(), Relaxed);
        assert_eq!(processor.by_ref().last(), Some(0.25));
    }
}
