//! The chord solver (moved from `lm-modeling::control::fingering::place_chord`): simultaneous notes are solved together,
//! every key on its own string, the fretted ones in one window of `span` frets, the cheapest such assignment. Keys that
//! cannot all be placed are dropped, the fewest possible.
//!
//! It runs on note-on, inside the audio path, so its work is bounded (section 3.4):
//!
//! * the keys are capped at [`MAX_CHORD`] and the placed keys at the usable strings: a subset with more keys than
//!   strings is never searched;
//! * each key's candidates (its strings in the window) are tabled once per window, and the search walks only those;
//! * the whole call has a budget of [`MAX_EVALUATIONS`]: when it is spent the search stops and returns the best valid
//!   placement found so far (or drops the chord when none was found), so the bound holds for any input;
//! * a branch is cut as soon as its cost plus the least possible cost of the keys still to place reaches the best cost
//!   found so far (the costs can be negative, so the bound is a sum of per-key minima, which is valid either way).
//!
//! The search order and the tie rule are those of the original solver (masks ascending, windows ascending, strings
//! ascending, the first of equal costs kept), so the placements are the same. The work is measured in evaluations
//! (one candidate cost computed or one candidate tried), see [`Solver::place_group_counted`]; the tests bound it for the
//! worst chord on 4 and 6 strings. It never allocates.

use super::cost::{FingeringWeights, movement_cost, note_cost};
use super::{FrettedSetup, MAX_STRINGS, Placed};

/// The most keys one chord search handles; more are dropped by the caller.
pub const MAX_CHORD: usize = 8;

/// The most evaluations one call may make (see the module documentation). A chord whose search would need more stops
/// there and keeps the best valid placement found so far; typical chords need a few hundred. Sampled worst cases of 8
/// keys on 6 strings reach about 73 000 without the cap.
pub const MAX_EVALUATIONS: u32 = 40_000;

const NONE: u8 = u8::MAX;

/// The slack of the bound's cut. The bound is a sum of minima in another order than the search's sums, so it can sit a
/// few ulps above a real completion; the cut needs this margin so it never removes a completion that could be the
/// best (costs are of order 1, so this is far above the rounding and far below any real difference).
const CUT_SLACK: f32 = 1e-3;

/// What a placement of simultaneous keys did: the strings it took (bit `s` = string `s`) and, when a fretted note moved
/// the hand, the hand's new window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    /// Strings taken by the placed keys.
    pub used: u32,
    /// The hand's new lowest fret, `Some` only when a fretted key needed a window.
    pub hand: Option<u8>,
}

/// The solver of one fretted setup under one set of weights.
#[derive(Clone, Copy, Debug)]
pub struct Solver<'a> {
    /// The setup of the instrument.
    pub setup: FrettedSetup<'a>,
    /// The placement weights.
    pub w: FingeringWeights,
}

/// One window's search: the candidates of the keys to place, and the best assignment found so far in the whole call.
struct Window {
    m: usize,
    active: u32,
    /// The strings each key may take in this window (not forbidden, a fret in range).
    cand: [u32; MAX_CHORD],
    /// The cost of key `i` on string `s` (valid where `cand[i]` has bit `s`).
    cost: [[f32; MAX_STRINGS]; MAX_CHORD],
    /// `lb[i]`: the least cost the active keys from `i` on can have.
    lb: [f32; MAX_CHORD + 1],
    /// The movement of the hand to this window.
    mv: f32,
    /// The total (cost plus movement) to beat, strictly: the best of the whole call so far.
    to_beat: f32,
    /// The cost (without movement) of the best assignment of this window so far, the first of equal costs kept.
    best_cost: f32,
    assign: [u8; MAX_CHORD],
}

/// The best assignment of the whole call so far: total cost, assignment, window, active keys.
#[derive(Clone, Copy, Debug)]
struct Best {
    total: f32,
    assign: [u8; MAX_CHORD],
    lo: u8,
    active: u32,
}

impl Solver<'_> {
    /// Place `keys` (simultaneous; the first [`MAX_CHORD`] are used, and at most the usable strings can be placed) for a
    /// hand whose window starts at `lo`, with the strings in `sounding` ringing and `forbidden` taken. Writes one entry
    /// per key into `out` (`None` for a dropped key) and returns the strings taken and the hand's new window.
    pub fn place_group(
        &self,
        lo: u8,
        sounding: u128,
        forbidden: u32,
        keys: &[u8],
        out: &mut [Option<Placed>; MAX_CHORD],
    ) -> Group {
        self.place_group_counted(lo, sounding, forbidden, keys, out).0
    }

    /// [`Solver::place_group`] that also returns the number of evaluations it made (the work bound of the module
    /// documentation).
    pub fn place_group_counted(
        &self,
        lo: u8,
        sounding: u128,
        forbidden: u32,
        keys: &[u8],
        out: &mut [Option<Placed>; MAX_CHORD],
    ) -> (Group, u32) {
        out.fill(None);
        let m = keys.len().min(MAX_CHORD);
        let mut keys_arr = [0u8; MAX_CHORD];
        keys_arr[..m].copy_from_slice(&keys[..m]);
        let strings = self.setup.strings();
        let all = if strings >= 32 { u32::MAX } else { (1u32 << strings) - 1 };
        let usable = all & !forbidden;
        let free = usable.count_ones() as usize;
        let mut w = Window {
            m,
            active: 0,
            cand: [0; MAX_CHORD],
            cost: [[0.0; MAX_STRINGS]; MAX_CHORD],
            lb: [0.0; MAX_CHORD + 1],
            mv: 0.0,
            to_beat: f32::INFINITY,
            best_cost: f32::INFINITY,
            assign: [NONE; MAX_CHORD],
        };
        let mut evals = 0u32;
        for dropped in 0..=m {
            let need = m - dropped;
            if need > free {
                // more keys than usable strings: this many keys cannot all sound
                continue;
            }
            let mut best: Option<Best> = None;
            for active in 0u32..(1u32 << m) {
                if active.count_ones() as usize != need || evals >= MAX_EVALUATIONS {
                    continue;
                }
                for win in 0..=self.setup.frets {
                    w.mv = movement_cost(&self.w, lo, win);
                    w.to_beat = best.map_or(f32::INFINITY, |b| b.total);
                    w.active = active;
                    if evals >= MAX_EVALUATIONS {
                        break;
                    }
                    w.best_cost = f32::INFINITY;
                    if !self.table(&mut w, &keys_arr, lo, win, sounding, usable, &mut evals) {
                        continue;
                    }
                    let mut assign = [NONE; MAX_CHORD];
                    self.dfs(&mut w, 0, 0, 0.0, &mut assign, &mut evals);
                    // the window's best (its raw cost, as the original solver compared) plus the movement, against the
                    // best of the earlier windows and masks
                    let total = w.best_cost + w.mv;
                    if w.best_cost.is_finite() && total < w.to_beat {
                        best = Some(Best { total, assign: w.assign, lo: win, active });
                    }
                }
            }
            if let Some(b) = best {
                return (self.write(&b, &keys_arr, m, out), evals);
            }
            if evals >= MAX_EVALUATIONS {
                break;
            }
        }
        // the budget ran out before a placement was found: a greedy pass (key by key, the cheapest free string, in the
        // cheapest window) sounds what it can; its evaluations are bounded by MAX_CHORD * (frets + 1) * strings
        self.greedy(lo, sounding, usable, &keys_arr, m, out, &mut evals)
    }

    /// Write the best assignment of a call into `out`, with the group it took.
    fn write(&self, b: &Best, keys: &[u8; MAX_CHORD], m: usize, out: &mut [Option<Placed>; MAX_CHORD]) -> Group {
        let mut used = 0u32;
        let mut fretted = false;
        for i in 0..m {
            if b.active & (1 << i) != 0 {
                let s = b.assign[i] as usize;
                let rel = self.setup.rel(s, keys[i]).unwrap_or(0);
                fretted |= rel > 0;
                used |= 1 << s;
                out[i] = Some(Placed { string: s as u8, fret: rel });
            }
        }
        Group { used, hand: fretted.then_some(b.lo) }
    }

    /// The fallback when the budget is spent: each key takes the cheapest free usable string in its window; keys with
    /// none are dropped. The window with the fewest drops, then the least cost (with its movement), wins.
    #[allow(clippy::too_many_arguments)]
    fn greedy(
        &self,
        cur: u8,
        sounding: u128,
        usable: u32,
        keys: &[u8; MAX_CHORD],
        m: usize,
        out: &mut [Option<Placed>; MAX_CHORD],
        evals: &mut u32,
    ) -> (Group, u32) {
        let span = self.setup.span;
        let mut best: Option<(usize, f32, [Option<Placed>; MAX_CHORD], Group)> = None;
        for win in 0..=self.setup.frets {
            let mut taken = 0u32;
            let mut total = movement_cost(&self.w, cur, win);
            let mut dropped = 0usize;
            let mut placed = [None; MAX_CHORD];
            for i in 0..m {
                let mut pick: Option<(f32, usize, u8)> = None;
                let mut bits = usable & !taken;
                while bits != 0 {
                    let s = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let Some(rel) = self.setup.rel(s, keys[i]) else { continue };
                    *evals += 1;
                    let busy = if sounding & (1u128 << s) != 0 { self.w.busy } else { 0.0 };
                    let Some(c) = note_cost(&self.w, span, win, cur, busy, rel) else { continue };
                    if pick.is_none_or(|(best_c, _, _)| c < best_c) {
                        pick = Some((c, s, rel));
                    }
                }
                match pick {
                    Some((c, s, rel)) => {
                        taken |= 1 << s;
                        total += c;
                        placed[i] = Some(Placed { string: s as u8, fret: rel });
                    }
                    None => dropped += 1,
                }
            }
            let fretted = placed.iter().flatten().any(|p| p.fret > 0);
            let group = Group { used: taken, hand: fretted.then_some(win) };
            if best.as_ref().is_none_or(|(d, t, _, _)| dropped < *d || (dropped == *d && total < *t)) {
                best = Some((dropped, total, placed, group));
            }
        }
        let (_, _, placed, group) = best.unwrap_or((m, 0.0, [None; MAX_CHORD], Group { used: 0, hand: None }));
        *out = placed;
        (group, *evals)
    }

    /// Fill the candidate table of the active keys for window `win`. False when some active key has no candidate
    /// (the window cannot take the chord).
    #[allow(clippy::too_many_arguments)]
    fn table(
        &self,
        w: &mut Window,
        keys: &[u8; MAX_CHORD],
        cur: u8,
        win: u8,
        sounding: u128,
        usable: u32,
        evals: &mut u32,
    ) -> bool {
        let span = self.setup.span;
        for (i, &key) in keys[..w.m].iter().enumerate() {
            w.cand[i] = 0;
            if w.active & (1 << i) == 0 {
                continue;
            }
            let mut bits = usable;
            while bits != 0 {
                let s = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let Some(rel) = self.setup.rel(s, key) else { continue };
                if *evals >= MAX_EVALUATIONS {
                    return false;
                }
                *evals += 1;
                let busy = if sounding & (1u128 << s) != 0 { self.w.busy } else { 0.0 };
                if let Some(c) = note_cost(&self.w, span, win, cur, busy, rel) {
                    w.cand[i] |= 1 << s;
                    w.cost[i][s] = c;
                }
            }
            if w.cand[i] == 0 {
                return false;
            }
        }
        w.lb[w.m] = 0.0;
        for i in (0..w.m).rev() {
            let least = if w.active & (1 << i) == 0 {
                0.0
            } else {
                let mut bits = w.cand[i];
                let mut least = f32::INFINITY;
                while bits != 0 {
                    let s = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    least = least.min(w.cost[i][s]);
                }
                least
            };
            w.lb[i] = w.lb[i + 1] + least;
        }
        true
    }

    /// The depth-first search over the active keys, with the strings taken so far in `used`. Equal costs keep the first
    /// found (as the original solver). A branch is cut when it cannot beat this window's best, or cannot beat the best
    /// of the call even with the least cost the rest can have.
    fn dfs(&self, w: &mut Window, i: usize, used: u32, cost: f32, assign: &mut [u8; MAX_CHORD], evals: &mut u32) {
        if *evals >= MAX_EVALUATIONS {
            return;
        }
        if i == w.m {
            if cost < w.best_cost {
                w.best_cost = cost;
                w.assign = *assign;
            }
            return;
        }
        let bound = cost + w.lb[i];
        if bound - CUT_SLACK >= w.best_cost || bound + w.mv - CUT_SLACK >= w.to_beat {
            return;
        }
        if w.active & (1 << i) == 0 {
            assign[i] = NONE;
            return self.dfs(w, i + 1, used, cost, assign, evals);
        }
        let mut bits = w.cand[i] & !used;
        while bits != 0 {
            let s = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            if *evals >= MAX_EVALUATIONS {
                break;
            }
            *evals += 1;
            assign[i] = s as u8;
            self.dfs(w, i + 1, used | (1 << s), cost + w.cost[i][s], assign, evals);
        }
        assign[i] = NONE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fretted::cost::FingeringWeights;

    fn lcg(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    /// The worst bound of one call: the search's budget plus the greedy fallback's evaluations.
    fn bound(setup: &FrettedSetup<'_>) -> u32 {
        MAX_EVALUATIONS + (MAX_CHORD * (usize::from(setup.frets) + 1) * setup.strings()) as u32
    }

    fn count(
        setup: FrettedSetup<'_>,
        lo: u8,
        sounding: u128,
        forbidden: u32,
        keys: &[u8],
    ) -> (Group, [Option<Placed>; MAX_CHORD], u32) {
        let sol = Solver { setup, w: FingeringWeights::default() };
        let mut out = [None; MAX_CHORD];
        let (g, evals) = sol.place_group_counted(lo, sounding, forbidden, keys, &mut out);
        (g, out, evals)
    }

    #[test]
    fn the_worst_chord_of_eight_keys_stays_within_the_work_bound() {
        // every key sounds on every string (the open strings are all one key), the keys are consecutive: the widest
        // candidate sets and the least pruning. Four and six strings, every lo and busy pattern tried.
        for nstr in [4usize, 6] {
            let open = vec![40u8; nstr];
            let setup = FrettedSetup { open: &open, capo: 0, frets: 20, span: 4 };
            let keys: Vec<u8> = (0..8).map(|i| 40 + i as u8).collect();
            let mut worst = 0u32;
            for lo in 0..=20u8 {
                for sounding in [0u128, 0b0101_0101, (1u128 << nstr) - 1] {
                    let (_, _, evals) = count(setup, lo, sounding, 0, &keys);
                    worst = worst.max(evals);
                    assert!(evals <= bound(&setup), "{nstr} strings, lo {lo}: {evals} evaluations");
                }
            }
            assert!(worst <= 50_000, "{nstr} strings: worst {worst} evaluations");
        }
    }

    #[test]
    fn random_chords_of_eight_keys_stay_within_the_work_bound() {
        // sampled worst cases were about 73 000 evaluations before the budget; the budget makes the bound hold for any
        // input, and the sample must stay inside it
        let mut st = 77u64;
        let mut worst = [0u32; 2];
        for _ in 0..4000 {
            for (k, nstr) in [4usize, 6].into_iter().enumerate() {
                let open: Vec<u8> = (0..nstr).map(|_| 28 + (lcg(&mut st) % 20) as u8).collect();
                let setup = FrettedSetup { open: &open, capo: 0, frets: 20, span: 4 };
                let keys: Vec<u8> = (0..8).map(|_| 30 + (lcg(&mut st) % 30) as u8).collect();
                let sounding = u128::from(lcg(&mut st) % (1 << nstr));
                let lo = (lcg(&mut st) % 21) as u8;
                let (_, _, evals) = count(setup, lo, sounding, 0, &keys);
                assert!(evals <= bound(&setup), "{evals}");
                worst[k] = worst[k].max(evals);
            }
        }
        assert!(worst.iter().all(|&w| w <= 50_000), "worst {worst:?}");
    }

    #[test]
    fn a_chord_uses_each_string_once_and_sounds_only_what_it_can() {
        let mut st = 5u64;
        for _ in 0..2000 {
            let nstr = 4 + (lcg(&mut st) % 3) as usize;
            let open: Vec<u8> = (0..nstr).map(|s| 28 + 5 * s as u8 + (lcg(&mut st) % 2) as u8).collect();
            let setup = FrettedSetup { open: &open, capo: 0, frets: 20, span: 4 };
            let m = 1 + (lcg(&mut st) % 8) as usize;
            let keys: Vec<u8> = (0..m).map(|_| 30 + (lcg(&mut st) % 34) as u8).collect();
            let lo = (lcg(&mut st) % 21) as u8;
            let forbidden = (lcg(&mut st) as u32) & ((1u32 << nstr) - 1) & !0b1;
            let (g, out, _) = count(setup, lo, 0, forbidden, &keys);
            let mut seen = 0u32;
            for (i, p) in out.iter().enumerate() {
                if let Some(p) = p {
                    let s = usize::from(p.string);
                    assert!(s < nstr, "string {s} of {nstr}");
                    assert_eq!(seen & (1 << s), 0, "string {s} taken twice");
                    assert_eq!(forbidden & (1 << s), 0, "a forbidden string was used");
                    assert_eq!(setup.rel(s, keys[i]), Some(p.fret), "the fret is the key's fret");
                    seen |= 1 << s;
                }
            }
            assert_eq!(g.used, seen, "the group reports the strings it took");
            assert!(out[m..].iter().all(Option::is_none));
        }
    }

    #[test]
    fn more_keys_than_strings_drop_the_excess_and_the_rest_sound() {
        // a 4-string bass with a chord of eight keys: at most four sound, and the search is not run on the 255 subsets
        // of which none can be placed
        let open = [28u8, 33, 38, 43];
        let setup = FrettedSetup { open: &open, capo: 0, frets: 20, span: 4 };
        let keys: Vec<u8> = (0..8).map(|i| 40 + i as u8 * 2).collect();
        let (g, out, evals) = count(setup, 0, 0, 0, &keys);
        assert_eq!(out.iter().flatten().count(), 4);
        assert_eq!(g.used.count_ones(), 4);
        assert!(evals <= bound(&setup));
    }
}
