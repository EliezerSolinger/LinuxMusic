//! Calf Mono Compressor: a compressor of one signal, with an attack and a release, a threshold, a ratio, a knee, a
//! makeup gain, an input gain and a dry/wet mix. Ported from Calf's `MonoCompressor` (`modules_comp.cpp`,
//! `monocompressor_audio_module`, on the `gain_reduction2_audio_module` core of the same file, "Gain Reduction 2" by
//! Damien Zammit; the meters from `calf/vumeter.h` and `calf/plugin_tools.h`; parameters from `metadata.cpp`).
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample, as the original has it, for each side on its own (a stereo channel is two of these, one
//! per side; a mono channel is the same signal on both sides, so the mean of the two is the one signal's result):
//! the side is multiplied by Input (the linear gain); the gain computer takes the level of the sample in dB, its
//! static curve (Threshold, Ratio, Knee) gives the gain reduction, which is smoothed by the release and the attack in
//! the dB domain, and the reduction is applied with the Makeup Gain. The output is the compressed side mixed with the
//! dry input (Mix: 100% is all compressed, 0% all dry; the dry signal is the input before Input).
//!
//! Not ported: the unit's Bypass (the rack's bypass takes its place). The parameters' units are Calf's: the gains are
//! linear factors (Input, Makeup Gain, the Threshold as a linear amplitude), the times are milliseconds, the Ratio is
//! the ratio. The Ratio runs from 1 to 20 on a log scale, as the schema has it (as the Compressor does).
//!
//! The settings: Calf's activation runs the gain computer once on silence, with the settings it has before its first
//! `params_changed` (the constructor's -1s: its time constants and its curve are then NaN or inverted, and the
//! envelopes it leaves behind are kept), and then the settings are set. This port does the same at the build. The
//! settings are refreshed at each piece of the rack (the knobs change only at events, which cut the pieces), as
//! Calf's `params_changed` runs at a change. Input and Mix are read at each sample, as the original reads them.
//! Detection and Stereo Link do not exist on this unit (the original has them commented out).
//!
//! Latency: none (the original reports none: the detector has no look-ahead).
//!
//! Meters (the live frame): the peaks of the input (after Input) and the output (falling 20 dB a second), their clip
//! lights (three samples over 0 dBFS, fading), then the gain reduction (the gain of the computer, a reverse meter that
//! starts at 1; the smaller of the two sides). Five little-endian `f32`s in Calf's order of the outputs: Input level,
//! Output level, the input's clip light (0 or 1), the output's clip light (0 or 1), and the reduction.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{ReverseVumeter, Vumeter, cmax, sanitize_f};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-monocompressor";

/// The live frame: the input and output levels, their clip lights, the reduction
pub const FRAME_BYTES: usize = 5 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters left out)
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

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-monocompressor.name",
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
    let schema = NodeSchema::new("plugin:calf-monocompressor", 1)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[THRESHOLD], 0.000_976_563, 1.0, 0.125).scale(Scale::Log).unit("dBFS"))
        .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 2.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[ATTACK], 0.01, 2000.0, 20.0).scale(Scale::Log).unit("ms"))
        .param(ParamSpec::new(KEYS[RELEASE], 0.01, 2000.0, 250.0).scale(Scale::Log).unit("ms"))
        .param(ParamSpec::new(KEYS[MAKEUP], 1.0, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[KNEE], 1.0, 8.0, 2.828_427_125).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[MIX], 0.0, 1.0, 1.0).unit("%"));
    vec![schema]
}

/// Calf's `gain_reduction2_audio_module` (`modules_comp.cpp`): the gain computer of one side. The level of the sample
/// in dB (the sample itself, with -160 dB for silence), the static curve in the dB domain with a quadratic knee, the
/// release and the attack of the reduction, and the gain with the makeup. The Calf `bypass` is not here (the unit runs
/// its computer always: the activation runs it with the bypass off).
#[derive(Clone, Copy, Debug)]
pub struct MonoGain {
    attack: f32,
    release: f32,
    threshold: f32,
    ratio: f32,
    knee: f32,
    makeup: f32,
    srate: u32,
    old_y1: f32,
    old_yl: f32,
    old_mre: f32,
    old_mae: f32,
    /// The output's peak (after the gain and the makeup), and the gain (the compression), as Calf's meters read them
    pub meter_out: f32,
    pub meter_comp: f32,
}

impl MonoGain {
    /// Calf's constructor: the settings at -1 until the first `set_params`, the envelopes at 0
    fn new(srate: u32) -> MonoGain {
        MonoGain {
            attack: -1.0,
            release: -1.0,
            threshold: -1.0,
            ratio: -1.0,
            knee: -1.0,
            makeup: -1.0,
            srate,
            old_y1: 0.0,
            old_yl: 0.0,
            old_mre: 0.0,
            old_mae: 0.0,
            meter_out: 0.0,
            meter_comp: 1.0,
        }
    }

    /// Calf's `activate`: one run of the computer on silence, with the settings it has then
    fn activate(&mut self) {
        let mut silence = 0.0;
        self.process(&mut silence);
    }

    /// `set_params(att, rel, thr, rat, kn, mak, ...)`
    #[allow(clippy::too_many_arguments)]
    fn set_params(&mut self, att: f32, rel: f32, thr: f32, rat: f32, kn: f32, mak: f32) {
        self.attack = att;
        self.release = rel;
        self.threshold = thr;
        self.ratio = rat;
        self.knee = kn;
        self.makeup = mak;
    }

    /// `process(float &left)`: the gain of one sample, applied in place
    #[inline]
    fn process(&mut self, left: &mut f32) {
        let width = (self.knee - 0.99) * 8.0;
        let sr = self.srate as f32;
        let attack_coeff = (-1000.0 / (self.attack * sr)).exp();
        let release_coeff = (-1000.0 / (self.release * sr)).exp();
        let thresdb = 20.0 * self.threshold.log10();

        let xg = if *left == 0.0 { -160.0 } else { 20.0 * left.abs().log10() };
        let mut yg = 0.0_f32;
        if 2.0 * (xg - thresdb) < -width {
            yg = xg;
        }
        if 2.0 * (xg - thresdb).abs() <= width {
            yg = xg
                + (1.0 / self.ratio - 1.0) * (xg - thresdb + width / 2.0) * (xg - thresdb + width / 2.0)
                    / (2.0 * width);
        }
        if 2.0 * (xg - thresdb) > width {
            yg = thresdb + (xg - thresdb) / self.ratio;
        }

        let xl = xg - yg;
        let y1 = sanitize_f(cmax(xl, release_coeff * self.old_y1 + (1.0 - release_coeff) * xl));
        let yl = sanitize_f(attack_coeff * self.old_yl + (1.0 - attack_coeff) * y1);

        let cdb = -yl;
        let gain = (cdb / 20.0 * 10.0_f32.ln()).exp();

        *left *= gain * self.makeup;
        self.meter_out = left.abs();
        self.meter_comp = gain;

        let mre = sanitize_f(cmax(xg, release_coeff * self.old_mre + (1.0 - release_coeff) * xg));
        let mae = sanitize_f(attack_coeff * self.old_mae + (1.0 - attack_coeff) * mre);
        self.old_mre = mre;
        self.old_mae = mae;

        self.old_yl = yl;
        self.old_y1 = y1;
    }
}

struct MonoCompressor {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// The left and the right side, each with its own gain computer
    sides: [MonoGain; 2],
    meter_in: Vumeter,
    meter_out: Vumeter,
    reduction: ReverseVumeter,
}

impl MonoCompressor {
    fn new(knobs: Knobs<KNOBS>, rate: u32) -> MonoCompressor {
        let mut unit = MonoCompressor {
            knobs,
            rate,
            sides: [MonoGain::new(rate), MonoGain::new(rate)],
            meter_in: Vumeter::new(1.0, f64::from(rate)),
            meter_out: Vumeter::new(1.0, f64::from(rate)),
            reduction: ReverseVumeter::new(1.0, f64::from(rate)),
        };
        // Calf's activation: the computer on silence with the constructor's settings, then the settings
        unit.start();
        unit
    }

    /// Calf's `activate` then `params_changed`: the envelopes run once on silence, then the knobs are set
    fn start(&mut self) {
        for side in &mut self.sides {
            side.activate();
        }
        self.params_changed();
    }

    /// Calf's `params_changed`: the settings of each side's computer from the knobs
    fn params_changed(&mut self) {
        let k = &self.knobs;
        for side in &mut self.sides {
            side.set_params(k.get(ATTACK), k.get(RELEASE), k.get(THRESHOLD), k.get(RATIO), k.get(KNEE), k.get(MAKEUP));
        }
    }

    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let mix = self.knobs.get(MIX);
        // the input gain, on each side (the dry signal is the input before it)
        let level_in = self.knobs.get(LEVEL_IN);
        let inl = in_l * level_in;
        let inr = in_r * level_in;
        let mut left = inl;
        let mut right = inr;
        self.sides[0].process(&mut left);
        self.sides[1].process(&mut right);
        // the mix: the compressed side and the dry input, as the original weighs them
        let dry = mix * -1.0 + 1.0;
        let out_l = left * mix + in_l * dry;
        let out_r = right * mix + in_r * dry;
        self.meter_in.process(cmax(inl, inr));
        self.meter_out.process(cmax(out_l, out_r));
        self.reduction.process(self.sides[0].meter_comp);
        self.reduction.process(self.sides[1].meter_comp);
        [out_l, out_r]
    }
}

impl Effect for MonoCompressor {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // the settings of this piece (the knobs change only at events, which cut the pieces)
        self.params_changed();
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1]);
        }
        let len = frames.len();
        self.meter_in.fall(len);
        self.meter_out.fall(len);
        self.reduction.fall(len);
    }

    fn reset(&mut self) {
        self.sides = [MonoGain::new(self.rate), MonoGain::new(self.rate)];
        self.meter_in = Vumeter::new(1.0, f64::from(self.rate));
        self.meter_out = Vumeter::new(1.0, f64::from(self.rate));
        self.reduction = ReverseVumeter::new(1.0, f64::from(self.rate));
        self.start();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.sides = old.sides;
        self.meter_in = old.meter_in;
        self.meter_out = old.meter_out;
        self.reduction = old.reduction;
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
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(MonoCompressor::new(knobs, rate)))
}
