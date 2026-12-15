//! The Altec Lansing 436C compressor amplifier (a variable-mu limiter: the 6BC8 pair is the gain element, the 6CG7
//! push-pull the output into T2, the 6AL5 the delayed rectifier whose DC drives the 6BC8s' grids), its circuit in
//! `spice/altec436.cir` (schematic 8192-1, Altec's CP 1/66 manual) and its equations here.
//!
//! # Engine API (the desk's, as the 670's and the LA-2A's)
//!
//! ```ignore
//! let mut u = Altec436::new(sample_rate, channels);   // channels independent units (the 436C is mono)
//! u.set(&Altec436Settings { .. });                    // INPUT GAIN, THRESHOLD, RELEASE (0..1 each); all channels
//! u.process(&mut frame);                              // one sample per channel, in place (a sample of 1 is
//!                                                     // VOLTS_PER_UNIT volts peak: -18 dBFS is +4 dBu)
//! u.reduction(c)                                      // channel c's compression meter (dB, positive)
//! u.latency()                                         // samples the oversampling adds
//! ```
//!
//! The desk's channel strip (`strip_units.rs`) drives such an engine with a `process` per frame of the strip's two
//! channels: its [`CompressorModel::Altec436`](crate::dynamics::CompressorModel::Altec436) maps AMOUNT to
//! [`Altec436Settings::gain`], the strip's threshold to `threshold` (0 dBm to +16 dBm output) and RELEASE to `release`
//! (0.3 to 1.3 s). [`Altec436Circuit`] has the same API and runs the netlist itself (the reference, for the tests).
//!
//! # What is read, what is deduced
//!
//! READ from the schematic and the manual: the topology, the resistors and capacitors of the signal path and the
//! control loop (R3 to R15, C2 to C6, P1 50 k, P2 1 M, P3 25 k), the tube types (6BC8, 6CG7, 6AL5), the voltages printed
//! at rest and under 20 dB of compression, and the specifications (gain 42 dB from a bridged 600 ohm line, 30 to
//! 15000 Hz +-1.5 dB, release 0.3 to 1.3 s, attack 50 ms, threshold 0 to +16 dBm, ratio 2:1 to 4:1, 30 dB of
//! compression, noise 74 dB under +24 dBm). The release time comes out of the schematic (C4 through R12, R9 and P2:
//! 0.30 to 1.30 s), as the manual states it.
//! DEDUCED (ours): the transformers' data (T1's 1:2.4 diff turns from the gain, T2's 8 k to 600 ohms and the cores'
//! inductances and leakages from the band), the 6BC8's curves (no sheet at hand: its sections are fitted to the
//! schematic's voltages), the 6CG7 (the 6FQ7's data it shares), the 6AL5's resistance, the gain pot's taper.
//!
//! # The equations
//!
//! The chain is T1 (a passive network, exact) into the 6BC8 pair (a memoryless map of the grids' differential, by the
//! control line's voltage, solved from the tubes' equations at start), the coupling's high-pass, the 6CG7 pair into T2
//! (a map of the line's voltage and the plates' swing, then T2's network as a shape), and the sidechain: the two
//! plates through C5 and C6 into the 6AL5's cathodes (the delay from THRESHOLD), the diodes into the node A, R12 and C4
//! to the control line, R9 and P2 the release, each sample solved (trapezoid, Newton).
//!
//! NOT modelled: the transformers' core saturation, the 6BC8s' and 6CG7s' grid current, B+'s slow movement under
//! compression (R13 and C8b, 0.1 s), the V1 pair's mismatch.

use std::sync::OnceLock;

use crate::circuit::devices::{REMOTE_TRIODES, TRIODES};
use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};
use crate::tube::Triode;

use super::network::{Network, NetworkFilter, Part};
use super::noise;

pub const NETLIST: &str = include_str!("../../spice/altec436.cir");

/// The circuit runs at this many times the host's rate; the equations at [`EQUATIONS_OVERSAMPLING`]
const OVERSAMPLING: usize = 2;
const EQUATIONS_OVERSAMPLING: usize = 2;
/// The sidechain runs at every this many of the equations' samples
const SIDECHAIN_EVERY: usize = 1;

// The schematic's parts
const P1: f64 = 50e3;
const P2: f64 = 1e6;
const P3: f64 = 25e3;
const R3: f64 = 47e3;
const R5: f64 = 1e6;
const R7: f64 = 220.0;
const R8: f64 = 34.0;
const R9: f64 = 270e3;
const R10: f64 = 220e3;
const R12: f64 = 33e3;
const R13: f64 = 10e3;
const R14: f64 = 7e3;
const R15: f64 = 270e3;
const C2: f64 = 22e-9;
const C4: f64 = 1e-6;
const C5: f64 = 22e-9;
const SUPPLY: f64 = 272.0;
/// The 6AL5's half: its series ohms and the saturation current and emission (the netlist's `.model AL5`)
const R_DIODE: f64 = 700.0;
const DIODE_IS: f64 = 1e-9;
const DIODE_N: f64 = 7.0;
const THERMAL: f64 = 0.025_85;

// The deductions
/// T1's turns, primary to the whole secondary
pub const T1_TURNS: f64 = 2.4;
/// T2's turns, a half of the primary to the secondary, and the load a half sees (the line's 600 ohms and the
/// secondary's 8, referred, twice (both halves' currents flow in the secondary: R_pp / 2), with the primary's 100 ohms)
const T2_HALF: f64 = 1.826;
const T2_LOAD: f64 = 4154.0;
/// The line's volts per ampere of the halves' differential current
const T2_LINE: f64 = 2191.0;

/// The 6CG7 grids' conduction: the contact potential (V), the source resistance of the 6BC8 plates they see (ohms)
/// and the grid's own (the share of an excess that stays on the grid)
const GRID_CONTACT: f64 = 0.4;
const GRID_SOURCE: f64 = 7.5e3;
const GRID_RATIO: f64 = 0.17;

/// The equations' gain trim against the circuit (a fit: -0.6 dB, the two stages' loadings the tables leave out)
const OUTPUT_TRIM: f64 = 0.933;

/// The unit's noise: 74 dB under its rated +24 dBm, over the audio band (20 kHz taken)
pub const NOISE_DBU: f64 = -50.0;
const NOISE_BAND: f64 = 20000.0;

/// The control line's rows (V below zero, one a row) and the grid differentials the maps cover
const CONTROL_ROWS: usize = 46;
const G1_POINTS: usize = 129;
const G1_SPAN: f64 = 64.0;
const G2_POINTS: usize = 193;
const G2_SPAN: f64 = 96.0;

/// The unit's controls, each 0 to 1 (the dial's rotation)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Altec436Settings {
    /// INPUT GAIN: the ganged 50 k pots' attenuation (0: all the way down; 1: full gain, 42 dB)
    pub gain: f64,
    /// THRESHOLD: P3, 0 (counterclockwise: compression from 0 dBm, 2:1) to 1 (from +16 dBm, 4:1)
    pub threshold: f64,
    /// RELEASE: P2, 0 (0.3 s) to 1 (1.3 s)
    pub release: f64,
}

impl Default for Altec436Settings {
    /// Gain for some 10 dB of compression from a +4 dBu input at the lowest threshold (the manual: "average level
    /// material is set for 10 to 15 dB of compression"), the threshold at its lowest, the release in the middle
    fn default() -> Self {
        Self { gain: 0.72, threshold: 0.0, release: 0.5 }
    }
}

/// The gain pot's fraction of the winding at the grid for a rotation: an audio taper, 50 dB over the travel (ours:
/// the manual gives only the maximum gain)
pub fn gain_fraction(rotation: f64) -> f64 {
    let r = rotation.clamp(0.0, 1.0);
    if r <= 0.0 { 0.0 } else { crate::math::pow(10.0, -(1.0 - r) * 2.5) }
}

/// Ohms of the pot's two parts for a wiper fraction @p x from the winding's end: (end to wiper, wiper to centre)
fn pot_parts(x: f64) -> (f64, f64) {
    (((1.0 - x) * P1).max(1.0), (x * P1).max(1.0))
}

/// THRESHOLD's pot: (end to wiper, wiper to ground) for a rotation (the wiper from the ground end)
fn threshold_parts(t: f64) -> (f64, f64) {
    (((1.0 - t) * P3).max(1.0), (t * P3).max(1.0))
}

/// RELEASE's ohms
fn release_ohms(r: f64) -> f64 {
    (r.clamp(0.0, 1.0) * P2).max(1.0)
}

// ---------------------------------------------------------------------------------------------------------------
// The tubes
// ---------------------------------------------------------------------------------------------------------------

/// A remote-cutoff triode: Koren's sections in parallel
#[derive(Clone, Debug)]
struct Remote {
    sections: Vec<Triode>,
}

impl Remote {
    fn named(name: &str) -> Self {
        let (_, t, s) = REMOTE_TRIODES.iter().find(|(n, ..)| *n == name).expect("a known tube");
        Self { sections: s.iter().map(|&(mu, kg1)| Triode { mu, kg1, ..*t }).collect() }
    }

    /// (current, d/dvgk, d/dvpk)
    fn current(&self, vgk: f64, vpk: f64) -> (f64, f64, f64) {
        let mut sum = (0.0, 0.0, 0.0);
        for t in &self.sections {
            let c = t.plate_current(vgk, vpk);
            sum = (sum.0 + c.value, sum.1 + c.by_grid, sum.2 + c.by_plate);
        }
        sum
    }
}

fn triode(name: &str) -> Triode {
    TRIODES.iter().find(|(n, _)| *n == name).expect("a known tube").1
}

/// Newton on @p f (value, derivative) from @p x, @p n iterations, kept in [lo, hi]
fn newton(mut x: f64, lo: f64, hi: f64, n: usize, mut f: impl FnMut(f64) -> (f64, f64)) -> f64 {
    for _ in 0..n {
        let (v, d) = f(x);
        if d.abs() < 1e-30 {
            break;
        }
        let next = (x - v / d).clamp(lo, hi);
        if (next - x).abs() < 1e-13 * (1.0 + x.abs()) {
            return next;
        }
        x = next;
    }
    x
}

/// The 6AL5's half and its series resistance: i(v) by Newton on the diode equation
fn diode_current_exact(v: f64) -> f64 {
    let nv = DIODE_N * THERMAL;
    if v <= -1.0 {
        return -DIODE_IS;
    }
    // v = R i + nv ln(1 + i / Is)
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

/// The diode's table: current by the voltage across anode and cathode (piecewise linear: fine where the exponential
/// bends, coarse where it is a resistor)
#[derive(Debug)]
struct DiodeTable {
    fine: Vec<f64>,
    coarse: Vec<f64>,
}

impl DiodeTable {
    const LOW: f64 = -1.0;
    const KNEE: f64 = 4.0;
    const FINE_STEP: f64 = 0.004;
    const COARSE_STEP: f64 = 0.25;
    const TOP: f64 = 80.0;

    fn new() -> Self {
        let nf = ((Self::KNEE - Self::LOW) / Self::FINE_STEP) as usize + 2;
        let nc = ((Self::TOP - Self::KNEE) / Self::COARSE_STEP) as usize + 2;
        Self {
            fine: (0..nf).map(|k| diode_current_exact(Self::LOW + k as f64 * Self::FINE_STEP)).collect(),
            coarse: (0..nc).map(|k| diode_current_exact(Self::KNEE + k as f64 * Self::COARSE_STEP)).collect(),
        }
    }

    /// (current, conductance) at @p v volts
    #[inline]
    fn at(&self, v: f64) -> (f64, f64) {
        if v <= Self::LOW {
            return (-DIODE_IS, 0.0);
        }
        let (tab, x, step) = if v < Self::KNEE {
            (&self.fine, (v - Self::LOW) * (1.0 / Self::FINE_STEP), Self::FINE_STEP)
        } else {
            let x = ((v - Self::KNEE) * (1.0 / Self::COARSE_STEP)).min(((Self::TOP - Self::KNEE) / Self::COARSE_STEP) - 1.0);
            (&self.coarse, x, Self::COARSE_STEP)
        };
        let k = x as usize;
        let t = x - k as f64;
        let (a, b) = (tab[k], tab[k + 1]);
        (a + t * (b - a), (b - a) / step)
    }
}

/// The equations' maps, solved once from the tubes' equations (shared by every instance)
#[derive(Debug)]
struct Tables {
    /// The 6BC8 pair's plates' differential (V) for the grids' differential (0 to G1_SPAN), by control row
    map1: Vec<f64>,
    /// The pair's small-signal gain (plates' differential over grids', signed) by row, and B1 (V)
    gain1: Vec<f64>,
    b1: Vec<f64>,
    /// The 6CG7 pair: the line's volts and a plate's swing for the grids' differential (0 to G2_SPAN)
    line: Vec<f64>,
    plate: Vec<f64>,
    diodes: DiodeTable,
}

static TABLES: OnceLock<Tables> = OnceLock::new();

fn tables() -> &'static Tables {
    TABLES.get_or_init(Tables::build)
}

impl Tables {
    fn build() -> Self {
        let v1 = Remote::named("6BC8");
        let rac = 1.0 / (1.0 / R3 + 1.0 / R5);
        let mut map1 = vec![0.0; CONTROL_ROWS * G1_POINTS];
        let mut gain1 = vec![0.0; CONTROL_ROWS];
        let mut b1 = vec![0.0; CONTROL_ROWS];
        for row in 0..CONTROL_ROWS {
            let c = -(row as f64);
            // a side's quiescent current: I = f(c - 2 R8 I, B1 - R3 I - 2 R8 I), B1 = SUPPLY - 2 R13 I
            let iq = newton(1e-3, 0.0, 0.05, 80, |i| {
                let (v, dg, dp) = v1.current(c - 2.0 * R8 * i, SUPPLY - 2.0 * R13 * i - R3 * i - 2.0 * R8 * i);
                (i - v, 1.0 - dg * (-2.0 * R8) - dp * (-2.0 * R13 - R3 - 2.0 * R8))
            });
            b1[row] = SUPPLY - 2.0 * R13 * iq;
            let vq = b1[row] - R3 * iq;
            let top = vq + rac * iq;
            for j in 0..G1_POINTS {
                let gd = G1_SPAN * j as f64 / (G1_POINTS - 1) as f64;
                let mut vk = 2.0 * R8 * iq;
                let mut sides = [iq, iq];
                for _ in 0..6 {
                    for (s, g) in [0.5 * gd, -0.5 * gd].into_iter().enumerate() {
                        sides[s] = newton(sides[s], 0.0, 0.1, 40, |i| {
                            let (v, _, dp) = v1.current(c + g - vk, top - rac * i - vk);
                            (i - v, 1.0 + rac * dp)
                        });
                    }
                    vk = R8 * (sides[0] + sides[1]);
                }
                map1[row * G1_POINTS + j] = -rac * (sides[0] - sides[1]);
            }
            gain1[row] = (map1[row * G1_POINTS + 1] - map1[row * G1_POINTS]) / (G1_SPAN / (G1_POINTS - 1) as f64);
        }
        // The 6CG7 pair
        let v2 = triode("6CG7");
        let rdc = 101.0;
        let iq = newton(5e-3, 0.0, 0.05, 80, |i| {
            let vk = 2.0 * R7 * i;
            let vp = SUPPLY - R14 * 2.0 * i - rdc * i - vk;
            let c = v2.plate_current(-vk, vp);
            (i - c.value, 1.0 - c.by_grid * (-2.0 * R7) - c.by_plate * (-R14 * 2.0 - rdc - 2.0 * R7))
        });
        let vpg = SUPPLY - R14 * 2.0 * iq - rdc * iq;
        let mut line = vec![0.0; G2_POINTS];
        let mut plate = vec![0.0; G2_POINTS];
        let mut sides = [iq, iq];
        for j in 0..G2_POINTS {
            let gd = G2_SPAN * j as f64 / (G2_POINTS - 1) as f64;
            let mut vk = 2.0 * R7 * iq;
            for _ in 0..12 {
                // Newton on (Ia, Ib): a's plate sits at vpg + vA, b's at vpg - vA, vA = -Z (Ia - Ib) / 2
                for _ in 0..40 {
                    let d = 0.5 * (sides[0] - sides[1]);
                    let va = -T2_LOAD * d;
                    let ca = v2.plate_current(0.5 * gd - vk, vpg + va - vk);
                    let cb = v2.plate_current(-0.5 * gd - vk, vpg - va - vk);
                    let f = [sides[0] - ca.value, sides[1] - cb.value];
                    let h = 0.5 * T2_LOAD;
                    let (j00, j01) = (1.0 + ca.by_plate * h, -ca.by_plate * h);
                    let (j10, j11) = (-cb.by_plate * h, 1.0 + cb.by_plate * h);
                    let det = j00 * j11 - j01 * j10;
                    let (da, db) = ((f[0] * j11 - j01 * f[1]) / det, (j00 * f[1] - j10 * f[0]) / det);
                    sides[0] = (sides[0] - da).clamp(0.0, 0.2);
                    sides[1] = (sides[1] - db).clamp(0.0, 0.2);
                    if da.abs() + db.abs() < 1e-13 {
                        break;
                    }
                }
                vk = R7 * (sides[0] + sides[1]);
            }
            let d = 0.5 * (sides[0] - sides[1]);
            line[j] = T2_LINE * d;
            plate[j] = -T2_LOAD * d;
        }
        Self { map1, gain1, b1, line, plate, diodes: DiodeTable::new() }
    }

    /// The stage 1 map at control (V, negative) for the grids' differential @p g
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

    /// B1 (V) at control
    #[inline]
    fn b1_at(&self, control: f64) -> f64 {
        let r = (-control).clamp(0.0, (CONTROL_ROWS - 1) as f64 - 1e-9);
        let k = r as usize;
        self.b1[k] + (r - k as f64) * (self.b1[k + 1] - self.b1[k])
    }

    /// The pair's small-signal gain (magnitude) at control
    fn small_gain(&self, control: f64) -> f64 {
        let r = (-control).clamp(0.0, (CONTROL_ROWS - 1) as f64 - 1e-9);
        let k = r as usize;
        let t = r - k as f64;
        (self.gain1[k] + t * (self.gain1[k + 1] - self.gain1[k])).abs()
    }
}

/// An odd function's table (nodes from 0, @p inv_step per volt), cubic (Catmull-Rom) between them, held past the end
#[inline]
fn odd_cubic(tab: &[f64], inv_step: f64, x: f64) -> f64 {
    let ax = x.abs();
    let u = ax * inv_step;
    let last = tab.len() - 1;
    if u >= last as f64 {
        return tab[last].copysign(x);
    }
    let k = u as usize;
    let t = u - k as f64;
    let p0 = if k == 0 { -tab[1] } else { tab[k - 1] };
    let (p1, p2) = (tab[k], tab[k + 1]);
    let p3 = if k + 2 <= last { tab[k + 2] } else { tab[last] };
    let y = p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)));
    // (an odd function: the sign of x, the magnitude's table value)
    if x < 0.0 { -y } else { y }
}

// ---------------------------------------------------------------------------------------------------------------
// The linear parts
// ---------------------------------------------------------------------------------------------------------------

/// T1 and the INPUT GAIN pots' load, referred to the secondary's whole winding: its source the primary's voltage
/// times [`T1_TURNS`]; the output the voltage across the pots (their wipers take a fraction)
fn t1_network() -> Network {
    let n2 = T1_TURNS * T1_TURNS;
    let mut n = Network::new(6, 1, 5);
    n.add(1, 2, Part::R(1000.0 * n2));
    n.add(2, 3, Part::L(60e-3 * n2));
    n.add(3, 0, Part::L(120.0 * n2));
    n.add(3, 0, Part::R(200e3 * n2));
    n.add(3, 4, Part::R(2.4e3));
    n.add(4, 5, Part::L(80e-3));
    n.add(4, 5, Part::R(40e3));
    n.add(5, 0, Part::R(2.0 * P1));
    n
}

/// T2 on the line's side: the tubes' differential resistance (2 rp, referred), its primary's resistance and leakage,
/// the magnetizing inductance and core loss, the secondary's resistance, the 600 ohm line
fn t2_network() -> Network {
    let n2 = (2.0 * T2_HALF) * (2.0 * T2_HALF);
    let mut n = Network::new(6, 1, 5);
    n.add(1, 2, Part::R(15.2e3 / n2));
    n.add(2, 3, Part::R(200.0 / n2));
    n.add(3, 4, Part::L(50e-3 / n2));
    n.add(4, 0, Part::L(120.0 / n2));
    n.add(4, 0, Part::R(150e3 / n2));
    n.add(4, 5, Part::R(8.0));
    n.add(5, 0, Part::R(600.0));
    n
}

// ---------------------------------------------------------------------------------------------------------------
// The equations
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug)]
struct Chan {
    t1: NetworkFilter,
    t2: NetworkFilter,
    /// The coupling's high-pass state (the capacitor's, volts)
    coupling: [f64; 2],
    up: Upsampler<1>,
    down: Downsampler<1>,
    noise: noise::Noise,
    /// Sidechain: the control line (G), the node A, the cathodes, and the capacitors' last (voltage, current)
    control: f64,
    a: f64,
    cathode: [f64; 2],
    c56: [(f64, f64); 2],
    /// C4's history term for the next sample, and its current
    c4: (f64, f64),
    /// B1 (V): the supply behind R13 and C8b, which rises as the 6BC8s' current falls (and with it the delay)
    b1: f64,
}

impl Chan {
    fn new(rate: f64, os_rate: f64, seed: u64) -> Self {
        let mut t1 = NetworkFilter::new(os_rate);
        t1.set(&t1_network());
        let mut t2 = NetworkFilter::new(os_rate);
        t2.set(&t2_network());
        Self {
            t1,
            t2,
            coupling: [0.0; 2],
            up: Upsampler::new(rate as f32),
            down: Downsampler::new(rate as f32),
            noise: noise::Noise::new(seed ^ noise::SALT),
            control: 0.0,
            a: 0.0,
            cathode: [0.0; 2],
            c56: [(0.0, 0.0); 2],
            c4: (0.0, 0.0),
            b1: 0.0,
        }
    }

    /// At rest: the cathodes at the delay, C5 and C6 charged to it
    fn rest(&mut self, delay: f64, b1: f64) {
        self.b1 = b1;
        self.t1.reset();
        self.t2.reset();
        self.coupling = [0.0; 2];
        self.up.reset();
        self.down.reset();
        self.noise.reset();
        self.control = 0.0;
        self.a = 0.0;
        self.cathode = [delay * b1; 2];
        self.c56 = [(-delay * b1, 0.0); 2];
        self.c4 = (0.0, 0.0);
    }
}

/// An Altec 436C, its equations (what plays)
#[derive(Debug)]
pub struct Altec436 {
    chans: Vec<Chan>,
    settings: Altec436Settings,
    /// The sidechain's parts at the settings
    wiper_fraction: f64,
    /// The delay per volt of B1
    delay: f64,
    r_cathode: f64,
    r_release: f64,
    mid_gain: f64,
    noise_sigma: f64,
    /// The coupling's smoothing per OS sample
    coupling_k: f64,
    /// The 6CG7 grids' conduction: the cathode's voltage plus a contact potential, the capacitor's charge per sample
    grid_limit: f64,
    grid_charge: f64,
    b1_k: f64,
    // trapezoid conductances: 2 C / T
    gc5: f64,
    gc4: f64,
    rest_gain: f64,
}

impl Altec436 {
    /// @p channels independent units (the 436C is mono) at @p sample_rate. Builds the shared tables on its first call
    /// (some tens of ms): never on the audio thread
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let t = tables();
        let os_rate = sample_rate * EQUATIONS_OVERSAMPLING as f64;
        let side_rate = os_rate / SIDECHAIN_EVERY as f64;
        let channels = channels.clamp(1, 2);
        let mid_gain = {
            let (re, im) = t2_network().response(1000.0);
            (re * re + im * im).sqrt()
        };
        let mut s = Self {
            chans: (0..channels).map(|c| Chan::new(sample_rate, os_rate, 0x436 + c as u64)).collect(),
            settings: Altec436Settings { gain: -1.0, threshold: -1.0, release: -1.0 },
            wiper_fraction: 1.0,
            delay: 0.0,
            r_cathode: R10,
            r_release: R9,
            mid_gain,
            noise_sigma: noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
            coupling_k: 1.0 - crate::math::exp(-1.0 / (os_rate * C2 * (R5 + 40e3))),
            b1_k: 1.0 - crate::math::exp(-1.0 / (side_rate * R13 * 10e-6)),
            grid_limit: v2_quiescent().1 + GRID_CONTACT,
            grid_charge: (1.0 / (os_rate * GRID_SOURCE * C2)).min(1.0),
            gc5: 2.0 * C5 * side_rate,
            gc4: 2.0 * C4 * side_rate,
            rest_gain: t.small_gain(0.0),
        };
        s.set(&Altec436Settings::default());
        s.reset();
        s
    }

    pub fn channels(&self) -> usize {
        self.chans.len()
    }

    pub fn set(&mut self, settings: &Altec436Settings) {
        if *settings == self.settings {
            return;
        }
        self.settings = *settings;
        self.wiper_fraction = gain_fraction(settings.gain);
        let (top, bottom) = threshold_parts(settings.threshold);
        self.delay = bottom / (R15 + P3);
        let thevenin = bottom * (R15 + top) / (bottom + R15 + top);
        self.r_cathode = R10 + thevenin;
        self.r_release = R9 + release_ohms(settings.release);
    }

    pub fn reset(&mut self) {
        let (d, b1) = (self.delay, tables().b1[0]);
        self.chans.iter_mut().for_each(|c| c.rest(d, b1));
    }

    /// Channel @p c's compression meter (dB, positive): the 6BC8s' gain at the control line against rest
    pub fn reduction(&self, c: usize) -> f64 {
        reduction_db(self.chans[c.min(self.chans.len() - 1)].control, self.rest_gain)
    }

    /// Channel @p c's control line (V, negative when compressing)
    pub fn control(&self, c: usize) -> f64 {
        self.chans[c.min(self.chans.len() - 1)].control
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
        let (gc5, gc4) = (self.gc5, self.gc4);
        let (g10, g12) = (1.0 / self.r_cathode, 1.0 / R12);
        let a12 = g12 / (g12 + gc4);
        let inv_c = 1.0 / (gc5 + g10);
        let rr = 1.0 / self.r_release;
        let (inv2, inv1) = ((G2_POINTS - 1) as f64 / G2_SPAN, 1.0);
        let _ = inv1;
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let ch = &mut self.chans[c];
            let mut buffer = [0.0f32; 8];
            ch.up.process(&mut buffer, *x);
            for (k, sample) in buffer.iter_mut().take(EQUATIONS_OVERSAMPLING).enumerate() {
                let vin = f64::from(*sample) * volts;
                // T1 into the grids' differential, the 6BC8 pair at the control line
                let g1 = ch.t1.process_fixed::<3>(vin * T1_TURNS) * self.wiper_fraction;
                let p1 = t.plates1(ch.control, g1);
                // the coupling's high-pass into the 6CG7s' grids
                // (each 6CG7 grid conducts above the cathode's voltage: its current through the 6BC8's plate resistance
                // charges the coupling capacitor, the stage's blocking)
                let mut g = [0.0; 2];
                for (k, u) in [0.5 * p1, -0.5 * p1].into_iter().enumerate() {
                    ch.coupling[k] += self.coupling_k * (u - ch.coupling[k]);
                    let mut vg = u - ch.coupling[k];
                    let over = vg - self.grid_limit;
                    if over > 0.0 {
                        let charge = over * (1.0 - GRID_RATIO);
                        ch.coupling[k] += charge * self.grid_charge;
                        vg = self.grid_limit + over * GRID_RATIO;
                    }
                    g[k] = vg;
                }
                let g2 = g[0] - g[1];
                let line = odd_cubic(&t.line, inv2, g2);
                let plate = odd_cubic(&t.plate, inv2, g2);
                let y = ch.t2.process_fixed::<2>(line) / self.mid_gain;
                *sample = ((y * OUTPUT_TRIM) / volts) as f32;
                if k % SIDECHAIN_EVERY != SIDECHAIN_EVERY - 1 {
                    continue;
                }
                ch.b1 += self.b1_k * (t.b1_at(ch.control) - ch.b1);
                let delay = ch.b1 * self.delay;
                // The sidechain: the plates' swing (each plate's, the two in opposition)
                let pa = [plate, -plate];
                let h4 = ch.c4.0;
                let hist = [gc5 * ch.c56[0].0 + ch.c56[0].1, gc5 * ch.c56[1].0 + ch.c56[1].1];
                let mut a = ch.a;
                let mut cath = ch.cathode;
                for _ in 0..8 {
                    // node A: R9 and P2 to ground, R12 to G (C4 on G), the two diodes' currents out of it
                    let g_node = (g12 * a + h4) / (g12 + gc4);
                    let mut rhs = a * rr + (a - g_node) * g12;
                    let mut schur = rr + g12 * (1.0 - a12);
                    let mut next = cath;
                    let mut conducting = false;
                    for k in 0..2 {
                        // (the cathode without the diode; below -0.5 V across it the diode's current is under a
                        // nanoampere: off)
                        let lin = (gc5 * pa[k] - hist[k] + g10 * delay) * inv_c;
                        if a - lin < -0.5 {
                            next[k] = lin;
                            continue;
                        }
                        conducting = true;
                        let mut ck = cath[k];
                        for _ in 0..6 {
                            let (i, g) = t.diodes.at(a - ck);
                            let f = gc5 * (pa[k] - ck) - hist[k] + i - g10 * (ck - delay);
                            let step = f / (-gc5 - g - g10);
                            ck -= step;
                            if step.abs() < 1e-6 {
                                break;
                            }
                        }
                        next[k] = ck;
                        let (i, g) = t.diodes.at(a - ck);
                        rhs += i;
                        schur += g * (1.0 - g / (gc5 + g + g10));
                    }
                    let step = rhs / schur;
                    a -= step;
                    cath = next;
                    // (with both diodes off the equations are linear: that step is exact)
                    if !conducting || step.abs() < 1e-5 {
                        break;
                    }
                }
                ch.a = a;
                ch.cathode = cath;
                for k in 0..2 {
                    let v = pa[k] - cath[k];
                    ch.c56[k] = (v, gc5 * v - hist[k]);
                }
                let g_node = (g12 * a + h4) / (g12 + gc4);
                let i4 = gc4 * g_node - h4;
                ch.c4 = (gc4 * g_node + i4, i4);
                ch.control = g_node;
            }
            // (the unit's own noise at the output, at the host's rate: the band the manual measured it over)
            *x = ch.down.process(&mut buffer) + (ch.noise.sample() * self.noise_sigma / volts) as f32;
        }
    }
}

/// The gain reduction (dB) at a control line's voltage, against the gain at rest
fn reduction_db(control: f64, rest_gain: f64) -> f64 {
    let t = tables();
    (20.0 * crate::math::log10(rest_gain / t.small_gain(control).max(1e-9))).max(0.0)
}

// ---------------------------------------------------------------------------------------------------------------
// The reference: the netlist itself
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug)]
struct CircuitChannel {
    circuit: Circuit,
    gain: [ResistorId; 4],
    threshold: [ResistorId; 2],
    release: ResistorId,
    up: Upsampler<1>,
    down: Downsampler<1>,
    control: f64,
}

impl CircuitChannel {
    fn new(netlist: &Netlist, rate: f64) -> Self {
        let mut circuit = Circuit::new(netlist, rate * OVERSAMPLING as f64).expect("altec436.cir solves");
        let r = |n: &str| circuit.resistor(n).unwrap_or_else(|| panic!("{n}"));
        let gain = ["RP1a", "RP1b", "RP1c", "RP1d"].map(r);
        let threshold = ["RP3a", "RP3b"].map(r);
        let release = r("RP2");
        circuit.settle(&[0.0]).expect("the 436C's operating point");
        Self {
            circuit,
            gain,
            threshold,
            release,
            up: Upsampler::new(rate as f32),
            down: Downsampler::new(rate as f32),
            control: 0.0,
        }
    }

    fn set(&mut self, s: &Altec436Settings) {
        let (a, b) = pot_parts(gain_fraction(s.gain));
        for ids in [&self.gain[..2], &self.gain[2..]] {
            self.circuit.set_resistance(ids[0], a);
            self.circuit.set_resistance(ids[1], b);
        }
        let (top, bottom) = threshold_parts(s.threshold);
        self.circuit.set_resistance(self.threshold[0], top);
        self.circuit.set_resistance(self.threshold[1], bottom);
        self.circuit.set_resistance(self.release, release_ohms(s.release));
    }
}

/// An Altec 436C, its netlist solved at each sample: the reference
#[derive(Debug)]
pub struct Altec436Circuit {
    chans: Vec<CircuitChannel>,
    settings: Altec436Settings,
    rest_gain: f64,
}

impl Altec436Circuit {
    /// Allocates and solves operating points: never on the audio thread
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let netlist = Netlist::parse(NETLIST).expect("altec436.cir parses");
        let mut s = Self {
            chans: (0..channels.clamp(1, 2)).map(|_| CircuitChannel::new(&netlist, sample_rate)).collect(),
            settings: Altec436Settings { gain: -1.0, threshold: -1.0, release: -1.0 },
            rest_gain: tables().small_gain(0.0),
        };
        s.set(&Altec436Settings::default());
        s
    }

    pub fn channels(&self) -> usize {
        self.chans.len()
    }

    pub fn set(&mut self, settings: &Altec436Settings) {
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
        let mut out = [0.0; 8];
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

/// The 6CG7 pair's quiescent point: (a side's current, the cathode's voltage, the plates' voltage to ground)
fn v2_quiescent() -> (f64, f64, f64) {
    let v2 = triode("6CG7");
    let rdc = 101.0;
    let iq = newton(5e-3, 0.0, 0.05, 80, |i| {
        let vk = 2.0 * R7 * i;
        let vp = SUPPLY - R14 * 2.0 * i - rdc * i - vk;
        let c = v2.plate_current(-vk, vp);
        (i - c.value, 1.0 - c.by_grid * (-2.0 * R7) - c.by_plate * (-R14 * 2.0 - rdc - 2.0 * R7))
    });
    (iq, 2.0 * R7 * iq, SUPPLY - R14 * 2.0 * iq - rdc * iq)
}
