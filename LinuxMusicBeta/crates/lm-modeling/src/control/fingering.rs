//! Fingering for a fretted instrument with `N` strings (guitar 6, violão 6, bass 4): which string and fret a key
//! sounds on, with the hand's position as state (docs/lm-modeling-architecture.md 2.3 and 4.17).
//!
//! [`Fingering`] implements [`FingeringPolicy`], so `Fingered(Fingering::new(..))` is the router of the element
//! table: element = string index (0 = the lowest string), `Placement::fret` = fret counted from the capo (0 = open
//! string, or the capo itself).
//!
//! The hand is a window of `span` frets starting at `position()` (the lowest fret it covers). Fretted notes must lie
//! in the window; open strings need no hand but are preferred in a low position. Costs are weights (see
//! [`FingeringWeights`]):
//!
//! * moving the window costs per fret it moves (the hand keeps still when it can);
//! * a fretted note costs per fret number (lower positions first) and per fret away from the window's centre;
//! * an open string costs less when the hand is in a low position, and more higher up;
//! * a string still ringing is cut when a new note takes it: a small cost, so an unused string is preferred.
//!
//! Simultaneous notes (a chord) are solved together by [`Fingering::place_chord`]: a depth-first search over the
//! string assignments, for every window position, with no two notes on one string and every fretted note in one
//! window. Notes that cannot all be placed are dropped: the search tries dropping no note, then one, then two, and so
//! on, and keeps the cheapest assignment of the first count that works (documented fallback: a dropped note gets
//! `None`; the caller may retry it as a melody note later). The search is bounded: at most [`MAX_CHORD`] keys, at most
//! `(frets + 1) * 2^MAX_CHORD` assignments tried per call, no allocation.
//!
//! Single notes arrive one at a time through [`FingeringPolicy::place`]. A note whose `ctx.since_last_note_s` is
//! within the chord window (default 15 ms) joins the group of the notes before it: the strings those notes took are
//! forbidden to it. `since_last_note_s` must therefore be set by the caller (the `RouteCtx` default of `0.0` reads as
//! a simultaneous note).

use crate::control::mpe::FingeringPolicy;
use crate::element::{GestureHint, Placement, RouteCtx};

/// The most keys one chord search handles; more are dropped by [`Fingering::place_chord`].
pub const MAX_CHORD: usize = 8;

const NONE: u8 = u8::MAX;

/// The weights of the placement costs (plain numbers, tuned by tests; lower is preferred).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FingeringWeights {
    /// Per fret the hand's window moves.
    pub movement: f32,
    /// Per fret a fretted note lies away from the window's centre.
    pub centre: f32,
    /// Per fret number of a fretted note (lower positions preferred on ties).
    pub fret: f32,
    /// An open string while the hand is in a low position (`position() <= low_position`); negative rewards it.
    pub open_low: f32,
    /// An open string while the hand is higher up.
    pub open_high: f32,
    /// The highest window position that still counts as low.
    pub low_position: u8,
    /// A string still ringing, which the new note cuts.
    pub busy: f32,
}

impl Default for FingeringWeights {
    fn default() -> Self {
        Self { movement: 2.0, centre: 0.25, fret: 0.15, open_low: -1.0, open_high: 0.75, low_position: 3, busy: 0.75 }
    }
}

/// A fretted instrument's fingering: `N` open strings (MIDI keys, index 0 the lowest), a capo, the fret count, the
/// hand's span and its current position.
#[derive(Clone, Copy, Debug)]
pub struct Fingering<const N: usize> {
    open: [u8; N],
    capo: u8,
    frets: u8,
    span: u8,
    lo: u8,
    group: u32,
    chord_window_s: f32,
    w: FingeringWeights,
}

/// One chord search: the keys, which of them to place, what they must avoid, and the window to test.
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

impl<const N: usize> Fingering<N> {
    /// A fingering with span 4, the hand at fret 0, and the default weights. `open` are the open strings' MIDI keys,
    /// index 0 the lowest string (the element index). `frets` is the last fret (21 on a guitar, 20 on a bass).
    pub fn new(open: [u8; N], capo: u8, frets: u8) -> Self {
        debug_assert!(N >= 1 && N <= 32, "the string masks hold 32 strings");
        Self { open, capo, frets, span: 4, lo: 0, group: 0, chord_window_s: 0.015, w: FingeringWeights::default() }
    }

    /// With another hand span (frets from the window's lowest to its highest, 4 or 5 in practice).
    pub fn with_span(mut self, span: u8) -> Self {
        self.span = span.max(1);
        self
    }

    /// With other weights.
    pub fn with_weights(mut self, w: FingeringWeights) -> Self {
        self.w = w;
        self
    }

    /// With another chord window, seconds.
    pub fn with_chord_window(mut self, seconds: f32) -> Self {
        self.chord_window_s = seconds.max(0.0);
        self
    }

    /// The lowest fret of the hand's window, counted from the capo (0 at the nut or the capo).
    pub fn position(&self) -> u8 {
        self.lo
    }

    /// Move the hand (a shift from the player, or a reset to a known position).
    pub fn set_position(&mut self, lo: u8) {
        self.lo = lo.min(self.frets);
    }

    /// The hand's span in frets.
    pub fn span(&self) -> u8 {
        self.span
    }

    /// The open strings' MIDI keys, index 0 the lowest.
    pub fn open_keys(&self) -> [u8; N] {
        self.open
    }

    /// Bit set of the strings that can sound `key` at some fret (open or fretted, from the capo).
    pub fn strings_for(&self, key: u8) -> u32 {
        (0..N).filter(|&s| self.rel(s, key).is_some()).fold(0, |m, s| m | (1 << s))
    }

    /// The fret of `key` on string `s` counted from the capo, `None` when out of the fret range.
    fn rel(&self, s: usize, key: u8) -> Option<u8> {
        let base = i32::from(self.open[s]) + i32::from(self.capo);
        let f = i32::from(key) - base;
        (0..=i32::from(self.frets)).contains(&f).then_some(f as u8)
    }

    /// The cost of one note on `string` at `rel` with the window at `lo`, or `None` if the window cannot take it.
    fn note_cost(&self, p: &Problem, s: usize, rel: u8) -> Option<f32> {
        let busy = if p.sounding & (1u128 << s) != 0 { self.w.busy } else { 0.0 };
        if rel == 0 {
            let open = if p.cur <= self.w.low_position { self.w.open_low } else { self.w.open_high };
            return Some(open + busy);
        }
        let (lo, hi) = (p.lo, p.lo.saturating_add(self.span));
        if rel < lo || rel > hi {
            return None;
        }
        let centre = f32::from(lo) + f32::from(self.span) * 0.5;
        Some(self.w.fret * f32::from(rel) + self.w.centre * (f32::from(rel) - centre).abs() + busy)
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
        for s in 0..N {
            let bit = 1u32 << s;
            if used & bit != 0 || p.forbidden & bit != 0 {
                continue;
            }
            let Some(rel) = self.rel(s, p.keys[i]) else { continue };
            let Some(c) = self.note_cost(p, s, rel) else { continue };
            assign[i] = s as u8;
            self.dfs(p, i + 1, used | bit, cost + c, assign, best);
        }
        assign[i] = NONE;
    }

    /// The cheapest assignment of the active keys for any window position; the moved window's cost is added.
    fn solve(&self, p: &Problem) -> Option<(f32, [u8; MAX_CHORD], u8, u32)> {
        let mut found: Option<(f32, [u8; MAX_CHORD], u8, u32)> = None;
        for lo in 0..=self.frets {
            let mut q = *p;
            q.lo = lo;
            let mut best = Best { cost: f32::INFINITY, assign: [NONE; MAX_CHORD] };
            let mut assign = [NONE; MAX_CHORD];
            self.dfs(&q, 0, 0, 0.0, &mut assign, &mut best);
            if best.cost.is_finite() {
                let moved = f32::from(lo.abs_diff(p.cur)) * self.w.movement;
                let total = best.cost + moved;
                if found.is_none_or(|(c, _, _, _)| total < c) {
                    found = Some((total, best.assign, lo, p.active));
                }
            }
        }
        found
    }

    /// Place the keys of one group (simultaneous notes) and return the strings they took. `out` gets one entry per
    /// key; a dropped key gets `None`. Changes the hand's position when a fretted note needs it.
    fn place_group(&mut self, keys: &[u8], forbidden: u32, ctx: &RouteCtx, out: &mut [Option<Placement>]) -> u32 {
        for o in out.iter_mut() {
            *o = None;
        }
        let m = keys.len().min(out.len()).min(MAX_CHORD);
        let mut p = Problem {
            keys: [0; MAX_CHORD],
            m,
            active: 0,
            forbidden,
            sounding: ctx.sounding,
            cur: self.lo,
            lo: self.lo,
        };
        p.keys[..m].copy_from_slice(&keys[..m]);
        for dropped in 0..=m {
            let mut best: Option<(f32, [u8; MAX_CHORD], u8, u32)> = None;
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
            if let Some((_, assign, lo, active)) = best {
                let mut used = 0u32;
                let mut fretted = false;
                for i in 0..m {
                    if active & (1 << i) != 0 {
                        let s = assign[i] as usize;
                        let rel = self.rel(s, keys[i]).unwrap_or(0);
                        fretted |= rel > 0;
                        used |= 1 << s;
                        out[i] = Some(Placement {
                            element: s as u8,
                            fret: f32::from(rel),
                            gesture_hint: GestureHint::Strike,
                        });
                    }
                }
                if fretted {
                    self.lo = lo;
                }
                return used;
            }
        }
        0
    }

    /// Place simultaneous notes together (a chord): every key on its own string, the fretted ones in one window,
    /// the cheapest such assignment. `out` must be at least as long as `keys` (entries beyond it are ignored). Keys
    /// that cannot all be placed are dropped (`None`), the fewest possible. The group becomes the one that
    /// [`FingeringPolicy::place`] continues for notes arriving within the chord window.
    pub fn place_chord(&mut self, keys: &[u8], ctx: &RouteCtx, out: &mut [Option<Placement>]) {
        self.group = self.place_group(keys, 0, ctx, out);
    }
}

impl<const N: usize> FingeringPolicy for Fingering<N> {
    fn place(&mut self, key: u8, _vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        if ctx.since_last_note_s > self.chord_window_s {
            self.group = 0;
        }
        let mut out = [None];
        let used = self.place_group(&[key], self.group, ctx, &mut out);
        self.group |= used;
        out[0]
    }
}
