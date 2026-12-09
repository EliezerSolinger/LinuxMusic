//! Crossover EQ: the contract, and the sound of its unit (an active PA crossover of the eighties, clean on purpose:
//! docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::crossover_eq::DESCRIPTOR, "crossovereq");

use lm_plugins_effects::crossover_eq::DESCRIPTOR;
use measure::*;

/// Only band `n` (1 to 4) playing
fn only(n: usize) -> Vec<(&'static str, f64)> {
    let keys = ["band1Active", "band2Active", "band3Active", "band4Active"];
    keys.iter().enumerate().filter(|(i, _)| i + 1 != n).map(|(_, k)| (*k, 0.0)).collect()
}

/// The effect's gain at `hz` with a sine at 0 VU
fn g(params: &[(&str, f64)], hz: f32) -> f32 {
    gain_db(&DESCRIPTOR, params, hz)
}

/// The function still works: the bands are the four slices of the spectrum, 6 dB down at their crossover (a
/// Linkwitz-Riley filter) and 24 dB per octave beyond, each gain knob moves its own band, and the switch mutes it
#[test]
fn it_is_still_a_crossover() {
    // band 1: under 125 Hz
    let b1 = only(1);
    assert!(g(&b1, 40.0).abs() < 0.6, "{}", g(&b1, 40.0));
    let at = g(&b1, 125.0);
    assert!((-6.5..-5.5).contains(&at), "6 dB down at the crossover: {at}");
    let oct = g(&b1, 250.0);
    assert!((-26.0..-22.0).contains(&oct), "an octave up: {oct}");
    // band 2: 125 to 1250 Hz; band 3: 1250 to 5000; band 4: over 5000
    let b2 = only(2);
    assert!(g(&b2, 400.0).abs() < 0.5 && g(&b2, 30.0) < -30.0 && g(&b2, 8000.0) < -30.0);
    let b3 = only(3);
    assert!(g(&b3, 2500.0).abs() < 1.5 && g(&b3, 400.0) < -30.0 && g(&b3, 15_000.0) < -30.0);
    let b4 = only(4);
    assert!(g(&b4, 12_000.0).abs() < 0.5 && g(&b4, 1000.0) < -40.0);
    assert!((-6.5..-5.5).contains(&g(&b4, 5000.0)));
    // the gain knob: +12 dB on band 3 is +12 dB at its middle and nothing at the others
    let up = [("gain3", 12.0)];
    assert!((g(&up, 2500.0) - 12.0).abs() < 1.5 && g(&up, 400.0).abs() < 0.5);
    // the switch: band 2 off takes the middle out (the mute LED)
    assert!(g(&[("band2Active", 0.0)], 400.0) < -20.0);
    // a crossover point moves its edge: the first crossover at 1000 Hz puts 400 Hz in band 1
    let moved = [("band2Active", 0.0), ("band3Active", 0.0), ("band4Active", 0.0), ("crossover12", 1000.0)];
    assert!(g(&moved, 400.0) > -3.0, "{}", g(&moved, 400.0));
}

/// Defect: with the middle crossover first, the old tree summed the low half's all-pass at the first crossover with
/// the high half's at the third, which differ around the second: the sum dipped there (the legacy 7 dB or so
/// at 1250 Hz). The halves now carry each other's all-pass and the four bands add to a flat level
#[test]
fn the_bands_add_to_a_flat_level() {
    // (from 100 Hz: the 10 Hz coupling takes 0.5 dB at 30 Hz)
    for p in [vec![], vec![("crossover12", 300.0), ("crossover23", 900.0), ("crossover34", 2500.0)]] {
        let mut worst = 0.0f32;
        for hz in [100.0, 125.0, 200.0, 400.0, 800.0, 1250.0, 2000.0, 3500.0, 5000.0, 8000.0, 12_000.0] {
            worst = worst.max(g(&p, hz).abs());
        }
        assert!(worst < 0.25, "{p:?}: the largest deviation from flat: {worst} dB");
    }
}

/// The crossovers are held in order (the second goes up with the first), and the sum stays flat
#[test]
fn the_crossovers_are_kept_in_order() {
    let p = [("crossover12", 8000.0), ("crossover23", 100.0), ("crossover34", 200.0)];
    for hz in [50.0, 500.0, 3000.0, 8000.0, 14_000.0] {
        let v = g(&p, hz);
        assert!(v.abs() < 0.5, "{hz} Hz: {v} dB");
    }
}

/// A crossover above half the rate (20 kHz at 48 kHz is fine, but the unit never lets it near Nyquist)
#[test]
fn a_crossover_near_nyquist_is_held() {
    let p = [("crossover12", 10_000.0), ("crossover23", 20_000.0), ("crossover34", 20_000.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(15_000.0, 10.0), 96_000);
    assert!(sane(&out));
    assert!(g(&p, 5000.0).abs() < 0.5);
}

/// The unit's character in numbers: clean (no harmonic at 0 VU that the measure can find, the op-amp's third only
/// when it is pushed to its clip 22 dB up), its floor, its band and its levels
#[test]
fn the_unit_is_clean_and_quiet() {
    for hz in [100.0, 997.0, 6000.0] {
        let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(hz), 96_000);
        let (h2, h3) = harmonics(&out[0], hz, 48_000);
        assert!(h2 < 1e-4 && h3 < 1e-4, "{hz} Hz: {h2} {h3}");
        // the floor: the receiver's and the summing amp's hiss, 0.003 % of the tone
        let residue = residue_dbfs(&out[0], hz, 48_000);
        assert!((-94.5..-90.5).contains(&residue), "{hz} Hz: {residue} dBFS");
    }
    // the level at 0 VU: unity
    assert!(g(&[], 997.0).abs() < 0.1);
    // pushed to the clip (22 dB up): the third harmonic of an op-amp, a few percent
    let hot = render(&DESCRIPTOR, 2, &[], Signal::at(997.0, 22.0), 96_000);
    let (h2, h3) = harmonics(&hot[0], 997.0, 48_000);
    assert!(h3 > 0.01 && h3 < 0.06 && h3 > 10.0 * h2, "{h2} {h3}");
    // 10 dB under the clip it is still clean (0.02 %)
    let warm = render(&DESCRIPTOR, 2, &[], Signal::at(997.0, 12.0), 96_000);
    let (h2, h3) = harmonics(&warm[0], 997.0, 48_000);
    assert!(h2 < 2e-4 && h3 < 2e-4, "{h2} {h3}");
    // the silent box
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-93.5..-91.0).contains(&floor), "{floor} dBFS");
    // the band gains lift the input's hiss with them: a band at +30 dB alone is 30 dB over its own floor
    let lifted =
        noise_dbfs(&DESCRIPTOR, &[("band1Active", 0.0), ("band2Active", 0.0), ("band3Active", 0.0), ("gain4", 30.0)]);
    assert!((-80.0..-66.0).contains(&lifted), "{lifted} dBFS");
    // the band: a 10 Hz coupling, and flat to the top of the audio band
    assert!(g(&[], 20.0) > -1.5 && g(&[], 20.0) < 0.5, "{}", g(&[], 20.0));
    assert!(g(&[], 10.0) < -2.0);
    assert!(g(&[], 20_000.0).abs() < 0.3, "{}", g(&[], 20_000.0));
}

/// The two stages' delay is the latency the unit announces: measured on the stage itself with an impulse
#[test]
fn the_latency_is_what_the_stages_delay() {
    use lm_dsp::character::{Colour, Stage};
    let mut stage = Stage::new(Colour::OpAmp, 22.0, 48_000.0);
    let mut frames = vec![[0.0f32; 2]; 256];
    frames[100] = [0.01, 0.01];
    stage.process(&mut frames, 1.0);
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for (i, f) in frames.iter().enumerate() {
        num += i as f64 * f64::from(f[0]) * f64::from(f[0]);
        den += f64::from(f[0]) * f64::from(f[0]);
    }
    let delay = num / den - 100.0;
    assert!((7.5..8.5).contains(&delay), "one stage: {delay} frames, two: {}", 2.0 * delay);
    // the processor the host builds announces two of them
    let registry = lm_plugin::Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = lm_state::Value::empty_object();
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = lm_plugin::testing::test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = lm_render::ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = lm_plugin::BuildContext { spec, resources: &resources, channels: 2, offline: false };
    assert_eq!(registry.build(DESCRIPTOR.id, &state, &cx).unwrap().latency(), 16);
}

/// Defect: the band's switch cut it at once (a click as big as the band's own signal: 0.075 on a 3 kHz tone of 0.1
/// whose own steepest step is 0.038). It glides over 5 ms now, and so does a gain raised 12 dB
#[test]
fn switches_and_gains_do_not_click() {
    let jump = |events: &[lm_plugin::testing::Timed], hz: f32, peak: f32| {
        let out = render_with(&DESCRIPTOR, 2, &[], Signal { hz, peak }, 48_000, events);
        out[0][1000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
    };
    let cut = [change(&DESCRIPTOR, "band3Active", 0.0, 20_000), change(&DESCRIPTOR, "band3Active", 1.0, 30_000)];
    let steady = jump(&[], 3000.0, 0.1);
    let w = jump(&cut, 3000.0, 0.1);
    assert!(w < steady * 1.1, "the band cut and back: {w} (steady {steady})");
    let raised = jump(&[change(&DESCRIPTOR, "gain1", 12.0, 24_064)], 100.0, 0.1);
    let steady = jump(&[], 100.0, 0.1);
    assert!(raised < steady * 3.0 + 0.002, "gain1 +12 dB at 100 Hz: {raised} (steady {steady})");
    // the gain of a band that was off is back as soon as it is on: no stale memory, no burst
    let back = [change(&DESCRIPTOR, "band2Active", 0.0, 6_000), change(&DESCRIPTOR, "band2Active", 1.0, 30_000)];
    let out = render_with(&DESCRIPTOR, 2, &[], Signal::nominal(400.0), 48_000, &back);
    let level = tone(&out[0][40_000..], 400.0, 0);
    assert!((db(level / NOMINAL)).abs() < 0.2, "{}", db(level / NOMINAL));
}

/// Defect: a crossover moved at once, its coefficients changing under a signal at full level; the unit glides
/// it. A sweep of the middle crossover from 50 Hz to 20 kHz and back, with loud music-like content under it, never
/// goes over the signal's own size
#[test]
fn a_crossover_sweep_makes_no_burst() {
    let mut events = Vec::new();
    for i in 0..40u64 {
        let up = if i % 2 == 0 { 20_000.0 } else { 50.0 };
        events.push(change(&DESCRIPTOR, "crossover23", up, 2_000 + i * 1_100));
        events.push(change(&DESCRIPTOR, "crossover34", if i % 2 == 0 { 50.0 } else { 20_000.0 }, 2_500 + i * 1_100));
    }
    for hz in [60.0, 1000.0, 9000.0] {
        let out = render_with(&DESCRIPTOR, 2, &[("gain2", 6.0)], Signal::at(hz, 6.0), 48_000, &events);
        let peak = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(sane(&out) && peak < NOMINAL * 2.0 * 2.0 * 2.0, "{hz} Hz: {peak}");
    }
}

/// Defect: the gains had no ceiling: +30 dB on a +10 dB signal gave a peak of 12.8. The summing amp now clips at 22 dB over 0 VU (peak 1.58)
#[test]
fn the_summing_amp_has_a_ceiling() {
    let p = [("gain1", 30.0), ("gain2", 30.0), ("gain3", 30.0), ("gain4", 30.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 10.0), 48_000);
    let peak = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 1.9 && peak > 1.5, "{peak}");
}

/// All controls at their highest and lowest, a signal 20 dB over 0 VU, on one channel and on two
#[test]
fn the_extremes_are_sane() {
    let max = [
        ("crossover12", 10_000.0),
        ("crossover23", 20_000.0),
        ("crossover34", 20_000.0),
        ("gain1", 30.0),
        ("gain2", 30.0),
        ("gain3", 30.0),
        ("gain4", 30.0),
    ];
    let min = [
        ("crossover12", 50.0),
        ("crossover23", 50.0),
        ("crossover34", 50.0),
        ("gain1", -60.0),
        ("gain2", -60.0),
        ("gain3", -60.0),
        ("gain4", -60.0),
    ];
    for channels in [1, 2] {
        for p in [&max[..], &min[..]] {
            for hz in [50.0, 997.0, 15_000.0] {
                let out = render(&DESCRIPTOR, channels, p, Signal::at(hz, 20.0), 48_000);
                assert!(sane(&out), "{channels} channels, {hz} Hz");
            }
        }
    }
}

/// Silence in, only the floor out: no DC and no denormal tail after a loud signal stops
#[test]
fn it_is_quiet_after_the_signal_stops() {
    let out = render(&DESCRIPTOR, 2, &[], Signal::at(100.0, 15.0), 24_000);
    assert!(out[0].iter().all(|v| v.is_finite()));
    let quiet = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 96_000);
    let mean = quiet[0][48_000..].iter().sum::<f32>() / 48_000.0;
    assert!(mean.abs() < 1e-6, "{mean}");
}
