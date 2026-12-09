//! Granular Pitch Shifter: the contract, and the sound of its unit (a 16-bit harmonizer of the nineties:
//! docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::granular_pitch_shifter::DESCRIPTOR, "granularpitchshifter");
use lm_plugins_effects::granular_pitch_shifter::DESCRIPTOR;
use measure::*;

/// Grains of one voice with nothing random in them: no spray, equal-gain crossfade
const STEADY: [(&str, f64); 3] = [("pitch", 0.0), ("spray", 0.0), ("shape", 1.0)];

/// The frequency of `x` from its zero crossings (rising), over the frames from `from`
fn frequency(x: &[f32], from: usize) -> f32 {
    let crossings = x[from..].windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    crossings as f32 * RATE as f32 / (x.len() - from) as f32
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The function still works: a tone comes out at the pitch asked (up an octave, a fifth, down an octave), the sides
/// can be set apart, feedback adds to what plays, and with the steady settings the level is the input's
#[test]
fn it_is_still_a_pitch_shifter() {
    for (semitones, expect) in [(12.0, 2000.0), (7.0, 1498.3), (-12.0, 500.0), (0.0, 1000.0)] {
        let out = render(&DESCRIPTOR, 2, &[("pitch", semitones), ("spray", 0.0)], Signal::nominal(1000.0), 144_000);
        let hz = frequency(&out[0], 48_000);
        assert!((hz - expect).abs() < expect * 0.02, "{semitones} st: {hz} Hz, wanted {expect}");
    }
    let gain = gain_db(&DESCRIPTOR, &STEADY, 1000.0);
    assert!(gain.abs() < 0.3, "steady, pitch 0: {gain} dB");
    // the right side that much higher than the left
    let spread = render(&DESCRIPTOR, 2, &[("pitch", 0.0), ("spray", 0.0), ("pitchStereoSpread", 12.0)], Signal::nominal(1000.0), 144_000);
    let (l, r) = (frequency(&spread[0], 48_000), frequency(&spread[1], 48_000));
    assert!(r > 1.6 * l && l < 800.0, "spread: {l} {r}");
    // feedback adds the sound's own repeats to it (+0.9 dB at 0.6)
    let level = |feedback: f64| {
        let out = render(&DESCRIPTOR, 2, &[("pitch", 0.0), ("feedback", feedback)], Signal::nominal(1000.0), 144_000);
        rms(&out[0], 48_000)
    };
    assert!(level(0.6) > 1.05 * level(0.0), "{} {}", level(0.6), level(0.0));
}

/// The box's character in numbers: clean op-amp stages that give their third harmonic only when pushed, a floor of
/// -92 dBFS, a band that ends near 19 kHz
#[test]
fn the_harmonizer_is_heard() {
    let out = render(&DESCRIPTOR, 2, &STEADY, Signal::nominal(997.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 997.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "clean at 0 VU: {h2} {h3}");
    // pushed 18 and 20 dB over 0 VU: the third harmonic 2.6 % and 9.3 %, the second nowhere
    let hot = |d: f32| {
        let out = render(&DESCRIPTOR, 2, &STEADY, Signal::at(997.0, d), 96_000);
        harmonics(&out[0], 997.0, 48_000)
    };
    let (h2, h3) = hot(18.0);
    assert!((0.02..0.032).contains(&h3) && h3 > 1000.0 * h2, "+18 dB: {h2} {h3}");
    let (_, h3) = hot(20.0);
    assert!((0.08..0.105).contains(&h3), "+20 dB: {h3}");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-93.5..-90.0).contains(&floor), "the floor: {floor} dBFS");
    // flat to 18 kHz, 15 dB down at 20, nothing at 22
    let gain = |hz: f32| gain_db(&DESCRIPTOR, &STEADY, hz);
    assert!(gain(100.0).abs() < 0.3 && gain(10_000.0).abs() < 0.5 && gain(18_000.0).abs() < 0.8, "{} {} {}", gain(100.0), gain(10_000.0), gain(18_000.0));
    assert!((-18.0..-12.0).contains(&gain(20_000.0)) && gain(22_000.0) < -60.0, "{} {}", gain(20_000.0), gain(22_000.0));
}

/// The repeats go through the converters at each turn: the feedback's loop is duller at the top than at the middle
#[test]
fn the_repeats_get_duller() {
    let boost = |hz: f32| {
        let on = render(&DESCRIPTOR, 2, &[("pitch", 0.0), ("feedback", 0.9)], Signal::nominal(hz), 144_000);
        let off = render(&DESCRIPTOR, 2, &[("pitch", 0.0), ("feedback", 0.0)], Signal::nominal(hz), 144_000);
        db(rms(&on[0], 48_000) / rms(&off[0], 48_000))
    };
    let (mid, top) = (boost(1000.0), boost(19_000.0));
    assert!(mid > top + 6.0, "feedback adds {mid} dB at 1 kHz but {top} dB at 19 kHz");
}

/// Fixed: the prefilter was two poles, and what the pitch pushed past Nyquist folded back (a 15 kHz tone up an
/// octave stood -7.4 dB under a 5 kHz one, a 16 kHz tone up a fifth -4.2 dB); now six poles
#[test]
fn what_the_pitch_pushes_past_nyquist_does_not_fold() {
    let level = |hz: f32, semitones: f64| {
        let out = render(&DESCRIPTOR, 2, &[("pitch", semitones), ("spray", 0.0)], Signal::nominal(hz), 96_000);
        rms(&out[0], 48_000)
    };
    let octave = db(level(15_000.0, 12.0) / level(5_000.0, 12.0));
    assert!(octave < -30.0, "15 kHz up an octave: {octave} dB");
    let fifth = db(level(16_000.0, 7.0) / level(5_000.0, 7.0));
    assert!(fifth < -20.0, "16 kHz up a fifth: {fifth} dB");
    // the switch still takes the filter away
    let off = render(&DESCRIPTOR, 2, &[("pitch", 12.0), ("spray", 0.0), ("prefilter", 0.0)], Signal::nominal(15_000.0), 96_000);
    let unfiltered = db(rms(&off[0], 48_000) / level(5_000.0, 12.0));
    assert!(unfiltered > -12.0, "prefilter off: {unfiltered} dB");
}

/// Fixed: the regeneration had no ceiling (the legacy one stood 24 dB over full scale): a feedback of 1 on a loud
/// input grew to a peak of 228, and of 811 with 16 grains at once; now it holds under the box's ceiling
#[test]
fn full_feedback_holds() {
    for density in [1.0, 16.0] {
        let out = render(
            &DESCRIPTOR,
            2,
            &[("feedback", 1.0), ("density", density), ("grainSize", 20.0), ("pitch", 0.0)],
            Signal::at(200.0, 20.0),
            480_000,
        );
        assert!(sane(&out) && peak(&out[0]) < 1.3 && peak(&out[1]) < 1.3, "density {density}: {}", peak(&out[0]));
        let late = rms(&out[0][240_000..], 0);
        let end = rms(&out[0][400_000..], 0);
        assert!((end / late - 1.0).abs() < 0.5, "it holds: {late} then {end}");
    }
}

/// Fixed: a grain with the shortest fade began with a step (the knob's 0.001 of a grain is a few samples): a click
/// at every grain (the second difference's crest 14.7 times its RMS; a clean sine's is 1.4); now the fade is held to
/// half a millisecond
#[test]
fn a_grain_edge_does_not_click() {
    let crest = |fade: f64| {
        let out = render(&DESCRIPTOR, 2, &[("pitch", 0.0), ("fadeLength", fade), ("grainSize", 10.0), ("spray", 0.0)], Signal::nominal(1000.0), 96_000);
        let d2: Vec<f32> = out[0][48_000..].windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
        peak(&d2) / rms(&d2, 0)
    };
    let (long, short) = (crest(1.0), crest(0.001));
    assert!(long < 2.0 && short < 4.0, "{long} {short}");
}

/// A pitch turned while it plays glides: no step in the sound
#[test]
fn a_pitch_change_does_not_click() {
    let out = render_with(
        &DESCRIPTOR,
        2,
        &[("pitch", 0.0), ("spray", 0.0)],
        Signal::nominal(1000.0),
        96_000,
        &[change(&DESCRIPTOR, "pitch", 7.0, 48_000)],
    );
    let step = out[0][40_000..60_000].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    // a 1.5 kHz sine of the output's level moves at most 2 pi f A / rate per sample
    let slope = std::f32::consts::TAU * 1500.0 * peak(&out[0][40_000..60_000]) / RATE as f32;
    assert!(step < 1.3 * slope, "step {step}, a sine's {slope}");
}

/// The extremes: every knob at its widest, in every ring, on one and two channels, 20 dB over 0 VU
#[test]
fn the_extremes_hold() {
    let widest: Vec<(&str, f64)> = vec![
        ("pitch", 24.0),
        ("grainSize", 1000.0),
        ("spray", 0.5),
        ("jitter", 1.0),
        ("twitch", 1.0),
        ("pitchStereoSpread", 24.0),
        ("sprayStereo", 1.0),
        ("fadeLength", 0.001),
        ("feedback", 1.0),
        ("minimumAllowedLatency", 0.0),
        ("density", 16.0),
        ("glide", 0.0),
    ];
    for channels in [1u16, 2, 3] {
        let out = render(&DESCRIPTOR, channels, &widest, Signal::at(440.0, 20.0), 96_000);
        assert!(sane(&out) && peak(&out[0]) < 2.0, "{channels} channels: {}", peak(&out[0]));
        let low: Vec<(&str, f64)> = vec![("pitch", -48.0), ("grainSize", 2.0), ("spray", 0.5), ("jitter", 1.0), ("feedback", 1.0), ("density", 16.0)];
        let out = render(&DESCRIPTOR, channels, &low, Signal::at(440.0, 20.0), 96_000);
        assert!(sane(&out), "{channels} channels, down 48 st");
    }
    let wide = [("pitch", 48.0), ("grainSize", 2.0), ("spray", 40.0), ("jitter", 2.0), ("feedback", 1.0), ("density", 16.0)];
    let out = render(&DESCRIPTOR, 2, &wide, Signal::at(440.0, 20.0), 96_000);
    assert!(sane(&out), "the widest ring");
}
