//! The bidirectional digital waveguide string (docs 4.1) and the loop design it shares with the extended
//! Karplus-Strong string (`eks`).
//!
//! ```text
//!            right rail (velocity wave, nut -> bridge)
//!   nut  +-----------------[ delay ]----------------+  bridge
//!    ^   |                                          v     rb (-1: rigid), force out, sympathetic drive in
//!    |   +-----------------[ delay ]----------------+
//!    |        left rail (bridge -> nut)             |
//!    +-- dispersion allpass, loss filter, nut reflection (-1)
//! ```
//!
//! Waves are *velocity* waves with unit wave impedance: the string velocity at a point is the sum of the two
//! rails there, a force at a point adds half of itself to each rail, the force on the bridge is `a (1 - rb)`
//! (`2 a` for a rigid bridge). The excitation and the contact velocity sit at a fraction `excite_pos` of the length
//! measured from the bridge (pluck near the bridge is bright); the pickup reads at `pickup_pos`.
//!
//! Tuning (Hz-true): the fundamental is pinned exactly. The loop's phase condition `w tau(w) = 2 pi` is solved
//! at the sounding fundamental with the *actual* phase delays of the loss filter, the dispersion cascade and the two
//! fractional reads; the dispersion coefficient is fitted so the higher partials land on
//! `f_k = k f_1 sqrt(1 + B k^2) / sqrt(1 + B)`. See `dispersion`, `loss`.
//!
//! Re-termination (legato, hammer-on, pull-off, fret change): `set_pitch` on a string that still has energy does
//! not re-excite it, it glides both rails' delays to the new length over `glide_s` (modulation-safe Lagrange
//! reads), while the loss and dispersion filters switch to their new design. `set_nut_reflection` is the finger
//! or fret termination: a gain below 1 in magnitude loses energy at every nut bounce.
//!
//! Cost of a retune: the design is one loss fit, one dispersion fit and a few trigonometric sweeps over at most 20
//! partials, about 0.2 ms: done at note start, not per sample.

use super::dispersion::{self, Dispersion, DispersionFit, MAX_FIT_PARTIALS};
use super::loss::{self, LN_1000, LossFilter, LossFit, T60Curve, TWO_PI};
use crate::numeric::flush;
use crate::rate::SampleRate;
use crate::stage::{MAX_TAPS, Resonator, ResonatorOut, Stage, TapReading};
use lm_dsp::fractional_delay::{
    FractionalDelay, allpass1_phase_delay, read3_delay_for_phase_delay, read3_gain, read3_phase_delay, read3_weights,
};

/// Parameters of a string (waveguide or EKS). Hz, seconds and fractions only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringParams {
    /// Sounding fundamental the string is built at, Hz (`set_pitch` changes it).
    pub pitch_hz: f32,
    /// Inharmonicity coefficient `B` (0 = harmonic).
    pub inharmonicity: f32,
    /// Dispersion allpass sections (0 = none; see `dispersion::choose_sections`).
    pub sections: u8,
    /// Decay time against frequency.
    pub t60: T60Curve,
    /// T60 at full `damp(1)`, seconds.
    pub damped_t60_s: f32,
    /// Bridge reflection, `-1` rigid; magnitude at most 1 (waveguide only).
    pub bridge_reflection: f32,
    /// Nut / fret reflection, `-1` rigid; magnitude at most 1 (waveguide only).
    pub nut_reflection: f32,
    /// Excitation point as a fraction of the length from the bridge (pluck comb in the EKS), `0 < x < 1`.
    pub excite_pos: f32,
    /// Pickup point as a fraction of the length from the bridge (waveguide).
    pub pickup_pos: f32,
    /// Lowest pitch the string will be asked for, Hz (sizes the delay lines).
    pub min_pitch_hz: f32,
    /// Length of the glide of a re-termination, seconds.
    pub glide_s: f32,
    /// Vibrating length in metres (scale length or fretted length): only turns the pickup's tap positions in
    /// metres from the bridge into fractions of the string.
    pub length_m: f32,
}

impl Default for StringParams {
    fn default() -> Self {
        Self {
            pitch_hz: 110.0,
            inharmonicity: 0.0,
            sections: 0,
            t60: T60Curve::two_point(100.0, 4.0, 4000.0, 0.8),
            damped_t60_s: 0.08,
            bridge_reflection: -1.0,
            nut_reflection: -1.0,
            excite_pos: 0.2,
            pickup_pos: 0.15,
            min_pitch_hz: 20.0,
            glide_s: 0.005,
            length_m: 0.65,
        }
    }
}

/// The highest pitch a string is built for, as a fraction of the sample rate.
pub const MAX_PITCH_RATIO: f64 = 1.0 / 16.0;

/// The product of a loop design.
#[derive(Clone, Copy, Debug)]
pub struct LoopDesign {
    /// Dispersion cascade.
    pub dispersion: DispersionFit,
    /// Loss filter.
    pub loss: LossFit,
    /// Effective delay (samples) of each line, `read-after-write` semantics; the lines sum to the pure delay.
    pub tau_eff: [f64; 2],
    /// Argument of the 4-point read of each line (feed to the reader).
    pub read_delay: [f64; 2],
    /// Lines used (1 or 2).
    pub lines: usize,
    /// Period of the fundamental in samples.
    pub period: f64,
    /// Total loop phase delay of the loss filter and the dispersion at the fundamental.
    pub tau_filters: f64,
}

/// Design the loop of a string at the sounding fundamental `f1` (Hz) at rate `fs`.
///
/// `offsets[i]` is how many samples later than its read argument line `i` is effectively read (1 for a line
/// read before it is written in the tick, 0 after): one entry for a single-loop (EKS) string, two for the
/// waveguide's rails.
pub fn design_loop(fs: f64, f1: f64, b: f64, sections: usize, curve: &T60Curve, offsets: &[f64]) -> LoopDesign {
    let lines = offsets.len().clamp(1, 2);
    let w1 = TWO_PI * f1 / fs;
    let p1 = fs / f1;
    // partials below 0.45 fs, up to the limit
    let mut n = 0;
    let mut w = [0.0f64; MAX_FIT_PARTIALS];
    let mut gains = [0.0f64; MAX_FIT_PARTIALS];
    for k in 1..=MAX_FIT_PARTIALS.min(20) {
        let f = f1 * dispersion::partial_ratio(k, b);
        if f > 0.45 * fs && k > 1 {
            break;
        }
        w[k - 1] = TWO_PI * f / fs;
        gains[k - 1] = loss::period_gain(f1, curve.at(f));
        n = k;
    }
    let p_max = loss::max_pole_for_delay(w1, 0.125 * p1);
    let mut disp = DispersionFit { a: 0.0, sections, rms_cents: 0.0, max_cents: 0.0 };
    let mut loss_fit = LossFit { g: 0.999, p: [0.0, 0.0], rms_rel_err: 0.0 };
    let mut read = [1.0f64; 2];
    let mut tau_eff = [p1 / lines as f64; 2];
    for i in 0..lines {
        read[i] = (tau_eff[i] - offsets[i]).max(1.0);
    }
    for _pass in 0..3 {
        // loss with the interpolation gain compensated
        let mut targets = [(0.0f64, 0.0f64); MAX_FIT_PARTIALS];
        for k in 0..n {
            let mut interp_nepers = 0.0;
            for i in 0..lines {
                interp_nepers -= libm::log(read3_gain(read[i], w[k]).max(1e-3));
            }
            // what is left for the loss filter once the interpolators' own HF loss is paid; where they already
            // lose more than the target, keep a fraction of it (a fit chasing a lossless target would drag the
            // low partials' decay out with it)
            let want = -libm::log(gains[k]);
            let left = (want - interp_nepers).max(0.15 * want);
            targets[k] = (w[k], libm::exp(-left));
        }
        loss_fit = loss::fit_loss(&targets[..n], p_max);
        // everything but the pure delay and the dispersion, per partial
        let mut other = [0.0f64; MAX_FIT_PARTIALS];
        for k in 0..n {
            let mut t = loss_fit.phase_delay(w[k]);
            for i in 0..lines {
                t += read3_phase_delay(read[i], w[k]);
            }
            other[k] = t;
        }
        disp = dispersion::fit(sections, &w[..n], &other[..n]);
        let tau_loss1 = loss_fit.phase_delay(w1);
        let tau_ap1 = dispersion::cascade_phase_delay(disp.a, disp.sections, w1);
        let l_target = (p1 - tau_loss1 - tau_ap1).max(2.0 * lines as f64 + 2.0);
        for i in 0..lines {
            tau_eff[i] = l_target / lines as f64;
            read[i] = read3_delay_for_phase_delay((tau_eff[i] - offsets[i]).max(1.0), w1);
        }
    }
    let tau_filters = loss_fit.phase_delay(w1) + disp.sections as f64 * allpass1_phase_delay(disp.a, w1);
    LoopDesign { dispersion: disp, loss: loss_fit, tau_eff, read_delay: read, lines, period: p1, tau_filters }
}

/// Per-round-trip loss the damper adds at full `damp(1)`: nepers per period of the fundamental.
fn damper_nepers(f1: f64, damped_t60: f64) -> f64 {
    LN_1000 / (damped_t60.max(0.005) * f1)
}

/// A waveguide string, one element. See the module docs.
#[derive(Debug)]
pub struct Waveguide {
    fs: f64,
    p: StringParams,
    pitch: f64,
    design: LoopDesign,
    right: FractionalDelay,
    left: FractionalDelay,
    dr: f64,
    dl: f64,
    dr_step: f64,
    dl_step: f64,
    ramp: u32,
    wr: (usize, [f32; 4]),
    wl: (usize, [f32; 4]),
    disp: Dispersion,
    loss: LossFilter,
    base_g: f32,
    damp: f32,
    drive: f32,
    env: f32,
    mot: f32,
    mot_pole: f32,
    mot_gain: f32,
    nut_gain: f32,
    bridge_gain: f32,
    exc_age_r: f64,
    exc_age_l: f64,
    pick_age_r: f64,
    pick_age_l: f64,
    tap_frac: [f64; MAX_TAPS],
    tap_age_r: [f64; MAX_TAPS],
    tap_age_l: [f64; MAX_TAPS],
    tap_disp: [f32; MAX_TAPS],
    tap_vel: [f32; MAX_TAPS],
    tap_count: usize,
    tap_pole: f32,
    tap_gain: f32,
}

impl Waveguide {
    /// The loop design in use (fit quality, delays).
    pub fn design(&self) -> &LoopDesign {
        &self.design
    }

    /// The sounding fundamental in Hz.
    pub fn pitch_hz(&self) -> f64 {
        self.pitch
    }

    /// True once the string has decayed to nothing (the voice can be reclaimed).
    pub fn is_silent(&self) -> bool {
        self.env < 1e-9
    }

    /// Sum of squares of the two rails (a measure of the energy in the string, for tests and voice management).
    pub fn rail_energy(&self) -> f64 {
        let l = (self.design.tau_eff[0] + self.design.tau_eff[1]) as usize + 8;
        let mut e = 0.0f64;
        for n in 0..l.min(self.right.max_delay()) {
            let (a, b) = (f64::from(self.right.tap(n)), f64::from(self.left.tap(n)));
            e += a * a + b * b;
        }
        e
    }

    /// Velocity of the string at a fraction `x` of its length from the bridge.
    pub fn velocity_at(&self, x: f32) -> f32 {
        let x = f64::from(x).clamp(0.0, 1.0);
        let lr = self.design.tau_eff[0];
        let ll = self.design.tau_eff[1];
        self.right.read_linear(lr * (1.0 - x)) + self.left.read_linear(ll * x)
    }

    /// Finger or fret termination at the nut end: reflection `-1 .. 0` (magnitude is the share of the wave
    /// that comes back); `-1` rigid.
    pub fn set_nut_reflection(&mut self, r: f32) {
        self.nut_gain = r.clamp(-1.0, 0.0);
    }

    fn positions(&mut self) {
        let lr = self.design.tau_eff[0];
        let ll = self.design.tau_eff[1];
        let lh = 0.5 * (lr + ll);
        let clampx = |x: f64| x.clamp(3.0 / lh, 1.0 - 4.0 / lh);
        let xe = clampx(f64::from(self.p.excite_pos));
        let xp = clampx(f64::from(self.p.pickup_pos));
        self.exc_age_r = lr * (1.0 - xe);
        self.exc_age_l = ll * xe;
        self.pick_age_r = lr * (1.0 - xp);
        self.pick_age_l = ll * xp;
        for i in 0..self.tap_count {
            let x = clampx(self.tap_frac[i]);
            self.tap_age_r[i] = lr * (1.0 - x);
            self.tap_age_l[i] = ll * x;
        }
    }

    fn apply_damp_gain(&mut self) {
        let n = damper_nepers(self.pitch, f64::from(self.p.damped_t60_s));
        let g = f64::from(self.base_g) * libm::exp(-f64::from(self.damp) * n);
        self.loss.set_gain_target(g as f32);
    }

    /// Re-terminate at `hz` with an explicit glide time (seconds); 0 jumps.
    pub fn retermination(&mut self, hz: f32, glide_s: f32) {
        let fs = self.fs;
        let hz = f64::from(hz).clamp(f64::from(self.p.min_pitch_hz), fs * MAX_PITCH_RATIO);
        self.pitch = hz;
        let d =
            design_loop(fs, hz, f64::from(self.p.inharmonicity), self.p.sections as usize, &self.p.t60, &[0.0, 1.0]);
        self.disp.set(&d.dispersion);
        self.loss.set(&d.loss, fs);
        self.base_g = d.loss.g as f32;
        self.design = d;
        self.mot_gain = (TWO_PI * hz / fs) as f32;
        self.mot_pole = libm::exp(-TWO_PI * hz / fs / 8.0) as f32;
        self.tap_pole = libm::exp(-TWO_PI * hz / fs / 16.0) as f32;
        self.apply_damp_gain();
        self.positions();
        let glide = (f64::from(glide_s) * fs) as u32;
        if self.env > 1e-5 && glide > 1 {
            self.ramp = glide;
            self.dr_step = (d.read_delay[0] - self.dr) / f64::from(glide);
            self.dl_step = (d.read_delay[1] - self.dl) / f64::from(glide);
        } else {
            self.ramp = 0;
            self.dr = d.read_delay[0];
            self.dl = d.read_delay[1];
            self.wr = read3_weights(self.dr);
            self.wl = read3_weights(self.dl);
        }
    }
}

impl Stage for Waveguide {
    type Params = StringParams;

    fn new(p: &StringParams, rate: SampleRate) -> Self {
        let fs = rate.hz_f64();
        let min = f64::from(p.min_pitch_hz).max(1.0);
        let cap = (fs / min) as usize / 2 + 16;
        let design = design_loop(
            fs,
            f64::from(p.pitch_hz),
            f64::from(p.inharmonicity),
            p.sections as usize,
            &p.t60,
            &[0.0, 1.0],
        );
        let mut w = Self {
            fs,
            p: *p,
            pitch: f64::from(p.pitch_hz),
            design,
            right: FractionalDelay::new(cap),
            left: FractionalDelay::new(cap),
            dr: 1.0,
            dl: 1.0,
            dr_step: 0.0,
            dl_step: 0.0,
            ramp: 0,
            wr: read3_weights(1.0),
            wl: read3_weights(1.0),
            disp: Dispersion::new(&design.dispersion),
            loss: LossFilter::new(&design.loss, fs),
            base_g: design.loss.g as f32,
            damp: 0.0,
            drive: 0.0,
            env: 0.0,
            mot: 0.0,
            mot_pole: 0.0,
            mot_gain: 0.0,
            nut_gain: p.nut_reflection.clamp(-1.0, 0.0),
            bridge_gain: p.bridge_reflection.clamp(-1.0, 0.0),
            exc_age_r: 0.0,
            exc_age_l: 0.0,
            pick_age_r: 0.0,
            pick_age_l: 0.0,
            tap_frac: [0.0; MAX_TAPS],
            tap_age_r: [0.0; MAX_TAPS],
            tap_age_l: [0.0; MAX_TAPS],
            tap_disp: [0.0; MAX_TAPS],
            tap_vel: [0.0; MAX_TAPS],
            tap_count: 0,
            tap_pole: 0.0,
            tap_gain: (1.0 / fs) as f32,
        };
        w.retermination(p.pitch_hz, 0.0);
        w
    }

    fn retune(&mut self, p: &StringParams, _rate: SampleRate) {
        self.p = *p;
        self.nut_gain = p.nut_reflection.clamp(-1.0, 0.0);
        self.bridge_gain = p.bridge_reflection.clamp(-1.0, 0.0);
        let glide = p.glide_s;
        self.retermination(self.pitch as f32, glide);
    }

    fn reset(&mut self) {
        self.right.clear();
        self.left.clear();
        self.disp.reset();
        self.loss.reset();
        self.drive = 0.0;
        self.env = 0.0;
        self.mot = 0.0;
        self.tap_disp = [0.0; MAX_TAPS];
        self.tap_vel = [0.0; MAX_TAPS];
        self.ramp = 0;
        self.dr = self.design.read_delay[0];
        self.dl = self.design.read_delay[1];
        self.wr = read3_weights(self.dr);
        self.wl = read3_weights(self.dl);
    }
}

impl Resonator for Waveguide {
    fn set_pitch(&mut self, hz: f32) {
        let glide = self.p.glide_s;
        self.retermination(hz, glide);
    }

    fn damp(&mut self, amount: f32) {
        self.damp = amount.clamp(0.0, 1.0);
        self.apply_damp_gain();
    }

    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        let force_in = if force_in.is_finite() { force_in } else { 0.0 };
        if self.ramp > 0 {
            self.dr += self.dr_step;
            self.dl += self.dl_step;
            self.ramp -= 1;
            if self.ramp == 0 {
                self.dr = self.design.read_delay[0];
                self.dl = self.design.read_delay[1];
            }
            self.wr = read3_weights(self.dr);
            self.wl = read3_weights(self.dl);
        }
        // nut end: left rail out -> dispersion -> loss -> reflection -> right rail in
        let b = self.left.read3_with(self.wl.0, &self.wl.1);
        let c = flush(self.nut_gain * self.loss.tick(self.disp.tick(b)));
        if !c.is_finite() {
            self.reset();
            return ResonatorOut::default();
        }
        self.right.write(c);
        // bridge end
        let a = self.right.read3_with(self.wr.0, &self.wr.1);
        let vl = flush(self.bridge_gain * a + self.drive);
        self.drive = 0.0;
        self.left.write(vl);
        // excitation, then what the contact and the pickup see
        if force_in != 0.0 {
            self.right.add_at(self.exc_age_r, 0.5 * force_in);
            self.left.add_at(self.exc_age_l, 0.5 * force_in);
        }
        let contact = self.right.read_linear(self.exc_age_r) + self.left.read_linear(self.exc_age_l);
        let pick_v = self.right.read_linear(self.pick_age_r) + self.left.read_linear(self.pick_age_l);
        self.mot = flush(self.mot * self.mot_pole + pick_v * self.mot_gain);
        for i in 0..self.tap_count {
            let v = self.right.read_linear(self.tap_age_r[i]) + self.left.read_linear(self.tap_age_l[i]);
            self.tap_vel[i] = v;
            self.tap_disp[i] = flush(self.tap_disp[i] * self.tap_pole + v * self.tap_gain);
        }
        let bridge_force = a - self.bridge_gain * a;
        self.env = (self.env * 0.9998).max(a.abs()).max(force_in.abs());
        ResonatorOut { bridge_force, contact_velocity: contact, motion: self.mot }
    }

    fn drive(&mut self, force: f32) {
        self.drive += 0.5 * force;
    }

    /// Taps in metres from the bridge (fractions of `length_m`). Each reads the sum of the two travelling waves
    /// there, linearly interpolated, and integrates it (a leaky integrator with its corner at a sixteenth of the
    /// fundamental) to the displacement, in the units of the string's force input divided by the rate. A tap at
    /// `L/4` therefore sees no 4th or 8th harmonic. Needs `length_m > 0`.
    fn set_taps(&mut self, positions_m: &[f32]) {
        let n = positions_m.len().min(MAX_TAPS);
        let len = f64::from(self.p.length_m).max(1e-3);
        for i in 0..n {
            self.tap_frac[i] = (f64::from(positions_m[i]) / len).clamp(0.0, 1.0);
        }
        self.tap_count = n;
        self.tap_disp = [0.0; MAX_TAPS];
        self.tap_vel = [0.0; MAX_TAPS];
        self.positions();
    }

    fn read_taps(&self, out: &mut TapReading) {
        out.count = self.tap_count as u8;
        out.displacement = self.tap_disp;
        out.velocity = self.tap_vel;
        out.motion_h = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn pluck(w: &mut Waveguide, n: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let o = w.tick(if i == 0 { 1.0 } else { 0.0 });
            out.push(o.bridge_force);
        }
        out
    }

    #[test]
    fn design_pins_the_fundamental_phase_exactly() {
        for &fs in &[44100.0, 48000.0, 96000.0] {
            for &f1 in &[41.2, 110.0, 440.0, 1760.0] {
                let d = design_loop(fs, f1, 3e-4, 2, &T60Curve::two_point(100.0, 4.0, 4000.0, 0.8), &[0.0, 1.0]);
                let w1 = TWO_PI * f1 / fs;
                let total = read3_phase_delay(d.read_delay[0], w1)
                    + 0.0
                    + read3_phase_delay(d.read_delay[1], w1)
                    + 1.0
                    + d.tau_filters;
                assert!((total - fs / f1).abs() < 1e-8, "fs {fs} f {f1}: {total} vs {}", fs / f1);
            }
        }
    }

    #[test]
    fn silence_stays_exactly_silent_and_reset_works() {
        let rate = SampleRate::new(48000.0);
        let mut w = Waveguide::new(&StringParams::default(), rate);
        for _ in 0..1000 {
            let o = w.tick(0.0);
            assert_eq!(o.bridge_force, 0.0);
            assert_eq!(o.motion, 0.0);
        }
        pluck(&mut w, 300);
        w.reset();
        assert!(w.is_silent());
        assert_eq!(w.tick(0.0), ResonatorOut::default());
    }

    #[test]
    fn nan_input_resets_the_string() {
        let mut w = Waveguide::new(&StringParams::default(), SampleRate::new(48000.0));
        let _ = w.tick(f32::NAN);
        for _ in 0..4000 {
            let o = w.tick(0.0);
            assert!(o.bridge_force.is_finite() && o.motion.is_finite());
        }
    }
}
