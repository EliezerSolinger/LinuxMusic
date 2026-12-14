//! Calf Transient Designer: the attack and the sustain of a sound, each turned up or down on its own, by a follower
//! that tells the transient from the body.
//!
//! Ported from the Calf Studio Gear C++ (`legado/plugins/LadspaEffect/calf/veal/src/modules_comp.cpp`, class
//! `transientdesigner_audio_module`, and `audio_fx.cpp`, class `transients`; the meters from `calf/vumeter.h` and
//! `calf/plugin_tools.h`; the biquads from `calf/biquad.h`). Copyright (C) 2001-2010 Krzysztof Foltman, Markus
//! Schmidt, Thor Harald Johansen and others. The unit is by Christian Holschuh and Markus Schmidt.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The signal path, as the original has it:
//! - the input gain on both sides, metered (in);
//! - a detector: the mean of the two sides, through the high-pass (0 to 3 biquads of 12 dB/octave, RBJ, Q 0.707) and
//!   the low-pass (0 to 3 more), so that the transients the follower hears are only the band chosen;
//! - the follower (`transients`, stereo-linked: one gain for both sides): a fast envelope (attack 1 ms, release 200 ms,
//!   from the original's constants), an attack curve that follows it at ATTACK TIME, a release curve that holds the
//!   envelope while it is above SUSTAIN THRESHOLD and lets it fall at RELEASE TIME. The gain is 1 + the boost of the
//!   attack's part of the level (ATTACK BOOST, -100 to 100 %) and of the release's part (RELEASE BOOST), as the
//!   original shapes them, moved at most 6 dB per millisecond (`maxdelta`);
//! - LOOKAHEAD: the signal the gain is taken from is delayed by that many samples (0 to 100), the signal itself
//!   is not: the original reports no latency, and neither does this port;
//! - MIX: the processed signal against the dry one (both sides at their own gain);
//! - the output gain, metered and clip-flagged (out); LISTEN hears the detector's band alone, in both sides.
//!
//! The rest of the original's parameters are kept as the window's controls: the display (its time, its threshold),
//! and the waveform view (a choice field): they only draw the original's graph, which the rack face draws from the
//! live frame. The bypass switch is the rack's (not ported).
//!
//! State, in Calf's own units and ranges (metadata.cpp): `mix` (0 to 1), `level_in`, `level_out` (linear gains,
//! 1/64 to 64), `attack_time` (ms), `attack_boost` (-1 to 1), `sustain_threshold` (linear, 2^-10 to 1), `release_time`
//! (ms), `release_boost` (-1 to 1), `display` (ms), `display_threshold` (linear, 2^-12 to 1),
//! `lookahead` (samples), `hipass`, `lopass` (Hz), `listen` (0/1); choice fields `view` (output, envelope, attack,
//! release), `hp_mode`, `lp_mode` (off, 12db, 24db, 36db: the number of filter sections). The live frame: ten
//! little-endian `f32`: the peak of the four meters since the last frame (in L, in R, out L, out R: linear), their
//! clip flags (0 or 1, in the same order), and the lowest and the highest gain of the follower (linear).
//!
//! The original calls the C `rand()` for a dither of 1e-10 in its detector; the reference platform's `rand()` (macOS)
//! is the minimal-standard generator, which this port reproduces, seed 1 at each instance.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, starts_step};

pub const ID: &str = "calf-transientdesigner";
const KEYS: [&str; 14] = [
    "mix",
    "level_in",
    "level_out",
    "attack_time",
    "attack_boost",
    "sustain_threshold",
    "release_time",
    "release_boost",
    "display",
    "display_threshold",
    "lookahead",
    "hipass",
    "lopass",
    "listen",
];
const VIEW_KEYS: [&str; 4] = ["output", "envelope", "attack", "release"];
const MODE_KEYS: [&str; 4] = ["off", "12db", "24db", "36db"];

/// The graph's bins (the time of the display, in this many slots) and their series: the input's level, the output's,
/// the envelope, the attack and the release curves
pub const BINS: usize = 120;
const SERIES: usize = 5;
/// The live frame: ten `f32`s (the meters, their clips, the gain's range), then the bins, the oldest first
pub const FRAME_BYTES: usize = (10 + BINS * SERIES) * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-transientdesigner.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The input and the output gains (36 dB each) and the follower's boost (up to 36 dB at the top of its range,
    // where its attack curve keeps rising): a level of 64 x 64 x 64 is what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-transientdesigner", 1)
            .param(ParamSpec::new("mix", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("level_in", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("level_out", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("attack_time", 1.0, 500.0, 30.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("attack_boost", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("sustain_threshold", 0.000_976_562_5, 1.0, 1.0))
            .param(ParamSpec::new("release_time", 1.0, 5000.0, 300.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("release_boost", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("display", 50.0, 5000.0, 2000.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("display_threshold", 0.000_244_140_625, 1.0, 0.000_244_140_625))
            .param(ParamSpec::new("lookahead", 0.0, 100.0, 0.0).scale(Scale::Stepped).unit("samples"))
            .param(ParamSpec::new("hipass", 20.0, 20_000.0, 100.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("lopass", 20.0, 20_000.0, 5000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("listen", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("view", &VIEW_KEYS, "output"))
            .field(FieldSpec::choice("hp_mode", &MODE_KEYS, "off"))
            .field(FieldSpec::choice("lp_mode", &MODE_KEYS, "off")),
    ]
}

/// The C `rand()` of the reference platform: the minimal-standard generator (x = 16807 x mod 2^31-1), seed 1
#[derive(Clone, Copy, Debug)]
struct Rand(u32);

impl Rand {
    fn next(&mut self) -> u32 {
        self.0 = ((u64::from(self.0) * 16_807) % 2_147_483_647) as u32;
        self.0
    }
}

/// `std::max(a, b)` and `std::min(a, b)` as the C++ writes them (the first argument wins a tie or a NaN)
#[inline]
fn cmax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

#[inline]
fn cmin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `dsp::sanitize` for doubles and floats: a value under 2^-24 is zero
#[inline]
fn sanitize(v: f64) -> f64 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

#[inline]
fn sanitize_f(v: f32) -> f32 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

/// Biquad coefficients (`biquad_coeffs`), in double
#[derive(Clone, Copy, Debug, Default)]
struct Coefs {
    a0: f64,
    a1: f64,
    a2: f64,
    b1: f64,
    b2: f64,
}

/// `set_hp_rbj`: fc, q, esr and gain as the C++ takes them (floats)
fn hp_rbj(fc: f32, q: f32, esr: f32, gain: f32) -> Coefs {
    let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(esr);
    let sn = omega.sin();
    let cs = omega.cos();
    let alpha = sn / f64::from(2.0f32 * q);
    let inv = 1.0 / (1.0 + alpha);
    let a0 = f64::from(gain) * inv * (1.0 + cs) / 2.0;
    Coefs { a0, a1: -2.0 * a0, a2: a0, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
}

/// `set_lp_rbj`
fn lp_rbj(fc: f32, q: f32, sr: f32, gain: f32) -> Coefs {
    let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(sr);
    let sn = omega.sin();
    let cs = omega.cos();
    let alpha = sn / f64::from(2.0f32 * q);
    let inv = 1.0 / (1.0 + alpha);
    let a0 = f64::from(gain) * inv * (1.0 - cs) * 0.5;
    Coefs { a0, a1: a0 + a0, a2: a0, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
}

/// `biquad_d2`: direct form II, two state variables, in double, the input and the states sanitised as the original
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    c: Coefs,
    w1: f64,
    w2: f64,
}

impl Biquad {
    #[inline]
    fn process(&mut self, input: f64) -> f64 {
        let mut n = input;
        if !n.is_normal() {
            n = 0.0;
        }
        n = sanitize(n);
        self.w1 = sanitize(self.w1);
        self.w2 = sanitize(self.w2);
        let c = self.c;
        let tmp = n - self.w1 * c.b1 - self.w2 * c.b2;
        let out = tmp * c.a0 + self.w1 * c.a1 + self.w2 * c.a2;
        self.w2 = self.w1;
        self.w1 = tmp;
        out
    }
}

/// `dsp::vumeter`: a peak meter with a clip flag, as the original's (the falloff is per call, the clip per 3 samples)
#[derive(Clone, Copy, Debug)]
struct VuMeter {
    level: f32,
    clip: f32,
    count_over: i32,
    falloff: f32,
}

impl VuMeter {
    fn new(rate: u32) -> Self {
        // 20 dB in one second
        let falloff = 0.1f64.powf(1.0 / (f64::from(rate) * 1.0)) as f32;
        Self { level: 0.0, clip: 0.0, count_over: 0, falloff }
    }

    #[inline]
    fn process(&mut self, value: f32) {
        let v = value.abs();
        self.level = if self.level < v { v } else { self.level };
        if self.level > 1.0 {
            self.count_over += 1;
        } else {
            self.count_over = 0;
        }
        if self.count_over >= 3 {
            self.clip = 1.0;
        }
    }

    fn fall(&mut self, len: usize) {
        self.level = sanitize_f((f64::from(self.level) * f64::from(self.falloff).powf(len as f64)) as f32);
        self.clip = sanitize_f((f64::from(self.clip) * f64::from(self.falloff).powf(len as f64)) as f32);
    }
}

/// `transients`: the stereo-linked follower of the original, in double (its constants from `set_sample_rate`)
#[derive(Clone, Debug)]
struct Transients {
    srate: u32,
    attack_coef: f64,
    release_coef: f64,
    envelope: f64,
    attack: f64,
    release: f64,
    sustain_ended: bool,
    old_return: f64,
    new_return: f64,
    maxdelta: f64,
    relfac: f64,
    att_time: f32,
    att_level: f32,
    rel_time: f32,
    rel_level: f32,
    sust_thres: f32,
    lookahead: usize,
    lookpos: usize,
    lookbuf: Vec<f32>,
}

/// The look-ahead buffer: 101 frames of two channels (the original's `looksize`)
const LOOK_FRAMES: usize = 101;

impl Transients {
    fn new(rate: u32) -> Self {
        let mut t = Self {
            srate: rate,
            attack_coef: 0.0,
            release_coef: 0.0,
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            sustain_ended: false,
            old_return: 1.0,
            new_return: 1.0,
            maxdelta: 0.0,
            relfac: 0.0,
            att_time: 0.0,
            att_level: 0.0,
            rel_time: 0.0,
            rel_level: 0.0,
            sust_thres: 1.0,
            lookahead: 0,
            lookpos: 0,
            lookbuf: vec![0.0; LOOK_FRAMES * 2],
        };
        t.set_sample_rate(rate);
        t
    }

    fn set_sample_rate(&mut self, rate: u32) {
        self.srate = rate;
        self.attack_coef = (0.01f64.ln() / (0.001 * f64::from(rate))).exp();
        // (the original multiplies by a float here)
        self.release_coef = (0.01f64.ln() / f64::from(0.2f32 * rate as f32)).exp();
        self.maxdelta = 4.0f64.powf(1.0 / (0.001 * f64::from(rate)));
        self.calc_relfac();
    }

    fn set_params(&mut self, att_t: f32, att_l: f32, rel_t: f32, rel_l: f32, sust_th: f32, look: usize) {
        self.lookahead = look;
        self.sust_thres = sust_th;
        self.att_time = att_t;
        self.rel_time = rel_t;
        self.att_level = if att_l > 0.0 {
            (0.25 * f64::from(att_l * 8.0).powf(2.0)) as f32
        } else {
            (-0.25 * f64::from(att_l * 4.0).powf(2.0)) as f32
        };
        self.rel_level = if rel_l > 0.0 {
            (0.5 * f64::from(rel_l * 8.0).powf(2.0)) as f32
        } else {
            (-0.25 * f64::from(rel_l * 4.0).powf(2.0)) as f32
        };
        self.calc_relfac();
    }

    fn calc_relfac(&mut self) {
        self.relfac = 0.5f64.powf(1.0 / (0.001 * f64::from(self.rel_time) * f64::from(self.srate)));
    }

    /// One frame: `input` is the two sides (replaced by the gained, delayed sides), `s` the detector's level
    #[inline]
    fn process(&mut self, input: &mut [f32; 2], s: f32, rand: &mut Rand) {
        let noise = 1e-10f32 * (rand.next() as f32 / 2_147_483_647f32);
        let s = s.abs() + noise;
        let s64 = f64::from(s);
        let channels = 2;
        let total = LOOK_FRAMES * channels;
        for (i, x) in input.iter().enumerate() {
            self.lookbuf[self.lookpos + i] = *x;
        }

        // the envelope: rises as fast as the signal, falls slowly
        if s64 > self.envelope {
            self.envelope = self.attack_coef * (self.envelope - s64) + s64;
        } else {
            self.envelope = self.release_coef * (self.envelope - s64) + s64;
        }

        // the attack curve: follows the envelope at ATTACK TIME, never above it
        let attdelta = (self.envelope - self.attack) * 0.707
            / (f64::from(self.srate as f32 * self.att_time) * 0.001);
        if self.sustain_ended && self.envelope / self.attack - 1.0 > f64::from(0.2f32) {
            self.sustain_ended = false;
        }
        self.attack += attdelta;
        self.attack = cmin(self.envelope, self.attack);

        // the release curve: held above the envelope, falling once the envelope is under the sustain threshold
        if self.envelope / self.release - f64::from(self.sust_thres) < 0.0 && !self.sustain_ended {
            self.sustain_ended = true;
        }
        let reldelta = if self.sustain_ended { self.relfac } else { 1.0 };
        self.release *= reldelta;
        self.release = cmax(self.envelope, self.release);

        let attdiff = if self.attack > 0.0 { (self.envelope / self.attack).ln() } else { 0.0 };
        let reldiff = if self.envelope > 0.0 { (self.release / self.envelope).ln() } else { 0.0 };
        let ampfactor = attdiff * f64::from(self.att_level) + reldiff * f64::from(self.rel_level);
        self.old_return = self.new_return;
        self.new_return = 1.0
            + if ampfactor < 0.0 {
                cmax(-1.0 + 1e-15, ampfactor.exp() - 1.0)
            } else {
                ampfactor
            };
        if self.new_return / self.old_return > self.maxdelta {
            self.new_return = self.old_return * self.maxdelta;
        } else if self.new_return / self.old_return < 1.0 / self.maxdelta {
            self.new_return = self.old_return / self.maxdelta;
        }

        let pos = (self.lookpos + total - self.lookahead * channels) % total;
        for (i, x) in input.iter_mut().enumerate() {
            *x = (f64::from(self.lookbuf[pos + i]) * self.new_return) as f32;
        }
        self.lookpos = (self.lookpos + channels) % total;
    }

    fn reset(&mut self) {
        self.envelope = 0.0;
        self.attack = 0.0;
        self.release = 0.0;
        self.sustain_ended = false;
        self.old_return = 1.0;
        self.new_return = 1.0;
        self.lookbuf.iter_mut().for_each(|x| *x = 0.0);
        self.lookpos = 0;
    }
}

/// The algorithm, with its settings made ready (the ranges of the knobs turned into the original's units)
/// The graph's memory: the maximum of each series over a slot, the slots in a ring (the display time over BINS)
struct Scope {
    bins: Vec<[f32; SERIES]>,
    cur: usize,
    fill: usize,
    len: usize,
}

impl Scope {
    fn new() -> Self {
        Self { bins: vec![[0.0; SERIES]; BINS], cur: 0, fill: 0, len: 1 }
    }

    #[inline]
    fn push(&mut self, v: [f32; SERIES]) {
        let bin = &mut self.bins[self.cur];
        for (b, x) in bin.iter_mut().zip(v) {
            if x > *b {
                *b = x;
            }
        }
        self.fill += 1;
        if self.fill >= self.len {
            self.fill = 0;
            self.cur = (self.cur + 1) % BINS;
            self.bins[self.cur] = [0.0; SERIES];
        }
    }

    fn clear(&mut self) {
        self.bins.iter_mut().for_each(|b| *b = [0.0; SERIES]);
        self.cur = 0;
        self.fill = 0;
    }

    /// The bins into the frame from byte `at`, the oldest first (no allocation)
    fn write(&self, frame: &mut [u8], mut at: usize) {
        for i in 0..BINS {
            let bin = self.bins[(self.cur + 1 + i) % BINS];
            for v in bin {
                frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
                at += 4;
            }
        }
    }
}

struct Designer {
    knobs: Knobs<14>,
    scope: Scope,
    rate: u32,
    transients: Transients,
    hp: [Biquad; 3],
    lp: [Biquad; 3],
    hp_mode: usize,
    lp_mode: usize,
    mix: f32,
    level_in: f32,
    level_out: f32,
    listen: bool,
    rand: Rand,
    meters: [VuMeter; 4],
    peaks: [f32; 4],
    clips: [bool; 4],
    gain_min: f64,
    gain_max: f64,
}

impl Designer {
    fn new(knobs: Knobs<14>, rate: u32, hp_mode: usize, lp_mode: usize) -> Self {
        let mut d = Self {
            knobs,
            scope: Scope::new(),
            rate,
            transients: Transients::new(rate),
            hp: [Biquad::default(); 3],
            lp: [Biquad::default(); 3],
            hp_mode,
            lp_mode,
            mix: 1.0,
            level_in: 1.0,
            level_out: 1.0,
            listen: false,
            rand: Rand(1),
            meters: [VuMeter::new(rate); 4],
            peaks: [0.0; 4],
            clips: [false; 4],
            gain_min: 1.0,
            gain_max: 1.0,
        };
        d.refresh();
        d
    }

    /// Takes the settings from the knobs: the follower's constants, the filters' coefficients, the gains
    fn refresh(&mut self) {
        let k = &self.knobs;
        self.mix = k.get(0);
        self.level_in = k.get(1);
        self.level_out = k.get(2);
        let att_boost = k.get(4);
        let sust = k.get(5);
        let rel_boost = k.get(7);
        let look = k.get(10).clamp(0.0, 100.0) as usize;
        self.transients.set_params(k.get(3), att_boost, k.get(6), rel_boost, sust, look);
        let (hp, lp) = (k.get(11), k.get(12));
        let hc = hp_rbj(hp, 0.707, self.rate as f32, 1.0);
        let lc = lp_rbj(lp, 0.707, self.rate as f32, 1.0);
        for b in &mut self.hp {
            b.c = hc;
        }
        for b in &mut self.lp {
            b.c = lc;
        }
        self.listen = k.on(13);
        // the display's time over the bins (the original's graph: its window is the display time)
        self.scope.len = (f64::from(self.rate) * f64::from(k.get(8)) / 1000.0 / BINS as f64).max(1.0) as usize;
    }
}

impl Effect for Designer {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        self.refresh();
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // (what the settings derive follows the glided knobs)
        if self.knobs.any_moving() && starts_step() {
            self.refresh();
        }
        for frame in frames.iter_mut() {
            let raw = (frame[0].abs() + frame[1].abs()) / 2.0;
            let mut l = frame[0] * self.level_in;
            let mut r = frame[1] * self.level_in;
            let (in_l, in_r) = (l, r);
            let mut s = (l + r) / 2.0;
            for b in &mut self.hp[..self.hp_mode] {
                s = b.process(f64::from(s)) as f32;
            }
            for b in &mut self.lp[..self.lp_mode] {
                s = b.process(f64::from(s)) as f32;
            }
            let mut values = [l, r];
            self.transients.process(&mut values, s, &mut self.rand);
            l = values[0] * self.mix + l * (self.mix * -1.0 + 1.0);
            r = values[1] * self.mix + r * (self.mix * -1.0 + 1.0);
            l *= self.level_out;
            r *= self.level_out;
            if self.listen {
                frame[0] = s;
                frame[1] = s;
            } else {
                frame[0] = l;
                frame[1] = r;
            }
            // the meters: the input's sides, then the output's (what the frame reports)
            let measured = [in_l, in_r, l, r];
            for (i, v) in measured.iter().enumerate() {
                self.meters[i].process(*v);
                if self.meters[i].level > self.peaks[i] {
                    self.peaks[i] = self.meters[i].level;
                }
                if self.meters[i].clip > 0.0 {
                    self.clips[i] = true;
                }
            }
            let g = self.transients.new_return;
            self.gain_min = cmin(self.gain_min, g);
            self.gain_max = cmax(self.gain_max, g);
            // the graph: the input's mean level as it came in, the output's sum, and the follower's curves
            self.scope.push([
                raw,
                l.abs() + r.abs(),
                self.transients.envelope as f32,
                self.transients.attack as f32,
                self.transients.release as f32,
            ]);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.transients.reset();
        self.hp.iter_mut().chain(self.lp.iter_mut()).for_each(|b| {
            b.w1 = 0.0;
            b.w2 = 0.0;
        });
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
        self.scope.clear();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.transients.envelope = old.transients.envelope;
        self.transients.attack = old.transients.attack;
        self.transients.release = old.transients.release;
        self.transients.sustain_ended = old.transients.sustain_ended;
        self.transients.old_return = old.transients.old_return;
        self.transients.new_return = old.transients.new_return;
        self.transients.lookbuf.copy_from_slice(&old.transients.lookbuf);
        self.transients.lookpos = old.transients.lookpos;
        for (new, old) in self.hp.iter_mut().zip(&old.hp).chain(self.lp.iter_mut().zip(&old.lp)) {
            new.w1 = old.w1;
            new.w2 = old.w2;
        }
        self.rand = old.rand;
        self.meters = old.meters;
        self.scope.bins.copy_from_slice(&old.scope.bins);
        self.scope.cur = old.scope.cur;
        self.scope.fill = old.scope.fill;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let values = [
            self.peaks[0],
            self.peaks[1],
            self.peaks[2],
            self.peaks[3],
            f32::from(u8::from(self.clips[0])),
            f32::from(u8::from(self.clips[1])),
            f32::from(u8::from(self.clips[2])),
            f32::from(u8::from(self.clips[3])),
            self.gain_min as f32,
            self.gain_max as f32,
        ];
        frame.fill(0);
        for (chunk, v) in frame.chunks_exact_mut(4).zip(values) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
        self.scope.write(frame, 40);
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
        let g = self.transients.new_return;
        self.gain_min = g;
        self.gain_max = g;
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let _view = view.choice("view", |k| VIEW_KEYS.iter().position(|x| *x == k))?;
    let hp_mode = view.choice("hp_mode", |k| MODE_KEYS.iter().position(|x| *x == k))?;
    let lp_mode = view.choice("lp_mode", |k| MODE_KEYS.iter().position(|x| *x == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Designer::new(knobs, rate, hp_mode, lp_mode)))
}
