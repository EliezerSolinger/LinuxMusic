//! Scatter Delay: two texture delays of the LADSPA sets in one rack unit, each a mode of its own. The unit (its rack
//! face: a 90s digital multi-effect rack, the 'ambient' page) has both algorithms ported from their C sources, sample by
//! sample against the compiled originals (tests/scatter_delay.rs):
//!
//! - DELAYORAMA (swh `delayorama_1402`, Steve Harris, GPL): a bank of up to 128 taps on one delay line of 6 s. The taps
//!   start at the first delay and spread over the range: the n-th tap sits at the sum of the n first gaps, the gaps
//!   growing by the delay change (a factor per tap); each tap's level grows by the amplitude change. Random delay and
//!   amplitude (a percentage each) move every tap off its place, drawn from the seed. A feedback loop runs the taps'
//!   sum back into the line. The wet (dry/wet mix) mixes the taps with the dry input.
//! - GRANULAR (CMT `grain_scatter`, Richard W. E. Furse, GPL-2.0-or-later, the Computer Music Toolkit): the input is
//!   cut into grains, each an attack and decay ramp over a read of the input's history, scattered
//!   around the present by up to `scatter` seconds. Density is grains per second, drawn each period as a normal
//!   distribution around the mean. Wet only: the grains are the sound.
//!
//! Both are mono algorithms: each side of a stereo channel runs its own copy, fed its own side (a mono channel is the
//! mono build of the pair, one signal on both sides, averaged by the processor).
//!
//! Arithmetic: the original of each is kept operation by operation where it matters. The swh plugin is built with
//! `-ffast-math`, and its own rounding is not reproduced; the CMT grains are built without it. The random numbers are
//! the C library's `rand()` on the reference platform, the Park-Miller generator (seed 1 at the start, `srand(0)` seeds
//! it with the library's stand-in value): each lane has its own, so the two sides of a stereo channel are two
//! instances. Delayorama reseeds at each change of its taps (as the original's `srand` does); the grains draw from the
//! stream of their lane.
//!
//! The original draws the grain count once per block of the host, and rounds it to a whole number: its mean per block is
//! density x block / rate, so below about one grain per block it never sounds (at 256 frames, density 10 is silent).
//! The port draws once per period instead, the period being the smallest whole number of 256-frame blocks that holds
//! one grain on average (`period_frames`: 4864 frames at density 10, 6144 at 8). Its A/B references are the original
//! compiled at that block length (the renderer built with the same block: the original's own algorithm at the
//! period). The period is counted from the start of the lane, so the result does not depend on the host's blocks.
//! The Delayorama's change of taps crossfades over 256 frames from the change, as the original does over its block of
//! that length (the renderer's).
//!
//! Departures from the originals, each a fix of a defect (none is hit at the defaults, nor by the A/B):
//! - the grain count, as above (the original is silent below one grain per block);
//! - a grain whose attack reaches its length (CMT sets its decay to 0, so the grain keeps its level forever and the
//!   list of grains grows without end): the attack is shortened to half the length, and the grain decays to zero at its
//!   end;
//! - a grain of zero length (CMT divides by it: NaN in the output): no grain is made, the draws are still taken;
//! - the Delayorama's tap sum is held to +-16 (a runaway: 128 taps at one level, fed back, grow without end; the
//!   original's output is that sum); below the ceiling nothing changes;
//! - a change of taps while the fades of earlier changes run: the taps are kept in a ring of four sets, each change
//!   fading its set in over 256 frames while the older sets fade out from their weights, so the output is continuous
//!   at every change (the original cannot change twice in a block). When all four still sound, the set of least weight
//!   is recycled and its weight is cut at once (a step of that weight times its taps: only under a sweep faster than
//!   the fades). A pool of 256 grains at most (the original has no limit; at the ranges of the knobs a few are live);
//! - the Delayorama's input gain, feedback and mix glide over the piece in which they change (the original steps them
//!   per block: a change of the mix at a block's start is a click); the same values at the piece's end, so the A/B
//!   holds its controls constant and is unaffected;
//! - the Delayorama's feedback and tap sum are flushed to zero below 1e-30: a tail decays into denormal numbers
//!   otherwise (33 000 of them in a 20 s tail of a test sound, slow on the processor, and a tail that never ends);
//! - `reset` clears the taps and the random stream (the original keeps the taps of the old run, which still sound in the
//!   first block after a reset).
//!
//! The grains read the input from up to `scatter` seconds before their place: before the input has that much history
//! the reads are of the silence before it (as in the original), so at the default 2.5 s scatter the first seconds of a
//! sound are quiet.
//!
//! Latency: none (the delays look back, nothing is looked ahead).
//!
//! State, version 1: parameters `seed` (0 to 1000, 0), `inGain` (-96 to 24 dB, 0), `feedback` (0 to 100 %, 0), `taps`
//! (2 to 128, 2), `firstDelay` (0 to 5 s, 0), `delayRange` (0.0001 to 6 s, 6), `delayChange` (0.2 to 5, 1),
//! `delayRandom` (0 to 100 %, 0), `ampChange` (0.2 to 5, 1), `ampRandom` (0 to 100 %, 0), `wet` (0 to 1, 1); `density`
//! (0 to 10 grains/s, 10), `scatter` (0 to 5 s, 2.5), `grainLength` (0 to 0.2 s, 0.2), `grainAttack` (0 to 0.05 s,
//! 0.05); field `mode` (`delayorama`, `granular`; `delayorama`). A change of mode rebuilds the unit. The window's live
//! frame: the output's peak of the left and the right side, and the most grains alive since the last frame, three
//! little-endian `f32`.
//!
//! Ported from the LADSPA sources (`legado/plugins/LadspaEffect/swh/ladspa/delayorama_1402.{xml,c}` with the
//! `ladspa-util.h` helpers, and `legado/plugins/LadspaEffect/cmt/cmt/src/grain.cpp` with `utils.h`).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use lm_dsp::small_effects::Ramp;

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, raise_peaks};

pub const ID: &str = "scatterdelay";

// The parameters, in the schema's order
const SEED: usize = 0;
const IN_GAIN: usize = 1;
const FEEDBACK: usize = 2;
const TAPS: usize = 3;
const FIRST_DELAY: usize = 4;
const DELAY_RANGE: usize = 5;
const DELAY_CHANGE: usize = 6;
const DELAY_RANDOM: usize = 7;
const AMP_CHANGE: usize = 8;
const AMP_RANDOM: usize = 9;
const WET: usize = 10;
const DENSITY: usize = 11;
const SCATTER: usize = 12;
const GRAIN_LENGTH: usize = 13;
const GRAIN_ATTACK: usize = 14;

const KEYS: [&str; 15] = [
    "seed",
    "inGain",
    "feedback",
    "taps",
    "firstDelay",
    "delayRange",
    "delayChange",
    "delayRandom",
    "ampChange",
    "ampRandom",
    "wet",
    "density",
    "scatter",
    "grainLength",
    "grainAttack",
];

const MODE_KEYS: [&str; 2] = ["delayorama", "granular"];

/// The two algorithms
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Delayorama,
    Granular,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Delayorama => "delayorama",
            Mode::Granular => "granular",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        match key {
            "delayorama" => Some(Mode::Delayorama),
            "granular" => Some(Mode::Granular),
            _ => None,
        }
    }
}

/// LADSPA's `RAND_MAX` on the reference platform
const RAND_MAX: i64 = 2_147_483_647;
/// The Delayorama's tap count limits (LIMIT of the original)
const N_TAPS: usize = 128;
/// The reference block: the crossfade of a change of taps, and the grain draws' grid, in frames
const GRID: u64 = 256;
/// The delay line's length in seconds (both algorithms: Delayorama's 6 s buffer, the grains' history)
const HISTORY_S: f32 = 6.0;
/// The Delayorama's runaway ceiling: the tap sum is held to +-16 (+24 dBFS); no sound in use reaches it
const LOOP_CEILING: f32 = 16.0;
/// The grains' longest scatter (CMT's GRAIN_MAXIMUM_SCATTER)
const MAX_SCATTER_S: f32 = 5.0;
/// The quality of the grain count's normal distribution (CMT's GRAIN_NORMAL_RV_QUALITY)
const NORMAL_QUALITY: u32 = 16;
/// The most grains alive at once (a fixed pool)
const MAX_GRAINS: usize = 256;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.scatterdelay.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    // (a change of mode is a different algorithm: the unit is rebuilt and the old sound is not carried over)
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:scatterdelay", 1)
            .param(ParamSpec::new("seed", 0.0, 1000.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("inGain", -96.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new("feedback", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("taps", 2.0, N_TAPS as f64, 2.0).scale(Scale::Stepped))
            .param(ParamSpec::new("firstDelay", 0.0, 5.0, 0.0).unit("s"))
            .param(ParamSpec::new("delayRange", 0.0001, 6.0, 6.0).scale(Scale::Log).unit("s"))
            .param(ParamSpec::new("delayChange", 0.2, 5.0, 1.0))
            .param(ParamSpec::new("delayRandom", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("ampChange", 0.2, 5.0, 1.0))
            .param(ParamSpec::new("ampRandom", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("wet", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("density", 0.0, 10.0, 10.0).unit("gr/s"))
            .param(ParamSpec::new("scatter", 0.0, MAX_SCATTER_S as f64, 2.5).unit("s"))
            .param(ParamSpec::new("grainLength", 0.0, 0.2, 0.2).unit("s"))
            .param(ParamSpec::new("grainAttack", 0.0, 0.05, 0.05).unit("s"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Delayorama.key())),
    ]
}

/// The C library's `rand()` on the reference platform: the Park-Miller minimal standard (Schrage's form, as the BSD
/// libc writes it), seed 1 at the start. `srand(0)` is the library's stand-in seed 123459876 (the generator cannot be
/// seeded with 0).
#[derive(Clone)]
struct Rand(i64);

impl Rand {
    fn new() -> Self {
        Self(1)
    }

    fn srand(&mut self, seed: i64) {
        self.0 = seed;
    }

    fn next(&mut self) -> i64 {
        let x = if self.0 == 0 { 123_459_876 } else { self.0 };
        let hi = x / 127_773;
        let lo = x % 127_773;
        let mut x = 16_807 * lo - 2_836 * hi;
        if x < 0 {
            x += 0x7fff_ffff;
        }
        self.0 = x;
        x & 0x7fff_ffff
    }
}

/// LADSPA's `DB_CO`: the gain of a level in dB, 0 at -90 and under
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10f32.powf(g * 0.05) } else { 0.0 }
}

/// LADSPA's `f_clamp` (the swh helper, the same arithmetic)
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut x = x1 + a + b;
    x -= x2;
    x * 0.5
}

/// A dB ramp taken to linear gains: the gain glides between its two ends over the piece
fn gain_ramp(r: Ramp) -> Ramp {
    Ramp { from: db_co(r.from), to: db_co(r.to) }
}

/// A ramp scaled by a constant (a percentage taken to a fraction)
fn scale_ramp(r: Ramp, by: f32) -> Ramp {
    Ramp { from: r.from * by, to: r.to * by }
}

/// A value under 1e-30 is zero: the feedback's tail decays to it and stops, rather than running on in denormal numbers
/// (slow on the processor, and a tail that never ends)
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

/// `f_round` of the swh helpers (`lrintf`: to the nearest, ties to even)
fn f_round(x: f32) -> i64 {
    x.round_ties_even() as i64
}

/// The Delayorama's delay line: 6 s, in samples (the original's `buffer_size`)
fn delay_size(sample_rate: u32) -> usize {
    (HISTORY_S * sample_rate as f32) as usize
}

/// The Delayorama's tap: a delay in samples and a gain
#[derive(Clone, Copy, Default)]
struct Tap {
    delay: usize,
    gain: f32,
}

/// The settings that make the taps: a change of any of them rebuilds the taps (the original's `recalc`)
#[derive(Clone, Copy, Default, PartialEq)]
struct Applied {
    ntaps: usize,
    start: f32,
    range: f32,
    delay_scale: f32,
    gain_scale: f32,
    seed: f32,
    gain_rand: f32,
    delay_rand: f32,
}

/// The Delayorama's settings of a piece
#[derive(Clone, Copy)]
struct DelaySet {
    coef: Ramp,
    feedback: Ramp,
    wet: Ramp,
    applied: Applied,
}

/// The length of a grain period at `density` grains a second: the smallest whole number of 256-frame blocks holding one
/// grain on average (at most a second). The original rounds its count per host block, so a block shorter than about
/// `1 / density` seconds never sounds (at 256 frames its density 10 is silent); a period of this length keeps the count
/// meaningful at any density, and at density 10 it is 19 blocks (4864 frames)
fn period_frames(density: f32, sample_rate: f32) -> u64 {
    let block = GRID as f64;
    let max_blocks = (f64::from(sample_rate) / block).ceil().max(1.0);
    let blocks = if density > 0.0 {
        (f64::from(sample_rate) / (f64::from(density) * block)).ceil().clamp(1.0, max_blocks)
    } else {
        max_blocks
    };
    (blocks * block) as u64
}

/// The index `d` samples before `pos` in a ring of `size`
fn back(pos: usize, d: usize, size: usize) -> usize {
    if pos >= d { pos - d } else { pos + size - d }
}

/// The tap sets a lane keeps: a ring of this many (preallocated). A change of taps builds into the set of least weight
/// and fades it in over `GRID` frames while every older set fades out from the weight it had at the change, so the
/// weights always sum to one and the output never steps at a change, however often the taps change
const RING: usize = 4;

/// One tap set: its taps (the first `n` are in use)
#[derive(Clone, Copy)]
struct TapSet {
    taps: [Tap; N_TAPS],
    n: usize,
}

impl Default for TapSet {
    fn default() -> Self {
        Self { taps: [Tap::default(); N_TAPS], n: 0 }
    }
}

/// One side of the Delayorama: the delay line, the ring of tap sets and their fades
struct DelayLane {
    buf: Vec<f32>,
    pos: usize,
    sets: [TapSet; RING],
    /// Each set's weight at the latest change (the older sets fade out from these); the newest set starts from 0
    start: [f32; RING],
    /// The set the latest change built: it fades in
    newest: usize,
    /// The frames since the latest change, counted up to `GRID` (the fade's length)
    since: usize,
    last_out: f32,
    rng: Rand,
    applied: Applied,
    sample_rate: f32,
}

impl DelayLane {
    fn new(sample_rate: u32) -> Self {
        Self {
            buf: vec![0.0; delay_size(sample_rate)],
            pos: 0,
            sets: [TapSet::default(); RING],
            start: [1.0, 0.0, 0.0, 0.0],
            newest: 0,
            since: GRID as usize,
            last_out: 0.0,
            rng: Rand::new(),
            applied: Applied::default(),
            sample_rate: sample_rate as f32,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.sets = [TapSet::default(); RING];
        self.start = [1.0, 0.0, 0.0, 0.0];
        self.newest = 0;
        self.since = GRID as usize;
        self.last_out = 0.0;
        self.rng = Rand::new();
        self.applied = Applied::default();
    }

    /// The weight of a set now: the newest fades in from 0 to 1 over `GRID` frames, the others fade out from their
    /// start weight to 0 over the same frames
    fn weight(&self, set: usize) -> f32 {
        let xf = self.since.min(GRID as usize) as f32 / GRID as f32;
        if set == self.newest { xf } else { self.start[set] * (1.0 - xf) }
    }

    /// A change of taps: the set of least weight is rebuilt (the original's `recalc` block, with its `srand`) and fades
    /// in; the others fade out from their weights now. The set recycled is cut from its weight at once when it still
    /// sounds (only when all the ring's sets sound at once: a sweep faster than the fades)
    fn change(&mut self, a: &Applied) {
        let mut now = [0.0f32; RING];
        for (set, w) in now.iter_mut().enumerate() {
            *w = self.weight(set);
        }
        let slot = (0..RING).min_by(|&x, &y| now[x].total_cmp(&now[y])).unwrap_or(0);
        self.start = now;
        self.start[slot] = 0.0;
        self.build(a, slot);
        self.newest = slot;
        self.since = 0;
        self.applied = *a;
    }

    /// Builds the taps of `a` into `slot`
    fn build(&mut self, a: &Applied, slot: usize) {
        let size = self.buf.len();
        self.rng.srand(f_round(a.seed));
        let n = a.ntaps;
        let top = (size - 1) as f32;
        let mut delay_base = a.start * self.sample_rate;
        if delay_base + a.range > top {
            delay_base = top - a.range;
        }
        let mut gain: f32 =
            if a.gain_scale <= 1.0 { 1.0 } else { (1.0 / f64::from(a.gain_scale).powf((n - 1) as f64)) as f32 };
        let delay_fix: f32 = if a.delay_scale == 1.0 {
            a.range / (n - 1) as f32
        } else {
            let num = a.range * (a.delay_scale - 1.0);
            (f64::from(num) / (f64::from(a.delay_scale).powf((n - 1) as f64) - 1.0)) as f32
        };
        let mut delay: f32 = 1.0;
        let mut delay_sum: f32 = 0.0;
        let set = &mut self.sets[slot];
        for i in 0..n {
            let g_rand = (1.0 - a.gain_rand) + (self.rng.next() as f32) / (RAND_MAX as f32) * 2.0 * a.gain_rand;
            let d_rand = (1.0 - a.delay_rand) + (self.rng.next() as f32) / (RAND_MAX as f32) * 2.0 * a.delay_rand;
            let t = delay_base + delay_sum * delay_fix * d_rand;
            set.taps[i] = Tap { delay: (t as usize).min(size - 1), gain: gain * g_rand };
            delay_sum += delay;
            delay *= a.delay_scale;
            gain *= a.gain_scale;
        }
        set.n = n;
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, s: &DelaySet) {
        let size = self.buf.len();
        let len = frames.len();
        if s.applied != self.applied {
            self.change(&s.applied);
        }
        let mut out = self.last_out;
        for (i, frame) in frames.iter_mut().enumerate() {
            let (coef, feedback, wet) = (s.coef.at(i, len), s.feedback.at(i, len), s.wet.at(i, len));
            let x = frame[ch];
            self.buf[self.pos] = x * coef + flush(out * feedback);
            if self.since < GRID as usize {
                self.since += 1;
            }
            let mut o = 0.0f32;
            for k in 0..RING {
                let w = self.weight(k);
                if w == 0.0 {
                    continue;
                }
                let set = &self.sets[k];
                let mut sum = 0.0f32;
                for t in &set.taps[..set.n] {
                    sum += self.buf[back(self.pos, t.delay, size)] * t.gain;
                }
                o += sum * w;
            }
            // the runaway ceiling: a feedback whose taps sum above it (128 taps at the same level, fed back) would grow
            // without end; below it nothing changes
            o = flush(o.clamp(-LOOP_CEILING, LOOP_CEILING));
            out = o;
            frame[ch] = x + wet * (o - x);
            self.pos += 1;
            if self.pos == size {
                self.pos = 0;
            }
        }
        self.last_out = out;
    }
}

/// The Granular's settings of a piece
#[derive(Clone, Copy)]
struct GrainSet {
    /// Grains per second (BOUNDED_BELOW 0)
    density: f32,
    /// The scatter in samples plus one: a grain's read is up to `width - 1` samples before its place
    width: i64,
    /// The grain's length and attack, in samples
    len: i64,
    attack: i64,
    sample_rate: f32,
}

/// One grain: a read of the history, with its ramp (CMT's `Grain`: the attack and decay slopes, the running level)
#[derive(Clone, Copy)]
struct Grain {
    /// The frame it starts sounding at (it is made a few frames before, at the period's offset)
    start: u64,
    read: usize,
    len: i64,
    attack: i64,
    a_slope: f32,
    d_slope: f32,
    run: i64,
    amp: f32,
}

impl Grain {
    /// The level at the grain's running time, computed in closed form (the original does so at each block's start)
    fn closed_form(&self) -> f32 {
        if self.run < self.attack {
            self.a_slope * self.run as f32
        } else {
            self.d_slope * (self.len - self.run) as f32
        }
    }
}

/// The slopes of a grain of `len` samples with `attack` (the original's constructor, its attack shortened where it would
/// keep the grain forever)
fn slopes(len: i64, attack: i64) -> (i64, f32, f32) {
    if attack <= 0 {
        return (0, 0.0, (1.0 / (len as f64)) as f32);
    }
    let attack = if attack >= len { len / 2 } else { attack };
    if attack <= 0 {
        return (0, 0.0, (1.0 / (len as f64)) as f32);
    }
    (attack, (1.0 / (attack as f64)) as f32, (1.0 / ((len - attack) as f64)) as f32)
}

/// One side of the Granular: the history, the grains alive, the random stream
struct GrainLane {
    buf: Vec<f32>,
    mask: usize,
    /// The frame counter (the grains' grid is counted from the start of the lane)
    t: u64,
    /// The frame at which the next period starts
    next_period: u64,
    grains: Vec<Grain>,
    rng: Rand,
    /// The most grains alive since the last frame of the window
    peak_grains: usize,
}

impl GrainLane {
    fn new(sample_rate: u32) -> Self {
        // the history: the first power of two that holds six seconds (CMT's buffer)
        let min = (sample_rate as f32 * HISTORY_S) as usize;
        let size = min.next_power_of_two();
        Self {
            buf: vec![0.0; size],
            mask: size - 1,
            t: 0,
            next_period: 0,
            grains: Vec::with_capacity(MAX_GRAINS),
            rng: Rand::new(),
            peak_grains: 0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.t = 0;
        self.next_period = 0;
        self.grains.clear();
        self.rng = Rand::new();
        self.peak_grains = 0;
    }

    /// The draws of a period (the original's per-block work): the grains' level is taken afresh, the count is drawn
    /// from the normal distribution, and each new grain gets its offset in the period and its scatter
    fn period(&mut self, t: u64, s: &GrainSet) {
        let frames = period_frames(s.density, s.sample_rate);
        self.next_period = t + frames;
        for g in self.grains.iter_mut() {
            if g.start <= t {
                g.amp = g.closed_form();
            }
        }
        let mut dv = 0.0f64;
        for _ in 0..NORMAL_QUALITY {
            dv += self.rng.next() as f64;
        }
        let mean = f64::from((s.density * frames as f32) / s.sample_rate);
        let rv = mean + mean * (dv / RAND_MAX as f64 - f64::from(NORMAL_QUALITY) * 0.5);
        if rv <= 0.0 {
            return;
        }
        let count = (0.5 + rv) as u64;
        for _ in 0..count {
            let offset = (self.rng.next() % frames as i64) as u64;
            let scatter = (self.rng.next() % s.width) as u64;
            if s.len > 0 && self.grains.len() < MAX_GRAINS {
                let (attack, a_slope, d_slope) = slopes(s.len, s.attack);
                let start = t + offset;
                let mut g = Grain {
                    start,
                    read: (start.wrapping_sub(scatter) as usize) & self.mask,
                    len: s.len,
                    attack,
                    a_slope,
                    d_slope,
                    run: 0,
                    amp: 0.0,
                };
                g.amp = g.closed_form();
                self.grains.push(g);
            }
        }
        self.peak_grains = self.peak_grains.max(self.grains.len());
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, s: &GrainSet) {
        for frame in frames.iter_mut() {
            let t = self.t;
            self.buf[(t as usize) & self.mask] = frame[ch];
            if t == self.next_period {
                self.period(t, s);
            }
            let mask = self.mask;
            let buf = &self.buf;
            let mut sum = 0.0f32;
            self.grains.retain_mut(|g| {
                if g.start > t {
                    return true;
                }
                // (a grain past its end is gone: the original's `isFinished`)
                if g.amp < 0.0 {
                    return false;
                }
                sum += g.amp * buf[g.read];
                g.read = (g.read + 1) & mask;
                if g.run < g.attack {
                    g.amp += g.a_slope;
                } else {
                    g.amp -= g.d_slope;
                }
                g.run += 1;
                true
            });
            frame[ch] = sum;
            self.t += 1;
        }
    }
}

/// The unit's algorithm: one engine, two sides
enum Engine {
    Delayorama([DelayLane; 2]),
    Granular([GrainLane; 2]),
}

/// The scatter delay: its mode's algorithm on each side, the knobs and the live frame
pub struct ScatterDelay {
    knobs: Knobs<15>,
    mode: Mode,
    sample_rate: u32,
    engine: Engine,
    peaks: [f32; 2],
}

impl std::fmt::Debug for ScatterDelay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScatterDelay").field("mode", &self.mode).finish_non_exhaustive()
    }
}

impl ScatterDelay {
    fn new(knobs: Knobs<15>, mode: Mode, sample_rate: u32) -> Self {
        let engine = match mode {
            Mode::Delayorama => Engine::Delayorama([DelayLane::new(sample_rate), DelayLane::new(sample_rate)]),
            Mode::Granular => Engine::Granular([GrainLane::new(sample_rate), GrainLane::new(sample_rate)]),
        };
        Self { knobs, mode, sample_rate, engine, peaks: [0.0; 2] }
    }

    /// The Delayorama's settings of the piece (the knobs as they are: the original reads them at each block's start)
    fn delay_set(&self) -> DelaySet {
        let k = &self.knobs;
        let sr = self.sample_rate as f32;
        let top = (delay_size(self.sample_rate) - 1) as f32;
        let ntaps = f_round(k.get(TAPS)).clamp(2, N_TAPS as i64) as usize;
        DelaySet {
            coef: gain_ramp(k.ramp(IN_GAIN)),
            feedback: scale_ramp(k.ramp(FEEDBACK), 0.01),
            wet: k.ramp(WET),
            applied: Applied {
                ntaps,
                start: k.get(FIRST_DELAY),
                range: f_clamp(k.get(DELAY_RANGE) * sr, 0.0, top),
                delay_scale: k.get(DELAY_CHANGE),
                gain_scale: k.get(AMP_CHANGE),
                seed: k.get(SEED),
                gain_rand: k.get(AMP_RANDOM) * 0.01,
                delay_rand: k.get(DELAY_RANDOM) * 0.01,
            },
        }
    }

    /// The grains' settings of the piece
    fn grain_set(&self) -> GrainSet {
        let k = &self.knobs;
        let sr = self.sample_rate as f32;
        let scatter = k.get(SCATTER).clamp(0.0, MAX_SCATTER_S);
        let len = k.get(GRAIN_LENGTH).max(0.0);
        let attack = k.get(GRAIN_ATTACK).max(0.0);
        GrainSet {
            density: k.get(DENSITY).max(0.0),
            width: (sr * scatter) as i64 + 1,
            len: (sr * len) as i64,
            attack: (sr * attack) as i64,
            sample_rate: sr,
        }
    }
}

impl Effect for ScatterDelay {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let delay = self.delay_set();
        let grain = self.grain_set();
        match &mut self.engine {
            Engine::Delayorama(lanes) => {
                for (ch, lane) in lanes.iter_mut().enumerate() {
                    lane.run(frames, ch, &delay);
                }
            }
            Engine::Granular(lanes) => {
                for (ch, lane) in lanes.iter_mut().enumerate() {
                    lane.run(frames, ch, &grain);
                }
            }
        }
        raise_peaks(&mut self.peaks, frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        match &mut self.engine {
            Engine::Delayorama(lanes) => lanes.iter_mut().for_each(DelayLane::reset),
            Engine::Granular(lanes) => lanes.iter_mut().for_each(GrainLane::reset),
        }
        self.peaks = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let grains = match &mut self.engine {
            Engine::Delayorama(_) => 0.0,
            Engine::Granular(lanes) => {
                let peak = lanes.iter().map(|l| l.peak_grains).max().unwrap_or(0);
                for lane in lanes.iter_mut() {
                    lane.peak_grains = lane.grains.len();
                }
                peak as f32
            }
        };
        put_f32s(frame, &[self.peaks[0], self.peaks[1], grains]);
        self.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(ScatterDelay::new(knobs, mode, rate)))
}
