//! FFT spectrum bars for the visualizer.

pub const FFT_SIZE: usize = 2048;

const TAU: f32 = std::f32::consts::TAU;
const NORM: f32 = FFT_SIZE as f32 / 4.0;
const DB_LO: f32 = -66.0;
const DB_HI: f32 = -6.0;

pub struct Analyzer {
    window: Vec<f32>,
    tw_re: Vec<f32>,
    tw_im: Vec<f32>,
    rev: Vec<u32>,
    frame: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    bars: Vec<f32>,
    peaks: Vec<f32>,
    /// Where each bar has been lately, how far it swings around that, and how
    /// much it stands out just now.
    usual: Vec<f32>,
    swing: Vec<f32>,
    lively: Vec<f32>,
    // Bin edges per bar and the count of bars whose centre is below 160 Hz,
    // refreshed on every update since they depend on the sample rate.
    edges: Vec<(f32, f32)>,
    bass_count: usize,
}

impl Analyzer {
    pub fn new(bars: usize) -> Self {
        let bars = bars.max(1);
        let mut a = Analyzer {
            window: vec![0.0; FFT_SIZE],
            tw_re: vec![0.0; FFT_SIZE / 2],
            tw_im: vec![0.0; FFT_SIZE / 2],
            rev: vec![0; FFT_SIZE],
            frame: vec![0.0; FFT_SIZE],
            re: vec![0.0; FFT_SIZE],
            im: vec![0.0; FFT_SIZE],
            bars: vec![0.0; bars],
            peaks: vec![0.0; bars],
            usual: vec![0.0; bars],
            swing: vec![0.1; bars],
            lively: vec![0.0; bars],
            edges: vec![(0.0, 0.0); bars],
            bass_count: 0,
        };
        for n in 0..FFT_SIZE {
            a.window[n] = 0.5 - 0.5 * (TAU * n as f32 / FFT_SIZE as f32).cos();
        }
        for j in 0..FFT_SIZE / 2 {
            let ang = TAU * j as f32 / FFT_SIZE as f32;
            a.tw_re[j] = ang.cos();
            a.tw_im[j] = -ang.sin();
        }
        let bits = FFT_SIZE.trailing_zeros();
        for i in 0..FFT_SIZE {
            a.rev[i] = (i.reverse_bits() >> (usize::BITS - bits)) as u32;
        }
        a
    }

    /// `mono` holds the newest samples, oldest first. Uses the last FFT_SIZE;
    /// shorter input is zero-padded at the FRONT. `dt` is seconds since the
    /// previous call. Returns bar heights in 0.0..=1.0, low frequencies first.
    pub fn update(&mut self, mono: &[f32], sample_rate: u32, dt: f32) -> &[f32] {
        let sr = if sample_rate == 0 { 44100 } else { sample_rate } as f32;
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let n = mono.len().min(FFT_SIZE);
        let pad = FFT_SIZE - n;
        self.frame
            .iter_mut()
            .enumerate()
            .for_each(|(i, slot)| *slot = if i >= pad { mono[mono.len() - n + i - pad] } else { 0.0 });

        // Copy into the complex buffer and apply the window.
        for i in 0..FFT_SIZE {
            let x = self.frame[i];
            self.re[i] = if x.is_finite() { x * self.window[i] } else { 0.0 };
            self.im[i] = 0.0;
        }
        self.fft();

        let half = FFT_SIZE / 2;
        let mut mags = [0.0f32; FFT_SIZE / 2];
        for k in 0..half {
            let re = self.re[k];
            let im = self.im[k];
            mags[k] = (re * re + im * im).sqrt() / NORM;
        }

        // Log-spaced bar ranges, top capped below Nyquist.
        let lo = 40.0f32;
        let hi = (16000.0f32).min(0.48 * sr).max(lo);
        let ratio = hi / lo;
        let nb = self.bars.len();
        self.bass_count = 0;
        let up = 1.0 - (-30.0f32 * dt).exp();
        let down = 1.0 - (-9.0f32 * dt).exp();
        let fall = (-0.45 * dt).exp();
        let settle = 1.0 - (-0.9 * dt).exp();

        for i in 0..nb {
            let f_lo = lo * ratio.powf(i as f32 / nb as f32);
            let f_hi = lo * ratio.powf((i + 1) as f32 / nb as f32);
            self.edges[i] = (f_lo, f_hi);
            if ((f_lo + f_hi) * 0.5) < 160.0 {
                self.bass_count += 1;
            }

            // Max magnitude over the bins inside the range; interpolate at
            // the centre frequency when no whole bin falls inside it.
            let bin_f = sr / FFT_SIZE as f32;
            let mut mag = 0.0f32;
            let mut any = false;
            let k0 = ((f_lo / bin_f).floor() as usize).min(half - 1);
            let k1 = ((f_hi / bin_f).ceil() as usize).min(half - 1);
            for k in k0..=k1 {
                let f = k as f32 * bin_f;
                if f >= f_lo && f <= f_hi {
                    any = true;
                    if mags[k] > mag {
                        mag = mags[k];
                    }
                }
            }
            if !any {
                let fc = (f_lo + f_hi) * 0.5 / bin_f;
                let k = (fc as usize).min(half - 2);
                let t = fc - k as f32;
                mag = mags[k] * (1.0 - t) + mags[k + 1] * t;
            }

            // dB with a spectral tilt, never below -9 dB, mapped to 0..1.
            let fmid = (f_lo + f_hi) * 0.5;
            let tilt = (3.0 * (fmid / 1000.0).log2()).max(-9.0);
            let db = 20.0 * mag.max(1.0e-10).log10() + tilt;
            let target = ((db - DB_LO) / (DB_HI - DB_LO)).clamp(0.0, 1.0);

            // Asymmetric smoothing; peaks follow instantly upward and fall at
            // 0.45 per second, but never drop below the bar itself.
            let cur = self.bars[i];
            let next = if target > cur { cur + (target - cur) * up } else { cur + (target - cur) * down };
            self.bars[i] = next.clamp(0.0, 1.0);
            let now = self.bars[i];
            self.usual[i] += (now - self.usual[i]) * settle;
            let away = now - self.usual[i];
            self.swing[i] += (away.abs() - self.swing[i]) * settle * 0.5;
            // Measured by its own swing, so a calm song moves the sea as well.
            self.lively[i] = (now * 0.15 + away.max(0.0) / (self.swing[i] + 0.025) * 0.36).clamp(0.0, 1.0);
            self.peaks[i] = (self.peaks[i] * fall).max(self.bars[i]).clamp(0.0, 1.0);
        }

        &self.bars
    }

    pub fn bars(&self) -> &[f32] {
        &self.bars
    }

    /// The same bars with what is steady taken down and what changes brought
    /// out. Loud music keeps every bar high, and only the changes show a beat.
    pub fn lively(&self) -> &[f32] {
        &self.lively
    }

    /// Slowly falling peak marker per bar, always >= the bar.
    pub fn peaks(&self) -> &[f32] {
        &self.peaks
    }

    /// Overall low-end energy 0.0..=1.0: mean of the bars whose centre
    /// frequency is below 160 Hz (or bar 0 if there are none).
    pub fn bass(&self) -> f32 {
        let count = self.bass_count.max(1);
        self.bars[..count].iter().sum::<f32>() / count as f32
    }

    // In-place iterative radix-2 FFT with precomputed twiddles and bit
    // reversal; callers pass the windowed signal in `re` and zeros in `im`.
    fn fft(&mut self) {
        for i in 0..FFT_SIZE {
            let j = self.rev[i] as usize;
            if j > i {
                self.re.swap(i, j);
                self.im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= FFT_SIZE {
            let half = len / 2;
            let step = FFT_SIZE / len;
            for base in (0..FFT_SIZE).step_by(len) {
                let mut idx = 0;
                for j in 0..half {
                    let a = base + j;
                    let b = a + half;
                    let wr = self.tw_re[idx];
                    let wi = self.tw_im[idx];
                    let tr = self.re[b] * wr - self.im[b] * wi;
                    let ti = self.re[b] * wi + self.im[b] * wr;
                    self.re[b] = self.re[a] - tr;
                    self.im[b] = self.im[a] - ti;
                    self.re[a] += tr;
                    self.im[a] += ti;
                    idx += step;
                }
            }
            len *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update_many<'a>(a: &'a mut Analyzer, mono: &[f32], sr: u32, dt: f32, times: usize) -> &'a [f32] {
        for _ in 0..times {
            a.update(mono, sr, dt);
        }
        a.bars()
    }

    #[test]
    fn silence_gives_zeros() {
        let mut a = Analyzer::new(48);
        for _ in 0..6 {
            let bars = a.update(&[0.0; FFT_SIZE], 44100, 0.05);
            assert!(bars.iter().all(|&v| v == 0.0));
        }
    }

    #[test]
    fn one_khz_tone_lights_its_own_bar() {
        let mut a = Analyzer::new(48);
        let mono: Vec<f32> = (0..FFT_SIZE)
            .map(|n| (TAU * 1000.0 * n as f32 / 44100.0).sin())
            .collect();
        let bars: Vec<f32> = update_many(&mut a, &mono, 44100, 0.05, 20).to_vec();
        let loudest = bars
            .iter()
            .enumerate()
            .max_by(|(_, x), (_, y)| x.partial_cmp(y).unwrap())
            .unwrap()
            .0;
        let (lo, hi) = a.edges[loudest];
        assert!(lo <= 1000.0 && 1000.0 <= hi, "loudest bar {} = {}..{} Hz", loudest, lo, hi);
        assert!(bars[loudest] > 0.8, "loudest bar = {}", bars[loudest]);
    }

    #[test]
    fn bass_beats_high_tone() {
        let mk = |f: f32| -> Vec<f32> {
            (0..FFT_SIZE).map(|n| (TAU * f * n as f32 / 44100.0).sin()).collect()
        };
        let mut low = Analyzer::new(48);
        update_many(&mut low, &mk(60.0), 44100, 0.05, 20);
        let mut high = Analyzer::new(48);
        update_many(&mut high, &mk(8000.0), 44100, 0.05, 20);
        assert!(low.bass() - high.bass() >= 0.2, "low {} high {}", low.bass(), high.bass());
    }

    #[test]
    fn bars_decay_and_peaks_stay_above() {
        let mut a = Analyzer::new(48);
        let mono: Vec<f32> = (0..FFT_SIZE)
            .map(|n| (TAU * 1000.0 * n as f32 / 44100.0).sin())
            .collect();
        for _ in 0..20 {
            a.update(&mono, 44100, 0.05);
        }
        let loud: Vec<f32> = a.bars().to_vec();
        let quiet = [0.0; FFT_SIZE];
        let mut prev_max = f32::MAX;
        for _ in 0..200 {
            let bars = a.update(&quiet, 44100, 0.05);
            let max = bars.iter().cloned().fold(f32::MIN, f32::max);
            assert!(max <= prev_max, "bars did not decay: {} -> {}", prev_max, max);
            prev_max = max;
            let cur: Vec<f32> = bars.to_vec();
            let pk: Vec<f32> = a.peaks().to_vec();
            assert!(cur.iter().zip(&pk).all(|(b, p)| p >= b));
        }
        let now: Vec<f32> = a.bars().to_vec();
        assert!(now.iter().zip(&loud).any(|(b, l)| *b < l - 1.0e-4), "bars never decayed");
    }

    #[test]
    fn odd_inputs_do_not_panic() {
        let mut a = Analyzer::new(48);
        // Empty input.
        let bars = a.update(&[], 44100, 0.05);
        assert_eq!(bars.len(), 48);
        // Very short input with a NaN in it.
        let bars = a.update(&[f32::NAN, 1.0, f32::INFINITY], 0, f32::NAN);
        assert!(bars.iter().all(|v| (0.0..=1.0).contains(v)));
        // Negative and huge dt.
        let bars = a.update(&[1.0; 3], 44100, -1.0);
        assert!(bars.iter().all(|v| (0.0..=1.0).contains(v)));
        let bars = a.update(&[1.0; FFT_SIZE + 10], 44100, 5.0);
        assert!(bars.iter().all(|v| (0.0..=1.0).contains(v)));
        // Extreme sample rate.
        let bars = a.update(&[1.0; FFT_SIZE], 1, 0.05);
        assert!(bars.iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(a.peaks().iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(a.bass().is_finite() && a.bass() >= 0.0 && a.bass() <= 1.0);
    }

    #[test]
    fn impulse_is_flat() {
        let mut a = Analyzer::new(8);
        let mut frame = [0.0f32; FFT_SIZE];
        frame[1024] = 1.0;
        for i in 0..FFT_SIZE {
            let x = frame[i];
            a.re[i] = x * a.window[i];
            a.im[i] = 0.0;
        }
        a.fft();
        let mut mags = [0.0f32; FFT_SIZE / 2];
        for k in 0..FFT_SIZE / 2 {
            mags[k] = (a.re[k] * a.re[k] + a.im[k] * a.im[k]).sqrt() / NORM;
        }
        let peak = mags.iter().cloned().fold(f32::MIN, f32::max);
        assert!(mags.iter().all(|&m| (m - peak).abs() < 1.0e-4), "impulse mags not flat");
    }
}