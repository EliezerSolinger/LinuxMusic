//! The typed parameters of the three engines and the kit (`ADnoteParameters`, `SUBnoteParameters`,
//! `PADnoteParameters`, the kit items of `Part`), with the original's defaults, component by component (each
//! envelope, LFO and filter has its own default shape: a voice's amplitude envelope is not the global one).
//! The integers are the original's 0..127 (see docs/zyn-architecture.md, section 3).

use crate::envelope::EnvelopeParams;
use crate::filter::FilterParams;
use crate::lfo::LfoParams;
use crate::oscil::OscilParams;
use crate::resonance::Resonance;

pub const NUM_VOICES: usize = 8;
pub const MAX_SUB_HARMONICS: usize = 64;
pub const NUM_KIT_ITEMS: usize = 16;

fn lfo(freq: u8, intensity: u8, start: u8, ty: u8, rnd: u8, delay: u8, cont: bool, fel: u8) -> LfoParams {
    LfoParams::new(freq as f32 / 127.0, intensity, start, ty, rnd, delay, cont, fel)
}

fn env_adsr_db(stretch: u8, forced: bool, a: u8, d: u8, s: u8, r: u8) -> EnvelopeParams {
    let mut e = EnvelopeParams::new(stretch, forced);
    e.adsr_init_db(a, d, s, r);
    e
}

fn env_asr(stretch: u8, forced: bool, av: u8, adt: u8, rv: u8, rdt: u8) -> EnvelopeParams {
    let mut e = EnvelopeParams::new(stretch, forced);
    e.asr_init(av, adt, rv, rdt);
    e
}

fn env_filter(stretch: u8, forced: bool, av: u8, adt: u8, dv: u8, ddt: u8, rdt: u8, rv: u8) -> EnvelopeParams {
    let mut e = EnvelopeParams::new(stretch, forced);
    e.adsr_init_filter(av, adt, dv, ddt, rdt, rv);
    e
}

/// The parts of ADDsynth and PADsynth shared by the "global" section: the note's volume, pan, punch, frequency,
/// amplitude and filter sections
#[derive(Clone, Debug, PartialEq)]
pub struct Global {
    pub stereo: bool,
    pub volume: u8,
    /// 0 is a random pan per note
    pub panning: u8,
    pub amp_vel_sense: u8,
    pub punch_strength: u8,
    pub punch_time: u8,
    pub punch_stretch: u8,
    pub punch_vel_sense: u8,
    pub hrandgrouping: bool,
    pub detune: u16,
    pub coarse_detune: u16,
    pub detune_type: u8,
    /// ADD: how much the voices' fine detune is stretched (64: not at all)
    pub bandwidth: u8,
    pub freq_env: EnvelopeParams,
    pub freq_lfo: LfoParams,
    pub amp_env: EnvelopeParams,
    pub amp_lfo: LfoParams,
    pub filter: FilterParams,
    pub filter_env: EnvelopeParams,
    pub filter_lfo: LfoParams,
    pub filter_vel_scale: u8,
    pub filter_vel_func: u8,
}

impl Default for Global {
    fn default() -> Self {
        Self {
            stereo: true,
            volume: 90,
            panning: 64,
            amp_vel_sense: 64,
            punch_strength: 0,
            punch_time: 60,
            punch_stretch: 64,
            punch_vel_sense: 72,
            hrandgrouping: false,
            detune: 8192,
            coarse_detune: 0,
            detune_type: 1,
            bandwidth: 64,
            freq_env: env_asr(0, false, 64, 50, 64, 60),
            freq_lfo: lfo(70, 0, 64, 0, 0, 0, false, 0),
            amp_env: env_adsr_db(64, true, 0, 40, 127, 25),
            amp_lfo: lfo(80, 0, 64, 0, 0, 0, false, 1),
            filter: FilterParams::new(2, 94, 40),
            filter_env: env_filter(0, true, 64, 40, 64, 70, 60, 64),
            filter_lfo: lfo(80, 0, 64, 0, 0, 0, false, 2),
            filter_vel_scale: 64,
            filter_vel_func: 64,
        }
    }
}

/// One of the 8 voices of ADDsynth
#[derive(Clone, Debug, PartialEq)]
pub struct AddVoice {
    pub enabled: bool,
    /// 0 sound, 1.. noise
    pub kind: u8,
    pub unison_size: u8,
    pub unison_frequency_spread: u8,
    pub unison_stereo_spread: u8,
    pub unison_vibrato: u8,
    pub unison_vibrato_speed: u8,
    pub unison_invert_phase: u8,
    pub unison_phase_randomness: u8,
    pub delay: u8,
    pub resonance: bool,
    pub ext_oscil: i8,
    pub ext_fm_oscil: i8,
    pub oscil_phase: u8,
    pub fm_oscil_phase: u8,
    pub filter_enabled: bool,
    pub filter_bypass: bool,
    /// 0 off, 1 morph, 2 ring, 3 phase, 4 frequency, 5 pitch (unimplemented in the original, silent here too)
    pub fm_enabled: u8,
    pub oscil: OscilParams,
    pub fm_oscil: OscilParams,
    pub panning: u8,
    pub volume: u8,
    pub volume_minus: bool,
    pub amp_vel_sense: u8,
    pub amp_env_enabled: bool,
    pub amp_env: EnvelopeParams,
    pub amp_lfo_enabled: bool,
    pub amp_lfo: LfoParams,
    pub fixed_freq: bool,
    pub fixed_freq_et: u8,
    pub detune: u16,
    pub coarse_detune: u16,
    pub detune_type: u8,
    pub freq_env_enabled: bool,
    pub freq_env: EnvelopeParams,
    pub freq_lfo_enabled: bool,
    pub freq_lfo: LfoParams,
    pub filter: FilterParams,
    pub filter_env_enabled: bool,
    pub filter_env: EnvelopeParams,
    pub filter_lfo_enabled: bool,
    pub filter_lfo: LfoParams,
    pub fm_voice: i8,
    pub fm_volume: u8,
    pub fm_volume_damp: u8,
    pub fm_vel_sense: u8,
    pub fm_detune: u16,
    pub fm_coarse_detune: u16,
    pub fm_detune_type: u8,
    pub fm_freq_env_enabled: bool,
    pub fm_freq_env: EnvelopeParams,
    pub fm_amp_env_enabled: bool,
    pub fm_amp_env: EnvelopeParams,
}

impl Default for AddVoice {
    fn default() -> Self {
        let mut fm_amp = EnvelopeParams::new(64, true);
        fm_amp.adsr_init(80, 90, 127, 100);
        Self {
            enabled: false,
            kind: 0,
            unison_size: 1,
            unison_frequency_spread: 60,
            unison_stereo_spread: 64,
            unison_vibrato: 64,
            unison_vibrato_speed: 64,
            unison_invert_phase: 0,
            unison_phase_randomness: 127,
            delay: 0,
            resonance: true,
            ext_oscil: -1,
            ext_fm_oscil: -1,
            oscil_phase: 64,
            fm_oscil_phase: 64,
            filter_enabled: false,
            filter_bypass: false,
            fm_enabled: 0,
            oscil: OscilParams::default(),
            fm_oscil: OscilParams::default(),
            panning: 64,
            volume: 100,
            volume_minus: false,
            amp_vel_sense: 127,
            amp_env_enabled: false,
            amp_env: env_adsr_db(64, true, 0, 100, 127, 100),
            amp_lfo_enabled: false,
            amp_lfo: lfo(90, 32, 64, 0, 0, 30, false, 1),
            fixed_freq: false,
            fixed_freq_et: 0,
            detune: 8192,
            coarse_detune: 0,
            detune_type: 0,
            freq_env_enabled: false,
            freq_env: env_asr(0, false, 30, 40, 64, 60),
            freq_lfo_enabled: false,
            freq_lfo: lfo(50, 40, 0, 0, 0, 0, false, 0),
            filter: FilterParams::new(2, 50, 60),
            filter_env_enabled: false,
            filter_env: env_filter(0, false, 90, 70, 40, 70, 10, 40),
            filter_lfo_enabled: false,
            filter_lfo: lfo(50, 20, 64, 0, 0, 0, false, 2),
            fm_voice: -1,
            fm_volume: 90,
            fm_volume_damp: 64,
            fm_vel_sense: 64,
            fm_detune: 8192,
            fm_coarse_detune: 0,
            fm_detune_type: 0,
            fm_freq_env_enabled: false,
            fm_freq_env: env_asr(0, false, 20, 90, 40, 80),
            fm_amp_env_enabled: false,
            fm_amp_env: fm_amp,
        }
    }
}

/// ADDsynth
#[derive(Clone, Debug, PartialEq)]
pub struct AddParams {
    pub global: Global,
    pub resonance: Resonance,
    pub voices: [AddVoice; NUM_VOICES],
    /// Phase and frequency modulated voices run at twice the sample rate (a halfband decimator brings them back):
    /// the sidebands of strong FM fold back otherwise. Not in the original; on by default
    pub fm_oversample: bool,
}

impl Default for AddParams {
    fn default() -> Self {
        let mut voices: [AddVoice; NUM_VOICES] = core::array::from_fn(|_| AddVoice::default());
        voices[0].enabled = true;
        Self { global: Global::default(), resonance: Resonance::default(), voices, fm_oversample: true }
    }
}

impl AddParams {
    /// The multiplier of the voices' fine detunes (`getBandwidthDetuneMultiplier`)
    pub fn bandwidth_detune_multiplier(&self) -> f32 {
        let bw = (self.global.bandwidth as f32 - 64.0) / 64.0;
        libm::powf(2.0, bw * libm::powf(bw.abs(), 0.2) * 5.0)
    }
}

/// SUBsynth
#[derive(Clone, Debug, PartialEq)]
pub struct SubParams {
    pub volume: u8,
    pub panning: u8,
    pub amp_vel_sense: u8,
    pub fixed_freq: bool,
    pub fixed_freq_et: u8,
    pub num_stages: u8,
    pub bandwidth: u8,
    pub hmag_type: u8,
    pub bw_scale: u8,
    pub stereo: bool,
    /// 0 zero, 1 random, 2 ones
    pub start: u8,
    pub detune: u16,
    pub coarse_detune: u16,
    pub detune_type: u8,
    pub freq_env_enabled: bool,
    pub bandwidth_env_enabled: bool,
    /// Overtone spread: type, par1..par3 (0..255)
    pub spread: [u8; 4],
    pub hmag: [u8; MAX_SUB_HARMONICS],
    pub hrelbw: [u8; MAX_SUB_HARMONICS],
    pub filter_enabled: bool,
    pub filter_vel_scale: u8,
    pub filter_vel_func: u8,
    pub amp_env: EnvelopeParams,
    pub freq_env: EnvelopeParams,
    pub bandwidth_env: EnvelopeParams,
    pub filter: FilterParams,
    pub filter_env: EnvelopeParams,
}

impl Default for SubParams {
    fn default() -> Self {
        let mut hmag = [0u8; MAX_SUB_HARMONICS];
        hmag[0] = 127;
        let mut bw = EnvelopeParams::new(64, false);
        bw.asr_init_bw(100, 70, 64, 60);
        Self {
            volume: 96,
            panning: 64,
            amp_vel_sense: 90,
            fixed_freq: false,
            fixed_freq_et: 0,
            num_stages: 2,
            bandwidth: 40,
            hmag_type: 0,
            bw_scale: 64,
            stereo: true,
            start: 1,
            detune: 8192,
            coarse_detune: 0,
            detune_type: 1,
            freq_env_enabled: false,
            bandwidth_env_enabled: false,
            spread: [0; 4],
            hmag,
            hrelbw: [64; MAX_SUB_HARMONICS],
            filter_enabled: false,
            filter_vel_scale: 64,
            filter_vel_func: 64,
            amp_env: env_adsr_db(64, true, 0, 40, 127, 25),
            freq_env: env_asr(64, false, 30, 50, 64, 60),
            bandwidth_env: bw,
            filter: FilterParams::new(2, 80, 40),
            filter_env: env_filter(0, true, 64, 40, 64, 70, 60, 64),
        }
    }
}

impl SubParams {
    /// The frequency multiplier of overtone `n` (0-based) (`updateFrequencyMultipliers`)
    pub fn overtone_mult(&self, n: usize) -> f32 {
        use libm::{floorf, powf, sinf, sqrtf};
        let [ty, p1, p2, p3] = self.spread;
        let par1 = p1 as f32 / 255.0;
        let par1pow = powf(10.0, -(1.0 - p1 as f32 / 255.0) * 3.0);
        let par2 = p2 as f32 / 255.0;
        let par3 = 1.0 - p3 as f32 / 255.0;
        let nf = n as f32;
        let n1 = nf + 1.0;
        let pi = core::f32::consts::PI;
        let result = match ty {
            1 => {
                let thresh = (100.0 * par2 * par2) as i32 as f32 + 1.0;
                if n1 < thresh { n1 } else { n1 + 8.0 * (n1 - thresh) * par1pow }
            }
            2 => {
                let thresh = (100.0 * par2 * par2) as i32 as f32 + 1.0;
                if n1 < thresh { n1 } else { n1 + 0.9 * (thresh - n1) * par1pow }
            }
            3 => {
                let tmp = par1pow * 100.0 + 1.0;
                powf(nf / tmp, 1.0 - 0.8 * par2) * tmp + 1.0
            }
            4 => nf * (1.0 - par1pow) + powf(0.1 * nf, 3.0 * par2 + 1.0) * 10.0 * par1pow + 1.0,
            5 => n1 + 2.0 * sinf(nf * par2 * par2 * pi * 0.999) * sqrtf(par1pow),
            6 => {
                let tmp = powf(2.0 * par2, 2.0) + 0.1;
                nf * powf(par1 * powf(0.8 * nf, tmp) + 1.0, tmp) + 1.0
            }
            7 => (n1 + par1) / (par1 + 1.0),
            _ => n1,
        };
        let iresult = floorf(result + 0.5);
        iresult + par3 * (result - iresult)
    }
}

/// PADsynth
#[derive(Clone, Debug, PartialEq)]
pub struct PadParams {
    pub global: Global,
    /// 0 bandwidth, 1 discrete, 2 continuous
    pub mode: u8,
    pub bandwidth: u16,
    pub bw_scale: u8,
    /// The harmonic profile
    pub profile: PadProfile,
    pub oscil: OscilParams,
    pub resonance: Resonance,
    /// Harmonic position: type, par1..par3 (0..255)
    pub hrpos: [u8; 4],
    pub fixed_freq: bool,
    pub fixed_freq_et: u8,
    pub quality: PadQuality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadProfile {
    pub base_type: u8,
    pub base_par1: u8,
    pub freqmult: u8,
    pub mod_par1: u8,
    pub mod_freq: u8,
    pub width: u8,
    pub amp_type: u8,
    pub amp_mode: u8,
    pub amp_par1: u8,
    pub amp_par2: u8,
    pub autoscale: bool,
    pub onehalf: u8,
}

impl Default for PadProfile {
    fn default() -> Self {
        Self {
            base_type: 0,
            base_par1: 80,
            freqmult: 0,
            mod_par1: 0,
            mod_freq: 30,
            width: 127,
            amp_type: 0,
            amp_mode: 0,
            amp_par1: 80,
            amp_par2: 64,
            autoscale: true,
            onehalf: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadQuality {
    /// The sample is `2^(samplesize + 14)` points
    pub samplesize: u8,
    pub basenote: u8,
    pub oct: u8,
    pub smpoct: u8,
}

impl Default for PadQuality {
    fn default() -> Self {
        Self { samplesize: 3, basenote: 4, oct: 3, smpoct: 2 }
    }
}

impl Default for PadParams {
    fn default() -> Self {
        let mut g = Global::default();
        g.detune_type = 1;
        Self {
            global: g,
            mode: 0,
            bandwidth: 500,
            bw_scale: 0,
            profile: PadProfile::default(),
            oscil: OscilParams::for_pad(),
            resonance: Resonance::default(),
            hrpos: [0, 64, 64, 0],
            fixed_freq: false,
            fixed_freq_et: 0,
            quality: PadQuality::default(),
        }
    }
}

/// A kit item: a key range and up to three engines
#[derive(Clone, Debug, PartialEq)]
pub struct KitItem {
    pub enabled: bool,
    pub name: String,
    pub muted: bool,
    pub min_key: u8,
    pub max_key: u8,
    pub add: Option<AddParams>,
    pub sub: Option<SubParams>,
    pub pad: Option<PadParams>,
}

impl Default for KitItem {
    fn default() -> Self {
        Self { enabled: false, name: String::new(), muted: false, min_key: 0, max_key: 127, add: None, sub: None, pad: None }
    }
}

/// A whole instrument (the part's kit)
#[derive(Clone, Debug, PartialEq)]
pub struct Instrument {
    pub name: String,
    /// 0 off (only item 0 plays, whatever the key), 1 multi (every item whose range has the key), 2 single (the first)
    pub kit_mode: u8,
    pub items: Vec<KitItem>,
}

impl Default for Instrument {
    fn default() -> Self {
        let item = KitItem { enabled: true, add: Some(AddParams::default()), ..KitItem::default() };
        Self { name: String::new(), kit_mode: 0, items: vec![item] }
    }
}

impl Instrument {
    /// The items that sound for `key`
    pub fn matching(&self, key: u8) -> impl Iterator<Item = usize> + '_ {
        let single = self.kit_mode == 2;
        let mut taken = false;
        self.items.iter().enumerate().filter_map(move |(i, it)| {
            let ok = if self.kit_mode == 0 {
                i == 0
            } else {
                it.enabled && !it.muted && key >= it.min_key && key <= it.max_key && !(single && taken)
            };
            if ok {
                taken = true;
                Some(i)
            } else {
                None
            }
        })
    }
}
