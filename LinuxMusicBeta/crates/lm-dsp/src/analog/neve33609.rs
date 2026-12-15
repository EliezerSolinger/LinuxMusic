//! The Neve 33609/J stereo limiter/compressor (AMS Neve technical handbook 527-149, board 11475 drawing EX11475).
//!
//! [`Neve33609`], what plays: equations. The audio path as the unit's gain (the make-up amplifier's feedback law, the
//! output transformer's step) behind the diode bridge's attenuation as a function of its control voltage (a table
//! measured from the reference circuit, `neve33609_fit.rs`), the control line as the circuit's TR9, TR13 and TR1 stage
//! (a table of C13 and C14 against the control voltage, measured the same way); the two sidechains as their parts'
//! equations: the compressor's threshold amplifier (the gain RV5 and R1 make against the threshold switch), C7 and
//! D1 clamping the amplified signal's negative peaks against TR5's reference, TR5's exponential current into the
//! ratio network (the zener, four diodes, R26 and the ratio switch's resistor, against R60: solved in closed form into
//! a table), TR8 charging C13 through R31 and the recovery switch's resistor letting it go toward the reference D11
//! gives; the limiter's phase splitter and rectifier into TR11's threshold detector, TR7, D9, and TR12 charging C14
//! through R28 (R30 too when slow), its recovery likewise. Both sidechains read the output of the sample before, as
//! the circuit's feedback does.
//!
//! [`Neve33609Circuit`], the reference: the whole channel solved at four times the host rate (`spice/neve33609.cir`:
//! T2, the pad, the bridge, the J109 followers, T1, the 10640, T3, both sidechains and the control stage).
//!
//! Read from the schematic: every value of the board. Deduced (not in the handbook): the front panel switches'
//! resistors (threshold, ratio, make-up, limit level, recovery, the AUTO networks: the handbook gives their ranges and
//! the ratio table, not the networks), the transformers' windings, the 10640's IC, the models of the transistors.
//!
//! One channel, or two as a stereo pair (the relay RL3 ties their control lines: here the larger of the two).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use super::neve33609_fit as fit;
use crate::circuit::Circuit;
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

pub const NETLIST: &str = include_str!("../../spice/neve33609.cir");

/// The compress ratio switch: the ratios and the resistors of the chain's foot that give them (found against the
/// handbook's table: the output's change for 10 dB more input with the threshold at -20 dBu, recovery 100 ms)
pub const RATIOS: [f64; 5] = [1.5, 2.0, 3.0, 4.0, 6.0];
pub const RATIO_OHMS: [f64; 5] = [101.0, 433.0, 1420.0, 3960.0, 17943.0];
/// The handbook's change of the output for 10 dB more input at each ratio
pub const RATIO_TABLE_DB: [f64; 5] = [6.5, 5.0, 3.5, 2.5, 1.5];
/// RV5 and R1, the threshold amplifier's feedback (ohms), and R4 and R40 of the 10640
pub const THRESHOLD_FEEDBACK: f64 = 35e3;
const R4: f64 = 15e3;
const R40: f64 = 1.3e3;
/// The threshold amplifier's gain against the ideal `1 + RV5 and R1 over the threshold resistor` (found against the
/// circuit's gain from the wiper to TR15's collector, 74 at 245 ohms and 124 at 148)
const STAGE_GAIN: f64 = 0.5175;
/// The amplitude (volts peak) at which that stage's gain has fallen by 3 dB
const TR15_SWING: f64 = 2.6;
/// The threshold amplifier's ideal gain (dB) at a threshold setting: `THRESHOLD_GAIN_DB -
/// dBu` (found: the input at which the 2:1 compressor reaches 1 dB of reduction is the setting)
pub const THRESHOLD_GAIN_DB: f64 = 23.2;
/// The limit level switch's series resistor (ohms) for a limit level (dBu): the sidechain's attenuation in dB is
/// `LIMIT_A0 - LIMIT_SLOPE (level - LIMIT_L0)`, from the circuit's limiting levels at two settings
pub const LIMIT_L0: f64 = 8.0;
pub const LIMIT_A0: f64 = -6.1;
pub const LIMIT_SLOPE: f64 = 0.983;
/// The detector's offset trimmed against the circuit's onset of limiting (volts)
const LIMIT_TRIM: f64 = 0.12;
const R39: f64 = 1.1e3;
/// C13 and C14 (farads) and the recovery switches' resistors: a recovery time is 2.2 time constants (10 to 90 %)
const C_STORE: f64 = 10e-6;
const RECOVERY_TAUS: f64 = 2.2;
pub const COMPRESS_RECOVERY_MS: [f64; 4] = [100.0, 400.0, 800.0, 1500.0];
pub const LIMIT_RECOVERY_MS: [f64; 4] = [50.0, 100.0, 200.0, 800.0];
/// AUTO 1 and 2: (slow, fast) recovery times (ms) of the program dependent networks (a slow resistor and a fast one
/// behind a diode: fast while the reduction is deep)
pub const COMPRESS_AUTO_MS: [(f64, f64); 2] = [(800.0, 100.0), (1500.0, 100.0)];
pub const LIMIT_AUTO_MS: [(f64, f64); 2] = [(1500.0, 50.0), (3000.0, 50.0)];
/// R28 and R30 of the limiter's attack: slow is both, fast one
const R28: f64 = 1.6e3;
const R30: f64 = 1.6e3;
/// The rail and the bridge's reference of the sidechains
const VS: f64 = 23.82;
/// The thermal voltage the circuit engine uses
const VT: f64 = 0.025_864_6;

/// Which recovery position: 0 to 3 the fixed times, 4 and 5 AUTO 1 and 2
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelSettings {
    /// COMPRESS THRESHOLD (dBu), -20 to +10
    pub compress_threshold_dbu: f64,
    /// COMPRESS RATIO: 0 to 4 for 1.5, 2, 3, 4, 6
    pub ratio: usize,
    /// COMPRESS RECOVERY: 0 to 3 for 100, 400, 800, 1500 ms; 4, 5 AUTO 1 and 2
    pub compress_recovery: usize,
    /// GAIN MAKE-UP (dB), 0 to 20 (with the compressor in)
    pub makeup_db: f64,
    pub compress_in: bool,
    /// LIMIT THRESHOLD (dBu), +4 to +15
    pub limit_threshold_dbu: f64,
    /// LIMIT RECOVERY: 0 to 3 for 50, 100, 200, 800 ms; 4, 5 AUTO 1 and 2
    pub limit_recovery: usize,
    /// LIMIT ATTACK: fast (2 ms) or slow (4 ms)
    pub limit_fast: bool,
    pub limit_in: bool,
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self {
            compress_threshold_dbu: 0.0,
            ratio: 1,
            compress_recovery: 1,
            makeup_db: 0.0,
            compress_in: true,
            limit_threshold_dbu: 8.0,
            limit_recovery: 1,
            limit_fast: false,
            limit_in: false,
        }
    }
}

/// The whole front panel: the two channels' controls, STEREO (the control lines tied) and BY-PASS
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Neve33609Settings {
    pub a: ChannelSettings,
    pub b: ChannelSettings,
    pub stereo: bool,
    pub bypass: bool,
}

/// The threshold amplifier's gain (dB) at @p dbu
pub fn threshold_gain_db(dbu: f64) -> f64 {
    THRESHOLD_GAIN_DB - dbu.clamp(-20.0, 10.0)
}

/// The threshold switch's resistor (ohms) to ground: the amplifier's gain is `1 + THRESHOLD_FEEDBACK / R`
pub fn threshold_ohms(dbu: f64) -> f64 {
    let g = crate::math::exp(threshold_gain_db(dbu) / 20.0 * core::f64::consts::LN_10);
    THRESHOLD_FEEDBACK / (g - 1.0)
}

/// The 10640's gain at make-up 0
fn amplifier_gain() -> f64 {
    1.0 + R4 / R40
}

/// The make-up switch's resistor (ohms) in parallel with R40 for @p db more gain; `OPEN` for none
pub fn makeup_ohms(db: f64) -> f64 {
    let g = amplifier_gain() * crate::math::exp(db.clamp(0.0, 20.0) / 20.0 * core::f64::consts::LN_10);
    if db <= 0.0 {
        return OPEN;
    }
    let parallel = R4 / (g - 1.0);
    1.0 / (1.0 / parallel - 1.0 / R40)
}

/// The limit switch's series resistor (ohms) for a limit level (dBu)
pub fn limit_ohms(dbu: f64) -> f64 {
    let a = LIMIT_A0 - LIMIT_SLOPE * (dbu.clamp(4.0, 15.0) - LIMIT_L0);
    R39 * (crate::math::exp(-a / 20.0 * core::f64::consts::LN_10) - 1.0)
}

/// The attenuation (linear) of the limiter's sidechain input at a limit level
fn limit_attenuation(dbu: f64) -> f64 {
    R39 / (R39 + limit_ohms(dbu))
}

pub const OPEN: f64 = 1e12;
pub const CLOSED: f64 = 0.1;

/// A recovery position's (main resistor, fast resistor behind the diode) in ohms: the main for its time over
/// [`RECOVERY_TAUS`] C13
fn recovery(position: usize, fixed: &[f64; 4], auto: &[(f64, f64); 2]) -> (f64, f64) {
    let r = |ms: f64| ms * 1e-3 / (RECOVERY_TAUS * C_STORE);
    match position {
        0..=3 => (r(fixed[position]), OPEN),
        n => {
            let (slow, fast) = auto[(n - 4).min(1)];
            (r(slow), r(fast))
        }
    }
}

pub fn compress_recovery_ohms(position: usize) -> (f64, f64) {
    recovery(position, &COMPRESS_RECOVERY_MS, &COMPRESS_AUTO_MS)
}

pub fn limit_recovery_ohms(position: usize) -> (f64, f64) {
    recovery(position, &LIMIT_RECOVERY_MS, &LIMIT_AUTO_MS)
}

/// The netlist lines between the markers (the section starting with @p from up to, not including, the one with @p to)
fn section(lines: &[&str], from: &str, to: &str) -> std::ops::Range<usize> {
    let a = lines.iter().position(|l| l.starts_with(from)).expect("marker");
    let b = lines.iter().position(|l| l.starts_with(to)).expect("marker");
    a..b
}

/// The netlist without the lines @p drop names (by element) and the sections @p cut, its `*@` lines out, @p extra
/// appended
fn variant(cut: &[(&str, &str)], drop: &[&str], extra: &str) -> String {
    let lines: Vec<&str> = NETLIST.lines().collect();
    let ranges: Vec<_> = cut.iter().map(|(a, b)| section(&lines, a, b)).collect();
    let mut s = String::new();
    for (i, l) in lines.iter().enumerate() {
        if ranges.iter().any(|r| r.contains(&i)) || l.starts_with("*@") {
            continue;
        }
        if let Some(name) = l.split_whitespace().next()
            && !l.starts_with('*')
            && drop.iter().any(|d| d.eq_ignore_ascii_case(name))
        {
            continue;
        }
        s += l;
        s.push('\n');
    }
    s + extra
}

/// The audio path with the control line an input (the second): output, wiper (RV1's), tap (T3's primary)
pub fn audio_netlist() -> String {
    let lines: Vec<&str> = NETLIST.lines().collect();
    let end = lines.iter().position(|l| l.starts_with("* Compressor sidechain")).expect("marker");
    let mut s: String = lines[..end].iter().map(|l| format!("{l}\n")).collect();
    s += "VINCTL ctl 0 0\n*@ output out so1 0\n*@ output wiper w1 0\n*@ output tap pr 0\n";
    s
}

/// The control stage (TR9, TR13, TR1 and the divider into the bridge) with C13 and C14 inputs (the second and third):
/// output the control line
pub fn control_netlist() -> String {
    variant(
        &[("* Compressor sidechain", "* The control")],
        &[],
        "VINC13 c13 0 0\nVINC14 c14 0 0\n*@ output ctl ctl 0\n*@ output x x 0\n",
    )
}

/// The limiter's detector from the rectifier's node to the charge of C14 (rb the second input): output TR12's base
pub fn limiter_netlist() -> String {
    variant(
        &[("* Compressor sidechain", "* Limiter sidechain"), ("* The control", "* End of the channel")],
        &["C11", "Q6", "R13", "R18", "R3l", "C10", "RV4", "R12", "R7l", "Q10", "R15", "R16", "C9", "C8", "R5l", "R4l", "D7", "D8", "R21", "RLIM", "R39", "Q13"],
        "VINRB rb 0 0\n*@ output b12 b12 0\n",
    )
}

/// The reference circuit's resistors for a channel's settings
pub fn panel(c: &ChannelSettings) -> Vec<(&'static str, f64)> {
    let (r_c, auto_c) = compress_recovery_ohms(c.compress_recovery);
    let (r_l, auto_l) = limit_recovery_ohms(c.limit_recovery);
    vec![
        ("RCIN", if c.compress_in { CLOSED } else { OPEN }),
        ("RTH", threshold_ohms(c.compress_threshold_dbu)),
        ("RRAT", RATIO_OHMS[c.ratio.min(4)]),
        ("RMK", if c.compress_in { makeup_ohms(c.makeup_db) } else { OPEN }),
        ("RRECC", r_c),
        ("RAUTOC", auto_c),
        ("RLIM", if c.limit_in { limit_ohms(c.limit_threshold_dbu) } else { OPEN }),
        ("RRECL", r_l),
        ("RAUTOL", auto_l),
        ("RATTL", if c.limit_fast { CLOSED } else { OPEN }),
    ]
}

/// How much faster than the host the reference circuit runs (the limiter's loop is unstable in the engine at less)
const OVERSAMPLING: usize = 4;

/// One channel of the reference, or a stereo pair of independent channels (the circuit's link is not in the netlist)
#[derive(Debug)]
pub struct Neve33609Circuit {
    circuits: Vec<Circuit>,
    up: Vec<Upsampler<2>>,
    down: Vec<Downsampler<2>>,
    probes: Vec<[f64; 6]>,
}

impl Neve33609Circuit {
    /// Solves operating points: never on the audio thread
    pub fn new(sample_rate: f64, channels: usize, settings: &Neve33609Settings) -> Self {
        let channels = channels.clamp(1, 2);
        let rate = sample_rate * OVERSAMPLING as f64;
        let circuits = (0..channels)
            .map(|_| Circuit::from_text(NETLIST, rate).expect("neve33609.cir solves"))
            .collect();
        let mut u = Self {
            circuits,
            up: (0..channels).map(|_| Upsampler::new(sample_rate as f32)).collect(),
            down: (0..channels).map(|_| Downsampler::new(sample_rate as f32)).collect(),
            probes: vec![[0.0; 6]; channels],
        };
        u.set(settings);
        u
    }

    /// The panel's values, then the operating point again
    pub fn set(&mut self, s: &Neve33609Settings) {
        for (i, c) in self.circuits.iter_mut().enumerate() {
            let ch = if i == 0 { &s.a } else { &s.b };
            let mut values = panel(ch);
            values.push(("RV1a", 2500.0));
            for (name, ohms) in values {
                let id = c.resistor(name).expect("panel resistor");
                c.set_resistance(id, ohms);
            }
            c.settle(&[0.0]).expect("operating point");
        }
    }

    /// One sample of each channel, in place
    pub fn process(&mut self, frame: &mut [f32]) {
        let volts = f64::from(VOLTS_PER_UNIT);
        for (i, x) in frame.iter_mut().enumerate().take(self.circuits.len()) {
            let mut buffer = [0.0f32; 8];
            self.up[i].process(&mut buffer, *x);
            let mut out = [0.0f64; 6];
            for k in 0..OVERSAMPLING {
                self.circuits[i].step(&[f64::from(buffer[k]) * volts], &mut out);
                buffer[k] = (out[0] / volts) as f32;
            }
            self.probes[i] = out;
            *x = self.down[i].process(&mut buffer);
        }
    }

    /// Channel @p c's control line, C13 and C14 (volts) at the last sample
    pub fn control(&self, c: usize) -> (f64, f64, f64) {
        let p = &self.probes[c.min(self.probes.len() - 1)];
        (p[3], p[4], p[5])
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The equations
// ---------------------------------------------------------------------------------------------------------------------

/// The diode and transistor models of the netlist (1N4148 and 1N4153: IS 2.52 nA, N 1.752; BC214C: IS 1e-14, BF 400)
const D_IS: f64 = 2.52e-9;
const D_N: f64 = 1.752;
const TR5_IS: f64 = 1e-14;
const TR5_BF: f64 = 400.0;
/// The compressor's parts (ohms, farads)
const R59: f64 = 430.0;
const C7: f64 = 33e-6;
const C5: f64 = 100e-6;
const R50: f64 = 47e3;
const R60: f64 = 62e3;
const R26: f64 = 47.0;
/// The zener D12's knee over its diode drop (the netlist's battery)
const ZENER_BATTERY: f64 = 2.1;
/// TR8's emitter resistance seen by C13: R31 and R51 over its gain; its base-emitter drop. TR12's likewise
const CHARGE_COMPRESS: f64 = 654.0;
const CHARGE_LIMIT_FAST: f64 = R28 + 94.0;
/// The reference D11 gives the recovery switches (volts)
const VREF: f64 = 0.5827;
/// The AUTO networks' diode: the knee (volts) its fast resistor starts to conduct at
const AUTO_KNEE: f64 = 0.45;

/// The table of the ratio network: ln of TR5's collector current from [`CHAIN_FROM`] by [`CHAIN_STEP`], the
/// voltage on the chain's top (the network is the zener, four diodes, R26 and the ratio switch's resistor, in
/// parallel with R60: explicit in the chain's current)
const CHAIN_FROM: f64 = -29.9;
const CHAIN_STEP: f64 = 25.3 / 511.0;
const CHAIN_POINTS: usize = 512;

fn chain_table(ratio_ohms: f64) -> Vec<f64> {
    let vd = D_N * VT;
    let r = R26 + ratio_ohms;
    // parametric in the chain's current i: (TR5's current, the voltage)
    let points: Vec<(f64, f64)> = (0..600)
        .map(|k| {
            let i = crate::math::exp(crate::math::log(1e-15) + k as f64 * (crate::math::log(1e-1) - crate::math::log(1e-15)) / 599.0);
            let v = ZENER_BATTERY + 5.0 * vd * crate::math::log(i / D_IS + 1.0) + i * r;
            (v / R60 + i, v)
        })
        .collect();
    (0..CHAIN_POINTS)
        .map(|k| {
            let ic = crate::math::exp(CHAIN_FROM + k as f64 * CHAIN_STEP);
            if ic <= points[0].0 {
                return ic * R60;
            }
            let j = points.partition_point(|p| p.0 < ic).min(points.len() - 1).max(1);
            let (a, b) = (points[j - 1], points[j]);
            // (interpolated in the logarithm of the current: the voltage is smooth in it)
            let f = (crate::math::log(ic) - crate::math::log(a.0)) / (crate::math::log(b.0) - crate::math::log(a.0));
            a.1 + f.clamp(0.0, 1.0) * (b.1 - a.1)
        })
        .collect()
}

#[inline]
fn lerp(table: &[f64], from: f64, step: f64, x: f64) -> f64 {
    let t = ((x - from) / step).clamp(0.0, (table.len() - 1) as f64);
    let i = (t as usize).min(table.len() - 2);
    let f = t - i as f64;
    table[i] + f * (table[i + 1] - table[i])
}

#[inline]
fn bilinear(table: &[f64], n: usize, from: f64, step: f64, x: f64, y: f64) -> f64 {
    let tx = ((x - from) / step).clamp(0.0, (n - 1) as f64);
    let ty = ((y - from) / step).clamp(0.0, (n - 1) as f64);
    let (i, j) = ((tx as usize).min(n - 2), (ty as usize).min(n - 2));
    let (fx, fy) = (tx - i as f64, ty - j as f64);
    let a = table[i * n + j] + fy * (table[i * n + j + 1] - table[i * n + j]);
    let b = table[(i + 1) * n + j] + fy * (table[(i + 1) * n + j + 1] - table[(i + 1) * n + j]);
    a + fx * (b - a)
}

/// What a channel's panel makes of its parts
#[derive(Clone, Copy, Debug)]
struct Derived {
    ratio: usize,
    /// The threshold amplifier: its gain less one, and the high pass of C5 against the threshold resistor
    extra_gain: f64,
    lp: f64,
    makeup: f64,
    attenuation: f64,
    compress_in: bool,
    limit_in: bool,
    /// The recoveries: the main release conductances and the fast ones behind the diodes (siemens), C14's charging resistor
    release_c: f64,
    auto_c: f64,
    release_l: f64,
    auto_l: f64,
    charge_l: f64,
}

/// One channel's state
#[derive(Clone, Debug)]
struct Lane {
    /// The threshold amplifier's C5 low pass state, C7's clamp offset, TR5's emitter node, C13, C14, the control line
    lp: f64,
    w: f64,
    tt: f64,
    c13: f64,
    c14: f64,
    ctl: f64,
    /// The last sample's output (volts)
    tap: f64,
    wiper: f64,
}

/// A unit's own parts: the threshold amplifier's gain, the limiter's attenuation, the make-up, off by a little
#[derive(Clone, Copy, Debug)]
struct Parts {
    threshold_db: f64,
    limit_db: f64,
    makeup_db: f64,
}

/// A 33609, one channel or a stereo pair
#[derive(Debug)]
pub struct Neve33609 {
    lanes: Vec<Lane>,
    derived: [Derived; 2],
    parts: [Parts; 2],
    settings: Neve33609Settings,
    chains: Vec<Vec<f64>>,
    dt: f64,
    /// The rest of TR5's emitter node and D2's voltage at the base
    tt0: f64,
    bd: f64,
    noise: Vec<super::noise::Noise>,
    noise_sigma: f64,
    /// The low latency mode's tables and switch: the bridge's gain (not its dB) at four times the fit's resolution
    low_latency: bool,
    atten: Vec<f64>,
}

/// The attenuation table's points a bridge step is divided into
const ATTEN_SUBSTEPS: usize = 4;

/// The manual's noise: -75 dBu, the input terminated, by-passed in; -55 dBu with the compressor in and the make-up
/// at its most (the make-up's gain adds to it)
pub const NOISE_DBU: f64 = -75.0;
const NOISE_BAND: f64 = 20000.0;

impl Neve33609 {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates: never on the audio
    /// thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let channels = channels.clamp(1, 2);
        let draw = |i: u64, k: u64| {
            let seed = unit.unwrap_or(0);
            let mut z = seed ^ i.wrapping_mul(0x0033_6090_9e37) ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let parts = |i: u64| {
            if unit.is_some() {
                // (1 % resistors and the transistors' junctions: a few tenths of a dB)
                Parts { threshold_db: 0.5 * draw(i, 1), limit_db: 0.3 * draw(i, 2), makeup_db: 0.2 * draw(i, 3) }
            } else {
                Parts { threshold_db: 0.0, limit_db: 0.0, makeup_db: 0.0 }
            }
        };
        // TR5's and D1's rest: where the current D1 passes from the rail is the current TR5 takes
        let vd = D_N * VT;
        let bd = VS - vd * crate::math::log(((VS - 0.6) / R50) / D_IS + 1.0);
        let mut tt0 = VS - 0.15;
        for _ in 0..50 {
            let id = D_IS * (crate::math::exp((VS - tt0) / vd) - 1.0);
            let ie = TR5_IS * (1.0 + 1.0 / TR5_BF) * crate::math::exp((tt0 - bd) / VT);
            let slope = -D_IS / vd * crate::math::exp((VS - tt0) / vd) - ie / VT;
            tt0 -= (id - ie) / slope;
        }
        let lane = Lane { lp: 0.0, w: 0.0, tt: tt0, c13: VREF, c14: VREF, ctl: 0.0, tap: 0.0, wiper: 0.0 };
        let d = Derived {
            ratio: 1,
            extra_gain: 0.0,
            lp: 0.0,
            makeup: 1.0,
            attenuation: 0.0,
            compress_in: true,
            limit_in: false,
            release_c: 0.0,
            auto_c: 0.0,
            release_l: 0.0,
            auto_l: 0.0,
            charge_l: 0.0,
        };
        let mut u = Self {
            lanes: vec![lane; channels],
            derived: [d; 2],
            parts: [parts(0), parts(1)],
            settings: Neve33609Settings { stereo: false, bypass: true, ..Default::default() },
            chains: RATIO_OHMS.iter().map(|r| chain_table(*r)).collect(),
            dt: 1.0 / sample_rate,
            tt0,
            bd,
            noise: (0..channels as u64)
                .map(|i| super::noise::Noise::new(unit.unwrap_or(0x33609) ^ super::noise::SALT ^ i.wrapping_mul(0x9e37_79b9)))
                .collect(),
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
            low_latency: false,
            atten: (0..(fit::BRIDGE.len() - 1) * ATTEN_SUBSTEPS + 1)
                .map(|k| {
                    let db = lerp(&fit::BRIDGE, fit::BRIDGE_FROM, fit::BRIDGE_STEP, fit::BRIDGE_FROM + k as f64 * fit::BRIDGE_STEP / ATTEN_SUBSTEPS as f64);
                    crate::math::exp(db / 20.0 * core::f64::consts::LN_10)
                })
                .collect(),
        };
        u.set(&Neve33609Settings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.lanes.len()
    }

    /// The low latency mode (the state is the same in both, so it can change at any time): the bridge's gain from a
    /// table, the output stage's soft limit by square roots, the detector's Newton iteration capped at three steps (four) and
    /// the ratio network's index from the junction's voltage (no exponential and logarithm)
    pub fn set_low_latency(&mut self, on: bool) {
        self.low_latency = on;
    }

    /// The controls; the knobs move at once (call at block rate with smoothed values)
    pub fn set(&mut self, s: &Neve33609Settings) {
        if *s == self.settings {
            return;
        }
        self.settings = *s;
        let dt = self.dt;
        for i in 0..2 {
            let c = if i == 0 { &s.a } else { &s.b };
            let p = self.parts[i];
            let rth = threshold_ohms(c.compress_threshold_dbu + p.threshold_db);
            let (r_c, fast_c) = compress_recovery_ohms(c.compress_recovery);
            let (r_l, fast_l) = limit_recovery_ohms(c.limit_recovery);
            self.derived[i] = Derived {
                ratio: c.ratio.min(4),
                extra_gain: STAGE_GAIN * (1.0 + THRESHOLD_FEEDBACK / rth) - 1.0,
                lp: 1.0 - crate::math::exp(-dt / (rth * C5)),
                makeup: crate::math::exp((c.makeup_db + p.makeup_db) / 20.0 * core::f64::consts::LN_10),
                attenuation: limit_attenuation(c.limit_threshold_dbu)
                    * crate::math::exp(p.limit_db / 20.0 * core::f64::consts::LN_10),
                compress_in: c.compress_in,
                limit_in: c.limit_in,
                release_c: 1.0 / r_c,
                auto_c: if fast_c < OPEN { 1.0 / fast_c } else { 0.0 },
                release_l: 1.0 / r_l,
                auto_l: if fast_l < OPEN { 1.0 / fast_l } else { 0.0 },
                charge_l: if c.limit_fast { CHARGE_LIMIT_FAST } else { CHARGE_LIMIT_FAST + R30 },
            };
        }
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        self.lanes.fill(Lane { lp: 0.0, w: 0.0, tt: self.tt0, c13: VREF, c14: VREF, ctl: 0.0, tap: 0.0, wiper: 0.0 });
    }

    /// The gain reduction (dB, positive) channel @p c's meter reads
    pub fn reduction(&self, c: usize) -> f64 {
        let l = &self.lanes[c.min(self.lanes.len() - 1)];
        let at = |v: f64| lerp(&fit::BRIDGE, fit::BRIDGE_FROM, fit::BRIDGE_STEP, v);
        (at(0.0) - at(l.ctl)).max(0.0)
    }

    /// (for the fit: channel @p c's compressor detector: C5's state, C7's offset, TR5's emitter node)
    #[doc(hidden)]
    pub fn detector(&self, c: usize) -> (f64, f64, f64) {
        let l = &self.lanes[c.min(self.lanes.len() - 1)];
        (l.lp, l.w, l.tt)
    }

    /// Channel @p c's control line, C13 and C14 (volts), for tests
    pub fn control(&self, c: usize) -> (f64, f64, f64) {
        let l = &self.lanes[c.min(self.lanes.len() - 1)];
        (l.ctl, l.c13, l.c14)
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.lanes.len().min(frame.len());
        let s = self.settings;
        if s.bypass {
            return;
        }
        let volts = f64::from(VOLTS_PER_UNIT);
        let dt = self.dt;
        let vd = D_N * VT;
        let low = self.low_latency;
        let iterations = if low { 3 } else { 4 };
        let ln_is = crate::math::log(TR5_IS);
        // The control lines: each channel's, or the larger of the two when linked
        let mut ctl = [self.lanes[0].ctl, self.lanes[n - 1].ctl];
        if s.stereo && n == 2 {
            let m = ctl[0].max(ctl[1]);
            ctl = [m, m];
        }
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let d = self.derived[c];
            let lane = &mut self.lanes[c];
            let atten = if low {
                lerp(&self.atten, fit::BRIDGE_FROM, fit::BRIDGE_STEP / ATTEN_SUBSTEPS as f64, ctl[c])
            } else {
                crate::math::exp(
                    lerp(&fit::BRIDGE, fit::BRIDGE_FROM, fit::BRIDGE_STEP, ctl[c]) / 20.0 * core::f64::consts::LN_10,
                )
            };
            let input = f64::from(*x) * volts;
            // The audio: the make-up (with the compressor in) and the output stage's swing
            let makeup = if d.compress_in { d.makeup } else { 1.0 };
            let linear = input * fit::UNITY * atten * makeup;
            let r = linear / fit::OUTPUT_SWING;
            let r2 = r * r;
            let r8 = r2 * r2 * r2 * r2;
            let y = if low {
                // (1 + r^8)^(1/8): the series under 0.1, the roots beyond
                if r8 < 0.1 { linear * (1.0 - r8 * (0.125 - 0.070_312_5 * r8)) } else { linear / (1.0 + r8).sqrt().sqrt().sqrt() }
            } else {
                linear / crate::math::exp(crate::math::log(1.0 + r8) / 8.0)
            };
            // The sidechains read what the amplifier made the sample before (the wiper: ahead of it)
            let wiper = input * fit::WIPER * atten;
            // --- the compressor
            if d.compress_in {
                let lp = &mut lane.lp;
                *lp += d.lp * (lane.wiper - *lp);
                let u = lane.wiper + d.extra_gain * (lane.wiper - *lp);
                // (the stage's gain falls as TR2's emitter resistance rises with the swing: 74 to 56 over the range)
                let u = u / (1.0 + (u / TR15_SWING) * (u / TR15_SWING)).sqrt();
                // tt: D1 from the rail and the coupling C7 and R59 against TR5's emitter
                let mut tt = lane.tt;
                for _ in 0..iterations {
                    let e1 = crate::math::exp((VS - tt) / vd);
                    let e5 = crate::math::exp((tt - self.bd) / VT);
                    let ie = TR5_IS * (1.0 + 1.0 / TR5_BF) * e5;
                    let current = D_IS * (e1 - 1.0) + (u - lane.w - (tt - self.tt0)) / R59 - ie;
                    let slope = -D_IS / vd * e1 - 1.0 / R59 - ie / VT;
                    let step = (current / slope).clamp(-0.2, 0.2);
                    tt -= step;
                    if step.abs() < 1e-7 {
                        break;
                    }
                }
                lane.tt = tt;
                lane.w += dt / C7 * (u - lane.w - (tt - self.tt0)) / R59;
                let table = &self.chains[d.ratio];
                let cc = if low {
                    // ln(TR5's collector current) is its junction's voltage over VT less a constant
                    lerp(table, CHAIN_FROM, CHAIN_STEP, ln_is + (tt - self.bd) / VT)
                } else {
                    let ic = TR5_IS * crate::math::exp((tt - self.bd) / VT);
                    lerp(table, CHAIN_FROM, CHAIN_STEP, crate::math::log(ic.max(1e-30)))
                };
                let charge = (cc - fit::VBE_COMPRESS - lane.c13).max(0.0) / CHARGE_COMPRESS;
                let leak = (lane.c13 - VREF) * d.release_c + (lane.c13 - VREF - AUTO_KNEE).max(0.0) * d.auto_c;
                lane.c13 = (lane.c13 + dt / C_STORE * (charge - leak)).max(VREF * 0.0);
            } else {
                lane.c13 += dt / C_STORE * -((lane.c13 - VREF) * d.release_c);
            }
            // --- the limiter
            if d.limit_in {
                let split = lane.tap * d.attenuation * fit::SPLIT;
                let rb = (split.abs() - fit::LIMIT_OFFSET - LIMIT_TRIM).max(0.0);
                let b12 = lerp(&fit::LIMB, fit::LIMB_FROM, fit::LIMB_STEP, rb);
                let charge = (b12 - fit::VBE_LIMIT - lane.c14).max(0.0) / d.charge_l;
                let leak = (lane.c14 - VREF) * d.release_l + (lane.c14 - VREF - AUTO_KNEE).max(0.0) * d.auto_l;
                lane.c14 = (lane.c14 + dt / C_STORE * (charge - leak)).max(0.0);
            } else {
                lane.c14 += dt / C_STORE * -((lane.c14 - VREF) * d.release_l);
            }
            lane.ctl = bilinear(&fit::CONTROL, fit::CONTROL_POINTS, fit::CONTROL_FROM, fit::CONTROL_STEP, lane.c13, lane.c14);
            lane.tap = y * fit::TAP;
            lane.wiper = wiper;
            let y = y + self.noise[c].sample() * self.noise_sigma * if d.compress_in { makeup } else { 1.0 };
            *x = (y / volts) as f32;
        }
    }
}
