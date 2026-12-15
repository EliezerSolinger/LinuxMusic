//! The engine's lookahead (docs/lm-performer-architecture.md 5): an instrument that asks for it (see
//! [`crate::Processor::lookahead`]) sees, with each block, the notes the track's MIDI items will play in the next
//! stretch of time and the ones that started just before the block. The renderer fills the window per block from
//! the items and the tempo map, into storage sized once from the [`LookaheadSpec`] when the program is built: no
//! allocation on the audio side, and the work of a block is bounded ([`LookaheadSpec::work_cap`] events at most).
//!
//! # Incremental window
//!
//! The ahead window of one block overlaps the next one's almost wholly, so a fill that finds the previous one's
//! window still valid (the same music: same generation, items, tempo and loop; the playhead moved forward by no more
//! than the ahead stretch) only moves what passed from the ahead list to the behind one, drops what left the behind
//! stretch and walks the events of the stretch that entered. Its result is the same, element for element, as a
//! rebuild from scratch (the lists are sorted by a total order, so there is one right answer). Anything the
//! incremental path cannot do exactly (a list that would overflow its cap, the work cap, a jump) is a rebuild.
//!
//! # Limits are explicit
//!
//! Nothing is cut silently. What a window cannot hold is flagged in [`Upcoming::cut`] (which limit: notes, messages,
//! work, laps), the note-ons of the pass whose origin did not fit are counted in [`Upcoming::origins_lost`], and the
//! engine reports the first of either per window generation as `Telemetry::LookaheadTruncated`. The limits come from
//! the spec: `max_notes` bounds each list of notes and the origins of a pass (the window's notes of a pass are the
//! first ones of the ahead list, so an origin list of `max_notes` holds them all); `max_midi` bounds each part of the
//! messages; the work cap grows with both ([`LookaheadSpec::work_cap`]).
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

/// The least events one fill may look at, whatever the spec (bounded work per block: a pathological item cannot stall
/// the audio thread). It is the fixed bound the window had before the limits came from the spec
const MIN_WORK: usize = 32_768;
/// The most loop laps one window crosses (a loop is at least 50 ms and the window at most 4 s)
const MAX_LAPS: u32 = 96;
/// The largest ahead window, in milliseconds
pub const MAX_AHEAD_MS: u32 = 4_000;
/// The largest behind window, in milliseconds
pub const MAX_BEHIND_MS: u32 = 8_000;
/// The most notes or MIDI messages one window holds, whatever the spec asks
pub const MAX_WINDOW: u16 = 4_096;

/// The notes of the behind stretch a performer replays a seek from: it rebuilds its state from the last reset point
/// with at most this many notes (lm-performer's `MAX_BEHIND`). A spec that asks for the behind stretch must hold at
/// least this many notes in it (`max_notes`), or the replay starts later than the performer wants;
/// [`LookaheadSpec::DEFAULT`] does (checked below).
///
/// The behind list is **the notes of the last `behind_ms`, and, when those are fewer than `min(REPLAY_NOTES,
/// max_notes)`, the notes before them as far back as that count, stopping at the last reset point**: a gap of
/// [`REPLAY_REST_MS`] or more between a note's end and the start of the note after it, or the start of the current loop
/// lap (the start of the score is the end of what there is). A spec with `behind_ms == 0` asks for no behind stretch
/// and gets none. The reach is bounded by the work cap ([`LookaheadSpec::work_cap`])
pub const REPLAY_NOTES: u16 = 128;

/// The rest that starts a phrase for the performer's replay (lm-performer's `REST_MS`), ms
pub const REPLAY_REST_MS: i64 = 2_000;

const _: () = assert!(LookaheadSpec::DEFAULT.max_notes >= REPLAY_NOTES);

/// What an instrument asks the engine to show it (read once when the processor is built, like `latency`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookaheadSpec {
    /// How far ahead of the block's start the window reaches
    pub ahead_ms: u32,
    /// How far behind the block's start notes that began are kept
    pub behind_ms: u32,
    /// Notes the ahead window holds (and the behind one, and the origins of a pass): more than that are cut and
    /// `truncated` is set
    pub max_notes: u16,
    /// MIDI messages (controllers, keyswitches) the window holds
    pub max_midi: u16,
}

impl LookaheadSpec {
    /// 1.5 s ahead, 2 s behind, 256 notes, 64 messages
    pub const DEFAULT: LookaheadSpec =
        LookaheadSpec { ahead_ms: 1_500, behind_ms: 2_000, max_notes: 256, max_midi: 64 };

    /// The most events one fill looks at. Each of the two lists of notes (ahead and behind) holds `max_notes` notes
    /// and each note is an on and an off, and each of the two parts of messages holds `max_midi`: that is
    /// `4 * max_notes + 2 * max_midi` events a full window needs; the cap is twice that for the events of other kinds
    /// and the ones past a full list (which are still walked), never under [`MIN_WORK`]
    pub fn work_cap(&self) -> usize {
        (8 * usize::from(self.max_notes) + 4 * usize::from(self.max_midi)).max(MIN_WORK)
    }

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

/// `Upcoming::cut` bit: a list of notes was full (`max_notes`)
pub const CUT_NOTES: u8 = 1;
/// `Upcoming::cut` bit: a part of the messages was full (`max_midi`)
pub const CUT_MIDI: u8 = 2;
/// `Upcoming::cut` bit: the work cap of the fill was reached (`LookaheadSpec::work_cap`)
pub const CUT_WORK: u8 = 4;
/// `Upcoming::cut` bit: the ahead window crossed more loop laps than the fill walks
pub const CUT_LAPS: u8 = 8;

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
    /// Something did not fit (`max_notes`, `max_midi`) or the work cap was hit: the tail is missing. It is
    /// `cut != 0`
    pub truncated: bool,
    /// Which limits cut the window: the `CUT_*` bits (0: nothing is missing)
    pub cut: u8,
    /// Note-ons of this pass whose origin did not fit in the origin list (`max_notes`): they play without it, as
    /// if the window had not been there for them
    pub origins_lost: u32,
}

/// A window's storage and state, owned by the node's io (so it travels with the node to a worker and back)
pub(crate) struct LookStore {
    spec: LookaheadSpec,
    ahead: Vec<UpNote>,
    behind: Vec<UpNote>,
    /// The candidates of one chunk of the walk behind the time stretch (see [`REPLAY_NOTES`])
    ext: Vec<UpNote>,
    /// The messages of the behind part and of the ahead part, in one list, by time once filled
    midi: Vec<UpMidi>,
    /// The note-ons of the pass, with their origin, by note id (sorted by the renderer at the end of the item events)
    pub(crate) origins: Vec<(NoteId, NoteKey)>,
    cursors: Vec<(usize, usize)>,
    /// What the last fill left valid for the next one to move forward from
    cache: Option<Cache>,
    /// Fills that moved the last window forward instead of rebuilding (a diagnostic, for the tests and the benches)
    #[cfg(test)]
    pub(crate) advances: u64,
    /// The generation a truncation was last reported for
    reported: Option<u32>,
    origins_lost: u32,
    active: bool,
    block_start: i64,
    /// Set by the renderer: one value per jump of the music (a seek, a stop and play, an edit, a loop change). Drawn
    /// from the renderer's single counter, so it never repeats for this node (see `Renderer::fill_lookahead`)
    pub(crate) generation: u32,
    lap: u32,
    cut: u8,
}

/// What the next fill needs to know about the window it moves forward from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cache {
    /// The music the window shows: the items, the tempo and the sample rate (see [`signature`])
    signature: u64,
    generation: u32,
    /// The loop that applied to it (`None` after the playhead passed its end)
    loop_range: Option<(i64, i64)>,
    /// The continuous time of its block's first frame
    start: i64,
    /// Nothing older than the behind list's oldest note can join it: it holds `REPLAY_NOTES`, or a reset point (a rest,
    /// the lap's start) or the start of the score ends it. Only then can it move forward without a walk back
    closed: bool,
}

impl std::fmt::Debug for LookStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookStore").field("spec", &self.spec).field("ahead", &self.ahead.len()).finish()
    }
}

impl LookStore {
    /// Allocates everything the window will ever need. `items` is how many MIDI items feed the node. The MIDI list
    /// holds up to `max_midi` messages of each part (the behind one and the ahead one)
    pub(crate) fn new(spec: LookaheadSpec, items: usize) -> Self {
        let spec = spec.clamped();
        Self {
            spec,
            ahead: Vec::with_capacity(usize::from(spec.max_notes)),
            behind: Vec::with_capacity(usize::from(spec.max_notes)),
            ext: Vec::with_capacity(usize::from(spec.max_notes)),
            midi: Vec::with_capacity(2 * usize::from(spec.max_midi)),
            origins: Vec::with_capacity(usize::from(spec.max_notes).max(64)),
            cursors: Vec::with_capacity(items.max(1)),
            cache: None,
            #[cfg(test)]
            advances: 0,
            reported: None,
            origins_lost: 0,
            active: false,
            block_start: 0,
            generation: 0,
            lap: 0,
            cut: 0,
        }
    }

    pub(crate) fn spec(&self) -> LookaheadSpec {
        self.spec
    }

    /// Start of a pass: nothing is known until the fill
    pub(crate) fn begin_pass(&mut self) {
        self.origins.clear();
        self.origins_lost = 0;
        self.active = false;
    }

    /// Records a note-on's origin; a full list drops it (the note then plays causally) and counts it
    /// ([`Upcoming::origins_lost`])
    pub(crate) fn origin(&mut self, id: NoteId, key: NoteKey) {
        if self.origins.len() < self.origins.capacity() {
            self.origins.push((id, key));
        } else {
            self.origins_lost = self.origins_lost.saturating_add(1);
        }
    }

    /// What to report about this pass's window, once per generation: the `CUT_*` bits and the origins lost. `None`
    /// when nothing is missing or this generation was reported. Call [`LookStore::reported`] once it was sent
    pub(crate) fn pending_report(&self) -> Option<(u8, u32)> {
        let missing = self.active && (self.cut != 0 || self.origins_lost > 0);
        (missing && self.reported != Some(self.generation)).then_some((self.cut, self.origins_lost))
    }

    /// The report of the current generation went out
    pub(crate) fn mark_reported(&mut self) {
        self.reported = Some(self.generation);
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
            truncated: self.cut != 0,
            cut: self.cut,
            origins_lost: self.origins_lost,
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
    /// Whether the part takes messages (the notes behind the time stretch do not)
    wants_midi: bool,
}

/// What a fill is doing: the items, the budget and the loop's end
struct Fill<'s, 'a> {
    items: &'s [Arc<MidiItem>],
    cursors: &'s mut Vec<(usize, usize)>,
    clock: &'s Clock<'a>,
    /// The end of the loop the window is inside of (the timeline sample the engine releases notes at), if any
    loop_end: Option<i64>,
    visited: usize,
    /// The work cap ([`LookaheadSpec::work_cap`])
    visit_cap: usize,
    /// The `CUT_*` bits of what did not fit
    cut: u8,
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
            if self.visited > self.visit_cap {
                self.cut |= CUT_WORK;
                return false;
            }
            match ev.kind {
                ItemEventKind::NoteOn { n, channel, key, velocity } => {
                    if part.notes.len() >= part.note_cap {
                        self.cut |= CUT_NOTES;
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
                    // (the capacity check is the guard that a list never grows: the parts hold `midi_cap` each, so it
                    // only matters when an incremental fill finds the lists fuller than a rebuild would make them)
                    if !part.wants_midi {
                    } else if part.midi_used < part.midi_cap && part.midi.len() < part.midi.capacity() {
                        part.midi_used += 1;
                        part.midi.push(UpMidi { at: tempo.sample_at(ev.tick).saturating_add(shift), bytes });
                    } else {
                        // (the nearest messages are kept: the behind part walks back from the block, the ahead one
                        // forward; the rest of the part is missing, and flagged)
                        self.cut |= CUT_MIDI;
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

/// The order of the notes of a list: by start, then key, then origin (a total order: no two notes tie)
fn note_order(x: &UpNote, y: &UpNote) -> std::cmp::Ordering {
    (x.start, x.key, x.origin).cmp(&(y.start, y.key, y.origin))
}

/// The order of the messages of the list: by time, then bytes (a total order, so a window built by moving forward and
/// one built from scratch are the same list)
fn midi_order(x: &UpMidi, y: &UpMidi) -> std::cmp::Ordering {
    (x.at, x.bytes).cmp(&(y.at, y.bytes))
}

/// What identifies the music a window shows: the items (by address), the tempo map's and the rate
fn signature(items: &[Arc<MidiItem>], clock: &Clock<'_>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |x: u64| h = (h ^ x).wrapping_mul(0x0100_0000_01b3);
    mix(items.len() as u64);
    for it in items {
        mix(Arc::as_ptr(it) as usize as u64);
    }
    mix(std::ptr::from_ref(clock.tempo) as usize as u64);
    mix(u64::from(clock.tempo.sample_rate()));
    h
}

/// Walks the ahead stretch: `ahead_samples` of continuous time from the block's start, through the loop's wraps, taking
/// only the part from `skip` samples in (0: all of it). Returns `false` when a list or the work cap stopped it
fn walk_ahead(
    fill: &mut Fill<'_, '_>,
    part: &mut Part<'_>,
    lp: Option<(i64, i64)>,
    ahead_samples: i64,
    skip: i64,
) -> bool {
    let clock = fill.clock;
    let mut t = clock.position;
    let mut remaining = ahead_samples;
    let (mut lap, mut shift) = (clock.lap, clock.shift);
    let mut guard = 0;
    while remaining > 0 && guard < MAX_LAPS {
        guard += 1;
        let end = match lp {
            Some((_, b)) => (t + remaining).min(b),
            None => t + remaining,
        };
        // (the samples of the stretch already passed when this lap begins)
        let walked = ahead_samples - remaining;
        let from = t + (skip - walked).max(0);
        if from < end && !fill.segment(from, end, (lap, shift), false, part) {
            return false;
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
        fill.cut |= CUT_LAPS;
        return false;
    }
    true
}

/// Fills `store`'s window for the pass that starts at `clock.position` from the items of its source: by moving the
/// last window forward when it is still valid, else from scratch. Bounded: at most [`LookaheadSpec::work_cap`] events
/// and `MAX_LAPS` loop laps. The generation is not touched here (the renderer owns it)
pub(crate) fn fill(store: &mut LookStore, items: &[Arc<MidiItem>], clock: &Clock<'_>) {
    let rate = i64::from(clock.tempo.sample_rate());
    let ahead_samples = i64::from(store.spec.ahead_ms) * rate / 1000;
    let behind_samples = i64::from(store.spec.behind_ms) * rate / 1000;
    let start = clock.position.saturating_add(clock.shift);
    // The loop matters to the window only while the playhead is before its end (the engine wraps at the end)
    let lp = clock.loop_range.filter(|&(a, b)| b > a && clock.position < b);
    let mut now = Cache {
        signature: signature(items, clock),
        generation: store.generation,
        loop_range: lp,
        start,
        closed: false,
    };
    let (cut, closed) = match advance(store, items, clock, &now, ahead_samples, behind_samples) {
        Some(done) => {
            #[cfg(test)]
            {
                store.advances += 1;
            }
            done
        }
        None => rebuild(store, items, clock, lp, ahead_samples, behind_samples),
    };
    now.closed = closed;
    store.cache = (cut == 0).then_some(now);
    store.active = true;
    store.block_start = start;
    store.lap = clock.lap;
    store.cut = cut;
}

/// Moves the last window forward to the block at `now`. `None` when it cannot do so exactly (the last window is not of
/// this music, the playhead jumped or moved further than the ahead stretch, or a list or the work cap would cut): the
/// caller rebuilds. The lists are left in any state then (a rebuild clears them)
fn advance(
    store: &mut LookStore,
    items: &[Arc<MidiItem>],
    clock: &Clock<'_>,
    now: &Cache,
    ahead_samples: i64,
    behind_samples: i64,
) -> Option<(u8, bool)> {
    let last = store.cache?;
    let delta = now.start.checked_sub(last.start)?;
    if last.signature != now.signature
        || last.generation != now.generation
        || last.loop_range != now.loop_range
        || !(0..=ahead_samples).contains(&delta)
    {
        return None;
    }
    let spec = store.spec;
    let (note_cap, midi_cap) = (usize::from(spec.max_notes), usize::from(spec.max_midi));
    let LookStore { ahead, behind, midi, cursors, .. } = store;
    let cont = now.start;
    // What passed the block's start goes from the ahead list to the end of the behind one (in order: it is all later
    // than what the behind list holds)
    let moved = ahead.partition_point(|u| u.start < cont);
    if behind.len() + moved > note_cap {
        return None;
    }
    behind.extend_from_slice(&ahead[..moved]);
    ahead.drain(..moved);
    // What left the behind list goes: the notes of the time stretch stay, the ones before it only while the replay
    // rule keeps them (see `REPLAY_NOTES`; the same rule the rebuild applies)
    let floor = cont.saturating_sub(behind_samples);
    let replay = replay_notes(spec);
    let lap_start = lap_start(now.loop_range, clock);
    let (mut count, mut next, mut keep_from, mut rejected) = (0usize, cont, 0usize, false);
    for k in (0..behind.len()).rev() {
        let u = &behind[k];
        if u.start >= floor || (replay > 0 && count < replay && u.start >= lap_start && next - u.end() < rest(clock)) {
            count += 1;
            next = u.start;
        } else {
            (keep_from, rejected) = (k + 1, true);
            break;
        }
    }
    behind.drain(..keep_from);
    if !rejected && count < replay && !last.closed {
        // (an older note might still belong: only a walk back can tell)
        return None;
    }
    let closed = last.closed || rejected || count >= replay;
    midi.drain(..midi.partition_point(|m| m.at < floor));
    let ahead_midi = midi.len() - midi.partition_point(|m| m.at < cont);
    if midi.len() - ahead_midi > midi_cap {
        return None;
    }
    // What entered the ahead stretch: the last `delta` samples of it
    if delta > 0 {
        let (notes_before, midi_before) = (ahead.len(), midi.len());
        let lp = now.loop_range;
        let mut fill = Fill {
            items,
            cursors,
            clock,
            loop_end: lp.map(|(_, b)| b),
            visited: 0,
            visit_cap: spec.work_cap(),
            cut: 0,
        };
        let mut part =
            Part { notes: &mut *ahead, note_cap, midi: &mut *midi, midi_cap, midi_used: ahead_midi, wants_midi: true };
        if !walk_ahead(&mut fill, &mut part, lp, ahead_samples, ahead_samples - delta) || fill.cut != 0 {
            return None;
        }
        // (all later than what the lists hold: sorting the new tail sorts the list)
        ahead[notes_before..].sort_unstable_by(note_order);
        midi[midi_before..].sort_unstable_by(midi_order);
    }
    Some((0, closed))
}

/// How many notes the behind list is to hold at least (0: the spec asks for no behind stretch)
fn replay_notes(spec: LookaheadSpec) -> usize {
    if spec.behind_ms == 0 { 0 } else { usize::from(spec.max_notes.min(REPLAY_NOTES)) }
}

/// The rest that ends a phrase, in samples
fn rest(clock: &Clock<'_>) -> i64 {
    REPLAY_REST_MS * i64::from(clock.tempo.sample_rate()) / 1000
}

/// The continuous time of the current lap's start: nothing before it is replayed (`i64::MIN` outside a loop's laps)
fn lap_start(lp: Option<(i64, i64)>, clock: &Clock<'_>) -> i64 {
    match lp {
        Some((a, _)) if clock.lap > 0 => a.saturating_add(clock.shift),
        _ => i64::MIN,
    }
}

/// Builds the window of the block at `clock.position` from scratch. Returns the `CUT_*` bits
fn rebuild(
    store: &mut LookStore,
    items: &[Arc<MidiItem>],
    clock: &Clock<'_>,
    lp: Option<(i64, i64)>,
    ahead_samples: i64,
    behind_samples: i64,
) -> (u8, bool) {
    let spec = store.spec;
    let note_cap = usize::from(spec.max_notes);
    let midi_cap = usize::from(spec.max_midi);
    let LookStore { ahead, behind, ext, midi, cursors, .. } = store;
    ahead.clear();
    behind.clear();
    midi.clear();
    let pos = clock.position;
    let mut fill =
        Fill { items, cursors, clock, loop_end: lp.map(|(_, b)| b), visited: 0, visit_cap: spec.work_cap(), cut: 0 };

    // Ahead: from the block's start; through each wrap the notes of the loop's start carry on
    {
        let mut part =
            Part { notes: &mut *ahead, note_cap, midi: &mut *midi, midi_cap, midi_used: 0, wants_midi: true };
        walk_ahead(&mut fill, &mut part, lp, ahead_samples, 0);
    }

    // Behind: the stretch before the block, going back through earlier laps of a loop. Walked latest first, so the
    // notes that do not fit are the oldest
    {
        let mut part =
            Part { notes: &mut *behind, note_cap, midi: &mut *midi, midi_cap, midi_used: 0, wants_midi: true };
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
    let replay = replay_notes(spec);
    let mut closed = behind.len() >= replay;
    let lap_start = lap_start(lp, clock);
    let floor = pos.saturating_add(clock.shift).saturating_sub(behind_samples);
    if replay > 0 && !closed && fill.cut == 0 && lap_start < floor {
        closed = extend_behind(&mut fill, behind, ext, midi, floor, replay, lap_start);
    }
    let cut = fill.cut;
    // (the lists are sorted for consumers by their total orders)
    ahead.sort_unstable_by(note_order);
    behind.sort_unstable_by(note_order);
    midi.sort_unstable_by(midi_order);
    (cut, closed)
}

/// The notes before the time stretch of the behind list, from `floor` (continuous time) back, in chunks of a second,
/// while the list holds fewer than `replay` notes and no reset point comes: a note is taken if its end is less than
/// [`REPLAY_REST_MS`] before the start of the one taken before it (the oldest of the time stretch, or the block's
/// start for the first), and not before `lap_start`. Returns whether the list is closed: nothing older can join
fn extend_behind(
    fill: &mut Fill<'_, '_>,
    behind: &mut Vec<UpNote>,
    ext: &mut Vec<UpNote>,
    midi: &mut Vec<UpMidi>,
    floor: i64,
    replay: usize,
    lap_start: i64,
) -> bool {
    let clock = fill.clock;
    let rest = rest(clock);
    let chunk = i64::from(clock.tempo.sample_rate());
    let shift = clock.shift;
    // The first sample any item has an event at: nothing is before it
    let first = fill.items.iter().filter_map(|it| it.events().first()).map(|e| e.tick).min();
    let first = first.map_or(i64::MAX, |t| clock.tempo.sample_at(t));
    let lower = lap_start.saturating_sub(shift).max(first.saturating_sub(1));
    // (the notes are taken in order of their start, the oldest of the time stretch is where the rest is counted from)
    let mut next = behind.iter().map(|u| u.start).min().unwrap_or(clock.position.saturating_add(shift));
    let mut hi = floor - shift;
    let note_cap = ext.capacity();
    while behind.len() < replay {
        if hi <= lower {
            return true;
        }
        let lo = (hi - chunk).max(lower);
        ext.clear();
        let before = fill.cut;
        {
            let mut part =
                Part { notes: &mut *ext, note_cap, midi: &mut *midi, midi_cap: 0, midi_used: 0, wants_midi: false };
            let ok = fill.segment(lo, hi, (clock.lap, shift), true, &mut part);
            // (a chunk with more notes than the list holds: the latest ones are all the rule can use)
            if !ok && fill.cut & CUT_NOTES != 0 && before & CUT_NOTES == 0 {
                fill.cut &= !CUT_NOTES;
            } else if !ok {
                return false;
            }
        }
        ext.sort_unstable_by(|x, y| note_order(y, x));
        for u in ext.iter() {
            if behind.len() >= replay || next - u.end() >= rest {
                return true;
            }
            behind.push(*u);
            next = u.start;
        }
        hi = lo;
    }
    true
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
        let mut store = LookStore::new(spec, 1);
        let clock = Clock { tempo: &tempo, position: 0, loop_range: Some((0, 48)), lap: 0, shift: 0 };
        fill(&mut store, &[item], &clock);
        let w = store.view().expect("a window");
        assert_eq!(w.ahead.len(), MAX_LAPS as usize);
        assert!(w.truncated && w.cut & CUT_LAPS != 0);
        assert_eq!(w.ahead.last().map(|u| (u.origin.lap, u.start)), Some((MAX_LAPS - 1, i64::from(MAX_LAPS - 1) * 48)));
    }

    // ---- the window moved forward is the window rebuilt ----

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, below: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % below
        }
    }

    /// An item of `notes` notes and `ccs` controller messages over `span` ticks
    fn random_item(rng: &mut Lcg, key: u64, notes: u32, ccs: u32, span: i64) -> Arc<MidiItem> {
        let mut events = Vec::new();
        for n in 0..notes {
            let on = rng.next(span as u64) as i64;
            let off = on + 1 + rng.next(1_500) as i64;
            let channel = rng.next(2) as u8;
            let kind = ItemEventKind::NoteOn { n, channel, key: 30 + rng.next(60) as u8, velocity: 0.5 };
            events.push(ItemEvent { tick: on, kind });
            if rng.next(8) != 0 {
                events.push(ItemEvent { tick: off, kind: ItemEventKind::NoteOff { n } });
            }
        }
        for _ in 0..ccs {
            let bytes = [0xB0, rng.next(4) as u8, rng.next(128) as u8];
            events.push(ItemEvent { tick: rng.next(span as u64) as i64, kind: ItemEventKind::Midi { bytes } });
        }
        Arc::new(MidiItem::new(key, events).expect("item"))
    }

    fn constant_tempo() -> TempoMap {
        TempoMap::constant(48_000, Ppq::DEFAULT, Bpm::from_integer(120).expect("bpm"), TimeSignature::COMMON)
            .expect("map")
    }

    fn lists(s: &LookStore) -> (Vec<UpNote>, Vec<UpNote>, Vec<UpMidi>, u8, i64, u32) {
        (s.ahead.clone(), s.behind.clone(), s.midi.clone(), s.cut, s.block_start, s.lap)
    }

    /// Plays a random transport (blocks of random size, loop wraps, seeks, edits of the items) and, at every block,
    /// compares the window the store moved forward with the one a store with no past builds from scratch
    fn random_run(seed: u64, spec: LookaheadSpec, looped: bool) -> (u64, u64) {
        let mut rng = Lcg(seed);
        let tempo = constant_tempo();
        let mut items = vec![random_item(&mut rng, 1, 60, 30, 20_000), random_item(&mut rng, 2, 40, 20, 20_000)];
        let loop_range = looped.then(|| {
            let a = 4_000 + rng.next(20_000) as i64;
            (a, a + 24_000 + rng.next(60_000) as i64)
        });
        let mut store = LookStore::new(spec, 2);
        let (mut position, mut lap, mut shift, mut generation) = (rng.next(30_000) as i64, 0u32, 0i64, 1u32);
        let mut blocks = 0u64;
        for step in 0..1_500 {
            match rng.next(120) {
                0 => {
                    // a seek
                    position = rng.next(900_000) as i64;
                    (lap, shift) = (0, 0);
                    generation += 1;
                }
                1 => {
                    // an edit
                    items[rng.next(2) as usize] = random_item(&mut rng, 3 + step, 50, 25, 20_000);
                    generation += 1;
                }
                _ => {}
            }
            store.generation = generation;
            let clock = Clock { tempo: &tempo, position, loop_range, lap, shift };
            fill(&mut store, &items, &clock);
            let mut fresh = LookStore::new(spec, 2);
            fresh.generation = generation;
            fill(&mut fresh, &items, &clock);
            assert!(lists(&store) == lists(&fresh), "seed {seed}, step {step}, position {position}");
            blocks += 1;
            // the next block
            let n = [32, 64, 100, 256, 441, 1024][rng.next(6) as usize];
            let before = position;
            position += n;
            // (the engine wraps only a playhead that comes up to the loop's end from inside the loop)
            if let Some((a, b)) = loop_range
                && before < b
                && position >= b
            {
                position = a + (position - b);
                (lap, shift) = next_lap(lap, shift, b - a);
            }
        }
        (store.advances, blocks)
    }

    #[test]
    fn a_window_moved_forward_is_the_window_rebuilt_over_random_transports() {
        let roomy = LookaheadSpec { ahead_ms: 300, behind_ms: 400, max_notes: 256, max_midi: 128 };
        let tight = LookaheadSpec { ahead_ms: 300, behind_ms: 400, max_notes: 6, max_midi: 4 };
        for seed in 1..=6 {
            for looped in [false, true] {
                let (advances, blocks) = random_run(seed, roomy, looped);
                assert!(advances * 10 > blocks * 8, "seed {seed}: only {advances} of {blocks} fills moved forward");
                // (a window that is cut is rebuilt every time, and says so identically)
                random_run(seed + 100, tight, looped);
            }
        }
    }

    #[test]
    fn a_jump_or_other_music_is_a_rebuild() {
        let mut rng = Lcg(5);
        let tempo = constant_tempo();
        let a = random_item(&mut rng, 1, 60, 10, 20_000);
        let spec = LookaheadSpec { ahead_ms: 300, behind_ms: 400, max_notes: 256, max_midi: 64 };
        let mut store = LookStore::new(spec, 1);
        store.generation = 1;
        let at = |position| Clock { tempo: &tempo, position, loop_range: None, lap: 0, shift: 0 };
        fill(&mut store, std::slice::from_ref(&a), &at(0));
        fill(&mut store, std::slice::from_ref(&a), &at(256));
        assert_eq!(store.advances, 1);
        fill(&mut store, std::slice::from_ref(&a), &at(100_000));
        assert_eq!(store.advances, 1, "a jump past the ahead stretch");
        fill(&mut store, std::slice::from_ref(&a), &at(99_000));
        assert_eq!(store.advances, 1, "backwards");
        store.generation = 2;
        fill(&mut store, std::slice::from_ref(&a), &at(99_256));
        assert_eq!(store.advances, 1, "another generation");
        let b = random_item(&mut rng, 1, 60, 10, 20_000);
        fill(&mut store, std::slice::from_ref(&b), &at(99_512));
        assert_eq!(store.advances, 1, "other items");
        fill(&mut store, std::slice::from_ref(&b), &at(99_768));
        assert_eq!(store.advances, 2);
    }

    #[test]
    fn every_limit_names_itself_in_the_cut_bits() {
        let tempo = constant_tempo();
        let clock = Clock { tempo: &tempo, position: 0, loop_range: None, lap: 0, shift: 0 };
        let mut rng = Lcg(9);
        let spec = LookaheadSpec { ahead_ms: 1_500, behind_ms: 0, max_notes: 8, max_midi: 4 };
        // notes
        let notes = random_item(&mut rng, 1, 200, 0, 1_400);
        let mut store = LookStore::new(spec, 1);
        fill(&mut store, &[notes], &clock);
        let w = store.view().expect("window");
        assert_eq!((w.cut, w.truncated), (CUT_NOTES, true));
        // messages
        let ccs = random_item(&mut rng, 2, 0, 100, 1_400);
        let mut store = LookStore::new(spec, 1);
        fill(&mut store, &[ccs], &clock);
        assert_eq!(store.view().expect("window").cut, CUT_MIDI);
        // the work cap: more events than the spec can ever need, past a full list of messages
        let flood = random_item(&mut rng, 3, 0, 40_000, 1_400);
        assert!(flood.events().len() > spec.work_cap());
        let mut store = LookStore::new(spec, 1);
        fill(&mut store, &[flood], &clock);
        assert_ne!(store.view().expect("window").cut & CUT_WORK, 0);
        // nothing is missing
        let few = random_item(&mut rng, 4, 3, 2, 1_400);
        let mut store = LookStore::new(spec, 1);
        fill(&mut store, &[few], &clock);
        let w = store.view().expect("window");
        assert_eq!((w.cut, w.truncated, w.origins_lost), (0, false, 0));
    }

    #[test]
    fn the_limits_grow_with_the_spec_and_never_fall_under_the_floor() {
        let small = LookaheadSpec { max_notes: 1, max_midi: 0, ..LookaheadSpec::DEFAULT };
        let big = LookaheadSpec { max_notes: MAX_WINDOW, max_midi: MAX_WINDOW, ..LookaheadSpec::DEFAULT };
        assert_eq!(small.work_cap(), MIN_WORK);
        assert_eq!(big.work_cap(), 12 * usize::from(MAX_WINDOW));
        assert!(big.work_cap() >= 4 * 2 * usize::from(MAX_WINDOW) + 2 * 2 * usize::from(MAX_WINDOW));
    }

    #[test]
    fn origins_that_do_not_fit_are_counted_and_the_pass_resets_the_count() {
        let spec = LookaheadSpec { max_notes: 1, ..LookaheadSpec::DEFAULT };
        let mut store = LookStore::new(spec, 1);
        let cap = store.origins.capacity();
        store.begin_pass();
        for k in 0..cap + 5 {
            store.origin(NoteId(k as u32), NoteKey { item: 1, n: k as u32, lap: 0 });
        }
        assert_eq!((store.origins().len(), store.origins_lost), (cap, 5));
        store.begin_pass();
        assert_eq!(store.origins_lost, 0);
    }

    /// CPU of a fill moving forward against one rebuilt from scratch (what every block cost before): `cargo test -p
    /// lm-render --lib fill_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn fill_cost_moving_forward_against_rebuilding() {
        let mut rng = Lcg(3);
        let tempo = constant_tempo();
        let items =
            vec![random_item(&mut rng, 1, 3_000, 1_500, 400_000), random_item(&mut rng, 2, 3_000, 1_500, 400_000)];
        let spec = LookaheadSpec { ahead_ms: 1_500, behind_ms: 2_000, max_notes: 1_024, max_midi: 512 };
        for block in [32i64, 256, 1024] {
            let mut times = [0.0f64; 2];
            for (k, rebuild_every_time) in [true, false].into_iter().enumerate() {
                let mut store = LookStore::new(spec, 2);
                store.generation = 1;
                let passes = 200_000 / block;
                let started = std::time::Instant::now();
                for i in 0..passes {
                    let clock =
                        Clock { tempo: &tempo, position: 100_000 + i * block, loop_range: None, lap: 0, shift: 0 };
                    if rebuild_every_time {
                        store.cache = None;
                    }
                    fill(&mut store, &items, &clock);
                }
                times[k] = started.elapsed().as_secs_f64() * 1e6 / passes as f64;
            }
            eprintln!(
                "block {block}: rebuild {:.2} us per fill, moving forward {:.2} us per fill ({:.1}x)",
                times[0],
                times[1],
                times[0] / times[1]
            );
        }
    }
}
