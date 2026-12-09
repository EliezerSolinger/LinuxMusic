//! The dbx 160X compressor/limiter: its two dbx chips by their datasheets (the 146732 VCA, a 2150: gain exponential in
//! its control, 6.1 mV/dB; the 146742 RMS detector, a 2252: the log of the mean square, averaged exponentially over
//! its time constant, 6.1 mV/dB of the rms level) and its gain control as a circuit (`spice/dbx160x-control.cir`: the
//! threshold amplifier, the OverEasy curve, the hard knee's rectifier). The RATIO and OUTPUT GAIN controls and the
//! VCA's driver are on an output board whose schematic is not published: their law is the manual's (1:1 to infinity
//! and on to -1:1; up to +20 dB).
//!
//! One unit, or two strapped as a stereo pair (their detectors fed with both channels' sum).
//!
//! The economy mode: the control circuit as its own static curve (taken from it at construction), every sample.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;

pub const CONTROL_NETLIST: &str = include_str!("../../spice/dbx160x-control.cir");

/// The dbx chips' control constant (V per dB)
const MV_PER_DB: f64 = 0.0061;
/// The RMS detector's time constant: CT (C150, 10 uF) and IT (R195, 1.69 M, from -12 V less a VBE):
/// t = CT 0.0259 / IT
pub const RMS_TIME: f64 = 10e-6 * 0.0259 / ((12.0 - 0.6) / 1.69e6);
/// The detector's 0 dB: the rms level (dBu) at the detector's input that gives 0 V out; with THRESHOLD at the middle
/// of its travel the threshold is there, its range +-30 dB (the manual's -40 to +20 dBu)
pub const DETECTOR_ZERO_DBU: f64 = -10.0;
/// THRESHOLD's pot (20 k across the rails)
const THRESHOLD_POT: f64 = 20e3;
const POT_END: f64 = 1.0;
/// The compression voltage's slope far above the threshold (V per dB of the detector), both knees' (`tests/dbx160x.rs`)
pub const COMPRESSION_SLOPE: f64 = 0.148;
/// The level meter's detector (U203, a second 2252: C130 10 uF, R196 1.65 M)
pub const METER_TIME: f64 = 10e-6 * 0.0259 / ((12.0 - 0.6) / 1.65e6);
/// The threshold LEDs' OverEasy region: this many dB either side of the threshold
const KNEE_HALF_WIDTH: f64 = 5.0;
/// The output stage: its swing (V peak, the manual's +25 dBu into 600 ohms)
const OUTPUT_SWING: f64 = 20.0;
/// The VCA's distortion (the 2150's: 0.008 % at 0 dB, rising with the gain away from it)
const VCA_SECOND: f64 = 8e-5;

/// The front panel, and the stereo strap
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dbx160xSettings {
    /// THRESHOLD: the threshold (dBu), -40 to +20
    pub threshold_dbu: f64,
    /// COMPRESSION RATIO's travel, 0 (1:1) to 1 (infinity:1) to 2 (-1:1, "infinity+")
    pub ratio: f64,
    /// OUTPUT GAIN (dB), -20 to +20 (the 160X's dial)
    pub output_db: f64,
    /// OverEasy in (the soft knee) or out
    pub over_easy: bool,
    /// BYPASS: unity, the VCA's gain fixed
    pub bypass: bool,
    /// Two units' SLAVE (strapped)
    pub link: bool,
    pub economy: bool,
}

impl Default for Dbx160xSettings {
    fn default() -> Self {
        Self {
            threshold_dbu: -10.0,
            ratio: 0.5,
            output_db: 0.0,
            over_easy: true,
            bypass: false,
            link: true,
            economy: false,
        }
    }
}

/// The ratio a travel gives (input dB per output dB above the threshold): 1 / (1 - k)
pub fn ratio_of(k: f64) -> f64 {
    1.0 / (1.0 - k)
}

/// The 2252: the mean square of its input, exponentially averaged over [`RMS_TIME`] (its log-domain filter's single
/// pole), and its output, 6.1 mV/dB of the rms level against [`DETECTOR_ZERO_DBU`]
#[derive(Clone, Copy, Debug)]
struct Rms {
    mean_square: f64,
    coefficient: f64,
    reference: f64,
}

impl Rms {
    fn new(sample_rate: f64) -> Self {
        let zero = 0.7746 * crate::math::exp(DETECTOR_ZERO_DBU / 20.0 * core::f64::consts::LN_10);
        Self {
            mean_square: 0.0,
            coefficient: 1.0 - crate::math::exp(-1.0 / (RMS_TIME * sample_rate)),
            reference: zero * zero,
        }
    }

    /// One sample (volts in), the output (volts)
    #[inline]
    fn step(&mut self, v: f64) -> f64 {
        self.mean_square += self.coefficient * (v * v - self.mean_square);
        self.step_peek()
    }

    /// The output without a new sample
    fn step_peek(&self) -> f64 {
        10.0 * crate::math::log10((self.mean_square / self.reference).max(1e-14)) * MV_PER_DB
    }
}

/// The control circuit's static curve (the economy mode's): the compression voltage against the threshold
/// amplifier's input, for each knee
#[derive(Debug)]
struct Curve {
    from: f64,
    step: f64,
    easy: Vec<f64>,
    hard: Vec<f64>,
}

impl Curve {
    /// Taken from the circuit: its input from -0.6 to +0.6 V (-100 to +100 dB of the detector)
    fn new(circuit: &mut Circuit, threshold_id: (ResistorId, ResistorId)) -> Self {
        let (from, to, n) = (-0.6, 0.6, 481);
        let step = (to - from) / (n - 1) as f64;
        // THRESHOLD at the middle: the curve's input is the detector's output against the threshold
        circuit.set_resistance(threshold_id.0, THRESHOLD_POT / 2.0);
        circuit.set_resistance(threshold_id.1, THRESHOLD_POT / 2.0);
        let mut out = [0.0; 3];
        let (mut easy, mut hard) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let v = from + step * i as f64;
            circuit.settle(&[v]).expect("the 160X control's operating point");
            circuit.step(&[v], &mut out);
            easy.push(out[0]);
            hard.push(out[1]);
        }
        Self { from, step, easy, hard }
    }

    #[inline]
    fn at(&self, v: f64, over_easy: bool) -> f64 {
        let table = if over_easy { &self.easy } else { &self.hard };
        let x = ((v - self.from) / self.step).clamp(0.0, (table.len() - 1) as f64);
        let i = (x as usize).min(table.len() - 2);
        let f = x - i as f64;
        table[i] + f * (table[i + 1] - table[i])
    }
}

/// One channel: its detector, its control circuit
#[derive(Debug)]
struct Channel {
    rms: Rms,
    control: Circuit,
    threshold: (ResistorId, ResistorId),
    out: [f64; 3],
    /// The gain reduction (dB) of the last sample
    reduction: f64,
    /// The level meter's detectors (input, output) and the detector's level against the threshold (dB)
    meters: [Rms; 2],
    over: f64,
}

/// A 160X, or a strapped pair
#[derive(Debug)]
pub struct Dbx160x {
    channels: Vec<Channel>,
    curve: Curve,
    settings: Dbx160xSettings,
}

impl Dbx160x {
    /// @p channels units (1 or 2) whose seed is @p unit (each part of their control circuits off its value as a built
    /// unit's; `None`: the reference unit). Allocates and solves operating points: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let netlist = |i: u64| {
            let n = Netlist::parse(CONTROL_NETLIST).expect("dbx160x-control.cir parses");
            match unit {
                Some(seed) => n.toleranced(seed ^ i.wrapping_mul(0x0160_0160_2252)),
                None => n,
            }
        };
        let make = |i: u64| {
            let mut control = Circuit::new(&netlist(i), sample_rate).expect("dbx160x-control.cir solves");
            let threshold = (control.resistor("RV146a").expect("RV146a"), control.resistor("RV146b").expect("RV146b"));
            control.settle(&[0.0]).expect("the 160X control's operating point");
            (control, threshold)
        };
        let (mut first, ids) = make(0);
        let curve = Curve::new(&mut first, ids);
        let channels = (0..channels.clamp(1, 2) as u64)
            .map(|i| {
                let (control, threshold) = make(i);
                let mut meter = Rms::new(sample_rate);
                meter.coefficient = 1.0 - crate::math::exp(-1.0 / (METER_TIME * sample_rate));
                Channel {
                    rms: Rms::new(sample_rate),
                    control,
                    threshold,
                    out: [0.0; 3],
                    reduction: 0.0,
                    meters: [meter; 2],
                    over: -100.0,
                }
            })
            .collect();
        let mut u =
            Self { channels, curve, settings: Dbx160xSettings { threshold_dbu: f64::NAN, ..Default::default() } };
        u.set(&Dbx160xSettings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn set(&mut self, s: &Dbx160xSettings) {
        if s == &self.settings {
            return;
        }
        // THRESHOLD: its wiper from -12 V (bottom) to +12 V; the threshold falls as it rises (the detector's output is
        // set against it), +-30 dB over the travel
        let position = ((s.threshold_dbu - DETECTOR_ZERO_DBU) / 60.0 + 0.5).clamp(0.0, 1.0);
        for c in &mut self.channels {
            c.control.set_resistance(c.threshold.0, ((1.0 - position) * THRESHOLD_POT).max(POT_END));
            c.control.set_resistance(c.threshold.1, (position * THRESHOLD_POT).max(POT_END));
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        for c in &mut self.channels {
            c.rms.mean_square = 0.0;
            c.control.reset();
            c.reduction = 0.0;
            c.meters.iter_mut().for_each(|m| m.mean_square = 0.0);
        }
    }

    /// The gain reduction channel @p c's meter reads (dB, positive)
    pub fn reduction(&self, c: usize) -> f64 {
        self.channels[c.min(self.channels.len() - 1)].reduction.max(0.0)
    }

    /// Channel @p c's levels (dBu, rms, the meter's detector): input and output
    pub fn levels(&self, c: usize) -> [f64; 2] {
        let ch = &self.channels[c.min(self.channels.len() - 1)];
        ch.meters.map(|m| DETECTOR_ZERO_DBU + m.step_peek() / MV_PER_DB)
    }

    /// Channel @p c's threshold LEDs: -1 BELOW, 0 in the OverEasy region (OverEasy in), 1 ABOVE
    pub fn region(&self, c: usize) -> i32 {
        let over = self.channels[c.min(self.channels.len() - 1)].over;
        let half = if self.settings.over_easy { KNEE_HALF_WIDTH } else { 0.0 };
        if over > half {
            1
        } else if over < -half {
            -1
        } else {
            0
        }
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.len().min(frame.len());
        let s = self.settings;
        let volts: [f64; 2] = [0, 1].map(|c| f64::from(frame[c.min(n - 1)]) * f64::from(VOLTS_PER_UNIT));
        // The strap: both detectors fed with the two channels' sum
        let strapped = n == 2 && s.link;
        let threshold_shift = (s.threshold_dbu - DETECTOR_ZERO_DBU) * MV_PER_DB;
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let channel = &mut self.channels[c];
            let detector = if strapped { 0.5 * (volts[0] + volts[1]) } else { volts[c] };
            let level = channel.rms.step(detector);
            channel.over = (level - threshold_shift) / MV_PER_DB;
            let compression = if s.economy {
                self.curve.at(level - threshold_shift, s.over_easy)
            } else {
                channel.control.step(&[level], &mut channel.out);
                if s.over_easy { channel.out[0] } else { channel.out[1] }
            };
            // RATIO: the compression voltage scaled from none (1:1) through its own slope (infinity:1) to twice it
            let reduction = s.ratio.clamp(0.0, 2.0) * (-compression) / COMPRESSION_SLOPE;
            channel.reduction = reduction;
            let gain_db = if s.bypass { 0.0 } else { s.output_db - reduction };
            let g = crate::math::exp(gain_db / 20.0 * core::f64::consts::LN_10);
            // The VCA (its second harmonic, growing with the gain away from unity) and the output stage's swing
            let v = volts[c];
            let distortion = VCA_SECOND * (1.0 + gain_db.abs() / 20.0);
            let y = g * (v + distortion * v * v / OUTPUT_SWING);
            // (an op-amp's stage: linear to near its rails, then flat)
            let r = y / OUTPUT_SWING;
            let r2 = r * r;
            let r8 = r2 * r2 * r2 * r2;
            let y = y / crate::math::exp(crate::math::log(1.0 + r8) / 8.0);
            channel.meters[0].step(v);
            channel.meters[1].step(y);
            *x = (y / f64::from(VOLTS_PER_UNIT)) as f32;
        }
    }
}

/// The 160X control circuit's OverEasy curve, the dbx OverEasy circuit the later units share (166XL, 266XL): the
/// compression (dB, at infinity:1) at each dB of the detector's level over the threshold, from @p from_db by @p
/// step_db. Allocates and solves the circuit: never on the audio thread
pub fn over_easy_table(from_db: f64, step_db: f64, n: usize) -> Vec<f64> {
    let mut control = Circuit::from_text(CONTROL_NETLIST, 48000.0).expect("dbx160x-control.cir solves");
    let a = control.resistor("RV146a").expect("RV146a");
    let b = control.resistor("RV146b").expect("RV146b");
    control.set_resistance(a, THRESHOLD_POT / 2.0);
    control.set_resistance(b, THRESHOLD_POT / 2.0);
    let mut out = [0.0; 3];
    (0..n)
        .map(|i| {
            let v = (from_db + step_db * i as f64) * MV_PER_DB;
            control.settle(&[v]).expect("the 160X control's operating point");
            control.step(&[v], &mut out);
            -out[0] / COMPRESSION_SLOPE
        })
        .collect()
}
