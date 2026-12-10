//! A modal body (docs 4.11): the few strong modes of a soundboard or a box, each a coupled-form (complex
//! one-pole) resonator `z <- r e^{j w} z + u`, driven by the bridge force and read per radiation zone.
//!
//! The impulse response of a mode is `gain[z] r^n sin(w n)`, so `gain` is the peak amplitude of that mode's
//! ringing in zone `z`; `r = 10^(-3/(T60 fs))` gives the decay time. High-Q low modes (an upright's 40 Hz
//! plate mode) stay accurate because the coupled form has no pole-radius coefficient sensitivity near DC.
//!
//! Passive by construction: every pole has `|r| < 1` (the lattice rounding in `resonate::modal` keeps the norm
//! below one) and the input only adds.

use crate::numeric::flush;
use crate::rate::{MAX_ZONES, SampleRate};
use crate::resonate::modal::lattice_round;
use crate::stage::{Body, Stage};
use libm::{exp, log};

/// Most modes a [`ModalBody`] carries.
pub const MAX_BODY_MODES: usize = 32;

/// One body mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyMode<const Z: usize> {
    /// Frequency, Hz.
    pub freq_hz: f32,
    /// Decay time to -60 dB, seconds.
    pub t60_s: f32,
    /// Peak amplitude of the mode's ringing per radiation zone (an impulse of 1 into the bridge).
    pub gain: [f32; Z],
}

impl<const Z: usize> Default for BodyMode<Z> {
    fn default() -> Self {
        Self { freq_hz: 0.0, t60_s: 0.1, gain: [0.0; Z] }
    }
}

/// Parameters of a modal body with `Z` radiation zones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalBodyParams<const Z: usize> {
    /// Modes in use.
    pub count: u8,
    /// The modes.
    pub modes: [BodyMode<Z>; MAX_BODY_MODES],
    /// Direct path from the bridge to each zone (the part of the force that is not resonant).
    pub direct: [f32; Z],
}

impl<const Z: usize> Default for ModalBodyParams<Z> {
    fn default() -> Self {
        Self { count: 0, modes: [BodyMode::default(); MAX_BODY_MODES], direct: [0.0; Z] }
    }
}

impl<const Z: usize> ModalBodyParams<Z> {
    /// Build from a list (extra modes beyond `MAX_BODY_MODES` are ignored).
    pub fn from_modes(direct: [f32; Z], list: &[BodyMode<Z>]) -> Self {
        let mut p = Self { direct, ..Self::default() };
        let n = list.len().min(MAX_BODY_MODES);
        p.modes[..n].copy_from_slice(&list[..n]);
        p.count = n as u8;
        p
    }
}

/// The modal body. `Z` zones, at most [`MAX_ZONES`].
#[derive(Debug)]
pub struct ModalBody<const Z: usize> {
    fs: f64,
    n: usize,
    c: [f32; MAX_BODY_MODES],
    s: [f32; MAX_BODY_MODES],
    x: [f32; MAX_BODY_MODES],
    y: [f32; MAX_BODY_MODES],
    gain: [[f32; Z]; MAX_BODY_MODES],
    direct: [f32; Z],
}

impl<const Z: usize> ModalBody<Z> {
    fn design(&mut self, p: &ModalBodyParams<Z>) {
        let nyq = 0.49 * self.fs;
        self.n = (p.count as usize).min(MAX_BODY_MODES);
        self.direct = p.direct;
        for i in 0..self.n {
            let m = &p.modes[i];
            let f = f64::from(m.freq_hz);
            if !(f > 0.0 && f < nyq) {
                self.c[i] = 0.0;
                self.s[i] = 0.0;
                self.gain[i] = [0.0; Z];
                continue;
            }
            // r^(T60 fs) = 10^-3
            let eps = 3.0 * log(10.0) / (f64::from(m.t60_s).max(1e-4) * self.fs);
            let r = exp(-eps);
            let th = core::f64::consts::TAU * f / self.fs;
            let (c, s) = lattice_round(r, th);
            self.c[i] = c;
            self.s[i] = s;
            self.gain[i] = m.gain;
        }
        for i in self.n..MAX_BODY_MODES {
            self.c[i] = 0.0;
            self.s[i] = 0.0;
            self.x[i] = 0.0;
            self.y[i] = 0.0;
            self.gain[i] = [0.0; Z];
        }
    }

    /// Modes in use.
    pub fn modes(&self) -> usize {
        self.n
    }

    /// Sum of squares of the mode states (zero once everything has decayed).
    pub fn energy(&self) -> f64 {
        (0..self.n).map(|i| f64::from(self.x[i]).powi(2) + f64::from(self.y[i]).powi(2)).sum()
    }

    #[inline]
    fn step(&mut self, u: f32) -> [f32; Z] {
        let mut out = [0.0f32; Z];
        for (o, d) in out.iter_mut().zip(self.direct.iter()) {
            *o = d * u;
        }
        for i in 0..self.n {
            let (x, y) = (self.x[i], self.y[i]);
            let nx = flush(self.c[i] * x - self.s[i] * y + u);
            let ny = flush(self.s[i] * x + self.c[i] * y);
            self.x[i] = nx;
            self.y[i] = ny;
            // y_{n+1} is the sine-phase ringing: its impulse response is r^n sin(w n) after the first sample
            for z in 0..Z {
                out[z] += self.gain[i][z] * ny;
            }
        }
        out
    }
}

impl<const Z: usize> Stage for ModalBody<Z> {
    type Params = ModalBodyParams<Z>;

    fn new(p: &ModalBodyParams<Z>, rate: SampleRate) -> Self {
        const { assert!(Z <= MAX_ZONES, "a body has at most MAX_ZONES zones") };
        let mut b = Self {
            fs: rate.hz_f64(),
            n: 0,
            c: [0.0; MAX_BODY_MODES],
            s: [0.0; MAX_BODY_MODES],
            x: [0.0; MAX_BODY_MODES],
            y: [0.0; MAX_BODY_MODES],
            gain: [[0.0; Z]; MAX_BODY_MODES],
            direct: [0.0; Z],
        };
        b.design(p);
        b
    }

    fn retune(&mut self, p: &ModalBodyParams<Z>, rate: SampleRate) {
        self.fs = rate.hz_f64();
        self.design(p);
    }

    fn reset(&mut self) {
        self.x = [0.0; MAX_BODY_MODES];
        self.y = [0.0; MAX_BODY_MODES];
    }
}

impl<const Z: usize> Body for ModalBody<Z> {
    const ZONES: usize = Z;

    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]) {
        let u = if bridge.is_finite() { bridge } else { 0.0 };
        let o = self.step(u);
        *out = [0.0; MAX_ZONES];
        out[..Z].copy_from_slice(&o);
    }

    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        for (b, o) in bridge.iter().zip(out.iter_mut()) {
            self.tick(*b, o);
        }
    }
}
