//! Finger pluck: a raised-cosine force pulse with a width and a position, and the finger's damping on release.
//!
//! The pulse is `F(t) = F0 (1 - cos(2 pi t / W)) / 2` for `0 < t < W`. The pluck *position* `beta` (fraction of the
//! string length from the bridge) is the classic comb of Jaffe and Smith 1983: the force is `F(t) - F(t - beta T0)`
//! (`T0` the period), whose spectrum has zeros at `k f0 / beta`, the harmonics that have a node at the pluck point.
//! It is normalised by `2 sin(pi beta)` so the fundamental keeps its level wherever the string is plucked. The
//! comb is evaluated analytically (the pulse is a closed form), so there is no delay line and `beta T0` is exact.
//! It multiplies with the resonator's own excitation point (`StringParams::excite_pos`); a model that plucks
//! with this comb sets the resonator's excitation point near the bridge.
//!
//! Finger damping: `release` puts the finger back on the string for `release_s`, a viscous (dashpot) force
//! `F = -g v` solved implicitly, which is passive for every `g`. The `pressure` control holds a lighter
//! dashpot for the whole note (palm mute, finger vibrato pressure). Width gets longer for soft notes (a soft
//! pluck is a slow finger).

use super::{admittance, lerp_curve, raised_cosine};
use crate::numeric::is_finite_or_zero;
use crate::rate::SampleRate;
use super::contact_from;
use crate::stage::ContactState;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};

/// Constants of a finger pluck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PluckParams {
    /// Peak force at velocity 1, newton.
    pub peak_force_n: f32,
    /// Pulse width at velocity 1, seconds.
    pub width_s: f32,
    /// Width multiplier at velocity 0 (soft notes are wider), `>= 1`.
    pub soft_width_factor: f32,
    /// String impedance `sqrt(T mu)`, kg/s.
    pub string_impedance: f32,
    /// Dashpot strength of the finger on release (dimensionless: `g = c / (2 Z)`).
    pub release_damping: f32,
    /// How long the finger stays on after release, seconds.
    pub release_s: f32,
    /// Dashpot strength at `pressure = 1` for the whole note (palm mute).
    pub palm_mute: f32,
}

impl Default for PluckParams {
    fn default() -> Self {
        Self {
            peak_force_n: 1.2,
            width_s: 0.0013,
            soft_width_factor: 2.0,
            string_impedance: 0.5,
            release_damping: 4.0,
            release_s: 0.06,
            palm_mute: 1.5,
        }
    }
}

/// A note-on of the pluck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PluckGesture {
    /// Velocity `0..=1`.
    pub velocity: f32,
    /// Pluck position, fraction of the string length from the bridge, clamped to `0.02..=0.5`.
    pub position: f32,
    /// Fundamental of the string, Hz (the comb delay is `position / hz`).
    pub hz: f32,
}

/// The finger pluck exciter.
#[derive(Clone, Copy, Debug)]
pub struct Pluck {
    p: PluckParams,
    a: f64,
    fs: f64,
    // note
    amp_w: f64,
    width: f64,
    delay: f64,
    norm: f64,
    age: f64,
    pulse_on: bool,
    // damping
    released: bool,
    rel_age: f64,
    pressure: f32,
    prev_wave: f32,
}

impl Stage for Pluck {
    type Params = PluckParams;
    fn new(p: &PluckParams, rate: SampleRate) -> Self {
        Self {
            p: *p,
            a: admittance(p.string_impedance),
            fs: rate.hz_f64(),
            amp_w: 0.0,
            width: 1e-3,
            delay: 0.0,
            norm: 1.0,
            age: 0.0,
            pulse_on: false,
            released: false,
            rel_age: 0.0,
            pressure: 0.0,
            prev_wave: 0.0,
        }
    }
    fn retune(&mut self, p: &PluckParams, rate: SampleRate) {
        self.p = *p;
        self.a = admittance(p.string_impedance);
        self.fs = rate.hz_f64();
    }
    fn is_quiet(&self) -> bool {
        // nothing left to play and no finger on the string: the force is zero from here on until a note
        !self.pulse_on && self.damping() == 0.0
    }

    fn reset(&mut self) {
        self.pulse_on = false;
        self.released = false;
        self.pressure = 0.0;
        self.prev_wave = 0.0;
        self.age = 0.0;
    }
}

impl Pluck {
    fn damping(&self) -> f64 {
        let mut g = f64::from(self.pressure) * f64::from(self.p.palm_mute);
        if self.released {
            g += f64::from(self.p.release_damping) * raised_cosine(self.rel_age, f64::from(self.p.release_s)).sqrt();
        }
        g
    }
}

impl Exciter for Pluck {
    type Gesture = PluckGesture;

    fn trigger(&mut self, g: &PluckGesture) {
        let vel = if g.velocity.is_finite() { g.velocity.clamp(0.0, 1.0) } else { 0.0 };
        let beta = f64::from(g.position.clamp(0.02, 0.5));
        let hz = f64::from(g.hz.max(1.0));
        self.width = f64::from(lerp_curve(1.0 - vel, self.p.width_s, self.p.width_s * self.p.soft_width_factor, 1.0));
        self.delay = beta / hz;
        self.norm = 1.0 / (2.0 * libm::sin(core::f64::consts::PI * beta));
        self.amp_w = f64::from(self.p.peak_force_n) * f64::from(vel) * self.a * self.norm;
        self.age = 0.0;
        self.pulse_on = true;
        self.released = false;
        self.rel_age = 0.0;
        self.prev_wave = 0.0;
    }

    fn release(&mut self, _velocity: f32) {
        self.released = true;
        self.rel_age = 0.0;
    }

    fn control(&mut self, c: &ContinuousControl) {
        self.pressure = if c.pressure.is_finite() { c.pressure.clamp(0.0, 1.0) } else { 0.0 };
    }

    fn force(&mut self, fb: &Feedback) -> f32 {
        let s = contact_from(fb, self.prev_wave);
        self.force_at(s)
    }
}

impl Pluck {
    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units. The pulse is
    /// prescribed and does not look at the string; the finger's dashpot does: `F = -g v`, with `v = free + c F`
    /// the contact velocity after this force, so `F = -g free / (1 + c g)`, passive for every `g` and `c`.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        let dt = 1.0 / self.fs;
        let mut wave = 0.0;
        if self.pulse_on {
            let t = self.age;
            wave = self.amp_w * (raised_cosine(t, self.width) - raised_cosine(t - self.delay, self.width));
            self.age += dt;
            if self.age > self.width + self.delay {
                self.pulse_on = false;
            }
        } else {
            let g = self.damping();
            if g > 0.0 {
                let c = f64::from(s.coupling);
                wave = -g * f64::from(s.free_velocity) / (1.0 + c * g);
            }
        }
        if self.released {
            self.rel_age += dt;
            if self.rel_age > f64::from(self.p.release_s) {
                self.released = false;
            }
        }
        self.prev_wave = is_finite_or_zero(wave as f32);
        self.prev_wave
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::*;
    use crate::stage::Resonator;

    fn pulse(p: &PluckParams, g: &PluckGesture, n: usize) -> Vec<f32> {
        let mut e = Pluck::new(p, SampleRate::new(FS));
        e.trigger(g);
        (0..n).map(|_| e.force(&Feedback::default())).collect()
    }

    #[test]
    fn comb_zeros_sit_at_the_harmonics_with_a_node_at_the_pluck_point() {
        let p = PluckParams { width_s: 0.0013, soft_width_factor: 1.0, ..PluckParams::default() };
        let f0 = 100.0;
        for &beta in &[0.2f32, 0.25, 0.125] {
            let x = pulse(&p, &PluckGesture { velocity: 1.0, position: beta, hz: f0 }, 4800);
            let node = (1.0 / f64::from(beta)).round() as usize; // first harmonic that has a node at beta
            for k in [node, 2 * node] {
                let at = dtft(&x, f64::from(f0) * k as f64);
                let ref_hi = dtft(&x, f64::from(f0) * (k as f64 + 0.5));
                assert!(at < 1e-3 * ref_hi, "beta {beta} k {k}: zero {at} vs neighbour {ref_hi}");
            }
            // a harmonic without a node is not suppressed
            let k = node + 1;
            assert!(dtft(&x, f64::from(f0) * k as f64) > 0.05 * dtft(&x, f64::from(f0)));
        }
    }

    #[test]
    fn string_output_has_the_comb_too() {
        // exciter near the bridge in the string, pluck comb at 0.2 on top: harmonic 5 vanishes in the bridge force
        let p = PluckParams::default();
        let f0 = 100.0;
        let mut w = string(f0, 0.03);
        let mut e = Pluck::new(&p, SampleRate::new(FS));
        e.trigger(&PluckGesture { velocity: 0.8, position: 0.2, hz: f0 });
        let (outs, _) = run(&mut e, &mut w, 24_000);
        let bf: Vec<f32> = outs.iter().map(|o| o.bridge_force).collect();
        let h = |k: f64| dtft(&bf, k * f64::from(f0));
        assert!(h(5.0) < 0.1 * h(4.0) && h(5.0) < 0.1 * h(6.0), "{} {} {}", h(4.0), h(5.0), h(6.0));
    }

    #[test]
    fn soft_notes_are_wider_and_quieter_and_finger_damps_on_release() {
        let p = PluckParams::default();
        let soft = pulse(&p, &PluckGesture { velocity: 0.2, position: 0.3, hz: 100.0 }, 2000);
        let hard = pulse(&p, &PluckGesture { velocity: 1.0, position: 0.3, hz: 100.0 }, 2000);
        let len = |x: &[f32]| x.iter().rposition(|v| v.abs() > 1e-9).unwrap_or(0);
        assert!(len(&soft) > len(&hard));
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak(&soft) < 0.4 * peak(&hard));

        let ring = |release: bool| {
            let mut w = string(110.0, 0.2);
            let mut e = Pluck::new(&p, SampleRate::new(FS));
            e.trigger(&PluckGesture { velocity: 0.8, position: 0.3, hz: 110.0 });
            run(&mut e, &mut w, 4800);
            if release {
                e.release(0.5);
            }
            run(&mut e, &mut w, 9600);
            w.rail_energy()
        };
        let (free, damped) = (ring(false), ring(true));
        assert!(damped < 0.05 * free, "free {free} damped {damped}");
    }

    #[test]
    fn dashpot_is_passive() {
        // implicit dashpot never adds energy: |v_new| <= |v_free|
        let p = PluckParams { release_damping: 50.0, ..PluckParams::default() };
        let mut e = Pluck::new(&p, SampleRate::new(FS));
        e.trigger(&PluckGesture { velocity: 0.0, position: 0.3, hz: 100.0 });
        for _ in 0..400 {
            e.force(&Feedback::default());
        }
        e.release(0.0);
        for _ in 0..100 {
            e.force(&Feedback::default());
        }
        let f = e.force(&Feedback { contact_velocity: 2.0, ..Default::default() });
        assert!(f < 0.0 && f > -2.0 && (2.0 + f).abs() < 2.0, "{f}");
    }
}
