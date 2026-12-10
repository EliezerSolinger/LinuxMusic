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

use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
const OVERSAMPLING: usize = 2;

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

    /// The states after a sample whose node voltages were @p v
    #[inline]
    fn advance(&mut self, v: &[f64; MAX_NODES]) {
        for e in 0..self.states {
            let (p, q, g) = self.caps[e];
            self.s[e] = 2.0 * g * (v[p] - v[q]) - self.s[e];
        }
    }
}

/// The PNP's base current and collector current (A, into the nodes) for the emitter-base voltage @p v1 and the
/// collector-base voltage @p v2, and their slopes by them (the Ebers-Moll model with the Early effect, as the circuit
/// engine's): ([ib, ic], [[dib/dv1, dib/dv2], [dic/dv1, dic/dv2]])
#[inline]
fn pnp(v1: f64, v2: f64) -> ([f64; 2], [[f64; 2]; 2]) {
    let e1 = crate::math::exp((v1 / VT).min(80.0));
    let e2 = crate::math::exp((v2 / VT).min(80.0));
    let early = 1.0 - v2 / PNP_VAF;
    let transport = PNP_IS * (e1 - e2);
    let ibe = PNP_IS / PNP_BF * (e1 - 1.0);
    let ibc = PNP_IS / PNP_BR * (e2 - 1.0);
    let (d1, d2) = (e1 / VT, e2 / VT);
    (
        [ibe + ibc, transport * early - ibc],
        [
            [PNP_IS / PNP_BF * d1, PNP_IS / PNP_BR * d2],
            [PNP_IS * d1 * early, -PNP_IS * d2 * early - transport / PNP_VAF - PNP_IS / PNP_BR * d2],
        ],
    )
}

/// The gyrator transistor's emitter current and base current (A) at the base-emitter voltage @p v, and their slope
#[inline]
fn q7(v: f64) -> ([f64; 2], [f64; 2]) {
    let e = crate::math::exp((v / VT).min(80.0));
    let ic = Q7_IS * (e - 1.0) * Q7_EARLY;
    let ib = Q7_IS / Q7_BF * (e - 1.0);
    let d = Q7_IS * e / VT;
    ([ic + ib, ib], [d * Q7_EARLY + d / Q7_BF, d / Q7_BF])
}

/// A soft clip: x / (1 + |x / v|^n)^(1/n)
#[inline]
fn clip(x: f64, v: f64, n: f64) -> f64 {
    x * crate::math::exp(-crate::math::log(1.0 + crate::math::pow((x / v).abs(), n)) / n)
}

/// A pair of silicon diodes each way across a node: current and conductance at @p v
#[inline]
fn diodes(v: f64) -> (f64, f64) {
    let a = 2.0 * DIODE_NVT;
    let e = crate::math::exp((v / a).clamp(-40.0, 40.0));
    let em = 1.0 / e;
    (DIODE_IS * (e - em), DIODE_IS / a * (e + em))
}

/// Solves the 3 by 3 system @p j x = @p r (Gaussian elimination with pivoting)
#[inline]
fn solve3(mut j: [[f64; 3]; 3], mut r: [f64; 3]) -> [f64; 3] {
    for c in 0..3 {
        let p = (c..3).max_by(|&a, &b| j[a][c].abs().total_cmp(&j[b][c].abs())).unwrap_or(c);
        j.swap(p, c);
        r.swap(p, c);
        let d = if j[c][c].abs() < 1e-300 { 1e-300 } else { j[c][c] };
        for k in c + 1..3 {
            let f = j[k][c] / d;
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
        x[c] = s / if j[c][c].abs() < 1e-300 { 1e-300 } else { j[c][c] };
    }
    x
}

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
}

impl Stage {
    fn new(net: Nodal, d: usize, o: usize, t: usize) -> Self {
        let rest = [VCC - V_BASE, V_OUT - V_BASE, 0.0];
        let (rest_i, _) = pnp(rest[0], rest[1]);
        Self { net, d, o, t, rest, rest_i, x: rest }
    }

    fn reset(&mut self) {
        self.net.reset();
        self.x = self.rest;
    }

    /// Solved for the unknowns at this sample, the node voltages after (the states advance)
    #[inline]
    fn run(&mut self, u: f64) -> [f64; MAX_NODES] {
        let base = self.net.base(u);
        let (d, o, t) = (self.d, self.o, self.t);
        let diode = t != 0;
        let z = &self.net.z;
        let rest = self.rest;
        // the currents' deviations for the unknowns, and the nodes' volts for the currents (a into the base node, c into
        // the collector, the diodes' current out of theirs)
        let eval = |x: [f64; 3]| -> ([f64; 3], [[f64; 3]; 3]) {
            let (i, di) = pnp(x[0], x[1]);
            let (id, g) = if diode { diodes(x[2]) } else { (0.0, 0.0) };
            let (a, c) = (i[0] - self.rest_i[0], i[1] - self.rest_i[1]);
            let volts = |n: usize| base[n] + z[0][n] * a + z[1][n] * c - z[2][n] * id;
            // each current's slope by each unknown
            let slope = [[di[0][0], di[0][1], 0.0], [di[1][0], di[1][1], 0.0], [0.0, 0.0, g]];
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
            (f, j)
        };
        let norm = |r: [f64; 3]| r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        let mut x = self.x;
        let (mut f, mut j) = eval(x);
        for _ in 0..60 {
            let n0 = norm(f);
            if n0 < 1e-24 {
                break;
            }
            let mut dx = solve3(j, f);
            // (a junction's step is limited as a simulator does: no more than a few thermal voltages at a time)
            let big = dx.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            if big > 0.12 {
                for v in &mut dx {
                    *v *= 0.12 / big;
                }
            }
            let mut step = 1.0;
            let mut next = x;
            let mut at = (f, j);
            for _ in 0..8 {
                next = [x[0] - step * dx[0], x[1] - step * dx[1], x[2] - step * dx[2]];
                at = eval(next);
                if norm(at.0) < n0 {
                    break;
                }
                step *= 0.5;
            }
            let delta = (next[0] - x[0]).abs() + (next[1] - x[1]).abs() + (next[2] - x[2]).abs();
            x = next;
            (f, j) = at;
            if delta < 1e-10 {
                break;
            }
        }
        self.x = x;
        let (i, _) = pnp(x[0], x[1]);
        let id = if diode { diodes(x[2]).0 } else { 0.0 };
        let (a, c) = (i[0] - self.rest_i[0], i[1] - self.rest_i[1]);
        let mut v = base;
        for (n, y) in v.iter_mut().enumerate().take(self.net.nodes) {
            *y += z[0][n] * a + z[1][n] * c - z[2][n] * id;
        }
        self.net.advance(&v);
        v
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
    up: Upsampler<1>,
    down: Downsampler<1>,
    engaged: f32,
    step: f32,
    settings: Bd2Settings,
    /// The last sample's inner voltages, for the tests: the first amplifier's output, the clipper's node, the second's
    /// output (deviations from the bias, volts), at the oversampled rate
    pub taps: [f64; 3],
}

impl Bd2 {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let mut last = Nodal::new(rate, 9, C_IN);
        last.set(&last_elements(), [C_E, C_B, 0]);
        let mut b = Self {
            first: Stage::new(Nodal::new(rate, 13, A_IN), A_D, A_O, A_T),
            second: Stage::new(Nodal::new(rate, 13, B_IN), B_D, B_O, 0),
            last,
            q7: Q7_REST,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: Bd2Settings { gain: -1.0, tone: -1.0, level: -1.0, engaged: true },
            taps: [0.0; 3],
        };
        b.set(&Bd2Settings::default());
        b
    }

    /// The knobs (call at block rate: a pot's change solves small matrices)
    pub fn set(&mut self, s: &Bd2Settings) {
        if s.gain != self.settings.gain {
            self.first.net.set(&first_elements(s.gain), [A_D, A_O, A_T]);
        }
        if s.gain != self.settings.gain || s.tone != self.settings.tone || s.level != self.settings.level {
            self.second.net.set(&second_elements(s.gain, s.tone, s.level), [B_D, B_O, 0]);
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.first.reset();
        self.second.reset();
        self.last.reset();
        self.q7 = Q7_REST;
        self.up.reset();
        self.down.reset();
    }

    /// The last stage at this sample: the op-amp's network with the gyrator's transistor (Newton's method on its
    /// base-emitter voltage), the states advanced; every node's voltage
    #[inline]
    fn last_stage(&mut self, x: f64) -> [f64; MAX_NODES] {
        let base = self.last.base(x);
        let z = &self.last.z;
        let (ie_q, ib_q) = (q7(Q7_REST).0[0], q7(Q7_REST).0[1]);
        // the base-emitter voltage's mismatch for the transistor's currents (injected into the emitter, out of the base)
        let eval = |v: f64| {
            let (i, di) = q7(v);
            let (ie, ib) = (i[0] - ie_q, i[1] - ib_q);
            let vbe = Q7_REST + (base[C_B] + z[0][C_B] * ie - z[1][C_B] * ib) - (base[C_E] + z[0][C_E] * ie - z[1][C_E] * ib);
            let slope = (z[0][C_B] - z[0][C_E]) * di[0] - (z[1][C_B] - z[1][C_E]) * di[1];
            (v - vbe, 1.0 - slope)
        };
        let mut v = self.q7;
        let (mut f, mut j) = eval(v);
        for _ in 0..40 {
            let step = (f / j).clamp(-0.1, 0.1);
            let mut next = v - step;
            let mut at = eval(next);
            let mut k = 0;
            let mut scale = 1.0;
            while at.0.abs() > f.abs() && k < 8 {
                scale *= 0.5;
                next = v - step * scale;
                at = eval(next);
                k += 1;
            }
            let moved = (next - v).abs();
            v = next;
            (f, j) = at;
            if moved < 1e-12 {
                break;
            }
        }
        self.q7 = v;
        let (i, _) = q7(v);
        let (ie, ib) = (i[0] - ie_q, i[1] - ib_q);
        let mut all = base;
        for (n, y) in all.iter_mut().enumerate().take(self.last.nodes) {
            *y += z[0][n] * ie - z[1][n] * ib;
        }
        self.last.advance(&all);
        all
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
            let a = self.first.run(f64::from(*sample) * VOLTS_PER_UNIT);
            let b = self.second.run(a[A_G2]);
            self.taps = [a[A_O], a[A_T], b[B_O]];
            let c = self.last_stage(b[B_X]);
            let out = clip(c[C_OUT], SWING, 8.0);
            *sample = (out / VOLTS_PER_UNIT) as f32;
        }
        let wet = self.down.process(&mut buffer);
        *x = dry + (wet - dry) * self.engaged;
    }
}
