//! The proximity (near-field) effect of a pressure-gradient mic (microphone-simulation.md 1.3).
//!
//! For a spherical source at distance `r`, a first-order pattern `a` aimed with angle `theta` sees
//! `H = a + (1 - a) cos(theta) (1 + k_prox / (j k r))`, `k = omega / c`. On axis the magnitude is
//! `sqrt(1 + (k_prox (1 - a) / (k r))^2)`. `k_prox` in `0..=1` scales the near-field term (1 for a pure gradient
//! such as a ribbon, small for variable-D designs).
//!
//! The gradient share has a physical low-frequency limit: the capsule's own mechanical roll-off, a second-order
//! high-pass with a corner `f0` and quality `Q`. The gradient response is then
//! `G(s) = (1 + k_prox c / (s r)) * s^2 / (s^2 + (w0/Q) s + w0^2)`, which is the doc's `1 + k_prox c/(s r)` exactly
//! above the corner and falls to zero below it, so the boost is bounded by the mic, not by a clamp.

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

/// The analog gradient response `G(j omega)` at angular frequency `omega` (rad/s): `(s^2 + wz s) / (s^2 + p1 s + p0)`
/// with `wz = k_prox c / r`, `p1 = w0 / Q`, `p0 = w0^2`, `w0 = 2 pi f0`. Returns `(re, im)`, in f64.
pub fn gradient_analog(k_prox: f32, r_m: f32, rolloff_hz: f32, rolloff_q: f32, omega: f64) -> (f64, f64) {
    let (wz, w0, q) = (
        f64::from(k_prox) * f64::from(SPEED_OF_SOUND_M_S) / f64::from(r_m.max(1e-3)),
        2.0 * core::f64::consts::PI * f64::from(rolloff_hz.max(1.0)),
        f64::from(rolloff_q.max(0.05)),
    );
    let (p1, p0) = (w0 / q, w0 * w0);
    // numerator s^2 + wz s with s = j omega
    let (nr, ni) = (-omega * omega, wz * omega);
    let (dr, di) = (p0 - omega * omega, p1 * omega);
    let den = dr * dr + di * di;
    ((nr * dr + ni * di) / den, (ni * dr - nr * di) / den)
}

/// The reference distance of the measured tables: 5 m. The measured on-axis and polar data are the far field at this
/// distance (they already contain the capsule's roll-off), so the near-field term is added RELATIVE to it.
pub const NEAR_FIELD_REFERENCE_M: f32 = 5.0;

/// The analog near-field add-on `Delta(s) = G(r) - G(5 m) = s (wz_r - wz_5) / (s^2 + (w0/Q) s + w0^2)` at angular
/// frequency `omega`, as `(re, im)`. The engine adds `(1 - a) cos(theta) Delta` to the far-field table, so the table
/// is exact at 5 m, the roll-off bounds the boost, and above the corner `Delta` is the doc's `(wz_r - wz_5) / s`.
pub fn near_difference_analog(k_prox: f32, r_m: f32, rolloff_hz: f32, rolloff_q: f32, omega: f64) -> (f64, f64) {
    let c = f64::from(SPEED_OF_SOUND_M_S) * f64::from(k_prox);
    let c_diff = c * (1.0 / f64::from(r_m.max(1e-3)) - 1.0 / f64::from(NEAR_FIELD_REFERENCE_M));
    let w0 = 2.0 * core::f64::consts::PI * f64::from(rolloff_hz.max(1.0));
    let (p1, p0) = (w0 / f64::from(rolloff_q.max(0.05)), w0 * w0);
    // numerator j omega c_diff, denominator (p0 - omega^2) + j p1 omega
    let (nr, ni) = (0.0, c_diff * omega);
    let (dr, di) = (p0 - omega * omega, p1 * omega);
    let den = dr * dr + di * di;
    ((nr * dr + ni * di) / den, (ni * dr - nr * di) / den)
}

/// The real-time near-field add-on of a first-order mic: the bilinear transform of [`near_difference_analog`], a
/// band-pass biquad. The caller feeds `(1 - a) cos(theta)` times the source; the far-field table never goes through
/// it. Designed in f64, state in f32 (transposed direct form II). Retuning (a moved mic) keeps the state.
#[derive(Clone, Copy, Debug)]
pub struct ProximityFilter {
    b: [f32; 3],
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
    rate: SampleRate,
}

impl ProximityFilter {
    /// Build for a source at `r_m` metres, with the capsule's roll-off at `rolloff_hz` and quality `rolloff_q`; the
    /// term is relative to [`NEAR_FIELD_REFERENCE_M`].
    pub fn new(k_prox: f32, r_m: f32, rolloff_hz: f32, rolloff_q: f32, rate: SampleRate) -> Self {
        let (b, a1, a2) = Self::design(rate, k_prox, r_m, rolloff_hz, rolloff_q);
        Self { b, a1, a2, z1: 0.0, z2: 0.0, rate }
    }

    /// Re-design for a new distance or capsule without clearing the state; allocation-free.
    pub fn retune(&mut self, k_prox: f32, r_m: f32, rolloff_hz: f32, rolloff_q: f32) {
        (self.b, self.a1, self.a2) = Self::design(self.rate, k_prox, r_m, rolloff_hz, rolloff_q);
    }

    fn design(rate: SampleRate, k_prox: f32, r_m: f32, rolloff_hz: f32, rolloff_q: f32) -> ([f32; 3], f32, f32) {
        // s = 2 fs (1 - z^-1) / (1 + z^-1): c s / (s^2 + p1 s + p0), times (1 + z^-1)^2 gives c K (1 - z^-2) over the
        // same denominator as the analog one
        let kk = 2.0 * rate.hz_f64();
        let c = f64::from(SPEED_OF_SOUND_M_S) * f64::from(k_prox.max(0.0));
        let c_diff = c * (1.0 / f64::from(r_m.max(1e-3)) - 1.0 / f64::from(NEAR_FIELD_REFERENCE_M));
        let w0 = 2.0 * core::f64::consts::PI * f64::from(rolloff_hz.max(1.0));
        let p1 = w0 / f64::from(rolloff_q.max(0.05));
        let p0 = w0 * w0;
        let a0 = kk * kk + p1 * kk + p0;
        let b = [c_diff * kk / a0, 0.0, -c_diff * kk / a0];
        let a1 = (-2.0 * kk * kk + 2.0 * p0) / a0;
        let a2 = (kk * kk - p1 * kk + p0) / a0;
        ([b[0] as f32, b[1] as f32, b[2] as f32], a1 as f32, a2 as f32)
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z1;
        self.z1 = self.b[1] * x - self.a1 * y + self.z2;
        self.z2 = self.b[2] * x - self.a2 * y;
        y
    }

    /// In-place block.
    pub fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.tick(*s);
        }
    }

    /// The digital filter's complex response `(re, im)` at `f_hz`, from its coefficients.
    pub fn response_at(&self, f_hz: f32) -> (f32, f32) {
        let w = f64::from(2.0 * PI * f_hz) / self.rate.hz_f64();
        let (c1, s1) = (libm::cos(w), libm::sin(w));
        let (c2, s2) = (libm::cos(2.0 * w), libm::sin(2.0 * w));
        let (b0, b1, b2) = (f64::from(self.b[0]), f64::from(self.b[1]), f64::from(self.b[2]));
        let (a1, a2) = (f64::from(self.a1), f64::from(self.a2));
        // H = (b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2), z^-1 = cos w - j sin w
        let (nr, ni) = (b0 + b1 * c1 + b2 * c2, -(b1 * s1 + b2 * s2));
        let (dr, di) = (1.0 + a1 * c1 + a2 * c2, -(a1 * s1 + a2 * s2));
        let den = dr * dr + di * di;
        (((nr * dr + ni * di) / den) as f32, ((ni * dr - nr * di) / den) as f32)
    }

    /// The digital filter's magnitude at `f_hz` (linear).
    pub fn magnitude_at(&self, f_hz: f32) -> f32 {
        let (re, im) = self.response_at(f_hz);
        libm::sqrtf(re * re + im * im)
    }

    /// The digital filter's phase at `f_hz` (radians, `atan2`).
    pub fn phase_at(&self, f_hz: f32) -> f32 {
        let (re, im) = self.response_at(f_hz);
        libm::atan2f(im, re)
    }

    /// The analog add-on at the pre-warped frequency that the bilinear transform maps to `f_hz`: the exact reference
    /// for the digital filter's magnitude AND phase. `(re, im)`.
    pub fn analog_response_prewarped(k_prox: f32, r_m: f32, rolloff_hz: f32, rolloff_q: f32, rate: SampleRate, f_hz: f32) -> (f32, f32) {
        let fs = rate.hz_f64();
        let big_omega = 2.0 * fs * libm::tan(core::f64::consts::PI * f64::from(f_hz) / fs);
        let (r, i) = near_difference_analog(k_prox, r_m, rolloff_hz, rolloff_q, big_omega);
        (r as f32, i as f32)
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
        // figure-8 (1 - a = 1): +3.01 dB at kr = 1, +10.83 at 0.3, +20.04 at 0.1; cardioid at 0.1: +14.15, at 0.3: +5.77
        let f8 = FirstOrder::FIGURE_8;
        let c = FirstOrder::CARDIOID;
        assert!((proximity_boost_db(f8, 1.0, 1.0) - 3.0103).abs() < 1e-3);
        assert!((proximity_boost_db(f8, 1.0, 0.3) - 10.83).abs() < 0.01);
        assert!((proximity_boost_db(f8, 1.0, 0.1) - 20.043).abs() < 1e-3);
        assert!((proximity_boost_db(c, 1.0, 0.1) - 14.15).abs() < 0.05);
        assert!((proximity_boost_db(c, 1.0, 0.3) - 5.77).abs() < 0.01);
        assert_eq!(proximity_boost_db(FirstOrder::OMNI, 1.0, 0.1), 0.0);
        assert_eq!(proximity_boost_db(f8, 0.0, 0.1), 0.0);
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
        let (re, im) = proximity_response(FirstOrder::FIGURE_8, 1.0, 0.0, 100.0, 0.1);
        assert!(re.abs() < 1e-6 && im.abs() < 1e-6);
        let (re, _) = proximity_response(FirstOrder::HYPERCARDIOID, 1.0, -1.0, 1000.0, 1.0);
        assert!(re < 0.0);
    }

    #[test]
    fn gradient_is_the_doc_form_above_the_rolloff() {
        // with the capsule corner at 20 Hz (Q 0.707) the gradient is 1 + k c/(j omega r) to well under 0.3 dB from 125 Hz up
        for (k, r) in [(1.0f32, 0.03f32), (1.0, 0.10), (1.0, 0.30), (0.3, 0.05)] {
            for f in [125.0f32, 250.0, 500.0, 2000.0] {
                let omega = 2.0 * core::f64::consts::PI * f64::from(f);
                let (gr, gi) = gradient_analog(k, r, 20.0, 0.707, omega);
                let kr = omega * f64::from(r) / f64::from(SPEED_OF_SOUND_M_S);
                let doc = (1.0 + (f64::from(k) / kr).powi(2)).sqrt();
                let got = libm::hypot(gr, gi);
                let err = 20.0 * (got / doc).log10().abs();
                assert!(err < 0.3, "k {k} r {r} f {f}: {got} vs doc {doc} ({err:.3} dB)");
            }
        }
    }

    #[test]
    fn filter_matches_the_analytic_gradient_in_magnitude_and_phase() {
        // exact check: the bilinear transform maps the analog gradient at the pre-warped frequency
        let rate = SampleRate::new(48_000.0);
        for (k, r, f0, q) in [(1.0f32, 0.05f32, 20.0f32, 0.707f32), (1.0, 0.10, 35.0, 0.5), (0.3, 0.02, 12.0, 1.0)] {
            let f = ProximityFilter::new(k, r, f0, q, rate);
            for fhz in [40.0f32, 100.0, 300.0, 800.0, 2000.0, 6000.0, 12_000.0] {
                let (ar, ai) = ProximityFilter::analog_response_prewarped(k, r, f0, q, rate, fhz);
                let (dr, di) = f.response_at(fhz);
                let (want_mag, want_ph) = (libm::hypotf(ar, ai), libm::atan2f(ai, ar));
                let (got_mag, got_ph) = (libm::hypotf(dr, di), libm::atan2f(di, dr));
                assert!((want_mag - got_mag).abs() < 3e-3 * want_mag, "k={k} r={r} {fhz} Hz: mag {got_mag} vs {want_mag}");
                // f32 coefficients near a 20 Hz corner: 5e-3 rad (0.3 deg) at 40 Hz, far better above
                assert!(f64::from(got_ph - want_ph).abs() < 5e-3, "k={k} r={r} {fhz} Hz: phase {got_ph} vs {want_ph}");
            }
        }
    }

    #[test]
    fn phase_and_magnitude_of_the_add_on_are_the_doc_term_above_the_corner() {
        let rate = SampleRate::new(48_000.0);
        // the add-on Delta = (wz_r - wz_5) / (j omega) far above the capsule corner: -90 degrees (the doc's -j term),
        // magnitude (c (1/r - 1/5)) / omega
        let f = ProximityFilter::new(1.0, 0.10, 20.0, 0.707, rate);
        assert!((f64::from(f.phase_at(2000.0)) + core::f64::consts::FRAC_PI_2).abs() < 5f64.to_radians());
        let c_diff = f64::from(SPEED_OF_SOUND_M_S) * (10.0 - 0.2);
        let want = c_diff / (2.0 * core::f64::consts::PI * 1000.0);
        assert!((f64::from(f.magnitude_at(1000.0)) / want - 1.0).abs() < 0.01, "{} vs {want}", f.magnitude_at(1000.0));
        // below the capsule corner the add-on leads (the mass-controlled capsule): +90 degrees, magnitude -> 0
        assert!((f64::from(f.phase_at(2.0)) - core::f64::consts::FRAC_PI_2).abs() < 10f64.to_radians(), "{}", f.phase_at(2.0));
        assert!(f.magnitude_at(1.0) < 0.1 * f.magnitude_at(20.0), "{} vs {}", f.magnitude_at(1.0), f.magnitude_at(20.0));
        // at the reference distance the add-on vanishes: the far-field table is exact there
        let at_ref = ProximityFilter::new(1.0, NEAR_FIELD_REFERENCE_M, 20.0, 0.707, rate);
        assert!(at_ref.magnitude_at(500.0) < 1e-6);
    }

    #[test]
    fn the_add_on_is_bounded_by_the_capsule() {
        let rate = SampleRate::new(48_000.0);
        let f = ProximityFilter::new(1.0, 0.02, 20.0, 0.707, rate);
        let peak = (1..2000).map(|k| f.magnitude_at(k as f32)).fold(0.0f32, f32::max);
        // the doc's unbounded (wz_r - wz_5) / s would keep rising below 20 Hz; the capsule's corner turns it over,
        // so the peak sits near the corner (c (1/r - 1/5) Q / omega0 = about 40 dB here)
        assert!(db(peak) < 42.0 && db(peak) > 35.0, "peak {} dB", db(peak));
        // no gradient share at all (k_prox = 0): nothing
        assert!(ProximityFilter::new(0.0, 0.05, 20.0, 0.707, rate).magnitude_at(1000.0) < 1e-6);
    }

    #[test]
    fn time_domain_sine_gain_agrees_with_the_response() {
        let rate = SampleRate::new(48_000.0);
        let mut f = ProximityFilter::new(1.0, 0.05, 20.0, 0.707, rate);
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
        f.retune(1.0, 0.5, 20.0, 0.707);
        assert!(f.tick(0.0) == 0.0);
    }
}
