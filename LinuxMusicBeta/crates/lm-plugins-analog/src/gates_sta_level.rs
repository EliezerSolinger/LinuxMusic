//! Gates Sta-Level leveling amplifier (`lm_dsp::analog::gates_sta_level`): the INPUT and OUTPUT pots, and, as inside the
//! chassis, the RATIO (the delay's resistor R29), the RECOVERY (R24), the dual time constant (C11 R25 in or out) and
//! the 6AL5 (leveling) in its socket or pulled.
//!
//! State, version 1: `input` (0-100, 40), `output` (0-100, 50), `ratio` (0-1, the factory's 27 k at 0.594), `recovery`
//! (0-1, the factory's 3.3 M at 0.5), `dual` (switch, on), `leveling` (switch, on: off pulls the 6AL5, the amplifier
//! linear); fields `unit` (drawn when inserted), `reference` (the reference unit instead; off), `lowLatency`.
//!
//! One amplifier per channel (the unit is mono: two channels are two independent amplifiers, unlinked).
//!
//! The window's live frame, for each of two channels: the gain reduction its meter reads (dB) and its output's mean
//! square since the last frame (the VU's drive), four little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::gates_sta_level::{GatesStaLevel, GatesStaLevelSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use crate::lowlat;
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "gates-sta-level";

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 6] = [
    ("input", 0.0, 100.0, 40.0, Scale::Linear, ""),
    ("output", 0.0, 100.0, 50.0, Scale::Linear, ""),
    ("ratio", 0.0, 1.0, lm_dsp::analog::gates_sta_level::RATIO_FACTORY, Scale::Linear, ""),
    ("recovery", 0.0, 1.0, lm_dsp::analog::gates_sta_level::RECOVERY_FACTORY, Scale::Linear, ""),
    ("dual", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("leveling", 0.0, 1.0, 1.0, Scale::Stepped, ""),
];
const INPUT: usize = 0;
const OUTPUT: usize = 1;
const RATIO: usize = 2;
const RECOVERY: usize = 3;
const DUAL: usize = 4;
const LEVELING: usize = 5;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.gates-sta-level.name",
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

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:gates-sta-level", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false)).field(lowlat::field())]
}

struct GatesProcessor {
    units: Vec<GatesStaLevel>,
    channels: usize,
    knobs: [f32; 6],
    squares: [f64; 2],
    count: usize,
    unit: Option<u64>,
    low_latency: bool,
    old: Vec<GatesStaLevel>,
    fade_left: usize,
    fade_total: usize,
}

impl std::fmt::Debug for GatesProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatesProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl GatesProcessor {
    fn settings(&self) -> GatesStaLevelSettings {
        let k = &self.knobs;
        GatesStaLevelSettings {
            input: f64::from(k[INPUT]) / 100.0,
            output: f64::from(k[OUTPUT]) / 100.0,
            ratio: f64::from(k[RATIO]),
            recovery: f64::from(k[RECOVERY]),
            dual: k[DUAL] >= 0.5,
            leveling: k[LEVELING] >= 0.5,
        }
    }

    fn apply(&mut self) {
        let s = self.settings();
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(GatesStaLevel::reset),
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let mut channel = 0;
        let paired = self.old.len() == self.units.len();
        for (unit_index, unit) in self.units.iter_mut().enumerate() {
            let width = unit.channels();
            for i in at..at + n {
                let mut frame = [0.0f32; 2];
                for (c, x) in frame.iter_mut().enumerate().take(width) {
                    *x = cx.buffers.in_out(channel + c)[i];
                }
                if self.fade_left > 0 && paired {
                    let mut old = frame;
                    self.old[unit_index].process(&mut old[..width]);
                    unit.process(&mut frame[..width]);
                    let new = 1.0 - self.fade_left as f32 / self.fade_total as f32;
                    for (x, o) in frame.iter_mut().zip(old).take(width) {
                        *x = o + (*x - o) * new;
                    }
                    if channel + width >= self.channels {
                        self.fade_left -= 1;
                    }
                } else {
                    unit.process(&mut frame[..width]);
                }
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

impl Processor for GatesProcessor {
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
            let last = first.channels() - 1;
            let squares = [self.squares[0] / count, self.squares[usize::from(self.channels > 1)] / count];
            let values = [first.reduction(0) as f32, first.reduction(last) as f32, squares[0] as f32, squares[1] as f32];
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

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, GatesStaLevel::latency)
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(GatesStaLevel::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit {
            return Adopted::No;
        }
        if old.low_latency == self.low_latency {
            std::mem::swap(&mut self.units, &mut old.units);
        } else {
            std::mem::swap(&mut self.old, &mut old.units);
            self.fade_left = self.fade_total;
        }
        self.apply();
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; 6];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let unit = if view.boolean("reference")? { None } else { Some(view.int("unit")? as u64) };
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let low_latency = lowlat::read(&view)?;
    let mut units = Vec::new();
    let mut left = channels;
    let mut index = 0u64;
    while left > 0 {
        let width = left.min(2);
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(GatesStaLevel::with_low_latency(rate, seed, width, low_latency));
        left -= width;
        index += 1;
    }
    let mut p = GatesProcessor {
        units,
        channels,
        knobs,
        squares: [0.0; 2],
        count: 0,
        unit,
        low_latency,
        old: Vec::new(),
        fade_left: 0,
        fade_total: ((lowlat::FADE_SECONDS * rate) as usize).max(1),
    };
    p.apply();
    Ok(Box::new(p))
}
