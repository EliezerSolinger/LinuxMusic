//! Pultec HLF-3C program filter (`lm_dsp::analog::pultec_hlf3c`): LOW CUT and HIGH CUT.
//!
//! State, version 1: `lowCut` (0–10: OFF, 50, 80, 100, 150, 250, 500, 750, 1000, 1500, 2000 cps; 0), `highCut` (0–10:
//! 15, 12, 10, 8, 6, 5, 4, 3, 2, 1.5 kcs, OFF; 10); fields `unit` (the instance's unit, drawn when it is inserted) and
//! `reference` (the reference unit instead; off).
//!
//! A mono channel is one HLF-3C; a stereo one a matched pair; more channels, pairs and a last unit.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::pultec_hlf3c::{Hlf3c, Hlf3cSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "pultec-hlf3c";

/// The parameters: key, min, max, default, scale
const PARAMS: [(&str, f64, f64, f64, Scale); 2] =
    [("lowCut", 0.0, 10.0, 0.0, Scale::Stepped), ("highCut", 0.0, 10.0, 10.0, Scale::Stepped)];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.pultec-hlf3c.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:pultec-hlf3c", 1);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

fn settings(k: &[f32; 2]) -> Hlf3cSettings {
    let index = |v: f32| v.round().max(0.0) as usize;
    Hlf3cSettings { low_cut: index(k[0]), high_cut: index(k[1]) }
}

struct Hlf3cProcessor {
    units: Vec<Hlf3c>,
    channels: usize,
    knobs: [f32; 2],
    unit: Option<u64>,
}

impl std::fmt::Debug for Hlf3cProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hlf3cProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Hlf3cProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Hlf3c::reset),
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

impl Processor for Hlf3cProcessor {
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
        self.units.iter_mut().for_each(Hlf3c::reset);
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
    let mut knobs = [0.0f32; 2];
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
        units.push(Hlf3c::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Hlf3cProcessor { units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}
