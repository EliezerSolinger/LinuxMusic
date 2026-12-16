//! What the Fairchild 670 plugin costs in real time, stereo, 48 kHz, quiet (the defaults and the effect test material)
//! and limiting hard (a loud saw, INPUT up, the thresholds low, the fastest time constant):
//! `cargo test --release -p lm-session --test it fairchild670_cost -- --ignored --nocapture`

use std::time::Instant;

use lm_plugin::testing::{Bench, Timed, test_input, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::{EventKind, ProcessSpec};
use lm_state::Value;

const RATE: u32 = 48_000;
const SECONDS: usize = 4;

/// A loud saw at 1 kHz (+14 dBu peak ... well past the threshold)
fn loud_input(frame: u64, ch: usize, rate: u32) -> f32 {
    let t = frame as f64 / f64::from(rate) * (1000.0 + 7.0 * ch as f64);
    (0.9 * (2.0 * (t - (t + 0.5).floor()))) as f32
}

fn cost(input: fn(u64, usize, u32) -> f32, knobs: &[(u32, f32)]) -> (f64, f64) {
    let descriptors = lm_session::internal_descriptors();
    let registry = Registry::new(&descriptors).unwrap();
    let d = descriptors.iter().find(|d| d.id == "fairchild670").unwrap();
    let complete = registry.complete(d.id, &Value::empty_object()).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &complete, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    let events: Vec<Timed> =
        knobs.iter().map(|&(index, value)| Timed::new(0, EventKind::Param { index, value })).collect();
    let _ = bench.render(RATE as usize / 4, 256, &events, false);
    let frames = RATE as usize * SECONDS;
    let mut best = f64::MAX;
    let mut peak = 0.0f32;
    for _ in 0..3 {
        let t = Instant::now();
        let out = bench.render(frames, 256, &[], false);
        best = best.min(100.0 * t.elapsed().as_secs_f64() / SECONDS as f64);
        peak = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    }
    (best, f64::from(peak))
}

#[test]
#[ignore]
fn fairchild670_cost() {
    let (quiet, qp) = cost(test_input, &[]);
    eprintln!("COST quiet {quiet:6.2} % (peak {qp:.3})");
    // inputL/R 20 (no loss), thresholdL/R 10, timeL/R 1, dcL/R 0.9
    let hard = [(0, 20.0), (1, 20.0), (2, 10.0), (3, 10.0), (4, 1.0), (5, 1.0), (9, 0.9), (10, 0.9)];
    let (loud, lp) = cost(loud_input, &hard);
    eprintln!("COST loud  {loud:6.2} % (peak {lp:.3})");
    let slow = [(0, 20.0), (1, 20.0), (2, 10.0), (3, 10.0), (4, 4.0), (5, 4.0), (9, 0.9), (10, 0.9)];
    let (loud, lp) = cost(loud_input, &slow);
    eprintln!("COST loud, time 4 {loud:6.2} % (peak {lp:.3})");
}
