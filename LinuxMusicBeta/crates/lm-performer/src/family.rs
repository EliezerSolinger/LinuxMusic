//! The family trait (docs/lm-performer-architecture.md section 6.1): the only thing an instrument family implements. The
//! core (`core::horizon`, `core::Performer`) is generic over it and knows nothing about strings, keys or bows.
//!
//! The core owns the arrays and the queue; a family gets plain copies (a [`Step`]), returns its candidates and their
//! costs, and writes its actions into an [`ActionSink`]. Costs are `f32`, lower is preferred, and must be finite.

use crate::action::{Action, ActionQueue};
use crate::core::humanize::Humaniser;
use crate::core::profile::Profile;
use crate::score::ScoreNote;
use crate::time::SampleTime;
use crate::vocab::NoteRef;

/// A cost: lower is preferred.
pub type Cost = f32;

/// The most simultaneous notes one step holds (a chord). Equal to the chord solver's `MAX_CHORD`.
pub const MAX_STEP_NOTES: usize = 8;

/// The most candidates a family may return for one step, before the core keeps the best ones.
pub const RAW_CAND_CAP: usize = 32;

/// The most candidates the core keeps per step (the beam width, section 3.4). A family's `MAX_CAND` must not exceed it.
pub const CAND_CAP: usize = 8;

/// The most actions queued at once (section 3.4). A full queue refuses and counts; it never drops silently.
pub const QUEUE_CAP: usize = 256;

/// One decision unit: a written note, or the notes that start together (a chord). Plain copies, so the horizon holds
/// them in fixed arrays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// The notes, the first `count` valid.
    pub notes: [ScoreNote; MAX_STEP_NOTES],
    /// How many of `notes` are valid (at least 1 for a step the core hands over).
    pub count: usize,
    /// The start of the step (the first note's start).
    pub start: SampleTime,
    /// The latest end of its notes (`start` + the length).
    pub end: SampleTime,
    /// Samples per beat at the step (a tempo-free unit for the intervals of the costs).
    pub beat_len: u32,
    /// The first step of a decision: the committed state comes before it.
    pub first: bool,
    /// A live note (no written length, no lookahead): its actions carry no `NoteRef`.
    pub live: bool,
    /// Strings a live chord group took in the chord window: a note may not take them (the causal chord rule).
    pub forbidden: u32,
    /// The first step follows a rest of at least the look-behind (or nothing was decided before it): the hand's move to it
    /// is free and the strings are silent (section 3.3, the seek rule). Set by the core on the first step only.
    pub rest: bool,
}

impl Step {
    /// The valid notes of the step.
    pub fn notes(&self) -> &[ScoreNote] {
        &self.notes[..self.count]
    }

    /// The key of the step's first note.
    pub fn key(&self) -> u8 {
        self.notes[0].key
    }

    /// The velocity of the step's first note.
    pub fn velocity(&self) -> f32 {
        self.notes[0].velocity
    }

    /// The identity to give an action of note `i`: `None` for a live note.
    pub fn note_ref(&self, i: usize) -> Option<NoteRef> {
        if self.live { None } else { Some(self.notes[i].id) }
    }
}

/// Where a family writes its actions: the queue, with the refusals counted. A sink that discards (the silent replay of a
/// seek's look-behind) takes the same calls, so the family's state moves exactly as it does when the actions are kept.
#[derive(Debug)]
pub struct ActionSink<'a, A: Copy + Default> {
    queue: Option<&'a mut ActionQueue<A, QUEUE_CAP>>,
    refused: u32,
}

impl<'a, A: Copy + Default> ActionSink<'a, A> {
    /// A sink over `queue`.
    pub fn new(queue: &'a mut ActionQueue<A, QUEUE_CAP>) -> Self {
        Self { queue: Some(queue), refused: 0 }
    }

    /// A sink that keeps nothing.
    pub fn discard() -> Self {
        Self { queue: None, refused: 0 }
    }

    /// Queue one action due at `at` on `element` for `note`. A full queue refuses it and counts the refusal.
    pub fn push(&mut self, at: SampleTime, element: u8, note: Option<NoteRef>, kind: A) {
        if let Some(queue) = self.queue.as_mut() {
            if queue.push(Action { at, element, note, kind }).is_err() {
                self.refused = self.refused.saturating_add(1);
            }
        }
    }

    /// The actions refused so far by this sink.
    pub fn refused(&self) -> u32 {
        self.refused
    }
}

/// An instrument family: its geometry, its candidates, its costs and its realisation (section 6.1).
pub trait Family: Sized + 'static {
    /// The instrument's geometry (copied into the performer).
    type Setup: Copy;
    /// A candidate placement of one step (a note or a chord).
    type Cand: Copy + Default;
    /// The hand state carried between decisions.
    type State: Copy + Default;
    /// The execution vocabulary (a closed enum).
    type Action: Copy + Default;
    /// What the body reports back (read at each decision, never written by the performer).
    type Snapshot: Copy + Default;
    /// The profile numbers specific to the family.
    type Habits: Copy;
    /// The candidates a step keeps (at most [`CAND_CAP`]).
    const MAX_CAND: usize;

    /// The habits of the family for a musician profile.
    fn habits(profile: &Profile) -> Self::Habits;

    /// Prepare the setup for the habits in force (called when the performer is made and when its profile changes): a
    /// family caches what its decisions read per window. The default does nothing.
    fn prepare(_setup: &mut Self::Setup, _habits: &Self::Habits) {}

    /// The candidates of `step` from the committed state `st`, written into `out` (at most [`RAW_CAND_CAP`] entries);
    /// returns how many were written. Zero means the step cannot be played: the core drops it and counts it.
    fn candidates(
        setup: &Self::Setup,
        habits: &Self::Habits,
        st: &Self::State,
        step: &Step,
        snap: &Self::Snapshot,
        out: &mut [Self::Cand],
    ) -> usize;

    /// The cost of a candidate on its own: for the first step of a decision it includes the transition from the
    /// committed state `st`; for later steps it is the node cost only (the transitions come from [`Family::edge_cost`]).
    fn node_cost(
        setup: &Self::Setup,
        habits: &Self::Habits,
        st: &Self::State,
        step: &Step,
        c: &Self::Cand,
        snap: &Self::Snapshot,
    ) -> Cost;

    /// The cost of going from candidate `a` of one step to candidate `b` of the next step.
    fn edge_cost(setup: &Self::Setup, habits: &Self::Habits, a: (&Step, &Self::Cand), b: (&Step, &Self::Cand)) -> Cost;

    /// Commit a candidate: the state after it.
    fn advance(setup: &Self::Setup, st: &mut Self::State, step: &Step, c: &Self::Cand);

    /// The strings the committed candidate took (bit `s` = string `s`), for a live chord group.
    fn strings(c: &Self::Cand) -> u32;

    /// How many notes of the candidate are unplayable as written (folded an octave, or dropped), for the counters.
    fn unplayable(_c: &Self::Cand) -> u32 {
        0
    }

    /// A live note is released (its note-off, at `now`): the family ends the note's gestures on its own terms (the lift
    /// and the muting of the profile). `n` and `c` are the note as it was played. The default does nothing.
    #[allow(clippy::too_many_arguments)]
    fn release_live(
        _setup: &Self::Setup,
        _habits: &Self::Habits,
        _st: &mut Self::State,
        _n: &ScoreNote,
        _c: &Self::Cand,
        _now: SampleTime,
        _hum: &Humaniser,
        _sink: &mut ActionSink<'_, Self::Action>,
    ) {
    }

    /// Turn a committed candidate into timed actions. `st` is the state BEFORE the candidate (the previous note's
    /// technique is read from it) and may be updated for the next decision (the technique's own state, e.g. the
    /// finger alternation). `next` is the candidate of the following step on the best path, when the horizon has one.
    /// The humaniser draws the deviations; it is pure and keyed by the notes.
    #[allow(clippy::too_many_arguments)]
    fn realise(
        setup: &Self::Setup,
        habits: &Self::Habits,
        st: &mut Self::State,
        step: &Step,
        c: &Self::Cand,
        next: Option<(&Step, &Self::Cand)>,
        snap: &Self::Snapshot,
        hum: &Humaniser,
        sink: &mut ActionSink<'_, Self::Action>,
    );
}
