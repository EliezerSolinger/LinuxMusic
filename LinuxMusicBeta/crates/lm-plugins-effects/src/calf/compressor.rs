//! Calf Compressor: a stereo compressor with a detector (RMS or peak, the two sides averaged or the louder one), an
//! attack and a release, a knee and a ratio, a makeup gain, and a dry/wet mix. Ported from Calf's `Compressor`
//! (`modules_comp.cpp`, `compressor_audio_module`, on the `gain_reduction_audio_module` core of the same file; the
//! meters from `calf/vumeter.h` and `calf/plugin_tools.h`; parameters from `metadata.cpp`).
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample, as the original has it: each side is multiplied by Input (the linear gain); the pair goes
//! through the gain computer, which detects the level (RMS or peak, of the averaged or the louder side, with the
//! attack and release of Calf's envelope), takes its gain from the curve (Threshold, Ratio, Knee), and applies the gain
//! and the Makeup Gain. The output is the compressed pair mixed with the dry input (Mix: 100% is all compressed, 0% all
//! dry; the dry signal is the input before Input).
//!
//! Not ported: the unit's Bypass (the rack's bypass takes its place). The parameters' units are Calf's: the gains are
//! linear factors (Input, Makeup Gain, the Threshold as a linear amplitude), the times are milliseconds, the Ratio is
//! the ratio. The Ratio's top of Calf's knob (its "infinity", the log-with-infinity scale) is not reached: the Ratio
//! runs from 1 to 20 on a log scale, as the schema has it (as the Multiband Compressor does).
//!
//! The settings: Calf runs its `params_changed` at the start of each run of its host (256 frames in the renderer of
//! `tools/ladspa-ab` and in the rack's bench), and the gain computer's curve with it. This port does the same on a
//! 256-frame grid counted from the build. Input and Mix are read at each sample, as the original reads them. Detection
//! and Stereo Link are choice fields, read at the build: a change takes a new unit.
//!
//! Latency: none (the original reports none: the detector has no look-ahead).
//!
//! Meters (the live frame): the peaks of the input (after Input) and the output (falling 20 dB a second), their clip
//! lights (three samples over 0 dBFS, fading), then the gain reduction (the gain of the computer, a reverse meter that
//! starts at 1). Five little-endian `f32`s in Calf's order of the outputs: Input level, Output level, the input's
//! clip light (0 or 1), the output's clip light (0 or 1), and the reduction.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{GainReduction, ReverseVumeter, Vumeter, cmax};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-compressor";

/// Calf's `params_changed` runs once per run of 256 frames (the renderer's and the bench's blocks)
const RUN: u64 = 256;
/// The live frame: the input and output levels, their clip lights, the reduction
pub const FRAME_BYTES: usize = 5 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters and the choices left out)
const LEVEL_IN: usize = 0;
const THRESHOLD: usize = 1;
const RATIO: usize = 2;
const ATTACK: usize = 3;
const RELEASE: usize = 4;
const MAKEUP: usize = 5;
const KNEE: usize = 6;
const MIX: usize = 7;
const KNOBS: usize = 8;

const KEYS: [&str; KNOBS] = ["level_in", "threshold", "ratio", "attack", "release", "makeup", "knee", "mix"];

const DETECTION_KEY: &str = "detection";
const DETECTION_CHOICES: [&str; 2] = ["rms", "peak"];
const STEREO_LINK_KEY: &str = "stereo_link";
const STEREO_LINK_CHOICES: [&str; 2] = ["average", "maximum"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-compressor.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Input and the makeup gain (64 each at the top of their ranges)
    tests: TestHints { max_level: 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let schema = NodeSchema::new("plugin:calf-compressor", 1)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[THRESHOLD], 0.000_976_563, 1.0, 0.125).scale(Scale::Log).unit("dBFS"))
        .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 2.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[ATTACK], 0.01, 2000.0, 20.0).scale(Scale::Log).unit("ms"))
        .param(ParamSpec::new(KEYS[RELEASE], 0.01, 2000.0, 250.0).scale(Scale::Log).unit("ms"))
        .param(ParamSpec::new(KEYS[MAKEUP], 1.0, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[KNEE], 1.0, 8.0, 2.828_427_125).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[MIX], 0.0, 1.0, 1.0).unit("%"))
        .field(FieldSpec::choice(DETECTION_KEY, &DETECTION_CHOICES, "rms"))
        .field(FieldSpec::choice(STEREO_LINK_KEY, &STEREO_LINK_CHOICES, "average"));
    vec![schema]
}

fn detection_from_key(key: &str) -> Option<f32> {
    DETECTION_CHOICES.iter().position(|k| *k == key).map(|p| p as f32)
}

fn stereo_link_from_key(key: &str) -> Option<f32> {
    STEREO_LINK_CHOICES.iter().position(|k| *k == key).map(|p| p as f32)
}

struct Compressor {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// The detection and the stereo link from the fields: 0 RMS or average, 1 peak or the louder side
    detection: f32,
    stereo_link: f32,
    gain: GainReduction,
    meter_in: Vumeter,
    meter_out: Vumeter,
    reduction: ReverseVumeter,
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl Compressor {
    fn new(knobs: Knobs<KNOBS>, detection: f32, stereo_link: f32, rate: u32) -> Compressor {
        let mut unit = Compressor {
            knobs,
            rate,
            detection,
            stereo_link,
            gain: GainReduction::new(rate),
            meter_in: Vumeter::new(1.0, f64::from(rate)),
            meter_out: Vumeter::new(1.0, f64::from(rate)),
            reduction: ReverseVumeter::new(1.0, f64::from(rate)),
            pos: 0,
        };
        // Calf's activation: the settings, then the curve
        unit.params_changed();
        unit
    }

    /// Calf's `params_changed` and the curve's `update_curve`, which the original runs at the start of each run
    fn params_changed(&mut self) {
        let k = &self.knobs;
        self.gain.set_params(
            k.get(ATTACK),
            k.get(RELEASE),
            k.get(THRESHOLD),
            k.get(RATIO),
            k.get(KNEE),
            k.get(MAKEUP),
            self.detection,
            self.stereo_link,
        );
        self.gain.update_curve();
    }

    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let mix = self.knobs.get(MIX);
        // the input level, on both sides (the dry signal is the input before it)
        let level_in = self.knobs.get(LEVEL_IN);
        let inl = in_l * level_in;
        let inr = in_r * level_in;
        let mut left = inl;
        let mut right = inr;
        self.gain.process(&mut left, &mut right);
        // the mix: the compressed pair and the dry input, as the original weighs them
        let dry = mix * -1.0 + 1.0;
        let out_l = left * mix + in_l * dry;
        let out_r = right * mix + in_r * dry;
        self.meter_in.process(cmax(inl, inr));
        self.meter_out.process(cmax(out_l, out_r));
        self.reduction.process(self.gain.meter_comp);
        [out_l, out_r]
    }
}

impl Effect for Compressor {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            if self.pos % RUN == 0 {
                self.params_changed();
            }
            self.pos += 1;
            *frame = self.sample(frame[0], frame[1]);
        }
        let len = frames.len();
        self.meter_in.fall(len);
        self.meter_out.fall(len);
        self.reduction.fall(len);
    }

    fn reset(&mut self) {
        self.gain.clear_envelope();
        self.meter_in = Vumeter::new(1.0, f64::from(self.rate));
        self.meter_out = Vumeter::new(1.0, f64::from(self.rate));
        self.reduction = ReverseVumeter::new(1.0, f64::from(self.rate));
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.gain = old.gain;
        self.meter_in = old.meter_in;
        self.meter_out = old.meter_out;
        self.reduction = old.reduction;
        self.pos = old.pos;
        true
    }

    /// The live frame: Input and Output levels, their clip lights, then the reduction
    fn display(&mut self, frame: &mut [u8]) {
        let lit = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        let v = [
            self.meter_in.level,
            self.meter_out.level,
            lit(&self.meter_in),
            lit(&self.meter_out),
            self.reduction.level,
        ];
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let detection = view.choice(DETECTION_KEY, detection_from_key)?;
    let stereo_link = view.choice(STEREO_LINK_KEY, stereo_link_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Compressor::new(knobs, detection, stereo_link, rate)))
}
