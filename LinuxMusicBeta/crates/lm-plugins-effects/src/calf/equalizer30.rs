//! Calf Equalizer 30 Band: thirty peaking bands on the 1/3-octave grid from 31.25 Hz to 16 kHz, each a band-pass
//! filter of order four, in series, and a gain per band in the left and in the right. Ported from Calf's
//! `equalizer30band_audio_module` (`modules_filter.cpp`, the "EQUALIZER 30 BAND" section; the parameters of
//! `metadata.cpp`, the layout of `calf/metadata.h`), built on the Orfanidis filter bank of `calf/orfanidis_eq.h`
//! (Fedor Uporov, 2018, MIT licence) as Calf compiles it. This unit does not use the generic core of
//! `equalizer.rs`: its filters are a different family (Orfanidis band-passes, not RBJ peaks).
//!
//! Signal path, per sample and per side: the input times In Level; then the thirty band-pass filters in series, band 1
//! first; then the output: times the overall gain of the side (Calf's `gain10` times `gainscale1` for the left, `gain20`
//! times `gainscale2` for the right, through Calf's linear interpolation of dB, `Conversions::fastDb2Lin`) and Out
//! Level. The filter type (a choice: Butterworth, Chebyshev 1, Chebyshev 2, Elliptic) is the same in both sides.
//!
//! The filter bank, as Calf builds it: for each side, type and band, one filter per gain step of 1 dB from -40 to
//! +40 dB, each with its own memory. A band's gain (the coefficient times its scale in dB) picks the filter at
//! `40 + 40 * (gain / 40)` (truncated, as Calf's `getFltIndex`), and the memory of that filter is the one it was last
//! left with: a band that moves back to a step it had keeps the sound of that step's memory. The coefficients are
//! designed when a step is first used (in the block start, never in the sample loop) and then kept.
//!
//! Calf's schedule, kept: the gains are read at the start of each block of 256 frames (the grid of the reference
//! renderer, and of Calf's host), and the filter type changes through Calf's switcher: a crossfade of 10000 samples
//! (a ramp down to zero at the middle, then up) at the first sample after the choice changes, with the previous type
//! running during the first half. Calf's module starts with that switcher running, so the first 10000 samples of a
//! new unit fade in from the default type to the chosen one.
//!
//! Calf's quirks, kept as they are, since the reference has them: the Orfanidis elliptic design takes the complete
//! integral K as the product of the Landen terms accumulated into an int, which is π/2 for every modulus; the
//! overall gain's table is interpolated linearly, and a negative value extrapolates from the table's first entries.
//!
//! The parameters, with Calf's names, units and defaults: `level_in`, `level_out` (linear gains, 1/64 to 64, shown in
//! dB by the face), `gainscale1`, `gainscale2` (dB, 6 to 30), `gain10`, `gain20` (the overall gains of the sides, -1 to 1:
//! the coefficient of their scale, which the face shows as master knobs; Calf's metadata marks them as outputs, and its
//! GUI description puts knobs on them, so they are controls here; at 0 they are 0 dB, as the reference), and the thirty
//! bands of each side, `gain11`...`gain130`
//! and `gain21`...`gain230` (coefficients, -1 to 1: a band's gain is the coefficient times its side's scale); the
//! choices `filters` (keys `butterworth`, `chebyshev_1`, `chebyshev_2`, `elliptic`) and `linked` (keys
//! `individual_stereo`, `linked_l_l_r`, `linked_r_l_r`: the sides take their own gains, or the left's or the right's
//! for both).
//!
//! Calf's Bypass is not ported (the rack bypasses). The live frame is the unit's output parameters in Calf's order (the
//! metadata's, which the face's meters and readouts index): the in and out levels and their clip lights, the overall
//! gains and their scales, the thirty scales of the left and the thirty of the right with the right's overall one, and
//! the two link lights. The levels are linear peaks (falling 20 dB a second); the lights are 0 or 1. Calf's equalizer
//! reports no latency, and neither does this port.
//!
//! Calf's copyright (the source file, `modules_filter.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. The filter bank is Fedor Uporov's (`orfanidis_eq.h`, MIT licence). LGPL-2.1-or-later,
//! ported to Rust; distributed under the program's GPL-2.0-or-later.

use std::f64::consts::PI;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::Vumeter;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-equalizer30band";

/// The bands of the graphic equalizer
const BANDS: usize = 30;
/// The filter types, in Calf's order (`filter_type` less one: butterworth, chebyshev1, chebyshev2, elliptic)
const FILTERS: usize = 4;
/// One filter per step of gain: -40 to +40 dB (Calf's `EqChannel`, 81 filters)
const STEPS: usize = 81;
/// The filters' gain range, dB (Calf's `eqGainRangeDb`); the index of 0 dB is the half of the steps
const GAIN_RANGE: f64 = 40.0;
const ZERO_DB: usize = 40;
/// The order of each band-pass (Calf's `defaultEqBandPassFiltersOrder`): its sections are order / 2
const ORDER: usize = 4;
/// Calf's `dsp::switcher` of 10000 samples
const SWITCH_STEP: f64 = 1.0 / 10_000.0;
/// The block of Calf's host, the schedule of the block start (the reference renderer's)
const GRID: u64 = 256;
/// The knobs, in the order of [`KEYS`]
const N: usize = 6 + 2 * BANDS;
/// The live frame: the output parameters of Calf's metadata, in its order (8 meters and lights, then the overall gain
/// and its scale, 30 scales, the right's overall gain and scale and its 30 scales, and the two link lights)
const FRAME: usize = 8 + 2 + BANDS + 2 + BANDS + 2;

const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const GAINSCALE1: usize = 2;
const GAINSCALE2: usize = 3;
const GAIN10: usize = 4;
const GAIN20: usize = 5;

/// The knob of band `band` (from 0) of `side` (0 left, 1 right): `gain11`...`gain130`, then `gain21`...`gain230`
const fn band_knob(side: usize, band: usize) -> usize {
    6 + side * BANDS + band
}

/// The knobs' keys, in the order of their indices (Calf's parameter names)
const KEYS: [&str; N] = [
    "level_in",
    "level_out",
    "gainscale1",
    "gainscale2",
    "gain10",
    "gain20",
    "gain11",
    "gain12",
    "gain13",
    "gain14",
    "gain15",
    "gain16",
    "gain17",
    "gain18",
    "gain19",
    "gain110",
    "gain111",
    "gain112",
    "gain113",
    "gain114",
    "gain115",
    "gain116",
    "gain117",
    "gain118",
    "gain119",
    "gain120",
    "gain121",
    "gain122",
    "gain123",
    "gain124",
    "gain125",
    "gain126",
    "gain127",
    "gain128",
    "gain129",
    "gain130",
    "gain21",
    "gain22",
    "gain23",
    "gain24",
    "gain25",
    "gain26",
    "gain27",
    "gain28",
    "gain29",
    "gain210",
    "gain211",
    "gain212",
    "gain213",
    "gain214",
    "gain215",
    "gain216",
    "gain217",
    "gain218",
    "gain219",
    "gain220",
    "gain221",
    "gain222",
    "gain223",
    "gain224",
    "gain225",
    "gain226",
    "gain227",
    "gain228",
    "gain229",
    "gain230",
];

/// The filters' keys, in Calf's order (the derived keys of the choice texts)
const FILTER_KEYS: [&str; FILTERS] = ["butterworth", "chebyshev_1", "chebyshev_2", "elliptic"];
/// The link modes' keys, in Calf's order
const LINK_KEYS: [&str; 3] = ["individual_stereo", "linked_l_l_r", "linked_r_l_r"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-equalizer30band.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME * 4 }),
    build,
    // The levels (64 each) and thirty bands of +30 dB at most in each side: a sine at the centre of a band can gain
    // some dozens of dB from the bands it overlaps. The contract suite's sweep stays well under this
    tests: TestHints { max_level: 64.0 * 64.0 * 1e6, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let level = |key: &'static str| ParamSpec::new(key, 0.015_625, 64.0, 1.0).scale(Scale::Log);
    let scale = |key: &'static str| ParamSpec::new(key, 6.0, 30.0, 18.0).unit("dB");
    let coef = |key: &'static str| ParamSpec::new(key, -1.0, 1.0, 0.0);
    let mut schema = NodeSchema::new("plugin:calf-equalizer30band", 1);
    for (i, key) in KEYS.into_iter().enumerate() {
        schema = schema.param(match i {
            LEVEL_IN | LEVEL_OUT => level(key),
            GAINSCALE1 | GAINSCALE2 => scale(key),
            _ => coef(key),
        });
    }
    let schema = schema.field(FieldSpec::choice("filters", &FILTER_KEYS, "butterworth")).field(FieldSpec::choice(
        "linked",
        &LINK_KEYS,
        "individual_stereo",
    ));
    vec![schema]
}

fn index_of(keys: &[&str], key: &str) -> Option<usize> {
    keys.iter().position(|k| *k == key)
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let filters = view.choice("filters", |k| index_of(&FILTER_KEYS, k))?;
    let linked = view.choice("linked", |k| index_of(&LINK_KEYS, k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Equalizer30::new(knobs, rate, filters, linked)))
}

// ---- the mathematics of Calf's orfanidis_eq.h ------------------------------------------------------------------------

/// `std::complex<double>`, with the operations the Orfanidis design uses
#[derive(Clone, Copy, Debug, PartialEq)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    const fn new(re: f64, im: f64) -> C {
        C { re, im }
    }

    const fn real(re: f64) -> C {
        C { re, im: 0.0 }
    }

    fn scale(self, k: f64) -> C {
        C::new(self.re * k, self.im * k)
    }

    fn div_real(self, k: f64) -> C {
        C::new(self.re / k, self.im / k)
    }

    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// The principal square root, as libstdc++ takes it (no cancellation for a negative real part)
    fn sqrt(self) -> C {
        if self.re == 0.0 && self.im == 0.0 {
            return C::new(0.0, self.im);
        }
        let m = self.abs();
        let w = (0.5 * (self.re.abs() + m)).sqrt();
        if self.re >= 0.0 {
            C::new(w, self.im / (2.0 * w))
        } else {
            C::new(self.im.abs() / (2.0 * w), 1f64.copysign(self.im) * w)
        }
    }

    fn ln(self) -> C {
        C::new(self.abs().ln(), self.im.atan2(self.re))
    }

    fn cos(self) -> C {
        C::new(self.re.cos() * self.im.cosh(), -self.re.sin() * self.im.sinh())
    }
}

impl std::ops::Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
}

impl std::ops::Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
}

impl std::ops::Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}

impl std::ops::Div for C {
    type Output = C;
    /// Smith's division (the scaled form the compilers' complex division uses)
    fn div(self, o: C) -> C {
        let (a, b, c, d) = (self.re, self.im, o.re, o.im);
        if c.abs() < d.abs() {
            let ratio = c / d;
            let denom = c * ratio + d;
            C::new((a * ratio + b) / denom, (b * ratio - a) / denom)
        } else {
            let ratio = d / c;
            let denom = d * ratio + c;
            C::new((b * ratio + a) / denom, (b - a * ratio) / denom)
        }
    }
}

/// Calf's `Conversions::db2Lin`
fn db2lin(x: f64) -> f64 {
    10f64.powf(x / 20.0)
}

/// `Conversions::fastDb2Lin` of Calf's `Conversions(40)`: the table of -40 to +40 dB (81 steps), interpolated between
/// the two steps around `x` (its integer part, truncated, and the fraction, which is negative for a negative `x`); a
/// step out of the table is 0 dB
fn fast_db2lin(table: &[f64; STEPS], x: f64) -> f64 {
    let int_part = x.trunc();
    let frac = x - int_part;
    let at = |v: f64| -> f64 {
        let i = if v >= -GAIN_RANGE && v < GAIN_RANGE - 1.0 { ZERO_DB as f64 + v } else { ZERO_DB as f64 };
        table[i as usize]
    };
    at(int_part) * (1.0 - frac) + at(int_part + 1.0) * frac
}

/// Calf's `FrequencyGrid::set30Bands` (the default centre, 1000 Hz): the centre, and the width (max less min) of each band
fn band_grid() -> ([f64; BANDS], [f64; BANDS]) {
    let mut centre = [0.0; BANDS];
    let mut width = [0.0; BANDS];
    let mut lowest = 1000.0;
    while lowest > 20.0 {
        lowest /= 2f64.powf(1.0 / 3.0);
    }
    if lowest < 20.0 {
        lowest *= 2f64.powf(1.0 / 3.0);
    }
    let mut f0 = lowest;
    for b in 0..BANDS {
        let min = f0 / 2f64.powf(1.0 / 6.0);
        let max = f0 * 2f64.powf(1.0 / 6.0);
        centre[b] = f0;
        width[b] = max - min;
        f0 *= 2f64.powf(1.0 / 3.0);
    }
    (centre, width)
}

/// Calf's `Conversions::hz2Rad`
fn hz2rad(x: f64, fs: f64) -> f64 {
    2.0 * PI * x / fs
}

/// A second-order section of a band-pass, as Calf's `FOSection` holds it (`a[0]` is unused: it is 1)
#[derive(Clone, Copy, Debug, Default)]
struct Sec {
    b: [f64; 5],
    a: [f64; 5],
}

/// One filter: its sections (three at most; one for the 0 dB allpass), designed once
#[derive(Clone, Copy, Debug, Default)]
struct Coef {
    ready: bool,
    n: usize,
    s: [Sec; 3],
}

/// The memory of one filter: the last four inputs and outputs of each of its sections (Calf's `numBuf` and `denumBuf`)
#[derive(Clone, Copy, Debug, Default)]
struct Mem {
    nb: [[f64; 4]; 3],
    db: [[f64; 4]; 3],
}

/// Calf's `FOSection::df1FOProcess`
#[inline]
fn fo(s: &Sec, nb: &mut [f64; 4], db: &mut [f64; 4], x: f64) -> f64 {
    let (b, a) = (&s.b, &s.a);
    let mut out = 0.0;
    out += b[0] * x;
    out += b[1].mul_add(nb[0], -(db[0] * a[1]));
    out += b[2].mul_add(nb[1], -(db[1] * a[2]));
    out += b[3].mul_add(nb[2], -(db[2] * a[3]));
    out += b[4].mul_add(nb[3], -(db[3] * a[4]));
    nb[3] = nb[2];
    nb[2] = nb[1];
    nb[1] = nb[0];
    nb[0] = x;
    db[3] = db[2];
    db[2] = db[1];
    db[1] = db[0];
    db[0] = out;
    out
}

fn allpass() -> Coef {
    let mut c = Coef { ready: true, n: 1, s: [Sec::default(); 3] };
    c.s[0].b[0] = 1.0;
    c.s[0].a[0] = 1.0;
    c
}

/// Calf's `ButterworthBPFilter` (the sections of the analog prototype, as the bilinear form of Calf writes them)
fn butterworth(w0: f64, wb: f64, g_db: f64, gb_db: f64) -> Coef {
    let n = ORDER as f64;
    let l = ORDER / 2;
    let g0 = db2lin(0.0);
    let g_lin = db2lin(g_db);
    let gb = db2lin(gb_db);
    let e = ((g_lin * g_lin - gb * gb) / (gb * gb - g0 * g0)).sqrt();
    let g = g_lin.powf(1.0 / n);
    let g0 = g0.powf(1.0 / n);
    let beta = e.powf(-1.0 / n) * (wb / 2.0).tan();
    let c0 = w0.cos();
    let mut c = Coef { ready: true, n: l, s: [Sec::default(); 3] };
    for i in 1..=l {
        let ui = (2.0 * i as f64 - 1.0) / n;
        let si = (PI * ui / 2.0).sin();
        let di = beta * beta + 2.0 * si * beta + 1.0;
        let b = [
            (g * g * beta * beta + 2.0 * g * g0 * si * beta + g0 * g0) / di,
            -4.0 * c0 * (g0 * g0 + g * g0 * si * beta) / di,
            2.0 * (g0 * g0 * (1.0 + 2.0 * c0 * c0) - g * g * beta * beta) / di,
            -4.0 * c0 * (g0 * g0 - g * g0 * si * beta) / di,
            (g * g * beta * beta - 2.0 * g * g0 * si * beta + g0 * g0) / di,
        ];
        let a = [
            1.0,
            -4.0 * c0 * (1.0 + si * beta) / di,
            2.0 * (1.0 + 2.0 * c0 * c0 - beta * beta) / di,
            -4.0 * c0 * (1.0 - si * beta) / di,
            (beta * beta - 2.0 * si * beta + 1.0) / di,
        ];
        c.s[i - 1] = Sec { b, a };
    }
    c
}

/// Calf's `ChebyshevType1BPFilter`
fn chebyshev1(w0: f64, wb: f64, g_db: f64, gb_db: f64) -> Coef {
    let n = ORDER as f64;
    let l = ORDER / 2;
    let g0 = db2lin(0.0);
    let g_lin = db2lin(g_db);
    let gb = db2lin(gb_db);
    let e = ((g_lin * g_lin - gb * gb) / (gb * gb - g0 * g0)).sqrt();
    let g0 = g0.powf(1.0 / n);
    let alfa = (1.0 / e + (1.0 + e.powf(-2.0)).powf(0.5)).powf(1.0 / n);
    let beta = (g_lin / e + gb * (1.0 + e.powf(-2.0)).powf(0.5)).powf(1.0 / n);
    let a = 0.5 * (alfa - 1.0 / alfa);
    let b = 0.5 * (beta - g0 * g0 * (1.0 / beta));
    let tb = (wb / 2.0).tan();
    let c0 = w0.cos();
    let mut c = Coef { ready: true, n: l, s: [Sec::default(); 3] };
    for i in 1..=l {
        let ui = (2.0 * i as f64 - 1.0) / n;
        let ci = (PI * ui / 2.0).cos();
        let si = (PI * ui / 2.0).sin();
        let di = (a * a + ci * ci) * tb * tb + 2.0 * a * si * tb + 1.0;
        let bb = [
            ((b * b + g0 * g0 * ci * ci) * tb * tb + 2.0 * g0 * b * si * tb + g0 * g0) / di,
            -4.0 * c0 * (g0 * g0 + g0 * b * si * tb) / di,
            2.0 * (g0 * g0 * (1.0 + 2.0 * c0 * c0) - (b * b + g0 * g0 * ci * ci) * tb * tb) / di,
            -4.0 * c0 * (g0 * g0 - g0 * b * si * tb) / di,
            ((b * b + g0 * g0 * ci * ci) * tb * tb - 2.0 * g0 * b * si * tb + g0 * g0) / di,
        ];
        let aa = [
            1.0,
            -4.0 * c0 * (1.0 + a * si * tb) / di,
            2.0 * (1.0 + 2.0 * c0 * c0 - (a * a + ci * ci) * tb * tb) / di,
            -4.0 * c0 * (1.0 - a * si * tb) / di,
            ((a * a + ci * ci) * tb * tb - 2.0 * a * si * tb + 1.0) / di,
        ];
        c.s[i - 1] = Sec { b: bb, a: aa };
    }
    c
}

/// Calf's `ChebyshevType2BPFilter`
fn chebyshev2(w0: f64, wb: f64, g_db: f64, gb_db: f64) -> Coef {
    let n = ORDER as f64;
    let l = ORDER / 2;
    let g0 = db2lin(0.0);
    let g_lin = db2lin(g_db);
    let gb = db2lin(gb_db);
    let e = ((g_lin * g_lin - gb * gb) / (gb * gb - g0 * g0)).sqrt();
    let g = g_lin.powf(1.0 / n);
    let eu = (e + (1.0 + e * e).sqrt()).powf(1.0 / n);
    let ew = (g0 * e + gb * (1.0 + e * e).sqrt()).powf(1.0 / n);
    let a = (eu - 1.0 / eu) / 2.0;
    let b = (ew - g * g / ew) / 2.0;
    let tb = (wb / 2.0).tan();
    let c0 = w0.cos();
    let mut c = Coef { ready: true, n: l, s: [Sec::default(); 3] };
    for i in 1..=l {
        let ui = (2.0 * i as f64 - 1.0) / n;
        let ci = (PI * ui / 2.0).cos();
        let si = (PI * ui / 2.0).sin();
        let di = tb * tb + 2.0 * a * si * tb + a * a + ci * ci;
        let bb = [
            (g * g * tb * tb + 2.0 * g * b * si * tb + b * b + g * g * ci * ci) / di,
            -4.0 * c0 * (b * b + g * g * ci * ci + g * b * si * tb) / di,
            2.0 * ((b * b + g * g * ci * ci) * (1.0 + 2.0 * c0 * c0) - g * g * tb * tb) / di,
            -4.0 * c0 * (b * b + g * g * ci * ci - g * b * si * tb) / di,
            (g * g * tb * tb - 2.0 * g * b * si * tb + b * b + g * g * ci * ci) / di,
        ];
        let aa = [
            1.0,
            -4.0 * c0 * (a * a + ci * ci + a * si * tb) / di,
            2.0 * ((a * a + ci * ci) * (1.0 + 2.0 * c0 * c0) - tb * tb) / di,
            -4.0 * c0 * (a * a + ci * ci - a * si * tb) / di,
            (tb * tb - 2.0 * a * si * tb + a * a + ci * ci) / di,
        ];
        c.s[i - 1] = Sec { b: bb, a: aa };
    }
    c
}

/// Calf's `Landen` transformations of an elliptic modulus: the terms (at most `LANDEN` of them; Calf's loop ends
/// long before that for any modulus in (0, 1))
const LANDEN: usize = 64;
const TOL: f64 = 2.2e-16;

struct Landen {
    v: [f64; LANDEN],
    n: usize,
}

fn landen(mut k: f64) -> Landen {
    let mut out = Landen { v: [0.0; LANDEN], n: 0 };
    if k == 0.0 || k == 1.0 {
        out.v[0] = k;
        out.n = 1;
    }
    while k > TOL && out.n < LANDEN {
        let t = k / (1.0 + (1.0 - k * k).sqrt());
        k = t * t;
        out.v[out.n] = k;
        out.n += 1;
    }
    out
}

/// Calf's `ellipk`: the complete integrals K and K' of the modulus `k`. Calf's K is accumulated into an `int` (its
/// product starts from `1` in a `std::accumulate` over `int`), so the truncated product is kept as it is
fn ellipk(k: f64) -> (f64, f64) {
    let kmin: f64 = 1e-6;
    let kmax = (1.0 - kmin * kmin).sqrt();
    let big_k = if k == 1.0 {
        f64::INFINITY
    } else if k > kmax {
        let kp = (1.0 - k * k).sqrt();
        let l = -(kp / 4.0).ln();
        l + (l - 1.0) * kp * kp / 4.0
    } else {
        let v = landen(k);
        let mut acc: i64 = 1;
        for x in &v.v[..v.n] {
            acc = (acc as f64 * (x + 1.0)) as i64;
        }
        acc as f64 * PI / 2.0
    };
    let kprime = if k == 0.0 {
        f64::INFINITY
    } else if k < kmin {
        let l = -(k / 4.0).ln();
        l + (l - 1.0) * k * k / 4.0
    } else {
        let kp = (1.0 - k * k).sqrt();
        let v = landen(kp);
        let mut acc = 1.0;
        for x in &v.v[..v.n] {
            acc *= x + 1.0;
        }
        acc * PI / 2.0
    };
    (big_k, kprime)
}

/// Calf's `ellipdeg2`: the degree equation by the nome
fn ellipdeg2(n: f64, k: f64) -> f64 {
    let (big_k, kprime) = ellipk(k);
    let q = (-PI * kprime / big_k).exp();
    let q1 = q.powf(n);
    let (mut s1, mut s2) = (0.0, 0.0);
    for i in 1..=7usize {
        s1 += q1.powf((i * (i + 1)) as f64);
        s2 += q1.powf((i * i) as f64);
    }
    let r = (1.0 + s1) / (1.0 + 2.0 * s2);
    4.0 * q1.sqrt() * (r * r)
}

/// `remainder(x, y)` of C (the IEEE remainder: the quotient rounded to the nearest, ties not told apart here)
fn remainder(x: f64, y: f64) -> f64 {
    let r = x % y;
    let ay = y.abs();
    if r > ay / 2.0 {
        r - ay
    } else if r < -ay / 2.0 {
        r + ay
    } else {
        r
    }
}

/// Calf's `srem`
fn srem(x: f64, y: f64) -> f64 {
    let z = remainder(x, y);
    z - y * 1f64.copysign(z) * (if z.abs() > y / 2.0 { 1.0 } else { 0.0 })
}

/// Calf's `sne`: the sn of the normalised arguments `u`, for the two terms of the degree equation
fn sne(u: [f64; 2], k: f64) -> [f64; 2] {
    let v = landen(k);
    let mut w = [(u[0] * PI / 2.0).sin(), (u[1] * PI / 2.0).sin()];
    for i in (0..v.n).rev() {
        for x in &mut w {
            *x = ((1.0 + v.v[i]) * *x) / (1.0 + v.v[i] * *x * *x);
        }
    }
    w
}

/// Calf's `ellipdeg`: the modulus of the degree equation of order 4
fn ellipdeg(k1: f64) -> f64 {
    let n = ORDER as f64;
    let ui = [(2.0 * 1.0 - 1.0) / n, (2.0 * 2.0 - 1.0) / n];
    if k1 < 1e-6 {
        ellipdeg2(1.0 / n, k1)
    } else {
        let kc = (1.0 - k1 * k1).sqrt();
        let w = sne(ui, kc);
        let prod = 1.0 * w[0] * w[1];
        let kp = kc.powf(n) * prod.powf(4.0);
        (1.0 - kp * kp).sqrt()
    }
}

/// Calf's `cde`: the cd of the normalised complex argument `u`
fn cde(u: C, k: f64) -> C {
    let v = landen(k);
    let mut w = (u.scale(PI).div_real(2.0)).cos();
    for i in (0..v.n).rev() {
        let num = w.scale(1.0 + v.v[i]);
        let den = C::real(1.0) + (w * w).scale(v.v[i]);
        w = num / den;
    }
    w
}

/// Calf's `arccos`: -j log(z + sqrt(z² - 1))
fn arccos(z: C) -> C {
    let t = (z * z - C::real(1.0)).sqrt();
    let l = (z + t).ln();
    // -j times l
    C::new(l.im, -l.re)
}

/// Calf's `acde`: the inverse of cd
fn acde(mut w: C, k: f64) -> C {
    let v = landen(k);
    for i in 0..v.n {
        let v1 = if i == 0 { k } else { v.v[i - 1] };
        let s = (C::real(1.0) - (w * w).scale(v1).scale(v1)).sqrt();
        w = (w / (C::real(1.0) + s)).scale(2.0).div_real(1.0 + v.v[i]);
    }
    let u = arccos(w).scale(2.0 / PI);
    let (big_k, kprime) = ellipk(k);
    C::new(srem(u.re, 4.0), srem(u.im, 2.0 * (kprime / big_k)))
}

/// Calf's `asne`: the inverse of sn
fn asne(w: C, k: f64) -> C {
    C::real(1.0) - acde(w, k)
}

/// Calf's `EllipticTypeBPFilter`: the analog prototype's sections by the elliptic design, the bilinear transform of
/// Calf's `blt` for three sections (the gain, and two second-order sections). The layout of Calf's constructor for an
/// order of four: its first analog section is the gain, and the two others come from the zeros and poles.
fn elliptic(w0: f64, wb: f64, g_db: f64, gb_db: f64) -> Coef {
    let gs_db = g_db - gb_db;
    let n = ORDER as f64;
    let l = ORDER / 2;
    let g0 = db2lin(0.0);
    let g_lin = db2lin(g_db);
    let gb = db2lin(gb_db);
    let gs = db2lin(gs_db);
    let wbt = (wb / 2.0).tan();
    let e = ((g_lin * g_lin - gb * gb) / (gb * gb - g0 * g0)).sqrt();
    let es = ((g_lin * g_lin - gs * gs) / (gs * gs - g0 * g0)).sqrt();
    let k1 = e / es;
    let k = ellipdeg(k1);
    let jc = C::new(0.0, 1.0);
    let ju0 = asne(jc.scale(g_lin).div_real(e).div_real(g0), k1).div_real(n);
    let jv0 = asne(jc.div_real(e), k1).div_real(n);

    // the analog sections (b0, b1, b2, a0, a1, a2), in Calf's order
    let mut sa = [[0.0f64; 6]; 3];
    sa[0] = [gb, 0.0, 0.0, 1.0, 0.0, 0.0];
    for i in 1..=l {
        let ui = (2.0 * i as f64 - 1.0) / n;
        let zeros = jc * cde(C::real(ui) - ju0, k);
        let poles = jc * cde(C::real(ui) - jv0, k);
        let iz = C::real(1.0) / zeros;
        let ip = C::real(1.0) / poles;
        sa[i] =
            [wbt * wbt, -2.0 * wbt * iz.re, iz.abs() * iz.abs(), wbt * wbt, -2.0 * wbt * ip.re, ip.abs() * ip.abs()];
    }

    // Calf's blt: the bilinear transform of the sections with the centre frequency w0
    let c0 = w0.cos();
    let mut bb = [[0.0f64; 5]; 3];
    let mut aa = [[0.0f64; 5]; 3];
    let mut bhat = [[0.0f64; 3]; 3];
    let mut ahat = [[0.0f64; 3]; 3];
    for j in 0..3 {
        let [b0, b1, b2, a0, a1, a2] = sa[j];
        if b1 == 0.0 && a1 == 0.0 && b2 == 0.0 && a2 == 0.0 {
            // a gain section
            bhat[j][0] = b0 / a0;
            ahat[j][0] = 1.0;
            bb[j][0] = bhat[j][0];
            aa[j][0] = 1.0;
        } else if b2 != 0.0 || a2 != 0.0 {
            // a second-order section
            let d = a0 + a1 + a2;
            bhat[j][0] = (b0 + b1 + b2) / d;
            bhat[j][1] = 2.0 * (b0 - b2) / d;
            bhat[j][2] = (b0 - b1 + b2) / d;
            ahat[j][0] = 1.0;
            ahat[j][1] = 2.0 * (a0 - a2) / d;
            ahat[j][2] = (a0 - a1 + a2) / d;
            bb[j][0] = bhat[j][0];
            bb[j][1] = c0 * (bhat[j][1] - 2.0 * bhat[j][0]);
            bb[j][2] = (bhat[j][0] - bhat[j][1] + bhat[j][2]) * c0 * c0 - bhat[j][1];
            bb[j][3] = c0 * (bhat[j][1] - 2.0 * bhat[j][2]);
            bb[j][4] = bhat[j][2];
            aa[j][0] = 1.0;
            aa[j][1] = c0 * (ahat[j][1] - 2.0);
            aa[j][2] = (1.0 - ahat[j][1] + ahat[j][2]) * c0 * c0 - ahat[j][1];
            aa[j][3] = c0 * (ahat[j][1] - 2.0 * ahat[j][2]);
            aa[j][4] = ahat[j][2];
        }
    }
    let mut c = Coef { ready: true, n: 3, s: [Sec::default(); 3] };
    for i in 0..3 {
        c.s[i] = Sec { b: bb[i], a: aa[i] };
    }
    c
}

/// The filter of type `t` for a gain of `g` dB (Calf's constructor and its `computeBWGainDb`: the prototype's gain is
/// the band's gain, and the gain of its bandwidth is the one Calf's table gives for it)
fn design(t: usize, w0: f64, wb: f64, g: f64) -> Coef {
    if g == 0.0 {
        return allpass();
    }
    match t {
        0 => {
            let gb = if g < -3.0 {
                g + 3.0
            } else if g < 3.0 {
                g / 2f64.sqrt()
            } else {
                g - 3.0
            };
            butterworth(w0, wb, g, gb)
        }
        1 => chebyshev1(w0, wb, g, if g < 0.0 { g + 0.1 } else { g - 0.1 }),
        2 => chebyshev2(w0, wb, g, if g < 0.0 { -1.0 } else { 1.0 }),
        _ => elliptic(w0, wb, g, if g < 0.0 { g + 0.05 } else { g - 0.05 }),
    }
}

// ---- the unit --------------------------------------------------------------------------------------------------------

/// Calf's `dsp::switcher` of the filter type: the type the sound comes from (`prev`), the one it goes to (`cur`), and
/// the crossfade's position (`acc`, from 0 to 1 over the ramp down and up)
#[derive(Clone, Copy, Debug)]
struct Switch {
    prev: usize,
    cur: usize,
    active: bool,
    acc: f64,
}

impl Switch {
    /// Calf's module constructor: `set_previous(butterworth)` and `set(butterworth)`, so the switch is running
    fn new() -> Switch {
        Switch { prev: 1, cur: 1, active: true, acc: 0.0 }
    }

    fn set(&mut self, t: usize) {
        self.cur = t;
        self.active = true;
    }

    /// Calf's `get_ramp`
    fn ramp(&mut self) -> f64 {
        if !self.active {
            1.0
        } else if self.acc < 0.5 {
            self.acc += SWITCH_STEP;
            1.0 - 2.0 * self.acc
        } else if self.acc <= 1.0 {
            self.prev = self.cur;
            self.acc += SWITCH_STEP;
            (self.acc - 0.5) * 2.0
        } else {
            self.acc = 0.0;
            self.active = false;
            1.0
        }
    }
}

/// The equalizer, with the knobs of [`KEYS`] and the two choices it was built with
#[derive(Debug)]
pub struct Equalizer30 {
    knobs: Knobs<N>,
    /// The knobs as the current block sees them: Calf's block-start values
    snap: [f32; N],
    rate: u32,
    fs: f64,
    /// The filter type (0 to 3) and the link mode (0 to 2), the choices
    filters: usize,
    linked: usize,
    /// Each band's centre and bandwidth, in radians (`hz2Rad`)
    w0: [f64; BANDS],
    wb: [f64; BANDS],
    /// `Conversions(40)`: the table of -40 to +40 dB
    table: [f64; STEPS],
    /// The designed filters, by type, band and step
    coefs: Vec<Coef>,
    /// The memories, by side, type, band and step
    mem: Vec<Mem>,
    /// The step each side's band sits on, by side, type and band (0 dB at first)
    cur: Vec<usize>,
    /// Calf's `flt_type` and `flt_type_old` (1 to 4, and 0 for none)
    flt_type: usize,
    flt_type_old: usize,
    sw: Switch,
    /// The overall gain of each side, linear (Calf's `fastDb2Lin` of its gain scale)
    out_gain: [f64; 2],
    /// The live frame's output parameters, except the meters (set at the block start)
    disp: [f32; FRAME],
    /// The frames processed since the start: the grid of the schedule
    pos: u64,
    /// In L, in R, out L, out R
    meters: [Vumeter; 4],
}

fn coef_index(t: usize, band: usize, step: usize) -> usize {
    (t * BANDS + band) * STEPS + step
}

fn mem_index(side: usize, t: usize, band: usize, step: usize) -> usize {
    ((side * FILTERS + t) * BANDS + band) * STEPS + step
}

fn cur_index(side: usize, t: usize, band: usize) -> usize {
    (side * FILTERS + t) * BANDS + band
}

impl Equalizer30 {
    /// A new unit at `rate`, its filters at 0 dB (Calf's constructor), its settings as its first block sees them
    pub fn new(knobs: Knobs<N>, rate: u32, filters: usize, linked: usize) -> Self {
        let fs = f64::from(rate);
        let (centre, width) = band_grid();
        let mut table = [0.0; STEPS];
        for (i, t) in table.iter_mut().enumerate() {
            *t = db2lin(i as f64 - GAIN_RANGE);
        }
        let mut coefs = vec![Coef::default(); FILTERS * BANDS * STEPS];
        for t in 0..FILTERS {
            for band in 0..BANDS {
                coefs[coef_index(t, band, ZERO_DB)] = allpass();
            }
        }
        let mut e = Self {
            knobs,
            snap: [0.0; N],
            rate,
            fs,
            filters,
            linked,
            w0: centre.map(|f| hz2rad(f, fs)),
            wb: width.map(|f| hz2rad(f, fs)),
            table,
            coefs,
            mem: vec![Mem::default(); 2 * FILTERS * BANDS * STEPS],
            cur: vec![ZERO_DB; 2 * FILTERS * BANDS],
            flt_type: 1,
            flt_type_old: 0,
            sw: Switch::new(),
            out_gain: [1.0; 2],
            disp: [0.0; FRAME],
            pos: 0,
            meters: [Vumeter::new(1.0, fs); 4],
        };
        e.snapshot();
        e.params_changed();
        e
    }

    fn snapshot(&mut self) {
        for (i, s) in self.snap.iter_mut().enumerate() {
            *s = self.knobs.get(i);
        }
    }

    /// Designs the filter of a step if it is not yet
    fn ensure(&mut self, t: usize, band: usize, step: usize) {
        let at = coef_index(t, band, step);
        if !self.coefs[at].ready {
            let g = step as f64 - GAIN_RANGE;
            self.coefs[at] = design(t, self.w0[band], self.wb[band], g);
        }
    }

    /// Calf's `changeBandGainDb`: the band's gain in dB moves its side's filter to the step of the filter's gain
    /// (a gain out of -40 to +40 is not taken, as Calf's `setGainDb` does not take it)
    fn set_gain(&mut self, side: usize, band: usize, db: f32) {
        let db = f64::from(db);
        if !(db > -GAIN_RANGE && db < GAIN_RANGE) {
            return;
        }
        // Calf's getFltIndex, `40 + 40 * (gain / 40)`, as the reference is compiled (clang on arm64 fuses the
        // multiply and the add into one rounding: a gain on a step's edge takes the step below)
        let step = (ZERO_DB as f64).mul_add(db / GAIN_RANGE, ZERO_DB as f64) as usize;
        let t = self.filters;
        self.cur[cur_index(side, t, band)] = step;
        self.ensure(t, band, step);
    }

    /// Calf's `params_changed`: the gains of each side, the overall gains and the filter type, as the block starts
    fn params_changed(&mut self) {
        let s = self.snap;
        let linked = self.linked;
        // each band's gain in dB as the face shows it: the coefficient times the side's scale
        let mut gs = [[0.0f32; BANDS]; 2];
        for b in 0..BANDS {
            gs[0][b] = s[band_knob(0, b)] * s[GAINSCALE1];
            gs[1][b] = s[band_knob(1, b)] * s[GAINSCALE2];
        }
        // the side whose settings a side takes: its own, or the left's (1) or the right's (2) for both
        let source = |side: usize| match linked {
            0 => side,
            1 => 0,
            _ => 1,
        };
        let mut over = [0.0f32; 2];
        for (side, o) in over.iter_mut().enumerate() {
            *o = if source(side) == 0 { s[GAIN10] * s[GAINSCALE1] } else { s[GAIN20] * s[GAINSCALE2] };
        }
        for side in 0..2 {
            let src = source(side);
            for b in 0..BANDS {
                self.set_gain(side, b, gs[src][b]);
            }
            self.out_gain[side] = fast_db2lin(&self.table, f64::from(over[side]));
        }
        self.flt_type = self.filters + 1;

        let leds = match linked {
            0 => [0.5, 0.5],
            1 => [1.0, 0.0],
            _ => [0.0, 1.0],
        };
        self.disp[8] = s[GAIN10];
        self.disp[9] = over[0];
        self.disp[10..10 + BANDS].copy_from_slice(&gs[0]);
        self.disp[40] = s[GAIN20];
        self.disp[41] = over[1];
        self.disp[42..42 + BANDS].copy_from_slice(&gs[1]);
        self.disp[72] = leds[0];
        self.disp[73] = leds[1];
    }

    /// One band of one side: its filter at its step, with that step's memory
    #[inline]
    fn band(&mut self, side: usize, t: usize, band: usize, x: f64) -> f64 {
        let step = self.cur[cur_index(side, t, band)];
        let coef = &self.coefs[coef_index(t, band, step)];
        let mem = &mut self.mem[mem_index(side, t, band, step)];
        let mut y = x;
        for s in 0..coef.n {
            y = fo(&coef.s[s], &mut mem.nb[s], &mut mem.db[s], y);
        }
        y
    }

    /// Calf's `process`, one frame
    #[inline]
    fn sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        let level_in = self.snap[LEVEL_IN];
        let level_out = f64::from(self.snap[LEVEL_OUT]);
        let in_l = f64::from(input[0] * level_in);
        let in_r = f64::from(input[1] * level_in);
        // the filter of the switch's previous type runs (Calf reads it before the ramp moves it)
        let t = self.sw.prev - 1;
        let mut l = in_l;
        let mut r = in_r;
        for band in 0..BANDS {
            l = self.band(0, t, band, l);
            r = self.band(1, t, band, r);
        }
        if self.flt_type_old != self.flt_type {
            self.sw.set(self.flt_type);
            self.flt_type_old = self.flt_type;
        }
        let ramp = self.sw.ramp();
        let out_l = l * ramp * self.out_gain[0] * level_out;
        let out_r = r * ramp * self.out_gain[1] * level_out;
        for (m, v) in self.meters.iter_mut().zip([in_l as f32, in_r as f32, out_l as f32, out_r as f32]) {
            m.process(v);
        }
        [out_l as f32, out_r as f32]
    }

    /// The live frame: the meters and lights in Calf's order, then the values of the block start
    fn live(&self) -> [f32; FRAME] {
        let mut v = self.disp;
        let clip = |i: usize| if self.meters[i].clip > 0.0 { 1.0 } else { 0.0 };
        v[0] = self.meters[0].level;
        v[1] = self.meters[1].level;
        v[2] = clip(0);
        v[3] = clip(1);
        v[4] = self.meters[2].level;
        v[5] = self.meters[3].level;
        v[6] = clip(2);
        v[7] = clip(3);
        v
    }
}

impl Effect for Equalizer30 {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            if self.pos % GRID == 0 {
                self.snapshot();
                self.params_changed();
            }
            *frame = self.sample(*frame);
            self.pos += 1;
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// The memories go and the switch starts again as the constructor starts it; the filters stay, and the gains
    fn reset(&mut self) {
        self.mem.iter_mut().for_each(|m| *m = Mem::default());
        self.sw = Switch::new();
        self.flt_type = 1;
        self.flt_type_old = 0;
        let fs = self.fs;
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, fs);
        }
        self.pos = 0;
    }

    /// The sound of the unit it replaces: its filters, their memories, its gains and its crossfade (at the same rate)
    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.coefs, &mut old.coefs);
        std::mem::swap(&mut self.mem, &mut old.mem);
        std::mem::swap(&mut self.cur, &mut old.cur);
        self.sw = old.sw;
        self.flt_type = old.flt_type;
        self.flt_type_old = old.flt_type_old;
        self.out_gain = old.out_gain;
        self.disp = old.disp;
        self.pos = old.pos;
        self.meters = old.meters;
        self.snapshot();
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.live());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys match the indices the unit reads the knobs by
    #[test]
    fn the_keys_follow_the_layout() {
        assert_eq!(KEYS[LEVEL_IN], "level_in");
        assert_eq!(KEYS[LEVEL_OUT], "level_out");
        assert_eq!(KEYS[GAINSCALE1], "gainscale1");
        assert_eq!(KEYS[GAIN20], "gain20");
        assert_eq!(KEYS[band_knob(0, 0)], "gain11");
        assert_eq!(KEYS[band_knob(0, 29)], "gain130");
        assert_eq!(KEYS[band_knob(1, 0)], "gain21");
        assert_eq!(KEYS[band_knob(1, 29)], "gain230");
    }

    /// The bands are the 1/3-octave grid of Calf's `set30Bands` (from 24.8 Hz, the grid of 1000 Hz walked down by thirds of
    /// an octave above 20 Hz): thirty centres, a third of an octave apart
    #[test]
    fn the_bands_are_a_third_of_an_octave_apart() {
        let (centre, width) = band_grid();
        assert!((centre[0] - 24.803).abs() < 0.01, "first centre {}", centre[0]);
        for b in 1..BANDS {
            assert!((centre[b] / centre[b - 1] - 2f64.powf(1.0 / 3.0)).abs() < 1e-12);
            assert!(width[b] > 0.0);
        }
    }

    /// 0 dB is the allpass: a band at its centre step passes the signal unchanged
    #[test]
    fn zero_db_is_the_allpass() {
        let c = design(0, 0.5, 0.1, 0.0);
        assert_eq!(c.n, 1);
        assert_eq!(c.s[0].b[0], 1.0);
        let mut nb = [0.0; 4];
        let mut db = [0.0; 4];
        assert_eq!(fo(&c.s[0], &mut nb, &mut db, 0.25), 0.25);
    }
}
