//! Restoration: two repair tools of the swh set (Steve Harris), grouped in one unit with a selector, as its two modes:
//! `declip` (Declipper, the waveshaper of `declip_1195.xml`) and `dc` (DC Offset Remover, the high-pass of
//! `dc_remove_1207.xml`). Ported from their C in `legado/plugins/LadspaEffect/swh/ladspa/` (the plugins' own code, read
//! there; the swh plugins are GPL, as their metadata says: "copyright GPL"). Distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per side (the two sides are one mono plugin each, with no link between them):
//! - Declip: a memoryless curve. Within ±0.8 the sample passes unchanged; beyond it the curve bends to ±1 with a
//!   rational law (`1 - 0.04 / (x - 0.6)` for x above 0.8, and its mirror below), continuous at 0.8 and never past
//!   ±1, so a hard-clipped peak is rounded off instead of cut. No state, no latency.
//! - DC: a first-order high-pass with a zero at DC, `y[n] = p y[n-1] + x[n] - x[n-1]`, the original's constant
//!   `p = 0.999` per sample at 48 kHz. Its cutoff is about 7.6 Hz at 48 kHz.
//!
//! Departures from the C (the A/B proves the rest, at 48 kHz where the original is defined):
//!  - the DC pole is set by the rate, `p = 0.999^(48000 / rate)`, so the cutoff is the same in Hz at 44.1, 48 or 96 kHz
//!    (the C's pole is per sample: its cutoff doubled at 96 kHz and fell at 44.1 kHz);
//!  - the DC state is flushed to zero below 1e-30, so a long silence after a signal does not sit in the denormal range
//!    (where a processor stalls); the flush is far under the residue the A/B measures;
//!  - a non-finite input sample (NaN, an infinity) is taken as silence by the DC remover: the C would keep the NaN in
//!    its memory and silence the side until the unit is reset. Finite input is unchanged, so the A/B does not reach it.
//!    The declipper does the same with a non-finite sample (the C passes the NaN on, and it would reach the mixer).
//!
//! Defaults: the mode defaults to `declip`. A repair box that leaves clean audio alone is the right default, so
//! "audible at defaults" does not apply to this unit by design: on material within ±0.8 the declipper is a pass-through,
//! and it is heard on the hot peaks it repairs; the DC remover is heard on material with an offset.
//!
//! Neither mode has a parameter: the unit's only state is the choice `mode` (`declip`, `dc`; `declip`). The sides are
//! processed as the C does, in single precision. No meters, no live frame. Latency 0 in both modes.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, Value};

use crate::effect::{Effect, EffectProcessor, no_ports};

pub const ID: &str = "restoration";

/// The unit's modes, the two plugins of the set
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Declip,
    Dc,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Declip, Mode::Dc];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Declip => "declip",
            Mode::Dc => "dc",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 2] = ["declip", "dc"];

/// The declipper's constants, as the C defines them (float, `MAX_AMP` 1, `CLIP` 0.8)
const MAX_AMP: f32 = 1.0;
const CLIP: f32 = 0.8;
const CLIP_A: f32 = (MAX_AMP - CLIP) * (MAX_AMP - CLIP);
const CLIP_B: f32 = MAX_AMP - 2.0 * CLIP;

/// The DC remover's pole at the original's rate, and the rate it is defined at
const POLE_RATE: f64 = 48_000.0;
const POLE_AT_48K: f64 = 0.999;
/// Below this the DC state is flushed to zero (denormals stall a processor)
const FLUSH: f32 = 1e-30;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.restoration.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![NodeSchema::new("plugin:restoration", 1).field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Declip.key()))]
}

/// Declipper's curve (the C's `runDeclip`, in single precision)
pub fn declip(x: f32) -> f32 {
    // a NaN or an infinity comes out as silence (the C would pass the NaN on)
    let x = if x.is_finite() { x } else { 0.0 };
    if x < CLIP && x > -CLIP {
        x
    } else if x > 0.0 {
        MAX_AMP - (CLIP_A / (CLIP_B + x))
    } else {
        -(MAX_AMP - (CLIP_A / (CLIP_B - x)))
    }
}

/// The DC remover's step for one side (the C's `runDcRemove`): `otm1 = p * otm1 + x - itm1; itm1 = x`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Side {
    itm1: f32,
    otm1: f32,
}

impl Side {
    fn step(&mut self, pole: f32, x: f32) -> f32 {
        // a NaN or an infinity passes as silence: once in the memory it would stay there and silence the side for good
        let x = if x.is_finite() { x } else { 0.0 };
        self.otm1 = pole * self.otm1 + x - self.itm1;
        self.itm1 = x;
        if self.otm1.abs() < FLUSH {
            self.otm1 = 0.0;
        }
        self.otm1
    }
}

/// The DC pole for a sample rate: the original's cutoff in Hz at any rate
pub fn dc_pole(rate: u32) -> f32 {
    POLE_AT_48K.powf(POLE_RATE / f64::from(rate)) as f32
}

struct Restoration {
    mode: Mode,
    pole: f32,
    sides: [Side; 2],
}

impl Effect for Restoration {
    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        match self.mode {
            Mode::Declip => {
                for frame in frames.iter_mut() {
                    frame[0] = declip(frame[0]);
                    frame[1] = declip(frame[1]);
                }
            }
            Mode::Dc => {
                for frame in frames.iter_mut() {
                    frame[0] = self.sides[0].step(self.pole, frame[0]);
                    frame[1] = self.sides[1].step(self.pole, frame[1]);
                }
            }
        }
    }

    fn reset(&mut self) {
        self.sides = [Side::default(); 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.sides = old.sides;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let pole = dc_pole(cx.spec.sample_rate);
    EffectProcessor::build(cx, || Ok(Restoration { mode, pole, sides: [Side::default(); 2] }))
}
