//! The Pultec HLF-3C: OFF and OFF is the lines' 6 dB of loss and flat; each cut 3 dB down near its mark and 18 dB an
//! octave past it (third-order Butterworth "T" sections); what plays matches the network (half a dB down to -20 dB).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::pultec_hlf3c::{HIGH_CUT, Hlf3c, Hlf3cSettings, LOW_CUT};
use lm_dsp::math::{cos, log10, sin};

const RATE: f64 = 48000.0;

fn played(u: &mut Hlf3c, f: f64) -> f64 {
    u.reset();
    let n = ((0.2 * RATE) as usize).max((20.0 * RATE / f) as usize);
    let (mut s, mut c) = (0.0, 0.0);
    for i in 0..2 * n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        let mut x = [(0.1 * sin(ph)) as f32];
        u.process(&mut x);
        if i >= n {
            s += f64::from(x[0]) * sin(ph);
            c += f64::from(x[0]) * cos(ph);
        }
    }
    20.0 * log10(2.0 * (s * s + c * c).sqrt() / n as f64 / 0.1)
}

#[test]
fn off_is_the_loss() {
    let u = Hlf3c::new(RATE, None, 1);
    let off = Hlf3cSettings { low_cut: 0, high_cut: 10 };
    for f in [20.0, 1000.0, 20000.0] {
        let g = u.response_db(&off, f);
        assert!((g + 6.02).abs() < 0.05, "{f}: {g}");
    }
}

#[test]
fn cuts() {
    let u = Hlf3c::new(RATE, None, 1);
    for (i, f) in LOW_CUT.iter().enumerate().skip(1) {
        let s = Hlf3cSettings { low_cut: i, high_cut: 10 };
        let (at, below) = (u.response_db(&s, *f) + 6.02, u.response_db(&s, f / 2.0) + 6.02);
        eprintln!("LOW CUT {f}: {at:.1} dB there, {below:.1} an octave under");
        assert!(at < -1.5 && at > -5.0 && (below + 18.0).abs() < 4.0, "{f}: {at} {below}");
    }
    for (i, f) in HIGH_CUT.iter().enumerate().take(10) {
        let s = Hlf3cSettings { low_cut: 0, high_cut: i };
        let (at, over) = (u.response_db(&s, *f) + 6.02, u.response_db(&s, (2.0 * f).min(23000.0)) + 6.02);
        eprintln!("HIGH CUT {f}: {at:.1} dB there, {over:.1} an octave over");
        // (15 and 12 kcs have no whole octave under 23 kHz)
        let past = if 2.0 * f > 23000.0 { -8.0 } else { -12.0 };
        assert!(at < -1.5 && at > -5.0 && over < past, "{f}: {at} {over}");
    }
}

#[test]
fn plays_the_network() {
    let s = Hlf3cSettings { low_cut: 4, high_cut: 5 };
    let mut u = Hlf3c::new(RATE, None, 1);
    u.set(&s);
    for f in [60.0, 150.0, 1000.0, 5000.0, 12000.0] {
        let (p, n) = (played(&mut u, f), u.response_db(&s, f));
        eprintln!("{f}: played {p:.2}, network {n:.2}");
        // (each factor prewarped at its own frequency: within half a dB down to -20 dB, 1.5 deeper in the stopband)
        let allowed = if n > -20.0 { 0.5 } else { 1.5 };
        assert!((p - n).abs() < allowed, "{f}: {p} {n}");
    }
}
