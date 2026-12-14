//! What a Fairchild 670 costs (not a test: `cargo test --release --test fairchild670_bench -- --ignored --nocapture`):
//! at rest (a quiet sine, the defaults) and limiting hard (a loud saw, INPUT up, the thresholds low, the fastest time
//! constant), where the sidechain's diodes and stages work the most

#![allow(clippy::print_stderr)]

use lm_dsp::analog::fairchild670::{Fairchild670, Fairchild670Circuit, Fairchild670Settings};
use lm_dsp::math::sin;

fn loud() -> Fairchild670Settings {
    Fairchild670Settings {
        input_db: [0.0; 2],
        ac_threshold: [1.0; 2],
        dc_threshold: [0.9; 2],
        time_constant: [1; 2],
        ..Default::default()
    }
}

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for (name, settings, level, saw) in [
        ("quiet", Fairchild670Settings::default(), 0.5, false),
        ("loud", loud(), 0.9, true),
        ("loud-slow", Fairchild670Settings { time_constant: [4; 2], ..loud() }, 0.9, false),
    ] {
        for channels in [1, 2] {
            for circuit in [false, true] {
                let only = std::env::var("LM_BENCH_ONLY").unwrap_or_default();
                if (circuit && name != "quiet") || (!only.is_empty() && only != name) || (circuit && !only.is_empty()) {
                    continue;
                }
                let mut e = Fairchild670::new(rate, None, channels);
                let mut c = Fairchild670Circuit::new(rate, None, channels);
                e.set(&settings);
                c.set(&settings);
                let us = (0..std::env::var("LM_BENCH_REPEAT").ok().and_then(|v| v.parse().ok()).unwrap_or(3))
                    .map(|_| {
                        let t = std::time::Instant::now();
                        for i in 0..n {
                            let ph = 1000.0 * i as f64 / rate;
                            let x = if saw {
                                (level * (2.0 * (ph - (ph + 0.5).floor()))) as f32
                            } else {
                                (level * sin(2.0 * std::f64::consts::PI * ph)) as f32
                            };
                            let mut f = [x, x];
                            if circuit { c.process(&mut f[..channels]) } else { e.process(&mut f[..channels]) }
                        }
                        t.elapsed().as_secs_f64() * 1e6 / n as f64
                    })
                    .fold(f64::MAX, f64::min);
                eprintln!(
                    "{name}: {channels} channel(s), {}: {us:.3} us per sample, {:.1} % of a core at 48 kHz (GR {:.1} dB)",
                    if circuit { "the circuits" } else { "the equations" },
                    us * rate / 1e4,
                    if circuit { c.reduction(0) } else { e.reduction(0) }
                );
            }
        }
    }
    let t = std::time::Instant::now();
    let _ = Fairchild670::new(rate, Some(3), 2);
    eprintln!("a unit built in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
}
