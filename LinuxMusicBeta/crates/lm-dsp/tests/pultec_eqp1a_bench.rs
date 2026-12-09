//! What a Pultec EQP-1A costs, and its distortion and headroom (not a test: `cargo test --release --test
//! pultec_eqp1a_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::pultec_eqp1a::{EqP1a, EqP1aCircuit, EqP1aSettings};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    let s = EqP1aSettings { low_boost: 5.0, high_boost: 5.0, ..Default::default() };
    let mut equations = EqP1a::new(rate, None, 1);
    equations.set(&s);
    let mut circuit = EqP1aCircuit::new(rate, None, 1);
    circuit.set(&s);
    type Run = Box<dyn FnMut(&mut [f32])>;
    let mut units: [(&str, Run); 2] =
        [("equations", Box::new(move |f| equations.process(f))), ("circuit", Box::new(move |f| circuit.process(f)))];
    for (name, u) in &mut units {
        let us = (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                for i in 0..n {
                    let mut f = [(0.3 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
                    u(&mut f);
                }
                t.elapsed().as_secs_f64() * 1e6 / n as f64
            })
            .fold(f64::MAX, f64::min);
        eprintln!("{name}: {us:.3} us per sample, {:.1} % of a core at 48 kHz", us * rate / 1e4);
    }
}

/// THD at 1 kHz for a level (dBu)
#[test]
#[ignore]
fn distortion() {
    let rate = 48000.0;
    for dbu in [4.0, 10.0, 16.0, 20.0, 24.0, 28.0] {
        let mut u = EqP1a::new(rate, None, 1);
        let a = 0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT);
        let n = 48000;
        let mut y = Vec::with_capacity(n);
        for i in 0..n {
            let mut f = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
            u.process(&mut f);
            y.push(f64::from(f[0]));
        }
        let tail = &y[24000..];
        let h = |k: f64| {
            let (mut s, mut c) = (0.0, 0.0);
            for (i, v) in tail.iter().enumerate() {
                let ph = 2.0 * std::f64::consts::PI * 1000.0 * k * (i + 24000) as f64 / rate;
                s += v * sin(ph);
                c += v * cos(ph);
            }
            (s * s + c * c).sqrt()
        };
        let f = h(1.0);
        let rest: f64 = (2..8).map(|k| h(k as f64)).map(|v| v * v).sum::<f64>().sqrt();
        eprintln!(
            "{dbu} dBu: THD {:.3} %, gain {:.2} dB",
            100.0 * rest / f,
            20.0 * log10(f * 2.0 / tail.len() as f64 / a)
        );
    }
}
