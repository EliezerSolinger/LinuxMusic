//! Calf Saturator: a waveshaper with a tone before and after it. Ported from Calf's `Saturator` (`modules_dist.cpp`,
//! `saturator_audio_module`; parameters from `metadata.cpp`; the curve from `audio_fx.cpp`, `tap_distortion`).
//!
//! Signal path, per sample and per side (the two sides are alike, each with its own memories): the raw input times
//! Input Gain; if Activate Pre is on, a low-pass and a high-pass (RBJ, Q 0.707, two sections each: Lowpass and Highpass
//! of the pre-filter); the saturation curve (Saturation: the drive; Blend: how far its two halves are blended); the
//! peaking Tone (Tone frequency, Amount the gain, Gradient the Q); if Activate Post is on, the post-filters (the same
//! pair, after the curve); the gain taken back (Input Gain divided out again, and above 1 a further 1 + (gain - 1) / 32
//! as the original does); then Mix against the raw input, and Output Gain.
//!
//! The curve runs at twice the rate (once above 96 kHz) through a resampler of two low-pass stages (`primitives.rs`).
//! Calf's Saturator reports no latency, and neither does this port. Calf's "Bypass" switch is not ported (the rack
//! bypasses).
//!
//! Meters (the live frame): the peak of each side in (the raw input) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). The live frame is eight little-endian `f32`: the
//! four levels (in L, in R, out L, out R: linear) and then the four clip lights (0 or 1) in the same order.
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

pub const ID: &str = "calf-saturator";

/// The knobs, in the order of the schema's params (Calf's parameter order)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const MIX: usize = 2;
const DRIVE: usize = 3;
const BLEND: usize = 4;
const LP_PRE: usize = 5;
const HP_PRE: usize = 6;
const LP_POST: usize = 7;
const HP_POST: usize = 8;
const P_FREQ: usize = 9;
const P_LEVEL: usize = 10;
const P_Q: usize = 11;
const PRE: usize = 12;
const POST: usize = 13;
const KEYS: [&str; 14] = [
    "level_in",
    "level_out",
    "mix",
    "drive",
    "blend",
    "lp_pre_freq",
    "hp_pre_freq",
    "lp_post_freq",
    "hp_post_freq",
    "p_freq",
    "p_level",
    "p_q",
    "pre",
    "post",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-saturator.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // A steady state stays under about 5e3 at the knobs' extremes (Output Gain 64, the tone's gain 16, the input's boost
    // above 1 at most about 3, the curve's peak about 1.5 at full scale). The contract suite's random sweep moves the
    // tone and the filters mid-stream, and their transients reach about 1.3e5 (measured): the bound covers that
    tests: TestHints { max_level: 64.0 * 64.0 * 16.0 * 3.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-saturator", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[MIX], 0.0, 1.0, 1.0).unit("%"))
            .param(ParamSpec::new(KEYS[DRIVE], 0.1, 10.0, 5.0))
            .param(ParamSpec::new(KEYS[BLEND], -10.0, 10.0, 10.0))
            .param(ParamSpec::new(KEYS[LP_PRE], 10.0, 20_000.0, 20_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[HP_PRE], 10.0, 20_000.0, 10.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LP_POST], 10.0, 20_000.0, 20_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[HP_POST], 10.0, 20_000.0, 10.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[P_FREQ], 80.0, 8_000.0, 2_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[P_LEVEL], 0.0625, 16.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[P_Q], 0.1, 10.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[PRE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[POST], 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// Two sections of a side's chain, in Calf's order: `inner` first, then `outer` (the output in float, as Calf keeps it)
#[inline]
fn cascade(stages: &mut [Biquad; 4], inner: usize, outer: usize, x: f32) -> f32 {
    let mid = stages[inner].process(f64::from(x));
    stages[outer].process(mid) as f32
}

/// The memories and the coefficients of one unit: the filters of each side (`lp`, `hp`: the pre pair in [0] and [1],
/// the post pair in [2] and [3]), the tone (`p`), the curve (`dist`) and the meters: in L, in R, out L, out R.
/// The `*_old` values are Calf's: the settings the coefficients were last computed for.
struct Saturator {
    knobs: Knobs<14>,
    rate: u32,
    lp: [[Biquad; 4]; 2],
    hp: [[Biquad; 4]; 2],
    p: [Biquad; 2],
    dist: [TapDistortion; 2],
    meters: [Vumeter; 4],
    lp_pre_old: f32,
    hp_pre_old: f32,
    lp_post_old: f32,
    hp_post_old: f32,
    p_freq_old: f32,
    p_level_old: f32,
    p_q_old: f32,
}

impl Saturator {
    fn new(knobs: Knobs<14>, rate: u32) -> Saturator {
        let mut dist: [TapDistortion; 2] = Default::default();
        for d in &mut dist {
            d.set_sample_rate(rate);
        }
        Saturator {
            knobs,
            rate,
            lp: [[Biquad::default(); 4]; 2],
            hp: [[Biquad::default(); 4]; 2],
            p: [Biquad::default(); 2],
            dist,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            lp_pre_old: -1.0,
            hp_pre_old: -1.0,
            lp_post_old: -1.0,
            hp_post_old: -1.0,
            p_freq_old: -1.0,
            p_level_old: -1.0,
            p_q_old: -1.0,
        }
    }

    /// Calf's `params_changed`: the filters whose setting moved get new coefficients (both sides alike), the curve its
    /// drive and blend
    fn update(&mut self) {
        let sr = self.rate as f32;
        let (lp_pre, hp_pre) = (self.knobs.get(LP_PRE), self.knobs.get(HP_PRE));
        let (lp_post, hp_post) = (self.knobs.get(LP_POST), self.knobs.get(HP_POST));
        let (p_freq, p_level, p_q) = (self.knobs.get(P_FREQ), self.knobs.get(P_LEVEL), self.knobs.get(P_Q));
        let (drive, blend) = (self.knobs.get(DRIVE), self.knobs.get(BLEND));
        if lp_pre != self.lp_pre_old {
            let mut c = Biquad::default();
            c.set_lp_rbj(lp_pre, 0.707, sr, 1.0);
            for ch in 0..2 {
                self.lp[ch][0].copy_coeffs(&c);
                self.lp[ch][1].copy_coeffs(&c);
            }
            self.lp_pre_old = lp_pre;
        }
        if hp_pre != self.hp_pre_old {
            let mut c = Biquad::default();
            c.set_hp_rbj(hp_pre, 0.707, sr, 1.0);
            for ch in 0..2 {
                self.hp[ch][0].copy_coeffs(&c);
                self.hp[ch][1].copy_coeffs(&c);
            }
            self.hp_pre_old = hp_pre;
        }
        if lp_post != self.lp_post_old {
            let mut c = Biquad::default();
            c.set_lp_rbj(lp_post, 0.707, sr, 1.0);
            for ch in 0..2 {
                self.lp[ch][2].copy_coeffs(&c);
                self.lp[ch][3].copy_coeffs(&c);
            }
            self.lp_post_old = lp_post;
        }
        if hp_post != self.hp_post_old {
            let mut c = Biquad::default();
            c.set_hp_rbj(hp_post, 0.707, sr, 1.0);
            for ch in 0..2 {
                self.hp[ch][2].copy_coeffs(&c);
                self.hp[ch][3].copy_coeffs(&c);
            }
            self.hp_post_old = hp_post;
        }
        if p_freq != self.p_freq_old || p_level != self.p_level_old || p_q != self.p_q_old {
            let mut c = Biquad::default();
            c.set_peakeq_rbj(f64::from(p_freq), f64::from(p_q), f64::from(p_level), f64::from(sr));
            self.p[0].copy_coeffs(&c);
            self.p[1].copy_coeffs(&c);
            self.p_freq_old = p_freq;
            self.p_level_old = p_level;
            self.p_q_old = p_q;
        }
        for d in &mut self.dist {
            d.set_params(blend, drive);
        }
    }

    /// One frame of the two sides (Calf's per-sample loop of the stereo case)
    #[inline]
    fn sample(&mut self, input: [f32; 2], level_in: f32, level_out: f32, mix: f32, pre: bool, post: bool) -> [f32; 2] {
        let mut proc = [input[0] * level_in, input[1] * level_in];
        // Calf keeps this as a float: 1 / Input Gain
        let onedivlevelin = (1.0f64 / f64::from(level_in)) as f32;
        for i in 0..2 {
            if pre {
                proc[i] = cascade(&mut self.lp[i], 0, 1, proc[i]);
                proc[i] = cascade(&mut self.hp[i], 0, 1, proc[i]);
            }
            proc[i] = self.dist[i].process(proc[i]);
            proc[i] = self.p[i].process(f64::from(proc[i])) as f32;
            if post {
                proc[i] = cascade(&mut self.lp[i], 3, 2, proc[i]);
                proc[i] = cascade(&mut self.hp[i], 3, 2, proc[i]);
            }
            proc[i] *= onedivlevelin;
            if level_in > 1.0 {
                proc[i] *= 1.0 + (level_in - 1.0) / 32.0;
            }
        }
        let out = [
            (proc[0] * mix + input[0] * (1.0 - mix)) * level_out,
            (proc[1] * mix + input[1] * (1.0 - mix)) * level_out,
        ];
        let values = [input[0], input[1], out[0], out[1]];
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        out
    }
}

impl Effect for Saturator {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        let mix = self.knobs.get(MIX);
        // Calf's switches are tested as "above one half"
        let pre = self.knobs.get(PRE) > 0.5;
        let post = self.knobs.get(POST) > 0.5;
        for frame in frames.iter_mut() {
            *frame = self.sample(*frame, level_in, level_out, mix, pre, post);
        }
        // Calf's per-block cleanup of the filters' memories
        for ch in 0..2 {
            for f in self.lp[ch].iter_mut().chain(self.hp[ch].iter_mut()) {
                f.sanitize();
            }
        }
        for p in &mut self.p {
            p.sanitize();
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for ch in 0..2 {
            for f in self.lp[ch].iter_mut().chain(self.hp[ch].iter_mut()) {
                f.clear_state();
            }
        }
        for p in &mut self.p {
            p.clear_state();
        }
        for d in &mut self.dist {
            d.clear_state();
        }
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.lp = old.lp;
        self.hp = old.hp;
        self.p = old.p;
        self.dist = old.dist.clone();
        self.meters = old.meters;
        self.lp_pre_old = old.lp_pre_old;
        self.hp_pre_old = old.hp_pre_old;
        self.lp_post_old = old.lp_post_old;
        self.hp_post_old = old.hp_post_old;
        self.p_freq_old = old.p_freq_old;
        self.p_level_old = old.p_level_old;
        self.p_q_old = old.p_q_old;
        true
    }

    /// The live frame: the levels (in L, in R, out L, out R), then the clip lights in the same order
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0f32; 8];
        for (i, m) in self.meters.iter().enumerate() {
            v[i] = m.level;
            v[4 + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Saturator::new(knobs, rate)))
}
