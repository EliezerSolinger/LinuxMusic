//! The Gates Sta-Level leveling amplifier (a 1950s broadcast "slow compressor": a feedback leveler on a variable-mu
//! tube): T2, the INPUT pot, a 6386 pair whose gain the bias on T2's centre tap sets, a 12AT7 pair, four 12AU7
//! sections in push-pull into T3, the OUTPUT pot; a 6AL5 pair reads the output stage's plates through a delay bias
//! (the "bucking" voltage that sets the ratio) and charges the time constants whose voltage is the 6386s' bias.
//!
//! # Engine API (what the desk's strip, `strip_units.rs`, drives, as it does the 670)
//!
//! * [`GatesStaLevel::new`] (`sample_rate`, `unit`, `channels` 1 or 2: independent unlinked channels, the unit is
//!   mono), [`GatesStaLevel::with_low_latency`] (equations at 2x instead of 4x), [`GatesStaLevel::set`] with
//!   [`GatesStaLevelSettings`], [`GatesStaLevel::process`] (one sample per channel, in place), [`GatesStaLevel::reset`],
//!   [`GatesStaLevel::latency`], the meter's [`GatesStaLevel::reduction`] (dB) and [`GatesStaLevel::control`] (V).
//! * Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak at the input terminals and at the output into
//!   its 500 ohm line (-18 dBFS is +4 dBu). The unit's gain is 60 dB with INPUT and OUTPUT full: the strip puts INPUT
//!   where its COMP says ([`GatesStaLevelSettings::input`]) and OUTPUT for the make-up.
//! * The strip's controls map as: COMP to INPUT, RATIO (1.6:1 to 6:1) to [`GatesStaLevelSettings::ratio`] (the
//!   delay's resistor, R29), RELEASE (a factor on the factory recovery) to [`GatesStaLevelSettings::recovery`], the
//!   speed to [`GatesStaLevelSettings::dual`] (both time constant branches: the factory's; or the fast one alone).
//! * No allocation after `new`, no libm per sample except the sidechain's rate-free arithmetic: tables.
//!
//! # Sources
//!
//! The circuit is the Harkins Radio "Auto-Level" (Nov 1959; steampoweredradio.com), a Sta-Level-type amplifier: 6386,
//! 12AT7, 12AU7 push-pull parallel, 6AL5 (the Gates's output tubes are 6AQ5s by a DIY clone's list: ours, the 12AU7s,
//! are the ones we can read). READ from it: the stages, resistors, capacitors, the voltage chart, the time constants
//! (25 ms attack, 2 s for 63 % and 9 s for 90 % recovery from the factory, R23 3.3 M), the delay's divider (R29 27 k
//! for 5:1; 15 k 2:1, 22 k 3:1, 39 k 6:1, 47 k 7:1), the bias against reduction table (6 dB -2.8 V ... 25 dB -36 V), the
//! input/output curve and distortion table, 60 dB gain, 500 ohm lines, noise -70 dB below +25 dBm. DEDUCED: the
//! transformers, where R21 and R22 end, the delay's 1 uF bypass, V1's plate supply (the tube model draws three times the
//! chart's current at the chart's 45 V, so V1 runs at 100 V).
//!
//! [`GatesStaLevelCircuit`] is the reference (the circuits solved at each sample); [`GatesStaLevel`], what plays, is
//! their equations fitted to what they measure (`gates_sta_level_fit.rs`, made by `tests/gates_sta_level_fit.rs`).

use super::gates_sta_level_fit as fit;
use super::noise::Noise;
use super::sections::Cascade;
use crate::circuit::{Circuit, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

pub const AUDIO_NETLIST: &str = include_str!("../../spice/gates-sta-level.cir");
pub const SIDECHAIN_NETLIST: &str = include_str!("../../spice/gates-sta-level-sidechain.cir");

/// The circuit's audio path runs at twice the host's rate; the equations at four times (two in low latency)
const OVERSAMPLING: usize = 2;
const EQUATIONS_OVERSAMPLING: usize = 4;
const EQUATIONS_OVERSAMPLING_LOW: usize = 2;
/// The control line's travel on the tables: 0 to -50 V in steps of 2 V
pub const CONTROL_STEP: f64 = 2.0;
pub const CONTROL_POINTS: usize = 26;
/// The 6386 stage's table: the grids' differential volts in steps of 0.5 V, one side (the push-pull is odd)
pub const N1_STEP: f64 = 0.5;
pub const N1_POINTS: usize = 129;
/// The output stage's table
pub const N2_STEP: f64 = 0.5;
pub const N2_POINTS: usize = 121;
/// The pots (ohms)
const INPUT_POT: f64 = 500e3;
const OUTPUT_POT: f64 = 500.0;
const LOAD: f64 = 500.0;
const POT_END: f64 = 1.0;
/// The sidechain's parts
const SUPPLY: f64 = 250.0;
const C9: f64 = 0.05e-6;
const R21: f64 = 270e3;
const R23: f64 = 56e3;
const R24_FACTORY: f64 = 3.3e6;
const R25: f64 = 10e6;
const C10: f64 = 0.5e-6;
const C11: f64 = 0.5e-6;
const R28: f64 = 220e3;
const CD: f64 = 1e-6;
const R29_FACTORY: f64 = 27e3;
/// R29's travel (ohms) for RATIO 0 to 1: 2:1 to 7:1 on the manual's table, geometric
const R29_LOW: f64 = 12e3;
const R29_HIGH: f64 = 47e3;
/// Noise at the output with both controls full: the specification, -70 dB below +25 dBm (dBu at 600 ohm is dBm)
pub const NOISE_DBU: f64 = -45.0;
const NOISE_BAND: f64 = 20000.0;
/// The meter's fall (s)
const METER_FALL: f64 = 0.3;
/// The diode table (the 6AL5 as a triode-connected 12AU7): volts in steps of 0.1
const DIODE_STEP: f64 = 0.1;
const DIODE_POINTS: usize = 601;
const SECOND_CHANNEL: u64 = 0x5a7a_1e7e1;

/// The unit's controls
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GatesStaLevelSettings {
    /// INPUT, 0 to 1 (the dual 500 k pot's rotation, audio taper): 1 is the 60 dB gain
    pub input: f64,
    /// OUTPUT, 0 to 1 (the 500 ohm pot)
    pub output: f64,
    /// RATIO, the delay's resistor R29: 0 (12 k, about 2:1) to 1 (47 k, 7:1); the factory's 27 k is [`RATIO_FACTORY`]
    pub ratio: f64,
    /// RECOVERY, R24: 0 (a third of the factory's 3.3 M) to 1 (1.6 times it); the factory's is [`RECOVERY_FACTORY`]
    pub recovery: f64,
    /// Both time constant branches (C10 R24 and C11 R25: the factory's) or the first alone
    pub dual: bool,
    /// The 6AL5 in its socket (leveling) or pulled (the manual: "linear" operation)
    pub leveling: bool,
}

/// The rotation of the ratio pot where R29 is 27 k
pub const RATIO_FACTORY: f64 = 0.594;
/// The rotation of the recovery where R24 is 3.3 M
pub const RECOVERY_FACTORY: f64 = 0.5;

impl Default for GatesStaLevelSettings {
    fn default() -> Self {
        Self { input: 0.4, output: 0.5, ratio: RATIO_FACTORY, recovery: RECOVERY_FACTORY, dual: true, leveling: true }
    }
}

/// R29 (ohms) for a RATIO position
pub fn r29(ratio: f64) -> f64 {
    R29_LOW * crate::math::exp(ratio.clamp(0.0, 1.0) * crate::math::log(R29_HIGH / R29_LOW))
}

/// R24 (ohms) for a RECOVERY position: from 0.32 to 1.6 times the factory's, 1.0 in the middle (the desk's factor)
pub fn r24(recovery: f64) -> f64 {
    let t = recovery.clamp(0.0, 1.0);
    let f = if t < 0.5 { 0.32 * crate::math::pow(1.0 / 0.32, 2.0 * t) } else { crate::math::pow(1.6, 2.0 * t - 1.0) };
    R24_FACTORY * f
}

/// An audio taper pot's fraction at a rotation: 10 % at half way
pub fn audio_taper(rotation: f64) -> f64 {
    super::la2a::audio_taper(rotation)
}

/// The OUTPUT pot's gain against full, into the 500 ohm line
pub fn output_gain(rotation: f64) -> f64 {
    let y = audio_taper(rotation);
    let (top, bottom) = ((1.0 - y) * OUTPUT_POT, (y * OUTPUT_POT).max(POT_END));
    let shunt = bottom * LOAD / (bottom + LOAD);
    shunt / (top + shunt) * (1.0 + 0.0)
}

#[derive(Debug)]
struct Ids {
    input_top: [ResistorId; 2],
    input_bottom: [ResistorId; 2],
    output_top: ResistorId,
    output_bottom: ResistorId,
    r29: ResistorId,
    r24: ResistorId,
    r25: ResistorId,
}

/// The reference: the audio path's circuit at twice the rate and the sidechain's at the host's, the control line one
/// sample behind. For the tests and the fits, not the audio thread
#[derive(Debug)]
pub struct GatesStaLevelCircuit {
    audio: Circuit,
    side: Circuit,
    ids: Ids,
    probes: [usize; 6],
    side_probe: usize,
    audio_out: Vec<f64>,
    side_out: Vec<f64>,
    control: f64,
    leveling: bool,
    held: Option<f64>,
}

impl GatesStaLevelCircuit {
    pub fn new(sample_rate: f64) -> Self {
        let audio = Circuit::from_text(AUDIO_NETLIST, sample_rate * OVERSAMPLING as f64).expect("gates-sta-level.cir");
        let side = Circuit::from_text(SIDECHAIN_NETLIST, sample_rate).expect("gates-sta-level-sidechain.cir");
        let p = |c: &Circuit, n: &str| c.probe(n).unwrap_or_else(|| panic!("probe {n}"));
        let r = |c: &Circuit, n: &str| c.resistor(n).unwrap_or_else(|| panic!("resistor {n}"));
        let ids = Ids {
            input_top: [r(&audio, "Rit"), r(&audio, "Rjt")],
            input_bottom: [r(&audio, "Rib"), r(&audio, "Rjb")],
            output_top: r(&audio, "Rot"),
            output_bottom: r(&audio, "Rob"),
            r29: r(&side, "R29"),
            r24: r(&side, "R24"),
            r25: r(&side, "R25"),
        };
        let probes = [p(&audio, "out"), p(&audio, "pa"), p(&audio, "pb"), p(&audio, "grid"), p(&audio, "p1"), p(&audio, "g3")];
        let side_probe = p(&side, "n");
        let (ao, so) = (vec![0.0; audio.probes()], vec![0.0; side.probes()]);
        let mut c = Self { audio, side, ids, probes, side_probe, audio_out: ao, side_out: so, control: 0.0, leveling: true, held: None };
        c.set(&GatesStaLevelSettings::default());
        c
    }

    pub fn set(&mut self, s: &GatesStaLevelSettings) {
        let x = audio_taper(s.input);
        for k in 0..2 {
            self.audio.set_resistance(self.ids.input_top[k], POT_END + (1.0 - x) * INPUT_POT);
            self.audio.set_resistance(self.ids.input_bottom[k], POT_END + x * INPUT_POT);
        }
        let y = audio_taper(s.output);
        self.audio.set_resistance(self.ids.output_top, POT_END + (1.0 - y) * OUTPUT_POT);
        self.audio.set_resistance(self.ids.output_bottom, if y >= 0.999 { 1e12 } else { (y * OUTPUT_POT).max(POT_END) });
        self.side.set_resistance(self.ids.r29, r29(s.ratio));
        self.side.set_resistance(self.ids.r24, r24(s.recovery));
        self.side.set_resistance(self.ids.r25, if s.dual { R25 } else { 1e12 });
        self.leveling = s.leveling;
    }

    /// Holds the control line at @p volts (the sidechain's output ignored), or lets the loop run again
    pub fn hold(&mut self, volts: Option<f64>) {
        self.held = volts;
    }

    pub fn reset(&mut self) {
        self.audio.reset();
        self.side.reset();
        self.control = 0.0;
    }

    pub fn control(&self) -> f64 {
        self.control
    }

    /// The last probes of the audio path: (out, pa, pb, grid, p1, g3)
    pub fn probes(&self) -> [f64; 6] {
        self.probes.map(|i| self.audio_out[i])
    }

    /// One host sample in (volts at the terminals), the output's (volts)
    pub fn process(&mut self, volts: f64) -> f64 {
        let mut out = 0.0;
        let mut plates = (0.0, 0.0);
        for _ in 0..OVERSAMPLING {
            let c = self.held.unwrap_or(if self.leveling { self.control } else { 0.0 });
            self.audio.step(&[volts, c], &mut self.audio_out);
            out = self.audio_out[self.probes[0]];
            plates = (self.audio_out[self.probes[1]] - SUPPLY, self.audio_out[self.probes[2]] - SUPPLY);
        }
        self.side.step(&[plates.0, plates.1], &mut self.side_out);
        self.control = self.side_out[self.side_probe];
        out
    }
}

/// The linearized audio path's responses at the control rest, for the fits: (grids / input, p1, g3, pd, out) each
/// against the input, at @p frequencies (re, im)
pub fn reference_responses(control: f64, frequencies: &[f64]) -> [Vec<(f64, f64)>; 5] {
    let rate = 96000.0;
    let n = 96000;
    let frequencies: Vec<f64> = frequencies.iter().map(|f| f.round().max(1.0)).collect();
    let mut audio = Circuit::from_text(AUDIO_NETLIST, rate).expect("gates-sta-level.cir");
    let names = ["grid", "p1", "g3", "pd", "out"];
    let ids: Vec<usize> = names.iter().map(|n| audio.probe(n).expect("probe")).collect();
    let mut out = vec![0.0; audio.probes()];
    audio.step(&[0.0, control], &mut out);
    audio.linearize();
    let mut h: Vec<Vec<f64>> = vec![Vec::with_capacity(n); names.len()];
    for i in 0..n {
        audio.step(&[if i == 0 { 1.0 } else { 0.0 }, 0.0], &mut out);
        for (k, id) in ids.iter().enumerate() {
            h[k].push(out[*id]);
        }
    }
    let dft = |h: &[f64]| -> Vec<(f64, f64)> {
        frequencies
            .iter()
            .map(|f| {
                let w = 2.0 * core::f64::consts::PI * f / rate;
                let (mut re, mut im) = (0.0, 0.0);
                for (k, v) in h.iter().enumerate() {
                    re += v * crate::math::cos(w * k as f64);
                    im -= v * crate::math::sin(w * k as f64);
                }
                (re, im)
            })
            .collect()
    };
    [dft(&h[0]), dft(&h[1]), dft(&h[2]), dft(&h[3]), dft(&h[4])]
}

/// Linear interpolation in a table of one side of an odd function
#[inline]
fn odd(table: &[f64], step: f64, x: f64) -> f64 {
    let u = (x.abs() / step).min((table.len() - 1) as f64 - 1e-9);
    let i = u as usize;
    let f = u - i as f64;
    let y = table[i] + (table[i + 1] - table[i]) * f;
    if x < 0.0 { -y } else { y }
}

/// The 6386 stage's plates' differential for the control and the grids' differential
#[inline]
fn stage_one(control: f64, g: f64) -> f64 {
    let row = (-control / CONTROL_STEP).clamp(0.0, (CONTROL_POINTS - 1) as f64 - 1e-9);
    let i = row as usize;
    let f = row - i as f64;
    let (a, b) = (odd(&fit::N1[i], N1_STEP, g), odd(&fit::N1[i + 1], N1_STEP, g));
    a + (b - a) * f
}

/// The delayed rectifier: the cathodes a and b (the coupling capacitors' far sides), the delay bus d, the joined
/// plates p, the bias n and q
#[derive(Clone, Copy, Debug, Default)]
struct Rectifier {
    xa: f64,
    a: f64,
    b: f64,
    d: f64,
    p: f64,
    n: f64,
    q: f64,
}

/// The 6AL5's diode table's current (A) at @p v
#[inline]
fn diode(table: &[f64; DIODE_POINTS], v: f64) -> (f64, f64) {
    if v <= 0.0 {
        return (0.0, 0.0);
    }
    let u = (v / DIODE_STEP).min((DIODE_POINTS - 2) as f64);
    let i = u as usize;
    let f = u - i as f64;
    let (a, b) = (table[i], table[i + 1]);
    (a + (b - a) * f, (b - a) / DIODE_STEP)
}

/// One channel
#[derive(Clone, Debug)]
struct Lane {
    front: Cascade,
    mid: Cascade,
    back: Cascade,
    r: Rectifier,
    envelope: [f64; 2],
}

impl Lane {
    fn new() -> Self {
        Self { front: Cascade::new(3), mid: Cascade::new(3), back: Cascade::new(3), r: Self::rest(), envelope: [0.0; 2] }
    }

    /// The rectifier at rest (the delay bus at its divider's voltage)
    fn rest() -> Rectifier {
        let mut r = Rectifier::default();
        r.d = SUPPLY * R29_FACTORY / (R28 + R29_FACTORY);
        r.a = r.d;
        r.b = r.d;
        r
    }
}

/// What plays: the equations
#[derive(Debug)]
pub struct GatesStaLevel {
    rate: f64,
    channels: usize,
    lanes: [Lane; 2],
    diode: Box<[f64; DIODE_POINTS]>,
    settings: GatesStaLevelSettings,
    kin: f64,
    kout: f64,
    r29: f64,
    r24: f64,
    /// Each channel's gain and delay trim (a unit's parts)
    parts: [[f64; 2]; 2],
    noise: [Noise; 2],
    noise_sigma: f64,
    fall: f64,
    up: [Upsampler<2>; 2],
    down: [Downsampler<2>; 2],
    up_low: [Upsampler<1>; 2],
    down_low: [Downsampler<1>; 2],
    os: usize,
    held: Option<f64>,
}

impl GatesStaLevel {
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        Self::with_low_latency(sample_rate, unit, channels, false)
    }

    /// Allocates (tables): never on the audio thread
    pub fn with_low_latency(sample_rate: f64, unit: Option<u64>, channels: usize, low_latency: bool) -> Self {
        let os = if low_latency { EQUATIONS_OVERSAMPLING_LOW } else { EQUATIONS_OVERSAMPLING };
        let rate = sample_rate * os as f64;
        let rate32 = sample_rate as f32;
        let draw = |seed: u64, k: u64| {
            let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        // (a unit's gain 2 % off, its delay bias 3 %)
        let gains = |i: usize| match unit.map(|s| if i == 0 { s } else { s ^ SECOND_CHANNEL }) {
            Some(s) => [1.0 + 0.02 * draw(s, 1), 1.0 + 0.03 * draw(s, 2)],
            None => [1.0, 1.0],
        };
        let mut diode_table = Box::new([0.0; DIODE_POINTS]);
        // The 6AL5, a triode-connected 12AU7 (the circuit's): plate and grid at the anode's volts
        let (_, tube) = crate::circuit::devices::TRIODES.iter().find(|(n, _)| *n == "12AU7").expect("12AU7");
        for (i, slot) in diode_table.iter_mut().enumerate() {
            let v = i as f64 * DIODE_STEP;
            *slot = tube.plate_current_value(v, v) + tube.grid_current_value(v);
        }
        let mut f = Self {
            rate,
            channels: channels.clamp(1, 2),
            lanes: [Lane::new(), Lane::new()],
            diode: diode_table,
            settings: GatesStaLevelSettings::default(),
            kin: 1.0,
            kout: 1.0,
            r29: R29_FACTORY,
            r24: R24_FACTORY,
            parts: [gains(0), gains(channels.clamp(1, 2) - 1)],
            noise: [
                Noise::new(unit.unwrap_or(0x57a) ^ super::noise::SALT),
                Noise::new(unit.unwrap_or(0x57a) ^ super::noise::SALT ^ SECOND_CHANNEL),
            ],
            noise_sigma: 0.0,
            fall: crate::math::exp(-1.0 / (METER_FALL * sample_rate)),
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
            up_low: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down_low: [Downsampler::new(rate32), Downsampler::new(rate32)],
            os,
            held: None,
        };
        // The noise referred to the 6386 grids (the output's at full gain, over the front's gain and the chain's
        // small-signal gain at rest)
        f.noise_sigma = super::noise::white_sigma(NOISE_DBU, NOISE_BAND, rate) / f.rest_gain();
        for c in 0..2 {
            for (i, s) in fit::FRONT.iter().enumerate() {
                f.lanes[c].front.set(i, s.biquad(rate));
            }
            for (i, s) in fit::MID.iter().enumerate() {
                f.lanes[c].mid.set(i, s.biquad(rate));
            }
            for (i, s) in fit::BACK.iter().enumerate() {
                f.lanes[c].back.set(i, s.biquad(rate));
            }
        }
        f.set(&GatesStaLevelSettings::default());
        f
    }

    /// The small-signal gain from the grids' differential to the output at rest, times the front's (1 kHz): what the
    /// noise at the grids is referred through
    fn rest_gain(&self) -> f64 {
        let g = 0.05;
        let mut mid = Cascade::new(3);
        let mut back = Cascade::new(3);
        for i in 0..3 {
            mid.set(i, fit::MID[i].biquad(self.rate));
            back.set(i, fit::BACK[i].biquad(self.rate));
        }
        // a short tone through the chain, in steady state, for its 1 kHz gain
        let n = (self.rate / 1000.0 * 40.0) as usize;
        let (mut s, mut c) = (0.0, 0.0);
        for k in 0..n {
            let ph = 2.0 * core::f64::consts::PI * 1000.0 * k as f64 / self.rate;
            let x = g * crate::math::sin(ph);
            let y = back.process(odd(&fit::N2, N2_STEP, mid.process(stage_one(0.0, x))));
            if k >= n / 2 {
                s += y * crate::math::sin(ph);
                c += y * crate::math::cos(ph);
            }
        }
        let out = 2.0 * (s * s + c * c).sqrt() / (n / 2) as f64;
        (out / g).max(1.0)
    }

    /// (for the fits and tests: the control line held at @p volts, the sidechain still running)
    #[doc(hidden)]
    pub fn hold(&mut self, volts: Option<f64>) {
        self.held = volts;
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn latency(&self) -> u32 {
        crate::oversampling::round_trip_latency(if self.os == EQUATIONS_OVERSAMPLING_LOW { 1 } else { 2 })
    }

    pub fn set(&mut self, s: &GatesStaLevelSettings) {
        self.settings = *s;
        self.kin = audio_taper(s.input);
        self.kout = output_gain(s.output);
        self.r29 = r29(s.ratio);
        self.r24 = r24(s.recovery);
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(Noise::reset);
        for l in &mut self.lanes {
            l.front.reset();
            l.mid.reset();
            l.back.reset();
            // (in place: a reset happens on the audio thread, when the strip switches to this unit)
            l.r = Lane::rest();
            l.envelope = [0.0; 2];
        }
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.up_low.iter_mut().for_each(Upsampler::reset);
        self.down_low.iter_mut().for_each(Downsampler::reset);
    }

    /// Channel @p c's control line (V)
    pub fn control(&self, c: usize) -> f64 {
        self.lanes[c.min(self.channels - 1)].r.n
    }

    /// The gain reduction the meter reads (dB, positive): the 6386 stage's slope at the control against at rest
    pub fn reduction(&self, c: usize) -> f64 {
        let n = self.control(c).min(0.0);
        // (the stage inverts: its tables are negative for a positive grid)
        let rest = stage_one(0.0, 0.5).abs();
        let now = stage_one(n, 0.5).abs();
        if now <= 1e-9 { 60.0 } else { (20.0 * crate::math::log10(rest / now)).clamp(0.0, 60.0) }
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.min(frame.len());
        let volts = f64::from(VOLTS_PER_UNIT);
        let dt = 1.0 / self.rate;
        for c in 0..n {
            let input = f64::from(frame[c]);
            let mut buffer = [0.0f32; 8];
            if self.os == EQUATIONS_OVERSAMPLING_LOW {
                self.up_low[c].process(&mut buffer, frame[c]);
            } else {
                self.up[c].process(&mut buffer, frame[c]);
            }
            let [gain, delay] = self.parts[c];
            let lane = &mut self.lanes[c];
            let leveling = self.settings.leveling;
            let dual = self.settings.dual;
            let (r29, r24) = (self.r29, self.r24);
            let (kin, kout) = (self.kin, self.kout);
            let tab = &self.diode;
            for sample in buffer.iter_mut().take(self.os) {
                let control = self.held.unwrap_or(if leveling { lane.r.n } else { 0.0 });
                let g = lane.front.process(f64::from(*sample) * volts) * kin + self.noise[c].sample() * self.noise_sigma;
                let p1 = stage_one(control, g);
                let g3 = lane.mid.process(p1);
                let pd = odd(&fit::N2, N2_STEP, g3);
                let y = lane.back.process(pd) * kout * gain;
                *sample = (y / volts) as f32;
                if leveling {
                    step_rectifier(&mut lane.r, tab, 0.5 * pd, dt, r29, r24, dual, delay);
                }
            }
            frame[c] = if self.os == EQUATIONS_OVERSAMPLING_LOW {
                self.down_low[c].process(&mut buffer)
            } else {
                self.down[c].process(&mut buffer)
            };
            for (e, v) in lane.envelope.iter_mut().zip([input.abs(), f64::from(frame[c]).abs()]) {
                *e = if v > *e { v } else { *e * self.fall };
            }
        }
    }

}

/// A sidechain alone (for the tests): the plates' signal @p x volts about the supply, at @p rate, [`Self::n`] its bias
#[derive(Debug)]
pub struct SideChainEquations {
    r: Rectifier,
    table: Box<[f64; DIODE_POINTS]>,
    dt: f64,
}

impl SideChainEquations {
    pub fn new(rate: f64) -> Self {
        let me = GatesStaLevel::new(48000.0, None, 1);
        Self { r: Lane::new().r, table: me.diode, dt: 1.0 / rate }
    }

    pub fn step(&mut self, x: f64, ratio: f64, recovery: f64) -> f64 {
        step_rectifier(&mut self.r, &self.table, x, self.dt, r29(ratio), r24(recovery), true, 1.0);
        self.r.n
    }
}

/// One step of the delayed rectifier from the plates' signal (+x on one plate, -x on the other), backward Euler: the
/// two cathodes and the joined plates by Newton's method (the arrow matrix solved by elimination) on the diode's
/// table, the delay bus's capacitor, then the bias network (n, q) as a 2x2
#[inline]
#[allow(clippy::too_many_arguments)]
fn step_rectifier(
    r: &mut Rectifier,
    table: &[f64; DIODE_POINTS],
    x: f64,
    dt: f64,
    r29: f64,
    r24: f64,
    dual: bool,
    delay_trim: f64,
) {
    let k = C9 / dt;
    let dx = x - r.xa;
    r.xa = x;
    let (a0, b0) = (r.a, r.b);
    let g23 = 1.0 / R23;
    let g21 = 1.0 / R21;
    // (diodes off: the two cathodes are linear, the plates at the bias: most samples)
    let (mut a, mut b, mut p) = ((k * (dx + a0) + r.d * g21) / (k + g21), (k * (b0 - dx) + r.d * g21) / (k + g21), r.n);
    if p > a || p > b {
        p = r.p.min(r.n);
        for _ in 0..3 {
            let (ia, ga) = diode(table, p - a);
            let (ib, gb) = diode(table, p - b);
            let fa = k * (dx - (a - a0)) + ia - (a - r.d) * g21;
            let fb = k * (-dx - (b - b0)) + ib - (b - r.d) * g21;
            let fp = (r.n - p) * g23 - ia - ib;
            let (aa, ab) = (k + ga + g21, k + gb + g21);
            let dp = (fp + ga * fa / aa + gb * fb / ab) / (g23 + ga + gb - ga * ga / aa - gb * gb / ab);
            let da = (fa + ga * dp) / aa;
            let db = (fb + gb * dp) / ab;
            a += da;
            b += db;
            p += dp;
        }
    }
    r.a = a;
    r.b = b;
    r.p = p;
    let kd = CD / dt;
    let supply = SUPPLY * delay_trim;
    r.d = (kd * r.d + (a + b) * g21 + supply / R28) / (kd + 2.0 * g21 + 1.0 / R28 + 1.0 / r29);
    // C10 (n - n0)/dt = (p - n)/R23 - n/R24 - (n - q)/R25; C11 (q - q0)/dt = (n - q)/R25
    let g25 = if dual { 1.0 / R25 } else { 0.0 };
    let (k10, k11) = (C10 / dt, C11 / dt);
    let qn = g25 / (k11 + g25);
    let q0 = k11 / (k11 + g25);
    let a11 = k10 + g23 + 1.0 / r24 + g25 * (1.0 - qn);
    let b1 = k10 * r.n + p * g23 + g25 * q0 * r.q;
    r.n = b1 / a11;
    r.q = q0 * r.q + qn * r.n;
}
