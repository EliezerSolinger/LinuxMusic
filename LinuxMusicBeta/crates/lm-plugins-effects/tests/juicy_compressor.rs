//! Juicy Compressor: the contract, and the spec's tests that apply to it (docs/juicy-research.md, "Tests"), at 44.1, 48,
//! 96 and 192 kHz where the test is rate-dependent. Test 11 (TCR) is here; the limiter's tests are in juicy_limiter.rs.

#![allow(clippy::print_stdout, clippy::type_complexity, clippy::manual_memcpy, clippy::manual_is_multiple_of)]

lm_plugin::contract_tests!(lm_plugins_effects::juicy_compressor::DESCRIPTOR, "juicycompressor");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::juicy_core::{Static, TruePeak, samples};
use lm_plugins_effects::juicy_compressor::DESCRIPTOR;
use lm_render::{ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
    static KEY: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

fn key_source(frame: u64, ch: usize, _rate: u32) -> f32 {
    KEY.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

struct Run {
    out: Vec<Vec<f32>>,
    latency: u32,
}

/// The unit at `rate`: `params` over its defaults, the type `ty`, fed `src`, with an optional key `key`
fn run(
    rate: u32,
    params: &[(&str, f64)],
    ty: &str,
    frames: usize,
    src: impl Fn(u64, usize) -> f32 + 'static,
    key: Option<Box<dyn Fn(u64, usize) -> f32>>,
) -> Run {
    run_tp(rate, params, ty, "off", frames, src, key)
}

/// [`run`] with the fixed limiter's `truePeak` switch (`off` or `on`)
fn run_tp(
    rate: u32,
    params: &[(&str, f64)],
    ty: &str,
    true_peak: &str,
    frames: usize,
    src: impl Fn(u64, usize) -> f32 + 'static,
    key: Option<Box<dyn Fn(u64, usize) -> f32>>,
) -> Run {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(src)));
    KEY.with(|s| *s.borrow_mut() = key);
    let keyed = KEY.with(|s| s.borrow().is_some());
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("type", Value::text(ty)).with("truePeak", Value::text(true_peak));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor: Box<dyn Processor> = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = if keyed {
        Bench::effect_keyed(processor, spec, 2, 0, source, Some(key_source))
    } else {
        Bench::effect(processor, spec, 2, 0, source)
    };
    let out = bench.render(frames, 256, &[], false);
    let latency = bench.processor_mut().latency();
    Run { out, latency }
}

fn noise(n: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(0x1234_5678_9abc_def1);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    ((x >> 40) as f32 / (1u64 << 23) as f32) - 1.0
}

fn sine(hz: f64, amp: f64, frame: u64, rate: u32) -> f32 {
    (amp * (frame as f64 * hz * std::f64::consts::TAU / f64::from(rate)).sin()) as f32
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

fn lin(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn true_peak(x: &[f32]) -> f64 {
    let mut tp = TruePeak::new();
    let mut m = 0.0f64;
    for v in x {
        m = m.max(tp.push(f64::from(*v), false));
    }
    m
}

// Test 1: transparency. Noise at -1 dBFS true peak, Threshold 0 dB and Gain 0: the input delayed by the latency, bit
// for bit (the fixed limiter never reached).
#[test]
fn t01_reset_is_a_delayed_wire_bit_exact() {
    for rate in RATES {
        let probe: Vec<f32> = (0..rate as u64 / 4).map(|n| noise(n * 2)).collect();
        let amp = (lin(-1.0) / true_peak(&probe)) as f32;
        let frames = (rate / 4) as usize;
        let r = run(rate, &[], "hard", frames, move |f, ch| amp * noise(f * 2 + ch as u64), None);
        let l = r.latency as usize;
        assert_eq!(l, samples(1.45, f64::from(rate)), "latency at {rate}");
        for ch in 0..2 {
            for i in 0..frames - l {
                assert_eq!(r.out[ch][i + l], amp * noise(i as u64 * 2 + ch as u64), "rate {rate} ch {ch} sample {i}");
            }
        }
    }
}

// Test 2: ceiling. +30 dB of Gain into noise, a 50 Hz tone and bursts, for every type: the fixed limiter holds 0 dBFS
// on the sample at every rate.
#[test]
fn t02_the_fixed_limiter_holds_zero_dbfs() {
    let types = ["hard", "hardr", "medium", "mediumr", "vintage", "vintager", "soft", "softr"];
    for rate in RATES {
        for ty in types {
            let frames = (rate / 10) as usize;
            let kinds: [(&str, Box<dyn Fn(u64, usize) -> f32>); 3] = [
                ("noise", Box::new(|f, ch| noise(f * 2 + ch as u64) * 0.5)),
                ("sine50", Box::new(|f, _| sine(50.0, 0.5, f, 48_000))),
                ("bursts", Box::new(|f, ch| {
                    let phase = f % 4800;
                    let env = if phase < 240 { 1.0 - phase as f32 / 240.0 } else { 0.0 };
                    env * noise(f * 2 + ch as u64) * 0.9
                })),
            ];
            for (name, f) in kinds {
                let r = run(rate, &[("gain", 30.0), ("thresh", -60.0)], ty, frames, move |fr, ch| f(fr, ch), None);
                let out = &r.out[0];
                assert!(peak(out) <= 1.0 + 1e-6, "{rate} {ty} {name}: sample peak {}", peak(out));
                // (the fixed limiter is a sample-peak clamp, section 3.4 of the spec: the reconstructed peak is not
                // bounded by it. Its overshoot on hot full-band material is printed, as a finding, not asserted.)
                let tp = true_peak(out);
                if db(tp) > 0.5 {
                    println!("finding: {rate} {ty} {name}: reconstructed peak {:.2} dB over 0 dBFS", db(tp));
                }
            }
        }
    }
}

// Test 3: latency. The fixed limiter's look-ahead is the reported latency: a Dirac comes out at exactly that many
// samples, at every rate.
#[test]
fn t03_a_dirac_comes_out_at_the_reported_latency() {
    for rate in RATES {
        let frames = (rate / 10) as usize;
        let r = run(rate, &[], "hard", frames, |f, _| if f == 1000 { 0.5 } else { 0.0 }, None);
        let got = r.out[0].iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
        assert_eq!(got, 1000 + r.latency as usize, "rate {rate}");
    }
}

// Test 4: static curve. DC levels (the peak detector reads a constant exactly) through each type, against section 4's
// curve within 0.05 dB: the knees 0, 6, 7 (Vintage) and 15 dB, the ratios 1, 2, 4 and 30; the Vintage easing beyond
// 10 dB over the threshold is in the deepest levels.
#[test]
fn t04_static_curve_of_every_type() {
    let rate = 48_000u32;
    let seg = (rate as f64 * 0.040) as usize;
    let levels: Vec<f64> = (0..=30).map(|i| -60.0 + 2.0 * i as f64).collect();
    let cases = [
        ("hard", 0.0, false),
        ("medium", 6.0, false),
        ("vintage", 7.0, true),
        ("soft", 15.0, false),
    ];
    for (ty, width, vintage) in cases {
        for ratio in [1.0, 2.0, 4.0, 30.0] {
            let lv = levels.clone();
            let total = seg * lv.len() + 4_000;
            let r = run(
                rate,
                &[("thresh", -40.0), ("ratio", ratio), ("attack", 0.0), ("release", 1.0), ("gain", 0.0)],
                ty,
                total,
                move |f, _| {
                    let k = (f as usize / seg).min(lv.len() - 1);
                    lin(lv[k]) as f32
                },
                None,
            );
            let lat = r.latency as usize;
            let s = 1.0 - 1.0 / ratio;
            let curve = Static { thresh: -40.0, s, width, vintage };
            for (k, lvl) in levels.iter().enumerate() {
                let end = seg * (k + 1) - 2;
                let i = end - 100;
                let inp = lin(*lvl);
                let out = f64::from(r.out[0][i + lat]);
                let gr = -db(out / inp);
                let want = curve.gr(*lvl);
                assert!(
                    (gr - want).abs() < 0.05,
                    "{ty} ratio {ratio} level {lvl}: GR {gr:.3} against the curve {want:.3}"
                );
            }
        }
    }
}

// Test 11: TCR. A 5 ms burst recovers (to 10 % of its reduction) in REL/4; two seconds of sustained compression recover
// in 2 REL. Hard/R with REL 200 ms and the attack at 0 ms: 50 ms and 400 ms.
#[test]
fn t11_tcr_release_follows_the_burst_or_the_sustain() {
    let rate = 48_000u32;
    let rel_ms = 200.0;
    let measure = |burst_ms: f64| -> f64 {
        let on = (rate as f64 * burst_ms / 1000.0) as u64;
        let total = (rate as f64 * (burst_ms / 1000.0 + 1.2)) as usize;
        let r = run(
            rate,
            &[("thresh", -20.0), ("ratio", 4.0), ("attack", 0.0), ("release", rel_ms), ("gain", 0.0)],
            "hardr",
            total,
            move |f, _| if f < on { lin(-6.0) as f32 } else { lin(-60.0) as f32 },
            None,
        );
        let lat = r.latency as usize;
        let gr: Vec<f64> = (0..total - lat).map(|i| -db(f64::from(r.out[0][i + lat]) / if (i as u64) < on { lin(-6.0) } else { lin(-60.0) })).collect();
        let peak = gr[..on as usize].iter().cloned().fold(0.0f64, f64::max).max(gr[on as usize..].iter().cloned().fold(0.0, f64::max));
        let after = on as usize;
        let back = gr[after..].iter().position(|g| *g <= 0.1 * peak).expect("recovers");
        back as f64 / f64::from(rate) * 1000.0
    };
    let short = measure(5.0);
    assert!((short - rel_ms / 4.0).abs() <= rel_ms / 4.0 * 0.05 + 0.5, "a 5 ms burst recovers in {short} ms, want {}", rel_ms / 4.0);
    let long = measure(2000.0);
    assert!((long - 2.0 * rel_ms).abs() <= 2.0 * rel_ms * 0.05 + 0.5, "2 s of compression recovers in {long} ms, want {}", 2.0 * rel_ms);
}

// Sidechain: a key routed to the unit sets the detector; the same signal with no key is not reduced by the key's level.
#[test]
fn the_key_drives_the_detector_only_when_routed() {
    let rate = 48_000u32;
    let frames = 24_000usize;
    let params = [("thresh", -20.0), ("ratio", 8.0), ("attack", 0.0), ("release", 1.0), ("gain", 0.0)];
    let quiet = lin(-30.0) as f32;
    let unkeyed = run(rate, &params, "hard", frames, move |_, _| quiet, None);
    let keyed = run(rate, &params, "hard", frames, move |_, _| quiet, Some(Box::new(|_, _| lin(-6.0) as f32)));
    let lat = unkeyed.latency as usize;
    let tail = frames - 2_000;
    let a = f64::from(unkeyed.out[0][tail]);
    let b = f64::from(keyed.out[0][tail]);
    assert!((a - f64::from(quiet)).abs() < 1e-6, "unkeyed: the quiet signal passes");
    assert!(b < f64::from(quiet) * 0.8, "keyed: the loud key reduces the quiet signal ({b} against {a})");
    assert!(lat > 0);
}

/// The cost of the unit per sample (release: `cargo test --release -p lm-plugins-effects --test juicy_compressor --
/// --ignored --nocapture`)
#[test]
#[ignore]
fn cpu_per_sample() {
    let frames = 4_800_000usize;
    let t = std::time::Instant::now();
    let _ = run(48_000, &[("thresh", -20.0), ("gain", 6.0)], "vintager", frames, |f, ch| noise(f * 2 + ch as u64) * 0.5, None);
    let secs = t.elapsed().as_secs_f64();
    println!("juicy-compressor vintager: {:.1} ns per frame (two channels)", secs * 1e9 / frames as f64);
}

// Test 16: the fixed limiter's true-peak switch. On, the reconstructed peak stays under 0 dBTP + 0.1 dB at every rate,
// the sample ceiling holds too, and the latency is the look-ahead and the estimator's 24 samples.
#[test]
fn t16_true_peak_switch_holds_0_dbtp() {
    for rate in RATES {
        let frames = (rate / 10) as usize;
        let r = run_tp(rate, &[("gain", 30.0), ("thresh", -60.0)], "hard", "on", frames, |f, ch| noise(f * 2 + ch as u64) * 0.5, None);
        assert_eq!(r.latency as usize, samples(1.45, f64::from(rate)) + 24, "rate {rate}: the latency with the true peak");
        let out = &r.out[0];
        assert!(peak(out) <= 1.0 + 1e-6, "rate {rate}: sample peak {}", peak(out));
        let tp = true_peak(out);
        assert!(tp <= lin(0.1) + 1e-6, "rate {rate}: reconstructed peak {:.3} dB against 0 dBTP", db(tp));
    }
}
