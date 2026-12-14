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

/// tanh by a cubic Hermite table (the slope is 1 - y^2) of uniform nodes up to `TANH_MAX`, kept as each segment's
/// polynomial in Horner form (a short dependent chain), where libm's takes over past it: the error is under 1e-8 and no
/// exponential is evaluated per sample
#[derive(Debug)]
struct Tanh {
    /// Each segment's y0, c1, c2 and c3 for y = y0 + t (c1 + t (c2 + t c3)), t the fraction of the segment
    nodes: Vec<[f64; 4]>,
}

const TANH_NODES: usize = 512;
const TANH_MAX: f64 = 9.0;

impl Tanh {
    fn new() -> Self {
        let h = TANH_MAX / TANH_NODES as f64;
        let node = |k: usize| {
            let y = crate::math::tanh(h * k as f64);
            (y, 1.0 - y * y)
        };
        let nodes = (0..TANH_NODES)
            .map(|k| {
                let ((y0, d0), (y1, d1)) = (node(k), node(k + 1));
                let dy = y1 - y0;
                [y0, h * d0, 3.0 * dy - h * (2.0 * d0 + d1), h * (d0 + d1) - 2.0 * dy]
            })
            .collect();
        Self { nodes }
    }

    #[inline]
    fn tanh(&self, x: f64) -> f64 {
        let a = x.abs();
        if a >= TANH_MAX {
            return crate::math::tanh(x);
        }
        let u = a * (TANH_NODES as f64 / TANH_MAX);
        let k = u as usize;
        let t = u - k as f64;
        let [y0, c1, c2, c3] = self.nodes[k];
        (y0 + t * (c1 + t * (c2 + t * c3))).copysign(x)
    }
}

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
/// drain and the source trade places). The solver below uses the same equations as per-gate polynomials ([`Channel`]);
/// this one is the plain statement, kept to check them
#[cfg(test)]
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

/// The channel's current by the node's voltage p for one gate voltage, the node's own conductance added: the stage's
/// equation is `h(p) = c`. The channel's equation is a polynomial in p for a given gate: in the ohmic region
/// `BETA p (2 over - p) (1 + LAMBDA |p|)` (a negative p is the drain and source traded: the same form with |p|), and past
/// the pinch (p >= over) `BETA over^2 (1 + LAMBDA p)`. These are the coefficients, computed once per sample for the four
/// stages (they share the gate)
#[derive(Clone, Copy, Debug)]
struct Channel {
    /// h(p) = a1 p + a2 p^2 + a3 p^3 for p >= 0 (`a2p`, `a3p`) and for p < 0 (`a2n`, `a3n`) while p < over
    a1: f64,
    a2p: f64,
    a3p: f64,
    a2n: f64,
    a3n: f64,
    /// The pinch voltage (infinite with the channel off) and, past it, h(p) = g p + sat0 + sat1 p
    over: f64,
    sat0: f64,
    sat1: f64,
    g: f64,
    /// 1 / a1 and the inverse's series p = x (1 + b2 x + b3 x^2) in x = c / a1, for c >= 0 and for c < 0
    inv_a1: f64,
    b2p: f64,
    b3p: f64,
    b2n: f64,
    b3n: f64,
    /// The gate is below the pinch-off (over <= 0): the channel conducts only for a p below `over`, in saturation
    pinched: bool,
}

impl Channel {
    /// The channel at the gate's @p vgs, the node's capacitor conductance being @p gc
    #[inline]
    fn new(vgs: f64, gc: f64) -> Self {
        let g = gc + 1.0 / R5;
        let over = vgs - VP;
        if over <= 0.0 {
            // pinched off for a positive p; a negative p (the source and drain traded) opens it past @p over
            return Self { a1: g, a2p: 0.0, a3p: 0.0, a2n: 0.0, a3n: 0.0, over: vgs - VP, sat0: 0.0, sat1: 0.0, g, pinched: true, inv_a1: 1.0 / g, b2p: 0.0, b3p: 0.0, b2n: 0.0, b3n: 0.0 };
        }
        let core = BETA * over * over;
        let a1 = g + 2.0 * BETA * over;
        let inv_a1 = 1.0 / a1;
        let (a2p, a3p) = (BETA * (2.0 * over * LAMBDA - 1.0), -BETA * LAMBDA);
        let (a2n, a3n) = (-BETA * (1.0 + 2.0 * over * LAMBDA), BETA * LAMBDA);
        let (k2p, k3p, k2n, k3n) = (a2p * inv_a1, a3p * inv_a1, a2n * inv_a1, a3n * inv_a1);
        Self {
            a1,
            a2p,
            a3p,
            a2n,
            a3n,
            inv_a1,
            b2p: -k2p,
            b3p: 2.0 * k2p * k2p - k3p,
            b2n: -k2n,
            b3n: 2.0 * k2n * k2n - k3n,
            over,
            sat0: core,
            sat1: core * LAMBDA,
            g,
            pinched: false,
        }
    }

    /// h(p) and its slope
    #[inline]
    fn h(&self, p: f64) -> (f64, f64) {
        if self.pinched {
            if p >= self.over {
                return (self.g * p, self.g);
            }
            // the drain and source traded, in saturation: -BETA (over - p)^2 (1 - LAMBDA p)
            let w = self.over - p;
            let lam = 1.0 - LAMBDA * p;
            return (self.g * p - BETA * w * w * lam, self.g + BETA * w * (2.0 * lam + LAMBDA * w));
        }
        if p >= self.over {
            (self.g * p + self.sat0 + self.sat1 * p, self.g + self.sat1)
        } else if p >= 0.0 {
            (p * (self.a1 + p * (self.a2p + p * self.a3p)), self.a1 + p * (2.0 * self.a2p + 3.0 * self.a3p * p))
        } else {
            (p * (self.a1 + p * (self.a2n + p * self.a3n)), self.a1 + p * (2.0 * self.a2n + 3.0 * self.a3n * p))
        }
    }

    /// The solution of h(p) = c: the series of the inverse (cubic, for the ohmic region's polynomial) as the start, then
    /// Newton's method. The start is within a few parts in a hundred thousand of the answer for the levels of a guitar
    /// and each step squares the error (times a constant under 1 per volt): the loop ends when a step is under 1e-4
    /// volts, which leaves an error under 1e-9 volts (and under 1e-10 for the levels of a guitar)
    #[inline]
    fn solve(&self, c: f64) -> f64 {
        let x = c * self.inv_a1;
        let (b2, b3) = if c >= 0.0 { (self.b2p, self.b3p) } else { (self.b2n, self.b3n) };
        let mut p = x * (1.0 + x * (b2 + x * b3));
        for _ in 0..24 {
            let (h, dh) = self.h(p);
            let step = ((h - c) / dh).clamp(-0.5, 0.5);
            p -= step;
            if step.abs() < 1e-4 {
                break;
            }
        }
        p
    }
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
    /// The stage's output for its input @p s (volts above the bias) with the gate's @p channel
    #[inline]
    fn run(&mut self, s: f64, channel: &Channel, gc: f64) -> f64 {
        let known = gc * self.vc + self.ic;
        // the capacitor's current (s - p) gc - known = p / R5 + i
        let p = channel.solve(gc * s - known);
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
    swing: Tanh,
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
            swing: Tanh::new(),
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
        let channel = Channel::new(vgs, self.gc);
        for stage in &mut self.stages {
            s = SWING * self.swing.tanh(stage.run(s, &channel, self.gc) / SWING);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The polynomials against the plain statement of the channel, and the solution against its equation
    #[test]
    fn the_solver_follows_the_channel_equations() {
        let gc = 2.0 * C2 * 96000.0;
        let tanh = Tanh::new();
        let mut worst = 0.0f64;
        for k in 0..=40 {
            let vgs = -2.2 + 0.015 * f64::from(k);
            let ch = Channel::new(vgs, gc);
            for j in -400..=400 {
                let p = f64::from(j) * 0.01;
                let (i, di) = jfet(vgs, p);
                let (h, dh) = ch.h(p);
                assert!((h - (gc + 1.0 / R5) * p - i).abs() < 1e-12 * (1.0 + h.abs()), "{vgs} {p}");
                assert!((dh - (gc + 1.0 / R5) - di).abs() < 1e-12 * (1.0 + dh.abs()), "{vgs} {p}");
                let c = h;
                let q = ch.solve(c);
                worst = worst.max((q - p).abs());
            }
        }
        assert!(worst < 2e-9, "the solution is off by {worst}");
        let mut worst = 0.0f64;
        for k in -30000..=30000 {
            let x = f64::from(k) * 0.0005;
            worst = worst.max((tanh.tanh(x) - crate::math::tanh(x)).abs());
        }
        assert!(worst < 1e-8, "tanh table off by {worst}");
    }
}
