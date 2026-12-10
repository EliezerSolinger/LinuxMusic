//! The proximity (near-field) effect of a pressure-gradient mic (microphone-simulation.md 1.3).
//!
//! For a spherical source at distance `r`, a first-order pattern `a` aimed with angle `theta` sees
//! `H = a + (1 - a) cos(theta) (1 + k_prox / (j k r))`, `k = omega / c`. On axis the magnitude is
//! `sqrt(1 + (k_prox (1 - a) / (k r))^2)`. `k_prox` in `0..=1` scales the near-field term (1 for a pure gradient
//! such as a ribbon, small for variable-D designs).

use crate::SampleRate;
use crate::pattern::FirstOrder;
use core::f32::consts::PI;

/// Speed of sound in air at 20 C, m/s.
pub const SPEED_OF_SOUND_M_S: f32 = 343.0;

/// The complex response `(re, im)` of the first-order mic with the near-field term, for a source at distance
/// `r_m` (metres) and frequency `f_hz`, at `cos_theta` off the axis. The imaginary part is the `-j` (lagging)
/// term of the doc.
pub fn proximity_response(pattern: FirstOrder, k_prox: f32, cos_theta: f32, f_hz: f32, r_m: f32) -> (f32, f32) {
    let kr = 2.0 * PI * f_hz * r_m / SPEED_OF_SOUND_M_S;
    let grad = (1.0 - pattern.a) * cos_theta;
    // 1 + k_prox / (j kr) = 1 - j k_prox / kr
    (pattern.a + grad, -grad * k_prox / kr)
}

/// On-axis magnitude `sqrt(1 + (k_prox (1 - a) / kr)^2)` (linear), no clamp.
pub fn proximity_magnitude(pattern: FirstOrder, k_prox: f32, kr: f32) -> f32 {
    let x = k_prox * (1.0 - pattern.a) / kr;
    libm::sqrtf(1.0 + x * x)
}

/// The boost in dB relative to the far field for `kr = omega r / c` (on axis, no clamp).
pub fn proximity_boost_db(pattern: FirstOrder, k_prox: f32, kr: f32) -> f32 {
    20.0 * libm::log10f(proximity_magnitude(pattern, k_prox, kr))
}

/// The corner frequency `c / (2 pi r)` in Hz: 5 cm gives 1.09 kHz, 1 m gives 55 Hz.
pub fn corner_frequency_hz(r_m: f32) -> f32 {
    SPEED_OF_SOUND_M_S / (2.0 * PI * r_m)
}

/// A real-time first-order filter that realises the on-axis proximity boost.
///
/// `H(s) = 1 + g w_c / s` with `g = k_prox (1 - a)` and `w_c = c / r` is an integrator at low frequency, unbounded
/// in theory; the doc asks to clamp the boost (+20..+25 dB), so the pole is placed where the DC gain equals the
/// clamp: `H(s) = (s + g w_c) / (s + g w_c / L)`, `L = 10^(clamp_db / 20)`. Bilinear transform, coefficients
/// designed in f64, state in f32. Retuning (a moved mic) keeps the state.
#[derive(Clone, Copy, Debug)]
pub struct ProximityFilter {
    b0: f32,
    b1: f32,
    a1: f32,
    z: f32,
    // the analog parameters, kept for `magnitude_at` and `retune`
    rate: SampleRate,
}

impl ProximityFilter {
    /// Build for a source at `r_m` metres. `clamp_db` is the maximum boost (e.g. 20.0).
    pub fn new(pattern: FirstOrder, k_prox: f32, r_m: f32, clamp_db: f32, rate: SampleRate) -> Self {
        let mut f = Self { b0: 1.0, b1: 0.0, a1: 0.0, z: 0.0, rate };
        f.retune(pattern, k_prox, r_m, clamp_db);
        f
    }

    /// Re-design for a new distance or pattern without clearing the state; allocation-free.
    pub fn retune(&mut self, pattern: FirstOrder, k_prox: f32, r_m: f32, clamp_db: f32) {
        let g = f64::from(k_prox) * (1.0 - f64::from(pattern.a));
        let wc = f64::from(SPEED_OF_SOUND_M_S) / f64::from(r_m.max(1e-3));
        let limit = libm::pow(10.0, f64::from(clamp_db) / 20.0).max(1.0);
        let wz = g * wc; // zero
        if wz <= 0.0 || limit <= 1.0 {
            (self.b0, self.b1, self.a1) = (1.0, 0.0, 0.0);
            return;
        }
        let wp = wz / limit; // pole
        // bilinear, s = 2 fs (1 - z^-1) / (1 + z^-1)
        let k = 2.0 * self.rate.hz_f64();
        let a0 = k + wp;
        self.b0 = ((k + wz) / a0) as f32;
        self.b1 = ((wz - k) / a0) as f32;
        self.a1 = ((wp - k) / a0) as f32;
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        self.z = 0.0;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z;
        self.z = self.b1 * x - self.a1 * y;
        y
    }

    /// In-place block.
    pub fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.tick(*s);
        }
    }

    /// The digital filter's magnitude at `f_hz` (linear), from its coefficients.
    pub fn magnitude_at(&self, f_hz: f32) -> f32 {
        let w = f64::from(2.0 * PI * f_hz) / self.rate.hz_f64();
        let (c1, s1) = (libm::cos(w), libm::sin(w));
        // H = (b0 + b1 z^-1) / (1 + a1 z^-1), z^-1 = cos w - j sin w
        let (nr, ni) = (f64::from(self.b0) + f64::from(self.b1) * c1, -f64::from(self.b1) * s1);
        let (dr, di) = (1.0 + f64::from(self.a1) * c1, -f64::from(self.a1) * s1);
        (libm::sqrt((nr * nr + ni * ni) / (dr * dr + di * di))) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(x: f32) -> f32 {
        20.0 * libm::log10f(x)
    }

    #[test]
    fn corner_frequencies_of_the_doc() {
        assert!((corner_frequency_hz(0.05) - 1091.9).abs() < 1.0);
        assert!((corner_frequency_hz(0.10) - 545.9).abs() < 1.0);
        assert!((corner_frequency_hz(0.30) - 182.0).abs() < 1.0);
        assert!((corner_frequency_hz(1.0) - 54.6).abs() < 0.5);
    }

    #[test]
    fn boost_versus_kr_matches_the_closed_form() {
        // figure-8 (1 - a = 1): +3.01 dB at kr = 1, +10.83 at 0.3, +20.04 at 0.1; cardioid at 0.1: +14.15, at 0.3: +5.77 (the doc rounds these to 10.6 and 5)
        let f8 = FirstOrder::FIGURE_8;
        let c = FirstOrder::CARDIOID;
        assert!((proximity_boost_db(f8, 1.0, 1.0) - 3.0103).abs() < 1e-3);
        assert!((proximity_boost_db(f8, 1.0, 0.3) - 10.83).abs() < 0.01);
        assert!((proximity_boost_db(f8, 1.0, 0.1) - 20.043).abs() < 1e-3);
        assert!((proximity_boost_db(c, 1.0, 0.1) - 14.15).abs() < 0.05);
        assert!((proximity_boost_db(c, 1.0, 0.3) - 5.77).abs() < 0.01);
        // omni: none; k_prox = 0: none
        assert_eq!(proximity_boost_db(FirstOrder::OMNI, 1.0, 0.1), 0.0);
        assert_eq!(proximity_boost_db(f8, 0.0, 0.1), 0.0);
        // 6 dB per octave far below the corner
        let d = proximity_boost_db(f8, 1.0, 0.01) - proximity_boost_db(f8, 1.0, 0.02);
        assert!((d - 6.02).abs() < 0.01);
    }

    #[test]
    fn complex_response_has_the_minus_j_term() {
        let (re, im) = proximity_response(FirstOrder::FIGURE_8, 1.0, 1.0, 100.0, 0.1);
        let kr = 2.0 * PI * 100.0 * 0.1 / SPEED_OF_SOUND_M_S;
        assert!((re - 1.0).abs() < 1e-6);
        assert!((im + 1.0 / kr).abs() < 1e-4);
        let mag = libm::sqrtf(re * re + im * im);
        assert!((mag - proximity_magnitude(FirstOrder::FIGURE_8, 1.0, kr)).abs() < 1e-4);
        // off axis: the near-field term follows cos(theta); at 90 degrees a figure-8 hears nothing
        let (re, im) = proximity_response(FirstOrder::FIGURE_8, 1.0, 0.0, 100.0, 0.1);
        assert!(re.abs() < 1e-6 && im.abs() < 1e-6);
        // rear lobe of a hypercardioid keeps its sign
        let (re, _) = proximity_response(FirstOrder::HYPERCARDIOID, 1.0, -1.0, 1000.0, 1.0);
        assert!(re < 0.0);
    }

    #[test]
    fn filter_matches_the_closed_form_in_the_unclamped_region() {
        let rate = SampleRate::new(48_000.0);
        for (p, r) in [(FirstOrder::FIGURE_8, 0.05), (FirstOrder::CARDIOID, 0.10), (FirstOrder::CARDIOID, 0.02)] {
            let f = ProximityFilter::new(p, 1.0, r, 40.0, rate);
            for fhz in [200.0f32, 400.0, 800.0, 1600.0, 3200.0, 6400.0] {
                let kr = 2.0 * PI * fhz * r / SPEED_OF_SOUND_M_S;
                let want = db(proximity_magnitude(p, 1.0, kr));
                let got = db(f.magnitude_at(fhz));
                assert!((want - got).abs() < 0.3, "a={} r={r} f={fhz}: {want} vs {got}", p.a);
            }
        }
    }

    #[test]
    fn filter_clamps_the_boost() {
        let rate = SampleRate::new(48_000.0);
        let f = ProximityFilter::new(FirstOrder::FIGURE_8, 1.0, 0.02, 20.0, rate);
        assert!((db(f.magnitude_at(1.0)) - 20.0).abs() < 0.1);
        assert!(db(f.magnitude_at(10.0)) <= 20.05);
        // no gradient part: a plain pass-through
        let mut p = ProximityFilter::new(FirstOrder::OMNI, 1.0, 0.05, 20.0, rate);
        assert_eq!(p.tick(0.7), 0.7);
    }

    #[test]
    fn time_domain_sine_gain_agrees_with_the_response() {
        let rate = SampleRate::new(48_000.0);
        let mut f = ProximityFilter::new(FirstOrder::CARDIOID, 1.0, 0.05, 25.0, rate);
        let fhz = 500.0f32;
        let want = f.magnitude_at(fhz);
        let mut peak = 0.0f32;
        for n in 0..48_000usize {
            let x = libm::sinf(2.0 * PI * fhz * n as f32 / 48_000.0);
            let y = f.tick(x);
            if n > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!((peak - want).abs() < 0.01 * want, "{peak} vs {want}");
        f.reset();
        f.retune(FirstOrder::CARDIOID, 1.0, 0.5, 25.0);
        assert!(f.tick(0.0) == 0.0);
    }
}
