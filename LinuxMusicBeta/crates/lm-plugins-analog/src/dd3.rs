//! Boss DD-3 Digital Delay (`lm_dsp::analog::dd3`): E.LEVEL, F.BACK, D.TIME and the footswitch.
//!
//! State, version 2 (version 1 without `lowLatency`; "off" by default, "on" runs the unit at the host's rate:
//! `with_low_latency`): `e_level` (0–1; 0.5), `f_back` (0–1; 0.3), `d_time` (ms, 50–800; 300), `engaged` (the footswitch; on).
//! The dry signal is always whole; E.LEVEL is how much of the delayed signal is added.
//!
//! The pedal is mono: each channel of the insert its own, the same controls. A sample of 1 is a volt at the input and at
//! the output (an instrument's signal).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::dd3::{Dd3, Dd3Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use crate::lowlat::{self, Fade};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "dd3";

const PARAMS: [(&str, f64, f64, f64, Scale); 4] = [
    ("e_level", 0.0, 1.0, 0.5, Scale::Linear),
    ("f_back", 0.0, 1.0, 0.3, Scale::Linear),
    ("d_time", 50.0, 800.0, 300.0, Scale::Log),
    ("engaged", 0.0, 1.0, 1.0, Scale::Stepped),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dd3.name",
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
    let mut s = NodeSchema::new("plugin:dd3", 2).upgrade(1, lowlat::upgrade);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(lowlat::field())]
}

fn settings(k: &[f32; 4]) -> Dd3Settings {
    Dd3Settings { e_level: f64::from(k[0]), f_back: f64::from(k[1]), d_time: f64::from(k[2]), engaged: k[3] >= 0.5 }
}

struct Dd3Processor {
    units: Vec<Dd3>,
    knobs: [f32; 4],
    low_latency: bool,
    /// The units of the processor this one took over from in the other mode, fading out
    old: Vec<Dd3>,
    fade: Fade,
}

impl std::fmt::Debug for Dd3Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dd3Processor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl Dd3Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Dd3::reset),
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

impl Processor for Dd3Processor {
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
        self.units.iter_mut().for_each(Dd3::reset);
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
    let mut knobs = [0.0f32; 4];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let rate = f64::from(cx.spec.sample_rate);
    let low_latency = lowlat::read(&view)?;
    let units = (0..usize::from(cx.channels).max(1)).map(|_| Dd3::with_low_latency(rate, low_latency)).collect();
    let fade = Fade::new(cx.spec.max_block, cx.spec.sample_rate);
    let mut p = Dd3Processor { units, knobs, low_latency, old: Vec::new(), fade };
    p.apply();
    Ok(Box::new(p))
}
