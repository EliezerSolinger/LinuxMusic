//! Amplifikation Lite (legacy `plugins/AmplifikationLite`): a guitar amp with a clean, a rhythm and a lead channel,
//! modeled from measurements of Kuassa's free Amplifikation Lite (black box: test signals in, the output analyzed; the
//! binary was never disassembled). The model, its tables and its panel are the legacy's; `legado/plugins/AmplifikationLite/README.md`
//! has the chain and how close it is to the original.
//!
//! The amp is mono, as the original: the two sides' mean goes in and the one result comes out on both sides (a mono
//! channel has the one signal). The model runs at 48 kHz, the rate it was measured at: at another engine rate the
//! audio is resampled to it and back (libsamplerate, streaming, medium quality) into a FIFO that starts with a cushion
//! of silence; the reported latency is the model's (about 450 frames, or about 15 with `lowLatency` on), the cushion and the two converters' delays, and
//! the external cabinet's block when it convolves.
//!
//! Its state, version 2 (1 had no `lowLatency`):
//! - parameters `input` (0.2), `gain`, `bass`, `middle`, `treble`, `presence`, `volume` (0.5 each), all 0 to 1, the
//!   legacy knobs and ranges;
//! - fields `channel` (`clean`, `rhythm`, `lead`), `cabinet` (`int`: the original's cabinet, measured; `off`;
//!   `ext`: the impulse response of `ir`) and `ir` (an `audio` resource, or null; its first channel, normalized in
//!   energy, convolved after the amp while the cabinet is `ext`; with none, `ext` passes the amp as it is).
//!
//! - field `lowLatency` (`off`, `on`): on, the model's linear filters lose their delay (minimum phase instead of linear
//!   phase, the power amp's convolution without its block of delay, and the external cabinet's too): the reported latency
//!   drops from 448 frames (9.3 ms) to about 20 (0.4 ms), at a measured deviation in the filters' phase
//!   (`docs/amplifikation-lite.md`).
//!
//! Wet only: the host's dry/wet mixes the dry signal, delayed by the latency this reports. The input and volume
//! gains glide over 5 ms (the legacy stepped them), so moving a knob does not click; a changed channel or cabinet
//! rebuilds the processor, which takes the old one's sound over (the model's memory goes on, the new settings apply).
//!
//! Kuassa Lite ([`KUASSA_LITE`], `kuassa-lite`) is the same amp (the same state, parameters and fields) on the lighter
//! variant of the model ([`AmpLiteDsp::lite`]): under half the CPU at 48 kHz and at 44.1 kHz for a measured, small
//! deviation (`tests/lite_ab.rs`, `docs/amplifikation-lite.md`). It reports the original's latency.
//!
//! The block is cut on a grid of [`GRID`] frames of the engine's frame count and at every parameter event (V3).

#![forbid(unsafe_code)]

pub mod data;
pub mod dsp;
pub mod minphase;

use std::any::Any;

use lm_base::{Error, Result};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Resource, Value};
use lm_sys_samplerate::{Quality, Resampler};

use crate::dsp::{AmpLiteDsp, HeadTail, Settings};

pub const ID: &str = "amplifikation";
/// The Lite variant's id (see [`KUASSA_LITE`])
pub const LITE_ID: &str = "kuassa-lite";

/// The channel's keys, in the order of the model's modes
pub const CHANNELS: &[&str] = &["clean", "rhythm", "lead"];
/// The cabinet's keys
pub const CABINETS: &[&str] = &["int", "off", "ext"];

/// The parameters' keys, in the schema's order
pub const KNOBS: [&str; 7] = ["input", "gain", "bass", "middle", "treble", "presence", "volume"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.amplifikation.name",
    kind: PluginKind::Effect,
    schemas,
    ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

/// Kuassa Lite: the same amp (the same parameters, fields and state) on the cheaper variant of the model
/// ([`AmpLiteDsp::lite`]): about half the CPU at a small, measured deviation from the original
pub static KUASSA_LITE: Descriptor = Descriptor {
    id: LITE_ID,
    name: "plugin.kuassa-lite.name",
    kind: PluginKind::Effect,
    schemas: lite_schemas,
    ports,
    velocity: Velocity::Ignored,
    display: None,
    build: build_lite,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![schema("plugin:amplifikation")]
}

fn lite_schemas() -> Vec<NodeSchema> {
    vec![schema("plugin:kuassa-lite")]
}

fn schema(node: &'static str) -> NodeSchema {
    {
        NodeSchema::new(node, 2)
            .upgrade(1, upgrade_1)
            .param(ParamSpec::new("input", 0.0, 1.0, 0.2))
            .param(ParamSpec::new("gain", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("bass", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("middle", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("treble", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("presence", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("volume", 0.0, 1.0, 0.5))
            .field(FieldSpec::choice("channel", CHANNELS, "clean"))
            .field(FieldSpec::choice("cabinet", CABINETS, "int"))
            .field(FieldSpec::new("ir", FieldKind::Resource("audio")).nullable().default(Value::NULL))
            .field(FieldSpec::choice(LOW_LATENCY, LOW_LATENCY_CHOICES, "off"))
    }
}

/// The key and choices of the LOW LATENCY switch
pub const LOW_LATENCY: &str = "lowLatency";
pub const LOW_LATENCY_CHOICES: &[&str] = &["off", "on"];

/// Version 1 had no low latency switch: it is off
fn upgrade_1(state: Value) -> Result<Value> {
    Ok(if state.get(LOW_LATENCY).is_some() { state } else { state.with(LOW_LATENCY, Value::text("off")) })
}

fn ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// The external cabinet's impulse response: its first channel, normalized to unit energy (the legacy
/// `loadImpulseResponse`, after its resampling: here the resource is decoded at the project's rate). Keys:
/// `plugin.amplifikation.ir_empty`, `plugin.amplifikation.ir_silent`
pub fn impulse(channel: &[f32]) -> Result<Vec<f32>> {
    if channel.is_empty() {
        return Err(Error::new("plugin.amplifikation.ir_empty"));
    }
    let energy: f64 = channel.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    if !energy.is_finite() || energy <= 0.0 {
        return Err(Error::new("plugin.amplifikation.ir_silent"));
    }
    let scale = (1.0 / energy.sqrt()) as f32;
    Ok(channel.iter().map(|&x| x * scale).collect())
}

/// The crossfade from the old channel to the new when the channel changes while it plays, seconds
pub const CROSSFADE: f64 = 0.02;
const CONVERTER: Quality = Quality::Medium;
/// The Lite variant's converters, when the engine's rate is not the model's (narrower band, a shorter filter)
const CONVERTER_LITE: Quality = Quality::Medium;
/// Frames of silence the resampled output waits on (the converters' jitter)
const CUSHION: usize = 256;
/// The ratios allowed between the model's rate and the engine's
const MIN_RATIO: f64 = 1.0 / 64.0;
const MAX_RATIO: f64 = 64.0;

/// Runs `input` through `state`: all of it is consumed; the output frames written are returned (the legacy `convert`)
fn convert(state: &mut Resampler, mut input: &[f32], output: &mut [f32]) -> usize {
    let mut produced = 0;
    while !input.is_empty() {
        let Ok(done) = state.process(input, &mut output[produced..]) else { break };
        produced += done.output_frames;
        input = &input[done.input_frames..];
        if done.input_frames == 0 && done.output_frames == 0 {
            break;
        }
    }
    produced
}

/// The delay (in output frames) of a converter of this kind at `ratio`: where an impulse comes out, its peak refined
/// between its neighbours (a parabola)
fn converter_delay(quality: Quality, ratio: f64) -> Result<f64> {
    let mut state = Resampler::new(quality, 1, ratio)?;
    let frames = 4096usize;
    let mut input = vec![0.0f32; frames];
    input[0] = 1.0;
    let mut output = vec![0.0f32; (frames as f64 * ratio + 256.0) as usize];
    let produced = convert(&mut state, &input, &mut output);
    let out = &output[..produced];
    let mut peak = 0;
    for (i, x) in out.iter().enumerate() {
        if x.abs() > out[peak].abs() {
            peak = i;
        }
    }
    if peak == 0 || peak + 1 >= produced {
        return Ok(peak as f64);
    }
    let (a, b, c) = (f64::from(out[peak - 1]), f64::from(out[peak]), f64::from(out[peak + 1]));
    let denominator = a - 2.0 * b + c;
    Ok(peak as f64 + if denominator != 0.0 { 0.5 * (a - c) / denominator } else { 0.0 })
}

/// The resampling around the model when the engine runs at another rate than 48 kHz
struct Resampling {
    up: Resampler,
    down: Resampler,
    at_model: Vec<f32>,
    down_output: Vec<f32>,
    fifo: Vec<f32>,
    read: usize,
    fill: usize,
}

impl Resampling {
    fn new(quality: Quality, ratio: f64) -> Result<Self> {
        Ok(Self {
            up: Resampler::new(quality, 1, ratio)?,
            down: Resampler::new(quality, 1, 1.0 / ratio)?,
            at_model: vec![0.0; (GRID as f64 * ratio).ceil() as usize + 256],
            down_output: vec![0.0; GRID + 256],
            fifo: vec![0.0; 4 * GRID + CUSHION],
            read: 0,
            fill: CUSHION,
        })
    }

    fn reset(&mut self) {
        let _ = self.up.reset();
        let _ = self.down.reset();
        self.fifo.fill(0.0);
        self.read = 0;
        self.fill = CUSHION;
    }
}

/// The model and its resampling (none while a chain only waits to be swapped into)
#[derive(Default)]
struct Chain {
    dsp: Option<Box<AmpLiteDsp>>,
    resampling: Option<Resampling>,
}

impl Chain {
    /// The model on `io` (up to `GRID` frames), at the engine's rate
    fn run_model(&mut self, io: &mut [f32]) {
        let Some(dsp) = self.dsp.as_mut() else { return };
        let Some(r) = self.resampling.as_mut() else {
            dsp.process(io);
            return;
        };
        // up to 48 kHz, the model, back down into the FIFO, out of it
        let made = convert(&mut r.up, io, &mut r.at_model);
        if made > 0 {
            dsp.process(&mut r.at_model[..made]);
            let back = convert(&mut r.down, &r.at_model[..made], &mut r.down_output);
            let size = r.fifo.len();
            for &x in &r.down_output[..back] {
                if r.fill >= size {
                    break;
                }
                r.fifo[(r.read + r.fill) % size] = x;
                r.fill += 1;
            }
        }
        let size = r.fifo.len();
        for x in io {
            if r.fill == 0 {
                *x = 0.0;
                continue;
            }
            *x = r.fifo[r.read];
            r.read = (r.read + 1) % size;
            r.fill -= 1;
        }
    }

    fn reset(&mut self) {
        if let Some(dsp) = self.dsp.as_mut() {
            dsp.reset();
        }
        if let Some(r) = self.resampling.as_mut() {
            r.reset();
        }
    }
}

/// One mono amp: the chain, the one it took over from while it fades out (a changed channel: the new one starts from
/// rest, the old one plays out under a crossfade; kept until the processor is dropped, never freed on the audio
/// thread), the external cabinet
struct Pair {
    chain: Chain,
    fading: Chain,
    ir: Option<HeadTail>,
}

impl std::fmt::Debug for Pair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pair").finish_non_exhaustive()
    }
}

/// The processor
#[derive(Debug)]
pub struct Amplifikation {
    pairs: Vec<Pair>,
    channels: usize,
    settings: Settings,
    external: bool,
    dirty: bool,
    ir_key: Option<Resource>,
    low_latency: bool,
    latency: u32,
    piece: [f32; GRID],
    old: [f32; GRID],
    /// Frames of the crossfade left, and its length
    fade_left: usize,
    fade_frames: usize,
}

impl Amplifikation {
    fn run_piece(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        if self.dirty {
            for pair in &mut self.pairs {
                if let Some(dsp) = pair.chain.dsp.as_mut() {
                    dsp.set(&self.settings);
                }
            }
            self.dirty = false;
        }
        let channels = self.channels;
        for (p, pair) in self.pairs.iter_mut().enumerate() {
            let (l, r) = (2 * p, (2 * p + 1).min(channels - 1));
            let piece = &mut self.piece[..n];
            // the amp is mono: the sides' mean (a non-finite sample would stay in the model for good: silence)
            let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
            {
                let left = &cx.buffers.in_out(l)[at..at + n];
                for (m, x) in piece.iter_mut().zip(left) {
                    *m = finite(*x);
                }
            }
            if r != l {
                let right = &cx.buffers.in_out(r)[at..at + n];
                for (m, x) in piece.iter_mut().zip(right) {
                    *m = (*m + finite(*x)) * 0.5;
                }
            }
            let fading = self.fade_left > 0 && pair.fading.dsp.is_some();
            if fading {
                self.old[..n].copy_from_slice(piece);
            }
            pair.chain.run_model(piece);
            if fading {
                let old = &mut self.old[..n];
                pair.fading.run_model(old);
                let total = self.fade_frames as f32;
                for (i, (x, o)) in piece.iter_mut().zip(old.iter()).enumerate() {
                    let new = (self.fade_frames - self.fade_left.saturating_sub(i)) as f32 / total;
                    *x = *x * new + *o * (1.0 - new);
                }
            }
            // the cabinet: INT is the model's (built in), EXT convolves with the loaded impulse response, OFF passes
            if self.external
                && let Some(ir) = pair.ir.as_mut()
            {
                ir.process(piece);
            }
            cx.buffers.in_out(l)[at..at + n].copy_from_slice(piece);
            if r != l {
                cx.buffers.in_out(r)[at..at + n].copy_from_slice(piece);
            }
        }
        self.fade_left = self.fade_left.saturating_sub(n);
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                let s = &mut self.settings;
                match index {
                    0 => s.input = value,
                    1 => s.gain = value,
                    2 => s.bass = value,
                    3 => s.middle = value,
                    4 => s.treble = value,
                    5 => s.presence = value,
                    6 => s.volume = value,
                    _ => return,
                }
                self.dirty = true;
            }
            EventKind::AllSoundOff => Processor::reset(self),
            _ => {}
        }
    }
}

impl Processor for Amplifikation {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events = cx.events;
        let origin = cx.transport.frame;
        let mut e = 0;
        let mut at = 0;
        while at < frames {
            while e < events.len() && (events[e].offset as usize) <= at {
                self.event(events[e].kind);
                e += 1;
            }
            let grid = GRID - ((origin + at as u64) % GRID as u64) as usize;
            let mut end = (at + grid).min(frames);
            if e < events.len() {
                end = end.min(events[e].offset as usize).max(at + 1);
            }
            self.run_piece(cx, at, end - at);
            at = end;
        }
        for ev in &events[e..] {
            self.event(ev.kind);
        }
    }

    fn reset(&mut self) {
        for pair in &mut self.pairs {
            pair.chain.reset();
            pair.fading.reset();
            if let Some(ir) = pair.ir.as_mut() {
                ir.reset();
            }
        }
        self.fade_left = 0;
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.pairs.len() != self.pairs.len() {
            return Adopted::No;
        }
        // (the two modes' filters differ: the other mode's chain plays out under a crossfade, like another channel's)
        let same_ir = old.ir_key == self.ir_key && old.low_latency == self.low_latency;
        let same_channel = old.settings.channel == self.settings.channel && old.low_latency == self.low_latency;
        for (new, old) in self.pairs.iter_mut().zip(old.pairs.iter_mut()) {
            if same_channel {
                // the model goes on where it was, with the new settings (and so does a crossfade it was in)
                std::mem::swap(&mut new.chain, &mut old.chain);
                std::mem::swap(&mut new.fading, &mut old.fading);
                if let Some(dsp) = new.chain.dsp.as_mut() {
                    dsp.set(&self.settings);
                }
            } else {
                // another channel is another model: it starts from rest and the old one plays out under a crossfade
                std::mem::swap(&mut new.fading, &mut old.chain);
            }
            if same_ir {
                std::mem::swap(&mut new.ir, &mut old.ir);
            }
        }
        if same_channel {
            self.fade_left = old.fade_left;
        } else {
            self.fade_left = self.fade_frames;
        }
        self.dirty = false;
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    build_variant(state, cx, false)
}

fn build_lite(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    build_variant(state, cx, true)
}

/// The amp built from `state`: the measured model, or with `lite` its cheaper variant
fn build_variant(state: &Value, cx: &BuildContext<'_>, lite: bool) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let rate = f64::from(cx.spec.sample_rate);
    let mut settings = Settings {
        input: s.param_f32("input")?,
        gain: s.param_f32("gain")?,
        bass: s.param_f32("bass")?,
        middle: s.param_f32("middle")?,
        treble: s.param_f32("treble")?,
        presence: s.param_f32("presence")?,
        volume: s.param_f32("volume")?,
        ..Settings::default()
    };
    settings.channel = s.choice("channel", |k| CHANNELS.iter().position(|c| *c == k))?;
    let cabinet = s.choice("cabinet", |k| CABINETS.iter().position(|c| *c == k))?;
    settings.internal_cabinet = cabinet == 0;
    let external = cabinet == 2;
    let ir_key = s.resource("ir")?.cloned();
    let low_latency = s.choice(LOW_LATENCY, |k| LOW_LATENCY_CHOICES.iter().position(|c| *c == k))? == 1;
    let ir = match &ir_key {
        Some(r) => {
            let data = cx.resources.audio(r)?;
            if data.channels() == 0 {
                return Err(Error::new("plugin.amplifikation.ir_empty"));
            }
            Some(HeadTail::new(&impulse(data.channel(0))?, low_latency))
        }
        None => None,
    };

    // the model's rate against the engine's
    let ratio = data::MODEL_RATE / rate;
    if !(MIN_RATIO..=MAX_RATIO).contains(&ratio) {
        return Err(Error::new("plugin.amplifikation.bad_rate").arg("rate", rate));
    }
    let quality = if lite { CONVERTER_LITE } else { CONVERTER };
    let resampled = (data::MODEL_RATE - rate).abs() > 0.5;
    let mut resample_latency = 0.0;
    if resampled {
        resample_latency =
            CUSHION as f64 + converter_delay(quality, ratio)? / ratio + converter_delay(quality, 1.0 / ratio)?;
    }

    let channels = usize::from(cx.channels).max(1);
    let mut pairs = Vec::new();
    for _ in 0..channels.div_ceil(2) {
        let chain = Chain {
            dsp: Some(Box::new(AmpLiteDsp::with_options(settings, lite, low_latency))),
            resampling: if resampled { Some(Resampling::new(quality, ratio)?) } else { None },
        };
        pairs.push(Pair { chain, fading: Chain::default(), ir: ir.clone() });
    }
    let model = pairs[0].chain.dsp.as_ref().map_or(0, |d| d.latency()) as f64 / ratio;
    let mut latency = model.round() as u32 + resample_latency.round() as u32;
    if external && let Some(ir) = &ir {
        latency += ir.latency() as u32;
    }
    Ok(Box::new(Amplifikation {
        pairs,
        channels,
        settings,
        external,
        dirty: false,
        ir_key,
        low_latency,
        latency,
        piece: [0.0; GRID],
        old: [0.0; GRID],
        fade_left: 0,
        fade_frames: (CROSSFADE * rate).round().max(1.0) as usize,
    }))
}
