//! The placement costs of a fretted hand (moved from `lm-modeling::control::fingering`, the same numbers and the same
//! float operations in the same order, so the placements are unchanged). Lower is preferred.
//!
//! * moving the hand's window costs per fret it moves (the hand keeps still when it can);
//! * a fretted note costs per fret number (lower positions first) and per fret away from the window's centre;
//! * an open string costs less when the hand is in a low position, and more higher up;
//! * a string still ringing is cut when a new note takes it: a small cost, so an unused string is preferred.

/// The weights of the placement costs (plain numbers, tuned by tests; lower is preferred).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FingeringWeights {
    /// Per fret the hand's window moves.
    pub movement: f32,
    /// Per fret a fretted note lies away from the window's centre.
    pub centre: f32,
    /// Per fret number of a fretted note (lower positions preferred on ties).
    pub fret: f32,
    /// An open string while the hand is in a low position (`position() <= low_position`); negative rewards it.
    pub open_low: f32,
    /// An open string while the hand is higher up.
    pub open_high: f32,
    /// The highest window position that still counts as low.
    pub low_position: u8,
    /// A string still ringing, which the new note cuts.
    pub busy: f32,
}

impl Default for FingeringWeights {
    fn default() -> Self {
        Self { movement: 2.0, centre: 0.25, fret: 0.15, open_low: -1.0, open_high: 0.75, low_position: 3, busy: 0.75 }
    }
}

/// The cost of one note on a string at fret `rel` (from the capo) with the hand's window at `lo`, the hand having
/// started the search at `cur`; `busy` is the cost of a string still ringing (`0` when it is not). `None` when the
/// window cannot take the note.
pub fn note_cost(w: &FingeringWeights, span: u8, lo: u8, cur: u8, busy: f32, rel: u8) -> Option<f32> {
    if rel == 0 {
        let open = if cur <= w.low_position { w.open_low } else { w.open_high };
        return Some(open + busy);
    }
    let hi = lo.saturating_add(span);
    if rel < lo || rel > hi {
        return None;
    }
    let centre = f32::from(lo) + f32::from(span) * 0.5;
    Some(w.fret * f32::from(rel) + w.centre * (f32::from(rel) - centre).abs() + busy)
}

/// The cost of moving the hand's window from `cur` to `lo`.
pub fn movement_cost(w: &FingeringWeights, cur: u8, lo: u8) -> f32 {
    f32::from(lo.abs_diff(cur)) * w.movement
}
