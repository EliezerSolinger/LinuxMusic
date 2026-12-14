//! The playing noises of a bass as excitations of the string (docs/baixo-lm-study-excitation-noise.md 4, P6).
//!
//! Nothing here is added at the output: every noise is a *force* the exciter gives the string at its contact point,
//! in wave units like every other exciter (`F_wave = F_N * a`, `a = 1 / (2 Z)`), so it goes through the string, the
//! fretted end, the body coupling and the pickup like a real noise does. The caller sums [`NoiseExciter::force`] with
//! the note exciter's force before `Resonator::tick` (the one hook: the chain's single force input per string).
//!
//! The noises, each a short bounded pulse (all passive in the sense that they are prescribed forces of bounded
//! amplitude, finite duration and, but for the thumps, zero mean, so they leave no static displacement):
//!
//! * **Squeak** (study 4.1, model S3): the fingertip catches each winding of a wound string as it slides, one
//!   micro-pluck per winding: a biphasic pulse train at `f = v / p` (slide speed over winding pitch), amplitude from
//!   the finger pressure, a seeded jitter of the amplitudes (the callus does not catch alike every time).
//! * **Fret click**: a small biphasic pulse per fret crossed in a slide.
//! * **Landing**: the finger comes down on the string: a soft raised-cosine push a few ms wide.
//! * **Lift**: the pull-off, a light biphasic pluck as the finger leaves the string.
//! * **Clatter**: a hand or palm touch: a short low-passed noise burst (seeded).
//! * **Ghost**: the right hand's strike into a muted string: a wide, soft push. The string is muted by the caller
//!   (the fretting hand's dead note), this is only the strike.
//!
//! All levels are relative to the peak force of a normal fingerstyle pluck (`ref_force_n`); the amplitudes of the
//! controller (`control::noises`) are `[guess]` values calibrated against that (see its tests). No allocation after
//! `new`; deterministic given the seed.

use crate::rate::SampleRate;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};
use super::admittance;
use core::f64::consts::TAU;

const VOICES: usize = 8;
/// Slides slower than this (m/s) do not squeak (the finger sticks).
pub const MIN_SLIDE_MPS: f32 = 0.01;

/// Constant parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseParams {
    /// String impedance `sqrt(T mu)`, kg/s.
    pub string_impedance: f32,
    /// Peak force of the normal fingerstyle pluck the levels are relative to, newton.
    pub ref_force_n: f32,
    /// Seed of the jitter and the clatter.
    pub seed: u32,
}

impl Default for NoiseParams {
    fn default() -> Self {
        Self { string_impedance: 0.5, ref_force_n: 1.2, seed: 0x9E37_79B9 }
    }
}

/// What a noise event is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoiseEvent {
    /// The continuous squeak: slide speed (m/s), winding pitch (m), amplitude `0..=1` of the pulses (0 stops it).
    /// Sent whenever the slide changes; the train runs until a `Squeak` with `amp` 0.
    Squeak { speed_mps: f32, winding_m: f32, amp: f32 },
    /// A fret crossed at `speed_mps`.
    FretClick { speed_mps: f32, amp: f32 },
    /// The finger lands.
    Landing { amp: f32 },
    /// The finger leaves the string.
    Lift { amp: f32 },
    /// A hand or palm touch.
    Clatter { amp: f32 },
    /// The right-hand strike into a muted string.
    Ghost { amp: f32 },
}

#[derive(Clone, Copy, Debug, Default)]
enum Shape {
    #[default]
    Off,
    /// `sin(2 pi x)`, zero mean.
    Biphase,
    /// Raised cosine, unipolar.
    Bump,
    /// Low-passed noise times a raised-cosine envelope.
    Burst,
}

#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    shape: Shape,
    /// Samples since the start.
    age: f32,
    /// Length in samples.
    len: f32,
    amp: f32,
    lp: f32,
}

/// The playing-noise exciter.
#[derive(Clone, Copy, Debug)]
pub struct NoiseExciter {
    a: f32,
    ref_force_n: f32,
    fs: f32,
    seed: u32,
    rng: u32,
    voices: [Voice; VOICES],
    next: usize,
    // the squeak train
    sq_hz: f32,
    sq_amp: f32,
    sq_width: f32,
    sq_phase: f32,
}

impl NoiseExciter {
    #[inline]
    fn rand(&mut self) -> f32 {
        // xorshift32, uniform in [-1, 1)
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
    }

    fn start(&mut self, shape: Shape, width_s: f32, amp: f32) {
        let amp = if amp.is_finite() { amp.clamp(0.0, 1.0) } else { 0.0 };
        if amp <= 0.0 {
            return;
        }
        let len = (width_s * self.fs).max(2.0);
        self.voices[self.next] = Voice { shape, age: 0.0, len, amp, lp: 0.0 };
        self.next = (self.next + 1) % VOICES;
    }

    /// The seed again and every pulse stopped (a new take starts from the same noises).
    pub fn reseed(&mut self) {
        self.rng = self.seed | 1;
    }

    /// The frequency of the squeak now, Hz (0 when it is not running).
    pub fn squeak_hz(&self) -> f32 {
        if self.sq_amp > 0.0 { self.sq_hz } else { 0.0 }
    }

    /// The wave-unit force of this sample.
    #[inline]
    pub fn next_force(&mut self) -> f32 {
        if self.sq_amp > 0.0 {
            self.sq_phase += self.sq_hz / self.fs;
            if self.sq_phase >= 1.0 {
                self.sq_phase -= 1.0;
                let jitter = 0.75 + 0.25 * (self.rand() + 1.0);
                let (w, a) = (self.sq_width, self.sq_amp * jitter);
                self.start(Shape::Biphase, w, a);
            }
        }
        let mut sum = 0.0f32;
        for i in 0..VOICES {
            let sh = self.voices[i].shape;
            if matches!(sh, Shape::Off) {
                continue;
            }
            let (age, len, amp) = (self.voices[i].age, self.voices[i].len, self.voices[i].amp);
            if age >= len {
                self.voices[i].shape = Shape::Off;
                continue;
            }
            let x = f64::from(age / len);
            let v = match sh {
                Shape::Biphase => libm::sin(TAU * x) as f32,
                Shape::Bump => (0.5 * (1.0 - libm::cos(TAU * x))) as f32,
                Shape::Burst => {
                    let r = self.rand();
                    let lp = self.voices[i].lp + 0.35 * (r - self.voices[i].lp);
                    self.voices[i].lp = lp;
                    lp * 2.0 * (0.5 * (1.0 - libm::cos(TAU * x))) as f32 * libm::expf(-3.0 * x as f32)
                }
                Shape::Off => 0.0,
            };
            self.voices[i].age += 1.0;
            sum += amp * v;
        }
        sum * self.ref_force_n * self.a
    }
}

impl Stage for NoiseExciter {
    type Params = NoiseParams;
    fn new(p: &NoiseParams, rate: SampleRate) -> Self {
        Self {
            a: admittance(p.string_impedance) as f32,
            ref_force_n: p.ref_force_n,
            fs: rate.hz_f64() as f32,
            seed: p.seed,
            rng: p.seed | 1,
            voices: [Voice::default(); VOICES],
            next: 0,
            sq_hz: 0.0,
            sq_amp: 0.0,
            sq_width: 1e-4,
            sq_phase: 0.0,
        }
    }
    fn retune(&mut self, p: &NoiseParams, rate: SampleRate) {
        self.a = admittance(p.string_impedance) as f32;
        self.ref_force_n = p.ref_force_n;
        self.fs = rate.hz_f64() as f32;
        self.seed = p.seed;
    }
    fn reset(&mut self) {
        self.voices = [Voice::default(); VOICES];
        self.sq_amp = 0.0;
        self.sq_phase = 0.0;
        self.rng = self.seed | 1;
    }
    fn is_quiet(&self) -> bool {
        self.sq_amp <= 0.0 && self.voices.iter().all(|v| matches!(v.shape, Shape::Off))
    }
}

impl Exciter for NoiseExciter {
    type Gesture = NoiseEvent;
    fn trigger(&mut self, g: &NoiseEvent) {
        match *g {
            NoiseEvent::Squeak { speed_mps, winding_m, amp } => {
                let f = if winding_m > 0.0 && speed_mps.is_finite() { speed_mps.abs() / winding_m } else { 0.0 };
                if amp <= 0.0 || !amp.is_finite() || speed_mps.abs() < MIN_SLIDE_MPS || f < 20.0 {
                    self.sq_amp = 0.0;
                    return;
                }
                // the train stays below a fifth of the rate; each pulse is narrower than the period
                self.sq_hz = f.min(0.2 * self.fs);
                self.sq_width = (0.45 / self.sq_hz).min(0.3e-3);
                self.sq_amp = amp.clamp(0.0, 1.0);
            }
            NoiseEvent::FretClick { speed_mps, amp } => {
                // a faster slide hits the fret harder and shorter
                let w = 0.35e-3 / (1.0 + speed_mps.abs().min(2.0));
                self.start(Shape::Biphase, w.max(0.1e-3), amp);
            }
            NoiseEvent::Landing { amp } => self.start(Shape::Bump, 6.0e-3, amp),
            NoiseEvent::Lift { amp } => self.start(Shape::Biphase, 1.5e-3, amp),
            NoiseEvent::Clatter { amp } => self.start(Shape::Burst, 5.0e-3, amp),
            NoiseEvent::Ghost { amp } => self.start(Shape::Bump, 2.5e-3, amp),
        }
    }
    fn release(&mut self, _velocity: f32) {
        self.sq_amp = 0.0;
    }
    fn control(&mut self, _c: &ContinuousControl) {}
    fn force(&mut self, _fb: &Feedback) -> f32 {
        self.next_force()
    }
}
