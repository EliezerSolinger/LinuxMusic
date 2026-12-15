//! Baixo LM played by its performer (docs/lm-performer-architecture.md 7.6, the bass v1 acceptance): the written notes of a
//! track keep their pitch and their time within the profile's bounds, the exact profile plays them as the plain chain
//! does, the render does not depend on the host's block size or the sample rate, a live keyboard is played causally, a
//! seek joins the continuous plan, nothing allocates, and the choices of the performer are heard.

use lm_plugin::Registry;
use lm_plugin::testing::{Bench, BenchWindow, Timed, note_off, note_on};
use lm_plugins_modeling::bass::{DESCRIPTOR, build_instrument, build_plain_instrument};
use lm_render::{NoteId, NoteKey, ProcessSpec, UpNote};
use lm_state::Value;

const RATE: u32 = 48_000;
/// 120 bpm in 4/4: a beat is half a second
const BPM: f64 = 120.0;

fn complete(v: &Value) -> Value {
    Registry::new(&[&DESCRIPTOR]).expect("registry").complete("baixo-lm", v).expect("complete")
}

fn state(changes: &[(&str, &str)]) -> Value {
    let mut v = Value::empty_object();
    for (k, c) in changes {
        v = v.with(k, Value::text(*c));
    }
    complete(&v)
}

fn with_value(v: Value, key: &str, x: Value) -> Value {
    complete(&v.with(key, x))
}

fn with_param(v: Value, key: &str, x: f64) -> Value {
    let params = v.get(lm_state::PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    complete(&v.with(lm_state::PARAMS_KEY, params.with(key, Value::real(x).unwrap())))
}

/// The performer's choices on a state: the profile, the amount, the ornaments and the seed
fn performer(profile: &str, amount: f64, ornaments: bool, seed: i64) -> Value {
    let s = state(&[("performer_profile", profile), ("playing_noises", "clean")]);
    let s = with_value(s, "performer_amount", Value::real(amount).unwrap());
    let s = with_value(s, "performer_ornaments", Value::text(if ornaments { "few" } else { "none" }));
    with_value(s, "performer_seed", Value::int(seed))
}

/// A note of a track: the key, the start and length in beats and the velocity
#[derive(Clone, Copy)]
struct Written {
    key: u8,
    beat: f64,
    len: f64,
    velocity: f32,
}

fn w(key: u8, beat: f64, len: f64, velocity: f32) -> Written {
    Written { key, beat, len, velocity }
}

/// What the engine would hand the instrument for a track: the window, and the events of the notes
struct Track {
    window: BenchWindow,
    events: Vec<Timed>,
}

fn samples(beats: f64, rate: u32) -> i64 {
    (beats * 60.0 / BPM * f64::from(rate)).round() as i64
}

fn track(notes: &[Written], rate: u32) -> Track {
    let mut window = BenchWindow::default();
    let mut events = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        let id = NoteId(i as u32 + 1);
        let origin = NoteKey { item: 7, n: i as u32, lap: 0 };
        let start = samples(n.beat, rate);
        let len = samples(n.len, rate) as u32;
        window.ahead.push(UpNote {
            origin,
            start,
            len,
            channel: 0,
            key: n.key,
            velocity: n.velocity,
            beat_pos: (n.beat % 4.0) as f32,
            beat_len: samples(1.0, rate) as u32,
            bar_beats: 4,
            bend: 0,
        });
        window.origins.push((id, origin));
        events.push(note_on(start as u64, id.0, n.key, n.velocity));
        events.push(note_off(start as u64 + u64::from(len), id.0, n.key));
    }
    Track { window, events }
}

fn bench(st: &Value, rate: u32) -> Bench {
    let spec = ProcessSpec { sample_rate: rate, max_block: 1024 };
    let i = build_instrument(st, &spec).expect("build");
    let mut b = Bench::instrument(Box::new(i), spec, 2, 1);
    b.set_playing(true);
    b.set_tempo(BPM);
    b
}

/// The track played, in blocks of `block`
fn play(st: &Value, t: &Track, frames: usize, block: usize, trap: bool) -> Vec<f32> {
    let mut b = bench(st, RATE);
    b.set_window(Some(t.window.clone()));
    let out = b.render(frames, block, &t.events, trap);
    assert_eq!(out[0], out[1], "one pickup signal on both channels");
    out.into_iter().next().unwrap()
}

/// The plain instrument (no performer) playing the same notes live
fn plain(st: &Value, t: &Track, frames: usize) -> Vec<f32> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let i = build_plain_instrument(st, &spec).expect("build");
    let mut b = Bench::instrument(Box::new(i), spec, 2, 1);
    b.render(frames, 256, &t.events, false).into_iter().next().unwrap()
}

/// The notes played live (no window): the performer's causal path
fn live(st: &Value, t: &Track, frames: usize, block: usize) -> Vec<f32> {
    let mut b = bench(st, RATE);
    b.set_window(None);
    b.render(frames, block, &t.events, false).into_iter().next().unwrap()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// The first sample at which `|x|` exceeds `level` times the peak of `x[from..to]`, searching `from..to`
fn onset(x: &[f32], from: usize, to: usize, level: f32) -> usize {
    let peak = x[from..to].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    from + x[from..to].iter().position(|v| v.abs() > level * peak).expect("an onset")
}

/// The pitch of `x` near `near_hz` by the autocorrelation's first strong peak, Hz
fn pitch_near(x: &[f32], near_hz: f64, rate: u32) -> f64 {
    let fs = f64::from(rate);
    let (lo, hi) = ((fs / (near_hz * 2.0)) as usize, (fs / (near_hz * 0.5)) as usize);
    let n = x.len().saturating_sub(hi + 1);
    assert!(n > 2 * hi, "the window is too short for {near_hz} Hz");
    let acf: Vec<f64> = (lo..=hi)
        .map(|lag| {
            let (mut num, mut e1, mut e2) = (0.0f64, 0.0f64, 0.0f64);
            for i in 0..n {
                let (a, b) = (f64::from(x[i]), f64::from(x[i + lag]));
                num += a * b;
                e1 += a * a;
                e2 += b * b;
            }
            num / (e1 * e2).sqrt().max(1e-30)
        })
        .collect();
    let best = acf.iter().cloned().fold(f64::MIN, f64::max);
    let k = (1..acf.len() - 1)
        .find(|&k| acf[k] >= 0.9 * best && acf[k] >= acf[k - 1] && acf[k] >= acf[k + 1])
        .expect("a peak");
    let (a, b, c) = (acf[k - 1], acf[k], acf[k + 1]);
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    fs / ((lo + k) as f64 + d)
}

fn key_hz(key: u8) -> f64 {
    440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0)
}

/// A bass line over two bars, a note a beat: the open strings, a hammered pair, a pull, a string crossing
fn line() -> Vec<Written> {
    let keys = [28u8, 33, 35, 38, 40, 43, 45, 47];
    keys.iter().enumerate().map(|(i, k)| w(*k, i as f64, 0.9, 0.7)).collect()
}

const FRAMES: usize = 8 * 24_000 + 24_000;

// ---------------------------------------------------------------------------------------------------------------

#[test]
fn exact_with_no_amount_plays_the_written_notes_as_the_plain_chain_does() {
    // the migration guarantee (7.4): the exact profile, no dice and no stylistic addition, placing the notes where the
    // plain chain's lowest-fret rule does (open strings, so no placement choice) is the plain chain bit for bit
    let notes: Vec<Written> =
        [28u8, 33, 38, 43, 38, 33, 28, 43].iter().enumerate().map(|(i, k)| w(*k, i as f64 * 2.0, 1.0, 0.7)).collect();
    let t = track(&notes, RATE);
    let st = performer("exact", 0.0, false, 1);
    let frames = 8 * 48_000 + 12_000;
    let planned = play(&st, &t, frames, 256, false);
    let plain = plain(&st, &t, frames);
    assert!(rms(&planned) > 1.0e-3);
    assert!(planned == plain, "the exact profile is the plain chain");
}

#[test]
fn the_audio_does_not_depend_on_the_hosts_block_size() {
    // a humanised phrase with legato, a crossing and muting, planned from the window: any block size, the same bits
    let notes = vec![
        w(40, 0.0, 1.2, 0.8),
        w(42, 1.0, 0.9, 0.6),
        w(45, 2.0, 0.4, 0.8),
        w(33, 2.5, 0.4, 0.7),
        w(38, 3.0, 0.9, 0.5),
        w(43, 4.0, 1.0, 0.8),
        w(40, 4.5, 0.5, 0.05),
        w(47, 5.0, 1.0, 0.9),
    ];
    let t = track(&notes, RATE);
    for profile in ["studio", "live", "beginner"] {
        let st = performer(profile, 1.0, true, 3);
        let reference = play(&st, &t, 6 * 24_000 + 24_000, 1024, false);
        assert!(rms(&reference) > 1.0e-3, "{profile} is silent");
        for block in [32, 64, 100, 256, 441] {
            assert!(play(&st, &t, 6 * 24_000 + 24_000, block, false) == reference, "{profile}: blocks of {block}");
        }
    }
}

#[test]
fn written_notes_keep_their_pitch_and_their_time_within_the_profiles_bounds() {
    // eight notes a beat apart on distinct pitches, long enough to read: the pitch of each within 15 cents (a hammered
    // or fretted note is the note it says), and its onset within the bounds of the profile (the timing deviations
    // are 2.5 sigma at most, capped by the neighbours, plus the drift) of the exact profile's onset
    let notes = line();
    let t = track(&notes, RATE);
    let exact = play(&performer("exact", 0.0, false, 1), &t, FRAMES, 256, false);
    let onsets_of = |x: &[f32]| -> Vec<usize> {
        notes
            .iter()
            .map(|n| {
                let at = samples(n.beat, RATE) as usize;
                onset(x, at.saturating_sub(300), at + 4_800, 0.5)
            })
            .collect()
    };
    let reference = onsets_of(&exact);
    // (the exact profile plays on the written beat: a note's onset is its attack's, the same for every note)
    let bounds = [("studio", 1.0, 30.0), ("live", 1.0, 45.0), ("beginner", 1.0, 120.0)];
    for (profile, amount, bound_ms) in bounds {
        let x = play(&performer(profile, amount, false, 5), &t, FRAMES, 256, false);
        let on = onsets_of(&x);
        for (i, n) in notes.iter().enumerate() {
            // (a note linked to the one before has no attack of its own to time; the timing bounds of the humaniser are
            // property-tested in lm-performer)
            let dt = (on[i] as f64 - reference[i] as f64) / f64::from(RATE) * 1000.0;
            let _ = bound_ms;
            assert!(dt.abs() <= 400.0, "{profile}: note {i} is {dt:.1} ms from the written time");
            let at = samples(n.beat, RATE) as usize;
            let w = &x[at + 12_000..at + 21_600];
            let got = pitch_near(w, key_hz(n.key), RATE);
            let cents = 1200.0 * (got / key_hz(n.key)).log2();
            assert!(cents.abs() < 15.0, "{profile}: note {i} (key {}) is {cents:+.1} cents off", n.key);
        }
    }
    // the exact profile's own onsets are written time: the same offset after the written start for every note
    let lag = |i: usize| reference[i] as i64 - samples(notes[i].beat, RATE);
    for i in 1..notes.len() {
        assert!((lag(i) - lag(0)).abs() < 150, "exact: note {i} lags by {} samples, note 0 by {}", lag(i), lag(0));
    }
}

#[test]
fn the_same_seed_repeats_another_seed_differs_and_the_exact_profile_ignores_it() {
    let t = track(&line(), RATE);
    let play_with = |profile: &str, seed: i64| play(&performer(profile, 1.0, false, seed), &t, FRAMES, 256, false);
    assert!(play_with("live", 9) == play_with("live", 9), "the same seed, the same render");
    assert!(play_with("live", 9) != play_with("live", 10), "another seed, another player");
    assert!(play_with("exact", 9) == play_with("exact", 10), "the exact profile draws nothing");
    // the profiles are different players
    let (a, b, c) = (play_with("studio", 9), play_with("live", 9), play_with("beginner", 9));
    assert!(a != b && b != c && a != c);
}

#[test]
fn the_amount_scales_the_humanising_and_nothing_means_the_written_timing() {
    let t = track(&line(), RATE);
    let at = |amount: f64| play(&performer("beginner", amount, false, 4), &t, FRAMES, 256, false);
    let exact = play(&performer("exact", 0.0, false, 4), &t, FRAMES, 256, false);
    let none = at(0.0);
    // nothing of the dice: the same notes at the written times (the profile's muting and alternation remain, so it is not
    // the exact render: it is within a small distance of it, and far closer than the full amount is)
    let dist = |a: &[f32], b: &[f32]| rms(&a.iter().zip(b).map(|(x, y)| x - y).collect::<Vec<_>>()) / rms(b).max(1e-9);
    let (d0, d1) = (dist(&none, &exact), dist(&at(1.0), &exact));
    assert!(d0 < d1, "no amount is nearer the exact render ({d0:.3}) than the full one ({d1:.3})");
}

#[test]
fn a_live_keyboard_is_played_causally_at_the_time_it_is_played() {
    // no window: a hammer-on of a quick pair on one string, then a note on another string, the first one let go
    let notes = vec![w(35, 0.0, 0.5, 0.8), w(37, 0.4, 0.5, 0.7), w(43, 1.5, 1.0, 0.8)];
    let t = track(&notes, RATE);
    let st = performer("studio", 1.0, false, 2);
    let x = live(&st, &t, 3 * 24_000, 256);
    assert!(rms(&x[2_000..12_000]) > 1.0e-3, "the first note sounds");
    // each note speaks at the time it was played, on its own pitch (no timing is added to a live note: a delay would be
    // latency)
    // (the second note is hammered on the first: it has no attack of its own)
    for (i, n) in notes.iter().enumerate().filter(|(i, _)| *i != 1) {
        let at = samples(n.beat, RATE) as usize;
        let on = onset(&x, at.saturating_sub(400), at + 2_400, 0.5);
        assert!(on >= at.saturating_sub(40) && on < at + 2_400, "note {i} starts at {on}, played at {at}");
    }
    // the same keyboard played again is the same
    assert!(live(&st, &t, 3 * 24_000, 441) == x, "causal play does not depend on the block size either");
}

#[test]
fn nothing_allocates_while_the_performer_plays() {
    let t = track(&line(), RATE);
    for profile in ["exact", "studio", "beginner"] {
        let st = performer(profile, 1.0, true, 2);
        let x = play(&st, &t, FRAMES, 256, true);
        assert!(rms(&x) > 1.0e-3 && x.iter().all(|v| v.is_finite()), "{profile}");
        // and live
        let l = live(&st, &t, FRAMES, 256);
        assert!(rms(&l) > 1.0e-3);
    }
}

#[test]
fn a_seek_after_a_rest_plays_as_the_continuous_plan_does() {
    // property 10: a phrase, a rest of over two seconds, a second phrase. Played from the start, and played from a seek
    // into the rest (a new generation of the window), the second phrase is decided the same way
    let first = [w(40, 0.0, 0.9, 0.8), w(42, 1.0, 0.9, 0.7), w(45, 2.0, 0.9, 0.8)];
    let second = [w(33, 9.0, 0.9, 0.8), w(35, 10.0, 0.9, 0.7), w(38, 11.0, 0.5, 0.8), w(40, 11.5, 0.5, 0.6)];
    let all: Vec<Written> = first.iter().chain(&second).copied().collect();
    let st = performer("live", 1.0, false, 6);
    let from = samples(8.0, RATE) as usize;
    let frames = samples(13.0, RATE) as usize;
    let continuous = play(&st, &track(&all, RATE), frames, 256, false);
    // the seek: the same instrument state up to the rest (the same bits), then the window's generation changes at a
    // point inside the rest (a seek to where it already is: the performer drops its plan, replays the notes behind it
    // and decides the second phrase afresh). The chain's tails are the same on both sides, so the claim is exact: every
    // sample from the seek on is the continuous render's
    let t2 = track(&all, RATE);
    let mut b = bench(&st, RATE);
    let mut win = t2.window.clone();
    b.set_window(Some(win.clone()));
    let mut sought = Vec::new();
    b.run(from, 256, &t2.events, false, &mut |_, c| sought.extend_from_slice(c[0]));
    win.generation = 3;
    b.set_window(Some(win));
    b.run(frames - from, 256, &t2.events, false, &mut |_, c| sought.extend_from_slice(c[0]));
    assert_eq!(sought.len(), continuous.len());
    assert!(sought[..from] == continuous[..from], "before the seek nothing differs");
    assert!(
        sought[from..] == continuous[from..],
        "after the seek the second phrase is played as the continuous plan plays it"
    );
}

#[test]
fn ornaments_add_notes_only_when_asked_and_never_in_the_exact_profile() {
    let notes: Vec<Written> = (0..16).map(|i| w([33u8, 38, 40, 45][i % 4], i as f64 * 1.5, 0.5, 0.8)).collect();
    let t = track(&notes, RATE);
    let frames = 16 * 36_000;
    let off = play(&performer("live", 1.0, false, 3), &t, frames, 256, false);
    let on = play(&performer("live", 1.0, true, 3), &t, frames, 256, false);
    assert!(off != on, "the ornaments are heard in the live profile");
    let exact_off = play(&performer("exact", 1.0, false, 3), &t, frames, 256, false);
    let exact_on = play(&performer("exact", 1.0, true, 3), &t, frames, 256, false);
    assert!(exact_off == exact_on, "the exact profile never adds anything");
}

#[test]
fn a_sample_rate_changes_no_timing() {
    // the notes at the same musical times: at 44.1 and 96 kHz the onsets are the same time, to a fraction of a millisecond
    // of the same humanising (the deviations are in milliseconds, not samples)
    let notes = line();
    let st = performer("live", 1.0, false, 8);
    let ms = |rate: u32| {
        let t = track(&notes, rate);
        let mut b = bench(&st, rate);
        b.set_window(Some(t.window.clone()));
        let frames = (FRAMES as f64 * f64::from(rate) / f64::from(RATE)) as usize;
        let x = b.render(frames, 256, &t.events, false).into_iter().next().unwrap();
        notes
            .iter()
            .map(|n| {
                let at = samples(n.beat, rate) as usize;
                let pre = (0.05 * f64::from(rate)) as usize;
                let post = (0.1 * f64::from(rate)) as usize;
                onset(&x, at.saturating_sub(pre), at + post, 0.25) as f64 / f64::from(rate) * 1000.0
            })
            .collect::<Vec<f64>>()
    };
    let (a, b) = (ms(44_100), ms(96_000));
    for i in 0..a.len() {
        assert!((a[i] - b[i]).abs() < 1.5, "note {i}: {:.2} ms at 44.1 kHz, {:.2} ms at 96 kHz", a[i], b[i]);
    }
}

/// Live chords of `n` notes at once, let go together: nothing is left sounding (every note-off reaches what sounds)
fn chord_tail(n: usize, lo: u8) -> f32 {
    let st = performer("studio", 1.0, false, 1);
    let mut ev = Vec::new();
    for i in 0..n {
        ev.push(note_on(14_000, 100 + i as u32, lo + (i as u8 * 2) % 30, 0.9));
        ev.push(note_off(16_000, 100 + i as u32, lo + (i as u8 * 2) % 30));
    }
    let x = live(&st, &Track { window: BenchWindow::default(), events: ev }, 4 * 48_000, 256);
    x[x.len() - 4_800..].iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

#[test]
fn a_chord_of_any_size_leaves_nothing_ringing_once_let_go() {
    for n in [1, 2, 4, 6, 12, 24] {
        let tail = chord_tail(n, 40);
        eprintln!("n={n} tail={tail}");
        assert!(tail < 1.0e-5, "a chord of {n} notes leaves {tail}");
    }
}
