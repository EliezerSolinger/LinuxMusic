//! Calf Multiband Gate: the signal split into four bands by a crossover, each band run through its own expander (a gate
//! that turns the band down under its threshold, by a ratio, with a knee and a limit on how far it goes down), then
//! the bands are summed. Ported from Calf's `MultibandGate` (`modules_comp.cpp`, `multibandgate_audio_module`, whose
//! four strips are `expander_audio_module`s by Damien Zammit on Thor Harald Johansen's compressor; the crossover from
//! `audio_fx.cpp`, class `crossover`; the meters from `calf/vumeter.h` and `calf/plugin_tools.h`; parameters from
//! `metadata.cpp`, the defaults and ranges as they are).
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample, as the original has it: each side is multiplied by Input Gain and goes into the crossover,
//! which splits it into four bands (Split 1/2, 2/3, 3/4; each band is the low-pass of the split above it times the
//! high-pass of the split below it). Filter Mode chooses the sections: LR4 (two sections, Q 0.707 each) or LR8 (four
//! sections, Q 0.54 and 1.34 at each split). A band is gated by its own expander: the level that it measures is the
//! pair itself, Maximum of the two sides (Detection RMS squares it, Peak takes it as it is), smoothed by Calf's attack
//! and release (a one-pole with the coefficient 1 / (time x sample rate / 4000), at most 1). Below the threshold the
//! gain falls by the ratio, with the knee as a Hermite curve, and never under Reduction; each side of the band is
//! multiplied by the gain times Makeup. A band with Bypass on passes unchanged. While a band is soloed, only the
//! soloed bands are heard (the others are not run and add nothing). The bands are summed and multiplied by Output
//! Gain.
//!
//! Not ported: the unit's global Bypass switch (the rack's bypass takes its place), and the ratio's top step, Calf's
//! "infinity" (the log-with-infinity scale): the ratio runs from 1 to 20 here, as in the Calf Gate port. The stereo
//! link is fixed at Maximum, as the unit sets it (it is not a parameter of the unit).
//!
//! Detection (per band) and Filter Mode are choice fields, read at the build: a change takes a new unit.
//!
//! The settings: Calf runs its `params_changed` once per run of its host (the renderer of `tools/ladspa-ab` and the
//! rack's bench both run 256-frame blocks), and its crossover follows the split frequencies through that. This port
//! does the same on a 256-frame grid counted from the build, as the Multiband Compressor port does: the expanders'
//! curves are set at the same grid.
//!
//! Latency: none (the original reports none: the crossover is recursive and the expanders have no look-ahead).
//!
//! Meters (the live frame): Calf's output parameters in their order: the peaks of In L, In R, Out L, Out R (falling
//! 20 dB a second), their clip lights (three samples over 0 dBFS, fading), then for each band, in order, its Gating
//! (the expander's gain, a reverse meter that starts at 1) and its Output (the band's peak after its gain). Sixteen
//! little-endian `f32`s in that order: four levels, four clip flags (0 or 1), then Gating 1, Output 1, ... Gating 4,
//! Output 4. The values are those after the last sample of the piece, before they age, as Calf writes them.
//!
//! Mono (a last odd channel): the two sides of the unit are alike on one signal, so a mono copy is the left side of the
//! stereo unit on the same signal (the Maximum detector sees the same level).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{CROSSOVER_BANDS, Crossover, Vumeter, cmax, cmin, hermite_interpolation, sanitize_f};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-multibandgate";

/// The bands (Calf's four strips) and the crossover's split frequencies
const BANDS: usize = CROSSOVER_BANDS;
/// Calf's `params_changed` runs once per run of 256 frames (its `MAX_SAMPLE_RUN`, and the reference's blocks)
const RUN: u64 = 256;
/// The live frame: 4 levels, 4 clip flags, then Gating and Output for each band
pub const FRAME_BYTES: usize = (8 + 2 * BANDS) * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters and the choice fields left out)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const FREQ: [usize; 3] = [2, 3, 4];
const NOTEBOOK: usize = 5;
/// Per band: range (Reduction), threshold, ratio, attack, release, makeup, knee, bypass, solo
const BAND_BASE: usize = 6;
const PER_BAND: usize = 9;
const RANGE: usize = 0;
const THRESHOLD: usize = 1;
const RATIO: usize = 2;
const ATTACK: usize = 3;
const RELEASE: usize = 4;
const MAKEUP: usize = 5;
const KNEE: usize = 6;
const BYPASS: usize = 7;
const SOLO: usize = 8;
const KNOBS: usize = BAND_BASE + BANDS * PER_BAND;

/// The meters, in Calf's order: In L, In R, Out L, Out R, then Output and Gating of each band
const METERS: usize = 4 + 2 * BANDS;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "freq0",
    "freq1",
    "freq2",
    "notebook",
    "range0",
    "threshold0",
    "ratio0",
    "attack0",
    "release0",
    "makeup0",
    "knee0",
    "bypass0",
    "solo0",
    "range1",
    "threshold1",
    "ratio1",
    "attack1",
    "release1",
    "makeup1",
    "knee1",
    "bypass1",
    "solo1",
    "range2",
    "threshold2",
    "ratio2",
    "attack2",
    "release2",
    "makeup2",
    "knee2",
    "bypass2",
    "solo2",
    "range3",
    "threshold3",
    "ratio3",
    "attack3",
    "release3",
    "makeup3",
    "knee3",
    "bypass3",
    "solo3",
];

const MODE_KEYS: [&str; 2] = ["lr4", "lr8"];
const DETECTION_KEYS: [&str; BANDS] = ["detection0", "detection1", "detection2", "detection3"];
/// Calf's detection choices (`multibandcompressor_detection_names`), RMS first
const DETECTION_CHOICES: [&str; 2] = ["rms", "peak"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-multibandgate.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Input Gain, the makeup of a band and Output Gain (64 each at the top of their ranges), over the four bands
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:calf-multibandgate", 1)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[FREQ[0]], 10.0, 20_000.0, 120.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[1]], 10.0, 20_000.0, 1000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[2]], 10.0, 20_000.0, 6000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[NOTEBOOK], 0.0, 3.0, 0.0).scale(Scale::Stepped));
    for band in 0..BANDS {
        let k = |which: usize| KEYS[BAND_BASE + band * PER_BAND + which];
        schema = schema
            .param(ParamSpec::new(k(RANGE), 0.000_015_849, 1.0, 0.061_25).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(k(THRESHOLD), 0.000_976_563, 1.0, 0.25).scale(Scale::Log).unit("dBFS"))
            .param(ParamSpec::new(k(RATIO), 1.0, 20.0, 2.0).scale(Scale::Log))
            .param(ParamSpec::new(k(ATTACK), 0.01, 2000.0, 150.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(k(RELEASE), 0.01, 2000.0, 300.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(k(MAKEUP), 1.0, 64.0, 2.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(k(KNEE), 1.0, 8.0, 2.828_427_125).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(k(BYPASS), 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(k(SOLO), 0.0, 1.0, 0.0).scale(Scale::Stepped));
    }
    schema = schema.field(FieldSpec::choice("mode", &MODE_KEYS, "lr8"));
    for key in DETECTION_KEYS {
        schema = schema.field(FieldSpec::choice(key, &DETECTION_CHOICES, "rms"));
    }
    vec![schema]
}

/// The live frame at rest: the levels and the clips at 0, each band's gating at 1
fn rest_frame() -> [f32; 8 + 2 * BANDS] {
    let mut v = [0.0_f32; 8 + 2 * BANDS];
    for b in 0..BANDS {
        v[8 + 2 * b] = 1.0;
    }
    v
}

fn mode_from_key(key: &str) -> Option<u8> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

fn detection_from_key(key: &str) -> Option<f32> {
    DETECTION_CHOICES.iter().position(|k| *k == key).map(|p| p as f32)
}

/// Calf's `expander_audio_module` (`modules_comp.cpp`, Damien Zammit's expander on Thor Harald Johansen's
/// compressor), one band's gate: its curve, its envelope, its two meters. The stereo link is Maximum (the unit's
/// value): the level is the louder of the two sides, and the gain is applied to both.
#[derive(Clone, Copy, Debug)]
struct Expander {
    attack: f32,
    release: f32,
    threshold: f32,
    ratio: f32,
    knee: f32,
    makeup: f32,
    /// 0 for RMS, 1 for Peak
    detection: f32,
    /// 1 when the band is bypassed (its gain is not applied, and its meters show 0 and 1)
    bypass: f32,
    range: f32,
    attack_coeff: f32,
    release_coeff: f32,
    lin_knee_stop: f32,
    thres: f32,
    knee_start: f32,
    knee_stop: f32,
    /// The smoothed detected level (Calf's `linSlope`)
    lin_slope: f32,
    srate: u32,
    /// The peak of the band after its gain, and the gain (the expander's output and gating levels)
    meter_out: f32,
    meter_gate: f32,
}

impl Expander {
    fn new(srate: u32) -> Expander {
        Expander {
            attack: 0.0,
            release: 0.0,
            threshold: 0.0,
            ratio: 1.0,
            knee: 1.0,
            makeup: 1.0,
            detection: 0.0,
            bypass: 0.0,
            range: 1.0,
            attack_coeff: 1.0,
            release_coeff: 1.0,
            lin_knee_stop: 0.0,
            thres: 0.0,
            knee_start: 0.0,
            knee_stop: 0.0,
            lin_slope: 0.0,
            srate,
            meter_out: 0.0,
            meter_gate: 1.0,
        }
    }

    /// Calf's `activate`: a run on silence (the level is 0, the gain 1, the output 0)
    fn activate(&mut self) {
        self.update_curve();
        self.lin_slope = 0.0;
        self.meter_out = 0.0;
        self.meter_gate = 1.0;
    }

    /// `set_params` (the stereo link is Maximum, so it is not passed): the settings of the band; a muted band's
    /// meters read silence
    #[allow(clippy::too_many_arguments)]
    fn set_params(
        &mut self,
        att: f32,
        rel: f32,
        thr: f32,
        rat: f32,
        kn: f32,
        mak: f32,
        det: f32,
        byp: f32,
        mu: f32,
        ran: f32,
    ) {
        self.attack = att;
        self.release = rel;
        self.threshold = thr;
        self.ratio = rat;
        self.knee = kn;
        self.makeup = mak;
        self.detection = det;
        self.bypass = byp;
        self.range = ran;
        // a muted band is not run: its meters read silence (its output 0, its gating 1)
        if mu > 0.0 {
            self.meter_out = 0.0;
            self.meter_gate = 1.0;
        }
    }

    /// `update_curve`: the attack and release coefficients and the knee and the threshold in the log domain
    fn update_curve(&mut self) {
        let rms = self.detection == 0.0;
        let mut lin_threshold = self.threshold;
        if rms {
            lin_threshold *= lin_threshold;
        }
        let sr = self.srate as f32;
        self.attack_coeff = cmin(1.0, 1.0 / (self.attack * sr / 4000.0));
        self.release_coeff = cmin(1.0, 1.0 / (self.release * sr / 4000.0));
        let knee_sqrt = self.knee.sqrt();
        let lin_knee_start = lin_threshold / knee_sqrt;
        self.lin_knee_stop = lin_threshold * knee_sqrt;
        self.thres = lin_threshold.ln();
        self.knee_start = lin_knee_start.ln();
        self.knee_stop = self.lin_knee_stop.ln();
    }

    /// `expander_audio_module::output_gain`: the gain of a detected level, from the curve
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

    /// `expander_audio_module::process` with the pair as its own detector (Maximum), applied to the pair in place
    fn process(&mut self, left: &mut f32, right: &mut f32) {
        if self.bypass < 0.5 {
            let rms = self.detection == 0.0;
            let mut absample = cmax(left.abs(), right.abs());
            if rms {
                absample *= absample;
            }
            self.lin_slope = sanitize_f(self.lin_slope);
            let coeff = if absample > self.lin_slope { self.attack_coeff } else { self.release_coeff };
            self.lin_slope += (absample - self.lin_slope) * coeff;
            let mut gain = 1.0_f32;
            if self.lin_slope > 0.0 {
                gain = self.output_gain(self.lin_slope);
            }
            *left *= gain * self.makeup;
            *right *= gain * self.makeup;
            self.meter_out = cmax(left.abs(), right.abs());
            self.meter_gate = gain;
        }
    }
}

/// The meter of Calf's `vumeters` for meter `index` (the order of `set_sample_rate`'s table): a reverse meter, starting
/// at 1, for the gating of each band (the odd ones from 5), a peak meter otherwise
fn meter_for(index: usize, rate: u32) -> Vumeter {
    let mut m = Vumeter::new(1.0, f64::from(rate));
    // Calf's `meter.reverse = lvls[i] < -1`: the gating meters, the odd ones from 5
    if index >= 5 && index % 2 == 1 {
        m.set_reverse(true);
    }
    m
}

struct MultibandGate {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// The crossover's mode from the field: 0 LR4, 1 LR8
    mode: u8,
    /// The detection of each band from the fields: 0 RMS, 1 Peak
    detection: [f32; BANDS],
    crossover: Crossover,
    strips: [Expander; BANDS],
    solo: [bool; BANDS],
    no_solo: bool,
    meters: [Vumeter; METERS],
    /// The live frame's values as the last sample left them, before the meters age
    shown: [f32; 8 + 2 * BANDS],
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl MultibandGate {
    fn new(knobs: Knobs<KNOBS>, mode: u8, detection: [f32; BANDS], rate: u32) -> MultibandGate {
        let mut meters = [Vumeter::new(1.0, f64::from(rate)); METERS];
        for (i, m) in meters.iter_mut().enumerate() {
            *m = meter_for(i, rate);
        }
        let shown = rest_frame();
        let mut unit = MultibandGate {
            knobs,
            rate,
            mode,
            detection,
            crossover: Crossover::new(rate),
            strips: [Expander::new(rate); BANDS],
            solo: [false; BANDS],
            no_solo: true,
            meters,
            shown,
            pos: 0,
        };
        // Calf's activation: the settings, then each strip's start
        unit.params_changed();
        for s in &mut unit.strips {
            s.activate();
        }
        unit
    }

    /// Calf's `params_changed` (and each strip's `update_curve`, which Calf runs at the start of each run)
    fn params_changed(&mut self) {
        let k = &self.knobs;
        for b in 0..BANDS {
            self.solo[b] = k.get(BAND_BASE + b * PER_BAND + SOLO) > 0.0;
        }
        self.no_solo = !self.solo.iter().any(|s| *s);
        self.crossover.set_mode(i32::from(self.mode) + 1);
        for (b, index) in FREQ.iter().enumerate() {
            self.crossover.set_filter(b, k.get(*index), false);
        }
        for b in 0..BANDS {
            let base = BAND_BASE + b * PER_BAND;
            let mute = if self.solo[b] || self.no_solo { 0.0 } else { 1.0 };
            let strip = &mut self.strips[b];
            strip.set_params(
                k.get(base + ATTACK),
                k.get(base + RELEASE),
                k.get(base + THRESHOLD),
                k.get(base + RATIO),
                k.get(base + KNEE),
                k.get(base + MAKEUP),
                self.detection[b],
                k.get(base + BYPASS),
                mute,
                k.get(base + RANGE),
            );
            strip.update_curve();
        }
    }

    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let level_in = self.knobs.get(LEVEL_IN);
        let inl = in_l * level_in;
        let inr = in_r * level_in;
        self.crossover.process([inl, inr]);
        let mut out_l = 0.0_f32;
        let mut out_r = 0.0_f32;
        for b in 0..BANDS {
            if self.solo[b] || self.no_solo {
                let mut left = self.crossover.out[0][b];
                let mut right = self.crossover.out[1][b];
                self.strips[b].process(&mut left, &mut right);
                out_l += left;
                out_r += right;
            }
        }
        let level_out = self.knobs.get(LEVEL_OUT);
        out_l *= level_out;
        out_r *= level_out;
        let mut values = [0.0_f32; METERS];
        values[..4].copy_from_slice(&[inl, inr, out_l, out_r]);
        for b in 0..BANDS {
            let bypassed = self.knobs.get(BAND_BASE + b * PER_BAND + BYPASS) > 0.5;
            let (out, gate) = if bypassed { (0.0, 1.0) } else { (self.strips[b].meter_out, self.strips[b].meter_gate) };
            values[4 + 2 * b] = out;
            values[5 + 2 * b] = gate;
        }
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        [out_l, out_r]
    }
}

impl Effect for MultibandGate {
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
        // Calf writes the meters' values as they stand after the last sample, then ages them
        let clip = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        for i in 0..4 {
            self.shown[i] = self.meters[i].level;
            self.shown[4 + i] = clip(&self.meters[i]);
        }
        for b in 0..BANDS {
            self.shown[8 + 2 * b] = self.meters[5 + 2 * b].level;
            self.shown[9 + 2 * b] = self.meters[4 + 2 * b].level;
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// Calf's `activate` and `meters.init`: the levels and the expanders start at rest, the gating meters at 1
    fn reset(&mut self) {
        self.crossover.clear_states();
        for s in &mut self.strips {
            s.lin_slope = 0.0;
        }
        for (i, m) in self.meters.iter_mut().enumerate() {
            *m = meter_for(i, self.rate);
        }
        self.shown = rest_frame();
    }

    /// The crossover, the expanders and the meters go on where they were
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.crossover = old.crossover;
        self.strips = old.strips;
        self.solo = old.solo;
        self.no_solo = old.no_solo;
        self.meters = old.meters;
        self.shown = old.shown;
        self.pos = old.pos;
        true
    }

    /// The live frame: In L, In R, Out L, Out R, their clip lights, then Gating and Output of each band
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", mode_from_key)?;
    let mut detection = [0.0_f32; BANDS];
    for (b, key) in DETECTION_KEYS.iter().enumerate() {
        detection[b] = view.choice(key, detection_from_key)?;
    }
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(MultibandGate::new(knobs, mode, detection, rate)))
}
