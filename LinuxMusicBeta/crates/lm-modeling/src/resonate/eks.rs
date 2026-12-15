//! Extended Karplus-Strong string (docs 4.2): the economy engine.
//!
//! Jaffe and Smith, "Extensions of the Karplus-Strong plucked-string algorithm", CMJ 7(2), 1983; Karplus and
//! Strong, CMJ 7(2), 1983. One loop: a delay line, the dispersion allpass (stiffness), the loss filter (decay and
//! the dynamics lowpass in one) and the tuning in the delay's fractional read; the pick position is the comb
//! `1 - z^-(beta P)` on the excitation. It has the same design as the waveguide (`waveguide::design_loop`), so
//! at equal parameters the partials and their decay agree; what it does not have is the second rail: no
//! bridge force separate from the loop, no contact velocity, no string re-termination (a glide moves the whole
//! loop). `bridge_force`, `contact_velocity` and `motion` all return the loop's output.
//!
//! The existing `lm_dsp::vibed::VibratingString` stays untouched (legacy parity).

use super::dispersion::Dispersion;
use super::loss::{LN_1000, LossFilter, TWO_PI};
use super::waveguide::{LoopDesign, MAX_PITCH_RATIO, StringParams, design_loop};
use crate::numeric::flush;
use crate::rate::SampleRate;
use crate::stage::{Resonator, ResonatorOut, Stage};
use super::rail_read::RailRead;
use lm_dsp::fractional_delay::FractionalDelay;

/// An extended Karplus-Strong string.
#[derive(Debug)]
pub struct Eks {
    fs: f64,
    p: StringParams,
    pitch: f64,
    design: LoopDesign,
    line: FractionalDelay,
    pick: FractionalDelay,
    d: f64,
    d_step: f64,
    ramp: u32,
    w: RailRead,
    disp: Dispersion,
    loss: LossFilter,
    base_g: f32,
    damp: f32,
    drive: f32,
    env: f32,
    pick_delay: f64,
}

impl Eks {
    /// The loop design in use.
    pub fn design(&self) -> &LoopDesign {
        &self.design
    }

    /// True once the string has decayed to nothing.
    pub fn is_silent(&self) -> bool {
        self.env < 1e-9
    }

    fn apply_pitch(&mut self, hz: f64, glide_s: f64) {
        let fs = self.fs;
        let hz = hz.clamp(f64::from(self.p.min_pitch_hz), fs * MAX_PITCH_RATIO);
        self.pitch = hz;
        self.w.set_fundamental(TWO_PI * hz / fs);
        let d = design_loop(fs, hz, f64::from(self.p.inharmonicity), self.p.sections as usize, &self.p.t60, &[1.0]);
        self.disp.set(&d.dispersion);
        self.loss.set(&d.loss, fs);
        self.base_g = d.loss.g as f32;
        self.design = d;
        let n = LN_1000 / (f64::from(self.p.damped_t60_s).max(0.005) * hz);
        let g = f64::from(self.base_g) * libm::exp(-f64::from(self.damp) * n);
        self.loss.set_gain_target(g as f32);
        self.pick_delay = (f64::from(self.p.excite_pos) * fs / hz).clamp(1.0, (self.pick.max_delay() - 2) as f64);
        let glide = (glide_s * fs) as u32;
        if self.env > 1e-5 && glide > 1 {
            self.ramp = glide;
            self.d_step = (d.read_delay[0] - self.d) / f64::from(glide);
        } else {
            self.ramp = 0;
            self.d = d.read_delay[0];
            self.w.set(self.d);
        }
    }
}

impl Stage for Eks {
    type Params = StringParams;

    fn new(p: &StringParams, rate: SampleRate) -> Self {
        let fs = rate.hz_f64();
        let cap = (fs / f64::from(p.min_pitch_hz).max(1.0)) as usize + 16;
        let design =
            design_loop(fs, f64::from(p.pitch_hz), f64::from(p.inharmonicity), p.sections as usize, &p.t60, &[1.0]);
        let mut s = Self {
            fs,
            p: *p,
            pitch: f64::from(p.pitch_hz),
            design,
            line: FractionalDelay::new(cap),
            pick: FractionalDelay::new(cap),
            d: 1.0,
            d_step: 0.0,
            ramp: 0,
            w: RailRead::new(TWO_PI * f64::from(p.pitch_hz) / fs, 1.0),
            disp: Dispersion::new(&design.dispersion),
            loss: LossFilter::new(&design.loss, fs),
            base_g: design.loss.g as f32,
            damp: 0.0,
            drive: 0.0,
            env: 0.0,
            pick_delay: 1.0,
        };
        s.apply_pitch(f64::from(p.pitch_hz), 0.0);
        s
    }

    fn retune(&mut self, p: &StringParams, _rate: SampleRate) {
        self.p = *p;
        self.apply_pitch(self.pitch, f64::from(p.glide_s));
    }

    fn reset(&mut self) {
        self.line.clear();
        self.w.clear();
        self.pick.clear();
        self.disp.reset();
        self.loss.reset();
        self.drive = 0.0;
        self.env = 0.0;
        self.ramp = 0;
        self.d = self.design.read_delay[0];
        self.w.set(self.d);
    }
}

impl Resonator for Eks {
    fn set_pitch(&mut self, hz: f32) {
        self.apply_pitch(f64::from(hz), f64::from(self.p.glide_s));
    }

    fn damp(&mut self, amount: f32) {
        self.damp = amount.clamp(0.0, 1.0);
        let n = LN_1000 / (f64::from(self.p.damped_t60_s).max(0.005) * self.pitch);
        let g = f64::from(self.base_g) * libm::exp(-f64::from(self.damp) * n);
        self.loss.set_gain_target(g as f32);
    }

    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        let force_in = if force_in.is_finite() { force_in } else { 0.0 };
        if self.ramp > 0 {
            self.d += self.d_step;
            self.ramp -= 1;
            if self.ramp == 0 {
                self.d = self.design.read_delay[0];
            }
            self.w.set(self.d);
        }
        // pick-position comb on the excitation
        self.pick.write(force_in);
        let u = force_in - self.pick.read_linear(self.pick_delay) + self.drive;
        self.drive = 0.0;
        let y = flush(self.loss.tick(self.disp.tick(self.w.read(&self.line))));
        if !y.is_finite() {
            self.reset();
            return ResonatorOut::default();
        }
        self.line.write(flush(y + u));
        self.env = (self.env * 0.9998).max(y.abs()).max(force_in.abs());
        ResonatorOut { bridge_force: y, contact_velocity: y, motion: y }
    }

    fn drive(&mut self, force: f32) {
        self.drive += force;
    }
}
