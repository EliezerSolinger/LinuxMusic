//! Teletronix LA-2A Leveling Amplifier (`lm_dsp::analog::la2a`): its front panel's GAIN, PEAK REDUCTION and meter
//! selector, its back's LIMIT/COMPRESS switch and LIM. RESP. ADJ. (R37), the stereo pair's wire.
//!
//! State, version 2: `gain` (0–100, 50), `peakReduction` (0–100, 0), `limit` (switch, off: COMPRESS), `meter` (the
//! selector as it turns, left to right: 0 OUTPUT +10, 1 GAIN REDUCTION, 2 OUTPUT +4; 1), `emphasis` (0–100 %, 0:
//! flat), `link` (switch, on); fields `unit` (the instance's unit, drawn when it is inserted) and `reference` (the
//! reference unit instead, every part at its value; off). Version 1 had `economy` (the circuits linearized): the unit
//! now plays its equations only (the circuits are lm-dsp's reference), and it goes.
//!
//! In front of it the jumper plug's fixed pad the manual asks for, "to allow normal output at approximately 50%
//! setting of the gain control": at GAIN 50 the reference unit gives what it takes. A mono channel is one unit; a
//! stereo one a pair whose sidechains the `link` wire joins (terminals 6); more channels, pairs and a last unit.
//!
//! The window's live frame, for each of two channels: the gain reduction its meter reads (dB) and its output's
//! mean square since the last frame (the VU's drive), four little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::la2a::{La2a, La2aSettings};
use lm_dsp::analog::t4::T4Params;
use lm_dsp::math::pow;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "la2a";

/// dB: the jumper plug's pad (the reference unit's gain at GAIN 50)
const PAD_DB: f64 = 22.18;

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 6] = [
    ("gain", 0.0, 100.0, 50.0, Scale::Linear, ""),
    ("peakReduction", 0.0, 100.0, 0.0, Scale::Linear, ""),
    ("limit", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("meter", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("emphasis", 0.0, 100.0, 0.0, Scale::Linear, "%"),
    ("link", 0.0, 1.0, 1.0, Scale::Stepped, ""),
];
const GAIN: usize = 0;
const PEAK_REDUCTION: usize = 1;
const LIMIT: usize = 2;
const EMPHASIS: usize = 4;
const LINK: usize = 5;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.la2a.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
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
    let mut s = NodeSchema::new("plugin:la2a", 2).upgrade(1, upgrade_1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

/// The units on a channel's channels: pairs, and a last single unit
struct La2aProcessor {
    units: Vec<La2a>,
    channels: usize,
    knobs: [f32; 6],
    pad: f32,
    /// The display's sums since its last frame: each of two channels' squares, and the count
    squares: [f64; 2],
    count: usize,
    /// Whose units these are: the unit's seed (`None`: the reference units)
    unit: Option<u64>,
}

impl std::fmt::Debug for La2aProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("La2aProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl La2aProcessor {
    fn settings(&self) -> La2aSettings {
        let k = &self.knobs;
        La2aSettings {
            gain: f64::from(k[GAIN]),
            peak_reduction: f64::from(k[PEAK_REDUCTION]),
            limit: k[LIMIT] >= 0.5,
            emphasis: f64::from(k[EMPHASIS]) / 100.0,
            link: k[LINK] >= 0.5,
        }
    }

    fn apply(&mut self) {
        let s = self.settings();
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(La2a::reset),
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
                    *x = cx.buffers.in_out(channel + c)[i] * self.pad;
                }
                unit.process(&mut frame[..width]);
                for (c, x) in frame.iter().enumerate().take(width) {
                    cx.buffers.in_out(channel + c)[i] = *x;
                    if channel + c < 2 {
                        self.squares[channel + c] += f64::from(*x) * f64::from(*x);
                    }
                }
            }
            channel += width;
        }
        self.count += n;
    }
}

impl Processor for La2aProcessor {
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
            let count = self.count.max(1) as f64;
            let reductions = [self.units[0].reduction(0), self.units[0].reduction(self.units[0].channels() - 1)];
            let squares = [self.squares[0] / count, self.squares[if self.channels > 1 { 1 } else { 0 }] / count];
            let values = [reductions[0] as f32, reductions[1] as f32, squares[0] as f32, squares[1] as f32];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
            self.squares = [0.0; 2];
            self.count = 0;
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(La2a::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit {
            return Adopted::No;
        }
        // The same units: their live state, the T4s' memory with it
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
    let mut knobs = [0.0f32; 6];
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
        // Each pair its own units
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(La2a::new(rate, T4Params::REFERENCE, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = La2aProcessor {
        units,
        channels,
        knobs,
        pad: pow(10.0, -PAD_DB / 20.0) as f32,
        squares: [0.0; 2],
        count: 0,
        unit,
    };
    p.apply();
    Ok(Box::new(p))
}
