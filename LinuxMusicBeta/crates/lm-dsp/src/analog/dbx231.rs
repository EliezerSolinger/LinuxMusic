//! The dbx 231 dual 31-band graphic equalizer (the 2-Series), by its manual and specifications: dbx published no
//! schematic, so its equations are the specifications' (as the 166XL's).
//!
//! Each channel: INPUT GAIN (-12 to +12 dB); the LOW CUT, a 50 Hz 12 dB/octave high-pass (the specifications'; the
//! manual's controls page says 40 Hz and 18 dB/octave, the specification table 50 and 12); the 31 constant-Q bands,
//! 1/3 octave apart on the ISO centres (20 Hz to 20 kHz), each a peaking filter a third of an octave wide between the
//! points 3 dB under its peak at any boost or cut of 6 dB or more (its Q from the gain: see [`q_for`]; under 6 dB the
//! Q of 6), +-6 or +-12 dB (RANGE); EQ BYPASS (the bands only: INPUT GAIN and
//! LOW CUT stay); the output stage's ceiling, +21 dBu. The bands run at twice the rate below 88.2 kHz (the 20 kHz band
//! keeps its shape under Nyquist).
//!
//! The meters: the OUTPUT LEVEL bar (-10, 0, +10, +18 dBu: the red one 3 dB under clipping) and CLIP (any internal
//! level 3 dB under clipping).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, log, pow, sin};
use crate::oversampling::{Downsampler, Upsampler};

/// The ISO third-octave centres the sliders are marked with
pub const BANDS: [f64; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0,
    1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];
/// The Q of the cookbook's peaking filter that puts the points 3 dB under the peak (or over the dip) a third of an
/// octave apart at @p gain dB: at x = w / w0 = 2^(1/6), |H|^2 = A^4 / 2 gives Q^2 = A^2 x^2 / ((1 - x^2)^2 (A^4 - 2));
/// held at its 6 dB value under 6 dB (where "3 dB under the peak" loses its meaning)
pub fn q_for(gain: f64) -> f64 {
    let a2 = pow(10.0, gain.abs().max(6.0) / 20.0);
    let v = pow(2.0, 1.0 / 3.0);
    let u = (1.0 - v) * (1.0 - v);
    (a2 * v / (u * (a2 * a2 - 2.0))).sqrt()
}
/// The output's ceiling (V peak: +21 dBu)
const CEILING: f64 = 12.3;
/// The LOW CUT's corner
pub const LOW_CUT: f64 = 50.0;

/// One channel's front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelSettings {
    pub gain_db: f64,
    pub low_cut: bool,
    pub bypass: bool,
    /// RANGE: +-12 dB (or +-6)
    pub wide: bool,
    /// The sliders, -1 (full cut) to 1 (full boost)
    pub bands: [f64; 31],
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self { gain_db: 0.0, low_cut: false, bypass: false, wide: true, bands: [0.0; 31] }
    }
}

/// A biquad (transposed direct form II)
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn set(&mut self, b: [f64; 3], a: [f64; 3]) {
        self.b = [b[0] / a[0], b[1] / a[0], b[2] / a[0]];
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A peaking filter of @p gain dB at @p f (the cookbook's, its bandwidth Q between the -3 dB points of the boost)
fn peaking(f: f64, gain: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let a = pow(10.0, gain / 40.0);
    let w = 2.0 * core::f64::consts::PI * f / rate;
    let alpha = sin(w) / (2.0 * q_for(gain));
    let c = cos(w);
    ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
}

fn high_pass(f: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let w = 2.0 * core::f64::consts::PI * f / rate;
    let alpha = sin(w) / (2.0 * core::f64::consts::FRAC_1_SQRT_2);
    let c = cos(w);
    ([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
}

/// The output stage: linear to near its ceiling, then flat
#[inline]
fn ceiling(v: f64) -> f64 {
    let r = v / CEILING;
    let r2 = r * r;
    let r8 = r2 * r2 * r2 * r2;
    v / exp(log(1.0 + r8) / 8.0)
}

#[derive(Debug)]
struct Channel {
    settings: ChannelSettings,
    gain: f64,
    low_cut: Biquad,
    bands: [Biquad; 31],
    /// The bands not flat (only those run)
    active: Vec<usize>,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// The output's peak (V), falling, and the CLIP LED's hold (samples)
    peak: f64,
    clip: u32,
}

/// A dbx 231 (its two channels; a mono insert uses the first)
#[derive(Debug)]
pub struct Dbx231 {
    rate: f64,
    oversampled: bool,
    channels: Vec<Channel>,
    fall: f64,
}

impl Dbx231 {
    /// @p channels of the unit (1 or 2). Allocates: never on the audio thread
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let oversampled = sample_rate < 88_200.0;
        let r = sample_rate as f32;
        let channels = (0..channels.clamp(1, 2))
            .map(|_| Channel {
                settings: ChannelSettings { gain_db: f64::NAN, ..Default::default() },
                gain: 1.0,
                low_cut: Biquad::default(),
                bands: [Biquad::default(); 31],
                active: Vec::with_capacity(31),
                up: Upsampler::new(r),
                down: Downsampler::new(r),
                peak: 0.0,
                clip: 0,
            })
            .collect();
        let mut u = Self { rate: sample_rate, oversampled, channels, fall: exp(-1.0 / (0.3 * sample_rate)) };
        for c in 0..u.channels.len() {
            u.set(c, &ChannelSettings::default());
        }
        u
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    /// Channel @p c's controls (coefficients only for what changed: no allocation)
    pub fn set(&mut self, c: usize, s: &ChannelSettings) {
        let band_rate = if self.oversampled { 2.0 * self.rate } else { self.rate };
        let rate = self.rate;
        let Some(ch) = self.channels.get_mut(c) else { return };
        if ch.settings == *s {
            return;
        }
        ch.gain = pow(10.0, s.gain_db.clamp(-12.0, 12.0) / 20.0);
        if ch.settings.gain_db.is_nan() {
            let (b, a) = high_pass(LOW_CUT, rate);
            ch.low_cut.set(b, a);
        }
        if ch.settings.low_cut != s.low_cut {
            ch.low_cut.z = [0.0; 2];
        }
        let range = if s.wide { 12.0 } else { 6.0 };
        ch.active.clear();
        for (i, band) in ch.bands.iter_mut().enumerate() {
            let gain = s.bands[i].clamp(-1.0, 1.0) * range;
            let old = ch.settings.bands[i].clamp(-1.0, 1.0) * if ch.settings.wide { 12.0 } else { 6.0 };
            if gain != old || ch.settings.gain_db.is_nan() {
                let (b, a) = peaking(BANDS[i], gain, band_rate);
                band.set(b, a);
            }
            if gain != 0.0 {
                ch.active.push(i);
            } else {
                // (a band coming back starts from rest)
                band.z = [0.0; 2];
            }
        }
        ch.settings = *s;
    }

    pub fn reset(&mut self) {
        for ch in &mut self.channels {
            ch.low_cut.z = [0.0; 2];
            ch.bands.iter_mut().for_each(|b| b.z = [0.0; 2]);
            ch.up.reset();
            ch.down.reset();
            ch.peak = 0.0;
            ch.clip = 0;
        }
    }

    /// Channel @p c's output peak (dBu, as a sine's rms) for the bar, and CLIP
    pub fn meter(&self, c: usize) -> (f64, bool) {
        let ch = &self.channels[c.min(self.channels.len() - 1)];
        (20.0 * crate::math::log10((ch.peak / core::f64::consts::SQRT_2 / 0.7746).max(1e-9)), ch.clip > 0)
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let volts = f64::from(VOLTS_PER_UNIT);
        let warn = CEILING * pow(10.0, -3.0 / 20.0);
        let hold = (0.1 * self.rate) as u32;
        for (ch, x) in self.channels.iter_mut().zip(frame.iter_mut()) {
            let mut v = ch.gain * f64::from(*x) * volts;
            let mut hot = v.abs() > warn;
            if ch.settings.low_cut {
                v = ch.low_cut.run(v);
            }
            if !ch.settings.bypass && !ch.active.is_empty() {
                if self.oversampled {
                    let mut buffer = [0.0f32; 8];
                    ch.up.process(&mut buffer, v as f32);
                    for s in buffer.iter_mut().take(2) {
                        let mut y = f64::from(*s);
                        for &i in &ch.active {
                            y = ch.bands[i].run(y);
                        }
                        *s = y as f32;
                    }
                    v = f64::from(ch.down.process(&mut buffer));
                } else {
                    for &i in &ch.active {
                        v = ch.bands[i].run(v);
                    }
                }
            }
            hot |= v.abs() > warn;
            let y = ceiling(v);
            ch.peak = (ch.peak * self.fall).max(y.abs());
            ch.clip = if hot { hold } else { ch.clip.saturating_sub(1) };
            *x = (y / volts) as f32;
        }
    }
}
