//! The family-independent core: the performer `Performer<F>` (the public step API), the rolling-horizon planner
//! ([`horizon`]), the counter-based dice of the humaniser ([`rng`]) and the musician profiles ([`profile`]).
//!
//! The humaniser (`humanize`, section 4.8) and the snapshot helpers of the families come with later steps (P4, P6).

pub mod horizon;
pub mod profile;
pub mod rng;

use std::fmt;

use crate::action::{Action, ActionQueue};
use crate::core::horizon::{
    CHORD_WINDOW_MS, DECISIONS_PER_BLOCK_WARN, GUARD_MS, HORIZON_MS, MAX_HORIZON, MAX_WARM_PER_BLOCK, Notes, decide,
};
use crate::core::profile::Profile;
use crate::family::{ActionSink, CAND_CAP, Family, QUEUE_CAP, Step};
use crate::score::{ScoreNote, Window};
use crate::time::{SampleTime, ms_to_samples};
use crate::vocab::NoteRef;

/// The work and the health of the planner, for telemetry and the tests (section 3.4). Counts only; they never change a
/// decision. Saturating.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Committed decisions that were played (or dropped), not counting the silent warm-up.
    pub decisions: u32,
    /// Silent warm-up decisions after a seek.
    pub warm: u32,
    /// Steps no candidate could play (dropped).
    pub dropped: u32,
    /// Edge evaluations, all decisions.
    pub edges: u32,
    /// The most edge evaluations of one decision.
    pub max_edges: u32,
    /// The most decisions (played and warm-up) in one block.
    pub max_decisions_per_block: u32,
    /// Blocks that went over [`DECISIONS_PER_BLOCK_WARN`].
    pub over_budget_blocks: u32,
    /// Actions the queue refused (full).
    pub refused: u32,
    /// Windows the engine cut (`truncated`).
    pub truncated_blocks: u32,
    /// Jumps of the generation (seeks, edits): the queue was dropped and the warm-up began.
    pub jumps: u32,
    /// Notes not played as written: folded an octave, dropped from a chord, or dropped whole.
    pub unplayable: u32,
}

impl Counters {
    /// One decision of `edges` evaluations.
    pub(crate) fn record(&mut self, edges: u32) {
        self.decisions = self.decisions.saturating_add(1);
        self.edges = self.edges.saturating_add(edges);
        self.max_edges = self.max_edges.max(edges);
    }
}

/// The notes a decision could not play as written: a dropped step counts as one, a candidate by its family.
fn unplayable_of<F: Family>(chosen: Option<&F::Cand>) -> u32 {
    chosen.map_or(1, F::unplayable)
}

/// The performer of one instrument: the committed hand state, the queue of due actions, and the planner that decides
/// the notes ahead of their time. Nothing allocates after [`Performer::new`].
pub struct Performer<F: Family> {
    setup: F::Setup,
    habits: F::Habits,
    profile: Profile,
    state: F::State,
    queue: ActionQueue<F::Action, QUEUE_CAP>,
    generation: Option<u32>,
    committed: Option<SampleTime>,
    warming: bool,
    guard: SampleTime,
    span: SampleTime,
    chord: SampleTime,
    group: u32,
    last_live: Option<SampleTime>,
    counters: Counters,
}

impl<F: Family> fmt::Debug for Performer<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Performer")
            .field("committed", &self.committed)
            .field("counters", &self.counters)
            .finish_non_exhaustive()
    }
}

impl<F: Family> Performer<F> {
    /// A performer for `setup`, playing with `profile`, at `sample_rate` Hz (the guard, the horizon and the chord window
    /// are milliseconds in the design and samples here).
    pub fn new(setup: F::Setup, profile: Profile, sample_rate: f32) -> Self {
        assert!(F::MAX_CAND >= 1 && F::MAX_CAND <= CAND_CAP, "a family keeps 1 to CAND_CAP candidates per step");
        Self {
            setup,
            habits: F::habits(&profile),
            profile,
            state: F::State::default(),
            queue: ActionQueue::new(),
            generation: None,
            committed: None,
            warming: false,
            guard: ms_to_samples(GUARD_MS, sample_rate),
            span: ms_to_samples(HORIZON_MS, sample_rate),
            chord: ms_to_samples(CHORD_WINDOW_MS, sample_rate),
            group: 0,
            last_live: None,
            counters: Counters::default(),
        }
    }

    /// The profile now in force (it applies to the notes not yet decided).
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Change the profile. Only the notes decided from now on see it (section 3.2: a lag of at most the guard).
    pub fn set_profile(&mut self, profile: Profile) {
        self.habits = F::habits(&profile);
        self.profile = profile;
    }

    /// The committed hand state (read-only).
    pub fn state(&self) -> &F::State {
        &self.state
    }

    /// The counters.
    pub fn counters(&self) -> &Counters {
        &self.counters
    }

    /// The next action due at or before `now`, in time order.
    pub fn pop_due(&mut self, now: SampleTime) -> Option<Action<F::Action>> {
        self.queue.pop_due(now)
    }

    /// The actions waiting in the queue.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Drop every action not yet due (a stop, a locate: the notes they belong to never start now).
    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// The planner's step for the window: decides the notes whose commit time (start minus the guard) is before
    /// `block_end`, in time order, and queues their actions. After a generation change it first replays the
    /// look-behind notes silently (at most [`MAX_WARM_PER_BLOCK`] per call) so the hand state converges (section 3.3).
    pub fn feed(&mut self, w: &Window<'_>, block_end: SampleTime, snap: &F::Snapshot) {
        if self.generation != Some(w.generation) {
            self.jump(w.generation);
        }
        if w.truncated {
            self.counters.truncated_blocks = self.counters.truncated_blocks.saturating_add(1);
        }
        let notes = Notes::new(w);
        let mut budget = MAX_WARM_PER_BLOCK;
        let mut decided = 0u32;
        let mut horizon = [Step::default(); MAX_HORIZON];
        while let Some(idx) = notes.first_undecided(self.committed) {
            let (first, _) = notes.step_at(idx, self.chord);
            let silent = if self.warming {
                if first.start < w.from {
                    true
                } else {
                    self.warming = false;
                    false
                }
            } else {
                false
            };
            if silent {
                if budget == 0 {
                    break;
                }
                budget -= 1;
            } else if first.start - self.guard >= block_end {
                break;
            }
            let n = notes.fill_horizon(idx, self.chord, self.span, &mut horizon);
            let committed_at = first.notes()[first.count - 1].start;
            let Performer { setup, habits, state, queue, counters, .. } = self;
            let mut sink = ActionSink::new(queue);
            let target = if silent { None } else { Some(&mut sink) };
            let chosen = decide::<F>(setup, habits, state, snap, &horizon[..n], target, counters);
            counters.unplayable = counters.unplayable.saturating_add(unplayable_of::<F>(chosen.as_ref()));
            counters.refused = counters.refused.saturating_add(sink.refused());
            self.committed = Some(committed_at);
            if silent {
                self.counters.warm = self.counters.warm.saturating_add(1);
            } else {
                decided += 1;
            }
        }
        let warm_now = (MAX_WARM_PER_BLOCK - budget) as u32;
        let total = decided + warm_now;
        self.counters.max_decisions_per_block = self.counters.max_decisions_per_block.max(total);
        if total > DECISIONS_PER_BLOCK_WARN {
            self.counters.over_budget_blocks = self.counters.over_budget_blocks.saturating_add(1);
            debug_assert!(false, "{total} decisions in one block (limit {DECISIONS_PER_BLOCK_WARN})");
        }
    }

    /// A live note (no written length, no lookahead): decided at once on the causal path, a horizon of one step, against
    /// the same hand state as the timeline notes (section 4.7). The chord window of the live notes is the one of
    /// `Fingering` (a note within it of the last live note joins its group and may not take the group's strings).
    /// Returns whether the note was played.
    pub fn live_note_on(&mut self, key: u8, velocity: f32, now: SampleTime, snap: &F::Snapshot) -> bool {
        let within = self.last_live.is_some_and(|t| now - t <= self.chord);
        if !within {
            self.group = 0;
        }
        self.last_live = Some(now);
        let mut step = Step { start: now, end: now, beat_len: 1, first: true, live: true, count: 1, ..Step::default() };
        step.forbidden = self.group;
        step.notes[0] = ScoreNote {
            id: NoteRef(0),
            lap: 0,
            start: now,
            len: 0,
            key,
            channel: 0,
            velocity,
            beat_pos: 0.0,
            beat_len: 1,
            bar_beats: 4,
            bend: Default::default(),
        };
        let Performer { setup, habits, state, queue, counters, .. } = self;
        let mut sink = ActionSink::new(queue);
        let chosen = decide::<F>(setup, habits, state, snap, std::slice::from_ref(&step), Some(&mut sink), counters);
        counters.refused = counters.refused.saturating_add(sink.refused());
        match chosen {
            Some(c) => {
                self.counters.unplayable = self.counters.unplayable.saturating_add(F::unplayable(&c));
                self.group |= F::strings(&c);
                true
            }
            None => {
                self.counters.unplayable = self.counters.unplayable.saturating_add(1);
                false
            }
        }
    }

    /// A new generation (a seek, an edit, a stop and play): the queue of not-yet-due actions goes, the hand state
    /// restarts, and the look-behind is replayed silently before any note is decided.
    fn jump(&mut self, generation: u32) {
        self.generation = Some(generation);
        self.queue.clear();
        self.state = F::State::default();
        self.committed = None;
        self.warming = true;
        self.group = 0;
        self.last_live = None;
        self.counters.jumps = self.counters.jumps.saturating_add(1);
    }
}
