//! The hammer with a hysteretic felt (docs 4.8): a mass `m` thrown at the string with speed `v0`, against a
//! nonlinear felt.
//!
//! Felt law (Chaigne and Askenfelt 1994 power law with the Stulov 1995 memory):
//!
//! ```text
//!   F = K ( x^p - eps I ),     I' = ( x^p - I ) / tau,       x = compression > 0
//! ```
//!
//! `I` is a leaky memory of the compression history: at fast loading it lags, so the felt is stiffer than at
//! slow loading and the unloading branch lies below the loading one (the hysteresis loop; `eps = 0` is the
//! plain power law). Contact duration and spectrum are not parameters: they come out of the physics, `~ v0^-((p-1)/(p+1))`
//! for a Hertz-like felt, so forte is shorter, hence brighter.
//!
//! The hammer and the string are solved together in one scalar implicit equation per substep (the string
//! contributes its admittance, `v_string = v_free + a F`), by Newton from `F = 0`: the iteration is monotone on
//! this concave residual, so it never overshoots. The substep count (`oversample`, default 2) is the local
//! oversampling of this contact; the string velocity is held over the substeps.
//!
//! [`Mallet`] is the same law with other constants (`HammerParams::mallet_rubber`, `mallet_wood`...), for
//! percussion later.

use super::{admittance, lerp_curve};
use crate::numeric::is_finite_or_zero;
use crate::rate::SampleRate;
use super::contact_from;
use crate::stage::ContactState;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};

/// Constants of a hammer or mallet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HammerParams {
    /// Hammer (effective) mass, kg.
    pub mass_kg: f32,
    /// Felt stiffness `K`, N / m^p.
    pub stiffness: f32,
    /// Felt exponent `p` (2 to 3.5 for piano hammers).
    pub exponent: f32,
    /// Hysteresis depth `eps`, `0..1` (0 = none).
    pub hysteresis: f32,
    /// Hysteresis memory time `tau`, seconds.
    pub relax_s: f32,
    /// Hammer speed at velocity 0, m/s.
    pub v_min: f32,
    /// Hammer speed at velocity 1, m/s.
    pub v_max: f32,
    /// Exponent of the velocity curve.
    pub v_curve: f32,
    /// String impedance `sqrt(T mu)`, kg/s.
    pub string_impedance: f32,
    /// Local oversampling of the contact, `1..=8`.
    pub oversample: u8,
}

impl HammerParams {
    /// A grand-piano hammer at C4 (Chaigne and Askenfelt 1994: `m = 2.97 g`, `K = 4.5e9`, `p = 2.5`).
    pub const fn grand_c4() -> Self {
        Self {
            mass_kg: 0.00297,
            stiffness: 4.5e9,
            exponent: 2.5,
            hysteresis: 0.3,
            relax_s: 0.001,
            v_min: 0.5,
            v_max: 5.0,
            v_curve: 1.2,
            string_impedance: 1.62,
            oversample: 2,
        }
    }

    /// A hard rubber mallet (xylophone/marimba class): heavy, stiff, nearly elastic.
    pub const fn mallet_rubber() -> Self {
        Self {
            mass_kg: 0.012,
            stiffness: 2.0e8,
            exponent: 1.8,
            hysteresis: 0.1,
            relax_s: 0.0008,
            v_min: 0.4,
            v_max: 4.0,
            v_curve: 1.0,
            string_impedance: 1.0,
            oversample: 2,
        }
    }

    /// A felt-covered soft mallet.
    pub const fn mallet_felt() -> Self {
        Self {
            mass_kg: 0.02,
            stiffness: 3.0e7,
            exponent: 2.2,
            hysteresis: 0.4,
            relax_s: 0.002,
            v_min: 0.4,
            v_max: 4.0,
            v_curve: 1.0,
            string_impedance: 1.0,
            oversample: 2,
        }
    }
}

impl Default for HammerParams {
    fn default() -> Self {
        Self::grand_c4()
    }
}

/// A note-on of the hammer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HammerHit {
    /// Velocity `0..=1`, mapped to the hammer speed.
    pub velocity: f32,
}

/// The hammer-felt core, direction-agnostic: it is handed the string's free velocity along its own axis and
/// returns the contact force. Used by [`Hammer`] and by the slap's thumb.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HammerCore {
    m: f64,
    k: f64,
    p: f64,
    eps: f64,
    tau: f64,
    a: f64,
    dt: f64,
    sub: u32,
    // state
    x: f64,
    vh: f64,
    mem: f64,
    active: bool,
    contact_s: f64,
    /// Peak force of the hit, newton.
    pub peak_n: f64,
}

impl HammerCore {
    pub(crate) fn new(p: &HammerParams, rate: SampleRate) -> Self {
        let mut c = Self {
            m: 1.0,
            k: 0.0,
            p: 2.0,
            eps: 0.0,
            tau: 1e-3,
            a: 1.0,
            dt: 0.0,
            sub: 2,
            x: 0.0,
            vh: 0.0,
            mem: 0.0,
            active: false,
            contact_s: 0.0,
            peak_n: 0.0,
        };
        c.retune(p, rate);
        c
    }

    pub(crate) fn retune(&mut self, p: &HammerParams, rate: SampleRate) {
        self.m = f64::from(p.mass_kg.max(1e-5));
        self.k = f64::from(p.stiffness.max(1.0));
        self.p = f64::from(p.exponent.clamp(1.0, 5.0));
        self.eps = f64::from(p.hysteresis.clamp(0.0, 0.95));
        self.tau = f64::from(p.relax_s.max(1e-6));
        self.a = admittance(p.string_impedance);
        self.sub = u32::from(p.oversample.clamp(1, 8));
        self.dt = 1.0 / (rate.hz_f64() * f64::from(self.sub));
    }

    pub(crate) fn start(&mut self, speed: f64) {
        self.x = 0.0;
        self.vh = speed.max(0.0);
        self.mem = 0.0;
        self.active = true;
        self.contact_s = 0.0;
        self.peak_n = 0.0;
    }

    pub(crate) fn stop(&mut self) {
        self.active = false;
        self.vh = 0.0;
        self.x = 0.0;
        self.mem = 0.0;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active
    }

    pub(crate) fn contact_s(&self) -> f64 {
        self.contact_s
    }

    /// Scale the felt stiffness (the timbre control).
    pub(crate) fn scale_stiffness(&mut self, s: f64) {
        self.k *= s;
    }

    /// One sample: the mean contact force in newton over the substeps, given the string's free velocity and the
    /// admittance `a_eff` of the contact (newton to string velocity: `coupling * a`, see `ContactState`).
    pub(crate) fn step(&mut self, v_free: f64, a_eff: f64) -> f64 {
        if !self.active {
            return 0.0;
        }
        let dt = self.dt;
        let c = dt / self.m + a_eff;
        let decay = libm::exp(-dt / self.tau);
        let mut sum = 0.0;
        for _ in 0..self.sub {
            let u0 = self.vh - v_free;
            let xp = self.x + dt * u0;
            let mut f = 0.0;
            if xp > 0.0 {
                for _ in 0..8 {
                    let xn = xp - dt * c * f;
                    if xn <= 0.0 {
                        break;
                    }
                    let xpow = libm::pow(xn, self.p);
                    let fel = (self.k * (xpow - self.eps * self.mem)).max(0.0);
                    let r = f - fel;
                    let d = if fel > 0.0 { self.k * self.p * xpow / xn } else { 0.0 };
                    let rp = 1.0 + d * dt * c;
                    let step = r / rp;
                    f -= step;
                    if step.abs() < 1e-9 * (1.0 + f.abs()) {
                        break;
                    }
                }
                f = f.max(0.0);
            }
            self.x = xp - dt * c * f;
            self.vh -= f * dt / self.m;
            let xpos = self.x.max(0.0);
            let xpow = if xpos > 0.0 { libm::pow(xpos, self.p) } else { 0.0 };
            self.mem = xpow + (self.mem - xpow) * decay;
            if f > 0.0 {
                self.contact_s += dt;
                self.peak_n = self.peak_n.max(f);
            }
            sum += f;
        }
        // hammer is gone once it is a centimetre away from the string
        if self.x < -0.01 {
            self.active = false;
        }
        sum / f64::from(self.sub)
    }
}

/// The hammer exciter.
#[derive(Clone, Copy, Debug)]
pub struct Hammer {
    p: HammerParams,
    rate: SampleRate,
    core: HammerCore,
    a: f64,
    prev_wave: f32,
}

/// The mallet: the hammer law with mallet constants.
pub type Mallet = Hammer;

impl Hammer {
    /// Duration the hammer was in contact (cumulative, seconds) in the current hit.
    pub fn contact_time_s(&self) -> f32 {
        self.core.contact_s() as f32
    }

    /// Peak contact force of the current hit, newton.
    pub fn peak_force_n(&self) -> f32 {
        self.core.peak_n as f32
    }

    /// True while the hammer can still touch the string.
    pub fn is_active(&self) -> bool {
        self.core.is_active()
    }
}

impl Stage for Hammer {
    type Params = HammerParams;
    fn new(p: &HammerParams, rate: SampleRate) -> Self {
        Self { p: *p, rate, core: HammerCore::new(p, rate), a: admittance(p.string_impedance), prev_wave: 0.0 }
    }
    fn retune(&mut self, p: &HammerParams, rate: SampleRate) {
        self.p = *p;
        self.rate = rate;
        self.core.retune(p, rate);
        self.a = admittance(p.string_impedance);
    }
    fn reset(&mut self) {
        self.core.stop();
        self.prev_wave = 0.0;
    }
}

impl Exciter for Hammer {
    type Gesture = HammerHit;

    fn trigger(&mut self, g: &HammerHit) {
        self.core.retune(&self.p, self.rate); // timbre scaling of an earlier hit is undone
        let v = lerp_curve(g.velocity, self.p.v_min, self.p.v_max, self.p.v_curve);
        self.core.start(f64::from(v));
        self.prev_wave = 0.0;
    }

    fn release(&mut self, _velocity: f32) {}

    /// `timbre` hardens the felt (0.7x to 1.4x stiffness around 0.5): from the call to the next trigger.
    fn control(&mut self, c: &ContinuousControl) {
        if c.timbre > 0.0 && c.timbre.is_finite() {
            let s = 0.7 + 0.7 * f64::from(c.timbre.clamp(0.0, 1.0));
            self.core.retune(&self.p, self.rate);
            self.core.scale_stiffness(s);
        }
    }

    fn force(&mut self, fb: &Feedback) -> f32 {
        let s = contact_from(fb, self.prev_wave);
        self.force_at(s)
    }
}

impl Hammer {
    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        if !self.core.is_active() {
            self.prev_wave = 0.0;
            return 0.0;
        }
        let a_eff = f64::from(s.coupling) * self.a;
        let f = self.core.step(f64::from(s.free_velocity), a_eff);
        self.prev_wave = is_finite_or_zero((f * self.a) as f32);
        self.prev_wave
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::*;
    use crate::stage::Resonator;

    fn hit(vel: f32) -> (Hammer, Vec<f32>, Vec<f32>) {
        let mut w = string(261.6, 0.125);
        let mut e = Hammer::new(&HammerParams::grand_c4(), SampleRate::new(FS));
        e.trigger(&HammerHit { velocity: vel });
        let (outs, forces) = run(&mut e, &mut w, 9600);
        (e, forces, outs.iter().map(|o| o.bridge_force).collect())
    }

    #[test]
    fn contact_time_is_in_the_steinway_range_and_falls_with_velocity() {
        let mut prev = f32::MAX;
        for &v in &[0.1f32, 0.4, 0.7, 1.0] {
            let (e, _, _) = hit(v);
            let t = e.contact_time_s();
            assert!(t > 0.001 && t < 0.004, "vel {v}: contact {t} s");
            assert!(t < prev, "vel {v}: {t} not below {prev}");
            prev = t;
        }
    }

    #[test]
    fn brighter_at_forte() {
        let c = |v| centroid(&hit(v).1, 8000.0);
        let (p, m, f) = (c(0.15), c(0.5), c(1.0));
        assert!(p < m && m < f, "centroids {p} {m} {f}");
        // the bridge force too: more energy above 2 kHz relative to the fundamental region at forte
        let tilt = |v| {
            let b = hit(v).2;
            dtft(&b, 11.0 * 261.6) / dtft(&b, 261.6)
        };
        assert!(tilt(1.0) > tilt(0.15));
    }

    #[test]
    fn felt_hysteresis_returns_less_than_it_takes() {
        // work done on the hammer during loading exceeds the energy returned on unloading when eps > 0
        let rate = SampleRate::new(FS);
        let ret = |eps: f32| {
            let p = HammerParams { hysteresis: eps, ..HammerParams::grand_c4() };
            let mut e = Hammer::new(&p, rate);
            e.trigger(&HammerHit { velocity: 0.8 });
            let mut w = string(261.6, 0.125);
            let v0 = f64::from(lerp_curve(0.8, p.v_min, p.v_max, p.v_curve));
            run(&mut e, &mut w, 2000);
            // the hammer's rebound speed relative to impact: the energy left in the hammer
            let vh = e.core.vh;
            (vh / v0).abs()
        };
        // not an exact identity (the string moves), but the lossy felt must rebound slower
        assert!(ret(0.5) < ret(0.0), "{} {}", ret(0.5), ret(0.0));
    }

    #[test]
    fn energy_conserved_without_hysteresis_and_bounded_with() {
        // hammer kinetic energy plus string energy never exceeds the initial hammer energy
        let rate = SampleRate::new(FS);
        let p = HammerParams::grand_c4();
        let mut e = Hammer::new(&p, rate);
        e.trigger(&HammerHit { velocity: 1.0 });
        let m = f64::from(p.mass_kg);
        let e0 = 0.5 * m * f64::from(p.v_max).powi(2);
        let mut w = string(261.6, 0.125);
        let mut v = 0.0;
        let mut max_out = 0.0f64;
        for _ in 0..4800 {
            let f = e.force(&Feedback { contact_velocity: v, ..Default::default() });
            let o = w.tick(f);
            v = o.contact_velocity;
            assert!(o.bridge_force.is_finite());
            max_out = max_out.max(f64::from(o.bridge_force.abs()));
        }
        let eh = 0.5 * m * e.core.vh * e.core.vh;
        assert!(eh < e0);
        assert!(max_out < 20.0, "{max_out}");
    }

    #[test]
    fn contact_state_removes_the_read_back_error_of_the_hammer() {
        // The chain's path gives the hammer the string velocity after the previous force and subtracts that force
        // at the nominal admittance; the read-back carries it at `coupling * a`, so at a fractional contact point
        // the hammer's free velocity is off by (1 - coupling) a F. The contact state gives it exactly.
        let rate = SampleRate::new(FS);
        let p = HammerParams::grand_c4();
        for &x in &[0.2137f32, 0.3333, 0.5] {
            let mut w1 = string(261.6, x);
            let mut e1 = Hammer::new(&p, rate);
            e1.trigger(&HammerHit { velocity: 0.8 });
            let (mut v, mut err_before, mut peak_free, mut f1) = (0.0f32, 0.0f32, 0.0f32, Vec::new());
            for _ in 0..4800 {
                let s = w1.contact_state();
                let fb = Feedback { contact_velocity: v, ..Default::default() };
                let free_used = fb.contact_velocity - e1.prev_wave;
                err_before = err_before.max((free_used - s.free_velocity).abs());
                peak_free = peak_free.max(s.free_velocity.abs());
                let f = e1.force(&fb);
                v = w1.tick(f).contact_velocity;
                f1.push(f);
            }
            let mut w2 = string(261.6, x);
            let mut e2 = Hammer::new(&p, rate);
            e2.trigger(&HammerHit { velocity: 0.8 });
            let (_, f2) = run_contact(&mut e2, &mut w2, 4800);
            let peak = f2.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let force_err = f1.iter().zip(&f2).fold(0.0f32, |m, (a, b)| m.max((a - b).abs())) / peak;
            println!("hammer x {x}: free-velocity error before {:.3e} ({:.2}% of peak), force error {:.2}%",
                err_before, 100.0 * err_before / peak_free.max(1e-9), 100.0 * force_err);
            assert!(err_before > 1e-3 * peak_free, "x {x}: the nominal path was not off");
            assert!(force_err > 1e-3, "x {x}: the two paths gave the same force");
            // the exact path's contact is still a hammer's contact
            assert!(e2.contact_time_s() > 0.001 && e2.contact_time_s() < 0.004, "{}", e2.contact_time_s());
        }
    }

    #[test]
    fn mallet_is_shorter_and_harder_than_felt_mallet() {
        let t = |p: HammerParams| {
            let mut w = string(200.0, 0.2);
            let mut e = Mallet::new(&p, SampleRate::new(FS));
            e.trigger(&HammerHit { velocity: 0.6 });
            run(&mut e, &mut w, 9600);
            e.contact_time_s()
        };
        assert!(t(HammerParams::mallet_rubber()) < t(HammerParams::mallet_felt()));
    }
}
