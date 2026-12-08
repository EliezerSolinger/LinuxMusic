//! The Teletronix LA-2A leveling amplifier, its circuit solved at each sample (`spice/la2a.cir`, the audio path at
//! twice the rate; `spice/la2a-sidechain.cir`, the sidechain at the rate) with its T4 ([`super::t4`]) between them:
//! the sidechain's tubes light the panel, whose light sets the photocell that shunts the audio path's input.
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
/// R6 and R1, for the meter's reading
const R6: f64 = 68e3;
/// The economy mode's saturations, from the whole circuit: V4's swing into the panel (a tanh of this peak voltage,
/// within a few volts of the circuit's from 0.05 to 2 V on the wiper), and the output's second harmonic (0.05 % at
/// 1 V peak, in proportion to the level)
const PANEL_SWING: f64 = 147.0;
const SECOND_HARMONIC: f64 = 2.0 * 0.000_514 / 1.04;
/// Samples over which a switch of mode crosses from one engine to the other
const CROSSFADE: usize = 960;

/// The economy mode's circuits and what they add
#[derive(Debug)]
struct Economy {
    audio: Circuit,
    sidechain: Circuit,
    ids: Ids,
    audio_out: [f64; 2],
    sidechain_out: [f64; 2],
    wiper: f64,
    /// The panel's clipped voltage, the last sample
    panel: f64,
    /// The output's DC blocker (the second harmonic's offset): its state and coefficient
    blocker: (f64, f64),
    blocker_coefficient: f64,
}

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
}

impl Default for La2aSettings {
    fn default() -> Self {
        Self { gain: 40.0, peak_reduction: 0.0, limit: false, emphasis: 0.0, economy: false }
    }
}

/// An audio taper pot's fraction at a rotation (0 to 1): 10 % at half way, as the "A" taper
pub fn audio_taper(rotation: f64) -> f64 {
    let k = 2.0 * crate::math::log(9.0);
    (crate::math::exp(k * rotation.clamp(0.0, 1.0)) - 1.0) / (crate::math::exp(k) - 1.0)
}

#[derive(Debug)]
struct Ids {
    gain_top: ResistorId,
    gain_bottom: ResistorId,
    peak_top: ResistorId,
    peak_bottom: ResistorId,
    r7: ResistorId,
    r37: ResistorId,
    cell: VariableId,
    wiper_source: ResistorId,
}

/// One channel of an LA-2A
#[derive(Debug)]
pub struct La2a {
    economy: Economy,
    /// Which engine plays, and how far a switch has crossed (0 to CROSSFADE)
    economic: bool,
    crossing: usize,
    audio: Circuit,
    sidechain: Circuit,
    ids: Ids,
    t4: T4,
    cell: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    audio_out: [f64; 2],
    sidechain_out: [f64; 2],
    /// The peak reduction pot's wiper, from the audio path's last sample
    wiper: f64,
    settings: La2aSettings,
    /// S, the cell's in the dark, for the meter
    dark: f64,
}

impl La2a {
    /// One unit (@p unit: its seed, every part off its value as a built unit's are; `None`: the reference unit,
    /// every part at its value), with @p t4 for its T4 (the unit's draw applies to it as well). Allocates and finds
    /// the circuits' operating points: never on the audio thread
    pub fn new(sample_rate: f64, t4: T4Params, unit: Option<u64>) -> Self {
        let netlist = |text: &str| {
            let n = Netlist::parse(text).expect("the LA-2A's netlists parse");
            match unit {
                Some(seed) => n.toleranced(seed),
                None => n,
            }
        };
        let t4 = match unit {
            Some(seed) => t4.unit(seed),
            None => t4,
        };
        let audio = Circuit::new(&netlist(AUDIO_NETLIST), sample_rate * OVERSAMPLING as f64).expect("la2a.cir");
        let sidechain = Circuit::new(&netlist(SIDECHAIN_NETLIST), sample_rate).expect("la2a-sidechain.cir");
        let mut eco_audio = Circuit::new(&netlist(AUDIO_NETLIST), sample_rate).expect("la2a.cir");
        let mut eco_sidechain = Circuit::new(&netlist(SIDECHAIN_NETLIST), sample_rate).expect("la2a-sidechain.cir");
        eco_audio.linearize();
        eco_sidechain.linearize();
        let ids_of = |audio: &Circuit, sidechain: &Circuit| Ids {
            gain_top: audio.resistor("R1a").expect("R1a"),
            gain_bottom: audio.resistor("R1b").expect("R1b"),
            peak_top: audio.resistor("R2a").expect("R2a"),
            peak_bottom: audio.resistor("R2b").expect("R2b"),
            r7: audio.resistor("R7").expect("R7"),
            r37: audio.resistor("R37").expect("R37"),
            cell: audio.variable("Rcell").expect("Rcell"),
            wiper_source: sidechain.resistor("Rwiper").expect("Rwiper"),
        };
        let economy = Economy {
            ids: ids_of(&eco_audio, &eco_sidechain),
            audio: eco_audio,
            sidechain: eco_sidechain,
            audio_out: [0.0; 2],
            sidechain_out: [0.0; 2],
            wiper: 0.0,
            panel: 0.0,
            blocker: (0.0, 0.0),
            blocker_coefficient: crate::math::exp(-2.0 * core::f64::consts::PI * 2.0 / sample_rate),
        };
        let ids = Ids {
            gain_top: audio.resistor("R1a").expect("R1a"),
            gain_bottom: audio.resistor("R1b").expect("R1b"),
            peak_top: audio.resistor("R2a").expect("R2a"),
            peak_bottom: audio.resistor("R2b").expect("R2b"),
            r7: audio.resistor("R7").expect("R7"),
            r37: audio.resistor("R37").expect("R37"),
            cell: audio.variable("Rcell").expect("Rcell"),
            wiper_source: sidechain.resistor("Rwiper").expect("Rwiper"),
        };
        let rate = sample_rate as f32;
        let mut la2a = Self {
            economy,
            economic: false,
            crossing: CROSSFADE,
            audio,
            sidechain,
            ids,
            t4: T4::new(t4, sample_rate),
            cell: 1.0 / t4.dark,
            up: Upsampler::new(rate),
            down: Downsampler::new(rate),
            audio_out: [0.0; 2],
            sidechain_out: [0.0; 2],
            wiper: 0.0,
            settings: La2aSettings { gain: -1.0, ..Default::default() },
            dark: t4.dark,
        };
        la2a.set(&La2aSettings::default());
        la2a
    }

    /// The controls; pots move at once (call at block rate with smoothed values)
    pub fn set(&mut self, settings: &La2aSettings) {
        if *settings == self.settings {
            return;
        }
        let pots = |audio: &mut Circuit, sidechain: &mut Circuit, ids: &Ids| {
            let gain = audio_taper(settings.gain / 100.0);
            audio.set_resistance(ids.gain_top, ((1.0 - gain) * GAIN_POT).max(POT_END));
            audio.set_resistance(ids.gain_bottom, (gain * GAIN_POT).max(POT_END));
            let peak = audio_taper(settings.peak_reduction / 100.0);
            let (top, bottom) =
                (((1.0 - peak) * PEAK_REDUCTION_POT).max(POT_END), (peak * PEAK_REDUCTION_POT).max(POT_END));
            audio.set_resistance(ids.peak_top, top);
            audio.set_resistance(ids.peak_bottom, bottom);
            sidechain.set_resistance(ids.wiper_source, top * bottom / (top + bottom));
            audio.set_resistance(ids.r7, if settings.limit { R7 } else { R7_SHORTED });
            audio.set_resistance(ids.r37, (settings.emphasis.clamp(0.0, 1.0) * 1e6).max(POT_END));
        };
        pots(&mut self.audio, &mut self.sidechain, &self.ids);
        let e = &mut self.economy;
        pots(&mut e.audio, &mut e.sidechain, &e.ids);
        if settings.economy != self.economic {
            // The engine coming in starts from rest, and the switch crosses over
            if settings.economy {
                e.audio.reset();
                e.sidechain.reset();
                e.blocker = (0.0, 0.0);
            } else {
                self.audio.reset();
                self.sidechain.reset();
                self.up.reset();
                self.down.reset();
            }
            self.economic = settings.economy;
            self.crossing = 0;
        }
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.t4.reset();
        self.up.reset();
        self.down.reset();
        self.audio.reset();
        self.sidechain.reset();
        self.economy.audio.reset();
        self.economy.sidechain.reset();
        self.economy.blocker = (0.0, 0.0);
        self.crossing = CROSSFADE;
    }

    /// The gain reduction the meter reads (dB, positive): the attenuator's loss against its loss with the cell dark
    pub fn reduction(&self) -> f64 {
        let r7 = if self.settings.limit { R7 } else { R7_SHORTED };
        let shunt = |cell: f64| cell * GAIN_POT / (cell + GAIN_POT);
        let loss = |cell: f64| shunt(cell) / (R6 + r7 + shunt(cell));
        20.0 * crate::math::log10(loss(1.0 / self.dark) / loss(self.cell))
    }

    /// The T4's cell resistance (ohms) and memory (0 to 1)
    pub fn cell(&self) -> (f64, f64) {
        (self.cell, self.t4.memory())
    }

    /// One sample
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        if self.crossing >= CROSSFADE {
            return if self.economic { self.process_economy(input, true) } else { self.process_circuit(input, true) };
        }
        // A switch of mode: both engines play, the one coming in lighting the T4
        let fade = self.crossing as f32 / CROSSFADE as f32;
        self.crossing += 1;
        let (incoming, outgoing) = if self.economic {
            (self.process_economy(input, true), self.process_circuit(input, false))
        } else {
            (self.process_circuit(input, true), self.process_economy(input, false))
        };
        incoming * fade + outgoing * (1.0 - fade)
    }

    /// The economy mode's sample; @p lights: it drives the T4 (else it follows the cell the other engine sets)
    fn process_economy(&mut self, input: f32, lights: bool) -> f32 {
        let e = &mut self.economy;
        e.sidechain.step(&[e.wiper], &mut e.sidechain_out);
        // V4's swing into the panel: its voltage through a tanh, its current with the tanh's slope
        let (v, i) = (e.sidechain_out[1], e.sidechain_out[0] / 1e3);
        let t = crate::math::tanh(v / PANEL_SWING);
        e.panel = PANEL_SWING * t;
        if lights {
            self.cell = self.t4.step(i * (1.0 - t * t), e.panel);
        }
        e.audio.set_variable(e.ids.cell, self.cell);
        e.audio.step(&[f64::from(input) * f64::from(VOLTS_PER_UNIT)], &mut e.audio_out);
        e.wiper = e.audio_out[1];
        // The output stage's second harmonic, and the output transformer that blocks its offset
        let x = e.audio_out[0];
        let y = x - SECOND_HARMONIC * x * x;
        let (last_in, last_out) = e.blocker;
        let out = y - last_in + e.blocker_coefficient * last_out;
        e.blocker = (y, out);
        (out / f64::from(VOLTS_PER_UNIT)) as f32
    }

    fn process_circuit(&mut self, input: f32, lights: bool) -> f32 {
        // The sidechain, from the wiper's last voltage, lights the panel
        self.sidechain.step(&[self.wiper], &mut self.sidechain_out);
        let panel_current = self.sidechain_out[0] / 1e3;
        if lights {
            self.cell = self.t4.step(panel_current, self.sidechain_out[1]);
        }
        self.audio.set_variable(self.ids.cell, self.cell);

        let mut buffer = [0.0f32; 8];
        self.up.process(&mut buffer, input);
        for sample in buffer.iter_mut().take(OVERSAMPLING) {
            self.audio.step(&[f64::from(*sample) * f64::from(VOLTS_PER_UNIT)], &mut self.audio_out);
            *sample = (self.audio_out[0] / f64::from(VOLTS_PER_UNIT)) as f32;
        }
        self.wiper = self.audio_out[1];
        self.down.process(&mut buffer)
    }
}
