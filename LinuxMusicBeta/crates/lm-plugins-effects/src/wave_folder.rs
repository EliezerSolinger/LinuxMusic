//! Wave Folder and Fracture: nine waveshapers of the LADSPA sets in one rack unit, each a mode of its own. The unit (its
//! rack face: an 80s industrial fuzz box in a studio rack) has the nine algorithms ported from their C and C++ sources,
//! sample by sample against the compiled originals (tests/wave_folder.rs):
//!
//! - FOLDOVER (swh `foldover_1213`, Steve Harris, GPL): a cubic that folds the peaks back: `1.5 x - 0.5 x^3` of the
//!   input times the drive (1 + DRIVE), plus SKEW, which moves the curve off centre (asymmetry).
//! - SINUS (swh `sinus_wavewrapper_1198`, Steve Harris, GPL): `sin(WRAP pi x)`, a sine that wraps the signal around.
//! - CROSSOVER (swh `crossover_dist_1404`, Steve Harris, GPL): the class B dead zone of a push-pull stage: below AMP
//!   the output is pulled down by a quadratic over the SMOOTH width.
//! - DIODE (swh `diode_1185`, Steve Harris, GPL): the rectifier network, from none (0) through half-wave (1) and
//!   full-wave (2) to silence (3), continuously variable.
//! - POINTER (swh `pointer_cast_1910`, Steve Harris, GPL): the bits of the float read as a fixed-point integer (the
//!   signal, low-passed at CUTOFF, is mapped through its own bit pattern and added to the high-passed remainder), mixed
//!   by WET. The original's `flush_to_zero`, biquad (`lp_set_params`, bandwidth 1 octave) and its `LIN_INTERP` are the
//!   same arithmetic. The reference is built `-O3 -ffast-math` (the set's CMake flags), which contracts the biquad's sum
//!   and the mix into fused multiply-adds (written so here). The residue that remains is the reassociation of the
//!   original's sums, which the bit mapping amplifies at power-of-two crossings: the A/B for this case is statistical
//!   (RMS residue -84.8 dB, worst sample 1.7e-3); the rebuilt reference is bit-identical to the shipped library.
//! - SHAPER (swh `shaper_1187`, Steve Harris, GPL): the exponential curve of the Nord wave shaper: `sign(x) |x|^s`,
//!   with s from AMOUNT (-1 < AMOUNT < 1 is the identity; negative amounts compress, positive expand).
//! - DISINTEGRATOR (cmt `disintegrator`, Nathaniel Virgo, 2002, GPL): at each zero crossing a random draw (the
//!   probability PROB) decides whether the half wave that follows is multiplied by MULT (0 drops it).
//! - SINEFOLD (cmt `wshape_sine`, Richard W. E. Furse, 2000-2002, GPL): `L sin(x / L)`, the sine limiter with a
//!   limiting amplitude L.
//! - CLIP (caps `Clip`, Tim Goetze, 2003-7, GPL): a hard clipper at 8 times oversampling (a 64-tap Kaiser sinc
//!   up- and downsampler, the latency of 8 samples), with the gain in dB.
//!
//! Twists of the unit, all off at the defaults that the originals use (so the A/B holds):
//! - SHAPER: MORPH (0 to 100 %) mixes the exponential curve with the sine curve `sin(pi x / 2)`; and OVERSAMPLE
//!   (`off`, `x2`): the curve runs at twice the rate through a half-band pair (lm-dsp's oversampler), against aliasing.
//!   With `x2` the unit reports the filters' latency.
//! - SINEFOLD: FOLDS (1 to 8): the sine is wrapped that many times, `(L / k) sin(k x / L)`; one fold is the original.
//! - CLIP: KNEE (0 to 100 %): a quadratic soft knee of that width (a fraction of the ceiling) round the threshold;
//!   at 0 the clipper is the original's hard one. CEILING (dB) sets the threshold: at its default it is the original's
//!   0.9 (-0.915 dB).
//!
//! Departures from the originals, each kept out of the A/B's cases:
//! - The defaults that are silent or inert in the originals (SINUS with wrap 0 is a 26 dB fall of the signal, DIODE at 0
//!   passes it through, CROSSOVER at amp 0 passes it through, SHAPER at 0 is the identity, POINTER at wet 0 passes it,
//!   DISINTEGRATOR at probability 0 passes it, CLIP at 1 dB is not clipped by normal material) are musical here: the
//!   unit's effect is heard at its defaults in every mode. The A/B cases set the originals' values explicitly.
//! - SINEFOLD's LIMIT has a lower bound of 0.01 (the original divides by it, and 0 gives NaN).
//! - POINTER's CUTOFF is in Hz with the range at 48 kHz (4.8 to 14400 Hz); the LADSPA range is a multiple of the rate.
//! - DISINTEGRATOR draws its random switching from a generator of its own for each side (Park-Miller, seed 1, the
//!   sequence of the reference platform's `rand()`). The original's `rand()` is one process-wide generator shared by
//!   the two instances of a stereo pair, so a stereo pair here does not reproduce the host's interleaving of the two
//!   draws; a mono channel is the original's sequence exactly.
//!
//! Signal path, per side (each side is its own copy of the algorithm, as in the originals): the mode's curve, sample by
//! sample; SHAPER with OVERSAMPLE: up, curve, down; CLIP: gain, 8x upsampling, clip, 8x downsampling, with the gain
//! ramped (geometrically, as the original) over the piece in which it changed.
//!
//! Latency: 8 samples with CLIP (the oversampling's two linear-phase halves, 4 base samples each, as the original
//! reports), the measured latency of the half-band pair with SHAPER and OVERSAMPLE `x2`, none otherwise.
//!
//! State, version 1: parameters `foldDrive` (0 to 1, 0), `foldSkew` (0 to 1, 0), `sinWrap` (0 to 10, 1), `xoverAmp`
//! (0 to 0.1, 0.03), `xoverSmooth` (0 to 1, 1), `diodeMode` (0 to 3, 0.5), `pointCutoff` (4.8 to 14400 Hz, 35.524),
//! `pointWet` (0 to 1, 0.5), `shapeAmount` (-10 to 10, -2), `shapeMorph` (0 to 100 %, 0), `disProb` (0 to 1, 0.5),
//! `disMult` (-1 to 1, 0), `sineLimit` (0.01 to 10, 1), `sineFolds` (1 to 8, 1), `clipGain` (-72 to 72 dB, 6),
//! `clipCeiling` (-24 to 0 dB, -0.915), `clipKnee` (0 to 100 %, 0); fields `mode` (`foldover`, `sinus`, `crossover`,
//! `diode`, `pointer`, `shaper`, `disintegrator`, `sinefold`, `clip`; `foldover`) and `oversample` (`off`, `x2`; `off`).
//! A change of mode or of oversampling rebuilds the unit (the old sound is not carried over). The live frame: the
//! input's peak, the output's peak (both over the frames since the last frame) and the fraction of the frames in which
//! the mode is engaged (CLIP: the input is over the ceiling; DISINTEGRATOR: a half wave is being dropped or multiplied),
//! three little-endian `f32`.
//!
//! Ported from the LADSPA sources: `legado/plugins/LadspaEffect/swh/ladspa/{foldover_1213,sinus_wavewrapper_1198,
//! crossover_dist_1404,diode_1185,pointer_cast_1910,shaper_1187}.{c,xml}` with `util/biquad.h` and `ladspa-util.h`;
//! `legado/plugins/LadspaEffect/cmt/cmt/src/{disintegrator,wshape_sine}.cpp`; `legado/plugins/LadspaEffect/caps/
//! {Clip.cc,Clip.h}` with `dsp/{FIR.h,sinc.h,Sine.h,windows.h,util.h}`. The reference platform's floating point is
//! single precision with the originals built `-O3 -ffast-math`; the port keeps the operations in the same order where
//! it matters and computes the transcendental functions in double, as the C does.

use lm_base::Result;
use lm_dsp::oversampling::{VariableDownsampler, VariableUpsampler};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "wavefolder";

// The parameters, in the schema's order
const FOLD_DRIVE: usize = 0;
const FOLD_SKEW: usize = 1;
const SIN_WRAP: usize = 2;
const XOVER_AMP: usize = 3;
const XOVER_SMOOTH: usize = 4;
const DIODE_MODE: usize = 5;
const POINT_CUTOFF: usize = 6;
const POINT_WET: usize = 7;
const SHAPE_AMOUNT: usize = 8;
const SHAPE_MORPH: usize = 9;
const DIS_PROB: usize = 10;
const DIS_MULT: usize = 11;
const SINE_LIMIT: usize = 12;
const SINE_FOLDS: usize = 13;
const CLIP_GAIN: usize = 14;
const CLIP_CEILING: usize = 15;
const CLIP_KNEE: usize = 16;

const KEYS: [&str; 17] = [
    "foldDrive",
    "foldSkew",
    "sinWrap",
    "xoverAmp",
    "xoverSmooth",
    "diodeMode",
    "pointCutoff",
    "pointWet",
    "shapeAmount",
    "shapeMorph",
    "disProb",
    "disMult",
    "sineLimit",
    "sineFolds",
    "clipGain",
    "clipCeiling",
    "clipKnee",
];

/// The modes: one algorithm each
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Foldover,
    Sinus,
    Crossover,
    Diode,
    Pointer,
    Shaper,
    Disintegrator,
    SineFold,
    Clip,
}

impl Mode {
    pub const ALL: [Mode; 9] = [
        Mode::Foldover,
        Mode::Sinus,
        Mode::Crossover,
        Mode::Diode,
        Mode::Pointer,
        Mode::Shaper,
        Mode::Disintegrator,
        Mode::SineFold,
        Mode::Clip,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Foldover => "foldover",
            Mode::Sinus => "sinus",
            Mode::Crossover => "crossover",
            Mode::Diode => "diode",
            Mode::Pointer => "pointer",
            Mode::Shaper => "shaper",
            Mode::Disintegrator => "disintegrator",
            Mode::SineFold => "sinefold",
            Mode::Clip => "clip",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 9] =
    ["foldover", "sinus", "crossover", "diode", "pointer", "shaper", "disintegrator", "sinefold", "clip"];

/// The shaper's oversampling
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Off,
    X2,
}

impl Over {
    pub fn key(self) -> &'static str {
        match self {
            Over::Off => "off",
            Over::X2 => "x2",
        }
    }

    pub fn from_key(key: &str) -> Option<Over> {
        [Over::Off, Over::X2].into_iter().find(|o| o.key() == key)
    }
}

const OVER_KEYS: [&str; 2] = ["off", "x2"];

/// The latency of the shaper's half-band pair at `x2`, in samples (measured by tests/wave_folder.rs)
const SHAPER_X2_LATENCY: u32 = 4;
/// The clipper's latency, samples (the original's `latency` port: 4 base samples in each of the two FIR halves)
const CLIP_LATENCY: u32 = 8;

/// The clipper's oversampling ratio and kernel length (caps `Clip.h`)
const OVERSAMPLE: usize = 8;
const FIR_SIZE: usize = 64;
/// The Kaiser window's beta of the clipper's kernel
const KAISER_BETA: f64 = 6.4;

/// The Park-Miller modulus (the reference platform's `rand()`), and `RAND_MAX` as a float (the original compares a
/// float with it)
const PM_MODULUS: u64 = 2_147_483_647;
const RAND_MAX_F: f32 = 2_147_483_647.0;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.wavefolder.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    // (a change of mode or of oversampling is a different algorithm: the unit is rebuilt and the old sound is not carried)
    tests: TestHints { no_adopt: &["mode", "oversample"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:wavefolder", 1)
            .param(ParamSpec::new("foldDrive", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("foldSkew", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("sinWrap", 0.0, 10.0, 1.0))
            .param(ParamSpec::new("xoverAmp", 0.0, 0.1, 0.03))
            .param(ParamSpec::new("xoverSmooth", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("diodeMode", 0.0, 3.0, 0.5))
            .param(ParamSpec::new("pointCutoff", 4.8, 14_400.0, 35.524).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("pointWet", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("shapeAmount", -10.0, 10.0, -2.0))
            .param(ParamSpec::new("shapeMorph", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("disProb", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("disMult", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("sineLimit", 0.01, 10.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new("sineFolds", 1.0, 8.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("clipGain", -72.0, 72.0, 6.0).unit("dB"))
            .param(ParamSpec::new("clipCeiling", -24.0, 0.0, -0.915_149_8).unit("dB"))
            .param(ParamSpec::new("clipKnee", 0.0, 100.0, 0.0).unit("%"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Foldover.key()))
            .field(FieldSpec::choice("oversample", &OVER_KEYS, Over::Off.key())),
    ]
}

/// LADSPA's `flush_to_zero` (ladspa-util.h): exponents under 2^-111 go to zero
#[inline]
fn flush(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// caps' `db2lin` (double, as the original)
fn db2lin(db: f64) -> f64 {
    10f64.powf(db * 0.05)
}

/// The swh biquad's direct form I (`biquad_run`), single precision
#[derive(Clone, Copy, Default)]
struct Biquad {
    a1: f32,
    a2: f32,
    b0: f32,
    b1: f32,
    b2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    /// The swh `lp_set_params`: a low pass at `fc` of bandwidth `bw` octaves
    fn lowpass(&mut self, fc: f32, bw: f32, fs: f32) {
        let omega = (2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs)) as f32;
        let sn = f64::from(omega).sin() as f32;
        let cs = f64::from(omega).cos() as f32;
        let alpha = (f64::from(sn)
            * (std::f64::consts::LN_2 / 2.0 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh())
            as f32;
        let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
        self.b0 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
        self.b1 = (f64::from(a0r) * (1.0 - f64::from(cs))) as f32;
        self.b2 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
        self.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
        self.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.a2.mul_add(
            self.y2,
            self.a1.mul_add(self.y1, self.b2.mul_add(self.x2, self.b1.mul_add(self.x1, self.b0 * x))),
        );
        let y = flush(y);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// caps' `DSP::Sine` recursion (double): `get` returns sin(phase + k w) for the k-th call
struct Sine {
    b: f64,
    y: [f64; 2],
    z: usize,
}

impl Sine {
    fn new(w: f64, phase: f64) -> Self {
        Self { b: 2.0 * w.cos(), y: [(phase - w).sin(), (phase - 2.0 * w).sin()], z: 0 }
    }

    fn get(&mut self) -> f64 {
        let mut s = self.b * self.y[self.z];
        self.z ^= 1;
        s -= self.y[self.z];
        self.y[self.z] = s;
        s
    }
}

/// caps' `besseli` (the Dobson/csound approximation)
fn besseli(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 3.75 {
        let mut y = x / 3.75;
        y *= y;
        1.0 + y * (3.5156229 + y * (3.0899424 + y * (1.2067492 + y * (0.2659732 + y * (0.360768e-1 + y * 0.45813e-2)))))
    } else {
        let y = 3.75 / ax;
        (ax.exp() / ax.sqrt())
            * (0.39894228
                + y * (0.1328592e-1
                    + y * (0.225319e-2
                        + y * (-0.157565e-2
                            + y * (0.916281e-2
                                + y * (-0.2057706e-1 + y * (0.2635537e-1 + y * (-0.1647633e-1 + y * 0.392377e-2))))))))
    }
}

/// The clipper's two kernels, as caps' `Clip::init` builds them: the sinc of the upsampler, Kaiser-windowed, the
/// downsampler's copy of it normalised to unity gain, and the upsampler's scaled by the oversampling ratio
fn clip_kernels() -> ([f32; FIR_SIZE], [f32; FIR_SIZE]) {
    let mut up = [0.0f32; FIR_SIZE];
    // (caps: `f = .5 * M_PI / OVERSAMPLE`, then `DSP::sinc (f, up.c, FIR_SIZE)`)
    let omega = 0.5 * std::f64::consts::PI / OVERSAMPLE as f64;
    let mut phi = (FIR_SIZE / 2) as f64 * -omega;
    let mut sine = Sine::new(omega, phi);
    for s in up.iter_mut() {
        let sin_phi = sine.get();
        *s = if phi.abs() < 0.000_000_001 { 1.0 } else { (sin_phi / phi) as f32 };
        phi += omega;
    }
    // `DSP::kaiser<DSP::apply_window> (up.c, FIR_SIZE, 6.4)`: the window's value is a float (sample_t)
    let bb = besseli(KAISER_BETA);
    let mut i = -((FIR_SIZE / 2) as f64) + 0.1;
    for s in up.iter_mut() {
        let arg = 2.0 * i / (FIR_SIZE - 1) as f64;
        let mut k = besseli(KAISER_BETA * (1.0 - arg * arg).sqrt()) / bb;
        if !k.is_finite() {
            k = 0.0;
        }
        *s *= k as f32;
        i += 1.0;
    }
    let mut down = up;
    let mut sum = 0.0f64;
    for (d, u) in down.iter_mut().zip(up.iter()) {
        *d = *u;
        sum += f64::from(*u);
    }
    let inv = 1.0 / sum;
    for d in down.iter_mut() {
        *d = (f64::from(*d) * inv) as f32;
    }
    let scaled = inv * OVERSAMPLE as f64;
    for u in up.iter_mut() {
        *u = (f64::from(*u) * scaled) as f32;
    }
    (up, down)
}

/// The clipper's filters with their histories (caps' `FIRUpsampler` and `FIR`)
#[derive(Clone)]
struct ClipLine {
    up_c: [f32; FIR_SIZE],
    down_c: [f32; FIR_SIZE],
    /// the upsampler's history: its length is the next power of two of `FIR_SIZE / OVERSAMPLE`
    up_x: [f32; 8],
    up_h: usize,
    down_x: [f32; FIR_SIZE],
    down_h: usize,
}

impl ClipLine {
    fn new() -> Self {
        let (up_c, down_c) = clip_kernels();
        Self { up_c, down_c, up_x: [0.0; 8], up_h: 0, down_x: [0.0; FIR_SIZE], down_h: 0 }
    }

    fn reset(&mut self) {
        self.up_x = [0.0; 8];
        self.up_h = 0;
        self.down_x = [0.0; FIR_SIZE];
        self.down_h = 0;
    }

    /// `FIRUpsampler::upsample`: one sample in, the phase-0 output
    #[inline]
    fn upsample(&mut self, s: f32) -> f32 {
        self.up_x[self.up_h] = s;
        let mut acc = 0.0f32;
        let mut z = self.up_h as i32;
        let mut tap = 0;
        while tap < FIR_SIZE {
            acc += self.up_c[tap] * self.up_x[(z & 7) as usize];
            tap += OVERSAMPLE;
            z -= 1;
        }
        self.up_h = (self.up_h + 1) & 7;
        acc
    }

    /// `FIRUpsampler::pad`: the output of phase `phase` (1 to 7) of the sample just upsampled
    #[inline]
    fn pad(&self, phase: usize) -> f32 {
        let mut acc = 0.0f32;
        let mut z = self.up_h as i32 - 1;
        let mut tap = phase;
        while tap < FIR_SIZE {
            acc += self.up_c[tap] * self.up_x[(z & 7) as usize];
            tap += OVERSAMPLE;
            z -= 1;
        }
        acc
    }

    /// `FIR::process`: the downsampler's filtering of one high-rate sample, the output of the decimation
    #[inline]
    fn down_process(&mut self, s: f32) -> f32 {
        self.down_x[self.down_h] = s;
        let mut acc = s * self.down_c[0];
        let mut z = self.down_h as i32 - 1;
        for tap in 1..FIR_SIZE {
            acc += self.down_c[tap] * self.down_x[(z & 63) as usize];
            z -= 1;
        }
        self.down_h = (self.down_h + 1) & 63;
        acc
    }

    /// `FIR::store`: a high-rate sample that is only kept in the history
    #[inline]
    fn down_store(&mut self, s: f32) {
        self.down_x[self.down_h] = s;
        self.down_h = (self.down_h + 1) & 63;
    }
}

/// The clipper's threshold curve: hard (the original's) at knee width 0, else a quadratic knee of width `w` centred on
/// the ceiling `t`: linear below `t - w/2`, flat at `t` above `t + w/2`
#[inline]
fn clip_curve(a: f32, t: f32, w: f32) -> f32 {
    if w <= 0.0 {
        if a < -t {
            return -t;
        }
        if a > t {
            return t;
        }
        return a;
    }
    let ab = a.abs();
    let t0 = t - 0.5 * w;
    let t1 = t + 0.5 * w;
    if ab <= t0 {
        a
    } else if ab >= t1 {
        t.copysign(a)
    } else {
        let d = ab - t0;
        (ab - d * d / (2.0 * w)).copysign(a)
    }
}

/// The diode network's curve (swh `diode_1185`): mode 0 through, 1 half wave, 2 full wave, 3 silence, continuous
#[inline]
fn diode(x: f32, mode: f32) -> f32 {
    if (0.0..1.0).contains(&mode) {
        (1.0 - mode) * x + mode * if x > 0.0 { x } else { 0.0 }
    } else if (1.0..2.0).contains(&mode) {
        let fac = mode - 1.0;
        (1.0 - fac) * if x > 0.0 { x } else { 0.0 } + fac * x.abs()
    } else if mode >= 2.0 {
        let fac = if mode < 3.0 { mode - 2.0 } else { 1.0 };
        (1.0 - fac) * x.abs()
    } else {
        x
    }
}

/// The per-piece values of the knobs, computed once at the start of each piece
#[derive(Clone, Copy)]
struct Piece {
    drive: f32,
    push: f32,
    sin_coef: f32,
    xamp: f32,
    xsmooth: f32,
    xfade: f32,
    diode: f32,
    point_cut: f32,
    filt_scale: f32,
    point_wet: f32,
    shape: f32,
    morph: f32,
    dis_thr: f32,
    dis_mult: f32,
    sine_l: f32,
    inv_l: f32,
    folds: f32,
    clip_db: f32,
    clip_t: f32,
    clip_knee: f32,
}

/// One side's state: what any mode keeps between samples
#[derive(Clone)]
struct Side {
    lp: Biquad,
    last: f32,
    active: bool,
    /// the Park-Miller generator's state (the reference `rand()`), seeded 1
    seed: u64,
    line: ClipLine,
    gain: f32,
    gain_db: f32,
    ramp: f64,
    over_up: VariableUpsampler,
    over_down: VariableDownsampler,
}

impl Side {
    /// (the clipper's gain starts at its setting, as the original's `activate` sets it)
    fn new(rate: f32, clip_db: f32) -> Self {
        Self {
            lp: Biquad::default(),
            last: 0.0,
            active: false,
            seed: 1,
            line: ClipLine::new(),
            gain: db2lin(f64::from(clip_db)) as f32,
            gain_db: clip_db,
            ramp: 1.0,
            over_up: VariableUpsampler::new(1, rate),
            over_down: VariableDownsampler::new(1, rate),
        }
    }

    fn reset(&mut self) {
        self.lp = Biquad::default();
        self.last = 0.0;
        self.active = false;
        self.line.reset();
        self.over_up.reset();
        self.over_down.reset();
    }

    /// The Park-Miller step: the next value of the sequence of `rand()`, in 1..2^31-2
    fn rand(&mut self) -> i32 {
        self.seed = self.seed * 16_807 % PM_MODULUS;
        self.seed as i32
    }

    /// Before a piece of `frames` samples: the coefficients, and the clipper's gain ramp (caps `Clip::one_cycle`)
    fn begin(&mut self, mode: Mode, p: &Piece, frames: usize, rate: f32) {
        match mode {
            Mode::Pointer => self.lp.lowpass(p.point_cut, 1.0, rate),
            Mode::Clip => {
                if p.clip_db == self.gain_db {
                    self.ramp = 1.0;
                } else {
                    let g = db2lin(f64::from(p.clip_db)) as f32;
                    self.gain_db = p.clip_db;
                    self.ramp = (f64::from(g / self.gain)).powf(1.0 / frames.max(1) as f64);
                }
            }
            _ => {}
        }
    }

    /// The shaper's curve (swh `shaper_1187`), morphed toward the sine curve by `morph`
    #[inline]
    fn shape(x: f32, shape: f32, morph: f32) -> f32 {
        let power = if x < 0.0 {
            -(f64::from(-x).powf(f64::from(shape)) as f32)
        } else {
            f64::from(x).powf(f64::from(shape)) as f32
        };
        if morph == 0.0 {
            return power;
        }
        let sine = (std::f64::consts::FRAC_PI_2 * f64::from(x)).sin() as f32;
        (1.0 - morph) * power + morph * sine
    }

    /// One sample of the mode: the output, and whether the mode is engaged on it
    #[inline]
    fn run(&mut self, mode: Mode, over: bool, x: f32, p: &Piece) -> (f32, bool) {
        match mode {
            Mode::Foldover => {
                let v = x * p.drive + p.push;
                (1.5 * v - 0.5 * v * v * v, false)
            }
            Mode::Sinus => (f64::from(x * p.sin_coef).sin() as f32, false),
            Mode::Crossover => {
                let mut sig = x.abs() - p.xamp;
                if sig < 0.0 {
                    sig *= (1.0 + sig / p.xfade) * p.xsmooth;
                }
                (if x < 0.0 { -sig } else { sig }, false)
            }
            Mode::Diode => (diode(x, p.diode), false),
            Mode::Pointer => {
                let filt = self.lp.run(x) * p.filt_scale;
                let sign = if filt < 0.0 { -1.0f32 } else { 1.0 };
                // the bits of |filt| read as the integer of the original's union
                let bits = filt.abs().to_bits() as i32 as f32;
                let dist = sign * bits / 2_147_483_647.0f32 + (x - filt);
                // (the original's LIN_INTERP, contracted to one fused multiply-add by the build)
                (p.point_wet.mul_add(dist - x, x), false)
            }
            Mode::Shaper => {
                if over {
                    let mut buf = [0.0f32; 2];
                    self.over_up.process(&mut buf, x);
                    buf[0] = Self::shape(buf[0], p.shape, p.morph);
                    buf[1] = Self::shape(buf[1], p.shape, p.morph);
                    (self.over_down.process(&mut buf), false)
                } else {
                    (Self::shape(x, p.shape, p.morph), false)
                }
            }
            Mode::Disintegrator => {
                if (self.last > 0.0 && x < 0.0) || (self.last < 0.0 && x > 0.0) {
                    self.active = (self.rand() as f32) < p.dis_thr;
                }
                self.last = x;
                if self.active { (x * p.dis_mult, true) } else { (x, false) }
            }
            Mode::SineFold => {
                let y = f64::from(p.sine_l / p.folds) * f64::from(x * p.inv_l * p.folds).sin();
                (y as f32, false)
            }
            Mode::Clip => {
                // caps' `one_cycle`: the gain, the 8x upsampling, the clip, the decimation; the gain then ramps
                let a = self.gain * x;
                let engaged = a.abs() > p.clip_t;
                let up = self.line.upsample(a);
                let out = self.line.down_process(clip_curve(up, p.clip_t, p.clip_knee * p.clip_t));
                for phase in 1..OVERSAMPLE {
                    let w = self.line.pad(phase);
                    self.line.down_store(clip_curve(w, p.clip_t, p.clip_knee * p.clip_t));
                }
                self.gain = (f64::from(self.gain) * self.ramp) as f32;
                (out, engaged)
            }
        }
    }
}

/// The unit: the nine algorithms, one copy per side
struct WaveFolder {
    knobs: Knobs<17>,
    mode: Mode,
    over: Over,
    rate: f32,
    sides: [Side; 2],
    /// the live frame: the peaks in and out, the frames engaged and the frames counted
    peaks: [f32; 2],
    engaged: u32,
    counted: u32,
}

impl WaveFolder {
    fn new(knobs: Knobs<17>, mode: Mode, over: Over, rate: f32) -> Self {
        let clip_db = knobs.get(CLIP_GAIN);
        Self {
            knobs,
            mode,
            over,
            rate,
            sides: [Side::new(rate, clip_db), Side::new(rate, clip_db)],
            peaks: [0.0; 2],
            engaged: 0,
            counted: 0,
        }
    }
}

/// The piece's values at frame `f` of a block of `len` frames: each continuous knob glides from its value of the last
/// block to this block's (`Knobs::ramp`); the stepped sine folds and the clipper's gain (its own ramp, in `Side::begin`)
/// are read as they are
fn piece_at(k: &Knobs<17>, f: usize, len: usize) -> Piece {
    let r = |index: usize| k.ramp(index).at(f, len);
    let amp = r(XOVER_AMP);
    let smooth = r(XOVER_SMOOTH);
    let wrap = r(SIN_WRAP);
    // (the original: `float coef = wrap * M_PI`, at least 0.05)
    let coef = ((f64::from(wrap)) * std::f64::consts::PI) as f32;
    let coef = if coef < 0.05 { 0.05 } else { coef };
    let cutoff = r(POINT_CUTOFF);
    let filt_scale = if cutoff < 50.0 { cutoff / 50.0 } else { 1.0 };
    let shape_p = r(SHAPE_AMOUNT);
    let shape = if shape_p < 1.0 && shape_p > -1.0 {
        1.0
    } else if shape_p < 0.0 {
        -1.0 / shape_p
    } else {
        shape_p
    };
    let sine_l = r(SINE_LIMIT);
    let clip_t = db2lin(f64::from(r(CLIP_CEILING))) as f32;
    Piece {
        drive: r(FOLD_DRIVE) + 1.0,
        push: r(FOLD_SKEW),
        sin_coef: coef,
        xamp: amp,
        xsmooth: smooth,
        xfade: (f64::from((amp * smooth).abs()) + 0.0001) as f32,
        diode: r(DIODE_MODE),
        point_cut: cutoff,
        filt_scale,
        point_wet: r(POINT_WET),
        shape,
        morph: r(SHAPE_MORPH) / 100.0,
        dis_thr: r(DIS_PROB) * RAND_MAX_F,
        dis_mult: r(DIS_MULT),
        sine_l,
        inv_l: 1.0 / sine_l,
        folds: k.get(SINE_FOLDS).round().max(1.0),
        clip_db: k.get(CLIP_GAIN),
        clip_t,
        clip_knee: r(CLIP_KNEE) / 100.0,
    }
}

impl Effect for WaveFolder {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let frames_n = frames.len();
        let over = self.over == Over::X2;
        let mode = self.mode;
        let k = &self.knobs;
        // a knob that moved since the last block glides across this one: its piece is evaluated per frame
        let moving = (0..17).any(|i| {
            let r = k.ramp(i);
            r.from != r.to
        });
        let first = piece_at(k, 0, frames_n);
        for f in frames.iter() {
            self.peaks[0] = self.peaks[0].max(f[0].abs()).max(f[1].abs());
        }
        for side in 0..2 {
            let s = &mut self.sides[side];
            s.begin(mode, &first, frames_n, self.rate);
            for (n, f) in frames.iter_mut().enumerate() {
                let p = if moving { piece_at(k, n, frames_n) } else { first };
                // the pointer's filter follows its cutoff as it glides
                if moving && mode == Mode::Pointer {
                    s.lp.lowpass(p.point_cut, 1.0, self.rate);
                }
                let (y, engaged) = s.run(mode, over, f[side], &p);
                f[side] = y;
                if engaged {
                    self.engaged += 1;
                }
            }
        }
        self.knobs.settle();
        self.counted += 2 * frames_n as u32;
        for f in frames.iter() {
            self.peaks[1] = self.peaks[1].max(f[0].abs()).max(f[1].abs());
        }
    }

    fn reset(&mut self) {
        for s in &mut self.sides {
            s.reset();
        }
        self.peaks = [0.0; 2];
        self.engaged = 0;
        self.counted = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode || self.over != old.over {
            return false;
        }
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        match (self.mode, self.over) {
            (Mode::Clip, _) => CLIP_LATENCY,
            (Mode::Shaper, Over::X2) => SHAPER_X2_LATENCY,
            _ => 0,
        }
    }

    fn display(&mut self, frame: &mut [u8]) {
        let fraction = if self.counted == 0 { 0.0 } else { self.engaged as f32 / self.counted as f32 };
        put_f32s(frame, &[self.peaks[0], self.peaks[1], fraction.clamp(0.0, 1.0)]);
        self.peaks = [0.0; 2];
        self.engaged = 0;
        self.counted = 0;
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?;
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let over = view.choice("oversample", Over::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(WaveFolder::new(knobs, mode, over, rate)))
}
