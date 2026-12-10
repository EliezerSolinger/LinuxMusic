//! Numeric helpers shared by the stages (section 2.7, 4.18). Only what the framework core needs; the coupled-form
//! resonator and SOS helpers come with the resonator step.

/// Flush a denormal-sized value to zero. One call per feedback loop output. NaN passes through (it is not
/// below the threshold): use [`is_finite_or_zero`] at element outputs.
#[inline]
pub fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// The value if finite, else 0. The release-mode NaN guard of an element output (the stage should also reset).
#[inline]
pub fn is_finite_or_zero(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_kills_denormal_sized_values_only() {
        assert_eq!(flush(1e-30), 0.0);
        assert_eq!(flush(-1e-30), 0.0);
        assert_eq!(flush(1e-10), 1e-10);
        assert_eq!(flush(-0.5), -0.5);
        assert!(flush(f32::NAN).is_nan());
    }

    #[test]
    fn nan_guard() {
        assert_eq!(is_finite_or_zero(f32::NAN), 0.0);
        assert_eq!(is_finite_or_zero(f32::INFINITY), 0.0);
        assert_eq!(is_finite_or_zero(0.25), 0.25);
    }
}
