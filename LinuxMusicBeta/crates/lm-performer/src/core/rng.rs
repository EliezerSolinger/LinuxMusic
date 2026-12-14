//! Counter-based dice (section 4.8): every random number is a stateless function of `(seed, note, stream, lap)`.
//! There is no sequential generator, so a seek, a loop, a block size or an edit of ANOTHER note cannot change a note's
//! dice; a loop lap gets its own dice (section 10), and the same lap always gives the same result.

use crate::vocab::NoteRef;

/// The splitmix64 output function: a bijection of `u64`, so distinct inputs give distinct outputs.
pub const fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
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
    pub fn bits(&self, note: NoteRef, stream: Stream, sub: u8, lap: u32) -> u64 {
        let word = (u64::from(stream as u8) << 8) | u64::from(sub);
        let h = splitmix64(self.seed ^ note.0);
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
    fn splitmix_is_a_bijection_on_samples() {
        let mut seen: Vec<u64> = (0..4096u64).map(splitmix64).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 4096);
    }
}
