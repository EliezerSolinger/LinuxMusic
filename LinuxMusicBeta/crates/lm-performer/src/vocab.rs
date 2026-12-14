//! The vocabulary shared by the families: what a note is played with, which hand moves how, the continuous lanes, and
//! the explicit directives that outrank the performer's own choices (section 2.1 and 2.2 of the design).

use crate::core::profile::{Amount, ProfileId};

/// What a note is played with. Moved here from `lm-modeling::control::articulation`, which re-exports it: the
/// dependency runs model -> performer, so the vocabulary lives in the leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Articulation {
    /// Plucked with the fingers.
    Fingerstyle,
    /// Plucked with a pick.
    Pick,
    /// Palm muted.
    PalmMute,
    /// Slapped (bass).
    Slap,
    /// Popped (bass).
    Pop,
    /// Natural harmonic.
    Harmonic,
    /// Hammer-on: legato up.
    HammerOn,
    /// Pull-off: legato down.
    PullOff,
    /// Slide: legato, the pitch glides.
    Slide,
    /// Ghost / dead note.
    Muted,
    /// Bowed.
    Bow,
    /// Tremolo.
    Tremolo,
    /// Roll.
    Roll,
}

impl Articulation {
    /// Every articulation, in declaration order.
    pub const ALL: [Articulation; 13] = [
        Articulation::Fingerstyle,
        Articulation::Pick,
        Articulation::PalmMute,
        Articulation::Slap,
        Articulation::Pop,
        Articulation::Harmonic,
        Articulation::HammerOn,
        Articulation::PullOff,
        Articulation::Slide,
        Articulation::Muted,
        Articulation::Bow,
        Articulation::Tremolo,
        Articulation::Roll,
    ];

    /// The bit of this articulation in a set of articulations.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    /// The small integer a model's router reads in `RouteCtx::articulation`.
    pub const fn index(self) -> u8 {
        self as u8
    }
}

/// The plucking finger of a fingerstyle note (bass and guitar; the piano and the bow have their own vocabulary).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Finger {
    /// The index finger.
    Index,
    /// The middle finger.
    Middle,
    /// The ring finger.
    Ring,
    /// The thumb.
    Thumb,
}

/// A stroke's or a move's direction. Moved from `lm-modeling::control::strum`: a pick stroke is down (low to high
/// string) or up (high to low), and a strum sweeps the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Low to high (string index ascending).
    Down,
    /// High to low (string index descending).
    Up,
}

/// The shape of a continuous move between two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Curve {
    /// Constant speed.
    Linear,
    /// Starts slowly.
    EaseIn,
    /// Ends slowly.
    EaseOut,
    /// Slow at both ends (the default of a slide).
    EaseInOut,
}

/// A continuous lane: move to `to` over `over` samples along `curve` (bow, pedal, vibrato depth).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    /// The value reached, `0..=1` for the lanes the performer drives.
    pub to: f32,
    /// Samples the move takes.
    pub over: u32,
    /// The shape of the move.
    pub curve: Curve,
}

/// Opaque identity of a written note: stable across seeks, loops and edits of OTHER notes. From the engine it is a
/// hash of the item key and the note number `n` ONLY, never of the loop lap: the lap travels separately
/// (`ScoreNote::lap`, `Window::lap`) and is folded into the dice together with this id (section 2.1). A live note has
/// no `NoteRef` and takes the causal path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NoteRef(pub u64);

/// A pedal move, for the family that has pedals (piano): which pedal and where it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PedalMove {
    /// Which pedal (the family's own index).
    pub which: u8,
    /// Where the pedal goes.
    pub ramp: Ramp,
}

/// An explicit instruction (a keyswitch, a CC, a technique field, the plugin's choices). The performer never
/// overrides a directive; it only fills in what the directives do not say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Directive {
    /// The plucking technique of the note.
    Technique(Articulation),
    /// Keep the chord or the phrase on this string (tone consistency).
    PinString(u8),
    /// Keep the hand within these frets, inclusive.
    PositionLock {
        /// Lowest fret.
        lo: u8,
        /// Highest fret.
        hi: u8,
    },
    /// A pedal move.
    Pedal(PedalMove),
    /// The musician profile from here on.
    Profile(ProfileId),
    /// The humanising amount from here on.
    Amount(Amount),
}
