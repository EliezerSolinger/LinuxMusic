//! Valve Warmth: five soft saturators of the LADSPA sets, ported to Rust as the modes of one unit (a choice field
//! `mode`), each with its own parameters, ranges and defaults as the plugin's own:
//!
//! - `overdrive`: Fast Overdrive (swh `foverdrive_1196`): `drive`, 1 to 3, a rational curve `x (|x| + d) / (x² +
//!   (d - 1) |x| + 1)`, no memory;
//! - `sigmoid`: TAP Sigmoid Booster (tap `tap_sigmoid`): `preGain` and `postGain` in dB (-90 to 20, 0), around the
//!   curve `2 / (1 + e^(-5 x)) - 1` in double; the two gains glide over the samples (a one-pole at 0.99) when they move;
//! - `tubeWarmth`: TAP TubeWarmth (tap `tap_tubewarmth`): `tubeDrive` (0.1 to 10, 2.575) and `tubeBlend` (-10 to 10,
//!   10: from tape at -10 to tube at 10), a plate-tube model (the positive and negative halves with their own
//!   coefficients, the output high-passed by a one-pole near 0.1 s) whose coefficients are made again when the two
//!   change;
//! - `valve`: Valve saturation (swh `valve_1209`): `valveLevel` (0 to 1, 0: the bias) and `valveCharacter` (0 to 1,
//!   0: the distortion), a triode curve with its DC removed by a leaky integrator (0.999) whose output is flushed
//!   to zero when it is denormal;
//! - `valveRect`: Valve rectifier (swh `valve_rect_1405`): `sag` (0 to 1, 0) and `rectDistortion` (0 to 1, 0): the
//!   signal's peak envelope and its average over a ninth of a second sag the bias of the same triode curve, so
//!   loud passages sag as a rectifier's supply does.
//!
//! Each side (a stereo channel, or the two sides of a mono channel) runs its own copy of the algorithm, as the LADSPA
//! plugins do on each mono port. The swh algorithms are the ones of their `.xml` sources, with the `f_exp` of
//! `ladspa-util.h`; the port follows the compiled plugins, not the source text, where the two differ: the exponential
//! rounds its argument to the nearest integer (the source's `x - 0.5` offset is another curve), the cubic and the
//! valve's leaky integrator are fused multiply-adds, and the exponent's product is taken as (c LN2R) v. These were
//! measured against the .so files, and they are what makes the A/B null (the sigmoid and the overdrive were already
//! exact to the float: they are the same arithmetic as the C).
//!
//! Copyright lines of the sources: swh (`valve_1209.c`, `valve_rect_1405.c`, `foverdrive_1196.c`), "Steve Harris
//! <steve@plugin.org.uk>", GPL; TAP (`tap_sigmoid.c`, `tap_tubewarmth.c`), "Copyright (C) 2004 Tom Szilagyi", GPL
//! version 2 or later. Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The departures: the plugins' own LADSPA `run_adding` paths are not ported (the rack mixes); a mode change is a
//! rebuild that adopts the sound of the old one (all five modes' memories are kept, so a change of mode goes on from
//! where the signal is); the continuous knobs glide over the piece in which they change (`knobs.ramp`; the originals
//! stepped them per block: the A/B cases hold them still, so they prove the same sound); a move of the character or
//! the distortion does not glide the steepness through the curve: the original's fast exponential (`f_exp`) is a
//! piecewise cubic, and the curve steps as the steepness passes its breaks (about 0.13 of a 0.5 tone). Instead each
//! steepness runs as a curve of its own, and a move fades from the mix it was at to the new curve over 20 ms (linear;
//! a move during a fade freezes the mix as the old side; at most three curves run, and a move waits while they are
//! full). The A/B cases hold the steepness still, so they run one curve, unchanged; a non-finite input sample is taken
//! as silence (the originals let it into their memories for ever); and the rectifier's envelopes are flushed below the
//! denormal range. None of the originals reports latency: this unit reports none.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "valvewarmth";

/// The knobs, in the order of the schema's params (each plugin's own, by mode)
const DRIVE: usize = 0;
const PRE_GAIN: usize = 1;
const POST_GAIN: usize = 2;
const TUBE_DRIVE: usize = 3;
const TUBE_BLEND: usize = 4;
const VALVE_LEVEL: usize = 5;
const VALVE_CHARACTER: usize = 6;
const SAG: usize = 7;
const RECT_DISTORTION: usize = 8;
const KEYS: [&str; 9] = [
    "drive",
    "preGain",
    "postGain",
    "tubeDrive",
    "tubeBlend",
    "valveLevel",
    "valveCharacter",
    "sag",
    "rectDistortion",
];

/// The modes, a choice field of the state (U30)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Overdrive,
    Sigmoid,
    TubeWarmth,
    Valve,
    ValveRect,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Overdrive, Mode::Sigmoid, Mode::TubeWarmth, Mode::Valve, Mode::ValveRect];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Overdrive => "overdrive",
            Mode::Sigmoid => "sigmoid",
            Mode::TubeWarmth => "tubeWarmth",
            Mode::Valve => "valve",
            Mode::ValveRect => "valveRect",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 5] = ["overdrive", "sigmoid", "tubeWarmth", "valve", "valveRect"];
/// The mode a new unit starts in
const DEFAULT_MODE: Mode = Mode::Valve;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.valvewarmth.name",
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
        NodeSchema::new("plugin:valvewarmth", 1)
            .param(ParamSpec::new(KEYS[DRIVE], 1.0, 3.0, 1.0))
            .param(ParamSpec::new(KEYS[PRE_GAIN], -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[POST_GAIN], -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[TUBE_DRIVE], 0.1, 10.0, 2.575))
            .param(ParamSpec::new(KEYS[TUBE_BLEND], -10.0, 10.0, 10.0))
            .param(ParamSpec::new(KEYS[VALVE_LEVEL], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[VALVE_CHARACTER], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SAG], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[RECT_DISTORTION], 0.0, 1.0, 0.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE.key())),
    ]
}

/// The TAP `LIMIT` macro
fn limit(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// The TAP `db2lin`: 0 at -90 dB and under, else 10^(dB / 20) (float)
fn db2lin(db: f32) -> f32 {
    if db > -90.0 { 10.0f32.powf(db * 0.05) } else { 0.0 }
}

/// `ladspa-util.h`'s `f_pow2`, the union version: 2^x by a cubic in the fraction, in float. The compiled plugins
/// (measured against `build/plugins/ladspa/valve_1209.so`) round x to the nearest integer by the magic add
/// (`x + 3 << 22`), so the fraction is in -0.5..0.5 (the legacy header's `(x - 0.5) + (3 << 22)` is another curve,
/// up to 13 % off at the valve's small arguments), and they fuse the cubic's multiply-adds
fn f_pow2(x: f32) -> f32 {
    // (3 << 22) is the float magic 12582912 that rounds x to an integer in the mantissa
    let tx = x + 12_582_912.0f32;
    let n = tx.to_bits().wrapping_sub(0x4b40_0000) as i32;
    let dx = x - n as f32;
    let t = dx.mul_add(0.079_440_238_410_533_69, 0.224_494_337_302_845);
    let t = t.mul_add(dx, 0.696_065_642_163_807_2);
    let y = t.mul_add(dx, 1.0);
    // the integer power of two goes into the exponent (shifted unsigned, as the C does)
    f32::from_bits(y.to_bits().wrapping_add((n as u32) << 23))
}

/// `f_exp(c * v)` of the C: e^(c v) through `f_pow2`, the product taken as the compiled plugins take it, (c LN2R) v
fn f_exp_cv(c: f32, v: f32) -> f32 {
    f_pow2((c * 1.442_695_041) * v)
}

/// `ladspa-util.h`'s `round_to_zero`: adding and taking off 1e-18 (in double, stored as float) flushes denormals
fn round_to_zero(f: f32) -> f32 {
    let a = ((f as f64) + 1e-18) as f32;
    ((a as f64) - 1e-18) as f32
}

const EPS: f32 = 1e-9;

/// The `M` of the TAP tube: a value under 1e-9 in magnitude is zero
fn flush(x: f32) -> f32 {
    if x > EPS || x < -EPS { x } else { 0.0 }
}

/// The `D` of the TAP tube: the square root of the magnitude, sign dropped, under 1e-9 zero
fn root(x: f32) -> f32 {
    if x > EPS {
        x.sqrt()
    } else if x < -EPS {
        (-x).sqrt()
    } else {
        0.0
    }
}

/// The overdrive curve (swh `foverdrive_1196`)
fn overdrive(x: f32, drive: f32) -> f32 {
    let drivem1 = drive - 1.0;
    let fx = x.abs();
    x * (fx + drive) / (x * x + drivem1 * fx + 1.0)
}

/// The TAP tube's coefficients for one drive and blend (`tap_tubewarmth.c`'s run, when they change)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TubeCoef {
    kpa: f32,
    kpb: f32,
    kna: f32,
    knb: f32,
    ap: f32,
    an: f32,
    pwrq: f32,
    srct: f32,
}

fn tube_coef(drive: f32, blend: f32, rate: u32) -> TubeCoef {
    let rdrive = 12.0 / drive;
    let rbdr = rdrive / (10.5 - blend) * 780.0 / 33.0;
    let kpa = root(2.0 * (rdrive * rdrive) - 1.0) + 1.0;
    let kpb = (2.0 - kpa) / 2.0;
    let ap = ((rdrive * rdrive) - kpa + 1.0) / 2.0;
    let kc = kpa / root(2.0 * root(2.0 * (rdrive * rdrive) - 1.0) - 2.0 * rdrive * rdrive);
    let rate_f = 0.1 * rate as f32;
    let srct = rate_f / (rate_f + 1.0);
    let sq = kc * kc + 1.0;
    let knb = -1.0 * rbdr / root(sq);
    let kna = 2.0 * kc * rbdr / root(sq);
    let an = rbdr * rbdr / sq;
    let imr = 2.0 * knb + root(2.0 * kna + 4.0 * an - 1.0);
    let pwrq = 2.0 / (imr + 1.0);
    TubeCoef { kpa, kpb, kna, knb, ap, an, pwrq, srct }
}

/// The valve's integrator (swh `valve_1209.c`), one per steepness curve
#[derive(Clone, Copy, Debug, Default)]
struct ValveMem {
    itm1: f32,
    otm1: f32,
}

/// The rectifier's envelope (swh `valve_rect_1405.c`), shared by every steepness curve: the averaging ring of a ninth
/// of a second and its sum
#[derive(Clone, Debug, Default)]
struct RectMem {
    avg: Vec<f32>,
    apos: usize,
    avgs: f32,
    avg_sizer: f32,
    lp1: f32,
    lp2: f32,
}

/// A value below the normal range is a denormal, slow to compute with: it is taken as zero
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < f32::MIN_POSITIVE { 0.0 } else { x }
}

/// The sigmoid's memories (TAP `tap_sigmoid.c`): the gains it is at, and whether they glide this piece
#[derive(Clone, Copy, Debug, Default)]
struct SigMem {
    pre: f32,
    post: f32,
    gliding: bool,
}

/// The tube's memories (TAP `tap_tubewarmth.c`)
#[derive(Clone, Copy, Debug, Default)]
struct TubeMem {
    prev_med: f32,
    prev_out: f32,
}

/// How many steepness curves may run at once: the settled one and those of the moves still fading
const CURVES: usize = 3;
/// The fade from one steepness to the next
const FADE_MS: f32 = 20.0;

/// One steepness of the curve (`dist`: the plugin's 40 times plus 0.1 of the knob) and, while a fade runs, the weight it
/// had when the newest curve started (its share of the mix is `from` times what is left of the fade)
#[derive(Clone, Copy, Debug)]
struct Curve {
    dist: f32,
    from: f32,
}

/// The steepness curves of a unit, oldest first; the newest is the one the knob is at. A move starts a new curve at
/// weight 0 and fades it in over the fade, while the others fade out in proportion to the mix they had at the move
/// The curves are a fixed array (nothing is allocated while the sound plays): `len` of them are live
#[derive(Clone, Copy, Debug)]
struct Steps {
    curves: [Curve; CURVES],
    len: usize,
    t: f32,
    step: f32,
}

impl Steps {
    fn new(dist: f32, rate: u32) -> Steps {
        let mut curves = [Curve { dist, from: 0.0 }; CURVES];
        curves[0].from = 1.0;
        Steps { curves, len: 1, t: 1.0, step: 1.0 / (FADE_MS * 0.001 * rate as f32) }
    }

    fn live(&self) -> &[Curve] {
        &self.curves[..self.len]
    }

    fn newest(&self) -> f32 {
        self.curves[self.len - 1].dist
    }

    /// The mix of curve `i` now (the newest's share is the fade; the others' are what is left of theirs)
    fn weight(&self, i: usize) -> f32 {
        if i + 1 == self.len { self.t } else { self.curves[i].from * (1.0 - self.t) }
    }

    /// A move: the mix as it is now becomes the old side, and the new curve fades in from nothing
    fn start(&mut self, dist: f32) {
        for i in 0..self.len {
            let w = self.weight(i);
            self.curves[i].from = w;
        }
        self.curves[self.len] = Curve { dist, from: 0.0 };
        self.len += 1;
        self.t = 0.0;
    }

    /// One sample of the fade; once it ends, the older curves are gone. Returns how many were dropped
    fn advance(&mut self) -> usize {
        if self.len < 2 {
            return 0;
        }
        self.t = (self.t + self.step).min(1.0);
        if self.t < 1.0 {
            return 0;
        }
        let dropped = self.len - 1;
        self.curves.copy_within(dropped..self.len, 0);
        self.len = 1;
        self.t = 1.0;
        dropped
    }
}

/// What one side of the signal keeps, for every mode (the modes' memories are all kept, so a mode change carries
/// the sound on): one integrator per steepness curve
#[derive(Clone, Debug, Default)]
struct Side {
    sig: SigMem,
    tube: TubeMem,
    valve: [ValveMem; CURVES],
    rect: RectMem,
}

impl Side {
    fn new(rate: u32, pre: f32, post: f32) -> Side {
        let avg_size = (rate / 9) as usize;
        Side {
            sig: SigMem { pre, post, gliding: false },
            tube: TubeMem::default(),
            valve: [ValveMem::default(); CURVES],
            rect: RectMem {
                avg: vec![0.0; avg_size],
                apos: 0,
                avgs: 0.0,
                avg_sizer: 9.0 / rate as f32,
                lp1: 0.0,
                lp2: 0.0,
            },
        }
    }

    fn reset(&mut self, pre: f32, post: f32) {
        self.sig = SigMem { pre, post, gliding: false };
        self.tube = TubeMem::default();
        self.valve = [ValveMem::default(); CURVES];
        self.rect.avg.fill(0.0);
        self.rect.apos = 0;
        self.rect.avgs = 0.0;
        self.rect.lp1 = 0.0;
        self.rect.lp2 = 0.0;
    }
}

/// What a piece of sound needs from the knobs, worked out once per sample
#[derive(Clone, Copy, Debug)]
struct Piece {
    mode: Mode,
    drive: f32,
    pre: f32,
    post: f32,
    tube: TubeCoef,
    valve_level: f32,
    sag: f32,
}

impl Piece {
    /// One sample of one side through the mode's algorithm; the valve and the rectifier mix their steepness curves by
    /// the weights `ws` (one for each curve, the sum being 1; a single curve is taken as it is)
    fn apply(&self, side: &mut Side, x: f32, curves: &[Curve], ws: &[f32]) -> f32 {
        match self.mode {
            Mode::Overdrive => overdrive(x, self.drive),
            Mode::Sigmoid => sigmoid(&mut side.sig, x, self.pre, self.post),
            Mode::TubeWarmth => tube(&self.tube, &mut side.tube, x),
            Mode::Valve => {
                let mut y = 0.0;
                for (i, c) in curves.iter().enumerate() {
                    let v = valve(&mut side.valve[i], x, self.valve_level, c.dist);
                    y = if curves.len() == 1 { v } else { y + ws[i] * v };
                }
                y
            }
            Mode::ValveRect => {
                let q = rect_bias(&mut side.rect, x, self.sag);
                let mut y = 0.0;
                for (i, c) in curves.iter().enumerate() {
                    let v = rect_curve(x, q, c.dist);
                    y = if curves.len() == 1 { v } else { y + ws[i] * v };
                }
                y
            }
        }
    }
}

/// The sigmoid booster (TAP `tap_sigmoid.c`): the pre gain, the curve in double, the post gain. The gains glide a
/// sample at a time (a one-pole at 0.99) while they are not where they should be, as the C does per block
const INTERP: f32 = 0.99;
const ONE_MINUS_INTERP: f32 = 1.0 - INTERP;

fn sigmoid(m: &mut SigMem, x: f32, pre: f32, post: f32) -> f32 {
    if m.gliding {
        m.pre = m.pre * INTERP + pre * ONE_MINUS_INTERP;
        m.post = m.post * INTERP + post * ONE_MINUS_INTERP;
    }
    let inp = x * m.pre;
    let e = (-5.0 * f64::from(inp)).exp();
    let out = 2.0 / (1.0 + e) - 1.0;
    (out * f64::from(m.post)) as f32
}

/// The TubeWarmth (TAP `tap_tubewarmth.c`): the two halves of the tube's curve, the high-pass on its output
fn tube(c: &TubeCoef, m: &mut TubeMem, x: f32) -> f32 {
    let med = if x >= 0.0 {
        (root(x.mul_add(c.kpa - x, c.ap)) + c.kpb) * c.pwrq
    } else {
        (root((-x).mul_add(c.kna + x, c.an)) + c.knb) * c.pwrq * -1.0
    };
    let mut out = c.srct * (med - m.prev_med + m.prev_out);
    if out < -1.0 {
        out = -1.0;
    }
    m.prev_med = flush(med);
    m.prev_out = flush(out);
    out
}

/// The valve (swh `valve_1209.c`): the level is the bias (`q_p` - 0.999), the steepness the distortion (40 times plus
/// 0.1 of the character); the DC of the curve is taken off by the leaky integrator
fn valve(m: &mut ValveMem, x: f32, q_p: f32, dist: f32) -> f32 {
    let q = q_p - 0.999;
    let fx = if q == 0.0 {
        if x == q { 1.0 / dist } else { x / (1.0 - f_exp_cv(-dist, x)) }
    } else if x == q {
        1.0 / dist + q / (1.0 - f_exp_cv(dist, q))
    } else {
        let a = x - q;
        a / (1.0 - f_exp_cv(-dist, a)) + q / (1.0 - f_exp_cv(dist, q))
    };
    m.otm1 = round_to_zero(0.999f32.mul_add(m.otm1, fx - m.itm1));
    m.itm1 = fx;
    m.otm1
}

/// The rectifier's bias (swh `valve_rect_1405.c`): the peak envelope times the sag, less a slow average of the
/// envelope, clamped to -1..-0.01. The envelope is one for every steepness curve
fn rect_bias(m: &mut RectMem, x: f32, sag: f32) -> f32 {
    let ax = x.abs();
    if ax > m.lp1 {
        m.lp1 = ax;
    } else {
        m.lp1 = 0.9999f32.mul_add(m.lp1, 0.0001 * ax);
    }
    m.avgs -= m.avg[m.apos];
    m.avgs += m.lp1;
    m.avg[m.apos] = m.lp1;
    m.apos += 1;
    m.apos %= m.avg.len();
    m.lp2 = 0.999f32.mul_add(m.lp2, m.avgs * m.avg_sizer * 0.001);
    m.lp1 = flush_denormal(m.lp1);
    m.lp2 = flush_denormal(m.lp2);
    let q = (-m.lp2).mul_add(1.02, m.lp1 * sag) - 1.0;
    if q > -0.01 {
        -0.01
    } else if q < -1.0 {
        -1.0
    } else {
        q
    }
}

/// The rectifier's curve (swh `valve_rect_1405.c`): the valve's curve at this bias and steepness
fn rect_curve(x: f32, q: f32, dist: f32) -> f32 {
    if x == q {
        1.0 / dist + q / (1.0 - f_exp_cv(dist, q))
    } else {
        let a = x - q;
        a / (1.0 - f_exp_cv(-dist, a)) + q / (1.0 - f_exp_cv(dist, q))
    }
}

/// The steepness of a curve from its knob (0 to 1): the plugin's 40 times plus 0.1
fn steep_dist(knob: f32) -> f32 {
    knob * 40.0 + 0.1
}

/// The knob that sets the steepness of the mode's curve: the character for the valve, the distortion for the rectifier
fn steep_knob(mode: Mode) -> usize {
    if mode == Mode::ValveRect { RECT_DISTORTION } else { VALVE_CHARACTER }
}

/// The unit's algorithm: one copy per side, the mode chosen at the build
#[derive(Debug)]
pub struct ValveWarmth {
    knobs: Knobs<9>,
    mode: Mode,
    rate: u32,
    sides: [Side; 2],
    /// The drive and blend the tube's coefficients were made for (the C's `prev_drive` and `prev_blend`)
    tube_set: (f32, f32),
    tube: TubeCoef,
    steps: Steps,
}

impl ValveWarmth {
    fn new(knobs: Knobs<9>, mode: Mode, rate: u32) -> ValveWarmth {
        let pre = db2lin(limit(knobs.get(PRE_GAIN), -90.0, 20.0));
        let post = db2lin(limit(knobs.get(POST_GAIN), -90.0, 20.0));
        let steps = Steps::new(steep_dist(knobs.get(steep_knob(mode))), rate);
        ValveWarmth {
            knobs,
            mode,
            rate,
            sides: [Side::new(rate, pre, post), Side::new(rate, pre, post)],
            tube_set: (-1.0, -11.0),
            tube: TubeCoef::default(),
            steps,
        }
    }

    /// The tube's coefficients for these drive and blend, made again only when they changed
    fn set_tube(&mut self, drive: f32, blend: f32) {
        if (drive, blend) != self.tube_set {
            self.tube = tube_coef(drive, blend, self.rate);
            self.tube_set = (drive, blend);
        }
    }

    /// A move of the steepness starts its curve, unless the curves are full: then it waits for one to end
    fn move_steepness(&mut self, dist: f32) {
        if self.steps.newest() == dist || self.steps.len >= CURVES {
            return;
        }
        self.steps.start(dist);
        for side in &mut self.sides {
            side.valve[self.steps.len - 1] = ValveMem::default();
        }
    }
}

impl Effect for ValveWarmth {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = self.knobs;
        let n = frames.len();
        let pre = db2lin(limit(k.get(PRE_GAIN), -90.0, 20.0));
        let post = db2lin(limit(k.get(POST_GAIN), -90.0, 20.0));
        // the knobs that glide over the piece in which they changed (the sigmoid's gains glide by their own one-pole;
        // the steepness does not glide: it fades between curves, each of which runs at its own steepness)
        let drive = k.ramp(DRIVE);
        let (tube_drive, tube_blend) = (k.ramp(TUBE_DRIVE), k.ramp(TUBE_BLEND));
        let level = k.ramp(VALVE_LEVEL);
        let sag = k.ramp(SAG);
        // the tube's coefficients follow a moving drive or blend sample by sample; standing still, they are made once
        let tube_gliding = tube_drive.from != tube_drive.to || tube_blend.from != tube_blend.to;
        if !tube_gliding {
            self.set_tube(limit(tube_drive.to, 0.1, 10.0), limit(tube_blend.to, -10.0, 10.0));
        }
        for side in &mut self.sides {
            side.sig.gliding = side.sig.pre != pre || side.sig.post != post;
        }
        if matches!(self.mode, Mode::Valve | Mode::ValveRect) {
            self.move_steepness(steep_dist(k.target(steep_knob(self.mode))));
        }
        for (f, frame) in frames.iter_mut().enumerate() {
            let tube = if tube_gliding {
                tube_coef(limit(tube_drive.at(f, n), 0.1, 10.0), limit(tube_blend.at(f, n), -10.0, 10.0), self.rate)
            } else {
                self.tube
            };
            let piece = Piece {
                mode: self.mode,
                drive: drive.at(f, n),
                pre,
                post,
                tube,
                valve_level: level.at(f, n),
                sag: sag.at(f, n),
            };
            let count = self.steps.len;
            let mut ws = [0.0f32; CURVES];
            for (i, w) in ws.iter_mut().enumerate().take(count) {
                *w = self.steps.weight(i);
            }
            for (s, side) in self.sides.iter_mut().enumerate() {
                // a non-finite sample is taken as silence: it must not reach the memories, where it would stay
                let x = if frame[s].is_finite() { frame[s] } else { 0.0 };
                frame[s] = piece.apply(side, x, self.steps.live(), &ws[..count]);
            }
            let len = self.steps.len;
            let dropped = self.steps.advance();
            if dropped > 0 {
                for side in &mut self.sides {
                    side.valve.copy_within(dropped..len, 0);
                }
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        let k = self.knobs;
        let pre = db2lin(limit(k.get(PRE_GAIN), -90.0, 20.0));
        let post = db2lin(limit(k.get(POST_GAIN), -90.0, 20.0));
        for side in &mut self.sides {
            side.reset(pre, post);
        }
        self.steps = Steps::new(steep_dist(k.target(steep_knob(self.mode))), self.rate);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.tube_set = old.tube_set;
        self.tube = old.tube;
        self.knobs.adopt(&old.knobs);
        // the curves go on where they were when the mode is the same kind (the valve's or the rectifier's); otherwise
        // the unit starts its own curve, and the other kind's memories go
        if (self.mode == Mode::ValveRect) == (old.mode == Mode::ValveRect) {
            std::mem::swap(&mut self.steps, &mut old.steps);
        } else {
            self.steps = Steps::new(steep_dist(self.knobs.target(steep_knob(self.mode))), self.rate);
            for side in &mut self.sides {
                side.valve[0] = ValveMem::default();
            }
        }
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(ValveWarmth::new(knobs, mode, rate)))
}

