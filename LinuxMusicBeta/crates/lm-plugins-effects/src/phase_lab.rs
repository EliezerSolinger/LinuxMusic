//! Phase Lab: five phasers of the LADSPA sets in one rack unit, one mode at a time (the mode is built in: a change of
//! mode rebuilds the unit, which takes over the sound of the old one).
//!
//! The modes, each the DSP of one plugin of the legacy LADSPA sets, ported to Rust and proven sample by sample against
//! the compiled original (tests/phase_lab.rs, the references in tests/data/phaselab/ab/):
//! - SINE: CAPS PhaserI, six all-pass stages swept by a sine oscillator (Tim Goetze, GPL, 2002-7);
//! - FRACTAL: CAPS PhaserII, the same stages swept by the Lorenz fractal (dsp/Lorenz.h, the same author);
//! - ENVELOPE: swh autoPhaser (Steve Harris, GPL): six stages whose sweep follows the input's envelope;
//! - FOUR POLE: swh 4 x 4 pole allpass (Steve Harris, GPL): four groups of four stages, each group with its own
//!   frequency and feedback, in series;
//! - LFO: swh LFO Phaser (Steve Harris, GPL): six stages swept by a table of a half sine, its rate quantised as the
//!   original quantises it. Twists: the rate can be locked to the host's tempo (a note value, the engine's transport:
//!   rule U37) and the right side can trail the left by a stereo offset.
//!
//! The copyright lines of the sources: CAPS "Copyright 2002-7 Tim Goetze <tim@quitte.de>", swh "Steve Harris
//! <steve@plugin.org.uk>". Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! Where the original is not run through the program's mix, the unit adds one: the swh all-pass chains have wet output
//! only (an all-pass chain alone is nearly inaudible), so the ENVELOPE, FOUR POLE and LFO modes take a MIX (dry to wet,
//! 50 % at the defaults, 100 % is the original). The CAPS modes keep their own dry signal (x + depth y), as they do.
//!
//! Departures from the originals' ranges and defaults, on purpose: `depth` and `mix` are percentages of the plugin's
//! 0 to 1; `feedback` takes -99.9 % to 99.9 % (the CAPS modes' range is its positive half; a negative feedback of an
//! all-pass ladder is stable too); `spread` is 0 to 2 for every mode (CAPS' spreads reach pi, in the same law); `rate`
//! of SINE is the CAPS range; the LFO's `lfoRate` (0 to 100 Hz) keeps the swh range, and the LFO's default is 2 Hz
//! (the swh default, 25 Hz, is a buzz). The defaults are musical where the original's would be silent or harsh; the
//! A/B cases set the originals' values explicitly.
//!
//! Numerics: the swh sources are built with -ffast-math (their CMakeLists), and their exponential is a fast
//! approximation (ladspa-util.h, `f_pow2`): the port uses the same approximation, the same rounding of the cycle
//! counts (`lrintf`: round half to even), the same float order. The CAPS sources are C++ in double where they use
//! double. Where a block of the original is 256 frames, nothing here depends on the block: the envelope's every
//! fourth sample and the LFO's count are kept per sample.
//!
//! Measured against the originals (tests/phase_lab.rs): all five modes null to -108 dB or below on every case (the
//! ENVELOPE's sweep reproduces the original's coefficients exactly once the swh approximate exponential is folded the
//! way -ffast-math folds it, see `f_pow2`; the LFO's quantised table and cadence reproduce the original exactly).
//!
//! Parameters (the keys): `mode` (sine, fractal, envelope, fourPole, lfo), `rate` (Hz, SINE), `fractalRate` (0 to 1,
//! FRACTAL), `lfoRate` (Hz, LFO), `depth` (%), `feedback`, `spread`, `attack`, `decay` (s, ENVELOPE), `mix` (%),
//! `stereo` (degrees, LFO), `freq1`..`freq4` and `fb1`..`fb4` (FOUR POLE), `sync` (note values, LFO: free, whole, half,
//! quarter, triplet, eighth, sixteenth; a note value takes the LFO's rate from the host's tempo, as the tremolo does).
//! Each mode reads its own keys; the others do nothing. On a mono channel the stereo offset stays at 0.
//!
//! The live frame: the output's peak on each side (0 to 1, two little-endian `f32`).

use std::sync::LazyLock;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};
use crate::tremolo::Sync;

pub const ID: &str = "phaselab";

const KEYS: [&str; 18] = [
    "rate",
    "fractalRate",
    "lfoRate",
    "depth",
    "feedback",
    "spread",
    "attack",
    "decay",
    "mix",
    "stereo",
    "freq1",
    "freq2",
    "freq3",
    "freq4",
    "fb1",
    "fb2",
    "fb3",
    "fb4",
];
const RATE: usize = 0;
const FRACTAL_RATE: usize = 1;
const LFO_RATE: usize = 2;
const DEPTH: usize = 3;
const FEEDBACK: usize = 4;
const SPREAD: usize = 5;
const ATTACK: usize = 6;
const DECAY: usize = 7;
const MIX: usize = 8;
const STEREO: usize = 9;
/// The four frequencies, then the four feedbacks of the FOUR POLE mode
const FREQ: usize = 10;
const FB: usize = 14;

/// What the modes are: the keys of the mode field
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Sine,
    Fractal,
    Envelope,
    FourPole,
    Lfo,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Sine, Mode::Fractal, Mode::Envelope, Mode::FourPole, Mode::Lfo];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Sine => "sine",
            Mode::Fractal => "fractal",
            Mode::Envelope => "envelope",
            Mode::FourPole => "fourPole",
            Mode::Lfo => "lfo",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 5] = ["sine", "fractal", "envelope", "fourPole", "lfo"];
const SYNC_KEYS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.phaselab.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    // a change of mode rebuilds the unit (the voices are different algorithms): nothing to adopt
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:phaselab", 1)
            .param(ParamSpec::new("rate", 0.0, 10.0, 1.0).unit("Hz"))
            .param(ParamSpec::new("fractalRate", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("lfoRate", 0.0, 100.0, 2.0).unit("Hz"))
            .param(ParamSpec::new("depth", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("feedback", -0.999, 0.999, 0.5))
            .param(ParamSpec::new("spread", 0.0, 2.0, 1.0))
            .param(ParamSpec::new("attack", 0.0, 1.0, 0.25).unit("s"))
            .param(ParamSpec::new("decay", 0.0, 1.0, 0.25).unit("s"))
            .param(ParamSpec::new("mix", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("stereo", 0.0, 180.0, 0.0).unit("°"))
            .param(ParamSpec::new("freq1", 1.0, 20_000.0, 5000.75).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("freq2", 1.0, 20_000.0, 10_000.5).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("freq3", 1.0, 20_000.0, 15_000.2).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("freq4", 1.0, 20_000.0, 20_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("fb1", -0.999, 0.999, 0.0))
            .param(ParamSpec::new("fb2", -0.999, 0.999, 0.0))
            .param(ParamSpec::new("fb3", -0.999, 0.999, 0.0))
            .param(ParamSpec::new("fb4", -0.999, 0.999, 0.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Sine.key()))
            .field(FieldSpec::choice("sync", &SYNC_KEYS, Sync::Free.key())),
    ]
}

/// The filter table's length (the LFO's half sine, and the mask of its index)
const TABLE: usize = 2048;
const MASK: u32 = TABLE as u32 - 1;
/// The swh sources' float constants
const LN2R: f32 = 1.442_695_041;
/// The LFO's frames per table value: the sample rate times this (`f_per_lv`)
const PER_LV: f32 = 0.0002441406;
/// The sweep's step of the swh stages, per unit of spread
const SPREAD_STEP: f32 = 0.01562;
/// The tempo's glide of the rate, seconds
const RATE_GLIDE: f64 = 0.05;

/// The glide of every other control, seconds: a sweep is spread over the coefficient cadence (a stage moves every 32 or 4
/// samples), so a jump of a control within one block would step the output
const CONTROL_GLIDE: f64 = 0.02;

/// The LFO's table, as swh's `lfo_tbl` (a sine, from 0 to pi in 2048 steps, plus 1.1 and a quarter: its half
/// cycle, then the jump back)
fn lfo_table() -> &'static [f32; TABLE] {
    static TABLE_DATA: LazyLock<[f32; TABLE]> = LazyLock::new(|| {
        let mut t = [0.0f32; TABLE];
        let mut p: f32 = 0.0;
        for slot in t.iter_mut() {
            p = (f64::from(p) + std::f64::consts::PI * f64::from(0.000_488_281_2f32)) as f32;
            *slot = ((f64::from(p).sin() + f64::from(1.1f32)) * f64::from(0.25f32)) as f32;
        }
        t
    });
    &TABLE_DATA
}

/// swh's `f_pow2`: the union version of Andrew Simper's 2^x approximation, bit for bit as the swh set is built with
/// -ffast-math (its CMakeLists): the compiler folds `(x - 0.5f) + (3 << 22)` into `x + (3 << 22) - 0.5f`, the constant
/// rounding to 12582912 in float. Without the fold the coefficients differ by about 2e-6 and the envelope's sweep
/// does not null (tests/phase_lab.rs). Checked against the swh build: the attack coefficient of the reference's
/// envelope is 0x3f7fea11 with the fold, 0x3f7fea36 without.
fn f_pow2(x: f32) -> f32 {
    let tx = x + (12_582_912.0 - 0.5);
    let lx = (tx.to_bits() as i32).wrapping_sub(0x4b40_0000);
    let dx = x - lx as f32;
    let y = 1.0 + dx * (0.6960656421638072 + dx * (0.224494337302845 + dx * 0.07944023841053369));
    f32::from_bits(y.to_bits().wrapping_add((lx as u32) << 23))
}

/// swh's `f_exp`: e^x through `f_pow2`
fn f_exp(x: f32) -> f32 {
    f_pow2(x * LN2R)
}

/// The C library's `rand()` on the reference platform is Park-Miller (seed 1): the sequence the CAPS Lorenz draws its
/// start from, one draw per instance (`frandom`: the value over `RAND_MAX`, in float)
struct ParkMiller(u64);

impl ParkMiller {
    fn frandom(&mut self) -> f32 {
        self.0 = self.0 * 16_807 % 2_147_483_647;
        self.0 as f32 / 2_147_483_647.0f32
    }
}

/// One all-pass stage, `a` the coefficient, `m` its memory (the CAPS and the swh stage are the same algebra)
#[derive(Clone, Copy, Default)]
struct Ap {
    a: f32,
    m: f32,
}

impl Ap {
    /// CAPS: the coefficient from a delay in double
    fn set_d(&mut self, delay: f64) {
        self.a = ((1.0 - delay) / (1.0 + delay)) as f32;
    }

    /// swh: the coefficient from a delay in float
    fn set_f(&mut self, delay: f32) {
        self.a = (1.0 - delay) / (1.0 + delay);
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = -self.a * x + self.m;
        self.m = self.a * y + x;
        y
    }
}

/// swh's sweep of six stages: the first at `d`, each next one `SPREAD_STEP * spread` more, doubling
fn swh_sweep(ap: &mut [Ap; 6], d: f32, spread: f32) {
    ap[0].set_f(d);
    let mut ofs = spread * SPREAD_STEP;
    ap[1].set_f(d + ofs);
    ofs *= 2.0;
    ap[2].set_f(d + ofs);
    ofs *= 2.0;
    ap[3].set_f(d + ofs);
    ofs *= 2.0;
    ap[4].set_f(d + ofs);
    ofs *= 2.0;
    ap[5].set_f(d + ofs);
}

/// The chain of the six stages, in series from the first
#[inline]
fn swh_chain(ap: &mut [Ap; 6], x: f32) -> f32 {
    let mut y = x;
    for stage in ap.iter_mut() {
        y = stage.process(y);
    }
    y
}

/// The CAPS phasers' stages: the last one at the base delay, each earlier one `spread` times the one after it, and
/// the signal runs through the last first
fn caps_sweep(ap: &mut [Ap; 6], mut d: f64, spread: f64) {
    for j in (0..6).rev() {
        ap[j].set_d(d);
        d *= spread;
    }
}

#[inline]
fn caps_chain(ap: &mut [Ap; 6], x: f32) -> f32 {
    let mut y = x;
    for j in (0..6).rev() {
        y = ap[j].process(y);
    }
    y
}

/// DSP::Sine, the recursive oscillator of CAPS, in double
#[derive(Clone, Copy)]
struct SineOsc {
    z: usize,
    y: [f64; 2],
    b: f64,
}

impl SineOsc {
    fn new() -> Self {
        Self { z: 0, y: [0.0; 2], b: 0.0 }
    }

    fn set_f(&mut self, f: f64, fs: f64, phase: f64) {
        let w = f * std::f64::consts::PI / fs;
        self.b = 2.0 * w.cos();
        self.y[0] = (phase - w).sin();
        self.y[1] = (phase - w * 2.0).sin();
        self.z = 0;
    }

    fn get(&mut self) -> f64 {
        let s = self.b * self.y[self.z];
        self.z ^= 1;
        let s = s - self.y[self.z];
        self.y[self.z] = s;
        s
    }

    fn get_phase(&self) -> f64 {
        let x0 = self.y[self.z];
        let x1 = self.b * self.y[self.z] - self.y[self.z ^ 1];
        let phi = x0.clamp(-1.0, 1.0).asin();
        if x1 < x0 { std::f64::consts::PI - phi } else { phi }
    }
}

/// DSP::Lorenz, the fractal of CAPS: two buffers of state, in double; `get` gives the output in float, as the original
#[derive(Clone, Copy)]
struct Lorenz {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    i: usize,
}

impl Lorenz {
    /// `init(.001, seed 0)`: the start from one draw of `frandom`, ten thousand steps to settle
    fn init(rnd: f32) -> Self {
        let mut l = Self { x: [0.1 - f64::from(rnd) * 0.1, 0.0], y: [0.0; 2], z: [0.0; 2], h: 0.001, i: 0 };
        for _ in 0..10_000 {
            l.step();
        }
        l.h = 0.001;
        l
    }

    fn set_rate(&mut self, r: f64) {
        self.h = (r * 0.015).max(0.000_000_1);
    }

    fn step(&mut self) {
        let (i, j) = (self.i, self.i ^ 1);
        let (x, y, z) = (self.x[i], self.y[i], self.z[i]);
        self.x[j] = x + self.h * 10.0 * (y - x);
        self.y[j] = y + self.h * (x * (28.0 - z) - y);
        self.z[j] = z + self.h * (x * y - 8.0 / 3.0 * z);
        self.i = j;
    }

    fn get(&mut self) -> f32 {
        self.step();
        let y = 0.018 * (self.y[self.i] - 0.172);
        let z = 0.019 * (self.z[self.i] - 25.43);
        (0.5 * y + z) as f32
    }
}

/// Where a sample falls in the tempo, and the side's offset (cycles) for the modes that have one
#[derive(Clone, Copy)]
struct Tick {
    sync: bool,
    phase: f64,
    off: f32,
}

/// SINE: CAPS PhaserI (six stages, a sine oscillator, one new sweep every 32 samples)
#[derive(Clone, Copy)]
struct SineVoice {
    ap: [Ap; 6],
    lfo: SineOsc,
    seen: f32,
    y0: f32,
    remain: u32,
    fs: f64,
    bottom: f64,
    range: f64,
    depth: f64,
    spread: f64,
    fb: f64,
}

impl SineVoice {
    fn new(fs: f64) -> Self {
        Self {
            ap: [Ap::default(); 6],
            lfo: SineOsc::new(),
            seen: f32::NAN,
            y0: 0.0,
            remain: 0,
            fs,
            bottom: 400.0 / fs,
            range: 2200.0 / fs,
            depth: 0.0,
            spread: 1.0,
            fb: 0.0,
        }
    }

    fn prepare(&mut self, k: &Knobs<{ KEYS.len() }>) {
        let rate = k.get(RATE);
        if rate != self.seen {
            self.seen = rate;
            // CAPS keeps the oscillator at 32 samples a step: its rate is taken 32 times over
            self.lfo.set_f((f64::from(rate) * 32.0).max(0.001), self.fs, self.lfo.get_phase());
        }
        self.depth = f64::from(k.get(DEPTH) / 100.0);
        self.spread = f64::from(1.0 + k.get(SPREAD));
        self.fb = f64::from(k.get(FEEDBACK));
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        if self.remain == 0 {
            self.remain = 32;
            let d = self.bottom + self.range * (1.0 - self.lfo.get().abs());
            caps_sweep(&mut self.ap, d, self.spread);
        }
        self.remain -= 1;
        let y = (f64::from(x) + f64::from(self.y0) * self.fb) as f32;
        let y = caps_chain(&mut self.ap, y);
        self.y0 = y;
        (f64::from(x) + f64::from(y) * self.depth) as f32
    }

    fn reset(&mut self) {
        self.ap = [Ap::default(); 6];
        self.y0 = 0.0;
        self.remain = 0;
        self.seen = f32::NAN;
    }
}

/// FRACTAL: CAPS PhaserII (the same stages, swept by the Lorenz fractal)
#[derive(Clone, Copy)]
struct FractalVoice {
    ap: [Ap; 6],
    lorenz: Lorenz,
    y0: f32,
    remain: u32,
    bottom: f64,
    range: f64,
    depth: f64,
    spread: f64,
    fb: f64,
}

impl FractalVoice {
    fn new(fs: f64, rnd: &mut ParkMiller) -> Self {
        Self {
            ap: [Ap::default(); 6],
            lorenz: Lorenz::init(rnd.frandom()),
            y0: 0.0,
            remain: 0,
            bottom: 400.0 / fs,
            range: 2200.0 / fs,
            depth: 0.0,
            spread: 1.0,
            fb: 0.0,
        }
    }

    fn prepare(&mut self, k: &Knobs<{ KEYS.len() }>) {
        self.lorenz.set_rate(f64::from(k.get(FRACTAL_RATE)) * 0.08);
        self.depth = f64::from(k.get(DEPTH) / 100.0);
        self.spread = f64::from(1.0 + k.get(SPREAD));
        self.fb = f64::from(k.get(FEEDBACK));
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        if self.remain == 0 {
            self.remain = 32;
            let d = self.bottom + self.range * (0.3 * f64::from(self.lorenz.get()));
            caps_sweep(&mut self.ap, d, self.spread);
        }
        self.remain -= 1;
        let y = (f64::from(x) + f64::from(self.y0) * self.fb) as f32;
        let y = caps_chain(&mut self.ap, y);
        self.y0 = y;
        (f64::from(x) + f64::from(y) * self.depth) as f32
    }

    fn reset(&mut self) {
        self.ap = [Ap::default(); 6];
        self.y0 = 0.0;
        self.remain = 0;
    }
}

/// ENVELOPE: swh autoPhaser (the sweep follows the input's envelope, read every fourth sample)
#[derive(Clone, Copy)]
struct EnvelopeVoice {
    ap: [Ap; 6],
    ga: f32,
    gr: f32,
    env: f32,
    ym1: f32,
    n: u64,
    fs: f32,
    depth: f32,
    spread: f32,
    fb: f32,
    mix: f32,
}

impl EnvelopeVoice {
    fn new(fs: f32) -> Self {
        Self {
            ap: [Ap::default(); 6],
            ga: 0.0,
            gr: 0.0,
            env: 0.0,
            ym1: 0.0,
            n: 0,
            fs,
            depth: 0.0,
            spread: 1.0,
            fb: 0.0,
            mix: 0.5,
        }
    }

    fn prepare(&mut self, k: &Knobs<{ KEYS.len() }>) {
        let attack = k.get(ATTACK).max(0.01);
        let decay = k.get(DECAY).max(0.01);
        self.ga = f_exp(-1.0 / (attack * self.fs * 0.25));
        self.gr = f_exp(-1.0 / (decay * self.fs * 0.25));
        self.depth = (k.get(DEPTH) / 100.0) * 0.5;
        self.spread = k.get(SPREAD);
        self.fb = k.get(FEEDBACK);
        self.mix = k.get(MIX) / 100.0;
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        if self.n % 4 == 0 {
            let inp = x.abs();
            self.env = if self.env < inp { self.ga * (self.env - inp) + inp } else { self.gr * (self.env - inp) + inp };
            let d = self.env * self.depth;
            swh_sweep(&mut self.ap, d, self.spread);
        }
        self.n += 1;
        let y = swh_chain(&mut self.ap, x + self.ym1 * self.fb);
        self.ym1 = y;
        x * (1.0 - self.mix) + y * self.mix
    }

    fn reset(&mut self) {
        self.ap = [Ap::default(); 6];
    }
}

/// FOUR POLE: swh 4 x 4 pole allpass (four groups of four stages, each group fed back on its own output)
#[derive(Clone, Copy)]
struct FourPoleVoice {
    ap: [Ap; 16],
    y: [f32; 4],
    fb: [f32; 4],
    mix: f32,
}

impl FourPoleVoice {
    fn new() -> Self {
        Self { ap: [Ap::default(); 16], y: [0.0; 4], fb: [0.0; 4], mix: 0.5 }
    }

    fn prepare(&mut self, k: &Knobs<{ KEYS.len() }>, fs: f32) {
        let sr_r_2 = 1.0f32 / fs;
        for group in 0..4 {
            let d = k.get(FREQ + group) * sr_r_2;
            for stage in &mut self.ap[4 * group..4 * group + 4] {
                stage.set_f(d);
            }
            self.fb[group] = k.get(FB + group);
        }
        self.mix = k.get(MIX) / 100.0;
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let mut input = x;
        for group in 0..4 {
            let mut y = input + self.y[group] * self.fb[group];
            for stage in &mut self.ap[4 * group..4 * group + 4] {
                y = stage.process(y);
            }
            self.y[group] = y;
            input = y;
        }
        x * (1.0 - self.mix) + input * self.mix
    }

    fn reset(&mut self) {
        self.ap = [Ap::default(); 16];
    }
}

/// LFO: swh LFO Phaser (a table half sine stepped at the rate the original quantises, or at the tempo's note)
#[derive(Clone, Copy)]
struct LfoVoice {
    ap: [Ap; 6],
    ym1: f32,
    count: u32,
    pos: u32,
    /// The table steps every `modulo` samples (free)
    modulo: u32,
    depth: f32,
    spread: f32,
    fb: f32,
    mix: f32,
    /// The table index last set (tempo)
    last: u32,
}

impl LfoVoice {
    fn new() -> Self {
        Self {
            ap: [Ap::default(); 6],
            ym1: 0.0,
            count: 0,
            pos: 0,
            modulo: 1,
            depth: 0.0,
            spread: 1.0,
            fb: 0.0,
            mix: 0.5,
            last: u32::MAX,
        }
    }

    /// The original's `mod = f_round (f_per_lv / lfo_rate)`, at least 1; at a rate of 0 the table never steps
    fn prepare(&mut self, k: &Knobs<{ KEYS.len() }>, fs: f32) {
        let rate = k.get(LFO_RATE);
        let per_lv = fs * PER_LV;
        self.modulo = if rate > 0.0 {
            let m = (per_lv / rate).round_ties_even();
            if m < 1.0 { 1 } else { m.min(u32::MAX as f32) as u32 }
        } else {
            u32::MAX
        };
        self.depth = k.get(DEPTH) / 100.0;
        self.spread = k.get(SPREAD);
        self.fb = k.get(FEEDBACK);
        self.mix = k.get(MIX) / 100.0;
    }

    #[inline]
    fn step(&mut self, x: f32, t: &Tick) -> f32 {
        let table = lfo_table();
        if t.sync {
            let p = (t.phase + f64::from(t.off)).rem_euclid(1.0);
            let idx = ((p * TABLE as f64) as u32) & MASK;
            if idx != self.last {
                self.last = idx;
                let d = table[idx as usize] * self.depth;
                swh_sweep(&mut self.ap, d, self.spread);
            }
        } else {
            self.count = self.count.wrapping_add(1);
            if self.count % self.modulo == 0 {
                self.count = 0;
                self.pos = (self.pos + 1) & MASK;
                let off = ((f64::from(t.off) * TABLE as f64).round() as u32) & MASK;
                let idx = (self.pos + off) & MASK;
                let d = table[idx as usize] * self.depth;
                swh_sweep(&mut self.ap, d, self.spread);
            }
        }
        let y = swh_chain(&mut self.ap, x + self.ym1 * self.fb);
        self.ym1 = y;
        x * (1.0 - self.mix) + y * self.mix
    }

    fn reset(&mut self) {
        self.ap = [Ap::default(); 6];
    }
}

/// One channel's algorithm, one of the five
#[derive(Clone, Copy)]
enum Voice {
    Sine(SineVoice),
    Fractal(FractalVoice),
    Envelope(EnvelopeVoice),
    FourPole(FourPoleVoice),
    Lfo(LfoVoice),
}

impl Voice {
    fn new(mode: Mode, fs: f32, rnd: &mut ParkMiller) -> Self {
        match mode {
            Mode::Sine => Voice::Sine(SineVoice::new(f64::from(fs))),
            Mode::Fractal => Voice::Fractal(FractalVoice::new(f64::from(fs), rnd)),
            Mode::Envelope => Voice::Envelope(EnvelopeVoice::new(fs)),
            Mode::FourPole => Voice::FourPole(FourPoleVoice::new()),
            Mode::Lfo => Voice::Lfo(LfoVoice::new()),
        }
    }

    fn prepare(&mut self, k: &Knobs<{ KEYS.len() }>, fs: f32) {
        match self {
            Voice::Sine(v) => v.prepare(k),
            Voice::Fractal(v) => v.prepare(k),
            Voice::Envelope(v) => v.prepare(k),
            Voice::FourPole(v) => v.prepare(k, fs),
            Voice::Lfo(v) => v.prepare(k, fs),
        }
    }

    #[inline]
    fn step(&mut self, x: f32, t: &Tick) -> f32 {
        match self {
            Voice::Sine(v) => v.step(x),
            Voice::Fractal(v) => v.step(x),
            Voice::Envelope(v) => v.step(x),
            Voice::FourPole(v) => v.step(x),
            Voice::Lfo(v) => v.step(x, t),
        }
    }

    fn reset(&mut self) {
        match self {
            Voice::Sine(v) => v.reset(),
            Voice::Fractal(v) => v.reset(),
            Voice::Envelope(v) => v.reset(),
            Voice::FourPole(v) => v.reset(),
            Voice::Lfo(v) => v.reset(),
        }
    }

    /// Takes over the old voice's memories (the same mode)
    fn adopt(&mut self, old: &mut Voice) {
        match (self, old) {
            (Voice::Sine(a), Voice::Sine(b)) => std::mem::swap(a, b),
            (Voice::Fractal(a), Voice::Fractal(b)) => std::mem::swap(a, b),
            (Voice::Envelope(a), Voice::Envelope(b)) => std::mem::swap(a, b),
            (Voice::FourPole(a), Voice::FourPole(b)) => std::mem::swap(a, b),
            (Voice::Lfo(a), Voice::Lfo(b)) => std::mem::swap(a, b),
            _ => {}
        }
    }
}

struct PhaseLab {
    knobs: Knobs<{ KEYS.len() }>,
    mode: Mode,
    sync: Sync,
    /// The two channels: one algorithm each (the right one takes the stereo offset)
    voices: [Voice; 2],
    fs: f32,
    /// The offset of the right side, in cycles of the LFO (the stereo knob over 360)
    offset: f32,
    tp: Transport,
    was_locked: bool,
    /// The LFO's phase in cycles, locked to the tempo
    phase: f64,
    /// The tempo rate in Hz, glided
    hz_now: f64,
    /// Every control, glided to its knob (`CONTROL_GLIDE`)
    glided: [f32; KEYS.len()],
    peaks: [f32; 2],
}

impl PhaseLab {
    fn new(knobs: Knobs<{ KEYS.len() }>, mode: Mode, sync: Sync, fs: f32, rnd: &mut ParkMiller) -> Self {
        let voices = [Voice::new(mode, fs, rnd), Voice::new(mode, fs, rnd)];
        let glided = std::array::from_fn(|i| knobs.get(i));
        Self {
            knobs,
            glided,
            mode,
            sync,
            voices,
            fs,
            offset: 0.0,
            tp: Transport { sample_rate: fs as u32, ..Transport::default() },
            was_locked: false,
            phase: 0.0,
            hz_now: f64::NAN,
            peaks: [0.0; 2],
        }
    }

    /// The LFO's rate in Hz when a note value is chosen: the host's tempo times the note
    fn tempo_hz(&self) -> f64 {
        let per_beat = f64::from(self.sync.per_beat());
        ((self.tp.bpm.clamp(20.0, 400.0) / 60.0) * per_beat).clamp(0.05, 40.0)
    }
}

impl Effect for PhaseLab {
    const MONO_REST: &'static [(usize, f32)] = &[(STEREO, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// With a note value chosen and the transport playing, the LFO's phase is the tick's: `tick / ppq * cycles per
    /// beat`, so it lines up with the bar. A start or a jump snaps to it; a small drift is drawn in gently. Stopped, it
    /// free-runs at the note's rate
    fn transport(&mut self, t: &Transport) {
        self.tp = *t;
        let per_beat = f64::from(self.sync.per_beat());
        let locked = per_beat > 0.0 && t.playing && t.ppq > 0;
        if locked {
            let target = (t.tick / f64::from(t.ppq) * per_beat).rem_euclid(1.0);
            let error = (target - self.phase + 0.5).rem_euclid(1.0) - 0.5;
            if !self.was_locked || error.abs() > 0.1 {
                self.phase = target;
            } else if error.abs() > 0.01 {
                self.phase = (self.phase + 0.1 * error).rem_euclid(1.0);
            }
        }
        self.was_locked = locked;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let sync = self.sync != Sync::Free && self.mode == Mode::Lfo;
        let hz = self.tempo_hz();
        if !sync || !self.hz_now.is_finite() {
            self.hz_now = hz;
        }
        // every control glides to its knob, a one-pole per sample (a control that holds still is its value's bits)
        let control = (1.0 - (-1.0 / (CONTROL_GLIDE * f64::from(self.fs))).exp()) as f32;
        let glide = 1.0 - (-1.0 / (RATE_GLIDE * f64::from(self.fs))).exp();
        let mut block = [0.0f32; 2];
        for frame in frames.iter_mut() {
            for (g, i) in self.glided.iter_mut().zip(0..KEYS.len()) {
                *g += (self.knobs.get(i) - *g) * control;
            }
            let k = Knobs::from_values(self.glided);
            for voice in &mut self.voices {
                voice.prepare(&k, self.fs);
            }
            self.offset = (k.get(STEREO) / 360.0).clamp(0.0, 0.5);
            if sync {
                self.hz_now += (hz - self.hz_now) * glide;
                self.phase = (self.phase + self.hz_now / f64::from(self.fs)).rem_euclid(1.0);
            }
            for side in 0..2 {
                let t = Tick { sync, phase: self.phase, off: if side == 1 { self.offset } else { 0.0 } };
                frame[side] = self.voices[side].step(frame[side], &t);
                block[side] = block[side].max(frame[side].abs());
            }
        }
        self.knobs.settle();
        for side in 0..2 {
            self.peaks[side] = block[side].max(self.peaks[side] * 0.9);
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.reset();
        }
        self.was_locked = false;
        self.hz_now = f64::NAN;
        self.peaks = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode {
            return false;
        }
        for (new, old) in self.voices.iter_mut().zip(old.voices.iter_mut()) {
            new.adopt(old);
        }
        self.phase = old.phase;
        self.hz_now = old.hz_now;
        self.glided = old.glided;
        self.was_locked = old.was_locked;
        self.peaks = old.peaks;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.peaks);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let sync = view.choice("sync", Sync::from_key)?;
    let fs = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || {
        // the two channels draw their Lorenz starts from the sequence in order, as two instances of the original would
        let mut rnd = ParkMiller(1);
        Ok(PhaseLab::new(knobs, mode, sync, fs, &mut rnd))
    })
}
