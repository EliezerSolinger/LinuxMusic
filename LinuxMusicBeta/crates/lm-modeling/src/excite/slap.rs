//! Slap and pop (docs 4.7): the string against the fret / fingerboard, a penalty contact, plus the two gestures
//! that throw the string at it.
//!
//! * [`FretContact`] is the nonlinear contact alone: a rigid surface `gap_m` below the rest position of the
//!   string at the contact point; when the string's displacement `y` goes below `-gap` the penetration
//!   `d = -y - gap` gives the Hunt-Crossley force `F = K d^p (1 - alpha v)` (`v` the string velocity, so the
//!   contact is dissipative on the way in and never pulls the string, `F >= 0`). The displacement is integrated
//!   from the contact velocity (leaky, 50 ms, so it holds no DC); the force is solved implicitly with the string
//!   admittance, so the contact is stable at any stiffness and, being a one-sided spring with damping, passive:
//!   the string's energy never rises because of it. It is substepped locally (`oversample`, default 2).
//! * [`Slap`] throws the string at the fret with the thumb (a [`HammerCore`] in the opposite direction: a
//!   heavy, stiff impact) or, for the pop, pulls it away with a hooked finger ([`PickCore`], large travel and a
//!   snapped release) and lets it come back to hit the fret. The contact stays on for the whole note: the
//!   fret buzz after the strike and its decay are the contact working on the string's own motion.
//!
//! The contact point is the resonator's excitation point (displacement integrated from `contact_velocity`).

use super::hammer::{HammerCore, HammerParams};
use super::pick::{PickCore, PickParams};
use super::{admittance, lerp_curve};
use crate::numeric::is_finite_or_zero;
use crate::rate::SampleRate;
use super::contact_from;
use crate::stage::ContactState;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};

/// Constants of the string-fret contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FretParams {
    /// Distance of the fret below the string's rest position at the contact point, metres.
    pub gap_m: f32,
    /// Contact stiffness `K`, N / m^p.
    pub stiffness: f32,
    /// Contact exponent `p`.
    pub exponent: f32,
    /// Damping `alpha` of the Hunt-Crossley term, s/m.
    pub damping: f32,
    /// String impedance `sqrt(T mu)`, kg/s.
    pub string_impedance: f32,
    /// Local oversampling, `1..=8`.
    pub oversample: u8,
}

impl FretParams {
    /// The fret of a string of impedance `string_impedance` (`sqrt(T mu)`, kg/s).
    ///
    /// The gap is 1.7 mm, a bass's action near the upper frets. At 1.2 mm a hard slap on a high fret buzzed away its own
    /// sustain, so on keys 56 to 59 the hardest slap was quieter than a softer one; the velocity sweep over every key
    /// (`tests/velocity_monotone.rs`) now holds the choice. The contact is Hunt-Crossley with `K = 1e10` (peak
    /// penetration under 1 micron at 48 kHz; the earlier 1e7 sank 25 to 74 microns).
    ///
    /// There is no `Default`: a flat impedance guessed for every string made slaps sound alike across the neck, so the
    /// caller names the string (`StringSet::impedance_at`).
    pub fn for_string(string_impedance: f32) -> Self {
        Self { gap_m: 0.0017, stiffness: 1.0e10, exponent: 1.5, damping: 0.5, string_impedance, oversample: 2 }
    }
}

/// Leak of the displacement estimate. The velocity-wave string has a DC mode (a point displacement that never
/// returns to zero after a long pull, which a real fixed string cannot have); the leak removes it in ~50 ms.
const LEAK_S: f64 = 0.05;

/// The contact core.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FretCore {
    gap: f64,
    k: f64,
    p: f64,
    alpha: f64,
    a: f64,
    dt: f64,
    sub: u32,
    y: f64,
    /// Peak penetration since reset, metres.
    pub max_pen: f64,
    /// Samples (not substeps) in contact since reset.
    pub contact_samples: u64,
}

impl FretCore {
    pub(crate) fn new(p: &FretParams, rate: SampleRate) -> Self {
        let mut c = Self {
            gap: 0.0,
            k: 0.0,
            p: 1.5,
            alpha: 0.0,
            a: 1.0,
            dt: 0.0,
            sub: 2,
            y: 0.0,
            max_pen: 0.0,
            contact_samples: 0,
        };
        c.retune(p, rate);
        c
    }
    pub(crate) fn retune(&mut self, p: &FretParams, rate: SampleRate) {
        self.gap = f64::from(p.gap_m.max(0.0));
        self.k = f64::from(p.stiffness.max(1.0));
        self.p = f64::from(p.exponent.clamp(1.0, 4.0));
        self.alpha = f64::from(p.damping.max(0.0));
        self.a = admittance(p.string_impedance);
        self.sub = u32::from(p.oversample.clamp(1, 8));
        self.dt = 1.0 / (rate.hz_f64() * f64::from(self.sub));
    }
    pub(crate) fn clear(&mut self) {
        self.y = 0.0;
        self.max_pen = 0.0;
        self.contact_samples = 0;
    }

    /// One sample: mean contact force in newton (pushing the string away from the fret), given the string's
    /// velocity without this force and the contact admittance `a_eff` (`coupling * a`, see `ContactState`).
    pub(crate) fn step(&mut self, v_free: f64, a_eff: f64) -> f64 {
        let dt = self.dt;
        let leak = dt / LEAK_S;
        let mut sum = 0.0;
        let damp = (1.0 - self.alpha * v_free).clamp(0.0, 3.0);
        for _ in 0..self.sub {
            let pen0 = -(self.y + dt * v_free) - self.gap;
            let mut f = 0.0;
            if pen0 > 0.0 {
                for _ in 0..8 {
                    let pen = pen0 - dt * a_eff * f;
                    if pen <= 0.0 {
                        break;
                    }
                    let pw = libm::pow(pen, self.p);
                    let fel = self.k * damp * pw;
                    let r = f - fel;
                    let rp = 1.0 + self.k * damp * self.p * pw / pen * dt * a_eff;
                    let step = r / rp;
                    f -= step;
                    if step.abs() < 1e-9 * (1.0 + f.abs()) {
                        break;
                    }
                }
                f = f.max(0.0);
            }
            let v_s = v_free + a_eff * f;
            self.y += dt * v_s - leak * self.y;
            let pen = -self.y - self.gap;
            if pen > self.max_pen {
                self.max_pen = pen;
            }
            sum += f;
        }
        if sum > 0.0 {
            self.contact_samples += 1;
        }
        sum / f64::from(self.sub)
    }

    /// Displacement estimate, metres.
    pub(crate) fn displacement(&self) -> f64 {
        self.y
    }
}

/// The fret contact as a stage: no gesture of its own (it is a passive part), it reacts to the string. Used
/// alone it is an [`Exciter`] that gives force only when the string touches the fret.
#[derive(Clone, Copy, Debug)]
pub struct FretContact {
    p: FretParams,
    core: FretCore,
    a: f64,
    prev_wave: f32,
}

impl FretContact {
    /// Peak penetration into the fret since `reset`/trigger, metres.
    pub fn max_penetration_m(&self) -> f32 {
        self.core.max_pen as f32
    }
    /// Number of samples with the string touching the fret.
    pub fn contact_samples(&self) -> u64 {
        self.core.contact_samples
    }
}

impl Stage for FretContact {
    type Params = FretParams;
    fn new(p: &FretParams, rate: SampleRate) -> Self {
        Self { p: *p, core: FretCore::new(p, rate), a: admittance(p.string_impedance), prev_wave: 0.0 }
    }
    fn retune(&mut self, p: &FretParams, rate: SampleRate) {
        self.p = *p;
        self.core.retune(p, rate);
        self.a = admittance(p.string_impedance);
    }
    fn reset(&mut self) {
        self.core.clear();
        self.prev_wave = 0.0;
    }
}

impl Exciter for FretContact {
    type Gesture = ();
    fn trigger(&mut self, _: &()) {
        self.core.clear();
        self.prev_wave = 0.0;
    }
    fn release(&mut self, _velocity: f32) {}
    fn control(&mut self, _c: &ContinuousControl) {}
    fn force(&mut self, fb: &Feedback) -> f32 {
        let s = contact_from(fb, self.prev_wave);
        self.force_at(s)
    }
}

impl FretContact {
    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        let a_eff = f64::from(s.coupling) * self.a;
        let f = self.core.step(f64::from(s.free_velocity), a_eff);
        self.prev_wave = is_finite_or_zero((f * self.a) as f32);
        self.prev_wave
    }
}

/// Constants of the slap/pop exciter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlapParams {
    /// The thumb of the slap (mass, felt = skin and bone, speeds).
    pub thumb: HammerParams,
    /// The hook of the pop (pull-away travel, stiffness, snap).
    pub hook: PickParams,
    /// The fret.
    pub fret: FretParams,
}

impl SlapParams {
    /// The slap of a string of impedance `z` (`sqrt(T mu)`, kg/s) for the thumb, the hook and the fret alike. There
    /// is no `Default`: the impedance must come from the string set (see [`SlapParams::for_string_set`]).
    pub fn for_string(z: f32) -> Self {
        Self {
            thumb: HammerParams {
                mass_kg: 0.015,
                stiffness: 2.0e7,
                exponent: 1.8,
                hysteresis: 0.3,
                relax_s: 0.0006,
                // thumb speeds 0.2 to 0.55 m/s. At the earlier 0.8 to 4 m/s a harder slap was QUIETER on most keys of the
                // neck (the string rebounds off the fret and its sustain is buzzed away; the level over 50 to 400 ms
                // peaked at about a third of the velocity range and fell by up to 3 dB toward the top), which no fret
                // gap fixed for every key at once. In this range every key grows with the velocity, by at least
                // 0.5 dB per tenth of velocity and 6 dB over the range (`tests/velocity_monotone.rs`)
                v_min: 0.2,
                v_max: 0.55,
                v_curve: 1.0,
                string_impedance: z,
                oversample: 2,
            },
            hook: PickParams {
                stiffness: 6.0e4,
                travel_m: 0.006,
                speed_min: 0.08,
                speed_max: 0.3,
                release_min_s: 0.00002,
                release_max_s: 0.0002,
                engage_s: 0.002,
                soft_travel: 0.5,
                string_impedance: z,
                stick_s: [0.0, 0.0],
            },
            fret: FretParams::for_string(z),
        }
    }

    /// The slap of the string of `set` that sounds `hz` on a scale of `scale_m` metres
    /// (`StringSet::impedance_at`).
    pub fn for_string_set(set: &crate::components::StringSet, scale_m: f32, hz: f32) -> Self {
        Self::for_string(set.impedance_at(scale_m, hz))
    }
}

/// A note-on of the slap or the pop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlapHit {
    /// Velocity `0..=1`.
    pub velocity: f32,
    /// False: slap (the thumb hits the string toward the fret); true: pop (the hook pulls and releases).
    pub pop: bool,
}

/// The slap / pop exciter.
#[derive(Clone, Copy, Debug)]
pub struct Slap {
    p: SlapParams,
    thumb: HammerCore,
    hook: PickCore,
    fret: FretCore,
    a: f64,
    pop: bool,
    prev_wave: f32,
}

impl Slap {
    /// Peak penetration of the string into the fret in the current note, metres.
    pub fn max_penetration_m(&self) -> f32 {
        self.fret.max_pen as f32
    }
    /// Samples with the string touching the fret in the current note.
    pub fn contact_samples(&self) -> u64 {
        self.fret.contact_samples
    }
}

impl Stage for Slap {
    type Params = SlapParams;
    fn new(p: &SlapParams, rate: SampleRate) -> Self {
        Self {
            p: *p,
            thumb: HammerCore::new(&p.thumb, rate),
            hook: PickCore::new(&p.hook, rate),
            fret: FretCore::new(&p.fret, rate),
            a: admittance(p.fret.string_impedance),
            pop: false,
            prev_wave: 0.0,
        }
    }
    fn retune(&mut self, p: &SlapParams, rate: SampleRate) {
        self.p = *p;
        self.thumb.retune(&p.thumb, rate);
        self.hook.retune(&p.hook, rate);
        self.fret.retune(&p.fret, rate);
        self.a = admittance(p.fret.string_impedance);
    }
    fn reset(&mut self) {
        self.thumb.stop();
        self.hook.stop();
        self.fret.clear();
        self.prev_wave = 0.0;
    }
}

impl Exciter for Slap {
    type Gesture = SlapHit;
    fn trigger(&mut self, g: &SlapHit) {
        self.fret.clear();
        self.prev_wave = 0.0;
        self.pop = g.pop;
        if g.pop {
            let v = lerp_curve(g.velocity, self.p.hook.speed_min, self.p.hook.speed_max, 1.0);
            self.hook.start(f64::from(v), 0.0, f64::from(g.velocity));
            self.thumb.stop();
        } else {
            let v = lerp_curve(g.velocity, self.p.thumb.v_min, self.p.thumb.v_max, self.p.thumb.v_curve);
            self.thumb.start(f64::from(v));
            self.hook.stop();
        }
    }
    fn release(&mut self, _velocity: f32) {}
    fn control(&mut self, _c: &ContinuousControl) {}
    fn force(&mut self, fb: &Feedback) -> f32 {
        let s = contact_from(fb, self.prev_wave);
        self.force_at(s)
    }
}

impl Slap {
    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units. The player
    /// (thumb or hook) and the fret both act on the string at the contact point: the fret sees the string with the
    /// player's force already on it, `c` times its wave, as the read-back does.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        let c = f64::from(s.coupling);
        let a_eff = c * self.a;
        let v0 = f64::from(s.free_velocity);
        // the player (thumb toward the fret = negative direction; hook pulls away = positive)
        let f_player = if self.pop { self.hook.step(v0, a_eff) } else { -self.thumb.step(-v0, a_eff) };
        let w_player = self.a * f_player;
        let f_fret = self.fret.step(v0 + c * w_player, a_eff);
        let w = w_player + self.a * f_fret;
        self.prev_wave = is_finite_or_zero(w as f32);
        self.prev_wave
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::*;
    use crate::resonate::Waveguide;
    use crate::stage::Resonator;

    /// The thumb of the earlier defaults, 0.8 to 4 m/s: fast enough to drive the string into the fret at every velocity,
    /// which the contact tests need (the defaults are 0.2 to 0.55 m/s, a slap that reaches the fret only when hard).
    fn fast_thumb(mut p: SlapParams) -> SlapParams {
        p.thumb.v_min = 0.8;
        p.thumb.v_max = 4.0;
        p
    }

    fn slap_run(vel: f32, pop: bool, n: usize) -> (Slap, Vec<f32>, Vec<f32>) {
        let mut w = string(98.0, 0.15);
        let mut e = Slap::new(&fast_thumb(SlapParams::for_string(1.5)), SampleRate::new(FS));
        e.trigger(&SlapHit { velocity: vel, pop });
        let (outs, forces) = run(&mut e, &mut w, n);
        (e, forces, outs.iter().map(|o| o.bridge_force).collect())
    }

    #[test]
    fn slap_collision_is_bounded_and_only_happens_when_the_string_reaches_the_fret() {
        let mut w = string(98.0, 0.15);
        let p = SlapParams { thumb: HammerParams { v_min: 0.02, ..SlapParams::for_string(1.5).thumb }, ..SlapParams::for_string(1.5) };
        let mut e = Slap::new(&p, SampleRate::new(FS));
        e.trigger(&SlapHit { velocity: 0.0, pop: false });
        let (outs, _) = run(&mut e, &mut w, 48_000);
        let (soft, bs) = (e, outs.iter().map(|o| o.bridge_force).collect::<Vec<f32>>());
        let (hard, _, bh) = slap_run(1.0, false, 48_000);
        assert_eq!(soft.contact_samples(), 0, "a soft touch never reaches the fret");
        assert!(hard.contact_samples() > 20);
        assert!(bs.iter().chain(&bh).all(|v| v.is_finite() && v.abs() < 50.0));
        // the string never goes deeper than a fraction of the gap into the fret
        assert!(hard.max_penetration_m() < 0.0012, "{}", hard.max_penetration_m());
    }

    /// (velocity, pop, peak penetration in metres, contact samples, 3 to 6 kHz level of the bridge force) over the
    /// velocities for a string of impedance `z`, pitch `hz` and fret stiffness `k`, at the 48 kHz of the bench
    fn penetration(z: f32, hz: f32, k: f32, fast: bool) -> Vec<(f32, bool, f32, u64, f64)> {
        let mut v = Vec::new();
        for pop in [false, true] {
            for vel in [0.1f32, 0.3, 0.5, 0.7, 0.85, 1.0] {
                let mut p = if fast { fast_thumb(SlapParams::for_string(z)) } else { SlapParams::for_string(z) };
                p.fret.stiffness = k;
                // the pop reaches the fret only with a close one (its pull is 6 mm at most, the string swings back through)
                p.fret.gap_m = if pop { 0.0004 } else { 0.0012 };
                let mut w = string(hz, if pop { 0.4 } else { 0.15 });
                let mut e = Slap::new(&p, SampleRate::new(FS));
                e.trigger(&SlapHit { velocity: vel, pop });
                let (outs, _) = run(&mut e, &mut w, 24_000);
                let bf: Vec<f32> = outs.iter().map(|o| o.bridge_force).collect();
                let hi = dtft(&bf[..4800], 3000.0) + dtft(&bf[..4800], 4500.0) + dtft(&bf[..4800], 6000.0);
                v.push((vel, pop, e.max_penetration_m(), e.contact_samples(), hi));
            }
        }
        v
    }

    #[test]
    fn fret_penetration_stays_under_a_micron_at_48_khz() {
        // at K = 1e7 the string sank 25 to 74 microns (2 to 6 % of the 1.2 mm gap) into the fret; Bilbao and Torin's
        // criterion for a collision is a spurious penetration far under the gap
        for (z, hz) in [(2.5f32, 41.2f32), (1.9, 55.0), (1.4, 73.4), (1.0, 98.0)] {
            let mut touched = 0;
            for (vel, pop, pen, n, _) in penetration(z, hz, FretParams::for_string(z).stiffness, true) {
                assert!(pen < 1.0e-6, "z {z} vel {vel} pop {pop}: penetration {pen} m");
                touched += usize::from(n > 0);
            }
            assert!(touched >= 6, "z {z}: the fret is reached in only {touched} of 12 hits");
            // and with the thumb as the instrument has it: the penetration is just as small, the fret touched or not
            for (vel, pop, pen, _, _) in penetration(z, hz, FretParams::for_string(z).stiffness, false) {
                assert!(pen < 1.0e-6, "default thumb, z {z} vel {vel} pop {pop}: penetration {pen} m");
            }
        }
    }

    #[test]
    fn the_slap_takes_its_impedance_from_the_string_set() {
        use crate::components::ROUNDWOUND_NICKEL_045_105;
        use crate::Resolve;
        let set = ROUNDWOUND_NICKEL_045_105.try_resolve().expect("set");
        for hz in [41.2f32, 55.0, 73.4, 98.0] {
            let p = SlapParams::for_string_set(&set, 0.8636, hz);
            let z = set.impedance_at(0.8636, hz);
            assert_eq!([p.thumb.string_impedance, p.hook.string_impedance, p.fret.string_impedance], [z; 3]);
        }
        let (e, g) = (SlapParams::for_string_set(&set, 0.8636, 41.2), SlapParams::for_string_set(&set, 0.8636, 98.0));
        assert!(e.fret.string_impedance > 2.0 * g.fret.string_impedance, "the strings differ");
    }

    #[test]
    fn pop_pulls_then_hits_the_fret() {
        // the pop pulls the string 6 mm away and lets it snap back; it swings through to the fret side
        let p = SlapParams { fret: FretParams { gap_m: 0.0003, ..SlapParams::for_string(1.5).fret }, ..SlapParams::for_string(1.5) };
        let mut w = string(98.0, 0.4);
        let mut e = Slap::new(&p, SampleRate::new(FS));
        e.trigger(&SlapHit { velocity: 1.0, pop: true });
        let (outs, f) = run(&mut e, &mut w, 48_000);
        assert!(e.contact_samples() > 5, "{}", e.contact_samples());
        assert!(f.iter().all(|v| v.is_finite()) && outs.iter().all(|o| o.bridge_force.abs() < 50.0));
    }

    #[test]
    fn collision_adds_a_click_that_decays() {
        // same hit with the fret far away vs near: the near fret adds high-frequency energy, and the contact dies out
        let hit = |gap: f32| {
            let p = SlapParams { fret: FretParams { gap_m: gap, ..SlapParams::for_string(1.5).fret }, ..SlapParams::for_string(1.5) };
            let mut w = string(98.0, 0.15);
            let mut e = Slap::new(&p, SampleRate::new(FS));
            e.trigger(&SlapHit { velocity: 1.0, pop: false });
            let (o, _) = run(&mut e, &mut w, 96_000);
            (o.iter().map(|x| x.bridge_force).collect::<Vec<f32>>(), e)
        };
        let (near, e_near) = hit(0.0004);
        let (far, _) = hit(0.05);
        let hi = |x: &[f32]| dtft(&x[..9600], 4000.0) + dtft(&x[..9600], 5000.0) + dtft(&x[..9600], 6000.0);
        assert!(hi(&near) > 1.25 * hi(&far), "{} {}", hi(&near), hi(&far));
        // decays: contacts happen early, not at the end
        let late = near[72_000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let early = near[..9600].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(late < 0.1 * early);
        let _ = e_near;
    }

    #[test]
    fn fret_contact_is_passive() {
        // a pluck throws energy into the string while the fret watches; once the pluck is over (its release takes some 500 samples: the string's peak energy is taken over the
        // first 1000) the string's energy never rises beyond the numerical slack of the one-sample coupling (10%), whatever the fret does
        use super::super::pluck::{Pluck, PluckGesture, PluckParams};
        for &gap in &[0.0001f32, 0.0005] {
            let rate = SampleRate::new(FS);
            let mut pl = Pluck::new(&PluckParams { peak_force_n: 8.0, string_impedance: 1.5, ..PluckParams::default() }, rate);
            pl.trigger(&PluckGesture { velocity: 1.0, position: 0.3, hz: 98.0 });
            let mut c = FretContact::new(&FretParams { gap_m: gap, ..FretParams::for_string(1.5) }, rate);
            let mut w: Waveguide = string(98.0, 0.2);
            let (mut v, mut prev_p) = (0.0f32, 0.0f32);
            let mut e0 = 0.0f64;
            let mut emax = 0.0f64;
            for i in 0..96_000 {
                let fp = pl.force(&Feedback { contact_velocity: v, ..Default::default() });
                let fc = c.force(&Feedback { contact_velocity: v - prev_p, ..Default::default() });
                let o = w.tick(fp + fc);
                v = o.contact_velocity;
                prev_p = fp;
                if i > 100 && i <= 1000 {
                    e0 = e0.max(w.rail_energy());
                } else if i > 1000 {
                    emax = emax.max(w.rail_energy());
                }
            }
            assert!(c.contact_samples() > 0, "gap {gap}: no contact");
            assert!(emax <= e0 * 1.10, "gap {gap}: energy rose {e0} -> {emax}");
        }
    }
}
