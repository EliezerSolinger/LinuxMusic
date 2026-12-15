//! Altec Lansing 436C compressor amplifier (`lm_dsp::analog::altec436`): its three front panel controls, INPUT GAIN,
//! THRESHOLD and RELEASE TIME, each on a 0 to 10 dial.
//!
//! State, version 1: `gain` (0–10; 7.2: some 10 dB of compression from a +4 dBu signal at the lowest threshold),
//! `threshold` (0–10; 0: compression from 0 dBm at 2:1, 10: from +16 dBm at 4:1), `release` (0–10; 5: of 0.3 to
//! 1.3 s).
//!
//! The 436C is mono: each channel is its own unit (two independent compressors on a stereo channel).
//!
//! The window's live frame, for each of two channels: the compression its meter reads (dB), two little-endian `f32`
//! (8 bytes); a mono channel repeats it.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::altec436::{Altec436, Altec436Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "altec436";

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 3] = [
    ("gain", 0.0, 10.0, 7.2, Scale::Linear, ""),
    ("threshold", 0.0, 10.0, 0.0, Scale::Linear, ""),
    ("release", 0.0, 10.0, 5.0, Scale::Linear, ""),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.altec436.name",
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
    let mut s = NodeSchema::new("plugin:altec436", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

/// The settings the dials make
fn settings(k: &[f32; 3]) -> Altec436Settings {
    Altec436Settings {
        gain: f64::from(k[0]) / 10.0,
        threshold: f64::from(k[1]) / 10.0,
        release: f64::from(k[2]) / 10.0,
    }
}

/// The units on the channels: each one or two of them
struct Altec436Processor {
    units: Vec<Altec436>,
    channels: usize,
    knobs: [f32; 3],
}

impl std::fmt::Debug for Altec436Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Altec436Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Altec436Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Altec436::reset),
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

impl Processor for Altec436Processor {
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
            // The pots move at the grid, or at the next event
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
            let values = [first.reduction(0) as f32, first.reduction(first.channels() - 1) as f32];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, Altec436::latency)
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Altec436::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels {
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
    let mut knobs = [0.0f32; 3];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    while left > 0 {
        let width = left.min(2);
        units.push(Altec436::new(rate, width));
        left -= width;
    }
    let mut p = Altec436Processor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
