//! CAPS tube amplifiers and preamps, one unit with a model choice: Tim Goetze's "AmpIII", "AmpIV", "AmpV", "AmpVTS",
//! "PreampIII" and "PreampIV" (the CAPS plugins of the legacy program), and David Yeh's tone stack ("ToneStack") on
//! its own. Ported from `legado/plugins/LadspaEffect/caps/` (`Amp.cc`, `Amp.h`, `Preamp.cc`, `ToneControls.cc`,
//! `ToneStack.cc`, `dsp/ToneStack.h`, `dsp/TwelveAX7.h`, `dsp/r12ax7.h`, `dsp/FIR.h`, `dsp/BiQuad.h`, `dsp/RBJ.h`,
//! `dsp/Eq.h`, `dsp/OnePole.h`, `dsp/TDFII.h`, `dsp/windows.h`, `dsp/sinc.h`, `dsp/Sine.h`); parameters and defaults from
//! the renderer's hints (`tools/ladspa-ab/render <caps.so> <label> 48000 --list`).
//!
//! Signal path of the tube models (each side of a stereo channel is its own amplifier; a mono channel is one signal on
//! both sides):
//! - the input, with the model's own input stage: the preamps and the amps' gain stage run the 12AX7 transfer of the
//!   SPICE table (linear interpolation, `TwelveAX7_3`) at the gain's drive, the amps through a 200 Hz low shelf (III)
//!   or the four-band tone controls of `ToneControls` (IV: 80, 300, 1200 and 4800 Hz, in dB);
//! - the oversampled stage: 8x upsampling (a 64-tap Kaiser-windowed sinc), the tube's transfer again (the power stage
//!   of the amps: `i_drive * (a - drive * |a| * a)`, with the DC blocker at the oversampled rate), and the 64-tap
//!   downsampling filter. The preamps end at the base rate with their DC blocker;
//! - AmpV: the three shelves of the amp's voicing (bass 210 Hz, a presence 4.2 kHz shelf of +6 dB, a 420 Hz shelf for
//!   the tone control), the supply sag: the output's power is integrated and filtered by two 10 Hz poles, and it pulls
//!   the plate voltage down (`v = 3 - supply`);
//! - AmpVTS: the tone stack of its model (a Fender, Marshall or Vox circuit: six presets of the analogue network, from
//!   the component values in `ToneStack.cc`) in front of the power stage, with the same supply sag, and the sag set by
//!   Watts;
//! - ToneStack: the same stack on any source, with bass, mid and treble as the amp's stack has them.
//!
//! Each model's settings are read at the start of every run of 256 frames counted from the build, as the original's
//! `run()` does for a 256-frame host block; the audio is the same whatever the block size. The continuous controls glide
//! over the run from where they were (the gain, the drive, the temperature and the tone controls' bands), so a turned
//! knob makes no step: the original steps the drive and the temperature at the run's start (the A/B cases hold them
//! constant, so they prove the same), and the glide is the coordinator's rule for every LADSPA port.
//!
//! The unit's parameters: the union of the models' controls. Where two models share a control's range, one key serves
//! both (`gain`, `temperature`, `drive`, `bass`, `mid`, `treble`, `hi`); where the ranges differ, each model has its own
//! key (`vGain`/`vtsGain`, `vBass`, `watts`/`vtsWatts`, `vDrive`/`vtsDrive`, `vtsBass`/`vtsMid`/`vtsTreble`); where
//! only the default differs (PreampIII's temperature, the AmpV's and AmpVTS's drive, the AmpVTS's gain), the key has
//! the default of the unit's own model and its other one is `preTemperature` or the model's own key. The `model` and
//! `stack` choices are fields (chosen at the build: a change takes a new unit). The defaults are those of AmpIV, the
//! unit's model, a tube amp with tone controls.
//!
//! Departures, and why:
//! - the `oversampling` latency: the models with the 8x stage report `latency()` = 8 samples, the original's
//!   `latency` port (its group delay through the two 64-tap filters, measured by the test);
//! - ToneStackLT (the lattice version of the stack at 44.1 kHz, from a 15 000-line coefficient table) is not ported:
//!   the analytic ToneStack serves every rate;
//! - the 12AX7 table is read one sample past its end in the top half sample of its range (`transfer` interpolates with
//!   `v2v[i + 1]`, `i` rounded to 1667): the original reads whatever its compiler placed after the table. In the compiled
//!   library of the amps (`Amp.cc`) that is 0, which the amps here reproduce (a hot signal reaches the region and the A/B
//!   proves the rest bit for bit with it). The preamps' own copy of the table (`Preamp.cc`) is followed by -3.7e19, which
//!   blows a hot preamp up to 1e17 within a few hundred samples: a plain defect, fixed here (the last sample repeats, so
//!   the transfer is continuous), and the preamps' A/B cases stay under the region;
//! - the original's Watts control is inert in AmpVTS: `min(1, Watts)` is an int (`min` of the original's template takes
//!   the type of its first argument), so any Watts under 1 gives the largest sag (the same as Watts at its minimum,
//!   0.0001) and 1 gives none. A plain defect, fixed here: the sag follows Watts. The A/B still proves everything: at
//!   Watts 1 the two are the same, and the original's behaviour under 1 is this port's at Watts 0.0001, which the test
//!   gives the port wherever the original's case has Watts under 1.
//!
//! Copyright (the source files): Copyright 2002-9 Tim Goetze <tim@quitte.de>; David Yeh <dtyeh@ccrma.stanford.edu>
//! (the tone stack). GPL, ported to Rust: LGPL-2.1-or-later per the program's CAPS sets, distributed under the
//! program's GPL-2.0-or-later.
//!
//! The live frame: the peak input and the peak output since the last frame, two little-endian `f32`s (linear, 1 = full
//! scale).

use std::f64::consts::PI;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "capsamp";

/// The oversampling of the tube models (the original's OVERSAMPLE) and the length of its kernels (FIR_SIZE)
const OVERSAMPLE: usize = 8;
const FIR_SIZE: usize = 64;
/// The original's run: a host block of 256 frames, over which the glides and the settings of the run go
const RUN: u64 = 256;
/// The live frame's size: the peak input and the peak output
pub const FRAME_BYTES: usize = 8;
/// Plugin's `normal`: the constant that keeps the recursions off the denormals (NOISE_FLOOR, flipped every run)
const NOISE: f32 = 0.000_000_000_000_05;

/// The models, in the order of the choice's keys
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    PreampIII,
    PreampIV,
    AmpIII,
    AmpIV,
    AmpV,
    AmpVTS,
    ToneStack,
}

const MODELS: [Model; 7] =
    [Model::PreampIII, Model::PreampIV, Model::AmpIII, Model::AmpIV, Model::AmpV, Model::AmpVTS, Model::ToneStack];
const MODEL_KEYS: [&str; 7] = ["preampIII", "preampIV", "ampIII", "ampIV", "ampV", "ampVTS", "toneStack"];

/// The tone stacks of AmpVTS and ToneStack: the presets of `ToneStack.cc`, by the circuit they copy
const STACK_KEYS: [&str; 6] = ["bassman59", "twin69", "princeton64", "jcm800", "lead2000", "ac30"];

/// The parameters, in the order of the schema (the knobs' indices)
const GAIN: usize = 0;
const TEMPERATURE: usize = 1;
const PRE_TEMPERATURE: usize = 2;
const DRIVE: usize = 3;
const BASS: usize = 4;
const MID: usize = 5;
const TREBLE: usize = 6;
const HI: usize = 7;
const V_GAIN: usize = 8;
const V_BASS: usize = 9;
const TONE: usize = 10;
const V_DRIVE: usize = 11;
const WATTS: usize = 12;
const VTS_GAIN: usize = 13;
const VTS_BASS: usize = 14;
const VTS_MID: usize = 15;
const VTS_TREBLE: usize = 16;
const VTS_DRIVE: usize = 17;
const VTS_WATTS: usize = 18;
const TS_BASS: usize = 19;
const TS_MID: usize = 20;
const TS_TREBLE: usize = 21;
const KNOBS: usize = 22;

const KEYS: [&str; KNOBS] = [
    "gain",
    "temperature",
    "preTemperature",
    "drive",
    "bass",
    "mid",
    "treble",
    "hi",
    "vGain",
    "vBass",
    "tone",
    "vDrive",
    "watts",
    "vtsGain",
    "vtsBass",
    "vtsMid",
    "vtsTreble",
    "vtsDrive",
    "vtsWatts",
    "tsBass",
    "tsMid",
    "tsTreble",
];

/// (minimum, maximum, default) of each parameter, as the renderer's hints give them
const RANGES: [(f64, f64, f64); KNOBS] = [
    (0.0, 10.0, 1.0),
    (0.005, 1.0, 0.5025),
    (0.005, 1.0, 0.25375),
    (0.0001, 1.0, 1.0),
    (-20.0, 20.0, 0.0),
    (-20.0, 20.0, 0.0),
    (-20.0, 20.0, 0.0),
    (-20.0, 20.0, 0.0),
    (0.0, 3.0, 1.0),
    (-9.0, 9.0, 0.0),
    (0.0, 1.0, 0.0),
    (0.0001, 1.0, 0.750_025),
    (5.0, 150.0, 77.5),
    (0.0, 3.0, 2.25),
    (0.0, 1.0, 0.5),
    (0.0, 1.0, 1.0),
    (0.0, 1.0, 0.75),
    (0.0001, 1.0, 0.250_075),
    (0.0001, 1.0, 0.750_025),
    (0.0, 1.0, 0.5),
    (0.0, 1.0, 0.5),
    (0.0, 1.0, 0.5),
];

/// The component values of the six stacks (R1-R4 in ohms, C1-C3 in farads), `ToneStack.cc`'s presets
const PRESETS: [[f64; 7]; 6] = [
    [250e3, 1e6, 25e3, 56e3, 250e-12, 20e-9, 20e-9],
    [250e3, 250e3, 10e3, 100e3, 120e-12, 100e-9, 47e-9],
    [250e3, 250e3, 4.8e3, 100e3, 250e-12, 100e-9, 47e-9],
    [220e3, 1e6, 22e3, 33e3, 470e-12, 22e-9, 22e-9],
    [250e3, 1e6, 25e3, 56e3, 500e-12, 22e-9, 22e-9],
    [1e6, 1e6, 10e3, 100e3, 50e-12, 22e-9, 22e-9],
];

/// ToneControls' four bands: centre (Hz), Q and the gain of the band's adjust (CAPS's float constants)
const BANDS: [(f32, f32, f32); 4] = [(80.0, 1.20, 1.61), (300.0, 1.10, 1.10), (1200.0, 1.14, 1.07), (4800.0, 0.80, 1.06)];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.capsamp.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    tests: TestHints { no_adopt: &["model", "stack"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:capsamp", 1);
    for (i, key) in KEYS.iter().enumerate() {
        let (lo, hi, def) = RANGES[i];
        schema = schema.param(ParamSpec::new(*key, lo, hi, def));
    }
    vec![
        schema
            .field(FieldSpec::choice("model", &MODEL_KEYS, "ampIV"))
            .field(FieldSpec::choice("stack", &STACK_KEYS, "bassman59")),
    ]
}

fn model_from_key(key: &str) -> Option<Model> {
    MODEL_KEYS.iter().position(|k| *k == key).map(|p| MODELS[p])
}

fn stack_from_key(key: &str) -> Option<usize> {
    STACK_KEYS.iter().position(|k| *k == key)
}

// ---------------------------------------------------------------------------------------------------------------------
// The tube: the 12AX7 table of `dsp/r12ax7.h`, read by `TwelveAX7_3`.

/// The amplitude at which the table's first clip is: the scale of the tube's input (Zero / (Samples - Zero))
const TUBE_SCALE: f32 = (566.0 / 1102.0) as f32;

/// `TwelveAX7_3::transfer`: the table, linearly interpolated at the input's place in it (the table's zero at 566, the
/// last sample at 1667 = Samples - 1). In the top half sample of the range the original reads one past the table's end;
/// `tail` is what that read gives (see the header's departures)
fn tube_transfer(a: f32, tail: f32) -> f32 {
    let a = a.mul_add(1102.0f32, 566.0f32);
    if a <= 0.0 {
        return V2V[0];
    }
    if a >= 1667.0 {
        return V2V[1667];
    }
    let i = a.round_ties_even() as usize;
    let f = a - i as f32;
    V2V[i].mul_add(1.0 - f, (if i + 1 < 1668 { V2V[i + 1] } else { tail }) * f)
}

// ---------------------------------------------------------------------------------------------------------------------
// The oversampler: `dsp/FIR.h` (FIRUpsampler and FIR) with the kernel of `AmpStub::init`.

/// The upsampler's history (the compressed one: only the non-zero samples of the 8x stream, 8 of them)
#[derive(Clone, Copy)]
struct Up {
    c: [f32; FIR_SIZE],
    x: [f32; 8],
    h: usize,
}

impl Up {
    /// `FIRUpsampler::upsample`: the sample, the first of the 8 oversampled ones
    fn upsample(&mut self, s: f32) -> f32 {
        self.x[self.h] = s;
        let mut acc = 0.0f32;
        let mut z = self.h as isize;
        for k in (0..FIR_SIZE).step_by(OVERSAMPLE) {
            acc = self.c[k].mul_add(self.x[(z & 7) as usize], acc);
            z -= 1;
        }
        self.h = (self.h + 1) & 7;
        acc
    }

    /// `FIRUpsampler::pad`: the oversampled sample `k` after the upsampled one (a zero in the stream)
    fn pad(&self, mut k: usize) -> f32 {
        let mut acc = 0.0f32;
        let mut z = self.h as isize - 1;
        while k < FIR_SIZE {
            acc = self.c[k].mul_add(self.x[(z & 7) as usize], acc);
            z -= 1;
            k += OVERSAMPLE;
        }
        acc
    }
}

/// The downsampler (`FIR`, 64 taps over the 8x stream)
#[derive(Clone, Copy)]
struct Down {
    c: [f32; FIR_SIZE],
    x: [f32; FIR_SIZE],
    h: usize,
}

impl Down {
    fn process(&mut self, s: f32) -> f32 {
        self.x[self.h] = s;
        let mut acc = s * self.c[0];
        let mut z = self.h as isize - 1;
        for k in 1..FIR_SIZE {
            acc = self.c[k].mul_add(self.x[(z & (FIR_SIZE as isize - 1)) as usize], acc);
            z -= 1;
        }
        self.h = (self.h + 1) & (FIR_SIZE - 1);
        acc
    }

    fn store(&mut self, s: f32) {
        self.x[self.h] = s;
        self.h = (self.h + 1) & (FIR_SIZE - 1);
    }
}

/// The original's `DSP::sinc` (Sine, the recursive oscillator), its Kaiser window (beta 6.4) and the normalisation of
/// `AmpStub::init`: the upsampler's kernel (unity gain over the 8x stream) and the downsampler's (unity at the base rate)
fn oversampling_kernels() -> ([f32; FIR_SIZE], [f32; FIR_SIZE]) {
    let omega = 0.7 * PI / OVERSAMPLE as f64;
    let mut up = [0.0f32; FIR_SIZE];
    let mut phi = (FIR_SIZE as f64 / 2.0).floor() * -omega;
    let mut sine = Sine::new(omega, phi);
    for c in up.iter_mut() {
        let sin_phi = sine.get();
        *c = if phi.abs() < 0.000_000_001 { 1.0 } else { (sin_phi / phi) as f32 };
        phi += omega;
    }
    // Kaiser, beta 6.4, applied in float
    let beta = 6.4;
    let bb = besseli(beta);
    let mut i = -((FIR_SIZE / 2) as f64) + 0.1;
    for c in up.iter_mut() {
        let mut k = besseli(beta * (1.0 - (2.0 * i / (FIR_SIZE as f64 - 1.0)).powf(2.0)).sqrt()) / bb;
        if !k.is_finite() {
            k = 0.0;
        }
        *c *= k as f32;
        i += 1.0;
    }
    let mut sum = 0.0f64;
    let mut down = [0.0f32; FIR_SIZE];
    for (d, u) in down.iter_mut().zip(up.iter()) {
        *d = *u;
        sum += f64::from(*u);
    }
    let s = 1.0 / sum;
    for d in down.iter_mut() {
        *d = (f64::from(*d) * s) as f32;
    }
    let s = s * OVERSAMPLE as f64;
    for u in up.iter_mut() {
        *u = (f64::from(*u) * s) as f32;
    }
    (up, down)
}

/// `DSP::Sine`: the recursive sine of the sinc
struct Sine {
    b: f64,
    y: [f64; 2],
    z: usize,
}

impl Sine {
    fn new(w: f64, phase: f64) -> Sine {
        Sine { b: 2.0 * w.cos(), y: [(phase - w).sin(), (phase - w * 2.0).sin()], z: 0 }
    }

    fn get(&mut self) -> f64 {
        let s = self.b * self.y[self.z];
        self.z ^= 1;
        let s = s - self.y[self.z];
        self.y[self.z] = s;
        s
    }
}

/// `DSP::besseli`, the Dobson approximation the windows use
fn besseli(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 3.75 {
        let mut y = x / 3.75;
        y *= y;
        1.0 + y
            * (3.5156229
                + y * (3.0899424 + y * (1.2067492 + y * (0.2659732 + y * (0.360768e-1 + y * 0.45813e-2)))))
    } else {
        let y = 3.75 / ax;
        ((ax.exp()) / ax.sqrt())
            * (0.39894228
                + y * (0.1328592e-1
                    + y * (0.225319e-2
                        + y * (-0.157565e-2
                            + y * (0.916281e-2
                                + y * (-0.2057706e-1 + y * (0.2635537e-1 + y * (-0.1647633e-1 + y * 0.392377e-2))))))))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The filters: `dsp/BiQuad.h`, `dsp/RBJ.h` (the shelves and the low-pass), `dsp/OnePole.h`.

/// A biquad in CAPS's form: feed-forward `a`, feedback `b`, the history of two inputs and two outputs
#[derive(Clone, Copy, Default)]
struct Bq {
    a: [f32; 3],
    b: [f32; 3],
    h: usize,
    x: [f32; 2],
    y: [f32; 2],
}

impl Bq {
    fn with(coefs: ([f32; 3], [f32; 3])) -> Bq {
        Bq { a: coefs.0, b: coefs.1, ..Bq::default() }
    }

    fn process(&mut self, s: f32) -> f32 {
        let mut z = self.h;
        let mut r = s * self.a[0];
        r = self.a[1].mul_add(self.x[z], r);
        r = self.b[1].mul_add(self.y[z], r);
        z ^= 1;
        r = self.a[2].mul_add(self.x[z], r);
        r = self.b[2].mul_add(self.y[z], r);
        self.y[z] = r;
        self.x[z] = s;
        self.h = z;
        r
    }
}

/// The direct form I coefficients of a normalised RBJ filter (`make_direct_I`)
fn direct_form(b: [f64; 3], a: [f64; 3]) -> ([f32; 3], [f32; 3]) {
    let a0i = 1.0 / a[0];
    ([(b[0] * a0i) as f32, (b[1] * a0i) as f32, (b[2] * a0i) as f32], [0.0, (-a[1] * a0i) as f32, (-a[2] * a0i) as f32])
}

/// `RBJ::LoShelve` (slope Q, gain in dB)
fn low_shelf(f: f64, q: f64, db: f64) -> ([f32; 3], [f32; 3]) {
    let w = 2.0 * PI * f;
    let (sin, cos) = (w.sin(), w.cos());
    let a = 10f64.powf(db * 0.025);
    let beta = ((a * a + 1.0) / q - (a - 1.0) * (a - 1.0)).sqrt();
    let ap1 = a + 1.0;
    let am1 = a - 1.0;
    let beta_sin = beta * sin;
    let b = [a * (ap1 - am1 * cos + beta_sin), 2.0 * a * (am1 - ap1 * cos), a * (ap1 - am1 * cos - beta_sin)];
    let den = [ap1 + am1 * cos + beta_sin, -2.0 * (am1 + ap1 * cos), ap1 + am1 * cos - beta_sin];
    direct_form(b, den)
}

/// `RBJ::LP` (a low-pass of Q)
fn low_pass(f: f64, q: f64) -> ([f32; 3], [f32; 3]) {
    let w = 2.0 * PI * f;
    let (sin, cos) = (w.sin(), w.cos());
    let alpha = sin / (2.0 * q);
    let b = [(1.0 - cos) * 0.5, 1.0 - cos, (1.0 - cos) * 0.5];
    let den = [1.0 + alpha, -2.0 * cos, 1.0 - alpha];
    direct_form(b, den)
}

/// `OnePoleHP`: the DC blocker
#[derive(Clone, Copy, Default)]
struct Dc {
    a0: f32,
    a1: f32,
    b1: f32,
    x1: f32,
    y1: f32,
}

impl Dc {
    fn set_f(&mut self, f: f64) {
        let d = (-2.0 * PI * f).exp();
        self.a0 = ((1.0 + d) / 2.0) as f32;
        self.a1 = ((1.0 + d) / -2.0) as f32;
        self.b1 = d as f32;
    }

    fn process(&mut self, x: f32) -> f32 {
        self.y1 = self.b1.mul_add(self.y1, self.a0.mul_add(x, self.a1 * self.x1));
        self.x1 = x;
        self.y1
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// ToneControls (AmpIV, PreampIV): `dsp/Eq.h`, four bands, each a band-pass in CAPS's form, gains glided per run.

#[derive(Clone, Copy)]
struct Tone {
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    y: [[f32; 4]; 2],
    gain: [f32; 4],
    gf: [f32; 4],
    x: [f32; 2],
    h: usize,
    /// The gain each band was last set to (the knob's value)
    set: [f32; 4],
}

impl Tone {
    fn new(fs: f64) -> Tone {
        let mut t = Tone {
            a: [0.0; 4],
            b: [0.0; 4],
            c: [0.0; 4],
            y: [[0.0; 4]; 2],
            gain: [1.0; 4],
            gf: [1.0; 4],
            x: [0.0; 2],
            h: 0,
            set: [0.0; 4],
        };
        for (i, (centre, q, _)) in BANDS.iter().enumerate() {
            let theta = 2.0 * f64::from(*centre) * PI / fs;
            t.init_band(i, theta, f64::from(*q));
        }
        t
    }

    fn init_band(&mut self, i: usize, theta: f64, q: f64) {
        let b = ((q - theta * 0.5) / (2.0 * q + theta)) as f32;
        self.b[i] = b;
        self.a[i] = ((0.5 - f64::from(b)) / 2.0) as f32;
        self.c[i] = ((0.5 + f64::from(b)) * theta.cos()) as f32;
    }

    /// `ToneControls::get_band_gain`: the band's adjust times the knob's gain (dB)
    fn band_gain(i: usize, db: f32) -> f64 {
        f64::from(BANDS[i].2) * 10f64.powf(f64::from(db) * 0.05)
    }

    /// `ToneControls::activate`: the gains at the knobs' values, the history cleared
    fn activate(&mut self, values: [f32; 4]) {
        for i in 0..4 {
            self.set[i] = values[i];
            self.gain[i] = Tone::band_gain(i, values[i]) as f32;
        }
        self.y = [[0.0; 4]; 2];
        self.x = [0.0; 2];
    }

    /// `ToneControls::start_cycle`: the bands that moved glide to their new gain over the run
    fn start_cycle(&mut self, values: [f32; 4], one_over_n: f64) {
        for i in 0..4 {
            if values[i] == self.set[i] {
                self.gf[i] = 1.0;
                continue;
            }
            self.set[i] = values[i];
            let want = Tone::band_gain(i, self.set[i]);
            self.gf[i] = (want / f64::from(self.gain[i])).powf(one_over_n) as f32;
        }
    }

    /// `Eq<4>::process`
    fn process(&mut self, s: f32) -> f32 {
        let z1 = self.h;
        let z2 = z1 ^ 1;
        let x_x2 = s - self.x[z2];
        let mut r = 0.0f32;
        for i in 0..4 {
            let y2 = NOISE + 2.0 * (-self.b[i]).mul_add(self.y[z2][i], self.a[i].mul_add(x_x2, self.c[i] * self.y[z1][i]));
            self.y[z2][i] = y2;
            r = self.gain[i].mul_add(y2, r);
            self.gain[i] *= self.gf[i];
        }
        self.x[z2] = s;
        self.h = z2;
        r
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The tone stack of David Yeh (`dsp/ToneStack.h`): a third-order analogue network, its transfer discretised with the
// bilinear constant c = 2 fs, run in the transposed direct form II (`TDFII`).

#[derive(Clone, Copy)]
struct Stack {
    c: f64,
    b1t: f64,
    b1m: f64,
    b1l: f64,
    b1d: f64,
    b2t: f64,
    b2m2: f64,
    b2m: f64,
    b2l: f64,
    b2lm: f64,
    b2d: f64,
    b3lm: f64,
    b3m2: f64,
    b3m: f64,
    b3t: f64,
    b3tm: f64,
    b3tl: f64,
    a1d: f64,
    a1m: f64,
    a1l: f64,
    a2m: f64,
    a2lm: f64,
    a2m2: f64,
    a2l: f64,
    a2d: f64,
    a3lm: f64,
    a3m2: f64,
    a3m: f64,
    a3l: f64,
    a3d: f64,
    /// the filter: a[1..=3], b[0..=3]
    fa: [f64; 4],
    fb: [f64; 4],
    h: [f64; 4],
}

impl Stack {
    fn new(fs: f64, preset: usize) -> Stack {
        let mut s = Stack {
            c: 2.0 * fs,
            b1t: 0.0,
            b1m: 0.0,
            b1l: 0.0,
            b1d: 0.0,
            b2t: 0.0,
            b2m2: 0.0,
            b2m: 0.0,
            b2l: 0.0,
            b2lm: 0.0,
            b2d: 0.0,
            b3lm: 0.0,
            b3m2: 0.0,
            b3m: 0.0,
            b3t: 0.0,
            b3tm: 0.0,
            b3tl: 0.0,
            a1d: 0.0,
            a1m: 0.0,
            a1l: 0.0,
            a2m: 0.0,
            a2lm: 0.0,
            a2m2: 0.0,
            a2l: 0.0,
            a2d: 0.0,
            a3lm: 0.0,
            a3m2: 0.0,
            a3m: 0.0,
            a3l: 0.0,
            a3d: 0.0,
            fa: [0.0; 4],
            fb: [0.0; 4],
            h: [0.0; 4],
        };
        s.setparams(&PRESETS[preset]);
        s
    }

    /// `ToneStack::setparams`
    fn setparams(&mut self, p: &[f64; 7]) {
        let (r1, r2, r3, r4) = (p[0], p[1], p[2], p[3]);
        let (c1, c2, c3) = (p[4], p[5], p[6]);
        self.b1t = c1 * r1;
        self.b1m = c3 * r3;
        self.b1l = c1 * r2 + c2 * r2;
        self.b1d = c1 * r3 + c2 * r3;
        self.b2t = c1 * c2 * r1 * r4 + c1 * c3 * r1 * r4;
        self.b2m2 = -(c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3);
        self.b2m = c1 * c3 * r1 * r3 + c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3;
        self.b2l = c1 * c2 * r1 * r2 + c1 * c2 * r2 * r4 + c1 * c3 * r2 * r4;
        self.b2lm = c1 * c3 * r2 * r3 + c2 * c3 * r2 * r3;
        self.b2d = c1 * c2 * r1 * r3 + c1 * c2 * r3 * r4 + c1 * c3 * r3 * r4;
        self.b3lm = c1 * c2 * c3 * r1 * r2 * r3 + c1 * c2 * c3 * r2 * r3 * r4;
        self.b3m2 = -(c1 * c2 * c3 * r1 * r3 * r3 + c1 * c2 * c3 * r3 * r3 * r4);
        self.b3m = c1 * c2 * c3 * r1 * r3 * r3 + c1 * c2 * c3 * r3 * r3 * r4;
        self.b3t = c1 * c2 * c3 * r1 * r3 * r4;
        self.b3tm = -self.b3t;
        self.b3tl = c1 * c2 * c3 * r1 * r2 * r4;
        self.a1d = c1 * r1 + c1 * r3 + c2 * r3 + c2 * r4 + c3 * r4;
        self.a1m = c3 * r3;
        self.a1l = c1 * r2 + c2 * r2;
        self.a2m = c1 * c3 * r1 * r3 - c2 * c3 * r3 * r4 + c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3;
        self.a2lm = c1 * c3 * r2 * r3 + c2 * c3 * r2 * r3;
        self.a2m2 = -(c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3);
        self.a2l = c1 * c2 * r2 * r4 + c1 * c2 * r1 * r2 + c1 * c3 * r2 * r4 + c2 * c3 * r2 * r4;
        self.a2d = c1 * c2 * r1 * r4
            + c1 * c3 * r1 * r4
            + c1 * c2 * r3 * r4
            + c1 * c2 * r1 * r3
            + c1 * c3 * r3 * r4
            + c2 * c3 * r3 * r4;
        self.a3lm = c1 * c2 * c3 * r1 * r2 * r3 + c1 * c2 * c3 * r2 * r3 * r4;
        self.a3m2 = -(c1 * c2 * c3 * r1 * r3 * r3 + c1 * c2 * c3 * r3 * r3 * r4);
        self.a3m = c1 * c2 * c3 * r3 * r3 * r4 + c1 * c2 * c3 * r1 * r3 * r3 - c1 * c2 * c3 * r1 * r3 * r4;
        self.a3l = c1 * c2 * c3 * r1 * r2 * r4;
        self.a3d = c1 * c2 * c3 * r1 * r3 * r4;
        self.h = [0.0; 4];
    }

    /// `ToneStack::updatecoefs`: the filter for the bass, mid and treble settings (each 0 to 1)
    fn update(&mut self, bass: f32, mid: f32, treble: f32) {
        let b = f64::from(bass.clamp(0.0, 1.0));
        let m = f64::from(mid.clamp(0.0, 1.0));
        let t = f64::from(treble.clamp(0.0, 1.0));
        let m = 10f64.powf((m - 1.0) * 3.5);
        let c = self.c;
        let a1 = self.a1d + m * self.a1m + b * self.a1l;
        let a2 = m * self.a2m + b * m * self.a2lm + m * m * self.a2m2 + b * self.a2l + self.a2d;
        let a3 = b * m * self.a3lm + m * m * self.a3m2 + m * self.a3m + b * self.a3l + self.a3d;
        let da0 = -1.0 - a1 * c - a2 * c * c - a3 * c * c * c;
        let da1 = -3.0 - a1 * c + a2 * c * c + 3.0 * a3 * c * c * c;
        let da2 = -3.0 + a1 * c + a2 * c * c - 3.0 * a3 * c * c * c;
        let da3 = -1.0 + a1 * c - a2 * c * c + a3 * c * c * c;
        let b1 = t * self.b1t + m * self.b1m + b * self.b1l + self.b1d;
        let b2 = t * self.b2t + m * m * self.b2m2 + m * self.b2m + b * self.b2l + b * m * self.b2lm + self.b2d;
        let b3 = b * m * self.b3lm + m * m * self.b3m2 + m * self.b3m + t * self.b3t + t * m * self.b3tm + t * b * self.b3tl;
        let db0 = -b1 * c - b2 * c * c - b3 * c * c * c;
        let db1 = -b1 * c + b2 * c * c + 3.0 * b3 * c * c * c;
        let db2 = b1 * c + b2 * c * c - 3.0 * b3 * c * c * c;
        let db3 = b1 * c - b2 * c * c + b3 * c * c * c;
        self.fa[1] = da1 / da0;
        self.fa[2] = da2 / da0;
        self.fa[3] = da3 / da0;
        self.fb = [db0 / da0, db1 / da0, db2 / da0, db3 / da0];
    }

    /// `TDFII<3>::process`
    fn process(&mut self, x: f32) -> f32 {
        let s = f64::from(x);
        let y = self.fb[0].mul_add(s, self.h[0]);
        for i in 1..3 {
            self.h[i - 1] = (-self.fa[i]).mul_add(y, self.fb[i].mul_add(s, self.h[i]));
        }
        self.h[2] = self.fb[3].mul_add(s, -(self.fa[3] * y));
        y as f32
    }
}

/// The power stage: `i_drive * (a - drive * |a| * a)`
#[inline]
fn power(i_drive: f32, drive: f32, a: f32) -> f32 {
    i_drive * (-(drive * a.abs())).mul_add(a, a)
}

// ---------------------------------------------------------------------------------------------------------------------
// One amplifier (one side of the channel): the models' chains, with their settings of the run.

#[derive(Clone)]
struct Chain {
    fs: f64,
    up: Up,
    down: Down,
    dc: Dc,
    /// AmpIII's and PreampIII's shelf (200 Hz, -3 and -6 dB)
    shelf: Bq,
    /// AmpV's three shelves: bass, presence, tone
    v: [Bq; 3],
    /// the two supply caps of AmpV and AmpVTS
    caps: [Bq; 2],
    tone: Tone,
    stack: Stack,
    /// `current.g`: the gain at the end of the last run; `run_g` the gain of the run, `gf` its glide per frame
    cur: f64,
    run_g: f64,
    gf: f64,
    /// the drive and the temperature glide over the run from their values to these (the knobs' at the run's start)
    drive: f32,
    drive_to: f32,
    drive_step: f32,
    i_drive: f32,
    temp: f32,
    temp_to: f32,
    temp_step: f32,
    sag: f32,
    /// AmpV: the bass and tone the shelves were last computed for (the original's `cut` and `tone`)
    cut: f32,
    tone_v: f32,
    supply: f32,
    normal: f32,
    /// What the tube's table read gives one past its end: the compiled amps read 0, the preamps repeat the last sample
    tail: f32,
}

impl Chain {
    fn new(model: Model, fs: f64, k: &Knobs<KNOBS>, stack: usize) -> Chain {
        let (up_c, down_c) = oversampling_kernels();
        let amp = matches!(model, Model::AmpIII | Model::AmpIV | Model::AmpV | Model::AmpVTS);
        let mut dc = Dc::default();
        dc.set_f(if amp { 10.0 / (fs * OVERSAMPLE as f64) } else { 10.0 / fs });
        let shelf = match model {
            Model::AmpIII => Bq::with(low_shelf(200.0 / fs, 0.2, -3.0)),
            Model::PreampIII => Bq::with(low_shelf(200.0 / fs, 0.2, -6.0)),
            _ => Bq::default(),
        };
        let (v, caps) = match model {
            Model::AmpV => (
                [
                    Bq::with(low_shelf(210.0 / fs, 0.2, -1.0)),
                    Bq::with(low_shelf(4200.0 / fs, 1.2, 6.0)),
                    Bq::with(low_shelf(420.0 / fs, 0.2, 2.0)),
                ],
                [Bq::with(low_pass(10.0 / fs, 0.3)); 2],
            ),
            Model::AmpVTS => ([Bq::default(); 3], [Bq::with(low_pass(10.0 / fs, 0.3)); 2]),
            _ => ([Bq::default(); 3], [Bq::default(); 2]),
        };
        let mut tone = Tone::new(fs);
        tone.activate([k.get(BASS), k.get(MID), k.get(TREBLE), k.get(HI)]);
        // the operating point and the drive of the knobs' values: a glide starts from them, not from the build's zero
        let (temp, drive) = match model {
            Model::PreampIII => (k.get(PRE_TEMPERATURE) * TUBE_SCALE, 0.0),
            Model::PreampIV => (k.get(TEMPERATURE) * TUBE_SCALE, 0.0),
            Model::AmpIII | Model::AmpIV => (k.get(TEMPERATURE) * TUBE_SCALE, k.get(DRIVE) * 0.5),
            Model::AmpV => (0.0, k.get(V_DRIVE) * 0.5),
            Model::AmpVTS => (0.0, k.get(VTS_DRIVE) * 0.5),
            Model::ToneStack => (0.0, 0.0),
        };
        Chain {
            fs,
            up: Up { c: up_c, x: [0.0; 8], h: 0 },
            down: Down { c: down_c, x: [0.0; FIR_SIZE], h: 0 },
            dc,
            shelf,
            v,
            caps,
            tone,
            stack: Stack::new(fs, stack),
            cur: 1.0,
            run_g: 1.0,
            gf: 1.0,
            drive,
            drive_to: drive,
            drive_step: 0.0,
            i_drive: 1.0 / (1.0 - drive),
            temp,
            temp_to: temp,
            temp_step: 0.0,
            sag: 0.0,
            cut: 2.0,
            tone_v: -1.0,
            supply: 0.0,
            normal: NOISE,
            tail: if amp { 0.0 } else { V2V[1667] },
        }
    }

    /// The settings of a run (the original's `one_cycle` preamble): the drive, the tone, the shelves, the gain's glide.
    /// `n` is the run's length
    fn begin(&mut self, model: Model, k: &Knobs<KNOBS>) {
        let one_over_n = 1.0 / RUN as f64;
        let target;
        match model {
            Model::PreampIII | Model::PreampIV | Model::AmpIII | Model::AmpIV => {
                let temp_key = if model == Model::PreampIII { PRE_TEMPERATURE } else { TEMPERATURE };
                self.glide_temp(k.get(temp_key) * TUBE_SCALE);
                if matches!(model, Model::AmpIII | Model::AmpIV) {
                    self.glide_drive(k.get(DRIVE) * 0.5);
                }
                if matches!(model, Model::AmpIV | Model::PreampIV) {
                    self.tone.start_cycle([k.get(BASS), k.get(MID), k.get(TREBLE), k.get(HI)], one_over_n);
                }
                let raw = Chain::tube_gain_raw(k.get(GAIN));
                target = raw * f64::from(TUBE_SCALE / tube_transfer(self.temp_to, self.tail).abs());
            }
            Model::AmpV => {
                if k.get(V_BASS) != self.cut {
                    self.cut = k.get(V_BASS);
                    self.v[0] = Bq::with(low_shelf(210.0 / self.fs, 0.2, f64::from(self.cut)));
                }
                let tone = k.get(TONE);
                if tone != self.tone_v {
                    self.tone_v = tone;
                    let f = f64::from(tone * tone * 8400.0 + 420.0);
                    let q = f64::from(tone) * 0.4 + 0.2;
                    let db = f64::from(tone) * 2.0 + 2.0;
                    self.v[2] = Bq::with(low_shelf(f / self.fs, q, db));
                }
                self.glide_drive(k.get(V_DRIVE) * 0.5);
                let sag = (150.0f32 - k.get(WATTS)) / 150.0;
                self.sag = (0.6 * f64::from(sag) * f64::from(sag)) as f32;
                target = Chain::tube_gain_raw_v(k.get(V_GAIN));
            }
            Model::AmpVTS => {
                self.stack.update(k.get(VTS_BASS), k.get(VTS_MID), k.get(VTS_TREBLE));
                self.glide_drive(k.get(VTS_DRIVE) * 0.5);
                // the original's `min (1, Watts)` is an int (see the header): here it is the float it was meant to be
                let w = f64::from(k.get(VTS_WATTS).min(1.0));
                let m = if 0.0001 > w { 0.0001 } else { w };
                let sag = (1.0 - m) as f32;
                self.sag = (0.6 * f64::from(sag) * f64::from(sag)) as f32;
                let gain = k.get(VTS_GAIN);
                target = if gain < 1.0 {
                    f64::from(if f64::from(gain) > 0.001 { gain } else { 0.001 })
                } else {
                    let g1 = gain - 1.0;
                    10f64.powf(f64::from(g1 * g1))
                };
            }
            Model::ToneStack => {
                self.stack.update(k.get(TS_BASS), k.get(TS_MID), k.get(TS_TREBLE));
                return;
            }
        }
        // the gain glides over the run: from the gain the last run ended at (1 at the build) to the target
        let old = self.cur;
        self.cur = target;
        let mut g = old;
        if g == 0.0 {
            g = self.cur;
        }
        self.run_g = g;
        self.gf = (self.cur / g).powf(one_over_n);
    }

    /// The drive's glide over the run: from where it is to `to`, a step a frame
    fn glide_drive(&mut self, to: f32) {
        self.drive_to = to;
        self.drive_step = (to - self.drive) / RUN as f32;
    }

    /// The temperature's glide over the run: from where it is to `to`, a step a frame
    fn glide_temp(&mut self, to: f32) {
        self.temp_to = to;
        self.temp_step = (to - self.temp) / RUN as f32;
    }

    /// One frame of the glides (the drive, its inverse, and the temperature)
    fn glide(&mut self) {
        self.drive += self.drive_step;
        self.i_drive = 1.0 / (1.0 - self.drive);
        self.temp += self.temp_step;
    }

    fn tube_gain_raw(gain: f32) -> f64 {
        let g = if gain < 1.0 { f64::from(gain) } else { 2f64.powf(f64::from(gain) - 1.0) };
        g.max(0.000_001)
    }

    fn tube_gain_raw_v(gain: f32) -> f64 {
        let g = if gain < 1.0 { f64::from(gain) } else { 20f64.powf(f64::from(gain) - 1.0) };
        g.max(0.000_001)
    }

    /// The run's end: the gain carries over, the renormal constant flips (`_run`)
    fn end_run(&mut self) {
        self.cur = self.run_g;
        self.normal = -self.normal;
        self.drive = self.drive_to;
        self.i_drive = 1.0 / (1.0 - self.drive);
        self.temp = self.temp_to;
    }

    /// One sample of the model, the gain's glide of the run applied after it (the caller multiplies `run_g`)
    fn sample(&mut self, model: Model, x: f32) -> f32 {
        self.glide();
        match model {
            Model::AmpIII => {
                let mut a = (self.run_g * f64::from(tube_transfer(x * self.temp, self.tail))) as f32;
                a = self.shelf.process(a + self.normal);
                a = tube_transfer(self.up.upsample(a), self.tail);
                a = power(self.i_drive, self.drive, self.dc.process(a));
                a = self.down.process(a);
                for o in 1..OVERSAMPLE {
                    let p = self.normal + tube_transfer(self.up.pad(o), self.tail);
                    self.down.store(power(self.i_drive, self.drive, self.dc.process(p)));
                }
                self.run_g *= self.gf;
                a
            }
            Model::AmpIV => {
                let a = x + self.normal;
                let mut a = (self.run_g * f64::from(tube_transfer(a * self.temp, self.tail))) as f32;
                a = self.tone.process(a);
                a = tube_transfer(self.up.upsample(a), self.tail);
                a = power(self.i_drive, self.drive, self.dc.process(a));
                a = self.down.process(a);
                for o in 1..OVERSAMPLE {
                    let p = self.normal + tube_transfer(self.up.pad(o), self.tail);
                    self.down.store(power(self.i_drive, self.drive, self.dc.process(p)));
                }
                self.run_g *= self.gf;
                a
            }
            Model::AmpV => {
                let v0 = 3.0 - self.supply;
                let v = f64::from(v0 * v0).mul_add(0.06, 0.46) as f32;
                let mut a = self.v[0].process(x + self.normal);
                a = (self.run_g * f64::from(self.supply).mul_add(0.001, f64::from(a))) as f32;
                a = v * tube_transfer(self.up.upsample(a), self.tail);
                a = power(self.i_drive, self.drive, self.dc.process(a));
                a = self.down.process(a);
                a = self.v[1].process(a - self.normal);
                a = self.v[2].process(a + self.normal);
                for o in 1..OVERSAMPLE {
                    let p = self.normal + tube_transfer(self.up.pad(o), self.tail);
                    self.down.store(power(self.i_drive, self.drive, self.dc.process(p)));
                }
                self.supply += self.sag.mul_add(a.abs(), self.normal);
                for j in 0..2 {
                    self.supply = (0.9 * f64::from(self.caps[j].process(self.supply))) as f32;
                }
                self.run_g *= self.gf;
                self.normal = -self.normal;
                a
            }
            Model::AmpVTS => {
                let v0 = f64::from(3.0 - self.supply);
                let v = (v0 * v0).mul_add(0.06, 0.46);
                let mut a = f64::from(tube_transfer(x, self.tail));
                a = f64::from(self.stack.process((a + f64::from(self.normal)) as f32));
                a = self.run_g * f64::from(self.supply).mul_add(0.001, a);
                a = v * f64::from(tube_transfer(self.up.upsample(a as f32), self.tail));
                a = f64::from(power(self.i_drive, self.drive, self.dc.process(a as f32)));
                a = f64::from(self.down.process(a as f32));
                for o in 1..OVERSAMPLE {
                    let p = self.normal + tube_transfer(self.up.pad(o), self.tail);
                    self.down.store(power(self.i_drive, self.drive, self.dc.process(p)));
                }
                let out = a as f32;
                self.supply = (f64::from(self.supply) + f64::from(self.sag).mul_add(a.abs(), f64::from(self.normal))) as f32;
                for j in 0..2 {
                    self.supply = (0.9 * f64::from(self.caps[j].process(self.supply + self.normal))) as f32;
                }
                self.run_g *= self.gf;
                self.normal = -self.normal;
                out
            }
            Model::PreampIII => {
                let a = x + self.normal;
                let mut a = (self.run_g * f64::from(tube_transfer(a * self.temp, self.tail))) as f32;
                a = self.shelf.process(a);
                a = self.down.process(tube_transfer(self.up.upsample(a), self.tail));
                for o in 1..OVERSAMPLE {
                    self.down.store(tube_transfer(self.up.pad(o), self.tail));
                }
                self.run_g *= self.gf;
                self.dc.process(a)
            }
            Model::PreampIV => {
                let a = self.tone.process(x + self.normal);
                let mut a = (self.run_g * f64::from(tube_transfer(a * self.temp, self.tail))) as f32;
                a = self.down.process(tube_transfer(self.up.upsample(a), self.tail));
                for o in 1..OVERSAMPLE {
                    self.down.store(tube_transfer(self.up.pad(o), self.tail));
                }
                self.run_g *= self.gf;
                self.dc.process(a)
            }
            Model::ToneStack => self.stack.process(x + self.normal),
        }
    }
}

/// The unit: the model's chains, one per side, the runs counted from the build
struct CapsAmp {
    knobs: Knobs<KNOBS>,
    model: Model,
    stack: usize,
    fs: f64,
    sides: [Chain; 2],
    /// the frames since the build (the runs of 256 start at multiples of it)
    pos: u64,
    peak_in: f32,
    peak_out: f32,
}

impl CapsAmp {
    fn new(knobs: Knobs<KNOBS>, model: Model, stack: usize, fs: f64) -> CapsAmp {
        let sides = [Chain::new(model, fs, &knobs, stack), Chain::new(model, fs, &knobs, stack)];
        CapsAmp { knobs, model, stack, fs, sides, pos: 0, peak_in: 0.0, peak_out: 0.0 }
    }

    fn oversamples(&self) -> bool {
        !matches!(self.model, Model::ToneStack)
    }
}

impl Effect for CapsAmp {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            if self.pos % RUN == 0 {
                for side in self.sides.iter_mut() {
                    side.begin(self.model, &self.knobs);
                }
            }
            let input = *frame;
            self.peak_in = self.peak_in.max(input[0].abs()).max(input[1].abs());
            let left = self.sides[0].sample(self.model, input[0]);
            let right = self.sides[1].sample(self.model, input[1]);
            *frame = [left, right];
            self.peak_out = self.peak_out.max(left.abs()).max(right.abs());
            self.pos += 1;
            if self.pos % RUN == 0 {
                for side in self.sides.iter_mut() {
                    side.end_run();
                }
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.sides = [
            Chain::new(self.model, self.fs, &self.knobs, self.stack),
            Chain::new(self.model, self.fs, &self.knobs, self.stack),
        ];
        self.pos = 0;
        self.peak_in = 0.0;
        self.peak_out = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.model != self.model || old.stack != self.stack || old.fs != self.fs {
            return false;
        }
        self.sides = old.sides.clone();
        self.pos = old.pos;
        true
    }

    fn latency(&self) -> u32 {
        if self.oversamples() { OVERSAMPLE as u32 } else { 0 }
    }

    /// The live frame: the peak input and the peak output since the last frame
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.peak_in, self.peak_out]);
        self.peak_in = 0.0;
        self.peak_out = 0.0;
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = // (the CAPS original glides every gain over a run of 256 frames itself, from the knobs as they stand at its start)
    Knobs::from_state(state, &KEYS)?;
    let view = StateView::new(state);
    let model = view.choice("model", model_from_key)?;
    let stack = view.choice("stack", stack_from_key)?;
    let fs = f64::from(cx.spec.sample_rate);
    EffectProcessor::build(cx, || Ok(CapsAmp::new(knobs, model, stack, fs)))
}

/// The 12AX7 transfer function: 1668 samples of a SPICE run of a 12AX7 preamp (Tim Goetze's table).
const V2V: [f32; 1668] = [
    0.277279436588, 0.277249097824, 0.277187168598, 0.277105689049, 0.277008116245, 0.276897609234, 0.276775300503, 0.276642978191,
    0.276501119137, 0.276351094246, 0.276193082333, 0.276027917862, 0.275855839252, 0.275678634644, 0.275495171547, 0.275305449963,
    0.275109887123, 0.274909138680, 0.274703323841, 0.274492740631, 0.274277567863, 0.274058103561, 0.273834228516, 0.273606359959,
    0.273374497890, 0.273138821125, 0.272899389267, 0.272656440735, 0.272409796715, 0.272159934044, 0.271906614304, 0.271650075912,
    0.271390438080, 0.271127700806, 0.270861923695, 0.270593225956, 0.270321667194, 0.270047247410, 0.269770205021, 0.269490361214,
    0.269207894802, 0.268922865391, 0.268635272980, 0.268345177174, 0.268052697182, 0.267757713795, 0.267460465431, 0.267160952091,
    0.266858994961, 0.266555011272, 0.266248643398, 0.265940189362, 0.265629589558, 0.265316963196, 0.265002191067, 0.264685392380,
    0.264366567135, 0.264045774937, 0.263723075390, 0.263398468494, 0.263071894646, 0.262743532658, 0.262413203716, 0.262081146240,
    0.261747241020, 0.261411607265, 0.261074185371, 0.260735154152, 0.260394215584, 0.260051786900, 0.259707629681, 0.259361803532,
    0.259014308453, 0.258665204048, 0.258314549923, 0.257962286472, 0.257608532906, 0.257253229618, 0.256896317005, 0.256537973881,
    0.256178140640, 0.255816757679, 0.255454003811, 0.255089759827, 0.254724085331, 0.254356980324, 0.253988444805, 0.253618597984,
    0.253247320652, 0.252874732018, 0.252500772476, 0.252125442028, 0.251748800278, 0.251370847225, 0.250991582870, 0.250611066818,
    0.250229299068, 0.249846160412, 0.249461889267, 0.249076247215, 0.248689472675, 0.248301327229, 0.247912168503, 0.247521698475,
    0.247129976749, 0.246737182140, 0.246343135834, 0.245947897434, 0.245551586151, 0.245154082775, 0.244755446911, 0.244355678558,
    0.243954837322, 0.243552863598, 0.243149697781, 0.242745578289, 0.242340266705, 0.241933882236, 0.241526484489, 0.241117894650,
    0.240708351135, 0.240297734737, 0.239886105061, 0.239473402500, 0.239059746265, 0.238644957542, 0.238229274750, 0.237812399864,
    0.237394690514, 0.236975908279, 0.236556172371, 0.236135542393, 0.235713779926, 0.235291123390, 0.234867513180, 0.234442949295,
    0.234017431736, 0.233590960503, 0.233163535595, 0.232735216618, 0.232305943966, 0.231875777245, 0.231444656849, 0.231012642384,
    0.230579853058, 0.230145990849, 0.229711294174, 0.229275703430, 0.228839278221, 0.228401958942, 0.227963745594, 0.227524638176,
    0.227084696293, 0.226643919945, 0.226202249527, 0.225759744644, 0.225316464901, 0.224872291088, 0.224427282810, 0.223981380463,
    0.223534762859, 0.223087251186, 0.222638964653, 0.222189962864, 0.221740007401, 0.221289336681, 0.220837771893, 0.220385491848,
    0.219932436943, 0.219478607178, 0.219023883343, 0.218568444252, 0.218112349510, 0.217655301094, 0.217197597027, 0.216739118099,
    0.216279804707, 0.215819895267, 0.215359091759, 0.214897632599, 0.214435338974, 0.213972389698, 0.213508665562, 0.213044166565,
    0.212579071522, 0.212113201618, 0.211646556854, 0.211179137230, 0.210711181164, 0.210242390633, 0.209772944450, 0.209302783012,
    0.208831906319, 0.208360373974, 0.207888066769, 0.207415163517, 0.206941485405, 0.206467092037, 0.205992162228, 0.205516517162,
    0.205040097237, 0.204563021660, 0.204085409641, 0.203607022762, 0.203128039837, 0.202648282051, 0.202167987823, 0.201686978340,
    0.201205253601, 0.200723052025, 0.200240015984, 0.199756443501, 0.199272215366, 0.198787331581, 0.198301851749, 0.197815716267,
    0.197328925133, 0.196841537952, 0.196353554726, 0.195864915848, 0.195375621319, 0.194885730743, 0.194395244122, 0.193904161453,
    0.193412423134, 0.192920088768, 0.192427158356, 0.191933691502, 0.191439509392, 0.190944850445, 0.190449535847, 0.189953625202,
    0.189457118511, 0.188960015774, 0.188462376595, 0.187964081764, 0.187465250492, 0.186965823174, 0.186465859413, 0.185965299606,
    0.185464143753, 0.184962451458, 0.184460222721, 0.183957397938, 0.183453977108, 0.182949960232, 0.182445406914, 0.181940436363,
    0.181434750557, 0.180928587914, 0.180421829224, 0.179914534092, 0.179406702518, 0.178898334503, 0.178389430046, 0.177879989147,
    0.177369952202, 0.176859438419, 0.176348328590, 0.175836741924, 0.175324618816, 0.174811959267, 0.174298763275, 0.173785090446,
    0.173270881176, 0.172756135464, 0.172240853310, 0.171725094318, 0.171208739281, 0.170691967010, 0.170174598694, 0.169656693935,
    0.169138371944, 0.168619513512, 0.168100118637, 0.167580246925, 0.167059898376, 0.166539072990, 0.166017711163, 0.165495812893,
    0.164973437786, 0.164450585842, 0.163927257061, 0.163403451443, 0.162879049778, 0.162354290485, 0.161828994751, 0.161303222179,
    0.160776913166, 0.160250246525, 0.159723043442, 0.159195303917, 0.158667147160, 0.158138513565, 0.157609403133, 0.157079756260,
    0.156549692154, 0.156019270420, 0.155488193035, 0.154956758022, 0.154424905777, 0.153892517090, 0.153359651566, 0.152826309204,
    0.152292609215, 0.151758432388, 0.151223719120, 0.150688648224, 0.150153040886, 0.149617075920, 0.149080574512, 0.148543596268,
    0.148006320000, 0.147468507290, 0.146930217743, 0.146391570568, 0.145852446556, 0.145312905312, 0.144772827625, 0.144232392311,
    0.143691599369, 0.143150269985, 0.142608463764, 0.142066359520, 0.141523718834, 0.140980720520, 0.140437245369, 0.139893352985,
    0.139349043369, 0.138804316521, 0.138259172440, 0.137713611126, 0.137167632580, 0.136621177197, 0.136074364185, 0.135527133942,
    0.134979486465, 0.134431421757, 0.133882939816, 0.133334040642, 0.132784724236, 0.132234990597, 0.131684958935, 0.131134390831,
    0.130583465099, 0.130032181740, 0.129480421543, 0.128928303719, 0.128375828266, 0.127822816372, 0.127269506454, 0.126715779305,
    0.126161694527, 0.125607132912, 0.125052213669, 0.124496996403, 0.123941242695, 0.123385190964, 0.122828722000, 0.122271895409,
    0.121714651585, 0.121156990528, 0.120598971844, 0.120040595531, 0.119481861591, 0.118922710419, 0.118363082409, 0.117803215981,
    0.117242932320, 0.116682231426, 0.116121232510, 0.115559816360, 0.114997982979, 0.114435851574, 0.113873243332, 0.113310396671,
    0.112747073174, 0.112183392048, 0.111619412899, 0.111055016518, 0.110490322113, 0.109925150871, 0.109359681606, 0.108793854713,
    0.108227670193, 0.107661128044, 0.107094168663, 0.106526911259, 0.105959236622, 0.105391263962, 0.104822933674, 0.104254245758,
    0.103685200214, 0.103115737438, 0.102545976639, 0.101975917816, 0.101405382156, 0.100834667683, 0.100263476372, 0.099691987038,
    0.099120140076, 0.098547875881, 0.097975373268, 0.097402453423, 0.096829295158, 0.096255660057, 0.095681726933, 0.095107495785,
    0.094532907009, 0.093957960606, 0.093382716179, 0.092807114124, 0.092231214046, 0.091654956341, 0.091078281403, 0.090501308441,
    0.089924037457, 0.089346468449, 0.088768541813, 0.088190257549, 0.087611675262, 0.087032735348, 0.086453497410, 0.085873961449,
    0.085294008255, 0.084713757038, 0.084133267403, 0.083552420139, 0.082971215248, 0.082389712334, 0.081807851791, 0.081225633621,
    0.080643236637, 0.080060362816, 0.079477250576, 0.078893840313, 0.078310132027, 0.077726066113, 0.077141702175, 0.076556980610,
    0.075971961021, 0.075386703014, 0.074801087379, 0.074215173721, 0.073628902435, 0.073042333126, 0.072455525398, 0.071868300438,
    0.071280896664, 0.070693075657, 0.070105016232, 0.069516658783, 0.068927943707, 0.068338930607, 0.067749619484, 0.067160010338,
    0.066570162773, 0.065979957581, 0.065389454365, 0.064798653126, 0.064207553864, 0.063616216183, 0.063024461269, 0.062432527542,
    0.061840236187, 0.061247646809, 0.060654759407, 0.060061693192, 0.059468209743, 0.058874547482, 0.058280467987, 0.057686150074,
    0.057091534138, 0.056496620178, 0.055901467800, 0.055306017399, 0.054710209370, 0.054114162922, 0.053517878056, 0.052921295166,
    0.052324414253, 0.051727175713, 0.051129758358, 0.050532042980, 0.049934029579, 0.049335718155, 0.048737108707, 0.048138201237,
    0.047539114952, 0.046939730644, 0.046340048313, 0.045740067959, 0.045139789581, 0.044539213181, 0.043938457966, 0.043337404728,
    0.042736113071, 0.042134463787, 0.041532635689, 0.040930390358, 0.040328025818, 0.039725303650, 0.039122343063, 0.038519084454,
    0.037915587425, 0.037311792374, 0.036707758904, 0.036103487015, 0.035498917103, 0.034894108772, 0.034289002419, 0.033683657646,
    0.033078014851, 0.032472133636, 0.031866014004, 0.031259536743, 0.030652880669, 0.030045926571, 0.029438734055, 0.028831362724,
    0.028223633766, 0.027615666389, 0.027007460594, 0.026398956776, 0.025790274143, 0.025181293488, 0.024572074413, 0.023962497711,
    0.023352801800, 0.022742748260, 0.022132515907, 0.021522045135, 0.020911276340, 0.020300269127, 0.019689023495, 0.019077539444,
    0.018465697765, 0.017853736877, 0.017241477966, 0.016628980637, 0.016016244888, 0.015403211117, 0.014789998531, 0.014176487923,
    0.013562798500, 0.012948811054, 0.012334585190, 0.011720120907, 0.011105477810, 0.010490477085, 0.009875297546, 0.009259879589,
    0.008644223213, 0.008028268814, 0.007412135601, 0.006795823574, 0.006179153919, 0.005562305450, 0.004945218563, 0.004327833652,
    0.003710269928, 0.003092467785, 0.002474486828, 0.001856148243, 0.001237690449, 0.000618994236, 0.000000000000, -0.000619232655,
    -0.001238644123, -0.001858353615, -0.002478241920, -0.003098428249, -0.003718733788, -0.004339277744, -0.004960119724, -0.005581140518,
    -0.006202459335, -0.006823956966, -0.007445693016, -0.008067667484, -0.008689820766, -0.009312212467, -0.009934842587, -0.010557651520,
    -0.011180758476, -0.011804044247, -0.012427628040, -0.013051390648, -0.013675332069, -0.014299511909, -0.014923930168, -0.015548527241,
    -0.016173422337, -0.016798496246, -0.017423748970, -0.018049240112, -0.018674969673, -0.019300937653, -0.019927084446, -0.020553469658,
    -0.021180033684, -0.021806895733, -0.022433876991, -0.023061156273, -0.023688614368, -0.024316251278, -0.024944126606, -0.025572240353,
    -0.026200532913, -0.026829063892, -0.027457773685, -0.028086721897, -0.028715848923, -0.029345214367, -0.029974758625, -0.030604541302,
    -0.031234562397, -0.031864762306, -0.032495141029, -0.033125758171, -0.033756554127, -0.034387588501, -0.035018861294, -0.035650253296,
    -0.036281883717, -0.036913752556, -0.037545800209, -0.038178086281, -0.038810491562, -0.039443194866, -0.040076017380, -0.040709137917,
    -0.041342377663, -0.041975855827, -0.042609512806, -0.043243408203, -0.043877482414, -0.044511735439, -0.045146226883, -0.045780897141,
    -0.046415746212, -0.047050774097, -0.047686040401, -0.048321545124, -0.048957169056, -0.049593031406, -0.050229072571, -0.050865292549,
    -0.051501750946, -0.052138388157, -0.052775204182, -0.053412258625, -0.054049432278, -0.054686844349, -0.055324435234, -0.055962264538,
    -0.056600213051, -0.057238399982, -0.057876765728, -0.058515310287, -0.059154093266, -0.059792995453, -0.060432136059, -0.061071455479,
    -0.061710953712, -0.062350630760, -0.062990486622, -0.063630580902, -0.064270794392, -0.064911246300, -0.065551877022, -0.066192686558,
    -0.066833674908, -0.067474842072, -0.068116247654, -0.068757772446, -0.069399535656, -0.070041418076, -0.070683538914, -0.071325838566,
    -0.071968257427, -0.072610914707, -0.073253750801, -0.073896765709, -0.074539959431, -0.075183331966, -0.075826883316, -0.076470613480,
    -0.077114522457, -0.077758610249, -0.078402876854, -0.079047322273, -0.079691946507, -0.080336749554, -0.080981731415, -0.081626832485,
    -0.082272171974, -0.082917690277, -0.083563387394, -0.084209203720, -0.084855258465, -0.085501432419, -0.086147844791, -0.086794376373,
    -0.087441086769, -0.088088035583, -0.088735103607, -0.089382350445, -0.090029716492, -0.090677320957, -0.091325104237, -0.091973006725,
    -0.092621147633, -0.093269407749, -0.093917787075, -0.094566464424, -0.095215201378, -0.095864176750, -0.096513271332, -0.097162544727,
    -0.097811996937, -0.098461627960, -0.099111437798, -0.099761366844, -0.100411474705, -0.101061761379, -0.101712167263, -0.102362811565,
    -0.103013575077, -0.103664517403, -0.104315698147, -0.104966938496, -0.105618357658, -0.106269955635, -0.106921732426, -0.107573628426,
    -0.108225762844, -0.108877956867, -0.109530389309, -0.110182940960, -0.110835671425, -0.111488580704, -0.112141609192, -0.112794876099,
    -0.113448202610, -0.114101707935, -0.114755392075, -0.115409255028, -0.116063296795, -0.116717457771, -0.117371797562, -0.118026256561,
    -0.118680894375, -0.119335711002, -0.119990646839, -0.120645701885, -0.121300995350, -0.121956408024, -0.122611939907, -0.123267710209,
    -0.123923599720, -0.124579608440, -0.125235795975, -0.125892102718, -0.126548647881, -0.127205252647, -0.127862036228, -0.128518998623,
    -0.129176080227, -0.129833400249, -0.130490779877, -0.131148338318, -0.131806015968, -0.132463872433, -0.133121848106, -0.133780062199,
    -0.134438335896, -0.135096788406, -0.135755360126, -0.136414170265, -0.137073040009, -0.137732088566, -0.138391256332, -0.139050662518,
    -0.139710128307, -0.140369713306, -0.141029477119, -0.141689419746, -0.142349541187, -0.143009781837, -0.143670141697, -0.144330620766,
    -0.144991278648, -0.145652055740, -0.146312952042, -0.146974027157, -0.147635281086, -0.148296654224, -0.148958146572, -0.149619817734,
    -0.150281608105, -0.150943517685, -0.151605606079, -0.152267873287, -0.152930200100, -0.153592705727, -0.154255390167, -0.154918134212,
    -0.155581057072, -0.156244099140, -0.156907320023, -0.157570660114, -0.158234119415, -0.158897757530, -0.159561455250, -0.160225391388,
    -0.160889446735, -0.161553561687, -0.162217855453, -0.162882328033, -0.163546860218, -0.164211571217, -0.164876461029, -0.165541410446,
    -0.166206538677, -0.166871786118, -0.167537152767, -0.168202698231, -0.168868362904, -0.169534146786, -0.170200049877, -0.170866131783,
    -0.171532273293, -0.172198593616, -0.172865033150, -0.173531651497, -0.174198389053, -0.174865186214, -0.175532162189, -0.176199316978,
    -0.176866531372, -0.177533924580, -0.178201436996, -0.178869009018, -0.179536819458, -0.180204689503, -0.180872738361, -0.181540846825,
    -0.182209134102, -0.182877540588, -0.183546066284, -0.184214711189, -0.184883534908, -0.185552418232, -0.186221480370, -0.186890661716,
    -0.187559902668, -0.188229382038, -0.188898921013, -0.189568579197, -0.190238356590, -0.190908312798, -0.191578388214, -0.192248523235,
    -0.192918837070, -0.193589210510, -0.194259762764, -0.194930493832, -0.195601284504, -0.196272194386, -0.196943223476, -0.197614312172,
    -0.198285639286, -0.198957026005, -0.199628591537, -0.200300216675, -0.200972020626, -0.201643884182, -0.202315866947, -0.202988028526,
    -0.203660309315, -0.204332649708, -0.205005109310, -0.205677747726, -0.206350505352, -0.207023322582, -0.207696318626, -0.208369374275,
    -0.209042608738, -0.209715902805, -0.210389316082, -0.211062908173, -0.211736559868, -0.212410390377, -0.213084280491, -0.213758289814,
    -0.214432477951, -0.215106725693, -0.215781092644, -0.216455549002, -0.217130184174, -0.217804878950, -0.218479722738, -0.219154685736,
    -0.219829738140, -0.220504909754, -0.221180200577, -0.221855610609, -0.222531110048, -0.223206758499, -0.223882496357, -0.224558383226,
    -0.225234329700, -0.225910425186, -0.226586610079, -0.227262884378, -0.227939307690, -0.228615850210, -0.229292482138, -0.229969263077,
    -0.230646073818, -0.231323093176, -0.232000142336, -0.232677340508, -0.233354657888, -0.234032064676, -0.234709590673, -0.235387206078,
    -0.236064910889, -0.236742764711, -0.237420737743, -0.238098770380, -0.238776952028, -0.239455252886, -0.240133613348, -0.240812093019,
    -0.241490721703, -0.242169409990, -0.242848247290, -0.243527114391, -0.244206160307, -0.244885295630, -0.245564520359, -0.246243864298,
    -0.246923267841, -0.247602820396, -0.248282492161, -0.248962253332, -0.249642103910, -0.250322073698, -0.251002162695, -0.251682341099,
    -0.252362608910, -0.253042995930, -0.253723442554, -0.254404038191, -0.255084723234, -0.255765527487, -0.256446391344, -0.257127404213,
    -0.257808506489, -0.258489698172, -0.259170979261, -0.259852379560, -0.260533869267, -0.261215478182, -0.261897146702, -0.262578964233,
    -0.263260871172, -0.263942837715, -0.264624953270, -0.265307158232, -0.265989482403, -0.266671866179, -0.267354339361, -0.268036931753,
    -0.268719583750, -0.269402414560, -0.270085275173, -0.270768254995, -0.271451354027, -0.272134482861, -0.272817790508, -0.273501127958,
    -0.274184614420, -0.274868160486, -0.275552004576, -0.276246696711, -0.276955842972, -0.277676463127, -0.278406113386, -0.279142975807,
    -0.279885530472, -0.280632615089, -0.281383335590, -0.282136917114, -0.282892853022, -0.283650636673, -0.284409940243, -0.285170495510,
    -0.285932064056, -0.286694467068, -0.287457615137, -0.288221299648, -0.288985580206, -0.289750248194, -0.290515333414, -0.291280776262,
    -0.292046546936, -0.292812615633, -0.293578982353, -0.294345587492, -0.295112460852, -0.295879513025, -0.296646833420, -0.297414392233,
    -0.298182129860, -0.298950135708, -0.299718320370, -0.300486743450, -0.301255315542, -0.302024126053, -0.302793115377, -0.303562343121,
    -0.304331749678, -0.305101364851, -0.305871158838, -0.306641131639, -0.307411372662, -0.308181732893, -0.308952361345, -0.309723138809,
    -0.310494124889, -0.311265289783, -0.312036663294, -0.312808215618, -0.313580006361, -0.314351975918, -0.315124064684, -0.315896451473,
    -0.316668987274, -0.317441672087, -0.318214595318, -0.318987697363, -0.319761008024, -0.320534497499, -0.321308195591, -0.322082072496,
    -0.322856098413, -0.323630332947, -0.324404805899, -0.325179398060, -0.325954228640, -0.326729238033, -0.327504426241, -0.328279823065,
    -0.329055398703, -0.329831123352, -0.330607086420, -0.331383198500, -0.332159548998, -0.332936048508, -0.333712756634, -0.334489613771,
    -0.335266709328, -0.336043953896, -0.336821347475, -0.337598979473, -0.338376790285, -0.339154779911, -0.339932948351, -0.340703547001,
    -0.341460168362, -0.342204123735, -0.342936009169, -0.343656539917, -0.344366520643, -0.345066785812, -0.345758140087, -0.346441298723,
    -0.347117066383, -0.347785979509, -0.348448574543, -0.349105387926, -0.349756926298, -0.350403457880, -0.351045399904, -0.351682960987,
    -0.352316498756, -0.352946251631, -0.353572368622, -0.354195058346, -0.354814529419, -0.355430841446, -0.356044232845, -0.356654793024,
    -0.357262581587, -0.357867747545, -0.358470380306, -0.359070599079, -0.359668403864, -0.360263943672, -0.360857278109, -0.361448466778,
    -0.362037539482, -0.362624615431, -0.363209664822, -0.363792806864, -0.364374041557, -0.364953458309, -0.365531116724, -0.366106957197,
    -0.366681158543, -0.367253661156, -0.367824524641, -0.368393778801, -0.368961453438, -0.369527608156, -0.370092272758, -0.370655417442,
    -0.371217161417, -0.371777445078, -0.372336328030, -0.372893840075, -0.373450040817, -0.374004870653, -0.374558418989, -0.375110656023,
    -0.375661671162, -0.376211434603, -0.376759976149, -0.377307295799, -0.377853453159, -0.378398448229, -0.378942251205, -0.379484951496,
    -0.380026549101, -0.380567044020, -0.381106466055, -0.381644785404, -0.382182061672, -0.382718294859, -0.383253514767, -0.383787691593,
    -0.384320884943, -0.384853094816, -0.385384321213, -0.385914593935, -0.386443912983, -0.386972278357, -0.387499719858, -0.388026237488,
    -0.388551831245, -0.389076471329, -0.389600366354, -0.390123337507, -0.390645444393, -0.391166716814, -0.391687124968, -0.392206668854,
    -0.392725408077, -0.393243283033, -0.393760412931, -0.394276678562, -0.394792169333, -0.395306885242, -0.395820796490, -0.396333962679,
    -0.396846383810, -0.397358000278, -0.397868901491, -0.398379057646, -0.398888468742, -0.399397134781, -0.399905115366, -0.400412350893,
    -0.400918900967, -0.401424735785, -0.401929885149, -0.402434349060, -0.402938157320, -0.403441250324, -0.403943657875, -0.404445439577,
    -0.404946535826, -0.405447006226, -0.405946820974, -0.406445980072, -0.406944513321, -0.407442390919, -0.407939672470, -0.408436328173,
    -0.408932358027, -0.409427791834, -0.409922599792, -0.410416811705, -0.410910427570, -0.411403477192, -0.411895900965, -0.412387788296,
    -0.412879049778, -0.413369774818, -0.413859903812, -0.414349466562, -0.414838492870, -0.415326923132, -0.415814846754, -0.416302174330,
    -0.416788995266, -0.417275249958, -0.417760968208, -0.418246179819, -0.418730825186, -0.419214993715, -0.419698596001, -0.420181691647,
    -0.420664280653, -0.421146333218, -0.421627908945, -0.422108948231, -0.422589510679, -0.423069566488, -0.423549115658, -0.424028217793,
    -0.424506783485, -0.424984872341, -0.425462514162, -0.425939619541, -0.426416277885, -0.426892489195, -0.427368193865, -0.427843451500,
    -0.428318232298, -0.428792566061, -0.429266452789, -0.429739862680, -0.430212795734, -0.430685311556, -0.431157380342, -0.431629002094,
    -0.432100176811, -0.432570904493, -0.433041214943, -0.433511078358, -0.433980494738, -0.434449523687, -0.434918075800, -0.435386240482,
    -0.435853987932, -0.436321288347, -0.436788171530, -0.437254667282, -0.437720745802, -0.438186407089, -0.438651651144, -0.439116477966,
    -0.439580917358, -0.440044969320, -0.440508633852, -0.440971851349, -0.441434711218, -0.441897183657, -0.442359238863, -0.442820936441,
    -0.443282216787, -0.443743109703, -0.444203674793, -0.444663792849, -0.445123583078, -0.445582956076, -0.446041971445, -0.446500629187,
    -0.446958899498, -0.447416782379, -0.447874337435, -0.448331505060, -0.448788315058, -0.449244767427, -0.449700862169, -0.450156599283,
    -0.450611978769, -0.451067000628, -0.451521664858, -0.451975971460, -0.452429950237, -0.452883571386, -0.453336834908, -0.453789770603,
    -0.454242378473, -0.454694598913, -0.455146521330, -0.455598086119, -0.456049323082, -0.456500232220, -0.456950783730, -0.457401037216,
    -0.457850933075, -0.458300501108, -0.458749771118, -0.459198683500, -0.459647268057, -0.460095554590, -0.460543513298, -0.460991144180,
    -0.461438477039, -0.461885482073, -0.462332129478, -0.462778508663, -0.463224560022, -0.463670313358, -0.464115768671, -0.464560896158,
    -0.465005695820, -0.465450197458, -0.465894401073, -0.466338336468, -0.466781944036, -0.467225223780, -0.467668235302, -0.468110918999,
    -0.468553334475, -0.468995451927, -0.469437271357, -0.469878792763, -0.470320016146, -0.470760941505, -0.471201598644, -0.471641957760,
    -0.472082048655, -0.472521811724, -0.472961336374, -0.473400533199, -0.473839461803, -0.474278151989, -0.474716484547, -0.475154578686,
    -0.475592404604, -0.476029932499, -0.476467192173, -0.476904183626, -0.477340877056, -0.477777302265, -0.478213489056, -0.478649377823,
    -0.479084998369, -0.479520380497, -0.479955434799, -0.480390250683, -0.480824828148, -0.481259107590, -0.481693148613, -0.482126891613,
    -0.482560396194, -0.482993602753, -0.483426630497, -0.483859330416, -0.484291791916, -0.484723985195, -0.485155940056, -0.485587626696,
    -0.486019074917, -0.486450254917, -0.486881166697, -0.487311840057, -0.487742304802, -0.488172471523, -0.488602399826, -0.489032089710,
    -0.489461481571, -0.489890694618, -0.490319639444, -0.490748345852, -0.491176784039, -0.491604983807, -0.492032945156, -0.492460697889,
    -0.492888182402, -0.493315428495, -0.493742465973, -0.494169205427, -0.494595766068, -0.495022058487, -0.495448112488, -0.495873928070,
    -0.496299535036, -0.496724903584, -0.497150033712, -0.497574925423, -0.497999608517, -0.498424023390, -0.498848229647, -0.499272227287,
    -0.499695956707, -0.500119447708, -0.500542759895, -0.500965833664, -0.501388669014, -0.501811325550, -0.502233743668, -0.502655923367,
    -0.503077864647, -0.503499567509, -0.503921091557, -0.504342377186, -0.504763484001, -0.505184292793, -0.505604982376, -0.506025373936,
    -0.506445586681, -0.506865620613, -0.507285356522, -0.507704913616, -0.508124232292, -0.508543372154, -0.508962333202, -0.509381055832,
    -0.509799540043, -0.510217785835, -0.510635912418, -0.511053800583, -0.511471390724, -0.511888861656, -0.512306094170, -0.512723147869,
    -0.513139963150, -0.513556599617, -0.513972997665, -0.514389276505, -0.514805316925, -0.515221118927, -0.515636682510, -0.516052126884,
    -0.516467332840, -0.516882300377, -0.517297148705, -0.517711758614, -0.518126130104, -0.518540382385, -0.518954396248, -0.519368171692,
    -0.519781827927, -0.520195245743, -0.520608425140, -0.521021485329, -0.521434307098, -0.521846950054, -0.522259414196, -0.522671699524,
    -0.523083746433, -0.523495614529, -0.523907303810, -0.524318814278, -0.524730086327, -0.525141239166, -0.525552153587, -0.525962889194,
    -0.526373445988, -0.526783823967, -0.527194023132, -0.527603983879, -0.528013765812, -0.528423428535, -0.528832852840, -0.529242098331,
    -0.529651165009, -0.530060052872, -0.530468702316, -0.530877232552, -0.531285583973, -0.531693756580, -0.532101750374, -0.532509565353,
    -0.532917141914, -0.533324599266, -0.533731818199, -0.534138917923, -0.534545779228, -0.534952521324, -0.535359084606, -0.535765469074,
    -0.536171674728, -0.536577701569, -0.536983489990, -0.537389159203, -0.537794649601, -0.538200020790, -0.538605153561, -0.539010107517,
    -0.539414882660, -0.539819538593, -0.540224015713, -0.540628314018, -0.541032433510, -0.541436374187, -0.541840136051, -0.542243719101,
    -0.542647182941, -0.543050467968, -0.543453574181, -0.543856501579, -0.544259250164, -0.544661879539, -0.545064270496, -0.545466542244,
    -0.545868635178, -0.546270608902, -0.546672344208, -0.547073960304, -0.547475457191, -0.547876715660, -0.548277854919, -0.548678755760,
    -0.549079537392, -0.549480199814, -0.549880683422, -0.550280988216, -0.550681114197, -0.551081120968, -0.551480948925, -0.551880598068,
    -0.552280128002, -0.552679419518, -0.553078651428, -0.553477704525, -0.553876519203, -0.554275274277, -0.554673850536, -0.555072247982,
    -0.555470466614, -0.555868566036, -0.556266546249, -0.556664288044, -0.557061910629, -0.557459414005, -0.557856678963, -0.558253884315,
    -0.558650851250, -0.559047758579, -0.559444427490, -0.559840977192, -0.560237407684, -0.560633659363, -0.561029732227, -0.561425685883,
    -0.561821460724, -0.562217116356, -0.562612652779, -0.563007950783, -0.563403189182, -0.563798189163, -0.564193129539, -0.564587831497,
    -0.564982473850, -0.565376937389, -0.565771222115, -0.566165387630, -0.566559433937, -0.566953301430, -0.567346990108, -0.567740559578,
    -0.568134009838, -0.568527281284, -0.568920433521, -0.569313466549, -0.569706320763, -0.570098996162, -0.570491552353, -0.570883989334,
    -0.571276307106, -0.571668446064, -0.572060406208, -0.572452306747, -0.572843968868, -0.573235571384, -0.573626995087, -0.574018299580,
    -0.574409425259, -0.574800431728, -0.575191318989, -0.575582027435, -0.575972676277, -0.576363086700, -0.576753377914, -0.577143609524,
    -0.577533602715, -0.577923536301, -0.578313291073, -0.578702926636, -0.579092383385, -0.579481780529, -0.579870998859, -0.580260038376,
    -0.580649018288, -0.581037819386, -0.581426501274, -0.581815004349, -0.582203447819, -0.582591712475, -0.582979857922, -0.583367824554,
    -0.583755731583, -0.584143459797, -0.584531068802, -0.584918558598, -0.585305869579, -0.585693120956, -0.586080193520, -0.586467146873,
    -0.586853921413, -0.587240576744, -0.587627172470, -0.588013589382, -0.588399887085, -0.588786005974, -0.589172065258, -0.589557945728,
    -0.589943766594, -0.590329408646, -0.590714871883, -0.591100275517, -0.591485500336, -0.591870665550, -0.592255651951, -0.592640519142,
    -0.593025267124, -0.593409895897, -0.593794405460, -0.594178795815, -0.594563007355, -0.594947099686, -0.595331132412, -0.595714986324,
    -0.596098721027, -0.596482336521, -0.596865832806, -0.597249209881, -0.597632408142, -0.598015546799, -0.598398566246, -0.598781406879,
    -0.599164128304, -0.599546790123, -0.599929273129, -0.600311636925, -0.600693881512, -0.601076066494, -0.601458072662, -0.601839959621,
    -0.602221727371, -0.602603375912, -0.602984905243, -0.603366315365, -0.603747546673, -0.604128718376, -0.604509770870, -0.604890704155,
    -0.605271518230, -0.605652213097, -0.606032729149, -0.606413185596, -0.606793522835, -0.607173740864, -0.607553839684, -0.607933819294,
    -0.608313679695, -0.608693420887, -0.609073042870, -0.609452545643,
];

