//! Tape echo: the contract, and what the unit does (a loop of tape, one record head and three playback heads,
//! the tape's speed as the repeat time, intensity into self-oscillation, wow and flutter, head bump and loss that
//! grow with each repeat, the record amplifier's soft clip, hiss; docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::tape_echo::DESCRIPTOR, "tapeecho");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::tape_echo::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, harmonics, rms, sane, tone};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

fn lin(level: f32) -> f32 {
    NOMINAL * 10f32.powf(level / 20.0)
}

/// A sine of `hz` at `level` dB re 0 VU, at the rate `rate`
fn sine_at(hz: f32, level: f32, frame: u64, rate: u32) -> f32 {
    lin(level) * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

fn sine(hz: f32, level: f32, frame: u64) -> f32 {
    sine_at(hz, level, frame, RATE)
}

/// The unit's output for any source, with the head select `heads`, the sync `sync` at the tempo `bpm`, at the rate
/// `rate`; `events` change parameters while it plays
#[allow(clippy::too_many_arguments)]
fn run_full(
    channels: u16,
    heads: &str,
    sync: &str,
    bpm: f64,
    rate: u32,
    params: &[(&str, f64)],
    frames: usize,
    events: &[Timed],
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("heads", Value::text(heads)).with("sync", Value::text(sync));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, source);
    bench.set_tempo(bpm);
    bench.render(frames, 256, events, false)
}

fn run(
    channels: u16,
    heads: &str,
    params: &[(&str, f64)],
    frames: usize,
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    run_full(channels, heads, "free", 120.0, RATE, params, frames, &[], f)
}

/// A 2 kHz burst of 5 ms (a Hann window) at 0 VU starting at frame 0
fn burst(n: u64, _ch: usize) -> f32 {
    const LEN: u64 = 240;
    if n >= LEN {
        return 0.0;
    }
    let w = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / LEN as f64).cos();
    (NOMINAL as f64 * w * (n as f64 * 2000.0 * std::f64::consts::TAU / f64::from(RATE)).sin()) as f32
}

/// The place (in seconds, to a tenth of a sample) of the burst in `x` near `near` seconds, by correlation with the
/// burst's own shape, and its size (the correlation's peak over the burst's energy: 1 for a copy)
fn find_burst(x: &[f32], near: f32, within: f32, rate: u32) -> (f32, f32) {
    let template: Vec<f32> = (0..240).map(|n| burst(n, 0)).collect();
    let energy: f32 = template.iter().map(|v| v * v).sum();
    let (from, to) = (((near - within) * rate as f32) as usize, ((near + within) * rate as f32) as usize);
    let corr = |n: usize| -> f32 { template.iter().zip(&x[n..]).map(|(a, b)| a * b).sum::<f32>() / energy };
    let best = (from..to.min(x.len() - 240)).max_by(|a, b| corr(*a).abs().partial_cmp(&corr(*b).abs()).unwrap()).unwrap();
    let (a, b, c) = (corr(best - 1).abs(), corr(best).abs(), corr(best + 1).abs());
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
    ((best as f32 + shift) / rate as f32, b)
}

#[test]
fn the_first_head_repeats_after_the_set_time() {
    for ms in [60.0, 180.0, 400.0] {
        let out = run(2, "h1", &[("repeat", ms), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)], 96_000, burst);
        let (at, size) = find_burst(&out[0], ms as f32 * 0.001, 0.02, RATE);
        println!("repeat {ms} ms: first echo at {:.3} ms, size {size:.3}", at * 1000.0);
        assert!((at * 1000.0 - ms as f32).abs() < 0.5, "{ms} ms: {}", at * 1000.0);
    }
}

/// A Hann-windowed burst of `hz` and `len` frames at `level` dB re 0 VU starting at frame 0
fn tone_burst(hz: f32, len: u64, level: f32) -> impl Fn(u64, usize) -> f32 + 'static {
    move |n, _| {
        if n >= len {
            return 0.0;
        }
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / len as f64).cos();
        (f64::from(lin(level)) * w * (n as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin()) as f32
    }
}

/// The peak of `x` (dB re 0 VU) within `half` seconds of `at` seconds
fn peak_near(x: &[f32], at: f32, half: f32) -> f32 {
    let (a, b) = (((at - half) * RATE as f32) as usize, ((at + half) * RATE as f32) as usize);
    db(x[a..b.min(x.len())].iter().fold(0.0f32, |m, v| m.max(v.abs())) / NOMINAL)
}

/// Which heads are heard: the echoes of a burst at 100 ms, 200 ms and 300 ms (and nothing else), for each select
#[test]
fn the_head_select_picks_which_heads_are_heard() {
    let cases = [
        ("h1", [true, false, false]),
        ("h2", [false, true, false]),
        ("h3", [false, false, true]),
        ("h12", [true, true, false]),
        ("h13", [true, false, true]),
        ("h23", [false, true, true]),
        ("h123", [true, true, true]),
    ];
    for (heads, on) in cases {
        let out = run(2, heads, &[("repeat", 100.0), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)], 48_000, burst);
        for (k, expected) in on.iter().enumerate() {
            let (at, size) = find_burst(&out[0], 0.1 * (k + 1) as f32, 0.01, RATE);
            println!("{heads}: head {} at {:.2} ms, size {size:.3}", k + 1, at * 1000.0);
            if *expected {
                assert!(size > 0.55, "{heads} head {}: {size}", k + 1);
                assert!((at * 1000.0 - 100.0 * (k + 1) as f32).abs() < 0.5, "{heads} head {}: {}", k + 1, at * 1000.0);
            } else {
                assert!(size < 0.06, "{heads} head {} is off: {size}", k + 1);
            }
        }
    }
}

/// The repeats of the loop keep their time (the record chain's delay is taken out of the loop): with INTENSITY at 6
/// the sixth repeat of a 100 ms head is at 600 ms, within half a millisecond
#[test]
fn the_repeats_keep_their_time() {
    let out = run(2, "h1", &[("repeat", 100.0), ("intensity", 6.0), ("wow", 0.0), ("flutter", 0.0)], 72_000, burst);
    for k in 1..=6 {
        let (at, size) = find_burst(&out[0], 0.1 * k as f32, 0.02, RATE);
        println!("repeat {k}: {:.3} ms, size {size:.3}", at * 1000.0);
        assert!((at * 1000.0 - 100.0 * k as f32).abs() < 0.5, "repeat {k} at {}", at * 1000.0);
    }
}

/// INTENSITY 0 gives one echo and nothing after it; INTENSITY 5 gives repeats that fall by a steady step
#[test]
fn intensity_sets_how_many_repeats() {
    let none = run(2, "h1", &[("repeat", 100.0), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)], 48_000, burst);
    let (_, second) = find_burst(&none[0], 0.2, 0.02, RATE);
    assert!(second < 0.05, "a second repeat at intensity 0: {second}");
    let some = run(2, "h1", &[("repeat", 100.0), ("intensity", 5.0), ("wow", 0.0), ("flutter", 0.0)], 48_000, burst);
    let sizes: Vec<f32> = (1..=4).map(|k| find_burst(&some[0], 0.1 * k as f32, 0.02, RATE).1).collect();
    println!("intensity 5, repeats: {sizes:?}");
    for w in sizes.windows(2) {
        let step = db(w[1] / w[0]);
        assert!(step < -5.0 && step > -13.0, "the step between repeats is {step} dB");
    }
}

/// The repeats grow darker with every trip round the loop: a 5 kHz burst falls farther than a 400 Hz one at each
/// repeat (measured, INTENSITY 6 and 100 ms: the difference is 3.6, 7.3 and 10.6 dB at the first three repeats)
#[test]
fn the_repeats_darken_one_by_one() {
    let params = [("repeat", 100.0), ("intensity", 6.0), ("wow", 0.0), ("flutter", 0.0)];
    let low = run(2, "h1", &params, 48_000, tone_burst(400.0, 960, -6.0));
    let high = run(2, "h1", &params, 48_000, tone_burst(5000.0, 960, -6.0));
    let gap: Vec<f32> =
        (1..=3).map(|k| peak_near(&low[0], 0.1 * k as f32 + 0.01, 0.015) - peak_near(&high[0], 0.1 * k as f32 + 0.01, 0.015)).collect();
    println!("400 Hz over 5 kHz at repeats 1 to 3 (the fourth is in the hiss): {gap:?} dB");
    for w in gap.windows(2) {
        assert!(w[1] - w[0] > 2.5, "the repeats darken by {} dB a trip", w[1] - w[0]);
    }
}

/// The steady response of one echo (no feedback): the head bump at the lows, the loss at the top, and the loss
/// follows the tape speed (a fast tape is brighter) and TONE
#[test]
fn the_head_bump_and_the_loss() {
    let level = |hz: f32, params: &[(&str, f64)]| {
        let mut p = vec![("repeat", 200.0), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)];
        p.extend_from_slice(params);
        let out = run(2, "h1", &p, 144_000, move |n, _| sine(hz, -12.0, n));
        db(tone(&out[0], hz, 96_000) / lin(-12.0))
    };
    let (bump, ref_1k, five, ten) = (level(85.0, &[]), level(1000.0, &[]), level(5000.0, &[]), level(10_000.0, &[]));
    println!("85 Hz {bump:.2}, 1 kHz {ref_1k:.2}, 5 kHz {five:.2}, 10 kHz {ten:.2} dB");
    assert!(bump - ref_1k > 1.2 && bump - ref_1k < 3.0, "the bump is {}", bump - ref_1k);
    assert!(five - ref_1k < -2.5 && five - ref_1k > -6.0, "5 kHz is {}", five - ref_1k);
    assert!(ten - ref_1k < -9.0, "10 kHz is {}", ten - ref_1k);
    let fast = level(5000.0, &[("repeat", 40.0)]);
    let slow = level(5000.0, &[("repeat", 500.0)]);
    println!("5 kHz at 40 ms {fast:.2}, at 500 ms {slow:.2}");
    assert!(fast > five + 1.0 && slow < five - 1.0, "fast {fast} slow {slow} middle {five}");
    let dark = level(5000.0, &[("tone", 0.0)]);
    let bright = level(5000.0, &[("tone", 10.0)]);
    println!("5 kHz at tone 0 {dark:.2}, at 10 {bright:.2}");
    assert!(dark < five - 3.0 && bright > five + 2.0);
}

/// The record amplifier and the tape: at 0 VU a second harmonic leads (the transistor stage's lopsided clip) with a
/// third from the tape; pushed 12 dB the tape's third rises and the echo grows by less than the push
#[test]
fn the_record_chain_distorts_as_it_should() {
    let params = [("repeat", 100.0), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)];
    let measure_at = |record: f64| {
        let mut p = params.to_vec();
        p.push(("record", record));
        let out = run(2, "h1", &p, 144_000, move |n, _| sine(1000.0, 0.0, n));
        let (h2, h3) = harmonics(&out[0], 1000.0, 96_000);
        (db(tone(&out[0], 1000.0, 96_000) / NOMINAL), h2, h3)
    };
    let (g0, h2, h3) = measure_at(0.0);
    let (g12, h2p, h3p) = measure_at(12.0);
    println!("0 VU: gain {g0:.2} dB, 2nd {:.3} %, 3rd {:.3} %", h2 * 100.0, h3 * 100.0);
    println!("+12 dB: gain {g12:.2} dB, 2nd {:.3} %, 3rd {:.3} %", h2p * 100.0, h3p * 100.0);
    assert!(h2 > h3 && h2 > 0.002 && h2 < 0.02, "second harmonic {h2}");
    assert!(h3 > 0.001, "third harmonic {h3}");
    assert!(h3p > 3.0 * h3, "pushed third {h3p}");
    assert!(g12 - g0 < 12.0 - 3.0, "the push gives {} dB", g12 - g0);
}

/// The tape's hiss and the output: silence in, the floor out; LEVEL takes it down; the dry only comes with ECHO ONLY
/// off
#[test]
fn the_floor_the_level_and_echo_only() {
    let floor = measure::noise_dbfs(&DESCRIPTOR, &[]);
    println!("floor {floor:.1} dBFS");
    assert!(floor > -76.0 && floor < -64.0, "floor {floor}");
    let low = measure::noise_dbfs(&DESCRIPTOR, &[("level", -20.0)]);
    assert!((low - (floor - 20.0)).abs() < 1.0, "level -20: {low}");
    // before the first repeat: echo only has nothing, mix has the dry
    let echo = run(2, "h1", &[("repeat", 400.0)], 14_400, |n, _| sine(1000.0, 0.0, n));
    let mix = run(2, "h1", &[("repeat", 400.0), ("echoonly", 0.0)], 14_400, |n, _| sine(1000.0, 0.0, n));
    println!("echo only {:.1} dBFS, mix {:.1} dBFS", db(rms(&echo[0], 4800)), db(rms(&mix[0], 4800)));
    assert!(db(rms(&echo[0], 4800)) < -62.0);
    assert!((rms(&mix[0], 4800) - NOMINAL / 2f32.sqrt()).abs() < 0.002);
}

/// The longest loop at full INTENSITY, all heads on, the record level up and the output up: 30 s of sound that
/// starts from a burst and sustains itself. It sings (the last seconds are loud and steady) and never passes full
/// scale
#[test]
fn self_oscillation_stays_bounded_over_thirty_seconds() {
    let seconds = 30;
    let cases: [(&str, &[(&str, f64)]); 3] = [
        ("h1", &[("intensity", 10.0), ("repeat", 180.0)]),
        ("h123", &[("intensity", 10.0), ("repeat", 40.0), ("record", 24.0), ("level", 6.0), ("echoonly", 0.0)]),
        ("h123", &[("intensity", 10.0), ("repeat", 600.0), ("tone", 10.0), ("level", 6.0)]),
    ];
    for (heads, params) in cases {
        let out = run(2, heads, params, seconds * RATE as usize, tone_burst(1000.0, 4800, 0.0));
        assert!(sane(&out));
        let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
        let early = db(rms(&out[0][..], 0));
        let last = &out[0][(seconds - 5) * RATE as usize..];
        let (last_rms, last_peak) = (db(rms(last, 0)), db(last.iter().fold(0.0f32, |m, v| m.max(v.abs()))));
        println!("{heads} {params:?}: peak {peak:.3} ({:.1} dBFS), whole {early:.1}, last 5 s rms {last_rms:.1} dBFS peak {last_peak:.1}", db(peak));
        assert!(peak < 1.0 || params.iter().any(|(k, _)| *k == "echoonly"), "peak {peak}");
        assert!(peak < 1.5, "peak {peak}");
        assert!(last_rms > -30.0, "it does not sing: {last_rms}");
    }
}

/// Where the loop starts to ring: after a burst, the last second 20 s later at INTENSITY 6 to 9 (the head bump's
/// +2 dB makes the loop pass unity at the lows first, at about 7.4, and the mids follow at 8.6)
#[test]
fn the_loop_rings_only_near_the_top_of_the_knob() {
    let mut tails = Vec::new();
    for i in [6.0, 7.0, 7.8, 8.4, 9.0, 10.0] {
        let out = run(2, "h1", &[("intensity", i), ("repeat", 180.0)], 20 * RATE as usize, tone_burst(1000.0, 4800, 0.0));
        assert!(sane(&out));
        tails.push(db(rms(&out[0][19 * RATE as usize..], 0)));
    }
    println!("last second at intensity 6, 7, 7.8, 8.4, 9, 10: {tails:?} dBFS");
    assert!(tails[0] < -62.0 && tails[1] < -62.0, "{tails:?}");
    assert!(tails[4] > -30.0 && tails[5] > -30.0, "{tails:?}");
}

/// Instants and frequencies of the positive-going zero crossings of `x` in the frames `from..to`, and the pitch over
/// every ten cycles (Hz, at the middle instant, s)
fn pitch_track(x: &[f32], from: usize, to: usize) -> Vec<(f32, f32)> {
    let mut crossings = Vec::new();
    for i in from.max(1)..to.min(x.len()) {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            crossings.push((i - 1) as f32 + (-x[i - 1]) / (x[i] - x[i - 1]));
        }
    }
    crossings
        .windows(11)
        .map(|w| ((0.5 * (w[0] + w[10])) / RATE as f32, 10.0 / (w[10] - w[0]) * RATE as f32))
        .collect()
}

/// The largest step between samples of `x` from `from` to `to`, as a fraction of its own peak
fn largest_step(x: &[f32], from: usize, to: usize) -> f32 {
    let peak = x[from..to].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    x[from..to].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs())) / peak
}

/// A knob that moves the tape: the repeat time halves at 2 s, and what the first head plays glides in pitch (up, as
/// a tape sped up, then back to the pitch of the tone) with no step or click anywhere
#[test]
fn moving_the_speed_glides_the_pitch_without_a_click() {
    let events = [measure::change(&DESCRIPTOR, "repeat", 90.0, 96_000)];
    let params = [("repeat", 180.0), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0), ("level", -6.0)];
    let out = run_full(2, "h1", "free", 120.0, RATE, &params, 288_000, &events, |n, _| sine(1000.0, 0.0, n));
    let track = pitch_track(&out[0], 48_000, 280_000);
    let top = track.iter().fold(0.0f32, |m, (_, f)| m.max(*f));
    let before = track.iter().filter(|(t, _)| *t < 1.9).map(|(_, f)| *f).sum::<f32>() / track.iter().filter(|(t, _)| *t < 1.9).count() as f32;
    let after = track.iter().filter(|(t, _)| *t > 5.0).map(|(_, f)| *f).sum::<f32>() / track.iter().filter(|(t, _)| *t > 5.0).count() as f32;
    let step = largest_step(&out[0], 48_000, 280_000);
    println!("pitch before {before:.1} Hz, highest in the glide {top:.1} Hz, after {after:.1} Hz; largest step {step:.3}");
    assert!((before - 1000.0).abs() < 2.0 && (after - 1000.0).abs() < 2.0);
    assert!(top > 1150.0, "the glide reaches {top}");
    assert!(step < 0.3, "step {step}");
    // the other way, and the whole range at once
    for (from, to) in [(90.0, 180.0), (40.0, 600.0), (600.0, 40.0)] {
        let events = [measure::change(&DESCRIPTOR, "repeat", to as f32, 96_000)];
        let params = [("repeat", from), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0), ("level", -6.0)];
        let out = run_full(2, "h1", "free", 120.0, RATE, &params, 288_000, &events, |n, _| sine(500.0, 0.0, n));
        let step = largest_step(&out[0], 48_000, 280_000);
        println!("{from} -> {to} ms: largest step {step:.3}");
        // (a sine of 500 Hz steps 0.065 of its peak between samples; the pitch moves by up to 15 times)
        assert!(step < if (to / from).max(from / to) > 5.0 { 1.0 } else { 0.4 }, "{from} -> {to}: {step}");
    }
}

/// The largest relative deviation of the pitch of a steady 1 kHz tone through head 1, over `from` to `to` seconds
fn pitch_wobble(params: &[(&str, f64)]) -> f32 {
    let mut p = vec![("repeat", 180.0), ("intensity", 0.0), ("level", -6.0)];
    p.extend_from_slice(params);
    let out = run(2, "h1", &p, 480_000, |n, _| sine(1000.0, 0.0, n));
    let track = pitch_track(&out[0], 48_000, 470_000);
    track.iter().fold(0.0f32, |m, (_, f)| m.max((f / 1000.0 - 1.0).abs()))
}

/// WOW and FLUTTER bend the pitch of what the heads play: with both at 0 the pitch is steady, WOW alone gives a slow
/// wander, FLUTTER alone a faster one, and the full knobs stay under 1 % (a very tired machine)
#[test]
fn wow_and_flutter_bend_the_pitch() {
    let steady = pitch_wobble(&[("wow", 0.0), ("flutter", 0.0)]);
    let wow = pitch_wobble(&[("wow", 1.0), ("flutter", 0.0)]);
    let flutter = pitch_wobble(&[("wow", 0.0), ("flutter", 1.0)]);
    let half = pitch_wobble(&[("wow", 0.5), ("flutter", 0.0)]);
    println!("steady {:.4} %, wow {:.3} %, wow 0.5 {:.3} %, flutter {:.3} %", steady * 100.0, wow * 100.0, half * 100.0, flutter * 100.0);
    assert!(steady < 0.0005);
    assert!(wow > 0.002 && wow < 0.01, "wow {wow}");
    assert!(flutter > 0.001 && flutter < 0.01, "flutter {flutter}");
    assert!(half < 0.75 * wow && half > 0.3 * wow, "half {half} of {wow}");
}

/// A tempo lock: the first head's time is the note value at the host's tempo, folded by octaves into 40 to 600 ms;
/// free ignores the tempo
#[test]
fn the_repeat_time_follows_the_tempo() {
    let cases = [
        ("quarter", 120.0, 500.0),
        ("quarter", 100.0, 600.0),
        ("quarter", 90.0, 333.33),
        ("dotted_eighth", 120.0, 375.0),
        ("eighth_triplet", 140.0, 142.86),
        ("quarter_triplet", 120.0, 333.33),
        ("sixteenth", 200.0, 75.0),
        ("half", 120.0, 500.0),
        ("eighth", 300.0, 100.0),
        ("sixteenth", 400.0, 75.0),
        ("free", 100.0, 180.0),
    ];
    for (sync, bpm, ms) in cases {
        let out = run_full(2, "h1", sync, bpm, RATE, &[("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)], 72_000, &[], burst);
        let (at, size) = find_burst(&out[0], ms as f32 * 0.001, 0.02, RATE);
        println!("{sync} at {bpm} bpm: {:.3} ms (wanted {ms}), size {size:.3}", at * 1000.0);
        assert!((at * 1000.0 - ms as f32).abs() < 0.5, "{sync} at {bpm}: {}", at * 1000.0);
    }
}

/// The tempo changes while it plays: the tape's speed glides to it (a pitch glide, no step), and the new time holds
#[test]
fn a_tempo_change_glides_the_tape() {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(|n, _| sine(1000.0, 0.0, n))));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let p = Value::empty_object().with("intensity", Value::real(0.0).unwrap()).with("level", Value::real(-6.0).unwrap());
    let state = Value::empty_object().with(PARAMS_KEY, p).with("heads", Value::text("h1")).with("sync", Value::text("quarter"));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let mut bench = Bench::effect(registry.build(d.id, &state, &cx).unwrap(), spec, 2, 0, source);
    bench.set_tempo(120.0);
    let mut out = bench.render(96_000, 256, &[], false)[0].clone();
    bench.set_tempo(200.0);
    out.extend(bench.render(192_000, 256, &[], false)[0].iter());
    let track = pitch_track(&out, 48_000, 280_000);
    let top = track.iter().fold(0.0f32, |m, (_, f)| m.max(*f));
    let step = largest_step(&out, 48_000, 280_000);
    println!("120 -> 200 bpm: the pitch peaks at {top:.0} Hz, largest step {step:.3}");
    assert!(top > 1200.0, "the glide reaches {top}");
    assert!(step < 0.4, "step {step}");
    let (last, _) = (pitch_track(&out, 240_000, 280_000).iter().map(|(_, f)| *f).sum::<f32>(), 0);
    let n = pitch_track(&out, 240_000, 280_000).len() as f32;
    assert!((last / n - 1000.0).abs() < 2.0, "settled at {}", last / n);
}

/// The same time at other sample rates
#[test]
fn the_time_is_the_same_at_any_rate() {
    for rate in [44_100u32, 96_000, 192_000] {
        let out = run_full(2, "h12", "free", 120.0, rate, &[("repeat", 250.0), ("intensity", 0.0)], rate as usize, &[], |n, _| {
            // (the same burst in samples, so it is the burst of the template)
            burst(n, 0)
        });
        let (at, size) = find_burst(&out[0], 0.25, 0.02, rate);
        let (at2, _) = find_burst(&out[0], 0.5, 0.02, rate);
        println!("{rate} Hz: heads at {:.3} and {:.3} ms, size {size:.3}", at * 1000.0, at2 * 1000.0);
        assert!((at * 1000.0 - 250.0).abs() < 0.5 && (at2 * 1000.0 - 500.0).abs() < 1.0, "{rate}: {at} {at2}");
    }
}

/// Moving any knob while the unit plays makes no step: the largest sample-to-sample step of a steady 1 kHz echo
/// stays under that of the tone itself (0.131 of its peak, with the push's own harmonics) wherever the knob goes
#[test]
fn no_knob_clicks() {
    let base = [("repeat", 180.0), ("intensity", 5.0), ("level", -6.0), ("wow", 0.0), ("flutter", 0.0)];
    for (key, to) in [
        ("intensity", 10.0),
        ("intensity", 0.0),
        ("record", 12.0),
        ("record", -12.0),
        ("level", -40.0),
        ("level", 6.0),
        ("wow", 1.0),
        ("flutter", 1.0),
        ("tone", 0.0),
        ("tone", 10.0),
        ("echoonly", 0.0),
    ] {
        let events = [measure::change(&DESCRIPTOR, key, to as f32, 100_001)];
        let out = run_full(2, "h12", "free", 120.0, RATE, &base, 192_000, &events, |n, _| sine(1000.0, -6.0, n));
        let step = largest_step(&out[0], 60_000, 190_000);
        println!("{key} -> {to}: largest step {step:.3}");
        assert!(step < 0.3, "{key} -> {to}: {step}");
    }
}

/// Every knob at each end, the signal 20 dB over 0 VU, on one channel and on two: finite, and the echo never
/// passes full scale
#[test]
fn the_extremes_are_sane() {
    let ends = [
        [("repeat", 40.0), ("intensity", 10.0), ("record", 24.0), ("level", 6.0), ("wow", 1.0), ("flutter", 1.0), ("tone", 10.0)],
        [("repeat", 600.0), ("intensity", 10.0), ("record", 24.0), ("level", 6.0), ("wow", 1.0), ("flutter", 1.0), ("tone", 0.0)],
        [("repeat", 40.0), ("intensity", 0.0), ("record", -12.0), ("level", -60.0), ("wow", 0.0), ("flutter", 0.0), ("tone", 5.0)],
    ];
    for channels in [1u16, 2] {
        for params in ends {
            for heads in ["h1", "h123"] {
                let out = run(channels, heads, &params, 480_000, |n, _| sine(300.0 + (n / 4000 % 7) as f32 * 700.0, 20.0, n));
                assert!(sane(&out), "{channels} channels {heads} {params:?}");
                let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(peak <= 1.0, "{channels} channels {heads} {params:?}: {peak}");
            }
        }
    }
    // a non-finite input stays out
    let out = run(2, "h123", &[("intensity", 9.0)], 96_000, |n, _| if n == 500 { f32::NAN } else if n == 900 { f32::INFINITY } else { burst(n, 0) });
    assert!(sane(&out));
}

/// One channel is one signal: a sine through a mono channel gives the same echo as on a stereo one
#[test]
fn a_mono_channel_is_one_channel() {
    let params = [("repeat", 100.0), ("intensity", 3.0), ("wow", 0.0), ("flutter", 0.0)];
    let stereo = run(2, "h12", &params, 96_000, |n, _| sine(1000.0, 0.0, n));
    let mono = run(1, "h12", &params, 96_000, |n, _| sine(1000.0, 0.0, n));
    assert_eq!(mono.len(), 1);
    let (a, b) = (tone(&stereo[0], 1000.0, 48_000), tone(&mono[0], 1000.0, 48_000));
    println!("stereo {:.3} dB, mono {:.3} dB", db(a / NOMINAL), db(b / NOMINAL));
    assert!((db(a / b)).abs() < 0.2);
}

/// The two sides share one tape but not their sound: a burst on the left only stays on the left
#[test]
fn the_sides_are_their_own_tapes() {
    let out = run(2, "h1", &[("repeat", 100.0), ("intensity", 4.0), ("wow", 0.0), ("flutter", 0.0)], 48_000, |n, ch| if ch == 0 { burst(n, ch) } else { 0.0 });
    let (_, left) = find_burst(&out[0], 0.1, 0.01, RATE);
    let (_, right) = find_burst(&out[1], 0.1, 0.01, RATE);
    println!("left {left:.3}, right {right:.4}");
    assert!(left > 0.8 && right < 0.02);
}

/// The live frame, read the way the window reads it, for each block of 256 frames of a 1 kHz sine at `level` dB:
/// the record peak, the echo peak, the reels' turns, the speed, the heads' bits, the tempo lock
fn frames_of(heads: &str, sync: &str, params: &[(&str, f64)], level: f32, blocks: usize) -> Vec<[f32; 6]> {
    use lm_render::{BlockShape, Buffers, HostOutbox, ProcessContext, Rng, TransportInfo, display_channel};
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("heads", Value::text(heads)).with("sync", Value::text(sync));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let mut processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    assert_eq!(DESCRIPTOR.display.as_ref().unwrap().bytes, 24);
    let (mut writer, mut reader) = display_channel(24);
    let (mut rng, mut host) = (Rng::new(1), HostOutbox::default());
    let shape = BlockShape { inputs: 2, outputs: 2, sidechain: 0, in_place: true };
    let mut out = Vec::new();
    for b in 0..blocks {
        let mut data = vec![0.0f32; 512];
        for i in 0..256 {
            let v = sine(1000.0, level, (b * 256 + i) as u64);
            data[i] = v;
            data[256 + i] = v;
        }
        let transport = TransportInfo {
            sample_rate: RATE,
            playing: true,
            recording: false,
            position: (b * 256) as i64,
            tick: 0,
            ppq: 960,
            bpm: 120.0,
            time_signature: Default::default(),
            frame: (b * 256) as u64,
        };
        let buffers = Buffers::from_block(&mut data, 256, 256, shape);
        let mut cx = ProcessContext {
            frames: 256,
            buffers,
            events: &[],
            transport: &transport,
            rng: &mut rng,
            host: &mut host,
            display: Some(&mut writer),
            upcoming: None,
            origins: &[],
        };
        processor.process(&mut cx);
        let f = reader.read();
        let mut frame = [0.0f32; 6];
        for (i, v) in frame.iter_mut().enumerate() {
            *v = f32::from_le_bytes(f[4 * i..4 * i + 4].try_into().unwrap());
        }
        out.push(frame);
    }
    out
}

/// The window's frame: the record peak follows the input, the echo peak is silent until the first repeat, the reels
/// turn at the tape's speed (a turn is half a second of tape), the speed is the first head's 200 ms over its time,
/// and the head bits and the tempo lock are the select and the sync
#[test]
fn the_live_frame_shows_the_tape() {
    let frames = frames_of("h13", "free", &[("repeat", 100.0), ("intensity", 0.0), ("wow", 0.0), ("flutter", 0.0)], -6.0, 400);
    let last = frames[399];
    println!("frame 0 {:?}, frame 399 {:?}", frames[0], last);
    // the record peak: -6 dB re 0 VU through the input stage and the tape
    assert!(db(last[0] / NOMINAL) > -7.0 && db(last[0] / NOMINAL) < -4.0, "record peak {}", db(last[0] / NOMINAL));
    // the echo: nothing but hiss in the first block (the first head is 100 ms away), the tone later
    assert!(frames[0][1] < 0.01 && last[1] > 0.04, "echo peaks {} {}", frames[0][1], last[1]);
    assert!((last[3] - 2.0).abs() < 0.01, "speed {}", last[3]);
    assert_eq!(last[4], 5.0);
    assert_eq!(last[5], 0.0);
    // the reels: 256 frames at speed 2 is 2 * 256 / 48000 s of tape, a turn per half second
    let step = (frames[11][2] - frames[10][2]).rem_euclid(1.0);
    assert!((step - 2.0 * 256.0 / 48_000.0 / 0.5).abs() < 1e-3, "turn per block {step}");
    let locked = frames_of("h123", "quarter", &[], -6.0, 8);
    assert_eq!(locked[7][4], 7.0);
    assert_eq!(locked[7][5], 1.0);
    // 120 bpm: a quarter is 500 ms, the speed 0.4
    assert!((locked[7][3] - 0.4).abs() < 0.01, "speed {}", locked[7][3]);
}
