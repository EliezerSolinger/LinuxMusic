//! Dispersion: the contract, and the sound of its unit (a clean boutique all-pass chain: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::dispersion::DESCRIPTOR, "dispersion");
use lm_plugins_effects::dispersion::DESCRIPTOR;
use measure::*;

fn peak(x: &[f32], from: usize) -> f32 {
    x[from..].iter().fold(0.0, |a, v| a.max(v.abs()))
}

fn jump(x: &[f32], from: usize) -> f32 {
    x[from..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// The function still works: the chain passes every frequency at unity gain and turns the phase (the two sides
/// alike), and with no filters the signal is untouched
#[test]
fn it_is_still_a_dispersion() {
    for hz in [50.0, 1000.0, 12_000.0] {
        let g = gain_db(&DESCRIPTOR, &[("amount", 999.0), ("frequency", 2000.0), ("resonance", 2.0)], hz);
        assert!(g.abs() < 0.05, "{hz} Hz: {g} dB");
    }
    // an impulse-like start is spread in time: after 40 filters at 500 Hz the beginning of a tone is not at its
    // place; the output differs from the input although its level is the same
    let dry = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 4800);
    let wet = render(&DESCRIPTOR, 2, &[("amount", 40.0), ("frequency", 500.0), ("resonance", 2.0)], Signal::nominal(1000.0), 4800);
    let diff: Vec<f32> = dry[0].iter().zip(&wet[0]).map(|(a, b)| a - b).collect();
    assert!(rms(&diff, 0) > 0.05, "{}", rms(&diff, 0));
    // the feedback changes the sound: a loop of 0.9 around three filters is another signal
    let run = |fb: f64| render(&DESCRIPTOR, 2, &[("amount", 3.0), ("feedback", fb)], Signal::nominal(200.0), 24_000);
    let (plain, looped) = (run(0.0), run(0.9));
    let diff: Vec<f32> = plain[0].iter().zip(&looped[0]).map(|(a, b)| a - b).collect();
    assert!(rms(&diff, 12_000) > 0.03, "{}", rms(&diff, 12_000));
}

/// The box's character in numbers: clean at 0 VU, a floor of -94 dBFS, flat, and the buffers' third harmonic only
/// when pushed
#[test]
fn the_box_is_clean() {
    let out = render(&DESCRIPTOR, 2, &[("amount", 3.0)], Signal::nominal(997.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 997.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "{h2} {h3}");
    assert!((residue_dbfs(&out[0], 997.0, 48_000) + 94.0).abs() < 0.5);
    let hot = render(&DESCRIPTOR, 2, &[("amount", 3.0)], Signal::at(997.0, 20.0), 96_000);
    let (h2, h3) = harmonics(&hot[0], 997.0, 48_000);
    assert!(h3 > 5e-4 && h3 < 3e-3 && h3 > 10.0 * h2, "{h2} {h3}");
    for params in [&[][..], &[("amount", 999.0), ("feedback", 0.999)][..]] {
        let floor = noise_dbfs(&DESCRIPTOR, params);
        assert!((-95.0..-93.0).contains(&floor), "{floor} dBFS");
    }
    for hz in [20.0, 100.0, 10_000.0, 20_000.0] {
        assert!(gain_db(&DESCRIPTOR, &[("amount", 3.0)], hz).abs() < 0.05, "{hz} Hz");
    }
}

/// Defect: the legacy chain kept its memories in single precision; at 20 Hz and Q 8 the rounding of 999 sections left
/// -65 dBFS besides a tone at 0 VU. In double precision it is -87.6 (what is left is the chain's start-up transient)
#[test]
fn the_chain_is_precise_at_low_corners() {
    let p = [("amount", 999.0), ("frequency", 20.0), ("resonance", 8.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 288_000);
    let residue = residue_dbfs(&out[0], 1000.0, 240_000);
    assert!(residue < -80.0, "{residue} dBFS");
}

/// Defect: the legacy feedback had no limit but its gain: a 20 Hz tone at 0 VU through one filter and 0.999
/// feedback came out at a peak of 33 (+48 dBFS). The loop now has a limiter 20 dB over 0 VU
#[test]
fn the_loop_is_limited() {
    let p = [("amount", 1.0), ("frequency", 20_000.0), ("feedback", 0.999)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(20.0), 96_000);
    assert!(peak(&out[0], 48_000) < 1.7, "{}", peak(&out[0], 48_000));
    assert!(peak(&out[0], 48_000) > 0.5, "it still resonates");
}

/// Defect: the legacy loop carried DC round it with a gain of 1/(1-g): a 2 Hz tone of 0.05 through feedback 0.99
/// came out at 5 (100 times). The loop is coupled (1 Hz)
#[test]
fn the_loop_does_not_amplify_dc() {
    let out = render(&DESCRIPTOR, 2, &[("amount", 1.0), ("feedback", 0.99)], Signal { hz: 2.0, peak: 0.05 }, 96_000);
    assert!(peak(&out[0], 0) < 0.3, "{}", peak(&out[0], 0));
}

/// Defect: a step of the amount put the new filters in at zero state (a click; 20 to 300 filters jumped 0.0395 on a
/// 0.1 tone whose own slope is 0.004); the count now glides and the output is read between two taps (0.0084)
#[test]
fn the_amount_morphs() {
    let p = [("amount", 20.0), ("resonance", 2.0)];
    let out = render_with(&DESCRIPTOR, 2, &p, Signal { hz: 300.0, peak: 0.1 }, 96_000, &[change(&DESCRIPTOR, "amount", 300.0, 48_000)]);
    assert!(jump(&out[0], 47_000) < 0.012, "{}", jump(&out[0], 47_000));
}

/// Defect: the corner jumped (a 10 % step over 300 filters threw the tone to 0.128 on a 0.1 peak); it glides now
/// (0.101)
#[test]
fn the_corner_glides() {
    let p = [("amount", 300.0), ("frequency", 2000.0)];
    let out = render_with(&DESCRIPTOR, 2, &p, Signal { hz: 1000.0, peak: 0.1 }, 192_000, &[change(&DESCRIPTOR, "frequency", 2200.0, 96_000)]);
    assert!(peak(&out[0], 96_000) < 0.105, "{}", peak(&out[0], 96_000));
}

/// Defect: switching the DC block off left its integrator's value as a step (0.088 on a 2 Hz tone of 0.1, whose own
/// slope is 0.00003); it fades out in 10 ms (0.0003)
#[test]
fn the_dc_block_fades() {
    let p = [("amount", 5.0), ("dcOffsetRemoval", 1.0)];
    let out = render_with(&DESCRIPTOR, 2, &p, Signal { hz: 2.0, peak: 0.1 }, 96_000, &[change(&DESCRIPTOR, "dcOffsetRemoval", 0.0, 54_000)]);
    assert!(jump(&out[0], 50_000) < 0.002, "{}", jump(&out[0], 50_000));
}

/// Every control at its end, a signal 20 dB over 0 VU, on one and two channels
#[test]
fn the_extremes_are_sane() {
    let max = [("amount", 999.0), ("frequency", 20_000.0), ("resonance", 8.0), ("feedback", 1.0), ("dcOffsetRemoval", 1.0)];
    let low = [("amount", 999.0), ("frequency", 20.0), ("resonance", 0.01), ("feedback", -1.0)];
    let slow = [("amount", 999.0), ("frequency", 20.0), ("resonance", 8.0), ("feedback", 1.0)];
    for channels in [1, 2] {
        for p in [&max[..], &low[..], &slow[..]] {
            let out = render(&DESCRIPTOR, channels, p, Signal::at(220.0, 20.0), 96_000);
            assert!(sane(&out), "{channels} channels");
            assert!(peak(&out[0], 0) < 2.0, "{}", peak(&out[0], 0));
        }
    }
}
