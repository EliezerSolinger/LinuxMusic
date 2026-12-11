//! The phaser's closed loop, and the largest feedback that keeps it stable. A departure from Guitarix: its loop can leave
//! the unit circle, and a resonance then grows without bound (the loop's own design defect at small widths and high
//! feedback, present in the original at constant settings); the phaser's feedback is limited to the stable region.
//!
//! Guitarix's phaser (`faust-generated/phaser.cc`) is four resonators in cascade, the first fed back from the last
//! through the feedback gain `fb`. With `w = z⁻¹`, `r = exp(-π·width/fs)` and `θ_j = 2π·f_min·notch^j/fs`
//! (`c_j = cos θ_j`), the stages are
//!
//! - `D_j = 1 - 2r·c_j·w + r²·w²` (the resonator's denominator), and
//! - `N_j = r² - 2r·c_j·w + w²` (the numerator that carries stage `j` into stage `j+1`),
//!
//! so the closed loop has the characteristic polynomial `P(w) = D1·D2·D3·D4 - fb·w·N1·N2·N3·N4`. Its poles are
//! `z = 1/w`: the loop is stable when every root `w` of `P` lies outside the unit circle.
//!
//! The LFO moves the angle between the sweep's bottom and its top (`f_min` to `f_max` in the formula above, with
//! `θ_j` at the frequency the LFO is at): a time-varying loop. It is taken stable when it is stable at every frequency
//! of the sweep (sampled, [`SWEEP_POINTS`]), which is what the sweep needs; the sweep's own rate is not modelled. The
//! code keeps to fixed-size arrays: it runs while a parameter moves, on the audio thread, where nothing allocates.

use std::f64::consts::PI;

/// Stable when every pole is inside this radius. Not a margin for the resonators (at width 10 Hz their own poles sit at
/// radius 0.99934): only the strict side of the unit circle, so that a loop at the edge is not called stable
const POLE_RADIUS: f64 = 0.99999;

/// The degree of `P` (four resonators of two poles, and the feedback's one delay)
const DEGREE: usize = 9;

/// The frequencies of the sweep at which the loop is checked, the ends included
const SWEEP_POINTS: usize = 9;

/// What the loop depends on
#[derive(Clone, Copy, Debug)]
pub struct Loop {
    /// The resonators' bandwidth (Hz): `r = exp(-π·width/fs)`
    pub width: f64,
    /// The sweep's bottom notch frequency (Hz)
    pub min_hz: f64,
    /// The sweep's top notch frequency (Hz): the sweep is from the bottom to it when it is above the bottom
    pub max_hz: f64,
    /// The notch frequency's factor from one resonator to the next
    pub notch: f64,
    pub sample_rate: f64,
}

#[cfg(test)]
/// A complex number (re, im)
type C = (f64, f64);

#[cfg(test)]
fn cmul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

#[cfg(test)]
fn cdiv(a: C, b: C) -> C {
    let d = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d)
}

#[cfg(test)]
fn cabs(a: C) -> f64 {
    a.0.hypot(a.1)
}

/// The polynomial `p` (`len` coefficients, from the constant term up) times the quadratic `q`, in place: `len + 2`
/// coefficients after
fn mul_quad(p: &mut [f64; DEGREE + 1], len: usize, q: [f64; 3]) {
    // from the top down: each coefficient reads only lower ones, not yet replaced
    for i in (0..len + 2).rev() {
        let a = if i < len { p[i] } else { 0.0 };
        let b = if i >= 1 && i - 1 < len { p[i - 1] } else { 0.0 };
        let c = if i >= 2 && i - 2 < len { p[i - 2] } else { 0.0 };
        p[i] = a * q[0] + b * q[1] + c * q[2];
    }
}

/// Whether every root of the real polynomial `b` (coefficients from the constant term up, degree `n`) lies strictly
/// inside the unit circle: the Schur–Cohn test, each step reducing the degree by one. No allocation, a few dozen
/// multiplications
fn schur_cohn_inside(b: &mut [f64; DEGREE + 1], mut n: usize) -> bool {
    let mut t = [0.0; DEGREE + 1];
    while n > 0 {
        let (a0, an) = (b[0], b[n]);
        if !(an.abs() > a0.abs()) {
            return false;
        }
        // an·p(z) - a0·z^n·p(1/z): its constant term is zero, and dividing by z gives the next, degree n - 1
        for k in 1..=n {
            t[k] = an * b[k] - a0 * b[n - k];
        }
        for j in 0..n {
            b[j] = t[j + 1];
        }
        n -= 1;
    }
    true
}

/// The roots of a polynomial of degree `DEGREE` (coefficients from the constant term up), by Durand–Kerner (for the
/// tests: the audio thread uses [`schur_cohn_inside`])
#[cfg(test)]
fn roots(p: &[f64; DEGREE + 1]) -> [C; DEGREE] {
    let lead = p[DEGREE];
    let eval = |z: C| {
        p.iter().rev().fold((0.0, 0.0), |acc, &c| {
            let m = cmul(acc, z);
            (m.0 + c / lead, m.1)
        })
    };
    let mut z = [(0.0, 0.0); DEGREE];
    let mut start = (1.0, 0.0);
    for zk in &mut z {
        *zk = start;
        start = cmul(start, (0.4, 0.9));
    }
    for _ in 0..500 {
        let mut largest: f64 = 0.0;
        for k in 0..DEGREE {
            let mut denom = (1.0, 0.0);
            for (j, zj) in z.iter().enumerate() {
                if j != k {
                    denom = cmul(denom, (z[k].0 - zj.0, z[k].1 - zj.1));
                }
            }
            let step = cdiv(eval(z[k]), denom);
            z[k] = (z[k].0 - step.0, z[k].1 - step.1);
            largest = largest.max(cabs(step));
        }
        if largest < 1e-13 {
            break;
        }
    }
    z
}

impl Loop {
    /// The closed loop's polynomial `P(w)` at feedback `fb`, with the notch at `hz`, from the constant term up
    fn polynomial(&self, hz: f64, fb: f64) -> [f64; DEGREE + 1] {
        let r = libm::exp(-PI * self.width / self.sample_rate);
        let mut dens = [0.0; DEGREE + 1];
        let mut nums = [0.0; DEGREE + 1];
        dens[0] = 1.0;
        nums[0] = 1.0;
        let (mut dlen, mut nlen) = (1, 1);
        for j in 1..=4 {
            let theta = 2.0 * PI * hz * self.notch.powi(j) / self.sample_rate;
            let c = libm::cos(theta);
            mul_quad(&mut dens, dlen, [1.0, -2.0 * r * c, r * r]);
            dlen += 2;
            mul_quad(&mut nums, nlen, [r * r, -2.0 * r * c, 1.0]);
            nlen += 2;
        }
        // P(w) = D1·D2·D3·D4 - fb·w·N1·N2·N3·N4 (the numerators have degree 8, so w·N has degree 9)
        let mut p = dens;
        for (i, x) in nums.iter().take(nlen).enumerate() {
            p[i + 1] -= fb * x;
        }
        p
    }

    /// The smallest modulus of a root of the closed loop's polynomial at the bottom: above 1 when stable (for the tests)
    #[cfg(test)]
    pub fn min_root(&self, fb: f64) -> f64 {
        roots(&self.polynomial(self.min_hz, fb)).into_iter().map(cabs).fold(f64::INFINITY, f64::min)
    }

    /// Whether the closed loop is stable at this feedback with the notch at `hz`: every pole inside radius
    /// [`POLE_RADIUS`]. The poles are the roots `z = 1/w` of the reversed polynomial, scaled by the radius: inside the
    /// unit circle when they are inside the radius
    fn stable_at(&self, hz: f64, fb: f64) -> bool {
        // without feedback the loop is the four resonators, inside the circle (r < 1): the polynomial's degree drops
        // there, and nothing else is asked
        if fb <= 0.0 {
            return true;
        }
        let p = self.polynomial(hz, fb);
        let mut q = [0.0; DEGREE + 1];
        let mut scale = 1.0;
        for j in 0..=DEGREE {
            q[j] = p[DEGREE - j] * scale;
            scale *= POLE_RADIUS;
        }
        schur_cohn_inside(&mut q, DEGREE)
    }

    /// Whether the loop is stable at this feedback at every frequency of the sweep
    pub fn stable(&self, fb: f64) -> bool {
        let top = self.max_hz.max(self.min_hz);
        (0..SWEEP_POINTS).all(|k| {
            let hz = self.min_hz + (top - self.min_hz) * k as f64 / (SWEEP_POINTS - 1) as f64;
            self.stable_at(hz, fb)
        })
    }

    /// The feedback to use: `fb` if the loop is stable at it, else the largest feedback below it that is (by bisection,
    /// taking the loop stable at every feedback from 0 up to its limit)
    pub fn feedback_limit(&self, fb: f64) -> f64 {
        self.feedback_limit_near(fb, fb)
    }

    /// [`Loop::feedback_limit`], warm-started: the bracket is grown from `prev` (the last limit, which the loop moves
    /// from slowly) in steps that double, then bisected to about a 256th of the bracket. A few checks when the limit
    /// has moved little
    pub fn feedback_limit_near(&self, fb: f64, prev: f64) -> f64 {
        if fb <= 0.0 || self.stable(fb) {
            return fb;
        }
        // lo is stable, hi (at first fb) is not
        let (mut lo, mut hi) = (0.0, fb);
        let start = prev.clamp(0.0, fb);
        if self.stable(start) {
            lo = start;
            let mut step = 0.02;
            loop {
                let c = (lo + step).min(hi);
                if c >= hi {
                    break;
                }
                if self.stable(c) {
                    lo = c;
                    step *= 2.0;
                } else {
                    hi = c;
                    break;
                }
            }
        } else {
            hi = start;
            let mut step = 0.02;
            loop {
                let c = (hi - step).max(0.0);
                if c <= 0.0 {
                    break;
                }
                if self.stable(c) {
                    lo = c;
                    break;
                }
                hi = c;
                step *= 2.0;
            }
        }
        for _ in 0..8 {
            let mid = 0.5 * (lo + hi);
            if self.stable(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_loop(width: f64) -> Loop {
        // Guitarix's defaults for the notch: 100 Hz bottom, 800 Hz top, 1.5 factor, 48 kHz
        Loop { width, min_hz: 100.0, max_hz: 800.0, notch: 1.5, sample_rate: 48_000.0 }
    }

    /// The Schur–Cohn test agrees with the roots, on the phaser's polynomials and on random ones
    #[test]
    fn schur_cohn_agrees_with_the_roots() {
        let mut seed: u64 = 7;
        let mut rnd = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        for _ in 0..2000 {
            let mut p = [0.0; DEGREE + 1];
            for c in p.iter_mut() {
                *c = rnd();
            }
            p[DEGREE] = 1.0;
            // every pole (z = 1/w) inside the radius, as the roots say: the largest |z| below it
            let inside = roots(&p).into_iter().map(|w| 1.0 / cabs(w)).fold(0.0, f64::max) < POLE_RADIUS;
            let mut q = [0.0; DEGREE + 1];
            let mut scale = 1.0;
            for j in 0..=DEGREE {
                q[j] = p[DEGREE - j] * scale;
                scale *= POLE_RADIUS;
            }
            let by_test = schur_cohn_inside(&mut q, DEGREE);
            let margin = roots(&p).into_iter().map(|w| (cabs(w) - 1.0).abs()).fold(f64::INFINITY, f64::min);
            if margin > 1e-6 {
                assert_eq!(by_test, inside, "{p:?}");
            }
        }
    }

    #[test]
    fn no_feedback_is_stable() {
        for width in [10.0, 100.0, 1000.0, 5000.0] {
            assert!(default_loop(width).stable(0.0), "width {width}");
        }
    }

    /// The static blow-up of the sweep (width at its least, feedback 1) is outside the unit circle
    #[test]
    fn narrow_width_at_full_feedback_is_unstable() {
        let l = default_loop(10.0);
        assert!(!l.stable(1.0), "min root {}", l.min_root(1.0));
        assert!(l.feedback_limit(1.0) < 1.0);
    }

    #[test]
    fn stable_settings_keep_their_feedback() {
        let l = default_loop(1000.0);
        assert_eq!(l.feedback_limit(0.5), 0.5);
    }
}
