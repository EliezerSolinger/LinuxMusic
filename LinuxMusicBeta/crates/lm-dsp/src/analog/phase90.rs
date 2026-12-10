//! The MXR Phase 90 (the 1974 script logo version: no feedback resistor, which the later block logo added) by its
//! equations; `spice/phase90.cir` is the reference circuit (the values of the DAFx24 paper on the pedal, which takes
//! them from the ElectroSmash schematic) and ngspice runs it as the A/B (`tests/spice_ab.rs`).
//!
//! The signal's way, at twice the rate: the input's coupling (C1 and R1 into R2: a high-pass of 33 Hz, R2 over R1 + R2 of a level) and its buffer; four
//! first order all-pass stages, each an op-amp with R3 = R4 (a gain of 2 on its non-inverting input, minus the input) whose
//! non-inverting input is fed by C2 from the stage's input and held by R5 in parallel with a JFET's channel: the
//! JFET is a voltage-controlled resistor, and it is solved as the circuit has it, not as a table of resistances: the
//! one node's equation (the capacitor's trapezoid, R5, and the channel's current by the gate voltage and the node's own
//! voltage, SPICE's Shichman-Hodges with the 2N5952's parameters) by Newton's method at each sample, so the resistance
//! follows the signal as well as the LFO (the channel's even distortion at large signals); the mixer, the input and the
//! last stage half each, which is the notch; and the output's coupling (C3 with R6, 22 Hz).
//!
//! The LFO is a triangle (the pedal's integrator and Schmitt trigger) whose volts sweep the four gates together: its
//! rate by SPEED and the gate's sweep (`VGS_MIN` to `VGS_MAX`, the channel from pinched off to about 1.4 k) are
//! this model's, not published numbers (see docs/analogicos.md).
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output.

use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
const OVERSAMPLING: usize = 2;

const C1: f64 = 0.01e-6;
const R1: f64 = 10e3;
const R2: f64 = 470e3;
const C2: f64 = 47e-9;
const R5: f64 = 24e3;
const C3: f64 = 47e-9;
const R6: f64 = 150e3;
/// The 2N5952 (the paper's): pinch-off, BETA = Idss / Vp^2 and the channel length modulation
const VP: f64 = -2.021;
const BETA: f64 = 5.367e-3 / (2.021 * 2.021);
const LAMBDA: f64 = 4e-3;
/// What the op-amps swing about their bias on 9 V (V)
const SWING: f64 = 3.5;
/// The gates' volts above the sources at the LFO's two ends (V): a channel pinched off, and one of about 1.4 kohm
pub const VGS_MIN: f64 = -2.10;
pub const VGS_MAX: f64 = -1.70;

/// The pedal's knob, 0 to 1, and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phase90Settings {
    pub speed: f64,
    /// The footswitch: the effect in, or the input as it is (crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for Phase90Settings {
    fn default() -> Self {
        Self { speed: 0.5, engaged: true }
    }
}

/// The LFO's rate (Hz) at SPEED (0 to 1): 0.2 Hz to 5 Hz, exponential
pub fn lfo_rate(speed: f64) -> f64 {
    0.2 * crate::math::exp(crate::math::log(25.0) * speed.clamp(0.0, 1.0))
}

/// The JFET's channel current (drain to source) and its slope by Vds, for Vgs and Vds of either sign (symmetric: the
/// drain and the source trade places)
#[inline]
fn jfet(vgs: f64, vds: f64) -> (f64, f64) {
    let channel = |vgs: f64, vds: f64| {
        let over = vgs - VP;
        if over <= 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let lam = 1.0 + LAMBDA * vds;
        if vds < over {
            let core = BETA * vds * (2.0 * over - vds);
            (core * lam, 2.0 * BETA * vds * lam, BETA * (2.0 * over - 2.0 * vds) * lam + core * LAMBDA)
        } else {
            let core = BETA * over * over;
            (core * lam, 2.0 * BETA * over * lam, core * LAMBDA)
        }
    };
    if vds >= 0.0 {
        let (i, _, d) = channel(vgs, vds);
        (i, d)
    } else {
        let (i, g, d) = channel(vgs - vds, -vds);
        (-i, g + d)
    }
}

/// The channel's small signal resistance at the gate's @p vgs (ohms): the ohmic region's 1 / (2 BETA (Vgs - Vp))
pub fn channel_ohms(vgs: f64) -> f64 {
    let over = vgs - VP;
    if over <= 0.0 { f64::INFINITY } else { 1.0 / (2.0 * BETA * over) }
}

/// One all-pass stage's node and capacitor
#[derive(Clone, Copy, Debug, Default)]
struct Stage {
    /// The node's voltage above the bias, and the capacitor's voltage and current at the last sample
    p: f64,
    vc: f64,
    ic: f64,
}

impl Stage {
    /// The stage's output for its input @p s (volts above the bias) with the gate at @p vgs
    #[inline]
    fn run(&mut self, s: f64, vgs: f64, gc: f64) -> f64 {
        let mut p = self.p;
        let known = gc * self.vc + self.ic;
        for _ in 0..16 {
            let (i, di) = jfet(vgs, p);
            // the capacitor's current (s - p) gc - known = p / R5 + i
            let f = gc * (s - p) - known - p / R5 - i;
            let df = -gc - 1.0 / R5 - di;
            let step = (f / df).clamp(-0.5, 0.5);
            p -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        self.ic = gc * (s - p - self.vc) - self.ic;
        self.vc = s - p;
        self.p = p;
        2.0 * p - s
    }
}

/// A first order high-pass (the bilinear transform), one channel
#[derive(Clone, Copy, Debug)]
struct HighPass {
    k: f64,
    x: f64,
    y: f64,
}

impl HighPass {
    fn new(tau: f64, rate: f64) -> Self {
        Self { k: 2.0 * tau * rate, x: 0.0, y: 0.0 }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = (self.k * (x - self.x) + (self.k - 1.0) * self.y) / (self.k + 1.0);
        self.x = x;
        self.y = y;
        y
    }
}

/// A Phase 90, one channel
#[derive(Debug)]
pub struct Phase90 {
    rate: f64,
    input: HighPass,
    output: HighPass,
    stages: [Stage; 4],
    gc: f64,
    /// The LFO's phase (0 to 1) and its step per sample
    phase: f64,
    step: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    engaged: f32,
    fade: f32,
    settings: Phase90Settings,
}

impl Phase90 {
    /// Prepared for @p sample_rate
    pub fn new(sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let mut p = Self {
            rate,
            input: HighPass::new((R1 + R2) * C1, rate),
            output: HighPass::new(R6 * C3, rate),
            stages: [Stage::default(); 4],
            gc: 2.0 * C2 * rate,
            phase: 0.0,
            step: 0.0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            fade: (1.0 / (0.001 * sample_rate)) as f32,
            settings: Phase90Settings { speed: -1.0, engaged: true },
        };
        p.set(&Phase90Settings::default());
        p
    }

    /// The knob
    pub fn set(&mut self, s: &Phase90Settings) {
        if s.speed != self.settings.speed {
            self.step = lfo_rate(s.speed) / self.rate;
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.input = HighPass::new((R1 + R2) * C1, self.rate);
        self.output = HighPass::new(R6 * C3, self.rate);
        self.stages = [Stage::default(); 4];
        self.phase = 0.0;
        self.up.reset();
        self.down.reset();
    }

    /// The LFO's gate volts at its phase: a triangle between [`VGS_MIN`] and [`VGS_MAX`]
    #[inline]
    fn gate(&self) -> f64 {
        let t = if self.phase < 0.5 { 2.0 * self.phase } else { 2.0 - 2.0 * self.phase };
        VGS_MIN + (VGS_MAX - VGS_MIN) * t
    }

    /// One sample at the oversampled rate, in volts, for the gate's @p vgs
    #[inline]
    fn tick(&mut self, v: f64, vgs: f64) -> f64 {
        let s1 = self.input.run(v) * R2 / (R1 + R2);
        let mut s = s1;
        for stage in &mut self.stages {
            s = SWING * crate::math::tanh(stage.run(s, vgs, self.gc) / SWING);
        }
        self.output.run(0.5 * (s1 + s))
    }

    /// One sample of the pedal with the gates held at @p vgs volts (the LFO stopped: for the measurements)
    pub fn process_gate(&mut self, x: &mut f32, vgs: f64) {
        let mut buffer = [0.0f32; 8];
        self.up.process(&mut buffer, *x);
        for sample in buffer.iter_mut().take(OVERSAMPLING) {
            *sample = (self.tick(f64::from(*sample) * VOLTS_PER_UNIT, vgs) / VOLTS_PER_UNIT) as f32;
        }
        *x = self.down.process(&mut buffer);
    }

    /// One sample of the pedal, in place
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let dry = *x;
        let target = if self.settings.engaged { 1.0 } else { 0.0 };
        self.engaged += (target - self.engaged).clamp(-self.fade, self.fade);
        let mut buffer = [0.0f32; 8];
        self.up.process(&mut buffer, *x);
        for sample in buffer.iter_mut().take(OVERSAMPLING) {
            let vgs = self.gate();
            self.phase += self.step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
            *sample = (self.tick(f64::from(*sample) * VOLTS_PER_UNIT, vgs) / VOLTS_PER_UNIT) as f32;
        }
        let wet = self.down.process(&mut buffer);
        *x = dry + (wet - dry) * self.engaged;
    }
}
