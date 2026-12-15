//! The engine's lookahead (docs/lm-performer-architecture.md 5.6): the window of upcoming notes an instrument that
//! asked for one sees, built from the track's MIDI items and the tempo map. Every render call runs under the
//! allocation trap, with the window on
#![cfg(not(loom))]

mod common;

use std::any::Any;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use common::*;
use lm_render::*;

/// The rest that ends a replayed phrase (as lm-performer's `REST_MS`)
const REPLAY_REST_MS: i64 = 2_000;
use lm_time::{Bpm, Ppq, TempoMap, TempoPoint, TimeSignature};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

// ---------------------------------------------------------------------------------------------------------------
// The spy: an instrument that writes down every window it is shown, into storage allocated up front

struct Rec {
    position: i64,
    block_start: i64,
    generation: u32,
    lap: u32,
    truncated: bool,
    cut: u8,
    origins_lost: u32,
    behind: Range<usize>,
    ahead: Range<usize>,
    midi: Range<usize>,
}

struct On {
    at: i64,
    id: NoteId,
    key: u8,
    origin: Option<NoteKey>,
}

struct Log {
    blocks: Vec<Rec>,
    notes: Vec<UpNote>,
    midis: Vec<UpMidi>,
    ons: Vec<On>,
    /// Blocks that came without a window
    windowless: usize,
    /// Blocks that came with origins although they had no window
    origins_without_window: usize,
}

impl Log {
    fn new() -> Arc<Mutex<Log>> {
        let log = Arc::new(Mutex::new(Log {
            blocks: Vec::with_capacity(20_000),
            notes: Vec::with_capacity(1_500_000),
            midis: Vec::with_capacity(100_000),
            ons: Vec::with_capacity(20_000),
            windowless: 0,
            origins_without_window: 0,
        }));
        // (some platforms allocate a mutex's lock on first use: not under the trap)
        drop(log.lock().unwrap());
        log
    }

    fn ahead(&self, r: &Rec) -> &[UpNote] {
        &self.notes[r.ahead.clone()]
    }

    fn behind(&self, r: &Rec) -> &[UpNote] {
        &self.notes[r.behind.clone()]
    }
}

struct Spy {
    log: Arc<Mutex<Log>>,
    spec: Option<LookaheadSpec>,
}

impl Processor for Spy {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let mut log = self.log.lock().unwrap();
        let log = &mut *log;
        match cx.upcoming {
            Some(u) => {
                let b = log.notes.len();
                log.notes.extend_from_slice(u.behind);
                let a = log.notes.len();
                log.notes.extend_from_slice(u.ahead);
                let m = log.midis.len();
                log.midis.extend_from_slice(u.midi);
                log.blocks.push(Rec {
                    position: cx.transport.position,
                    block_start: u.block_start,
                    generation: u.generation,
                    lap: u.lap,
                    truncated: u.truncated,
                    cut: u.cut,
                    origins_lost: u.origins_lost,
                    behind: b..a,
                    ahead: a..log.notes.len(),
                    midi: m..log.midis.len(),
                });
            }
            None => {
                log.windowless += 1;
                if !cx.origins.is_empty() {
                    log.origins_without_window += 1;
                }
            }
        }
        assert!(cx.origins.windows(2).all(|w| w[0].0.0 < w[1].0.0), "origins sorted by note id");
        for e in cx.events {
            if let EventKind::NoteOn { note, key, .. } = e.kind {
                let origin = cx.origins.iter().find(|(id, _)| *id == note).map(|(_, k)| *k);
                log.ons.push(On { at: cx.transport.position + i64::from(e.offset), id: note, key, origin });
            }
        }
    }

    fn lookahead(&self) -> Option<LookaheadSpec> {
        self.spec
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Material

/// A tiny deterministic generator (the tests must not depend on a crate for it)
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % below
    }
}

#[derive(Clone, Copy, Debug)]
struct N {
    item: u64,
    n: u32,
    on: i64,
    off: i64,
    key: u8,
    velocity: f32,
}

fn make_item(item: u64, seed: u64, count: u32, step: i64) -> (Arc<MidiItem>, Vec<N>) {
    let mut rng = Lcg(seed);
    let mut notes = Vec::new();
    let mut events = Vec::new();
    for k in 0..count {
        let on = i64::from(k) * step + rng.next(step as u64) as i64;
        let off = on + 60 + rng.next(900) as i64;
        let key = 30 + rng.next(60) as u8;
        let velocity = 0.2 + rng.next(70) as f32 / 100.0;
        events.push(ItemEvent { tick: on, kind: ItemEventKind::NoteOn { n: k, channel: 0, key, velocity } });
        events.push(ItemEvent { tick: off, kind: ItemEventKind::NoteOff { n: k } });
        notes.push(N { item, n: k, on, off, key, velocity });
    }
    (Arc::new(MidiItem::new(item, events).expect("item")), notes)
}

fn ramp_tempo() -> TempoMap {
    let bpm = |b| Bpm::from_integer(b).expect("bpm");
    TempoMap::new(
        RATE,
        Ppq::DEFAULT,
        &[
            TempoPoint::new(0, bpm(120), TimeSignature::COMMON).linear(),
            TempoPoint::new(3840, bpm(60), TimeSignature::COMMON),
            TempoPoint::new(7680, bpm(90), TimeSignature::COMMON),
        ],
    )
    .expect("map")
}

const SPEC: LookaheadSpec = LookaheadSpec { ahead_ms: 1_500, behind_ms: 2_000, max_notes: 512, max_midi: 64 };

fn program(
    generation: u64,
    items: &[Arc<MidiItem>],
    tempo: TempoMap,
    loop_range: Option<(i64, i64)>,
    look: Option<LookaheadSpec>,
) -> Box<Program> {
    let mut b = ProgramBuilder::new(ProgramGen(generation), spec(), &limits(0), tempo);
    let m = master(&mut b);
    let inst = n(1);
    b.node(NodeDesc::processor(inst, 0, 2));
    b.feed(Feed::new(inst, m, 2));
    b.midi_items(inst, items.to_vec());
    b.port(PortRoute { port: PortIndex(0), channel: None, node: inst, fixed_velocity: None });
    if let Some(s) = look {
        b.lookahead(inst, s);
    }
    b.transport(TransportSettings { loop_range, ..Default::default() });
    b.build().expect("program")
}

fn rig(
    items: &[Arc<MidiItem>],
    tempo: TempoMap,
    loop_range: Option<(i64, i64)>,
    look: Option<LookaheadSpec>,
) -> (EngineControl, Dummy, Arc<Mutex<Log>>) {
    let (mut control, dummy) = make(0);
    let log = Log::new();
    let mut i = Install::new(program(1, items, tempo, loop_range, look));
    i.add(n(1), core(Spy { log: log.clone(), spec: look }));
    install(&mut control, i);
    (control, dummy, log)
}

fn play(control: &mut EngineControl) {
    control.commands().send(Command::Play).expect("play");
}

/// What the window must hold for a block starting at `start` on a loop-less timeline: the notes by brute force
fn expect(notes: &[N], tempo: &TempoMap, from: i64, to: i64, lap: u32) -> Vec<(u64, u32, u32, i64, u32, u8, f32)> {
    let mut v: Vec<(u64, u32, u32, i64, u32, u8, f32)> = notes
        .iter()
        .filter_map(|x| {
            let s = tempo.sample_at(x.on);
            (from <= s && s < to).then(|| {
                let len = (tempo.sample_at(x.off) - s) as u32;
                (x.item, x.n, lap, s, len, x.key, x.velocity)
            })
        })
        .collect();
    v.sort_by_key(|t| (t.3, t.5, t.0, t.1));
    v
}

/// What the behind list must hold, by brute force: the notes that started in the `behind_s` before `block`, and, while
/// they are fewer than `replay`, the ones before them, each taken only if it ended less than the replay rest before the
/// start of the one taken before it (the block's start for the first when nothing is in the stretch). No loop
fn expect_behind(
    notes: &[N],
    tempo: &TempoMap,
    block: i64,
    behind_s: i64,
    replay: usize,
) -> Vec<(u64, u32, u32, i64, u32, u8, f32)> {
    let all = expect(notes, tempo, i64::MIN / 2, block, 0);
    let rest = ms(REPLAY_REST_MS);
    let (mut taken, mut next) = (Vec::new(), block);
    for t in all.iter().rev() {
        let end = t.3 + i64::from(t.4);
        if t.3 >= block - behind_s || (taken.len() < replay && next - end < rest) {
            taken.push(*t);
            next = t.3;
        } else {
            break;
        }
    }
    taken.reverse();
    taken
}

fn as_tuple(u: &UpNote) -> (u64, u32, u32, i64, u32, u8, f32) {
    (u.origin.item, u.origin.n, u.origin.lap, u.start, u.len, u.key, u.velocity)
}

fn summary(list: &[UpNote]) -> Vec<(u64, u32, u32, i64, u32, u8, f32)> {
    list.iter().map(as_tuple).collect()
}

fn ms(x: i64) -> i64 {
    x * i64::from(RATE) / 1000
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.1 the window equals the items' notes, by brute force

#[test]
fn the_window_holds_the_items_notes_in_the_stretch_for_constant_and_ramping_tempos() {
    for (name, tempo_of) in [("constant", (|| tempo(120)) as fn() -> TempoMap), ("ramp", ramp_tempo)] {
        let (a, mut notes) = make_item(7, 11, 90, 240);
        // A second item on the same track, overlapping the first
        let (b, more) = make_item(9, 5, 60, 310);
        notes.extend(more);
        let t = tempo_of();
        let (mut control, mut dummy, log) = rig(&[a, b], t.clone(), None, Some(SPEC));
        play(&mut control);
        render(&mut dummy, 6 * RATE as usize, 256);
        let log = log.lock().unwrap();
        assert!(log.blocks.len() > 100);
        assert_eq!(log.windowless, 0);
        let (ahead_s, behind_s) = (ms(1_500), ms(2_000));
        for r in &log.blocks {
            assert_eq!(r.block_start, r.position, "{name}: no loop, the timeline");
            let want = expect(&notes, &t, r.block_start, r.block_start + ahead_s, 0);
            assert_eq!(summary(log.ahead(r)), want, "{name}: ahead at {}", r.block_start);
            let want = expect_behind(&notes, &t, r.block_start, behind_s, 128);
            assert_eq!(summary(log.behind(r)), want, "{name}: behind at {}", r.block_start);
            assert!(!r.truncated);
        }
        // Sorted by start, then key
        for r in &log.blocks {
            assert!(log.ahead(r).windows(2).all(|w| (w[0].start, w[0].key) <= (w[1].start, w[1].key)));
        }
    }
}

#[test]
fn a_note_carries_its_place_in_the_bar_and_its_expressions() {
    // 4/4 at 120 BPM: a beat is 24000 samples; a note at tick 1200 is on beat 2 (0-based 1) and a quarter in
    let events = vec![
        ItemEvent { tick: 1200, kind: ItemEventKind::NoteOn { n: 0, channel: 3, key: 40, velocity: 0.5 } },
        ItemEvent {
            tick: 1200,
            kind: ItemEventKind::Expression { n: 0, expression: Expression::Tuning, value: 1.0, until: 1300 },
        },
        ItemEvent {
            tick: 1300,
            kind: ItemEventKind::Expression { n: 0, expression: Expression::Timbre, value: 0.7, until: 1300 },
        },
        ItemEvent { tick: 1500, kind: ItemEventKind::NoteOff { n: 0 } },
        ItemEvent { tick: 2500, kind: ItemEventKind::NoteOn { n: 1, channel: 0, key: 41, velocity: 0.5 } },
        ItemEvent { tick: 1400, kind: ItemEventKind::Midi { bytes: [0xB0, 1, 99] } },
    ];
    let item = Arc::new(MidiItem::new(3, events).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), None, Some(SPEC));
    play(&mut control);
    render(&mut dummy, 256, 256);
    let log = log.lock().unwrap();
    let r = &log.blocks[0];
    let up = log.ahead(r);
    assert_eq!(up.len(), 2);
    assert_eq!((up[0].channel, up[0].key), (3, 40));
    assert_eq!(up[0].start, 1200 * 25);
    assert_eq!(up[0].len, 300 * 25);
    assert!((up[0].beat_pos - 1.25).abs() < 1e-6, "{}", up[0].beat_pos);
    assert_eq!((up[0].beat_len, up[0].bar_beats), (24_000, 4));
    assert_eq!(up[0].bend, BEND_TUNING | BEND_TIMBRE);
    // An open note (no note-off) is open
    assert_eq!(up[1].len, u32::MAX);
    assert_eq!(up[1].bend, 0);
    // The controller of the item, with its time
    assert_eq!(log.midis[r.midi.clone()], [UpMidi { at: 1400 * 25, bytes: [0xB0, 1, 99] }]);
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.2 block-size invariance

#[test]
fn what_the_window_shows_does_not_depend_on_the_block_size() {
    let (a, mut notes) = make_item(7, 21, 120, 200);
    let (b, more) = make_item(8, 22, 70, 330);
    notes.extend(more);
    let t = ramp_tempo();
    let total = 8 * RATE as usize;
    for size in [32usize, 64, 100, 256, 512, 1024] {
        let (mut control, mut dummy, log) = rig(&[a.clone(), b.clone()], t.clone(), None, Some(SPEC));
        play(&mut control);
        render(&mut dummy, total, size);
        let log = log.lock().unwrap();
        // The first window in which each note appeared (by origin): its block start
        let mut first: std::collections::BTreeMap<(u64, u32), (i64, i64)> = Default::default();
        for r in &log.blocks {
            for u in log.ahead(r) {
                first.entry((u.origin.item, u.origin.n)).or_insert((r.block_start, u.start));
            }
        }
        let last_block = log.blocks.last().expect("blocks").block_start;
        let ahead = ms(1_500);
        // Every note that starts before the last window's end was seen, and no other
        let want: Vec<(u64, u32)> = {
            let mut v: Vec<_> =
                notes.iter().filter(|x| t.sample_at(x.on) < last_block + ahead).map(|x| (x.item, x.n)).collect();
            v.sort();
            v
        };
        let got: Vec<(u64, u32)> = first.keys().copied().collect();
        assert_eq!(got, want, "block {size}");
        // It was there at least `ahead - block` before its start
        for (&(i, k), &(seen_at, start)) in &first {
            assert!(
                start - seen_at >= ahead.min(start) - size as i64,
                "block {size}: note {i}/{k} at {start} first seen at {seen_at}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.3 loop wrap

#[test]
fn the_window_goes_on_through_a_loop_wrap_without_changing_generation() {
    // 120 BPM, 25 samples a tick; the loop is 1 s (1920 ticks) long
    let (a, b_) = (0i64, 48_000i64);
    let mut ev = Vec::new();
    let notes: [(u32, i64, i64); 5] = [(0, 0, 240), (1, 480, 700), (2, 960, 2000), (3, 1500, 1600), (4, 2400, 2500)];
    for (n, on, off) in notes {
        ev.push(ItemEvent {
            tick: on,
            kind: ItemEventKind::NoteOn { n, channel: 0, key: 40 + n as u8, velocity: 0.5 },
        });
        ev.push(ItemEvent { tick: off, kind: ItemEventKind::NoteOff { n } });
    }
    let item = Arc::new(MidiItem::new(5, ev).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), Some((a, b_)), Some(SPEC));
    play(&mut control);
    render(&mut dummy, 4 * RATE as usize + 1000, 300);
    let log = log.lock().unwrap();
    let first_gen = log.blocks[0].generation;
    let mut prev_end = None;
    for r in &log.blocks {
        assert_eq!(r.generation, first_gen, "no wrap changes it");
        // The block's time is continuous: the position plus the laps
        assert_eq!(r.block_start, r.position + i64::from(r.lap) * (b_ - a));
        if let Some(e) = prev_end {
            assert!(r.block_start >= e, "time never goes back");
        }
        prev_end = Some(r.block_start);
        // Inside the loop, notes of lap k (tick < 1920) at start + k * 48000; the note at 2400 is outside: never
        let mut want: Vec<(u64, u32, u32, i64, u32)> = Vec::new();
        for k in 0..6u32 {
            for (n, on, off) in notes {
                if on >= 1920 {
                    continue;
                }
                let s = on * 25 + i64::from(k) * 48_000;
                let end = (off * 25).min(48_000) + i64::from(k) * 48_000;
                if r.block_start <= s && s < r.block_start + ms(1_500) {
                    want.push((5, n, k, s, (end - s) as u32));
                }
            }
        }
        want.sort_by_key(|t| (t.3, t.1));
        let got: Vec<_> =
            log.ahead(r).iter().map(|u| (u.origin.item, u.origin.n, u.origin.lap, u.start, u.len)).collect();
        assert_eq!(got, want, "at {} lap {}", r.block_start, r.lap);
    }
    // The blocks cover several laps, and the same note is the same (item, n) on each, the lap told apart
    assert!(log.blocks.iter().any(|r| r.lap >= 3));
    let w = log.blocks.iter().find(|r| r.position < 2_000 && r.lap == 0).expect("first");
    let up = log.ahead(w);
    let lap0: Vec<_> = up.iter().filter(|u| u.origin.lap == 0).collect();
    let lap1: Vec<_> = up.iter().filter(|u| u.origin.lap == 1).collect();
    assert!(!lap0.is_empty() && !lap1.is_empty());
    for u in &lap1 {
        let same = lap0.iter().find(|x| x.origin.n == u.origin.n).expect("the same note a lap earlier");
        assert_eq!(u.origin.item, same.origin.item);
        assert_eq!(u.start - same.start, 48_000);
    }
    // The notes that play carry their lap in their origin
    for on in &log.ons {
        let o = on.origin.expect("an item's note");
        assert!(on.at >= 0 && on.at < 48_000, "timeline position {} of lap {}", on.at, o.lap);
    }
    let laps: std::collections::BTreeSet<u32> = log.ons.iter().filter_map(|o| o.origin).map(|o| o.lap).collect();
    assert!(laps.len() >= 4, "{laps:?}");
}

#[test]
fn the_behind_window_reaches_back_across_a_wrap() {
    // A loop of 1 s with one note at its end (tick 1700 = sample 42500): after the wrap it is behind, lap - 1
    let ev = vec![
        ItemEvent { tick: 1700, kind: ItemEventKind::NoteOn { n: 0, channel: 0, key: 50, velocity: 0.5 } },
        ItemEvent { tick: 1800, kind: ItemEventKind::NoteOff { n: 0 } },
    ];
    let item = Arc::new(MidiItem::new(5, ev).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), Some((0, 48_000)), Some(SPEC));
    play(&mut control);
    render(&mut dummy, 60_000, 256);
    let log = log.lock().unwrap();
    let r = log.blocks.iter().find(|r| r.lap == 1 && r.position >= 1000).expect("a block after the wrap");
    let behind = log.behind(r);
    let note = behind.iter().find(|u| u.origin.lap == 0).expect("the note of the lap before");
    assert_eq!(note.start, 42_500);
    assert!(note.start < r.block_start);
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.4 generation: seek, stop and play, edits

#[test]
fn a_seek_a_stop_and_play_and_an_edit_change_the_generation_but_an_unrelated_install_does_not() {
    let (a, _) = make_item(7, 3, 40, 480);
    let t = tempo(120);
    let (mut control, mut dummy, log) = rig(&[a.clone()], t.clone(), None, Some(SPEC));
    let gens =
        |log: &Arc<Mutex<Log>>| -> Vec<u32> { log.lock().unwrap().blocks.iter().map(|r| r.generation).collect() };
    play(&mut control);
    render(&mut dummy, 4096, 256);
    let g0 = *gens(&log).last().unwrap();
    assert!(gens(&log).iter().all(|g| *g == g0), "playing on changes nothing");
    let seen = gens(&log).len();

    // A seek while playing
    control.commands().send(Command::Locate { sample: 20_000 }).expect("locate");
    render(&mut dummy, 4096, 256);
    let g1 = gens(&log)[seen];
    assert_ne!(g1, g0, "a seek is a new generation");
    assert!(gens(&log)[seen..].iter().all(|g| *g == g1));
    let seen = gens(&log).len();

    // Stop: no window; then play again from where it is
    control.commands().send(Command::Stop).expect("stop");
    let before = log.lock().unwrap().windowless;
    render(&mut dummy, 1024, 256);
    assert_eq!(log.lock().unwrap().windowless, before + 4, "stopped: no window");
    play(&mut control);
    render(&mut dummy, 2048, 256);
    let g2 = gens(&log)[seen];
    assert_ne!(g2, g1, "stop and play");
    let seen = gens(&log).len();

    // An install that changes nothing of the track (the same items, the same tempo)
    let i = Install::new(program(2, &[a.clone()], t.clone(), None, Some(SPEC)));
    install(&mut control, i);
    render(&mut dummy, 2048, 256);
    assert_eq!(gens(&log)[seen], g2, "an unrelated edit keeps the generation");
    let seen = gens(&log).len();

    // The item edited: the same key, another note list
    let (edited, _) = make_item(7, 4, 40, 480);
    let i = Install::new(program(3, &[edited.clone()], t.clone(), None, Some(SPEC)));
    install(&mut control, i);
    render(&mut dummy, 2048, 256);
    let g3 = gens(&log)[seen];
    assert_ne!(g3, g2, "an edit of the items");
    assert!(gens(&log)[seen..].iter().all(|g| *g == g3));
    let seen = gens(&log).len();

    // A tempo change
    let i = Install::new(program(4, &[edited], tempo(90), None, Some(SPEC)));
    install(&mut control, i);
    render(&mut dummy, 2048, 256);
    assert_ne!(gens(&log)[seen], g3, "a tempo change");

    // The note edited elsewhere keeps its key: the item's key is what names it
    let log = log.lock().unwrap();
    let keys: std::collections::BTreeSet<(u64, u32)> =
        log.blocks.iter().flat_map(|r| log.ahead(r)).map(|u| (u.origin.item, u.origin.n)).collect();
    assert!(keys.iter().all(|(i, _)| *i == 7));
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.5 note effects take the window away (the compiler's rule lives in the builder; lm-compile tests it too)

#[test]
fn a_note_effect_before_the_instrument_takes_the_lookahead_away() {
    let (a, _) = make_item(7, 3, 10, 480);
    for chained in [false, true] {
        let mut b = ProgramBuilder::new(ProgramGen(1), spec(), &limits(0), tempo(120));
        let m = master(&mut b);
        let (inst, fx) = (n(1), n(2));
        b.node(NodeDesc::processor(inst, 0, 2));
        b.feed(Feed::new(inst, m, 2));
        b.midi_items(inst, vec![a.clone()]);
        if chained {
            b.node(NodeDesc::note_effect(fx));
            b.note_chain(inst, vec![fx]);
        }
        b.lookahead(inst, SPEC);
        let p = b.build().expect("program");
        assert_eq!(p.lookahead_of(inst).is_some(), !chained);
        let want: Vec<NodeIndex> = if chained { vec![inst] } else { vec![] };
        assert_eq!(p.lookahead_refused(), &want[..]);
    }
}

#[test]
fn a_chained_instrument_gets_no_window_and_no_origins_in_the_render() {
    let (a, _) = make_item(7, 3, 10, 240);
    let (mut control, mut dummy) = make(0);
    let log = Log::new();
    let mut b = ProgramBuilder::new(ProgramGen(1), spec(), &limits(0), tempo(120));
    let m = master(&mut b);
    let (inst, fx) = (n(1), n(2));
    b.node(NodeDesc::processor(inst, 0, 2));
    b.feed(Feed::new(inst, m, 2));
    b.midi_items(inst, vec![a]);
    b.node(NodeDesc::note_effect(fx));
    b.note_chain(inst, vec![fx]);
    b.lookahead(inst, SPEC);
    let mut i = Install::new(b.build().expect("program"));
    i.add(inst, core(Spy { log: log.clone(), spec: Some(SPEC) }));
    install(&mut control, i);
    play(&mut control);
    render(&mut dummy, 24_000, 256);
    let log = log.lock().unwrap();
    assert!(log.blocks.is_empty());
    assert!(log.windowless > 50);
    assert!(!log.ons.is_empty());
    assert!(log.ons.iter().all(|o| o.origin.is_none()));
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.6 truncation

#[test]
fn more_notes_than_the_window_holds_are_cut_at_the_end_and_flagged() {
    // 600 notes, 5 ticks apart: 125 samples each, 576 inside the first 1.5 s
    let (a, notes) = make_item(7, 9, 600, 5);
    let spec = LookaheadSpec { max_notes: 256, ..SPEC };
    let t = tempo(120);
    let (mut control, mut dummy, log) = rig(&[a], t.clone(), None, Some(spec));
    play(&mut control);
    render(&mut dummy, 512, 256);
    let log = log.lock().unwrap();
    let r = &log.blocks[0];
    assert!(r.truncated);
    assert_eq!(log.ahead(r).len(), 256);
    // The earliest 256 by time
    let want = expect(&notes, &t, 0, ms(1_500), 0);
    assert_eq!(summary(log.ahead(r)), want[..256]);
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.8 the ones that did not ask pay nothing and see nothing

#[test]
fn a_processor_that_did_not_ask_gets_no_window_and_no_origins() {
    let (a, _) = make_item(7, 3, 20, 240);
    let (mut control, mut dummy, log) = rig(&[a], tempo(120), None, None);
    let p = program(1, &[], tempo(120), None, None);
    assert!(p.lookahead_of(n(1)).is_none());
    play(&mut control);
    render(&mut dummy, 48_000, 256);
    let log = log.lock().unwrap();
    assert!(log.blocks.is_empty());
    assert!(log.windowless > 100);
    assert_eq!(log.origins_without_window, 0);
    assert!(!log.ons.is_empty(), "the notes still play");
}

// ---------------------------------------------------------------------------------------------------------------
// 5.6.9 origins pair the items' note-ons, never a live note

#[test]
fn origins_pair_every_item_note_on_and_no_live_note() {
    let (a, notes) = make_item(7, 3, 30, 240);
    let (mut control, mut dummy, log) = rig(&[a], tempo(120), None, Some(SPEC));
    play(&mut control);
    // A live note in the middle
    render(&mut dummy, 6_000, 256);
    let t = dummy.host_time();
    control.commands().send(Command::Midi { port: PortIndex(0), at: t, bytes: [0x90, 100, 90] }).expect("midi");
    render(&mut dummy, 48_000, 256);
    let log = log.lock().unwrap();
    let (live, item): (Vec<_>, Vec<_>) = log.ons.iter().partition(|o| o.key == 100);
    assert_eq!(live.len(), 1);
    assert!(live[0].origin.is_none(), "a live note has no origin");
    assert!(item.iter().all(|o| o.origin.is_some()));
    // Each played note is the item's note named by its origin, at its sample
    let t = tempo(120);
    let mut count = 0;
    for o in &item {
        let k = o.origin.unwrap();
        let src = notes.iter().find(|x| (x.item, x.n) == (k.item, k.n)).expect("a note of the item");
        assert_eq!(o.at, t.sample_at(src.on));
        assert_eq!(o.key, src.key);
        count += 1;
    }
    assert_eq!(count, notes.iter().filter(|x| t.sample_at(x.on) < 6_000 + 48_000).count());
    // Distinct engine ids
    let mut ids: Vec<u32> = log.ons.iter().map(|o| o.id.0).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), log.ons.len());
}

// ---------------------------------------------------------------------------------------------------------------
// Audit: the behind part keeps the latest notes when it is full (1), controllers from before the block (2), the
// generation never repeats across swaps (4), loops that wrap many times in one fill and the MIDI truncation (6)

/// The window's behind notes after a locate: the latest `max_notes` that started before the block, by time
#[test]
fn a_full_behind_window_keeps_the_latest_notes_not_the_earliest() {
    let (a, notes) = make_item(7, 9, 600, 5);
    let spec = LookaheadSpec { max_notes: 8, ..SPEC };
    let t = tempo(120);
    let (mut control, mut dummy, log) = rig(&[a], t.clone(), None, Some(spec));
    play(&mut control);
    render(&mut dummy, 2048, 256);
    control.commands().send(Command::Locate { sample: 60_000 }).expect("locate");
    render(&mut dummy, 4096, 256);
    let log = log.lock().unwrap();
    let r = log.blocks.iter().find(|r| r.position >= 60_000).expect("a block after the locate");
    let behind = summary(log.behind(r));
    assert_eq!(behind.len(), 8, "the behind window is full");
    // The expected: the notes that started in the 2 s before the block, the last eight
    let from = r.block_start - ms(2_000);
    let mut want: Vec<_> = notes
        .iter()
        .filter_map(|x| {
            let s = t.sample_at(x.on);
            (from <= s && s < r.block_start).then(|| {
                let len = (t.sample_at(x.off) - s) as u32;
                (x.item, x.n, 0, s, len, x.key, x.velocity)
            })
        })
        .collect();
    want.sort_by_key(|t| (t.3, t.5, t.0, t.1));
    assert!(want.len() > 8, "more notes than the window holds");
    assert_eq!(behind, want[want.len() - 8..], "the latest eight, not the earliest");
    assert!(r.truncated, "the cut is flagged");
}

#[test]
fn a_controller_written_before_the_block_is_in_the_window() {
    // A technique switch 1 s before a block that starts mid-song (its own item, the only message in the behind part)
    let ev = vec![ItemEvent { tick: 500, kind: ItemEventKind::Midi { bytes: [0xB0, 32, 7] } }];
    let item = Arc::new(MidiItem::new(5, ev).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), None, Some(LookaheadSpec { max_midi: 4, ..SPEC }));
    control.commands().send(Command::Locate { sample: 30_000 }).expect("locate");
    play(&mut control);
    render(&mut dummy, 2048, 256);
    let log = log.lock().unwrap();
    let r = &log.blocks[0];
    assert!(r.block_start >= 30_000);
    // The keyswitch is 12500 samples in: a block at 30000 sees it in the 2 s behind it
    let seen: Vec<UpMidi> = log.midis[r.midi.clone()].to_vec();
    assert!(seen.iter().any(|m| m.bytes == [0xB0, 32, 7] && m.at == 12_500 && m.at < r.block_start), "{seen:?}");
}

#[test]
fn a_full_behind_midi_part_keeps_the_latest_controllers() {
    // Twenty controllers in the 2 s before a block at 30000, with a cap of 4: the four nearest the block
    let ev: Vec<ItemEvent> = (0..20i64)
        .map(|k| ItemEvent { tick: 1_000 + k * 10, kind: ItemEventKind::Midi { bytes: [0xB0, 33, k as u8] } })
        .collect();
    let item = Arc::new(MidiItem::new(5, ev).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), None, Some(LookaheadSpec { max_midi: 4, ..SPEC }));
    control.commands().send(Command::Locate { sample: 30_000 }).expect("locate");
    play(&mut control);
    render(&mut dummy, 2048, 256);
    let log = log.lock().unwrap();
    let r = &log.blocks[0];
    let seen: Vec<UpMidi> = log.midis[r.midi.clone()].to_vec();
    let values: Vec<u8> = seen.iter().map(|m| m.bytes[2]).collect();
    assert_eq!(values, vec![16, 17, 18, 19], "the latest controllers of the behind part, by time");
    assert!(r.truncated);
    assert!(seen.windows(2).all(|w| w[0].at <= w[1].at));
}

#[test]
fn the_generation_never_repeats_across_swaps_that_change_the_music() {
    let t = tempo(120);
    let mut items = make_item(7, 1, 40, 240).0;
    let mut loop_range: Option<(i64, i64)> = None;
    let (mut control, mut dummy, log) = rig(&[items.clone()], t.clone(), None, Some(SPEC));
    play(&mut control);
    let mut seen: Vec<u32> = Vec::new();
    for k in 0..60u64 {
        // Three kinds of swap in turn: an edit of the items (a new music), a loop change (a jump), and a program
        // that changes nothing for the window (the same items and loop as the one before)
        let changed = match k % 3 {
            0 => {
                items = make_item(7, 100 + k, 40, 240).0;
                true
            }
            1 => {
                loop_range = if loop_range.is_some() { None } else { Some((0, 48_000)) };
                true
            }
            _ => false,
        };
        install(&mut control, Install::new(program(10 + k, &[items.clone()], t.clone(), loop_range, Some(SPEC))));
        let before = log.lock().unwrap().blocks.len();
        render(&mut dummy, 1024, 256);
        // (an install goes to the audio side once the last one is handed back: collect them as the session does)
        control.collect(|_| {});
        let log = log.lock().unwrap();
        let g = log.blocks[before].generation;
        if changed {
            assert!(!seen.contains(&g), "generation {g} repeated at swap {k}: {seen:?}");
            seen.push(g);
        } else {
            assert_eq!(Some(&g), seen.last(), "a swap that changes nothing keeps the generation (swap {k})");
        }
    }
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "strictly increasing: {seen:?}");
    assert_eq!(seen.len(), 40);
}

#[test]
fn a_window_crossing_eighty_laps_of_a_fifty_ms_loop_holds_them_all() {
    // A 50 ms loop with one note at its start and a 4 s window: 80 laps, all inside the bound
    let note_at_start = |item: u64| {
        Arc::new(
            MidiItem::new(
                item,
                vec![
                    ItemEvent { tick: 0, kind: ItemEventKind::NoteOn { n: 0, channel: 0, key: 60, velocity: 0.5 } },
                    ItemEvent { tick: 1, kind: ItemEventKind::NoteOff { n: 0 } },
                ],
            )
            .expect("item"),
        )
    };
    let laps_spec = LookaheadSpec { ahead_ms: 4_000, max_notes: 512, ..SPEC };
    let (mut control, mut dummy, log) = rig(&[note_at_start(5)], tempo(120), Some((0, 2_400)), Some(laps_spec));
    play(&mut control);
    render(&mut dummy, 1024, 256);
    {
        let log = log.lock().unwrap();
        let r = &log.blocks[0];
        let ahead = log.ahead(r);
        assert_eq!(ahead.len(), 80, "one note per lap, eighty laps");
        assert!(!r.truncated, "80 laps is within the bound");
        assert_eq!(ahead.last().unwrap().origin.lap, 79);
        assert!(ahead.windows(2).all(|w| w[0].start < w[1].start));
    }
}

#[test]
fn a_full_midi_part_keeps_the_nearest_messages_and_flags_the_cut() {
    // Twenty controllers 40 ticks apart from the block (ahead), with a cap of 4: the four nearest
    let ev: Vec<ItemEvent> = (0..20i64)
        .map(|k| ItemEvent { tick: 2_000 + k * 40, kind: ItemEventKind::Midi { bytes: [0xB0, 1, k as u8] } })
        .collect();
    let item = Arc::new(MidiItem::new(5, ev).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), None, Some(LookaheadSpec { max_midi: 4, ..SPEC }));
    play(&mut control);
    render(&mut dummy, 512, 256);
    let log = log.lock().unwrap();
    let r = &log.blocks[0];
    let got: Vec<u8> = log.midis[r.midi.clone()].iter().map(|m| m.bytes[2]).collect();
    assert_eq!(got, vec![0, 1, 2, 3], "the earliest four of the ahead part");
    assert!(r.truncated);
}

#[test]
fn a_swap_during_play_with_the_same_spec_keeps_the_generation_and_with_a_changed_spec_takes_the_new_horizon() {
    let (a, _) = make_item(7, 3, 200, 120);
    let t = tempo(120);
    let (mut control, mut dummy, log) = rig(&[a.clone()], t.clone(), None, Some(SPEC));
    play(&mut control);
    render(&mut dummy, 4096, 256);
    let g0 = log.lock().unwrap().blocks.last().unwrap().generation;
    let seen = log.lock().unwrap().blocks.len();

    // The same spec, the same items: nothing changes for the window
    install(&mut control, Install::new(program(2, &[a.clone()], t.clone(), None, Some(SPEC))));
    render(&mut dummy, 4096, 256);
    {
        let log = log.lock().unwrap();
        assert!(log.blocks[seen..].iter().all(|r| r.generation == g0));
        let before: usize = log.blocks[..seen].iter().map(|r| log.ahead(r).len()).max().unwrap();
        assert!(before > 0);
    }
    let seen = log.lock().unwrap().blocks.len();

    // A changed spec (a shorter horizon, 300 ms): the same music, so the same generation; the windows follow the spec
    let short = LookaheadSpec { ahead_ms: 300, ..SPEC };
    install(&mut control, Install::new(program(3, &[a.clone()], t.clone(), None, Some(short))));
    render(&mut dummy, 4096, 256);
    let log = log.lock().unwrap();
    let after = &log.blocks[seen..];
    assert!(!after.is_empty());
    assert!(after.iter().all(|r| r.generation == g0), "a changed horizon is not a jump of the music");
    for r in after {
        for u in log.ahead(r) {
            assert!(u.start < r.block_start + ms(300), "the 300 ms window holds {} at {}", u.start, r.block_start);
        }
    }
    let longest_before = log.blocks[..seen].iter().map(|r| log.ahead(r).len()).max().unwrap();
    let longest_after = after.iter().map(|r| log.ahead(r).len()).max().unwrap();
    assert!(longest_after < longest_before, "{longest_after} vs {longest_before}");
}

// ---------------------------------------------------------------------------------------------------------------
// Audit: explicit limits

/// `count` notes, `per_tick` of them at each tick from 0, each a quarter of a beat long
fn dense_item(item: u64, count: u32, per_tick: u32) -> Arc<MidiItem> {
    let mut events = Vec::new();
    for k in 0..count {
        let on = i64::from(k / per_tick);
        events.push(ItemEvent {
            tick: on,
            kind: ItemEventKind::NoteOn { n: k, channel: 0, key: 20 + (k % 100) as u8, velocity: 0.5 },
        });
        events.push(ItemEvent { tick: on + 240, kind: ItemEventKind::NoteOff { n: k } });
    }
    Arc::new(MidiItem::new(item, events).expect("item"))
}

#[test]
fn every_note_on_of_a_pass_keeps_its_origin_at_the_largest_block_and_the_smallest() {
    // 400 note-ons in the first 41 ticks (about 1000 samples): one pass at a block of 1024 holds them all
    let item = dense_item(7, 400, 10);
    let spec = LookaheadSpec { max_notes: 512, ..SPEC };
    let mut seen = Vec::new();
    for size in [32usize, 1024] {
        let (mut control, mut dummy, log) = rig(&[item.clone()], tempo(120), None, Some(spec));
        play(&mut control);
        render(&mut dummy, 4096, size);
        let log = log.lock().unwrap();
        assert_eq!(log.ons.len(), 400, "block {size}");
        assert!(log.ons.iter().all(|o| o.origin.is_some()), "block {size}: a note-on lost its origin");
        assert!(log.blocks.iter().all(|r| r.origins_lost == 0 && !r.truncated), "block {size}");
        let mut origins: Vec<_> = log.ons.iter().map(|o| o.origin.unwrap().n).collect();
        origins.sort_unstable();
        seen.push(origins);
    }
    assert_eq!(seen[0], seen[1]);
}

#[test]
fn what_does_not_fit_is_counted_named_and_reported_once_per_generation() {
    // 300 note-ons in one pass; the window holds 16 notes, the origin list as many as `max_notes` asks, at least 64
    let item = dense_item(7, 300, 30);
    let spec = LookaheadSpec { max_notes: 16, ..SPEC };
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), None, Some(spec));
    play(&mut control);
    render(&mut dummy, 1024, 1024);
    {
        let log = log.lock().unwrap();
        let r = &log.blocks[0];
        assert!(r.truncated && r.cut & CUT_NOTES != 0, "cut {}", r.cut);
        assert_eq!(r.origins_lost, 300 - 64);
        assert_eq!(log.ons.iter().filter(|o| o.origin.is_none()).count(), 300 - 64);
    }
    render(&mut dummy, 4096, 256);
    let mut reports = Vec::new();
    control.events(|e| {
        if let Telemetry::LookaheadTruncated { generation, node, cut, origins_lost } = e {
            reports.push((generation, node, cut, origins_lost));
        }
    });
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!((reports[0].1, reports[0].2 & CUT_NOTES, reports[0].3), (n(1), CUT_NOTES, 300 - 64));
    // another generation (a seek back) that is cut again reports again, once
    control.commands().send(Command::Locate { sample: 0 }).expect("locate");
    render(&mut dummy, 4096, 256);
    let mut again = 0;
    control.events(|e| again += usize::from(matches!(e, Telemetry::LookaheadTruncated { .. })));
    assert_eq!(again, 1);
}

#[test]
fn a_window_that_misses_nothing_reports_nothing_and_names_the_message_limit() {
    let (a, _) = make_item(7, 3, 20, 240);
    let (mut control, mut dummy, log) = rig(&[a], tempo(120), None, Some(SPEC));
    play(&mut control);
    render(&mut dummy, 24_000, 256);
    let mut count = 0;
    control.events(|e| count += usize::from(matches!(e, Telemetry::LookaheadTruncated { .. })));
    assert_eq!(count, 0);
    assert!(log.lock().unwrap().blocks.iter().all(|r| r.cut == 0 && r.origins_lost == 0));
    // controllers past `max_midi`
    let events: Vec<ItemEvent> = (0..200)
        .map(|k| ItemEvent { tick: i64::from(k) * 5, kind: ItemEventKind::Midi { bytes: [0xB0, 1, (k % 128) as u8] } })
        .collect();
    let item = Arc::new(MidiItem::new(9, events).expect("item"));
    let spec = LookaheadSpec { max_midi: 8, ..SPEC };
    let (mut control, mut dummy, log) = rig(&[item], tempo(120), None, Some(spec));
    play(&mut control);
    render(&mut dummy, 1024, 256);
    assert_eq!(log.lock().unwrap().blocks[0].cut, CUT_MIDI);
}

#[test]
fn a_seek_deep_into_a_dense_phrase_delivers_the_notes_a_performer_replays_from() {
    // 600 notes 5 ticks apart (125 samples): far more than 128 in the two seconds before the seek
    let (a, notes) = make_item(7, 9, 600, 5);
    let t = tempo(120);
    let spec = LookaheadSpec::DEFAULT;
    assert!(spec.max_notes >= REPLAY_NOTES);
    let (mut control, mut dummy, log) = rig(&[a], t.clone(), None, Some(spec));
    play(&mut control);
    render(&mut dummy, 1024, 256);
    control.commands().send(Command::Locate { sample: 60_000 }).expect("locate");
    render(&mut dummy, 1024, 256);
    let log = log.lock().unwrap();
    let r = log.blocks.last().expect("block");
    let behind = log.behind(r);
    assert!(behind.len() >= usize::from(REPLAY_NOTES), "{} behind notes", behind.len());
    // the latest ones before the block, by time
    let want = expect(&notes, &t, 0, r.block_start, 0);
    let latest = &want[want.len() - behind.len()..];
    assert_eq!(summary(behind), latest);
}

#[test]
fn a_seek_after_a_sparse_passage_reaches_back_for_the_notes_a_performer_replays_from() {
    // Sparse: a note every 2400 ticks (60000 samples, 1.25 s): 2 s hold one or two, the replay wants 128, and no gap
    // reaches the 2 s rest, so the behind list goes back to the start of the score or 128 notes
    let mut events = Vec::new();
    for k in 0..200u32 {
        let on = i64::from(k) * 2_400;
        events.push(ItemEvent {
            tick: on,
            kind: ItemEventKind::NoteOn { n: k, channel: 0, key: 40 + (k % 40) as u8, velocity: 0.5 },
        });
        events.push(ItemEvent { tick: on + 120, kind: ItemEventKind::NoteOff { n: k } });
    }
    let item = Arc::new(MidiItem::new(7, events).expect("item"));
    let t = tempo(120);
    let (mut control, mut dummy, log) = rig(&[item], t.clone(), None, Some(LookaheadSpec::DEFAULT));
    play(&mut control);
    render(&mut dummy, 1024, 256);
    // note 150 starts at tick 360000 = sample 9_000_000
    let seek = t.sample_at(150 * 2_400) + 30_000;
    control.commands().send(Command::Locate { sample: seek }).expect("locate");
    render(&mut dummy, 2048, 256);
    let log = log.lock().unwrap();
    let r = log.blocks.last().expect("block");
    let behind = log.behind(r);
    assert_eq!(behind.len(), 128, "the replay's notes, far past the 2 s");
    assert_eq!(behind.last().map(|u| u.origin.n), Some(150));
    assert_eq!(behind.first().map(|u| u.origin.n), Some(150 - 127));
    // A rest of 2 s or more ends it: the notes after a long silence are all there is
    let mut events = Vec::new();
    for k in 0..40u32 {
        let on = if k < 20 { i64::from(k) * 600 } else { 400_000 + i64::from(k - 20) * 600 };
        events.push(ItemEvent { tick: on, kind: ItemEventKind::NoteOn { n: k, channel: 0, key: 50, velocity: 0.5 } });
        events.push(ItemEvent { tick: on + 120, kind: ItemEventKind::NoteOff { n: k } });
    }
    let item = Arc::new(MidiItem::new(8, events).expect("item"));
    let (mut control, mut dummy, log) = rig(&[item], t.clone(), None, Some(LookaheadSpec::DEFAULT));
    play(&mut control);
    render(&mut dummy, 1024, 256);
    control.commands().send(Command::Locate { sample: t.sample_at(400_000 + 19 * 600) + 1_000 }).expect("locate");
    render(&mut dummy, 2048, 256);
    let log = log.lock().unwrap();
    let r = log.blocks.last().expect("block");
    let ns: Vec<u32> = log.behind(r).iter().map(|u| u.origin.n).collect();
    assert_eq!(ns, (20..40).collect::<Vec<u32>>(), "back to the phrase's start, not past the rest");
}
