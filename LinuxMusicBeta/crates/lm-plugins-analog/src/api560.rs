//! API 560 ten-band graphic equalizer (`lm_dsp::analog::api560`): ten sliders and IN.
//!
//! State, version 1: `g31`, `g63`, `g125`, `g250`, `g500`, `g1k`, `g2k`, `g4k`, `g8k`, `g16k` (the sliders, dB, -12 to
//! +12; 0), `in` (switch, on); fields `unit` (the instance's unit, drawn when it is inserted) and `reference` (the
//! reference unit instead; off).
//!
//! A mono channel is one 560; a stereo one a matched pair (the same sliders); more channels, pairs and a last unit.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::api560::{Api560, Api560Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "api560";

/// The parameters: key, min, max, default, scale
const PARAMS: [(&str, f64, f64, f64, Scale); 11] = [
    ("g31", -12.0, 12.0, 0.0, Scale::Linear),
    ("g63", -12.0, 12.0, 0.0, Scale::Linear),
    ("g125", -12.0, 12.0, 0.0, Scale::Linear),
    ("g250", -12.0, 12.0, 0.0, Scale::Linear),
    ("g500", -12.0, 12.0, 0.0, Scale::Linear),
    ("g1k", -12.0, 12.0, 0.0, Scale::Linear),
    ("g2k", -12.0, 12.0, 0.0, Scale::Linear),
    ("g4k", -12.0, 12.0, 0.0, Scale::Linear),
    ("g8k", -12.0, 12.0, 0.0, Scale::Linear),
    ("g16k", -12.0, 12.0, 0.0, Scale::Linear),
    ("in", 0.0, 1.0, 1.0, Scale::Stepped),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.api560.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:api560", 1);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

fn settings(k: &[f32; 11]) -> Api560Settings {
    let mut bands = [0.0f64; 10];
    for (b, v) in bands.iter_mut().zip(k) {
        *b = f64::from(*v);
    }
    Api560Settings { bands, engaged: k[10] >= 0.5 }
}

struct Api560Processor {
    units: Vec<Api560>,
    channels: usize,
    knobs: [f32; 11],
    unit: Option<u64>,
}

impl std::fmt::Debug for Api560Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api560Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Api560Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Api560::reset),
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

impl Processor for Api560Processor {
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
        self.units.iter_mut().for_each(Api560::reset);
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
    let mut knobs = [0.0f32; 11];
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
        units.push(Api560::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Api560Processor { units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}
