//! The RE-201 against what is known of it: the heads' delays at REPEAT RATE's ends (head 1 69 to 177 ms, heads 2 and
//! 3 twice and three times), the motor's ballistics (1.89 s and 1.07 s), the modes (which heads, the reverb), the
//! repeats decaying under INTENSITY and held by the tape past it, the dry path untouched by BASS and TREBLE.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::re201::{HEAD1, LENGTHEN, MODES, Re201, Re201Settings};

const RATE: f64 = 48000.0;

/// An impulse through @p s; the output after it
fn impulse(s: Re201Settings, seconds: f64) -> Vec<f64> {
    let mut u = Re201::new(RATE);
    u.set(&s);
    u.reset();
    (0..(seconds * RATE) as usize)
        .map(|i| {
            let mut x = if i == 0 { 0.5f32 } else { 0.0 };
            u.process(&mut x);
            f64::from(x)
        })
        .collect()
}

/// Where the output first rises over @p level after @p from (s)
fn first(y: &[f64], from: f64, level: f64) -> f64 {
    let start = (from * RATE) as usize;
    (start + y[start..].iter().position(|v| v.abs() > level).unwrap()) as f64 / RATE
}

#[test]
fn heads_at_the_ends() {
    for (rate, d1) in [(1.0, HEAD1.0), (0.0, HEAD1.1)] {
        for (mode, k) in [(0, 1.0), (1, 2.0), (2, 3.0)] {
            let s = Re201Settings { mode, repeat_rate: rate, intensity: 0.0, reverb: 0.0, ..Default::default() };
            let t = first(&impulse(s, 0.7), 0.01, 0.02);
            eprintln!("REPEAT RATE {rate}, head {}: {:.1} ms (want {:.1})", mode + 1, t * 1e3, k * d1 * 1e3);
            assert!((t - k * d1).abs() < 0.003, "{t}");
        }
    }
}

#[test]
fn motor_ballistics() {
    let mut u = Re201::new(RATE);
    u.set(&Re201Settings { repeat_rate: 1.0, ..Default::default() });
    u.reset();
    u.set(&Re201Settings { repeat_rate: 0.0, ..Default::default() });
    let mut t = 0.0;
    let goal = HEAD1.0 + 0.632 * (HEAD1.1 - HEAD1.0);
    while u.delay() < goal {
        let mut x = 0.0f32;
        u.process(&mut x);
        t += 1.0 / RATE;
    }
    eprintln!("63 % of the way to the slow speed in {t:.2} s");
    assert!((t - LENGTHEN).abs() < 0.05, "{t}");
}

#[test]
fn modes_and_reverb() {
    for (mode, (heads, reverb)) in MODES.iter().enumerate() {
        let s = Re201Settings { mode, repeat_rate: 1.0, intensity: 0.0, echo: 1.0, reverb: 1.0, ..Default::default() };
        let y = impulse(s, 0.25);
        // The reverb answers within the first head's delay; head 1 at 69 ms
        let early: f64 = y[(0.01 * RATE) as usize..(0.06 * RATE) as usize].iter().map(|v| v.abs()).sum();
        let at1: f64 = y[(0.066 * RATE) as usize..(0.075 * RATE) as usize].iter().map(|v| v.abs()).sum();
        eprintln!("mode {}: reverb {early:.4}, head 1 {at1:.4}", mode + 1);
        assert_eq!(early > 1e-3, *reverb, "mode {}", mode + 1);
        if !reverb {
            assert_eq!(at1 > 1e-3, heads[0], "mode {}", mode + 1);
        }
    }
}

#[test]
fn intensity() {
    let peaks = |intensity: f64| {
        let s = Re201Settings { mode: 0, repeat_rate: 1.0, intensity, echo: 1.0, reverb: 0.0, ..Default::default() };
        let y = impulse(s, 2.0);
        (1..6)
            .map(|k| {
                let c = (k as f64 * HEAD1.0 * RATE) as usize;
                y[c - 200..c + 600].iter().fold(0.0f64, |m, v| m.max(v.abs()))
            })
            .collect::<Vec<_>>()
    };
    let low = peaks(0.4);
    eprintln!("INTENSITY 4: {low:.3?}");
    assert!(low.windows(2).all(|w| w[1] < w[0]), "{low:?}");
    // Past the runaway the tape holds it: no repeat beyond the tape's ceiling
    let mut u = Re201::new(RATE);
    u.set(&Re201Settings { mode: 0, repeat_rate: 1.0, intensity: 1.0, echo: 1.0, reverb: 0.0, ..Default::default() });
    let (mut most, mut late) = (0.0f64, 0.0f64);
    for i in 0..(10.0 * RATE) as usize {
        let mut x = if i == 0 { 0.5f32 } else { 0.0 };
        u.process(&mut x);
        most = most.max(f64::from(x).abs());
        if i > (9.0 * RATE) as usize {
            late = late.max(f64::from(x).abs());
        }
    }
    eprintln!("INTENSITY 10: peak {most:.2}, still {late:.3} after 9 s");
    assert!(most.is_finite() && most < 3.0, "{most}");
    assert!(late > 0.03, "the loop does not run away: {late}");
}

#[test]
fn dry_is_untouched() {
    let s = Re201Settings { echo: 0.0, reverb: 0.0, bass: 1.0, treble: 0.0, ..Default::default() };
    let y = impulse(s, 0.01);
    assert!((y[0] - 0.5).abs() < 1e-6, "{}", y[0]);
}
