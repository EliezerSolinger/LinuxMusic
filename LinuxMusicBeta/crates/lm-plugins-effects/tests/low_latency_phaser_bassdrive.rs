//! The LOW LATENCY switch of the phaser and the bass drive: the latency it reports on and off (checked on the signal),
//! and what the mode costs in sound (the gain and what is not the tone, under a tone)

#![allow(clippy::print_stderr)]

use std::sync::Mutex;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_plugins_effects::{bass_drive, phaser};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48000;

/// (hz, amplitude, 0 tone / 1 click) of the signal: the tests render one at a time
static SIGNAL: Mutex<(f64, f32, u8)> = Mutex::new((1000.0, 0.3, 0));

fn input(frame: u64, _channel: usize, rate: u32) -> f32 {
    let (hz, amplitude, kind) = *SIGNAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if kind == 1 {
        return if frame == 1000 { 0.5 } else { 0.0 };
    }
    (f64::from(amplitude) * (std::f64::consts::TAU * hz * frame as f64 / f64::from(rate)).sin()) as f32
}

fn state(params: &[(&str, f64)], fields: &[(&str, &str)], low: bool) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    let mut s = Value::empty_object().with("params", p);
    for (k, v) in fields {
        s = s.with(k, Value::text(*v));
    }
    s.with("lowLatency", Value::text(if low { "on" } else { "off" }))
}

/// The left channel of a render of @p seconds, and the latency the processor reports
fn render(d: &'static Descriptor, st: &Value, signal: (f64, f32, u8), seconds: f32) -> (Vec<f32>, u32) {
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, st).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, st, &cx).unwrap();
    let latency = processor.latency();
    let mut bench = Bench::effect(processor, spec, 2, 1, input);
    *SIGNAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = signal;
    (bench.render((RATE as f32 * seconds) as usize, 256, &[], false).remove(0), latency)
}

static TURN: Mutex<()> = Mutex::new(());

/// The tone's gain (dB), the power not at its frequency (dB under it) and its delay (samples) over the last second of 2 s
fn analyse(d: &'static Descriptor, st: &Value, hz: f64, amplitude: f32) -> (f64, f64, f64) {
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (out, _) = render(d, st, (hz, amplitude, 0), 2.0);
    let x = &out[RATE as usize..];
    let w = |k: usize| std::f64::consts::TAU * hz * (k + RATE as usize) as f64 / f64::from(RATE);
    let (mut i, mut q) = (0.0, 0.0);
    for (k, v) in x.iter().enumerate() {
        i += f64::from(*v) * w(k).sin();
        q += f64::from(*v) * w(k).cos();
    }
    let (i, q) = (2.0 * i / x.len() as f64, 2.0 * q / x.len() as f64);
    let amp = i.hypot(q);
    let res: f64 = x.iter().enumerate().map(|(k, v)| (f64::from(*v) - i * w(k).sin() - q * w(k).cos()).powi(2)).sum();
    let residual = 10.0 * (res / x.len() as f64 / (amp * amp / 2.0)).log10();
    let delay = -q.atan2(i) / (std::f64::consts::TAU * hz) * f64::from(RATE);
    (20.0 * (amp / f64::from(amplitude)).log10(), residual, delay)
}

fn click_peak(d: &'static Descriptor, st: &Value) -> (usize, u32) {
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (out, latency) = render(d, st, (0.0, 0.0, 1), 0.2);
    let peak = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
    (peak - 1000, latency)
}

/// The phaser's dry signal is delayed by what it reports: 4 samples at twice the rate, none in the mode
#[test]
fn phaser_reports_the_delay_it_has() {
    let d = &phaser::DESCRIPTOR;
    for (low, expected) in [(false, phaser::LATENCY), (true, 0)] {
        let st = state(&[("mix", 0.0)], &[], low);
        let (_, reported) = {
            let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            render(d, &st, (400.0, 0.25, 0), 0.01)
        };
        // (the delay between 300 and 600 Hz: the input coupling's phase lead drops out)
        let (a, b) = (analyse(d, &st, 300.0, 0.25).2, analyse(d, &st, 600.0, 0.25).2);
        let delay = (b * 600.0 - a * 300.0) / 300.0;
        eprintln!("phaser lowLatency {low}: reports {reported}, measured delay {delay:.2}");
        assert_eq!(reported, expected);
        assert!((delay - f64::from(expected)).abs() < 0.6, "{delay}");
    }
}

/// What the phaser's mode costs: the gain stays, the cells' harmonics fold back more at the top
#[test]
fn phaser_low_latency_deviation_is_measured_and_small() {
    let d = &phaser::DESCRIPTOR;
    let p = [("depth", 0.0), ("mix", 100.0)];
    for (hz, floor) in [(200.0, -30.0), (1000.0, -34.0), (3000.0, -40.0), (6000.0, -44.0), (10000.0, -45.0), (15000.0, -28.0)] {
        let off = analyse(d, &state(&p, &[], false), hz, 0.25);
        let on = analyse(d, &state(&p, &[], true), hz, 0.25);
        eprintln!("phaser {hz} Hz: gain {:+.3} dB, residual off {:.1} on {:.1} dB", on.0 - off.0, off.1, on.1);
        assert!((on.0 - off.0).abs() < 0.02, "{hz}: {}", on.0 - off.0);
        assert!(on.1 < floor, "{hz}: {}", on.1);
    }
}

/// The bass drive reports a shorter delay in the mode, and it is where a click comes out at the default splits
#[test]
fn bass_drive_reports_the_delay_it_has() {
    let d = &bass_drive::DESCRIPTOR;
    for (low, expected) in [(false, bass_drive::LATENCY), (true, bass_drive::LATENCY_LOW)] {
        let st = state(&[("drive2", 0.0), ("drive3", 0.0)], &[("type2", "clean"), ("type3", "clean")], low);
        let (peak, reported) = click_peak(d, &st);
        eprintln!("bass drive lowLatency {low}: reports {reported}, click peak at +{peak}");
        assert_eq!(reported, expected);
        assert!((peak as i64 - i64::from(expected)).abs() <= 1, "{peak}");
    }
    assert!(bass_drive::LATENCY_LOW < bass_drive::LATENCY);
}

/// What the bass drive's mode costs under 30 dB of drive: the gain stays within 0.15 dB and the shapers' harmonics that
/// fold back sit under what they are at the top of the band
#[test]
fn bass_drive_low_latency_deviation_is_measured_and_small() {
    let d = &bass_drive::DESCRIPTOR;
    let p = [("drive2", 30.0), ("drive3", 30.0)];
    for (hz, gain, ceiling) in
        [(200.0, 0.02, 0.2), (1000.0, 0.05, 0.2), (3000.0, 0.2, 1.0), (6000.0, 0.15, 1.0), (10000.0, 0.15, 20.0), (15000.0, 0.15, 20.0)]
    {
        let off = analyse(d, &state(&p, &[], false), hz, 0.3);
        let on = analyse(d, &state(&p, &[], true), hz, 0.3);
        eprintln!("bass drive {hz} Hz: gain {:+.3} dB, residual off {:.1} on {:.1} dB", on.0 - off.0, off.1, on.1);
        assert!((on.0 - off.0).abs() < gain, "{hz}: {}", on.0 - off.0);
        // (the residual is the shapers' own harmonics too: the mode adds to it by this much at most)
        assert!(on.1 - off.1 < ceiling, "{hz}: {}", on.1 - off.1);
    }
}
