//! UREI 1176LN Peak Limiter (`lm_dsp::analog::urei1176`): its front panel's INPUT, OUTPUT, ATTACK (with its "OFF",
//! the GR disable switch on R55), RELEASE, the RATIO buttons and the METER buttons; the 1176SA's link on a stereo
//! channel.
//!
//! State, version 2: `input`, `output` (0–50 as the knobs turn, left to right; the dials read the INPUT's attenuation,
//! 48 dB at 4 to 0 full clockwise, off under 2, the stop; 25, twelve o'clock), `attack` (0 OFF, 1 to 7, 7
//! fastest; 4), `release` (1 to 7, 7 fastest; 4), `ratio` (0 4:1, 1 8:1, 2 12:1, 3 20:1, 4 all buttons in; 0), `meter`
//! (0 GR, 1 +8, 2 +4, 3 OFF; 0), `link` (switch, on); fields `unit` (the instance's unit, drawn when it is inserted)
//! and `reference` (the reference unit instead, every part at its value; off). Version 1 had `economy` (the circuits
//! linearized): the unit now plays its equations only (the circuits are lm-dsp's reference), and it goes.
//!
//! The unit as it is: no pad (a line amplifier with up to 45 dB of gain; at twelve o'clock on both knobs about
//! [`NOON_GAIN_DB`]). A mono channel is one unit; a stereo one a pair on the 1176SA; more channels, pairs and a last
//! unit.
//!
//! The window's live frame, for each of two channels: the gain reduction its meter reads (dB) and its output's
//! mean square since the last frame (the VU's drive), four little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::urei1176::{Ratio, Urei1176, Urei1176Settings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "urei1176";

/// dB: the reference unit's gain below its threshold with both knobs at twelve o'clock (`tests/urei1176.rs`)
pub const NOON_GAIN_DB: f64 = -0.45;

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 7] = [
    ("input", 0.0, 50.0, 25.0, Scale::Linear, ""),
    ("output", 0.0, 50.0, 25.0, Scale::Linear, ""),
    ("attack", 0.0, 7.0, 4.0, Scale::Linear, ""),
    ("release", 1.0, 7.0, 4.0, Scale::Linear, ""),
    ("ratio", 0.0, 4.0, 0.0, Scale::Stepped, ""),
    ("meter", 0.0, 3.0, 0.0, Scale::Stepped, ""),
    ("link", 0.0, 1.0, 1.0, Scale::Stepped, ""),
];
const INPUT: usize = 0;
const OUTPUT: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const RATIO: usize = 4;
const LINK: usize = 6;
/// ATTACK below this is at its "OFF" detent
const ATTACK_OFF: f32 = 0.5;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.urei1176.name",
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
    let mut s = NodeSchema::new("plugin:urei1176", 2).upgrade(1, upgrade_1);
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
struct Urei1176Processor {
    units: Vec<Urei1176>,
    channels: usize,
    knobs: [f32; 7],
    /// The display's sums since its last frame: each of two channels' squares, and the count
    squares: [f64; 2],
    count: usize,
    /// Whose units these are: the unit's seed (`None`: the reference units)
    unit: Option<u64>,
}

impl std::fmt::Debug for Urei1176Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Urei1176Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

/// The settings the knobs make
fn settings(k: &[f32; 7]) -> Urei1176Settings {
    let ratio = match k[RATIO].round() as i64 {
        0 => Ratio::Four,
        1 => Ratio::Eight,
        2 => Ratio::Twelve,
        3 => Ratio::Twenty,
        _ => Ratio::All,
    };
    Urei1176Settings {
        input: f64::from(k[INPUT]),
        output: f64::from(k[OUTPUT]),
        attack: f64::from(k[ATTACK]).max(1.0),
        release: f64::from(k[RELEASE]),
        ratio,
        off: k[ATTACK] < ATTACK_OFF,
        link: k[LINK] >= 0.5,
    }
}

impl Urei1176Processor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Urei1176::reset),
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

impl Processor for Urei1176Processor {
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
            // The pots and buttons move at the grid, or at the next event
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
            let first = &self.units[0];
            let reductions = [first.reduction(0), first.reduction(first.channels() - 1)];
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
        self.units.iter_mut().for_each(Urei1176::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels || old.unit != self.unit {
            return Adopted::No;
        }
        // The same units: their live state (the control line's charge with it)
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
        // Each pair its own units
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(Urei1176::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Urei1176Processor { units, channels, knobs, squares: [0.0; 2], count: 0, unit };
    p.apply();
    Ok(Box::new(p))
}
