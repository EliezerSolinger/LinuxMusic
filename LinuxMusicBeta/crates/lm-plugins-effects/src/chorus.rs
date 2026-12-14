//! Chorus / ensemble: a bucket-brigade (BBD) stereo chorus of the early eighties. A few analog delay lines of some
//! milliseconds swept by LFOs, summed with the dry signal; three modes (chorus, ensemble, vibrato).
//!
//! The unit (its rack face: "VESPERINE ST-80 Stereo Ensemble", a chorus box of the early eighties) is the signal path
//! of a bucket-brigade chorus (docs/rack-sound.md), written stage by stage (figures measured at 48 kHz, controls at
//! their defaults unless said):
//! - an op-amp input stage (clipping 18 dB over 0 VU, at the engine's rate so it adds no delay) and a coupling
//!   capacitor at 20 Hz. The dry signal is what comes out of it, stereo as it came;
//! - the wet path is mono, as in the real boxes: the two sides summed, then a one-pole high-pass at 400 Hz (a short
//!   delay in step with the dry cancels the lows, so the lows are left out of the wet: without it the sum at 150 Hz
//!   was 5 dB under the dry), then squeezed 2:1 around 0 VU by the compander, then the line's input stage, which
//!   clips softly (a tape-like shoulder, 9 dB over 0 VU: third harmonic 0.64 % at 0 VU, the second 0.004 %; 2.4 %
//!   at +12 dB, where the output is 1.0 dB under what it would be) and is the "soft grit" of the sound;
//! - three bucket brigades of 256 stages, each with its own two-pole low-pass in front of it and behind it. The
//!   clock that sets a line's delay sets its band: the filters sit at min(11 kHz, 51 / delay in seconds), a 256-stage
//!   line's Nyquist frequency being 128 / delay and the filters 0.4 of it. So the unit is brightest with the shortest
//!   delays and goes dark as MANUAL goes up (5.1 kHz at 10 ms). Each line is read between its samples (Catmull-Rom)
//!   and the filters' and the clipping stage's own delay are taken off the line, so the delay is what MANUAL says;
//! - each line is expanded (1:2 around 0 VU) after its filter, by its own expander. The line's own noise (-66 dBFS
//!   RMS, white) comes in before it, so it breathes with the signal: the wet line's residue under a tone is -63.5 dBFS
//!   at 0 VU (the grit's distortion most of it), -76.7 at -20 dB and -85.6 at -40 dB, and with nothing at the input
//!   the expander shuts the line and only the box's hiss is left. At 1 kHz the line is 1.3 dB under unity. Gain of the
//!   line at 5 kHz / 8 kHz: -1.1 / -2.9 dB for MANUAL up to 4 ms, -12 / -38 dB at 10 ms;
//! - the LFO: a triangle with its corners rounded (65 % triangle, 35 % sine) for chorus and ensemble, so the pitch
//!   changes at a steady rate and turns smoothly; a sine for vibrato. DEPTH sets the sweep from 0 to +-2.8 ms
//!   about MANUAL; RATE the LFO's frequency, 0.1 to 10 Hz;
//! - the modes: CHORUS has two lines, swept in opposite directions (180 degrees), the first mostly to the left and
//!   the second to the right; ENSEMBLE has three lines 120 degrees apart (the left side hears them 65 / 30 / 5 %, the
//!   right 5 / 30 / 65 %), their sweep with a fast shimmer of 5.7 Hz (20 %) on top of the slow one; VIBRATO is one
//!   line, the same on both sides, with no dry signal (the pitch wobbles, nothing is added). SPREAD sets how far apart
//!   the two sides hear the lines (100 %: as above; 0: the same mix on both sides, a mono wet);
//! - the dry is unity and LEVEL is the wet's gain over it (0 to 100 %); in vibrato LEVEL does nothing. At the
//!   defaults a mono source gives a wide stereo (the difference of the sides is 8.3 dB under their sum from 500 Hz to
//!   6 kHz in chorus, 12.3 dB in ensemble) whose mono sum is between 1.6 dB under and 1.1 dB over the dry from 100 Hz
//!   to 8 kHz (1.9 dB under in ensemble): the two lines swept oppositely have combs that do not agree;
//! - the output op-amp stage (18 dB over 0 VU) and the box's floor, a hiss at -92 dBFS.
//!
//! A turn of MANUAL, DEPTH, SPREAD, LEVEL or the mode glides over 30 ms (the mode's lines fade in and out, their LFO
//! phases slide), and the LFO's phase is kept when RATE moves: no click, no zipper.
//!
//! State, version 1: parameters `rate` (0.1-10 Hz, 0.8), `depth` (0-100 %, 50), `level` (0-100 %, 70), `spread` (0-100 %, 100), `manual` (2-10 ms, 4); field `mode` (a choice: `chorus`, `ensemble`, `vibrato`; `chorus`). A change of mode rebuilds
//! the unit, which adopts the old one's lines, filters and glide state, so the lines stay and the new mode's
//! weights and phases glide in over the 30 ms (a test measures the step). The window's live frame:
//! where each line's delay is in its sweep, 0 (shortest) to 1 (longest), -1 for a line not heard now; three
//! little-endian `f32`.

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Compander, Stage, db};
use lm_dsp::noise::White;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, starts_cell};

pub const ID: &str = "chorus";
const KEYS: [&str; 5] = ["rate", "depth", "level", "spread", "manual"];

/// The modes, a choice field of the state (U30)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Chorus,
    Ensemble,
    Vibrato,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Chorus, Mode::Ensemble, Mode::Vibrato];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Chorus => "chorus",
            Mode::Ensemble => "ensemble",
            Mode::Vibrato => "vibrato",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 3] = ["chorus", "ensemble", "vibrato"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.chorus.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:chorus", 1)
            .param(ParamSpec::new("rate", 0.1, 10.0, 0.8).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("depth", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("level", 0.0, 100.0, 70.0).unit("%"))
            .param(ParamSpec::new("spread", 0.0, 100.0, 100.0).unit("%"))
            .param(ParamSpec::new("manual", 2.0, 10.0, 4.0).unit("ms"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Chorus.key())),
    ]
}

/// The sweep at DEPTH 100 %: +- this many seconds about MANUAL
pub const MAX_SWEEP: f32 = 0.0028;
/// The line's soft clipping stage is this far over 0 VU (dB); the line's own noise (before the expander) and the box's
/// hiss (dBFS)
const LINE_HEADROOM: f32 = 9.0;
const LINE_NOISE: f32 = -66.0;
const HISS: f32 = -92.0;
/// The band of a line is min(`BAND_TOP`, `CLOCK_BAND` / delay in seconds): 0.4 of a 256-stage line's Nyquist
const BAND_TOP: f32 = 11_000.0;
const CLOCK_BAND: f32 = 51.0;
/// The shimmer of the ensemble (Hz) and its share of the sweep
const SHIMMER_HZ: f64 = 5.7;
const SHIMMER: f32 = 0.2;
/// The shortest delay the sweep may reach (s), and the memory's length (s)
const SHORTEST: f32 = 0.0003;
const MEMORY_SECONDS: f32 = 0.025;
/// How fast the knobs, the mode and the mix follow their targets
const GLIDE_MS: f32 = 30.0;
/// What the oversampled clipping stage delays the signal by, samples (measured, as in the flanger)
const STAGE_DELAY: f32 = 3.3;
/// The wet path's high-pass (Hz)
const WET_LOW: f32 = 400.0;
const LINES: usize = 3;

/// An op-amp stage, clipping 18 dB over 0 VU: clean to 70 % of it, a hard knee above; at the engine's rate (so
/// it adds no delay to the dry signal)
fn op_amp(frames: &mut [[f32; 2]]) {
    let clip = lm_dsp::character::NOMINAL * db(18.0);
    for frame in frames.iter_mut() {
        for v in frame.iter_mut() {
            *v = Colour::OpAmp.shape(*v / clip) * clip;
        }
    }
}

#[inline]
fn flush(v: f32) -> f32 {
    if v.abs() < 1e-20 { 0.0 } else { v }
}

/// A two-pole low-pass (Butterworth) for each line, its cutoff set from block to block
#[derive(Clone, Copy, Debug, Default)]
struct Filter {
    b: [[f32; 3]; LINES],
    a: [[f32; 2]; LINES],
    z: [[f32; 2]; LINES],
}

impl Filter {
    fn set(&mut self, line: usize, hz: f32, rate: f32) {
        let w = std::f32::consts::TAU * (hz / rate).clamp(1e-4, 0.45);
        let (s, c) = w.sin_cos();
        let alpha = s * std::f32::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        self.b[line] = [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0];
        self.a[line] = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    #[inline]
    fn run(&mut self, x: f32, line: usize) -> f32 {
        let (b, a, z) = (&self.b[line], &self.a[line], &mut self.z[line]);
        let y = b[0] * x + z[0];
        z[0] = flush(b[1] * x - a[0] * y + z[1]);
        z[1] = flush(b[2] * x - a[1] * y);
        y
    }

    fn clear(&mut self) {
        self.z = [[0.0; 2]; LINES];
    }
}

/// A triangle of period 1 in phase (0 at 0, up to 1 at a quarter, down to -1 at three quarters)
#[inline]
fn triangle(phase: f64) -> f32 {
    let p = phase.rem_euclid(1.0) as f32;
    if p < 0.25 {
        4.0 * p
    } else if p < 0.75 {
        2.0 - 4.0 * p
    } else {
        4.0 * p - 4.0
    }
}

/// What a mode asks of the lines: how each side hears each line, the lines' phases in the sweep (radians), the share
/// of the shimmer, whether the LFO is a sine, and the dry and the wet gains for a LEVEL
struct Voicing {
    left: [f32; LINES],
    right: [f32; LINES],
    offset: [f32; LINES],
    shimmer: f32,
    sine: f32,
    dry: f32,
    wet: f32,
}

fn voicing(mode: Mode, spread: f32, level: f32) -> Voicing {
    use std::f32::consts::{PI, TAU};
    let (dry, wet) = (1.0, level);
    match mode {
        Mode::Chorus => Voicing {
            left: [(1.0 + spread) / 2.0, (1.0 - spread) / 2.0, 0.0],
            right: [(1.0 - spread) / 2.0, (1.0 + spread) / 2.0, 0.0],
            offset: [0.0, PI, 0.0],
            shimmer: 0.0,
            sine: 0.0,
            dry,
            wet,
        },
        Mode::Ensemble => {
            let pan = [0.65, 0.30, 0.05];
            let mut left = [0.0; LINES];
            let mut right = [0.0; LINES];
            for (k, p) in pan.iter().enumerate() {
                left[k] = (1.0 - spread) / 3.0 + spread * p;
                right[k] = (1.0 - spread) / 3.0 + spread * pan[LINES - 1 - k];
            }
            Voicing { left, right, offset: [0.0, TAU / 3.0, 2.0 * TAU / 3.0], shimmer: SHIMMER, sine: 0.0, dry, wet }
        }
        Mode::Vibrato => Voicing {
            left: [1.0, 0.0, 0.0],
            right: [1.0, 0.0, 0.0],
            offset: [0.0; LINES],
            shimmer: 0.0,
            sine: 1.0,
            dry: 0.0,
            wet: 1.0,
        },
    }
}

/// What glides to its target over the 30 ms: everything the knobs and the mode set
#[derive(Clone, Copy, Debug, Default)]
struct Glide {
    manual: f32,
    sweep: f32,
    left: [f32; LINES],
    right: [f32; LINES],
    offset: [f32; LINES],
    shimmer: f32,
    sine: f32,
    dry: f32,
    wet: f32,
}

struct Chorus {
    knobs: Knobs<5>,
    mode: Mode,
    rate: f32,
    memory: Vec<[f32; LINES]>,
    write: usize,
    now: Glide,
    /// The LFO's phase and the shimmer's, in cycles
    phase: f64,
    shimmer_phase: f64,
    coupling: Band,
    /// The wet path's high-pass (one pole): its memory
    wet_low: f32,
    clip: Stage,
    /// The compander's compressor works on the mono wet input (`line` 0 and 1 expand through `expand_a`, the third
    /// line through `expand_b`)
    compress: Compander,
    expand_a: Compander,
    expand_b: Compander,
    before: Filter,
    after: Filter,
    line_noise: [White; LINES],
    hiss: White,
    /// Where each line is in its sweep, for the live frame
    shown: [f32; LINES],
    /// What each line's filters and stage take off the delay, worked out at each grid cell's start and kept for the
    /// pieces that go on with the cell (the host's blocks end where they like)
    take: [f32; LINES],
}

impl Chorus {
    fn new(knobs: Knobs<5>, mode: Mode, rate: f32, seed: u64) -> Self {
        let mut me = Self {
            knobs,
            mode,
            rate,
            memory: vec![[0.0; LINES]; (MEMORY_SECONDS * rate) as usize + 16],
            write: 0,
            now: Glide::default(),
            phase: 0.0,
            shimmer_phase: 0.0,
            coupling: Band::new(20.0, rate, rate),
            wet_low: 0.0,
            clip: Stage::new(Colour::Tape, LINE_HEADROOM, rate),
            compress: Compander::new(rate),
            expand_a: Compander::new(rate),
            expand_b: Compander::new(rate),
            before: Filter::default(),
            after: Filter::default(),
            line_noise: [White::new(seed), White::new(seed ^ 0x9e37_79b9), White::new(seed ^ 0x7f4a_7c15)],
            hiss: White::new(seed ^ 0x51ed_270b),
            shown: [-1.0; LINES],
            take: [0.0; LINES],
        };
        me.now = me.target();
        me
    }

    /// Where the knobs ask everything to be
    fn target(&self) -> Glide {
        let k = &self.knobs;
        let v = voicing(self.mode, k.get(3).clamp(0.0, 100.0) / 100.0, k.get(2).clamp(0.0, 100.0) / 100.0);
        Glide {
            manual: k.get(4).clamp(2.0, 10.0) * 0.001 * self.rate,
            sweep: k.get(1).clamp(0.0, 100.0) / 100.0 * MAX_SWEEP * self.rate,
            left: v.left,
            right: v.right,
            offset: v.offset,
            shimmer: v.shimmer,
            sine: v.sine,
            dry: v.dry,
            wet: v.wet,
        }
    }

    /// What was written `delay` samples ago (1 or more) in line `line`, read between the memory's samples (Catmull-Rom)
    #[inline]
    fn read(&self, delay: f32, line: usize) -> f32 {
        let n = self.memory.len();
        let whole = delay.floor();
        let t = delay - whole;
        let age = whole as usize;
        let at = |back: usize| self.memory[(self.write + 2 * n - age - back + 1) % n][line];
        let (p0, p1, p2, p3) = (at(0), at(1), at(2), at(3));
        p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
    }

    /// Line `line`'s sweep position now, -1 to 1
    #[inline]
    fn lfo(&self, line: usize) -> f32 {
        let g = &self.now;
        let p = self.phase + f64::from(g.offset[line]) / std::f64::consts::TAU;
        let slow = (1.0 - g.sine) * (0.65 * triangle(p) + 0.35 * (p * std::f64::consts::TAU).sin() as f32)
            + g.sine * (p * std::f64::consts::TAU).sin() as f32;
        let fast = ((self.shimmer_phase + f64::from(g.offset[line]) / std::f64::consts::TAU) * std::f64::consts::TAU)
            .sin() as f32;
        (1.0 - g.shimmer) * slow + g.shimmer * fast
    }
}

impl Effect for Chorus {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let to = self.target();
        let hz = self.knobs.get(0).clamp(0.1, 10.0);

        op_amp(frames);
        self.coupling.process(frames);

        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * self.rate)).exp();
        let step = f64::from(hz) / f64::from(self.rate);
        let shimmer_step = SHIMMER_HZ / f64::from(self.rate);
        let longest = self.memory.len() as f32 - 8.0;
        let (line_noise, hiss) = (db(LINE_NOISE), db(HISS));
        let wet_hp = 1.0 - (-std::f32::consts::TAU * WET_LOW / self.rate).exp();

        // The band follows each line's delay (the clock), and the filters' and the stage's own delay come off the line
        let mut take = self.take;
        for (line, take) in take.iter_mut().enumerate().filter(|_| starts_cell()) {
            let samples = (self.now.manual + self.now.sweep * self.lfo(line)).max(SHORTEST * self.rate);
            let band = (CLOCK_BAND * self.rate / samples).min(BAND_TOP).min(self.rate * 0.45);
            self.before.set(line, band, self.rate);
            self.after.set(line, band, self.rate);
            // (the group delay of a two-pole Butterworth at low frequencies: sqrt 2 / w, twice)
            *take = 2.0 * std::f32::consts::SQRT_2 * self.rate / (std::f32::consts::TAU * band) + STAGE_DELAY;
        }
        self.take = take;

        for frame in frames.iter_mut() {
            let g = &mut self.now;
            g.manual += (to.manual - g.manual) * glide;
            g.sweep += (to.sweep - g.sweep) * glide;
            g.shimmer += (to.shimmer - g.shimmer) * glide;
            g.sine += (to.sine - g.sine) * glide;
            g.dry += (to.dry - g.dry) * glide;
            g.wet += (to.wet - g.wet) * glide;
            for k in 0..LINES {
                g.left[k] += (to.left[k] - g.left[k]) * glide;
                g.right[k] += (to.right[k] - g.right[k]) * glide;
                g.offset[k] += (to.offset[k] - g.offset[k]) * glide;
            }
            let lfo = [self.lfo(0), self.lfo(1), self.lfo(2)];
            self.phase = (self.phase + step).rem_euclid(1.0);
            self.shimmer_phase = (self.shimmer_phase + shimmer_step).rem_euclid(1.0);

            // the wet path's input: the two sides' mean, compressed, and the line's input stage
            let mean = 0.5 * (frame[0] + frame[1]);
            // (the wet's high-pass: a short delay in step with the dry cancels the lows, so the lows are left out)
            self.wet_low = flush(self.wet_low + (mean - self.wet_low) * wet_hp);
            let mean = mean - self.wet_low;
            let mut one = [[mean, mean]];
            self.compress.compress(&mut one);
            self.clip.process(&mut one, 1.0);
            let input = one[0][0];

            self.write = (self.write + 1) % self.memory.len();
            let mut y = [0.0f32; LINES];
            for (line, y) in y.iter_mut().enumerate() {
                let x = self.before.run(input, line);
                self.memory[self.write][line] = x;
                let d = (self.now.manual + self.now.sweep * lfo[line]).max(SHORTEST * self.rate) - take[line];
                let read = self.read(d.clamp(1.0, longest), line);
                *y = self.after.run(read, line) + self.line_noise[line].next() * line_noise;
            }
            let mut a = [[y[0], y[1]]];
            let mut b = [[y[2], 0.0]];
            self.expand_a.expand(&mut a);
            self.expand_b.expand(&mut b);
            let y = [a[0][0], a[0][1], b[0][0]];

            let g = &self.now;
            let mut wet = [0.0f32; 2];
            for (k, y) in y.iter().enumerate() {
                wet[0] += g.left[k] * y;
                wet[1] += g.right[k] * y;
            }
            frame[0] = g.dry * frame[0] + g.wet * wet[0];
            frame[1] = g.dry * frame[1] + g.wet * wet[1];
            for (k, shown) in self.shown.iter_mut().enumerate() {
                *shown = if g.left[k].max(g.right[k]) > 0.02 { 0.5 + 0.5 * lfo[k] } else { -1.0 };
            }
        }
        op_amp(frames);
        for frame in frames.iter_mut() {
            frame[0] += self.hiss.next() * hiss;
            frame[1] += self.hiss.next() * hiss;
        }
    }

    fn reset(&mut self) {
        self.memory.fill([0.0; LINES]);
        self.coupling.reset();
        self.wet_low = 0.0;
        self.clip.reset();
        self.compress.reset();
        self.expand_a.reset();
        self.expand_b.reset();
        self.before.clear();
        self.after.clear();
        self.phase = 0.0;
        self.shimmer_phase = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.memory.len() != self.memory.len() {
            return false;
        }
        std::mem::swap(&mut self.memory, &mut old.memory);
        std::mem::swap(&mut self.coupling, &mut old.coupling);
        self.wet_low = old.wet_low;
        std::mem::swap(&mut self.clip, &mut old.clip);
        std::mem::swap(&mut self.compress, &mut old.compress);
        std::mem::swap(&mut self.expand_a, &mut old.expand_a);
        std::mem::swap(&mut self.expand_b, &mut old.expand_b);
        std::mem::swap(&mut self.before, &mut old.before);
        std::mem::swap(&mut self.after, &mut old.after);
        std::mem::swap(&mut self.line_noise, &mut old.line_noise);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        (self.write, self.now, self.phase, self.shimmer_phase) = (old.write, old.now, old.phase, old.shimmer_phase);
        self.take = old.take;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0xc4_07a5_e011u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Chorus::new(knobs, mode, rate, seed))
    })
}
