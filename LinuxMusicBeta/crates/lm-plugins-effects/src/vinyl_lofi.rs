//! Vinyl and Lo-Fi: six degradation tools of the LADSPA sets, ported to Rust as the modes of one unit (a choice field
//! `mode`), each with its own parameters, ranges and defaults (the plugin's own, where they make the effect heard):
//!
//! - `vinyl`: VyNil (swh `vynil_1905`), stereo: `year` (1900 to 1990), `rpm` (33 to 78), `warp` (surface warping),
//!   `crackle`, `wear`. A record's groove is read back through a delay line that a platter's wobble bends, its
//!   bandwidth falls with the year and the wear, a wave shaper bends the peaks, and a hiss and the clicks come out of
//!   the output's high-pass. Its stereo is mid/side with the side's bandwidth set by the year.
//! - `lofi`: Lo Fi (cmt `lofi`, David A. Bartold, stereo): `crackling` (0 to 100 %, the pops of a record), `overload`
//!   (0 to 100 %, the power supply's overload: a compressor whose gain may swing to 100/(100 - overload)), `bandwidth`
//!   (1 to 10000 Hz, the op-amp's slew limit), a soft distortion between the two. One compressor and one pop list
//!   are shared by both channels, as the C has them, so the channels are linked.
//! - `gsm`: GSM simulator (swh `gsm_1215`, mono): `drywet`, `passes` (0 to 10 encode/decode passes), `error` (0 to 30
//!   bits changed per frame). The signal is a 13 kbit/s GSM 06.10 speech codec (`gsm.rs`, bit-exact to libgsm), fed by
//!   a high shelf at 3.5 kHz; it reports its latency (the codec's frame: 160 samples at 8 kHz).
//! - `alias`: Aliasing (swh `alias_1407`, mono): `level`. Every odd sample is multiplied by `1 - 2 level`, which folds
//!   the band around Nyquist back into the signal.
//! - `decimator`: Decimator (swh `decimator_1202`, mono): `bits` (1 to 24), `decimRate` (a fraction of the sample rate,
//!   0.001 to 1), the sample-and-hold decimator with its rounding to the bit depth. Twist: `mix` (dry and wet), and
//!   `sync` (`free`, `host`): with `host` the hold rate follows the host's tempo, `division` steps per beat.
//! - `smoothDecimate`: Smooth Decimator (swh `smooth_decimate_1414`, mono): `smoothRate` (a fraction of the sample
//!   rate) and `smoothing`: decimation whose held samples are cubic-interpolated, softer than a hard hold.
//!
//! Sources: `legado/plugins/LadspaEffect/swh/ladspa/{alias_1407,decimator_1202,smooth_decimate_1414,gsm_1215,vynil_1905}.c`
//! and `legado/plugins/LadspaEffect/cmt/cmt/src/lofi.cpp`, read there and ported from the C; the swh plugins are GPL
//! ("copyright GPL", Steve Harris), the cmt Lo Fi is GPL ("Copyright (c) 2001 David A. Bartold", Computer Music Toolkit
//! "Copyright (C) 2000 Richard W.E. Furse"). Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The arithmetic follows the compiled plugins (`build/plugins/ladspa/`, measured by the A/B in `tests/vinyl_lofi.rs`):
//! the C's float and double steps are kept where they differ, and the biquads' coefficients are computed in double as
//! the C's `biquad.h` does. `rand()` is taken as the Park-Miller sequence from seed 1, which the reference platform's
//! `rand()` is; each instance has its own sequence and its own noise seed (the C shares one per process).
//!
//! Departures from the C, all stated here:
//!  - the alias works on the absolute sample count (the C's parity restarts at every block, so its output depends
//!    on the block size when a block is odd; the A/B uses the renderer's even blocks, where they agree);
//!  - the decimator's and the smooth decimator's rates are the knob's fraction of the sample rate, the same Hz as the
//!    C's port at the sample rate (the LADSPA sample-rate hint);
//!  - the click table's entry 2048 is the peak (1.0), where the C reads an unset element (see `Vinyl::new`);
//!  - the GSM error bits and the decimator's sync read their random and tempo values at the piece, not per block.
//!
//! Controls glide, where the C steps them per block: the levels and mixes (drywet, level, mix, smoothing) move per frame
//! over the piece, the others per stretch of 16 frames (the knob's value at the stretch's middle). A knob that does not
//! move is its value, so the A/B cases are unchanged. The audio thread allocates nothing: the pop list of the Lo Fi is
//! reserved for its bound (`pop_capacity`), and the all-sound-off reset clears in place.
//!
//! Departure in reset: the C's `activate` keeps the Lo Fi's compressor gain, its pops and its bandwidth limiters' state.
//! Here `reset` returns the Lo Fi to the state of `new` (compressor gain 0.5, no pops, slew memories at zero), so an
//! all-sound-off starts it clean. The A/B cases are unaffected (they run from a fresh instance).
//!
//! The modes' memories are all kept, so a change of mode goes on from where the signal is (`adopt`). Reported latency:
//! 160 samples at 8 kHz in `gsm` mode (960 at 48 kHz), none elsewhere.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

mod gsm;

use gsm::Gsm;

pub const ID: &str = "vinyllofi";

/// The knobs, in the order of the schema's params (each plugin's own, by mode)
const YEAR: usize = 0;
const RPM: usize = 1;
const WARP: usize = 2;
const CRACKLE: usize = 3;
const WEAR: usize = 4;
const CRACKLING: usize = 5;
const OVERLOAD: usize = 6;
const BANDWIDTH: usize = 7;
const DRYWET: usize = 8;
const PASSES: usize = 9;
const ERROR: usize = 10;
const LEVEL: usize = 11;
const BITS: usize = 12;
const DECIM_RATE: usize = 13;
const MIX: usize = 14;
const SMOOTH_RATE: usize = 15;
const SMOOTHING: usize = 16;
const KEYS: [&str; 17] = [
    "year",
    "rpm",
    "warp",
    "crackle",
    "wear",
    "crackling",
    "overload",
    "bandwidth",
    "drywet",
    "passes",
    "error",
    "level",
    "bits",
    "decimRate",
    "mix",
    "smoothRate",
    "smoothing",
];

/// The modes, a choice field of the state (U30)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Vinyl,
    Lofi,
    Gsm,
    Alias,
    Decimator,
    SmoothDecimate,
}

impl Mode {
    pub const ALL: [Mode; 6] = [Mode::Vinyl, Mode::Lofi, Mode::Gsm, Mode::Alias, Mode::Decimator, Mode::SmoothDecimate];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Vinyl => "vinyl",
            Mode::Lofi => "lofi",
            Mode::Gsm => "gsm",
            Mode::Alias => "alias",
            Mode::Decimator => "decimator",
            Mode::SmoothDecimate => "smoothDecimate",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 6] = ["vinyl", "lofi", "gsm", "alias", "decimator", "smoothDecimate"];
/// The mode a new unit starts in
const DEFAULT_MODE: Mode = Mode::Vinyl;

/// The frames a stretch of the piece runs with one set of knob values (the controls glide in steps of this)
const GLIDE: usize = 16;

const SYNC_KEYS: [&str; 2] = ["free", "host"];
const DIVISION_KEYS: [&str; 4] = ["quarter", "eighth", "sixteenth", "thirtysecond"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.vinyllofi.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:vinyllofi", 1)
            .param(ParamSpec::new(KEYS[YEAR], 1900.0, 1990.0, 1990.0).unit("year"))
            .param(ParamSpec::new(KEYS[RPM], 33.0, 78.0, 33.0).unit("rpm"))
            .param(ParamSpec::new(KEYS[WARP], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[CRACKLE], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[WEAR], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[CRACKLING], 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[OVERLOAD], 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[BANDWIDTH], 1.0, 10_000.0, 8_000.0).unit("Hz"))
            .param(ParamSpec::new(KEYS[DRYWET], 0.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[PASSES], 0.0, 10.0, 1.0))
            .param(ParamSpec::new(KEYS[ERROR], 0.0, 30.0, 0.0))
            .param(ParamSpec::new(KEYS[LEVEL], 0.0, 1.0, 0.3))
            .param(ParamSpec::new(KEYS[BITS], 1.0, 24.0, 8.0).unit("bits"))
            .param(ParamSpec::new(KEYS[DECIM_RATE], 0.001, 1.0, 0.25))
            .param(ParamSpec::new(KEYS[MIX], 0.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[SMOOTH_RATE], 0.001, 1.0, 0.25))
            .param(ParamSpec::new(KEYS[SMOOTHING], 0.0, 1.0, 1.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE.key()))
            .field(FieldSpec::choice("sync", &SYNC_KEYS, SYNC_KEYS[0]))
            .field(FieldSpec::choice("division", &DIVISION_KEYS, DIVISION_KEYS[0])),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// The C's helpers: float flush, the rounding of `f_round`, `f_clamp`, `LIN_INTERP`, `cube_interp`, `biquad.h`

/// `rand()` of the reference platform: Park-Miller from seed 1 (the minimal standard generator)
#[derive(Clone, Debug)]
struct Rand {
    x: u32,
}

impl Rand {
    fn new() -> Rand {
        Rand { x: 1 }
    }

    /// The next `rand()`, in 1 to 2^31 - 2
    fn next(&mut self) -> u32 {
        self.x = ((u64::from(self.x) * 16_807) % 2_147_483_647) as u32;
        self.x
    }
}

/// `f_round` of the C: round to the nearest integer, ties to even (the magic-number add does that)
fn f_round(x: f32) -> i32 {
    x.round_ties_even() as i32
}

/// `f_clamp` of `ladspa-util.h`, as written there
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut x = x1 + a + b;
    x -= x2;
    x * 0.5
}

/// `LIN_INTERP(f, a, b)` of the C: `a + f (b - a)`
fn lin_interp(f: f32, a: f32, b: f32) -> f32 {
    a + f * (b - a)
}

/// `cube_interp` of `ladspa-util.h`
fn cube_interp(fr: f32, inm1: f32, inp: f32, inp1: f32, inp2: f32) -> f32 {
    inp + 0.5
        * fr
        * (inp1 - inm1 + fr * (4.0 * inp1 + 2.0 * inm1 - 5.0 * inp - inp2 + fr * (3.0 * (inp - inp1) - inm1 + inp2)))
}

/// `flush_to_zero` of `biquad.h`: a value under 2^-111 in magnitude (exponent field under 16) is zero
fn flush_to_zero(y: f32) -> f32 {
    if (y.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { y }
}

/// `LIMIT(v, l, u)` of the C macros
fn limit(v: f32, l: f32, u: f32) -> f32 {
    if v < l {
        l
    } else if v > u {
        u
    } else {
        v
    }
}

/// A biquad (`util/biquad.h`, single precision coefficients and memories)
#[derive(Clone, Copy, Debug, Default)]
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
    fn run(&mut self, x: f32) -> f32 {
        let y = self.a2.mul_add(
            self.y2,
            self.a1.mul_add(self.y1, self.b2.mul_add(self.x2, self.b1.mul_add(self.x1, self.b0 * x))),
        );
        let y = flush_to_zero(y);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    /// `lp_set_params`: a low-pass with bandwidth `bw` in octaves (computed in double, stored in single)
    fn set_lowpass(&mut self, fc: f32, bw: f32, fs: f32) {
        let omega = (2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs)) as f32;
        let sn = f64::from(omega).sin() as f32;
        let cs = f64::from(omega).cos() as f32;
        let ln2_2 = std::f64::consts::LN_2 / 2.0;
        let alpha = (f64::from(sn) * (ln2_2 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh()) as f32;
        let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
        self.b0 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
        self.b1 = (f64::from(a0r) * (1.0 - f64::from(cs))) as f32;
        self.b2 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
        self.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
        self.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
    }

    /// `hp_set_params`: a high-pass, as `set_lowpass`
    fn set_highpass(&mut self, fc: f32, bw: f32, fs: f32) {
        let omega = (2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs)) as f32;
        let sn = f64::from(omega).sin() as f32;
        let cs = f64::from(omega).cos() as f32;
        let ln2_2 = std::f64::consts::LN_2 / 2.0;
        let alpha = (f64::from(sn) * (ln2_2 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh()) as f32;
        let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
        self.b0 = (f64::from(a0r) * (1.0 + f64::from(cs)) * 0.5) as f32;
        self.b1 = (f64::from(a0r) * -(1.0 + f64::from(cs))) as f32;
        self.b2 = (f64::from(a0r) * (1.0 + f64::from(cs)) * 0.5) as f32;
        self.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
        self.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
    }

    /// `hs_set_params`: the high shelf of the GSM simulator's pre-filter (single precision throughout, as the C)
    fn set_highshelf(&mut self, fc: f32, gain: f32, slope: f32, fs: f32) {
        let w = (2.0 * std::f64::consts::PI * f64::from(limit(fc, 1.0, fs / 2.0)) / f64::from(fs)) as f32;
        let cw = w.cos();
        let sw = w.sin();
        let a = 10.0f32.powf(gain * 0.025);
        let b = (((1.0 + a * a) / limit(slope, 0.0001, 1.0)) - ((a - 1.0) * (a - 1.0))) as f64;
        let b = b.sqrt() as f32;
        let apc = cw * (a + 1.0);
        let amc = cw * (a - 1.0);
        let bs = b * sw;
        let a0r = 1.0 / (a + 1.0 - amc + bs);
        self.b0 = a0r * a * (a + 1.0 + amc + bs);
        self.b1 = a0r * -2.0 * a * (a - 1.0 + apc);
        self.b2 = a0r * a * (a + 1.0 + amc - bs);
        self.a1 = a0r * -2.0 * (a - 1.0 - apc);
        self.a2 = a0r * (-a - 1.0 + amc + bs);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// VyNil (swh `vynil_1905.c`)

const CLICK_SIZE: usize = 4096;
const CLICK_MASK: i32 = (CLICK_SIZE - 1) as i32;
/// `RAND_MAX` of the reference platform
const RAND_MAX: f32 = 2_147_483_647.0;

/// The VyNil's state (stereo)
#[derive(Clone, Debug)]
struct Vinyl {
    fs: f32,
    buf_m: Vec<f32>,
    buf_s: Vec<f32>,
    mask: usize,
    pos: usize,
    click_buf: Vec<f32>,
    /// `fixp16`: the position of the click in its table (the high half is the index), and its step
    click_pos: i32,
    click_omega: i32,
    click_gain: f32,
    phi: f32,
    sample_cnt: u32,
    def: f32,
    def_target: f32,
    lowp_m: Biquad,
    lowp_s: Biquad,
    highp: Biquad,
    noise_filt: Biquad,
    /// The C's `noise()` seed (static; here per instance)
    noise_seed: u32,
    rng: Rand,
}

/// The VyNil's knobs, worked out per piece
#[derive(Clone, Copy, Debug)]
struct VinylKnobs {
    year: f32,
    rpm: f32,
    warp: f32,
    click: f32,
    wear: f32,
}

/// `df(x)` of the C: a sine mapped to 0..1
fn df(x: f32) -> f32 {
    (x.sin() + 1.0) * 0.5
}

impl Vinyl {
    fn new(fs: f32, rate: u32) -> Vinyl {
        // the buffer: a power of two of at least 4096 frames, and 0.1 s of the rate
        let mut size = 4096usize;
        while (size as f64) < f64::from(rate) * 0.1 {
            size *= 2;
        }
        let mut click_buf = vec![0.0f32; CLICK_SIZE];
        for (i, c) in click_buf.iter_mut().enumerate().take(CLICK_SIZE / 2) {
            // the rising half: (i / 2048) to the eighth power
            let mut v = (i as f64 / (CLICK_SIZE / 2) as f64) as f32;
            v *= v;
            v *= v;
            v *= v;
            *c = v;
        }
        // the falling half mirrors the rising one. The C reads its entry 2048 from its own unset element (the
        // mirror of 2048 is 2048); it is the peak here
        click_buf[CLICK_SIZE / 2] = 1.0;
        for i in CLICK_SIZE / 2 + 1..CLICK_SIZE {
            click_buf[i] = click_buf[CLICK_SIZE - i];
        }
        Vinyl {
            fs,
            buf_m: vec![0.0; size],
            buf_s: vec![0.0; size],
            mask: size - 1,
            pos: 0,
            click_buf,
            click_pos: 0,
            click_omega: 0,
            click_gain: 0.0,
            phi: 0.0,
            sample_cnt: 0,
            def: 0.0,
            def_target: 0.0,
            lowp_m: Biquad::default(),
            lowp_s: Biquad::default(),
            highp: Biquad::default(),
            noise_filt: Biquad::default(),
            noise_seed: 23,
            rng: Rand::new(),
        }
    }

    fn reset(&mut self) {
        self.buf_m.fill(0.0);
        self.buf_s.fill(0.0);
        self.pos = 0;
        self.click_pos = 0;
        self.click_omega = 0;
        self.click_gain = 0.0;
        self.phi = 0.0;
        self.sample_cnt = 0;
        self.def = 0.0;
        self.def_target = 0.0;
        self.lowp_m = Biquad::default();
        self.lowp_s = Biquad::default();
        self.highp = Biquad::default();
        self.noise_filt = Biquad::default();
        self.noise_seed = 23;
        self.rng = Rand::new();
    }

    /// The C's `noise()`: the seed's linear congruence, scaled to -1..1
    fn noise(&mut self) -> f32 {
        self.noise_seed = self.noise_seed.wrapping_mul(196_314_165).wrapping_add(907_633_515);
        self.noise_seed as f32 / 2_147_483_648.0 - 1.0
    }

    fn process(&mut self, k: VinylKnobs, frames: &mut [[f32; 2]]) {
        let fs = self.fs;
        // angular velocity of the platter * 16
        let omega = 960.0f32 / (k.rpm * fs);
        let age = (2000.0f32 - k.year) * 0.01f32;
        let click_prob =
            (((age * age * RAND_MAX) / 10.0) as f64 + f64::from(k.click) * 0.02 * f64::from(RAND_MAX)) as u32;
        let noise_amp = (k.click + k.wear * 0.3) * 0.12 + (1993.0f32 - k.year) * 0.0031;
        let bandwidth = (k.year - 1880.0) * (k.rpm * 1.9);
        let noise_bandwidth =
            (f64::from(bandwidth) * (0.25 - f64::from(k.wear) * 0.02) + f64::from(k.click) * 200.0 + 300.0) as f32;
        let stereo = f_clamp((k.year - 1940.0) * 0.02, 0.0, 1.0);
        let wrap_gain = age * 3.1 + 0.05;
        let wrap_bias = age * 0.1;

        self.lowp_m.set_lowpass((f64::from(bandwidth) * (1.0 - f64::from(k.wear) * 0.86)) as f32, 2.0, fs);
        self.lowp_s.set_lowpass((f64::from(bandwidth) * (1.0 - f64::from(k.wear) * 0.89)) as f32, 2.0, fs);
        self.highp.set_highpass((f64::from(2000.0f32 - k.year) * 8.0) as f32, 1.5, fs);
        self.noise_filt.set_lowpass(noise_bandwidth, (4.0 + f64::from(k.wear) * 2.0) as f32, fs);

        let mut deflec = self.def;
        let mut deflec_target = self.def_target;
        let mask = self.mask;
        for frame in frames.iter_mut() {
            if self.sample_cnt & 15 == 0 {
                let ang = (f64::from(self.phi * 2.0) * std::f64::consts::PI) as f32;
                let w = k.warp * (2000.0 - k.year) * 0.01;
                deflec_target = w * df(ang) * 0.5 + w * w * df(2.0 * ang) * 0.31 + w * w * w * df(3.0 * ang) * 0.129;
                self.phi += omega;
                while self.phi > 1.0 {
                    self.phi -= 1.0;
                }
                let r = self.rng.next();
                if f64::from(r) < f64::from(click_prob) {
                    let r2 = self.rng.next();
                    self.click_omega = (((r2 >> 6) + 1000) as f32 * k.rpm) as i32;
                    self.click_gain = noise_amp * 5.0 * self.noise();
                }
            }
            deflec = deflec * 0.1 + deflec_target * 0.9;

            // mid and side
            self.buf_m[self.pos] = frame[0] + frame[1];
            self.buf_s[self.pos] = frame[0] - frame[1];

            // the surface's warping: a fractional read of the groove
            let mut ofs = fs * 0.009 * deflec;
            let o1 = ofs.floor() as i64;
            let o2 = ofs.ceil() as i64;
            ofs -= o1 as f32;
            let p = self.pos as i64;
            let i1 = ((p - o1 - 1) as usize) & mask;
            let i2 = ((p - o2 - 1) as usize) & mask;
            let mut src_m = lin_interp(ofs, self.buf_m[i1], self.buf_m[i2]);
            let src_s = lin_interp(ofs, self.buf_s[i1], self.buf_s[i2]);

            let idx = ((self.click_pos >> 16) & CLICK_MASK) as usize;
            let click = self.click_buf[idx] * self.click_gain;
            src_m = self.lowp_m.run(src_m + click);

            // the waveshaper
            src_m = lin_interp(age, src_m, (src_m * wrap_gain + wrap_bias).sin());

            // the output's high-pass, the hiss and the click
            let hp = self.highp.run(src_m);
            let n = self.noise();
            let hiss = self.noise_filt.run(n) * noise_amp;
            src_m = hp + hiss + self.click_buf[idx] * self.click_gain * 0.5;

            // the stereo separation
            let src_s = self.lowp_s.run(src_s) * stereo;

            frame[0] = (src_s + src_m) * 0.5;
            frame[1] = (src_m - src_s) * 0.5;

            self.pos = (self.pos + 1) & mask;
            self.click_pos = self.click_pos.wrapping_add(self.click_omega);
            if ((self.click_pos >> 16) as i16) as i32 >= CLICK_SIZE as i32 {
                self.click_pos = 0;
                self.click_omega = 0;
            }
            self.sample_cnt = self.sample_cnt.wrapping_add(1);
        }
        self.def = deflec;
        self.def_target = deflec_target;
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Lo Fi (cmt `lofi.cpp`, stereo, one compressor and one pop list for both channels)

/// A crackle or a loud pop: where it is in its run (0 to 1), its step, its amplitude and its power
#[derive(Clone, Copy, Debug)]
struct Pop {
    x: f32,
    dx: f32,
    amp: f32,
    pwr: f32,
}

/// The record: the pops, newest last (the C's list is newest first, and is summed that way)
#[derive(Clone, Debug)]
struct Record {
    rate: i32,
    amount: i32,
    pops: Vec<Pop>,
    rng: Rand,
}

impl Record {
    fn process(&mut self, mut sample: f32) -> f32 {
        let rate = self.rate;
        // add some crackle
        if self.rng.next() as i32 % rate < rate * self.amount / 4000 {
            let dx = ((self.rng.next() % 1500) as f64 + 500.0) / f64::from(rate);
            let amp = (self.rng.next() % 50) as f64 / 10000.0;
            self.pops.push(Pop { x: 0.0, dx: dx as f32, amp: amp as f32, pwr: 1.0 });
        }
        // add some loud pops
        if self.rng.next() as i32 % (rate * 10) < rate * self.amount / 400_000 {
            let dx = ((self.rng.next() % 500) as f64 + 2500.0) / f64::from(rate);
            let amp = (self.rng.next() % 100) as f64 / 400.0 + 0.5;
            let pwr = (self.rng.next() % 50) as f64 / 20.0;
            self.pops.push(Pop { x: 0.0, dx: dx as f32, amp: amp as f32, pwr: pwr as f32 });
        }
        // compute the pops, newest first, dropping the ones that have run out
        let mut i = self.pops.len();
        while i > 0 {
            i -= 1;
            let pop = self.pops[i];
            let shape = if pop.x >= 0.5 {
                ((1.0 - f64::from(pop.x)) * 2.0).powf(f64::from(pop.pwr))
            } else {
                (f64::from(pop.x) * 2.0).powf(f64::from(pop.pwr))
            };
            sample = (f64::from(sample) + (shape - 0.5) * f64::from(pop.amp)) as f32;
            let x = pop.x + pop.dx;
            if f64::from(x) > 1.0 {
                self.pops.remove(i);
            } else {
                self.pops[i].x = x;
            }
        }
        sample
    }
}

/// The compressor (`lofi.cpp`'s): a gain that falls fast when the signal is over the threshold of 0.5 and rises slowly
#[derive(Clone, Debug)]
struct Compressor {
    amp: f64,
    up: f64,
    down: f64,
    vol: f32,
    clamp_hi: f32,
    clamp_lo: f32,
}

impl Compressor {
    fn new(rate: i32, clamp: f32) -> Compressor {
        Compressor {
            amp: 0.5,
            up: 1.0 / 0.5f64.powf(20.0 / f64::from(rate)),
            down: 0.5f64.powf(50.0 / f64::from(rate)),
            vol: 0.5,
            clamp_hi: clamp,
            clamp_lo: (1.0 / f64::from(clamp)) as f32,
        }
    }

    fn set_clamp(&mut self, clamp: f32) {
        self.clamp_hi = clamp;
        self.clamp_lo = (1.0 / f64::from(clamp)) as f32;
    }

    fn process(&mut self, sample: f32) -> f32 {
        let sample = (f64::from(sample) * self.amp) as f32;
        if sample.abs() > self.vol {
            self.amp *= self.down;
            if self.amp < f64::from(self.clamp_lo) {
                self.amp = f64::from(self.clamp_lo);
            }
        } else {
            self.amp *= self.up;
            if self.amp > f64::from(self.clamp_hi) {
                self.amp = f64::from(self.clamp_hi);
            }
        }
        sample
    }
}

/// The op-amp's slew limit: the output moves toward the input by at most `dx` per sample
#[derive(Clone, Copy, Debug)]
struct Slew {
    x: f32,
    dx: f32,
}

impl Slew {
    fn process(&mut self, sample: f32) -> f32 {
        let s = if sample >= self.x {
            let up = self.x + self.dx;
            if up < sample { up } else { sample }
        } else {
            let down = self.x - self.dx;
            if down > sample { down } else { sample }
        };
        self.x = s;
        s
    }
}

/// The soft distortion of the C
fn distort(x: f32) -> f32 {
    if x > 0.0 { (x * 1.0) / (x + 1.0) * 2.0 } else { -(-x * 1.0) / (-x + 1.0) * 2.0 }
}

#[derive(Clone, Debug)]
struct LoFi {
    rate: i32,
    comp: Compressor,
    slew: [Slew; 2],
    record: Record,
}

/// The most pops alive at once, so that the list never grows on the audio thread: a crackle lives at most `rate / 500`
/// calls of `Record::process` (its step is at least `500 / rate`) and a loud pop at most `rate / 2500`, and each call
/// starts at most one of each
fn pop_capacity(rate2: i32) -> usize {
    rate2 as usize / 250 + 16
}

impl LoFi {
    fn new(rate: u32) -> LoFi {
        let r2 = (rate * 2) as i32;
        LoFi {
            rate: rate as i32,
            comp: Compressor::new(r2, 1.6),
            slew: [Slew { x: 0.0, dx: 8000.0 / rate as f32 }; 2],
            record: Record { rate: r2, amount: 0, pops: Vec::with_capacity(pop_capacity(r2)), rng: Rand::new() },
        }
    }

    /// The state of `new`, in place: the audio thread's all-sound-off resets the unit, and it allocates nothing
    fn reset(&mut self) {
        let r2 = self.rate * 2;
        self.comp = Compressor::new(r2, 1.6);
        self.slew = [Slew { x: 0.0, dx: 8000.0 / self.rate as f32 }; 2];
        self.record.amount = 0;
        self.record.pops.clear();
        self.record.rng = Rand::new();
    }

    fn process(&mut self, crackling: f32, overload: f32, bandwidth: f32, frames: &mut [[f32; 2]]) {
        for s in &mut self.slew {
            s.dx = bandwidth / self.rate as f32;
        }
        let clamp: f32 = if overload > 99.0 { 100.0 } else { (100.0 / (100.0 - f64::from(overload))) as f32 };
        self.comp.set_clamp(clamp);
        self.record.amount = crackling as i32;
        for frame in frames.iter_mut() {
            let mut l = self.comp.process(frame[0]);
            let mut r = self.comp.process(frame[1]);
            l = self.slew[0].process(l);
            r = self.slew[1].process(r);
            l = distort(l);
            r = distort(r);
            l = self.record.process(l);
            r = self.record.process(r);
            frame[0] = l;
            frame[1] = r;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The mono tools (each side of the channel is one instance of the C)

/// The GSM simulator's knobs, per piece
#[derive(Clone, Copy, Debug)]
struct GsmParams {
    drywet: f32,
    passes: i32,
    error: i32,
}

/// The GSM simulator's side (`gsm_1215.c`'s run, one side)
#[derive(Debug)]
struct GsmSide {
    /// the 8 kHz samples' worth of 1 sample at the rate
    resamp: usize,
    rsf: f32,
    count: usize,
    src: [i16; 160],
    dst: [i16; 163],
    dry: Vec<f32>,
    pre: Biquad,
    codec: Box<Gsm>,
    rng: Rand,
}

const SCALE_R: f32 = 0.0000305175;
const GSM_BITS: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

impl GsmSide {
    fn new(rate: u32) -> GsmSide {
        let resamp = (rate / 8000).max(1) as usize;
        let mut pre = Biquad::default();
        pre.set_highshelf(3500.0, -50.0, 0.7, rate as f32);
        GsmSide {
            resamp,
            rsf: 32768.0 / resamp as f32,
            count: 0,
            src: [0; 160],
            dst: [0; 163],
            dry: vec![0.0; 160 * resamp],
            pre,
            codec: Box::new(Gsm::new()),
            rng: Rand::new(),
        }
    }

    fn latency(&self) -> u32 {
        (160 * self.resamp) as u32
    }

    fn reset(&mut self, rate: u32) {
        self.codec.reset();
        self.count = 0;
        self.src = [0; 160];
        self.dst = [0; 163];
        self.dry.fill(0.0);
        self.pre.x1 = 0.0;
        self.pre.x2 = 0.0;
        self.pre.y1 = 0.0;
        self.pre.y2 = 0.0;
        self.rng = Rand::new();
        let _ = rate;
    }

    /// One sample of this side (the C's loop body)
    fn step(&mut self, x: f32, p: &GsmParams) -> f32 {
        let block = 160 * self.resamp;
        // oversample into the buffer, down to about 8 kHz, 13 bits
        let v = f_round(self.pre.run(x) * self.rsf);
        let k = self.count / self.resamp;
        self.src[k] = (i32::from(self.src[k]) + v) as i16;

        // interpolate the output, so it does not sound totally awful
        let part = self.count as f32 / self.resamp as f32 - k as f32;
        let d = &self.dst;
        let wet = cube_interp(part, f32::from(d[k]), f32::from(d[k + 1]), f32::from(d[k + 2]), f32::from(d[k + 3]));
        let out = wet * SCALE_R * p.drywet + self.dry[self.count] * (1.0 - p.drywet);

        // the delayed dry buffer
        self.dry[self.count] = x;
        self.count += 1;

        if self.count >= block {
            self.count = 0;
            self.dst[0] = self.dst[160];
            self.dst[1] = self.dst[161];
            self.dst[2] = self.dst[162];
            let mut frame = [0u8; 33];
            let mut block_in = self.src;
            for j in 0..p.passes.max(0) {
                // the first pass codes the block, the next ones the decoded output of the one before
                if j > 0 {
                    block_in.copy_from_slice(&self.dst[3..163]);
                }
                self.codec.encode(&block_in, &mut frame);
                // the simulated transmission errors: a random bit of a random byte of the frame flips
                for _ in 0..p.error.max(0) {
                    let bit = GSM_BITS[(self.rng.next() % 8) as usize];
                    let at = 1 + (self.rng.next() % 32) as usize;
                    frame[at] ^= bit;
                }
                let mut decoded = [0i16; 160];
                self.codec.decode(&frame, &mut decoded);
                self.dst[3..163].copy_from_slice(&decoded);
            }
            if p.passes <= 0 {
                for j in 0..160 {
                    self.dst[j + 3] = self.src[j];
                }
            }
            self.src = [0; 160];
        }
        out
    }
}

/// The per-side memories of the mono tools: the alias's parity, the decimator's hold, the smooth decimator's buffer
#[derive(Clone, Copy, Debug, Default)]
struct MonoSide {
    alias_n: u64,
    dec_count: f32,
    dec_last: f32,
    smooth_buf: [f32; 8],
    smooth_pos: usize,
    smooth_accum: f32,
}

/// The decimator's settings, per piece
#[derive(Clone, Copy, Debug)]
struct DecParams {
    step: f32,
    stepr: f32,
    ratio: f32,
    mix: f32,
}

/// Swh Decimator's sample and hold, with the bit depth's rounding (`decimator_1202.c`'s run, one side), and the mix
fn decimate(m: &mut MonoSide, x: f32, p: &DecParams) -> f32 {
    m.dec_count += p.ratio;
    if m.dec_count >= 1.0 {
        m.dec_count -= 1.0;
        let sign = if x < 0.0 { -1.0 } else { 1.0 };
        let arg = (f64::from(x) + sign * f64::from(p.step) * 0.5) * f64::from(p.stepr);
        let delta = (arg.fract() * f64::from(p.step)) as f32;
        m.dec_last = x - delta;
    }
    let wet = m.dec_last;
    if p.mix >= 1.0 { wet } else { x + (wet - x) * p.mix }
}

/// Swh Smooth Decimator (`smooth_decimate_1414.c`'s run, one side): `inc` is the held samples' step, `smooth` the mix
/// of the cubic interpolation
fn smooth_decimate(m: &mut MonoSide, x: f32, inc: f32, smooth: f32) -> f32 {
    m.smooth_accum += inc;
    if m.smooth_accum >= 1.0 {
        m.smooth_accum -= 1.0;
        m.smooth_pos = (m.smooth_pos + 1) & 7;
        m.smooth_buf[m.smooth_pos] = x;
    }
    let bp = m.smooth_pos;
    let b3 = m.smooth_buf[bp.wrapping_sub(3) & 7];
    let b2 = m.smooth_buf[bp.wrapping_sub(2) & 7];
    let b1 = m.smooth_buf[bp.wrapping_sub(1) & 7];
    let b0 = m.smooth_buf[bp];
    let smoothed = cube_interp(m.smooth_accum, b3, b2, b1, b0);
    lin_interp(smooth, b3, smoothed)
}

/// Swh Aliasing (`alias_1407.c`'s run, one side): every odd sample is multiplied by `coef`
fn alias(m: &mut MonoSide, x: f32, coef: f32) -> f32 {
    let y = if m.alias_n % 2 == 1 { x * coef } else { x };
    m.alias_n = m.alias_n.wrapping_add(1);
    y
}

// ---------------------------------------------------------------------------------------------------------------------
// The unit

/// The unit's choice fields, read at the build (a change rebuilds the unit, and the sound is adopted)
fn sync_from(key: &str) -> Option<bool> {
    match key {
        "free" => Some(false),
        "host" => Some(true),
        _ => None,
    }
}

/// Steps per beat of a tempo-locked hold
fn division_from(key: &str) -> Option<f64> {
    match key {
        "quarter" => Some(1.0),
        "eighth" => Some(2.0),
        "sixteenth" => Some(4.0),
        "thirtysecond" => Some(8.0),
        _ => None,
    }
}

/// The unit's algorithm: every mode's memories are kept, so a change of mode goes on from where the signal is
#[derive(Debug)]
pub struct VinylLofi {
    knobs: Knobs<17>,
    mode: Mode,
    sync: bool,
    per_beat: f64,
    rate: u32,
    bpm: f64,
    vinyl: Vinyl,
    lofi: LoFi,
    gsm: [GsmSide; 2],
    mono: [MonoSide; 2],
}

impl VinylLofi {
    fn new(knobs: Knobs<17>, mode: Mode, sync: bool, per_beat: f64, rate: u32) -> VinylLofi {
        let fs = rate as f32;
        VinylLofi {
            knobs,
            mode,
            sync,
            per_beat,
            rate,
            bpm: 120.0,
            vinyl: Vinyl::new(fs, rate),
            lofi: LoFi::new(rate),
            gsm: [GsmSide::new(rate), GsmSide::new(rate)],
            mono: [MonoSide::default(); 2],
        }
    }

    /// The hold's rate in Hz: the tempo's steps when synced, else the knob's fraction of the sample rate
    fn decimate_rate(&self) -> f32 {
        if self.sync { (self.bpm / 60.0 * self.per_beat) as f32 } else { self.knobs.get(DECIM_RATE) * self.rate as f32 }
    }
}

impl Effect for VinylLofi {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn transport(&mut self, t: &crate::effect::Transport) {
        self.bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // the controls glide across the piece: each stretch of `GLIDE` frames runs with the knobs' values at its
        // middle (a knob that does not move is its value, so the A/B cases, with their knobs still, are unchanged)
        let n = frames.len();
        let mut at = 0;
        while at < n {
            let end = (at + GLIDE).min(n);
            let middle = (at + end) / 2;
            let mut now = [0.0f32; 17];
            for (i, v) in now.iter_mut().enumerate() {
                *v = self.knobs.ramp(i).at(middle, n);
            }
            self.process_stretch(Knobs::from_values(now), &mut frames[at..end], at, n);
            at = end;
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.vinyl.reset();
        self.lofi.reset();
        for g in &mut self.gsm {
            g.reset(self.rate);
        }
        self.mono = [MonoSide::default(); 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.vinyl, &mut old.vinyl);
        std::mem::swap(&mut self.lofi, &mut old.lofi);
        std::mem::swap(&mut self.gsm, &mut old.gsm);
        std::mem::swap(&mut self.mono, &mut old.mono);
        self.bpm = old.bpm;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        if self.mode == Mode::Gsm { self.gsm[0].latency() } else { 0 }
    }
}

impl VinylLofi {
    /// One stretch of the piece (its frames start at `at` of a piece of `n` frames), with the knobs of its middle; the
    /// levels and mixes (drywet, level, mix, smoothing) glide per frame over the piece
    fn process_stretch(&mut self, k: Knobs<17>, frames: &mut [[f32; 2]], at: usize, n: usize) {
        let rate_f = self.rate as f32;
        let (drywet, level, mix, smoothing) =
            (self.knobs.ramp(DRYWET), self.knobs.ramp(LEVEL), self.knobs.ramp(MIX), self.knobs.ramp(SMOOTHING));
        match self.mode {
            Mode::Vinyl => {
                let knobs = VinylKnobs {
                    year: k.get(YEAR),
                    rpm: k.get(RPM),
                    warp: k.get(WARP),
                    click: k.get(CRACKLE),
                    wear: k.get(WEAR),
                };
                self.vinyl.process(knobs, frames);
            }
            Mode::Lofi => self.lofi.process(k.get(CRACKLING), k.get(OVERLOAD), k.get(BANDWIDTH), frames),
            Mode::Gsm => {
                let (passes, error) = (f_round(k.get(PASSES)), f_round(k.get(ERROR)));
                for (j, frame) in frames.iter_mut().enumerate() {
                    let p = GsmParams { drywet: drywet.at(at + j, n), passes, error };
                    for s in 0..2 {
                        frame[s] = self.gsm[s].step(frame[s], &p);
                    }
                }
            }
            Mode::Alias => {
                for (j, frame) in frames.iter_mut().enumerate() {
                    let coef = 1.0f32 - 2.0 * level.at(at + j, n);
                    for s in 0..2 {
                        frame[s] = alias(&mut self.mono[s], frame[s], coef);
                    }
                }
            }
            Mode::Decimator => {
                let bits = k.get(BITS);
                let (step, stepr) = if bits >= 31.0 || bits < 1.0 {
                    (0.0f32, 1.0f32)
                } else {
                    let step = 0.5f64.powf(f64::from(bits - 0.999)) as f32;
                    (step, 1.0 / step)
                };
                let fs = self.decimate_rate();
                let ratio = if fs >= rate_f { 1.0 } else { fs / rate_f };
                for (j, frame) in frames.iter_mut().enumerate() {
                    let p = DecParams { step, stepr, ratio, mix: mix.at(at + j, n) };
                    for s in 0..2 {
                        frame[s] = decimate(&mut self.mono[s], frame[s], &p);
                    }
                }
            }
            Mode::SmoothDecimate => {
                let rate_hz = k.get(SMOOTH_RATE) * rate_f;
                let inc = f_clamp(rate_hz / rate_f, 0.0, 1.0);
                for (j, frame) in frames.iter_mut().enumerate() {
                    let smooth = smoothing.at(at + j, n);
                    for s in 0..2 {
                        frame[s] = smooth_decimate(&mut self.mono[s], frame[s], inc, smooth);
                    }
                }
            }
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?;
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let sync = view.choice("sync", sync_from)?;
    let per_beat = view.choice("division", division_from)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(VinylLofi::new(knobs, mode, sync, per_beat, rate)))
}
