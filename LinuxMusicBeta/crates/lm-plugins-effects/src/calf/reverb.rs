//! Calf Reverb: a stereo reverb of two banks of six allpass lines in a feedback loop, the lines modulated by one slow
//! sine (Calf's `reverb` and `reverb_audio_module`, `calf/audio_fx.h`, `audio_fx.cpp` and `modules_delay.cpp`;
//! parameters from `metadata.cpp`).
//!
//! Signal path, per sample: the input times Input Gain goes into a pre-delay (Pre Delay, in ms, at least one sample),
//! then through a bass cut (a high-pass at Bass Cut) and a treble cut (a low-pass at Treble Cut) on each side. The
//! reverb itself: each side's signal, with the other side's last tap added, runs through six allpass lines (their
//! lengths set by Room Size, Calf's six room types), each read at a fractional delay that the sine modulates; after
//! the third line the signal is tapped for the output, and at the end of the loop it is damped (High Freq Damp, a
//! low-pass) and fed back (Decay Time sets the feedback). Output: the dry input (Dry Amount) plus the reverb's taps
//! (Wet Amount), times Output Gain. Diffusion sets how fast the echoes of the lines decay within the loop.
//!
//! Calf's "Active" switch is not ported: the rack's bypass takes its place. The LFO starts at phase 0 with the
//! sample rate, as the original's does.
//!
//! Departure from Calf (rate): Calf tunes the line lengths and the modulation depth in samples for 48 kHz, so its
//! reverb is slower and darker at a higher rate. Here each length and depth is the same time at any rate: scaled by
//! rate/48000 (`Tank::scale`), with the lines held in 8192 samples. At 48 kHz it is exactly Calf's.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading).
//!
//! Calf's copyright (the source file, `modules_delay.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use lm_plugin::StateView;

use super::primitives::{sanitize_f, Vumeter};
use crate::effect::{no_ports, put_f32s, Effect, EffectProcessor, Knobs};

pub const ID: &str = "calf-reverb";

/// The allpass lines: Calf's are `simple_delay<2048, float>`; here 8192, so that the lines stretched to 192 kHz (four
/// times their 48 kHz length, see `Tank::scale`) and their modulation still fit. The delays read are the same either way
const LINE_LEN: usize = 8192;
const LINE_MASK: usize = LINE_LEN - 1;
/// Calf's pre-delay memory: `simple_delay<131072, stereo_sample<float>>`
const PRE_LEN: usize = 131_072;
const PRE_MASK: usize = PRE_LEN - 1;
/// The LFO's phase: `fixed_point<unsigned int, 25>` (7 integer bits index its table, 25 fraction bits)
const PHASE_FRAC: u32 = 25;

/// The knobs, in the order of the schema's params (Calf's parameter order)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const DECAY: usize = 2;
const HF_DAMP: usize = 3;
const DIFFUSION: usize = 4;
const AMOUNT: usize = 5;
const DRY: usize = 6;
const PREDELAY: usize = 7;
const BASS_CUT: usize = 8;
const TREBLE_CUT: usize = 9;
const KEYS: [&str; 10] = [
    "level_in",
    "level_out",
    "decay_time",
    "hf_damp",
    "diffusion",
    "amount",
    "dry",
    "predelay",
    "bass_cut",
    "treble_cut",
];

/// Room Size: Calf's six room types, in its order (`reverb_room_sizes`)
const ROOM_KEYS: [&str; 6] = ["small", "medium", "large", "tunnel", "large_smooth", "experimental"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-reverb.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Input and Output Gain (64 each) and Wet and Dry (2 each) add up to this much gain at most, and the reverb's
    // loop adds some on top of its input
    tests: TestHints { max_level: 64.0 * 64.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![NodeSchema::new("plugin:calf-reverb", 1)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[DECAY], 0.4, 15.0, 1.5).scale(Scale::Log).unit("s"))
        .param(ParamSpec::new(KEYS[HF_DAMP], 2000.0, 20000.0, 5000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[DIFFUSION], 0.0, 1.0, 0.5).unit("%"))
        .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 2.0, 0.25))
        .param(ParamSpec::new(KEYS[DRY], 0.0, 2.0, 1.0))
        .param(ParamSpec::new(KEYS[PREDELAY], 0.0, 500.0, 0.0).unit("ms"))
        .param(ParamSpec::new(KEYS[BASS_CUT], 20.0, 20000.0, 300.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[TREBLE_CUT], 20.0, 20000.0, 5000.0).scale(Scale::Log).unit("Hz"))
        .field(FieldSpec::choice("room_size", &ROOM_KEYS, "large"))]
}

/// Room Size as Calf's index (0 small .. 5 experimental)
fn room_from_key(key: &str) -> Option<u8> {
    ROOM_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

/// Calf's `clip` (`dsp::clip`): the value held between the two bounds
fn clip(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Calf's `inertia<linear_ramp>` (`gain_smoothing`): a value that moves to its target over a fixed number of samples
#[derive(Clone, Copy, Debug)]
struct Ramped {
    value: f32,
    old: f32,
    count: u32,
    len: u32,
    mul: f32,
    delta: f32,
}

impl Ramped {
    /// Calf's `gain_smoothing` at a sample rate: a ramp of sr/100 samples, starting at 0
    fn new(rate: u32) -> Ramped {
        Ramped::with_len((rate / 100).max(1))
    }

    /// A ramp of `len` samples, starting at 0 (Calf's `gain_smoothing` as it is made: 64 samples)
    fn with_len(len: u32) -> Ramped {
        Ramped { value: 0.0, old: 0.0, count: 0, len, mul: 1.0f32 / len as f32, delta: 0.0 }
    }

    /// `set_inertia`: a new target starts a ramp from where the value is now
    fn set(&mut self, source: f32) {
        if source != self.old {
            self.delta = self.mul * (source - self.value);
            self.count = self.len;
            self.old = source;
        }
    }

    /// `get()`: one step, and the value
    fn get(&mut self) -> f32 {
        if self.count == 0 {
            return self.old;
        }
        self.value += self.delta;
        self.count -= 1;
        if self.count == 0 {
            self.value = self.old;
        }
        self.value
    }
}

/// Calf's `onepole<float>`: a first-order filter, its coefficients from the bilinear transform (`tan`)
#[derive(Clone, Copy, Debug, Default)]
struct OnePole {
    x1: f32,
    y1: f32,
    a0: f32,
    a1: f32,
    b1: f32,
}

impl OnePole {
    /// `set_lp(fc, sr)`
    fn set_lp(&mut self, fc: f32, sr: f32) {
        let x = (std::f64::consts::PI * f64::from(fc) / f64::from(2.0f32 * sr)).tan() as f32;
        let q = 1.0 / (1.0 + x);
        self.a0 = x * q;
        self.a1 = self.a0;
        self.b1 = (x - 1.0) * q;
    }

    /// `set_hp(fc, sr)`
    fn set_hp(&mut self, fc: f32, sr: f32) {
        let x = (std::f64::consts::PI * f64::from(fc) / f64::from(2.0f32 * sr)).tan() as f32;
        let q = 1.0 / (1.0 + x);
        self.a0 = q;
        self.a1 = -self.a0;
        self.b1 = (x - 1.0) * q;
    }

    /// `copy_coeffs`: the same filter as another, its memory not copied
    fn copy_coeffs(&mut self, src: &OnePole) {
        self.a0 = src.a0;
        self.a1 = src.a1;
        self.b1 = src.b1;
    }

    fn process(&mut self, input: f32) -> f32 {
        let out = input * self.a0 + self.x1 * self.a1 - self.y1 * self.b1;
        self.x1 = input;
        self.y1 = out;
        out
    }

    fn sanitize(&mut self) {
        self.x1 = sanitize_f(self.x1);
        self.y1 = sanitize_f(self.y1);
    }
}

/// One of the reverb's allpass lines (Calf's `simple_delay<2048>::process_allpass_comb_lerp16`): a line read at a
/// fractional delay (16 fraction bits), with its feedback taken at the same tap
struct Line {
    buf: Vec<f32>,
    pos: usize,
}

impl Line {
    fn new() -> Line {
        Line { buf: vec![0.0; LINE_LEN], pos: 0 }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    /// `delay` is in 16.16 fixed point, as Calf passes it
    fn process(&mut self, input: f32, delay: u32, fb: f32) -> f32 {
        let ipart = (delay >> 16) as usize;
        let frac = (delay & 0xFFFF) as f32 * (1.0 / 65536.0);
        let ppos = self.pos.wrapping_sub(ipart) & LINE_MASK;
        let pppos = ppos.wrapping_sub(1) & LINE_MASK;
        let (v1, v2) = (self.buf[ppos], self.buf[pppos]);
        let old = v1 + (v2 - v1) * frac;
        let cur = sanitize_f(input + fb * old);
        self.buf[self.pos] = cur;
        self.pos = (self.pos + 1) & LINE_MASK;
        old - fb * cur
    }
}

/// Calf's `dsp::reverb`: the loop of the twelve allpass lines, the modulating sine, the damping and the feedback
struct Tank {
    apl: [Line; 6],
    apr: [Line; 6],
    /// Calf's sine table: 128 steps of a sine of amplitude 10000, the 129th point for the interpolation
    sine: [i32; 129],
    phase: u32,
    dphase: u32,
    /// The damping of each side's loop (the left, then the right)
    lp: [OnePole; 2],
    old_left: f32,
    old_right: f32,
    typ: i32,
    time: f32,
    fb: f32,
    cutoff: f32,
    diffusion: f32,
    tl: [i32; 6],
    tr: [i32; 6],
    ldec: [f32; 6],
    rdec: [f32; 6],
    sr: i32,
    /// The rate over 48 kHz. Calf tunes its lines in samples for 48 kHz; here every line length and modulation depth is
    /// that time at the rate, so the reverb keeps its decay and colour at any rate (at 48 kHz it is exactly Calf's)
    scale: f64,
}

impl Tank {
    /// Calf's constructor and `setup(sr)`: the defaults, then the rate
    fn new(sr: u32) -> Tank {
        let mut sine = [0i32; 129];
        for (i, v) in sine.iter_mut().enumerate() {
            *v = (10000.0 * (((i * 2) as f64 * std::f64::consts::PI) * (1.0 / 128.0)).sin()) as i32;
        }
        let mut t = Tank {
            apl: std::array::from_fn(|_| Line::new()),
            apr: std::array::from_fn(|_| Line::new()),
            sine,
            phase: 0,
            dphase: 0,
            lp: [OnePole::default(); 2],
            old_left: 0.0,
            old_right: 0.0,
            typ: 2,
            time: 1.0,
            fb: 0.0,
            cutoff: 9000.0,
            diffusion: 1.0,
            tl: [0; 6],
            tr: [0; 6],
            ldec: [0.0; 6],
            rdec: [0.0; 6],
            sr: sr as i32,
            scale: f64::from(sr) / 48_000.0,
        };
        t.setup();
        t
    }

    /// Calf's `setup`: the rate-dependent values, the LFO back at phase 0
    fn setup(&mut self) {
        self.set_time(self.time);
        self.set_cutoff(self.cutoff);
        self.phase = 0;
        // 0.5 * 128 steps of the table a second, as a phase step in the fixed-point format (wrapping, as Calf's does)
        let step = 64.0 / f64::from(self.sr) * f64::from(1u32 << PHASE_FRAC);
        self.dphase = (step as i64) as u32;
        self.update_times();
    }

    /// `set_time`: the feedback that gives the decay time
    fn set_time(&mut self, time: f32) {
        self.time = time;
        self.fb = (1.0 - 0.3 / (f64::from(time * self.sr as f32) / 44100.0)) as f32;
    }

    /// `set_cutoff`: the damping of the loop
    fn set_cutoff(&mut self, cutoff: f32) {
        self.cutoff = cutoff;
        let sr = self.sr as f32;
        self.lp[0].set_lp(cutoff, sr);
        self.lp[1].set_lp(cutoff, sr);
    }

    /// `set_type_and_diffusion`
    fn set_type_and_diffusion(&mut self, typ: i32, diffusion: f32) {
        self.typ = typ;
        self.diffusion = diffusion;
        self.update_times();
    }

    /// `update_times`: the line lengths of the room type (in samples, in 16.16) and their feedbacks
    fn update_times(&mut self) {
        let (l, r) = times(self.typ);
        self.tl = l.map(|n| self.fixed(n));
        self.tr = r.map(|n| self.fixed(n));
        let fdec: f32 = 1000.0 + 2400.0f32 * self.diffusion;
        for i in 0..6 {
            self.ldec[i] = f64::from(-(self.tl[i] as f32 * (1.0 / 65536.0)) / fdec).exp() as f32;
            self.rdec[i] = f64::from(-(self.tr[i] as f32 * (1.0 / 65536.0)) / fdec).exp() as f32;
        }
    }

    /// A length of `n` samples at 48 kHz, as a 16.16 length at this rate
    fn fixed(&self, n: i32) -> i32 {
        (f64::from(n) * 65536.0 * self.scale).round() as i32
    }

    /// The LFO's value (Calf's `lerp_by_fract_int`, shifted down by two)
    fn lfo(&self) -> i32 {
        let ipart = (self.phase >> PHASE_FRAC) as usize;
        let fbits = (self.phase & ((1u32 << PHASE_FRAC) - 1)) as i32;
        let fp = fbits >> (PHASE_FRAC - 14);
        let (v1, v2) = (self.sine[ipart], self.sine[ipart + 1]);
        (v1 + (((v2 - v1) * fp) >> 14)) >> 2
    }

    /// `process(left, right)`: one sample of the loop, the taps out
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let lfo = self.lfo();
        self.phase = self.phase.wrapping_add(self.dphase);
        let (tl, tr, ld, rd, fb) = (self.tl, self.tr, self.ldec, self.rdec, self.fb);
        // the line's length: its base in 16.16, moved by the LFO (a negative factor moves it back)
        let scale = self.scale;
        let at = |base: i32, k: i32| (base + (f64::from(k * lfo) * scale).round() as i32) as u32;

        let mut l = left + self.old_right;
        l = self.apl[0].process(l, at(tl[0], -45), ld[0]);
        l = self.apl[1].process(l, at(tl[1], 47), ld[1]);
        let out_left = l;
        l = self.apl[2].process(l, at(tl[2], 54), ld[2]);
        l = self.apl[3].process(l, at(tl[3], -69), ld[3]);
        l = self.apl[4].process(l, at(tl[4], 69), ld[4]);
        l = self.apl[5].process(l, at(tl[5], -46), ld[5]);
        self.old_left = sanitize_f(self.lp[0].process(l * fb));

        let mut r = right + self.old_left;
        r = self.apr[0].process(r, at(tr[0], -45), rd[0]);
        r = self.apr[1].process(r, at(tr[1], 47), rd[1]);
        let out_right = r;
        r = self.apr[2].process(r, at(tr[2], 54), rd[2]);
        r = self.apr[3].process(r, at(tr[3], -69), rd[3]);
        r = self.apr[4].process(r, at(tr[4], 69), rd[4]);
        r = self.apr[5].process(r, at(tr[5], -46), rd[5]);
        self.old_right = sanitize_f(self.lp[1].process(r * fb));

        (out_left, out_right)
    }

    /// Calf's `extra_sanitize`, and the reset of the lines (Calf's `reverb::reset`)
    fn sanitize(&mut self) {
        for f in &mut self.lp {
            f.sanitize();
        }
    }

    fn reset(&mut self) {
        for line in self.apl.iter_mut().chain(self.apr.iter_mut()) {
            line.reset();
        }
        for f in &mut self.lp {
            f.x1 = 0.0;
            f.y1 = 0.0;
        }
        self.old_left = 0.0;
        self.old_right = 0.0;
    }
}

/// Calf's room types: the line lengths of the left and right sides, in samples (`update_times`); 2 and any other
/// index is the Large room
fn times(typ: i32) -> ([i32; 6], [i32; 6]) {
    match typ {
        0 => ([397, 457, 549, 649, 773, 877], [383, 429, 631, 756, 803, 901]),
        1 => ([697, 957, 649, 1049, 473, 587], [783, 929, 531, 1177, 501, 681]),
        3 => ([1097, 1057, 1049, 1083, 1075, 1003], [1087, 1031, 1039, 1055, 1099, 1073]),
        4 => ([197, 357, 549, 949, 1173, 1477], [133, 229, 431, 1277, 1671, 1881]),
        5 => ([197, 257, 549, 619, 1173, 1577], [133, 179, 431, 497, 1371, 1881]),
        _ => ([697, 957, 649, 1249, 1573, 1877], [783, 929, 531, 1377, 1671, 1781]),
    }
}

/// The pre-delay of the input (Calf's `simple_delay<131072>` of stereo samples)
struct PreDelay {
    buf: Vec<[f32; 2]>,
    pos: usize,
}

impl PreDelay {
    fn new() -> PreDelay {
        PreDelay { buf: vec![[0.0; 2]; PRE_LEN], pos: 0 }
    }

    fn reset(&mut self) {
        self.buf.fill([0.0; 2]);
        self.pos = 0;
    }

    /// The sample `delay` frames back, and the input written in its place
    fn process(&mut self, input: [f32; 2], delay: usize) -> [f32; 2] {
        let out = self.buf[self.pos.wrapping_sub(delay) & PRE_MASK];
        self.buf[self.pos] = input;
        self.pos = (self.pos + 1) & PRE_MASK;
        out
    }
}

struct Reverb {
    knobs: Knobs<10>,
    rate: u32,
    room: u8,
    tank: Tank,
    pre: PreDelay,
    /// The pre-delay in samples (Calf's `predelay_amt`)
    pre_amt: usize,
    /// Each side's treble cut (a low-pass) and bass cut (a high-pass)
    lo: [OnePole; 2],
    hi: [OnePole; 2],
    /// Calf's `amount` (Wet, ramped over sr/100 samples) and `dryamount` (Dry, over 64)
    amount: Ramped,
    dry: Ramped,
    meters: [Vumeter; 4],
}

impl Reverb {
    fn new(knobs: Knobs<10>, room: u8, rate: u32) -> Reverb {
        Reverb {
            knobs,
            rate,
            room,
            tank: Tank::new(rate),
            pre: PreDelay::new(),
            pre_amt: 1,
            lo: [OnePole::default(); 2],
            hi: [OnePole::default(); 2],
            amount: Ramped::new(rate),
            dry: Ramped::with_len(64),
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
        }
    }

    /// Calf's `params_changed`: the reverb, the filters and the gains, from the settings
    fn update(&mut self) {
        let k = &self.knobs;
        let sr = self.rate as f32;
        self.tank.set_type_and_diffusion(i32::from(self.room), k.get(DIFFUSION));
        self.tank.set_time(k.get(DECAY));
        self.tank.set_cutoff(k.get(HF_DAMP));
        self.amount.set(k.get(AMOUNT));
        self.dry.set(k.get(DRY));
        // the cuts stay inside the band the original allows (20 Hz up to 0.49 of the rate)
        let top = (self.rate as f32) * 0.49f32;
        // (the right side's filters are the left's coefficients, as Calf's `copy_coeffs` makes them)
        let mut treble = OnePole::default();
        treble.set_lp(clip(k.get(TREBLE_CUT), 20.0, top), sr);
        let mut bass = OnePole::default();
        bass.set_hp(clip(k.get(BASS_CUT), 20.0, top), sr);
        for f in 0..2 {
            self.lo[f].copy_coeffs(&treble);
            self.hi[f].copy_coeffs(&bass);
        }
        // (at least one sample of pre-delay; the memory holds the longest a setting can ask for, as Calf's does)
        let amt = (sr * k.get(PREDELAY) * (1.0f32 / 1000.0f32) + 1.0) as usize;
        self.pre_amt = amt.min(PRE_LEN - 1);
    }

    /// One sample: the input in, the output out, the meters read
    fn sample(&mut self, in_l: f32, in_r: f32, level_in: f32, level_out: f32) -> [f32; 2] {
        let dry = self.dry.get();
        let wet = self.amount.get();
        let s = [in_l * level_in, in_r * level_in];
        let s2 = self.pre.process(s, self.pre_amt);
        let rl = self.lo[0].process(self.hi[0].process(s2[0]));
        let rr = self.lo[1].process(self.hi[1].process(s2[1]));
        let (rl, rr) = self.tank.process(rl, rr);
        let ol = (dry * s[0] + wet * rl) * level_out;
        let or = (dry * s[1] + wet * rr) * level_out;
        for (m, value) in self.meters.iter_mut().zip([s[0], s[1], ol, or]) {
            m.process(value);
        }
        [ol, or]
    }
}

impl Effect for Reverb {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1], level_in, level_out);
        }
        // Calf's per-block cleanup: the memories of the filters, and the meters' fall
        self.tank.sanitize();
        for f in self.lo.iter_mut().chain(self.hi.iter_mut()) {
            f.sanitize();
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// Forgets the sound: the lines, the pre-delay, the filters and the meters (the LFO keeps its phase)
    fn reset(&mut self) {
        self.tank.reset();
        self.pre.reset();
        for f in self.lo.iter_mut().chain(self.hi.iter_mut()) {
            f.x1 = 0.0;
            f.y1 = 0.0;
        }
        let rate = self.rate;
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, f64::from(rate));
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.tank, &mut old.tank);
        std::mem::swap(&mut self.pre, &mut old.pre);
        self.lo = old.lo;
        self.hi = old.hi;
        self.amount = old.amount;
        self.dry = old.dry;
        self.meters = old.meters;
        true
    }

    /// The live frame: the peaks in (L, R) and out (L, R), then the clip lights in the same order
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
    let view = StateView::new(state);
    let room = view.choice("room_size", room_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Reverb::new(knobs, room, rate)))
}
