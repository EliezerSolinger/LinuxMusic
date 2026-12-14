//! Modulated Filter Lab: four filters that are moved by something, one rack unit with a mode for each. The modes are
//! ported from the LADSPA sets of the legacy program, sample by sample against the compiled originals
//! (tests/filter_lab.rs), in the original's single precision where the original computes in single precision:
//!
//! - AUTOWAH (caps `AutoWah`, Tim Goetze, GPL): a resonant state-variable band-pass whose cutoff follows the input's
//!   envelope (the RMS of its high-passed signal over 64 samples, smoothed at 20 Hz once per 32-sample block). The
//!   twists of the unit (not in the original, off at the defaults so the A/B holds): a DOWN direction (the envelope
//!   pushes the cutoff down), and a tempo-synced LFO (a triangle over a note of the host's tempo, added to the
//!   envelope's push at `wahLfoDepth`). Its phase starts at the host's position where playing starts and then runs on
//!   the samples: the host's tick is rounded at each block, and the audio must not depend on the blocks.
//! - SWEEP I and SWEEP II (caps `SweepVFI`, `SweepVFII`, Tim Goetze, GPL): a resonant ladder (Chamberlin state-variable,
//!   two stages, 2x oversampled) whose cutoff is swept by a Lorenz fractal, `x`, `y` and `z` each with a depth. Sweep II
//!   sweeps the resonance too, by a second fractal. The output is the low-pass or the band-pass (a field).
//! - VCF 303 (cmt `vcf303`, Andy Sloane and David A. Bartold, GPL): a TB-303 style two-pole resonant filter with a
//!   trigger: a rising edge starts an envelope that opens the cutoff and then decays (every 64 samples).
//!
//! The Hermes Filter is a unit of its own (`hermes_filter`).
//!
//! Each side of a stereo channel runs its own copy of the mode (a mono channel is the same copy on both sides), and
//! the algorithms are mono: the stereo pair has no cross-talk. The original's random sources (the Lorenz seeds) are the
//! platform's `rand()`, which is Park-Miller with seed 1 (16807, 282475249 on the reference platform): the port draws
//! from its own Park-Miller generator, one per side, so each side starts as the original does in a fresh process.
//!
//! Block structure: the original's modulated algorithms cut their work into blocks of 32 samples (the caps SweepVF
//! and AutoWah `BLOCK_SIZE`); the port does the same on the absolute sample count, so the result does not depend on
//! the host's blocks. A knob that moves ramps the cutoff and the resonance over 8 blocks (what the original does
//! over one host block of 256 frames, the case of the renderer); the ramp is the same linear one. Every continuous knob
//! of the unit ramps this way (the depths, the rates, the VCF's cutoff, resonance, envelope and decay too), so none
//! jumps at a block's edge.
//!
//! Sample rate (the same in Hz at any rate): the original's envelope push (AutoWah) is in normalised frequency, so
//! at 96 kHz it swept twice as wide in Hz; the port scales it by 48000 / the rate, and the Lorenz fractal's step by
//! the same factor, so that the sweeps run at the same speed in seconds. At 48 kHz both factors are exactly 1, so the
//! A/B is bit for bit the original's. The tests check the response: the 96 kHz gain matches 48 kHz within 0.05 dB up to
//! 3 kHz (the passband and its skirts) and within 1.2 dB up to 15 kHz. Above 3 kHz the deviation is the discrete warping
//! of the original's two-pass loop, which is larger in its stopband (0.3 dB at 8 kHz, about -35 dB; 1.1 dB at 15 kHz,
//! about -40 dB): the 48 kHz response is itself the warped one, so the two rates cannot match there without a
//! rate-dependent correction filter, which is not made here.
//!
//! Departures from the originals (each one stated where it is made):
//! - The denormal dither `normal` of the caps plugins (5e-14, sign flipped every block) is flipped per 32-sample
//!   block in the port; its effect is at -266 dB.
//! - The Park-Miller stream of each side restarts at seed 1 at the build (the original's one stream serves the whole
//!   instance); for a mono channel and for the renderer's single instance the two are the same.
//! - The VCF 303's defaults are musical (0.5, 0.6, 0.5, 0.5); the original's are all zero, a near-silent filter. The
//!   A/B sets every value explicitly.
//!
//! Latency: none (no lookahead in any of the four).
//!
//! State, version 1: parameters `wahFreq` (43 to 933 Hz, log, 92.8), `wahQ` (0.001 to 0.999, 0.25), `wahDepth` (0 to
//! 1, 0.5), `wahLfoDepth` (0 to 1, 0); `sweepFreq` (83 to 3383 Hz, log, 209.7), `sweepQ` (0.001 to 0.999, 0.5),
//! `sweepDepthX`, `sweepDepthY`, `sweepDepthZ` (0 to 1: 0.25, 0.5, 1), `sweepRate` (0.001 to 1, 0.25), `sweepQDepthX`,
//! `sweepQDepthY`, `sweepQDepthZ` (0 to 1: 0.25, 0.5, 1), `sweepQRate` (0.001 to 1, 0.25); `vcfTrigger` (0 or 1, 0),
//! `vcfCutoff`, `vcfResonance`, `vcfEnvMod`, `vcfDecay` (0 to 1; 0.5, 0.6, 0.5, 0.5). Fields: `mode` (`autowah`,
//! `sweep1`, `sweep2`, `vcf303`; `autowah`), `sweepOut` (`lowpass`, `bandpass`; `bandpass`), `wahDirection` (`up`,
//! `down`; `up`), `wahLfoNote` (`whole`, `half`, `quarter`, `eighth`; `quarter`). A change of mode rebuilds the unit
//! (the sound of the old mode is not carried over); the other fields keep the sound.
//!
//! The window's live frame: the cutoff in Hz (AutoWah's and the sweeps' filter frequency; the VCF 303's cutoff from its
//! envelope), the envelope's level 0 to 1 (AutoWah's and VCF 303's; 0 elsewhere), and the output's peak of the left and
//! the right side, four little-endian `f32`.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s, raise_peaks};

pub const ID: &str = "filterlab";

/// The block of the modulated algorithms (the caps' `BLOCK_SIZE`), the engine's grid
const BLOCK: u64 = 32;
/// The renormalising constant of the caps plugins (`NOISE_FLOOR`)
const NORMAL: f32 = 0.000_000_000_000_05;
/// The ramp of a moved knob, in blocks (the original's one host block of 256 frames)
const RAMP_BLOCKS: u32 = 8;

// The parameters, in the schema's order
const WAH_FREQ: usize = 0;
const WAH_Q: usize = 1;
const WAH_DEPTH: usize = 2;
const WAH_LFO_DEPTH: usize = 3;
const SWEEP_FREQ: usize = 4;
const SWEEP_Q: usize = 5;
const SWEEP_DEPTH: [usize; 3] = [6, 7, 8];
const SWEEP_RATE: usize = 9;
const SWEEP_Q_DEPTH: [usize; 3] = [10, 11, 12];
const SWEEP_Q_RATE: usize = 13;
const VCF_TRIGGER: usize = 14;
const VCF_CUTOFF: usize = 15;
const VCF_RESONANCE: usize = 16;
const VCF_ENV_MOD: usize = 17;
const VCF_DECAY: usize = 18;

const KEYS: [&str; 19] = [
    "wahFreq",
    "wahQ",
    "wahDepth",
    "wahLfoDepth",
    "sweepFreq",
    "sweepQ",
    "sweepDepthX",
    "sweepDepthY",
    "sweepDepthZ",
    "sweepRate",
    "sweepQDepthX",
    "sweepQDepthY",
    "sweepQDepthZ",
    "sweepQRate",
    "vcfTrigger",
    "vcfCutoff",
    "vcfResonance",
    "vcfEnvMod",
    "vcfDecay",
];

/// The five algorithms
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    AutoWah,
    Sweep1,
    Sweep2,
    Vcf303,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::AutoWah, Mode::Sweep1, Mode::Sweep2, Mode::Vcf303];

    pub fn key(self) -> &'static str {
        match self {
            Mode::AutoWah => "autowah",
            Mode::Sweep1 => "sweep1",
            Mode::Sweep2 => "sweep2",
            Mode::Vcf303 => "vcf303",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 4] = ["autowah", "sweep1", "sweep2", "vcf303"];
const SWEEP_OUT_KEYS: [&str; 2] = ["lowpass", "bandpass"];
const WAH_DIRECTION_KEYS: [&str; 2] = ["up", "down"];
const WAH_NOTE_KEYS: [&str; 4] = ["whole", "half", "quarter", "eighth"];

fn key_index(keys: &[&str], key: &str) -> Option<u8> {
    keys.iter().position(|k| *k == key).map(|i| i as u8)
}

/// The choice fields other than the mode, as the original's numbers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fields {
    /// 0 low-pass, 1 band-pass
    sweep_out: u8,
    /// AutoWah's twists: the envelope pushes the cutoff down; the tempo LFO's note (0 whole, 1 half, 2 quarter, 3 eighth)
    wah_down: bool,
    wah_note: u8,
}

/// What a block reads: the knobs, the fields, the rate
struct Ctx<'a> {
    knobs: &'a Knobs<19>,
    fields: &'a Fields,
    rate: u32,
    /// The host's position in quarter notes at the start of the block
    beats: f64,
}

/// A parameter that moves: its value goes to the target over `RAMP_BLOCKS` blocks, linearly, from where it is. The
/// value a block uses is the one at its start (the original's `f`, `Q` of one host block)
#[derive(Clone, Copy, Debug)]
struct Ramp {
    value: f32,
    target: f32,
    step: f64,
    left: u32,
}

impl Ramp {
    fn new(value: f32) -> Self {
        Self { value, target: value, step: 0.0, left: 0 }
    }

    /// A new target: a ramp starts from the value now, if the target moved
    fn begin(&mut self, target: f32) {
        if target != self.target {
            self.target = target;
            self.step = (f64::from(target) - f64::from(self.value)) * (1.0 / f64::from(RAMP_BLOCKS));
            self.left = RAMP_BLOCKS;
        }
    }

    /// The value of this block; then the ramp moves on
    fn take(&mut self) -> f32 {
        let v = self.value;
        if self.left > 0 {
            self.left -= 1;
            self.value = if self.left == 0 { self.target } else { (f64::from(self.value) + self.step) as f32 };
        }
        v
    }
}

/// The Park-Miller generator (seed 1): the reference platform's `rand()`
#[derive(Clone, Copy, Debug)]
struct Park(u64);

impl Park {
    fn new() -> Self {
        Park(1)
    }

    /// The next `rand()` value, 1 to 2147483646
    fn next(&mut self) -> u32 {
        self.0 = self.0 * 16807 % 2_147_483_647;
        self.0 as u32
    }

    /// The original's `frandom()`: a float from 0 to 1
    fn frandom(&mut self) -> f32 {
        self.next() as f32 / 2_147_483_647f32
    }
}

/// The biquad of the caps' `BiQuad`: feed-forward `a`, feedback `b`, the history in two halves
#[derive(Clone, Copy, Default, Debug)]
struct Biquad {
    a: [f32; 3],
    b: [f32; 3],
    h: usize,
    x: [f32; 2],
    y: [f32; 2],
}

impl Biquad {
    fn process(&mut self, s: f32) -> f32 {
        let mut z = self.h;
        let mut r = s * self.a[0];
        r += self.a[1] * self.x[z];
        r += self.b[1] * self.y[z];
        z ^= 1;
        r += self.a[2] * self.x[z];
        r += self.b[2] * self.y[z];
        self.y[z] = r;
        self.x[z] = s;
        self.h = z;
        r
    }

    fn reset(&mut self) {
        self.h = 0;
        self.x = [0.0; 2];
        self.y = [0.0; 2];
    }
}

/// The RBJ low-pass of the caps' `DSP::RBJ::LP`, as direct form I coefficients (the constructor computes in double)
fn rbj_lp(f: f64, q: f64) -> ([f32; 3], [f32; 3]) {
    let w = 2.0 * std::f64::consts::PI * f;
    let sin = w.sin();
    let cos = w.cos();
    let alpha = sin / (2.0 * q);
    let b = [(1.0 - cos) * 0.5, 1.0 - cos, (1.0 - cos) * 0.5];
    let a = [1.0 + alpha, -2.0 * cos, 1.0 - alpha];
    let a0i = 1.0 / a[0];
    let ca = [(b[0] * a0i) as f32, (b[1] * a0i) as f32, (b[2] * a0i) as f32];
    let cb = [0.0, (-a[1] * a0i) as f32, (-a[2] * a0i) as f32];
    (ca, cb)
}

/// The caps' `DSP::RMS` over 64 squared samples; the sum is double, as in the original
#[derive(Clone, Copy, Debug)]
struct Rms {
    buffer: [f32; 64],
    write: usize,
    sum: f64,
}

impl Rms {
    fn new() -> Self {
        Self { buffer: [0.0; 64], write: 0, sum: 0.0 }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    /// The caution of the original: the squared sample goes in
    fn store(&mut self, x: f32) {
        self.sum -= f64::from(self.buffer[self.write]);
        self.buffer[self.write] = x;
        self.sum += f64::from(x);
        self.write = (self.write + 1) & 63;
    }

    fn rms(&self) -> f32 {
        ((self.sum.abs()) / 64.0).sqrt() as f32
    }
}

/// The caps' `DSP::OnePoleHP`: y = a0 x + a1 x1 + b1 y1
#[derive(Clone, Copy, Debug, Default)]
struct OnePoleHp {
    a0: f32,
    a1: f32,
    b1: f32,
    x1: f32,
    y1: f32,
}

impl OnePoleHp {
    fn new(fc: f64) -> Self {
        let d = (-2.0 * std::f64::consts::PI * fc).exp();
        Self { a0: ((1.0 + d) / 2.0) as f32, a1: ((1.0 + d) / -2.0) as f32, b1: d as f32, x1: 0.0, y1: 0.0 }
    }

    fn process(&mut self, x: f32) -> f32 {
        self.y1 = self.a0 * x + self.a1 * self.x1 + self.b1 * self.y1;
        self.x1 = x;
        self.y1
    }

    fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// The caps' `StackedSVF<1, 2>` (one Chamberlin stage, two passes, the double-sampled loop), for the sweeps and the
/// wah: the low-pass or the band-pass comes out
#[derive(Clone, Copy, Debug, Default)]
struct CapsSvf {
    lo: f32,
    band: f32,
    hi: f32,
    f: f32,
    q: f32,
    qnorm: f32,
    band_out: bool,
}

impl CapsSvf {
    fn reset(&mut self) {
        self.lo = 0.0;
        self.band = 0.0;
        self.hi = 0.0;
    }

    /// The original's `set_f_Q` with its double arithmetic and its single-precision members
    fn set_f_q(&mut self, fc: f64, q_in: f64) {
        self.f = 0.25f64.min(2.0 * (std::f64::consts::PI * fc / 2.0).sin()) as f32;
        self.q = (2.0 * (q_in.powf(0.1) * std::f64::consts::PI * 0.5).cos()) as f32;
        let limit = 2.0f64.min(f64::from(2.0f32 / self.f) - f64::from(self.f) * 0.5);
        self.q = if f64::from(self.q) < limit { self.q } else { limit as f32 };
        self.qnorm = ((f64::from(self.q.abs())) / 2.0 + 0.001).sqrt() as f32;
    }

    fn process(&mut self, x: f32) -> f32 {
        let mut x = self.qnorm * x;
        for _ in 0..2 {
            self.hi = x - self.lo - self.q * self.band;
            self.band += self.f * self.hi;
            self.lo += self.f * self.band;
            x = 0.0;
        }
        if self.band_out { self.band } else { self.lo }
    }
}

/// The Lorenz fractal of the caps' `DSP::Lorenz`: double state, two alternating slots
#[derive(Clone, Copy, Debug)]
struct Lorenz {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    /// the Euler steps per block (more than one below 48 kHz, so that each step is the original's size)
    n: u32,
    i: usize,
}

impl Lorenz {
    /// The original's `init()`: one `frandom()` for the start, then 10000 steps at h = 0.001
    fn new(rng: &mut Park) -> Self {
        let x0 = 0.1 + 0.0 - f64::from(rng.frandom()) * 0.1;
        let mut l = Self { x: [x0, 0.0], y: [0.0, 0.0], z: [0.0, 0.0], h: 0.001, n: 1, i: 0 };
        for _ in 0..10000 {
            l.step();
        }
        l
    }

    /// The steps of a block: the knob's rate, at 48 kHz; `k` is 48000 / the sample rate, so that the fractal moves at
    /// the same speed in seconds at any rate (its block is 32 samples, whatever the rate). Below 48 kHz the scaled step
    /// is split into `ceil(k)` Euler steps, none bigger than the original's: one bigger step diverges on the fractal
    /// (at 16 kHz the cutoff then sat at the filter's limit and the output rose 40 dB)
    fn set_rate(&mut self, r: f32, k: f64) {
        let n = k.ceil().max(1.0);
        self.n = n as u32;
        self.h = 0.0000001f64.max((f64::from(r) * 0.015) * k / n);
    }

    fn step(&mut self) {
        for _ in 0..self.n {
            self.euler();
        }
    }

    fn euler(&mut self) {
        let i = self.i;
        let j = i ^ 1;
        self.x[j] = self.x[i] + self.h * 10.0 * (self.y[i] - self.x[i]);
        self.y[j] = self.y[i] + self.h * (self.x[i] * (28.0 - self.z[i]) - self.y[i]);
        self.z[j] = self.z[i] + self.h * (self.x[i] * self.y[i] - (8.0 / 3.0) * self.z[i]);
        self.i = j;
    }

    fn get_x(&self) -> f64 {
        0.024 * (self.x[self.i] - 0.172)
    }

    fn get_y(&self) -> f64 {
        0.018 * (self.y[self.i] - 0.172)
    }

    fn get_z(&self) -> f64 {
        0.019 * (self.z[self.i] - 25.43)
    }
}

/// AutoWah: the envelope of the input (high-passed at 250 Hz, RMS over 64 samples, smoothed by a 20 Hz low-pass per
/// block) moves a resonant band-pass
#[derive(Clone, Copy, Debug)]
struct Wah {
    svf: CapsSvf,
    rms: Rms,
    smooth: Biquad,
    hp: OnePoleHp,
    f: Ramp,
    q: Ramp,
    depth: Ramp,
    lfo: Ramp,
    normal: f32,
    cur_normal: f32,
    envelope: f32,
}

impl Wah {
    fn new(k: &Knobs<19>, rate: u32) -> Self {
        let fs = f64::from(rate);
        let (a, b) = rbj_lp(20.0 * 32.0 / fs, 0.6);
        let mut svf = CapsSvf { band_out: true, ..CapsSvf::default() };
        let f0 = (f64::from(k.get(WAH_FREQ)) / fs) as f32;
        svf.set_f_q(f64::from(f0), f64::from(k.get(WAH_Q)));
        Self {
            svf,
            rms: Rms::new(),
            smooth: Biquad { a, b, ..Biquad::default() },
            hp: OnePoleHp::new(250.0 / fs),
            f: Ramp::new(f0),
            q: Ramp::new(k.get(WAH_Q)),
            depth: Ramp::new(k.get(WAH_DEPTH)),
            lfo: Ramp::new(k.get(WAH_LFO_DEPTH)),
            normal: NORMAL,
            cur_normal: NORMAL,
            envelope: 0.0,
        }
    }

    fn block(&mut self, cx: &Ctx<'_>) {
        let fs = f64::from(cx.rate);
        self.f.begin((f64::from(cx.knobs.get(WAH_FREQ)) / fs) as f32);
        self.q.begin(cx.knobs.get(WAH_Q));
        self.depth.begin(cx.knobs.get(WAH_DEPTH));
        self.lfo.begin(cx.knobs.get(WAH_LFO_DEPTH));
        let f = self.f.take();
        let q = self.q.take();
        self.cur_normal = self.normal;
        self.normal = -self.normal;
        let depth = self.depth.take();
        let mut m = self.rms.rms();
        m = self.smooth.process(m + self.cur_normal);
        // (the push is in normalised frequency: scaled by 48000 / the rate, so that it is the same in Hz at any rate)
        let k = 48000.0 / fs;
        m = (f64::from(m) * (f64::from(depth) * 0.08) * k) as f32;
        if cx.fields.wah_down {
            m = -m;
        }
        let lfo_depth = self.lfo.take();
        if lfo_depth != 0.0 {
            // a triangle from -1 to 1 over the note, locked to the host's beats
            let period = [4.0, 2.0, 1.0, 0.5][usize::from(cx.fields.wah_note)];
            // (the phase is quantised to a millionth of a cycle: the host's tick differs in its last bits from one
            // piece to the next, and the audio must not)
            let p = ((cx.beats / period).rem_euclid(1.0) * 1e6).round() / 1e6;
            let tri = 2.0 * (2.0 * p - 1.0).abs() - 1.0;
            m += (f64::from(lfo_depth) * 0.08 * tri * k) as f32;
        }
        self.envelope = m;
        let y = f + m;
        let fc = if 0.001 > f64::from(y) { 0.001 } else { f64::from(y) };
        self.svf.set_f_q(fc, f64::from(q));
    }

    fn sample(&mut self, x: f32) -> f32 {
        let xs = x + self.cur_normal;
        let out = 2.0 * self.svf.process(xs);
        let h = self.hp.process(xs);
        self.rms.store(h * h);
        out
    }

    fn reset(&mut self) {
        self.svf.reset();
        self.rms.reset();
        self.smooth.reset();
        self.hp.reset();
    }
}

/// The two sweeps: the cutoff follows a Lorenz fractal (x, y, z, each with its depth), and in the second, the Q follows
/// another one
#[derive(Clone, Copy, Debug)]
struct Sweep {
    second: bool,
    svf: CapsSvf,
    lorenz1: Lorenz,
    lorenz2: Lorenz,
    f: Ramp,
    q: Ramp,
    depth: [Ramp; 3],
    rate: Ramp,
    q_depth: [Ramp; 3],
    q_rate: Ramp,
    normal: f32,
    cur_normal: f32,
}

impl Sweep {
    fn new(k: &Knobs<19>, rate: u32, second: bool) -> Self {
        let fs = f64::from(rate);
        let mut rng = Park::new();
        let lorenz1 = Lorenz::new(&mut rng);
        // (the second fractal's start comes next in the original's single stream)
        let lorenz2 = Lorenz::new(&mut rng);
        let f0 = (f64::from(k.get(SWEEP_FREQ)) / fs) as f32;
        let mut svf = CapsSvf::default();
        svf.set_f_q(f64::from(f0), f64::from(k.get(SWEEP_Q)));
        Self {
            second,
            svf,
            lorenz1,
            lorenz2,
            f: Ramp::new(f0),
            q: Ramp::new(k.get(SWEEP_Q)),
            depth: SWEEP_DEPTH.map(|i| Ramp::new(k.get(i))),
            rate: Ramp::new(k.get(SWEEP_RATE)),
            q_depth: SWEEP_Q_DEPTH.map(|i| Ramp::new(k.get(i))),
            q_rate: Ramp::new(k.get(SWEEP_Q_RATE)),
            normal: NORMAL,
            cur_normal: NORMAL,
        }
    }

    fn block(&mut self, cx: &Ctx<'_>) {
        let fs = f64::from(cx.rate);
        self.f.begin((f64::from(cx.knobs.get(SWEEP_FREQ)) / fs) as f32);
        self.q.begin(cx.knobs.get(SWEEP_Q));
        for (r, i) in self.depth.iter_mut().zip(SWEEP_DEPTH) {
            r.begin(cx.knobs.get(i));
        }
        self.rate.begin(cx.knobs.get(SWEEP_RATE));
        for (r, i) in self.q_depth.iter_mut().zip(SWEEP_Q_DEPTH) {
            r.begin(cx.knobs.get(i));
        }
        self.q_rate.begin(cx.knobs.get(SWEEP_Q_RATE));
        self.svf.band_out = cx.fields.sweep_out == 1;
        self.cur_normal = self.normal;
        self.normal = -self.normal;
        let f = self.f.take();
        let q = self.q.take();

        let k = 48000.0 / fs;
        self.lorenz1.set_rate(self.rate.take(), k);
        self.lorenz1.step();
        let [dx, dy, dz] = self.depth.each_mut().map(Ramp::take);
        let mut m1 = f64::from(dx) * self.lorenz1.get_x()
            + f64::from(dy) * self.lorenz1.get_y()
            + f64::from(dz) * self.lorenz1.get_z();
        let scale1 = dx + dy + dz;
        m1 *= f64::from(scale1 * f);
        let fc = {
            let v = f64::from(f) + m1;
            if 0.001 > v { 0.001 } else { v }
        };
        if !self.second {
            self.svf.set_f_q(fc, f64::from(q));
        } else {
            self.lorenz2.set_rate(self.q_rate.take(), k);
            self.lorenz2.step();
            let [qx, qy, qz] = self.q_depth.each_mut().map(Ramp::take);
            let m2 = f64::from(qx) * self.lorenz2.get_x()
                + f64::from(qy) * self.lorenz2.get_y()
                + f64::from(qz) * self.lorenz2.get_z();
            let scale2 = qx + qy + qz;
            let mut qq = f64::from(q) + (m2 * f64::from(scale2) * f64::from(q));
            qq = 0.96f64.min(qq.max(0.0));
            self.svf.set_f_q(fc, qq);
        }
    }

    fn sample(&mut self, x: f32) -> f32 {
        self.svf.process(x + self.cur_normal)
    }

    fn reset(&mut self) {
        self.svf.reset();
    }
}

/// The VCF 303: the trigger's envelope on the cutoff, the two-pole resonant loop recomputed every 64 samples
#[derive(Clone, Copy, Debug)]
struct Vcf {
    cutoff: Ramp,
    res_knob: Ramp,
    env: Ramp,
    decay_knob: Ramp,
    d1: f32,
    d2: f32,
    c0: f32,
    c0_peak: f32,
    last_trigger: bool,
    envpos: u32,
    a: f32,
    b: f32,
    c: f32,
    e0: f32,
    decay: f32,
    resonance: f32,
    rate: f32,
}

impl Vcf {
    fn new(k: &Knobs<19>, rate: u32) -> Self {
        Self {
            cutoff: Ramp::new(k.get(VCF_CUTOFF)),
            res_knob: Ramp::new(k.get(VCF_RESONANCE)),
            env: Ramp::new(k.get(VCF_ENV_MOD)),
            decay_knob: Ramp::new(k.get(VCF_DECAY)),
            d1: 0.0,
            d2: 0.0,
            c0: 0.0,
            c0_peak: 0.0,
            last_trigger: false,
            envpos: 0,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            e0: 0.0,
            decay: 0.0,
            resonance: 0.0,
            rate: rate as f32,
        }
    }

    fn block(&mut self, cx: &Ctx<'_>) {
        self.env.begin(cx.knobs.get(VCF_ENV_MOD));
        self.cutoff.begin(cx.knobs.get(VCF_CUTOFF));
        self.res_knob.begin(cx.knobs.get(VCF_RESONANCE));
        self.decay_knob.begin(cx.knobs.get(VCF_DECAY));
        let env = f64::from(self.env.take());
        let cut = f64::from(self.cutoff.take());
        let res = f64::from(self.res_knob.take());
        let decay_knob = self.decay_knob.take();
        let sr = f64::from(self.rate);
        let e0 = (5.613 - 0.8 * env + 2.1553 * cut - 0.7696 * (1.0 - res)).exp() as f32;
        self.e0 = (f64::from(e0) * (std::f64::consts::PI / sr)) as f32;
        let trigger = cx.knobs.get(VCF_TRIGGER) > 0.0;
        if trigger && !self.last_trigger {
            let e1 = (6.109 + 1.5876 * env + 2.1553 * cut - 1.2 * (1.0 - res)).exp() as f32;
            let e1 = (f64::from(e1) * (std::f64::consts::PI / sr)) as f32;
            self.c0 = e1 - self.e0;
            self.c0_peak = self.c0;
        }
        self.last_trigger = trigger;

        let mut d = (0.2 + 2.3 * f64::from(decay_knob)) as f32;
        d *= self.rate;
        d = 0.1f64.powf(1.0 / f64::from(d)) as f32;
        self.decay = f64::from(d).powf(64.0) as f32;
        self.resonance = (-1.20 + 3.455 * res).exp() as f32;
        self.recalc();
    }

    fn recalc(&mut self) {
        let whopping = self.e0 + self.c0;
        let k = (f64::from(-whopping / self.resonance)).exp() as f32;
        self.a = (2.0 * (2.0 * f64::from(whopping)).cos() * f64::from(k)) as f32;
        self.b = -k * k;
        self.c = ((1.0 - f64::from(self.a) - f64::from(self.b)) * 0.2) as f32;
    }

    fn sample(&mut self, x: f32) -> f32 {
        let s = self.a * self.d1 + self.b * self.d2 + self.c * x;
        self.d2 = self.d1;
        self.d1 = s;
        self.envpos += 1;
        if self.envpos >= 64 {
            self.envpos = 0;
            self.c0 *= self.decay;
            self.recalc();
        }
        s
    }

    fn envelope(&self) -> f32 {
        if self.c0_peak > 0.0 { (self.c0 / self.c0_peak).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn reset(&mut self) {
        self.d1 = 0.0;
        self.d2 = 0.0;
        self.c0 = 0.0;
        self.last_trigger = false;
        self.envpos = 0;
    }
}

/// One side's algorithm
enum Engine {
    Wah(Wah),
    Sweep(Sweep),
    Vcf(Vcf),
}

impl Engine {
    fn new(mode: Mode, k: &Knobs<19>, rate: u32) -> Self {
        match mode {
            Mode::AutoWah => Engine::Wah(Wah::new(k, rate)),
            Mode::Sweep1 => Engine::Sweep(Sweep::new(k, rate, false)),
            Mode::Sweep2 => Engine::Sweep(Sweep::new(k, rate, true)),
            Mode::Vcf303 => Engine::Vcf(Vcf::new(k, rate)),
        }
    }

    fn block(&mut self, cx: &Ctx<'_>) {
        match self {
            Engine::Wah(e) => e.block(cx),
            Engine::Sweep(e) => e.block(cx),
            Engine::Vcf(e) => e.block(cx),
        }
    }

    fn sample(&mut self, x: f32) -> f32 {
        match self {
            Engine::Wah(e) => e.sample(x),
            Engine::Sweep(e) => e.sample(x),
            Engine::Vcf(e) => e.sample(x),
        }
    }

    fn reset(&mut self) {
        match self {
            Engine::Wah(e) => e.reset(),
            Engine::Sweep(e) => e.reset(),
            Engine::Vcf(e) => e.reset(),
        }
    }

    /// The live frame's cutoff (Hz) and envelope level
    fn live(&self, rate: u32) -> (f32, f32) {
        let fs = rate as f32;
        match self {
            Engine::Wah(e) => (e.svf.f * fs, e.envelope.clamp(0.0, 1.0)),
            Engine::Sweep(e) => (e.svf.f * fs, 0.0),
            Engine::Vcf(e) => {
                (((e.e0 + e.c0) as f64 * f64::from(fs) / (2.0 * std::f64::consts::PI)) as f32, e.envelope())
            }
        }
    }
}

struct FilterLab {
    mode: Mode,
    fields: Fields,
    knobs: Knobs<19>,
    rate: u32,
    /// The host's position in quarter notes (from the tick where playing starts, then on the samples), the tempo and
    /// whether the transport plays
    beats: f64,
    bpm: f64,
    playing: bool,
    /// Samples into the current block
    phase: u64,
    sides: [Engine; 2],
    peaks: [f32; 2],
    live: (f32, f32),
}

impl FilterLab {
    fn new(mode: Mode, fields: Fields, knobs: Knobs<19>, rate: u32) -> Self {
        let sides = [Engine::new(mode, &knobs, rate), Engine::new(mode, &knobs, rate)];
        Self {
            mode,
            fields,
            knobs,
            rate,
            beats: 0.0,
            bpm: 120.0,
            playing: false,
            phase: 0,
            sides,
            peaks: [0.0; 2],
            live: (0.0, 0.0),
        }
    }
}

impl Effect for FilterLab {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn transport(&mut self, t: &Transport) {
        // The beat position is taken from the host's tick where playing starts, and then runs on the samples (the
        // host's tick is rounded at each block's start, and the audio must not depend on the blocks)
        if t.playing && !self.playing {
            self.beats = t.tick / f64::from(t.ppq.max(1));
        }
        self.playing = t.playing;
        self.bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let FilterLab { fields, knobs, rate, beats, bpm, playing, phase, sides, peaks, live, .. } = self;
        let per_frame = if *playing { *bpm / (60.0 * f64::from(*rate)) } else { 0.0 };
        for frame in frames.iter_mut() {
            if *phase == 0 {
                let cx = Ctx { knobs, fields, rate: *rate, beats: *beats };
                for side in sides.iter_mut() {
                    side.block(&cx);
                }
                *live = sides[0].live(*rate);
            }
            frame[0] = sides[0].sample(frame[0]);
            frame[1] = sides[1].sample(frame[1]);
            *phase = (*phase + 1) % BLOCK;
            *beats += per_frame;
        }
        raise_peaks(peaks, frames);
    }

    fn reset(&mut self) {
        for side in &mut self.sides {
            side.reset();
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode {
            return false;
        }
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.phase = old.phase;
        self.live = old.live;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.live.0, self.live.1, self.peaks[0], self.peaks[1]]);
        self.peaks = [0.0; 2];
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.filterlab.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    // (a change of mode is a different algorithm: the unit is rebuilt and the old sound is not carried over)
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:filterlab", 1)
            .param(ParamSpec::new("wahFreq", 43.0, 933.0, 92.8051).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("wahQ", 0.001, 0.999, 0.2505))
            .param(ParamSpec::new("wahDepth", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("wahLfoDepth", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("sweepFreq", 83.0, 3383.0, 209.717).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("sweepQ", 0.001, 0.999, 0.5))
            .param(ParamSpec::new("sweepDepthX", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("sweepDepthY", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("sweepDepthZ", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("sweepRate", 0.001, 1.0, 0.25075))
            .param(ParamSpec::new("sweepQDepthX", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("sweepQDepthY", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("sweepQDepthZ", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("sweepQRate", 0.001, 1.0, 0.25075))
            .param(ParamSpec::new("vcfTrigger", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("vcfCutoff", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("vcfResonance", 0.0, 1.0, 0.6))
            .param(ParamSpec::new("vcfEnvMod", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("vcfDecay", 0.0, 1.0, 0.5))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::AutoWah.key()))
            .field(FieldSpec::choice("sweepOut", &SWEEP_OUT_KEYS, "bandpass"))
            .field(FieldSpec::choice("wahDirection", &WAH_DIRECTION_KEYS, "up"))
            .field(FieldSpec::choice("wahLfoNote", &WAH_NOTE_KEYS, "quarter")),
    ]
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let fields = Fields {
        sweep_out: view.choice("sweepOut", |k| key_index(&SWEEP_OUT_KEYS, k))?,
        wah_down: view.choice("wahDirection", |k| key_index(&WAH_DIRECTION_KEYS, k))? == 1,
        wah_note: view.choice("wahLfoNote", |k| key_index(&WAH_NOTE_KEYS, k))?,
    };
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(FilterLab::new(mode, fields, knobs, rate)))
}
