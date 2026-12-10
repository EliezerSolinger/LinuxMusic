//! MXR Phase 90 (`lm_dsp::analog::phase90`, the script logo version): SPEED and the footswitch.
//!
//! State, version 1: `speed` (0–1 as the knob turns; 0.5), `engaged` (the footswitch; on).
//!
//! The pedal is mono: each channel of the insert its own (its own LFO), the same controls. A sample of 1 is a volt at the input and at
//! the output (an instrument's signal).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::phase90::{Phase90, Phase90Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "phase90";

const PARAMS: [(&str, f64, f64, f64, Scale); 2] = [
    ("speed", 0.0, 1.0, 0.5, Scale::Linear),
    ("engaged", 0.0, 1.0, 1.0, Scale::Stepped),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.phase90.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:phase90", 1);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s]
}

fn settings(k: &[f32; 2]) -> Phase90Settings {
    Phase90Settings { speed: f64::from(k[0]), engaged: k[1] >= 0.5 }
}

struct Phase90Processor {
    units: Vec<Phase90>,
    knobs: [f32; 2],
}

impl std::fmt::Debug for Phase90Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Phase90Processor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl Phase90Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Phase90::reset),
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        for (c, unit) in self.units.iter_mut().enumerate() {
            for x in &mut cx.buffers.in_out(c)[at..at + n] {
                unit.process(x);
            }
        }
    }
}

impl Processor for Phase90Processor {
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
        self.units.iter_mut().for_each(Phase90::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.units.len() != self.units.len() {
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
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..usize::from(cx.channels).max(1)).map(|_| Phase90::new(rate)).collect();
    let mut p = Phase90Processor { units, knobs };
    p.apply();
    Ok(Box::new(p))
}
