//! Calf Sidechain Gate: an expander whose detector hears a filtered copy of the input, or an external key (the unit's
//! sidechain input). Ported from Calf's `SidechainGate` (`modules_comp.cpp`, `sidechaingate_audio_module`, by Markus
//! Schmidt, which holds an `expander_audio_module`, by Damien Zammit on Thor Harald Johansen's compressor;
//! parameters from `metadata.cpp`). The side chain's filters are shared with the Sidechain Compressor, see
//! `sidechain_filters.rs`.
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample, as the original has it: each side is multiplied by Input; the detector's signal (the side
//! chain) is that, times S/C Level, or, with S/C Route on, the unit's sidechain input times S/C Level (the key is not
//! scaled by Input; with S/C Route on and nothing routed to the key input the unit hears its own signal, as with Route
//! off). The S/C Mode decides how the side chain is filtered by F1 and F2 (Q 0.707), as in the Sidechain Compressor
//! ("High gate" is its deesser and "Low gate" its derumbler, the split modes gating one band). The expander: Detection
//! (RMS squares the level, Peak does not) and Stereo Link (the average of the two sides or the louder one) give the
//! level, smoothed by Attack and Release; under the Threshold the gain falls by the Ratio, through a Hermite knee, and
//! never under Max Gain Reduction (Range); Makeup follows. S/C Listen: the output is what the detector hears. There is
//! no Mix.
//!
//! Not ported: the unit's Bypass switch (the rack bypasses), Calf's graph of the filters, and the Ratio's top step,
//! Calf's "infinity" (the ratio runs from 1 to 20). Detection, Stereo Link and S/C Mode are choice fields read at the
//! build (a change takes a new unit); their keys are the texts of Calf's lists. Settings: Calf's `params_changed` and
//! the expander's curve run once per run of its host (256 frames in the renderer of `tools/ladspa-ab` and in the
//! rack's bench), so the port refreshes them on a 256-frame grid counted from the build. Input, S/C Level, S/C Route
//! and S/C Listen are read at each sample, as the original reads them.
//!
//! The sidechain input: the effect has a stereo key input (`sidechain`, [`crate::effect::sidechain_ports`]).
//!
//! Latency: none. Meters (the live frame, in Calf's order of the outputs): Input and Output (peaks, falling 20 dB a
//! second), their clip lights (three samples over 0 dBFS, fading), Gating (a reverse meter that starts at 1), and the
//! LEDs F1 Active and F2 Active. Seven little-endian `f32`s.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{ReverseVumeter, Vumeter, cmax, cmin, hermite_interpolation, sanitize_f};
use crate::calf::sidechain_filters::{Mode, ScFilters};
use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "calf-sidechaingate";

/// Calf's `params_changed` runs once per run of 256 frames (the renderer's and the bench's blocks)
const RUN: u64 = 256;
/// The live frame: Input, Output, their clip lights, Gating, F1 Active, F2 Active
pub const FRAME_BYTES: usize = 7 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters, the bypass and the choices left out)
const LEVEL_IN: usize = 0;
const RANGE: usize = 1;
const THRESHOLD: usize = 2;
const RATIO: usize = 3;
const ATTACK: usize = 4;
const RELEASE: usize = 5;
const MAKEUP: usize = 6;
const KNEE: usize = 7;
const F1_FREQ: usize = 8;
const F2_FREQ: usize = 9;
const F1_LEVEL: usize = 10;
const F2_LEVEL: usize = 11;
const SC_LISTEN: usize = 12;
const SC_ROUTE: usize = 13;
const SC_LEVEL: usize = 14;
const KNOBS: usize = 15;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "range",
    "threshold",
    "ratio",
    "attack",
    "release",
    "makeup",
    "knee",
    "f1_freq",
    "f2_freq",
    "f1_level",
    "f2_level",
    "sc_listen",
    "sc_route",
    "sc_level",
];

const DETECTION_KEYS: [&str; 2] = ["rms", "peak"];
const STEREO_LINK_KEYS: [&str; 2] = ["average", "maximum"];
/// Calf's `sidechaingate_mode_names`, as the keys of the shared convention (the text in lower case, each run of anything
/// but letters and digits one `_`)
const MODE_KEYS: [&str; 10] = [
    "wideband_f1_off_f2_off",
    "high_gate_wide_f1_bell_f2_hp",
    "high_gate_split_f1_off_f2_hp",
    "low_gate_wide_f1_lp_f2_bell",
    "low_gate_split_f1_lp_f2_off",
    "weighted_1_f1_shelf_f2_shelf",
    "weighted_2_f1_shelf_f2_bell",
    "weighted_3_f1_bell_f2_shelf",
    "bandpass_1_f1_bp_f2_off",
    "bandpass_2_f1_hp_f2_lp",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-sidechaingate.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Input and Makeup (64 each) on the band the split modes' filter lifts by its Level (16, and a little more at the
    // filter's peak)
    tests: TestHints { max_level: 64.0 * 64.0 * 16.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-sidechaingate", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[RANGE], 0.000_015_849, 1.0, 0.061_25).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[THRESHOLD], 0.000_976_563, 1.0, 0.125).scale(Scale::Log).unit("dBFS"))
            .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 2.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[ATTACK], 0.01, 2000.0, 20.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[RELEASE], 0.01, 2000.0, 250.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[MAKEUP], 1.0, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[KNEE], 1.0, 8.0, 2.828_427_125).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[F1_FREQ], 10.0, 18_000.0, 250.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[F2_FREQ], 10.0, 18_000.0, 4_500.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[F1_LEVEL], 0.062_5, 16.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[F2_LEVEL], 0.062_5, 16.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[SC_LISTEN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[SC_ROUTE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[SC_LEVEL], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("coef"))
            .field(FieldSpec::choice("detection", &DETECTION_KEYS, "rms"))
            .field(FieldSpec::choice("stereo_link", &STEREO_LINK_KEYS, "maximum"))
            .field(FieldSpec::choice("sc_mode", &MODE_KEYS, "wideband_f1_off_f2_off")),
    ]
}

fn index_of(keys: &'static [&'static str]) -> impl Fn(&str) -> Option<usize> {
    move |k| keys.iter().position(|x| *x == k)
}

/// Calf's `expander_audio_module`: the curve from the settings (`set_params`, `update_curve`) and the detector with its
/// gain (`process`), the detector being the side chain
#[derive(Clone, Copy, Debug)]
struct Expander {
    rate: u32,
    /// Detection RMS (the squared level) or Peak; Stereo Link Average or Maximum
    rms: bool,
    average: bool,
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
    /// The smoothed detected level (Calf's `linSlope`)
    lin_slope: f32,
    /// The gain of the last sample (Calf's `meter_gate`)
    meter_gate: f32,
}

impl Expander {
    fn new(rms: bool, average: bool, rate: u32) -> Expander {
        Expander {
            rate,
            rms,
            average,
            range: 0.0,
            ratio: 1.0,
            knee: 1.0,
            makeup: 1.0,
            attack_coeff: 0.0,
            release_coeff: 0.0,
            lin_knee_stop: 0.0,
            thres: 0.0,
            knee_start: 0.0,
            knee_stop: 0.0,
            lin_slope: 0.0,
            meter_gate: 1.0,
        }
    }

    /// `set_params` and `update_curve`
    #[allow(clippy::too_many_arguments)]
    fn set_params(
        &mut self,
        attack: f32,
        release: f32,
        threshold: f32,
        ratio: f32,
        knee: f32,
        makeup: f32,
        range: f32,
    ) {
        self.range = range;
        self.ratio = ratio;
        self.knee = knee;
        self.makeup = makeup;
        let mut thr = threshold;
        if self.rms {
            thr *= thr;
        }
        let sr = self.rate as f32;
        self.attack_coeff = cmin(1.0, 1.0 / (attack * sr / 4000.0));
        self.release_coeff = cmin(1.0, 1.0 / (release * sr / 4000.0));
        let knee_sqrt = knee.sqrt();
        let lin_knee_start = thr / knee_sqrt;
        self.lin_knee_stop = thr * knee_sqrt;
        self.thres = thr.ln();
        self.knee_start = lin_knee_start.ln();
        self.knee_stop = self.lin_knee_stop.ln();
    }

    /// `output_gain`: the gain of a detected level below the knee's top
    fn output_gain(&self, lin_slope: f32) -> f32 {
        if lin_slope < self.lin_knee_stop {
            let slope = lin_slope.ln();
            let tratio = self.ratio;
            let mut gain = (slope - self.thres) * tratio + self.thres;
            let delta = tratio;
            if self.knee > 1.0 && slope > self.knee_start {
                gain = hermite_interpolation(
                    slope,
                    self.knee_start,
                    self.knee_stop,
                    (self.knee_start - self.thres) * tratio + self.thres,
                    self.knee_stop,
                    delta,
                    1.0,
                );
            }
            return cmax(self.range, (gain - slope).exp());
        }
        1.0
    }

    /// `process`: the gain applied to the pair by what the detector says
    #[inline]
    fn process(&mut self, pair: &mut [f32; 2], det: [f32; 2]) {
        let mut absample =
            if self.average { (det[0].abs() + det[1].abs()) * 0.5 } else { cmax(det[0].abs(), det[1].abs()) };
        if self.rms {
            absample *= absample;
        }
        self.lin_slope = sanitize_f(self.lin_slope);
        let coeff = if absample > self.lin_slope { self.attack_coeff } else { self.release_coeff };
        self.lin_slope += (absample - self.lin_slope) * coeff;
        let mut gain = 1.0_f32;
        if self.lin_slope > 0.0 {
            gain = self.output_gain(self.lin_slope);
        }
        pair[0] *= gain * self.makeup;
        pair[1] *= gain * self.makeup;
        self.meter_gate = gain;
    }
}

struct SidechainGate {
    knobs: Knobs<KNOBS>,
    rate: u32,
    filters: ScFilters,
    gate: Expander,
    meter_in: Vumeter,
    meter_out: Vumeter,
    gating: ReverseVumeter,
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl SidechainGate {
    fn new(knobs: Knobs<KNOBS>, rms: bool, average: bool, mode: usize, rate: u32) -> Self {
        let mut unit = SidechainGate {
            knobs,
            rate,
            filters: ScFilters::new(Mode::from_index(mode), rate),
            gate: Expander::new(rms, average, rate),
            meter_in: Vumeter::new(1.0, f64::from(rate)),
            meter_out: Vumeter::new(1.0, f64::from(rate)),
            gating: ReverseVumeter::new(1.0, f64::from(rate)),
            pos: 0,
        };
        // Calf's activation: the settings, then the curve
        unit.params_changed();
        unit
    }

    /// Calf's `params_changed` and the curve: the filters when their settings moved, then the expander's settings
    fn params_changed(&mut self) {
        let k = &self.knobs;
        self.filters.params_changed(k.get(F1_FREQ), k.get(F2_FREQ), k.get(F1_LEVEL), k.get(F2_LEVEL));
        self.gate.set_params(
            k.get(ATTACK),
            k.get(RELEASE),
            k.get(THRESHOLD),
            k.get(RATIO),
            k.get(KNEE),
            k.get(MAKEUP),
            k.get(RANGE),
        );
    }

    /// One frame
    fn sample(&mut self, in_l: f32, in_r: f32, key: Option<[f32; 2]>) -> [f32; 2] {
        let level_in = self.knobs.get(LEVEL_IN);
        let sc_level = self.knobs.get(SC_LEVEL);
        let route = self.knobs.get(SC_ROUTE) > 0.5;
        let listen = self.knobs.get(SC_LISTEN) > 0.0;
        // the input level
        let in_l = in_l * level_in;
        let in_r = in_r * level_in;
        // the side chain: the input, or the routed key when there is one
        let mut sc = [in_l * sc_level, in_r * sc_level];
        if route && let Some(k) = key {
            sc = [k[0] * sc_level, k[1] * sc_level];
        }
        let gate = &mut self.gate;
        let (ac, mc) = self.filters.run([in_l, in_r], sc, route, |pair, det| gate.process(pair, det));
        let out = if listen { mc } else { ac };
        self.meter_in.process(cmax(in_l, in_r));
        self.meter_out.process(cmax(out[0], out[1]));
        self.gating.process(self.gate.meter_gate);
        out
    }
}

impl Effect for SidechainGate {
    const SIDECHAIN: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        for (i, frame) in frames.iter_mut().enumerate() {
            if self.pos % RUN == 0 {
                self.params_changed();
            }
            self.pos += 1;
            *frame = self.sample(frame[0], frame[1], key.map(|k| k[i]));
        }
        self.filters.sanitize();
        let len = frames.len();
        self.meter_in.fall(len);
        self.meter_out.fall(len);
        self.gating.fall(len);
    }

    fn reset(&mut self) {
        self.filters.clear_state();
        self.gate.lin_slope = 0.0;
        self.gate.meter_gate = 1.0;
        self.meter_in = Vumeter::new(1.0, f64::from(self.rate));
        self.meter_out = Vumeter::new(1.0, f64::from(self.rate));
        self.gating = ReverseVumeter::new(1.0, f64::from(self.rate));
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.filters = old.filters;
        self.gate.lin_slope = old.gate.lin_slope;
        self.gate.meter_gate = old.gate.meter_gate;
        self.meter_in = old.meter_in;
        self.meter_out = old.meter_out;
        self.gating = old.gating;
        self.pos = old.pos;
        true
    }

    /// The live frame: Input and Output levels, their clip lights, Gating, F1 Active, F2 Active
    fn display(&mut self, frame: &mut [u8]) {
        let lit = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        let v = [
            self.meter_in.level,
            self.meter_out.level,
            lit(&self.meter_in),
            lit(&self.meter_out),
            self.gating.level,
            self.filters.f1_active,
            self.filters.f2_active,
        ];
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let rms = view.choice("detection", index_of(&DETECTION_KEYS))? == 0;
    let average = view.choice("stereo_link", index_of(&STEREO_LINK_KEYS))? == 0;
    let mode = view.choice("sc_mode", index_of(&MODE_KEYS))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(SidechainGate::new(knobs, rms, average, mode, rate)))
}
