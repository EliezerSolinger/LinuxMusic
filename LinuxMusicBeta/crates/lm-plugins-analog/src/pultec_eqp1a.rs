//! Pultec EQP-1A program equalizer (`lm_dsp::analog::pultec_eqp1a`): its eight controls, IN/OUT, the economy mode.
//!
//! State, version 1: `lowFrequency` (0–3: 20, 30, 60, 100 cps; 2), `lowBoost`, `lowAtten` (0–10; 0), `highFrequency`
//! (0–6: 3, 4, 5, 8, 10, 12, 16 kcs; 4), `highBoost` (0–10; 0), `bandwidth` (0 sharp – 10 broad; 5), `attenSelect`
//! (0–2: 5, 10, 20 kcs; 2), `highAtten` (0–10; 0), `in` (switch, on); fields `unit` (the instance's unit, drawn when
//! it is inserted) and `reference` (the reference unit instead; off). Version 1 had `economy` (the circuit
//! linearized): the unit now plays its equations only (the circuit is lm-dsp's reference), and it goes.
//!
//! A mono channel is one EQP-1A; a stereo one a matched pair (the same controls); more channels, pairs and a last
//! unit.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::pultec_eqp1a::{EqP1a, EqP1aSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "pultec-eqp1a";

/// The parameters: key, min, max, default, scale
const PARAMS: [(&str, f64, f64, f64, Scale); 9] = [
    ("lowFrequency", 0.0, 3.0, 2.0, Scale::Stepped),
    ("lowBoost", 0.0, 10.0, 0.0, Scale::Linear),
    ("lowAtten", 0.0, 10.0, 0.0, Scale::Linear),
    ("highFrequency", 0.0, 6.0, 4.0, Scale::Stepped),
    ("highBoost", 0.0, 10.0, 0.0, Scale::Linear),
    ("bandwidth", 0.0, 10.0, 5.0, Scale::Linear),
    ("attenSelect", 0.0, 2.0, 2.0, Scale::Stepped),
    ("highAtten", 0.0, 10.0, 0.0, Scale::Linear),
    ("in", 0.0, 1.0, 1.0, Scale::Stepped),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.pultec-eqp1a.name",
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
    let mut s = NodeSchema::new("plugin:pultec-eqp1a", 2).upgrade(1, upgrade_1);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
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

fn settings(k: &[f32; 9]) -> EqP1aSettings {
    let index = |v: f32| v.round().max(0.0) as usize;
    EqP1aSettings {
        low_frequency: index(k[0]),
        low_boost: f64::from(k[1]),
        low_atten: f64::from(k[2]),
        high_frequency: index(k[3]),
        high_boost: f64::from(k[4]),
        bandwidth: f64::from(k[5]),
        atten_select: index(k[6]),
        high_atten: f64::from(k[7]),
        in_circuit: k[8] >= 0.5,
    }
}

struct EqP1aProcessor {
    units: Vec<EqP1a>,
    channels: usize,
    knobs: [f32; 9],
    unit: Option<u64>,
}

impl std::fmt::Debug for EqP1aProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EqP1aProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl EqP1aProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(EqP1a::reset),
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

impl Processor for EqP1aProcessor {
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
        self.units.iter_mut().for_each(EqP1a::reset);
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
    let mut knobs = [0.0f32; 9];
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
        units.push(EqP1a::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = EqP1aProcessor { units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}
