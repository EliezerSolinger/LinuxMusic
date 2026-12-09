//! Behringer ULTRAVOICE VX2000 (`lm_dsp::analog::vx2000`): every control of its panel.
//!
//! State, version 1, in the panel's order: `gain` (dB: 10–60 with a microphone, -12–+12 with `line`; 0), `line`
//! (on), `loCut`, `loCutHz` (15–380; 65), `invert`; `expander`, `expThreshold` (-40–+10; -30), `expDepth` (0–1; 0.5),
//! `gate`; `tube`, `drive` (0 cold – 1 hot; 0.5), `tubeHz` (800–8200; 2200), `fullBw`; `compressor`, `threshold`
//! (-25–+10; -5), `fast`, `hard`, `release` (0 fast – 1 slow; 0.5), `output` (0–20 dB), `enhancer` (0 norm – 1
//! bright); `eq`, `eqHz` (130–720; 330), `warmth`, `presence` (-12–+8 dB), `breath` (-8–+8 dB), `absence`; `deesser`,
//! `deThreshold` (-20–+5; -10), `deHz` (2700–12000; 6200); `master` (dB, -60 (off)–+10; 0). The sections' IN/OUT
//! switches off, as the unit comes.
//!
//! The unit is mono: each channel of the insert its own, the same controls.
//!
//! The window's live frame: the input's SIG and CLIP, the tube's SIG and CLIP (1 lit), the expander's and the
//! compressor's gain reduction (dB), the de-esser's ACTIVE, the output's level (dBu): eight little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::vx2000::{Vx2000, Vx2000Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "vx2000";

const PARAMS: [(&str, f64, f64, f64, Scale, &str); 30] = [
    ("gain", -12.0, 60.0, 0.0, Scale::Linear, "dB"),
    ("line", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("loCut", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("loCutHz", 15.0, 380.0, 65.0, Scale::Linear, "Hz"),
    ("invert", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("expander", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("expThreshold", -40.0, 10.0, -30.0, Scale::Linear, "dB"),
    ("expDepth", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("gate", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("tube", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("drive", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("tubeHz", 800.0, 8200.0, 2200.0, Scale::Linear, "Hz"),
    ("fullBw", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("compressor", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("threshold", -25.0, 10.0, -5.0, Scale::Linear, "dB"),
    ("fast", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("hard", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("release", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("output", 0.0, 20.0, 0.0, Scale::Linear, "dB"),
    ("enhancer", 0.0, 1.0, 0.0, Scale::Linear, ""),
    ("eq", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("eqHz", 130.0, 720.0, 330.0, Scale::Linear, "Hz"),
    ("warmth", -12.0, 8.0, 0.0, Scale::Linear, "dB"),
    ("presence", -12.0, 8.0, 0.0, Scale::Linear, "dB"),
    ("breath", -8.0, 8.0, 0.0, Scale::Linear, "dB"),
    ("absence", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("deesser", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("deThreshold", -20.0, 5.0, -10.0, Scale::Linear, "dB"),
    ("deHz", 2700.0, 12000.0, 6200.0, Scale::Linear, "Hz"),
    ("master", -60.0, 10.0, 0.0, Scale::Linear, "dB"),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.vx2000.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:vx2000", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

fn settings(k: &[f32; 30]) -> Vx2000Settings {
    Vx2000Settings {
        gain_db: f64::from(k[0]),
        line: k[1] >= 0.5,
        lo_cut: k[2] >= 0.5,
        lo_cut_hz: f64::from(k[3]),
        invert: k[4] >= 0.5,
        expander: k[5] >= 0.5,
        exp_threshold: f64::from(k[6]),
        exp_depth: f64::from(k[7]),
        gate: k[8] >= 0.5,
        tube: k[9] >= 0.5,
        drive: f64::from(k[10]),
        tube_hz: f64::from(k[11]),
        full_bw: k[12] >= 0.5,
        compressor: k[13] >= 0.5,
        threshold: f64::from(k[14]),
        fast: k[15] >= 0.5,
        hard: k[16] >= 0.5,
        release: f64::from(k[17]),
        output_db: f64::from(k[18]),
        enhancer: f64::from(k[19]),
        eq: k[20] >= 0.5,
        eq_hz: f64::from(k[21]),
        warmth: f64::from(k[22]),
        presence: f64::from(k[23]),
        breath: f64::from(k[24]),
        absence: k[25] >= 0.5,
        deesser: k[26] >= 0.5,
        de_threshold: f64::from(k[27]),
        de_hz: f64::from(k[28]),
        master_db: f64::from(k[29]),
    }
}

struct Vx2000Processor {
    units: Vec<Vx2000>,
    knobs: [f32; 30],
}

impl std::fmt::Debug for Vx2000Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vx2000Processor").field("channels", &self.units.len()).finish_non_exhaustive()
    }
}

impl Vx2000Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Vx2000::reset),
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

impl Processor for Vx2000Processor {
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
        let m = self.units[0].take_meters();
        for unit in self.units.iter_mut().skip(1) {
            unit.take_meters();
        }
        if let Some(writer) = cx.display.as_mut() {
            let lit = |b: bool| if b { 1.0f32 } else { 0.0 };
            let values = [
                lit(m.input_sig),
                lit(m.input_clip),
                lit(m.tube_sig),
                lit(m.tube_clip),
                m.expander_gr as f32,
                m.compressor_gr as f32,
                lit(m.deesser_active),
                m.output_dbu as f32,
            ];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Vx2000::reset);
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
    let mut knobs = [0.0f32; 30];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..usize::from(cx.channels).max(1)).map(|_| Vx2000::new(rate)).collect();
    let mut p = Vx2000Processor { units, knobs };
    p.apply();
    Ok(Box::new(p))
}
