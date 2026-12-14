//! Filter Bank: eleven filters of the legacy program's LADSPA sets in one unit, picked by its Mode, with a Sweep that moves
//! the filter's frequency with a tempo-synced or free LFO or with the input's envelope.
//!
//! The DSP of each mode is the DSP of its LADSPA plugin, ported to f32 in the same order of operations and proven
//! sample by sample against the compiled original (`tests/data/filterbank/ab/`, its commands in its README):
//!
//! | Mode | Plugin (set, label) | What it is |
//! |---|---|---|
//! | `lowpass` | swh `lowpass_iir` (1891) | Glame Chebyshev low-pass, 0.5 dB ripple, `stages` x 12 dB/octave |
//! | `highpass` | swh `highpass_iir` (1890) | Glame Chebyshev high-pass, `stages` x 12 dB/octave |
//! | `bandpass` | swh `bandpass_iir` (1892) | Glame Chebyshev band-pass: the low-pass at centre + width/2 and the high-pass at centre - width/2, in series |
//! | `bandpassAnalog` | swh `bandpass_a_iir` (1893) | Glame two-pole band-pass after an analogue circuit (RBJ-style, octave bandwidth) |
//! | `notch` | swh `notch_iir` (1894) | Glame notch: low-pass at centre - width/2 and high-pass at centre + width/2, summed |
//! | `butterLow` | swh `butterworth_1902` `buttlow_iir` | Butterworth low-pass, two poles, resonance |
//! | `butterHigh` | swh `butterworth_1902` `butthigh_iir` | Butterworth high-pass, two poles, resonance |
//! | `butterCross` | swh `butterworth_1902` `bwxover_iir` | Butterworth crossover: the low-pass is the main output, the high-pass (input minus low-pass) the second output (`band1`) |
//! | `svf` | swh `svf_1214` `svf` | Steve Harris's state-variable filter, oversampled 3x, Q and resonance; its `svfType` picks the output |
//! | `onePoleLow` | cmt `lpf` (1051) | Richard Furse's one-pole 6 dB/octave low-pass |
//! | `onePoleHigh` | cmt `hpf` (1052) | the one-pole 6 dB/octave high-pass |
//!
//! Sources, read in `legado/plugins/LadspaEffect/`: `swh/ladspa/util/iir.{h,c}` and the plugins' XML code (copyright
//! Alexander Ehlert, GPL; `svf_1214.xml`, Steve Harris, GPL), `cmt/cmt/src/filter.cpp` (copyright 2000-2002 Richard
//! W.E. Furse, GPL-2 or later). Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The reference is built with -ffast-math on arm64, where the sum of a section's five products is contracted into fused
//! multiply-adds: the chain mirrors those (`mul_add` at the same places), which takes the A/B from about -89 dB to
//! -91 dB or better on the high-Q band-pass and to -92 dB or better everywhere else.
//!
//! Each side (left, right) has its own memories, so a mono channel is the same algorithm on the same signal. Mono
//! CHANNELS are the mean of the sides, as for every effect of the program.
//!
//! Departures from the originals (each checked by the A/B on normal settings, which still holds):
//! - the cmt high-pass at a cutoff at or below zero passes everything, and above Nyquist rejects everything: the
//!   original's comments say so, but its code had the two branches the wrong way round (silence at 0 Hz);
//! - a change of the number of stages is a crossfade (see below), not the original's restart of the memories or its
//!   re-zeroing of the wrong entries of the Glame band-pass's shared memory array (both clicks on a change of stages).
//!
//! The Sweep (the unit's twist, shared by every mode): the frequency (the cutoff, the centre of the band-pass, notch
//! and analogue band-pass, the svf's frequency) is multiplied by `2^(sweepDepth x m)` where `m` is -1 to 1 from
//! the chosen shape: a sine or triangle LFO, or the input's envelope (-40 dBFS: -1, -10 dBFS: +1). The LFO runs at
//! `sweepRate` Hz, or, with `sweepSync` on, at `sweepBeats` beats per cycle of the host's transport (it stops with
//! the transport). The sweep changes the frequency once every 32 frames (the engine's grid), and with the depth at
//! zero the unit is the plugin.
//!
//! The knobs glide (the unit's own glide, not the 32-frame ramp of `Knobs::ramp`: a cutoff moved in 0.7 ms is heard as
//! a click on the two-pole filters): each moves towards its setting with a 20 ms time scale, the frequency in Hz, the
//! coefficients made at each piece's start, and a settled knob is exactly its setting (so the A/B cases hold). A change
//! of the slope (the number of sections) fades from the old chain to the new over 10 ms, the old chain running on
//! alongside (the memories of the new one start at rest, where the old chain's sections no longer match). A
//! non-finite sample from the host is taken as silence: in an IIR a NaN would stay in the memories for good.
//!
//! The unit's latency is zero (every algorithm is a recursion with no look-ahead). The live frame (the window's
//! display) is the frequency applied last, in Hz, and the sweep's position (-1 to 1), two little-endian `f32`.
//!
//! State, version 1: the mode (`mode`, a choice), the svf's output (`svfType`) and the sweep's shape (`sweepShape`),
//! both choices, and the parameters `freq` (5 Hz to 20 kHz, 2637.24 Hz), `width` (5 Hz to 20 kHz, 321.99 Hz), `stages`
//! (1 to 10, 1), `reso` (0.1 to 1.41, 0.755), `svfQ` (0 to 1, 0.25), `svfRes` (0 to 1, 0), `sweepDepth` (0 to 4
//! octaves, 0), `sweepRate` (0.05 to 20 Hz, 0.5), `sweepBeats` (0.25 to 16, 1), `sweepSync` (off).

use std::f64::consts::{PI, TAU};

use lm_base::Result;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, cell_frames, ends_cell, put_f32s, split_ports, starts_cell};

pub const ID: &str = "filterbank";
const KEYS: [&str; 10] = [
    "freq",
    "width",
    "stages",
    "reso",
    "svfQ",
    "svfRes",
    "sweepDepth",
    "sweepRate",
    "sweepBeats",
    "sweepSync",
];
const P_FREQ: usize = 0;
const P_WIDTH: usize = 1;
const P_STAGES: usize = 2;
const P_RESO: usize = 3;
const P_SVF_Q: usize = 4;
const P_SVF_RES: usize = 5;
const P_DEPTH: usize = 6;
const P_RATE: usize = 7;
const P_BEATS: usize = 8;
const P_SYNC: usize = 9;

const MODE_KEYS: [&str; 11] = [
    "lowpass",
    "highpass",
    "bandpass",
    "bandpassAnalog",
    "notch",
    "butterLow",
    "butterHigh",
    "butterCross",
    "svf",
    "onePoleLow",
    "onePoleHigh",
];
/// The svf's output by its LADSPA `filt_type` (0 none: the peaking output; 5 allpass: the same output)
const SVF_KEYS: [&str; 6] = ["none", "lowpass", "highpass", "bandpass", "notch", "allpass"];
const SHAPE_KEYS: [&str; 3] = ["sine", "triangle", "envelope"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.filterbank.name",
    kind: PluginKind::Effect,
    schemas,
    ports: split_ports::<1>,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:filterbank", 1)
            .param(ParamSpec::new("freq", 5.0, 20_000.0, 2637.24).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("width", 5.0, 20_000.0, 321.99).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("stages", 1.0, 10.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("reso", 0.1, 1.41, 0.755))
            .param(ParamSpec::new("svfQ", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("svfRes", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("sweepDepth", 0.0, 4.0, 0.0).unit("oct"))
            .param(ParamSpec::new("sweepRate", 0.05, 20.0, 0.5).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("sweepBeats", 0.25, 16.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new("sweepSync", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "lowpass"))
            .field(FieldSpec::choice("svfType", &SVF_KEYS, "none"))
            .field(FieldSpec::choice("sweepShape", &SHAPE_KEYS, "sine")),
    ]
}

fn mode_of(key: &str) -> Option<Mode> {
    Some(match key {
        "lowpass" => Mode::Lowpass,
        "highpass" => Mode::Highpass,
        "bandpass" => Mode::Bandpass,
        "bandpassAnalog" => Mode::BandpassAnalog,
        "notch" => Mode::Notch,
        "butterLow" => Mode::ButterLow,
        "butterHigh" => Mode::ButterHigh,
        "butterCross" => Mode::ButterCross,
        "svf" => Mode::Svf,
        "onePoleLow" => Mode::OnePoleLow,
        "onePoleHigh" => Mode::OnePoleHigh,
        _ => return None,
    })
}

fn svf_of(key: &str) -> Option<usize> {
    SVF_KEYS.iter().position(|k| *k == key)
}

fn shape_of(key: &str) -> Option<Shape> {
    Some(match key {
        "sine" => Shape::Sine,
        "triangle" => Shape::Triangle,
        "envelope" => Shape::Envelope,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Lowpass,
    Highpass,
    Bandpass,
    BandpassAnalog,
    Notch,
    ButterLow,
    ButterHigh,
    ButterCross,
    Svf,
    OnePoleLow,
    OnePoleHigh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Sine,
    Triangle,
    Envelope,
}

/// The most two-pole sections a chain has: a band-pass is a low-pass and a high-pass of ten stages each
const MAX_STAGES: usize = 10;
const MAX_CHAIN: usize = 2 * MAX_STAGES;
/// The envelope the Sweep follows: 5 ms up, 80 ms down
const ENV_ATTACK_MS: f32 = 5.0;
const ENV_RELEASE_MS: f32 = 80.0;

/// The memories of one section: the two last inputs and the two last outputs, the newest in `[2]`
#[derive(Clone, Copy, Default)]
struct Mem {
    x: [f32; 3],
    y: [f32; 3],
}

/// The state-variable filter's memories (LADSPA `sv_filter`)
#[derive(Clone, Copy, Default)]
struct SvfMem {
    b: f32,
    l: f32,
    h: f32,
    n: f32,
    p: f32,
}

/// One side's memories
#[derive(Clone, Copy, Default)]
struct Side {
    a: [Mem; MAX_CHAIN],
    b: [Mem; MAX_STAGES],
    svf: SvfMem,
    /// The one-pole's last output
    last: f32,
    /// The envelope the Sweep may follow
    env: f32,
}

/// What the design of the current settings is (the coefficients, recomputed when a setting moves)
#[derive(Clone, Copy)]
struct Design {
    /// The settings the coefficients were made from (the bits of the floats)
    key: Option<(u32, u32, usize, u32, u32)>,
    /// The sections of the first chain and of the second (the notch's high-pass)
    na: usize,
    nb: usize,
    a: [[f32; 5]; MAX_CHAIN],
    b: [[f32; 5]; MAX_STAGES],
    /// The state-variable filter: frequency, the C `q`, and the normaliser
    svf_f: f32,
    svf_q: f32,
    svf_qnrm: f32,
    /// The one-pole's amounts of the current and the last output
    amt_cur: f32,
    amt_last: f32,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            key: None,
            na: 0,
            nb: 0,
            a: [[0.0; 5]; MAX_CHAIN],
            b: [[0.0; 5]; MAX_STAGES],
            svf_f: 0.0,
            svf_q: 2.0,
            svf_qnrm: 1.0,
            amt_cur: 0.0,
            amt_last: 0.0,
        }
    }
}

/// Flush to zero as the Glame library does it: a value under 2^-111 (in magnitude) is zero
#[inline]
fn flush(v: f32) -> f32 {
    if (v.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { v }
}

/// One chain of sections, the Glame `iir_process_buffer_ns_5` (its order of operations: the sum of the five products in
/// the order of the original, flushed; the sections in series)
#[inline]
fn chain(cof: &[[f32; 5]], mem: &mut [Mem], x: f32) -> f32 {
    let mut v = x;
    for (c, m) in cof.iter().zip(mem.iter_mut()) {
        m.x[0] = m.x[1];
        m.x[1] = m.x[2];
        m.x[2] = v;
        m.y[0] = m.y[1];
        m.y[1] = m.y[2];
        // (the original is built with -ffast-math on arm64: its sum is contracted into fused multiply-adds)
        let t = c[1].mul_add(m.x[1], c[0] * m.x[2]);
        let t = c[2].mul_add(m.x[0], t);
        let t = c[3].mul_add(m.y[1], t);
        m.y[2] = flush(c[4].mul_add(m.y[0], t));
        v = m.y[2];
    }
    v
}

/// Glame's `chebyshev_stage`: section `n` of a Chebyshev filter of `np` poles (0.5 dB ripple), low- or high-pass, at
/// the normalised frequency `fc`, in double precision and stored as f32
fn cheb_stage(np: usize, n: usize, high: bool, fc: f32) -> [f32; 5] {
    let npf = np as f64;
    let ppr = 0.5f64;
    let h0 = PI / (npf * 2.0) + n as f64 * PI / npf;
    let mut rp = -h0.cos();
    let mut ip = h0.sin();
    let mut h = 100.0 / (100.0 - ppr);
    let es = (h * h - 1.0).sqrt();
    h = 1.0 / es;
    let vx = 1.0 / npf * (h + (h * h + 1.0).sqrt()).ln();
    let mut kx = 1.0 / npf * (h + (h * h - 1.0).sqrt()).ln();
    kx = (kx.exp() + (-kx).exp()) / 2.0;
    h = vx.exp();
    rp *= (h - 1.0 / h) * 0.5 / kx;
    ip *= (h + 1.0 / h) * 0.5 / kx;

    let t = 2.0 * 0.5f64.tan();
    let w = 2.0 * PI * f64::from(fc);
    let m = rp * rp + ip * ip;
    let d = 4.0 - 4.0 * rp * t + m * t * t;
    let x = [t * t / d, 2.0 * (t * t / d), t * t / d];
    let y = [(8.0 - 2.0 * m * t * t) / d, (-4.0 - 4.0 * rp * t - m * t * t) / d];
    let k = if high { -(w * 0.5 + 0.5).cos() / (w * 0.5 - 0.5).cos() } else { (0.5 - w * 0.5).sin() / (0.5 + w * 0.5).sin() };
    let d = 1.0 + y[0] * k - y[1] * k * k;
    let mut a0 = (x[0] - x[1] * k + x[2] * k * k) / d;
    let mut a1 = (-2.0 * x[0] * k + x[1] + x[1] * k * k - 2.0 * x[2] * k) / d;
    let a2 = (x[0] * k * k - x[1] * k + x[2]) / d;
    let mut b0 = (2.0 * k + y[0] + y[0] * k * k - 2.0 * y[1] * k) / d;
    let b1 = (-k * k - y[0] * k + y[1]) / d;
    if high {
        a1 = -a1;
        b0 = -b0;
    }
    let gain = if high { (a0 - a1 + a2) / (1.0 + b0 - b1) } else { (a0 + a1 + a2) / (1.0 - b0 - b1) };
    a0 /= gain;
    a1 /= gain;
    let a2 = a2 / gain;
    [a0 as f32, a1 as f32, a2 as f32, b0 as f32, b1 as f32]
}

/// Glame's `chebyshev`: the sections of `cof` (`cof.len()` of them, two poles each) for a Chebyshev filter
fn cheb(cof: &mut [[f32; 5]], high: bool, fc: f32) {
    let fc = fc.clamp(0.0001, 0.4999);
    let np = 2 * cof.len();
    for (n, c) in cof.iter_mut().enumerate() {
        *c = cheb_stage(np, n, high, fc);
    }
}

/// Glame's `calc_2polebandpass`: the two-pole band-pass at centre `fc` (Hz) and bandwidth `bw` (Hz)
fn bandpass_a(fc: f32, bw: f32, rate: f32) -> [f32; 5] {
    let fc = fc.clamp(0.0, rate * 0.45);
    let center = f64::from(fc / rate);
    let bandwidth = ((f64::from(fc) + f64::from(bw) * 0.5) / (f64::from(fc) - f64::from(bw) * 0.5).max(0.01)).ln()
        / 2f64.ln();
    let omega = TAU * center;
    let alpha = omega.sin() * (2f64.ln() / 2.0 * bandwidth * omega / omega.sin()).sinh();
    let mut c = [alpha as f32, 0.0, (-alpha) as f32, (2.0 * omega.cos()) as f32, (alpha - 1.0) as f32];
    let gain = 1.0 + alpha;
    for v in &mut c {
        *v = (f64::from(*v) / gain) as f32;
    }
    c
}

/// Glame's `butterworth_stage` (the musicdsp formulas, in f32): a low-pass or a high-pass biquad at `f` Hz, resonance `r`
fn butterworth(high: bool, f: f32, r: f32, rate: f32) -> [f32; 5] {
    let w = PI * f64::from(f) / f64::from(rate);
    if high {
        let c = w.tan() as f32;
        let a1 = 1.0f32 / (1.0f32 + r * c + c * c);
        [a1, -2.0f32 * a1, a1, -2.0f32 * (c * c - 1.0f32) * a1, -(1.0f32 - r * c + c * c) * a1]
    } else {
        let c = (1.0 / w.tan()) as f32;
        let a1 = 1.0f32 / (1.0f32 + r * c + c * c);
        [a1, 2.0f32 * a1, a1, -2.0f32 * (1.0f32 - c * c) * a1, -(1.0f32 - r * c + c * c) * a1]
    }
}

/// The LADSPA `svf`'s setup (`setup_svf`): its frequency, its `q` and its normaliser
fn svf_setup(rate: f32, fc: f32, q: f32) -> (f32, f32, f32) {
    let f = (2.0 * (PI * f64::from(fc) / f64::from(rate * 3.0)).sin()) as f32;
    let qv = (2.0 * (f64::from(q).powf(f64::from(0.1f32)) * PI * 0.5).cos()) as f32;
    let qnrm = ((f64::from(qv) / 2.0 + 0.01).sqrt()) as f32;
    (f, qv, qnrm)
}

/// The cmt one-pole's amounts (`activateOnePollFilter`'s and the run's cutoff branches). The high-pass's branches are
/// the right way round here (see the header): a cutoff at or below zero, and above Nyquist, both give the two's
/// original amounts in the order their comments say
fn one_pole(cutoff: f32, rate: f32) -> (f32, f32) {
    if cutoff <= 0.0 {
        return (0.0, 0.0);
    }
    if cutoff > rate * 0.5 {
        return (1.0, 0.0);
    }
    let twopi_over_rate = ((2.0 * PI) / f64::from(rate)) as f32;
    let fcomp = (2.0 - f64::from(twopi_over_rate * cutoff).cos()) as f32;
    let last = fcomp - ((fcomp * fcomp - 1.0) as f64).sqrt() as f32;
    (1.0 - last, last)
}

impl Design {
    /// Brings the coefficients to the settings (a call with the same settings does nothing)
    fn update(&mut self, mode: Mode, rate: f32, f: f32, w: f32, stages: usize, reso: f32, svf_q: f32) {
        let key = (f.to_bits(), w.to_bits(), stages, reso.to_bits(), svf_q.to_bits());
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        match mode {
            Mode::Lowpass => {
                self.na = stages;
                cheb(&mut self.a[..stages], false, f / rate);
            }
            Mode::Highpass => {
                self.na = stages;
                cheb(&mut self.a[..stages], true, f / rate);
            }
            Mode::Bandpass => {
                // (the glame order: the low-pass at the top edge, then the high-pass at the bottom, in series)
                self.na = 2 * stages;
                cheb(&mut self.a[..stages], false, (f + w * 0.5) / rate);
                cheb(&mut self.a[stages..2 * stages], true, (f - w * 0.5) / rate);
            }
            Mode::Notch => {
                self.na = stages;
                self.nb = stages;
                cheb(&mut self.a[..stages], false, (f - w * 0.5) / rate);
                cheb(&mut self.b[..stages], true, (f + w * 0.5) / rate);
            }
            Mode::BandpassAnalog => {
                self.na = 1;
                self.a[0] = bandpass_a(f, w, rate);
            }
            Mode::ButterLow | Mode::ButterCross => {
                self.na = 1;
                self.a[0] = butterworth(false, f, reso, rate);
            }
            Mode::ButterHigh => {
                self.na = 1;
                self.a[0] = butterworth(true, f, reso, rate);
            }
            Mode::Svf => {
                (self.svf_f, self.svf_q, self.svf_qnrm) = svf_setup(rate, f, svf_q);
            }
            Mode::OnePoleLow | Mode::OnePoleHigh => {
                (self.amt_cur, self.amt_last) = one_pole(f, rate);
            }
        }
    }
}

/// The state-variable filter (`run_svf`): three oversampled passes, the input fed back through the resonance
#[inline]
fn svf_step(d: &Design, st: &mut SvfMem, svf_type: usize, x: f32, res: f32) -> f32 {
    let (f, q) = (d.svf_f, d.svf_q);
    let mut input = d.svf_qnrm * (x + st.b * res);
    let mut out = 0.0;
    for _ in 0..3 {
        st.b = flush(st.b - st.b * st.b * st.b * 0.001);
        st.h = flush(input - st.l - q * st.b);
        st.b += f * st.h;
        st.l = flush(st.l + f * st.b);
        st.n = st.l + st.h;
        st.p = st.l - st.h;
        out = match svf_type {
            1 => st.l,
            2 => st.h,
            3 => st.b,
            4 => st.n,
            _ => st.p,
        };
        input = out;
    }
    out
}

/// One sample of one side: the output and the second output (the crossover's high band; zero elsewhere)
#[inline]
fn sample(d: &Design, mode: Mode, svf_type: usize, s: &mut Side, x: f32, res: f32) -> (f32, f32) {
    match mode {
        Mode::Lowpass | Mode::Highpass | Mode::Bandpass => (chain(&d.a[..d.na], &mut s.a[..d.na], x), 0.0),
        Mode::BandpassAnalog | Mode::ButterLow | Mode::ButterHigh => (chain(&d.a[..1], &mut s.a[..1], x), 0.0),
        Mode::ButterCross => {
            let low = chain(&d.a[..1], &mut s.a[..1], x);
            (low, x - low)
        }
        Mode::Notch => {
            let lo = chain(&d.a[..d.na], &mut s.a[..d.na], x);
            let hi = chain(&d.b[..d.nb], &mut s.b[..d.nb], x);
            (lo + hi, 0.0)
        }
        Mode::Svf => (svf_step(d, &mut s.svf, svf_type, x, res), 0.0),
        Mode::OnePoleLow => {
            let y = d.amt_cur * x + d.amt_last * s.last;
            s.last = y;
            (y, 0.0)
        }
        Mode::OnePoleHigh => {
            let y = d.amt_cur * x + d.amt_last * s.last;
            s.last = y;
            (x - y, 0.0)
        }
    }
}

struct FilterBank {
    knobs: Knobs<10>,
    mode: Mode,
    svf_type: usize,
    shape: Shape,
    rate: f32,
    design: Design,
    sides: [Side; 2],
    /// The sweep's LFO phase (0 to 1); for a tempo-synced sweep, the beats played since the transport started, counted
    /// on the samples (the host's tick is rounded at each block's start, and the audio must not depend on the blocks)
    phase: f64,
    beats: f64,
    bpm: f64,
    playing: bool,
    attack: f32,
    release: f32,
    /// The live frame: the frequency applied last (Hz) and the sweep's position
    shown: [f32; 2],
    /// A change of the sections (the slope) fades from the chain it had to the new one over `FADE_MS`: the old chain
    /// runs on in `ghost` with its memories in `ghost_sides`, and `fade` (1 to 0) is its share of the output
    ghost: Design,
    ghost_sides: [Side; 2],
    fade: f32,
    fade_step: f32,
    /// The knobs as they glide: the frequency in Hz, then width, resonance, svfQ, svfRes and depth
    glide: [f32; 6],
}

/// The crossfade of a change of the sections, in milliseconds
const FADE_MS: f32 = 10.0;
/// The glide of a knob: a change is heard over about this long (the filters' own time scale)
const GLIDE_MS: f32 = 20.0;

impl FilterBank {
    fn new(knobs: Knobs<10>, mode: Mode, svf_type: usize, shape: Shape, rate: f32) -> Self {
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        let glide = [
            knobs.get(P_FREQ),
            knobs.get(P_WIDTH),
            knobs.get(P_RESO),
            knobs.get(P_SVF_Q),
            knobs.get(P_SVF_RES),
            knobs.get(P_DEPTH),
        ];
        Self {
            knobs,
            mode,
            svf_type,
            shape,
            rate,
            design: Design::default(),
            sides: [Side::default(); 2],
            phase: 0.0,
            beats: 0.0,
            bpm: 120.0,
            playing: false,
            attack: coefficient(ENV_ATTACK_MS),
            release: coefficient(ENV_RELEASE_MS),
            shown: [glide[0], 0.0],
            ghost: Design::default(),
            ghost_sides: [Side::default(); 2],
            fade: 0.0,
            fade_step: 1.0 / (FADE_MS * 0.001 * rate),
            glide,
        }
    }

    /// The sweep's position, -1 to 1
    fn modulation(&self) -> f32 {
        match self.shape {
            Shape::Sine => (TAU * self.phase).sin() as f32,
            Shape::Triangle => (1.0 - 4.0 * (self.phase - 0.5).abs()) as f32,
            Shape::Envelope => {
                let e = self.sides[0].env.max(self.sides[1].env).max(1e-9);
                let db = 20.0 * e.log10();
                ((db + 40.0) / 30.0).clamp(0.0, 1.0) * 2.0 - 1.0
            }
        }
    }

    /// One piece (up to the grid) of the audio; `hp` is the crossover's second output for the piece
    fn piece(&mut self, frames: &mut [[f32; 2]], hp: Option<&mut [[f32; 2]]>) {
        let n = frames.len();
        if n == 0 {
            return;
        }
        let cell = cell_frames(n);
        let sync = self.knobs.on(P_SYNC);
        // What is decided once for a grid cell (the knobs' glide, the sweep's place, the sections), at its start, and
        // kept for the pieces that go on with the cell: the host's blocks end where they like
        if starts_cell() {
            if sync {
                self.phase = (self.beats / f64::from(self.knobs.get(P_BEATS))).rem_euclid(1.0);
            }
            // The knobs glide: each moves towards its setting by the share of this piece of a GLIDE_MS time scale, and the
            // coefficients are made from where they are at the piece's start (so a change is heard over ~20 ms, not in a jump)
            let step = 1.0 - (-(cell as f32) / (GLIDE_MS * 0.001 * self.rate)).exp();
            let targets = [
                self.knobs.get(P_FREQ),
                self.knobs.get(P_WIDTH),
                self.knobs.get(P_RESO),
                self.knobs.get(P_SVF_Q),
                self.knobs.get(P_SVF_RES),
                self.knobs.get(P_DEPTH),
            ];
            for (g, t) in self.glide.iter_mut().zip(targets) {
                *g = if (t - *g).abs() <= 1e-6 * t.abs().max(1.0) { t } else { *g + (t - *g) * step };
            }
            let [freq, width, reso, svf_q, _, depth] = self.glide;
            let depth = depth.clamp(0.0, 4.0);
            // the sweep's position: the LFO or the envelope, as the piece starts (it moves once per piece, on the grid)
            let m = if depth > 0.0 { self.modulation() } else { 0.0 };
            let stages = (self.knobs.get(P_STAGES) as i32).clamp(1, MAX_STAGES as i32) as usize;
            let f = (freq * (depth * m).exp2()).clamp(5.0, 0.45 * self.rate);
            let (mode, rate) = (self.mode, self.rate);

            // the sections: a change of their number fades from the old chain to the new (no step in the output)
            let (old_na, old_nb, had) = (self.design.na, self.design.nb, self.design.key.is_some());
            let old_design = self.design;
            self.design.update(mode, rate, f, width, stages, reso, svf_q);
            if had && (self.design.na != old_na || self.design.nb != old_nb) {
                self.ghost = old_design;
                self.ghost_sides = self.sides;
                self.fade = 1.0;
                // the new chain starts from rest (its memories are the old chain's only where the sections still match)
                for s in &mut self.sides {
                    s.a = [Mem::default(); MAX_CHAIN];
                    s.b = [Mem::default(); MAX_STAGES];
                }
            }
            self.shown = [f, m];
        }
        let res = self.glide[4];
        let mut hp = hp;
        for (i, frame) in frames.iter_mut().enumerate() {
            let a = self.fade;
            for s in 0..2 {
                // a non-finite sample from the host would stay in the memories for good: it is silence
                let x = if frame[s].is_finite() { frame[s] } else { 0.0 };
                let side = &mut self.sides[s];
                let level = x.abs();
                let coefficient = if level > side.env { self.attack } else { self.release };
                side.env += (level - side.env) * coefficient;
                let (mut y, band) = sample(&self.design, self.mode, self.svf_type, side, x, res);
                if a > 0.0 {
                    let (old, _) = sample(&self.ghost, self.mode, self.svf_type, &mut self.ghost_sides[s], x, res);
                    y += (old - y) * a;
                }
                frame[s] = y;
                if let Some(h) = hp.as_mut() {
                    h[i][s] = band;
                }
            }
            if a > 0.0 {
                self.fade = (a - self.fade_step).max(0.0);
            }
        }
        if ends_cell() {
            if sync {
                if self.playing {
                    self.beats += cell as f64 * self.bpm / (60.0 * f64::from(self.rate));
                }
            } else {
                let rate_hz = f64::from(self.knobs.get(P_RATE));
                self.phase = (self.phase + cell as f64 * rate_hz / f64::from(self.rate)).rem_euclid(1.0);
            }
        }
    }
}

impl Effect for FilterBank {
    const EXTRA_OUTPUTS: usize = 1;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn transport(&mut self, t: &Transport) {
        // the beat position is taken from the host where playing starts, then runs on the samples
        if t.playing && !self.playing {
            self.beats = t.tick / f64::from(t.ppq.max(1));
        }
        self.playing = t.playing;
        self.bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.piece(frames, None);
    }

    fn process_split(&mut self, frames: &mut [[f32; 2]], outs: &mut [[[f32; 2]; GRID]]) {
        let n = frames.len();
        self.piece(frames, Some(&mut outs[0][..n]));
    }

    fn reset(&mut self) {
        for s in &mut self.sides {
            s.a = [Mem::default(); MAX_CHAIN];
            s.b = [Mem::default(); MAX_STAGES];
            s.svf = SvfMem::default();
            s.last = 0.0;
            s.env = 0.0;
        }
        self.fade = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the memories and the sweep's place go on; the coefficients are made again from the settings, and the
        // chains keep their stage counts so that the memories are not restarted
        self.sides = old.sides;
        self.phase = old.phase;
        self.design.na = old.design.na;
        self.design.nb = old.design.nb;
        self.ghost = old.ghost;
        self.ghost_sides = old.ghost_sides;
        self.fade = old.fade;
        self.glide = old.glide;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", mode_of)?;
    let svf_type = view.choice("svfType", svf_of)?;
    let shape = view.choice("sweepShape", shape_of)?;
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(FilterBank::new(knobs, mode, svf_type, shape, rate)))
}
