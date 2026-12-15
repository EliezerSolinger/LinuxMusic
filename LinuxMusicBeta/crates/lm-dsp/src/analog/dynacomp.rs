//! The MXR Dyna Comp by its equations; `spice/dynacomp.cir` is the reference circuit (the schematic and values of Kroening,
//! Dempwolf and Zoelzer's DAFx-11 analysis of the 1975 unit, the CA3080 written out in its transistors) and ngspice runs it
//! as the A/B (`tests/spice_ab.rs`).
//!
//! The signal's way, at twice the rate: the input buffer Q1 (its base's coupling C3 R6 into R7 and the base's resistance,
//! a passive network, [`NetworkFilter`]) and the two inputs of the OTA, one flat and one behind the 2 k trimmer and the
//! R5 C1 C5 network (two more outputs of one network: the OTA's input is their difference); the OTA's law, the pair's
//! tanh with the tail current Iabc and the mirrors' base-current errors; the output's node, R8 and C4 with Q2's base, and
//! Q2 itself (an emitter follower on R13 and the output's coupling C9, a phase splitter into R12), the two together a
//! 2 x 2 Newton's solve of their exponentials and capacitors at each sample; the two peak detectors (C8 and C7 into a
//! diode clamp, the resistor and the base-emitter junction of Q5 and Q4, each a scalar Newton), whose collector
//! currents discharge C10 against R14; and Q3, SENS and R11, which turn C10's volts into Iabc (the log of the
//! mirror's diode and transistor and of Q3's base-emitter). Iabc follows C10 with a sample's delay: the loop's
//! bandwidth is far under the rate.
//!
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output (an instrument's signal).

use super::network::{Network, NetworkFilter, Part};
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
/// The oversampling of the normal mode (the low-latency mode runs at the host's rate)
const OVERSAMPLING: usize = 2;

// The parts (the pedal's, `spice/dynacomp.cir`)
const VCC: f64 = 9.0;
const R9: f64 = 56e3;
const R10: f64 = 27e3;
const VBIAS: f64 = VCC * R10 / (R9 + R10);
const C3: f64 = 10e-9;
const R6: f64 = 10e3;
const R7: f64 = 1e6;
const R1: f64 = 10e3;
const C2: f64 = 1e-6;
const R3: f64 = 1e6;
const RP: f64 = 1e3;
const R2: f64 = 470e3;
const R4: f64 = 1e6;
const R5: f64 = 15e3;
const C1: f64 = 10e-9;
const C5: f64 = 1e-6;
const R8: f64 = 150e3;
const C4: f64 = 1e-9;
const R12: f64 = 10e3;
const R13: f64 = 10e3;
const C9: f64 = 50e-9;
const R15: f64 = 10e3;
const VOL_POT: f64 = 47e3;
const C8: f64 = 10e-9;
const R17: f64 = 1e6;
const C7: f64 = 10e-9;
const R16: f64 = 1e6;
const R14: f64 = 150e3;
const C10: f64 = 10e-6;
const R11: f64 = 27e3;
const SENS_POT: f64 = 470e3;

/// The thermal voltage at 27 C (ngspice's)
const VT: f64 = 0.025_864_1;
/// The 2N3904's (the circuit's model): saturation current, forward beta
const IS3904: f64 = 6.7e-15;
const BF3904: f64 = 300.0;
/// The CA3080's NPN (pair, tail mirror) and PNP (output mirror) transistors
const IS_NPN: f64 = 1e-14;
const BF_NPN: f64 = 300.0;
const BF_PNP: f64 = 100.0;
/// The 1N914: its saturation current and emission times the thermal voltage
const IS_DIODE: f64 = 2.52e-9;
const NVT_DIODE: f64 = 1.752 * VT;

/// The mirrors' ratios: base currents steal 2 / beta of the reference
const MIRROR_NPN: f64 = BF_NPN / (BF_NPN + 2.0);
const MIRROR_PNP: f64 = BF_PNP / (BF_PNP + 2.0);
/// The pair's collector current over its emitter's
const ALPHA: f64 = BF_NPN / (BF_NPN + 1.0);
/// The OTA's differential input resistance is far over the trimmer's 2 k; Q1's emitter load, for the base's resistance
const E1_LOAD: f64 = 7e3;
/// The sensing resistor in front of Q1's load (ohms): so small that its drop is not a part of the circuit
const SENSE: f64 = 0.1;

/// The pedal's two knobs, 0 to 1, and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynaCompSettings {
    /// The OUTPUT pot (the 47 k, audio taper)
    pub output: f64,
    /// The SENSITIVITY pot (the 470 k in the Iabc's way, linear: 1 is the pot at 0 ohms, the most compression)
    pub sensitivity: f64,
    /// The footswitch: the effect in, or the input as it is (crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for DynaCompSettings {
    fn default() -> Self {
        Self { output: 0.5, sensitivity: 0.5, engaged: true }
    }
}

/// A log (audio) taper pot's fraction of its track at a rotation (0 to 1): 10 % at half way
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

/// The SENS pot's resistance in Iabc's way (ohms)
pub fn sensitivity_ohms(sensitivity: f64) -> f64 {
    SENS_POT * (1.0 - sensitivity.clamp(0.0, 1.0))
}

/// Q1's emitter current at rest (A): the base's bias through R7 with the base current's drop
fn q1_emitter_current() -> f64 {
    let mut ie = 0.2e-3;
    for _ in 0..40 {
        let vbe = VT * crate::math::log(ie / IS3904 / (1.0 + 1.0 / BF3904) + 1.0);
        let vb = VBIAS - R7 * ie / (BF3904 + 1.0);
        ie = ((vb - vbe) / R1).max(1e-6);
    }
    ie
}

/// The input network (to Q1's base): C3 and R6 into R7 with the base's resistance
fn input_network() -> Network {
    let ie = q1_emitter_current();
    let base = BF3904 * (VT / ie + E1_LOAD);
    let mut n = Network::new(4, 1, 3);
    n.add(1, 2, Part::C(C3));
    n.add(2, 3, Part::R(R6));
    n.add(3, 0, Part::R(1.0 / (1.0 / R7 + 1.0 / base)));
    n
}

/// From Q1's emitter to the OTA's inputs, for the emitter's deviation as the ideal source at node 1, through a sensing
/// resistor (node 2: its current is the emitter's load, which Q1's exponential needs): R1, C2, R3 and the trimmer's two
/// halves with R2 at its wiper, R4, and R5 with C1 and C5. The outputs are the node 3 (the flat input), 5 (the other) and
/// 2 (the sensing resistor's far end)
fn ota_inputs(output: usize) -> Network {
    let mut n = Network::new(7, 1, output);
    n.add(1, 2, Part::R(SENSE));
    n.add(2, 0, Part::R(R1));
    n.add(2, 3, Part::C(C2));
    n.add(3, 0, Part::R(R3));
    n.add(3, 4, Part::R(RP));
    n.add(4, 5, Part::R(RP));
    n.add(4, 0, Part::R(R2));
    n.add(5, 0, Part::R(R4));
    n.add(5, 6, Part::R(R5));
    n.add(5, 6, Part::C(C1));
    n.add(6, 0, Part::C(C5));
    n
}

/// A trapezoid's companion of a capacitor: its conductance at a step @p dt
#[inline]
fn companion(c: f64, dt: f64) -> f64 {
    2.0 * c / dt
}

/// The solution of the output node at rest (V at Q2's base, V at its emitter, A of its collector), with the OTA's
/// offset current @p offset into it
fn output_rest(offset: f64) -> (f64, f64, f64) {
    let (mut lo, mut hi) = (0.0f64, 2e-3);
    let g = |ic: f64| {
        let vo = VBIAS + R8 * (offset - ic / BF3904);
        vo - VT * crate::math::log(ic / IS3904 + 1.0) - R13 * ic * (1.0 + 1.0 / BF3904)
    };
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if g(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let ic = 0.5 * (lo + hi);
    let vo = VBIAS + R8 * (offset - ic / BF3904);
    (vo, R13 * ic * (1.0 + 1.0 / BF3904), ic)
}

/// 2^(j / 64)
const EXP2_64: [f64; 64] = [1.0, 1.0108892860517005, 1.0218971486541166, 1.0330248790212284, 1.0442737824274138, 1.0556451783605572, 1.0671404006768237, 1.0787607977571199, 1.0905077326652577, 1.102382583307841, 1.1143867425958924, 1.1265216186082418, 1.1387886347566916, 1.1511892299529827, 1.1637248587775775, 1.1763969916502812, 1.189207115002721, 1.202156731452703, 1.215247359980469, 1.22848053610687, 1.241857812073484, 1.255380757024691, 1.2690509571917332, 1.2828700160787783, 1.2968395546510096, 1.3109612115247644, 1.3252366431597413, 1.339667524053303, 1.3542555469368927, 1.3690024229745905, 1.383909881963832, 1.3989796725383112, 1.4142135623730951, 1.42961333839197, 1.4451808069770467, 1.460917794180647, 1.4768261459394993, 1.4929077282912648, 1.5091644275934228, 1.5255981507445384, 1.5422108254079407, 1.559004400237837, 1.5759808451078865, 1.593142151342267, 1.6104903319492543, 1.6280274218573478, 1.645755478153965, 1.6636765803267364, 1.681792830507429, 1.7001063537185235, 1.718619298122478, 1.7373338352737062, 1.7562521603732995, 1.7753764925265212, 1.7947090750031072, 1.8142521755003989, 1.8340080864093424, 1.8539791250833855, 1.8741676341103, 1.8945759815869656, 1.9152065613971474, 1.9360617934922943, 1.9571441241754002, 1.978456026387951];

/// exp (x) to a relative error under 1e-13 for |x| up to 700: 2^(n/64) from a table and a degree-4 series on the rest
/// (the engine's libm exponential is several times slower, and the Newton's solves call it a dozen times a sample)
#[inline]
fn fast_exp(x: f64) -> f64 {
    let x = x.clamp(-700.0, 700.0);
    let n = (x * (64.0 / core::f64::consts::LN_2)).round();
    let r = x - n * (core::f64::consts::LN_2 / 64.0);
    let n = n as i64;
    let p = 1.0 + r * (1.0 + r * (0.5 + r * (1.0 / 6.0 + r * (1.0 / 24.0))));
    let scale = f64::from_bits((((n >> 6) + 1023) as u64) << 52);
    scale * EXP2_64[(n & 63) as usize] * p
}

/// tanh (x) by the exponential (absolute error under 1e-15)
#[inline]
fn fast_tanh(x: f64) -> f64 {
    let e = fast_exp(-2.0 * x.abs());
    ((1.0 - e) / (1.0 + e)).copysign(x)
}

/// exp (u) for a small u (under 1e-3: the series' error under 1e-12)
#[inline]
fn exp_small(u: f64) -> f64 {
    1.0 + u * (1.0 + u * (0.5 + u * (1.0 / 6.0 + u / 24.0)))
}

/// The solution of J x = f for a 3 x 3 (Cramer's rule)
fn solve3(j: &[[f64; 3]; 3], f: &[f64; 3]) -> [f64; 3] {
    let det = |m: &[[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(j);
    let mut x = [0.0; 3];
    for (k, xk) in x.iter_mut().enumerate() {
        let mut m = *j;
        for r in 0..3 {
            m[r][k] = f[r];
        }
        *xk = det(&m) / d;
    }
    x
}

/// Nodes of the Iabc table
const ABC_NODES: usize = 513;
const ABC_MIN: f64 = 1e-9;
const ABC_MAX: f64 = 5e-3;

/// The loop V = I (Rs + R11) + Vbe(Q3) + Vabc written the other way round: C10's volts at log-spaced currents, with the
/// slopes, so that Iabc for a voltage is a cubic Hermite interpolation (the relative error under 1e-8) and no logarithm
#[derive(Debug)]
struct AbcTable {
    volts: Vec<f64>,
    amps: Vec<f64>,
    slope: Vec<f64>,
    hint: usize,
}

impl AbcTable {
    fn new() -> Self {
        Self { volts: vec![0.0; ABC_NODES], amps: vec![0.0; ABC_NODES], slope: vec![0.0; ABC_NODES], hint: 0 }
    }

    fn build(&mut self, sens_total: f64) {
        let ratio = crate::math::exp(crate::math::log(ABC_MAX / ABC_MIN) / (ABC_NODES - 1) as f64);
        let mut i = ABC_MIN;
        for k in 0..ABC_NODES {
            if k == ABC_NODES - 1 {
                i = ABC_MAX;
            }
            let vbe3 = VT * crate::math::log(i * BF3904 / (BF3904 + 1.0) / IS3904 + 1.0);
            let vd = NVT_DIODE * crate::math::log(i / IS_DIODE + 1.0);
            let vq = VT * crate::math::log(i / (1.0 + 2.0 / BF_NPN) / IS_NPN + 1.0);
            self.volts[k] = i * sens_total + vbe3 + vd + vq;
            self.amps[k] = i;
            // dV/dI: the sensing resistance and the log terms' slopes (1 / I of them, almost: the +1 inside the log)
            let dv = sens_total
                + VT * BF3904 / (BF3904 + 1.0) / IS3904 / (i * BF3904 / (BF3904 + 1.0) / IS3904 + 1.0)
                + NVT_DIODE / IS_DIODE / (i / IS_DIODE + 1.0)
                + VT / (1.0 + 2.0 / BF_NPN) / IS_NPN / (i / (1.0 + 2.0 / BF_NPN) / IS_NPN + 1.0);
            self.slope[k] = 1.0 / dv;
            i *= ratio;
        }
        self.hint = 0;
    }

    /// Iabc for C10's volts @p v (the table's ends clamp)
    #[inline]
    fn current(&mut self, v: f64) -> f64 {
        let last = ABC_NODES - 1;
        if v <= self.volts[0] {
            return self.amps[0];
        }
        if v >= self.volts[last] {
            return self.amps[last];
        }
        let mut k = self.hint.min(last - 1);
        while self.volts[k] > v {
            k -= 1;
        }
        while self.volts[k + 1] <= v {
            k += 1;
        }
        self.hint = k;
        let h = self.volts[k + 1] - self.volts[k];
        let t = (v - self.volts[k]) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.amps[k]
            + (t3 - 2.0 * t2 + t) * h * self.slope[k]
            + (-2.0 * t3 + 3.0 * t2) * self.amps[k + 1]
            + (t3 - t2) * h * self.slope[k + 1]
    }
}

/// A peak detector's node as a table: the node's volts and the transistor's collector current for the current that the
/// source side pushes at 0 V (the other way round, drive as a function of the volts, is explicit): a cubic Hermite
/// interpolation, no exponential and no iteration
#[derive(Debug)]
struct DetectTable {
    drive: Vec<f64>,
    volts: Vec<f64>,
    dvolts: Vec<f64>,
    amps: Vec<f64>,
    damps: Vec<f64>,
}

const DETECT_NODES: usize = 1024;
const DETECT_LOW: f64 = -1.0;
const DETECT_HIGH: f64 = 0.8;

impl DetectTable {
    fn new(r: f64, slope: f64) -> Self {
        let mut t = Self { drive: vec![], volts: vec![], dvolts: vec![], amps: vec![], damps: vec![] };
        for k in 0..DETECT_NODES {
            let v = DETECT_LOW + (DETECT_HIGH - DETECT_LOW) * k as f64 / (DETECT_NODES - 1) as f64;
            let ep = crate::math::exp(v / VT);
            let ed = crate::math::exp(-v / NVT_DIODE);
            let ib = IS3904 * (ep - 1.0) / BF3904;
            let id = IS_DIODE * (ed - 1.0);
            let drive = slope * v + v / r + ib - id;
            let ddrive = slope + 1.0 / r + IS3904 * ep / VT / BF3904 + IS_DIODE * ed / NVT_DIODE;
            t.drive.push(drive);
            t.volts.push(v);
            t.dvolts.push(1.0 / ddrive);
            t.amps.push(IS3904 * (ep - 1.0));
            t.damps.push(IS3904 * ep / VT / ddrive);
        }
        t
    }

    /// The node's volts and the collector current for @p drive, or `None` beyond the table
    #[inline]
    fn solve(&self, drive: f64, hint: &mut usize) -> Option<(f64, f64)> {
        let last = DETECT_NODES - 1;
        if drive <= self.drive[0] || drive >= self.drive[last] {
            return None;
        }
        let mut k = (*hint).min(last - 1);
        if self.drive[k] > drive || self.drive[k + 1] <= drive {
            if k > 0 && self.drive[k - 1] <= drive && self.drive[k] > drive {
                k -= 1;
            } else if k + 2 <= last && self.drive[k + 1] <= drive && self.drive[k + 2] > drive {
                k += 1;
            } else {
                k = self.drive.partition_point(|&v| v <= drive).saturating_sub(1).min(last - 1);
            }
        }
        *hint = k;
        let h = self.drive[k + 1] - self.drive[k];
        let t = (drive - self.drive[k]) / h;
        let (t2, t3) = (t * t, t * t * t);
        let (h00, h10, h01, h11) = (2.0 * t3 - 3.0 * t2 + 1.0, (t3 - 2.0 * t2 + t) * h, -2.0 * t3 + 3.0 * t2, (t3 - t2) * h);
        Some((
            h00 * self.volts[k] + h10 * self.dvolts[k] + h01 * self.volts[k + 1] + h11 * self.dvolts[k + 1],
            h00 * self.amps[k] + h10 * self.damps[k] + h01 * self.amps[k + 1] + h11 * self.damps[k + 1],
        ))
    }
}

/// A Dyna Comp, one channel
#[derive(Debug)]
pub struct DynaComp {
    dt: f64,
    input: NetworkFilter,
    flat: NetworkFilter,
    lifted: NetworkFilter,
    load: NetworkFilter,
    // Q1's emitter current at rest (A)
    ie1: f64,
    // Q1's base-emitter volts at the last sample (the Newton's start)
    detect_table: DetectTable,
    detect_hint: usize,
    vbe0: f64,
    vbe1: f64,
    vbe1_prev: f64,
    prev3: [f64; 3],
    prev5: f64,
    // the sensitivity branch: the pot and R11 (ohms), and Iabc (A) with its sample's delay
    sens_total: f64,
    abc: AbcTable,
    iabc: f64,
    // C10's volts and the current (A) that went through it last sample
    v10: f64,
    i10_prev: f64,
    // the output node: Q2's base, its emitter, the capacitor C4's current, C9's voltage and current, C8's and C7's
    vo: f64,
    ve: f64,
    i4: f64,
    vc9: f64,
    i9: f64,
    vcap8: f64,
    i8: f64,
    vx5: f64,
    vcap7: f64,
    i7: f64,
    vx4: f64,
    ratio: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// 2 normally, 1 in the low-latency mode (no half-band filters, half the Newton solves)
    os: usize,
    engaged: f32,
    step: f32,
    settings: DynaCompSettings,
}

impl DynaComp {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        Self::with_low_latency(sample_rate, false)
    }

    /// The low-latency mode runs at the host's rate (1x instead of 2x): no half-band filters and half the solves, at the
    /// cost of the aliasing the OTA's tanh and the diodes make at 1x
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        let os = if low_latency { 1 } else { OVERSAMPLING };
        let rate = sample_rate * os as f64;
        let dt = 1.0 / rate;
        let mut input = NetworkFilter::new(rate);
        input.set(&input_network());
        let mut flat = NetworkFilter::new(rate);
        flat.set(&ota_inputs(3));
        let mut lifted = NetworkFilter::new(rate);
        lifted.set(&ota_inputs(5));
        let mut load = NetworkFilter::new(rate);
        load.set(&ota_inputs(2));
        let mut d = Self {
            dt: 1.0 / rate,
            os,
            input,
            flat,
            lifted,
            load,
            ie1: q1_emitter_current(),
            detect_table: DetectTable::new(R17, {
                let g8 = companion(C8, dt);
                g8 / (1.0 + R12 * g8)
            }),
            detect_hint: 0,
            vbe0: VT * crate::math::log(q1_emitter_current() / (IS3904 * (1.0 + 1.0 / BF3904)) + 1.0),
            vbe1: 0.0,
            vbe1_prev: 0.0,
            prev3: [0.0; 3],
            prev5: 0.0,
            sens_total: 0.0,
            abc: AbcTable::new(),
            iabc: 0.0,
            v10: VCC,
            i10_prev: 0.0,
            vo: 0.0,
            ve: 0.0,
            i4: 0.0,
            vc9: 0.0,
            i9: 0.0,
            vcap8: 0.0,
            i8: 0.0,
            vx5: 0.0,
            vcap7: 0.0,
            i7: 0.0,
            vx4: 0.0,
            ratio: 0.5,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: DynaCompSettings { output: -1.0, sensitivity: -1.0, engaged: true },
        };
        d.set(&DynaCompSettings::default());
        d.reset();
        d
    }

    /// The knobs (call at block rate)
    /// The delay (samples) of the half-band filters of the oversampling: none at 1x
    pub fn latency(&self) -> u32 {
        if self.os == 1 { 0 } else { crate::oversampling::round_trip_latency(1) }
    }

    pub fn set(&mut self, s: &DynaCompSettings) {
        if s.sensitivity != self.settings.sensitivity {
            self.sens_total = sensitivity_ohms(s.sensitivity) + R11;
            self.abc.build(self.sens_total);
        }
        if s.output != self.settings.output {
            self.ratio = taper(s.output).clamp(1e-4, 1.0 - 1e-4);
        }
        self.settings = *s;
    }

    /// The Iabc that C10's volts @p v10 make, by the loop V = I (Rs + R11) + Vbe(Q3) + Vabc (the diode and the mirror's
    /// transistor), from the last Iabc
    #[inline]
    fn abc_current(&self, v10: f64, from: f64) -> f64 {
        let mut i = from.max(1e-9);
        for _ in 0..6 {
            let vbe3 = VT * crate::math::log(i * BF3904 / (BF3904 + 1.0) / IS3904 + 1.0);
            let vd = NVT_DIODE * crate::math::log(i / IS_DIODE + 1.0);
            let vq = VT * crate::math::log(i / (1.0 + 2.0 / BF_NPN) / IS_NPN + 1.0);
            let f = v10 - i * self.sens_total - vbe3 - vd - vq;
            // the slope of the log terms: V_T / I each (the diode's 1.752 of them)
            let df = -(self.sens_total + (VT * BF3904 / (BF3904 + 1.0) + NVT_DIODE + VT / (1.0 + 2.0 / BF_NPN)) / i);
            let next = (i - f / df).clamp(1e-9, 5e-3);
            let moved = (next - i).abs();
            i = next;
            if moved < 1e-12 * i {
                break;
            }
        }
        i
    }

    /// The state at rest (no signal): the settled values of the circuit's operating point
    fn rest(&mut self) {
        self.v10 = VCC;
        self.iabc = 1e-5;
        for _ in 0..20 {
            self.iabc = self.abc_current(self.v10, self.iabc);
            self.v10 = VCC - R14 * self.iabc / (BF3904 + 1.0);
        }
        let tail = self.iabc * MIRROR_NPN;
        let offset = ALPHA * tail * MIRROR_PNP * (1.0 - MIRROR_NPN) / 2.0;
        let (vo, ve, ic) = output_rest(offset);
        self.vo = vo;
        self.ve = ve;
        self.vc9 = ve;
        self.i4 = 0.0;
        self.i9 = 0.0;
        self.vx5 = 0.0;
        self.vx4 = 0.0;
        self.vcap8 = VCC - R12 * ic;
        self.vcap7 = ve;
        self.i8 = 0.0;
        self.i7 = 0.0;
        self.i10_prev = (VCC - self.v10) / R14 - self.iabc / (BF3904 + 1.0);
    }

    /// C10's volts: the envelope (9 V with no signal, falling as the compression grows)
    pub fn envelope(&self) -> f64 {
        self.v10
    }

    pub fn reset(&mut self) {
        self.input.reset();
        self.flat.reset();
        self.lifted.reset();
        self.load.reset();
        self.up.reset();
        self.down.reset();
        self.rest();
    }

    /// One detector node: the capacitor (conductance @p gc, history such that i = gc (vcap) - hist) driving the node
    /// whose resistor is @p r, with the clamp diode and the transistor's base current; the source side's slope
    /// @p slope (the capacitor's series conductance seen from the node) and the current @p drive that the node's source
    /// would push at 0 V. Newton in the node's volts from @p v
    #[inline]
    fn detect(v0: f64, r: f64, drive: f64, slope: f64) -> (f64, f64) {
        let mut v = v0;
        for _ in 0..60 {
            let e = (v / VT).clamp(-60.0, 40.0);
            let ep = crate::math::exp(e);
            let ed = crate::math::exp((-v / NVT_DIODE).clamp(-60.0, 40.0));
            let ic = IS3904 * (ep - 1.0);
            let ib = ic / BF3904;
            let id = IS_DIODE * (ed - 1.0);
            let f = drive - slope * v - v / r - ib + id;
            let df = -slope - 1.0 / r - IS3904 * ep / VT / BF3904 - IS_DIODE * ed / NVT_DIODE;
            let step = (f / df).clamp(-0.15, 0.15);
            v -= step;
            if step.abs() < 2e-5 {
                break;
            }
        }
        (v, IS3904 * (crate::math::exp((v / VT).min(40.0)) - 1.0))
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
        let dt = self.dt;
        let (g4, g9, g8, g7) = (companion(C4, dt), companion(C9, dt), companion(C8, dt), companion(C7, dt));
        let r9 = R15 + VOL_POT;
        let gl9 = g9 / (1.0 + g9 * r9);
        let k8 = R12 * g8;
        for sample in buffer.iter_mut().take(self.os) {
            let base = self.input.process(f64::from(*sample) * VOLTS_PER_UNIT);
            // Q1: the emitter's deviation e from the base's, e = base - (Vbe(Ie) - Vbe(Ie0)) - dIe R6 / (beta + 1), whose
            // load current dIe the network gives linearly in e (the sensing resistor's drop: Y e + H)
            let y_load = (1.0 - self.load.feedthrough()) / SENSE;
            let h_load = -self.load.history() / SENSE;
            // (solved in Q1's Vbe, whose exponential is smooth through cutoff, where its current goes to nothing)
            let is1 = IS3904 * (1.0 + 1.0 / BF3904);
            let vbe0 = self.vbe0;
            let rb = R6 / (BF3904 + 1.0);
            let mut vbe = if self.vbe1 > 0.0 { (2.0 * self.vbe1 - self.vbe1_prev).clamp(self.vbe1 - 0.05, self.vbe1 + 0.05) } else { vbe0 };
            let mut x = 0.0;
            let mut last = f64::INFINITY;
            for _ in 0..60 {
                x = fast_exp((vbe / VT).min(40.0));
                let ie = is1 * (x - 1.0);
                let dif = is1 * x / VT;
                let e = base - (vbe - vbe0) - (ie - self.ie1) * rb;
                let f = ie - self.ie1 - y_load * e - h_load;
                let df = dif * (1.0 + y_load * rb) + y_load;
                let step = (f / df).clamp(-0.1, 0.1);
                vbe -= step;
                last = step;
                if step.abs() < 2e-5 {
                    break;
                }
            }
            self.vbe1_prev = if self.vbe1 > 0.0 { self.vbe1 } else { vbe };
            self.vbe1 = vbe;
            // the exponential at the solution, from the last iteration's by the step (a third-order series)
            let x = if last.abs() < 1e-3 && vbe < 40.0 * VT { x * exp_small(-last / VT) } else { crate::math::exp((vbe / VT).min(40.0)) };
            let e = base - (vbe - vbe0) - (is1 * (x - 1.0) - self.ie1) * rb;
            self.load.process(e);
            let vd = self.flat.process(e) - self.lifted.process(e);
            // Iabc from C10's volts (a sample behind), and the OTA's current into the output's node
            self.iabc = self.abc.current(self.v10);
            let tail = self.iabc * MIRROR_NPN;
            let t = fast_tanh(vd / (2.0 * VT));
            let iout = ALPHA * tail * MIRROR_PNP * 0.5 * ((1.0 - MIRROR_NPN) - (1.0 + MIRROR_NPN) * t);
            // the output's node (Q2's base vo and its emitter ve) with Q4's detector (the node vx4 behind C7): the three
            // nodes' currents, solved together, since Q4's base draws from Q2's emitter and Q2's base has only R8
            let hist4 = g4 * self.vo + self.i4;
            let const9 = -(g9 * self.vc9 + self.i9) / (1.0 + g9 * r9);
            let drive7 = g7 * (-self.vcap7) - self.i7;
            let (mut vo, mut ve, mut vx4) = (2.0 * self.vo - self.prev3[0], 2.0 * self.ve - self.prev3[1], 2.0 * self.vx4 - self.prev3[2]);
            self.prev3 = [self.vo, self.ve, self.vx4];
            let mut ic2 = 0.0;
            let mut ic4 = 0.0;
            let mut last = [f64::INFINITY; 3];
            for _ in 0..80 {
                let e = fast_exp((vo - ve).min(0.95) / VT);
                ic2 = IS3904 * (e - 1.0);
                let dic = IS3904 * e / VT;
                let (die, ie) = (dic * (1.0 + 1.0 / BF3904), ic2 * (1.0 + 1.0 / BF3904));
                let e4 = fast_exp((vx4 / VT).min(0.95 / VT));
                let ed = fast_exp((-vx4 / NVT_DIODE).clamp(-60.0, 40.0));
                ic4 = IS3904 * (e4 - 1.0);
                let i7 = g7 * (ve - vx4) + drive7;
                let f = [
                    (vo - VBIAS) / R8 + g4 * vo - hist4 + ic2 / BF3904 - iout,
                    ie - ve / R13 - (gl9 * ve + const9) - i7,
                    i7 + IS_DIODE * (ed - 1.0) - vx4 / R16 - ic4 / BF3904,
                ];
                let j = [
                    [1.0 / R8 + g4 + dic / BF3904, -dic / BF3904, 0.0],
                    [die, -die - 1.0 / R13 - gl9 - g7, g7],
                    [0.0, g7, -g7 - 1.0 / R16 - IS3904 * e4 / VT / BF3904 - IS_DIODE * ed / NVT_DIODE],
                ];
                let d = solve3(&j, &f);
                let d = [d[0].clamp(-0.1, 0.1), d[1].clamp(-0.1, 0.1), d[2].clamp(-0.1, 0.1)];
                vo -= d[0];
                ve -= d[1];
                vx4 -= d[2];
                last = d;
                if d[0].abs() < 2e-5 && d[1].abs() < 2e-5 && d[2].abs() < 2e-5 {
                    break;
                }
            }
            // Q2's and Q4's currents at the solution, from the last iteration's by the step
            if last[0].abs() < 1e-3 && last[1].abs() < 1e-3 && last[2].abs() < 1e-3 && vx4 < 0.9 && vo - ve < 0.9 {
                ic2 = (ic2 + IS3904) * exp_small((last[1] - last[0]) / VT) - IS3904;
                ic4 = (ic4 + IS3904) * exp_small(-last[2] / VT) - IS3904;
            } else {
                ic2 = IS3904 * (crate::math::exp((vo - ve).min(0.95) / VT) - 1.0);
                ic4 = IS3904 * (crate::math::exp((vx4 / VT).min(0.95 / VT)) - 1.0);
            }
            self.i4 = g4 * (vo - self.vo) - self.i4;
            self.vo = vo;
            self.ve = ve;
            // Q2's emitter into C9 and the pot: the output
            let i9 = gl9 * ve + const9;
            self.vc9 = ve - i9 * r9;
            self.i9 = i9;
            self.i7 = g7 * (ve - vx4 - self.vcap7) - self.i7;
            self.vcap7 = ve - vx4;
            self.vx4 = vx4;
            // Q5's detector: C8 from Q2's collector
            let s = VCC - R12 * ic2 + k8 * self.vcap8 + R12 * self.i8;
            // vc2 = (s + k8 vx) / (1 + k8); i8 = (VCC - vc2 - R12 ic2) / R12 (slope gc8 / (1 + k8) in vx)
            let i8_at0 = (VCC - s / (1.0 + k8) - R12 * ic2) / R12;
            let slope8 = g8 / (1.0 + k8);
            let (vx5, ic5) = match self.detect_table.solve(i8_at0, &mut self.detect_hint) {
                Some(found) => found,
                None => Self::detect(2.0 * self.vx5 - self.prev5, R17, i8_at0, slope8),
            };
            self.prev5 = self.vx5;
            let vc2 = (s + k8 * vx5) / (1.0 + k8);
            self.i8 = (VCC - vc2 - R12 * ic2) / R12;
            self.vcap8 = vc2 - vx5;
            self.vx5 = vx5;
            // C10: R14 from the rail, Q4's and Q5's collectors and Q3's base current
            let i3 = self.iabc / (BF3904 + 1.0);
            let h = dt / (2.0 * C10);
            let drive10 = VCC / R14 - ic4 - ic5 - i3;
            self.v10 = ((self.v10 + h * (self.i10_prev + drive10)) / (1.0 + h / R14)).clamp(0.05, VCC);
            self.i10_prev = (VCC - self.v10) / R14 - ic4 - ic5 - i3;
            let out = self.ratio * VOL_POT * i9;
            *sample = (out / VOLTS_PER_UNIT) as f32;
        }
        let wet = if self.os == 1 { buffer[0] } else { self.down.process(&mut buffer) };
        *x = dry + (wet - dry) * self.engaged;
    }
}
