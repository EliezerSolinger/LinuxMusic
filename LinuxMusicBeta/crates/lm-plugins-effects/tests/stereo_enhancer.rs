//! Stereo Enhancer: the contract, and the sound of its unit (a clean op-amp utility box: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::stereo_enhancer::DESCRIPTOR, "stereoenhancer");
use lm_plugins_effects::stereo_enhancer::DESCRIPTOR;
use measure::*;

fn peak(x: &[f32], from: usize) -> f32 {
    x[from..].iter().fold(0.0, |a, v| a.max(v.abs()))
}

fn jump(x: &[f32], from: usize, to: usize) -> f32 {
    x[from..to].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// What the algorithm gives a tone of `hz` on both sides at `width`: the amplitude of each side, relative to the
/// input, from `L' = L + s R(delayed)` and `R' = R(delayed) - s L`
fn predicted(hz: f32, width: f32) -> (f32, f32) {
    let s = (width.to_radians() / 2.0).sin();
    let phase = std::f32::consts::TAU * hz * width / 48_000.0;
    let (c, n) = (phase.cos(), phase.sin());
    // R(delayed) = e^(-j phase); L' = 1 + s e^(-j phase); R' = e^(-j phase) - s
    (((1.0 + s * c).powi(2) + (s * n).powi(2)).sqrt(), ((c - s).powi(2) + n * n).sqrt())
}

/// The function still works: width 0 passes the signal as it came; a width mixes each side into the other with the
/// delayed right side, as the formula says (both sides carry the same tone here)
#[test]
fn it_is_still_a_stereo_enhancer() {
    for hz in [100.0, 1000.0, 8000.0] {
        assert!(gain_db(&DESCRIPTOR, &[], hz).abs() < 0.05, "{hz} Hz");
    }
    for (hz, width) in [(1000.0, 90.0), (500.0, 60.0), (2300.0, 180.0), (1000.0, 30.0)] {
        let out = render(&DESCRIPTOR, 2, &[("width", f64::from(width))], Signal::nominal(hz), 96_000);
        let (l, r) = predicted(hz, width);
        let (gl, gr) = (db(tone(&out[0], hz, 48_000) / NOMINAL), db(tone(&out[1], hz, 48_000) / NOMINAL));
        assert!((gl - db(l)).abs() < 0.1, "{hz} Hz, width {width}: left {gl} dB, formula {}", db(l));
        assert!((gr - db(r)).abs() < 0.1, "{hz} Hz, width {width}: right {gr} dB, formula {}", db(r));
    }
}

/// The box's character in numbers: clean at 0 VU, a floor of -93 dBFS, flat, and only the stage's third harmonic
/// when pushed
#[test]
fn the_box_is_clean() {
    for width in [0.0, 90.0] {
        let out = render(&DESCRIPTOR, 2, &[("width", width)], Signal::nominal(997.0), 96_000);
        let (h2, h3) = harmonics(&out[0], 997.0, 48_000);
        assert!(h2 < 1e-5 && h3 < 1e-5, "width {width}: {h2} {h3}");
    }
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-94.0..-92.0).contains(&floor), "{floor} dBFS");
    let floor = noise_dbfs(&DESCRIPTOR, &[("width", 180.0)]);
    assert!((-94.0..-92.0).contains(&floor), "{floor} dBFS");
    for hz in [20.0, 100.0, 10_000.0, 20_000.0] {
        let g = gain_db(&DESCRIPTOR, &[], hz);
        assert!(g.abs() < if hz < 30.0 { 0.35 } else { 0.05 }, "{hz} Hz: {g}");
    }
    // pushed 20 dB with the width at 0 the stage's knee gives odd harmonics only
    let hot = render(&DESCRIPTOR, 2, &[], Signal::at(997.0, 20.0), 96_000);
    let (h2, h3) = harmonics(&hot[0], 997.0, 48_000);
    assert!(h3 > 0.01 && h3 < 0.05 && h3 > 10.0 * h2, "{h2} {h3}");
}

/// Defect: the legacy read the delay at `(current - width) as i32`, which rounds toward zero: a width that was not a
/// whole number gave a delay of a frame more or less according to where the write position was in its ring, a
/// glitch at every wrap. A tone of 0.1 at width 90.5 left -50.0 dBFS besides itself; now the box's floor
#[test]
fn a_fractional_width_is_steady() {
    let out = render(&DESCRIPTOR, 2, &[("width", 90.5)], Signal { hz: 1000.0, peak: 0.1 }, 96_000);
    for ch in 0..2 {
        let residue = residue_dbfs(&out[ch], 1000.0, 48_000);
        assert!(residue < -88.0, "{ch}: {residue} dBFS");
    }
}

/// Defect: the width in frames at any rate, so the delay was half as long at 96 kHz; and the delay took whole
/// frames only. Now it is the time of the frames at 48 kHz, read between four taps: the right side's delay moves by
/// a quarter of a frame when the width does, and a 1 kHz tone keeps its level there
#[test]
fn the_delay_is_a_time_between_frames() {
    // a quarter of a frame of width: the phase of the right side turns by that much of the 1 kHz cycle
    let at = |width: f64| render(&DESCRIPTOR, 2, &[("width", width)], Signal::nominal(1000.0), 96_000);
    let phase = |x: &[f32]| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate().skip(48_000) {
            let p = 1000.0 * std::f64::consts::TAU * i as f64 / 48_000.0;
            s += f64::from(*v) * p.sin();
            c += f64::from(*v) * p.cos();
        }
        c.atan2(s)
    };
    // (width 0.02 deg of mix aside, the right side is the delayed tone minus a trace of the left: take 3 degrees)
    let (a, b) = (at(3.0), at(3.25));
    let turn = (phase(&b[1]) - phase(&a[1])).rem_euclid(std::f64::consts::TAU);
    let expect = (-0.25 * 1000.0 * std::f64::consts::TAU / 48_000.0).rem_euclid(std::f64::consts::TAU);
    assert!((turn - expect).abs() < 0.01, "turn {turn}, expected {expect}");
}

/// Defect: a step of the knob was a step of the sound (0 to 180 on a 0.1 tone at 1 kHz jumped 0.113 in one frame,
/// the tone's own slope being 0.013); the width glides now
#[test]
fn the_width_glides() {
    let sweep = [change(&DESCRIPTOR, "width", 180.0, 24_000)];
    let out = render_with(&DESCRIPTOR, 2, &[], Signal { hz: 1000.0, peak: 0.1 }, 48_000, &sweep);
    for ch in 0..2 {
        let j = jump(&out[ch], 23_000, 30_000);
        assert!(j < 0.03, "{ch}: {j}");
    }
    // and it arrives: a second later the width is 180 (left = left + delayed right, the right nearly nothing for
    // two equal sides at 1 kHz: 180 frames is 3.75 cycles)
    let (l, _) = predicted(1000.0, 180.0);
    let g = tone(&out[0], 1000.0, 36_000) / 0.1;
    assert!((g - l).abs() < 0.02, "{g} against {l}");
}

/// With silence in and the widest width the box stays silent (its floor aside)
#[test]
fn silence_stays_silent() {
    let out = render(&DESCRIPTOR, 2, &[("width", 180.0)], Signal::SILENCE, 4096);
    assert!(peak(&out[0], 0) < 1e-3 && peak(&out[1], 0) < 1e-3);
}

/// Every control at its end, a signal 20 dB over 0 VU, on one and two channels; the sum of the two sides stays
/// under 1.5: the stage's rail is 20 dB over 0 VU (1.26), and the oversampling filters overshoot a clipped tone by up
/// to 1.1 dB (1.43 at 5 kHz)
#[test]
fn the_extremes_are_sane() {
    for channels in [1, 2] {
        for width in [0.0, 1.0, 90.0, 179.5, 180.0] {
            for hz in [60.0, 220.0, 5000.0] {
                let out = render(&DESCRIPTOR, channels, &[("width", width)], Signal::at(hz, 20.0), 96_000);
                assert!(sane(&out), "{channels} channels, width {width}");
                assert!(peak(&out[0], 0) < 1.5, "{}", peak(&out[0], 0));
            }
        }
    }
}
