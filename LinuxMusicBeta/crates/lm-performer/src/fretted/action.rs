//! The fretted family's execution vocabulary (docs/lm-performer-architecture.md section 2.2): one enum for the bass and the
//! guitar, because the two hands are the same. Musical-physical units only: fractions, milliseconds, pressure 0..1, frets;
//! the model converts them to physics. The rate of a vibrato or a tremolo is per beat (the performer does not know Hz).

use crate::vocab::{Curve, Direction, Finger};

/// What damps a string (the right thumb or palm, the right finger, the left finger).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Damper {
    /// The right thumb (the lower strings).
    RightThumb,
    /// The side of the right palm.
    RightPalm,
    /// A right-hand finger.
    RightFinger,
    /// A left-hand finger touching an open string (the upper strings).
    LeftFinger,
}

/// The kind of a vibrato: moved by the left-hand finger, or by bending the string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VibratoKind {
    /// The finger rocks on the fret.
    Finger,
    /// The string is bent.
    Bend,
}

/// How a string is set in motion by the right hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pluck {
    /// With a finger of the right hand.
    Finger {
        /// Which finger.
        which: Finger,
    },
    /// With a pick.
    Pick {
        /// The stroke's direction.
        dir: Direction,
        /// The contact angle, radians (`[guess]` range), as the model's pick takes it.
        angle: f32,
    },
    /// Slapped (by directive only).
    Slap,
    /// Popped (by directive only).
    Pop,
    /// A ghost: the string is struck while damped.
    Dead,
    /// A chord's stroke member (guitar).
    Strum {
        /// The stroke's direction.
        dir: Direction,
    },
    /// One of the strokes of a tremolo picking.
    Tremolo {
        /// Strokes per beat.
        rate_per_beat: f32,
    },
}

/// One gesture of the fretted hands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrettedAction {
    // ---- right hand ----
    /// The string is set in motion.
    Pluck {
        /// How.
        how: Pluck,
        /// Velocity, `0..=1`.
        velocity: f32,
        /// The contact point as a fraction of the string length from the bridge.
        position: f32,
    },
    /// The string is damped.
    Mute {
        /// By what.
        by: Damper,
        /// How hard, `0..=1`.
        amount: f32,
        /// How long the damping takes to arrive, ms.
        ramp_ms: f32,
    },
    // ---- left hand ----
    /// A finger lands on a fret (an open string is never pressed).
    Press {
        /// The fret counted from the capo.
        fret: u8,
        /// The pressure, `0..=1`.
        pressure: f32,
        /// The finger's index (0 index, 1 middle, 2 ring, 3 thumb).
        finger: u8,
    },
    /// The finger leaves the string.
    Lift {
        /// The light touch that stays, `0..=1` (0 is a full lift).
        rest_pressure: f32,
        /// How long the release takes, ms.
        release_ms: f32,
    },
    /// The hand moves along the string while it rings.
    Slide {
        /// Where from, in frets (fractional while it moves).
        from: f32,
        /// Where to, in frets.
        to: f32,
        /// The duration, ms.
        ms: f32,
        /// The shape of the move.
        curve: Curve,
        /// The pressure held during the move, `0..=1`.
        pressure: f32,
    },
    /// A hammer-on: the string is re-terminated, not re-excited.
    Hammer {
        /// The fret it lands on.
        to_fret: u8,
        /// The force of the landing, `0..=1`.
        force: f32,
    },
    /// A pull-off: the finger lifts sideways and plucks the string.
    Pull {
        /// The open string or the lower fret it lands on.
        to_fret: u8,
        /// The flick of the pull, `0..=1`.
        flick: f32,
    },
    /// A vibrato on the note.
    Vibrato {
        /// How it is made.
        kind: VibratoKind,
        /// The depth, `0..=1`.
        depth: f32,
        /// Cycles per beat.
        rate_per_beat: f32,
        /// How long before the vibrato starts, ms.
        onset_ms: f32,
    },
    /// The hand travels to another anchor with no string involved (a hint for the noise model).
    HandMove {
        /// The new anchor fret.
        anchor: u8,
        /// The duration, ms.
        ms: f32,
    },
}

impl Default for FrettedAction {
    fn default() -> Self {
        FrettedAction::Lift { rest_pressure: 0.0, release_ms: 0.0 }
    }
}
