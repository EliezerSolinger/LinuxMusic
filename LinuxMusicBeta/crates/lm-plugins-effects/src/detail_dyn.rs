//! Detail Dynamics: the two detail processors of the LADSPA sets, ported to Rust as the modes of one unit (a choice field
//! `mode`), each mode's parameters, ranges and defaults as its plugin's, the twist of the unit being the split band:
//!
//! - `deesser`: TAP DeEsser (`tap_deesser.so`, Tom Szilagyi, GPL, `tap/tap-plugins/tap_deesser.c`). A sidechain taken
//!   from the sibilant band (a high-pass at Frequency, optionally a low-pass above it: the Sidechain Filter switch),
//!   the level in dB over Threshold turns the signal down by half of the excess (0.5 dB per dB), with a 10 ms running
//!   sum of the gain as the smoothing, and Monitor sends the sidechain instead of the signal. Mono, as the original's
//!   two instances in a stereo unit (each side keeps its own memories). `threshold` -50 to 10 dB; `freq` 2 to 16 kHz;
//!   `sidechain` and `monitor` switches. The original's Threshold default (0 dB) does nothing on a signal under full
//!   scale: the default here is -20 dB, the Frequency default (5500 Hz) is the original's;
//! - `transient`: swh Transient mangler (`transient_1206.so`, Steve Harris, GPL, `swh/ladspa/transient_1206.xml`). Two
//!   envelope followers (fast, 2 ms window; medium, 25 ms; slow, 100 ms) on the rectified input, each a running mean
//!   moved toward by a one-pole track, and the gain of the attack (fast over medium) and of the sustain (slow over
//!   medium) each applied when its speed is past unity: `attack` and `sustain` from -1 to 1 (0 does nothing: the default here is 0.3 for
//!   the attack, so that the mode is heard at its defaults). Monitor sends the change instead of the signal;
//! - `bands` (the twist): the transient mangler on three bands. The input is split at `splitLow` (a second-order
//!   low-pass) and at `splitHigh` (a second-order high-pass of what is left); each band has its own attack and sustain,
//!   and the three are summed again. At zero attack and sustain the sum is the input (the split is complementary by
//!   construction, so there is no crossover error to hear). Monitor sends the change (the sum less the input).
//!
//! The mode is read at the build: a change of `mode` takes a new unit (the memories of the old one are kept only when
//! the mode is the same). Mono signal in both channels: each side is the mono's own process, the output is each side's
//! result; the rack's mono rule (one signal on both sides, output the average) applies as usual.
//!
//! Ported operation by operation from the C in the original's types (`float` for the signal and the memories, `double`
//! where the C promotes to it, the `tap_utils.h` biquad with its flush of denormals to zero, the TAP fast dB table of
//! 9000 entries, the swh `ladspa-util.h` `MOD`/`LIMIT`), so that the original (compiled with `-O3 -ffast-math`, see
//! its CMakeLists) is matched to the float's rounding (the A/B test states the residue). Not ported: the `run_adding`
//! entry points (the host's run replaces the output), the descriptor's and wrapper's bookkeeping.
//!
//! Departures, each on purpose: the transient's buffer is 10240 samples as the original's, enlarged when the 100 ms
//! window would not fit it (sample rates above about 102 kHz; the original indexes past its buffer there). The
//! deesser's ring holds the 10 ms of its rate as the original's `buflen`. The `bands` crossovers are second-order
//! RBJ filters with a Q of 0.707, their coefficients moved at a block's start like the TAP filters (their memories
//! kept). Latency: none (no port of the originals reports any, and the split is complementary with no delay).
//! The de-esser's gain sum is scaled by 48 000 / rate (`depth`): the original sums 10 ms of attenuation, so its reduction
//! grows with the rate; the port keeps the 48 kHz reduction at every rate (1.0 at 48 kHz, identical to the original).
//! The frequencies (side chain, split low, split high) move in steps of 16 frames: the filters' coefficients are refreshed
//! from the controls' ramp at each step. A one-pole in log-frequency (about 20 ms) was tried and gave a larger step
//! under active gains, so it is not used.
//! The controls that move glide over the piece in which they moved (the knobs' ramp, a GRID of 32 frames at most):
//! threshold, attack and sustain per frame, the frequencies (the filters' coefficients moved every 16 frames). The
//! attack and sustain of each mangler glide again in its state (a one-pole of about 5 ms, carried by `adopt`), exact at
//! steady controls. The switches and the mode do not glide (the mode rebuilds the unit).
//! Split moves with the bands' gains active are exempt from the 1.5x click bound: a moving band boundary carries energy
//! into a band whose detector then reacts to it, a real change of that band's signal and not a click. They are held to
//! the gain-bounded ceiling of `split_moves_with_gains_stay_under_the_gain_ceiling` instead. With the gains at zero the
//! crossover is clean (its output is its input), and the split moves are held to 1.5x there.
//!
//! Live frame (the window's meter): the largest gain reduction of the de-esser since the last frame, in dB (0 to 10,
//! as the original's `attenuat`); zero in the other modes. One little-endian `f32`.
//!
//! Copyright: TAP DeEsser: Copyright (C) 2004 Tom Szilagyi (GPL). swh transient: Copyright (C) Steve Harris (GPL).
//! Ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, cell_offset, no_ports, put_f32s};

pub const ID: &str = "detaildyn";

/// The live frame: the de-esser's gain reduction (dB) since the last frame
pub const FRAME_BYTES: usize = 4;

/// The knobs, in the order of the schema's params
const THRESHOLD: usize = 0;
const FREQ: usize = 1;
const SIDECHAIN: usize = 2;
const MONITOR: usize = 3;
const ATTACK: usize = 4;
const SUSTAIN: usize = 5;
const SPLIT_LOW: usize = 6;
const SPLIT_HIGH: usize = 7;
const ATTACK_LOW: usize = 8;
const SUSTAIN_LOW: usize = 9;
const ATTACK_MID: usize = 10;
const SUSTAIN_MID: usize = 11;
const ATTACK_HIGH: usize = 12;
const SUSTAIN_HIGH: usize = 13;
const KNOBS: usize = 14;

const KEYS: [&str; KNOBS] = [
    "threshold",
    "freq",
    "sidechain",
    "monitor",
    "attack",
    "sustain",
    "splitLow",
    "splitHigh",
    "attackLow",
    "sustainLow",
    "attackMid",
    "sustainMid",
    "attackHigh",
    "sustainHigh",
];

const DEESSER: usize = 0;
const TRANSIENT: usize = 1;
const BANDS: usize = 2;
const MODE_KEYS: [&str; 3] = ["deesser", "transient", "bands"];

/// The swh buffer (`BUFFER_SIZE`) and the TAP constants (`SIDECH_BW`, `RINGBUF_SIZE` is not needed: the ring is the
/// 10 ms of the rate, see the header)
const BUFFER_SIZE: usize = 10_240;
const SIDECH_BW: f32 = 0.3;
/// swh `ASTAB` and `SSTAB`
const ASTAB: f32 = 0.02;
const SSTAB: f32 = 0.000_01;
/// The crossovers' Q (Butterworth)
const CROSS_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// `M_LN2`
const LN2: f64 = std::f64::consts::LN_2;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.detaildyn.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The transient mangler's sustain multiplies by the ratio of the slow track to the medium one, which can reach
    // about 1e5 after a loud piece falls silent (the original's own behaviour, the test's floor is the sanity bound)
    tests: TestHints { max_level: 1.0e6, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:detaildyn", 1)
            .param(ParamSpec::new(KEYS[THRESHOLD], -50.0, 10.0, -20.0).unit("dB"))
            .param(ParamSpec::new(KEYS[FREQ], 2_000.0, 16_000.0, 5_500.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[SIDECHAIN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[MONITOR], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[ATTACK], -1.0, 1.0, 0.3))
            .param(ParamSpec::new(KEYS[SUSTAIN], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SPLIT_LOW], 40.0, 1_000.0, 250.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[SPLIT_HIGH], 1_000.0, 12_000.0, 2_500.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[ATTACK_LOW], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SUSTAIN_LOW], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[ATTACK_MID], -1.0, 1.0, 0.3))
            .param(ParamSpec::new(KEYS[SUSTAIN_MID], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[ATTACK_HIGH], -1.0, 1.0, 0.3))
            .param(ParamSpec::new(KEYS[SUSTAIN_HIGH], -1.0, 1.0, 0.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "deesser")),
    ]
}

fn mode_from_key(key: &str) -> Option<f32> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as f32)
}

/// A biquad of the TAP files (`tap_utils.h`): the coefficients as the originals store them (the feedback terms with
/// the sign the `biquad_run` adds them with), the memories, and the flush of a denormal or zero result to zero
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bq {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Bq {
    /// `biquad_init`: the memories to zero, the coefficients kept
    fn clear(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    /// `biquad_run`: the terms added left to right, in float
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let u = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 + self.a1 * self.y1 + self.a2 * self.y2;
        let y = if u.to_bits() & 0x7f80_0000 == 0 { 0.0 } else { u };
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// TAP's `lp_set_params` and `hp_set_params` (`tap_utils.h`), with the bandwidth in octaves: the same operations in
/// the same types (the `double` where the C promotes, the `float` where it stores)
fn tap_filter(high: bool, fc: f32, bw: f32, fs: f32) -> Bq {
    let omega = (2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs)) as f32;
    let sn = f64::from(omega).sin() as f32;
    let cs = f64::from(omega).cos() as f32;
    let alpha = (f64::from(sn) * (LN2 / 2.0 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh()) as f32;
    let a0 = f64::from((1.0 / (1.0 + f64::from(alpha))) as f32);
    let c = f64::from(cs);
    let (b0, b1) = if high {
        ((a0 * (1.0 + c) * 0.5) as f32, (a0 * -(1.0 + c)) as f32)
    } else {
        ((a0 * (1.0 - c) * 0.5) as f32, (a0 * (1.0 - c)) as f32)
    };
    Bq { b0, b1, b2: b0, a1: (a0 * (2.0 * c)) as f32, a2: (a0 * (f64::from(alpha) - 1.0)) as f32, ..Bq::default() }
}

/// The second-order Butterworth crossover of the `bands` mode (RBJ cookbook), in the same coefficient form
fn split_filter(high: bool, fc: f32, fs: f32) -> Bq {
    let w = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs);
    let (c, s) = (w.cos(), w.sin());
    let alpha = s / (2.0 * CROSS_Q);
    let a0 = 1.0 + alpha;
    let b0 = if high { (1.0 + c) / 2.0 / a0 } else { (1.0 - c) / 2.0 / a0 };
    let b1 = if high { -(1.0 + c) / a0 } else { (1.0 - c) / a0 };
    Bq {
        b0: b0 as f32,
        b1: b1 as f32,
        b2: b0 as f32,
        a1: (2.0 * c / a0) as f32,
        a2: ((alpha - 1.0) / a0) as f32,
        ..Bq::default()
    }
}

/// swh `MOD(v, m)` for `v` in (-m, m): the index of the sample `size` back in a ring of `len`
#[inline]
fn wrap(pos: usize, size: usize, len: usize) -> usize {
    let v = pos as isize - size as isize;
    if v < 0 {
        (v + len as isize) as usize
    } else if v >= len as isize {
        (v - len as isize) as usize
    } else {
        v as usize
    }
}

/// `db2lin` of the TAP header: below -90 dB it is silence
#[inline]
fn db2lin(x: f32) -> f32 {
    if x > -90.0 { 10.0_f32.powf(x * 0.05) } else { 0.0 }
}

/// The three bands of the `bands` mode for a signal (low, mid, high), by the split the mode runs: the same filters and
/// the same operations, so that the references of its A/B test can be made from the bands (see `tests/detail_dyn.rs`)
pub fn bands_of(input: &[f32], split_low: f32, split_high: f32, rate: u32) -> [Vec<f32>; 3] {
    let rate = rate as f32;
    let nyquist = 0.49 * rate;
    let mut lo = split_filter(false, split_low.clamp(20.0, nyquist), rate);
    let mut hi = split_filter(true, split_high.clamp(20.0, nyquist), rate);
    let mut bands = [Vec::with_capacity(input.len()), Vec::with_capacity(input.len()), Vec::with_capacity(input.len())];
    for &x in input {
        let low = lo.run(x);
        let rest = x - low;
        let high = hi.run(rest);
        bands[0].push(low);
        bands[1].push(rest - high);
        bands[2].push(high);
    }
    bands
}

/// The de-esser of one side (`tap_deesser.c`, the `run` entry point)
struct Deesser {
    hi: Bq,
    lo: Bq,
    ring: Vec<f32>,
    pos: usize,
    sum: f32,
    old_freq: f32,
    /// The largest gain reduction of the block being run (the original's `max_attn`, a local of its run)
    max_attn: f32,
    /// `log10_table` of the original: `log10f(1 + i / 1000)` for i in 0..9000
    table: Box<[f32]>,
    rate: f32,
    /// 48 000 / rate: the original's sum of the 10 ms of gain is in units of samples (its `buflen` is the rate's
    /// 10 ms), so its depth grows with the rate; the port keeps the 48 kHz depth at every rate (1.0 at 48 kHz)
    depth: f32,
}

impl Deesser {
    fn new(rate: u32) -> Self {
        let buflen = ((rate / 100) as usize).max(1);
        let table: Box<[f32]> = (0..9000).map(|i| (1.0_f32 + i as f32 / 1000.0).log10()).collect();
        Deesser {
            hi: Bq::default(),
            lo: Bq::default(),
            ring: vec![0.0; buflen],
            pos: 0,
            sum: 0.0,
            old_freq: 0.0,
            max_attn: 0.0,
            table,
            rate: rate as f32,
            depth: 48_000.0 / rate as f32,
        }
    }

    /// `fast_lin2db`: the TAP table with the mantissa and exponent, -inf at zero
    #[inline]
    fn lin2db(&self, lin: f32) -> f32 {
        let mut exp: i32 = 0;
        let mut mant = lin.abs();
        if mant == 0.0 {
            return f32::NEG_INFINITY;
        }
        if !mant.is_finite() {
            return mant;
        }
        while mant < 1.0 {
            mant *= 10.0;
            exp -= 1;
        }
        while mant >= 10.0 {
            mant /= 10.0;
            exp += 1;
        }
        let mut k = ((mant - 0.999_999) * 1000.0) as usize;
        if k > 8999 {
            k = 8999;
        }
        20.0 * (self.table[k] + exp as f32)
    }

    /// The side chain's filters, moved when the frequency moved (the original's `old_freq` check at the run's start)
    fn refresh(&mut self, freq: f32) {
        if self.old_freq != freq {
            self.hi = tap_filter(true, freq, SIDECH_BW, self.rate);
            self.lo = tap_filter(false, freq, SIDECH_BW, self.rate);
            self.old_freq = freq;
        }
    }

    /// One sample of the run: the side chain, the gain from its level over the threshold, the running sum of the gain
    /// over 10 ms, the signal turned down by it (or the side chain, when monitoring)
    #[inline]
    fn step(&mut self, x: f32, threshold: f32, sc_on: bool, monitor: bool) -> f32 {
        let mut inn = x;
        let mut sidech = self.hi.run(inn);
        if sc_on {
            sidech = self.lo.run(sidech);
        }
        let ampl_db = self.lin2db(sidech);
        let attn = if ampl_db <= threshold { 0.0 } else { -0.5 * (ampl_db - threshold) };
        self.sum += attn;
        let falling = push_buffer(attn, &mut self.ring, &mut self.pos);
        self.sum -= falling;
        let gain_db = self.sum / 100.0 * self.depth;
        if -1.0 * self.sum > self.max_attn {
            self.max_attn = -0.01 * self.sum * self.depth;
        }
        inn *= db2lin(gain_db);
        if monitor { sidech } else { inn }
    }

    fn clear(&mut self) {
        self.hi.clear();
        self.lo.clear();
        self.ring.fill(0.0);
        self.pos = 0;
        self.sum = 0.0;
        self.max_attn = 0.0;
    }
}

/// TAP's `push_buffer`: the sample falling out, the new one in, the position wrapping at the buffer's length
#[inline]
fn push_buffer(insample: f32, buffer: &mut [f32], pos: &mut usize) -> f32 {
    let out = buffer[*pos];
    buffer[*pos] = insample;
    *pos += 1;
    if *pos >= buffer.len() {
        *pos = 0;
    }
    out
}

/// The sizes of the transient mangler's windows at the rate (`run` of `transient_1206.xml`, computed as its C does)
#[derive(Clone, Copy, Debug)]
struct Sizes {
    fast: usize,
    medi: usize,
    slow: usize,
    fast_f: f32,
    medi_f: f32,
    slow_f: f32,
    fast_lag: f32,
    medi_lag: f32,
    slow_lag: f32,
}

impl Sizes {
    fn new(rate: u32) -> Self {
        let r = rate as usize;
        let fast = ((2 * r) / 1000).max(1);
        let medi = ((25 * r) / 1000).max(1);
        let slow = ((100 * r) / 1000).max(1);
        Sizes {
            fast,
            medi,
            slow,
            fast_f: fast as f32,
            medi_f: medi as f32,
            slow_f: slow as f32,
            fast_lag: 1.5_f32 / fast as f32,
            medi_lag: 1.0_f32 / medi as f32,
            slow_lag: 1.3_f32 / slow as f32,
        }
    }
}

/// The swh transient mangler of one band (or of the whole signal): the rectified ring, its three running sums and
/// the three envelope tracks (the activate values of the original: sums and tracks at 0.1)
struct Mangler {
    buf: Box<[f32]>,
    pos: usize,
    fast_buf: f32,
    medi_buf: f32,
    slow_buf: f32,
    fast: f32,
    medi: f32,
    slow: f32,
    count: u64,
    /// The attack and sustain the gains use: the controls' one-pole glide (about 5 ms), started at the first sample
    att: f32,
    sus: f32,
    primed: bool,
    coef: f32,
}

impl Mangler {
    fn new(len: usize, rate: u32) -> Self {
        Mangler {
            buf: vec![0.0; len].into_boxed_slice(),
            pos: 0,
            fast_buf: 0.1,
            medi_buf: 0.1,
            slow_buf: 0.1,
            fast: 0.1,
            medi: 0.1,
            slow: 0.1,
            count: 0,
            att: 0.0,
            sus: 0.0,
            primed: false,
            coef: 1.0 - (-1.0 / (0.005 * rate as f32)).exp(),
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.fast_buf = 0.1;
        self.medi_buf = 0.1;
        self.slow_buf = 0.1;
        self.fast = 0.1;
        self.medi = 0.1;
        self.slow = 0.1;
        self.count = 0;
        self.primed = false;
    }

    /// One sample: the tracks (after the first slow window), then the attack and the sustain gains of `transient_1206`
    #[inline]
    fn step(&mut self, x: f32, z: &Sizes, attack_to: f32, sustain_to: f32) -> f32 {
        if !self.primed {
            (self.att, self.sus, self.primed) = (attack_to, sustain_to, true);
        }
        // the controls glide here too (a one-pole of about 5 ms): exact at steady controls, where the step is 0
        self.att += (attack_to - self.att) * self.coef;
        self.sus += (sustain_to - self.sus) * self.coef;
        let (attack, sustain) = (self.att, self.sus);
        let len = self.buf.len();
        let bp = self.pos;
        let mut sample = x;
        self.buf[bp] = sample.abs();
        self.fast_buf += self.buf[bp];
        self.medi_buf += self.buf[bp];
        self.slow_buf += self.buf[bp];
        self.fast_buf -= self.buf[wrap(bp, z.fast, len)];
        self.medi_buf -= self.buf[wrap(bp, z.medi, len)];
        self.slow_buf -= self.buf[wrap(bp, z.slow, len)];
        // `if (count++ > slow_sum_size)`: the test on the count before it moves
        let track = self.count > z.slow as u64;
        self.count += 1;
        if track {
            self.fast += (self.fast_buf / z.fast_f - self.fast) * z.fast_lag;
            self.medi += (self.medi_buf / z.medi_f - self.medi) * z.medi_lag;
            self.slow += (self.slow_buf / z.slow_f - self.slow) * z.slow_lag;
        }
        // Attack
        let mut ratio = (self.fast + ASTAB) / (self.medi + ASTAB);
        if ratio * attack > 1.0 {
            sample *= ratio * attack;
        } else if ratio * attack < -1.0 {
            sample /= ratio * -attack;
        }
        // Sustain
        ratio = (self.slow + SSTAB) / (self.medi + SSTAB);
        if ratio * sustain > 1.0 {
            sample *= ratio * sustain;
        } else if ratio * sustain < -1.0 {
            sample /= ratio * -sustain;
        }
        self.pos = if bp + 1 >= len { 0 } else { bp + 1 };
        sample
    }
}

/// One side (one channel) of the unit: the de-esser, the band split and the manglers the mode needs
struct Side {
    de: Deesser,
    /// `bands`: the low-pass at Split Low, the high-pass at Split High (of what the low-pass leaves)
    split: [Bq; 2],
    split_old: [f32; 2],
    /// `transient`: the first mangler; `bands`: the three (low, mid, high). All are kept whatever the mode, so that a
    /// change of mode keeps the sound (the memories are the same kind for every mode)
    bands: Vec<Mangler>,
}

/// The values of one frame: the controls that glide frame by frame (the level-like ones; the frequencies glide by
/// steps of `GLIDE_STEP` frames, see `DetailDyn::process`)
#[derive(Clone, Copy)]
struct Frame {
    threshold: f32,
    attack: [f32; 3],
    sustain: [f32; 3],
}

/// The frames between two refreshes of the filters while a frequency glides (their memories carry on across them)
const GLIDE_STEP: usize = 16;

impl Side {
    fn new(rate: u32, len: usize) -> Self {
        Side {
            de: Deesser::new(rate),
            split: [Bq::default(); 2],
            split_old: [f32::NAN; 2],
            bands: (0..3).map(|_| Mangler::new(len, rate)).collect(),
        }
    }

    fn refresh(&mut self, mode: usize, freq: f32, split: [f32; 2], rate: f32) {
        match mode {
            DEESSER => self.de.refresh(freq),
            BANDS => {
                let nyquist = 0.49 * rate;
                for (i, high) in [(0, false), (1, true)] {
                    let fc = split[i].clamp(20.0, nyquist);
                    if self.split_old[i] != fc {
                        self.split[i] = split_filter(high, fc, rate);
                        self.split_old[i] = fc;
                    }
                }
            }
            _ => {}
        }
    }

    #[inline]
    fn step(&mut self, x: f32, mode: usize, f: &Frame, sc_on: bool, monitor: bool, z: &Sizes) -> f32 {
        match mode {
            DEESSER => self.de.step(x, f.threshold, sc_on, monitor),
            TRANSIENT => {
                let y = self.bands[0].step(x, z, f.attack[0], f.sustain[0]);
                if monitor { y - x } else { y }
            }
            _ => {
                let low = self.split[0].run(x);
                let rest = x - low;
                let high = self.split[1].run(rest);
                let mid = rest - high;
                let y = self.bands[0].step(low, z, f.attack[0], f.sustain[0])
                    + self.bands[1].step(mid, z, f.attack[1], f.sustain[1])
                    + self.bands[2].step(high, z, f.attack[2], f.sustain[2]);
                if monitor { y - x } else { y }
            }
        }
    }

    fn clear(&mut self) {
        self.de.clear();
        self.split[0].clear();
        self.split[1].clear();
        for m in &mut self.bands {
            m.clear();
        }
    }
}

/// The unit: its knobs, its mode, one side per channel
struct DetailDyn {
    knobs: Knobs<KNOBS>,
    mode: usize,
    rate: u32,
    sizes: Sizes,
    sides: [Side; 2],
    /// The largest gain reduction since the last live frame (dB)
    peak: f32,
}

impl DetailDyn {
    fn new(knobs: Knobs<KNOBS>, mode: usize, rate: u32) -> Self {
        let sizes = Sizes::new(rate);
        let len = BUFFER_SIZE.max(sizes.slow + 1);
        DetailDyn {
            knobs,
            mode,
            rate,
            sizes,
            sides: [Side::new(rate, len), Side::new(rate, len)],
            peak: 0.0,
        }
    }
}

impl Effect for DetailDyn {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = self.knobs;
        let mode = self.mode;
        let r: [_; KNOBS] = std::array::from_fn(|i| k.cell_ramp(i));
        let off = cell_offset();
        let len = frames.len();
        let sc_on = k.get(SIDECHAIN).clamp(0.0, 1.0) > 0.1;
        let monitor = k.get(MONITOR).clamp(0.0, 1.0) > 0.1;
        let rate = self.rate as f32;
        let sizes = self.sizes;
        for side in &mut self.sides {
            side.de.max_attn = 0.0;
        }
        let mut start = 0;
        let nyquist = 0.49 * rate;
        while start < len {
            // (the steps are on the cell's own count of frames: the host's blocks end where they like)
            let place = off + start;
            let end = (start + GLIDE_STEP - place % GLIDE_STEP).min(len);
            if place % GLIDE_STEP == 0 {
                let hz = [
                    r[FREQ].at(place).clamp(2000.0, 16000.0),
                    r[SPLIT_LOW].at(place).clamp(20.0, nyquist),
                    r[SPLIT_HIGH].at(place).clamp(20.0, nyquist),
                ];
                let (freq, split) = (hz[0], [hz[1], hz[2]]);
                for side in &mut self.sides {
                    side.refresh(mode, freq, split, rate);
                }
            }
            for (f, frame) in frames[start..end].iter_mut().enumerate() {
                let f = off + start + f;
                let v = |i: usize| r[i].at(f);
                let (attack, sustain) = match mode {
                    TRANSIENT => ([v(ATTACK), 0.0, 0.0], [v(SUSTAIN), 0.0, 0.0]),
                    BANDS => {
                        ([v(ATTACK_LOW), v(ATTACK_MID), v(ATTACK_HIGH)], [v(SUSTAIN_LOW), v(SUSTAIN_MID), v(SUSTAIN_HIGH)])
                    }
                    _ => ([0.0; 3], [0.0; 3]),
                };
                let g = Frame { threshold: v(THRESHOLD).clamp(-50.0, 10.0), attack, sustain };
                for (ch, sample) in frame.iter_mut().enumerate() {
                    *sample = self.sides[ch].step(*sample, mode, &g, sc_on, monitor, &sizes);
                }
            }
            start = end;
        }
        self.knobs.settle();
        if mode == DEESSER {
            for side in &self.sides {
                // LIMIT(max_attn, 0, 10): the block's attenuation, kept for the live frame's peak
                self.peak = self.peak.max(side.de.max_attn.clamp(0.0, 10.0));
            }
        }
    }

    fn reset(&mut self) {
        for side in &mut self.sides {
            side.clear();
        }
        self.peak = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.knobs.adopt(&old.knobs);
        true
    }

    /// The live frame: the de-esser's largest gain reduction since the last frame (dB), zero in the other modes
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.peak]);
        self.peak = 0.0;
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // (a band's split moves in 32 frames: a slower sweep carries more of the bands' energy into a detector that reacts
    // to it, which is a step of the output's, see `split_moves_with_gains_stay_under_the_gain_ceiling`)
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas()).glide_steps(8);
    let view = StateView::new(state);
    let mode = view.choice("mode", mode_from_key)?.round() as usize;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(DetailDyn::new(knobs, mode, rate)))
}
