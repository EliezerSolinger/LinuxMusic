//! Amp & IR (legacy `plugins/AmpAndIr`, the fork's own): the input, through its gain, into an amp model (Neural Amp
//! Modeler, mono: the two sides' mid), then convolved with an impulse response (a guitar cabinet, an acoustic body, a
//! room), then its output gain. Either may be absent.
//!
//! The unit (its rack face: "CORVANE GP-2", a guitar preamp of the late seventies) around the model and the
//! cabinet, which are its sound and are not coloured (docs/rack-sound.md): what is around them is the box.
//! - the input: a trim (the input knob, smoothed over 5 ms so that moving it does not click), a high-impedance
//!   input stage (an FET stage behind a 1 Mohm jack, drawn as a [`Colour::Tube`] curve: soft and lopsided, mostly
//!   second harmonic) from 18 Hz to 20 kHz (the coupling capacitor and the cable's capacitance), clipping 26 dB over
//!   0 VU, so a hot pick or the knob at +24 dB drives the stage and the model gets that, as a real pedalboard
//!   input would; and its own hiss, -98 dBFS, added after the trim (so the knob lifts the signal over it, as in the
//!   hardware) and before the model, which amplifies it as it would any input;
//! - the amp model, then the IR, as they were;
//! - the output: the output knob (smoothed the same way), then a line driver of a solid-state kind
//!   ([`Colour::OpAmp`]) clipping 18 dB over 0 VU (so the box never puts out more than full scale, however hot the
//!   model or the knob), a 10 Hz output coupling that takes the DC a model may carry, and the box's floor, -92 dBFS;
//! - with no model and no IR the box is its input stage and its output stage: a plain clean pass at the level of the
//!   knobs (the input stage and the line driver are unity gain), 0 dB at 0 VU. With only an IR, the cabinet is
//!   fed by the stage; with only a model, the model by it.
//! - a model or an IR that gave a non-finite sample would be heard as a burst: the sample is replaced by silence
//!   before the output stage.
//! The two stages are oversampled 2x (their harmonics do not fold back) and delay the signal; [`STAGES_LATENCY`]
//! frames of the reported latency are theirs.
//!
//! Its state, version 1 (the legacy keys):
//! - parameters `input` and `output` (−24–24 dB, 0): the gains;
//! - fields `ir` (an `audio` resource, or null: the impulse response, decoded at the project's rate; a mono IR serves
//!   both sides, a stereo one each its own; normalized in energy, so that changing it keeps about the same level)
//!   and `nam` (a `nam` resource, or null: the bytes of a `.nam` file, the amp model).
//!
//! Wet only: the legacy W/D knob is the host's dry/wet, which delays the dry signal by the latency the processor
//! reports (the IR's block, 256 frames, when there is an IR; the amp's resampling when its model runs at another
//! rate). The effect works in place on its channel's channels, one amp and one pair of convolvers for each pair (a
//! last odd channel is a pair of itself).
//!
//! The block is cut on a grid of [`GRID`] frames of the engine's frame count and at every parameter event, so the
//! audio is the same for any block size that is a multiple of the grid (V3). A change of IR or model while it plays
//! is a new processor that takes the old one's sound over: the same IR and model go on where they were; another
//! crossfades from the old chain to the new over [`CROSSFADE_MS`].

#![forbid(unsafe_code)]

pub mod amp;
pub mod convolver;

/// The FFT lives in `lm-dsp` (the Spectrum Analyzer shares it); the convolver's path stays
pub use lm_dsp::fft;

use std::any::Any;

use lm_base::{Error, Result};
use lm_dsp::character::{Band, Colour, Hiss, Stage};
use lm_dsp::math::{dbfs_to_amp, one_pole};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Resource, Value};

use crate::amp::Amp;
use crate::convolver::{BLOCK, Convolver};

pub const ID: &str = "ampandir";
/// The crossfade from the old chain to the new when the IR or the model changes while it plays, ms
pub const CROSSFADE_MS: f32 = 10.0;
const INPUT: usize = 0;
const OUTPUT: usize = 1;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.ampandir.name",
    kind: PluginKind::Effect,
    schemas,
    ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:ampandir", 1)
            .param(ParamSpec::new("input", -24.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new("output", -24.0, 24.0, 0.0).unit("dB"))
            .field(FieldSpec::new("ir", FieldKind::Resource("audio")).nullable().default(Value::NULL))
            .field(FieldSpec::new("nam", FieldKind::Resource("nam")).nullable().default(Value::NULL)),
    ]
}

fn ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// The IR's two sides, normalized together to unit energy per side (the legacy `loadImpulseResponse`, after its
/// resampling: here the resource is decoded at the project's rate). Keys: `plugin.ampandir.ir_empty`,
/// `plugin.ampandir.ir_silent`
pub fn impulse_sides(channels: &[&[f32]]) -> Result<[Vec<f32>; 2]> {
    let frames = channels.first().map_or(0, |c| c.len());
    if frames == 0 {
        return Err(Error::new("plugin.ampandir.ir_empty"));
    }
    let mut sides: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let mut energy = 0.0f64;
    for (side, out) in sides.iter_mut().enumerate() {
        let channel = channels[side.min(channels.len() - 1)];
        out.extend_from_slice(&channel[..frames]);
        for &x in out.iter() {
            energy += f64::from(x * x);
        }
    }
    if !energy.is_finite() || energy <= 0.0 {
        return Err(Error::new("plugin.ampandir.ir_silent"));
    }
    let scale = (1.0 / (energy / 2.0).sqrt()) as f32;
    for side in &mut sides {
        for x in side.iter_mut() {
            *x *= scale;
        }
    }
    Ok(sides)
}

/// The input stage's clipping level over 0 VU, dB
pub const INPUT_HEADROOM_DB: f32 = 26.0;
/// The output line driver's clipping level over 0 VU, dB
pub const OUTPUT_HEADROOM_DB: f32 = 18.0;
/// The hiss of the input stage and the floor of the output, dBFS
pub const INPUT_HISS_DBFS: f32 = -98.0;
pub const OUTPUT_FLOOR_DBFS: f32 = -92.0;
/// The frames the two oversampled stages delay the signal in the bass (each 3.5, measured by the tests)
pub const STAGES_LATENCY: u32 = 7;
/// The time of a knob's smoothing, seconds
pub const SMOOTHING: f32 = 0.005;

/// The part of a pair before the amp: the input coupling and cable, the stage, the hiss
#[derive(Debug)]
struct Front {
    band: Band,
    /// The coupling after the stage: the DC its lopsided curve makes when it is driven does not reach the model
    coupling: Band,
    stage: Stage,
    hiss: Hiss,
}

/// The part after the cabinet: the line driver, the output coupling, the floor
#[derive(Debug)]
struct Back {
    stage: Stage,
    band: Band,
    hiss: Hiss,
}

/// One pair's amp and convolvers
#[derive(Debug, Default)]
struct Chain {
    amp: Option<Amp>,
    ir: Option<Box<[Convolver; 2]>>,
}

impl Chain {
    fn latency(&self) -> u32 {
        self.ir.as_ref().map_or(0, |_| BLOCK as u32) + self.amp.as_ref().map_or(0, Amp::latency)
    }

    /// The legacy `process` without its gains, on a piece of a pair
    fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        if let Some(amp) = self.amp.as_mut() {
            // The amp is mono: the sides' mid, to both sides
            for (l, r) in left.iter_mut().zip(right.iter()) {
                *l = (*l + *r) * 0.5;
            }
            amp.process(left);
            right.copy_from_slice(left);
        }
        if let Some(ir) = self.ir.as_mut() {
            ir[0].process(left);
            ir[1].process(right);
        }
    }

    fn reset(&mut self) {
        if let Some(amp) = self.amp.as_mut() {
            amp.reset();
        }
        if let Some(ir) = self.ir.as_mut() {
            ir[0].reset();
            ir[1].reset();
        }
    }
}

#[derive(Debug)]
struct Pair {
    front: Front,
    chain: Chain,
    /// The chain this one took over from, playing out under a crossfade (kept until the processor is dropped: never
    /// freed on the audio thread)
    fading: Chain,
    back: Back,
}

/// A knob's gain, smoothed per frame (so the same for any block size)
#[derive(Clone, Copy, Debug)]
struct Gain {
    target: f32,
    now: f32,
}

impl Gain {
    fn new(target: f32) -> Self {
        Self { target, now: target }
    }

    #[inline]
    fn next(&mut self, coefficient: f32) -> f32 {
        let d = self.target - self.now;
        // (settled: exactly the target, so a steady knob is a steady gain)
        self.now =
            if d.abs() <= 1.0e-6 * self.target.abs().max(1.0e-3) { self.target } else { self.now + d * coefficient };
        self.now
    }
}

/// The processor
#[derive(Debug)]
pub struct AmpAndIr {
    pairs: Vec<Pair>,
    channels: usize,
    /// The resources this was built with: the same ones are taken over as they are, other ones crossfaded
    ir_key: Option<Resource>,
    nam_key: Option<Resource>,
    /// The knobs (dB) and their gains (amplitude)
    knobs: [f32; 2],
    gains: [Gain; 2],
    coefficient: f32,
    /// Frames of the crossfade left, and its length
    fade_left: usize,
    fade_frames: usize,
    piece: [[f32; GRID]; 2],
    old: [[f32; GRID]; 2],
    frames: [[f32; 2]; GRID],
    ramps: [[f32; GRID]; 2],
}

impl AmpAndIr {
    fn set(&mut self, index: usize, value: f32) {
        if let Some(knob) = self.knobs.get_mut(index) {
            *knob = value;
            self.gains[index].target = dbfs_to_amp(value);
        }
    }

    fn run_piece(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let channels = self.channels;
        for i in 0..n {
            for k in 0..2 {
                self.ramps[k][i] = self.gains[k].next(self.coefficient);
            }
        }
        for (p, pair) in self.pairs.iter_mut().enumerate() {
            let (l, r) = (2 * p, (2 * p + 1).min(channels - 1));
            let [left, right] = &mut self.piece;
            let (left, right) = (&mut left[..n], &mut right[..n]);
            let frames = &mut self.frames[..n];
            // The input: the trim, the coupling, the stage, its hiss
            left.copy_from_slice(&cx.buffers.in_out(l)[at..at + n]);
            right.copy_from_slice(&cx.buffers.in_out(r)[at..at + n]);
            // (a non-finite sample in would stay in the filters and the model for good: it is silence)
            let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
            for (i, f) in frames.iter_mut().enumerate() {
                *f = [finite(left[i]) * self.ramps[0][i], finite(right[i]) * self.ramps[0][i]];
            }
            pair.front.band.process(frames);
            pair.front.stage.process(frames, 1.0);
            pair.front.coupling.process(frames);
            pair.front.hiss.add(frames, INPUT_HISS_DBFS);
            for (i, f) in frames.iter().enumerate() {
                left[i] = f[0];
                right[i] = f[1];
            }
            let fading = self.fade_left > 0;
            if fading {
                self.old[0][..n].copy_from_slice(left);
                self.old[1][..n].copy_from_slice(right);
            }
            pair.chain.run(left, right);
            if fading {
                let [ol, or] = &mut self.old;
                let (ol, or) = (&mut ol[..n], &mut or[..n]);
                pair.fading.run(ol, or);
                let total = self.fade_frames as f32;
                for i in 0..n {
                    let new = (self.fade_frames - self.fade_left.saturating_sub(i)) as f32 / total;
                    left[i] = left[i] * new + ol[i] * (1.0 - new);
                    right[i] = right[i] * new + or[i] * (1.0 - new);
                }
            }
            // The output: the knob, the line driver, the coupling, the floor
            for (i, f) in frames.iter_mut().enumerate() {
                *f = [finite(left[i]) * self.ramps[1][i], finite(right[i]) * self.ramps[1][i]];
            }
            pair.back.stage.process(frames, 1.0);
            pair.back.band.process(frames);
            pair.back.hiss.add(frames, OUTPUT_FLOOR_DBFS);
            cx.buffers.in_out(l)[at..at + n].iter_mut().zip(frames.iter()).for_each(|(o, f)| *o = f[0]);
            if r != l {
                cx.buffers.in_out(r)[at..at + n].iter_mut().zip(frames.iter()).for_each(|(o, f)| *o = f[1]);
            }
        }
        self.fade_left = self.fade_left.saturating_sub(n);
    }
}

impl Processor for AmpAndIr {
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
            pair.front.band.reset();
            pair.front.stage.reset();
            pair.front.coupling.reset();
            pair.back.stage.reset();
            pair.back.band.reset();
        }
        self.fade_left = 0;
    }

    fn latency(&self) -> u32 {
        self.pairs.first().map_or(0, |p| p.chain.latency()) + STAGES_LATENCY
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.pairs.len() != self.pairs.len() {
            return Adopted::No;
        }
        // The box around the chain is the same whatever the chain is: it, and the knobs' smoothing, go on
        for (new, old) in self.gains.iter_mut().zip(&old.gains) {
            new.now = old.now;
        }
        for (new, old) in self.pairs.iter_mut().zip(old.pairs.iter_mut()) {
            std::mem::swap(&mut new.front, &mut old.front);
            std::mem::swap(&mut new.back, &mut old.back);
        }
        if old.ir_key == self.ir_key && old.nam_key == self.nam_key {
            // The same chain: it goes on where it was (and so does a crossfade it was in)
            for (new, old) in self.pairs.iter_mut().zip(old.pairs.iter_mut()) {
                std::mem::swap(&mut new.chain, &mut old.chain);
                std::mem::swap(&mut new.fading, &mut old.fading);
            }
            self.fade_left = old.fade_left;
            self.fade_frames = old.fade_frames;
        } else {
            // Another IR or model: the old chain plays out under a crossfade to the new one
            for (new, old) in self.pairs.iter_mut().zip(old.pairs.iter_mut()) {
                std::mem::swap(&mut new.fading, &mut old.chain);
            }
            self.fade_left = self.fade_frames;
        }
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl AmpAndIr {
    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } => self.set(index as usize, value),
            EventKind::AllSoundOff => Processor::reset(self),
            _ => {}
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let rate = f64::from(cx.spec.sample_rate);
    let knobs = [s.param_f32("input")?, s.param_f32("output")?];
    let ir_key = s.resource("ir")?.cloned();
    let nam_key = s.resource("nam")?.cloned();
    let sides = match &ir_key {
        Some(r) => {
            let data = cx.resources.audio(r)?;
            let channels: Vec<&[f32]> = (0..data.channels()).map(|c| data.channel(c)).collect();
            Some(impulse_sides(&channels)?)
        }
        None => None,
    };
    let model = match &nam_key {
        Some(r) => Some(cx.resources.bytes(r)?),
        None => None,
    };
    let channels = usize::from(cx.channels).max(1);
    let mut pairs = Vec::new();
    for _ in 0..channels.div_ceil(2) {
        let amp = match &model {
            Some(bytes) => Some(Amp::new(bytes, rate)?),
            None => None,
        };
        let ir = sides.as_ref().map(|[l, r]| Box::new([Convolver::new(l), Convolver::new(r)]));
        let rate32 = cx.spec.sample_rate as f32;
        let seed = 0x0a3b_1d9e_u64.wrapping_add(7 * pairs.len() as u64 + 1);
        let front = Front {
            band: Band::new(18.0, 20_000.0, rate32),
            coupling: Band::new(8.0, 1.0e9, rate32),
            stage: Stage::new(Colour::Tube, INPUT_HEADROOM_DB, rate32),
            hiss: Hiss::new(seed),
        };
        let back = Back {
            stage: Stage::new(Colour::OpAmp, OUTPUT_HEADROOM_DB, rate32),
            band: Band::new(10.0, 1.0e9, rate32),
            hiss: Hiss::new(seed ^ 0x5555_aaaa),
        };
        pairs.push(Pair { front, chain: Chain { amp, ir }, fading: Chain::default(), back });
    }
    let fade_frames = ((CROSSFADE_MS / 1000.0) * cx.spec.sample_rate as f32).round().max(1.0) as usize;
    let mut processor = AmpAndIr {
        pairs,
        channels,
        ir_key,
        nam_key,
        knobs,
        gains: [Gain::new(1.0); 2],
        coefficient: one_pole(SMOOTHING, cx.spec.sample_rate as f32),
        fade_left: 0,
        fade_frames,
        piece: [[0.0; GRID]; 2],
        old: [[0.0; GRID]; 2],
        frames: [[0.0; 2]; GRID],
        ramps: [[1.0; GRID]; 2],
    };
    processor.set(INPUT, knobs[INPUT]);
    processor.set(OUTPUT, knobs[OUTPUT]);
    for gain in &mut processor.gains {
        gain.now = gain.target;
    }
    Ok(Box::new(processor))
}
