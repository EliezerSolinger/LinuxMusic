//! The spring tank: it answers after its transit, rings with chirps (the low frequencies arriving later than the high)
//! and dies away over its decay.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::re201::TANK;
use lm_dsp::analog::spring::Tank;

#[test]
fn transit_and_decay() {
    let rate = 48000.0;
    let mut t = Tank::new(&TANK, rate);
    let y: Vec<f64> = (0..(4.0 * rate) as usize).map(|i| t.run(if i == 0 { 1.0 } else { 0.0 })).collect();
    let energy = |a: f64, b: f64| y[(a * rate) as usize..(b * rate) as usize].iter().map(|v| v * v).sum::<f64>();
    let first = y.iter().skip(1).position(|v| v.abs() > 1e-3).unwrap() as f64 / rate;
    let (early, late) = (energy(0.0, 0.5), energy(2.0, 2.5));
    eprintln!("first answer at {:.1} ms; energy 0-0.5 s {early:.4}, 2-2.5 s {late:.6}", first * 1e3);
    assert!(early > 0.0 && late < early * 1e-3, "{early} {late}");
    assert!((first - TANK.transits[0]).abs() < 0.003, "{first}");
    assert!(y.iter().all(|v| v.is_finite() && v.abs() < 2.0));
}
