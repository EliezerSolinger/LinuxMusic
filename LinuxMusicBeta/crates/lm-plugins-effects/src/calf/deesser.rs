//! Calf Deesser: a compressor that acts only on the sibilance. A side chain is taken from a band of the signal (a
//! high-pass at Split, with its Gain, then a peaking EQ at Peak with its Level and Peak Q), and the gain computer
//! reduces the signal by what the side chain says. Ported from Calf's `Deesser` (`modules_comp.cpp`,
//! `deesser_audio_module`, by Markus Schmidt; parameters from `metadata.cpp`; the gain computer from
//! `gain_reduction_audio_module`, see `primitives.rs`).
//!
//! Signal path, per sample and per side (the two sides keep their own filter memories; the detector is linked: the
//! louder side, or the average, as Calf's Laxity and Detection decide):
//! - the side chain: the input through the high-pass at Split (Q 0.707, the cutoff at 83 % of Split, its gain Gain)
//!   and the peaking EQ at Peak (its Level, its Peak Q);
//! - Wide (Mode 0): the gain computer reduces the whole input by the side chain's level;
//! - Split (Mode 1): the input is divided at Split into a low band (the low-pass at 117 % of Split) and a high band (the
//!   high-pass above, the same one that makes the side chain); the gain computer reduces the high band only, and the
//!   two bands are summed again. The high-pass runs twice a sample, once for the side chain and once for the band, as
//!   the original does (its memories are shared);
//! - S/C-Listen: the output is the side chain instead of the signal.
//!
//! The gain computer: Threshold, Ratio, a knee of 2.8 (Calf's fixed value), Laxity as the attack (in ms, the same
//! number) and 1.33 times Laxity as the release, Makeup (applied after the gain), Detection RMS (0) or Peak (1).
//!
//! Not ported: the unit's Bypass switch (the rack bypasses; at rest, Calf's crossfade does nothing). Latency: none (the
//! original reports none). The Ratio's top, Calf's "infinity" step of its log scale, is not reached (the ratio runs
//! from 1 to 20, as the schema's range). Mode and Detection are choice fields read at the build: a change takes a new
//! unit. Calf's graph of the filters (its line-graph redraw) has no sound and is not kept.
//!
//! Settings: Calf's `params_changed` runs once per run of its host (the renderer of `tools/ladspa-ab` and the rack's
//! bench both run 256-frame blocks), so the port refreshes the settings on a 256-frame grid counted from the build.
//!
//! Meters (the live frame, in Calf's order of the outputs): Detected (the peak of the side chain, falling 20 dB a
//! second), Gain Reduction (the lowest gain of the gain computer: a reverse meter that starts at 1), Active (1 for a
//! fifth of a second after a block whose gain went under 0.89, as Calf's LED), and Out (the clip light of Detected, set
//! when three samples in a row are over 0 dBFS, fading). Four little-endian `f32`s in that order.
//!
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Biquad, GainReduction, ReverseVumeter, Vumeter, cmax};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-deesser";

/// Calf's `params_changed` runs once per run of 256 frames (the LADSPA wrapper's run, and the reference's blocks)
const RUN: u64 = 256;
/// The live frame: Detected, Gain Reduction, Active, Out
pub const FRAME_BYTES: usize = 4 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters, the switch of the bypass and the
/// choices left out)
const THRESHOLD: usize = 0;
const RATIO: usize = 1;
const LAXITY: usize = 2;
const MAKEUP: usize = 3;
const F1_FREQ: usize = 4;
const F2_FREQ: usize = 5;
const F1_LEVEL: usize = 6;
const F2_LEVEL: usize = 7;
const F2_Q: usize = 8;
const SC_LISTEN: usize = 9;
const KNOBS: usize = 10;

const KEYS: [&str; KNOBS] =
    ["threshold", "ratio", "laxity", "makeup", "f1_freq", "f2_freq", "f1_level", "f2_level", "f2_q", "sc_listen"];

const DETECTION_KEYS: [&str; 2] = ["rms", "peak"];
const MODE_KEYS: [&str; 2] = ["wide", "split"];

/// Calf's knee of the gain computer (its constant in `deesser_audio_module::params_changed`)
const KNEE: f32 = 2.8;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-deesser.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Makeup (64 at the top) on the high band, which the Gain (16 at the top) lifts before the gain computer, over
    // the Split's high-pass at its peak: a steady state stays under about 1e3 (measured); the bound leaves room for the
    // transients of a random sweep of the settings
    tests: TestHints { max_level: 64.0 * 16.0 * 16.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-deesser", 1)
            .param(ParamSpec::new(KEYS[THRESHOLD], 0.000_976_563, 1.0, 0.125).scale(Scale::Log).unit("dBFS"))
            .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 3.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LAXITY], 1.0, 100.0, 15.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[MAKEUP], 1.0, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[F1_FREQ], 10.0, 18_000.0, 6_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[F2_FREQ], 10.0, 18_000.0, 4_500.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[F1_LEVEL], 0.062_5, 16.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[F2_LEVEL], 0.062_5, 16.0, 4.0).scale(Scale::Log).unit("dBFS"))
            .param(ParamSpec::new(KEYS[F2_Q], 0.1, 100.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[SC_LISTEN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("detection", &DETECTION_KEYS, "rms"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "wide")),
    ]
}

fn mode_from_key(key: &str) -> Option<f32> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as f32)
}

fn detection_from_key(key: &str) -> Option<f32> {
    DETECTION_KEYS.iter().position(|k| *k == key).map(|p| p as f32)
}

/// The memories and the coefficients of the unit: the side chain's high-pass (`hp`), the low band (`lp`), the peaking
/// EQ (`peak`), one per side; the gain computer; the meters; the LED's count (Calf's `detected_led`, in frames).
/// The `*_old` values are Calf's: the settings the coefficients were last computed for.
struct Deesser {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// Mode 1 (Split) is on
    split: bool,
    /// Detection: 0 RMS, 1 Peak
    detection: f32,
    hp: [Biquad; 2],
    lp: [Biquad; 2],
    peak: [Biquad; 2],
    f1_freq_old: f32,
    f2_freq_old: f32,
    f1_level_old: f32,
    f2_level_old: f32,
    f2_q_old: f32,
    comp: GainReduction,
    meter_detected: Vumeter,
    meter_gr: ReverseVumeter,
    detected_led: u32,
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl Deesser {
    fn new(knobs: Knobs<KNOBS>, split: bool, detection: f32, rate: u32) -> Deesser {
        let mut unit = Deesser {
            knobs,
            rate,
            split,
            detection,
            hp: [Biquad::default(); 2],
            lp: [Biquad::default(); 2],
            peak: [Biquad::default(); 2],
            f1_freq_old: 0.0,
            f2_freq_old: 0.0,
            f1_level_old: 0.0,
            f2_level_old: 0.0,
            f2_q_old: 0.0,
            comp: GainReduction::new(rate),
            meter_detected: Vumeter::new(1.0, f64::from(rate)),
            meter_gr: ReverseVumeter::new(1.0, f64::from(rate)),
            detected_led: 0,
            pos: 0,
        };
        // Calf's activation runs the settings once before the first run
        unit.params_changed();
        unit
    }

    /// Calf's `params_changed`: the side chain's filters when their settings moved (the high-pass and the low-pass at
    /// Split, the peaking EQ at Peak; the second side takes the first side's coefficients, its memories kept), then the
    /// gain computer's settings and curve
    fn params_changed(&mut self) {
        let f1 = self.knobs.get(F1_FREQ);
        let f2 = self.knobs.get(F2_FREQ);
        let f1_level = self.knobs.get(F1_LEVEL);
        let f2_level = self.knobs.get(F2_LEVEL);
        let f2_q = self.knobs.get(F2_Q);
        if f1 != self.f1_freq_old
            || f1_level != self.f1_level_old
            || f2 != self.f2_freq_old
            || f2_level != self.f2_level_old
            || f2_q != self.f2_q_old
        {
            let q = 0.707_f32;
            let sr = self.rate as f32;
            // (Calf multiplies the float frequency by a double, then takes the float)
            self.hp[0].set_hp_rbj((f64::from(f1) * (1.0 - 0.17)) as f32, q, sr, f1_level);
            let hp = self.hp[0];
            self.hp[1].copy_coeffs(&hp);
            self.lp[0].set_lp_rbj((f64::from(f1) * (1.0 + 0.17)) as f32, q, sr, 1.0);
            let lp = self.lp[0];
            self.lp[1].copy_coeffs(&lp);
            self.peak[0].set_peakeq_rbj(f64::from(f2), f64::from(f2_q), f64::from(f2_level), f64::from(sr));
            let pk = self.peak[0];
            self.peak[1].copy_coeffs(&pk);
            self.f1_freq_old = f1;
            self.f1_level_old = f1_level;
            self.f2_freq_old = f2;
            self.f2_level_old = f2_level;
            self.f2_q_old = f2_q;
        }
        let laxity = self.knobs.get(LAXITY);
        self.comp.set_params(
            laxity,
            (f64::from(laxity) * 1.33) as f32,
            self.knobs.get(THRESHOLD),
            self.knobs.get(RATIO),
            KNEE,
            self.knobs.get(MAKEUP),
            self.detection,
            0.0,
        );
        self.comp.update_curve();
    }

    /// One frame: the side chain, the split or the whole, the gain computer, the switch to the side chain. Returns the
    /// output and the gain (Calf's `comp` level)
    #[inline]
    fn sample(&mut self, input: [f32; 2]) -> ([f32; 2], f32) {
        let [in_l, in_r] = input;
        // the side chain: the high-pass at Split, then the peaking EQ at Peak (Calf keeps each as a float)
        let left_sc = self.peak[0].process(self.hp[0].process(f64::from(in_l))) as f32;
        let right_sc = self.peak[1].process(self.hp[1].process(f64::from(in_r))) as f32;
        let left_mc = left_sc;
        let right_mc = right_sc;
        let (mut left_ac, mut right_ac) = (in_l, in_r);
        if self.split {
            self.hp[0].sanitize();
            self.hp[1].sanitize();
            let mut left_rc = self.hp[0].process(f64::from(in_l)) as f32;
            let mut right_rc = self.hp[1].process(f64::from(in_r)) as f32;
            self.comp.process_detected(&mut left_rc, &mut right_rc, left_sc, right_sc);
            left_ac = self.lp[0].process(f64::from(in_l)) as f32;
            right_ac = self.lp[1].process(f64::from(in_r)) as f32;
            left_ac += left_rc;
            right_ac += right_rc;
        } else {
            self.comp.process_detected(&mut left_ac, &mut right_ac, left_sc, right_sc);
        }
        let out = if self.knobs.get(SC_LISTEN) > 0.0 { [left_mc, right_mc] } else { [left_ac, right_ac] };
        let detected = cmax(left_mc.abs(), right_mc.abs());
        let comp = self.comp.meter_comp;
        self.meter_detected.process(detected);
        self.meter_gr.process(comp);
        (out, comp)
    }
}

impl Effect for Deesser {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // Calf's LED counts down by the run's length; the lowest gain of the run lights it again below 0.89
        self.detected_led -= self.detected_led.min(frames.len() as u32);
        let mut gain = 1.0_f32;
        for frame in frames.iter_mut() {
            if self.pos % RUN == 0 {
                self.params_changed();
            }
            self.pos += 1;
            let (out, comp) = self.sample(*frame);
            // std::min(comp, gain)
            gain = if gain < comp { gain } else { comp };
            *frame = out;
        }
        if gain < 0.89 {
            self.detected_led = self.rate >> 3;
        }
        for f in self.hp.iter_mut().chain(self.lp.iter_mut()).chain(self.peak.iter_mut()) {
            f.sanitize();
        }
        self.meter_detected.fall(frames.len());
        self.meter_gr.fall(frames.len());
    }

    fn reset(&mut self) {
        for f in self.hp.iter_mut().chain(self.lp.iter_mut()).chain(self.peak.iter_mut()) {
            f.clear_state();
        }
        self.comp.clear_envelope();
        self.meter_detected = Vumeter::new(1.0, f64::from(self.rate));
        self.meter_gr = ReverseVumeter::new(1.0, f64::from(self.rate));
        self.detected_led = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.hp = old.hp;
        self.lp = old.lp;
        self.peak = old.peak;
        self.f1_freq_old = old.f1_freq_old;
        self.f2_freq_old = old.f2_freq_old;
        self.f1_level_old = old.f1_level_old;
        self.f2_level_old = old.f2_level_old;
        self.f2_q_old = old.f2_q_old;
        self.comp = old.comp;
        self.meter_detected = old.meter_detected;
        self.meter_gr = old.meter_gr;
        self.detected_led = old.detected_led;
        self.pos = old.pos;
        true
    }

    /// The live frame: Detected, Gain Reduction, Active (1 or 0), Out (the clip light of Detected, 1 or 0)
    fn display(&mut self, frame: &mut [u8]) {
        let values = [
            self.meter_detected.level,
            self.meter_gr.level,
            if self.detected_led > 0 { 1.0 } else { 0.0 },
            if self.meter_detected.clip > 0.0 { 1.0 } else { 0.0 },
        ];
        put_f32s(frame, &values);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let split = view.choice("mode", mode_from_key)? > 0.5;
    let detection = view.choice("detection", detection_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Deesser::new(knobs, split, detection, rate)))
}
