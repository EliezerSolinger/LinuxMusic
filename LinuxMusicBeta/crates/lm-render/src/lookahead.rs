//! The engine's lookahead (docs/lm-performer-architecture.md 5): an instrument that asks for it (see
//! [`crate::Processor::lookahead`]) sees, with each block, the notes the track's MIDI items will play in the next
//! stretch of time and the ones that started just before the block. The renderer fills the window per block from
//! the items and the tempo map, into storage sized once from the [`LookaheadSpec`] when the program is built: no
//! allocation on the audio side, and the work of a block is bounded (`MAX_VISITED` events at most).
//!
//! Time in the window is **continuous**: through a loop wrap it goes on as if the playhead did (a note after the
//! wrap has a `start` after the wrap's in the same timeline), and the wrap does not change `generation`. A note is
//! named by its [`NoteKey`]: the item, the note's number in it and the **lap** (how many loop wraps since the
//! playhead last jumped), so a performer's dice can be the same each time the same lap is played and differ from
//! lap to lap (decision of 14/12, doc 10)

use std::sync::Arc;

use lm_time::TempoMap;

use crate::ids::NoteId;
use crate::program::{ItemEventKind, MidiItem};

/// The most events one fill looks at (bounded work per block: a pathological item cannot stall the audio thread)
const MAX_VISITED: usize = 32_768;
/// The most loop laps one window crosses (a loop is at least 50 ms and the window at most 4 s)
const MAX_LAPS: u32 = 96;
/// The largest ahead window, in milliseconds
pub const MAX_AHEAD_MS: u32 = 4_000;
/// The largest behind window, in milliseconds
pub const MAX_BEHIND_MS: u32 = 8_000;
/// The most notes or MIDI messages one window holds, whatever the spec asks
pub const MAX_WINDOW: u16 = 4_096;

/// What an instrument asks the engine to show it (read once when the processor is built, like `latency`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookaheadSpec {
    /// How far ahead of the block's start the window reaches
    pub ahead_ms: u32,
    /// How far behind the block's start notes that began are kept
    pub behind_ms: u32,
    /// Notes the ahead window holds (and the behind one): more than that are cut and `truncated` is set
    pub max_notes: u16,
    /// MIDI messages (controllers, keyswitches) the window holds
    pub max_midi: u16,
}

impl LookaheadSpec {
    /// 1.5 s ahead, 2 s behind, 256 notes, 64 messages
    pub const DEFAULT: LookaheadSpec =
        LookaheadSpec { ahead_ms: 1_500, behind_ms: 2_000, max_notes: 256, max_midi: 64 };

    /// The spec the engine really uses: every size inside its bounds, at least one slot
    pub(crate) fn clamped(self) -> Self {
        Self {
            ahead_ms: self.ahead_ms.min(MAX_AHEAD_MS),
            behind_ms: self.behind_ms.min(MAX_BEHIND_MS),
            max_notes: self.max_notes.clamp(1, MAX_WINDOW),
            max_midi: self.max_midi.min(MAX_WINDOW),
        }
    }
}

impl Default for LookaheadSpec {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The identity of a note of a track's items: the same pair the engine's active-notes table uses, plus the lap. The
/// item key is stable across programs (the compiler hashes the item's id), so an edit elsewhere keeps it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteKey {
    pub item: u64,
    pub n: u32,
    /// 0 until the loop wraps; +1 at each wrap; back to 0 when the playhead jumps (a seek, a stop and play)
    pub lap: u32,
}

/// `UpNote::bend` flag: the note has a `Tuning` expression (an MPE bend or a slide)
pub const BEND_TUNING: u8 = 1;
/// `UpNote::bend` flag: the note has a `Pressure` expression
pub const BEND_PRESSURE: u8 = 2;
/// `UpNote::bend` flag: the note has a `Timbre` expression
pub const BEND_TIMBRE: u8 = 4;

/// A note the items will play (or just played)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpNote {
    pub origin: NoteKey,
    /// Timeline samples, continuous through a loop wrap
    pub start: i64,
    /// Samples; `u32::MAX` if the item leaves the note open. A note that crosses the end of the loop is cut there
    /// (the engine releases it at the wrap)
    pub len: u32,
    pub channel: u8,
    pub key: u8,
    pub velocity: f32,
    /// Position inside the bar, in beats of the time signature, from 0 (the bar's first beat), with the fraction
    pub beat_pos: f32,
    /// The beat's length in samples at the note
    pub beat_len: u32,
    /// Beats in the bar
    pub bar_beats: u8,
    /// Flags: [`BEND_TUNING`], [`BEND_PRESSURE`], [`BEND_TIMBRE`]
    pub bend: u8,
}

impl UpNote {
    /// The end sample (`i64::MAX` for an open note)
    pub fn end(&self) -> i64 {
        if self.len == u32::MAX { i64::MAX } else { self.start + i64::from(self.len) }
    }
}

/// A channel message of an item (a controller lane, a keyswitch) in the window
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpMidi {
    pub at: i64,
    pub bytes: [u8; 3],
}

/// The window of one block
#[derive(Clone, Copy, Debug)]
pub struct Upcoming<'b> {
    /// Timeline sample of the block's first frame, continuous through loop wraps
    pub block_start: i64,
    /// Notes that began in the `behind_ms` before the block, by start
    pub behind: &'b [UpNote],
    /// Notes that begin at or after the block's start, within `ahead_ms`, by start then key
    pub ahead: &'b [UpNote],
    /// Messages of the items within the same stretch, by time
    pub midi: &'b [UpMidi],
    /// Changes when the music jumps (a seek, a stop and play, an edit of the track's items or the tempo): what a
    /// consumer planned from an older generation is void. A loop wrap does not change it
    pub generation: u32,
    /// The current lap (loop wraps since the last jump); the notes of the window carry their own
    pub lap: u32,
    /// Something did not fit (`max_notes`, `max_midi`) or the work cap was hit: the tail is missing
    pub truncated: bool,
}

/// A window's storage and state, owned by the node's io (so it travels with the node to a worker and back)
pub(crate) struct LookStore {
    spec: LookaheadSpec,
    ahead: Vec<UpNote>,
    behind: Vec<UpNote>,
    midi: Vec<UpMidi>,
    /// The note-ons of the pass, with their origin
    pub(crate) origins: Vec<(NoteId, NoteKey)>,
    cursors: Vec<(usize, usize)>,
    active: bool,
    block_start: i64,
    generation: u32,
    lap: u32,
    truncated: bool,
    /// Bumped when this node's items or the tempo changed in a program swap (carried to the new program's store)
    pub(crate) local: u32,
}

impl std::fmt::Debug for LookStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookStore").field("spec", &self.spec).field("ahead", &self.ahead.len()).finish()
    }
}

impl LookStore {
    /// Allocates everything the window will ever need. `items` is how many MIDI items feed the node
    pub(crate) fn new(spec: LookaheadSpec, items: usize, pass_notes: usize) -> Self {
        let spec = spec.clamped();
        Self {
            spec,
            ahead: Vec::with_capacity(usize::from(spec.max_notes)),
            behind: Vec::with_capacity(usize::from(spec.max_notes)),
            midi: Vec::with_capacity(usize::from(spec.max_midi)),
            origins: Vec::with_capacity(pass_notes.max(64)),
            cursors: Vec::with_capacity(items.max(1)),
            active: false,
            block_start: 0,
            generation: 0,
            lap: 0,
            truncated: false,
            local: 0,
        }
    }

    pub(crate) fn spec(&self) -> LookaheadSpec {
        self.spec
    }

    /// Start of a pass: nothing is known until the fill
    pub(crate) fn begin_pass(&mut self) {
        self.origins.clear();
        self.active = false;
    }

    /// Records a note-on's origin; a full list drops it (the note then plays causally)
    pub(crate) fn origin(&mut self, id: NoteId, key: NoteKey) {
        if self.origins.len() < self.origins.capacity() {
            self.origins.push((id, key));
        }
    }

    pub(crate) fn origins(&self) -> &[(NoteId, NoteKey)] {
        &self.origins
    }

    /// The window of the pass, or `None` while stopped
    pub(crate) fn view(&self) -> Option<Upcoming<'_>> {
        self.active.then(|| Upcoming {
            block_start: self.block_start,
            behind: &self.behind,
            ahead: &self.ahead,
            midi: &self.midi,
            generation: self.generation,
            lap: self.lap,
            truncated: self.truncated,
        })
    }
}

/// Where the playhead is, for one fill
pub(crate) struct Clock<'a> {
    pub(crate) tempo: &'a TempoMap,
    /// The timeline sample of the block's first frame
    pub(crate) position: i64,
    pub(crate) loop_range: Option<(i64, i64)>,
    /// Loop wraps since the last jump
    pub(crate) lap: u32,
    /// Samples the continuous time is ahead of the timeline: laps times the loop's length
    pub(crate) shift: i64,
    /// The renderer's epoch (bumped by a jump), added to the node's own count
    pub(crate) epoch: u32,
}

/// What a fill is doing: the output lists, the budget and the loop's end
struct Fill<'s, 'a> {
    items: &'s [Arc<MidiItem>],
    cursors: &'s mut Vec<(usize, usize)>,
    clock: &'s Clock<'a>,
    /// The end of the loop the window is inside of (the timeline sample the engine releases notes at), if any
    loop_end: Option<i64>,
    visited: usize,
    truncated: bool,
}

/// Which list a segment goes to
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Ahead,
    Behind,
}

impl Fill<'_, '_> {
    /// The notes (and, ahead, the messages) that start in the timeline samples `t0..t1`, as lap `lap` of the
    /// window (`shift`: the continuous time minus the timeline). Returns `false` when the list is full
    fn segment(
        &mut self,
        t0: i64,
        t1: i64,
        (lap, shift): (u32, i64),
        part: Part,
        notes: &mut Vec<UpNote>,
        midi: &mut Vec<UpMidi>,
    ) -> bool {
        if t1 <= t0 {
            return true;
        }
        let tempo = self.clock.tempo;
        let ticks = tempo.ticks_in(t0, t1);
        self.cursors.clear();
        for it in self.items {
            let events = it.events();
            let a = events.partition_point(|e| e.tick < ticks.start);
            let b = events.partition_point(|e| e.tick < ticks.end);
            self.cursors.push((a, b));
        }
        loop {
            // The earliest next event across the items (an earlier item first on a tie)
            let mut best: Option<usize> = None;
            let mut best_tick = i64::MAX;
            for (k, &(a, b)) in self.cursors.iter().enumerate() {
                if a < b {
                    let t = self.items[k].events()[a].tick;
                    if best.is_none() || t < best_tick {
                        best = Some(k);
                        best_tick = t;
                    }
                }
            }
            let Some(k) = best else { return true };
            let item = &self.items[k];
            let ev = item.events()[self.cursors[k].0];
            self.cursors[k].0 += 1;
            self.visited += 1;
            if self.visited > MAX_VISITED {
                self.truncated = true;
                return false;
            }
            match ev.kind {
                ItemEventKind::NoteOn { n, channel, key, velocity } => {
                    if notes.len() == notes.capacity() {
                        self.truncated = true;
                        return false;
                    }
                    let start = tempo.sample_at(ev.tick);
                    let (end_tick, bend) = item.note_info(n).unwrap_or((i64::MAX, 0));
                    let mut end = if end_tick == i64::MAX { i64::MAX } else { tempo.sample_at(end_tick) };
                    if let Some(le) = self.loop_end {
                        end = end.min(le);
                    }
                    let len =
                        if end == i64::MAX { u32::MAX } else { (end - start).clamp(0, i64::from(u32::MAX - 1)) as u32 };
                    let (beat_pos, beat_len, bar_beats) = beat_of(tempo, ev.tick);
                    notes.push(UpNote {
                        origin: NoteKey { item: item.key(), n, lap },
                        start: start + shift,
                        len,
                        channel,
                        key,
                        velocity,
                        beat_pos,
                        beat_len,
                        bar_beats,
                        bend,
                    });
                }
                ItemEventKind::Midi { bytes } if part == Part::Ahead => {
                    if midi.len() < midi.capacity() {
                        midi.push(UpMidi { at: tempo.sample_at(ev.tick) + shift, bytes });
                    } else {
                        self.truncated = true;
                    }
                }
                _ => {}
            }
        }
    }
}

/// The note's place in its bar: beats from the bar's start, the beat's length in samples, beats per bar
fn beat_of(tempo: &TempoMap, tick: i64) -> (f32, u32, u8) {
    let bbt = tempo.bar_beat_tick(tick);
    let sig = tempo.time_signature_at(tick);
    let beat_ticks = sig.beat_ticks(tempo.ppq()).unwrap_or(1).max(1);
    let beat_start = tick - i64::from(bbt.tick);
    let beat_len =
        (tempo.sample_at(beat_start + beat_ticks) - tempo.sample_at(beat_start)).clamp(0, i64::from(u32::MAX));
    let pos = (bbt.beat.saturating_sub(1)) as f32 + bbt.tick as f32 / beat_ticks as f32;
    (pos, beat_len as u32, sig.numerator())
}

/// Fills `store`'s window for the pass that starts at `clock.position` from the items of its source. Bounded: at
/// most `MAX_VISITED` events and `MAX_LAPS` loop laps
pub(crate) fn fill(store: &mut LookStore, items: &[Arc<MidiItem>], clock: &Clock<'_>) {
    let rate = i64::from(clock.tempo.sample_rate());
    let ahead_samples = i64::from(store.spec.ahead_ms) * rate / 1000;
    let behind_samples = i64::from(store.spec.behind_ms) * rate / 1000;
    let LookStore { ahead, behind, midi, cursors, .. } = store;
    ahead.clear();
    behind.clear();
    midi.clear();
    let pos = clock.position;
    // The loop matters to the window only while the playhead is before its end (the engine wraps at the end)
    let lp = clock.loop_range.filter(|&(a, b)| b > a && pos < b);
    let mut fill = Fill { items, cursors, clock, loop_end: lp.map(|(_, b)| b), visited: 0, truncated: false };

    // Ahead: from the block's start; through each wrap the notes of the loop's start carry on
    let mut t = pos;
    let mut remaining = ahead_samples;
    let mut lap = clock.lap;
    let mut shift = clock.shift;
    let mut guard = 0;
    'ahead: while remaining > 0 && guard < MAX_LAPS {
        guard += 1;
        let end = match lp {
            Some((_, b)) => (t + remaining).min(b),
            None => t + remaining,
        };
        if !fill.segment(t, end, (lap, shift), Part::Ahead, ahead, midi) {
            break 'ahead;
        }
        remaining -= end - t;
        match lp {
            Some((a, b)) if remaining > 0 && end == b => {
                shift += b - a;
                lap += 1;
                t = a;
            }
            _ => break,
        }
    }
    if guard == MAX_LAPS && remaining > 0 {
        fill.truncated = true;
    }

    // Behind: the stretch before the block, going back through earlier laps of a loop
    let mut hi = pos;
    let mut remaining = behind_samples;
    let mut lap = clock.lap;
    let mut shift = clock.shift;
    let mut guard = 0;
    while remaining > 0 && guard < MAX_LAPS {
        guard += 1;
        let lo_limit = match lp {
            Some((a, _)) if lap > 0 => a,
            _ => i64::MIN,
        };
        let lo = (hi - remaining).max(lo_limit);
        // (a lap that does not start here: its own part is walked; the loop's end of the lap is `hi` of the
        // previous one)
        if !fill.segment(lo, hi, (lap, shift), Part::Behind, behind, midi) {
            break;
        }
        remaining -= hi - lo;
        match lp {
            Some((a, b)) if remaining > 0 && lap > 0 && lo == a => {
                shift -= b - a;
                lap -= 1;
                hi = b;
            }
            _ => break,
        }
    }
    let truncated = fill.truncated;
    // (merged per segment in time order; equal starts get the key order)
    let order = |x: &UpNote, y: &UpNote| (x.start, x.key, x.origin).cmp(&(y.start, y.key, y.origin));
    ahead.sort_unstable_by(order);
    behind.sort_unstable_by(order);
    midi.sort_unstable_by_key(|m| m.at);
    store.active = true;
    store.block_start = pos + clock.shift;
    store.generation = clock.epoch.wrapping_add(store.local);
    store.lap = clock.lap;
    store.truncated = truncated;
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    #[test]
    fn the_spec_is_kept_inside_its_bounds() {
        let s = LookaheadSpec { ahead_ms: 1_000_000, behind_ms: 1_000_000, max_notes: 0, max_midi: u16::MAX }.clamped();
        assert_eq!((s.ahead_ms, s.behind_ms, s.max_notes, s.max_midi), (MAX_AHEAD_MS, MAX_BEHIND_MS, 1, MAX_WINDOW));
    }
}
