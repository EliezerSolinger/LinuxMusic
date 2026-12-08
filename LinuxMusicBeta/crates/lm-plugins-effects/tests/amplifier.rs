//! Amplifier: the contract, and the sound of its unit (a military line amplifier of the sixties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::amplifier::DESCRIPTOR, "amplifier");

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_plugins_effects::amplifier::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, gain_db, harmonics, noise_dbfs, render, residue_dbfs, rms, sane, tone};

/// The gain at `hz` for a tone `level` dB under 0 VU, so that the curves are in their linear part
fn small_gain(params: &[(&str, f64)], hz: f32) -> (f32, f32) {
    let out = render(&DESCRIPTOR, 2, params, Signal::at(hz, -30.0), 96_000);
    let peak = NOMINAL * 10f32.powf(-30.0 / 20.0);
    (db(tone(&out[0], hz, 48_000) / peak), db(tone(&out[1], hz, 48_000) / peak))
}

/// What it is for: the output level is 0 to +6 dB, the pan turns the far side down, and each side has its gain
#[test]
fn it_still_amplifies() {
    let (l, r) = small_gain(&[], 1000.0);
    assert!(l.abs() < 0.5 && r.abs() < 0.5, "defaults: {l} {r}");
    let (l, r) = small_gain(&[("volume", 50.0)], 1000.0);
    assert!((l + 6.0).abs() < 0.5 && (r + 6.0).abs() < 0.5, "volume 50: {l} {r}");
    let (l, _) = small_gain(&[("volume", 200.0)], 1000.0);
    assert!((l - 6.0).abs() < 0.5, "volume 200: {l}");
    // the pan: the far side goes down, the near one stays
    let (l, r) = small_gain(&[("panning", 50.0)], 1000.0);
    assert!((l + 6.0).abs() < 0.5 && r.abs() < 0.5, "pan 50: {l} {r}");
    let out = render(&DESCRIPTOR, 2, &[("panning", 100.0)], Signal::nominal(1000.0), 96_000);
    assert!(out[0][48_000..].iter().all(|v| v.abs() < 1e-5), "hard right: the left is shut");
    assert!(tone(&out[1], 1000.0, 48_000) > 0.9 * NOMINAL);
    // the gain of each side
    let (l, r) = small_gain(&[("leftGain", 50.0), ("rightGain", 200.0)], 1000.0);
    assert!((l + 6.0).abs() < 0.5 && (r - 6.0).abs() < 0.5, "side gains: {l} {r}");
    let out = render(&DESCRIPTOR, 2, &[("volume", 0.0)], Signal::nominal(1000.0), 96_000);
    assert!(out[0][48_000..].iter().chain(&out[1][48_000..]).all(|v| v.abs() < 1e-5), "volume 0 is silence");
}

/// The tube is the color: second harmonic first (0.83 % at 0 VU, where the third is 0.26 %), and more of both when
/// pushed (2.5 % and 3.7 % at +12 dB, the third taking the lead as the stage nears its 16 dB over 0 VU)
#[test]
fn its_color_is_the_tube_and_the_iron() {
    let at = |db_in: f32, params: &[(&str, f64)]| {
        let out = render(&DESCRIPTOR, 2, params, Signal::at(1000.0, db_in), 96_000);
        harmonics(&out[0], 1000.0, 48_000)
    };
    let (h2, h3) = at(0.0, &[]);
    assert!((0.005..0.012).contains(&h2) && h2 > 2.5 * h3, "at 0 VU: {h2} {h3}");
    let (h2_quiet, _) = at(-20.0, &[]);
    assert!(h2 > 8.0 * h2_quiet, "it rises with the level: {h2_quiet} {h2}");
    let (h2_hot, h3_hot) = at(12.0, &[]);
    assert!(h2_hot > 2.0 * h2 && h3_hot > 8.0 * h3, "pushed: {h2_hot} {h3_hot}");
    // the side gain drives the tube; the output level does not (it comes after it)
    let (h2_gain, _) = at(0.0, &[("leftGain", 200.0), ("volume", 50.0)]);
    let (h2_vol, _) = at(0.0, &[("volume", 50.0)]);
    assert!(h2_gain > 1.7 * h2_vol, "side gain {h2_gain}, volume alone {h2_vol}");
    let (h2_loud, _) = at(0.0, &[("volume", 200.0)]);
    assert!((h2_loud / h2 - 1.0).abs() < 0.1, "volume leaves the color: {h2} {h2_loud}");
    // the iron: its flux loads the lows, so at 60 Hz the third harmonic is 6 times its 1 kHz value, and over 1 %
    let low = render(&DESCRIPTOR, 2, &[], Signal::nominal(60.0), 96_000);
    let (_, h3_low) = harmonics(&low[0], 60.0, 48_000);
    assert!(h3_low > 4.0 * h3 && h3_low > 0.01, "the lows: {h3_low} against {h3}");
}

/// A communication line: the middle is flat, the lows and the top roll off (-3 dB near 60 Hz and 12 kHz), and above
/// 16 kHz it is gone
#[test]
fn its_band_is_a_communication_line() {
    let g = |hz: f32| gain_db(&DESCRIPTOR, &[], hz);
    assert!(g(1000.0).abs() < 0.3 && g(4000.0).abs() < 0.5, "{} {}", g(1000.0), g(4000.0));
    assert!((-4.5..-3.0).contains(&g(60.0)) && g(30.0) < -8.0, "{} {}", g(60.0), g(30.0));
    assert!((-4.0..-2.5).contains(&g(12_000.0)), "{}", g(12_000.0));
    assert!(g(16_000.0) < -9.0 && g(20_000.0) < -25.0, "{} {}", g(16_000.0), g(20_000.0));
}

/// The box's own noise: hiss at -83 dBFS and 60 Hz hum at -85 dBFS, with or without signal; it comes before the
/// gain knobs, so a side shut with its gain is silent, and a side turned up is noisier by as much
#[test]
fn its_noise_is_a_tube_boxs() {
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-85.0..-81.0).contains(&floor), "{floor} dBFS");
    let silent = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 96_000);
    assert!(silent[0] != silent[1], "each side its own hiss");
    let hum = db(tone(&silent[0], 60.0, 48_000));
    let hiss = residue_dbfs(&silent[0], 60.0, 48_000);
    assert!(
        (-87.0..-83.0).contains(&hum) && (-86.0..-82.0).contains(&hiss) && hum > hiss - 2.0,
        "hum {hum}, hiss {hiss}"
    );
    assert!(tone(&silent[0], 60.0, 48_000) > 2.0 * tone(&silent[0], 120.0, 48_000));
    let up = noise_dbfs(&DESCRIPTOR, &[("leftGain", 200.0)]);
    assert!((up - floor - 6.0).abs() < 0.5, "gain 200: {up} against {floor}");
    let loud = noise_dbfs(&DESCRIPTOR, &[("volume", 200.0), ("leftGain", 200.0)]);
    assert!((loud - floor - 12.0).abs() < 0.5, "both at 200: {loud}");
    let shut = render(&DESCRIPTOR, 2, &[("leftGain", 0.0)], Signal::SILENCE, 96_000);
    assert!(shut[0].iter().all(|v| v.abs() < 1e-6) && rms(&shut[1], 48_000) > 1e-5);
}

fn tone_input(frame: u64, _ch: usize, rate: u32) -> f32 {
    NOMINAL * (frame as f64 * 1000.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The output of a stereo amplifier on a 1 kHz tone at 0 VU, with parameter events
fn render_events(events: &[Timed], frames: usize) -> Vec<Vec<f32>> {
    let d: &'static Descriptor = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object());
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, tone_input);
    bench.render(frames, 256, events, false)
}

/// The sharpest turn of the wave: the second difference, which a click or a gain moved in a few samples makes large
fn kink(x: &[f32]) -> f32 {
    x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0f32, f32::max)
}

/// The legacy plugin moved a knob over the piece in which it changed (at most 32 frames, 0.7 ms): turned down at the
/// crest of a tone, the wave is cut short and its kink is 1.8 times the tone's own. This one glides over 5 ms: the
/// kink is within 1.1 times the tone's own (0.0021)
#[test]
fn a_turned_knob_glides() {
    let own = NOMINAL * (std::f32::consts::TAU * 1000.0 / RATE as f32).powi(2);
    // at the crest of the tone (frame 12 of each 48)
    for (index, value) in [(0, 0.0), (2, 0.0), (1, 100.0)] {
        let events = [Timed::new(48_012, EventKind::Param { index, value })];
        let out = render_events(&events, 96_000);
        let worst = kink(&out[0][9600..]);
        assert!(worst < 1.1 * own, "parameter {index}: {worst}, the tone's own {own}");
    }
    // the legacy form, on the same crest: the gain falls to 0 over the 20 frames to the next grid point
    let mut legacy = Vec::new();
    for n in 0..200usize {
        let f = (n as f32 / 20.0).min(1.0);
        legacy.push(
            NOMINAL
                * (1.0 - f)
                * (n as f32 * std::f32::consts::TAU / 48.0 + 1.5708 - 12.0 * std::f32::consts::TAU / 48.0).sin(),
        );
    }
    assert!(kink(&legacy) > 1.6 * own, "the legacy ramp: {}", kink(&legacy));
    // and it reaches its end: a muted side is silent after the glide
    let out = render_events(&[Timed::new(48_000, EventKind::Param { index: 0, value: 0.0 })], 96_000);
    assert!(out[0][60_000..].iter().all(|v| v.abs() < 1e-6));
}

/// The extremes: every control at its top and a signal 20 dB over 0 VU, on one channel and on two; the iron holds
/// the output near its own clip (1.26: measured peak 1.51 with the band's overshoot on a clipped 5 kHz)
#[test]
fn it_holds_at_the_extremes() {
    let all = [("volume", 200.0), ("panning", -100.0), ("leftGain", 200.0), ("rightGain", 200.0)];
    for channels in [1, 2] {
        for hz in [30.0, 150.0, 5000.0] {
            let out = render(&DESCRIPTOR, channels, &all, Signal::at(hz, 20.0), 96_000);
            assert!(sane(&out), "{channels} channels, {hz} Hz");
            let peak = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak < 1.6, "{channels} channels, {hz} Hz: {peak}");
        }
        let least = [("volume", 0.0), ("leftGain", 0.0), ("rightGain", 0.0), ("panning", 100.0)];
        let out = render(&DESCRIPTOR, channels, &least, Signal::at(150.0, 20.0), 96_000);
        assert!(sane(&out) && out[0][48_000..].iter().all(|v| v.abs() < 1e-5), "{channels} channels, shut");
    }
}
