//! Tape echo: a loop-of-tape echo of the seventies, one record head and three playback heads, in a 19" rack
//! version. The unit is an invented one (the Elstrand TE-3 "Tapeloop Echo"); what it does is what the genre did:
//! a capstan pulls a loop of tape past the record head and then past three playback heads set one, two and three
//! spans downstream; what was recorded comes back from each head that is switched on, goes round again through the
//! INTENSITY control, and each trip puts it through the record amplifier, the tape and the playback head again.
//!
//! The tape is simulated as tape: the audio is stored where the tape is, not when it was written. Each written
//! sample is stamped with the tape position `P` of the record head (the running sum of the speed), and a playback
//! head, `d` of tape downstream, reads the sample stamped `P - d`, found by Newton steps on the stored stamps and
//! read with a four-point cubic. So the repeat time is `d / speed`, and when the speed changes (the REPEAT knob, the
//! tempo, the wow and flutter) what is on the tape plays back at the new speed: the pitch glides as on a real
//! machine, with nothing to click, since the position is continuous. The same speed pulls the tape past the record
//! head and the playback heads, so the wow and the flutter, which are in the capstan, are in both, as in the real
//! thing (they cancel a little in the first repeat and add up in the later ones).
//!
//! The path, per side (the two sides share one tape's speed; each has its own tape):
//! - the input stage: an op-amp buffer, clean to 20 dB over 0 VU;
//! - RECORD (-12 to +24 dB): the record level, then the intensity's feedback is added;
//! - the record amplifier: a transistor stage with a lopsided soft clip (`Colour::Tube`), 12 dB over 0 VU: its
//!   second harmonic leads;
//! - the tape: `Colour::Tape`, saturating 8 dB over 0 VU (the repeats a loop of tape holds can never be louder than
//!   that shoulder, which is what keeps the self-oscillation bounded: the loop's peak is the tape's, not the gain's);
//! - the tape's position stamps, the capstan (speed glides to its new value in 120 ms like a flywheel, in the log
//!   domain so a pitch moves evenly; wow 0.5 Hz plus drift, flutter 6 and 11 Hz plus drift, up to 0.5 % and 0.2 % of
//!   the speed), the three heads (spans of one, two and three times the REPEAT time, the head select picks the
//!   combination, gains 1, 0.85, 0.72 for the heads' gaps and spacing);
//! - the playback amplifier, after the heads' sum: the tape's hiss (white, -62 dBFS, before the filters, so the
//!   loop shapes it), a 35 Hz coupling high-pass, the head bump (a +2 dB peak at 85 Hz, Q 1, rising with the speed),
//!   and the head and tape's high-frequency loss, two one-pole low-passes at 5 kHz at speed 1 (the 200 ms setting;
//!   the corner follows the square root of the speed, so a slow tape is darker; TONE moves it from 0.57 to 1.74
//!   times). It sits in the loop, so each trip loses more top and gains more bump;
//! - INTENSITY (0 to 10): the feedback `1.25 (i/10)^1.5` of the sum, divided by the weight of the heads switched on
//!   so that a head select does not change the loop's gain. The loop passes unity at the bump first and in the mids
//!   at 8.6: it rings from about 8.2 and sings at the top of the knob;
//! - LEVEL (-60 to +6 dB), the output stage (an op-amp curve, `Colour::OpAmp` at 1.0 = 0 dBFS, so the echo itself
//!   never gets past full scale), and ECHO ONLY: on, only the echoes leave (the dry is the host's); off, the dry
//!   goes through too, as the unit's MIX position does.
//!
//! The repeat time (REPEAT, 40 to 600 ms for the first head; SYNC makes it a note value at the host's tempo,
//! folded by octaves into that range) is the time from the record head to head 1 (the position read is moved
//! earlier by the record chain's own delay, so the repeats keep the time they are set at: measured, the first echo is
//! 0.06 to 0.11 ms late (the input stage and the filters) and each later repeat 0.01 ms later still). The delay is 0
//! for the host: the dry does not pass through the box.
//!
//! Measured (tests/tapeecho.rs), 48 kHz: the first echo of a 1 kHz tone at 0 VU is -0.3 dB, with a second harmonic of
//! 1.2 % and a third of 1.1 % (the transistor stage's and the tape's); pushed 12 dB by RECORD it grows 8.5 dB, with the
//! third at 10.9 %. At 200 ms the echo's response is +1.3 dB at 85 Hz (the bump), -6.1 dB at 5 kHz and -16.1 dB at
//! 10 kHz; at 5 kHz it is -1.2 dB at 40 ms and -11.2 dB at 500 ms. A 400 Hz burst over a 5 kHz one (INTENSITY 6, 100 ms)
//! is 3.6, 7.3 and 10.6 dB louder at the first three repeats. At INTENSITY 5 each repeat is 7.4 dB under the one
//! before. After a burst the last second at 20 s, in dBFS, for INTENSITY 6, 7, 7.8, 8.4, 9, 10: -68.6 (the floor),
//! -67.5, -58.6, -15.0, -12.7, -11.0. Thirty seconds at INTENSITY 10: the peak is 0.45 (-6.9 dBFS) at the defaults,
//! 0.98 with the heads on and the output up, and 1.000 (the output stage's ceiling) with RECORD +24, LEVEL +6 and
//! 40 ms. A move of REPEAT from 180 to 90 ms takes the pitch of a 1 kHz echo to 1590 Hz and back to 1000 Hz, with the
//! largest step between samples 0.205 of the peak (a sine of that pitch steps 0.208); 40 to 600 ms and back, and
//! every other knob, make no step either. WOW at 1 bends the echo's pitch by 0.72 % at most, FLUTTER at 1 by 0.29 %.
//! The floor, silence in, defaults: -69.8 dBFS. The delay of the tempo lock is within 0.15 ms of the note value.
//!
//! State, version 1: `repeat` (40 to 600 ms, 180, log), `intensity` (0 to 10, 3), `record` (-12 to +24 dB, 0),
//! `level` (-60 to +6 dB, 0), `wow` (0 to 1, 0.25), `flutter` (0 to 1, 0.25), `tone` (0 to 10, 5), `echoonly` (switch,
//! on); fields `heads` (`h1`, `h2`, `h3`, `h12`, `h13`, `h23`, `h123`; `h12`) and `sync` (`free`, `half`, `quarter`,
//! `quarter_triplet`, `dotted_eighth`, `eighth`, `eighth_triplet`, `sixteenth`; `free`: REPEAT rules). The window's
//! live frame, six little-endian `f32`: the record peak and the echo peak since the last frame (linear), the
//! reels' angle in turns (0 to 1), the tape speed (1 is a 200 ms first head), the heads that are on (bit 0 is head 1:
//! a number 1 to 7) and whether the repeat time is locked to the tempo (1) or free (0). A change of a field rebuilds the
//! unit, which takes over the sound of the old one (the head gains glide to the new select).

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, Stage, db};
use lm_dsp::math::{SinTable, TanhTable};
use lm_dsp::noise::White;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};

pub const ID: &str = "tapeecho";
const KEYS: [&str; 8] = ["repeat", "intensity", "record", "level", "wow", "flutter", "tone", "echoonly"];
const REPEAT: usize = 0;
const INTENSITY: usize = 1;
const RECORD: usize = 2;
const LEVEL: usize = 3;
const WOW: usize = 4;
const FLUTTER: usize = 5;
const TONE: usize = 6;
const ECHO_ONLY: usize = 7;

/// Which playback heads are on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heads {
    H1,
    H2,
    H3,
    H12,
    H13,
    H23,
    H123,
}

impl Heads {
    pub const ALL: [Heads; 7] = [Heads::H1, Heads::H2, Heads::H3, Heads::H12, Heads::H13, Heads::H23, Heads::H123];

    pub fn key(self) -> &'static str {
        match self {
            Heads::H1 => "h1",
            Heads::H2 => "h2",
            Heads::H3 => "h3",
            Heads::H12 => "h12",
            Heads::H13 => "h13",
            Heads::H23 => "h23",
            Heads::H123 => "h123",
        }
    }

    pub fn from_key(key: &str) -> Option<Heads> {
        Heads::ALL.into_iter().find(|h| h.key() == key)
    }

    /// Which of the three heads are on
    pub fn mask(self) -> [bool; 3] {
        match self {
            Heads::H1 => [true, false, false],
            Heads::H2 => [false, true, false],
            Heads::H3 => [false, false, true],
            Heads::H12 => [true, true, false],
            Heads::H13 => [true, false, true],
            Heads::H23 => [false, true, true],
            Heads::H123 => [true, true, true],
        }
    }
}

const HEAD_KEYS: [&str; 7] = ["h1", "h2", "h3", "h12", "h13", "h23", "h123"];

/// The note values the first head's time can be locked to, in beats (a quarter note is one)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    Free,
    Half,
    Quarter,
    QuarterTriplet,
    DottedEighth,
    Eighth,
    EighthTriplet,
    Sixteenth,
}

impl Sync {
    pub const ALL: [Sync; 8] = [
        Sync::Free,
        Sync::Half,
        Sync::Quarter,
        Sync::QuarterTriplet,
        Sync::DottedEighth,
        Sync::Eighth,
        Sync::EighthTriplet,
        Sync::Sixteenth,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Sync::Free => "free",
            Sync::Half => "half",
            Sync::Quarter => "quarter",
            Sync::QuarterTriplet => "quarter_triplet",
            Sync::DottedEighth => "dotted_eighth",
            Sync::Eighth => "eighth",
            Sync::EighthTriplet => "eighth_triplet",
            Sync::Sixteenth => "sixteenth",
        }
    }

    pub fn from_key(key: &str) -> Option<Sync> {
        Sync::ALL.into_iter().find(|s| s.key() == key)
    }

    /// The note value in beats (0 for free)
    pub fn beats(self) -> f64 {
        match self {
            Sync::Free => 0.0,
            Sync::Half => 2.0,
            Sync::Quarter => 1.0,
            Sync::QuarterTriplet => 2.0 / 3.0,
            Sync::DottedEighth => 0.75,
            Sync::Eighth => 0.5,
            Sync::EighthTriplet => 1.0 / 3.0,
            Sync::Sixteenth => 0.25,
        }
    }
}

const SYNC_KEYS: [&str; 8] =
    ["free", "half", "quarter", "quarter_triplet", "dotted_eighth", "eighth", "eighth_triplet", "sixteenth"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.tapeecho.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 24 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:tapeecho", 1)
            .param(ParamSpec::new("repeat", 40.0, 600.0, 180.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("intensity", 0.0, 10.0, 3.0))
            .param(ParamSpec::new("record", -12.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new("level", -60.0, 6.0, 0.0).unit("dB"))
            .param(ParamSpec::new("wow", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("flutter", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("tone", 0.0, 10.0, 5.0))
            .param(ParamSpec::new("echoonly", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("heads", &HEAD_KEYS, Heads::H12.key()))
            .field(FieldSpec::choice("sync", &SYNC_KEYS, Sync::Free.key())),
    ]
}

/// The first head's span of tape, in seconds of tape at speed 1 (so the first head is 200 ms away at speed 1)
const SPAN: f64 = 0.2;
/// The first head's time range, s
const TIME_MIN: f64 = 0.04;
const TIME_MAX: f64 = 0.6;
/// The longest delay the memory holds: the third head at the slowest speed, the flutter, and room for the cubic
const MEMORY_SECONDS: f64 = 3.0 * TIME_MAX * 1.03 + 0.15;
/// The heads' gains
const HEAD_GAIN: [f32; 3] = [1.0, 0.85, 0.72];
/// The record chain's delay in samples (the record amplifier's and the tape's stages, and the feedback's one
/// sample): the heads are read this much earlier, so the repeats keep their time. Measured
const LOOP_DELAY: f64 = 10.0;
/// The clipping levels over 0 VU, dB
const INPUT_HEADROOM: f32 = 20.0;
const AMP_HEADROOM: f32 = 12.0;
const TAPE_HEADROOM: f32 = 8.0;
/// The tape's hiss before the playback filters, dBFS
const HISS: f32 = -62.0;
/// The feedback at INTENSITY 10, and the curve's exponent
const FEEDBACK_MAX: f32 = 1.25;
const FEEDBACK_EXPONENT: f32 = 1.5;
/// The speed's flywheel, s, and the other glides, ms
const FLYWHEEL: f32 = 0.12;
const GLIDE_MS: f32 = 15.0;
/// The playback amplifier: coupling high-pass, head bump (Hz at speed 1, how much it adds), the high-frequency
/// corner at speed 1, and how much TONE moves it (decades over its half range)
const COUPLING_HZ: f32 = 35.0;
const BUMP_HZ: f32 = 85.0;
const BUMP_ADD: f32 = 0.26;
const LOSS_HZ: f32 = 5000.0;
const TONE_DECADES: f32 = 0.24;
/// The capstan's deviation at WOW and FLUTTER 1 (fraction of the speed)
const WOW_DEPTH: f32 = 0.005;
const FLUTTER_DEPTH: f32 = 0.002;
/// How often the playback filters' coefficients are worked out again, samples
const COEFF_EVERY: usize = 8;

/// The knobs worked out for a piece
struct Set {
    ln_speed: f32,
    feedback: f32,
    record: f32,
    level: f32,
    wow: f32,
    flutter: f32,
    tone: f32,
    heads: [f32; 3],
    dry: f32,
}

/// A trapezoidal one-pole low-pass (stable when its corner moves)
#[derive(Clone, Copy, Default)]
struct OnePole {
    s: f32,
}

impl OnePole {
    #[inline]
    fn low(&mut self, x: f32, g: f32) -> f32 {
        let gg = g / (1.0 + g);
        let v = (x - self.s) * gg;
        let y = v + self.s;
        self.s = y + v;
        y
    }
}

/// A trapezoidal state-variable filter's memory, used as the head bump's band-pass
#[derive(Clone, Copy, Default)]
struct Svf {
    s1: f32,
    s2: f32,
}

impl Svf {
    /// The band-pass of `x` with `g = tan(pi f / rate)` and `r = 1 / (2 Q)`, of peak gain 1 / (2r)
    #[inline]
    fn band(&mut self, x: f32, g: f32, r: f32) -> f32 {
        let hp = (x - (2.0 * r + g) * self.s1 - self.s2) / (1.0 + 2.0 * r * g + g * g);
        let bp = g * hp + self.s1;
        let lp = g * bp + self.s2;
        self.s1 = g * hp + bp;
        self.s2 = g * bp + lp;
        bp
    }
}

/// The playback filters' coefficients
#[derive(Clone, Copy)]
struct Coeffs {
    coupling: f32,
    bump: f32,
    loss: f32,
}

/// All the sound of the unit: what a rebuilt effect takes over from the old one
struct Tape {
    rate: f32,
    memory: usize,
    audio: [Vec<f32>; 2],
    /// The tape position stamped on each sample of the memory
    stamp: Vec<f64>,
    /// The absolute index of the next write
    write: u64,
    /// The tape position of the last write
    position: f64,
    /// Where each head reads (an absolute index, between samples)
    reads: [f64; 3],
    /// ln of the speed (the flywheel's), its glide, and the capstan's waves
    ln_speed: f32,
    flywheel: f32,
    phase: [f32; 3],
    wander: [f32; 2],
    /// The two drifts' one-pole coefficient and the scale that brings them back to unit RMS
    drifts: [(f32, f32); 2],
    /// The speed (the exponential of `ln_speed`) and the `ln_speed` it was worked out for
    speed_of: (f32, f32),
    noise: White,
    /// The glides: feedback, record, level, dry, tone, wow, flutter depths, heads
    glide: f32,
    feedback: f32,
    record: f32,
    level: f32,
    dry: f32,
    tone: f32,
    depth: [f32; 2],
    heads: [f32; 3],
    input: Stage,
    amp: Stage,
    tape: Stage,
    hiss: Hiss,
    coupling: [OnePole; 2],
    bump: [Svf; 2],
    loss: [[OnePole; 2]; 2],
    coeffs: Coeffs,
    feed: [f32; 2],
    tick: usize,
    peaks: [f32; 2],
}

impl Tape {
    fn new(rate: f32, seed: u64, speed: f32) -> Self {
        let memory = (MEMORY_SECONDS * f64::from(rate)) as usize + 8;
        let follow = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        let step = f64::from(speed) / f64::from(rate);
        // the memory starts as an old tape that ran at the starting speed
        let stamp = (0..memory).map(|i| (i as f64 - memory as f64) * step).collect();
        Self {
            rate,
            memory,
            audio: [vec![0.0; memory], vec![0.0; memory]],
            stamp,
            write: memory as u64,
            position: 0.0,
            reads: [(memory - 10) as f64; 3],
            ln_speed: speed.ln(),
            flywheel: follow(FLYWHEEL * 1000.0),
            phase: [0.0, 1.3, 4.1],
            wander: [0.0; 2],
            drifts: [0.8f32, 14.0].map(|hz| {
                let a = 1.0 - (-std::f32::consts::TAU * hz / rate).exp();
                (a, ((2.0 - a) / a).sqrt())
            }),
            speed_of: (f32::NAN, 0.0),
            noise: White::new(seed ^ 0x7a9e),
            glide: follow(GLIDE_MS),
            feedback: 0.0,
            record: 1.0,
            level: 1.0,
            dry: 0.0,
            tone: 1.0,
            depth: [0.0; 2],
            heads: [0.0; 3],
            input: Stage::new(Colour::OpAmp, INPUT_HEADROOM, rate),
            amp: Stage::new(Colour::Tube, AMP_HEADROOM, rate),
            tape: Stage::new(Colour::Tape, TAPE_HEADROOM, rate),
            hiss: Hiss::new(seed),
            coupling: [OnePole::default(); 2],
            bump: [Svf::default(); 2],
            loss: [[OnePole::default(); 2]; 2],
            coeffs: Coeffs { coupling: 0.0, bump: 0.0, loss: 0.0 },
            feed: [0.0; 2],
            tick: 0,
            peaks: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.audio.iter_mut().for_each(|a| a.fill(0.0));
        self.input.reset();
        self.amp.reset();
        self.tape.reset();
        self.coupling = [OnePole::default(); 2];
        self.bump = [Svf::default(); 2];
        self.loss = [[OnePole::default(); 2]; 2];
        self.feed = [0.0; 2];
        self.peaks = [0.0; 2];
    }

    /// The index in the memory of the absolute index `a`
    #[inline]
    fn at(&self, a: u64) -> usize {
        (a % self.memory as u64) as usize
    }

    /// The index after `i` in the memory
    #[inline]
    fn next(&self, i: usize) -> usize {
        if i + 1 == self.memory { 0 } else { i + 1 }
    }

    /// One Newton step on the stamps toward the index whose stamp is `q`, from `r`
    #[inline]
    fn locate(&self, r: f64, q: f64) -> f64 {
        let i = r.floor();
        let i0 = self.at(i as u64);
        let i1 = self.next(i0);
        let (p0, p1) = (self.stamp[i0], self.stamp[i1]);
        let slope = (p1 - p0).max(1e-12);
        r + (q - (p0 + slope * (r - i))) / slope
    }

    /// The memory read at the absolute index `r` with a four-point cubic
    #[inline]
    fn read(&self, r: f64) -> [f32; 2] {
        let i = r.floor();
        let t = (r - i) as f32;
        let i0 = self.at(i as u64 - 1);
        let i1 = self.next(i0);
        let i2 = self.next(i1);
        let i3 = self.next(i2);
        [0, 1].map(|ch| {
            let a = &self.audio[ch];
            let (y0, y1, y2, y3) = (a[i0], a[i1], a[i2], a[i3]);
            let (c1, c2, c3) =
                (0.5 * (y2 - y0), y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3, 0.5 * (y3 - y0) + 1.5 * (y1 - y2));
            ((c3 * t + c2) * t + c1) * t + y1
        })
    }

    /// The capstan's relative deviation now: the wow and the flutter, with their drifts
    #[inline]
    fn deviation(&mut self) -> f32 {
        const TAU: f32 = std::f32::consts::TAU;
        let rate = self.rate;
        let hz = [0.52, 6.1, 11.3];
        for (p, f) in self.phase.iter_mut().zip(hz) {
            *p += TAU * f / rate;
            if *p > TAU {
                *p -= TAU;
            }
        }
        // drifts: white noise through one pole, scaled back to about unit RMS
        let drift = |state: &mut f32, (a, scale): (f32, f32), white: f32| {
            *state += (white - *state) * a;
            *state * scale
        };
        let (w, f) = (self.noise.next(), self.noise.next());
        // (the sines by the table, in turns; the drifts' one-pole coefficients are worked out once)
        let sines = SinTable::get();
        let turns = 1.0 / TAU;
        let wow = 0.6 * sines.sin_turns(self.phase[0] * turns) + 0.4 * drift(&mut self.wander[0], self.drifts[0], w);
        let flutter = 0.5 * sines.sin_turns(self.phase[1] * turns)
            + 0.3 * sines.sin_turns(self.phase[2] * turns)
            + 0.3 * drift(&mut self.wander[1], self.drifts[1], f);
        self.depth[0] * wow + self.depth[1] * flutter
    }

    /// The playback filters' coefficients for the speed `v` and the tone factor
    fn work_out(&mut self, v: f32) {
        let pi = std::f32::consts::PI;
        let g = |hz: f32| (pi * (hz / self.rate).min(0.45)).tan();
        let loss = (LOSS_HZ * v.sqrt() * self.tone).clamp(1200.0, 14_000.0);
        self.coeffs = Coeffs { coupling: g(COUPLING_HZ), bump: g((BUMP_HZ * v).clamp(40.0, 220.0)), loss: g(loss) };
    }

    fn run(&mut self, frames: &mut [[f32; 2]], s: &Set) {
        let follow = self.glide;
        let tab = TanhTable::get();
        for frame in frames.iter_mut() {
            self.feedback += (s.feedback - self.feedback) * follow;
            self.record += (s.record - self.record) * follow;
            self.level += (s.level - self.level) * follow;
            self.dry += (s.dry - self.dry) * follow;
            self.tone += (s.tone - self.tone) * follow * 0.3;
            self.depth[0] += (s.wow - self.depth[0]) * follow;
            self.depth[1] += (s.flutter - self.depth[1]) * follow;
            for (h, t) in self.heads.iter_mut().zip(s.heads) {
                *h += (t - *h) * follow;
            }
            // the capstan
            self.ln_speed += (s.ln_speed - self.ln_speed) * self.flywheel;
            if self.ln_speed != self.speed_of.0 {
                self.speed_of = (self.ln_speed, self.ln_speed.exp());
            }
            let speed = self.speed_of.1;
            let v = (speed * (1.0 + self.deviation())).max(0.05);
            if self.tick % COEFF_EVERY == 0 {
                self.work_out(speed);
            }
            self.tick = self.tick.wrapping_add(1);
            self.position += f64::from(v) / f64::from(self.rate);

            // the record side: input stage, record level, what the heads gave back, amplifier, tape
            let x = [finite(frame[0]), finite(frame[1])];
            let mut rec = [x];
            self.input.process(&mut rec, 1.0);
            let mut rec = rec[0];
            for (r, f) in rec.iter_mut().zip(self.feed) {
                *r = *r * self.record + f;
            }
            let mut rec = [rec];
            self.amp.process(&mut rec, 1.0);
            self.tape.process(&mut rec, 1.0);
            let rec = rec[0];
            let w = self.at(self.write);
            for ch in 0..2 {
                self.audio[ch][w] = rec[ch];
            }
            self.stamp[w] = self.position;
            self.write += 1;
            self.peaks[0] = self.peaks[0].max(rec[0].abs()).max(rec[1].abs());

            // the heads: where on the tape each is, in tape position, and what they read
            let early = LOOP_DELAY / f64::from(self.rate) * f64::from(v);
            let newest = (self.write - 3) as f64;
            let oldest = (self.write - self.memory as u64 + 4) as f64;
            let mut play = [0.0f32; 2];
            for h in 0..3 {
                let q = self.position - SPAN * (h + 1) as f64 + early;
                let mut r = self.reads[h];
                for _ in 0..2 {
                    r = self.locate(r.clamp(oldest, newest), q);
                }
                r = r.clamp(oldest, newest);
                self.reads[h] = r;
                let gain = self.heads[h] * HEAD_GAIN[h];
                if gain > 1e-6 {
                    let heard = self.read(r);
                    for (p, v) in play.iter_mut().zip(heard) {
                        *p += gain * v;
                    }
                }
            }
            let weight: f32 = (0..3).map(|h| self.heads[h] * HEAD_GAIN[h]).sum();

            // the playback amplifier: hiss, coupling, head bump, high-frequency loss
            let mut play = [play];
            self.hiss.add(&mut play, HISS);
            let c = self.coeffs;
            let mut play = play[0];
            for ch in 0..2 {
                let mut y = play[ch];
                y -= self.coupling[ch].low(y, c.coupling);
                y += BUMP_ADD * self.bump[ch].band(y, c.bump, 0.5);
                y = self.loss[ch][0].low(y, c.loss);
                y = self.loss[ch][1].low(y, c.loss);
                if y.abs() < 1e-20 {
                    y = 0.0;
                }
                play[ch] = y;
            }
            let feed = self.feedback / weight.max(0.3);
            self.feed = [play[0] * feed, play[1] * feed];

            // the output stage and the dry
            let gain = self.level;
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                out[ch] = Colour::OpAmp.shape_fast(tab, play[ch] * gain) + x[ch] * self.dry;
            }
            self.peaks[1] = self.peaks[1].max(out[0].abs()).max(out[1].abs());
            *frame = out;
        }
    }
}

#[inline]
fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

struct TapeEcho {
    knobs: Knobs<8>,
    heads: Heads,
    sync: Sync,
    bpm: f64,
    tape: Tape,
    /// Nothing has played yet: the first tempo heard sets the speed at once
    fresh: bool,
}

/// The first head's time in seconds for a knob in ms, or a note value at `bpm` folded by octaves into the range
fn first_head(repeat_ms: f32, sync: Sync, bpm: f64) -> f64 {
    if sync == Sync::Free {
        return (f64::from(repeat_ms) * 0.001).clamp(TIME_MIN, TIME_MAX);
    }
    let mut t = sync.beats() * 60.0 / bpm.clamp(20.0, 400.0);
    while t > TIME_MAX {
        t *= 0.5;
    }
    while t < TIME_MIN {
        t *= 2.0;
    }
    t
}

impl TapeEcho {
    fn new(knobs: Knobs<8>, heads: Heads, sync: Sync, rate: f32, seed: u64) -> Self {
        let bpm = 120.0;
        let t1 = first_head(knobs.get(REPEAT), sync, bpm);
        let mut tape = Tape::new(rate, seed, (SPAN / t1) as f32);
        tape.heads = heads.mask().map(|on| if on { 1.0 } else { 0.0 });
        Self { knobs, heads, sync, bpm, tape, fresh: true }
    }

    fn set(&self) -> Set {
        let k = &self.knobs;
        let t1 = first_head(k.get(REPEAT), self.sync, self.bpm);
        let intensity = (k.get(INTENSITY) / 10.0).clamp(0.0, 1.0);
        Set {
            ln_speed: (SPAN / t1).ln() as f32,
            feedback: FEEDBACK_MAX * intensity.powf(FEEDBACK_EXPONENT),
            record: db(k.get(RECORD).clamp(-12.0, 24.0)),
            level: db(k.get(LEVEL).clamp(-60.0, 6.0)),
            wow: k.get(WOW).clamp(0.0, 1.0) * WOW_DEPTH,
            flutter: k.get(FLUTTER).clamp(0.0, 1.0) * FLUTTER_DEPTH,
            tone: 10f32.powf((k.get(TONE).clamp(0.0, 10.0) - 5.0) / 5.0 * TONE_DECADES),
            heads: self.heads.mask().map(|on| if on { 1.0 } else { 0.0 }),
            dry: if k.on(ECHO_ONLY) { 0.0 } else { 1.0 },
        }
    }
}

impl Effect for TapeEcho {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn transport(&mut self, t: &Transport) {
        if t.bpm.is_finite() && t.bpm > 0.0 {
            self.bpm = t.bpm;
            // (before any sound the tape is empty: the speed need not glide to the tempo)
            if self.fresh && self.sync != Sync::Free {
                self.tape.ln_speed = self.set().ln_speed;
            }
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.set();
        self.fresh = false;
        self.tape.run(frames, &s);
    }

    fn reset(&mut self) {
        self.tape.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.tape, &mut old.tape);
        self.fresh = false;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let t = &mut self.tape;
        let turns = (t.position / 0.5).rem_euclid(1.0) as f32;
        let mask = self.heads.mask();
        let heads = (0..3).map(|i| if mask[i] { (1 << i) as f32 } else { 0.0 }).sum::<f32>();
        let locked = if self.sync == Sync::Free { 0.0 } else { 1.0 };
        put_f32s(frame, &[t.peaks[0], t.peaks[1], turns, t.ln_speed.exp(), heads, locked]);
        t.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let heads = view.choice("heads", Heads::from_key)?;
    let sync = view.choice("sync", Sync::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x7a9e_0e0cu64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(TapeEcho::new(knobs, heads, sync, rate, seed))
    })
}
