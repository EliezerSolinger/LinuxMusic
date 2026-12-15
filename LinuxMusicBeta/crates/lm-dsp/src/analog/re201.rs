//! The Roland RE-201 Space Echo, by equations: its tape loop with the record head and three playback heads, its spring
//! reverb, its BASS and TREBLE (fitted to the reference circuit, `spice/re201-tone.cir`, from the service notes), its
//! MODE SELECTOR, REPEAT RATE, INTENSITY, ECHO and REVERB VOLUME.
//!
//! - The heads: playback head 1 from 69 ms (REPEAT RATE at its fastest) to 177 ms (slowest); heads 2 and 3 two and
//!   three times as far (Roland: "two times or three times as long as playback head 1"; head 1's range is Universal
//!   Audio's emulation's, there being no published measurement of the hardware). The motor's speed follows REPEAT RATE
//!   with the measured ballistics (Downing and Terjesen, 2016: 1.89 s to lengthen the delay, 1.07 s to shorten it),
//!   its wow a noise low-passed at 1 Hz (their measurement's cutoff) and its flutter the capstan's turning
//!   (deductions: 0.15 % wow, 0.05 % flutter at 6.5 Hz).
//! - The tape: saturation at the record head (a soft curve), each playback a band from 100 Hz to 5 kHz (second order
//!   each side: the paper models it as a band-pass without giving its corners; these are estimates).
//! - INTENSITY: the playback heads' sum back to the record head, 0 to 1.25 (past about 0.9 the loop runs away, as the
//!   unit's does, held by the tape's saturation).
//! - The reverb: a three-spring tank (`analog::spring`) fed by the record amplifier's input.
//! - BASS and TREBLE shape the echo and the reverb (not the dry signal), as on the OP-14B board.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak.

use super::spring::{Tank, TankSpec};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, pow, sin, tan, tanh};

#[path = "re201_tone_table.rs"]
mod table;

/// The tone table's positions along each control (0 to 1)
pub const TONE_POSITIONS: usize = 11;
/// Playback head 1's delay at REPEAT RATE's ends (s)
pub const HEAD1: (f64, f64) = (0.069, 0.177);
/// The motor's ballistics (s): the delay lengthening, shortening
pub const LENGTHEN: f64 = 1.89;
pub const SHORTEN: f64 = 1.07;
/// MODE SELECTOR: which playback heads each position plays, and whether the reverb is in (positions 1 to 12)
pub const MODES: [([bool; 3], bool); 12] = [
    ([true, false, false], false),
    ([false, true, false], false),
    ([false, false, true], false),
    ([false, true, true], false),
    ([true, false, false], true),
    ([false, true, false], true),
    ([false, false, true], true),
    ([true, true, false], true),
    ([false, true, true], true),
    ([true, false, true], true),
    ([true, true, true], true),
    ([false, false, false], true),
];

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Re201Settings {
    /// MODE SELECTOR, 0 to 11 (the dial's 1 to 12)
    pub mode: usize,
    /// REPEAT RATE, 0 (slow: the longest delay) to 1 (fast)
    pub repeat_rate: f64,
    /// INTENSITY, 0 to 1 (the dial's 0 to 10)
    pub intensity: f64,
    /// ECHO VOLUME and REVERB VOLUME, 0 to 1
    pub echo: f64,
    pub reverb: f64,
    /// BASS and TREBLE, 0 to 1 (0.5 flat)
    pub bass: f64,
    pub treble: f64,
    /// INSTRUMENT VOLUME (dB): the preamplifier's gain, for the dry signal, the tape and the reverb
    pub input_db: f64,
}

impl Default for Re201Settings {
    fn default() -> Self {
        Self {
            mode: 3,
            repeat_rate: 0.5,
            intensity: 0.3,
            echo: 0.6,
            reverb: 0.4,
            bass: 0.5,
            treble: 0.5,
            input_db: 0.0,
        }
    }
}

type Grid = [[(f64, f64); TONE_POSITIONS]; TONE_POSITIONS];

/// A pair of positions' (gain, corner) from a table, interpolated (the gain linearly, the corner on a log scale)
fn lookup(t: &Grid, bass: f64, treble: f64) -> (f64, f64) {
    let at = |x: f64| {
        let p = x.clamp(0.0, 1.0) * (TONE_POSITIONS - 1) as f64;
        let i = (p as usize).min(TONE_POSITIONS - 2);
        (i, p - i as f64)
    };
    let ((i, u), (j, v)) = (at(bass), at(treble));
    let mut g = 0.0;
    let mut lf = 0.0;
    for (di, wi) in [(0, 1.0 - u), (1, u)] {
        for (dj, wj) in [(0, 1.0 - v), (1, v)] {
            let (a, f) = t[i + di][j + dj];
            g += wi * wj * a;
            lf += wi * wj * crate::math::log(f.max(1.0));
        }
    }
    (g, exp(lf))
}

/// A first-order section, bilinear
#[derive(Clone, Copy, Debug, Default)]
struct FirstOrder {
    b: [f64; 2],
    a: f64,
    x: f64,
    y: f64,
}

impl FirstOrder {
    /// H(s) = k (s + wz) / (s + wp), the bilinear transform warped at @p fc
    fn set(&mut self, wz: f64, wp: f64, k: f64, fc: f64, rate: f64) {
        // (warped at the corner, kept under Nyquist)
        let wc = 2.0 * core::f64::consts::PI * fc.clamp(10.0, 0.4 * rate);
        let c = wc / tan(wc / (2.0 * rate));
        let a0 = c + wp;
        self.b = [k * (c + wz) / a0, k * (wz - c) / a0];
        self.a = (wp - c) / a0;
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x - self.a * self.y;
        self.x = x;
        self.y = y;
        y
    }
}

/// BASS and TREBLE as two first-order shelves fitted to the circuit
#[derive(Clone, Copy, Debug)]
pub struct ToneEq {
    rate: f64,
    low: FirstOrder,
    high: FirstOrder,
    flat: f64,
}

/// A shelf's (wz, wp, k) for its gain (dB) and corner (Hz): low (the gain at DC) or high (at the top)
fn shelf(g: f64, fc: f64, low: bool) -> (f64, f64, f64) {
    let wc = 2.0 * core::f64::consts::PI * fc;
    let r = pow(10.0, g / 40.0);
    if low { (wc * r, wc / r, 1.0) } else { (wc / r, wc * r, r * r) }
}

impl ToneEq {
    pub fn new(rate: f64) -> Self {
        let mut t = Self { rate, low: FirstOrder::default(), high: FirstOrder::default(), flat: 1.0 };
        t.set(0.5, 0.5);
        t
    }

    pub fn set(&mut self, bass: f64, treble: f64) {
        let (g, f) = lookup(&table::BASS, bass, treble);
        let (wz, wp, k) = shelf(g, f, true);
        self.low.set(wz, wp, k, f, self.rate);
        let (g, f) = lookup(&table::TREBLE, bass, treble);
        // (the high shelf: k (s + wz) / (s + wp), its gain 1 at DC and k at the top)
        let (wz, wp, k) = shelf(g, f, false);
        self.high.set(wz, wp, k, f, self.rate);
        self.flat = pow(10.0, table::FLAT_DB / 20.0);
    }

    /// The model's gain (dB) at @p f, in the continuous domain (for the comparison with the circuit)
    pub fn response(&self, bass: f64, treble: f64, f: f64) -> f64 {
        let w = 2.0 * core::f64::consts::PI * f;
        let mag = |wz: f64, wp: f64, k: f64| k * ((w * w + wz * wz) / (w * w + wp * wp)).sqrt();
        let (g, fc) = lookup(&table::BASS, bass, treble);
        let (wz, wp, k) = shelf(g, fc, true);
        let low = mag(wz, wp, k);
        let (g, fc) = lookup(&table::TREBLE, bass, treble);
        let (wz, wp, k) = shelf(g, fc, false);
        let high = mag(wz, wp, k);
        table::FLAT_DB + 20.0 * crate::math::log10(low * high)
    }

    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        self.flat * self.high.run(self.low.run(x))
    }

    pub fn clear(&mut self) {
        for s in [&mut self.low, &mut self.high] {
            s.x = 0.0;
            s.y = 0.0;
        }
    }
}

/// A second-order section (the cookbook's high- and low-pass), direct form I
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn pass(f: f64, rate: f64, high: bool) -> Self {
        let w = 2.0 * core::f64::consts::PI * f / rate;
        let alpha = sin(w) / (2.0 * core::f64::consts::FRAC_1_SQRT_2);
        let c = cos(w);
        let a0 = 1.0 + alpha;
        let b = if high {
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0]
        } else {
            [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0]
        };
        Self { b: b.map(|v| v / a0), a: [-2.0 * c / a0, (1.0 - alpha) / a0], ..Default::default() }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The tape's saturation at the record head: linear at the nominal level, rounding past it (V)
const TAPE_KNEE: f64 = 2.0;
/// The tape's band at each playback head (Hz)
const TAPE_BAND: (f64, f64) = (100.0, 5000.0);
/// The wow's and the flutter's depths (fractions of the speed) and the flutter's rate (Hz)
const WOW: f64 = 0.0015;
const FLUTTER: f64 = 0.0005;
const FLUTTER_HZ: f64 = 6.5;

/// The RE-201's tank: three springs (transits and decay: estimates for its short tank)
pub const TANK: TankSpec =
    TankSpec { transits: [0.031, 0.037, 0.043], springs: 3, cutoff: 4300.0, decay: 2.2, dispersion: -0.62 };

/// A Space Echo (mono, as the unit)
#[derive(Debug)]
pub struct Re201 {
    rate: f64,
    tape: Vec<f64>,
    write: usize,
    /// The delay of head 1 now (s), and its target
    delay: f64,
    target: f64,
    wow: (f64, f64, u64),
    phase: f64,
    heads: [(Biquad, Biquad); 3],
    tone: ToneEq,
    tank: Tank,
    settings: Re201Settings,
    last: f64,
    /// Per-sample constants: the motor's steps (lengthening, shortening), the wow's low-pass step, the input gain
    steps: (f64, f64, f64),
    input_gain: f64,
    /// The input's peak since the meters last read it (V), and whether it drove the tape past its knee
    peak: f64,
    over: bool,
}

impl Re201 {
    /// Allocates the tape (head 3 at the slowest speed, and some): never on the audio thread
    pub fn new(sample_rate: f64) -> Self {
        Self::with_low_latency(sample_rate, false)
    }

    /// The low-latency mode's spring tank is the light one (half of the dispersion stages, [`Tank::light`]); the unit
    /// adds no delay to the dry path in either mode
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        let length = (3.0 * HEAD1.1 * 1.1 * sample_rate) as usize + 8;
        let head = || (Biquad::pass(TAPE_BAND.0, sample_rate, true), Biquad::pass(TAPE_BAND.1, sample_rate, false));
        let mut u = Self {
            rate: sample_rate,
            tape: vec![0.0; length],
            write: 0,
            delay: 0.0,
            target: 0.0,
            wow: (0.0, 0.0, 0x2010_1974),
            phase: 0.0,
            heads: [head(), head(), head()],
            tone: ToneEq::new(sample_rate),
            tank: if low_latency { Tank::light(&TANK, sample_rate) } else { Tank::new(&TANK, sample_rate) },
            settings: Re201Settings::default(),
            last: 0.0,
            steps: (
                1.0 - exp(-1.0 / (LENGTHEN * sample_rate)),
                1.0 - exp(-1.0 / (SHORTEN * sample_rate)),
                1.0 - exp(-2.0 * core::f64::consts::PI / sample_rate),
            ),
            input_gain: 1.0,
            peak: 0.0,
            over: false,
        };
        u.set(&Re201Settings::default());
        u.delay = u.target;
        u
    }

    pub fn set(&mut self, s: &Re201Settings) {
        self.target = HEAD1.1 + (HEAD1.0 - HEAD1.1) * s.repeat_rate.clamp(0.0, 1.0);
        if s.bass != self.settings.bass || s.treble != self.settings.treble {
            self.tone.set(s.bass, s.treble);
        }
        if s.input_db != self.settings.input_db {
            self.input_gain = pow(10.0, s.input_db / 20.0);
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.tape.iter_mut().for_each(|v| *v = 0.0);
        self.tank.clear();
        self.tone.clear();
        self.last = 0.0;
        self.delay = self.target;
    }

    /// The VU's and PEAK LEVEL's reading since the last call: the input's peak (dBu, as a sine's rms) and whether the
    /// record head saturated
    pub fn take_levels(&mut self) -> (f64, bool) {
        let level = 20.0 * crate::math::log10((self.peak / core::f64::consts::SQRT_2 / 0.7746).max(1e-9));
        let over = self.over;
        self.peak = 0.0;
        self.over = false;
        (level, over)
    }

    /// Head 1's delay now (s)
    pub fn delay(&self) -> f64 {
        self.delay
    }

    /// The tape read @p seconds behind the record head (cubic between its samples)
    #[inline]
    fn read(&self, seconds: f64) -> f64 {
        let n = self.tape.len();
        let back = (seconds * self.rate).clamp(2.0, (n - 3) as f64);
        let i = back as usize;
        let f = back - i as f64;
        let at = |k: usize| self.tape[(self.write + n - k) % n];
        let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        // (Catmull-Rom)
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * f + c2) * f + c1) * f + y1
    }

    /// One sample, in place
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let s = self.settings;
        let volts = f64::from(VOLTS_PER_UNIT);
        let dry = f64::from(*x) * volts;
        // (the preamplifier's gain on all of it below)
        // The motor: toward REPEAT RATE's speed with its ballistics, its wow and flutter
        let step = if self.target > self.delay { self.steps.0 } else { self.steps.1 };
        self.delay += (self.target - self.delay) * step;
        let (w1, w2, seed) = &mut self.wow;
        *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let noise = ((*seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0;
        let k = self.steps.2;
        *w1 += k * (noise * 12.0 - *w1);
        *w2 += k * (*w1 - *w2);
        self.phase = (self.phase + FLUTTER_HZ / self.rate).fract();
        let speed = 1.0 + WOW * *w2 + FLUTTER * sin(2.0 * core::f64::consts::PI * self.phase);
        let d1 = self.delay / speed;
        // The playback heads, each with its band
        let (heads, reverb_in) = MODES[s.mode.min(11)];
        let mut echo = 0.0;
        for (h, on) in heads.iter().enumerate() {
            let v = self.read(d1 * (h + 1) as f64);
            let (hp, lp) = &mut self.heads[h];
            let v = lp.run(hp.run(v));
            if *on {
                echo += v;
            }
        }
        // The record head: the input and INTENSITY's feedback, saturating on the tape
        let input = dry * self.input_gain;
        let record = input + 1.25 * s.intensity.clamp(0.0, 1.0) * echo;
        self.peak = self.peak.max(input.abs());
        self.over |= record.abs() > 0.8 * TAPE_KNEE;
        let written = TAPE_KNEE * tanh(record / TAPE_KNEE);
        self.write = (self.write + 1) % self.tape.len();
        self.tape[self.write] = written;
        let springs = self.tank.run(if reverb_in { input } else { 0.0 });
        let wet = s.echo * echo + if reverb_in { s.reverb * springs } else { 0.0 };
        let y = input + self.tone.run(wet);
        self.last = y;
        *x = (y / volts) as f32;
    }
}
