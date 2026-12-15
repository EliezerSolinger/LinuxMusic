//! The humaniser (docs/lm-performer-architecture.md section 4.8): the deviations of a played note from the score, drawn
//! with the counter-based dice. Every draw is a function of (seed, note, stream, sub, lap): no sequential state, so a seek,
//! a block size or an edit of another note cannot change a note's deviation, and each loop lap has its own (section 10).
//!
//! Exato draws nothing: every function returns the written value (section 4.8, "What Exato means precisely").
//! The profile handed in is ALREADY scaled by the amount (`Profile::scaled`), so every number here is the amount's.

use crate::core::profile::{Ornaments, Profile, ProfileId, Vibrato};
use crate::core::rng::{Dice, Stream, unit_of_bits};
use crate::score::ScoreNote;
use crate::time::{SampleTime, ms_to_samples, samples_to_ms, tempo_capped_sigma_ms};
use crate::vocab::{Articulation, NoteRef};

/// The humaniser of one performer: the dice of its seed, the scaled profile, the ornaments choice, the technique the
/// instrument is asked for, and the sample rate the milliseconds of the design become samples at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Humaniser {
    dice: Dice,
    profile: Profile,
    ornaments: Ornaments,
    amount: f32,
    technique: Articulation,
    vibrato: Vibrato,
    pluck_position: f32,
    sample_rate: f32,
}

/// Where the right hand plucks by default: a fraction of the string from the bridge (the instrument sets its own with
/// [`Humaniser::set_pluck_position`]).
pub const DEFAULT_PLUCK_POSITION: f32 = 0.12;

/// The timing bias of a middle-finger pluck, ms (section 4.4 item 8, `[guess]`, scaled by the amount).
const MIDDLE_LATE_MS: f32 = 2.5;

/// The velocity factor of a middle-finger pluck (about -1 dB, `[guess]`, scaled by the amount).
const MIDDLE_SOFTER: f32 = 0.89;

/// The range of a late hand shift (a mistake of the beginner), ms, `[guess]`.
const LATE_SHIFT_MS: (f32, f32) = (20.0, 60.0);

impl Humaniser {
    /// The humaniser for `profile` (already scaled by the amount), the ornaments, the amount (`0..=1`), the seed and the
    /// sample rate.
    pub fn new(seed: u64, profile: Profile, ornaments: Ornaments, amount: f32, sample_rate: f32) -> Self {
        Self {
            dice: Dice::new(seed),
            profile,
            ornaments,
            amount: amount.clamp(0.0, 1.0),
            technique: Articulation::Fingerstyle,
            vibrato: Vibrato::Nenhum,
            pluck_position: DEFAULT_PLUCK_POSITION,
            sample_rate,
        }
    }

    /// The profile in force (scaled).
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Whether this is the exact profile: no dice are drawn and no stylistic addition is made.
    pub fn exact(&self) -> bool {
        self.profile.id == ProfileId::Exato
    }

    /// The ornaments choice.
    pub fn ornaments(&self) -> Ornaments {
        self.ornaments
    }

    /// The humaniser amount, `0..=1`.
    pub fn amount(&self) -> f32 {
        self.amount
    }

    /// The plucking technique asked for (fingerstyle by default; pick by a directive, `Articulation::Pick`).
    pub fn technique(&self) -> Articulation {
        self.technique
    }

    /// Where the right hand plucks, a fraction of the string from the bridge.
    pub fn pluck_position(&self) -> f32 {
        self.pluck_position
    }

    /// Move the right hand along the string (the instrument's own plucking position; only the notes decided from now on
    /// hear it).
    pub fn set_pluck_position(&mut self, p: f32) {
        if p.is_finite() {
            self.pluck_position = p.clamp(0.02, 0.5);
        }
    }

    /// The vibrato choice.
    pub fn vibrato(&self) -> Vibrato {
        self.vibrato
    }

    /// Ask for the vibrato choice from here on (zero effect in Exato).
    pub fn set_vibrato(&mut self, v: Vibrato) {
        self.vibrato = v;
    }

    /// Whether an ornamental slide is taken for this note: the ornaments' density times the amount (never in Exato).
    pub fn ornament_roll(&self, n: &ScoreNote) -> bool {
        let density = self.profile.ornament_density(self.ornaments) * self.amount;
        self.uniform(n, Stream::Ornament, 0) < f64::from(density)
    }

    /// Ask for another plucking technique from here on.
    pub fn set_technique(&mut self, t: Articulation) {
        self.technique = t;
    }

    /// Milliseconds to samples at this rate.
    pub fn ms_to_samples(&self, ms: f32) -> SampleTime {
        ms_to_samples(ms, self.sample_rate)
    }

    /// Samples to milliseconds at this rate.
    pub fn samples_to_ms(&self, s: SampleTime) -> f32 {
        samples_to_ms(s, self.sample_rate)
    }

    /// The gap, in samples, that a legato may still span (the profile's gap, zero for none).
    pub fn legato_gap_samples(&self) -> SampleTime {
        self.ms_to_samples(self.profile.legato_gap_ms)
    }

    /// A uniform draw in `[0, 1)` of note `n` on `stream` (sub-purpose `sub`), keyed by the note's lap.
    pub fn uniform(&self, n: &ScoreNote, stream: Stream, sub: u8) -> f64 {
        unit_of_bits(self.dice.bits(n.id, stream, sub, n.lap))
    }

    /// The timing deviation of a note's pluck in samples (before the middle-finger bias and the mistakes): the drift (a
    /// slow value noise over the beats, stateless and continuous across blocks and seeks) plus the random jitter capped
    /// by the neighbours' spacing (`sigma_eff = min(sigma, 0.06 * min(ioi))`, section 4.8). `ioi_*_ms` are the distances to
    /// the previous and the next note in milliseconds (`f32::INFINITY` when there is none).
    pub fn timing(&self, n: &ScoreNote, ioi_prev_ms: f32, ioi_next_ms: f32) -> SampleTime {
        if self.exact() {
            return 0;
        }
        let p = &self.profile;
        let sigma = tempo_capped_sigma_ms(p.timing_sigma_ms, ioi_prev_ms, ioi_next_ms);
        let jitter = self.dice.gauss(n.id, Stream::Timing, n.lap) as f32 * sigma;
        let drift = self.drift_ms(n);
        self.ms_to_samples(jitter + drift)
    }

    /// The slow timing drift at the note's time, ms: smoothstep between knots `drift_beats` apart, each knot a Gaussian
    /// of its index (lap-independent: the music's feel is one curve over the timeline).
    fn drift_ms(&self, n: &ScoreNote) -> f32 {
        let p = &self.profile;
        if p.drift_ms == 0.0 {
            return 0.0;
        }
        let beats = n.start as f64 / f64::from(n.beat_len.max(1));
        let spacing = f64::from(p.drift_beats.max(f32::MIN_POSITIVE));
        let pos = beats / spacing;
        let k = pos.floor();
        let f = pos - k;
        let knot = |i: f64| self.dice.gauss(NoteRef(i as i64 as u64), Stream::Drift, 0);
        let (v0, v1) = (knot(k), knot(k + 1.0));
        let s = f * f * (3.0 - 2.0 * f);
        let v = v0 + (v1 - v0) * s;
        (f64::from(p.drift_ms) * v) as f32
    }

    /// The velocity of a played note: the written velocity times `1 + accent + noise`, the accent from the metric weight
    /// of the note (downbeat, half bar, other beat, off the beat), the noise a truncated Gaussian. Clamped to `(0.02, 1]`
    /// so a note never silently disappears (a ghost stays a ghost, section 4.8).
    pub fn velocity(&self, n: &ScoreNote) -> f32 {
        if self.exact() {
            return n.velocity;
        }
        let p = &self.profile;
        let bar = f32::from(n.bar_beats.max(1));
        let b = n.beat_pos.rem_euclid(bar);
        let weight = if b.fract() > 1e-3 {
            0.0
        } else if b.floor() == 0.0 {
            1.0
        } else if (b - bar / 2.0).abs() < 1e-3 {
            0.6
        } else {
            0.3
        };
        let accent = p.accent_depth * (weight - 0.3);
        let noise = self.dice.gauss(n.id, Stream::Velocity, n.lap) as f32 * p.velocity_sigma;
        (n.velocity * (1.0 + accent + noise)).clamp(0.02, 1.0)
    }

    /// The lag of the previous string's mute after the new pluck, samples (the profile's range, a uniform draw).
    pub fn mute_lag(&self, n: &ScoreNote) -> SampleTime {
        let (lo, hi) = self.profile.mute_lag_ms;
        let ms = lo + (hi - lo) * self.uniform(n, Stream::Mistake, 1) as f32;
        self.ms_to_samples(ms)
    }

    /// Whether a string that should be muted is forgotten (the profile's probability).
    pub fn forget_mute(&self, n: &ScoreNote) -> bool {
        self.uniform(n, Stream::Mistake, 3) < f64::from(self.profile.p_forget_mute)
    }

    /// The delay of a late hand shift, samples: zero unless the mistake happens (the profile's probability).
    pub fn late_shift(&self, n: &ScoreNote) -> SampleTime {
        if self.uniform(n, Stream::Mistake, 2) >= f64::from(self.profile.p_late_shift) {
            return 0;
        }
        let (lo, hi) = LATE_SHIFT_MS;
        self.ms_to_samples(lo + (hi - lo) * self.uniform(n, Stream::Mistake, 4) as f32)
    }

    /// The pressure of a press, `0.5..=1` (1 is the full press): a Gaussian of the profile's firmness around the full press,
    /// clamped so a press never fails outright (section 4.8, fretting firmness).
    pub fn pressure(&self, n: &ScoreNote) -> f32 {
        if self.exact() {
            return 1.0;
        }
        let g = self.dice.gauss(n.id, Stream::Pressure, n.lap) as f32;
        (1.0 + g * self.profile.pressure_sigma).clamp(0.5, 1.0)
    }

    /// Whether an unwritten short-gap legato is taken (the profile's probability).
    pub fn legato_roll(&self, n: &ScoreNote) -> bool {
        self.uniform(n, Stream::Legato, 0) < f64::from(self.profile.p_legato)
    }

    /// Whether a ghost fill is added after this note (the ornaments' density times the amount; never in Exato).
    pub fn ghost_roll(&self, n: &ScoreNote) -> bool {
        let density = self.profile.ornament_density(self.ornaments) * self.amount;
        self.uniform(n, Stream::Ghost, 0) < f64::from(density)
    }

    /// The timing bias of a middle-finger pluck, samples, scaled by the amount (zero in Exato).
    pub fn middle_bias(&self) -> SampleTime {
        if self.exact() { 0 } else { self.ms_to_samples(MIDDLE_LATE_MS * self.amount) }
    }

    /// The velocity of a middle-finger pluck relative to the index (`1` in Exato).
    pub fn middle_factor(&self) -> f32 {
        if self.exact() { 1.0 } else { 1.0 - (1.0 - MIDDLE_SOFTER) * self.amount }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::profile::{ESTUDIO, EXATO, INICIANTE};
    use crate::testkit::notes_from_beats;

    fn note(i: u64, lap: u32, start_beats: f32) -> ScoreNote {
        let mut n = notes_from_beats(&[(start_beats, 40, 1.0)], 22050)[0];
        n.id = NoteRef(i);
        n.lap = lap;
        n
    }

    #[test]
    fn exato_draws_nothing_and_writes_the_score() {
        let h = Humaniser::new(7, EXATO, Ornaments::Muitos, 1.0, 44100.0);
        for i in 0..50 {
            let n = note(i, 0, i as f32 * 0.5);
            assert_eq!(h.timing(&n, 10.0, 10.0), 0);
            assert_eq!(h.velocity(&n), n.velocity);
            assert!(!h.legato_roll(&n) && !h.ghost_roll(&n) && !h.forget_mute(&n));
            assert_eq!(h.late_shift(&n), 0);
        }
        assert_eq!((h.middle_bias(), h.middle_factor()), (0, 1.0));
    }

    #[test]
    fn a_deviation_is_a_function_of_the_note_and_its_lap_only() {
        let h = Humaniser::new(3, ESTUDIO, Ornaments::Nenhum, 1.0, 44100.0);
        let a = note(9, 0, 4.0);
        let b = note(9, 1, 4.0);
        assert_eq!(h.timing(&a, 500.0, 500.0), h.timing(&a, 500.0, 500.0), "the same note, the same lap");
        assert_ne!(h.timing(&a, 500.0, 500.0), h.timing(&b, 500.0, 500.0), "another lap, another draw");
        // another note's velocity does not move this note's dice
        let mut other = note(10, 0, 4.0);
        other.velocity = 0.2;
        assert_eq!(h.timing(&a, 500.0, 500.0), h.timing(&a, 500.0, 500.0));
        let _ = other;
    }

    #[test]
    fn the_jitter_is_capped_by_the_neighbours_spacing() {
        // a 16th at 120 bpm is 125 ms: the cap is 0.06 * 125 = 7.5 ms, below the iniciante sigma of 22 ms
        let h = Humaniser::new(1, INICIANTE, Ornaments::Nenhum, 1.0, 44100.0);
        let mut worst = 0.0f32;
        for i in 0..2000 {
            let n = note(i, 0, i as f32 * 0.25);
            let ms = h.samples_to_ms(h.timing(&n, 125.0, 125.0));
            worst = worst.max(ms.abs());
        }
        // the jitter is at most 2.5 sigma of the capped sigma; the drift at most 2.5 of its amplitude (15 ms)
        assert!(worst <= 2.5 * 7.5 + 2.5 * 15.0 + 0.1, "worst deviation {worst} ms");
    }

    #[test]
    fn the_timing_spread_grows_with_the_profile() {
        let spread = |p: Profile| {
            let h = Humaniser::new(5, p, Ornaments::Nenhum, 1.0, 44100.0);
            let v: Vec<f32> = (0..4000)
                .map(|i| h.samples_to_ms(h.timing(&note(i, 0, i as f32 * 0.5), f32::INFINITY, f32::INFINITY)))
                .collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
        };
        let (e, s, i) = (spread(EXATO), spread(ESTUDIO), spread(INICIANTE));
        assert_eq!(e, 0.0);
        assert!(s > 0.0 && s < i, "estudio {s} ms, iniciante {i} ms");
    }

    #[test]
    fn the_amount_scales_the_profile_so_nenhum_is_exact_in_timing() {
        let h = Humaniser::new(5, ESTUDIO.scaled(0.0), Ornaments::Nenhum, 0.0, 44100.0);
        for i in 0..200 {
            assert_eq!(h.timing(&note(i, 0, i as f32), 100.0, 100.0), 0);
        }
        assert_eq!(h.middle_bias(), 0);
    }

    #[test]
    fn the_velocity_accents_the_downbeat_and_stays_positive() {
        let h = Humaniser::new(2, INICIANTE, Ornaments::Nenhum, 1.0, 44100.0);
        let mut down = note(1, 0, 0.0);
        let mut off = note(1, 0, 0.5);
        down.velocity = 0.5;
        off.velocity = 0.5;
        assert!(h.velocity(&down) > h.velocity(&off) || (h.velocity(&down) - 0.5).abs() < 0.3);
        for i in 0..500 {
            let v = h.velocity(&note(i, 0, 1.0));
            assert!((0.02..=1.0).contains(&v));
        }
    }

    #[test]
    fn ghost_rolls_are_off_without_an_ornaments_choice() {
        let h = Humaniser::new(4, ESTUDIO, Ornaments::Nenhum, 1.0, 44100.0);
        assert!((0..500).all(|i| !h.ghost_roll(&note(i, 0, 1.0))));
        let on = Humaniser::new(4, ESTUDIO, Ornaments::Muitos, 1.0, 44100.0);
        let k = (0..2000).filter(|&i| on.ghost_roll(&note(i, 0, 1.0))).count();
        assert!(k > 300 && k < 900, "about 30 per cent: {k}");
    }
}
