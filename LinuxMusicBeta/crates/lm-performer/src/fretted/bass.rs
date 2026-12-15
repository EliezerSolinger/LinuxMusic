//! The bass family (docs/lm-performer-architecture.md section 4): the fretted hands on a bass, the first customer of the
//! performer.
//!
//! The candidates (section 4.1): a single note has one candidate per string that can sound it (the window of each is the
//! cheapest for it: from the committed hand on the first step, the causal rule of section 4.6; the window's centre on later
//! steps). A chord has up to eight candidates, the cheapest full assignments of its keys (section 4.5), or the solver's
//! best partial one when no full assignment exists. A note no string can sound folds UP an octave (section 10); a note still
//! unplayable is dropped and counted.
//!
//! The costs (section 4.2): the node cost is the placement cost of `cost.rs` (the weights of `Fingering`); the edge cost adds
//! the timing-dependent terms of the horizon. The first step of a decision pays the movement from the committed hand and
//! the busy strings, as `Fingering` does, unless it follows a rest (the seek rule, section 3.3): then the move is free and
//! the strings are silent, so the first note after a rest does not depend on the state before the rest.
//!
//! The realisation (sections 4.4 and 4.8): the technique of each note (legato, slide, muting, ghosts, finger alternation,
//! the pick stroke) and the humaniser's deviations (timing, velocity, mistakes), applied to the committed placement.

use super::action::{Damper, FrettedAction, Pluck, VibratoKind};
use super::chord::{MAX_CHORD, Solver};
use super::cost::{FingeringWeights, movement_cost, note_cost};
use super::snapshot::{FrettedSnapshot, ringing_for};
use super::technique::{self, GHOST_FILL_VELOCITY, GHOST_VELOCITY, Link, Prev};
use super::{FrettedGeometry, MAX_STRINGS, Placed};
use crate::core::humanize::Humaniser;
use crate::core::profile::{Ornaments, Profile, ProfileId, Vibrato};
use crate::core::rng::Stream;
use crate::family::{ActionSink, Cost, Family, Step};
use crate::score::ScoreNote;
use crate::time::SampleTime;
use crate::vocab::{Articulation, Curve, Direction, Finger, NoteRef};

/// The live subset's windows (section 4.6, causal): a live note is legato with the previous live note within this long, and
/// the previous live note still rings within `LIVE_RING_MS`; a live phrase starts on the index after `LIVE_REST_MS` of rest.
const LIVE_LEGATO_MS: f32 = 250.0;
const LIVE_RING_MS: f32 = 500.0;
const LIVE_REST_MS: f32 = 1000.0;

/// The tremolo picking rate (strokes per beat, `[guess]`) and the vibrato of the long notes (section 4.4 item 8, `[guess]`).
const TREMOLO_RATE: f32 = 4.0;
const VIBRATO_ONSET_MS: f32 = 250.0;
const VIBRATO_DEPTH: f32 = 0.25;
const VIBRATO_RATE: f32 = 5.0;

/// The light touch the left finger keeps on the string when a note ends (`FrettingConfig`'s rest pressure): it damps the
/// string as a bassist's finger does, and on an open string it is the finger that touches it. A full lift would let the
/// string ring at the open pitch.
pub const REST_TOUCH: f32 = 0.15;

/// The pick's contact angle (`0..=1`, flat and bright to angled and mellow), the model's own plectrum.
const PICK_ANGLE: f32 = 0.6;

/// Under the muted technique a written velocity up to this is a dead note (the model's own threshold).
const MUTED_GHOST_VELOCITY: f32 = 0.35;

/// Where the palm-muted finger plucks, as a fraction of the string from the bridge (nearer the bridge than the open
/// hand's: the palm rests there).
const PALM_POSITION: f32 = 0.175;

/// A live pick stroke after another within this long alternates down and up (a long pause strikes down).
const LIVE_PICK_ALT_MS: f32 = 350.0;

/// The middle finger's contact moves this far along the string (2 to 4 per cent of the length, section 4.4 item 8).
const MIDDLE_POSITION: f32 = 0.03;

/// The most chord assignments one chord keeps as candidates (section 4.5).
pub const CHORD_KEEP: usize = 8;

/// The most assignments one chord's search may visit (the work bound of section 3.4 for a chord).
pub const CHORD_EVALS: u32 = 40_000;

/// The numbers of the bass's habits, per musician profile (sections 4.2 and 4.4). Every number is `[guess]`, to be tuned by
/// ear. `w` is the `Fingering` weights, unchanged for the exact profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BassHabits {
    /// The placement weights of `Fingering`: movement (the shift per fret), centre, fret, open strings, busy.
    pub w: FingeringWeights,
    /// Frets the hand moves for free with no time between two notes (the window's own give). `[guess]`.
    pub reach0: f32,
    /// Frets more it may move per beat of gap between two notes. `[guess]`.
    pub reach_per_beat: f32,
    /// Cost per string crossed between two notes, divided by `cross_floor + ioi` in beats: fast crossings cost more.
    pub w_cross: f32,
    /// The floor of the crossing's speed term, beats (`0.2` is 0.1 s at 120 bpm). `[guess]`.
    pub cross_floor: f32,
    /// Bonus (a negative cost) of a same-string hammer or pull: one to four frets apart, linked by overlap or a short gap.
    pub w_legato: f32,
    /// The gap in beats still linked as legato, besides a written overlap. `[guess]`.
    pub legato_gap: f32,
    /// The most a hammer may be louder than the note it follows (the ratio of velocities, `(unverified)` playing rule).
    pub legato_loud: f32,
    /// Bonus of a same-string slide: more than four frets apart with a written overlap.
    pub w_slide: f32,
    /// Cost of moving to another string while the previous note still rings (the damper is needed). `[guess]`.
    pub w_mute: f32,
    /// Beats after a note that it still rings, for the muting cost. `[guess]`.
    pub ring_beats: f32,
    /// Cost of a repeated pitch placed on another string or fret (a repeat changes place only for a reason).
    pub w_repeat: f32,
    /// Cost per fret of a shift beyond the reachable distance plus one span (never infinite, so a path always exists).
    pub w_unplayable: f32,
    /// Cost per octave a note is folded up (section 10).
    pub fold_cost: f32,
    /// The shortest and the longest slide, milliseconds (`[guess]`).
    pub slide_ms: (f32, f32),
    /// The stretch the hand can make between its first and last finger, millimetres (`[guess]`: a large hand about 190,
    /// a small one about 150). The window of a position covers no more frets than this reaches (the hard limit).
    pub reach_mm: f32,
    /// The chance that a string crossing of one adjacent string keeps the same finger (a rake), `[guess]`, times the amount.
    pub p_rake: f32,
    /// The length of an ornamental slide into a note, milliseconds (`[guess]`).
    pub ornament_slide_ms: f32,
    /// How long the finger takes to leave a released note, milliseconds (`[guess]`; the exact profile leaves at once).
    pub release_ms: f32,
}

/// The exact profile and the studio takes: the `Fingering` weights, the base timing terms.
const STUDIO: BassHabits = BassHabits {
    w: FingeringWeights {
        movement: 2.0,
        centre: 0.25,
        fret: 0.15,
        open_low: -1.0,
        open_high: 0.75,
        low_position: 3,
        busy: 0.75,
    },
    reach0: 2.0,
    reach_per_beat: 4.0,
    w_cross: 0.6,
    cross_floor: 0.2,
    w_legato: 0.8,
    legato_gap: 0.25,
    legato_loud: 1.15,
    w_slide: 0.6,
    w_mute: 0.5,
    ring_beats: 0.5,
    w_repeat: 0.4,
    w_unplayable: 10.0,
    fold_cost: 1.0,
    slide_ms: (40.0, 250.0),
    reach_mm: 170.0,
    p_rake: 0.0,
    ornament_slide_ms: 90.0,
    release_ms: 12.0,
};

/// The exact profile: the planner at its full physical reach (a large hand, about 190 mm), so a four-fret window stands at any
/// position of a 34-inch scale and the causal baseline of `Fingering` is unchanged.
const EXACT: BassHabits = BassHabits { reach_mm: 190.0, release_ms: 0.0, ..STUDIO };

/// Live playing: more legato over a short gap, a little more ringing.
const AO_VIVO: BassHabits =
    BassHabits { w_legato: 1.0, legato_gap: 0.5, w_mute: 0.4, reach_mm: 180.0, p_rake: 0.3, ..STUDIO };

/// A beginner: a stiffer hand (smaller reach), open strings preferred more strongly, no gap trick, late mutes.
const INICIANTE: BassHabits = BassHabits {
    w: FingeringWeights { movement: 2.5, open_low: -1.5, ..STUDIO.w },
    reach0: 1.0,
    reach_per_beat: 2.0,
    w_legato: 0.3,
    legato_gap: 0.0,
    w_mute: 0.8,
    ring_beats: 0.75,
    reach_mm: 150.0,
    release_ms: 35.0,
    ..STUDIO
};

/// The habits of a profile.
pub fn habits_of(profile: &Profile) -> BassHabits {
    match profile.id {
        ProfileId::Iniciante => INICIANTE,
        ProfileId::Estudio => STUDIO,
        ProfileId::Exato => EXACT,
        ProfileId::AoVivo => AO_VIVO,
    }
}

/// The hand state the bass carries between decisions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BassState {
    /// The lowest fret of the hand's window, counted from the capo.
    pub lo: u8,
    /// The previous committed single note (the legato and the muting read it).
    pub prev: Prev,
    /// The finger of the next pluck: 0 index, 1 middle (the alternation, section 4.4 item 7).
    pub finger: u8,
    /// The time of the last pluck on each string, for the minimum spacing (section 7.2 property 1).
    pub last_pluck: [SampleTime; MAX_STRINGS],
    /// The time from which each string's finger may land again: the lift of its previous note (no spacing added).
    pub free_at: [SampleTime; MAX_STRINGS],
    /// The lift of the note being committed is owed to the next note (its link decided that the finger stays down).
    pub owed: bool,
    /// The notes whose finger a hammer or a pull took over (the last few): their note-off lifts nothing.
    pub taken: [NoteRef; TAKEN_RING],
    /// The next slot of `taken` to write.
    pub taken_at: usize,
    /// The direction and time of the last pick stroke (the live pick alternates from them).
    pub last_dir: Direction,
    /// See `last_dir`.
    pub last_stroke: SampleTime,
}

/// How many taken-over notes the state remembers (the live legato chains are short).
/// (sized from the strings: a finger is taken over once per string it moves along, so twice the most strings of a body
/// holds every takeover a chord and its legato can leave pending)
const TAKEN_RING: usize = 2 * MAX_STRINGS;

impl BassState {
    /// Note `id`'s finger was taken over by a hammer or a pull.
    fn mark_taken(&mut self, id: NoteRef) {
        self.taken[self.taken_at] = id;
        self.taken_at = (self.taken_at + 1) % TAKEN_RING;
    }

    /// Whether note `id`'s finger was taken over.
    fn was_taken(&self, id: NoteRef) -> bool {
        self.taken.contains(&id)
    }
}

impl Default for BassState {
    fn default() -> Self {
        Self {
            lo: 0,
            prev: Prev::default(),
            finger: 0,
            last_pluck: [SampleTime::MIN / 4; MAX_STRINGS],
            free_at: [SampleTime::MIN / 4; MAX_STRINGS],
            owed: false,
            taken: [NoteRef(0); TAKEN_RING],
            taken_at: 0,
            last_dir: Direction::Up,
            last_stroke: SampleTime::MIN / 4,
        }
    }
}

/// What the body reports to a decision (the fretted snapshot of section 2.3).
pub type FrettedSnap = FrettedSnapshot;

/// A candidate placement of one step: the hand's window after it, the placement of each note of the step (aligned with
/// the step's notes), the strings it takes, and how many notes it could not play as written.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BassCand {
    /// The hand's window after the step (the lowest fret).
    pub lo: u8,
    /// Octaves folded, in semitones (0, 12 or 24), for a single note: up for a note below the range, down for one above it.
    pub shift: u8,
    /// The note was folded down (it is above the highest key).
    pub down: bool,
    /// Notes of the step that are dropped (a chord key no string takes).
    pub dropped: u8,
    /// The strings the step takes (bit `s` = string `s`).
    pub used: u32,
    /// The placement of each note of the step, `None` for a dropped note.
    pub placed: [Option<Placed>; MAX_CHORD],
}

/// The bass family.
#[derive(Debug)]
pub struct BassFamily;

/// The string and fret of the first placed note of a candidate.
fn head(c: &BassCand) -> Option<Placed> {
    c.placed.iter().flatten().next().copied()
}

/// Whether the first step of a decision plans from the committed hand (not after a rest, where the move is free).
fn from_committed(step: &Step) -> bool {
    step.first && !step.rest
}

/// The busy cost of string `s`: the strings that ring cost more to take (the snapshot, the first step only).
fn busy(h: &BassHabits, step: &Step, snap: &FrettedSnap, s: usize) -> f32 {
    if (ringing_for(snap, step) >> s) & 1 == 1 { h.w.busy } else { 0.0 }
}

/// The span a window may cover: the physical limit of the hand at that position, HARD (section 4.2 and property 8).
fn span_for(g: &FrettedGeometry, h: &BassHabits, lo: u8) -> u8 {
    g.physical_span(lo, h.reach_mm)
}

/// The window of a fretted note on a string, the cheapest for it: from the committed hand when the step plans from it
/// (the causal rule), from the window's own centre otherwise. Ties keep the lowest window, as `Fingering` does.
fn window_for(g: &FrettedGeometry, h: &BassHabits, cur: u8, committed: bool, rel: u8, busy: f32) -> u8 {
    let mut best: Option<(f32, u8)> = None;
    for win in 0..=g.frets {
        let v = if committed {
            match note_cost(&h.w, span_for(g, h, win), win, cur, busy, rel) {
                Some(c) => c + movement_cost(&h.w, cur, win),
                None => continue,
            }
        } else {
            match note_cost(&h.w, span_for(g, h, win), win, win, 0.0, rel) {
                Some(c) => c,
                None => continue,
            }
        };
        if best.is_none_or(|(b, _)| v < b) {
            best = Some((v, win));
        }
    }
    best.map_or(cur, |(_, w)| w)
}

/// The candidates of a single note sounding `key` (the note folded by `shift`): one per string that can sound it and is
/// not forbidden by the live chord group. Ordered by (window, string), the order `Fingering`'s search breaks ties in.
#[allow(clippy::too_many_arguments)]
fn single(
    g: &FrettedGeometry,
    h: &BassHabits,
    st: &BassState,
    step: &Step,
    snap: &FrettedSnap,
    key: u8,
    shift: u8,
    down: bool,
    out: &mut [BassCand],
) -> usize {
    let setup = g.setup();
    let committed = from_committed(step);
    let mut n = 0;
    for s in 0..usize::from(g.strings) {
        if (step.forbidden >> s) & 1 == 1 {
            continue;
        }
        let Some(rel) = setup.rel(s, key) else { continue };
        let lo = if rel == 0 {
            open_window(st, step)
        } else {
            window_for(g, h, st.lo, committed, rel, busy(h, step, snap, s))
        };
        if n == out.len() {
            break;
        }
        let mut placed = [None; MAX_CHORD];
        placed[0] = Some(Placed { string: s as u8, fret: rel });
        out[n] = BassCand { lo, shift, down, dropped: 0, used: 1 << s, placed };
        n += 1;
    }
    // insertion sort by (window, string): the order of the search, so the first of equal costs is the same one
    for k in 1..n {
        let mut j = k;
        while j > 0 && sort_key(&out[j - 1]) > sort_key(&out[j]) {
            out.swap(j - 1, j);
            j -= 1;
        }
    }
    n
}

/// The window an open string is planned with: the committed hand, or the home position after a rest (state-free).
fn open_window(st: &BassState, step: &Step) -> u8 {
    if from_committed(step) {
        st.lo
    } else if step.rest {
        0
    } else {
        st.lo
    }
}

fn sort_key(c: &BassCand) -> (u8, u8) {
    (c.lo, head(c).map_or(u8::MAX, |p| p.string))
}

/// The cost of a full assignment of a chord: the node cost's arithmetic, in the same order (so a candidate's cost is the
/// cost the decision sees).
fn assignment_cost(
    g: &FrettedGeometry,
    h: &BassHabits,
    st: &BassState,
    step: &Step,
    snap: &FrettedSnap,
    win: u8,
    placed: &[Option<Placed>],
) -> f32 {
    let committed = from_committed(step);
    let cur = if committed { st.lo } else { win };
    let mut total = 0.0f32;
    for p in placed.iter().flatten() {
        let s = usize::from(p.string);
        if let Some(v) = note_cost(&h.w, span_for(g, h, win), win, cur, busy(h, step, snap, s), p.fret) {
            total += v;
        }
    }
    if committed {
        total += movement_cost(&h.w, st.lo, win);
    }
    total
}

/// The top candidates of a chord: its full assignments, cheapest first, ties in the search's order (window ascending, then
/// the strings in key order ascending). When no full assignment exists, the solver's best partial placement is the one
/// candidate (the dropped keys are counted).
fn chord(
    g: &FrettedGeometry,
    h: &BassHabits,
    st: &BassState,
    step: &Step,
    snap: &FrettedSnap,
    out: &mut [BassCand],
) -> usize {
    let m = step.count.min(MAX_CHORD);
    if m == 0 || out.is_empty() {
        return 0;
    }
    let mut keys = [0u8; MAX_CHORD];
    for (k, note) in keys.iter_mut().zip(step.notes()) {
        *k = note.key;
    }
    let setup = g.setup();
    let mut kept: [(f32, BassCand); CHORD_KEEP] = [(f32::INFINITY, BassCand::default()); CHORD_KEEP];
    let mut nkept = 0usize;
    let mut evals = 0u32;
    let mut pick = [None; MAX_CHORD];
    'windows: for win in 0..=g.frets {
        let mut walk = Walk {
            g,
            h,
            st,
            step,
            snap,
            keys: &keys[..m],
            win,
            setup: &setup,
            pick: &mut pick,
            kept: &mut kept,
            nkept: &mut nkept,
            evals: &mut evals,
        };
        walk.assign(0, 0);
        if evals >= CHORD_EVALS {
            break 'windows;
        }
    }
    if nkept > 0 {
        for (slot, (_, c)) in out.iter_mut().zip(kept[..nkept].iter()) {
            *slot = *c;
        }
        return nkept.min(out.len());
    }
    // no full assignment: the solver's best partial placement, from the committed hand (or the home window after a rest)
    let solver = Solver { setup, w: h.w };
    let mut placed = [None; MAX_CHORD];
    let sounding = ringing_for(snap, step);
    let lo = if from_committed(step) { st.lo } else { 0 };
    let group = solver.place_group(lo, sounding, step.forbidden, &keys[..m], &mut placed);
    if group.used == 0 {
        return 0;
    }
    // the solver measures its window in frets only: a fretted key beyond the hand's physical reach is dropped here, so the
    // hard limit holds on every path (section 4.2)
    let hand = group.hand.unwrap_or(lo);
    let reach = span_for(g, h, hand);
    let mut dropped = m - placed.iter().filter(|p| p.is_some()).count();
    let mut used = group.used;
    for slot in placed.iter_mut() {
        if let Some(p) = slot.filter(|p| p.fret.saturating_sub(hand) > reach) {
            used &= !(1u32 << p.string);
            *slot = None;
            dropped += 1;
        }
    }
    out[0] = BassCand { lo: hand, shift: 0, down: false, dropped: dropped as u8, used, placed };
    1
}

/// The depth-first walk of the assignments of one window (the state of the chord search).
struct Walk<'a, 'b> {
    g: &'a FrettedGeometry,
    h: &'a BassHabits,
    st: &'a BassState,
    step: &'a Step,
    snap: &'a FrettedSnap,
    keys: &'a [u8],
    win: u8,
    setup: &'a crate::fretted::FrettedSetup<'b>,
    pick: &'a mut [Option<Placed>; MAX_CHORD],
    kept: &'a mut [(f32, BassCand); CHORD_KEEP],
    nkept: &'a mut usize,
    evals: &'a mut u32,
}

impl Walk<'_, '_> {
    fn assign(&mut self, i: usize, used: u32) {
        if *self.evals >= CHORD_EVALS {
            return;
        }
        if i == self.keys.len() {
            *self.evals += 1;
            let cost =
                assignment_cost(self.g, self.h, self.st, self.step, self.snap, self.win, &self.pick[..self.keys.len()]);
            self.keep(cost, used);
            return;
        }
        for s in 0..usize::from(self.g.strings) {
            let bit = 1u32 << s;
            if used & bit != 0 || (self.step.forbidden & bit) != 0 {
                continue;
            }
            let Some(rel) = self.setup.rel(s, self.keys[i]) else { continue };
            // the window must hold the note (the same test the solver makes)
            if note_cost(&self.h.w, span_for(self.g, self.h, self.win), self.win, self.win, 0.0, rel).is_none()
                && rel != 0
            {
                continue;
            }
            self.pick[i] = Some(Placed { string: s as u8, fret: rel });
            self.assign(i + 1, used | bit);
            self.pick[i] = None;
            if *self.evals >= CHORD_EVALS {
                return;
            }
        }
    }

    /// Keep the assignment if it is among the cheapest so far (a stable insertion: equal costs keep the search's order).
    fn keep(&mut self, cost: f32, used: u32) {
        if !cost.is_finite() {
            return;
        }
        let n = *self.nkept;
        if n == CHORD_KEEP && cost >= self.kept[n - 1].0 {
            return;
        }
        let mut pos = n.min(CHORD_KEEP - 1);
        if n < CHORD_KEEP {
            *self.nkept += 1;
        }
        let mut placed = [None; MAX_CHORD];
        placed[..self.keys.len()].copy_from_slice(&self.pick[..self.keys.len()]);
        let c = BassCand { lo: self.win, shift: 0, down: false, dropped: 0, used, placed };
        while pos > 0 && self.kept[pos - 1].0 > cost {
            self.kept[pos] = self.kept[pos - 1];
            pos -= 1;
        }
        self.kept[pos] = (cost, c);
    }
}

impl Family for BassFamily {
    type Setup = FrettedGeometry;
    type Cand = BassCand;
    type State = BassState;
    type Action = FrettedAction;
    type Snapshot = FrettedSnap;
    type Habits = BassHabits;
    const MAX_CAND: usize = 8;

    fn habits(profile: &Profile) -> BassHabits {
        habits_of(profile)
    }

    fn prepare(setup: &mut FrettedGeometry, habits: &BassHabits) {
        setup.cache_reach(habits.reach_mm);
    }

    fn candidates(
        g: &FrettedGeometry,
        h: &BassHabits,
        st: &BassState,
        step: &Step,
        snap: &FrettedSnap,
        out: &mut [BassCand],
    ) -> usize {
        if step.count != 1 {
            return chord(g, h, st, step, snap, out);
        }
        // fold up an octave while no string can sound the note at all (section 10); a note above the neck is played an
        // octave down, as a bassist would (section 4.1); a note only blocked by the live chord group is not folded, it is
        // dropped as `Fingering` drops it
        let setup = g.setup();
        let key0 = step.key();
        let mut shift = 0u8;
        loop {
            let Some(key) = key0.checked_add(shift) else { break };
            if setup.strings_for(key) != 0 {
                return single(g, h, st, step, snap, key, shift, false, out);
            }
            if shift >= 24 {
                break;
            }
            shift += 12;
        }
        // (a key a few octaves above the neck, a piano's top: as many octaves down as it takes, never past the bottom)
        let mut shift = 12u8;
        while shift <= 120 {
            let Some(key) = key0.checked_sub(shift) else { return 0 };
            if setup.strings_for(key) != 0 {
                return single(g, h, st, step, snap, key, shift, true, out);
            }
            shift += 12;
        }
        0
    }

    fn node_cost(
        g: &FrettedGeometry,
        h: &BassHabits,
        st: &BassState,
        step: &Step,
        c: &BassCand,
        snap: &FrettedSnap,
    ) -> Cost {
        let committed = from_committed(step);
        let cur = if committed { st.lo } else { c.lo };
        let mut total = 0.0f32;
        for p in c.placed.iter().flatten() {
            let s = usize::from(p.string);
            if let Some(v) = note_cost(&h.w, span_for(g, h, c.lo), c.lo, cur, busy(h, step, snap, s), p.fret) {
                total += v;
            }
        }
        if committed {
            total += movement_cost(&h.w, st.lo, c.lo);
        }
        total + h.fold_cost * f32::from(c.shift / 12)
    }

    fn edge_cost(g: &FrettedGeometry, h: &BassHabits, a: (&Step, &BassCand), b: (&Step, &BassCand)) -> Cost {
        let ((sa, ca), (sb, cb)) = (a, b);
        let (Some(pa), Some(pb)) = (head(ca), head(cb)) else { return 0.0 };
        let beat = sb.beat_len.max(1) as f32;
        let gap = (sb.start - sa.end).max(0) as f32 / beat;
        let ioi = (sb.start - sa.start).max(0) as f32 / beat;
        // the hand: the frets it moves beyond what the gap allows, and a large shift beyond one span more
        let reach = h.reach0 + h.reach_per_beat * gap;
        let dl = f32::from(ca.lo.abs_diff(cb.lo));
        let span = f32::from(g.span);
        let mut c = h.w.movement * (dl - reach).max(0.0);
        if dl > reach + span {
            c += h.w_unplayable * (dl - reach - span);
        }
        let (ps, qs) = (pa.string, pb.string);
        if ps != qs {
            c += h.w_cross * f32::from(ps.abs_diff(qs)) / (h.cross_floor + ioi);
            if gap < h.ring_beats {
                c += h.w_mute;
            }
        } else {
            let df = pa.fret.abs_diff(pb.fret);
            let overlap = sa.end > sb.start;
            let linked = overlap || gap <= h.legato_gap;
            let not_louder = sb.velocity() <= h.legato_loud * sa.velocity();
            if (1..=4).contains(&df) && linked && not_louder {
                c -= h.w_legato;
            }
            if df > 4 && overlap {
                c -= h.w_slide;
            }
        }
        if sa.key() == sb.key() && (pa.string, pa.fret) != (pb.string, pb.fret) {
            c += h.w_repeat;
        }
        c
    }

    fn advance(_g: &FrettedGeometry, st: &mut BassState, step: &Step, c: &BassCand) {
        st.lo = c.lo;
        let owed = st.owed;
        st.owed = false;
        st.prev = match (step.count, step.live, c.placed[0]) {
            (1, _, Some(p)) => {
                let mut prev = Prev::of(&step.notes[0], p);
                prev.lift_pending = owed;
                prev
            }
            _ => Prev::default(),
        };
    }

    fn release_live(
        _g: &FrettedGeometry,
        h: &BassHabits,
        st: &mut BassState,
        n: &ScoreNote,
        c: &BassCand,
        now: SampleTime,
        hum: &Humaniser,
        sink: &mut ActionSink<'_, FrettedAction>,
    ) {
        let Some(p) = head(c) else { return };
        let (el, id) = (p.string, Some(n.id));
        if st.prev.id == n.id {
            st.prev.held = false;
        }
        // a note whose finger a hammer or a pull took over is still sounding under the next finger: nothing is released
        if st.was_taken(n.id) {
            return;
        }
        // (an open string too: the left finger touches it, as it touches a fretted one)
        sink.push(now, el, id, FrettedAction::Lift { rest_pressure: REST_TOUCH, release_ms: h.release_ms });
        free_after(st, el, now);
        // the profile's muting: the string is damped after the release (the exact profile only lifts)
        if !hum.exact() {
            let (lo, hi) = hum.profile().mute_lag_ms;
            let lag = hum.ms_to_samples((lo + hi) / 2.0);
            let by = if el <= 1 { Damper::RightThumb } else { Damper::LeftFinger };
            sink.push(now + lag, el, id, FrettedAction::Mute { by, amount: 1.0, ramp_ms: 4.0 });
        }
    }

    fn strings(c: &BassCand) -> u32 {
        c.used
    }

    fn unplayable(c: &BassCand) -> u32 {
        u32::from(c.dropped) + u32::from(c.shift > 0)
    }

    fn realise(
        g: &FrettedGeometry,
        h: &BassHabits,
        st: &mut BassState,
        step: &Step,
        c: &BassCand,
        next: Option<(&Step, &BassCand)>,
        snap: &FrettedSnap,
        hum: &Humaniser,
        sink: &mut ActionSink<'_, FrettedAction>,
    ) {
        realise_step(g, h, st, step, c, next, snap, hum, sink);
    }
}

/// The written velocity at or under which a note is a ghost under the technique now in force.
fn ghost_below_of(hum: &Humaniser) -> f32 {
    if hum.technique() == Articulation::Muted { MUTED_GHOST_VELOCITY } else { GHOST_VELOCITY }
}

/// Whether the lift of the single note `n` (on `p`) is owed to the next note: the next note links to it (the same string,
/// a hammer, a pull or a slide), so its finger stays down.
fn next_links(
    hum: &Humaniser,
    h: &BassHabits,
    n: &crate::score::ScoreNote,
    p: Placed,
    next: Option<(&Step, &BassCand)>,
) -> bool {
    match next {
        Some((ns, nc)) if ns.count == 1 && !ns.live => match nc.placed[0] {
            Some(np) => technique::link(hum, h, &Prev::of(n, p), &ns.notes[0], np) != Link::None,
            None => false,
        },
        _ => false,
    }
}

/// The string `el` may be landed on again only from the lift at `t`: the next press waits for the lift (no spacing added,
/// so a written touch stays a touch in the exact profile).
fn free_after(st: &mut BassState, el: u8, t: SampleTime) {
    let slot = &mut st.free_at[usize::from(el)];
    *slot = (*slot).max(t);
}

/// The realisation of a committed step (sections 4.4 and 4.8): for each note, its link to the previous note, or its
/// press, pluck (alternating finger or pick stroke), muting and ghost, its lift, and the humaniser's deviations; then the
/// ghost fills of the ornaments. The state keeps the alternation and the spacing; the previous note is updated by `advance`.
#[allow(clippy::too_many_arguments)]
fn realise_step(
    g: &FrettedGeometry,
    h: &BassHabits,
    st: &mut BassState,
    step: &Step,
    c: &BassCand,
    next: Option<(&Step, &BassCand)>,
    snap: &FrettedSnap,
    hum: &Humaniser,
    sink: &mut ActionSink<'_, FrettedAction>,
) {
    let single = step.count == 1;
    let live = step.live;
    let prev = st.prev;
    let exact = hum.exact();
    let beat = SampleTime::from(step.beat_len.max(1));
    let spacing = hum.ms_to_samples(hum.profile().min_spacing_ms);
    // a live note has no lookahead: its own rest and ring are measured in time, not beats
    let rest_reset = if live { hum.ms_to_samples(LIVE_REST_MS) } else { beat };
    let ring = if live { hum.ms_to_samples(LIVE_RING_MS) } else { (h.ring_beats * beat as f32) as SampleTime };

    // the link of this single note to the previous one, on its committed placement. A timeline link needs the previous
    // finger still down (the lift owed to this note); a live link needs only the causal window (section 4.6)
    let mut linked = Link::None;
    if let Some(p) = c.placed[0].filter(|_| single) {
        if live {
            linked = technique::link_live(hum, h, &prev, &step.notes[0], p, hum.ms_to_samples(LIVE_LEGATO_MS));
        } else if prev.lift_pending {
            linked = technique::link(hum, h, &prev, &step.notes[0], p);
        }
        if linked != Link::None && !technique::source_alive(snap, prev.string) {
            linked = Link::None;
        }
    }
    // a hammer, a pull or a slide takes the previous note's finger over: that note's note-off lifts nothing
    if linked != Link::None {
        st.mark_taken(prev.id);
    }
    // the lift the previous note still owes, unless this note hammers, pulls or slides on its string
    if prev.valid && prev.lift_pending && linked == Link::None {
        sink.push(prev.end, prev.string, Some(prev.id), FrettedAction::Lift { rest_pressure: REST_TOUCH, release_ms: 0.0 });
        free_after(st, prev.string, prev.end);
    }
    st.owed = false;
    // a phrase starts on the index finger after a rest
    if single && prev.valid && step.notes[0].start - prev.end >= rest_reset {
        st.finger = 0;
    }

    for i in 0..step.count {
        let Some(p) = c.placed[i] else { continue };
        let n = step.notes[i];
        let id = step.note_ref(i);
        let el = p.string;
        let fretted = p.fret > 0;
        let first = single && i == 0;
        // the timing of the note: the humaniser's, or none for a live note (a delay is latency, section 4.6)
        let mut at = if live {
            n.start
        } else {
            let (ioi_prev, ioi_next) = if first {
                let ip = if prev.valid { hum.samples_to_ms(n.start - prev.start) } else { f32::INFINITY };
                let inx = match next {
                    Some((ns, _)) => hum.samples_to_ms(ns.start - n.start),
                    None => f32::INFINITY,
                };
                (ip, inx)
            } else {
                (f32::INFINITY, f32::INFINITY)
            };
            n.start + hum.timing(&n, ioi_prev, ioi_next)
        };
        if first && !live && c.lo != st.lo {
            at += hum.late_shift(&n);
        }
        let link_i = if i == 0 { linked } else { Link::None };
        match link_i {
            Link::Hammer => sink.push(at, el, id, FrettedAction::Hammer { to_fret: p.fret, force: n.velocity }),
            Link::Pull => sink.push(at, el, id, FrettedAction::Pull { to_fret: p.fret, flick: n.velocity }),
            Link::Slide => {
                let overlap_ms = hum.samples_to_ms((prev.end - n.start).max(0));
                let ms = overlap_ms.clamp(h.slide_ms.0, h.slide_ms.1);
                let kind = FrettedAction::Slide {
                    from: f32::from(prev.fret),
                    to: f32::from(p.fret),
                    ms,
                    curve: Curve::EaseInOut,
                    pressure: 1.0,
                };
                sink.push(at, el, id, kind);
            }
            Link::None => {
                let technique = hum.technique();
                let palm = matches!(technique, Articulation::Muted | Articulation::PalmMute);
                // the palm-muted technique plays its soft notes dead (a written velocity under the muted ghost threshold)
                let ghost_below = if technique == Articulation::Muted { MUTED_GHOST_VELOCITY } else { GHOST_VELOCITY };
                if n.velocity <= ghost_below {
                    // a ghost: the string is touched and struck dead, the hand does not press it
                    if !exact {
                        sink.push(
                            at,
                            el,
                            id,
                            FrettedAction::Mute { by: Damper::LeftFinger, amount: 0.5, ramp_ms: 2.0 },
                        );
                    }
                    sink.push(
                        at,
                        el,
                        id,
                        FrettedAction::Pluck { how: Pluck::Dead, velocity: hum.velocity(&n), position: hum.pluck_position() },
                    );
                } else {
                    // the technique of the note: slap and pop (the technique asks), the tremolo of a long note, the rake of
                    // a crossing, an ornamental slide into the note (timeline only, ornaments on)
                    let slap = if first && technique == Articulation::Slap {
                        technique::slap_or_pop(&n, &prev, el, p.fret, live)
                    } else if first && technique == Articulation::Pop {
                        Some(Pluck::Pop)
                    } else {
                        None
                    };
                    let tremolo =
                        first && !live && hum.technique() == Articulation::Tremolo && SampleTime::from(n.len) >= beat;
                    let ornament_from = if first
                        && !live
                        && !exact
                        && hum.ornaments() != Ornaments::Nenhum
                        && p.fret >= 3
                        && hum.ornament_roll(&n)
                    {
                        let k = if hum.uniform(&n, Stream::Ornament, 1) < 0.5 { 2 } else { 3 };
                        let from = p.fret - k;
                        (from >= c.lo.max(1)).then_some(from)
                    } else {
                        None
                    };
                    let rake = first
                        && !live
                        && prev.valid
                        && prev.string.abs_diff(el) == 1
                        && hum.uniform(&n, Stream::Finger, 1) < f64::from(h.p_rake * hum.amount());
                    let finger = if rake { 1 - st.finger } else { st.finger };
                    let middle = finger == 1;
                    let mut pluck_at = at + if middle { hum.middle_bias() } else { 0 };
                    pluck_at = pluck_at.max(st.last_pluck[usize::from(el)] + spacing).max(st.free_at[usize::from(el)]);
                    st.last_pluck[usize::from(el)] = pluck_at;
                    let press_fret = ornament_from.unwrap_or(p.fret);
                    let press_finger = if slap.is_some() { Finger::Thumb as u8 } else { finger };
                    if fretted {
                        let pressure = hum.pressure(&n);
                        sink.push(
                            pluck_at,
                            el,
                            id,
                            FrettedAction::Press { fret: press_fret, pressure, finger: press_finger },
                        );
                    }
                    let vel = hum.velocity(&n) * if middle { hum.middle_factor() } else { 1.0 };
                    let pos = if palm { PALM_POSITION } else { hum.pluck_position() }
                        + if middle { MIDDLE_POSITION * hum.amount() } else { 0.0 };
                    let how = if let Some(sp) = slap {
                        sp
                    } else if tremolo {
                        Pluck::Tremolo { rate_per_beat: TREMOLO_RATE }
                    } else if technique == Articulation::Pick {
                        let dir = if live {
                            // causal: down after a pause, otherwise the stroke after the last one's
                            let since = hum.samples_to_ms(pluck_at - st.last_stroke);
                            if since < LIVE_PICK_ALT_MS && st.last_dir == Direction::Down {
                                Direction::Up
                            } else {
                                Direction::Down
                            }
                        } else {
                            let ioi_beats = match next {
                                Some((ns, _)) if single => (ns.start - n.start).max(0) as f32 / beat as f32,
                                _ => f32::INFINITY,
                            };
                            technique::pick_dir(n.beat_pos, ioi_beats)
                        };
                        st.last_dir = dir;
                        st.last_stroke = pluck_at;
                        Pluck::Pick { dir, angle: PICK_ANGLE }
                    } else {
                        Pluck::Finger { which: if middle { Finger::Middle } else { Finger::Index } }
                    };
                    if palm && slap.is_none() {
                        // the palm rests on the string at the bridge: the exciter's dashpot (the body reads it at the pluck)
                        sink.push(
                            pluck_at,
                            el,
                            id,
                            FrettedAction::Mute { by: Damper::RightPalm, amount: 1.0, ramp_ms: 0.0 },
                        );
                    }
                    sink.push(pluck_at, el, id, FrettedAction::Pluck { how, velocity: vel, position: pos });
                    if let Some(from) = ornament_from {
                        let slide = FrettedAction::Slide {
                            from: f32::from(from),
                            to: f32::from(p.fret),
                            ms: h.ornament_slide_ms,
                            curve: Curve::EaseIn,
                            pressure: 1.0,
                        };
                        sink.push(pluck_at, el, id, slide);
                    }
                    if first
                        && !live
                        && !exact
                        && fretted
                        && hum.vibrato() == Vibrato::Longas
                        && SampleTime::from(n.len) >= beat + beat / 2
                    {
                        let onset = hum.ms_to_samples(VIBRATO_ONSET_MS);
                        let vib = FrettedAction::Vibrato {
                            kind: VibratoKind::Finger,
                            depth: VIBRATO_DEPTH * hum.amount(),
                            rate_per_beat: VIBRATO_RATE,
                            onset_ms: VIBRATO_ONSET_MS,
                        };
                        sink.push(pluck_at + onset, el, id, vib);
                    }
                    // the slap's thumb is not the alternation's finger
                    if slap.is_none() {
                        st.finger = 1 - finger;
                    }
                }
                // the muting of the strings (after the pluck it belongs to, so the lag counts from it)
                let anchor = if n.velocity <= ghost_below_of(hum) { at } else { st.last_pluck[usize::from(el)] };
                let lag = hum.mute_lag(&n);
                // the previous string is damped only while it can still ring: after a rest the strings are silent
                let rings = single && prev.valid && n.start - prev.end < ring;
                // (a note of the live chord group does not damp the one it sounds with)
                let in_chord = live && step.forbidden != 0;
                if rings && !in_chord && prev.string != el && !exact && !hum.forget_mute(&n) {
                    let by = if prev.string <= 1 { Damper::RightThumb } else { Damper::LeftFinger };
                    sink.push(anchor + lag, prev.string, id, FrettedAction::Mute { by, amount: 1.0, ramp_ms: 4.0 });
                }
                if i == 0 && !exact && !in_chord {
                    let prev_string = if rings { Some(prev.string) } else { None };
                    let m = technique::ringing_to_mute(snap, step, c.used, prev_string, usize::from(g.strings));
                    for s in 0..usize::from(g.strings) {
                        if (m >> s) & 1 == 1 && !hum.forget_mute(&n) {
                            let by = if s == 0 { Damper::RightThumb } else { Damper::LeftFinger };
                            sink.push(anchor + lag, s as u8, id, FrettedAction::Mute { by, amount: 1.0, ramp_ms: 4.0 });
                        }
                    }
                }
            }
        }
        // the lift of this note's finger at its end, unless the next note hammers or slides on the same string
        if !live {
            let mut end = n.start + SampleTime::from(n.len) + (at - n.start);
            // a lift never comes after the next note on its string (a rounding overlap of the score is not a legato)
            let same_string_next =
                next.filter(|_| first).filter(|(_, nc)| nc.placed[0].is_some_and(|q| q.string == el));
            if let Some((ns, _)) = same_string_next {
                end = end.min(ns.start);
            }
            if first && next_links(hum, h, &n, p, next) {
                st.owed = true;
            } else {
                // the finger leaves at the note's end and keeps a light touch (an open string is touched as well: the
                // written note ends)
                sink.push(end, el, id, FrettedAction::Lift { rest_pressure: REST_TOUCH, release_ms: 0.0 });
                free_after(st, el, end);
            }
        }
        // the ghost fills of the ornaments (never in Exato, off by default): a dead pluck in the rest after the note
        if let Some((ns, nc)) = next.filter(|_| first && !exact && hum.ornaments() != Ornaments::Nenhum) {
            let written_end = n.start + SampleTime::from(n.len);
            let gap = ns.start - written_end;
            let next_string = nc.placed[0].map(|q| q.string);
            if gap >= beat / 4 && next_string != Some(el) && hum.ghost_roll(&n) {
                let t = written_end + gap / 2;
                sink.push(t, el, id, FrettedAction::Mute { by: Damper::LeftFinger, amount: 0.5, ramp_ms: 2.0 });
                sink.push(
                    t,
                    el,
                    id,
                    FrettedAction::Pluck { how: Pluck::Dead, velocity: GHOST_FILL_VELOCITY, position: hum.pluck_position() },
                );
            }
        }
    }
}

/// The dump lines of a bass plan (the golden format of section 7.1): the gestures the placement realises.
#[cfg(any(test, feature = "testkit"))]
pub fn dump(actions: &[crate::action::Action<FrettedAction>]) -> Vec<crate::testkit::DumpLine> {
    use crate::testkit::{DumpLine, Kind};
    actions
        .iter()
        .filter_map(|a| {
            let (kind, value) = match a.kind {
                FrettedAction::Pluck { how, velocity, .. } => match how {
                    Pluck::Slap => (Kind::Slap, velocity),
                    Pluck::Pop => (Kind::Pop, velocity),
                    Pluck::Tremolo { rate_per_beat } => (Kind::Tremolo, rate_per_beat),
                    Pluck::Dead => (Kind::Dead, velocity),
                    _ => (Kind::Pluck, velocity),
                },
                FrettedAction::Press { fret, .. } => (Kind::Press, f32::from(fret)),
                FrettedAction::Lift { release_ms, .. } => (Kind::Lift, release_ms),
                FrettedAction::Mute { amount, .. } => (Kind::Mute, amount),
                FrettedAction::Hammer { force, .. } => (Kind::Hammer, force),
                FrettedAction::Pull { flick, .. } => (Kind::Pull, flick),
                FrettedAction::Slide { ms, .. } => (Kind::Slide, ms),
                FrettedAction::Vibrato { depth, .. } => (Kind::Vibrato, depth),
                FrettedAction::HandMove { .. } => return None,
            };
            Some(DumpLine { at: a.at, element: a.element, note: a.note, kind, value })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Performer;
    use crate::core::horizon::{DECISIONS_PER_BLOCK_WARN, MAX_HORIZON};
    use crate::core::profile::Vibrato;
    use crate::core::profile::{Amount, EXATO, Ornaments, ProfileId};
    use crate::core::rng::splitmix64;
    use crate::family::CAND_CAP;
    use crate::fretted::chord::{MAX_CHORD as SOLVER_CHORD, Solver};
    use crate::fretted::cost::FingeringWeights;
    use crate::score::{ScoreNote, Window};
    use crate::testkit::{DumpLine, format, notes_from_beats, parse, run, seeded_phrase};
    use crate::time::{SampleTime, ms_to_samples};
    use crate::vocab::{Articulation, Finger, NoteRef};

    /// The sample rate of the tests (44.1 kHz) and a beat at 120 bpm.
    const SR: f32 = 44_100.0;
    const BEAT: u32 = 22_050;

    /// The four-string bass: E1 A1 D2 G2, 20 frets, a span of four.
    fn bass() -> FrettedGeometry {
        FrettedGeometry::new(&[28, 33, 38, 43], 0, 20, 4)
    }

    fn performer(profile: ProfileId) -> Performer<BassFamily> {
        Performer::new(bass(), *Profile::system(profile), Amount::Forte, Ornaments::Nenhum, SR, 1)
    }

    /// The golden of a phrase: its header (the musical expectation, written before the dump) and the dump lines.
    fn check_golden(name: &str, header: &str, text: &str, notes: &[ScoreNote]) -> Vec<DumpLine> {
        check_golden_with(name, header, text, notes, ProfileId::Exato)
    }

    /// The golden of a phrase played with `profile`.
    fn check_golden_with(
        name: &str,
        header: &str,
        text: &str,
        notes: &[ScoreNote],
        profile: ProfileId,
    ) -> Vec<DumpLine> {
        let mut p = performer(profile);
        let actions = run(&mut p, notes, &FrettedSnap::default(), 512);
        let lines = dump(&actions);
        if std::env::var_os("LM_PERFORMER_WRITE_GOLDEN").is_some() {
            let mut out = String::new();
            for h in header.lines() {
                out.push_str("# ");
                out.push_str(h);
                out.push('\n');
            }
            out.push_str(&format(&lines));
            let path = format!("{}/tests/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
            std::fs::write(path, out).expect("the golden is written");
            return lines;
        }
        assert_eq!(parse(text).expect("the golden parses"), lines, "golden {name} differs from the plan");
        lines
    }

    fn walking_blues() -> Vec<ScoreNote> {
        // a 12-bar blues in A (A7 D7 E7), one walking note a beat: the keys of each bar
        let bars: [[u8; 4]; 12] = [
            [33, 37, 40, 43],
            [33, 38, 40, 42],
            [33, 37, 40, 43],
            [45, 43, 42, 40],
            [38, 42, 45, 48],
            [38, 41, 42, 40],
            [33, 37, 40, 43],
            [40, 38, 37, 33],
            [40, 44, 47, 50],
            [50, 48, 45, 42],
            [33, 37, 40, 43],
            [40, 44, 47, 43],
        ];
        let spec: Vec<(f32, u8, f32)> = bars
            .iter()
            .enumerate()
            .flat_map(|(b, bar)| bar.iter().enumerate().map(move |(i, &k)| ((b * 4 + i) as f32, k, 1.0)))
            .collect();
        notes_from_beats(&spec, BEAT)
    }

    #[test]
    fn golden_1_walking_blues() {
        let header = "Golden 1 (section 7.1): a walking bass over a 12-bar blues in A, one note a beat.\n\
Expectation: the A7 bars stay in the first position, the open A string (33) on the bar starts; the D7 and E7 bars move the hand\n\
once at most, to the fourth or fifth fret, and cross to the D and G strings only where the walk goes up.";
        check_golden(
            "bass_1_walking_blues",
            header,
            include_str!("../../tests/golden/bass_1_walking_blues.txt"),
            &walking_blues(),
        );
    }

    #[test]
    fn golden_2_root_fifth_country() {
        let header = "Golden 2 (section 7.1): a root-fifth country line in A (A1 and E2), eighths.\n\
Expectation: open strings and the lowest position: the A is the open A string and the E the open D string at its second\n\
fret or the open E string; the hand does not move, so the placements show no shift.";
        let keys = [33u8, 40, 33, 40, 38, 40, 33, 40, 33, 40, 38, 40, 33, 40, 33, 40];
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (i as f32 * 0.5, k, 0.5)).collect();
        check_golden(
            "bass_2_root_fifth_country",
            header,
            include_str!("../../tests/golden/bass_2_root_fifth_country.txt"),
            &notes_from_beats(&spec, BEAT),
        );
    }

    #[test]
    fn golden_3_scale_run_two_octaves() {
        let header = "Golden 3 (section 7.1): the E major scale two octaves up and down, eighths (E1 to E3).\n\
Expectation: the run climbs the strings in order, the hand follows the fret up to the ninth at the top, and it comes back\n\
down the same strings. A repeated pitch keeps its place when the hand is already there (51 and 49 on the way down); it\n\
changes string when that saves a hand shift (47 goes from the G string at fret 4 to the D string at fret 9, the hand staying\n\
where it is). That choice is the placement weights at work, not a rule.";
        let up = [28u8, 30, 32, 33, 35, 37, 39, 40, 42, 44, 45, 47, 49, 51, 52];
        let down = [51u8, 49, 47, 45, 44, 42, 40, 39, 37, 35, 33, 32, 30, 28];
        let keys: Vec<u8> = up.iter().chain(down.iter()).copied().collect();
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (i as f32 * 0.5, k, 0.5)).collect();
        check_golden(
            "bass_3_scale_run_two_octaves",
            header,
            include_str!("../../tests/golden/bass_3_scale_run_two_octaves.txt"),
            &notes_from_beats(&spec, BEAT),
        );
    }

    #[test]
    fn golden_8_notes_out_of_range() {
        let header = "Golden 8 (section 7.1): a line with notes outside the range of the bass (below E1, above the 20th fret of the G).\n\
Expectation (section 10 and 4.1): a note below the range folds UP an octave (26 plays as 38, the open D string); a note above\n\
the neck folds DOWN an octave, as a bassist would play it (66 plays as 54 and 64 as 52); the others are placed as in the\n\
phrase around them.";
        let keys = [26u8, 30, 33, 26, 66, 40, 64, 43];
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (i as f32, k, 1.0)).collect();
        let notes = notes_from_beats(&spec, BEAT);
        let lines = check_golden(
            "bass_8_notes_out_of_range",
            header,
            include_str!("../../tests/golden/bass_8_notes_out_of_range.txt"),
            &notes,
        );
        // the notes 26, 66, 64 and 26 are unplayable as written: all four are folded, none is dropped
        let mut p = performer(ProfileId::Exato);
        run(&mut p, &notes, &FrettedSnap::default(), 512);
        let c = p.counters();
        assert_eq!(c.unplayable, 4, "the four folded");
        assert_eq!(c.dropped, 0, "no note is lost: a note above the neck is played an octave down");
        // the folded 26 is the open D string: no press, the note's own identity on it
        assert!(lines.iter().any(|l| l.element == 2 && l.kind == crate::testkit::Kind::Pluck));
    }

    /// Random fretted geometries of four and six strings with a capo, the keys of the range (no fold).
    fn random_geometry(st: &mut u64) -> (FrettedGeometry, u8, u8) {
        let mut next = || {
            *st = splitmix64(*st);
            *st
        };
        let nstr = if next() % 2 == 0 { 4 } else { 6 };
        let base = [28u8, 33, 38, 43, 48, 53];
        let open: Vec<u8> = base[..nstr].to_vec();
        let capo = if next() % 3 == 0 { 2 } else { 0 };
        // a four-fret span: the causal baseline (`Fingering`) is defined for it. A five-fret span on a 34-inch scale is
        // beyond a 190 mm hand at the nut, and the hard limit (section 4.2) narrows it there: tested by the reach tests
        let span = 4;
        let g = FrettedGeometry::new(&open, capo, 20, span);
        let lo = open[0] + capo;
        let hi = open[nstr - 1] + capo + 20;
        (g, lo, hi)
    }

    #[test]
    fn the_live_path_places_each_note_as_fingering_does() {
        // the causal fallback of section 4.6 is `Fingering`'s placement: the same solver call per note, the same hand
        // state and the same chord window (here the live notes are one by one, with the group of their chord window)
        let mut st = 0x517c_c1b7_2722_0a95u64;
        let chord = ms_to_samples(15.0, SR);
        for case in 0..400u64 {
            let (g, lo_key, hi_key) = random_geometry(&mut st);
            let mut p = Performer::<BassFamily>::new(g, EXATO, Amount::Forte, Ornaments::Nenhum, SR, 1);
            let (mut lo_ref, mut group_ref) = (0u8, 0u32);
            let mut t: SampleTime = 0;
            let mut last: Option<SampleTime> = None;
            for _ in 0..200 {
                let r = splitmix64(st.wrapping_add(case));
                st = splitmix64(st ^ r);
                t += [0, 100, 5_000, 30_000][(r % 4) as usize];
                let key = lo_key + ((r >> 8) % u64::from(hi_key - lo_key + 1)) as u8;
                let sounding = u128::from(r >> 20) << 64 | u128::from(r >> 3);
                // the reference: `Fingering::place` is this call with this grouping
                if !last.is_some_and(|l| t - l <= chord) {
                    group_ref = 0;
                }
                last = Some(t);
                let mut out = [None; SOLVER_CHORD];
                let sol = Solver { setup: g.setup(), w: FingeringWeights::default() };
                let grp = sol.place_group(lo_ref, sounding, group_ref, &[key], &mut out);
                group_ref |= grp.used;
                if let Some(h) = grp.hand {
                    lo_ref = h;
                }
                // the performer, live
                let snap = FrettedSnap::from_sounding(sounding);
                let played = p.live_note_on(key, 0.8, t, &snap);
                let acts = drain(&mut p);
                match out[0] {
                    Some(pl) => {
                        assert!(played, "case {case}: key {key} placed by Fingering");
                        // the placement: the string of the note's pluck, hammer or pull, and the fret of its press (or of the
                        // hammer or pull, which lands on the fret)
                        let fret = acts.iter().find_map(|a| match a.kind {
                            FrettedAction::Press { fret, .. }
                            | FrettedAction::Hammer { to_fret: fret, .. }
                            | FrettedAction::Pull { to_fret: fret, .. } => Some(fret),
                            _ => None,
                        });
                        let plucked = acts
                            .iter()
                            .find(|a| {
                                matches!(
                                    a.kind,
                                    FrettedAction::Pluck { .. }
                                        | FrettedAction::Hammer { .. }
                                        | FrettedAction::Pull { .. }
                                )
                            })
                            .map(|a| a.element);
                        assert_eq!(plucked, Some(pl.string), "case {case}: string of key {key}");
                        assert_eq!(fret.unwrap_or(0), pl.fret, "case {case}: fret of key {key}");
                    }
                    None => assert!(!played, "case {case}: key {key} dropped by Fingering"),
                }
                assert_eq!(p.state().lo, lo_ref, "case {case}: the hand after key {key}");
            }
        }
    }

    fn drain(p: &mut Performer<BassFamily>) -> Vec<crate::action::Action<FrettedAction>> {
        let mut v = Vec::new();
        while let Some(a) = p.pop_due(SampleTime::MAX) {
            v.push(a);
        }
        v
    }

    #[test]
    fn a_chord_is_placed_as_place_chord_places_it() {
        let mut st = 0x2545_f491_4f6c_dd1du64;
        for case in 0..300u64 {
            let (g, lo_key, hi_key) = random_geometry(&mut st);
            st = splitmix64(st);
            let m = 2 + (st % 5) as usize;
            let mut keys: Vec<u8> = (0..m)
                .map(|i| {
                    st = splitmix64(st ^ i as u64);
                    lo_key + ((st >> 8) % u64::from(hi_key - lo_key + 1)) as u8
                })
                .collect();
            keys.sort_unstable();
            keys.dedup();
            // a silent note before the chord, 1.875 s earlier (inside the rest window): the chord is then planned from the
            // committed hand, as the solver's reference is; the note sits on the open lowest string and does not move the hand
            let dummy = g.open[0] + g.capo;
            let mut spec: Vec<(f32, u8, f32)> = vec![(-3.75, dummy, 0.25)];
            spec.extend(keys.iter().map(|&k| (0.0, k, 1.0)));
            let notes = notes_from_beats(&spec, BEAT);
            // the reference: the solver's chord, from the rest state, with the same ringing strings
            let snap = FrettedSnap::from_sounding(u128::from(st));
            let sol = Solver { setup: g.setup(), w: FingeringWeights::default() };
            let mut out = [None; SOLVER_CHORD];
            sol.place_group(0, snap.sounding(), 0, &keys, &mut out);
            let mut p = Performer::<BassFamily>::new(g, EXATO, Amount::Forte, Ornaments::Nenhum, SR, 1);
            let acts = run(&mut p, &notes, &snap, 512);
            let got = sounded(&acts, &notes);
            for i in 0..keys.len() {
                let want = out[i].map(|pl| (pl.string, pl.fret));
                assert_eq!(got[i + 1], want, "case {case}: note {i} of chord {keys:?}");
            }
        }
    }

    #[test]
    fn seeded_phrases_are_pitch_correct_and_every_note_is_plucked_once() {
        // property 2 of section 7.2 (for the placements): the fret of the pluck plus the open key is the note's key; no
        // note is lost; the actions come out in time order
        for seed in 0..120u64 {
            let notes = seeded_phrase(seed, 40, 30, 55, BEAT);
            let mut p = performer(ProfileId::Exato);
            let acts = run(&mut p, &notes, &FrettedSnap::default(), 512);
            assert!(acts.windows(2).all(|w| w[0].at <= w[1].at), "seed {seed}: sorted by time");
            let got = sounded(&acts, &notes);
            let g = bass();
            for (i, n) in notes.iter().enumerate() {
                let (s, fret) = got[i].unwrap_or_else(|| panic!("seed {seed}: note {i} not plucked"));
                let sounded = u16::from(g.open[usize::from(s)]) + u16::from(fret);
                assert_eq!(sounded, u16::from(n.key), "seed {seed}: note {i}");
            }
            assert_eq!(p.counters().dropped, 0, "seed {seed}: every note of the range is playable");
        }
    }

    /// The standing block sizes of the block-size invariance (section 7.2, property 6): the host's cuts, from 32 frames
    /// to 4096, with the ones that divide nothing (100, 441).
    const BLOCKS: [SampleTime; 7] = [32, 64, 100, 256, 441, 1024, 4096];

    /// The grid piece of the body's snapshot (`lm-plugin::instrument::GRID`, 32 frames; section 2.3).
    const GRID: SampleTime = 32;

    /// A body snapshot of grid piece `piece`, generated from `seed`: each string rings at a random level or is muted, a
    /// random set of strings is pressed at random frets, and the hand has a random window, speed and stage feedback. It
    /// changes only at the grid, as the body's report does.
    fn grid_snapshot(seed: u64, piece: SampleTime) -> FrettedSnap {
        let mut st = splitmix64(seed ^ splitmix64(piece as u64));
        let mut s = FrettedSnap { reported: true, ..FrettedSnap::default() };
        for e in s.energy_db.iter_mut() {
            st = splitmix64(st);
            *e = match st % 4 {
                0 => -120.0,
                1 => -30.0,
                2 => -20.0,
                _ => -50.0,
            };
        }
        st = splitmix64(st);
        s.held = (st as u32) & ((st >> 32) as u32) & 0xF;
        for f in s.fret.iter_mut() {
            st = splitmix64(st);
            *f = (st % 13) as f32;
        }
        for a in s.ring_age.iter_mut() {
            st = splitmix64(st);
            *a = (st % 5000) as u32;
        }
        st = splitmix64(st);
        s.hand_anchor = (st % 13) as f32;
        s.speed = ((st >> 8) % 7) as f32 * 0.5;
        s.feedback_level = ((st >> 16) % 4) as f32 * 0.25;
        s
    }

    /// Run a performer over `ahead` from `from` the way the engine does: the body reports once per grid piece and the
    /// performer is fed one whole piece at a time with that piece's snapshot (the host cuts its blocks on the grid, section
    /// 2.3); the host's block of `block` samples only sets when the due actions are taken. `behind` is the look-behind of
    /// a seek (empty for a start). Returns every action in time order.
    fn run_grid(
        perf: &mut Performer<BassFamily>,
        behind: &[ScoreNote],
        ahead: &[ScoreNote],
        from: SampleTime,
        generation: u32,
        block: SampleTime,
        seed: u64,
        moving: bool,
    ) -> Vec<crate::action::Action<FrettedAction>> {
        // the pieces fed are the same whatever the block: from the start to two seconds past the last note
        let tail = ahead.iter().map(|n| n.start).max().unwrap_or(from) + SampleTime::from(2 * BEAT);
        let mut out = Vec::new();
        let mut t = from;
        let mut host = from;
        while host <= tail {
            let end = host + block;
            while t < end.min(tail + 1) {
                let stop = ((t / GRID) + 1) * GRID;
                let w = Window { from: t, behind, ahead, midi: &[], generation, lap: 0, truncated: false };
                let piece = if moving { t / GRID } else { 0 };
                perf.feed(&w, stop, &grid_snapshot(seed, piece));
                t = stop;
            }
            while let Some(a) = perf.pop_due(end) {
                out.push(a);
            }
            host = end;
        }
        while let Some(a) = perf.pop_due(SampleTime::MAX) {
            out.push(a);
        }
        out
    }

    #[test]
    fn the_plan_does_not_depend_on_the_block_size() {
        // the decisions depend on the notes and the commit rule only (section 3.2), so the blocks the host cuts change
        // nothing (property 6, for the placements), at every standing block size
        for seed in [3u64, 17, 42, 77] {
            let notes = seeded_phrase(seed, 48, 28, 60, BEAT);
            let reference = run(&mut performer(ProfileId::Exato), &notes, &FrettedSnap::default(), BLOCKS[0]);
            assert!(!reference.is_empty(), "seed {seed}: the phrase is played");
            for block in BLOCKS {
                let got = run(&mut performer(ProfileId::Exato), &notes, &FrettedSnap::default(), block);
                assert_eq!(got, reference, "seed {seed}, block {block}");
            }
        }
    }

    #[test]
    fn the_plan_with_a_moving_body_snapshot_does_not_depend_on_the_block_size() {
        // property 6 with the body's report in the loop: the strings ring, are muted, are held, the hand moves and the
        // snapshot changes at each grid piece. The plan must still be the same at every block size, for every profile
        // (the dice are keyed by the notes), and the snapshot must be read: the plan differs from the one without it
        for profile in [ProfileId::Exato, ProfileId::Estudio, ProfileId::AoVivo] {
            let mut moved = 0;
            for seed in [5u64, 9, 23, 61] {
                let notes = seeded_phrase(seed, 48, 28, 60, BEAT);
                let mut p0 = performer(profile);
                let reference = run_grid(&mut p0, &[], &notes, 0, 0, BLOCKS[0], seed, true);
                assert!(!reference.is_empty(), "{profile:?} seed {seed}: the phrase is played");
                for block in BLOCKS {
                    let mut p = performer(profile);
                    let got = run_grid(&mut p, &[], &notes, 0, 0, block, seed, true);
                    assert_eq!(got, reference, "{profile:?} seed {seed}, block {block}");
                    assert_eq!(p.counters().dropped, p0.counters().dropped, "{profile:?} seed {seed}, block {block}");
                }
                let flat = run(&mut performer(profile), &notes, &FrettedSnap::default(), 512);
                if flat != reference {
                    moved += 1;
                }
            }
            assert!(moved > 0, "{profile:?}: the body's snapshot changes the plan on some phrase");
        }
    }

    #[test]
    fn the_work_stays_inside_the_bounds_on_a_dense_phrase() {
        // sixteenths at 240 bpm, a chord every fourth note: the worst the horizon sees
        let mut spec = Vec::new();
        for i in 0..96u32 {
            let key = 30 + ((i * 7) % 24) as u8;
            spec.push((i as f32 * 0.25, key, 0.25));
            if i % 4 == 3 {
                spec.push((i as f32 * 0.25, key + 7, 0.25));
            }
        }
        let notes = notes_from_beats(&spec, BEAT);
        let mut p = performer(ProfileId::Estudio);
        run(&mut p, &notes, &FrettedSnap::default(), 128);
        let c = p.counters();
        let per_decision = ((MAX_HORIZON - 1) * CAND_CAP * CAND_CAP) as u32;
        assert!(c.max_edges <= per_decision, "{} edges in one decision", c.max_edges);
        assert!(c.max_decisions_per_block <= DECISIONS_PER_BLOCK_WARN);
        assert_eq!(c.over_budget_blocks, 0);
    }

    #[test]
    fn nothing_allocates_on_the_bass_path() {
        // the feed of a whole phrase and the live notes, with the allocation trap armed (section 3.4)
        let notes = seeded_phrase(21, 48, 30, 55, BEAT);
        let mut p = performer(ProfileId::Estudio);
        let snap = FrettedSnap::from_sounding(0b0101);
        let mut from: SampleTime = 0;
        while from <= notes.last().map_or(0, |n| n.start) {
            let w = Window { from, behind: &[], ahead: &notes, midi: &[], generation: 0, lap: 0, truncated: false };
            crate::alloc_guard::no_alloc(|| p.feed(&w, from + 128, &snap));
            from += 128;
        }
        let mut t = 0;
        for k in 0..64u8 {
            t += 3_000;
            crate::alloc_guard::no_alloc(|| p.live_note_on(33 + k % 12, 0.7, t, &snap));
        }
        assert!(p.counters().decisions > 0);
    }

    #[test]
    fn ghost_fills_come_only_with_the_ornaments_choice_and_never_in_exato() {
        // section 4.4 item 6 and section 10: a ghost fill is a dead pluck added in a rest; off by default, never in Exato
        // a rest after each note (a half-beat of air): the fills are for the rests
        let keys = seeded_phrase(17, 40, 30, 55, BEAT);
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, n)| (i as f32 * 1.5, n.key, 0.5)).collect();
        let notes = notes_from_beats(&spec, BEAT);
        let dead = |acts: &[crate::action::Action<FrettedAction>]| {
            acts.iter().filter(|a| matches!(a.kind, FrettedAction::Pluck { how: Pluck::Dead, .. })).count()
        };
        let mut off = Performer::<BassFamily>::new(
            bass(),
            *Profile::system(ProfileId::AoVivo),
            Amount::Forte,
            Ornaments::Nenhum,
            SR,
            4,
        );
        let mut muitos = Performer::<BassFamily>::new(
            bass(),
            *Profile::system(ProfileId::AoVivo),
            Amount::Forte,
            Ornaments::Muitos,
            SR,
            4,
        );
        let mut exato = Performer::<BassFamily>::new(
            bass(),
            *Profile::system(ProfileId::Exato),
            Amount::Forte,
            Ornaments::Muitos,
            SR,
            4,
        );
        let none = dead(&run(&mut off, &notes, &FrettedSnap::default(), 512));
        let some = dead(&run(&mut muitos, &notes, &FrettedSnap::default(), 512));
        let never = dead(&run(&mut exato, &notes, &FrettedSnap::default(), 512));
        assert_eq!(none, 0, "no ghost fills by default");
        assert!(some > 0, "the choice adds ghost fills");
        assert_eq!(never, 0, "the exact profile adds none");
    }

    #[test]
    fn a_pick_strikes_alternately_on_the_eighths_and_the_plucks_are_picks() {
        // section 4.4 item 7: the pick direction by the metric position; the technique is asked by the performer
        let spec: Vec<(f32, u8, f32)> = (0..8).map(|i| (i as f32 * 0.5, 40u8, 0.5)).collect();
        let notes = notes_from_beats(&spec, BEAT);
        let mut p = Performer::<BassFamily>::new(
            bass(),
            *Profile::system(ProfileId::Exato),
            Amount::Forte,
            Ornaments::Nenhum,
            SR,
            1,
        );
        p.set_technique(Articulation::Pick);
        let acts = run(&mut p, &notes, &FrettedSnap::default(), 512);
        let dirs: Vec<Direction> = acts
            .iter()
            .filter_map(|a| match a.kind {
                FrettedAction::Pluck { how: Pluck::Pick { dir, .. }, .. } => Some(dir),
                _ => None,
            })
            .collect();
        assert_eq!(dirs.len(), 8, "every note is a pick stroke");
        assert_eq!(dirs[0], Direction::Down);
        assert_eq!(dirs[1], Direction::Up, "the off-beat strokes up");
        assert_eq!(dirs[2], Direction::Down);
    }

    #[test]
    fn the_hand_never_stretches_beyond_its_physical_reach() {
        // property 8 of section 7.2 (the hard limit of section 4.2): after every live note, a fretted note lies within the
        // window it chose, and the window covers no more frets than the hand reaches from there; and a single note is
        // always playable (the planner always finds a feasible path)
        let mut st = 0x9e37_79b9_7f4a_7c15u64;
        for profile in [ProfileId::Iniciante, ProfileId::Estudio, ProfileId::AoVivo, ProfileId::Exato] {
            for capo in [0u8, 2] {
                let g = FrettedGeometry::new(&[28, 33, 38, 43], capo, 20, 5);
                let reach = habits_of(Profile::system(profile)).reach_mm;
                let mut p =
                    Performer::<BassFamily>::new(g, *Profile::system(profile), Amount::Forte, Ornaments::Nenhum, SR, 2);
                let mut t: SampleTime = 0;
                let (lo_key, hi_key) = (28 + capo, 43 + capo + 20);
                for _ in 0..400 {
                    st = splitmix64(st);
                    t += [4_000, 30_000, 120_000][(st % 3) as usize];
                    let key = lo_key + ((st >> 16) % u64::from(hi_key - lo_key + 1)) as u8;
                    let snap = FrettedSnap::from_sounding(u128::from(st >> 40));
                    assert!(p.live_note_on(key, 0.8, t, &snap), "{profile:?}: key {key} has a feasible placement");
                    let lo = p.state().lo;
                    let fret = drain(&mut p)
                        .iter()
                        .find_map(|a| match a.kind {
                            FrettedAction::Press { fret, .. } => Some(fret),
                            _ => None,
                        })
                        .unwrap_or(0);
                    assert!(
                        fret == 0 || (fret >= lo && fret - lo <= g.physical_span(lo, reach)),
                        "{profile:?} capo {capo}: fret {fret} from window {lo}"
                    );
                }
            }
        }
    }

    #[test]
    fn single_note_phrases_are_always_playable_on_the_physical_limit() {
        // the planner always finds a feasible path: a phrase of single notes in range is never dropped, at any profile, on a
        // five-fret span, with or without a capo
        for profile in [ProfileId::Iniciante, ProfileId::Estudio, ProfileId::AoVivo, ProfileId::Exato] {
            for seed in 0..20u64 {
                let notes = seeded_phrase(seed, 48, 28, 63, BEAT);
                let g = FrettedGeometry::new(&[28, 33, 38, 43], 0, 20, 5);
                let mut p =
                    Performer::<BassFamily>::new(g, *Profile::system(profile), Amount::Forte, Ornaments::Nenhum, SR, 2);
                let acts = run(&mut p, &notes, &FrettedSnap::default(), 512);
                assert_eq!(p.counters().dropped, 0, "{profile:?} seed {seed}");
                assert_eq!(sounded(&acts, &notes).iter().filter(|x| x.is_some()).count(), notes.len());
            }
        }
    }

    /// The golden of a phrase played with a performer built by `make` (the techniques and the choices of the golden).
    fn check_golden_made(
        name: &str,
        header: &str,
        text: &str,
        notes: &[ScoreNote],
        make: impl FnOnce(&mut Performer<BassFamily>),
    ) -> Vec<DumpLine> {
        let mut p = performer(ProfileId::Exato);
        make(&mut p);
        let actions = run(&mut p, notes, &FrettedSnap::default(), 512);
        let lines = dump(&actions);
        if std::env::var_os("LM_PERFORMER_WRITE_GOLDEN").is_some() {
            let mut out = String::new();
            for h in header.lines() {
                out.push_str("# ");
                out.push_str(h);
                out.push('\n');
            }
            out.push_str(&format(&lines));
            let path = format!("{}/tests/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
            std::fs::write(path, out).expect("the golden is written");
            return lines;
        }
        assert_eq!(parse(text).expect("the golden parses"), lines, "golden {name} differs from the plan");
        lines
    }

    fn slap_phrase() -> Vec<ScoreNote> {
        // a slap line: the thumb on the low strings and on the downbeat, the pop on the octaves and the high notes
        let spec: [(f32, u8, f32); 8] = [
            (0.0, 28, 0.5),
            (0.5, 40, 0.5),
            (1.0, 52, 0.5),
            (1.5, 45, 0.5),
            (2.0, 33, 0.5),
            (2.5, 47, 0.5),
            (3.0, 28, 0.5),
            (3.5, 40, 0.5),
        ];
        notes_from_beats(&spec, BEAT)
    }

    #[test]
    fn golden_9_slap_and_pop() {
        let header = "Golden 9 (section 4.4 item 7): a slap line with the technique asked for the slap, the exact profile.\n\
Expectation: the notes on the two lowest strings and the downbeats are a SLAP (the thumb, no alternation); a note an octave\n\
from the previous one, or on the twelfth fret or higher, is a POP; the other notes are plucked with the finger as usual.";
        check_golden_made(
            "bass_9_slap_and_pop",
            header,
            include_str!("../../tests/golden/bass_9_slap_and_pop.txt"),
            &slap_phrase(),
            |p| p.set_technique(Articulation::Slap),
        );
    }

    fn ornament_phrase() -> Vec<ScoreNote> {
        // notes three frets or more up the strings, a beat and a half apart (the rests the ornaments need)
        let keys = [52u8, 47, 55, 50, 57, 45, 52, 59];
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (i as f32 * 1.5, k, 0.5)).collect();
        notes_from_beats(&spec, BEAT)
    }

    #[test]
    fn golden_10_ornamental_slides() {
        let header = "Golden 10 (section 4.4 item 6): ornamental slides into the notes, the ornaments choice on (many), the studio.\n\
Expectation: a slide into a note from two or three frets below it (press low, pluck, slide up to the note in 90 ms), only\n\
where the note is three frets or more up and the press below stays inside the hand; the other notes are plain.";
        check_golden_made(
            "bass_10_ornamental_slides",
            header,
            include_str!("../../tests/golden/bass_10_ornamental_slides.txt"),
            &ornament_phrase(),
            |p| {
                *p = Performer::<BassFamily>::new(
                    bass(),
                    *Profile::system(ProfileId::Estudio),
                    Amount::Forte,
                    Ornaments::Muitos,
                    SR,
                    3,
                );
            },
        );
    }

    fn make_with(profile: ProfileId, ornaments: Ornaments) -> Performer<BassFamily> {
        Performer::new(bass(), *Profile::system(profile), Amount::Forte, ornaments, SR, 5)
    }

    #[test]
    fn ornamental_slides_come_only_with_the_choice_and_never_in_exato() {
        let notes = ornament_phrase();
        let slides = |acts: &[crate::action::Action<FrettedAction>]| {
            acts.iter()
                .filter_map(|a| match a.kind {
                    FrettedAction::Slide { from, to, ms, .. } if (ms - 90.0).abs() < 1e-3 => Some((from, to)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let muitos =
            slides(&run(&mut make_with(ProfileId::Estudio, Ornaments::Muitos), &notes, &FrettedSnap::default(), 512));
        assert!(!muitos.is_empty(), "the choice adds ornamental slides");
        for (from, to) in muitos {
            assert!(
                from < to && (to - from == 2.0 || to - from == 3.0),
                "a slide from two or three frets below: {from} to {to}"
            );
        }
        assert!(
            slides(&run(&mut make_with(ProfileId::Estudio, Ornaments::Nenhum), &notes, &FrettedSnap::default(), 512))
                .is_empty()
        );
        assert!(
            slides(&run(&mut make_with(ProfileId::Exato, Ornaments::Muitos), &notes, &FrettedSnap::default(), 512))
                .is_empty()
        );
    }

    #[test]
    fn slap_and_pop_follow_their_rules() {
        let mut p = make_with(ProfileId::Exato, Ornaments::Nenhum);
        p.set_technique(Articulation::Slap);
        let acts = run(&mut p, &slap_phrase(), &FrettedSnap::default(), 512);
        let how = |id: u64| {
            acts.iter().find_map(|a| match a.kind {
                FrettedAction::Pluck { how, .. } if a.note == Some(NoteRef(id)) => Some(how),
                _ => None,
            })
        };
        assert_eq!(how(1), Some(Pluck::Slap), "the low string on the downbeat: the thumb");
        assert_eq!(how(2), Some(Pluck::Pop), "an octave above the previous note");
        assert_eq!(how(3), Some(Pluck::Pop), "an octave above the previous note, and high");
        assert_eq!(how(5), Some(Pluck::Pop), "the twelfth fret or higher");
    }

    #[test]
    fn tremolo_picks_the_long_notes_and_only_when_asked() {
        let spec: Vec<(f32, u8, f32)> = vec![(0.0, 40, 2.0), (2.0, 40, 0.5)];
        let notes = notes_from_beats(&spec, BEAT);
        let mut p = make_with(ProfileId::Exato, Ornaments::Nenhum);
        p.set_technique(Articulation::Tremolo);
        let acts = run(&mut p, &notes, &FrettedSnap::default(), 512);
        let plucks: Vec<Pluck> = acts
            .iter()
            .filter_map(|a| match a.kind {
                FrettedAction::Pluck { how, .. } => Some(how),
                _ => None,
            })
            .collect();
        assert_eq!(plucks[0], Pluck::Tremolo { rate_per_beat: 4.0 }, "the long note is tremolo-picked");
        assert!(matches!(plucks[1], Pluck::Finger { .. }), "the short note is plucked");
    }

    #[test]
    fn vibrato_comes_on_the_long_notes_with_the_choice() {
        let spec: Vec<(f32, u8, f32)> = vec![(0.0, 40, 2.0), (2.5, 40, 0.5)];
        let notes = notes_from_beats(&spec, BEAT);
        let vibratos = |profile: ProfileId, choice: Vibrato| {
            let mut p = make_with(profile, Ornaments::Nenhum);
            p.set_vibrato(choice);
            run(&mut p, &notes, &FrettedSnap::default(), 512)
                .iter()
                .filter(|a| matches!(a.kind, FrettedAction::Vibrato { .. }))
                .count()
        };
        assert_eq!(vibratos(ProfileId::Estudio, Vibrato::Longas), 1, "the long note only");
        assert_eq!(vibratos(ProfileId::Estudio, Vibrato::Nenhum), 0, "off by default");
        assert_eq!(vibratos(ProfileId::Exato, Vibrato::Longas), 0, "the exact profile adds none");
    }

    #[test]
    fn rakes_keep_the_finger_on_an_adjacent_crossing_with_ao_vivo_only() {
        // a crossing of one adjacent string with the same finger (a rake): counted on the plucks of a seeded phrase
        let notes = seeded_phrase(31, 96, 30, 55, BEAT);
        let rakes = |profile: ProfileId| {
            let acts = plan(&notes, profile, 4);
            let mut prev: Option<(u8, Finger)> = None;
            let mut n = 0;
            for a in &acts {
                if let FrettedAction::Pluck { how: Pluck::Finger { which }, .. } = a.kind {
                    if let Some((s, f)) = prev.filter(|(s, f)| s.abs_diff(a.element) == 1 && *f == which) {
                        let _ = (s, f);
                        n += 1;
                    }
                    prev = Some((a.element, which));
                }
            }
            n
        };
        assert!(rakes(ProfileId::AoVivo) > 0, "the live profile rakes some crossings");
        assert_eq!(rakes(ProfileId::Exato), 0, "the exact profile does not");
    }

    #[test]
    fn a_host_asks_is_due_before_it_reads_the_snapshot_and_it_says_so_exactly_when_feed_would_decide() {
        // over seeded phrases fed on a 32-sample grid, with a seek in the middle of each: is_due is true exactly for the
        // grid steps at which feed decides, replays or jumps
        let snap = FrettedSnapshot::default();
        for seed in 0..12u64 {
            let notes = seeded_phrase(seed, 40, 33, 52, BEAT);
            let mut p = performer(ProfileId::Estudio);
            let mut from: SampleTime = 0;
            let last = notes.last().map_or(0, |n| n.start) + 4096;
            let mut generation = 0;
            while from < last {
                if from == notes[notes.len() / 2].start - 100 && generation == 0 {
                    generation = 1; // a seek: the same notes, a new generation, with the notes behind it
                }
                let behind: Vec<ScoreNote> = notes.iter().filter(|n| n.start < from).copied().collect();
                let ahead: Vec<ScoreNote> = notes.iter().filter(|n| n.start >= from).copied().collect();
                let w = Window { from, behind: &behind, ahead: &ahead, midi: &[], generation, lap: 0, truncated: false };
                let before = *p.counters();
                let due = p.is_due(&w, from + 32);
                p.feed(&w, from + 32, &snap);
                let after = *p.counters();
                let did = after.decisions != before.decisions || after.warm != before.warm || after.jumps != before.jumps;
                assert_eq!(due, did, "seed {seed} at {from}: is_due {due}, feed did {did}");
                from += 32;
            }
        }
    }

    #[test]
    fn a_live_note_follows_the_technique_it_is_asked_for() {
        let snap = FrettedSnapshot::default();
        let live = |t: Articulation, keys: &[u8], gap_ms: f32| {
            let mut p = performer(ProfileId::Exato);
            p.set_technique(t);
            let mut now = 0;
            let mut out = Vec::new();
            for &k in keys {
                assert!(p.live_note_on(k, 0.8, now, &snap));
                out.extend(drain(&mut p));
                now += (gap_ms * SR / 1000.0) as SampleTime;
            }
            out
        };
        let plucks = |v: &[crate::action::Action<FrettedAction>]| -> Vec<(Pluck, f32)> {
            v.iter()
                .filter_map(|a| match a.kind {
                    FrettedAction::Pluck { how, position, .. } => Some((how, position)),
                    _ => None,
                })
                .collect()
        };
        // pick: down after a pause, then alternating while the strokes are close, down again after a pause
        let v = live(Articulation::Pick, &[28, 33, 38, 43], 100.0);
        let dirs: Vec<Direction> = plucks(&v)
            .iter()
            .filter_map(|(h, _)| if let Pluck::Pick { dir, .. } = h { Some(*dir) } else { None })
            .collect();
        assert_eq!(dirs, [Direction::Down, Direction::Up, Direction::Down, Direction::Up], "alternate strokes");
        let v = live(Articulation::Pick, &[28, 33, 38], 800.0);
        assert!(
            plucks(&v).iter().all(|(h, _)| matches!(h, Pluck::Pick { dir: Direction::Down, .. })),
            "a pause strikes down"
        );
        // slap on the low strings, pop on a high fret or an octave; a pop technique pops everything
        let v = live(Articulation::Slap, &[28, 40, 28], 500.0);
        assert_eq!(plucks(&v).iter().map(|p| p.0).collect::<Vec<_>>(), [Pluck::Slap, Pluck::Pop, Pluck::Pop]);
        let v = live(Articulation::Pop, &[40, 45], 500.0);
        assert!(plucks(&v).iter().all(|(h, _)| *h == Pluck::Pop));
        // the muted technique rests the palm on the string and plucks nearer the bridge; its soft notes are dead
        let mut p = performer(ProfileId::Exato);
        p.set_technique(Articulation::Muted);
        assert!(p.live_note_on(40, 0.8, 0, &snap));
        let a = drain(&mut p);
        assert!(a.iter().any(|x| matches!(x.kind, FrettedAction::Mute { by: Damper::RightPalm, .. })), "the palm rests");
        assert!(plucks(&a).iter().all(|(h, pos)| matches!(h, Pluck::Finger { .. }) && (*pos - 0.175).abs() < 1e-6));
        assert!(p.live_note_on(41, 0.3, SR as SampleTime, &snap));
        assert!(plucks(&drain(&mut p)).iter().any(|(h, _)| *h == Pluck::Dead), "under the muted threshold: a dead note");
    }

    #[test]
    fn the_written_keyswitches_and_cc_lane_choose_the_technique_of_each_note() {
        use crate::score::ScoreMidi;
        use crate::vocab::ArticulationLane;
        static KS: [(u8, Articulation); 2] = [(0, Articulation::Fingerstyle), (1, Articulation::Pick)];
        static RANGES: [(u8, u8, Articulation); 2] = [(0, 63, Articulation::Fingerstyle), (64, 127, Articulation::Slap)];
        let lane = ArticulationLane {
            cc: 32,
            keyswitch_base: 22,
            keyswitches: &KS,
            ranges: &RANGES,
            default: Articulation::Fingerstyle,
        };
        // four notes a beat apart; a pick keyswitch just before the second and a slap CC just before the fourth
        let keys = [28u8, 28, 28, 28];
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (i as f32 * 2.0, k, 1.0)).collect();
        let notes = notes_from_beats(&spec, BEAT);
        let midi = [
            ScoreMidi { at: notes[1].start - 100, bytes: [0x90, 23, 100] },
            ScoreMidi { at: notes[3].start - 100, bytes: [0xB0, 32, 100] },
        ];
        let mut p = performer(ProfileId::Exato);
        p.set_lane(Some(lane));
        let snap = FrettedSnapshot::default();
        let mut from = 0;
        loop {
            let w = Window { from, behind: &[], ahead: &notes, midi: &midi, generation: 0, lap: 0, truncated: false };
            p.feed(&w, from + 4096, &snap);
            if from > notes[3].start {
                break;
            }
            from += 4096;
        }
        let hows: Vec<Pluck> = drain(&mut p)
            .iter()
            .filter_map(|a| if let FrettedAction::Pluck { how, .. } = a.kind { Some(how) } else { None })
            .collect();
        assert!(matches!(hows[0], Pluck::Finger { .. }), "the default");
        assert!(matches!(hows[1], Pluck::Pick { .. }) && matches!(hows[2], Pluck::Pick { .. }), "the keyswitch stays");
        assert!(matches!(hows[3], Pluck::Slap | Pluck::Pop), "the CC lane");
    }

    #[test]
    fn the_live_subset_is_legato_mute_and_alternation_only() {
        let snap = FrettedSnap::default();
        let secs = |s: f32| (s * 44_100.0) as SampleTime;
        // legato: a live note on the same string, two frets up, 0.1 s after the last: a hammer; after 2 s: a pluck
        let mut p = performer(ProfileId::Exato);
        assert!(p.live_note_on(33, 0.8, secs(0.0), &snap));
        assert!(p.live_note_on(35, 0.8, secs(0.1), &snap));
        let a: Vec<_> = drain(&mut p);
        assert!(a.iter().any(|x| matches!(x.kind, FrettedAction::Hammer { to_fret: 2, .. })), "a live hammer");
        assert!(p.live_note_on(35, 0.8, secs(2.5), &snap));
        let b: Vec<_> = drain(&mut p);
        assert!(
            b.iter().any(|x| matches!(x.kind, FrettedAction::Pluck { .. }))
                && !b.iter().any(|x| matches!(x.kind, FrettedAction::Hammer { .. })),
            "no legato after a rest"
        );
        // no timing: the live actions are at the note's own time
        let mut q = performer(ProfileId::Iniciante);
        assert!(q.live_note_on(40, 0.8, secs(1.0), &snap));
        for x in drain(&mut q) {
            assert_eq!(x.at, secs(1.0), "a live note is not humanised in time");
        }
        // the subset: no ornaments, tremolos or vibratos on the live path (a slap is an explicit technique: it is honoured
        // live, see `a_live_note_follows_the_technique_it_is_asked_for`)
        let mut r = Performer::<BassFamily>::new(
            bass(),
            *Profile::system(ProfileId::Estudio),
            Amount::Forte,
            Ornaments::Muitos,
            SR,
            1,
        );
        r.set_technique(Articulation::Tremolo);
        r.set_vibrato(Vibrato::Longas);
        let mut t = 0;
        for k in 0..30u8 {
            t += secs(1.5);
            assert!(r.live_note_on(52 + k % 5, 0.8, t, &snap));
        }
        for x in drain(&mut r) {
            assert!(
                !matches!(x.kind, FrettedAction::Slide { ms, .. } if (ms - 90.0).abs() < 1e-3),
                "no live ornaments"
            );
            assert!(!matches!(x.kind, FrettedAction::Vibrato { .. }), "no live vibrato");
            assert!(
                !matches!(x.kind, FrettedAction::Pluck { how: Pluck::Tremolo { .. }, .. }),
                "no live tremolo"
            );
        }
        // alternation: live plucks alternate the index and the middle finger
        let mut s = performer(ProfileId::Exato);
        let mut t2 = 0;
        let mut fingers = Vec::new();
        for k in 0..6u8 {
            t2 += secs(0.3);
            s.live_note_on(40 + k, 0.8, t2, &snap);
            for x in drain(&mut s) {
                if let FrettedAction::Pluck { how: Pluck::Finger { which }, .. } = x.kind {
                    fingers.push(which);
                }
            }
        }
        assert!(fingers.windows(2).all(|w| w[0] != w[1]), "the fingers alternate: {fingers:?}");
        // mutes: a string change within half a second mutes the previous string; after 1.5 s it does not
        let mut m = performer(ProfileId::Estudio);
        assert!(m.live_note_on(40, 0.8, secs(0.0), &snap));
        drain(&mut m);
        assert!(m.live_note_on(55, 0.8, secs(0.3), &snap));
        assert!(
            drain(&mut m).iter().any(|x| matches!(x.kind, FrettedAction::Mute { .. })),
            "a live mute of the ringing string"
        );
        let mut n2 = performer(ProfileId::Estudio);
        assert!(n2.live_note_on(40, 0.8, secs(0.0), &snap));
        drain(&mut n2);
        assert!(n2.live_note_on(55, 0.8, secs(1.5), &snap));
        assert!(!drain(&mut n2).iter().any(|x| matches!(x.kind, FrettedAction::Mute { .. })), "no mute after a rest");
    }

    #[test]
    fn the_pressure_is_humanised_on_the_dice_and_exact_in_exato() {
        let notes = seeded_phrase(41, 80, 30, 45, BEAT);
        let pressures = |profile: ProfileId| {
            let acts = plan(&notes, profile, 6);
            acts.iter()
                .filter_map(|a| match a.kind {
                    FrettedAction::Press { pressure, .. } => Some(pressure),
                    _ => None,
                })
                .collect::<Vec<f32>>()
        };
        let weak = pressures(ProfileId::Iniciante);
        assert!(weak.iter().all(|&p| (0.5..=1.0).contains(&p)));
        assert!(weak.iter().any(|&p| p < 0.95), "some presses are weaker");
        assert!(pressures(ProfileId::Exato).iter().all(|&p| p == 1.0), "the exact profile presses fully");
    }

    #[test]
    fn a_live_note_off_lifts_the_finger_at_the_note_off() {
        let snap = FrettedSnap::default();
        let secs = |s: f32| (s * 44_100.0) as SampleTime;
        let mut p = performer(ProfileId::Exato);
        assert!(p.live_note_on(40, 0.8, secs(0.0), &snap));
        let on = drain(&mut p);
        assert!(on.iter().any(|a| matches!(a.kind, FrettedAction::Press { .. })), "the press at the note-on");
        assert!(!on.iter().any(|a| matches!(a.kind, FrettedAction::Lift { .. })), "no lift at the note-on");
        assert!(p.live_note_off(40, secs(0.7)), "the note-off is for a held note");
        let off = drain(&mut p);
        // the exact profile lifts and nothing else
        assert_eq!(off.len(), 1, "{off:?}");
        assert_eq!(off[0].at, secs(0.7), "the lift is at the note-off");
        assert!(matches!(off[0].kind, FrettedAction::Lift { release_ms, .. } if release_ms == 0.0));
        assert!(off[0].note.is_some(), "the lift belongs to the live note");
        assert!(!p.live_note_off(40, secs(0.8)), "a second note-off has no note to release");
        assert!(!p.live_note_off(41, secs(0.8)), "an unknown key releases nothing");
    }

    #[test]
    fn a_profile_mutes_the_string_after_the_release() {
        let snap = FrettedSnap::default();
        let secs = |s: f32| (s * 44_100.0) as SampleTime;
        let mut p = performer(ProfileId::Estudio);
        assert!(p.live_note_on(40, 0.8, secs(0.0), &snap));
        drain(&mut p);
        assert!(p.live_note_off(40, secs(0.5)));
        let off = drain(&mut p);
        let lift = off.iter().find(|a| matches!(a.kind, FrettedAction::Lift { .. })).expect("a lift");
        assert_eq!(lift.at, secs(0.5));
        assert!(
            matches!(lift.kind, FrettedAction::Lift { release_ms, .. } if (release_ms - 12.0).abs() < 1e-6),
            "the studio's release"
        );
        let mute = off.iter().find(|a| matches!(a.kind, FrettedAction::Mute { .. })).expect("the release mutes");
        assert!(mute.at >= secs(0.5), "the mute comes after the lift");
    }

    #[test]
    fn a_released_finger_cannot_hammer_on_but_a_held_one_can() {
        let snap = FrettedSnap::default();
        let secs = |s: f32| (s * 44_100.0) as SampleTime;
        // A on a string, a half-second later B two frets up on the same string: legato while A is held, a pluck once A is up
        let mut held = performer(ProfileId::Exato);
        assert!(held.live_note_on(35, 0.8, secs(0.0), &snap));
        let a = drain(&mut held)
            .iter()
            .find_map(|x| match x.kind {
                FrettedAction::Press { .. } | FrettedAction::Pluck { .. } => Some(x.element),
                _ => None,
            })
            .expect("A");
        assert!(held.live_note_on(37, 0.8, secs(0.2), &snap));
        let b = drain(&mut held);
        if b.iter().any(|x| x.element == a) {
            assert!(
                b.iter().any(|x| matches!(x.kind, FrettedAction::Hammer { .. })),
                "a held finger hammers on: {b:?}"
            );
        }
        let mut up = performer(ProfileId::Exato);
        assert!(up.live_note_on(35, 0.8, secs(0.0), &snap));
        drain(&mut up);
        assert!(up.live_note_off(35, secs(0.1)));
        drain(&mut up);
        assert!(up.live_note_on(37, 0.8, secs(0.2), &snap));
        let c = drain(&mut up);
        assert!(
            !c.iter().any(|x| matches!(x.kind, FrettedAction::Hammer { .. } | FrettedAction::Pull { .. })),
            "no legato from a released note: {c:?}"
        );
    }

    #[test]
    fn a_hammer_takes_the_finger_over_and_the_first_note_off_lifts_nothing() {
        let snap = FrettedSnap::default();
        let secs = |s: f32| (s * 44_100.0) as SampleTime;
        let mut p = performer(ProfileId::Exato);
        assert!(p.live_note_on(35, 0.8, secs(0.0), &snap));
        let first = drain(&mut p);
        let string = first
            .iter()
            .find_map(|x| match x.kind {
                FrettedAction::Press { .. } | FrettedAction::Pluck { .. } => Some(x.element),
                _ => None,
            })
            .expect("A");
        assert!(p.live_note_on(37, 0.8, secs(0.2), &snap));
        let hammer = drain(&mut p);
        assert!(
            hammer.iter().any(|x| matches!(x.kind, FrettedAction::Hammer { .. }) && x.element == string),
            "B hammers on A's string: {hammer:?}"
        );
        // A is released: the finger it had is B's now, so no lift on the string at A's note-off
        assert!(p.live_note_off(35, secs(0.3)));
        let released = drain(&mut p);
        assert!(
            !released.iter().any(|x| matches!(x.kind, FrettedAction::Lift { .. }) && x.element == string),
            "A's finger is B's: {released:?}"
        );
        // B is released: now the finger leaves
        assert!(p.live_note_off(37, secs(0.5)));
        let last = drain(&mut p);
        assert!(
            last.iter()
                .any(|x| matches!(x.kind, FrettedAction::Lift { .. }) && x.element == string && x.at == secs(0.5)),
            "B's lift at B's note-off: {last:?}"
        );
    }

    #[test]
    fn a_profile_change_is_taken_by_the_next_decisions() {
        let notes = seeded_phrase(5, 20, 30, 50, BEAT);
        let mut p = performer(ProfileId::Exato);
        p.set_profile(*Profile::system(ProfileId::Iniciante));
        let acts = run(&mut p, &notes, &FrettedSnap::default(), 512);
        assert_eq!(sounded(&acts, &notes).iter().filter(|x| x.is_some()).count(), notes.len());
    }

    /// Notes with their own velocities (the ghosts and the accents of the golden phrases).
    fn notes_v(spec: &[(f32, u8, f32, f32)]) -> Vec<ScoreNote> {
        let plain: Vec<(f32, u8, f32)> = spec.iter().map(|&(t, k, l, _)| (t, k, l)).collect();
        let mut v = notes_from_beats(&plain, BEAT);
        for (n, &(_, _, _, vel)) in v.iter_mut().zip(spec) {
            n.velocity = vel;
        }
        v
    }

    fn funk() -> Vec<ScoreNote> {
        // two beats a bar of sixteenths: the root on the downbeats, ghosts on the offbeats, the octave and the fifth
        let mut spec = Vec::new();
        for b in 0..8 {
            let t = b as f32 * 2.0;
            spec.push((t, 40, 0.25, 0.9));
            spec.push((t + 0.25, 40, 0.25, 0.08));
            spec.push((t + 0.5, 40, 0.25, 0.5));
            spec.push((t + 0.75, 43, 0.25, 0.08));
            spec.push((t + 1.0, 45, 0.25, 0.85));
            spec.push((t + 1.25, 45, 0.25, 0.08));
            spec.push((t + 1.5, 47, 0.25, 0.5));
            spec.push((t + 1.75, 43, 0.25, 0.08));
        }
        notes_v(&spec)
    }

    #[test]
    fn golden_4_funk_ghosts_and_sixteenths() {
        let header = "Golden 4 (section 7.1): a funk line, sixteenths, ghosts on the offbeats (velocity 0.08), two beats a bar.\n\
Expectation: the ghosts are dead plucks (no press, a light mute of the left finger); the accents are plucked; the fingers\n\
alternate index and middle on the plucked notes and restart on the index after the rest of a beat; the strings do not change\n\
much (the root and the fifth on the G and D strings near the first position).";
        check_golden("bass_4_funk_ghosts", header, include_str!("../../tests/golden/bass_4_funk_ghosts.txt"), &funk());
    }

    fn legato_phrase() -> Vec<ScoreNote> {
        // written overlaps: a hammer up (33 to 35), a pull down (40 to 38), a slide up the string (33 to 45), a hammer on
        // the G string from the open string (43 to 45), and a repeated note with a plain gap
        notes_v(&[
            (0.0, 33, 1.25, 0.8),
            (1.0, 35, 1.0, 0.8),
            (2.0, 40, 1.25, 0.8),
            (3.0, 38, 1.0, 0.8),
            (4.0, 33, 1.25, 0.8),
            (5.0, 45, 1.0, 0.8),
            (6.0, 43, 1.25, 0.8),
            (7.0, 45, 1.0, 0.8),
            (8.0, 45, 1.0, 0.8),
        ])
    }

    #[test]
    fn golden_5_legato_hammers_pulls_and_slides() {
        let header = "Golden 5 (section 7.1): a legato phrase with written overlaps: hammer-ons up, pull-offs down, a hammer from the\n\
open G, and a repeated note with a plain gap.\n\
Expectation: each overlap on one string within four frets is a HAMMER (up) or a PULL (down, to an open string here); no PRESS\n\
for a hammered note; the repeated 45 is plucked again. No slide appears: the cheapest placement of 45 after the open A is the\n\
G string at the second fret (a cross-string note, no legato), so a slide needs a phrase where the same string is cheapest\n\
(covered by the unit tests of the technique layer). Written overlaps are the only legato of the exact profile.";
        check_golden(
            "bass_5_legato_phrase",
            header,
            include_str!("../../tests/golden/bass_5_legato_phrase.txt"),
            &legato_phrase(),
        );
    }

    fn double_stops() -> Vec<ScoreNote> {
        // double stops (fifths and octaves) and a triad, simultaneous keys in the window
        let spec: [(f32, u8, f32); 9] = [
            (0.0, 33, 1.0),
            (0.0, 40, 1.0),
            (1.0, 33, 1.0),
            (1.0, 45, 1.0),
            (2.0, 38, 1.0),
            (2.0, 45, 1.0),
            (3.0, 40, 1.0),
            (3.0, 47, 1.0),
            (3.0, 52, 1.0),
        ];
        notes_from_beats(&spec, BEAT)
    }

    #[test]
    fn golden_6_double_stops_and_a_triad() {
        let header = "Golden 6 (section 7.1): double stops (fifths, an octave) and a triad, one chord a beat.\n\
Expectation: each chord takes one string per key in one hand window (the cheapest assignment of section 4.5); the open\n\
strings take the lower keys where they can; no string is used twice in a chord; the triad fits in one window.";
        check_golden(
            "bass_6_double_stops",
            header,
            include_str!("../../tests/golden/bass_6_double_stops.txt"),
            &double_stops(),
        );
    }

    fn octave_disco() -> Vec<ScoreNote> {
        // an octave jump every eighth on the E string and the G string, and a fifth
        let spec: [(f32, u8, f32); 8] = [
            (0.0, 40, 0.5),
            (0.5, 52, 0.5),
            (1.0, 40, 0.5),
            (1.5, 52, 0.5),
            (2.0, 45, 0.5),
            (2.5, 57, 0.5),
            (3.0, 45, 0.5),
            (3.5, 57, 0.5),
        ];
        notes_from_beats(&spec, BEAT)
    }

    #[test]
    fn golden_7_octave_jumps_with_string_crossings() {
        let header = "Golden 7 (section 7.1): an octave-jump disco line, eighths, the A string and the G string crossed in time,\n\
played with the studio profile (Estudio: clean muting, the exact profile has none).\n\
Expectation: the octaves are taken on the A string at the seventh and twelfth frets and the G string at the ninth and\n\
fourteenth (the cheapest placements for a hand near the seventh fret); each string change MUTES the previous string a few\n\
milliseconds after the new pluck, and the lifts come at the note ends.";
        check_golden_with(
            "bass_7_octave_disco",
            header,
            include_str!("../../tests/golden/bass_7_octave_disco.txt"),
            &octave_disco(),
            ProfileId::Estudio,
        );
    }

    /// The actions of the notes with the given ids, in the plan's order.
    fn of_notes(
        acts: &[crate::action::Action<FrettedAction>],
        ids: impl Fn(u64) -> bool,
    ) -> Vec<crate::action::Action<FrettedAction>> {
        acts.iter().filter(|a| a.note.is_some_and(|n| ids(n.0))).copied().collect()
    }

    #[test]
    fn after_a_rest_the_plan_is_the_continuous_plan_and_after_a_seek_too() {
        // section 7.2 property 10 with the rule of section 3.3: a rest of the look-behind or more makes the first move free and
        // the strings silent, so the plan after the rest does not depend on the state before it, nor on a seek into it
        const SHIFT: u64 = 1000;
        let a = seeded_phrase(1, 24, 30, 55, BEAT);
        let a_end = a.iter().map(|n| n.start + SampleTime::from(n.len)).max().unwrap_or(0);
        let rest = 6 * SampleTime::from(BEAT); // three seconds at 120 bpm
        let b_start = a_end + rest;
        let mut b = seeded_phrase(2, 24, 30, 55, BEAT);
        for n in b.iter_mut() {
            n.start += b_start;
            n.id = NoteRef(n.id.0 + SHIFT);
        }
        let all: Vec<ScoreNote> = a.iter().chain(b.iter()).copied().collect();
        let profile = *Profile::system(ProfileId::Estudio);
        let mut cont = Performer::<BassFamily>::new(bass(), profile, Amount::Forte, Ornaments::Nenhum, SR, 9);
        let continuous = run(&mut cont, &all, &FrettedSnap::default(), 512);
        // the seek: a new generation at the start of B, with no look-behind notes (nothing of A started within two seconds)
        let mut seek = Performer::<BassFamily>::new(bass(), profile, Amount::Forte, Ornaments::Nenhum, SR, 9);
        let mut from = b_start;
        let end = b.iter().map(|n| n.start).max().unwrap_or(0);
        while from <= end {
            let w = Window { from, behind: &[], ahead: &b, midi: &[], generation: 1, lap: 0, truncated: false };
            seek.feed(&w, from + 512, &FrettedSnap::default());
            from += 512;
        }
        let mut sought = Vec::new();
        while let Some(x) = seek.pop_due(SampleTime::MAX) {
            sought.push(x);
        }
        let after = |n: u64| n > SHIFT;
        let want = of_notes(&continuous, after);
        let got = of_notes(&sought, after);
        assert!(!want.is_empty(), "the second phrase is played");
        assert_eq!(got, want, "the plan of B from its rest is the same after a seek");
    }

    #[test]
    fn the_seek_rule_is_taken_only_after_a_real_rest() {
        // with a rest shorter than the look-behind the first move pays its cost: the notes still come out in time order
        let a = seeded_phrase(3, 12, 30, 55, BEAT);
        let acts = run(&mut performer(ProfileId::Estudio), &a, &FrettedSnap::default(), 512);
        assert!(acts.windows(2).all(|w| w[0].at <= w[1].at));
    }

    /// A seeded phrase of `n` notes with a silence of `rest` samples before note `at` (the later notes move by it).
    fn phrase_with_rest_before(seed: u64, n: usize, at: usize, rest: SampleTime) -> Vec<ScoreNote> {
        let mut notes = seeded_phrase(seed, n, 30, 55, BEAT);
        for note in notes.iter_mut().skip(at) {
            note.start += rest;
        }
        notes
    }

    /// The index where the look-behind of a seek to note `at` starts: the last reset point before it (a gap of at least
    /// the rest of the performer, or the start of the phrase), and at most `MAX_BEHIND` notes back.
    fn behind_since_reset(notes: &[ScoreNote], at: usize) -> usize {
        let rest = crate::core::horizon::REST_MS;
        let rest = ms_to_samples(rest, SR);
        let mut start = at;
        while start > 0 && at - start < crate::core::horizon::MAX_BEHIND {
            let prev = &notes[start - 1];
            let end = prev.start + SampleTime::from(prev.len);
            if notes[start].start - end >= rest {
                break;
            }
            start -= 1;
        }
        start
    }

    /// The plan of a seek to note `at` of `notes` (generation 1): the look-behind is the notes before it (at most
    /// `MAX_BEHIND` of them, the engine's window), the window is the notes from it on, fed at `block`.
    fn seek_plan(
        notes: &[ScoreNote],
        at: usize,
        profile: ProfileId,
        block: SampleTime,
        seed: u64,
        moving: bool,
    ) -> Vec<crate::action::Action<FrettedAction>> {
        let behind = &notes[behind_since_reset(notes, at)..at];
        let mut p =
            Performer::<BassFamily>::new(bass(), *Profile::system(profile), Amount::Forte, Ornaments::Nenhum, SR, 1);
        run_grid(&mut p, behind, &notes[at..], notes[at].start, 1, block, seed, moving)
    }

    fn continuous_plan(
        notes: &[ScoreNote],
        profile: ProfileId,
        block: SampleTime,
        seed: u64,
        moving: bool,
    ) -> Vec<crate::action::Action<FrettedAction>> {
        run_grid(&mut performer(profile), &[], notes, 0, 0, block, seed, moving)
    }

    #[test]
    fn a_seek_after_a_rest_gives_the_continuous_plan_at_every_block_size() {
        // property 10 with a rest of the look-behind right before the seek. With the body's report steady (the same at every
        // grid piece, so the state carried through the notes is the same as the seek replays it), the plan from the seek is
        // the continuous plan of the same notes, at every block size, with the humaniser on. With the report moving at
        // every grid piece, the seek is still the same at every block size.
        const AT: usize = 20;
        let rest = 6 * SampleTime::from(BEAT); // three seconds at 120 bpm, over the two-second rest
        for seed in [2u64, 8, 31] {
            let notes = phrase_with_rest_before(seed, 40, AT, rest);
            let want = of_notes(&continuous_plan(&notes, ProfileId::Estudio, 512, seed, false), |id| id > AT as u64);
            assert!(!want.is_empty(), "seed {seed}: the notes after the rest are played");
            for block in BLOCKS {
                let got = seek_plan(&notes, AT, ProfileId::Estudio, block, seed, false);
                assert_eq!(got, want, "steady body, seed {seed}, block {block}");
            }
            let moving = seek_plan(&notes, AT, ProfileId::Estudio, BLOCKS[0], seed, true);
            for block in BLOCKS {
                let got = seek_plan(&notes, AT, ProfileId::Estudio, block, seed, true);
                assert_eq!(got, moving, "moving body, seed {seed}, block {block}");
            }
        }
    }

    #[test]
    fn a_seek_into_a_continuous_phrase_is_block_invariant() {
        // a seek into the middle of a phrase without a rest before it: the plan is the same at every block size, with the body
        // moving (the replay of the look-behind is spread over the calls of the grid, not over the host's cut)
        const AT: usize = 48;
        for seed in 0..40u64 {
            let notes = seeded_phrase(seed, 80, 30, 55, BEAT);
            let reference = seek_plan(&notes, AT, ProfileId::Estudio, BLOCKS[0], seed, true);
            assert!(!reference.is_empty(), "seed {seed}: the notes after the seek are played");
            for block in BLOCKS {
                let got = seek_plan(&notes, AT, ProfileId::Estudio, block, seed, true);
                assert_eq!(got, reference, "moving body, seed {seed}, block {block}");
            }
        }
    }

    #[test]
    fn a_seek_whose_look_behind_is_the_whole_history_gives_the_continuous_plan() {
        // the replay is exact: with every earlier note in the look-behind (fewer than MAX_BEHIND), the silent decisions leave
        // the hand, the fingers, the frees and the pending lifts as the continuous decisions do, so the plan from the seek is
        // the continuous plan, for any seek point, with the body steady
        for at in [1usize, 4, 12, 20, 31] {
            for seed in 0..40u64 {
                let notes = seeded_phrase(seed, 40, 30, 55, BEAT);
                let got = of_notes(&seek_plan(&notes, at, ProfileId::Estudio, 512, seed, false), |id| id > at as u64);
                let want =
                    of_notes(&continuous_plan(&notes, ProfileId::Estudio, 512, seed, false), |id| id > at as u64);
                assert_eq!(got, want, "seek at {at}, seed {seed}");
            }
        }
    }

    #[test]
    fn property_10_a_seek_converges_to_the_continuous_plan_in_95_percent_of_the_seeded_phrases() {
        // property 10 of section 7.2: the seek's look-behind runs back to the last reset point, so the replay starts where the
        // performer's state is known; the plan from the seek equals the continuous plan in at least 95 % of the phrases (the
        // body steady; a body that moves is block-invariant, the test above)
        let mut total = 0;
        let mut converged = 0;
        let mut failed = Vec::new();
        for seed in 0..40u64 {
            let notes = seeded_phrase(seed, 80, 30, 55, BEAT);
            let want_all = continuous_plan(&notes, ProfileId::Estudio, 512, seed, false);
            for at in [20usize, 40, 60] {
                total += 1;
                let want = of_notes(&want_all, |id| id > at as u64);
                let got = of_notes(&seek_plan(&notes, at, ProfileId::Estudio, 512, seed, false), |id| id > at as u64);
                if got == want {
                    converged += 1;
                } else {
                    failed.push((seed, at));
                }
            }
        }
        assert!(converged * 100 >= total * 95, "{converged} of {total} seeks converge; failed {failed:?}");
    }

    #[test]
    fn a_seek_beyond_the_look_behind_cap_is_block_invariant() {
        // the cap (MAX_BEHIND notes): a seek whose reset point is further back replays from the cap. The plan may differ from the
        // continuous one there, but it must not depend on the block size
        let at = 180usize;
        let notes = seeded_phrase(7, 200, 30, 55, BEAT);
        let reference = seek_plan(&notes, at, ProfileId::Estudio, BLOCKS[0], 7, true);
        assert!(!reference.is_empty());
        for block in BLOCKS {
            assert_eq!(seek_plan(&notes, at, ProfileId::Estudio, block, 7, true), reference, "block {block}");
        }
    }

    #[test]
    fn a_seek_past_a_long_look_behind_gives_the_continuous_plan_after_the_next_rest() {
        // property 10 after a long look-behind: the notes before the window are lost, so the plan first differs, but a rest of
        // the look-behind length after the seek makes the next move free and the plan equal the continuous one from there on
        const AT: usize = 48;
        const REST_AT: usize = 60;
        let rest = 6 * SampleTime::from(BEAT);
        for seed in 0..20u64 {
            let notes = phrase_with_rest_before(seed, 80, REST_AT, rest);
            let want =
                of_notes(&continuous_plan(&notes, ProfileId::Estudio, 512, seed, false), |id| id > REST_AT as u64);
            assert!(!want.is_empty(), "seed {seed}: the notes after the rest are played");
            for block in BLOCKS {
                let got =
                    of_notes(&seek_plan(&notes, AT, ProfileId::Estudio, block, seed, false), |id| id > REST_AT as u64);
                assert_eq!(got, want, "seed {seed}, block {block}");
            }
        }
    }

    /// The placement of each plucked note: (string, fret), counting the press before the pluck (legato included).
    /// A note that is hammered, pulled or slid into has its fret from that gesture.
    fn sounded(acts: &[crate::action::Action<FrettedAction>], notes: &[ScoreNote]) -> Vec<Option<(u8, u8)>> {
        let mut out = vec![None; notes.len()];
        let mut fret_on = [0u8; MAX_STRINGS];
        let mut pressed = [None::<NoteRef>; MAX_STRINGS];
        for a in acts {
            let s = usize::from(a.element);
            let Some(id) = a.note else { continue };
            let i = (id.0 - 1) as usize;
            match a.kind {
                FrettedAction::Press { fret, .. } => {
                    fret_on[s] = fret;
                    pressed[s] = Some(id);
                }
                FrettedAction::Hammer { to_fret, .. } | FrettedAction::Pull { to_fret, .. } => {
                    fret_on[s] = to_fret;
                    if i < out.len() && out[i].is_none() {
                        out[i] = Some((a.element, to_fret));
                    }
                }
                FrettedAction::Slide { to, .. } => {
                    fret_on[s] = to.round() as u8;
                    if i < out.len() && out[i].is_none() {
                        out[i] = Some((a.element, fret_on[s]));
                    }
                }
                FrettedAction::Pluck { how: Pluck::Dead, .. } => {}
                FrettedAction::Pluck { .. } => {
                    // a pluck without a press of its own note is on the open string
                    let fret = if pressed[s] == Some(id) { fret_on[s] } else { 0 };
                    if i < out.len() && out[i].is_none() {
                        out[i] = Some((a.element, fret));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn plan(notes: &[ScoreNote], profile: ProfileId, seed: u64) -> Vec<crate::action::Action<FrettedAction>> {
        let mut p =
            Performer::<BassFamily>::new(bass(), *Profile::system(profile), Amount::Forte, Ornaments::Nenhum, SR, seed);
        run(&mut p, notes, &FrettedSnap::default(), 512)
    }

    #[test]
    fn humanised_plans_keep_every_string_spaced_and_every_pitch_right() {
        // properties 1 and 2 of section 7.2, for every profile, over seeded phrases: the plucks of a string are at least the
        // profile's spacing apart; the pluck's fret and the open key give the note's key; no note is lost
        for profile in [ProfileId::Exato, ProfileId::Estudio, ProfileId::AoVivo, ProfileId::Iniciante] {
            let spacing = Profile::system(profile).min_spacing_ms;
            let min = (spacing * SR / 1000.0) as SampleTime;
            for seed in 0..60u64 {
                let notes = seeded_phrase(seed, 36, 30, 55, BEAT);
                let acts = plan(&notes, profile, seed + 5);
                let g = bass();
                let mut last: Vec<Option<SampleTime>> = vec![None; g.strings as usize];
                for a in
                    acts.iter().filter(|a| matches!(a.kind, FrettedAction::Pluck { how, .. } if how != Pluck::Dead))
                {
                    let s = usize::from(a.element);
                    if let Some(t) = last[s] {
                        assert!(
                            a.at - t >= min,
                            "{profile:?} seed {seed}: string {s} plucked {} samples after its last",
                            a.at - t
                        );
                    }
                    last[s] = Some(a.at);
                }
                for (i, placed) in sounded(&acts, &notes).iter().enumerate() {
                    let (s, fret) = placed.unwrap_or_else(|| panic!("{profile:?} seed {seed}: note {i} not plucked"));
                    assert_eq!(
                        u16::from(g.open[usize::from(s)]) + u16::from(fret),
                        u16::from(notes[i].key),
                        "{profile:?} seed {seed}: note {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_action_stream_is_ordered_and_a_pluck_has_its_press_or_its_legato() {
        // properties 3 and 4 of section 7.2: sorted in time; a hammer, a pull or a slide has a ringing predecessor on its string
        // within four frets (the slide within the fingerboard); a fretted pluck has its press
        for seed in 0..40u64 {
            let notes = seeded_phrase(seed, 40, 30, 55, BEAT);
            for profile in [ProfileId::Exato, ProfileId::AoVivo] {
                let acts = plan(&notes, profile, seed);
                assert!(acts.windows(2).all(|w| w[0].at <= w[1].at), "seed {seed}: sorted");
                let mut ringing = [None::<u8>; MAX_STRINGS];
                for a in &acts {
                    let s = usize::from(a.element);
                    match a.kind {
                        FrettedAction::Hammer { to_fret, .. } | FrettedAction::Pull { to_fret, .. } => {
                            let from =
                                ringing[s].unwrap_or_else(|| panic!("seed {seed}: legato on a silent string {s}"));
                            assert!(from.abs_diff(to_fret) <= 4, "seed {seed}: legato over more than four frets");
                            ringing[s] = Some(to_fret);
                        }
                        FrettedAction::Slide { to, .. } => {
                            assert!(ringing[s].is_some(), "seed {seed}: slide on a silent string");
                            ringing[s] = Some(to.round() as u8);
                        }
                        FrettedAction::Press { fret, .. } => ringing[s] = Some(fret),
                        FrettedAction::Pluck { how, .. } if how != Pluck::Dead => {
                            if ringing[s].is_none() {
                                ringing[s] = Some(0);
                            }
                        }
                        FrettedAction::Lift { .. } => ringing[s] = None,
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_plan_and_another_seed_a_different_one() {
        let notes = seeded_phrase(7, 40, 30, 55, BEAT);
        assert_eq!(plan(&notes, ProfileId::AoVivo, 1), plan(&notes, ProfileId::AoVivo, 1));
        assert_ne!(plan(&notes, ProfileId::AoVivo, 1), plan(&notes, ProfileId::AoVivo, 2), "a non-exact profile");
        // the exact profile draws nothing: any seed gives the written plan
        assert_eq!(plan(&notes, ProfileId::Exato, 1), plan(&notes, ProfileId::Exato, 99));
    }

    #[test]
    fn a_humanised_plan_does_not_depend_on_the_block_size() {
        // property 6 of section 7.2 with humanising on: the dice are keyed by the notes, so the blocks change nothing
        for profile in [ProfileId::Estudio, ProfileId::AoVivo] {
            let notes = seeded_phrase(11, 40, 28, 60, BEAT);
            let reference = run(&mut performer(profile), &notes, &FrettedSnap::default(), 512);
            for block in BLOCKS {
                let got = run(&mut performer(profile), &notes, &FrettedSnap::default(), block);
                assert_eq!(got, reference, "{profile:?}, block {block}");
            }
        }
    }

    #[test]
    fn editing_one_note_moves_only_the_notes_that_can_see_it() {
        // property 7 of section 7.2: a note's velocity changes its own gestures; the notes more than a horizon before it keep
        // their plan
        let notes = seeded_phrase(13, 40, 30, 55, BEAT);
        let k = 30;
        let mut edited = notes.clone();
        edited[k].velocity = 0.05;
        let before = plan(&notes, ProfileId::AoVivo, 3);
        let after = plan(&edited, ProfileId::AoVivo, 3);
        let cut = notes[k].start - SampleTime::from(BEAT) * 3;
        let early = |n: u64| notes.iter().any(|x| x.id.0 == n && x.start < cut);
        assert_eq!(of_notes(&before, early), of_notes(&after, early));
    }

    #[test]
    fn a_tempo_twice_as_fast_keeps_the_placements_of_a_contiguous_phrase() {
        // property 11 of section 7.2: the horizon, the costs, the legato gap and the rings are all in beats, so a phrase
        // played twice as fast is placed the same, note for note, contiguous or not (the rest rule is in seconds, and a
        // phrase of contiguous notes has no rest)
        for seed in [4u64, 8, 15, 23] {
            let slow = seeded_phrase(seed, 32, 30, 55, 8 * BEAT);
            let fast = seeded_phrase(seed, 32, 30, 55, 4 * BEAT);
            let a = sounded(&plan(&slow, ProfileId::Exato, 0), &slow);
            let b = sounded(&plan(&fast, ProfileId::Exato, 0), &fast);
            assert!(a.iter().all(|x| x.is_some()));
            assert_eq!(a, b, "seed {seed}");
        }
        // and with the humanising on (Estudio), the same plan of placements and the same legato decisions
        let slow = seeded_phrase(9, 32, 30, 55, 8 * BEAT);
        let fast = seeded_phrase(9, 32, 30, 55, 4 * BEAT);
        assert_eq!(
            sounded(&plan(&slow, ProfileId::Estudio, 1), &slow),
            sounded(&plan(&fast, ProfileId::Estudio, 1), &fast)
        );
    }

    #[test]
    fn a_live_note_is_the_timeline_note_when_nothing_is_ahead() {
        // property 12 of section 7.2: notes a second and a half apart (nothing of the next note is in the horizon) are placed
        // the same live and on the timeline
        let keys = [40u8, 45, 33, 52, 38, 47];
        // a silent lead-in eight beats before (both sides start from a rest), then notes six beats apart (three seconds):
        // the rest between them is the same whether the note has a length or not
        let mut spec: Vec<(f32, u8, f32)> = vec![(-8.0, 28, 0.25)];
        spec.extend(keys.iter().enumerate().map(|(i, &k)| (i as f32 * 6.0, k, 1.0)));
        let notes = notes_from_beats(&spec, BEAT);
        // the placements as the press and pluck sequence (live notes carry no identity)
        let seq = |acts: &[crate::action::Action<FrettedAction>]| -> Vec<(u8, u8, bool)> {
            acts.iter()
                .filter_map(|a| match a.kind {
                    FrettedAction::Press { fret, .. } => Some((a.element, fret, false)),
                    FrettedAction::Pluck { how, .. } if how != Pluck::Dead => Some((a.element, 0, true)),
                    _ => None,
                })
                .collect()
        };
        let timeline = seq(&plan(&notes[1..], ProfileId::Exato, 0));
        let mut p = performer(ProfileId::Exato);
        let snap = FrettedSnap::default();
        // the lead-in is played live too (its actions are dropped: the timeline plays it silently)
        assert!(p.live_note_on(notes[0].key, notes[0].velocity, notes[0].start, &snap));
        drain(&mut p);
        let mut live = Vec::new();
        for n in &notes[1..] {
            assert!(p.live_note_on(n.key, n.velocity, n.start, &snap));
            live.extend(drain(&mut p));
        }
        assert!(!timeline.is_empty());
        assert_eq!(seq(&live), timeline);
    }

    /// The bench of section 7.5: the time of the worst decision of a dense phrase (sixteenths, chords on every fourth note,
    /// eight candidates). Printed, not asserted (the acceptance is measured on the ThinkPad). Run with `--ignored`.
    #[test]
    #[ignore = "a bench: run with --ignored --nocapture"]
    #[allow(clippy::print_stdout)]
    fn bench_the_worst_decision() {
        let mut spec = Vec::new();
        for i in 0..256u32 {
            let key = 30 + ((i * 7) % 24) as u8;
            spec.push((i as f32 * 0.25, key, 0.25));
            if i % 4 == 3 {
                spec.push((i as f32 * 0.25, key + 7, 0.25));
            }
        }
        let notes = notes_from_beats(&spec, BEAT);
        // the minimum of repeated runs: the least noisy estimate on a loaded machine
        let mut best = f64::INFINITY;
        let (mut decisions, mut acts_n, mut edges) = (1u32, 0usize, 0u32);
        for _ in 0..15 {
            let mut p = performer(ProfileId::AoVivo);
            let start = std::time::Instant::now();
            let acts = run(&mut p, &notes, &FrettedSnap::default(), 128);
            let elapsed = start.elapsed().as_secs_f64() * 1e6;
            decisions = p.counters().decisions.max(1);
            acts_n = acts.len();
            edges = p.counters().max_edges;
            best = best.min(elapsed / f64::from(decisions));
        }
        println!(
            "bench: {} notes, {} decisions, {} actions, {:.1} us per decision (minimum of 15 runs), worst edges {}",
            notes.len(),
            decisions,
            acts_n,
            best,
            edges
        );
    }
}
