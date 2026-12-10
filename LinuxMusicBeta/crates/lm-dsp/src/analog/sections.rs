//! The equation models' building blocks: a section, one analog biquad H(s) = K (s^2 + s wz / Qz + wz^2) / (s^2 +
//! s wp / Qp + wp^2) (a peak has its zeros and poles at one frequency; a shelf, real ones apart), fitted to what a
//! reference circuit measures (`tests/*_fit.rs`); biquads in cascade.

use crate::filters::Biquad;
use crate::math::{exp, log, tan};

/// A section: K (dB), the zeros' and the poles' frequencies (Hz) and Qs
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub gain_db: f64,
    pub fz: f64,
    pub qz: f64,
    pub fp: f64,
    pub qp: f64,
}

impl Section {
    /// No change
    pub const FLAT: Section = Section { gain_db: 0.0, fz: 1000.0, qz: 0.7, fp: 1000.0, qp: 0.7 };

    /// The analog response's magnitude at @p f
    pub fn magnitude(&self, f: f64) -> f64 {
        let k = exp(self.gain_db / 20.0 * core::f64::consts::LN_10);
        let pair = |f0: f64, q: f64| {
            let (re, im) = (f0 * f0 - f * f, f * f0 / q);
            (re * re + im * im).sqrt()
        };
        k * pair(self.fz, self.qz) / pair(self.fp, self.qp)
    }

    /// The digital biquad at @p rate: the bilinear transform, each pair's frequency prewarped (so that a peak or a
    /// shelf's corner stays where it is near Nyquist)
    pub fn biquad(&self, rate: f64) -> Biquad {
        let warp = |f: f64| 2.0 * rate * tan(core::f64::consts::PI * f.min(0.49 * rate) / rate);
        let (wz, wp) = (warp(self.fz), warp(self.fp));
        let k = exp(self.gain_db / 20.0 * core::f64::consts::LN_10);
        let c = 2.0 * rate;
        // s = c (1 - z^-1) / (1 + z^-1): (s^2 + s w/Q + w^2) -> [c^2 + c w/Q + w^2, 2 (w^2 - c^2), c^2 - c w/Q + w^2]
        let poly = |w: f64, q: f64| [c * c + c * w / q + w * w, 2.0 * (w * w - c * c), c * c - c * w / q + w * w];
        let (b, a) = (poly(wz, self.qz), poly(wp, self.qp));
        Biquad { b0: k * b[0] / a[0], b1: k * b[1] / a[0], b2: k * b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0] }
    }

    /// Between two sections, @p t of the way (the frequencies and Qs geometrically, K in dB)
    pub fn mix(&self, other: &Section, t: f64) -> Section {
        let geo = |a: f64, b: f64| exp(log(a) + (log(b) - log(a)) * t);
        Section {
            gain_db: self.gain_db + (other.gain_db - self.gain_db) * t,
            fz: geo(self.fz, other.fz),
            qz: geo(self.qz, other.qz),
            fp: geo(self.fp, other.fp),
            qp: geo(self.qp, other.qp),
        }
    }
}

/// A filter of sections in cascade, one state per channel
#[derive(Clone, Debug, Default)]
pub struct Cascade {
    biquads: Vec<Biquad>,
    state: Vec<[f64; 2]>,
}

impl Cascade {
    /// @p sections sections (allocates: not on the audio thread)
    pub fn new(sections: usize) -> Self {
        Self { biquads: vec![Biquad::IDENTITY; sections], state: vec![[0.0; 2]; sections] }
    }

    pub fn set(&mut self, i: usize, b: Biquad) {
        self.biquads[i] = b;
    }

    pub fn reset(&mut self) {
        self.state.iter_mut().for_each(|s| *s = [0.0; 2]);
    }

    /// Transposed direct form II
    #[inline]
    pub fn process(&mut self, mut x: f64) -> f64 {
        for (b, s) in self.biquads.iter().zip(self.state.iter_mut()) {
            let y = b.b0 * x + s[0];
            s[0] = b.b1 * x - b.a1 * y + s[1];
            s[1] = b.b2 * x - b.a2 * y;
            x = y;
        }
        x
    }
}

/// Fits a section to a measured magnitude response (dB at frequencies), from a first guess: see [`fit_many`]
pub fn fit(frequencies: &[f64], db: &[f64], guess: Section, rate: f64) -> (Section, f64) {
    let (s, e) = fit_many(frequencies, db, &[guess], rate);
    (s[0], e)
}

/// Fits sections in cascade to a measured magnitude response (dB at frequencies), from first guesses: Nelder and
/// Mead's simplex on the dB error's squares, the frequencies and Qs in logarithms. What is fitted is the digital
/// biquads at @p rate (what plays), their frequencies kept under 0.45 of it and their Qs between 0.05 and 30. The
/// RMS error (dB) with them (for the fit generators, not the audio thread)
pub fn fit_many(frequencies: &[f64], db: &[f64], guesses: &[Section], rate: f64) -> (Vec<Section>, f64) {
    fit_bounded(frequencies, db, guesses, rate, Bounds { highest: 0.45 * rate, lowest_q: 0.05 })
}

/// What a fit's sections may be: their frequencies' ceiling (Hz) and their Qs' floor (a Q under 0.5 splits into two
/// real roots a factor of 1/Q apart: one may land far above the band, where the fit knows nothing)
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub highest: f64,
    pub lowest_q: f64,
}

/// [`fit_many`] within @p bounds (a filter that must keep its response at every rate: no root above the band)
pub fn fit_bounded(
    frequencies: &[f64],
    db: &[f64],
    guesses: &[Section],
    rate: f64,
    bounds: Bounds,
) -> (Vec<Section>, f64) {
    let m = guesses.len();
    let d = 5 * m;
    let to = |s: &[Section]| -> Vec<f64> {
        s.iter().flat_map(|s| [s.gain_db, log(s.fz), log(s.qz), log(s.fp), log(s.qp)]).collect()
    };
    let from = |v: &[f64]| -> Vec<Section> {
        v.chunks(5)
            .map(|v| Section {
                gain_db: v[0],
                fz: exp(v[1]).clamp(5.0, bounds.highest.min(0.45 * rate)),
                qz: exp(v[2]).clamp(bounds.lowest_q, 30.0),
                fp: exp(v[3]).clamp(5.0, bounds.highest.min(0.45 * rate)),
                qp: exp(v[4]).clamp(bounds.lowest_q, 30.0),
            })
            .collect()
    };
    let cost = |v: &[f64]| {
        let b: Vec<Biquad> = from(v).iter().map(|s| s.biquad(rate)).collect();
        frequencies
            .iter()
            .zip(db)
            .map(|(f, d)| {
                let g: f64 = b.iter().map(|b| 20.0 * crate::math::log10(b.magnitude(*f, rate).max(1e-12))).sum();
                (g - d) * (g - d)
            })
            .sum::<f64>()
    };
    let start = to(guesses);
    let mut best: (Vec<f64>, f64) = (start.clone(), cost(&start));
    // (restarted from its best twice: a simplex in ten dimensions stalls)
    for round in 0..3 {
        let base = best.0.clone();
        let mut simplex: Vec<(Vec<f64>, f64)> = (0..=d)
            .map(|i| {
                let mut v = base.clone();
                if i > 0 {
                    v[i - 1] += if (i - 1) % 5 == 0 { 1.0 } else { 0.3 / (1.0 + round as f64) };
                }
                let c = cost(&v);
                (v, c)
            })
            .collect();
        for _ in 0..2000 * m {
            simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
            if simplex[d].1 - simplex[0].1 < 1e-10 {
                break;
            }
            let mut centroid = vec![0.0; d];
            for (v, _) in &simplex[..d] {
                for k in 0..d {
                    centroid[k] += v[k] / d as f64;
                }
            }
            let worst = simplex[d].0.clone();
            let point = |t: f64| -> Vec<f64> { (0..d).map(|k| centroid[k] + t * (worst[k] - centroid[k])).collect() };
            let r = point(-1.0);
            let fr = cost(&r);
            if fr < simplex[0].1 {
                let e = point(-2.0);
                let fe = cost(&e);
                simplex[d] = if fe < fr { (e, fe) } else { (r, fr) };
            } else if fr < simplex[d - 1].1 {
                simplex[d] = (r, fr);
            } else {
                let c = point(0.5);
                let fc = cost(&c);
                if fc < simplex[d].1 {
                    simplex[d] = (c, fc);
                } else {
                    let first = simplex[0].0.clone();
                    for (v, f) in simplex.iter_mut().skip(1) {
                        for k in 0..d {
                            v[k] = first[k] + 0.5 * (v[k] - first[k]);
                        }
                        *f = cost(v);
                    }
                }
            }
        }
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        if simplex[0].1 < best.1 {
            best = simplex[0].clone();
        }
    }
    (from(&best.0), (best.1 / frequencies.len() as f64).sqrt())
}
