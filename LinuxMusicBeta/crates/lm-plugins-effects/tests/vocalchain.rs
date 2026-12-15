//! Vocal chain: the contract, and what each module does (docs/vocalchain.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::vocalchain::DESCRIPTOR, "vocalchain");

use std::cell::RefCell;
use std::time::Instant;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::vocalchain::{DESCRIPTOR, LATENCY};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{RATE, db, rms, sane, tone};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

/// Every module off: only the mono mixdown, the FX module's latency ring and the output gain remain
const OFF: [(&str, f64); 6] = [("inOn", 0.0), ("dynOn", 0.0), ("toneOn", 0.0), ("polishOn", 0.0), ("fxOn", 0.0), ("spaceOn", 0.0)];

fn state(fields: &[(&str, &str)], params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in OFF.iter().chain(params) {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut s = Value::empty_object().with(PARAMS_KEY, p);
    for (k, v) in fields {
        s = s.with(k, Value::text(*v));
    }
    s
}

fn processor(channels: u16, state: &Value) -> Box<dyn lm_render::Processor> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    registry.build(d.id, state, &cx).unwrap()
}

fn run_state(channels: u16, st: &Value, frames: usize, f: impl Fn(u64, usize) -> f32 + 'static) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let mut bench = Bench::effect(processor(channels, st), spec, usize::from(channels), 0, source);
    bench.render(frames, 256, &[], false)
}

fn run(params: &[(&str, f64)], frames: usize, f: impl Fn(u64, usize) -> f32 + 'static) -> Vec<Vec<f32>> {
    run_state(2, &state(&[], params), frames, f)
}

fn sine(hz: f32, peak: f32) -> impl Fn(u64, usize) -> f32 {
    move |n, _| peak * (n as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

/// Deterministic white noise of the given peak
fn noise(peak: f32) -> impl Fn(u64, usize) -> f32 {
    move |n, _| {
        let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
        x ^= x >> 29;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 32;
        peak * ((x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32
    }
}

fn impulse(n: u64, _: usize) -> f32 {
    if n == 0 { 1.0 } else { 0.0 }
}

fn level(out: &[Vec<f32>], hz: f32, from: usize) -> f32 {
    tone(&out[0], hz, from)
}

/// With every module off, the unit is the mono mixdown, as late as it says, at unity
#[test]
fn off_it_is_the_mixdown_at_its_latency() {
    let out = run(&[], 2048, impulse);
    assert_eq!(processor(2, &state(&[], &[])).latency() as usize, LATENCY);
    let at = out[0].iter().position(|v| v.abs() > 0.5).unwrap();
    assert_eq!(at, LATENCY, "the impulse is late by the reported latency");
    assert!((out[0][at] - 1.0).abs() < 1e-3 && out[0] == out[1]);
    // a mono channel, one signal in, the same out
    let m = run_state(1, &state(&[], &[]), 2048, impulse);
    assert_eq!(m.len(), 1);
    assert!((m[0][LATENCY] - 1.0).abs() < 1e-3);
    // the sides' mean
    let s = run(&[], 2048, |n, ch| if n == 0 { [1.0, 0.0][ch] } else { 0.0 });
    assert!((s[0][LATENCY] - 0.5).abs() < 1e-3);
}

/// OUTPUT: +-24 dB, exactly
#[test]
fn output_gain() {
    let flat = run(&[], 48_000, sine(1000.0, 0.1));
    let base = level(&flat, 1000.0, 24_000);
    for g in [-24.0, -6.0, 12.0, 24.0] {
        let out = run(&[("output", g)], 48_000, sine(1000.0, 0.1));
        let d = db(level(&out, 1000.0, 24_000) / base);
        assert!((d - g as f32).abs() < 0.02, "output {g} dB gives {d}");
    }
}

/// INPUT: the trim is a gain; the high-pass takes the low end and leaves the voice; the module's switch bypasses it
#[test]
fn input_trim_and_high_pass() {
    let flat = level(&run(&[], 48_000, sine(1000.0, 0.1)), 1000.0, 24_000);
    let trim = level(&run(&[("inOn", 1.0), ("inGain", 6.0), ("hpfOn", 0.0)], 48_000, sine(1000.0, 0.1)), 1000.0, 24_000);
    assert!((db(trim / flat) - 6.0).abs() < 0.05);
    let low = |hpf_on: f64| {
        let out = run(&[("inOn", 1.0), ("hpfOn", hpf_on), ("hpf", 200.0)], 48_000, sine(50.0, 0.1));
        level(&out, 50.0, 24_000)
    };
    let cut = db(low(1.0) / low(0.0));
    assert!(cut < -20.0, "50 Hz under a 200 Hz high-pass: {cut} dB");
    let voice = level(&run(&[("inOn", 1.0), ("hpf", 200.0)], 48_000, sine(1000.0, 0.1)), 1000.0, 24_000);
    assert!(db(voice / flat).abs() < 0.3);
}

/// INPUT: DENOISE lowers a noise floor under its threshold, and leaves a loud voice alone
#[test]
fn denoise_lowers_the_floor() {
    let p = |amount: f64| [("inOn", 1.0), ("hpfOn", 0.0), ("denoise", amount), ("denoiseThreshold", -40.0)];
    let floor = |amount: f64| rms(&run(&p(amount), 96_000, noise(0.003))[0], 48_000);
    let (off, full) = (floor(0.0), floor(100.0));
    assert!(db(full / off) < -8.0, "a -50 dBFS floor 10 dB under the threshold, 2:1 expansion (10 dB): {} dB", db(full / off));
    let loud = |amount: f64| level(&run(&p(amount), 96_000, sine(1000.0, 0.3)), 1000.0, 48_000);
    assert!(db(loud(100.0) / loud(0.0)).abs() < 0.5);
}

/// DYNAMICS: COMPRESS narrows the gap between a loud and a quiet phrase; the characters differ; at 0 it is transparent
#[test]
fn compress_reduces_a_loud_burst() {
    let phrase = |c: f64, character: &'static str| {
        let st = state(&[("character", character)], &[("dynOn", 1.0), ("compress", c), ("deEss", 0.0)]);
        // 0.5 s of a quiet tone, then 0.5 s of a loud one, twice
        let f = |n: u64, ch: usize| {
            let amp = if (n / 24_000) % 2 == 0 { 0.03 } else { 0.5 };
            sine(500.0, amp)(n, ch)
        };
        let out = run_state(2, &st, 96_000, f);
        let quiet = rms(&out[0][48_000 + 12_000..48_000 + 24_000], 0);
        let loud = rms(&out[0][72_000 + 12_000..96_000], 0);
        db(loud / quiet)
    };
    let gap = phrase(0.0, "natural");
    assert!((gap - 24.4).abs() < 0.5, "at 0 the gap is the input's: {gap}");
    let natural = phrase(80.0, "natural");
    let aggressive = phrase(80.0, "aggressive");
    let hard = phrase(80.0, "hard");
    assert!(natural < gap - 4.0, "{natural}");
    assert!(aggressive < natural - 1.0, "aggressive {aggressive} vs natural {natural}");
    assert!(hard < aggressive - 1.0, "hard {hard} vs aggressive {aggressive}");
    // the automatic make-up keeps the average voice level near where it was: the loud phrase is not turned down by more than a few dB
    let st = state(&[], &[("dynOn", 1.0), ("compress", 60.0), ("deEss", 0.0)]);
    let out = run_state(2, &st, 48_000, sine(500.0, 0.1));
    let d = db(level(&out, 500.0, 24_000) / (0.1));
    assert!(d.abs() < 6.0, "-20 dBFS in, {d} dB change");
}

/// DYNAMICS: the de-esser cuts a 6 kHz burst, and not the voice's body; MALE moves the range down
#[test]
fn deesser_cuts_sibilance() {
    let at = |hz: f32, amount: f64, voice: &'static str| {
        let st = state(&[("voice", voice)], &[("dynOn", 1.0), ("compress", 0.0), ("deEss", amount)]);
        level(&run_state(2, &st, 48_000, sine(hz, 0.3)), hz, 24_000)
    };
    let cut = db(at(6000.0, 60.0, "female") / at(6000.0, 0.0, "female"));
    assert!(cut < -6.0, "6 kHz: {cut} dB");
    let body = db(at(500.0, 60.0, "female") / at(500.0, 0.0, "female"));
    assert!(body.abs() < 0.5, "500 Hz: {body} dB");
    // a tone at 3.2 kHz is under the female split (4 kHz) and over the male one (3 kHz)
    let f = db(at(3200.0, 60.0, "female") / at(3200.0, 0.0, "female"));
    let m = db(at(3200.0, 60.0, "male") / at(3200.0, 0.0, "male"));
    assert!(m < f - 2.0, "male {m} dB, female {f} dB at 3.2 kHz");
    // the frequency control moves it
    let st = state(&[], &[("dynOn", 1.0), ("compress", 0.0), ("deEss", 60.0), ("deEssFreq", 8000.0)]);
    let high = level(&run_state(2, &st, 48_000, sine(3200.0, 0.3)), 3200.0, 24_000);
    assert!(db(high / at(3200.0, 0.0, "female")).abs() < 0.5);
}

/// TONE: AIR raises 12 kHz (and lowers it for a negative value); BODY and FOCUS act where the profile says; the
/// profiles differ
#[test]
fn tone_macros_and_profiles() {
    let g = |profile: &'static str, key: &str, v: f64, hz: f32| {
        let st = state(&[("profile", profile)], &[("toneOn", 1.0), (key, v)]);
        let flat = state(&[("profile", profile)], &[("toneOn", 1.0)]);
        let a = level(&run_state(2, &st, 48_000, sine(hz, 0.1)), hz, 24_000);
        let b = level(&run_state(2, &flat, 48_000, sine(hz, 0.1)), hz, 24_000);
        db(a / b)
    };
    let up = g("classic", "air", 100.0, 12_000.0);
    assert!(up > 4.0, "AIR 100 % at 12 kHz: {up} dB");
    assert!(g("classic", "air", -100.0, 12_000.0) < -4.0);
    assert!(g("classic", "air", 100.0, 500.0).abs() < 0.5, "the air leaves the middle alone");
    assert!(g("classic", "body", 100.0, 250.0) > 4.0);
    assert!(g("classic", "focus", 100.0, 3500.0) > 4.0);
    assert!(g("classic", "body", 100.0, 5000.0).abs() < 1.0);
    // the profiles: vintage rolls the top off, modern opens it, at the same AIR
    let top = |p| g(p, "air", 100.0, 17_000.0);
    assert!(top("modern") > top("vintage") + 1.5, "modern {} vintage {}", top("modern"), top("vintage"));
    // and flat they differ too (vintage: weight and a rolled-off top; modern: no mud)
    let flat = |profile: &'static str, hz: f32| {
        level(&run_state(2, &state(&[("profile", profile)], &[("toneOn", 1.0)]), 48_000, sine(hz, 0.1)), hz, 24_000)
    };
    assert!(db(flat("vintage", 100.0) / flat("classic", 100.0)) > 0.5);
    assert!(db(flat("modern", 400.0) / flat("classic", 400.0)) < -0.8);
    assert!(db(flat("vintage", 18_000.0) / flat("classic", 18_000.0)) < -2.0);
}

/// POLISH: BRIGHT adds the voice's top, from BRIGHT FREQ up, and does not touch what is under it
#[test]
fn bright_adds_the_top() {
    let g = |bright: f64, hz: f32| {
        let st = state(&[], &[("polishOn", 1.0), ("bright", bright), ("brightFreq", 3000.0)]);
        level(&run_state(2, &st, 48_000, sine(hz, 0.1)), hz, 24_000)
    };
    let top = db(g(100.0, 8000.0) / g(0.0, 8000.0));
    assert!(top > 3.0, "{top}");
    let low = db(g(100.0, 300.0) / g(0.0, 300.0));
    assert!(low.abs() < 0.3, "{low}");
}

/// FX: DRIVE makes harmonics and DOUBLE spreads the mono voice over the two sides
#[test]
fn drive_and_double() {
    let h3 = |drive: f64, kind: &'static str| {
        let st = state(&[("driveKind", kind)], &[("fxOn", 1.0), ("drive", drive), ("double", 0.0)]);
        let out = run_state(2, &st, 48_000, sine(500.0, 0.2));
        tone(&out[0], 1500.0, 24_000) / tone(&out[0], 500.0, 24_000)
    };
    for kind in ["tube", "transformer", "tape", "diode"] {
        let (a, b) = (h3(0.0, kind), h3(100.0, kind));
        assert!(a < 1e-3, "{kind} at 0: {a}");
        // (the tube's lopsidedness makes mostly the second harmonic: only the odd ones are looked at here)
        if kind != "tube" {
            assert!(b > 1e-3, "{kind} at 100: {b}");
        }
    }
    let st = state(&[], &[("fxOn", 1.0), ("drive", 0.0), ("double", 100.0)]);
    let out = run_state(2, &st, 48_000, noise(0.1));
    let diff: f32 = out[0].iter().zip(&out[1]).skip(24_000).map(|(a, b)| (a - b).abs()).sum();
    assert!(diff > 100.0, "the sides differ: {diff}");
    let st = state(&[], &[("fxOn", 1.0), ("drive", 0.0), ("double", 0.0)]);
    let out = run_state(2, &st, 4800, noise(0.1));
    assert_eq!(out[0], out[1], "at 0 the two sides are the same voice");
}

fn first_over(x: &[f32], from: usize, limit: f32) -> Option<usize> {
    x.iter().enumerate().skip(from).find(|(_, v)| v.abs() > limit).map(|(i, _)| i)
}

/// SPACE: the delay's echo comes back at its time, softer by the feedback, and the delay is not heard at 0 mix
#[test]
fn delay_echo_time() {
    let p = |time: f64, fb: f64, mix: f64| {
        [("spaceOn", 1.0), ("delayMix", mix), ("delayTime", time), ("delayFeedback", fb), ("delayWidth", 0.0), ("reverbMix", 0.0), ("delayHpf", 20.0), ("delayLpf", 20_000.0)]
    };
    for time in [100.0f64, 250.0, 500.0] {
        let out = run(&p(time, 50.0, 100.0), 60_000, impulse);
        let want = (time * 48.0) as usize + LATENCY;
        let echo = first_over(&out[0], 2000 + LATENCY, 0.2).unwrap();
        assert!(echo.abs_diff(want) <= 3, "{time} ms: echo at {echo}, wanted {want}");
        let echo2 = out[0][want + 100..].iter().position(|v| v.abs() > 0.1).map(|i| i + want + 100).unwrap();
        assert!(echo2.abs_diff(2 * want - LATENCY) <= 6, "{time} ms: second echo at {echo2}");
    }
    let quiet = run(&p(250.0, 50.0, 0.0), 24_000, impulse);
    assert!(first_over(&quiet[0], 100, 1e-4).is_none());
    // the feedback: the second echo is half the first (0.5)
    let out = run(&p(100.0, 50.0, 100.0), 48_000, impulse);
    let (a, b) = (out[0][4800 + LATENCY].abs().max(out[0][4799 + LATENCY].abs()), out[0][9600 + LATENCY].abs().max(out[0][9599 + LATENCY].abs()));
    assert!((b / a - 0.5).abs() < 0.1, "{a} {b}");
}

/// SPACE: the reverb's tail grows with DECAY; the predelay delays it; the ducker turns it down under the voice;
/// DELAY TO REVERB feeds it from the echo
#[test]
fn reverb_tail_predelay_ducker() {
    let rev = |decay: f64, pre: f64| {
        [("spaceOn", 1.0), ("reverbMix", 100.0), ("reverbDecay", decay), ("reverbPredelay", pre), ("duck", 0.0), ("reverbHpf", 20.0), ("reverbLpf", 20_000.0)]
    };
    let tail = |decay: f64| {
        let out = run(&rev(decay, 0.0), 96_000, impulse);
        rms(&out[0][48_000..72_000], 0)
    };
    let (short, long) = (tail(0.0), tail(100.0));
    assert!(db(long / short) > 10.0, "a long decay's tail at 1 s is {} dB over a short one's", db(long / short));
    let early = |pre: f64| first_over(&run(&rev(50.0, pre), 24_000, impulse)[0], LATENCY + 1, 1e-4).unwrap();
    let shift = early(100.0) - early(0.0);
    assert!(shift.abs_diff(4800) < 100, "predelay 100 ms moves the first sound by {shift} samples");
    // the ducker: a loud voice over the reverb of its own earlier burst
    let duck = |amount: f64| {
        let mut p = rev(70.0, 0.0).to_vec();
        p.push(("duck", amount));
        p.push(("reverbMix", 100.0));
        // a burst (0.2 s) then a steady voice (-12 dBFS): the reverb's return, with the voice taken out, is what is left
        let f = |n: u64, ch: usize| if n < 9600 { noise(0.5)(n, ch) } else { 0.0 };
        let out = run(&p, 48_000, f);
        rms(&out[0][9600 + 2400..9600 + 12_000], 0)
    };
    // (the voice is the burst itself: while it plays the return is turned down; compare the burst's own stretch)
    let during = |amount: f64| {
        let mut p = rev(70.0, 0.0).to_vec();
        p.push(("duck", amount));
        let out = run(&p, 48_000, noise(0.5));
        // (what the unit adds to the voice: its output less the voice, as late as the unit is)
        let voice = noise(0.5);
        let added: Vec<f32> = (24_000..48_000).map(|n| out[0][n] - voice((n - LATENCY) as u64, 0)).collect();
        rms(&added, 0)
    };
    assert!(db(during(100.0) / during(0.0)) < -3.0, "ducked: {} dB", db(during(100.0) / during(0.0)));
    let _ = duck;
    // the echo fed to the reverb: with no reverb mix the send is silent, with it the tail is longer
    let send = |to: f64| {
        let p = [("spaceOn", 1.0), ("delayMix", 0.0), ("delayTime", 200.0), ("delayFeedback", 0.0), ("delayToReverb", to), ("reverbMix", 100.0), ("reverbPredelay", 0.0), ("duck", 0.0)];
        let out = run(&p, 48_000, impulse);
        rms(&out[0][9600 + 2000..9600 + 6000], 0)
    };
    assert!(send(100.0) > send(0.0), "{} {}", send(100.0), send(0.0));
}

/// A module's switch fades: no step in the output when it is turned on or off while playing
#[test]
fn switches_do_not_click() {
    use lm_render::EventKind;
    let st = state(&[], &[("spaceOn", 1.0), ("reverbMix", 100.0), ("toneOn", 1.0), ("air", 100.0)]);
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(sine(300.0, 0.2))));
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let mut bench = Bench::effect(processor(2, &st), spec, 2, 0, source);
    let idx = |k: &str| DESCRIPTOR.schema().params.iter().position(|p| p.key == k).unwrap() as u32;
    let events = [
        lm_plugin::testing::Timed::new(24_000, EventKind::Param { index: idx("toneOn"), value: 0.0 }),
        lm_plugin::testing::Timed::new(30_000, EventKind::Param { index: idx("spaceOn"), value: 0.0 }),
    ];
    let out = bench.render(48_000, 256, &events, false);
    let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let own = step(12_000, 20_000);
    assert!(step(24_000, 26_000) < own * 1.5 + 0.01);
    assert!(step(30_000, 32_000) < own * 1.5 + 0.01);
    assert!(sane(&out));
}

/// The cost: the full chain, stereo, 48 kHz, in release, as a share of one core
#[test]
#[allow(clippy::print_stdout)]
fn cost() {
    let full = state(
        &[],
        &[
            ("inOn", 1.0), ("dynOn", 1.0), ("toneOn", 1.0), ("polishOn", 1.0), ("fxOn", 1.0), ("spaceOn", 1.0),
            ("denoise", 50.0), ("compress", 60.0), ("deEss", 50.0), ("focus", 30.0), ("body", 20.0), ("air", 40.0),
            ("bright", 40.0), ("drive", 40.0), ("double", 40.0), ("delayMix", 30.0), ("reverbMix", 30.0), ("delayToReverb", 30.0),
        ],
    );
    let secs = 10usize;
    let t = Instant::now();
    let out = run_state(2, &full, secs * 48_000, noise(0.2));
    let elapsed = t.elapsed().as_secs_f64();
    let share = elapsed / secs as f64 * 100.0;
    println!("vocalchain full chain: {share:.2} % of one core (stereo, 48 kHz, {} build)", if cfg!(debug_assertions) { "debug" } else { "release" });
    assert!(sane(&out));
    if !cfg!(debug_assertions) {
        assert!(share < 5.0, "{share} %");
    }
}

/// Every factory preset (presets/vocalchain/*.json) is a valid state, builds, and makes finite sound
#[test]
fn factory_presets() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("presets/vocalchain");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let st = lm_state::from_json(&text).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
        registry.complete(DESCRIPTOR.id, &st).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        let out = run_state(2, &st, 24_000, sine(400.0, 0.2));
        assert!(sane(&out), "{}", path.display());
        assert!(rms(&out[0], 12_000) > 0.01, "{} is silent", path.display());
        count += 1;
    }
    assert!((6..=10).contains(&count), "{count} presets");
}

/// Every module alone gives the same samples for any way the host cuts its blocks
#[test]
fn modules_do_not_depend_on_the_block_size() {
    for module in ["inOn", "dynOn", "toneOn", "polishOn", "fxOn", "spaceOn"] {
        let st = state(&[], &[(module, 1.0), ("denoise", 50.0), ("focus", 30.0), ("air", 30.0), ("body", 30.0), ("double", 50.0), ("delayMix", 30.0), ("delayToReverb", 30.0)]);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let render = |block: usize| {
            SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(noise(0.3))));
            Bench::effect(processor(2, &st), spec, 2, 0, source).render(12_000, block, &[], false)
        };
        let (a, b) = (render(32), render(100));
        let at = a[0].iter().zip(&b[0]).position(|(x, y)| x.to_bits() != y.to_bits());
        assert!(at.is_none(), "{module}: differs first at {at:?}");
    }
}
