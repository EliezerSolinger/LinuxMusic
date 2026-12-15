//! Frequency-dependent loss for a string loop, fitted to a `T60(f)` target (docs 4.4).
//!
//! The loop filter is a gain `g` times a cascade of [`LOSS_SECTIONS`] second-order sections,
//! `H(z) = g prod_i N_i(z) / D_i(z)` with `N = 1 + n1 z^-1 + n2 z^-2` and `D = 1 + d1 z^-1 + d2 z^-2`. Every root of
//! every `N` and `D` lies inside the unit circle (minimum phase; stable poles), so the coefficients are parametrised
//! by the triangle `|d1| < 1 + d2`, `|d2| < 1` (and likewise for `n`) and cannot leave it. Two sections give four poles
//! and four zeros: enough shape to follow a loss that rises with frequency and bends (the one-pole pair of the earlier
//! design could not).
//!
//! Fit: every partial goes round the loop once per period of the fundamental (a partial whose group delay differs
//! takes its own trip, see `waveguide`), so a partial with a `T60_k` loses `exp(-6.9078 / (T60_k f_1))` per pass. The
//! loss in nepers of the filter at each partial is fitted to the asked loss by weighted least squares on the relative
//! error (the relative error of the T60), with Levenberg-Marquardt over the eight coefficients and the gain. The start
//! is the best pair of one-poles (the weighted fit of the earlier design, Valimaki and Tolonen, JAES 46(9), 1998; the
//! weighted form of Bank and Valimaki, IEEE SPL 10(1), 2003), so the fit never does worse than the one-poles did.
//!
//! Passivity: `|H(w)| <= exp(-PASSIVE_MARGIN)` at every frequency. The gain is set from the peak of the cascade's
//! magnitude (found on a grid and refined), so no partial can gain energy whatever the coefficients. Phase: the phase
//! delay of the filter at the fundamental is bounded (the loop length takes it, and the bound keeps the loop's
//! dispersion design possible); a fit that breaks the bound falls back to the one-poles, which respect it.
//!
//! Numerics: designed in `f64`, rounded once to `f32` for the runtime filter (transposed direct form II, the gain
//! glides); the DC gain is kept below 1 after the rounding (a gain `g` closer to 1 than `2^-20` cannot be resolved in
//! `f32`, so `1 - g` is floored there).

use crate::numeric::flush;
use core::f64::consts::PI;

/// `ln(1000)`: 60 dB as a natural-log amplitude ratio.
pub const LN_1000: f64 = 6.907_755_278_982_137;

/// Smallest `1 - g` the loop gain may have (what `f32` can hold: 2^-20).
pub const MIN_LOSS: f64 = 1.0 / 1_048_576.0;

/// Most points of a [`T60Curve`].
pub const T60_POINTS: usize = 8;

/// `T60(f)` as up to 8 points `(Hz, seconds)`, ascending in Hz; log-log interpolation between them and flat
/// beyond the ends. Plain `Copy` data, `const`-constructible for preset constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct T60Curve {
    hz: [f32; T60_POINTS],
    s: [f32; T60_POINTS],
    n: u8,
    /// The loss law above the curve's data (see [`DEFAULT_HF_B3`]).
    hf_b3: f32,
}

/// Frequency-dependent growth of the decay rate above the curve's data: `sigma = 1/tau = b1 + b3 omega^2`, `sigma` in 1/s
/// and `omega` in rad/s, the law of Chaigne and Askenfelt's damped stiff-string equation: the two odd-order time
/// derivatives of their Eq. (1) "simulate a frequency-dependent decay rate of the form `sigma = 1/tau = b1 + b3 omega^2`"
/// (Eq. 3; A. Chaigne and A. Askenfelt, "Numerical simulations of piano strings. I", JASA 95(2), 1112-1118, 1994, p.
/// 1113, which also says the law is "only a fair approximation" and that the constants came from experimental values
/// by curve fitting). The numerical `b1`, `b3` of piano strings are in their Part II (JASA 95(3), 1631-1640, 1994),
/// which could not be fetched here. This code carries `b3 = 6.25e-9 s` from an earlier reading of it for a steel
/// string **[not re-checked; no measurement of a wound or flat bass string was found in any source reached (the
/// fetched part of the literature: Chaigne and Askenfelt Part I; Valette and Cuesta; Bank and Valimaki give the law and
/// the filter design, not bass-string values): a `StringSet` carries its own value (`hf_b3`) and until one is
/// measured every set carries this one: [guess]]**. The constant `b1` and the air terms are in the curve's data below its
/// last point; only the growth is added.
pub const DEFAULT_HF_B3: f32 = 6.25e-9;

impl T60Curve {
    /// The same T60 at every frequency.
    pub const fn constant(seconds: f32) -> Self {
        let mut hz = [0.0; T60_POINTS];
        let mut s = [0.0; T60_POINTS];
        hz[0] = 1.0;
        s[0] = seconds;
        Self { hz, s, n: 1, hf_b3: DEFAULT_HF_B3 }
    }

    /// Two points.
    pub const fn two_point(hz_a: f32, s_a: f32, hz_b: f32, s_b: f32) -> Self {
        let mut hz = [0.0; T60_POINTS];
        let mut s = [0.0; T60_POINTS];
        hz[0] = hz_a;
        s[0] = s_a;
        hz[1] = hz_b;
        s[1] = s_b;
        Self { hz, s, n: 2, hf_b3: DEFAULT_HF_B3 }
    }

    /// From ascending `(Hz, seconds)` points (at most 8 are kept).
    pub const fn from_points(points: &[(f32, f32)]) -> Self {
        let mut hz = [0.0; T60_POINTS];
        let mut s = [0.0; T60_POINTS];
        let mut i = 0;
        while i < points.len() && i < T60_POINTS {
            hz[i] = points[i].0;
            s[i] = points[i].1;
            i += 1;
        }
        Self { hz, s, n: i as u8, hf_b3: DEFAULT_HF_B3 }
    }

    /// The same curve with another loss law above its data (`b2`, seconds: see [`DEFAULT_HF_B3`]).
    pub const fn with_hf_b3(mut self, b2: f32) -> Self {
        self.hf_b3 = b2;
        self
    }

    /// The loss law's `b2` above the curve's data.
    pub fn hf_b3(&self) -> f32 {
        self.hf_b3
    }

    /// T60 in seconds at `hz`.
    pub fn at(&self, hz: f64) -> f64 {
        let n = self.n as usize;
        if n == 0 {
            return 1.0;
        }
        if n == 1 || hz <= f64::from(self.hz[0]) {
            return f64::from(self.s[0]);
        }
        if hz >= f64::from(self.hz[n - 1]) {
            return f64::from(self.s[n - 1]);
        }
        let mut i = 1;
        while i < n - 1 && hz > f64::from(self.hz[i]) {
            i += 1;
        }
        let (f0, f1) = (f64::from(self.hz[i - 1]), f64::from(self.hz[i]));
        let (t0, t1) = (f64::from(self.s[i - 1]), f64::from(self.s[i]));
        let u = libm::log(hz / f0) / libm::log(f1 / f0);
        libm::exp(libm::log(t0) + u * (libm::log(t1) - libm::log(t0)))
    }

    /// The points `(Hz, seconds)` of the curve, ascending.
    pub fn points(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.hz.iter().copied().zip(self.s.iter().copied()).take(self.n as usize)
    }

    /// The curve with `f(hz, t60)` applied at its own points and at the extra frequencies `extra` (the union is
    /// kept ascending; at most [`T60_POINTS`] points, the extras are dropped first when they do not fit). Used
    /// to bend a curve by a smooth law of frequency (age) without losing the law between the original points.
    pub fn mapped(&self, extra: &[f32], f: impl Fn(f32, f32) -> f32) -> Self {
        let mut pts: [(f32, bool); 2 * T60_POINTS] = [(0.0, false); 2 * T60_POINTS];
        let mut m = 0;
        for (hz, _) in self.points() {
            pts[m] = (hz, true);
            m += 1;
        }
        let mut room = T60_POINTS.saturating_sub(m);
        for &e in extra {
            if room == 0 {
                break;
            }
            if !self.points().any(|(h, _)| (h / e - 1.0).abs() < 0.02) && e > 0.0 {
                pts[m] = (e, false);
                m += 1;
                room -= 1;
            }
        }
        pts[..m].sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Self { hz: [0.0; T60_POINTS], s: [0.0; T60_POINTS], n: m as u8, hf_b3: self.hf_b3 };
        for i in 0..m {
            let hz = pts[i].0;
            out.hz[i] = hz;
            out.s[i] = f(hz, self.at(f64::from(hz)) as f32).max(1e-3);
        }
        out
    }

    /// Scale every T60 (the "strings new .. old" control scales the HF end only through the points).
    pub fn scaled(mut self, k: f32) -> Self {
        for v in &mut self.s {
            *v *= k;
        }
        self
    }
}

/// Gain per loop pass for a partial whose T60 is `t60` seconds, when a pass takes one period of the sounding
/// fundamental `f1` (every partial goes round the same loop once per `1 / f1`).
pub fn period_gain(f1: f64, t60: f64) -> f64 {
    libm::exp(-LN_1000 / (t60 * f1))
}

/// Second-order sections of the loss filter.
pub const LOSS_SECTIONS: usize = 3;

/// Passivity margin: `|H(w)| <= exp(-PASSIVE_MARGIN)` at every frequency (nepers). Also the floor of the fundamental's
/// loss per pass, which caps the T60 at `LN_1000 / (PASSIVE_MARGIN f_1)` (690 s at 1 kHz).
pub const PASSIVE_MARGIN: f64 = 1e-5;

/// Largest pole or zero radius of a section (the real-root bound of the triangle).
const RADIUS_MAX: f64 = 0.9995;
/// Largest `|d2|` (and `|n2|`): the radius of a complex pair is `sqrt(C2)`.
const C2: f64 = 0.999;
/// The same bounds for the zeros: a zero close to the unit circle makes a notch whose phase swings, which the loop's
/// dispersion design cannot follow, so the zeros keep to a smaller radius.
const RADIUS_MAX_N: f64 = 0.985;
const C2_N: f64 = 0.97;

/// Starts of a fresh fit: at least `MIN_STARTS` are always tried (the best of them is kept), up to `RESTARTS` until a
/// start is exact.
const RESTARTS: usize = 24;
const MIN_STARTS: usize = 2;
/// Kicks of the basin hopping after the starts.
const HOPS: usize = 14;

/// Points of the grid the passivity peak is searched on (refined afterwards).
const GRID: usize = 128;
/// Most partials a loss fit takes.
const MAX_TARGETS: usize = 64;
/// Parameters of the fit: four per section (`u_d`, `v_d`, `u_n`, `v_n`) and the loss offset.
const NP: usize = 4 * LOSS_SECTIONS + 1;
/// Residuals: one per partial and one for the phase bound.
/// Rows of the dense floor: the passivity grid's points and three around each section's pole angle.
const FLOOR_ROWS: usize = GRID + 3 * LOSS_SECTIONS;
const NR: usize = MAX_TARGETS + 1 + FLOOR_ROWS;
/// Number of points of a dense floor (the angles `pi i / (FLOOR_POINTS - 1)`, see [`fit_loss_floored`]).
pub const FLOOR_POINTS: usize = GRID;
/// Weight of the floor rows at a section's pole (a resonance: the thing the floor is there to stop).
const POLE_FLOOR_WEIGHT: f64 = 0.0;

/// One second-order section of the loss shape: `N(z) / D(z)`, `N = 1 + n[0] z^-1 + n[1] z^-2`,
/// `D = 1 + d[0] z^-1 + d[1] z^-2`. A pole at `D = 0` inside the unit circle is a resonance of the loss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Zeros of the numerator, `n[0] z^-1 + n[1] z^-2`.
    pub n: [f64; 2],
    /// Poles of the denominator, `d[0] z^-1 + d[1] z^-2`.
    pub d: [f64; 2],
}

impl Section {
    /// No section: `N = D = 1`.
    pub const UNITY: Section = Section { n: [0.0; 2], d: [0.0; 2] };

    /// From the free parameters `x = [u_d, v_d, u_n, v_n]`: `d2 = C2 tanh v_d`, `d1 = (1 + d2) C1 tanh u_d`, and the
    /// same for the zeros. Every real `x` gives a section with both roots inside the unit circle.
    fn from_params(x: &[f64; 4]) -> Section {
        let d2 = C2 * libm::tanh(x[1]);
        let n2 = C2_N * libm::tanh(x[3]);
        Section {
            d: [(1.0 + d2) * RADIUS_MAX * libm::tanh(x[0]), d2],
            n: [(1.0 + n2) * RADIUS_MAX_N * libm::tanh(x[2]), n2],
        }
    }

    /// `ln |N/D|` at the trigonometric values of the angle (the magnitude only: the fit's inner loop).
    fn mag_trig(s: &Section, c1: f64, s1: f64, c2: f64, s2: f64) -> f64 {
        let (nr, ni) = (1.0 + s.n[0] * c1 + s.n[1] * c2, -(s.n[0] * s1 + s.n[1] * s2));
        let (dr, di) = (1.0 + s.d[0] * c1 + s.d[1] * c2, -(s.d[0] * s1 + s.d[1] * s2));
        0.5 * libm::log((nr * nr + ni * ni) / (dr * dr + di * di))
    }

    /// `arg N/D` at the angle `w`: the phase, which is continuous (see [`Section::at`]).
    fn arg(&self, w: f64) -> f64 {
        let (c1, s1) = (libm::cos(w), libm::sin(w));
        let (c2, s2) = (libm::cos(2.0 * w), libm::sin(2.0 * w));
        let (nr, ni) = (1.0 + self.n[0] * c1 + self.n[1] * c2, -(self.n[0] * s1 + self.n[1] * s2));
        let (dr, di) = (1.0 + self.d[0] * c1 + self.d[1] * c2, -(self.d[0] * s1 + self.d[1] * s2));
        libm::atan2(ni, nr) - libm::atan2(di, dr)
    }
}

/// `(sum of ln |N/D|, sum of arg N/D)` over the cascade at `w`.
fn cascade_at(sec: &[Section; LOSS_SECTIONS], w: f64) -> (f64, f64) {
    (cascade_mag(sec, w), sec.iter().map(|s| s.arg(w)).sum())
}

/// `sum of ln |N/D|` over the cascade at `w` (the loss of the shape is `lambda` minus this).
fn cascade_mag(sec: &[Section; LOSS_SECTIONS], w: f64) -> f64 {
    let (c1, s1) = (libm::cos(w), libm::sin(w));
    let (c2, s2) = (libm::cos(2.0 * w), libm::sin(2.0 * w));
    sec.iter().map(|s| Section::mag_trig(s, c1, s1, c2, s2)).sum()
}

fn cascade_mag_trig(sec: &[Section; LOSS_SECTIONS], c1: f64, s1: f64, c2: f64, s2: f64) -> f64 {
    sec.iter().map(|s| Section::mag_trig(s, c1, s1, c2, s2)).sum()
}

/// `ln` of the peak of `|prod N/D|` over `0..pi`: a grid, then a golden-section refinement of its local maxima (up to
/// the four highest).
fn peak_log(sec: &[Section; LOSS_SECTIONS], grid: &Grid) -> f64 {
    let mut vals = [0.0f64; GRID];
    for (i, v) in vals.iter_mut().enumerate() {
        *v = cascade_mag_trig(sec, grid.c1[i], grid.s1[i], grid.c2[i], grid.s2[i]);
    }
    let f = |w: f64| cascade_mag(sec, w);
    let phi = 0.618_033_988_749_894_9;
    let mut best = f64::MIN;
    let mut refined = 0;
    for i in 0..GRID {
        let left = if i == 0 { f64::MIN } else { vals[i - 1] };
        let right = if i + 1 == GRID { f64::MIN } else { vals[i + 1] };
        best = best.max(vals[i]);
        if vals[i] >= left && vals[i] >= right && refined < 4 {
            refined += 1;
            let (mut a, mut b) = (grid.w[i.saturating_sub(1)], grid.w[(i + 1).min(GRID - 1)]);
            let mut x1 = b - phi * (b - a);
            let mut x2 = a + phi * (b - a);
            let (mut f1, mut f2) = (f(x1), f(x2));
            for _ in 0..40 {
                if f1 < f2 {
                    a = x1;
                    x1 = x2;
                    f1 = f2;
                    x2 = a + phi * (b - a);
                    f2 = f(x2);
                } else {
                    b = x2;
                    x2 = x1;
                    f2 = f1;
                    x1 = b - phi * (b - a);
                    f1 = f(x1);
                }
            }
            best = best.max(f(0.5 * (a + b)));
        }
    }
    best
}

/// The grid of the passivity search: angles `0..pi` and their cosines and sines.
struct Grid {
    w: [f64; GRID],
    c1: [f64; GRID],
    s1: [f64; GRID],
    c2: [f64; GRID],
    s2: [f64; GRID],
}

impl Grid {
    fn new() -> Grid {
        let mut g = Grid { w: [0.0; GRID], c1: [0.0; GRID], s1: [0.0; GRID], c2: [0.0; GRID], s2: [0.0; GRID] };
        for i in 0..GRID {
            let w = PI * i as f64 / (GRID - 1) as f64;
            g.w[i] = w;
            g.c1[i] = libm::cos(w);
            g.s1[i] = libm::sin(w);
            g.c2[i] = libm::cos(2.0 * w);
            g.s2[i] = libm::sin(2.0 * w);
        }
        g
    }
}

/// The result of a loss fit: a gain and up to [`LOSS_SECTIONS`] sections (`Section::UNITY` for the unused ones).
/// `H(z) = g prod N_i / D_i`, with `|H| <= exp(-PASSIVE_MARGIN)` at every frequency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LossFit {
    /// Loop gain, `0 < g < 1`.
    pub g: f64,
    /// The sections of the shape.
    pub sec: [Section; LOSS_SECTIONS],
    /// RMS relative error of the T60 over the fitted partials (0.05 = 5%).
    pub rms_rel_err: f64,
}

impl LossFit {
    /// A flat loss: `|H| = g` at every frequency.
    pub const fn flat(g: f64) -> LossFit {
        LossFit { g, sec: [Section::UNITY; LOSS_SECTIONS], rms_rel_err: 0.0 }
    }

    /// The same filter at a sample rate `r` times the one it was fitted at (`r > 0`), by the bilinear map of
    /// the unit circle: `tan(w_d / 2) = r tan(w / 2)` relates the angle `w` at the new rate to the angle `w_d` the fit
    /// had. The magnitude at `w` is the fit's at `w_d` (see [`warp_angle`]), so the fit, its passivity and its shape
    /// carry over; stable, minimum-phase sections stay so. A fit on a grid of up to 48 kHz is thereby valid at 192 kHz,
    /// where a shape that lives below a few hundred Hz is a pair of poles a hair from `z = 1` that a direct fit finds
    /// hard.
    pub fn at_rate(&self, r: f64) -> LossFit {
        if (r - 1.0).abs() < 1e-12 {
            return *self;
        }
        let map = |a1: f64, a2: f64| -> (f64, f64, f64) {
            let (p, m) = (1.0 + r, 1.0 - r);
            let c2 = p * p + a1 * p * m + a2 * m * m;
            let c1 = 2.0 * p * m + a1 * (p * p + m * m) + 2.0 * a2 * p * m;
            let c0 = m * m + a1 * p * m + a2 * p * p;
            (c1 / c2, c0 / c2, c2)
        };
        let mut out = *self;
        let mut gain = self.g;
        for (o, s) in out.sec.iter_mut().zip(self.sec.iter()) {
            let (n1, n2, cn) = map(s.n[0], s.n[1]);
            let (d1, d2, cd) = map(s.d[0], s.d[1]);
            o.n = [n1, n2];
            o.d = [d1, d2];
            gain *= cn / cd;
        }
        out.g = gain;
        out
    }

    /// Loss in nepers of the whole filter at `w`.
    pub fn nepers(&self, w: f64) -> f64 {
        -libm::log(self.g) - cascade_at(&self.sec, w).0
    }

    /// Phase delay in samples of the filter at `w` (`-arg H / w`).
    pub fn phase_delay(&self, w: f64) -> f64 {
        let w = w.max(1e-9);
        -cascade_at(&self.sec, w).1 / w
    }

    /// T60 in seconds the fit gives for a partial at the angular frequency `w` (rad/sample) in a loop whose
    /// round trip is one period of `f1`.
    pub fn t60_at(&self, f1: f64, w: f64) -> f64 {
        LN_1000 / (f1 * self.nepers(w))
    }
}

/// The angle at the design rate `fs_d` that has the same bilinear (analog) frequency as `w` at `r = fs / fs_d` times
/// the rate: `tan(w_d / 2) = r tan(w / 2)`. A fit made at `fs_d` at these angles, passed through
/// [`LossFit::at_rate`], has the asked loss at `w` at the higher rate.
pub fn warp_angle(w: f64, r: f64) -> f64 {
    2.0 * libm::atan(r * libm::tan(0.5 * w))
}

/// Phase delay (samples) of the one-pole `1 / (1 - p z^-1)` at `w`.
pub fn onepole_phase_delay(p: f64, w: f64) -> f64 {
    if w < 1e-9 {
        return p / (1.0 - p);
    }
    libm::atan2(p * libm::sin(w), 1.0 - p * libm::cos(w)) / w
}

/// The residuals of a loss fit: `sqrt(weight) (N(w_k) - L_k) / L_k` per partial, and the phase bound at the fundamental.
struct Problem<'a> {
    w: &'a [f64],
    l: &'a [f64],
    wt: &'a [f64],
    /// Targets that only ask for at least that much loss (a negative weight on entry).
    floor: [bool; MAX_TARGETS],
    w1: f64,
    max_delay: f64,
    /// `cos w, sin w, cos 2w, sin 2w` of each target.
    tr: [[f64; 4]; MAX_TARGETS],
    /// the passivity grid: the fit's offset is kept above its peak on it (exact peak in `finish`).
    grid: &'a Grid,
    /// Least loss (nepers) at each grid angle, `0` where none is asked (a one-sided row of the residual).
    dense: [f64; GRID],
    /// Weight of the dense floor's grid rows.
    fw: f64,
}

/// The sections, and the loss offset that keeps the passivity margin.
fn unpack(x: &[f64; NP]) -> ([Section; LOSS_SECTIONS], f64) {
    let mut sec = [Section::UNITY; LOSS_SECTIONS];
    for (i, s) in sec.iter_mut().enumerate() {
        let p = [x[4 * i], x[4 * i + 1], x[4 * i + 2], x[4 * i + 3]];
        *s = Section::from_params(&p);
    }
    (sec, x[NP - 1])
}

impl Problem<'_> {
    /// The loss offset in nepers: the fit's, raised to the passivity bound if it is below it.
    fn offset(sec: &[Section; LOSS_SECTIONS], lam: f64, grid: &Grid) -> f64 {
        lam.max(peak_log(sec, grid) + PASSIVE_MARGIN)
    }

    /// Writes the residuals; returns their sum of squares.
    fn resid(&self, x: &[f64; NP], out: &mut [f64; NR]) -> f64 {
        let (sec, lam) = unpack(x);
        let mut peak = f64::MIN;
        let mut vals = [0.0f64; GRID];
        for i in 0..GRID {
            vals[i] = cascade_mag_trig(&sec, self.grid.c1[i], self.grid.s1[i], self.grid.c2[i], self.grid.s2[i]);
            peak = peak.max(vals[i]);
        }
        // a sharp resonance falls between the grid's points: look at each section's pole angle and a pole-width
        // either side of it (the radius gives the width)
        let mut extra = [(0.0f64, 0.0f64); 3 * LOSS_SECTIONS];
        for (j, s) in sec.iter().enumerate() {
            let r = libm::sqrt(s.d[1].max(0.0));
            if r > 0.0 {
                let c = (-s.d[0] / (2.0 * r)).clamp(-1.0, 1.0);
                let th = libm::acos(c);
                let width = 1.0 - r;
                for (q, w) in [th, th - width, th + width].into_iter().enumerate() {
                    let w = w.clamp(0.0, PI);
                    let v = cascade_mag(&sec, w);
                    peak = peak.max(v);
                    extra[3 * j + q] = (w, v);
                }
            }
        }
        let lam = lam.max(peak + PASSIVE_MARGIN);
        let mut cost = 0.0;
        for k in 0..self.w.len() {
            let t = self.tr[k];
            let nep = lam - cascade_mag_trig(&sec, t[0], t[1], t[2], t[3]);
            let r = if self.floor[k] && nep >= self.l[k] { 0.0 } else { self.wt[k].max(0.0).sqrt() * (nep - self.l[k]) / self.l[k] };
            out[k] = r;
            cost += r * r;
        }
        // the dense floor: no band, resonance included, is allowed to lose less than the loss asked above the partials
        let base = self.w.len() + 1;
        let fw = self.fw.sqrt();
        let pw = POLE_FLOOR_WEIGHT.sqrt();
        let step = PI / (GRID - 1) as f64;
        for i in 0..GRID {
            let need = self.dense[i];
            let r = if need > 0.0 && lam - vals[i] < need { fw * (lam - vals[i] - need) / need } else { 0.0 };
            out[base + i] = r;
            cost += r * r;
        }
        for (j, &(w, v)) in extra.iter().enumerate() {
            let pos = (w / step).clamp(0.0, (GRID - 1) as f64);
            let (i0, fr) = (pos as usize, pos - (pos as usize) as f64);
            let need = self.dense[i0] * (1.0 - fr) + self.dense[(i0 + 1).min(GRID - 1)] * fr;
            let r = if need > 0.0 && lam - v < need { pw * (lam - v - need) / need } else { 0.0 };
            out[base + GRID + j] = r;
            cost += r * r;
        }
        let tau = -cascade_at(&sec, self.w1).1 / self.w1;
        let over = 100.0 * ((tau - self.max_delay) / self.max_delay).max(0.0);
        out[self.w.len()] = over;
        cost + over * over
    }
}

/// Solves `a b = rhs` in place by Gaussian elimination with partial pivoting; `false` if singular.
fn solve(a: &mut [[f64; NP]; NP], rhs: &mut [f64; NP]) -> bool {
    for c in 0..NP {
        let piv = (c..NP).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap_or(c);
        if a[piv][c].abs() < 1e-300 {
            return false;
        }
        a.swap(c, piv);
        rhs.swap(c, piv);
        for r in c + 1..NP {
            let f = a[r][c] / a[c][c];
            for k in c..NP {
                a[r][k] -= f * a[c][k];
            }
            rhs[r] -= f * rhs[c];
        }
    }
    for r in (0..NP).rev() {
        let mut s = rhs[r];
        for k in r + 1..NP {
            s -= a[r][k] * rhs[k];
        }
        rhs[r] = s / a[r][r];
    }
    true
}

/// Levenberg-Marquardt on the residuals of `p`, from `x` (improved in place; the cost never rises).
fn levenberg(p: &Problem, x: &mut [f64; NP]) {
    let m = p.w.len() + 1 + FLOOR_ROWS;
    let mut r = [0.0f64; NR];
    let mut c = p.resid(x, &mut r);
    let mut mu = 1e-3;
    for _ in 0..60 {
        let mut jac = [[0.0f64; NP]; NR];
        for j in 0..NP {
            let h = 1e-7 * (1.0 + x[j].abs());
            let mut xp = *x;
            xp[j] += h;
            let mut rp = [0.0f64; NR];
            p.resid(&xp, &mut rp);
            for i in 0..m {
                jac[i][j] = (rp[i] - r[i]) / h;
            }
        }
        let mut a = [[0.0f64; NP]; NP];
        let mut g = [0.0f64; NP];
        for i in 0..m {
            for j in 0..NP {
                g[j] += jac[i][j] * r[i];
                for k in 0..NP {
                    a[j][k] += jac[i][j] * jac[i][k];
                }
            }
        }
        let mut accepted = false;
        for _ in 0..20 {
            let mut aa = a;
            let mut b = [0.0f64; NP];
            for j in 0..NP {
                aa[j][j] += mu * (a[j][j] + 1e-12);
                b[j] = -g[j];
            }
            if !solve(&mut aa, &mut b) {
                mu *= 10.0;
                continue;
            }
            let mut xn = *x;
            for j in 0..NP {
                xn[j] += b[j];
            }
            let mut rn = [0.0f64; NR];
            let cn = p.resid(&xn, &mut rn);
            if cn < c {
                let gain = c - cn;
                *x = xn;
                r = rn;
                c = cn;
                mu = (mu / 3.0).max(1e-12);
                accepted = true;
                if gain <= 1e-10 * c.max(1e-30) {
                    return;
                }
                break;
            }
            mu *= 4.0;
        }
        if !accepted {
            return;
        }
    }
}

/// The best pair of one-poles to the per-pass gains (the weighted fit of the earlier design): returns the loss
/// offset `lambda` (`-ln g` plus the one-poles' `-ln(1 - p)`, so the loss is `lambda + sum 0.5 ln(1 - 2 p cos w + p^2)`)
/// and the two poles, each `0 <= p <= p_max`.
fn fit_onepoles(targets: &[(f64, f64)], weights: &[f64], p_max: f64) -> (f64, [f64; 2]) {
    let mut lk = [0.0f64; MAX_TARGETS];
    let n = targets.len().min(MAX_TARGETS);
    for k in 0..n {
        lk[k] = (-libm::log(targets[k].1.clamp(1e-12, 1.0 - 1e-12))).max(1e-9);
    }
    // the loss of one pole at every target (`onepole_loss_nepers`, with the cosines and the `ln(1 - p)` shared:
    // identical values, the same operations in the same order)
    let mut cw = [0.0f64; MAX_TARGETS];
    for k in 0..n {
        cw[k] = libm::cos(targets[k].0);
    }
    let pole_loss = |p: f64, out: &mut [f64; MAX_TARGETS]| {
        let l1p = libm::log(1.0 - p);
        for k in 0..n {
            out[k] = 0.5 * libm::log(1.0 - 2.0 * p * cw[k] + p * p) - l1p;
        }
    };
    let weight = {
        let mut om = [0.0f64; MAX_TARGETS];
        for k in 0..n {
            om[k] = weights[k].max(0.0) / (lk[k] * lk[k]);
        }
        om
    };
    // the cost of a pair of poles given their per-target losses; returns (cost, lambda)
    let eval = |m1: &[f64; MAX_TARGETS], m2: &[f64; MAX_TARGETS]| -> (f64, f64) {
        let (mut num, mut den) = (0.0, 0.0);
        let mut mu = [0.0f64; MAX_TARGETS];
        for k in 0..n {
            mu[k] = m1[k] + m2[k];
            num += weight[k] * (lk[k] - mu[k]);
            den += weight[k];
        }
        let lambda = (num / den).max(MIN_LOSS * 1.5);
        let mut cost = 0.0;
        for k in 0..n {
            let m = lambda + mu[k];
            let e = (m - lk[k]) / lk[k];
            cost += weights[k].max(0.0) * e * e;
        }
        (cost, lambda)
    };
    let p_max = p_max.clamp(0.0, 0.999);
    const STEPS: usize = 24;
    let at = |i: usize| {
        let u = i.min(STEPS) as f64 / STEPS as f64;
        p_max * u * u
    };
    // scan pairs p1 <= p2 on a grid denser near 0
    let mut grid = [[0.0f64; MAX_TARGETS]; STEPS + 1];
    for (i, row) in grid.iter_mut().enumerate() {
        pole_loss(at(i), row);
    }
    let (mut bi, mut bj, mut bc) = (0usize, 0usize, f64::INFINITY);
    for i in 0..=STEPS {
        for j in i..=STEPS {
            let (c, _) = eval(&grid[i], &grid[j]);
            if c < bc {
                bc = c;
                bi = i;
                bj = j;
            }
        }
    }
    let (mut p1, mut p2) = (at(bi), at(bj));
    let (mut m1, mut m2) = (grid[bi], grid[bj]);
    let gr = 0.618_033_988_749_894_9;
    for _round in 0..3 {
        for which in 0..2 {
            let cur = if which == 0 { p1 } else { p2 };
            let idx = |p: f64| (libm::sqrt(p / p_max.max(1e-12)) * STEPS as f64) as usize;
            let k = idx(cur);
            let (mut lo, mut hi) = (at(k.saturating_sub(1)), at(k + 1));
            let mut ma = [0.0f64; MAX_TARGETS];
            let mut mb = [0.0f64; MAX_TARGETS];
            for _ in 0..30 {
                let x1 = hi - gr * (hi - lo);
                let x2 = lo + gr * (hi - lo);
                pole_loss(x1, &mut ma);
                pole_loss(x2, &mut mb);
                let (c1, c2) = if which == 0 { (eval(&ma, &m2).0, eval(&mb, &m2).0) } else { (eval(&m1, &ma).0, eval(&m1, &mb).0) };
                if c1 < c2 {
                    hi = x2;
                } else {
                    lo = x1;
                }
            }
            let x = 0.5 * (lo + hi);
            let mut mx = [0.0f64; MAX_TARGETS];
            pole_loss(x, &mut mx);
            let better = if which == 0 { eval(&mx, &m2).0 <= eval(&m1, &m2).0 } else { eval(&m1, &mx).0 <= eval(&m1, &m2).0 };
            if better {
                if which == 0 {
                    p1 = x;
                    m1 = mx;
                } else {
                    p2 = x;
                    m2 = mx;
                }
            }
        }
    }
    let (_, lambda) = eval(&m1, &m2);
    (lambda, [p1, p2])
}

/// The largest pole for which one pole's phase delay at `w1` stays within `max_delay` samples.
pub fn max_pole_for_delay(w1: f64, max_delay: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 0.9995);
    if onepole_phase_delay(hi, w1) <= max_delay {
        return hi;
    }
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if onepole_phase_delay(mid, w1) <= max_delay {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// The loss of a fit's sections as a [`LossFit`] with the passivity bound applied to its gain.
fn finish(sec: [Section; LOSS_SECTIONS], lam: f64, grid: &Grid, rms_rel_err: f64) -> LossFit {
    let lam = Problem::offset(&sec, lam, grid);
    LossFit { g: libm::exp(-lam), sec, rms_rel_err }
}

/// Fit the loss filter to the per-pass gains `targets[k] = (w_k, G_k)` (`w` rad/sample, `G` in `(0, 1)`, at most 64
/// of them), with the weights (`weights[k] >= 0`, the share of the squared relative error that target carries; all
/// ones is [`fit_loss`]). Minimises the squared relative error of the per-pass loss in nepers (equal to the relative
/// error of the T60). The phase delay at `w1` (rad/sample, the fundamental) is held within `max_delay` samples.
/// A weight that fades to zero takes a partial out of the fit continuously, where dropping it outright moves the fit
/// (and the T60 of every other partial) in a step. Needs at least one target. Build-time work (milliseconds).
pub fn fit_loss_weighted(targets: &[(f64, f64)], weights: &[f64], w1: f64, max_delay: f64) -> LossFit {
    fit_core(targets, weights, w1, max_delay, None, None)
}

/// [`fit_loss_weighted`] with a dense floor: `dense[i]` is the least loss (nepers per pass, `0` for none) allowed at
/// the angle `pi i / (FLOOR_POINTS - 1)`, one-sided (more loss costs nothing). The floor keeps every band, a narrow
/// resonance between the targets included, from losing less than the loss asked there (a nearly lossless resonance
/// is a mode that rings for seconds). `dense.len()` must be `FLOOR_POINTS`.
pub fn fit_loss_floored(targets: &[(f64, f64)], weights: &[f64], w1: f64, max_delay: f64, dense: &[f64]) -> LossFit {
    fit_core(targets, weights, w1, max_delay, None, Some(dense))
}

/// [`fit_loss_weighted`] from a previous fit of nearly the same targets (the next pass of a design): one descent
/// from its coefficients, no restarts.
pub fn refit_loss(targets: &[(f64, f64)], weights: &[f64], w1: f64, max_delay: f64, prev: &LossFit) -> LossFit {
    fit_core(targets, weights, w1, max_delay, Some(prev), None)
}

/// The coefficients `x` of a fit (the inverse of [`Section::from_params`]), with the loss offset `-ln g`.
fn params_of(fit: &LossFit) -> [f64; NP] {
    let atanh = |v: f64| {
        let v = v.clamp(-1.0 + 1e-13, 1.0 - 1e-13);
        0.5 * libm::log((1.0 + v) / (1.0 - v))
    };
    let mut x = [0.0f64; NP];
    for i in 0..LOSS_SECTIONS {
        let s = fit.sec[i];
        let (d2, n2) = (s.d[1], s.n[1]);
        x[4 * i] = atanh(s.d[0] / ((1.0 + d2) * RADIUS_MAX));
        x[4 * i + 1] = atanh(d2 / C2);
        x[4 * i + 2] = atanh(s.n[0] / ((1.0 + n2) * RADIUS_MAX_N));
        x[4 * i + 3] = atanh(n2 / C2_N);
    }
    x[NP - 1] = -libm::log(fit.g);
    x
}

/// Starts the fit from the one-poles (and, when no previous fit is given, from perturbed copies of it until one is
/// exact: the loss fit has local minima, and a single descent from the one-poles can stall far from the targets).
/// The perturbations come from a fixed sequence, so a design is reproducible.
fn fit_core(targets: &[(f64, f64)], weights: &[f64], w1: f64, max_delay: f64, prev: Option<&LossFit>, dense_in: Option<&[f64]>) -> LossFit {
    // first without the dense floor's grid rows (the fit is then the same problem at every rate, and exact); only a
    // fit that loses too little somewhere the floor asks for loss (a resonance between the targets) is made again with
    // them (they cost a few percent of the partials' accuracy, and make it rate-dependent at that level)
    let Some(d) = dense_in else { return fit_core_w(targets, weights, w1, max_delay, prev, None, 0.0) };
    let good = |f: &LossFit| floor_kept(f, d) && fit_error(f, targets, weights) < GOOD_FIT;
    let score = |f: &LossFit| fit_error(f, targets, weights) + if floor_kept(f, d) { 0.0 } else { 1.0 };
    let mut best: Option<LossFit> = None;
    for fw in FLOOR_WEIGHTS {
        let f = fit_core_w(targets, weights, w1, max_delay, prev, dense_in, fw);
        if good(&f) {
            return f;
        }
        if best.as_ref().is_none_or(|b| score(&f) < score(b)) {
            best = Some(f);
        }
    }
    best.unwrap_or(LossFit::flat(1.0 - 1e-3))
}

/// Weights of the floor's grid rows tried in turn (see `fit_core`).
const FLOOR_WEIGHTS: [f64; 3] = [0.01, 0.1, 0.5];

/// Fit error that counts as good: the weighted rms relative error of the T60 of the partials, measured on the filter as
/// it stands (after the passivity bound has raised its gain).
const GOOD_FIT: f64 = 0.03;

fn fit_error(fit: &LossFit, targets: &[(f64, f64)], weights: &[f64]) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for (t, &wt) in targets.iter().zip(weights) {
        if wt <= 0.0 {
            continue;
        }
        let l = (-libm::log(t.1.clamp(1e-12, 1.0 - 1e-12))).max(1e-9);
        let e = (fit.nepers(t.0) - l) / l;
        num += wt * e * e;
        den += wt;
    }
    libm::sqrt(num / den.max(1e-12))
}

/// True if `fit` loses at least half of what the dense floor asks, everywhere on a fine grid.
fn floor_kept(fit: &LossFit, dense: &[f64]) -> bool {
    const FINE: usize = 4096;
    let step = PI / (GRID - 1) as f64;
    for i in 0..FINE {
        let w = PI * (i as f64 + 0.5) / FINE as f64;
        let pos = w / step;
        let (i0, fr) = (pos as usize, pos - (pos as usize) as f64);
        let need = dense[i0.min(GRID - 1)] * (1.0 - fr) + dense[(i0 + 1).min(GRID - 1)] * fr;
        if need > 0.0 && fit.nepers(w) < 0.5 * need {
            return false;
        }
    }
    true
}

fn fit_core_w(targets: &[(f64, f64)], weights: &[f64], w1: f64, max_delay: f64, prev: Option<&LossFit>, dense_in: Option<&[f64]>, fw: f64) -> LossFit {
    let n = targets.len().min(MAX_TARGETS);
    if n == 0 {
        return LossFit::flat(1.0 - 1e-3);
    }
    let grid = Grid::new();
    let (lam0, p) = fit_onepoles(&targets[..n], &weights[..n], max_pole_for_delay(w1, max_delay));
    // `-ln(1 - p)` is part of the one-poles' loss: the fit's offset is the loss without it
    let lam_start = lam0 - p.iter().map(|&q| libm::log(1.0 - q)).sum::<f64>();
    let mut l = [0.0f64; MAX_TARGETS];
    let mut wt = [0.0f64; MAX_TARGETS];
    let mut floor = [false; MAX_TARGETS];
    let mut w = [0.0f64; MAX_TARGETS];
    for k in 0..n {
        w[k] = targets[k].0;
        l[k] = (-libm::log(targets[k].1.clamp(1e-12, 1.0 - 1e-12))).max(1e-9);
        wt[k] = weights[k].abs();
        floor[k] = weights[k] < 0.0;
    }
    let mut tr = [[0.0f64; 4]; MAX_TARGETS];
    for k in 0..n {
        tr[k] = [libm::cos(w[k]), libm::sin(w[k]), libm::cos(2.0 * w[k]), libm::sin(2.0 * w[k])];
    }
    let mut dense = [0.0f64; GRID];
    if let Some(d) = dense_in {
        for (o, v) in dense.iter_mut().zip(d) {
            *o = v.max(0.0);
        }
    }
    let problem = Problem { w: &w[..n], l: &l[..n], wt: &wt[..n], floor, w1, max_delay, tr, grid: &grid, dense, fw };
    let weight_sum: f64 = wt[..n].iter().sum::<f64>().max(1e-12);
    // the one-poles as the start: `d1 = -p`, no zeros, and their offset
    let mut x_start = [0.0f64; NP];
    for i in 0..LOSS_SECTIONS {
        x_start[4 * i] = pole_param(p.get(i).copied().unwrap_or(0.0));
    }
    x_start[NP - 1] = lam_start;
    let mut best_x = x_start;
    let mut best_c = f64::INFINITY;
    let run = |x0: [f64; NP], best_x: &mut [f64; NP], best_c: &mut f64| {
        let mut x = x0;
        levenberg(&problem, &mut x);
        let c = problem.resid(&x, &mut [0.0f64; NR]);
        if c < *best_c {
            *best_c = c;
            *best_x = x;
        }
    };
    match prev {
        Some(f) => run(params_of(f), &mut best_x, &mut best_c),
        None => {
            // deterministic restarts: an exact fit (rms 0.4 %) ends the search
            const EXACT: f64 = 0.015 * 0.015;
            let mut seed = 0x9E37_79B9_7F4A_7C15u64;
            for start in 0..RESTARTS {
                let mut x0 = x_start;
                if start > 0 {
                    for v in x0.iter_mut().take(NP - 1) {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        *v += ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0;
                    }
                }
                run(x0, &mut best_x, &mut best_c);
                if best_c <= EXACT * weight_sum && start >= MIN_STARTS {
                    break;
                }
            }
            // basin hopping: small kicks around the best so far, each a descent (the fit's local minima sit close
            // together, and a start that is merely near one is often a few percent short of the best)
            for _ in 0..HOPS {
                if best_c <= EXACT * weight_sum {
                    break;
                }
                let mut x0 = best_x;
                for v in x0.iter_mut().take(NP - 1) {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    *v += ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.6;
                }
                let bx = best_x;
                run(x0, &mut best_x, &mut best_c);
                let _ = bx;
            }
        }
    }
    let x = best_x;
    let (sec, lam) = unpack(&x);
    let mut out = [0.0f64; NR];
    let cost = problem.resid(&x, &mut out);
    let phase_ok = -cascade_at(&sec, w1).1 / w1 <= max_delay * (1.0 + 1e-3);
    if phase_ok && cost.is_finite() {
        return finish(sec, lam, &grid, libm::sqrt((cost - out[n] * out[n]) / weight_sum));
    }
    // the fit broke the phase bound: the one-poles, which respect it, with their own offset
    let mut x1 = [0.0f64; NP];
    for i in 0..LOSS_SECTIONS {
        x1[4 * i] = pole_param(p.get(i).copied().unwrap_or(0.0));
    }
    x1[NP - 1] = lam_start;
    let mut out1 = [0.0f64; NR];
    let cost1 = problem.resid(&x1, &mut out1);
    finish(unpack(&x1).0, lam_start, &grid, libm::sqrt((cost1 - out1[n] * out1[n]) / weight_sum))
}

/// The free parameter `u_d` whose section has `d1 = -p` (and `d2 = 0`).
fn pole_param(p: f64) -> f64 {
    let x = (p / RADIUS_MAX).clamp(0.0, 0.999_999);
    0.5 * libm::log((1.0 - x) / (1.0 + x))
}

/// [`fit_loss_weighted`] with every target weighted equally.
pub fn fit_loss(targets: &[(f64, f64)], w1: f64, max_delay: f64) -> LossFit {
    let ones = [1.0f64; MAX_TARGETS];
    fit_loss_weighted(targets, &ones[..targets.len().min(MAX_TARGETS)], w1, max_delay)
}

/// The runtime loop filter: gain (slewed, for damping) times the sections, each in transposed direct form II.
#[derive(Clone, Copy, Debug)]
pub struct LossFilter {
    g_now: f32,
    g_target: f32,
    slew: f32,
    /// Numerator coefficients `n1, n2` of each section (the leading 1 is implicit).
    n: [[f32; 2]; LOSS_SECTIONS],
    /// Denominator coefficients `d1, d2` of each section.
    d: [[f32; 2]; LOSS_SECTIONS],
    /// Transposed direct form II states of each section.
    s: [[f32; 2]; LOSS_SECTIONS],
}

impl LossFilter {
    /// From a fit; `rate_hz` the sample rate (the gain glides with a 2 ms time constant).
    pub fn new(fit: &LossFit, rate_hz: f64) -> Self {
        let mut f = Self {
            g_now: 0.0,
            g_target: 0.0,
            slew: 0.0,
            n: [[0.0; 2]; LOSS_SECTIONS],
            d: [[0.0; 2]; LOSS_SECTIONS],
            s: [[0.0; 2]; LOSS_SECTIONS],
        };
        f.set(fit, rate_hz);
        f.g_now = f.g_target;
        f
    }

    /// New coefficients, keeping the state. The gain takes its new value at once, with the coefficients: its glide is
    /// for the damper (`set_gain_target`), and the gain of a fitted design is a normalisation of the sections (the DC gain
    /// of the cascade is not 1, the gain runs from 0.01 to 0.5 from one key to the next), so a glide between two
    /// designs' gains would run the loop at the wrong gain for a few milliseconds: several dB too loud or too quiet,
    /// the more so the higher the rate (a note's first pitch set on a string still at its open-string design).
    pub fn set(&mut self, fit: &LossFit, rate_hz: f64) {
        for i in 0..LOSS_SECTIONS {
            self.n[i] = [fit.sec[i].n[0] as f32, fit.sec[i].n[1] as f32];
            self.d[i] = [fit.sec[i].d[0] as f32, fit.sec[i].d[1] as f32];
        }
        self.g_target = (fit.g as f32).min((1.0 - MIN_LOSS) as f32);
        self.g_now = self.g_target;
        self.slew = (1.0 - libm::exp(-1.0 / (0.002 * rate_hz))) as f32;
    }

    /// The gain target as the filter holds it (`f32`).
    pub fn gain_target(&self) -> f32 {
        self.g_target
    }

    /// Numerator and denominator coefficients `([n1, n2], [d1, d2])` of section `i` as the filter holds them (`f32`,
    /// in `f64`).
    pub fn coefficients(&self, i: usize) -> ([f64; 2], [f64; 2]) {
        let n = self.n[i];
        let d = self.d[i];
        ([f64::from(n[0]), f64::from(n[1])], [f64::from(d[0]), f64::from(d[1])])
    }

    /// The gain the loop settles to (damping multiplies it).
    pub fn set_gain_target(&mut self, g: f32) {
        self.g_target = g.min((1.0 - MIN_LOSS) as f32);
    }

    /// The DC gain after rounding to `f32`, in `f64` (must stay below 1).
    pub fn dc_gain(&self) -> f64 {
        let mut g = f64::from(self.g_target);
        for i in 0..LOSS_SECTIONS {
            let (n, d) = (&self.n[i], &self.d[i]);
            g *= (1.0 + f64::from(n[0]) + f64::from(n[1])) / (1.0 + f64::from(d[0]) + f64::from(d[1]));
        }
        g
    }

    /// Silence the state (the gain is kept).
    pub fn reset(&mut self) {
        self.s = [[0.0; 2]; LOSS_SECTIONS];
        self.g_now = self.g_target;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        self.g_now += (self.g_target - self.g_now) * self.slew;
        let mut v = self.g_now * x;
        for i in 0..LOSS_SECTIONS {
            let y = flush(v + self.s[i][0]);
            self.s[i][0] = flush(self.n[i][0] * v - self.d[i][0] * y + self.s[i][1]);
            self.s[i][1] = flush(self.n[i][1] * v - self.d[i][1] * y);
            v = y;
        }
        v
    }
}

/// Two pi.
pub const TWO_PI: f64 = 2.0 * PI;

#[cfg(test)]
mod tests {
    use super::*;

    fn targets_from(curve: &T60Curve, f1: f64, fs: f64, n: usize) -> Vec<(f64, f64)> {
        (1..=n)
            .map(|k| {
                let f = f1 * k as f64;
                (TWO_PI * f / fs, period_gain(f1, curve.at(f)))
            })
            .collect()
    }

    fn one_poles(g: f64, p1: f64, p2: f64) -> LossFit {
        let one = |p: f64| Section { n: [0.0; 2], d: [-p, 0.0] };
        LossFit { g, sec: [one(p1), one(p2), Section::UNITY], rms_rel_err: 0.0 }
    }

    #[test]
    fn t60_curve_interpolates_log_log_and_clamps() {
        let c = T60Curve::two_point(100.0, 8.0, 3200.0, 0.5);
        assert!((c.at(100.0) - 8.0).abs() < 1e-9);
        assert!((c.at(3200.0) - 0.5).abs() < 1e-9);
        assert!((c.at(10.0) - 8.0).abs() < 1e-9 && (c.at(20000.0) - 0.5).abs() < 1e-9);
        // geometric midpoint in frequency gives the geometric mean of the T60s
        assert!((c.at(565.685_424_949) - 2.0).abs() < 1e-6);
        assert_eq!(T60Curve::constant(3.0).at(1234.0), 3.0);
    }

    #[test]
    fn section_roots_stay_inside_the_unit_circle() {
        // every coefficient pair the parametrisation can give: z^2 + a1 z + a2 has its roots inside (Schur-Cohn)
        let mut seed = 12345u64;
        for _ in 0..20000 {
            let mut x = [0.0f64; 4];
            for v in &mut x {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *v = ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 16.0;
            }
            let s = Section::from_params(&x);
            for c in [s.d, s.n] {
                assert!(c[1].abs() < 1.0 && c[0].abs() < 1.0 + c[1], "{x:?} -> {s:?}");
            }
        }
    }

    #[test]
    fn fit_recovers_a_model_curve_exactly() {
        // targets generated by the filter family itself
        let fit0 = one_poles(0.9985 * 0.65, 0.35, 0.0); // unity DC: the loss is never negative
        let fs = 48000.0;
        let f1 = 110.0;
        let t: Vec<(f64, f64)> = (1..=20)
            .map(|k| {
                let w = TWO_PI * f1 * k as f64 / fs;
                (w, libm::exp(-fit0.nepers(w)))
            })
            .collect();
        let fit = fit_loss(&t, TWO_PI * f1 / fs, 0.125 * fs / f1);
        assert!(fit.rms_rel_err < 1e-2, "{fit:?}");
        for k in [1usize, 5, 10, 20] {
            let w = TWO_PI * f1 * k as f64 / fs;
            assert!((fit.t60_at(f1, w) / fit0.t60_at(f1, w) - 1.0).abs() < 1e-2);
        }
    }

    #[test]
    fn fit_t60_per_partial_within_target_for_physical_curves() {
        // T60 = 1 / (1/t0 + (f/fc)^2 / t1): constant-rate plus frequency-squared loss; two poles follow it
        let fs = 48000.0;
        for &(f1, t0) in &[(41.2, 12.0), (110.0, 6.0), (440.0, 3.0), (1000.0, 1.5)] {
            let nmax = ((0.45 * fs / f1) as usize).min(20);
            let t60 = |f: f64| 1.0 / (1.0 / t0 + (f / 900.0) * (f / 900.0) / 3.0);
            let t: Vec<(f64, f64)> =
                (1..=nmax).map(|k| (TWO_PI * f1 * k as f64 / fs, period_gain(f1, t60(f1 * k as f64)))).collect();
            let fit = fit_loss(&t, TWO_PI * f1 / fs, 0.125 * fs / f1);
            for k in 1..=nmax {
                let f = f1 * k as f64;
                if t60(f) < 0.02 {
                    continue; // inaudible in a tenth of a blink
                }
                let got = fit.t60_at(f1, TWO_PI * f / fs);
                let tol = if k <= 10 { 0.10 } else { 0.25 };
                // the highest fundamentals only see 20 partials up to 0.45 fs: allow their ends more
                let tol = if f1 >= 1000.0 { tol + 0.3 } else { tol };
                assert!((got / t60(f) - 1.0).abs() < tol, "f1 {f1} k {k}: {got} vs {}", t60(f));
            }
            assert!(fit.g < 1.0 - MIN_LOSS * 0.99);
        }
    }

    #[test]
    fn fit_is_passive_and_within_the_phase_bound() {
        // a loss that rises steeply with frequency (the shape the one-poles could not follow), at several fundamentals
        let fs = 48000.0;
        for &(f1, curve) in &[
            (41.2, T60Curve::from_points(&[(40.0, 3.2), (400.0, 2.4), (1600.0, 1.5), (5000.0, 0.7)])),
            (330.0, T60Curve::from_points(&[(40.0, 3.2), (400.0, 2.4), (1600.0, 1.5), (5000.0, 0.7)])),
            (1200.0, T60Curve::from_points(&[(40.0, 3.2), (400.0, 2.4), (1600.0, 1.5), (5000.0, 0.7)])),
        ] {
            let nmax = ((0.45 * fs / f1) as usize).min(20);
            let t = targets_from(&curve, f1, fs, nmax);
            let (w1, maxd) = (TWO_PI * f1 / fs, 0.125 * fs / f1);
            let fit = fit_loss(&t, w1, maxd);
            // sup of |H| over the circle, on a fine grid
            let mut sup = f64::MIN;
            for i in 0..=4096 {
                let w = PI * i as f64 / 4096.0;
                sup = sup.max(-fit.nepers(w));
            }
            assert!(sup <= -0.5 * PASSIVE_MARGIN, "f1 {f1}: sup ln|H| {sup}");
            assert!(fit.phase_delay(w1) <= maxd * (1.0 + 1e-3), "f1 {f1}: phase delay {}", fit.phase_delay(w1));
        }
    }

    #[test]
    fn runtime_filter_is_the_design() {
        // a steady sine through the runtime filter: its gain and phase delay are the design's at that frequency
        let fs = 48000.0;
        let t: Vec<(f64, f64)> =
            (1..=12).map(|k| (TWO_PI * 200.0 * k as f64 / fs, period_gain(200.0, 2.0 / (1.0 + 0.1 * k as f64)))).collect();
        let fit = fit_loss(&t, TWO_PI * 200.0 / fs, 0.125 * fs / 200.0);
        let mut f = LossFilter::new(&fit, fs);
        for &k in &[1.0f64, 4.0, 9.0] {
            let w = TWO_PI * 200.0 * k / fs;
            f.reset();
            let n = 20000usize;
            let (mut scc, mut scs, mut sss, mut syc, mut sys) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for i in 0..n {
                let (s, co) = libm::sincos(w * i as f64);
                let y = f64::from(f.tick(co as f32));
                if i >= n - 4000 {
                    // least squares of y on cos and sin (the input is cos: the output's phase is the design's)
                    scc += co * co;
                    scs += co * s;
                    sss += s * s;
                    syc += y * co;
                    sys += y * s;
                }
            }
            let det = scc * sss - scs * scs;
            let a = (syc * sss - sys * scs) / det;
            let b = (sys * scc - syc * scs) / det;
            // y = a cos(w i) + b sin(w i) = amp cos(w i + phi), phi = atan2(-b, a)
            let amp = libm::sqrt(a * a + b * b);
            let want = libm::exp(-fit.nepers(w));
            assert!((amp / want - 1.0).abs() < 2e-3, "k {k}: amplitude {amp} vs design {want}");
            let delay = -libm::atan2(-b, a) / w;
            let want_delay = fit.phase_delay(w);
            assert!((delay - want_delay).abs() < 2e-2, "k {k}: delay {delay} vs design {want_delay}");
        }
    }

    #[test]
    fn the_whole_cascade_stays_passive_after_f32_rounding() {
        // real fits (the gain is a normalisation of the sections, not the DC gain: a helper that builds `g / (1 - p)`
        // sections proves nothing about them): several curves, pitches and rates, each fitted at 48 kHz and carried to
        // the rate by `at_rate`, then rounded to the runtime's `f32`: the DC gain and the gain at every frequency of a
        // fine grid, computed from the rounded coefficients, stay below 1
        let curves = [
            T60Curve::two_point(100.0, 8.0, 4000.0, 0.8),
            T60Curve::from_points(&[(40.0, 3.2), (400.0, 2.4), (1600.0, 1.5), (5000.0, 0.7)]),
            T60Curve::from_points(&[(100.0, 15.0), (400.0, 6.0), (2000.0, 2.7), (4000.0, 2.3)]),
            T60Curve::constant(4.0),
        ];
        for curve in &curves {
            for &f1 in &[41.2, 98.0, 261.6, 880.0, 2093.0] {
                for &fs in &[44_100.0, 48_000.0, 96_000.0, 192_000.0] {
                    let ratio = fs / 48_000.0;
                    let n = 20.min((0.45 * 48_000.0 / f1) as usize).max(3);
                    let t: Vec<(f64, f64)> = (1..=n)
                        .map(|k| {
                            let f = f1 * k as f64;
                            (warp_angle(TWO_PI * f / fs, ratio), period_gain(f1, curve.at(f)))
                        })
                        .collect();
                    let w1 = warp_angle(TWO_PI * f1 / fs, ratio);
                    let fit = fit_loss_weighted(&t, &vec![1.0; t.len()], w1, 0.125 * 48_000.0 / f1).at_rate(ratio);
                    let f = LossFilter::new(&fit, fs);
                    assert!(f.dc_gain() < 1.0, "f1 {f1} fs {fs}: DC gain {}", f.dc_gain());
                    // the gain of the rounded cascade at every frequency of a fine grid
                    let mut peak = 0.0f64;
                    for i in 0..4096 {
                        let w = PI * (i as f64 + 0.5) / 4096.0;
                        let mut h = f64::from(f.gain_target());
                        for sec in 0..LOSS_SECTIONS {
                            let (n, d) = f.coefficients(sec);
                            let (c1, s1, c2, s2) = (libm::cos(w), libm::sin(w), libm::cos(2.0 * w), libm::sin(2.0 * w));
                            let (nr, ni) = (1.0 + n[0] * c1 + n[1] * c2, -(n[0] * s1 + n[1] * s2));
                            let (dr, di) = (1.0 + d[0] * c1 + d[1] * c2, -(d[0] * s1 + d[1] * s2));
                            h *= libm::sqrt((nr * nr + ni * ni) / (dr * dr + di * di));
                        }
                        peak = peak.max(h);
                    }
                    assert!(peak < 1.0, "f1 {f1} fs {fs}: peak gain {peak} of the rounded cascade");
                }
            }
        }
    }

    #[test]
    fn filter_decays_and_is_denormal_safe() {
        let mut f = LossFilter::new(&one_poles(0.99, 0.4, 0.0), 48000.0);
        let mut y = f.tick(1.0);
        let mut last = y.abs();
        for _ in 0..20000 {
            y = f.tick(0.0);
            assert!(y.abs() <= last + 1e-12 || y.abs() < 1e-3);
            last = y.abs().max(0.0);
        }
        assert_eq!(y, 0.0, "flushed to exact zero, not denormal");
        // DC through the filter settles to the DC gain g / (1 - p)
        let mut f = LossFilter::new(&one_poles(0.9, 0.5, 0.0), 48000.0);
        let mut y = 0.0;
        for _ in 0..5000 {
            y = f.tick(1.0);
        }
        assert!((f64::from(y) - 1.8).abs() < 1e-5);
    }

    #[test]
    fn pole_limit_bounds_the_phase_delay() {
        let w1 = TWO_PI * 2000.0 / 48000.0;
        let p = max_pole_for_delay(w1, 2.0);
        assert!((onepole_phase_delay(p, w1) - 2.0).abs() < 1e-6);
    }
}
