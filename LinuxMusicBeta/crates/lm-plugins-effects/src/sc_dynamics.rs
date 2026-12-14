//! SC Series Dynamics: the feed-forward compressors and expander of Steve Harris's swh-plugins (the LADSPA set of the
//! legacy program) as one unit, with a mode choice among them: SC1 (mono), SC2 (mono, with a key), SC3 (stereo with a
//! key and a chain balance), SC4 (stereo, RMS/peak), SC4m (the SC4 for one signal), SE4 (stereo expander, RMS/peak)
//! and the Dyson compressor (a peak-limited auto-level squash). Ported from the C of `legado/plugins/LadspaEffect/swh`
//! (`sc1_1425.c`, `sc2_1426.c`, `sc3_1427.c`, `sc4_1882.c`, `sc4m_1916.c`, `se4_1883.c`, `dyson_compress_1403.c`, and
//! their `util/db.c`, `util/rms.c` and `ladspa-util.h` helpers; the XML files give the run code and the ports).
//! The copyright: swh-plugins, "Steve Harris", GPL as the sources state; the Dyson code is "Copyright (c) 1996, John S.
//! Dyson", under the two-clause BSD licence the source carries (its notice is kept in the source's own file). Ported to
//! Rust; distributed under the program's GPL-2.0-or-later.
//!
//! Signal path, per sample, as the originals have it:
//! - the detector (the compressors' and the expander's): the level squared into a running sum; every four samples the
//!   sum's root mean square over a 64-sample window (`rms_env`) becomes the RMS envelope, and the envelope follows it
//!   with an attack and a release, with the coefficients of a 256-entry table over the attack and release times. The
//!   "dual" detectors (SC4, SC4m, SE4) follow the RMS and the peak of the level separately and mix them (RMS/peak
//!   from 0 = RMS to 1 = peak), the two followers getting the table's attack and release. The "simple" ones (SC1,
//!   SC2, SC3) follow the RMS alone;
//! - the static curve: unity under the threshold less the knee radius, a quadratic curve across the knee (its width
//!   twice the radius, centred on the threshold), and above it the slope `(ratio - 1) / ratio` for compressors and
//!   `ratio / (ratio - 1)` for the expander, in dB;
//! - the gain smoothed sample by sample with the attack's coefficient a quarter of the time (`ga * 0.25`);
//! - the output: the input times the gain times the makeup (compressors) or the attenuation (SE4).
//!
//! Stereo: SC3, SC4 and SE4 are linked (one detector, both sides), SC1, SC2, SC4m and the Dyson compressor are one copy
//! per side (a mono channel is the same signal on both sides, so the mean is the one signal's result). SC2's key is the
//! key of each side; SC3's key is the key's mean (its sidechain is mono), and with no key routed each one hears its own
//! signal, as the LADSPA host's unconnected input would not (the program's convention for a key).
//!
//! The decibel conversions are the originals' table interpolations (`db2lin`, `lin2db`, 1024 entries each over the same
//! ranges, linear), `f_round` is the originals' round-half-even trick, and the Dyson compressor's `f_exp` is their cubic
//! `2^x` approximation: the port reproduces them. The originals are compiled with `-ffast-math` (the swh CMake file),
//! and that build takes two of these integer parts as the value rounded to nearest, where the sources say the cell
//! below it (the 0.5 is folded into the magic constant of `f_round`): `lin2db`'s cell and `f_pow2`'s integer part. The
//! port takes those as the build does, since the A/B is against the build; the rest of that build's arithmetic differs
//! only by rounding (about 1e-6).
//!
//! Parameters: the union of the modes' controls, with the ranges of the widest of them: `attack` (ms), `release` (ms),
//! `threshold` (dB), `ratio`, `knee` (dB), `makeup` (dB, the compressors), `rmsPeak` (0 to 1), `chainBalance` (SC3),
//! `attenuation` (dB, SE4), and the Dyson's `peakLimit` (dB), `dysonRelease` (s), `fastRatio` and `slowRatio` (0 to 1).
//! Each mode keeps to its own original's ranges: SC1, SC2 and SC3 take an attack from 2 ms and a ratio up to 10, as
//! their LADSPA ports do. The choice `mode` is read at the build (a change takes a new unit). The defaults are musical
//! ones, not the LADSPA defaults (threshold 0 dB and ratio 1 are inert: SC4 at them passes its input unchanged): attack
//! 101.125 ms, release 401 ms, threshold -18 dB, ratio 3, knee 3.25 dB, makeup 0 dB, the Dyson peak limit -6 dB (at 0 dB
//! its target is the full scale and a hot signal passes unchanged). One ratio serves every mode, so SE4
//! starts at 3 too (its expansion is 1.5 at that ratio). The A/B cases give the originals' values explicitly.
//!
//! Latency: none, except the Dyson compressor, whose look-ahead is its delay line of 1000 samples (the original reads its
//! output 999 samples behind its input: the port reports that, as the original does in its output).
//!
//! The live frame: the detector's level in dB (`amplitude` in the originals) and the gain applied in dB (`gain reduction`
//! and `gain expansion`); for the Dyson compressor the level is the input's RMS, and the gain the total gain. For a
//! stereo channel of one copy per side, the level is the louder side's and the gain the deeper one's. Two little-endian
//! `f32`s.
//!
//! Corrections of the originals, each stated where it is made: SC4m's peak follower takes the signed level in the
//! original (so it ends negative on the negative half of a wave, and the mix with RMS/peak above 0 goes wrong); the port
//! takes the level's magnitude, as SC4 does. With RMS/peak at 0 (the default) the two are the same.
//!
//! Departures of the port (none changes a steady output): the makeup (SE4's attenuation), the threshold, the ratio and
//! the knee glide over 5 ms along a smoothstep when they are turned, where the originals take them at each run's start,
//! so a turn is never a step (the curve is recomputed per sample from the glided values); a non-finite input sample (or
//! key sample) reads as silence, since the originals' running sums would keep a NaN for ever (the swh build has no
//! guard); and SE4's ratio is kept above 1.001 (at exactly 1 the expander's slope is infinite). The A/B cases hold their
//! controls still, so the references are unchanged.

use std::sync::LazyLock;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "scdynamics";

/// The knobs, in the order of the schema's params
const ATTACK: usize = 0;
const RELEASE: usize = 1;
const THRESHOLD: usize = 2;
const RATIO: usize = 3;
const KNEE: usize = 4;
const MAKEUP: usize = 5;
const RMS_PEAK: usize = 6;
const CHAIN_BALANCE: usize = 7;
const ATTENUATION: usize = 8;
const PEAK_LIMIT: usize = 9;
const DYSON_RELEASE: usize = 10;
const FAST_RATIO: usize = 11;
const SLOW_RATIO: usize = 12;
const KNOBS: usize = 13;

const KEYS: [&str; KNOBS] = [
    "attack",
    "release",
    "threshold",
    "ratio",
    "knee",
    "makeup",
    "rmsPeak",
    "chainBalance",
    "attenuation",
    "peakLimit",
    "dysonRelease",
    "fastRatio",
    "slowRatio",
];

/// The modes, the keys of the choice field `mode`, in the order of [`Mode`]
const MODE_KEYS: [&str; 7] = ["sc1", "sc2", "sc3", "sc4", "sc4m", "se4", "dyson"];

/// The live frame: the level (dB), the gain (dB)
pub const FRAME_BYTES: usize = 2 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.scdynamics.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:scdynamics", 2)
            .param(ParamSpec::new(KEYS[ATTACK], 1.5, 400.0, 101.125).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[RELEASE], 2.0, 800.0, 401.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[THRESHOLD], -30.0, 0.0, -18.0).unit("dB"))
            .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 3.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[KNEE], 1.0, 10.0, 3.25).unit("dB"))
            .param(ParamSpec::new(KEYS[MAKEUP], 0.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[RMS_PEAK], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[CHAIN_BALANCE], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[ATTENUATION], -24.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[PEAK_LIMIT], -30.0, 0.0, -6.0).unit("dB"))
            .param(ParamSpec::new(KEYS[DYSON_RELEASE], 0.0, 1.0, 0.25).unit("s"))
            .param(ParamSpec::new(KEYS[FAST_RATIO], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[SLOW_RATIO], 0.0, 1.0, 0.5))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "sc4")),
    ]
}

/// The swh tables and constants (`ladspa-util.h`, `util/db.h`, `util/rms.h`, the sources' defines)
const A_TBL: usize = 256;
const DB_TABLE: usize = 1024;
const LIN_TABLE: usize = 1024;
const DB_MIN: f32 = -60.0;
const DB_MAX: f32 = 24.0;
const LIN_MIN: f32 = 0.000_000_000_2;
const LIN_MAX: f32 = 9.0;
const RMS_BUF: usize = 64;
/// The Dyson compressor's delay line: `(int)(1.0 / 0.001)`
const NDELAY: usize = 1000;
const NFILT: usize = 12;
const NEFILT: usize = 17;
const MAXLEVEL: f32 = 0.9;
const FLOORLEVEL: f64 = 0.06;
const MAXFASTGAIN: f32 = 3.0;
const MAXSLOWGAIN: f32 = 9.0;
const RLEVELSQ0FILTER: f64 = 0.001;
const RLEVELSQ1FILTER: f64 = 0.010;
const RLEVELSQEFILTER: f64 = 0.001;
const RMASTERGAIN0FILTER: f64 = 0.000_003;
const RPEAKGAINFILTER: f64 = 0.001;
const LN2R: f32 = 1.442_695_041;

/// `db_init`: the two tables of `db2lin` (linear amplitudes over -60..24 dB) and `lin2db` (dB over 2e-10..9)
struct Tables {
    lin: [f32; LIN_TABLE],
    db: [f32; DB_TABLE],
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mut lin = [0.0f32; LIN_TABLE];
    for (i, v) in lin.iter_mut().enumerate() {
        *v = 10.0f32.powf(((DB_MAX - DB_MIN) * i as f32 / LIN_TABLE as f32 + DB_MIN) / 20.0);
    }
    let mut db = [0.0f32; DB_TABLE];
    for (i, v) in db.iter_mut().enumerate() {
        *v = 20.0 * ((LIN_MAX - LIN_MIN) * i as f32 / DB_TABLE as f32 + LIN_MIN).log10();
    }
    Tables { lin, db }
});

/// `f_round` as the sources have it (no `lrintf`): the magic-number trick, round half to even
#[inline]
fn f_round(f: f32) -> i32 {
    (f + 12_582_912.0).to_bits().wrapping_sub(0x4b40_0000) as i32
}

/// The table cell of a scaled value in `lin2db`. The sources write `f_round(scale - 0.5f)`, the cell below the value.
/// The shipped plugins are built with `-ffast-math`, which folds the 0.5 into the magic constant of `f_round` (12582911.5
/// is not a float: it rounds to 12582912), so the cell there is the value rounded to nearest. The reference is that
/// build, so `lin2db` takes that cell. `db2lin` keeps the sources' cell (the same build has it so, measured).
#[inline]
fn f_cell(scale: f32) -> i32 {
    f_round(scale)
}

/// `db2lin` (`f_db2lin_lerp`)
#[inline]
fn db2lin(db: f32) -> f32 {
    let t = &TABLES.lin;
    let scale = (db - DB_MIN) * LIN_TABLE as f32 / (DB_MAX - DB_MIN);
    let base = f_round(scale - 0.5);
    let ofs = scale - base as f32;
    if base < 1 {
        0.0
    } else if base > LIN_TABLE as i32 - 3 {
        t[LIN_TABLE - 2]
    } else {
        let b = base as usize;
        (1.0 - ofs) * t[b] + ofs * t[b + 1]
    }
}

/// `lin2db` (`f_lin2db_lerp`)
#[inline]
fn lin2db(lin: f32) -> f32 {
    let t = &TABLES.db;
    let scale = (lin - LIN_MIN) * DB_TABLE as f32 / (LIN_MAX - LIN_MIN);
    let base = f_cell(scale);
    let ofs = scale - base as f32;
    if base < 2 {
        t[2] * scale * 0.5 - 23.0 * (2.0 - scale)
    } else if base > DB_TABLE as i32 - 2 {
        t[DB_TABLE - 1]
    } else {
        let b = base as usize;
        (1.0 - ofs) * t[b] + ofs * t[b + 1]
    }
}

/// `LIN_INTERP` of the sources, `a + f * (b - a)`
#[inline]
fn lin_interp(f: f32, a: f32, b: f32) -> f32 {
    a + f * (b - a)
}

/// `round_to_zero`: the two additions of 1e-18 in double, each stored as a float
#[inline]
fn round_to_zero(x: f32) -> f32 {
    let up = (f64::from(x) + 1e-18) as f32;
    (f64::from(up) - 1e-18) as f32
}

/// A sample as the detectors may take it: a NaN or an infinity reads as silence (the port's own guard; the originals
/// have none, and one such sample would stay in their running sums for ever). Finite samples pass unchanged.
#[inline]
fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// `f_max` of `ladspa-util.h` (branch-free, the sources' arithmetic)
#[inline]
fn f_max(x: f32, a: f32) -> f32 {
    let mut x = x - a;
    x += x.abs();
    x *= 0.5;
    x + a
}

/// `f_pow2`: Andrew Simper's cubic `2^x`, the union version of the sources. Its integer part is the value rounded to
/// nearest, as the `-ffast-math` build of the shipped plugins has it (see [`lin2db`])
#[inline]
fn f_pow2(x: f32) -> f32 {
    let tx = x + 12_582_912.0;
    let lx = (tx.to_bits() as i32).wrapping_sub(0x4b40_0000);
    let dx = x - lx as f32;
    let poly = 1.0 + dx * (0.696_065_642_163_807_2 + dx * (0.224_494_337_302_845 + dx * 0.079_440_238_410_536_9));
    f32::from_bits(poly.to_bits().wrapping_add((lx as u32) << 23))
}

/// `f_exp(x)` of the Dyson compressor: its argument is a double, the product with `LN2R` taken as a float's
#[inline]
fn f_exp(x: f64) -> f32 {
    f_pow2((x * f64::from(LN2R)) as f32)
}

/// `DB_CO`: the linear gain of a level in dB (0 under -90)
#[inline]
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10.0f32.powf(g * 0.05) } else { 0.0 }
}

/// `rms_env`: the root mean square of the last 64 values, from a running sum
#[derive(Clone)]
struct Rms {
    buf: [f32; RMS_BUF],
    pos: usize,
    sum: f32,
}

impl Rms {
    fn new() -> Self {
        Self { buf: [0.0; RMS_BUF], pos: 0, sum: 0.0 }
    }

    fn process(&mut self, x: f32) -> f32 {
        self.sum -= self.buf[self.pos];
        self.sum += x;
        if f64::from(self.sum) < 1.0e-6 {
            self.sum = 0.0;
        }
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) & (RMS_BUF - 1);
        (f64::from(self.sum / RMS_BUF as f32)).sqrt() as f32
    }
}

/// The settings of a run of the compressors or the expander, as the sources compute them at its start
#[derive(Clone, Copy)]
struct Gains {
    ga: f32,
    gr: f32,
    /// The slope above the knee (compressors `(ratio - 1) / ratio`, the expander `ratio / (ratio - 1)`)
    rs: f32,
    threshold: f32,
    knee: f32,
    knee_min: f32,
    knee_max: f32,
    ef_a: f32,
    ef_ai: f32,
    chain_balance: f32,
    chain_balance_inv: f32,
}

/// The slope above the knee of the ratio (compressors `(ratio - 1) / ratio`, the expander `ratio / (ratio - 1)`). The
/// expander's ratio is kept above 1.001 (at exactly 1 its slope is infinite, and a NaN would reach the gain). The gain in
/// dB is linear in the slope, so the ratio glides as its slope (a glide of the ratio itself is not smooth in the gain)
fn slope(expander: bool, ratio: f32) -> f32 {
    if expander {
        let r = ratio.max(1.001);
        r / (r - 1.0)
    } else {
        (ratio - 1.0) / ratio
    }
}

/// The static curve's settings from the slope, threshold and knee (per sample, as the controls glide)
fn set_curve(g: &mut Gains, slope: f32, threshold: f32, knee: f32) {
    g.rs = slope;
    g.threshold = threshold;
    g.knee = knee;
    g.knee_min = db2lin(threshold - knee);
    g.knee_max = db2lin(threshold + knee);
}

/// One detector and gain computer with its smoothing (a side of a per-side mode, or the one of a linked mode)
#[derive(Clone)]
struct Det {
    rms: Rms,
    sum: f32,
    amp: f32,
    env: f32,
    env_rms: f32,
    env_peak: f32,
    count: u32,
    gain: f32,
    gain_t: f32,
}

impl Det {
    fn new() -> Self {
        Self {
            rms: Rms::new(),
            sum: 0.0,
            amp: 0.0,
            env: 0.0,
            env_rms: 0.0,
            env_peak: 0.0,
            count: 0,
            gain: 0.0,
            gain_t: 0.0,
        }
    }

    /// The static curve: the target gain for an envelope level (the sources' `gain_t`)
    #[inline]
    fn target(g: &Gains, env: f32) -> f32 {
        if env <= g.knee_min {
            1.0
        } else if env < g.knee_max {
            let x = -(g.threshold - g.knee - lin2db(env)) / g.knee;
            db2lin(-g.knee * g.rs * x * x * 0.25)
        } else {
            db2lin((g.threshold - lin2db(env)) * g.rs)
        }
    }

    /// One sample of the single follower (SC1, SC2, SC3); `nan_env` is SC3's guard on the envelope
    #[inline]
    fn simple(&mut self, lev: f32, g: &Gains, nan_env: bool, moving: bool) -> f32 {
        self.sum += lev * lev;
        self.env = if self.amp > self.env {
            self.env * g.ga + self.amp * (1.0 - g.ga)
        } else {
            self.env * g.gr + self.amp * (1.0 - g.gr)
        };
        let tick = self.count & 3 == 3;
        self.count = self.count.wrapping_add(1);
        if tick {
            self.amp = self.rms.process(self.sum * 0.25);
            self.sum = 0.0;
        }
        // the target at the detector's rate (every fourth sample), or every sample while the curve glides
        if tick || moving {
            if nan_env && self.env.is_nan() {
                self.env = 0.0;
            } else {
                self.gain_t = Self::target(g, self.env);
            }
        }
        self.gain = self.gain * g.ef_a + self.gain_t * g.ef_ai;
        self.gain
    }

    /// One sample of the RMS/peak detector (SC4, SC4m, SE4)
    #[inline]
    fn dual(&mut self, lev: f32, g: &Gains, rms_peak: f32, nan_rms: bool, moving: bool) -> f32 {
        self.sum += lev * lev;
        self.env_rms = if self.amp > self.env_rms {
            self.env_rms * g.ga + self.amp * (1.0 - g.ga)
        } else {
            self.env_rms * g.gr + self.amp * (1.0 - g.gr)
        };
        self.env_rms = round_to_zero(self.env_rms);
        self.env_peak = if lev > self.env_peak {
            self.env_peak * g.ga + lev * (1.0 - g.ga)
        } else {
            self.env_peak * g.gr + lev * (1.0 - g.gr)
        };
        self.env_peak = round_to_zero(self.env_peak);
        let tick = self.count & 3 == 3;
        self.count = self.count.wrapping_add(1);
        if tick {
            self.amp = self.rms.process(self.sum * 0.25);
            self.sum = 0.0;
            if nan_rms && self.env_rms.is_nan() {
                self.env_rms = 0.0;
            }
            self.env = lin_interp(rms_peak, self.env_rms, self.env_peak);
        }
        if tick || moving {
            self.gain_t = Self::target(g, self.env);
        }
        self.gain = self.gain * g.ef_a + self.gain_t * g.ef_ai;
        self.gain
    }

    /// The state at the build and after a reset (the sources' instantiate: the gain starts at 0)
    fn clear(&mut self) {
        *self = Self::new();
    }
}

/// A level in dB that glides to a turned value over a fixed time (5 ms) along a smoothstep, so that a turn is never a
/// step and the glide starts and ends without a corner (a straight glide would end with a kink)
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    pos: u32,
    frames: u32,
}

impl Glide {
    fn new(value: f32) -> Self {
        Self { from: value, to: value, pos: 0, frames: 0 }
    }

    /// The value now, without moving on
    fn at(&self) -> f32 {
        if self.pos >= self.frames || self.from == self.to {
            return self.to;
        }
        let t = self.pos as f32 / self.frames as f32;
        self.from + (self.to - self.from) * (t * t * (3.0 - 2.0 * t))
    }

    /// A new target: the glide starts from the value now, if the target moved
    fn begin(&mut self, target: f32, frames: u32) {
        if target != self.to {
            self.from = self.at();
            self.to = target;
            self.pos = 0;
            self.frames = frames;
        }
    }

    /// Whether the glide is still moving
    fn moving(&self) -> bool {
        self.pos < self.frames && self.from != self.to
    }

    /// The value of this sample; then the glide moves on
    #[inline]
    fn take(&mut self) -> f32 {
        let v = self.at();
        if self.pos < self.frames {
            self.pos += 1;
        }
        v
    }
}

/// The settings of a run of the Dyson compressor
#[derive(Clone, Copy)]
struct DysonRun {
    target: f32,
    rgain_filter: f32,
    fast_ratio: f32,
    slow_ratio: f32,
}

/// One side of the Dyson compressor: its delay line and its gain smoothers
#[derive(Clone)]
struct Dyson {
    delay: Vec<f32>,
    ndelayptr: usize,
    rlevelsq0: f32,
    rlevelsq1: f32,
    rlevelsqn: [f32; NFILT + 1],
    rlevelsqe: [f32; NEFILT + 1],
    rgain: f32,
    lastrgain: f32,
    rmastergain0: f32,
    rpeakgain0: f32,
    rpeakgain1: f32,
    rpeaklimitdelay: f32,
    /// The last total gain (for the live frame)
    total: f32,
}

impl Dyson {
    fn new() -> Self {
        Self {
            delay: vec![0.0; NDELAY],
            ndelayptr: 0,
            rlevelsq0: 0.0,
            rlevelsq1: 0.0,
            rlevelsqn: [0.0; NFILT + 1],
            rlevelsqe: [0.0; NEFILT + 1],
            rgain: 1.0,
            lastrgain: 1.0,
            rmastergain0: 1.0,
            rpeakgain0: 1.0,
            rpeakgain1: 1.0,
            rpeaklimitdelay: 0.0,
            total: 1.0,
        }
    }

    /// The state at the build and after a reset, in place (no allocation)
    fn clear(&mut self) {
        self.delay.fill(0.0);
        self.ndelayptr = 0;
        self.rlevelsq0 = 0.0;
        self.rlevelsq1 = 0.0;
        self.rlevelsqn = [0.0; NFILT + 1];
        self.rlevelsqe = [0.0; NEFILT + 1];
        self.rgain = 1.0;
        self.lastrgain = 1.0;
        self.rmastergain0 = 1.0;
        self.rpeakgain0 = 1.0;
        self.rpeakgain1 = 1.0;
        self.rpeaklimitdelay = 0.0;
        self.total = 1.0;
    }

    /// One sample, as `dyson_compress` runs it (the sources' types: double where they use a double constant)
    fn run(&mut self, x: f32, c: &DysonRun) -> f32 {
        let levelsq0 = 2.0 * (x * x);
        self.delay[self.ndelayptr] = x;
        self.ndelayptr += 1;
        if self.ndelayptr >= NDELAY {
            self.ndelayptr = 0;
        }
        self.rlevelsq0 =
            (f64::from(levelsq0) * RLEVELSQ0FILTER + f64::from(self.rlevelsq0) * (1.0 - RLEVELSQ0FILTER)) as f32;

        if f64::from(self.rlevelsq0) > FLOORLEVEL * FLOORLEVEL {
            if self.rlevelsq0 > self.rlevelsq1 {
                self.rlevelsq1 = self.rlevelsq0;
            } else {
                self.rlevelsq1 = (f64::from(self.rlevelsq0) * RLEVELSQ1FILTER
                    + f64::from(self.rlevelsq1) * (1.0 - RLEVELSQ1FILTER)) as f32;
            }
            self.rlevelsqn[0] = self.rlevelsq1;
            for i in 0..NFILT - 1 {
                let (a, b) = (self.rlevelsqn[i], self.rlevelsqn[i + 1]);
                self.rlevelsqn[i + 1] = if a > b {
                    a
                } else {
                    (f64::from(a) * RLEVELSQ1FILTER + f64::from(b) * (1.0 - RLEVELSQ1FILTER)) as f32
                };
            }
            let mut efilt: f32 = RLEVELSQEFILTER as f32;
            let mut levelsqe = self.rlevelsqn[NFILT - 1];
            self.rlevelsqe[0] = levelsqe;
            for i in 0..NEFILT - 1 {
                let p = self.rlevelsqe[i] * efilt;
                self.rlevelsqe[i + 1] =
                    (f64::from(p) + f64::from(self.rlevelsqe[i + 1]) * (1.0 - f64::from(efilt))) as f32;
                if self.rlevelsqe[i + 1] > levelsqe {
                    levelsqe = self.rlevelsqe[i + 1];
                }
                efilt *= 1.0f32 / 1.5f32;
            }
            let mut gain = (f64::from(c.target) / f64::from(levelsqe).sqrt()) as f32;
            if c.slow_ratio < 0.99f32 {
                if c.slow_ratio == 0.50f32 {
                    gain = f64::from(gain).sqrt() as f32;
                } else {
                    gain = f_exp(f64::from(gain).ln() * f64::from(c.slow_ratio));
                }
            }
            if gain < self.rgain {
                self.rgain = ((f64::from(gain) * RLEVELSQEFILTER / 2.0)
                    + f64::from(self.rgain) * (1.0 - RLEVELSQEFILTER / 2.0)) as f32;
            } else {
                // (the sources' `1 - rgainfilter` is a float: the whole expression is float)
                self.rgain = gain * c.rgain_filter + self.rgain * (1.0f32 - c.rgain_filter);
            }
            self.lastrgain = self.rgain;
            if gain < self.lastrgain {
                self.lastrgain = gain;
            }
        }

        let tgain = self.lastrgain;
        let d = self.delay[self.ndelayptr];
        let mut fastgain = tgain;
        if fastgain > MAXFASTGAIN {
            fastgain = MAXFASTGAIN;
        }
        if f64::from(fastgain) < 0.0001 {
            fastgain = 0.0001;
        }
        let qgain = f_exp(f64::from(fastgain).ln() * f64::from(c.fast_ratio));
        let mut tslowgain = tgain / qgain;
        if tslowgain > MAXSLOWGAIN {
            tslowgain = MAXSLOWGAIN;
        }
        if tslowgain < self.rmastergain0 {
            self.rmastergain0 = tslowgain;
        } else {
            self.rmastergain0 = (f64::from(tslowgain) * RMASTERGAIN0FILTER
                + (1.0 - RMASTERGAIN0FILTER) * f64::from(self.rmastergain0)) as f32;
        }
        let npeakgain = self.rmastergain0 * qgain;
        let new = d * npeakgain;
        let nrgain: f32 = if new.abs() >= MAXLEVEL { MAXLEVEL / new.abs() } else { 1.0 };
        let ngsq = nrgain * nrgain;
        if ngsq <= self.rpeakgain0 {
            self.rpeakgain0 = ngsq;
            self.rpeaklimitdelay = 0.0;
        } else if self.rpeaklimitdelay == 0.0 {
            let tnrgain = if nrgain > 1.0 { 1.0 } else { nrgain };
            self.rpeakgain0 =
                (f64::from(tnrgain) * RPEAKGAINFILTER + (1.0 - RPEAKGAINFILTER) * f64::from(self.rpeakgain0)) as f32;
        }
        if self.rpeakgain0 <= self.rpeakgain1 {
            self.rpeakgain1 = self.rpeakgain0;
            self.rpeaklimitdelay = 0.0;
        } else if self.rpeaklimitdelay == 0.0 {
            self.rpeakgain1 = (RPEAKGAINFILTER * f64::from(self.rpeakgain0)
                + (1.0 - RPEAKGAINFILTER) * f64::from(self.rpeakgain1)) as f32;
        } else {
            self.rpeaklimitdelay -= 1.0;
        }
        let sqrtrpeakgain = f64::from(self.rpeakgain1).sqrt() as f32;
        self.total = npeakgain * sqrtrpeakgain;
        new * sqrtrpeakgain
    }
}

/// The modes, in the order of [`MODE_KEYS`]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Sc1,
    Sc2,
    Sc3,
    Sc4,
    Sc4m,
    Se4,
    Dyson,
}

impl Mode {
    fn from_index(i: usize) -> Self {
        [Mode::Sc1, Mode::Sc2, Mode::Sc3, Mode::Sc4, Mode::Sc4m, Mode::Se4, Mode::Dyson][i]
    }

    /// The SC1 family's ports (attack from 2 ms, ratio to 10) against the SC4 family's (1.5 ms, ratio to 20)
    fn short_ranges(self) -> bool {
        matches!(self, Mode::Sc1 | Mode::Sc2 | Mode::Sc3)
    }

    /// Linked modes: one detector for both sides
    fn linked(self) -> bool {
        matches!(self, Mode::Sc3 | Mode::Sc4 | Mode::Se4)
    }
}

fn index_of(keys: &'static [&'static str]) -> impl Fn(&str) -> Option<usize> {
    move |k| keys.iter().position(|x| *x == k)
}

struct ScDynamics {
    knobs: Knobs<KNOBS>,
    mode: Mode,
    rate: f32,
    /// `as` of the sources: the coefficients of the attack and release times
    as_tbl: [f32; A_TBL],
    /// The detectors: one per side, the first alone for a linked mode
    sides: [Det; 2],
    /// The Dyson compressor's sides
    dyson: [Dyson; 2],
    /// The glides, in dB or as the controls are: the output level, the threshold, the ratio, the knee
    glides: [Glide; GLIDES],
}

/// The glides' indices: the output level (makeup, or SE4's attenuation), the threshold, the ratio, the knee
const GLIDE_LEVEL: usize = 0;
const GLIDE_THRESHOLD: usize = 1;
const GLIDE_RATIO: usize = 2;
const GLIDE_KNEE: usize = 3;
const GLIDES: usize = 4;

impl ScDynamics {
    fn new(knobs: Knobs<KNOBS>, mode: Mode, rate: f32) -> Self {
        let mut as_tbl = [0.0f32; A_TBL];
        as_tbl[0] = 1.0;
        for (i, v) in as_tbl.iter_mut().enumerate().skip(1) {
            *v = (-1.0f32 / (rate * i as f32 / A_TBL as f32)).exp();
        }
        // touch the tables now, not on the audio thread
        LazyLock::force(&TABLES);
        let mut this = Self {
            knobs,
            mode,
            rate,
            as_tbl,
            sides: [Det::new(), Det::new()],
            dyson: [Dyson::new(), Dyson::new()],
            glides: [Glide::new(0.0); GLIDES],
        };
        this.glides = this.glide_values();
        this
    }

    /// The knob of the output level: the makeup (compressors) or the attenuation (SE4)
    fn level_knob(&self) -> usize {
        if self.mode == Mode::Se4 { ATTENUATION } else { MAKEUP }
    }

    /// The output level's value now, in dB, within its range
    fn level(&self) -> f32 {
        self.value(self.level_knob())
    }

    /// The glides at the controls' values now (no glide: the start, and after a reset)
    fn glide_values(&self) -> [Glide; GLIDES] {
        [
            Glide::new(self.level()),
            Glide::new(self.value(THRESHOLD)),
            Glide::new(slope(self.mode == Mode::Se4, self.value(RATIO))),
            Glide::new(self.value(KNEE)),
        ]
    }

    /// The range of a knob in this mode (the ports' ranges of the original)
    fn range(&self, i: usize) -> (f32, f32) {
        let short = self.mode.short_ranges();
        match i {
            ATTACK => {
                if short {
                    (2.0, 400.0)
                } else {
                    (1.5, 400.0)
                }
            }
            RELEASE => (2.0, 800.0),
            THRESHOLD => (-30.0, 0.0),
            RATIO => {
                if short {
                    (1.0, 10.0)
                } else {
                    (1.0, 20.0)
                }
            }
            KNEE => (1.0, 10.0),
            MAKEUP => (0.0, 24.0),
            RMS_PEAK | CHAIN_BALANCE | FAST_RATIO | SLOW_RATIO | DYSON_RELEASE => (0.0, 1.0),
            ATTENUATION => (-24.0, 0.0),
            PEAK_LIMIT => (-30.0, 0.0),
            _ => (f32::MIN, f32::MAX),
        }
    }

    fn value(&self, i: usize) -> f32 {
        let (lo, hi) = self.range(i);
        self.knobs.get(i).clamp(lo, hi)
    }

    /// The settings of a run (the sources compute them at the start of each run)
    fn gains(&self) -> Gains {
        let mode = self.mode;
        let attack = self.value(ATTACK);
        let release = self.value(RELEASE);
        let threshold = self.value(THRESHOLD);
        let ratio = self.value(RATIO);
        let knee = self.value(KNEE);
        let chain_balance = self.value(CHAIN_BALANCE);
        // SC4, SC4m and SE4 take the attack at 0 under 2 ms (the others have a 2 ms floor)
        let guard = matches!(mode, Mode::Sc4 | Mode::Sc4m | Mode::Se4);
        let ga = if guard && attack < 2.0 {
            0.0
        } else {
            self.as_tbl[(f_round(attack * 0.001 * (A_TBL - 1) as f32) as usize).min(A_TBL - 1)]
        };
        let gr = self.as_tbl[(f_round(release * 0.001 * (A_TBL - 1) as f32) as usize).min(A_TBL - 1)];
        let expander = mode == Mode::Se4;
        let ef_a = ga * 0.25;
        let mut g = Gains {
            ga,
            gr,
            rs: 0.0,
            threshold: 0.0,
            knee: 0.0,
            knee_min: 0.0,
            knee_max: 0.0,
            ef_a,
            ef_ai: 1.0 - ef_a,
            chain_balance,
            chain_balance_inv: 1.0 - chain_balance,
        };
        set_curve(&mut g, slope(expander, ratio), threshold, knee);
        g
    }

    fn dyson_run(&self) -> DysonRun {
        let release = self.value(DYSON_RELEASE);
        DysonRun {
            target: MAXLEVEL * db_co(self.value(PEAK_LIMIT)),
            rgain_filter: 1.0f32 / (release.max(0.000_000_1) * self.rate),
            fast_ratio: self.value(FAST_RATIO),
            slow_ratio: self.value(SLOW_RATIO),
        }
    }
}

impl Effect for ScDynamics {
    const SIDECHAIN: bool = true;

    /// The Dyson compressor's delay line is its look-ahead; the others have none
    fn latency(&self) -> u32 {
        if self.mode == Mode::Dyson { (NDELAY - 1) as u32 } else { 0 }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let mode = self.mode;
        if mode == Mode::Dyson {
            let c = self.dyson_run();
            for frame in frames.iter_mut() {
                for (s, x) in frame.iter_mut().enumerate() {
                    *x = self.dyson[s].run(finite(*x), &c);
                }
            }
            return;
        }
        let mut g = self.gains();
        let rms_peak = self.value(RMS_PEAK);
        // the level, threshold, ratio and knee glide over 5 ms when turned (a step would be a click), sample by sample
        let glide_frames = (0.005 * self.rate).round().max(1.0) as u32;
        let expander = mode == Mode::Se4;
        let targets = [
            self.level(),
            self.value(THRESHOLD),
            slope(expander, self.value(RATIO)),
            self.value(KNEE),
        ];
        for (glide, target) in self.glides.iter_mut().zip(targets) {
            glide.begin(target, glide_frames);
        }
        for (i, frame) in frames.iter_mut().enumerate() {
            let moving = self.glides[GLIDE_THRESHOLD].moving()
                || self.glides[GLIDE_RATIO].moving()
                || self.glides[GLIDE_KNEE].moving();
            let mug = db2lin(self.glides[GLIDE_LEVEL].take());
            let threshold = self.glides[GLIDE_THRESHOLD].take();
            let rs = self.glides[GLIDE_RATIO].take();
            let knee = self.glides[GLIDE_KNEE].take();
            set_curve(&mut g, rs, threshold, knee);
            // A non-finite sample reads as silence: the running sums of the detectors would keep it for ever
            for x in frame.iter_mut() {
                *x = finite(*x);
            }
            let [l, r] = *frame;
            let k = key.map(|k| [finite(k[i][0]), finite(k[i][1])]);
            match mode {
                Mode::Sc1 => {
                    for s in 0..2 {
                        let x = frame[s];
                        let gain = self.sides[s].simple(x, &g, false, moving);
                        frame[s] = x * gain * mug;
                    }
                }
                Mode::Sc2 => {
                    for s in 0..2 {
                        let x = frame[s];
                        let lev = k.map_or(x, |k| k[s]);
                        let gain = self.sides[s].simple(lev, &g, false, moving);
                        frame[s] = x * gain * mug;
                    }
                }
                Mode::Sc3 => {
                    let sc = match k {
                        Some(k) => (k[0] + k[1]) * 0.5,
                        None => (l + r) * 0.5,
                    };
                    let lev = g.chain_balance_inv * (l + r) * 0.5 + g.chain_balance * sc;
                    let gain = self.sides[0].simple(lev, &g, true, moving);
                    frame[0] = l * gain * mug;
                    frame[1] = r * gain * mug;
                }
                Mode::Sc4 | Mode::Se4 => {
                    let lev = f_max(l.abs(), r.abs());
                    let gain = self.sides[0].dual(lev, &g, rms_peak, true, moving);
                    frame[0] = l * gain * mug;
                    frame[1] = r * gain * mug;
                }
                Mode::Sc4m => {
                    for s in 0..2 {
                        let x = frame[s];
                        // the magnitude, as SC4 takes it (the original's signed peak follower is corrected here)
                        let gain = self.sides[s].dual(x.abs(), &g, rms_peak, false, moving);
                        frame[s] = x * gain * mug;
                    }
                }
                Mode::Dyson => unreachable!("the Dyson compressor runs above"),
            }
        }
    }

    fn reset(&mut self) {
        self.sides.iter_mut().for_each(Det::clear);
        self.dyson.iter_mut().for_each(Dyson::clear);
        self.glides = self.glide_values();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.glides = old.glides;
        std::mem::swap(&mut self.sides, &mut old.sides);
        std::mem::swap(&mut self.dyson, &mut old.dyson);
        true
    }

    /// The level and the gain in dB: the louder side's level and the deeper side's gain (the linked modes have one)
    fn display(&mut self, frame: &mut [u8]) {
        let (level, gain) = if self.mode == Mode::Dyson {
            let d = &self.dyson[0];
            let rms = ((f64::from(d.rlevelsq0) / 2.0).sqrt()) as f32;
            (lin2db(rms), lin2db(d.total))
        } else if self.mode.linked() {
            (lin2db(self.sides[0].env), lin2db(self.sides[0].gain))
        } else {
            let (a, b) = (&self.sides[0], &self.sides[1]);
            (lin2db(a.env.max(b.env)), lin2db(a.gain.min(b.gain)))
        };
        put_f32s(frame, &[level, gain]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = // (the unit glides its own settings along a smoothstep of a fixed length: a knob is read as it was turned)
    Knobs::from_state(state, &KEYS)?;
    let mode = Mode::from_index(StateView::new(state).choice("mode", index_of(&MODE_KEYS))?);
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(ScDynamics::new(knobs, mode, rate)))
}
