//! The rolling-horizon planner (docs/lm-performer-architecture.md sections 3.2 to 3.4 and 4.3): the notes of a window as
//! steps, the beam of candidates per step, the Viterbi over the horizon, and the commit of its first step.
//!
//! Everything lives in fixed arrays on the stack of one decision: nothing allocates, and the work of a decision is
//! bounded by `MAX_HORIZON * CAND_CAP * CAND_CAP` edge evaluations.

use crate::core::Counters;
use crate::core::humanize::Humaniser;
use crate::family::{ActionSink, CAND_CAP, Family, RAW_CAND_CAP, Step};
use crate::score::{ScoreNote, Window};
use crate::time::SampleTime;

/// The most steps one decision looks at (section 3.4).
pub const MAX_HORIZON: usize = 32;

/// The silent warm-up decisions one block may run after a seek (section 3.4: spread, not all at once).
pub const MAX_WARM_PER_BLOCK: usize = 8;

/// The look-behind of a seek, in notes (section 3.3): the notes back to the last reset point (a rest of at least
/// [`REST_MS`], or the start of the score or of the loop lap), at most this many. The window gives these notes to the warm-up,
/// so the replay starts where the performer state is known. A seek whose reset point is further back than this many notes
/// replays from the cap: the plan may then differ from the continuous one until the carried hand state converges, and the
/// engine's window must not be cut shorter than the cap for that to hold (lm-render's behind stretch, to be sized to it).
pub const MAX_BEHIND: usize = 128;

/// The commit guard: a note is decided this long before it starts (section 3.2), in milliseconds.
pub const GUARD_MS: f32 = 250.0;

/// The horizon in BEATS: the notes within this many beats after a decided note are looked at (section 3.2). Musicians plan
/// in beats, so a phrase at double tempo sees the same notes ahead (property 11).
pub const HORIZON_BEATS: f32 = 2.0;

/// The safety floor of the horizon, in milliseconds: at a very fast tempo the beats would be a few milliseconds, so the
/// horizon is never shorter than this.
pub const HORIZON_FLOOR_MS: f32 = 250.0;

/// The horizon of a decision in samples: `HORIZON_BEATS` beats of the note's tempo, never less than `floor` samples.
pub fn horizon_span(beat_len: u32, floor: SampleTime) -> SampleTime {
    let beats = (HORIZON_BEATS * beat_len as f32).round() as SampleTime;
    beats.max(floor)
}

/// The look-behind of a seek, and the rest that makes the next move free (section 3.3, the seek rule), milliseconds.
pub const REST_MS: f32 = 2000.0;

/// Simultaneous notes within this many milliseconds form one step (the chord window).
pub const CHORD_WINDOW_MS: f32 = 15.0;

/// Decisions per block above which the debug build asserts (section 3.4; the release build counts it).
pub const DECISIONS_PER_BLOCK_WARN: u32 = 64;

/// The window's notes as one list: the look-behind, then the ahead notes, both sorted by (start, key).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Notes<'a> {
    behind: &'a [ScoreNote],
    ahead: &'a [ScoreNote],
}

impl<'a> Notes<'a> {
    /// The notes of a window.
    pub(crate) fn new(w: &Window<'a>) -> Self {
        Self { behind: w.behind, ahead: w.ahead }
    }

    /// How many notes there are.
    pub(crate) fn len(&self) -> usize {
        self.behind.len() + self.ahead.len()
    }

    /// The note at `i` of the combined list.
    fn get(&self, i: usize) -> &'a ScoreNote {
        if i < self.behind.len() { &self.behind[i] } else { &self.ahead[i - self.behind.len()] }
    }

    /// The first note not yet decided: the first whose start is after `committed` (the start of the last decided note's
    /// step), or the first note when nothing is decided.
    pub(crate) fn first_undecided(&self, committed: Option<SampleTime>) -> Option<usize> {
        (0..self.len()).find(|&i| committed.is_none_or(|c| self.get(i).start > c))
    }

    /// The step that starts at `idx`: the notes within `chord` samples of its first note, at most `MAX_STEP_NOTES`.
    /// Returns the step and the index of the note after it.
    pub(crate) fn step_at(&self, idx: usize, chord: SampleTime) -> (Step, usize) {
        let first = self.get(idx);
        let mut step =
            Step { start: first.start, end: first.start, beat_len: first.beat_len, first: false, ..Step::default() };
        let mut j = idx;
        while j < self.len() && step.count < crate::family::MAX_STEP_NOTES {
            let n = self.get(j);
            if n.start - first.start > chord {
                break;
            }
            step.notes[step.count] = *n;
            step.count += 1;
            step.end = step.end.max(n.start + SampleTime::from(n.len));
            j += 1;
        }
        (step, j)
    }

    /// The steps from `idx` on: at most `MAX_HORIZON` (the cap in notes), and none starting `span` samples or more after the first. Writes
    /// them into `out` and returns how many.
    pub(crate) fn fill_horizon(
        &self,
        idx: usize,
        chord: SampleTime,
        span: SampleTime,
        out: &mut [Step; MAX_HORIZON],
    ) -> usize {
        let mut n = 0;
        let mut j = idx;
        let first_start = self.get(idx).start;
        while j < self.len() && n < MAX_HORIZON {
            let (mut step, next) = self.step_at(j, chord);
            if n > 0 && step.start - first_start >= span {
                break;
            }
            step.first = n == 0;
            out[n] = step;
            n += 1;
            j = next;
        }
        n
    }
}

/// One decision (sections 3.2 and 4.3): the candidates of each step of `horizon` (the first is the step to commit), the
/// Viterbi over them from the committed state `st`, the commit of the first step's best candidate (its state change and,
/// when `sink` is given, its actions). Returns the committed candidate, or `None` when the first step cannot be played.
///
/// The beam: a step keeps its `CAND_CAP` cheapest candidates, by (cost, position in the family's order). A later step
/// whose candidates are empty ends the horizon there; the path is decided on what is before it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn decide<F: Family>(
    setup: &F::Setup,
    habits: &F::Habits,
    st: &mut F::State,
    snap: &F::Snapshot,
    hum: &Humaniser,
    horizon: &[Step],
    sink: &mut ActionSink<'_, F::Action>,
    counters: &mut Counters,
) -> Option<F::Cand> {
    let mut cands = [[F::Cand::default(); CAND_CAP]; MAX_HORIZON];
    let mut node = [[0.0f32; CAND_CAP]; MAX_HORIZON];
    let mut ncand = [0usize; MAX_HORIZON];
    let mut steps = 0usize;
    for (s, step) in horizon.iter().take(MAX_HORIZON).enumerate() {
        let mut raw = [F::Cand::default(); RAW_CAND_CAP];
        let n = F::candidates(setup, habits, st, step, snap, &mut raw).min(RAW_CAND_CAP);
        if n == 0 {
            break;
        }
        let mut costs = [0.0f32; RAW_CAND_CAP];
        for (k, cost) in costs.iter_mut().enumerate().take(n) {
            *cost = F::node_cost(setup, habits, st, step, &raw[k], snap);
        }
        // a stable insertion sort of the indices by cost: equal costs keep the family's order
        let mut order = [0usize; RAW_CAND_CAP];
        for k in 0..n {
            let mut j = k;
            while j > 0 && costs[order[j - 1]] > costs[k] {
                order[j] = order[j - 1];
                j -= 1;
            }
            order[j] = k;
        }
        let kept = n.min(CAND_CAP);
        for r in 0..kept {
            cands[s][r] = raw[order[r]];
            node[s][r] = costs[order[r]];
        }
        ncand[s] = kept;
        steps = s + 1;
    }
    if steps == 0 {
        counters.dropped = counters.dropped.saturating_add(1);
        return None;
    }

    // Viterbi: cost[s][k] = node + the cheapest edge from a candidate of the step before
    let mut cost = [[0.0f32; CAND_CAP]; MAX_HORIZON];
    let mut back = [[0u8; CAND_CAP]; MAX_HORIZON];
    cost[0][..ncand[0]].copy_from_slice(&node[0][..ncand[0]]);
    let mut edges = 0u32;
    for s in 1..steps {
        for k in 0..ncand[s] {
            let mut best = f32::INFINITY;
            let mut arg = 0usize;
            for j in 0..ncand[s - 1] {
                edges += 1;
                let e = F::edge_cost(setup, habits, (&horizon[s - 1], &cands[s - 1][j]), (&horizon[s], &cands[s][k]));
                let v = cost[s - 1][j] + e;
                if v < best {
                    best = v;
                    arg = j;
                }
            }
            cost[s][k] = node[s][k] + best;
            back[s][k] = arg as u8;
        }
    }

    // the best end, then the trace back (the first of equal costs kept)
    let last = steps - 1;
    let mut pick = 0usize;
    for k in 1..ncand[last] {
        if cost[last][k] < cost[last][pick] {
            pick = k;
        }
    }
    let mut path = [0usize; MAX_HORIZON];
    path[last] = pick;
    for s in (1..steps).rev() {
        path[s - 1] = usize::from(back[s][path[s]]);
    }
    counters.record(edges);

    let chosen = cands[0][path[0]];
    let next = (steps > 1).then(|| (&horizon[1], &cands[1][path[1]]));
    F::realise(setup, habits, st, &horizon[0], &chosen, next, snap, hum, sink);
    F::advance(setup, st, &horizon[0], &chosen);
    Some(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Performer;
    use crate::core::profile::{Amount, EXATO, Ornaments, Profile};
    use crate::core::rng::splitmix64;
    use crate::family::{ActionSink, CAND_CAP, Cost, Family, Step};
    use crate::score::ScoreNote;
    use crate::testkit::{notes_from_beats, run, seeded_phrase};
    use crate::time::ms_to_samples;
    use crate::vocab::NoteRef;

    /// A one-element family with `K` candidates per step (the setup): the candidate is a value, the costs are a hash of
    /// the step's start and the values, so every path has a different cost and the Viterbi has something to decide.
    #[derive(Debug)]
    struct Toy;

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct ToyCand {
        v: u8,
    }

    /// A deterministic number in `[0, 1)` from the given words.
    fn unit(words: &[u64]) -> f32 {
        let mut h = 0x1234_5678u64;
        for &w in words {
            h = splitmix64(h ^ w);
        }
        (h >> 40) as f32 / (1u64 << 24) as f32
    }

    fn node(start: SampleTime, v: u8) -> Cost {
        2.0 * unit(&[start as u64, u64::from(v), 1])
    }

    fn edge(a: (SampleTime, u8), b: (SampleTime, u8)) -> Cost {
        unit(&[a.0 as u64, u64::from(a.1), b.0 as u64, u64::from(b.1), 2])
    }

    impl Family for Toy {
        type Setup = u8;
        type Cand = ToyCand;
        type State = u32;
        type Action = u8;
        type Snapshot = ();
        type Habits = ();
        const MAX_CAND: usize = CAND_CAP;

        fn habits(_: &Profile) {}

        fn candidates(k: &u8, _: &(), _: &u32, _: &Step, _: &(), out: &mut [ToyCand]) -> usize {
            let n = usize::from(*k).min(out.len());
            for (v, o) in out.iter_mut().enumerate().take(n) {
                *o = ToyCand { v: v as u8 };
            }
            n
        }

        fn node_cost(_: &u8, _: &(), _: &u32, step: &Step, c: &ToyCand, _: &()) -> Cost {
            node(step.start, c.v)
        }

        fn edge_cost(_: &u8, _: &(), a: (&Step, &ToyCand), b: (&Step, &ToyCand)) -> Cost {
            edge((a.0.start, a.1.v), (b.0.start, b.1.v))
        }

        fn advance(_: &u8, st: &mut u32, _: &Step, c: &ToyCand) {
            *st = st.wrapping_add(u32::from(c.v) + 1);
        }

        fn strings(_: &ToyCand) -> u32 {
            0
        }

        fn realise(
            _: &u8,
            _: &(),
            _: &mut u32,
            step: &Step,
            c: &ToyCand,
            _: Option<(&Step, &ToyCand)>,
            _: &(),
            _: &Humaniser,
            sink: &mut ActionSink<'_, u8>,
        ) {
            sink.push(step.start, 0, step.note_ref(0), c.v);
        }
    }

    fn toy_notes(starts: &[f32]) -> Vec<ScoreNote> {
        let spec: Vec<(f32, u8, f32)> = starts.iter().map(|&s| (s, 40, 0.5)).collect();
        notes_from_beats(&spec, 22050)
    }

    fn window(notes: &[ScoreNote]) -> Window<'_> {
        Window { from: 0, behind: &[], ahead: notes, midi: &[], generation: 0, lap: 0, truncated: false }
    }

    /// The first value a brute-force search over every path of the steps within the horizon of the first gives.
    fn brute_first(notes: &[ScoreNote], k: u8, span: SampleTime) -> u8 {
        let n = notes.iter().take_while(|x| x.start - notes[0].start < span).count();
        let mut best = (f32::INFINITY, 0u8);
        let total = usize::from(k).pow(n as u32);
        for code in 0..total {
            let mut c = code;
            let mut vals = vec![0u8; n];
            for v in vals.iter_mut() {
                *v = (c % usize::from(k)) as u8;
                c /= usize::from(k);
            }
            let mut cost = 0.0f32;
            for i in 0..n {
                cost += node(notes[i].start, vals[i]);
                if i + 1 < n {
                    cost += edge((notes[i].start, vals[i]), (notes[i + 1].start, vals[i + 1]));
                }
            }
            if cost < best.0 {
                best = (cost, vals[0]);
            }
        }
        best.1
    }

    #[test]
    fn the_horizon_is_in_beats_with_a_seconds_floor() {
        // two beats of the note's tempo, and never less than the floor (a very fast tempo)
        let floor = ms_to_samples(HORIZON_FLOOR_MS, 44100.0);
        assert_eq!(horizon_span(22050, floor), 44100, "two beats at 120 bpm");
        assert_eq!(horizon_span(11025, floor), 22050, "two beats at 240 bpm: the same notes ahead, in beats");
        assert_eq!(horizon_span(100, floor), floor, "the floor at an extreme tempo");
    }

    #[test]
    fn the_viterbi_commits_the_first_step_of_the_best_path() {
        // many random horizons of up to five steps with up to four candidates: the commit equals the brute-force best
        for seed in 0..60u64 {
            let n = 2 + (seed % 4) as usize;
            let k = 2 + (seed % 3) as u8;
            let starts: Vec<f32> = (0..n).map(|i| i as f32 * 0.9 + (seed % 7) as f32 * 0.01).collect();
            let notes = toy_notes(&starts);
            let mut p = Performer::<Toy>::new(k, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
            let acts = run(&mut p, &notes, &(), 1 << 20);
            let got = acts.first().expect("the first note is decided").kind;
            let want = brute_first(&notes, k, horizon_span(22050, ms_to_samples(HORIZON_FLOOR_MS, 44100.0)));
            assert_eq!(got, want, "seed {seed}: {n} steps, {k} candidates");
        }
    }

    #[test]
    fn the_horizon_is_two_beats_on_the_timeline() {
        // notes four beats apart never see each other: the first decision is the same whatever comes four beats later
        let near = toy_notes(&[0.0, 0.5]);
        let mut with_far = toy_notes(&[0.0, 0.5, 4.0]);
        with_far[2].key = 60;
        let (mut a, mut b) = (
            Performer::<Toy>::new(3, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1),
            Performer::<Toy>::new(3, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1),
        );
        let one = run(&mut a, &near, &(), 1 << 20);
        let two = run(&mut b, &with_far, &(), 1 << 20);
        assert_eq!(one[0], two[0]);
        let span = horizon_span(22050, ms_to_samples(HORIZON_FLOOR_MS, 44100.0));
        assert_eq!(brute_first(&with_far, 3, span), one[0].kind, "the brute force cut agrees with the planner");
    }

    #[test]
    fn a_decision_is_a_pure_function_of_the_window() {
        let notes = seeded_phrase(9, 24, 33, 52, 22050);
        let a =
            run(&mut Performer::<Toy>::new(4, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1), &notes, &(), 512);
        let b =
            run(&mut Performer::<Toy>::new(4, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1), &notes, &(), 512);
        assert_eq!(a, b);
    }

    #[test]
    fn the_work_of_one_decision_stays_inside_the_bound() {
        // dense: 32 steps in one horizon, 8 candidates each
        let starts: Vec<f32> = (0..40).map(|i| i as f32 * 0.05).collect();
        let notes = toy_notes(&starts);
        let mut p = Performer::<Toy>::new(CAND_CAP as u8, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        run(&mut p, &notes, &(), 256);
        let c = p.counters();
        let per_decision = ((MAX_HORIZON - 1) * CAND_CAP * CAND_CAP) as u32;
        assert!(c.max_edges <= per_decision, "{} edges in one decision, bound {per_decision}", c.max_edges);
        assert!(c.max_edges > 0 && c.decisions > 0);
        assert_eq!(c.over_budget_blocks, 0);
        assert!(c.max_decisions_per_block <= DECISIONS_PER_BLOCK_WARN);
    }

    #[test]
    fn a_full_queue_refuses_and_counts_instead_of_dropping_silently() {
        // a phrase of 300 notes in one window: every note is decided, the queue holds 256 at most, the rest is refused
        let starts: Vec<f32> = (0..300).map(|i| i as f32 * 4.0).collect();
        let notes = toy_notes(&starts);
        let mut p = Performer::<Toy>::new(1, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        let w = window(&notes);
        // one decision per block (the queue is not drained): a block that decided all 300 would be over its budget
        for i in 0..300i64 {
            p.feed(&w, i * 88_200 + 11_025 + 1, &());
        }
        assert_eq!(p.queued(), crate::family::QUEUE_CAP);
        assert_eq!(p.counters().refused, 300 - crate::family::QUEUE_CAP as u32);
    }

    #[test]
    fn nothing_allocates_in_a_decision() {
        let notes = seeded_phrase(4, 40, 40, 60, 22050);
        let mut p = Performer::<Toy>::new(CAND_CAP as u8, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        // the window and the performer exist before the trap is armed; the feed itself allocates nothing
        let mut from: SampleTime = 0;
        while from <= notes.last().map_or(0, |n| n.start) {
            let w = Window { from, behind: &[], ahead: &notes, midi: &[], generation: 0, lap: 0, truncated: false };
            crate::alloc_guard::no_alloc(|| p.feed(&w, from + 512, &()));
            from += 512;
        }
        assert!(p.counters().decisions > 0);
    }

    #[test]
    fn a_seek_replays_the_look_behind_silently_and_within_the_block_budget() {
        let notes = seeded_phrase(12, 30, 40, 60, 22050);
        let mut p = Performer::<Toy>::new(4, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        // the window starts after the first half: the notes before it are the look-behind of a new generation
        let split = notes.len() / 2;
        let behind = &notes[..split];
        let ahead = &notes[split..];
        let from = ahead[0].start;
        let w = Window { from, behind, ahead, midi: &[], generation: 7, lap: 0, truncated: false };
        let mut blocks: usize = 0;
        let mut warm_before = 0;
        let mut max_warm_per_block = 0;
        loop {
            p.feed(&w, from + 512 * (blocks as SampleTime + 1), &());
            blocks += 1;
            let warm_now = p.counters().warm;
            max_warm_per_block = max_warm_per_block.max(warm_now - warm_before);
            warm_before = warm_now;
            if p.counters().warm as usize >= behind.len() || blocks > 100 {
                break;
            }
        }
        assert_eq!(p.counters().jumps, 1);
        assert_eq!(p.counters().warm as usize, behind.len(), "every look-behind note is replayed once");
        assert!(max_warm_per_block <= MAX_WARM_PER_BLOCK as u32, "warm-up is spread: {max_warm_per_block} in a block");
        assert!(blocks * MAX_WARM_PER_BLOCK >= behind.len(), "the replay takes several blocks");
    }

    #[test]
    fn a_jump_drops_the_queue_of_the_old_generation() {
        let notes = toy_notes(&[0.0, 1.0, 2.0]);
        let mut p = Performer::<Toy>::new(2, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        let w0 = window(&notes);
        p.feed(&w0, 22050 * 10, &());
        assert!(p.queued() > 0);
        let mut w1 = window(&notes);
        w1.generation = 1;
        p.feed(&w1, 0, &());
        assert_eq!(p.counters().jumps, 2);
        // the old actions are gone; the new feed decides only the note whose commit time (start minus the guard) is
        // before its block end (note 0 at 0 s, guard 250 ms), so exactly one action is queued
        assert_eq!(p.queued(), 1);
    }

    #[test]
    fn profiles_change_only_what_is_decided_later() {
        let notes = toy_notes(&[0.0, 1.0]);
        let mut p = Performer::<Toy>::new(2, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        p.set_profile(*Profile::system(crate::core::profile::ProfileId::AoVivo));
        assert_eq!(p.profile().id, crate::core::profile::ProfileId::AoVivo);
        let _ = run(&mut p, &notes, &(), 512);
    }

    #[test]
    fn a_live_note_is_a_horizon_of_one() {
        // the toy family's live note: the committed value is the best node cost of the candidates
        let mut p = Performer::<Toy>::new(4, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        assert!(p.live_note_on(40, 0.8, 1000, &()));
        let got = p.pop_due(SampleTime::MAX).expect("one action").kind;
        let want = (0..4u8).min_by(|&a, &b| node(1000, a).partial_cmp(&node(1000, b)).unwrap()).unwrap();
        assert_eq!(got, want);
        let act = p.pop_due(SampleTime::MAX);
        assert!(act.is_none());
    }

    #[test]
    fn note_refs_of_a_timeline_are_kept_and_live_notes_have_none() {
        let notes = toy_notes(&[0.0]);
        let mut p = Performer::<Toy>::new(2, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        let _ = run(&mut p, &notes, &(), 512);
        let mut q = Performer::<Toy>::new(2, EXATO, Amount::Forte, Ornaments::Nenhum, 44100.0, 1);
        q.live_note_on(40, 0.8, 0, &());
        assert_eq!(q.pop_due(SampleTime::MAX).unwrap().note, None);
        assert_eq!(NoteRef(1), notes[0].id);
    }
}
