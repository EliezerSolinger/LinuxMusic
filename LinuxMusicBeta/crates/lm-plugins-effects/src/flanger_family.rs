//! Flanger family: four flangers of the swh set in one rack unit, each a mode of its own. The unit (its rack face: a
//! 70s stomp-box flanger with a big sweep knob) has the four algorithms ported from their C sources, sample by sample
//! against the compiled originals (tests/flanger_family.rs):
//!
//! - FLANGER (swh `flanger`, Steve Harris, GPL): a delay line read at a base delay (`flBase`, ms) plus a swept part
//!   (`flSweep`, the maximum slowdown in ms) driven by a law: two random peaks per LFO period (`flRate`, Hz), joined
//!   by sin^2 segments; cube-interpolated reads, feedback (`flFeedback`, -1 to 1).
//! - DJ (swh `djFlanger`, Steve Harris, GPL): a sine-driven delay (`djPeriod` s, `djDepth` ms) mixed 50/50 with the
//!   input, always on (the mixer's flanger), feedback in per cent (`djFeedback`), and a reset of the LFO phase on the
//!   rising edge of `djReset`.
//! - RETRO (swh `retroFlange`, Steve Harris, GPL): a model of a tape flanged by hand: a 1 ms tape loop read with a
//!   varispeed that the law stalls (`rtStall`, ms; `rtFreq`, Hz), a tape saturation and a one-pole-pair colouring
//!   of the delay; no feedback.
//! - GIANT (swh `giantFlange`, Steve Harris, GPL): two delays, each swept by its own LFO (`gfFreq1`/`gfDelay1`,
//!   `gfFreq2`/`gfDelay2`, up to 10.5 s), with feedback (`gfFeedback`, %), a dry/wet mix (`gfWet`) and `gfDouble`
//!   for twice the range at a cost in quality. The line keeps 16 bits (x 16384) and clips the feedback like the
//!   original.
//!
//! Twists of the unit (both at the defaults of the original, so the A/B holds):
//! - TEMPO SYNC (`sync`, a note value, the tremolo's): with a note value chosen, the flanger's law and the DJ's LFO
//!   run at that many cycles per beat of the host's tempo (`flRate` and `djPeriod` are then not used); while the
//!   transport plays, the phase is the transport's tick, so the sweep lines up with the bar; stopped, it free-runs.
//!   RETRO and GIANT have no sync (their LFOs are the originals').
//! - THROUGH-ZERO (`flZero`, the flanger's): the sweep is centred on the input instead of on the base delay: the
//!   delayed copy runs from `D - depth` to `D + depth` around a fixed delay `D` (10 ms, the unit's latency, see
//!   [`Effect::latency`]), the input is taken at `D` too, and the output is the mean of the two, so the copies pass
//!   through coincidence (through zero): the notches run the other way. Depth is limited to 9.9 ms (4 samples are kept
//!   for the interpolation).
//! - KILL CROSSFADER (`djMix`, `djKill`, the DJ's): the output is a crossfade between the input (0 %) and the flanger
//!   (100 %); the kill switch turns the crossfader to the input (a DJ's kill), with a glide of 10 ms either way. At the
//!   defaults (100 %, off) the output is the flanger alone.
//!
//! Each side of a stereo channel is an algorithm of its own, fed its own side (a mono channel's copy is fed both sides
//! alike). The LADSPA sources were built with `-O3 -ffast-math` (swh's CMakeLists); the arithmetic here is the same
//! order of operations in `f32`, the reference's `rand()` is taken as Park-Miller (seed 1), and the original's per-block
//! state (the delay ramp of the flanger, the sync edge of the DJ, the parameters of the giant's block) is kept on blocks
//! of 256 frames counted from the start, which is the renderer's block size, so the output does not depend on the
//! host's block size.
//!
//! Latency: none, except the through-zero switch on the flanger (10 ms, `flZero`), which the host is told of.
//!
//! State, version 1: parameters `flBase` (0.1 to 25 ms, 6.325), `flSweep` (0 to 10 ms, 2.5), `flRate` (0.05 to 100 Hz,
//! log, 0.33437), `flFeedback` (-1 to 1, 0.5: the original's 0 leaves the line unheard, so the unit's default is a classic flange), `flZero` (0 or 1, 0), `djReset` (0 or 1, 0), `djPeriod` (0.1 to 32 s, 1),
//! `djDepth` (1 to 5 ms, 4), `djFeedback` (-100 to 100 %, 0), `djMix` (0 to 100 %, 100), `djKill` (0 or 1, 0),
//! `rtStall` (0 to 10 ms, 2.5), `rtFreq` (0.5 to 8 Hz, 1), `gfDouble` (0 or 1, 0), `gfFreq1`, `gfFreq2` (0 to 30 Hz, 1),
//! `gfDelay1` (0 to 10.5 s, 2.625), `gfDelay2` (0 to 10.5 s, 0), `gfFeedback` (-100 to 100 %, 0), `gfWet` (0 to 1,
//! 0.5: the original's 0 is dry only, so the unit's default is a mix); fields `mode` (`flanger`, `dj`, `retro`,
//! `giant`; `flanger`) and `sync` (`free`, `whole`, `half`, `quarter`, `triplet`, `eighth`, `sixteenth`; `free`). A
//! change of mode or of sync rebuilds the unit (the sound of the old one is not carried over). The window's live frame:
//! the sweep's position (0 to 1) of the left side, and the output's peaks of the left and the right side, three
//! little-endian `f32`.
//!
//! Ported from `legado/plugins/LadspaEffect/swh/ladspa/{flanger_1191,dj_flanger_1438,retro_flange_1208,
//! giant_flange_1437}.c` with `ladspa-util.h` (the helpers here are its arithmetic).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use lm_dsp::small_effects::Ramp;

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s, raise_peaks};

pub const ID: &str = "flangerfamily";

// The parameters, in the schema's order
const FL_BASE: usize = 0;
const FL_SWEEP: usize = 1;
const FL_RATE: usize = 2;
const FL_FEEDBACK: usize = 3;
const FL_ZERO: usize = 4;
const DJ_RESET: usize = 5;
const DJ_PERIOD: usize = 6;
const DJ_DEPTH: usize = 7;
const DJ_FEEDBACK: usize = 8;
const DJ_MIX: usize = 9;
const DJ_KILL: usize = 10;
const RT_STALL: usize = 11;
const RT_FREQ: usize = 12;
const GF_DOUBLE: usize = 13;
const GF_FREQ1: usize = 14;
const GF_DELAY1: usize = 15;
const GF_FREQ2: usize = 16;
const GF_DELAY2: usize = 17;
const GF_FEEDBACK: usize = 18;
const GF_WET: usize = 19;
const N: usize = 20;

const KEYS: [&str; N] = [
    "flBase",
    "flSweep",
    "flRate",
    "flFeedback",
    "flZero",
    "djReset",
    "djPeriod",
    "djDepth",
    "djFeedback",
    "djMix",
    "djKill",
    "rtStall",
    "rtFreq",
    "gfDouble",
    "gfFreq1",
    "gfDelay1",
    "gfFreq2",
    "gfDelay2",
    "gfFeedback",
    "gfWet",
];

/// The four algorithms
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Flanger,
    Dj,
    Retro,
    Giant,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Flanger, Mode::Dj, Mode::Retro, Mode::Giant];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Flanger => "flanger",
            Mode::Dj => "dj",
            Mode::Retro => "retro",
            Mode::Giant => "giant",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 4] = ["flanger", "dj", "retro", "giant"];

/// The note values the sweeps can follow: how many cycles of the LFO in a beat (a quarter note)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    Free,
    Whole,
    Half,
    Quarter,
    Triplet,
    Eighth,
    Sixteenth,
}

impl Sync {
    pub const ALL: [Sync; 7] =
        [Sync::Free, Sync::Whole, Sync::Half, Sync::Quarter, Sync::Triplet, Sync::Eighth, Sync::Sixteenth];

    pub fn key(self) -> &'static str {
        match self {
            Sync::Free => "free",
            Sync::Whole => "whole",
            Sync::Half => "half",
            Sync::Quarter => "quarter",
            Sync::Triplet => "triplet",
            Sync::Eighth => "eighth",
            Sync::Sixteenth => "sixteenth",
        }
    }

    pub fn from_key(key: &str) -> Option<Sync> {
        Sync::ALL.into_iter().find(|s| s.key() == key)
    }

    /// Cycles of the LFO in a beat (0 for free)
    pub fn per_beat(self) -> f32 {
        match self {
            Sync::Free => 0.0,
            Sync::Whole => 0.25,
            Sync::Half => 0.5,
            Sync::Quarter => 1.0,
            Sync::Triplet => 1.5,
            Sync::Eighth => 2.0,
            Sync::Sixteenth => 4.0,
        }
    }
}

const SYNC_KEYS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.flangerfamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    // (a change of mode or of sync is a different algorithm or another rate: the unit is rebuilt)
    tests: TestHints { no_adopt: &["mode", "sync"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:flangerfamily", 1)
            .param(ParamSpec::new("flBase", 0.1, 25.0, 6.325).unit("ms"))
            .param(ParamSpec::new("flSweep", 0.0, 10.0, 2.5).unit("ms"))
            .param(ParamSpec::new("flRate", 0.05, 100.0, 0.33437).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("flFeedback", -1.0, 1.0, 0.5))
            .param(ParamSpec::new("flZero", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("djReset", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("djPeriod", 0.1, 32.0, 1.0).unit("s"))
            .param(ParamSpec::new("djDepth", 1.0, 5.0, 4.0).unit("ms"))
            .param(ParamSpec::new("djFeedback", -100.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("djMix", 0.0, 100.0, 100.0).unit("%"))
            .param(ParamSpec::new("djKill", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("rtStall", 0.0, 10.0, 2.5).unit("ms"))
            .param(ParamSpec::new("rtFreq", 0.5, 8.0, 1.0).unit("Hz"))
            .param(ParamSpec::new("gfDouble", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("gfFreq1", 0.0, 30.0, 1.0).unit("Hz"))
            .param(ParamSpec::new("gfDelay1", 0.0, 10.5, 2.625).unit("s"))
            .param(ParamSpec::new("gfFreq2", 0.0, 30.0, 1.0).unit("Hz"))
            .param(ParamSpec::new("gfDelay2", 0.0, 10.5, 0.0).unit("s"))
            .param(ParamSpec::new("gfFeedback", -100.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("gfWet", 0.0, 1.0, 0.5))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Flanger.key()))
            .field(FieldSpec::choice("sync", &SYNC_KEYS, Sync::Free.key())),
    ]
}

// ---- The arithmetic of ladspa-util.h, in f32 ----

const PI_F: f32 = 3.1415926;
const RAND_MAX_F: f32 = 2_147_483_647.0;

/// `f_clamp`: the branchless clip of swh's helpers
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut x = x1 + a + b;
    x -= x2;
    x * 0.5
}

/// `flush_to_zero`: denormals and the tiny go to zero
fn flush(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// `LIN_INTERP`: `a * (1 - f) + b * f` as the original writes it
fn lin(f: f32, a: f32, b: f32) -> f32 {
    a + f * (b - a)
}

/// `cube_interp`: cubic interpolation between the middle two of four points, at `fr`
fn cube(fr: f32, inm1: f32, input: f32, inp1: f32, inp2: f32) -> f32 {
    input
        + 0.5
            * fr
            * (inp1 - inm1
                + fr * (4.0 * inp1 + 2.0 * inm1 - 5.0 * input - inp2 + fr * (3.0 * (input - inp1) - inm1 + inp2)))
}

/// `f_sin_sq`: the fast sin^2 approximation of the original
fn sin_sq(angle: f32) -> f32 {
    // the shipped build fuses each multiply and add of the polynomial, and folds the last step
    // `(r * asqr + 1) * angle` into `r * asqr * angle + angle` (fast-math contraction and distribution)
    let asqr = angle * angle;
    let mut result = -2.39e-08f32;
    result = result.mul_add(asqr, 2.7526e-06);
    result = result.mul_add(asqr, -1.98409e-04);
    result = result.mul_add(asqr, 8.3333315e-03);
    result = result.mul_add(asqr, -1.666666664e-01);
    result = (result * asqr).mul_add(angle, angle);
    result * result
}

/// `f_round`: round to the nearest integer, ties to even (`lrintf`)
fn f_round(f: f32) -> i64 {
    f.round_ties_even() as i64
}

/// The reference's `rand()`: Park-Miller, seed 1, scaled to 0..1 as `(float)rand() / (float)RAND_MAX`
struct ParkMiller(u32);

impl ParkMiller {
    fn new() -> Self {
        Self(1)
    }

    fn next_unit(&mut self) -> f32 {
        self.0 = ((u64::from(self.0) * 16807) % 2_147_483_647) as u32;
        self.0 as f32 / RAND_MAX_F
    }
}

/// `f_pow2`: Andrew Simper's cubic approximation of 2^x, as the swh helpers write it (the union version)
fn f_pow2(x: f32) -> f32 {
    // (the fast-math build folds the constants: x + (3 << 22) - 0.5, rounded once)
    let tx = x + 12_582_911.5_f32;
    let lx = tx.to_bits() as i32 - 0x4b40_0000;
    let dx = x - lx as f32;
    let y = dx
        .mul_add(dx.mul_add(dx.mul_add(0.079_440_238_410_533_69, 0.224_494_337_302_845), 0.696_065_642_163_807_2), 1.0);
    f32::from_bits((y.to_bits() as i32).wrapping_add(((lx as u32) << 23) as i32) as u32)
}

/// `f_exp`: e^x through `f_pow2` (the helpers' approximation, not the libm's)
fn f_exp(x: f32) -> f32 {
    f_pow2(x * std::f32::consts::LOG2_E)
}

/// The swh `sat` of the retro's tape saturation
fn sat(x: f32, q: f32, dist: f32) -> f32 {
    if x == q {
        return 1.0 / dist + q / (1.0 - f_exp(dist * q));
    }
    (x - q) / (1.0 - f_exp(-dist * (x - q))) + q / (1.0 - f_exp(dist * q))
}

/// The through-zero switch's fixed delay, samples: 10 ms
fn tz_delay(sr: u32) -> usize {
    (sr as f32 * 0.01).round_ties_even() as usize
}

/// The sweep's law changed its period (the rate knob moved): the cycle's phase is kept, so the law glides instead of
/// jumping. `origin` is where the law's cycle counts from; the next peak's position is scaled to the new period
fn remap_law(count: i64, origin: &mut i64, next_pos: &mut i64, prev_pos: &mut i64, old_p: i64, new_p: i64) {
    let ratio = new_p as f64 / old_p as f64;
    let phase = (count - *origin).rem_euclid(old_p);
    *origin = count - (phase as f64 * ratio).round() as i64;
    *next_pos = count + ((*next_pos - count) as f64 * ratio).round() as i64;
    *prev_pos = count + ((*prev_pos - count) as f64 * ratio).round() as i64;
}

/// A glide of a delay of the flanger's line toward a changed base: the time constant, seconds
const BASE_GLIDE: f32 = 0.04;

/// The settings of a piece that depend on the transport
#[derive(Clone, Copy)]
struct Ctx {
    sr: u32,
    bpm: f64,
    tick: f64,
    ppq: u32,
    playing: bool,
    /// The sync's cycles per beat, 0 for free
    per_beat: f32,
}

impl Ctx {
    fn synced(&self) -> bool {
        self.per_beat > 0.0
    }

    /// Whether the phase is the transport's: synced and playing
    fn locked(&self) -> bool {
        self.synced() && self.playing
    }

    /// The position in cycles of the LFO, from the tick at the piece's start
    fn cycles(&self) -> f64 {
        self.tick / f64::from(self.ppq.max(1)) * f64::from(self.per_beat)
    }
}

/// The flanger's line: swh's delay line of the flanger, with its law
struct Swh {
    table: Vec<f32>,
    pos: i64,
    count: i64,
    next_peak: f32,
    next_pos: i64,
    prev_peak: f32,
    prev_pos: i64,
    old_d: i64,
    blk_target: i64,
    /// The input delayed by the through-zero switch's delay (length `tz_delay + 1`)
    dry: Vec<f32>,
    dry_w: usize,
    rng: ParkMiller,
    sweep: f32,
    was_locked: bool,
    /// The law's period in samples (0 before the first piece) and where its cycle counts from
    law_p: i64,
    origin: i64,
    /// The base delay's glide: where the last piece's target was, the delay now, and whether it is on its way
    last_t: i64,
    cur_d: f32,
    sliding: bool,
}

impl Swh {
    fn new(sr: u32) -> Self {
        // swh's size: the first power of two from 1024 that holds 40 ms
        let min_size = (sr as f32 * 0.04) as usize;
        let mut size = 1024usize;
        while size < min_size {
            size *= 2;
        }
        Self {
            table: vec![0.0; size],
            pos: 0,
            count: 0,
            next_peak: 1.0,
            next_pos: 10,
            prev_peak: 0.0,
            prev_pos: 0,
            old_d: 0,
            blk_target: 0,
            dry: vec![0.0; tz_delay(sr) + 1],
            dry_w: 0,
            rng: ParkMiller::new(),
            sweep: 0.0,
            was_locked: false,
            law_p: 0,
            origin: 0,
            last_t: -1,
            cur_d: 0.0,
            sliding: false,
        }
    }

    fn reset(&mut self) {
        self.table.fill(0.0);
        self.pos = 0;
        self.count = 0;
        self.next_peak = 1.0;
        self.next_pos = 10;
        self.prev_peak = 0.0;
        self.prev_pos = 0;
        self.old_d = 0;
        self.blk_target = 0;
        self.dry.fill(0.0);
        self.dry_w = 0;
        self.rng = ParkMiller::new();
        self.sweep = 0.0;
        self.law_p = 0;
        self.origin = 0;
        self.last_t = -1;
        self.cur_d = 0.0;
        self.sliding = false;
    }

    /// One side of a piece. `law` is the LFO's rate (the note's at the tempo, when synced), over the piece
    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, k: &Knobs<N>, cx: &Ctx, law: Ramp, through_zero: bool) {
        let sr = cx.sr as f32;
        let n = frames.len();
        let size = self.table.len() as i64;
        let mask = size - 1;
        // The law's period and the line's target delay, in samples
        let law_p_of = |f: f32| ((sr / f.max(1e-6)) as i64).max(1);
        if self.law_p == 0 {
            self.law_p = law_p_of(law.from);
        }
        let mut law_p = self.law_p;
        let base = f_round(k.get(FL_BASE)).clamp(0, 25);
        // the transport lock: the count snaps to the bar at the start of playing and on a jump (more than a tenth of a
        // law period off); the tick is whole, so a small error is left alone (the sound must not depend on where the
        // blocks fall, as the tremolo's phase)
        let target = (base * i64::from(cx.sr)) / 1000;
        if cx.locked() {
            // the bar's phase of the law, in samples: the tick is in beats, so a tempo change moves no phase (the sample
            // count is real time, and the law's period follows the tempo: the target is the cycles' fraction)
            let want = (cx.cycles().rem_euclid(1.0) * law_p as f64).round() as i64;
            // the law's phase is `count - origin`
            let err = (want - (self.count - self.origin)).rem_euclid(law_p);
            let err = if err > law_p / 2 { err - law_p } else { err };
            if !self.was_locked || err.abs() * 10 > law_p {
                // the phase moves by `err`: the origin and the peaks' positions move with it, so the law stays whole
                self.origin -= err;
                self.next_pos += err;
                self.prev_pos += err;
                // a jump is not a ramp: the delay is at its target from here
                self.old_d = target;
                self.blk_target = target;
                self.sliding = false;
            }
        }
        self.was_locked = cx.locked();
        // a moved base delay glides (the original's ramp is over a block of 256 and in whole milliseconds)
        if self.last_t < 0 {
            self.last_t = target;
        } else if self.last_t != target {
            self.last_t = target;
            self.sliding = true;
        }
        let slew_k = 1.0 - (-1.0 / (BASE_GLIDE * sr)).exp();
        let detune = k.ramp(FL_SWEEP);
        let fb_ramp = k.ramp(FL_FEEDBACK);
        let tz_len = tz_delay(cx.sr) as f32;
        let depth_max = if through_zero { tz_len - 4.0 } else { (size - target - 1) as f32 };
        let tz_d = tz_len;
        let dry_len = self.dry.len();
        for (fi, frame) in frames.iter_mut().enumerate() {
            let x = frame[ch];
            let lp = law_p_of(law.at(fi, n));
            if lp != law_p {
                remap_law(self.count, &mut self.origin, &mut self.next_pos, &mut self.prev_pos, law_p, lp);
                law_p = lp;
            }
            let depth = f_clamp(detune.at(fi, n) * sr * 0.001, 0.0, depth_max);
            let fb = f_clamp(fb_ramp.at(fi, n), -0.999, 0.999);
            if self.count & 255 == 0 {
                self.old_d = self.blk_target;
                self.blk_target = target;
            }
            let frac = (self.count & 255) as f32 / 256.0;
            let d_orig = (self.old_d as f32 + frac * ((target - self.old_d) as f32)) as i64;
            let d_base = if self.sliding {
                self.cur_d += (target as f32 - self.cur_d) * slew_k;
                if (target as f32 - self.cur_d).abs() < 0.5 {
                    self.sliding = false;
                    self.old_d = target;
                    self.blk_target = target;
                    self.cur_d = target as f32;
                }
                self.cur_d
            } else {
                self.cur_d = d_orig as f32;
                self.cur_d
            };
            let c = self.count - self.origin;
            if c % law_p == 0 {
                self.next_peak = self.rng.next_unit();
                self.next_pos = self.count + law_p;
            } else if c % law_p == law_p / 2 {
                self.prev_peak = self.rng.next_unit();
                self.prev_pos = self.count + law_p;
            }
            let n_ph = ((law_p - (self.next_pos - self.count).abs()) as f32 / law_p as f32).clamp(0.0, 1.0);
            let mut p_ph = n_ph + 0.5;
            while p_ph > 1.0 {
                p_ph -= 1.0;
            }
            let law_v = sin_sq(PI_F * p_ph) * self.prev_peak + sin_sq(PI_F * n_ph) * self.next_peak;
            self.sweep = law_v;
            // the read: the base and the sweep (through zero: the sweep centred on the fixed delay)
            let dp = if through_zero {
                self.pos as f32 - (tz_d + depth * (2.0 * law_v - 1.0))
            } else {
                (self.pos as f32 - d_base) - depth * law_v
            };
            let dp = if dp.is_finite() { dp } else { 0.0 };
            let dp_idx = f_round(dp - 0.5);
            let dp_frac = dp - dp_idx as f32;
            let t = |i: i64| self.table[(i & mask) as usize];
            let out = cube(
                dp_frac,
                t(dp_idx.wrapping_sub(1)),
                t(dp_idx),
                t(dp_idx.wrapping_add(1)),
                t(dp_idx.wrapping_add(2)),
            );
            let mut stored = flush(x + fb * out);
            if stored.is_nan() {
                stored = 0.0;
            }
            self.table[self.pos as usize] = stored;
            let y = if through_zero {
                self.dry[self.dry_w] = x;
                self.dry_w = (self.dry_w + 1) % dry_len;
                // the slot after the write holds the input of tz_d samples ago
                let dry = self.dry[self.dry_w];
                f_clamp(0.5 * (dry + out), -1.0, 1.0)
            } else {
                f_clamp(stored * 0.707, -1.0, 1.0)
            };
            frame[ch] = y;
            self.pos = (self.pos + 1) & mask;
            self.count += 1;
        }
        self.law_p = law_p;
    }
}

/// The DJ flanger: a sine-driven delay mixed with the input, a kill crossfader after it
struct Dj {
    buf: Vec<f32>,
    mask: u32,
    pos: u32,
    x: f32,
    y: f32,
    last_sync: bool,
    count: u64,
    mix: f32,
    primed: bool,
    sweep: f32,
    was_locked: bool,
}

impl Dj {
    fn new(sr: u32) -> Self {
        // the first power of two from 2048 that holds the 5 ms of the line and three more
        let want = sr as f32 * 0.005 + 3.0;
        let mut size = 2048usize;
        while (size as f32) < want {
            size *= 2;
        }
        Self {
            buf: vec![0.0; size],
            mask: (size - 1) as u32,
            pos: 0,
            x: 0.5,
            y: 0.0,
            last_sync: false,
            count: 0,
            mix: 1.0,
            primed: false,
            sweep: 0.5,
            was_locked: false,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.x = 0.5;
        self.y = 0.0;
        self.last_sync = false;
        self.count = 0;
        self.primed = false;
        self.sweep = 0.5;
        self.was_locked = false;
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, k: &Knobs<N>, cx: &Ctx) {
        let fs = cx.sr as f32;
        let n = frames.len();
        // the period, the depth and the feedback glide over the piece in which they changed
        let period = if cx.synced() {
            Ramp::constant((60.0 / (cx.bpm.max(1.0) * f64::from(cx.per_beat))) as f32)
        } else {
            k.ramp(DJ_PERIOD)
        };
        let depth = k.ramp(DJ_DEPTH);
        let feedback = k.ramp(DJ_FEEDBACK);
        let target = if k.on(DJ_KILL) { 0.0 } else { (k.get(DJ_MIX) / 100.0).clamp(0.0, 1.0) };
        if !self.primed {
            self.mix = target;
            self.primed = true;
        }
        let glide = 1.0 - (-1.0 / (0.01 * fs)).exp();
        if cx.locked() {
            // the LFO's phase is the transport's, snapped on a start or a jump of more than a tenth of a cycle (the
            // tick is whole: a small error is left alone)
            let target = cx.cycles().rem_euclid(1.0);
            let err = (target - (f64::from(self.y).atan2(f64::from(self.x)) / std::f64::consts::TAU).rem_euclid(1.0)
                + 0.5)
                .rem_euclid(1.0)
                - 0.5;
            if !self.was_locked || err.abs() > 0.1 {
                let phase = target * std::f64::consts::TAU;
                self.x = (0.5 * phase.cos()) as f32;
                self.y = (0.5 * phase.sin()) as f32;
            }
        }
        self.was_locked = cx.locked();
        let mask = self.mask;
        for (fi, frame) in frames.iter_mut().enumerate() {
            let omega = 6.2831852 / (period.at(fi, n) * fs);
            let dr = 0.001 * fs * depth.at(fi, n);
            let feedback = feedback.at(fi, n);
            let fb = if feedback > 99.0 {
                0.99
            } else if feedback < -99.0 {
                -0.99
            } else {
                feedback * 0.01
            };
            if self.count & 255 == 0 {
                // the sync edge, at the block's start (as the original's run)
                if k.on(DJ_RESET) {
                    if !self.last_sync {
                        self.x = 0.5;
                        self.y = 0.0;
                    }
                    self.last_sync = true;
                } else {
                    self.last_sync = false;
                }
            }
            let inp = frame[ch];
            let p = self.pos;
            self.buf[p as usize] = inp;
            let d = (self.x + 0.5) * dr;
            let dof = f_round(d) as u32;
            let frac = (f64::from(d) - f64::from(d).floor()) as f32;
            let at = |o: u32| self.buf[(p.wrapping_sub(o) & mask) as usize];
            let dout = cube(frac, at(dof.wrapping_add(3)), at(dof.wrapping_add(2)), at(dof.wrapping_add(1)), at(dof));
            let out = (self.buf[p as usize] + dout) * 0.5;
            // (flushed: a tail that decays to the denormal range is zeroed, as the swh line's)
            self.buf[p as usize] = flush(inp + out * fb);
            self.pos = (p + 1) & mask;
            self.x -= omega * self.y;
            self.y += omega * self.x;
            self.sweep = (self.x + 0.5).clamp(0.0, 1.0);
            self.mix = flush(self.mix + (target - self.mix) * glide);
            frame[ch] = inp * (1.0 - self.mix) + out * self.mix;
            self.count += 1;
        }
    }
}

/// The retro flanger: a 1 ms tape loop read by a stalled varispeed, with the tape's colouring
struct Retro {
    buf: Vec<f32>,
    phase: f32,
    last_phase: i64,
    last_in: f32,
    dline: Vec<f32>,
    dpos: i64,
    z0: f32,
    z1: f32,
    z2: f32,
    count: i64,
    next_peak: f32,
    next_pos: i64,
    prev_peak: f32,
    prev_pos: i64,
    rng: ParkMiller,
    sweep: f32,
    /// The law's period in samples (0 before the first piece) and where its cycle counts from
    law_p: i64,
    origin: i64,
}

impl Retro {
    fn new(sr: u32) -> Self {
        // BASE_BUFFER (1 ms) of the rate, and the 10 ms delay line
        let bs = ((0.001 * f64::from(sr)) as usize).max(1);
        let dl = ((sr as f32 * 0.01) as usize).max(1);
        Self {
            buf: vec![0.0; bs],
            phase: 0.0,
            last_phase: 0,
            last_in: 0.0,
            dline: vec![0.0; dl],
            dpos: 0,
            z0: 0.0,
            z1: 0.0,
            z2: 0.0,
            count: 0,
            next_peak: 1.0,
            next_pos: 10,
            prev_peak: 0.0,
            prev_pos: 0,
            rng: ParkMiller::new(),
            sweep: 0.0,
            law_p: 0,
            origin: 0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.phase = 0.0;
        self.last_phase = 0;
        self.last_in = 0.0;
        self.dline.fill(0.0);
        self.dpos = 0;
        self.z0 = 0.0;
        self.z1 = 0.0;
        self.z2 = 0.0;
        self.count = 0;
        self.next_peak = 1.0;
        self.next_pos = 10;
        self.prev_peak = 0.0;
        self.prev_pos = 0;
        self.rng = ParkMiller::new();
        self.sweep = 0.0;
        self.law_p = 0;
        self.origin = 0;
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, k: &Knobs<N>, cx: &Ctx) {
        let sr = cx.sr as f32;
        let n = frames.len();
        let bs = self.buf.len() as i64;
        let dl_len = self.dline.len() as i64;
        let max_law_p = i64::from(cx.sr) * 2;
        let freq = k.ramp(RT_FREQ);
        let stall = k.ramp(RT_STALL);
        let law_p_of = |f: f32| {
            let v = (sr / f_clamp(f, 0.0001, 100.0)).clamp(1.0, max_law_p as f32);
            v as i64
        };
        if self.law_p == 0 {
            self.law_p = law_p_of(freq.from);
        }
        let mut law_p = self.law_p;
        let mut law_r = 1.0 / law_p as f32;
        let inc_base = 1000.0f32 * 0.001;
        for (fi, frame) in frames.iter_mut().enumerate() {
            // the period and the stall glide over the piece in which they changed
            let lp = law_p_of(freq.at(fi, n));
            if lp != law_p {
                remap_law(self.count, &mut self.origin, &mut self.next_pos, &mut self.prev_pos, law_p, lp);
                law_p = lp;
                law_r = 1.0 / law_p as f32;
            }
            let dda = f_clamp(stall.at(fi, n), 0.0, 10.0);
            let dl_used = ((dda * sr) / 1000.0) as i64;
            let delay_depth = 2.0 * dda;
            let inp = frame[ch];
            self.dline[self.dpos as usize] = inp;
            let v = self.dpos - dl_used;
            let idx = if v < 0 {
                v + dl_len
            } else if v >= dl_len {
                v - dl_len
            } else {
                v
            };
            self.z0 = self.dline[idx as usize] + 0.12919609397 * self.z1 - 0.31050847 * self.z2;
            let mut out = sat(self.z0 * 0.20466966 + self.z1 * 0.40933933 + self.z2 * 0.40933933, -0.23, 3.3);
            self.z2 = self.z1;
            self.z1 = self.z0;
            self.dpos = (self.dpos + 1) % dl_len;
            let old = self.count;
            self.count += 1;
            if (old - self.origin) % law_p == 0 {
                self.next_peak = self.rng.next_unit();
                self.next_pos = self.count + law_p;
            } else if (self.count - self.origin) % law_p == law_p / 2 {
                self.prev_peak = self.rng.next_unit();
                self.prev_pos = self.count + law_p;
            }
            // (the fast-math build multiplies by the reciprocal of the period, taken once per block)
            let n_ph = (law_p - (self.next_pos - self.count).abs()) as f32 * law_r;
            // (the fast-math build folds `n + 0.5 - 1` into `n - 0.5`: one rounding, not two)
            let p_ph = if n_ph + 0.5 > 1.0 { n_ph - 0.5 } else { n_ph + 0.5 };
            let law = sin_sq(PI_F * p_ph) * self.prev_peak + sin_sq(PI_F * n_ph) * self.next_peak;
            self.sweep = law;
            // the original's 0.2 is a double: the sum and the quotient are done in double
            let increment = (f64::from(inc_base) / (f64::from(delay_depth * law) + 0.2)) as f32;
            let fph = self.phase.floor() as i64;
            self.last_phase = fph;
            let lin_int = self.phase - fph as f32;
            out += lin(lin_int, self.buf[((fph + 1) % bs) as usize], self.buf[((fph + 2) % bs) as usize]);
            self.phase += increment;
            let mut lin_inc = (1.0 / (f64::from(self.phase.floor()) - self.last_phase as f64 + 1.0)) as f32;
            if lin_inc > 1.0 {
                lin_inc = 1.0;
            }
            let mut li = 0.0f32;
            let mut track = self.last_phase;
            while (track as f32) < self.phase {
                li += lin_inc;
                self.buf[(track % bs) as usize] = lin(li, self.last_in, inp);
                track += 1;
            }
            self.last_in = inp;
            frame[ch] = out * 0.707;
            if self.phase >= bs as f32 {
                self.phase -= bs as f32;
            }
        }
    }
}

/// The giant flange: two delays of up to 10.5 s, read from a 16-bit line that clips the feedback
struct Giant {
    buf: Vec<i16>,
    mask: u32,
    pos: u32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    count: u64,
    sweep: f32,
}

const INT_SCALE: f32 = 16384.0;
/// The reciprocal of the line's scale, with its factor of two (the original's `INT_SCALE_R`)
const INT_SCALE_R: f32 = 0.000030517578125;
const MAX_AMP: f32 = 1.0;
const CLIP: f32 = 0.8;
const CLIP_A: f32 = (MAX_AMP - CLIP) * (MAX_AMP - CLIP);
const CLIP_B: f32 = MAX_AMP - 2.0 * CLIP;

impl Giant {
    fn new(sr: u32) -> Self {
        let fs = sr as f32;
        let mut size = 32768usize;
        while (size as f32) < fs * 10.5 {
            size *= 2;
        }
        Self {
            buf: vec![0; size],
            mask: (size - 1) as u32,
            pos: 0,
            x1: 0.5,
            y1: 0.0,
            x2: 0.5,
            y2: 0.0,
            count: 0,
            sweep: 0.5,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0);
        self.pos = 0;
        self.x1 = 0.5;
        self.y1 = 0.0;
        self.x2 = 0.5;
        self.y2 = 0.0;
        self.count = 0;
        self.sweep = 0.5;
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, k: &Knobs<N>, cx: &Ctx) {
        let fs = cx.sr as f32;
        let n = frames.len();
        // the frequencies, the ranges, the feedback and the mix glide over the piece in which they changed
        let (freq1, freq2) = (k.ramp(GF_FREQ1), k.ramp(GF_FREQ2));
        let (delay1, delay2) = (k.ramp(GF_DELAY1), k.ramp(GF_DELAY2));
        let (feedback, wet) = (k.ramp(GF_FEEDBACK), k.ramp(GF_WET));
        let dbl = k.on(GF_DOUBLE);
        let scale = if dbl { 0.25 } else { 0.5 };
        let mask = self.mask;
        for (fi, frame) in frames.iter_mut().enumerate() {
            let omega1 = 6.2831852 * (freq1.at(fi, n) / fs);
            let omega2 = 6.2831852 * (freq2.at(fi, n) / fs);
            let feedback = feedback.at(fi, n);
            let fb = if feedback > 99.0 {
                0.99
            } else if feedback < -99.0 {
                -0.99
            } else {
                feedback * 0.01
            };
            let dr1 = delay1.at(fi, n) * fs * scale;
            let dr2 = delay2.at(fi, n) * fs * scale;
            let wet = wet.at(fi, n);
            let inp = frame[ch];
            let p = self.pos;
            self.buf[p as usize] = (f_round(inp * INT_SCALE)) as i16;
            let d1 = (self.x1 + 1.0) * dr1;
            let d2 = (self.y2 + 1.0) * dr2;
            let d1out = f32::from(self.buf[(p.wrapping_sub(f_round(d1) as u32) & mask) as usize]) * INT_SCALE_R;
            let d2out = f32::from(self.buf[(p.wrapping_sub(f_round(d2) as u32) & mask) as usize]) * INT_SCALE_R;
            let fbs = inp + (d1out + d2out) * fb;
            let stored = if fbs < CLIP && fbs > -CLIP {
                (fbs * INT_SCALE) as i16
            } else if fbs > 0.0 {
                ((MAX_AMP - (CLIP_A / (CLIP_B + fbs))) * INT_SCALE) as i16
            } else {
                ((MAX_AMP - (CLIP_A / (CLIP_B - fbs))) * -INT_SCALE) as i16
            };
            self.buf[p as usize] = stored;
            let sum = d1out + d2out;
            frame[ch] = lin(wet, inp, sum);
            if !dbl || self.count % 2 == 1 {
                self.pos = (p + 1) & mask;
            }
            self.x1 -= omega1 * self.y1;
            self.y1 += omega1 * self.x1;
            self.x2 -= omega2 * self.y2;
            self.y2 += omega2 * self.x2;
            self.sweep = ((self.x1 + 1.0) * 0.5).clamp(0.0, 1.0);
            self.count += 1;
        }
    }
}

/// The flanger's side: two lines, both warm and fed the same input, the flanger's own (its output the undelayed line, as
/// swh's) and the through-zero one. The output is their crossfade: the switch turns the mix over about 10 ms, so the
/// output never steps when THRU ZERO is toggled
struct FlangerSide {
    plain: Swh,
    zero: Swh,
    /// 0: the plain line's output, 1: the through-zero's
    mix: f32,
    primed: bool,
}

impl FlangerSide {
    fn new(sr: u32) -> Self {
        Self { plain: Swh::new(sr), zero: Swh::new(sr), mix: 0.0, primed: false }
    }

    fn reset(&mut self) {
        self.plain.reset();
        self.zero.reset();
        self.mix = 0.0;
        self.primed = false;
    }

    /// One side of a piece. `scratch` holds the copy of the input for the through-zero line (preallocated)
    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, k: &Knobs<N>, cx: &Ctx, law: Ramp, scratch: &mut Vec<[f32; 2]>) {
        let target = if k.on(FL_ZERO) { 1.0 } else { 0.0 };
        scratch.clear();
        scratch.extend_from_slice(frames);
        self.plain.run(frames, ch, k, cx, law, false);
        self.zero.run(scratch, ch, k, cx, law, true);
        if !self.primed {
            self.mix = target;
            self.primed = true;
        }
        let glide = 1.0 - (-1.0 / (0.01 * cx.sr as f32)).exp();
        for (fi, frame) in frames.iter_mut().enumerate() {
            self.mix = flush(self.mix + (target - self.mix) * glide);
            frame[ch] = lin(self.mix, frame[ch], scratch[fi][ch]);
        }
    }
}

/// One side of the unit: the algorithm of its mode
enum Side {
    Flanger(FlangerSide),
    Dj(Dj),
    Retro(Retro),
    Giant(Giant),
}

impl Side {
    fn new(mode: Mode, sr: u32) -> Self {
        match mode {
            Mode::Flanger => Side::Flanger(FlangerSide::new(sr)),
            Mode::Dj => Side::Dj(Dj::new(sr)),
            Mode::Retro => Side::Retro(Retro::new(sr)),
            Mode::Giant => Side::Giant(Giant::new(sr)),
        }
    }

    fn reset(&mut self) {
        match self {
            Side::Flanger(s) => s.reset(),
            Side::Dj(s) => s.reset(),
            Side::Retro(s) => s.reset(),
            Side::Giant(s) => s.reset(),
        }
    }

    fn sweep(&self) -> f32 {
        match self {
            Side::Flanger(s) => s.plain.sweep,
            Side::Dj(s) => s.sweep,
            Side::Retro(s) => s.sweep,
            Side::Giant(s) => s.sweep,
        }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, k: &Knobs<N>, cx: &Ctx, sync_rate: f32, scratch: &mut Vec<[f32; 2]>) {
        match self {
            Side::Flanger(s) => {
                // the law's rate: the note's at the tempo when synced, else the knob's
                let law = if cx.synced() { Ramp::constant(sync_rate) } else { k.ramp(FL_RATE) };
                s.run(frames, ch, k, cx, law, scratch);
            }
            Side::Dj(s) => s.run(frames, ch, k, cx),
            Side::Retro(s) => s.run(frames, ch, k, cx),
            Side::Giant(s) => s.run(frames, ch, k, cx),
        }
    }
}

/// The flanger family's algorithm of one pair of channels
pub struct FlangerFamily {
    knobs: Knobs<N>,
    mode: Mode,
    sync: Sync,
    sr: u32,
    tp: Transport,
    sides: [Side; 2],
    peaks: [f32; 2],
    /// The input's copy for the through-zero line, preallocated at the block size
    scratch: Vec<[f32; 2]>,
}

impl std::fmt::Debug for FlangerFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlangerFamily").field("mode", &self.mode).field("sync", &self.sync).finish_non_exhaustive()
    }
}

impl FlangerFamily {
    fn new(knobs: Knobs<N>, mode: Mode, sync: Sync, sr: u32, max_block: usize) -> Self {
        Self {
            knobs,
            mode,
            sync,
            sr,
            tp: Transport { sample_rate: sr, ..Transport::default() },
            sides: [Side::new(mode, sr), Side::new(mode, sr)],
            peaks: [0.0; 2],
            scratch: Vec::with_capacity(max_block),
        }
    }

    fn ctx(&self) -> Ctx {
        let t = &self.tp;
        Ctx { sr: self.sr, bpm: t.bpm, tick: t.tick, ppq: t.ppq, playing: t.playing, per_beat: self.sync.per_beat() }
    }
}

impl Effect for FlangerFamily {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// The host's tempo and position, for the sync
    fn transport(&mut self, t: &Transport) {
        self.tp = *t;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let cx = self.ctx();
        // the rate of the synced law (a note's cycles in a second at the tempo)
        let sync_rate = (f64::from(cx.per_beat) * cx.bpm.max(1.0) / 60.0) as f32;
        for (ch, side) in self.sides.iter_mut().enumerate() {
            side.run(frames, ch, &self.knobs, &cx, sync_rate, &mut self.scratch);
        }
        raise_peaks(&mut self.peaks, frames);
        // the ramps end here
        self.knobs.settle();
    }

    fn reset(&mut self) {
        for side in &mut self.sides {
            side.reset();
        }
        self.peaks = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode || self.sync != old.sync {
            return false;
        }
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.knobs.adopt(&old.knobs);
        true
    }

    /// The through-zero switch's fixed delay (the flanger only)
    fn latency(&self) -> u32 {
        if self.mode == Mode::Flanger && self.knobs.on(FL_ZERO) { tz_delay(self.sr) as u32 } else { 0 }
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.sides[0].sweep(), self.peaks[0], self.peaks[1]]);
        self.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let sync = view.choice("sync", Sync::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(FlangerFamily::new(knobs, mode, sync, rate, cx.spec.max_block)))
}
