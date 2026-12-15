//! Plate reverb: a large sheet of steel in a frame, a driver that shakes it, two pickups that listen to it, and a
//! damping pad that a motor moves toward the plate to shorten the decay. A dense, bright, quickly building reverb with
//! no discrete early reflections.
//!
//! The unit (its rack face: "ARDENVALE, Steel Plate Reverberator Model SP-9", a studio return unit of the late
//! sixties) is the whole signal path of such a box (docs/rack-sound.md). The plate itself is a reverberator written
//! here: a feedback delay network, as the digital plates that followed the steel ones are built, tuned so that its
//! decay is set in seconds by the damper:
//! - the driver amplifier: the channel's two sides summed (the driver is one coil), DRIVE (-12 to +12 dB), then a
//!   transformer-coupled power stage, `Colour::Transformer` that clips 20 dB over 0 VU (third harmonic: the iron
//!   that feeds the voice coil);
//! - the send: a two-pole high-pass (LOWCUT) and a two-pole low-pass (HIGHCUT), then the pre-delay (a tape or
//!   digital delay ahead of the plate: 0 to 200 ms, read between its samples, and when the knob moves it slews,
//!   its speed building up to at most 20 % of real time, so a move bends the pitch of the send gently and never
//!   steps);
//! - the plate: two chains of eight Schroeder all-passes (1.3 to 17.3 ms, one for each pickup's side; they are the
//!   dispersion of the sheet, a bending wave whose speed depends on the pitch: they turn a single click into a
//!   dense burst of echoes in a few milliseconds and the stereo pickups hear different ones); the burst is fed to
//!   16 delay lines of 13.7 to 97.7 ms (their sum, 0.71 s, is the modal density the longest decay needs: nearly
//!   one mode a Hz) joined by a Hadamard matrix (orthogonal: lossless, every line to every line in one step, with the
//!   lines shuffled and some of them inverted). Each line is read between its samples (four-point Lagrange) at a
//!   position that wanders 0.14 to 0.40 ms at 0.23 to 1.2 Hz, each at its own rate, so no mode rings steadily
//!   (a plate has none of that; the network needs it to be as smooth as steel);
//! - the damper: in each line a loop filter made of a first-order low shelf (a bass lift: 160 Hz) and a one-pole
//!   low-pass, and a gain. Their loss per trip is worked out for each line from the line's length so that every
//!   line, and so the whole network, decays at the same rate at each frequency (Jot's rule): the DECAY knob is the
//!   RT60 at 1 kHz in seconds, and the decay is 1.35 times as long at 125 Hz and 0.55 times as long at 4 kHz (the
//!   steel's losses grow with pitch; the lows ring on). The loop is passive at every frequency (the gain at DC is
//!   under 1 whatever the knobs say), so it is stable at any setting;
//! - the pickups: two orthogonal combinations of the 16 line outputs (so the sides are decorrelated: the pickups sit
//!   at different places on the sheet) plus a part of the dispersion chain's own burst (the plate sounds the moment
//!   it is struck); WIDTH turns them from the same (0, a mono return) to the two (100 %) by rotating mid and side,
//!   at constant power; a pickup amplifier of `Colour::Tube`, clipping 16 dB over 0 VU (second harmonic), a band of
//!   40 Hz to 15.5 kHz (the plate's own low end and the pickups' top), the floor (a hiss of -82 dBFS and 50 Hz hum at
//!   -90 dBFS peak, the pickup amplifiers' and the frame's), then LEVEL (-40 to +12 dB, gliding);
//! - the send is scaled by the decay to the power -0.12 (measured: the stored energy of a longer decay does not
//!   grow in proportion, since the dispersion's burst does not), so the loudness of the return for a steady input
//!   stays within 0.3 dB as the damper moves.
//!
//! Knobs glide (DRIVE, WIDTH and LEVEL in two stages of 15 ms, the cut-offs 30 ms, DECAY 100 ms; the send's
//! filters are state-variable ones whose cut-off is read every sample); the loop's coefficients are re-designed every
//! 32 samples when DECAY moved and run in a straight line from one design to the next: no zipper noise, no click.
//!
//! On a mono channel the unit is one channel: the two pickups fold to their mean (3 dB under one of them: they are
//! decorrelated).
//!
//! Measured (tests/plate_reverb.rs), 48 kHz. RT60 at 1 kHz for DECAY 1, 2.4 and 5 s: 0.88, 2.38 and 4.94 s (the right
//! pickup 0.91, 2.37, 4.92); at DECAY 2.4 it is 3.13 s at 125 Hz, 2.38 s at 1 kHz, 1.33 s at 4 kHz and 0.69 s at
//! 8 kHz (at 1 s: 1.18, 0.88, 0.50; at 5 s: 6.63, 4.94, 2.87). Echo density (Abel and Huang, 1 is Gaussian noise):
//! 0.85 at 2 ms, 0.90 at 10 ms and 0.90 to 1.03 from 20 ms on. The tail from half a second on is noise: the
//! autocorrelation of the whitened tail over lags of 20 to 500 ms is 0.06 at most (white noise of the same length:
//! 0.03) and the periodogram's spread round its local mean is 6.1 to 6.5 dB (Gaussian noise 5.6). The pickups'
//! correlation: 0.02 to 0.05 over the tail, 0.02 through the unit with noise, 0.72 at WIDTH 50 % and 1 at 0; their
//! mono sum is 0.1 to 0.4 dB over one side. Level: noise of -26 dBFS gives -31.8 dBFS at the defaults (-31.6 at 1
//! and 5 s). Floor -81.8 dBFS with the 50 Hz hum at -93.2 dBFS (its fundamental). At 1 kHz and 0 VU the second
//! harmonic is 0.25 % and the third 0.10 %; DRIVE +12 dB: 0.87 % and 1.44 %; 20 dB over 0 VU: 1.4 % and 7.5 %;
//! DRIVE -12 dB: 0.05 % and 0.01 %. LOWCUT at 500 Hz takes 100 Hz 27 dB down, HIGHCUT at 2 kHz takes 8 kHz 25 dB
//! down. The first sound of the wet path comes 8 samples after the click at PREDELAY 0 (the oversampled iron and
//! tube), and PREDELAY adds exactly its milliseconds (480, 2400 and 9600 samples for 10, 50 and 200 ms, +-2). The
//! unit reports no latency: the plate answers, it is not the dry signal's delay. No click on any knob (over 3 kHz
//! of what a move adds: -106 dBFS for DECAY, -103 HIGHCUT, -95 WIDTH, -91 LOWCUT, -81 PREDELAY).
//!
//! State, version 1: parameters `decay` (1 to 5 s, 2.4), `predelay` (0 to 200 ms, 15), `lowcut` (20 to 500 Hz, 80),
//! `highcut` (2 to 20 kHz, 12 kHz), `drive` (-12 to +12 dB, 0), `width` (0 to 100 %, 100), `level` (-40 to +12 dB, 0).
//! The window's live frame: the peak since the last frame of the driver's output and of each pickup's output (linear,
//! full scale 1), three little-endian `f32`.

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Hum, Stage, db};
use lm_dsp::math::SinTable;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "platereverb";
const KEYS: [&str; 7] = ["decay", "predelay", "lowcut", "highcut", "drive", "width", "level"];
const DECAY: usize = 0;
const PREDELAY: usize = 1;
const LOWCUT: usize = 2;
const HIGHCUT: usize = 3;
const DRIVE: usize = 4;
const WIDTH: usize = 5;
const LEVEL: usize = 6;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.platereverb.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:platereverb", 1)
            .param(ParamSpec::new("decay", 1.0, 5.0, 2.4).scale(Scale::Log).unit("s"))
            .param(ParamSpec::new("predelay", 0.0, 200.0, 15.0).unit("ms"))
            .param(ParamSpec::new("lowcut", 20.0, 500.0, 80.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("highcut", 2000.0, 20_000.0, 12_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("drive", -12.0, 12.0, 0.0).unit("dB"))
            .param(ParamSpec::new("width", 0.0, 100.0, 100.0).unit("%"))
            .param(ParamSpec::new("level", -40.0, 12.0, 0.0).unit("dB")),
    ]
}

/// Lines of the network
const N: usize = 16;
/// The loop's coefficients and the filters are re-designed every this many samples
const CONTROL: u32 = 32;
/// The shortest line, ms, and the ratio of the next one (the table is this geometric series, nudged by hand so no
/// two lengths are in a simple ratio)
const LINE_MS: f64 = 14.0;
const LINE_RATIO: f64 = 1.14;
/// How far each line wanders (ms) and how fast (Hz): each its own
const WANDER_MS: [f32; N] =
    [0.31, 0.22, 0.38, 0.16, 0.27, 0.35, 0.19, 0.40, 0.14, 0.29, 0.24, 0.36, 0.18, 0.33, 0.21, 0.26];
const WANDER_HZ: [f32; N] =
    [0.61, 0.83, 0.47, 1.07, 0.71, 0.29, 0.97, 0.37, 1.19, 0.53, 0.89, 0.23, 1.13, 0.43, 0.67, 0.79];
/// The dispersion chains' all-passes: delay (ms) and coefficient, for the left pickup's side and the right's
const CHAIN_L: [(f64, f32); 8] =
    [(1.3, 0.75), (2.7, 0.75), (1.9, 0.75), (3.7, 0.74), (5.9, 0.72), (8.9, 0.70), (12.1, 0.68), (17.3, 0.66)];
const CHAIN_R: [(f64, f32); 8] =
    [(1.7, 0.75), (2.9, 0.75), (2.3, 0.75), (3.1, 0.74), (6.7, 0.72), (9.7, 0.70), (13.3, 0.68), (15.7, 0.66)];
/// How much of each chain's burst goes straight to its pickup
const DIRECT: f32 = 0.6;
/// The decay ratios at 125 Hz and 4 kHz, against the RT60 of the knob (1 kHz)
const RATIO_LOW: f64 = 1.35;
const RATIO_HIGH: f64 = 0.55;
const F_LOW: f64 = 125.0;
const F_MID: f64 = 1000.0;
const F_HIGH: f64 = 4000.0;
/// The bass lift's corner, Hz
const SHELF_HZ: f64 = 160.0;
/// The least loss at DC in a trip round any line, dB (the passivity margin)
const LOSS_FLOOR: f64 = 0.02;
/// The driver's and the pickup amplifier's clipping levels over 0 VU, dB
const DRIVER_HEADROOM: f32 = 20.0;
const PICKUP_HEADROOM: f32 = 16.0;
/// The reference decay of the send's scaling (s), and the scale at it
const REF_DECAY: f32 = 2.4;
const SEND_TRIM: f32 = 1.1;
/// How the send falls as the decay grows: the stored energy of a longer decay is not in proportion (the dispersion's
/// burst does not grow with it), and this keeps the return as loud for a steady input at every setting (measured)
const SEND_EXPONENT: f32 = 0.12;
const HISS: f32 = -82.0;
const HUM: f32 = -90.0;
const MAINS: f32 = 50.0;
const BAND_LOW: f32 = 40.0;
const BAND_HIGH: f32 = 15_500.0;
const MAX_PREDELAY_MS: f32 = 200.0;
/// How fast the pre-delay may move, samples per sample
const PREDELAY_SLEW: f32 = 0.2;
/// How the speed builds (samples per sample, each sample) and how early it brakes (per sample of distance)
const PREDELAY_ACCEL: f32 = 1.0e-4;
const PREDELAY_BRAKE: f32 = 5.0e-4;
const GLIDE_MS: f32 = 30.0;
const DECAY_GLIDE_MS: f32 = 100.0;
/// The send's scale follows the decay at this speed (it is set every `CONTROL` samples: a step there is a click)
const TRIM_GLIDE_MS: f32 = 4.0;

/// A two-pole Butterworth state-variable filter (topology-preserving: a cut-off that moves every sample does not
/// make it click), giving the low-pass and the high-pass of its input
#[derive(Clone, Copy, Default, Debug)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// `g` is `tan(pi hz / rate)`; `(low-pass, high-pass)`
    #[inline]
    fn run(&mut self, x: f32, g: f32) -> (f32, f32) {
        let k = std::f32::consts::SQRT_2;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let (a2, a3) = (g * a1, g * g * a1);
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        (v2, x - k * v1 - v2)
    }
}

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// A Schroeder all-pass: flat in magnitude, its delay a whole number of samples
#[derive(Clone, Debug)]
struct Allpass {
    buf: Vec<f32>,
    at: usize,
    g: f32,
}

impl Allpass {
    fn new(ms: f64, g: f32, rate: f32) -> Self {
        let len = ((ms * 0.001 * f64::from(rate)).round() as usize).max(2);
        Self { buf: vec![0.0; len], at: 0, g }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let v = self.buf[self.at];
        let w = flush(x + self.g * v);
        self.buf[self.at] = w;
        self.at += 1;
        if self.at == self.buf.len() {
            self.at = 0;
        }
        v - self.g * w
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// One line of the network: its memory, read between samples at a position that wanders, and its loop filter
#[derive(Clone, Debug)]
struct Line {
    buf: Vec<f32>,
    at: usize,
    base: f32,
    wander: f32,
    step: f32,
    phase: f32,
    shelf: f32,
    damp: f32,
    /// the loop filter: the shelf's lift, the low-pass's pole, and the gain with the pole's (1 - pole) in it
    lift: f32,
    pole: f32,
    gain: f32,
    /// where the three go in this stretch of `CONTROL` samples, and by how much each sample
    to: [f32; 3],
    ramp: [f32; 3],
}

impl Line {
    fn new(ms: f64, wander_ms: f32, wander_hz: f32, phase: f32, rate: f32) -> Self {
        let base = (ms * 0.001 * f64::from(rate)) as f32;
        let wander = wander_ms * 0.001 * rate;
        let len = (base + wander) as usize + 8;
        Self {
            buf: vec![0.0; len],
            at: 0,
            base,
            wander,
            step: std::f32::consts::TAU * wander_hz / rate,
            phase,
            shelf: 0.0,
            damp: 0.0,
            lift: 0.0,
            pole: 0.0,
            gain: 0.9,
            to: [0.0, 0.0, 0.9],
            ramp: [0.0; 3],
        }
    }

    /// The memory `delay` samples back (at least 2), four-point Lagrange
    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let whole = delay as usize;
        let f = delay - whole as f32;
        let len = self.buf.len();
        let at = |j: usize| {
            let i = self.at + len - j;
            self.buf[if i >= len { i - len } else { i }]
        };
        let (y0, y1, y2, y3) = (at(whole - 1), at(whole), at(whole + 1), at(whole + 2));
        let w0 = -f * (f - 1.0) * (f - 2.0) * (1.0 / 6.0);
        let w1 = (f + 1.0) * (f - 1.0) * (f - 2.0) * 0.5;
        let w2 = -(f + 1.0) * f * (f - 2.0) * 0.5;
        let w3 = (f + 1.0) * f * (f - 1.0) * (1.0 / 6.0);
        w0 * y0 + w1 * y1 + w2 * y2 + w3 * y3
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.shelf = 0.0;
        self.damp = 0.0;
    }
}

/// In place, the 16-point Hadamard transform (unscaled)
#[inline]
fn hadamard(x: &mut [f32; N]) {
    let mut h = 1;
    while h < N {
        let mut i = 0;
        while i < N {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
            i += 2 * h;
        }
        h *= 2;
    }
}

/// A row of the Hadamard matrix: +1 or -1
#[allow(clippy::manual_is_multiple_of)]
const fn sign(row: usize, i: usize) -> f32 {
    if (row & i).count_ones() % 2 == 0 { 1.0 } else { -1.0 }
}

/// The loop filter of a line of `seconds`: `(lift, pole, gain)` for a network whose RT60 at 1 kHz is `rt` seconds, with
/// the decay ratios at 125 Hz and 4 kHz of the unit. The loss of a trip is `A(f) = c - G(f) + L(f)` dB, with `G`
/// the shelf's lift (`20 log |1 + lift S(f)|`), `L` the low-pass's loss; the pole is solved from the high ratio, the
/// lift from the low one, the constant from 1 kHz, and the constant held over what DC needs to stay passive
fn design(seconds: f64, rt: f64, rate: f64, shelf: &Shelf) -> (f32, f32, f32) {
    let a_mid = 60.0 * seconds / rt;
    let a_low = a_mid / RATIO_LOW;
    let a_high = a_mid / RATIO_HIGH;
    let cos = |hz: f64| (std::f64::consts::TAU * hz / rate).cos();
    let lp = |p: f64, c: f64| 10.0 * ((1.0 - 2.0 * p * c + p * p) / ((1.0 - p) * (1.0 - p))).log10();
    let (c_low, c_mid, c_high) = (cos(F_LOW), cos(F_MID), cos(F_HIGH));
    // the pole: the loss between 1 and 4 kHz must grow by `a_high - a_mid`
    let want = a_high - a_mid;
    let diff = |p: f64| lp(p, c_high) - lp(p, c_mid);
    let pole = if diff(0.985) <= want {
        0.985
    } else {
        let (mut lo, mut hi) = (0.0, 0.985);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if diff(mid) < want { lo = mid } else { hi = mid }
        }
        0.5 * (lo + hi)
    };
    // the lift: the shelf's gain at 125 Hz over its gain at 1 kHz must be `a_mid - a_low` over what the low-pass
    // already gives
    let need = (a_mid - a_low) - (lp(pole, c_mid) - lp(pole, c_low));
    let gain_at = |k: f64, s: (f64, f64)| 10.0 * ((1.0 + k * s.0).powi(2) + (k * s.1).powi(2)).log10();
    let lift = if need <= 0.0 || gain_at(4.0, shelf.low) - gain_at(4.0, shelf.mid) <= need {
        if need <= 0.0 { 0.0 } else { 4.0 }
    } else {
        let (mut lo, mut hi) = (0.0, 4.0);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if gain_at(mid, shelf.low) - gain_at(mid, shelf.mid) < need { lo = mid } else { hi = mid }
        }
        0.5 * (lo + hi)
    };
    let mut c = a_mid + gain_at(lift, shelf.mid) - lp(pole, c_mid);
    c = c.max(LOSS_FLOOR + 20.0 * (1.0 + lift).log10());
    let g = 10f64.powf(-c / 20.0);
    (lift as f32, pole as f32, ((1.0 - pole) * g) as f32)
}

/// The shelf's response at 125 Hz and 1 kHz, `(re, im)` (the shelf's one-pole low-pass, DC gain 1)
struct Shelf {
    low: (f64, f64),
    mid: (f64, f64),
    coeff: f32,
}

impl Shelf {
    fn new(rate: f64) -> Self {
        let a = (-std::f64::consts::TAU * SHELF_HZ / rate).exp();
        let at = |hz: f64| {
            let w = std::f64::consts::TAU * hz / rate;
            let den = 1.0 - 2.0 * a * w.cos() + a * a;
            ((1.0 - a) * (1.0 - a * w.cos()) / den, (1.0 - a) * a * w.sin() / den)
        };
        Self { low: at(F_LOW), mid: at(F_MID), coeff: (1.0 - a) as f32 }
    }
}

/// Everything the knobs set, glided
#[derive(Clone, Copy, Debug)]
struct Smooth {
    decay: f32,
    lowcut: f32,
    highcut: f32,
    drive: f32,
    angle: f32,
    level: f32,
}

/// The knobs worked out for a piece
struct Set {
    decay: f32,
    lowcut: f32,
    highcut: f32,
    drive: f32,
    angle: f32,
    level: f32,
    predelay: f32,
}

/// All the sound of the unit: what a rebuilt effect takes over from the old one
struct Path {
    rate: f32,
    glide: f32,
    decay_glide: f32,
    now: Smooth,
    tick: u32,
    /// the decay the loop was last designed for
    designed: f32,
    send: [Svf; 2],
    /// The send filters' corners the tangents were last worked out for, and the tangents
    tan_hz: [f32; 2],
    tan_g: [f32; 2],
    /// the angle WIDTH's sine and cosine were last worked out for, and they
    angle_at: f32,
    angle_sc: (f32, f32),
    /// the first stage of the gains' two-stage glide
    first: Smooth,
    pre_speed: f32,
    pre: Vec<f32>,
    pre_at: usize,
    pre_delay: f32,
    chain: [Vec<Allpass>; 2],
    lines: Vec<Line>,
    shelf: Shelf,
    trim: f32,
    trim_to: f32,
    trim_glide: f32,
    driver: Stage,
    pickup: Stage,
    band: Band,
    hiss: Hiss,
    hum: Hum,
    peaks: [f32; 3],
}

impl Path {
    fn new(rate: f32, seed: u64, init: &Set) -> Self {
        let rated = f64::from(rate);
        let mut lines = Vec::with_capacity(N);
        for i in 0..N {
            let nudge = 1.0 + 0.011 * (((i * 7) % 5) as f64 - 2.0);
            let ms = LINE_MS * LINE_RATIO.powi(i as i32) * nudge;
            let phase = std::f32::consts::TAU * ((i * 5) % N) as f32 / N as f32;
            lines.push(Line::new(ms, WANDER_MS[i], WANDER_HZ[i], phase, rate));
        }
        let chain = |table: &[(f64, f32)]| table.iter().map(|(ms, g)| Allpass::new(*ms, *g, rate)).collect::<Vec<_>>();
        let follow = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        let mut path = Self {
            rate,
            glide: follow(GLIDE_MS),
            decay_glide: follow(DECAY_GLIDE_MS),
            now: Smooth {
                decay: init.decay,
                lowcut: init.lowcut,
                highcut: init.highcut,
                drive: init.drive,
                angle: init.angle,
                level: init.level,
            },
            tick: 0,
            designed: 0.0,
            send: [Svf::default(); 2],
            tan_hz: [f32::NAN; 2],
            tan_g: [0.0; 2],
            angle_at: f32::NAN,
            angle_sc: (0.0, 1.0),
            first: Smooth {
                decay: init.decay,
                lowcut: init.lowcut,
                highcut: init.highcut,
                drive: init.drive,
                angle: init.angle,
                level: init.level,
            },
            pre_speed: 0.0,
            pre: vec![0.0; (MAX_PREDELAY_MS * 0.001 * rate) as usize + 12],
            pre_at: 0,
            pre_delay: init.predelay * rate * 0.001,
            chain: [chain(&CHAIN_L), chain(&CHAIN_R)],
            lines,
            shelf: Shelf::new(rated),
            trim: 1.0,
            trim_to: 1.0,
            trim_glide: follow(TRIM_GLIDE_MS),
            driver: Stage::new(Colour::Transformer, DRIVER_HEADROOM, rate),
            pickup: Stage::new(Colour::Tube, PICKUP_HEADROOM, rate),
            band: Band::new(BAND_LOW, BAND_HIGH, rate),
            hiss: Hiss::new(seed),
            hum: Hum::new(MAINS, rate),
            peaks: [0.0; 3],
        };
        path.redesign();
        path.trim = path.trim_to;
        for line in &mut path.lines {
            [line.lift, line.pole, line.gain] = line.to;
            line.ramp = [0.0; 3];
        }
        path
    }

    fn reset(&mut self) {
        self.send = [Svf::default(); 2];
        self.pre_speed = 0.0;
        self.pre.fill(0.0);
        self.chain.iter_mut().flatten().for_each(Allpass::clear);
        self.lines.iter_mut().for_each(Line::clear);
        self.driver.reset();
        self.pickup.reset();
        self.band.reset();
        self.peaks = [0.0; 3];
    }

    /// The filters and the loop for the glided knobs (every `CONTROL` samples)
    fn redesign(&mut self) {
        let n = self.now;
        let close = |a: f32, b: f32| (a - b).abs() <= 5e-4 * b.abs();
        if !close(n.decay, self.designed) {
            for line in &mut self.lines {
                let seconds = f64::from(line.base) / f64::from(self.rate);
                let (lift, pole, gain) = design(seconds, f64::from(n.decay), f64::from(self.rate), &self.shelf);
                // (from where the last stretch ended, in a straight line: a step here would click)
                [line.lift, line.pole, line.gain] = line.to;
                line.to = [lift, pole, gain];
                line.ramp = [
                    (lift - line.lift) / CONTROL as f32,
                    (pole - line.pole) / CONTROL as f32,
                    (gain - line.gain) / CONTROL as f32,
                ];
            }
            self.trim_to = SEND_TRIM * (REF_DECAY / n.decay).powf(SEND_EXPONENT);
        } else {
            for line in &mut self.lines {
                [line.lift, line.pole, line.gain] = line.to;
                line.ramp = [0.0; 3];
            }
        }
        self.designed = n.decay;
    }

    /// The pre-delay, `delay` samples (at least 1: read between four, Lagrange, so that a move bends the pitch with
    /// no image of it)
    #[inline]
    fn predelay(&mut self, x: f32, delay: f32) -> f32 {
        let len = self.pre.len();
        self.pre[self.pre_at] = x;
        let delay = delay + 1.0;
        let whole = delay as usize;
        let f = delay - whole as f32;
        let at = |j: usize| {
            let i = self.pre_at + len - j;
            self.pre[if i >= len { i - len } else { i }]
        };
        let (y0, y1, y2, y3) = (at(whole - 1), at(whole), at(whole + 1), at(whole + 2));
        let w0 = -f * (f - 1.0) * (f - 2.0) * (1.0 / 6.0);
        let w1 = (f + 1.0) * (f - 1.0) * (f - 2.0) * 0.5;
        let w2 = -(f + 1.0) * f * (f - 2.0) * 0.5;
        let w3 = (f + 1.0) * f * (f - 1.0) * (1.0 / 6.0);
        self.pre_at += 1;
        if self.pre_at == len {
            self.pre_at = 0;
        }
        w0 * y0 + w1 * y1 + w2 * y2 + w3 * y3
    }

    /// One sample of the plate: the send in, the two pickups' raw signals out
    #[inline]
    fn plate(&mut self, x: f32) -> [f32; 2] {
        let sines = SinTable::get();
        let mut dispersed = [0.0f32; 2];
        for (out, chain) in dispersed.iter_mut().zip(&mut self.chain) {
            let mut v = x;
            for a in chain.iter_mut() {
                v = a.run(v);
            }
            *out = v;
        }
        let injected = (dispersed[0] + dispersed[1]) * std::f32::consts::FRAC_1_SQRT_2 * 0.25;
        let mut out = [0.0f32; N];
        for (line, o) in self.lines.iter_mut().zip(out.iter_mut()) {
            let delay = line.base + line.wander * sines.sin_turns(line.phase * (1.0 / std::f32::consts::TAU));
            line.phase += line.step;
            if line.phase > std::f32::consts::TAU {
                line.phase -= std::f32::consts::TAU;
            }
            let v = line.read(delay);
            line.lift += line.ramp[0];
            line.pole += line.ramp[1];
            line.gain += line.ramp[2];
            line.shelf = flush(line.shelf + (v - line.shelf) * self.shelf.coeff);
            let u = v + line.lift * line.shelf;
            line.damp = flush(line.gain * u + line.pole * line.damp);
            *o = line.damp;
        }
        // the pickups: two orthogonal rows of the line outputs
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for (i, o) in out.iter().enumerate() {
            left += sign(3, i) * o;
            right += sign(5, i) * o;
        }
        let pickups = [left * 0.25 + DIRECT * dispersed[0], right * 0.25 + DIRECT * dispersed[1]];
        // the feedback: shuffled, some inverted, mixed, back into the lines with the send
        let mut mixed = [0.0f32; N];
        for (i, m) in mixed.iter_mut().enumerate() {
            let from = (5 * i + 3) % N;
            *m = if (0xb5c3u32 >> from) & 1 == 1 { -out[from] } else { out[from] };
        }
        hadamard(&mut mixed);
        for (i, (line, m)) in self.lines.iter_mut().zip(mixed).enumerate() {
            line.buf[line.at] = flush(m * 0.25 + sign(9, i) * injected);
            line.at += 1;
            if line.at == line.buf.len() {
                line.at = 0;
            }
        }
        pickups
    }

    fn run(&mut self, frames: &mut [[f32; 2]], s: &Set) {
        let (g, dg, g2) = (self.glide, self.decay_glide, self.glide * 2.0);
        let max_delay = self.pre.len() as f32 - 4.0;
        // the driver: the two sides summed, DRIVE, the iron
        for frame in frames.iter_mut() {
            let clean = |v: f32| if v.is_finite() { v.clamp(-16.0, 16.0) } else { 0.0 };
            let mono = 0.5 * (clean(frame[0]) + clean(frame[1]));
            self.first.drive += (s.drive - self.first.drive) * g2;
            self.now.drive += (self.first.drive - self.now.drive) * g2;
            *frame = [mono * self.now.drive, 0.0];
        }
        self.driver.process(frames, 1.0);
        for frame in frames.iter_mut() {
            self.peaks[0] = self.peaks[0].max(frame[0].abs());
            self.now.decay += (s.decay - self.now.decay) * dg;
            self.now.lowcut += (s.lowcut - self.now.lowcut) * g;
            self.now.highcut += (s.highcut - self.now.highcut) * g;
            self.first.angle += (s.angle - self.first.angle) * g2;
            self.now.angle += (self.first.angle - self.now.angle) * g2;
            self.tick += 1;
            if self.tick >= CONTROL {
                self.tick = 0;
                self.redesign();
            }
            // the send: high-pass, low-pass, the delay
            // (the tangents only when the corner has moved)
            let hz = [self.now.lowcut, self.now.highcut];
            for i in 0..2 {
                if hz[i] != self.tan_hz[i] {
                    self.tan_hz[i] = hz[i];
                    self.tan_g[i] = (std::f32::consts::PI * (hz[i] / self.rate).clamp(1e-4, 0.45)).tan();
                }
            }
            let high = self.send[0].run(frame[0], self.tan_g[0]).1;
            let mut x = self.send[1].run(high, self.tan_g[1]).0;
            // the pre-delay moves at a speed that builds up and dies down (a straight slew would kink the sound)
            let target = (s.predelay * self.rate * 0.001).clamp(0.0, max_delay);
            let wanted = ((target - self.pre_delay) * PREDELAY_BRAKE).clamp(-PREDELAY_SLEW, PREDELAY_SLEW);
            self.pre_speed += (wanted - self.pre_speed).clamp(-PREDELAY_ACCEL, PREDELAY_ACCEL);
            self.pre_delay += self.pre_speed;
            self.trim += (self.trim_to - self.trim) * self.trim_glide;
            x = self.predelay(x, self.pre_delay) * self.trim;
            let [l, r] = self.plate(x);
            // the pickups' mid and side, turned by WIDTH
            let (m, d) = ((l + r) * std::f32::consts::FRAC_1_SQRT_2, (l - r) * std::f32::consts::FRAC_1_SQRT_2);
            if self.now.angle != self.angle_at {
                self.angle_at = self.now.angle;
                self.angle_sc = self.now.angle.sin_cos();
            }
            let (sin, cos) = self.angle_sc;
            *frame = [cos * m + sin * d, cos * m - sin * d];
        }
        self.pickup.process(frames, 1.0);
        self.band.process(frames);
        self.hiss.add(frames, HISS);
        self.hum.add(frames, HUM);
        for frame in frames.iter_mut() {
            self.first.level += (s.level - self.first.level) * g2;
            self.now.level += (self.first.level - self.now.level) * g2;
            frame[0] *= self.now.level;
            frame[1] *= self.now.level;
            self.peaks[1] = self.peaks[1].max(frame[0].abs());
            self.peaks[2] = self.peaks[2].max(frame[1].abs());
        }
    }
}

struct PlateReverb {
    knobs: Knobs<7>,
    path: Path,
}

fn set_of(k: &Knobs<7>) -> Set {
    Set {
        decay: k.get(DECAY).clamp(1.0, 5.0),
        predelay: k.get(PREDELAY).clamp(0.0, MAX_PREDELAY_MS),
        lowcut: k.get(LOWCUT).clamp(20.0, 500.0),
        highcut: k.get(HIGHCUT).clamp(2000.0, 20_000.0),
        drive: db(k.get(DRIVE).clamp(-12.0, 12.0)),
        angle: k.get(WIDTH).clamp(0.0, 100.0) * 0.01 * std::f32::consts::FRAC_PI_4,
        level: db(k.get(LEVEL).clamp(-40.0, 12.0)),
    }
}

impl Effect for PlateReverb {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = set_of(&self.knobs);
        self.path.run(frames, &s);
    }

    fn reset(&mut self) {
        self.path.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.path, &mut old.path);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.path.peaks);
        self.path.peaks = [0.0; 3];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x91a7_e5c1u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(PlateReverb { knobs, path: Path::new(rate, seed, &set_of(&knobs)) })
    })
}
