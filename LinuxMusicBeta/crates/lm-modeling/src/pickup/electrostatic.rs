//! The electrostatic reed pickup of a Wurlitzer (docs/pickup-simulation.md 2.2): the reed and the pickup plate
//! form a capacitor `C(x) = C0 / (1 - y)`, `y = x / gap`, biased by a DC voltage; the charge's change goes
//! through the input resistance, a first-order high-pass at `1 / (2 pi R_in (C0 + C_stray))`. The `1 / (1 - y)`
//! map is anti-aliased with first-order ADAA (its antiderivative is `-ln(1 - y)`), clipped at `y = 0.9`.

use crate::numeric::flush64;
use crate::rate::SampleRate;
use crate::stage::{Pickup, PickupInput, Stage};

/// The constants of the electrostatic pickup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElectrostaticParams {
    /// Reeds (elements) in the bank.
    pub elements: u16,
    /// DC bias on the reed bank, volts (150 to 170). **[verify]**
    pub bias_v: f32,
    /// Rest gap reed to plate, metres: sets the nonlinearity ("bark").
    pub gap_m: f32,
    /// Rest capacitance of one reed, farads.
    pub c_rest_f: f32,
    /// Stray capacitance at the preamp input, farads.
    pub c_stray_f: f32,
    /// Preamp input resistance, ohms.
    pub r_in_ohm: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct ReedState {
    y1: f64,
    f1: f64,
}

/// The electrostatic stage.
#[derive(Clone, Debug)]
pub struct ElectrostaticPickup {
    rate: f64,
    p: ElectrostaticParams,
    reeds: Vec<ReedState>,
    // one-pole high-pass
    hp_b: f64,
    hp_a: f64,
    hp_x1: f64,
    hp_y1: f64,
    gain: f64,
}

const Y_MAX: f64 = 0.9;

/// The map `1/(1-y) - 1` and its antiderivative `-ln(1-y) - y`.
#[inline]
fn charge(y: f64) -> f64 {
    1.0 / (1.0 - y) - 1.0
}
#[inline]
fn charge_anti(y: f64) -> f64 {
    -libm::log(1.0 - y) - y
}

impl ElectrostaticPickup {
    fn design(&mut self) {
        let tau = f64::from(self.p.r_in_ohm) * f64::from(self.p.c_rest_f + self.p.c_stray_f);
        let k = 2.0 * tau * self.rate;
        self.hp_b = k / (1.0 + k);
        self.hp_a = (k - 1.0) / (k + 1.0);
        self.gain =
            f64::from(self.p.bias_v) * f64::from(self.p.c_rest_f) / f64::from(self.p.c_rest_f + self.p.c_stray_f);
    }

    /// The corner frequency of the electrical high-pass, Hz.
    pub fn corner_hz(&self) -> f64 {
        1.0 / (2.0 * core::f64::consts::PI * f64::from(self.p.r_in_ohm) * f64::from(self.p.c_rest_f + self.p.c_stray_f))
    }
}

impl Stage for ElectrostaticPickup {
    type Params = ElectrostaticParams;

    fn new(p: &ElectrostaticParams, rate: SampleRate) -> Self {
        let mut s = Self {
            rate: rate.hz_f64(),
            p: *p,
            reeds: vec![ReedState::default(); p.elements.max(1) as usize],
            hp_b: 0.0,
            hp_a: 0.0,
            hp_x1: 0.0,
            hp_y1: 0.0,
            gain: 0.0,
        };
        s.design();
        s
    }

    fn retune(&mut self, p: &ElectrostaticParams, rate: SampleRate) {
        self.rate = rate.hz_f64();
        // the element count is fixed at build time (no allocation here)
        self.p = ElectrostaticParams { elements: self.p.elements, ..*p };
        self.design();
    }

    fn reset(&mut self) {
        self.reeds.fill(ReedState::default());
        self.hp_x1 = 0.0;
        self.hp_y1 = 0.0;
    }
}

impl Pickup for ElectrostaticPickup {
    fn tick(&mut self, string_motion: &[PickupInput]) -> f32 {
        let gap = f64::from(self.p.gap_m).max(1e-6);
        let mut sum = 0.0;
        for (st, inp) in self.reeds.iter_mut().zip(string_motion) {
            let y = (f64::from(inp.motion) / gap).clamp(-5.0, Y_MAX);
            let f = charge_anti(y);
            let dy = y - st.y1;
            let q = if dy.abs() > 1e-9 { (f - st.f1) / dy } else { charge(0.5 * (y + st.y1)) };
            st.y1 = y;
            st.f1 = f;
            sum += q;
        }
        let x = sum;
        let y = self.hp_b * (x - self.hp_x1) + self.hp_a * self.hp_y1;
        self.hp_x1 = x;
        self.hp_y1 = flush64(y);
        let out = self.gain * y;
        if out.is_finite() {
            crate::numeric::silence_floor(out as f32)
        } else {
            self.reset();
            0.0
        }
    }
}
