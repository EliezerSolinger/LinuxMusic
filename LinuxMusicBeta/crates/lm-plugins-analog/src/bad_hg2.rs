//! Black Box Analog Design HG-2 (`lm_dsp::analog::bad_hg2`): the stereo mix-bus harmonic generator. Its front panel: PENTODE,
//! TRIODE and OUTPUT dials, the SATURATION dial with its IN/OUT switch, SAT. FREQ (Low / Flat / High), ALT TUBE, AIR, the
//! left and right TRIM, and the meter's mode (the display only: the sound does not change with it).
//!
//! State, version 1: `trim_l`, `trim_r` (dB, -0.2 to +0.2: the factory's fine balance; 0), `sat_on` (IN/OUT: 0 out, 1 in;
//! 0), `saturation` (0–10; 0), `sat_freq` (0 LOW, 1 FLAT, 2 HIGH; 1), `alt` (ALT TUBE; 0), `pentode` (0–10; 5, about the
//! 12 o'clock of the manual's neutral), `triode` (0–10; 4), `air` (0 off, 1 on; 0), `output` (0–10: 10 is unity; 6), `meter`
//! (0 VU, 1 VU/PEAK, 2 CENTER; 0, the display only).
//!
//! The HG-2 is a stereo unit: one path per side, each with its own trim; the plugin on a mono track uses the left side.
//! Its live frame: the VU of the left and the right side in dBFS, two little-endian `f32` (8 bytes).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::bad_hg2::{Hg2, Hg2Settings, SatFreq};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "bad-hg2";

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 11] = [
    ("trim_l", -0.2, 0.2, 0.0, Scale::Linear, "dB"),
    ("trim_r", -0.2, 0.2, 0.0, Scale::Linear, "dB"),
    ("sat_on", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("saturation", 0.0, 10.0, 0.0, Scale::Linear, ""),
    ("sat_freq", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("alt", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("pentode", 0.0, 10.0, 5.0, Scale::Linear, ""),
    ("triode", 0.0, 10.0, 4.0, Scale::Linear, ""),
    ("air", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("output", 0.0, 10.0, 6.0, Scale::Linear, ""),
    ("meter", 0.0, 2.0, 0.0, Scale::Stepped, ""),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bad-hg2.name",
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
    let mut s = NodeSchema::new("plugin:bad-hg2", 1);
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
fn settings(k: &[f32; 11]) -> Hg2Settings {
    Hg2Settings {
        trim_db: [f64::from(k[0]), f64::from(k[1])],
        sat_on: k[2].round() >= 1.0,
        saturation: f64::from(k[3]) / 10.0,
        sat_freq: match k[4].round() as i32 {
            0 => SatFreq::Low,
            2 => SatFreq::High,
            _ => SatFreq::Flat,
        },
        alt: k[5].round() >= 1.0,
        pentode: f64::from(k[6]) / 10.0,
        triode: f64::from(k[7]) / 10.0,
        air: k[8].round() >= 1.0,
        air_amount: 4.0,
        output: f64::from(k[9]) / 10.0,
    }
}

/// The units on the channels: one per stereo pair (or a mono one)
struct Hg2Processor {
    units: Vec<Hg2>,
    channels: usize,
    knobs: [f32; 11],
}

impl std::fmt::Debug for Hg2Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hg2Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Hg2Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Hg2::reset),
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

impl Processor for Hg2Processor {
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
            // The dials move at the grid, or at the next event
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
            let values = [first.vu_db(0) as f32, first.vu_db(1) as f32];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, Hg2::latency)
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Hg2::reset);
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
    let mut knobs = [0.0f32; 11];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    while left > 0 {
        let width = left.min(2);
        units.push(Hg2::new(rate, width));
        left -= width;
    }
    let mut p = Hg2Processor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
