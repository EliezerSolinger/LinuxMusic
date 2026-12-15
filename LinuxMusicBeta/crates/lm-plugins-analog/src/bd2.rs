//! Boss BD-2 Blues Driver (`lm_dsp::analog::bd2`): GAIN, TONE, LEVEL and the footswitch.
//!
//! State, version 2: `gain`, `tone`, `level` (0–1 each as the knobs turn; 0.5), `engaged` (the footswitch; on), and
//! `lowLatency` ("off"; "on" plays the fitted model, [`lm_dsp::analog::bd2::Bd2::with_low_latency`]: about half the
//! cost, a little off the circuit at high GAIN with a strong signal). The delay reported is the half-band filters'
//! (4 frames) in both modes.
//!
//! The pedal is mono: each channel of the insert its own, the same controls. A sample of 1 is a volt at the input and at
//! the output (an instrument's signal).

use std::any::Any;

use lm_base::Result;
use crate::lowlat::{self, Fade};
use lm_dsp::analog::bd2::{Bd2, Bd2Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "bd2";

const PARAMS: [(&str, f64, f64, f64, Scale); 4] = [
    ("gain", 0.0, 1.0, 0.5, Scale::Linear),
    ("tone", 0.0, 1.0, 0.5, Scale::Linear),
    ("level", 0.0, 1.0, 0.5, Scale::Linear),
    ("engaged", 0.0, 1.0, 1.0, Scale::Stepped),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bd2.name",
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
    let mut s = NodeSchema::new("plugin:bd2", 2).upgrade(1, lowlat::upgrade);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(lowlat::field())]
}

fn settings(k: &[f32; 4]) -> Bd2Settings {
    Bd2Settings { gain: f64::from(k[0]), tone: f64::from(k[1]), level: f64::from(k[2]), engaged: k[3] >= 0.5 }
}

struct Bd2Processor {
    units: Vec<Bd2>,
    knobs: [f32; 4],
    low_latency: bool,
    /// The units of the processor this one took over from in the other mode, fading out
    old: Vec<Bd2>,
    fade: Fade,
}

impl std::fmt::Debug for Bd2Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bd2Processor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl Bd2Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Bd2::reset),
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

impl Processor for Bd2Processor {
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

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, Bd2::latency)
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Bd2::reset);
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
    let units = (0..usize::from(cx.channels).max(1)).map(|_| Bd2::with_low_latency(rate, low_latency)).collect();
    let fade = Fade::new(cx.spec.max_block, cx.spec.sample_rate);
    let mut p = Bd2Processor { units, knobs, low_latency, old: Vec::new(), fade };
    p.apply();
    Ok(Box::new(p))
}
