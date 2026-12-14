//! Parametric EQ Family (unit N18 of the LADSPA port): one rack unit with five equalisers of the LADSPA sets the legacy
//! program ships, selected by its `mode` field. Ported from the plugins' own C sources (read, not the inventory's
//! summary):
//!
//! - `single`: swh **singlePara** (1203), a single peaking band (`eq_set_params`: Gain, Frequency, Bandwidth in octaves);
//! - `filter`: swh **lsFilter** (1908), the GiGa-style resonant filter (`ls_filt`: a low-, band- or high-pass of the
//!   Filter type, a resonance that adds a band-pass at the cutoff, scaled by `1 - 0.7 r`). It is a low/band/high-pass,
//!   not a shelf: the inventory's "shelf" label was wrong, and the shelf pair of the twist is added on top of it;
//! - `triple`: swh **triplePara** (1204), a low shelf, three peaking bands and a high shelf in one chain (the shelves
//!   with the `ls_set_params` / `hs_set_params` slope law);
//! - `tap`: TAP **Equalizer** (2141), eight peaking bands with fixed bandwidth (1 octave), each band's frequency range
//!   clamped as the original clamps it, a band at 0 dB skipped (the original's gate, which leaves its memory alone);
//! - `tapbw`: TAP **Equalizer/BW** (2151), the same eight bands with a bandwidth per band (0.1 to 5 octaves).
//!
//! Signal path, per sample and per stream (the streams are the two sides when `matrix` is `linked`, the one
//! stream of the Mid or the Side otherwise):
//! - the mode's stages, in the order of the original: `single`: the peak; `filter`: the resonant filter (its
//!   `filt` and its band-pass with the feedback of the original); `triple`: low shelf, bands 1 to 3, high shelf;
//!   `tap`/`tapbw`: bands 1 to 8, in order;
//! - the **partner** (the twist of `single` and `filter`): a tilt and a low and a high shelf, in that order, each
//!   at a turnover pair of the `turnover` field (the pair of a console's shelf switch: low 35/60/110/220 Hz with
//!   high 6.5/10/12.5/16 kHz). Its gains are `lowShelf - tilt/2` and `highShelf + tilt/2`; at 0 dB both shelves are
//!   the identity, so the partner does not change the original's sound at its rest;
//! - the `matrix` field (the M/S twist): `linked` filters each side on its own (the original's stereo, one set of
//!   settings for both sides); `mid` filters the Mid signal `(L+R)/2` and keeps the Side `(L-R)/2`; `side` filters
//!   the Side and keeps the Mid. Decoding is `L = M + S`, `R = M - S`, exact for the untouched component.
//!
//! The arithmetic is the original's, operation by operation: the coefficient formulas of `util/biquad.h` (swh) and
//! `tap_utils.h` (TAP) with their float and double steps (the trig and the powers in double where the C promotes
//! them), the flush of the swh runs (`flush_to_zero`: a value below 2^-111 is 0) and of the TAP runs (a denormal
//! is 0), the order of every sum. The originals are compiled with `-ffast-math`/`-O3` (their CMake files): the A/B
//! of `tests/param_eq_family.rs` states what the difference is.
//!
//! Departures, each stated where it is made:
//! - the frequency ranges are in Hz at 48 kHz as the schemas give them (the originals give them as fractions of the
//!   sample rate: 0.002..0.5 for lsFilter, 0.0001..0.49 for triplePara, 0..0.4 for singlePara); the lsFilter cutoff
//!   tops at 20 kHz, its 0.5 (Nyquist) being a singularity of `sin(omega)` in the original (an infinite alpha);
//! - the defaults are the originals' neutral starts: every band and shelf at 0 dB (unity, not silence), the tilt
//!   at 0; the filter keeps a sensible cutoff (1518 Hz, its original's default) and no resonance. The A/B cases set
//!   the originals' values explicitly, and the tests move a gain to see the response change;
//! - the partner, the M/S matrix and the mode are the unit's own; the originals are not changed in what they do with
//!   their settings, and at the partner's rest and `matrix` `linked` the unit is the original. A partner shelf at
//!   0 dB is set to the exact identity (not to the formulas' rounded one, which a pole near the unit circle turns
//!   into an error of -80 dB);
//! - rounding: the shipped `.so` files are the sources built with `-O3 -ffast-math` (contracted and reassociated sums,
//!   the reciprocal of the rate, `sincosf`). The port mirrors what the disassembly of the shipped builds does: the
//!   biquad sum in its vector order with `a2 y2` fused, the coefficients of the triple and TAP bands with the fused
//!   multiply-adds and the reciprocal, and `powf(10, ·)` for `10^(gain/40)`-style gains (the library has no exp10 in
//!   safe Rust; the residue is -91 to -104 dB on the cases). singlePara keeps its own order, which is bit-exact.
//!
//! Controls glide: every knob goes from where the last piece ended to now across the piece (`Knobs::ramp`), and the
//! coefficients are recomputed every 32 frames while one moves, so no control steps by a block.
//!
//! Latency: none (none of the originals reports any). No meter: the live frame is not used.
//!
//! Copyright: swh-plugins (`ladspa/single_para_1203.c` and `util/biquad.h`, `util/ls_filter.h`, `ladspa-util.h`,
//! `ladspa/triple_para_1204.xml`, `ladspa/ls_filter_1908.xml`) by Steve Harris, GPL. TAP plugins (`tap_eq.c`,
//! `tap_eqbw.c`, `tap_utils.h`) Copyright (C) 2004 Tom Szilagyi, GPL version 2 or later. Ported to Rust;
//! distributed under the program's GPL-2.0-or-later.

use std::f64::consts::{LN_2, PI};

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, mid, no_ports, starts_step};

pub const ID: &str = "parameqfamily";

/// Every parameter of the five modes, in the order of the schema (a mode reads its own; the face shows its own)
const PEAK_GAIN: usize = 0;
const PEAK_FREQ: usize = 1;
const PEAK_BW: usize = 2;
const FILTER_CUTOFF: usize = 3;
const FILTER_RESONANCE: usize = 4;
const TILT: usize = 5;
const LOW_SHELF: usize = 6;
const HIGH_SHELF: usize = 7;
const TR_LOW_GAIN: usize = 8;
const TR_LOW_FREQ: usize = 9;
const TR_LOW_SLOPE: usize = 10;
const TR1_GAIN: usize = 11;
const TR1_FREQ: usize = 12;
const TR1_BW: usize = 13;
const TR2_GAIN: usize = 14;
const TR2_FREQ: usize = 15;
const TR2_BW: usize = 16;
const TR3_GAIN: usize = 17;
const TR3_FREQ: usize = 18;
const TR3_BW: usize = 19;
const TR_HIGH_GAIN: usize = 20;
const TR_HIGH_FREQ: usize = 21;
const TR_HIGH_SLOPE: usize = 22;
/// TAP bands: gain at `TAP_GAIN + k`, frequency at `TAP_FREQ + k`, bandwidth at `TAP_BW + k`, for band `k` in 0..8
const TAP_GAIN: usize = 23;
const TAP_FREQ: usize = 31;
const TAP_BW: usize = 39;
const KNOBS: usize = 47;

const KEYS: [&str; KNOBS] = [
    "peakGain",
    "peakFreq",
    "peakBw",
    "filterCutoff",
    "filterResonance",
    "tilt",
    "lowShelf",
    "highShelf",
    "trLowGain",
    "trLowFreq",
    "trLowSlope",
    "tr1Gain",
    "tr1Freq",
    "tr1Bw",
    "tr2Gain",
    "tr2Freq",
    "tr2Bw",
    "tr3Gain",
    "tr3Freq",
    "tr3Bw",
    "trHighGain",
    "trHighFreq",
    "trHighSlope",
    "t1Gain",
    "t2Gain",
    "t3Gain",
    "t4Gain",
    "t5Gain",
    "t6Gain",
    "t7Gain",
    "t8Gain",
    "t1Freq",
    "t2Freq",
    "t3Freq",
    "t4Freq",
    "t5Freq",
    "t6Freq",
    "t7Freq",
    "t8Freq",
    "t1Bw",
    "t2Bw",
    "t3Bw",
    "t4Bw",
    "t5Bw",
    "t6Bw",
    "t7Bw",
    "t8Bw",
];

const MODE_FIELD: &str = "mode";
const MODE_KEYS: [&str; 5] = ["single", "filter", "triple", "tap", "tapbw"];
const MATRIX_FIELD: &str = "matrix";
const MATRIX_KEYS: [&str; 3] = ["linked", "mid", "side"];
const FILTER_TYPE_FIELD: &str = "filterType";
const FILTER_TYPE_KEYS: [&str; 3] = ["lp", "bp", "hp"];
const TURNOVER_FIELD: &str = "turnover";
const TURNOVER_KEYS: [&str; 4] = ["t1", "t2", "t3", "t4"];
/// The console turnover pairs of the partner: (low shelf Hz, high shelf Hz), by the `turnover` field
const TURNOVERS: [(f32, f32); 4] = [(35.0, 6500.0), (60.0, 10_000.0), (110.0, 12_500.0), (220.0, 16_000.0)];
/// The slope of the partner's shelves (the middle of the originals' 0..1 slope law)
const PARTNER_SLOPE: f32 = 0.5;

/// The TAP bands' frequency ranges, as the originals clamp them (Hz)
const TAP_FREQ_RANGE: [(f64, f64, f64); 8] = [
    (40.0, 280.0, 100.0),
    (100.0, 500.0, 200.0),
    (200.0, 1000.0, 400.0),
    (400.0, 2800.0, 1000.0),
    (1000.0, 5000.0, 3000.0),
    (3000.0, 9000.0, 6000.0),
    (6000.0, 18000.0, 12_000.0),
    (10_000.0, 20_000.0, 15_000.0),
];
/// The triplePara frequency range (0.0001..0.49 of 48 kHz, in Hz)
const TRIPLE_FREQ: (f64, f64) = (4.8, 23_520.0);
/// The TAP gain range (dB) and the TAP bandwidth range (octaves)
const TAP_GAIN_RANGE: (f64, f64) = (-50.0, 20.0);
const TAP_BW_RANGE: (f64, f64) = (0.1, 5.0);
/// The TAP filters' bandwidth when the mode has none (`BWIDTH` of the original)
const TAP_FIXED_BW: f32 = 1.0;

/// The most stages a mode has (the TAP bands)
const STAGES: usize = 8;

/// The frames between two retunings of a gliding setting (the coefficients step once per chunk, not per sample)
const GLIDE: usize = 32;

/// The tilt the partner works at: its range (dB)
const TILT_RANGE: (f64, f64) = (-12.0, 12.0);
const SHELF_RANGE: (f64, f64) = (-20.0, 20.0);

/// The triplePara/singlePara gain range (dB) (the originals')
const GAIN_RANGE: (f64, f64) = (-70.0, 30.0);

/// lsFilter's cutoff range (Hz): 0.002 of 48 kHz at the bottom; the top is 20 kHz (see the header)
const CUTOFF_RANGE: (f64, f64) = (96.0, 20_000.0);

/// What the unit's `matrix` and `mode` are, read at the build
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Single,
    Filter,
    Triple,
    Tap,
    TapBw,
}

impl Mode {
    fn from_key(key: &str) -> Option<Mode> {
        Some(match key {
            "single" => Mode::Single,
            "filter" => Mode::Filter,
            "triple" => Mode::Triple,
            "tap" => Mode::Tap,
            "tapbw" => Mode::TapBw,
            _ => return None,
        })
    }

    /// The partner (tilt and shelves) follows the peak and the filter
    fn has_partner(self) -> bool {
        matches!(self, Mode::Single | Mode::Filter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Matrix {
    Linked,
    Mid,
    Side,
}

impl Matrix {
    fn from_key(key: &str) -> Option<Matrix> {
        Some(match key {
            "linked" => Matrix::Linked,
            "mid" => Matrix::Mid,
            "side" => Matrix::Side,
            _ => return None,
        })
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.parameqfamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    // The strongest mode stacks eight bands of up to +20 dB (160 dB in all, 1e8): a steady state of the random
    // settings of the contract tests stays under that; anything above is a blowup
    tests: TestHints { max_level: 1.0e8, ..TestHints::new() },
};

/// One parameter's schema: its range, default, unit and whether it is logarithmic
struct Spec {
    key: &'static str,
    min: f64,
    max: f64,
    default: f64,
    log: bool,
    unit: &'static str,
}

const fn lin(key: &'static str, min: f64, max: f64, default: f64, unit: &'static str) -> Spec {
    Spec { key, min, max, default, log: false, unit }
}

const fn logf(key: &'static str, range: (f64, f64), default: f64) -> Spec {
    Spec { key, min: range.0, max: range.1, default, log: true, unit: "Hz" }
}

/// The defaults of the unit (see the header): every EQ starts flat, the filter at its cutoff
fn specs() -> Vec<Spec> {
    let mut s = vec![
        // singlePara: Gain (dB), Frequency (Hz), Bandwidth (octaves)
        lin(KEYS[PEAK_GAIN], GAIN_RANGE.0, GAIN_RANGE.1, 0.0, "dB"),
        logf(KEYS[PEAK_FREQ], (1.0, 19_200.0), 1000.0),
        lin(KEYS[PEAK_BW], 0.0, 4.0, 1.0, "oct"),
        // lsFilter: Cutoff (Hz), Resonance
        logf(KEYS[FILTER_CUTOFF], CUTOFF_RANGE, 1517.89),
        lin(KEYS[FILTER_RESONANCE], 0.0, 1.0, 0.0, ""),
        // the partner: tilt, the two shelves (dB)
        lin(KEYS[TILT], TILT_RANGE.0, TILT_RANGE.1, 0.0, "dB"),
        lin(KEYS[LOW_SHELF], SHELF_RANGE.0, SHELF_RANGE.1, 0.0, "dB"),
        lin(KEYS[HIGH_SHELF], SHELF_RANGE.0, SHELF_RANGE.1, 0.0, "dB"),
        // triplePara: the low shelf, bands 1 to 3, the high shelf
        lin(KEYS[TR_LOW_GAIN], GAIN_RANGE.0, GAIN_RANGE.1, 0.0, "dB"),
        logf(KEYS[TR_LOW_FREQ], TRIPLE_FREQ, 100.0),
        lin(KEYS[TR_LOW_SLOPE], 0.0, 1.0, 0.5, ""),
        lin(KEYS[TR1_GAIN], GAIN_RANGE.0, GAIN_RANGE.1, 0.0, "dB"),
        logf(KEYS[TR1_FREQ], TRIPLE_FREQ, 300.0),
        lin(KEYS[TR1_BW], 0.0, 4.0, 1.0, "oct"),
        lin(KEYS[TR2_GAIN], GAIN_RANGE.0, GAIN_RANGE.1, 0.0, "dB"),
        logf(KEYS[TR2_FREQ], TRIPLE_FREQ, 1000.0),
        lin(KEYS[TR2_BW], 0.0, 4.0, 1.0, "oct"),
        lin(KEYS[TR3_GAIN], GAIN_RANGE.0, GAIN_RANGE.1, 0.0, "dB"),
        logf(KEYS[TR3_FREQ], TRIPLE_FREQ, 3000.0),
        lin(KEYS[TR3_BW], 0.0, 4.0, 1.0, "oct"),
        lin(KEYS[TR_HIGH_GAIN], GAIN_RANGE.0, GAIN_RANGE.1, 0.0, "dB"),
        logf(KEYS[TR_HIGH_FREQ], TRIPLE_FREQ, 10_000.0),
        lin(KEYS[TR_HIGH_SLOPE], 0.0, 1.0, 0.5, ""),
    ];
    // TAP, in the order of the keys: the eight gains (all flat), the eight frequencies,
    // the eight bandwidths
    for k in 0..STAGES {
        let gain = 0.0;
        s.push(lin(KEYS[TAP_GAIN + k], TAP_GAIN_RANGE.0, TAP_GAIN_RANGE.1, gain, "dB"));
    }
    for (k, &(lo, hi, def)) in TAP_FREQ_RANGE.iter().enumerate() {
        s.push(Spec { key: KEYS[TAP_FREQ + k], min: lo, max: hi, default: def, log: false, unit: "Hz" });
    }
    for k in 0..STAGES {
        s.push(lin(KEYS[TAP_BW + k], TAP_BW_RANGE.0, TAP_BW_RANGE.1, 1.0, "oct"));
    }
    s
}

fn schemas() -> Vec<NodeSchema> {
    let mut node = NodeSchema::new("plugin:parameqfamily", 2);
    for sp in specs() {
        let mut p = ParamSpec::new(sp.key, sp.min, sp.max, sp.default).unit(sp.unit);
        if sp.log {
            p = p.scale(Scale::Log);
        }
        node = node.param(p);
    }
    vec![
        node.field(FieldSpec::choice(MODE_FIELD, &MODE_KEYS, "single"))
            .field(FieldSpec::choice(MATRIX_FIELD, &MATRIX_KEYS, "linked"))
            .field(FieldSpec::choice(FILTER_TYPE_FIELD, &FILTER_TYPE_KEYS, "lp"))
            .field(FieldSpec::choice(TURNOVER_FIELD, &TURNOVER_KEYS, "t2")),
    ]
}

fn turnover_from_key(key: &str) -> Option<usize> {
    TURNOVER_KEYS.iter().position(|k| *k == key)
}

fn filter_type_from_key(key: &str) -> Option<usize> {
    FILTER_TYPE_KEYS.iter().position(|k| *k == key)
}

// ---------------------------------------------------------------------------------------------------------------------
// The filters: the coefficient formulas of the originals and their runs

/// The coefficients of one biquad (`b0..b2`, `a1`, `a2`: the original's sign convention, `y = b.x + a.y`)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Coef {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coef {
    /// The identity: the output is the input, bit for bit
    const IDENTITY: Coef = Coef { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
}

/// One biquad's memories
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Mem {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

/// swh's `flush_to_zero`: a value whose exponent is under 16 is 0 (`(v.i & 0x7f800000) < 0x08000000`)
#[inline]
fn flush_swh(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// The swh run (`biquad_run`): the sum in the original's order, flushed, the memories moved on
#[inline]
fn run_swh(c: &Coef, m: &mut Mem, x: f32) -> f32 {
    // the shipped build's order: the four products pair up as (b1 x1 + b0 x) + (b2 x2 + a1 y1), and a2 y2 is fused
    // into the sum (`fmadd`)
    let s = (c.b1 * m.x1 + c.b0 * x) + (c.b2 * m.x2 + c.a1 * m.y1);
    let y = flush_swh(c.a2.mul_add(m.y2, s));
    m.x2 = m.x1;
    m.x1 = x;
    m.y2 = m.y1;
    m.y1 = y;
    y
}

/// The TAP run (`biquad_run` of `tap_utils.h`): a denormal (an exponent of zero) is 0
#[inline]
fn run_tap(c: &Coef, m: &mut Mem, x: f32) -> f32 {
    // the shipped order, as the swh run: (b1 x1 + b0 x) + (b2 x2 + a1 y1), then a2 y2 fused
    let s = (c.b1 * m.x1 + c.b0 * x) + (c.b2 * m.x2 + c.a1 * m.y1);
    let mut y = c.a2.mul_add(m.y2, s);
    if (y.to_bits() & 0x7f80_0000) == 0 {
        y = 0.0;
    }
    m.x2 = m.x1;
    m.x1 = x;
    m.y2 = m.y1;
    m.y1 = y;
    y
}

/// The swh band-pass with feedback (`biquad_run_fb`): the input gets the output's feedback first, scaled by 0.98
#[inline]
fn run_fb(c: &Coef, m: &mut Mem, x: f32, fb: f32) -> f32 {
    // x += f->y1 * fb * 0.98;  (the product is a float, the 0.98 a double, the sum stored as a float)
    let x = (f64::from(x) + f64::from(m.y1 * fb) * 0.98) as f32;
    let y = c.b0 * x + c.b1 * m.x1 + c.b2 * m.x2 + c.a1 * m.y1 + c.a2 * m.y2;
    let y = flush_swh(y);
    m.x2 = m.x1;
    m.x1 = x;
    m.y2 = m.y1;
    m.y1 = y;
    y
}

/// `powf(10, gain * 0.025)`: the shelf and peak gain of the originals (`J` and `A`)
fn gain_factor(gain: f32) -> (f32, f32) {
    let g = gain * 0.025_f32;
    ((10.0_f64).powf(f64::from(g)) as f32, 10.0_f32.powf(g))
}

/// The limit of the originals' macro, in float: `LIMIT(v, l, u)`
#[inline]
fn limit_f(v: f32, l: f32, u: f32) -> f32 {
    if v < l {
        l
    } else if v > u {
        u
    } else {
        v
    }
}

/// The limit with double bounds (the originals' `LIMIT(fc, 1.0, fs/2.0)`: the bounds promote the value to double)
#[inline]
fn limit_d(v: f32, l: f64, u: f64) -> f64 {
    let v = f64::from(v);
    if v < l {
        l
    } else if v > u {
        u
    } else {
        v
    }
}

/// `w = 2 * M_PI * LIMIT(fc, 1, fs/2) / fs` (double, stored as a float)
#[inline]
fn omega_of(fc: f32, fs: f32) -> f32 {
    (2.0 * PI * limit_d(fc, 1.0, f64::from(fs / 2.0)) / f64::from(fs)) as f32
}

/// swh `eq_set_params` (and TAP's, the same): the peaking band
fn eq_set(c: &mut Coef, fc: f32, gain: f32, bw: f32, fs: f32) {
    let w = omega_of(fc, fs);
    let cw = w.cos();
    let sw = w.sin();
    let (j, _) = gain_factor(gain);
    let g = sw * (LN_2_2 * limit_f(bw, 0.0001, 4.0) * w / sw).sinh();
    let a0r = 1.0 / (1.0 + (g / j));
    c.b0 = (1.0 + (g * j)) * a0r;
    c.b1 = (-2.0 * cw) * a0r;
    c.b2 = (1.0 - (g * j)) * a0r;
    c.a1 = -c.b1;
    c.a2 = ((g / j) - 1.0) * a0r;
}

// The triplePara's coefficients, as the shipped build computes them (its `runTriplePara` with the set-up functions
// inlined): the frequency's reciprocal, `exp10` (double) for the peak's gain and `exp10f` for the shelves', fused
// multiply-adds at the places the compiler fused them, and the operations' order of the disassembly.

/// `w = 2 pi LIMIT(fc, 1, fs/2) / fs` as the shipped build computes it: the limited frequency times 2 pi, times the
/// reciprocal of the rate, stored as a float
#[inline]
fn omega_triple(fc: f32, fs: f32) -> f32 {
    let lim = if fc < 1.0 { 1.0 } else { f64::min(f64::from(fc), f64::from(fs) / 2.0) };
    ((lim * (2.0 * PI)) * (1.0 / f64::from(fs))) as f32
}

/// The shelves' and the peak's gain at the constant `0.025` (the float product of the originals' `gain * 0.025f`)
#[inline]
fn gain_arg(gain: f32) -> f32 {
    gain * 0.025_f32
}

/// The triple's low shelf (the shipped build's `ls_set_params`)
fn ls_triple(c: &mut Coef, fc: f32, gain: f32, slope: f32, fs: f32) {
    let w = omega_triple(fc, fs);
    let (cw, sw) = (w.cos(), w.sin());
    // A = powf(10, gain * 0.025f), as exp10f
    let a = 10.0_f32.powf(gain_arg(gain));
    let lim = if slope < 1.0e-4 { 1.0e-4 } else { f32::min(slope, 1.0) };
    let q = a.mul_add(a, 1.0) / lim;
    let am1 = a - 1.0;
    // the square (A - 1)^2 in double, fused, added to the quotient in double, then the root
    let inner = f64::from(q) + f64::from(a).mul_add(-f64::from(am1), f64::from(am1));
    let b = inner.sqrt() as f32;
    let apc = a.mul_add(cw, cw);
    let amc = a.mul_add(cw, -cw);
    let bs = sw * b;
    let a0r = 1.0 / (((amc + (a + 1.0)) + bs));
    let s7 = a0r * a;
    c.b0 = s7 * (((a + 1.0) - amc) + bs);
    c.b1 = ((am1 - apc) * a) * (a0r * 2.0);
    c.b2 = s7 * (((a + 1.0) - amc) - bs);
    c.a1 = (a0r * 2.0) * (apc + am1);
    c.a2 = a0r * (((-1.0 - (a + amc)) + bs));
}

/// The triple's high shelf (the shipped build's `hs_set_params`): the root in float
fn hs_triple(c: &mut Coef, fc: f32, gain: f32, slope: f32, fs: f32) {
    let w = omega_triple(fc, fs);
    let (cw, sw) = (w.cos(), w.sin());
    let a = 10.0_f32.powf(gain_arg(gain));
    let lim = if slope < 1.0e-4 { 1.0e-4 } else { f32::min(slope, 1.0) };
    let q = a.mul_add(a, 1.0) / lim;
    let am1 = a - 1.0;
    let sq = a.mul_add(am1, -am1);
    let b = (q - sq).sqrt();
    let apc = a.mul_add(cw, cw);
    let amc = a.mul_add(cw, -cw);
    let bs = sw * b;
    let a0r = 1.0 / (((a + 1.0) - amc) + bs);
    let s7 = a0r * a;
    let m2 = a0r * -2.0;
    c.b0 = s7 * (((amc + (a + 1.0))) + bs);
    c.b1 = (((apc + am1) * a)) * m2;
    c.b2 = s7 * ((amc + (a + 1.0)) - bs);
    c.a1 = m2 * (am1 - apc);
    c.a2 = a0r * (((-1.0 - a) + amc) + bs);
}

/// The triple's peaking bands (the shipped build's `eq_set_params`): `J` as `exp10` in double, the high-side product
/// fused into `b2`
fn eq_triple(c: &mut Coef, fc: f32, gain: f32, bw: f32, fs: f32) {
    let w = omega_triple(fc, fs);
    let (cw, sw) = (w.cos(), w.sin());
    let j = 10.0_f64.powf(f64::from(gain_arg(gain))) as f32;
    let lb = if bw < 1.0e-4 { f32::from_bits(0x3811_5d0e) } else { f32::min(bw, 4.0) * LN_2_2 };
    let g = sinh_f32(lb * w / sw) * sw;
    let a0r = 1.0 / ((g / j) + 1.0);
    let gj = g * j;
    c.b0 = (1.0 + gj) * a0r;
    c.b1 = (-2.0 * cw) * a0r;
    c.b2 = (-gj).mul_add(a0r, a0r);
    c.a1 = -c.b1;
    c.a2 = ((g / j) - 1.0) * a0r;
}

fn sinh_f32(x: f32) -> f32 {
    x.sinh()
}

/// The constant of the originals' `LN_2_2` (`ln(2)/2`, as a float literal)
const LN_2_2: f32 = 0.346_573_59;

/// swh `ls_set_params`: the low shelf, slope limited to 0.0001..1
fn ls_set(c: &mut Coef, fc: f32, gain: f32, slope: f32, fs: f32) {
    let w = omega_of(fc, fs);
    let cw = w.cos();
    let sw = w.sin();
    let (_, a) = gain_factor(gain);
    let inner = ((1.0 + a * a) / limit_f(slope, 0.0001, 1.0)) as f64 - f64::from(a - 1.0) * (f64::from(a) - 1.0);
    let b = inner.sqrt() as f32;
    let apc = cw * (a + 1.0);
    let amc = cw * (a - 1.0);
    let bs = b * sw;
    let a0r = 1.0 / (a + 1.0 + amc + bs);
    c.b0 = a0r * a * (a + 1.0 - amc + bs);
    c.b1 = a0r * 2.0 * a * (a - 1.0 - apc);
    c.b2 = a0r * a * (a + 1.0 - amc - bs);
    c.a1 = a0r * 2.0 * (a - 1.0 + apc);
    c.a2 = a0r * (-a - 1.0 - amc + bs);
}

/// swh `hs_set_params`: the high shelf
fn hs_set(c: &mut Coef, fc: f32, gain: f32, slope: f32, fs: f32) {
    let w = omega_of(fc, fs);
    let cw = w.cos();
    let sw = w.sin();
    let (_, a) = gain_factor(gain);
    let inner = (((1.0 + a * a) / limit_f(slope, 0.0001, 1.0)) - ((a - 1.0) * (a - 1.0))) as f64;
    let b = inner.sqrt() as f32;
    let apc = cw * (a + 1.0);
    let amc = cw * (a - 1.0);
    let bs = b * sw;
    let a0r = 1.0 / (a + 1.0 - amc + bs);
    c.b0 = a0r * a * (a + 1.0 + amc + bs);
    c.b1 = a0r * -2.0 * a * (a - 1.0 + apc);
    c.b2 = a0r * a * (a + 1.0 + amc - bs);
    c.a1 = a0r * -2.0 * (a - 1.0 - apc);
    c.a2 = a0r * (-a - 1.0 + amc + bs);
}

/// The shared `alpha` of the three RBJ-style pass filters (`lp_set_params` and its siblings): double inside, float at
/// the stores. Returns `(omega, cs, alpha)` as the originals keep them (floats)
fn pass_terms(fc: f32, bw: f32, fs: f32) -> (f32, f32, f32) {
    let omega = (2.0 * PI * f64::from(fc) / f64::from(fs)) as f32;
    let sn = f64::from(omega).sin() as f32;
    let cs = f64::from(omega).cos() as f32;
    let alpha = (f64::from(sn) * (LN_2 / 2.0 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh()) as f32;
    (omega, cs, alpha)
}

/// swh `lp_set_params`
fn lp_set(c: &mut Coef, fc: f32, bw: f32, fs: f32) {
    let (_, cs, alpha) = pass_terms(fc, bw, fs);
    let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
    c.b0 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
    c.b1 = (f64::from(a0r) * (1.0 - f64::from(cs))) as f32;
    c.b2 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
    c.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
    c.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
}

/// swh `hp_set_params`
fn hp_set(c: &mut Coef, fc: f32, bw: f32, fs: f32) {
    let (_, cs, alpha) = pass_terms(fc, bw, fs);
    let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
    c.b0 = (f64::from(a0r) * (1.0 + f64::from(cs)) * 0.5) as f32;
    c.b1 = (f64::from(a0r) * -(1.0 + f64::from(cs))) as f32;
    c.b2 = (f64::from(a0r) * (1.0 + f64::from(cs)) * 0.5) as f32;
    c.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
    c.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
}

/// swh `bp_set_params`
fn bp_set(c: &mut Coef, fc: f32, bw: f32, fs: f32) {
    let (_, cs, alpha) = pass_terms(fc, bw, fs);
    let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
    c.b0 = a0r * alpha;
    c.b1 = 0.0;
    c.b2 = a0r * -alpha;
    c.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
    c.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
}

/// The Mid/Side pair of a stereo frame, and back (`M = (L+R)/2`, `S = (L-R)/2`, `L = M+S`, `R = M-S`)
#[inline]
fn to_ms(l: f32, r: f32) -> (f32, f32) {
    (0.5 * (l + r), 0.5 * (l - r))
}

/// The coefficients of the unit's current settings, shared by its streams
#[derive(Clone, Copy, Debug, Default)]
struct Tuning {
    /// the mode's stages: the peak, the filter, the triple's five, the TAP bands
    main: [Coef; STAGES],
    /// which TAP bands run (a band at 0 dB does not, as in the original)
    on: [bool; STAGES],
    /// the filter's band-pass (its resonance)
    bp: Coef,
    /// the filter's output scale (`1 - 0.7 r`) and its resonance (`r`)
    scale: f32,
    resonance: f32,
    /// the partner's shelves
    low: Coef,
    high: Coef,
}

/// One stream's memories: the mode's stages, the band-pass, the partner's shelves
#[derive(Clone, Copy, Debug, Default)]
struct Stream {
    main: [Mem; STAGES],
    bp: Mem,
    low: Mem,
    high: Mem,
}

struct ParamEq {
    knobs: Knobs<KNOBS>,
    mode: Mode,
    matrix: Matrix,
    filter_type: usize,
    turnover: usize,
    rate: u32,
    tuning: Tuning,
    /// the streams: the two sides (linked), or the one stream of the Mid or the Side
    streams: [Stream; 2],
    /// the settings changed since the tuning was computed
    dirty: bool,
}

impl ParamEq {
    fn new(knobs: Knobs<KNOBS>, mode: Mode, matrix: Matrix, filter_type: usize, turnover: usize, rate: u32) -> ParamEq {
        ParamEq {
            knobs,
            mode,
            matrix,
            filter_type,
            turnover,
            rate,
            tuning: Tuning::default(),
            streams: [Stream::default(); 2],
            dirty: true,
        }
    }

    /// The coefficients at the settings of the chunk that starts at frame `f` of a piece of `len` frames: every knob
    /// glides from where the last piece ended to now (the controls ramp, as the other units' do)
    fn retune(&mut self, f: usize, len: usize) {
        let fs = self.rate as f32;
        let k: [f32; KNOBS] = std::array::from_fn(|i| mid(self.knobs.ramp(i)));
        let _ = (f, len);
        let t = &mut self.tuning;
        match self.mode {
            Mode::Single => {
                eq_set(&mut t.main[0], k[PEAK_FREQ], k[PEAK_GAIN], k[PEAK_BW], fs);
            }
            Mode::Filter => {
                // ls_filt_setup: the band-pass at the cutoff (Q 0.7), the type's filter with the resonance as its
                // bandwidth (1 - 0.9 r, in double), the scale 1 - 0.7 r
                let cutoff = k[FILTER_CUTOFF];
                let r = k[FILTER_RESONANCE];
                bp_set(&mut t.bp, cutoff, 0.7, fs);
                let bw = (1.0 - f64::from(r) * 0.9) as f32;
                match self.filter_type {
                    0 => lp_set(&mut t.main[0], cutoff, bw, fs),
                    1 => bp_set(&mut t.main[0], cutoff, bw, fs),
                    _ => hp_set(&mut t.main[0], cutoff, bw, fs),
                }
                t.scale = 1.0 - r * 0.7;
                t.resonance = r;
            }
            Mode::Triple => {
                ls_triple(&mut t.main[0], k[TR_LOW_FREQ], k[TR_LOW_GAIN], k[TR_LOW_SLOPE], fs);
                eq_triple(&mut t.main[1], k[TR1_FREQ], k[TR1_GAIN], k[TR1_BW], fs);
                eq_triple(&mut t.main[2], k[TR2_FREQ], k[TR2_GAIN], k[TR2_BW], fs);
                eq_triple(&mut t.main[3], k[TR3_FREQ], k[TR3_GAIN], k[TR3_BW], fs);
                hs_triple(&mut t.main[4], k[TR_HIGH_FREQ], k[TR_HIGH_GAIN], k[TR_HIGH_SLOPE], fs);
            }
            Mode::Tap | Mode::TapBw => {
                for b in 0..STAGES {
                    let (lo, hi, _) = TAP_FREQ_RANGE[b];
                    let f = limit_f(k[TAP_FREQ + b], lo as f32, hi as f32);
                    let g = limit_f(k[TAP_GAIN + b], TAP_GAIN_RANGE.0 as f32, TAP_GAIN_RANGE.1 as f32);
                    let bw = if self.mode == Mode::TapBw {
                        limit_f(k[TAP_BW + b], TAP_BW_RANGE.0 as f32, TAP_BW_RANGE.1 as f32)
                    } else {
                        TAP_FIXED_BW
                    };
                    t.on[b] = g != 0.0;
                    eq_triple(&mut t.main[b], f, g, bw, fs);
                }
            }
        }
        if self.mode.has_partner() {
            // the tilt turns the two shelves against each other around the turnover pair. A shelf at 0 dB is the
            // identity: it is set to the exact identity, not to the formulas' rounded one (whose numerator and
            // denominator differ in the last bits, and which a pole near the unit circle amplifies to -80 dB)
            let (lf, hf) = TURNOVERS[self.turnover];
            let tilt = k[TILT];
            let low = k[LOW_SHELF] - tilt * 0.5;
            let high = k[HIGH_SHELF] + tilt * 0.5;
            if low == 0.0 {
                t.low = Coef::IDENTITY
            } else {
                ls_set(&mut t.low, lf, low, PARTNER_SLOPE, fs)
            }
            if high == 0.0 { t.high = Coef::IDENTITY } else { hs_set(&mut t.high, hf, high, PARTNER_SLOPE, fs) }
        }
        self.dirty = false;
    }

    /// One sample of one stream through the mode's chain (and the partner's)
    #[inline]
    fn chain(t: &Tuning, mode: Mode, m: &mut Stream, x: f32) -> f32 {
        let mut y = match mode {
            Mode::Single => run_swh(&t.main[0], &mut m.main[0], x),
            Mode::Filter => {
                // ls_filt_run: the filter's output scaled, plus the band-pass fed back by the resonance
                let a = run_swh(&t.main[0], &mut m.main[0], x) * t.scale;
                let b = run_fb(&t.bp, &mut m.bp, x, t.resonance * 0.9) * t.resonance;
                a + b
            }
            Mode::Triple => {
                let mut y = run_swh(&t.main[0], &mut m.main[0], x);
                for b in 1..5 {
                    y = run_swh(&t.main[b], &mut m.main[b], y);
                }
                return y;
            }
            Mode::Tap | Mode::TapBw => {
                let mut y = x;
                for b in 0..STAGES {
                    if t.on[b] {
                        y = run_tap(&t.main[b], &mut m.main[b], y);
                    }
                }
                return y;
            }
        };
        if mode.has_partner() {
            y = run_swh(&t.low, &mut m.low, y);
            y = run_swh(&t.high, &mut m.high, y);
        }
        y
    }
}

impl Effect for ParamEq {
    fn set_param(&mut self, index: usize, value: f32) {
        if index < KNOBS && value.is_finite() && self.knobs.target(index) != value {
            self.knobs.set(index, value);
            self.dirty = true;
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let len = frames.len();
        let gliding = (0..KNOBS).any(|i| self.knobs.moving(i));
        let mode = self.mode;
        let matrix = self.matrix;
        for (c, chunk) in frames.chunks_mut(GLIDE).enumerate() {
            // (once for each glide step, from the middle of the step, and kept for the pieces that go on with it)
            if self.dirty || (gliding && starts_step()) {
                self.retune(c * GLIDE, len);
            }
            let t = &self.tuning;
            let [s0, s1] = &mut self.streams;
            for frame in chunk.iter_mut() {
                let [l, r] = *frame;
                *frame = match matrix {
                    Matrix::Linked => [Self::chain(t, mode, s0, l), Self::chain(t, mode, s1, r)],
                    Matrix::Mid => {
                        let (m, s) = to_ms(l, r);
                        let m = Self::chain(t, mode, s0, m);
                        [m + s, m - s]
                    }
                    Matrix::Side => {
                        let (m, s) = to_ms(l, r);
                        let s = Self::chain(t, mode, s0, s);
                        [m + s, m - s]
                    }
                };
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.streams = [Stream::default(); 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the memories go on where they were; the settings are this unit's, retuned at its first piece
        self.streams = old.streams;
        self.knobs.adopt(&old.knobs);
        self.dirty = true;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice(MODE_FIELD, Mode::from_key)?;
    let matrix = view.choice(MATRIX_FIELD, Matrix::from_key)?;
    let filter_type = view.choice(FILTER_TYPE_FIELD, filter_type_from_key)?;
    let turnover = view.choice(TURNOVER_FIELD, turnover_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(ParamEq::new(knobs, mode, matrix, filter_type, turnover, rate)))
}
