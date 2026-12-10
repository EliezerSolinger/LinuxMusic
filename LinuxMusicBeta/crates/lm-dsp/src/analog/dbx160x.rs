//! The dbx 160X compressor/limiter, by equations: its two dbx chips by their datasheets (the 146732 VCA, a 2150: gain
//! exponential in its control, 6.1 mV/dB; the 146742 RMS detector, a 2252: the log of the mean square, averaged
//! exponentially over its time constant, 6.1 mV/dB of the rms level) and its gain control's curves (the OverEasy knee,
//! the hard knee) measured from its reference circuit (`spice/dbx160x-control.cir`: the threshold amplifier, the
//! OverEasy curve, the hard knee's rectifier; static at the detector's pace) into `dbx160x_fit.rs`
//! (`tests/dbx160x_fit.rs`). The RATIO and OUTPUT GAIN controls and the VCA's driver are on an output board whose
//! schematic is not published: their law is the manual's (1:1 to infinity and on to -1:1; up to +20 dB).
//!
//! One unit, or two strapped as a stereo pair (their detectors fed with both channels' sum).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use super::dbx160x_fit as fit;
use crate::circuit::Circuit;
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
}

impl Default for Dbx160xSettings {
    fn default() -> Self {
        Self { threshold_dbu: -10.0, ratio: 0.5, output_db: 0.0, over_easy: true, bypass: false, link: true }
    }
}

/// The gain reduction (dB) that a steady sine of @p dbu (RMS) settles at, the reference unit's curves: for the desk's
/// make-up gain
pub fn steady_reduction_db(s: &Dbx160xSettings, dbu: f64) -> f64 {
    let level = (dbu - DETECTOR_ZERO_DBU) * MV_PER_DB;
    let threshold_shift = (s.threshold_dbu - DETECTOR_ZERO_DBU) * MV_PER_DB;
    let compression = curve(if s.over_easy { &fit::EASY } else { &fit::HARD }, level - threshold_shift);
    s.ratio.clamp(0.0, 2.0) * (-compression) / COMPRESSION_SLOPE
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

/// The curves' grid: the threshold amplifier's input (the detector's output against the threshold, volts) from
/// [`CURVE_FROM`] by [`CURVE_STEP`], [`CURVE_POINTS`] points (-100 to +100 dB of the detector)
pub const CURVE_FROM: f64 = -0.6;
pub const CURVE_STEP: f64 = 0.0025;
pub const CURVE_POINTS: usize = 481;

/// The reference circuit's static curves on the grid: the compression voltage (OverEasy, hard knee), THRESHOLD at the
/// middle of its travel (for the fit generator and the tests: it solves the circuit)
pub fn reference_curves() -> (Vec<f64>, Vec<f64>) {
    let mut control = Circuit::from_text(CONTROL_NETLIST, 48000.0).expect("dbx160x-control.cir solves");
    let a = control.resistor("RV146a").expect("RV146a");
    let b = control.resistor("RV146b").expect("RV146b");
    control.set_resistance(a, THRESHOLD_POT / 2.0);
    control.set_resistance(b, THRESHOLD_POT / 2.0);
    let mut out = [0.0; 3];
    let (mut easy, mut hard) = (Vec::with_capacity(CURVE_POINTS), Vec::with_capacity(CURVE_POINTS));
    for i in 0..CURVE_POINTS {
        let v = CURVE_FROM + CURVE_STEP * i as f64;
        control.settle(&[v]).expect("the 160X control's operating point");
        control.step(&[v], &mut out);
        easy.push(out[0]);
        hard.push(out[1]);
    }
    (easy, hard)
}

/// A curve's compression voltage at the threshold amplifier's input @p v
#[inline]
fn curve(table: &[f64; CURVE_POINTS], v: f64) -> f64 {
    let x = ((v - CURVE_FROM) / CURVE_STEP).clamp(0.0, (CURVE_POINTS - 1) as f64);
    let i = (x as usize).min(CURVE_POINTS - 2);
    let f = x - i as f64;
    table[i] + f * (table[i + 1] - table[i])
}

/// The OverEasy curve, the dbx OverEasy circuit the later units share (166XL, 266XL): the compression (dB, at
/// infinity:1) at @p over_db of the detector's level over the threshold
#[inline]
pub fn over_easy_db(over_db: f64) -> f64 {
    -curve(&fit::EASY, over_db * MV_PER_DB) / COMPRESSION_SLOPE
}

/// A unit's own parts: its THRESHOLD's offset (dB) and its curves' scale, drawn from its seed
#[derive(Clone, Copy, Debug)]
struct Parts {
    threshold_db: f64,
    scale: f64,
}

/// One channel: its detector, its meters
#[derive(Debug)]
struct Channel {
    rms: Rms,
    parts: Parts,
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
    /// Each channel's own noise, and its sigma (volts)
    noise: Vec<super::noise::Noise>,
    noise_sigma: f64,
    settings: Dbx160xSettings,
}

/// The manual's noise: equivalent input noise under -89 dBu, 20 Hz to 20 kHz unweighted (at unity gain, so the output's)
pub const NOISE_DBU: f64 = -89.0;
const NOISE_BAND: f64 = 20000.0;

impl Dbx160x {
    /// @p channels units (1 or 2) whose seed is @p unit (their THRESHOLD a little off and their curves a little
    /// steeper or flatter, as built units' are; `None`: the reference unit). Allocates: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let parts = |i: u64| match unit {
            Some(seed) => {
                let draw = |k: u64| {
                    let mut z = seed ^ i.wrapping_mul(0x0160_0160_2252) ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                };
                // (the threshold divider's 1 % resistors: half a dB; the curve's, 2 %)
                Parts { threshold_db: 0.5 * draw(1), scale: 1.0 + 0.02 * draw(2) }
            }
            None => Parts { threshold_db: 0.0, scale: 1.0 },
        };
        let channels: Vec<Channel> = (0..channels.clamp(1, 2) as u64)
            .map(|i| {
                let mut meter = Rms::new(sample_rate);
                meter.coefficient = 1.0 - crate::math::exp(-1.0 / (METER_TIME * sample_rate));
                Channel {
                    rms: Rms::new(sample_rate),
                    parts: parts(i),
                    reduction: 0.0,
                    meters: [meter; 2],
                    over: -100.0,
                }
            })
            .collect();
        let noise = (0..channels.len() as u64)
            .map(|i| super::noise::Noise::new(unit.unwrap_or(0x160) ^ super::noise::SALT ^ i.wrapping_mul(0x9e37_79b9)))
            .collect();
        Self {
            channels,
            noise,
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
            settings: Dbx160xSettings::default(),
        }
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn set(&mut self, s: &Dbx160xSettings) {
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        for c in &mut self.channels {
            c.rms.mean_square = 0.0;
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
            let input = level - threshold_shift - channel.parts.threshold_db * MV_PER_DB;
            let compression = channel.parts.scale * curve(if s.over_easy { &fit::EASY } else { &fit::HARD }, input);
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
            // (the bypass relay passes the input as it is)
            let y = if s.bypass { y } else { y + self.noise[c].sample() * self.noise_sigma };
            *x = (y / f64::from(VOLTS_PER_UNIT)) as f32;
        }
    }
}
