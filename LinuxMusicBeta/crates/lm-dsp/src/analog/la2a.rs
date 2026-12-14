//! The Teletronix LA-2A leveling amplifier: the sidechain's tubes light the panel of its T4 ([`super::t4`]), whose
//! light sets the photocell that shunts the audio path's input.
//!
//! [`La2a`], what plays: equations. The attenuator (the input transformer's source, R5, R6, R7, the cell and the GAIN
//! pot, the sidechain's branch) as its resistive algebra each sample, with the cell's resistance of the moment; the
//! sidechain's emphasis (R37 across C12 into the PEAK REDUCTION pot) as its first order filter; the amplifier's
//! response and the sidechain's (to V3's plates, and from there to the panel's phosphor) as sections fitted to the
//! reference circuit's, its source resistance and gains measured from it (`la2a_fit.rs`, made by
//! `tests/la2a_fit.rs`); the panel's current from its own capacitance (i = C dv/dt); V4's swing into the panel and the
//! output stage's second harmonic, measured from the whole circuit.
//!
//! [`La2aCircuit`], the reference: the circuits solved at each sample (`spice/la2a.cir`, the audio path at twice the
//! rate; `spice/la2a-sidechain.cir`, the sidechain at the rate). Not for the audio thread: for the fits and the tests.
//!
//! One unit, or two as a stereo pair: two LA-2As whose terminals 6 and 7 are wired together (the manual's "stereo
//! set-up") have their V3s' outputs on one wire, so that both panels light from what both channels send. The pair's
//! sidechains are one circuit (both units', joined by the wire, [`La2aSettings::link`]), each its own unit.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu), at the input
//! terminals and at the output into its 600 ohm line.

use super::la2a_fit as fit;
use super::network::{Network, NetworkFilter, Part};
use super::t4::{T4, T4Params};
use crate::circuit::{Circuit, Netlist, ResistorId, VariableId};
use crate::filters::Biquad;
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

pub const AUDIO_NETLIST: &str = include_str!("../../spice/la2a.cir");
pub const SIDECHAIN_NETLIST: &str = include_str!("../../spice/la2a-sidechain.cir");

/// How much faster than the host the audio path runs
const OVERSAMPLING: usize = 2;
/// Ohms: a pot's end never quite reaches its track's end
const POT_END: f64 = 1.0;
/// Ohms of the pots
const GAIN_POT: f64 = 100e3;
const PEAK_REDUCTION_POT: f64 = 100e3;
/// R7, which the COMPRESS position shorts
const R7: f64 = 2.7e3;
const R7_SHORTED: f64 = 0.05;
/// R6, for the meter's reading
const R6: f64 = 68e3;
/// The stereo wire between the pair's terminals 6, and the same wire left off
const LINKED: f64 = 1.0;
const UNLINKED: f64 = 1e12;
/// The output's second harmonic, from the whole circuit (0.05 % at 1 V peak, in proportion to the level)
const SECOND_HARMONIC: f64 = 2.0 * 0.000_514 / 1.04;
/// The second unit of a pair is drawn from the first's seed and this
const SECOND_UNIT: u64 = 0x005e_c0d0_1a2a;

/// The front panel's and the back's controls
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct La2aSettings {
    /// GAIN, 0 to 100 as its dial
    pub gain: f64,
    /// PEAK REDUCTION, 0 to 100
    pub peak_reduction: f64,
    /// LIMIT (R7 in the attenuator) or COMPRESS (R7 shorted)
    pub limit: bool,
    /// The back's LIM. RESP. ADJ. (R37): 0 flat, 1 the most sidechain emphasis of the highs
    pub emphasis: f64,
    /// A pair's terminals 6 wired together (a single unit has none)
    pub link: bool,
}

impl Default for La2aSettings {
    fn default() -> Self {
        Self { gain: 40.0, peak_reduction: 0.0, limit: false, emphasis: 0.0, link: true }
    }
}

/// An audio taper pot's fraction at a rotation (0 to 1): 10 % at half way, as the "A" taper
pub fn audio_taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

#[derive(Debug)]
struct AudioIds {
    gain_top: ResistorId,
    gain_bottom: ResistorId,
    peak_top: ResistorId,
    peak_bottom: ResistorId,
    r7: ResistorId,
    r37: ResistorId,
    cell: VariableId,
}

/// One engine: each unit's audio path, and the units' sidechains as one circuit
#[derive(Debug)]
struct Engine {
    audio: Vec<Circuit>,
    ids: Vec<AudioIds>,
    sidechain: Circuit,
    wiper_sources: Vec<ResistorId>,
    link: Option<ResistorId>,
    /// Each unit's probes in the sidechain's output: the panel's current (across its 1 k) and voltage
    panels: Vec<(usize, usize)>,
    audio_out: [f64; 2],
    sidechain_out: Vec<f64>,
    wipers: [f64; 2],
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
}

impl Engine {
    fn new(units: &[(Netlist, Netlist)], sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let audio: Vec<Circuit> = units.iter().map(|(a, _)| Circuit::new(a, rate).expect("la2a.cir solves")).collect();
        let suffix = |i: usize| if i == 0 { "l" } else { "r" };
        let joined = if units.len() == 1 {
            units[0].1.clone()
        } else {
            let mut j = units[0].1.suffixed("l").join(&units[1].1.suffixed("r"));
            j.add_resistor("Rlink", "d3_l", "d3_r", LINKED).expect("the sidechains' V3 outputs");
            j
        };
        let sidechain = Circuit::new(&joined, sample_rate).expect("la2a-sidechain.cir solves");
        let name =
            |base: &str, i: usize| if units.len() == 1 { base.to_string() } else { format!("{base}_{}", suffix(i)) };
        let ids = audio
            .iter()
            .map(|a| AudioIds {
                gain_top: a.resistor("R1a").expect("R1a"),
                gain_bottom: a.resistor("R1b").expect("R1b"),
                peak_top: a.resistor("R2a").expect("R2a"),
                peak_bottom: a.resistor("R2b").expect("R2b"),
                r7: a.resistor("R7").expect("R7"),
                r37: a.resistor("R37").expect("R37"),
                cell: a.variable("Rcell").expect("Rcell"),
            })
            .collect();
        let wiper_sources = (0..units.len()).map(|i| sidechain.resistor(&name("Rwiper", i)).expect("Rwiper")).collect();
        let panels = (0..units.len())
            .map(|i| (sidechain.probe(&name("panel", i)).expect("panel"), sidechain.probe(&name("el", i)).expect("el")))
            .collect();
        let rate32 = sample_rate as f32;
        Self {
            link: sidechain.resistor("Rlink"),
            sidechain_out: vec![0.0; sidechain.probes()],
            audio,
            ids,
            sidechain,
            wiper_sources,
            panels,
            audio_out: [0.0; 2],
            wipers: [0.0; 2],
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
        }
    }

    fn set(&mut self, s: &La2aSettings) {
        let gain = audio_taper(s.gain / 100.0);
        let peak = audio_taper(s.peak_reduction / 100.0);
        let (top, bottom) =
            (((1.0 - peak) * PEAK_REDUCTION_POT).max(POT_END), (peak * PEAK_REDUCTION_POT).max(POT_END));
        for (audio, ids) in self.audio.iter_mut().zip(&self.ids) {
            audio.set_resistance(ids.gain_top, ((1.0 - gain) * GAIN_POT).max(POT_END));
            audio.set_resistance(ids.gain_bottom, (gain * GAIN_POT).max(POT_END));
            audio.set_resistance(ids.peak_top, top);
            audio.set_resistance(ids.peak_bottom, bottom);
            audio.set_resistance(ids.r7, if s.limit { R7 } else { R7_SHORTED });
            audio.set_resistance(ids.r37, (s.emphasis.clamp(0.0, 1.0) * 1e6).max(POT_END));
        }
        for id in &self.wiper_sources {
            self.sidechain.set_resistance(*id, top * bottom / (top + bottom));
        }
        if let Some(link) = self.link {
            self.sidechain.set_resistance(link, if s.link { LINKED } else { UNLINKED });
        }
    }

    fn reset(&mut self) {
        self.audio.iter_mut().for_each(Circuit::reset);
        self.sidechain.reset();
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.wipers = [0.0; 2];
    }

    /// The panels' currents and voltages for this sample, from the wipers' last voltages
    fn light(&mut self, panels: &mut [(f64, f64); 2]) {
        let n = self.audio.len();
        self.sidechain.step(&self.wipers[..n], &mut self.sidechain_out);
        for (u, &(current, voltage)) in self.panels.iter().enumerate() {
            panels[u] = (self.sidechain_out[current] / 1e3, self.sidechain_out[voltage]);
        }
    }

    /// The audio paths, each unit's sample in place, with each cell's resistance
    fn play(&mut self, frame: &mut [f32], cells: &[f64; 2]) {
        for (u, x) in frame.iter_mut().enumerate().take(self.audio.len()) {
            let audio = &mut self.audio[u];
            audio.set_variable(self.ids[u].cell, cells[u]);
            let mut buffer = [0.0f32; 8];
            self.up[u].process(&mut buffer, *x);
            for sample in buffer.iter_mut().take(OVERSAMPLING) {
                audio.step(&[f64::from(*sample) * f64::from(VOLTS_PER_UNIT)], &mut self.audio_out);
                *sample = (self.audio_out[0] / f64::from(VOLTS_PER_UNIT)) as f32;
            }
            *x = self.down[u].process(&mut buffer);
            self.wipers[u] = self.audio_out[1];
        }
    }
}

/// The reference circuit: an LA-2A, or a stereo pair of them
#[derive(Debug)]
pub struct La2aCircuit {
    circuit: Engine,
    t4: Vec<T4>,
    cells: [f64; 2],
    /// S, each cell's in the dark, for the meter
    dark: [f64; 2],
    settings: La2aSettings,
}

impl La2aCircuit {
    /// @p channels units (1, or 2 for a stereo pair) whose seed is @p unit (each part off its value as a built
    /// unit's are; the pair's second unit drawn from it too; `None`: reference units, every part at its value), with
    /// @p t4 for their T4s (the units' draws apply to them as well). Allocates and finds the circuits' operating
    /// points
    pub fn new(sample_rate: f64, t4: T4Params, unit: Option<u64>, channels: usize) -> Self {
        let channels = channels.clamp(1, 2);
        let seed =
            |i: usize| unit.map(|s| if i == 0 { s } else { s ^ SECOND_UNIT.wrapping_mul(0x9e37_79b9_7f4a_7c15) });
        let netlist = |text: &str, i: usize| {
            let n = Netlist::parse(text).expect("the LA-2A's netlists parse");
            match seed(i) {
                Some(s) => n.toleranced(s),
                None => n,
            }
        };
        let units: Vec<(Netlist, Netlist)> =
            (0..channels).map(|i| (netlist(AUDIO_NETLIST, i), netlist(SIDECHAIN_NETLIST, i))).collect();
        let t4s: Vec<T4Params> = (0..channels).map(|i| seed(i).map_or(t4, |s| t4.unit(s))).collect();
        let last = t4s.len() - 1;
        let mut la2a = Self {
            circuit: Engine::new(&units, sample_rate),
            t4: t4s.iter().map(|p| T4::new(*p, sample_rate)).collect(),
            cells: [1.0 / t4s[0].dark, 1.0 / t4s[last].dark],
            dark: [t4s[0].dark, t4s[last].dark],
            settings: La2aSettings { gain: -1.0, ..Default::default() },
        };
        la2a.set(&La2aSettings::default());
        la2a
    }

    pub fn channels(&self) -> usize {
        self.t4.len()
    }

    pub fn set(&mut self, settings: &La2aSettings) {
        if *settings == self.settings {
            return;
        }
        self.circuit.set(settings);
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.t4.iter_mut().for_each(T4::reset);
        self.circuit.reset();
        for (cell, dark) in self.cells.iter_mut().zip(self.dark) {
            *cell = 1.0 / dark;
        }
    }

    /// The gain reduction unit @p u's meter reads (dB, positive)
    pub fn reduction(&self, u: usize) -> f64 {
        meter(&self.settings, self.dark[u], self.cells[u])
    }

    /// Unit @p u's T4: its cell's resistance (ohms) and memory (0 to 1)
    pub fn cell(&self, u: usize) -> (f64, f64) {
        (self.cells[u], self.t4[u].memory())
    }

    /// One sample of each unit, in place (`frame`: one per channel)
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.t4.len().min(frame.len());
        let mut panels = [(0.0, 0.0); 2];
        self.circuit.light(&mut panels);
        for (u, t4) in self.t4.iter_mut().enumerate() {
            self.cells[u] = t4.step(panels[u].0, panels[u].1);
        }
        self.circuit.play(&mut frame[..n], &self.cells);
    }
}

/// The meter: the attenuator's loss against its loss with the cell dark (dB, positive)
fn meter(s: &La2aSettings, dark: f64, cell: f64) -> f64 {
    let r7 = if s.limit { R7 } else { R7_SHORTED };
    let shunt = |cell: f64| cell * GAIN_POT / (cell + GAIN_POT);
    let loss = |cell: f64| shunt(cell) / (R6 + r7 + shunt(cell));
    20.0 * crate::math::log10(loss(1.0 / dark) / loss(cell))
}

/// The reference circuits' responses for the fits (linearized at their operating points, at 96 kHz, 1 s impulses):
/// the audio path's output and wiper over its input, with the cell at @p cell ohms and @p s; the sidechain's V3
/// plates, V4's plate and the panel's voltage over its input. Each a list of (real, imaginary) at @p frequencies
pub fn reference_responses(s: &La2aSettings, cell: f64, frequencies: &[f64]) -> [Vec<(f64, f64)>; 5] {
    let rate = 96000.0;
    let n = 96000;
    // (each frequency on the 1 s record's bins, 1 Hz apart: the slowest parts' tails, V4's screen's 6.6 s, have not
    // died in it, and between bins they would leak into every frequency)
    let frequencies: Vec<f64> = frequencies.iter().map(|f| f.round().max(1.0)).collect();
    let frequencies = &frequencies[..];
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
    let units = [(Netlist::parse(AUDIO_NETLIST).unwrap(), Netlist::parse(SIDECHAIN_NETLIST).unwrap())];
    let mut engine = Engine::new(&units, rate / OVERSAMPLING as f64);
    engine.set(s);
    let audio = &mut engine.audio[0];
    audio.set_variable(engine.ids[0].cell, cell);
    audio.linearize();
    let mut out = [0.0; 2];
    let (mut o, mut w) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        audio.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut out);
        o.push(out[0]);
        w.push(out[1]);
    }
    let side = &mut engine.sidechain;
    side.linearize();
    let d3 = side.probe("d3").expect("d3");
    let el = side.probe("el").expect("el");
    let p4 = side.probe("p4").expect("p4");
    let mut probes = vec![0.0; side.probes()];
    let (mut d, mut v, mut p) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    // (the sidechain at 48 kHz: its impulse at its own rate)
    for i in 0..n / 2 {
        side.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut probes);
        d.push(probes[d3]);
        v.push(probes[el]);
        p.push(probes[p4]);
    }
    let dft48 = |h: &[f64]| -> Vec<(f64, f64)> {
        frequencies
            .iter()
            .map(|f| {
                let w = 2.0 * core::f64::consts::PI * f / (rate / 2.0);
                let (mut re, mut im) = (0.0, 0.0);
                for (k, x) in h.iter().enumerate() {
                    re += x * crate::math::cos(w * k as f64);
                    im -= x * crate::math::sin(w * k as f64);
                }
                (re, im)
            })
            .collect()
    };
    [dft(&o), dft(&w), dft48(&d), dft48(&p), dft48(&v)]
}

/// The attenuator's equations: the input transformer's source (its EMF behind [`la2a_fit::SOURCE_OHMS`]), R5 to
/// ground, R6 into node a, the sidechain's branch from a (@p branch ohms: [`branch`]), R7 into node b, the cell and
/// the GAIN pot from b to ground: the voltages at a and b over the EMF
#[inline]
pub fn attenuator(cell: f64, r7: f64, branch: f64) -> (f64, f64) {
    let par = |x: f64, y: f64| x * y / (x + y);
    let zb = par(cell, GAIN_POT);
    let zab = r7 + zb;
    let za = par(zab, branch);
    let zsa = R6 + za;
    let zs = par(zsa, 68e3);
    let vs = zs / (fit::SOURCE_OHMS + zs);
    let va = vs * za / zsa;
    (va, va * zb / zab)
}

/// R37's resistance at the emphasis knob
fn r37(emphasis: f64) -> f64 {
    (emphasis.clamp(0.0, 1.0) * 1e6).max(POT_END)
}

/// The sidechain's branch from node a, as the attenuator sees it: the PEAK REDUCTION pot after R37 across C12, its
/// impedance's magnitude at 1 kHz (|100 k + R37 / (1 + j w R37 C12)|)
pub fn branch(emphasis: f64) -> f64 {
    let r = r37(emphasis);
    let x = 2.0 * core::f64::consts::PI * 1000.0 * r * 0.001e-6;
    let d = 1.0 + x * x;
    let (re, im) = (PEAK_REDUCTION_POT + r / d, -r * x / d);
    (re * re + im * im).sqrt()
}

/// The emphasis: R37 across C12, into the PEAK REDUCTION pot (its 100 k): (1 + s R37 C12) / (1 + R37 / 100k + s R37
/// C12), by the bilinear transform at @p rate, prewarped at its zero
fn emphasis_filter(emphasis: f64, rate: f64) -> Biquad {
    let r = r37(emphasis);
    let tau = r * 0.001e-6;
    let k0 = 1.0 + r / PEAK_REDUCTION_POT;
    let w = 1.0 / tau;
    let c = if w * 0.5 / rate < 1.0 { w / crate::math::tan(w * 0.5 / rate) } else { 2.0 * rate };
    // (1 + s tau) / (k0 + s tau), s = c (1 - z^-1) / (1 + z^-1)
    let (b0, b1) = (1.0 + c * tau, 1.0 - c * tau);
    let (a0, a1) = (k0 + c * tau, k0 - c * tau);
    Biquad { b0: b0 / a0, b1: b1 / a0, b2: 0.0, a1: a1 / a0, a2: 0.0 }
}

/// A biquad's state, one channel
#[derive(Clone, Copy, Debug, Default)]
struct State([f64; 2]);

impl State {
    #[inline]
    fn run(&mut self, b: &Biquad, x: f64) -> f64 {
        let y = b.b0 * x + self.0[0];
        self.0[0] = b.b1 * x - b.a1 * y + self.0[1];
        self.0[1] = b.b2 * x - b.a2 * y;
        y
    }
}

/// One unit's equations' state
#[derive(Clone, Copy, Debug, Default)]
struct Unit {
    amp: [State; 3],
    emphasis: State,
    side: [State; 2],
    plate: [State; 2],
    /// The panel's last voltage and current (i = C dv/dt by the bilinear transform)
    last_v: f64,
    last_i: f64,
    /// The output's DC blocker: its last input and output
    blocker: (f64, f64),
}

/// The unit's own noise: the manual's 75 dB under +10 dBm at the output (-65 dBu), through the amplifier's band. It
/// enters at the amplifier's input, white; `NOISE_TO_INPUT` is what makes the output come out at that level
/// (measured by `tests/la2a.rs`, at the default settings)
pub const NOISE_DBU: f64 = -65.0;
const NOISE_TO_INPUT: f64 = 1.02;

/// The output stage's swing (volts: its clip's, at which a sine's fundamental reaches 4/pi of it: 16.3 V) and the
/// sharpness of its knee: the circuit's output tube and transformer overload at about +23 dBu (fitted to its
/// fundamental and its distortion against its input, 50 Hz and 1 kHz, `tests/la2a.rs`)
const OUTPUT_SWING: f64 = 12.9;
const OUTPUT_ORDER: f64 = 10.0;

/// The panel's capacitance (Cel)
const PANEL_FARADS: f64 = 1.5e-9;

/// From V4's plate to the panel (the schematic's parts): C11 into the panel's node, R8 to ground, the panel (its
/// 1 k and its capacitance)
fn panel_network() -> Network {
    let mut n = Network::new(4, 1, 3);
    n.add(1, 2, Part::C(0.01e-6));
    n.add(2, 0, Part::R(2.2e6));
    n.add(2, 3, Part::R(1e3));
    n.add(3, 0, Part::C(PANEL_FARADS));
    n
}

/// A unit's own parts: its amplifier's gain and its sidechain's (factors), drawn from its seed (the tubes' and the
/// resistors' spread)
#[derive(Clone, Copy, Debug)]
struct Parts {
    amp: f64,
    side: f64,
}

/// An LA-2A by its equations, or a stereo pair of them
#[derive(Debug)]
pub struct La2a {
    rate: f64,
    parts: [Parts; 2],
    t4: Vec<T4>,
    cells: [f64; 2],
    dark: [f64; 2],
    units: [Unit; 2],
    amp: [Biquad; 3],
    side: [Biquad; 2],
    plate: [Biquad; 2],
    panels: [NetworkFilter; 2],
    emphasis: Biquad,
    blocker_coefficient: f64,
    /// Each unit's own noise (its tubes': the amplifier's input), and the volts it comes in at
    noise: [super::noise::Noise; 2],
    noise_volts: f64,
    /// V4's swing: up, down, its order (the fit's)
    swing: (f64, f64, f64),
    /// The soft clips' tables: V4's (its order the fit's) and the output stage's
    swing_clip: super::dyn_fast::DriveClip,
    output_clip: super::dyn_fast::DriveClip,
    /// The settings' derived: R7, the sidechain's branch, GAIN's and PEAK REDUCTION's pot fractions
    r7: f64,
    branch: f64,
    gain: f64,
    peak: f64,
    settings: La2aSettings,
}

impl La2a {
    /// (for the fit generator: V4's swing other than the fit's)
    #[doc(hidden)]
    pub fn set_swing(&mut self, up: f64, down: f64, order: f64) {
        self.swing = (up, down, order);
        self.swing_clip = super::dyn_fast::DriveClip::new(order);
    }

    /// @p channels units (1, or 2 for a stereo pair) whose seed is @p unit (their T4s as built ones; `None`: the
    /// reference T4s), with @p t4 for their T4s. Allocates: never on the audio thread
    pub fn new(sample_rate: f64, t4: T4Params, unit: Option<u64>, channels: usize) -> Self {
        let channels = channels.clamp(1, 2);
        let seed =
            |i: usize| unit.map(|s| if i == 0 { s } else { s ^ SECOND_UNIT.wrapping_mul(0x9e37_79b9_7f4a_7c15) });
        let t4s: Vec<T4Params> = (0..channels).map(|i| seed(i).map_or(t4, |s| t4.unit(s))).collect();
        let last = t4s.len() - 1;
        let pair = |s: &[super::sections::Section; 2], rate: f64| [s[0].biquad(rate), s[1].biquad(rate)];
        let mut panel = NetworkFilter::new(sample_rate);
        panel.set(&panel_network());
        let draw = |seed: u64, k: u64| {
            let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        // (the tubes' gain, 10 %: the amplifier's feedback holds its to 3 %)
        let parts = |i: usize| match seed(i) {
            Some(s) => Parts { amp: 1.0 + 0.03 * draw(s, 1), side: 1.0 + 0.1 * draw(s, 2) },
            None => Parts { amp: 1.0, side: 1.0 },
        };
        let mut la2a = Self {
            rate: sample_rate,
            parts: [parts(0), parts(channels - 1)],
            t4: t4s.iter().map(|p| T4::new(*p, sample_rate)).collect(),
            cells: [1.0 / t4s[0].dark, 1.0 / t4s[last].dark],
            dark: [t4s[0].dark, t4s[last].dark],
            units: [Unit::default(); 2],
            amp: [fit::AMP[0].biquad(sample_rate), fit::AMP[1].biquad(sample_rate), fit::AMP[2].biquad(sample_rate)],
            side: pair(&fit::SIDE, sample_rate),
            plate: pair(&fit::PLATE, sample_rate),
            panels: [panel.clone(), panel],
            emphasis: emphasis_filter(0.0, sample_rate),
            blocker_coefficient: crate::math::exp(-2.0 * core::f64::consts::PI * 2.0 / sample_rate),
            noise: [
                super::noise::Noise::new(unit.unwrap_or(0x1a2a) ^ super::noise::SALT),
                super::noise::Noise::new(unit.unwrap_or(0x1a2a) ^ super::noise::SALT ^ SECOND_UNIT),
            ],
            noise_volts: super::noise::dbu_to_volts(NOISE_DBU) * NOISE_TO_INPUT,
            swing: (fit::SWING_UP, fit::SWING_DOWN, fit::SWING_ORDER),
            swing_clip: super::dyn_fast::DriveClip::new(fit::SWING_ORDER),
            output_clip: super::dyn_fast::DriveClip::new(OUTPUT_ORDER),
            r7: R7_SHORTED,
            branch: 0.0,
            gain: 0.0,
            peak: 0.0,
            settings: La2aSettings { gain: -1.0, ..Default::default() },
        };
        la2a.set(&La2aSettings::default());
        la2a
    }

    pub fn channels(&self) -> usize {
        self.t4.len()
    }

    /// The controls; pots move at once (call at block rate with smoothed values)
    pub fn set(&mut self, settings: &La2aSettings) {
        if *settings == self.settings {
            return;
        }
        if settings.emphasis != self.settings.emphasis {
            self.emphasis = emphasis_filter(settings.emphasis, self.rate);
        }
        self.settings = *settings;
        self.r7 = if settings.limit { R7 } else { R7_SHORTED };
        self.branch = branch(settings.emphasis);
        self.gain = audio_taper(settings.gain / 100.0);
        self.peak = audio_taper(settings.peak_reduction / 100.0);
    }

    pub fn reset(&mut self) {
        self.t4.iter_mut().for_each(T4::reset);
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        self.units = [Unit::default(); 2];
        self.panels.iter_mut().for_each(NetworkFilter::reset);
        for (cell, dark) in self.cells.iter_mut().zip(self.dark) {
            *cell = 1.0 / dark;
        }
    }

    /// The gain reduction unit @p u's meter reads (dB, positive): its attenuator's loss against its loss with its
    /// cell dark
    pub fn reduction(&self, u: usize) -> f64 {
        meter(&self.settings, self.dark[u], self.cells[u])
    }

    /// Unit @p u's T4: its cell's resistance (ohms) and memory (0 to 1)
    pub fn cell(&self, u: usize) -> (f64, f64) {
        (self.cells[u], self.t4[u].memory())
    }

    /// One sample of each unit, in place (`frame`: one per channel)
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.t4.len().min(frame.len());
        let s = self.settings;
        let volts = f64::from(VOLTS_PER_UNIT);
        let (r7, branch, gain, peak) = (self.r7, self.branch, self.gain, self.peak);
        // The sidechains to V3's plates, from the wipers (the transformer's EMF through the attenuator's node a, the
        // emphasis, the pot)
        let mut plates = [0.0f64; 2];
        let mut emf = [0.0f64; 2];
        for u in 0..n {
            emf[u] = f64::from(frame[u]) * volts * fit::EMF_PER_VOLT;
            let (va, _) = attenuator(self.cells[u], r7, branch);
            let unit = &mut self.units[u];
            let wiper = unit.emphasis.run(&self.emphasis, emf[u] * va) * peak * self.parts[u].side;
            let d = unit.side[0].run(&self.side[0], wiper);
            plates[u] = unit.side[1].run(&self.side[1], d);
        }
        // A pair's V3 outputs on one wire
        if n == 2 && s.link {
            let mean = 0.5 * (plates[0] + plates[1]);
            plates = [mean; 2];
        }
        // The panels: V4's plates (their swing, a soft clip), through C11 into the panels (their equations), the
        // panels' currents from their capacitance; the T4s
        let k = 2.0 * self.rate * PANEL_FARADS;
        for u in 0..n {
            let unit = &mut self.units[u];
            let p = unit.plate[0].run(&self.plate[0], plates[u]);
            let p = unit.plate[1].run(&self.plate[1], p);
            let (up, down, _) = self.swing;
            let p = self.swing_clip.clip(p, if p > 0.0 { up } else { down });
            let v = self.panels[u].process(p);
            let i = k * (v - unit.last_v) - unit.last_i;
            unit.last_v = v;
            unit.last_i = i;
            self.cells[u] = self.t4[u].step(i, v);
        }
        // The audio paths, with the cells of the moment
        for u in 0..n {
            let (_, vb) = attenuator(self.cells[u], r7, branch);
            let unit = &mut self.units[u];
            let mut v =
                emf[u] * vb * gain * fit::AMP_GAIN * self.parts[u].amp + self.noise[u].sample() * self.noise_volts;
            for (b, st) in self.amp.iter().zip(unit.amp.iter_mut()) {
                v = st.run(b, v);
            }
            // The output stage's second harmonic, and the output transformer that blocks its offset
            let y = v - SECOND_HARMONIC * v * v;
            let y = self.output_clip.clip(y, OUTPUT_SWING);
            let (last_in, last_out) = unit.blocker;
            let out = y - last_in + self.blocker_coefficient * last_out;
            unit.blocker = (y, out);
            frame[u] = (out / volts) as f32;
        }
    }
}
