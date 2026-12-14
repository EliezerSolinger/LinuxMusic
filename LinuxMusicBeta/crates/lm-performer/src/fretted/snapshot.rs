//! What the body reports back to the performer (docs/lm-performer-architecture.md section 2.3): plain data, refreshed by
//! the model once per engine GRID piece, so it does not depend on the host's block size. The performer reads it at each
//! decision and never writes it (the tactical layer only: muting what rings, pull-off or re-pluck, hand speed).

use crate::family::Step;
use crate::fretted::MAX_STRINGS;

/// The level under which a string counts as silent for the planner (dBFS-equivalent, section 2.3).
pub const AUDIBLE_DB: f32 = -60.0;

/// The snapshot of a fretted body. The energies and the frets are per string (index 0 the lowest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrettedSnapshot {
    /// Leaky peak of each string's energy, dBFS-equivalent, updated on the GRID.
    pub energy_db: [f32; MAX_STRINGS],
    /// Bit per string: a finger presses it.
    pub held: u32,
    /// The fret each string terminates at now (fractional while it slides; 0 for open or none).
    pub fret: [f32; MAX_STRINGS],
    /// Samples since each string was last plucked.
    pub ring_age: [u32; MAX_STRINGS],
    /// The fretting hand's window position (its lowest fret).
    pub hand_anchor: f32,
    /// The fretting hand's speed, frets per second (drives the slide's length and the squeak model).
    pub speed: f32,
    /// The stage feedback state, `0..=1` (the string may be driven by the amp: do not damp it blindly).
    pub feedback_level: f32,
    /// The body has reported its state. Until it has, the planner trusts the strings (a dead-source check passes) and
    /// the energies say nothing.
    pub reported: bool,
}

impl Default for FrettedSnapshot {
    fn default() -> Self {
        Self {
            energy_db: [-120.0; MAX_STRINGS],
            held: 0,
            fret: [0.0; MAX_STRINGS],
            ring_age: [0; MAX_STRINGS],
            hand_anchor: 0.0,
            speed: 0.0,
            feedback_level: 0.0,
            reported: false,
        }
    }
}

impl FrettedSnapshot {
    /// A snapshot where the strings of `mask` ring loudly and the others are silent (for tests and for a body that only
    /// knows which strings sound).
    pub fn from_sounding(mask: u128) -> Self {
        let mut s = Self { reported: true, ..Self::default() };
        for (i, e) in s.energy_db.iter_mut().enumerate() {
            if (mask >> i) & 1 == 1 {
                *e = -20.0;
            }
        }
        s
    }

    /// The strings that ring above the audible floor (bit `s` = string `s`).
    pub fn sounding(&self) -> u128 {
        self.energy_db.iter().enumerate().filter(|(_, e)| **e > AUDIBLE_DB).fold(0u128, |m, (s, _)| m | (1u128 << s))
    }

    /// The energy of string `s` in dB (silent when out of range).
    pub fn energy(&self, s: usize) -> f32 {
        self.energy_db.get(s).copied().unwrap_or(-120.0)
    }

    /// Whether string `s` is pressed.
    pub fn is_held(&self, s: usize) -> bool {
        s < MAX_STRINGS && (self.held >> s) & 1 == 1
    }
}

/// The snapshot as the planner reads it of a step: the strings that ring count only for the first step of a decision (the
/// later steps' ringing is the decision's own estimate, section 4.2), and a step after a rest sees no ringing strings.
pub fn ringing_for(snap: &FrettedSnapshot, step: &Step) -> u128 {
    if step.first && !step.rest { snap.sounding() } else { 0 }
}
