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
//! Latency: none (the echoes are delays, nothing is looked ahead).
//!
//! State, version 1: parameters `tapeSpeed` (0 to 10 in/s, 1), `tapeDry` (-90 to 0 dB, -90), `head1Pos`..`head4Pos`
//! (0 to 4 in, 0, 1, 2, 3), `head1Level`..`head4Level` (-90 to 0 dB, 0, -90, -90, -90); `tapLeftTime`,
//! `tapRightTime` (0 to 2000 ms, 100), `tapLeftFeedback`, `tapRightFeedback` (0 to 100 %, 0), `tapLeftLevel`,
//! `tapRightLevel` (-70 to 10 dB, 0), `tapDry` (-70 to 10 dB, 0), `tapCross`, `tapHaas`, `tapSwap` (0 or 1, 0);
//! `revTime` (0 to 5 s, 0), `revDry`, `revWet` (-70 to 0 dB, 0), `revFeedback` (0 to 1, 0), `revXfade` (0 to 5000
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
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s, raise_peaks};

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

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:echofamily", 1)
            .param(ParamSpec::new("tapeSpeed", 0.0, 10.0, 1.0).unit("in/s"))
            .param(ParamSpec::new("tapeDry", -90.0, 0.0, -90.0).unit("dB"))
            .param(ParamSpec::new("head1Pos", 0.0, 4.0, 0.0).unit("in"))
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
            .param(ParamSpec::new("revTime", 0.0, REV_MAX_S as f64, 0.0).unit("s"))
            .param(ParamSpec::new("revDry", -70.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("revWet", -70.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("revFeedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("revXfade", 0.0, 5000.0, 1250.0).unit("smp"))
            .param(ParamSpec::new("syncLeft", 1.0, 8.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("syncRight", 1.0, 8.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("duck", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("duckRelease", 10.0, 1000.0, 250.0).scale(Scale::Log).unit("ms"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Tap.key()))
            .field(FieldSpec::choice("sync", &NOTE_KEYS, Note::Free.key())),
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

/// TAP's `push_buffer`: the sample falling out of a ring buffer, and the new one going in
fn push(x: f32, ring: &mut [f32], buflen: usize, pos: &mut usize) -> f32 {
    let out = ring[*pos];
    ring[*pos] = x;
    *pos += 1;
    if *pos >= buflen {
        *pos = 0;
    }
    out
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

/// The tape's settings of a piece
#[derive(Clone, Copy)]
struct TapeSet {
    inc: f32,
    da: f32,
    t: [u32; 4],
    a: [f32; 4],
}

/// TAP's settings of a piece
#[derive(Clone, Copy)]
struct TapSet {
    ms_l: f32,
    ms_r: f32,
    fb_l: f32,
    fb_r: f32,
    st_l: f32,
    st_r: f32,
    dry: f32,
    cross: bool,
    haas: bool,
    swap: bool,
}

/// The reverse's settings of a piece
#[derive(Clone, Copy)]
struct RevSet {
    time: f32,
    dry: f32,
    wet: f32,
    fb: f32,
    xfade: f32,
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

    /// Runs side `ch` of the frames in place, the wet part of each frame scaled by `gains`
    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, set: &TapeSet, gains: &[f32]) {
        for (frame, &g) in frames.iter_mut().zip(gains) {
            let x = frame[ch];
            let fph = self.phase.floor() as u32;
            let tap = |d: u32| self.buf[(fph.wrapping_sub(d) & self.mask) as usize];
            let taps = tap(set.t[0]) * set.a[0] + tap(set.t[1]) * set.a[1] + tap(set.t[2]) * set.a[2] + tap(set.t[3]) * set.a[3];
            self.phase += set.inc;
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
            frame[ch] = taps * g + x * set.da;
            if self.phase >= self.size as f32 {
                self.phase -= self.size as f32;
            }
        }
    }
}

/// TAP's two delay lines (one per side), with the feedback that crosses when CROSS is on
struct TapLine {
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    pos_l: usize,
    pos_r: usize,
    mpx_l: f32,
    mpx_r: f32,
    sample_rate: u32,
}

impl TapLine {
    fn new(sample_rate: u32) -> Self {
        let len = (TAP_MAX_DELAY_MS as u64 * u64::from(sample_rate) / 1000) as usize;
        Self { ring_l: vec![0.0; len], ring_r: vec![0.0; len], pos_l: 0, pos_r: 0, mpx_l: 0.0, mpx_r: 0.0, sample_rate }
    }

    fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.pos_l = 0;
        self.pos_r = 0;
        self.mpx_l = 0.0;
        self.mpx_r = 0.0;
    }

    fn run(&mut self, frames: &mut [[f32; 2]], set: &TapSet, gains: &[f32]) {
        let sr = self.sample_rate as f32;
        let buflen_l = ((set.ms_l * sr / 1000.0) as usize).min(self.ring_l.len());
        let buflen_r = ((set.ms_r * sr / 1000.0) as usize).min(self.ring_r.len());
        for (frame, &g) in frames.iter_mut().zip(gains) {
            let in_l = frame[0];
            let mut in_r = frame[1];
            let out_l = in_l * set.dry + self.mpx_l * set.st_l * g;
            let out_r = in_r * set.dry + self.mpx_r * set.st_r * g;
            if set.haas {
                in_r = 0.0;
            }
            if !set.cross {
                self.mpx_l = tap_m(push(in_l + self.mpx_l * set.fb_l, &mut self.ring_l, buflen_l, &mut self.pos_l));
                self.mpx_r = tap_m(push(in_r + self.mpx_r * set.fb_r, &mut self.ring_r, buflen_r, &mut self.pos_r));
            } else {
                self.mpx_r = tap_m(push(in_l + self.mpx_l * set.fb_l, &mut self.ring_l, buflen_l, &mut self.pos_l));
                self.mpx_l = tap_m(push(in_r + self.mpx_r * set.fb_r, &mut self.ring_r, buflen_r, &mut self.pos_r));
            }
            *frame = if set.swap { [out_r, out_l] } else { [out_l, out_r] };
        }
    }
}

/// The swh reverse delay: one copy per side. The delay is read back from a buffer of twice its length, so the echo
/// is the input reversed; the feedback is taken from what was read (the dry too), as in the original
struct RevLine {
    buf: Vec<f32>,
    size: u32,
    write_phase: i64,
    delay_samples: f32,
    last_time: f32,
    sample_rate: u32,
}

impl RevLine {
    fn new(sample_rate: u32) -> Self {
        let size = sample_rate * 5 * 2;
        // (one spare element: a read at twice the longest delay, with the write head at 0, lands on it, and it is never
        // written, as the original's zeroed buffer has it)
        Self { buf: vec![0.0; size as usize + 1], size, write_phase: 0, delay_samples: 0.0, last_time: 0.0, sample_rate }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write_phase = 0;
        self.delay_samples = 0.0;
        self.last_time = 0.0;
    }

    /// CALC_DELAY of the swh source
    fn calc_delay(&self, time: f32) -> f32 {
        f_clamp(time * self.sample_rate as f32, 1.0, (self.size + 1) as f32)
    }

    fn run(&mut self, frames: &mut [[f32; 2]], ch: usize, set: &RevSet, gains: &[f32]) {
        let (dry, wet, feedback) = (set.dry, set.wet, set.fb);
        let xfade = set.xfade;
        if self.write_phase == 0 {
            self.last_time = set.time;
            self.delay_samples = self.calc_delay(set.time);
        }
        if set.time == self.last_time {
            let idelay = self.delay_samples as i64;
            let delay2 = idelay * 2;
            let mut xf = xfade as i64;
            if xf > idelay {
                xf = idelay / 2;
            }
            for (frame, &g) in frames.iter_mut().zip(gains) {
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
        } else {
            let next = self.calc_delay(set.time);
            let slope = (next - self.delay_samples) / frames.len() as f32;
            for (frame, &g) in frames.iter_mut().zip(gains) {
                self.delay_samples += slope;
                let delay2 = (self.delay_samples * 2.0) as i64;
                self.write_phase = (self.write_phase + 1) % delay2;
                let read_phase = delay2 - self.write_phase;
                let idelay = (self.delay_samples as i64).max(1);
                let x = frame[ch];
                let wet_part = wet * self.buf[read_phase as usize];
                let dry_part = dry * x;
                let read = wet_part + dry_part;
                let m = self.write_phase % idelay;
                let fade = if (m as f32) < xfade {
                    (m as f64 / (1.0 * xfade as f64)) as f32
                } else if (m as f32) > (idelay as f32 - xfade) {
                    ((idelay - m) as f64 / (1.0 * xfade as f64)) as f32
                } else {
                    1.0
                };
                self.buf[self.write_phase as usize] = flush(fade * (x + feedback * read));
                frame[ch] = wet_part * g + dry_part;
            }
            self.last_time = set.time;
        }
    }
}

/// The ducking's envelope and the gain it gives each frame of a piece
struct Ducker {
    env: f32,
    gains: [f32; GRID],
    reduction: f32,
}

impl Ducker {
    /// Fills `gains` for the frames: 1 minus `amount` of the input's envelope (its peak, both sides)
    fn run(&mut self, frames: &[[f32; 2]], amount: f32, release_ms: f32, sample_rate: f32) {
        let attack = 1.0 - (-1.0 / (0.001 * sample_rate)).exp();
        let release = 1.0 - (-1.0 / (release_ms * 0.001 * sample_rate)).exp();
        for (frame, gain) in frames.iter().zip(self.gains.iter_mut()) {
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
            duck: Ducker { env: 0.0, gains: [1.0; GRID], reduction: 0.0 },
            peaks: [0.0; 2],
        }
    }

    /// The length of the sync note in seconds at the host's tempo, `None` for free
    fn unit_seconds(&self) -> Option<f64> {
        self.sync.beats().map(|b| b * 60.0 / self.bpm.clamp(20.0, 400.0))
    }

    fn tape_set(&self, unit: Option<f64>) -> TapeSet {
        let k = &self.knobs;
        let inc = f_clamp(k.get(TAPE_SPEED), 0.0, 40.0);
        let speed = inc;
        let sr = self.sample_rate as f32;
        let size = tape_size(self.sample_rate);
        let t = HEAD_POS.map(|i| {
            let d = k.get(i);
            match unit {
                // a distance counted in notes: the note's time at the tape's speed
                Some(u) => (f64::from(d) * u * f64::from(self.sample_rate) * f64::from(speed))
                    .round()
                    .clamp(0.0, f64::from(size.saturating_sub(2))) as u32,
                None => (d * sr).round_ties_even() as u32,
            }
        });
        TapeSet {
            inc,
            da: db_co(k.get(TAPE_DRY)),
            t,
            a: HEAD_LEVEL.map(|i| db_co(k.get(i))),
        }
    }

    fn tap_set(&self, unit: Option<f64>) -> TapSet {
        let k = &self.knobs;
        let (ms_l, ms_r) = match unit {
            Some(u) => {
                let ms = |mult: usize| (u * 1000.0 * k.get(mult).round() as f64).min(f64::from(TAP_MAX_DELAY_MS)) as f32;
                (ms(SYNC_LEFT), ms(SYNC_RIGHT))
            }
            None => (k.get(TAP_LEFT_TIME), k.get(TAP_RIGHT_TIME)),
        };
        let lim = |v: f32| v.clamp(0.0, TAP_MAX_DELAY_MS);
        // (the feedback is TAP's: the percentage over 100, limited, in double)
        let fb = |i: usize| (f64::from(k.get(i)) / 100.0).clamp(0.0, 100.0) as f32;
        let lin = |i: usize| db_co(k.get(i).clamp(-70.0, 10.0));
        TapSet {
            ms_l: lim(ms_l),
            ms_r: lim(ms_r),
            fb_l: fb(TAP_LEFT_FEEDBACK),
            fb_r: fb(TAP_RIGHT_FEEDBACK),
            st_l: lin(TAP_LEFT_LEVEL),
            st_r: lin(TAP_RIGHT_LEVEL),
            dry: lin(TAP_DRY),
            cross: k.on(TAP_CROSS),
            haas: k.on(TAP_HAAS),
            swap: k.on(TAP_SWAP),
        }
    }

    fn rev_set(&self, unit: Option<f64>) -> RevSet {
        let k = &self.knobs;
        let time = match unit {
            Some(u) => (u * k.get(SYNC_LEFT).round() as f64).min(f64::from(REV_MAX_S)) as f32,
            None => k.get(REV_TIME),
        };
        RevSet {
            time: time.clamp(0.0, REV_MAX_S),
            dry: db_co(k.get(REV_DRY).clamp(-70.0, 0.0)),
            wet: db_co(k.get(REV_WET).clamp(-70.0, 0.0)),
            fb: k.get(REV_FEEDBACK),
            xfade: k.get(REV_XFADE),
        }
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
        let n = frames.len();
        let unit = self.unit_seconds();
        let amount = (self.knobs.get(DUCK) / 100.0).clamp(0.0, 1.0);
        self.duck.run(frames, amount, self.knobs.get(DUCK_RELEASE), self.sample_rate as f32);
        let gains = &self.duck.gains[..n];
        let (tape, tap, rev) = (self.tape_set(unit), self.tap_set(unit), self.rev_set(unit));
        match &mut self.engine {
            Engine::Tape(lines) => {
                for (ch, line) in lines.iter_mut().enumerate() {
                    line.run(frames, ch, &tape, gains);
                }
            }
            Engine::Tap(line) => line.run(frames, &tap, gains),
            Engine::Reverse(lines) => {
                for (ch, line) in lines.iter_mut().enumerate() {
                    line.run(frames, ch, &rev, gains);
                }
            }
        }
        raise_peaks(&mut self.peaks, frames);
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
    let knobs = Knobs::from_state(state, &KEYS)?;
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let sync = view.choice("sync", Note::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(EchoFamily::new(knobs, mode, sync, rate)))
}
