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
//! The only departures: the plugins' own LADSPA `run_adding` paths are not ported (the rack mixes), and a mode change
//! is a rebuild that adopts the sound of the old one (all five modes' memories are kept, so a change of mode goes on
//! from where the signal is). None of the originals reports latency: this unit reports none.
//!
//! Copyright lines of the sources: swh (`valve_1209.c`, `valve_rect_1405.c`, `foverdrive_1196.c`), "Steve Harris
//! <steve@plugin.org.uk>", GPL; TAP (`tap_sigmoid.c`, `tap_tubewarmth.c`), "Copyright (C) 2004 Tom Szilagyi", GPL
//! version 2 or later. Ported to Rust; distributed under the program's GPL-2.0-or-later.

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

/// The valve's memories (swh `valve_1209.c`)
#[derive(Clone, Copy, Debug, Default)]
struct ValveMem {
    itm1: f32,
    otm1: f32,
}

/// The rectifier's memories (swh `valve_rect_1405.c`): the averaging ring of a ninth of a second and its sum
#[derive(Clone, Debug, Default)]
struct RectMem {
    avg: Vec<f32>,
    apos: usize,
    avgs: f32,
    avg_sizer: f32,
    lp1: f32,
    lp2: f32,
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

/// What one side of the signal keeps, for every mode (the modes' memories are all kept, so a mode change carries
/// the sound on)
#[derive(Clone, Debug, Default)]
struct Side {
    sig: SigMem,
    tube: TubeMem,
    valve: ValveMem,
    rect: RectMem,
}

impl Side {
    fn new(rate: u32, pre: f32, post: f32) -> Side {
        let avg_size = (rate / 9) as usize;
        Side {
            sig: SigMem { pre, post, gliding: false },
            tube: TubeMem::default(),
            valve: ValveMem::default(),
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
        self.valve = ValveMem::default();
        self.rect.avg.fill(0.0);
        self.rect.apos = 0;
        self.rect.avgs = 0.0;
        self.rect.lp1 = 0.0;
        self.rect.lp2 = 0.0;
    }
}

/// What a piece of sound needs from the knobs, worked out once per piece
#[derive(Clone, Copy, Debug)]
struct Piece {
    mode: Mode,
    drive: f32,
    pre: f32,
    post: f32,
    tube: TubeCoef,
    valve_level: f32,
    valve_character: f32,
    sag: f32,
    rect_distortion: f32,
}

impl Piece {
    /// One sample of one side through the mode's algorithm
    fn apply(&self, side: &mut Side, x: f32) -> f32 {
        match self.mode {
            Mode::Overdrive => overdrive(x, self.drive),
            Mode::Sigmoid => sigmoid(&mut side.sig, x, self.pre, self.post),
            Mode::TubeWarmth => tube(&self.tube, &mut side.tube, x),
            Mode::Valve => valve(&mut side.valve, x, self.valve_level, self.valve_character),
            Mode::ValveRect => rectifier(&mut side.rect, x, self.sag, self.rect_distortion),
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

/// The valve (swh `valve_1209.c`): the level is the bias (`q_p` - 0.999), the character the distortion (40 times
/// plus 0.1 in the curve's steepness); the DC of the curve is taken off by the leaky integrator
fn valve(m: &mut ValveMem, x: f32, q_p: f32, dist_p: f32) -> f32 {
    let q = q_p - 0.999;
    let dist = dist_p * 40.0 + 0.1;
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

/// The valve rectifier (swh `valve_rect_1405.c`): the bias is the peak envelope times the sag, less a slow average
/// of the envelope, clamped to -1..-0.01, then the same curve as the valve
fn rectifier(m: &mut RectMem, x: f32, sag: f32, dist_p: f32) -> f32 {
    let dist = dist_p * 40.0 + 0.1;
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
    let mut q = (-m.lp2).mul_add(1.02, m.lp1 * sag) - 1.0;
    if q > -0.01 {
        q = -0.01;
    } else if q < -1.0 {
        q = -1.0;
    }
    if x == q {
        1.0 / dist + q / (1.0 - f_exp_cv(dist, q))
    } else {
        let a = x - q;
        a / (1.0 - f_exp_cv(-dist, a)) + q / (1.0 - f_exp_cv(dist, q))
    }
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
}

impl ValveWarmth {
    fn new(knobs: Knobs<9>, mode: Mode, rate: u32) -> ValveWarmth {
        let pre = db2lin(limit(knobs.get(PRE_GAIN), -90.0, 20.0));
        let post = db2lin(limit(knobs.get(POST_GAIN), -90.0, 20.0));
        ValveWarmth {
            knobs,
            mode,
            rate,
            sides: [Side::new(rate, pre, post), Side::new(rate, pre, post)],
            tube_set: (-1.0, -11.0),
            tube: TubeCoef::default(),
        }
    }
}

impl Effect for ValveWarmth {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = self.knobs;
        let pre = db2lin(limit(k.get(PRE_GAIN), -90.0, 20.0));
        let post = db2lin(limit(k.get(POST_GAIN), -90.0, 20.0));
        let tube_drive = limit(k.get(TUBE_DRIVE), 0.1, 10.0);
        let tube_blend = limit(k.get(TUBE_BLEND), -10.0, 10.0);
        if (tube_drive, tube_blend) != self.tube_set {
            self.tube = tube_coef(tube_drive, tube_blend, self.rate);
            self.tube_set = (tube_drive, tube_blend);
        }
        let piece = Piece {
            mode: self.mode,
            drive: k.get(DRIVE),
            pre,
            post,
            tube: self.tube,
            valve_level: k.get(VALVE_LEVEL),
            valve_character: k.get(VALVE_CHARACTER),
            sag: k.get(SAG),
            rect_distortion: k.get(RECT_DISTORTION),
        };
        for side in &mut self.sides {
            side.sig.gliding = side.sig.pre != pre || side.sig.post != post;
        }
        for frame in frames.iter_mut() {
            for (s, side) in self.sides.iter_mut().enumerate() {
                frame[s] = piece.apply(side, frame[s]);
            }
        }
    }

    fn reset(&mut self) {
        let k = self.knobs;
        let pre = db2lin(limit(k.get(PRE_GAIN), -90.0, 20.0));
        let post = db2lin(limit(k.get(POST_GAIN), -90.0, 20.0));
        for side in &mut self.sides {
            side.reset(pre, post);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.tube_set = old.tube_set;
        self.tube = old.tube;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?;
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(ValveWarmth::new(knobs, mode, rate)))
}
