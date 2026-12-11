//! The Fulltone OCD (version 3's parts) by its equations; `spice/ocd.cir` is the reference circuit and ngspice runs it as
//! the A/B (`tests/spice_ab.rs`).
//!
//! The signal's way, at twice the rate: the input buffer (a network); the first TL082 half as a non-inverting amplifier
//! (gain leg 2k2 and 68n, feedback 10k and DRIVE with 220p: linear, what the feedback takes is one voltage, a trapezoid,
//! and the op-amp's gain-bandwidth a pole on its output); the supply's rails behind 100 ohms; the 39k into the clipper, the
//! node where 220p, the second stage's coupling (100n into 510k) and the pair of MOSFETs meet, solved by Newton at each
//! sample; the second half as a non-inverting amplifier, one rational function of s (the 22k feedback, the 1n of the LP
//! position, the gain leg 18k with the TONE branch), as a biquad; the rails again; the volume and the output follower.
//!
//! Approximations, stated: the clipper's two BS170/2N7000 MOSFETs (gate tied to drain) are diodes: a knee of 2.1 V
//! (the threshold at 1 mA) and 100 mV a decade under it, the engine having no FET; the square law above 2.1 V is not
//! reproduced (the 39k keeps the current under 0.1 mA); a transistor is its transconductance; the rails are a clamp after
//! each op-amp, not a saturation inside its loop; the pedal's schematic being an image, the stages' wiring is
//! reconstructed from the bill of materials and the published analyses.
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output.

use super::network::{Network, NetworkFilter, Part};
use crate::filters::Biquad;
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
const OVERSAMPLING: usize = 2;

const C1: f64 = 22e-9;
const R2: f64 = 10e3;
const R_BIAS: f64 = 1e6;
/// The follower's base: its input resistance, with the bias resistor
const R_BASE: f64 = 1e6;
/// An emitter follower at 1 mA (gm 40 mS) into 10 k
const FOLLOWER: f64 = 0.04 * 10e3 / (1.0 + 0.04 * 10e3);
/// The 2N5457 source follower (gm 3 mS) into 10 k
const JFET_FOLLOWER: f64 = 0.003 * 10e3 / (1.0 + 0.003 * 10e3);
const C10: f64 = 1e-6;
const R3: f64 = 1e6;
const R4: f64 = 2.2e3;
const C_LEG: f64 = 68e-9;
const R8: f64 = 10e3;
const C3: f64 = 220e-12;
const R9: f64 = 39e3;
const C6: f64 = 220e-12;
const C5: f64 = 100e-9;
const R16: f64 = 510e3;
const R11: f64 = 22e3;
const C4: f64 = 1e-9;
const R6: f64 = 18e3;
const C8: f64 = 47e-9;
const R14_LP: f64 = 1e3;
const R14_HP: f64 = 500.0;
const C7: f64 = 1e-6;
const C9: f64 = 1e-6;
const R_OUT_BIAS: f64 = 510e3;
const DRIVE_POT: f64 = 1e6;
const TONE_POT: f64 = 10e3;
const VOLUME_POT: f64 = 500e3;
/// The MOSFET as a diode: IS and emission times the thermal voltage (the circuit's `DMOS`: 9.5e-24, 1.68)
const MOS_IS: f64 = 9.5e-24;
const MOS_NVT: f64 = 1.68 * 0.025_864_6;
/// The rail clamp: a diode (IS 1e-14) to 2.6 V about the bias, behind 100 ohms
const RAIL_IS: f64 = 1e-14;
const RAIL_NVT: f64 = 0.025_864_6;
const RAIL_V: f64 = 2.6;
const RAIL_R: f64 = 100.0;
/// The TL082's gain-bandwidth (Hz)
const GBW: f64 = 3e6;

/// The pedal's knobs, 0 to 1, the HP/LP switch and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OcdSettings {
    pub drive: f64,
    pub tone: f64,
    pub level: f64,
    /// The HP (high peak) position of the switch: more treble and level; false is LP
    pub hp: bool,
    /// The footswitch: the effect in, or the input as it is, crossfaded over a millisecond
    pub engaged: bool,
}

impl Default for OcdSettings {
    fn default() -> Self {
        Self { drive: 0.5, tone: 0.5, level: 0.5, hp: false, engaged: true }
    }
}

/// A log (audio) taper pot's fraction of its track at a rotation (0 to 1): 10 % at half way
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

/// The DRIVE pot's resistance (ohms): 100 to 1 M, audio taper
pub fn drive_ohms(drive: f64) -> f64 {
    (DRIVE_POT * taper(drive)).max(100.0)
}

/// The TONE pot's resistance in the branch (ohms): 0 (all the way up, the treble) to 10 k
pub fn tone_ohms(tone: f64) -> f64 {
    (TONE_POT * (1.0 - tone.clamp(0.0, 1.0))).max(1.0)
}

/// The volume pot's fraction of its track at the wiper (linear), the engine's floor and ceiling
pub fn volume_ratio(level: f64) -> f64 {
    level.clamp(1e-4, 1.0 - 1e-4)
}

fn input_network() -> Network {
    let mut n = Network::new(4, 1, 3);
    n.add(1, 2, Part::C(C1));
    n.add(2, 3, Part::R(R2));
    n.add(3, 0, Part::R(1.0 / (1.0 / R_BIAS + 1.0 / R_BASE)));
    n
}

/// From the follower's emitter: C10 into the amplifier's input with R3 (the node 2)
fn coupling_network() -> Network {
    let mut n = Network::new(3, 1, 2);
    n.add(1, 2, Part::C(C10));
    n.add(2, 0, Part::R(R3));
    n
}

/// The gain leg, driven by the amplifier's input voltage (the inverting input is its image): 68n then 2k2 (node 3 over R4 is the current)
fn leg_network() -> Network {
    let mut n = Network::new(3, 1, 2);
    n.add(1, 2, Part::C(C_LEG));
    n.add(2, 0, Part::R(R4));
    n
}

fn volume_network(level: f64) -> Network {
    let ratio = volume_ratio(level);
    let mut n = Network::new(5, 1, 4);
    n.add(1, 2, Part::C(C7));
    n.add(2, 3, Part::R(VOLUME_POT * (1.0 - ratio)));
    n.add(3, 0, Part::R(VOLUME_POT * ratio));
    n.add(3, 4, Part::C(C9));
    n.add(4, 0, Part::R(1.0 / (1.0 / R_OUT_BIAS + 1.0 / R_BASE)));
    n
}

/// The second stage's transfer function, (n0 + n1 s + n2 s^2) / (d0 + d1 s + d2 s^2): `1 + Zf Yg`, Zf the 22k (with the
/// 1n across it in LP) and Yg the 18k with the TONE branch (47n, the switch's resistor and the pot)
fn tone_transfer(tone: f64, hp: bool) -> ([f64; 3], [f64; 3]) {
    let rs = if hp { R14_HP } else { R14_LP } + tone_ohms(tone);
    let a = if hp { 0.0 } else { R11 * C4 };
    let b = C8 * rs;
    let d = [1.0, a + b, a * b];
    let n = [1.0 + R11 / R6, a + b + R11 * C8 * (1.0 + rs / R6), a * b];
    (n, d)
}

fn bilinear(n: [f64; 3], d: [f64; 3], rate: f64) -> Biquad {
    let c = 2.0 * rate;
    let f = |x: [f64; 3]| [x[0] + x[1] * c + x[2] * c * c, 2.0 * x[0] - 2.0 * x[2] * c * c, x[0] - x[1] * c + x[2] * c * c];
    let (b, a) = (f(n), f(d));
    Biquad { b0: b[0] / a[0], b1: b[1] / a[0], b2: b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0] }
}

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

/// An odd, increasing function y(x) that is known the other way round, x(y) with its slope (both explicit): tabulated at
/// uniform y as a cubic Hermite interpolation (relative error under 1e-7) so that evaluating it takes no exponential and
/// no iteration. Past the table's last node `eval` answers `None` and the caller solves it the long way
#[derive(Debug)]
struct Curve {
    x: Vec<f64>,
    y: Vec<f64>,
    /// dy/dx at the nodes
    slope: Vec<f64>,
}

const CURVE_NODES: usize = 1024;

impl Curve {
    /// @p inverse gives x and dx/dy for a y; the table runs from 0 to @p y_max
    fn new(y_max: f64, inverse: impl Fn(f64) -> (f64, f64)) -> Self {
        let mut c = Self { x: Vec::new(), y: Vec::new(), slope: Vec::new() };
        for k in 0..CURVE_NODES {
            let y = y_max * k as f64 / (CURVE_NODES - 1) as f64;
            let (x, dx) = inverse(y);
            c.x.push(x);
            c.y.push(y);
            c.slope.push(1.0 / dx);
        }
        c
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

/// The rail clamp's table: the amplifier's output behind the 100 ohms for the clamp's voltage y (its diodes' current)
fn rail_curve() -> Curve {
    Curve::new(3.6, |y| {
        let eh = crate::math::exp((y - RAIL_V) / RAIL_NVT);
        let el = crate::math::exp((-RAIL_V - y) / RAIL_NVT);
        (y + RAIL_R * RAIL_IS * (eh - el), 1.0 + RAIL_R * RAIL_IS / RAIL_NVT * (eh + el))
    })
}

/// The rail clamp's output for an amplifier output @p x: the diodes' current through the 100 ohms, by the table, or by
/// Newton beyond it
#[inline]
fn rail(curve: &Curve, hint: &mut usize, x: f64) -> f64 {
    if x.abs() < 1.0 {
        return x;
    }
    if let Some(y) = curve.eval(x, hint) {
        return y;
    }
    rail_newton(x)
}

fn rail_newton(x: f64) -> f64 {
    let mut y = x.clamp(-RAIL_V, RAIL_V);
    for _ in 0..40 {
        let eh = crate::math::exp(((y - RAIL_V) / RAIL_NVT).clamp(-60.0, 60.0));
        let el = crate::math::exp(((-RAIL_V - y) / RAIL_NVT).clamp(-60.0, 60.0));
        let f = (y - x) / RAIL_R + RAIL_IS * (eh - el);
        let df = 1.0 / RAIL_R + RAIL_IS / RAIL_NVT * (eh + el);
        let step = (f / df).clamp(-0.3, 0.3);
        y -= step;
        if step.abs() < 1e-10 {
            break;
        }
    }
    y
}

/// An OCD, one channel
#[derive(Debug)]
pub struct Ocd {
    rate: f64,
    input: NetworkFilter,
    node: NetworkFilter,
    leg: NetworkFilter,
    volume: NetworkFilter,
    tone: Biquad,
    tone_state: State,
    /// The first stage's feedback network: its resistance, voltage and capacitor current; the op-amp's pole
    feedback: f64,
    v: f64,
    ic: f64,
    pole: f64,
    pole_state: f64,
    /// The clipper's node: voltage and the 220p's current; the coupling capacitor's voltage and current
    k: f64,
    ic6: f64,
    vc5: f64,
    i5: f64,
    /// The clipper's node's table (volts for the current its capacitors and resistors leave to the MOSFETs), the rails'
    /// and the tables' last segments
    clip_curve: Curve,
    rail_curve: Curve,
    hints: [usize; 3],
    /// The clipper's conductances: the capacitors' (trapezoid), the coupling's branch and the node's total
    gc6: f64,
    gc5: f64,
    gb: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    engaged: f32,
    step: f32,
    settings: OcdSettings,
}

impl Ocd {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let mut input = NetworkFilter::new(rate);
        input.set(&input_network());
        let mut node = NetworkFilter::new(rate);
        node.set(&coupling_network());
        let mut leg = NetworkFilter::new(rate);
        leg.set(&leg_network());
        let gc6 = 2.0 * C6 * rate;
        let gc5 = 2.0 * C5 * rate;
        let gb = gc5 / (1.0 + gc5 * R16);
        let total = 1.0 / R9 + gc6 + gb;
        let mut o = Self {
            rate,
            clip_curve: Curve::new(2.4, |v| {
                let e = v / MOS_NVT;
                let (ep, em) = (crate::math::exp(e), crate::math::exp(-e));
                (total * v + MOS_IS * (ep - em), total + MOS_IS / MOS_NVT * (ep + em))
            }),
            rail_curve: rail_curve(),
            hints: [0; 3],
            gc6,
            gc5,
            gb,
            input,
            node,
            leg,
            volume: NetworkFilter::new(rate),
            tone: Biquad::IDENTITY,
            tone_state: State::default(),
            feedback: 1.0,
            v: 0.0,
            ic: 0.0,
            pole: 0.0,
            pole_state: 0.0,
            k: 0.0,
            ic6: 0.0,
            vc5: 0.0,
            i5: 0.0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: OcdSettings { drive: -1.0, tone: -1.0, level: -1.0, hp: false, engaged: true },
        };
        o.set(&OcdSettings::default());
        o
    }

    /// The knobs (call at block rate: a pot's change solves a small matrix)
    pub fn set(&mut self, s: &OcdSettings) {
        if s.drive != self.settings.drive {
            self.feedback = R8 + drive_ohms(s.drive);
            let noise_gain = 1.0 + self.feedback / R4;
            let f = (GBW / noise_gain).min(200e3);
            self.pole = 1.0 - crate::math::exp(-2.0 * core::f64::consts::PI * f / self.rate);
        }
        if s.tone != self.settings.tone || s.hp != self.settings.hp {
            let (n, d) = tone_transfer(s.tone, s.hp);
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
        self.leg.reset();
        self.volume.reset();
        self.tone_state = State::default();
        self.v = 0.0;
        self.ic = 0.0;
        self.pole_state = 0.0;
        self.k = 0.0;
        self.ic6 = 0.0;
        self.vc5 = 0.0;
        self.i5 = 0.0;
        self.up.reset();
        self.down.reset();
    }

    /// The first stage's feedback voltage for the leg's current @p ig: the resistance and the 220p (a trapezoid)
    #[inline]
    fn feedback_voltage(&mut self, ig: f64) -> f64 {
        let gc = 2.0 * C3 * self.rate;
        let v = (ig + gc * self.v + self.ic) / (1.0 / self.feedback + gc);
        self.ic = gc * (v - self.v) - self.ic;
        self.v = v;
        v
    }

    /// The clipper's node for the voltage @p vq behind the 39k: KCL with the 220p, the coupling (100n into 510k) and the
    /// MOSFET pair, by Newton from the last voltage
    #[inline]
    fn clip(&mut self, vq: f64) -> f64 {
        let (gc6, gc5, gb) = (self.gc6, self.gc5, self.gb);
        // the coupling's branch: i = gb vk - hist
        let hist = (gc5 * self.vc5 + self.i5) / (1.0 + gc5 * R16);
        let g9 = 1.0 / R9;
        let constant = vq * g9 + gc6 * self.k + self.ic6 + hist;
        let tabulated = self.clip_curve.eval(constant, &mut self.hints[2]);
        let mut v = tabulated.unwrap_or(self.k);
        for _ in 0..if tabulated.is_some() { 0 } else { 30 } {
            let e = (v / MOS_NVT).clamp(-60.0, 60.0);
            let ep = crate::math::exp(e);
            let em = 1.0 / ep;
            let f = (g9 + gc6 + gb) * v + MOS_IS * (ep - em) - constant;
            let df = g9 + gc6 + gb + MOS_IS / MOS_NVT * (ep + em);
            let step = (f / df).clamp(-0.1, 0.1);
            v -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        self.ic6 = gc6 * (v - self.k) - self.ic6;
        let i5 = gb * v - hist;
        self.vc5 = v - i5 * R16;
        self.i5 = i5;
        self.k = v;
        i5 * R16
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
            let ig = self.leg.process(vg) / R4;
            let v = self.feedback_voltage(ig);
            self.pole_state += self.pole * (vg + v - self.pole_state);
            let vq = rail(&self.rail_curve, &mut self.hints[0], self.pole_state);
            let h = self.clip(vq);
            let tone = self.tone_state.run(&self.tone, h);
            let tone = rail(&self.rail_curve, &mut self.hints[1], tone);
            let out = self.volume.process(tone) * JFET_FOLLOWER;
            *sample = (out / VOLTS_PER_UNIT) as f32;
        }
        let wet = self.down.process(&mut buffer);
        *x = dry + (wet - dry) * self.engaged;
    }
}
