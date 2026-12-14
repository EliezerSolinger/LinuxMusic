//! Calf Multiband Enhancer: the signal split into four bands by a crossover, each band given a stereo base (how far
//! its sides are pushed apart), a harmonic drive (a saturation curve blended between its two halves), and a solo
//! switch; the bands are summed and multiplied by Output Gain. Ported from Calf's `MultibandEnhancer`
//! (`modules_tools.cpp`, `multibandenhancer_audio_module`, by Markus Schmidt; the crossover from `audio_fx.cpp`, class
//! `crossover`; the saturation curve from `audio_fx.cpp`, `tap_distortion`; the meters from `calf/plugin_tools.h`;
//! parameters from `metadata.cpp`, the defaults and ranges as they are).
//!
//! Signal path, per sample, as the original has it: each side is multiplied by Input Gain and goes into the crossover
//! (Split 1/2, 2/3, 3/4; each band is the low-pass of the split above it times the high-pass of the split below it;
//! Filter Mode chooses LR4 or LR8, the default LR8). For each band, in order: the band's two sides are pushed apart by
//! its Base (a negative base is halved first, as the original does; the two sides are then divided by a compensation
//! for the loudness); if the band is heard (Solo: while any band is soloed only the soloed ones are, and the others
//! are not run), its Harmonics above zero run the sides through the band's saturation curve (Blend Harmonics sets how
//! far its two halves are mixed; the curve's output is a high-pass difference, so a steady level does not pass), and
//! both sides are divided by 1 + Harmonics x 0.075 (the saturation's compensation). The bands are summed, and both
//! sides are multiplied by Output Gain.
//!
//! The curve runs at twice the rate (once above 96 kHz) through the resampler of `primitives.rs`. Calf's unit reports no
//! latency, and neither does this port. The unit's global Bypass switch is not ported (the rack bypasses), and the
//! goniometer buffers Calf keeps for its phase graphs (display only, no sound) are not: the face's phase graphs stay
//! empty, as the other units' graphs do.
//!
//! Filter Mode is a choice field (`lr4` or `lr8`), read at the build: a change takes a new unit. Solo is a switch per
//! band (a stepped parameter).
//!
//! The settings: Calf runs its `params_changed` once per run of its host (the renderer of `tools/ladspa-ab` and the
//! rack's bench both run 256-frame blocks), and its crossover follows the split frequencies through that. This port
//! does the same on a 256-frame grid counted from the build, as the Multiband Gate port does; a reset starts the grid
//! again.
//!
//! Departures from the original, all outside what the A/B measures on normal material (they are the rack's, or a
//! run-away the original hides):
//! - each band's curve takes its Blend and Harmonics at the start of every piece (cached, so an unchanged setting
//!   costs nothing), not only at the run: a change inside a run takes effect where it falls, as the rack's events do;
//! - a band beyond `RUN_AWAY` (the memories of the crossover running away after a split moved) clears the crossover
//!   and is silent for that sample, and a curve that overflows is silent and cleared: Calf's host zeroes such blocks,
//!   but leaves the memories to overflow, and the rack needs finite audio;
//! - a reset rebuilds the crossover as new (its splits are set by the next run, as on a new unit), since the splits'
//!   clamps make a second setting move them, and a mono channel's silent warm-up is a run of its own.
//!
//! Mono (a last odd channel): the bands' Base pushes the two sides apart, so it rests at 0 on a mono channel (its
//! compensation then stays at rest too); the two sides are alike on one signal, as the unit's sides are independent
//! otherwise.
//!
//! Meters (the live frame): Calf's output parameters in their order: the peaks of In L, In R, Out L, Out R (falling 20
//! dB a second), then their clip lights (three samples over 0 dBFS, fading). In is the input after Input Gain, as the
//! original meters it. Eight little-endian `f32`: the four levels, then the four clip flags (0 or 1), in that order.
//! The values are those after the last sample of the piece, before they age, as Calf writes them.
//!
//! Calf's copyright (the source file, `modules_tools.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen. LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{CROSSOVER_BANDS, Crossover, TapDistortion, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-multibandenhancer";

/// The bands (Calf's four strips)
const BANDS: usize = CROSSOVER_BANDS;
/// Calf's `params_changed` runs once per run of 256 frames (the reference's blocks, and the rack's)
const RUN: u64 = 256;
/// The live frame: 4 levels, then 4 clip flags
pub const FRAME_BYTES: usize = 8 * 4;
/// The guard on the crossover's memories: a band beyond this is a run-away of the filters (a split moved under them),
/// not material. Normal material stays under about 1e3 (the input times Input Gain, the bands' sum and the curves'
/// peaks); the original runs away the same way on such moves and then overflows, which its host hides by zeroing the
/// block. Here the memories are cleared and the sample is silent instead (see `sample`)
const RUN_AWAY: f32 = 1.0e6;

/// The knobs, in the order of the schema's params (Calf's port order, the meters and the choice field left out)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const FREQ: [usize; 3] = [2, 3, 4];
/// Per band: Base (5..8), Harmonics (9..12), Blend Harmonics (13..16), Solo (17..20)
const BASE: usize = 5;
const DRIVE: usize = 9;
const BLEND: usize = 13;
const SOLO: usize = 17;
const KNOBS: usize = 21;
const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "freq0",
    "freq1",
    "freq2",
    "base0",
    "base1",
    "base2",
    "base3",
    "drive0",
    "drive1",
    "drive2",
    "drive3",
    "blend0",
    "blend1",
    "blend2",
    "blend3",
    "solo0",
    "solo1",
    "solo2",
    "solo3",
];
const MODE_KEYS: [&str; 2] = ["lr4", "lr8"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-multibandenhancer.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Output Gain (64) over four bands, each at the run-away guard (see RUN_AWAY) at most: the bands' sum is not flat
    tests: TestHints { max_level: 64.0 * 4.0 * RUN_AWAY, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:calf-multibandenhancer", 1)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[FREQ[0]], 10.0, 20_000.0, 100.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[1]], 10.0, 20_000.0, 750.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[2]], 10.0, 20_000.0, 5000.0).scale(Scale::Log).unit("Hz"));
    // (in the order of `KEYS`: the schema's index is the knob's, the events of a sweep come by that index)
    for b in 0..BANDS {
        schema = schema.param(ParamSpec::new(KEYS[BASE + b], -1.0, 1.0, 0.0));
    }
    for b in 0..BANDS {
        schema = schema.param(ParamSpec::new(KEYS[DRIVE + b], 0.0, 10.0, 0.0));
    }
    for b in 0..BANDS {
        schema = schema.param(ParamSpec::new(KEYS[BLEND + b], -10.0, 10.0, 0.0));
    }
    for b in 0..BANDS {
        schema = schema.param(ParamSpec::new(KEYS[SOLO + b], 0.0, 1.0, 0.0).scale(Scale::Stepped));
    }
    schema = schema.field(FieldSpec::choice("mode", &MODE_KEYS, "lr8"));
    vec![schema]
}

fn mode_from_key(key: &str) -> Option<u8> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

struct MultibandEnhancer {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// The crossover's mode from the field: 0 LR4, 1 LR8
    mode: u8,
    crossover: Crossover,
    /// [band][side]: the saturation curve of each band's left and right side
    dist: [[TapDistortion; 2]; BANDS],
    solo: [bool; BANDS],
    no_solo: bool,
    /// In L, In R, Out L, Out R
    meters: [Vumeter; 4],
    /// The live frame's values as the last sample left them, before the meters age
    shown: [f32; 8],
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl MultibandEnhancer {
    fn new(knobs: Knobs<KNOBS>, mode: u8, rate: u32) -> MultibandEnhancer {
        let mut dist: [[TapDistortion; 2]; BANDS] = Default::default();
        for d in dist.iter_mut().flatten() {
            d.set_sample_rate(rate);
        }
        let unit = MultibandEnhancer {
            knobs,
            rate,
            mode,
            crossover: Crossover::new(rate),
            dist,
            solo: [false; BANDS],
            no_solo: true,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            shown: [0.0; 8],
            pos: 0,
        };
        // (no settings yet: Calf's activate sets none, and its first params_changed is the first run's, which
        // `process` makes at frame 0. A second call would run the crossover's clamps again, from the splits it now has)
        unit
    }

    /// Calf's `params_changed`: the solo switches, the crossover's mode and splits, each band's curve
    fn params_changed(&mut self) {
        let k = &self.knobs;
        for b in 0..BANDS {
            self.solo[b] = k.get(SOLO + b) > 0.0;
        }
        self.no_solo = !self.solo.iter().any(|s| *s);
        self.crossover.set_mode(i32::from(self.mode) + 1);
        for (b, index) in FREQ.iter().enumerate() {
            self.crossover.set_filter(b, k.get(*index), false);
        }
        self.update_curves();
    }

    /// Each band's curve takes its blend and harmonics. Calf sets them in `params_changed`, once a run; here they are
    /// also set at the start of each piece (cached: a setting that has not moved costs nothing), so that a change
    /// inside a run takes effect where it falls rather than meeting the coefficients of a drive of zero.
    fn update_curves(&mut self) {
        let k = &self.knobs;
        for b in 0..BANDS {
            let (blend, drive) = (k.get(BLEND + b), k.get(DRIVE + b));
            for d in &mut self.dist[b] {
                d.set_params(blend, drive);
            }
        }
    }

    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let level_in = self.knobs.get(LEVEL_IN);
        let in_l = in_l * level_in;
        let in_r = in_r * level_in;
        self.crossover.process([in_l, in_r]);
        if self.crossover.out.iter().flatten().any(|x| !x.is_finite() || x.abs() > RUN_AWAY) {
            self.crossover.clear_states();
            self.crossover.out = [[0.0; BANDS]; 2];
        }
        let mut out_l = 0.0_f32;
        let mut out_r = 0.0_f32;
        for b in 0..BANDS {
            let l = self.crossover.out[0][b];
            let r = self.crossover.out[1][b];
            // the stereo base (a negative one is halved first), then the loudness compensation
            let mut tmp_l = l;
            let mut tmp_r = r;
            let mut sb = self.knobs.get(BASE + b);
            if sb != 0.0 {
                if sb < 0.0 {
                    sb *= 0.5;
                }
                tmp_l = l + sb * l - sb * r;
                tmp_r = r + sb * r - sb * l;
                // Calf's `(_sb + 1) / 2 + 0.5`: the constant is a double, the sum is stored as a float
                let f = (f64::from((sb + 1.0) / 2.0) + 0.5) as f32;
                tmp_l /= f;
                tmp_r /= f;
            }
            if self.solo[b] || self.no_solo {
                let drive = self.knobs.get(DRIVE + b);
                let (mut left, mut right) = (tmp_l, tmp_r);
                if drive != 0.0 {
                    left = self.dist[b][0].process(tmp_l);
                    right = self.dist[b][1].process(tmp_r);
                    // (a curve overflowing on a run-away input: silent, and its memories cleared)
                    if !left.is_finite() || !right.is_finite() {
                        self.dist[b][0].clear_state();
                        self.dist[b][1].clear_state();
                        left = 0.0;
                        right = 0.0;
                    }
                }
                // (Calf divides by `1 + drive * 0.075`, a double: the quotient is taken in double, then stored)
                let div = 1.0 + f64::from(drive) * 0.075;
                left = (f64::from(left) / div) as f32;
                right = (f64::from(right) / div) as f32;
                out_l += left;
                out_r += right;
            }
        }
        let level_out = self.knobs.get(LEVEL_OUT);
        out_l *= level_out;
        out_r *= level_out;
        let values = [in_l, in_r, out_l, out_r];
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        [out_l, out_r]
    }
}

impl Effect for MultibandEnhancer {
    /// Calf's stereo base sets the two sides apart: on a mono channel it rests
    const MONO_REST: &'static [(usize, f32)] = &[(BASE, 0.0), (BASE + 1, 0.0), (BASE + 2, 0.0), (BASE + 3, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update_curves();
        for frame in frames.iter_mut() {
            if self.pos % RUN == 0 {
                self.params_changed();
            }
            self.pos += 1;
            *frame = self.sample(frame[0], frame[1]);
        }
        // Calf writes the meters' values as they stand after the last sample, then ages them
        for i in 0..4 {
            self.shown[i] = self.meters[i].level;
            self.shown[4 + i] = if self.meters[i].clip > 0.0 { 1.0 } else { 0.0 };
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// Calf's `activate` and `meters.init`: the memories and the meters start at rest, and the crossover is as new,
    /// its splits to be set by the next run's `params_changed` (the clamps of the splits make that a first setting,
    /// not a second one: a mono channel's silent warm-up is a run of its own, and the audio after it starts as a
    /// stereo one does)
    fn reset(&mut self) {
        self.crossover = Crossover::new(self.rate);
        for d in self.dist.iter_mut().flatten() {
            d.clear_state();
        }
        self.meters = [Vumeter::new(1.0, f64::from(self.rate)); 4];
        self.shown = [0.0; 8];
        self.pos = 0;
    }

    /// The crossover, the curves and the meters go on where they were
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.crossover = old.crossover;
        self.dist = old.dist.clone();
        self.solo = old.solo;
        self.no_solo = old.no_solo;
        self.meters = old.meters;
        self.shown = old.shown;
        self.pos = old.pos;
        true
    }

    /// The live frame: In L, In R, Out L, Out R, then their clip lights in the same order
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", mode_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(MultibandEnhancer::new(knobs, mode, rate)))
}
