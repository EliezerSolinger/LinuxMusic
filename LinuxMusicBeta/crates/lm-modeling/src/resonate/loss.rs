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
pub const LOSS_SECTIONS: usize = 4;

/// Passivity margin: `|H(w)| <= exp(-PASSIVE_MARGIN)` at every frequency (nepers). Also the floor of the fundamental's
/// loss per pass, which caps the T60 at `LN_1000 / (PASSIVE_MARGIN f_1)` (690 s at 1 kHz).
pub const PASSIVE_MARGIN: f64 = 1e-5;

/// Points of the grid the passivity peak is searched on (refined afterwards).
const GRID: usize = 128;
/// Most partials a loss fit takes.
const MAX_TARGETS: usize = 64;
/// Number of points of a dense floor (the angles `pi i / (FLOOR_POINTS - 1)`, see [`fit_loss_floored`]).
pub const FLOOR_POINTS: usize = GRID;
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

/// The loss offset in nepers: the fit's, raised to the passivity bound if it is below it.
fn offset(sec: &[Section; LOSS_SECTIONS], lam: f64, grid: &Grid) -> f64 {
    lam.max(peak_log(sec, grid) + PASSIVE_MARGIN)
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
    let lam = offset(&sec, lam, grid);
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

/// Starts the fit from the one-poles (and, when no previous fit is given, from perturbed copies of it until one is
/// exact: the loss fit has local minima, and a single descent from the one-poles can stall far from the targets).
/// The perturbations come from a fixed sequence, so a design is reproducible.
// ---------------------------------------------------------------------------------------------------------------
// The shelf fit and the dead band: a structured loss filter with one optimum.
//
// The loss of a string loop has two parts. In the band of the partials it is a smooth, slowly rising curve of frequency
// (the T60 falls from the fundamental to the top of the string's range by a factor of a few). Above the top partial the
// design asks for a floor (the physical `f^2` extension of the decay: nothing above the range may ring on).
//
// A general second-order cascade can imitate the partials' curve in many ways (13 coefficients for about 20 smooth
// targets: pole-zero pairs that nearly cancel, sections that swap), and a fit with that freedom has no isolated optimum:
// what it returns moves with the last bit of its input. And a fit asked for both the partials and the floor trades one
// against the other, differently at every rate.
//
// So the two jobs are separate. The floor is met by the last section, `dead_band`: a Butterworth low-pass of the second
// order (a closed form), whose corner is the highest one that still loses at every grid angle at least what the floor asks
// (the loss of the low-pass is `0.5 ln(1 + (tan(w/2)/tan(w_c/2))^4)`, so the corner follows from each point of the floor
// at once). Its loss in the band of the partials is known exactly and is taken out of the targets. The rest is fitted
// by *shelves*: each is a real pole `p_i` and a real zero `q_i` (`ln |1 - p e^{-jw}| - ln |1 - q e^{-jw}|`), a smooth step
// of the loss at the corner `1 - p_i` whose height is the gap between the pole's and the zero's `a = -ln(1 - root)`. The
// corners sit at fixed places relative to the fundamental, so the loss is `lam + sum_i h_i phi_i(w)` for small heights,
// the offset and the heights are the only unknowns, and with the penalties of the passivity and of the phase delay as
// smooth one-sided terms the problem is convex with one minimum: a Levenberg-Marquardt from zero heights finds it.

/// Corners of the shelves, from `CORNER_LO` to `CORNER_HI` times the fundamental's angle (but at most `CORNER_TOP` rad).
const CORNER_LO: f64 = 1.1;
const CORNER_HI: f64 = 18.0;
const CORNER_TOP: f64 = 0.8;
/// Shelves: a pole and a zero each, two of each to a section (so `SHELVES / 2` of the sections; the last is the dead
/// band). More shelves fit the partials closer, and make the fit's minimum less sharp: with four, a 1e-12 change of its
/// input moves the loss by under 1e-7 (five: 2e-5, six: 5e-4).
const SHELVES: usize = 4;
/// Coordinates: the offset and the heights.
const NH: usize = 1 + SHELVES;
const A_MIN: f64 = 1e-4;
/// The largest root, `1 - e^{-A_MAX}` = 0.9995.
const A_MAX: f64 = 7.6;
const SHELF_ITERS: usize = 100;
/// Rows that keep the loss below the fundamental at least what the floor asks there (at `0 ..= 0.9` of its angle).
const LOW_ROWS: usize = 4;
/// The most rows the problem has (no allocation: a design made on the audio thread, in the slow path, must not allocate).
const ROWS_MAX: usize = MAX_TARGETS + 1 + GRID + SHELVES + LOW_ROWS;
const GN_POLISH: usize = 4;

fn root_of(a: f64) -> f64 {
    1.0 - libm::exp(-a.clamp(A_MIN, A_MAX))
}

/// The dead band: its section (the monic `N / D`), its gain and the corner's `tan(w_c / 2)`.
struct DeadBand {
    sec: Section,
    gain: f64,
    omega_c: f64,
}

impl DeadBand {
    /// No dead band: the identity.
    const NONE: DeadBand = DeadBand { sec: Section::UNITY, gain: 1.0, omega_c: f64::INFINITY };

    /// The corner from the floor: `dense[i]` is the least loss at the angle `pi i / (GRID - 1)`; only the angles above
    /// `w_top` (the highest fitted partial, where the loss asked is `l_top`) count.
    fn from_floor(dense: &[f64], w_top: f64, l_top: f64) -> DeadBand {
        let step = PI / (GRID - 1) as f64;
        let mut omega_c = f64::INFINITY;
        for (i, &need) in dense.iter().enumerate() {
            let w = step * i as f64;
            // what the shelves leave to it: the floor above the loss they hold past the top partial (flat, the last
            // corner being at the top of the band)
            let excess = need - l_top;
            if excess > 0.0 && w > w_top && w < PI * 0.999 {
                // `0.5 ln(1 + x^4) >= excess` for `x = tan(w/2) / omega_c`
                let x_min = libm::pow(libm::exp(2.0 * excess) - 1.0, 0.25);
                omega_c = omega_c.min(libm::tan(0.5 * w) / x_min);
            }
        }
        if !omega_c.is_finite() {
            return Self::NONE;
        }
        let r2 = core::f64::consts::SQRT_2;
        let (o, o2) = (omega_c, omega_c * omega_c);
        let den = 1.0 + r2 * o + o2;
        DeadBand {
            sec: Section { n: [2.0, 1.0], d: [2.0 * (o2 - 1.0) / den, (1.0 - r2 * o + o2) / den] },
            gain: o2 / den,
            omega_c,
        }
    }

    /// The loss in nepers at the angle `w`.
    fn loss(&self, w: f64) -> f64 {
        if !self.omega_c.is_finite() {
            return 0.0;
        }
        let x = libm::tan(0.5 * w) / self.omega_c;
        0.5 * libm::log(1.0 + x * x * x * x)
    }
}

/// The shelves' corners as the coordinates `a = -ln(1 - p)` of their poles, for a fundamental at the angle `w1`: a
/// geometric series from just under it up to where the partials end (or `CORNER_TOP` rad: a root nearer the origin than
/// that is no corner of a loss, and the shelves would pile up on one place).
fn corner_coordinates(w1: f64) -> [f64; SHELVES] {
    let lo = CORNER_LO * w1;
    let hi = (CORNER_HI * w1).min(CORNER_TOP).max(3.0 * lo);
    let mut a = [0.0f64; SHELVES];
    for i in 0..SHELVES {
        let corner = lo * libm::pow(hi / lo, i as f64 / (SHELVES - 1) as f64);
        a[i] = (-libm::log(corner.min(0.9))).clamp(A_MIN, A_MAX);
    }
    a
}

/// The sections of shelves (poles `p`, zeros `q`) and a dead band, and the fit they make with the offset `lam`.
fn assemble(p: &[f64; SHELVES], q: &[f64; SHELVES], dead: &DeadBand, lam: f64, grid: &Grid) -> LossFit {
    // the roots, packed two to a section: `(1 - r1 z^-1)(1 - r2 z^-1) = 1 - (r1 + r2) z^-1 + r1 r2 z^-2`
    let (mut poles, mut zeros) = (*p, *q);
    poles.sort_by(|a, b| a.total_cmp(b));
    zeros.sort_by(|a, b| a.total_cmp(b));
    let pack = |roots: &[f64], i: usize| -> [f64; 2] {
        match (roots.get(2 * i), roots.get(2 * i + 1)) {
            (Some(&a), Some(&b)) => [-(a + b), a * b],
            (Some(&a), None) => [-a, 0.0],
            _ => [0.0, 0.0],
        }
    };
    let mut sec = [Section::UNITY; LOSS_SECTIONS];
    for (i, s) in sec.iter_mut().enumerate().take(LOSS_SECTIONS - 1) {
        *s = Section { d: pack(&poles, i), n: pack(&zeros, i) };
    }
    sec[LOSS_SECTIONS - 1] = dead.sec;
    // `H = g prod N / D`: the dead band's gain goes into `g`
    finish(sec, lam - libm::log(dead.gain), grid, 0.0)
}

/// The smooth fit problem of the shelves.
struct ShelfProblem<'a> {
    w: &'a [f64],
    /// What the shelves are to supply at each target: the asked loss less the dead band's.
    l: &'a [f64],
    wt: &'a [f64],
    floor: &'a [bool],
    w1: f64,
    max_delay: f64,
    grid_c: [f64; GRID],
    low_need: f64,
    l_min: f64,
    /// The phase delay of the dead band at the fundamental, samples (the shelves' share of the bound is what is left)
    dead_tau: f64,
    /// The corners' `a`.
    a: [f64; SHELVES],
}

impl ShelfProblem<'_> {
    fn roots(&self, h: &[f64]) -> ([f64; SHELVES], [f64; SHELVES]) {
        let (mut p, mut q) = ([0.0; SHELVES], [0.0; SHELVES]);
        for i in 0..SHELVES {
            p[i] = root_of(self.a[i]);
            q[i] = root_of(self.a[i] - h[i]);
        }
        (p, q)
    }

    /// `ln |D / N|` of the shelves at the angle with cosine `c`.
    fn shape(p: &[f64; SHELVES], q: &[f64; SHELVES], c: f64) -> f64 {
        let (mut num, mut den) = (1.0, 1.0);
        for i in 0..SHELVES {
            num *= 1.0 - 2.0 * p[i] * c + p[i] * p[i];
            den *= 1.0 - 2.0 * q[i] * c + q[i] * q[i];
        }
        0.5 * libm::log(num / den)
    }

    fn rows(&self) -> usize {
        self.w.len() + 1 + GRID + SHELVES + LOW_ROWS
    }

    /// The residuals at `x = [lam, h...]`: the targets' relative errors (a smooth one-sided row for a floor target), the
    /// phase delay at the fundamental, the passivity at every grid point, a faint ridge on the heights (which makes the
    /// minimum strict) and the loss below the fundamental.
    fn eval(&self, x: &[f64; NH], out: &mut [f64]) {
        let (p, q) = self.roots(&x[1..]);
        let lam = x[0];
        let eps = 1e-3;
        let below = |d: f64| 0.5 * (libm::sqrt(d * d + eps * eps) - d);
        let n = self.w.len();
        for k in 0..n {
            let nep = lam + Self::shape(&p, &q, libm::cos(self.w[k]));
            let d = (nep - self.l[k]) / self.l[k];
            out[k] = if self.floor[k] { -self.wt[k].sqrt() * below(d) } else { self.wt[k].sqrt() * d };
        }
        let tau = self.dead_tau
            + (0..SHELVES)
                .map(|i| onepole_phase_delay(p[i], self.w1) - onepole_phase_delay(q[i], self.w1))
                .sum::<f64>();
        let v = (tau - self.max_delay) / self.max_delay;
        out[n] = 100.0 * 0.5 * (libm::sqrt(v * v + eps * eps) + v);
        for i in 0..GRID {
            let nep = lam + Self::shape(&p, &q, self.grid_c[i]);
            out[n + 1 + i] = 10.0 * below((nep - 0.02 * self.l_min) / self.l_min);
        }
        for i in 0..SHELVES {
            out[n + 1 + GRID + i] = 1e-4 * x[1 + i];
        }
        for j in 0..LOW_ROWS {
            let w = 0.9 * self.w1 * j as f64 / (LOW_ROWS - 1) as f64;
            let nep = lam + Self::shape(&p, &q, libm::cos(w));
            out[n + 1 + GRID + SHELVES + j] =
                if self.low_need > 0.0 { -below((nep - self.low_need) / self.low_need) } else { 0.0 };
        }
    }

    fn cost(&self, x: &[f64; NH], buf: &mut [f64]) -> f64 {
        self.eval(x, buf);
        buf[..self.rows()].iter().map(|r| r * r).sum()
    }

    /// Levenberg-Marquardt from zero heights: the minimum of the convex problem.
    fn solve(&self, mut x: [f64; NH]) -> [f64; NH] {
        let rows = self.rows();
        let mut r = [0.0f64; ROWS_MAX];
        let mut c = self.cost(&x, &mut r);
        let mut mu = 1e-3;
        for _ in 0..SHELF_ITERS {
            let mut jac = [[0.0f64; NH]; ROWS_MAX];
            for j in 0..NH {
                let h = 1e-6 * (1.0 + x[j].abs());
                let (mut xp, mut xm) = (x, x);
                xp[j] += h;
                xm[j] -= h;
                let (mut rp, mut rm) = ([0.0f64; ROWS_MAX], [0.0f64; ROWS_MAX]);
                self.eval(&xp, &mut rp);
                self.eval(&xm, &mut rm);
                for i in 0..rows {
                    jac[i][j] = (rp[i] - rm[i]) / (2.0 * h);
                }
            }
            let mut a = [[0.0f64; NH]; NH];
            let mut g = [0.0f64; NH];
            for i in 0..rows {
                for j in 0..NH {
                    g[j] += jac[i][j] * r[i];
                    for k in 0..NH {
                        a[j][k] += jac[i][j] * jac[i][k];
                    }
                }
            }
            let mut accepted = false;
            let mut converged = false;
            for _ in 0..30 {
                let mut aa = a;
                let mut b = [0.0f64; NH];
                for j in 0..NH {
                    aa[j][j] += mu * (a[j][j] + 1e-12);
                    b[j] = -g[j];
                }
                if !solve_small(&mut aa, &mut b) {
                    mu *= 10.0;
                    continue;
                }
                let mut xn = x;
                for j in 0..NH {
                    xn[j] += b[j];
                }
                let mut rn = [0.0f64; ROWS_MAX];
                let cn = self.cost(&xn, &mut rn);
                if cn < c {
                    let step = b.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                    x = xn;
                    r = rn;
                    c = cn;
                    mu = (mu / 3.0).max(1e-12);
                    accepted = true;
                    converged = step <= 1e-13;
                    break;
                }
                mu *= 4.0;
            }
            if !accepted || converged {
                break;
            }
        }
        // the last steps are Gauss-Newton steps taken as they come: the cost no longer tells a better point from a worse
        // one (its noise is above what the flat directions of the problem change it by), the normal equations still do
        for _ in 0..GN_POLISH {
            self.eval(&x, &mut r);
            let mut jac = [[0.0f64; NH]; ROWS_MAX];
            for j in 0..NH {
                let h = 1e-6 * (1.0 + x[j].abs());
                let (mut xp, mut xm) = (x, x);
                xp[j] += h;
                xm[j] -= h;
                let (mut rp, mut rm) = ([0.0f64; ROWS_MAX], [0.0f64; ROWS_MAX]);
                self.eval(&xp, &mut rp);
                self.eval(&xm, &mut rm);
                for i in 0..rows {
                    jac[i][j] = (rp[i] - rm[i]) / (2.0 * h);
                }
            }
            let mut a = [[0.0f64; NH]; NH];
            let mut b = [0.0f64; NH];
            for i in 0..rows {
                for j in 0..NH {
                    b[j] -= jac[i][j] * r[i];
                    for k in 0..NH {
                        a[j][k] += jac[i][j] * jac[i][k];
                    }
                }
            }
            if !solve_small(&mut a, &mut b) {
                break;
            }
            let mut xn = x;
            for j in 0..NH {
                xn[j] += b[j];
            }
            // taken unless it makes the cost worse by more than the noise of its evaluation
            let (c0, c1) = (self.cost(&x, &mut r), self.cost(&xn, &mut r));
            if c1 > c0 * (1.0 + 1e-9) {
                break;
            }
            x = xn;
        }
        x
    }
}

/// The loss fit (see above).
fn fit_core(
    targets: &[(f64, f64)],
    weights: &[f64],
    w1: f64,
    max_delay: f64,
    _prev: Option<&LossFit>,
    dense_in: Option<&[f64]>,
) -> LossFit {
    let n = targets.len().min(MAX_TARGETS);
    if n == 0 {
        return LossFit::flat(1.0 - 1e-3);
    }
    let grid = Grid::new();
    let (mut w, mut l, mut wt) = ([0.0f64; MAX_TARGETS], [0.0f64; MAX_TARGETS], [0.0f64; MAX_TARGETS]);
    let mut floor = [false; MAX_TARGETS];
    for k in 0..n {
        w[k] = targets[k].0;
        l[k] = (-libm::log(targets[k].1.clamp(1e-12, 1.0 - 1e-12))).max(1e-9);
        wt[k] = weights[k].abs();
        floor[k] = weights[k] < 0.0;
    }
    let w_top = w[..n].iter().copied().fold(0.0, f64::max);
    let l_top = (0..n).filter(|&k| w[k] == w_top).map(|k| l[k]).fold(0.0, f64::max);
    let dead = dense_in.map_or(DeadBand::NONE, |d| DeadBand::from_floor(d, w_top, l_top));
    // what the shelves are to supply: the asked loss less the dead band's (kept above a small share of it)
    let mut l_shelf = [0.0f64; MAX_TARGETS];
    for k in 0..n {
        l_shelf[k] = (l[k] - dead.loss(w[k])).max(0.05 * l[k]);
    }
    let low_need = dense_in.map_or(0.0, |d| d[0].max(0.0));
    let l_min = l_shelf[..n].iter().copied().fold(f64::MAX, f64::min);
    let a = corner_coordinates(w1);
    // the weighted mean of the targets' losses: where the offset starts
    let (mut num, mut den) = (0.0, 0.0);
    for k in 0..n {
        if !floor[k] {
            num += wt[k] / l_shelf[k];
            den += wt[k] / (l_shelf[k] * l_shelf[k]);
        }
    }
    let lam0 = if den > 0.0 { num / den } else { l_min };
    let prob = ShelfProblem {
        w: &w[..n],
        l: &l_shelf[..n],
        wt: &wt[..n],
        floor: &floor[..n],
        w1,
        max_delay,
        grid_c: grid.c1,
        low_need,
        l_min,
        dead_tau: -dead.sec.arg(w1) / w1,
        a,
    };
    let mut x0 = [0.0f64; NH];
    x0[0] = lam0;
    let x = prob.solve(x0);
    let (p, q) = prob.roots(&x[1..]);
    let fit = assemble(&p, &q, &dead, x[0], &grid);
    LossFit { rms_rel_err: fit_error(&fit, targets, weights), ..fit }
}

/// Solves a small system in place (Gaussian elimination with partial pivoting); `false` if singular.
fn solve_small(a: &mut [[f64; NH]; NH], rhs: &mut [f64; NH]) -> bool {
    for c in 0..NH {
        let piv = (c..NH).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap_or(c);
        if a[piv][c].abs() < 1e-300 {
            return false;
        }
        a.swap(c, piv);
        rhs.swap(c, piv);
        for r in c + 1..NH {
            let f = a[r][c] / a[c][c];
            for k in c..NH {
                a[r][k] -= f * a[c][k];
            }
            rhs[r] -= f * rhs[c];
        }
    }
    for i in (0..NH).rev() {
        let mut v = rhs[i];
        for k in i + 1..NH {
            v -= a[i][k] * rhs[k];
        }
        rhs[i] = v / a[i][i];
    }
    true
}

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

/// [`fit_loss_weighted`] with every target weighted equally.
pub fn fit_loss(targets: &[(f64, f64)], w1: f64, max_delay: f64) -> LossFit {
    let ones = [1.0f64; MAX_TARGETS];
    fit_loss_weighted(targets, &ones[..targets.len().min(MAX_TARGETS)], w1, max_delay)
}

/// The runtime loop filter: gain (slewed, for damping) times the sections.
///
/// A section whose roots are all real (the shelves of the fit) is run as two first-order sections in *delta form*. The
/// roots of a loss filter sit a hair from `z = 1` (a corner at a few hundred hertz at 192 kHz is `1 - p` = 1e-3), and in
/// the coefficients of a biquad (`d1` near -2, `d2` near 1) a single-precision rounding is as large as the difference of
/// the pole and the zero that makes the shelf (a loss error of 3 % at 192 kHz). With `a = 1 - p` and `b = 1 - q`,
/// `y = x + u`, `u[n] = (1 - a) u[n-1] + (b - a) x[n-1]` carries only the small numbers, each with its full relative
/// precision. The other sections (complex roots: the dead band's) are transposed direct form II.
#[derive(Clone, Copy, Debug)]
pub struct LossFilter {
    g_now: f32,
    g_target: f32,
    slew: f32,
    /// Per section: delta form (two first-order sections) or direct form
    delta: [bool; LOSS_SECTIONS],
    /// Delta form: the pole's `a`, the gap `b - a` of the zero's, per first-order section (two to a section), and the state
    /// `u` and the last input
    fa: [[f32; 2]; LOSS_SECTIONS],
    fg: [[f32; 2]; LOSS_SECTIONS],
    fu: [[f32; 2]; LOSS_SECTIONS],
    fx: [[f32; 2]; LOSS_SECTIONS],
    /// Direct form
    n: [[f32; 2]; LOSS_SECTIONS],
    d: [[f32; 2]; LOSS_SECTIONS],
    s: [[f32; 2]; LOSS_SECTIONS],
    /// The fit's sections, in double precision (for `coefficients` and `dc_gain`)
    sec: [Section; LOSS_SECTIONS],
}

/// The two roots of `1 + c1 z^-1 + c2 z^-2`, as `1 - r` (`a`), when they are real; the smaller first.
fn deltas(c1: f64, c2: f64) -> Option<[f64; 2]> {
    // with `z = 1 - a`: `a^2 - (2 + c1) a + (1 + c1 + c2) = 0` (both terms are small and exact when the roots are near 1)
    let (sum, prod) = (2.0 + c1, 1.0 + c1 + c2);
    let disc = sum * sum - 4.0 * prod;
    if disc < 0.0 {
        return None;
    }
    let r = libm::sqrt(disc);
    // the larger root by the sum, the smaller from the product: no cancellation
    let big = 0.5 * (sum + libm::copysign(r, sum));
    let small = if big != 0.0 { prod / big } else { 0.0 };
    let mut out = [small, big];
    out.sort_by(|a, b| a.total_cmp(b));
    Some(out)
}

impl LossFilter {
    /// From a fit; `rate_hz` the sample rate (the gain glides with a 2 ms time constant).
    pub fn new(fit: &LossFit, rate_hz: f64) -> Self {
        let mut f = Self {
            g_now: 0.0,
            g_target: 0.0,
            slew: 0.0,
            delta: [false; LOSS_SECTIONS],
            fa: [[0.0; 2]; LOSS_SECTIONS],
            fg: [[0.0; 2]; LOSS_SECTIONS],
            fu: [[0.0; 2]; LOSS_SECTIONS],
            fx: [[0.0; 2]; LOSS_SECTIONS],
            n: [[0.0; 2]; LOSS_SECTIONS],
            d: [[0.0; 2]; LOSS_SECTIONS],
            s: [[0.0; 2]; LOSS_SECTIONS],
            sec: [Section::UNITY; LOSS_SECTIONS],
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
        self.sec = fit.sec;
        for i in 0..LOSS_SECTIONS {
            let s = fit.sec[i];
            match (deltas(s.d[0], s.d[1]), deltas(s.n[0], s.n[1])) {
                (Some(a), Some(b)) => {
                    self.delta[i] = true;
                    for j in 0..2 {
                        self.fa[i][j] = a[j] as f32;
                        self.fg[i][j] = (b[j] - a[j]) as f32;
                    }
                }
                _ => {
                    self.delta[i] = false;
                    self.n[i] = [s.n[0] as f32, s.n[1] as f32];
                    self.d[i] = [s.d[0] as f32, s.d[1] as f32];
                }
            }
        }
        self.g_target = (fit.g as f32).min((1.0 - MIN_LOSS) as f32);
        self.g_now = self.g_target;
        self.slew = (1.0 - libm::exp(-1.0 / (0.002 * rate_hz))) as f32;
    }

    /// The gain target as the filter holds it (`f32`).
    pub fn gain_target(&self) -> f32 {
        self.g_target
    }

    /// The coefficients `(n, d)` of section `i` as the fit gave them (double precision).
    pub fn coefficients(&self, i: usize) -> ([f64; 2], [f64; 2]) {
        (self.sec[i].n, self.sec[i].d)
    }

    /// New gain target (the damper); the gain glides to it.
    pub fn set_gain_target(&mut self, g: f32) {
        self.g_target = g.min((1.0 - MIN_LOSS) as f32);
    }

    /// DC gain of the whole filter (the gain target times the sections').
    pub fn dc_gain(&self) -> f64 {
        let mut g = f64::from(self.g_target);
        for s in &self.sec {
            g *= (1.0 + s.n[0] + s.n[1]) / (1.0 + s.d[0] + s.d[1]);
        }
        g
    }

    /// Clears the state; the gain goes to its target at once.
    pub fn reset(&mut self) {
        self.s = [[0.0; 2]; LOSS_SECTIONS];
        self.fu = [[0.0; 2]; LOSS_SECTIONS];
        self.fx = [[0.0; 2]; LOSS_SECTIONS];
        self.g_now = self.g_target;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        self.g_now += (self.g_target - self.g_now) * self.slew;
        let mut v = self.g_now * x;
        for i in 0..LOSS_SECTIONS {
            if self.delta[i] {
                for j in 0..2 {
                    // y = x + u; u' = (1 - a) u + (b - a) x
                    let u = self.fu[i][j];
                    let y = v + u;
                    self.fu[i][j] = flush64f(u - self.fa[i][j] * u + self.fg[i][j] * v);
                    v = y;
                }
            } else {
                let y = flush64f(v + self.s[i][0]);
                self.s[i][0] = flush64f(self.n[i][0] * v - self.d[i][0] * y + self.s[i][1]);
                self.s[i][1] = flush64f(self.n[i][1] * v - self.d[i][1] * y);
                v = y;
            }
        }
        v
    }
}

#[inline]
fn flush64f(x: f32) -> f32 {
    if x.abs() < f32::MIN_POSITIVE { 0.0 } else { x }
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
        LossFit { g, sec: [one(p1), one(p2), Section::UNITY, Section::UNITY], rms_rel_err: 0.0 }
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
    fn fit_recovers_a_model_curve_exactly() {
        // targets generated by the filter family itself: shelves at the fit's corners
        let (fs, f1) = (48000.0, 110.0);
        let w1 = TWO_PI * f1 / fs;
        let a = corner_coordinates(w1);
        let h = [0.004, 0.012, -0.003, 0.006];
        let (mut p, mut q) = ([0.0; SHELVES], [0.0; SHELVES]);
        for i in 0..SHELVES {
            p[i] = root_of(a[i]);
            q[i] = root_of(a[i] - h[i]);
        }
        let fit0 = assemble(&p, &q, &DeadBand::NONE, 0.015, &Grid::new());
        let t: Vec<(f64, f64)> = (1..=20)
            .map(|k| {
                let w = TWO_PI * f1 * k as f64 / fs;
                (w, libm::exp(-fit0.nepers(w)))
            })
            .collect();
        let fit = fit_loss(&t, w1, 0.125 * fs / f1);
        assert!(fit.rms_rel_err < 1e-3, "{fit:?}");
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
            let t60 = |f: f64| 1.0 / (1.0 / t0 + (f / 900.0) * (f / 900.0) / 3.0);
            // the partials that live long enough to be fitted: the design gives the ones that die within a tenth of a second
            // (a hundredfold more loss than the fundamental's) to the dead band and the floor
            let nmax =
                (((0.45 * fs / f1) as usize).min(20)).min((1..=20).take_while(|&k| t60(f1 * k as f64) >= 0.1).count());
            let t: Vec<(f64, f64)> =
                (1..=nmax).map(|k| (TWO_PI * f1 * k as f64 / fs, period_gain(f1, t60(f1 * k as f64)))).collect();
            // the weights the design gives (the fundamental carries eight times a high partial's)
            let weights: Vec<f64> = (1..=nmax).map(|k| if k == 1 { 8.0 } else { 3.0 + 6.0 / k as f64 }).collect();
            let fit = fit_loss_weighted(&t, &weights, TWO_PI * f1 / fs, 0.125 * fs / f1);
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
        let t: Vec<(f64, f64)> = (1..=12)
            .map(|k| (TWO_PI * 200.0 * k as f64 / fs, period_gain(200.0, 2.0 / (1.0 + 0.1 * k as f64))))
            .collect();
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
