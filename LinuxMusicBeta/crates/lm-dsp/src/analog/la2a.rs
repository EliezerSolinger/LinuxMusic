//! The Teletronix LA-2A leveling amplifier, its circuit solved at each sample (`spice/la2a.cir`, the audio path at
//! twice the rate; `spice/la2a-sidechain.cir`, the sidechain at the rate) with its T4 ([`super::t4`]) between them:
//! the sidechain's tubes light the panel, whose light sets the photocell that shunts the audio path's input.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu), at the input
//! terminals and at the output into its 600 ohm line.

use super::t4::{T4, T4Params};
use crate::circuit::{Circuit, ResistorId, VariableId};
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
}

impl Default for La2aSettings {
    fn default() -> Self {
        Self { gain: 40.0, peak_reduction: 0.0, limit: false, emphasis: 0.0 }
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
    /// Allocates and finds the circuits' operating points: never on the audio thread
    pub fn new(sample_rate: f64, t4: T4Params) -> Self {
        let audio = Circuit::from_text(AUDIO_NETLIST, sample_rate * OVERSAMPLING as f64).expect("la2a.cir");
        let sidechain = Circuit::from_text(SIDECHAIN_NETLIST, sample_rate).expect("la2a-sidechain.cir");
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
        let gain = audio_taper(settings.gain / 100.0);
        self.audio.set_resistance(self.ids.gain_top, ((1.0 - gain) * GAIN_POT).max(POT_END));
        self.audio.set_resistance(self.ids.gain_bottom, (gain * GAIN_POT).max(POT_END));
        let peak = audio_taper(settings.peak_reduction / 100.0);
        let (top, bottom) =
            (((1.0 - peak) * PEAK_REDUCTION_POT).max(POT_END), (peak * PEAK_REDUCTION_POT).max(POT_END));
        self.audio.set_resistance(self.ids.peak_top, top);
        self.audio.set_resistance(self.ids.peak_bottom, bottom);
        self.sidechain.set_resistance(self.ids.wiper_source, top * bottom / (top + bottom));
        self.audio.set_resistance(self.ids.r7, if settings.limit { R7 } else { R7_SHORTED });
        self.audio.set_resistance(self.ids.r37, (settings.emphasis.clamp(0.0, 1.0) * 1e6).max(POT_END));
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.t4.reset();
        self.up.reset();
        self.down.reset();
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
        // The sidechain, from the wiper's last voltage, lights the panel
        self.sidechain.step(&[self.wiper], &mut self.sidechain_out);
        let panel_current = self.sidechain_out[0] / 1e3;
        self.cell = self.t4.step(panel_current, self.sidechain_out[1]);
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
