//! The chord solver (moved from `lm-modeling::control::fingering::place_chord`, the same search in the same order):
//! simultaneous notes are solved together, every key on its own string, the fretted ones in one window of `span`
//! frets, the cheapest such assignment. Keys that cannot all be placed are dropped, the fewest possible.
//!
//! The search is a depth-first search over the string assignments, for every window position, bounded by
//! [`MAX_CHORD`] keys and `(frets + 1) * 2^MAX_CHORD` tries per call. It never allocates.

use super::cost::{FingeringWeights, movement_cost, note_cost};
use super::{FrettedSetup, Placed};

/// The most keys one chord search handles; more are dropped by the caller.
pub const MAX_CHORD: usize = 8;

const NONE: u8 = u8::MAX;

/// What a placement of simultaneous keys did: the strings it took (bit `s` = string `s`) and, when a fretted note moved
/// the hand, the hand's new window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    /// Strings taken by the placed keys.
    pub used: u32,
    /// The hand's new lowest fret, `Some` only when a fretted key needed a window.
    pub hand: Option<u8>,
}

/// One search: the keys, which of them to place, what they must avoid, and the window to test.
#[derive(Clone, Copy, Debug)]
struct Problem {
    keys: [u8; MAX_CHORD],
    m: usize,
    active: u32,
    forbidden: u32,
    sounding: u128,
    cur: u8,
    lo: u8,
}

#[derive(Clone, Copy, Debug)]
struct Best {
    cost: f32,
    assign: [u8; MAX_CHORD],
}

/// A solution of one window: cost, the assignment, the window, the active keys.
type Solution = (f32, [u8; MAX_CHORD], u8, u32);

/// The solver of one fretted setup under one set of weights.
#[derive(Clone, Copy, Debug)]
pub struct Solver<'a> {
    /// The setup of the instrument.
    pub setup: FrettedSetup<'a>,
    /// The placement weights.
    pub w: FingeringWeights,
}

impl Solver<'_> {
    /// Place `keys` (simultaneous, at most [`MAX_CHORD`] of them; the caller truncates to its output) for a hand whose
    /// window starts at `lo`, with the strings in `sounding` ringing and `forbidden` taken. Writes one entry per key
    /// into `out` (`None` for a dropped key) and returns the strings taken and the hand's new window.
    pub fn place_group(
        &self,
        lo: u8,
        sounding: u128,
        forbidden: u32,
        keys: &[u8],
        out: &mut [Option<Placed>; MAX_CHORD],
    ) -> Group {
        out.fill(None);
        let m = keys.len().min(MAX_CHORD);
        let mut p = Problem { keys: [0; MAX_CHORD], m, active: 0, forbidden, sounding, cur: lo, lo };
        p.keys[..m].copy_from_slice(&keys[..m]);
        for dropped in 0..=m {
            let mut best: Option<Solution> = None;
            let mut active = 0u32;
            while active < (1u32 << m) {
                if active.count_ones() as usize == m - dropped {
                    p.active = active;
                    if let Some(r) = self.solve(&p).filter(|r| best.is_none_or(|(c, _, _, _)| r.0 < c)) {
                        best = Some(r);
                    }
                }
                active += 1;
            }
            if let Some((_, assign, win, active)) = best {
                let mut used = 0u32;
                let mut fretted = false;
                for i in 0..m {
                    if active & (1 << i) != 0 {
                        let s = assign[i] as usize;
                        let rel = self.setup.rel(s, keys[i]).unwrap_or(0);
                        fretted |= rel > 0;
                        used |= 1 << s;
                        out[i] = Some(Placed { string: s as u8, fret: rel });
                    }
                }
                return Group { used, hand: fretted.then_some(win) };
            }
        }
        Group { used: 0, hand: None }
    }

    /// The cheapest assignment of the active keys for any window position; the moved window's cost is added.
    fn solve(&self, p: &Problem) -> Option<Solution> {
        let mut found: Option<Solution> = None;
        for lo in 0..=self.setup.frets {
            let mut q = *p;
            q.lo = lo;
            let mut best = Best { cost: f32::INFINITY, assign: [NONE; MAX_CHORD] };
            let mut assign = [NONE; MAX_CHORD];
            self.dfs(&q, 0, 0, 0.0, &mut assign, &mut best);
            if best.cost.is_finite() {
                let total = best.cost + movement_cost(&self.w, p.cur, lo);
                if found.is_none_or(|(c, _, _, _)| total < c) {
                    found = Some((total, best.assign, lo, p.active));
                }
            }
        }
        found
    }

    fn dfs(&self, p: &Problem, i: usize, used: u32, cost: f32, assign: &mut [u8; MAX_CHORD], best: &mut Best) {
        if i == p.m {
            if cost < best.cost {
                best.cost = cost;
                best.assign = *assign;
            }
            return;
        }
        if p.active & (1 << i) == 0 {
            assign[i] = NONE;
            return self.dfs(p, i + 1, used, cost, assign, best);
        }
        for s in 0..self.setup.strings() {
            let bit = 1u32 << s;
            if used & bit != 0 || p.forbidden & bit != 0 {
                continue;
            }
            let Some(rel) = self.setup.rel(s, p.keys[i]) else { continue };
            let busy = if p.sounding & (1u128 << s) != 0 { self.w.busy } else { 0.0 };
            let Some(c) = note_cost(&self.w, self.setup.span, p.lo, p.cur, busy, rel) else { continue };
            assign[i] = s as u8;
            self.dfs(p, i + 1, used | bit, cost + c, assign, best);
        }
        assign[i] = NONE;
    }
}
