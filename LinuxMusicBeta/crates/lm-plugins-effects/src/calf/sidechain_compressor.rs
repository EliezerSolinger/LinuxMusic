//! Calf Sidechain Compressor: a stereo compressor whose detector hears a filtered copy of the input, or an external
//! key (the unit's sidechain input). Ported from Calf's `SidechainCompressor` (`modules_comp.cpp`,
//! `sidechaincompressor_audio_module`, by Markus Schmidt; parameters from `metadata.cpp`; the gain computer is
//! `gain_reduction_audio_module`, see `primitives.rs`; the filters are `biquad_d2` of `biquad.h`).
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample, as the original has it: each side is multiplied by Input; the detector's signal (the
//! side chain) is that, times S/C Level, or, with S/C Route on, the unit's sidechain input times S/C Level (the key
//! is not scaled by Input; with S/C Route on and nothing routed to the key input the unit hears its own signal, as
//! with Route off). The S/C Mode decides how the side chain is filtered by F1 and F2 (Q 0.707):
//! - Wideband: not filtered; Deesser wide (F1 bell, F2 high-pass), Derumbler wide (F1 low-pass, F2 bell), Weighted 1
//!   (shelf, shelf), 2 (shelf, bell), 3 (bell, shelf), Bandpass 2 (F1 high-pass, F2 low-pass): the side chain through
//!   F1 then F2, the whole signal compressed by it; Bandpass 1: through F1 only;
//! - Deesser split and Derumbler split: the signal is divided in two bands (the low-pass and the high-pass of the
//!   split frequency, 17 % either side of it), the gain computer reduces only the band that is the "top" (the
//!   high-pass of F2 for the deesser, the low-pass of F1 for the derumbler) by the side chain, and the bands are
//!   summed again.
//!
//! The gain computer: Threshold, Ratio, Knee, Attack and Release (ms), Makeup, Detection (RMS or peak) and Stereo Link
//! (the average of the two sides or the louder one). S/C Listen: the output is what the detector hears. Mix: the
//! compressed signal against the dry input (the dry is the input before Input; with S/C Listen on the mix is not
//! applied).
//!
//! Not ported: the unit's Bypass switch (the rack bypasses), and Calf's graph of the filters (its line-graph redraw
//! has no sound). The Ratio's top, Calf's "infinity" step of its log scale, is not reached (the ratio runs from 1 to
//! 20, as the other compressors' schema has it). Detection, Stereo Link and S/C Mode are choice fields read at the
//! build (a change takes a new unit); their keys are the texts of Calf's lists. Settings: Calf's `params_changed`
//! runs once per run of its host (256 frames in the renderer of `tools/ladspa-ab` and in the rack's bench), so the
//! port refreshes them on a 256-frame grid counted from the build. Input, S/C Level, Mix, S/C Route and S/C Listen
//! are read at each sample, as the original reads them.
//!
//! The sidechain input: the effect has a stereo key input (`sidechain`, [`crate::effect::sidechain_ports`]).
//!
//! Latency: none. Meters (the live frame, in Calf's order of the outputs): Input and Output (peaks, falling 20 dB a
//! second), their clip lights (three samples over 0 dBFS, fading), Gain Reduction (a reverse meter that starts at 1),
//! and the LEDs F1 Active and F2 Active (0, 0.5 or 1: constants of the mode, as the original writes them). Seven
//! little-endian `f32`s.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{GainReduction, ReverseVumeter, Vumeter, cmax};
use crate::calf::sidechain_filters::{Mode, ScFilters};
use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "calf-sidechaincompressor";

/// Calf's `params_changed` runs once per run of 256 frames (the renderer's and the bench's blocks)
const RUN: u64 = 256;
/// The live frame: Input, Output, their clip lights, Gain Reduction, F1 Active, F2 Active
pub const FRAME_BYTES: usize = 7 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters, the bypass and the choices left out)
const LEVEL_IN: usize = 0;
const THRESHOLD: usize = 1;
const RATIO: usize = 2;
const ATTACK: usize = 3;
const RELEASE: usize = 4;
const MAKEUP: usize = 5;
const KNEE: usize = 6;
const F1_FREQ: usize = 7;
const F2_FREQ: usize = 8;
const F1_LEVEL: usize = 9;
const F2_LEVEL: usize = 10;
const SC_LISTEN: usize = 11;
const SC_ROUTE: usize = 12;
const SC_LEVEL: usize = 13;
const MIX: usize = 14;
const KNOBS: usize = 15;

const KEYS: [&str; KNOBS] = [
    "level_in",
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
    "mix",
];

const DETECTION_KEYS: [&str; 2] = ["rms", "peak"];
const STEREO_LINK_KEYS: [&str; 2] = ["average", "maximum"];
/// Calf's `sidechaincompressor_mode_names`, as the keys of the shared convention (the text in lower case, each run of
/// anything but letters and digits one `_`)
const MODE_KEYS: [&str; 10] = [
    "wideband_f1_off_f2_off",
    "deesser_wide_f1_bell_f2_hp",
    "deesser_split_f1_off_f2_hp",
    "derumbler_wide_f1_lp_f2_bell",
    "derumbler_split_f1_lp_f2_off",
    "weighted_1_f1_shelf_f2_shelf",
    "weighted_2_f1_shelf_f2_bell",
    "weighted_3_f1_bell_f2_shelf",
    "bandpass_1_f1_bp_f2_off",
    "bandpass_2_f1_hp_f2_lp",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-sidechaincompressor.name",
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
        NodeSchema::new("plugin:calf-sidechaincompressor", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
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
            .param(ParamSpec::new(KEYS[MIX], 0.0, 1.0, 1.0).unit("%"))
            .field(FieldSpec::choice("detection", &DETECTION_KEYS, "rms"))
            .field(FieldSpec::choice("stereo_link", &STEREO_LINK_KEYS, "maximum"))
            .field(FieldSpec::choice("sc_mode", &MODE_KEYS, "wideband_f1_off_f2_off")),
    ]
}

fn index_of(keys: &'static [&'static str]) -> impl Fn(&str) -> Option<usize> {
    move |k| keys.iter().position(|x| *x == k)
}

struct SidechainCompressor {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// Detection (0 RMS, 1 peak) and Stereo Link (0 average, 1 maximum), from the fields
    detection: f32,
    stereo_link: f32,
    /// The side chain's filters, by the mode
    filters: ScFilters,
    comp: GainReduction,
    meter_in: Vumeter,
    meter_out: Vumeter,
    reduction: ReverseVumeter,
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl SidechainCompressor {
    fn new(knobs: Knobs<KNOBS>, detection: f32, stereo_link: f32, mode: usize, rate: u32) -> Self {
        let mut unit = SidechainCompressor {
            knobs,
            rate,
            detection,
            stereo_link,
            filters: ScFilters::new(Mode::from_index(mode), rate),
            comp: GainReduction::new(rate),
            meter_in: Vumeter::new(1.0, f64::from(rate)),
            meter_out: Vumeter::new(1.0, f64::from(rate)),
            reduction: ReverseVumeter::new(1.0, f64::from(rate)),
            pos: 0,
        };
        // Calf's activation: the settings, then the curve
        unit.params_changed();
        unit
    }

    /// Calf's `params_changed`: the filters when their settings moved, then the gain computer's settings and curve
    fn params_changed(&mut self) {
        let k = &self.knobs;
        self.filters.params_changed(k.get(F1_FREQ), k.get(F2_FREQ), k.get(F1_LEVEL), k.get(F2_LEVEL));
        self.comp.set_params(
            k.get(ATTACK),
            k.get(RELEASE),
            k.get(THRESHOLD),
            k.get(RATIO),
            k.get(KNEE),
            k.get(MAKEUP),
            self.detection,
            self.stereo_link,
        );
        self.comp.update_curve();
    }

    /// One frame
    fn sample(&mut self, in_l: f32, in_r: f32, key: Option<[f32; 2]>) -> [f32; 2] {
        let (l_dry, r_dry) = (in_l, in_r);
        let level_in = self.knobs.get(LEVEL_IN);
        let sc_level = self.knobs.get(SC_LEVEL);
        let mix = self.knobs.get(MIX);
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
        let comp = &mut self.comp;
        let (ac, mc) = self.filters.run([in_l, in_r], sc, route, |pair, det| {
            let [l, r] = pair;
            comp.process_detected(l, r, det[0], det[1]);
        });
        let (out_l, out_r) = if listen {
            (mc[0], mc[1])
        } else {
            let dry = mix * -1.0 + 1.0;
            (ac[0] * mix + l_dry * dry, ac[1] * mix + r_dry * dry)
        };
        self.meter_in.process(cmax(in_l, in_r));
        self.meter_out.process(cmax(out_l, out_r));
        self.reduction.process(self.comp.meter_comp);
        [out_l, out_r]
    }
}

impl Effect for SidechainCompressor {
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
        self.reduction.fall(len);
    }

    fn reset(&mut self) {
        self.filters.clear_state();
        self.comp.clear_envelope();
        self.meter_in = Vumeter::new(1.0, f64::from(self.rate));
        self.meter_out = Vumeter::new(1.0, f64::from(self.rate));
        self.reduction = ReverseVumeter::new(1.0, f64::from(self.rate));
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.filters = old.filters;
        self.comp = old.comp;
        self.meter_in = old.meter_in;
        self.meter_out = old.meter_out;
        self.reduction = old.reduction;
        self.pos = old.pos;
        true
    }

    /// The live frame: Input and Output levels, their clip lights, Gain Reduction, F1 Active, F2 Active
    fn display(&mut self, frame: &mut [u8]) {
        let lit = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        let v = [
            self.meter_in.level,
            self.meter_out.level,
            lit(&self.meter_in),
            lit(&self.meter_out),
            self.reduction.level,
            self.filters.f1_active,
            self.filters.f2_active,
        ];
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let detection = view.choice("detection", index_of(&DETECTION_KEYS))? as f32;
    let stereo_link = view.choice("stereo_link", index_of(&STEREO_LINK_KEYS))? as f32;
    let mode = view.choice("sc_mode", index_of(&MODE_KEYS))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(SidechainCompressor::new(knobs, detection, stereo_link, mode, rate)))
}
