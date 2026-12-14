//! The input of the planner: the written notes and CCs of the window the engine hands over (section 2.1). Plain data,
//! copied from the engine's `Upcoming` by the host glue; the performer never reads the engine's types.

use crate::time::SampleTime;
use crate::vocab::NoteRef;

/// Which expression a note carries, summarised by the engine (MPE: a tuning ramp, pressure, timbre).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExprSummary {
    /// A tuning ramp (a continuous pitch move) is written on the note.
    pub tuning: bool,
    /// Pressure (aftertouch) is written on the note.
    pub pressure: bool,
    /// Timbre (CC74 or equivalent) is written on the note.
    pub timbre: bool,
    /// The largest pitch move of the tuning ramp, in semitones, absolute value.
    pub max_semitones: f32,
}

/// One written note.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScoreNote {
    /// The note's identity (see [`NoteRef`]): the same written note on every loop pass.
    pub id: NoteRef,
    /// The loop pass this occurrence belongs to (`0` on the first pass, outside a loop). The dice are keyed by
    /// `(id, lap)`, so each pass has its own humanisation and the same pass always repeats (section 10).
    pub lap: u32,
    /// The absolute timeline sample the score says the note starts at (the tempo map is applied by the engine).
    pub start: SampleTime,
    /// Samples between the note-on and the note-off the score says.
    pub len: u32,
    /// The MIDI key.
    pub key: u8,
    /// The MPE member channel (`0` for a plain note).
    pub channel: u8,
    /// Velocity, `0..=1`, linear.
    pub velocity: f32,
    /// Beats from the bar start at the note.
    pub beat_pos: f32,
    /// Samples per beat at the note (tempo-aware humanising without bpm arithmetic).
    pub beat_len: u32,
    /// Beats per bar of the meter at the note.
    pub bar_beats: u8,
    /// The expression written on the note.
    pub bend: ExprSummary,
}

/// A written continuous controller or keyswitch message, at its sample time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoreMidi {
    /// When the message is due.
    pub at: SampleTime,
    /// The three MIDI bytes.
    pub bytes: [u8; 3],
}

/// What the engine hands the performer for one block: the notes around the block and the CCs inside the same ranges.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    /// Start of the block.
    pub from: SampleTime,
    /// Notes already started, up to the look-behind (warm-up after a seek).
    pub behind: &'a [ScoreNote],
    /// Notes starting in `[from, from + ahead_len)`, sorted by `(start, key)`.
    pub ahead: &'a [ScoreNote],
    /// CCs inside the same ranges.
    pub midi: &'a [ScoreMidi],
    /// The loop pass at `from` (`0` outside a loop). Each note carries its own lap in [`ScoreNote::lap`]; this one is
    /// the pass the block plays, for the planner's bookkeeping.
    pub lap: u32,
    /// Changes at a seek, an item edit or a program change; NOT at a loop wrap (time stays continuous).
    pub generation: u32,
    /// The engine hit its cap: the tail is planned causally.
    pub truncated: bool,
}
