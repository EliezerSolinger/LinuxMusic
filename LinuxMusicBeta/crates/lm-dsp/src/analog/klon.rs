//! The Klon Centaur by its equations; `spice/klon.cir` is the reference circuit (the "Kloned Centaur" schematic and bill
//! of materials, whose values are the pedal's) and ngspice runs it as the A/B (`tests/spice_ab.rs`).
//!
//! The signal's way, at twice the rate: the input buffer (a passive network); then the pedal's two paths: the clean
//! one (a passive network to the GAIN pot's A wiper, and a fixed one, R13 C11 R14, beside it) and the gain stage, whose
//! input the pot's B gang sets and whose gain it sets too (the amplifier's gain is one rational function of s: a
//! biquad), then the germanium clipper (R11 with the diode pair, C9 in front and C10 R12 after, solved at each sample),
//! and the summing stage, where the two paths meet (a linear network carrying both, by superposition: the clean source
//! and the clipper's node), the tone stage (the other half's gain, one rational function) and the volume (a network).
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output (an instrument's signal).

use super::network::{Network, NetworkFilter, Part};
use crate::filters::Biquad;
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
const OVERSAMPLING: usize = 2;

// The parts (the pedal's, `spice/klon.cir`)
const R2: f64 = 1e3;
const C1: f64 = 220e-12;
const C2: f64 = 100e-9;
const R3: f64 = 1e6;
const R4: f64 = 5.1e3;
const C3: f64 = 68e-9;
const R5: f64 = 1.5e3;
const C4: f64 = 390e-9;
const R6: f64 = 1e3;
const R16: f64 = 27e3;
const R17: f64 = 12e3;
const C13: f64 = 27e-9;
const R15: f64 = 22e3;
const C12: f64 = 2.2e-9;
const R12: f64 = 47e3;
const C5: f64 = 100e-9;
const R13: f64 = 1.5e3;
const C11: f64 = 1e-6;
const R14: f64 = 15e3;
const R7: f64 = 10e3;
const C6: f64 = 68e-9;
const R10: f64 = 422e3;
const C8: f64 = 390e-12;
const R9: f64 = 15e3;
const C7: f64 = 82e-9;
const R8: f64 = 2e3;
const C9: f64 = 1e-6;
const R11: f64 = 1e3;
const C10: f64 = 1e-6;
const R18: f64 = 390e3;
const C14: f64 = 1e-9;
const R19: f64 = 100e3;
const R21: f64 = 100e3;
const R20: f64 = 1.8e3;
const R22: f64 = 4.7e3;
const C15: f64 = 3.9e-9;
const C16: f64 = 1e-6;
const R23: f64 = 470.0;
const GAIN_POT: f64 = 100e3;
const TONE_POT: f64 = 10e3;
const VOLUME_POT: f64 = 10e3;
/// What the summing node is tied to ground with (the virtual ground of the amplifier: its current is the node's volts over this)
const R_SUM: f64 = 1.0;
/// The 1N34A (SPICE's here): saturation current and emission times the thermal voltage
const DIODE_IS: f64 = 200e-9;
const DIODE_NVT: f64 = 1.3 * 0.025_864_6;
/// What the gain stage's amplifier swings about ground (V: the TL072 on the 18 V supply, +-9 V, reaches about 7.5)
const SWING: f64 = 7.5;

/// The pedal's three knobs, 0 to 1, and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KlonSettings {
    pub gain: f64,
    pub treble: f64,
    pub level: f64,
    /// The footswitch: the effect in, or the input as it is (crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for KlonSettings {
    fn default() -> Self {
        Self { gain: 0.5, treble: 0.5, level: 0.5, engaged: true }
    }
}

/// A log (audio) taper pot's fraction of its track at a rotation (0 to 1): 10 % at half way
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

/// The input's network: R2 and C1 (the radio-frequency filter), the coupling C2 into R3; the buffer repeats node 3
fn input_network() -> Network {
    let mut n = Network::new(4, 1, 3);
    n.add(1, 2, Part::R(R2));
    n.add(2, 0, Part::C(C1));
    n.add(2, 3, Part::C(C2));
    n.add(3, 0, Part::R(R3));
    n
}

/// Which of the two sources drives the summing network (the other is tied to ground)
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The input buffer's output
    Buffer,
    /// The clipper's node
    Clipper,
}

/// Where the summing network is read
const Z: usize = 7;
const S: usize = 9;

/// The linear network between the two sources and the summing stage's node and the gain stage's input, at GAIN's rotation
/// @p gain (0: the A wiper at the buffer's end, B's shunt at ground; 1: the other end). Nodes: 1 the source, 2 the clean
/// path's node M, 3 between C4 and R6, 4 the A wiper G, 5 the node after C10, 6 after C5, 7 the gain stage's input Z,
/// 8 between R13 and R14, 9 the summing node, 10 and 11 inside R17 C13 and R15 C12
fn summing_network(source: Source, output: usize, gain: f64) -> Network {
    let (x, w) = if source == Source::Buffer { (1, 0) } else { (0, 1) };
    let rotation = gain.clamp(0.0, 1.0);
    let toward_buffer = (GAIN_POT * rotation).max(1.0);
    let toward_ground = (GAIN_POT * (1.0 - rotation)).max(1.0);
    let mut n = Network::new(12, 1, output);
    n.add(x, 2, Part::R(R4));
    n.add(x, 2, Part::C(C3));
    n.add(2, 0, Part::R(R5));
    n.add(2, 3, Part::C(C4));
    n.add(3, 0, Part::R(R6));
    n.add(2, 4, Part::R(toward_buffer));
    n.add(4, 0, Part::R(toward_ground));
    n.add(4, S, Part::R(R16));
    n.add(4, 10, Part::R(R17));
    n.add(10, S, Part::C(C13));
    n.add(4, 11, Part::R(R15));
    n.add(11, 5, Part::C(C12));
    n.add(5, S, Part::R(R12));
    n.add(w, 5, Part::C(C10));
    n.add(x, 6, Part::C(C5));
    n.add(6, 8, Part::R(R13));
    n.add(8, 0, Part::C(C11));
    n.add(8, S, Part::R(R14));
    n.add(6, Z, Part::R(R7));
    n.add(6, Z, Part::C(C6));
    n.add(Z, 0, Part::R(toward_buffer));
    n.add(S, 0, Part::R(R_SUM));
    n
}

/// The TL072's gain-bandwidth (Hz) and DC gain
const GBW: f64 = 3e6;
const OPEN_LOOP: f64 = 1e5;

/// The gain stage's transfer function, 1 + Zf / Zg, as (numerator, denominator) in s: Zf = R10 with C8 across it, Zg = R9
/// with C7 across it, then R8 and the pot's other part (to ground); with the amplifier's own gain finite, A = A0 / (1 + s /
/// w1) (w1 = 2 pi GBW / A0): N / (D + N / A), a third order function
fn stage_transfer(gain: f64) -> ([f64; 4], [f64; 4]) {
    let rx = R8 + (GAIN_POT * (1.0 - gain.clamp(0.0, 1.0))).max(1.0);
    let (tf, t9) = (R10 * C8, R9 * C7);
    let (a0, a1) = (R9 + rx, rx * t9);
    let d = [a0, a1 + tf * a0, tf * a1];
    let n = [a0 + R10, a1 + tf * a0 + R10 * t9, tf * a1];
    let wt = 2.0 * core::f64::consts::PI * GBW;
    // D + N / A0 + N s / wT
    let d3 = [d[0] + n[0] / OPEN_LOOP, d[1] + n[1] / OPEN_LOOP + n[0] / wt, d[2] + n[2] / OPEN_LOOP + n[1] / wt, n[2] / wt];
    ([n[0], n[1], n[2], 0.0], d3)
}

/// The tone stage's transfer function (inverting), -(n0 + n1 s) / (d0 + d1 s): R19 into the amplifier, R21 across it, and
/// the treble network R20, the pot, R22 and C15
fn tone_transfer(treble: f64) -> ([f64; 3], [f64; 3]) {
    let t = treble.clamp(0.0, 1.0);
    let ra = R20 + TONE_POT * (1.0 - t);
    let rb = R22 + TONE_POT * t;
    let g = 1.0 / ra + 1.0 / rb;
    ([-g / R19, -C15 * (1.0 / R19 + 1.0 / ra), 0.0], [g / R21, C15 * (1.0 / R21 + 1.0 / rb), 0.0])
}

/// The volume's network: C16 and R23 into the pot (its upper part and lower part), read at the wiper
fn volume_network(level: f64) -> Network {
    let ratio = taper(level).clamp(1e-4, 1.0 - 1e-4);
    let mut n = Network::new(5, 1, 4);
    n.add(1, 2, Part::C(C16));
    n.add(2, 3, Part::R(R23));
    n.add(3, 4, Part::R(VOLUME_POT * (1.0 - ratio)));
    n.add(4, 0, Part::R(VOLUME_POT * ratio));
    n
}

/// A second order analog filter as a biquad (the bilinear transform at @p rate, without warping)
fn bilinear(n: [f64; 3], d: [f64; 3], rate: f64) -> Biquad {
    let c = 2.0 * rate;
    let b = [n[0] + n[1] * c + n[2] * c * c, 2.0 * n[0] - 2.0 * n[2] * c * c, n[0] - n[1] * c + n[2] * c * c];
    let a = [d[0] + d[1] * c + d[2] * c * c, 2.0 * d[0] - 2.0 * d[2] * c * c, d[0] - d[1] * c + d[2] * c * c];
    Biquad { b0: b[0] / a[0], b1: b[1] / a[0], b2: b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0] }
}

/// A third order section (transposed direct form II): its coefficients and state
#[derive(Clone, Copy, Debug)]
struct Cubic {
    b: [f64; 4],
    a: [f64; 3],
    z: [f64; 3],
}

impl Cubic {
    const IDENTITY: Cubic = Cubic { b: [1.0, 0.0, 0.0, 0.0], a: [0.0; 3], z: [0.0; 3] };

    /// The analog (n, d) in s as a digital section at @p rate (the bilinear transform, without warping)
    fn new(n: [f64; 4], d: [f64; 4], rate: f64) -> Self {
        let c = 2.0 * rate;
        // (n0 + n1 s + n2 s^2 + n3 s^3) with s = c (1 - z) / (1 + z), z = z^-1: times (1 + z)^3
        let poly = |p: [f64; 4]| -> [f64; 4] {
            let (c1, c2, c3) = (c, c * c, c * c * c);
            [
                p[0] + p[1] * c1 + p[2] * c2 + p[3] * c3,
                3.0 * p[0] + p[1] * c1 - p[2] * c2 - 3.0 * p[3] * c3,
                3.0 * p[0] - p[1] * c1 - p[2] * c2 + 3.0 * p[3] * c3,
                p[0] - p[1] * c1 + p[2] * c2 - p[3] * c3,
            ]
        };
        let (nb, da) = (poly(n), poly(d));
        Cubic {
            b: [nb[0] / da[0], nb[1] / da[0], nb[2] / da[0], nb[3] / da[0]],
            a: [da[1] / da[0], da[2] / da[0], da[3] / da[0]],
            z: [0.0; 3],
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y + self.z[2];
        self.z[2] = self.b[3] * x - self.a[2] * y;
        y
    }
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

/// A soft clip: x / (1 + |x / v|^8)^(1/8), the eighth root by three square roots
#[inline]
fn clip8(x: f64, inv_v: f64) -> f64 {
    let u = x * inv_v;
    let u2 = u * u;
    let u4 = u2 * u2;
    let u8 = u4 * u4;
    x / (1.0 + u8).sqrt().sqrt().sqrt()
}

/// The clipper node's equation as a table. At the node w the capacitors' and resistors' current into it is
/// c - (y1 + y2) w, the diodes take 2 IS sinh(w / NVT): so c = (y1 + y2) w + 2 IS sinh(w / NVT), odd and increasing, and
/// known as c(w) (with its slope). Tabulated at uniform w as a cubic Hermite interpolation of w(c), so that a sample takes
/// no exponential and no iteration; beyond the table's end `eval` answers `None` and Newton solves it
#[derive(Debug)]
struct Curve {
    /// c at the nodes, w at the nodes, dw/dc at the nodes
    c: Vec<f64>,
    w: Vec<f64>,
    slope: Vec<f64>,
}

const CURVE_NODES: usize = 2048;
/// The table's last node (V)
const CURVE_W_MAX: f64 = 0.9;

impl Curve {
    fn new(total: f64) -> Self {
        let mut t = Self { c: Vec::new(), w: Vec::new(), slope: Vec::new() };
        for k in 0..CURVE_NODES {
            let w = CURVE_W_MAX * k as f64 / (CURVE_NODES - 1) as f64;
            let e = w / DIODE_NVT;
            let (ep, em) = (crate::math::exp(e), crate::math::exp(-e));
            t.c.push(total * w + DIODE_IS * (ep - em));
            t.w.push(w);
            t.slope.push(1.0 / (total + DIODE_IS / DIODE_NVT * (ep + em)));
        }
        t
    }

    #[inline]
    fn eval(&self, c: f64, hint: &mut usize) -> Option<f64> {
        let a = c.abs();
        let last = CURVE_NODES - 1;
        if a >= self.c[last] {
            return None;
        }
        let mut k = (*hint).min(last - 1);
        if self.c[k] > a || self.c[k + 1] <= a {
            if k > 0 && self.c[k - 1] <= a && self.c[k] > a {
                k -= 1;
            } else if k + 2 <= last && self.c[k + 1] <= a && self.c[k + 2] > a {
                k += 1;
            } else {
                k = self.c.partition_point(|&v| v <= a).saturating_sub(1).min(last - 1);
            }
        }
        *hint = k;
        let h = self.c[k + 1] - self.c[k];
        let t = (a - self.c[k]) / h;
        let (t2, t3) = (t * t, t * t * t);
        let w = (2.0 * t3 - 3.0 * t2 + 1.0) * self.w[k]
            + (t3 - 2.0 * t2 + t) * h * self.slope[k]
            + (-2.0 * t3 + 3.0 * t2) * self.w[k + 1]
            + (t3 - t2) * h * self.slope[k + 1];
        Some(w.copysign(c))
    }
}

/// A Klon Centaur, one channel
#[derive(Debug)]
pub struct Klon {
    rate: f64,
    input: NetworkFilter,
    to_stage: NetworkFilter,
    clean: NetworkFilter,
    from_clipper: NetworkFilter,
    volume: NetworkFilter,
    stage: Cubic,
    sum_pole: Biquad,
    sum_state: State,
    tone: Biquad,
    tone_state: State,
    /// The clipper: the node's voltage, and C9's and C10's (each: the capacitor's voltage and its branch's current)
    w: f64,
    c9: (f64, f64),
    c10: (f64, f64),
    /// The clipper's table (for the trapezoid's conductances at this rate) and its last segment
    curve: Curve,
    hint: usize,
    /// The capacitors' trapezoid resistances and the branches' conductances
    k9: f64,
    k10: f64,
    y1: f64,
    y2: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    engaged: f32,
    step: f32,
    settings: KlonSettings,
}

impl Klon {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let mut input = NetworkFilter::new(rate);
        input.set(&input_network());
        let dt = 1.0 / rate;
        let (k9, k10) = (dt / (2.0 * C9), dt / (2.0 * C10));
        let (y1, y2) = (1.0 / (R11 + k9), 1.0 / (R12 + k10));
        let mut k = Self {
            rate,
            input,
            to_stage: NetworkFilter::new(rate),
            clean: NetworkFilter::new(rate),
            from_clipper: NetworkFilter::new(rate),
            volume: NetworkFilter::new(rate),
            stage: Cubic::IDENTITY,
            sum_pole: Biquad::IDENTITY,
            sum_state: State::default(),
            tone: Biquad::IDENTITY,
            tone_state: State::default(),
            w: 0.0,
            c9: (0.0, 0.0),
            c10: (0.0, 0.0),
            curve: Curve::new(y1 + y2),
            hint: 0,
            k9,
            k10,
            y1,
            y2,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: KlonSettings { gain: -1.0, treble: -1.0, level: -1.0, engaged: true },
        };
        // (the summing stage's pole: R18 with C14 across, inverting: -R18 / (1 + s R18 C14), on the node's current)
        k.sum_pole = bilinear([-R18, 0.0, 0.0], [1.0, R18 * C14, 0.0], rate);
        k.set(&KlonSettings::default());
        k
    }

    /// The knobs (call at block rate: a pot's change solves small matrices)
    pub fn set(&mut self, s: &KlonSettings) {
        if s.gain != self.settings.gain {
            self.to_stage.set(&summing_network(Source::Buffer, Z, s.gain));
            self.clean.set(&summing_network(Source::Buffer, S, s.gain));
            self.from_clipper.set(&summing_network(Source::Clipper, S, s.gain));
            let (n, d) = stage_transfer(s.gain);
            let z = self.stage.z;
            self.stage = Cubic::new(n, d, self.rate);
            self.stage.z = z;
        }
        if s.treble != self.settings.treble {
            let (n, d) = tone_transfer(s.treble);
            self.tone = bilinear(n, d, self.rate);
        }
        if s.level != self.settings.level {
            self.volume.set(&volume_network(s.level));
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.input.reset();
        self.to_stage.reset();
        self.from_clipper.reset();
        self.volume.reset();
        self.stage.z = [0.0; 3];
        self.sum_state = State::default();
        self.tone_state = State::default();
        self.w = 0.0;
        self.c9 = (0.0, 0.0);
        self.c10 = (0.0, 0.0);
        self.up.reset();
        self.down.reset();
    }

    /// The clipper's node at this sample, for the gain stage's output @p source: C9 and R11 in, the germanium pair to
    /// ground, C10 and R12 out (each capacitor a trapezoid), Newton's method from the last voltage
    #[inline]
    fn clipper(&mut self, source: f64) -> f64 {
        let (k9, k10, y1, y2) = (self.k9, self.k10, self.y1, self.y2);
        let (h1, h2) = (self.c9.0 + k9 * self.c9.1, self.c10.0 + k10 * self.c10.1);
        // the node's equation: (y1 + y2) w + 2 IS sinh(w / NVT) = y1 (source - h1) + y2 h2
        let tabulated = self.curve.eval(y1 * (source - h1) + y2 * h2, &mut self.hint);
        let mut w = tabulated.unwrap_or(self.w);
        for _ in 0..if tabulated.is_some() { 0 } else { 24 } {
            let e = (w / DIODE_NVT).clamp(-40.0, 40.0);
            let ep = crate::math::exp(e);
            let em = 1.0 / ep;
            let f = y1 * (source - w - h1) - y2 * (w - h2) - DIODE_IS * (ep - em);
            let df = -y1 - y2 - DIODE_IS / DIODE_NVT * (ep + em);
            let step = (f / df).clamp(-0.2, 0.2);
            w -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        let (i1, i2) = (y1 * (source - w - h1), y2 * (w - h2));
        self.c9 = (self.c9.0 + k9 * (self.c9.1 + i1), i1);
        self.c10 = (self.c10.0 + k10 * (self.c10.1 + i2), i2);
        self.w = w;
        w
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
            let buffered = self.input.process_fixed::<2>(f64::from(*sample) * VOLTS_PER_UNIT);
            // the gain stage: its input, the amplifier's gain, its swing; then the clipper
            // (the clean path is the same network read at the summing node: one set of states, two outputs)
            let (z, clean) = self.to_stage.process_fixed_with::<8>(buffered, &self.clean);
            let stage = clip8(self.stage.run(z), 1.0 / SWING);
            let w = self.clipper(stage);
            // the summing node's current, both paths, and the stage's pole
            let current = (clean + self.from_clipper.process_fixed::<8>(w)) / R_SUM;
            let summed = self.sum_state.run(&self.sum_pole, current);
            let tone = self.tone_state.run(&self.tone, summed);
            let out = self.volume.process_fixed::<1>(tone);
            *sample = (out / VOLTS_PER_UNIT) as f32;
        }
        let wet = self.down.process(&mut buffer);
        *x = dry + (wet - dry) * self.engaged;
    }
}
