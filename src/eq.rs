//! Ten-band graphic equalizer for interleaved f32 audio.

pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const MAX_GAIN_DB: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EqSettings {
    pub enabled: bool,
    pub preamp_db: f32,
    pub bands: [f32; 10],
}

impl Default for EqSettings {
    fn default() -> Self {
        EqSettings { enabled: false, preamp_db: 0.0, bands: [0.0; 10] }
    }
}

impl EqSettings {
    /// Replace non-finite values with 0.0 and clamp gains to +-MAX_GAIN_DB.
    pub fn sanitized(self) -> Self {
        let fix = |x: f32| -> f32 {
            if x.is_finite() {
                x.clamp(-MAX_GAIN_DB, MAX_GAIN_DB)
            } else {
                0.0
            }
        };
        EqSettings {
            enabled: self.enabled,
            preamp_db: fix(self.preamp_db),
            bands: self.bands.map(fix),
        }
    }
}

pub struct Preset {
    pub name: &'static str,
    pub bands: [f32; 10],
}

pub const PRESETS: &[Preset] = &[
    Preset { name: "Flat", bands: [0.0; 10] },
    Preset { name: "Bass boost", bands: [7.0, 6.0, 4.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Preset { name: "Bass cut", bands: [-6.0, -5.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    Preset { name: "Treble boost", bands: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 7.0] },
    Preset { name: "Vocal", bands: [-3.0, -2.0, 0.0, 3.0, 5.0, 4.0, 2.0, 0.0, -1.0, -3.0] },
    Preset { name: "Rock", bands: [5.0, 4.0, 1.0, 0.0, -1.0, 1.0, 3.0, 4.0, 5.0, 4.0] },
    Preset { name: "Electronic", bands: [6.0, 5.0, 1.0, 2.0, 0.0, -1.0, 2.0, 4.0, 5.0, 6.0] },
    Preset { name: "Hip-hop", bands: [7.0, 6.0, 3.0, 1.0, 0.0, 2.0, 0.0, -1.0, 1.0, 0.0] },
    Preset { name: "Jazz", bands: [3.0, 2.0, 0.0, 2.0, -1.0, -1.0, 1.0, 2.0, 3.0, 2.0] },
    Preset { name: "Classical", bands: [2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 3.0, 3.0] },
    Preset { name: "Late night", bands: [4.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, -2.0, -4.0, -6.0] },
    Preset { name: "Small speakers", bands: [-4.0, -3.0, -1.0, 0.0, 2.0, 4.0, 5.0, 3.0, 1.0, -2.0] },
];

const Q: f64 = 1.41;
/// Above this fraction of the sample rate a band is meaningless and skipped.
const NYQUIST_FRAC: f32 = 0.45;
/// Bands with gain magnitude below this (dB) are skipped.
const MIN_GAIN_DB: f32 = 0.01;

/// One peaking biquad in transposed direct form II, f64 state.
#[derive(Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    /// RBJ cookbook peaking filter coefficients for gain_db at freq_hz.
    fn new(freq_hz: f64, gain_db: f64, sample_rate: f64) -> Self {
        let a = 10f64.powf(gain_db / 20.0).sqrt();
        let w0 = 2.0 * std::f64::consts::PI * freq_hz / sample_rate;
        let (sw, cw) = w0.sin_cos();
        let alpha = sw / (2.0 * Q);
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cw;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: (-2.0 * cw) / a0,
            a2: (1.0 - alpha / a) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

struct ChannelState {
    bands: [Biquad; 10],
    /// Which bands to run for this channel (same for all channels).
    active: [bool; 10],
    preamp: f64,
}

pub struct Equalizer {
    sample_rate: u32,
    channels: usize,
    settings: EqSettings,
    ch: Vec<ChannelState>,
    next_channel: usize,
}

impl Equalizer {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        Equalizer {
            sample_rate,
            channels,
            settings: EqSettings::default(),
            ch: (0..channels).map(|_| ChannelState { bands: Default::default(), active: [false; 10], preamp: 1.0 }).collect(),
            next_channel: 0,
        }
    }

    /// Recompute coefficients from a sanitized copy, keeping filter state.
    pub fn set(&mut self, settings: &EqSettings) {
        self.settings = settings.sanitized();
        let s = &self.settings;
        let sr = self.sample_rate as f64;
        for ch in &mut self.ch {
            ch.preamp = if s.enabled { 10f64.powf(s.preamp_db as f64 / 20.0) } else { 1.0 };
            for i in 0..10 {
                let freq = BANDS[i];
                let gain = s.bands[i];
                let active = s.enabled && (freq < NYQUIST_FRAC * self.sample_rate as f32) && gain.abs() >= MIN_GAIN_DB;
                ch.active[i] = active;
                if active {
                    ch.bands[i] = Biquad::new(freq as f64, gain as f64, sr);
                }
            }
        }
    }

    pub fn reset(&mut self) {
        for c in &mut self.ch {
            for b in c.bands.iter_mut() {
                b.reset();
            }
        }
        self.next_channel = 0;
    }

    /// Process the next interleaved sample, tracking the channel internally.
    pub fn process(&mut self, sample: f32) -> f32 {
        if !self.settings.enabled {
            // Advance the channel counter even when disabled so process()
            // stays aligned with the interleaved stream.
            self.next_channel = (self.next_channel + 1) % self.channels;
            return sample;
        }
        let ci = self.next_channel;
        self.next_channel = (ci + 1) % self.channels;
        let c = &mut self.ch[ci];
        let mut x = sample as f64 * c.preamp;
        for i in 0..10 {
            if c.active[i] {
                x = c.bands[i].process(x);
                if !x.is_finite() {
                    for b in c.bands.iter_mut() {
                        b.reset();
                    }
                    return 0.0;
                }
            }
        }
        soft_limit(x) as f32
    }
}

/// Soft limiter: linear up to 0.9, tanh-saturating above, never exceeds 1.0.
fn soft_limit(x: f64) -> f64 {
    let t = 0.9f64;
    let ax = x.abs();
    if ax <= t {
        x
    } else {
        x.signum() * (t + 0.1 * ((ax - t) / 0.1).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48000;

    fn sine(rms_amp: f32, freq: f32, i: usize) -> f32 {
        (2.0 * std::f32::consts::PI * freq * i as f32 / SR as f32).sin() * rms_amp
    }

    fn rms(samples: &[f32]) -> f32 {
        let sum: f64 = samples.iter().map(|s| *s as f64 * *s as f64).sum();
        (sum / samples.len() as f64).sqrt() as f32
    }

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn disabled_is_bit_exact_passthrough() {
        let mut eq = Equalizer::new(SR, 2);
        eq.set(&EqSettings { enabled: false, preamp_db: 6.0, bands: [8.0; 10] });
        for i in 0..1000 {
            let s = sine(0.5, 440.0, i);
            assert_eq!(eq.process(s), s);
        }
    }

    #[test]
    fn enabled_zero_gains_passes_signal() {
        let mut eq = Equalizer::new(SR, 1);
        eq.set(&EqSettings::default().with_enabled());
        for i in 0..20000 {
            let s = sine(0.5, 440.0, i);
            let out = eq.process(s);
            assert!((out - s).abs() < 1e-6, "sample {i}: {out} vs {s}");
        }
    }

    impl EqSettings {
        fn with_enabled(self) -> Self {
            EqSettings { enabled: true, ..self }
        }
    }

    #[test]
    fn peak_boost_raises_only_near_target_freq() {
        let mut settings = EqSettings::default().with_enabled();
        settings.bands[5] = 6.0; // 1000 Hz

        // 0.1-amplitude 1 kHz sine should gain ~6 dB.
        let mut eq = Equalizer::new(SR, 1);
        eq.set(&settings);
        let out: Vec<f32> = (0..48000).map(|i| eq.process(sine(0.1, 1000.0, i))).collect();
        let base = db(0.1 / 2.0f32.sqrt()); // expected RMS of a 0.1-amplitude sine
        let gain = db(rms(&out[4800..])) - base;
        assert!((gain - 6.0).abs() < 0.3, "1 kHz gain {gain} dB, expected 6");

        // 60 Hz sine should be essentially untouched.
        let mut eq2 = Equalizer::new(SR, 1);
        eq2.set(&settings);
        let out2: Vec<f32> = (0..48000).map(|i| eq2.process(sine(0.1, 60.0, i))).collect();
        let base60 = db(0.1 / 2.0f32.sqrt());
        assert!((db(rms(&out2[4800..])) - base60).abs() < 0.3, "60 Hz changed too much");
    }

    #[test]
    fn stereo_channels_are_independent() {
        let mut settings = EqSettings::default().with_enabled();
        settings.bands[5] = 6.0;
        let mut eq = Equalizer::new(SR, 2);
        eq.set(&settings);
        for i in 0..20000 {
            let left = sine(0.5, 440.0, i);
            eq.process(left); // left channel
            let right = eq.process(0.0); // right channel is silent
            assert_eq!(right, 0.0);
        }
    }

    #[test]
    fn limiter_keeps_output_below_one() {
        let mut settings = EqSettings::default().with_enabled();
        settings.preamp_db = 12.0;
        settings.bands = [12.0; 10];
        let mut eq = Equalizer::new(SR, 1);
        eq.set(&settings);
        for i in 0..48000 {
            let out = eq.process(sine(1.0, 440.0, i));
            assert!(out.abs() <= 1.0, "sample {i}: {out}");
        }
    }

    #[test]
    fn sanitized_and_presets() {
        let s = EqSettings {
            enabled: true,
            preamp_db: f32::NAN,
            bands: [99.0, -99.0, f32::INFINITY, f32::NEG_INFINITY, 5.0, 0.0, 0.0, 0.0, 0.0, -5.0],
        }
        .sanitized();
        assert_eq!(s.preamp_db, 0.0);
        assert_eq!(s.bands[0], MAX_GAIN_DB);
        assert_eq!(s.bands[1], -MAX_GAIN_DB);
        assert_eq!(s.bands[2], 0.0);
        assert_eq!(s.bands[3], 0.0);
        assert_eq!(s.bands[4], 5.0);
        assert_eq!(s.bands[9], -5.0);

        assert!(PRESETS.len() >= 12);
        for p in PRESETS {
            for g in p.bands {
                assert!(g.abs() <= 8.0, "preset {} gain {} out of range", p.name, g);
            }
        }
    }

    #[test]
    fn high_band_skipped_below_nyquist_stays_finite() {
        let mut settings = EqSettings::default().with_enabled();
        settings.bands[9] = 12.0; // 16 kHz >= 0.45 * 22050, so it is skipped
        let mut eq = Equalizer::new(22050, 1);
        eq.set(&settings);
        for i in 0..20000 {
            let out = eq.process(sine(0.9, 15000.0, i));
            assert!(out.is_finite() && out.abs() <= 1.0);
        }
    }
}