//! dbx 160X compressor/limiter (`lm_dsp::analog::dbx160x`): THRESHOLD, COMPRESSION RATIO, OUTPUT GAIN, the OVER EASY,
//! BYPASS, SLAVE and DISPLAY buttons.
//!
//! State, version 2: `threshold` (-40–+20 dBu; -10), `ratio` (0–8, the dial's marks: 1:1, 1.5:1, 2:1, 3:1, 4:1, 6:1,
//! 10:1, infinity:1, -1:1; 2), `output` (-20–+20 dB; 0), `overEasy` (switch, on), `bypass` (switch, off), `slave` (a
//! stereo channel's two units strapped; on), `display` (0 INPUT, 1 OUTPUT; 1); fields `unit` (the instance's unit,
//! drawn when it is inserted) and `reference` (the reference unit instead; off). Version 1 had `economy` (the control
//! circuit's static curve): the unit now plays its equations only (the circuit is lm-dsp's reference), and it goes.
//!
//! A mono channel is one 160X; a stereo one two (strapped by `slave`); more channels, pairs and a last unit.
//!
//! The window's live frame, for each of two channels: the gain reduction (dB), the input's and the output's level
//! (dBu, rms) and the threshold LEDs (-1 BELOW, 0 OverEasy, 1 ABOVE): eight little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::dbx160x::{Dbx160x, Dbx160xSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "dbx160x";

/// The RATIO dial's marks and the travels they are (k: the ratio is 1 / (1 - k))
pub const RATIO_MARKS: [(&str, f64); 9] = [
    ("1:1", 0.0),
    ("1.5:1", 1.0 / 3.0),
    ("2:1", 0.5),
    ("3:1", 2.0 / 3.0),
    ("4:1", 0.75),
    ("6:1", 5.0 / 6.0),
    ("10:1", 0.9),
    ("\u{221e}:1", 1.0),
    ("-1:1", 2.0),
];

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 7] = [
    ("threshold", -40.0, 20.0, -10.0, Scale::Linear, "dBu"),
    ("ratio", 0.0, 8.0, 2.0, Scale::Linear, ""),
    ("output", -20.0, 20.0, 0.0, Scale::Linear, "dB"),
    ("overEasy", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("bypass", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("slave", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("display", 0.0, 1.0, 1.0, Scale::Stepped, ""),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dbx160x.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:dbx160x", 2).upgrade(1, upgrade_1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

/// The travel at a position of the RATIO dial (between its marks, linearly)
pub fn travel(position: f64) -> f64 {
    let p = position.clamp(0.0, (RATIO_MARKS.len() - 1) as f64);
    let i = (p as usize).min(RATIO_MARKS.len() - 2);
    let f = p - i as f64;
    RATIO_MARKS[i].1 + f * (RATIO_MARKS[i + 1].1 - RATIO_MARKS[i].1)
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

fn settings(k: &[f32; 7]) -> Dbx160xSettings {
    Dbx160xSettings {
        threshold_dbu: f64::from(k[0]),
        ratio: travel(f64::from(k[1])),
        output_db: f64::from(k[2]),
        over_easy: k[3] >= 0.5,
        bypass: k[4] >= 0.5,
        link: k[5] >= 0.5,
    }
}

struct Dbx160xProcessor {
    units: Vec<Dbx160x>,
    channels: usize,
    knobs: [f32; 7],
    /// Whose units these are: the unit's seed (`None`: the reference units)
    unit: Option<u64>,
}

impl std::fmt::Debug for Dbx160xProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dbx160xProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Dbx160xProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Dbx160x::reset),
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

impl Processor for Dbx160xProcessor {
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
        if let Some(writer) = cx.display.as_mut() {
            let first = &self.units[0];
            let mut values = [0.0f32; 8];
            for c in 0..2 {
                let ch = c.min(first.channels() - 1);
                let [input, output] = first.levels(ch);
                values[4 * c] = first.reduction(ch) as f32;
                values[4 * c + 1] = input as f32;
                values[4 * c + 2] = output as f32;
                values[4 * c + 3] = first.region(ch) as f32;
            }
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Dbx160x::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit {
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
    let unit = if view.boolean("reference")? { None } else { Some(view.int("unit")? as u64) };
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    let mut index = 0u64;
    while left > 0 {
        let width = left.min(2);
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(Dbx160x::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Dbx160xProcessor { units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}
