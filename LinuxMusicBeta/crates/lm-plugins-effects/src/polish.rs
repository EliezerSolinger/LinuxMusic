//! Polish: a one-knob "make it sound better" processor. One big AMOUNT knob and a six-position CHARACTER selector;
//! the unit gives a sound weight, punch or sheen in one move, and is louder for it, by design, up to a ceiling.
//!
//! The unit (its rack face: "NORTHGATE ACOUSTICS, Tonal Enhancer Model Q-1", an early-2000s loudness / enhancer box,
//! digital, 24-bit, "finish a mix with one knob") is, stage by stage (docs/rack-sound.md):
//! - the signal splits in four bands at 110 Hz, 1 kHz and 6 kHz (a tree of Linkwitz-Riley 24 dB/octave sections,
//!   the bands in step: the other branches pass through the same all-pass sections, so the four add back to a
//!   flat all-pass);
//! - each band has its own gain cell, a stereo-linked feed-forward compressor in the log domain (peak of the louder
//!   side, 6 dB soft knee, attack and release in dB), whose threshold, attack and release belong to the CHARACTER;
//!   its ratio and its make-up grow with AMOUNT (ratio 1 and 0 dB at 0 %), and a static tilt (a gain per band);
//! - the band's width (mid/side: the side signal times a gain, per band: the bass can be narrowed while the top is
//!   opened);
//! - the harmonic stage, per band, at twice the rate (a linear-phase half-band pair, 24 samples of delay, a whole
//!   number): a biased tanh, unity slope at the origin, so a small signal is not touched. The bias makes the
//!   even harmonics (warm), the drive the amount of them; a 3 Hz blocker takes the offset the bias makes. Mixed
//!   with the band's own signal (also 24 samples late) by a per-band share;
//! - the four bands add; the wet signal is mixed with the dry one (also delayed) by a share that goes from 0 to 1
//!   over the first 8 % of AMOUNT, so that at 0 % the unit is the all-pass tree alone (the same phase as the processed
//!   path), and above 8 % it is the processed
//!   signal (the crossover's all-pass phase is part of it);
//! - the level match: the unit is LEVEL-COMPENSATED, so the ear judges the colour and not the volume. The K-weighted
//!   power (the BS.1770 weighting's two stages: a 38 Hz high-pass and a +4 dB high shelf at 1.7 kHz; a 0.4 s window; both sides) of the input and of the unit's output (after the limiter,
//!   before TRIM) are compared, and a gain before the limiter integrates the difference, slowly (1 s time constant,
//!   in decibels: it cannot pump), to keep the output at the input's loudness plus a LIFT of 1 dB at the full
//!   AMOUNT (0 dB at 0 %, `1 dB * t`): "a touch fuller". The gain is limited to +-12 dB, is held while the input is
//!   silent (under -90 dB re full scale in power) and is scaled by the dry/wet share, so at 0 % it is exactly 0 dB;
//! - the true-peak look-ahead limiter, as `peak_limiter.rs` builds it (4x true-peak detector from a 64-tap Kaiser
//!   interpolator, look-ahead of 1.5 ms, the reduction held for the largest ask of 16 ms, a release, spread by a box
//!   so the gain reaches the peak on its own sample), ceiling -1 dBTP, always (the wall is 0.4 dB under it, a guard for the interpolator's error on white noise): nothing passes it, whatever the
//!   AMOUNT, the CHARACTER and the input, and TRIM only lowers it;
//! - the A/B switch (COMPARE): the band split summed at unity gains (the same all-pass tree the processed path runs
//!   through, so the switch differs only by the processing, not by phase), delayed the same as the processed one (a
//!   whole number of samples, so the switch is a level-and-colour comparison without a click), gliding over 10 ms.
//!
//! Latency: the reported latency (96 samples at 48 kHz: the look-ahead and the half-band) is the delay of the signal's
//! high-frequency content and of the all-pass tree's centre. The four bands recombine to a flat all-pass, not to a
//! linear-phase filter: the LR4 sections' group delay grows toward the bass (about 97 samples at 3 kHz, 121 at 1 kHz,
//! 300 at 200 Hz, 330 at 55 Hz, measured). The phase is the design (a minimum-phase split); COMPARE shares it.
//!
//! Every internal setting (gains, thresholds' slopes, make-ups, times, drives, biases, widths, the level match's lift, the dry/wet
//! share) glides over 40 ms toward the value that the character and AMOUNT ask for, so a moved knob or a changed
//! CHARACTER (which rebuilds the unit, taking the old one's sound, with the settings it had) does not click.
//! AMOUNT's law: `t = (AMOUNT / 100) ^ 1.2` morphs everything between transparent (0) and the full voicing (1);
//! 25, 50, 75 % are t of 0.19, 0.43, 0.71.
//!
//! The characters (full voicings; the band order is bass, low-mid, high-mid, air):
//! - `punch`: the compressors let the attack through (slow attacks, quick releases) and the body is eased; a
//!   push of the low-mids' weight and of the presence (all of it at the input's loudness, +1 dB at most); transformer-like odd harmonics on the low-mid;
//! - `warm`: the lows and the low-mids up, the air a little down, an even-harmonic stage on the lows, soft ratios;
//! - `bright`: presence and air up, an exciter-like harmonic stage on the high-mid and the air, light compression;
//! - `glue`: all bands the same 2:1, slow attack, slow release, a little tape-like odd harmonic: the mix holds together;
//! - `loud`: ratios of 4:1 and 5:1, quick: the most the unit changes the dynamics (the most gain reduction under the level match), never the level;
//! - `wide`: the sides opened from the low-mids up (the bass narrowed), the air up, gentle compression.
//!
//! LOW LATENCY (`lowLatency`, off by default; off is the sound above, bit for bit): the limiter's detector has 32 taps
//! (16 samples of delay, not 32), the harmonic stage's half-bands 16 taps a side (16 samples of delay, not 24: four
//! bands a side, so less than half the work there) and the look-ahead is 1 ms, so the latency is 64 samples (1.33 ms)
//! instead of 96 (2 ms). What is lost is the true-peak detector's accuracy at the top of the band and the half-bands'
//! flatness and alias rejection in the harmonic stage (numbers in docs/analogicos.md); the all-pass tree is the same,
//! so its low-frequency group delay (the crossover's phase) is not shortened.
//!
//! The measured figures are in `tests/polish.rs`'s comments.
//!
//! State, version 1: `amount` (0 to 100 %, 35), `trim` (-12 to 0 dB, 0), `compare` (switch, off); field `character`
//! (`punch`, `warm`, `bright`, `glue`, `loud`, `wide`; `punch`). The window's live frame, eight little-endian `f32`:
//! the four bands' reduction in dB (positive, the largest since the last frame), the limiter's reduction in dB, the
//! output's peak of each side (linear), and a zero.

use lm_base::Result;
use lm_dsp::math::TanhTable;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::low_latency;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "polish";
const KEYS: [&str; 3] = ["amount", "trim", "compare"];

/// What the selector's positions are
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    Punch,
    Warm,
    Bright,
    Glue,
    Loud,
    Wide,
}

const CHARACTER_KEYS: [&str; 6] = ["punch", "warm", "bright", "glue", "loud", "wide"];

impl Character {
    pub const ALL: [Character; 6] =
        [Character::Punch, Character::Warm, Character::Bright, Character::Glue, Character::Loud, Character::Wide];

    pub fn key(self) -> &'static str {
        CHARACTER_KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Character> {
        Character::ALL.into_iter().find(|c| c.key() == key)
    }

    /// The full voicing
    fn voicing(self) -> Voicing {
        // bands: bass, low-mid, high-mid, air
        match self {
            Character::Punch => Voicing {
                eq: [1.5, -1.0, 2.0, 1.0],
                thr: [-24.0, -24.0, -22.0, -26.0],
                ratio: [3.0, 2.5, 3.0, 2.0],
                makeup: [2.0, 1.5, 2.0, 1.0],
                attack: [30.0, 20.0, 15.0, 8.0],
                release: [120.0, 100.0, 80.0, 60.0],
                sat: [0.0, 0.35, 0.3, 0.0],
                drive: [6.0, 8.0, 8.0, 6.0],
                bias: [0.0; 4],
                side: [1.0; 4],
            },
            Character::Warm => Voicing {
                eq: [2.0, 2.0, -0.5, -3.0],
                thr: [-26.0, -26.0, -26.0, -30.0],
                ratio: [1.8, 1.8, 1.6, 1.4],
                makeup: [1.0, 1.0, 0.5, 0.0],
                attack: [40.0, 30.0, 20.0, 10.0],
                release: [200.0, 160.0, 120.0, 100.0],
                sat: [0.45, 0.45, 0.25, 0.0],
                drive: [9.0, 9.0, 6.0, 0.0],
                bias: [0.3, 0.3, 0.2, 0.0],
                side: [1.0; 4],
            },
            Character::Bright => Voicing {
                eq: [-1.0, -0.5, 2.5, 4.0],
                thr: [-26.0, -26.0, -26.0, -28.0],
                ratio: [1.5, 1.5, 2.0, 2.0],
                makeup: [0.0, 0.0, 1.0, 1.0],
                attack: [30.0, 20.0, 10.0, 5.0],
                release: [150.0, 120.0, 80.0, 60.0],
                sat: [0.0, 0.0, 0.5, 0.6],
                drive: [0.0, 0.0, 9.0, 12.0],
                bias: [0.0, 0.0, 0.1, 0.1],
                side: [1.0; 4],
            },
            Character::Glue => Voicing {
                eq: [0.5, 0.0, 0.0, 0.5],
                thr: [-24.0, -24.0, -24.0, -26.0],
                ratio: [2.0, 2.0, 2.0, 2.0],
                makeup: [2.0, 2.0, 2.0, 2.0],
                attack: [12.0, 8.0, 6.0, 4.0],
                release: [300.0, 250.0, 200.0, 160.0],
                sat: [0.3, 0.3, 0.3, 0.2],
                drive: [4.0, 4.0, 4.0, 4.0],
                bias: [0.05; 4],
                side: [1.0; 4],
            },
            Character::Loud => Voicing {
                eq: [1.5, 0.0, 0.5, 1.0],
                thr: [-30.0, -30.0, -30.0, -32.0],
                ratio: [4.0, 4.0, 5.0, 4.0],
                makeup: [4.0, 4.0, 4.0, 3.0],
                attack: [3.0, 2.0, 1.5, 1.0],
                release: [80.0, 70.0, 60.0, 50.0],
                sat: [0.4, 0.4, 0.4, 0.3],
                drive: [6.0, 6.0, 6.0, 6.0],
                bias: [0.05; 4],
                side: [1.0; 4],
            },
            Character::Wide => Voicing {
                eq: [0.0, 0.0, 1.0, 2.0],
                thr: [-26.0, -26.0, -26.0, -28.0],
                ratio: [1.8, 1.8, 1.8, 1.6],
                makeup: [1.0, 1.0, 1.0, 1.0],
                attack: [30.0, 20.0, 15.0, 10.0],
                release: [150.0, 120.0, 100.0, 80.0],
                sat: [0.0, 0.0, 0.0, 0.0],
                drive: [0.0; 4],
                bias: [0.0; 4],
                side: [0.7, 1.4, 1.9, 2.1],
            },
        }
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.polish.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // (the low latency mode is another structure: the unit is built again and the old memory is not carried over)
    tests: TestHints { no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:polish", 2)
            .param(ParamSpec::new("amount", 0.0, 100.0, 35.0).unit("%"))
            .param(ParamSpec::new("trim", -12.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("compare", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("character", &CHARACTER_KEYS, Character::Punch.key()))
            .field(low_latency::field())
            .upgrade(1, low_latency::upgrade),
    ]
}

/// The splits between the four bands, Hz
const SPLITS: [f32; 3] = [110.0, 1000.0, 6000.0];
/// The ceiling, dBTP: nothing leaves the unit above it
pub const CEILING_DBTP: f32 = -1.0;
/// The limiter's wall, dB: a guard under the ceiling for what a 64-tap interpolator misses in white noise up to the
/// Nyquist rate (measured, hot drums with a white snare: 0.3 dB over its wall)
pub const WALL_DB: f32 = -1.4;
/// The lift over the input's loudness that the level match allows at the full AMOUNT, dB
const LIFT_DB: f32 = 1.0;
/// The level match: its time constant (s), the K-weighting's corners, the power window (s), the least input
/// power it works on (a silence holds it), and how far it may go (dB)
const MATCH_S: f32 = 1.0;
const K_HZ: f32 = 38.0;
const K_SHELF_HZ: f32 = 1680.0;
const K_SHELF_DB: f32 = 4.0;
const POWER_S: f32 = 0.4;
const MATCH_FLOOR: f32 = 1e-9;
const MATCH_MAX: f32 = 12.0;
const KNEE: f32 = 6.0;
/// How fast every internal setting glides, ms, and how fast COMPARE does
const GLIDE_MS: f32 = 40.0;
const COMPARE_MS: f32 = 10.0;
/// The dry/wet share reaches 1 at this AMOUNT (a fraction)
const WET_AT: f32 = 0.08;
/// The exponent of AMOUNT's law
const LAW: f32 = 1.2;
/// The level (linear) at which the harmonic stage's curve begins to bend, at 0 dB of drive: -12 dBFS
const CLIP: f32 = 0.25;
const DC_HZ: f32 = 3.0;

// The limiter (see peak_limiter.rs)
const LOOK_MS: f32 = 1.5;
const LOOK_MIN: usize = 32;
const HOLD_MS: f32 = 16.0;
const RELEASE_MS: f32 = 70.0;
const TAPS: usize = 64;
const KAISER_BETA: f64 = 3.0;
const HB_M: usize = 12;
/// The low latency mode's: the look-ahead (ms), the detector's taps and the half-band's odd taps on a side
const LOW_LOOK_MS: f32 = 1.0;
const LOW_TAPS: usize = 32;
const LOW_HB_M: usize = 8;

/// The sizes of one mode
#[derive(Clone, Copy)]
struct Dims {
    taps: usize,
    hb_m: usize,
    look_ms: f32,
}

impl Dims {
    const OFF: Dims = Dims { taps: TAPS, hb_m: HB_M, look_ms: LOOK_MS };
    const LOW: Dims = Dims { taps: LOW_TAPS, hb_m: LOW_HB_M, look_ms: LOW_LOOK_MS };

    fn of(low: bool) -> Dims {
        if low { Dims::LOW } else { Dims::OFF }
    }

    fn detector_delay(self) -> usize {
        self.taps / 2
    }

    fn look(self, rate: f32) -> usize {
        ((self.look_ms * 0.001 * rate).round() as usize).max(LOOK_MIN)
    }
}

/// A dot product of two slices (the length a multiple of 8) in the order of `lm_dsp::math::dot8`, so the sum is the same
#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    for (ca, cb) in a.chunks_exact(8).zip(b[..a.len()].chunks_exact(8)) {
        for l in 0..8 {
            acc[l] += ca[l] * cb[l];
        }
    }
    ((acc[0] + acc[4]) + (acc[1] + acc[5])) + ((acc[2] + acc[6]) + (acc[3] + acc[7]))
}
const HB_BETA: f64 = 7.0;
const NEPER_DB: f32 = 8.685_89;

/// The band split summed at unity gains (the all-pass tree that the processed path and COMPARE both run through), for
/// tests and for the reference: the same arithmetic as the unit's own
pub fn all_pass_tree(x: &[f32], rate: f32) -> Vec<f32> {
    let mut bands = Bands::new(rate);
    x.iter().map(|v| bands.run(*v).iter().sum()).collect()
}

/// The look-ahead, in samples
pub fn look_ahead(rate: f32) -> usize {
    Dims::OFF.look(rate)
}

/// What the unit delays the signal by, samples, at any setting (the half-band's delay and the look-ahead)
pub fn latency_of(rate: f32) -> u32 {
    latency_in(rate, false)
}

/// The same for either mode (`low`: LOW LATENCY)
pub fn latency_in(rate: f32, low: bool) -> u32 {
    let dims = Dims::of(low);
    (dims.look(rate) + 2 * dims.hb_m) as u32
}

// The settings, flat, so that they glide as one
const EQ: usize = 0;
const THR: usize = 4;
const SLOPE: usize = 8;
const MAKE: usize = 12;
const ATT: usize = 16;
const REL: usize = 20;
const SAT: usize = 24;
const DRIVE: usize = 28;
const BIAS: usize = 32;
const SIDE: usize = 36;
const LIFT: usize = 40;
const WET: usize = 41;
const N: usize = 42;

/// A voicing: what each band is given at the full AMOUNT
#[derive(Clone, Copy)]
struct Voicing {
    eq: [f32; 4],
    thr: [f32; 4],
    ratio: [f32; 4],
    makeup: [f32; 4],
    attack: [f32; 4],
    release: [f32; 4],
    sat: [f32; 4],
    drive: [f32; 4],
    bias: [f32; 4],
    side: [f32; 4],
}

/// The settings a character and an AMOUNT (0 to 1) ask for
fn target(v: &Voicing, amount: f32) -> [f32; N] {
    let t = amount.clamp(0.0, 1.0).powf(LAW);
    let mut s = [0.0f32; N];
    for b in 0..4 {
        s[EQ + b] = v.eq[b] * t;
        s[THR + b] = v.thr[b];
        s[SLOPE + b] = (1.0 - 1.0 / v.ratio[b]) * t;
        s[MAKE + b] = v.makeup[b] * t;
        s[ATT + b] = v.attack[b];
        s[REL + b] = v.release[b];
        s[SAT + b] = v.sat[b] * t;
        s[DRIVE + b] = v.drive[b];
        s[BIAS + b] = v.bias[b];
        s[SIDE + b] = 1.0 + (v.side[b] - 1.0) * t;
    }
    s[LIFT] = LIFT_DB * t;
    s[WET] = (amount / WET_AT).clamp(0.0, 1.0);
    s
}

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

/// The detector's three interpolating kernels (a quarter, a half and three quarters of the way to the next sample)
fn detector_kernels(taps_n: usize) -> [Vec<f32>; 3] {
    let mut kernels = [vec![0.0f32; taps_n], vec![0.0f32; taps_n], vec![0.0f32; taps_n]];
    for (phase, kernel) in kernels.iter_mut().enumerate() {
        let f = (phase + 1) as f64 / 4.0;
        let half = (taps_n / 2) as i32;
        let taps: Vec<f64> = (1 - half..=half)
            .map(|j| {
                let t = f64::from(j) - f;
                sinc(t) * kaiser(t, half as f64, KAISER_BETA)
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        for (idx, tap) in taps.iter().enumerate() {
            kernel[taps_n - 1 - idx] = (tap / sum) as f32;
        }
    }
    kernels
}

/// The half-band pair's taps (the odd-phase taps of the up filter)
fn halfband_taps(hb_m: usize) -> Vec<f32> {
    let m2 = (2 * hb_m) as f64;
    let mut c = vec![0.0f64; 2 * hb_m];
    for (j, v) in c.iter_mut().enumerate() {
        let s = (2 * j + 1) as f64 - m2;
        *v = 2.0 * sinc(s / 2.0) * 0.5 * kaiser(s, m2, HB_BETA);
    }
    let sum: f64 = c.iter().sum();
    let mut out = vec![0.0f32; 2 * hb_m];
    for (o, v) in out.iter_mut().zip(c) {
        *o = (v / sum) as f32;
    }
    out
}

/// The harmonic stage's oversampling, one signal: up, the curve on both points, down; `2 * HB_M` samples of delay.
/// The histories are kept twice over (each sample written at `p` and at `p + 2 * HB_M`), so that the last `2 * HB_M`
/// samples are always one slice, and the taps are given in reverse (oldest first)
#[derive(Clone)]
struct Halfband {
    /// the odd taps on a side
    hb_m: usize,
    x: Vec<f32>,
    xp: usize,
    even: Vec<f32>,
    odd: Vec<f32>,
    op: usize,
}

impl Halfband {
    fn new(hb_m: usize) -> Self {
        Self { hb_m, x: vec![0.0; 4 * hb_m], xp: 0, even: vec![0.0; 2 * hb_m], odd: vec![0.0; 4 * hb_m], op: 0 }
    }

    /// `taps` reversed, and the same halved (what the down-going sum uses)
    #[inline]
    fn run(&mut self, input: f32, taps: &[f32], half_taps: &[f32], curve: impl Fn(f32) -> f32) -> f32 {
        let hb_m = self.hb_m;
        let m = 2 * hb_m;
        self.xp = (self.xp + 1) % m;
        self.x[self.xp] = input;
        self.x[self.xp + m] = input;
        let odd = dot(taps, &self.x[self.xp + 1..self.xp + 1 + m]);
        let even = self.x[self.xp + m - hb_m];
        self.even[self.xp] = curve(even);
        let odd = curve(odd);
        let mut out = 0.5 * self.even[(self.xp + m - hb_m) % m];
        out += dot(half_taps, &self.odd[self.op + 1..self.op + 1 + m]);
        self.op = (self.op + 1) % m;
        self.odd[self.op] = odd;
        self.odd[self.op + m] = odd;
        out
    }
}

/// A two-pole section (Butterworth), double precision: the lows of a crossover at 110 Hz want it
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn tune(&mut self, hz: f32, rate: f32, high: bool) {
        let w = std::f64::consts::TAU * f64::from((hz / rate).clamp(1e-4, 0.45));
        let alpha = w.sin() / std::f64::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.b = if high {
            [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0]
        } else {
            [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0]
        };
        self.a = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    /// A high shelf (RBJ, Q of a Butterworth)
    fn shelf(&mut self, hz: f32, gain_db: f32, rate: f32) {
        let a = 10f64.powf(f64::from(gain_db) / 40.0);
        let w = std::f64::consts::TAU * f64::from(hz / rate);
        let (sn, cs) = (w.sin(), w.cos());
        let al = sn / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let r = 2.0 * a.sqrt() * al;
        let a0 = (a + 1.0) - (a - 1.0) * cs + r;
        self.b = [
            a * ((a + 1.0) + (a - 1.0) * cs + r) / a0,
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cs) / a0,
            a * ((a + 1.0) + (a - 1.0) * cs - r) / a0,
        ];
        self.a = [2.0 * ((a - 1.0) - (a + 1.0) * cs) / a0, ((a + 1.0) - (a - 1.0) * cs - r) / a0];
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        if self.z[0].abs() < 1e-30 {
            self.z[0] = 0.0;
        }
        if self.z[1].abs() < 1e-30 {
            self.z[1] = 0.0;
        }
        y
    }
}

/// A Linkwitz-Riley split: the low and the high of two sections each (24 dB/octave)
#[derive(Clone, Copy, Default)]
struct Lr4 {
    low: [Biquad; 2],
    high: [Biquad; 2],
}

impl Lr4 {
    fn new(hz: f32, rate: f32) -> Self {
        let mut s = Self::default();
        s.low.iter_mut().for_each(|b| b.tune(hz, rate, false));
        s.high.iter_mut().for_each(|b| b.tune(hz, rate, true));
        s
    }

    #[inline]
    fn split(&mut self, x: f64) -> (f64, f64) {
        let low = self.low[0].run(x);
        let high = self.high[0].run(x);
        (self.low[1].run(low), self.high[1].run(high))
    }

    /// Low plus high: the all-pass of the same corner
    #[inline]
    fn all_pass(&mut self, x: f64) -> f64 {
        let (l, h) = self.split(x);
        l + h
    }
}

/// One side's four bands, in step: split at the top, then the lower part again, and the upper branches through the
/// all-pass of every split below them
#[derive(Clone, Copy)]
struct Bands {
    top: Lr4,
    mid: Lr4,
    mid_ap: Lr4,
    low: Lr4,
    low_ap_mid: Lr4,
    low_ap_top: Lr4,
}

impl Bands {
    fn new(rate: f32) -> Self {
        let [f1, f2, f3] = SPLITS;
        Self {
            top: Lr4::new(f3, rate),
            mid: Lr4::new(f2, rate),
            mid_ap: Lr4::new(f2, rate),
            low: Lr4::new(f1, rate),
            low_ap_mid: Lr4::new(f1, rate),
            low_ap_top: Lr4::new(f1, rate),
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> [f32; 4] {
        let (lo3, hi3) = self.top.split(f64::from(x));
        let (lo2, mid2) = self.mid.split(lo3);
        let hi3 = self.mid_ap.all_pass(hi3);
        let (bass, low_mid) = self.low.split(lo2);
        let mid2 = self.low_ap_mid.all_pass(mid2);
        let hi3 = self.low_ap_top.all_pass(hi3);
        [bass as f32, low_mid as f32, mid2 as f32, hi3 as f32]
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
struct LimitSide {
    history: Vec<f32>,
    hp: usize,
    delay: Vec<f32>,
    dp: usize,
    hold: MaxWindow,
    fast: f32,
    window: Vec<f32>,
    wp: usize,
    sum: f64,
}

impl LimitSide {
    fn new(look: usize, boxed: usize, hold: usize, taps: usize) -> Self {
        Self {
            history: vec![0.0; 2 * taps],
            hp: 0,
            delay: vec![0.0; look],
            dp: 0,
            hold: MaxWindow::new(hold),
            fast: 0.0,
            window: vec![0.0; boxed],
            wp: 0,
            sum: 0.0,
        }
    }
}

/// One band of one side: its dry delay, half-band and offset blocker
#[derive(Clone)]
struct Voice {
    stage: Halfband,
    dry: Vec<f32>,
    dp: usize,
    dc_x: f32,
    dc_y: f32,
}

impl Voice {
    fn new(hb_m: usize) -> Self {
        Self { stage: Halfband::new(hb_m), dry: vec![0.0; 2 * hb_m], dp: 0, dc_x: 0.0, dc_y: 0.0 }
    }
}

/// All the sound the unit holds: what an adopting unit takes over
struct State {
    bands: [Bands; 2],
    voices: [[Voice; 4]; 2],
    /// each band's gain reduction, dB, and the envelope of the dry signal's delay
    reduction: [f32; 4],
    /// the band split summed at unity gains (the all-pass tree the COMPARE path shares), delayed the same way
    ap: [Vec<f32>; 2],
    dry_p: usize,
    limit: [LimitSide; 2],
    /// the ceiling that the peaks leaving the delay were read against needs none: it is fixed
    cur: [f32; N],
    /// the level match: the K-weighting of the input and of the output, their powers, the gain (dB)
    k_in: [Weighting; 2],
    k_out: [Weighting; 2],
    p_in: f32,
    p_out: f32,
    matched: f32,
    compare: f32,
    trim: f32,
    // the meters since the last frame
    band_gr: [f32; 4],
    limit_gr: f32,
    peak: [f32; 2],
}

struct Polish {
    knobs: Knobs<3>,
    character: Character,
    rate: f32,
    dims: Dims,
    kernels: [Vec<f32>; 3],
    /// The half-band's taps, reversed, and the same halved
    taps: Vec<f32>,
    half_taps: Vec<f32>,
    st: State,
}

impl Polish {
    fn new(knobs: Knobs<3>, character: Character, rate: f32, low: bool) -> Self {
        let dims = Dims::of(low);
        let look = dims.look(rate);
        let boxed = look - dims.detector_delay() + 1;
        let hold = ((HOLD_MS * 0.001 * rate).round() as usize).max(boxed);
        let cur = target(&character.voicing(), knobs.get(0) / 100.0);
        let full = look + 2 * dims.hb_m;
        Self {
            character,
            rate,
            dims,
            kernels: detector_kernels(dims.taps).map(|mut k| {
                k.reverse();
                k
            }),
            taps: {
                let mut t = halfband_taps(dims.hb_m);
                t.reverse();
                t
            },
            half_taps: {
                let mut t = halfband_taps(dims.hb_m);
                t.reverse();
                t.iter().map(|c| 0.5 * c).collect()
            },
            st: State {
                bands: [Bands::new(rate); 2],
                voices: [[(); 4].map(|()| Voice::new(dims.hb_m)), [(); 4].map(|()| Voice::new(dims.hb_m))],
                reduction: [0.0; 4],
                ap: [vec![0.0; full + 1], vec![0.0; full + 1]],
                dry_p: 0,
                limit: [LimitSide::new(look, boxed, hold, dims.taps), LimitSide::new(look, boxed, hold, dims.taps)],
                cur,
                k_in: [Weighting::new(rate); 2],
                k_out: [Weighting::new(rate); 2],
                p_in: 0.0,
                p_out: 0.0,
                matched: 0.0,
                compare: if knobs.on(2) { 1.0 } else { 0.0 },
                trim: lm_dsp::character::db(knobs.get(1).clamp(-12.0, 0.0)),
                band_gr: [0.0; 4],
                limit_gr: 0.0,
                peak: [0.0; 2],
            },
            knobs,
        }
    }
}

/// The loudness weighting: a high-pass and a high shelf
#[derive(Clone, Copy, Default)]
struct Weighting {
    high_pass: Biquad,
    shelf: Biquad,
}

impl Weighting {
    fn new(rate: f32) -> Self {
        let mut w = Self::default();
        w.high_pass.tune(K_HZ, rate, true);
        w.shelf.shelf(K_SHELF_HZ, K_SHELF_DB, rate);
        w
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.high_pass.run(f64::from(x));
        self.shelf.run(y) as f32
    }
}

/// The true peak around the sample `taps / 2` old, read at 4 times the rate; `kernels` are the detector's, each
/// reversed (oldest first), against the history written twice over (at `hp` and at `hp + taps`)
#[inline]
fn true_peak(side: &LimitSide, kernels: &[Vec<f32>; 3], taps: usize) -> f32 {
    let window = &side.history[side.hp + 1..side.hp + 1 + taps];
    let mut peak = window[taps - 1 - taps / 2].abs();
    for kernel in kernels {
        peak = peak.max(dot(kernel, window).abs());
    }
    peak
}

#[inline]
fn lin(db: f32) -> f32 {
    (db * 0.115_129_25).exp()
}

/// The reduction a level asks for: `slope` dB per dB over the threshold, with a soft knee
#[inline]
fn asked(over: f32, slope: f32) -> f32 {
    let down = if over <= -KNEE / 2.0 {
        0.0
    } else if over >= KNEE / 2.0 {
        over
    } else {
        (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
    };
    down * slope
}

impl Effect for Polish {
    fn latency(&self) -> u32 {
        (self.st.limit[0].delay.len() + 2 * self.dims.hb_m) as u32
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let rate = self.rate;
        let k = &self.knobs;
        let goal = target(&self.character.voicing(), k.get(0).clamp(0.0, 100.0) / 100.0);
        let trim_goal = lm_dsp::character::db(k.get(1).clamp(-12.0, 0.0));
        let compare_goal = if k.on(2) { 1.0 } else { 0.0 };
        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * rate)).exp();
        let compare_glide = 1.0 - (-1.0 / (COMPARE_MS * 0.001 * rate)).exp();
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms.max(0.05) * 0.001 * rate)).exp();
        let power = 1.0 - (-1.0 / (POWER_S * rate)).exp();
        let match_step = 1.0 / (MATCH_S * rate);
        let dc = 1.0 - std::f32::consts::TAU * DC_HZ / rate;
        let ceiling = lm_dsp::character::db(WALL_DB);
        let release = (-1.0 / (RELEASE_MS * 0.001 * rate)).exp();
        let (kernels, taps, half_taps) = (&self.kernels, &self.taps, &self.half_taps);
        let (detector_taps, hb_m) = (self.dims.taps, self.dims.hb_m);
        let tab = TanhTable::get();
        let st = &mut self.st;
        let full = st.ap[0].len();
        let look = st.limit[0].delay.len();
        let boxed = st.limit[0].window.len();
        // (the times and the curve's constants are worked out once for the piece, from the settings it starts with)
        let mut att = [0.0f32; 4];
        let mut rel = [0.0f32; 4];
        let mut norm = [(0.0f32, 0.0f32, 0.0f32); 4];
        for b in 0..4 {
            att[b] = coefficient(st.cur[ATT + b]);
            rel[b] = coefficient(st.cur[REL + b]);
            let bias = st.cur[BIAS + b];
            let tb = bias.tanh();
            norm[b] = (lin(st.cur[DRIVE + b]) / CLIP, tb, 1.0 / (lin(st.cur[DRIVE + b]) / CLIP * (1.0 - tb * tb)));
        }
        for frame in frames.iter_mut() {
            for (c, g) in st.cur.iter_mut().zip(&goal) {
                *c += (*g - *c) * glide;
            }
            st.trim += (trim_goal - st.trim) * glide;
            st.compare += (compare_goal - st.compare) * compare_glide;
            let x = [0, 1].map(|ch| if frame[ch].is_finite() { frame[ch].clamp(-64.0, 64.0) } else { 0.0 });
            // the all-pass tree's delay line: the share's dry is the tree read at the half-band's delay, COMPARE at the
            // full latency, so 0 %, COMPARE and the processed path share one phase
            let dry_at = |line: &[f32], p: usize, age: usize| line[(p + full - age) % full];
            let bands = [st.bands[0].run(x[0]), st.bands[1].run(x[1])];
            let k_in = [0, 1].map(|ch| st.k_in[ch].run(x[ch]));
            st.p_in += (0.5 * (k_in[0] * k_in[0] + k_in[1] * k_in[1]) - st.p_in) * power;
            // the gain cells, linked
            let mut gain = [1.0f32; 4];
            for b in 0..4 {
                let level = bands[0][b].abs().max(bands[1][b].abs()).max(1e-6);
                let over = 20.0 * level.log10() - st.cur[THR + b];
                let want = asked(over, st.cur[SLOPE + b]);
                let r = &mut st.reduction[b];
                *r += (want - *r) * if want > *r { att[b] } else { rel[b] };
                if r.abs() < 1e-9 {
                    *r = 0.0;
                }
                st.band_gr[b] = st.band_gr[b].max(*r);
                gain[b] = lin(st.cur[EQ + b] + st.cur[MAKE + b] - *r);
            }
            // width, the harmonic stage, and the sum
            let mut wet = [0.0f32; 2];
            for b in 0..4 {
                let l = bands[0][b] * gain[b];
                let r = bands[1][b] * gain[b];
                let (m, s) = (0.5 * (l + r), 0.5 * (l - r) * st.cur[SIDE + b]);
                let y = [m + s, m - s];
                let mix = st.cur[SAT + b];
                let (kk, tb, inv) = norm[b];
                let b0 = st.cur[BIAS + b];
                for ch in 0..2 {
                    let v = &mut st.voices[ch][b];
                    let z = v.stage.run(y[ch], taps, half_taps, |u| {
                        let w = u * kk;
                        (tab.tanh(w + b0) - tb) * inv
                    });
                    // (the blocker takes the offset the bias makes)
                    let blocked = z - v.dc_x + dc * v.dc_y;
                    v.dc_x = z;
                    v.dc_y = if blocked.abs() < 1e-20 { 0.0 } else { blocked };
                    let dry = std::mem::replace(&mut v.dry[v.dp], y[ch]);
                    v.dp = if v.dp + 1 == 2 * hb_m { 0 } else { v.dp + 1 };
                    wet[ch] += dry + mix * (v.dc_y - dry);
                }
            }
            // the dry signal in step, the share, the push
            let mut out = [0.0f32; 2];
            let mut ask = [0.0f32; 2];
            for ch in 0..2 {
                let p = st.dry_p;
                st.ap[ch][p] = bands[ch].iter().sum();
                let d_dry = dry_at(&st.ap[ch], p, 2 * hb_m);
                let share = st.cur[WET];
                let push = lin(st.matched * share);
                let u = (d_dry + share * (wet[ch] - d_dry)) * push;
                // the limiter: the audio delayed, the detector on the true peak
                let side = &mut st.limit[ch];
                let delayed = side.delay[side.dp];
                side.delay[side.dp] = u;
                side.dp = (side.dp + 1) % look;
                side.hp = (side.hp + 1) % detector_taps;
                side.history[side.hp] = u;
                side.history[side.hp + detector_taps] = u;
                let peak = true_peak(side, kernels, detector_taps) * (1.0 + 1e-6) / ceiling;
                out[ch] = delayed;
                ask[ch] = if peak > 1.0 { peak.ln() } else { 0.0 };
            }
            // (linked: the larger of the two)
            let larger = ask[0].max(ask[1]);
            let mut k_out = [0.0f32; 2];
            for ch in 0..2 {
                let side = &mut st.limit[ch];
                let held = side.hold.push(larger);
                side.fast = held.max(side.fast * release);
                if side.fast < 1e-12 {
                    side.fast = 0.0;
                }
                let old = side.window[side.wp];
                side.window[side.wp] = side.fast;
                side.wp = (side.wp + 1) % boxed;
                side.sum += f64::from(side.fast) - f64::from(old);
                let mean = (side.sum / boxed as f64).max(0.0) as f32;
                let leveled = (out[ch] * (-mean).exp()).clamp(-ceiling, ceiling);
                k_out[ch] = st.k_out[ch].run(leveled);
                let limited = leveled * st.trim;
                st.limit_gr = st.limit_gr.max(mean * NEPER_DB);
                // A/B: the all-pass tree's output, a whole latency late
                let compared = dry_at(&st.ap[ch], st.dry_p, full - 1);
                let y = limited + st.compare * (compared - limited);
                frame[ch] = y;
                st.peak[ch] = st.peak[ch].max(y.abs());
            }
            st.dry_p = (st.dry_p + 1) % full;
            // the level match: the output's loudness (K-weighted power) kept at the input's plus the lift
            st.p_out += (0.5 * (k_out[0] * k_out[0] + k_out[1] * k_out[1]) - st.p_out) * power;
            if st.p_in > MATCH_FLOOR {
                let err = 10.0 * (st.p_in / st.p_out.max(1e-12)).log10() + st.cur[LIFT];
                st.matched = (st.matched + err * match_step).clamp(-MATCH_MAX, MATCH_MAX);
            }
        }
    }

    fn reset(&mut self) {
        let (character, knobs, rate, low) = (self.character, self.knobs, self.rate, self.dims.taps == LOW_TAPS);
        *self = Polish::new(knobs, character, rate, low);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.dims.taps != self.dims.taps {
            return false;
        }
        std::mem::swap(&mut self.st, &mut old.st);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let st = &mut self.st;
        let v = [
            st.band_gr[0],
            st.band_gr[1],
            st.band_gr[2],
            st.band_gr[3],
            st.limit_gr,
            st.peak[0],
            st.peak[1],
            st.matched * st.cur[WET],
        ];
        put_f32s(frame, &v);
        st.band_gr = [0.0; 4];
        st.limit_gr = 0.0;
        st.peak = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let character = StateView::new(state).choice("character", Character::from_key)?;
    let low = low_latency::read(state)?;
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(Polish::new(knobs, character, rate, low)))
}
