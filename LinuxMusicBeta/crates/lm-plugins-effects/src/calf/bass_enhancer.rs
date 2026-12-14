//! Calf Bass Enhancer: the low frequencies of the signal, saturated and added back to it. Ported from Calf's
//! `BassEnhancer` (`modules_dist.cpp`, `bassenhancer_audio_module`, by Markus Schmidt; parameters from the
//! `bassenhancer` port table in `modules_dist.cpp`, the defaults and ranges of Calf's metadata (`metadata.cpp`,
//! `bassenhancer_metadata`); the curve from `audio_fx.cpp`, `tap_distortion`). It is the exciter's sibling: the same
//! saturation curve, with a low-pass where the exciter has a high-pass, and an optional high-pass after the curve.
//!
//! Signal path, per sample and per side (the two sides are alike, each with its own memories): the raw input times
//! Input (`level_in`); a low-pass at Scope (`freq`, RBJ, Q 0.707, four sections: two before the curve and two after
//! it, all with the same coefficients); the saturation curve (Harmonics: the drive; Blend harmonics: how far its two
//! halves are blended); then, if Floor active is on, a high-pass at Floor (`floor`, RBJ, Q 0.707, two sections, after
//! the curve). The excited signal is multiplied by Amount and added to the input, unless Listen is on (then only the
//! excited signal is heard), and Output (`level_out`) is applied last.
//!
//! The curve runs at twice the rate (once above 96 kHz) through the resampler of `primitives.rs`. Calf's Bass
//! Enhancer reports no latency, and neither does this port. Calf's "Bypass" switch is not ported (the rack bypasses).
//!
//! Meters (the live frame): the mean of the two sides' input and output, falling 20 dB a second, and the clip lights
//! of the input and the output (three samples over 0 dBFS, fading). The live frame is five little-endian `f32`: the
//! input level, the output level (linear), the input clip light, the output clip light (0 or 1), then the Harmonics
//! level (Calf's `meter_drive`: the largest oversampled value of the curve, times Amount, falling 20 dB a second).
//!
//! Calf's copyright (the source file, `modules_dist.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Biquad, TapDistortion, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-bassenhancer";

/// The knobs, in the order of the schema's params (Calf's parameter order, without the bypass and the meters)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const AMOUNT: usize = 2;
const DRIVE: usize = 3;
const BLEND: usize = 4;
const FREQ: usize = 5;
const LISTEN: usize = 6;
const FLOOR_ACTIVE: usize = 7;
const FLOOR: usize = 8;
const KEYS: [&str; 9] =
    ["level_in", "level_out", "amount", "drive", "blend", "freq", "listen", "floor_active", "floor"];

/// The live frame: five `f32`, see the header
const FRAME_BYTES: usize = 20;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-bassenhancer.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // A steady state: the curve's output is about the input's size at most, so Output (64) times Amount (64) times
    // the curve's peak (about 1.5 at full scale) is about 6e3. The contract suite's random sweep moves the low-pass and
    // the high-pass mid-stream, and their transients stay under the bound the exciter's suite measured (the same
    // Amount and Output, the same curve): the bound covers them
    tests: TestHints { max_level: 64.0 * 64.0 * 16.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-bassenhancer", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            // Amount starts at 1 and can be off (0), so its scale is linear
            .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 64.0, 1.0))
            .param(ParamSpec::new(KEYS[DRIVE], 0.1, 10.0, 8.5))
            .param(ParamSpec::new(KEYS[BLEND], -10.0, 10.0, 0.0))
            .param(ParamSpec::new(KEYS[FREQ], 10.0, 250.0, 100.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LISTEN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FLOOR_ACTIVE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FLOOR], 10.0, 120.0, 20.0).scale(Scale::Log).unit("Hz")),
    ]
}

/// Two sections of a chain, in Calf's order: `inner` first, then `outer` (the output in float, as Calf keeps it)
#[inline]
fn cascade(stages: &mut [Biquad], inner: usize, outer: usize, x: f32) -> f32 {
    let mid = stages[inner].process(f64::from(x));
    stages[outer].process(mid) as f32
}

/// The memories and the coefficients of one unit: the low-passes of each side (`lp`: the two before the curve in [0]
/// and [1], the two after it in [2] and [3]), the high-passes after the curve (`hp`: [0] outer, [1] inner), the curve
/// (`dist`) and the meters: the input and the output. The `*_old` values are Calf's: the settings the coefficients were
/// last computed for.
struct BassEnhancer {
    knobs: Knobs<9>,
    rate: u32,
    lp: [[Biquad; 4]; 2],
    hp: [[Biquad; 2]; 2],
    dist: [TapDistortion; 2],
    meter_in: Vumeter,
    meter_out: Vumeter,
    meter_drive: Vumeter,
    freq_old: f32,
    floor_old: f32,
    floor_active_old: f32,
}

impl BassEnhancer {
    fn new(knobs: Knobs<9>, rate: u32) -> BassEnhancer {
        let mut dist: [TapDistortion; 2] = Default::default();
        for d in &mut dist {
            d.set_sample_rate(rate);
        }
        BassEnhancer {
            knobs,
            rate,
            lp: [[Biquad::default(); 4]; 2],
            hp: [[Biquad::default(); 2]; 2],
            dist,
            meter_in: Vumeter::new(1.0, f64::from(rate)),
            meter_out: Vumeter::new(1.0, f64::from(rate)),
            meter_drive: Vumeter::new(1.0, f64::from(rate)),
            // Calf starts all three at 0 and computes the coefficients in its activate; the first update does it here
            freq_old: 0.0,
            floor_old: 0.0,
            floor_active_old: 0.0,
        }
    }

    /// Calf's `params_changed`: the four low-passes when Scope moved (all four sections of both sides alike), the
    /// two high-passes when Floor or its switch moved, the curve its drive and blend
    fn update(&mut self) {
        let sr = self.rate as f32;
        let freq = self.knobs.get(FREQ);
        let floor = self.knobs.get(FLOOR);
        let floor_active = self.knobs.get(FLOOR_ACTIVE);
        if freq != self.freq_old {
            let mut c = Biquad::default();
            c.set_lp_rbj(freq, 0.707, sr, 1.0);
            for ch in 0..2 {
                for stage in &mut self.lp[ch] {
                    stage.copy_coeffs(&c);
                }
            }
            self.freq_old = freq;
        }
        if floor != self.floor_old || floor_active != self.floor_active_old {
            let mut c = Biquad::default();
            c.set_hp_rbj(floor, 0.707, sr, 1.0);
            for ch in 0..2 {
                for stage in &mut self.hp[ch] {
                    stage.copy_coeffs(&c);
                }
            }
            self.floor_old = floor;
            self.floor_active_old = floor_active;
        }
        let (drive, blend) = (self.knobs.get(DRIVE), self.knobs.get(BLEND));
        for d in &mut self.dist {
            d.set_params(blend, drive);
        }
    }

    /// One frame of the two sides (Calf's per-sample loop of the stereo case)
    #[inline]
    fn sample(
        &mut self,
        input: [f32; 2],
        level_in: f32,
        level_out: f32,
        amount: f32,
        in2out: f32,
        floor_on: bool,
    ) -> [f32; 2] {
        let inp = [input[0] * level_in, input[1] * level_in];
        let mut proc = inp;
        for i in 0..2 {
            proc[i] = cascade(&mut self.lp[i], 0, 1, proc[i]);
            proc[i] = self.dist[i].process(proc[i]);
            proc[i] = cascade(&mut self.lp[i], 3, 2, proc[i]);
            if floor_on {
                proc[i] = cascade(&mut self.hp[i], 1, 0, proc[i]);
            }
        }
        let out = [(proc[0] * amount + in2out * inp[0]) * level_out, (proc[1] * amount + in2out * inp[1]) * level_out];
        // Calf's maxDrive: the larger curve level of the two sides, times Amount
        let max_drive = self.dist[0].meter.max(self.dist[1].meter) * amount;
        self.meter_in.process((inp[0] + inp[1]) / 2.0);
        self.meter_out.process((out[0] + out[1]) / 2.0);
        self.meter_drive.process(max_drive);
        out
    }
}

impl Effect for BassEnhancer {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        let amount = self.knobs.get(AMOUNT);
        // Calf's switches: Listen is tested above zero, Floor active above one half
        let in2out = if self.knobs.get(LISTEN) > 0.0 { 0.0 } else { 1.0 };
        let floor_on = self.knobs.get(FLOOR_ACTIVE) > 0.5;
        for frame in frames.iter_mut() {
            *frame = self.sample(*frame, level_in, level_out, amount, in2out, floor_on);
        }
        // Calf's per-block cleanup of the filters' memories
        for ch in 0..2 {
            for f in &mut self.lp[ch] {
                f.sanitize();
            }
            for f in &mut self.hp[ch] {
                f.sanitize();
            }
        }
        self.meter_in.fall(frames.len());
        self.meter_out.fall(frames.len());
        self.meter_drive.fall(frames.len());
    }

    fn reset(&mut self) {
        for ch in 0..2 {
            for f in self.lp[ch].iter_mut().chain(self.hp[ch].iter_mut()) {
                f.clear_state();
            }
        }
        for d in &mut self.dist {
            d.clear_state();
        }
        let rate = f64::from(self.rate);
        self.meter_in = Vumeter::new(1.0, rate);
        self.meter_out = Vumeter::new(1.0, rate);
        self.meter_drive = Vumeter::new(1.0, rate);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.lp = old.lp;
        self.hp = old.hp;
        self.dist = old.dist.clone();
        self.meter_in = std::mem::replace(&mut old.meter_in, Vumeter::new(1.0, f64::from(self.rate)));
        self.meter_out = std::mem::replace(&mut old.meter_out, Vumeter::new(1.0, f64::from(self.rate)));
        self.meter_drive = std::mem::replace(&mut old.meter_drive, Vumeter::new(1.0, f64::from(self.rate)));
        self.freq_old = old.freq_old;
        self.floor_old = old.floor_old;
        self.floor_active_old = old.floor_active_old;
        true
    }

    /// The live frame: the input and the output levels, the clip lights of the input and the output, then the
    /// Harmonics level
    fn display(&mut self, frame: &mut [u8]) {
        let v = [
            self.meter_in.level,
            self.meter_out.level,
            if self.meter_in.clip > 0.0 { 1.0 } else { 0.0 },
            if self.meter_out.clip > 0.0 { 1.0 } else { 0.0 },
            self.meter_drive.level,
        ];
        put_f32s(frame, &v[..FRAME_BYTES / 4]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(BassEnhancer::new(knobs, rate)))
}
