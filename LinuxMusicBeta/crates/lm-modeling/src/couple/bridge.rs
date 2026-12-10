//! The bridge as a shared admittance (docs 2.4).
//!
//! Every string ends on the same bridge. With unit wave impedance (the convention of `resonate::waveguide`), a
//! string `i` whose bridge end sees the incoming wave `a_i` pushes on the bridge with `f_i = 2 a_i - w_i v` when
//! the bridge moves with velocity `v` (`w_i` is the element's coupling weight, `1` for a string on the bridge
//! at its full length, less for a string that only touches the bridge through a bridge pin or a different
//! impedance). The bridge answers with `v = Y(s) sum_i w_i f_i`. Eliminating the force that depends on `v`:
//!
//! ```text
//!   v = Y/(1 + L Y) * sum_i w_i (2 a_i),     L = sum_i w_i^2
//! ```
//!
//! With the bridge a resistance `R` in series with a mass `M` (`Y = y0 / (1 + s tau)`, `y0 = 1/R`,
//! `tau = M/R`) this is again a one-pole low-pass, `G / (1 + s tau')`, with `G = y0/(1 + L y0)` and
//! `tau' = tau/(1 + L y0)`: the stage is that one pole, `N` multiply-adds in, `N` out. The velocity is handed back
//! to each element as the force `2 w_i v` (a force `phi` on a waveguide's bridge end adds `phi/2` to the returning
//! rail, so the string's end velocity becomes `v`). The in-phase motion of two strings loads the bridge and loses
//! energy quickly; the out-of-phase motion leaves it at rest and rings on: Weinreich's prompt sound and
//! aftersound. Sources: Weinreich 1977, "Coupled piano strings", JASA 62(6); Smith, Physical Audio Signal
//! Processing, "Coupled strings".
//!
//! The force on the body is what the strings really push on the bridge, `sum w_i f_i - L v`, times `out_gain`:
//! it is the soundboard's driving force, so the antisymmetric (aftersound) motion is radiated as little as it
//! should be.
//!
//! Passive for `y0 >= 0`: the bridge only absorbs (the one-sample delay of the feedback is harmless for
//! `L y0 < 1`, which `retune` enforces).

use crate::numeric::flush;
use crate::rate::SampleRate;
use crate::stage::{Coupling, Stage};
use libm::exp;

/// Parameters of the bridge coupling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BridgeParams {
    /// Elements (strings) on the bridge; sizes the weight table.
    pub elements: u16,
    /// Bridge conductance `y0 = 1/R` against the string's wave impedance (1 = a bridge as heavy as a string). A
    /// piano bridge is about `1e-3` to `1e-2`; `0` leaves the strings uncoupled.
    pub conductance: f32,
    /// Corner `1/(2 pi tau)` of the bridge's mass, Hz (`0` or above the Nyquist: a purely resistive bridge).
    pub corner_hz: f32,
    /// Gain of the force on the body.
    pub out_gain: f32,
    /// Strings per note (1 to 3): element `k` and its `group - 1` successors are unisons of one key, handy for
    /// weights and presets; the coupling treats them all alike (informational, used by `unison_range`).
    pub group: u8,
}

impl Default for BridgeParams {
    fn default() -> Self {
        Self { elements: 1, conductance: 0.003, corner_hz: 0.0, out_gain: 1.0, group: 1 }
    }
}

/// The shared-admittance bridge coupling stage.
#[derive(Debug)]
pub struct BridgeCoupling {
    fs: f64,
    p: BridgeParams,
    weights: Vec<f32>,
    load: f32,
    gain: f32,
    pole: f32,
    v: f32,
}

impl BridgeCoupling {
    /// Set the weight of one element (allocation-free). Out of range: ignored.
    pub fn set_weight(&mut self, element: usize, w: f32) {
        if let Some(x) = self.weights.get_mut(element) {
            *x = if w.is_finite() { w.max(0.0) } else { 0.0 };
            self.recompute();
        }
    }

    /// The weight of an element.
    pub fn weight(&self, element: usize) -> f32 {
        self.weights.get(element).copied().unwrap_or(0.0)
    }

    /// The bridge velocity of the last sample.
    pub fn velocity(&self) -> f32 {
        self.v
    }

    /// Load `L = sum w_i^2` the strings present to the bridge.
    pub fn load(&self) -> f32 {
        self.load
    }

    /// The first element of the unison group a key's strings sit in, and its length: elements
    /// `[start, start + group)` for key `key`.
    pub fn unison_range(&self, key: usize) -> core::ops::Range<usize> {
        let g = self.p.group.max(1) as usize;
        key * g..(key + 1) * g
    }

    fn recompute(&mut self) {
        let l: f64 = self.weights.iter().map(|&w| f64::from(w) * f64::from(w)).sum();
        // keep the explicit one-sample feedback stable: L y0 < 1 (and the physical value only gets smaller)
        let y0 = f64::from(self.p.conductance.max(0.0));
        let y0 = if l * y0 > 0.9 { 0.9 / l } else { y0 };
        self.load = l as f32;
        let denom = 1.0 + l * y0;
        self.gain = (y0 / denom) as f32;
        let fc = f64::from(self.p.corner_hz);
        self.pole = if fc > 0.0 && fc < 0.5 * self.fs {
            let tau = 1.0 / (2.0 * core::f64::consts::PI * fc) / denom;
            exp(-1.0 / (self.fs * tau)) as f32
        } else {
            0.0
        };
    }
}

impl Stage for BridgeCoupling {
    type Params = BridgeParams;

    fn new(p: &BridgeParams, rate: SampleRate) -> Self {
        let mut c = Self {
            fs: rate.hz_f64(),
            p: *p,
            weights: vec![1.0; p.elements.max(1) as usize],
            load: 0.0,
            gain: 0.0,
            pole: 0.0,
            v: 0.0,
        };
        c.recompute();
        c
    }

    fn retune(&mut self, p: &BridgeParams, rate: SampleRate) {
        self.fs = rate.hz_f64();
        self.p = *p;
        self.recompute();
    }

    fn reset(&mut self) {
        self.v = 0.0;
    }
}

impl Coupling for BridgeCoupling {
    fn tick(&mut self, forces: &[f32], feedback: &mut [f32]) -> f32 {
        let n = forces.len().min(self.weights.len());
        let mut sum = 0.0f32;
        for k in 0..n {
            sum += self.weights[k] * forces[k];
        }
        // the force on the body is what the strings push with the bridge moving at the velocity of the last sample
        let on_body = (sum - self.load * self.v) * self.p.out_gain;
        let v = flush(self.pole * self.v + (1.0 - self.pole) * self.gain * sum);
        self.v = if v.is_finite() { v } else { 0.0 };
        for (k, fb) in feedback.iter_mut().enumerate() {
            *fb = if k < n { 2.0 * self.weights[k] * self.v } else { 0.0 };
        }
        on_body
    }
}
