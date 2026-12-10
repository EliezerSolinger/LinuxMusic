//! Organ: an additive organ voice of the Computer Music Toolkit (the LADSPA label `organ`, the source
//! `legado/plugins/LadspaEffect/cmt/cmt/src/organ.cpp`), ported to Rust as a native instrument. The toolkit's
//! plugin is monophonic per instance: this instrument runs one copy of its voice per note (`VOICES` of them), each
//! with its own envelopes and harmonic phases, as one LADSPA instance per note would.
//!
//! The voice sounds six harmonics of the note (the 16', 8', 5 1/3', 4', 2 2/3' and 2' positions of a pipe organ) from
//! three tables: a sine (`sin(2 pi i / n) / 6`), a triangle and a pulse, the last two chosen by the `flute` and
//! `reed` switches; `brass` moves the harmonics to the brass series (the 2nd, 4th, 8th and 16th of the note, with
//! the reed and the flute tables). The low three harmonics share one envelope and the high three another, each
//! with attack, decay, sustain and release. The phases are read from the tables with a 1/16384 of a cycle
//! resolution, the frequency quantised as the original does.
//!
//! Parameters: `sixteen`, `eight`, `fiveThird`, `four`, `twoThird`, `two` (the six harmonics, 0–1, the defaults sound
//! a principal with its octave and fourth), `brass`, `flute`, `reed` (switches, 0 or 1, off), the low envelope
//! `attackLo`, `decayLo`, `sustainLo`, `releaseLo` (the times in seconds, 0.01–1 s, the level 0–1: the time it takes
//! to move 95 % of the way; decay toward the sustain level; the time to fall 95 % after the note ends) and the high
//! one `attackHi`, `decayHi`, `sustainHi`, `releaseHi`. The velocity is the note's level (the instrument's).
//!
//! The port keeps the original's arithmetic: the tables and the envelope levels are double where the source is,
//! the sums and products single, the order of every operation as written (see the A/B tests in `tests/cmtorgan.rs`).
//! Departures: the note is played as one copy of the voice per note (the original is one instance, as the host makes
//! it); a released note is ended by the instrument once its envelopes are 120 dB under their level (the original
//! decays on for ever, below the audible), and the velocity is applied by the instrument, not by the voice (the same
//! product, with the velocity as 1 in the voice). The original's port names are swapped against its code (port 5 is
//! named "Reed" and reads the flute switch; port 6 is named "Flute" and drives the reed table): the switches here are
//! named for what they do. Copyright (see the source): Organ, Copyright (c) 1999, 2000 David A. Bartold; the Computer
//! Music Toolkit, Copyright (C) 2000 Richard W.E. Furse. Licensed under the GNU General Public License, version 2 or
//! later (as the source); ported to Rust and distributed under the program's GPL-2.0-or-later.

use std::sync::LazyLock;

use lm_base::Result;
use lm_plugin::instrument::{Instrument, NoteStart, Synth, add_instrument_functions};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, TuningProbe, Velocity};
use lm_render::{Processor, Rng};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::stereo_out;

pub const ID: &str = "cmtorgan";
/// Voices sounding at once (one copy of the toolkit's voice each)
pub const VOICES: usize = 32;

/// The table size of the original (its `RESOLUTION`)
pub const RESOLUTION: usize = 16384;
/// The original's pi, as written (not `std::f64::consts::PI`)
const PI: f64 = 3.14159265358979;

/// The parameters, in the order of the state (and of [`CmtOrgan::set_param`])
pub const KEYS: [&str; PARAMS] = [
    "sixteen",
    "eight",
    "fiveThird",
    "four",
    "twoThird",
    "two",
    "brass",
    "flute",
    "reed",
    "attackLo",
    "decayLo",
    "sustainLo",
    "releaseLo",
    "attackHi",
    "decayHi",
    "sustainHi",
    "releaseHi",
];
pub const PARAMS: usize = 17;
/// The defaults: a principal (8') with a flute-like fourth and octave, a sub-octave, and the envelopes that sound at
/// once (a 20 ms attack, a half second to the sustain, a release of 0.15 s)
const DEFAULTS: [f64; PARAMS] =
    [0.2, 1.0, 0.0, 0.6, 0.0, 0.35, 0.0, 0.0, 0.0, 0.02, 0.5, 0.9, 0.15, 0.02, 0.5, 0.8, 0.15];
/// The harmonics' keys (the six first parameters)
const HARMONICS: usize = 6;

/// The tables of the original: its sine, triangle and pulse, each `RESOLUTION` long, made once
#[derive(Debug)]
pub struct Tables {
    pub sine: Box<[f32]>,
    pub triangle: Box<[f32]>,
    pub pulse: Box<[f32]>,
}

pub static TABLES: LazyLock<Tables> = LazyLock::new(Tables::new);

impl Tables {
    fn new() -> Self {
        let size = RESOLUTION;
        let half = size / 2;
        let slope = size / 10;

        let sine: Box<[f32]> =
            (0..size).map(|i| ((((i as f64) * 2.0 * PI) / (size as f64)).sin() / 6.0) as f32).collect();

        let triangle: Box<[f32]> = (0..size)
            .map(|i| {
                if i < half {
                    ((4.0 / size as f64 * i as f64 - 1.0) / 6.0) as f32
                } else {
                    ((4.0 / size as f64 * (size - i) as f64 - 1.0) / 6.0) as f32
                }
            })
            .collect();

        let mut pulse = vec![0.0f32; size];
        let mut i = 0;
        while i < slope {
            pulse[i] = ((-(i as f64)) / slope as f64 / 6.0) as f32;
            i += 1;
        }
        while i < half - slope {
            pulse[i] = (-1.0 / 6.0) as f32;
            i += 1;
        }
        while i < half + slope {
            pulse[i] = (((i as f64) - half as f64) / slope as f64 / 6.0) as f32;
            i += 1;
        }
        while i < size - slope {
            pulse[i] = (1.0 / 6.0) as f32;
            i += 1;
        }
        while i < size {
            pulse[i] = (((size as f64) - i as f64) / slope as f64 / 6.0) as f32;
            i += 1;
        }

        Tables { sine, triangle, pulse: pulse.into_boxed_slice() }
    }
}

/// The original's `multiplier`: the fraction of the way an envelope moves each sample, for a time in seconds (it
/// reaches 95 % of the way in `seconds`, falls to 5 % of its level in `seconds`)
pub fn multiplier(rate: f32, seconds: f32) -> f32 {
    (1.0 - 0.05f64.powf(1.0 / f64::from(rate * seconds))) as f32
}

/// An envelope's rates and levels, as the port gives them: attack, decay and release are the multipliers of the
/// times, the sustain is the level
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

/// The shape of an envelope from its four ports (times in seconds, the sustain a level)
pub fn shape(rate: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> Shape {
    Shape {
        attack: multiplier(rate, attack),
        decay: multiplier(rate, decay),
        sustain,
        release: multiplier(rate, release),
    }
}

/// One of the original's envelopes: the level (double, as in the source) and whether the attack has reached its
/// peak (`envelope_decay`)
#[derive(Clone, Copy, Debug, Default)]
pub struct Env {
    decay: bool,
    level: f64,
}

impl Env {
    /// The original's `envelope`: one sample, the level after it
    #[inline]
    pub fn step(&mut self, gate: bool, s: Shape) -> f32 {
        if gate {
            if !self.decay {
                self.level += (1.0 - self.level) * f64::from(s.attack);
                if self.level >= f64::from(0.95f32) {
                    self.decay = true;
                }
            } else {
                self.level += (f64::from(s.sustain) - self.level) * f64::from(s.decay);
            }
        } else {
            self.level += -self.level * f64::from(s.release);
        }
        self.level as f32
    }
}

/// What one copy of the original keeps between runs: its two envelopes and the six harmonic phases
#[derive(Clone, Copy, Debug, Default)]
pub struct OrganState {
    pub env: [Env; 2],
    pub acc: [u64; HARMONICS],
}

/// The ports of one run (the controls are read once per run, as the original reads them)
#[derive(Clone, Copy, Debug)]
pub struct Controls {
    /// Port 1: the note is on while above 0
    pub gate: f32,
    /// Port 3: the frequency, Hz
    pub freq: f32,
    /// Port 2: the output's level (the instrument applies the note's velocity: 1 here)
    pub velocity: f32,
    /// Port 4: the brass series
    pub brass: f32,
    /// Port 5: the flute table on the upper harmonics
    pub flute: f32,
    /// Port 6: the reed (pulse) table
    pub reed: f32,
    /// Ports 7 to 12: the 16', 8', 5 1/3', 4', 2 2/3' and 2' levels
    pub harm: [f32; HARMONICS],
    /// The low and the high envelope
    pub env: [Shape; 2],
}

/// One run of the original over `out` (mono): the same arithmetic, in the same order, as `Organ::run`
pub fn run(state: &mut OrganState, c: &Controls, rate: f32, out: &mut [f32]) {
    let t: &Tables = &TABLES;
    let gate = c.gate > 0.0;
    if !gate {
        state.env[0].decay = false;
        state.env[1].decay = false;
    }

    let sine: &[f32] = &t.sine;
    let reed: &[f32] = if c.reed > 0.0 { &t.pulse } else { sine };
    let flute: &[f32] = if c.flute > 0.0 { &t.triangle } else { sine };

    // (the frequency in table steps: 1/RESOLUTION of a cycle, times 256 per sample)
    let freq_256 = (f64::from(c.freq) * RESOLUTION as f64 / f64::from(rate) * 256.0) as i32 as u64;
    let f = freq_256;
    let (tables, freqs): ([&[f32]; HARMONICS], [u64; HARMONICS]) = if c.brass > 0.0 {
        let f2 = f * 2;
        let f3 = f2 * 2;
        let f4 = f3 * 2;
        let f5 = f4 * 2;
        ([sine, sine, reed, sine, flute, flute], [f / 2, f, f2, f3, f4, f5])
    } else {
        let f2 = f * 3 / 2;
        let f3 = f * 2;
        let f4 = f * 3;
        let f5 = f3 * 2;
        ([sine, sine, sine, reed, sine, flute], [f / 2, f, f2, f3, f4, f5])
    };

    let [h0, h1, h2, h3, h4, h5] = c.harm;
    let velocity = c.velocity;
    for o in out.iter_mut() {
        let a0 = table_pos(tables[0], freqs[0], &mut state.acc[0]) * h0;
        let a1 = table_pos(tables[1], freqs[1], &mut state.acc[1]) * h1;
        let a2 = table_pos(tables[2], freqs[2], &mut state.acc[2]) * h2;
        let e0 = state.env[0].step(gate, c.env[0]);
        let b0 = table_pos(tables[3], freqs[3], &mut state.acc[3]) * h3;
        let b1 = table_pos(tables[4], freqs[4], &mut state.acc[4]) * h4;
        let b2 = table_pos(tables[5], freqs[5], &mut state.acc[5]) * h5;
        let e1 = state.env[1].step(gate, c.env[1]);
        *o = ((a0 + a1 + a2) * e0 + (b0 + b1 + b2) * e1) * velocity;
    }
}

/// The original's `table_pos`: advances the phase by `freq_256` and reads the table at it
#[inline]
fn table_pos(table: &[f32], freq_256: u64, accum: &mut u64) -> f32 {
    const WRAP: u64 = RESOLUTION as u64 * 256;
    *accum += freq_256;
    while *accum >= WRAP {
        *accum -= WRAP;
    }
    table[(*accum >> 8) as usize]
}

/// A released note is ended once its level is 120 dB under: the time for a fall to 1e-6 is this many release times
/// (the level falls to 0.05 of itself in one release time: ln(1e-6) / ln(0.05), 4.6117)
const RELEASE_TO_SILENCE: f64 = 4.6117;

/// One note's voice: the original's state, and whether its gate is on
#[derive(Clone, Copy, Debug, Default)]
pub struct Voice {
    state: OrganState,
    gate: bool,
}

#[derive(Clone, Debug)]
pub struct CmtOrgan {
    rate: f32,
    knobs: [f32; PARAMS],
    shapes: [Shape; 2],
}

fn shapes_of(rate: f32, k: &[f32; PARAMS]) -> [Shape; 2] {
    [shape(rate, k[9], k[10], k[11], k[12]), shape(rate, k[13], k[14], k[15], k[16])]
}

impl CmtOrgan {
    pub fn new(rate: f32, knobs: [f32; PARAMS]) -> Self {
        let shapes = shapes_of(rate, &knobs);
        Self { rate, knobs, shapes }
    }

    /// The ports of a run for a note of `freq` Hz, its gate on or off
    pub fn controls(&self, gate: bool, freq: f32) -> Controls {
        let k = &self.knobs;
        Controls {
            gate: if gate { 1.0 } else { 0.0 },
            freq,
            velocity: 1.0,
            brass: k[6],
            flute: k[7],
            reed: k[8],
            harm: [k[0], k[1], k[2], k[3], k[4], k[5]],
            env: self.shapes,
        }
    }
}

impl Synth for CmtOrgan {
    const OWN_ENVELOPES: bool = true;
    const RELEASE_FADE: bool = false;
    type Voice = Voice;
    const PARAMS: usize = PARAMS;

    fn voice(&self) -> Voice {
        Voice::default()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(k) = self.knobs.get_mut(index) {
            *k = value;
            self.shapes = shapes_of(self.rate, &self.knobs);
        }
    }

    fn start(&self, voice: &mut Voice, _note: &NoteStart, _rng: &mut Rng) {
        // The original's `activate`, for the note's copy
        *voice = Voice { state: OrganState::default(), gate: true };
    }

    fn release(&self, voice: &mut Voice) {
        voice.gate = false;
    }

    fn render(&self, voice: &mut Voice, freq: f32, left: &mut [f32], right: &mut [f32]) {
        let c = self.controls(voice.gate, freq);
        run(&mut voice.state, &c, self.rate, left);
        right.copy_from_slice(left);
    }

    fn release_ms(&self) -> f32 {
        // The voice is kept until its longer release has taken its levels 120 dB down
        let longest = self.knobs[12].max(self.knobs[16]);
        (f64::from(longest) * RELEASE_TO_SILENCE * 1000.0) as f32
    }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:cmtorgan", 1);
    for (i, key) in KEYS.iter().enumerate() {
        let d = DEFAULTS[i];
        let spec = match i {
            0..HARMONICS => ParamSpec::new(key, 0.0, 1.0, d),
            6..=8 => ParamSpec::new(key, 0.0, 1.0, d).scale(Scale::Stepped),
            // the attacks, decays and releases: 0.01 to 1 s; the sustains: 0 to 1
            9 | 10 | 13 | 14 | 12 | 16 => ParamSpec::new(key, 0.01, 1.0, d).scale(Scale::Log).unit("s"),
            _ => ParamSpec::new(key, 0.0, 1.0, d),
        };
        s = s.param(spec);
    }
    vec![add_instrument_functions(s)]
}

/// The defaults with the 16' at 0: the tuning probe's period is the note's (the harmonics left are whole multiples of
/// it: the 8', the 4', the 2 2/3' and the 2')
pub fn probe_state() -> Value {
    let real = |v: f64| Value::real(v).unwrap_or(Value::NULL);
    Value::empty_object().with(lm_state::PARAMS_KEY, Value::empty_object().with(KEYS[0], real(0.0)))
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.cmtorgan.name",
    kind: PluginKind::Instrument,
    schemas,
    ports: stereo_out,
    velocity: Velocity::Level,
    display: None,
    build,
    tests: TestHints {
        tuning: Some(TuningProbe { state: probe_state, key: 69, hz: 440.0 }),
        voices: VOICES,
        ..TestHints::new()
    },
};

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    // The tables are made here, never on the audio thread
    LazyLock::force(&TABLES);
    let mut knobs = [0.0f32; PARAMS];
    for (k, key) in knobs.iter_mut().zip(KEYS) {
        *k = s.param_f32(key)?;
    }
    let synth = CmtOrgan::new(cx.spec.sample_rate as f32, knobs);
    let params = &DESCRIPTOR.schema().params;
    Ok(Box::new(Instrument::new(synth, &s, params, &cx.spec, cx.resources, VOICES)?))
}
