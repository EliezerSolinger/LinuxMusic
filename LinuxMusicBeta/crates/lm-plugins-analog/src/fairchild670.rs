//! Fairchild 670 stereo limiter (`lm_dsp::analog::fairchild670`): each channel's INPUT GAIN (a 20 step attenuator),
//! THRESHOLD (the AC THRESHOLD), TIME CONSTANT and METERING switch, the AGC mode switch (LEFT-RIGHT or LAT-VERT), and
//! inside each channel's DC THRESHOLD.
//!
//! State, version 3 (`lowLatency`: "off", or "on" for the equations at 2x instead of 4x), as version 2: `inputL`, `inputR` (0–20, the dial's steps clockwise: the attenuation is 20 less the step; 7,
//! the unity gain the manual asks for), `thresholdL`, `thresholdR` (0–10; 10, the factory's curve), `timeL`, `timeR`
//! (1–6; 3), `meterL`, `meterR` (0 BAL, 1 ZERO, 2 BAL; 1), `mode` (0 LEFT-RIGHT, 1 LAT-VERT; 0), `dcL`, `dcR` (the DC
//! THRESHOLD, 0–1; the factory's); fields `unit` (the instance's unit, drawn when it is inserted) and `reference` (the
//! reference unit instead; off). Version 1 had `economy` (the circuits linearized): the unit now plays its equations
//! only (the circuits are lm-dsp's reference), and it goes.
//!
//! A mono channel is the 670's left channel; a stereo one, both; more channels, 670s and a last left channel.
//!
//! The window's live frame, for each of two channels: the gain reduction its meter reads (dB), and its two halves'
//! plate currents (mA, for the BAL positions): six little-endian `f32` (24 bytes).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::fairchild670::{DC_FACTORY, Fairchild670, Fairchild670Settings, Mode};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use crate::lowlat;
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "fairchild670";

/// The INPUT GAIN dial's steps (each 1 dB)
const STEPS: f64 = 20.0;

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 11] = [
    ("inputL", 0.0, STEPS, STEPS - lm_dsp::analog::fairchild670::UNITY_INPUT_DB, Scale::Stepped, ""),
    ("inputR", 0.0, STEPS, STEPS - lm_dsp::analog::fairchild670::UNITY_INPUT_DB, Scale::Stepped, ""),
    ("thresholdL", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("thresholdR", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("timeL", 1.0, 6.0, 3.0, Scale::Stepped, ""),
    ("timeR", 1.0, 6.0, 3.0, Scale::Stepped, ""),
    ("meterL", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("meterR", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("mode", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("dcL", 0.0, 1.0, DC_FACTORY, Scale::Linear, ""),
    ("dcR", 0.0, 1.0, DC_FACTORY, Scale::Linear, ""),
];
const INPUT: usize = 0;
const THRESHOLD: usize = 2;
const TIME: usize = 4;
const MODE: usize = 8;
const DC: usize = 9;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.fairchild670.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 24 }),
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// Version 1 had the economy switch: it goes
fn upgrade_1(state: Value) -> Result<Value> {
    Ok(match state.get("params") {
        Some(params) => {
            let params = params.clone().without("economy");
            state.with("params", params)
        }
        None => state,
    })
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:fairchild670", 3).upgrade(1, upgrade_1).upgrade(2, lowlat::upgrade);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false)).field(lowlat::field())]
}

/// The settings the knobs make
fn settings(k: &[f32; 11]) -> Fairchild670Settings {
    let pair = |i: usize| [f64::from(k[i]), f64::from(k[i + 1])];
    let input = pair(INPUT).map(|step| STEPS - step.round());
    Fairchild670Settings {
        input_db: input,
        ac_threshold: pair(THRESHOLD).map(|t| t / 10.0),
        dc_threshold: pair(DC),
        time_constant: pair(TIME).map(|t| t.round().clamp(1.0, 6.0) as u8),
        mode: if k[MODE] >= 0.5 { Mode::LatVert } else { Mode::LeftRight },
    }
}

/// The 670s on a channel's channels: pairs, and a last single channel
struct Fairchild670Processor {
    units: Vec<Fairchild670>,
    channels: usize,
    knobs: [f32; 11],
    /// Whose units these are: the unit's seed (`None`: the reference units)
    unit: Option<u64>,
    low_latency: bool,
    /// The units of the processor this one took over from in the other mode, fading out under the new ones
    old: Vec<Fairchild670>,
    fade_left: usize,
    fade_total: usize,
}

impl std::fmt::Debug for Fairchild670Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fairchild670Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Fairchild670Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Fairchild670::reset),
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
                let fading = self.fade_left > 0 && paired;
                if fading {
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
                }
            }
            channel += width;
        }
    }
}

impl Processor for Fairchild670Processor {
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
            // The pots and switches move at the grid, or at the next event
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
            let last = first.channels() - 1;
            let (a, b) = (first.plate_currents(0), first.plate_currents(last));
            let values = [
                first.reduction(0) as f32,
                first.reduction(last) as f32,
                a[0] as f32,
                a[1] as f32,
                b[0] as f32,
                b[1] as f32,
            ];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, Fairchild670::latency)
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Fairchild670::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit {
            return Adopted::No;
        }
        if old.low_latency == self.low_latency {
            std::mem::swap(&mut self.units, &mut old.units);
        } else {
            // the modes' units differ in structure: the old ones fade out under the new ones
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
    let mut knobs = [0.0f32; 11];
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
        units.push(Fairchild670::with_low_latency(rate, seed, width, low_latency));
        left -= width;
        index += 1;
    }
    let mut p = Fairchild670Processor {
        units,
        channels,
        knobs,
        unit,
        low_latency,
        old: Vec::new(),
        fade_left: 0,
        fade_total: ((lowlat::FADE_SECONDS * rate) as usize).max(1),
    };
    p.apply();
    Ok(Box::new(p))
}
