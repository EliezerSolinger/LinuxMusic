//! Dynamics Strip: a gate, a compressor, an expander, a limiter, a hard gate and a mono compressor as one unit, with a
//! mode choice among them. Ported from the LADSPA sets the legacy program ships, sample for sample against the compiled
//! originals (tests/dyn_strip.rs):
//! - `gate`: swh's `gate_1921` Gate and its `stereo_gate` (`legado/plugins/LadspaEffect/swh/ladspa/gate_1921.c`, the
//!   run functions `runGate` and `runStereo_gate`, the biquads of `util/biquad.h`, the helpers of `ladspa-util.h`);
//! - `compress`, `expand`, `limit`: Richard W.E. Furse's Simple Compressor, Simple Expander and Simple Limiter, with
//!   peak or RMS envelope tracking (CMT, `legado/plugins/LadspaEffect/cmt/cmt/src/dynamic.cpp`, its
//!   `calculate60dBDrag` of `utils.h`);
//! - `hard_gate`: Nathaniel Virgo's Hard Gate (CMT, `hardgate.cpp`);
//! - `caps_compress`: Tim Goetze's and Steve Harris's mono compressor (CAPS, `legado/plugins/LadspaEffect/caps/Compress.cc`,
//!   with `dsp/RMS.h` and `dsp/util.h`).
//! The originals' copyright, as their sources state it: swh-plugins by Steve Harris (GPL); CMT by Richard W.E. Furse
//! (GPL, 2000-2002) and Nathaniel Virgo (GPL, 2002); CAPS by Tim Goetze and Steve Harris (GPL, 2004-7). Ported to Rust;
//! distributed under the program's GPL-2.0-or-later.
//!
//! The unit: one mode choice (`mode`, read at the build: a change takes a new unit), the envelope tracking of the three
//! CMT dynamics (`tracking`: peak or RMS, read at the build), and the controls of all six, on one set of knobs. Each
//! mode keeps to its original's ranges and reads only its own controls; the rest are inert in that mode, as in the
//! originals (the strip's face shows them all, as the SC dynamics unit's does):
//! - gate: `threshold`, `attack`, `hold`, `release` (the swh decay), `range`, `lfFc` and `hfFc` (the key filters: a
//!   low shelf of -40 dB and a high shelf of -50 dB, slope 0.6, as the original sets them), `keyListen`;
//! - compress, expand, limit: `threshold`, `ratio` (compress and expand only), `attack`, `release`;
//! - hard gate: `threshold`;
//! - caps compress: `threshold`, `ratio`, `attack`, `release`, `knee`, `makeup`.
//!
//! Units and laws, as the parameters are named (the originals' own units are the same quantities):
//! - `threshold` is in dB (the originals of CMT and of the hard gate take it as a linear amplitude: 10^(dB/20)); the
//!   hard gate's is capped at 0 dB, the caps compressor's at -30 dB, as their ports' ranges are;
//! - `ratio` is 1:n. The CMT compressor's and expander's "ratio" is the slope s = 1/n (the gain below or above the
//!   threshold is (level/threshold)^(s-1) or ^(1-s)), so the strip sends 1/n to them; the limiter has none;
//! - `attack`, `release` and `hold` are in milliseconds (the CMT ports take seconds, the caps ones too: the strip's value
//!   divided by 1000; the caps ports' ranges of 1 ms to 1 s are the clamp of the caps modes);
//! - `range` is in dB (the gate's floor, -90 dB meaning closed), `knee` in dB, `makeup` in dB (the caps gain).
//! Defaults: the threshold at -20 dB (the originals' defaults are inert or nearly so: the CMT threshold at 0 dB, the
//! gate's at -70 dB), the ratio at 1:4, attack 10 ms, release 100 ms, hold 100 ms (the gate's original 1500 ms is a
//! hold of a second and a half), the key filters and the range as the originals, knee and makeup as caps'. Every mode
//! is audible at its defaults (tests/dyn_strip.rs).
//!
//! Every continuous control glides over the piece in which it moves (`knobs.ramp`, sample by sample; the gate's key
//! shelves are re-set every 32 samples while their frequencies glide). The switches and the build's choices do not.
//!
//! Signal path, per sample, as the originals have it:
//! - gate (linked: one detector for the pair, as `stereo_gate`'s, and for a mono channel the same as `gate`): the
//!   detector's input is the mean of the two sides (`(in1 + in2) / 2`), or of the key when one is routed; it goes
//!   through the key shelves (LF, then HF), its magnitude through a peak follower with ENV_TR = 0.0001 (instant up,
//!   that release down); the state machine CLOSED, OPENING (the attack ramp, a ramp of 1000/(attack ms * rate) per
//!   sample), OPEN (the hold, in samples: round(hold ms * rate / 1000)), CLOSING (the decay ramp). The output is each
//!   side times `range + (1 - range) * gate` (both in linear: range = 10^(range dB / 20), 0 below -90 dB), or the key
//!   after the shelves with key listen on;
//! - compress, expand, limit (per side, each side its own copy, as two instances of the original): the detector takes
//!   |x| (peak) or x^2 (RMS) of its input (the key's side when one is routed, the signal's otherwise), follows it with
//!   a 60 dB drag: rising at the attack's, falling at the release's (`drag = 1000^(-1 / (seconds * rate))`), and the
//!   RMS follower's root (`sqrt`). The gain: compress, 1 below the threshold and (level / threshold)^(s - 1) above;
//!   expand, 1 above the threshold and (level / threshold)^(1 - s) below; limit, 1 below and threshold / level above.
//!   NaN gains are 0, as the originals have them;
//! - hard gate (per side): the output is 0 while the detector (the key's side when routed, the signal's otherwise) is
//!   within the threshold, |v| < threshold, and the signal itself otherwise: no envelope, no delay;
//! - caps compress (per side, the mono compressor): the squared signal summed over four samples, into a 64-sample RMS
//!   window every fourth sample (the RMS of the window's last 64 squares, its sum kept in double), a 60 dB-style
//!   exponential envelope with the attack or release coefficient (exp(-1 / (rate * seconds))), the static curve (unity
//!   under threshold - knee, a quadratic across the knee, (threshold - level) * (1 - 1/ratio) over it, in dB), the gain
//!   smoothed sample by sample with the attack coefficient times 0.25, the output times the makeup's linear gain.
//!
//! The sidechain: the unit has a key input (`sidechain`, the stereo key the mixer's sidechain menus send to). With a key
//! routed, the detector hears the key and the gain is applied to the signal, as the originals do with their inputs
//! (the gate's key is the mean of the key's sides; the per-side modes hear the key's side). With nothing routed, the
//! detector hears the signal itself. `duck` (off by default; read live) is the ducking switch: on, the unit reacts to
//! the key only, and with nothing routed it passes the signal untouched (the gain stays at 1 and nothing is measured).
//!
//! Corrections of the originals, each stated where it is made:
//! - the CMT limiters read their release from the wrong ports: the original's `CE_ATTACK` and `CE_DECAY` are the
//!   compressor's indexes (2 and 3), where the limiter's ports are 1 (attack) and 2 (release), so its attack is its
//!   release port and its release is the audio input's first sample, read at each block (a value of the signal).
//!   The strip uses the attack and the release as the ports name them. The A/B for the limiters is against the
//!   original's code with those two indexes corrected (a rebuild of `dynamic.cpp`, its note in tests/data/dynstrip);
//! - caps compress takes its ratio from the raw port over the clamped one; in range (the strip's own clamp) the two
//!   are the same, and the strip clamps first.
//!
//! Latency: none (no original looks ahead). Live frame (two little-endian `f32`s, since the last frame): the detector's
//! largest level in dB (the gate's envelope, else the largest magnitude the detector saw), and the deepest gain applied
//! in dB (0 for none).
//!
//! The arithmetic follows the originals' types: `float` where they use float, `double` where they use double (the
//! `pow`, `exp`, `sqrt` and `log10` calls take doubles); the swh gate is built with -ffast-math, and its A/B residue
//! is stated by the test.

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "dynstrip";

/// The knobs, in the order of the schema's params
const THRESHOLD: usize = 0;
const RATIO: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const HOLD: usize = 4;
const RANGE: usize = 5;
const KNEE: usize = 6;
const MAKEUP: usize = 7;
const LF_FC: usize = 8;
const HF_FC: usize = 9;
const KEY_LISTEN: usize = 10;
const DUCK: usize = 11;
const KNOBS: usize = 12;

const KEYS: [&str; KNOBS] =
    ["threshold", "ratio", "attack", "release", "hold", "range", "knee", "makeup", "lfFc", "hfFc", "keyListen", "duck"];

const MODE_KEYS: [&str; 6] = ["gate", "compress", "expand", "limit", "hard_gate", "caps_compress"];
const TRACKING_KEYS: [&str; 2] = ["peak", "rms"];

/// The live frame: the detector's level and the deepest gain, in dB
pub const FRAME_BYTES: usize = 2 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dynstrip.name",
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
        NodeSchema::new("plugin:dynstrip", 1)
            .param(ParamSpec::new(KEYS[THRESHOLD], -70.0, 20.0, -20.0).unit("dB"))
            .param(ParamSpec::new(KEYS[RATIO], 1.0, 20.0, 4.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[ATTACK], 0.01, 1000.0, 10.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[RELEASE], 2.0, 4000.0, 100.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[HOLD], 2.0, 2000.0, 100.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[RANGE], -90.0, 0.0, -90.0).unit("dB"))
            .param(ParamSpec::new(KEYS[KNEE], 1.0, 10.0, 3.25).unit("dB"))
            .param(ParamSpec::new(KEYS[MAKEUP], 0.0, 24.0, 6.0).unit("dB"))
            .param(ParamSpec::new(KEYS[LF_FC], 33.6, 4800.0, 33.6).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[HF_FC], 240.0, 23_520.0, 23_520.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[KEY_LISTEN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[DUCK], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "compress"))
            .field(FieldSpec::choice("tracking", &TRACKING_KEYS, "peak")),
    ]
}

fn index_of(keys: &'static [&'static str]) -> impl Fn(&str) -> Option<usize> {
    move |k| keys.iter().position(|x| *x == k)
}

/// The modes of the unit
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Gate,
    Compress,
    Expand,
    Limit,
    HardGate,
    CapsCompress,
}

impl Mode {
    fn from_index(i: usize) -> Mode {
        match i {
            0 => Mode::Gate,
            1 => Mode::Compress,
            2 => Mode::Expand,
            3 => Mode::Limit,
            4 => Mode::HardGate,
            _ => Mode::CapsCompress,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The helpers of the originals (ladspa-util.h, util/biquad.h, CMT utils.h, caps dsp/util.h)

/// `LIMIT(v, l, u)` of the originals, in double (the callers pass doubles)
fn limit_d(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// `DB_CO(g)`: 10^(g/20), 0 at -90 dB and below (float)
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10f32.powf(g * 0.05) } else { 0.0 }
}

/// The threshold of a CMT or hard gate port, from the strip's dB: 10^(dB/20) (float, as the originals' ports are)
pub fn linear_threshold(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

/// `flush_to_zero` of ladspa-util.h: magnitudes under 2^-111 (a zero exponent field below 16) become 0
fn flush_to_zero(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// `f_round` of ladspa-util.h, the round-half-even of `lrintf`
fn f_round(f: f32) -> i32 {
    f.round_ties_even() as i32
}

/// CMT's `calculate60dBDrag`: the factor that drops the level by 60 dB in `seconds`
fn drag_60db(seconds: f32, rate: f32) -> f32 {
    if seconds <= 0.0 { 0.0 } else { 1000f64.powf((-1.0f32 / (seconds * rate)) as f64) as f32 }
}

/// A biquad of util/biquad.h (the floats of the originals' `bq_t`)
#[derive(Clone, Copy, Default, Debug)]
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
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 + self.a1 * self.y1 + self.a2 * self.y2;
        let y = flush_to_zero(y);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    /// `ls_set_params`: a low shelf
    fn low_shelf(&mut self, fc: f32, gain: f32, slope: f32, fs: f32) {
        let w = (2.0f32 as f64 * std::f64::consts::PI * limit_d(fc as f64, 1.0, fs as f64 / 2.0) / fs as f64) as f32;
        let cw = w.cos();
        let sw = w.sin();
        let a = 10f32.powf(gain * 0.025);
        let s = slope.clamp(0.0001, 1.0);
        // (A - 1.0) * (A - 1.0) is a double product in the original
        let p = ((a - 1.0f32) as f64) * (a as f64 - 1.0f64);
        let b = (((1.0f32 + a * a) / s) as f64 - p).sqrt() as f32;
        let apc = cw * (a + 1.0);
        let amc = cw * (a - 1.0);
        let bs = b * sw;
        let a0r = 1.0 / (a + 1.0 + amc + bs);
        self.b0 = a0r * a * (a + 1.0 - amc + bs);
        self.b1 = a0r * 2.0 * a * (a - 1.0 - apc);
        self.b2 = a0r * a * (a + 1.0 - amc - bs);
        self.a1 = a0r * 2.0 * (a - 1.0 + apc);
        self.a2 = a0r * (-a - 1.0 - amc + bs);
    }

    /// `hs_set_params`: a high shelf
    fn high_shelf(&mut self, fc: f32, gain: f32, slope: f32, fs: f32) {
        let w = (2.0f32 as f64 * std::f64::consts::PI * limit_d(fc as f64, 1.0, fs as f64 / 2.0) / fs as f64) as f32;
        let cw = w.cos();
        let sw = w.sin();
        let a = 10f32.powf(gain * 0.025);
        let s = slope.clamp(0.0001, 1.0);
        let p = (a - 1.0f32) * (a - 1.0f32);
        let b = (((1.0f32 + a * a) / s) - p).sqrt();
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
// The state of each mode

/// swh's gate: the detector, the state machine and the key shelves (one for the pair: linked)
#[derive(Clone, Copy, Default, Debug)]
struct GateState {
    env: f32,
    gate: f32,
    state: GateStage,
    hold: i32,
    lf: Biquad,
    hf: Biquad,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum GateStage {
    #[default]
    Closed,
    Opening,
    Open,
    Closing,
}

/// One side of a CMT dynamics or of the caps compressor: each side is its own copy of the original
#[derive(Clone, Copy, Debug)]
struct Side {
    /// CMT's envelope follower
    env: f32,
    /// caps: the squares summed over four samples, the RMS of the last 64 of them, the RMS detector's output and
    /// the envelope, the gain and its target, the sample counter, the RMS window and its running sum
    sum: f32,
    amp: f32,
    cenv: f32,
    gain: f32,
    gain_t: f32,
    count: u32,
    window: [f32; 64],
    write: usize,
    rms_sum: f64,
}

impl Default for Side {
    fn default() -> Self {
        Self {
            env: 0.0,
            sum: 0.0,
            amp: 0.0,
            cenv: 0.0,
            gain: 0.0,
            gain_t: 0.0,
            count: 0,
            window: [0.0; 64],
            write: 0,
            rms_sum: 0.0,
        }
    }
}

impl Side {
    /// caps' `RMS::process`: stores a square, returns the window's RMS
    fn rms_process(&mut self, x: f32) -> f32 {
        self.rms_sum -= self.window[self.write] as f64;
        self.window[self.write] = x;
        self.rms_sum += x as f64;
        self.write = (self.write + 1) & 63;
        (self.rms_sum.abs() / 64.0).sqrt() as f32
    }
}

/// The live frame's accumulators, since the last frame
#[derive(Clone, Copy, Debug)]
struct Meter {
    level: f32,
    gain: f32,
}

impl Default for Meter {
    fn default() -> Self {
        Self { level: 0.0, gain: 1.0 }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The unit

/// The settings of one frame of a piece: the continuous controls at the place the glide has reached there
#[derive(Clone, Copy, Debug)]
struct Piece {
    threshold_db: f32,
    ratio: f32,
    attack_ms: f32,
    release_ms: f32,
    hold_ms: f32,
    range_db: f32,
    knee: f32,
    makeup: f32,
    lf_fc: f32,
    hf_fc: f32,
    listen: bool,
}

/// The knobs of a piece, each as the ramp it moves over the piece: the continuous ones glide sample by sample (a knob
/// that did not move is its value at both ends), the switches are read at the piece's start
#[derive(Clone, Copy, Debug)]
struct Ramps {
    threshold: Ramp,
    ratio: Ramp,
    attack: Ramp,
    release: Ramp,
    hold: Ramp,
    range: Ramp,
    knee: Ramp,
    makeup: Ramp,
    lf_fc: Ramp,
    hf_fc: Ramp,
    listen: bool,
    duck: bool,
}

impl Piece {
    /// The frame `i` of a piece of `n` frames
    #[inline]
    fn at(r: &Ramps, i: usize, n: usize) -> Piece {
        Piece {
            threshold_db: r.threshold.at(i, n),
            ratio: r.ratio.at(i, n),
            attack_ms: r.attack.at(i, n),
            release_ms: r.release.at(i, n),
            hold_ms: r.hold.at(i, n),
            range_db: r.range.at(i, n),
            knee: r.knee.at(i, n),
            makeup: r.makeup.at(i, n),
            lf_fc: r.lf_fc.at(i, n),
            hf_fc: r.hf_fc.at(i, n),
            listen: r.listen,
        }
    }
}

/// The gate's key shelves are re-set this often while their frequencies glide (the coefficients of a shelf cost a few
/// transcendental calls, and a frequency moves little in 32 samples)
const SHELF_EVERY: usize = 32;

struct DynStrip {
    knobs: Knobs<KNOBS>,
    mode: Mode,
    peak_tracking: bool,
    rate: f32,
    gate: GateState,
    sides: [Side; 2],
    meter: Meter,
}

impl DynStrip {
    fn new(knobs: Knobs<KNOBS>, mode: Mode, peak_tracking: bool, rate: f32) -> Self {
        Self {
            knobs,
            mode,
            peak_tracking,
            rate,
            gate: GateState::default(),
            sides: [Side::default(); 2],
            meter: Meter::default(),
        }
    }

    fn ramps(&self) -> Ramps {
        let k = &self.knobs;
        Ramps {
            threshold: k.ramp(THRESHOLD),
            ratio: k.ramp(RATIO),
            attack: k.ramp(ATTACK),
            release: k.ramp(RELEASE),
            hold: k.ramp(HOLD),
            range: k.ramp(RANGE),
            knee: k.ramp(KNEE),
            makeup: k.ramp(MAKEUP),
            lf_fc: k.ramp(LF_FC),
            hf_fc: k.ramp(HF_FC),
            listen: k.on(KEY_LISTEN),
            duck: k.on(DUCK),
        }
    }

    /// swh's `runGate` (and `runStereo_gate`, the same on the pair's mean, with both sides multiplied by the one gain)
    fn gate_piece(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>, r: &Ramps) {
        let fs = self.rate;
        let n = frames.len();
        let g = &mut self.gate;
        for (i, frame) in frames.iter_mut().enumerate() {
            let p = Piece::at(r, i, n);
            if i % SHELF_EVERY == 0 {
                g.lf.low_shelf(p.lf_fc, -40.0, 0.6, fs);
                g.hf.high_shelf(p.hf_fc, -50.0, 0.6, fs);
            }
            let cut = db_co(p.range_db);
            let t_level = db_co(p.threshold_db);
            let a_rate = 1000.0f32 / (p.attack_ms * fs);
            let d_rate = 1000.0f32 / (p.release_ms * fs);
            let hold_samples = f_round(p.hold_ms * fs * 0.001f32);
            let input = match key {
                Some(k) => (k[i][0] + k[i][1]) / 2.0,
                None => (frame[0] + frame[1]) / 2.0,
            };
            let post = g.lf.run(input);
            let post = g.hf.run(post);
            let apost = post.abs();
            if apost > g.env {
                g.env = apost;
            } else {
                g.env = apost * 0.0001 + g.env * (1.0 - 0.0001);
            }
            match g.state {
                GateStage::Closed => {
                    if g.env >= t_level {
                        g.state = GateStage::Opening;
                    }
                }
                GateStage::Opening => {
                    g.gate += a_rate;
                    if g.gate >= 1.0 {
                        g.gate = 1.0;
                        g.state = GateStage::Open;
                        g.hold = hold_samples;
                    }
                }
                GateStage::Open => {
                    if g.hold <= 0 {
                        if g.env < t_level {
                            g.state = GateStage::Closing;
                        }
                    } else {
                        g.hold -= 1;
                    }
                }
                GateStage::Closing => {
                    g.gate -= d_rate;
                    if g.env >= t_level {
                        g.state = GateStage::Opening;
                    } else if g.gate <= 0.0 {
                        g.gate = 0.0;
                        g.state = GateStage::Closed;
                    }
                }
            }
            let applied = cut * (1.0 - g.gate) + g.gate;
            if p.listen {
                frame[0] = post;
                frame[1] = post;
            } else {
                frame[0] *= applied;
                frame[1] *= applied;
            }
            let level = g.env;
            let gain = applied;
            self.meter.level = self.meter.level.max(level);
            self.meter.gain = self.meter.gain.min(gain);
        }
    }

    /// CMT's `runCompressor_*`, `runExpander_*` and `runLimiter_*` for one side
    fn cmt_piece(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>, r: &Ramps) {
        let mode = self.mode;
        let peak = self.peak_tracking;
        let rate = self.rate;
        let n = frames.len();
        for (i, frame) in frames.iter_mut().enumerate() {
            let p = Piece::at(r, i, n);
            let threshold = (linear_threshold(p.threshold_db)).max(0.0);
            let one_over = 1.0 / threshold;
            // the ratio port of CMT is the slope 1/n
            let slope = 1.0 / p.ratio;
            let ratio_minus_one = slope - 1.0;
            let one_minus_ratio = 1.0 - slope;
            let drag_attack = drag_60db(p.attack_ms * 0.001, rate);
            let drag_decay = drag_60db(p.release_ms * 0.001, rate);
            for s in 0..2 {
                let det = match key {
                    Some(k) => k[i][s],
                    None => frame[s],
                };
                let target = if peak { det.abs() } else { det * det };
                let side = &mut self.sides[s];
                if target > side.env {
                    side.env = side.env * drag_attack + target * (1.0 - drag_attack);
                } else {
                    side.env = side.env * drag_decay + target * (1.0 - drag_decay);
                }
                let amp = if peak { side.env } else { side.env.sqrt() };
                let gain: f32 = match mode {
                    Mode::Compress => {
                        if amp < threshold {
                            1.0
                        } else {
                            let g = ((amp * one_over) as f64).powf(ratio_minus_one as f64) as f32;
                            if g.is_nan() { 0.0 } else { g }
                        }
                    }
                    Mode::Expand => {
                        if amp > threshold {
                            1.0
                        } else {
                            let g = ((amp * one_over) as f64).powf(one_minus_ratio as f64) as f32;
                            if g.is_nan() { 0.0 } else { g }
                        }
                    }
                    _ => {
                        // Limit
                        if amp < threshold {
                            1.0
                        } else {
                            let g = threshold / amp;
                            if g.is_nan() { 0.0 } else { g }
                        }
                    }
                };
                self.meter.level = self.meter.level.max(det.abs());
                self.meter.gain = self.meter.gain.min(gain);
                frame[s] *= gain;
            }
        }
    }

    /// CMT's `hardgate.cpp` `run`, for each side
    fn hard_gate_piece(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>, r: &Ramps) {
        let n = frames.len();
        for (i, frame) in frames.iter_mut().enumerate() {
            let threshold = linear_threshold(Piece::at(r, i, n).threshold_db).min(1.0);
            for s in 0..2 {
                let det = match key {
                    Some(k) => k[i][s],
                    None => frame[s],
                };
                self.meter.level = self.meter.level.max(det.abs());
                if det < threshold && det > -threshold {
                    self.meter.gain = self.meter.gain.min(0.0);
                    frame[s] = 0.0;
                }
            }
        }
    }

    /// caps' `Compress::one_cycle`, for each side (one copy each: the mono compressor)
    fn caps_piece(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>, r: &Ramps) {
        let fs = self.rate as f64;
        let n = frames.len();
        for (i, frame) in frames.iter_mut().enumerate() {
            let p = Piece::at(r, i, n);
            let range = 10f64.powf(limit_d(p.makeup as f64, 0.0, 24.0) * 0.05) as f32;
            let ratio = (p.ratio.clamp(1.0, 10.0) - 1.0) / p.ratio.clamp(1.0, 10.0);
            let attack_s = (p.attack_ms * 0.001).clamp(0.001, 1.0);
            let release_s = (p.release_ms * 0.001).clamp(0.001, 1.0);
            let ga = (-1.0 / (fs * attack_s as f64)).exp();
            let gr = (-1.0 / (fs * release_s as f64)).exp();
            let threshold = p.threshold_db.clamp(-30.0, 400.0);
            let knee = p.knee.clamp(1.0, 10.0);
            let knee0 = (db2lin((threshold - knee) as f64)) as f32;
            let knee1 = (db2lin((threshold + knee) as f64)) as f32;
            let ef_a = (ga * 0.25) as f32;
            let ef_ai = 1.0 - ef_a;
            for s in 0..2 {
                let det = match key {
                    Some(k) => k[i][s],
                    None => frame[s],
                };
                let side = &mut self.sides[s];
                side.sum += det * det;
                if side.amp > side.cenv {
                    side.cenv = (side.cenv as f64 * ga + side.amp as f64 * (1.0 - ga)) as f32;
                } else {
                    side.cenv = (side.cenv as f64 * gr + side.amp as f64 * (1.0 - gr)) as f32;
                }
                let c = side.count;
                side.count = side.count.wrapping_add(1);
                if c & 3 == 3 {
                    let sum = side.sum;
                    side.amp = side.rms_process((sum as f64 * 0.25) as f32);
                    side.sum = 0.0;
                    let env = side.cenv;
                    if env < knee0 {
                        side.gain_t = 1.0;
                    } else if env < knee1 {
                        let x = (-((threshold - knee) as f64 - lin2db(env as f64)) / knee as f64) as f32;
                        side.gain_t = db2lin((-knee * ratio * x * x * 0.25f32) as f64) as f32;
                    } else {
                        side.gain_t = db2lin((threshold as f64 - lin2db(env as f64)) * ratio as f64) as f32;
                    }
                }
                side.gain = side.gain * ef_a + side.gain_t * ef_ai;
                let gain = side.gain;
                self.meter.level = self.meter.level.max(det.abs());
                self.meter.gain = self.meter.gain.min(gain * range);
                frame[s] = frame[s] * gain * range;
            }
        }
    }
}

/// caps' `db2lin` and `lin2db` (dsp/util.h, in double)
fn db2lin(db: f64) -> f64 {
    10f64.powf(db * 0.05)
}

fn lin2db(lin: f64) -> f64 {
    20.0 * lin.log10()
}

impl Effect for DynStrip {
    const SIDECHAIN: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let r = self.ramps();
        if r.duck && key.is_none() {
            // ducking with nothing to duck: the signal passes, the detector keeps its state
            self.knobs.settle();
            return;
        }
        match self.mode {
            Mode::Gate => self.gate_piece(frames, key, &r),
            Mode::Compress | Mode::Expand | Mode::Limit => self.cmt_piece(frames, key, &r),
            Mode::HardGate => self.hard_gate_piece(frames, key, &r),
            Mode::CapsCompress => self.caps_piece(frames, key, &r),
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.gate = GateState::default();
        self.sides = [Side::default(); 2];
        self.meter = Meter::default();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.gate = old.gate;
        self.sides = old.sides;
        self.meter = old.meter;
        true
    }

    /// The live frame: the detector's level in dB and the deepest gain in dB, since the last frame
    fn display(&mut self, frame: &mut [u8]) {
        let level = (20.0 * self.meter.level.max(1e-6).log10()).max(-120.0);
        let gain = (20.0 * self.meter.gain.max(1e-6).log10()).max(-120.0);
        put_f32s(frame, &[level, gain]);
        self.meter = Meter::default();
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = Mode::from_index(view.choice("mode", index_of(&MODE_KEYS))?);
    let peak_tracking = view.choice("tracking", index_of(&TRACKING_KEYS))? == 0;
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(DynStrip::new(knobs, mode, peak_tracking, rate)))
}
