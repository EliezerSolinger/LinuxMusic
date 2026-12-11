//! Numeric helpers shared by the stages (section 2.7, 4.18). Only what the framework core needs; the coupled-form
//! resonator and SOS helpers come with the resonator step.

/// Flush a subnormal value to zero: the denormal guard of a recursive state. Only values below the smallest
/// normal `f32` (`f32::MIN_POSITIVE`, about 1.2e-38) are subnormal and slow on many CPUs; everything above it,
/// however small, is kept, so a decay is not cut short by an audible-looking threshold. Zero passes unchanged.
/// NaN passes through (it is not below the threshold): use [`is_finite_or_zero`] at element outputs.
#[inline]
pub fn flush(x: f32) -> f32 {
    if x.abs() < f32::MIN_POSITIVE { 0.0 } else { x }
}

/// [`flush`] for the f64 states of the pickup filters (the same rule at `f64::MIN_POSITIVE`).
#[inline]
pub fn flush64(x: f64) -> f64 {
    if x.abs() < f64::MIN_POSITIVE { 0.0 } else { x }
}

/// The output silence floor, in volts (or any output unit): 1 pV, which is -240 dB under a 1 V full scale. A
/// stage's output below it is zero. This is not a denormal guard (that is [`flush`], at the smallest normal
/// float): the stiff poles of a network (a 1 ohm pot leg, a 0.6 ns time constant) map to z near -1 under the
/// bilinear transform and ring at a residual of about 1e-21 for seconds, which is inaudible but never exact zero.
pub const SILENCE_FLOOR: f32 = 1e-12;

/// Zero below [`SILENCE_FLOOR`] (and so below any subnormal), else the value.
#[inline]
pub fn silence_floor(x: f32) -> f32 {
    if x.abs() < SILENCE_FLOOR { 0.0 } else { x }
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
    fn flush_kills_subnormals_only() {
        // subnormal: the largest one, and the smallest positive one
        assert_eq!(flush(f32::MIN_POSITIVE * 0.5), 0.0);
        assert_eq!(flush(-f32::MIN_POSITIVE * 0.5), 0.0);
        assert_eq!(flush(f32::from_bits(1)), 0.0);
        // normal values, however small, are kept (no 1e-20 cut-off any more)
        assert_eq!(flush(f32::MIN_POSITIVE), f32::MIN_POSITIVE);
        assert_eq!(flush(1e-30), 1e-30);
        assert_eq!(flush(1e-10), 1e-10);
        assert_eq!(flush(-0.5), -0.5);
        assert_eq!(flush(0.0), 0.0);
        assert!(flush(f32::NAN).is_nan());
    }

    #[test]
    fn flush64_kills_f64_subnormals_only() {
        assert_eq!(flush64(f64::MIN_POSITIVE * 0.5), 0.0);
        assert_eq!(flush64(f64::MIN_POSITIVE), f64::MIN_POSITIVE);
        assert_eq!(flush64(1e-300), 1e-300);
    }

    #[test]
    fn silence_floor_is_a_named_output_threshold() {
        assert_eq!(silence_floor(1e-21), 0.0);
        assert_eq!(silence_floor(-9.9e-13), 0.0);
        assert_eq!(silence_floor(2e-12), 2e-12);
        assert!(silence_floor(f32::NAN).is_nan());
        assert!(SILENCE_FLOOR < 1e-6);
    }

    #[test]
    fn nan_guard() {
        assert_eq!(is_finite_or_zero(f32::NAN), 0.0);
        assert_eq!(is_finite_or_zero(f32::INFINITY), 0.0);
        assert_eq!(is_finite_or_zero(0.25), 0.25);
    }
}
