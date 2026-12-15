//! Fender Reverb, the 6G15 (`lm_dsp::analog::fender6g15`): DWELL, MIXER and TONE.
//!
//! State, version 2 (version 1 without `lowLatency`; "off" by default, "on" runs the unit at the host's rate:
//! `with_low_latency`): `dwell`, `mixer`, `tone` (0–1, the dials' 1 to 10; 0.5 each).
//!
//! The unit is mono: each channel of the insert its own, the same controls.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::fender6g15::{F6g15, F6g15Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use crate::lowlat::{self, Fade};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "fender6g15";

const PARAMS: [(&str, f64, f64, f64, Scale); 3] = [
    ("dwell", 0.0, 1.0, 0.5, Scale::Linear),
    ("mixer", 0.0, 1.0, 0.5, Scale::Linear),
    ("tone", 0.0, 1.0, 0.5, Scale::Linear),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.fender6g15.name",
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
    let mut s = NodeSchema::new("plugin:fender6g15", 2).upgrade(1, lowlat::upgrade);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(lowlat::field())]
}

fn settings(k: &[f32; 3]) -> F6g15Settings {
    F6g15Settings { dwell: f64::from(k[0]), mixer: f64::from(k[1]), tone: f64::from(k[2]) }
}

struct F6g15Processor {
    units: Vec<F6g15>,
    knobs: [f32; 3],
    low_latency: bool,
    /// The units of the processor this one took over from in the other mode, fading out
    old: Vec<F6g15>,
    fade: Fade,
}

impl std::fmt::Debug for F6g15Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("F6g15Processor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl F6g15Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(F6g15::reset),
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let fading = self.fade.active() && self.old.len() == self.units.len();
        for (c, unit) in self.units.iter_mut().enumerate() {
            let buffer = &mut cx.buffers.in_out(c)[at..at + n];
            if fading {
                let old = self.fade.scratch(buffer);
                for x in old {
                    self.old[c].process(x);
                }
            }
            for x in &mut *buffer {
                unit.process(x);
            }
            if fading {
                self.fade.mix(buffer);
            }
        }
        if fading {
            self.fade.advance(n);
        }
    }
}

impl Processor for F6g15Processor {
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
        self.units.iter_mut().for_each(F6g15::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.units.len() != self.units.len() {
            return Adopted::No;
        }
        if old.low_latency == self.low_latency {
            std::mem::swap(&mut self.units, &mut old.units);
        } else {
            // the modes' units differ in structure: the old ones fade out under the new ones
            std::mem::swap(&mut self.old, &mut old.units);
            self.fade.start();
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
    let mut knobs = [0.0f32; 3];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let rate = f64::from(cx.spec.sample_rate);
    let low_latency = lowlat::read(&view)?;
    let units = (0..usize::from(cx.channels).max(1)).map(|_| F6g15::with_low_latency(rate, low_latency)).collect();
    let fade = Fade::new(cx.spec.max_block, cx.spec.sample_rate);
    let mut p = F6g15Processor { units, knobs, low_latency, old: Vec::new(), fade };
    p.apply();
    Ok(Box::new(p))
}
