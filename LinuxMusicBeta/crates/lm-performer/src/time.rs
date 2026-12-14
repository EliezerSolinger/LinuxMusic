//! Time: timeline samples and the tempo the performer reads from the score. Everything is in integer samples on the
//! timeline (continuous through a loop wrap); milliseconds appear only in the humaniser's numbers.

/// An absolute timeline position, in samples. Signed: a note may be played before the timeline's zero (an early
/// pickup), and a window may start before it.
pub type SampleTime = i64;

/// The tempo around a note, as the engine computes it with the tempo map and the meter. The performer does not
/// convert between beats and seconds itself: it reads these numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoView {
    /// Beats per minute at the note.
    pub bpm: f32,
    /// Samples per beat at the note.
    pub beat_len: u32,
    /// Beats from the bar start.
    pub beat_pos: f32,
    /// Beats per bar of the meter here.
    pub bar_beats: u8,
}

/// Milliseconds to samples at `sample_rate` Hz, rounded to the nearest sample.
pub fn ms_to_samples(ms: f32, sample_rate: f32) -> SampleTime {
    (f64::from(ms) * f64::from(sample_rate) / 1000.0).round() as SampleTime
}

/// Samples to milliseconds at `sample_rate` Hz.
pub fn samples_to_ms(samples: SampleTime, sample_rate: f32) -> f32 {
    (samples as f64 * 1000.0 / f64::from(sample_rate)) as f32
}

/// The inter-onset interval between two note starts, in samples, never negative.
pub fn ioi(prev_start: SampleTime, next_start: SampleTime) -> SampleTime {
    (next_start - prev_start).max(0)
}

/// The tempo-aware cap of the timing jitter (section 4.8): `min(sigma_ms, 0.06 * min(ioi_prev, ioi_next))`, so a
/// fast passage does not smear. Both intervals in milliseconds; a missing neighbour is passed as `f32::INFINITY`.
pub fn tempo_capped_sigma_ms(sigma_ms: f32, ioi_prev_ms: f32, ioi_next_ms: f32) -> f32 {
    sigma_ms.min(0.06 * ioi_prev_ms.min(ioi_next_ms)).max(0.0)
}
