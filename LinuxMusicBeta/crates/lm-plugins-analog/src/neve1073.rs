//! Neve 1073 channel amplifier (`lm_dsp::analog::neve1073`): input transformer, mic/line amplifier with its 5 dB steps,
//! the equalizer (HF and LF shelves, mid peak), the passive high-pass filter, the class A output amplifier and the output
//! transformer. The 1084 ([`crate::neve1084`]) is the same engine with its own switch points; this module holds what both
//! plugins share.
//!
//! State, version 1: `source` (switch: 0 mic, 1 line; 1), `micGain` (0–12: +20 to +80 dB in 5 dB steps; 4), `lineGain`
//! (0–6: -10 to +20 dB; 2), `micImpedance` (switch: 0 300 ohms, 1 1200 ohms; 1), `eqIn` (switch, on), `highGain`
//! (dB, -16 to +16; 0), `midGain` (dB, -18 to +18; 0), `lowGain` (dB, -16 to +16; 0), `lowFrequency` (0–3: 35, 60, 110,
//! 220 Hz; 1), `midFrequency` (0–5: 0.36, 0.7, 1.6, 3.2, 4.8, 7.2 kHz; 2), `highPass` (0 off, 1–4: 50, 80, 160, 300 Hz; 0),
//! `phase` (switch, off), `output` (dB, -40 to 0; 0); fields `unit` (the instance's unit, drawn when it is inserted) and
//! `reference` (the reference unit instead; off). The 1084 adds `highFrequency` (0–2: 10, 12, 16 kHz; 1), `midRange` (0
//! ±18 dB, 1 ±12 dB; 0), `midQ` (switch, high Q; off) and `lowPass` (0 off, 1–5: 18, 14, 10, 8, 6 kHz; 0), and its
//! `highPass` steps are 45, 70, 160, 360 Hz.
//!
//! Version 2 adds the field `lowLatency` (choice, off: the sound as it was). On, the nonlinear chain runs at 2 times the
//! rate instead of 4: half the cost and one half-band stage's delay less, with the saturating parts' aliasing a little
//! higher (see `docs/analogicos.md`).
//!
//! A mono channel is one amplifier; a stereo one a matched pair (the same controls); more channels, pairs and a last unit.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::neve1073::{Model, Neve, NeveSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "neve1073";

/// A parameter: key, min, max, default, scale
pub(crate) type Param = (&'static str, f64, f64, f64, Scale);

/// The 1073's parameters: the first 13 are the panel's; [`crate::neve1084`] adds its four
pub(crate) const PARAMS: [Param; 13] = [
    ("source", 0.0, 1.0, 1.0, Scale::Stepped),
    ("micGain", 0.0, 12.0, 4.0, Scale::Stepped),
    ("lineGain", 0.0, 6.0, 2.0, Scale::Stepped),
    ("micImpedance", 0.0, 1.0, 1.0, Scale::Stepped),
    ("eqIn", 0.0, 1.0, 1.0, Scale::Stepped),
    ("highGain", -16.0, 16.0, 0.0, Scale::Linear),
    ("midGain", -18.0, 18.0, 0.0, Scale::Linear),
    ("lowGain", -16.0, 16.0, 0.0, Scale::Linear),
    ("lowFrequency", 0.0, 3.0, 1.0, Scale::Stepped),
    ("midFrequency", 0.0, 5.0, 2.0, Scale::Stepped),
    ("highPass", 0.0, 4.0, 0.0, Scale::Stepped),
    ("phase", 0.0, 1.0, 0.0, Scale::Stepped),
    ("output", -40.0, 0.0, 0.0, Scale::Linear),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.neve1073.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

pub(crate) fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// The schema of a model's plugin: its type name and parameters
pub(crate) fn schema(type_name: &'static str, params: &[Param]) -> Vec<NodeSchema> {
    let mut s = NodeSchema::new(type_name, 2).upgrade(1, upgrade_1);
    for (key, min, max, def, scale) in params {
        s = s.param(ParamSpec::new(key, *min, *max, *def).scale(*scale));
    }
    vec![
        s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn())
            .field(FieldSpec::bool("reference", false))
            .field(FieldSpec::choice("lowLatency", LOW_LATENCY, "off")),
    ]
}

/// The choices of the `lowLatency` field
pub(crate) const LOW_LATENCY: &[&str] = &["off", "on"];

/// Version 1 had no low latency switch: it is off
fn upgrade_1(state: Value) -> Result<Value> {
    Ok(state.with("lowLatency", Value::text("off")))
}

/// The latency (frames) at 4 times and at 2 times the rate
const LATENCY: u32 = 6;
const LATENCY_LOW: u32 = 5;

/// The length of the crossfade when the mode changes under a running signal
const FADE_SECONDS: f64 = 0.010;

fn schemas() -> Vec<NodeSchema> {
    schema("plugin:neve1073", &PARAMS)
}

/// The knobs, by key (the ones a model lacks keep their defaults)
#[derive(Clone, Copy, Debug)]
pub(crate) struct Knobs {
    values: [f32; 17],
}

/// The knobs' slots: the 1073's 13, then `highFrequency`, `midRange`, `midQ`, `lowPass`
const KEYS: [&str; 17] = [
    "source",
    "micGain",
    "lineGain",
    "micImpedance",
    "eqIn",
    "highGain",
    "midGain",
    "lowGain",
    "lowFrequency",
    "midFrequency",
    "highPass",
    "phase",
    "output",
    "highFrequency",
    "midRange",
    "midQ",
    "lowPass",
];

impl Knobs {
    pub(crate) fn new(params: &[Param]) -> Self {
        let mut values = [0.0f32; 17];
        for (key, _, _, def, _) in params {
            if let Some(i) = KEYS.iter().position(|k| k == key) {
                values[i] = *def as f32;
            }
        }
        Self { values }
    }

    fn settings(&self) -> NeveSettings {
        let k = &self.values;
        let index = |v: f32| v.round().max(0.0) as usize;
        NeveSettings {
            line: k[0] >= 0.5,
            mic_gain: index(k[1]),
            line_gain: index(k[2]),
            impedance_1200: k[3] >= 0.5,
            eq_in: k[4] >= 0.5,
            high: f64::from(k[5]),
            mid: f64::from(k[6]),
            low: f64::from(k[7]),
            low_frequency: index(k[8]),
            mid_frequency: index(k[9]),
            high_pass: index(k[10]),
            phase: k[11] >= 0.5,
            output: f64::from(k[12]),
            high_frequency: index(k[13]),
            mid_range_12: k[14] >= 0.5,
            mid_high_q: k[15] >= 0.5,
            low_pass: index(k[16]),
        }
    }
}

pub(crate) struct NeveProcessor {
    params: &'static [Param],
    units: Vec<Neve>,
    channels: usize,
    knobs: Knobs,
    unit: Option<u64>,
    low_latency: bool,
    /// The units of the other mode that were running when this one took over, and the frames of the fade done: they
    /// fade out while the new ones fade in (the two modes' states cannot be exchanged)
    fading: Option<(Vec<Neve>, usize)>,
    fade_length: usize,
}

impl std::fmt::Debug for NeveProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NeveProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl NeveProcessor {
    fn apply(&mut self) {
        let s = self.knobs.settings();
        for unit in &mut self.units {
            unit.set(&s);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let Some((key, min, max, ..)) = self.params.get(index as usize)
                    && let Some(slot) = KEYS.iter().position(|k| k == key)
                {
                    self.knobs.values[slot] = value.clamp(*min as f32, *max as f32);
                }
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Neve::reset),
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let mut channel = 0;
        let fade_length = self.fade_length;
        for (k, unit) in self.units.iter_mut().enumerate() {
            let width = unit.channels();
            for i in at..at + n {
                let mut frame = [0.0f32; 2];
                for (c, x) in frame.iter_mut().enumerate().take(width) {
                    *x = cx.buffers.in_out(channel + c)[i];
                }
                if let Some((old, done)) = self.fading.as_mut() {
                    let mut kept = frame;
                    old[k].process(&mut kept[..width]);
                    unit.process(&mut frame[..width]);
                    let w = ((*done + i - at) as f32 / fade_length as f32).min(1.0);
                    for (x, o) in frame.iter_mut().zip(kept).take(width) {
                        *x = *x * w + o * (1.0 - w);
                    }
                } else {
                    unit.process(&mut frame[..width]);
                }
                for (c, x) in frame.iter().enumerate().take(width) {
                    cx.buffers.in_out(channel + c)[i] = *x;
                }
            }
            channel += width;
        }
        if let Some((_, done)) = self.fading.as_mut() {
            *done += n;
            if *done >= fade_length {
                self.fading = None;
            }
        }
    }
}

impl Processor for NeveProcessor {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events = cx.events;
        let mut e = 0;
        let mut at = 0;
        while at < frames {
            while e < events.len() && (events[e].offset as usize) <= at {
                self.event(events[e].kind);
                e += 1;
            }
            self.apply();
            let mut end = (at + GRID).min(frames);
            if e < events.len() {
                end = end.min(events[e].offset as usize).max(at + 1);
            }
            self.run(cx, at, end - at);
            at = end;
        }
        for ev in &events[e..] {
            self.event(ev.kind);
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Neve::reset);
        self.fading = None;
    }

    /// The oversampling converters' delay and the chain's, as an impulse shows it (the peak of the response): 6 frames
    /// at 4 times, 5 at 2 times
    fn latency(&self) -> u32 {
        if self.low_latency { LATENCY_LOW } else { LATENCY }
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels
            || old.unit != self.unit
            || old.units.first().map(Neve::model) != self.units.first().map(Neve::model)
        {
            return Adopted::No;
        }
        if old.low_latency != self.low_latency {
            // the other mode's units keep running for the length of a short fade, the new ones start at rest
            let mut units = std::mem::take(&mut old.units);
            let s = self.knobs.settings();
            units.iter_mut().for_each(|u| u.set(&s));
            self.fading = Some((units, 0));
            self.apply();
            return Adopted::Yes;
        }
        std::mem::swap(&mut self.units, &mut old.units);
        self.apply();
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Builds a model's processor from its state
pub(crate) fn build_model(
    model: Model,
    params: &'static [Param],
    state: &Value,
    cx: &BuildContext<'_>,
) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = Knobs::new(params);
    for (key, ..) in params {
        if let Some(slot) = KEYS.iter().position(|k| k == key) {
            knobs.values[slot] = view.param_f32(key)?;
        }
    }
    let low_latency = view.choice("lowLatency", |k| LOW_LATENCY.iter().position(|c| *c == k))? == 1;
    let unit = if view.boolean("reference")? { None } else { Some(view.int("unit")? as u64) };
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    let mut index = 0u64;
    while left > 0 {
        let width = left.min(2);
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(Neve::with_low_latency(model, rate, seed, width, low_latency));
        left -= width;
        index += 1;
    }
    let fade_length = ((FADE_SECONDS * rate) as usize).max(1);
    let mut p = NeveProcessor { params, units, channels, knobs, unit, low_latency, fading: None, fade_length };
    p.apply();
    Ok(Box::new(p))
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    build_model(Model::N1073, &PARAMS, state, cx)
}
