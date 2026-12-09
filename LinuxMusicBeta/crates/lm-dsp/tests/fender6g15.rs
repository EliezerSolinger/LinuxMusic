//! The 6G15: the recovery and the mixer's equations against their reference circuit (`spice/fender6g15-recovery.cir`)
//! at TONE's and MIXER's positions, the dry signal alone at MIXER's dry end, the reverb's first answer after the
//! springs' transit.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::fender6g15::{F6g15, F6g15Settings, TANK, V1A, V1B, mixer_networks};
use lm_dsp::analog::network::Network;
use lm_dsp::circuit::Circuit;
use lm_dsp::math::{cos, log10, sin};

const RATE: f64 = 96000.0;

/// The recovery circuit's output amplitude for a sine of 1 mV at @p f on input @p which (0 the pickup, 1 the dry)
fn circuit(tone: f64, mixer: f64, which: usize, f: f64) -> f64 {
    let mut c = Circuit::from_text(include_str!("../spice/fender6g15-recovery.cir"), RATE).unwrap();
    for (name, v) in
        [("RTa", 100e3 * (1.0 - tone)), ("RTb", 100e3 * tone), ("RMa", 250e3 * (1.0 - mixer)), ("RMb", 250e3 * mixer)]
    {
        let id = c.resistor(name).unwrap();
        c.set_resistance(id, v.max(1.0));
    }
    c.settle(&[0.0, 0.0]).unwrap();
    let n = ((RATE * 0.2) as usize).max((RATE * 20.0 / f) as usize);
    let mut o = [0.0];
    let (mut s, mut q) = (0.0, 0.0);
    for i in 0..2 * n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        let mut x = [0.0, 0.0];
        x[which] = 0.001 * sin(ph);
        c.step(&x, &mut o);
        if i >= n {
            s += o[0] * sin(ph);
            q += o[0] * cos(ph);
        }
    }
    2.0 * (s * s + q * q).sqrt() / n as f64 / 0.001
}

#[test]
fn recovery_matches_the_circuit() {
    let mut worst = 0.0f64;
    for tone in [0.1, 0.5, 0.9] {
        for mixer in [0.1, 0.5, 0.9] {
            let s = F6g15Settings { tone, mixer, ..Default::default() };
            let (mut wet, mut dry) = (Network::new(11, 1, 7), Network::new(11, 1, 7));
            mixer_networks(&s, &mut wet, &mut dry);
            for f in [100.0, 1000.0, 5000.0] {
                let mag = |n: &Network| {
                    let (re, im) = n.response(f);
                    (re * re + im * im).sqrt()
                };
                let w = (20.0 * log10(circuit(tone, mixer, 0, f) / (V1A.0 * mag(&wet)))).abs();
                let d = (20.0 * log10(circuit(tone, mixer, 1, f) / (V1B.0 * mag(&dry)))).abs();
                worst = worst.max(w).max(d);
                assert!(w < 1.0 && d < 1.0, "TONE {tone} MIXER {mixer} {f} Hz: wet {w:.2} dB, dry {d:.2} dB off");
            }
        }
    }
    eprintln!("the recovery and the mixer: worst {worst:.2} dB off the circuit");
}

/// MIXER's wet end: the springs answer after their transit and carry most of the sound; its dry end, little of
/// them (the 6G15's mixer is not a crossfade: the wet path comes in through 250 pF, so some dry leaks at the wet end)
#[test]
fn the_springs() {
    let rate = 48000.0;
    let run = |mixer: f64| {
        let mut u = F6g15::new(rate);
        u.set(&F6g15Settings { mixer, ..Default::default() });
        (0..(0.5 * rate) as usize)
            .map(|i| {
                let mut x = if i < 48 { 0.02f32 } else { 0.0 };
                u.process(&mut x);
                f64::from(x)
            })
            .collect::<Vec<f64>>()
    };
    let energy =
        |y: &[f64], a: f64, b: f64| y[(a * rate) as usize..(b * rate) as usize].iter().map(|v| v * v).sum::<f64>();
    let (wet, dry) = (run(1.0), run(0.0));
    let t = TANK.transits[0];
    let (before, after) = (energy(&wet, 0.005, t - 0.003), energy(&wet, t, 0.3));
    eprintln!(
        "wet end: {before:.2e} before the transit, {after:.2e} after; dry end after it {:.2e}",
        energy(&dry, t, 0.3)
    );
    assert!(after > 10.0 * before, "{before} {after}");
    assert!(after > 10.0 * energy(&dry, t, 0.3));
}
