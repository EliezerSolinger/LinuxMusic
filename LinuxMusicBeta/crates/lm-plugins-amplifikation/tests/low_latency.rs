//! The LOW LATENCY switch of `amplifikation` and `kuassa-lite`: off is the sound as it was (hashes of renders kept from
//! before the switch), the latency reported on and off is the real delay (an impulse's group delay in the guitar's band),
//! what the minimum-phase filters cost in fidelity (the bands' levels of a guitar signal and the small-signal response,
//! measured and asserted with margin), the switch while playing, and the external cabinet. `-- --ignored --nocapture`
//! prints the CPU on and off.

#![allow(clippy::print_stderr)]

use std::sync::Arc;

use lm_plugin::testing::{Bench, test_input, test_resources};
use lm_plugin::{BuildContext, Descriptor, Loaded, Registry, ResourceView};
use lm_plugins_amplifikation::minphase::band_delay;
use lm_plugins_amplifikation::{DESCRIPTOR, KNOBS, KUASSA_LITE};
use lm_render::{Adopted, ProcessSpec, SampleData};
use lm_state::{PARAMS_KEY, Resource, Value};
use std::time::Instant;

const DEFAULT: [f64; 7] = [0.2, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5];

fn state(channel: &str, cabinet: &str, knobs: [f64; 7], low: bool) -> Value {
    let mut params = Value::empty_object();
    for (key, v) in KNOBS.iter().zip(knobs) {
        params = params.with(key, Value::real(v).unwrap());
    }
    Value::empty_object()
        .with(PARAMS_KEY, params)
        .with("channel", Value::text(channel))
        .with("cabinet", Value::text(cabinet))
        .with("ir", Value::NULL)
        .with("lowLatency", Value::text(if low { "on" } else { "off" }))
}

fn build_with(
    d: &'static Descriptor,
    st: &Value,
    rate: u32,
    resources: &ResourceView,
) -> (Box<dyn lm_render::Processor>, ProcessSpec) {
    let registry = Registry::new(&[d]).unwrap();
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources, channels: 2, offline: false };
    (registry.build(d.id, st, &cx).unwrap(), spec)
}

fn build(d: &'static Descriptor, st: &Value, rate: u32) -> (Box<dyn lm_render::Processor>, ProcessSpec) {
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, st).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    build_with(d, &complete, rate, &resources)
}

fn render(
    d: &'static Descriptor,
    st: &Value,
    rate: u32,
    input: fn(u64, usize, u32) -> f32,
    frames: usize,
) -> (Vec<f32>, u32) {
    let (mut all, latency) = render_all(d, st, rate, input, frames);
    (all.swap_remove(0), latency)
}

fn render_all(
    d: &'static Descriptor,
    st: &Value,
    rate: u32,
    input: fn(u64, usize, u32) -> f32,
    frames: usize,
) -> (Vec<Vec<f32>>, u32) {
    let (p, spec) = build(d, st, rate);
    let latency = p.latency();
    (Bench::effect(p, spec, 2, 0, input).render(frames, 256, &[], false), latency)
}

fn fnv(out: &[Vec<f32>]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for ch in out {
        for v in ch {
            h = (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

fn cases() -> Vec<(&'static Descriptor, &'static str, &'static str, [f64; 7], u32)> {
    let mut v = Vec::new();
    for d in [&DESCRIPTOR, &KUASSA_LITE] {
        for channel in ["clean", "rhythm", "lead"] {
            v.push((d, channel, "int", DEFAULT, 48_000));
        }
        v.push((d, "rhythm", "off", [1.0; 7], 48_000));
        v.push((d, "lead", "int", DEFAULT, 44_100));
    }
    v
}

/// Off is the sound the plugins made before the switch existed: hashes of 1 s renders (both channels), kept from then
/// (amplifikation then kuassa-lite: clean, rhythm, lead, rhythm with the cabinet off and every knob at 1, lead at 44.1 kHz)
#[test]
fn low_latency_off_is_the_old_sound() {
    let h: Vec<u64> = cases()
        .iter()
        .map(|(d, c, cab, k, r)| fnv(&render_all(d, &state(c, cab, *k, false), *r, test_input, 48_000).0))
        .collect();
    assert_eq!(h, OLD, "{h:016x?}");
}
const OLD: [u64; 10] = [
    0xf3f8_fbf0_ed8e_0e31,
    0xdc60_fc39_dfa4_b3c5,
    0x501c_4e13_c24e_bd5d,
    0x93f9_5f11_9d90_4df1,
    0x950c_8111_a8bb_d619,
    0x29a4_563c_7f00_8f65,
    0x8994_ddab_4ec0_5325,
    0xe336_3db7_3471_15ed,
    0xc450_8a51_4bf1_01a5,
    0x7053_5626_07ac_7855,
];

fn impulse(frame: u64, _ch: usize, _rate: u32) -> f32 {
    if frame == 0 { 0.002 } else { 0.0 }
}

/// An impulse's group delay (frames) in the guitar's band, 80 Hz to 5 kHz
fn true_delay(d: &'static Descriptor, st: &Value, rate: u32) -> f64 {
    let (h, _) = render(d, st, rate, impulse, 16384);
    band_delay(&h, 80.0 / f64::from(rate), 5000.0 / f64::from(rate))
}

/// The latency reported is the delay: off reports the legacy's 448 (496 on lead) and is 14 frames short of what an
/// impulse shows with the cabinet off (the power amp's response is delayed 77 frames, not the 64 the legacy counted); on
/// reports within 5 frames of it, under 3 ms on every channel at 48 kHz
#[test]
fn low_latency_reports_the_true_latency() {
    for d in [&DESCRIPTOR, &KUASSA_LITE] {
        for (channel, off_reported) in [("clean", 448), ("rhythm", 448), ("lead", 496)] {
            let off = state(channel, "off", DEFAULT, false);
            let on = state(channel, "off", DEFAULT, true);
            let (lo, ln) = (build(d, &off, 48_000).0.latency(), build(d, &on, 48_000).0.latency());
            let (to, tn) = (true_delay(d, &off, 48_000), true_delay(d, &on, 48_000));
            eprintln!("{} {channel}: off reports {lo} (impulse {to:.1}), on reports {ln} (impulse {tn:.1})", d.id);
            assert_eq!(lo, off_reported);
            assert!((to - f64::from(lo) - 14.0).abs() < 4.0, "off: {to} vs {lo}");
            assert!((tn - f64::from(ln)).abs() <= 5.0, "on: {tn} vs {ln}");
            assert!(f64::from(ln) < 0.003 * 48_000.0, "{ln}");
        }
    }
}

/// The external cabinet's convolution has no block of delay on: 256 frames less
#[test]
fn low_latency_external_cabinet_has_no_block() {
    let key = Resource::of_content("audio", b"low-latency-ir").unwrap();
    let ir: Vec<f32> =
        (0..700).map(|i| (-(i as f32) / 100.0).exp() * (((i * 7919) % 101) as f32 / 101.0 - 0.5)).collect();
    let resources = ResourceView::new()
        .with(key.clone(), Loaded::Audio(Arc::new(SampleData::from_channels(48_000, vec![ir]).unwrap())));
    let mut latencies = Vec::new();
    for low in [false, true] {
        let st = state("rhythm", "ext", DEFAULT, low).with("ir", Value::resource(key.clone()));
        let (p, _) = build_with(&DESCRIPTOR, &st, 48_000, &resources);
        latencies.push(p.latency());
    }
    let none = build(&DESCRIPTOR, &state("rhythm", "ext", DEFAULT, true), 48_000).0.latency();
    assert_eq!(latencies[0], 448 + 256);
    assert_eq!(latencies[1], none, "the ext cabinet adds nothing on");
}

/// A plucked guitar: notes and chords of six harmonics with a decaying envelope, a note every half second
fn guitar(frame: u64, _ch: usize, rate: u32) -> f32 {
    let half = u64::from(rate) / 2;
    let t = (frame % half) as f64 / f64::from(rate);
    let notes: [&[f64]; 4] = [&[82.41], &[110.0, 164.81, 220.0], &[196.0, 246.94, 293.66], &[659.26]];
    let chord = notes[((frame / half) % 4) as usize];
    let env = (-t * 4.0).exp() * (1.0 - (-t * 400.0).exp());
    let v: f64 = chord
        .iter()
        .map(|f| (1..=6).map(|h| (2.0 * std::f64::consts::PI * f * f64::from(h) * t).sin() / f64::from(h)).sum::<f64>())
        .sum::<f64>()
        / chord.len() as f64;
    (0.5 * env * v) as f32
}

/// The bands the deviations are measured in (Hz)
const BANDS: [(f64, f64); 7] = [
    (100.0, 300.0),
    (300.0, 1000.0),
    (1000.0, 3000.0),
    (3000.0, 6000.0),
    (6000.0, 10000.0),
    (10000.0, 14000.0),
    (14000.0, 18000.0),
];

/// The mean power (dB) of `x` in each of the bands: 2048-point Hann frames every 8192 samples from the start
fn bands(x: &[f32], rate: u32) -> Vec<f64> {
    let size = 2048;
    let mut acc = vec![0.0f64; size / 2];
    let mut at = 0;
    while at + size <= x.len() {
        for (k, a) in acc.iter_mut().enumerate() {
            let w = 2.0 * std::f64::consts::PI * k as f64 / size as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in x[at..at + size].iter().enumerate() {
                let h = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / size as f64).cos();
                re += f64::from(*v) * h * (w * i as f64).cos();
                im -= f64::from(*v) * h * (w * i as f64).sin();
            }
            *a += re * re + im * im;
        }
        at += 4 * size;
    }
    BANDS
        .iter()
        .map(|(lo, hi)| {
            let (k0, k1) =
                ((lo / f64::from(rate) * size as f64) as usize, (hi / f64::from(rate) * size as f64) as usize);
            10.0 * (acc[k0..k1].iter().sum::<f64>() / (k1 - k0) as f64 + 1e-30).log10()
        })
        .collect()
}

/// `b` shifted to line up with `a` (the shift in 0 to `max`, by the smallest error)
fn align(a: &[f32], b: &[f32], max: usize) -> (usize, f64) {
    let n = a.len() - max;
    let mut best = (0, f64::MAX);
    for shift in 0..=max {
        let (mut e, mut s) = (0.0f64, 0.0f64);
        for i in a.len() / 4..n {
            let (x, y) = (f64::from(a[i]), f64::from(b[i + shift]));
            e += (x - y) * (x - y);
            s += x * x;
        }
        if e / s < best.1 {
            best = (shift, e / s);
        }
    }
    best
}

/// What the mode costs, per case: the guitar's output in seven bands (the level of each against the original's, and
/// what the original has there against its loudest band) and the waveform's ESR after lining the two up (the filters'
/// phase differs, so the waveforms do not match: the number is only printed)
#[test]
fn low_latency_deviation() {
    let rate_of = |c: &(&Descriptor, &str, &str, [f64; 7], u32)| c.4;
    for case in cases().iter().filter(|c| c.0.id == "amplifikation" && rate_of(c) == 48_000) {
        let (d, channel, cabinet, knobs, rate) = *case;
        let frames = rate as usize * 3;
        let (a, la) = render(d, &state(channel, cabinet, knobs, false), rate, guitar, frames + 1024);
        let (b, lb) = render(d, &state(channel, cabinet, knobs, true), rate, guitar, frames + 1024);
        let (shift, esr) = align(&a[la as usize..frames], &b[lb as usize..], 700);
        let _ = shift;
        let (sa, sb) = (
            bands(&a[la as usize..frames], rate),
            bands(&b[(lb as usize + shift)..(lb as usize + shift + frames - la as usize)], rate),
        );
        let loud = sa.iter().copied().fold(f64::MIN, f64::max);
        let rows: Vec<String> = sa.iter().zip(&sb).map(|(x, y)| format!("{:+.2}", y - x)).collect();
        let abs: Vec<String> = sa.iter().map(|x| format!("{:.0}", x - loud)).collect();
        eprintln!(
            "{channel} {cabinet}: ESR {:.1} dB; on-off per band {} ; off re loudest {}",
            10.0 * esr.log10(),
            rows.join(" "),
            abs.join(" ")
        );
        for (k, ((x, y), (lo, _))) in sa.iter().zip(&sb).zip(BANDS).enumerate() {
            let limit = [0.6, 0.6, 0.6, 0.8, 1.0, 3.5, 7.5][k];
            assert!((y - x).abs() < limit, "{channel} {cabinet}: band from {lo} Hz differs by {:.2} dB", y - x);
        }
    }
}

/// The small-signal response (an impulse of -54 dBFS), on against off, in the bands: the magnitude is the filters' own
/// and the same
#[test]
fn low_latency_small_signal_response() {
    for channel in ["clean", "rhythm", "lead"] {
        let (a, _) = render(&DESCRIPTOR, &state(channel, "int", DEFAULT, false), 48_000, impulse, 16384);
        let (b, _) = render(&DESCRIPTOR, &state(channel, "int", DEFAULT, true), 48_000, impulse, 16384);
        let rows: Vec<f64> = BANDS
            .iter()
            .map(|(lo, hi)| {
                let p = |h: &[f32]| {
                    let (mut sum, mut n) = (0.0, 0);
                    let mut f = *lo;
                    while f < *hi {
                        let w = 2.0 * std::f64::consts::PI * f / 48_000.0;
                        let (mut re, mut im) = (0.0, 0.0);
                        for (i, v) in h.iter().enumerate() {
                            re += f64::from(*v) * (w * i as f64).cos();
                            im -= f64::from(*v) * (w * i as f64).sin();
                        }
                        sum += re * re + im * im;
                        n += 1;
                        f += 50.0;
                    }
                    10.0 * (sum / f64::from(n) + 1e-30).log10()
                };
                p(&b) - p(&a)
            })
            .collect();
        let shown: Vec<String> = rows.iter().map(|r| format!("{r:+.2}")).collect();
        eprintln!("{channel}: small-signal on-off per band {}", shown.join(" "));
        // (the clean channel is linear at this level: the same to a hundredth; the others' curves feel the phase, 1.2 dB)
        let limit = if channel == "clean" { 0.05 } else { 1.6 };
        assert!(rows.iter().all(|r| r.abs() < limit), "{channel}: {rows:?}");
    }
}

/// Changing the mode while playing: no click (the other mode's chain plays out under a 20 ms crossfade), either way
#[test]
fn low_latency_switch_without_a_click() {
    for d in [&DESCRIPTOR, &KUASSA_LITE] {
        for (from, to) in [(false, true), (true, false)] {
            let st = |low| state("lead", "int", DEFAULT, low);
            let (p, spec) = build(d, &st(from), 48_000);
            let mut bench = Bench::effect(p, spec, 2, 0, guitar);
            let before = bench.render(48_000, 256, &[], false);
            let (q, _) = build(d, &st(to), 48_000);
            let (adopted, _old) = bench.replace(q, true);
            assert_eq!(adopted, Adopted::Yes);
            let after = bench.render(48_000, 256, &[], false);
            let step = |x: &[f32]| x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            // (the signal's own largest step, over the second before; the seam is the first 40 ms after the change)
            let normal = step(&before[0][24_000..]).max(step(&after[0][12_000..]));
            let seam = step(&after[0][..1920]);
            eprintln!("{} {from}->{to}: seam step {seam:.4}, normal step {normal:.4}", d.id);
            assert!(seam < 1.5 * normal + 0.01, "{seam} vs {normal}");
        }
    }
}

/// CPU, stereo at 48 kHz, percent of one core: `-- --ignored --nocapture`
#[test]
#[ignore]
fn cost_on_and_off() {
    for d in [&DESCRIPTOR, &KUASSA_LITE] {
        for channel in ["clean", "rhythm", "lead"] {
            let mut cost = [0.0; 2];
            for (k, low) in [false, true].into_iter().enumerate() {
                let (p, spec) = build(d, &state(channel, "int", DEFAULT, low), 48_000);
                let mut bench = Bench::effect(p, spec, 2, 0, guitar);
                let _ = bench.render(12_000, 256, &[], false);
                let mut best = f64::MAX;
                for _ in 0..8 {
                    let t = Instant::now();
                    let _ = bench.render(96_000, 256, &[], false);
                    best = best.min(100.0 * t.elapsed().as_secs_f64() / 2.0);
                }
                cost[k] = best;
            }
            eprintln!("COST {} {channel}: off {:.3} %  on {:.3} %", d.id, cost[0], cost[1]);
        }
    }
}
