//! The RCA BA-6A limiting amplifier (variable-mu: two 6SK7 remote-cutoff pentodes in push-pull are the gain element,
//! then a transformer, two 6J7s, two 6V6-GTs in class A into the output transformer, and a 6H6 rectifier, from the
//! 6V6s' plates, whose DC drives the 6SK7s' grids), its circuit in `spice/rca-ba6a.cir` and its equations here.
//!
//! # Engine API (the desk's, as the 670's, the LA-2A's and the Altec 436C's)
//!
//! ```ignore
//! let mut u = RcaBa6a::new(sample_rate, channels);  // channels independent units (the BA-6A is mono)
//! u.set(&RcaBa6aSettings { .. });                   // INPUT, OUTPUT, the BALANCE-LIMIT switch, the diode bias
//! u.process(&mut frame);                            // one sample per channel, in place (a sample of 1 is
//!                                                   // VOLTS_PER_UNIT volts peak: -18 dBFS is +4 dBu)
//! u.reduction(c)                                    // channel c's gain reduction (dB, positive)
//! u.currents(c)                                     // channel c's cathode currents (mA): the meter's other positions
//! u.latency()
//! ```
//!
//! The desk's strip drives it as the others: [`CompressorModel::RcaBa6a`](crate::dynamics::CompressorModel::RcaBa6a)'s
//! amount maps to `input`, its speed to `mode` (single, dual), the strip's threshold to `bias`.
//! [`RcaBa6aCircuit`] has the same API and runs the netlist (the reference, for the tests).
//!
//! # What is read, what is reconstructed
//!
//! The only schematic found is RCA's Fig. 1 of the BA-6A (a 440 x 470 scan, historyofrecording.com), too small to read
//! every value; the manual itself did not open. READ from it (legible): the tubes and their stages (6SK7 x2, 6J7 x2,
//! 6V6-GT x2, 6H6, OD3 regulator, 5R4-GY), the 6V6s' 170 ohm cathodes with 40 uF, the 6J7s' 100 k plate loads, the .01 uF
//! couplings, 470 k leaks, the 6H6's 10 k, .25 uF and 100 k parts, the diode bias 33 k and 15 k from the regulated 150 V,
//! the 2.2 k and 40 uF decoupling, the input and output attenuators, the BALANCE-LIMIT switch, the caption's 54 dB gain;
//! from the text (historyofrecording.com): SINGLE's 0.6 ms attack and DUAL's two second recovery. RECONSTRUCTED (ours):
//! every transformer's ratio and inductances (set for the 54 dB), the 6SK7's bias, screen and plate loading, the 6J7's
//! screens, the control line's time constants (0.2 uF with 6.6 M: SINGLE's 0.33 s recovery of the gain, the program's research; DUAL
//! adds 1.2 uF: two seconds), the tube curves (the 6SK7's remote cutoff shape is from memory: no sheet at hand), the supply (230 V).
//! NOT modelled: core saturation, the tubes' grid current but the 6V6s', B+'s movement under compression, the BALANCE
//! adjustments (the pair is matched), the meter's other positions' circuits (the currents come from the tables).

use std::sync::OnceLock;

use crate::circuit::devices::{PENTODES, Pentode};
use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

use super::network::{Network, NetworkFilter, Part};
use super::noise;

pub const NETLIST: &str = include_str!("../../spice/rca-ba6a.cir");

const OVERSAMPLING: usize = 2;
const EQUATIONS_OVERSAMPLING: usize = 2;

const SUPPLY: f64 = 230.0;
const R22: f64 = 2.2e3;
const RS1: f64 = 56e3;
const RK1: f64 = 270.0;
const RS2: f64 = 470e3;
const RK2: f64 = 3.9e3;
const R_PLATE2: f64 = 100e3;
const RS3: f64 = 1e3;
const RK3: f64 = 170.0;
const Z1: f64 = 8.2e3 + 120.0;
const T2_HALF: f64 = 0.3;
const T2_LOAD: f64 = 4154.0;
const T2_LINE: f64 = 2191.0;
const T1_TURNS: f64 = 0.82;
/// The equations' gain trim against the circuit (a fit)
const OUTPUT_TRIM: f64 = 0.82;
const POT: f64 = 25e3;
const C_COUPLE: f64 = 10e-9;
const R_GRID: f64 = 470e3;
const R_DIODE: f64 = 10e3;
const DIODE_IS: f64 = 1e-9;
const DIODE_N: f64 = 7.0;
const THERMAL: f64 = 0.025_85;
const C_SIDE: f64 = 250e-9;
const R_SIDE: f64 = 100e3;
const R_A: f64 = 1e3;
const C_FAST: f64 = 200e-9;
const R_REL: f64 = 6.6e6;
const R_SLOW: f64 = 100e3;
const C_SLOW: f64 = 1.2e-6;
/// The diode bias divider's total (33 k and 15 k) and the regulated volts
const BIAS_OHMS: f64 = 48e3;
const BIAS_VOLTS: f64 = 150.0;
/// The unit's noise: not published; RCA's class A chain and 54 dB: -60 dB under +18 dBm, ours
pub const NOISE_DBU: f64 = -42.0;
const NOISE_BAND: f64 = 20000.0;

const CONTROL_ROWS: usize = 61;
const G1_POINTS: usize = 81;
const G1_SPAN: f64 = 40.0;
const G2_POINTS: usize = 129;
const G2_SPAN: f64 = 64.0;
const G3_POINTS: usize = 161;
const G3_SPAN: f64 = 80.0;

/// The BALANCE-LIMIT switch
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// BALANCE (and OFF): the control line is not driven: no limiting
    Off,
    Single,
    Dual,
}

/// The unit's controls
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RcaBa6aSettings {
    /// INPUT ATTEN: 0 (all loss) to 1 (none)
    pub input: f64,
    /// OUTPUT ATTEN: 0 (all loss) to 1 (none)
    pub output: f64,
    pub mode: Mode,
    /// The diode bias (inside, 33 k and 15 k): 0 (no delay) to 1 (the figure's 15 k, 47 V)
    pub bias: f64,
}

/// The factory's diode bias: limiting from about +16 dBm
pub const BIAS_FACTORY: f64 = 0.17;

impl Default for RcaBa6aSettings {
    fn default() -> Self {
        Self { input: 0.6, output: 1.0, mode: Mode::Single, bias: BIAS_FACTORY }
    }
}

/// Loss (dB) of the input attenuator at a rotation (0 to 60 dB) and the output's (0 to 40 dB)
pub fn input_fraction(r: f64) -> f64 {
    crate::math::pow(10.0, -(1.0 - r.clamp(0.0, 1.0)) * 3.0)
}

pub fn output_fraction(r: f64) -> f64 {
    crate::math::pow(10.0, -(1.0 - r.clamp(0.0, 1.0)) * 2.0)
}

fn pot_parts(x: f64) -> (f64, f64) {
    (((1.0 - x) * POT).max(1.0), (x * POT).max(1.0))
}

/// The output L pad into 600 ohms for a transfer @p g: (series, shunt)
fn pad_parts(g: f64) -> (f64, f64) {
    if g >= 0.999 { (1.0, 1e12) } else { (600.0 * (1.0 - g), 600.0 * g / (1.0 - g)) }
}

fn bias_parts(b: f64) -> (f64, f64) {
    let bottom = (b.clamp(0.0, 1.0) * 15e3).max(100.0);
    (BIAS_OHMS - bottom, bottom)
}

// ---------------------------------------------------------------------------------------------------------------
// Tubes and tables
// ---------------------------------------------------------------------------------------------------------------

/// Some pentodes in parallel (the 6SK7's three sections), the screen and cathode fixed by the caller: the plate
/// current, the screen current, d plate / d vpk
fn pentodes(tubes: &[Pentode], vg1k: f64, vg2k: f64, vpk: f64) -> (f64, f64, f64) {
    let mut sum = (0.0, 0.0, 0.0);
    for t in tubes {
        let c = t.currents(vg1k, vg2k, vpk);
        sum = (sum.0 + c.plate, sum.1 + c.screen, sum.2 + c.jacobian[2][2]);
    }
    sum
}

fn named(names: &[&str]) -> Vec<Pentode> {
    names.iter().map(|n| PENTODES.iter().find(|(p, _)| p == n).expect("a known tube").1).collect()
}

/// A stage's quiescent point (per tube: plate current, screen current): bisection on the plate current, the screen's
/// from a short fixed point inside; @p f takes the pair and returns the tube's plate and screen currents there
fn fixed_point(_start: (f64, f64), mut f: impl FnMut((f64, f64)) -> (f64, f64)) -> (f64, f64) {
    // (the screen current by bisection too: its own supply resistance gives the loop more than unit gain)
    let screen_for = |f: &mut dyn FnMut((f64, f64)) -> (f64, f64), i: f64| {
        let (mut a, mut b) = (0.0f64, 0.05f64);
        for _ in 0..50 {
            let m = 0.5 * (a + b);
            if f((i, m)).1 > m {
                a = m;
            } else {
                b = m;
            }
        }
        0.5 * (a + b)
    };
    let (mut lo, mut hi) = (0.0f64, 0.2f64);
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let is = screen_for(&mut f, mid);
        if f((mid, is)).0 > mid {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let i = 0.5 * (lo + hi);
    (i, screen_for(&mut f, i))
}

/// Newton on the pair of plate currents (Ia, Ib) of two tubes whose plates are at vpg + vA and vpg - vA, vA = -Z (Ia -
/// Ib) / 2 (a transformer: the differential only), grids at +-gd/2 about @p grid_dc, @p cur giving (current, d/dvpk)
/// for (vgk, vpk)
fn solve_pair(
    cur: &dyn Fn(f64, f64) -> (f64, f64),
    gd: f64,
    grid_dc: f64,
    vk: f64,
    vpg: f64,
    z: f64,
    sides: &mut [f64; 2],
) -> f64 {
    for _ in 0..60 {
        let va = -z * 0.5 * (sides[0] - sides[1]);
        let (ia, da) = cur(grid_dc + 0.5 * gd - vk, vpg + va - vk);
        let (ib, db) = cur(grid_dc - 0.5 * gd - vk, vpg - va - vk);
        let f = [sides[0] - ia, sides[1] - ib];
        let h = 0.5 * z;
        let (j00, j01, j10, j11) = (1.0 + da * h, -da * h, -db * h, 1.0 + db * h);
        let det = j00 * j11 - j01 * j10;
        let (x, y) = ((f[0] * j11 - j01 * f[1]) / det, (j00 * f[1] - j10 * f[0]) / det);
        sides[0] = (sides[0] - x).clamp(0.0, 0.3);
        sides[1] = (sides[1] - y).clamp(0.0, 0.3);
        if x.abs() + y.abs() < 1e-13 {
            break;
        }
    }
    -z * 0.5 * (sides[0] - sides[1])
}

fn diode_current_exact(v: f64) -> f64 {
    let nv = DIODE_N * THERMAL;
    if v <= -1.0 {
        return -DIODE_IS;
    }
    let mut i = (v / R_DIODE).max(1e-12);
    for _ in 0..200 {
        let f = R_DIODE * i + nv * crate::math::log(1.0 + i / DIODE_IS) - v;
        let d = R_DIODE + nv / (DIODE_IS + i);
        let next = (i - f / d).max(-DIODE_IS * 0.999);
        if (next - i).abs() <= 1e-15 + 1e-10 * i.abs() {
            return next;
        }
        i = next;
    }
    i
}

#[derive(Debug)]
struct DiodeTable {
    fine: Vec<f64>,
    coarse: Vec<f64>,
}

impl DiodeTable {
    const LOW: f64 = -1.0;
    const KNEE: f64 = 6.0;
    const FINE_STEP: f64 = 0.004;
    const COARSE_STEP: f64 = 0.5;
    const TOP: f64 = 200.0;

    fn new() -> Self {
        let nf = ((Self::KNEE - Self::LOW) / Self::FINE_STEP) as usize + 2;
        let nc = ((Self::TOP - Self::KNEE) / Self::COARSE_STEP) as usize + 2;
        Self {
            fine: (0..nf).map(|k| diode_current_exact(Self::LOW + k as f64 * Self::FINE_STEP)).collect(),
            coarse: (0..nc).map(|k| diode_current_exact(Self::KNEE + k as f64 * Self::COARSE_STEP)).collect(),
        }
    }

    #[inline]
    fn at(&self, v: f64) -> (f64, f64) {
        if v <= Self::LOW {
            return (-DIODE_IS, 0.0);
        }
        let (tab, x, step) = if v < Self::KNEE {
            (&self.fine, (v - Self::LOW) * (1.0 / Self::FINE_STEP), Self::FINE_STEP)
        } else {
            let x = ((v - Self::KNEE) * (1.0 / Self::COARSE_STEP)).min((Self::TOP - Self::KNEE) / Self::COARSE_STEP - 1.0);
            (&self.coarse, x, Self::COARSE_STEP)
        };
        let k = x as usize;
        let t = x - k as f64;
        let (a, b) = (tab[k], tab[k + 1]);
        (a + t * (b - a), (b - a) / step)
    }
}

#[derive(Debug)]
struct Tables {
    /// V1: the plates' differential for the grids' differential, by control row; the small-signal gain; the cathode
    /// current (mA) of a tube
    map1: Vec<f64>,
    gain1: Vec<f64>,
    cathode1: Vec<f64>,
    /// V2: the plates' differential for the grids'
    map2: Vec<f64>,
    /// V3: the line's volts and a plate's swing for the grids' differential; the cathode current (mA) at rest
    line: Vec<f64>,
    plate: Vec<f64>,
    cathode3: f64,
    /// V3's grid limit: the cathode's voltage
    cathode3_volts: f64,
    diodes: DiodeTable,
}

static TABLES: OnceLock<Tables> = OnceLock::new();

fn tables() -> &'static Tables {
    TABLES.get_or_init(Tables::build)
}

impl Tables {
    fn build() -> Self {
        // V1
        let sk7 = named(&["6SK7A", "6SK7B", "6SK7C"]);
        let mut map1 = vec![0.0; CONTROL_ROWS * G1_POINTS];
        let mut gain1 = vec![0.0; CONTROL_ROWS];
        let mut cathode1 = vec![0.0; CONTROL_ROWS];
        for row in 0..CONTROL_ROWS {
            let c = -(row as f64);
            // the quiescent point: vk from both tubes' cathode currents, the screen from both screens, the plate
            // through R22 and T2's resistance
            let q = fixed_point((3e-3, 1e-3), |(i, is)| {
                let vk = RK1 * 2.0 * (i + is);
                let vs = SUPPLY - RS1 * 2.0 * is;
                let vp = SUPPLY - R22 * 2.0 * i - 120.0 * i;
                let (p, s, _) = pentodes(&sk7, c - vk, vs - vk, vp - vk);
                (p, s)
            });
            let vk = RK1 * 2.0 * (q.0 + q.1);
            let vs = SUPPLY - RS1 * 2.0 * q.1;
            let vpg = SUPPLY - R22 * 2.0 * q.0 - 120.0 * q.0;
            cathode1[row] = (q.0 + q.1) * 1e3;
            let cur = |vg: f64, vpk: f64| {
                let (p, _, d) = pentodes(&sk7, vg, vs - vk, vpk);
                (p, d)
            };
            let mut sides = [q.0, q.0];
            for j in 0..G1_POINTS {
                let gd = G1_SPAN * j as f64 / (G1_POINTS - 1) as f64;
                let va = solve_pair(&cur, gd, c, vk, vpg, Z1, &mut sides);
                map1[row * G1_POINTS + j] = 2.0 * va;
            }
            gain1[row] = (map1[row * G1_POINTS + 1] - map1[row * G1_POINTS]) / (G1_SPAN / (G1_POINTS - 1) as f64);
        }
        // V2: independent plates on 100 k (and the 6V6s' leaks), cathodes bypassed
        let j7 = named(&["6J7"]);
        let q2 = fixed_point((1e-3, 0.3e-3), |(i, is)| {
            let vk = RK2 * (i + is);
            let vs = SUPPLY - RS2 * 2.0 * is;
            let vp = SUPPLY - R_PLATE2 * i;
            let (p, s, _) = pentodes(&j7, -vk, vs - vk, vp - vk);
            (p, s)
        });
        let vk2 = RK2 * (q2.0 + q2.1);
        let vs2 = SUPPLY - RS2 * 2.0 * q2.1;
        let vq2 = SUPPLY - R_PLATE2 * q2.0;
        let rac2 = 1.0 / (1.0 / R_PLATE2 + 1.0 / R_GRID);
        let mut map2 = vec![0.0; G2_POINTS];
        for (j, m) in map2.iter_mut().enumerate() {
            let gd = G2_SPAN * j as f64 / (G2_POINTS - 1) as f64;
            let mut out = [0.0; 2];
            for (s, g) in [0.5 * gd, -0.5 * gd].into_iter().enumerate() {
                let mut i = q2.0;
                for _ in 0..60 {
                    let vp = vq2 + rac2 * q2.0 - rac2 * i;
                    let (p, _, d) = pentodes(&j7, g - vk2, vs2 - vk2, vp - vk2);
                    let (f, df) = (i - p, 1.0 + rac2 * d);
                    let next = (i - f / df).clamp(0.0, 0.05);
                    if (next - i).abs() < 1e-13 {
                        i = next;
                        break;
                    }
                    i = next;
                }
                out[s] = -rac2 * i;
            }
            *m = out[0] - out[1];
        }
        // V3: class A push-pull into the output transformer (R_pp / 2 a half), screens decoupled
        let v6 = named(&["6V6GT"]);
        let q3 = fixed_point((30e-3, 3e-3), |(i, is)| {
            let vk = RK3 * (i + is);
            let vs = SUPPLY - RS3 * 2.0 * is;
            let vp = SUPPLY - 100.0 * i;
            let (p, s, _) = pentodes(&v6, -vk, vs - vk, vp - vk);
            (p, s)
        });
        let vk3 = RK3 * (q3.0 + q3.1);
        let vs3 = SUPPLY - RS3 * 2.0 * q3.1;
        let vpg3 = SUPPLY - 100.0 * q3.0;
        let cur3 = |vg: f64, vpk: f64| {
            let (p, _, d) = pentodes(&v6, vg, vs3 - vk3, vpk);
            (p, d)
        };
        let mut line = vec![0.0; G3_POINTS];
        let mut plate = vec![0.0; G3_POINTS];
        let mut sides = [q3.0, q3.0];
        for j in 0..G3_POINTS {
            let gd = G3_SPAN * j as f64 / (G3_POINTS - 1) as f64;
            let va = solve_pair(&cur3, gd, 0.0, vk3, vpg3, T2_LOAD, &mut sides);
            plate[j] = va;
            line[j] = T2_LINE * (-va / T2_LOAD);
        }
        Self {
            map1,
            gain1,
            cathode1,
            map2,
            line,
            plate,
            cathode3: (q3.0 + q3.1) * 1e3,
            cathode3_volts: vk3,
            diodes: DiodeTable::new(),
        }
    }

    #[inline]
    fn plates1(&self, control: f64, g: f64) -> f64 {
        let r = (-control).clamp(0.0, (CONTROL_ROWS - 1) as f64 - 1e-9);
        let k = r as usize;
        let t = r - k as f64;
        let inv = (G1_POINTS - 1) as f64 / G1_SPAN;
        let a = odd_cubic(&self.map1[k * G1_POINTS..(k + 1) * G1_POINTS], inv, g);
        let b = odd_cubic(&self.map1[(k + 1) * G1_POINTS..(k + 2) * G1_POINTS], inv, g);
        a + t * (b - a)
    }

    fn row(&self, control: f64) -> (usize, f64) {
        let r = (-control).clamp(0.0, (CONTROL_ROWS - 1) as f64 - 1e-9);
        (r as usize, r - (r as usize) as f64)
    }

    fn small_gain(&self, control: f64) -> f64 {
        let (k, t) = self.row(control);
        (self.gain1[k] + t * (self.gain1[k + 1] - self.gain1[k])).abs()
    }

    fn cathode_ma(&self, control: f64) -> f64 {
        let (k, t) = self.row(control);
        self.cathode1[k] + t * (self.cathode1[k + 1] - self.cathode1[k])
    }
}

#[inline]
fn odd_cubic(tab: &[f64], inv_step: f64, x: f64) -> f64 {
    let u = x.abs() * inv_step;
    let last = tab.len() - 1;
    if u >= last as f64 {
        return if x < 0.0 { -tab[last] } else { tab[last] };
    }
    let k = u as usize;
    let t = u - k as f64;
    let p0 = if k == 0 { -tab[1] } else { tab[k - 1] };
    let (p1, p2) = (tab[k], tab[k + 1]);
    let p3 = if k + 2 <= last { tab[k + 2] } else { tab[last] };
    let y = p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)));
    if x < 0.0 { -y } else { y }
}

// ---------------------------------------------------------------------------------------------------------------
// The linear parts
// ---------------------------------------------------------------------------------------------------------------

/// T1 and the INPUT ATTEN's load, referred to the secondary: its source the primary's voltage times [`T1_TURNS`]
fn t1_network() -> Network {
    let n2 = T1_TURNS * T1_TURNS;
    let mut n = Network::new(6, 1, 5);
    n.add(1, 2, Part::R(630.0 * n2));
    n.add(2, 3, Part::L(15e-3 * n2));
    n.add(3, 0, Part::L(150.0 * n2));
    n.add(3, 0, Part::R(200e3 * n2));
    n.add(3, 4, Part::R(800.0));
    n.add(4, 5, Part::L(30e-3));
    n.add(4, 5, Part::R(60e3));
    n.add(5, 0, Part::R(2.0 * POT));
    n
}

/// T2 (the interstage): the 6SK7s' plate resistance (a current source: its parallel resistance), the primary's
/// resistance and leakage, the damping, the magnetizing inductance, all across the plates' differential
fn t2_network() -> Network {
    let mut n = Network::new(5, 1, 4);
    n.add(1, 2, Part::R(480e3));
    n.add(2, 3, Part::R(240.0));
    n.add(3, 4, Part::L(40e-3));
    n.add(4, 0, Part::R(16.4e3));
    n.add(4, 0, Part::L(200.0));
    n.add(4, 0, Part::R(200e3));
    n
}

/// The output transformer on the line's side (as the 436C's)
fn t3_network() -> Network {
    let n2 = (2.0 * 1.826f64) * (2.0 * 1.826f64);
    let mut n = Network::new(6, 1, 5);
    n.add(1, 2, Part::R(100e3 / n2));
    n.add(2, 3, Part::R(200.0 / n2));
    n.add(3, 4, Part::L(50e-3 / n2));
    n.add(4, 0, Part::L(100.0 / n2));
    n.add(4, 0, Part::R(150e3 / n2));
    n.add(4, 5, Part::R(8.0));
    n.add(5, 0, Part::R(600.0));
    n
}

fn mid_gain(net: &Network) -> f64 {
    let (re, im) = net.response(1000.0);
    (re * re + im * im).sqrt()
}

// ---------------------------------------------------------------------------------------------------------------
// The equations
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug)]
struct Chan {
    t1: NetworkFilter,
    t2: NetworkFilter,
    t3: NetworkFilter,
    /// The 6V6 couplings' state (each grid)
    coupling: [f64; 2],
    up: Upsampler<1>,
    down: Downsampler<1>,
    noise: noise::Noise,
    control: f64,
    a: f64,
    cathode: [f64; 2],
    c25: [(f64, f64); 2],
    /// The control line's capacitors: C_FAST's (voltage, current) and DUAL's (voltage, current)
    cf: (f64, f64),
    cs: (f64, f64),
    /// The sidechain's band: its input's lowpass, so that it hears the same at every rate (state of two sections)
    band: [(f64, f64); 2],
    last_plate: f64,
    /// The noise's band (its 20 kHz lowpass, at the host's rate: the same noise at every rate)
    noise_band: [(f64, f64); 2],
}

impl Chan {
    fn new(rate: f64, os_rate: f64, seed: u64) -> Self {
        let mk = |n: Network| {
            let mut f = NetworkFilter::new(os_rate);
            f.set(&n);
            f
        };
        Self {
            t1: mk(t1_network()),
            t2: mk(t2_network()),
            t3: mk(t3_network()),
            coupling: [0.0; 2],
            up: Upsampler::new(rate as f32),
            down: Downsampler::new(rate as f32),
            noise: noise::Noise::new(seed ^ noise::SALT),
            control: 0.0,
            a: 0.0,
            cathode: [0.0; 2],
            c25: [(0.0, 0.0); 2],
            cf: (0.0, 0.0),
            cs: (0.0, 0.0),
            band: [(0.0, 0.0); 2],
            last_plate: 0.0,
            noise_band: [(0.0, 0.0); 2],
        }
    }

    fn rest(&mut self, delay: f64) {
        self.t1.reset();
        self.t2.reset();
        self.t3.reset();
        self.coupling = [0.0; 2];
        self.up.reset();
        self.down.reset();
        self.noise.reset();
        self.control = 0.0;
        self.a = 0.0;
        self.cathode = [delay; 2];
        self.c25 = [(-delay, 0.0); 2];
        self.cf = (0.0, 0.0);
        self.cs = (0.0, 0.0);
        self.band = [(0.0, 0.0); 2];
        self.last_plate = 0.0;
        self.noise_band = [(0.0, 0.0); 2];
    }
}

/// An RCA BA-6A, its equations (what plays)
#[derive(Debug)]
pub struct RcaBa6a {
    chans: Vec<Chan>,
    settings: RcaBa6aSettings,
    input: f64,
    output: f64,
    delay: f64,
    r_cathode: f64,
    gains: [f64; 2],
    band: [crate::filters::Biquad; 2],
    noise_filter: [crate::filters::Biquad; 2],
    noise_sigma: f64,
    coupling_k: f64,
    grid_limit: f64,
    grid_charge: f64,
    gc25: f64,
    gcf: f64,
    gs: f64,
    rest_gain: f64,
}

/// The sidechain's band (Hz): a fourth order Butterworth lowpass at its input (as the 670's, but at 12 kHz: it is what
/// makes a limited square edge read the same at 48 and 96 kHz, ours)
const SIDE_BAND: f64 = 12000.0;
const SIDE_BAND_Q: [f64; 2] = [0.541_196_1, 1.306_563];
/// The sidechain runs this many times per equations' sample (the plates' swing interpolated): the diodes' narrow
/// peaks are then seen the same at every rate
const SIDE_SUB: usize = 2;
const GRID_CONTACT: f64 = 0.4;
const GRID_SOURCE: f64 = 80e3;
const GRID_RATIO: f64 = 0.02;

impl RcaBa6a {
    /// Builds the shared tables on its first call (tens of ms): never on the audio thread
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let t = tables();
        let os_rate = sample_rate * EQUATIONS_OVERSAMPLING as f64;
        let mut s = Self {
            chans: (0..channels.clamp(1, 2)).map(|c| Chan::new(sample_rate, os_rate, 0xba6a + c as u64)).collect(),
            settings: RcaBa6aSettings { input: -1.0, output: -1.0, mode: Mode::Off, bias: -1.0 },
            input: 1.0,
            output: 1.0,
            delay: 0.0,
            r_cathode: R_SIDE,
            gains: [mid_gain(&t2_network()), mid_gain(&t3_network())],
            band: SIDE_BAND_Q.map(|q| crate::filters::Biquad::low_pass(SIDE_BAND, q, os_rate * SIDE_SUB as f64)),
            noise_filter: SIDE_BAND_Q.map(|q| crate::filters::Biquad::low_pass(NOISE_BAND, q, sample_rate)),
            noise_sigma: noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
            coupling_k: 1.0 - crate::math::exp(-1.0 / (os_rate * C_COUPLE * (R_GRID + 80e3))),
            grid_limit: t.cathode3_volts + GRID_CONTACT,
            grid_charge: (1.0 / (os_rate * GRID_SOURCE * C_COUPLE)).min(1.0),
            gc25: 2.0 * C_SIDE * os_rate * SIDE_SUB as f64,
            gcf: 2.0 * C_FAST * os_rate * SIDE_SUB as f64,
            gs: 2.0 * C_SLOW * os_rate * SIDE_SUB as f64,
            rest_gain: t.small_gain(0.0),
        };
        s.set(&RcaBa6aSettings::default());
        s.reset();
        s
    }

    pub fn channels(&self) -> usize {
        self.chans.len()
    }

    pub fn set(&mut self, settings: &RcaBa6aSettings) {
        if *settings == self.settings {
            return;
        }
        self.settings = *settings;
        self.input = input_fraction(settings.input);
        self.output = output_fraction(settings.output);
        let (a, b) = bias_parts(settings.bias);
        self.delay = BIAS_VOLTS * b / (a + b);
        let thevenin = a * b / (a + b);
        self.r_cathode = R_SIDE + thevenin;
    }

    pub fn reset(&mut self) {
        let d = self.delay;
        self.chans.iter_mut().for_each(|c| c.rest(d));
    }

    pub fn reduction(&self, c: usize) -> f64 {
        reduction_db(self.chans[c.min(self.chans.len() - 1)].control, self.rest_gain)
    }

    pub fn control(&self, c: usize) -> f64 {
        self.chans[c.min(self.chans.len() - 1)].control
    }

    /// Channel @p c's cathode currents (mA): (a 6SK7's, a 6V6's)
    pub fn currents(&self, c: usize) -> [f64; 2] {
        let t = tables();
        [t.cathode_ma(self.chans[c.min(self.chans.len() - 1)].control), t.cathode3]
    }

    pub fn latency(&self) -> u32 {
        crate::oversampling::round_trip_latency(1)
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let t = tables();
        let volts = f64::from(VOLTS_PER_UNIT);
        let n = self.chans.len().min(frame.len());
        let (gc25, gcf, gs) = (self.gc25, self.gcf, self.gs);
        let g10 = 1.0 / self.r_cathode;
        let delay = self.delay;
        let (g_a, g_rel) = (1.0 / R_A, 1.0 / R_REL);
        let slow = self.settings.mode == Mode::Dual;
        let on = self.settings.mode != Mode::Off;
        let gb = gs / (1.0 + gs * R_SLOW);
        let den = g_a + gcf + g_rel + if slow { gb } else { 0.0 };
        let inv_c = 1.0 / (gc25 + g10);
        let inv2 = (G2_POINTS - 1) as f64 / G2_SPAN;
        let inv3 = (G3_POINTS - 1) as f64 / G3_SPAN;
        let (gain2, gain3) = (self.gains[0], self.gains[1]);
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let ch = &mut self.chans[c];
            let mut buffer = [0.0f32; 8];
            ch.up.process(&mut buffer, *x);
            for sample in buffer.iter_mut().take(EQUATIONS_OVERSAMPLING) {
                let vin = f64::from(*sample) * volts;
                let g1 = ch.t1.process_fixed::<3>(vin * T1_TURNS) * self.input;
                let p1 = t.plates1(ch.control, g1);
                let g2 = ch.t2.process_fixed::<2>(p1) / gain2 * (2.0 * T2_HALF) * 0.5;
                let p2 = odd_cubic(&t.map2, inv2, g2);
                // the 6V6 couplings (.01 uF, 470 k): high-pass, the grids conducting above the cathode
                let mut g = [0.0; 2];
                for (k, u) in [0.5 * p2, -0.5 * p2].into_iter().enumerate() {
                    ch.coupling[k] += self.coupling_k * (u - ch.coupling[k]);
                    let mut vg = u - ch.coupling[k];
                    let over = vg - self.grid_limit;
                    if over > 0.0 {
                        ch.coupling[k] += over * (1.0 - GRID_RATIO) * self.grid_charge;
                        vg = self.grid_limit + over * GRID_RATIO;
                    }
                    g[k] = vg;
                }
                let g3 = g[0] - g[1];
                let line = odd_cubic(&t.line, inv3, g3);
                let plate = odd_cubic(&t.plate, inv3, g3);
                let y = ch.t3.process_fixed::<2>(line) / gain3 * self.output * OUTPUT_TRIM;
                *sample = (y / volts) as f32;
                if !on {
                    ch.control = 0.0;
                    continue;
                }
                // The sidechain: the plates' swing through .25 uF into the 6H6's cathodes (the delay from the bias
                // divider), the diodes' plates (10 k each) joined at A, R through to the control line's capacitors
                let (drive, from) = (plate, ch.last_plate);
                ch.last_plate = drive;
                for sub in 0..SIDE_SUB {
                let mut plate = from + (drive - from) * ((sub + 1) as f64 / SIDE_SUB as f64);
                for (b, z) in self.band.iter().zip(ch.band.iter_mut()) {
                    let y = b.b0 * plate + z.0;
                    z.0 = b.b1 * plate - b.a1 * y + z.1;
                    z.1 = b.b2 * plate - b.a2 * y;
                    plate = y;
                }
                let pa = [plate, -plate];
                let hist = [gc25 * ch.c25[0].0 + ch.c25[0].1, gc25 * ch.c25[1].0 + ch.c25[1].1];
                let hf = gcf * ch.cf.0 + ch.cf.1;
                let hb = if slow { (gs * ch.cs.0 + ch.cs.1) / (1.0 + gs * R_SLOW) } else { 0.0 };
                let mut a = ch.a;
                let mut cath = ch.cathode;
                for _ in 0..8 {
                    let g_node = (g_a * a + hf + hb) / den;
                    let mut rhs = (a - g_node) * g_a;
                    let mut schur = g_a * (1.0 - g_a / den);
                    let mut next = cath;
                    let mut conducting = false;
                    for k in 0..2 {
                        let lin = (gc25 * pa[k] - hist[k] + g10 * delay) * inv_c;
                        if a - lin < -0.5 {
                            next[k] = lin;
                            continue;
                        }
                        conducting = true;
                        let mut ck = cath[k];
                        for _ in 0..6 {
                            let (i, gd) = t.diodes.at(a - ck);
                            let f = gc25 * (pa[k] - ck) - hist[k] + i - g10 * (ck - delay);
                            let step = f / (-gc25 - gd - g10);
                            ck -= step;
                            if step.abs() < 1e-6 {
                                break;
                            }
                        }
                        next[k] = ck;
                        let (i, gd) = t.diodes.at(a - ck);
                        rhs += i;
                        schur += gd * (1.0 - gd / (gc25 + gd + g10));
                    }
                    let step = rhs / schur;
                    a -= step;
                    cath = next;
                    if !conducting || step.abs() < 1e-5 {
                        break;
                    }
                }
                ch.a = a;
                ch.cathode = cath;
                for k in 0..2 {
                    let v = pa[k] - cath[k];
                    ch.c25[k] = (v, gc25 * v - hist[k]);
                }
                let g_node = (g_a * a + hf + hb) / den;
                let i_f = gcf * g_node - hf;
                ch.cf = (g_node, i_f);
                if slow {
                    let i_s = gb * g_node - hb;
                    ch.cs = (g_node - R_SLOW * i_s, i_s);
                }
                ch.control = g_node;
                }
            }
            let mut hiss = ch.noise.sample() * self.noise_sigma;
            for (b, z) in self.noise_filter.iter().zip(ch.noise_band.iter_mut()) {
                let y = b.b0 * hiss + z.0;
                z.0 = b.b1 * hiss - b.a1 * y + z.1;
                z.1 = b.b2 * hiss - b.a2 * y;
                hiss = y;
            }
            *x = ch.down.process(&mut buffer) + (hiss / volts) as f32;
        }
    }
}

fn reduction_db(control: f64, rest_gain: f64) -> f64 {
    (20.0 * crate::math::log10(rest_gain / tables().small_gain(control).max(1e-9))).max(0.0)
}

// ---------------------------------------------------------------------------------------------------------------
// The reference: the netlist itself
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug)]
struct CircuitChannel {
    circuit: Circuit,
    atten: [ResistorId; 4],
    pad: [ResistorId; 2],
    bias: [ResistorId; 2],
    dual: ResistorId,
    up: Upsampler<1>,
    down: Downsampler<1>,
    control: f64,
}

impl CircuitChannel {
    fn new(netlist: &Netlist, rate: f64) -> Self {
        let mut circuit = Circuit::new(netlist, rate * OVERSAMPLING as f64).expect("rca-ba6a.cir solves");
        let r = |n: &str| circuit.resistor(n).unwrap_or_else(|| panic!("{n}"));
        let atten = ["RPa", "RPb", "RPc", "RPd"].map(r);
        let pad = ["ROAa", "ROAb"].map(r);
        let bias = ["RBa", "RBb"].map(r);
        let dual = r("RSD");
        circuit.settle(&[0.0]).expect("the BA-6A's operating point");
        Self { circuit, atten, pad, bias, dual, up: Upsampler::new(rate as f32), down: Downsampler::new(rate as f32), control: 0.0 }
    }

    fn set(&mut self, s: &RcaBa6aSettings) {
        let (a, b) = pot_parts(input_fraction(s.input));
        for ids in [&self.atten[..2], &self.atten[2..]] {
            self.circuit.set_resistance(ids[0], a);
            self.circuit.set_resistance(ids[1], b);
        }
        let (series, shunt) = pad_parts(output_fraction(s.output));
        self.circuit.set_resistance(self.pad[0], series);
        self.circuit.set_resistance(self.pad[1], shunt);
        let (top, bottom) = bias_parts(s.bias);
        self.circuit.set_resistance(self.bias[0], top);
        self.circuit.set_resistance(self.bias[1], bottom);
        self.circuit.set_resistance(self.dual, if s.mode == Mode::Dual { 0.1 } else { 1e12 });
    }
}

/// An RCA BA-6A, its netlist solved at each sample: the reference. (OFF/BALANCE is not in the netlist: the control
/// line is simply left to the diodes; use `bias` 1 and no input for a rest state in tests.)
#[derive(Debug)]
pub struct RcaBa6aCircuit {
    chans: Vec<CircuitChannel>,
    settings: RcaBa6aSettings,
    rest_gain: f64,
}

impl RcaBa6aCircuit {
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let netlist = Netlist::parse(NETLIST).expect("rca-ba6a.cir parses");
        let mut s = Self {
            chans: (0..channels.clamp(1, 2)).map(|_| CircuitChannel::new(&netlist, sample_rate)).collect(),
            settings: RcaBa6aSettings { input: -1.0, output: -1.0, mode: Mode::Off, bias: -1.0 },
            rest_gain: tables().small_gain(0.0),
        };
        s.set(&RcaBa6aSettings::default());
        s
    }

    pub fn channels(&self) -> usize {
        self.chans.len()
    }

    pub fn set(&mut self, settings: &RcaBa6aSettings) {
        if *settings == self.settings {
            return;
        }
        self.settings = *settings;
        for c in &mut self.chans {
            c.set(settings);
        }
    }

    pub fn reset(&mut self) {
        for c in &mut self.chans {
            c.circuit.reset();
            c.up.reset();
            c.down.reset();
        }
    }

    pub fn reduction(&self, c: usize) -> f64 {
        reduction_db(self.chans[c.min(self.chans.len() - 1)].control, self.rest_gain)
    }

    pub fn control(&self, c: usize) -> f64 {
        self.chans[c.min(self.chans.len() - 1)].control
    }

    pub fn process(&mut self, frame: &mut [f32]) {
        let volts = f64::from(VOLTS_PER_UNIT);
        let n = self.chans.len().min(frame.len());
        let mut out = [0.0; 11];
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let ch = &mut self.chans[c];
            let mut buffer = [0.0f32; 8];
            ch.up.process(&mut buffer, *x);
            for sample in buffer.iter_mut().take(OVERSAMPLING) {
                ch.circuit.step(&[f64::from(*sample) * volts], &mut out);
                *sample = (out[0] / volts) as f32;
                ch.control = out[2];
            }
            *x = ch.down.process(&mut buffer);
        }
    }
}
