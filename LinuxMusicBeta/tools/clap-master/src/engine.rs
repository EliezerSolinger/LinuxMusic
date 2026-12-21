//! The DSP behind each plugin. Nothing here is written again from the project: the SSL bus compressor, the Pultec
//! EQP-1A and the master stereo section are the `lm_dsp` units; the peak limiter and the maximiser are the
//! `lm-plugins-effects` units run through their own descriptor (`build`) and `Processor::process`, as the host runs
//! them. The parameter tables are the project's declared ranges (the plugin schemas, the analog plugins' tables, and
//! the mixing page's knobs for the master stereo section).

use lm_dsp::analog::pultec_eqp1a::{EqP1a, EqP1aSettings};
use lm_dsp::analog::ssl_bus::{ATTACK_MARKS, RATIO_MARKS, RELEASE_MARKS, Release, SslBus, SslBusSettings};
use lm_dsp::master::{StereoSection, StereoSettings};
use lm_plugin::{BuildContext, Descriptor, Registry, ResourceView};
use lm_render::{
    BlockShape, Buffers, DisplayReader, DisplayWriter, Event, EventKind, HostOutbox, ProcessContext, ProcessSpec, Processor, Rng,
    TransportInfo, display_channel,
};
use lm_state::{PARAMS_KEY, Value};

/// Largest block a processor is given (the wrapper splits longer host blocks)
pub const CHUNK: usize = 512;
/// Most parameters of any plugin
pub const MAX_PARAMS: usize = 16;

/// One parameter: its key (the project's name for it), range, default, and whether it is stepped. A choice has its
/// keys in `choices` (the state's choice field is named by `key`); its value is the index
#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    pub key: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub stepped: bool,
    pub unit: &'static str,
    pub choices: &'static [&'static str],
}

const fn p(key: &'static str, min: f64, max: f64, default: f64, stepped: bool, unit: &'static str) -> ParamDef {
    ParamDef { key, min, max, default, stepped, unit, choices: &[] }
}

const fn choice(key: &'static str, default: f64, choices: &'static [&'static str]) -> ParamDef {
    ParamDef { key, min: 0.0, max: (choices.len() - 1) as f64, default, stepped: true, unit: "", choices }
}

/// The SSL 4000 G bus compressor (`lm_dsp::analog::ssl_bus`), from `lm-plugins-analog`'s `ssl-bus-comp` table
pub static SSL_PARAMS: [ParamDef; 8] = [
    p("threshold", -15.0, 10.0, 0.0, false, "dBu"),
    p("ratio", 0.0, 2.0, 1.0, true, ""),
    p("attack", 0.0, 5.0, 3.0, true, ""),
    p("release", 0.0, 4.0, 1.0, true, ""),
    p("makeup", -5.0, 15.0, 0.0, false, "dB"),
    p("sidechainHp", 0.0, 300.0, 0.0, false, "Hz"),
    p("link", 0.0, 1.0, 1.0, true, ""),
    p("in", 0.0, 1.0, 1.0, true, ""),
];

/// The Pultec EQP-1A (`lm_dsp::analog::pultec_eqp1a`), from `lm-plugins-analog`'s `pultec-eqp1a` table
pub static PULTEC_PARAMS: [ParamDef; 9] = [
    p("lowFrequency", 0.0, 3.0, 2.0, true, ""),
    p("lowBoost", 0.0, 10.0, 0.0, false, ""),
    p("lowAtten", 0.0, 10.0, 0.0, false, ""),
    p("highFrequency", 0.0, 6.0, 4.0, true, ""),
    p("highBoost", 0.0, 10.0, 0.0, false, ""),
    p("bandwidth", 0.0, 10.0, 5.0, false, ""),
    p("attenSelect", 0.0, 2.0, 2.0, true, ""),
    p("highAtten", 0.0, 10.0, 0.0, false, ""),
    p("in", 0.0, 1.0, 1.0, true, ""),
];

const LIMITER_CHARACTERS: [&str; 3] = ["clean", "fet", "diode"];
/// `lm-plugins-effects::peak_limiter`'s schema (ranges and defaults), and its character choice
pub static LIMITER_PARAMS: [ParamDef; 6] = [
    p("drive", 0.0, 24.0, 0.0, false, "dB"),
    p("ceiling", -20.0, 0.0, -1.0, false, "dB"),
    p("release", 20.0, 2000.0, 200.0, false, "ms"),
    p("auto", 0.0, 1.0, 1.0, true, ""),
    p("link", 0.0, 100.0, 100.0, false, "%"),
    choice("character", 0.0, &LIMITER_CHARACTERS),
];

const MAXIMISER_MODES: [&str; 4] = ["hard", "scaling", "lookahead", "maximiser"];
/// `lm-plugins-effects::maximizer`'s schema (ranges and defaults), and its mode choice
pub static MAXIMIZER_PARAMS: [ParamDef; 12] = [
    p("ceiling", -20.0, 0.0, -1.0, false, "dB"),
    p("gain", -20.0, 20.0, 0.0, false, "dB"),
    p("release", 0.01, 2.0, 0.5075, false, "s"),
    p("wet", 0.0, 1.0, 1.0, false, ""),
    p("residue", 0.0, 1.0, 0.0, false, ""),
    p("decay", 2.0, 30.0, 30.0, false, "samples"),
    p("knee", -90.0, 0.0, -12.0, false, "dB"),
    p("truePeak", 0.0, 1.0, 0.0, true, ""),
    p("dither", 0.0, 1.0, 0.0, true, ""),
    p("autoRelease", 0.0, 1.0, 0.0, true, ""),
    p("listen", 0.0, 1.0, 0.0, true, ""),
    choice("mode", 2.0, &MAXIMISER_MODES),
];

/// The master stereo section (`lm_dsp::master::StereoSection`): ranges as the mixing page's knobs declare them
pub static MASTER_PARAMS: [ParamDef; 4] = [
    p("width", 0.0, 200.0, 100.0, false, "%"),
    p("monoBass", 0.0, 100.0, 0.0, false, "%"),
    p("bassFrequency", 20.0, 500.0, 120.0, false, "Hz"),
    p("air", -12.0, 12.0, 0.0, false, "dB"),
];

/// What a plugin is: the DSP it runs and its parameters
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ssl,
    Pultec,
    Limiter,
    Maximizer,
    Master,
}

impl Kind {
    pub fn params(self) -> &'static [ParamDef] {
        match self {
            Kind::Ssl => &SSL_PARAMS,
            Kind::Pultec => &PULTEC_PARAMS,
            Kind::Limiter => &LIMITER_PARAMS,
            Kind::Maximizer => &MAXIMIZER_PARAMS,
            Kind::Master => &MASTER_PARAMS,
        }
    }

    /// Clamps a value to its parameter's range, and rounds a stepped one
    pub fn normalize(self, index: usize, value: f64) -> f64 {
        let def = &self.params()[index];
        let v = if value.is_finite() { value } else { def.default };
        let v = v.clamp(def.min, def.max);
        if def.stepped { v.round() } else { v }
    }

    pub fn defaults(self) -> Vec<f64> {
        self.params().iter().map(|d| d.default).collect()
    }
}

/// One DSP instance. `apply` takes every parameter's value (called on the audio thread when one changed; it does not
/// allocate); `process` runs a block of at most [`CHUNK`] frames in place; `channels` is 1 or 2
pub trait Engine {
    fn apply(&mut self, values: &[f64]);
    fn process(&mut self, frames: &mut [[f32; 2]], channels: usize);
    fn reset(&mut self);
    /// The gain reduction (dB, 0 or more) of each side after the last `process` (for the window's meter): the SSL's
    /// own reading, the limiter's and the maximizer's display frame. 0 for the units that do not reduce gain.
    fn reduction(&self) -> [f32; 2] {
        [0.0; 2]
    }
}

/// Builds the engine of `kind` for a rate and channel count. Allocates: called at activate, never in process
pub fn make(kind: Kind, rate: f64, channels: usize) -> Result<Box<dyn Engine>, String> {
    let mut engine: Box<dyn Engine> = match kind {
        Kind::Ssl => Box::new(SslEngine { unit: SslBus::new(rate, None, channels), knobs: [0.0; 8] }),
        Kind::Pultec => Box::new(PultecEngine { unit: EqP1a::new(rate, None, channels), settings: EqP1aSettings::default() }),
        Kind::Master => Box::new(MasterEngine { unit: StereoSection::new(rate as f32), settings: StereoSettings::default() }),
        Kind::Limiter => Box::new(chain(&lm_plugins_effects::peak_limiter::DESCRIPTOR, kind, rate, channels)?),
        Kind::Maximizer => Box::new(chain(&lm_plugins_effects::maximizer::DESCRIPTOR, kind, rate, channels)?),
    };
    let values = kind.defaults();
    engine.apply(&values);
    Ok(engine)
}

// ---- SSL bus compressor ---------------------------------------------------------------------------------------------

struct SslEngine {
    unit: SslBus,
    knobs: [f32; 8],
}

/// The plugin's settings from its parameter values (as `lm-plugins-analog`'s `ssl_bus_comp` maps them)
fn ssl_settings(k: &[f32; 8]) -> SslBusSettings {
    let index = |x: f32, len: usize| (x.round().max(0.0) as usize).min(len - 1);
    let release = index(k[3], 5);
    SslBusSettings {
        threshold_dbu: f64::from(k[0]),
        ratio: RATIO_MARKS[index(k[1], RATIO_MARKS.len())],
        attack: ATTACK_MARKS[index(k[2], ATTACK_MARKS.len())],
        release: if release == 4 { Release::Auto } else { Release::Seconds(RELEASE_MARKS[release]) },
        makeup_db: f64::from(k[4]),
        auto_makeup: false,
        sidechain_hp_hz: f64::from(k[5]),
        link: k[6] >= 0.5,
        bypass: k[7] < 0.5,
    }
}

impl Engine for SslEngine {
    fn apply(&mut self, values: &[f64]) {
        for (k, v) in self.knobs.iter_mut().zip(values) {
            *k = *v as f32;
        }
        self.unit.set(&ssl_settings(&self.knobs));
    }

    fn process(&mut self, frames: &mut [[f32; 2]], channels: usize) {
        for frame in frames.iter_mut() {
            self.unit.process(&mut frame[..channels]);
        }
    }

    fn reset(&mut self) {
        self.unit.reset();
    }

    fn reduction(&self) -> [f32; 2] {
        // `SslBus::reduction` (dB, positive); a mono unit has one channel and answers it for both
        [self.unit.reduction(0) as f32, self.unit.reduction(1) as f32]
    }
}

// ---- Pultec EQP-1A --------------------------------------------------------------------------------------------------

struct PultecEngine {
    unit: EqP1a,
    settings: EqP1aSettings,
}

/// The plugin's settings from its parameter values (as `lm-plugins-analog`'s `pultec_eqp1a` maps them)
fn pultec_settings(k: &[f64]) -> EqP1aSettings {
    let index = |v: f64| v.round().max(0.0) as usize;
    EqP1aSettings {
        low_frequency: index(k[0]),
        low_boost: k[1],
        low_atten: k[2],
        high_frequency: index(k[3]),
        high_boost: k[4],
        bandwidth: k[5],
        atten_select: index(k[6]),
        high_atten: k[7],
        in_circuit: k[8] >= 0.5,
    }
}

impl Engine for PultecEngine {
    fn apply(&mut self, values: &[f64]) {
        self.settings = pultec_settings(values);
        self.unit.set(&self.settings);
    }

    fn process(&mut self, frames: &mut [[f32; 2]], channels: usize) {
        for frame in frames.iter_mut() {
            self.unit.process(&mut frame[..channels]);
        }
    }

    fn reset(&mut self) {
        self.unit.reset();
    }
}

// ---- master stereo section ------------------------------------------------------------------------------------------

struct MasterEngine {
    unit: StereoSection,
    settings: StereoSettings,
}

impl Engine for MasterEngine {
    fn apply(&mut self, values: &[f64]) {
        self.settings = StereoSettings {
            width: values[0] as f32,
            mono_bass: values[1] as f32,
            bass_frequency: values[2] as f32,
            air: values[3] as f32,
        };
    }

    fn process(&mut self, frames: &mut [[f32; 2]], _channels: usize) {
        self.unit.process(frames, &self.settings);
    }

    fn reset(&mut self) {
        self.unit.reset();
    }
}

// ---- peak limiter and maximiser (the project's descriptor path) ----------------------------------------------------

/// One processor per choice (built up front, so a change of choice allocates nothing); the current one runs. The
/// parameter changes go to it as events at the block's start, as the host sends them
pub struct ChainEngine {
    procs: Vec<Box<dyn Processor>>,
    current: usize,
    /// The choice parameter's index (the last one)
    choice: usize,
    /// The values wanted now, per parameter (set by `apply`; the events are made from them in `process`)
    wanted: [f32; MAX_PARAMS],
    /// The last value sent to the processor, per parameter (NaN: not sent yet)
    last: [f32; MAX_PARAMS],
    pending: Vec<Event>,
    block: Vec<f32>,
    stride: usize,
    channels: usize,
    transport: TransportInfo,
    rng: Rng,
    host: HostOutbox,
    /// The processor's live display (F2): the audio side writes a frame per block, `process` reads it back for the
    /// gain-reduction meter. Triple buffer: no lock, no allocation after the build
    display: (DisplayWriter, DisplayReader),
    /// The gain reduction of each side from the last frame (dB)
    gr: [f32; 2],
    /// Size of the display frame (0 when the descriptor has none)
    display_bytes: usize,
}

fn chain(desc: &'static Descriptor, kind: Kind, rate: f64, channels: usize) -> Result<ChainEngine, String> {
    let err = |e: &dyn std::fmt::Debug| format!("{e:?}");
    let params = kind.params();
    let choice = params.len() - 1;
    let def = &params[choice];
    let registry = Registry::new(&[desc]).map_err(|e| err(&e))?;
    let resources = ResourceView::new();
    let spec = ProcessSpec { sample_rate: rate as u32, max_block: CHUNK };
    let mut procs = Vec::new();
    for key in def.choices {
        let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object()).with(def.key, Value::text(*key));
        let complete = registry.complete(desc.id, &state).map_err(|e| err(&e))?;
        let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
        procs.push((desc.build)(&complete, &cx).map_err(|e| err(&e))?);
    }
    let stride = CHUNK;
    Ok(ChainEngine {
        procs,
        current: def.default as usize,
        choice,
        wanted: [0.0; MAX_PARAMS],
        last: [f32::NAN; MAX_PARAMS],
        pending: Vec::with_capacity(MAX_PARAMS),
        block: vec![0.0; stride * channels],
        stride,
        channels,
        transport: TransportInfo {
            sample_rate: rate as u32,
            playing: false,
            recording: false,
            position: 0,
            tick: 0,
            ppq: 960,
            bpm: 120.0,
            time_signature: lm_time::TimeSignature::COMMON,
            frame: 0,
        },
        rng: Rng::new(0x4c4d_4d41),
        host: HostOutbox::default(),
        display: display_channel(desc.display.map_or(0, |d| d.bytes)),
        gr: [0.0; 2],
        display_bytes: desc.display.map_or(0, |d| d.bytes),
    })
}

impl Engine for ChainEngine {
    /// Takes the values; the events for the ones that changed are made in `process` (so a value taken twice before a
    /// block is sent once, as its last value)
    fn apply(&mut self, values: &[f64]) {
        let want = (values[self.choice].round().max(0.0) as usize).min(self.procs.len() - 1);
        if want != self.current {
            self.current = want;
            self.procs[want].reset();
            self.last = [f32::NAN; MAX_PARAMS];
        }
        for i in 0..self.choice {
            self.wanted[i] = values[i] as f32;
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]], channels: usize) {
        let n = frames.len();
        let ch = self.channels;
        for i in 0..self.choice {
            let v = self.wanted[i];
            if v.to_bits() != self.last[i].to_bits() {
                self.last[i] = v;
                self.pending.push(Event { offset: 0, kind: EventKind::Param { index: i as u32, value: v } });
            }
        }
        for c in 0..ch.min(channels.max(1)) {
            for (i, f) in frames.iter().enumerate() {
                self.block[c * self.stride + i] = f[c];
            }
        }
        let shape = BlockShape { inputs: ch, outputs: ch, sidechain: 0, in_place: true };
        let buffers = Buffers::from_block(&mut self.block, self.stride, n, shape);
        let mut cx = ProcessContext {
            frames: n,
            buffers,
            events: &self.pending,
            transport: &self.transport,
            rng: &mut self.rng,
            host: &mut self.host,
            display: if self.display_bytes > 0 { Some(&mut self.display.0) } else { None },
            upcoming: None,
            origins: &[],
        };
        self.procs[self.current].process(&mut cx);
        for _ in self.host.drain() {}
        // the display frame: little-endian f32s, the gain reduction first (limiter: left, right; maximizer: one)
        if self.display_bytes >= 8 {
            let frame = self.display.1.read();
            let f = |k: usize| f32::from_le_bytes([frame[4 * k], frame[4 * k + 1], frame[4 * k + 2], frame[4 * k + 3]]);
            let a = f(0);
            let b = if frame.len() >= 16 { f(1) } else { a };
            self.gr = [if a.is_finite() { a.max(0.0) } else { 0.0 }, if b.is_finite() { b.max(0.0) } else { 0.0 }];
        }
        for c in 0..ch.min(channels.max(1)) {
            for (i, f) in frames.iter_mut().enumerate() {
                f[c] = self.block[c * self.stride + i];
            }
        }
        if ch == 1 {
            for f in frames.iter_mut() {
                f[1] = f[0];
            }
        }
        self.pending.clear();
        // the processor keeps its own time line by the transport's frame (its glides and events): it advances
        self.transport.frame += n as u64;
        self.transport.position += n as i64;
    }

    fn reset(&mut self) {
        self.procs[self.current].reset();
        self.last = [f32::NAN; MAX_PARAMS];
        self.pending.clear();
        self.gr = [0.0; 2];
    }

    fn reduction(&self) -> [f32; 2] {
        self.gr
    }
}
