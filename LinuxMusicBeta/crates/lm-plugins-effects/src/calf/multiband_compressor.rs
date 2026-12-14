//! Calf Multiband Compressor: the signal split into four bands by a crossover (two or four Linkwitz-Riley-style
//! sections per split), each band compressed on its own, then summed. Ported from Calf's `MultibandCompressor`
//! (`modules_comp.cpp`, `multibandcompressor_audio_module`, with its `gain_reduction_audio_module` strips; the
//! crossover from `audio_fx.cpp`, class `crossover`; the meters from `calf/vumeter.h`; parameters from `metadata.cpp`).
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per sample, as the original has it: the input times Input Gain goes into the crossover, which splits
//! it into four bands (the split frequencies are Split 1/2, 2/3, 3/4; each band is the low-pass of the split above
//! it times the high-pass of the split below it). Filter Mode chooses the sections: LR4 (two sections, Q 0.707 each)
//! or LR8 (four sections, Q 0.54 and 1.34 at each split). A band is compressed by its own gain computer (Threshold,
//! Ratio, Knee, Attack, Release, Makeup; Detection RMS or Peak), stereo-linked (the louder of the two sides drives it).
//! A band with Bypass on passes unchanged, and a band with Solo on is the only one heard while any band is soloed.
//! The bands are summed and multiplied by Output Gain.
//!
//! Not ported: the unit's global Bypass switch (the rack's bypass takes its place; at rest, Calf's crossfade does
//! nothing). The Ratio's top step, Calf's "infinity" (the log-with-infinity scale), is not in the schema's scales: the
//! ratio runs from 1 to 20 on a log scale, and the top of Calf's knob (which means infinite ratio) is not reached.
//!
//! The settings: Calf runs its `params_changed` once per run of its host (the renderer of `tools/ladspa-ab` and the
//! rack's bench both run 256-frame blocks), and its crossover follows the split frequencies through that. This port
//! does the same on a 256-frame grid counted from the build, so the first blocks after the build run the crossover
//! through Calf's start-up sequence (the split 1/2 is at its clamped value for the first block), as the original does.
//! The gains of the strips are updated at the same grid. Filter Mode and the Detection of each band are choice fields,
//! read at the build: a change takes a new unit.
//!
//! Latency: none (the original reports none: the crossover is recursive and the strips have no look-ahead).
//!
//! Meters (the live frame): the peaks of In L, In R, Out L, Out R (falling 20 dB a second), their clip lights (three
//! samples over 0 dBFS, fading), then for each band, in order, its gain reduction (the lowest gain of the strip, a
//! reverse meter that starts at 1) and its output level (the strip's peak after its gain). Sixteen little-endian `f32`s
//! in that order: four levels, four clip flags (0 or 1), then eight band values (GR 1, Out 1, GR 2, Out 2, ...).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-multibandcompressor";

/// The bands (Calf's four strips) and the crossover's split frequencies
const BANDS: usize = 4;
/// Calf's `params_changed` runs once per run of 256 frames (its `MAX_SAMPLE_RUN`, and the reference's blocks)
const RUN: u64 = 256;
/// The live frame: 4 levels, 4 clip flags, then GR and Out for each band
pub const FRAME_BYTES: usize = (8 + 2 * BANDS) * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters left out)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const FREQ: [usize; 3] = [2, 3, 4];
const NOTEBOOK: usize = 5;
/// Per band: threshold, ratio, attack, release, makeup, knee, bypass, solo
const BAND_BASE: usize = 6;
const PER_BAND: usize = 8;
const THRESHOLD: usize = 0;
const RATIO: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const MAKEUP: usize = 4;
const KNEE: usize = 5;
const BYPASS: usize = 6;
const SOLO: usize = 7;
const KNOBS: usize = BAND_BASE + BANDS * PER_BAND;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "freq0",
    "freq1",
    "freq2",
    "notebook",
    "threshold0",
    "ratio0",
    "attack0",
    "release0",
    "makeup0",
    "knee0",
    "bypass0",
    "solo0",
    "threshold1",
    "ratio1",
    "attack1",
    "release1",
    "makeup1",
    "knee1",
    "bypass1",
    "solo1",
    "threshold2",
    "ratio2",
    "attack2",
    "release2",
    "makeup2",
    "knee2",
    "bypass2",
    "solo2",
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
const DETECTION_CHOICES: [&str; 2] = ["rms", "peak"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-multibandcompressor.name",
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
    let mut schema = NodeSchema::new("plugin:calf-multibandcompressor", 1)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[FREQ[0]], 10.0, 20_000.0, 120.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[1]], 10.0, 20_000.0, 1000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[2]], 10.0, 20_000.0, 6000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[NOTEBOOK], 0.0, 3.0, 0.0).scale(Scale::Stepped));
    for band in 0..BANDS {
        let k = |which: usize| KEYS[BAND_BASE + band * PER_BAND + which];
        schema = schema
            .param(ParamSpec::new(k(THRESHOLD), 0.000_976_563, 1.0, 0.25).scale(Scale::Log).unit("dBFS"))
            .param(ParamSpec::new(k(RATIO), 1.0, 20.0, 2.0).scale(Scale::Log))
            .param(ParamSpec::new(k(ATTACK), 0.01, 2000.0, 150.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(k(RELEASE), 0.01, 2000.0, 300.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(k(MAKEUP), 1.0, 64.0, 1.0).scale(Scale::Log).unit("dB"))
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

fn mode_from_key(key: &str) -> Option<u8> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

fn detection_from_key(key: &str) -> Option<f32> {
    DETECTION_CHOICES.iter().position(|k| *k == key).map(|p| p as f32)
}

/// C++ `std::max(a, b)`: the first argument wins a tie or a NaN
#[inline]
fn cmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// C++ `std::min(a, b)`
#[inline]
fn cmin(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `dsp::sanitize` for floats: a value under 2^-24 is zero, and so is a denormal
fn sanitize(v: f32) -> f32 {
    if v.abs() < 1.0 / 16_777_216.0 {
        return 0.0;
    }
    let bits = v.to_bits();
    if bits & 0x7F80_0000 == 0 && bits & 0x007F_FFFF != 0 {
        return 0.0;
    }
    v
}

/// `dsp::sanitize` for doubles (the filter states)
fn sanitize_d(v: f64) -> f64 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

/// A two-pole filter in Calf's direct form II, with its RBJ coefficients (`biquad_d2`)
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    a0: f64,
    a1: f64,
    a2: f64,
    b1: f64,
    b2: f64,
    w1: f64,
    w2: f64,
}

impl Biquad {
    /// `set_lp_rbj(fc, q, sr)` with the float arguments Calf takes
    fn set_lp_rbj(&mut self, fc: f32, q: f32, sr: f32) {
        let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = inv * (1.0 - cs) * 0.5;
        self.a2 = self.a0;
        self.a1 = self.a0 + self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_hp_rbj(fc, q, sr)` with the float arguments Calf takes
    fn set_hp_rbj(&mut self, fc: f32, q: f32, sr: f32) {
        let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = inv * (1.0 + cs) / 2.0;
        self.a1 = -2.0 * self.a0;
        self.a2 = self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `copy_coeffs`: the coefficients of another filter, the states kept
    fn copy_coeffs(&mut self, src: &Biquad) {
        self.a0 = src.a0;
        self.a1 = src.a1;
        self.a2 = src.a2;
        self.b1 = src.b1;
        self.b2 = src.b2;
    }

    /// `biquad_d2::process`: the input is cleared when it is not a normal number
    fn process(&mut self, input: f64) -> f64 {
        let n = if input.is_normal() { sanitize_d(input) } else { 0.0 };
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
        let tmp = n - self.w1 * self.b1 - self.w2 * self.b2;
        let out = tmp * self.a0 + self.w1 * self.a1 + self.w2 * self.a2;
        self.w2 = self.w1;
        self.w1 = tmp;
        out
    }

    fn sanitize(&mut self) {
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
    }
}

/// Calf's `dsp::crossover` for two channels and four bands. The split frequencies are set one at a time, each clamped
/// between its neighbours as the original does (the clamps read the values the other splits had at the time)
#[derive(Clone, Copy, Debug)]
struct Crossover {
    /// The crossover's mode: 1 is LR4 (two sections), 2 is LR8 (four); -1 before the first setting
    mode: i32,
    srate: u32,
    freq: [f32; BANDS],
    /// [channel][split][section]: the low-pass of a band, and the high-pass of the band above a split
    lp: [[[Biquad; 4]; BANDS]; 2],
    hp: [[[Biquad; 4]; BANDS]; 2],
    /// The output of each band, per channel
    out: [[f32; BANDS]; 2],
}

impl Crossover {
    /// Calf's constructor and `init(2, 4, sr)`: the splits at 1 Hz until they are set
    fn new(srate: u32) -> Crossover {
        Crossover {
            mode: -1,
            srate,
            freq: [1.0; BANDS],
            lp: [[[Biquad::default(); 4]; BANDS]; 2],
            hp: [[[Biquad::default(); 4]; BANDS]; 2],
            out: [[0.0; BANDS]; 2],
        }
    }

    /// `set_filter(b, f, force)`: the split `b` at `f` (clamped), its filters set; returns the frequency it has
    fn set_filter(&mut self, b: usize, f: f32, force: bool) -> f32 {
        let mut f = f;
        if b > 0 {
            f = cmax(self.freq[b - 1] * 1.1, f);
        }
        if b + 2 < BANDS {
            f = cmin(self.freq[b + 1] * 0.9, f);
        }
        f = cmax(10.0, cmin(20_000.0, f));
        if self.freq[b] == f && !force {
            return self.freq[b];
        }
        self.freq[b] = f;
        let q = match self.mode {
            1 => 0.707_106_812_373_096_5_f32,
            2 => 0.54_f32,
            _ => 0.5_f32,
        };
        for c in 0..2 {
            if c == 0 {
                self.lp[c][b][0].set_lp_rbj(f, q, self.srate as f32);
                self.hp[c][b][0].set_hp_rbj(f, q, self.srate as f32);
            } else {
                let (lp, hp) = (self.lp[c - 1][b][0], self.hp[c - 1][b][0]);
                self.lp[c][b][0].copy_coeffs(&lp);
                self.hp[c][b][0].copy_coeffs(&hp);
            }
            if self.mode > 1 {
                if c == 0 {
                    self.lp[c][b][1].set_lp_rbj(f, 1.34_f32, self.srate as f32);
                    self.hp[c][b][1].set_hp_rbj(f, 1.34_f32, self.srate as f32);
                } else {
                    let (lp, hp) = (self.lp[c - 1][b][1], self.hp[c - 1][b][1]);
                    self.lp[c][b][1].copy_coeffs(&lp);
                    self.hp[c][b][1].copy_coeffs(&hp);
                }
                let (lp0, hp0) = (self.lp[c][b][0], self.hp[c][b][0]);
                self.lp[c][b][2].copy_coeffs(&lp0);
                self.hp[c][b][2].copy_coeffs(&hp0);
                let (lp1, hp1) = (self.lp[c][b][1], self.hp[c][b][1]);
                self.lp[c][b][3].copy_coeffs(&lp1);
                self.hp[c][b][3].copy_coeffs(&hp1);
            } else {
                let (lp0, hp0) = (self.lp[c][b][0], self.hp[c][b][0]);
                self.lp[c][b][1].copy_coeffs(&lp0);
                self.hp[c][b][1].copy_coeffs(&hp0);
            }
        }
        self.freq[b]
    }

    /// `set_mode(m)`: a new mode re-sets the three splits
    fn set_mode(&mut self, m: i32) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        for i in 0..BANDS - 1 {
            let f = self.freq[i];
            self.set_filter(i, f, true);
        }
    }

    /// The number of sections a split runs through (`get_filter_count`)
    fn sections(&self) -> usize {
        match self.mode {
            2 => 4,
            _ => 2,
        }
    }

    /// `process`: splits one stereo sample into the bands (`out`)
    fn process(&mut self, data: [f32; 2]) {
        let count = self.sections();
        for c in 0..2 {
            for b in 0..BANDS {
                let mut o = data[c];
                for f in 0..count {
                    if b + 1 < BANDS {
                        o = self.lp[c][b][f].process(f64::from(o)) as f32;
                        self.lp[c][b][f].sanitize();
                    }
                    if b >= 1 {
                        o = self.hp[c][b - 1][f].process(f64::from(o)) as f32;
                        self.hp[c][b - 1][f].sanitize();
                    }
                }
                self.out[c][b] = o;
            }
        }
    }
}

/// Calf's `gain_reduction_audio_module`: one band's gain computer, its envelope, its meters
#[derive(Clone, Copy, Debug)]
struct Strip {
    attack: f32,
    release: f32,
    threshold: f32,
    ratio: f32,
    knee: f32,
    makeup: f32,
    /// 0 for RMS, 1 for Peak
    detection: f32,
    stereo_link: f32,
    /// 1 when the band is bypassed (its gain is not applied)
    bypass: f32,
    /// 1 when the band is muted by another band's solo (its meters then read 0 and 1)
    mute: f32,
    lin_knee_start: f32,
    adj_knee_start: f32,
    thres: f32,
    knee_start: f32,
    knee_stop: f32,
    compressed_knee_stop: f32,
    lin_slope: f32,
    srate: u32,
    meter_out: f32,
    meter_comp: f32,
}

impl Strip {
    fn new(srate: u32) -> Strip {
        Strip {
            attack: 0.0,
            release: 0.0,
            threshold: 0.0,
            ratio: 1.0,
            knee: 1.0,
            makeup: 1.0,
            detection: 0.0,
            stereo_link: 1.0,
            bypass: 0.0,
            mute: 0.0,
            lin_knee_start: 0.0,
            adj_knee_start: 0.0,
            thres: 0.0,
            knee_start: 0.0,
            knee_stop: 0.0,
            compressed_knee_stop: 0.0,
            lin_slope: 0.0,
            srate,
            meter_out: 0.0,
            meter_comp: 1.0,
        }
    }

    /// Calf's `activate`: a run on silence (the gain is 1, the output 0)
    fn activate(&mut self) {
        self.meter_out = 0.0;
        self.meter_comp = 1.0;
    }

    /// `set_params`: the settings of the band; a muted band's meters read silence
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
        stl: f32,
        byp: f32,
        mu: f32,
    ) {
        self.attack = att;
        self.release = rel;
        self.threshold = thr;
        self.ratio = rat;
        self.knee = kn;
        self.makeup = mak;
        self.detection = det;
        self.stereo_link = stl;
        self.bypass = byp;
        self.mute = mu;
        if self.mute > 0.0 {
            self.meter_out = 0.0;
            self.meter_comp = 1.0;
        }
    }

    /// `update_curve`: the knee and the threshold in the log domain
    fn update_curve(&mut self) {
        let lin_threshold = self.threshold;
        let lin_knee_sqrt = self.knee.sqrt();
        self.lin_knee_start = lin_threshold / lin_knee_sqrt;
        self.adj_knee_start = self.lin_knee_start * self.lin_knee_start;
        let lin_knee_stop = lin_threshold * lin_knee_sqrt;
        self.thres = lin_threshold.ln();
        self.knee_start = self.lin_knee_start.ln();
        self.knee_stop = lin_knee_stop.ln();
        self.compressed_knee_stop = (self.knee_stop - self.thres) / self.ratio + self.thres;
    }

    /// `output_gain`: the gain of a level, from the curve
    fn output_gain(&self, lin_slope: f32, rms: bool) -> f32 {
        let start = if rms { self.adj_knee_start } else { self.lin_knee_start };
        if lin_slope > start {
            let mut slope = lin_slope.ln();
            if rms {
                slope *= 0.5;
            }
            let mut gain = (slope - self.thres) / self.ratio + self.thres;
            let delta = 1.0 / self.ratio;
            if self.knee > 1.0 && slope < self.knee_stop {
                gain = hermite(
                    slope,
                    self.knee_start,
                    self.knee_stop,
                    self.knee_start,
                    self.compressed_knee_stop,
                    1.0,
                    delta,
                );
            }
            return (gain - slope).exp();
        }
        1.0
    }

    /// `process`: the band's gain, applied to the pair in place (the detector is the pair itself)
    fn process(&mut self, left: &mut f32, right: &mut f32) {
        let mut gain = 1.0_f32;
        if self.bypass < 0.5 {
            let rms = self.detection == 0.0;
            let average = self.stereo_link == 0.0;
            let sr = self.srate as f32;
            let attack_coeff = cmin(1.0, 1.0 / (self.attack * sr / 4000.0));
            let release_coeff = cmin(1.0, 1.0 / (self.release * sr / 4000.0));
            let mut absample = if average { (left.abs() + right.abs()) * 0.5 } else { cmax(left.abs(), right.abs()) };
            if rms {
                absample *= absample;
            }
            self.lin_slope = sanitize(self.lin_slope);
            let coeff = if absample > self.lin_slope { attack_coeff } else { release_coeff };
            self.lin_slope += (absample - self.lin_slope) * coeff;
            if self.lin_slope > 0.0 {
                gain = self.output_gain(self.lin_slope, rms);
            }
            *left *= gain * self.makeup;
            *right *= gain * self.makeup;
            self.meter_out = cmax(left.abs(), right.abs());
            self.meter_comp = gain;
        }
    }
}

/// Calf's `hermite_interpolation`
#[allow(clippy::too_many_arguments)]
fn hermite(x: f32, x0: f32, x1: f32, p0: f32, p1: f32, m0: f32, m1: f32) -> f32 {
    let width = x1 - x0;
    let t = (x - x0) / width;
    let m0 = m0 * width;
    let m1 = m1 * width;
    let t2 = t * t;
    let t3 = t2 * t;
    let ct0 = p0;
    let ct1 = m0;
    let ct2 = -3.0 * p0 - 2.0 * m0 + 3.0 * p1 - m1;
    let ct3 = 2.0 * p0 + m0 - 2.0 * p1 + m1;
    ct3 * t3 + ct2 * t2 + ct1 * t + ct0
}

/// Calf's `dsp::vumeter`: a peak (or, reversed, a trough) that falls 20 dB in a second, and a clip light
#[derive(Clone, Copy, Debug)]
struct Meter {
    level: f32,
    falloff: f32,
    clip: f32,
    count_over: i32,
    reverse: bool,
}

impl Meter {
    fn new(rate: u32, reverse: bool) -> Meter {
        let falloff = 0.1_f64.powf(1.0 / (f64::from(rate) * 1.0)) as f32;
        Meter { level: if reverse { 1.0 } else { 0.0 }, falloff, clip: 0.0, count_over: 0, reverse }
    }

    fn process(&mut self, value: f32) {
        let a = value.abs();
        self.level = if self.reverse { cmin(self.level, a) } else { cmax(self.level, a) };
        if self.level > 1.0 {
            self.count_over += 1;
        } else {
            self.count_over = 0;
        }
        if self.count_over >= 3 {
            self.clip = 1.0;
        }
    }

    /// Ages the level and the clip light by `len` samples
    fn fall(&mut self, len: usize) {
        let k = f64::from(self.falloff).powf(len as f64);
        self.level = if self.reverse {
            sanitize(((f64::from(self.level)) / k) as f32)
        } else {
            sanitize(((f64::from(self.level)) * k) as f32)
        };
        self.clip = sanitize(((f64::from(self.clip)) * k) as f32);
    }
}

/// The meters of the unit, in Calf's order: In L, In R, Out L, Out R, then the output and the gain reduction of each
/// band (the reverse meter)
const METERS: usize = 4 + 2 * BANDS;

struct MultibandCompressor {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// The crossover's mode from the field: 0 LR4, 1 LR8
    mode: u8,
    /// The detection of each band from the fields: 0 RMS, 1 Peak
    detection: [f32; BANDS],
    crossover: Crossover,
    strips: [Strip; BANDS],
    solo: [bool; BANDS],
    no_solo: bool,
    meters: [Meter; METERS],
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
}

impl MultibandCompressor {
    fn new(knobs: Knobs<KNOBS>, mode: u8, detection: [f32; BANDS], rate: u32) -> MultibandCompressor {
        let mut meters = [Meter::new(rate, false); METERS];
        for (i, m) in meters.iter_mut().enumerate() {
            // the gain reduction meters are reverse: 4 + 2 * band + 1
            *m = Meter::new(rate, i >= 4 && (i - 4) % 2 == 1);
        }
        let mut unit = MultibandCompressor {
            knobs,
            rate,
            mode,
            detection,
            crossover: Crossover::new(rate),
            strips: [Strip::new(rate); BANDS],
            solo: [false; BANDS],
            no_solo: true,
            meters,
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
            let f = k.get(*index);
            self.crossover.set_filter(b, f, false);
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
                1.0,
                k.get(base + BYPASS),
                mute,
            );
            strip.update_curve();
        }
    }

    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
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
        out_l *= level_out;
        out_r *= level_out;
        let mut values = [0.0_f32; METERS];
        values[..4].copy_from_slice(&[inl, inr, out_l, out_r]);
        for b in 0..BANDS {
            let bypassed = self.knobs.get(BAND_BASE + b * PER_BAND + BYPASS) > 0.5;
            let (out, comp) = if bypassed { (0.0, 1.0) } else { (self.strips[b].meter_out, self.strips[b].meter_comp) };
            values[4 + 2 * b] = out;
            values[5 + 2 * b] = comp;
        }
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        [out_l, out_r]
    }
}

impl Effect for MultibandCompressor {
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
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.crossover.lp.iter_mut().flatten().flatten().for_each(|f| {
            f.w1 = 0.0;
            f.w2 = 0.0;
        });
        self.crossover.hp.iter_mut().flatten().flatten().for_each(|f| {
            f.w1 = 0.0;
            f.w2 = 0.0;
        });
        for s in &mut self.strips {
            s.lin_slope = 0.0;
        }
        for (i, m) in self.meters.iter_mut().enumerate() {
            *m = Meter::new(self.rate, i >= 4 && (i - 4) % 2 == 1);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.crossover = old.crossover;
        self.strips = old.strips;
        self.solo = old.solo;
        self.no_solo = old.no_solo;
        self.meters = old.meters;
        self.pos = old.pos;
        true
    }

    /// The live frame: In L, In R, Out L, Out R, their clip lights, then GR and Out of each band
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0_f32; 8 + 2 * BANDS];
        for i in 0..4 {
            v[i] = self.meters[i].level;
            v[4 + i] = if self.meters[i].clip > 0.0 { 1.0 } else { 0.0 };
        }
        for b in 0..BANDS {
            v[8 + 2 * b] = self.meters[5 + 2 * b].level;
            v[9 + 2 * b] = self.meters[4 + 2 * b].level;
        }
        put_f32s(frame, &v);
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
    EffectProcessor::build(cx, || Ok(MultibandCompressor::new(knobs, mode, detection, rate)))
}
