//! Harmonic Generator: two Chebyshev shapers of the LADSPA sets, ported to Rust as the modes of one unit (a choice
//! field `mode`), each with its own parameters, ranges and defaults as the plugin's own:
//!
//! - `harmonics`: Harmonic generator (swh `harmonic_gen_1220`): ten `h` controls, from the fundamental (`fundamental`)
//!   to the tenth harmonic (`h10`), each -1 to 1. The ten magnitudes are normalised to a sum of 1 (when their absolute
//!   sum is above 1), turned into the polynomial coefficients of the Chebyshev series by the Numerical Recipes
//!   recurrence (`chebpc`), and evaluated on each sample by Horner's rule. The sum is taken again at each piece.
//! - `chebyshev`: Chebyshev distortion (swh `chebstortion_1430`): `distortion` (0 to 3) sets how far the curve goes
//!   from the identity (a fundamental only, `cd_lut[0]`) to the sum of the 1/n harmonics (`cd_lut[1]`), as the signal's
//!   envelope drives it. The envelope follows a peak at 0.9/0.1 and falls at 0.97/0.03; the polynomial is made again
//!   every fifth sample.
//!
//! Both modes end in the same DC blocker (`otm = 0.999 otm + y - itm`), which the odd harmonics need. Each side (a
//! stereo channel, or the two sides of a mono channel) runs its own copy of the algorithm, as the LADSPA plugins do on
//! each mono port. The arithmetic is the plugins' own, in single precision, in the order of the C source.
//!
//! The LADSPA defaults are inert (the fundamental alone is the identity; the distortion at 0 is the identity), so the
//! unit's defaults are musical: the fundamental at 1, the second harmonic at 0.4 and the third at 0.2 (normalised to
//! a sum of 1 in the curve); the distortion at 1. The defaults are blessed in `tests/data/harmonicgen/defaults.json`.
//!
//! Copyright lines of the sources: swh (`harmonic_gen_1220.c`, `chebstortion_1430.c`), "Steve Harris
//! <steve@plugin.org.uk>", GPL. Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The only departures: the plugins' own LADSPA `run_adding` paths are not ported (the rack mixes), and a mode change
//! is a rebuild that adopts the sound of the old one (both modes share one DC blocker and one envelope per side, so a
//! change of mode goes on from where the signal is). Neither original reports latency: this unit reports none.
//!
//! The controls glide: the curve and the distortion move toward their knobs with a one-pole of 2 ms, frame by frame,
//! so a knob turned mid-tone steps nothing (the legacy plugins set them per block). A constant knob is exact from the
//! first piece, so the A/B cases, which hold their controls, prove the same curves.
//!
//! A plain defect of `chebstortion`, fixed: its polynomial is a local of the run, uninitialised when a run starts
//! between two of the fifth samples, so the first samples of such a run read whatever the stack holds. Here the
//! curve is kept across the runs, as the C means it. The A/B references are rendered with runs of a multiple of five
//! frames (see `tests/data/harmonicgen/ab/README`), where the C starts each run on a fresh curve, so they prove the rest.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "harmonicgen";

/// The knobs, in the order of the schema's params: the ten magnitudes of the harmonic mode, then the distortion of
/// the Chebyshev mode
const FUNDAMENTAL: usize = 0;
const DISTORTION: usize = 10;
const KEYS: [&str; 11] = ["fundamental", "h2", "h3", "h4", "h5", "h6", "h7", "h8", "h9", "h10", "distortion"];

/// The number of harmonics of the curve, the fundamental included (the C's `HARMONICS`)
const HARMONICS: usize = 11;

/// The modes, a choice field of the state
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Harmonics,
    Chebyshev,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Harmonics, Mode::Chebyshev];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Harmonics => "harmonics",
            Mode::Chebyshev => "chebyshev",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 2] = ["harmonics", "chebyshev"];
/// The mode a new unit starts in
const DEFAULT_MODE: Mode = Mode::Harmonics;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.harmonicgen.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

/// The defaults: the musical ones of the unit (see the header)
const DEFAULT_MAGS: [f64; 10] = [1.0, 0.4, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const DEFAULT_DISTORTION: f64 = 1.0;

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:harmonicgen", 1);
    for (i, value) in DEFAULT_MAGS.iter().enumerate() {
        schema = schema.param(ParamSpec::new(KEYS[i], -1.0, 1.0, *value));
    }
    vec![schema.param(ParamSpec::new(KEYS[DISTORTION], 0.0, 3.0, DEFAULT_DISTORTION)).field(FieldSpec::choice(
        "mode",
        &MODE_KEYS,
        DEFAULT_MODE.key(),
    ))]
}

/// The TAP-style `LIMIT`: clamps a control to the plugin's range, as a host does
fn limit(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// `chebpc` of the C: the coefficients of the Chebyshev series of the magnitudes `c` (index 0 is the DC, 1 the
/// fundamental, ..., 10 the tenth harmonic), by the recurrence of Numerical Recipes, in single precision
fn chebpc(c: &[f32; HARMONICS]) -> [f32; HARMONICS] {
    let mut d = [0.0f32; HARMONICS];
    let mut dd = [0.0f32; HARMONICS];
    d[0] = c[HARMONICS - 1];
    for j in (1..=HARMONICS - 2).rev() {
        for k in (1..=HARMONICS - j).rev() {
            let sv = d[k];
            d[k] = 2.0 * d[k - 1] - dd[k];
            dd[k] = sv;
        }
        let sv = d[0];
        d[0] = -dd[0] + c[j];
        dd[0] = sv;
    }
    for j in (1..=HARMONICS - 1).rev() {
        d[j] = d[j - 1] - dd[j];
    }
    d[0] = -dd[0] + 0.5 * c[0];
    d
}

/// The polynomial of the harmonic mode: the magnitudes normalised to a sum of 1 (when their absolute sum is more
/// than 1), made into the coefficients of the series
fn harmonic_coefficients(mags: &[f32; 10]) -> [f32; HARMONICS] {
    let mut sum = 0.0f32;
    for m in mags {
        sum += m.abs();
    }
    let fix = if sum < 1.0 { 1.0 } else { 1.0 / sum };
    let mut mag = [0.0f32; HARMONICS];
    for (i, m) in mags.iter().enumerate() {
        mag[i + 1] = m * fix;
    }
    chebpc(&mag)
}

/// The series evaluated by Horner's rule, the C's expression in its own order
fn series(p: &[f32; HARMONICS], x: f32) -> f32 {
    p[0] + (p[1]
        + (p[2] + (p[3] + (p[4] + (p[5] + (p[6] + (p[7] + (p[8] + (p[9] + p[10] * x) * x) * x) * x) * x) * x) * x) * x)
            * x)
        * x
}

/// The DC blocker of both modes (`otm1 = 0.999 otm1 + y - itm1`): the odd harmonics leave a DC offset, taken off here
#[derive(Clone, Copy, Debug, Default)]
struct Dc {
    itm1: f32,
    otm1: f32,
}

impl Dc {
    fn block(&mut self, y: f32) -> f32 {
        self.otm1 = 0.999f32 * self.otm1 + y - self.itm1;
        self.itm1 = y;
        self.otm1
    }
}

/// What one side of the signal keeps, for both modes (their memories are kept, so a mode change carries on)
#[derive(Clone, Copy, Debug, Default)]
struct Side {
    dc: Dc,
    env: f32,
    count: u32,
    /// the Chebyshev curve held between the fifth samples (kept across the pieces: the C keeps it on its stack
    /// only within one run, which reads it uninitialised when a run starts in the middle of a count)
    p: [f32; HARMONICS],
}

/// The Chebyshev distortion's two curves: `cd_lut[0]` the identity and `cd_lut[1]` the sum of the 1/n harmonics
fn cd_lut() -> ([f32; HARMONICS], [f32; HARMONICS]) {
    let mut lo = [0.0f32; HARMONICS];
    let mut hi = [0.0f32; HARMONICS];
    lo[1] = 1.0;
    hi[1] = 1.0;
    for i in 2..HARMONICS {
        hi[i] = 1.0f32 / (i as f32);
    }
    (lo, hi)
}

/// What a piece of sound needs from the knobs, worked out once per piece
#[derive(Clone, Copy, Debug)]
struct Piece {
    mode: Mode,
    coef: [f32; HARMONICS],
    distortion: f32,
    lut: ([f32; HARMONICS], [f32; HARMONICS]),
}

impl Piece {
    /// One sample of one side through the mode's algorithm
    fn apply(&self, side: &mut Side, x: f32) -> f32 {
        match self.mode {
            Mode::Harmonics => {
                let y = series(&self.coef, x);
                side.dc.block(y)
            }
            Mode::Chebyshev => {
                let a = x.abs();
                let env = &mut side.env;
                if a > *env {
                    *env = *env * 0.9f32 + a * 0.1f32;
                } else {
                    *env = *env * 0.97f32 + a * 0.03f32;
                }
                // the curve is made again every fifth sample, from the envelope of that sample (the C's `count`)
                if side.count == 0 {
                    let mut interp = [0.0f32; HARMONICS];
                    for i in 0..HARMONICS {
                        interp[i] =
                            self.lut.0[i] * (1.0f32 - *env * self.distortion) + self.lut.1[i] * *env * self.distortion;
                    }
                    side.p = chebpc(&interp);
                    side.count = 4;
                } else {
                    side.count -= 1;
                }
                let y = series(&side.p, x);
                side.dc.block(y)
            }
        }
    }
}

impl Side {
    fn new() -> Side {
        Side::default()
    }
}

/// The unit's algorithm: one copy per side, the mode chosen at the build
#[derive(Debug)]
pub struct HarmonicGen {
    knobs: Knobs<11>,
    mode: Mode,
    sides: [Side; 2],
    /// the curve and the distortion as they are now, gliding toward the knobs (see `process`)
    cur: [f32; HARMONICS],
    cur_dist: f32,
    /// whether `cur` has been set from the knobs (the first piece sets it, so a unit starts where its knobs are)
    primed: bool,
    /// the one-pole coefficient of the glide, per frame
    alpha: f32,
}

/// The time constant of the glide of the curve and the distortion, seconds (a change is 95 % done after about 6 ms)
const GLIDE_SECONDS: f32 = 0.002;

impl HarmonicGen {
    fn new(knobs: Knobs<11>, mode: Mode, rate: f32) -> HarmonicGen {
        HarmonicGen {
            knobs,
            mode,
            sides: [Side::new(), Side::new()],
            cur: [0.0; HARMONICS],
            cur_dist: 0.0,
            primed: false,
            alpha: 1.0 - (-1.0 / (GLIDE_SECONDS * rate)).exp(),
        }
    }

    /// The curve's coefficients for the knobs as they are
    fn coefficients(&self) -> [f32; HARMONICS] {
        let mut mags = [0.0f32; 10];
        for (i, m) in mags.iter_mut().enumerate() {
            *m = limit(self.knobs.get(FUNDAMENTAL + i), -1.0, 1.0);
        }
        harmonic_coefficients(&mags)
    }
}

impl Effect for HarmonicGen {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // The curve and the distortion glide toward the knobs, frame by frame, over about 10 ms (a one-pole of
        // GLIDE_SECONDS): a knob turned mid-tone steps nothing. The first piece sets them where the knobs are, and
        // a constant knob is therefore exact from the start (the A/B cases hold their controls)
        let target = self.coefficients();
        let target_dist = limit(self.knobs.get(DISTORTION), 0.0, 3.0);
        if !self.primed {
            self.cur = target;
            self.cur_dist = target_dist;
            self.primed = true;
        }
        let lut = cd_lut();
        for frame in frames.iter_mut() {
            for (c, t) in self.cur.iter_mut().zip(&target) {
                *c += (t - *c) * self.alpha;
            }
            self.cur_dist += (target_dist - self.cur_dist) * self.alpha;
            let piece = Piece { mode: self.mode, coef: self.cur, distortion: self.cur_dist, lut };
            for (s, side) in self.sides.iter_mut().enumerate() {
                frame[s] = piece.apply(side, frame[s]);
            }
        }
    }

    fn reset(&mut self) {
        self.sides = [Side::new(), Side::new()];
        self.primed = false;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.sides, &mut old.sides);
        // the curve goes on from where the old unit's glide is
        self.cur = old.cur;
        self.cur_dist = old.cur_dist;
        self.primed = old.primed;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(HarmonicGen::new(knobs, mode, rate)))
}
