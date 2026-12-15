//! Manley SLAM! (`lm_dsp::analog::manley_slam`): the stereo limiter as its front panel has it: INPUT, OUTPUT, the ELOP and
//! FET thresholds, SC HZ, ATTACK, RELEASE (with CLIP), STEREO LINK, LIMIT, and the meter's selector.
//!
//! State, version 1 (the dials' positions). Two control sections, as the front panel has: the LEFT (`input`, `output`,
//! `elop`, `fet`, `sc`, `attack`, `release`, `limit`) and the RIGHT (the same keys with `_r`). In each: `input` (-20 to
//! +20 dB; 0, unity), `output` (-20 to +20 dB; 0), `elop` (the OPTO threshold knob, 0–10, 10 fully clockwise: out),
//! `fet` (the FET threshold knob, 0–10; 10), `sc` (SC HZ: 0 FLAT, 1 100, 2 200; 0), `attack` (ATTACK: 0 VF, 1 F, 2 M;
//! 1), `release` (RELEASE: 0 to 9 fastest (10 ms) to slowest (2 s), 10 CLIP; 4), `limit` (LIMIT LEFT or RIGHT: 1 engaged; 1). Then
//! `link` (0 DUAL MONO, 1 STEREO LINK: the left section alone on the sum, the factory jumper; 2 BOTH & EXT; 1) and
//! `meter` (the LED's switch: 0 PEAK, 1 GR; 0: the face's, no effect on the sound).
//!
//! The unit is stereo: the two channels are one unit; an odd channel count adds a mono unit.
//!
//! The window's live frame: for each channel (left, right) the ELOP's gain reduction (dB), the FET's (dB) and the
//! output's peak (dBu of a sine), six little-endian `f32` (24 bytes).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::manley_slam::{
    ATTACK_MARKS, CLIP_RELEASE, Link, ManleySlam, ManleySlamSettings, SC_MARKS, threshold_dbu,
};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "manley-slam";

/// The parameters: key, min, max, default, scale, unit. The first eight are the LEFT section, the next eight the RIGHT.
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 18] = [
    ("input", -20.0, 20.0, 0.0, Scale::Linear, ""),
    ("output", -20.0, 20.0, 0.0, Scale::Linear, ""),
    ("elop", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("fet", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("sc", 0.0, 2.0, 0.0, Scale::Stepped, ""),
    ("attack", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("release", 0.0, 10.0, 4.0, Scale::Stepped, ""),
    ("limit", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("input_r", -20.0, 20.0, 0.0, Scale::Linear, ""),
    ("output_r", -20.0, 20.0, 0.0, Scale::Linear, ""),
    ("elop_r", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("fet_r", 0.0, 10.0, 10.0, Scale::Linear, ""),
    ("sc_r", 0.0, 2.0, 0.0, Scale::Stepped, ""),
    ("attack_r", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("release_r", 0.0, 10.0, 4.0, Scale::Stepped, ""),
    ("limit_r", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("link", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("meter", 0.0, 1.0, 0.0, Scale::Stepped, ""),
];

/// The parameters of one control section, from the first index of its eight
const SECTION: usize = 8;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.manley-slam.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 24 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:manley-slam", 3);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

/// The settings the dials make: the two sections (LEFT, RIGHT) and the link
fn settings(k: &[f32; 18]) -> ([ManleySlamSettings; 2], Link) {
    let section = |o: usize| ManleySlamSettings {
        input_db: f64::from(k[o]),
        output_db: f64::from(k[o + 1]),
        elop_dbu: threshold_dbu(f64::from(k[o + 2])),
        fet_dbu: threshold_dbu(f64::from(k[o + 3])),
        sc_hz: SC_MARKS[(k[o + 4].round() as usize).min(2)],
        fet_attack_s: ATTACK_MARKS[(k[o + 5].round() as usize).min(2)],
        release: (k[o + 6].round() as usize).min(CLIP_RELEASE),
        limit: k[o + 7] >= 0.5,
    };
    let link = match k[16].round() as i32 {
        0 => Link::DualMono,
        2 => Link::BothExt,
        _ => Link::Stereo,
    };
    ([section(0), section(SECTION)], link)
}

/// The units on the channels: one stereo unit per pair (a mono unit for an odd channel)
struct ManleySlamProcessor {
    units: Vec<ManleySlam>,
    channels: usize,
    knobs: [f32; 18],
}

impl std::fmt::Debug for ManleySlamProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManleySlamProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl ManleySlamProcessor {
    fn apply(&mut self) {
        let (sections, link) = settings(&self.knobs);
        for unit in &mut self.units {
            unit.set(&sections, link);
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(ManleySlam::reset),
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

impl Processor for ManleySlamProcessor {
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
            let values = [
                first.reduction_elop(0) as f32,
                first.reduction_fet(0) as f32,
                first.out_peak_dbu(0) as f32,
                first.reduction_elop(1) as f32,
                first.reduction_fet(1) as f32,
                first.out_peak_dbu(1) as f32,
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
        0
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(ManleySlam::reset);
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
    let mut knobs = [0.0f32; 18];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    while left > 0 {
        let width = left.min(2);
        units.push(ManleySlam::new(rate, None, width));
        left -= width;
    }
    let mut p = ManleySlamProcessor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
