//! RCA BA-6A limiting amplifier (`lm_dsp::analog::rca_ba6a`): its front panel's INPUT ATTEN, OUTPUT ATTEN, the
//! BALANCE-LIMIT switch and the meter selector, and inside the diode bias (the limiting level).
//!
//! State, version 1: `input` (0–10, the dial clockwise: less loss; 6), `output` (0–10; 10: no loss), `mode` (the switch:
//! 0 BALANCE, 1 SINGLE, 2 DUAL; 1), `meter` (the selector as it turns: 0 gain reduction, 1 V1 cathode current, 2 V2
//! cathode current, 3 balance, 4 filament volts; 0: the face's, no effect on the sound), `bias` (the DIODE BIAS, 0–10;
//! the factory's 1.7: limiting from about +16 dBm).
//!
//! The BA-6A is mono: each channel is its own unit.
//!
//! The window's live frame: the gain reduction its meter reads (dB) and the two cathode currents (mA: a 6SK7's, a
//! 6V6-GT's), three little-endian `f32` (12 bytes).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::rca_ba6a::{BIAS_FACTORY, Mode, RcaBa6a, RcaBa6aSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "rca-ba6a";

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 5] = [
    ("input", 0.0, 10.0, 6.0, Scale::Linear, ""),
    ("output", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("mode", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("meter", 0.0, 4.0, 0.0, Scale::Stepped, ""),
    ("bias", 0.0, 10.0, BIAS_FACTORY * 10.0, Scale::Linear, ""),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.rca-ba6a.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:rca-ba6a", 1);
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
fn settings(k: &[f32; 5]) -> RcaBa6aSettings {
    RcaBa6aSettings {
        input: f64::from(k[0]) / 10.0,
        output: f64::from(k[1]) / 10.0,
        mode: match k[2].round() as i32 {
            0 => Mode::Off,
            2 => Mode::Dual,
            _ => Mode::Single,
        },
        bias: f64::from(k[4]) / 10.0,
    }
}

/// The units on the channels: each one or two of them
struct RcaBa6aProcessor {
    units: Vec<RcaBa6a>,
    channels: usize,
    knobs: [f32; 5],
}

impl std::fmt::Debug for RcaBa6aProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RcaBa6aProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl RcaBa6aProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(RcaBa6a::reset),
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

impl Processor for RcaBa6aProcessor {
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
            let currents = first.currents(0);
            let values = [first.reduction(0) as f32, currents[0] as f32, currents[1] as f32];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, RcaBa6a::latency)
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(RcaBa6a::reset);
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
    let mut knobs = [0.0f32; 5];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    while left > 0 {
        let width = left.min(2);
        units.push(RcaBa6a::new(rate, width));
        left -= width;
    }
    let mut p = RcaBa6aProcessor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
