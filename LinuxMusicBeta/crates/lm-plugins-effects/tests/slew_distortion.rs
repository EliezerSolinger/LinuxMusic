//! Slew Distortion: the contract, and the sound of its unit (a boutique two-band distortion box: clean until it is
//! pushed, with stages that saturate for real and no aliasing: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::slew_distortion::DESCRIPTOR, "slewdistortion");

use lm_dsp::slew_distortion::{SlewDistortion, SlewDistortionSettings};
use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::slew_distortion::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::*;
use std::cell::Cell;

thread_local! { static SRC: Cell<(f32, f32, u64)> = const { Cell::new((0.0, 0.0, u64::MAX)) }; }

/// A sine of the thread's `hz` and `peak`, with a NaN at the frame the thread names
fn input(frame: u64, _c: usize, rate: u32) -> f32 {
    let (hz, peak, poison) = SRC.with(Cell::get);
    if frame == poison {
        return f32::NAN;
    }
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The unit's output for a sine of `hz` and `peak` (a NaN at frame `poison`), with parameters, fields (the shapes)
/// and parameter events; and the latency it reports
#[allow(clippy::too_many_arguments)]
fn render_full(
    ch: u16,
    params: &[(&str, f64)],
    fields: &[(&str, &str)],
    hz: f32,
    peak: f32,
    poison: u64,
    events: &[Timed],
    frames: usize,
) -> (Vec<Vec<f32>>, u32) {
    SRC.with(|t| t.set((hz, peak, poison)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in fields {
        state = state.with(key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: ch, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let latency = processor.latency();
    let mut bench = Bench::effect(processor, spec, usize::from(ch), 0, input);
    (bench.render(frames, 256, events, false), latency)
}

fn run(params: &[(&str, f64)], fields: &[(&str, &str)], hz: f32, peak: f32, events: &[Timed]) -> Vec<f32> {
    render_full(2, params, fields, hz, peak, u64::MAX, events, 96_000).0.remove(0)
}

fn peak_of(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, b| a.max(b.abs()))
}

/// The legacy core on the same sine (what the unit replaced), for the defects: `settings` from frame 0, then
/// `later` from the first 64-frame block at or after `at`
fn legacy(
    hz: f32,
    peak: f32,
    settings: SlewDistortionSettings,
    frames: usize,
    later: Option<(usize, SlewDistortionSettings)>,
) -> Vec<f32> {
    let mut d = SlewDistortion::new(48_000.0);
    let mut current = settings;
    let mut x: Vec<[f32; 2]> = (0..frames)
        .map(|i| {
            let v = peak * (i as f64 * f64::from(hz) * std::f64::consts::TAU / 48_000.0).sin() as f32;
            [v, v]
        })
        .collect();
    for (b, chunk) in x.chunks_mut(64).enumerate() {
        if let Some((_, n)) = later.filter(|(at, _)| b * 64 >= *at) {
            current = n;
        }
        d.process(chunk, &current);
    }
    x.iter().map(|f| f[0]).collect()
}

const SHAPES: [&str; 10] = [
    "hard-clip",
    "tanh",
    "fast-soft-clip-1",
    "fast-soft-clip-2",
    "sinusoidal",
    "foldback",
    "full-rectify",
    "half-rectify",
    "smooth-rectify",
    "bitcrush",
];

/// The function still works: a clean pass at the defaults, drive that clips, the output volume, the mix, the slew
/// limit that takes the top off a fast wave, the two bands that add up flat, each shape, the latency it reports
#[test]
fn it_is_still_a_slew_distortion() {
    for hz in [100.0, 1000.0, 10_000.0] {
        assert!(gain_db(&DESCRIPTOR, &[], hz).abs() < 0.3, "{hz} Hz");
    }
    // +24 dB of drive on a tone at 0 VU: a hard-clipped wave of peak 1 (a square's fundamental is 4/pi of it)
    let hot = run(&[("drive1", 24.0)], &[], 1000.0, NOMINAL, &[]);
    let fundamental = tone(&hot, 1000.0, 48_000);
    assert!(
        (1.1..1.3).contains(&fundamental) && (0.95..1.1).contains(&peak_of(&hot)),
        "{fundamental} {}",
        peak_of(&hot)
    );
    let louder = gain_db(&DESCRIPTOR, &[("outVol1", 6.0)], 1000.0);
    assert!((louder - 6.0).abs() < 0.1, "{louder}");
    let dry = gain_db(&DESCRIPTOR, &[("drive1", 24.0), ("mix1", 0.0)], 1000.0);
    assert!(dry.abs() < 0.1, "mix 0 is the dry signal: {dry}");
    // the slew limit (-40 dB: 0.01 of full scale a sample) takes the top of a fast wave off and leaves the bass
    let slow = [("slewUp1", -40.0), ("slewDown1", -40.0)];
    let (g100, g1k, g5k) =
        (gain_db(&DESCRIPTOR, &slow, 100.0), gain_db(&DESCRIPTOR, &slow, 1000.0), gain_db(&DESCRIPTOR, &slow, 5000.0));
    assert!(g100 > -0.1 && (-3.5..-1.5).contains(&g1k) && g5k < -14.0, "{g100} {g1k} {g5k}");
    // the two bands, split at 200 Hz: alone the low band's volume takes the bass down, and they add up flat
    for hz in [50.0, 150.0, 200.0, 300.0, 1000.0] {
        assert!(gain_db(&DESCRIPTOR, &[("multiband", 1.0)], hz).abs() < 0.2, "{hz} Hz");
    }
    let (low, high) = (
        gain_db(&DESCRIPTOR, &[("multiband", 1.0), ("outVol2", -24.0)], 50.0),
        gain_db(&DESCRIPTOR, &[("multiband", 1.0), ("outVol2", -24.0)], 5000.0),
    );
    assert!(low < -20.0 && high.abs() < 0.2, "{low} {high}");
    // every shape gives a sound that is finite and no larger than the box's output rails, with and without bands
    for shape in SHAPES {
        for multiband in [0.0, 1.0] {
            let p = [("drive1", 12.0), ("drive2", 12.0), ("multiband", multiband)];
            let out = run(&p, &[("type1", shape), ("type2", shape)], 1000.0, NOMINAL, &[]);
            assert!(sane(&[out.clone()]) && peak_of(&out) < 2.7, "{shape}: {}", peak_of(&out));
        }
    }
    // the oversampling's filters delay the sound by 5 samples, and the unit says so
    let latency = |p: &[(&str, f64)]| render_full(2, p, &[], 0.0, 0.0, u64::MAX, &[], 256).1;
    assert_eq!(latency(&[]), 5);
    assert_eq!(latency(&[("oversample", 5.0)]), 5);
}

/// The unit's character in numbers: nothing to hear at 0 VU (the box is clean on purpose), an op-amp's third harmonic
/// when the shaper is driven into its clip, a hiss at -94.6 dBFS that the drive brings up, a band that is flat
#[test]
fn the_box_is_clean_until_it_is_pushed() {
    let out = run(&[], &[], 997.0, NOMINAL, &[]);
    let (h2, h3) = harmonics(&out, 997.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "0 VU: {h2} {h3}");
    let residue = residue_dbfs(&out, 997.0, 48_000);
    assert!((-96.0..-93.0).contains(&residue), "{residue} dBFS");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-96.0..-93.0).contains(&floor), "{floor} dBFS");
    // the input's hiss is ahead of the drive: +24 dB of drive brings it up
    let hot_floor = noise_dbfs(&DESCRIPTOR, &[("drive1", 24.0)]);
    assert!((-78.0..-74.0).contains(&hot_floor), "{hot_floor} dBFS");
    // pushed: at +18 dB of drive the wave just reaches the shaper's clip, at +21 the third harmonic is 13 %, and a
    // hard clip is odd only (the second stays at the noise)
    let edge = run(&[("drive1", 18.0)], &[], 1000.0, NOMINAL, &[]);
    assert!(harmonics(&edge, 1000.0, 48_000).1 < 1e-3);
    let pushed = run(&[("drive1", 21.0)], &[], 1000.0, NOMINAL, &[]);
    let (h2, h3) = harmonics(&pushed, 1000.0, 48_000);
    assert!(h3 > 0.10 && h3 < 0.16 && h2 < 1e-4, "{h2} {h3}");
    // the soft shapes come in gently: tanh 1.8 % at +12 dB and 17 % at +24, the cubic 1 % at +12
    for (shape, drive, low, high) in
        [("tanh", 12.0, 0.012, 0.024), ("tanh", 24.0, 0.13, 0.21), ("fast-soft-clip-2", 12.0, 0.006, 0.014)]
    {
        let out = run(&[("drive1", drive)], &[("type1", shape)], 1000.0, NOMINAL, &[]);
        let h3 = harmonics(&out, 1000.0, 48_000).1;
        assert!((low..high).contains(&h3), "{shape} at {drive}: {h3}");
    }
    // a hot input (+26 dB) into the defaults: the shaper's clip, the buffers clean
    let hot = run(&[], &[], 1000.0, Signal::at(1000.0, 26.0).peak, &[]);
    assert!(peak_of(&hot) < 1.1, "{}", peak_of(&hot));
    // the band: 20 Hz to 20 kHz flat to half a decibel (the DC follower's corner is at 7 Hz), then the oversampling
    // filters' edge
    assert!((-0.8..-0.3).contains(&gain_db(&DESCRIPTOR, &[], 20.0)), "{}", gain_db(&DESCRIPTOR, &[], 20.0));
    for hz in [1000.0, 10_000.0, 20_000.0] {
        assert!(gain_db(&DESCRIPTOR, &[], hz).abs() < 0.1, "{hz} Hz");
    }
}

/// Defect: the legacy one clipped at the engine's own rate, and the harmonics of a hard clip over half of it folded
/// back as grit: 7 kHz clipped at +24 dB of drive has its fifth harmonic (35 kHz) folded to 13 kHz, 26.8 dB under the
/// tone in the legacy core and 69.9 dB here (four times the rate, the half-band filters between)
#[test]
fn a_hard_clip_does_not_fold() {
    let alias = |x: &[f32]| db(tone(x, 13_000.0, 48_000) / tone(x, 7000.0, 48_000));
    let new = alias(&run(&[("drive1", 24.0)], &[], 7000.0, NOMINAL, &[]));
    assert!(new < -65.0, "{new} dB");
    let mut s = SlewDistortionSettings::default();
    s.bands[0].drive = 24.0;
    let old = alias(&legacy(7000.0, NOMINAL, s, 96_000, None));
    assert!(old > -30.0, "the legacy core folds: {old} dB");
    // and the 32 times setting does not make it worse
    let most = alias(&run(&[("drive1", 24.0), ("oversample", 5.0)], &[], 7000.0, NOMINAL, &[]));
    assert!(most < -65.0, "{most} dB");
}

/// Defect: the legacy knobs that scale the signal jumped to their value at the block where they changed: +12 dB of
/// drive at the peak of a 200 Hz wave stepped it by 0.296 (a click); here they glide over 5 ms and the largest step
/// is the new wave's own (0.0107)
#[test]
fn a_knob_moved_during_the_sound_does_not_click() {
    let steps = |x: &[f32]| x[48_000..52_000].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let out = run(&[], &[], 200.0, 0.1, &[change(&DESCRIPTOR, "drive1", 12.0, 48_060)]);
    assert!(steps(&out) < 0.0125, "{}", steps(&out));
    let out = run(&[], &[], 200.0, 0.1, &[change(&DESCRIPTOR, "outVol1", 12.0, 48_060)]);
    assert!(steps(&out) < 0.0125, "{}", steps(&out));
    let out = run(&[("drive1", 12.0)], &[], 200.0, 0.1, &[change(&DESCRIPTOR, "mix1", 0.0, 48_060)]);
    assert!(steps(&out) < 0.0125, "{}", steps(&out));
    // the same drive jump through the legacy core
    let mut b = SlewDistortionSettings::default();
    let before = b;
    b.bands[0].drive = 12.0;
    let old = legacy(200.0, 0.1, before, 96_000, Some((48_060, b)));
    assert!(steps(&old) > 0.2, "{}", steps(&old));
}

/// Defect: a number that is not one (a NaN from the host) stayed in the legacy slew memory for good and silenced the
/// unit; here it is let go of at the door
#[test]
fn a_nan_from_the_host_does_not_stay() {
    let (out, _) = render_full(2, &[], &[], 1000.0, NOMINAL, 5000, &[], 20_000);
    assert!(out[0].iter().chain(&out[1]).all(|v| v.is_finite()));
    let level = tone(&out[0], 1000.0, 10_000);
    assert!((level - NOMINAL).abs() < 0.002, "{level}");
    let mut d = SlewDistortion::new(48_000.0);
    let mut x = vec![[0.1f32; 2]; 100];
    x[10] = [f32::NAN; 2];
    d.process(&mut x, &SlewDistortionSettings::default());
    let mut y = vec![[0.1f32; 2]; 100];
    d.process(&mut y, &SlewDistortionSettings::default());
    assert!(y[99][0].is_nan(), "the legacy core stays NaN");
}

/// Defect: the legacy output had no limit (+24 dB of volume on a clipped wave, with the dynamics asking for more:
/// a peak of 17.7); the output stage clips at 24 dB over 0 VU (peak 2.0; 2.55 with the filters' overshoot)
#[test]
fn the_output_stage_holds_the_rails() {
    let p = [("drive1", 24.0), ("outVol1", 24.0), ("dynamics1", 1.0)];
    let out = run(&p, &[], 1000.0, Signal::at(1000.0, 20.0).peak, &[]);
    assert!(peak_of(&out) < 2.7, "{}", peak_of(&out));
    let mut s = SlewDistortionSettings::default();
    s.bands[0].drive = 24.0;
    s.bands[0].out_volume = 24.0;
    s.bands[0].dynamics = 1.0;
    let old = legacy(1000.0, Signal::at(1000.0, 20.0).peak, s, 96_000, None);
    assert!(peak_of(&old) > 10.0, "{}", peak_of(&old));
}

/// Defect: the legacy crossover ran only while the bands were on, so turning them on met its memories empty or stale
/// (a transient of 0.016 on a 1 kHz tone at 0 VU); here it runs on, and the switch lands on the sound that the
/// bands would have given all along (the difference is 0.00013)
#[test]
fn the_bands_switch_on_without_a_transient() {
    let d = &DESCRIPTOR;
    let always = run(&[("multiband", 1.0)], &[], 1000.0, NOMINAL, &[]);
    let switched = run(&[], &[], 1000.0, NOMINAL, &[change(d, "multiband", 1.0, 48_000)]);
    let worst = (48_050..50_000).map(|i| (always[i] - switched[i]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 0.0005, "{worst}");
    let mut on = SlewDistortionSettings::default();
    on.multiband = true;
    let old_always = legacy(1000.0, NOMINAL, on, 96_000, None);
    let old_switched = legacy(1000.0, NOMINAL, SlewDistortionSettings::default(), 96_000, Some((48_000, on)));
    let old = (48_050..50_000).map(|i| (old_always[i] - old_switched[i]).abs()).fold(0.0f32, f32::max);
    assert!(old > 0.005, "{old}");
}

/// The extremes: every control at its largest, then at its smallest, a signal 20 dB over 0 VU, every shape, on one
/// channel and on two, at four times and at 32 times the rate
#[test]
fn the_extremes_hold() {
    let mut most: Vec<(&str, f64)> = Vec::new();
    let mut least: Vec<(&str, f64)> = Vec::new();
    for band in ["1", "2"] {
        let key = |k: &str| -> &'static str { lm_base::intern(&format!("{k}{band}")) };
        for (k, low, high) in [
            ("drive", -24.0, 24.0),
            ("slewUp", -96.0, 6.0),
            ("slewDown", -96.0, 6.0),
            ("bias", -2.0, 2.0),
            ("warp", 0.0, 0.99),
            ("crush", 0.0, 24.0),
            ("outVol", -24.0, 24.0),
            ("attack", 0.01, 200.0),
            ("release", 0.01, 800.0),
            ("dynamics", 0.0, 1.0),
            ("dynamicSlew", -8.0, 8.0),
            ("mix", 0.0, 1.0),
            ("slewLink", 0.0, 1.0),
        ] {
            most.push((key(k), high));
            least.push((key(k), low));
        }
    }
    for set in [&mut most, &mut least] {
        set.extend([("multiband", 1.0), ("dcRemove", 0.0), ("split", 100.0), ("oversample", 5.0)]);
    }
    for shape in SHAPES {
        for (name, params) in [("most", &most), ("least", &least)] {
            for ch in [1u16, 2] {
                let (out, _) = render_full(
                    ch,
                    params,
                    &[("type1", shape), ("type2", shape)],
                    997.0,
                    Signal::at(997.0, 20.0).peak,
                    u64::MAX,
                    &[],
                    24_000,
                );
                assert!(sane(&out), "{shape} {name} on {ch} channels");
            }
        }
    }
    // the same with the bands off, at four times the rate, a 60 Hz wave 18 dB over full scale into the rails: a
    // clipped square of peak 2.0 that the half-band filters overshoot to 2.84 (3.14 for the sinusoidal shape, whose
    // rapid swings between the rails the filters overshoot most)
    for shape in SHAPES {
        let (out, _) = render_full(
            2,
            &[("drive1", 24.0), ("outVol1", 24.0), ("bias1", 2.0)],
            &[("type1", shape)],
            60.0,
            4.0,
            u64::MAX,
            &[],
            24_000,
        );
        assert!(sane(&out) && peak_of(&out[0]) < 3.5, "{shape}: {}", peak_of(&out[0]));
    }
}
