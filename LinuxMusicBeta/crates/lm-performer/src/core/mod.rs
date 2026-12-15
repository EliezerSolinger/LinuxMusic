//! The family-independent core: the performer `Performer<F>` (the public step API), the rolling-horizon planner
//! ([`horizon`]), the humaniser ([`humanize`], section 4.8), the counter-based dice ([`rng`]) and the musician profiles
//! ([`profile`]).

pub mod horizon;
pub mod humanize;
pub mod profile;
pub mod rng;

use std::fmt;

use crate::action::{Action, ActionQueue};
use crate::core::horizon::{
    CHORD_WINDOW_MS, DECISIONS_PER_BLOCK_WARN, GUARD_MS, HORIZON_FLOOR_MS, MAX_HORIZON, MAX_WARM_PER_BLOCK, Notes,
    REST_MS, decide, horizon_span,
};
use crate::core::humanize::Humaniser;
use crate::core::profile::{Amount, Ornaments, Profile};
use crate::family::{ActionSink, CAND_CAP, Family, QUEUE_CAP, Step};
use crate::score::{ScoreNote, Window};
use crate::time::{SampleTime, ms_to_samples};
use crate::vocab::{Articulation, ArticulationLane, NoteRef};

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
    base: Profile,
    amount: Amount,
    hum: Humaniser,
    seed: u64,
    sample_rate: f32,
    state: F::State,
    queue: ActionQueue<F::Action, QUEUE_CAP>,
    generation: Option<u32>,
    committed: Option<SampleTime>,
    committed_end: Option<SampleTime>,
    warming: bool,
    guard: SampleTime,
    horizon_floor: SampleTime,
    chord: SampleTime,
    rest: SampleTime,
    group: u32,
    last_live: Option<SampleTime>,
    counters: Counters,
    /// The live notes still held, by MIDI key: the note as it was played and its placement (for its note-off).
    live_held: [Option<(ScoreNote, F::Cand)>; 128],
    /// The identity of the next live note (live notes are numbered: each has its own dice and its own gestures).
    live_seq: u64,
    /// The start of the generation (the seek point): the notes before it are the look-behind, replayed silently; the notes
    /// from it on are decided, whatever block the warm-up is spread over.
    seek_from: SampleTime,
    /// The keyswitches and the CC lane of the written score, when the instrument reads them (see [`ArticulationLane`]).
    lane: Option<ArticulationLane>,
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
    /// A performer for `setup`, playing `profile` (a system profile, unscaled) at `amount` with `ornaments`, at
    /// `sample_rate` Hz, with the project `seed` for the humaniser's dice. The guard, the horizon, the chord window and the
    /// rest are milliseconds in the design and samples here.
    pub fn new(
        setup: F::Setup,
        profile: Profile,
        amount: Amount,
        ornaments: Ornaments,
        sample_rate: f32,
        seed: u64,
    ) -> Self {
        assert!(F::MAX_CAND >= 1 && F::MAX_CAND <= CAND_CAP, "a family keeps 1 to CAND_CAP candidates per step");
        let hum = Humaniser::new(seed, profile.scaled(amount.value()), ornaments, amount.value(), sample_rate);
        let mut setup = setup;
        let habits = F::habits(hum.profile());
        F::prepare(&mut setup, &habits);
        Self {
            setup,
            habits,
            base: profile,
            amount,
            hum,
            seed,
            sample_rate,
            state: F::State::default(),
            queue: ActionQueue::new(),
            generation: None,
            committed: None,
            committed_end: None,
            warming: false,
            guard: ms_to_samples(GUARD_MS, sample_rate),
            horizon_floor: ms_to_samples(HORIZON_FLOOR_MS, sample_rate),
            chord: ms_to_samples(CHORD_WINDOW_MS, sample_rate),
            rest: ms_to_samples(REST_MS, sample_rate),
            group: 0,
            last_live: None,
            counters: Counters::default(),
            live_held: [None; 128],
            live_seq: 0,
            seek_from: 0,
            lane: None,
        }
    }

    /// The profile in force (the system profile, unscaled).
    pub fn profile(&self) -> &Profile {
        &self.base
    }

    /// The amount in force.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// Change the profile. Only the notes decided from now on see it (section 3.2: a lag of at most the guard).
    pub fn set_profile(&mut self, profile: Profile) {
        self.rebuild(profile, self.amount, self.hum.ornaments());
    }

    /// Change the seed of the dice (the notes decided from now on draw from it).
    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
        self.rebuild(self.base, self.amount, self.hum.ornaments());
    }

    /// Change the humanising amount (the same rule as [`Performer::set_profile`]).
    pub fn set_amount(&mut self, amount: Amount) {
        self.rebuild(self.base, amount, self.hum.ornaments());
    }

    /// Change the ornaments choice (ghost fills; off by default). The same rule as [`Performer::set_profile`].
    pub fn set_ornaments(&mut self, ornaments: Ornaments) {
        self.rebuild(self.base, self.amount, ornaments);
    }

    /// Ask for a plucking technique (pick, or fingerstyle) from here on.
    pub fn set_technique(&mut self, t: Articulation) {
        self.hum.set_technique(t);
    }

    /// Where the right hand plucks (a fraction of the string from the bridge), for the notes decided from now on.
    pub fn set_pluck_position(&mut self, p: f32) {
        self.hum.set_pluck_position(p);
    }

    /// Read the written score's keyswitches and CC lane: each timeline note is decided with the technique the lane has at its
    /// start (the lane's default before any message). `None` (the default) leaves the technique to [`Performer::set_technique`].
    /// Live notes always use the technique set with `set_technique`.
    pub fn set_lane(&mut self, lane: Option<ArticulationLane>) {
        self.lane = lane;
    }

    /// Ask for the vibrato choice (off by default; on the long notes when `Longas`).
    pub fn set_vibrato(&mut self, v: crate::core::profile::Vibrato) {
        self.hum.set_vibrato(v);
    }

    fn rebuild(&mut self, profile: Profile, amount: Amount, ornaments: Ornaments) {
        let technique = self.hum.technique();
        let vibrato = self.hum.vibrato();
        let pluck = self.hum.pluck_position();
        let mut hum =
            Humaniser::new(self.seed, profile.scaled(amount.value()), ornaments, amount.value(), self.sample_rate);
        hum.set_technique(technique);
        hum.set_vibrato(vibrato);
        hum.set_pluck_position(pluck);
        self.habits = F::habits(hum.profile());
        F::prepare(&mut self.setup, &self.habits);
        self.hum = hum;
        self.base = profile;
        self.amount = amount;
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

    /// When the next queued action is due (the queue is sorted), if there is one.
    pub fn next_at(&self) -> Option<SampleTime> {
        self.queue.peek().map(|a| a.at)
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
            self.seek_from = w.from;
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
                if first.start < self.seek_from {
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
            if let Some(lane) = self.lane {
                self.hum.set_technique(lane.at(w.midi, first.start));
            }
            let span = horizon_span(first.beat_len, self.horizon_floor);
            let n = notes.fill_horizon(idx, self.chord, span, &mut horizon);
            // the seek rule: a rest of the look-behind (or nothing decided before) makes the first move free
            horizon[0].rest = self.committed_end.is_none_or(|e| first.start - e >= self.rest);
            let committed_at = first.notes()[first.count - 1].start;
            let committed_end = first.end;
            let Performer { setup, habits, state, queue, counters, hum, .. } = self;
            // a silent decision realises too (the hand state moves as it does when the actions are kept), into a sink
            // that discards
            let mut sink = if silent { ActionSink::discard() } else { ActionSink::new(queue) };
            let chosen = decide::<F>(setup, habits, state, snap, hum, &horizon[..n], &mut sink, counters);
            counters.unplayable = counters.unplayable.saturating_add(unplayable_of::<F>(chosen.as_ref()));
            counters.refused = counters.refused.saturating_add(sink.refused());
            self.committed = Some(committed_at);
            self.committed_end = Some(self.committed_end.map_or(committed_end, |e| e.max(committed_end)));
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

    /// Whether [`Performer::feed`] would decide or replay anything for this window up to `block_end`: a new generation, a
    /// warm-up in progress, or a note whose commit time is before `block_end`. A host that reads the body's snapshot only
    /// to feed asks this first, so a block with nothing to decide costs nothing.
    pub fn is_due(&self, w: &Window<'_>, block_end: SampleTime) -> bool {
        if self.generation != Some(w.generation) {
            return true;
        }
        let notes = Notes::new(w);
        let Some(idx) = notes.first_undecided(self.committed) else { return false };
        if self.warming {
            return true;
        }
        let (first, _) = notes.step_at(idx, self.chord);
        first.start - self.guard < block_end
    }

    /// The identity of the last live note played (its actions carry it, queued or fired).
    pub fn last_live_note(&self) -> NoteRef {
        NoteRef(self.live_seq)
    }

    /// The actions waiting in the queue, in time order (a host looks up which string a planned note was given).
    pub fn pending(&self) -> impl Iterator<Item = &Action<F::Action>> + '_ {
        self.queue.iter()
    }

    /// A live note (no written length, no lookahead): decided at once on the causal path, a horizon of one step, against
    /// the same hand state as the timeline notes (section 4.7). The chord window of the live notes is the one of
    /// `Fingering` (a note within it of the last live note joins its group and may not take the group's strings). A live
    /// note after a rest of the look-behind moves the hand for free, as a timeline note does.
    /// Returns whether the note was played.
    pub fn live_note_on(&mut self, key: u8, velocity: f32, now: SampleTime, snap: &F::Snapshot) -> bool {
        let within = self.last_live.is_some_and(|t| now - t <= self.chord);
        if !within {
            self.group = 0;
        }
        self.last_live = Some(now);
        self.live_seq += 1;
        let mut step = Step { start: now, end: now, beat_len: 1, first: true, live: true, count: 1, ..Step::default() };
        step.forbidden = self.group;
        step.rest = self.committed_end.is_some_and(|e| now - e >= self.rest);
        step.notes[0] = ScoreNote {
            id: NoteRef(self.live_seq),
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
        let Performer { setup, habits, state, queue, counters, hum, .. } = self;
        let mut sink = ActionSink::new(queue);
        let chosen = decide::<F>(setup, habits, state, snap, hum, std::slice::from_ref(&step), &mut sink, counters);
        counters.refused = counters.refused.saturating_add(sink.refused());
        self.committed_end = Some(now);
        match chosen {
            Some(c) => {
                self.counters.unplayable = self.counters.unplayable.saturating_add(F::unplayable(&c));
                self.group |= F::strings(&c);
                self.live_held[usize::from(key & 127)] = Some((step.notes[0], c));
                true
            }
            None => {
                self.counters.unplayable = self.counters.unplayable.saturating_add(1);
                false
            }
        }
    }

    /// The note-off of a live note on `key` at `now`: the family lifts the note's finger and mutes the profile's way (a
    /// hammer that took the finger over is not undone). A note-off with no live note held on the key does nothing and
    /// returns `false`. Note-offs do not need the body's snapshot: the release is the player's, not the string's.
    pub fn live_note_off(&mut self, key: u8, now: SampleTime) -> bool {
        let Some((n, c)) = self.live_held[usize::from(key & 127)].take() else { return false };
        let Performer { setup, habits, state, queue, counters, hum, .. } = self;
        let mut sink = ActionSink::new(queue);
        F::release_live(setup, habits, state, &n, &c, now, hum, &mut sink);
        counters.refused = counters.refused.saturating_add(sink.refused());
        true
    }

    /// A new generation (a seek, an edit, a stop and play): the queue of not-yet-due actions goes, the hand state
    /// restarts, and the look-behind is replayed silently before any note is decided.
    fn jump(&mut self, generation: u32) {
        self.generation = Some(generation);
        self.queue.clear();
        self.state = F::State::default();
        self.committed = None;
        self.committed_end = None;
        self.warming = true;
        self.group = 0;
        self.last_live = None;
        self.counters.jumps = self.counters.jumps.saturating_add(1);
    }
}
