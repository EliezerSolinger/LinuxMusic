//! Roland RE-201 Space Echo (`lm_dsp::analog::re201`): MODE SELECTOR, REPEAT RATE, INTENSITY, ECHO and REVERB
//! VOLUME, BASS, TREBLE and INSTRUMENT VOLUME.
//!
//! State, version 2 (version 1 without `lowLatency`; "off" by default, "on" runs the unit at the host's rate:
//! `with_low_latency`): `mode` (0–11: the dial's 1 to 12; 3), `repeatRate`, `intensity`, `echo`, `reverb` (0–1, the dials'
//! 0 to 10; 0.5, 0.3, 0.6, 0.4), `bass`, `treble` (0–1; 0.5 flat), `volume` (INSTRUMENT VOLUME, 0–1: -20 to +20 dB;
//! 0.5).
//!
//! The unit is mono: each channel of the insert its own Space Echo, the same controls.
//!
//! The window's live frame: the input's level (dBu: the VU) and PEAK LEVEL (1 lit): two little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::re201::{Re201, Re201Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use crate::lowlat::{self, Fade};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "re201";

const PARAMS: [(&str, f64, f64, f64, Scale); 8] = [
    ("mode", 0.0, 11.0, 3.0, Scale::Stepped),
    ("repeatRate", 0.0, 1.0, 0.5, Scale::Linear),
    ("intensity", 0.0, 1.0, 0.3, Scale::Linear),
    ("echo", 0.0, 1.0, 0.6, Scale::Linear),
    ("reverb", 0.0, 1.0, 0.4, Scale::Linear),
    ("bass", 0.0, 1.0, 0.5, Scale::Linear),
    ("treble", 0.0, 1.0, 0.5, Scale::Linear),
    ("volume", 0.0, 1.0, 0.5, Scale::Linear),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.re201.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:re201", 2).upgrade(1, lowlat::upgrade);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(lowlat::field())]
}

fn settings(k: &[f32; 8]) -> Re201Settings {
    Re201Settings {
        mode: k[0].round().max(0.0) as usize,
        repeat_rate: f64::from(k[1]),
        intensity: f64::from(k[2]),
        echo: f64::from(k[3]),
        reverb: f64::from(k[4]),
        bass: f64::from(k[5]),
        treble: f64::from(k[6]),
        input_db: 40.0 * f64::from(k[7]) - 20.0,
    }
}

struct Re201Processor {
    units: Vec<Re201>,
    knobs: [f32; 8],
    low_latency: bool,
    /// The units of the processor this one took over from in the other mode, fading out
    old: Vec<Re201>,
    fade: Fade,
}

impl std::fmt::Debug for Re201Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Re201Processor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl Re201Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Re201::reset),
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

impl Processor for Re201Processor {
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
        let (level, over) = self.units[0].take_levels();
        for unit in self.units.iter_mut().skip(1) {
            unit.take_levels();
        }
        if let Some(writer) = cx.display.as_mut() {
            let values = [level as f32, if over { 1.0 } else { 0.0 }];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Re201::reset);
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
    let mut knobs = [0.0f32; 8];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let rate = f64::from(cx.spec.sample_rate);
    let low_latency = lowlat::read(&view)?;
    let units = (0..usize::from(cx.channels).max(1)).map(|_| Re201::with_low_latency(rate, low_latency)).collect();
    let fade = Fade::new(cx.spec.max_block, cx.spec.sample_rate);
    let mut p = Re201Processor { units, knobs, low_latency, old: Vec::new(), fade };
    p.apply();
    Ok(Box::new(p))
}
