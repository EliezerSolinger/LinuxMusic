//! Peak limiter: a look-ahead brickwall limiter for the last stage of a master or a broadcast chain. The output never
//! passes its ceiling, not even between two samples. Drive in, ceiling out, a release (manual, or AUTO: two time
//! constants that follow the programme), a character (clean, FET or diode bridge) and the stereo link.
//!
//! The unit (its rack face: "ALDERCOTT, Peak Limiter Model PL-9", a broadcast / mastering limiter of the late
//! nineties, a digital brickwall behind an analog-style input stage) is built, stage by stage, as follows
//! (docs/rack-sound.md). The wall is the ceiling itself: every level below is in walls (1.0 is the ceiling, now).
//! The ceiling can move with the sound in the box: a peak is read against the ceiling of its own moment, and what
//! leaves the delay is brought down by the ceiling's fall since then, so the output cannot pass the ceiling of
//! its moment either;
//! - the box's floor, a hiss at -106 dBFS (the input amplifier, before the gain: it rises with DRIVE; measured
//!   -106 dBFS, and -82 dBFS with DRIVE at 24 dB);
//! - a DC blocker (one pole, 2 Hz), so an offset does not eat the headroom;
//! - DRIVE (0 to 24 dB, gliding in 10 ms);
//! - the CHARACTER stage, at twice the rate with a linear-phase half-band pair (24 Kaiser taps a side, 24 samples of
//!   delay, a whole number: the latency stays exact; flat to -0.05 dB at 20 kHz, the alias of a 15 kHz tone through
//!   the diodes 58 dB under it). CLEAN has no stage: only the same delay, so the latency does not depend on the
//!   character. FET: a biased-tanh curve (`Colour::Tube`) that clips 2 ceilings high: even harmonics, the second
//!   first, that grow with the level (1 kHz at -30 dBFS: 0.085 % second; -12: 0.67 % second, 0.10 % third; -3:
//!   1.8 % second, 0.8 % third; gain -0.2 dB there). DIODE: a bridge to ground (`Colour::Diode`) that begins at 0.9
//!   of the ceiling and shaves the peaks the limiter would have taken: nothing under it (-6 dBFS: under 0.1 %),
//!   and over it odd harmonics only (+3 dBFS into a 0 dB ceiling: 12.8 % third, the second at 4e-7). It is a clip
//!   before the limiter, as a mastering engineer clips ahead of one: the limiter then works 3 dB less on a 1.6
//!   peak. The curves' levels are in ceilings, so they follow CEILING;
//! - the detector, on the signal that comes out of that stage: the true peak at 4 times the rate (the sample, and
//!   the three points between it and the next, from a 64-tap Kaiser sinc interpolator with beta 3: 32 samples
//!   of delay, taken out of the look-ahead). The reduction a peak asks for is `ln(peak / ceiling)` (nepers), for
//!   the peak over the ceiling; none under it. Against an ideal (spectral) 4x interpolation the output's true peak
//!   is within 0.03 dB of the ceiling on tones (1 to 15 kHz, -0.03 to +0.006 dB) and +0.001 dB on noise limited to
//!   20 kHz; white noise to Nyquist (which no converter delivers) reads up to 0.4 dB over, the limit of a 64-tap
//!   kernel at the very top of the band;
//! - LINK (0 to 100 %): each side's reduction is `own + LINK (larger of the two - own)`: never less than its own, so
//!   the wall holds on each side;
//! - HOLD: the largest reduction asked in the last 16 ms (a sliding maximum): the gain does not let go between the
//!   peaks of a low tone, so a fast release does not turn it into distortion. 40 Hz with 6 dB of limiting and the
//!   quickest release (20 ms): 0.0003 % THD+N (the same unit with no hold: 4.9 %); 30 Hz, whose half period is 16.7 ms,
//!   0.010 %;
//! - the release, in the same logarithmic domain (a falling exponential of the dB, never under what is asked):
//!   manual, one time constant (RELEASE, 20 ms to 2 s; the gain is 63 % of the way back after the hold plus
//!   the time: 67 ms for 50, 226 ms for 200, 859 ms for 800); AUTO, two: a fast follower that lets go in 45 ms
//!   and a slow one that fills at 400 ms with half of what is asked and lets go in 1.2 s. A single peak is let go of
//!   in tens of milliseconds (a short burst of 5.7 dB: 1.9 dB left 60 ms after it, 0.14 dB at 200 ms), a long stretch
//!   of limiting is let go of slowly (3 s of it: 2.7, 2.5, 1.3 and 0.4 dB left at 60, 200, 1000 and 2500 ms): this
//!   is a choice of this program;
//! - the attack: the reduction is spread with a box of the look-ahead less the detector's delay (41 samples at
//!   48 kHz), so the gain reaches the peak's value on the very sample of the peak, by a ramp that began before it
//!   (18 dB of reduction: 0.48 dB a sample, no step, no click);
//! - the audio goes through a delay of the look-ahead, 1.5 ms (72 samples at 48 kHz, a whole number of samples, at
//!   least 32), then the gain by the peak's own ceiling. The latency is the look-ahead and the stage's delay: 96
//!   samples at 48 kHz, in every character (the clean one is a pure delay: the same click comes out 96 samples
//!   later);
//! - a last guard at the ceiling for the rounding of the arithmetic, which never acts in the normal run.
//!
//! Why the wall holds: the box's gain on a sample is the mean of reductions that are each the largest asked over a
//! window that contains that sample's own peak, so it is never less than the reduction that peak asks for.
//! Measured: the sample peak never passed the ceiling, for eight kinds of input (noise, tones near Nyquist and at
//! 40 Hz, square waves, clicks, steps, a sweep, DC and a tone at 23 kHz), six settings from drive 24 dB and ceiling
//! -20 dB to drive 0, three characters, one channel and two.
//!
//! Under the ceiling the clean unit is a wire: 0.00 dB of gain, the residue under -100 dBFS.
//! On a mono channel the unit is one channel (the two sides alike, the output their mean).
//!
//! State, version 1: `drive` (0 to 24 dB, 0), `ceiling` (-20 to 0 dBFS, -1), `release` (20 to 2000 ms, 200), `auto`
//! (switch, on), `link` (0 to 100 %, 100); field `character` (`clean`, `fet`, `diode`; `clean`). The window's live
//! frame, four little-endian `f32`: the gain reduction of each side in dB (positive, the largest since the last
//! frame), then the output's peak of each side (linear, since the last frame). A change of character rebuilds the
//! unit; it takes over the sound of the old one when they have the same latency.

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, db};
use lm_dsp::math::{TanhTable, dot8 as dot};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "peaklimiter";
const KEYS: [&str; 5] = ["drive", "ceiling", "release", "auto", "link"];

/// What the character selector chooses
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    Clean,
    Fet,
    Diode,
}

impl Character {
    pub const ALL: [Character; 3] = [Character::Clean, Character::Fet, Character::Diode];

    pub fn key(self) -> &'static str {
        match self {
            Character::Clean => "clean",
            Character::Fet => "fet",
            Character::Diode => "diode",
        }
    }

    pub fn from_key(key: &str) -> Option<Character> {
        Character::ALL.into_iter().find(|c| c.key() == key)
    }

    /// The curve and the level (in walls) where it clips
    fn curve(self) -> Option<(Colour, f32)> {
        match self {
            Character::Clean => None,
            Character::Fet => Some((Colour::Tube, 2.0)),
            Character::Diode => Some((Colour::Diode, 1.0)),
        }
    }
}

const CHARACTER_KEYS: [&str; 3] = ["clean", "fet", "diode"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.peaklimiter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:peaklimiter", 1)
            .param(ParamSpec::new("drive", 0.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new("ceiling", -20.0, 0.0, -1.0).unit("dB"))
            .param(ParamSpec::new("release", 20.0, 2000.0, 200.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("auto", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("link", 0.0, 100.0, 100.0).unit("%"))
            .field(FieldSpec::choice("character", &CHARACTER_KEYS, Character::Clean.key())),
    ]
}

/// The look-ahead, ms, and its least, in samples
const LOOK_MS: f32 = 1.5;
const LOOK_MIN: usize = 32;
/// The hold, ms
const HOLD_MS: f32 = 16.0;
/// How fast DRIVE and the ceiling glide, ms
const GLIDE_MS: f32 = 10.0;
/// AUTO: the fast follower's release, the slow one's attack and release (ms), and the share of the reduction the
/// slow one takes
const AUTO_FAST_MS: f32 = 45.0;
const AUTO_SLOW_ATTACK_MS: f32 = 400.0;
const AUTO_SLOW_MS: f32 = 1200.0;
const AUTO_SHARE: f32 = 0.5;
const HISS: f32 = -106.0;
const BLOCK_HZ: f32 = 2.0;
/// The detector's interpolator: taps (a whole number of samples of delay is half of it) and the Kaiser beta
const TAPS: usize = 64;
const DETECTOR_DELAY: usize = TAPS / 2;
const KAISER_BETA: f64 = 3.0;
/// The stage's half-band: odd taps on a side, Kaiser beta; its delay is twice this, in samples
const HB_M: usize = 12;
const HB_BETA: f64 = 7.0;
/// The reduction of a nepers to decibels
const NEPER_DB: f32 = 8.685_89;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0f64, 1.0f64, x * x / 4.0);
    for k in 1..60 {
        term *= q / (f64::from(k) * f64::from(k));
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
    }
    sum
}

fn kaiser(t: f64, half_width: f64, beta: f64) -> f64 {
    let r = t / half_width;
    if r.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - r * r).sqrt()) / bessel_i0(beta) }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) }
}

/// The detector's three interpolating kernels (the points a quarter, a half and three quarters of the way to the next
/// sample), each indexed by the age of the sample it multiplies (0 is the newest of the window of `TAPS`)
fn detector_kernels() -> [[f32; TAPS]; 3] {
    let mut kernels = [[0.0f32; TAPS]; 3];
    for (phase, kernel) in kernels.iter_mut().enumerate() {
        let f = (phase + 1) as f64 / 4.0;
        // the window covers samples n-(TAPS/2-1) ..= n+TAPS/2; the sample n+j is `TAPS - 1 - (j + TAPS/2 - 1)` old
        let half = DETECTOR_DELAY as i32;
        let taps: Vec<f64> = (1 - half..=half)
            .map(|j| {
                let t = f64::from(j) - f;
                sinc(t) * kaiser(t, half as f64, KAISER_BETA)
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        for (idx, tap) in taps.iter().enumerate() {
            kernel[TAPS - 1 - idx] = (tap / sum) as f32;
        }
    }
    kernels
}

/// The half-band pair's taps: the odd-phase taps of the up filter (twice the half-band), indexed as `x[n - j]`; the
/// down filter's are half of them
fn halfband_taps() -> [f32; 2 * HB_M] {
    let m2 = (2 * HB_M) as f64;
    let mut c = [0.0f64; 2 * HB_M];
    for (j, v) in c.iter_mut().enumerate() {
        let s = (2 * j + 1) as f64 - m2;
        *v = 2.0 * sinc(s / 2.0) * 0.5 * kaiser(s, m2, HB_BETA);
    }
    let sum: f64 = c.iter().sum();
    let mut out = [0.0f32; 2 * HB_M];
    for (o, v) in out.iter_mut().zip(c) {
        *o = (v / sum) as f32;
    }
    out
}

/// The character stage's oversampling, one side: up, the curve on both points, down; a delay of `2 * HB_M` samples
#[derive(Clone)]
struct Halfband {
    x: [f32; 4 * HB_M],
    xp: usize,
    even: [f32; 2 * HB_M],
    odd: [f32; 4 * HB_M],
    op: usize,
}

impl Halfband {
    fn new() -> Self {
        Self { x: [0.0; 4 * HB_M], xp: 0, even: [0.0; 2 * HB_M], odd: [0.0; 4 * HB_M], op: 0 }
    }

    fn clear(&mut self) {
        *self = Self::new();
    }

    /// `taps` are given reversed (oldest first) and `half_taps` the same halved; the histories `x` and `odd` are kept
    /// twice over (each sample at `p` and at `p + 2 * HB_M`), so that the last `2 * HB_M` are always one slice
    #[inline]
    fn run(&mut self, input: f32, taps: &[f32; 2 * HB_M], half_taps: &[f32; 2 * HB_M], curve: impl Fn(f32) -> f32) -> f32 {
        const N: usize = 2 * HB_M;
        self.xp = (self.xp + 1) % N;
        self.x[self.xp] = input;
        self.x[self.xp + N] = input;
        let odd = dot(taps, &self.x[self.xp + 1..self.xp + 1 + N]);
        let even = self.x[self.xp + N - HB_M];
        // the curve on both points; the even ones are kept for the centre tap of the down filter
        self.even[self.xp] = curve(even);
        let odd = curve(odd);
        let mut out = 0.5 * self.even[(self.xp + N - HB_M) % N];
        // the odd points before this one, the newest first
        out += dot(half_taps, &self.odd[self.op + 1..self.op + 1 + N]);
        self.op = (self.op + 1) % N;
        self.odd[self.op] = odd;
        self.odd[self.op + N] = odd;
        out
    }
}

/// A sliding maximum over the last `window` values
#[derive(Clone)]
struct MaxWindow {
    index: Vec<u64>,
    value: Vec<f32>,
    head: usize,
    len: usize,
    t: u64,
    window: u64,
}

impl MaxWindow {
    fn new(window: usize) -> Self {
        Self { index: vec![0; window + 2], value: vec![0.0; window + 2], head: 0, len: 0, t: 0, window: window as u64 }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
        self.t = 0;
    }

    #[inline]
    fn push(&mut self, v: f32) -> f32 {
        let cap = self.index.len();
        while self.len > 0 && self.value[(self.head + self.len - 1) % cap] <= v {
            self.len -= 1;
        }
        let back = (self.head + self.len) % cap;
        self.index[back] = self.t;
        self.value[back] = v;
        self.len += 1;
        while self.index[self.head] + self.window <= self.t {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.t += 1;
        self.value[self.head]
    }
}

/// One side of the limiter
#[derive(Clone)]
struct Side {
    // input
    dc_x: f32,
    dc_y: f32,
    stage: Halfband,
    /// CLEAN's stand-in for the stage: the same delay, and nothing else
    pad: [f32; 2 * HB_M],
    pp: usize,
    // detector
    history: [f32; 2 * TAPS],
    hp: usize,
    // the audio, delayed
    delay: Vec<f32>,
    dp: usize,
    // the reduction: sliding maximum, the two followers, the box
    hold: MaxWindow,
    fast: f32,
    slow: f32,
    window: Vec<f32>,
    wp: usize,
    sum: f64,
    // the meters since the last frame
    gr: f32,
    peak: f32,
}

impl Side {
    fn new(look: usize, boxed: usize, hold: usize) -> Self {
        Self {
            dc_x: 0.0,
            dc_y: 0.0,
            stage: Halfband::new(),
            pad: [0.0; 2 * HB_M],
            pp: 0,
            history: [0.0; 2 * TAPS],
            hp: 0,
            delay: vec![0.0; look],
            dp: 0,
            hold: MaxWindow::new(hold),
            fast: 0.0,
            slow: 0.0,
            window: vec![0.0; boxed],
            wp: 0,
            sum: 0.0,
            gr: 0.0,
            peak: 0.0,
        }
    }

    fn clear(&mut self) {
        self.dc_x = 0.0;
        self.dc_y = 0.0;
        self.stage.clear();
        self.pad = [0.0; 2 * HB_M];
        self.history = [0.0; 2 * TAPS];
        self.delay.fill(0.0);
        self.hold.clear();
        self.fast = 0.0;
        self.slow = 0.0;
        self.window.fill(0.0);
        self.sum = 0.0;
        self.gr = 0.0;
        self.peak = 0.0;
    }
}

/// The settings worked out for a piece
struct Set {
    drive: f32,
    ceiling: f32,
    link: f32,
    auto: bool,
    release: f32,
    glide: f32,
    fast: f32,
    slow: f32,
    slow_attack: f32,
}

struct PeakLimiter {
    knobs: Knobs<5>,
    character: Character,
    rate: f32,
    kernels: [[f32; TAPS]; 3],
    /// The half-band's taps, reversed
    taps: [f32; 2 * HB_M],
    sides: [Side; 2],
    drive: f32,
    ceiling: f32,
    /// The ceiling at each of the last `look - DETECTOR_DELAY` samples: the one a peak was read against
    seen: Vec<f32>,
    sp: usize,
    hiss: Hiss,
}

/// The look-ahead, in samples (the audio's delay before the gain)
pub fn look_ahead(rate: f32) -> usize {
    ((LOOK_MS * 0.001 * rate).round() as usize).max(LOOK_MIN)
}

/// What the unit delays the signal by, samples: the look-ahead and the stage's delay (CLEAN has the same delay, so
/// a change of character does not change the latency)
pub fn latency_of(rate: f32) -> u32 {
    (look_ahead(rate) + 2 * HB_M) as u32
}

impl PeakLimiter {
    fn new(knobs: Knobs<5>, character: Character, rate: f32, seed: u64) -> Self {
        let look = look_ahead(rate);
        // (the window of the box is `look - DETECTOR_DELAY + 1`, the audio's delay is the whole look-ahead)
        let boxed = look - DETECTOR_DELAY + 1;
        let hold = ((HOLD_MS * 0.001 * rate).round() as usize).max(boxed);
        let sides = [Side::new(look, boxed, hold), Side::new(look, boxed, hold)];
        let drive = db(knobs.get(0).clamp(0.0, 24.0));
        let ceiling = db(knobs.get(1).clamp(-20.0, 0.0));
        Self {
            knobs,
            character,
            rate,
            kernels: detector_kernels().map(|mut k| {
                k.reverse();
                k
            }),
            taps: {
                let mut t = halfband_taps();
                t.reverse();
                t
            },
            sides,
            drive,
            ceiling,
            seen: vec![ceiling; look - DETECTOR_DELAY],
            sp: 0,
            hiss: Hiss::new(seed),
        }
    }

    fn settings(&self) -> Set {
        let k = &self.knobs;
        let coefficient = |ms: f32| (-1.0 / (ms * 0.001 * self.rate)).exp();
        Set {
            drive: db(k.get(0).clamp(0.0, 24.0)),
            ceiling: db(k.get(1).clamp(-20.0, 0.0)),
            link: k.get(4).clamp(0.0, 100.0) / 100.0,
            auto: k.on(3),
            release: coefficient(k.get(2).clamp(20.0, 2000.0)),
            glide: 1.0 - coefficient(GLIDE_MS),
            fast: coefficient(AUTO_FAST_MS),
            slow: coefficient(AUTO_SLOW_MS),
            slow_attack: 1.0 - coefficient(AUTO_SLOW_ATTACK_MS),
        }
    }
}

/// The true peak around the sample `DETECTOR_DELAY` old, read at 4 times the rate; `kernels` are the detector's, each
/// reversed (oldest first), against the history written twice over (at `hp` and at `hp + TAPS`)
#[inline]
fn true_peak(side: &Side, kernels: &[[f32; TAPS]; 3]) -> f32 {
    let window = &side.history[side.hp + 1..side.hp + 1 + TAPS];
    let mut peak = window[TAPS - 1 - DETECTOR_DELAY].abs();
    for kernel in kernels {
        peak = peak.max(dot(kernel, window).abs());
    }
    peak
}

impl Effect for PeakLimiter {
    /// The look-ahead (1.5 ms, at least 16 samples) and the stage's delay
    fn latency(&self) -> u32 {
        latency_of(self.rate)
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let set = self.settings();
        self.hiss.add(frames, HISS);
        let block = 1.0 - (-std::f32::consts::TAU * BLOCK_HZ / self.rate).exp();
        let curve = self.character.curve();
        let kernels = self.kernels;
        let taps = self.taps;
        let half_taps = taps.map(|c| 0.5 * c);
        let tab = TanhTable::get();
        let boxed = self.sides[0].window.len();
        for frame in frames.iter_mut() {
            self.drive += (set.drive - self.drive) * set.glide;
            self.ceiling += (set.ceiling - self.ceiling) * set.glide;
            // the ceiling the peaks now leaving the delay were read against
            let read_against = self.seen[self.sp];
            self.seen[self.sp] = self.ceiling;
            self.sp = (self.sp + 1) % self.seen.len();
            let follow = (self.ceiling / read_against).min(1.0);
            let mut audio = [0.0f32; 2];
            let mut ask = [0.0f32; 2];
            for ch in 0..2 {
                let side = &mut self.sides[ch];
                let x = if frame[ch].is_finite() { frame[ch].clamp(-64.0, 64.0) } else { 0.0 };
                // the DC blocker
                let blocked = x - side.dc_x + (1.0 - block) * side.dc_y;
                side.dc_x = x;
                side.dc_y = if blocked.abs() < 1e-20 { 0.0 } else { blocked };
                let mut u = side.dc_y * self.drive;
                if let Some((colour, level)) = curve {
                    let clip = level * self.ceiling;
                    u = side.stage.run(u, &taps, &half_taps, |v| colour.shape_fast(tab, v / clip) * clip);
                } else {
                    std::mem::swap(&mut u, &mut side.pad[side.pp]);
                    side.pp = (side.pp + 1) % side.pad.len();
                }
                // the delayed audio, and the detector
                audio[ch] = side.delay[side.dp];
                side.delay[side.dp] = u;
                side.dp = (side.dp + 1) % side.delay.len();
                side.hp = (side.hp + 1) % TAPS;
                side.history[side.hp] = u;
                side.history[side.hp + TAPS] = u;
                let peak = true_peak(side, &kernels) * (1.0 + 1e-6) / self.ceiling;
                ask[ch] = if peak > 1.0 { peak.ln() } else { 0.0 };
            }
            let larger = ask[0].max(ask[1]);
            for ch in 0..2 {
                let side = &mut self.sides[ch];
                let want = ask[ch] + set.link * (larger - ask[ch]);
                let held = side.hold.push(want);
                // the release
                side.fast = held.max(side.fast * if set.auto { set.fast } else { set.release });
                if side.fast < 1e-12 {
                    side.fast = 0.0;
                }
                let reduction = if set.auto {
                    let share = AUTO_SHARE * held;
                    side.slow = if share > side.slow {
                        side.slow + (share - side.slow) * set.slow_attack
                    } else {
                        side.slow * set.slow
                    };
                    if side.slow < 1e-12 {
                        side.slow = 0.0;
                    }
                    side.fast.max(side.slow)
                } else {
                    side.fast
                };
                // the attack: the box
                let old = side.window[side.wp];
                side.window[side.wp] = reduction;
                side.wp = (side.wp + 1) % boxed;
                side.sum += f64::from(reduction) - f64::from(old);
                let mean = (side.sum / boxed as f64).max(0.0) as f32;
                let out = (audio[ch] * (-mean).exp() * follow).clamp(-self.ceiling, self.ceiling);
                frame[ch] = out;
                side.gr = side.gr.max(mean * NEPER_DB);
                side.peak = side.peak.max(out.abs());
            }
        }
    }

    fn reset(&mut self) {
        self.sides.iter_mut().for_each(Side::clear);
        self.drive = db(self.knobs.get(0).clamp(0.0, 24.0));
        self.ceiling = db(self.knobs.get(1).clamp(-20.0, 0.0));
        self.seen.fill(self.ceiling);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.sides, &mut old.sides);
        if old.character != self.character {
            // (the stage's memory and CLEAN's delay are not each other's)
            self.sides.iter_mut().for_each(|s| {
                s.stage.clear();
                s.pad = [0.0; 2 * HB_M];
            });
        }
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.seen, &mut old.seen);
        self.sp = old.sp;
        self.drive = old.drive;
        self.ceiling = old.ceiling;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let [a, b] = &mut self.sides;
        put_f32s(frame, &[a.gr, b.gr, a.peak, b.peak]);
        for s in [a, b] {
            s.gr = 0.0;
            s.peak = 0.0;
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let character = StateView::new(state).choice("character", Character::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x9ea4_11b7u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(PeakLimiter::new(knobs, character, rate, seed))
    })
}
