//! Binaural Pan: a mono source placed on the horizontal plane for headphones, by head-related impulse responses. One knob,
//! `pan`, from -36 to +36 steps (each 5 degrees of azimuth, 0 straight ahead, positive to the right); the mono input
//! (the two sides' mean) comes out as two ears' filtered signals.
//!
//! Ported to Rust from CAPS HRTF (LADSPA label `HRTF`, unique id 1787; Tim Goetze, the descriptor's copyright line
//! "GPL, 2004-7", the source's notice "Copyright 2002-7 Tim Goetze", GPL, version 2 or later), distributed under the
//! program's GPL-2.0-or-later. The impulse responses are the original's table (`binaural_pan/table.rs`, a copy of its
//! `elev0.h`), 37 azimuths at elevation 0 and two ears each, as 31-tap IIR filters (a feed-forward `a` on the input,
//! a feedback `b` on the output). The original's recursion is run, sample by sample, in double precision, with the
//! same ring of 32 frames, the taps summed in its order and the same mirror for the negative steps (the right ear
//! takes the left ear's response of the mirrored azimuth, and the other way round).
//!
//! Sample rates. The table's coefficients are fixed numbers, made for one rate, the design rate: [`DESIGN_RATE`] (44.1
//! kHz, taken as the design rate; the table's interaural delay, 32 samples at 90 degrees, fits 44.1 kHz with a head of
//! 9.5 cm and 48 kHz with one of 8.75 cm, and nothing in the source says which). At the reference rate 48 kHz and at
//! the design rate, the unit is the original's recursion itself, bit for bit. At any other rate the unit is rate-true:
//! each of the 74 ear responses (the 37 azimuths, two ears) is the design-rate impulse response (run until it decays
//! 120 dB below its peak) resampled to the session rate, by a Kaiser-windowed sinc interpolation of the continuous
//! response it stands for (the band up to half the design rate; a windowed-sinc lowpass below the session's half rate
//! when it is the lower), and run as a uniform partitioned FIR (blocks of 256 frames, a 512-point real FFT,
//! overlap-save). The FIR's cost: about (length / 256) complex multiply-adds per frame and ear (7 partitions, roughly 1.6k
//! taps, at 96 kHz for the longest of the sampled responses), well under 1% of a core; the bank is about 1 MB, shared
//! by the chains of a build. It is the only path of the unit with a latency: [`BLOCK`] frames (5.3
//! ms at 48 kHz), which `latency()` reports.
//!
//! Signal path: the input's two sides are summed to mono at half gain each (a mono channel's signal is on both sides,
//! so it passes unchanged); each ear is then its response. The original's denormal guard is kept on the recursion: the
//! input carries a constant of 5e-14 that flips its sign at every piece (the original flips it at every host block;
//! the piece grid is the program's, so the sign flips at other places, far below -260 dBFS).
//!
//! A change of `pan` is a crossfade of [`FADE_SECONDS`]: the old response goes on for the fade, under the new one, so
//! there is no step in the sound. On the recursion the original clears the output history when the azimuth changes,
//! and the unit does that for the new response (its transient is under the fade); the old response keeps its history
//! until the fade is over. On the FIR a change takes effect at the block where it falls (at most 256 frames later).
//! The mono channel's pan is at rest (0, straight ahead).
//!
//! State, version 1: parameter `pan` (-36 to 36 steps, 0; stepped). No live frame: the original publishes none.

use std::f64::consts::PI;
use std::sync::Arc;

use lm_base::Result;
use lm_dsp::fft::{Complex, RealFft};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

mod table;

use table::{ELEV0, Ear};

pub const ID: &str = "binauralpan";
const KEYS: [&str; 1] = ["pan"];

/// The rate the table was made for (see the header), and the rates run on the original's recursion itself: the design
/// rate and the reference rate
pub const DESIGN_RATE: u32 = 44_100;
const RECURSION_RATES: [u32; 2] = [44_100, 48_000];

/// The taps of each ear's recursion ring (a power of two, as the original's), and its length of 31 taps
const TAPS: usize = 31;
const RING: usize = 32;
/// The denormal guard of the original (`NOISE_FLOOR`), as a single-precision value
const NOISE_FLOOR: f32 = 0.000_000_000_000_05;
/// The most steps either way, and the number of ear responses (37 azimuths, two ears)
const MAX_STEP: i32 = 36;
const FILTERS: usize = 74;

/// The longest design-rate impulse response computed (samples); the response is cut where it is 120 dB down
const IR_LEN: usize = 2048;
const FLOOR: f64 = 1e-6;
/// The FIR's block: frames per partition and the latency it gives; the FFT is twice that (overlap-save)
pub const BLOCK: usize = 256;
const FFT_LEN: usize = 2 * BLOCK;
const BINS: usize = FFT_LEN / 2 + 1;
/// The half-width of the resampling kernel (design-rate samples), its Kaiser shape, and the crossfade of a step change
const KERNEL_HALF: f64 = 24.0;
const KAISER_BETA: f64 = 8.0;
const FADE_SECONDS: f64 = 0.010;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.binauralpan.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![NodeSchema::new("plugin:binauralpan", 1).param(ParamSpec::new("pan", -36.0, 36.0, 0.0).scale(Scale::Stepped))]
}

/// The table's ear filter of a filter index (entry `f / 2`, its left filter for an even index, its right for an odd)
fn ear(f: usize) -> &'static Ear {
    let entry = &ELEV0[f / 2];
    if f % 2 == 0 { &entry.left } else { &entry.right }
}

/// The filter of a signed step for an ear (0 left, 1 right): a non-negative step hears its entry's left filter on the
/// left ear and its right filter on the right; a negative one takes the mirrored entry, the other way round
fn filter_of(step: i32, ear_index: usize) -> usize {
    let t = step.unsigned_abs() as usize;
    let which = if (step >= 0) == (ear_index == 0) { 0 } else { 1 };
    2 * t + which
}

/// The two ears' filters of a signed step
fn ears(step: i32) -> (&'static Ear, &'static Ear) {
    (ear(filter_of(step, 0)), ear(filter_of(step, 1)))
}

/// The pan's step now: clamped to its range, a non-number as the centre, truncated as the original's `(int)`
fn step_of(knobs: &Knobs<1>) -> i32 {
    let v = knobs.get(0);
    let v = if v.is_finite() { v.clamp(-MAX_STEP as f32, MAX_STEP as f32) } else { 0.0 };
    v as i32
}

// ---- the design-rate impulse responses and their resampling ----------------------------------------------------

/// The impulse response of a filter at the design rate, [`IR_LEN`] samples: the original's recursion run on a unit
/// impulse (`y[n] = a[0] x[n] + sum a[j] x[n-j] + b[j] y[n-j]`, `j` from 1 to 30, in double precision)
fn design_taps(f: usize) -> Vec<f64> {
    let e = ear(f);
    let mut x = vec![0.0f64; IR_LEN];
    let mut y = vec![0.0f64; IR_LEN];
    x[0] = 1.0;
    for n in 0..IR_LEN {
        let mut acc = e.a[0] * x[n];
        for j in 1..TAPS {
            if n < j {
                break;
            }
            acc += e.a[j] * x[n - j] + e.b[j] * y[n - j];
        }
        y[n] = acc;
    }
    y
}

/// The length of a response that is above its floor (120 dB under its peak)
fn meaningful_len(h: &[f64]) -> usize {
    let peak = h.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    h.iter().rposition(|v| v.abs() > peak * FLOOR).map_or(1, |i| i + 1)
}

/// The length of a response of `m` design-rate samples at `rate`, with the kernel's tail
fn resampled_len(m: usize, rate: u32) -> usize {
    ((m as f64 + KERNEL_HALF) * f64::from(rate) / f64::from(DESIGN_RATE)).ceil() as usize
}

fn bessel_i0(x: f64) -> f64 {
    let half = x / 2.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..60 {
        term *= half * half / (k as f64 * k as f64);
        let next = sum + term;
        // The terms fall once k passes x/2: when one no longer moves the sum, none after it can, and the 60 terms
        // add up to the same bits (a 768 kHz build spent 17 s here)
        if next == sum {
            break;
        }
        sum = next;
    }
    sum
}

static KAISER_NORM: std::sync::OnceLock<f64> = std::sync::OnceLock::new();

/// The Kaiser window at `x` in -1..1 (zero beyond)
fn kaiser(x: f64) -> f64 {
    if x.abs() >= 1.0 { 0.0 } else { bessel_i0(KAISER_BETA * (1.0 - x * x).sqrt()) / *KAISER_NORM.get_or_init(|| bessel_i0(KAISER_BETA)) }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 { 1.0 } else { (PI * x).sin() / (PI * x) }
}

/// A design-rate response taken to `rate`, `len` samples: the continuous response the samples stand for (the windowed
/// sinc interpolation, lowpassed at the lower of the two half rates), sampled at the session's rate, with the gain of
/// the design rate's sample (`h_R[n] = (fd / R) sum_k h[k] c sinc(c (fd n / R - k)) kaiser`, `c = min(1, R / fd)`).
/// Its sum is the design response at DC, at every rate.
fn resample(h: &[f64], rate: u32, len: usize) -> Vec<f64> {
    let fd = f64::from(DESIGN_RATE);
    let r = f64::from(rate);
    let c = (r / fd).min(1.0);
    let half = KERNEL_HALF / c;
    (0..len)
        .map(|n| {
            let t = fd * n as f64 / r;
            let lo = (t - half).ceil().max(0.0) as usize;
            let hi = ((t + half).floor() as i64).min(h.len() as i64 - 1);
            let mut s = 0.0;
            if hi >= lo as i64 {
                for (k, hk) in h.iter().enumerate().take(hi as usize + 1).skip(lo) {
                    let u = t - k as f64;
                    s += hk * c * sinc(c * u) * kaiser(u / half);
                }
            }
            s * fd / r
        })
        .collect()
}

/// The impulse response of a step's ear, as the unit runs it, for the tests: the design-rate response at its own rate,
/// and the rate-true resampling at any other (its length: the response's length, and the kernel's tail)
pub fn impulse_response(step: i32, ear_index: usize, rate: u32) -> Vec<f32> {
    let f = filter_of(step, ear_index);
    let design = design_taps(f);
    let m = meaningful_len(&design);
    let len = resampled_len(m, rate);
    if rate == DESIGN_RATE {
        design[..len.min(IR_LEN)].iter().map(|v| *v as f32).collect()
    } else {
        resample(&design, rate, len).iter().map(|v| *v as f32).collect()
    }
}

/// The partitioned spectra of every ear response at a rate, shared by the chains of a build
struct Bank {
    /// The partitions of each response: `parts` blocks of [`BLOCK`] taps, zero-padded to [`FFT_LEN`]
    parts: usize,
    /// `FILTERS` responses, each `parts` spectra of [`BINS`] bins
    spectra: Vec<Complex>,
}

impl Bank {
    fn new(rate: u32) -> Self {
        let designs: Vec<Vec<f64>> = (0..FILTERS).map(design_taps).collect();
        let m = designs.iter().map(|h| meaningful_len(h)).max().unwrap_or(1);
        let len = resampled_len(m, rate);
        let parts = len.div_ceil(BLOCK);
        let mut fft = RealFft::new(FFT_LEN);
        let mut spectra = vec![Complex::ZERO; FILTERS * parts * BINS];
        let mut buf = [0.0f32; FFT_LEN];
        for (f, h) in designs.iter().enumerate() {
            let r = resample(h, rate, len);
            for p in 0..parts {
                buf.fill(0.0);
                for (i, slot) in buf.iter_mut().take(BLOCK).enumerate() {
                    if let Some(v) = r.get(p * BLOCK + i) {
                        *slot = *v as f32;
                    }
                }
                let at = (f * parts + p) * BINS;
                fft.forward(&buf, &mut spectra[at..at + BINS]);
            }
        }
        Self { parts, spectra }
    }
}

// ---- the recursion: the original's, bit for bit at the reference and design rates ------------------------------

/// One ear's IIR over the ring: `y[h] = sum a[j] x[h-j] + sum b[j] y[h-j]`, the taps in the original's order
#[inline]
fn ear_output(e: &Ear, x: &[f64; RING], y: &[f64; RING], h: usize) -> f64 {
    let mut l = x[h] * e.a[0];
    for j in 1..TAPS {
        let z = (h + RING - j) & (RING - 1);
        l += e.a[j] * x[z];
        l += e.b[j] * y[z];
    }
    l
}

/// A response left behind by a step change, still running under the crossfade: its own output history
struct Old {
    left: &'static Ear,
    right: &'static Ear,
    ly: [f64; RING],
    ry: [f64; RING],
}

struct Recursion {
    step: i32,
    left: &'static Ear,
    right: &'static Ear,
    /// The input frames of the ring, and each ear's output history
    x: [f64; RING],
    ly: [f64; RING],
    ry: [f64; RING],
    h: usize,
    /// The denormal guard's constant, flipped at every piece
    normal: f32,
    old: Option<Old>,
    fade_pos: usize,
    fade_len: usize,
}

impl Recursion {
    fn new(step: i32, fade_len: usize) -> Self {
        let (left, right) = ears(step);
        Self {
            step,
            left,
            right,
            x: [0.0; RING],
            ly: [0.0; RING],
            ry: [0.0; RING],
            h: 0,
            normal: NOISE_FLOOR,
            old: None,
            fade_pos: 0,
            fade_len,
        }
    }

    /// A step change: the new response starts with clear histories, the old one goes on under the crossfade
    fn switch(&mut self, step: i32) {
        let (left, right) = ears(step);
        self.old = Some(Old { left: self.left, right: self.right, ly: self.ly, ry: self.ry });
        self.left = left;
        self.right = right;
        self.ly = [0.0; RING];
        self.ry = [0.0; RING];
        self.step = step;
        self.fade_pos = 0;
    }

    /// One frame, with `v` the mono input and the guard
    fn frame(&mut self, v: f32) -> [f64; 2] {
        let h = self.h;
        self.x[h] = f64::from(v);
        let l = ear_output(self.left, &self.x, &self.ly, h);
        let r = ear_output(self.right, &self.x, &self.ry, h);
        self.ly[h] = l;
        self.ry[h] = r;
        let mut out = [l, r];
        if let Some(old) = self.old.as_mut() {
            let pl = ear_output(old.left, &self.x, &old.ly, h);
            let pr = ear_output(old.right, &self.x, &old.ry, h);
            old.ly[h] = pl;
            old.ry[h] = pr;
            let g = ((self.fade_pos + 1) as f64 / self.fade_len as f64).min(1.0);
            out = [(1.0 - g) * pl + g * l, (1.0 - g) * pr + g * r];
            self.fade_pos += 1;
            if self.fade_pos >= self.fade_len {
                self.old = None;
            }
        }
        self.h = (h + 1) & (RING - 1);
        out
    }

    fn reset(&mut self) {
        self.x = [0.0; RING];
        self.ly = [0.0; RING];
        self.ry = [0.0; RING];
        self.h = 0;
        self.old = None;
    }
}

// ---- the FIR: the rate-true responses, uniform partitioned overlap-save ------------------------------------------

#[inline]
fn cmul_add(acc: &mut Complex, a: Complex, b: Complex) {
    acc.re += a.re * b.re - a.im * b.im;
    acc.im += a.re * b.im + a.im * b.re;
}

struct Convolution {
    bank: Arc<Bank>,
    fft: RealFft,
    /// The input: the previous block, then the current one (overlap-save)
    buf: [f32; FFT_LEN],
    fill: usize,
    /// The spectra of the last `parts` input blocks, newest at `head`
    hist: Vec<Complex>,
    head: usize,
    spec: [Complex; BINS],
    acc: [Complex; BINS],
    time: [f32; FFT_LEN],
    /// The step the chain plays, the step the pan asks for (applied at the next block), and the step still fading out
    current: i32,
    target: i32,
    previous: Option<i32>,
    fade_pos: usize,
    fade_len: usize,
    /// The output: a queue of [`BLOCK`] frames (the latency), filled a block at a time
    queue: Vec<[f32; 2]>,
    q_head: usize,
    q_len: usize,
}

impl Convolution {
    fn new(bank: Arc<Bank>, step: i32, fade_len: usize) -> Self {
        let parts = bank.parts;
        let mut c = Self {
            bank,
            fft: RealFft::new(FFT_LEN),
            buf: [0.0; FFT_LEN],
            fill: 0,
            hist: vec![Complex::ZERO; parts * BINS],
            head: 0,
            spec: [Complex::ZERO; BINS],
            acc: [Complex::ZERO; BINS],
            time: [0.0; FFT_LEN],
            current: step,
            target: step,
            previous: None,
            fade_pos: 0,
            fade_len,
            queue: vec![[0.0; 2]; 2 * BLOCK],
            q_head: 0,
            q_len: 0,
        };
        c.reset();
        c
    }

    fn reset(&mut self) {
        self.buf = [0.0; FFT_LEN];
        self.fill = 0;
        self.hist.fill(Complex::ZERO);
        self.head = 0;
        self.previous = None;
        self.fade_pos = 0;
        // the latency: a block of silence ahead of the first output
        self.queue.fill([0.0; 2]);
        self.q_head = 0;
        self.q_len = BLOCK;
    }

    /// The convolution of the input's history with a step's ear response, into `out` (one block)
    fn convolve(&mut self, step: i32, ear_index: usize, out: &mut [f32; BLOCK]) {
        let bank = Arc::clone(&self.bank);
        let parts = bank.parts;
        let base = filter_of(step, ear_index) * parts * BINS;
        self.acc.fill(Complex::ZERO);
        for p in 0..parts {
            let slot = (self.head + parts - p) % parts;
            let x = &self.hist[slot * BINS..(slot + 1) * BINS];
            let h = &bank.spectra[base + p * BINS..base + (p + 1) * BINS];
            for ((acc, a), b) in self.acc.iter_mut().zip(x).zip(h) {
                cmul_add(acc, *a, *b);
            }
        }
        self.fft.inverse(&self.acc, &mut self.time);
        let scale = 1.0 / FFT_LEN as f32;
        for (o, t) in out.iter_mut().zip(&self.time[BLOCK..]) {
            *o = t * scale;
        }
    }

    /// A block of input is complete: its outputs go on the queue, mixed under the crossfade if one is running
    fn block(&mut self) {
        if self.target != self.current {
            self.previous = Some(self.current);
            self.current = self.target;
            self.fade_pos = 0;
        }
        self.fft.forward(&self.buf, &mut self.spec);
        let parts = self.bank.parts;
        self.head = (self.head + 1) % parts;
        let at = self.head * BINS;
        self.hist[at..at + BINS].copy_from_slice(&self.spec);

        let mut now = [[0.0f32; BLOCK]; 2];
        let mut before = [[0.0f32; BLOCK]; 2];
        let current = self.current;
        for (e, out) in now.iter_mut().enumerate() {
            self.convolve(current, e, out);
        }
        if let Some(previous) = self.previous {
            for (e, out) in before.iter_mut().enumerate() {
                self.convolve(previous, e, out);
            }
            for i in 0..BLOCK {
                let g = (((self.fade_pos + i + 1) as f32) / self.fade_len as f32).min(1.0);
                let frame = [(1.0 - g) * before[0][i] + g * now[0][i], (1.0 - g) * before[1][i] + g * now[1][i]];
                self.push(frame);
            }
            self.fade_pos += BLOCK;
            if self.fade_pos >= self.fade_len {
                self.previous = None;
            }
        } else {
            for i in 0..BLOCK {
                self.push([now[0][i], now[1][i]]);
            }
        }
        // the next block's overlap: this block becomes the previous one
        self.buf.copy_within(BLOCK..FFT_LEN, 0);
    }

    fn push(&mut self, frame: [f32; 2]) {
        let at = (self.q_head + self.q_len) % self.queue.len();
        self.queue[at] = frame;
        self.q_len += 1;
    }

    /// One frame: the output that is due (the queue holds the latency), the input taken into the block
    fn frame(&mut self, mid: f32) -> [f32; 2] {
        let out = if self.q_len > 0 {
            let f = self.queue[self.q_head];
            self.q_head = (self.q_head + 1) % self.queue.len();
            self.q_len -= 1;
            f
        } else {
            [0.0; 2]
        };
        self.buf[BLOCK + self.fill] = mid;
        self.fill += 1;
        if self.fill == BLOCK {
            self.block();
            self.fill = 0;
        }
        out
    }
}

// ---- the effect ----------------------------------------------------------------------------------------------------

enum Engine {
    Recursion(Recursion),
    Convolution(Box<Convolution>),
}

struct BinauralPan {
    knobs: Knobs<1>,
    engine: Engine,
}

impl Effect for BinauralPan {
    /// Straight ahead on a mono channel: the pan has no sides to set apart there
    const MONO_REST: &'static [(usize, f32)] = &[(0, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let step = step_of(&self.knobs);
        match &mut self.engine {
            Engine::Recursion(r) => {
                if r.step != step {
                    r.switch(step);
                }
                let normal = r.normal;
                for frame in frames.iter_mut() {
                    let mid = (frame[0] + frame[1]) * 0.5;
                    let [l, rr] = r.frame(mid + normal);
                    frame[0] = l as f32;
                    frame[1] = rr as f32;
                }
                r.normal = -normal;
            }
            Engine::Convolution(c) => {
                c.target = step;
                for frame in frames.iter_mut() {
                    let mid = (frame[0] + frame[1]) * 0.5;
                    *frame = c.frame(mid);
                }
            }
        }
    }

    fn reset(&mut self) {
        match &mut self.engine {
            Engine::Recursion(r) => r.reset(),
            Engine::Convolution(c) => c.reset(),
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the sound goes on where it was (the histories, the crossfade, the bank of the same rate); the knobs stay
        std::mem::swap(&mut self.engine, &mut old.engine);
        true
    }

    fn latency(&self) -> u32 {
        match &self.engine {
            Engine::Recursion(_) => 0,
            Engine::Convolution(_) => BLOCK as u32,
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    let fade_len = ((FADE_SECONDS * f64::from(rate)).round() as usize).max(1);
    let step = step_of(&knobs);
    if RECURSION_RATES.contains(&rate) {
        EffectProcessor::build(cx, || {
            Ok(BinauralPan { knobs, engine: Engine::Recursion(Recursion::new(step, fade_len)) })
        })
    } else {
        // the responses of this rate, made once for the build and shared by its chains (off the audio thread)
        let bank = Arc::new(Bank::new(rate));
        EffectProcessor::build(cx, || {
            Ok(BinauralPan {
                knobs,
                engine: Engine::Convolution(Box::new(Convolution::new(Arc::clone(&bank), step, fade_len))),
            })
        })
    }
}
