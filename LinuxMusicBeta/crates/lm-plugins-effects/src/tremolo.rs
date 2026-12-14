//! Tremolo: the amplifier tremolo of the sixties put in a rack, with four kinds of it.
//!
//! The unit (its rack face: "GREYLOCK, Tube Tremolo Model T-60") is the vibrato channel of a sixties tube guitar
//! amplifier made a box of its own: a tube preamp, a low-frequency oscillator, the one stage the oscillator works
//! on, a push-pull output stage and its transformer. The four kinds are the four ways those amplifiers did it
//! (docs/rack-sound.md); the numbers are measured (tests/tremolo.rs), at 4 Hz, a sine, a 1 kHz tone at 0 VU:
//! - BIAS: the oscillator swings the bias of a push-pull tube pair. The gain follows the bias along a curve that
//!   bends (`g = (1 - depth m)^1.4`, `m` the wave from 0 to 1: the chop is sharper than a straight fade; the level
//!   swings 3.7, 9.5 and 69 dB at depth 25, 50 and 100 %), and as the pair is biased toward cutoff it gets a dead
//!   zone at the zero crossing (a crossover notch of `0.6 depth m` of the signal, 0.06 of full scale wide, taken
//!   out after the gain): the lower the gain the more of the signal sits in the notch, so the tubes change color
//!   as they are modulated, clean at the top of the wave (0.9 % distortion, 2nd to 7th harmonics) and gritty in
//!   the trough (4.5 %, depth 70, 0.5 Hz);
//! - OPTICAL: the oscillator drives a lamp and the lamp a photocell, the lower leg of a divider whose attenuation
//!   is a straight line in dB (`g = 10^(-18 depth m / 20)`: it never closes, 18 dB down at the most). The lamp
//!   lags (4 ms up, 9 ms down) and the cell lags more (2 ms to turn on, 22 ms to let go, plus a slow memory tail
//!   of 10 %, 80 ms up and 0.5 s down), so the wave is lopsided: the cell darkens the sound sooner than it lets
//!   it back (driven by a square wave at 4 Hz it closes in 17 ms and opens in 46 ms, the bias kind 13 and 12), a
//!   little after the oscillator's own peak, and the lag eats part of the depth as the rate goes up (the level
//!   swings 3.7, 7.4 and 14.8 dB at depth 25, 50, 100 %), as it does in the amplifiers;
//! - HARMONIC: the signal is split at 650 Hz by a Linkwitz-Riley pair (two Butterworth sections each: the bands
//!   are in phase and add back flat, within 0.1 dB, an all-pass in the sum that delays the lows around the split
//!   by about 39 samples) and the lows and the highs are modulated in opposition (`1 - depth m` and
//!   `1 - depth (1 - m)`): the sound seems to move rather than to pulse. A tone under the split and one over it
//!   have their levels move against each other, correlation under -0.95;
//! - PAN: the two sides are the two ends of a seesaw, equal power (`sqrt 2 cos` and `sqrt 2 sin` of an angle that
//!   goes 45 degrees up and down with the depth): the image travels (each side swings 52 dB at depth 100) and
//!   the sum's power stays within 0.3 dB.
//!
//! The path:
//! - the preamp: a triode stage, `Colour::Tube`, clipping 16 dB over 0 VU, lopsided: 2nd harmonic 0.84 %, 3rd
//!   0.22 % at 0 VU, 2.4 % and 2.1 % at +10 dB;
//! - the interstage coupling: a two-pole high-pass at 24 Hz. It is before the modulator on purpose: the preamp's
//!   lopsided curve leaves a little DC in the signal (more as it is louder), and a gain that moves would turn it
//!   into a wave at the oscillator's rate: the thump. With the capacitor first the DC is gone before anything
//!   moves, and everything after is symmetric;
//! - the oscillator, one for each side (STEREO PHASE offsets the right side: 0 to 180 degrees of the cycle), its
//!   wave morphing with SHAPE from the sine (0) through the triangle (50) to a square with the edges rounded
//!   (`tanh (4 sin)`, 100). It runs at RATE, or, with a note value chosen, at that many notes of the host's
//!   tempo (the engine's transport: rule U37). With a note value the phase is the transport's tick, `tick / ppq *
//!   cycles per beat`, while playing: the wave lines up with the bar and two tremolos beat together; stopped, it
//!   free-runs at that rate; a tempo change glides the rate over about 50 ms. A wave only multiplies the
//!   signal, so it adds nothing under the signal's own band;
//! - the modulator of the kind chosen, as above. The target gains glide in 3 ms each (a knob moved, a kind
//!   changed, the phase turned: no step reaches the audio). The loudness is kept: the gains are scaled by
//!   `1 / sqrt(mean g^2)` over one cycle of the wave, worked out from the same oscillator, lamp and cell on every
//!   change of rate, depth, shape or kind (at depth 100: bias +4.9 dB, optical +8.2, harmonic +4.3, pan 0), so
//!   the average power of the output is the depth-0 power at any depth: within 0.27 dB over the four kinds, rates
//!   1 to 8 Hz, shapes sine to square and depths 25 to 100 % (a low and a high tone of the same level; the
//!   harmonic kind keeps what the bands have in equal parts);
//! - the output stage: push-pull and its transformer, symmetric, `Colour::Transformer` clipping 18 dB over 0 VU
//!   (third harmonic only). Both stages work at twice the rate: a 15 kHz tone 14 dB over 0 VU has its aliases
//!   119 dB down;
//! - the band: two poles at 16 kHz (-3.1 dB there) and a two-pole high-pass at 20 Hz, the output coupling (-0.85
//!   dB at 40 Hz, -7.9 at 20, -10 at 18; between 100 Hz and 8 kHz flat within 0.15 dB);
//! - the floor: a hiss at -86 dBFS and 60 Hz hum at -82 dBFS peak (the mains of Brazil, 3 on the third): -83.6
//!   dBFS in all.
//!
//! No thump: the content of the output at the wave's own rate and its first eight harmonics, from a 1 kHz tone, at
//! depth 100 in every kind, rates 0.5 to 12 Hz and the sine and the square, is under -96 dBFS at 0 VU and under
//! -77 dBFS at +10 dB (what is left is the cubic term of the stages meeting the preamp's second harmonic: a DC
//! that follows the gain). Delay 10.6 samples (reported 11), the harmonic kind 49.6 (reported 50).
//!
//! The lamps on the plate (two, one for each side) are the oscillator's lamps, lagging as above, and beat with the
//! rate whether or not the depth is up.
//!
//! State, version 1: parameters `rate` (0.5 to 12 Hz, log, 4.5), `depth` (0 to 100 %, 50), `shape` (0 to 100 %, 0),
//! `phase` (stereo phase, 0 to 180 degrees, 0); fields `kind` (`bias`, `optical`,
//! `harmonic`, `pan`; `bias`) and `sync` (`free`, `whole`, `half`, `quarter`, `triplet`, `eighth`, `sixteenth`;
//! `free`: RATE rules; otherwise the note value at the host's tempo does). On PAN the stereo phase is how far the right side's
//! angle trails the left's: 0 is the classic pan (the sides opposed), 180 makes them move together. On a mono
//! channel the stereo phase stays at 0. The window's live frame: the two lamps, 0 (dark) to 1 (full), two
//! little-endian `f32`. A change of kind or of sync rebuilds the unit, which takes over the sound of the old one.

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Hum, Stage};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};

pub const ID: &str = "tremolo";
const KEYS: [&str; 4] = ["rate", "depth", "shape", "phase"];
const RATE: usize = 0;
const DEPTH: usize = 1;
const SHAPE: usize = 2;
const PHASE: usize = 3;

/// What the kinds are
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bias,
    Optical,
    Harmonic,
    Pan,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Bias, Kind::Optical, Kind::Harmonic, Kind::Pan];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Bias => "bias",
            Kind::Optical => "optical",
            Kind::Harmonic => "harmonic",
            Kind::Pan => "pan",
        }
    }

    pub fn from_key(key: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == key)
    }
}

/// The note values the rate can be locked to: how many cycles of the wave in a beat (a quarter note)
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

    /// Cycles of the wave in a beat (0 for free)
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

const KIND_KEYS: [&str; 4] = ["bias", "optical", "harmonic", "pan"];
const SYNC_KEYS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.tremolo.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:tremolo", 1)
            .param(ParamSpec::new("rate", 0.5, 12.0, 4.5).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("depth", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("shape", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("phase", 0.0, 180.0, 0.0).unit("°"))
            .field(FieldSpec::choice("kind", &KIND_KEYS, Kind::Bias.key()))
            .field(FieldSpec::choice("sync", &SYNC_KEYS, Sync::Free.key())),
    ]
}

/// The side's gain at the oscillator's lowest: the push-pull pair's gain curve
const BIAS_CURVE: f32 = 1.4;
/// What the photocell's divider takes away at full light and full depth, dB (a cell's resistance falls about a decade
/// for each decade of light, so the attenuation is a straight line in dB over its range)
const CELL_DB: f32 = 18.0;
/// The dead zone of the biased-off pair: how deep (of the signal) at depth 100 and the trough, and how wide (full scale)
const NOTCH_DEPTH: f32 = 0.6;
const NOTCH_WIDTH: f32 = 0.06;
/// Where the harmonic kind splits the band
const SPLIT_HZ: f32 = 650.0;
/// The interstage coupling capacitor's corner, Hz
const COUPLE_HZ: f32 = 24.0;
/// The output coupling's corner, Hz (two poles too: what the stages leave of a low wave goes under it)
const OUT_COUPLE_HZ: f32 = 20.0;
/// The glide of the gains, seconds
const GLIDE: f32 = 0.003;
const HISS: f32 = -86.0;
const HUM: f32 = -82.0;
/// The unit's delay in samples (its two oversampled stages and the high-pass in the middle of the band), measured
pub const LATENCY: u32 = 11;
/// The harmonic kind's, measured the same way: its crossover is a Linkwitz-Riley pair, an all-pass in the sum, which
/// delays the lows around the split by about 39 samples more than the rest
pub const HARMONIC_LATENCY: u32 = 50;

/// The wave: -1 to 1, `p` in cycles, `shape` 0 (sine) to 1 (square, rounded edges), the triangle at the middle
fn wave(p: f32, shape: f32) -> f32 {
    let q = p - p.floor();
    let sine = (std::f32::consts::TAU * q).sin();
    let tri = if q < 0.25 {
        4.0 * q
    } else if q < 0.75 {
        2.0 - 4.0 * q
    } else {
        4.0 * q - 4.0
    };
    if shape < 0.5 {
        sine + (tri - sine) * 2.0 * shape
    } else {
        let square = (4.0 * sine).tanh();
        tri + (square - tri) * (2.0 * shape - 1.0)
    }
}

/// The time constants of the lamp and the cell, as the coefficient of a one-pole for a step of `dt` seconds
#[derive(Clone, Copy)]
struct Lag {
    lamp: [f32; 2],
    fast: [f32; 2],
    slow: [f32; 2],
}

impl Lag {
    fn new(dt: f32) -> Self {
        let k = |ms: f32| 1.0 - (-dt / (ms * 0.001)).exp();
        Self { lamp: [k(4.0), k(9.0)], fast: [k(2.0), k(22.0)], slow: [k(80.0), k(500.0)] }
    }
}

/// One side's lamp and cell
#[derive(Clone, Copy, Default)]
struct Side {
    lamp: f32,
    fast: f32,
    slow: f32,
}

#[inline]
fn follow(state: &mut f32, target: f32, k: &[f32; 2]) {
    *state += (target - *state) * if target > *state { k[0] } else { k[1] };
}

/// The oscillator and what it drives, for the two sides
#[derive(Clone, Copy, Default)]
struct Oscillator {
    phase: f32,
    side: [Side; 2],
}

/// What the modulator needs of the settings
#[derive(Clone, Copy, PartialEq)]
struct Law {
    kind: Kind,
    depth: f32,
    shape: f32,
    /// The right side's offset, cycles
    offset: f32,
}

impl Oscillator {
    /// Advances by `inc` cycles; each side's drive, 0 to 1: the lamp's brightness for the kinds that lag (every kind
    /// keeps the lamp for the plate), the wave itself for the pan, and the cell's for the optical
    #[inline]
    fn step(&mut self, inc: f32, law: &Law, lag: &Lag) -> [f32; 2] {
        self.phase += inc;
        self.phase -= self.phase.floor();
        let mut out = [0.0; 2];
        for (i, s) in self.side.iter_mut().enumerate() {
            let p = self.phase + if i == 1 { law.offset } else { 0.0 };
            let m = 0.5 * (1.0 + wave(p, law.shape));
            follow(&mut s.lamp, m, &lag.lamp);
            let lit = s.lamp;
            follow(&mut s.fast, lit, &lag.fast);
            let fast = s.fast;
            follow(&mut s.slow, fast, &lag.slow);
            out[i] = match law.kind {
                Kind::Optical => (0.9 * s.fast + 0.1 * s.slow).clamp(0.0, 1.0),
                Kind::Pan | Kind::Bias | Kind::Harmonic => m,
            };
        }
        out
    }
}

/// The gains the kind asks for at the drives `m` (each side's low band, then high band: the kinds that do not split
/// the band give the same to both)
#[inline]
fn gains(law: &Law, m: [f32; 2]) -> [[f32; 2]; 2] {
    let d = law.depth;
    match law.kind {
        Kind::Bias => {
            let g = |m: f32| (1.0 - d * m).max(0.0).powf(BIAS_CURVE);
            [[g(m[0]), g(m[1])], [g(m[0]), g(m[1])]]
        }
        Kind::Optical => {
            let g = |m: f32| 10f32.powf(-CELL_DB / 20.0 * d * m);
            [[g(m[0]), g(m[1])], [g(m[0]), g(m[1])]]
        }
        Kind::Harmonic => [[1.0 - d * m[0], 1.0 - d * m[1]], [1.0 - d * (1.0 - m[0]), 1.0 - d * (1.0 - m[1])]],
        Kind::Pan => {
            let theta = |m: f32| std::f32::consts::FRAC_PI_4 * (1.0 + d * (2.0 * m - 1.0));
            let (l, r) = (std::f32::consts::SQRT_2 * theta(m[0]).cos(), std::f32::consts::SQRT_2 * theta(m[1]).sin());
            [[l, r], [l, r]]
        }
    }
}

/// The mean power of the gains over one cycle of the wave at `rate` Hz (the lag settled, the two sides and the two
/// bands alike): what the loudness keeper divides by. Run in 256 steps of the cycle, after four cycles to settle
fn cycle_power(law: &Law, rate: f32) -> f32 {
    const STEPS: usize = 256;
    let lag = Lag::new(1.0 / (STEPS as f32 * rate.max(0.01)));
    let mut osc = Oscillator::default();
    let mut sum = 0.0f64;
    for n in 0..5 * STEPS {
        let m = osc.step(1.0 / STEPS as f32, law, &lag);
        if n >= 4 * STEPS {
            let g = gains(law, m);
            sum += f64::from(g[0][0] * g[0][0] + g[0][1] * g[0][1] + g[1][0] * g[1][0] + g[1][1] * g[1][1]) / 4.0;
        }
    }
    (sum / STEPS as f64) as f32
}

struct Tremolo {
    knobs: Knobs<4>,
    tp: Transport,
    was_locked: bool,
    hz_now: f32,
    kind: Kind,
    sync: Sync,
    rate: f32,
    preamp: Stage,
    couple: [Hp; 2],
    split: [[Lp; 2]; 2],
    split_hi: [[Hp; 2]; 2],
    osc: Oscillator,
    lag: Lag,
    /// What `lag` and `keep` were made for
    made: Option<(Law, f32)>,
    keep: f32,
    glide: [[f32; 2]; 2],
    output: Stage,
    band: Band,
    out_couple: [Hp; 2],
    hiss: Hiss,
    hum: Hum,
    lamps: [f32; 2],
}

/// A two-pole Butterworth high-pass, one side, in doubles (30 Hz at a high rate wants them)
#[derive(Clone, Copy, Default)]
struct Hp {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Hp {
    fn new(hz: f32, rate: f32) -> Self {
        let w = std::f64::consts::TAU * f64::from(hz) / f64::from(rate);
        let alpha = w.sin() / std::f64::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y as f32
    }
}

/// A two-pole Butterworth low-pass, one side
#[derive(Clone, Copy, Default)]
struct Lp {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Lp {
    fn new(hz: f32, rate: f32) -> Self {
        let w = std::f64::consts::TAU * f64::from(hz) / f64::from(rate);
        let alpha = w.sin() / std::f64::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y as f32
    }
}

impl Tremolo {
    fn new(knobs: Knobs<4>, kind: Kind, sync: Sync, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            tp: Transport { sample_rate: rate as u32, ..Transport::default() },
            was_locked: false,
            hz_now: f32::NAN,
            kind,
            sync,
            rate,
            preamp: Stage::new(Colour::Tube, 16.0, rate),
            couple: [Hp::new(COUPLE_HZ, rate); 2],
            split: [[Lp::new(SPLIT_HZ, rate); 2]; 2],
            split_hi: [[Hp::new(SPLIT_HZ, rate); 2]; 2],
            osc: Oscillator::default(),
            lag: Lag::new(1.0 / rate),
            made: None,
            keep: 1.0,
            glide: [[1.0; 2]; 2],
            output: Stage::new(Colour::Transformer, 18.0, rate),
            band: Band::new(0.0, 16_000.0, rate),
            out_couple: [Hp::new(OUT_COUPLE_HZ, rate); 2],
            hiss: Hiss::new(seed),
            hum: Hum::new(60.0, rate),
            lamps: [0.0; 2],
        }
    }

    /// The wave's rate in Hz the settings ask for: the knob, or the note value at the host's tempo
    fn hz(&self) -> f32 {
        let per_beat = self.sync.per_beat();
        let hz = if per_beat > 0.0 {
            (self.tp.bpm.clamp(20.0, 400.0) / 60.0) as f32 * per_beat
        } else {
            self.knobs.get(RATE)
        };
        hz.clamp(0.05, 40.0)
    }

    fn law(&self) -> Law {
        let k = &self.knobs;
        Law {
            kind: self.kind,
            depth: k.get(DEPTH).clamp(0.0, 100.0) / 100.0,
            shape: k.get(SHAPE).clamp(0.0, 100.0) / 100.0,
            offset: k.get(PHASE).clamp(0.0, 180.0) / 360.0,
        }
    }
}

impl Effect for Tremolo {
    const MONO_REST: &'static [(usize, f32)] = &[(PHASE, 0.0)];

    /// The unit's delay at its defaults (the oversampled stages and the coupling high-passes), measured; the harmonic
    /// kind's crossover adds its own
    fn latency(&self) -> u32 {
        if self.kind == Kind::Harmonic { HARMONIC_LATENCY } else { LATENCY }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// With a note value chosen and the transport playing, the wave's phase is the tick's: `tick / ppq * cycles per
    /// beat`, so it lines up with the bar and two tremolos beat together. A start or a jump of the playhead snaps to
    /// it; the small drift of a tempo change (the rate glides) is drawn in gently, and under 0.01 of a cycle it is
    /// left alone (the tick is whole, and the sound must not depend on where the blocks fall). Stopped, it free-runs
    fn transport(&mut self, t: &Transport) {
        self.tp = *t;
        let per_beat = self.sync.per_beat();
        let locked = per_beat > 0.0 && t.playing && t.ppq > 0;
        if locked {
            let target = (t.tick / f64::from(t.ppq) * f64::from(per_beat)).rem_euclid(1.0);
            let error = (target - f64::from(self.osc.phase) + 0.5).rem_euclid(1.0) - 0.5;
            if !self.was_locked || error.abs() > 0.1 {
                self.osc.phase = target as f32;
            } else if error.abs() > 0.01 {
                self.osc.phase = (f64::from(self.osc.phase) + 0.1 * error).rem_euclid(1.0) as f32;
            }
        }
        self.was_locked = locked;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let hz = self.hz();
        if self.sync == Sync::Free || !self.hz_now.is_finite() {
            self.hz_now = hz;
        }
        let law = self.law();
        if self.made.is_none_or(|(l, h)| l != law || h != hz) {
            self.made = Some((law, hz));
            self.keep = 1.0 / cycle_power(&law, hz).max(1e-4).sqrt();
            self.lag = Lag::new(1.0 / self.rate);
        }
        // (a tempo change glides the rate over about 50 ms)
        let hz_glide = 1.0 - (-1.0 / (0.05 * self.rate)).exp();
        let glide = 1.0 - (-1.0 / (GLIDE * self.rate)).exp();
        let keep = self.keep;
        self.preamp.process(frames, 1.0);
        for frame in frames.iter_mut() {
            self.hz_now += (hz - self.hz_now) * hz_glide;
            let m = self.osc.step(self.hz_now / self.rate, &law, &self.lag);
            let g = gains(&law, m);
            for band in 0..2 {
                for side in 0..2 {
                    self.glide[band][side] += (g[band][side] * keep - self.glide[band][side]) * glide;
                }
            }
            let dm = [law.depth * m[0], law.depth * m[1]];
            for ch in 0..2 {
                let x = self.couple[ch].run(frame[ch]);
                frame[ch] = match self.kind {
                    Kind::Bias => {
                        let v = x * self.glide[0][ch];
                        let notch = NOTCH_DEPTH * dm[ch] * (-(v / NOTCH_WIDTH).powi(2)).exp();
                        v * (1.0 - notch)
                    }
                    Kind::Optical | Kind::Pan => x * self.glide[0][ch],
                    Kind::Harmonic => {
                        let low = self.split[ch][0].run(x);
                        let low = self.split[ch][1].run(low);
                        let high = self.split_hi[ch][0].run(x);
                        let high = self.split_hi[ch][1].run(high);
                        low * self.glide[0][ch] + high * self.glide[1][ch]
                    }
                };
            }
        }
        self.lamps = [self.osc.side[0].lamp, self.osc.side[1].lamp];
        self.output.process(frames, 1.0);
        self.band.process(frames);
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                frame[ch] = self.out_couple[ch].run(frame[ch]);
            }
        }
        self.hiss.add(frames, HISS);
        self.hum.add(frames, HUM);
    }

    fn reset(&mut self) {
        self.preamp.reset();
        self.output.reset();
        self.band.reset();
        self.couple.iter_mut().chain(self.out_couple.iter_mut()).for_each(|h| h.z = [0.0; 2]);
        self.split.iter_mut().flatten().for_each(|l| l.z = [0.0; 2]);
        self.split_hi.iter_mut().flatten().for_each(|h| h.z = [0.0; 2]);
        self.osc = Oscillator::default();
        self.glide = [[1.0; 2]; 2];
        self.made = None;
        self.hz_now = f32::NAN;
        self.was_locked = false;
        self.lamps = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.preamp, &mut old.preamp);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.band, &mut old.band);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.hum, &mut old.hum);
        self.couple = old.couple;
        self.out_couple = old.out_couple;
        self.split = old.split;
        self.split_hi = old.split_hi;
        self.osc = old.osc;
        self.glide = old.glide;
        self.lamps = old.lamps;
        self.hz_now = old.hz_now;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.lamps);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let kind = view.choice("kind", Kind::from_key)?;
    let sync = view.choice("sync", Sync::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x0072_3e30u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Tremolo::new(knobs, kind, sync, rate, seed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn law(kind: Kind, depth: f32) -> Law {
        Law { kind, depth, shape: 0.0, offset: 0.0 }
    }

    /// The loudness keeper's figures at full depth, sine, 4 Hz (what the header says), and none at depth 0
    #[test]
    fn the_keeper_makes_up_what_the_wave_takes() {
        let keep = |kind, d| -10.0 * cycle_power(&law(kind, d), 4.0).log10();
        assert!(keep(Kind::Bias, 0.0).abs() < 0.01);
        assert!((keep(Kind::Bias, 1.0) - 4.9).abs() < 0.2, "{}", keep(Kind::Bias, 1.0));
        assert!((keep(Kind::Optical, 1.0) - 8.2).abs() < 0.2, "{}", keep(Kind::Optical, 1.0));
        assert!((keep(Kind::Harmonic, 1.0) - 4.3).abs() < 0.2, "{}", keep(Kind::Harmonic, 1.0));
        assert!(keep(Kind::Pan, 1.0).abs() < 0.1, "{}", keep(Kind::Pan, 1.0));
    }

    /// The lamps on the plate beat with the rate: over a second at 3 Hz the left lamp goes from dark to bright three
    /// times, whatever the depth, and the right one trails it by the stereo phase
    #[test]
    fn the_lamps_beat_with_the_rate() {
        let knobs = Knobs::from_values([3.0, 0.0, 0.0, 180.0]);
        let mut t = Tremolo::new(knobs, Kind::Bias, Sync::Free, 48_000.0, 1);
        let mut frame = [0u8; 8];
        let mut seen: Vec<[f32; 2]> = Vec::new();
        for _ in 0..(48_000 / 64) {
            t.process(&mut [[0.0; 2]; 64]);
            t.display(&mut frame);
            let l = f32::from_le_bytes(frame[0..4].try_into().unwrap());
            let r = f32::from_le_bytes(frame[4..8].try_into().unwrap());
            seen.push([l, r]);
        }
        let ups = seen.windows(2).filter(|w| w[0][0] < 0.5 && w[1][0] >= 0.5).count();
        assert_eq!(ups, 3, "{ups} beats in a second");
        let (lo, hi) = seen.iter().fold((1.0f32, 0.0f32), |a, v| (a.0.min(v[0]), a.1.max(v[0])));
        assert!(lo < 0.1 && hi > 0.9, "{lo} {hi}");
        // 180 degrees apart: when one is bright the other is dark
        let worst = seen.iter().skip(20).map(|v| (v[0] + v[1] - 1.0).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.25, "{worst}");
    }
}
