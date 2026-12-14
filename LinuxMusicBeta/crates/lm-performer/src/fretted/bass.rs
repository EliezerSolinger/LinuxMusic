//! The bass family (docs/lm-performer-architecture.md section 4): the fretted hands on a bass, the first customer of the
//! performer. This step (P3) decides the placement (string and fret, the hand's window) and realises it plainly: a press
//! and a pluck per note, a lift at the note's end. The techniques (legato, slides, muting, ghosts, finger and stroke
//! choice) come with P5.
//!
//! The candidates (section 4.1): a single note has one candidate per string that can sound it (the window of each is
//! the cheapest for it; with the committed hand that is the causal rule of section 4.6, with the centre of the window
//! otherwise). A chord has one candidate: the cheapest assignment of `place_chord` (the top-8 assignments of section 4.5
//! come later). A note no string can sound folds UP an octave (section 10); a note still unplayable is dropped.
//!
//! The costs (section 4.2): the node cost is the placement cost of `cost.rs` (the weights of `Fingering`, unchanged), the
//! edge cost adds the timing-dependent terms of the horizon. The first step of a decision also pays the movement from the
//! committed hand, exactly as `Fingering` does, so a horizon of one step is `Fingering`'s placement (section 4.6).

use super::FrettedGeometry;
use super::action::{FrettedAction, Pluck};
use super::chord::{MAX_CHORD, Solver};
use super::cost::{FingeringWeights, movement_cost, note_cost};
use crate::core::profile::{Profile, ProfileId};
use crate::family::{ActionSink, Cost, Family, Step};
use crate::vocab::Finger;

/// Where the bass plucks, as a fraction of the string length from the bridge (`[guess]`, section 4.4 item 8 for the
/// finger; the technique layer varies it later).
const PLUCK_POSITION: f32 = 0.12;

/// The numbers of the bass's placement habits, per musician profile (section 4.2). Every number is `[guess]`, to be tuned
/// by ear; the cost terms are the ones named in the design. `w` is the `Fingering` weights, unchanged for the exact
/// profile.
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
};

/// Live playing: more legato over a short gap, a little more ringing.
const AO_VIVO: BassHabits = BassHabits { w_legato: 1.0, legato_gap: 0.5, w_mute: 0.4, ..STUDIO };

/// A beginner: a stiffer hand (smaller reach), open strings preferred more strongly, no gap trick, late mutes.
const INICIANTE: BassHabits = BassHabits {
    w: FingeringWeights { movement: 2.5, open_low: -1.5, ..STUDIO.w },
    reach0: 1.0,
    reach_per_beat: 2.0,
    w_legato: 0.3,
    legato_gap: 0.0,
    w_mute: 0.8,
    ring_beats: 0.75,
    ..STUDIO
};

/// The habits of a profile.
pub fn habits_of(profile: &Profile) -> BassHabits {
    match profile.id {
        ProfileId::Iniciante => INICIANTE,
        ProfileId::Estudio | ProfileId::Exato => STUDIO,
        ProfileId::AoVivo => AO_VIVO,
    }
}

/// The hand state the bass carries between decisions: the window's lowest fret.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BassState {
    /// The lowest fret of the hand's window, counted from the capo.
    pub lo: u8,
}

/// What the body reports to a decision: the strings that ring (bit `s` = string `s`), read on the GRID.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrettedSnap {
    /// The strings that still ring above the audible floor.
    pub sounding: u128,
}

/// A candidate placement of one step: the hand's window after it, the string and fret of each note of the step (aligned
/// with the step's notes), the strings it takes, and how many notes it could not play as written.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BassCand {
    /// The hand's window after the step (the lowest fret).
    pub lo: u8,
    /// Octaves folded up, in semitones (0 or 12 or 24), for a single note.
    pub shift: u8,
    /// Notes of the step that are dropped (a chord key no string takes).
    pub dropped: u8,
    /// The strings the step takes (bit `s` = string `s`).
    pub used: u32,
    /// The placement of each note of the step, `None` for a dropped note.
    pub placed: [Option<crate::fretted::Placed>; MAX_CHORD],
}

/// The bass family.
#[derive(Debug)]
pub struct BassFamily;

/// The string and fret of the first placed note of a candidate.
fn head(c: &BassCand) -> Option<crate::fretted::Placed> {
    c.placed.iter().flatten().next().copied()
}

/// The busy cost of string `s` for a decision's first step: the strings that ring cost more to take (the snapshot).
fn busy(h: &BassHabits, step: &Step, snap: &FrettedSnap, s: usize) -> f32 {
    if step.first && (snap.sounding >> s) & 1 == 1 { h.w.busy } else { 0.0 }
}

/// The window of a fretted note on a string, the cheapest for it: from the committed hand for the first step (the causal
/// rule), from the window's own centre otherwise. Ties keep the lowest window, as `Fingering` does.
fn window_for(g: &FrettedGeometry, h: &BassHabits, cur: u8, first: bool, rel: u8, busy: f32) -> u8 {
    let mut best: Option<(f32, u8)> = None;
    for win in 0..=g.frets {
        let v = if first {
            match note_cost(&h.w, g.span, win, cur, busy, rel) {
                Some(c) => c + movement_cost(&h.w, cur, win),
                None => continue,
            }
        } else {
            match note_cost(&h.w, g.span, win, win, 0.0, rel) {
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
    out: &mut [BassCand],
) -> usize {
    let setup = g.setup();
    let mut n = 0;
    for s in 0..usize::from(g.strings) {
        if (step.forbidden >> s) & 1 == 1 {
            continue;
        }
        let Some(rel) = setup.rel(s, key) else { continue };
        let lo = if rel == 0 { st.lo } else { window_for(g, h, st.lo, step.first, rel, busy(h, step, snap, s)) };
        if n == out.len() {
            break;
        }
        let mut placed = [None; MAX_CHORD];
        placed[0] = Some(crate::fretted::Placed { string: s as u8, fret: rel });
        out[n] = BassCand { lo, shift, dropped: 0, used: 1 << s, placed };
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

fn sort_key(c: &BassCand) -> (u8, u8) {
    (c.lo, head(c).map_or(u8::MAX, |p| p.string))
}

/// The candidate of a chord: the cheapest assignment of its keys (`place_chord`), one candidate per step.
fn chord(
    g: &FrettedGeometry,
    h: &BassHabits,
    st: &BassState,
    step: &Step,
    snap: &FrettedSnap,
    out: &mut [BassCand],
) -> usize {
    if out.is_empty() {
        return 0;
    }
    let m = step.count.min(MAX_CHORD);
    let mut keys = [0u8; MAX_CHORD];
    for (k, note) in keys.iter_mut().zip(step.notes()) {
        *k = note.key;
    }
    let solver = Solver { setup: g.setup(), w: h.w };
    let mut placed = [None; MAX_CHORD];
    let sounding = if step.first { snap.sounding } else { 0 };
    let group = solver.place_group(st.lo, sounding, step.forbidden, &keys[..m], &mut placed);
    if group.used == 0 {
        return 0;
    }
    let placed_n = placed.iter().filter(|p| p.is_some()).count();
    out[0] =
        BassCand { lo: group.hand.unwrap_or(st.lo), shift: 0, dropped: (m - placed_n) as u8, used: group.used, placed };
    1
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
        // fold up an octave while no string can sound the note at all (section 10); a note that is only blocked by the
        // live chord group is not folded, it is dropped as `Fingering` drops it
        let setup = g.setup();
        let key0 = step.key();
        let mut shift = 0u8;
        loop {
            let Some(key) = key0.checked_add(shift) else { return 0 };
            if setup.strings_for(key) != 0 {
                return single(g, h, st, step, snap, key, shift, out);
            }
            if shift >= 24 {
                return 0;
            }
            shift += 12;
        }
    }

    fn node_cost(
        g: &FrettedGeometry,
        h: &BassHabits,
        st: &BassState,
        step: &Step,
        c: &BassCand,
        snap: &FrettedSnap,
    ) -> Cost {
        let cur = if step.first { st.lo } else { c.lo };
        let mut total = 0.0f32;
        for p in c.placed.iter().flatten() {
            let s = usize::from(p.string);
            if let Some(v) = note_cost(&h.w, g.span, c.lo, cur, busy(h, step, snap, s), p.fret) {
                total += v;
            }
        }
        if step.first {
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

    fn advance(_g: &FrettedGeometry, st: &mut BassState, _step: &Step, c: &BassCand) {
        st.lo = c.lo;
    }

    fn strings(c: &BassCand) -> u32 {
        c.used
    }

    fn unplayable(c: &BassCand) -> u32 {
        u32::from(c.dropped) + u32::from(c.shift > 0)
    }

    fn realise(
        _g: &FrettedGeometry,
        _h: &BassHabits,
        step: &Step,
        c: &BassCand,
        _next: Option<(&Step, &BassCand)>,
        _snap: &FrettedSnap,
        sink: &mut ActionSink<'_, FrettedAction>,
    ) {
        for i in 0..step.count {
            let Some(p) = c.placed[i] else { continue };
            let note = step.notes[i];
            let (id, el) = (step.note_ref(i), p.string);
            if p.fret > 0 {
                sink.push(
                    note.start,
                    el,
                    id,
                    FrettedAction::Press { fret: p.fret, pressure: 1.0, finger: Finger::Index as u8 },
                );
            }
            sink.push(
                note.start,
                el,
                id,
                FrettedAction::Pluck {
                    how: Pluck::Finger { which: Finger::Index },
                    velocity: note.velocity,
                    position: PLUCK_POSITION,
                },
            );
            if p.fret > 0 && !step.live {
                sink.push(
                    note.start + i64::from(note.len),
                    el,
                    id,
                    FrettedAction::Lift { rest_pressure: 0.0, release_ms: 0.0 },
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
                FrettedAction::Pluck { velocity, .. } => (Kind::Pluck, velocity),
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
    use crate::core::profile::{EXATO, ProfileId};
    use crate::core::rng::splitmix64;
    use crate::family::CAND_CAP;
    use crate::fretted::chord::{MAX_CHORD as SOLVER_CHORD, Solver};
    use crate::fretted::cost::FingeringWeights;
    use crate::score::{ScoreNote, Window};
    use crate::testkit::{DumpLine, format, notes_from_beats, parse, run, seeded_phrase};
    use crate::time::{SampleTime, ms_to_samples};

    /// The sample rate of the tests (44.1 kHz) and a beat at 120 bpm.
    const SR: f32 = 44_100.0;
    const BEAT: u32 = 22_050;

    /// The four-string bass: E1 A1 D2 G2, 20 frets, a span of four.
    fn bass() -> FrettedGeometry {
        FrettedGeometry::new(&[28, 33, 38, 43], 0, 20, 4)
    }

    fn performer(profile: ProfileId) -> Performer<BassFamily> {
        Performer::new(bass(), *Profile::system(profile), SR)
    }

    /// The bass's placement of each note, read from the actions: the string of its pluck and the fret of its press (0
    /// for an open string or a note with no press). `None` for a note that was not plucked.
    fn placements(actions: &[crate::action::Action<FrettedAction>], notes: usize) -> Vec<Option<(u8, u8)>> {
        let mut out = vec![None; notes];
        for a in actions {
            if let (Some(id), FrettedAction::Pluck { .. }) = (a.note, a.kind) {
                let i = (id.0 - 1) as usize;
                let fret = actions
                    .iter()
                    .find_map(|b| match (b.note, b.kind) {
                        (Some(bid), FrettedAction::Press { fret, .. }) if bid == id && b.element == a.element => {
                            Some(fret)
                        }
                        _ => None,
                    })
                    .unwrap_or(0);
                out[i] = Some((a.element, fret));
            }
        }
        out
    }

    /// The golden of a phrase: its header (the musical expectation, written before the dump) and the dump lines.
    fn check_golden(name: &str, header: &str, text: &str, notes: &[ScoreNote]) -> Vec<DumpLine> {
        let mut p = performer(ProfileId::Exato);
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
Expectation (section 10): a note below the range folds UP an octave (26 plays as 38, the open D string); a note no string\n\
can sound even folded (66, 64) is dropped and counted as unplayable; the others are placed as in the phrase around them.";
        let keys = [26u8, 30, 33, 26, 66, 40, 64, 43];
        let spec: Vec<(f32, u8, f32)> = keys.iter().enumerate().map(|(i, &k)| (i as f32, k, 1.0)).collect();
        let notes = notes_from_beats(&spec, BEAT);
        let lines = check_golden(
            "bass_8_notes_out_of_range",
            header,
            include_str!("../../tests/golden/bass_8_notes_out_of_range.txt"),
            &notes,
        );
        // the notes 26, 66, 64 and 26 are unplayable as written: two folds, two drops
        let mut p = performer(ProfileId::Exato);
        run(&mut p, &notes, &FrettedSnap::default(), 512);
        let c = p.counters();
        assert_eq!(c.unplayable, 4, "two folded and two dropped");
        assert_eq!(c.dropped, 2, "the two notes no string can sound");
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
        let span = 4 + (next() % 2) as u8;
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
            let mut p = Performer::<BassFamily>::new(g, EXATO, SR);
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
                let snap = FrettedSnap { sounding };
                let played = p.live_note_on(key, 0.8, t, &snap);
                let acts = drain(&mut p);
                match out[0] {
                    Some(pl) => {
                        assert!(played, "case {case}: key {key} placed by Fingering");
                        let fret = acts.iter().find_map(|a| match a.kind {
                            FrettedAction::Press { fret, .. } => Some(fret),
                            _ => None,
                        });
                        let plucked =
                            acts.iter().find(|a| matches!(a.kind, FrettedAction::Pluck { .. })).map(|a| a.element);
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
            let spec: Vec<(f32, u8, f32)> = keys.iter().map(|&k| (0.0, k, 1.0)).collect();
            let notes = notes_from_beats(&spec, BEAT);
            // the reference: the solver's chord, from the rest state, with the same ringing strings
            let snap = FrettedSnap { sounding: u128::from(st) };
            let sol = Solver { setup: g.setup(), w: FingeringWeights::default() };
            let mut out = [None; SOLVER_CHORD];
            sol.place_group(0, snap.sounding, 0, &keys, &mut out);
            let mut p = Performer::<BassFamily>::new(g, EXATO, SR);
            let acts = run(&mut p, &notes, &snap, 512);
            let got = placements(&acts, notes.len());
            for i in 0..keys.len() {
                let want = out[i].map(|pl| (pl.string, pl.fret));
                assert_eq!(got[i], want, "case {case}: note {i} of chord {keys:?}");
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
            let got = placements(&acts, notes.len());
            let g = bass();
            for (i, n) in notes.iter().enumerate() {
                let (s, fret) = got[i].unwrap_or_else(|| panic!("seed {seed}: note {i} not plucked"));
                let sounded = u16::from(g.open[usize::from(s)]) + u16::from(fret);
                assert_eq!(sounded, u16::from(n.key), "seed {seed}: note {i}");
            }
            assert_eq!(p.counters().dropped, 0, "seed {seed}: every note of the range is playable");
        }
    }

    #[test]
    fn the_plan_does_not_depend_on_the_block_size() {
        // the decisions depend on the notes and the commit rule only (section 3.2), so the blocks the host cuts change
        // nothing (property 6, for the placements)
        for seed in [3u64, 17, 42] {
            let notes = seeded_phrase(seed, 48, 28, 60, BEAT);
            let reference = run(&mut performer(ProfileId::Exato), &notes, &FrettedSnap::default(), 512);
            for block in [32, 64, 4096] {
                let got = run(&mut performer(ProfileId::Exato), &notes, &FrettedSnap::default(), block);
                assert_eq!(got, reference, "seed {seed}, block {block}");
            }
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
        let snap = FrettedSnap { sounding: 0b0101 };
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
    fn a_profile_change_is_taken_by_the_next_decisions() {
        let notes = seeded_phrase(5, 20, 30, 50, BEAT);
        let mut p = performer(ProfileId::Exato);
        p.set_profile(*Profile::system(ProfileId::Iniciante));
        let acts = run(&mut p, &notes, &FrettedSnap::default(), 512);
        assert_eq!(placements(&acts, notes.len()).iter().filter(|x| x.is_some()).count(), notes.len());
    }
}
