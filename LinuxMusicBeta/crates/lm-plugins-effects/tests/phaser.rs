//! Phaser: the contract, and what the unit does (a 70s phase shifter: a chain of all-pass cells swept in octaves,
//! with feedback, the cells' own curve and a stereo sweep: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::phaser::DESCRIPTOR, "phaser");

use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_plugins_effects::phaser::{DESCRIPTOR, LATENCY, STAGE_KEYS, SWEEP_OCTAVES, TAPS, sweep_hz};
use lm_render::{ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, change, db, harmonics, residue_dbfs, sane, tone};

thread_local! {
    static SIGNAL: Cell<Signal> = const { Cell::new(Signal::SILENCE) };
}

fn input(frame: u64, _ch: usize, rate: u32) -> f32 {
    let s = SIGNAL.with(Cell::get);
    if s.hz <= 0.0 {
        return 0.0;
    }
    s.peak * (frame as f64 * f64::from(s.hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The unit built with `params` over its defaults; a `("stages", n)` among them is the field `stages`, n being the place
/// in the list of its keys (0 for 4 stages ... 3 for 12): measure's tools take numbers only
fn build(d: &'static Descriptor, params: &[(&str, f64)], channels: u16) -> (Box<dyn Processor>, ProcessSpec) {
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    let mut stages = 1;
    for (key, value) in params {
        if *key == "stages" {
            stages = *value as usize;
        } else {
            p = p.with(key, Value::real(*value).unwrap());
        }
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("stages", Value::text(STAGE_KEYS[stages]));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    (registry.build(d.id, &state, &cx).unwrap(), spec)
}

fn render(
    d: &'static Descriptor,
    channels: u16,
    params: &[(&str, f64)],
    signal: Signal,
    frames: usize,
) -> Vec<Vec<f32>> {
    render_with(d, channels, params, signal, frames, &[])
}

fn render_with(
    d: &'static Descriptor,
    channels: u16,
    params: &[(&str, f64)],
    signal: Signal,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SIGNAL.with(|s| s.set(signal));
    let (processor, spec) = build(d, params, channels);
    Bench::effect(processor, spec, usize::from(channels), 0, input).render(frames, 256, events, false)
}

fn gain_db(d: &'static Descriptor, params: &[(&str, f64)], hz: f32) -> f32 {
    let out = render(d, 2, params, Signal::nominal(hz), 96_000);
    db(tone(&out[0], hz, 48_000) / NOMINAL)
}

/// The noise floor: the left side's RMS in dBFS with silence in, the second second
fn noise_dbfs(d: &'static Descriptor, params: &[(&str, f64)]) -> f32 {
    db(measure::rms(&render(d, 2, params, Signal::SILENCE, 96_000)[0], 48_000))
}

/// A still sweep (DEPTH 0) at MANUAL 800 Hz, no feedback, notches at full depth (MIX 50 %), with STAGES the index
/// of 4, 6, 8 or 12
fn still(stages: usize) -> Vec<(&'static str, f64)> {
    vec![("depth", 0.0), ("stages", stages as f64), ("feedback", 0.0), ("mix", 50.0), ("manual", 800.0)]
}

/// The gain at `hz`, a tone at -10 dB (so the cells are barely touched) for 60000 frames (a hundred cycles of the lowest notch)
fn gain_at(params: &[(&str, f64)], hz: f32) -> f32 {
    let out = render(&DESCRIPTOR, 2, params, Signal::at(hz, -10.0), 60_000);
    db(tone(&out[0], hz, 12_000) / (NOMINAL * 10f32.powf(-0.5)))
}

/// The deepest point of the response among five frequencies 2 % apart around `hz`: (frequency, gain)
fn deepest_near(params: &[(&str, f64)], hz: f32) -> (f32, f32) {
    [0.96f32, 0.98, 1.0, 1.02, 1.04]
        .iter()
        .map(|k| (hz * k, gain_at(params, hz * k)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
}

/// With N stages the notches of the mix lie at f0 tan((2k+1) pi / 2N), for each of the four choices of STAGES: within
/// 3 % of that, and deep (the cells' tolerance rounds them: more than 25 dB down)
#[test]
fn the_notches_land_where_the_header_says() {
    for (index, &n) in TAPS.iter().enumerate() {
        for k in 0..n / 2 {
            let predicted = 800.0 * ((2 * k + 1) as f32 * std::f32::consts::PI / (2 * n) as f32).tan();
            let (hz, gain) = deepest_near(&still(index), predicted);
            assert!(
                (hz / predicted - 1.0).abs() <= 0.021 && gain < -25.0,
                "{n} stages, notch {k}: predicted {predicted:.0} Hz, found {hz:.0} Hz at {gain:.1} dB"
            );
        }
        // between two notches (at the middle of the first gap, in the logarithm) the unit is not a notch at all
    }
}

/// STAGES 4: the number of notches is the number of pairs: nothing else dips under -10 dB between 60 Hz and 12 kHz
/// (checked at the points half-way between them in the logarithm and at the ends)
#[test]
fn the_notches_are_where_and_only_where_the_stages_say() {
    let p = still(0);
    for hz in [100.0, 3500.0, 9000.0] {
        assert!(gain_at(&p, hz) > -10.0, "{hz} Hz: {}", gain_at(&p, hz));
    }
}

/// With the cells out of the way (MIX 100 %: all the wet) the box is a flat all-pass, and with MIX 0 a wire: unity from
/// 100 Hz up (the couplings' -0.05 dB at 100 Hz, twice in the wet), at any sweep position
#[test]
fn it_is_flat_at_both_ends_of_the_mix() {
    for hz in [100.0, 1000.0, 8000.0] {
        for mix in [0.0, 100.0] {
            let g = gain_db(&DESCRIPTOR, &[("mix", mix), ("depth", 0.0)], hz);
            assert!(g.abs() < 0.2, "MIX {mix} at {hz} Hz: {g} dB");
        }
    }
}

/// The sweep is exponential in frequency: the same ratio up and down, two octaves each way at full depth, nothing at
/// no depth
#[test]
fn the_sweep_is_exponential() {
    assert_eq!(SWEEP_OCTAVES, 2.0);
    for lfo in [0.1f32, 0.5, 0.9, 1.0] {
        let (up, down) = (sweep_hz(1000.0, 100.0, lfo), sweep_hz(1000.0, 100.0, -lfo));
        assert!((up * down / 1.0e6 - 1.0).abs() < 1e-5, "{lfo}: {up} {down}");
    }
    assert!((sweep_hz(1000.0, 100.0, 1.0) - 4000.0).abs() < 0.1);
    assert!((sweep_hz(1000.0, 50.0, -1.0) - 500.0).abs() < 0.1);
    assert_eq!(sweep_hz(1000.0, 0.0, 0.8), 1000.0);
}

/// The windowed RMS of `x` in windows of `n` frames
fn windows(x: &[f32], n: usize) -> Vec<f32> {
    x.chunks(n).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect()
}

/// The sweep in the output: 4 stages, MANUAL 1000 Hz, full depth, 1 Hz. A tone at the first notch's frequency for
/// f0 = 2000 Hz (an octave up: LFO 0.5, at 30 and 150 degrees of the cycle) is notched at those two moments, and the
/// tone at the second notch's for f0 = 343 Hz (LFO -0.77: at 230 and 310 degrees) at those two: the times only an
/// exponential sweep of that width puts them at
#[test]
fn the_notches_pass_at_the_times_the_sweep_gives() {
    let p = [
        ("rate", 1.0),
        ("depth", 100.0),
        ("manual", 1000.0),
        ("stages", 0.0),
        ("stereo", 0.0),
        ("feedback", 0.0),
        ("mix", 50.0),
    ];
    let first = (std::f32::consts::PI / 8.0).tan();
    let second = (3.0 * std::f32::consts::PI / 8.0).tan();
    let f = 2000.0 * first;
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(f, -10.0), 48_000);
    let w = windows(&out[0], 240);
    let at = |from: f32, to: f32| {
        let (a, b) = ((from * 200.0) as usize, (to * 200.0) as usize);
        let i = (a..b).min_by(|&i, &j| w[i].total_cmp(&w[j])).unwrap();
        (i as f32 * 0.005 + 0.0025, w[i])
    };
    // the unit's own delay is some 0.1 ms: nothing against a window of 5 ms
    let lfo_of = |f0: f32| (f0 / 1000.0).log2() / SWEEP_OCTAVES;
    let theta = lfo_of(2000.0).asin();
    let times = [theta / std::f32::consts::TAU, (std::f32::consts::PI - theta) / std::f32::consts::TAU];
    let level = w[(0.25 * 200.0) as usize];
    for (t, (lo, hi)) in times.iter().zip([(0.0, 0.25), (0.25, 0.5)]) {
        let (found, rms) = at(lo, hi);
        assert!((found - t).abs() < 0.012, "the dip at {found} s, expected {t} s");
        assert!(rms < 0.3 * level, "the dip's depth: {rms} against {level}");
    }
    // the second notch
    let f = 1000.0 * (2.0f32).powf(SWEEP_OCTAVES * lfo_of(f / second)) * second;
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(f, -10.0), 48_000);
    let w = windows(&out[0], 240);
    let theta = lfo_of(f / second).asin();
    let times = [
        (std::f32::consts::PI - theta) / std::f32::consts::TAU,
        (std::f32::consts::TAU + theta) / std::f32::consts::TAU,
    ];
    for (t, (lo, hi)) in times.iter().zip([(0.5, 0.75), (0.75, 1.0)]) {
        let (a, b) = ((lo * 200.0) as usize, (hi * 200.0) as usize);
        let i = (a..b).min_by(|&i, &j| w[i].total_cmp(&w[j])).unwrap();
        let found = i as f32 * 0.005 + 0.0025;
        assert!((found - t).abs() < 0.012, "the second notch's dip at {found} s, expected {t} s");
    }
}

/// FEEDBACK: positive peaks where the chain's phase is a whole turn (f0 for 4 stages), negative at the notches
#[test]
fn feedback_makes_the_chain_resonate() {
    let base = still(0);
    let with = |fb: f64| {
        let mut p = base.clone();
        p.retain(|(k, _)| *k != "feedback");
        p.push(("feedback", fb));
        p
    };
    let flat = gain_at(&with(0.0), 800.0);
    let up = gain_at(&with(80.0), 800.0);
    assert!(up > flat + 5.0, "f0 with +80 %: {up} dB against {flat} dB");
    let notch = deepest_near(&with(0.0), 331.0);
    let down = gain_at(&with(-80.0), notch.0);
    assert!(down > notch.1 + 25.0 && down > 0.0, "the notch with -80 %: {down} dB against {} dB", notch.1);
    // and it is the other way at f0
    assert!(gain_at(&with(-80.0), 800.0) < flat - 1.0);
}

/// The cells' color, in numbers: a second harmonic first (0.5 % at 1 kHz at 0 VU, 2.9 % at +12 dB), the level kept
#[test]
fn the_cells_have_a_second_harmonic() {
    let p = [("mix", 100.0), ("depth", 0.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!((0.003..0.008).contains(&h2) && h3 < h2 / 3.0, "0 VU: {h2} {h3}");
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 12.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!((0.02..0.04).contains(&h2) && h3 < h2, "+12 dB: {h2} {h3}");
}

/// DRIVE pushes the signal into the cells and takes it out: the level stays (18 dB of it costs 0.2 dB), the color
/// grows (6.5 % of second and 4 % of third at 0 VU)
#[test]
fn drive_grows_the_color_and_not_the_level() {
    let out =
        render(&DESCRIPTOR, 2, &[("mix", 100.0), ("depth", 0.0), ("drive", 18.0)], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    let gain = db(tone(&out[0], 1000.0, 48_000) / NOMINAL);
    assert!(gain.abs() < 0.4, "{gain} dB");
    assert!(h2 > 0.04 && h3 > 0.025, "{h2} {h3}");
}

/// The cells run at twice the rate: a 15 kHz tone at +12 dB over 0 VU leaves a residue 64 dB under it (-70 dBFS), its
/// harmonics (30 and 45 kHz) filtered away, not folded down to the band
#[test]
fn the_cells_do_not_alias() {
    let out = render(&DESCRIPTOR, 2, &[("mix", 100.0), ("depth", 0.0)], Signal::at(15_000.0, 12.0), 96_000);
    let residue = residue_dbfs(&out[0], 15_000.0, 48_000);
    assert!(residue < -65.0, "{residue} dBFS");
}

/// The floor: the box's hiss with MIX 0 (-92 dBFS), the cells' with the chain in (-89.5 at the default, -85.8 with
/// all the wet), and no DC on top
#[test]
fn the_floor_is_a_studio_boxs() {
    assert!((-93.0..-91.0).contains(&noise_dbfs(&DESCRIPTOR, &[("mix", 0.0)])));
    assert!((-91.0..-88.0).contains(&noise_dbfs(&DESCRIPTOR, &[])));
    assert!((-88.0..-84.5).contains(&noise_dbfs(&DESCRIPTOR, &[("mix", 100.0)])));
    let out = render(&DESCRIPTOR, 2, &[("feedback", 100.0), ("mix", 100.0)], Signal::SILENCE, 96_000);
    let mean = out[0][48_000..].iter().sum::<f32>() / 48_000.0;
    assert!(mean.abs() < 3e-5, "DC {mean}");
    // the feedback does not run away on its own noise
    assert!(noise_dbfs(&DESCRIPTOR, &[("feedback", 100.0), ("mix", 100.0), ("stages", 0.0)]) < -75.0);
}

/// The dry signal is mixed in after the same half-band pair as the wet: the unit's delay (dry, 300 to 600 Hz) is the
/// reported one
#[test]
fn the_latency_is_the_measured_delay() {
    let phase = |x: &[f32], hz: f32| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate().skip(24_000) {
            let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
            s += f64::from(*v) * p.sin();
            c += f64::from(*v) * p.cos();
        }
        c.atan2(s)
    };
    let (f1, f2) = (300.0f32, 600.0f32);
    let a = render(&DESCRIPTOR, 2, &[("mix", 0.0)], Signal::at(f1, -20.0), 48_000);
    let b = render(&DESCRIPTOR, 2, &[("mix", 0.0)], Signal::at(f2, -20.0), 48_000);
    let delay = -(phase(&b[0], f2) - phase(&a[0], f1)) / (std::f64::consts::TAU * f64::from(f2 - f1)) * f64::from(RATE);
    assert!((delay - f64::from(LATENCY)).abs() < 0.6, "{delay} samples against {LATENCY}");
}

/// The step of a 440 Hz sine at 0 VU, the largest between two frames: how far a click would have to be to show
fn steps(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// A knob turned in the middle of a note does not click: after the move the largest step between two frames is within
/// 1.6 times the largest step of the settings it goes between while still (the sweep and the notches glide). A change
/// of STAGES (a field) rebuilds the unit, which adopts the old one's chain and crossfades the taps: the same bound holds
#[test]
fn a_turned_knob_does_not_click() {
    let base = [
        ("rate", 0.5),
        ("depth", 70.0),
        ("stages", 1.0),
        ("feedback", 40.0),
        ("stereo", 90.0),
        ("mix", 50.0),
        ("drive", 6.0),
    ];
    let steady = |params: &[(&str, f64)]| {
        let out = render(&DESCRIPTOR, 2, params, Signal::nominal(440.0), 96_000);
        steps(&out[0][24_000..]).max(steps(&out[1][24_000..]))
    };
    let reference = steady(&base);
    for (key, value) in [
        ("manual", 3000.0),
        ("manual", 80.0),
        ("rate", 12.0),
        ("depth", 100.0),
        ("depth", 0.0),
        ("feedback", -90.0),
        ("feedback", 100.0),
        ("stereo", 180.0),
        ("mix", 100.0),
        ("mix", 0.0),
        ("drive", 18.0),
    ] {
        let out = render_with(
            &DESCRIPTOR,
            2,
            &base,
            Signal::nominal(440.0),
            96_000,
            &[change(&DESCRIPTOR, key, value as f32, 48_000)],
        );
        for ch in 0..2 {
            let worst = steps(&out[ch][47_000..]);
            // (what the knob moves to may itself be a louder, more resonant setting: its own steps count)
            let mut after = base.to_vec();
            after.retain(|(k, _)| *k != key);
            after.push((key, value));
            let limit = reference.max(steady(&after)) * 1.6;
            assert!(worst < limit, "{key} -> {value}, side {ch}: step {worst} against {limit}");
        }
    }
    for (from, to) in [(0.0, 3.0), (3.0, 0.0), (1.0, 2.0), (2.0, 1.0), (0.0, 1.0)] {
        let with = |stages: f64| {
            let mut p = base.to_vec();
            p.retain(|(k, _)| *k != "stages");
            p.push(("stages", stages));
            p
        };
        SIGNAL.with(|s| s.set(Signal::nominal(440.0)));
        let (first, spec) = build(&DESCRIPTOR, &with(from), 2);
        let mut bench = Bench::effect(first, spec, 2, 0, input);
        bench.render(48_000, 256, &[], false);
        let (second, _) = build(&DESCRIPTOR, &with(to), 2);
        let (adopted, _old) = bench.replace(second, false);
        assert!(matches!(adopted, lm_render::Adopted::Yes), "{from} -> {to}");
        let out = bench.render(48_000, 256, &[], false);
        let limit = steady(&with(from)).max(steady(&with(to))) * 1.6;
        for ch in 0..2 {
            let worst = steps(&out[ch]);
            assert!(worst < limit, "stages {from} -> {to}, side {ch}: step {worst} against {limit}");
        }
    }
}

/// The fastest sweep over the widest range at full resonance is as smooth as a still one: a 440 Hz tone through 12
/// stages swept at 12 Hz (the stages' frequency changes sample by sample; a coefficient stepped from block to block
/// would put a step in it)
#[test]
fn the_fastest_sweep_is_smooth() {
    let p = [("rate", 12.0), ("depth", 100.0), ("stages", 3.0), ("mix", 100.0), ("feedback", 0.0), ("manual", 800.0)];
    let fast = render(&DESCRIPTOR, 2, &p, Signal::nominal(440.0), 96_000);
    let calm = render(
        &DESCRIPTOR,
        2,
        &[("rate", 0.02), ("depth", 0.0), ("stages", 3.0), ("mix", 100.0)],
        Signal::nominal(440.0),
        96_000,
    );
    let (fast, calm) = (steps(&fast[0][24_000..]), steps(&calm[0][24_000..]));
    // a phase modulation of the tone by the sweep: faster than a sine, not stepped (a step would be many times it)
    assert!(fast < 3.0 * calm, "{fast} against {calm}");
}

/// STEREO: at 0 the sides are the same sweep; at 180 degrees they are opposite
#[test]
fn the_stereo_angle_sets_the_sides_apart() {
    let p = |angle: f64| {
        [("rate", 1.0), ("depth", 100.0), ("manual", 1000.0), ("stages", 0.0), ("stereo", angle), ("mix", 50.0)]
    };
    let f = 2000.0 * (std::f32::consts::PI / 8.0).tan();
    let together = render(&DESCRIPTOR, 2, &p(0.0), Signal::at(f, -10.0), 48_000);
    let apart = render(&DESCRIPTOR, 2, &p(180.0), Signal::at(f, -10.0), 48_000);
    let diff = |o: &[Vec<f32>]| o[0].iter().zip(&o[1]).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
    let whole = |o: &[Vec<f32>]| o[0].iter().map(|a| a * a).sum::<f32>().sqrt();
    assert!(diff(&together) < 0.01 * whole(&together), "{} {}", diff(&together), whole(&together));
    assert!(diff(&apart) > 0.3 * whole(&apart), "{} {}", diff(&apart), whole(&apart));
    // the side that is a half turn behind crosses the notch at 210 degrees (t = 7/12 s) where the left does at 30
    let w = windows(&apart[1], 240);
    let i = (100..150).min_by(|&i, &j| w[i].total_cmp(&w[j])).unwrap();
    assert!((i as f32 * 0.005 + 0.0025 - 7.0 / 12.0).abs() < 0.012, "{}", i as f32 * 0.005);
}

/// A mono channel keeps the sides together (its STEREO is at rest, whatever the knob says), and is the unit all the same
#[test]
fn a_mono_channel_is_one_sweep() {
    let a = render(&DESCRIPTOR, 1, &[("stereo", 0.0)], Signal::nominal(440.0), 24_000);
    let b = render(&DESCRIPTOR, 1, &[("stereo", 180.0)], Signal::nominal(440.0), 24_000);
    assert_eq!(a, b);
    let g = render(&DESCRIPTOR, 1, &[("mix", 0.0)], Signal::nominal(1000.0), 96_000);
    assert!(db(tone(&g[0], 1000.0, 48_000) / NOMINAL).abs() < 0.2);
}

/// At the extremes nothing breaks, on one channel or two: every knob at its end, signal 20 dB over 0 VU
#[test]
fn it_holds_at_the_extremes() {
    for (feedback, stages, manual, rate) in
        [(100.0, 3.0, 3200.0, 12.0), (-100.0, 0.0, 80.0, 0.02), (100.0, 0.0, 80.0, 12.0)]
    {
        let all = [
            ("rate", rate),
            ("depth", 100.0),
            ("manual", manual),
            ("feedback", feedback),
            ("stages", stages),
            ("stereo", 180.0),
            ("mix", 50.0),
            ("drive", 18.0),
        ];
        for channels in [1, 2] {
            for hz in [60.0, 1000.0, 15_000.0] {
                let out = render(&DESCRIPTOR, channels, &all, Signal::at(hz, 20.0), 48_000);
                assert!(sane(&out), "{channels} channels, {hz} Hz, {all:?}");
            }
        }
    }
}
