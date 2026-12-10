//! Phase Modulated Voice: an early-80s digital FM voice in the manner of a six-operator keyboard. Six sine-family
//! operators (sine, triangle, square, sawtooth, a rectified wave and a random step), each with an envelope (attack,
//! decay, sustain, release) and a frequency ratio (its octave in semitones, from `-24` to `24`). An operator's modulation is the amount
//! of the previous operator's output that it takes as its phase; an operator whose successor takes no modulation is a
//! carrier and is heard. Polyphonic: one copy of the voice per note of the pool.
//!
//! Ported from the Computer Music Toolkit's `phasemod` (cmt `phasemod.cpp`, LADSPA label `phasemod`, unique id 1226):
//! Copyright (c) 2001 David A. Bartold; Computer Music Toolkit, Copyright (C) 2000 Richard W.E. Furse. The source is
//! under the GNU General Public Licence, version 2 or later; ported to Rust and distributed under the program's
//! GPL-2.0-or-later.
//!
//! The original's output is its sum of the carriers divided by `1 + (the operators 1 to 5 that are carriers)`, as
//! written (the last operator is always heard and not counted): the port keeps that law. The velocity is the note's
//! level (the instrument multiplies the output by it, the original multiplies each operator by it, which is the same
//! line).
//!
//! The A/B (`tests/cmt_phasemod.rs`) is against the original's code compiled from its source with the CMake flags, as
//! the analogue's (see `cmt_analogue.rs`): the envelopes' and the sawtooth's multiply-adds are mirrored with `mul_add`,
//! and the four cases agree with the original to the last bit.
//!
//! Departures from the original:
//! - each note has its own operators, starting clean (phases at 0, envelopes at 0), where the original's operators run
//!   from the instance's start even while the gate is off: a note on a clean instance from its first frame is the
//!   original's note;
//! - the random step (waveforms 5 and up) uses the voice's own generator, not the shared `rand()`: statistics only;
//! - the original's fourth wave (`rectified`) returns `|pi * phase|`, a ramp from 0 to pi, not a rectified sine: the
//!   port keeps the ramp, as the original sounds, and says so here.
//!
//! The octave is exposed in semitones (`-24..24`, `12 x` for the original's octave `x` in `-2..2`, see [`octaves`]);
//! the ratio `2^x` is the original's.
//!
//! State, version 2 (version 1 had the octaves in octaves: [`upgrade_1`]): the numeric parameters (per operator its modulation, octave, attack, decay, sustain and release,
//! see [`KINDS`]) and the fields `dco1Wave` … `dco6Wave` ([`WAVE_KEYS`]), then the instrument functions.

use lm_base::Result;
use lm_plugin::instrument::{Instrument, NoteStart, Synth, add_instrument_functions};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::{Processor, Rng};
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::stereo_out;

pub const ID: &str = "cmtphasemod";
/// Notes sounding at once (one copy of the six operators each)
pub const VOICES: usize = 12;
/// The operators
pub const OPS: usize = 6;
/// Numeric parameters per operator: modulation, octave, attack, decay, sustain, release
const PER_OP: usize = 6;

/// The waves of the operators, in the original's order (5 and up is the random step)
pub const WAVE_KEYS: [&str; 6] = ["sine", "triangle", "square", "sawtooth", "rectified", "random"];
static WAVES: std::sync::LazyLock<Box<[&'static str]>> = std::sync::LazyLock::new(|| WAVE_KEYS.as_slice().into());

/// Operator field names (`dco1` … `dco6`), as the original's DCO numbers
const OP_NAMES: [&str; OPS] = ["dco1", "dco2", "dco3", "dco4", "dco5", "dco6"];
const WAVE_FIELDS: [&str; OPS] = ["dco1Wave", "dco2Wave", "dco3Wave", "dco4Wave", "dco5Wave", "dco6Wave"];

/// The six numeric parameters of an operator, in order: its key, minimum, maximum, unit (the same for every operator;
/// the defaults are [`DEFAULTS`])
const KINDS: [(&str, f64, f64, &str); PER_OP] = [
    ("modulation", 0.0, 1.0, ""),
    ("octave", -24.0, 24.0, "st"),
    ("attack", 0.01, 8.0, "s"),
    ("decay", 0.01, 8.0, "s"),
    ("sustain", 0.0, 1.0, ""),
    ("release", 0.01, 8.0, "s"),
];

/// The musical defaults of the operators: a two-operator frequency modulation pair (operator 1 modulates operator 2,
/// at twice its pitch: an octave of 12 semitones), and partials of a bell that sound with it. Per operator, in the
/// order of [`KINDS`] (the octave in semitones)
const DEFAULTS: [[f64; PER_OP]; OPS] = [
    [0.0, 12.0, 0.01, 0.35, 0.0, 0.1],
    [0.45, 0.0, 0.01, 1.5, 0.3, 0.4],
    [0.0, 12.0, 0.01, 0.25, 0.0, 0.2],
    [0.0, 24.0, 0.01, 0.6, 0.0, 0.3],
    [0.0, 0.0, 0.01, 0.9, 0.0, 0.3],
    [0.0, -12.0, 0.01, 0.5, 0.0, 0.2],
];

pub const PARAMS: usize = OPS * PER_OP;

/// The key of parameter `i` (operator by operator): `dco<n><Kind>`
static KEYS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
    (0..PARAMS)
        .map(|i| {
            let (kind, ..) = KINDS[i % PER_OP];
            format!("{}{}", OP_NAMES[i / PER_OP], capital(kind))
        })
        .collect()
});

/// The key of parameter `i`
pub fn key(i: usize) -> &'static str {
    KEYS[i].as_str()
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The index of operator `op`'s numeric parameter `k` (see [`KINDS`])
pub const fn index(op: usize, k: usize) -> usize {
    op * PER_OP + k
}
const MOD: usize = 0;
const OCT: usize = 1;
const ATT: usize = 2;
const DEC: usize = 3;
const SUS: usize = 4;
const REL: usize = 5;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.cmtphasemod.name",
    kind: PluginKind::Instrument,
    schemas,
    ports: stereo_out,
    velocity: Velocity::Level,
    display: None,
    build,
    // (no tuning probe: the pitch is the note's, tested in tests/cmt_phasemod.rs against the original's)
    tests: TestHints { voices: VOICES, ..TestHints::new() },
};

/// Version 1 had the octaves as the original's octaves (`x`, the ratio `2^x`): they are semitones now, `12 x`
fn upgrade_1(state: Value) -> Result<Value> {
    let Some(params) = state.get(lm_state::PARAMS_KEY) else { return Ok(state) };
    let mut p = params.clone();
    for i in 0..OPS {
        let key = format!("{}Octave", OP_NAMES[i]);
        if let Some(x) = params.get(&key).and_then(Value::as_real) {
            p = p.with(&key, Value::real(x * 12.0)?);
        }
    }
    Ok(state.with(lm_state::PARAMS_KEY, p))
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:cmtphasemod", 2).upgrade(1, upgrade_1);
    for i in 0..PARAMS {
        let (_, min, max, unit) = KINDS[i % PER_OP];
        let mut p = ParamSpec::new(key(i), min, max, DEFAULTS[i / PER_OP][i % PER_OP]);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    for field in WAVE_FIELDS {
        s = s.field(FieldSpec::choice(field, &WAVES, "sine"));
    }
    vec![add_instrument_functions(s)]
}

/// One operator's envelope of the original: attack to 95 %, then decay to the sustain; released when the gate is off
#[derive(Clone, Copy, Debug, Default)]
struct Env {
    decay: bool,
    level: f32,
}

impl Env {
    fn step(&mut self, gate: bool, attack: f32, decay: f32, sustain: f32, release: f32) -> f32 {
        // (the multiply-adds the original's compiler contracts)
        if gate {
            if !self.decay {
                self.level = (1.0 - self.level).mul_add(attack, self.level);
                if self.level >= 0.95 {
                    self.decay = true;
                }
            } else {
                self.level = (sustain - self.level).mul_add(decay, self.level);
            }
        } else {
            self.level = (-self.level).mul_add(release, self.level);
        }
        self.level
    }
}

/// The original's `multiplier`: the per-frame factor of a time (the time to fall to 5 %)
fn multiplier(rate: f32, value: f32) -> f32 {
    (1.0 - 0.05f64.powf(1.0 / f64::from(rate * value))) as f32
}

/// The original's `tri`
fn tri(mut x: f32) -> f32 {
    if x > 0.75 {
        x -= 1.0;
    } else if x > 0.25 {
        x = 0.5 - x;
    }
    x * 4.0
}

/// One bit of the voice's xorshift generator
fn next_bit(state: &mut u64) -> bool {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x & 1 == 1
}

/// The original's `osc`: the wave at the phase advanced by `inc`, shifted by the phase modulation `phase_mod`
fn osc(wave: usize, inc: f32, phase_mod: f32, accum: &mut f32, noise: &mut u64) -> f32 {
    *accum += inc;
    while *accum >= 1.0 {
        *accum -= 1.0;
    }
    let mut pos = *accum + phase_mod;
    while pos < 0.0 {
        pos += 1.0;
    }
    while pos > 1.0 {
        pos -= 1.0;
    }
    match wave {
        0 => (f64::from(pos) * 2.0 * f64::from(3.141_592_7f32)).sin() as f32,
        1 => tri(pos),
        2 => {
            if pos > 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        3 => pos.mul_add(2.0, -1.0),
        // As the original: |pi * pos|
        4 => (pos * 3.141_592_7).abs(),
        _ => {
            if next_bit(noise) {
                -1.0
            } else {
                1.0
            }
        }
    }
}

/// The original's frequency of an operator: `2^octave * freq / rate`
fn inc(octave: f32, freq: f32, rate: f32) -> f32 {
    (2.0f64.powf(f64::from(octave)) * f64::from(freq) / f64::from(rate)) as f32
}

/// The original's octave (`2^x`, `x` in octaves) from the parameter, which is in semitones
fn octaves(semitones: f32) -> f32 {
    semitones / 12.0
}

/// The synth's settings from the values and the waves, precomputed (the sample rate is the synth's)
#[derive(Clone, Debug)]
pub struct Settings {
    rate: f32,
    v: [f32; PARAMS],
    waves: [usize; OPS],
    attack: [f32; OPS],
    decay: [f32; OPS],
    release: [f32; OPS],
    /// Whether an operator's output is heard (its successor takes no modulation from it)
    heard: [bool; OPS],
    /// The output's gain: `1 / (1 + the heard operators among the first five)`, as the original's
    gain: f32,
    release_ms: f32,
}

impl Settings {
    fn new(rate: f32, v: [f32; PARAMS], waves: [usize; OPS]) -> Self {
        let mut heard = [true; OPS];
        let mut count = 1.0f64;
        for (i, h) in heard.iter_mut().enumerate().take(OPS - 1) {
            *h = v[index(i + 1, MOD)] < 0.0001;
            if *h {
                count += 1.0;
            }
        }
        let mut attack = [0.0; OPS];
        let mut decay = [0.0; OPS];
        let mut release = [0.0; OPS];
        let mut longest = 0.0f32;
        for o in 0..OPS {
            attack[o] = multiplier(rate, v[index(o, ATT)]);
            decay[o] = multiplier(rate, v[index(o, DEC)]);
            release[o] = multiplier(rate, v[index(o, REL)]);
            longest = longest.max(v[index(o, REL)]);
        }
        Self {
            rate,
            v,
            waves,
            attack,
            decay,
            release,
            heard,
            gain: (1.0 / count) as f32,
            // Until the level falls to -80 dB after a release (the sustains reach 1)
            release_ms: 4.0 * longest * 1000.0 + 10.0,
        }
    }
}

/// The synth: its settings, rebuilt when a parameter moves (the voices read them as they render)
#[derive(Clone, Debug)]
pub struct PhaseMod {
    s: Settings,
}

/// One note: the operators' envelopes and phases
#[derive(Clone, Debug)]
pub struct Voice {
    gate: bool,
    env: [Env; OPS],
    accum: [f32; OPS],
    noise: u64,
}

impl Voice {
    fn new() -> Self {
        Self { gate: false, env: [Env::default(); OPS], accum: [0.0; OPS], noise: 1 }
    }
}

impl Synth for PhaseMod {
    const OWN_ENVELOPES: bool = true;
    type Voice = Voice;
    const PARAMS: usize = PARAMS;
    const RELEASE_FADE: bool = false;

    fn voice(&self) -> Voice {
        Voice::new()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if index < PARAMS {
            let mut v = self.s.v;
            v[index] = value;
            self.s = Settings::new(self.s.rate, v, self.s.waves);
        }
    }

    fn start(&self, voice: &mut Voice, _: &NoteStart, rng: &mut Rng) {
        *voice = Voice::new();
        voice.gate = true;
        voice.noise = rng.next_u64() | 1;
    }

    fn render(&self, voice: &mut Voice, freq: f32, left: &mut [f32], right: &mut [f32]) {
        let s = &self.s;
        let mut incs = [0.0f32; OPS];
        for (o, x) in incs.iter_mut().enumerate() {
            *x = inc(octaves(s.v[index(o, OCT)]), freq, s.rate);
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut sample = 0.0f32;
            let mut prev = 1.0f32;
            for o in 0..OPS {
                let e = voice.env[o].step(voice.gate, s.attack[o], s.decay[o], s.v[index(o, SUS)], s.release[o]);
                let w = osc(s.waves[o], incs[o], prev * s.v[index(o, MOD)], &mut voice.accum[o], &mut voice.noise);
                prev = e * w;
                if s.heard[o] {
                    sample += prev;
                }
            }
            let out = sample * s.gain;
            *l = out;
            *r = out;
        }
    }

    fn finished(&self, voice: &Voice) -> bool {
        !voice.gate && voice.env.iter().all(|e| e.level.abs() < 1e-5)
    }

    fn release(&self, voice: &mut Voice) {
        voice.gate = false;
    }

    fn release_ms(&self) -> f32 {
        self.s.release_ms
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let mut values = [0.0f32; PARAMS];
    for (i, v) in values.iter_mut().enumerate() {
        *v = s.param_f32(key(i))?;
    }
    let mut waves = [0usize; OPS];
    for (w, field) in waves.iter_mut().zip(WAVE_FIELDS) {
        *w = s.choice(field, |key| WAVE_KEYS.iter().position(|k| *k == key))?;
    }
    let synth = PhaseMod { s: Settings::new(cx.spec.sample_rate as f32, values, waves) };
    let params = &DESCRIPTOR.schema().params;
    Ok(Box::new(Instrument::new(synth, &s, params, &cx.spec, cx.resources, VOICES)?))
}
