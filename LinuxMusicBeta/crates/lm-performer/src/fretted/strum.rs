//! Strumming a chord (moved from `lm-modeling::control::strum`, the algorithm unchanged; the lm-modeling module
//! re-exports it under the old path): a chord becomes one pluck per string, each with its offset from the stroke's
//! start and its velocity. The strings are the element indices of the fretted setup (index 0 the lowest string).
//!
//! * A down strum sweeps the strings from the lowest to the highest (index ascending); an up strum from the
//!   highest to the lowest.
//! * The stroke takes `spread` seconds: a fast, hard stroke is short, a light one long. `spread` runs from
//!   `max_spread_s` at velocity 0 to `min_spread_s` at velocity 1 (a linear interpolation).
//! * The strings are spread evenly over the stroke: the k-th of `m` sounding strings starts at `k / (m - 1)` of the
//!   spread (one string: at 0).
//! * The stroke's velocity decays along it: each string passed is `decay` times the one before (a pick that has
//!   lost speed), so the first string is the loudest.
//! * With `ghost` on, the stroke also grazes the strings the chord does not use, muted (a percussive ghost stroke):
//!   they take the same offsets across the whole string set, at `ghost_gain` of the stroke's velocity.
//!
//! Output is plain data in a caller's slice; nothing allocates.

/// A stroke's direction: [`crate::vocab::Direction`], re-exported here under its old path.
pub use crate::vocab::Direction;

/// The stroke's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrumConfig {
    /// The spread of the hardest stroke (velocity 1), seconds.
    pub min_spread_s: f32,
    /// The spread of the lightest stroke (velocity 0), seconds.
    pub max_spread_s: f32,
    /// The velocity ratio of each sounding string to the one before it along the stroke.
    pub decay: f32,
    /// The velocity of a muted (ghost) string as a fraction of the stroke's velocity.
    pub ghost_gain: f32,
    /// Also graze the strings the chord does not sound, muted.
    pub ghost: bool,
}

impl Default for StrumConfig {
    fn default() -> Self {
        Self { min_spread_s: 0.005, max_spread_s: 0.040, decay: 0.92, ghost_gain: 0.2, ghost: false }
    }
}

/// One string's pluck in a stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrumPluck {
    /// The string (element index).
    pub string: u8,
    /// Seconds after the stroke starts.
    pub offset_s: f32,
    /// Velocity, `0 ..= 1`.
    pub velocity: f32,
    /// A ghost: the string is touched and damped, not plucked.
    pub muted: bool,
}

/// The stroke's time from its first string to its last, for a velocity `v` (`0 ..= 1`): linear from
/// `max_spread_s` (v = 0) to `min_spread_s` (v = 1).
pub fn spread_s(cfg: &StrumConfig, velocity: f32) -> f32 {
    let v = velocity.clamp(0.0, 1.0);
    cfg.max_spread_s + (cfg.min_spread_s - cfg.max_spread_s) * v
}

/// Plan a stroke over `strings` strings (`0 .. strings`), the chord's strings in `sounding` (bit `s` = string `s`),
/// at `velocity`. Writes the plucks into `out` in the stroke's order and returns how many were written (at most
/// `out.len()`). A chord with no sounding string gives no plucks.
pub fn plan(
    cfg: &StrumConfig,
    dir: Direction,
    strings: usize,
    sounding: u32,
    velocity: f32,
    out: &mut [StrumPluck],
) -> usize {
    let v = velocity.clamp(0.0, 1.0);
    // a string past the mask's 32 bits never sounds (the setup saturates at MAX_STRINGS; this guards any caller)
    let is_sounding = |s: usize| s < 32 && sounding & (1u32 << s) != 0;
    // the strings the stroke touches, in its order: the chord's strings, plus the others when ghosting
    let mut touched = [0u8; 32];
    let mut n = 0usize;
    let mut visit = |s: usize| {
        if (is_sounding(s) || cfg.ghost) && n < touched.len() {
            touched[n] = s as u8;
            n += 1;
        }
    };
    match dir {
        Direction::Down => (0..strings).for_each(&mut visit),
        Direction::Up => (0..strings).rev().for_each(&mut visit),
    }
    let spread = spread_s(cfg, v);
    let last = (n.max(2) - 1) as f32;
    let mut written = 0usize;
    let mut level = 1.0f32;
    for (k, &s) in touched[..n].iter().enumerate() {
        if written >= out.len() {
            break;
        }
        let muted = !is_sounding(usize::from(s));
        let velocity = if muted { v * cfg.ghost_gain * level } else { v * level };
        if !muted {
            level *= cfg.decay;
        }
        out[written] =
            StrumPluck { string: s, offset_s: spread * k as f32 / last, velocity: velocity.clamp(0.0, 1.0), muted };
        written += 1;
    }
    written
}
