//! The Boss BD-2 Blues Driver by its equations; `spice/bd2.cir` is the reference circuit (the "Blues Driver 2 Clone"
//! schematic, whose values are the pedal's) and ngspice runs it as the A/B (`tests/spice_ab.rs`).
//!
//! The pedal is two discrete operational amplifiers, each a JFET pair (the gain), a PNP (the second gain and the
//! output, its collector the node whose 2.2 k load sets the swing) and the GAIN pot's gang in its feedback, around a
//! passive tone shaper and a clipper of silicon diodes (two each way); then LEVEL and TONE, an op-amp stage with the
//! bass boost (a gyrator) and the output. Everything but the transistors' own exponential and the diodes is linear, and
//! it is solved as the circuit is: three nodal networks ([`Nodal`]: the parts' equations solved once when a knob moves,
//! then a few multiplications a sample), each amplifier a transconductance into a pole whose output current is the PNP's
//! exponential (the collector current from its base swing, a soft saturation near the supply), and the diodes a
//! node's current, both found at each sample together by Newton's method. The signals are the deviations from the
//! pedal's operating point (the 4.5 V bias), so the capacitors that block it are not simulated.
//!
//! Approximations (the engine has no transistor model in equations): the JFET pair is its small-signal transconductance
//! (its own limit, the tail current, is not there: the PNP's cutoff and saturation do the clipping), the bipolars' base
//! and Miller capacitances are one pole per amplifier (fitted to the circuit), the gyrator's transistor its gm and base
//! resistance at the bias point, and the output op-amp's swing a soft clip after its stage.
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output.

use super::bd2_fit;
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
const OVERSAMPLING: usize = 2;
/// The low latency mode's factor: 2, as the exact model's. At 1x the fitted model measured -20 to -25 dB ESR against the
/// exact one and its aliasing rose to -25 dB (against -63) for 0.08 ms less delay: not worth it (`docs/analogicos.md`)
pub const LOW_LATENCY_OVERSAMPLING: usize = 2;

// The parts (the pedal's, `spice/bd2.cir`)
const C1: f64 = 0.1e-6;
const R2: f64 = 220e3;
const R3: f64 = 2.2e3;
const C4: f64 = 47e-12;
const R5: f64 = 1.5e3;
const C2: f64 = 0.15e-6;
const C3: f64 = 47e-12;
const R6: f64 = 22e3;
const R7: f64 = 2.2e3;
const R8: f64 = 100e3;
const C5: f64 = 220e-12;
const R9: f64 = 330e3;
const C6: f64 = 0.1e-6;
const C7: f64 = 0.047e-6;
const R10: f64 = 1e6;
const R11: f64 = 15e3;
const C8: f64 = 2.2e-9;
const R12: f64 = 1e6;
const R13: f64 = 2.2e3;
const C11: f64 = 100e-12;
const C9: f64 = 1e-6;
const R15: f64 = 2.2e3;
const R16: f64 = 33e3;
const C10: f64 = 100e-12;
const R17: f64 = 2.2e3;
const R18: f64 = 5.6e3;
const C12: f64 = 5.6e-9;
const C13: f64 = 5.6e-9;
const C14: f64 = 18e-9;
const C15: f64 = 18e-9;
const C16: f64 = 47e-9;
const R19: f64 = 470e3;
const R20: f64 = 6.8e3;
const C17: f64 = 2.2e-9;
const C18: f64 = 56e-9;
const R23: f64 = 1.2e3;
const R22: f64 = 10e3;
const C19: f64 = 56e-9;
const R21: f64 = 470e3;
const C20: f64 = 10e-6;
const R24: f64 = 2e6;
const GAIN_POT: f64 = 250e3;
const TONE_POT: f64 = 10e3;
const LEVEL_POT: f64 = 100e3;

/// The TL071 of the reference (a transconductance of 1 mS into 100 Meg with 53 pF, and a follower of 10 S)
const OPAMP_GM: f64 = 1e-3;
const OPAMP_RP: f64 = 100e6;
const OPAMP_CP: f64 = 53e-12;
const OPAMP_FOLLOW: f64 = 10.0;
/// The gyrator's transistor (SPICE's 2N3904 as the circuit engine's), its base-emitter voltage at rest (V), and its Early
/// factor there (its collector at the supply, its base 5 V under it)
const Q7_IS: f64 = 1e-14;
const Q7_BF: f64 = 300.0;
const Q7_REST: f64 = 0.625_63;
const Q7_EARLY: f64 = 1.050_06;

/// The supply and the amplifiers' operating point (the reference's DC solution): the base node's and the output node's
/// volts at rest
const VCC: f64 = 9.0;
const V_BASE: f64 = 8.325_77;
const V_OUT: f64 = 4.771_30;
/// The JFET pair, at its bias (the drain currents 0.317 mA and 0.684 mA, gm of 1.07 mS and 1.57 mS of the SPICE model
/// J201, VTO -0.8 and BETA 0.9 m) with the 4.7 k of their common source: the first one's drain current is
/// GM times the first gate's volts minus RHO times the second gate's (the feedback's). D = 1 / (1 / R4 + gm1 + gm2);
/// GM = gm1 (1 - gm1 D), RHO = gm2 D / (1 - gm1 D)
const PAIR_GM: f64 = 0.6677e-3;
const RHO: f64 = 0.8807;
/// The PNP (SPICE's, as the circuit engine's): saturation current, betas, Early voltage and the thermal voltage
const PNP_IS: f64 = 1e-14;
const PNP_BF: f64 = 200.0;
const PNP_BR: f64 = 4.0;
const PNP_VAF: f64 = 100.0;
const VT: f64 = 0.025_864_6;
const INV_VT: f64 = 1.0 / VT;
/// The silicon diodes (SPICE's 1N914 here): saturation current and emission times the thermal voltage
const DIODE_IS: f64 = 2.52e-9;
const DIODE_NVT: f64 = 1.752 * 0.025_864_6;
/// What the TL071 swings about its bias on 9 V (V)
const SWING: f64 = 3.2;

/// The pedal's knobs, 0 to 1, and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bd2Settings {
    pub gain: f64,
    pub tone: f64,
    pub level: f64,
    /// The footswitch: the effect in, or the input as it is (crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for Bd2Settings {
    fn default() -> Self {
        Self { gain: 0.5, tone: 0.5, level: 0.5, engaged: true }
    }
}

/// A log (audio) taper pot's fraction of its track at a rotation (0 to 1): 10 % at half way
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

/// The GAIN pot's resistance in the feedback (both gangs): 250 k, audio taper
pub fn gain_ohms(gain: f64) -> f64 {
    (GAIN_POT * taper(gain)).max(1.0)
}

const MAX_NODES: usize = 16;
const MAX_STATES: usize = 24;
const GMIN: f64 = 1e-12;

#[derive(Clone, Copy, Debug)]
enum El {
    R(usize, usize, f64),
    C(usize, usize, f64),
    /// A current of gm times (v(cp) - v(cn)) into @p to, out of @p from
    G { to: usize, from: usize, cp: usize, cn: usize, gm: f64 },
}

/// A linear network with a source at one node, current injections at up to three, and transconductances: solved once
/// (the trapezoidal companions of the capacitors), then each sample's node voltages from the input, the states and the
/// injections
#[derive(Clone, Debug)]
struct Nodal {
    rate: f64,
    nodes: usize,
    input: usize,
    /// The response of each node to the input, to each state, and to a unit injection at each of the three nodes
    vu: [f64; MAX_NODES],
    w: [[f64; MAX_NODES]; MAX_STATES],
    z: [[f64; MAX_NODES]; 3],
    /// The response of each state's voltage (its two nodes' difference) to a unit injection at each of the three nodes
    zd: [[f64; 3]; MAX_STATES],
    /// Each state's conductance and nodes
    caps: [(usize, usize, f64); MAX_STATES],
    states: usize,
    s: [f64; MAX_STATES],
}

impl Nodal {
    fn new(rate: f64, nodes: usize, input: usize) -> Self {
        assert!(nodes <= MAX_NODES);
        Self {
            rate,
            nodes,
            input,
            vu: [0.0; MAX_NODES],
            w: [[0.0; MAX_NODES]; MAX_STATES],
            z: [[0.0; MAX_NODES]; 3],
            zd: [[0.0; 3]; MAX_STATES],
            caps: [(0, 0, 0.0); MAX_STATES],
            states: 0,
            s: [0.0; MAX_STATES],
        }
    }

    /// Solves the elements @p els, with the injections' nodes @p inj (0: none)
    fn set(&mut self, els: &[El], inj: [usize; 3]) {
        let mut slot = [usize::MAX; MAX_NODES];
        let mut m = 0;
        for (i, s) in slot.iter_mut().enumerate().take(self.nodes).skip(1) {
            if i != self.input {
                *s = m;
                m += 1;
            }
        }
        let mut a = [[0.0f64; 2 * MAX_NODES]; MAX_NODES];
        let mut bu = [0.0f64; MAX_NODES];
        let input = self.input;
        let mut put = |a: &mut [[f64; 2 * MAX_NODES]; MAX_NODES], row: usize, col: usize, v: f64| {
            if slot[row] == usize::MAX || row == 0 {
                return;
            }
            if col == input {
                bu[slot[row]] -= v;
            } else if col != 0 {
                a[slot[row]][slot[col]] += v;
            }
        };
        let warp = 2.0 * self.rate;
        let mut states = 0;
        for e in els {
            match *e {
                El::R(p, q, ohms) => {
                    let y = 1.0 / ohms;
                    put(&mut a, p, p, y);
                    put(&mut a, p, q, -y);
                    put(&mut a, q, q, y);
                    put(&mut a, q, p, -y);
                }
                El::C(p, q, farads) => {
                    let y = farads * warp;
                    put(&mut a, p, p, y);
                    put(&mut a, p, q, -y);
                    put(&mut a, q, q, y);
                    put(&mut a, q, p, -y);
                    assert!(states < MAX_STATES);
                    self.caps[states] = (p, q, y);
                    states += 1;
                }
                El::G { to, from, cp, cn, gm } => {
                    put(&mut a, to, cp, -gm);
                    put(&mut a, to, cn, gm);
                    if from != 0 {
                        put(&mut a, from, cp, gm);
                        put(&mut a, from, cn, -gm);
                    }
                }
            }
        }
        for (r, row) in a.iter_mut().enumerate().take(m) {
            row[r] += GMIN;
        }
        // invert: [a | I]
        for (r, row) in a.iter_mut().enumerate().take(m) {
            row[m + r] = 1.0;
        }
        for col in 0..m {
            let pivot = (col..m).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs())).unwrap_or(col);
            a.swap(pivot, col);
            let d = a[col][col];
            for c in 0..2 * m {
                a[col][c] /= d;
            }
            for r in 0..m {
                if r != col && a[r][col] != 0.0 {
                    let f = a[r][col];
                    for c in 0..2 * m {
                        a[r][c] -= f * a[col][c];
                    }
                }
            }
        }
        let inv = |r: usize, c: usize| a[r][m + c];
        self.vu = [0.0; MAX_NODES];
        self.w = [[0.0; MAX_NODES]; MAX_STATES];
        self.z = [[0.0; MAX_NODES]; 3];
        for node in 1..self.nodes {
            if node == input {
                self.vu[node] = 1.0;
                continue;
            }
            let r = slot[node];
            self.vu[node] = (0..m).map(|c| inv(r, c) * bu[c]).sum();
            for e in 0..states {
                let (p, q, _) = self.caps[e];
                let mut v = 0.0;
                if p != 0 && p != input {
                    v += inv(r, slot[p]);
                }
                if q != 0 && q != input {
                    v -= inv(r, slot[q]);
                }
                self.w[e][node] = v;
            }
            for (j, &n) in inj.iter().enumerate() {
                if n != 0 {
                    self.z[j][node] = inv(r, slot[n]);
                }
            }
        }
        self.zd = [[0.0; 3]; MAX_STATES];
        for e in 0..states {
            let (p, q, _) = self.caps[e];
            for j in 0..3 {
                self.zd[e][j] = self.z[j][p] - self.z[j][q];
            }
        }
        if states != self.states {
            self.s = [0.0; MAX_STATES];
        }
        self.states = states;
    }

    fn reset(&mut self) {
        self.s = [0.0; MAX_STATES];
    }

    /// Every node's voltage with no injections, for the input @p u
    #[inline]
    fn base(&self, u: f64) -> [f64; MAX_NODES] {
        let mut v = [0.0; MAX_NODES];
        for (x, r) in v.iter_mut().zip(&self.vu) {
            *x = r * u;
        }
        for e in 0..self.states {
            let s = self.s[e];
            for (x, r) in v.iter_mut().zip(&self.w[e]) {
                *x += r * s;
            }
        }
        v
    }

    /// A node's voltage for the no-injection voltages @p base and the injections' currents @p cs (signed)
    #[inline]
    fn node(&self, base: &[f64; MAX_NODES], cs: [f64; 3], n: usize) -> f64 {
        base[n] + self.z[0][n] * cs[0] + self.z[1][n] * cs[1] + self.z[2][n] * cs[2]
    }

    /// The states after a sample whose no-injection node voltages were @p base and injections @p cs
    #[inline]
    fn advance(&mut self, base: &[f64; MAX_NODES], cs: [f64; 3]) {
        for e in 0..self.states {
            let (p, q, g) = self.caps[e];
            let zd = &self.zd[e];
            let dv = (base[p] - base[q]) + zd[0] * cs[0] + zd[1] * cs[1] + zd[2] * cs[2];
            self.s[e] = 2.0 * g * dv - self.s[e];
        }
    }
}

/// e^x to double precision's last digits (relative error under 1e-15), without a library call: x = k ln 2 + r with
/// |r| <= ln 2 / 2, a Taylor polynomial of r and 2^k by the exponent's bits. @p x is within about +-700 (the callers
/// clamp it)
#[inline(always)]
fn fexp(x: f64) -> f64 {
    const LN2_HI: f64 = 6.931_471_803_691_238_2e-1;
    const LN2_LO: f64 = 1.908_214_929_270_587_7e-10;
    let x = x.clamp(-700.0, 700.0);
    let k = (x * std::f64::consts::LOG2_E).round();
    let r = (x - k * LN2_HI) - k * LN2_LO;
    // Estrin's scheme: the powers of r side by side, a shorter chain than Horner's
    let r2 = r * r;
    let r4 = r2 * r2;
    let r8 = r4 * r4;
    let p01 = 1.0 + r;
    let p23 = 0.5 + r * (1.0 / 6.0);
    let p45 = 1.0 / 24.0 + r * (1.0 / 120.0);
    let p67 = 1.0 / 720.0 + r * (1.0 / 5_040.0);
    let p89 = 1.0 / 40_320.0 + r * (1.0 / 362_880.0);
    let p1011 = 1.0 / 3_628_800.0 + r * (1.0 / 39_916_800.0);
    let p12 = 1.0 / 479_001_600.0;
    let q0 = p01 + r2 * p23;
    let q1 = p45 + r2 * p67;
    let q2 = p89 + r2 * p1011;
    let p = q0 + r4 * (q1 + r4 * q2) + r8 * r4 * p12;
    f64::from_bits(((k as i64 + 1023) as u64) << 52) * p
}

/// The PNP's base current and collector current (A, into the nodes) for the emitter-base voltage @p v1 and the
/// collector-base voltage @p v2, and their slopes by them (the Ebers-Moll model with the Early effect, as the circuit
/// engine's): ([ib, ic], [[dib/dv1, dib/dv2], [dic/dv1, dic/dv2]])
#[inline]
fn pnp(v1: f64, v2: f64) -> ([f64; 2], [[f64; 2]; 2]) {
    let e1 = fexp((v1 * INV_VT).min(80.0));
    // (a collector junction reverse biased by more than a volt: its exponential is under 1e-17 and adds nothing a
    // double could keep next to the currents it joins)
    let u2 = v2 * INV_VT;
    let e2 = if u2 < -40.0 { 0.0 } else { fexp(u2.min(80.0)) };
    let early = 1.0 - v2 / PNP_VAF;
    let transport = PNP_IS * (e1 - e2);
    let ibe = PNP_IS / PNP_BF * (e1 - 1.0);
    let ibc = PNP_IS / PNP_BR * (e2 - 1.0);
    let (d1, d2) = (e1 * INV_VT, e2 * INV_VT);
    (
        [ibe + ibc, transport * early - ibc],
        [
            [PNP_IS / PNP_BF * d1, PNP_IS / PNP_BR * d2],
            [PNP_IS * d1 * early, -PNP_IS * d2 * early - transport / PNP_VAF - PNP_IS / PNP_BR * d2],
        ],
    )
}

/// An increasing function y(x) known the other way round, x(y) with its slope (both explicit): tabulated at uniform y as
/// a cubic Hermite interpolation (relative error under 1e-8) so that evaluating it takes no exponential and no
/// iteration. Outside the nodes `eval` answers `None` and the caller solves it the long way. Each segment k, between
/// the nodes k and k + 1, is [x, y, h * slope, h * slope at the next node, 1 / h, y at the next node] (h in x)
#[derive(Clone, Debug)]
struct Curve {
    seg: Vec<[f64; 6]>,
}

impl Curve {
    /// @p inverse gives x and dx/dy for a y; the table has @p nodes + 1 nodes, from @p y0 to @p y1
    fn new(y0: f64, y1: f64, nodes: usize, inverse: impl Fn(f64) -> (f64, f64)) -> Self {
        let at: Vec<[f64; 3]> = (0..=nodes)
            .map(|k| {
                let y = y0 + (y1 - y0) * k as f64 / nodes as f64;
                let (x, dx) = inverse(y);
                [x, y, 1.0 / dx]
            })
            .collect();
        let mut seg: Vec<[f64; 6]> = (0..nodes)
            .map(|k| {
                let (p, q) = (at[k], at[k + 1]);
                let h = q[0] - p[0];
                [p[0], p[1], h * p[2], h * q[2], 1.0 / h, q[1]]
            })
            .collect();
        // (the last node, a segment of no width that is never inside)
        let l = at[nodes];
        seg.push([l[0], l[1], 0.0, 0.0, 0.0, l[1]]);
        assert!(seg.windows(2).all(|w| w[1][0] > w[0][0]));
        Self { seg }
    }

    /// y(x) by the table, from the segment the last call (@p hint) or its neighbours found
    #[inline]
    fn eval(&self, x: f64, hint: &mut usize) -> Option<f64> {
        let n = &self.seg;
        let last = n.len() - 1;
        if !(x >= n[0][0] && x < n[last][0]) {
            return None;
        }
        let mut k = (*hint).min(last - 1);
        if n[k][0] > x {
            k = if k > 0 && n[k - 1][0] <= x { k - 1 } else { n.partition_point(|p| p[0] <= x) - 1 };
        } else if n[k + 1][0] <= x {
            k = if k + 2 <= last && n[k + 2][0] > x { k + 1 } else { n.partition_point(|p| p[0] <= x) - 1 };
        }
        *hint = k;
        let s = &n[k];
        let t = (x - s[0]) * s[4];
        let t2 = t * t;
        let t3 = t2 * t;
        Some((2.0 * t3 - 3.0 * t2 + 1.0) * s[1] + (3.0 * t2 - 2.0 * t3) * s[5] + (t3 - 2.0 * t2 + t) * s[2] + (t3 - t2) * s[3])
    }
}

/// The gyrator transistor's emitter current and base current (A) at the base-emitter voltage @p v, and their slope
#[inline]
fn q7(v: f64) -> ([f64; 2], [f64; 2]) {
    let e = fexp((v * INV_VT).min(80.0));
    let ic = Q7_IS * (e - 1.0) * Q7_EARLY;
    let ib = Q7_IS / Q7_BF * (e - 1.0);
    let d = Q7_IS * e * INV_VT;
    ([ic + ib, ib], [d * Q7_EARLY + d / Q7_BF, d / Q7_BF])
}

/// A soft clip: x / (1 + |x / v|^n)^(1/n)
#[inline]
fn clip(x: f64, v: f64, n: f64) -> f64 {
    if n == 8.0 {
        // (1 + p)^(-1/8) by three square roots
        let q = x / v;
        let q2 = q * q;
        let q4 = q2 * q2;
        let p = q4 * q4;
        return x / (1.0 + p).sqrt().sqrt().sqrt();
    }
    x * crate::math::exp(-crate::math::log(1.0 + crate::math::pow((x / v).abs(), n)) / n)
}

/// A pair of silicon diodes each way across a node: current and conductance at @p v
#[inline]
fn diodes(v: f64) -> (f64, f64) {
    const A: f64 = 2.0 * DIODE_NVT;
    const IS_A: f64 = DIODE_IS / A;
    let e = fexp((v * (1.0 / A)).clamp(-40.0, 40.0));
    let em = 1.0 / e;
    (DIODE_IS * (e - em), IS_A * (e + em))
}

/// Solves the 3 by 3 system @p j x = @p r by the cofactors (one division: a shorter chain than elimination's), unless the
/// matrix is so near singular that the cancellation could show (then by elimination with pivoting)
#[inline]
fn solve3(j: [[f64; 3]; 3], r: [f64; 3]) -> [f64; 3] {
    let c0 = [
        j[1][1] * j[2][2] - j[1][2] * j[2][1],
        j[1][2] * j[2][0] - j[1][0] * j[2][2],
        j[1][0] * j[2][1] - j[1][1] * j[2][0],
    ];
    let det = j[0][0] * c0[0] + j[0][1] * c0[1] + j[0][2] * c0[2];
    let row = |k: usize| j[k][0].abs() + j[k][1].abs() + j[k][2].abs();
    if det.abs() <= 1e-9 * row(0) * row(1) * row(2) || !det.is_finite() {
        return solve3_pivoted(j, r);
    }
    let inv = 1.0 / det;
    let c1 = [
        j[0][2] * j[2][1] - j[0][1] * j[2][2],
        j[0][0] * j[2][2] - j[0][2] * j[2][0],
        j[0][1] * j[2][0] - j[0][0] * j[2][1],
    ];
    let c2 = [
        j[0][1] * j[1][2] - j[0][2] * j[1][1],
        j[0][2] * j[1][0] - j[0][0] * j[1][2],
        j[0][0] * j[1][1] - j[0][1] * j[1][0],
    ];
    [
        (c0[0] * r[0] + c1[0] * r[1] + c2[0] * r[2]) * inv,
        (c0[1] * r[0] + c1[1] * r[1] + c2[1] * r[2]) * inv,
        (c0[2] * r[0] + c1[2] * r[1] + c2[2] * r[2]) * inv,
    ]
}

/// Solves the 3 by 3 system @p j x = @p r (Gaussian elimination with pivoting)
#[inline]
fn solve3_pivoted(mut j: [[f64; 3]; 3], mut r: [f64; 3]) -> [f64; 3] {
    let mut inv = [0.0; 3];
    for c in 0..3 {
        let mut p = c;
        for k in c + 1..3 {
            if j[k][c].abs() > j[p][c].abs() {
                p = k;
            }
        }
        j.swap(p, c);
        r.swap(p, c);
        let d = if j[c][c].abs() < 1e-300 { 1e-300 } else { j[c][c] };
        inv[c] = 1.0 / d;
        for k in c + 1..3 {
            let f = j[k][c] * inv[c];
            for m in c..3 {
                j[k][m] -= f * j[c][m];
            }
            r[k] -= f * r[c];
        }
    }
    let mut x = [0.0; 3];
    for c in (0..3).rev() {
        let mut s = r[c];
        for m in c + 1..3 {
            s -= j[c][m] * x[m];
        }
        x[c] = s * inv[c];
    }
    x
}

/// The residuals, the Jacobian, the currents' deviations (the PNP's base and collector, the diodes') and their slopes at
/// one point of Newton's iteration
#[derive(Clone, Copy)]
struct Eval {
    f: [f64; 3],
    j: [[f64; 3]; 3],
    cur: [f64; 3],
    slope: [[f64; 3]; 3],
}

/// The most a junction's voltage may change in one Newton step (V)
/// The passes of the fitted model's two scalar equations
const FIT_PASSES: usize = 1;
const STEP_LIMIT: f64 = 0.12;
/// A Newton step (sum of the unknowns' changes, V) under which the iteration is done
/// The same for the gyrator transistor's base-emitter voltage (V)
const SETTLED_Q7: f64 = 1e-5;
const SETTLED: f64 = 3e-5;

/// One of the two amplifiers with what is around it: a network, and the PNP's two junction voltages and the diodes'
/// voltage as Newton's unknowns (the currents follow from them: the exponentials stay inside, where the steps can be
/// limited as a circuit simulator limits a junction's)
#[derive(Clone, Debug)]
struct Stage {
    net: Nodal,
    /// The nodes: the PNP's base, its collector, the diodes' (0: none)
    d: usize,
    o: usize,
    t: usize,
    /// The rest values of the unknowns, and the rest currents of the PNP
    rest: [f64; 3],
    rest_i: [f64; 2],
    /// Last sample's unknowns: the emitter-base and collector-base voltages and the diodes' voltage
    x: [f64; 3],
    /// The currents' deviations and slopes there
    cur: [f64; 3],
    slope: [[f64; 3]; 3],
    /// The experimental fitted model's tables (only when asked for)
    fit: Option<Fit>,
}

impl Stage {
    fn new(net: Nodal, d: usize, o: usize, t: usize) -> Self {
        let rest = [VCC - V_BASE, V_OUT - V_BASE, 0.0];
        let (rest_i, _) = pnp(rest[0], rest[1]);
        let mut st = Self { net, d, o, t, rest, rest_i, x: rest, cur: [0.0; 3], slope: [[0.0; 3]; 3], fit: None };
        st.anchor();
        st
    }

    /// The currents and slopes at the unknowns' rest values (the unknowns' last point is the rest)
    fn anchor(&mut self) {
        self.x = self.rest;
        let (i, di) = pnp(self.rest[0], self.rest[1]);
        let g = if self.t != 0 { diodes(self.rest[2]).1 } else { 0.0 };
        self.cur = [i[0] - self.rest_i[0], i[1] - self.rest_i[1], 0.0];
        self.slope = [[di[0][0], di[0][1], 0.0], [di[1][0], di[1][1], 0.0], [0.0, 0.0, g]];
    }

    fn reset(&mut self) {
        self.net.reset();
        self.anchor();
        if let Some(f) = &mut self.fit {
            f.id = 0.0;
        }
    }


    /// The experimental model: the stage's sample by the fitted tables (see [`Fit`])
    #[inline]
    fn run_fit(&mut self, u: f64) -> ([f64; MAX_NODES], [f64; 3]) {
        let base = self.net.base(u);
        let z = &self.net.z;
        let (d, t) = (self.d, self.t);
        let Some(f) = self.fit.as_mut() else { return (base, [0.0; 3]) };
        let mut id = f.id;
        let (mut a, mut c) = (0.0, 0.0);
        // (the diodes' current, last sample's for the first pass, then the pass's own: the clipper loads the amplifier a
        // little, so that the two scalar equations settle in a few passes)
        for _ in 0..FIT_PASSES {
            let [_, a1, c1] = f.solve(-base[d] + z[2][d] * id);
            (a, c) = (a1, c1);
            if t != 0 {
                if let Some(table) = &f.diode {
                    let bt = base[t] + z[0][t] * a + z[1][t] * c;
                    let v = match table.eval(bt, &mut f.dhint) {
                        Some(v) => v,
                        None => {
                            // beyond the table (a volt and a fifth across the pair): the nearest end's current
                            let (lo, hi) = (table.seg[0], table.seg[table.seg.len() - 1]);
                            if bt < lo[0] { lo[1] } else { hi[1] }
                        }
                    };
                    id = (bt - v) / f.zt;
                }
            } else {
                break;
            }
        }
        f.id = id;
        let cs = [a, c, -id];
        self.net.advance(&base, cs);
        (base, cs)
    }

    /// Prepares the fitted tables for the network as it is now
    fn build_fit(&mut self) {
        let (d, t) = (self.d, self.t);
        let z = &self.net.z;
        let zt = if t != 0 { z[2][t] } else { 0.0 };
        if let Some(f) = self.fit.as_mut() {
            f.build(z[0][d], z[1][d], zt);
        }
    }

    /// Solved for the unknowns at this sample (the states advance): the voltages with no injections and the injections'
    /// currents, for [`Nodal::node`]
    #[inline]
    fn run(&mut self, u: f64) -> ([f64; MAX_NODES], [f64; 3]) {
        let base = self.net.base(u);
        let (d, o, t) = (self.d, self.o, self.t);
        let diode = t != 0;
        let z = &self.net.z;
        let rest = self.rest;
        // the currents' deviations for the unknowns, and the nodes' volts for the currents (a into the base node, c into
        // the collector, the diodes' current out of theirs)
        // the currents and their slopes at the unknowns: the exponentials, the only costly part
        let rest_i = self.rest_i;
        let junctions = |x: [f64; 3]| -> ([f64; 3], [[f64; 3]; 3]) {
            let (i, di) = pnp(x[0], x[1]);
            let (id, g) = if diode { diodes(x[2]) } else { (0.0, 0.0) };
            ([i[0] - rest_i[0], i[1] - rest_i[1], id], [[di[0][0], di[0][1], 0.0], [di[1][0], di[1][1], 0.0], [0.0, 0.0, g]])
        };
        // the residuals and the Jacobian at @p x for these currents and slopes
        let assemble = |x: [f64; 3], cur: [f64; 3], slope: [[f64; 3]; 3]| -> Eval {
            let (a, c, id) = (cur[0], cur[1], cur[2]);
            let volts = |n: usize| base[n] + z[0][n] * a + z[1][n] * c - z[2][n] * id;
            let by = |n: usize| -> [f64; 3] {
                let mut r = [0.0; 3];
                for k in 0..3 {
                    r[k] = z[0][n] * slope[0][k] + z[1][n] * slope[1][k] - z[2][n] * slope[2][k];
                }
                r
            };
            let (vd, vo, vt) = (volts(d), volts(o), volts(t));
            let (dd, dov, dt) = (by(d), by(o), by(t));
            let f = [x[0] - (rest[0] - vd), x[1] - (rest[1] + vo - vd), if diode { x[2] - vt } else { 0.0 }];
            let mut j = [[0.0; 3]; 3];
            for k in 0..3 {
                j[0][k] = f64::from(u8::from(k == 0)) + dd[k];
                j[1][k] = f64::from(u8::from(k == 1)) - dov[k] + dd[k];
                j[2][k] = if diode { f64::from(u8::from(k == 2)) - dt[k] } else { f64::from(u8::from(k == 2)) };
            }
            Eval { f, j, cur, slope }
        };
        let norm = |r: [f64; 3]| r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        // the start: last sample's unknowns with the currents and slopes it ended with, for this sample's drive: the
        // first Newton step costs no exponential (a predictor by carrying the unknowns' motion on was tried: the
        // junctions' exponentials make it land where Newton's method does not follow)
        let mut x = self.x;
        let mut at = assemble(x, self.cur, self.slope);
        // (a point's currents are exact once found from the exponentials: only then may a small step end the iteration, so
        // that the linear carrying of the currents never builds up from sample to sample)
        let mut exact = false;
        let mut cur = at.cur;
        for _ in 0..60 {
            let n0 = norm(at.f);
            let mut dx = solve3(at.j, at.f);
            // (a junction's step is limited as a simulator does: no more than a few thermal voltages at a time)
            // (the collector junction's voltage swings by volts while it is reverse biased and no exponential feels it: only
            // the others and a forward collector junction are held to the limit)
            let reach = if x[1] < -1.0 { 1.0 } else { STEP_LIMIT };
            let big = (dx[0].abs() / STEP_LIMIT).max(dx[1].abs() / reach).max(dx[2].abs() / STEP_LIMIT);
            if big > 1.0 {
                for v in &mut dx {
                    *v /= big;
                }
            }
            let delta = dx[0].abs() + dx[1].abs() + dx[2].abs();
            if exact && delta < SETTLED {
                // the step is so small that Newton's quadratic convergence leaves the error far under a microvolt: take
                // it, with the currents moved along their slopes instead of being found again
                x = [x[0] - dx[0], x[1] - dx[1], x[2] - dx[2]];
                for (r, c) in cur.iter_mut().enumerate() {
                    *c -= at.slope[r][0] * dx[0] + at.slope[r][1] * dx[1] + at.slope[r][2] * dx[2];
                }
                break;
            }
            let mut step = 1.0;
            let mut next = x;
            let mut tried = at;
            for _ in 0..8 {
                next = [x[0] - step * dx[0], x[1] - step * dx[1], x[2] - step * dx[2]];
                let (c, sl) = junctions(next);
                tried = assemble(next, c, sl);
                if norm(tried.f) < n0 {
                    break;
                }
                step *= 0.5;
            }
            x = next;
            at = tried;
            exact = true;
            cur = at.cur;
        }
        self.cur = cur;
        self.slope = at.slope;
        self.x = x;
        let cs = [cur[0], cur[1], -cur[2]];
        self.net.advance(&base, cs);
        (base, cs)
    }
}


/// The experimental fitted model of an amplifier (`Bd2::new_fitted`; not what the plugin plays). The PNP is not solved
/// by Newton's method on its junctions: its currents are taken from the reference circuit's measured static curves
/// along the collector's audio-band load line (`bd2_fit.rs`), a function of the emitter-base voltage alone, so that the
/// amplifier's loop is one scalar equation, delta + zab a(x) + zcb c(x) = B (the network's responses to the PNP's two
/// currents, B from the no-injection voltages), solved by the lookup of its tabulated inverse (cubic Hermite in B, with
/// the voltage and both currents together): no exponential, no iteration. The clipper's diodes are the same kind of
/// scalar equation (a table, exact), their current coupled back one sample late.
#[derive(Clone, Debug)]
struct Fit {
    nodes: &'static [[f64; 4]],
    /// The PNP's currents at rest (base, collector)
    rest_i: [f64; 2],
    /// The inverse's segments: [B, 1 / width, y0 (x, a, c), y1, slope0 * width, slope1 * width]
    seg: Vec<[f64; 14]>,
    hint: usize,
    ok: bool,
    /// The diodes' table of K(v) = v + z * i(v), its hint and z; the diodes' last current
    diode: Option<Curve>,
    dhint: usize,
    zt: f64,
    id: f64,
}

/// A cubic Hermite interpolation's value and slope between two nodes
fn hermite(x: f64, h: f64, p: ([f64; 2], [f64; 2])) -> (f64, f64) {
    let t = x / h;
    let (t2, t3) = (t * t, t * t * t);
    let v = (2.0 * t3 - 3.0 * t2 + 1.0) * p.0[0] + (3.0 * t2 - 2.0 * t3) * p.0[1] + h * ((t3 - 2.0 * t2 + t) * p.1[0] + (t3 - t2) * p.1[1]);
    let d = (6.0 * t2 - 6.0 * t) / h * (p.0[0] - p.0[1]) + (3.0 * t2 - 4.0 * t + 1.0) * p.1[0] + (3.0 * t2 - 2.0 * t) * p.1[1];
    (v, d)
}

impl Fit {
    fn new(nodes: &'static [[f64; 4]], with_diodes: bool) -> Self {
        let rest0 = VCC - V_BASE;
        let k = ((rest0 - bd2_fit::X0_LO) / bd2_fit::X0_STEP).floor() as usize;
        let x = rest0 - (bd2_fit::X0_LO + k as f64 * bd2_fit::X0_STEP);
        let (a, b) = (nodes[k], nodes[k + 1]);
        let rest_i = [
            hermite(x, bd2_fit::X0_STEP, ([a[0], b[0]], [a[2], b[2]])).0,
            hermite(x, bd2_fit::X0_STEP, ([a[1], b[1]], [a[3], b[3]])).0,
        ];
        Self {
            nodes,
            rest_i,
            seg: vec![[0.0; 14]; nodes.len()],
            hint: 0,
            ok: false,
            diode: with_diodes.then(|| Curve { seg: Vec::new() }),
            dhint: 0,
            zt: 0.0,
            id: 0.0,
        }
    }

    /// The tables for a network whose responses are @p zab (the base node to the base current) and @p zcb (to the
    /// collector current), and @p zt (the diodes' node to its own current; 0: none)
    fn build(&mut self, zab: f64, zcb: f64, zt: f64) {
        let rest0 = VCC - V_BASE;
        let n = self.nodes.len();
        let row = |j: usize| {
            let r = self.nodes[j];
            let x = bd2_fit::X0_LO + j as f64 * bd2_fit::X0_STEP;
            let dk = 1.0 + zab * r[2] + zcb * r[3];
            let k = (x - rest0) + zab * (r[0] - self.rest_i[0]) + zcb * (r[1] - self.rest_i[1]);
            (k, [x, r[0] - self.rest_i[0], r[1] - self.rest_i[1]], [1.0 / dk, r[2] / dk, r[3] / dk], dk)
        };
        self.ok = true;
        let mut prev = row(0);
        for j in 0..n - 1 {
            let next = row(j + 1);
            let h = next.0 - prev.0;
            if h <= 0.0 || prev.3 <= 0.0 {
                self.ok = false;
                return;
            }
            let s = &mut self.seg[j];
            s[0] = prev.0;
            s[1] = 1.0 / h;
            for c in 0..3 {
                s[2 + c] = prev.1[c];
                s[5 + c] = next.1[c];
                s[8 + c] = prev.2[c] * h;
                s[11 + c] = next.2[c] * h;
            }
            prev = next;
        }
        self.hint = self.hint.min(n - 2);
        if zt > 0.0 && (zt != self.zt || self.diode.as_ref().is_some_and(|d| d.seg.is_empty())) {
            self.zt = zt;
            self.diode = Some(Curve::new(-1.2, 1.2, 400, |v| {
                let (i, g) = diodes(v);
                (v + zt * i, 1.0 + zt * g)
            }));
        }
    }

    /// The emitter-base voltage and the PNP's currents' deviations for the equation's right side @p b
    #[inline]
    fn solve(&mut self, b: f64) -> [f64; 3] {
        let n = self.seg.len() - 1;
        let first = &self.seg[0];
        if b < first[0] {
            return [first[2] + (b - first[0]), first[3], first[4]];
        }
        let mut k = self.hint.min(n - 1);
        let s = &self.seg;
        if s[k][0] > b {
            k = if k > 0 && s[k - 1][0] <= b { k - 1 } else { s[..n].partition_point(|p| p[0] <= b).saturating_sub(1) };
        } else if k + 1 < n && s[k + 1][0] <= b {
            k = if k + 2 < n && s[k + 2][0] > b { k + 1 } else { s[..n].partition_point(|p| p[0] <= b).saturating_sub(1) };
        }
        let sg = &s[k];
        let t = (b - sg[0]) * sg[1];
        if t >= 1.0 && k + 1 >= n {
            // (beyond the last node: held there)
            return [sg[5], sg[6], sg[7]];
        }
        self.hint = k;
        let (t2, t3) = (t * t, t * t * t);
        let (h00, h01, h10, h11) = (2.0 * t3 - 3.0 * t2 + 1.0, 3.0 * t2 - 2.0 * t3, t3 - 2.0 * t2 + t, t3 - t2);
        [
            h00 * sg[2] + h01 * sg[5] + h10 * sg[8] + h11 * sg[11],
            h00 * sg[3] + h01 * sg[6] + h10 * sg[9] + h11 * sg[12],
            h00 * sg[4] + h01 * sg[7] + h10 * sg[10] + h11 * sg[13],
        ]
    }
}

// Block 1: the input, the first amplifier, the tone shaper, the clipper, up to the second amplifier's gate
const A_IN: usize = 1;
const A_G1: usize = 2;
const A_F: usize = 3;
const A_GR: usize = 4;
const A_GM: usize = 5;
const A_D: usize = 6;
const A_O: usize = 7;
const A_U: usize = 8;
const A_C5: usize = 9;
const A_T: usize = 10;
const A_V: usize = 11;
const A_G2: usize = 12;

fn first_elements(gain: f64) -> [El; 21] {
    let rg = gain_ohms(gain);
    [
        El::C(A_IN, A_G1, C1),
        El::R(A_G1, 0, R2),
        El::R(A_F, A_GR, R5),
        El::C(A_GR, 0, C2),
        El::C(A_O, A_F, C3),
        El::R(A_F, A_GM, R6),
        El::R(A_GM, A_O, rg),
        El::G { to: A_D, from: 0, cp: A_G1, cn: 0, gm: -PAIR_GM },
        El::G { to: A_D, from: 0, cp: A_F, cn: 0, gm: RHO * PAIR_GM },
        El::R(A_D, 0, R3),
        El::C(A_D, A_O, C4),
        El::R(A_O, 0, R7),
        El::R(A_O, A_U, R8),
        El::C(A_O, A_C5, C5),
        El::R(A_C5, A_T, R9),
        El::C(A_U, A_T, C6),
        El::C(A_U, A_V, C7),
        El::R(A_V, A_T, R10),
        El::R(A_V, 0, R11),
        El::C(A_T, A_G2, C8),
        El::R(A_G2, 0, R12),
    ]
}

// Block 2: the second amplifier, the tone network, LEVEL, up to the op-amp's input
const B_IN: usize = 1;
const B_F: usize = 2;
const B_GR: usize = 3;
const B_GM: usize = 4;
const B_D: usize = 5;
const B_O: usize = 6;
const B_W: usize = 7;
const B_TT: usize = 8;
const B_WP: usize = 9;
const B_TB: usize = 10;
const B_LW: usize = 11;
const B_X: usize = 12;

fn second_elements(gain: f64, tone: f64, level: f64) -> [El; 21] {
    let rg = gain_ohms(gain);
    let ratio = taper(level).clamp(1e-4, 1.0 - 1e-4);
    [
        El::C(B_O, B_F, C10),
        El::R(B_F, B_GM, R16),
        El::R(B_GM, B_O, rg),
        El::R(B_F, B_GR, R15),
        El::C(B_GR, 0, C9),
        El::G { to: B_D, from: 0, cp: B_IN, cn: 0, gm: -PAIR_GM },
        El::G { to: B_D, from: 0, cp: B_F, cn: 0, gm: RHO * PAIR_GM },
        El::R(B_D, 0, R13),
        El::C(B_D, B_O, C11),
        El::R(B_O, 0, R17),
        El::R(B_O, B_W, R18),
        El::C(B_O, B_W, C12),
        El::C(B_W, 0, C13),
        El::C(B_W, B_TT, C14),
        El::R(B_TT, B_WP, (TONE_POT * (1.0 - tone.clamp(0.0, 1.0))).max(1.0)),
        El::R(B_WP, B_TB, (TONE_POT * tone.clamp(0.0, 1.0)).max(1.0)),
        El::C(B_TB, 0, C15),
        El::R(B_WP, B_LW, LEVEL_POT * (1.0 - ratio)),
        El::R(B_LW, 0, LEVEL_POT * ratio),
        El::C(B_LW, B_X, C16),
        El::R(B_X, 0, R19),
    ]
}

// Block 3: the TL071 with the bass boost, the output
const C_IN: usize = 1;
const C_N: usize = 2;
const C_PP: usize = 3;
const C_E: usize = 4;
const C_B: usize = 5;
const C_P: usize = 6;
const C_O: usize = 7;
const C_OUT: usize = 8;

fn last_elements() -> [El; 13] {
    [
        El::G { to: C_P, from: 0, cp: C_IN, cn: C_N, gm: OPAMP_GM },
        El::R(C_P, 0, OPAMP_RP),
        El::C(C_P, 0, OPAMP_CP),
        El::G { to: C_O, from: 0, cp: C_P, cn: C_O, gm: OPAMP_FOLLOW },
        El::R(C_N, C_O, R20),
        El::C(C_N, C_O, C17),
        El::C(C_N, C_PP, C18),
        El::R(C_PP, C_E, R23),
        El::R(C_E, 0, R22),
        El::C(C_PP, C_B, C19),
        El::R(C_B, 0, R21),
        El::C(C_O, C_OUT, C20),
        El::R(C_OUT, 0, R24),
    ]
}

/// A BD-2, one channel
#[derive(Debug)]
pub struct Bd2 {
    first: Stage,
    second: Stage,
    last: Nodal,
    /// The gyrator transistor's base-emitter voltage
    q7: f64,
    /// The gyrator transistor's emitter and base currents at rest
    q7_rest: (f64, f64),
    /// Its currents' deviations from rest at that voltage, and their slopes
    q7_cur: [f64; 2],
    q7_di: [f64; 2],
    /// The gyrator transistor's equation as a scalar one. Its currents are linear in e = e^(v / VT) (ie = IS (e - 1)
    /// (early + 1 / BF), ib = IS (e - 1) / BF), so that the base-emitter voltage's equation, v = Q7_REST + (the network's
    /// voltages with no currents) + M (e - e_rest), is `v - M e = K`, K the one number of the sample: the table is the
    /// explicit inverse K(v), the voltage by lookup
    q7_table: Option<Curve>,
    q7_m: f64,
    q7_e_rest: f64,
    q7_hint: usize,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// The oversampling factor: 2, or 1 (no half-band filters) in the low latency mode
    os: usize,
    engaged: f32,
    step: f32,
    settings: Bd2Settings,
    /// The experimental fitted amplifiers instead of Newton's method (`new_fitted`)
    fitted: bool,
    /// The last sample's inner voltages, for the tests: the first amplifier's output, the clipper's node, the second's
    /// output (deviations from the bias, volts), at the oversampled rate
    pub taps: [f64; 3],
}

impl Bd2 {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        Self::with_mode(sample_rate, false, OVERSAMPLING)
    }

    /// The low latency mode: the fitted model (see [`Bd2::new_fitted`]) at @p os times the rate (1 or 2; the plugin
    /// plays [`LOW_LATENCY_OVERSAMPLING`]). Allocates like [`Bd2::new`]
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        if low_latency { Self::with_mode(sample_rate, true, LOW_LATENCY_OVERSAMPLING) } else { Self::new(sample_rate) }
    }

    /// The model (exact, or the fitted one) at @p os times the rate (1 or 2)
    pub fn with_mode(sample_rate: f64, fitted: bool, os: usize) -> Self {
        let os = os.clamp(1, OVERSAMPLING);
        let rate = sample_rate * os as f64;
        let mut last = Nodal::new(rate, 9, C_IN);
        last.set(&last_elements(), [C_E, C_B, 0]);
        let mut b = Self {
            first: Stage::new(Nodal::new(rate, 13, A_IN), A_D, A_O, A_T),
            second: Stage::new(Nodal::new(rate, 13, B_IN), B_D, B_O, 0),
            last,
            q7: Q7_REST,
            q7_rest: (q7(Q7_REST).0[0], q7(Q7_REST).0[1]),
            q7_cur: [0.0; 2],
            q7_di: q7(Q7_REST).1,
            q7_table: None,
            q7_m: 0.0,
            q7_e_rest: 0.0,
            q7_hint: 0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            os,
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: Bd2Settings { gain: -1.0, tone: -1.0, level: -1.0, engaged: true },
            fitted: false,
            taps: [0.0; 3],
        };
        b.set(&Bd2Settings::default());
        b.prepare_q7();
        if fitted {
            b.fit_on();
        }
        b
    }

    /// The delay (host samples, at low frequencies) of the half-band filters of the oversampling: none at 1x
    pub fn latency(&self) -> u32 {
        if self.os == 1 { 0 } else { crate::oversampling::round_trip_latency(1) }
    }

    fn fit_on(&mut self) {
        self.first.fit = Some(Fit::new(&bd2_fit::CURVE_A, true));
        self.second.fit = Some(Fit::new(&bd2_fit::CURVE_B, false));
        self.fitted = true;
        self.first.build_fit();
        self.second.build_fit();
    }

    /// The EXPERIMENTAL fitted model (`bd2_fit.rs`: the PNPs' measured static curves, tabulated scalar loops, no Newton
    /// iteration): not the plugin's; see the study in `docs/analogicos.md`. Allocates like [`Bd2::new`]
    pub fn new_fitted(sample_rate: f64) -> Self {
        Self::with_mode(sample_rate, true, OVERSAMPLING)
    }

    /// Whether the fitted tables are usable at the current knobs (the loop's inverse is monotone)
    pub fn fit_ok(&self) -> bool {
        !self.fitted || (self.first.fit.as_ref().is_some_and(|f| f.ok) && self.second.fit.as_ref().is_some_and(|f| f.ok))
    }

    /// The gyrator's table (its network is fixed: once)
    fn prepare_q7(&mut self) {
        let z = &self.last.z;
        let m = (z[0][C_B] - z[0][C_E]) * Q7_IS * (Q7_EARLY + 1.0 / Q7_BF) - (z[1][C_B] - z[1][C_E]) * Q7_IS / Q7_BF;
        let e_rest = fexp((Q7_REST * INV_VT).min(80.0));
        self.q7_m = m;
        self.q7_e_rest = e_rest;
        self.q7_table = None;
        // a table of K(v) = v - M e exists where it is monotone: M under zero (the transistor's own feedback is
        // negative), over the voltages the transistor can reach
        if m < -1e-30 {
            self.q7_table = Some(Curve::new(Q7_REST - 0.06, Q7_REST + 0.06, 600, |v| {
                let e = crate::math::exp(v * INV_VT);
                (v - m * e, 1.0 - m * e * INV_VT)
            }));
        }
    }

    /// The knobs (call at block rate: a pot's change solves small matrices)
    pub fn set(&mut self, s: &Bd2Settings) {
        let moved = s.gain != self.settings.gain || s.tone != self.settings.tone || s.level != self.settings.level;
        if s.gain != self.settings.gain {
            self.first.net.set(&first_elements(s.gain), [A_D, A_O, A_T]);
        }
        if s.gain != self.settings.gain || s.tone != self.settings.tone || s.level != self.settings.level {
            self.second.net.set(&second_elements(s.gain, s.tone, s.level), [B_D, B_O, 0]);
        }
        self.settings = *s;
        if self.fitted && moved {
            self.first.build_fit();
            self.second.build_fit();
        }
    }

    pub fn reset(&mut self) {
        self.first.reset();
        self.second.reset();
        self.last.reset();
        self.q7 = Q7_REST;
        self.q7_cur = [0.0; 2];
        self.q7_di = q7(Q7_REST).1;
        self.up.reset();
        self.down.reset();
    }

    /// The last stage at this sample: the op-amp's network with the gyrator's transistor (by the table of its scalar
    /// equation, or beyond the table by Newton's method on its base-emitter voltage), the states advanced; the output's
    /// voltage
    #[inline]
    fn last_stage(&mut self, x: f64) -> f64 {
        let base = self.last.base(x);
        // by the table: K, then the voltage, then the currents from the equation's own M (e - e_rest) = v - Q7_REST - dbase
        if let Some(table) = &self.q7_table {
            let dbase = base[C_B] - base[C_E];
            if let Some(v) = table.eval(Q7_REST + dbase - self.q7_m * self.q7_e_rest, &mut self.q7_hint) {
                let ed = (v - Q7_REST - dbase) / self.q7_m;
                let cur = [Q7_IS * (Q7_EARLY + 1.0 / Q7_BF) * ed, Q7_IS / Q7_BF * ed];
                let d = Q7_IS * (self.q7_e_rest + ed) * INV_VT;
                self.q7 = v;
                self.q7_cur = cur;
                self.q7_di = [d * Q7_EARLY + d / Q7_BF, d / Q7_BF];
                let cs = [cur[0], -cur[1], 0.0];
                self.last.advance(&base, cs);
                return self.last.node(&base, cs, C_OUT);
            }
        }
        let z = &self.last.z;
        let (ie_q, ib_q) = self.q7_rest;
        // the base-emitter voltage's mismatch for the transistor's currents (injected into the emitter, out of the base)
        // and its slope, for the currents (deviations from their rest) and their slopes at @p v
        let assemble = |v: f64, cur: [f64; 2], di: [f64; 2]| {
            let (ie, ib) = (cur[0], cur[1]);
            let vbe = Q7_REST + (base[C_B] + z[0][C_B] * ie - z[1][C_B] * ib) - (base[C_E] + z[0][C_E] * ie - z[1][C_E] * ib);
            let slope = (z[0][C_B] - z[0][C_E]) * di[0] - (z[1][C_B] - z[1][C_E]) * di[1];
            (v - vbe, 1.0 - slope)
        };
        let junction = |v: f64| {
            let (i, di) = q7(v);
            ([i[0] - ie_q, i[1] - ib_q], di)
        };
        // from last sample's point with its currents: the first step costs no exponential
        let mut v = self.q7;
        let (mut cur, mut di) = (self.q7_cur, self.q7_di);
        let (mut f, mut j) = assemble(v, cur, di);
        let mut exact = false;
        for _ in 0..40 {
            let step = (f / j).clamp(-0.1, 0.1);
            if exact && step.abs() < SETTLED_Q7 {
                // (see the amplifiers' stages: a small step from currents found by the exponential ends it)
                v -= step;
                cur = [cur[0] - di[0] * step, cur[1] - di[1] * step];
                break;
            }
            let mut next = v - step;
            let mut at = junction(next);
            let mut r = assemble(next, at.0, at.1);
            let mut k = 0;
            let mut scale = 1.0;
            while r.0.abs() > f.abs() && k < 8 {
                scale *= 0.5;
                next = v - step * scale;
                at = junction(next);
                r = assemble(next, at.0, at.1);
                k += 1;
            }
            v = next;
            (cur, di) = at;
            (f, j) = r;
            exact = true;
        }
        self.q7 = v;
        self.q7_cur = cur;
        self.q7_di = di;
        let (ie, ib) = (cur[0], cur[1]);
        let cs = [ie, -ib, 0.0];
        self.last.advance(&base, cs);
        self.last.node(&base, cs, C_OUT)
    }

    /// One sample of the pedal, in place (a sample of 1 is [`VOLTS_PER_UNIT`] volts)
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let dry = *x;
        let target = if self.settings.engaged { 1.0 } else { 0.0 };
        self.engaged += (target - self.engaged).clamp(-self.step, self.step);
        let mut buffer = [0.0f32; 8];
        if self.os == 1 {
            buffer[0] = *x;
        } else {
            self.up.process(&mut buffer, *x);
        }
        for sample in buffer.iter_mut().take(self.os) {
            let (a, ac, b, bc);
            if self.fitted {
                (a, ac) = self.first.run_fit(f64::from(*sample) * VOLTS_PER_UNIT);
                (b, bc) = self.second.run_fit(self.first.net.node(&a, ac, A_G2));
            } else {
                (a, ac) = self.first.run(f64::from(*sample) * VOLTS_PER_UNIT);
                (b, bc) = self.second.run(self.first.net.node(&a, ac, A_G2));
            }
            self.taps = [
                self.first.net.node(&a, ac, A_O),
                self.first.net.node(&a, ac, A_T),
                self.second.net.node(&b, bc, B_O),
            ];
            let out = clip(self.last_stage(self.second.net.node(&b, bc, B_X)), SWING, 8.0);
            *sample = (out / VOLTS_PER_UNIT) as f32;
        }
        let wet = if self.os == 1 { buffer[0] } else { self.down.process(&mut buffer) };
        *x = dry + (wet - dry) * self.engaged;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gyrator's table against Newton's method on its base-emitter voltage, sample by sample
    #[test]
    fn gyrator_table_matches_newton() {
        for (amp, freq) in [(0.01, 1000.0), (0.3, 60.0), (1.0, 1000.0), (1.0, 8000.0), (3.0, 200.0)] {
            let mut a = Bd2::new(48000.0);
            let mut b = Bd2::new(48000.0);
            b.q7_table = None;
            let (mut worst, mut peak) = (0.0f64, 0.0f64);
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for n in 0..48000 {
                let v = (amp * crate::math::sin(2.0 * std::f64::consts::PI * freq * n as f64 / 48000.0)) as f32;
                let (mut x, mut y) = (v, v);
                a.process(&mut x);
                b.process(&mut y);
                worst = worst.max(f64::from((x - y).abs()));
                peak = peak.max(f64::from(y.abs()));
                lo = lo.min(a.q7);
                hi = hi.max(a.q7);
            }
            assert!(worst < 1e-6 * peak.max(1e-3), "amp {amp} {freq} Hz: worst difference {worst:e} of {peak}, v from {lo} to {hi}");
        }
    }
}
