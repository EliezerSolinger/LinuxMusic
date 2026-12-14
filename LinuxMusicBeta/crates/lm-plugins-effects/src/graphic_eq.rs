//! Graphic equalizer: 31 bands, a third of an octave apart, on the ISO centres from 20 Hz to 20 kHz, +-12 dB (+-6 dB
//! with the range switch), a high-pass filter, an input level and an EQ IN switch; two channels, each with its own
//! sliders or linked. The classic live-sound and studio rack unit, in the program's own unit.
//!
//! The unit (its rack face: "TARNOW, Graphic Equalizer Model GQ-31", a 2U studio and live box of the late
//! seventies, 31 faders on a black plate) is an analog graphic with a gyrator in each band (docs/rack-sound.md):
//! - the input level, -12 to +12 dB, and an op-amp input stage that clips 20 dB over 0 VU (the knob is in front of
//!   the stage, so it is the way to drive the unit's color);
//! - the box's floor, a hiss at -94 dBFS, added here and not at the output: the gyrators amplify it with the
//!   signal, so a boosted band is a noisier band, as in the real box;
//! - HPF: a 12 dB/octave Butterworth high-pass, 20 to 200 Hz (40 Hz), with its own switch, a 5 ms crossfade;
//! - the 31 bands, written out below;
//! - EQ IN: the relay that takes the 31 bands out of the path (the input stage, the HPF and the output stage stay).
//!   It is a 5 ms crossfade between the filters and the straight signal, and the filters keep running, so engaging
//!   them again does not click;
//! - the op-amp output stage, clipping 20 dB over 0 VU: with a boost the level over it is higher, so a unit with
//!   its bands up clips (softly, then hard) at a lower input than a flat one.
//!
//! The bands: each is a bell of **constant Q** in the sense that counts for a graphic: constant *bandwidth in
//! octaves* (0.67 octave between the half-gain points, Q about 2.1, corrected for the warp of the bilinear transform
//! so the bell is as wide on the digital axis at 16 kHz as at 100 Hz, at any sample rate), whatever the gain. A boost
//! and a cut of the same size are exact inverses (the RBJ peaking section, symmetric in dB), and the bell keeps its
//! width as the slider moves, which is the point of a graphic: the proportional-Q units of the old days narrow their
//! bells for small moves, so a gentle curve needs neighbours moved too. The width is two thirds of an octave, twice
//! the spacing of the sliders, on purpose: the bells overlap enough to blend into one curve (a third of an octave
//! makes a comb, with 2 dB dips between two sliders at the same value, measured) and the solution below takes the
//! overlap's error out. Each band is a section of 64 bits (at 20 Hz a 32-bit section has no room), its centre a
//! little off as the gyrator's parts are (+-1 %, a different set on each channel, seeded). A band at 0 dB is not in
//! the path.
//!
//! **The combining.** Bells in a row add their decibels: the bare cascade of bells set to the sliders makes two
//! neighbours at +12 dB come out at +18.2 dB at their centres (and +18.9 between them), and a smooth curve of
//! sliders about one and a half times what the sliders say. Each real analog graphic has this error (the sliders are
//! a guide); this unit takes it out: the bells' gains are *solved* so the response follows the sliders. The target
//! is the slider's value at each of the 31 centres and the straight line (in dB) between neighbours at two more
//! points in each interval (61 points, the points between counting 0.2 against a centre's 1); the bells' gains are
//! the weighted least-squares fit. The matrix that does it (the fit's pseudo-inverse of how much each bell moves each
//! point, 31 x 91) is made when the unit is built; each time a slider moves, a few steps of the quasi-Newton
//! iteration `a += P (target - response(a))` find the gains (the response is computed from the real sections, so
//! the matrix's linear guess does not stay in the answer), from where the last solution was, to under 0.0001 dB a
//! step. The bells are limited to 30 dB (a zigzag of full sliders, which the sections cannot make: the centres of
//! such a curve come out short). The solution is for the sample rate in use, so the centres are right at 44.1, 48,
//! 96 and 192 kHz alike; bands over 0.46 of the rate (20 kHz at 32 kHz) are out of the path.
//!
//! The solved gains glide (15 ms, 8 samples at a time: no zipper noise, no click on a moved slider).
//!
//! Measured (tests/graphic_eq.rs), the design: for the six smooth curves (a hump, a smile, a plateau, all +12, all
//! -12, a tilt, +-12 dB) the response at the 31 centres is within 0.07 dB of the sliders and between the centres
//! within 0.4 dB of the curve the sliders are points of, at 44.1, 48 and 96 kHz; flat is 0.000 dB. Two neighbours
//! at +12 make +11.8 dB at each centre and +13.0 between them (the bare cascade: +18.2 and +18.9); one slider at
//! +12 is +11.9 dB at its centre and 0.2 dB at its neighbours' centres. Through the whole box (sines at 0 VU, the
//! tolerance of the parts, the stages) a hump of +-12 dB is followed within 0.11 dB at the centres. Latency 7.5
//! samples (reported 8: the two stages; the bells' own delay moves with the sliders). Distortion at 0 VU 0.0001 %;
//! +19 dB over 0 VU the third harmonic is 1.4 %. The floor -94.0 dBFS flat (-82.4 with all bands at +12). The HPF:
//! -3.0 dB at its corner, -12.3 dB an octave under, 0.000 dB at 1 kHz.
//!
//! On a mono channel the unit is one channel: the sliders of the left side serve it ([`Effect::MONO_REST`] sets
//! `link` on).
//!
//! State, version 1: `l20` to `l20000` and `r20` to `r20000` (the slider positions of the left and right channel,
//! -12 to +12, 0: the position on the plate's +-12 scale; with `range` at +-6 the gain is half the position),
//! `range` (switch: off +-12, on +-6), `hpf_on` (switch, off), `hpf` (20-200 Hz, 40), `input` (-12 to +12 dB, 0),
//! `eq_in` (switch, on), `link` (switch, on: the right channel takes the left's sliders), `ch` (switch, off: which
//! channel the face's sliders edit: off left, on right; the sound does not read it). The window's live frame: the
//! peak of each side at the input (after the INPUT level) and at the output, linear, four little-endian `f32`.

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, Stage, db};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, raise_peaks, starts_cell};

pub const ID: &str = "graphiceq";

/// The number of bands
pub const BANDS: usize = 31;
/// The ISO centres (Hz)
pub const CENTRES: [f64; BANDS] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0,
    1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10_000.0, 12_500.0, 16_000.0,
    20_000.0,
];
/// The keys of the left channel's sliders and of the right's
pub const LEFT: [&str; BANDS] = [
    "l20", "l25", "l31", "l40", "l50", "l63", "l80", "l100", "l125", "l160", "l200", "l250", "l315", "l400", "l500",
    "l630", "l800", "l1000", "l1250", "l1600", "l2000", "l2500", "l3150", "l4000", "l5000", "l6300", "l8000", "l10000",
    "l12500", "l16000", "l20000",
];
pub const RIGHT: [&str; BANDS] = [
    "r20", "r25", "r31", "r40", "r50", "r63", "r80", "r100", "r125", "r160", "r200", "r250", "r315", "r400", "r500",
    "r630", "r800", "r1000", "r1250", "r1600", "r2000", "r2500", "r3150", "r4000", "r5000", "r6300", "r8000", "r10000",
    "r12500", "r16000", "r20000",
];
const N: usize = 2 * BANDS + 7;
const RANGE: usize = 2 * BANDS;
const HPF_ON: usize = RANGE + 1;
const HPF: usize = RANGE + 2;
const INPUT: usize = RANGE + 3;
const EQ_IN: usize = RANGE + 4;
const LINK: usize = RANGE + 5;
const KEYS: [&str; N] = {
    let mut keys = [""; N];
    let mut i = 0;
    while i < BANDS {
        keys[i] = LEFT[i];
        keys[BANDS + i] = RIGHT[i];
        i += 1;
    }
    keys[RANGE] = "range";
    keys[HPF_ON] = "hpf_on";
    keys[HPF] = "hpf";
    keys[INPUT] = "input";
    keys[EQ_IN] = "eq_in";
    keys[LINK] = "link";
    keys[RANGE + 6] = "ch";
    keys
};

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.graphiceq.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:graphiceq", 1);
    for key in LEFT.iter().chain(RIGHT.iter()) {
        s = s.param(ParamSpec::new(key, -12.0, 12.0, 0.0).unit("dB"));
    }
    vec![
        s.param(ParamSpec::new("range", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("hpf_on", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("hpf", 20.0, 200.0, 40.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("input", -12.0, 12.0, 0.0).unit("dB"))
            .param(ParamSpec::new("eq_in", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("link", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("ch", 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// The width of every bell between its half-gain points, in octaves (so it is the same on the digital axis at
/// every frequency and rate)
pub const WIDTH: f64 = 0.67;
/// The most a bell is given (dB): the solution is held to it
const MAX_BELL: f64 = 30.0;
/// The bands over this part of the rate are out of the path
const TOP: f64 = 0.46;
const HISS: f32 = -94.0;
/// The samples between two updates of the gliding sections
const STEP: u32 = 8;
const GLIDE_MS: f64 = 15.0;
const FADE_MS: f64 = 5.0;
/// The gyrators' centres are off by up to this much (a fraction)
const TOLERANCE: f64 = 0.01;

type Coef = [f64; 5];

/// A bell of constant Q at `w0` radians, `gain` dB: `[b0, b1, b2, a1, a2]` (the section of the RBJ cookbook)
fn bell(w0: f64, gain: f64) -> Coef {
    let a = 10f64.powf(gain / 40.0);
    let (s, c) = w0.sin_cos();
    let alpha = s * (std::f64::consts::LN_2 / 2.0 * WIDTH * w0 / s).sinh();
    let a0 = 1.0 + alpha / a;
    [(1.0 + alpha * a) / a0, -2.0 * c / a0, (1.0 - alpha * a) / a0, -2.0 * c / a0, (1.0 - alpha / a) / a0]
}

/// The section's response in dB at the frequency whose cosines of w and 2w are `c1` and `c2`
fn level(k: &Coef, c1: f64, c2: f64) -> f64 {
    let num = k[0] * k[0] + k[1] * k[1] + k[2] * k[2] + 2.0 * (k[0] * k[1] + k[1] * k[2]) * c1 + 2.0 * k[0] * k[2] * c2;
    let den = 1.0 + k[3] * k[3] + k[4] * k[4] + 2.0 * (k[3] + k[3] * k[4]) * c1 + 2.0 * k[4] * c2;
    10.0 * (num / den).max(1e-30).log10()
}

/// The points the bells are fitted at: the 31 centres, then two points in each of the 30 intervals (a third and
/// two thirds of the way, in octaves)
const ROWS: usize = BANDS + 2 * (BANDS - 1);
/// How much a point between the centres counts against a centre in the fit
const BETWEEN: f64 = 0.2;

/// What the combining of the bells is solved with, for one sample rate: where the points are, which bands are in
/// the path, and the matrix that turns the error at the points into the bells' gains (the least-squares inverse of
/// how much each bell moves each point)
#[derive(Debug)]
pub struct Design {
    rate: f64,
    w: [f64; BANDS],
    c1: [f64; ROWS],
    c2: [f64; ROWS],
    /// Whether the point is fitted (every band it depends on is in the path)
    used: [bool; ROWS],
    active: [bool; BANDS],
    step: Box<[[f64; ROWS]; BANDS]>,
}

impl Design {
    pub fn new(rate: f64) -> Self {
        let mut d = Design {
            rate,
            w: [0.0; BANDS],
            c1: [0.0; ROWS],
            c2: [0.0; ROWS],
            used: [false; ROWS],
            active: [false; BANDS],
            step: Box::new([[0.0; ROWS]; BANDS]),
        };
        let mut weight = [0.0f64; ROWS];
        for k in 0..BANDS {
            d.w[k] = std::f64::consts::TAU * CENTRES[k] / rate;
            d.active[k] = CENTRES[k] < TOP * rate;
        }
        for r in 0..ROWS {
            let (hz, top) = Self::point(r);
            let w = std::f64::consts::TAU * hz / rate;
            d.c1[r] = w.cos();
            d.c2[r] = (2.0 * w).cos();
            d.used[r] = d.active[top];
            weight[r] = if !d.used[r] {
                0.0
            } else if r < BANDS {
                1.0
            } else {
                BETWEEN
            };
        }
        // M[r][k]: what the bell k (8 dB) does at the point r, per dB
        let mut m = Box::new([[0.0f64; BANDS]; ROWS]);
        for k in (0..BANDS).filter(|k| d.active[*k]) {
            let coef = bell(d.w[k], 8.0);
            for r in 0..ROWS {
                m[r][k] = level(&coef, d.c1[r], d.c2[r]) / 8.0;
            }
        }
        // the normal equations (M' W M + a trace of ridge, so a band out of the path leaves it whole), inverted
        let mut n = [[0.0f64; BANDS]; BANDS];
        for i in 0..BANDS {
            for j in 0..BANDS {
                n[i][j] = (0..ROWS).map(|r| m[r][i] * weight[r] * m[r][j]).sum::<f64>();
            }
            n[i][i] += 1e-6;
        }
        let inverse = invert(n);
        for k in 0..BANDS {
            for r in 0..ROWS {
                d.step[k][r] = (0..BANDS).map(|i| inverse[k][i] * m[r][i] * weight[r]).sum();
            }
        }
        d
    }

    /// The frequency of point `r` and the band at its top (the one that must be in the path for it to count)
    fn point(r: usize) -> (f64, usize) {
        if r < BANDS {
            return (CENTRES[r], r);
        }
        let (i, t) = ((r - BANDS) / 2, if (r - BANDS) % 2 == 0 { 1.0 / 3.0 } else { 2.0 / 3.0 });
        (CENTRES[i] * (CENTRES[i + 1] / CENTRES[i]).powf(t), i + 1)
    }

    /// What the sliders ask of the response at each point: the slider's value at a centre, the straight line (in dB)
    /// between the two sliders' values in the intervals
    fn targets(g: &[f64; BANDS]) -> [f64; ROWS] {
        let mut t = [0.0; ROWS];
        t[..BANDS].copy_from_slice(g);
        for i in 0..BANDS - 1 {
            t[BANDS + 2 * i] = g[i] + (g[i + 1] - g[i]) / 3.0;
            t[BANDS + 2 * i + 1] = g[i] + (g[i + 1] - g[i]) * 2.0 / 3.0;
        }
        t
    }

    /// The response in dB at every point of the bells `a` (dB each)
    fn rows(&self, a: &[f64; BANDS]) -> [f64; ROWS] {
        let mut out = [0.0; ROWS];
        for k in 0..BANDS {
            if !self.active[k] || a[k] == 0.0 {
                continue;
            }
            let coef = bell(self.w[k], a[k]);
            for r in 0..ROWS {
                out[r] += level(&coef, self.c1[r], self.c2[r]);
            }
        }
        out
    }

    /// The bells' gains (dB) for sliders of `g` dB, starting from `a` (the last solution, or anything): the
    /// iteration, until the points are within 0.001 dB of the fit's last step or 20 steps are done
    pub fn solve(&self, g: &[f64; BANDS], a: &mut [f64; BANDS]) {
        self.solve_steps(g, a, 20);
    }

    /// At most `steps` steps of [`Design::solve`]; whether it is done (the unit calls this with 1 on each piece
    /// until it is, so a move of every slider at once is spread over a few pieces, under the 15 ms glide)
    pub fn solve_steps(&self, g: &[f64; BANDS], a: &mut [f64; BANDS], steps: usize) -> bool {
        if g.iter().all(|v| *v == 0.0) {
            *a = [0.0; BANDS];
            return true;
        }
        for k in 0..BANDS {
            if !self.active[k] || !a[k].is_finite() {
                a[k] = 0.0;
            }
        }
        let target = Self::targets(g);
        let mut done = false;
        for _ in 0..steps {
            let now = self.rows(a);
            let mut err = [0.0; ROWS];
            for r in 0..ROWS {
                err[r] = if self.used[r] { target[r] - now[r] } else { 0.0 };
            }
            let mut biggest = 0.0f64;
            for k in 0..BANDS {
                let step: f64 = (0..ROWS).map(|r| self.step[k][r] * err[r]).sum();
                biggest = biggest.max(step.abs());
                a[k] = if self.active[k] { (a[k] + step).clamp(-MAX_BELL, MAX_BELL) } else { 0.0 };
            }
            if biggest < 1e-4 {
                done = true;
                break;
            }
        }
        for v in a.iter_mut() {
            if v.abs() < 1e-3 {
                *v = 0.0;
            }
        }
        done
    }

    /// The response in dB at `hz` of the unit with sliders `g` (dB at the centres, already scaled by the range), as
    /// designed (no tolerance): what the tests and the face's curve read
    pub fn response_db(&self, g: &[f64; BANDS], hz: f64) -> f64 {
        let mut a = *g;
        self.solve(g, &mut a);
        let w = std::f64::consts::TAU * hz / self.rate;
        let (c1, c2) = (w.cos(), (2.0 * w).cos());
        (0..BANDS).filter(|k| self.active[*k] && a[*k] != 0.0).map(|k| level(&bell(self.w[k], a[k]), c1, c2)).sum()
    }

    /// The response in dB at `hz` of the bare cascade, the bells set to the sliders as they are (what a graphic
    /// without the solution does)
    pub fn bare_db(&self, g: &[f64; BANDS], hz: f64) -> f64 {
        let w = std::f64::consts::TAU * hz / self.rate;
        let (c1, c2) = (w.cos(), (2.0 * w).cos());
        (0..BANDS).filter(|k| self.active[*k] && g[*k] != 0.0).map(|k| level(&bell(self.w[k], g[k]), c1, c2)).sum()
    }
}

/// The inverse of a matrix, by Gauss-Jordan with a pivot (the matrix of the bells is diagonally strong: it always
/// has one)
fn invert(mut m: [[f64; BANDS]; BANDS]) -> [[f64; BANDS]; BANDS] {
    let mut inv = [[0.0f64; BANDS]; BANDS];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for col in 0..BANDS {
        let pivot = (col..BANDS).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs())).unwrap_or(col);
        m.swap(col, pivot);
        inv.swap(col, pivot);
        let p = m[col][col];
        if p.abs() < 1e-12 {
            continue;
        }
        for j in 0..BANDS {
            m[col][j] /= p;
            inv[col][j] /= p;
        }
        for row in 0..BANDS {
            if row != col {
                let f = m[row][col];
                if f != 0.0 {
                    for j in 0..BANDS {
                        m[row][j] -= f * m[col][j];
                        inv[row][j] -= f * inv[col][j];
                    }
                }
            }
        }
    }
    inv
}

/// A section, transposed direct form II, in 64 bits
#[derive(Clone, Copy, Default)]
struct Section {
    k: Coef,
    z: [f64; 2],
}

impl Section {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.k[0] * x + self.z[0];
        self.z[0] = self.k[1] * x - self.k[3] * y + self.z[1];
        self.z[1] = self.k[2] * x - self.k[4] * y;
        y
    }
}

/// One channel's 31 bands: the gains they are solved to, the gains they are at, and their sections
struct Bank {
    /// The centres' tolerances (a factor)
    off: [f64; BANDS],
    target: [f64; BANDS],
    now: [f64; BANDS],
    /// What the sections were last set at
    set: [f64; BANDS],
    sections: [Section; BANDS],
}

impl Bank {
    fn new(seed: u64) -> Self {
        let mut s = seed;
        let mut off = [1.0; BANDS];
        for o in &mut off {
            s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            *o = 1.0 + TOLERANCE * ((s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0);
        }
        let mut bank = Bank {
            off,
            target: [0.0; BANDS],
            now: [0.0; BANDS],
            set: [0.0; BANDS],
            sections: [Section::default(); BANDS],
        };
        for k in 0..BANDS {
            bank.sections[k].k = [1.0, 0.0, 0.0, 0.0, 0.0];
        }
        bank
    }

    /// Glides the bells toward the solution by `fraction` and sets the sections that moved
    fn glide(&mut self, design: &Design, fraction: f64) {
        for k in 0..BANDS {
            if !design.active[k] || self.now[k] == self.target[k] {
                continue;
            }
            let mut v = self.now[k] + (self.target[k] - self.now[k]) * fraction;
            if (v - self.target[k]).abs() < 1e-4 {
                v = self.target[k];
            }
            self.now[k] = v;
            if v == 0.0 {
                self.sections[k].z = [0.0; 2];
                self.sections[k].k = [1.0, 0.0, 0.0, 0.0, 0.0];
                self.set[k] = 0.0;
            } else {
                self.sections[k].k = bell(design.w[k] * self.off[k], v);
                self.set[k] = v;
            }
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let mut y = x;
        for k in 0..BANDS {
            if self.now[k] != 0.0 {
                y = self.sections[k].run(y);
            }
        }
        y
    }

    fn clear(&mut self) {
        for s in &mut self.sections {
            s.z = [0.0; 2];
        }
    }

    /// Flushes what has decayed to nothing
    fn flush(&mut self) {
        for s in &mut self.sections {
            for z in &mut s.z {
                if z.abs() < 1e-25 {
                    *z = 0.0;
                }
            }
        }
    }
}

/// A 12 dB/octave Butterworth high-pass, one side
#[derive(Clone, Copy, Default)]
struct HighPass {
    s: Section,
}

impl HighPass {
    fn tune(&mut self, hz: f64, rate: f64) {
        let w = std::f64::consts::TAU * (hz / rate).clamp(1e-4, 0.45);
        let alpha = w.sin() / std::f64::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.s.k = [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0, -2.0 * c / a0, (1.0 - alpha) / a0];
    }
}

struct GraphicEq {
    knobs: Knobs<N>,
    rate: f32,
    design: Design,
    banks: [Bank; 2],
    /// The sliders (dB, scaled) the banks were last solved for
    solved: [[f64; BANDS]; 2],
    /// Whether each bank's solution has reached its sliders
    done: [bool; 2],
    input: Stage,
    output: Stage,
    hiss: Hiss,
    in_gain: f32,
    hpf: [HighPass; 2],
    hpf_hz: f64,
    hpf_set: f64,
    hpf_mix: f32,
    eq_mix: f32,
    phase: u32,
    peaks: [f32; 4],
}

impl GraphicEq {
    fn new(knobs: Knobs<N>, rate: f32, seed: u64) -> Self {
        let hpf_hz = f64::from(knobs.get(HPF));
        let mut eq = Self {
            rate,
            design: Design::new(f64::from(rate)),
            banks: [Bank::new(seed), Bank::new(seed ^ 0x9e37_79b9_7f4a_7c15)],
            solved: [[0.0; BANDS]; 2],
            done: [false; 2],
            input: Stage::new(Colour::OpAmp, 20.0, rate),
            output: Stage::new(Colour::OpAmp, 20.0, rate),
            hiss: Hiss::new(seed ^ 0x5bd1_e995),
            in_gain: db(knobs.get(INPUT)),
            hpf: [HighPass::default(); 2],
            hpf_hz,
            hpf_set: hpf_hz,
            hpf_mix: if knobs.on(HPF_ON) { 1.0 } else { 0.0 },
            eq_mix: if knobs.on(EQ_IN) { 1.0 } else { 0.0 },
            phase: 0,
            peaks: [0.0; 4],
            knobs,
        };
        let hz = eq.hpf_hz;
        eq.hpf.iter_mut().for_each(|h| h.tune(hz, f64::from(rate)));
        eq.resolve(true);
        // (the unit comes up at its settings, not gliding to them)
        for b in &mut eq.banks {
            b.glide(&eq.design, 1.0);
        }
        eq
    }

    /// The sliders of a channel in dB, with the range switch's scale
    fn sliders(&self, right: bool) -> [f64; BANDS] {
        let linked = self.knobs.on(LINK);
        let base = if right && !linked { BANDS } else { 0 };
        let scale = if self.knobs.on(RANGE) { 0.5 } else { 1.0 };
        let mut g = [0.0; BANDS];
        for (k, v) in g.iter_mut().enumerate() {
            *v = f64::from(self.knobs.get(base + k).clamp(-12.0, 12.0)) * scale;
        }
        g
    }

    /// Solves the bells again for the sliders that changed, one step a piece (`all`: for both, to the end)
    fn resolve(&mut self, all: bool) {
        for ch in 0..2 {
            let g = self.sliders(ch == 1);
            if all || g != self.solved[ch] {
                self.solved[ch] = g;
                self.done[ch] = false;
            }
            if !self.done[ch] {
                let mut a = self.banks[ch].target;
                self.done[ch] = self.design.solve_steps(&g, &mut a, if all { 40 } else { 1 });
                self.banks[ch].target = a;
            }
        }
    }
}

impl Effect for GraphicEq {
    const MONO_REST: &'static [(usize, f32)] = &[(LINK, 1.0)];

    /// The unit's own delay: its two oversampled stages and the bells' group delay in the low middle of the band
    /// (measured, flat sliders: the stages'; tests/latency_probe)
    fn latency(&self) -> u32 {
        8
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // (one solver step per grid cell, not per piece: the host's blocks end where they like)
        if starts_cell() {
            self.resolve(false);
        }
        let rate = f64::from(self.rate);
        let per = |ms: f64, n: f64| 1.0 - (-n / (ms * 0.001 * rate)).exp();
        let glide = per(GLIDE_MS, f64::from(STEP));
        let fade = per(FADE_MS, 1.0) as f32;
        let (hpf_target, eq_target) =
            (f32::from(u8::from(self.knobs.on(HPF_ON))), f32::from(u8::from(self.knobs.on(EQ_IN))));
        let hpf_goal = f64::from(self.knobs.get(HPF)).clamp(20.0, 200.0);
        let gain_goal = db(self.knobs.get(INPUT).clamp(-12.0, 12.0));
        let gain_step = per(5.0, 1.0) as f32;

        // the input level, then the stage, then the floor (which the bands will amplify with the rest)
        for f in frames.iter_mut() {
            self.in_gain += (gain_goal - self.in_gain) * gain_step;
            f[0] *= self.in_gain;
            f[1] *= self.in_gain;
        }
        raise_peaks_pair(&mut self.peaks, frames, 0);
        self.input.process(frames, 1.0);
        self.hiss.add(frames, HISS);

        for f in frames.iter_mut() {
            if self.phase % STEP == 0 {
                self.banks[0].glide(&self.design, glide);
                self.banks[1].glide(&self.design, glide);
                if (self.hpf_hz - hpf_goal).abs() > 1e-6 {
                    self.hpf_hz += (hpf_goal - self.hpf_hz) * per(10.0, f64::from(STEP));
                    if (self.hpf_hz - hpf_goal).abs() < 1e-4 {
                        self.hpf_hz = hpf_goal;
                    }
                }
                if self.hpf_hz != self.hpf_set {
                    self.hpf_set = self.hpf_hz;
                    let hz = self.hpf_hz;
                    self.hpf.iter_mut().for_each(|h| h.tune(hz, rate));
                }
                if self.phase % (STEP * 512) == 0 {
                    self.banks.iter_mut().for_each(Bank::flush);
                }
            }
            self.phase = self.phase.wrapping_add(1);
            self.hpf_mix += (hpf_target - self.hpf_mix) * fade;
            if (self.hpf_mix - hpf_target).abs() < 1e-5 {
                self.hpf_mix = hpf_target;
            }
            self.eq_mix += (eq_target - self.eq_mix) * fade;
            if (self.eq_mix - eq_target).abs() < 1e-5 {
                self.eq_mix = eq_target;
            }
            for ch in 0..2 {
                let x = f64::from(f[ch]);
                let filtered = self.hpf[ch].s.run(x);
                // (the filter keeps running: switching it on does not start it from nothing)
                let x = x + (filtered - x) * f64::from(self.hpf_mix);
                let wet = self.banks[ch].run(x);
                f[ch] = (x + (wet - x) * f64::from(self.eq_mix)) as f32;
            }
        }
        self.output.process(frames, 1.0);
        raise_peaks_pair(&mut self.peaks, frames, 2);
    }

    fn reset(&mut self) {
        self.input.reset();
        self.output.reset();
        self.banks.iter_mut().for_each(Bank::clear);
        self.hpf.iter_mut().for_each(|h| h.s.z = [0.0; 2]);
        self.peaks = [0.0; 4];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        // the bells go on from where they were gliding, with the new sliders' solution as their goal
        for (new, old) in self.banks.iter_mut().zip(old.banks.iter_mut()) {
            new.now = old.now;
            new.set = old.set;
            new.sections = old.sections;
            new.off = old.off;
        }
        self.hpf = old.hpf;
        self.hpf_hz = old.hpf_hz;
        self.hpf_set = old.hpf_set;
        self.hpf_mix = old.hpf_mix;
        self.eq_mix = old.eq_mix;
        self.in_gain = old.in_gain;
        self.phase = old.phase;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.peaks);
        self.peaks = [0.0; 4];
    }
}

/// The peaks of `frames` into `peaks[at..at + 2]`
fn raise_peaks_pair(peaks: &mut [f32; 4], frames: &[[f32; 2]], at: usize) {
    let mut pair = [peaks[at], peaks[at + 1]];
    raise_peaks(&mut pair, frames);
    peaks[at] = pair[0];
    peaks[at + 1] = pair[1];
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x6a31_0e0d_0001u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(GraphicEq::new(knobs, rate, seed))
    })
}
