//! API 2500 stereo bus compressor (`lm_dsp::analog::api2500`), with the 2500+'s BLEND/MIX and output transformer:
//! THRESH, RATIO, ATTACK, RELEASE (and its variable), KNEE, THRUST, TYPE, L/R LINK and SHAPE, MAKE-UP GAIN (auto or
//! manual), BLEND and MIX, IN, BYP, the transformer, and the meters' source.
//!
//! State, version 1: `threshold` (-20–+20 dBu; 0), `ratio` (the switch, 0–6: 1.5:1, 2:1, 3:1, 4:1, 6:1, 10:1, infinity:1;
//! 3), `attack` (0–6: 30 us, 100 us, 300 us, 1, 3, 10, 30 ms; 3), `release` (0–6: 50, 100, 200, 500 ms, 1, 2 s, VARIABLE;
//! 3), `releaseVar` (the variable release, 0–1: 50 ms to 3 s; 0.5), `knee` (0 HARD, 1 MED, 2 SOFT; 1), `thrust` (0 NORM,
//! 1 MED, 2 LOUD; 0), `type` (0 NEW feed forward, 1 OLD feed back, 2 COMBO; 0), `link` (0 IND, 1–6: 50 to 100 %; 1),
//! `linkShape` (0 FAST, 1 SLOW, 2 BOTH; 1), `manualGain` (switch: MANUAL make-up, off is AUTO; off), `gain` (0–24 dB;
//! 0), `blend` (0 off, 1 crossfade, 2 parallel; 0), `mix` (0–1; 0.5), `in` (compression in; on), `bypass` (relay bypass;
//! off), `transformer` (the output transformer; on), `meter` (0 GR, 1 OUT, 2 IN; 0); fields `unit` (the instance's
//! unit, drawn when it is inserted) and `reference` (the reference unit instead; off).
//!
//! A mono channel is one compressor; a stereo one the pair (L/R LINK between them); more channels, pairs and a last
//! single. The external SIDE CHAIN input (only with TYPE NEW) is not a port of this plugin.
//!
//! The window's live frame, for each of two channels: the gain reduction (dB), the input's and the output's level (dBu,
//! rms) and the threshold LED (1 over): eight little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::api2500::{Api2500, Api2500Settings, Blend, INFINITY_RATIO, Knee, LinkShape, Thrust, Topology};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "api2500";

/// The RATIO switch's marks
pub const RATIO_MARKS: [(&str, f64); 7] = [
    ("1.5:1", 1.5),
    ("2:1", 2.0),
    ("3:1", 3.0),
    ("4:1", 4.0),
    ("6:1", 6.0),
    ("10:1", 10.0),
    ("\u{221e}:1", INFINITY_RATIO),
];
/// The ATTACK switch's marks (seconds)
pub const ATTACK_MARKS: [f64; 7] = [0.00003, 0.0001, 0.0003, 0.001, 0.003, 0.01, 0.03];
/// The RELEASE switch's marks (seconds); the seventh is VARIABLE
pub const RELEASE_MARKS: [f64; 6] = [0.05, 0.1, 0.2, 0.5, 1.0, 2.0];
/// The variable release's ends (seconds)
pub const RELEASE_VARIABLE: (f64, f64) = (0.05, 3.0);
/// L/R LINK's positions (the fraction linked)
pub const LINK_MARKS: [f64; 7] = [0.0, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 18] = [
    ("threshold", -20.0, 20.0, 0.0, Scale::Linear, "dBu"),
    ("ratio", 0.0, 6.0, 3.0, Scale::Stepped, ""),
    ("attack", 0.0, 6.0, 3.0, Scale::Stepped, ""),
    ("release", 0.0, 6.0, 3.0, Scale::Stepped, ""),
    ("releaseVar", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("knee", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("thrust", 0.0, 2.0, 0.0, Scale::Stepped, ""),
    ("type", 0.0, 2.0, 0.0, Scale::Stepped, ""),
    ("link", 0.0, 6.0, 1.0, Scale::Stepped, ""),
    ("linkShape", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("manualGain", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("gain", 0.0, 24.0, 0.0, Scale::Linear, "dB"),
    ("blend", 0.0, 2.0, 0.0, Scale::Stepped, ""),
    ("mix", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("in", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("bypass", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("transformer", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("meter", 0.0, 2.0, 0.0, Scale::Stepped, ""),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.api2500.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:api2500", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

fn index(x: f32, len: usize) -> usize {
    (x.round().max(0.0) as usize).min(len - 1)
}

/// The release a position of the switch (and the variable) means
pub fn release_seconds(position: f64, variable: f64) -> f64 {
    let i = (position.round().max(0.0) as usize).min(RELEASE_MARKS.len());
    if i < RELEASE_MARKS.len() {
        RELEASE_MARKS[i]
    } else {
        RELEASE_VARIABLE.0 * (RELEASE_VARIABLE.1 / RELEASE_VARIABLE.0).powf(variable.clamp(0.0, 1.0))
    }
}

fn settings(k: &[f32; 18]) -> Api2500Settings {
    Api2500Settings {
        threshold_dbu: f64::from(k[0]),
        ratio: RATIO_MARKS[index(k[1], RATIO_MARKS.len())].1,
        attack: ATTACK_MARKS[index(k[2], ATTACK_MARKS.len())],
        release: release_seconds(f64::from(k[3]), f64::from(k[4])),
        knee: [Knee::Hard, Knee::Med, Knee::Soft][index(k[5], 3)],
        thrust: [Thrust::Norm, Thrust::Med, Thrust::Loud][index(k[6], 3)],
        topology: [Topology::FeedForward, Topology::FeedBack, Topology::Combo][index(k[7], 3)],
        link: LINK_MARKS[index(k[8], LINK_MARKS.len())],
        link_shape: [LinkShape::Fast, LinkShape::Slow, LinkShape::Both][index(k[9], 3)],
        manual_gain: k[10] >= 0.5,
        makeup_db: f64::from(k[11]),
        blend: [Blend::Off, Blend::Crossfade, Blend::Parallel][index(k[12], 3)],
        mix: f64::from(k[13]),
        compress_in: k[14] >= 0.5,
        bypass: k[15] >= 0.5,
        transformer: k[16] >= 0.5,
    }
}

struct Api2500Processor {
    units: Vec<Api2500>,
    channels: usize,
    knobs: [f32; 18],
    /// Whose units these are: the unit's seed (`None`: the reference units)
    unit: Option<u64>,
}

impl std::fmt::Debug for Api2500Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api2500Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Api2500Processor {
    fn apply(&mut self) {
        let s = settings(&self.knobs);
        for unit in &mut self.units {
            unit.set(&s);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let Some(k) = self.knobs.get_mut(index as usize) {
                    let (min, max) = (PARAMS[index as usize].1 as f32, PARAMS[index as usize].2 as f32);
                    *k = value.clamp(min, max);
                }
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Api2500::reset),
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let mut channel = 0;
        for unit in &mut self.units {
            let width = unit.channels();
            for i in at..at + n {
                let mut frame = [0.0f32; 2];
                for (c, x) in frame.iter_mut().enumerate().take(width) {
                    *x = cx.buffers.in_out(channel + c)[i];
                }
                unit.process(&mut frame[..width]);
                for (c, x) in frame.iter().enumerate().take(width) {
                    cx.buffers.in_out(channel + c)[i] = *x;
                }
            }
            channel += width;
        }
    }
}

impl Processor for Api2500Processor {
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
        if let Some(writer) = cx.display.as_mut() {
            let first = &self.units[0];
            let mut values = [0.0f32; 8];
            for c in 0..2 {
                let ch = c.min(first.channels() - 1);
                let [input, output] = first.levels(ch);
                values[4 * c] = first.reduction(ch) as f32;
                values[4 * c + 1] = input as f32;
                values[4 * c + 2] = output as f32;
                values[4 * c + 3] = f32::from(u8::from(first.over(ch)));
            }
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Api2500::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit {
            return Adopted::No;
        }
        std::mem::swap(&mut self.units, &mut old.units);
        self.apply();
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; 18];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let unit = if view.boolean("reference")? { None } else { Some(view.int("unit")? as u64) };
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    let mut index = 0u64;
    while left > 0 {
        let width = left.min(2);
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(Api2500::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Api2500Processor { units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}
