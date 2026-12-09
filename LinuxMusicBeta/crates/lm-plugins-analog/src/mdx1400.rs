//! Behringer AUTOCOM PRO MDX1400 (`lm_dsp::analog::mdx1400`): both channels' controls as on the unit, and COUPLE.
//!
//! State, version 1, each control once per channel (the key ends in 1 or 2): `expThreshold` (-46 (OFF)–+10 dB; OFF),
//! `expSlow` (the expander's RELEASE switch: slow; off), `threshold` (-40–+20 dB; 0), `ratio` (0–1 over the dial's
//! marks 1, 1.5, 2, 2.5, 5, 8, infinity: 1:1 to infinity:1; 0.33), `interactive` (on), `scFilter` (off), `attack`
//! (0–1: 0.1 to 200 ms; 0.4), `release` (0–1: 0.05 to 4 s; 0.5), `auto` (off), `output` (-20–+20 dB; 0), `process`
//! (the enhancer, 0–6; 0), `engaged` (IN/OUT; on), `ioMeter` (the level LEDs: off the input, on the output; off). And
//! `couple` (off).
//!
//! A stereo channel is the unit's two; a mono one its channel 1; more channels, more units.
//!
//! The window's live frame, for each of the two channels: the expander's - and + LEDs (1 lit), the gain reduction
//! (dB), the input's and the output's level (dBu): ten little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::mdx1400::{ChannelSettings, Mdx1400, Settings};
use lm_dsp::math::pow;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "mdx1400";

/// Each channel's controls: key (without the channel), min, max, default, scale, unit
const PER: [(&str, f64, f64, f64, Scale, &str); 13] = [
    ("expThreshold", -46.0, 10.0, -46.0, Scale::Linear, "dB"),
    ("expSlow", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("threshold", -40.0, 20.0, 0.0, Scale::Linear, "dB"),
    ("ratio", 0.0, 1.0, 0.33, Scale::Linear, ""),
    ("interactive", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("scFilter", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("attack", 0.0, 1.0, 0.4, Scale::Linear, ""),
    ("release", 0.0, 1.0, 0.5, Scale::Linear, ""),
    ("auto", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("output", -20.0, 20.0, 0.0, Scale::Linear, "dB"),
    ("process", 0.0, 6.0, 0.0, Scale::Linear, ""),
    ("engaged", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("ioMeter", 0.0, 1.0, 0.0, Scale::Stepped, ""),
];

/// The parameters' keys: channel 1's, channel 2's, COUPLE
pub const KEYS: [&str; 27] = [
    "expThreshold1",
    "expSlow1",
    "threshold1",
    "ratio1",
    "interactive1",
    "scFilter1",
    "attack1",
    "release1",
    "auto1",
    "output1",
    "process1",
    "engaged1",
    "ioMeter1",
    "expThreshold2",
    "expSlow2",
    "threshold2",
    "ratio2",
    "interactive2",
    "scFilter2",
    "attack2",
    "release2",
    "auto2",
    "output2",
    "process2",
    "engaged2",
    "ioMeter2",
    "couple",
];

/// The dials' marks, evenly round them: RATIO's n, ATTACK's seconds, RELEASE's seconds
pub const RATIO_MARKS: [f64; 7] = [1.0, 1.5, 2.0, 2.5, 5.0, 8.0, f64::INFINITY];
pub const ATTACK_MARKS: [f64; 6] = [0.0001, 0.001, 0.01, 0.05, 0.1, 0.2];
pub const RELEASE_MARKS: [f64; 6] = [0.05, 0.3, 0.5, 1.0, 2.0, 4.0];

/// A dial's value at its position (0 to 1): between its marks, on a log scale
pub fn dial(marks: &[f64], position: f64) -> f64 {
    let p = position.clamp(0.0, 1.0) * (marks.len() - 1) as f64;
    let i = (p as usize).min(marks.len() - 2);
    let f = p - i as f64;
    let (a, b) = (marks[i], marks[i + 1]);
    if b.is_infinite() {
        // (the last stretch to infinity: the ratio's n going as 1 / (1 - f) times its last mark)
        if f >= 1.0 { f64::INFINITY } else { a / (1.0 - f) }
    } else {
        a * pow(b / a, f)
    }
}

fn param(i: usize) -> (&'static str, f64, f64, f64, Scale, &'static str) {
    if i == 2 * PER.len() {
        return (KEYS[i], 0.0, 1.0, 0.0, Scale::Stepped, "");
    }
    let (_, min, max, def, scale, unit) = PER[i % PER.len()];
    (KEYS[i], min, max, def, scale, unit)
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.mdx1400.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 40 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:mdx1400", 1);
    for i in 0..KEYS.len() {
        let (key, min, max, def, scale, unit) = param(i);
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

fn settings(k: &[f32; 27]) -> Settings {
    let channel = |c: usize| {
        let k = &k[13 * c..13 * (c + 1)];
        let v = |i: usize| f64::from(k[i]);
        ChannelSettings {
            exp_threshold: v(0),
            exp_slow: v(1) >= 0.5,
            threshold: v(2),
            ratio: dial(&RATIO_MARKS, v(3)),
            interactive: v(4) >= 0.5,
            sc_filter: v(5) >= 0.5,
            attack: dial(&ATTACK_MARKS, v(6)),
            release: dial(&RELEASE_MARKS, v(7)),
            auto: v(8) >= 0.5,
            output_db: v(9),
            process: v(10),
            engaged: v(11) >= 0.5,
        }
    };
    Settings { channels: [channel(0), channel(1)], couple: k[26] >= 0.5 }
}

struct Mdx1400Processor {
    units: Vec<Mdx1400>,
    channels: usize,
    knobs: [f32; 27],
}

impl std::fmt::Debug for Mdx1400Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mdx1400Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Mdx1400Processor {
    fn apply(&mut self) {
        let s = settings(&self.knobs);
        for unit in &mut self.units {
            unit.set(&s);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() && (index as usize) < KEYS.len() => {
                let (_, min, max, ..) = param(index as usize);
                self.knobs[index as usize] = value.clamp(min as f32, max as f32);
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Mdx1400::reset),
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

impl Processor for Mdx1400Processor {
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
        let mut values = [0.0f32; 10];
        for c in 0..2 {
            let m = self.units[0].take_meters(c);
            values[5 * c] = if m.under { 1.0 } else { 0.0 };
            values[5 * c + 1] = if m.over { 1.0 } else { 0.0 };
            values[5 * c + 2] = m.reduction as f32;
            values[5 * c + 3] = m.input_dbu as f32;
            values[5 * c + 4] = m.output_dbu as f32;
        }
        for unit in self.units.iter_mut().skip(1) {
            unit.take_meters(0);
            unit.take_meters(1);
        }
        if let Some(writer) = cx.display.as_mut() {
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Mdx1400::reset);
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
    let mut knobs = [0.0f32; 27];
    for (k, key) in knobs.iter_mut().zip(KEYS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..channels.div_ceil(2)).map(|_| Mdx1400::new(rate)).collect();
    let mut p = Mdx1400Processor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
