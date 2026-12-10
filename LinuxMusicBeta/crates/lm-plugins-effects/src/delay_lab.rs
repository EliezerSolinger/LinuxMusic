//! Stereo Delay Lab: three stereo delays of the LADSPA sets under one Mode selector, each ported from its own source
//! (docs/ladspa-port-prompt.md): L/C/R, Canyon and Scape.
//!
//! The unit (its rack face: a digital delay of the eighties, an invented maker) runs one of three algorithms; a change
//! of mode rebuilds it, and the new one takes over nothing of the old one's sound (the tails of two different
//! algorithms do not mix). The three:
//! - L/C/R (`lcrDelay`, Steve Harris, swh; GPL): three taps, left, centre and right, each with its delay (ms, glided
//!   over 256 frames when moved) and level (%), all three fed by the sum of the inputs; a feedback path from the centre
//!   tap through a low shelf (Low damp, a cut of up to 25 dB below ~300 Hz) and a high shelf (High damp, a cut of up
//!   to 70 dB above ~19 kHz), back into the line; the taps' outputs mixed to the two sides by Spread (0 % keeps the
//!   taps on their own side, 50 % sends each tap to both sides evenly). Wet is the mix of the processed signal; the
//!   dry input goes on at the rest of the mix. No latency.
//! - Canyon (`canyon_delay`, David A. Bartold, CMT; GPL): cross-fed delay: the left input and the echoes of the right
//!   side go into the left output, each after its own time (Left to Right Time, Right to Left Time, 0.01 to 0.99 s),
//!   with its own feedback (-100 to 100 %, the input's share is 1 - |feedback|), and a one-pole low-pass in the
//!   loop (Cutoff, 1 to 5000 Hz). Its defaults are musical (not the original's, whose feedback of -100 % shuts the
//!   input out): 0.25 s and 0.35 s, feedback +40 % both ways, cutoff 4000 Hz.
//! - Scape (`Scape`, Tim Goetze, CAPS; GPL): a mono delay (the mid of the two inputs) with two taps, at the tempo
//!   (BPM, or the host's tempo with Tempo set to host, clamped to 30 to 240) and a Division: the second tap at half,
//!   two thirds or three quarters of the first. The repeats go through a bank of four state-variable band-pass and
//!   low-pass filters whose tunings are drawn again every half cycle from a generator, with the high-pass at 250 Hz on
//!   two of the taps; the two sides take the taps with a slow fractal wobble (Lorenz system, one per side) that moves
//!   them between the sides. Dry is the input's share (squared, as the original does), Blend the taps' level.
//!
//! The generator of Scape is the C library's `rand()` from its default seed, the minimal-standard sequence of the
//! library the reference was rendered with (`16807 x mod 2^31-1`): the port draws the same numbers, so its tunings
//! and wobble are the original's on any platform. Each pair of channels of a track gets its own sequence (the
//! original's instances share one).
//!
//! Units: the originals' 0 to 1 fractions are percent here (feedback, dry, blend, wet; the port divides by 100).
//! Time is in seconds for Canyon, milliseconds for L/C/R, BPM for Scape.
//!
//! Departures from the originals, all deliberate: the defaults are musical (L/C/R 375, 500 and 250 ms, wet 40 %,
//! feedback 30 %; Canyon as above; Scape unchanged), so every mode is audible at its defaults (a test checks it); every
//! control glides: the ramps re-aim every 256 frames from the activation (the originals' blocks, so the same sound at
//! the renderer's block size, and no dependence on the host's block size otherwise), and a move is heard as a ramp, not
//! a step (a test sweeps each control but the times, a pitch glide by design); the Canyon accumulators are flushed to
//! zero below the normal floats, as the L/C/R path already is (the subnormal tails were a slow path; the A/B stays far
//! under its bar); a change of mode is a new algorithm and starts its own sound; a Scape mono input is the
//! mid of the two inputs; the renormal constant flips per segment, not per block (5e-14: no residue); the tunings are
//! the originals' (their frequencies are not in Hz: the A/B proves them as they are, and they are left for a later
//! port). The fused multiply-adds of the arm64 reference move the last bit of the shelved feedback loop: the
//! `lcr_taps` case lands at -90.3 dB (the others -130 to -240 dB), the one near the bar.
//!
//! Copyright lines of the sources: `lcrDelay`: Steve Harris, GPL (the swh set, no year given); `canyon_delay`:
//! Copyright (c) 1999, 2000 David A. Bartold, Computer Music Toolkit Copyright (C) 2000 Richard W.E. Furse, GPL v2 or
//! later; `Scape`: Copyright 2004-7 Tim Goetze, GPL v2 or later. Ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! State, version 2 (version 1 had the originals' defaults): parameters `leftDelay`, `leftLevel`, `centreDelay`, `centreLevel`, `rightDelay`, `rightLevel`,
//! `feedback`, `highDamp`, `lowDamp`, `spread`, `wet` (L/C/R); `leftToRightTime`, `leftToRightFeedback`,
//! `rightToLeftTime`, `rightToLeftFeedback`, `cutoff` (Canyon); `bpm`, `scapeFeedback`, `scapeDry`, `scapeBlend`
//! (Scape); fields `mode` (`lcr`, `canyon`, `scape`; `lcr`), `division` (`half`, `twoThirds`, `threeQuarters`;
//! `half`) and `tempo` (`knob`, `host`; `knob`). The parameters of the other modes do nothing while their mode is off.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Transport, no_ports};

pub const ID: &str = "delaylab";

/// The parameters, in the schema's order: key, lower, upper, default, unit. The defaults are musical (each mode is
/// audible at them; the A/B cases set the originals' own values explicitly)
const N_PARAMS: usize = 20;

const PARAMS: [(&str, f64, f64, f64, &str); N_PARAMS] = [
    ("leftDelay", 0.0, 2700.0, 375.0, "ms"),
    ("leftLevel", 0.0, 50.0, 25.0, "%"),
    ("centreDelay", 0.0, 2700.0, 500.0, "ms"),
    ("centreLevel", 0.0, 50.0, 25.0, "%"),
    ("rightDelay", 0.0, 2700.0, 250.0, "ms"),
    ("rightLevel", 0.0, 50.0, 25.0, "%"),
    ("feedback", -100.0, 100.0, 30.0, "%"),
    ("highDamp", 0.0, 100.0, 50.0, "%"),
    ("lowDamp", 0.0, 100.0, 50.0, "%"),
    ("spread", 0.0, 50.0, 25.0, "%"),
    ("wet", 0.0, 100.0, 40.0, "%"),
    ("leftToRightTime", 0.01, 0.99, 0.25, "s"),
    ("leftToRightFeedback", -100.0, 100.0, 40.0, "%"),
    ("rightToLeftTime", 0.01, 0.99, 0.35, "s"),
    ("rightToLeftFeedback", -100.0, 100.0, 40.0, "%"),
    ("cutoff", 1.0, 5000.0, 4000.0, "Hz"),
    ("bpm", 30.0, 240.0, 82.5, "BPM"),
    ("scapeFeedback", 0.0, 100.0, 25.0, "%"),
    ("scapeDry", 0.0, 100.0, 25.0, "%"),
    ("scapeBlend", 0.0, 100.0, 75.0, "%"),
];

const LEFT_DELAY: usize = 0;
const LEFT_LEVEL: usize = 1;
const CENTRE_DELAY: usize = 2;
const CENTRE_LEVEL: usize = 3;
const RIGHT_DELAY: usize = 4;
const RIGHT_LEVEL: usize = 5;
const FEEDBACK: usize = 6;
const HIGH_DAMP: usize = 7;
const LOW_DAMP: usize = 8;
const SPREAD: usize = 9;
const WET: usize = 10;
const LTR_TIME: usize = 11;
const LTR_FEEDBACK: usize = 12;
const RTL_TIME: usize = 13;
const RTL_FEEDBACK: usize = 14;
const CUTOFF: usize = 15;
const BPM: usize = 16;
const SCAPE_FEEDBACK: usize = 17;
const SCAPE_DRY: usize = 18;
const SCAPE_BLEND: usize = 19;

const MODE_KEYS: [&str; 3] = ["lcr", "canyon", "scape"];
const DIVISION_KEYS: [&str; 3] = ["half", "twoThirds", "threeQuarters"];
const TEMPO_KEYS: [&str; 2] = ["knob", "host"];

/// The length of a glide, in frames: the block the originals ramp their levels and delays over (the renderer's 256)
const RAMP: u32 = 256;
/// The lowest and highest tempo Scape takes (its `bpm` range)
const BPM_MIN: f32 = 30.0;
const BPM_MAX: f32 = 240.0;
/// The C float's `1 / RAND_MAX` (the constant is `(float) RAND_MAX`, which rounds to 2^31)
const RAND_MAX_F32: f32 = 2_147_483_648.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Lcr,
    Canyon,
    Scape,
}

impl Mode {
    pub fn key(self) -> &'static str {
        MODE_KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        [Mode::Lcr, Mode::Canyon, Mode::Scape].into_iter().find(|m| m.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Division {
    Half,
    TwoThirds,
    ThreeQuarters,
}

impl Division {
    /// The second tap's time as a share of the first (Scape's `dividers`)
    fn ratio(self) -> f64 {
        match self {
            Division::Half => 0.5,
            Division::TwoThirds => 0.66666666666666666667,
            Division::ThreeQuarters => 0.75,
        }
    }

    pub fn from_key(key: &str) -> Option<Division> {
        [Division::Half, Division::TwoThirds, Division::ThreeQuarters]
            .into_iter()
            .find(|d| DIVISION_KEYS[*d as usize] == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tempo {
    Knob,
    Host,
}

impl Tempo {
    pub fn from_key(key: &str) -> Option<Tempo> {
        match key {
            "knob" => Some(Tempo::Knob),
            "host" => Some(Tempo::Host),
            _ => None,
        }
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.delaylab.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    // a change of mode is another algorithm: it starts its own sound (the old one plays its tail, as the trait allows)
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:delaylab", 2);
    for (key, lo, hi, default, unit) in PARAMS {
        schema = schema.param(ParamSpec::new(key, lo, hi, default).unit(unit));
    }
    vec![
        schema
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Lcr.key()))
            .field(FieldSpec::choice("division", &DIVISION_KEYS, DIVISION_KEYS[0]))
            .field(FieldSpec::choice("tempo", &TEMPO_KEYS, TEMPO_KEYS[0])),
    ]
}

/// The C library's `rand()` (glibc-free): the minimal-standard generator `x = 16807 x mod (2^31 - 1)` from seed 1,
/// the sequence the reference renders drew from
#[derive(Clone, Copy, Debug)]
struct Rand(u64);

impl Rand {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = (16_807 * self.0) % 2_147_483_647;
        self.0
    }

    /// The original's `frandom()`: `(float) rand() / (float) RAND_MAX`
    fn frandom(&mut self) -> f32 {
        self.next() as f32 / RAND_MAX_F32
    }
}

/// The flush of the original's `flush_to_zero`: values of an exponent under 2^-111 are zero
fn flush_to_zero(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// A round to the nearest integer, ties to even (the original's `lrintf`)
fn lrint(f: f32) -> u32 {
    f.round_ties_even() as u32
}

// ---------------------------------------------------------------------------------------------------------------
// L/C/R

/// The biquad of the original (`util/biquad.h`): direct form I, with its state
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    a1: f32,
    a2: f32,
    b0: f32,
    b1: f32,
    b2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 + self.a1 * self.y1 + self.a2 * self.y2;
        let y = flush_to_zero(y);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    fn clear(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    /// `ls_set_params`: a low shelf at `fc`, `gain` dB, slope `slope`
    fn low_shelf(&mut self, fc: f32, gain: f32, slope: f32, fs: f32) {
        let w = (2.0 * std::f64::consts::PI * f64::from(fc).clamp(1.0, f64::from(fs) / 2.0) / f64::from(fs)) as f32;
        let (cw, sw) = (w.cos(), w.sin());
        let a = 10f32.powf(gain * 0.025);
        // (the low shelf takes (A - 1) squared in double, the high shelf in float: as the originals do)
        let am1 = f64::from(a - 1.0);
        let b = (f64::from((1.0 + a * a) / slope.clamp(0.0001, 1.0)) - am1 * am1).sqrt() as f32;
        let apc = cw * (a + 1.0);
        let amc = cw * (a - 1.0);
        let bs = b * sw;
        let a0r = 1.0 / (a + 1.0 + amc + bs);
        self.b0 = a0r * a * (a + 1.0 - amc + bs);
        self.b1 = a0r * 2.0 * a * (a - 1.0 - apc);
        self.b2 = a0r * a * (a + 1.0 - amc - bs);
        self.a1 = a0r * 2.0 * (a - 1.0 + apc);
        self.a2 = a0r * (-a - 1.0 - amc + bs);
    }

    /// `hs_set_params`: a high shelf at `fc`, `gain` dB, slope `slope`
    fn high_shelf(&mut self, fc: f32, gain: f32, slope: f32, fs: f32) {
        let w = (2.0 * std::f64::consts::PI * f64::from(fc).clamp(1.0, f64::from(fs) / 2.0) / f64::from(fs)) as f32;
        let (cw, sw) = (w.cos(), w.sin());
        let a = 10f32.powf(gain * 0.025);
        let b = (f64::from((1.0 + a * a) / slope.clamp(0.0001, 1.0)) - f64::from((a - 1.0) * (a - 1.0))).sqrt() as f32;
        let apc = cw * (a + 1.0);
        let amc = cw * (a - 1.0);
        let bs = b * sw;
        let a0r = 1.0 / (a + 1.0 - amc + bs);
        self.b0 = a0r * a * (a + 1.0 + amc + bs);
        self.b1 = a0r * -2.0 * a * (a - 1.0 + apc);
        self.b2 = a0r * a * (a + 1.0 + amc - bs);
        self.a1 = a0r * -2.0 * (a - 1.0 - apc);
        self.a2 = a0r * (-a - 1.0 + amc + bs);
    }
}

/// Every parameter's glide. A control that moves is ramped toward its target the way the original's levels and delays
/// are: at every block of [`RAMP`] frames (counted from the activation, so the result does not depend on how the host
/// cuts its blocks) the step to the target is set, `(target - now) / block`, and the value is accumulated frame by
/// frame. The values are in the units the processing reads them in (the levels and delays of L/C/R as fractions and
/// samples, the rest as the parameters). The levels and delays of L/C/R start from silence, as the original's do; the
/// others start at their values.
#[derive(Clone, Copy, Debug)]
struct Glides {
    now: [f32; N_PARAMS],
    step: [f32; N_PARAMS],
    target: [f32; N_PARAMS],
    frames_done: u32,
}

impl Glides {
    fn new(start: [f32; N_PARAMS]) -> Self {
        Self { now: start, step: [0.0; N_PARAMS], target: start, frames_done: 0 }
    }

    /// The next frame's values
    #[inline]
    fn tick(&mut self) -> [f32; N_PARAMS] {
        if self.frames_done % RAMP == 0 {
            for i in 0..N_PARAMS {
                self.step[i] = (self.target[i] - self.now[i]) * (1.0 / RAMP as f32);
            }
        }
        self.frames_done = self.frames_done.wrapping_add(1);
        for i in 0..N_PARAMS {
            self.now[i] += self.step[i];
        }
        self.now
    }
}

/// The values a glide starts at: the levels and delays of L/C/R from silence (the original's activation), the rest
/// at the parameters; in the units the glides keep (see [`Glides`])
fn start_values(p: &[f32; N_PARAMS], mode: Mode, fs: f32, tempo_host: bool) -> [f32; N_PARAMS] {
    let mut s = unit_values(p, fs, tempo_host);
    if mode == Mode::Lcr {
        for i in [LEFT_LEVEL, CENTRE_LEVEL, RIGHT_LEVEL, LEFT_DELAY, CENTRE_DELAY, RIGHT_DELAY] {
            s[i] = 0.0;
        }
    }
    s
}

/// The parameters in the glides' units: the levels as fractions, the L/C/R delays in samples, the rest as they are
fn unit_values(p: &[f32; N_PARAMS], fs: f32, tempo_host: bool) -> [f32; N_PARAMS] {
    let mut u = *p;
    for i in [LEFT_LEVEL, CENTRE_LEVEL, RIGHT_LEVEL] {
        u[i] = p[i] * 0.01;
    }
    for i in [LEFT_DELAY, CENTRE_DELAY, RIGHT_DELAY] {
        u[i] = p[i] * fs * 0.001;
    }
    if tempo_host {
        u[BPM] = HOST_BPM_START;
    }
    u
}

/// The tempo the host's is taken to be before the transport has said (the same as the unit's first one)
const HOST_BPM_START: f32 = 120.0;

struct Lcr {
    buf: Vec<f32>,
    mask: u32,
    pos: u32,
    /// The low shelf, the high shelf (the feedback path's filters)
    filters: [Biquad; 2],
    /// The damping the filters were last set for (NaN: not yet)
    damp: [f32; 2],
    fs: f32,
}

impl Lcr {
    fn new(fs: f32) -> Self {
        // the original's line: the first power of two of 32768 and up that holds 2.7 s
        let mut size: usize = 32_768;
        while (size as f32) < fs * 2.7 {
            size *= 2;
        }
        Self {
            buf: vec![0.0; size],
            mask: (size - 1) as u32,
            pos: 0,
            filters: [Biquad::default(); 2],
            damp: [f32::NAN; 2],
            fs,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.filters.iter_mut().for_each(Biquad::clear);
    }

    fn process(&mut self, g: &mut Glides, frames: &mut [[f32; 2]]) {
        let fs = self.fs;
        let mask = self.mask;
        for frame in frames.iter_mut() {
            let v = g.tick();
            let fb = (v[FEEDBACK] * 0.01).clamp(-0.99, 0.99);
            let spr_t = 0.5 + v[SPREAD] * 0.01;
            let spr_o = 0.5 - v[SPREAD] * 0.01;
            let wet = v[WET] * 0.01;
            // the damping's filters follow the glide (they are set again only when it has moved)
            if self.damp != [v[LOW_DAMP], v[HIGH_DAMP]] {
                let low_d = v[LOW_DAMP];
                let high_d = v[HIGH_DAMP];
                self.filters[0].low_shelf(fs * 0.0001 * 2f32.powf(low_d * 0.12), -0.5 * low_d, 0.5, fs);
                self.filters[1].high_shelf(fs * (0.41 - 0.0001 * 2f32.powf(high_d * 0.12)), -70.0, 0.9, fs);
                self.damp = [low_d, high_d];
            }
            // the levels (fractions) and the delays (samples) are the glides' own units
            let (ll, cl, rl) = (v[LEFT_LEVEL], v[CENTRE_LEVEL], v[RIGHT_LEVEL]);
            let (ld, cd, rd) = (v[LEFT_DELAY], v[CENTRE_DELAY], v[RIGHT_DELAY]);
            let (in_l, in_r) = (frame[0], frame[1]);
            let pos = self.pos;
            let at = |n: u32| (pos.wrapping_sub(n)) & mask;
            // the input goes in; the feedback is read back after it (a centre delay of 0 reads the new sample)
            self.buf[pos as usize] = in_l + in_r;
            let mut fbs = self.buf[at(lrint(cd)) as usize] * fb;
            fbs = flush_to_zero(fbs);
            fbs = self.filters[0].run(fbs);
            fbs = self.filters[1].run(fbs);
            self.buf[pos as usize] += fbs;
            let centre = self.buf[at(lrint(cd)) as usize];
            let left = self.buf[at(lrint(ld)) as usize] * ll + centre * cl;
            let right = self.buf[at(lrint(rd)) as usize] * rl + centre * cl;
            frame[0] = in_l * (1.0 - wet) + (left * spr_t + right * spr_o) * wet;
            frame[1] = in_r * (1.0 - wet) + (left * spr_o + right * spr_t) * wet;
            self.pos = (pos + 1) & mask;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Canyon

struct Canyon {
    size: usize,
    data_l: Vec<f32>,
    data_r: Vec<f32>,
    pos: usize,
    accum_l: f32,
    accum_r: f32,
    sample_rate: f32,
}

impl Canyon {
    fn new(sample_rate: f32) -> Self {
        // the original's line holds one second
        let size = (sample_rate as usize).max(1);
        Self { size, data_l: vec![0.0; size], data_r: vec![0.0; size], pos: 0, accum_l: 0.0, accum_r: 0.0, sample_rate }
    }

    fn reset(&mut self) {
        self.data_l.fill(0.0);
        self.data_r.fill(0.0);
        self.pos = 0;
        self.accum_l = 0.0;
        self.accum_r = 0.0;
    }

    fn process(&mut self, g: &mut Glides, frames: &mut [[f32; 2]]) {
        let sr = self.sample_rate;
        let size = self.size;
        // the cutoff's coefficient is set again only when its glide has moved
        let mut cutoff = f32::NAN;
        let (mut filter_invmag, mut filter_mag) = (0.0f32, 1.0f32);
        for frame in frames.iter_mut() {
            let v = g.tick();
            let ltr_off = (v[LTR_TIME] * sr) as usize;
            let rtl_off = (v[RTL_TIME] * sr) as usize;
            let ltr_fb = v[LTR_FEEDBACK] * 0.01;
            let rtl_fb = v[RTL_FEEDBACK] * 0.01;
            let ltr_invmag = 1.0 - ltr_fb.abs();
            let rtl_invmag = 1.0 - rtl_fb.abs();
            if v[CUTOFF] != cutoff {
                cutoff = v[CUTOFF];
                filter_invmag = 0.5f64.powf((4.0 * std::f64::consts::PI * f64::from(cutoff)) / f64::from(sr)) as f32;
                filter_mag = 1.0 - filter_invmag;
            }
            let pos1 = (self.pos + size - rtl_off) % size;
            let pos2 = (self.pos + size - ltr_off) % size;
            let mut accum_l = frame[0] * rtl_invmag + self.data_r[pos1] * rtl_fb;
            let mut accum_r = frame[1] * ltr_invmag + self.data_l[pos2] * ltr_fb;
            // flushed: the tail of an input that has ended runs through the subnormals otherwise (a slow path)
            accum_l = flush_to_zero(self.accum_l * filter_invmag + accum_l * filter_mag);
            accum_r = flush_to_zero(self.accum_r * filter_invmag + accum_r * filter_mag);
            self.accum_l = accum_l;
            self.accum_r = accum_r;
            self.data_l[self.pos] = accum_l;
            self.data_r[self.pos] = accum_r;
            frame[0] = accum_l;
            frame[1] = accum_r;
            self.pos = (self.pos + 1) % size;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Scape

/// The state-variable filter of the original (`dsp/SVF.h`, oversampling 1)
#[derive(Clone, Copy, Debug)]
struct Svf {
    f: f32,
    q: f32,
    qnorm: f32,
    lo: f32,
    band: f32,
    hi: f32,
    band_out: bool,
}

impl Svf {
    fn new(band_out: bool) -> Self {
        let mut s = Self { f: 0.0, q: 0.0, qnorm: 0.0, lo: 0.0, band: 0.0, hi: 0.0, band_out };
        s.set_f_q(0.1, 0.1);
        s
    }

    fn reset(&mut self) {
        self.hi = 0.0;
        self.band = 0.0;
        self.lo = 0.0;
    }

    /// `set_f_Q`: `fc` as the original passes it (a double), `q` likewise
    fn set_f_q(&mut self, fc: f64, q: f64) {
        let f = (2.0 * (std::f64::consts::PI * fc).sin()).min(0.25);
        self.f = f as f32;
        let mut qv = (2.0 * (q.powf(0.1) * std::f64::consts::PI * 0.5).cos()) as f32;
        // the original's `2 / f` is a float division
        let limit = 2.0f32 / self.f;
        let inner = (2.0f64).min(f64::from(limit) - f64::from(self.f) * 0.5);
        qv = if f64::from(qv) < inner { qv } else { inner as f32 };
        self.q = qv;
        self.qnorm = ((f64::from(qv.abs())) / 2.0 + 0.001).sqrt() as f32;
    }

    fn process(&mut self, x: f32) -> f32 {
        let x = self.qnorm * x;
        self.hi = x - self.lo - self.q * self.band;
        self.band += self.f * self.hi;
        self.lo += self.f * self.band;
        if self.band_out { self.band } else { self.lo }
    }
}

/// One-pole high-pass (`dsp/OnePole.h`)
#[derive(Clone, Copy, Debug, Default)]
struct OnePoleHp {
    a0: f32,
    a1: f32,
    b1: f32,
    x1: f32,
    y1: f32,
}

impl OnePoleHp {
    fn set_f(&mut self, f: f64) {
        let d = (-2.0 * std::f64::consts::PI * f).exp();
        self.a0 = ((1.0 + d) / 2.0) as f32;
        self.a1 = ((1.0 + d) / -2.0) as f32;
        self.b1 = d as f32;
    }

    fn process(&mut self, x: f32) -> f32 {
        self.y1 = self.a0 * x + self.a1 * self.x1 + self.b1 * self.y1;
        self.x1 = x;
        self.y1
    }

    fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// The delay line of the original (`dsp/Delay.h`): a power-of-two ring, read with linear interpolation
struct ScapeDelay {
    data: Vec<f32>,
    mask: usize,
    write: usize,
}

impl ScapeDelay {
    fn new(n: usize) -> Self {
        let size = n.next_power_of_two();
        Self { data: vec![0.0; size], mask: size - 1, write: n }
    }

    fn reset(&mut self) {
        self.data.fill(0.0);
    }

    /// `operator[]`: the sample `i` back from the write position
    fn back(&self, i: usize) -> f32 {
        self.data[self.write.wrapping_sub(i) & self.mask]
    }

    fn put(&mut self, x: f32) {
        self.data[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    fn get_at(&self, f: f32) -> f32 {
        let n = f as usize;
        let frac = f - n as f32;
        (1.0 - frac) * self.back(n) + frac * self.back(n + 1)
    }
}

/// Lorenz fractal (`dsp/Lorenz.h`), one per side: the wobble that moves the taps between the sides
#[derive(Clone, Copy, Debug)]
struct Lorenz {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    i: usize,
}

impl Lorenz {
    const A: f64 = 10.0;
    const B: f64 = 28.0;
    const C: f64 = 8.0 / 3.0;

    /// `init()` with the defaults (the seed 0, 10000 settling steps at h = 0.001), then `set_rate`
    fn new(rng: &mut Rand, rate: f64) -> Self {
        let mut l = Self { x: [0.0; 2], y: [0.0; 2], z: [0.0; 2], h: 0.001, i: 0 };
        l.x[0] = 0.1 + 0.0 - f64::from(rng.frandom()) * 0.1;
        for _ in 0..10_000 {
            l.step();
        }
        // (the warm-up's h is back at 0.001, then set_rate takes its place)
        l.h = (rate * 0.015).max(0.0000001);
        l
    }

    fn step(&mut self) {
        let i = self.i;
        let j = i ^ 1;
        self.x[j] = self.x[i] + self.h * Self::A * (self.y[i] - self.x[i]);
        self.y[j] = self.y[i] + self.h * (self.x[i] * (Self::B - self.z[i]) - self.y[i]);
        self.z[j] = self.z[i] + self.h * (self.x[i] * self.y[i] - Self::C * self.z[i]);
        self.i = j;
    }

    fn get(&mut self) -> f32 {
        self.step();
        let i = self.i;
        let y = 0.018 * (self.y[i] - 0.172);
        let z = 0.019 * (self.z[i] - 25.43);
        (0.5 * y + z) as f32
    }
}

struct Scape {
    rng: Rand,
    fs: f64,
    /// The delay line: 2.01 seconds (30 BPM and more)
    delay: ScapeDelay,
    lfo: [Lorenz; 2],
    svf: [Svf; 4],
    hipass: [OnePoleHp; 4],
    /// The samples left in the current tuning's half cycle (a double, as the original keeps it)
    period: f64,
    /// The renormal constant: flips every segment, as the original's does (it is 5e-14, far under any residue)
    normal: f32,
}

impl Scape {
    fn new(sample_rate: f32, seed: u64) -> Self {
        let fs = f64::from(sample_rate);
        let mut rng = Rand::new(seed);
        let delay = ScapeDelay::new((2.01 * fs) as usize);
        let lfo = [Lorenz::new(&mut rng, 0.00000001 * fs), Lorenz::new(&mut rng, 0.00000001 * fs)];
        let mut s = Self {
            rng,
            fs,
            delay,
            lfo,
            svf: [Svf::new(true), Svf::new(true), Svf::new(true), Svf::new(false)],
            hipass: [OnePoleHp::default(); 4],
            period: 0.0,
            normal: 0.000_000_000_000_05,
        };
        for h in &mut s.hipass {
            h.set_f(250.0 / fs);
        }
        s
    }

    fn reset(&mut self) {
        self.svf.iter_mut().for_each(Svf::reset);
        self.hipass.iter_mut().for_each(OnePoleHp::reset);
        self.delay.reset();
        self.period = 0.0;
    }

    /// Retunes the four filters: two draws for the four, as the original's `one_cycle` does
    fn retune(&mut self, t2: f64) {
        self.period = t2 * 0.5;
        let fs = self.fs;
        let f = self.rng.frandom();
        let f = f * f * f;
        self.svf[0].set_f_q(300.0 + f64::from(300.0 * f) / fs, 0.3);
        self.svf[3].set_f_q(300.0 + f64::from(1200.0 * f) / fs, 0.6);
        let f = self.rng.frandom();
        let f = f * f * f;
        self.svf[1].set_f_q(400.0 + f64::from(2400.0 * f) / fs, f64::from(f));
        self.svf[2].set_f_q(400.0 + f64::from(2400.0 * f) / fs, f64::from(1.0 - f));
    }

    fn process(&mut self, g: &mut Glides, division: Division, frames: &mut [[f32; 2]]) {
        let len = frames.len();
        let mut at = 0;
        while at < len {
            self.normal = -self.normal;
            if self.period <= 1.0 {
                // the tuning's cycle is the tempo where it is now
                let t2 = self.fs * 60.0 / f64::from(g.now[BPM].clamp(BPM_MIN, BPM_MAX)) * division.ratio();
                self.retune(t2);
            }
            let n = (self.period as usize).min(len - at);
            if n < 1 {
                break;
            }
            for frame in &mut frames[at..at + n] {
                let v = g.tick();
                let t1 = self.fs * 60.0 / f64::from(v[BPM].clamp(BPM_MIN, BPM_MAX));
                let t2 = t1 * division.ratio();
                let fb = (v[SCAPE_FEEDBACK] * 0.01).clamp(0.0, 1.0);
                let dry = f64::from((v[SCAPE_DRY] * 0.01).clamp(0.0, 1.0));
                let dry = dry * dry;
                let blend = f64::from((v[SCAPE_BLEND] * 0.01).clamp(0.0, 1.0));
                let mono = 0.5 * (frame[0] + frame[1]);
                let x0 = mono + self.normal;
                let x1 = self.delay.get_at(t1 as f32);
                let x2 = self.delay.get_at(t2 as f32);
                self.delay.put(x0 + fb * x1 + self.normal);
                let x = (dry * f64::from(x0)
                    + 0.2 * f64::from(self.svf[0].process(x0))
                    + 0.6 * f64::from(self.svf[3].process(x0))) as f32;
                let x1 = self.svf[1].process(x1 - self.normal);
                let x2 = self.svf[2].process(x2 - self.normal);
                let x1 = self.hipass[1].process(x1);
                let x2 = self.hipass[2].process(x2);
                let x1l = self.lfo[0].get().abs();
                let x1r = 1.0 - x1l;
                let x2r = self.lfo[1].get().abs();
                let x2l = 1.0 - x2r;
                frame[0] = (f64::from(x) + blend * f64::from(x1 * x1l + x2 * x2l)) as f32;
                frame[1] = (f64::from(x) + blend * f64::from(x2 * x2r + x1 * x1r)) as f32;
            }
            at += n;
            self.period -= n as f64;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The unit

enum Voice {
    Lcr(Box<Lcr>),
    Canyon(Box<Canyon>),
    Scape(Box<Scape>),
}

pub struct DelayLab {
    /// The parameters as set (the glides follow them)
    p: [f32; N_PARAMS],
    mode: Mode,
    division: Division,
    tempo_host: bool,
    /// The host's tempo, from the transport
    host_bpm: f32,
    fs: f32,
    glides: Glides,
    voice: Voice,
}

impl std::fmt::Debug for DelayLab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DelayLab").finish_non_exhaustive()
    }
}

impl DelayLab {
    fn new(p: [f32; N_PARAMS], mode: Mode, division: Division, tempo_host: bool, sample_rate: f32, seed: u64) -> Self {
        let voice = match mode {
            Mode::Lcr => Voice::Lcr(Box::new(Lcr::new(sample_rate))),
            Mode::Canyon => Voice::Canyon(Box::new(Canyon::new(sample_rate))),
            Mode::Scape => Voice::Scape(Box::new(Scape::new(sample_rate, seed))),
        };
        let glides = Glides::new(start_values(&p, mode, sample_rate, tempo_host));
        Self { p, mode, division, tempo_host, host_bpm: HOST_BPM_START, fs: sample_rate, glides, voice }
    }
}

impl Effect for DelayLab {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(v) = self.p.get_mut(index).filter(|_| value.is_finite()) {
            *v = value;
        }
    }

    fn transport(&mut self, t: &Transport) {
        self.host_bpm = t.bpm as f32;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // every control glides toward its parameter; the host's tempo is the Scape tempo when it is followed
        let mut targets = unit_values(&self.p, self.fs, self.tempo_host);
        if self.tempo_host {
            targets[BPM] = self.host_bpm;
        }
        self.glides.target = targets;
        // the tempo is not a level to ramp up from: the first block after the activation is at the tempo it has
        if self.glides.frames_done == 0 {
            self.glides.now[BPM] = targets[BPM];
        }
        match &mut self.voice {
            Voice::Lcr(v) => v.process(&mut self.glides, frames),
            Voice::Canyon(v) => v.process(&mut self.glides, frames),
            Voice::Scape(v) => v.process(&mut self.glides, self.division, frames),
        }
    }

    fn reset(&mut self) {
        match &mut self.voice {
            Voice::Lcr(v) => {
                v.reset();
                // the original's activation starts the levels and delays from silence again
                self.glides = Glides::new(start_values(&self.p, self.mode, self.fs, self.tempo_host));
            }
            Voice::Canyon(v) => v.reset(),
            Voice::Scape(v) => v.reset(),
        }
    }

    /// A rebuild of the same mode takes over the sound (lines, filters, glides, the generator); another mode starts
    /// its own
    fn adopt(&mut self, old: &mut Self) -> bool {
        let same = match (&mut self.voice, &mut old.voice) {
            (Voice::Lcr(new), Voice::Lcr(old)) => {
                std::mem::swap(&mut new.buf, &mut old.buf);
                new.pos = old.pos;
                new.filters = old.filters;
                new.damp = old.damp;
                true
            }
            (Voice::Canyon(new), Voice::Canyon(old)) => {
                std::mem::swap(&mut new.data_l, &mut old.data_l);
                std::mem::swap(&mut new.data_r, &mut old.data_r);
                new.pos = old.pos;
                new.accum_l = old.accum_l;
                new.accum_r = old.accum_r;
                true
            }
            (Voice::Scape(new), Voice::Scape(old)) => {
                std::mem::swap(&mut new.delay.data, &mut old.delay.data);
                new.delay.write = old.delay.write;
                new.svf = old.svf;
                new.hipass = old.hipass;
                new.lfo = old.lfo.clone();
                new.rng = old.rng;
                new.period = old.period;
                new.normal = old.normal;
                true
            }
            _ => false,
        };
        if same {
            self.glides = old.glides;
        }
        same
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut p = [0.0f32; 20];
    for (slot, (key, ..)) in p.iter_mut().zip(PARAMS) {
        *slot = view.param_f32(key)?;
    }
    let mode = view.choice("mode", Mode::from_key)?;
    let division = view.choice("division", Division::from_key)?;
    let tempo_host = view.choice("tempo", Tempo::from_key)? == Tempo::Host;
    let rate = cx.spec.sample_rate as f32;
    // the first pair draws the original's sequence from its seed; the others start their own
    let mut pair = 0u64;
    EffectProcessor::build(cx, || {
        let seed = 1 + 104_729 * pair;
        pair += 1;
        Ok(DelayLab::new(p, mode, division, tempo_host, rate, seed))
    })
}
