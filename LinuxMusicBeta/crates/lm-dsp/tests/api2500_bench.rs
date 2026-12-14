//! What an API 2500 costs (not a test: `cargo test --release --test api2500_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::api2500::{Api2500, Api2500Settings, Blend, Thrust, Topology};
use lm_dsp::math::sin;

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for (name, s) in [
        ("default", Api2500Settings::default()),
        (
            "OLD, LOUD, parallel",
            Api2500Settings {
                topology: Topology::FeedBack,
                thrust: Thrust::Loud,
                blend: Blend::Parallel,
                threshold_dbu: -15.0,
                ..Default::default()
            },
        ),
    ] {
        let mut u = Api2500::new(rate, None, 2);
        u.set(&s);
        let us = (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                for i in 0..n {
                    let x = (0.5 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32;
                    let mut f = [x, 0.5 * x];
                    u.process(&mut f);
                }
                t.elapsed().as_secs_f64() * 1e6 / n as f64
            })
            .fold(f64::MAX, f64::min);
        eprintln!(
            "{name}: {us:.3} us per stereo sample, {:.2} % of a core at 48 kHz (GR {:.1} dB)",
            us * rate / 1e4,
            u.reduction(0)
        );
    }
}
