//! Kuassa Lite against the original amp: the same signal through both, per channel, at the default state, at the
//! INPUT and GAIN extremes and with the cabinet built in or off; the deviation is the error-to-signal ratio (ESR, dB)
//! and the largest sample difference (dB below the original's peak) after aligning the two latencies. The asserted
//! numbers are what was measured, with margin (`cargo test --release -p lm-plugins-amplifikation --test lite_ab --
//! --nocapture` prints the table). `cargo test --release ... --test lite_ab -- --ignored --nocapture` prints the cost.

#![allow(clippy::print_stderr)]

use std::cell::RefCell;
use std::time::Instant;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_plugins_amplifikation::{DESCRIPTOR, KUASSA_LITE};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

thread_local! {
    static INPUT: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

fn input(frame: u64, _channel: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.borrow().get(frame as usize).copied().unwrap_or(0.0))
}

fn split_mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Plucked notes and chords of a guitar (decaying harmonics, a low E, an A chord, a high bend) with a little noise
fn guitar(length: usize, rate: f64) -> Vec<f32> {
    let mut state = 4242u64;
    let notes: [(f64, &[f64]); 4] =
        [(82.41, &[82.41]), (110.0, &[110.0, 164.81, 220.0]), (196.0, &[196.0, 246.94, 293.66]), (659.26, &[659.26])];
    let segment = length / 8;
    (0..length)
        .map(|n| {
            let k = (n / segment) % 4;
            let t = (n % segment) as f64 / rate;
            let env = (-t * 4.0).exp() * (1.0 - (-t * 400.0).exp());
            let v: f64 = notes[k]
                .1
                .iter()
                .map(|f| {
                    (0..6)
                        .map(|h| (2.0 * std::f64::consts::PI * f * (h + 1) as f64 * t).sin() / (h + 1) as f64)
                        .sum::<f64>()
                })
                .sum::<f64>()
                / notes[k].1.len() as f64;
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let noise = (split_mix(state) >> 40) as f64 / 16_777_216.0 * 2.0 - 1.0;
            (0.5 * env * v + 0.003 * noise) as f32
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    channel: &'static str,
    cabinet: &'static str,
    /// input, gain, bass, middle, treble, presence, volume
    knobs: [f64; 7],
}

const DEFAULT: [f64; 7] = [0.2, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5];

fn state(case: &Case) -> Value {
    let mut params = Value::empty_object();
    for (key, v) in lm_plugins_amplifikation::KNOBS.iter().zip(case.knobs) {
        params = params.with(key, Value::real(v).unwrap());
    }
    Value::empty_object()
        .with(PARAMS_KEY, params)
        .with("channel", Value::text(case.channel))
        .with("cabinet", Value::text(case.cabinet))
        .with("ir", Value::NULL)
}

fn build(d: &'static Descriptor, case: &Case, rate: u32) -> Box<dyn lm_render::Processor> {
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state(case)).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    registry.build(d.id, &complete, &cx).unwrap()
}

fn render(d: &'static Descriptor, case: &Case, rate: u32, length: usize) -> (Vec<f32>, usize) {
    let processor = build(d, case, rate);
    let latency = processor.latency() as usize;
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let out = Bench::effect(processor, spec, 2, 0, input).render(length + 4096, 256, &[], true);
    (out[0].clone(), latency)
}

/// (ESR in dB, largest difference in dB re the original's peak) of the Lite against the original on `case`. Both
/// report the same latency (the Lite keeps the original's filters' length and converters), so the outputs line up
/// frame for frame
fn deviation(case: &Case, rate: u32) -> (f64, f64) {
    let length = rate as usize * 4;
    INPUT.with(|i| *i.borrow_mut() = guitar(length, f64::from(rate)));
    let (a, la) = render(&DESCRIPTOR, case, rate, length);
    let (b, lb) = render(&KUASSA_LITE, case, rate, length);
    assert_eq!(la, lb, "the two report the same latency");
    // (from 0.25 s: past the start-up)
    let (mut err, mut sig, mut peak, mut worst) = (0.0f64, 0.0f64, 1.0e-9f64, 0.0f64);
    for n in rate as usize / 4..length {
        let (x, y) = (f64::from(a[n + la]), f64::from(b[n + lb]));
        err += (x - y) * (x - y);
        sig += x * x;
        peak = peak.max(x.abs());
        worst = worst.max((x - y).abs());
    }
    (10.0 * (err / sig).log10(), 20.0 * (worst / peak).log10())
}

const CHANNELS: [&str; 3] = ["clean", "rhythm", "lead"];

fn cases(channel: &'static str) -> Vec<Case> {
    let k = |name, cabinet, knobs| Case { name, channel, cabinet, knobs };
    vec![
        k("default", "int", DEFAULT),
        k("default, cabinet off", "off", DEFAULT),
        k("input 1.0", "int", [1.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5]),
        k("input 0.05", "int", [0.05, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5]),
        k("gain 1.0", "int", [0.2, 1.0, 0.5, 0.5, 0.5, 0.5, 0.5]),
        k("gain 0.05", "int", [0.2, 0.05, 0.5, 0.5, 0.5, 0.5, 0.5]),
        k("input 1, gain 1", "int", [1.0, 1.0, 0.5, 0.5, 0.5, 0.5, 0.5]),
        k("all knobs 1.0", "int", [1.0; 7]),
        k("scooped, presence 1", "int", [0.4, 0.8, 1.0, 0.0, 1.0, 1.0, 0.5]),
    ]
}

/// The table (printed) and the worst per channel
fn table(rate: u32) -> [(f64, f64); 3] {
    let mut worst = [(f64::MIN, f64::MIN); 3];
    for (c, channel) in CHANNELS.iter().enumerate() {
        for case in cases(channel) {
            let (esr, max) = deviation(&case, rate);
            eprintln!("{rate} {channel:<7} {:<22} ESR {esr:7.1} dB   max {max:7.1} dB", case.name);
            worst[c] = (worst[c].0.max(esr), worst[c].1.max(max));
        }
        eprintln!("{rate} {channel:<7} WORST ESR {:7.1} dB   max {:7.1} dB", worst[c].0, worst[c].1);
    }
    worst
}

/// The worst deviation per channel at 48 kHz stays where it was measured (ESR dB, max dB), with margin
#[test]
fn deviation_at_48000_stays_within_the_measured() {
    let worst = table(48_000);
    let limits = LIMITS_48;
    for c in 0..3 {
        assert!(worst[c].0 <= limits[c].0, "{}: ESR {} > {}", CHANNELS[c], worst[c].0, limits[c].0);
        assert!(worst[c].1 <= limits[c].1, "{}: max {} > {}", CHANNELS[c], worst[c].1, limits[c].1);
    }
}

#[test]
fn deviation_at_44100_stays_within_the_measured() {
    let worst = table(44_100);
    let limits = LIMITS_44;
    for c in 0..3 {
        assert!(worst[c].0 <= limits[c].0, "{}: ESR {} > {}", CHANNELS[c], worst[c].0, limits[c].0);
        assert!(worst[c].1 <= limits[c].1, "{}: max {} > {}", CHANNELS[c], worst[c].1, limits[c].1);
    }
}

/// (ESR, max) dB per channel: measured worst (clean -128/-117, rhythm -65.8/-55.8, lead -64.6/-55.8 at both rates) with
/// 5 dB of margin; the aim was ESR below -40 (clean) and -30 (lead)
const LIMITS_48: [(f64, f64); 3] = [(-120.0, -110.0), (-60.0, -50.0), (-59.0, -50.0)];
const LIMITS_44: [(f64, f64); 3] = LIMITS_48;

fn cost(d: &'static Descriptor, channel: &'static str, rate: u32) -> f64 {
    let case = Case { name: "cost", channel, cabinet: "int", knobs: DEFAULT };
    let seconds = 2;
    INPUT.with(|i| *i.borrow_mut() = guitar(rate as usize * (seconds + 1), f64::from(rate)));
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let mut bench = Bench::effect(build(d, &case, rate), spec, 2, 0, input);
    let _ = bench.render(rate as usize / 4, 256, &[], false);
    let mut best = f64::MAX;
    for _ in 0..8 {
        let t = Instant::now();
        let _ = bench.render(rate as usize * seconds, 256, &[], false);
        best = best.min(100.0 * t.elapsed().as_secs_f64() / seconds as f64);
    }
    best
}

/// Percent of one core (stereo, blocks of 256, best of 8 runs of 2 s): `-- --ignored --nocapture`
#[test]
#[ignore]
fn cost_of_the_original_and_the_lite() {
    for rate in [48_000, 44_100] {
        for channel in CHANNELS {
            let (o, l) = (cost(&DESCRIPTOR, channel, rate), cost(&KUASSA_LITE, channel, rate));
            eprintln!("COST {rate} {channel:<7} original {o:6.3} %   lite {l:6.3} %   ratio {:.2}x", o / l);
        }
    }
}
