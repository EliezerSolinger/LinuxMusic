//! The Electro-Harmonix Deluxe Memory Man (the 1970s' MN3005 version), by equations: no schematic of it is trusted
//! (the one that circulates is disputed; MadBean's Tourbus, a faithful clone, documents its parts and its working),
//! so its blocks from their chips' datasheets and what is documented of the pedal.
//!
//! - LEVEL: the input amplifier's gain (-10 to +20 dB, unity at a third of the travel: Tourbus's calibration point),
//!   its op-amp's swing on the pedal's 24 V supply (about 10 V peak) clipping softly, the OVERLOAD LED lit near it.
//! - The NE570 compander around the delay: a 2:1 compressor before, a 1:2 expander after, each gain from its
//!   rectifier's average of the signal (the datasheet: 10 k inside with its external capacitor, 2.2 uF: 22 ms).
//! - The delay: two MN3005 in series (8192 stages: a sample leaves after 4096 clock periods), by a bucket model: the
//!   signal sampled at the clock's own instants and held between them, so that the low clocks of the long delays
//!   alias and image as the pedal's do; the delay from 30 to 550 ms (DELAY; Tourbus: "to approximately 550 ms"),
//!   anti-alias and reconstruction low-passes either side (fourth order at 3.5 kHz: an estimate).
//! - The clock's LFO: chorus (slow, 0.6 Hz) or vibrato (fast, 6 Hz), its depth the CHORUS-VIBRATO knob (to 12 % of
//!   the clock: estimates).
//! - FEEDBACK from the expander back to the compressor, to the runaway at its top; BLEND between the direct and the
//!   echo.
//!
//! The bucket chain runs at twice the rate (its clock reaches 136 kHz at 30 ms).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak.

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, pow, sin, tanh};
use crate::oversampling::{Downsampler, Upsampler};

/// The delay's range (s)
pub const DELAY: (f64, f64) = (0.030, 0.550);
/// The clock periods a sample spends in the chain
pub const PERIODS: usize = 4096;
/// The input amplifier's swing (V peak)
const SWING: f64 = 10.0;
/// The compander's rectifier time constant (s) and reference (V, average of the rectified signal)
const RECTIFIER: f64 = 0.022;
const REFERENCE: f64 = 0.5;
/// The BBD's own swing (V peak at its input)
const BBD_SWING: f64 = 3.0;
/// The filters around the chain (Hz)
const BAND: f64 = 3500.0;
/// The LFO's rates (Hz) and the most it moves the clock
pub const CHORUS_HZ: f64 = 0.6;
pub const VIBRATO_HZ: f64 = 6.0;
const DEPTH: f64 = 0.12;

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemoryManSettings {
    /// LEVEL, BLEND, FEEDBACK, DELAY, CHORUS-VIBRATO: 0 to 1
    pub level: f64,
    pub blend: f64,
    pub feedback: f64,
    pub delay: f64,
    pub depth: f64,
    /// The CHORUS-VIBRATO switch: vibrato (fast) or chorus
    pub vibrato: bool,
    /// The footswitch: the effect in
    pub engaged: bool,
}

impl Default for MemoryManSettings {
    fn default() -> Self {
        Self { level: 1.0 / 3.0, blend: 0.5, feedback: 0.3, delay: 0.4, depth: 0.0, vibrato: false, engaged: true }
    }
}

/// The delay (s) at DELAY's @p x (the clock's period linear in the pot)
pub fn delay_at(x: f64) -> f64 {
    DELAY.0 + (DELAY.1 - DELAY.0) * x.clamp(0.0, 1.0)
}

/// A Butterworth low-pass, fourth order (two cookbook sections)
#[derive(Clone, Copy, Debug, Default)]
struct LowPass4 {
    b: [[f64; 3]; 2],
    a: [[f64; 2]; 2],
    z: [[f64; 2]; 2],
}

impl LowPass4 {
    fn new(f: f64, rate: f64) -> Self {
        let mut s = Self::default();
        for (k, q) in [0.5412, 1.3066].into_iter().enumerate() {
            let w = 2.0 * core::f64::consts::PI * f / rate;
            let alpha = sin(w) / (2.0 * q);
            let c = cos(w);
            let a0 = 1.0 + alpha;
            s.b[k] = [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0];
            s.a[k] = [-2.0 * c / a0, (1.0 - alpha) / a0];
        }
        s
    }

    #[inline]
    fn run(&mut self, mut x: f64) -> f64 {
        for k in 0..2 {
            let y = self.b[k][0] * x + self.z[k][0];
            self.z[k][0] = self.b[k][1] * x - self.a[k][0] * y + self.z[k][1];
            self.z[k][1] = self.b[k][2] * x - self.a[k][1] * y;
            x = y;
        }
        x
    }
}

/// A Deluxe Memory Man (mono, as the pedal)
#[derive(Debug)]
pub struct MemoryMan {
    rate: f64,
    settings: MemoryManSettings,
    /// The buckets (one per clock period of the chain), where the next is written, the clock's phase (periods), the
    /// input's last value (for the clock's instants between samples) and the chain's output, held
    buckets: Vec<f64>,
    at: usize,
    phase: f64,
    last: f64,
    held: f64,
    pre: LowPass4,
    post: LowPass4,
    compressor: f64,
    expander: f64,
    feedback: f64,
    lfo: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// The input amplifier's peak since the LED last read it (V)
    peak: f64,
    /// The input amplifier's gain for the LEVEL it was computed at, and the rectifiers' step per sample
    gain: (f64, f64),
    step: f64,
}

impl MemoryMan {
    /// Allocates: never on the audio thread
    pub fn new(sample_rate: f64) -> Self {
        let fast = 2.0 * sample_rate;
        Self {
            rate: sample_rate,
            settings: MemoryManSettings::default(),
            buckets: vec![0.0; PERIODS],
            at: 0,
            phase: 0.0,
            last: 0.0,
            held: 0.0,
            pre: LowPass4::new(BAND, fast),
            post: LowPass4::new(BAND, fast),
            compressor: REFERENCE,
            expander: REFERENCE,
            feedback: 0.0,
            lfo: 0.0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            peak: 0.0,
            gain: (f64::NAN, 0.0),
            step: 1.0 - exp(-1.0 / (RECTIFIER * sample_rate)),
        }
    }

    pub fn set(&mut self, s: &MemoryManSettings) {
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.buckets.iter_mut().for_each(|v| *v = 0.0);
        self.pre = LowPass4::new(BAND, 2.0 * self.rate);
        self.post = LowPass4::new(BAND, 2.0 * self.rate);
        self.compressor = REFERENCE;
        self.expander = REFERENCE;
        self.feedback = 0.0;
        self.held = 0.0;
        self.last = 0.0;
        self.up.reset();
        self.down.reset();
    }

    /// The OVERLOAD LED since the last call
    pub fn take_overload(&mut self) -> bool {
        std::mem::take(&mut self.peak) > 0.8 * SWING
    }

    /// The chain at twice the rate: one sample in (V, the compressed signal), the expander's output
    #[inline]
    fn chain(&mut self, x: f64, clock: f64) -> f64 {
        let fast = 2.0 * self.rate;
        let x = self.pre.run(x);
        let x = BBD_SWING * tanh(x / BBD_SWING);
        // The clock's instants within this sample: at each the chain moves a bucket on (the oldest comes out and is
        // held), the signal at that instant (between the last sample and this one) going in
        let step = clock / fast;
        let before = self.phase;
        self.phase += step;
        let mut m = before.floor() + 1.0;
        while m <= self.phase {
            let t = (m - before) / step;
            self.held = self.buckets[self.at];
            self.buckets[self.at] = self.last + t * (x - self.last);
            self.at = if self.at + 1 == PERIODS { 0 } else { self.at + 1 };
            m += 1.0;
        }
        if self.phase > 1e6 {
            self.phase -= 1e6;
        }
        self.last = x;
        self.post.run(self.held)
    }

    /// One sample, in place
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let s = self.settings;
        let volts = f64::from(VOLTS_PER_UNIT);
        let input = f64::from(*x) * volts;
        if !s.engaged {
            return;
        }
        // LEVEL: the input amplifier
        let level = s.level.clamp(0.0, 1.0);
        if level != self.gain.0 {
            self.gain = (level, pow(10.0, (-10.0 + 30.0 * level) / 20.0));
        }
        let gain = self.gain.1;
        let amp = SWING * tanh(gain * input / SWING);
        self.peak = self.peak.max(amp.abs());
        // The clock: DELAY's, moved by the LFO (a triangle)
        let rate_hz = if s.vibrato { VIBRATO_HZ } else { CHORUS_HZ };
        self.lfo = (self.lfo + rate_hz / self.rate).fract();
        let tri = 4.0 * (self.lfo - 0.5).abs() - 1.0;
        let clock = PERIODS as f64 / delay_at(s.delay) * (1.0 + DEPTH * s.depth.clamp(0.0, 1.0) * tri);
        // The compressor (2:1: its gain the root of the reference over its rectifier's average), the chain at twice
        // the rate, the expander (1:2: its gain its rectifier's average over the reference)
        let k = self.step;
        let into = amp + self.feedback;
        self.compressor += k * (into.abs() - self.compressor);
        let compressed = into * (REFERENCE / self.compressor.max(1e-4)).sqrt();
        let mut buffer = [0.0f32; 8];
        self.up.process(&mut buffer, compressed as f32);
        for v in buffer.iter_mut().take(2) {
            *v = self.chain(f64::from(*v), clock) as f32;
        }
        let delayed = f64::from(self.down.process(&mut buffer));
        self.expander += k * (delayed.abs() - self.expander);
        let echo = delayed * self.expander.max(0.0) / REFERENCE;
        self.feedback = 1.25 * s.feedback.clamp(0.0, 1.0) * echo;
        let b = s.blend.clamp(0.0, 1.0);
        let y = (1.0 - b) * amp + b * echo;
        *x = (y / volts) as f32;
    }
}
