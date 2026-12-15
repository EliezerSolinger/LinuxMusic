//! Bow friction (docs 4.9): the McIntyre-Schumacher-Woodhouse friction curve with the Smith implicit solve.
//!
//! The bow moves at speed `v_b` and presses with the normal force `N`. The friction force on the string is
//! `F = -N mu(D)` with the relative velocity `D = v_s - v_b` and the curve (Woodhouse hyperbolic)
//!
//! ```text
//!   mu(D) = sign(D) ( mu_d + (mu_s - mu_d) v0 / (v0 + |D|) )
//! ```
//!
//! falling from the static coefficient `mu_s` at `D = 0` to the dynamic `mu_d`: the negative slope is what
//! drives the string. The string answers with its admittance, `v_s = v_free + a F` (`a = 1 / (2Z)`), so each
//! sample the force is the solution of one scalar equation:
//!
//! * if the string can be held to the bow, `|v_free - v_b| / a <= mu_s N`: **stick**, `F = -(v_free - v_b)/a`,
//!   `D = 0`;
//! * else **slip**: the largest root `d = |D|` of the convex `h(d) = d - |D0| + a N m(d)` (`m` the curve), found
//!   by Newton from `d = |D0|` (monotone, at most 12 steps, bounded), `F = -sign(D0) N m(d)`.
//!
//! The ratio of the two branches is the Schelleng diagram: the Helmholtz motion (one stick and one slip per
//! period) exists for `F_min < N < F_max`, `F_max = 2 Z v_b / ((mu_s - mu_d) beta)`, `beta` the bow position as a
//! fraction from the bridge (the resonator's excitation point: the position control belongs to the string).
//!
//! The bow attacks and releases with a smooth ramp (`attack_s`, `release_s`) so a stroke does not start with a
//! click, and the continuous `pressure` multiplies the bow force by `1 + pressure`.

use super::admittance;
use crate::numeric::is_finite_or_zero;
use crate::rate::SampleRate;
use super::contact_from;
use crate::stage::ContactState;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};

/// Constants of the bow and its rosin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BowParams {
    /// Static friction coefficient.
    pub mu_static: f32,
    /// Dynamic (sliding) friction coefficient.
    pub mu_dynamic: f32,
    /// Speed over which the coefficient falls from static to dynamic, m/s.
    pub v0: f32,
    /// String impedance `sqrt(T mu)`, kg/s.
    pub string_impedance: f32,
    /// Ramp of the force and speed at the start of a stroke, seconds.
    pub attack_s: f32,
    /// Ramp-down after `release`, seconds.
    pub release_s: f32,
}

impl Default for BowParams {
    fn default() -> Self {
        Self {
            mu_static: 0.8,
            mu_dynamic: 0.35,
            v0: 0.1,
            string_impedance: 0.3,
            attack_s: 0.03,
            release_s: 0.08,
        }
    }
}

/// A bow stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BowStroke {
    /// Bow speed, m/s (0.05 to 1 for a violin).
    pub speed_mps: f32,
    /// Bow normal force, newton (0.05 to 2).
    pub force_n: f32,
}

/// The bow exciter.
#[derive(Clone, Copy, Debug)]
pub struct Bow {
    p: BowParams,
    a: f64,
    dt: f64,
    speed: f64,
    force: f64,
    pressure: f64,
    env: f64,
    attack_step: f64,
    release_step: f64,
    releasing: bool,
    active: bool,
    prev_wave: f32,
    /// True when the last sample stuck.
    sticking: bool,
}

impl Bow {
    /// Friction curve at relative speed `d >= 0`.
    #[inline]
    fn m(&self, d: f64) -> f64 {
        let md = f64::from(self.p.mu_dynamic);
        let ms = f64::from(self.p.mu_static);
        let v0 = f64::from(self.p.v0).max(1e-6);
        md + (ms - md) * v0 / (v0 + d)
    }

    /// The friction force on the string in newton for the given free string velocity, bow speed and normal
    /// force, the contact admittance being `a_eff` (`coupling * a`, see `ContactState`). Returns `(F, stuck)`.
    pub fn solve(&self, v_free: f64, vb: f64, n: f64, a_eff: f64) -> (f64, bool) {
        let d0 = v_free - vb;
        let ms = f64::from(self.p.mu_static);
        if d0.abs() <= a_eff * ms * n {
            return (-d0 / a_eff, true);
        }
        let ad0 = d0.abs();
        let v0 = f64::from(self.p.v0).max(1e-6);
        let dmu = f64::from(self.p.mu_static - self.p.mu_dynamic);
        let an = a_eff * n;
        let mut d = ad0;
        for _ in 0..12 {
            let m = self.m(d);
            let h = d - ad0 + an * m;
            let hp = 1.0 - an * dmu * v0 / ((v0 + d) * (v0 + d));
            if hp <= 1e-9 {
                break;
            }
            let nd = (d - h / hp).clamp(0.0, ad0);
            let done = (nd - d).abs() < 1e-10 * (1.0 + d);
            d = nd;
            if done {
                break;
            }
        }
        (-d0.signum() * n * self.m(d), false)
    }

    /// True if the last sample was in the stick phase.
    pub fn is_sticking(&self) -> bool {
        self.sticking
    }

    /// Current bow speed after the ramp, m/s.
    pub fn bow_speed(&self) -> f32 {
        (self.speed * self.env) as f32
    }
}

impl Stage for Bow {
    type Params = BowParams;
    fn new(p: &BowParams, rate: SampleRate) -> Self {
        let mut b = Self {
            p: *p,
            a: admittance(p.string_impedance),
            dt: 1.0 / rate.hz_f64(),
            speed: 0.0,
            force: 0.0,
            pressure: 0.0,
            env: 0.0,
            attack_step: 0.0,
            release_step: 0.0,
            releasing: false,
            active: false,
            prev_wave: 0.0,
            sticking: false,
        };
        b.retune(p, rate);
        b
    }
    fn retune(&mut self, p: &BowParams, rate: SampleRate) {
        self.p = *p;
        self.a = admittance(p.string_impedance);
        self.dt = 1.0 / rate.hz_f64();
        self.attack_step = self.dt / f64::from(p.attack_s.max(1e-4));
        self.release_step = self.dt / f64::from(p.release_s.max(1e-4));
    }
    fn reset(&mut self) {
        self.active = false;
        self.env = 0.0;
        self.releasing = false;
        self.prev_wave = 0.0;
        self.sticking = false;
    }
}

impl Exciter for Bow {
    type Gesture = BowStroke;
    fn trigger(&mut self, g: &BowStroke) {
        self.speed = f64::from(if g.speed_mps.is_finite() { g.speed_mps } else { 0.0 });
        self.force = f64::from(if g.force_n.is_finite() { g.force_n.max(0.0) } else { 0.0 });
        self.env = 0.0;
        self.releasing = false;
        self.active = true;
        self.prev_wave = 0.0;
    }
    fn release(&mut self, _velocity: f32) {
        self.releasing = true;
    }
    fn control(&mut self, c: &ContinuousControl) {
        self.pressure = if c.pressure.is_finite() { f64::from(c.pressure.clamp(0.0, 1.0)) } else { 0.0 };
    }
    fn force(&mut self, fb: &Feedback) -> f32 {
        let s = contact_from(fb, self.prev_wave);
        self.force_at(s)
    }
}

impl Bow {
    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        if !self.active {
            return 0.0;
        }
        if self.releasing {
            self.env -= self.release_step;
            if self.env <= 0.0 {
                self.active = false;
                self.env = 0.0;
                self.prev_wave = 0.0;
                return 0.0;
            }
        } else if self.env < 1.0 {
            self.env = (self.env + self.attack_step).min(1.0);
        }
        // smooth (cosine) ramp
        let e = 0.5 * (1.0 - libm::cos(core::f64::consts::PI * self.env));
        let vb = self.speed * e;
        let n = self.force * (1.0 + self.pressure) * e;
        let a_eff = f64::from(s.coupling) * self.a;
        let (f, stuck) = self.solve(f64::from(s.free_velocity), vb, n, a_eff);
        self.sticking = stuck;
        self.prev_wave = is_finite_or_zero((f * self.a) as f32);
        self.prev_wave
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::*;
    use crate::stage::Resonator;

    /// Plays a stroke on a 440 Hz string, bow at `beta` from the bridge; returns the contact velocity and the
    /// bridge force of the second half (steady state), and the fraction of samples stuck to the bow.
    fn stroke(force: f32, speed: f32, beta: f32) -> (Vec<f32>, Vec<f32>, f32) {
        let mut w = string(440.0, beta);
        let mut e = Bow::new(&BowParams::default(), SampleRate::new(FS));
        e.trigger(&BowStroke { speed_mps: speed, force_n: force });
        let (mut cv, mut bf) = (Vec::new(), Vec::new());
        let mut stuck = 0usize;
        let total = 48_000;
        for i in 0..total {
            // the chain's path: the friction is solved against the string's exact contact state of this sample (the
            // plain `Exciter::force` reads the contact back one sample late, an unmodelled delay in a loop whose
            // friction is negative-slope: it chatters at the top of the band once the string is lossless there)
            let f = e.force_at(w.contact_state());
            let o = w.tick(f);
            let v = o.contact_velocity;
            if i >= total / 2 {
                cv.push(v);
                bf.push(o.bridge_force);
                stuck += usize::from(e.is_sticking());
            }
        }
        (cv, bf, stuck as f32 / (total / 2) as f32)
    }

    /// Autocorrelation at a lag of one period over the signal, normalised.
    fn periodicity(x: &[f32], period: f64) -> f64 {
        let lag = period.round() as usize;
        let (mut num, mut den) = (0.0f64, 0.0f64);
        for i in 0..x.len() - lag {
            num += f64::from(x[i]) * f64::from(x[i + lag]);
            den += f64::from(x[i]) * f64::from(x[i]);
        }
        num / den.max(1e-30)
    }

    #[test]
    fn helmholtz_motion_in_the_schelleng_region() {
        // (bow speed, bow position, bow force) inside the region (Schelleng: F grows with the speed)
        for &(speed, beta, force) in &[(0.2f32, 0.1f32, 0.2f32), (0.4, 0.1, 0.4), (0.3, 0.14, 0.4)] {
            let (cv, bf, stuck) = stroke(force, speed, beta);
            // stick-slip: stuck to the bow for most of the period (the loss filter rounds the corners)
            assert!(stuck > 0.6, "speed {speed} beta {beta}: stuck {stuck}, ideal {}", 1.0 - beta);
            // the string velocity at the bow: v_b in the stick, a violent reverse slip, no overshoot
            let mn = cv.iter().cloned().fold(f32::MAX, f32::min);
            let mx = cv.iter().cloned().fold(f32::MIN, f32::max);
            assert!(mn < -4.0 * speed && mx < 4.0 * speed, "range {mn} {mx} for v_b {speed}");
            // the period is the string's: the motion repeats at f0 and the strongest line is a harmonic of f0
            let p = periodicity(&cv, f64::from(FS) / 440.0);
            assert!(p > 0.9, "periodicity {p}");
            // the lines of the bridge force: the fundamental's own line (within 25 cents of the string's pitch), and the
            // strongest line anywhere, which must be a harmonic of the fundamental's line (a locked, periodic motion
            // has harmonic lines; a bowed string sounds a few cents off the string's own pitch, so the harmonics are
            // those of the measured line, not of 440 Hz exactly: the old test asked 1.5 Hz at the fifth, 2 cents)
            let peak_near = |lo: f64, hi: f64| {
                let (mut best, mut f) = ((0.0, 0.0), lo);
                while f <= hi {
                    let m = dtft(&bf, f);
                    if m > best.1 {
                        best = (f, m);
                    }
                    f += 0.25;
                }
                best
            };
            let f0 = peak_near(440.0 * 0.985, 440.0 * 1.015);
            let cents = 1200.0 * (f0.0 / 440.0).log2();
            assert!(cents.abs() < 25.0, "the bowed string sounds {cents:+.1} cents off its pitch");
            let top = peak_near(100.0, 3000.0);
            let k = (top.0 / f0.0).round();
            assert!(k >= 1.0 && (top.0 - k * f0.0).abs() < 1.0, "strongest line at {} Hz is not a harmonic of the fundamental's line at {} Hz", top.0, f0.0);
        }
    }

    #[test]
    fn schelleng_corners() {
        // below F_min the string only slips (little stick, F ~ 0.25 v); above F_max the stick-slip cycle is lost
        // (F ~ 15 v); between them (F ~ v) it is a Helmholtz cycle. Measured for two speeds.
        for &speed in &[0.2f32, 0.4] {
            let low = stroke(0.25 * speed, speed, 0.1).2;
            let mid = stroke(1.0 * speed, speed, 0.1).2;
            let (cv_hi, _, stuck_hi) = stroke(15.0 * speed, speed, 0.1);
            let hi = periodicity(&cv_hi, f64::from(FS) / 440.0);
            assert!(low < 0.5 && mid > 0.6, "speed {speed}: low {low} mid {mid}");
            // above F_max the stick-slip cycle is lost: either the motion is aperiodic (raucous) or, with the friction
            // solved exactly against the string's contact state, the bow holds the string and it never slips again
            // (a choked note: stuck for the whole window, the velocity at the bow pinned at the bow's, no cycle at
            // all; its autocorrelation of a constant is 1, which is not a periodic motion)
            assert!(stuck_hi > 0.98 || hi < 0.85, "speed {speed}: high force: stuck {stuck_hi}, periodicity {hi}");
        }
    }

    #[test]
    fn solver_conserves_the_branches() {
        let e = Bow::new(&BowParams::default(), SampleRate::new(FS));
        // stick when the string can be held
        let (f, stuck) = e.solve(0.1, 0.12, 1.0, e.a);
        assert!(stuck && f > 0.0);
        // slip: the force has the sign that drags the string toward the bow and a magnitude at most mu_s N
        for &v_free in &[-3.0f64, -2.0, 2.5, 4.0] {
            let (f, stuck) = e.solve(v_free, 0.2, 1.0, e.a);
            assert!(!stuck);
            assert!(f.abs() <= 0.8 + 1e-9);
            assert_eq!(f.signum(), -(v_free - 0.2).signum());
            // new relative velocity keeps the sign (never over-corrected)
            let d_new = v_free - 0.2 + e.a * f;
            assert!(d_new * (v_free - 0.2) > 0.0);
        }
    }

    #[test]
    fn release_fades_out() {
        let mut w = string(440.0, 0.1);
        let mut e = Bow::new(&BowParams::default(), SampleRate::new(FS));
        e.trigger(&BowStroke { speed_mps: 0.3, force_n: 0.5 });
        run(&mut e, &mut w, 24_000);
        e.release(0.0);
        run(&mut e, &mut w, 24_000);
        let (_, f) = run(&mut e, &mut w, 100);
        assert!(f.iter().all(|&x| x == 0.0));
    }
}
