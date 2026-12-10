//! Analogue Voice: a late-70s mono analogue voice, two oscillators (sine, triangle, square, sawtooth, a rectified sine
//! and a random step), each with its own envelope, an LFO (with a fade-in) that moves the pitch, the pulse width and
//! the filter, and a two-pole resonant low-pass with its own envelope. Polyphonic: one copy of the voice per note of the
//! pool; the instrument functions give the mono and legato modes.
//!
//! Ported from the Computer Music Toolkit's `analogue` (cmt `analogue.cpp`, LADSPA label `analogue`, unique id 1221):
//! Copyright (c) 2000 David A. Bartold; Computer Music Toolkit, Copyright (C) 2000 Richard W.E. Furse. The source is
//! under the GNU General Public Licence, version 2 or later; ported to Rust and distributed under the program's
//! GPL-2.0-or-later.
//!
//! The ported parameters keep the original's laws, with the octaves in semitones: the oscillator's octave is a ratio
//! `2^x` on the note's frequency with `x` the original's octave (`0.001..1`, a fraction of an octave up to one octave),
//! exposed as `12 x` semitones (`0.012..12`, see [`octaves`]); the envelope times are the original's multipliers of
//! `1 - 0.05^(1/(rate * time))` (the time to fall to 5 %), the sustains are linear levels up to 8, the LFO's fade-in is
//! a time in seconds, the filter's envelope modulation is the original's `0..20` factor on the note's frequency.
//!
//! The A/B (`tests/cmt_analogue.rs`) is against the original's code compiled from its source with the CMake flags
//! (`-O3 -fno-strict-aliasing` on arm64): that build is bit-identical to the shipped `cmt.so`, and its multiply-adds are
//! contracted (`-ffp-contract`, the default), which the port mirrors with `mul_add` at the same expressions (the
//! envelopes, the sine's and the sawtooth's polynomials, the filter's and the oscillators' sums). With them, the four
//! cases agree with the original to the last bit at the defaults and to better than -120 dB elsewhere.
//!
//! Departures from the original:
//! - the original's voice is one shared voice whose oscillators and LFO run from the instance's start, even while the
//!   gate is off. Here each note has its own state, which starts clean (phases at 0, the filter's history cleared, the
//!   LFO and its fade-in from 0). A note on a clean instance from its first frame is the original's note;
//! - the random step (waveforms 5 and up) uses the voice's own generator (the original calls `rand()`, shared by
//!   every instance): it is not sample-matched, only its statistics are;
//! - the coefficients of the filter are recomputed every 16 frames of the note (as the original, every 16 frames of
//!   its run), from the note's own frame count;
//! - the note's velocity is the synth's: it scales the output and the filter's envelope, as the original's
//!   `Velocity` port does, and the velocity's timbre is kept (`Velocity::Timbre`).
//!
//! State, version 2 (version 1 had the octaves in octaves: [`upgrade_1`]): the numeric parameters (ranges and defaults in [`KNOBS`]) and the fields `dco1Wave` and
//! `dco2Wave` ([`WAVE_KEYS`]), then the instrument functions. The note lets itself go after its release: its envelopes
//! end the voice, the instrument keeps it for the release (see [`Synth::release_ms`]).

use lm_base::Result;
use lm_plugin::instrument::{Instrument, NoteStart, Synth, add_instrument_functions};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::{Processor, Rng};
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::stereo_out;

pub const ID: &str = "cmtanalogue";
/// Notes sounding at once (one copy of the voice each)
pub const VOICES: usize = 16;

/// The waves of the two oscillators, in the original's order (its waveform number, 5 and up is the random step)
pub const WAVE_KEYS: [&str; 6] = ["sine", "triangle", "square", "sawtooth", "rectified", "random"];
static WAVES: std::sync::LazyLock<Box<[&'static str]>> = std::sync::LazyLock::new(|| WAVE_KEYS.as_slice().into());

/// A numeric parameter: key, minimum, maximum, default, unit
pub type Knob = (&'static str, f64, f64, f64, &'static str);

/// The numeric parameters in index order (the original's ports, its ranges as its hints give them)
pub const KNOBS: [Knob; 23] = [
    ("dco1Octave", 0.012, 12.0, 0.012, "st"),
    ("dco1Fm", -2.0, 2.0, 0.0, ""),
    ("dco1Pwm", -0.1, 5.1, 0.0, ""),
    ("dco1Attack", 0.0, 1.0, 0.0, ""),
    ("dco1Decay", 0.0, 1.0, 0.0, ""),
    ("dco1Sustain", 0.01, 8.0, 0.8, ""),
    ("dco1Release", 0.01, 8.0, 0.3, "s"),
    ("dco2Octave", 0.0, 12.0, 0.12, "st"),
    ("dco2Fm", -2.0, 2.0, 0.0, ""),
    ("dco2Pwm", -0.1, 5.1, 0.0, ""),
    ("dco2Attack", 0.0, 1.0, 0.0, ""),
    ("dco2Decay", 0.0, 1.0, 0.0, ""),
    ("dco2Sustain", 0.01, 8.0, 0.8, ""),
    ("dco2Release", 0.01, 8.0, 0.3, "s"),
    ("lfoFreq", 0.0, 1.0, 0.0, "Hz"),
    ("lfoFadeIn", 0.01, 8.0, 0.01, "s"),
    ("filtEnvMod", 0.0, 20.0, 0.5, ""),
    ("filtLfoMod", 0.01, 8.0, 0.01, ""),
    ("filtRes", 0.0, 1.0, 0.3, ""),
    ("filtAttack", 0.0, 1.0, 0.0, ""),
    ("filtDecay", 0.0, 1.0, 0.2, ""),
    ("filtSustain", 0.01, 8.0, 0.2, ""),
    ("filtRelease", 0.01, 8.0, 0.3, "s"),
];
pub const PARAMS: usize = KNOBS.len();

const DCO1_OCT: usize = 0;
const DCO1_FM: usize = 1;
const DCO1_PWM: usize = 2;
const DCO1_ATT: usize = 3;
const DCO1_DEC: usize = 4;
const DCO1_SUS: usize = 5;
const DCO1_REL: usize = 6;
const DCO2_OCT: usize = 7;
const DCO2_FM: usize = 8;
const DCO2_PWM: usize = 9;
const DCO2_ATT: usize = 10;
const DCO2_DEC: usize = 11;
const DCO2_SUS: usize = 12;
const DCO2_REL: usize = 13;
const LFO_FREQ: usize = 14;
const LFO_FADEIN: usize = 15;
const FILT_ENV: usize = 16;
const FILT_LFO: usize = 17;
const FILT_RES: usize = 18;
const FILT_ATT: usize = 19;
const FILT_DEC: usize = 20;
const FILT_SUS: usize = 21;
const FILT_REL: usize = 22;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.cmtanalogue.name",
    kind: PluginKind::Instrument,
    schemas,
    ports: stereo_out,
    velocity: Velocity::Timbre,
    display: None,
    build,
    // (no tuning probe: the pitch is the note's, tested in tests/cmt_analogue.rs against the original's)
    tests: TestHints { voices: VOICES, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:cmtanalogue", 2).upgrade(1, upgrade_1);
    for (key, min, max, def, unit) in KNOBS {
        let mut p = ParamSpec::new(key, min, max, def);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    s = s
        .field(FieldSpec::choice("dco1Wave", &WAVES, "sawtooth"))
        .field(FieldSpec::choice("dco2Wave", &WAVES, "square"));
    vec![add_instrument_functions(s)]
}

/// Version 1 had the octaves as the original's octaves (`x`, the ratio `2^x`): they are semitones now, `12 x`
fn upgrade_1(state: Value) -> Result<Value> {
    let Some(params) = state.get(lm_state::PARAMS_KEY) else { return Ok(state) };
    let mut p = params.clone();
    for key in ["dco1Octave", "dco2Octave"] {
        if let Some(x) = params.get(key).and_then(Value::as_real) {
            p = p.with(key, Value::real(x * 12.0)?);
        }
    }
    Ok(state.with(lm_state::PARAMS_KEY, p))
}

/// The values of the numeric parameters at their defaults
pub fn default_values() -> [f32; PARAMS] {
    core::array::from_fn(|i| KNOBS[i].3 as f32)
}

/// The original's `multiplier`: the per-frame factor of a time (the time to fall to 5 %)
fn multiplier(rate: f32, value: f32) -> f32 {
    (1.0 - 0.05f64.powf(1.0 / f64::from(rate * value))) as f32
}

/// The original's `fast_sin`: a third-order approximation of a sine, for `x` in one period
fn fast_sin(mut x: f32) -> f32 {
    const PI: f32 = 3.141_592_7;
    if x > PI {
        x = if x < PI * 1.5 { PI - x } else { x - 2.0 * PI };
    } else if x > PI * 0.5 {
        x = PI - x;
    }
    x * (x * x).mul_add(-0.175, 1.05)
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

/// The original's `osc`: the wave at the phase `accum` (advanced by `inc`), with the pulse width `width`
fn osc(wave: usize, inc: f32, width: f32, accum: &mut f32, noise: &mut u64) -> f32 {
    const PI: f32 = 3.141_592_7;
    *accum += inc;
    while *accum >= 1.0 {
        *accum -= 1.0;
    }
    let a = *accum;
    match wave {
        // Sine
        0 => {
            if a < width {
                fast_sin(a / width * PI)
            } else {
                let q = (a - width) / (1.0 - width);
                fast_sin(q.mul_add(PI, PI))
            }
        }
        // Triangle
        1 => {
            if a < width {
                tri((a / width) * 0.5)
            } else {
                tri(0.5 + (a - width) * 0.5 / (1.0 - width))
            }
        }
        // Square
        2 => {
            if a > width {
                1.0
            } else {
                -1.0
            }
        }
        // Sawtooth
        3 => {
            if a < width {
                (a / width).mul_add(2.0, -1.0)
            } else {
                ((a - width) / (1.0 - width)).mul_add(2.0, -1.0)
            }
        }
        // Full-wave rectified sine
        4 => {
            if a < width {
                fast_sin(a / width * PI)
            } else {
                fast_sin((a - width) / (1.0 - width) * PI)
            }
        }
        // Random step (the voice's own generator)
        _ => {
            if next_bit(noise) {
                -1.0
            } else {
                1.0
            }
        }
    }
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

/// The original's frequency of an oscillator: `2^octave * freq / rate`
fn inc(octave: f32, freq: f32, rate: f32) -> f32 {
    (2.0f64.powf(f64::from(octave)) * f64::from(freq) / f64::from(rate)) as f32
}

/// The original's octave (a fraction of an octave, `2^x`) from the parameter, which is in semitones
fn octaves(semitones: f32) -> f32 {
    semitones / 12.0
}

/// One envelope of the original: attack to 95 %, then decay to the sustain, or release when the gate is off
#[derive(Clone, Copy, Debug, Default)]
pub struct Env {
    decay: bool,
    pub level: f32,
}

impl Env {
    fn step(&mut self, gate: bool, attack: f32, decay: f32, sustain: f32, release: f32) -> f32 {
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

/// The synth's settings from the values and the waves, precomputed (the sample rate is the synth's)
#[derive(Clone, Debug)]
pub struct Settings {
    rate: f32,
    v: [f32; PARAMS],
    waves: [usize; 2],
    attack: [f32; 3],
    decay: [f32; 3],
    release: [f32; 3],
    lfo_inc: f32,
    lfo_fadein: f32,
    dco_pwm: [f32; 2],
    filt_lfo_mod: f32,
    res: f32,
    release_ms: f32,
}

impl Settings {
    fn new(rate: f32, v: [f32; PARAMS], waves: [usize; 2]) -> Self {
        let mult = |x: f32| multiplier(rate, x);
        let res = ((-1.20 + 3.455 * f64::from(v[FILT_RES])).exp()) as f32;
        let longest = v[DCO1_REL].max(v[DCO2_REL]).max(v[FILT_REL]);
        Self {
            rate,
            v,
            waves,
            attack: [mult(v[DCO1_ATT]), mult(v[DCO2_ATT]), mult(v[FILT_ATT])],
            decay: [mult(v[DCO1_DEC]), mult(v[DCO2_DEC]), mult(v[FILT_DEC])],
            release: [mult(v[DCO1_REL]), mult(v[DCO2_REL]), mult(v[FILT_REL])],
            lfo_inc: 2.0 * 3.141_592_7 * v[LFO_FREQ] / rate,
            lfo_fadein: (1.0 / f64::from(v[LFO_FADEIN] * rate)) as f32,
            dco_pwm: [v[DCO1_PWM] * 0.225, v[DCO2_PWM] * 0.225],
            filt_lfo_mod: v[FILT_LFO] * 0.45,
            res,
            // Until the level falls to -80 dB after a release (the sustains reach 8)
            release_ms: 4.0 * longest * 1000.0 + 10.0,
        }
    }
}

/// The synth: its settings, rebuilt when a parameter moves (the voices read them as they render)
#[derive(Clone, Debug)]
pub struct Analogue {
    s: Settings,
}

impl Analogue {
    fn new(rate: f32, v: [f32; PARAMS], waves: [usize; 2]) -> Self {
        Self { s: Settings::new(rate, v, waves) }
    }
}

/// One note: the envelopes, the oscillators' phases, the filter's history and the LFO
#[derive(Clone, Debug)]
pub struct Voice {
    gate: bool,
    velocity: f32,
    dco: [Env; 2],
    filt: Env,
    accum: [f32; 2],
    d1: f32,
    d2: f32,
    lfo_accum: f32,
    lfo_vol: f32,
    a: f32,
    b: f32,
    c: f32,
    frame: u64,
    noise: u64,
}

impl Voice {
    fn new() -> Self {
        Self {
            gate: false,
            velocity: 0.0,
            dco: [Env::default(); 2],
            filt: Env::default(),
            accum: [0.0; 2],
            d1: 0.0,
            d2: 0.0,
            lfo_accum: 0.0,
            lfo_vol: 0.0,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            frame: 0,
            noise: 1,
        }
    }

    /// The original's `calc_a_b_c` for the cutoff at `freq` (its filter's frequency, Hz)
    fn coefficients(&mut self, s: &Settings, freq: f32, lfo: f32) {
        let cutoff = (f64::from(freq * 0.25)
            + f64::from(self.filt.level * s.v[FILT_ENV] * self.velocity)
                * (1.5 + f64::from(s.filt_lfo_mod * lfo))
                * f64::from(freq)
                * 10.0) as f32;
        let top = cutoff * (3.141_592_7f32 / s.rate);
        let k = (-(top) / s.res).exp();
        let a = (2.0 * f64::from(2.0 * top).cos() * f64::from(k)) as f32;
        let b = -(k * k);
        self.a = a;
        self.b = b;
        self.c = ((1.0 - f64::from(a) - f64::from(b)) * 0.2) as f32;
    }
}

impl Synth for Analogue {
    const OWN_ENVELOPES: bool = true;
    const VELOCITY_IS_LEVEL: bool = false;
    type Voice = Voice;
    const PARAMS: usize = PARAMS;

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

    fn start(&self, voice: &mut Voice, note: &NoteStart, rng: &mut Rng) {
        *voice = Voice::new();
        voice.gate = true;
        voice.velocity = note.velocity;
        voice.noise = rng.next_u64() | 1;
    }

    fn render(&self, voice: &mut Voice, freq: f32, left: &mut [f32], right: &mut [f32]) {
        let s = &self.s;
        let inc1 = inc(octaves(s.v[DCO1_OCT]), freq, s.rate);
        let inc2 = inc(octaves(s.v[DCO2_OCT]), freq, s.rate);
        let fm1 = s.v[DCO1_FM] * inc1 * 0.45;
        let fm2 = s.v[DCO2_FM] * inc2 * 0.45;
        const TWO_PI: f32 = 2.0 * 3.141_592_7;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            voice.lfo_accum += s.lfo_inc;
            while voice.lfo_accum >= TWO_PI {
                voice.lfo_accum -= TWO_PI;
            }
            let lfo = fast_sin(voice.lfo_accum) * voice.lfo_vol;
            voice.lfo_vol += s.lfo_fadein;
            if voice.lfo_vol >= 1.0 {
                voice.lfo_vol = 1.0;
            }

            voice.filt.step(voice.gate, s.attack[2], s.decay[2], s.v[FILT_SUS], s.release[2]);
            if voice.frame % 16 == 0 {
                voice.coefficients(s, freq, lfo);
            }

            let w1 = osc(
                s.waves[0],
                (f64::from(inc1) * (1.0 + f64::from(lfo * fm1))) as f32,
                0.5 + lfo * s.dco_pwm[0],
                &mut voice.accum[0],
                &mut voice.noise,
            );
            let e1 = voice.dco[0].step(voice.gate, s.attack[0], s.decay[0], s.v[DCO1_SUS], s.release[0]);
            let w2 = osc(
                s.waves[1],
                (f64::from(inc2) * (1.0 + f64::from(lfo * fm2))) as f32,
                0.5 + lfo * s.dco_pwm[1],
                &mut voice.accum[1],
                &mut voice.noise,
            );
            let e2 = voice.dco[1].step(voice.gate, s.attack[1], s.decay[1], s.v[DCO2_SUS], s.release[1]);
            // (the original's expressions, with the multiply-adds its compiler contracts)
            let sample = w1.mul_add(e1, w2 * e2);

            let inner = voice.a.mul_add(voice.d1, voice.b * voice.d2);
            let sample = (voice.c * voice.velocity).mul_add(sample, inner);
            voice.d2 = voice.d1;
            voice.d1 = sample;
            *l = sample;
            *r = sample;
            voice.frame += 1;
        }
    }

    fn finished(&self, voice: &Voice) -> bool {
        !voice.gate
            && voice.dco.iter().all(|e| e.level.abs() < 1e-5)
            && voice.filt.level.abs() < 1e-5
            && voice.d1.abs() < 1e-5
            && voice.d2.abs() < 1e-5
    }

    fn release(&self, voice: &mut Voice) {
        voice.gate = false;
    }

    fn release_ms(&self) -> f32 {
        self.s.release_ms
    }

    // (the instrument's release is the voice's own: no fade of the instrument's)
    const RELEASE_FADE: bool = false;
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let mut values = [0.0f32; PARAMS];
    for (v, (key, ..)) in values.iter_mut().zip(KNOBS) {
        *v = s.param_f32(key)?;
    }
    let pick = |k: &str| s.choice(k, |key| WAVE_KEYS.iter().position(|w| *w == key));
    let waves = [pick("dco1Wave")?, pick("dco2Wave")?];
    let synth = Analogue::new(cx.spec.sample_rate as f32, values, waves);
    let params = &DESCRIPTOR.schema().params;
    Ok(Box::new(Instrument::new(synth, &s, params, &cx.spec, cx.resources, VOICES)?))
}
