//! Calf Crusher: a bit reducer (the amplitude is rounded to a number of steps set by Bit Reduction, linearly or on a
//! logarithmic scale) and a sample-rate reducer (the held sample is kept for Sample Reduction samples, and an LFO can
//! sweep that count). Ported from Calf's `Crusher` (`modules_dist.cpp`, `crusher_audio_module`, with the bit reducer
//! `bitreduction` and the sample reducer `samplereduction` of `audio_fx.cpp` and `calf/audio_fx.h`, and the LFO
//! `simple_lfo` of `audio_fx.cpp`; the meters from `calf/plugin_tools.h`; parameters from `metadata.cpp`, the defaults
//! and ranges as they are).
//! Calf's copyright (the source files, `modules_dist.cpp`, `audio_fx.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman,
//! Markus Schmidt, Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per side and per sample: the input is multiplied by Input Gain; the sample reducer holds its value
//! for a count of samples (the count is Sample Reduction, or with the LFO on, Sample Reduction swept by the LFO over
//! Sample Reduction plus or minus half of LFO Depth, clamped to 1..250); the held value is mixed with the input
//! (Mix: the held value times Mix, plus the input times (1 - Mix) times Input Gain); the bit reducer rounds it
//! (DC scales the value before the rounding and undoes it after; the rounding is linear, or logarithmic in the
//! magnitude, with the anti-aliasing ramp between two steps, and its own Mix); the result is multiplied by Output Gain.
//!
//! Calf's Bypass is not ported (the rack bypasses; at rest, Calf's crossfade does nothing). Calf reports no latency,
//! and neither does this port. Calf's LFO Active is a boolean parameter here (0 or 1). Mode is a choice field
//! (`linear`, `logarithmic`), read at the build: a change takes a new unit.
//!
//! The settings: Calf runs its `params_changed` once per run of its host, and the reducers' settings depend on the
//! parameters only, so this port takes them at the start of each piece: the same result for any block size. The
//! LFO's phase and the held values run on across the pieces, as the original's do across its blocks.
//!
//! Meters (the live frame): the peaks of In (the two sides before Input Gain, signed as Calf takes them) and Out (the
//! two sides after Output Gain), falling 20 dB a second, and their clip lights (three samples over 0 dBFS, fading).
//! Eight little-endian `f32`s in the face's order: meter In L, meter In R, meter Out L, meter Out R, clip In L,
//! clip In R, clip Out L, clip Out R (0 or 1).
//!
//! Mono (a last odd channel): the two sides have no knob that sets them apart, so a mono channel is the left side.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{SimpleLfo, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-crusher";

/// The knobs, in the order of the schema's params (Calf's parameter order, the meters left out)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const BITS: usize = 2;
const MORPH: usize = 3;
const DC: usize = 4;
const ANTI_ALIASING: usize = 5;
const SAMPLES: usize = 6;
const LFO: usize = 7;
const LFO_RANGE: usize = 8;
const LFO_RATE: usize = 9;
const KEYS: [&str; 10] =
    ["level_in", "level_out", "bits", "morph", "dc", "anti_aliasing", "samples", "lfo", "lforange", "lforate"];

/// The meters, in the order of Calf's `meter`s: In L, In R, Out L, Out R
const METER_IN_L: usize = 0;
const METER_IN_R: usize = 1;
const METER_OUT_L: usize = 2;
const METER_OUT_R: usize = 3;

/// The live frame: the four meters, then the four clip lights (the order of the unit's output parameters)
pub const FRAME_BYTES: usize = 8 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-crusher.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The input (64) and the output gain (64) on a signal the crusher keeps at most at its own level (DC moves it
    // by up to 4 and back)
    tests: TestHints { max_level: 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-crusher", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[BITS], 1.0, 16.0, 4.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[MORPH], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[DC], 0.25, 4.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[ANTI_ALIASING], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[SAMPLES], 1.0, 250.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LFO], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[LFO_RANGE], 1.0, 250.0, 20.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LFO_RATE], 0.01, 200.0, 0.3).scale(Scale::Log).unit("Hz"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "linear")),
    ]
}

/// Calf's mode choices (`crusher_mode_names`), Linear first
const MODE_KEYS: [&str; 2] = ["linear", "logarithmic"];

fn logarithmic_from_key(key: &str) -> Option<bool> {
    match key {
        "linear" => Some(false),
        "logarithmic" => Some(true),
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

/// Calf's `bitreduction` (`audio_fx.cpp`): the settings and the rounding. It keeps no state of its own; its `set_params`
/// takes the parameters as the original does (Mix as `1 - morph` in its own field, the DC and anti-aliasing as they are).
#[derive(Clone, Copy, Debug, Default)]
struct BitReduction {
    /// `1 - Mix`: the share of the input the rounded value is mixed with
    morph: f32,
    /// `2^bits - 1`: the number of steps of the rounding, less one
    coeff: f32,
    dc: f32,
    /// `sqrt(coeff / 2)`: the logarithmic scale's factor
    sqr: f32,
    aa: f32,
    /// `(1 - aa) / 2`: the half width of the flat part of each step
    aa1: f32,
    logarithmic: bool,
}

impl BitReduction {
    /// `bitreduction::set_params(b, mo, bp, mode, dc, aa)` (`bypass` is the rack's, not ported)
    fn set_params(&mut self, bits: f32, mo: f32, logarithmic: bool, dc: f32, aa: f32) {
        self.morph = 1.0 - mo;
        self.dc = dc;
        self.aa = aa;
        self.logarithmic = logarithmic;
        self.coeff = 2.0f32.powf(bits) - 1.0;
        self.sqr = (self.coeff / 2.0).sqrt();
        self.aa1 = (1.0 - aa) / 2.0;
    }

    /// `bitreduction::waveshape(in)`: the DC is added, the value rounded (the steps' edges are ramped over `aa`, a sine
    /// of the distance from the step), mixed with the input, and the DC removed. The arithmetic is the original's: the
    /// rounding and the ramp in double, the rest in float where the original's operands are float.
    fn waveshape(&self, input: f32) -> f32 {
        // add dc
        let x = if input > 0.0 { input * self.dc } else { input / self.dc };
        let aa1 = f64::from(self.aa1);
        let aa = f64::from(self.aa);
        let mut k: f64;
        if !self.logarithmic {
            // linear
            let c = f64::from(self.coeff);
            let y = f64::from(x * self.coeff);
            k = f64::from((y as f32).round());
            if k - aa1 <= y && y <= k + aa1 {
                k /= c;
            } else if y > k + aa1 {
                let s = (std::f64::consts::PI * ((y - k).abs() - aa1) / aa - std::f64::consts::FRAC_PI_2).sin();
                k = k / c + ((k + 1.0) / c - k / c) * 0.5 * (s + 1.0);
            } else {
                let s = (std::f64::consts::PI * ((y - k).abs() - aa1) / aa - std::f64::consts::FRAC_PI_2).sin();
                k = k / c - (k / c - (k - 1.0) / c) * 0.5 * (s + 1.0);
            }
        } else {
            // logarithmic
            let sqr = self.sqr;
            let sq = f64::from(sqr);
            let y = f64::from(sqr * x.abs().ln() + sqr * sqr);
            k = f64::from((y as f32).round());
            let sign = f64::from(x / x.abs());
            if x == 0.0 {
                k = 0.0;
            } else if k - aa1 <= y && y <= k + aa1 {
                k = sign * (k / sq - sq).exp();
            } else if y > k + aa1 {
                let e0 = (k / sq - sq).exp();
                let e1 = ((k + 1.0) / sq - sq).exp();
                let s = ((y - k).abs() - aa1) / aa * std::f64::consts::PI - std::f64::consts::FRAC_PI_2;
                k = sign * (e0 + (e1 - e0) * 0.5 * (s.sin() + 1.0));
            } else {
                let e0 = (k / sq - sq).exp();
                let em1 = ((k - 1.0) / sq - sq).exp();
                let s = ((y - k).abs() - aa1) / aa * std::f64::consts::PI - std::f64::consts::FRAC_PI_2;
                k = sign * (e0 - (e0 - em1) * 0.5 * (s.sin() + 1.0));
            }
        }
        // morph between dry and wet signal
        k += (f64::from(x) - k) * f64::from(self.morph);
        // remove dc (the original's float `remove_dc`)
        let s = k as f32;
        if s > 0.0 { s / self.dc } else { s * self.dc }
    }
}

/// Calf's `samplereduction` (`audio_fx.cpp`): a held value, taken again every `round` samples (`amount` samples on
/// average: the count is kept in fractions of a sample, as the original does)
#[derive(Clone, Copy, Debug, Default)]
struct SampleReduction {
    target: f32,
    real: f32,
    amount: f32,
    samples: u32,
    round: u32,
    last: f64,
}

impl SampleReduction {
    /// `set_params(am)`: the count is the amount rounded (the sample counter is kept)
    fn set_params(&mut self, am: f32) {
        self.amount = am;
        self.round = am.round() as u32;
    }

    /// `process(in)`: the held value, taking `in` when the count has come round
    fn process(&mut self, input: f64) -> f64 {
        self.samples = self.samples.wrapping_add(1);
        if self.samples >= self.round {
            self.target += self.amount;
            self.real += self.round as f32;
            if self.target + self.amount >= self.real + 1.0 {
                self.last = input;
                self.target = 0.0;
                self.real = 0.0;
            }
            self.samples = 0;
        }
        self.last
    }
}

struct Crusher {
    knobs: Knobs<10>,
    rate: u32,
    /// Mode: logarithmic (true) or linear (false)
    logarithmic: bool,
    /// The bit reducer's settings of the piece (Calf's `params_changed`)
    bitr: BitReduction,
    /// The sample reducers of the two sides
    sr: [SampleReduction; 2],
    /// The LFO that sweeps the sample reduction (Calf's `simple_lfo`)
    lfo: SimpleLfo,
    /// The LFO's count range: the reduction is `smin + sdiff * (lfo + 0.5)`
    smin: f32,
    sdiff: f32,
    /// LFO Active is on (the sample reduction follows the LFO) and LFO Rate is not zero (the LFO walks)
    lfo_on: bool,
    /// In L, In R, Out L, Out R
    meters: [Vumeter; 4],
    /// The live frame's values as the last sample left them, before the falling of the meters
    shown: [f32; 8],
}

impl Crusher {
    fn new(knobs: Knobs<10>, logarithmic: bool, rate: u32) -> Crusher {
        Crusher {
            knobs,
            rate,
            logarithmic,
            bitr: BitReduction::default(),
            sr: [SampleReduction::default(); 2],
            lfo: SimpleLfo::new(rate),
            smin: 0.0,
            sdiff: 0.0,
            lfo_on: false,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            shown: [0.0; 8],
        }
    }

    /// Calf's `params_changed`: the settings of the reducers, the LFO and the count range of the LFO
    fn update(&mut self) {
        let k = &self.knobs;
        let samples = k.get(SAMPLES);
        self.bitr.set_params(k.get(BITS), k.get(MORPH), self.logarithmic, k.get(DC), k.get(ANTI_ALIASING));
        self.sr[0].set_params(samples);
        self.sr[1].set_params(samples);
        self.lfo.set_params(k.get(LFO_RATE), 0, 0.0, self.rate, 0.5, 1.0);
        // the LFO's offsets: the count range, kept inside 1..250
        let rad = k.get(LFO_RANGE) / 2.0;
        let mut smin = cmax(samples - rad, 1.0);
        let sun = samples - rad - smin;
        let mut smax = cmin(samples + rad, 250.0);
        let sov = samples + rad - smax;
        smax -= sun;
        smin -= sov;
        self.smin = smin;
        self.sdiff = smax - smin;
        self.lfo_on = k.get(LFO) > 0.5;
    }

    /// One sample of Calf's `crusher_audio_module::process` loop, both sides (a mono channel passes its one side as both)
    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        let morph = self.knobs.get(MORPH);
        if self.lfo_on {
            let am = (f64::from(self.smin) + f64::from(self.sdiff) * (f64::from(self.lfo.value()) + 0.5)) as f32;
            self.sr[0].set_params(am);
            self.sr[1].set_params(am);
        }
        let out_l = self.side(0, in_l, level_in, level_out, morph);
        let out_r = self.side(1, in_r, level_in, level_out, morph);
        self.meters[METER_IN_L].process(in_l);
        self.meters[METER_IN_R].process(in_r);
        self.meters[METER_OUT_L].process(out_l);
        self.meters[METER_OUT_R].process(out_r);
        if self.knobs.get(LFO_RATE) != 0.0 {
            self.lfo.advance(1);
        }
        [out_l, out_r]
    }

    /// One side of a sample: the sample reducer, the mix with the input, the bit reducer, the output gain
    fn side(&mut self, s: usize, input: f32, level_in: f32, level_out: f32, morph: f32) -> f32 {
        let held = self.sr[s].process(f64::from(input * level_in)) as f32;
        // (the original's order of the float steps: the mix's second term is the input times (1 - Mix), then the gain)
        let mixed = held * morph + input * (morph * -1.0 + 1.0) * level_in;
        self.bitr.waveshape(mixed) * level_out
    }
}

impl Effect for Crusher {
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
            self.meters[METER_IN_L].level,
            self.meters[METER_IN_R].level,
            self.meters[METER_OUT_L].level,
            self.meters[METER_OUT_R].level,
            clip(&self.meters[METER_IN_L]),
            clip(&self.meters[METER_IN_R]),
            clip(&self.meters[METER_OUT_L]),
            clip(&self.meters[METER_OUT_R]),
        ];
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// The panic command: the held values and the LFO's phase go back to rest, as do the meters (the settings stay)
    fn reset(&mut self) {
        self.sr = [SampleReduction::default(); 2];
        self.lfo.phase = 0.0;
        self.meters = [Vumeter::new(1.0, f64::from(self.rate)); 4];
        self.shown = [0.0; 8];
    }

    /// The held values, the LFO and the meters go on where they were
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.sr = old.sr;
        self.lfo.phase = old.lfo.phase;
        self.meters = old.meters;
        self.shown = old.shown;
        true
    }

    /// The live frame: meters In L, In R, Out L, Out R, then the clip lights in the same order
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let logarithmic = view.choice("mode", logarithmic_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Crusher::new(knobs, logarithmic, rate)))
}
