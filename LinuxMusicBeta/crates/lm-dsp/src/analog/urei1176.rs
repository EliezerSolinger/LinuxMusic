//! The UREI 1176LN limiting amplifier (Rev D, black face).
//!
//! [`Urei1176`], what plays: equations. The audio path as the responses of its parts measured from the reference
//! circuits (the input and its transformer to the FET's drain, the preamplifier, the output amplifier: fitted
//! sections) with the gain reduction stage's law between them (the drain's level against the control voltage, measured
//! over the control's range) and the stages' swings; the sidechain as the ratio ladder and control amplifier's response
//! (fitted, per ratio) into the full wave rectifier and C22's equations: charged through ATTACK's resistance, let go
//! through RELEASE's toward the "Q" bias, the parts' values the schematic's; the levels it rests at (the rectifiers'
//! bias, the "Q" bias) measured, the rectifiers' drop and gain calibrated against the circuit in the loop
//! (`urei1176_fit.rs`, `tests/urei1176_fit.rs`).
//!
//! [`Urei1176Circuit`], the reference: its circuits solved at each sample: `spice/urei1176.cir`
//! (the input, the FET's gain reduction stage with its LN circuit, the preamplifier, the OUTPUT pot),
//! `spice/urei1176-output.cir` (the 1108-style class A output amplifier into its transformer) and
//! `spice/urei1176-sidechain.cir` (the ratio ladders, the control amplifier, the full wave rectifier, ATTACK and
//! RELEASE into C22), all at twice the rate. The sidechain reads the preamplifier's output and its control voltage
//! reaches the FET's gate one sample (of twice the rate) later.
//!
//! One unit, or two as a stereo pair: the 1176SA stereo adapter ties the two units' control lines (their C22s) so that
//! "the signal with the larger peak-to-peak amplitude will cause the same amount of gain reduction in both limiters"
//! (the manual). The pair's sidechains are one circuit, each its own unit.
//!
//! Each unit is calibrated as the factory's procedure does ("Q" bias: R59 turned until the output falls by 1 dB), so
//! that a unit whose FET is off its type's threshold limits as its type does.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use super::urei1176_fit as fit;
use crate::circuit::devices::Jfet;
use crate::circuit::{Circuit, Element, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

pub const AUDIO_NETLIST: &str = include_str!("../../spice/urei1176.cir");
pub const OUTPUT_NETLIST: &str = include_str!("../../spice/urei1176-output.cir");
pub const SIDECHAIN_NETLIST: &str = include_str!("../../spice/urei1176-sidechain.cir");

/// How much faster than the host the circuits run
const OVERSAMPLING: usize = 2;
/// Ohms: a pot's end never quite reaches its track's end; a pushed button; a button out
const POT_END: f64 = 1.0;
const CLOSED: f64 = 0.1;
const OPEN: f64 = 1e12;
/// INPUT's bridged "T": its impedance, and its attenuation from its first mark to full clockwise
const INPUT_POT: f64 = 600.0;
const INPUT_RANGE_DB: f64 = 48.0;
/// INPUT's dial: off under this, its first mark (48 dB) here
const INPUT_OFF: f64 = 2.0;
const INPUT_FIRST_MARK: f64 = 4.0;
/// Ohms of the pots
const OUTPUT_POT: f64 = 250e3;
const ATTACK_POT: f64 = 25e3;
const RELEASE_POT: f64 = 5e6;
const Q_BIAS_POT: f64 = 2e3;
/// The "Q" bias's target: the gate this far over the FET's threshold (under it: the LN's half of the audio on the gate
/// opens the channel on the peaks), where UREI's procedure leaves it (0 dB in, the output 1 dB down at +5 dBu; found
/// by `tests/urei1176.rs`)
pub const Q_BIAS_OVER: f64 = -0.0071;
/// R5, the gain reduction stage's series resistor, for the meter
const R5: f64 = 27e3;
/// The 1176SA's tie between the pair's control lines, and the same left off
const LINKED: f64 = 1.0;
const UNLINKED: f64 = 1e12;
/// The second unit of a pair is drawn from the first's seed and this
const SECOND_UNIT: u64 = 0x0001_1765_a5a5;

/// The RATIO buttons
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ratio {
    Four,
    Eight,
    Twelve,
    Twenty,
    /// All four pushed in together
    All,
}

/// The front panel, and the stereo adapter
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Urei1176Settings {
    /// INPUT and OUTPUT, 0 to 50 as the knobs turn (INPUT: off under 2, 48 dB at 4 to 0 dB at 50)
    pub input: f64,
    pub output: f64,
    /// ATTACK and RELEASE, 1 to 7 as their dials (7 the fastest)
    pub attack: f64,
    pub release: f64,
    pub ratio: Ratio,
    /// The gain reduction switched off (the reissue's ATTACK "OFF"): the sidechain's input disconnected
    pub off: bool,
    /// A pair's control lines tied by the 1176SA (a single unit has none)
    pub link: bool,
}

impl Default for Urei1176Settings {
    fn default() -> Self {
        Self { input: 24.0, output: 24.0, attack: 4.0, release: 4.0, ratio: Ratio::Four, off: false, link: true }
    }
}

/// The gain at both knobs full (dB; `tests/urei1176.rs`: 45.3 dB)
pub const MAX_GAIN_DB: f64 = 45.3;

/// The INPUT knob that attenuates @p db (0 to 48)
pub fn input_for_attenuation(db: f64) -> f64 {
    50.0 - db.clamp(0.0, INPUT_RANGE_DB) * (50.0 - INPUT_FIRST_MARK) / INPUT_RANGE_DB
}

/// The OUTPUT knob that makes the gain unity with INPUT attenuating @p attenuation_db (as far as the pot reaches: its
/// full travel gives [`MAX_GAIN_DB`] less the attenuation)
pub fn output_for_unity(attenuation_db: f64) -> f64 {
    let share = crate::math::exp((attenuation_db - MAX_GAIN_DB) / 20.0 * core::f64::consts::LN_10).clamp(0.0, 1.0);
    let k = 2.0 * crate::math::log(9.0);
    50.0 * crate::math::log(1.0 + share * (crate::math::exp(k) - 1.0)) / k
}

/// A log taper pot's fraction at a rotation (0 to 1): 10 % at half way
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

/// INPUT's two arms (bridge, shunt): R1A R1B = 600 squared, its attenuation even in dB along the dial as its marks
/// are, 48 dB at 4 to none full clockwise (50), off at its stop (under 2; the pots' tapers are not published, the
/// dial's marks are)
fn input_arms(input: f64) -> (f64, f64) {
    if input < INPUT_OFF {
        return (OPEN, POT_END);
    }
    let decibels = INPUT_RANGE_DB * (50.0 - input.clamp(INPUT_FIRST_MARK, 50.0)) / (50.0 - INPUT_FIRST_MARK);
    let excess = crate::math::exp(decibels / 20.0 * core::f64::consts::LN_10) - 1.0;
    ((INPUT_POT * excess).max(POT_END), (INPUT_POT / excess).min(OPEN))
}

/// The buttons' resistors: (signal deck, bias deck) of button @p i (4:1 to 20:1)
fn buttons(s: &Urei1176Settings, i: usize) -> (f64, f64) {
    let pushed = match s.ratio {
        Ratio::All => true,
        Ratio::Four => i == 0,
        Ratio::Eight => i == 1,
        Ratio::Twelve => i == 2,
        Ratio::Twenty => i == 3,
    };
    (if pushed && !s.off { CLOSED } else { OPEN }, if pushed { CLOSED } else { OPEN })
}

/// The unit's FET
fn fet(netlist: &Netlist) -> Jfet {
    netlist
        .elements
        .iter()
        .find_map(|e| match e {
            Element::Jfet { transistor, .. } => Some(*transistor),
            _ => None,
        })
        .expect("the gain reduction FET")
}

/// The factory's "Q" bias (the manual: ATTACK off, 20:1): R59's position (0 at R83, 1 at R35) where the gate rests
/// @p over volts over the FET's threshold, and the gate's voltage there
fn q_bias(sidechain: &Netlist, threshold: f64, over: f64, rate: f64) -> (f64, f64) {
    let mut c = Circuit::new(sidechain, rate).expect("urei1176-sidechain.cir solves");
    let r = |c: &Circuit, name: &str| c.resistor(name).unwrap_or_else(|| panic!("{name}"));
    let signal = ["RS4", "RS8", "RS12", "RS20"].map(|n| r(&c, n));
    let bias = ["RT4", "RT8", "RT12", "RT20"].map(|n| r(&c, n));
    let (a, b) = (r(&c, "R59a"), r(&c, "R59b"));
    let mut resting = |position: f64| -> f64 {
        for i in 0..4 {
            c.set_resistance(signal[i], OPEN);
            c.set_resistance(bias[i], if i == 3 { CLOSED } else { OPEN });
        }
        c.set_resistance(a, (position * Q_BIAS_POT).max(POT_END));
        c.set_resistance(b, ((1.0 - position) * Q_BIAS_POT).max(POT_END));
        c.settle(&[]).expect("the sidechain's operating point");
        let mut out = [0.0; 2];
        c.step(&[0.0], &mut out);
        out[0]
    };
    let target = threshold + over;
    // (the gate falls as the wiper goes from R83, at ground, toward R35, at -10 V); a unit whose trim cannot reach
    // its FET's threshold rests where the trim's end puts it
    if resting(0.0) < target {
        return (0.0, resting(0.0));
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let middle = 0.5 * (low + high);
        if resting(middle) < target {
            high = middle;
        } else {
            low = middle;
        }
    }
    let position = 0.5 * (low + high);
    (position, resting(position))
}

#[derive(Debug)]
struct UnitIds {
    bridge: ResistorId,
    shunt: ResistorId,
    out_top: ResistorId,
    out_bottom: ResistorId,
}

#[derive(Debug)]
struct SidechainIds {
    signal: [ResistorId; 4],
    bias: [ResistorId; 4],
    attack_rectifier: ResistorId,
    attack_gate: ResistorId,
    release_top: ResistorId,
    release_bottom: ResistorId,
}

/// One unit's netlists, and its calibration
struct Unit {
    audio: Netlist,
    output: Netlist,
    sidechain: Netlist,
    position: f64,
    rest: f64,
}

/// One engine: each unit's audio path and output amplifier, and the units' sidechains as one circuit
#[derive(Debug)]
struct Engine {
    audio: Vec<Circuit>,
    output: Vec<Circuit>,
    ids: Vec<UnitIds>,
    sidechain: Circuit,
    sidechain_ids: Vec<SidechainIds>,
    link: Option<ResistorId>,
    /// Each unit's control line in the sidechain's probes
    controls: Vec<usize>,
    audio_out: [f64; 4],
    output_out: [f64; 1],
    sidechain_out: Vec<f64>,
    /// Each unit's preamplifier output and control voltage, from the last (sub)sample
    preamp: [f64; 2],
    control: [f64; 2],
    rest: [f64; 2],
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
}

impl Engine {
    fn new(units: &[Unit], sample_rate: f64, settings: &Urei1176Settings) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
        let n = units.len();
        let suffix = |i: usize| if i == 0 { "l" } else { "r" };
        let name = |base: &str, i: usize| if n == 1 { base.to_string() } else { format!("{base}_{}", suffix(i)) };
        let joined = if n == 1 {
            units[0].sidechain.clone()
        } else {
            let mut j = units[0].sidechain.suffixed("l").join(&units[1].sidechain.suffixed("r"));
            j.add_resistor("Rlink", "gr_l", "gr_r", UNLINKED).expect("the sidechains' control lines");
            j
        };
        let mut sidechain = Circuit::new(&joined, rate).expect("urei1176-sidechain.cir solves");
        let r = |c: &Circuit, name: &str| c.resistor(name).unwrap_or_else(|| panic!("{name}"));
        let sidechain_ids: Vec<SidechainIds> = (0..n)
            .map(|i| SidechainIds {
                signal: ["RS4", "RS8", "RS12", "RS20"].map(|b| r(&sidechain, &name(b, i))),
                bias: ["RT4", "RT8", "RT12", "RT20"].map(|b| r(&sidechain, &name(b, i))),
                attack_rectifier: r(&sidechain, &name("R55a", i)),
                attack_gate: r(&sidechain, &name("R55b", i)),
                release_top: r(&sidechain, &name("R56a", i)),
                release_bottom: r(&sidechain, &name("R56b", i)),
            })
            .collect();
        // Each unit's "Q" bias trim where its calibration left it
        for (i, unit) in units.iter().enumerate() {
            let (a, b) = (r(&sidechain, &name("R59a", i)), r(&sidechain, &name("R59b", i)));
            sidechain.set_resistance(a, (unit.position * Q_BIAS_POT).max(POT_END));
            sidechain.set_resistance(b, ((1.0 - unit.position) * Q_BIAS_POT).max(POT_END));
        }
        let controls = (0..n).map(|i| sidechain.probe(&name("gr", i)).expect("gr")).collect();
        let mut audio: Vec<Circuit> =
            units.iter().map(|u| Circuit::new(&u.audio, rate).expect("urei1176.cir solves")).collect();
        let output: Vec<Circuit> =
            units.iter().map(|u| Circuit::new(&u.output, rate).expect("urei1176-output.cir solves")).collect();
        let ids = audio
            .iter()
            .map(|a| UnitIds {
                bridge: r(a, "R1A"),
                shunt: r(a, "R1B"),
                out_top: r(a, "R23a"),
                out_bottom: r(a, "R23b"),
            })
            .collect();
        for (a, u) in audio.iter_mut().zip(units) {
            a.settle(&[0.0, u.rest]).expect("the 1176's operating point");
        }
        let rate32 = sample_rate as f32;
        let mut rest = [0.0; 2];
        for (r, u) in rest.iter_mut().zip(units) {
            *r = u.rest;
        }
        let mut e = Self {
            link: sidechain.resistor("Rlink"),
            sidechain_out: vec![0.0; sidechain.probes()],
            audio,
            output,
            ids,
            sidechain,
            sidechain_ids,
            controls,
            audio_out: [0.0; 4],
            output_out: [0.0],
            preamp: [0.0; 2],
            control: rest,
            rest,
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
        };
        e.set(settings);
        e.sidechain.settle(&vec![0.0; n]).expect("the sidechain's operating point");
        e
    }

    fn set(&mut self, s: &Urei1176Settings) {
        let (bridge, shunt) = input_arms(s.input);
        let output = taper(s.output / 50.0);
        for (audio, ids) in self.audio.iter_mut().zip(&self.ids) {
            audio.set_resistance(ids.bridge, bridge);
            audio.set_resistance(ids.shunt, shunt);
            audio.set_resistance(ids.out_top, ((1.0 - output) * OUTPUT_POT).max(POT_END));
            audio.set_resistance(ids.out_bottom, (output * OUTPUT_POT).max(POT_END));
        }
        // ATTACK: its pot's part from the wiper to C22 (7: none); RELEASE: its part above the wiper (7: none)
        let attack = ((7.0 - s.attack.clamp(1.0, 7.0)) / 6.0 * ATTACK_POT).max(POT_END);
        let release = ((7.0 - s.release.clamp(1.0, 7.0)) / 6.0 * RELEASE_POT).max(POT_END);
        for ids in &self.sidechain_ids {
            for i in 0..4 {
                let (signal, bias) = buttons(s, i);
                self.sidechain.set_resistance(ids.signal[i], signal);
                self.sidechain.set_resistance(ids.bias[i], bias);
            }
            self.sidechain.set_resistance(ids.attack_gate, attack);
            self.sidechain.set_resistance(ids.attack_rectifier, (ATTACK_POT - attack).max(POT_END));
            self.sidechain.set_resistance(ids.release_top, release);
            self.sidechain.set_resistance(ids.release_bottom, (RELEASE_POT - release).max(POT_END));
        }
        if let Some(link) = self.link {
            self.sidechain.set_resistance(link, if s.link { LINKED } else { UNLINKED });
        }
    }

    fn reset(&mut self) {
        self.audio.iter_mut().for_each(Circuit::reset);
        self.output.iter_mut().for_each(Circuit::reset);
        self.sidechain.reset();
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.preamp = [0.0; 2];
        self.control = self.rest;
    }

    /// One subsample of every unit (@p x: each unit's input, replaced by its output)
    #[inline]
    fn step(&mut self, x: &mut [f32]) {
        let n = self.audio.len();
        for (u, v) in x.iter_mut().enumerate().take(n) {
            self.audio[u].step(&[f64::from(*v) * f64::from(VOLTS_PER_UNIT), self.control[u]], &mut self.audio_out);
            self.preamp[u] = self.audio_out[1];
            self.output[u].step(&[self.audio_out[0]], &mut self.output_out);
            *v = (self.output_out[0] / f64::from(VOLTS_PER_UNIT)) as f32;
        }
        self.sidechain.step(&self.preamp[..n], &mut self.sidechain_out);
        for (c, &probe) in self.control.iter_mut().zip(&self.controls) {
            *c = self.sidechain_out[probe];
        }
    }

    /// One sample of each unit, in place
    fn play(&mut self, frame: &mut [f32]) {
        let n = self.audio.len().min(frame.len());
        let mut buffers = [[0.0f32; 8]; 2];
        for u in 0..n {
            self.up[u].process(&mut buffers[u], frame[u]);
        }
        for k in 0..OVERSAMPLING {
            let mut x = [0.0f32; 2];
            for u in 0..n {
                x[u] = buffers[u][k];
            }
            self.step(&mut x[..n]);
            for u in 0..n {
                buffers[u][k] = x[u];
            }
        }
        for u in 0..n {
            frame[u] = self.down[u].process(&mut buffers[u]);
        }
    }
}

/// The reference circuits: a 1176LN, or a stereo pair of them on a 1176SA
#[derive(Debug)]
pub struct Urei1176Circuit {
    circuit: Engine,
    /// Each unit's FET (threshold, beta), for the meter
    fets: [(f64, f64); 2],
    settings: Urei1176Settings,
}

impl Urei1176Circuit {
    /// @p channels units (1, or 2 for a stereo pair) whose seed is @p unit (each part off its value as a built unit's
    /// are; the pair's second unit drawn from it too; `None`: reference units, every part at its value), each
    /// calibrated. Allocates and solves operating points: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        Self::with_q_bias(sample_rate, unit, channels, Q_BIAS_OVER)
    }

    /// [`Self::new`] with each unit's "Q" bias resting its FET's gate @p over volts over its threshold (to find the
    /// factory's)
    pub fn with_q_bias(sample_rate: f64, unit: Option<u64>, channels: usize, over: f64) -> Self {
        Self::with(sample_rate, unit, channels, over, &Urei1176Settings::default())
    }

    /// [`Self::new`] at rest with @p settings already (the sidechain's operating point theirs: a ratio switched at
    /// once moves the rectifiers' bias over seconds, C21's)
    pub fn with_settings(sample_rate: f64, unit: Option<u64>, channels: usize, settings: &Urei1176Settings) -> Self {
        Self::with(sample_rate, unit, channels, Q_BIAS_OVER, settings)
    }

    fn with(sample_rate: f64, unit: Option<u64>, channels: usize, over: f64, settings: &Urei1176Settings) -> Self {
        let channels = channels.clamp(1, 2);
        let seed =
            |i: usize| unit.map(|s| if i == 0 { s } else { s ^ SECOND_UNIT.wrapping_mul(0x9e37_79b9_7f4a_7c15) });
        let netlist = |text: &str, i: usize| {
            let n = Netlist::parse(text).expect("the 1176's netlists parse");
            match seed(i) {
                Some(s) => n.toleranced(s),
                None => n,
            }
        };
        let mut fets = [(0.0, 0.0); 2];
        let units: Vec<Unit> = (0..channels)
            .map(|i| {
                let audio = netlist(AUDIO_NETLIST, i);
                let sidechain = netlist(SIDECHAIN_NETLIST, i);
                let f = fet(&audio);
                fets[i] = (f.threshold, f.beta);
                let (position, rest) = q_bias(&sidechain, f.threshold, over, sample_rate * OVERSAMPLING as f64);
                Unit { audio, output: netlist(OUTPUT_NETLIST, i), sidechain, position, rest }
            })
            .collect();
        if channels == 1 {
            fets[1] = fets[0];
        }
        let mut u = Self {
            circuit: Engine::new(&units, sample_rate, settings),
            fets,
            settings: Urei1176Settings { input: -1.0, ..Default::default() },
        };
        u.set(settings);
        u
    }

    pub fn channels(&self) -> usize {
        self.circuit.audio.len()
    }

    /// The controls; pots and buttons move at once (call at block rate with smoothed values)
    pub fn set(&mut self, settings: &Urei1176Settings) {
        if *settings == self.settings {
            return;
        }
        self.circuit.set(settings);
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.circuit.reset();
    }

    fn playing(&self) -> &Engine {
        &self.circuit
    }

    /// The gain reduction (dB, positive) unit @p u's meter reads: the gain reduction stage's divider, R5 against the
    /// FET's channel (its resistance at the control voltage: the meter's FET, Q11, matched to Q1, sits on the control
    /// line before R7, without the audio the LN puts on Q1's gate), against the divider at rest (the meter's zero)
    pub fn reduction(&self, u: usize) -> f64 {
        let e = self.playing();
        let u = u.min(e.audio.len() - 1);
        let (threshold, beta) = self.fets[u];
        let divider = |gate: f64| {
            let over = gate - threshold;
            if over <= 0.0 { 1.0 } else { 1.0 / (1.0 + R5 * 2.0 * beta * over) }
        };
        (20.0 * crate::math::log10(divider(e.rest[u]) / divider(e.control[u]))).max(0.0)
    }

    /// Unit @p u's control voltage and its resting voltage (V), for tests
    pub fn control(&self, u: usize) -> (f64, f64) {
        let e = self.playing();
        (e.control[u], e.rest[u])
    }

    /// Samples each circuit of unit @p u had to solve by continuation (audio, output, the sidechain), for tests
    pub fn restarts(&self, u: usize) -> [u64; 3] {
        let e = self.playing();
        [e.audio[u].restarts, e.output[u].restarts, e.sidechain.restarts]
    }

    /// One sample of each unit, in place (`frame`: one per channel)
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels().min(frame.len());
        self.circuit.play(&mut frame[..n]);
    }
}

/// What the reference circuits measure, for the fit generator and the tests (one reference unit, calibrated)
#[derive(Clone, Debug)]
pub struct Reference {
    /// The FET's threshold and beta, and the control line's resting voltage (the "Q" bias)
    pub fet: (f64, f64),
    pub rest: f64,
    /// Responses (real, imaginary) at the frequencies asked: the input to the FET's drain, to the preamplifier's output
    /// and to the OUTPUT pot's wiper, at rest; the output amplifier, its input to the line
    pub drain: Vec<(f64, f64)>,
    pub preamp: Vec<(f64, f64)>,
    pub wiper: Vec<(f64, f64)>,
    pub output: Vec<(f64, f64)>,
    /// The gain reduction stage's law: (control volts, the preamplifier's output over its output at rest, at 1 kHz)
    pub law: Vec<(f64, f64)>,
    /// Per ratio (4:1, 8:1, 12:1, 20:1, all): the preamplifier's output to the rectifiers' two inputs, their bias, and
    /// the control line's rest (the "Q" bias, less what the diodes leak; the ladder's taps move it)
    pub sidechain: Vec<RatioReference>,
}

/// One ratio's sidechain, measured: the two rectifiers' inputs' responses, their bias, the control's rest
pub type RatioReference = (Vec<(f64, f64)>, Vec<(f64, f64)>, f64, f64);

/// The 1176's reference circuits measured at @p frequencies with the controls at @p s (linearized at their operating
/// points, 1 s impulses at 96 kHz, the frequencies on the record's bins), the gain reduction stage's law at @p
/// controls volts over the rest
pub fn reference(s: &Urei1176Settings, frequencies: &[f64], controls: &[f64]) -> Reference {
    let rate = 96000.0;
    let n = 96000usize;
    let frequencies: Vec<f64> = frequencies.iter().map(|f| f.round().max(1.0)).collect();
    let dft = |h: &[f64], f: f64| -> (f64, f64) {
        let w = 2.0 * core::f64::consts::PI * f / rate;
        let (mut re, mut im) = (0.0, 0.0);
        for (k, v) in h.iter().enumerate() {
            re += v * crate::math::cos(w * k as f64);
            im -= v * crate::math::sin(w * k as f64);
        }
        (re, im)
    };
    let all = |h: &[f64]| -> Vec<(f64, f64)> { frequencies.iter().map(|f| dft(h, *f)).collect() };
    let audio = Netlist::parse(AUDIO_NETLIST).unwrap();
    let sidechain = Netlist::parse(SIDECHAIN_NETLIST).unwrap();
    let f = fet(&audio);
    let (position, rest) = q_bias(&sidechain, f.threshold, Q_BIAS_OVER, rate);
    let unit = || Unit {
        audio: audio.clone(),
        output: Netlist::parse(OUTPUT_NETLIST).unwrap(),
        sidechain: sidechain.clone(),
        position,
        rest,
    };
    let engine = |s: &Urei1176Settings| Engine::new(&[unit()], rate / OVERSAMPLING as f64, s);
    // The audio path at rest
    let mut e = engine(s);
    let a = &mut e.audio[0];
    a.settle(&[0.0, rest]).expect("the 1176's operating point");
    a.linearize();
    let mut out = [0.0; 4];
    let (mut d, mut p, mut w) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        a.step(&[if i == 0 { 1.0 } else { 0.0 }, rest], &mut out);
        w.push(out[0]);
        p.push(out[1]);
        d.push(out[3]);
    }
    let o = &mut e.output[0];
    o.linearize();
    let mut one = [0.0; 1];
    let line: Vec<f64> = (0..n)
        .map(|i| {
            o.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut one);
            one[0]
        })
        .collect();
    // The law: the preamplifier's level at 1 kHz with the control at each voltage
    let at_rest = {
        let c = dft(&p, 1000.0);
        (c.0 * c.0 + c.1 * c.1).sqrt()
    };
    let law = controls
        .iter()
        .map(|over| {
            let v = rest + over;
            let mut e = engine(s);
            let a = &mut e.audio[0];
            a.settle(&[0.0, v]).expect("the 1176's operating point");
            a.linearize();
            let mut out = [0.0; 4];
            let h: Vec<f64> = (0..n)
                .map(|i| {
                    a.step(&[if i == 0 { 1.0 } else { 0.0 }, v], &mut out);
                    out[1]
                })
                .collect();
            let c = dft(&h, 1000.0);
            (v, (c.0 * c.0 + c.1 * c.1).sqrt() / at_rest)
        })
        .collect();
    // The sidechain, each ratio
    let ratios = [Ratio::Four, Ratio::Eight, Ratio::Twelve, Ratio::Twenty, Ratio::All];
    let sidechain = ratios
        .iter()
        .map(|r| {
            let mut e = engine(&Urei1176Settings { ratio: *r, ..*s });
            let c = &mut e.sidechain;
            c.settle(&[0.0]).expect("the sidechain's operating point");
            let (mid, a2, a3, qb) =
                (c.probe("bias").unwrap(), c.probe("a2").unwrap(), c.probe("a3").unwrap(), c.probe("gr").unwrap());
            let mut probes = vec![0.0; c.probes()];
            c.step(&[0.0], &mut probes);
            let bias = probes[mid];
            let q_node = probes[qb];
            c.linearize();
            let (mut x2, mut x3) = (Vec::with_capacity(n), Vec::with_capacity(n));
            for i in 0..n {
                c.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut probes);
                x2.push(probes[a2] - bias);
                x3.push(probes[a3] - bias);
            }
            (all(&x2), all(&x3), bias, q_node)
        })
        .collect();
    Reference {
        fet: (f.threshold, f.beta),
        rest,
        drain: all(&d),
        preamp: all(&p),
        wiper: all(&w),
        output: all(&line),
        law,
        sidechain,
    }
}

/// C22, the control line's capacitor; the attack's fixed resistor (R54, across ATTACK's part to the rectifiers); the
/// release's (R57, across RELEASE's other part)
const C22: f64 = 0.22e-6;
/// The rectifiers' diodes (D2, D3: the netlist's D333): saturation current and emission coefficient, and the thermal
/// voltage
const DIODE_IS: f64 = 2.52e-9;
const DIODE_N: f64 = 1.752;
const THERMAL: f64 = 0.025_85;

/// The current through a diode and @p ohms in series with @p volts across both (forward only: what leaks back is in
/// the rest): the equation solved, what [`DiodeTable`] tabulates
fn diode_current(volts: f64, ohms: f64) -> f64 {
    if volts <= 0.0 {
        return 0.0;
    }
    let nvt = DIODE_N * THERMAL;
    // v = n Vt ln(1 + i / Is) + i R: Newton on i from the resistor's guess, kept above 0
    let mut i = (volts / ohms).min(DIODE_IS * (crate::math::exp((volts / nvt).min(60.0)) - 1.0));
    for _ in 0..8 {
        let f = nvt * crate::math::log(1.0 + i / DIODE_IS) + i * ohms - volts;
        let df = nvt / (DIODE_IS + i) + ohms;
        let next = (i - f / df).max(0.0);
        if (next - i).abs() <= 1e-12 + 1e-9 * i {
            i = next;
            break;
        }
        i = next;
    }
    i
}
const R54: f64 = 470.0;
const R57: f64 = 270e3;
/// The control line's laws' grid: the control voltage from [`LAW_FROM`] by [`LAW_STEP`]
pub const LAW_FROM: f64 = -2.4;
pub const LAW_STEP: f64 = 0.02;
pub const LAW_POINTS: usize = 211;

/// The rectifier diode's current as a table of the voltage across diode and resistance (the equation is explicit the
/// other way round, and so is the slope: a cubic Hermite interpolation serves, error under 5e-9 of the current or of
/// a microampere): uniform nodes a thirty-sixth of the diode's thermal voltage apart where the current rises
/// exponentially, then a geometric grid (64 to the octave, found from the float's bits) out to [`DiodeTable::TOP`]
/// volts, past which the current is solved the long way. Rebuilt when ATTACK moves the resistance
#[derive(Clone, Debug)]
struct DiodeTable {
    ohms: f64,
    /// (i, di/dv) at the uniform nodes, 0 to [`DiodeTable::KNEE`] volts, and at the geometric ones from there
    uniform: Vec<[f64; 2]>,
    geometric: Vec<[f64; 2]>,
}

impl DiodeTable {
    const KNEE: f64 = 2.0;
    const UNIFORM: usize = 1700;
    const SUB: u32 = 6;
    const OCTAVES: usize = 6;
    const TOP: f64 = Self::KNEE * (1 << Self::OCTAVES) as f64;

    fn node(ohms: f64, v: f64) -> [f64; 2] {
        let nvt = DIODE_N * THERMAL;
        let mut i = diode_current(v, ohms);
        if i > 0.0 {
            // (polished: the solver stops at 1e-12 A, a node must not)
            for _ in 0..3 {
                i -= (ohms * i + nvt * crate::math::log(1.0 + i / DIODE_IS) - v) / (ohms + nvt / (DIODE_IS + i));
            }
        }
        [i, 1.0 / (ohms + nvt / (DIODE_IS + i))]
    }

    fn new(ohms: f64) -> Self {
        let mut t = Self {
            ohms,
            uniform: vec![[0.0; 2]; Self::UNIFORM + 1],
            geometric: vec![[0.0; 2]; (Self::OCTAVES << Self::SUB) + 1],
        };
        t.refill(ohms);
        t
    }

    /// The table for resistance @p ohms, overwritten in place (no allocation)
    fn refill(&mut self, ohms: f64) {
        let h = Self::KNEE / Self::UNIFORM as f64;
        for (k, n) in self.uniform.iter_mut().enumerate() {
            *n = Self::node(ohms, h * k as f64);
        }
        let first = (1023 + 1) << Self::SUB;
        for (k, n) in self.geometric.iter_mut().enumerate() {
            *n = Self::node(ohms, f64::from_bits(((first + k) as u64) << (52 - Self::SUB)));
        }
        self.ohms = ohms;
    }

    /// The current (A) with @p v volts across the diode and the resistance
    #[inline]
    fn current(&self, v: f64) -> f64 {
        if v <= 0.0 {
            return 0.0;
        }
        let (nodes, k, h, t) = if v < Self::KNEE {
            let x = v * (Self::UNIFORM as f64 / Self::KNEE);
            let k = x as usize;
            (&self.uniform, k, Self::KNEE / Self::UNIFORM as f64, x - k as f64)
        } else if v < Self::TOP {
            let bits = v.to_bits();
            let k = (bits >> (52 - Self::SUB)) as usize - ((1023 + 1) << Self::SUB);
            let node = f64::from_bits(bits & !((1u64 << (52 - Self::SUB)) - 1));
            let octave = f64::from_bits(bits & (0x7ffu64 << 52));
            // (the octave's power of two, exactly, and its inverse)
            let inverse = f64::from_bits((2046u64 << 52).wrapping_sub(bits & (0x7ffu64 << 52)) & (0x7ffu64 << 52));
            (
                &self.geometric,
                k,
                octave * (1.0 / (1u32 << Self::SUB) as f64),
                (v - node) * inverse * (1u32 << Self::SUB) as f64,
            )
        } else {
            return diode_current(v, self.ohms);
        };
        let (a, b) = (nodes[k], nodes[k + 1]);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * a[0]
            + (t3 - 2.0 * t2 + t) * h * a[1]
            + (-2.0 * t3 + 3.0 * t2) * b[0]
            + (t3 - t2) * h * b[1]
    }
}

/// The input's passive network (the netlist's): the source's 50 ohms, INPUT's bridged T (620 and 620, R1A across, R1B
/// to ground) into T1's primary, its magnetizing inductance and its secondary's load reflected (R4's 270 ohms over the
/// turns' ratio squared, L2 / L1); its output the primary's voltage
pub fn input_network(input: f64) -> super::network::Network {
    use super::network::{Network, Part};
    let (bridge, shunt) = input_arms(input);
    let mut n = Network::new(5, 1, 4);
    n.add(1, 2, Part::R(50.0));
    n.add(2, 4, Part::R(bridge));
    n.add(2, 3, Part::R(620.0));
    n.add(3, 4, Part::R(620.0));
    n.add(3, 0, Part::R(shunt));
    n.add(4, 0, Part::L(3.0));
    n.add(4, 0, Part::R(270.0 * 3.0 / 1.25));
    n
}

/// A biquad's state
#[derive(Clone, Copy, Debug, Default)]
struct State([f64; 2]);

impl State {
    #[inline]
    fn run(&mut self, b: &crate::filters::Biquad, x: f64) -> f64 {
        let y = b.b0 * x + self.0[0];
        self.0[0] = b.b1 * x - b.a1 * y + self.0[1];
        self.0[1] = b.b2 * x - b.a2 * y;
        y
    }
}

/// Runs a chain of sections
#[inline]
fn chain(b: &[crate::filters::Biquad], s: &mut [State], mut x: f64) -> f64 {
    for (b, s) in b.iter().zip(s.iter_mut()) {
        x = s.run(b, x);
    }
    x
}

/// One unit's equations' state
#[derive(Clone, Debug)]
struct Lane {
    input: super::network::NetworkFilter,
    drain: [State; 2],
    preamp: [State; 2],
    output: [State; 2],
    a2: [State; 2],
    a3: [State; 2],
    /// C22's voltage: the control line
    control: f64,
    /// The slow part of the gain reduction (the gate network's and the rectifiers' coupling's seconds: the 1176's two
    /// speeds), added to the control
    slow: f64,
}

impl Lane {
    fn new(rate: f64, control: f64) -> Self {
        Self {
            input: super::network::NetworkFilter::new(rate),
            drain: [State::default(); 2],
            preamp: [State::default(); 2],
            output: [State::default(); 2],
            a2: [State::default(); 2],
            a3: [State::default(); 2],
            control,
            slow: 0.0,
        }
    }
}

/// The FET's drain curve: the drain's signal for its linear one @p v (held at its value at the span's ends)
#[inline]
fn drain_curve(v: f64) -> f64 {
    let x = v.clamp(-DRAIN_SPAN, DRAIN_SPAN);
    if x.abs() <= DRAIN_KNEE {
        return v;
    }
    let mut p = 0.0;
    for (a, b) in fit::DRAIN_CURVE.iter().zip(drain_basis(x)) {
        p += a * b;
    }
    x / (1.0 + p).max(0.2)
}

/// A 1176LN by its equations, or a stereo pair of them on a 1176SA
#[derive(Debug)]
pub struct Urei1176 {
    rate: f64,
    lanes: [Lane; 2],
    channels: usize,
    drain: [crate::filters::Biquad; 2],
    preamp: [crate::filters::Biquad; 2],
    output: [crate::filters::Biquad; 2],
    a2: [crate::filters::Biquad; 2],
    a3: [crate::filters::Biquad; 2],
    /// The settings' derived: OUTPUT's fraction, the rectifiers' bias and the control's rest (this ratio's), the
    /// attack's and the release's resistances
    output_share: f64,
    bias: f64,
    rest: f64,
    attack: f64,
    release: f64,
    /// Each unit's FET's offset (its threshold off the type's, as the "Q" bias leaves it: none) and its law's scale
    parts: [(f64, f64); 2],
    /// The calibration (the fit's): the sidechain's gain, the diodes' resistance, ATTACK's scale, the slow part's
    /// depth and time, the output stage's swing and order; this ratio's gain
    calibration: [f64; 7],
    ratio_gain: f64,
    /// The rectifier diode's current table at ATTACK's resistance, the output stage's clip table (its order the
    /// calibration's), and the slow part's step (its time the calibration's)
    diodes: DiodeTable,
    output_clip: super::dyn_fast::DriveClip,
    slow_step: f64,
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
    /// Each unit's own noise, and its sigma (volts, at the equations' rate)
    noise: [super::noise::Noise; 2],
    noise_sigma: f64,
    settings: Urei1176Settings,
}

/// The unit's own noise: the manual's signal to noise of over 81 dB with the input at the threshold of limiting, 30 Hz
/// to 18 kHz (a bound: the threshold's output taken at the +4 dBu operating level)
pub const NOISE_DBU: f64 = -77.0;
const NOISE_BAND: f64 = 18000.0;

impl Urei1176 {
    /// @p channels units (1, or 2 for a stereo pair) whose seed is @p unit (`None`: reference units). Allocates: never
    /// on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let channels = channels.clamp(1, 2);
        let draw = |seed: u64, k: u64| {
            let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let seed =
            |i: usize| unit.map(|s| if i == 0 { s } else { s ^ SECOND_UNIT.wrapping_mul(0x9e37_79b9_7f4a_7c15) });
        // (a unit's FET's law a few percent steeper or flatter, its gains 2 %; the "Q" bias trimmed as the factory's)
        let parts = |i: usize| match seed(i) {
            Some(s) => (1.0 + 0.02 * draw(s, 1), 1.0 + 0.05 * draw(s, 2)),
            None => (1.0, 1.0),
        };
        let rate = sample_rate * OVERSAMPLING as f64;
        let b = |s: &[super::sections::Section]| [s[0].biquad(rate), s[1].biquad(rate)];
        let rate32 = sample_rate as f32;
        let mut u = Self {
            rate,
            lanes: [Lane::new(rate, fit::REST[0]), Lane::new(rate, fit::REST[0])],
            channels,
            drain: b(&fit::DRAIN),
            preamp: b(&fit::PREAMP),
            output: b(&fit::OUTPUT),
            a2: b(&fit::A2[0]),
            a3: b(&fit::A3[0]),
            output_share: 1.0,
            bias: fit::BIAS[0],
            rest: fit::REST[0],
            attack: 0.0,
            release: 0.0,
            parts: [parts(0), parts(channels - 1)],
            calibration: [
                fit::SIDECHAIN_GAIN,
                fit::DIODE_OHMS,
                fit::ATTACK_SCALE,
                fit::SLOW_DEPTH,
                fit::SLOW_TIME,
                fit::OUTPUT_SWING,
                fit::OUTPUT_ORDER,
            ],
            ratio_gain: 1.0,
            diodes: DiodeTable::new(1.0),
            output_clip: super::dyn_fast::DriveClip::new(fit::OUTPUT_ORDER),
            slow_step: 0.0,
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
            noise: [
                super::noise::Noise::new(unit.unwrap_or(0x1176) ^ super::noise::SALT),
                super::noise::Noise::new(unit.unwrap_or(0x1176) ^ super::noise::SALT ^ SECOND_UNIT),
            ],
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, rate),
            settings: Urei1176Settings { input: -1.0, ..Default::default() },
        };
        u.set(&Urei1176Settings::default());
        for lane in &mut u.lanes {
            lane.control = u.rest;
        }
        u
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// (for the fit generator: the rectifiers' calibration other than the fit's)
    #[doc(hidden)]
    pub fn calibrate_ratio(&mut self, gain: f64) {
        self.ratio_gain = gain;
    }

    /// (for the fit generator: the calibration other than the fit's)
    #[doc(hidden)]
    pub fn calibrate(&mut self, calibration: [f64; 7]) {
        self.calibration = calibration;
        self.output_clip.refill(calibration[6]);
        let s = self.settings;
        self.settings.input = -1.0;
        self.set(&s);
    }

    /// The controls; pots and buttons move at once (call at block rate with smoothed values)
    pub fn set(&mut self, s: &Urei1176Settings) {
        if *s == self.settings {
            return;
        }
        // INPUT: its bridged T into the transformer, as its network's equations
        if s.input != self.settings.input {
            let n = input_network(s.input);
            for lane in &mut self.lanes {
                lane.input.set(&n);
            }
        }
        // OUTPUT: its pot's fraction (the wiper is the preamplifier's output times it, within 0.01 dB)
        self.output_share = taper(s.output / 50.0);
        let r = match s.ratio {
            Ratio::Four => 0,
            Ratio::Eight => 1,
            Ratio::Twelve => 2,
            Ratio::Twenty => 3,
            Ratio::All => 4,
        };
        self.ratio_gain = fit::RATIO_GAIN[r];
        self.a2 = [fit::A2[r][0].biquad(self.rate), fit::A2[r][1].biquad(self.rate)];
        self.a3 = [fit::A3[r][0].biquad(self.rate), fit::A3[r][1].biquad(self.rate)];
        self.bias = fit::BIAS[r];
        self.rest = fit::REST[r];
        // ATTACK: its pot's part from the wiper to C22 (7: none), the rest across R54 to the rectifiers; RELEASE: its
        // part above the wiper (7: none), the rest across R57
        let gate_part = ((7.0 - s.attack.clamp(1.0, 7.0)) / 6.0 * ATTACK_POT).max(POT_END);
        let rectifier_part = (ATTACK_POT - gate_part).max(POT_END);
        let attack =
            (gate_part + R54 * rectifier_part / (R54 + rectifier_part)) * self.calibration[2] + self.calibration[1];
        let top = ((7.0 - s.release.clamp(1.0, 7.0)) / 6.0 * RELEASE_POT).max(POT_END);
        let bottom = (RELEASE_POT - top).max(POT_END);
        let release = top + R57 * bottom / (R57 + bottom);
        if attack != self.attack || self.diodes.ohms != attack {
            self.diodes.refill(attack);
        }
        self.attack = attack;
        self.release = release;
        self.slow_step = 1.0 - crate::math::exp(-(1.0 / self.rate) / self.calibration[4].max(1e-3));
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        let rest = self.rest;
        for lane in &mut self.lanes {
            let input = lane.input.clone();
            *lane = Lane { input, ..Lane::new(self.rate, rest) };
            lane.input.reset();
        }
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
    }

    /// The gain reduction stage's gain at the control voltage @p v (the law, relative to the FET's rest)
    #[inline]
    fn law(&self, v: f64, scale: f64) -> f64 {
        let x = ((v - LAW_FROM) / LAW_STEP * scale).clamp(0.0, (LAW_POINTS - 1) as f64);
        let i = (x as usize).min(LAW_POINTS - 2);
        let f = x - i as f64;
        fit::LAW[i] + f * (fit::LAW[i + 1] - fit::LAW[i])
    }

    /// The gain reduction (dB, positive) unit @p u's meter reads: the gain reduction stage's divider, R5 against the
    /// FET's channel at the control voltage (the meter's FET, Q11, matched to Q1, sits on the control line), against
    /// the divider at the calibrated rest (the meter's zero), as the circuit's meter
    pub fn reduction(&self, u: usize) -> f64 {
        let lane = &self.lanes[u.min(self.channels - 1)];
        let (threshold, beta) = (fit::FET_THRESHOLD, fit::FET_BETA);
        let divider = |gate: f64| {
            let over = gate - threshold;
            if over <= 0.0 { 1.0 } else { 1.0 / (1.0 + R5 * 2.0 * beta * over) }
        };
        (20.0 * crate::math::log10(divider(fit::CALIBRATED_REST) / divider(lane.control + lane.slow))).max(0.0)
    }

    /// Unit @p u's control voltage and its resting voltage (V), for tests
    pub fn control(&self, u: usize) -> (f64, f64) {
        // (C22's: the slow part is the gate's side of the line)
        (self.lanes[u.min(self.channels - 1)].control, self.rest)
    }

    /// One sample of each unit, in place (`frame`: one per channel)
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.min(frame.len());
        let volts = f64::from(VOLTS_PER_UNIT);
        let mut buffers = [[0.0f32; 8]; 2];
        for u in 0..n {
            self.up[u].process(&mut buffers[u], frame[u]);
        }
        for k in 0..OVERSAMPLING {
            let mut preamps = [0.0f64; 2];
            for u in 0..n {
                let (scale, gain) = self.parts[u];
                let gr = self.law(self.lanes[u].control + self.lanes[u].slow, scale);
                let lane = &mut self.lanes[u];
                let x = lane.input.process(f64::from(buffers[u][k]) * volts);
                let d = drain_curve(chain(&self.drain, &mut lane.drain, x) * gr);
                let p = super::dyn_fast::clip4(chain(&self.preamp, &mut lane.preamp, d) * gain, fit::PREAMP_SWING);
                preamps[u] = p;
                let w = p * self.output_share;
                let y = self.output_clip.clip(chain(&self.output, &mut lane.output, w), self.calibration[5]);
                let y = y + self.noise[u].sample() * self.noise_sigma;
                buffers[u][k] = (y / volts) as f32;
            }
            // The sidechains: each rectifier's diode, its input over C22 through ATTACK's resistance, charges C22; C22
            // lets go toward the control's rest through RELEASE's (implicitly: its time constant may be a sample's)
            let mut currents = [0.0f64; 2];
            for u in 0..n {
                if self.settings.off {
                    continue;
                }
                let lane = &mut self.lanes[u];
                let p = preamps[u] * self.calibration[0] * self.ratio_gain;
                let a = chain(&self.a2, &mut lane.a2, p);
                let b = chain(&self.a3, &mut lane.a3, p);
                currents[u] = self.diodes.current(self.bias + a - lane.control)
                    + self.diodes.current(self.bias + b - lane.control);
            }
            let link = n == 2 && self.settings.link;
            let dt = 1.0 / self.rate;
            let g = dt / (C22 * self.release);
            if link {
                // the two C22s as one, both rectifiers into it
                let v = 0.5 * (self.lanes[0].control + self.lanes[1].control);
                let v = (v + dt * (currents[0] + currents[1]) / (2.0 * C22) + g * self.rest) / (1.0 + g);
                self.lanes[0].control = v;
                self.lanes[1].control = v;
            } else {
                for (u, i) in currents.iter().enumerate().take(n) {
                    let lane = &mut self.lanes[u];
                    lane.control = (lane.control + dt * i / C22 + g * self.rest) / (1.0 + g);
                }
            }
            // The slow part follows the control's excursion over its time
            let k = self.slow_step;
            for lane in self.lanes.iter_mut().take(n) {
                lane.slow += k * (self.calibration[3] * (lane.control - self.rest) - lane.slow);
            }
        }
        for u in 0..n {
            frame[u] = self.down[u].process(&mut buffers[u]);
        }
    }
}

/// The drain curve's span (volts: the drain's linear signal's peak), its knee (volts: below it the FET's channel is
/// linear, the drain's signal its linear one) and its terms' number
pub const DRAIN_SPAN: f64 = 1.2;
pub const DRAIN_KNEE: f64 = 0.03;
pub const DRAIN_TERMS: usize = 6;

/// The drain curve's basis at the linear signal @p x (volts): the signal's size past the knee, to the first, second and
/// third power, and the same with its sign (the channel is not symmetric); the drain's signal is x / (1 + sum of the
/// terms times these)
#[inline]
pub fn drain_basis(x: f64) -> [f64; DRAIN_TERMS] {
    let w = (x.abs() - DRAIN_KNEE).max(0.0);
    let (w2, w3) = (w * w, w * w * w);
    let sign = x.signum();
    [w, w2, w3, sign * w, sign * w2, sign * w3]
}

/// One drain run of the audio path at the control's rest: the drain's signal (volts, less its rest value) sample by
/// sample for a 200 Hz tone of @p amplitude volts at the netlist's input, the first tenth of a second dropped
fn drain_run(s: &Urei1176Settings, amplitude: f64) -> Vec<f64> {
    let rate = 96000.0;
    let audio = Netlist::parse(AUDIO_NETLIST).unwrap();
    let sidechain = Netlist::parse(SIDECHAIN_NETLIST).unwrap();
    let f = fet(&audio);
    let (position, rest) = q_bias(&sidechain, f.threshold, Q_BIAS_OVER, rate);
    let unit =
        Unit { audio: audio.clone(), output: Netlist::parse(OUTPUT_NETLIST).unwrap(), sidechain, position, rest };
    let mut e = Engine::new(&[unit], rate / OVERSAMPLING as f64, s);
    let a = &mut e.audio[0];
    a.settle(&[0.0, rest]).expect("the 1176's operating point");
    let mut out = [0.0; 4];
    a.step(&[0.0, rest], &mut out);
    let d0 = out[3];
    (0..(0.3 * rate) as usize)
        .filter_map(|i| {
            let w = 2.0 * core::f64::consts::PI * 200.0 * i as f64 / rate;
            a.step(&[amplitude * crate::math::sin(w), rest], &mut out);
            (i as f64 >= 0.1 * rate).then_some(out[3] - d0)
        })
        .collect()
}

/// The small-signal gain from the netlist's input to the drain (its peak per volt, from a tone of a millivolt)
pub fn drain_gain(s: &Urei1176Settings) -> f64 {
    drain_run(s, 0.001).iter().map(|d| d.abs()).fold(0.0, f64::max) / 0.001
}

/// The drain's signal against its linear one (volts), sample by sample, for a 200 Hz tone of @p amplitude volts at the
/// netlist's input at the control's rest: the linear one is a millivolt's tone's, the same phases, scaled (so that the
/// circuit's own dynamics, the transformer's phase, are not taken for the FET's curve)
pub fn drain_pairs(s: &Urei1176Settings, amplitude: f64) -> Vec<(f64, f64)> {
    let small = drain_run(s, 0.001);
    let big = drain_run(s, amplitude);
    small.iter().zip(&big).map(|(x, d)| (x * amplitude / 0.001, *d)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The diode's current table against the equation solved, for the attack resistances across ATTACK's range and the
    /// volts across the sidechain's reach
    #[test]
    fn diode_table_matches_the_equation() {
        let nvt = DIODE_N * THERMAL;
        for ohms in [56.0, 300.0, 3_000.0, 25_000.0] {
            let table = DiodeTable::new(ohms);
            let mut worst = 0.0f64;
            let mut v = 1e-4;
            while v < DiodeTable::TOP * 1.2 {
                let mut exact = diode_current(v, ohms);
                for _ in 0..4 {
                    exact -= (ohms * exact + nvt * crate::math::log(1.0 + exact / DIODE_IS) - v)
                        / (ohms + nvt / (DIODE_IS + exact));
                }
                let e = (table.current(v) - exact).abs() / (exact + 1e-6);
                worst = worst.max(e);
                v *= 1.0021;
            }
            assert!(worst < 5e-9, "worst error {worst:e} at {ohms} ohms");
            assert_eq!(table.current(-1.0), 0.0);
        }
    }
}
