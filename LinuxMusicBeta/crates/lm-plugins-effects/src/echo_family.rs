//! Echo family: three echoes of the LADSPA sets in one rack unit, each a mode of its own. The unit (its rack face: a
//! 60s reel-to-reel tape-slapback deck) has the three algorithms ported from their C sources, sample by sample
//! against the compiled originals (tests/echo_family.rs):
//!
//! - TAPE (swh `tapeDelay`, Steve Harris, GPL): a tape loop read by four playback heads at free distances, each with
//!   its level; the tape speed sets the repeat times (`distance / speed`), the write is cube-interpolated at the
//!   speed, so a slow tape is a dark echo. There is no feedback: the heads read what was recorded.
//! - TAP (TAP Stereo Echo, Tom Szilagyi, GPL): two delay lines, one per side, each with its time, feedback and level.
//!   CROSS sends each side's delay into the other side's output and feeds it back crosswise (ping-pong); HAAS takes
//!   the right side's input out of its own line, so with CROSS the left input comes out delayed on the right only:
//!   the one-sided Haas; SWAP exchanges the outputs. The defaults are TAP's: 100 ms on both sides, no feedback, 0 dB.
//! - REVERSE (swh `revdelay`, Steve Harris, GPL): a delay of the input read backwards from a buffer of twice the
//!   delay, so each echo is the sound reversed, with feedback and a crossfade at the buffer's ends (`revXfade`).
//!
//! Twists of the unit, all off at the defaults (so the A/B holds):
//! - TEMPO SYNC (`sync`, a note value, and the multiples `syncLeft`/`syncRight`, 1 to 8): with a note value chosen,
//!   the delays are that note at the host's tempo times the multiple (TAP's two sides, the reverse's length); the
//!   tape's head distances are counted in notes (a distance of 1 is one note, at the tape speed). The time knobs
//!   stay as they are for "free". TAP's delays are kept to its 2000 ms, the reverse's to its 5 s, the tape's to its
//!   tape length.
//! - DUCKING (`duck`, 0 to 100 %, and `duckRelease`, ms): the wet signal (what the echo adds) is turned down by the
//!   input's own level: an envelope follower on the input's peak (1 ms attack, `duckRelease` release) takes
//!   `duck` of it away at full scale. The dry signal (TAP's and the reverse's dry level, the tape's dry) and the
//!   feedback paths are not ducked: the echoes fall away while the voice is loud and come back in the gaps.
//!
//! The tape and the reverse are mono algorithms: each side of a stereo channel runs its own copy, fed its own side.
//! The reverse delay of the original depends on the host's block size (its output at the ends of the blocks differs
//! from the one-frame-at-a-time run): the port follows the per-sample algorithm, which the A/B proves at blocks of one
//! frame (the tape and TAP references are the same at any block size).
//!
//! Glides (the coordinator's rule for the LADSPA ports): every continuous knob ramps over the piece in which it changed
//! (the levels, the feedbacks, the dry, the ducking's amount, the tape's speed and head distances, the TAP delays).
//! A delay or a distance that moves is read between two samples, so it glides; one that holds is read at whole
//! samples, as the original does, which is what the A/B proves. The reverse's delay glides to a new time over
//! `REV_GLIDE` samples, one step a sample (the original slides it over the block, so its result depends on the block
//! size; the port's does not). A change of the host's tempo glides the synced delays over `TEMPO_GLIDE` samples, one
//! step a sample. The crossfade length (`revXfade`) and the ducking's release are read per piece.
//!
//! Version 2: the defaults of the tape's first head (0.25 in, 250 ms at the tape's speed of 1 in/s) and of the reverse
//! delay (0.25 s) are musical: the LADSPA defaults were silent (the tape's heads at 0 read the tape before it is
//! written) and a dry bypass (a delay of 0 s). The A/B cases set the LADSPA values explicitly.
//!
//! Non-finite input is taken as silence (it would otherwise stay in the ducker's envelope and the feedback paths).
//!
//! Latency: none (the echoes are delays, nothing is looked ahead).
//!
//! State, version 2: parameters `tapeSpeed` (0 to 10 in/s, 1), `tapeDry` (-90 to 0 dB, -90), `head1Pos`..`head4Pos`
//! (0 to 4 in, 0.25, 1, 2, 3), `head1Level`..`head4Level` (-90 to 0 dB, 0, -90, -90, -90); `tapLeftTime`,
//! `tapRightTime` (0 to 2000 ms, 100), `tapLeftFeedback`, `tapRightFeedback` (0 to 100 %, 0), `tapLeftLevel`,
//! `tapRightLevel` (-70 to 10 dB, 0), `tapDry` (-70 to 10 dB, 0), `tapCross`, `tapHaas`, `tapSwap` (0 or 1, 0);
//! `revTime` (0 to 5 s, 0.25), `revDry`, `revWet` (-70 to 0 dB, 0), `revFeedback` (0 to 1, 0), `revXfade` (0 to 5000
//! samples, 1250); `syncLeft`, `syncRight` (1 to 8, 1), `duck` (0 to 100 %, 0), `duckRelease` (10 to 1000 ms, 250);
//! fields `mode` (`tape`, `tap`, `reverse`; `tap`) and `sync` (`free`, `whole`, `half`, `quarter`, `dotted_quarter`,
//! `eighth`, `dotted_eighth`, `triplet_quarter`, `triplet_eighth`, `sixteenth`; `free`). A change of mode rebuilds
//! the unit (the sound of the old mode is not carried over). The window's live frame: the ducking's largest
//! reduction since the last frame (0 to 1), and the output's peaks of the left and the right side, three
//! little-endian `f32`.
//!
//! Ported from the LADSPA sources (`legado/plugins/LadspaEffect/swh/ladspa/{tape_delay_1211,revdelay_1605}.c`,
//! `legado/plugins/LadspaEffect/tap/tap-plugins/tap_echo.c`, with the `ladspa-util.h` and `tap_utils.h` helpers).
//! The tape's `f_clamp` and the reverse's `flush_to_zero` and cube interpolation are the same arithmetic; the TAP's
//! `M()` flush (values under 1e-8 to zero) is kept.

use lm_base::Result;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, PARAMS_KEY, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, cell_offset, no_ports, put_f32s, raise_peaks};

pub const ID: &str = "echofamily";

// The parameters, in the schema's order
const TAPE_SPEED: usize = 0;
const TAPE_DRY: usize = 1;
const HEAD_POS: [usize; 4] = [2, 4, 6, 8];
const HEAD_LEVEL: [usize; 4] = [3, 5, 7, 9];
const TAP_LEFT_TIME: usize = 10;
const TAP_LEFT_FEEDBACK: usize = 11;
const TAP_RIGHT_TIME: usize = 12;
const TAP_RIGHT_FEEDBACK: usize = 13;
const TAP_LEFT_LEVEL: usize = 14;
const TAP_RIGHT_LEVEL: usize = 15;
const TAP_DRY: usize = 16;
const TAP_CROSS: usize = 17;
const TAP_HAAS: usize = 18;
const TAP_SWAP: usize = 19;
const REV_TIME: usize = 20;
const REV_DRY: usize = 21;
const REV_WET: usize = 22;
const REV_FEEDBACK: usize = 23;
const REV_XFADE: usize = 24;
const SYNC_LEFT: usize = 25;
const SYNC_RIGHT: usize = 26;
const DUCK: usize = 27;
const DUCK_RELEASE: usize = 28;

const KEYS: [&str; 29] = [
    "tapeSpeed",
    "tapeDry",
    "head1Pos",
    "head1Level",
    "head2Pos",
    "head2Level",
    "head3Pos",
    "head3Level",
    "head4Pos",
    "head4Level",
    "tapLeftTime",
    "tapLeftFeedback",
    "tapRightTime",
    "tapRightFeedback",
    "tapLeftLevel",
    "tapRightLevel",
    "tapDry",
    "tapCross",
    "tapHaas",
    "tapSwap",
    "revTime",
    "revDry",
    "revWet",
    "revFeedback",
    "revXfade",
    "syncLeft",
    "syncRight",
    "duck",
    "duckRelease",
];

/// The swh tape's tape loop, in inches (the head distances' unit)
const TAPE_BASE_BUFFER_S: u32 = 8;
/// TAP's longest delay, ms (its ring buffers)
const TAP_MAX_DELAY_MS: f32 = 2000.0;
/// The reverse's longest delay, s (the range of the plugin; its buffer holds twice this)
const REV_MAX_S: f32 = 5.0;

/// The three algorithms
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tape,
    Tap,
    Reverse,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Tape, Mode::Tap, Mode::Reverse];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Tape => "tape",
            Mode::Tap => "tap",
            Mode::Reverse => "reverse",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 3] = ["tape", "tap", "reverse"];

/// The note values the delays can follow (a note of the host's tempo)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Free,
    Whole,
    Half,
    Quarter,
    DottedQuarter,
    Eighth,
    DottedEighth,
    TripletQuarter,
    TripletEighth,
    Sixteenth,
}

impl Note {
    pub const ALL: [Note; 10] = [
        Note::Free,
        Note::Whole,
        Note::Half,
        Note::Quarter,
        Note::DottedQuarter,
        Note::Eighth,
        Note::DottedEighth,
        Note::TripletQuarter,
        Note::TripletEighth,
        Note::Sixteenth,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Note::Free => "free",
            Note::Whole => "whole",
            Note::Half => "half",
            Note::Quarter => "quarter",
            Note::DottedQuarter => "dotted_quarter",
            Note::Eighth => "eighth",
            Note::DottedEighth => "dotted_eighth",
            Note::TripletQuarter => "triplet_quarter",
            Note::TripletEighth => "triplet_eighth",
            Note::Sixteenth => "sixteenth",
        }
    }

    pub fn from_key(key: &str) -> Option<Note> {
        Note::ALL.into_iter().find(|n| n.key() == key)
    }

    /// The note's length in quarter notes (beats); `None` for free
    pub fn beats(self) -> Option<f64> {
        match self {
            Note::Free => None,
            Note::Whole => Some(4.0),
            Note::Half => Some(2.0),
            Note::Quarter => Some(1.0),
            Note::DottedQuarter => Some(1.5),
            Note::Eighth => Some(0.5),
            Note::DottedEighth => Some(0.75),
            Note::TripletQuarter => Some(2.0 / 3.0),
            Note::TripletEighth => Some(1.0 / 3.0),
            Note::Sixteenth => Some(0.25),
        }
    }
}

const NOTE_KEYS: [&str; 10] = [
    "free",
    "whole",
    "half",
    "quarter",
    "dotted_quarter",
    "eighth",
    "dotted_eighth",
    "triplet_quarter",
    "triplet_eighth",
    "sixteenth",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.echofamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    // (a change of mode is a different algorithm: the unit is rebuilt and the old sound is not carried over)
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

/// Version 1 had LADSPA's defaults: a tape head at 0 inches and a reverse delay of 0 s, which were silent and a dry
/// bypass. A project saved without them keeps that sound
fn upgrade_1(state: Value) -> Result<Value> {
    let mut params = state.get(PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    for key in ["head1Pos", "revTime"] {
        if params.get(key).is_none() {
            params = params.with(key, Value::real(0.0)?);
        }
    }
    Ok(state.with(PARAMS_KEY, params))
}

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:echofamily", 2)
            .param(ParamSpec::new("tapeSpeed", 0.0, 10.0, 1.0).unit("in/s"))
            .param(ParamSpec::new("tapeDry", -90.0, 0.0, -90.0).unit("dB"))
            .param(ParamSpec::new("head1Pos", 0.0, 4.0, 0.25).unit("in"))
            .param(ParamSpec::new("head1Level", -90.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("head2Pos", 0.0, 4.0, 1.0).unit("in"))
            .param(ParamSpec::new("head2Level", -90.0, 0.0, -90.0).unit("dB"))
            .param(ParamSpec::new("head3Pos", 0.0, 4.0, 2.0).unit("in"))
            .param(ParamSpec::new("head3Level", -90.0, 0.0, -90.0).unit("dB"))
            .param(ParamSpec::new("head4Pos", 0.0, 4.0, 3.0).unit("in"))
            .param(ParamSpec::new("head4Level", -90.0, 0.0, -90.0).unit("dB"))
            .param(ParamSpec::new("tapLeftTime", 0.0, 2000.0, 100.0).unit("ms"))
            .param(ParamSpec::new("tapLeftFeedback", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("tapRightTime", 0.0, 2000.0, 100.0).unit("ms"))
            .param(ParamSpec::new("tapRightFeedback", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("tapLeftLevel", -70.0, 10.0, 0.0).unit("dB"))
            .param(ParamSpec::new("tapRightLevel", -70.0, 10.0, 0.0).unit("dB"))
            .param(ParamSpec::new("tapDry", -70.0, 10.0, 0.0).unit("dB"))
            .param(ParamSpec::new("tapCross", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("tapHaas", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("tapSwap", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("revTime", 0.0, REV_MAX_S as f64, 0.25).unit("s"))
            .param(ParamSpec::new("revDry", -70.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("revWet", -70.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("revFeedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("revXfade", 0.0, 5000.0, 1250.0).unit("smp"))
            .param(ParamSpec::new("syncLeft", 1.0, 8.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("syncRight", 1.0, 8.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("duck", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("duckRelease", 10.0, 1000.0, 250.0).scale(Scale::Log).unit("ms"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Tap.key()))
            .field(FieldSpec::choice("sync", &NOTE_KEYS, Note::Free.key()))
            .upgrade(1, upgrade_1),
    ]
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

/// `flush_to_zero` of the swh helpers: denormals and the tiny go to zero
fn flush(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// The TAP helper `M()`: values under 1e-8 go to zero
fn tap_m(x: f32) -> f32 {
    if x > 1e-8 || x < -1e-8 { x } else { 0.0 }
}

/// swh's cube interpolation between the middle two of four points, at `fr`
fn cube(fr: f32, inm1: f32, input: f32, inp1: f32, inp2: f32) -> f32 {
    input + 0.5 * fr * (inp1 - inm1 + fr * (4.0 * inp1 + 2.0 * inm1 - 5.0 * input - inp2 + fr * (3.0 * (input - inp1) - inm1 + inp2)))
}

/// The tape loop's length in samples: the first power of two from 4096 that holds the base buffer
fn tape_size(sample_rate: u32) -> u32 {
    let mbs = TAPE_BASE_BUFFER_S * sample_rate;
    let mut size = 4096u32;
    while size < mbs {
        size *= 2;
    }
    size
}

/// The values an engine reads, frame by frame (the ramps of the continuous knobs, over the piece): for the tape the
/// speed, the dry, the four levels and the four distances (in the tape's phase units); for TAP the two delays (ms),
/// the two feedbacks, the two echo levels and the dry; for the reverse the dry, the wet and the feedback
const PF: usize = 10;
type Frames = [[f32; PF]; GRID];

/// The knob's value at frame `f` of a piece of `n` frames, and whether the knob moves over the piece
fn at(k: &Knobs<29>, index: usize, f: usize, _n: usize) -> (f32, bool) {
    // (a line over the grid cell, read at the frame's place in it: the same for any way the host cut its blocks)
    let r = k.cell_ramp(index);
    (r.at(cell_offset() + f), r.from != r.to)
}

/// The tape's frames of a piece. Returns which of the four distances move over the piece (a distance that holds is
/// rounded to whole samples, as the original does; one that moves is read between samples, so it glides)
fn fill_tape(k: &Knobs<29>, sample_rate: u32, sync: Option<&[f64]>, n: usize, pf: &mut Frames) -> [bool; 4] {
    let sr = sample_rate as f32;
    let hi = f64::from(tape_size(sample_rate).saturating_sub(2) as f32);
    let synced_moves = sync.is_some_and(|u| u[0] != u[n - 1]) || (sync.is_some() && at(k, TAPE_SPEED, 0, n).1);
    let mut moving = [false; 4];
    for (m, i) in moving.iter_mut().zip(HEAD_POS) {
        *m = at(k, i, 0, n).1 || synced_moves;
    }
    for (f, row) in pf[..n].iter_mut().enumerate() {
        let inc = f_clamp(at(k, TAPE_SPEED, f, n).0, 0.0, 40.0);
        row[0] = inc;
        row[1] = db_co(at(k, TAPE_DRY, f, n).0);
        for h in 0..4 {
            row[2 + h] = db_co(at(k, HEAD_LEVEL[h], f, n).0);
            let d = at(k, HEAD_POS[h], f, n).0;
            let dist = match sync.map(|u| u[f]) {
                // a distance counted in notes: the note's time at the tape's speed
                Some(u) => f64::from(d) * u * f64::from(sr) * f64::from(inc),
                None => f64::from(d * sr),
            };
            let dist = if moving[h] { dist } else { dist.round_ties_even() };
            row[6 + h] = dist.clamp(0.0, hi) as f32;
        }
    }
    moving
}

/// TAP's frames of a piece: the delays in ms (a note's multiple of the host's tempo when synced), the feedbacks in
/// fractions, the levels and the dry. Returns which side's delay moves over the piece
fn fill_tap(k: &Knobs<29>, sync: Option<&[f64]>, n: usize, pf: &mut Frames) -> [bool; 2] {
    let pairs = [(TAP_LEFT_TIME, SYNC_LEFT), (TAP_RIGHT_TIME, SYNC_RIGHT)];
    let tempo_moves = sync.is_some_and(|u| u[0] != u[n - 1]);
    let moving = pairs.map(|(time, mult)| match sync {
        Some(_) => tempo_moves || at(k, mult, 0, n).1,
        None => at(k, time, 0, n).1,
    });
    let fb = |v: f32| (f64::from(v) / 100.0).clamp(0.0, 100.0) as f32;
    let lin = |v: f32| db_co(v.clamp(-70.0, 10.0));
    for (f, row) in pf[..n].iter_mut().enumerate() {
        for (s, (time, mult)) in pairs.into_iter().enumerate() {
            row[s] = match sync.map(|u| u[f]) {
                Some(u) => {
                    let (m, mult_moves) = at(k, mult, f, n);
                    // (a multiple that holds is a whole number, as the knob's steps are)
                    let m = if mult_moves { m } else { m.round() };
                    (u * 1000.0 * f64::from(m)).min(f64::from(TAP_MAX_DELAY_MS)) as f32
                }
                None => at(k, time, f, n).0.clamp(0.0, TAP_MAX_DELAY_MS),
            };
        }
        row[2] = fb(at(k, TAP_LEFT_FEEDBACK, f, n).0);
        row[3] = fb(at(k, TAP_RIGHT_FEEDBACK, f, n).0);
        row[4] = lin(at(k, TAP_LEFT_LEVEL, f, n).0);
        row[5] = lin(at(k, TAP_RIGHT_LEVEL, f, n).0);
        row[6] = lin(at(k, TAP_DRY, f, n).0);
    }
    moving
}

/// The reverse's frames of a piece: the dry, the wet and the feedback
fn fill_rev(k: &Knobs<29>, n: usize, pf: &mut Frames) {
    for (f, row) in pf[..n].iter_mut().enumerate() {
        row[0] = db_co(at(k, REV_DRY, f, n).0.clamp(-70.0, 0.0));
        row[1] = db_co(at(k, REV_WET, f, n).0.clamp(-70.0, 0.0));
        row[2] = at(k, REV_FEEDBACK, f, n).0;
    }
}

/// The reverse's delay of a piece (its length follows the note at the host's tempo when synced)
fn rev_time(k: &Knobs<29>, unit: Option<f64>) -> f32 {
    let time = match unit {
        Some(u) => (u * k.get(SYNC_LEFT).round() as f64).min(f64::from(REV_MAX_S)) as f32,
        None => k.get(REV_TIME),
    };
    time.clamp(0.0, REV_MAX_S)
}

/// The swh tape: one copy per side, the loop of the tape in `buf`
struct TapeLine {
    buf: Vec<f32>,
    mask: u32,
    size: u32,
    phase: f32,
    last_in: f32,
    last2: f32,
    last3: f32,
}

impl TapeLine {
    fn new(sample_rate: u32) -> Self {
        let size = tape_size(sample_rate);
        Self { buf: vec![0.0; size as usize], mask: size - 1, size, phase: 0.0, last_in: 0.0, last2: 0.0, last3: 0.0 }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.phase = 0.0;
        self.last_in = 0.0;
        self.last2 = 0.0;
        self.last3 = 0.0;
    }

    /// The tape at `dist` phase units behind the head (between two samples when it moves)
    fn tap(&self, fph: u32, dist: f32, moves: bool) -> f32 {
        let d = if moves { dist } else { dist.round_ties_even() };
        let whole = d.floor();
        let frac = d - whole;
        let i = whole as u32;
        let a = self.buf[(fph.wrapping_sub(i) & self.mask) as usize];
        if frac == 0.0 {
            a
        } else {
            let b = self.buf[(fph.wrapping_sub(i + 1) & self.mask) as usize];
            a + frac * (b - a)
        }
    }

    /// Runs side `ch` of the frames in place, the wet part of each frame scaled by `gains`
    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, pf: &[[f32; PF]], moving: [bool; 4], gains: &[f32]) {
        for ((frame, &g), row) in frames.iter_mut().zip(gains).zip(pf) {
            let x = frame[ch];
            let fph = self.phase.floor() as u32;
            let mut taps = 0.0f32;
            for h in 0..4 {
                taps += row[2 + h] * self.tap(fph, row[6 + h], moving[h]);
            }
            self.phase += row[0];
            let mut lin_inc = (1.0f64 / (self.phase.floor() as f64 - f64::from(fph) + 1.0)) as f32;
            if lin_inc > 1.0 {
                lin_inc = 1.0;
            }
            let mut lin_int = 0.0f32;
            let mut track = fph;
            while (track as f32) < self.phase {
                lin_int += lin_inc;
                self.buf[(track & self.mask) as usize] = cube(lin_int, self.last3, self.last2, self.last_in, x);
                track = track.wrapping_add(1);
            }
            self.last3 = self.last2;
            self.last2 = self.last_in;
            self.last_in = x;
            frame[ch] = taps * g + x * row[1];
            if self.phase >= self.size as f32 {
                self.phase -= self.size as f32;
            }
        }
    }
}

/// TAP's switches of a piece, and which delays move over it
#[derive(Clone, Copy)]
struct TapSet {
    cross: bool,
    haas: bool,
    swap: bool,
    moving: [bool; 2],
}

/// The reverse's settings of a piece
#[derive(Clone, Copy)]
struct RevSet {
    time: f32,
    xfade: f32,
}

/// TAP's two delay lines (one per side), with the feedback that crosses when CROSS is on. Both rings are written at
/// one position; a delay of `age` samples reads the sample written `age` samples ago (TAP's ring of the same length,
/// as a whole number of samples), between two samples when the delay moves over the piece
struct TapLine {
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    pos: usize,
    mpx_l: f32,
    mpx_r: f32,
    sample_rate: u32,
}

impl TapLine {
    fn new(sample_rate: u32) -> Self {
        let len = (TAP_MAX_DELAY_MS as u64 * u64::from(sample_rate) / 1000) as usize + 2;
        Self { ring_l: vec![0.0; len], ring_r: vec![0.0; len], pos: 0, mpx_l: 0.0, mpx_r: 0.0, sample_rate }
    }

    fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.pos = 0;
        self.mpx_l = 0.0;
        self.mpx_r = 0.0;
    }

    /// The delay of `ms` as (samples, the fraction after them): TAP's whole samples (at least one), or a delay that
    /// moves read between two of them
    fn age(ms: f32, sample_rate: f32, len: usize, moves: bool) -> (usize, f32) {
        let s = (ms * sample_rate / 1000.0).clamp(1.0, (len - 2) as f32);
        if moves { (s.floor() as usize, s - s.floor()) } else { (s as usize, 0.0) }
    }

    /// The sample `age` samples before the write position (between it and the one before when `frac` is not 0)
    fn read(ring: &[f32], pos: usize, age: usize, frac: f32) -> f32 {
        let len = ring.len();
        let a = ring[(pos + len - age) % len];
        if frac == 0.0 {
            a
        } else {
            let b = ring[(pos + len - age - 1) % len];
            a + frac * (b - a)
        }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], set: &TapSet, pf: &[[f32; PF]], gains: &[f32]) {
        let sr = self.sample_rate as f32;
        let len = self.ring_l.len();
        for ((frame, &g), row) in frames.iter_mut().zip(gains).zip(pf) {
            let in_l = frame[0];
            let mut in_r = frame[1];
            let out_l = in_l * row[6] + self.mpx_l * row[4] * g;
            let out_r = in_r * row[6] + self.mpx_r * row[5] * g;
            if set.haas {
                in_r = 0.0;
            }
            let (age_l, frac_l) = Self::age(row[0], sr, len, set.moving[0]);
            let (age_r, frac_r) = Self::age(row[1], sr, len, set.moving[1]);
            let read_l = Self::read(&self.ring_l, self.pos, age_l, frac_l);
            let read_r = Self::read(&self.ring_r, self.pos, age_r, frac_r);
            if !set.cross {
                self.ring_l[self.pos] = in_l + self.mpx_l * row[2];
                self.ring_r[self.pos] = in_r + self.mpx_r * row[3];
                self.mpx_l = tap_m(read_l);
                self.mpx_r = tap_m(read_r);
            } else {
                self.ring_l[self.pos] = in_l + self.mpx_l * row[2];
                self.mpx_r = tap_m(read_l);
                self.ring_r[self.pos] = in_r + self.mpx_r * row[3];
                self.mpx_l = tap_m(read_r);
            }
            self.pos = (self.pos + 1) % len;
            *frame = if set.swap { [out_r, out_l] } else { [out_l, out_r] };
        }
    }
}

/// A change of the host's tempo glides over this many samples (see `EchoFamily::tempo_frames`)
const TEMPO_GLIDE: u32 = 256;

/// A new reverse delay glides to its length over this many samples, one step per sample (the piece's length): the
/// result does not depend on how the host splits its blocks
const REV_GLIDE: u32 = GRID as u32;

/// The swh reverse delay: one copy per side. The delay is read back from a buffer of twice its length, so the echo
/// is the input reversed; the feedback is taken from what was read (the dry too), as in the original
struct RevLine {
    buf: Vec<f32>,
    size: u32,
    write_phase: i64,
    delay_samples: f32,
    target: f32,
    step: f32,
    glide_left: u32,
    last_time: f32,
    started: bool,
    sample_rate: u32,
}

impl RevLine {
    fn new(sample_rate: u32) -> Self {
        let size = sample_rate * 5 * 2;
        // (one spare element: a read at twice the longest delay, with the write head at 0, lands on it, and it is never
        // written, as the original's zeroed buffer has it)
        Self {
            buf: vec![0.0; size as usize + 1],
            size,
            write_phase: 0,
            delay_samples: 0.0,
            target: 0.0,
            step: 0.0,
            glide_left: 0,
            last_time: 0.0,
            started: false,
            sample_rate,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write_phase = 0;
        self.delay_samples = 0.0;
        self.target = 0.0;
        self.step = 0.0;
        self.glide_left = 0;
        self.last_time = 0.0;
        self.started = false;
    }

    /// CALC_DELAY of the swh source
    fn calc_delay(&self, time: f32) -> f32 {
        f_clamp(time * self.sample_rate as f32, 1.0, (self.size + 1) as f32)
    }

    /// The time of the piece: the first one at once; a changed one glides from where the delay is now
    fn aim(&mut self, time: f32) {
        let next = self.calc_delay(time);
        if !self.started {
            self.started = true;
            self.delay_samples = next;
            self.target = next;
            self.glide_left = 0;
        } else if time != self.last_time {
            self.target = next;
            self.step = (next - self.delay_samples) / REV_GLIDE as f32;
            self.glide_left = REV_GLIDE;
        }
        self.last_time = time;
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, set: &RevSet, pf: &[[f32; PF]], gains: &[f32]) {
        self.aim(set.time);
        let xfade = set.xfade;
        for ((frame, &g), row) in frames.iter_mut().zip(gains).zip(pf) {
            let (dry, wet, feedback) = (row[0], row[1], row[2]);
            if self.glide_left > 0 {
                self.glide_left -= 1;
                self.delay_samples = if self.glide_left == 0 { self.target } else { self.delay_samples + self.step };
            }
            let idelay = (self.delay_samples as i64).max(1);
            let delay2 = idelay * 2;
            if self.write_phase >= delay2 {
                self.write_phase %= delay2;
            }
            let mut xf = xfade as i64;
            if xf > idelay {
                xf = idelay / 2;
            }
            let read_phase = delay2 - self.write_phase;
            let x = frame[ch];
            let wet_part = wet * self.buf[read_phase as usize];
            let dry_part = dry * x;
            let read = wet_part + dry_part;
            let m = self.write_phase % idelay;
            let fade = if m < xf {
                (m as f64 / (1.0 * xf as f64)) as f32
            } else if m > idelay - xf {
                ((idelay - m) as f64 / (1.0 * xf as f64)) as f32
            } else {
                1.0
            };
            self.buf[self.write_phase as usize] = flush(fade * (x + feedback * read));
            frame[ch] = wet_part * g + dry_part;
            self.write_phase = (self.write_phase + 1) % delay2;
        }
    }
}

/// The ducking's envelope and the gain it gives each frame of a piece
struct Ducker {
    env: f32,
    gains: [f32; GRID],
    amount: [f32; GRID],
    reduction: f32,
}

impl Ducker {
    /// Fills `gains` for the frames: 1 minus `amount` (per frame) of the input's envelope (its peak, both sides)
    fn run(&mut self, frames: &[[f32; 2]], release_ms: f32, sample_rate: f32) {
        let attack = 1.0 - (-1.0 / (0.001 * sample_rate)).exp();
        let release = 1.0 - (-1.0 / (release_ms * 0.001 * sample_rate)).exp();
        for ((frame, gain), amount) in frames.iter().zip(self.gains.iter_mut()).zip(self.amount.iter()) {
            let x = frame[0].abs().max(frame[1].abs());
            let k = if x > self.env { attack } else { release };
            self.env += (x - self.env) * k;
            *gain = 1.0 - amount * self.env.clamp(0.0, 1.0);
            self.reduction = self.reduction.max(1.0 - *gain);
        }
    }
}

enum Engine {
    Tape([TapeLine; 2]),
    Tap(TapLine),
    Reverse([RevLine; 2]),
}

/// The echo family's algorithm of one pair of channels
pub struct EchoFamily {
    knobs: Knobs<29>,
    mode: Mode,
    sync: Note,
    sample_rate: u32,
    bpm: f64,
    engine: Engine,
    duck: Ducker,
    pf: Frames,
    /// The note's length per frame of the piece (a synced delay follows it; see `tempo_frames`)
    units: [f64; GRID],
    tempo: Option<f64>,
    tempo_target: f64,
    tempo_step: f64,
    tempo_left: u32,
    peaks: [f32; 2],
}

impl std::fmt::Debug for EchoFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EchoFamily").field("mode", &self.mode).field("sync", &self.sync).finish_non_exhaustive()
    }
}

impl EchoFamily {
    fn new(knobs: Knobs<29>, mode: Mode, sync: Note, sample_rate: u32) -> Self {
        let engine = match mode {
            Mode::Tape => Engine::Tape([TapeLine::new(sample_rate), TapeLine::new(sample_rate)]),
            Mode::Tap => Engine::Tap(TapLine::new(sample_rate)),
            Mode::Reverse => Engine::Reverse([RevLine::new(sample_rate), RevLine::new(sample_rate)]),
        };
        Self {
            knobs,
            mode,
            sync,
            sample_rate,
            bpm: 120.0,
            engine,
            duck: Ducker { env: 0.0, gains: [1.0; GRID], amount: [0.0; GRID], reduction: 0.0 },
            pf: [[0.0; PF]; GRID],
            units: [0.0; GRID],
            tempo: None,
            tempo_target: 0.0,
            tempo_step: 0.0,
            tempo_left: 0,
            peaks: [0.0; 2],
        }
    }

    /// The length of the sync note in seconds at the host's tempo, `None` for free
    fn unit_seconds(&self) -> Option<f64> {
        self.sync.beats().map(|b| b * 60.0 / self.bpm.clamp(20.0, 400.0))
    }

    /// The note's length for each frame of a piece of `n` frames, in `units`: a change of the host's tempo glides from
    /// where the length is over `TEMPO_GLIDE` samples, one step a sample (so the result does not depend on the block
    /// that carried the change). Returns whether the unit is synced at all
    fn tempo_frames(&mut self, unit: Option<f64>, n: usize) -> bool {
        let Some(target) = unit else {
            self.tempo = None;
            return false;
        };
        let mut now = match self.tempo {
            Some(now) => now,
            None => {
                self.tempo_target = target;
                self.tempo_left = 0;
                target
            }
        };
        if target != self.tempo_target {
            self.tempo_target = target;
            self.tempo_step = (target - now) / f64::from(TEMPO_GLIDE);
            self.tempo_left = TEMPO_GLIDE;
        }
        for u in &mut self.units[..n] {
            if self.tempo_left > 0 {
                self.tempo_left -= 1;
                now = if self.tempo_left == 0 { target } else { now + self.tempo_step };
            }
            *u = now;
        }
        self.tempo = Some(now);
        true
    }
}

impl Effect for EchoFamily {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// The host's tempo, for the sync notes
    fn transport(&mut self, t: &Transport) {
        self.bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // A non-finite input sample is taken as silence: left in, it would stay in the ducker's envelope and in the
        // feedback paths, and the echo would be NaN from then on
        for frame in frames.iter_mut() {
            for x in frame.iter_mut() {
                if !x.is_finite() {
                    *x = 0.0;
                }
            }
        }
        let n = frames.len();
        let unit = self.unit_seconds();
        let synced = self.tempo_frames(unit, n);
        let sync: Option<&[f64]> = if synced { Some(&self.units[..n]) } else { None };
        let unit_end = sync.map(|u| u[n - 1]);
        for (f, a) in self.duck.amount[..n].iter_mut().enumerate() {
            *a = (at(&self.knobs, DUCK, f, n).0 / 100.0).clamp(0.0, 1.0);
        }
        let release = self.knobs.get(DUCK_RELEASE);
        self.duck.run(frames, release, self.sample_rate as f32);
        let gains = &self.duck.gains[..n];
        let (knobs, pf, sample_rate) = (&self.knobs, &mut self.pf, self.sample_rate);
        match &mut self.engine {
            Engine::Tape(lines) => {
                let moving = fill_tape(knobs, sample_rate, sync, n, pf);
                for (ch, line) in lines.iter_mut().enumerate() {
                    line.run(frames, ch, &pf[..n], moving, gains);
                }
            }
            Engine::Tap(line) => {
                let moving = fill_tap(knobs, sync, n, pf);
                let set = TapSet {
                    cross: knobs.on(TAP_CROSS),
                    haas: knobs.on(TAP_HAAS),
                    swap: knobs.on(TAP_SWAP),
                    moving,
                };
                line.run(frames, &set, &pf[..n], gains);
            }
            Engine::Reverse(lines) => {
                fill_rev(knobs, n, pf);
                let set = RevSet { time: rev_time(knobs, unit_end), xfade: knobs.get(REV_XFADE) };
                for (ch, line) in lines.iter_mut().enumerate() {
                    line.run(frames, ch, &set, &pf[..n], gains);
                }
            }
        }
        raise_peaks(&mut self.peaks, frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        match &mut self.engine {
            Engine::Tape(lines) => lines.iter_mut().for_each(TapeLine::reset),
            Engine::Tap(line) => line.reset(),
            Engine::Reverse(lines) => lines.iter_mut().for_each(RevLine::reset),
        }
        self.duck.env = 0.0;
        self.duck.reduction = 0.0;
        self.peaks = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.duck.env = old.duck.env;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.duck.reduction, self.peaks[0], self.peaks[1]]);
        self.duck.reduction = 0.0;
        self.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let sync = view.choice("sync", Note::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(EchoFamily::new(knobs, mode, sync, rate)))
}
