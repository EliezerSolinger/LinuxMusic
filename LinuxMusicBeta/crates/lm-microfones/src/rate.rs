//! The sample rate, shared by the modeling crates (re-exported by `lm-modeling`).

/// The host's native sample rate in Hz. Parameters are stored in Hz and seconds; a rate turns them into samples
/// only inside `new`/`retune` (docs/lm-modeling-architecture.md 2.6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleRate(f32);

impl SampleRate {
    /// A rate in Hz. Panics if it is not a finite positive number (a programming error, never a run-time input).
    pub fn new(hz: f32) -> Self {
        assert!(hz.is_finite() && hz > 0.0, "sample rate must be finite and positive");
        Self(hz)
    }
    /// The rate in Hz.
    pub fn hz(self) -> f32 {
        self.0
    }
    /// The rate in Hz as f64, for coefficient design.
    pub fn hz_f64(self) -> f64 {
        f64::from(self.0)
    }
    /// Seconds to a (fractional) number of samples.
    pub fn samples(self, seconds: f32) -> f32 {
        seconds * self.0
    }
    /// A number of samples to seconds.
    pub fn seconds(self, samples: f32) -> f32 {
        samples / self.0
    }
    /// The Nyquist frequency.
    pub fn nyquist(self) -> f32 {
        0.5 * self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_round_trip() {
        let r = SampleRate::new(48_000.0);
        assert_eq!(r.samples(0.5), 24_000.0);
        assert_eq!(r.seconds(r.samples(0.123)), 0.123);
        assert_eq!(r.nyquist(), 24_000.0);
    }

    #[test]
    #[should_panic]
    fn rejects_zero() {
        let _ = SampleRate::new(0.0);
    }
}
