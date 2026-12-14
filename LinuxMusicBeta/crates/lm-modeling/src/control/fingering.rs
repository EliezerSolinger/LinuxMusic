//! Fingering for a fretted instrument with `N` strings (guitar 6, violão 6, bass 4): which string and fret a key
//! sounds on, with the hand's position as state (docs/lm-modeling-architecture.md 2.3 and 4.17).
//!
//! The placement itself (the costs, the chord solver) moved to `lm-performer::fretted` (docs/lm-performer-architecture.md
//! 1.2): this module is the model's adapter. It keeps the same types and paths, so `Fingered(Fingering::new(..))` is
//! still the router of the element table: element = string index (0 = the lowest string), `Placement::fret` = fret
//! counted from the capo (0 = open string, or the capo itself).
//!
//! The hand is a window of `span` frets starting at `position()`. Fretted notes must lie in the window; open strings
//! need no hand but are preferred in a low position. See [`FingeringWeights`] for the costs.
//!
//! Simultaneous notes (a chord) are solved together by [`Fingering::place_chord`]; single notes arrive one at a time
//! through [`FingeringPolicy::place`]. A note whose `ctx.since_last_note_s` is within the chord window (default 15 ms)
//! joins the group of the notes before it: the strings those notes took are forbidden to it. `since_last_note_s` must
//! therefore be set by the caller (the `RouteCtx` default of `0.0` reads as a simultaneous note).

use crate::control::mpe::FingeringPolicy;
use crate::element::{GestureHint, Placement, RouteCtx};
pub use lm_performer::fretted::chord::MAX_CHORD;
pub use lm_performer::fretted::cost::FingeringWeights;
use lm_performer::fretted::{FrettedSetup, Placed, chord::Solver};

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
        self.setup().strings_for(key)
    }

    fn setup(&self) -> FrettedSetup<'_> {
        FrettedSetup { open: &self.open, capo: self.capo, frets: self.frets, span: self.span }
    }

    /// Place `keys` (at most `out.len()` of them, at most [`MAX_CHORD`]) avoiding `forbidden` strings; updates the
    /// hand and returns the strings taken.
    fn place_into(&mut self, keys: &[u8], forbidden: u32, sounding: u128, out: &mut [Option<Placement>]) -> u32 {
        let m = keys.len().min(out.len()).min(MAX_CHORD);
        let solver = Solver { setup: self.setup(), w: self.w };
        let mut placed = [None; MAX_CHORD];
        let group = solver.place_group(self.lo, sounding, forbidden, &keys[..m], &mut placed);
        if let Some(lo) = group.hand {
            self.lo = lo;
        }
        for (i, o) in out.iter_mut().enumerate() {
            *o = if i < m { placed[i].map(placement) } else { None };
        }
        group.used
    }

    /// Place simultaneous notes together (a chord): every key on its own string, the fretted ones in one window,
    /// the cheapest such assignment. `out` must be at least as long as `keys` (entries beyond it are ignored). Keys
    /// that cannot all be placed are dropped (`None`), the fewest possible. The group becomes the one that
    /// [`FingeringPolicy::place`] continues for notes arriving within the chord window.
    pub fn place_chord(&mut self, keys: &[u8], ctx: &RouteCtx, out: &mut [Option<Placement>]) {
        self.group = self.place_into(keys, 0, ctx.sounding, out);
    }
}

/// The model's placement of a solved key: the string, the fret from the capo, a strike.
fn placement(p: Placed) -> Placement {
    Placement { element: p.string, fret: f32::from(p.fret), gesture_hint: GestureHint::Strike }
}

impl<const N: usize> FingeringPolicy for Fingering<N> {
    fn place(&mut self, key: u8, _vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        if ctx.since_last_note_s > self.chord_window_s {
            self.group = 0;
        }
        let mut out = [None];
        let used = self.place_into(&[key], self.group, ctx.sounding, &mut out);
        self.group |= used;
        out[0]
    }
}
