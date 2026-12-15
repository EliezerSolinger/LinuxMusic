//! The Neve 1073 and 1084 channel amplifiers: input transformer, mic/line amplifier with its 5 dB gain steps, the
//! equalizer (HF and LF shelves, the mid peak), the passive high-pass filter (1084: and a low-pass), the class A output
//! amplifier and the output transformer.
//!
//! [`Neve`], what plays: equations. The equalizer and the filter are the circuit's own networks (`spice/neve1073-eq.cir`,
//! from the "Nyan 1073 EQ" clone schematic with the original's inductors) solved for the parts' values at the controls'
//! settings (an ideal inverting amplifier is a virtual ground in the nodal equations: [`AmpNet`]), at four times the
//! rate. The transformers are saturating cores (the circuit engine's core law: magnetizing current phi / L (1 + (phi /
//! PHIS)^2)) behind the winding resistance; the amplifiers soft clip. None of the transistor stages' schematics is
//! published as text (the BA283 and BA284 boards' layouts are), so their numbers are fitted to the manual's: gain steps,
//! +26 dBu maximum, 0.07 % at +20 dBu, 3 dB down at 40 kHz, noise.
//!
//! [`Neve1073EqCircuit`], the reference: the equalizer and the filter on the circuit engine. Not for the audio thread.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, pow, sin};
use crate::oversampling::{Downsampler, Upsampler};

use super::noise::{Noise, SALT, white_sigma};

pub const EQ_NETLIST: &str = include_str!("../../spice/neve1073-eq.cir");
pub const TRANSFORMER_NETLIST: &str = include_str!("../../spice/neve1073-transformer.cir");

/// The two models: one engine, two parameter sets (the 1084's switch points)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    N1073,
    N1084,
}

/// Mic gain steps, dB (5 dB steps: 20 to 80)
pub const MIC_GAINS: usize = 13;
/// Line gain steps, dB (5 dB steps: -10 to +20)
pub const LINE_GAINS: usize = 7;

pub const LOW_FREQUENCIES: [f64; 4] = [35.0, 60.0, 110.0, 220.0];
pub const MID_FREQUENCIES: [f64; 6] = [360.0, 700.0, 1600.0, 3200.0, 4800.0, 7200.0];
/// The 1073's high-pass steps; the 1084's are [`HIGH_PASS_1084`]
pub const HIGH_PASS_1073: [f64; 4] = [50.0, 80.0, 160.0, 300.0];
pub const HIGH_PASS_1084: [f64; 4] = [45.0, 70.0, 160.0, 360.0];
pub const HIGH_FREQUENCIES_1084: [f64; 3] = [10000.0, 12000.0, 16000.0];
pub const LOW_PASS_1084: [f64; 5] = [18000.0, 14000.0, 10000.0, 8000.0, 6000.0];

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NeveSettings {
    /// The line input (the mic input otherwise)
    pub line: bool,
    /// Indices: mic 0..13 is +20 to +80 dB; line 0..7 is -10 to +20 dB
    pub mic_gain: usize,
    pub line_gain: usize,
    /// The mic input's impedance: 1200 ohms (300 otherwise)
    pub impedance_1200: bool,
    /// The equalizer in (EQL)
    pub eq_in: bool,
    /// Shelves and peak, dB (HF and LF at most 16, mid 18 or, on the 1084's switch, 12)
    pub high: f64,
    pub mid: f64,
    pub low: f64,
    pub low_frequency: usize,
    pub mid_frequency: usize,
    /// 1084: indices of [`HIGH_FREQUENCIES_1084`] (the 1073's is fixed at 12 kHz)
    pub high_frequency: usize,
    /// 1084: the mid peak's range is 12 dB (18 otherwise) and its Q high
    pub mid_range_12: bool,
    pub mid_high_q: bool,
    /// 0 off, 1..4 the steps of [`HIGH_PASS_1073`] / [`HIGH_PASS_1084`]
    pub high_pass: usize,
    /// 1084: 0 off, 1..5 the steps of [`LOW_PASS_1084`]
    pub low_pass: usize,
    /// 180 degrees at the output
    pub phase: bool,
    /// Output level control, dB (0 is unity)
    pub output: f64,
}

impl Default for NeveSettings {
    fn default() -> Self {
        Self {
            line: true,
            mic_gain: 4,
            line_gain: 2,
            impedance_1200: true,
            eq_in: true,
            high: 0.0,
            mid: 0.0,
            low: 0.0,
            low_frequency: 0,
            mid_frequency: 0,
            high_frequency: 1,
            mid_range_12: false,
            mid_high_q: false,
            high_pass: 0,
            low_pass: 0,
            phase: false,
            output: 0.0,
        }
    }
}

impl NeveSettings {
    /// The selected gain, dB
    pub fn gain_db(&self) -> f64 {
        if self.line {
            -10.0 + 5.0 * self.line_gain.min(LINE_GAINS - 1) as f64
        } else {
            20.0 + 5.0 * self.mic_gain.min(MIC_GAINS - 1) as f64
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The equalizer's nets: the schematic's parts and values

/// The EQ's HF and LF shelves: parts as `spice/neve1073-eq.cir`
const LF_CAPS: [f64; 4] = [200e-9, 100e-9, 47e-9, 15e-9];
const MID_CAPS: [f64; 6] = [100e-9, 47e-9, 22e-9, 12.2e-9, 4.7e-9, 2.42e-9];
/// The mid tank's inductor per frequency: henries, winding ohms
const MID_COILS: [(f64, f64); 6] = [(2.0, 85.0), (1.1, 59.0), (0.45, 35.0), (0.2, 32.0), (0.2, 32.0), (0.2, 32.0)];
/// The filter: capacitor, henries, winding ohms
const HPF: [(f64, f64, f64); 4] =
    [(1e-6, 10.0, 1000.0), (470e-9, 7.0, 800.0), (220e-9, 3.0, 490.0), (122e-9, 1.3, 310.0)];
/// The clone's filter's nominal frequencies, which the 1084's are scaled from (capacitors and inductors both by f / f1084)
const HPF_CLONE: [f64; 4] = [50.0, 80.0, 150.0, 300.0];

const MADE: f64 = 0.1;
const OPEN: f64 = 1e8;
const END: f64 = 1.0;
const R_HF_POT: f64 = 10e3;
const R_LF_POT: f64 = 50e3;
const R_MID_POT: f64 = 10e3;
const R13: f64 = 2.7e3;
const HF_REF: f64 = 12000.0;

/// How far the pots' travel goes (0..1) for the panel's dB at the ends: the clone's pots run to the ends of the wiper
/// and give more than the manual's +-16 / +-18 dB (the circuit: LF 18.4 dB at the shelf, HF 17.2 at 12 kHz, mid 19.4
/// at the peak). The panel's marks are the manual's: the travel is set so that the markings at the ends are what the
/// circuit gives there. HF per 12 kHz at the 1073's (the 1084's: scaled with its capacitors, so the same)
const HF_REACH: f64 = 0.96;
/// (the mid's, closed form: see [`mid_reach`])
fn lf_reach(label: f64) -> f64 {
    // DC gain of the LF section at the wiper's position x (from the input's end): (R4 + (1 - x) Rp) / (R3 + x Rp)
    let (r3, rp) = (6.8e3, R_LF_POT);
    let rho = pow(10.0, label / 20.0);
    let x = (r3 + rp - r3 * rho) / (rp * (1.0 + rho));
    1.0 - 2.0 * x
}

/// The mid peak's gain at the tank's resonance with the wiper at @p x from the input's end (0 is full boost), the tank's
/// series resistance @p rz (R13 and the winding): closed form of stage B at resonance
fn mid_peak(x: f64, rz: f64) -> f64 {
    let (a, b) = (R_MID_POT * x.max(1e-9), R_MID_POT * (1.0 - x).max(1e-9));
    let g = 1.0 / (rz + a * b / (a + b));
    let (ci, co) = (b / (a + b), a / (a + b));
    let (r10, r12) = (6.8e3, 8.2e3);
    // node m: Vm (2 / r10 + 1 / r12) = (Vi + Vo) / r10; the virtual ground p: Vm / r12 + g (ci Vi + co Vo) = 0
    let m = 1.0 / (2.0 / r10 + 1.0 / r12) / r10 / r12;
    -(m + g * ci) / (m + g * co)
}

/// The travel for @p label dB at the mid peak's top, the tank's series resistance @p rz: bisection on [`mid_peak`]
fn mid_reach(label: f64, rz: f64) -> f64 {
    let target = pow(10.0, label / 20.0);
    let (mut lo, mut hi) = (0.0, 0.5);
    // x from 0.5 (flat) to 0 (full boost): gain rises as x falls
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if mid_peak(mid, rz).abs() > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    1.0 - 2.0 * (0.5 * (lo + hi))
}

// ---------------------------------------------------------------------------------------------------------------
// A passive network with ideal inverting amplifiers, run as a filter

pub const MAX_NODES: usize = 16;
pub const MAX_PARTS: usize = 24;
pub const MAX_STATES: usize = 8;
const GMIN: f64 = 1e-12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    R(f64),
    C(f64),
    L(f64),
}

#[derive(Clone, Copy, Debug)]
struct Branch {
    a: usize,
    b: usize,
    part: Part,
}

/// Resistors, capacitors and inductors between nodes (0 the ground), driven by an ideal source at one node, with ideal
/// op-amps (a nullor: the inverting node is held at the non-inverting input's ground, the output gives what that takes)
#[derive(Clone, Debug)]
pub struct AmpNet {
    branches: [Branch; MAX_PARTS],
    count: usize,
    nodes: usize,
    input: usize,
    output: usize,
    /// (inverting node, output node)
    amps: [(usize, usize); 2],
    amp_count: usize,
}

impl AmpNet {
    pub fn new(nodes: usize, input: usize, output: usize) -> Self {
        assert!(nodes <= MAX_NODES);
        Self {
            branches: [Branch { a: 0, b: 0, part: Part::R(1.0) }; MAX_PARTS],
            count: 0,
            nodes,
            input,
            output,
            amps: [(0, 0); 2],
            amp_count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.amp_count = 0;
    }

    pub fn add(&mut self, a: usize, b: usize, part: Part) {
        assert!(self.count < MAX_PARTS, "more than {MAX_PARTS} parts");
        self.branches[self.count] = Branch { a, b, part };
        self.count += 1;
    }

    /// An ideal inverting amplifier (non-inverting input grounded) from node @p inverting to node @p out
    pub fn amp(&mut self, inverting: usize, out: usize) {
        self.amps[self.amp_count] = (inverting, out);
        self.amp_count += 1;
    }

    fn is_inverting(&self, node: usize) -> bool {
        self.amps[..self.amp_count].iter().any(|a| a.0 == node)
    }

    fn out_of(&self, node: usize) -> Option<usize> {
        self.amps[..self.amp_count].iter().find(|a| a.1 == node).map(|a| a.0)
    }

    /// The unknowns' slots (every node but ground, the input and the inverting nodes), their number, and each node's
    /// equation's slot (an output node's is its amplifier's inverting node's)
    fn slots(&self) -> ([usize; MAX_NODES], [usize; MAX_NODES], usize) {
        let mut slot = [usize::MAX; MAX_NODES];
        let mut m = 0;
        for (i, s) in slot.iter_mut().enumerate().take(self.nodes).skip(1) {
            if i != self.input && !self.is_inverting(i) {
                *s = m;
                m += 1;
            }
        }
        let mut row = [usize::MAX; MAX_NODES];
        for i in 1..self.nodes {
            if i == self.input {
                continue;
            }
            if self.is_inverting(i) {
                // its row belongs to its output's slot
                if let Some(a) = self.amps[..self.amp_count].iter().find(|a| a.0 == i) {
                    row[i] = slot[a.1];
                }
            } else if self.out_of(i).is_none() {
                row[i] = slot[i];
            }
        }
        (slot, row, m)
    }
}

/// An [`AmpNet`]'s equations at a rate, as a small state-space filter (the trapezoid)
#[derive(Clone, Debug)]
pub struct AmpFilter {
    rate: f64,
    states: usize,
    parts: [(usize, usize, f64, bool); MAX_STATES],
    /// The history's update: s = ka s + kb v (a capacitor's -1 and 2 g, an inductor's 1 and -2 g)
    ka: [f64; MAX_STATES],
    kb: [f64; MAX_STATES],
    p: [f64; MAX_STATES],
    k: [[f64; MAX_STATES]; MAX_STATES],
    d: f64,
    r: [f64; MAX_STATES],
    s: [f64; MAX_STATES],
    shape: [(usize, usize, bool); MAX_STATES],
}

impl AmpFilter {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            states: 0,
            parts: [(0, 0, 0.0, false); MAX_STATES],
            ka: [0.0; MAX_STATES],
            kb: [0.0; MAX_STATES],
            p: [0.0; MAX_STATES],
            k: [[0.0; MAX_STATES]; MAX_STATES],
            d: 0.0,
            r: [0.0; MAX_STATES],
            s: [0.0; MAX_STATES],
            shape: [(0, 0, false); MAX_STATES],
        }
    }

    /// Solves the net for its present parts; the states stay where its shape is the same
    pub fn set(&mut self, net: &AmpNet) {
        let warp = 2.0 * self.rate;
        let (slot, row, m) = net.slots();
        let mut g = [[0.0f64; MAX_NODES]; MAX_NODES];
        let mut rhs = [[0.0f64; MAX_STATES + 1]; MAX_NODES];
        let mut states = 0;
        let mut shape = [(0usize, 0usize, false); MAX_STATES];
        for b in &net.branches[..net.count] {
            let (y, reactive) = match b.part {
                Part::R(ohms) => (1.0 / ohms, None),
                Part::C(farads) => (farads * warp, Some(false)),
                Part::L(henries) => (1.0 / (warp * henries), Some(true)),
            };
            for (p, q) in [(b.a, b.b), (b.b, b.a)] {
                if p == 0 || p == net.input || row[p] == usize::MAX {
                    continue;
                }
                let r = row[p];
                if slot[p] != usize::MAX {
                    g[r][slot[p]] += y;
                }
                if q == net.input {
                    rhs[r][0] += y;
                } else if q != 0 && slot[q] != usize::MAX {
                    g[r][slot[q]] -= y;
                }
            }
            if let Some(inductor) = reactive {
                assert!(states < MAX_STATES, "more than {MAX_STATES} reactive parts");
                self.parts[states] = (b.a, b.b, y, inductor);
                shape[states] = (b.a, b.b, inductor);
                if b.a != 0 && b.a != net.input && row[b.a] != usize::MAX {
                    rhs[row[b.a]][1 + states] += 1.0;
                }
                if b.b != 0 && b.b != net.input && row[b.b] != usize::MAX {
                    rhs[row[b.b]][1 + states] -= 1.0;
                }
                states += 1;
            }
        }
        for (i, r) in g.iter_mut().enumerate().take(m) {
            r[i] += GMIN;
        }
        let columns = 1 + states;
        for col in 0..m {
            let pivot = (col..m).max_by(|&x, &y| g[x][col].abs().total_cmp(&g[y][col].abs())).unwrap_or(col);
            g.swap(pivot, col);
            rhs.swap(pivot, col);
            let d = g[col][col];
            for r in 0..m {
                if r != col && g[r][col] != 0.0 {
                    let f = g[r][col] / d;
                    for c in col..m {
                        g[r][c] -= f * g[col][c];
                    }
                    for c in 0..columns {
                        rhs[r][c] -= f * rhs[col][c];
                    }
                }
            }
        }
        for r in 0..m {
            let d = g[r][r];
            for c in 0..columns {
                rhs[r][c] /= d;
            }
        }
        let voltage = |node: usize, c: usize| -> f64 {
            if node == 0 || slot[node] == usize::MAX && node != net.input {
                0.0
            } else if node == net.input {
                if c == 0 { 1.0 } else { 0.0 }
            } else {
                rhs[slot[node]][c]
            }
        };
        for e in 0..states {
            let (a, b, _, _) = self.parts[e];
            self.p[e] = voltage(a, 0) - voltage(b, 0);
            for f in 0..states {
                self.k[e][f] = voltage(a, 1 + f) - voltage(b, 1 + f);
            }
        }
        self.d = voltage(net.output, 0);
        for f in 0..states {
            self.r[f] = voltage(net.output, 1 + f);
        }
        if states != self.states || shape != self.shape {
            self.s = [0.0; MAX_STATES];
        }
        for e in 0..states {
            let (_, _, g, inductor) = self.parts[e];
            (self.ka[e], self.kb[e]) = if inductor { (1.0, -2.0 * g) } else { (-1.0, 2.0 * g) };
        }
        self.states = states;
        self.shape = shape;
    }

    pub fn reset(&mut self) {
        self.s = [0.0; MAX_STATES];
    }

    #[inline]
    pub fn process(&mut self, u: f64) -> f64 {
        let k = self.states;
        let mut v = [0.0f64; MAX_STATES];
        let mut y = self.d * u;
        for e in 0..k {
            let mut sum = self.p[e] * u;
            for f in 0..k {
                sum += self.k[e][f] * self.s[f];
            }
            v[e] = sum;
            y += self.r[e] * self.s[e];
        }
        for e in 0..k {
            self.s[e] = self.ka[e] * self.s[e] + self.kb[e] * v[e];
        }
        y
    }

    /// The filter's response at @p f (magnitude), its impulse response's over 0.5 s (for tests)
    /// [`process`](Self::process) with the loops' lengths fixed for the sizes the nets have (bit for bit the same)
    #[inline]
    pub fn process_sized(&mut self, u: f64) -> f64 {
        match self.states {
            1 => self.process_fixed::<1>(u),
            3 => self.process_fixed::<3>(u),
            7 => self.process_fixed::<7>(u),
            _ => self.process(u),
        }
    }

    #[inline]
    fn process_fixed<const K: usize>(&mut self, u: f64) -> f64 {
        debug_assert_eq!(self.states, K);
        let mut v = [0.0f64; K];
        let mut y = self.d * u;
        for e in 0..K {
            let mut sum = self.p[e] * u;
            for f in 0..K {
                sum += self.k[e][f] * self.s[f];
            }
            v[e] = sum;
            y += self.r[e] * self.s[e];
        }
        for e in 0..K {
            self.s[e] = self.ka[e] * self.s[e] + self.kb[e] * v[e];
        }
        y
    }

    pub fn magnitude(&self, f: f64) -> f64 {
        let mut copy = self.clone();
        copy.reset();
        let n = (0.5 * self.rate) as usize;
        let w = 2.0 * core::f64::consts::PI * f / self.rate;
        let (mut re, mut im) = (0.0, 0.0);
        for i in 0..n {
            let h = copy.process(if i == 0 { 1.0 } else { 0.0 });
            re += h * cos(w * i as f64);
            im -= h * sin(w * i as f64);
        }
        (re * re + im * im).sqrt()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The three nets

/// The scale of each group's reactive parts (the unit's own): shelves, mid, filter
pub type Parts = [f64; 3];

fn knob_to_wiper(position: f64, reach: f64) -> f64 {
    // position -1 (full cut) to +1 (full boost); the wiper's share from the input's end: 0.5 flat, 0 boost
    (0.5 - 0.5 * position.clamp(-1.0, 1.0) * reach).clamp(0.0, 1.0)
}

/// Stage A: HF and LF shelves. Nodes: 1 in, 2 a1, 3 hf3, 4 hw, 5 hf1, 6 a2, 7 out1, 8 n1, 9 lf1, 10 lw, 11 lf3, 12 bus
fn stage_a(model: Model, s: &NeveSettings, parts: Parts, n: &mut AmpNet) {
    n.clear();
    let scale = parts[0];
    let hf = match model {
        Model::N1073 => HF_REF,
        Model::N1084 => HIGH_FREQUENCIES_1084[s.high_frequency.min(2)],
    };
    let k = HF_REF / hf * scale;
    let hp = (s.high / 16.0).clamp(-1.0, 1.0);
    let hw = knob_to_wiper(hp, HF_REACH);
    let lp = (s.low / 16.0).clamp(-1.0, 1.0);
    let lw = knob_to_wiper(lp, lf_reach(16.0));
    n.add(1, 2, Part::R(620.0));
    n.add(2, 3, Part::C(22e-9 * k));
    n.add(3, 4, Part::R((R_HF_POT * hw).max(END)));
    n.add(4, 5, Part::R((R_HF_POT * (1.0 - hw)).max(END)));
    n.add(5, 6, Part::C(22e-9 * k));
    n.add(6, 7, Part::R(620.0));
    n.add(4, 8, Part::C(15e-9 * k));
    n.add(1, 9, Part::R(6.8e3));
    n.add(9, 10, Part::R((R_LF_POT * lw).max(END)));
    n.add(10, 11, Part::R((R_LF_POT * (1.0 - lw)).max(END)));
    n.add(11, 7, Part::R(6.8e3));
    n.add(10, 8, Part::R(12e3));
    n.add(10, 12, Part::C(10e-9 * scale));
    n.add(12, 0, Part::R(12e3));
    n.add(8, 7, Part::C(470e-12));
    let c = LF_CAPS[s.low_frequency.min(3)] * scale;
    n.add(9, 12, Part::C(c));
    n.add(11, 12, Part::C(c));
    n.amp(8, 7);
}

/// Stage B: the mid peak. Nodes: 1 in (out1), 2 m, 3 out2, 4 p, 5 t, 6 g, 7 r, 8 mw
fn stage_b(model: Model, s: &NeveSettings, parts: Parts, n: &mut AmpNet) {
    n.clear();
    let f = s.mid_frequency.min(5);
    let (l, dcr) = MID_COILS[f];
    let high_q = model == Model::N1084 && s.mid_high_q;
    let r13 = if high_q { R13 * HIGH_Q_SERIES } else { R13 };
    let label = if model == Model::N1084 && s.mid_range_12 { 12.0 } else { 18.0 };
    let reach = mid_reach(label, r13 + dcr);
    let position = (s.mid / label).clamp(-1.0, 1.0);
    let w = knob_to_wiper(position, reach);
    n.add(1, 2, Part::R(6.8e3));
    n.add(2, 3, Part::R(6.8e3));
    n.add(2, 4, Part::R(8.2e3));
    n.add(4, 3, Part::C(150e-12));
    n.add(4, 5, Part::R(r13));
    n.add(5, 6, Part::C(MID_CAPS[f] * parts[1]));
    n.add(6, 7, Part::L(l * parts[1]));
    n.add(7, 8, Part::R(dcr));
    n.add(1, 8, Part::R((R_MID_POT * w).max(END)));
    n.add(8, 3, Part::R((R_MID_POT * (1.0 - w)).max(END)));
    n.amp(4, 3);
}

/// The 1084's High Q: the tank's series resistance (R13) as a fraction. Not published: a deduction (a higher Q is a
/// lower series resistance; the pot's travel is set again so the peak's height stays the panel's)
const HIGH_Q_SERIES: f64 = 0.2;

/// The filter board and its termination. Nodes: 1 in (out2), 2 hin, 3 hout, 4 tk, 5 hr
fn stage_h(model: Model, s: &NeveSettings, parts: Parts, n: &mut AmpNet) {
    n.clear();
    n.add(1, 2, Part::R(1.2e3));
    n.add(3, 0, Part::R(5.1e3));
    if s.high_pass == 0 {
        n.add(2, 3, Part::C(22e-6));
    } else {
        let i = (s.high_pass - 1).min(3);
        let (c, l, r) = HPF[i];
        let k = match model {
            Model::N1073 => 1.0,
            Model::N1084 => HPF_CLONE[i] / HIGH_PASS_1084[i],
        };
        n.add(2, 4, Part::C(c * k * parts[2]));
        n.add(4, 3, Part::C(c * k * parts[2]));
        n.add(4, 5, Part::L(l * k * parts[2]));
        n.add(5, 0, Part::R(r));
    }
}

const NODES_A: usize = 13;
const NODES_B: usize = 9;
const NODES_H: usize = 6;

// ---------------------------------------------------------------------------------------------------------------
// The nonlinear parts

/// A transformer core behind its winding: the circuit engine's core law (magnetizing current phi / L + phi^3 / (PHIS^2 L))
/// with the source's resistance, one sample at a time. One Newton step from the last sample's voltage is the sample's
/// solution to within 1e-10 of a volt even deep in saturation: the equation is nearly linear in the voltage (the winding's
/// resistance times the step's duration over the inductance is 1e-4), so its curvature times the square of what the
/// voltage moves in one step has nothing left to say
#[derive(Clone, Copy, Debug)]
pub struct Core {
    flux: f64,
    last: f64,
    h: f64,
    inv_lm: f64,
    inv_phis2: f64,
    rs: f64,
}

impl Core {
    pub fn new(rate: f64, lm: f64, phis: f64, rs: f64) -> Self {
        Self { flux: 0.0, last: 0.0, h: 0.5 / rate, inv_lm: 1.0 / lm, inv_phis2: 1.0 / (phis * phis), rs }
    }

    pub fn reset(&mut self) {
        self.flux = 0.0;
        self.last = 0.0;
    }

    /// The winding's voltage (referred to its primary) from the source's @p vs
    #[inline]
    pub fn process(&mut self, vs: f64) -> f64 {
        let c = self.flux + self.h * self.last;
        let phi = c + self.h * self.last;
        let f2 = phi * phi * self.inv_phis2;
        let im = phi * self.inv_lm * (1.0 + f2);
        let dim = (1.0 + 3.0 * f2) * self.inv_lm;
        let y = self.last - (self.last - vs + self.rs * im) / (1.0 + self.rs * self.h * dim);
        self.flux = c + self.h * y;
        self.last = y;
        y
    }
}

/// x / (1 + (x / limit)^8)^(1/8), the two limits per sign (class A is asymmetric) given as their reciprocals: flat until
/// near the limit. Under (x / limit)^8 = 0.1 the binomial series (1 - t / 8 + 9 t^2 / 128, off by under 5e-5 of x there),
/// beyond it the roots
#[inline]
fn soft(x: f64, positive: f64, negative: f64) -> f64 {
    let u = x * if x >= 0.0 { positive } else { negative };
    let u2 = u * u;
    let u4 = u2 * u2;
    let t = u4 * u4;
    if t < 0.1 { x * (1.0 - t * (0.125 - 0.070_312_5 * t)) } else { x / (1.0 + t).sqrt().sqrt().sqrt() }
}

/// A second order low-pass (Butterworth), bilinear
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn low_pass(rate: f64, hz: f64, q: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    fn reset(&mut self) {
        self.z = [0.0; 2];
    }
}

/// A first order low-pass, bilinear
#[derive(Clone, Copy, Debug)]
struct OnePole {
    g: f64,
    z: f64,
}

impl OnePole {
    fn new(rate: f64, hz: f64) -> Self {
        let t = crate::math::tan(core::f64::consts::PI * hz.min(0.45 * rate) / rate);
        Self { g: t / (1.0 + t), z: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let v = (x - self.z) * self.g;
        let y = v + self.z;
        self.z = y + v;
        y
    }

    fn reset(&mut self) {
        self.z = 0.0;
    }
}

/// The chain's published numbers (and what they are fitted to)
mod fit {
    /// Mic input transformer: magnetizing inductance (H), saturation flux (V s), the winding's and the assumed mic's
    /// resistance (ohms)
    pub const MIC_LM: f64 = 10.0;
    pub const MIC_PHIS: f64 = 0.05;
    pub const MIC_DCR: f64 = 50.0;
    /// The mic's source impedance the input switch loads (a typical 200 ohm microphone)
    pub const MIC_SOURCE: f64 = 200.0;
    /// Line input transformer: bridging 10 k
    pub const LINE_LM: f64 = 20.0;
    pub const LINE_PHIS: f64 = 0.25;
    pub const LINE_RS: f64 = 600.0;
    /// Output transformer: the class A amplifier's output impedance and the winding's
    pub const OUT_LM: f64 = 5.0;
    pub const OUT_PHIS: f64 = 0.30;
    pub const OUT_RS: f64 = 75.0;
    /// The mic amplifier's output swing before it clips (volts, peak) and the output stage's: the output's maximum is
    /// over +26 dBu into 600 ohms; its two signs' limits differ a little (class A)
    pub const AMP_LIMIT: f64 = 40.0;
    pub const OUT_LIMIT_POS: f64 = 31.0;
    pub const OUT_LIMIT_NEG: f64 = 28.0;
    /// The equalizer's amplifiers
    pub const EQ_LIMIT: f64 = 40.0;
    pub const AMP_RECIPROCAL: f64 = 1.0 / AMP_LIMIT;
    pub const EQ_RECIPROCAL: f64 = 1.0 / EQ_LIMIT;
    /// 3 dB down at 40 kHz, flat to 20 kHz within 0.5 dB (a second order Butterworth)
    pub const BANDWIDTH: f64 = 40000.0;
    /// Equivalent input noise (dBu, 22 Hz to 22 kHz, 150 ohm source) and the line noise at the output
    pub const EIN: f64 = -125.0;
    pub const FLOOR: f64 = -83.0;
}

/// The input transformer's turns ratio as a gain (dB): the mic's step-up is in the gain steps, so the transformer
/// itself is unity here and only shapes the low end and the saturation
struct Channel {
    converters: Converters,
    a: (AmpNet, AmpFilter),
    b: (AmpNet, AmpFilter),
    h: (AmpNet, AmpFilter),
    mic: Core,
    line: Core,
    out: Core,
    low_pass: Option<(OnePole, Biquad)>,
    bandwidth: Biquad,
    noise: Noise,
}

/// The oversampling converters: 4 times (two half-band stages), or 2 times in the low latency mode (the first stage
/// alone: half the internal rate, half the work, one stage's delay less)
enum Converters {
    Four(Upsampler<2>, Downsampler<2>),
    Two(Upsampler<1>, Downsampler<1>),
}

impl Converters {
    fn new(sample_rate: f64, low_latency: bool) -> Self {
        if low_latency {
            Self::Two(Upsampler::new(sample_rate as f32), Downsampler::new(sample_rate as f32))
        } else {
            Self::Four(Upsampler::new(sample_rate as f32), Downsampler::new(sample_rate as f32))
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Four(u, d) => {
                u.reset();
                d.reset();
            }
            Self::Two(u, d) => {
                u.reset();
                d.reset();
            }
        }
    }
}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channel").finish_non_exhaustive()
    }
}

/// A Neve 1073 or 1084 (one channel, or a pair alike)
#[derive(Debug)]
pub struct Neve {
    model: Model,
    rate: f64,
    /// The oversampling factor: 4, or 2 in the low latency mode
    factor: usize,
    channels: Vec<Channel>,
    parts: Parts,
    settings: Option<NeveSettings>,
    /// The chain's linear gain (volts out per volt in) and what the filter board's loading takes at rest, divided out
    gain: f64,
    out_gain: f64,
    /// The filter board's loading at rest at 1 kHz, and the two amplifiers' (1 kHz, flat): divided out
    rest: f64,
    rest_eq: f64,
    ein: f64,
    floor: f64,
    /// Per-sample gain of the transformer's (mic) loading
    mic_loading: f64,
    eq_in: bool,
    low_pass_steps: usize,
    line: bool,
}

impl Neve {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates: never on the audio
    /// thread
    pub fn new(model: Model, sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        Self::with_low_latency(model, sample_rate, unit, channels, false)
    }

    /// As [`Neve::new`]; @p low_latency runs the whole nonlinear chain at 2 times instead of 4: half the cost and one
    /// half-band stage's delay less, with the aliasing of the saturating parts a little higher
    pub fn with_low_latency(
        model: Model,
        sample_rate: f64,
        unit: Option<u64>,
        channels: usize,
        low_latency: bool,
    ) -> Self {
        let factor = if low_latency { 2 } else { 4 };
        let n = channels.clamp(1, 2);
        let parts = match unit {
            Some(seed) => {
                let draw = |k: u64| {
                    let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                };
                [1.0 + 0.05 * draw(1), 1.0 + 0.05 * draw(2), 1.0 + 0.05 * draw(3)]
            }
            None => [1.0; 3],
        };
        let rate = factor as f64 * sample_rate;
        let seed_base = unit.unwrap_or(0x1073);
        let mut u = Self {
            model,
            rate: sample_rate,
            factor,
            channels: (0..n)
                .map(|c| Channel {
                    converters: Converters::new(sample_rate, low_latency),
                    a: (AmpNet::new(NODES_A, 1, 7), AmpFilter::new(rate)),
                    b: (AmpNet::new(NODES_B, 1, 3), AmpFilter::new(rate)),
                    h: (AmpNet::new(NODES_H, 1, 3), AmpFilter::new(rate)),
                    mic: Core::new(rate, fit::MIC_LM, fit::MIC_PHIS, fit::MIC_DCR),
                    line: Core::new(rate, fit::LINE_LM, fit::LINE_PHIS, fit::LINE_RS),
                    out: Core::new(rate, fit::OUT_LM, fit::OUT_PHIS, fit::OUT_RS),
                    low_pass: None,
                    bandwidth: Biquad::low_pass(rate, fit::BANDWIDTH, core::f64::consts::FRAC_1_SQRT_2),
                    noise: Noise::new(SALT ^ seed_base.wrapping_add(c as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)),
                })
                .collect(),
            parts,
            settings: None,
            gain: 1.0,
            out_gain: 1.0,
            rest: 1.0,
            rest_eq: 1.0,
            ein: white_sigma(fit::EIN, 22000.0, rate),
            floor: white_sigma(fit::FLOOR, 22000.0, sample_rate),
            mic_loading: 1.0,
            eq_in: true,
            low_pass_steps: 0,
            line: true,
        };
        // At rest at 1 kHz: the filter board's loading (1.2 k into 5.1 k) and the amplifiers' own gain are the chain's,
        // divided out (so a step's gain is the step)
        let rest = NeveSettings::default();
        let (mut net, mut f) = (AmpNet::new(NODES_H, 1, 3), AmpFilter::new(rate));
        stage_h(model, &rest, parts, &mut net);
        f.set(&net);
        u.rest = f.magnitude(1000.0);
        let (mut net, mut fa) = (AmpNet::new(NODES_A, 1, 7), AmpFilter::new(rate));
        stage_a(model, &rest, parts, &mut net);
        fa.set(&net);
        let (mut netb, mut fb) = (AmpNet::new(NODES_B, 1, 3), AmpFilter::new(rate));
        stage_b(model, &rest, parts, &mut netb);
        fb.set(&netb);
        u.rest_eq = fa.magnitude(1000.0) * fb.magnitude(1000.0);
        u.set(&NeveSettings::default());
        u
    }

    pub fn model(&self) -> Model {
        self.model
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn reset(&mut self) {
        for c in &mut self.channels {
            c.converters.reset();
            c.a.1.reset();
            c.b.1.reset();
            c.h.1.reset();
            c.mic.reset();
            c.line.reset();
            c.out.reset();
            c.bandwidth.reset();
            if let Some((p, q)) = c.low_pass.as_mut() {
                p.reset();
                q.reset();
            }
            c.noise.reset();
        }
    }

    pub fn set(&mut self, s: &NeveSettings) {
        if self.settings.as_ref() == Some(s) {
            return;
        }
        let model = self.model;
        let parts = self.parts;
        let rate = self.factor as f64 * self.rate;
        for c in &mut self.channels {
            stage_a(model, s, parts, &mut c.a.0);
            c.a.1.set(&c.a.0);
            stage_b(model, s, parts, &mut c.b.0);
            c.b.1.set(&c.b.0);
            stage_h(model, s, parts, &mut c.h.0);
            c.h.1.set(&c.h.0);
            if model == Model::N1084 && s.low_pass > 0 {
                let f = LOW_PASS_1084[(s.low_pass - 1).min(4)];
                // 3rd order Butterworth: one pole and a biquad of Q 1
                let keep = c.low_pass.filter(|_| self.low_pass_steps == s.low_pass);
                c.low_pass = Some(keep.unwrap_or((OnePole::new(rate, f), Biquad::low_pass(rate, f, 1.0))));
            } else {
                c.low_pass = None;
            }
        }
        self.low_pass_steps = if model == Model::N1084 { s.low_pass } else { 0 };
        self.gain = pow(10.0, s.gain_db() / 20.0);
        self.out_gain = pow(10.0, s.output.min(0.0) / 20.0) * if s.phase { -1.0 } else { 1.0 };
        // the mic input switch loads the (assumed 200 ohm) microphone
        let z = if s.impedance_1200 { 1200.0 } else { 300.0 };
        self.mic_loading = z / (z + fit::MIC_SOURCE);
        self.eq_in = s.eq_in;
        self.line = s.line;
        self.settings = Some(*s);
    }

    /// The equalizer chain's response (dB) at @p f with the controls at @p s: shelves, mid and filter, the rest's loading
    /// divided out (for tests; at four times the rate)
    pub fn response_db(&self, s: &NeveSettings, f: f64) -> f64 {
        let rate = self.factor as f64 * self.rate;
        let mut total = 1.0;
        let mut net = AmpNet::new(NODES_A, 1, 7);
        let mut filter = AmpFilter::new(rate);
        if s.eq_in {
            stage_a(self.model, s, self.parts, &mut net);
            filter.set(&net);
            total *= filter.magnitude(f);
            let mut net = AmpNet::new(NODES_B, 1, 3);
            stage_b(self.model, s, self.parts, &mut net);
            let mut fb = AmpFilter::new(rate);
            fb.set(&net);
            total *= fb.magnitude(f);
        }
        let mut net = AmpNet::new(NODES_H, 1, 3);
        stage_h(self.model, s, self.parts, &mut net);
        let mut fh = AmpFilter::new(rate);
        fh.set(&net);
        total *= fh.magnitude(f) / self.rest;
        if s.eq_in {
            total /= self.rest_eq;
        }
        20.0 * crate::math::log10(total.max(1e-30))
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let volts = f64::from(VOLTS_PER_UNIT);
        let (gain, out_gain) = (self.gain, self.out_gain);
        let makeup = if self.eq_in { 1.0 / (self.rest * self.rest_eq) } else { 1.0 / self.rest };
        let (mic_loading, eq_in, line) = (self.mic_loading, self.eq_in, self.line);
        let (ein, floor) = (self.ein, self.floor);
        let factor = self.factor;
        let kick_scale = (factor as f64).sqrt();
        for (c, x) in frame.iter_mut().enumerate().take(self.channels.len()) {
            let ch = &mut self.channels[c];
            let mut buffer = [0.0f32; 8];
            match &mut ch.converters {
                Converters::Four(up, _) => up.process(&mut buffer, *x),
                Converters::Two(up, _) => up.process(&mut buffer, *x),
            }
            // the microphone input's own noise: one draw a sample, an impulse among the four (twice its sigma: the same
            // density), shaped by what follows
            let mut kick = if line { 0.0 } else { kick_scale * ein * ch.noise.sample() };
            for v in buffer.iter_mut().take(factor) {
                let mut s = f64::from(*v) * volts;
                // the input transformer (the microphone loaded by the input switch)
                s = if line { ch.line.process(s) } else { ch.mic.process(s * mic_loading) + kick };
                kick = 0.0;
                // the mic/line amplifier
                s = soft(s * gain, fit::AMP_RECIPROCAL, fit::AMP_RECIPROCAL);
                // the equalizer's amplifiers (each inverts)
                if eq_in {
                    s = soft(ch.a.1.process_sized(s), fit::EQ_RECIPROCAL, fit::EQ_RECIPROCAL);
                    s = soft(ch.b.1.process_sized(s), fit::EQ_RECIPROCAL, fit::EQ_RECIPROCAL);
                }
                s = ch.h.1.process_sized(s) * makeup;
                if let Some((p, q)) = ch.low_pass.as_mut() {
                    s = q.process(p.process(s));
                }
                // the class A output amplifier, the output transformer
                s = ch.out.process(soft(s, 1.0 / fit::OUT_LIMIT_POS, 1.0 / fit::OUT_LIMIT_NEG));
                *v = (ch.bandwidth.process(s) * out_gain / volts) as f32;
            }
            // the output's own noise (white: after the downsampler, at the rate it runs at)
            let down = match &mut ch.converters {
                Converters::Four(_, down) => down.process(&mut buffer),
                Converters::Two(_, down) => down.process(&mut buffer),
            };
            *x = down + (floor * ch.noise.sample() / volts) as f32;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The reference circuit

struct CircuitIds {
    hf: [ResistorId; 2],
    lf: [ResistorId; 2],
    mid: [ResistorId; 2],
    lf_a: [ResistorId; 4],
    lf_b: [ResistorId; 4],
    mid_sw: [ResistorId; 6],
    hp_a: [ResistorId; 4],
    hp_b: [ResistorId; 4],
    bypass: ResistorId,
}

/// The equalizer and filter as a circuit (`spice/neve1073-eq.cir`: the 1073's, with fixed frequencies where the model
/// has none). Not for the audio thread: for the tests
pub struct Neve1073EqCircuit {
    circuit: Circuit,
    ids: CircuitIds,
    linear: bool,
    rate: f64,
}

impl std::fmt::Debug for Neve1073EqCircuit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Neve1073EqCircuit").finish_non_exhaustive()
    }
}

impl Neve1073EqCircuit {
    pub fn new(sample_rate: f64, linear: bool) -> Self {
        let netlist = Netlist::parse(EQ_NETLIST).expect("neve1073-eq.cir parses");
        let mut circuit = Circuit::new(&netlist, sample_rate).expect("neve1073-eq.cir solves");
        let r = |n: &str| circuit.resistor(n).unwrap_or_else(|| panic!("{n}"));
        let four = |p: &str| -> [ResistorId; 4] { std::array::from_fn(|k| r(&format!("{p}{k}"))) };
        let ids = CircuitIds {
            hf: [r("RHa"), r("RHb")],
            lf: [r("RLa"), r("RLb")],
            mid: [r("RMa"), r("RMb")],
            lf_a: four("RSLa"),
            lf_b: four("RSLb"),
            mid_sw: std::array::from_fn(|k| r(&format!("RSM{k}"))),
            hp_a: four("RSA"),
            hp_b: four("RSB"),
            bypass: r("RSBP"),
        };
        circuit.settle(&[0.0]).expect("the equalizer's operating point");
        if linear {
            circuit.linearize_except(&[]);
        }
        Self { circuit, ids, linear, rate: sample_rate }
    }

    /// The 1073's panel (the equalizer and the filter; its gains are not in this circuit)
    pub fn set(&mut self, s: &NeveSettings) {
        let c = &mut self.circuit;
        let ids = &self.ids;
        let pot = |c: &mut Circuit, id: [ResistorId; 2], ohms: f64, w: f64| {
            c.set_resistance(id[0], (ohms * w).max(END));
            c.set_resistance(id[1], (ohms * (1.0 - w)).max(END));
        };
        pot(c, ids.hf, R_HF_POT, knob_to_wiper((s.high / 16.0).clamp(-1.0, 1.0), HF_REACH));
        pot(c, ids.lf, R_LF_POT, knob_to_wiper((s.low / 16.0).clamp(-1.0, 1.0), lf_reach(16.0)));
        let (_, dcr) = MID_COILS[s.mid_frequency.min(5)];
        pot(c, ids.mid, R_MID_POT, knob_to_wiper((s.mid / 18.0).clamp(-1.0, 1.0), mid_reach(18.0, R13 + dcr)));
        let select = |c: &mut Circuit, all: &[ResistorId], chosen: Option<usize>| {
            for (i, id) in all.iter().enumerate() {
                c.set_resistance(*id, if Some(i) == chosen { MADE } else { OPEN });
            }
        };
        select(c, &ids.lf_a, Some(s.low_frequency.min(3)));
        select(c, &ids.lf_b, Some(s.low_frequency.min(3)));
        select(c, &ids.mid_sw, Some(s.mid_frequency.min(5)));
        let hp = s.high_pass.checked_sub(1).map(|i| i.min(3));
        select(c, &ids.hp_a, hp);
        select(c, &ids.hp_b, hp);
        c.set_resistance(ids.bypass, if hp.is_none() { MADE } else { OPEN });
    }

    pub fn reset(&mut self) {
        self.circuit.reset();
        let _ = self.circuit.settle(&[0.0]);
    }

    /// One sample (volts in, volts out)
    pub fn step(&mut self, volts: f64) -> f64 {
        let mut out = [0.0];
        self.circuit.step(&[volts], &mut out);
        out[0]
    }

    /// The circuit's small-signal response (dB) at @p frequencies with the controls at @p s: its impulse response (1 s at
    /// the rate it runs at)
    pub fn measure(s: &NeveSettings, frequencies: &[f64]) -> Vec<f64> {
        let rate = 192000.0;
        let mut u = Self::new(rate, true);
        u.set(s);
        let n = rate as usize / 2;
        let h: Vec<f64> = (0..n).map(|i| u.step(if i == 0 { 1.0 } else { 0.0 })).collect();
        frequencies
            .iter()
            .map(|f| {
                let w = 2.0 * core::f64::consts::PI * f / rate;
                let (mut re, mut im) = (0.0, 0.0);
                for (k, v) in h.iter().enumerate() {
                    re += v * cos(w * k as f64);
                    im -= v * sin(w * k as f64);
                }
                10.0 * crate::math::log10((re * re + im * im).max(1e-30))
            })
            .collect()
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn is_linear(&self) -> bool {
        self.linear
    }
}
