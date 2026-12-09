//! Electro-Harmonix Deluxe Memory Man (`lm_dsp::analog::memoryman`): LEVEL, BLEND, FEEDBACK, DELAY, CHORUS-VIBRATO,
//! the CHORUS-VIBRATO switch and the footswitch.
//!
//! State, version 1: `level` (0–1; 0.33: unity, Tourbus's calibration point), `blend` (0.5), `feedback` (0.3), `delay` (0.4), `depth` (0) (0–1 each),
//! `vibrato` (switch: on vibrato, off chorus; off), `engaged` (the footswitch; on).
//!
//! The pedal is mono: each channel of the insert its own, the same controls.
//!
//! The window's live frame: OVERLOAD (1 lit), one little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::memoryman::{MemoryMan, MemoryManSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "memoryman";

const PARAMS: [(&str, f64, f64, f64, Scale); 7] = [
    ("level", 0.0, 1.0, 0.33, Scale::Linear),
    ("blend", 0.0, 1.0, 0.5, Scale::Linear),
    ("feedback", 0.0, 1.0, 0.3, Scale::Linear),
    ("delay", 0.0, 1.0, 0.4, Scale::Linear),
    ("depth", 0.0, 1.0, 0.0, Scale::Linear),
    ("vibrato", 0.0, 1.0, 0.0, Scale::Stepped),
    ("engaged", 0.0, 1.0, 1.0, Scale::Stepped),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.memoryman.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 4 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:memoryman", 1);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s]
}

fn settings(k: &[f32; 7]) -> MemoryManSettings {
    MemoryManSettings {
        level: f64::from(k[0]),
        blend: f64::from(k[1]),
        feedback: f64::from(k[2]),
        delay: f64::from(k[3]),
        depth: f64::from(k[4]),
        vibrato: k[5] >= 0.5,
        engaged: k[6] >= 0.5,
    }
}

struct MemoryManProcessor {
    units: Vec<MemoryMan>,
    knobs: [f32; 7],
}

impl std::fmt::Debug for MemoryManProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryManProcessor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl MemoryManProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(MemoryMan::reset),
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

impl Processor for MemoryManProcessor {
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
        let over = self.units[0].take_overload();
        for unit in self.units.iter_mut().skip(1) {
            unit.take_overload();
        }
        if let Some(writer) = cx.display.as_mut() {
            let values = [if over { 1.0f32 } else { 0.0 }];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(MemoryMan::reset);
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
    let mut knobs = [0.0f32; 7];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..usize::from(cx.channels).max(1)).map(|_| MemoryMan::new(rate)).collect();
    let mut p = MemoryManProcessor { units, knobs };
    p.apply();
    Ok(Box::new(p))
}
