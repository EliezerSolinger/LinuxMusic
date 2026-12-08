//! The Teletronix LA-2A leveling amplifier, its circuit solved at each sample (`spice/la2a.cir`, the audio path at
//! twice the rate; `spice/la2a-sidechain.cir`, the sidechain at the rate) with its T4 ([`super::t4`]) between them:
//! the sidechain's tubes light the panel, whose light sets the photocell that shunts the audio path's input.
//!
//! One unit, or two as a stereo pair: two LA-2As whose terminals 6 and 7 are wired together (the manual's "stereo
//! set-up") have their V3s' outputs on one wire, so that both panels light from what both channels send. The pair's
//! sidechains are one circuit (both units', joined by the wire, [`La2aSettings::link`]), each its own unit.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu), at the input
//! terminals and at the output into its 600 ohm line.

use super::t4::{T4, T4Params};
use crate::circuit::{Circuit, Netlist, ResistorId, VariableId};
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
/// The economy mode's saturations, from the whole circuit: V4's swing into the panel (a tanh of this peak voltage,
/// within a few volts of the circuit's from 0.05 to 2 V on the wiper), and the output's second harmonic (0.05 % at
/// 1 V peak, in proportion to the level)
const PANEL_SWING: f64 = 147.0;
const SECOND_HARMONIC: f64 = 2.0 * 0.000_514 / 1.04;
/// Samples over which a switch of mode crosses from one engine to the other
const CROSSFADE: usize = 960;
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
    /// The economy mode: the circuits linearized at their operating points and run at the rate, with the saturations
    /// that matter measured from the whole circuit (the panel's drive, the output stage's second harmonic)
    pub economy: bool,
    /// A pair's terminals 6 wired together (a single unit has none)
    pub link: bool,
}

impl Default for La2aSettings {
    fn default() -> Self {
        Self { gain: 40.0, peak_reduction: 0.0, limit: false, emphasis: 0.0, economy: false, link: true }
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
    /// Linearized (the economy mode): its audio at the rate, and what it adds
    linear: bool,
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
    /// The output's DC blocker after the second harmonic: each unit's last input and output
    blocker: [(f64, f64); 2],
    blocker_coefficient: f64,
}

impl Engine {
    fn new(units: &[(Netlist, Netlist)], sample_rate: f64, linear: bool) -> Self {
        let rate = if linear { sample_rate } else { sample_rate * OVERSAMPLING as f64 };
        let mut audio: Vec<Circuit> =
            units.iter().map(|(a, _)| Circuit::new(a, rate).expect("la2a.cir solves")).collect();
        let suffix = |i: usize| if i == 0 { "l" } else { "r" };
        let joined = if units.len() == 1 {
            units[0].1.clone()
        } else {
            let mut j = units[0].1.suffixed("l").join(&units[1].1.suffixed("r"));
            j.add_resistor("Rlink", "d3_l", "d3_r", LINKED).expect("the sidechains' V3 outputs");
            j
        };
        let mut sidechain = Circuit::new(&joined, sample_rate).expect("la2a-sidechain.cir solves");
        if linear {
            audio.iter_mut().for_each(Circuit::linearize);
            sidechain.linearize();
        }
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
            linear,
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
            blocker: [(0.0, 0.0); 2],
            blocker_coefficient: crate::math::exp(-2.0 * core::f64::consts::PI * 2.0 / sample_rate),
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
        self.blocker = [(0.0, 0.0); 2];
    }

    /// The panels' currents and voltages for this sample, from the wipers' last voltages
    fn light(&mut self, panels: &mut [(f64, f64); 2]) {
        let n = self.audio.len();
        self.sidechain.step(&self.wipers[..n], &mut self.sidechain_out);
        for (u, &(current, voltage)) in self.panels.iter().enumerate() {
            let (i, v) = (self.sidechain_out[current] / 1e3, self.sidechain_out[voltage]);
            panels[u] = if self.linear {
                // V4's swing into the panel: its voltage through a tanh, its current with the tanh's slope
                let t = crate::math::tanh(v / PANEL_SWING);
                (i * (1.0 - t * t), PANEL_SWING * t)
            } else {
                (i, v)
            };
        }
    }

    /// The audio paths, each unit's sample in place, with each cell's resistance
    fn play(&mut self, frame: &mut [f32], cells: &[f64; 2]) {
        for (u, x) in frame.iter_mut().enumerate().take(self.audio.len()) {
            let audio = &mut self.audio[u];
            audio.set_variable(self.ids[u].cell, cells[u]);
            if self.linear {
                audio.step(&[f64::from(*x) * f64::from(VOLTS_PER_UNIT)], &mut self.audio_out);
                // The output stage's second harmonic, and the output transformer that blocks its offset
                let v = self.audio_out[0];
                let y = v - SECOND_HARMONIC * v * v;
                let (last_in, last_out) = self.blocker[u];
                let out = y - last_in + self.blocker_coefficient * last_out;
                self.blocker[u] = (y, out);
                *x = (out / f64::from(VOLTS_PER_UNIT)) as f32;
            } else {
                let mut buffer = [0.0f32; 8];
                self.up[u].process(&mut buffer, *x);
                for sample in buffer.iter_mut().take(OVERSAMPLING) {
                    audio.step(&[f64::from(*sample) * f64::from(VOLTS_PER_UNIT)], &mut self.audio_out);
                    *sample = (self.audio_out[0] / f64::from(VOLTS_PER_UNIT)) as f32;
                }
                *x = self.down[u].process(&mut buffer);
            }
            self.wipers[u] = self.audio_out[1];
        }
    }
}

/// An LA-2A, or a stereo pair of them
#[derive(Debug)]
pub struct La2a {
    circuit: Engine,
    economy: Engine,
    /// Which engine plays, and how far a switch has crossed (0 to CROSSFADE)
    economic: bool,
    crossing: usize,
    t4: Vec<T4>,
    cells: [f64; 2],
    /// S, each cell's in the dark, for the meter
    dark: [f64; 2],
    settings: La2aSettings,
}

impl La2a {
    /// @p channels units (1, or 2 for a stereo pair) whose seed is @p unit (each part off its value as a built
    /// unit's are; the pair's second unit drawn from it too; `None`: reference units, every part at its value), with
    /// @p t4 for their T4s (the units' draws apply to them as well). Allocates and finds the circuits' operating
    /// points: never on the audio thread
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
            circuit: Engine::new(&units, sample_rate, false),
            economy: Engine::new(&units, sample_rate, true),
            economic: false,
            crossing: CROSSFADE,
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

    /// The controls; pots move at once (call at block rate with smoothed values). The engine that is not playing
    /// rebuilds its matrices only when it comes in
    pub fn set(&mut self, settings: &La2aSettings) {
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
        self.t4.iter_mut().for_each(T4::reset);
        self.circuit.reset();
        self.economy.reset();
        for (cell, dark) in self.cells.iter_mut().zip(self.dark) {
            *cell = 1.0 / dark;
        }
        self.crossing = CROSSFADE;
    }

    /// The gain reduction unit @p u's meter reads (dB, positive): its attenuator's loss against its loss with its
    /// cell dark
    pub fn reduction(&self, u: usize) -> f64 {
        let r7 = if self.settings.limit { R7 } else { R7_SHORTED };
        let shunt = |cell: f64| cell * GAIN_POT / (cell + GAIN_POT);
        let loss = |cell: f64| shunt(cell) / (R6 + r7 + shunt(cell));
        20.0 * crate::math::log10(loss(1.0 / self.dark[u]) / loss(self.cells[u]))
    }

    /// Unit @p u's T4: its cell's resistance (ohms) and memory (0 to 1)
    pub fn cell(&self, u: usize) -> (f64, f64) {
        (self.cells[u], self.t4[u].memory())
    }

    /// One sample of each unit, in place (`frame`: one per channel)
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.t4.len().min(frame.len());
        let frame = &mut frame[..n];
        let (playing, other) =
            if self.economic { (&mut self.economy, &mut self.circuit) } else { (&mut self.circuit, &mut self.economy) };
        // The engine that plays lights the T4s
        let mut panels = [(0.0, 0.0); 2];
        playing.light(&mut panels);
        for (u, t4) in self.t4.iter_mut().enumerate() {
            self.cells[u] = t4.step(panels[u].0, panels[u].1);
        }
        if self.crossing >= CROSSFADE {
            playing.play(frame, &self.cells);
            return;
        }
        // A switch of mode: the one going out plays on with the same cells, and the two cross
        let fade = self.crossing as f32 / CROSSFADE as f32;
        self.crossing += 1;
        let mut out = [0.0f32; 2];
        out[..n].copy_from_slice(frame);
        let mut ignored = [(0.0, 0.0); 2];
        other.light(&mut ignored);
        other.play(&mut out[..n], &self.cells);
        playing.play(frame, &self.cells);
        for (x, o) in frame.iter_mut().zip(out) {
            *x = *x * fade + o * (1.0 - fade);
        }
    }
}
