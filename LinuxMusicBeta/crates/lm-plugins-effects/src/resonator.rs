//! Comb and Allpass Resonator: a comb filter or an allpass delay line, tuned to a note, with a feedback or a decay, and
//! a detuned right side (a stereo pair). Ported from the swh-plugins LADSPA set (Steve Harris's `comb_1190.c`, Andy
//! Wingo's `comb_1887.c` and `allpass_1895.c`, from their `.xml` descriptions; the sources in the legacy tree at
//! `legado/plugins/LadspaEffect/swh/ladspa/`, the same algorithm line by line where it matters).
//!
//! The seven modes, one per plugin of the set (the mode is a choice field, `mode`):
//!  - `combFilter`: `comb` (1190), the feedback comb of Steve Harris: a line of 16384 frames read at a fractional
//!    offset (cubic interpolation), the offset gliding over the piece when the note changes; output (input + read) / 2,
//!    the line written with input + feedback * read.
//!  - `combCubic`, `combLinear`, `combNoninterp`: `comb_c`, `comb_l`, `comb_n` (1888, 1887, 1889): Andy Wingo's comb
//!    delay line, cubic spline, linear or no interpolation; output = read, the line written with read * decay-feedback
//!    + input. The feedback is the RT60 law of the original: exp(-ln(1000) * delay / decay).
//!  - `allpassCubic`, `allpassLinear`, `allpassNoninterp`: `allpass_c`, `allpass_l`, `allpass_n` (1897, 1896, 1895): the
//!    same delay line with the allpass structure: written = read * feedback + input, output = read - feedback * written.
//!
//! Signal path, per channel: the input (the note's tuning, from the knob or, with FOLLOW, from the last note the track
//! plays) goes into the line, the line gives the output. The delay of a line is 1 / frequency (the note's period), and
//! the line's buffer holds one second, the original's default maximum delay (its buffer is a power of two, the delay
//! clamped to at least one frame). The comb filter's offset is the rate over the frequency. The right side is tuned by
//! SPREAD cents more than the left (DETUNE applies to both): a mono channel leaves SPREAD at rest (`MONO_REST`).
//!
//! The notes: the effect has a MIDI input (`Effect::MIDI`); with FOLLOW on, the last note started on the track tunes both
//! sides (its key, plus DETUNE and SPREAD), and the note's end lets the knob's note come back. With FOLLOW off the knob
//! alone tunes it.
//!
//! Defaults, departures from the original's: the note knob takes the range of the comb's Hz control (16 to 640 Hz is
//! MIDI 12 to 75 in equal temperament, stepped in semitones) and defaults to A3 (220 Hz); DECAY (the lines' time to fall
//! 60 dB, negative for an inverting feedback, as the original's) defaults to 0.5 s, not the original's 0: at 0 the
//! lines' feedback is zero, a plain delay line that is no resonator (and an allpass that does nothing). The comb's
//! FB keeps the original's 0 (it is audible: the comb's notches). The DECAY and the FB each act only on their own
//! modes (the face says so).
//!
//! Defects of the original, not kept:
//!  - `allpass_l`'s constant-delay loop advances the write pointer twice a frame (`write_phase++` in the store and again
//!    after it), so it writes every other slot and reads a line that is not its own. Its A/B is against the same source
//!    with that one line removed (built with the original's flags, `-O3 -funroll-loops -ffast-math`); the shipped
//!    library's `allpass_l` is not the reference for that mode.
//!  - `comb_n` and `allpass_n` split their loop where the read or the write pointer reaches the end of the buffer, and
//!    restart the input and output index at zero in the second part (`in[i]` for `i` from 0 again). The read pointer
//!    starts behind the buffer's beginning (write phase 0 less the delay), so the very first block of a note already
//!    splits: with a delay of 583 frames the input of its third block is played from its start. The references of these
//!    two modes are the same sources with the index carried over (`done + i`), built by hand. The port is per sample:
//!    its output does not depend on where the block is cut, and a test follows the wrap against the plain recursion.
//!
//! Glides: when the note or a setting moves, the delay and the feedback glide to it with a 60 ms one-pole, sample by
//! sample (as the crate's delay glides its time; 30 ms, the flanger's, bursts the pitch of the comb lines through their
//! resonance: the sweeps of the control-click test). The original moves them over its block, 32 frames of
//! the grid here: a note moved an octave then bends the pitch of the line in one burst (a click). The first piece takes
//! the settings as they are (the original's first block: no glide in the delay lines; the comb's offset glides from 1000
//! frames over the first piece, which hears the silence before the first note only).
//!
//! Meters (the live frame): the peak of each side's output since the last frame; the tuning of the left side (Hz); and
//! whether the note is followed (the FOLLOW switch on and a note held). Latency: none (the original reports none).
//!
//! Copyright of the sources: Steve Harris (comb_1190.c, `copyright` "GPL"); Andy Wingo (comb_1887.c, allpass_1895.c,
//! "GPL"; the delay lines are based on James McCartney's SuperCollider ones). The swh set is GPL; this port is
//! distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, midi_ports, put_f32s};

pub const ID: &str = "resonator";

/// The knobs, in the order of the schema's params
const NOTE: usize = 0;
const DETUNE: usize = 1;
const SPREAD: usize = 2;
const FB: usize = 3;
const DECAY: usize = 4;
const FOLLOW: usize = 5;
const KEYS: [&str; 6] = ["note", "detune", "spread", "fb", "decay", "follow"];

/// The modes, in the order of [`SHAPES`]
const MODE_KEYS: [&str; 7] =
    ["combFilter", "combCubic", "combLinear", "combNoninterp", "allpassCubic", "allpassLinear", "allpassNoninterp"];
const DEFAULT_MODE: &str = "combCubic";

/// The frame-level `f32`s of the live frame: the left side's Hz, the note following (0 or 1), the peaks of the two
/// sides' outputs since the last frame
pub const FRAME_BYTES: usize = 4 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.resonator.name",
    kind: PluginKind::Effect,
    schemas,
    ports: midi_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // the feedback is below 1 in magnitude, and the lines' gain at a resonance is 1 / (1 - |feedback|): a decay of 10 s
    // at the highest note gives about 1000 times, so the bound is above the usual 1000
    // the mode is another engine (a comb table or a delay line): its change is not adopted, the old sound plays its tail
    tests: TestHints { max_level: 4000.0, tail: 12.0, no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:resonator", 1)
            .param(ParamSpec::new(KEYS[NOTE], 12.0, 75.0, 57.0).scale(Scale::Stepped).unit("note"))
            .param(ParamSpec::new(KEYS[DETUNE], -100.0, 100.0, 0.0).scale(Scale::Stepped).unit("cents"))
            .param(ParamSpec::new(KEYS[SPREAD], 0.0, 100.0, 0.0).scale(Scale::Stepped).unit("cents"))
            .param(ParamSpec::new(KEYS[FB], -0.99, 0.99, 0.0))
            .param(ParamSpec::new(KEYS[DECAY], -10.0, 10.0, 0.5).unit("s"))
            .param(ParamSpec::new(KEYS[FOLLOW], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE)),
    ]
}

/// The interpolation a line reads its delay with
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Interp {
    Nearest,
    Linear,
    Cubic,
}

/// The seven shapes, in the order of [`MODE_KEYS`]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shape {
    CombFilter,
    Comb(Interp),
    Allpass(Interp),
}

const SHAPES: [Shape; 7] = [
    Shape::CombFilter,
    Shape::Comb(Interp::Cubic),
    Shape::Comb(Interp::Linear),
    Shape::Comb(Interp::Nearest),
    Shape::Allpass(Interp::Cubic),
    Shape::Allpass(Interp::Linear),
    Shape::Allpass(Interp::Nearest),
];

/// The comb filter's table (swh's `COMB_SIZE`)
const COMB_SIZE: usize = 0x4000;
const COMB_MASK: i64 = 0x3FFF;
/// `LOG001`: the log of 0.001, the 60 dB of a decay
const LOG001: f32 = -6.907_755_278_9;
/// The maximum delay of a line (the original's default: one second), in frames, a power of two at least that
const MAX_DELAY_SECONDS: f32 = 1.0;

/// What a ring stores: a value far under any sound goes to zero, so a loop that decays in silence does not stay in the
/// denormals (slow to compute on the processor)
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

/// `f_clamp` of swh's `ladspa-util.h`, the same expression
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut x = x1 + a + b;
    x -= x2;
    x * 0.5
}

/// `LIN_INTERP(f, a, b)` of `ladspa-util.h`: `a + f * (b - a)`
fn lin_interp(f: f32, a: f32, b: f32) -> f32 {
    a + f * (b - a)
}

/// `cube_interp` of `ladspa-util.h`, the same expression
fn cube_interp(fr: f32, inm1: f32, inp: f32, inp1: f32, inp2: f32) -> f32 {
    inp + 0.5
        * fr
        * (inp1 - inm1 + fr * (4.0 * inp1 + 2.0 * inm1 - 5.0 * inp - inp2 + fr * (3.0 * (inp - inp1) - inm1 + inp2)))
}

/// `calc_feedback` of the delay lines: the feedback that makes the echoes fall 60 dB in `decay` seconds (negative
/// decays give a negative feedback), 0 for a zero delay
fn calc_feedback(delay: f32, decay: f32) -> f32 {
    if delay == 0.0 {
        0.0
    } else if decay > 0.0 {
        ((LOG001 * delay / decay) as f64).exp() as f32
    } else if decay < 0.0 {
        -((LOG001 * delay / -decay) as f64).exp() as f32
    } else {
        0.0
    }
}

/// The frequency of a note (A4 = 69 = 440 Hz, equal temperament) with a detune in cents; the same expression the
/// tests use to tune their references
pub fn tuning_hz(note: f32, detune_cents: f32) -> f32 {
    (440.0 * 2.0f64.powf((f64::from(note) - 69.0 + f64::from(detune_cents) / 100.0) / 12.0)) as f32
}

/// A delay line's delay in seconds for a frequency: one period
pub fn period_seconds(hz: f32) -> f32 {
    1.0 / hz
}

/// The one-pole glide of the delays and the feedbacks: the time to get most of the way to a new setting (the crate's
/// delay glides its time in 60 ms; the grid's piece is too short for a change of a whole delay: a note moved an octave
/// is a pitch burst)
const GLIDE_MS: f32 = 60.0;

/// The coefficient of the one-pole glide at a sample rate
fn glide_coefficient(rate: f32) -> f32 {
    1.0 - (-1.0 / (GLIDE_MS * 0.001 * rate)).exp()
}

/// A delay line of the family: a ring of `buf` (a power of two of frames), the write pointer, the delay in frames
/// (fractional, gliding to the setting), and the feedback (gliding too)
struct Line {
    allpass: bool,
    interp: Interp,
    rate: f32,
    glide: f32,
    buf: Vec<f32>,
    mask: i64,
    wp: i64,
    delay: f32,
    fb: f32,
}

impl Line {
    fn new(allpass: bool, interp: Interp, rate: u32) -> Line {
        let minsize = f_clamp(MAX_DELAY_SECONDS * rate as f32, 1.0, 268_435_456.0) as u32;
        let mut size: usize = 1;
        while size < minsize as usize {
            size <<= 1;
        }
        Line {
            allpass,
            interp,
            rate: rate as f32,
            glide: glide_coefficient(rate as f32),
            buf: vec![0.0; size],
            mask: size as i64 - 1,
            wp: 0,
            delay: 0.0,
            fb: 0.0,
        }
    }

    /// `CALC_DELAY`: the delay in frames, at least one, at most the buffer
    fn calc_delay(&self, delay_time: f32) -> f32 {
        f_clamp(delay_time * self.rate, 1.0, (self.mask + 1) as f32)
    }

    fn at(&self, k: i64) -> f32 {
        self.buf[(k & self.mask) as usize]
    }

    fn read_at(&self, rp: i64, frac: f32) -> f32 {
        match self.interp {
            Interp::Nearest => self.at(rp),
            Interp::Linear => lin_interp(frac, self.at(rp), self.at(rp - 1)),
            Interp::Cubic => cube_interp(frac, self.at(rp - 1), self.at(rp), self.at(rp + 1), self.at(rp + 2)),
        }
    }

    /// One frame: read the delay at the write pointer, store into the ring at the write pointer
    fn step(&mut self, input: f32) -> f32 {
        let id = self.delay as i64;
        let frac = self.delay - id as f32;
        let read = self.read_at(self.wp - id, frac);
        let slot = (self.wp & self.mask) as usize;
        if self.allpass {
            let written = flush(read * self.fb + input);
            self.buf[slot] = written;
            read - self.fb * written
        } else {
            self.buf[slot] = flush(read * self.fb + input);
            read
        }
    }

    /// A piece at the settings given. The first piece takes them as they are (the original's first block, no glide);
    /// after it the delay and the feedback glide to the settings, sample by sample
    fn run(&mut self, input: &[f32], out: &mut [f32], delay_time: f32, decay: f32) {
        let target_delay = self.calc_delay(delay_time);
        let target_fb = calc_feedback(delay_time, decay);
        if self.wp == 0 {
            self.delay = target_delay;
            self.fb = target_fb;
        }
        for (x, y) in input.iter().zip(out.iter_mut()) {
            self.delay += (target_delay - self.delay) * self.glide;
            self.fb += (target_fb - self.fb) * self.glide;
            *y = self.step(*x);
            self.wp += 1;
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.wp = 0;
        self.delay = 0.0;
        self.fb = 0.0;
    }
}

/// The offset the comb's first piece glides from (swh's `last_offset` at the start: the first block's glide over silence)
const COMB_FIRST_OFFSET: f32 = 1000.0;

/// swh's `comb_1190`: the comb filter of Steve Harris, the offset a fractional read of a 16384-frame table
struct CombLine {
    tbl: Vec<f32>,
    pos: i64,
    /// The offset and the feedback now (they glide to the settings after the first piece)
    offset: f32,
    fb: f32,
    /// No piece has run yet: the first piece glides the offset from [`COMB_FIRST_OFFSET`] to the setting, as swh does
    fresh: bool,
    rate: f32,
    glide: f32,
}

impl CombLine {
    fn new(rate: u32) -> CombLine {
        CombLine {
            tbl: vec![0.0; COMB_SIZE],
            pos: 0,
            offset: COMB_FIRST_OFFSET,
            fb: 0.0,
            fresh: true,
            rate: rate as f32,
            glide: glide_coefficient(rate as f32),
        }
    }

    fn run(&mut self, input: &[f32], out: &mut [f32], freq: f32, fb: f32) {
        let target = f_clamp(self.rate / freq, 0.0, (COMB_SIZE - 1) as f32);
        if self.fresh {
            self.fb = fb;
        }
        let xf_step = 1.0 / input.len() as f32;
        let mut xf = 0.0f32;
        for (x, y) in input.iter().zip(out.iter_mut()) {
            if self.fresh {
                xf += xf_step;
                self.offset = lin_interp(xf, COMB_FIRST_OFFSET, target);
            } else {
                self.offset += (target - self.offset) * self.glide;
                self.fb += (fb - self.fb) * self.glide;
            }
            let d_pos = self.pos as f32 - self.offset;
            let data_pos = d_pos.floor() as i64;
            let fr = d_pos - data_pos as f32;
            let t = |k: i64| self.tbl[(k & COMB_MASK) as usize];
            let interp = cube_interp(fr, t(data_pos - 1), t(data_pos), t(data_pos + 1), t(data_pos + 2));
            self.tbl[(self.pos & COMB_MASK) as usize] = flush(*x + self.fb * interp);
            *y = (*x + interp) * 0.5;
            self.pos = (self.pos + 1) & COMB_MASK;
        }
        if self.fresh {
            self.offset = target;
            self.fresh = false;
        }
    }

    fn reset(&mut self) {
        self.tbl.fill(0.0);
        self.pos = 0;
        self.offset = COMB_FIRST_OFFSET;
        self.fb = 0.0;
        self.fresh = true;
    }
}

/// The two sides' engines: the comb filter, or a delay line of the family
enum Engine {
    Comb([CombLine; 2]),
    Lines([Line; 2]),
}

struct Resonator {
    knobs: Knobs<6>,
    shape: Shape,
    engine: Engine,
    /// The note held last on the track (FOLLOW tunes to it), until its end
    held: Option<u8>,
    /// The left side's frequency, for the live frame
    shown_hz: f32,
    /// The peaks of the two sides' outputs since the last frame
    peaks: [f32; 2],
    input: [f32; GRID],
    output: [f32; GRID],
}

impl Resonator {
    fn new(knobs: Knobs<6>, rate: u32, shape: Shape) -> Resonator {
        let engine = match shape {
            Shape::CombFilter => Engine::Comb([CombLine::new(rate), CombLine::new(rate)]),
            Shape::Comb(interp) => Engine::Lines([Line::new(false, interp, rate), Line::new(false, interp, rate)]),
            Shape::Allpass(interp) => Engine::Lines([Line::new(true, interp, rate), Line::new(true, interp, rate)]),
        };
        Resonator {
            knobs,
            shape,
            engine,
            held: None,
            shown_hz: tuning_hz(57.0, 0.0),
            peaks: [0.0; 2],
            input: [0.0; GRID],
            output: [0.0; GRID],
        }
    }

    /// The frequencies of the two sides (the note from the held key when FOLLOW is on, else the knob)
    fn tuning(&self) -> [f32; 2] {
        let k = &self.knobs;
        let note = match self.held {
            Some(key) if k.get(FOLLOW) >= 0.5 => f32::from(key),
            _ => k.get(NOTE),
        };
        let detune = k.get(DETUNE);
        [tuning_hz(note, detune), tuning_hz(note, detune + k.get(SPREAD))]
    }
}

impl Effect for Resonator {
    const MIDI: bool = true;

    /// The spread of the two sides: at rest on a mono channel (both sides are then the same tuning)
    const MONO_REST: &'static [(usize, f32)] = &[(SPREAD, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for chunk in frames.chunks_mut(GRID) {
            let n = chunk.len();
            let hz = self.tuning();
            self.shown_hz = hz[0];
            let fb = self.knobs.get(FB);
            let decay = self.knobs.get(DECAY);
            for side in 0..2 {
                for (x, f) in self.input.iter_mut().zip(chunk.iter()) {
                    *x = f[side];
                }
                match &mut self.engine {
                    Engine::Comb(c) => c[side].run(&self.input[..n], &mut self.output[..n], hz[side], fb),
                    Engine::Lines(l) => {
                        l[side].run(&self.input[..n], &mut self.output[..n], period_seconds(hz[side]), decay)
                    }
                }
                for (f, y) in chunk.iter_mut().zip(self.output.iter()) {
                    f[side] = *y;
                    self.peaks[side] = self.peaks[side].max(y.abs());
                }
            }
        }
    }

    fn note_on(&mut self, _channel: u8, key: u8, _velocity: f32) {
        self.held = Some(key);
    }

    fn note_off(&mut self, _channel: u8, key: u8, _velocity: f32) {
        if self.held == Some(key) {
            self.held = None;
        }
    }

    fn notes_released(&mut self) {
        self.held = None;
    }

    fn reset(&mut self) {
        match &mut self.engine {
            Engine::Comb(c) => c.iter_mut().for_each(CombLine::reset),
            Engine::Lines(l) => l.iter_mut().for_each(Line::reset),
        }
        self.peaks = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.shape != self.shape {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.held = old.held;
        true
    }

    /// The live frame: the left side's Hz, the note followed (0 or 1), the two sides' output peaks since the last frame
    fn display(&mut self, frame: &mut [u8]) {
        let followed = self.knobs.get(FOLLOW) >= 0.5 && self.held.is_some();
        put_f32s(frame, &[self.shown_hz, f32::from(u8::from(followed)), self.peaks[0], self.peaks[1]]);
        self.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", |k| MODE_KEYS.iter().position(|x| *x == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Resonator::new(knobs, rate, SHAPES[mode])))
}
