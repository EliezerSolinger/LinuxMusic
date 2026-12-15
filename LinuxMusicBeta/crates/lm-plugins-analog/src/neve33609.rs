//! Neve 33609/J Limiter/Compressor (`lm_dsp::analog::neve33609`): the front panel of both channels (COMPRESS
//! THRESHOLD, RATIO, RECOVERY, GAIN, IN; LIMIT THRESHOLD, RECOVERY, ATTACK, IN), STEREO (the control lines tied) and
//! BY-PASS.
//!
//! State, version 2 (version 1 without `lowLatency`): the field `lowLatency` (choice, off) trades a little of the
//! circuit's fidelity for less CPU (tables and roots where the circuit has exponentials; the latency is 0 either way).
//!
//! Parameters: per channel (the second channel's keys end in `2`): `c_threshold` (0 to 15: -20 to +10 dBu in
//! steps of 2; 10 is 0 dBu), `c_ratio` (0 to 4: 1.5, 2, 3, 4, 6; 1), `c_recovery` (0 to 5: 100, 400, 800, 1500 ms,
//! AUTO 1, AUTO 2; 1), `c_gain` (0 to 20 dB; 0), `c_in` (on), `l_threshold` (0 to 11: +4 to +15 dBu; 4 is +8),
//! `l_recovery` (0 to 5: 50, 100, 200, 800 ms, AUTO 1, AUTO 2; 1), `l_attack` (0 slow, 1 fast; 0), `l_in` (off); `stereo`
//! (on), `bypass` (off); fields `unit` (the instance's unit, drawn when it is inserted) and `reference` (the reference
//! unit instead, every part at its value; off).
//!
//! A mono channel is one channel (the first channel's controls); a stereo one the pair, the second channel's controls
//! on the right; more channels, pairs and a last unit. The unit has no pad: unity gain with GAIN at 0.
//!
//! The window's live frame, for each of two channels: the gain reduction its meter reads (dB) and its output's mean
//! square since the last frame, four little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::neve33609::{ChannelSettings, Neve33609, Neve33609Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "neve33609";

/// One channel's parameters: key suffix-less name, min, max, default, scale
const CHANNEL: [(&str, f64, f64, f64, Scale); 9] = [
    ("c_threshold", 0.0, 15.0, 10.0, Scale::Stepped),
    ("c_ratio", 0.0, 4.0, 1.0, Scale::Stepped),
    ("c_recovery", 0.0, 5.0, 1.0, Scale::Stepped),
    ("c_gain", 0.0, 20.0, 0.0, Scale::Linear),
    ("c_in", 0.0, 1.0, 1.0, Scale::Stepped),
    ("l_threshold", 0.0, 11.0, 4.0, Scale::Stepped),
    ("l_recovery", 0.0, 5.0, 1.0, Scale::Stepped),
    ("l_attack", 0.0, 1.0, 0.0, Scale::Stepped),
    ("l_in", 0.0, 1.0, 0.0, Scale::Stepped),
];
const PER_CHANNEL: usize = 9;
const COUNT: usize = 2 * PER_CHANNEL + 2;
const STEREO: usize = 2 * PER_CHANNEL;
const BYPASS: usize = 2 * PER_CHANNEL + 1;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.neve33609.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// Every parameter's key
const KEYS: [&str; COUNT] = [
    "c_threshold", "c_ratio", "c_recovery", "c_gain", "c_in", "l_threshold", "l_recovery", "l_attack", "l_in",
    "c_threshold2", "c_ratio2", "c_recovery2", "c_gain2", "c_in2", "l_threshold2", "l_recovery2", "l_attack2", "l_in2",
    "stereo", "bypass",
];

/// Every parameter's (key, min, max, default, scale)
fn params() -> Vec<(&'static str, f64, f64, f64, Scale)> {
    let mut v = Vec::with_capacity(COUNT);
    for (i, key) in KEYS.iter().enumerate() {
        let (min, max, def, scale) = match i {
            STEREO => (0.0, 1.0, 1.0, Scale::Stepped),
            BYPASS => (0.0, 1.0, 0.0, Scale::Stepped),
            _ => {
                let (_, min, max, def, scale) = CHANNEL[i % PER_CHANNEL];
                (min, max, def, scale)
            }
        };
        v.push((*key, min, max, def, scale));
    }
    v
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:neve33609", 2).upgrade(1, upgrade_1);
    for (key, min, max, def, scale) in params() {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![
        s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn())
            .field(FieldSpec::bool("reference", false))
            .field(FieldSpec::choice("lowLatency", LOW_LATENCY, "off")),
    ]
}

/// The choices of the `lowLatency` field
const LOW_LATENCY: &[&str] = &["off", "on"];

/// Version 1 had no low latency switch: it is off
fn upgrade_1(state: Value) -> Result<Value> {
    Ok(state.with("lowLatency", Value::text("off")))
}

struct Neve33609Processor {
    units: Vec<Neve33609>,
    channels: usize,
    knobs: [f32; COUNT],
    ranges: Vec<(f32, f32)>,
    squares: [f64; 2],
    count: usize,
    unit: Option<u64>,
    low_latency: bool,
}

impl std::fmt::Debug for Neve33609Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Neve33609Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

fn channel(k: &[f32]) -> ChannelSettings {
    let i = |v: f32, max: i64| (v.round() as i64).clamp(0, max) as usize;
    ChannelSettings {
        compress_threshold_dbu: -20.0 + 2.0 * i(k[0], 15) as f64,
        ratio: i(k[1], 4),
        compress_recovery: i(k[2], 5),
        makeup_db: f64::from(k[3]),
        compress_in: k[4] >= 0.5,
        limit_threshold_dbu: 4.0 + i(k[5], 11) as f64,
        limit_recovery: i(k[6], 5),
        limit_fast: k[7] >= 0.5,
        limit_in: k[8] >= 0.5,
    }
}

/// The settings the knobs make
fn settings(k: &[f32; COUNT]) -> Neve33609Settings {
    Neve33609Settings {
        a: channel(&k[..PER_CHANNEL]),
        b: channel(&k[PER_CHANNEL..2 * PER_CHANNEL]),
        stereo: k[STEREO] >= 0.5,
        bypass: k[BYPASS] >= 0.5,
    }
}

impl Neve33609Processor {
    fn apply(&mut self) {
        let s = settings(&self.knobs);
        for unit in &mut self.units {
            unit.set(&s);
            unit.set_low_latency(self.low_latency);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let (Some(k), Some((min, max))) = (self.knobs.get_mut(index as usize), self.ranges.get(index as usize)) {
                    *k = value.clamp(*min, *max);
                }
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Neve33609::reset),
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
                    if channel + c < 2 {
                        self.squares[channel + c] += f64::from(*x) * f64::from(*x);
                    }
                }
            }
            channel += width;
        }
        self.count += n;
    }
}

impl Processor for Neve33609Processor {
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
            let count = self.count.max(1) as f64;
            let first = &self.units[0];
            let reductions = [first.reduction(0), first.reduction(first.channels() - 1)];
            let squares = [self.squares[0] / count, self.squares[if self.channels > 1 { 1 } else { 0 }] / count];
            let values = [reductions[0] as f32, reductions[1] as f32, squares[0] as f32, squares[1] as f32];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
            self.squares = [0.0; 2];
            self.count = 0;
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Neve33609::reset);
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
    let list = params();
    let mut knobs = [0.0f32; COUNT];
    for (k, (key, ..)) in knobs.iter_mut().zip(&list) {
        *k = view.param_f32(key)?;
    }
    let ranges = list.iter().map(|p| (p.1 as f32, p.2 as f32)).collect();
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
        units.push(Neve33609::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Neve33609Processor { units, channels, knobs, ranges, squares: [0.0; 2], count: 0, unit, low_latency };
    p.apply();
    Ok(Box::new(p))
}
