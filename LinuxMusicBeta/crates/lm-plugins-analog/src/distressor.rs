//! Empirical Labs Distressor EL8-X (`lm_dsp::analog::distressor`): its four knobs, its three mode buttons and its
//! BYPASS, its two switches.
//!
//! State, version 1: `input`, `attack`, `release`, `output` (the knobs as numbered, 0–10.5; 5), `ratio` (the RATIO
//! button's modes: 0 1:1, 1 2:1, 2 3:1, 3 4:1, 4 6:1, 5 10:1 Opto, 6 20:1, 7 Nuke; 4), the DETECTOR's `detectorHp`,
//! `bandEmphasis` and `link` (off), the AUDIO's `audioHp` (off) and `distortion` (0 clean, 1 Dist 2, 2 Dist 3; 0),
//! `bypass` (off), the EL8-X's `imageLink` and `british` (off).
//!
//! A stereo channel is two units strapped (Link and Image Link work between them); a mono one is one unit (Link alone:
//! its detector sees half, the manual's "pet trick"); more channels, more pairs.
//!
//! The window's live frame: the gain reduction (dB) and the distortion generator's THD (%), the most of the channels:
//! two little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::distressor::{Distortion, Distressor, Ratio, Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "distressor";

/// The parameters: key, min, max, default, scale
const PARAMS: [(&str, f64, f64, f64, Scale); 13] = [
    ("input", 0.0, 10.5, 5.0, Scale::Linear),
    ("attack", 0.0, 10.5, 5.0, Scale::Linear),
    ("release", 0.0, 10.5, 5.0, Scale::Linear),
    ("output", 0.0, 10.5, 5.0, Scale::Linear),
    ("ratio", 0.0, 7.0, 4.0, Scale::Stepped),
    ("detectorHp", 0.0, 1.0, 0.0, Scale::Stepped),
    ("bandEmphasis", 0.0, 1.0, 0.0, Scale::Stepped),
    ("link", 0.0, 1.0, 0.0, Scale::Stepped),
    ("audioHp", 0.0, 1.0, 0.0, Scale::Stepped),
    ("distortion", 0.0, 2.0, 0.0, Scale::Stepped),
    ("bypass", 0.0, 1.0, 0.0, Scale::Stepped),
    ("imageLink", 0.0, 1.0, 0.0, Scale::Stepped),
    ("british", 0.0, 1.0, 0.0, Scale::Stepped),
];

pub const KEYS: [&str; 13] = {
    let mut keys = [""; 13];
    let mut i = 0;
    while i < 13 {
        keys[i] = PARAMS[i].0;
        i += 1;
    }
    keys
};

fn param(i: usize) -> (&'static str, f64, f64, f64, Scale, &'static str) {
    let (key, min, max, def, scale) = PARAMS[i];
    (key, min, max, def, scale, "")
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.distressor.name",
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
    let mut s = NodeSchema::new("plugin:distressor", 1);
    for (key, min, max, def, scale) in PARAMS {
        s = s.param(ParamSpec::new(key, min, max, def).scale(scale));
    }
    vec![s]
}

fn settings(k: &[f32; 13]) -> Settings {
    let v = |i: usize| f64::from(k[i]);
    let on = |i: usize| k[i] >= 0.5;
    Settings {
        input: v(0),
        attack: v(1),
        release: v(2),
        output: v(3),
        ratio: Ratio::ALL[(k[4].round().clamp(0.0, 7.0)) as usize],
        detector_hp: on(5),
        band_emphasis: on(6),
        link: on(7),
        audio_hp: on(8),
        distortion: match k[9].round() as i32 {
            1 => Distortion::Two,
            2 => Distortion::Three,
            _ => Distortion::Clean,
        },
        bypass: on(10),
        image_link: on(11),
        british: on(12),
    }
}

struct DistressorProcessor {
    units: Vec<Distressor>,
    channels: usize,
    knobs: [f32; 13],
}

impl std::fmt::Debug for DistressorProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DistressorProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl DistressorProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Distressor::reset),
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

impl Processor for DistressorProcessor {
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
        // The LEDs: the most of the units' channels
        let (mut reduction, mut thd) = (0.0f64, 0.0f64);
        for unit in &mut self.units {
            for c in 0..2 {
                let m = unit.take_meters(c);
                reduction = reduction.max(m.reduction);
                thd = thd.max(m.thd);
            }
        }
        let values = [reduction as f32, thd as f32];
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
        self.units.iter_mut().for_each(Distressor::reset);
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
    let mut knobs = [0.0f32; 13];
    for (k, key) in knobs.iter_mut().zip(KEYS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..channels.div_ceil(2)).map(|_| Distressor::new(rate)).collect();
    let mut p = DistressorProcessor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
