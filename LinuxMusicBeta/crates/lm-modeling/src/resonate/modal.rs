//! Modal bank: parallel complex resonators for bars, tines, plates, bodies, membranes (docs 4.5).
//!
//! Adrien, "The missing link: modal synthesis", in *Representations of Musical Signals*, MIT 1991; Bilbao,
//! *Numerical Sound Synthesis*, Wiley 2009. Every mode is a complex one-pole `z <- r e^{jw} z + u`, kept as the pair
//! `(x, y)` in the coupled ("magic circle") form
//!
//! ```text
//! x' = c x - s y + u         c = r cos w
//! y' = s x + c y             s = r sin w
//! ```
//!
//! with `r = exp(-ln(1000) / (T60 fs))`. After a force `u` at one instant `x` is the mode's velocity (it jumps by
//! `u`) and `y` its displacement-like quadrature (same amplitude, scaled so a unit velocity gives a unit
//! displacement amplitude at any frequency). The sums over the modes weighted by the shapes at the excitation
//! (`exc`), the pickup (`pick`) and the bridge (`bridge`) are the three outputs.
//!
//! Numerics (docs 2.7): the coefficients are computed in `f64` and rounded once to `f32` **with a lattice
//! search**: below `eps = ln(1000) / (T60 fs) < 1e-3` the decay `1 - r` is smaller than what an `f32` radius can
//! hold, so the nearby `f32` pairs `(c, s)` (+-2 ulp each) are tried and the one whose radius and angle are
//! closest to the `f64` target is kept. A 40 Hz mode with a 20 s T60 then decays within 1% of the target and
//! keeps its pitch within 0.01 cent. The state is `f32`, flushed per mode.

use super::loss::{LN_1000, TWO_PI};
use crate::numeric::flush;
use crate::rate::SampleRate;
use crate::stage::{Resonator, ResonatorOut, Stage};

/// Most modes in a bank.
pub const MAX_MODES: usize = 256;

/// One mode. Frequency is `ratio * pitch_hz` (use `pitch_hz = 1` for modes given in Hz).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModeSpec {
    /// Frequency ratio (or Hz when the pitch is 1).
    pub ratio: f32,
    /// Decay time, seconds.
    pub t60_s: f32,
    /// Mode shape at the excitation / contact point (also scales the force it receives).
    pub exc: f32,
    /// Mode shape at the pickup point.
    pub pick: f32,
    /// Mode shape at the bridge (force out, sympathetic drive in).
    pub bridge: f32,
}

/// A modal bank's constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalParams {
    /// The pitch the ratios multiply, Hz.
    pub pitch_hz: f32,
    /// T60 of every mode at full `damp(1)`, seconds (a mode with a shorter T60 keeps it).
    pub damped_t60_s: f32,
    /// Number of modes used.
    pub count: u16,
    /// The modes.
    pub modes: [ModeSpec; MAX_MODES],
}

impl ModalParams {
    /// From a list of modes (at most [`MAX_MODES`]).
    pub const fn from_modes(pitch_hz: f32, damped_t60_s: f32, list: &[ModeSpec]) -> Self {
        let blank = ModeSpec { ratio: 0.0, t60_s: 1.0, exc: 0.0, pick: 0.0, bridge: 0.0 };
        let mut modes = [blank; MAX_MODES];
        let mut i = 0;
        while i < list.len() && i < MAX_MODES {
            modes[i] = list[i];
            i += 1;
        }
        Self { pitch_hz, damped_t60_s, count: i as u16, modes }
    }
}

/// Round `(c, s)` to `f32` choosing, among the neighbours within 2 ulp, the pair whose radius and angle are
/// closest (in decay and in cents) to the `f64` target `(r, theta)`.
pub fn lattice_round(r: f64, theta: f64) -> (f32, f32) {
    let c0 = (r * libm::cos(theta)) as f32;
    let s0 = (r * libm::sin(theta)) as f32;
    let eps = (-libm::log(r)).max(1e-12);
    if eps > 2e-3 || s0 == 0.0 || c0 == 0.0 {
        return (c0, s0);
    }
    let bump = |x: f32, k: i32| -> f32 {
        let bits = x.to_bits() as i64;
        let signed = if x >= 0.0 { bits + k as i64 } else { bits - k as i64 };
        f32::from_bits(signed as u32)
    };
    let (mut best, mut best_cost) = ((c0, s0), f64::INFINITY);
    for kc in -2..=2 {
        for ks in -2..=2 {
            let (c, s) = (bump(c0, kc), bump(s0, ks));
            let (cd, sd) = (f64::from(c), f64::from(s));
            let rr = libm::sqrt(cd * cd + sd * sd);
            let th = libm::atan2(sd, cd);
            let e_r = (-libm::log(rr) - eps) / (eps * 0.002);
            let e_c = 1731.234_048_7 * (th - theta) / theta / 0.005;
            let cost = e_r * e_r + e_c * e_c;
            if cost < best_cost {
                best_cost = cost;
                best = (c, s);
            }
        }
    }
    best
}

/// A modal bank. Structure-of-arrays so the per-mode loop vectorises.
#[derive(Debug)]
pub struct ModalBank {
    fs: f64,
    p: ModalParams,
    pitch: f64,
    damp: f32,
    n: usize,
    c: Vec<f32>,
    s: Vec<f32>,
    x: Vec<f32>,
    y: Vec<f32>,
    exc: Vec<f32>,
    pick: Vec<f32>,
    bridge: Vec<f32>,
    ynorm: Vec<f32>,
    drive: f32,
}

impl ModalBank {
    /// Modes in use.
    pub fn modes(&self) -> usize {
        self.n
    }

    /// Sum of the squared mode amplitudes (zero once everything has decayed and been flushed).
    pub fn energy(&self) -> f64 {
        (0..self.n).map(|i| f64::from(self.x[i]).powi(2) + f64::from(self.y[i]).powi(2)).sum()
    }

    /// True when every mode is exactly zero.
    pub fn is_silent(&self) -> bool {
        (0..self.n).all(|i| self.x[i] == 0.0 && self.y[i] == 0.0)
    }

    /// The `f64` target `(r, theta)` of mode `i` (what the coefficients were designed for).
    pub fn target(&self, i: usize) -> (f64, f64) {
        let m = &self.p.modes[i];
        let f = f64::from(m.ratio) * self.pitch;
        let eps = self.eps(i);
        (libm::exp(-eps), TWO_PI * f / self.fs)
    }

    fn eps(&self, i: usize) -> f64 {
        let m = &self.p.modes[i];
        let own = LN_1000 / (f64::from(m.t60_s).max(1e-3) * self.fs);
        let damped = LN_1000 / (f64::from(self.p.damped_t60_s).max(1e-3) * self.fs);
        let own = own.max(1e-12);
        own + f64::from(self.damp) * (damped - own).max(0.0)
    }

    fn redesign(&mut self) {
        let nyq = 0.49 * self.fs;
        for i in 0..self.n {
            let m = self.p.modes[i];
            let f = f64::from(m.ratio) * self.pitch;
            if !(f > 0.0 && f < nyq) {
                // an inaudible or aliased mode: silent and deaf
                self.c[i] = 0.0;
                self.s[i] = 0.0;
                self.x[i] = 0.0;
                self.y[i] = 0.0;
                self.exc[i] = 0.0;
                self.pick[i] = 0.0;
                self.bridge[i] = 0.0;
                continue;
            }
            let (r, th) = self.target(i);
            let (c, s) = lattice_round(r, th);
            self.c[i] = c;
            self.s[i] = s;
            self.exc[i] = m.exc;
            self.pick[i] = m.pick;
            self.bridge[i] = m.bridge;
            // displacement-like quadrature at the same amplitude as the velocity
            self.ynorm[i] = 1.0;
        }
    }
}

impl Stage for ModalBank {
    type Params = ModalParams;

    fn new(p: &ModalParams, rate: SampleRate) -> Self {
        let z = |v: f32| vec![v; MAX_MODES];
        let mut b = Self {
            fs: rate.hz_f64(),
            p: *p,
            pitch: f64::from(p.pitch_hz),
            damp: 0.0,
            n: (p.count as usize).min(MAX_MODES),
            c: z(0.0),
            s: z(0.0),
            x: z(0.0),
            y: z(0.0),
            exc: z(0.0),
            pick: z(0.0),
            bridge: z(0.0),
            ynorm: z(1.0),
            drive: 0.0,
        };
        b.redesign();
        b
    }

    fn retune(&mut self, p: &ModalParams, _rate: SampleRate) {
        self.p = *p;
        self.n = (p.count as usize).min(MAX_MODES);
        self.redesign();
    }

    fn reset(&mut self) {
        self.x.fill(0.0);
        self.y.fill(0.0);
        self.drive = 0.0;
    }
}

impl Resonator for ModalBank {
    fn set_pitch(&mut self, hz: f32) {
        self.pitch = f64::from(hz);
        self.redesign();
    }

    fn damp(&mut self, amount: f32) {
        self.damp = amount.clamp(0.0, 1.0);
        self.redesign();
    }

    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        let force = if force_in.is_finite() { force_in } else { 0.0 };
        let drive = self.drive;
        self.drive = 0.0;
        let n = self.n;
        let (c, s) = (&self.c[..n], &self.s[..n]);
        let (x, y) = (&mut self.x[..n], &mut self.y[..n]);
        let (exc, pick, bridge) = (&self.exc[..n], &self.pick[..n], &self.bridge[..n]);
        let (mut contact, mut motion, mut force_out) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..n {
            let u = exc[i] * force + bridge[i] * drive;
            let nx = c[i] * x[i] - s[i] * y[i] + u;
            let ny = s[i] * x[i] + c[i] * y[i];
            let nx = if nx.abs() < 1e-20 { 0.0 } else { nx };
            let ny = if ny.abs() < 1e-20 { 0.0 } else { ny };
            x[i] = nx;
            y[i] = ny;
            contact += exc[i] * nx;
            motion += pick[i] * ny;
            force_out += bridge[i] * nx;
        }
        if !(contact.is_finite() && motion.is_finite() && force_out.is_finite()) {
            self.reset();
            return ResonatorOut::default();
        }
        ResonatorOut { bridge_force: force_out, contact_velocity: contact, motion: flush(motion) }
    }

    fn drive(&mut self, force: f32) {
        self.drive += force;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_mode(hz: f32, t60: f32) -> ModalParams {
        ModalParams::from_modes(1.0, 0.05, &[ModeSpec { ratio: hz, t60_s: t60, exc: 1.0, pick: 1.0, bridge: 1.0 }])
    }

    /// f64 reference of the same recursion with the exact (r, theta).
    fn reference(hz: f64, t60: f64, fs: f64, n: usize) -> Vec<(f64, f64)> {
        let (r, th) = (libm::exp(-LN_1000 / (t60 * fs)), TWO_PI * hz / fs);
        let (c, s) = (r * libm::cos(th), r * libm::sin(th));
        let (mut x, mut y) = (0.0f64, 0.0f64);
        (0..n)
            .map(|i| {
                let u = if i == 0 { 1.0 } else { 0.0 };
                let (nx, ny) = (c * x - s * y + u, s * x + c * y);
                x = nx;
                y = ny;
                (x, y)
            })
            .collect()
    }

    #[test]
    fn single_mode_f32_matches_f64_reference() {
        for &(fs, hz, t60) in &[(48000.0, 440.0, 2.0), (44100.0, 1250.0, 0.3), (96000.0, 90.0, 6.0)] {
            let mut m = ModalBank::new(&one_mode(hz as f32, t60 as f32), SampleRate::new(fs as f32));
            let n = (fs * t60 * 0.3) as usize;
            let refr = reference(f64::from(hz as f32), f64::from(t60 as f32), fs, n);
            let mut worst = 0.0f64;
            for i in 0..n {
                let o = m.tick(if i == 0 { 1.0 } else { 0.0 });
                worst = worst.max((f64::from(o.contact_velocity) - refr[i].0).abs());
            }
            assert!(worst < 2e-3, "fs {fs} hz {hz}: {worst}");
        }
    }

    #[test]
    fn lattice_rounding_beats_plain_rounding_on_long_decays() {
        let (fs, hz, t60) = (96000.0, 40.0, 40.0);
        let (r, th) = (libm::exp(-LN_1000 / (t60 * fs)), TWO_PI * hz / fs);
        let plain = ((r * libm::cos(th)) as f32, (r * libm::sin(th)) as f32);
        let lat = lattice_round(r, th);
        let rad = |c: f32, s: f32| libm::sqrt(f64::from(c) * f64::from(c) + f64::from(s) * f64::from(s));
        let eps = -libm::log(r);
        let err = |p: (f32, f32)| ((-libm::log(rad(p.0, p.1))) - eps).abs() / eps;
        assert!(err(lat) <= err(plain) + 1e-12);
        assert!(err(lat) < 0.02, "{}", err(lat));
    }

    #[test]
    fn energy_never_grows_and_silence_is_exact() {
        let mut p = one_mode(300.0, 0.4);
        p.count = 1;
        let mut m = ModalBank::new(&p, SampleRate::new(48000.0));
        let _ = m.tick(1.0);
        let mut last = m.energy();
        let mut grew = 0;
        for _ in 0..240000 {
            let _ = m.tick(0.0);
            let e = m.energy();
            if e > last * (1.0 + 1e-6) {
                grew += 1;
            }
            last = e;
        }
        assert_eq!(grew, 0);
        assert!(m.is_silent(), "flushed to exact zero: {}", m.energy());
    }

    #[test]
    fn damp_shortens_the_decay_and_pitch_scales_modes() {
        let mut m = ModalBank::new(&one_mode(500.0, 5.0), SampleRate::new(48000.0));
        let (r0, th0) = m.target(0);
        m.damp(1.0);
        let (r1, th1) = m.target(0);
        assert!(r1 < r0 && (th1 - th0).abs() < 1e-15);
        m.damp(0.0);
        m.set_pitch(2.0);
        let (_, th2) = m.target(0);
        assert!((th2 / th0 - 2.0).abs() < 1e-12);
    }

    #[test]
    fn modes_above_nyquist_are_dropped_and_two_hundred_modes_run() {
        let list: Vec<ModeSpec> = (1..=200)
            .map(|k| ModeSpec { ratio: 150.0 * k as f32, t60_s: 1.0, exc: 0.1, pick: 0.1, bridge: 0.1 })
            .collect();
        let p = ModalParams::from_modes(1.0, 0.05, &list);
        let mut m = ModalBank::new(&p, SampleRate::new(48000.0));
        assert_eq!(m.modes(), 200);
        let mut peak = 0.0f32;
        for i in 0..4800 {
            let o = m.tick(if i == 0 { 1.0 } else { 0.0 });
            assert!(o.bridge_force.is_finite());
            peak = peak.max(o.bridge_force.abs());
        }
        assert!(peak > 0.0);
        // modes above 0.49 fs (k > 156) contribute nothing
        assert!((157..200).all(|i| m.x[i] == 0.0));
    }
}
