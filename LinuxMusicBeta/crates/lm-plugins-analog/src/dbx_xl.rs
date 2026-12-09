//! dbx 166XL and 266XL compressor/gates (`lm_dsp::analog::dbx_xl`): both channels' controls as on their panels, and
//! STEREO COUPLE.
//!
//! State, version 1, each control once per channel (the key ends in 1 or 2):
//! - 166XL (`dbx166xl`): `gateThreshold` (-47–+15 dBu, under -46 OFF; OFF), `gateRelease` (0 fast – 1 slow; 0.5),
//!   `contour` (switch, off), `threshold` (-40–+20 dBu; 0), `ratio` (0–1, the dial: 1:1, 1.3:1, 2:1, 4:1, infinity:1
//!   at quarters; 0.5), `attack`, `release` (0 fast – 1 slow; 0.5), `auto` (off), `overEasy` (on), `output` (-20–+20
//!   dB; 0), `peakstop` (0–+20 dBu; +20), `bypass` (off).
//! - 266XL (`dbx266xl`): `gateThreshold` (-62–+15 dBu, under -61 OFF; OFF), `gateRatio` (1–4; 2), and the
//!   compressor's, `output` and `bypass` as the 166XL's.
//!
//! And `couple` (STEREO COUPLE, on), fields `unit` (the instance's unit, drawn when it is inserted) and `reference`
//! (the reference unit instead; off).
//!
//! A stereo channel is one unit's two channels; a mono one its channel 1; more channels, more units.
//!
//! The window's live frame, for each of the two channels: the gain reduction (dB), the compressor's threshold LEDs
//! (-1 BELOW, 0 OverEasy, 1 ABOVE), the gate's (0 BELOW, 1 ABOVE) and PeakStop's LED: eight little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::dbx_xl::{ChannelSettings, DbxXl, Model, Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

/// A control: key (without the channel), min, max, default, scale, unit
type Control = (&'static str, f64, f64, f64, Scale, &'static str);

const XL166: [Control; 12] = [
    ("gateThreshold", -47.0, 15.0, -47.0, Scale::Linear, "dBu"),
    ("gateRelease", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("contour", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("threshold", -40.0, 20.0, 0.0, Scale::Linear, "dBu"),
    ("ratio", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("attack", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("release", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("auto", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("overEasy", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("output", -20.0, 20.0, 0.0, Scale::Linear, "dB"),
    ("peakstop", 0.0, 20.0, 20.0, Scale::Linear, "dBu"),
    ("bypass", 0.0, 1.0, 0.0, Scale::Stepped, ""),
];

const XL266: [Control; 10] = [
    ("gateThreshold", -62.0, 15.0, -62.0, Scale::Linear, "dBu"),
    ("gateRatio", 1.0, 4.0, 2.0, Scale::Linear, ""),
    ("threshold", -40.0, 20.0, 0.0, Scale::Linear, "dBu"),
    ("ratio", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("attack", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("release", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("auto", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("overEasy", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("output", -20.0, 20.0, 0.0, Scale::Linear, "dB"),
    ("bypass", 0.0, 1.0, 0.0, Scale::Stepped, ""),
];

/// The parameters' keys: channel 1's, channel 2's, STEREO COUPLE
const KEYS166: [&str; 25] = [
    "gateThreshold1",
    "gateRelease1",
    "contour1",
    "threshold1",
    "ratio1",
    "attack1",
    "release1",
    "auto1",
    "overEasy1",
    "output1",
    "peakstop1",
    "bypass1",
    "gateThreshold2",
    "gateRelease2",
    "contour2",
    "threshold2",
    "ratio2",
    "attack2",
    "release2",
    "auto2",
    "overEasy2",
    "output2",
    "peakstop2",
    "bypass2",
    "couple",
];
const KEYS266: [&str; 21] = [
    "gateThreshold1",
    "gateRatio1",
    "threshold1",
    "ratio1",
    "attack1",
    "release1",
    "auto1",
    "overEasy1",
    "output1",
    "bypass1",
    "gateThreshold2",
    "gateRatio2",
    "threshold2",
    "ratio2",
    "attack2",
    "release2",
    "auto2",
    "overEasy2",
    "output2",
    "bypass2",
    "couple",
];

/// The RATIO dial's marks at its quarters: their travels (1 - 1/ratio)
pub const RATIO_MARKS: [(&str, f64); 5] =
    [("1:1", 0.0), ("1.3:1", 1.0 - 1.0 / 1.3), ("2:1", 0.5), ("4:1", 0.75), ("\u{221e}:1", 1.0)];

/// The travel at a position of the RATIO dial (0 to 1, between its marks linearly)
pub fn travel(position: f64) -> f64 {
    let p = position.clamp(0.0, 1.0) * (RATIO_MARKS.len() - 1) as f64;
    let i = (p as usize).min(RATIO_MARKS.len() - 2);
    let f = p - i as f64;
    RATIO_MARKS[i].1 + f * (RATIO_MARKS[i + 1].1 - RATIO_MARKS[i].1)
}

/// The most parameters a unit has (both channels, and STEREO COUPLE)
const MOST: usize = 2 * XL166.len() + 1;

fn controls(model: Model) -> &'static [Control] {
    match model {
        Model::Xl166 => &XL166,
        Model::Xl266 => &XL266,
    }
}

/// Parameter @p i's key, range and default
fn param(model: Model, i: usize) -> (&'static str, f64, f64, f64, Scale, &'static str) {
    let c = controls(model);
    let keys: &[&'static str] = match model {
        Model::Xl166 => &KEYS166,
        Model::Xl266 => &KEYS266,
    };
    if i == 2 * c.len() {
        return (keys[i], 0.0, 1.0, 1.0, Scale::Stepped, "");
    }
    let (_, min, max, def, scale, unit) = c[i % c.len()];
    (keys[i], min, max, def, scale, unit)
}

fn count(model: Model) -> usize {
    2 * controls(model).len() + 1
}

fn schema(model: Model, name: &'static str) -> Vec<NodeSchema> {
    let mut s = NodeSchema::new(name, 1);
    for i in 0..count(model) {
        let (key, min, max, def, scale, unit) = param(model, i);
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

fn settings(model: Model, k: &[f32]) -> Settings {
    let c = controls(model);
    let value = |ch: usize, key: &str| {
        let i = c.iter().position(|(name, ..)| *name == key);
        i.map(|i| f64::from(k[ch * c.len() + i]))
    };
    let channel = |ch: usize| {
        let gate = value(ch, "gateThreshold").unwrap_or(-100.0);
        let off = c[0].1 + 1.0;
        ChannelSettings {
            gate_threshold_dbu: (gate >= off).then_some(gate),
            gate_release: value(ch, "gateRelease").unwrap_or(0.5),
            gate_ratio: value(ch, "gateRatio").unwrap_or(2.0),
            contour: value(ch, "contour").unwrap_or(0.0) >= 0.5,
            threshold_dbu: value(ch, "threshold").unwrap_or(0.0),
            ratio: travel(value(ch, "ratio").unwrap_or(0.5)),
            attack: value(ch, "attack").unwrap_or(0.5),
            release: value(ch, "release").unwrap_or(0.5),
            auto: value(ch, "auto").unwrap_or(0.0) >= 0.5,
            over_easy: value(ch, "overEasy").unwrap_or(1.0) >= 0.5,
            output_db: value(ch, "output").unwrap_or(0.0),
            peakstop_dbu: value(ch, "peakstop").unwrap_or(20.0),
            bypass: value(ch, "bypass").unwrap_or(0.0) >= 0.5,
        }
    };
    Settings { channels: [channel(0), channel(1)], couple: k[2 * c.len()] >= 0.5 }
}

struct DbxXlProcessor {
    model: Model,
    units: Vec<DbxXl>,
    channels: usize,
    knobs: [f32; MOST],
    unit: Option<u64>,
}

impl std::fmt::Debug for DbxXlProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbxXlProcessor")
            .field("model", &self.model)
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl DbxXlProcessor {
    fn apply(&mut self) {
        let s = settings(self.model, &self.knobs);
        for unit in &mut self.units {
            unit.set(&s);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() && (index as usize) < count(self.model) => {
                let (_, min, max, ..) = param(self.model, index as usize);
                self.knobs[index as usize] = value.clamp(min as f32, max as f32);
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(DbxXl::reset),
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let mut channel = 0;
        let total = self.channels;
        for unit in &mut self.units {
            let width = (total - channel).min(2);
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

impl Processor for DbxXlProcessor {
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
                values[4 * c] = first.reduction(c) as f32;
                values[4 * c + 1] = first.region(c) as f32;
                values[4 * c + 2] = if first.gate_open(c) { 1.0 } else { 0.0 };
                values[4 * c + 3] = if first.peakstop(c) { 1.0 } else { 0.0 };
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
        self.units.iter_mut().for_each(DbxXl::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit || old.model != self.model {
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

fn build(model: Model, state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; MOST];
    for (i, k) in knobs.iter_mut().enumerate().take(count(model)) {
        *k = view.param_f32(param(model, i).0)?;
    }
    let unit = if view.boolean("reference")? { None } else { Some(view.int("unit")? as u64) };
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..channels.div_ceil(2) as u64)
        .map(|i| DbxXl::new(model, rate, unit.map(|u| u.wrapping_add(i.wrapping_mul(0x9e37_79b9_7f4a_7c15)))))
        .collect();
    let mut p = DbxXlProcessor { model, units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

pub mod xl166 {
    use super::*;

    pub const ID: &str = "dbx166xl";

    fn schemas() -> Vec<NodeSchema> {
        schema(Model::Xl166, "plugin:dbx166xl")
    }

    fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
        super::build(Model::Xl166, state, cx)
    }

    pub static DESCRIPTOR: Descriptor = Descriptor {
        id: ID,
        name: "plugin.dbx166xl.name",
        kind: PluginKind::Effect,
        schemas,
        ports: no_ports,
        velocity: Velocity::Ignored,
        display: Some(DisplaySpec { bytes: 32 }),
        build,
        tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
    };
}

pub mod xl266 {
    use super::*;

    pub const ID: &str = "dbx266xl";

    fn schemas() -> Vec<NodeSchema> {
        schema(Model::Xl266, "plugin:dbx266xl")
    }

    fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
        super::build(Model::Xl266, state, cx)
    }

    pub static DESCRIPTOR: Descriptor = Descriptor {
        id: ID,
        name: "plugin.dbx266xl.name",
        kind: PluginKind::Effect,
        schemas,
        ports: no_ports,
        velocity: Velocity::Ignored,
        display: Some(DisplaySpec { bytes: 32 }),
        build,
        tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
    };
}
