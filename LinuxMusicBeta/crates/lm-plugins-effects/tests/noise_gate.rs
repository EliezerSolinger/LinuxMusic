//! Noise gate: the contract, and what the unit does (a VCA gate with a key filter: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::noise_gate::DESCRIPTOR, "noisegate");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::noise_gate::{DESCRIPTOR, LOOKAHEAD_MS};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, change, db, gain_db, harmonics, noise_dbfs, render, rms, sane, tone};

thread_local! {
    static SIGNALS: RefCell<Vec<Vec<f32>>> = const { RefCell::new(Vec::new()) };
}

fn input(frame: u64, ch: usize, _rate: u32) -> f32 {
    SIGNALS.with(|s| s.borrow().get(ch).and_then(|c| c.get(frame as usize)).copied().unwrap_or(0.0))
}

/// The gate's output (one vector per channel) for `signals` (one per channel), with `params` over its defaults
fn play(params: &[(&str, f64)], signals: Vec<Vec<f32>>, events: &[Timed]) -> Vec<Vec<f32>> {
    let frames = signals[0].len();
    let channels = signals.len();
    SIGNALS.with(|s| *s.borrow_mut() = signals);
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, channels, 0, input);
    bench.render(frames, 256, events, false)
}

/// dB re 0 VU to a peak
fn lv(db_re_vu: f32) -> f32 {
    NOMINAL * 10f32.powf(db_re_vu / 20.0)
}

/// A sine of `hz` and `peak` from sample `from` to sample `to` (zero outside), `phase` in turns at its start
fn burst(hz: f32, peak: f32, from: usize, to: usize, total: usize, phase: f32) -> Vec<f32> {
    (0..total)
        .map(|i| {
            if i < from || i >= to {
                0.0
            } else {
                let t = (i - from) as f64 / f64::from(RATE);
                peak * (std::f64::consts::TAU * (f64::from(hz) * t + f64::from(phase))).sin() as f32
            }
        })
        .collect()
}

fn add(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

/// The size of the component of `hz` in `x` over `len` samples from `from`
fn amp(x: &[f32], hz: f32, from: usize, len: usize) -> f32 {
    tone(&x[..from + len], hz, from)
}

/// The level of the signal in dB re `peak` at `hz`, in the window
fn level_db(x: &[f32], hz: f32, peak: f32, from: usize, len: usize) -> f32 {
    db(amp(x, hz, from, len) / peak)
}

/// With the steady tone `hz` at `level` dB re 0 VU, what the gate does to it (dB), after two seconds
fn steady(params: &[(&str, f64)], hz: f32, level: f32) -> f32 {
    let out = render(&DESCRIPTOR, 2, params, Signal::at(hz, level), 96_000);
    db(tone(&out[0], hz, 48_000) / lv(level))
}

/// Opening, shutting, ducking: a tone over the threshold passes at unity and one under it is taken down by RANGE,
/// to the dB; the gate does nothing at RANGE 0 and is shut at 90 (a full gate)
#[test]
fn it_gates_by_the_range() {
    // THRESHOLD -20 dB re 0 VU
    let open = steady(&[], 1000.0, 0.0);
    assert!(open.abs() < 0.15, "0 VU over the threshold: {open} dB");
    for range in [10.0, 25.0, 40.0, 60.0] {
        let shut = steady(&[("range", range)], 1000.0, -30.0);
        assert!((shut + range as f32).abs() < 0.6, "RANGE {range}: -30 dB re 0 VU gives {shut} dB, wanted {}", -range);
    }
    assert!(steady(&[("range", 0.0)], 1000.0, -30.0).abs() < 0.15);
    // a full gate: nothing but the box's floor
    let out = render(&DESCRIPTOR, 2, &[("range", 90.0)], Signal::at(1000.0, -30.0), 96_000);
    let left = db(rms(&out[0], 48_000));
    eprintln!("full gate: {left} dBFS");
    assert!((-96.0..-88.0).contains(&left), "a full gate: {left} dBFS");
}

/// THRESHOLD is where it opens, in dB re the peak of 0 VU: the same note passes with it down and is shut with it
/// up; HYSTERESIS keeps it open a little under
#[test]
fn threshold_is_where_it_opens() {
    let at = |threshold: f64, level: f32| steady(&[("threshold", threshold), ("hysteresis", 0.0)], 1000.0, level);
    assert!(at(-40.0, -30.0).abs() < 0.2, "{}", at(-40.0, -30.0));
    assert!((at(-20.0, -30.0) + 40.0).abs() < 0.6, "{}", at(-20.0, -30.0));
    assert!(at(-20.0, -19.0).abs() < 0.2 && (at(-20.0, -21.0) + 40.0).abs() < 0.6, "{} {}", at(-20.0, -19.0), at(-20.0, -21.0));
    assert!(at(6.0, 0.0) < -39.0 && at(0.0, 3.0).abs() < 0.2);
}

/// ATTACK and RELEASE are the times the gain takes to go the whole RANGE (to within a dB). The key is a 6 kHz tone
/// and the signal a 1 kHz one the key does not hear (KEY HP at 2 kHz), so that the gain can be read on it
#[test]
fn attack_and_release_are_the_times_of_the_gain() {
    let (on, off, total) = (24_000, 72_000, 120_000);
    let key = burst(6000.0, lv(0.0), on, off, total, 0.0);
    let program = burst(1000.0, lv(-10.0), 0, total, total, 0.0);
    let signals = vec![add(&key, &program); 2];
    let gain = |out: &[f32], at: usize| level_db(out, 1000.0, lv(-10.0), at, 48);
    for (attack, release) in [(5.0f32, 100.0f32), (20.0, 400.0), (1.0, 40.0)] {
        let p = [("attack", f64::from(attack)), ("release", f64::from(release)), ("keyhp", 2000.0), ("threshold", -8.0), ("hold", 1.0)];
        let out = play(&p, signals.clone(), &[]);
        // the signal is under the threshold for the key's absence: shut by RANGE (40 dB) at the start
        assert!((gain(&out[0], 12_000) + 40.0).abs() < 1.0, "shut: {}", gain(&out[0], 12_000));
        let opened = (on..off).find(|&i| gain(&out[0], i) > -1.0).unwrap();
        let shut = (off..total - 48).find(|&i| gain(&out[0], i) < -39.0).unwrap();
        let t_open = (opened - on) as f32 / 48.0;
        let t_shut = (shut - off) as f32 / 48.0;
        eprintln!("attack {attack} ms: opened in {t_open:.2} ms; release {release} ms: shut in {t_shut:.1} ms");
        assert!((0.55 * attack..1.5 * attack).contains(&t_open), "attack {attack} ms: {t_open} ms");
        assert!((0.55 * release..1.5 * release).contains(&t_shut), "release {release} ms: {t_shut} ms");
    }
}

/// HOLD keeps it open after the key has gone: the gain has not begun to fall before it, and has after it
#[test]
fn hold_keeps_it_open() {
    let (on, off, total) = (12_000, 24_000, 96_000);
    let key = burst(6000.0, lv(0.0), on, off, total, 0.0);
    let program = burst(1000.0, lv(-10.0), 0, total, total, 0.0);
    let signals = vec![add(&key, &program); 2];
    for hold in [100.0f64, 500.0] {
        let p = [("hold", hold), ("release", 20.0), ("keyhp", 2000.0), ("threshold", -8.0), ("attack", 0.5)];
        let out = play(&p, signals.clone(), &[]);
        let gain = |at: usize| level_db(&out[0], 1000.0, lv(-10.0), at, 48);
        let begins = (off..total - 48).find(|&i| gain(i) < -3.0).unwrap();
        let held = (begins - off) as f32 / 48.0;
        eprintln!("hold {hold} ms: the gain falls after {held:.1} ms");
        assert!((hold as f32 - 5.0..hold as f32 + 25.0).contains(&held), "hold {hold}: {held} ms");
    }
}

/// A decaying tone through the threshold opens it once: the hold and the hysteresis keep the key's ripple (a low
/// note's peaks are far apart) from opening and shutting it, and without them it chatters
#[test]
fn it_does_not_chatter_on_a_decaying_tone() {
    let total = 96_000;
    // 80 Hz from +6 to -34 dB re 0 VU in a second, through the threshold (-20 dB) at 0.65 s. A steady 1 kHz tone
    // at -30 dB re 0 VU rides with it, which KEY LP (500 Hz) keeps from the key, so that the gain can be read on it
    let decay: Vec<f32> = (0..total)
        .map(|i| {
            let t = i as f64 / f64::from(RATE);
            let level = f64::from(lv(6.0)) * 10f64.powf(-40.0 * t / 20.0);
            (level * (std::f64::consts::TAU * 80.0 * t).sin()) as f32
        })
        .collect();
    let signal = add(&decay, &burst(1000.0, lv(-30.0), 0, total, total, 0.0));
    // the openings are counted on the gain: the 1 kHz component over a millisecond, a full gate, shut when it is more
    // than 20 dB down. (the first second only: after it the tone's level is under the floor's)
    let openings = |p: &[(&str, f64)]| {
        let mut params = vec![("range", 90.0), ("attack", 0.5), ("release", 5.0), ("keylp", 500.0)];
        params.extend_from_slice(p);
        let out = play(&params, vec![signal.clone(); 2], &[]);
        let mut count = 0;
        let mut was = false;
        for at in (4800..48_000).step_by(48) {
            let now = level_db(&out[0], 1000.0, lv(-30.0), at, 48) > -20.0;
            if now && !was {
                count += 1;
            }
            was = now;
        }
        count
    };
    let calm = openings(&[("hold", 50.0), ("hysteresis", 4.0)]);
    let by_hysteresis = openings(&[("hold", 1.0), ("hysteresis", 12.0)]);
    let bare = openings(&[("hold", 1.0), ("hysteresis", 0.0)]);
    eprintln!("openings: hold 50 ms + 4 dB {calm}, 12 dB alone {by_hysteresis}, neither {bare}");
    assert_eq!(calm, 1, "hold and hysteresis");
    assert_eq!(by_hysteresis, 1, "hysteresis alone");
    assert!(bare >= 8, "with neither it should chatter: {bare}");
}

/// The key's filters: a rumble under KEY HP and a hiss over KEY LP do not open it, a note between does; KEY LISTEN
/// gives the filtered key at the output
#[test]
fn the_key_is_filtered() {
    // a 100 Hz tone at 0 VU opens it; with KEY HP at 2 kHz (4.3 octaves over it) it does not
    assert!(steady(&[], 100.0, 0.0).abs() < 0.2);
    let shut = steady(&[("keyhp", 2000.0)], 100.0, 0.0);
    assert!((shut + 40.0).abs() < 0.6, "{shut}");
    assert!(steady(&[("keyhp", 2000.0)], 6000.0, 0.0).abs() < 0.2);
    // a 10 kHz tone with KEY LP at 500 Hz
    assert!(steady(&[], 10_000.0, 0.0).abs() < 0.2);
    let shut = steady(&[("keylp", 500.0)], 10_000.0, 0.0);
    assert!((shut + 40.0).abs() < 0.6, "{shut}");
    // the slope: the key at KEY HP's corner is 3 dB down, an octave under it 12 dB (two poles)
    let key = |hz: f32, hp: f64| steady(&[("listen", 1.0), ("keyhp", hp)], hz, -6.0);
    let (corner, octave, far) = (key(1000.0, 1000.0), key(500.0, 1000.0), key(5000.0, 1000.0));
    eprintln!("listen: corner {corner}, octave under {octave}, far over {far}");
    assert!((corner + 3.0).abs() < 0.5 && (octave + 13.0).abs() < 1.5 && far.abs() < 0.4);
    // and the signal itself is not heard in KEY LISTEN: the gate's gain is off it (a shut gate would be 40 dB down)
    let heard = steady(&[("listen", 1.0), ("threshold", 6.0)], 1000.0, -30.0);
    assert!(heard.abs() < 0.4, "{heard}");
}

/// DUCK is the gate turned over: the key takes the signal down by RANGE and its absence lets it be
#[test]
fn duck_is_the_gate_turned_over() {
    assert!((steady(&[("duck", 1.0)], 1000.0, 0.0) + 40.0).abs() < 0.6);
    assert!(steady(&[("duck", 1.0)], 1000.0, -40.0).abs() < 0.2);
    assert!((steady(&[("duck", 1.0), ("range", 20.0)], 1000.0, 0.0) + 20.0).abs() < 0.6);
}

/// The two sides are linked: a loud left opens the right, which is quiet, and a quiet right alone is shut
#[test]
fn the_sides_are_linked() {
    let n = 96_000;
    let left = burst(1000.0, lv(0.0), 0, n, n, 0.0);
    let right = burst(1000.0, lv(-30.0), 0, n, n, 0.0);
    let out = play(&[], vec![left, right.clone()], &[]);
    let r = level_db(&out[1], 1000.0, lv(-30.0), 48_000, 48_000);
    assert!(r.abs() < 0.3, "the right, opened by the left: {r} dB");
    let out = play(&[], vec![vec![0.0; n], right], &[]);
    let r = level_db(&out[1], 1000.0, lv(-30.0), 48_000, 48_000);
    assert!((r + 40.0).abs() < 0.6, "the right alone: {r} dB");
}

/// The spectrum of the opening: at the fastest ATTACK the gain is a step of a sample, and the click it makes on a
/// low note is that of the step (what the attack implies), no more; a slower attack makes none to speak of, and the
/// look-ahead, which has the gate open before the note, leaves only the note's own onset
#[test]
fn the_opening_makes_no_click_beyond_the_attack() {
    let total = 12_000;
    let on = 4800;
    // a 60 Hz note at 0 VU, from the start of its cycle
    let note = burst(60.0, lv(0.0), on, total, total, 0.0);
    // the energy of the highs: the second difference (a 12 dB/octave high-pass), from a little before to 6 ms after
    // the opening
    let highs = |x: &[f32]| -> f32 {
        let mut e = 0.0f64;
        for n in on - 20..on + 300 {
            let d = f64::from(x[n]) - 2.0 * f64::from(x[n - 1]) + f64::from(x[n - 2]);
            e += d * d;
        }
        db(e.sqrt() as f32)
    };
    let p = |attack: f64, look: f64| [("attack", attack), ("lookahead", look), ("range", 80.0), ("hold", 1.0)];
    let fast = play(&p(0.02, 0.0), vec![note.clone(); 2], &[]);
    let slow = play(&p(1.0, 0.0), vec![note.clone(); 2], &[]);
    let ahead = play(&p(0.02, 1.0), vec![note.clone(); 2], &[]);
    // the references: the same note through the unit doing nothing (RANGE 0), gated by a step at the instant the
    // gate opened (the first sample of any size), and delayed by the look-ahead
    let plain = play(&[("range", 0.0)], vec![note.clone(); 2], &[]);
    let plain_ahead = play(&[("range", 0.0), ("lookahead", 1.0)], vec![note.clone(); 2], &[]);
    let opened = fast[0].iter().position(|v| v.abs() > 0.004).unwrap();
    let step: Vec<f32> = plain[0].iter().enumerate().map(|(i, v)| if i >= opened { *v } else { 0.0 }).collect();
    let (e_fast, e_slow, e_ahead) = (highs(&fast[0]), highs(&slow[0]), highs(&ahead[0]));
    let (e_step, e_plain_ahead) = (highs(&step), highs(&plain_ahead[0]));
    eprintln!(
        "highs: fastest {e_fast:.1}, step {e_step:.1}, 1 ms {e_slow:.1}, look-ahead {e_ahead:.1} (the note's own {e_plain_ahead:.1}) dB"
    );
    assert!(e_fast <= e_step + 1.0, "the fastest attack clicks more than a step: {e_fast} vs {e_step}");
    assert!(e_fast >= e_step - 6.0, "the reference is wrong: {e_fast} vs {e_step}");
    assert!(e_slow < e_fast - 12.0, "a slower attack should click much less: {e_slow} vs {e_fast}");
    assert!(e_ahead <= e_plain_ahead + 3.0, "the look-ahead's opening: {e_ahead} vs the note's own {e_plain_ahead}");
    // and the gain does not overshoot its unity
    let peak = fast[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < lv(0.0) * 1.01, "{peak}");
}

/// The look-ahead delays the signal by 2 ms behind the key (measured on an impulse, with the gate doing nothing),
/// and the unit reports it
#[test]
fn the_lookahead_is_a_delay_and_is_reported() {
    let n = 4800;
    let mut click = vec![0.0f32; n];
    click[1000] = lv(-6.0);
    let peak_at = |p: &[(&str, f64)]| {
        let out = play(p, vec![click.clone(); 2], &[]);
        out[0].iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m }).0
    };
    let (off, on) = (peak_at(&[("range", 0.0)]), peak_at(&[("range", 0.0), ("lookahead", 1.0)]));
    let two_ms = (LOOKAHEAD_MS * 0.001 * RATE as f32).round() as usize;
    assert_eq!(on - off, two_ms, "{off} {on}");
    // the reported latency follows the switch
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let reported = |look: f64| {
        let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object().with("lookahead", Value::real(look).unwrap()));
        let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        registry.build(DESCRIPTOR.id, &state, &cx).unwrap().latency() as usize
    };
    assert_eq!(reported(1.0) - reported(0.0), two_ms);
    // (the stages' own delay, reported with the look-ahead off, is the peak of an impulse through them)
    assert!(reported(0.0).abs_diff(off - 1000) <= 8, "reported {} against the peak's {}", reported(0.0), off - 1000);
}

/// Open, the unit is a wire: flat across the band, the op-amp stages' color far under a tenth of a percent at 0 VU
/// and still small pushed, and a studio box's floor
#[test]
fn open_it_is_transparent() {
    let p = [("threshold", -60.0)];
    for hz in [30.0, 100.0, 1000.0, 5000.0, 15_000.0] {
        assert!(gain_db(&DESCRIPTOR, &p, hz).abs() < 0.2, "{hz} Hz: {}", gain_db(&DESCRIPTOR, &p, hz));
    }
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    eprintln!("0 VU: second {h2}, third {h3}");
    assert!(h2 < 0.001 && h3 < 0.001, "{h2} {h3}");
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 14.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    eprintln!("+14 dB: second {h2}, third {h3}");
    assert!(h2 < 0.01 && h3 < 0.02, "{h2} {h3}");
    let floor = noise_dbfs(&DESCRIPTOR, &p);
    eprintln!("floor {floor} dBFS");
    assert!((-96.0..-88.0).contains(&floor), "{floor} dBFS");
}

/// A knob moved or a switch thrown in the middle of a note makes no click: the largest second difference of the
/// output after it is no more than twice that before it
#[test]
fn nothing_clicks_when_it_is_moved() {
    let n = 48_000;
    let at = 24_000u64;
    let smooth = |out: &[f32]| {
        let m = |range: std::ops::Range<usize>| {
            range.map(|i| f64::from((out[i] - 2.0 * out[i - 1] + out[i - 2]).abs())).fold(0.0f64, f64::max)
        };
        let (before, after) = (m(at as usize - 2400..at as usize), m(at as usize..at as usize + 2400));
        (before, after)
    };
    // (a quiet note under the threshold, a shut gate: RANGE moves; a loud one, open: the switches move)
    let quiet = burst(1000.0, lv(-40.0), 0, n, n, 0.0);
    let loud = burst(200.0, lv(0.0), 0, n, n, 0.0);
    let cases: [(&str, Vec<f32>, &str, f32); 6] = [
        ("shut gate", quiet.clone(), "range", 10.0),
        ("shut gate", quiet.clone(), "range", 90.0),
        ("open gate", loud.clone(), "lookahead", 1.0),
        ("open gate", loud.clone(), "listen", 1.0),
        ("open gate", loud.clone(), "duck", 1.0),
        ("shut gate", quiet, "duck", 1.0),
    ];
    for (what, signal, key, value) in cases {
        let out = play(&[], vec![signal; 2], &[change(&DESCRIPTOR, key, value, at)]);
        let (before, after) = smooth(&out[0]);
        eprintln!("{what}, {key} to {value}: second difference {before:.2e} before, {after:.2e} after");
        assert!(after <= 2.0 * before.max(1e-6), "{what}: {key} clicks: {before} then {after}");
    }
}

/// Non-finite input is kept out, and at the extremes nothing breaks, on one channel or two
#[test]
fn it_holds_at_the_extremes() {
    let all = [
        ("threshold", 6.0),
        ("range", 90.0),
        ("attack", 0.02),
        ("hold", 2000.0),
        ("release", 5.0),
        ("keyhp", 2000.0),
        ("keylp", 500.0),
        ("hysteresis", 12.0),
        ("lookahead", 1.0),
        ("duck", 1.0),
    ];
    let low = [
        ("threshold", -60.0),
        ("range", 0.0),
        ("attack", 100.0),
        ("hold", 1.0),
        ("release", 4000.0),
        ("keyhp", 20.0),
        ("keylp", 20_000.0),
        ("hysteresis", 0.0),
        ("listen", 1.0),
    ];
    for channels in [1, 2] {
        for p in [&all[..], &low[..]] {
            for level in [20.0, -60.0] {
                let out = render(&DESCRIPTOR, channels, p, Signal::at(11_000.0, level), 48_000);
                assert!(sane(&out), "{channels} channels, {level} dB");
            }
        }
    }
    let mut dirty = burst(1000.0, lv(0.0), 0, 48_000, 48_000, 0.0);
    dirty[5000] = f32::NAN;
    dirty[5001] = f32::INFINITY;
    dirty[9000] = f32::NEG_INFINITY;
    let out = play(&[], vec![dirty; 2], &[]);
    assert!(sane(&out));
    // and a gate at rest is silent, with no denormal tail: a long silence after a note is the floor
    let tail = burst(1000.0, lv(0.0), 0, 24_000, 192_000, 0.0);
    let out = play(&[("range", 90.0)], vec![tail; 2], &[]);
    assert!(db(rms(&out[0], 150_000)) < -88.0);
}

/// The live frame, read the way the window reads it: for each block of 256 frames of `signal`, the gate's state
/// (0 closed, 1 hold, 2 open), its lowest gain and its highest key level
fn frames_of(params: &[(&str, f64)], signal: &[f32]) -> Vec<(f32, f32, f32)> {
    use lm_render::{BlockShape, Buffers, HostOutbox, ProcessContext, Rng, TransportInfo, display_channel};
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let mut processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let (mut writer, mut reader) = display_channel(12);
    let (mut rng, mut host) = (Rng::new(1), HostOutbox::default());
    let shape = BlockShape { inputs: 2, outputs: 2, sidechain: 0, in_place: true };
    let mut out = Vec::new();
    for (b, block) in signal.chunks(256).enumerate() {
        let n = block.len();
        let mut data = vec![0.0f32; 512];
        data[..n].copy_from_slice(block);
        data[256..256 + n].copy_from_slice(block);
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
        let buffers = Buffers::from_block(&mut data, 256, n, shape);
        let mut cx = ProcessContext {
            frames: n,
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
        let v = |i: usize| f32::from_le_bytes(f[4 * i..4 * i + 4].try_into().unwrap());
        out.push((v(0), v(1), v(2)));
    }
    out
}

/// The traffic lights: shut before the note, open in it, in hold when it has gone and the hold is running, shut
/// again after; in DUCK the lamps are the signal's, so open and shut are turned over and the hold stays
#[test]
fn the_live_frame_has_the_traffic_lights() {
    let (on, off, total) = (24_000, 48_000, 96_000);
    // a 1 kHz note at 0 VU, 0.5 s long, with a hold of 200 ms and a quick release
    let note = burst(1000.0, lv(0.0), on, off, total, 0.0);
    let p = [("hold", 200.0), ("release", 20.0)];
    let frames = frames_of(&p, &note);
    let at = |ms: f32| frames[(ms * 48.0 / 256.0) as usize];
    let (before, inside, held, after) = (at(200.0), at(750.0), at(1100.0), at(1900.0));
    eprintln!("frames: before {before:?}, in {inside:?}, held {held:?}, after {after:?}");
    assert_eq!(before.0, 0.0);
    assert!((before.1 - 0.01).abs() < 0.001, "closed gain {}", before.1);
    assert_eq!(inside.0, 2.0);
    assert!(inside.1 > 0.99, "open gain {}", inside.1);
    assert!((inside.2 - (-18.0)).abs() < 0.5, "the key's peak: {} dBFS", inside.2);
    // 0.5 s + 0.1 s: the hold has run 100 ms of its 200
    assert_eq!(held.0, 1.0);
    assert!(held.1 > 0.99);
    assert_eq!(after.0, 0.0);
    assert!(after.1 < 0.011);
    // the lowest gain since the last frame: a frame that saw the gate shut says so even if it opened in it
    let shut_then_open = frames.iter().skip(((on as f32 / 256.0) as usize).saturating_sub(1)).take(4).any(|f| f.1 < 0.5 && f.0 == 2.0);
    assert!(shut_then_open, "the frame of the opening should show both");
    // DUCK: the signal passes before the note, is down in it, and the hold is still the hold
    let frames = frames_of(&[("hold", 200.0), ("release", 20.0), ("duck", 1.0)], &note);
    let at = |ms: f32| frames[(ms * 48.0 / 256.0) as usize];
    assert_eq!(at(200.0).0, 2.0);
    assert_eq!(at(750.0).0, 0.0);
    assert_eq!(at(1100.0).0, 1.0);
    assert_eq!(at(1900.0).0, 2.0);
}

thread_local! {
    static KEYS: RefCell<Vec<Vec<f32>>> = const { RefCell::new(Vec::new()) };
}

fn key_input(frame: u64, ch: usize, _rate: u32) -> f32 {
    KEYS.with(|s| s.borrow().get(ch).and_then(|c| c.get(frame as usize)).copied().unwrap_or(0.0))
}

/// The gate's output (left) for the program `signal` (both sides) with `key` routed to its key input (both sides),
/// or with nothing routed
fn play_keyed(signal: &[f32], key: Option<&[f32]>) -> Vec<f32> {
    SIGNALS.with(|s| *s.borrow_mut() = vec![signal.to_vec(), signal.to_vec()]);
    KEYS.with(|s| *s.borrow_mut() = key.map(|k| vec![k.to_vec(), k.to_vec()]).unwrap_or_default());
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object());
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, input, key.map(|_| key_input as _));
    bench.render(signal.len(), 256, &[], false).remove(0)
}

/// With a key routed to its sidechain input the gate opens on the key and not on the program: a quiet program under
/// the threshold passes while a loud key plays, and a loud program is shut while the key is silent; with nothing
/// routed the program is its own key, as before
#[test]
fn it_opens_on_the_key_not_the_program() {
    let n = 96_000;
    // the program: a 1 kHz tone 30 dB under 0 VU (under the threshold), all the time
    let quiet = burst(1000.0, lv(-30.0), 0, n, n, 0.0);
    // the key: a loud 1 kHz burst in the second half of the second second
    let key = burst(1000.0, lv(-5.0), 48_000, 72_000, n, 0.0);
    let window = |x: &[f32], from: usize, to: usize| db(tone(&x[..to], 1000.0, from) / lv(-30.0));
    let keyed = play_keyed(&quiet, Some(&key));
    let before = window(&keyed, 24_000, 48_000);
    let during = window(&keyed, 60_000, 72_000);
    assert!((before + 40.0).abs() < 1.0, "the key silent: the program is taken down by RANGE: {before} dB");
    assert!(during.abs() < 1.0, "the key loud: the program passes at unity: {during} dB");
    // nothing routed: the program (under the threshold) is its own key and stays shut
    let alone = play_keyed(&quiet, None);
    assert!((window(&alone, 60_000, 72_000) + 40.0).abs() < 1.0, "unrouted: shut");
    // a loud program with a silent key: shut. Unrouted: open on itself
    let loud = burst(1000.0, lv(0.0), 0, n, n, 0.0);
    let silent = vec![0.0f32; n];
    let shut = play_keyed(&loud, Some(&silent));
    let open = play_keyed(&loud, None);
    let level = |x: &[f32]| db(tone(&x[..n], 1000.0, 48_000) / lv(0.0));
    assert!(level(&shut) < -35.0, "a silent key shuts a loud program: {} dB", level(&shut));
    assert!(level(&open).abs() < 0.5, "its own key opens it: {} dB", level(&open));
}
