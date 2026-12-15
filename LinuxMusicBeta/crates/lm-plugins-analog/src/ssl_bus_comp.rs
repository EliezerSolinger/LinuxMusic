//! SSL 4000 G series stereo bus compressor (`lm_dsp::analog::ssl_bus`): THRESHOLD, RATIO (2, 4, 10), ATTACK (0.1, 0.3, 1,
//! 3, 10, 30 ms), RELEASE (0.1, 0.3, 0.6, 1.2 s, AUTO), MAKE-UP, the Bus+'s sidechain high-pass, STEREO LINK, IN.
//!
//! State, version 1: `threshold` (-15–+10 dBu; 0), `ratio` (the switch, 0–2: 2:1, 4:1, 10:1; 1), `attack` (0–5: 0.1,
//! 0.3, 1, 3, 10, 30 ms; 3), `release` (0–4: 0.1, 0.3, 0.6, 1.2 s, AUTO; 1), `makeup` (-5–+15 dB; 0), `sidechainHp`
//! (0–300 Hz, 0 off; 0), `link` (stereo link; on), `in` (compression in; on); fields `unit` (the instance's unit, drawn
//! when it is inserted) and `reference` (the reference unit instead; off).
//!
//! A mono channel is one compressor; a stereo one the linked pair; more channels, pairs and a last single.
//!
//! The window's live frame, for each of two channels: the gain reduction (dB), the input's and the output's level (dBu,
//! rms) and the threshold LED (1 over): eight little-endian `f32`.

use std::any::Any;

use lm_base::Result;
pub use lm_dsp::analog::ssl_bus::{ATTACK_MARKS, RATIO_MARKS, RELEASE_MARKS};
use lm_dsp::analog::ssl_bus::{Release, SslBus, SslBusSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "ssl-bus-comp";

/// RELEASE's AUTO position
pub const RELEASE_AUTO: usize = 4;

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 8] = [
    ("threshold", -15.0, 10.0, 0.0, Scale::Linear, "dBu"),
    ("ratio", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("attack", 0.0, 5.0, 3.0, Scale::Stepped, ""),
    ("release", 0.0, 4.0, 1.0, Scale::Stepped, ""),
    ("makeup", -5.0, 15.0, 0.0, Scale::Linear, "dB"),
    ("sidechainHp", 0.0, 300.0, 0.0, Scale::Linear, "Hz"),
    ("link", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("in", 0.0, 1.0, 1.0, Scale::Stepped, ""),
];
const N: usize = PARAMS.len();

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.ssl-bus-comp.name",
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
    let mut s = NodeSchema::new("plugin:ssl-bus-comp", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

fn index(x: f32, len: usize) -> usize {
    (x.round().max(0.0) as usize).min(len - 1)
}

fn settings(k: &[f32; N]) -> SslBusSettings {
    let release = index(k[3], RELEASE_AUTO + 1);
    SslBusSettings {
        threshold_dbu: f64::from(k[0]),
        ratio: RATIO_MARKS[index(k[1], RATIO_MARKS.len())],
        attack: ATTACK_MARKS[index(k[2], ATTACK_MARKS.len())],
        release: if release == RELEASE_AUTO { Release::Auto } else { Release::Seconds(RELEASE_MARKS[release]) },
        makeup_db: f64::from(k[4]),
        auto_makeup: false,
        sidechain_hp_hz: f64::from(k[5]),
        link: k[6] >= 0.5,
        bypass: k[7] < 0.5,
    }
}

struct SslBusCompProcessor {
    units: Vec<SslBus>,
    channels: usize,
    knobs: [f32; N],
    /// Whose units these are: the unit's seed (`None`: the reference units)
    unit: Option<u64>,
}

impl std::fmt::Debug for SslBusCompProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SslBusCompProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl SslBusCompProcessor {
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
            EventKind::AllSoundOff => self.units.iter_mut().for_each(SslBus::reset),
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

impl Processor for SslBusCompProcessor {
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
                values[4 * c + 3] = f32::from(u8::from(first.over(ch)));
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
        self.units.iter_mut().for_each(SslBus::reset);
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
    let mut knobs = [0.0f32; N];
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
        units.push(SslBus::new(rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = SslBusCompProcessor { units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}
