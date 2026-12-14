//! The amp-to-player acoustic feedback, built inside the instrument (docs/baixo-lm-study-feedback-plugin.md, Topic A;
//! docs/baixo-lm-plan.md, user answer 2): the instrument's own output goes through a small amp + speaker + air path and
//! comes back as a force on the sounding strings. There is no engine loop: the caller ticks it once per sample with the
//! instrument's output and adds each returned force to its string's force input (as the playing noises do).
//!
//! The path, in order:
//!
//! 1. a fractional delay of `distance / 343 m/s` (linear interpolation between the two samples around the point);
//! 2. a 2nd-order high-pass (the amp and speaker's low cut, 60 Hz by default; 0 bypasses it);
//! 3. a 2nd-order low-pass (the speaker's high cut, 3 kHz by default; 0 bypasses it);
//! 4. a soft limiter `L * tanh(x / L)` with ceiling `L`;
//! 5. the force of string `i`: `G * c_i * y`, where `G` is the mode's loop gain and `c_i` in `[0, 1]` the string's
//!    coupling to the air (its position and area; set by the caller).
//!
//! The mode's loop gain is `Off` 0 (exactly zero force, no work, no state), `Gentle` 0.3 (at most about 3 dB of extra
//! sustain at a locked partial, `1 / (1 - 0.3)`), and `Strong` 0.9 (the loop may be unstable in the linear sense where
//! the string's gain is high, but the limiter bounds every force: `|force_i| <= G * c_i * L` for any input, and the
//! loop has no state of its own, so it decays once the string is damped).
//!
//! No allocation after [`StageFeedback::new`]; deterministic.

use crate::numeric::flush64;
use crate::rate::SampleRate;
use core::f64::consts::{FRAC_1_SQRT_2, TAU};
use libm::{cos, sin, tanh};

/// Most strings a force can be returned to.
pub const MAX_STRINGS: usize = 6;
/// Speed of sound in air, m/s.
pub const SPEED_OF_SOUND: f32 = 343.0;
/// The longest air distance the delay line can hold, m (the buffer is sized for it at `new`).
pub const MAX_DISTANCE_M: f32 = 10.0;
/// Shortest air distance accepted, m (shorter values are clamped to it).
pub const MIN_DISTANCE_M: f32 = 0.05;
/// Loop gain of the `Gentle` mode.
pub const GENTLE_LOOP_GAIN: f32 = 0.3;
/// Loop gain of the `Strong` mode.
pub const STRONG_LOOP_GAIN: f32 = 0.9;

/// The user-facing choice: off, soft (gentle), strong (the schema's keys; the UI translates them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FeedbackMode {
    /// Exactly zero force.
    #[default]
    Off,
    /// Loop gain 0.3: a little extra sustain, at most about 3 dB at a locked partial.
    Gentle,
    /// Loop gain 0.9 with the limiter: may bloom into a harmonic, always bounded and decaying.
    Strong,
}

impl FeedbackMode {
    /// The constant loop gain of the mode (before the string's coupling).
    pub fn loop_gain(self) -> f32 {
        match self {
            FeedbackMode::Off => 0.0,
            FeedbackMode::Gentle => GENTLE_LOOP_GAIN,
            FeedbackMode::Strong => STRONG_LOOP_GAIN,
        }
    }

    /// Map the schema key (`off`, `soft`, `strong`, case and surrounding spaces ignored) to a mode. The words the
    /// user reads are the UI's translation of these keys.
    pub fn from_choice(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "off" => Some(FeedbackMode::Off),
            "soft" => Some(FeedbackMode::Gentle),
            "strong" => Some(FeedbackMode::Strong),
            _ => None,
        }
    }
}

/// Constant parameters of the path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageFeedbackParams {
    /// Off, Gentle or Strong.
    pub mode: FeedbackMode,
    /// Distance from the amp (the speaker) to the instrument, metres. Clamped to `MIN_DISTANCE_M..=MAX_DISTANCE_M`.
    pub distance_m: f32,
    /// High-pass corner (amp and speaker low cut), Hz. Zero or below bypasses it.
    pub high_pass_hz: f32,
    /// Low-pass corner (speaker high cut), Hz. Zero or below, or at or above 0.45 times the rate, bypasses it.
    pub low_pass_hz: f32,
    /// Soft limiter ceiling `L` (the loop signal's scale). Must be positive; non-positive values are raised to 1e-6.
    pub ceiling: f32,
    /// Air-to-string coupling of each string, `0..=1` (values outside are clamped). Strings beyond the caller's count
    /// are ignored.
    pub coupling: [f32; MAX_STRINGS],
}

impl Default for StageFeedbackParams {
    /// Off, 1.5 m, a bass cab's 60 Hz to 3 kHz band, limiter ceiling 1, every string fully coupled.
    fn default() -> Self {
        Self {
            mode: FeedbackMode::Off,
            distance_m: 1.5,
            high_pass_hz: 60.0,
            low_pass_hz: 3000.0,
            ceiling: 1.0,
            coupling: [1.0; MAX_STRINGS],
        }
    }
}

/// A 2nd-order section in transposed direct form II, `H(z) = (b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2)`.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    on: bool,
    b: [f64; 3],
    a: [f64; 2],
    z1: f64,
    z2: f64,
}

impl Biquad {
    const BYPASS: Biquad = Biquad { on: false, b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z1: 0.0, z2: 0.0 };

    /// Butterworth (Q = 1/sqrt 2) high-pass (RBJ cookbook) at `fc` Hz for a rate of `fs` Hz.
    fn high_pass(fc: f64, fs: f64) -> Self {
        let w = TAU * fc / fs;
        let (c, s) = (cos(w), sin(w));
        let alpha = s * FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        Self {
            on: true,
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Butterworth (Q = 1/sqrt 2) low-pass (RBJ cookbook) at `fc` Hz for a rate of `fs` Hz.
    fn low_pass(fc: f64, fs: f64) -> Self {
        let w = TAU * fc / fs;
        let (c, s) = (cos(w), sin(w));
        let alpha = s * FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        Self {
            on: true,
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        if !self.on {
            return x;
        }
        let y = self.b[0] * x + self.z1;
        self.z1 = flush64(self.b[1] * x - self.a[0] * y + self.z2);
        self.z2 = flush64(self.b[2] * x - self.a[1] * y);
        y
    }

    /// The complex response at angular frequency `w` (radians per sample), as (re, im).
    fn response(&self, w: f64) -> (f64, f64) {
        if !self.on {
            return (1.0, 0.0);
        }
        let (c1, s1) = (cos(w), -sin(w));
        let (c2, s2) = (cos(2.0 * w), -sin(2.0 * w));
        let nr = self.b[0] + self.b[1] * c1 + self.b[2] * c2;
        let ni = self.b[1] * s1 + self.b[2] * s2;
        let dr = 1.0 + self.a[0] * c1 + self.a[1] * c2;
        let di = self.a[0] * s1 + self.a[1] * s2;
        let d2 = dr * dr + di * di;
        ((nr * dr + ni * di) / d2, (ni * dr - nr * di) / d2)
    }
}

/// The acoustic feedback path. One instance per instrument; tick it once per sample.
#[derive(Debug)]
pub struct StageFeedback {
    mode: FeedbackMode,
    fs: f64,
    /// History of the instrument's output, sized for the longest distance at the rate given to `new`.
    ring: Vec<f64>,
    /// Samples ticked since the start (the write index, unbounded).
    n: u64,
    /// Whole samples of the delay, and the fraction beyond them: delay = `int_delay + frac`.
    int_delay: usize,
    frac: f64,
    distance_m: f32,
    hp: Biquad,
    lp: Biquad,
    ceiling: f64,
    coupling: [f32; MAX_STRINGS],
}

impl StageFeedback {
    /// Build the path for the rate (allocates the delay line; nothing else allocates afterwards).
    pub fn new(p: &StageFeedbackParams, rate: SampleRate) -> Self {
        let len = (f64::from(MAX_DISTANCE_M) * rate.hz_f64() / f64::from(SPEED_OF_SOUND)).ceil() as usize + 4;
        let mut s = Self {
            mode: FeedbackMode::Off,
            fs: rate.hz_f64(),
            ring: vec![0.0; len],
            n: 0,
            int_delay: 0,
            frac: 0.0,
            distance_m: 0.0,
            hp: Biquad::BYPASS,
            lp: Biquad::BYPASS,
            ceiling: 1.0,
            coupling: [0.0; MAX_STRINGS],
        };
        s.retune(p, rate);
        s
    }

    /// New parameters (allocation-free). The rate must be the one given to `new`; a higher rate is clamped to the
    /// buffer, so a distance that needs more history than the buffer holds is shortened to it.
    pub fn retune(&mut self, p: &StageFeedbackParams, rate: SampleRate) {
        if p.mode != self.mode {
            if self.mode == FeedbackMode::Off {
                // Leaving Off: the history starts empty, so the first echo is the first sound, not stale air.
                self.reset();
            }
            self.mode = p.mode;
        }
        self.fs = rate.hz_f64();
        self.set_distance(p.distance_m);
        let nyq = 0.5 * self.fs;
        self.hp = if p.high_pass_hz > 0.0 {
            Biquad::high_pass(f64::from(p.high_pass_hz).min(0.45 * self.fs), self.fs)
        } else {
            Biquad::BYPASS
        };
        self.lp = if p.low_pass_hz > 0.0 && f64::from(p.low_pass_hz) < 0.9 * nyq {
            Biquad::low_pass(f64::from(p.low_pass_hz), self.fs)
        } else {
            Biquad::BYPASS
        };
        self.ceiling = f64::from(p.ceiling).max(1e-6);
        for (c, &v) in self.coupling.iter_mut().zip(p.coupling.iter()) {
            *c = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        }
    }

    fn set_distance(&mut self, distance_m: f32) {
        let d = if distance_m.is_finite() { distance_m.clamp(MIN_DISTANCE_M, MAX_DISTANCE_M) } else { 1.5 };
        self.distance_m = d;
        let samples = f64::from(d) * self.fs / f64::from(SPEED_OF_SOUND);
        let max_int = self.ring.len() - 3;
        let int = samples.floor() as usize;
        if int > max_int {
            self.int_delay = max_int;
            self.frac = 0.0;
        } else {
            self.int_delay = int;
            self.frac = samples - int as f64;
        }
    }

    /// Clear the history and the filter states (the mode and parameters are kept).
    pub fn reset(&mut self) {
        self.ring.iter_mut().for_each(|v| *v = 0.0);
        self.n = 0;
        self.hp.z1 = 0.0;
        self.hp.z2 = 0.0;
        self.lp.z1 = 0.0;
        self.lp.z2 = 0.0;
    }

    /// Switch the mode. Leaving `Off` starts from an empty history (see `retune`).
    pub fn set_mode(&mut self, mode: FeedbackMode) {
        if mode == self.mode {
            return;
        }
        if self.mode == FeedbackMode::Off {
            self.reset();
        }
        self.mode = mode;
    }

    /// The current mode.
    pub fn mode(&self) -> FeedbackMode {
        self.mode
    }

    /// The air distance in use, metres (after clamping).
    pub fn distance_m(&self) -> f32 {
        self.distance_m
    }

    /// The delay in samples: `distance / 343 * rate` (exact in real arithmetic; the fraction is linear interpolation).
    pub fn delay_samples(&self) -> f32 {
        (self.int_delay as f64 + self.frac) as f32
    }

    /// The largest force any string can receive: `loop gain of Strong * L * max coupling`. Off has no force at all.
    pub fn force_ceiling(&self) -> f32 {
        let c = self.coupling.iter().fold(0.0f32, |m, &v| m.max(v));
        STRONG_LOOP_GAIN * self.ceiling as f32 * c
    }

    /// The complex response of the linear part of the path (delay, high-pass, low-pass) at `hz`, as (re, im). The
    /// limiter is not included (it is unity for small signals). Used to place a feedback lock in phase, and as the
    /// build-time check of a loop gain.
    pub fn path_response(&self, hz: f32) -> (f32, f32) {
        let w = TAU * f64::from(hz) / self.fs;
        // delay: y[n] = (1 - F) x[n - I] + F x[n - I - 1], so H = e^{-jwI} ((1 - F) + F e^{-jw})
        let ang = -w * self.int_delay as f64;
        let (ci, si) = (cos(ang), sin(ang));
        let (er, ei) = (cos(w), -sin(w));
        let (fr, fi) = ((1.0 - self.frac) + self.frac * er, self.frac * ei);
        let (mut re, mut im) = (ci * fr - si * fi, ci * fi + si * fr);
        for (br, bi) in [self.hp.response(w), self.lp.response(w)] {
            let (r2, i2) = (re * br - im * bi, re * bi + im * br);
            re = r2;
            im = i2;
        }
        (re as f32, im as f32)
    }

    /// One sample: the instrument's output in, one force per string out (`[0.0; 6]` when Off).
    /// A non-finite output counts as zero.
    #[inline]
    pub fn tick(&mut self, output: f32) -> [f32; MAX_STRINGS] {
        let mut out = [0.0f32; MAX_STRINGS];
        if self.mode == FeedbackMode::Off {
            return out;
        }
        let x = if output.is_finite() { f64::from(output) } else { 0.0 };
        let len = self.ring.len() as u64;
        let n = self.n;
        self.ring[(n % len) as usize] = x;
        // delayed sample at n - (I + F): the two neighbours at n - I and n - I - 1
        let k = n as i64 - self.int_delay as i64;
        let near = self.sample(k);
        let far = self.sample(k - 1);
        let d = (1.0 - self.frac) * near + self.frac * far;
        self.n = n + 1;
        let y = self.lp.run(self.hp.run(d));
        let z = self.ceiling * tanh(y / self.ceiling);
        let g = f64::from(self.mode.loop_gain()) * z;
        for (o, &c) in out.iter_mut().zip(self.coupling.iter()) {
            *o = (g * f64::from(c)) as f32;
        }
        out
    }

    #[inline]
    fn sample(&self, k: i64) -> f64 {
        if k < 0 {
            0.0
        } else {
            self.ring[(k as u64 % self.ring.len() as u64) as usize]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate() -> SampleRate {
        SampleRate::new(48_000.0)
    }

    fn params(mode: FeedbackMode) -> StageFeedbackParams {
        StageFeedbackParams { mode, ..Default::default() }
    }

    #[test]
    fn choice_words_map_to_modes() {
        assert_eq!(FeedbackMode::from_choice("off"), Some(FeedbackMode::Off));
        assert_eq!(FeedbackMode::from_choice(" Soft "), Some(FeedbackMode::Gentle));
        assert_eq!(FeedbackMode::from_choice("STRONG"), Some(FeedbackMode::Strong));
        assert_eq!(FeedbackMode::from_choice("loud"), None);
    }

    #[test]
    fn loop_gains_are_the_documented_ones() {
        assert_eq!(FeedbackMode::Off.loop_gain(), 0.0);
        assert_eq!(FeedbackMode::Gentle.loop_gain(), 0.3);
        assert_eq!(FeedbackMode::Strong.loop_gain(), 0.9);
    }

    #[test]
    fn off_gives_exact_zero() {
        let mut fb = StageFeedback::new(&params(FeedbackMode::Off), rate());
        for n in 0..5000 {
            let x = if n == 0 { 1.0 } else { (n as f32 * 0.01).sin() };
            assert!(fb.tick(x).iter().all(|&f| f.to_bits() == 0));
        }
    }

    #[test]
    fn limiter_bounds_the_force_for_any_input() {
        let mut fb = StageFeedback::new(&params(FeedbackMode::Strong), rate());
        let ceiling = fb.force_ceiling();
        assert!((ceiling - STRONG_LOOP_GAIN).abs() < 1e-6);
        let mut peak = 0.0f32;
        for n in 0..20_000 {
            // far beyond the ceiling, and a non-finite sample
            let x = if n == 777 { f32::NAN } else { 1.0e6 * (n as f32 * 0.3).sin() };
            for f in fb.tick(x) {
                assert!(f.is_finite());
                peak = peak.max(f.abs());
            }
        }
        assert!(peak <= ceiling * 1.000_001, "peak force {peak} above {ceiling}");
    }

    #[test]
    fn non_finite_input_is_zero() {
        let mut fb = StageFeedback::new(&params(FeedbackMode::Gentle), rate());
        for _ in 0..1000 {
            assert!(fb.tick(f32::INFINITY).iter().all(|f| f.is_finite()));
        }
    }

    #[test]
    fn distance_is_clamped_and_sets_the_delay() {
        let mut p = params(FeedbackMode::Gentle);
        p.distance_m = 1.5;
        let fb = StageFeedback::new(&p, rate());
        assert!((fb.delay_samples() - 1.5 * 48_000.0 / 343.0).abs() < 1e-3);
        p.distance_m = 1000.0;
        let mut far = StageFeedback::new(&p, rate());
        assert_eq!(far.distance_m(), MAX_DISTANCE_M);
        p.distance_m = 0.0;
        far.retune(&p, rate());
        assert_eq!(far.distance_m(), MIN_DISTANCE_M);
    }
}
