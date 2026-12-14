//! Counter-based dice (section 4.8): every random number is a stateless function of `(seed, note, stream, sub, lap)`.
//! The note is its [`NoteRef`] (hashed from the item and the note number, section 2.1); the LAP is separate and travels
//! with the note (`ScoreNote::lap`), so the same written note gets its own dice on each loop pass (section 10).
//! There is no sequential generator, so a seek, a loop, a block size or an edit of ANOTHER note cannot change a note's
//! dice, and the same (note, lap) always gives the same result.

use crate::vocab::NoteRef;

/// The splitmix64 output function: a bijection of `u64`, so distinct inputs give distinct outputs.
pub const fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A uniform number in `[0, 1)` from the top 53 bits of a draw.
pub fn unit_of_bits(bits: u64) -> f64 {
    (bits >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

/// What a draw is for. Each purpose has its own stream, so the timing of a note does not move when its velocity
/// dice change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Stream {
    /// Timing jitter of the note's start.
    Timing = 1,
    /// Velocity jitter.
    Velocity = 2,
    /// Whether an unwritten legato is taken.
    Legato = 3,
    /// Whether a ghost fill is played, and where.
    Ghost = 4,
    /// The plucking finger's noise.
    Finger = 5,
    /// The slow timing drift: the note's NoteRef is the knot index.
    Drift = 6,
    /// Fretting firmness (the pressure jitter).
    Pressure = 7,
    /// The Iniciante mistakes: late shifts and forgotten mutes.
    Mistake = 8,
    /// The seeded phrase generator of the test kit (never used by the performer's own decisions).
    Phrase = 9,
    /// Whether an ornamental slide is taken, and from how far (section 4.4 item 6).
    Ornament = 10,
}

/// The dice of one project seed. Build one per instrument node; it holds no state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dice {
    seed: u64,
}

impl Dice {
    /// The dice of a seed (the project seed hashed with the instrument node's id).
    pub const fn new(seed: u64) -> Self {
        Self { seed: splitmix64(seed) }
    }

    /// The 64 bits of the draw keyed by `(seed, note, stream, sub, lap)`. `sub` numbers the draws of one purpose (the
    /// four of a Gaussian); it is folded into the stream word.
    ///
    /// The seed and the note are combined through a splitmix of their own: the note is scaled by an odd constant and
    /// added to the seed, then the sum is mixed. An XOR of the raw seed and note would let pairs with equal XOR collide,
    /// and a symmetric combination (`f(seed) op f(note)` with a symmetric `op`) would give `(a, b)` and `(b, a)` the
    /// same key. The addition is not symmetric in its operands once the seed is hashed, and the multiplier spreads
    /// small note numbers over the whole word.
    pub fn bits(&self, note: NoteRef, stream: Stream, sub: u8, lap: u32) -> u64 {
        let word = (u64::from(stream as u8) << 8) | u64::from(sub);
        let h = splitmix64(self.seed.wrapping_add(note.0.wrapping_mul(0xD6E8_FEB8_6659_FD93)));
        let h = splitmix64(h ^ word);
        splitmix64(h ^ u64::from(lap))
    }

    /// A uniform number in `[0, 1)` from the top 53 bits of the draw.
    pub fn unit(&self, note: NoteRef, stream: Stream, lap: u32) -> f64 {
        Self::to_unit(self.bits(note, stream, 0, lap))
    }

    /// A zero-mean, unit-variance number (Irwin-Hall: the sum of four uniforms, standardised), clamped to
    /// `+-2.5` so one outlier cannot wreck the groove.
    pub fn gauss(&self, note: NoteRef, stream: Stream, lap: u32) -> f64 {
        let sum: f64 = (0..4).map(|k| Self::to_unit(self.bits(note, stream, k, lap))).sum();
        ((sum - 2.0) * 3.0f64.sqrt()).clamp(-2.5, 2.5)
    }

    fn to_unit(bits: u64) -> f64 {
        (bits >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_key_gives_the_same_value() {
        let d = Dice::new(7);
        let n = NoteRef(0xABCD);
        assert_eq!(d.bits(n, Stream::Timing, 0, 3), d.bits(n, Stream::Timing, 0, 3));
        assert_eq!(d.unit(n, Stream::Timing, 3), d.unit(n, Stream::Timing, 3));
        assert_eq!(Dice::new(7).gauss(n, Stream::Velocity, 0), d.gauss(n, Stream::Velocity, 0));
    }

    #[test]
    fn a_different_lap_gives_a_different_value() {
        let d = Dice::new(7);
        let n = NoteRef(42);
        for lap in 0..64 {
            assert_ne!(d.bits(n, Stream::Timing, 0, lap), d.bits(n, Stream::Timing, 0, lap + 1));
        }
        assert_ne!(d.unit(n, Stream::Timing, 0), d.unit(n, Stream::Timing, 1));
    }

    #[test]
    fn purposes_and_notes_and_seeds_are_separate_keys() {
        let d = Dice::new(7);
        let n = NoteRef(42);
        assert_ne!(d.bits(n, Stream::Timing, 0, 0), d.bits(n, Stream::Velocity, 0, 0));
        assert_ne!(d.bits(n, Stream::Timing, 0, 0), d.bits(n, Stream::Timing, 1, 0));
        assert_ne!(d.bits(n, Stream::Timing, 0, 0), d.bits(NoteRef(43), Stream::Timing, 0, 0));
        assert_ne!(d.bits(n, Stream::Timing, 0, 0), Dice::new(8).bits(n, Stream::Timing, 0, 0));
    }

    #[test]
    fn there_is_no_sequential_state() {
        // the value of a note does not depend on which other draws were made before it
        let d = Dice::new(99);
        let (a, b) = (NoteRef(1), NoteRef(2));
        let first = (d.unit(a, Stream::Timing, 0), d.unit(b, Stream::Timing, 0));
        for _ in 0..1000 {
            let _ = d.unit(NoteRef(5), Stream::Velocity, 2);
        }
        let second = (d.unit(b, Stream::Timing, 0), d.unit(a, Stream::Timing, 0));
        assert_eq!(first, (second.1, second.0));
    }

    #[test]
    fn units_lie_in_the_unit_interval_and_look_uniform() {
        let d = Dice::new(1);
        let mut sum = 0.0;
        let n = 20_000u64;
        for i in 0..n {
            let u = d.unit(NoteRef(i), Stream::Timing, 0);
            assert!((0.0..1.0).contains(&u));
            sum += u;
        }
        let mean = sum / n as f64;
        assert!((mean - 0.5).abs() < 0.01, "mean {mean}");
    }

    #[test]
    fn gaussians_are_centred_unit_and_clamped() {
        let d = Dice::new(2);
        let (mut sum, mut sq, mut max) = (0.0, 0.0, 0.0f64);
        let n = 20_000u64;
        for i in 0..n {
            let g = d.gauss(NoteRef(i), Stream::Velocity, 0);
            assert!(g.abs() <= 2.5);
            sum += g;
            sq += g * g;
            max = max.max(g.abs());
        }
        let mean = sum / n as f64;
        let var = sq / n as f64 - mean * mean;
        assert!(mean.abs() < 0.02, "mean {mean}");
        assert!((var - 1.0).abs() < 0.05, "variance {var}");
        assert!(max > 1.5, "the tails are reached");
    }

    #[test]
    fn a_note_on_its_own_lap_has_its_own_dice_and_the_same_lap_the_same_dice() {
        // the ScoreNote carries its lap: the dice are keyed by (id, lap), so the same written note differs per pass
        use crate::score::ScoreNote;
        let note = |lap: u32| ScoreNote {
            id: NoteRef(0x51),
            lap,
            start: 0,
            len: 1000,
            key: 40,
            channel: 0,
            velocity: 0.8,
            beat_pos: 0.0,
            beat_len: 22050,
            bar_beats: 4,
            bend: Default::default(),
        };
        let d = Dice::new(12);
        let (first, second, again) = (note(0), note(1), note(0));
        assert_ne!(d.unit(first.id, Stream::Timing, first.lap), d.unit(second.id, Stream::Timing, second.lap));
        assert_ne!(d.gauss(first.id, Stream::Velocity, first.lap), d.gauss(second.id, Stream::Velocity, second.lap));
        assert_eq!(d.unit(first.id, Stream::Timing, first.lap), d.unit(again.id, Stream::Timing, again.lap));
        assert_eq!(d.bits(first.id, Stream::Ghost, 0, first.lap), d.bits(again.id, Stream::Ghost, 0, again.lap));
    }

    #[test]
    fn neighbouring_seeds_and_notes_give_uncorrelated_draws() {
        // swapped pairs (seed a, note b) and (seed b, note a) must not give the same draw
        let mut seen: Vec<u64> = Vec::with_capacity(2 * 300 * 300);
        for a in 0..300u64 {
            for b in 0..300u64 {
                seen.push(Dice::new(a).bits(NoteRef(b), Stream::Timing, 0, 0));
            }
        }
        for a in 0..300u64 {
            for b in 0..300u64 {
                if a != b {
                    let swapped = Dice::new(b).bits(NoteRef(a), Stream::Timing, 0, 0);
                    assert_ne!(Dice::new(a).bits(NoteRef(b), Stream::Timing, 0, 0), swapped, "a={a} b={b}");
                }
            }
        }
        // 90 000 draws over neighbouring seeds and notes: all distinct
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 300 * 300);
    }

    #[test]
    fn neighbouring_keys_are_uniform_over_one_hundred_thousand_draws() {
        // 100 000 draws, seeds 0..10 x notes 0..10 000 (small neighbouring integers on both axes): sixteen buckets
        let mut buckets = [0u32; 16];
        let mut total = 0u32;
        for seed in 0..10u64 {
            let d = Dice::new(seed);
            for note in 0..10_000u64 {
                let u = d.unit(NoteRef(note), Stream::Timing, 0);
                buckets[(u * 16.0) as usize] += 1;
                total += 1;
            }
        }
        assert_eq!(total, 100_000);
        // chi-square with 15 degrees of freedom: the 0.1 % point is 37.7, the bound is 40
        let expect = 100_000.0 / 16.0;
        let chi2: f64 = buckets.iter().map(|&c| (f64::from(c) - expect).powi(2) / expect).sum();
        assert!(chi2 < 40.0, "chi-square {chi2:.1} over sixteen buckets {buckets:?}");
        // the correlation of neighbours: consecutive notes on one seed differ in their high bits about half the time
        let d = Dice::new(3);
        let same_top = (0..10_000u64)
            .filter(|&n| {
                let a = d.bits(NoteRef(n), Stream::Timing, 0, 0) >> 60;
                let b = d.bits(NoteRef(n + 1), Stream::Timing, 0, 0) >> 60;
                a == b
            })
            .count();
        assert!((same_top as f64 / 10_000.0 - 1.0 / 16.0).abs() < 0.02, "same top nibble {same_top}");
    }

    #[test]
    fn splitmix_is_a_bijection_on_samples() {
        let mut seen: Vec<u64> = (0..4096u64).map(splitmix64).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 4096);
    }
}
