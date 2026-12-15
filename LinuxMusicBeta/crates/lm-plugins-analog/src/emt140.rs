//! EMT 140 plate reverberator (`lm_dsp::analog::emt140`): the damper (the remote control's reverberation time), the
//! driver amplifier's and the pickups' preamplifier's gains, and the program's mix.
//!
//! State, version 2: `lowLatency` ("off"; "on" keeps a third of the plate's modes, `Emt140::with_low_latency`) and `decay` (the damper's setting: 1–5 s at 500 Hz; 2.5), `drive`, `level` (dB, -12–+12; 0), `mix`
//! (0 dry – 1 the plate alone, as the unit gives it; 1).
//!
//! The damper moves as the remote's motor moves it: the reverberation time follows the setting at 1.5 s per second.
//! A channel pair is one plate (its driver fed with both channels, its two pickups the pair: the 140 ST); a mono
//! channel hears the first pickup.
//!
//! The window's live frame: the damper's reverberation time now (s), one little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::emt140::Emt140;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use crate::lowlat;
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "emt140";

const PARAMS: [(&str, f64, f64, f64, &str); 4] = [
    ("decay", 1.0, 5.0, 2.5, "s"),
    ("drive", -12.0, 12.0, 0.0, "dB"),
    ("level", -12.0, 12.0, 0.0, "dB"),
    ("mix", 0.0, 1.0, 1.0, ""),
];

/// The damper's motor (s of reverberation time per s)
const MOTOR: f64 = 1.5;
/// The plate's modes are set again when the damper has moved this far (s)
const STEP: f64 = 0.02;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.emt140.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 4 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:emt140", 2).upgrade(1, lowlat::upgrade);
    for (key, min, max, def, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(Scale::Linear);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(lowlat::field())]
}

struct Emt140Processor {
    plates: Vec<Emt140>,
    channels: usize,
    knobs: [f32; 4],
    /// The damper where the motor has it, and where the plates' modes were last set
    damper: f64,
    set: f64,
    rate: f64,
    /// Samples to the motor's next step (it steps on a grid of its own, whatever the blocks)
    to_step: usize,
    low_latency: bool,
    /// The plates of the processor this one took over from in the other mode, ringing out under the new ones' for
    /// `fade_left` samples (the wet crossfades over `fade_total`)
    old: Vec<Emt140>,
    fade_left: usize,
    fade_total: usize,
}

impl std::fmt::Debug for Emt140Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emt140Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Emt140Processor {
    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let Some(k) = self.knobs.get_mut(index as usize) {
                    let (min, max) = (PARAMS[index as usize].1 as f32, PARAMS[index as usize].2 as f32);
                    *k = value.clamp(min, max);
                }
            }
            EventKind::AllSoundOff => self.plates.iter_mut().for_each(Emt140::reset),
            _ => {}
        }
    }
}

impl Emt140Processor {
    /// The motor's step: the damper toward its setting, the plates' modes set again when it has moved far enough
    fn step_motor(&mut self) {
        let target = f64::from(self.knobs[0]);
        let travel = MOTOR * GRID as f64 / self.rate;
        self.damper += (target - self.damper).clamp(-travel, travel);
        if (self.damper - self.set).abs() >= STEP || (self.damper == target && self.set != target) {
            for p in &mut self.plates {
                p.set_decay(self.damper);
            }
            self.set = self.damper;
        }
    }
}

/// The motor's grid (samples)
const GRID: usize = 32;

impl Processor for Emt140Processor {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events = cx.events;
        let mut e = 0;
        let db = |v: f32| lm_dsp::math::pow(10.0, f64::from(v) / 20.0);
        for i in 0..frames {
            while e < events.len() && events[e].offset as usize <= i {
                self.event(events[e].kind);
                e += 1;
            }
            if self.to_step == 0 {
                self.step_motor();
                self.to_step = GRID;
            }
            self.to_step -= 1;
            let fading = self.fade_left > 0;
            let (drive, level, mix) = (db(self.knobs[1]), db(self.knobs[2]), f64::from(self.knobs[3]));
            for (k, plate) in self.plates.iter_mut().enumerate() {
                let first = 2 * k;
                let width = (self.channels - first).min(2);
                let mut input = 0.0;
                for c in 0..width {
                    input += f64::from(cx.buffers.in_out(first + c)[i]);
                }
                let (mut l, mut r) = plate.process(drive * input / width as f64);
                if self.fade_left > 0 && k < self.old.len() {
                    let (ol, or) = self.old[k].process(drive * input / width as f64);
                    let new = 1.0 - self.fade_left as f64 / self.fade_total as f64;
                    (l, r) = (ol + (l - ol) * new, or + (r - or) * new);
                }
                for (c, wet) in [l, r].into_iter().enumerate().take(width) {
                    let x = &mut cx.buffers.in_out(first + c)[i];
                    *x = (f64::from(*x) * (1.0 - mix) + mix * level * wet) as f32;
                }
            }
            if fading {
                self.fade_left -= 1;
            }
        }
        for ev in &events[e..] {
            self.event(ev.kind);
        }
        if let Some(writer) = cx.display.as_mut() {
            let v = self.damper as f32;
            writer.write(|frame| {
                frame.fill(0);
                frame[..4].copy_from_slice(&v.to_le_bytes());
            });
        }
    }

    fn reset(&mut self) {
        self.plates.iter_mut().for_each(Emt140::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels {
            return Adopted::No;
        }
        if old.low_latency == self.low_latency {
            std::mem::swap(&mut self.plates, &mut old.plates);
        } else {
            // the modes' sets differ: the old plates ring out under the new ones (silent) for a short crossfade
            std::mem::swap(&mut self.old, &mut old.plates);
            self.fade_left = self.fade_total;
        }
        self.damper = old.damper;
        self.set = old.set;
        self.to_step = old.to_step;
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; 4];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let damper = f64::from(knobs[0]);
    let low_latency = lowlat::read(&view)?;
    let plates = (0..channels.div_ceil(2))
        .map(|_| {
            let mut p = Emt140::with_low_latency(rate, low_latency);
            p.set_decay(damper);
            p
        })
        .collect();
    Ok(Box::new(Emt140Processor {
        plates,
        channels,
        knobs,
        damper,
        set: damper,
        rate,
        to_step: 0,
        low_latency,
        old: Vec::new(),
        fade_left: 0,
        fade_total: ((lowlat::FADE_SECONDS * rate) as usize).max(1),
    }))
}
