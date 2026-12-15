//! Bass Drive: a multiband bass overdrive. The bass player's trick of a clean, tight low end with the dirt only on the
//! mids and highs, blended to taste, as a studio rack unit.
//!
//! The unit (its rack face: "ROADWORTHY BD-3 Multiband Bass Overdrive", a rugged late-nineties rack version of a bass
//! pedal maker's drive box, in diamond plate) is a three-band overdrive whose bands are split by a Linkwitz-Riley
//! crossover that sums flat, each band with its own shaper, tilt and level (docs/rack-sound.md):
//! - the crossover: two splits (LOW at 150 Hz and HIGH at 1.5 kHz by default, 50-400 Hz and 500-5000 Hz, the high one
//!   kept at least a half octave over the low one), each a Linkwitz-Riley of 24 dB/octave (two Butterworth sections
//!   each way), cascaded: the top band is split off first, the rest split again, and the top band goes through the
//!   all-pass the lower split makes of the low and the high (a second-order all-pass with the Butterworth poles, which
//!   is what a 24 dB/octave Linkwitz-Riley pair sums to), so the three bands add back flat: flat in magnitude, with the
//!   standard Linkwitz-Riley phase (the sum is a fourth-order all-pass of the input, not a copy of it). The two splits glide to
//!   a new frequency (about 8 ms) and their coefficients are made again every 8 samples while they glide: no click;
//! - the bands' own gains (SOLO and MUTE: with any SOLO on, only the soloed bands that are not muted are heard, a mute
//!   always wins) glide over 5 ms; they act on the dry side of the blend too, so what is heard is what is blended;
//! - LOW TIGHT (switch and amount): the low band summed to mono (the two sides become their mean, crossfaded over
//!   5 ms) and gently compressed: an RMS detector (25 ms), threshold -18 dBFS, a 6 dB soft knee, the ratio from 1:1 (amount
//!   0) to 4:1 (amount 100 %), 10 ms attack and 150 ms release, no make-up. It sits before the band's shaper, so the
//!   band's level compensation sees the compressed signal;
//! - each band's shaper, at eight times the engine's rate (the half-band filters of `lm_dsp::oversampling`, in
//!   every band and in the dry side even when the band is clean, so every path has the same delay and they add
//!   back flat): DRIVE 0 to 40 dB into a curve whose clip is at 2 x 0 VU (the drive is not taken out after: the level
//!   is held by the compensation below), by TYPE: `clean` (no shaper), `tube` (a biased tanh, 0.5 of bias: mostly second harmonic, soft; its DC taken out by a
//!   5 Hz one-pole), `transistor` (`u / (1 + |u|^3)^(1/3)`: symmetric, a harder knee, third harmonic) or `fuzz` (a
//!   symmetric dead zone of 0.1 and a `tanh(5 u)`: square-ish, gated, many odd harmonics). The shaper is crossfaded in over
//!   the first 2 dB of drive, so at 0 dB the band is bit-for-bit its clean self; a change of type (a rebuild that
//!   adopts the old sound) crossfades from the old curve to the new one over 10 ms;
//! - level compensation: the mean squares of what goes into the shaper and of what comes out (one pole, 60 ms; the two
//!   sides share them, so the image stays) give a gain (`sqrt(in / out)`, between -42 and +12 dB, glided over 5 ms)
//!   that brings the band's loudness back to its clean level whatever DRIVE and TYPE (turning the drive changes the
//!   colour, not the volume);
//! - TONE, a tilt around the band's centre (the geometric mean of its edges; 40 Hz and 12 kHz outer): a first-order
//!   shelf pair that gives the low side `-t` and the high side `+t` dB and the centre nothing, `t` up to 6 dB (-100
//!   to 100 %); LEVEL -24 to +12 dB;
//! - BLEND, the dry (the all-pass-aligned crossover sum with the same delay) against the wet (the bands' sum), 0-100 %
//!   (default 100: the clean low end is the low band's own); the OUTPUT level; an op-amp curve at 2.0 (24 dB over 0
//!   VU, clean up to 70 % of it) so that nothing goes past the rails, and the box's floor, a hiss at -100 dBFS.
//!
//! LOW LATENCY (field `lowLatency`, off): the shapers run at twice the engine's rate instead of eight times (the dry
//! side too, so the paths stay aligned): a shorter half-band delay (`LATENCY_LOW` samples), a third of the converters'
//! work and a quarter of the shapers', and more of the shapers' harmonics folded back above 8 kHz (measured in
//! `docs/analogicos.md`).
//!
//! State, version 2 (1 had no `lowLatency`): per band `n` (1 to 3) the parameters `drive<n>` (0-40 dB; 0, 15, 14), `tone<n>` (-100 to 100 %, 0),
//! `level<n>` (-24 to 12 dB, 0), the switches `solo<n>` and `mute<n>` (off) and the field `type<n>` (a choice: `clean`,
//! `tube`, `transistor`, `fuzz`; `clean`, `tube`, `transistor`); then `lowSplit` (50-400 Hz, 150), `highSplit`
//! (500-5000 Hz, 1500), `blend` (0-100 %, 100), the switch `lowTight` (off), `tightAmount` (0-100 %, 50) and `output`
//! (-24 to 12 dB, 0). The live frame (16 bytes): each band's peak after its shaper, tilt and level (linear, the
//! louder side; since the last frame) and the gain LOW TIGHT is applying (linear, 1 for none), four little-endian `f32`.
//! Reported latency: 8 samples, where a click's peak comes out at the defaults (the oversampling's delay and the
//! crossover's all-pass at high frequencies; the low bands are later, as any all-pass crossover's are). At the wide
//! splits (400 Hz with 5 kHz, 50 Hz with 5 kHz) the peak comes out one sample later, 9: the report is fixed at build,
//! so this is the one sample the unit does not report.

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, NOMINAL};
use lm_dsp::math::TanhTable;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::low_latency;

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "bassdrive";

pub const BANDS: usize = 3;
const PER_BAND: usize = 5;
const LOW_SPLIT: usize = 3 * PER_BAND;
const HIGH_SPLIT: usize = LOW_SPLIT + 1;
const BLEND: usize = LOW_SPLIT + 2;
const TIGHT: usize = LOW_SPLIT + 3;
const AMOUNT: usize = LOW_SPLIT + 4;
const OUTPUT: usize = LOW_SPLIT + 5;
const COUNT: usize = OUTPUT + 1;
const KEYS: [&str; COUNT] = [
    "drive1",
    "tone1",
    "level1",
    "solo1",
    "mute1",
    "drive2",
    "tone2",
    "level2",
    "solo2",
    "mute2",
    "drive3",
    "tone3",
    "level3",
    "solo3",
    "mute3",
    "lowSplit",
    "highSplit",
    "blend",
    "lowTight",
    "tightAmount",
    "output",
];

/// The types of a band's shaper, a choice field of the state (`type1` to `type3`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clean,
    Tube,
    Transistor,
    Fuzz,
}

const KIND_KEYS: [&str; 4] = ["clean", "tube", "transistor", "fuzz"];
const TYPE_KEYS: [&str; BANDS] = ["type1", "type2", "type3"];

impl Kind {
    pub fn key(self) -> &'static str {
        KIND_KEYS[self as usize]
    }

    fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "clean" => Kind::Clean,
            "tube" => Kind::Tube,
            "transistor" => Kind::Transistor,
            "fuzz" => Kind::Fuzz,
            _ => return None,
        })
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bassdrive.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    // (the two modes' converters differ: a change of mode replaces the processor, the engine crossfades)
    tests: TestHints { no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    const DRIVES: [f64; BANDS] = [0.0, 15.0, 14.0];
    let mut s = NodeSchema::new("plugin:bassdrive", 2).upgrade(1, low_latency::upgrade);
    for (b, drive) in DRIVES.into_iter().enumerate() {
        let n = b + 1;
        let key = |name: &str| -> &'static str { Box::leak(format!("{name}{n}").into_boxed_str()) };
        s = s
            .param(ParamSpec::new(key("drive"), 0.0, 40.0, drive).unit("dB"))
            .param(ParamSpec::new(key("tone"), -100.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new(key("level"), -24.0, 12.0, 0.0).unit("dB"))
            .param(ParamSpec::new(key("solo"), 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(key("mute"), 0.0, 1.0, 0.0).scale(Scale::Stepped));
    }
    s = s
        .param(ParamSpec::new("lowSplit", 50.0, 400.0, 150.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new("highSplit", 500.0, 5000.0, 1500.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new("blend", 0.0, 100.0, 100.0).unit("%"))
        .param(ParamSpec::new("lowTight", 0.0, 1.0, 0.0).scale(Scale::Stepped))
        .param(ParamSpec::new("tightAmount", 0.0, 100.0, 50.0).unit("%"))
        .param(ParamSpec::new("output", -24.0, 12.0, 0.0).unit("dB"));
    for (b, key) in TYPE_KEYS.iter().enumerate() {
        let default = [Kind::Clean, Kind::Tube, Kind::Transistor][b];
        s = s.field(FieldSpec::choice(key, &KIND_KEYS, default.key()));
    }
    vec![s.field(low_latency::field())]
}

/// The shaper's clip: the curve's unit is two times 0 VU
const REF: f32 = 2.0 * NOMINAL;
/// The op-amp output stage's clip, 24 dB over 0 VU
const RAILS: f32 = NOMINAL * 15.848_932;
const HISS: f32 = -100.0;
/// The oversampling's delay, in samples
pub const LATENCY: u32 = 8;
/// The same at two times (the low latency mode): where a click's peak comes out at the default splits (4 to 8 at the
/// wide ones, the crossover's all-pass being most of it)
pub const LATENCY_LOW: u32 = 6;
const BIAS: f32 = 0.5;
/// The coefficients and the tilt's frequency are made again every this many samples while a split glides
const EVERY: u32 = 8;

/// The cube root of an `x` of 1 or more: a bit-trick start and two Halley steps (cubic convergence: the start's 4 %
/// error is 1e-13 after them, so f32's rounding is all that is left), against libm's `cbrt` per sample
#[inline]
fn cbrt_ge1(x: f32) -> f32 {
    let mut y = f32::from_bits(x.to_bits() / 3 + 0x2a55_5555);
    for _ in 0..2 {
        let y3 = y * y * y;
        y *= (y3 + 2.0 * x) / (2.0 * y3 + x);
    }
    y
}

/// tanh(0.5) and 1 / (1 - tanh(0.5)^2), the tube's bias and its gain back to one
const T0: f32 = 0.462_117_16;
const T0_GAIN: f32 = 1.0 / 0.786_447_73;

fn shape(tab: &TanhTable, kind: Kind, s: f32, drive: f32) -> f32 {
    let u = s * drive / REF;
    match kind {
        Kind::Clean => s,
        Kind::Tube => (tab.tanh(u + BIAS) - T0) * T0_GAIN * REF,
        Kind::Transistor => u / cbrt_ge1(1.0 + u.abs().powi(3)) * REF,
        Kind::Fuzz => {
            let v = u.abs() - 0.1;
            if v <= 0.0 { 0.0 } else { tab.tanh(5.0 * v).copysign(u) * REF }
        }
    }
}

/// A biquad's coefficients, `[b0, b1, b2, a1, a2]`
type Coef = [f64; 5];

fn rbj(kind: u8, hz: f64, rate: f64) -> Coef {
    let w = std::f64::consts::TAU * hz / rate;
    let (sw, cw) = w.sin_cos();
    let alpha = sw / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = match kind {
        0 => ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0),
        1 => ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0),
        _ => (1.0 - alpha, -2.0 * cw, 1.0 + alpha),
    };
    [b0 / a0, b1 / a0, b2 / a0, -2.0 * cw / a0, (1.0 - alpha) / a0]
}

#[inline]
fn run(c: &Coef, z: &mut [f64; 2], x: f64) -> f64 {
    let y = c[0] * x + z[0];
    z[0] = c[1] * x - c[3] * y + z[1];
    z[1] = c[2] * x - c[4] * y;
    // (flushed, so that a silent tail does not go denormal)
    if z[0].abs() < 1e-30 {
        z[0] = 0.0;
    }
    if z[1].abs() < 1e-30 {
        z[1] = 0.0;
    }
    y
}

/// One side's filter memories of the crossover
#[derive(Clone, Copy, Default)]
struct SplitSide {
    /// [split][section]: the high split (0) and the low split (1)
    lp: [[[f64; 2]; 2]; 2],
    hp: [[[f64; 2]; 2]; 2],
    ap: [f64; 2],
}

/// The crossover's coefficients, shared by the two sides: [split] = (low-pass, high-pass, all-pass)
#[derive(Clone, Copy, Default)]
struct SplitCoefs {
    c: [[Coef; 3]; 2],
}

impl SplitSide {
    /// The three bands: low, mid, high (the high one through the low split's all-pass: the bands sum flat)
    #[inline]
    fn run(&mut self, k: &SplitCoefs, x: f64) -> [f64; 3] {
        // split 0 is the high split (it takes the signal), split 1 the low one (it takes what is under the high)
        let h2 = run(&k.c[0][1], &mut self.hp[0][0], x);
        let h2 = run(&k.c[0][1], &mut self.hp[0][1], h2);
        let l2 = run(&k.c[0][0], &mut self.lp[0][0], x);
        let l2 = run(&k.c[0][0], &mut self.lp[0][1], l2);
        let h1 = run(&k.c[1][1], &mut self.hp[1][0], l2);
        let h1 = run(&k.c[1][1], &mut self.hp[1][1], h1);
        let l1 = run(&k.c[1][0], &mut self.lp[1][0], l2);
        let l1 = run(&k.c[1][0], &mut self.lp[1][1], l1);
        let high = run(&k.c[1][2], &mut self.ap, h2);
        [l1, h1, high]
    }
}

/// A path's oversampling converters: 8 times, or 2 times in the low latency mode
#[derive(Clone)]
enum Conv {
    Eight(Upsampler<3>, Downsampler<3>),
    Two(Upsampler<1>, Downsampler<1>),
}

impl Conv {
    fn new(rate: f32, low: bool) -> Self {
        if low {
            Self::Two(Upsampler::new(rate), Downsampler::new(rate))
        } else {
            Self::Eight(Upsampler::new(rate), Downsampler::new(rate))
        }
    }

    /// The samples a sample becomes
    #[inline]
    fn factor(&self) -> usize {
        match self {
            Self::Eight(..) => 8,
            Self::Two(..) => 2,
        }
    }

    #[inline]
    fn up(&mut self, out: &mut [f32; 8], x: f32) {
        match self {
            Self::Eight(u, _) => u.process(out, x),
            Self::Two(u, _) => u.process(out, x),
        }
    }

    #[inline]
    fn down(&mut self, buf: &mut [f32; 8]) -> f32 {
        match self {
            Self::Eight(_, d) => d.process(buf),
            Self::Two(_, d) => d.process(buf),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Eight(u, d) => {
                u.reset();
                d.reset();
            }
            Self::Two(u, d) => {
                u.reset();
                d.reset();
            }
        }
    }
}

/// What a band keeps of each side
#[derive(Clone)]
struct BandSide {
    conv: Conv,
    dc: [f64; 2],
    /// The mean of the shaper's output, for the compensation
    dcm: f64,
    tilt: f64,
}

impl BandSide {
    fn new(rate: f32, low: bool) -> Self {
        Self { conv: Conv::new(rate, low), dc: [0.0; 2], dcm: 0.0, tilt: 0.0 }
    }

    fn reset(&mut self) {
        self.conv.reset();
        self.dc = [0.0; 2];
        self.dcm = 0.0;
        self.tilt = 0.0;
    }
}

/// Everything the sound is made of that goes on from one build to the next
#[derive(Clone)]
struct Sound {
    primed: bool,
    xo: [SplitSide; 2],
    coefs: SplitCoefs,
    /// The two splits' frequencies now, and the tilts' coefficients with the TONE they were made for
    freq: [f64; 2],
    tilt_c: [[f64; 3]; BANDS],
    tilt_set: [f64; BANDS],
    tick: u32,
    bands: [[BandSide; 2]; BANDS],
    dry: [Conv; 2],
    // smoothed knobs
    drive: [f64; BANDS],
    tone: [f64; BANDS],
    level: [f64; BANDS],
    audible: [f64; BANDS],
    blend: f64,
    output: f64,
    // level compensation
    ms_in: [f64; BANDS],
    ms_out: [f64; BANDS],
    comp: [f64; BANDS],
    // low tight
    mono: f64,
    tight_ms: f64,
    tight_db: f64,
    tight_gain: f64,
    hiss: Hiss,
    peaks: [f32; BANDS],
}

impl Sound {
    fn new(rate: f32, seed: u64, low: bool) -> Self {
        Self {
            primed: false,
            xo: [SplitSide::default(); 2],
            coefs: SplitCoefs::default(),
            freq: [0.0; 2],
            tilt_c: [[1.0, 0.0, 0.0]; BANDS],
            tilt_set: [f64::NAN; BANDS],
            tick: 0,
            bands: std::array::from_fn(|_| [BandSide::new(rate, low), BandSide::new(rate, low)]),
            dry: std::array::from_fn(|_| Conv::new(rate, low)),
            drive: [1.0; BANDS],
            tone: [0.0; BANDS],
            level: [1.0; BANDS],
            audible: [1.0; BANDS],
            blend: 1.0,
            output: 1.0,
            ms_in: [0.0; BANDS],
            ms_out: [0.0; BANDS],
            comp: [1.0; BANDS],
            mono: 0.0,
            tight_ms: 0.0,
            tight_db: 0.0,
            tight_gain: 1.0,
            hiss: Hiss::new(seed),
            peaks: [0.0; BANDS],
        }
    }
}

struct BassDrive {
    knobs: Knobs<COUNT>,
    kinds: [Kind; BANDS],
    /// What the bands were before a change of type, and how far the crossfade to the new one has gone (1: done)
    before: [Kind; BANDS],
    fade: [f32; BANDS],
    rate: f64,
    /// The low latency mode (2 times oversampling instead of 8)
    low: bool,
    s: Sound,
}

fn lin(db: f64) -> f64 {
    (db * std::f64::consts::LN_10 / 20.0).exp()
}

impl BassDrive {
    fn new(knobs: Knobs<COUNT>, kinds: [Kind; BANDS], rate: f32, seed: u64, low: bool) -> Self {
        Self {
            knobs,
            kinds,
            before: kinds,
            fade: [1.0; BANDS],
            rate: f64::from(rate),
            low,
            s: Sound::new(rate, seed, low),
        }
    }

    /// The two splits' target frequencies: the high one at least a half octave over the low one
    fn split_targets(&self) -> [f64; 2] {
        let hi = f64::from(self.knobs.get(HIGH_SPLIT));
        let lo = f64::from(self.knobs.get(LOW_SPLIT)).clamp(30.0, 0.3 * self.rate);
        [hi.max(lo * 1.5).clamp(40.0, 0.45 * self.rate.min(48_000.0)), lo]
    }

    /// The splits' and the tilts' coefficients for the frequencies now
    fn make_coefs(&mut self) {
        let s = &mut self.s;
        for (i, hz) in [s.freq[0], s.freq[1]].into_iter().enumerate() {
            for k in 0..3 {
                s.coefs.c[i][k] = rbj(k as u8, hz, self.rate);
            }
        }
        for b in 0..BANDS {
            self.tilt_make(b);
        }
    }

    /// The centre of band `b`: the geometric mean of its edges
    fn centre(&self, b: usize) -> f64 {
        let (hi, lo) = (self.s.freq[0], self.s.freq[1]);
        match b {
            0 => (40.0 * lo).sqrt(),
            1 => (lo * hi).sqrt(),
            _ => (hi * 12_000.0).sqrt(),
        }
    }

    /// Band `b`'s tilt for the TONE it has now: a first-order shelf pair, a pole at the centre over `k` and a zero at
    /// the centre times `k` (bilinear, each prewarped), scaled so that the low side has `+t` dB, the high side `-t` dB
    /// and the centre nothing (`t` is up to 6 dB; at 0 it is the identity, bit for bit)
    fn tilt_make(&mut self, b: usize) {
        let t = self.s.tone[b];
        let hz = self.centre(b);
        let k = (-t * 0.690_775_5).exp();
        let tan = |f: f64| (std::f64::consts::PI * f.min(0.45 * self.rate) / self.rate).tan();
        let (kz, kp) = (tan(hz * k), tan(hz / k));
        let g = 1.0 / (k * (1.0 + kp));
        self.s.tilt_c[b] = [(1.0 + kz) * g, -(1.0 - kz) * g, -(1.0 - kp) / (1.0 + kp)];
        self.s.tilt_set[b] = t;
    }

    fn start_fade(&mut self, from: [Kind; BANDS]) {
        for b in 0..BANDS {
            if from[b] != self.kinds[b] {
                self.before[b] = from[b];
                self.fade[b] = 0.0;
                // (the compensation starts over: both followers from nothing rise together, the ratio right at once)
                self.s.ms_in[b] = 0.0;
                self.s.ms_out[b] = 0.0;
            }
        }
    }
}

impl Effect for BassDrive {
    fn latency(&self) -> u32 {
        if self.low { LATENCY_LOW } else { LATENCY }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let rate = self.rate;
        let smooth = |ms: f64| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        let (k5, k60, k_dc) = (smooth(5.0), smooth(60.0), smooth(30.0));
        let (k_att, k_rel, k_tms) = (smooth(10.0), smooth(150.0), smooth(25.0));
        let fade_step = (1.0 / (0.040 * rate)) as f32;
        let tab = TanhTable::get();
        let dc_r = 1.0 - std::f64::consts::TAU * 5.0 / rate;

        // The targets of this piece
        let k = &self.knobs;
        let any_solo = (0..BANDS).any(|b| k.on(b * PER_BAND + 3));
        let mut target = ([0.0f64; BANDS], [0.0f64; BANDS], [0.0f64; BANDS], [0.0f64; BANDS]);
        for b in 0..BANDS {
            let o = b * PER_BAND;
            target.0[b] = lin(f64::from(k.get(o).clamp(0.0, 40.0)));
            target.1[b] = f64::from(k.get(o + 1).clamp(-100.0, 100.0)) / 100.0;
            target.2[b] = lin(f64::from(k.get(o + 2).clamp(-24.0, 12.0)));
            let heard = if any_solo { k.on(o + 3) } else { true } && !k.on(o + 4);
            target.3[b] = if heard { 1.0 } else { 0.0 };
        }
        let blend_t = f64::from(k.get(BLEND).clamp(0.0, 100.0)) / 100.0;
        let output_t = lin(f64::from(k.get(OUTPUT).clamp(-24.0, 12.0)));
        let tight_on = if k.on(TIGHT) { 1.0 } else { 0.0 };
        let ratio = 1.0 + 3.0 * f64::from(k.get(AMOUNT).clamp(0.0, 100.0)) / 100.0;
        let splits = self.split_targets();
        if !self.s.primed {
            self.s.primed = true;
            self.s.freq = splits;
            self.s.drive = target.0;
            self.s.tone = target.1;
            self.s.level = target.2;
            self.s.audible = target.3;
            self.s.blend = blend_t;
            self.s.output = output_t;
            self.s.mono = tight_on;
            self.make_coefs();
        }

        for frame in frames.iter_mut() {
            // the knobs glide, the splits too (their coefficients every few samples)
            {
                let s = &mut self.s;
                for b in 0..BANDS {
                    s.drive[b] += (target.0[b] - s.drive[b]) * k5;
                    s.tone[b] += (target.1[b] - s.tone[b]) * k5;
                    s.level[b] += (target.2[b] - s.level[b]) * k5;
                    s.audible[b] += (target.3[b] - s.audible[b]) * k5;
                }
                s.blend += (blend_t - s.blend) * k5;
                s.output += (output_t - s.output) * k5;
                s.mono += (tight_on - s.mono) * k5;
            }
            self.s.tick += 1;
            if self.s.tick >= EVERY {
                self.s.tick = 0;
                let mut moved = false;
                for i in 0..2 {
                    let d = splits[i] - self.s.freq[i];
                    if d != 0.0 {
                        moved = true;
                        self.s.freq[i] =
                            if d.abs() < 1e-3 * splits[i] { splits[i] } else { self.s.freq[i] + d * 0.006 };
                    }
                }
                if moved {
                    self.make_coefs();
                } else {
                    for b in 0..BANDS {
                        if self.s.tone[b] != self.s.tilt_set[b] {
                            self.tilt_make(b);
                        }
                    }
                }
            }
            let x = [finite(frame[0]), finite(frame[1])];

            // the crossover
            let mut raw = [[0.0f64; 2]; BANDS];
            for ch in 0..2 {
                let bands = self.s.xo[ch].run(&self.s.coefs, f64::from(x[ch]));
                for b in 0..BANDS {
                    raw[b][ch] = bands[b] * self.s.audible[b];
                }
            }
            let dry_in = [raw[0][0] + raw[1][0] + raw[2][0], raw[0][1] + raw[1][1] + raw[2][1]];

            // LOW TIGHT: the low band to mono and gently compressed
            {
                let s = &mut self.s;
                let mono = 0.5 * (raw[0][0] + raw[0][1]);
                s.tight_ms = flush(s.tight_ms + (mono * mono - s.tight_ms) * k_tms);
                let level = 10.0 * (s.tight_ms + 1e-12).log10();
                let over = level + 18.0;
                let slope = 1.0 - 1.0 / ratio;
                let reduction = if over <= -3.0 {
                    0.0
                } else if over >= 3.0 {
                    over * slope
                } else {
                    (over + 3.0).powi(2) / 12.0 * slope
                };
                let want = -reduction;
                s.tight_db = flush(s.tight_db + (want - s.tight_db) * if want < s.tight_db { k_att } else { k_rel });
                let gain = 1.0 + s.mono * (lin(s.tight_db) - 1.0);
                s.tight_gain = gain;
                for ch in 0..2 {
                    raw[0][ch] = (raw[0][ch] + s.mono * (mono - raw[0][ch])) * gain;
                }
            }

            // the bands
            let mut wet = [0.0f64; 2];
            for b in 0..BANDS {
                let (kind, before) = (self.kinds[b], self.before[b]);
                let shaped = kind != Kind::Clean || before != Kind::Clean;
                let fade = self.fade[b];
                let drive = self.s.drive[b];
                let w = if shaped { ((drive - 1.0) * 4.0).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let dg = drive as f32;
                let gain = self.s.comp[b] as f32;
                let dc_on = kind == Kind::Tube || before == Kind::Tube;
                let mut pre = [0.0f64; 2];
                let (mut ex, mut ey) = (0.0f64, 0.0f64);
                for ch in 0..2 {
                    let side = &mut self.s.bands[b][ch];
                    let xin = raw[b][ch] as f32;
                    let mut buf = [0.0f32; 8];
                    side.conv.up(&mut buf, xin);
                    let n = side.conv.factor();
                    if shaped {
                        // the shaper's own output (what the compensation measures) goes in, times the gain that
                        // brings it back to the clean level, by the share the drive has taken
                        let (mut sum, mut squares) = (0.0f64, 0.0f64);
                        for v in &mut buf[..n] {
                            let new = shape(tab, kind, *v, dg);
                            let sh = if fade < 1.0 { before_mix(shape(tab, before, *v, dg), new, fade) } else { new };
                            sum += f64::from(sh);
                            squares += f64::from(sh) * f64::from(sh);
                            *v += w * (sh * gain - *v);
                        }
                        // (the power without the DC a lopsided curve makes, which a 5 Hz blocker takes out)
                        side.dcm = flush(side.dcm + (sum / n as f64 - side.dcm) * k_dc);
                        ey += squares / n as f64 - 2.0 * side.dcm * sum / n as f64 + side.dcm * side.dcm;
                    }
                    let mut y = f64::from(side.conv.down(&mut buf));
                    if dc_on {
                        let out = flush(y - side.dc[0] + dc_r * side.dc[1]);
                        side.dc = [flush(y), out];
                        y = out;
                    }
                    pre[ch] = y;
                    ex += f64::from(xin) * f64::from(xin);
                }
                // level compensation: the band's loudness back to its clean one
                let s = &mut self.s;
                s.ms_in[b] = flush(s.ms_in[b] + (0.5 * ex - s.ms_in[b]) * k60);
                s.ms_out[b] = flush(s.ms_out[b] + (0.5 * ey.max(0.0) - s.ms_out[b]) * k60);
                let c = ((s.ms_in[b] + 1e-14) / (s.ms_out[b] + 1e-14)).sqrt().clamp(1.0 / 128.0, 4.0);
                s.comp[b] += (if shaped { c } else { 1.0 } - s.comp[b]) * k5;
                let tc = s.tilt_c[b];
                let mut peak = 0.0f64;
                for ch in 0..2 {
                    let side = &mut s.bands[b][ch];
                    let t = tc[0] * pre[ch] + side.tilt;
                    side.tilt = flush(tc[1] * pre[ch] - tc[2] * t);
                    let out = t * s.level[b];
                    wet[ch] += out;
                    peak = peak.max(out.abs());
                }
                s.peaks[b] = s.peaks[b].max(peak as f32);
                if fade < 1.0 {
                    self.fade[b] = (fade + fade_step).min(1.0);
                }
            }

            // the dry side (the same delay), the blend, the output stage
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                let conv = &mut self.s.dry[ch];
                let mut buf = [0.0f32; 8];
                conv.up(&mut buf, dry_in[ch] as f32);
                let dry = f64::from(conv.down(&mut buf));
                let mixed = (dry + self.s.blend * (wet[ch] - dry)) * self.s.output;
                out[ch] = Colour::OpAmp.shape_fast(tab, mixed as f32 / RAILS) * RAILS;
            }
            *frame = out;
        }
        self.s.hiss.add(frames, HISS);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        let s = &mut self.s;
        s.xo = [SplitSide::default(); 2];
        for side in s.bands.iter_mut().flatten() {
            side.reset();
        }
        for conv in &mut s.dry {
            conv.reset();
        }
        s.ms_in = [0.0; BANDS];
        s.ms_out = [0.0; BANDS];
        s.comp = [1.0; BANDS];
        s.tight_ms = 0.0;
        s.tight_db = 0.0;
        s.tight_gain = 1.0;
        s.peaks = [0.0; BANDS];
        self.fade = [1.0; BANDS];
        self.before = self.kinds;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // (the two modes' converters differ: the engine's replacement crossfade covers a change of mode)
        if old.low != self.low {
            return false;
        }
        self.knobs.adopt(&old.knobs);
        std::mem::swap(&mut self.s, &mut old.s);
        // (the old sound's smoothed knobs are where the glide starts; its curves crossfade into the new ones)
        self.start_fade(old.kinds);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let p = self.s.peaks;
        put_f32s(frame, &[p[0], p[1], p[2], self.s.tight_gain as f32]);
        self.s.peaks = [0.0; BANDS];
    }
}

#[inline]
fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// A state below 1e-30 is zero: the unit's own followers, blockers and smoothers decay through the subnormal range
/// otherwise, and a subnormal costs time (the change is 600 dB under any sound)
#[inline]
fn flush(x: f64) -> f64 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

#[inline]
fn before_mix(old: f32, new: f32, t: f32) -> f32 {
    old + t * (new - old)
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mut kinds = [Kind::Clean; BANDS];
    for (kind, key) in kinds.iter_mut().zip(TYPE_KEYS) {
        *kind = view.choice(key, Kind::from_key)?;
    }
    let rate = cx.spec.sample_rate as f32;
    let low = low_latency::read(state)?;
    let mut seed = 0xba55_d21eu64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(BassDrive::new(knobs.clone(), kinds, rate, seed, low))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The unit's own f64 states that decay in silence: the crossover's, the followers, the DC blockers, the tilts and
    /// the LOW TIGHT smoother (the lm-dsp oversampler's are its own)
    fn states(d: &BassDrive) -> Vec<f64> {
        let s = &d.s;
        let mut v = Vec::new();
        v.extend_from_slice(&s.ms_in);
        v.extend_from_slice(&s.ms_out);
        v.push(s.tight_ms);
        v.push(s.tight_db);
        for xo in &s.xo {
            v.extend(xo.lp.iter().flatten().flatten().copied());
            v.extend(xo.hp.iter().flatten().flatten().copied());
            v.extend(xo.ap.iter().copied());
        }
        for band in &s.bands {
            for side in band {
                v.push(side.dcm);
                v.push(side.tilt);
                v.extend(side.dc.iter().copied());
            }
        }
        v
    }

    /// A tone through every type and the LOW TIGHT, then a minute of silence: no state of the unit is ever subnormal
    #[test]
    fn no_state_goes_subnormal_in_long_silence() {
        let mut now = [0.0f32; COUNT];
        for b in 0..BANDS {
            now[b * PER_BAND] = 30.0;
            now[b * PER_BAND + 1] = 50.0;
        }
        now[LOW_SPLIT] = 150.0;
        now[HIGH_SPLIT] = 1500.0;
        now[BLEND] = 100.0;
        now[TIGHT] = 1.0;
        now[AMOUNT] = 50.0;
        let mut d = BassDrive::new(Knobs::from_values(now), [Kind::Tube, Kind::Fuzz, Kind::Transistor], 48_000.0, 1, false);
        let mut frames = vec![[0.0f32; 2]; 256];
        let mut t = 0u64;
        for _ in 0..188 {
            for f in frames.iter_mut() {
                let p = t as f64 * std::f64::consts::TAU / 48_000.0;
                let x = (0.5 * (60.0 * p).sin() + 0.2 * (700.0 * p).sin()) as f32;
                *f = [x, -x];
                t += 1;
            }
            d.process(&mut frames);
        }
        let mut worst = 0;
        for block in 0..(60 * 48_000 / 256) {
            frames.iter_mut().for_each(|f| *f = [0.0; 2]);
            d.process(&mut frames);
            let n = states(&d).iter().filter(|x| x.is_subnormal()).count();
            worst = worst.max(n);
            assert_eq!(n, 0, "block {block}: {n} subnormal states");
        }
    }
}

#[cfg(test)]
mod fast_math_tests {
    use super::*;

    #[test]
    fn cube_root_and_tube_constants_match_the_plain_ones() {
        let mut worst = 0.0f32;
        let mut x = 1.0f32;
        while x < 1.0e6 {
            worst = worst.max((cbrt_ge1(x) - x.cbrt()).abs() / x.cbrt());
            x *= 1.0007;
        }
        assert!(worst < 2.5e-7, "cbrt off by {worst}");
        let t0 = BIAS.tanh();
        assert!((T0 - t0).abs() < 1e-7 && (T0_GAIN - 1.0 / (1.0 - t0 * t0)).abs() < 1e-6);
    }
}
