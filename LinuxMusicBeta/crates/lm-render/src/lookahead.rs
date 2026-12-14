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
    /// Messages of the items in the behind stretch and the ahead one, by time (`at < block_start`: already past)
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
    /// The messages of the behind part and of the ahead part, in one list, by time once filled
    midi: Vec<UpMidi>,
    /// The note-ons of the pass, with their origin, by note id (sorted by the renderer at the end of the item events)
    pub(crate) origins: Vec<(NoteId, NoteKey)>,
    cursors: Vec<(usize, usize)>,
    active: bool,
    block_start: i64,
    /// Set by the renderer: one value per jump of the music (a seek, a stop and play, an edit, a loop change). Drawn
    /// from the renderer's single counter, so it never repeats for this node (see `Renderer::fill_lookahead`)
    pub(crate) generation: u32,
    lap: u32,
    truncated: bool,
}

impl std::fmt::Debug for LookStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookStore").field("spec", &self.spec).field("ahead", &self.ahead.len()).finish()
    }
}

impl LookStore {
    /// Allocates everything the window will ever need. `items` is how many MIDI items feed the node. The MIDI list
    /// holds up to `max_midi` messages of each part (the behind one and the ahead one)
    pub(crate) fn new(spec: LookaheadSpec, items: usize, pass_notes: usize) -> Self {
        let spec = spec.clamped();
        Self {
            spec,
            ahead: Vec::with_capacity(usize::from(spec.max_notes)),
            behind: Vec::with_capacity(usize::from(spec.max_notes)),
            midi: Vec::with_capacity(2 * usize::from(spec.max_midi)),
            origins: Vec::with_capacity(pass_notes.max(64)),
            cursors: Vec::with_capacity(items.max(1)),
            active: false,
            block_start: 0,
            generation: 0,
            lap: 0,
            truncated: false,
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

    /// Puts the pass's origins in note-id order, so a consumer can look one up by binary search. Note ids grow
    /// within a pass, so this is a no-op in practice; it is kept so the order is a guarantee, not an accident
    pub(crate) fn sort_origins(&mut self) {
        self.origins.sort_unstable_by_key(|(id, _)| id.0);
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
}

/// One part of the window (the ahead notes or the behind notes) and its limits
struct Part<'a> {
    notes: &'a mut Vec<UpNote>,
    note_cap: usize,
    midi: &'a mut Vec<UpMidi>,
    midi_cap: usize,
    /// Messages this part has taken from `midi`
    midi_used: usize,
}

/// What a fill is doing: the items, the budget and the loop's end
struct Fill<'s, 'a> {
    items: &'s [Arc<MidiItem>],
    cursors: &'s mut Vec<(usize, usize)>,
    clock: &'s Clock<'a>,
    /// The end of the loop the window is inside of (the timeline sample the engine releases notes at), if any
    loop_end: Option<i64>,
    visited: usize,
    truncated: bool,
}

/// The lap counter and the continuous-time shift after one more loop wrap. Both saturate: a loop of at least 50 ms
/// takes years of playing to reach them, and a saturated lap only merges the dice of the laps past the bound
pub(crate) fn next_lap(lap: u32, shift: i64, loop_len: i64) -> (u32, i64) {
    (lap.saturating_add(1), shift.saturating_add(loop_len))
}

/// The lap counter and the shift going back one wrap (the behind window walks through the laps before the block)
pub(crate) fn previous_lap(lap: u32, shift: i64, loop_len: i64) -> (u32, i64) {
    (lap.saturating_sub(1), shift.saturating_sub(loop_len))
}

impl Fill<'_, '_> {
    /// The notes that start in the timeline samples `t0..t1`, as lap `lap` of the window (`shift`: the continuous
    /// time minus the timeline). `rev` walks from the latest event back: the behind part does, so a list that fills
    /// keeps the latest notes and the messages nearest the block. Returns `false` when a list is full
    fn segment(&mut self, t0: i64, t1: i64, (lap, shift): (u32, i64), rev: bool, part: &mut Part<'_>) -> bool {
        if t1 <= t0 {
            return true;
        }
        let tempo = self.clock.tempo;
        let ticks = tempo.ticks_in(t0, t1);
        let items = self.items;
        self.cursors.clear();
        for it in items {
            let events = it.events();
            let a = events.partition_point(|e| e.tick < ticks.start);
            let b = events.partition_point(|e| e.tick < ticks.end);
            self.cursors.push((a, b));
        }
        loop {
            // The next event across the items (in time order, or the latest first when `rev`); an earlier item first
            // on a tie
            let mut best: Option<(usize, usize)> = None;
            let mut best_tick = 0i64;
            for (k, &(a, b)) in self.cursors.iter().enumerate() {
                if a >= b {
                    continue;
                }
                let idx = if rev { b - 1 } else { a };
                let t = items[k].events()[idx].tick;
                let better = match best {
                    None => true,
                    Some(_) if rev => t > best_tick,
                    Some(_) => t < best_tick,
                };
                if better {
                    best = Some((k, idx));
                    best_tick = t;
                }
            }
            let Some((k, idx)) = best else { return true };
            if rev {
                self.cursors[k].1 -= 1;
            } else {
                self.cursors[k].0 += 1;
            }
            let item = &items[k];
            let ev = item.events()[idx];
            self.visited += 1;
            if self.visited > MAX_VISITED {
                self.truncated = true;
                return false;
            }
            match ev.kind {
                ItemEventKind::NoteOn { n, channel, key, velocity } => {
                    if part.notes.len() >= part.note_cap {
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
                    part.notes.push(UpNote {
                        origin: NoteKey { item: item.key(), n, lap },
                        start: start.saturating_add(shift),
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
                ItemEventKind::Midi { bytes } => {
                    if part.midi_used < part.midi_cap {
                        part.midi_used += 1;
                        part.midi.push(UpMidi { at: tempo.sample_at(ev.tick).saturating_add(shift), bytes });
                    } else {
                        // (the nearest messages are kept: the behind part walks back from the block, the ahead one
                        // forward; the rest of the part is missing, and flagged)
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
/// most `MAX_VISITED` events and `MAX_LAPS` loop laps. The generation is not touched here (the renderer owns it)
pub(crate) fn fill(store: &mut LookStore, items: &[Arc<MidiItem>], clock: &Clock<'_>) {
    let rate = i64::from(clock.tempo.sample_rate());
    let spec = store.spec;
    let ahead_samples = i64::from(spec.ahead_ms) * rate / 1000;
    let behind_samples = i64::from(spec.behind_ms) * rate / 1000;
    let note_cap = usize::from(spec.max_notes);
    let midi_cap = usize::from(spec.max_midi);
    let LookStore { ahead, behind, midi, cursors, .. } = store;
    ahead.clear();
    behind.clear();
    midi.clear();
    let pos = clock.position;
    // The loop matters to the window only while the playhead is before its end (the engine wraps at the end)
    let lp = clock.loop_range.filter(|&(a, b)| b > a && pos < b);
    let mut fill = Fill { items, cursors, clock, loop_end: lp.map(|(_, b)| b), visited: 0, truncated: false };

    // Ahead: from the block's start; through each wrap the notes of the loop's start carry on
    {
        let mut part = Part { notes: &mut *ahead, note_cap, midi: &mut *midi, midi_cap, midi_used: 0 };
        let mut t = pos;
        let mut remaining = ahead_samples;
        let (mut lap, mut shift) = (clock.lap, clock.shift);
        let mut guard = 0;
        while remaining > 0 && guard < MAX_LAPS {
            guard += 1;
            let end = match lp {
                Some((_, b)) => (t + remaining).min(b),
                None => t + remaining,
            };
            if !fill.segment(t, end, (lap, shift), false, &mut part) {
                break;
            }
            remaining -= end - t;
            match lp {
                Some((a, b)) if remaining > 0 && end == b => {
                    (lap, shift) = next_lap(lap, shift, b - a);
                    t = a;
                }
                _ => break,
            }
        }
        if guard == MAX_LAPS && remaining > 0 {
            fill.truncated = true;
        }
    }

    // Behind: the stretch before the block, going back through earlier laps of a loop. Walked latest first, so the
    // notes that do not fit are the oldest
    {
        let mut part = Part { notes: &mut *behind, note_cap, midi: &mut *midi, midi_cap, midi_used: 0 };
        let mut hi = pos;
        let mut remaining = behind_samples;
        let (mut lap, mut shift) = (clock.lap, clock.shift);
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
            if !fill.segment(lo, hi, (lap, shift), true, &mut part) {
                break;
            }
            remaining -= hi - lo;
            match lp {
                Some((a, b)) if remaining > 0 && lap > 0 && lo == a => {
                    (lap, shift) = previous_lap(lap, shift, b - a);
                    hi = b;
                }
                _ => break,
            }
        }
    }
    let truncated = fill.truncated;
    // (the lists are sorted for consumers: by start then key, the messages by time)
    let order = |x: &UpNote, y: &UpNote| (x.start, x.key, x.origin).cmp(&(y.start, y.key, y.origin));
    ahead.sort_unstable_by(order);
    behind.sort_unstable_by(order);
    midi.sort_unstable_by_key(|m| m.at);
    store.active = true;
    store.block_start = pos.saturating_add(clock.shift);
    store.lap = clock.lap;
    store.truncated = truncated;
}

/// The renderer's loops are at least 50 ms (`render.program.loop_too_short`): the largest window then crosses 80 laps,
/// inside `MAX_LAPS`, so the bound only cuts a window over a shorter loop (which the program refuses; the fill is
/// bounded anyway)
const _: () = assert!(MAX_AHEAD_MS / 50 < MAX_LAPS);

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use crate::ItemEvent;
    use lm_time::{Bpm, Ppq, TimeSignature};

    #[test]
    fn the_spec_is_kept_inside_its_bounds() {
        let s = LookaheadSpec { ahead_ms: 1_000_000, behind_ms: 1_000_000, max_notes: 0, max_midi: u16::MAX }.clamped();
        assert_eq!((s.ahead_ms, s.behind_ms, s.max_notes, s.max_midi), (MAX_AHEAD_MS, MAX_BEHIND_MS, 1, MAX_WINDOW));
    }

    #[test]
    fn the_lap_counter_and_the_shift_saturate_at_both_ends() {
        assert_eq!(next_lap(u32::MAX, i64::MAX - 5, 10), (u32::MAX, i64::MAX));
        assert_eq!(next_lap(3, 100, 48_000), (4, 48_100));
        assert_eq!(previous_lap(0, i64::MIN + 5, 10), (0, i64::MIN));
        assert_eq!(previous_lap(4, 48_100, 48_000), (3, 100));
    }

    #[test]
    fn a_window_over_a_loop_of_one_sample_stops_at_max_laps_and_says_so() {
        // (the program refuses a loop this short; the fill is bounded all the same)
        let tempo =
            TempoMap::constant(48_000, Ppq::DEFAULT, Bpm::from_integer(120).expect("bpm"), TimeSignature::COMMON)
                .expect("map");
        let note = |events: Vec<ItemEvent>| Arc::new(MidiItem::new(5, events).expect("item"));
        let item = note(vec![
            ItemEvent { tick: 0, kind: ItemEventKind::NoteOn { n: 0, channel: 0, key: 60, velocity: 0.5 } },
            ItemEvent { tick: 1, kind: ItemEventKind::NoteOff { n: 0 } },
        ]);
        let spec = LookaheadSpec { ahead_ms: MAX_AHEAD_MS, behind_ms: 0, max_notes: 512, max_midi: 8 };
        let mut store = LookStore::new(spec, 1, 64);
        let clock = Clock { tempo: &tempo, position: 0, loop_range: Some((0, 48)), lap: 0, shift: 0 };
        fill(&mut store, &[item], &clock);
        let w = store.view().expect("a window");
        assert_eq!(w.ahead.len(), MAX_LAPS as usize);
        assert!(w.truncated);
        assert_eq!(w.ahead.last().map(|u| (u.origin.lap, u.start)), Some((MAX_LAPS - 1, i64::from(MAX_LAPS - 1) * 48)));
    }
}
