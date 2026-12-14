//! The Ibanez TS808 Tube Screamer by its equations; `spice/ts808.cir` is the reference circuit (Nash Reilly's LTSpice
//! model of the pedal, whose values are the pedal's) and ngspice runs it as the A/B (`tests/spice_ab.rs`).
//!
//! The signal's way, at twice the rate: the input buffer and the coupling (passive networks, by their nodal
//! equations: [`NetworkFilter`]); the clipping stage, a JRC4558 half as a non-inverting amplifier, the gain network 4.7k with
//! 0.047u to ground and, in the feedback, 51k and DRIVE with 51p and a pair of 1N4148 across them: what the feedback
//! network takes is one voltage, solved at each sample (the diodes' equation, the capacitor's trapezoid), the op-amp's
//! gain-bandwidth a pole on its output; the tone stage, the other half, which is one rational function of s (the
//! passive low-pass R8 C3 loaded by the tone network, and the amplifier whose gain the tone pot sets), as a biquad; the
//! volume and the output buffer, a network again.
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output (an instrument's signal: a guitar's
//! 100 mV to 1 V).

use super::network::{Network, NetworkFilter, Part};
use crate::filters::Biquad;
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
const OVERSAMPLING: usize = 2;

// The parts (the pedal's, `spice/ts808.cir`)
const C1: f64 = 0.02e-6;
const R3: f64 = 1e3;
const R2_BIAS: f64 = 510e3;
/// The follower's base: its input resistance (beta Re), with R2
const R_BASE: f64 = 1e6;
/// An emitter follower at 1 mA (gm 40 mS) into 10 k
const FOLLOWER: f64 = 0.04 * 10e3 / (1.0 + 0.04 * 10e3);
const C2: f64 = 1e-6;
const R4: f64 = 10e3;
const R6: f64 = 4.7e3;
const C5: f64 = 0.047e-6;
const R5: f64 = 51e3;
const C4: f64 = 51e-12;
const R8: f64 = 1e3;
const C3: f64 = 0.22e-6;
const R9: f64 = 10e3;
const R10: f64 = 1e3;
const R11: f64 = 220.0;
const C6: f64 = 0.22e-6;
const R14: f64 = 1e3;
const C7: f64 = 1e-6;
const C8: f64 = 1e-6;
const R_OUT_BIAS: f64 = 1.0 / (1.0 / 510e3 + 1.0 / 510e3 + 1.0 / 1e6);
const DRIVE_POT: f64 = 500e3;
const TONE_POT: f64 = 20e3;
const VOLUME_POT: f64 = 100e3;
/// The 1N4148 (SPICE's): saturation current and emission times the thermal voltage
const DIODE_IS: f64 = 2.52e-9;
const DIODE_NVT: f64 = 1.752 * 0.025_864_6;
/// The 4558's gain-bandwidth (Hz)
const GBW: f64 = 3e6;
/// What the stage's op-amps swing about their bias on 9 V (V): the clipping stage's own diodes keep it far under, the
/// tone stage's amplifier meets it at the top of its gain
const SWING: f64 = 3.5;

/// The pedal's three knobs, 0 to 1, and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ts808Settings {
    pub drive: f64,
    pub tone: f64,
    pub level: f64,
    /// The footswitch: the effect in, or the input as it is (the pedal's buffers are in the way of both; here the
    /// input goes through as it is, crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for Ts808Settings {
    fn default() -> Self {
        Self { drive: 0.5, tone: 0.5, level: 0.5, engaged: true }
    }
}

/// A log (audio) taper pot's fraction of its track at a rotation (0 to 1): 10 % at half way
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

/// The DRIVE pot's resistance (ohms): 1 k to 500 k, audio taper
pub fn drive_ohms(drive: f64) -> f64 {
    (DRIVE_POT * taper(drive)).max(1e3)
}

/// The input's network (to the follower's base): the coupling C1 with R3 into the base's resistance
fn input_network() -> Network {
    let mut n = Network::new(4, 1, 3);
    n.add(1, 2, Part::C(C1));
    n.add(2, 3, Part::R(R3));
    n.add(3, 0, Part::R(1.0 / (1.0 / R2_BIAS + 1.0 / R_BASE)));
    n
}

/// From the follower's emitter: C2 into the amplifier's input with R4 (the node 2), then C5 and R6 (the node 3: the
/// current of the gain network is its voltage over R6)
fn coupling_network(output: usize) -> Network {
    let mut n = Network::new(4, 1, output);
    n.add(1, 2, Part::C(C2));
    n.add(2, 0, Part::R(R4));
    n.add(2, 3, Part::C(C5));
    n.add(3, 0, Part::R(R6));
    n
}

/// The volume's network, from the tone amplifier's output: R14 and C7 into the pot (its upper part and its lower part
/// to the bias), the output coupling C8 into the buffer's base (node 5)
fn volume_network(level: f64) -> Network {
    let ratio = taper(level).clamp(1e-4, 1.0 - 1e-4);
    let mut n = Network::new(6, 1, 5);
    n.add(1, 2, Part::R(R14));
    n.add(2, 3, Part::C(C7));
    n.add(3, 4, Part::R(VOLUME_POT * (1.0 - ratio)));
    n.add(4, 0, Part::R(VOLUME_POT * ratio));
    n.add(4, 5, Part::C(C8));
    n.add(5, 0, Part::R(R_OUT_BIAS));
    n
}

/// The tone stage's transfer function, (n1 s + n0) / (d2 s^2 + d1 s + d0), at TONE @p tone: the low-pass R8 C3 (with R9
/// and the tone network loading it) and the non-inverting amplifier whose R10 and tone pot set the gain
fn tone_transfer(tone: f64) -> ([f64; 2], [f64; 3]) {
    let r_tone = TONE_POT * tone.clamp(0.0, 1.0);
    // the pot's sections: R20 (to the amplifier's inverting input), R12 (to the low-pass's node); neither zero
    let r20 = r_tone.max(1.0);
    let r12 = (TONE_POT - r_tone).max(1.0);
    let g = 1.0 / r12 + 1.0 / r20;
    // the wiper's high-pass: Yg / (g + Yg) = a1 s / (b0 + b1 s)
    let (a1, b0, b1) = (C6, g, C6 * (1.0 + g * R11));
    // Va / Vin = (b0 + b1 s) / ((1 + R8/R9 + s R8 C3)(b0 + b1 s) + (R8 a1 / R12) s)
    let k = 1.0 + R8 / R9;
    let d2 = R8 * C3 * b1;
    let d1 = k * b1 + R8 * C3 * b0 + R8 * a1 / r12;
    let d0 = k * b0;
    // Vout / Va = 1 + (R10 / R20) a1 s / (b0 + b1 s); the product's numerator is b0 + (b1 + R10 a1 / R20) s
    ([b0, b1 + R10 * a1 / r20], [d0, d1, d2])
}

/// A second order analog filter as a biquad (the bilinear transform at @p rate, without warping: the rate is high)
fn bilinear(n: [f64; 2], d: [f64; 3], rate: f64) -> Biquad {
    let c = 2.0 * rate;
    let b = [n[0] + n[1] * c, 2.0 * n[0], n[0] - n[1] * c];
    let a = [d[0] + d[1] * c + d[2] * c * c, 2.0 * d[0] - 2.0 * d[2] * c * c, d[0] - d[1] * c + d[2] * c * c];
    Biquad { b0: b[0] / a[0], b1: b[1] / a[0], b2: b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0] }
}

/// A biquad's state
#[derive(Clone, Copy, Debug, Default)]
struct State([f64; 2]);

impl State {
    #[inline]
    fn run(&mut self, b: &Biquad, x: f64) -> f64 {
        let y = b.b0 * x + self.0[0];
        self.0[0] = b.b1 * x - b.a1 * y + self.0[1];
        self.0[1] = b.b2 * x - b.a2 * y;
        y
    }
}

/// An odd, increasing function y(x) known the other way round, x(y) with its slope: tabulated at uniform y as a cubic
/// Hermite interpolation, so that evaluating it takes no exponential and no iteration. Past the table's last node `eval`
/// answers `None` and the caller solves it the long way
#[derive(Debug)]
struct Curve {
    x: Vec<f64>,
    y: Vec<f64>,
    /// dy/dx at the nodes
    slope: Vec<f64>,
}

const CURVE_NODES: usize = 2048;

impl Curve {
    fn new() -> Self {
        Self { x: vec![0.0; CURVE_NODES], y: vec![0.0; CURVE_NODES], slope: vec![0.0; CURVE_NODES] }
    }

    /// Fills the table (in place) from @p inverse, which gives x and dx/dy for a y; it runs from 0 to @p y_max
    fn fill(&mut self, y_max: f64, inverse: impl Fn(f64) -> (f64, f64)) {
        for k in 0..CURVE_NODES {
            let y = y_max * k as f64 / (CURVE_NODES - 1) as f64;
            let (x, dx) = inverse(y);
            self.x[k] = x;
            self.y[k] = y;
            self.slope[k] = 1.0 / dx;
        }
    }

    #[inline]
    fn eval(&self, x: f64, hint: &mut usize) -> Option<f64> {
        let a = x.abs();
        let last = CURVE_NODES - 1;
        if a >= self.x[last] {
            return None;
        }
        let mut k = (*hint).min(last - 1);
        if self.x[k] > a || self.x[k + 1] <= a {
            if k > 0 && self.x[k - 1] <= a && self.x[k] > a {
                k -= 1;
            } else if k + 2 <= last && self.x[k + 1] <= a && self.x[k + 2] > a {
                k += 1;
            } else {
                k = self.x.partition_point(|&v| v <= a).saturating_sub(1).min(last - 1);
            }
        }
        *hint = k;
        let h = self.x[k + 1] - self.x[k];
        let t = (a - self.x[k]) / h;
        let (t2, t3) = (t * t, t * t * t);
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * self.y[k]
            + (t3 - 2.0 * t2 + t) * h * self.slope[k]
            + (-2.0 * t3 + 3.0 * t2) * self.y[k + 1]
            + (t3 - t2) * h * self.slope[k + 1];
        Some(y.copysign(x))
    }
}

/// A TS808, one channel
#[derive(Debug)]
pub struct Ts808 {
    rate: f64,
    input: NetworkFilter,
    node: NetworkFilter,
    gain_network: NetworkFilter,
    volume: NetworkFilter,
    tone: Biquad,
    tone_state: State,
    /// The clipping stage: the feedback network's resistance, its voltage and capacitor current, the op-amp's pole
    feedback: f64,
    v: f64,
    ic: f64,
    pole: f64,
    pole_state: f64,
    /// The feedback node's table (volts for the current the rest leaves to the diodes) and its last segment
    curve: Curve,
    hint: usize,
    /// The 51 pF's trapezoid conductance, and the node's linear conductance with it
    gc: f64,
    g_total: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// The footswitch's crossfade, 0 (bypassed) to 1 (in), and its step per sample
    engaged: f32,
    step: f32,
    settings: Ts808Settings,
}

impl Ts808 {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let mut input = NetworkFilter::new(rate);
        input.set(&input_network());
        let mut node = NetworkFilter::new(rate);
        node.set(&coupling_network(2));
        let mut gain_network = NetworkFilter::new(rate);
        gain_network.set(&coupling_network(3));
        let mut ts = Self {
            rate,
            input,
            node,
            gain_network,
            volume: NetworkFilter::new(rate),
            tone: Biquad::IDENTITY,
            tone_state: State::default(),
            feedback: 1.0,
            v: 0.0,
            ic: 0.0,
            pole: 0.0,
            pole_state: 0.0,
            curve: Curve::new(),
            hint: 0,
            gc: 2.0 * C4 * rate,
            g_total: 0.0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: Ts808Settings { drive: -1.0, tone: -1.0, level: -1.0, engaged: true },
        };
        ts.set(&Ts808Settings::default());
        ts
    }

    /// The knobs (call at block rate: a pot's change solves a small matrix)
    pub fn set(&mut self, s: &Ts808Settings) {
        if s.drive != self.settings.drive {
            self.feedback = R5 + drive_ohms(s.drive);
            // the amplifier's closed-loop pole: its gain-bandwidth over the gain it is made to give (never over 200 kHz)
            let noise_gain = 1.0 + self.feedback / R6;
            let f = (GBW / noise_gain).min(200e3);
            self.pole = 1.0 - crate::math::exp(-2.0 * core::f64::consts::PI * f / self.rate);
            let total = 1.0 / self.feedback + self.gc;
            self.g_total = total;
            self.curve.fill(0.9, |v| {
                let e = v / DIODE_NVT;
                let (ep, em) = (crate::math::exp(e), crate::math::exp(-e));
                (total * v + DIODE_IS * (ep - em), total + DIODE_IS / DIODE_NVT * (ep + em))
            });
        }
        if s.tone != self.settings.tone {
            let (n, d) = tone_transfer(s.tone);
            self.tone = bilinear(n, d, self.rate);
        }
        if s.level != self.settings.level {
            self.volume.set(&volume_network(s.level));
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.input.reset();
        self.node.reset();
        self.gain_network.reset();
        self.volume.reset();
        self.tone_state = State::default();
        self.v = 0.0;
        self.ic = 0.0;
        self.pole_state = 0.0;
        self.up.reset();
        self.down.reset();
    }

    /// The feedback network's voltage @p v at this sample for the gain network's current @p ig: the resistance, the
    /// 51 pF (a trapezoid) and the diode pair, solved by Newton's method from the last voltage
    #[inline]
    fn solve(&mut self, ig: f64) -> f64 {
        let gc = self.gc;
        let g = 1.0 / self.feedback;
        let constant = ig + gc * self.v + self.ic;
        let tabulated = self.curve.eval(constant, &mut self.hint);
        let mut v = tabulated.unwrap_or(self.v);
        for _ in 0..if tabulated.is_some() { 0 } else { 24 } {
            let e = (v / DIODE_NVT).clamp(-40.0, 40.0);
            let ep = crate::math::exp(e);
            let em = 1.0 / ep;
            let (sh, ch) = ((ep - em) * 0.5, (ep + em) * 0.5);
            let f = (g + gc) * v + 2.0 * DIODE_IS * sh - constant;
            let df = g + gc + 2.0 * DIODE_IS / DIODE_NVT * ch;
            let step = (f / df).clamp(-0.2, 0.2);
            v -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        self.ic = gc * (v - self.v) - self.ic;
        self.v = v;
        v
    }

    /// One sample of the pedal, in place (a sample of 1 is [`VOLTS_PER_UNIT`] volts)
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let dry = *x;
        let target = if self.settings.engaged { 1.0 } else { 0.0 };
        self.engaged += (target - self.engaged).clamp(-self.step, self.step);
        let mut buffer = [0.0f32; 8];
        self.up.process(&mut buffer, *x);
        for sample in buffer.iter_mut().take(OVERSAMPLING) {
            let vb = self.input.process(f64::from(*sample) * VOLTS_PER_UNIT);
            let e = vb * FOLLOWER;
            let vg = self.node.process(e);
            let ig = self.gain_network.process(e) / R6;
            let v = self.solve(ig);
            // the op-amp's pole, and the swing it has
            self.pole_state += self.pole * (vg + v - self.pole_state);
            let clipped = self.pole_state;
            let tone = self.tone_state.run(&self.tone, clipped);
            let tone = SWING * crate::math::tanh(tone / SWING);
            let out = self.volume.process(tone) * FOLLOWER;
            *sample = (out / VOLTS_PER_UNIT) as f32;
        }
        let wet = self.down.process(&mut buffer);
        *x = dry + (wet - dry) * self.engaged;
    }
}
