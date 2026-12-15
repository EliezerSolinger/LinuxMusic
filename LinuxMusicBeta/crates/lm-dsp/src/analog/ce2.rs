//! The Boss CE-2 Chorus by its equations; `spice/ce2.cir` is the reference circuit of its audio path (the schematic and
//! bill of materials of the CE-2 clone "Pork Barrel" by Madbean Pedals, whose values are the CE-2's) and the circuit
//! engine runs it as the A/B (`tests/ce2.rs`, `tests/spice_ab.rs`).
//!
//! The signal's way, at twice the host's rate:
//! - the input: C1, R2 and R3 into the first transistor (an emitter follower), C2 and the pre-emphasis stage (IC1_A: its
//!   input network R5 || (R6 + C3), its feedback R8 || C4: a gain of 1 that rises to 5.7 over the treble);
//! - the wet path: C8 and R14, then the three-section low-pass R15 C9, R16 C10, R17 C11, whose C10 returns to the second
//!   transistor's emitter (bootstrapped), the BBD's input;
//! - the BBD, the MN3007 (1024 stages, a sample leaves after 512 clock periods), by a bucket model: the signal sampled at
//!   the clock's own instants and held between them, with an insertion gain and a soft limit at its swing; no compander
//!   (the CE-2 has none: the pre-emphasis before and the de-emphasis after are its noise reduction);
//! - its output: C13 with R21, the low-pass R22 C14, R23 C15 (bootstrapped to the third transistor's emitter), R24 C16,
//!   the coupling C17 with R27, and R26 R46 into the summing node;
//! - the summing and de-emphasis stage (IC1_B: R9 R45 for the dry path, R26 R46 for the wet one, both 47 k, with the
//!   feedback R11 || C5 || (R10 + C6)), then R12, C7 and R13 to the output;
//! - the clock: the MN3101's RC oscillator (C21, charged by R39 and by the LFO's current through Q4, R35, D1, reset by
//!   Q5 and D2), whose period at each instant follows the LFO's triangle; the LFO: IC4_A, a Schmitt trigger (R30 R31) and
//!   IC4_B, an integrator (R33, C19, the RATE pot), the DEPTH pot taking the triangle to Q4.
//!
//! Each stage is a nodal network with ideal amplifiers and followers ([`Mna`], its trapezoids solved once and run by a
//! matrix a sample, as `NetworkFilter` does for passive ones). The audio is the small signal about the bias (VB), the
//! stages' own DC being the bias network's.
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output (an instrument's signal).

use crate::math::{exp, log, tanh};
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
/// The oversampling of the normal mode (the low-latency mode runs at the host's rate)
const OVERSAMPLING: usize = 2;

// The supply: 9 V through the reverse-protection diode (1N5817) and R41 (33 ohms, at the pedal's 8 mA), the bias at half
/// After the diode (VC) and after R41 (VD), V
const VC: f64 = 8.75;
const VD: f64 = 8.49;
/// The bias VB (the trimmer at its middle), V
const VB: f64 = VD / 2.0;
const VT: f64 = 0.025_864_6;
/// A silicon transistor's base-emitter voltage at these currents, V
const VBE: f64 = 0.65;

// The audio path's parts (`spice/ce2.cir`)
const C1: f64 = 47e-9;
const R2: f64 = 1e3;
const R3: f64 = 470e3;
const R4: f64 = 10e3;
const C2: f64 = 1e-6;
const R5: f64 = 47e3;
const C3: f64 = 6.8e-9;
const R6: f64 = 10e3;
const R8: f64 = 47e3;
const C4: f64 = 100e-12;
const C8: f64 = 33e-9;
const R14: f64 = 100e3;
const R15: f64 = 10e3;
const C9: f64 = 3.3e-9;
const R16: f64 = 10e3;
const C10: f64 = 8.2e-9;
const R17: f64 = 10e3;
const C11: f64 = 470e-12;
const R18: f64 = 10e3;
const C13: f64 = 33e-9;
const R21: f64 = 330e3;
const R22: f64 = 10e3;
const C14: f64 = 3.3e-9;
const R23: f64 = 10e3;
const C15: f64 = 8.2e-9;
const R24: f64 = 10e3;
const C16: f64 = 470e-12;
const R25: f64 = 10e3;
const C17: f64 = 33e-9;
const R27: f64 = 1e6;
/// R9 + R45 (the dry path) and R26 + R46 (the wet path) into the summing node
const R_DRY: f64 = 27e3 + 20e3;
const R_WET: f64 = 27e3 + 20e3;
const R11: f64 = 47e3;
const C5: f64 = 100e-12;
const C6: f64 = 6.8e-9;
const R10: f64 = 10e3;
const R12: f64 = 470.0;
const C7: f64 = 1e-6;
const R13: f64 = 100e3;

/// The BBD (MN3007): its stages, the insertion gain into its load (R20, 56 k) and its swing (V peak at its input: an
/// estimate, a quarter of what the clock driver's supply leaves)
const STAGES: usize = 1024;
const PERIODS: usize = STAGES / 2;
const BBD_GAIN: f64 = 0.8;
const BBD_SWING: f64 = 1.5;

// The clock and the LFO
const R30: f64 = 47e3;
const R31: f64 = 33e3;
const R32: f64 = 10e3;
const R33: f64 = 1e6;
const C19: f64 = 100e-9;
const RATE_POT: f64 = 100e3;
const DEPTH_POT: f64 = 100e3;
const R34: f64 = 220e3;
const C20: f64 = 10e-9;
const R35: f64 = 4.7e3;
const R36: f64 = 4.7e3;
const R39: f64 = 150e3;
const C21: f64 = 47e-12;
/// How far from the reference (VC / 2) the TL062's output swings at this supply (V): an estimate (its output stage loses
/// about 1.5 V to the rails); the triangle's peak is then R31 / R30 of it
const LFO_SWING: f64 = VC / 2.0 - 1.5;
/// The triangle's peak (V)
const LFO_PEAK: f64 = R31 / R30 * LFO_SWING;
/// What the oscillator's node falls to when the reset transistor (Q5) and D2 pull it down (V), and the 1N914's model
const OX_LOW: f64 = 0.75;
const D_IS: f64 = 2.52e-9;
const D_N: f64 = 1.752;
const D_RS: f64 = 0.568;
/// The MN3101's inverter threshold, half its supply (V)
const OX_HIGH: f64 = VD / 2.0;
/// The MN3101 divides its oscillator by two: the BBD's clock (per phase) is half of it
const CLOCK_DIVIDER: f64 = 2.0;
const TABLE: usize = 256;
/// The table's end: the largest emitter voltage Q4 can bring (V)
const V_E_MAX: f64 = 6.0;

/// The pedal's two knobs, 0 to 1, and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ce2Settings {
    /// RATE, 0 (the slowest) to 1: the LFO's wiper
    pub rate: f64,
    /// DEPTH, 0 to 1: the pot taking the triangle to the clock
    pub depth: f64,
    /// The footswitch: the effect in, or the input as it is (crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for Ce2Settings {
    fn default() -> Self {
        Self { rate: 0.5, depth: 0.5, engaged: true }
    }
}

/// The LFO's rate (Hz) at RATE's rotation: the integrator's slope over the Schmitt trigger's window. The wiper at the top
/// (RATE = 1) feeds R33 straight from the comparator; at the bottom (RATE = 0) through the whole pot, the rest shunted by R32
pub fn lfo_hz(rate: f64) -> f64 {
    let r = rate.clamp(0.0, 1.0);
    let top = RATE_POT * (1.0 - r);
    let below = RATE_POT * r + R32;
    let thevenin = if top > 0.0 { top * below / (top + below) } else { 0.0 };
    let share = below / (top + below);
    share / ((thevenin + R33) * C19 * 4.0 * (R31 / R30))
}

/// The 1N914's voltage at a current (V)
fn diode_v(i: f64) -> f64 {
    D_N * VT * log(1.0 + i / D_IS) + i * D_RS
}

/// The current D1 injects into the oscillator's node at @p v, from the open-circuit @p source behind R35 || R36
fn injected(v: f64, source: f64) -> f64 {
    let rj = R35 * R36 / (R35 + R36);
    let room = source - v;
    if room <= 0.0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0, room / rj);
    for _ in 0..48 {
        let i = 0.5 * (lo + hi);
        if room - i * rj - diode_v(i) > 0.0 {
            lo = i;
        } else {
            hi = i;
        }
    }
    0.5 * (lo + hi)
}

/// The oscillator's frequency (Hz) with Q4's emitter at @p v_e: C21 charged from the reset's level to the inverter's
/// threshold by R39 from the supply and by D1's current (the integral of C dV / I), the MN3101's oscillator
pub fn oscillator_hz(v_e: f64) -> f64 {
    let source = v_e.max(0.0) * R36 / (R35 + R36);
    let steps = 400;
    let dv = (OX_HIGH - OX_LOW) / steps as f64;
    let mut t = 0.0;
    for k in 0..steps {
        let v = OX_LOW + (k as f64 + 0.5) * dv;
        let i = (VD - v) / R39 + injected(v, source);
        t += C21 * dv / i;
    }
    1.0 / t
}

// ---------------------------------------------------------------------------------------------------------------------
// The nodal stages

const MAXN: usize = 10;
const MAXC: usize = 8;

/// A linear network's nodal equations, with ideal followers and amplifiers: each capacitor its trapezoid (a conductance and
/// a history current), the matrix inverted once, each sample one matrix-vector product
#[derive(Clone, Debug)]
struct Mna {
    n: usize,
    inverse: [[f64; MAXN]; MAXN],
    caps: [(usize, usize, f64); MAXC],
    history: [f64; MAXC],
    count: usize,
    /// Each node's row: 0 an equation of the nodal current, 1 the source (its volts), 2 an ideal output (nothing in)
    kind: [u8; MAXN],
}

/// A network to fill (its nodes 1..=n, node 0 the ground)
struct Builder {
    n: usize,
    rate: f64,
    g: [[f64; MAXN]; MAXN],
    special: [[f64; MAXN]; MAXN],
    kind: [u8; MAXN],
    caps: [(usize, usize, f64); MAXC],
    count: usize,
}

impl Builder {
    fn new(n: usize, rate: f64) -> Self {
        assert!(n <= MAXN);
        Self { n, rate, g: [[0.0; MAXN]; MAXN], special: [[0.0; MAXN]; MAXN], kind: [0; MAXN], caps: [(0, 0, 0.0); MAXC], count: 0 }
    }

    fn conductance(&mut self, a: usize, b: usize, y: f64) {
        for (p, q) in [(a, b), (b, a)] {
            if p == 0 {
                continue;
            }
            self.g[p - 1][p - 1] += y;
            if q != 0 {
                self.g[p - 1][q - 1] -= y;
            }
        }
    }

    fn r(&mut self, a: usize, b: usize, ohms: f64) {
        self.conductance(a, b, 1.0 / ohms);
    }

    fn c(&mut self, a: usize, b: usize, farads: f64) {
        let g = 2.0 * farads * self.rate;
        self.conductance(a, b, g);
        assert!(self.count < MAXC);
        self.caps[self.count] = (a, b, g);
        self.count += 1;
    }

    /// The node driven by the input (its volts)
    fn source(&mut self, node: usize) {
        self.kind[node - 1] = 1;
        self.special[node - 1] = [0.0; MAXN];
        self.special[node - 1][node - 1] = 1.0;
    }

    /// An emitter follower: the node @p out at @p k times @p input
    fn follower(&mut self, out: usize, input: usize, k: f64) {
        self.kind[out - 1] = 2;
        self.special[out - 1] = [0.0; MAXN];
        self.special[out - 1][out - 1] = 1.0;
        self.special[out - 1][input - 1] -= k;
    }

    /// An ideal amplifier: the node @p out whatever brings @p minus to @p plus (0: the ground)
    fn opamp(&mut self, out: usize, minus: usize, plus: usize) {
        self.kind[out - 1] = 2;
        self.special[out - 1] = [0.0; MAXN];
        self.special[out - 1][minus - 1] += 1.0;
        if plus != 0 {
            self.special[out - 1][plus - 1] -= 1.0;
        }
    }

    fn build(self) -> Mna {
        let n = self.n;
        let mut a = [[0.0f64; 2 * MAXN]; MAXN];
        for i in 0..n {
            for j in 0..n {
                a[i][j] = if self.kind[i] == 0 { self.g[i][j] } else { self.special[i][j] };
            }
            // (each node's tiny conductance to ground, as the circuit engine's: a node only the capacitors reach is not singular)
            if self.kind[i] == 0 {
                a[i][i] += 1e-12;
            }
            a[i][MAXN + i] = 1.0;
        }
        for col in 0..n {
            let mut pivot = col;
            for r in col..n {
                if a[r][col].abs() > a[pivot][col].abs() {
                    pivot = r;
                }
            }
            a.swap(pivot, col);
            let d = a[col][col];
            for j in 0..2 * MAXN {
                a[col][j] /= d;
            }
            for r in 0..n {
                if r != col {
                    let f = a[r][col];
                    if f != 0.0 {
                        for j in 0..2 * MAXN {
                            a[r][j] -= f * a[col][j];
                        }
                    }
                }
            }
        }
        let mut inverse = [[0.0; MAXN]; MAXN];
        for i in 0..n {
            for j in 0..n {
                inverse[i][j] = a[i][MAXN + j];
            }
        }
        Mna { n, inverse, caps: self.caps, history: [0.0; MAXC], count: self.count, kind: self.kind }
    }
}

impl Mna {
    fn reset(&mut self) {
        self.history = [0.0; MAXC];
    }

    /// One sample: the source's volts in, every node's out
    #[inline]
    fn step(&mut self, u: f64, v: &mut [f64; MAXN]) {
        let mut rhs = [0.0f64; MAXN];
        for k in 0..self.count {
            let (a, b, _) = self.caps[k];
            if a != 0 {
                rhs[a - 1] += self.history[k];
            }
            if b != 0 {
                rhs[b - 1] -= self.history[k];
            }
        }
        for i in 0..self.n {
            rhs[i] = match self.kind[i] {
                0 => rhs[i],
                1 => u,
                _ => 0.0,
            };
        }
        for i in 0..self.n {
            let mut s = 0.0;
            for j in 0..self.n {
                s += self.inverse[i][j] * rhs[j];
            }
            v[i] = s;
        }
        for k in 0..self.count {
            let (a, b, g) = self.caps[k];
            let va = if a == 0 { 0.0 } else { v[a - 1] };
            let vb = if b == 0 { 0.0 } else { v[b - 1] };
            self.history[k] = 2.0 * g * (va - vb) - self.history[k];
        }
    }
}

/// An emitter follower's gain at the bias: gm Re / (1 + gm Re), the collector current from the 10 k emitter resistor (R4,
/// R18, R25 alike) and the base at VB
fn follower_gain(re: f64) -> f64 {
    let gm = (VB - VBE) / R4 / VT;
    gm * re / (1.0 + gm * re)
}

/// The input stage: C1, R2, R3, Q1, C2 and IC1_A (nodes: 1 the input, 2 after C1, 3 Q1's base, 4 its emitter, 5 after C2,
/// 6 inside C3 R6, 7 the amplifier's inverting input, 8 its output)
fn input_stage(rate: f64) -> Mna {
    let mut b = Builder::new(8, rate);
    b.source(1);
    b.c(1, 2, C1);
    b.r(2, 3, R2);
    b.r(3, 0, R3);
    b.follower(4, 3, follower_gain(R4 * R5 / (R4 + R5)));
    b.c(4, 5, C2);
    b.r(5, 7, R5);
    b.c(5, 6, C3);
    b.r(6, 7, R6);
    b.r(7, 8, R8);
    b.c(7, 8, C4);
    b.opamp(8, 7, 0);
    b.build()
}
const INPUT_OUT: usize = 7;

/// The wet path's input filter: C8 and R14, R15 C9, R16 C10 (bootstrapped), R17 C11, and Q2 (nodes: 1 IC1_A's output,
/// 2 after C8, 3 after R15, 4 after R16, 5 Q2's base, 6 its emitter)
fn pre_filter(rate: f64) -> Mna {
    let mut b = Builder::new(6, rate);
    b.source(1);
    b.c(1, 2, C8);
    b.r(2, 0, R14);
    b.r(2, 3, R15);
    b.c(3, 0, C9);
    b.r(3, 4, R16);
    b.c(4, 6, C10);
    b.r(4, 5, R17);
    b.c(5, 0, C11);
    b.follower(6, 5, follower_gain(R18));
    b.build()
}
const PRE_OUT: usize = 5;

/// The wet path's output filter: C13 with R21, R22 C14, R23 C15 (bootstrapped), R24 C16, Q3, the coupling C17 with R27
/// and the summing resistors (nodes: 1 the BBD's output, 2 after C13, 3 after R22, 4 after R23, 5 Q3's base, 6 its
/// emitter, 7 after C17)
fn post_filter(rate: f64) -> Mna {
    let mut b = Builder::new(7, rate);
    b.source(1);
    b.c(1, 2, C13);
    b.r(2, 0, R21);
    b.r(2, 3, R22);
    b.c(3, 0, C14);
    b.r(3, 4, R23);
    b.c(4, 6, C15);
    b.r(4, 5, R24);
    b.c(5, 0, C16);
    // (Q3's emitter load at the middle of the band: C17's reactance at 1 kHz and R27 || R_WET)
    let load = 1.0 / (C17 * 2.0 * core::f64::consts::PI * 1000.0) + R27 * R_WET / (R27 + R_WET);
    b.follower(6, 5, follower_gain(R25 * load / (R25 + load)));
    b.c(6, 7, C17);
    b.r(7, 0, R27);
    b.r(7, 0, R_WET);
    b.build()
}
const POST_OUT: usize = 6;

/// The summing and de-emphasis stage and the output: R_DRY and R_WET into IC1_B's inverting input, R11 || C5 || (R10 + C6)
/// across it, R12, C7, R13 (nodes: 1 the sum of the two paths' volts, 2 the inverting input, 3 the output, 4 inside C6 R10,
/// 5 after R12, 6 the pedal's output)
fn output_stage(rate: f64) -> Mna {
    let mut b = Builder::new(6, rate);
    b.source(1);
    b.r(1, 2, R_DRY);
    b.r(2, 3, R11);
    b.c(2, 3, C5);
    b.c(2, 4, C6);
    b.r(4, 3, R10);
    b.opamp(3, 2, 0);
    b.r(3, 5, R12);
    b.c(5, 6, C7);
    b.r(6, 0, R13);
    b.build()
}
const OUT_OUT: usize = 5;

/// A Boss CE-2, one channel
#[derive(Debug)]
pub struct Ce2 {
    rate: f64,
    input: Mna,
    pre: Mna,
    post: Mna,
    output: Mna,
    /// The BBD: the buckets, where the oldest is, the clock's phase, the last input and the held output
    buckets: Vec<f64>,
    at: usize,
    phase: f64,
    last: f64,
    held: f64,
    /// The clock's table: the oscillator's frequency against Q4's emitter voltage
    table: Vec<f64>,
    lfo: f64,
    /// The DEPTH pot's low-pass (R34 and C20), its state, V
    wiper: f64,
    clock: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// 2 normally, 1 in the low-latency mode
    os: usize,
    engaged: f32,
    step: f32,
    static_bbd: bool,
    settings: Ce2Settings,
}

impl Ce2 {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        Self::with_low_latency(sample_rate, false)
    }

    /// The low-latency mode runs the circuit at the host's rate (1x instead of 2x): no half-band filters, half the
    /// nodal solves; the stages' trapezoids and the BBD's clock sampling are coarser (the treble's warp, the aliasing of
    /// the BBD's soft limit)
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        let os = if low_latency { 1 } else { OVERSAMPLING };
        let rate = sample_rate * os as f64;
        // The same for every channel and rate (400 integration steps x 256 points: most of a build's time)
        static TABLE_CACHE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
        let table = TABLE_CACHE
            .get_or_init(|| (0..TABLE).map(|k| oscillator_hz(V_E_MAX * k as f64 / (TABLE - 1) as f64)).collect())
            .clone();
        let mut c = Self {
            rate,
            input: input_stage(rate),
            pre: pre_filter(rate),
            post: post_filter(rate),
            output: output_stage(rate),
            buckets: vec![0.0; PERIODS],
            at: 0,
            phase: 0.0,
            last: 0.0,
            held: 0.0,
            table,
            lfo: 0.0,
            wiper: 0.0,
            clock: 0.0,
            os,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            static_bbd: false,
            settings: Ce2Settings::default(),
        };
        c.clock = c.clock_at(0.0);
        c
    }

    /// The delay (samples) of the half-band filters of the oversampling: none at 1x
    pub fn latency(&self) -> u32 {
        if self.os == 1 { 0 } else { crate::oversampling::round_trip_latency(1) }
    }

    pub fn set(&mut self, s: &Ce2Settings) {
        self.settings = *s;
    }

    /// The BBD as a plain gain, without its delay (for the A/B against the circuit, which holds no delay)
    pub fn set_static_bbd(&mut self, on: bool) {
        self.static_bbd = on;
    }

    pub fn reset(&mut self) {
        self.input.reset();
        self.pre.reset();
        self.post.reset();
        self.output.reset();
        self.buckets.iter_mut().for_each(|v| *v = 0.0);
        self.phase = 0.0;
        self.last = 0.0;
        self.held = 0.0;
        self.lfo = 0.0;
        self.wiper = 0.0;
        self.up.reset();
        self.down.reset();
    }

    /// The BBD's clock (Hz, per phase) with the DEPTH wiper at @p wiper volts about the reference
    fn clock_at(&self, wiper: f64) -> f64 {
        let v_e = (VC / 2.0 + wiper - VBE).clamp(0.0, V_E_MAX);
        let x = v_e / V_E_MAX * (TABLE - 1) as f64;
        let k = (x as usize).min(TABLE - 2);
        let f = self.table[k] + (x - k as f64) * (self.table[k + 1] - self.table[k]);
        f / CLOCK_DIVIDER
    }

    /// The delay now (s)
    pub fn delay(&self) -> f64 {
        PERIODS as f64 / self.clock
    }

    /// The LFO and the clock, once a host sample: the triangle (its peak from the Schmitt trigger), the DEPTH pot (the
    /// wiper takes its share of the triangle, through R34 and C20), Q4, the oscillator
    #[inline]
    fn modulate(&mut self) {
        let s = self.settings;
        let hz = lfo_hz(s.rate);
        let dt = self.os as f64 / self.rate;
        self.lfo = (self.lfo + hz * dt).fract();
        let triangle = LFO_PEAK * (4.0 * (self.lfo - 0.5).abs() - 1.0);
        let d = s.depth.clamp(0.0, 1.0);
        let corner = 1.0 / (R34 + d * (1.0 - d) * DEPTH_POT) / C20;
        let k = 1.0 - exp(-corner * dt);
        self.wiper += k * (d * triangle - self.wiper);
        self.clock = self.clock_at(self.wiper);
    }

    /// The BBD at one fast sample: @p x volts in, the held output (volts)
    #[inline]
    fn bbd(&mut self, x: f64) -> f64 {
        if self.static_bbd {
            return BBD_GAIN * x;
        }
        let x = BBD_SWING * tanh(x / BBD_SWING);
        // The clock's instants within this sample: at each the chain moves a bucket on (the oldest comes out and is held),
        // the signal at that instant (between the last sample and this one) going in
        let step = self.clock / self.rate;
        let before = self.phase;
        self.phase += step;
        let mut m = before.floor() + 1.0;
        while m <= self.phase {
            let t = (m - before) / step;
            self.held = self.buckets[self.at];
            self.buckets[self.at] = self.last + t * (x - self.last);
            self.at = if self.at + 1 == PERIODS { 0 } else { self.at + 1 };
            m += 1.0;
        }
        if self.phase > 1e6 {
            self.phase -= 1e6;
        }
        self.last = x;
        BBD_GAIN * self.held
    }

    /// One sample of the pedal, in place (a sample of 1 is [`VOLTS_PER_UNIT`] volts)
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let dry = *x;
        let target = if self.settings.engaged { 1.0 } else { 0.0 };
        self.engaged += (target - self.engaged).clamp(-self.step, self.step);
        self.modulate();
        let mut buffer = [0.0f32; 8];
        if self.os == 1 {
            buffer[0] = *x;
        } else {
            self.up.process(&mut buffer, *x);
        }
        let mut v = [0.0f64; MAXN];
        for sample in buffer.iter_mut().take(self.os) {
            self.input.step(f64::from(*sample) * VOLTS_PER_UNIT, &mut v);
            let u1 = v[INPUT_OUT];
            self.pre.step(u1, &mut v);
            let into_bbd = v[PRE_OUT];
            let from_bbd = self.bbd(into_bbd);
            self.post.step(from_bbd, &mut v);
            let wet = v[POST_OUT];
            self.output.step(u1 + wet, &mut v);
            *sample = (v[OUT_OUT] / VOLTS_PER_UNIT) as f32;
        }
        let out = if self.os == 1 { buffer[0] } else { self.down.process(&mut buffer) };
        *x = dry + (out - dry) * self.engaged;
    }
}
