//! Oscilloscope: a measuring instrument, so the audio must pass bit for bit and the frame it publishes must be the
//! signal (docs/rack-sound.md, sections 2 and 6). The frame is read the way the window reads it, through a display
//! channel, and every column is compared with what the input says it should be, sample by sample.

mod measure;

use lm_plugin::testing::test_resources;
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::oscilloscope::{COLS, DESCRIPTOR, FRAME_FLOATS, HEADER};
use lm_render::{
    Adopted, BlockShape, Buffers, DisplayReader, DisplayWriter, Event, EventKind, HostOutbox, ProcessContext,
    ProcessSpec, Processor, Rng, TransportInfo, display_channel,
};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::oscilloscope::DESCRIPTOR, "oscilloscope");

const RATE: u32 = 48_000;
/// The ring, frames (5 s of history, in whole summary blocks)
const RING: i64 = 240_000;
const STRIDE: usize = 256;

/// The processor run by hand, with a display channel, so that the live frame can be read
struct Rig {
    processor: Box<dyn Processor>,
    channels: usize,
    rng: Rng,
    host: HostOutbox,
    frame: u64,
    writer: DisplayWriter,
    reader: DisplayReader,
    /// The phase last given, re-sent by `look` so that the frame is worked out at once
    phase: f32,
}

fn build(channels: u16, params: &[(&str, f64)]) -> Box<dyn Processor> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: STRIDE };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

fn index_of(key: &str) -> u32 {
    DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap() as u32
}

impl Rig {
    fn new(channels: u16, params: &[(&str, f64)]) -> Rig {
        let (writer, reader) = display_channel(FRAME_FLOATS * 4);
        let phase = params.iter().find(|(k, _)| *k == "phase").map_or(1.0, |(_, v)| *v as f32);
        Rig {
            processor: build(channels, params),
            channels: usize::from(channels),
            rng: Rng::new(1),
            host: HostOutbox::default(),
            frame: 0,
            writer,
            reader,
            phase,
        }
    }

    fn run_block(&mut self, input: &[&[f32]], at: usize, n: usize, events: &[Event], out: &mut [Vec<f32>]) {
        let mut data = vec![0.0f32; STRIDE * self.channels];
        for (ch, x) in input.iter().enumerate() {
            data[ch * STRIDE..ch * STRIDE + n].copy_from_slice(&x[at..at + n]);
        }
        let shape = BlockShape { inputs: self.channels, outputs: self.channels, sidechain: 0, in_place: true };
        let transport = TransportInfo {
            sample_rate: RATE,
            playing: true,
            recording: false,
            position: self.frame as i64,
            tick: 0,
            ppq: 960,
            bpm: 120.0,
            time_signature: Default::default(),
            frame: self.frame,
        };
        {
            let buffers = Buffers::from_block(&mut data, STRIDE, n, shape);
            let mut cx = ProcessContext {
                frames: n,
                buffers,
                events,
                transport: &transport,
                rng: &mut self.rng,
                host: &mut self.host,
                display: Some(&mut self.writer),
                upcoming: None,
                origins: &[],
            };
            self.processor.process(&mut cx);
        }
        for (ch, o) in out.iter_mut().enumerate() {
            o.extend_from_slice(&data[ch * STRIDE..ch * STRIDE + n]);
        }
        self.frame += n as u64;
    }

    /// Plays `input` (one slice per channel) in blocks of `block` frames, with parameter events at absolute frames
    fn feed(&mut self, input: &[&[f32]], block: usize, events: &[(u64, &str, f32)]) -> Vec<Vec<f32>> {
        let total = input[0].len();
        let start = self.frame;
        let mut out = vec![Vec::with_capacity(total); self.channels];
        let mut at = 0;
        while at < total {
            let n = block.min(total - at);
            let mut block_events: Vec<Event> = events
                .iter()
                .filter(|(f, _, _)| *f >= start + at as u64 && *f < start + (at + n) as u64)
                .map(|(f, key, v)| Event {
                    offset: (*f - start - at as u64) as u32,
                    kind: EventKind::Param { index: index_of(key), value: *v },
                })
                .collect();
            block_events.sort_by_key(|e| e.offset);
            for (_, key, v) in events {
                if *key == "phase" {
                    self.phase = *v;
                }
            }
            self.run_block(input, at, n, &block_events, &mut out);
            at += n;
        }
        out
    }

    fn event_block(&mut self, kind: EventKind) {
        let silent = vec![vec![0.0f32; 0]; self.channels];
        let refs: Vec<&[f32]> = silent.iter().map(|v| v.as_slice()).collect();
        let mut out = vec![Vec::new(); self.channels];
        self.run_block(&refs, 0, 0, &[Event { offset: 0, kind }], &mut out);
    }

    /// The frame for the sound so far: an empty block with an event that makes the window work it out at once
    fn look(&mut self) -> Look {
        self.event_block(EventKind::Param { index: index_of("phase"), value: self.phase });
        let bytes = self.reader.read();
        let v: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        Look { cols: v[0] as usize, hq: v[1] >= 0.5, win: v[2] as i64, per_col: v[3] as i64, v }
    }
}

struct Look {
    cols: usize,
    hq: bool,
    win: i64,
    per_col: i64,
    v: Vec<f32>,
}

impl Look {
    fn col(&self, i: usize) -> [f32; 4] {
        let at = HEADER + i * 4;
        [self.v[at], self.v[at + 1], self.v[at + 2], self.v[at + 3]]
    }
}

/// A deterministic noise in [-1, 1): every frame differs, so a column that reads the wrong frames shows
fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut s = seed.wrapping_mul(2_654_435_761).max(1);
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 8) as f32 / 8_388_608.0 - 1.0
        })
        .collect()
}

fn at(x: &[f32], frame: i64) -> f32 {
    if frame < 0 { 0.0 } else { x[frame as usize] }
}

/// How far back the window ends, as the instrument asks: phase 1 is now, and the end never goes back so far that the
/// window would pass the oldest frame
fn back_of(phase: f64, win: i64) -> i64 {
    (((1.0 - f64::from(phase as f32)) * RING as f64) as i64).min(RING - win)
}

/// Every column of `look` against the signal `l`, `r` (`count` frames written, the window ending `back` frames ago)
fn check(look: &Look, l: &[f32], r: &[f32], stereo: bool, back: i64, length_ms: f64) {
    let count = l.len() as i64;
    let win0 = ((f64::from(RATE) * length_ms / 1000.0) as i64).clamp(2, RING);
    let per_col = (win0 + COLS as i64 - 1) / COLS as i64;
    assert_eq!(look.per_col, per_col, "frames of a column");
    assert_eq!(look.hq, per_col > 1);
    assert!(look.win <= win0 && win0 - look.win < per_col, "the span is the length's, less the alignment: {} of {win0}", look.win);
    let want = ((look.win - per_col + per_col - 1) / per_col) as usize;
    assert_eq!(look.cols, want.min(COLS), "columns used");
    let start = count - back - look.win;
    assert_eq!(start.rem_euclid(per_col), 0, "columns are aligned to the frame count");
    for c in 0..look.cols {
        let from = start + c as i64 * per_col;
        let side = |x: &[f32]| -> (f32, f32) {
            if look.hq {
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for a in from..=from + per_col {
                    lo = lo.min(at(x, a));
                    hi = hi.max(at(x, a));
                }
                (lo, hi)
            } else {
                (at(x, from), at(x, from + per_col))
            }
        };
        let expected = if stereo {
            let (a, b) = side(l);
            let (c2, d) = side(r);
            [a, b, c2, d]
        } else {
            // the average of the two sides, as the instrument works it out
            let avg: Vec<f32> = (from..=from + per_col).map(|a| 0.5 * at(l, a) + 0.5 * at(r, a)).collect();
            if look.hq {
                [avg.iter().copied().fold(f32::INFINITY, f32::min), avg.iter().copied().fold(f32::NEG_INFINITY, f32::max), 0.0, 0.0]
            } else {
                [avg[0], avg[per_col as usize], 0.0, 0.0]
            }
        };
        assert_eq!(look.col(c), expected, "column {c} (frames {from}..={})", from + per_col);
    }
    assert!(look.v[HEADER + look.cols * 4..].iter().all(|v| *v == 0.0), "the unused columns are empty");
}

fn run(channels: u16, params: &[(&str, f64)], l: &[f32], r: &[f32], block: usize) -> (Rig, Vec<Vec<f32>>) {
    let mut rig = Rig::new(channels, params);
    let out = if channels == 1 { rig.feed(&[l], block, &[]) } else { rig.feed(&[l, r], block, &[]) };
    (rig, out)
}

// ---- the audio is untouched

#[test]
fn the_audio_passes_bit_for_bit_on_one_two_and_three_channels() {
    let n = 6000;
    let mut a = noise(n, 1);
    let mut b = noise(n, 2);
    let mut c = noise(n, 3);
    // the extremes the audio can carry (a mono channel's fold doubles a sample, so 1e30 and not the largest)
    for (i, v) in [1.0e30f32, -1.0e30, 1.0e-40, -0.0, 0.0, 3.0e-45, 64.0, -64.0].iter().enumerate() {
        a[100 + i] = *v;
        b[200 + i] = *v;
        c[300 + i] = *v;
    }
    let settings: [&[(&str, f64)]; 3] = [
        &[],
        &[("amp", 1000.0), ("length", 5000.0), ("phase", 0.0), ("stereo", 1.0), ("pause", 0.0)],
        &[("amp", 0.0), ("length", 1.0), ("phase", 0.5), ("stereo", 0.0), ("pause", 1.0)],
    ];
    for params in settings {
        for block in [1usize, 17, 64, 256] {
            let mut rig = Rig::new(3, params);
            let out = rig.feed(&[&a, &b, &c], block, &[]);
            for (got, want) in out.iter().zip([&a, &b, &c]) {
                for (i, (g, w)) in got.iter().zip(want).enumerate() {
                    assert_eq!(g.to_bits(), w.to_bits(), "{params:?} block {block} frame {i}");
                }
            }
        }
    }
    let mut mono = Rig::new(1, &[]);
    let out = mono.feed(&[&a], 64, &[]);
    assert!(out[0].iter().zip(&a).all(|(g, w)| g.to_bits() == w.to_bits()), "a mono channel comes back as it went in");
}

#[test]
/// The host takes a sample that is not a number as silence before any effect sees it (`EffectProcessor`), so it
/// comes out as zero and the screen shows zero
fn a_sample_that_is_not_a_number_comes_out_and_is_shown_as_zero() {
    let mut l = noise(4000, 5);
    let mut r = noise(4000, 6);
    l[3990] = f32::NAN;
    l[3991] = f32::INFINITY;
    r[3992] = f32::NEG_INFINITY;
    r[3993] = f32::NAN;
    let (mut rig, out) = run(2, &[("length", 1.0), ("stereo", 1.0)], &l, &r, 64);
    assert!(out[0][3990] == 0.0 && out[0][3991] == 0.0 && out[1][3992] == 0.0 && out[1][3993] == 0.0);
    let look = rig.look();
    assert!(look.v.iter().all(|v| v.is_finite()), "the screen gets numbers only");
    // 1 ms is 48 frames: every column is one frame to the next, the spoiled ones as zero
    let (cl, cr): (Vec<f32>, Vec<f32>) = (
        l.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).collect(),
        r.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).collect(),
    );
    check(&look, &cl, &cr, true, 0, 1.0);
}

#[test]
fn the_extremes_on_one_and_two_channels_are_sane_and_untouched() {
    let hot = measure::Signal::at(1000.0, 20.0);
    for channels in [1u16, 2] {
        for params in [
            vec![("amp", 1000.0), ("length", 5000.0), ("phase", 0.0), ("stereo", 1.0), ("pause", 0.0)],
            vec![("amp", 0.0), ("length", 1.0), ("phase", 1.0), ("stereo", 0.0), ("pause", 1.0)],
        ] {
            let out = measure::render(&DESCRIPTOR, channels, &params, hot, 20_000);
            assert!(measure::sane(&out));
            let peak = measure::NOMINAL * 10f32.powf(1.0);
            for ch in &out {
                for (i, v) in ch.iter().enumerate() {
                    let want = peak * (i as f64 * 1000.0 * std::f64::consts::TAU / f64::from(RATE)).sin() as f32;
                    assert_eq!(v.to_bits(), want.to_bits(), "{channels} channels, frame {i}");
                }
            }
        }
    }
    // silence stays silence: no noise of its own
    let quiet = measure::render(&DESCRIPTOR, 2, &[], measure::Signal::SILENCE, 20_000);
    assert!(quiet.iter().all(|c| c.iter().all(|v| *v == 0.0)));
}

// ---- the frame is the signal

#[test]
fn every_column_is_what_the_input_says_for_every_window_and_block_size() {
    let n = 130_000;
    let (l, r) = (noise(n, 10), noise(n, 11));
    // from a few frames to the whole history; 12 ms and 13 ms are the 513 to 1023 frame windows
    for length in [1.0, 5.0, 10.0, 11.0, 12.0, 13.0, 21.5, 40.0, 100.0, 500.0, 1234.5, 2700.0, 5000.0] {
        for stereo in [true, false] {
            let params = [("length", length), ("stereo", if stereo { 1.0 } else { 0.0 })];
            let (mut rig, _) = run(2, &params, &l, &r, 256);
            let look = rig.look();
            check(&look, &l, &r, stereo, 0, length);
        }
    }
}

#[test]
fn a_window_of_513_to_1023_frames_reaches_the_end_of_the_span() {
    // 12 ms is 576 frames: a column of one frame (the floor) stops at the 512th and leaves the right of the screen
    // empty; the columns now take two frames and the last one ends at the newest sound
    let n = 20_000;
    let (l, r) = (noise(n, 12), noise(n, 13));
    let (mut rig, _) = run(2, &[("length", 12.0)], &l, &r, 128);
    let look = rig.look();
    assert_eq!(look.per_col, 2);
    let last_end = n as i64 - look.win + (look.cols as i64 - 1) * look.per_col + look.per_col;
    assert!(last_end >= n as i64 - look.per_col - 1, "the last column ends at frame {last_end} of {n}");
    check(&look, &l, &r, false, 0, 12.0);
}

#[test]
fn the_frame_is_the_same_for_any_block_size() {
    let n = 30_000;
    let (l, r) = (noise(n, 14), noise(n, 15));
    for length in [8.0, 300.0] {
        let params = [("length", length), ("stereo", 1.0)];
        let reference = {
            let (mut rig, _) = run(2, &params, &l, &r, 256);
            rig.look().v
        };
        for block in [1usize, 7, 64, 100] {
            let (mut rig, _) = run(2, &params, &l, &r, block);
            assert_eq!(rig.look().v, reference, "length {length}, block {block}");
        }
    }
}

#[test]
fn the_long_window_is_exact_and_a_lone_spike_shows_only_where_it_is() {
    let n = 200_000;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    l[100_003] = 0.9;
    r[100_003] = -0.9;
    let (mut rig, _) = run(2, &[("length", 5000.0), ("stereo", 1.0)], &l, &r, 256);
    let look = rig.look();
    check(&look, &l, &r, true, 0, 5000.0);
    // a column spans 469 frames: the spike is in its column, and in the one before (which ends on the next one's
    // first frame) only if it is that frame; never in the neighbours the 32 frame summary blocks used to smear it into
    let lit = (0..look.cols).filter(|c| look.col(*c)[1] > 0.5).count();
    assert!(lit == 1, "the spike lights {lit} columns");
}

#[test]
fn the_phase_slides_the_window_back_and_never_splices_the_newest_to_the_oldest() {
    // a rising ramp: a splice of the newest sound to the oldest would show as a fall
    let n = 300_000;
    let l: Vec<f32> = (0..n).map(|i| i as f32 * 1.0e-6).collect();
    let r: Vec<f32> = l.iter().map(|v| -v).collect();
    for phase in [1.0, 0.9, 0.5, 0.1, 0.01, 0.0] {
        let params = [("length", 500.0), ("stereo", 1.0), ("phase", phase)];
        let (mut rig, _) = run(2, &params, &l, &r, 256);
        let look = rig.look();
        let back = back_of(phase, 24_000);
        check(&look, &l, &r, true, back, 500.0);
        for c in 1..look.cols {
            assert!(look.col(c)[0] >= look.col(c - 1)[0], "phase {phase}: the ramp falls at column {c}");
        }
    }
    // phase 0 is the oldest sound the history holds, 5 s back
    let (mut rig, _) = run(2, &[("length", 500.0), ("phase", 0.0), ("stereo", 1.0)], &l, &r, 256);
    let look = rig.look();
    let oldest = (n as i64 - RING) as f32 * 1.0e-6;
    assert!((look.col(0)[0] - oldest).abs() < 1.0e-3, "{} vs {oldest}", look.col(0)[0]);
}

#[test]
fn the_picture_of_a_steady_sound_does_not_shift_when_the_ring_wraps() {
    // a period of 28 frames and columns of 7: after any whole number of periods the picture is the same, also across
    // the 240000 frames where the ring starts again (which is not a multiple of 7)
    let period = 28usize;
    let n = 240_000 + 400;
    let l: Vec<f32> = (0..n).map(|i| (i % period) as f32 / period as f32).collect();
    let r = l.clone();
    let params = [("length", 74.6), ("stereo", 1.0)];
    let mut rig = Rig::new(2, &params);
    rig.feed(&[&l[..239_950], &r[..239_950]], 256, &[]);
    let before = rig.look();
    rig.feed(&[&l[239_950..239_950 + 280], &r[239_950..239_950 + 280]], 256, &[]);
    let after = rig.look();
    assert_eq!(before.per_col, 7);
    assert_eq!(before.v, after.v, "the same picture across the wrap");
}

// ---- the stereo mode and a mono channel

#[test]
fn stereo_shows_the_two_sides_apart_and_mono_their_mean() {
    let n = 20_000;
    let l: Vec<f32> = noise(n, 20).iter().map(|v| v * 0.5).collect();
    let r: Vec<f32> = noise(n, 21).iter().map(|v| v * 0.25 + 0.5).collect();
    for (length, stereo) in [(10.0, true), (10.0, false), (200.0, true), (200.0, false)] {
        let (mut rig, _) = run(2, &[("length", length), ("stereo", if stereo { 1.0 } else { 0.0 })], &l, &r, 200);
        let look = rig.look();
        check(&look, &l, &r, stereo, 0, length);
        if !stereo {
            assert!((0..look.cols).all(|c| look.col(c)[2] == 0.0 && look.col(c)[3] == 0.0), "the second side stays empty");
        }
    }
}

#[test]
fn a_mono_channel_shows_the_signal_itself_on_both_sides() {
    let n = 20_000;
    let x = noise(n, 22);
    for (length, stereo) in [(10.0, true), (10.0, false), (300.0, true), (300.0, false)] {
        let (mut rig, out) = run(1, &[("length", length), ("stereo", if stereo { 1.0 } else { 0.0 })], &x, &x, 64);
        assert!(out[0].iter().zip(&x).all(|(g, w)| g.to_bits() == w.to_bits()));
        let look = rig.look();
        check(&look, &x, &x, stereo, 0, length);
        if stereo {
            assert!((0..look.cols).all(|c| look.col(c)[0] == look.col(c)[2] && look.col(c)[1] == look.col(c)[3]));
        }
    }
}

// ---- the pause

#[test]
fn pause_freezes_the_picture_at_the_frame_it_was_pressed_on() {
    let n = 20_000;
    let (l, r) = (noise(n, 30), noise(n, 31));
    let pressed = 9_000usize;
    let mut rig = Rig::new(2, &[("length", 100.0), ("stereo", 1.0)]);
    // the window is open and has just worked out a frame; a few hundred frames later the pause is pressed: the
    // picture must show the newest sound up to the press, not the frame as it was up to a refresh before
    rig.feed(&[&l[..pressed - 300], &r[..pressed - 300]], 256, &[]);
    rig.look();
    rig.feed(&[&l[pressed - 300..n], &r[pressed - 300..n]], 100, &[(pressed as u64, "pause", 1.0)]);
    let paused = rig.look();
    check(&paused, &l[..pressed], &r[..pressed], true, 0, 100.0);
    // and it stays, whatever plays on
    rig.feed(&[&l[..5000], &r[..5000]], 256, &[]);
    assert_eq!(rig.look().v, paused.v);
    // released, it moves again, with the sound that plays after the release
    let from = rig.frame;
    rig.feed(&[&l[..4000], &r[..4000]], 256, &[(from, "pause", 0.0)]);
    let mut all_l = l[..pressed].to_vec();
    let mut all_r = r[..pressed].to_vec();
    all_l.extend_from_slice(&l[..4000]);
    all_r.extend_from_slice(&r[..4000]);
    check(&rig.look(), &all_l, &all_r, true, 0, 100.0);
}

// ---- reset and adoption

#[test]
fn a_reset_in_the_middle_of_a_block_of_the_summary_leaves_it_aligned() {
    let n = 60_000;
    let (l, r) = (noise(n, 40), noise(n, 41));
    let mut rig = Rig::new(2, &[("length", 1000.0), ("stereo", 1.0)]);
    // 100 frames is not a whole number of 32 frame blocks
    rig.feed(&[&l[..100], &r[..100]], 100, &[]);
    rig.event_block(EventKind::AllSoundOff);
    rig.feed(&[&l[100..n], &r[100..n]], 256, &[]);
    let look = rig.look();
    check(&look, &l[100..], &r[100..], true, 0, 1000.0);
}

#[test]
fn a_rebuilt_scope_keeps_the_history_of_the_one_it_replaces() {
    let n = 60_000;
    let (l, r) = (noise(n, 50), noise(n, 51));
    let params = [("length", 1000.0), ("stereo", 1.0)];
    let mut rig = Rig::new(2, &params);
    rig.feed(&[&l, &r], 256, &[]);
    let mut fresh = build(2, &[("length", 1000.0), ("stereo", 1.0), ("amp", 300.0)]);
    assert_eq!(fresh.adopt(rig.processor.as_mut()), Adopted::Yes);
    rig.processor = fresh;
    check(&rig.look(), &l, &r, true, 0, 1000.0);
}

#[test]
fn the_frame_layout_is_the_header_and_the_columns() {
    assert_eq!(FRAME_FLOATS, HEADER + COLS * 4);
    assert_eq!(DESCRIPTOR.display.as_ref().unwrap().bytes, FRAME_FLOATS * 4);
}
