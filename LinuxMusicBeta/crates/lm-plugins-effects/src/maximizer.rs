//! Maximiser and limiters: four limiter algorithms of the LADSPA sets, ported to Rust as the modes of one unit (a choice
//! field `mode`), each with its own plugin's parameters, ranges and defaults where the unit shares none:
//!
//! - `hard`: Hard Limiter (swh `hardLimiter`, `hard_limiter_1413`): a memoryless clip at `ceiling`, with the plugin's
//!   `wet` and `residue` levels (the excess mixed back at `residue`). Twist, `autoRelease`: the same ceiling as a gain
//!   limiter, instant attack, the recovery automatic (a deep reduction takes the full `release`, a shallow one a
//!   quarter of it), per side;
//! - `scaling`: TAP Scaling Limiter (tap `tap_limiter`): the signal is cut into half-cycles of 40 Hz or more, and
//!   each half-cycle whose peak is over the ceiling is scaled down to it (a gain that follows the waveform, not a
//!   peak detector); `gain` is its output volume. Its latency is one 1/80 s window (600 samples at 48 kHz), the window
//!   of the original's own run of one buffer, so the port cuts the windows on the stream (its result does not depend
//!   on the host's block size; the original's does, see the README of the references);
//! - `lookahead`: Fast Lookahead Limiter (swh `fastLookaheadLimiter`, `fast_lookahead_limiter_1913`): stereo-linked,
//!   a 5 ms look-ahead delay, `gain` the input trim, `ceiling` the limit, `release` the time back to 0 dB, and the
//!   attenuation it applies (the window's meter);
//! - `maximiser`: Barry's Satan Maximiser (swh `satanMaximiser`, `satan_maximiser_1408`): each side's signal is divided
//!   by its own envelope, held at `knee` (dB) for quiet passages (a boost up to the knee's inverse), with a look-ahead
//!   of half the `decay` (in samples, 2 to 30).
//!
//! The unit's shared features, for every mode:
//! - `ceiling` (-20 to 0 dB, -1) is each mode's threshold: the hard clip, the limit, the scaling limiter's ceiling. The
//!   original plugins' own ranges are wider (the hard limiter goes to -50, the scaling one to +20 dB): the unit keeps
//!   the range that is useful for a master;
//! - `truePeak` (off): a true-peak stage after the mode: the signal is oversampled four times (a windowed sinc of 12
//!   taps per phase), the ceiling is held on those inter-sample peaks, with a look-ahead of 12 samples (the stage's
//!   latency, always reported, so switching it moves nothing in time), gain-smoothed with `release`;
//! - `dither` (off): the output is made 16 bits with TPDF dither (a seeded generator per instance). Off, the output is
//!   the mode's own, unrounded;
//! - `listen` (off): a loudness-matched compare. On, the unit gives the dry input, aligned with the processed sound and
//!   raised or lowered by the ratio of the two sides' energies (300 ms smoothing), so the two are heard at the same
//!   level: a comparison is not decided by which one is louder. Off, the processed sound.
//!
//! The mode's parameters: `gain` (-20 to 20 dB, 0), `release` (0.01 to 2 s, 0.5075), `wet` (0 to 1, 1) and `residue`
//! (0 to 1, 0) for the hard limiter, `decay` (2 to 30 samples, 30) and `knee` (-90 to 0 dB, -12: the original's 0 dB
//! is a plugin that does nothing at its defaults, so the musical default is a boost of the quiet passages; the
//! original's value is one of the A/B cases) for the maximiser.
//!
//! State, version 1: parameters `ceiling`, `gain`, `release`, `wet`, `residue`, `decay`, `knee`, and the switches
//! `truePeak`, `dither`, `autoRelease`, `listen` (off unless said); the field `mode` (`lookahead`). The window's live
//! frame: the largest gain reduction since the last frame, in dB, and the output's peak (linear), two little-endian
//! `f32`.
//!
//! Every continuous control glides (`knobs.ramp`): a moved knob goes from its value at the last block's end to its new
//! one over the block, per sample, so none clicks. The maximiser's look-ahead glides between the whole delays of the two
//! decays (a fractional read in between); the scaling limiter keeps each sample's ceiling and scans each half-cycle
//! under the one of its first sample. At rest, every value is the one of the originals (the A/B cases hold them).
//!
//! Latency (reported): the mode's own plus the true-peak stage's 12 samples. Hard 0 (plus 12); scaling the window of
//! 600 (48 kHz); lookahead 240 (48 kHz: 5 ms); maximiser half the decay, rounded to the nearest whole sample.
//!
//! Departures from the originals, each with the reason: the satan knee's linear value is held at 1e-4 or more (at a
//! knee of -90 dB the original divides by zero on silence, and fills its output with NaN); the lookahead's `activate`
//! clears its whole delay line (the original clears a sixteenth of it, so a re-activated unit clicks its old sound
//! into the start); the lookahead keeps its attenuation slope (`delta`) from one host block to the next (the original's
//! `run` does not save it, so its ramp restarts at every block boundary and its output depends on the host's block
//! size; the A/B references are made from a rebuild that saves it, see tests/data/maximizer/ab/README); the scaling
//! limiter's window is cut on the stream (see above). Nothing else of the C is changed:
//! the A/B cases (`tests/maximizer.rs`) hold each mode to its original's arithmetic at the originals' values.
//!
//! LOW LATENCY (`lowLatency`, off by default; off is the sound above, bit for bit). On, the windows are shorter, and the
//! latency reported is the true one of the mode: the look-ahead limiter looks 4 chunks of 0.5 ms ahead (2 ms, not 5 ms:
//! 96 samples at 48 kHz, not 240), the scaling limiter cuts its windows at 80 Hz (1/160 s: 300 samples, not 600; a
//! half-cycle longer than the window is scaled in two parts: a 50 Hz note limited 10 dB is at -17 dB of distortion, against -22 dB),
//! and the true-peak stage interpolates over 6 taps per phase and looks 3 samples ahead (a latency of 6, not 12; a peak
//! between two samples is held to 0.08 dB over the ceiling, against 0.04 dB). The maximiser's own look-ahead (half its decay, at most
//! 15) and the hard clip (none) are what they were.
//!
//! Copyright lines of the sources: swh (`hard_limiter_1413.c`, `fast_lookahead_limiter_1913.c`,
//! `satan_maximiser_1408.c`), "Steve Harris <steve@plugin.org.uk>" and "Marcus Andersson" (the hard limiter), GPL;
//! TAP (`tap_limiter.c`), "Copyright (C) 2004 Tom Szilagyi", GPL version 2 or later. Ported to Rust; distributed under
//! the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::low_latency;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "maximizer";

/// The knobs, in the order of the schema's params
const CEILING: usize = 0;
const GAIN: usize = 1;
const RELEASE: usize = 2;
const WET: usize = 3;
const RESIDUE: usize = 4;
const DECAY: usize = 5;
const KNEE: usize = 6;
const TRUE_PEAK: usize = 7;
const DITHER: usize = 8;
const AUTO_RELEASE: usize = 9;
const LISTEN: usize = 10;
const KEYS: [&str; 11] =
    ["ceiling", "gain", "release", "wet", "residue", "decay", "knee", "truePeak", "dither", "autoRelease", "listen"];

/// The modes, a choice field of the state (U30)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hard,
    Scaling,
    Lookahead,
    Maximiser,
}

const MODE_KEYS: [&str; 4] = ["hard", "scaling", "lookahead", "maximiser"];

impl Mode {
    pub fn key(self) -> &'static str {
        MODE_KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        [Mode::Hard, Mode::Scaling, Mode::Lookahead, Mode::Maximiser].into_iter().find(|m| m.key() == key)
    }
}

/// The mode a new unit starts in
const DEFAULT_MODE: Mode = Mode::Lookahead;

/// The true-peak stage: the half-length of its interpolator (samples), its taps per phase, and its latency
const TP_HALF: usize = 6;
const TP_TAPS: usize = 2 * TP_HALF;
/// (the low latency mode's half-length)
const LOW_TP_HALF: usize = 3;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.maximizer.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    // (the low latency mode is another structure: the unit is built again and the old memory is not carried over)
    tests: TestHints { no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:maximizer", 2)
            .param(ParamSpec::new(KEYS[CEILING], -20.0, 0.0, -1.0).unit("dB"))
            .param(ParamSpec::new(KEYS[GAIN], -20.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[RELEASE], 0.01, 2.0, 0.5075).unit("s"))
            .param(ParamSpec::new(KEYS[WET], 0.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[RESIDUE], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[DECAY], 2.0, 30.0, 30.0).unit("samples"))
            .param(ParamSpec::new(KEYS[KNEE], -90.0, 0.0, -12.0).unit("dB"))
            .param(ParamSpec::new(KEYS[TRUE_PEAK], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[DITHER], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[AUTO_RELEASE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LISTEN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE.key()))
            .field(low_latency::field())
            .upgrade(1, low_latency::upgrade),
    ]
}

/// `ladspa-util.h`'s `DB_CO`: 10^(dB / 20), 0 at -90 dB and under (float)
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10.0f32.powf(g * 0.05) } else { 0.0 }
}

/// The TAP `db2lin`: the same as `DB_CO`
fn db2lin(db: f32) -> f32 {
    db_co(db)
}

/// The TAP `LIMIT` macro
fn limit(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// `ladspa-util.h`'s `round_to_zero`: adding and taking off 1e-18 (in double, stored as float)
fn round_to_zero(f: f32) -> f32 {
    let a = ((f as f64) + 1e-18) as f32;
    ((a as f64) - 1e-18) as f32
}

/// The settings a piece of audio is processed with, derived from the knobs
#[derive(Clone, Copy, Debug)]
struct Params {
    ceiling: f32,
    gain: f32,
    release: f32,
    wet: f32,
    residue: f32,
    decay: f32,
    /// the maximiser's look-ahead delay (samples, whole at rest, fractional while the decay glides)
    delay: f32,
    knee: f32,
    auto: bool,
}

/// Hard Limiter: the memoryless clip of the plugin, or (auto release) a gain limiter per side
#[derive(Debug)]
struct Hard {
    limit: f32,
    wet: f32,
    residue: f32,
    auto: bool,
    release: f32,
    rate: f32,
    env: [f32; 2],
}

impl Hard {
    fn new(rate: u32) -> Hard {
        Hard { limit: 1.0, wet: 1.0, residue: 0.0, auto: false, release: 0.5, rate: rate as f32, env: [1.0; 2] }
    }

    fn configure(&mut self, p: &Params) {
        // `pow(10, limit_db / 20)` of the plugin, in float
        self.limit = 10f64.powf(f64::from(p.ceiling / 20.0)) as f32;
        self.wet = p.wet;
        self.residue = p.residue;
        self.auto = p.auto;
        self.release = p.release;
    }

    fn frame(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        let mut y = [0.0f32; 2];
        let mut gain = 1.0f32;
        for c in 0..2 {
            let v = x[c];
            if self.auto {
                let a = if v.abs() > self.limit { self.limit / v.abs() } else { 1.0 };
                let e = self.env[c];
                let e = if a < e {
                    a
                } else {
                    let depth = (-20.0 * e.max(1e-6).log10()).clamp(0.0, 12.0) / 12.0;
                    let samples = self.release * self.rate * (0.25 + 0.75 * depth);
                    e + (1.0 - e) * (1.0 - (-1.0 / samples).exp())
                };
                self.env[c] = e;
                y[c] = v * e;
                gain = gain.min(e);
            } else {
                // the plugin's own arithmetic: the sign kept aside, the part over the limit mixed back at residue
                let sign = if v < 0.0 { -1.0f32 } else { 1.0 };
                let mut data = v * sign;
                let residue = if data > self.limit { data - self.limit } else { 0.0 };
                data -= residue;
                y[c] = sign * (self.wet * data + self.residue * residue);
                if v.abs() > self.limit {
                    gain = gain.min(self.limit / v.abs());
                }
            }
        }
        (y, gain)
    }

    fn reset(&mut self) {
        self.env = [1.0; 2];
    }
}

/// The half-cycle scan of TAP's limiter over one window of `win.len()` samples: each run of one sign whose peak is
/// over its ceiling (`limits`, that of the run's first sample) is scaled to it. Returns the smallest scale applied (1 for
/// none)
fn scan_half_cycles(win: &mut [f32], limits: &[f32]) -> f32 {
    let n = win.len();
    let mut lo = 0;
    let mut least = 1.0f32;
    while lo < n {
        let limit = limits[lo];
        let positive = win[lo] >= 0.0;
        let mut hi = lo;
        while hi < n && (if positive { win[hi] >= 0.0 } else { win[hi] <= 0.0 }) {
            hi += 1;
        }
        let mut peak = 0.0f32;
        for v in &win[lo..hi] {
            if v.abs() > peak {
                peak = v.abs();
            }
        }
        if peak > limit {
            let g = limit / peak;
            for v in &mut win[lo..hi] {
                *v *= g;
            }
            least = least.min(g);
        }
        lo = hi;
    }
    least
}

/// One side of TAP's scaling limiter: its window of samples, as the original's ring buffer holds them
#[derive(Debug)]
struct Tap {
    ring: Vec<f32>,
    /// the ceiling each sample came in under (it is scanned under that one)
    limits: Vec<f32>,
    pos: usize,
}

/// TAP Scaling Limiter, one copy per side (the original is mono)
#[derive(Debug)]
struct Scaling {
    sides: [Tap; 2],
    limit: f32,
    out: f32,
}

impl Scaling {
    fn new(rate: u32, low: bool) -> Scaling {
        // `sample_rate / 80`: the window of the original (40 Hz is its lowest half-cycle); low latency: half of it
        let len = (rate / if low { 160 } else { 80 }).max(1) as usize;
        Scaling {
            sides: [
                Tap { ring: vec![0.0; len], limits: vec![1.0; len], pos: 0 },
                Tap { ring: vec![0.0; len], limits: vec![1.0; len], pos: 0 },
            ],
            limit: 1.0,
            out: 1.0,
        }
    }

    fn configure(&mut self, p: &Params) {
        self.limit = db2lin(limit(p.ceiling, -30.0, 20.0));
        self.out = db2lin(limit(p.gain, -30.0, 20.0));
    }

    fn frame(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        let mut y = [0.0f32; 2];
        let mut gain = 1.0f32;
        for c in 0..2 {
            let t = &mut self.sides[c];
            // the window is complete: it is scanned as the original scans a run, before its samples go out
            if t.pos == 0 {
                gain = gain.min(scan_half_cycles(&mut t.ring, &t.limits));
            }
            let out = t.ring[t.pos];
            t.ring[t.pos] = x[c];
            t.limits[t.pos] = self.limit;
            t.pos += 1;
            if t.pos == t.ring.len() {
                t.pos = 0;
            }
            y[c] = self.out * out;
        }
        (y, gain)
    }

    fn latency(&self) -> usize {
        self.sides[0].ring.len()
    }

    fn reset(&mut self) {
        for t in &mut self.sides {
            t.ring.iter_mut().for_each(|v| *v = 0.0);
            t.limits.iter_mut().for_each(|v| *v = 1.0);
            t.pos = 0;
        }
    }
}

/// The Fast Lookahead Limiter's arithmetic, stereo-linked
#[derive(Debug)]
struct Lookahead {
    buffer: Vec<f32>,
    buffer_pos: u32,
    chunks: [f32; 16],
    chunk_num: u32,
    chunk_pos: u32,
    chunk_size: u32,
    delay: u32,
    /// the chunks of 0.5 ms the attenuation looks ahead (10: 5 ms; 4 in the low latency mode)
    ahead: u32,
    fs: f32,
    atten: f32,
    atten_lp: f32,
    delta: f32,
    peak: f32,
    max: f32,
    trim: f32,
    release: f32,
}

impl Lookahead {
    fn new(rate: u32, low: bool) -> Lookahead {
        // a power-of-two interleaved delay buffer of at least 2 * 5.3 ms
        let mut len = 128usize;
        while (len as f64) < f64::from(rate) * 0.0053 * 2.0 {
            len *= 2;
        }
        Lookahead {
            buffer: vec![0.0; len],
            buffer_pos: 0,
            chunks: [0.0; 16],
            chunk_num: 0,
            chunk_pos: 0,
            // about 0.5 ms
            chunk_size: rate / 2000,
            delay: (if low { 0.002 } else { 0.005 } * f64::from(rate)) as u32,
            ahead: if low { 4 } else { 10 },
            fs: rate as f32,
            atten: 1.0,
            atten_lp: 1.0,
            delta: 0.0,
            peak: 0.0,
            max: 1.0,
            trim: 1.0,
            release: 0.5,
        }
    }

    fn configure(&mut self, p: &Params) {
        self.max = db_co(p.ceiling);
        self.trim = db_co(p.gain);
        self.release = p.release;
    }

    fn frame(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        let max = self.max;
        let trim = self.trim;
        let mask = self.buffer.len() - 1;
        // (the original's `chunk_pos++ == chunk_size`: the test on the old value, then the increment)
        let full = self.chunk_pos == self.chunk_size;
        self.chunk_pos = self.chunk_pos.wrapping_add(1);
        if full {
            // a full chunk: the attenuation each of the next ten chunks asks for, the least of them taken
            let mut delta = round_to_zero((1.0 - self.atten) / (self.fs * self.release));
            for i in 0..self.ahead {
                let p = (self.chunk_num.wrapping_sub(self.ahead - 1).wrapping_add(i) & 15) as usize;
                let this_delta = (max / self.chunks[p] - self.atten) / ((i + 1) as f32 * self.fs * 0.0005 + 1.0);
                if this_delta < delta {
                    delta = this_delta;
                }
            }
            self.delta = delta;
            self.chunks[(self.chunk_num & 15) as usize] = self.peak;
            self.chunk_num = self.chunk_num.wrapping_add(1);
            self.peak = 0.0;
            self.chunk_pos = 0;
        }

        let bp2 = self.buffer_pos.wrapping_mul(2);
        self.buffer[(bp2 as usize) & mask] = ((f64::from(x[0] * trim)) + 1e-30) as f32;
        self.buffer[(bp2.wrapping_add(1) as usize) & mask] = ((f64::from(x[1] * trim)) + 1e-30) as f32;

        let mut sig = if x[0].abs() > x[1].abs() { x[0].abs() } else { x[1].abs() };
        sig = ((f64::from(sig)) + 1e-30) as f32;
        if sig * trim > self.peak {
            self.peak = sig * trim;
        }

        self.atten += self.delta;
        self.atten_lp = self.atten * 0.1 + self.atten_lp * 0.9;
        if self.delta > 0.0 && self.atten > 1.0 {
            self.atten = 1.0;
            self.delta = 0.0;
        }

        let back = bp2.wrapping_sub(self.delay.wrapping_mul(2));
        let mut y = [
            self.buffer[(back as usize) & mask] * self.atten_lp,
            self.buffer[(back.wrapping_add(1) as usize) & mask] * self.atten_lp,
        ];
        for v in &mut y {
            *v = round_to_zero(*v);
            if *v < -max {
                *v = -max;
            } else if *v > max {
                *v = max;
            }
        }
        self.buffer_pos = self.buffer_pos.wrapping_add(1);
        (y, self.atten_lp.min(1.0))
    }

    fn latency(&self) -> usize {
        self.delay as usize
    }

    fn reset(&mut self) {
        self.buffer.iter_mut().for_each(|v| *v = 0.0);
        self.buffer_pos = 0;
        self.chunks = [0.0; 16];
        self.chunk_num = 0;
        self.chunk_pos = 0;
        self.peak = 0.0;
        self.atten = 1.0;
        self.atten_lp = 1.0;
        self.delta = 0.0;
    }
}

/// One side of Satan Maximiser: its envelope and its 16-sample delay line
#[derive(Clone, Copy, Debug, Default)]
struct Sat {
    env: f32,
    buf: [f32; 32],
    pos: usize,
}

/// Barry's Satan Maximiser, one copy per side
#[derive(Debug)]
struct Maximiser {
    sides: [Sat; 2],
    env_tr: f32,
    knee: f32,
    /// the look-ahead, in samples: the original's `f_round(env_time * 0.5)` at rest, fractional while it glides
    delay: f32,
}

impl Maximiser {
    fn new() -> Maximiser {
        Maximiser { sides: [Sat::default(); 2], env_tr: 1.0 / 30.0, knee: 1.0, delay: 15.0 }
    }

    fn configure(&mut self, p: &Params) {
        // (the envelope's time is at least 2 samples, as the original's)
        let env_time = if p.decay < 2.0 { 2.0 } else { p.decay };
        self.env_tr = 1.0 / env_time;
        // (the knee at -90 dB would divide by zero: held at 1e-4, -80 dB)
        self.knee = db_co(p.knee).max(1e-4);
        self.delay = p.delay;
    }

    fn frame(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        let mut y = [0.0f32; 2];
        let mut gain = 1.0f32;
        for c in 0..2 {
            let s = &mut self.sides[c];
            let a = x[c].abs();
            s.env = if a > s.env { a } else { a * self.env_tr + s.env * (1.0 - self.env_tr) };
            let sc = if s.env <= self.knee { 1.0 / self.knee } else { 1.0 / s.env };
            s.buf[s.pos] = x[c];
            // the sample `delay` back, linearly between the two whole samples round it (exact at a whole delay)
            let whole = self.delay as usize;
            let frac = self.delay - whole as f32;
            let a = s.buf[(s.pos + 32 - whole) & 31];
            let b = s.buf[(s.pos + 31 - whole) & 31];
            y[c] = ((1.0 - frac) * a + frac * b) * sc;
            s.pos = (s.pos + 1) & 31;
            gain = gain.min(sc.min(1.0));
        }
        (y, gain)
    }

    fn latency(&self) -> usize {
        self.delay.round_ties_even() as usize
    }

    fn reset(&mut self) {
        self.sides = [Sat::default(); 2];
    }
}

/// The mode's algorithm
#[derive(Debug)]
enum Core {
    Hard(Hard),
    Scaling(Scaling),
    Lookahead(Lookahead),
    Maximiser(Maximiser),
}

impl Core {
    fn new(mode: Mode, rate: u32, low: bool) -> Core {
        match mode {
            Mode::Hard => Core::Hard(Hard::new(rate)),
            Mode::Scaling => Core::Scaling(Scaling::new(rate, low)),
            Mode::Lookahead => Core::Lookahead(Lookahead::new(rate, low)),
            Mode::Maximiser => Core::Maximiser(Maximiser::new()),
        }
    }

    fn configure(&mut self, p: &Params) {
        match self {
            Core::Hard(c) => c.configure(p),
            Core::Scaling(c) => c.configure(p),
            Core::Lookahead(c) => c.configure(p),
            Core::Maximiser(c) => c.configure(p),
        }
    }

    fn frame(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        match self {
            Core::Hard(c) => c.frame(x),
            Core::Scaling(c) => c.frame(x),
            Core::Lookahead(c) => c.frame(x),
            Core::Maximiser(c) => c.frame(x),
        }
    }

    fn latency(&self) -> usize {
        match self {
            Core::Hard(_) => 0,
            Core::Scaling(c) => c.latency(),
            Core::Lookahead(c) => c.latency(),
            Core::Maximiser(c) => c.latency(),
        }
    }

    /// The latency as the compare reads it: the maximiser's look-ahead may be fractional while it glides
    fn delay(&self) -> f32 {
        match self {
            Core::Maximiser(c) => c.delay,
            _ => self.latency() as f32,
        }
    }

    fn reset(&mut self) {
        match self {
            Core::Hard(c) => c.reset(),
            Core::Scaling(c) => c.reset(),
            Core::Lookahead(c) => c.reset(),
            Core::Maximiser(c) => c.reset(),
        }
    }

    /// Takes over the sound of the same mode; another mode starts from silence
    fn adopt(&mut self, old: &mut Core) {
        match (self, old) {
            (Core::Hard(n), Core::Hard(o)) => n.env = o.env,
            (Core::Scaling(n), Core::Scaling(o)) => std::mem::swap(&mut n.sides, &mut o.sides),
            (Core::Lookahead(n), Core::Lookahead(o)) => {
                std::mem::swap(&mut n.buffer, &mut o.buffer);
                n.buffer_pos = o.buffer_pos;
                n.chunks = o.chunks;
                n.chunk_num = o.chunk_num;
                n.chunk_pos = o.chunk_pos;
                n.peak = o.peak;
                n.atten = o.atten;
                n.atten_lp = o.atten_lp;
                n.delta = o.delta;
            }
            (Core::Maximiser(n), Core::Maximiser(o)) => {
                n.sides = o.sides;
                n.delay = o.delay;
            }
            _ => {}
        }
    }
}

/// The true-peak stage: a four-times oversampled peak detector looking 12 samples ahead, gain held under the ceiling
/// by a window of 13 gains (a minimum, so the gain is down before the peak) and smoothed back with `release`
#[derive(Debug)]
struct TruePeak {
    kernel: [[f32; TP_TAPS]; 3],
    /// the half-length of the interpolator (6; 3 in the low latency mode), its taps (twice that) and its latency
    half: usize,
    /// the input of both sides, in a ring of 64 frames (the newest at `count`)
    x: [[f32; 64]; 2],
    count: usize,
    /// the gains of the last 16 frames, in a ring
    gains: [f32; 16],
    gains_pos: usize,
    env: f32,
    ceiling: f32,
    recovery: f32,
}

impl TruePeak {
    fn new(half: usize) -> TruePeak {
        TruePeak {
            kernel: tp_kernel(half),
            half,
            x: [[0.0; 64]; 2],
            count: 0,
            gains: [1.0; 16],
            gains_pos: 0,
            env: 1.0,
            ceiling: 1.0,
            recovery: 0.0,
        }
    }

    fn configure(&mut self, p: &Params, rate: u32) {
        self.ceiling = 10f32.powf(p.ceiling * 0.05);
        self.recovery = 1.0 - (-1.0 / (p.release * rate as f32)).exp();
    }

    /// One frame in; the frame 12 samples back out, with the gain (1 when the stage is off)
    fn frame(&mut self, y: [f32; 2], on: bool) -> ([f32; 2], f32) {
        self.count = self.count.wrapping_add(1);
        for c in 0..2 {
            self.x[c][self.count & 63] = y[c];
        }
        // the gain of the frame TP_HALF back: the peak of its own sample and of its three phases in between
        let (half, taps) = (self.half, 2 * self.half);
        let first = self.count.wrapping_sub(taps - 1);
        let centre = self.count.wrapping_sub(half) & 63;
        let mut peak = 0.0f32;
        for c in 0..2 {
            peak = peak.max(self.x[c][centre].abs());
        }
        for phase in 0..3 {
            for c in 0..2 {
                let mut acc = 0.0f32;
                for j in 0..taps {
                    acc += self.kernel[phase][j] * self.x[c][first.wrapping_add(j) & 63];
                }
                peak = peak.max(acc.abs());
            }
        }
        let want = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
        self.gains[self.gains_pos & 15] = want;
        self.gains_pos = self.gains_pos.wrapping_add(1);
        let mut least = 1.0f32;
        for i in 0..=2 * half {
            least = least.min(self.gains[self.gains_pos.wrapping_sub(1 + i) & 15]);
        }
        if on {
            if least < self.env {
                self.env = least;
            } else {
                self.env += (1.0 - self.env) * self.recovery;
            }
        } else {
            self.env = 1.0;
        }
        let out = self.count.wrapping_sub(taps) & 63;
        ([self.x[0][out] * self.env, self.x[1][out] * self.env], self.env)
    }

    fn reset(&mut self) {
        self.x = [[0.0; 64]; 2];
        self.gains = [1.0; 16];
        self.env = 1.0;
    }
}

/// The interpolator's phases 1 to 3 (of 4): a windowed sinc over `TP_TAPS` samples, each phase normalised to unity gain
fn tp_kernel(half_len: usize) -> [[f32; TP_TAPS]; 3] {
    let half = half_len as f64;
    let taps_len = 2 * half_len;
    let mut k = [[0.0f32; TP_TAPS]; 3];
    for (phase, row) in k.iter_mut().enumerate() {
        let frac = (phase + 1) as f64 / 4.0;
        let mut taps = [0.0f64; TP_TAPS];
        for (j, tap) in taps[..taps_len].iter_mut().enumerate() {
            // the distance from the tap's sample to the interpolated point
            let d = half - 1.0 + frac - j as f64;
            let pi_d = std::f64::consts::PI * d;
            let sinc = pi_d.sin() / pi_d;
            let window = 0.5 + 0.5 * (pi_d / (half + 1.0)).cos();
            *tap = sinc * window;
        }
        let sum: f64 = taps[..taps_len].iter().sum();
        for (j, tap) in taps[..taps_len].iter().enumerate() {
            row[j] = (tap / sum) as f32;
        }
    }
    k
}

/// TPDF dither to 16 bits (a seeded generator, so the same input gives the same output)
#[derive(Debug)]
struct Dither {
    state: u32,
}

impl Dither {
    fn uniform(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        self.state as f32 / 4_294_967_296.0 - 0.5
    }

    fn apply(&mut self, v: [f32; 2]) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let d = self.uniform() + self.uniform();
            let q = (v[c] * 32768.0 + d).round_ties_even() / 32768.0;
            out[c] = q.clamp(-1.0, 32767.0 / 32768.0);
        }
        out
    }
}

/// The loudness-matched compare: the dry input delayed to line up with the processed sound, and the two sides' energies
/// followed over 300 ms, so that the dry is heard at the processed one's level
#[derive(Debug)]
struct Compare {
    ring: Vec<[f32; 2]>,
    pos: usize,
    energy: [f32; 2],
    smoothing: f32,
}

impl Compare {
    fn new(rate: u32) -> Compare {
        // the longest latency the unit reports is the scaling window, plus the true-peak stage
        let len = (2 * rate / 80) as usize + 64;
        Compare {
            ring: vec![[0.0; 2]; len],
            pos: 0,
            energy: [0.0; 2],
            smoothing: 1.0 - (-1.0 / (0.3 * rate as f32)).exp(),
        }
    }

    fn step(&mut self, input: [f32; 2], processed: [f32; 2], latency: f32, listen: bool) -> [f32; 2] {
        let cap = self.ring.len();
        self.ring[self.pos] = input;
        // the dry delayed as the processed sound is: linearly between the two whole samples round its latency
        let whole = latency as usize;
        let frac = latency - whole as f32;
        let (a, b) = (self.ring[(self.pos + cap - whole) % cap], self.ring[(self.pos + 2 * cap - whole - 1) % cap]);
        let dry = [0, 1].map(|c| (1.0 - frac) * a[c] + frac * b[c]);
        self.pos = (self.pos + 1) % cap;
        let p = processed[0] * processed[0] + processed[1] * processed[1];
        let d = dry[0] * dry[0] + dry[1] * dry[1];
        self.energy[0] += (p - self.energy[0]) * self.smoothing;
        self.energy[1] += (d - self.energy[1]) * self.smoothing;
        if listen {
            let g = ((self.energy[0] + 1e-12) / (self.energy[1] + 1e-12)).sqrt().clamp(1e-3, 1e3);
            [dry[0] * g, dry[1] * g]
        } else {
            processed
        }
    }

    fn reset(&mut self) {
        self.ring.iter_mut().for_each(|f| *f = [0.0; 2]);
        self.energy = [0.0; 2];
    }
}

/// The unit's algorithm: the mode, the true-peak stage, the dither, the compare
#[derive(Debug)]
pub struct Maximizer {
    knobs: Knobs<11>,
    rate: u32,
    core: Core,
    stage: TruePeak,
    dither: Dither,
    compare: Compare,
    /// the least gain and the peak of the output since the last frame of the window
    meter: [f32; 2],
    /// LOW LATENCY: the shorter windows
    low: bool,
}

impl Maximizer {
    fn new(knobs: Knobs<11>, mode: Mode, rate: u32, low: bool) -> Maximizer {
        Maximizer {
            knobs,
            rate,
            core: Core::new(mode, rate, low),
            stage: TruePeak::new(if low { LOW_TP_HALF } else { TP_HALF }),
            dither: Dither { state: 0x2545_f491 },
            compare: Compare::new(rate),
            meter: [1.0, 0.0],
            low,
        }
    }

    /// The settings at frame `f` of a block of `n` frames: each continuous control glides from where the last block
    /// ended to its value now (`knobs.ramp`); the look-ahead is the original's whole delay, glided between its values
    fn params_at(&self, f: usize, n: usize) -> Params {
        let k = &self.knobs;
        let at = |i: usize| k.ramp(i).at(f, n);
        let half = |decay: f32| (decay.max(2.0) * 0.5).round_ties_even();
        let decay = k.ramp(DECAY);
        Params {
            ceiling: at(CEILING),
            gain: at(GAIN),
            release: at(RELEASE).max(0.01),
            wet: at(WET),
            residue: at(RESIDUE),
            decay: at(DECAY),
            delay: Ramp { from: half(decay.from), to: half(decay.to) }.at(f, n),
            knee: at(KNEE),
            auto: k.on(AUTO_RELEASE),
        }
    }

    /// Whether a continuous control is gliding in this block (then the settings are made per frame)
    fn gliding(&self) -> bool {
        [CEILING, GAIN, RELEASE, WET, RESIDUE, DECAY, KNEE].iter().any(|&i| {
            let r = self.knobs.ramp(i);
            r.from != r.to
        })
    }

    fn configure(&mut self, p: &Params) {
        self.core.configure(p);
        self.stage.configure(p, self.rate);
    }
}

impl Effect for Maximizer {
    /// The mode's own delay plus the true-peak stage's, as the stage always runs its look-ahead
    fn latency(&self) -> u32 {
        (self.core.latency() + 2 * self.stage.half) as u32
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let gliding = self.gliding();
        if !gliding {
            let p = self.params_at(0, n);
            self.configure(&p);
        }
        let (true_peak, dither, listen) = (self.knobs.on(TRUE_PEAK), self.knobs.on(DITHER), self.knobs.on(LISTEN));
        for (f, frame) in frames.iter_mut().enumerate() {
            if gliding {
                let p = self.params_at(f, n);
                self.configure(&p);
            }
            let latency = self.core.delay() + (2 * self.stage.half) as f32;
            let x = *frame;
            let (y, g_mode) = self.core.frame(x);
            let (z, g_stage) = self.stage.frame(y, true_peak);
            let processed = if dither { self.dither.apply(z) } else { z };
            let out = self.compare.step(x, processed, latency, listen);
            *frame = out;
            self.meter[0] = self.meter[0].min(g_mode.min(g_stage));
            self.meter[1] = self.meter[1].max(out[0].abs().max(out[1].abs()));
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.core.reset();
        self.stage.reset();
        self.compare.reset();
        self.meter = [1.0, 0.0];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.low != self.low {
            return false;
        }
        self.knobs.adopt(&old.knobs);
        self.core.adopt(&mut old.core);
        std::mem::swap(&mut self.stage, &mut old.stage);
        std::mem::swap(&mut self.compare, &mut old.compare);
        self.dither.state = old.dither.state;
        true
    }

    /// The largest gain reduction since the last frame, in dB, and the output's peak (linear)
    fn display(&mut self, frame: &mut [u8]) {
        let reduction = (-20.0 * self.meter[0].max(1e-6).log10()).max(0.0);
        put_f32s(frame, &[reduction, self.meter[1]]);
        self.meter = [1.0, 0.0];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let low = low_latency::read(state)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Maximizer::new(knobs, mode, rate, low)))
}
