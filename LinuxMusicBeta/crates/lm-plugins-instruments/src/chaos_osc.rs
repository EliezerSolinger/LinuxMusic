//! Chaos oscillator (`chaososc`): the sound of a Lorenz attractor or of a Rössler attractor, one instrument with a mode.
//!
//! The DSP is a port of the CAPS "Lorenz" and "Roessler" LADSPA plugins (`caps/Lorenz.cc`, `caps/Roessler.cc`,
//! `caps/dsp/Lorenz.h`, `caps/dsp/Roessler.h`), copyright 2002-11 Tim Goetze <tim@quitte.de>, GPL-2.0-or-later (ported
//! to Rust; distributed under the program's GPL-2.0-or-later). The integration is the original's: an explicit Euler
//! step of the attractor's ODE per sample, the three coordinates mixed by the `x`, `y` and `z` gains and written with
//! the `volume` gain, which glides geometrically across each block as the original's does. The A/B against the
//! original's compiled plugin is bit-exact (`tests/chaos_osc.rs`). The original is compiled for arm64 with `-O2`, where
//! the compiler fuses a multiply and an add inside one expression; the port fuses the same ones (`f64::mul_add` at the
//! same spots), which is what makes the chaotic orbits agree to the last bit. The start: the plugin's `frandom()`
//! draws, here from the node's generator, and the single-precision `h = .001` of the Rössler warm-up.
//!
//! What is ours:
//! - The attractor's step follows the note. A chaotic orbit has no pitch, but its time scale does: each step moves the
//!   orbit by a fixed share of a period, so the output's zero-crossing rate is proportional to the step. The step is
//!   set from the note's frequency (times `speed`) so that the crossing rate is the note's frequency (see
//!   [`step_for_hz`]). The Euler integration is unstable above a step of 0.05 (Lorenz), so a sample whose step is larger
//!   takes micro-steps of at most 0.01: the highest notes (about 2.6 kHz Rössler, 4.9 kHz Lorenz) are the ceiling.
//! - The velocity is the level; a held note keeps its orbit.
//! - The `drone` switch: a note ignores its note-off and sounds until its voice is taken (its release is an hour).
//! - The default `y` is Rössler's 0.5 (the Lorenz original's is 0; the A/B sets the originals' values explicitly).
//! - A state that leaves the finite numbers restarts its orbit near the origin (the original runs on into NaN).
//! - The window's phase portrait: the last points of the sounding orbits, kept by the synth in atomics.
//!
//! State, version 1: the choice field `mode` (`lorenz`, `rossler`, default `lorenz`), parameters `speed` (0.25–4,
//! log, 1), `x` (0–1, 1), `y` (0–1, 0.5), `z` (0–1, 0), `volume` (0–1, 0.5) and `drone` (a switch, off), and the
//! instrument functions.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use lm_base::Result;
use lm_plugin::instrument::{GRID, Instrument, NoteStart, Synth, add_instrument_functions};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::{Processor, Rng};
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::stereo_out;

pub const ID: &str = "chaososc";
/// Voices sounding at once
pub const VOICES: usize = 16;
/// The window's phase portrait: points of the trail
pub const VIEW_POINTS: usize = 256;
/// The note's release when the drone is off, ms
const RELEASE_MS: f32 = 30.0;
/// The release of a drone: far beyond any note (the note ignores its note-off)
const DRONE_RELEASE_MS: f32 = 3_600_000.0;
/// The largest micro-step of the Euler integration: the Lorenz orbit blows up with a step of 0.05 (and the Rössler one
/// is inaccurate beyond it). A sample whose step is larger is integrated in micro-steps of at most this size, so a
/// step up to `SUBSTEP_MAX * MAX_SUBSTEPS` moves the orbit as one step does and stays stable; below it, one step
pub const SUBSTEP_MAX: f64 = 0.01;
/// The most micro-steps a sample takes (the highest note's step: see [`step_for_hz`])
pub const MAX_SUBSTEPS: usize = 32;

/// The micro-steps a sample of step `h` takes
fn substeps(h: f64) -> usize {
    ((h / SUBSTEP_MAX).ceil() as usize).clamp(1, MAX_SUBSTEPS)
}

/// The attractor of the mode
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Lorenz,
    Rossler,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Lorenz, Mode::Rossler];

    pub const fn key(self) -> &'static str {
        match self {
            Mode::Lorenz => "lorenz",
            Mode::Rossler => "rossler",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 2] = ["lorenz", "rossler"];

/// The Lorenz attractor (CAPS `dsp/Lorenz.h`)
#[derive(Clone, Copy, Debug)]
pub struct Lorenz {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    i: usize,
}

const LORENZ_A: f64 = 10.0;
const LORENZ_B: f64 = 28.0;
const LORENZ_C: f64 = 8.0 / 3.0;

impl Lorenz {
    /// A placeholder, to be initialised by [`Lorenz::init`]
    fn blank() -> Self {
        Self { x: [0.0; 2], y: [0.0; 2], z: [0.0; 2], h: 0.001, i: 0 }
    }

    /// The original's `init(h = .001, seed)`: `seed` is `0.1 * frandom()`, `jitter` the next `frandom()`; the orbit is
    /// run for 10000 to 20000 steps (in proportion to the seed) to a stable state
    pub fn init(seed: f64, jitter: f64) -> Self {
        let mut s = Self::blank();
        s.i = 0;
        s.x[0] = 0.1 + seed - jitter * 0.1;
        s.y[0] = 0.0;
        s.z[0] = 0.0;
        // (progress with the small step first)
        s.h = 0.001;
        let n = 10000 + ((10000.0 * seed) as i32).min(10000);
        for _ in 0..n {
            s.step();
        }
        s.h = 0.001;
        s
    }

    fn step(&mut self) {
        let j = self.i ^ 1;
        let i = self.i;
        let (x, y, z) = (self.x[i], self.y[i], self.z[i]);
        // (the original's operations as the arm64 compiler fuses them within each expression)
        self.x[j] = (self.h * LORENZ_A).mul_add(y - x, x);
        self.y[j] = self.h.mul_add(x.mul_add(LORENZ_B - z, -y), y);
        self.z[j] = self.h.mul_add(x.mul_add(y, -(LORENZ_C * z)), z);
        self.i = j;
    }

    /// The state's raw coordinates (x, y, z)
    fn raw(&self) -> (f64, f64, f64) {
        (self.x[self.i], self.y[self.i], self.z[self.i])
    }

    /// Starts the orbit again near its origin (a state that left the finite numbers)
    fn recover(&mut self) {
        self.x = [0.1, 0.1];
        self.y = [0.0, 0.0];
        self.z = [0.0, 0.0];
        self.i = 0;
    }
}

/// The Rössler attractor (CAPS `dsp/Roessler.h`)
#[derive(Clone, Copy, Debug)]
pub struct Rossler {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    i: usize,
}

const ROSSLER_A: f64 = 0.2;
const ROSSLER_B: f64 = 0.2;
const ROSSLER_C: f64 = 5.7;

impl Rossler {
    fn blank() -> Self {
        Self { x: [0.0; 2], y: [0.0; 2], z: [0.0; 2], h: 0.001, i: 0 }
    }

    /// The original's `init(h = .001, seed)`: `seed` is the `frandom()`; 5000 steps to a stable state. The step is the
    /// plugin's single-precision `h = .001` widened to double (the original passes its float member), as the original
    /// runs the warm-up with it
    pub fn init(seed: f64) -> Self {
        let mut s = Self::blank();
        s.i = 0;
        s.x[0] = 0.0001 + 0.0001 * seed;
        s.y[0] = 0.0001;
        s.z[0] = 0.0001;
        s.h = f64::from(0.001f32);
        for _ in 0..5000 {
            s.step();
        }
        s.h = f64::from(0.001f32);
        s
    }

    fn step(&mut self) {
        let j = self.i ^ 1;
        let i = self.i;
        let (x, y, z) = (self.x[i], self.y[i], self.z[i]);
        // (the original's operations as the arm64 compiler fuses them within each expression)
        self.x[j] = self.h.mul_add(-y - z, x);
        self.y[j] = self.h.mul_add(ROSSLER_A.mul_add(y, x), y);
        self.z[j] = self.h.mul_add(z.mul_add(x - ROSSLER_C, ROSSLER_B), z);
        self.i = j;
    }

    fn raw(&self) -> (f64, f64, f64) {
        (self.x[self.i], self.y[self.i], self.z[self.i])
    }

    fn recover(&mut self) {
        self.x = [0.1, 0.1];
        self.y = [0.0, 0.0];
        self.z = [0.0, 0.0];
        self.i = 0;
    }
}

/// The step the original's `h` port gives: `rate` is the port's value (0 to 1)
pub fn port_step(mode: Mode, rate: f32) -> f64 {
    let r = f64::from(rate);
    match mode {
        Mode::Lorenz => (r * 0.015).max(0.0000001),
        Mode::Rossler => (r * 0.096).max(0.000001),
    }
}

/// Zero crossings of the output per step and per sample: the crossing rate of the output is this times the step times
/// the sample rate. Calibrated on the default mix at 48 kHz, so that the output's crossing rate is the note's frequency
/// (checked from 110 Hz to 1.8 kHz in `tests/chaos_osc.rs`): the Lorenz orbit at 0.64 (its rate differs by about ±50
/// cents from one orbit to another, as the lobes it spends its time in do), the Rössler one at 0.34
pub fn crossings_per_step(mode: Mode) -> f64 {
    match mode {
        Mode::Lorenz => 0.64,
        Mode::Rossler => 0.34,
    }
}

/// The step that makes the output cross zero `hz` times a second, as a frequency (two crossings a cycle), clamped to
/// the largest step the sub-stepping takes
pub fn step_for_hz(mode: Mode, hz: f64, sample_rate: f64) -> f64 {
    let crossings_per_sample = crossings_per_step(mode) * sample_rate;
    (2.0 * hz / crossings_per_sample).clamp(1.0e-6, SUBSTEP_MAX * MAX_SUBSTEPS as f64)
}

/// One note's attractor and its volume ramp: the original's `run`, block by block
#[derive(Clone, Copy, Debug)]
pub struct Source {
    mode: Mode,
    lorenz: Lorenz,
    rossler: Rossler,
    gain: f32,
    /// The level the gain is gliding to, the factor of each sample's step and the steps left
    target: f32,
    ratio: f64,
    left: u32,
}

/// Samples a change of level takes (the original glided over each block; here the same glide for any block size)
const LEVEL_GLIDE: u32 = 32;

impl Source {
    /// A source at its initial state. `draws` are the two `frandom()` values the original draws at its start, in
    /// order, as f32 numbers in [0, 1]
    pub fn new(mode: Mode, volume: f32, draws: [f32; 2]) -> Self {
        let mut s = Self { mode, lorenz: Lorenz::blank(), rossler: Rossler::blank(), gain: volume, target: volume, ratio: 1.0, left: 0 };
        match mode {
            Mode::Lorenz => s.lorenz = Lorenz::init(0.1 * f64::from(draws[0]), f64::from(draws[1])),
            Mode::Rossler => s.rossler = Rossler::init(f64::from(draws[0])),
        }
        s
    }

    /// Writes `out.len()` samples: the step `h` of the attractor (see [`port_step`]), the coordinates' gains `mix` (x,
    /// y, z: the original's ports 1 to 3), the level `volume` the block ends at, and the orbit's point after each sample
    /// (normalised to about ±1, for the window) into `view`, of the same length
    pub fn render(&mut self, h: f64, mix: [f32; 3], volume: f32, out: &mut [f32], view: &mut [[f32; 2]]) {
        let n = out.len();
        if n == 0 {
            return;
        }
        // the geometric glide to a new level (the original's pow over the block): over a fixed number of samples,
        // carried from one call to the next, so that the output is the same wherever the calls are cut
        if volume != self.target {
            self.target = volume;
            if self.gain > 0.0 {
                self.ratio = f64::from(volume / self.gain).powf(1.0 / f64::from(LEVEL_GLIDE));
                self.left = LEVEL_GLIDE;
            } else {
                // (the original divides by zero here: the level jumps)
                self.gain = volume;
                self.left = 0;
            }
        }
        match self.mode {
            Mode::Lorenz => {
                let subs = substeps(h);
                self.lorenz.h = h / subs as f64;
                let (sx, sy, sz) = (mix[0], mix[1], mix[2]);
                for i in 0..n {
                    for _ in 0..subs {
                        self.lorenz.step();
                    }
                    let (rx, ry, rz) = self.lorenz.raw();
                    let (gx, gy, gz) = (0.024 * (rx - 0.172), 0.018 * (ry - 0.172), 0.019 * (rz - 25.43));
                    let t = f64::from(sx) * gx;
                    let t = f64::from(sy).mul_add(gy, t);
                    let mut x = f64::from(sz).mul_add(gz, t) as f32;
                    if !x.is_finite() {
                        self.lorenz.recover();
                        x = 0.0;
                    }
                    out[i] = self.gain * x;
                    view[i] = [(rx / 22.0) as f32, ((rz - 25.0) / 27.0) as f32];
                    self.glide_level();
                }
            }
            Mode::Rossler => {
                let subs = substeps(h);
                self.rossler.h = h / subs as f64;
                // (the original scales the three gains in single precision, then uses them in double)
                let sx = (0.043 * f64::from(mix[0])) as f32;
                let sy = (0.051 * f64::from(mix[1])) as f32;
                let sz = (0.018 * f64::from(mix[2])) as f32;
                for i in 0..n {
                    for _ in 0..subs {
                        self.rossler.step();
                    }
                    let (rx, ry, rz) = self.rossler.raw();
                    let t = f64::from(sx) * (rx - 0.515);
                    let t = f64::from(sy).mul_add(ry + 2.577, t);
                    let mut x = f64::from(sz).mul_add(rz - 2.578, t) as f32;
                    if !x.is_finite() {
                        self.rossler.recover();
                        x = 0.0;
                    }
                    out[i] = self.gain * x;
                    view[i] = [(rx / 12.0) as f32, (ry / 12.0) as f32];
                    self.glide_level();
                }
            }
        }
    }

    /// One sample's step of the glide to the level
    fn glide_level(&mut self) {
        if self.left > 0 {
            self.left -= 1;
            self.gain = if self.left == 0 { self.target } else { (f64::from(self.gain) * self.ratio) as f32 };
        }
    }
}

/// The window's trail: the last [`VIEW_POINTS`] orbit points of the sounding notes, written by the audio thread
/// (atomics: no lock, no allocation) and read by the window's frame
#[derive(Debug)]
pub struct Scope {
    points: Box<[AtomicU32]>,
    at: AtomicUsize,
}

impl Scope {
    fn new() -> Self {
        let nan = f32::NAN.to_bits();
        Self { points: (0..2 * VIEW_POINTS).map(|_| AtomicU32::new(nan)).collect(), at: AtomicUsize::new(0) }
    }

    fn push(&self, p: [f32; 2]) {
        let k = self.at.fetch_add(1, Ordering::Relaxed) % VIEW_POINTS;
        self.points[2 * k].store(p[0].to_bits(), Ordering::Relaxed);
        self.points[2 * k + 1].store(p[1].to_bits(), Ordering::Relaxed);
    }

    /// The trail, oldest first, as `VIEW_POINTS` pairs of little-endian f32
    fn read(&self, frame: &mut [u8]) {
        let at = self.at.load(Ordering::Relaxed);
        for k in 0..VIEW_POINTS {
            let i = (at + k) % VIEW_POINTS;
            for c in 0..2 {
                let bits = self.points[2 * i + c].load(Ordering::Relaxed);
                let at_byte = (2 * k + c) * 4;
                frame[at_byte..at_byte + 4].copy_from_slice(&bits.to_le_bytes());
            }
        }
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.chaososc.name",
    kind: PluginKind::Instrument,
    schemas,
    ports: stereo_out,
    velocity: Velocity::Level,
    display: Some(DisplaySpec { bytes: 2 * VIEW_POINTS * 4 }),
    build,
    tests: TestHints { voices: VOICES, ..TestHints::new() },
};

/// Parameter keys, in the synth's order
const KEYS: [&str; 6] = ["speed", "x", "y", "z", "volume", "drone"];

fn schemas() -> Vec<NodeSchema> {
    let p = ParamSpec::new;
    let s = NodeSchema::new("plugin:chaososc", 1)
        .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Lorenz.key()))
        .param(p(KEYS[0], 0.25, 4.0, 1.0).scale(Scale::Log))
        .param(p(KEYS[1], 0.0, 1.0, 1.0))
        .param(p(KEYS[2], 0.0, 1.0, 0.5))
        .param(p(KEYS[3], 0.0, 1.0, 0.0))
        .param(p(KEYS[4], 0.0, 1.0, 0.5))
        .param(p(KEYS[5], 0.0, 1.0, 0.0).scale(Scale::Stepped));
    vec![add_instrument_functions(s)]
}

#[derive(Clone, Debug)]
pub struct ChaosOsc {
    rate: f32,
    mode: Mode,
    speed: f32,
    mix: [f32; 3],
    volume: f32,
    drone: bool,
    scope: Arc<Scope>,
}

/// One note: its attractor
#[derive(Clone, Debug)]
pub struct Voice {
    source: Source,
}

impl ChaosOsc {
    fn step(&self, freq: f32) -> f64 {
        step_for_hz(self.mode, f64::from(freq * self.speed), f64::from(self.rate))
    }
}

/// A `frandom()` draw in [0, 1) from the node's generator (f32, as the original's)
fn draw(rng: &mut Rng) -> f32 {
    let v = (rng.next_u64() >> 40) as f32;
    v / (1u64 << 24) as f32
}

impl Synth for ChaosOsc {
    const OWN_ENVELOPES: bool = true;
    type Voice = Voice;
    const PARAMS: usize = 6;

    fn voice(&self) -> Voice {
        Voice { source: Source::new(self.mode, self.volume, [0.5, 0.5]) }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => self.speed = value,
            1 => self.mix[0] = value,
            2 => self.mix[1] = value,
            3 => self.mix[2] = value,
            4 => self.volume = value,
            5 => self.drone = value >= 0.5,
            _ => {}
        }
    }

    fn start(&self, voice: &mut Voice, _note: &NoteStart, rng: &mut Rng) {
        let draws = [draw(rng), draw(rng)];
        voice.source = Source::new(self.mode, self.volume, draws);
    }

    fn render(&self, voice: &mut Voice, freq: f32, left: &mut [f32], right: &mut [f32]) {
        let h = self.step(freq);
        let mut mono = [0.0f32; GRID];
        let mut view = [[0.0f32; 2]; GRID];
        let mut at = 0;
        while at < left.len() {
            let n = (left.len() - at).min(GRID);
            voice.source.render(h, self.mix, self.volume, &mut mono[..n], &mut view[..n]);
            for i in 0..n {
                left[at + i] = mono[i];
                right[at + i] = mono[i];
                self.scope.push(view[i]);
            }
            at += n;
        }
    }

    fn release_ms(&self) -> f32 {
        if self.drone { DRONE_RELEASE_MS } else { RELEASE_MS }
    }

    fn display(&self, frame: &mut [u8]) {
        self.scope.read(frame);
    }

    fn copies_voices(&self) -> bool {
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let mode = s.choice("mode", Mode::from_key)?;
    let mut knobs = [0.0f32; 6];
    for (k, key) in knobs.iter_mut().zip(KEYS) {
        *k = s.param_f32(key)?;
    }
    let synth = ChaosOsc {
        rate: cx.spec.sample_rate as f32,
        mode,
        speed: knobs[0],
        mix: [knobs[1], knobs[2], knobs[3]],
        volume: knobs[4],
        drone: knobs[5] >= 0.5,
        scope: Arc::new(Scope::new()),
    };
    let params = &DESCRIPTOR.schema().params;
    Ok(Box::new(Instrument::new(synth, &s, params, &cx.spec, cx.resources, VOICES)?))
}
