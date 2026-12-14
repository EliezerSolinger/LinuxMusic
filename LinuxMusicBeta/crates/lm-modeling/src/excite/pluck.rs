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
//! # The fingertip pad (`pad_width_m > 0`)
//!
//! A fingertip is not a point and not rigid, and the string slides off it. With a pad the prescribed pulse is
//! replaced by a contact (the pick's drag-and-slip core, `pick::PickCore`) with three differences from a pick:
//!
//! * *Soft nonlinear flesh with damping.* The pad is a Hertz spring `F = k x^1.5` (`flesh_exponent`) with a
//!   viscous term on the compression rate (`flesh_damping`), solved implicitly with the string's own read-back.
//!   Its stiffness is two orders of magnitude below a plectrum's, so the force builds over a few milliseconds.
//! * *Gradual release.* The string slides off the pad: the contact fades over `pad_release_s` (2 to 4 ms), where a
//!   pick lets go in tens of microseconds to a millisecond.
//! * *Distributed contact.* The pad touches `pad_width_m` of string (10 to 15 mm **[guess]**: the contact width of
//!   an adult fingertip pad; no bass-specific source). A disturbance crosses the pad in `tau = w / c` (`c = 2 L f0`
//!   the wave speed), so the force reaching the string is the contact force averaged over `tau`: a low-pass with
//!   its first zero at `c / w` (about 6 kHz for the E string with a 12 mm pad). It is a running mean of the last
//!   `tau` seconds of force (fractional length, no latency beyond `tau / 2`).
//!
//! # Departure from Chadefaux et al. 2012
//!
//! They find a louder pluck lasts longer. The default sticking time is the same at every velocity (15 ms): a pull
//! of time `T` removes the harmonic `f` where `f T` is whole (its spectrum is a sinc), so a time that grew with the
//! velocity swept those zeros across the partials of the low strings and a harder pluck of some notes was quieter
//! than a softer one. Constant time: the zeros sit at fixed notes and the level grows with the travel.
//!
//! The pad has no pluck comb (the resonator's excitation point is the position).
//!
//! Finger damping: `release` puts the finger back on the string for `release_s`, a viscous (dashpot) force
//! `F = -g v` solved implicitly, which is passive for every `g`. The `pressure` control holds a lighter
//! dashpot for the whole note (palm mute, finger vibrato pressure). Width gets longer for soft notes (a soft
//! pluck is a slow finger).

use super::pick::{PickCore, PickParams};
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
    /// Width of string the fingertip pad touches, metres (0: a point and the prescribed pulse above; above 0 the
    /// pad contact of the module docs, with the fields below).
    pub pad_width_m: f32,
    /// Scale length of the string, metres: the wave speed is `2 L f0` (used with `pad_width_m`).
    pub scale_length_m: f32,
    /// Flesh stiffness, N/m^exponent.
    pub flesh_stiffness: f32,
    /// Flesh force exponent (1: linear spring, 1.5: Hertz contact).
    pub flesh_exponent: f32,
    /// Flesh damping on the compression rate, N s/m.
    pub flesh_damping: f32,
    /// How far the pad drags the string before it slides off at velocity 1, metres.
    pub pad_travel_m: f32,
    /// Share of `pad_travel_m` dragged at velocity 0 (the travel grows with the velocity).
    pub pad_soft_travel: f32,
    /// Sticking time of the pad (the string and the finger move together), seconds, the same at every velocity.
    ///
    /// The finger's speed is `travel / time`, so the travel (which grows with the velocity) is what makes a harder
    /// pluck harder. Chadefaux et al. 2012 find a louder pluck sticks longer, and this departs from it on purpose. A
    /// pull of a time `T` takes a harmonic `f` out of the note where `f T` is a whole number (the pull's spectrum is a
    /// sinc), so a time that grows with the velocity sweeps those zeros across the notes, and a harder pluck of an E
    /// string or an A was quieter than a softer one. With one time the zeros sit at fixed notes and the level only
    /// grows with the travel (`tests/velocity_monotone.rs` holds this over every key).
    pub pad_stick_s: f32,
    /// How long the string takes to slide off the pad, seconds.
    pub pad_release_s: f32,
    /// The pad takes this long to come into full contact (the flesh meeting the string), seconds.
    pub pad_engage_s: f32,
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
            pad_width_m: 0.0,
            scale_length_m: 0.65,
            flesh_stiffness: 1.0e5,
            flesh_exponent: 1.5,
            flesh_damping: 0.5,
            pad_travel_m: 0.003,
            pad_soft_travel: 0.2,
            pad_stick_s: 0.015,
            pad_release_s: 0.002,
            pad_engage_s: 0.004,
        }
    }
}

impl PluckParams {
    /// A fingertip: a pad of 12 mm of string, Hertz flesh with damping, the string sliding off over 3 ms. Swept
    /// against the IDMT-SMT-Bass fingerstyle partial brightness and attack rise (`bass_precision_v0 --measure`); `string_impedance` and `scale_length_m` stay for the caller.
    pub fn fingertip() -> Self {
        Self { pad_width_m: 0.012, ..Self::default() }
    }

    /// The same constants for a string of impedance `z` (kg/s, `sqrt(T mu)`; see
    /// `components::StringSet::impedance_at`).
    pub fn with_impedance(self, z: f32) -> Self {
        Self { string_impedance: z, ..self }
    }

    /// The same constants for a string of scale length `l` metres.
    pub fn with_scale_length(self, l: f32) -> Self {
        Self { scale_length_m: l, ..self }
    }
}

/// Longest running mean of the pad's force, samples.
const PAD_HIST: usize = 128;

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
    /// The pad's contact (None: the prescribed pulse)
    pad: Option<PickCore>,
    /// Length of the pad's running mean, samples (fractional)
    pad_taps: f64,
    pad_hist: [f32; PAD_HIST],
    pad_pos: usize,
    /// Samples left of the smoothing tail after the contact ended
    pad_tail: usize,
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
            pad: Self::make_pad(p, rate),
            pad_taps: 0.0,
            pad_hist: [0.0; PAD_HIST],
            pad_pos: 0,
            pad_tail: 0,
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
        match (&mut self.pad, p.pad_width_m > 0.0) {
            (Some(_), true) => {
                if let Some(c) = Self::make_pad(p, rate) {
                    // keep a contact in progress: only its constants change
                    self.pad = Some(c);
                }
            }
            (_, false) => self.pad = None,
            (None, true) => self.pad = Self::make_pad(p, rate),
        }
    }
    fn is_quiet(&self) -> bool {
        // nothing left to play and no finger on the string: the force is zero from here on until a note
        !self.pulse_on && self.pad_tail == 0 && self.damping() == 0.0
    }

    fn reset(&mut self) {
        self.pulse_on = false;
        self.released = false;
        self.pressure = 0.0;
        self.prev_wave = 0.0;
        self.age = 0.0;
        if let Some(c) = &mut self.pad {
            c.stop();
        }
        self.pad_hist = [0.0; PAD_HIST];
        self.pad_tail = 0;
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

impl Pluck {
    /// The pad contact of the constants `p`, if they ask for one.
    fn make_pad(p: &PluckParams, rate: SampleRate) -> Option<PickCore> {
        (p.pad_width_m > 0.0).then(|| {
            let pp = PickParams {
                stiffness: p.flesh_stiffness,
                travel_m: p.pad_travel_m,
                soft_travel: p.pad_soft_travel,
                release_min_s: p.pad_release_s,
                release_max_s: p.pad_release_s,
                engage_s: p.pad_engage_s,
                string_impedance: p.string_impedance,
                ..PickParams::default()
            };
            let mut c = PickCore::new(&pp, rate);
            c.set_flesh(f64::from(p.flesh_exponent), f64::from(p.flesh_damping));
            c
        })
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
        if let Some(c) = &mut self.pad {
            // the pad: the speed of the finger, the mean over the pad's crossing time (wave speed 2 L f0)
            let stick = f64::from(self.p.pad_stick_s).max(1e-4);
            let speed = c.travel_at(f64::from(vel)) / stick;
            c.start(speed, 1.0, f64::from(vel));
            let wave_speed = 2.0 * f64::from(self.p.scale_length_m.max(0.05)) * hz;
            self.pad_taps = (f64::from(self.p.pad_width_m) / wave_speed * self.fs).clamp(1.0, (PAD_HIST - 2) as f64);
            self.pad_hist = [0.0; PAD_HIST];
            self.pad_tail = 0;
        }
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
    /// One sample of the pad contact: its force against the string state, averaged over the pad's crossing
    /// time (a running mean over `pad_taps` samples, the last fractional); wave units.
    fn pad_step(&mut self, s: ContactState) -> f64 {
        let Some(core) = &mut self.pad else { return 0.0 };
        let a_eff = f64::from(s.coupling) * self.a;
        let f = if core.is_active() { core.step(f64::from(s.free_velocity), a_eff) * self.a } else { 0.0 };
        self.pad_pos = (self.pad_pos + 1) % PAD_HIST;
        self.pad_hist[self.pad_pos] = f as f32;
        let whole = self.pad_taps.floor() as usize;
        let frac = self.pad_taps - whole as f64;
        let mut sum = 0.0;
        for k in 0..whole {
            sum += f64::from(self.pad_hist[(self.pad_pos + PAD_HIST - k) % PAD_HIST]);
        }
        sum += frac * f64::from(self.pad_hist[(self.pad_pos + PAD_HIST - whole) % PAD_HIST]);
        if core.is_active() {
            self.pad_tail = self.pad_taps.ceil() as usize + 1;
        } else if self.pad_tail > 0 {
            self.pad_tail -= 1;
        } else {
            self.pulse_on = false;
        }
        sum / self.pad_taps
    }

    /// The force of this sample against the string state `s` (see [`ContactState`]); wave units. The pulse is
    /// prescribed and does not look at the string; the finger's dashpot does: `F = -g v`, with `v = free + c F`
    /// the contact velocity after this force, so `F = -g free / (1 + c g)`, passive for every `g` and `c`.
    pub fn force_at(&mut self, s: ContactState) -> f32 {
        let dt = 1.0 / self.fs;
        let mut wave = 0.0;
        if self.pulse_on && self.pad.is_some() {
            wave = self.pad_step(s);
        } else if self.pulse_on {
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
    fn fingertip_pad_is_softer_than_a_pick_and_ends() {
        use crate::excite::{Pick, PickHit, PickParams};
        let fs = SampleRate::new(FS);
        let mut w = string(55.0, 0.09);
        let mut f = Pluck::new(&PluckParams::fingertip().with_scale_length(0.8636).with_impedance(1.9), fs);
        f.trigger(&PluckGesture { velocity: 0.7, position: 0.09, hz: 55.0 });
        let (_, ff) = run(&mut f, &mut w, 9600);
        let mut w = string(55.0, 0.09);
        let mut p = Pick::new(&PickParams::bass_pick().with_impedance(1.9), fs);
        p.trigger(&PickHit { velocity: 0.7, angle: 0.6 });
        let (_, pf) = run(&mut p, &mut w, 9600);
        assert!(ff.iter().all(|x| x.is_finite()) && ff.iter().any(|&x| x != 0.0));
        let tilt = |x: &[f32]| dtft(x, 1500.0) / dtft(x, 100.0);
        assert!(tilt(&ff) < 0.5 * tilt(&pf), "{} {}", tilt(&ff), tilt(&pf));
        assert!(ff[9000..].iter().all(|&x| x == 0.0), "the pad lets go");
        assert!(f.is_quiet());
    }

    /// Force the fingertip gave a 55 Hz string, wave units
    fn tip_force(p: &PluckParams, vel: f32, n: usize) -> Vec<f32> {
        let mut w = string(55.0, 0.09);
        let mut f = Pluck::new(p, SampleRate::new(FS));
        f.trigger(&PluckGesture { velocity: vel, position: 0.09, hz: 55.0 });
        run(&mut f, &mut w, n).1
    }

    #[test]
    fn the_fingertip_sticks_the_same_time_at_every_velocity_and_pulls_farther_when_louder() {
        // one sticking time (see `pad_stick_s`): the length of the force does not move with the velocity, its size does
        let p = PluckParams::fingertip().with_scale_length(0.8636).with_impedance(1.9);
        let len = |vel: f32| {
            let f = tip_force(&p, vel, 9600);
            let peak = f.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            (f.iter().rposition(|v| v.abs() > 1e-6 * peak).unwrap_or(0) as f32 / FS, peak)
        };
        let ((soft, f_soft), (hard, f_hard)) = (len(0.2), len(1.0));
        assert!(hard > 0.008 && soft > 0.008, "sticking is tens of ms: {soft} {hard}");
        assert!((hard - soft).abs() < 0.25 * hard, "the same time: {soft} s soft, {hard} s hard");
        assert!(f_hard > 1.5 * f_soft, "the travel grows with the velocity: {f_soft} {f_hard}");
    }

    #[test]
    fn a_snap_release_is_brighter_than_a_slide_off() {
        // the string slides off the pad over a ms or two; letting go in 0.4 ms is a snap and much brighter
        let tilt = |rel: f32| {
            let p = PluckParams { pad_release_s: rel, ..PluckParams::fingertip().with_scale_length(0.8636).with_impedance(1.9) };
            let f = tip_force(&p, 0.7, 9600);
            dtft(&f, 800.0) / dtft(&f, 60.0)
        };
        assert!(tilt(0.0004) > 1.5 * tilt(0.002), "{} {}", tilt(0.0004), tilt(0.002));
    }

    #[test]
    fn fingertip_velocity_does_not_get_brighter_with_loudness() {
        // the old map (louder = faster, shorter pull) made loud plucks the bright ones; now the spectrum tilt holds
        let p = PluckParams::fingertip().with_scale_length(0.8636).with_impedance(1.9);
        let tilt = |vel: f32| {
            let f = tip_force(&p, vel, 9600);
            dtft(&f, 800.0) / dtft(&f, 60.0)
        };
        assert!(tilt(1.0) < 1.3 * tilt(0.3), "{} {}", tilt(1.0), tilt(0.3));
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
