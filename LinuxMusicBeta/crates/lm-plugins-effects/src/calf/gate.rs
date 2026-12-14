//! Calf Gate: an expander that turns the sound down when it falls under a threshold, by a set ratio, with a knee and a
//! limit on how far it goes down (Max Gain Reduction). Ported from Calf's `Gate` (`modules_comp.cpp`,
//! `gate_audio_module`, which holds an `expander_audio_module`: the expander is by Damien Zammit, on Thor Harald
//! Johansen's compressor; the meters from `calf/vumeter.h`; parameters from `metadata.cpp`, the defaults and ranges as
//! they are).
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample: each side is multiplied by Input. The level that the gate measures is the input itself
//! (no side chain): Detection RMS squares the level, Peak takes it as it is; Stereo Link Average takes the mean of the
//! two sides' magnitudes, Maximum the louder. The detected level is smoothed by Calf's attack and release (a one-pole,
//! with the coefficient 1 / (time x sample rate / 4000), at most 1). Below the threshold, the gain falls by the ratio
//! (the expansion: the level's distance under the threshold, times the ratio); the knee is a Hermite curve between the
//! threshold divided and multiplied by the knee's square root; the gain never goes under Max Gain Reduction. Each side
//! is then multiplied by the gain times Makeup Gain.
//!
//! Not ported: the unit's Bypass (the rack's bypass takes its place), and the ratio's top step, Calf's "infinity"
//! (the log-with-infinity scale): the ratio runs from 1 to 20 here. The mute switch of the expander is not in the
//! unit's parameters and is left out.
//!
//! Detection and Stereo Link are choice fields, read at the build: a change takes a new unit.
//!
//! The settings: Calf runs its `params_changed` and its curve once per run of its host, and the gate's curve depends
//! on the settings only (no clock of its own), so this port computes the curve at the start of each piece: the same
//! result for any block size.
//!
//! Latency: none (the original reports none).
//!
//! Meters (the live frame): the peaks of In (the two sides after Input, the louder, signed as Calf takes it) and Out
//! (the louder side after the gain), falling 20 dB a second, their clip lights (three samples over 0 dBFS, fading),
//! then the Gating meter: the gain of the expander, a reverse meter that starts at 1. Five little-endian `f32`s in
//! the face's order: meter In, meter Out, clip In (0 or 1), clip Out (0 or 1), Gating.
//!
//! Mono (a last odd channel): the unit's two sides share one detector, so there is no knob that sets them apart.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Vumeter, hermite_interpolation, sanitize_f};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-gate";

/// The knobs, in the order of the schema's params (Calf's parameter order, the meters left out)
const LEVEL_IN: usize = 0;
const RANGE: usize = 1;
const THRESHOLD: usize = 2;
const RATIO: usize = 3;
const ATTACK: usize = 4;
const RELEASE: usize = 5;
const MAKEUP: usize = 6;
const KNEE: usize = 7;
const KEYS: [&str; 8] = ["level_in", "range", "threshold", "ratio", "attack", "release", "makeup", "knee"];

/// The meters, in the order of Calf's `meter`s: In, Out, Gating
const METER_IN: usize = 0;
const METER_OUT: usize = 1;
const METER_GATING: usize = 2;

/// The live frame: meter In, meter Out, clip In, clip Out, Gating (the order of the unit's output parameters)
pub const FRAME_BYTES: usize = 5 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-gate.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The input (64) and the makeup (64) on a signal that the gate keeps at most at its own level times the makeup
    tests: TestHints { max_level: 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-gate", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[RANGE], 0.000_015_849, 1.0, 0.061_25).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[THRESHOLD], 0.000_976_563, 1.0, 0.125).scale(Scale::Log).unit("dBFS"))
            .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 2.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[ATTACK], 0.01, 2000.0, 20.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[RELEASE], 0.01, 2000.0, 250.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[MAKEUP], 1.0, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[KNEE], 1.0, 8.0, 2.828_427_125).scale(Scale::Log).unit("dB"))
            .field(FieldSpec::choice("detection", &DETECTION_KEYS, "rms"))
            .field(FieldSpec::choice("stereo_link", &LINK_KEYS, "average")),
    ]
}

/// Calf's detection choices (`gate_detection_names`), RMS first
const DETECTION_KEYS: [&str; 2] = ["rms", "peak"];
/// Calf's stereo link choices (`gate_stereo_link_names`), Average first
const LINK_KEYS: [&str; 2] = ["average", "maximum"];

fn rms_from_key(key: &str) -> Option<bool> {
    match key {
        "rms" => Some(true),
        "peak" => Some(false),
        _ => None,
    }
}

fn average_from_key(key: &str) -> Option<bool> {
    match key {
        "average" => Some(true),
        "maximum" => Some(false),
        _ => None,
    }
}

/// `std::max(a, b)` and `std::min(a, b)` as the C++ writes them (the first argument wins a tie or a NaN)
#[inline]
fn cmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

#[inline]
fn cmin(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// The expander's curve and the settings of the piece (Calf's `set_params` and `update_curve`)
#[derive(Clone, Copy, Debug, Default)]
struct Curve {
    level_in: f32,
    range: f32,
    ratio: f32,
    knee: f32,
    makeup: f32,
    attack_coeff: f32,
    release_coeff: f32,
    lin_knee_stop: f32,
    thres: f32,
    knee_start: f32,
    knee_stop: f32,
}

struct Gate {
    knobs: Knobs<8>,
    rate: u32,
    /// Detection RMS (the squared level) or Peak
    rms: bool,
    /// Stereo Link Average or Maximum
    average: bool,
    curve: Curve,
    /// The smoothed detected level (Calf's `linSlope`)
    lin_slope: f32,
    /// In, Out (both peak meters), and Gating (a reverse meter)
    meters: [Vumeter; 3],
    /// The live frame's values as the last sample left them, before the falling of the meters
    shown: [f32; 5],
}

impl Gate {
    fn new(knobs: Knobs<8>, rms: bool, average: bool, rate: u32) -> Gate {
        let mut meters = [Vumeter::new(1.0, f64::from(rate)); 3];
        meters[METER_GATING].set_reverse(true);
        Gate {
            knobs,
            rate,
            rms,
            average,
            curve: Curve::default(),
            lin_slope: 0.0,
            meters,
            shown: [0.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    /// Calf's `params_changed` and `update_curve`: the settings of the piece, and the curve from them
    fn update(&mut self) {
        let k = &self.knobs;
        let (attack, release) = (k.get(ATTACK), k.get(RELEASE));
        let mut thr = k.get(THRESHOLD);
        if self.rms {
            thr *= thr;
        }
        let knee = k.get(KNEE);
        let sr = self.rate as f32;
        let knee_sqrt = knee.sqrt();
        let lin_knee_start = thr / knee_sqrt;
        let lin_knee_stop = thr * knee_sqrt;
        self.curve = Curve {
            level_in: k.get(LEVEL_IN),
            range: k.get(RANGE),
            ratio: k.get(RATIO),
            knee,
            makeup: k.get(MAKEUP),
            attack_coeff: cmin(1.0, 1.0 / (attack * sr / 4000.0)),
            release_coeff: cmin(1.0, 1.0 / (release * sr / 4000.0)),
            lin_knee_stop,
            thres: thr.ln(),
            knee_start: lin_knee_start.ln(),
            knee_stop: lin_knee_stop.ln(),
        };
    }

    /// `expander_audio_module::output_gain`: the gain of a detected level below the knee's top
    fn output_gain(&self, lin_slope: f32) -> f32 {
        let c = &self.curve;
        if lin_slope < c.lin_knee_stop {
            let slope = lin_slope.ln();
            let tratio = c.ratio;
            let mut gain = (slope - c.thres) * tratio + c.thres;
            let delta = tratio;
            if c.knee > 1.0 && slope > c.knee_start {
                gain = hermite_interpolation(
                    slope,
                    c.knee_start,
                    c.knee_stop,
                    (c.knee_start - c.thres) * tratio + c.thres,
                    c.knee_stop,
                    delta,
                    1.0,
                );
            }
            return cmax(c.range, (gain - slope).exp());
        }
        1.0
    }

    /// `expander_audio_module::process`: the detector and the gain of one pair (the detector is the pair itself)
    fn detect(&mut self, left: f32, right: f32) -> f32 {
        let mut absample = if self.average { (left.abs() + right.abs()) * 0.5 } else { cmax(left.abs(), right.abs()) };
        if self.rms {
            absample *= absample;
        }
        self.lin_slope = sanitize_f(self.lin_slope);
        let coeff = if absample > self.lin_slope { self.curve.attack_coeff } else { self.curve.release_coeff };
        self.lin_slope += (absample - self.lin_slope) * coeff;
        if self.lin_slope > 0.0 { self.output_gain(self.lin_slope) } else { 1.0 }
    }

    /// One sample of Calf's `gate_audio_module::process` loop
    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let level_in = self.curve.level_in;
        let in_l = in_l * level_in;
        let in_r = in_r * level_in;
        let gain = self.detect(in_l, in_r);
        let k = gain * self.curve.makeup;
        let out_l = in_l * k;
        let out_r = in_r * k;
        self.meters[METER_IN].process(cmax(in_l, in_r));
        self.meters[METER_OUT].process(cmax(out_l, out_r));
        self.meters[METER_GATING].process(gain);
        [out_l, out_r]
    }
}

impl Effect for Gate {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1]);
        }
        // Calf writes the meters' values as they stand after the last sample, then ages them
        let clip = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        self.shown = [
            self.meters[METER_IN].level,
            self.meters[METER_OUT].level,
            clip(&self.meters[METER_IN]),
            clip(&self.meters[METER_OUT]),
            self.meters[METER_GATING].level,
        ];
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// Calf's `activate` and `meters.init`: the level and the expander start at rest, the gating meter at 1
    fn reset(&mut self) {
        self.lin_slope = 0.0;
        let rate = self.rate;
        let mut meters = [Vumeter::new(1.0, f64::from(rate)); 3];
        meters[METER_GATING].set_reverse(true);
        self.meters = meters;
        self.shown = [0.0, 0.0, 0.0, 0.0, 1.0];
    }

    /// The detector and the meters go on where they were
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.lin_slope = old.lin_slope;
        self.meters = old.meters;
        self.shown = old.shown;
        true
    }

    /// The live frame: meter In, meter Out, clip In, clip Out, then Gating
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let rms = view.choice("detection", rms_from_key)?;
    let average = view.choice("stereo_link", average_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Gate::new(knobs, rms, average, rate)))
}
