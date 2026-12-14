//! What an API 550A / 550B costs (not a test: `cargo test --release --test api550_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::api550::{Api550, Api550Settings, BandSettings, Model};
use lm_dsp::math::sin;

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for model in [Model::A, Model::B] {
        for (name, all) in [("flat", false), ("all bands boosting", true)] {
            let mut s = Api550Settings::default();
            if all {
                for b in 0..model.bands().len() {
                    s.bands[b] = BandSettings { frequency: 2, step: if b % 2 == 0 { 5 } else { -4 }, shelf: false };
                }
            }
            let mut u = Api550::new(model, rate, None, 2);
            u.set(&s);
            let us = (0..5)
                .map(|_| {
                    let t = std::time::Instant::now();
                    for i in 0..n {
                        let x = (0.3 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32;
                        let mut f = [x, -x];
                        u.process(&mut f);
                    }
                    t.elapsed().as_secs_f64() * 1e6 / n as f64
                })
                .fold(f64::MAX, f64::min);
            eprintln!("{model:?} {name}: {us:.3} us per stereo sample, {:.2} % of a core at 48 kHz", us * rate / 1e4);
        }
    }
}
