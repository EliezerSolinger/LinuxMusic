//! Pick / plectrum: a spring-stiff tip that drags the string sideways at speed `v_p`, then slips off.
//!
//! The tip's position `y_p` advances at the pick speed; the force is a one-sided spring on the gap between the
//! tip and the string, `F = fade k (y_p - y_s)` (`y_s` the string displacement at the contact point, integrated
//! from the contact velocity, `v_s = v_free + a F` solved implicitly so a very stiff tip is stable). When the tip
//! has travelled `travel_m` the string slips off: `fade` falls to 0 over the release time, the *release snap*.
//!
//! * `stiffness`: a soft tip (below the string's own stiffness at the contact) is a spring in series with the
//!   string: it sags, passes less force and a softer pulse; a stiff tip delivers the string's full restoring force.
//! * `angle` (gesture, `0..=1`): 0 is a flat tip that lets go at once (bright click), 1 is a tip that rolls off
//!   the string over `release_max_s` (mellow). It scales the release time between `release_min_s` and
//!   `release_max_s`.
//!
//! The pick pushes the string in the positive direction; the sign is the caller's (the slap uses it to pull a string
//! away from the fingerboard).

use super::{admittance, lerp_curve, raised_cosine};
use crate::numeric::is_finite_or_zero;
use crate::rate::SampleRate;
use super::contact_from;
use crate::stage::ContactState;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};

/// Constants of a pick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickParams {
    /// Tip contact stiffness, N/m.
    pub stiffness: f32,
    /// How far the tip drags the string before it slips, metres.
    pub travel_m: f32,
    /// Pick speed at velocity 0, m/s.
    pub speed_min: f32,
    /// Pick speed at velocity 1, m/s.
    pub speed_max: f32,
    /// Release time at angle 0 (snap), seconds.
    pub release_min_s: f32,
    /// Release time at angle 1, seconds.
    pub release_max_s: f32,
    /// The tip takes this long to come into full contact (its own compliance), seconds.
    pub engage_s: f32,
    /// Share of `travel_m` dragged at velocity 0 (a harder pluck drags farther, so it is louder).
    pub soft_travel: f32,
    /// String impedance `sqrt(T mu)`, kg/s.
    pub string_impedance: f32,
    /// Sticking time (how long the tip drags the string before it slips) at velocity 0 and at velocity 1, seconds.
    /// When `stick_s[0] > 0` the drag speed is `travel / sticking time`, so the *travel* is what grows with the
    /// velocity (`soft_travel` to 1 of `travel_m`) and the sticking time is its own control; `[0, 0]` keeps the
    /// drag speeds `speed_min`..`speed_max` (the time then shrinks as the speed grows).
    pub stick_s: [f32; 2],
}

impl Default for PickParams {
    fn default() -> Self {
        Self {
            stiffness: 4.0e4,
            travel_m: 0.002,
            speed_min: 0.15,
            speed_max: 1.0,
            release_min_s: 0.00003,
            release_max_s: 0.003,
            engage_s: 0.0005,
            soft_travel: 0.35,
            string_impedance: 0.5,
            stick_s: [0.0, 0.0],
        }
    }
}

impl PickParams {
    /// A bass plectrum calibrated to the Precision rig's pickup. Sticking is the same at every velocity (the drag
    /// of a plectrum lasts 8 to 15 ms whatever the loudness: Chadefaux et al. 2012 and the study's section 2; 15 ms,
    /// the end of that range, because 8 and 11 ms left the drag as a 9 to 13 ms ramp ahead of the strike where the
    /// recordings rise in 3 to 4 ms) and the *travel* grows with the velocity: 2.5 mm at velocity 1, 30 % of it at velocity 0 (the harder the stroke,
    /// the farther the string is pulled before it slips off, so the louder). The release is the snap of a hard tip:
    /// 0.3 ms flat to 0.6 ms angled (the guitar value in the same source is 0.4 ms). Velocity 0.7 peaks near
    /// 0.5 V on the Precision pickup (`examples/bass_precision_v0 --calibrate`). Targets for level and brightness
    /// are fitted to IDMT-SMT-Bass (`--measure`), the drag and release times to the literature; see the notes in
    /// the sweep record `docs/baixo-lm-reference-measurements.md`.
    pub fn bass_pick() -> Self {
        Self {
            travel_m: 0.0025,
            soft_travel: 0.3,
            stick_s: [0.015, 0.015],
            release_min_s: 0.0003,
            release_max_s: 0.0006,
            ..Self::default()
        }
    }

    /// The same constants for a string of impedance `z` (kg/s, `sqrt(T mu)`; see
    /// `components::StringSet::impedance_at`).
    pub fn with_impedance(self, z: f32) -> Self {
        Self { string_impedance: z, ..self }
    }
}

/// A note-on of the pick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickHit {
    /// Velocity `0..=1`.
    pub velocity: f32,
    /// Pick angle `0..=1` (0 flat and bright, 1 angled and mellow).
    pub angle: f32,
}

/// The pick core, handed the string's free velocity, returns newton.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PickCore {
    k: f64,
    travel: f64,
    travel_now: f64,
    engage: f64,
    soft_travel: f64,
    /// Force exponent of the contact (1: a linear spring) and damping on the compression rate, N s/m
    exponent: f64,
    damping: f64,
    a: f64,
    dt: f64,
    rel_min: f64,
    rel_max: f64,
    // state
    yp: f64,
    ys: f64,
    speed: f64,
    rel_time: f64,
    released_at: f64,
    age: f64,
    active: bool,
}

impl PickCore {
    pub(crate) fn new(p: &PickParams, rate: SampleRate) -> Self {
        let mut c = Self {
            k: 0.0,
            travel: 0.0,
            travel_now: 0.0,
            engage: 0.0,
            soft_travel: 0.35,
            exponent: 1.0,
            damping: 0.0,
            a: 1.0,
            dt: 0.0,
            rel_min: 0.0,
            rel_max: 0.0,
            yp: 0.0,
            ys: 0.0,
            speed: 0.0,
            rel_time: 0.0,
            released_at: -1.0,
            age: 0.0,
            active: false,
        };
        c.retune(p, rate);
        c
    }
    pub(crate) fn retune(&mut self, p: &PickParams, rate: SampleRate) {
        self.k = f64::from(p.stiffness.max(1.0));
        self.travel = f64::from(p.travel_m.max(1e-5));
        self.engage = f64::from(p.engage_s.max(0.0));
        self.soft_travel = f64::from(p.soft_travel.clamp(0.0, 1.0));
        self.a = admittance(p.string_impedance);
        self.dt = 1.0 / rate.hz_f64();
        self.rel_min = f64::from(p.release_min_s.max(0.0));
        self.rel_max = f64::from(p.release_max_s.max(p.release_min_s));
    }
    /// A nonlinear, damped contact (the fingertip's flesh): `F = k x^exponent + damping * (compression rate)`.
    pub(crate) fn set_flesh(&mut self, exponent: f64, damping: f64) {
        self.exponent = exponent.clamp(1.0, 3.0);
        self.damping = damping.max(0.0);
    }
    /// The drag distance of a stroke of velocity `vel`, metres.
    pub(crate) fn travel_at(&self, vel: f64) -> f64 {
        self.travel * (self.soft_travel + (1.0 - self.soft_travel) * vel.clamp(0.0, 1.0))
    }
    pub(crate) fn start(&mut self, speed: f64, angle: f64, vel: f64) {
        self.travel_now = self.travel_at(vel);
        self.yp = 0.0;
        self.ys = 0.0;
        self.speed = speed;
        self.rel_time = self.rel_min + (self.rel_max - self.rel_min) * angle.clamp(0.0, 1.0);
        self.released_at = -1.0;
        self.age = 0.0;
        self.active = true;
    }
    pub(crate) fn stop(&mut self) {
        self.active = false;
    }
    pub(crate) fn is_active(&self) -> bool {
        self.active
    }
    /// One sample against the string's free velocity `v_free`; `a_eff` is the contact's admittance (`coupling *
    /// a`, see `ContactState`): the string's displacement under the hook integrates the velocity after this force.
    pub(crate) fn step(&mut self, v_free: f64, a_eff: f64) -> f64 {
        if !self.active {
            return 0.0;
        }
        let dt = self.dt;
        if self.released_at < 0.0 {
            self.yp += self.speed * dt;
            if self.yp >= self.travel_now {
                self.yp = self.travel_now;
                self.released_at = self.age;
            }
        }
        let fade = if self.released_at < 0.0 {
            1.0
        } else {
            let t = self.age - self.released_at;
            if t >= self.rel_time || self.rel_time <= dt {
                0.0
            } else {
                // 1 -> 0 over the release time (the falling half of a raised cosine)
                raised_cosine(t + self.rel_time, 2.0 * self.rel_time)
            }
        };
        self.age += dt;
        let engage = if self.engage > 0.0 && self.age < self.engage {
            0.5 * (1.0 - libm::cos(core::f64::consts::PI * self.age / self.engage))
        } else {
            1.0
        };
        let kk = self.k * fade * engage;
        let d = self.yp - self.ys - dt * v_free;
        let f = if self.exponent == 1.0 && self.damping == 0.0 {
            if kk > 0.0 && d > 0.0 { kk * d / (1.0 + kk * dt * a_eff) } else { 0.0 }
        } else {
            self.flesh_force(kk, fade, d, v_free, a_eff, released_now_speed(self.released_at, self.speed))
        };
        self.ys += dt * (v_free + a_eff * f);
        if fade == 0.0 && self.released_at >= 0.0 {
            self.active = false;
        }
        f
    }
}

/// The pad's approach speed: the finger moves until it has dragged its travel, then it rests.
fn released_now_speed(released_at: f64, speed: f64) -> f64 {
    if released_at < 0.0 { speed } else { 0.0 }
}

impl PickCore {
    /// The implicit force of a Hertz contact with damping: `F = kk x^e + c (v_p - v_s)`, `x = d - dt a F` the gap
    /// after the force and `v_s = v_free + a F` the string's velocity after it. Newton from `F = 0`; the left side
    /// is concave and increasing in `F`, so the iterates climb to the root without overshooting. One-sided: no pull.
    fn flesh_force(&self, kk: f64, fade: f64, d: f64, v_free: f64, a_eff: f64, v_p: f64) -> f64 {
        if kk <= 0.0 {
            return 0.0;
        }
        let (e, c, dt) = (self.exponent, self.damping * fade, self.dt);
        let at = |f: f64| {
            let x = (d - dt * a_eff * f).max(0.0);
            let g = f - (kk * x.powf(e) + c * (v_p - v_free - a_eff * f));
            let dg = 1.0 + if x > 0.0 { kk * e * x.powf(e - 1.0) * dt * a_eff } else { 0.0 } + c * a_eff;
            (g, dg)
        };
        let mut f = 0.0;
        for _ in 0..6 {
            let (g, dg) = at(f);
            if g.abs() < 1e-9 {
                break;
            }
            f -= g / dg;
            if f < 0.0 {
                return 0.0;
            }
        }
        f.max(0.0)
    }
}

/// The plectrum exciter.
#[derive(Clone, Copy, Debug)]
pub struct Pick {
    p: PickParams,
    core: PickCore,
    a: f64,
    prev_wave: f32,
    /// +1 for a down-stroke, -1 for an up-stroke: the tip drags the string the other way (the problem mirrored).
    sign: f64,
}

impl Stage for Pick {
    type Params = PickParams;
    fn new(p: &PickParams, rate: SampleRate) -> Self {
        Self { p: *p, core: PickCore::new(p, rate), a: admittance(p.string_impedance), prev_wave: 0.0, sign: 1.0 }
    }
    fn retune(&mut self, p: &PickParams, rate: SampleRate) {
        self.p = *p;
        self.core.retune(p, rate);
        self.a = admittance(p.string_impedance);
    }
    fn reset(&mut self) {
        self.core.stop();
        self.prev_wave = 0.0;
    }
}

impl Exciter for Pick {
    type Gesture = PickHit;
    fn trigger(&mut self, g: &PickHit) {
        let v = if self.p.stick_s[0] > 0.0 {
            // the sticking time is the control: speed = travel / time
            let t = lerp_curve(g.velocity, self.p.stick_s[0], self.p.stick_s[1], 1.0).max(1e-4);
            (self.core.travel_at(f64::from(g.velocity)) / f64::from(t)) as f32
        } else {
            lerp_curve(g.velocity, self.p.speed_min, self.p.speed_max, 1.0)
        };
        self.core.start(f64::from(v), f64::from(g.angle), f64::from(g.velocity));
        self.prev_wave = 0.0;
    }
    fn release(&mut self, _velocity: f32) {}
    fn control(&mut self, _c: &ContinuousControl) {}
    fn force(&mut self, fb: &Feedback) -> f32 {
        let s = contact_from(fb, self.prev_wave);
        self.force_at(s)
    }
}

impl Pick {
    /// The direction of the next stroke: `up` drags the string the opposite way to a down-stroke (the contact angle and
    /// the polarisation of the string's motion differ between the two). Set it before [`Exciter::trigger`].
    pub fn set_up(&mut self, up: bool) {
        self.sign = if up { -1.0 } else { 1.0 };
    }

    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        if !self.core.is_active() {
            self.prev_wave = 0.0;
            return 0.0;
        }
        let a_eff = f64::from(s.coupling) * self.a;
        // the up-stroke is the mirror image of the down-stroke: the tip, the string's velocity and the force all flip
        let f = self.core.step(self.sign * f64::from(s.free_velocity), a_eff);
        self.prev_wave = is_finite_or_zero((self.sign * f * self.a) as f32);
        self.prev_wave
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::*;

    /// The force the pick gave the string (the pulse whose spectrum is the pick's brightness).
    fn play(p: &PickParams, angle: f32, vel: f32) -> Vec<f32> {
        let mut w = string(110.0, 0.12);
        let mut e = Pick::new(p, SampleRate::new(FS));
        e.trigger(&PickHit { velocity: vel, angle });
        run(&mut e, &mut w, 4800).1
    }

    #[test]
    fn angle_sets_brightness() {
        let p = PickParams::default();
        let flat = play(&p, 0.0, 0.8);
        let angled = play(&p, 1.0, 0.8);
        let tilt = |x: &[f32]| dtft(x, 2000.0) / dtft(x, 200.0);
        assert!(tilt(&flat) > 1.5 * tilt(&angled), "{} {}", tilt(&flat), tilt(&angled));
        assert!(centroid(&flat, 6000.0) > centroid(&angled, 6000.0));
    }

    #[test]
    fn soft_tip_passes_less_force_and_pick_lets_go() {
        let soft = PickParams { stiffness: 1.5e3, ..PickParams::default() };
        let hard = PickParams { stiffness: 2.0e5, ..PickParams::default() };
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak(&play(&soft, 0.0, 0.8)) < 0.7 * peak(&play(&hard, 0.0, 0.8)));
        // after the release the force is exactly zero (the pick is off the string)
        let mut e = Pick::new(&PickParams::default(), SampleRate::new(FS));
        let mut w = string(110.0, 0.12);
        e.trigger(&PickHit { velocity: 1.0, angle: 0.5 });
        let (_, f) = run(&mut e, &mut w, 4800);
        assert!(f[4000..].iter().all(|&x| x == 0.0));
        assert!(f.iter().any(|&x| x != 0.0));
    }

    #[test]
    fn bass_pick_sticks_the_same_time_at_every_velocity_and_travel_grows() {
        let p = PickParams::bass_pick().with_impedance(1.9);
        // the force is on while the tip drags (then the release): its length is the sticking time plus the release
        let len = |vel: f32| {
            let mut w = string(55.0, 0.09);
            let mut e = Pick::new(&p, SampleRate::new(FS));
            e.trigger(&PickHit { velocity: vel, angle: 0.6 });
            let f = run(&mut e, &mut w, 4800).1;
            let peak = f.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            (f.iter().rposition(|v| v.abs() > 1e-6 * peak).unwrap_or(0) as f32 / FS, peak)
        };
        let (t_soft, f_soft) = len(0.2);
        let (t_hard, f_hard) = len(1.0);
        assert!((0.008..0.020).contains(&t_soft) && (0.008..0.020).contains(&t_hard), "{t_soft} {t_hard}");
        assert!((t_soft - t_hard).abs() < 0.15 * t_hard, "sticking {t_soft} s soft, {t_hard} s hard");
        assert!(f_hard > 1.5 * f_soft, "the travel grows with the velocity: {f_soft} {f_hard}");
    }

    #[test]
    fn bass_pick_releases_in_the_guitar_range() {
        let p = PickParams::bass_pick();
        assert!((0.0003..=0.0006).contains(&p.release_min_s) && (0.0003..=0.0006).contains(&p.release_max_s));
        assert!(p.stick_s[0] >= 0.008 && p.stick_s[1] <= 0.015);
    }

    #[test]
    fn louder_with_velocity() {
        let p = PickParams::default();
        let e = |v| play(&p, 0.3, v).iter().map(|x| x * x).sum::<f32>();
        assert!(e(1.0) > 1.5 * e(0.3), "{} {}", e(1.0), e(0.3));
    }
}
