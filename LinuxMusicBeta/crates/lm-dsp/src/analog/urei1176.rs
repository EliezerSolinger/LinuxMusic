//! The UREI 1176LN limiting amplifier (Rev D, black face), its circuits solved at each sample: `spice/urei1176.cir`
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
//! The economy mode: every part linearized at its operating point but the FET and the rectifiers' diodes (what makes
//! the 1176 limit), at the rate.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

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
/// Samples over which a switch of mode crosses from one engine to the other
const CROSSFADE: usize = 960;
/// The second unit of a pair is drawn from the first's seed and this
const SECOND_UNIT: u64 = 0x0001_1765_a5a5;
/// The parts the economy mode keeps nonlinear: the FET, and the rectifiers' and the gate's diodes
const KEPT_AUDIO: [&str; 1] = ["J1"];
const KEPT_SIDECHAIN: [&str; 3] = ["D2", "D3", "DG"];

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
    /// The economy mode
    pub economy: bool,
    /// A pair's control lines tied by the 1176SA (a single unit has none)
    pub link: bool,
}

impl Default for Urei1176Settings {
    fn default() -> Self {
        Self {
            input: 24.0,
            output: 24.0,
            attack: 4.0,
            release: 4.0,
            ratio: Ratio::Four,
            off: false,
            economy: false,
            link: true,
        }
    }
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
    audio_out: [f64; 3],
    output_out: [f64; 1],
    sidechain_out: Vec<f64>,
    /// Each unit's preamplifier output and control voltage, from the last (sub)sample
    preamp: [f64; 2],
    control: [f64; 2],
    rest: [f64; 2],
    /// Linearized (the economy mode): at the rate
    linear: bool,
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
}

impl Engine {
    fn new(units: &[Unit], sample_rate: f64, linear: bool) -> Self {
        let rate = if linear { sample_rate } else { sample_rate * OVERSAMPLING as f64 };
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
            audio_out: [0.0; 3],
            output_out: [0.0],
            preamp: [0.0; 2],
            control: rest,
            rest,
            linear,
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
        };
        e.set(&Urei1176Settings::default());
        e.sidechain.settle(&vec![0.0; n]).expect("the sidechain's operating point");
        if linear {
            for a in &mut e.audio {
                a.linearize_except(&KEPT_AUDIO);
            }
            e.output.iter_mut().for_each(Circuit::linearize);
            let kept: Vec<String> = (0..n).flat_map(|i| KEPT_SIDECHAIN.map(|d| name(d, i))).collect();
            let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
            e.sidechain.linearize_except(&kept);
        }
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
        if self.linear {
            self.step(&mut frame[..n]);
            return;
        }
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

/// A 1176LN, or a stereo pair of them on a 1176SA
#[derive(Debug)]
pub struct Urei1176 {
    circuit: Engine,
    economy: Engine,
    /// Which engine plays, and how far a switch has crossed (0 to CROSSFADE)
    economic: bool,
    crossing: usize,
    /// Each unit's FET (threshold, beta), for the meter
    fets: [(f64, f64); 2],
    settings: Urei1176Settings,
}

impl Urei1176 {
    /// @p channels units (1, or 2 for a stereo pair) whose seed is @p unit (each part off its value as a built unit's
    /// are; the pair's second unit drawn from it too; `None`: reference units, every part at its value), each
    /// calibrated. Allocates and solves operating points: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        Self::with_q_bias(sample_rate, unit, channels, Q_BIAS_OVER)
    }

    /// [`Self::new`] with each unit's "Q" bias resting its FET's gate @p over volts over its threshold (to find the
    /// factory's)
    pub fn with_q_bias(sample_rate: f64, unit: Option<u64>, channels: usize, over: f64) -> Self {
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
            circuit: Engine::new(&units, sample_rate, false),
            economy: Engine::new(&units, sample_rate, true),
            economic: false,
            crossing: CROSSFADE,
            fets,
            settings: Urei1176Settings { input: -1.0, ..Default::default() },
        };
        u.set(&Urei1176Settings::default());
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
        self.economy.set(settings);
        if settings.economy != self.economic {
            // The engine coming in starts from rest, and the switch crosses over
            if settings.economy {
                self.economy.reset();
            } else {
                self.circuit.reset();
            }
            self.economic = settings.economy;
            self.crossing = 0;
        }
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.circuit.reset();
        self.economy.reset();
        self.crossing = CROSSFADE;
    }

    fn playing(&self) -> &Engine {
        if self.economic { &self.economy } else { &self.circuit }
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
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels().min(frame.len());
        let frame = &mut frame[..n];
        let (playing, other) =
            if self.economic { (&mut self.economy, &mut self.circuit) } else { (&mut self.circuit, &mut self.economy) };
        if self.crossing >= CROSSFADE {
            playing.play(frame);
            return;
        }
        // A switch of mode: the one going out plays on, and the two cross
        let fade = self.crossing as f32 / CROSSFADE as f32;
        self.crossing += 1;
        let mut out = [0.0f32; 2];
        out[..n].copy_from_slice(frame);
        other.play(&mut out[..n]);
        playing.play(frame);
        for (x, o) in frame.iter_mut().zip(out) {
            *x = *x * fade + o * (1.0 - fade);
        }
    }
}
