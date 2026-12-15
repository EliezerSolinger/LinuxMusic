//! The read of a loop's delay line at a fractional delay: a whole-sample tap and a first-order allpass.
//!
//! The loop's fractional delay must not lose magnitude: a Lagrange or windowed-sinc read has a gain below 1 that
//! falls towards Nyquist, a loss the loop pays on every trip and that the loss filter cannot give back (a high partial
//! then decays faster than asked, differently at every sample rate). A first-order allpass `(a + z^-1) / (1 + a z^-1)`
//! has `|H| = 1` at every frequency, so the loop's loss is the loss filter's alone.
//!
//! The delay is given as the phase delay `p` the read has at the loop's fundamental `w1` (rad/sample): the whole
//! samples `m = floor(p - 0.5)` and an allpass whose phase delay at `w1` is exactly `p - m` (in `[0.5, 1.5)`, where
//! the allpass is well behaved: `a` stays within about `-0.3 .. 0.4`). The tuning is therefore exact at the
//! fundamental, and a partial's phase delay is [`read_phase_delay`] (what the dispersion fit takes into account).
//!
//! Time variation (a glide): the coefficient follows the delay sample by sample, the whole-sample part steps by one at
//! `p - m = 1.5`. The allpass keeps only its output as state (`y[n] = a (x[n] - y[n-1]) + x[n-1]`, with `x[n]` and
//! `x[n-1]` the taps `m` and `m + 1` of the line, which holds its own input history): at a step of `m` the input
//! history is exact, only the output memory belongs to the previous coefficient, so the step is a bounded, passive
//! transient of the size of the coefficient's jump times the (low-pass) content, not a click of the signal's
//! height.

use crate::numeric::flush;
use lm_dsp::fractional_delay::{FractionalDelay, allpass1_coeff_at, allpass1_phase_delay};

/// Whole samples and allpass coefficient of the read whose phase delay at `w1` is `p` samples.
fn split(p: f64, w1: f64) -> (usize, f64) {
    let p = p.max(1.0);
    let m = libm::floor(p - 0.5);
    let mut frac = p - m;
    // `allpass1_coeff_at` needs `w * d < pi`
    let w = w1.max(1e-9);
    frac = frac.min(3.0 / w);
    (m as usize, allpass1_coeff_at(w, frac))
}

/// Phase delay in samples at `w` of the read whose phase delay at `w1` is `p` (equal to `p` at `w = w1`).
pub fn read_phase_delay(p: f64, w1: f64, w: f64) -> f64 {
    let (m, a) = split(p, w1);
    m as f64 + allpass1_phase_delay(a, w.max(1e-9))
}

/// One rail's read: the tap, the coefficient, and the allpass memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailRead {
    m: usize,
    a: f32,
    y1: f32,
    w1: f64,
}

impl RailRead {
    /// A read at the phase delay `p` at the fundamental `w1`, silent.
    pub fn new(w1: f64, p: f64) -> Self {
        let mut r = Self { m: 1, a: 0.0, y1: 0.0, w1 };
        r.set(p);
        r
    }

    /// The fundamental the phase delay refers to (rad/sample), when the pitch's design changes.
    pub fn set_fundamental(&mut self, w1: f64) {
        self.w1 = w1;
    }

    /// The fundamental now in use (rad/sample).
    pub fn fundamental(&self) -> f64 {
        self.w1
    }

    /// Move to the phase delay `p` (samples) at the fundamental: no state change.
    pub fn set(&mut self, p: f64) {
        let (m, a) = split(p, self.w1);
        self.m = m;
        self.a = a as f32;
    }

    /// Forget the allpass memory.
    pub fn clear(&mut self) {
        self.y1 = 0.0;
    }

    /// The next output sample: reads the line (call once per tick, after the write that precedes it).
    #[inline]
    pub fn read(&mut self, line: &FractionalDelay) -> f32 {
        let y = self.a * (line.tap(self.m) - self.y1) + line.tap(self.m + 1);
        self.y1 = flush(y);
        y
    }
}
