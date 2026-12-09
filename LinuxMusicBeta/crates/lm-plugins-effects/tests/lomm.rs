//! LOMM: the contract, and the sound of its unit (a mastering band compressor of the early nineties: clean op-amp
//! stages, a crossover that sums flat, its detectors' defects fixed: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::lomm::DESCRIPTOR, "lomm");

use std::cell::Cell;

use lm_dsp::lomm::{Lomm, LommSettings};
use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::lomm::{DESCRIPTOR, PARAMS};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, gain_db, harmonics, noise_dbfs, render, rms, sane, tone};

// The harness for what the measuring tools cannot do: its own signal on each side, and parameter events

type Script = fn(u64, usize) -> f32;

thread_local! {
    static SCRIPT: Cell<Script> = Cell::new(|_, _| 0.0);
}

fn input(frame: u64, ch: usize, _rate: u32) -> f32 {
    SCRIPT.with(Cell::get)(frame, ch)
}

fn sine(frame: u64, hz: f32, peak: f32) -> f32 {
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

fn bench(channels: u16, params: &[(&str, f64)], script: Script) -> Bench {
    SCRIPT.with(|s| s.set(script));
    let d: &'static lm_plugin::Descriptor = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, usize::from(channels), 0, input)
}

fn run_with(channels: u16, params: &[(&str, f64)], script: Script, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    bench(channels, params, script).render(frames, 256, events, false)
}

fn index(key: &str) -> u32 {
    PARAMS.iter().position(|p| p.0 == key).unwrap() as u32
}

fn set(key: &str, value: f32, at: u64) -> Timed {
    Timed::new(at, EventKind::Param { index: index(key), value })
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The unit with nothing compressing and every volume at unity: a wire through its crossovers
const FLAT: [(&str, f64); 5] = [
    ("depth", 0.0),
    ("outputVolume", 0.0),
    ("highOutputVolume", 0.0),
    ("midOutputVolume", 0.0),
    ("lowOutputVolume", 0.0),
];

/// The gain in decibels at 1 kHz of a signal `level` dB over 0 VU, with `params`
fn gain_at(params: &[(&str, f64)], level: f32) -> f32 {
    let out = render(&DESCRIPTOR, 2, params, Signal::at(1000.0, level), 96_000);
    db(tone(&out[0], 1000.0, 48_000) / (NOMINAL * 10f32.powf(level / 20.0)))
}

/// A mid-band-only setting (the other two bands off), downward only, a hard limiter at `threshold` dBFS of the mid
/// band's detector
fn mid_limiter(threshold: f64) -> Vec<(&'static str, f64)> {
    vec![
        ("depth", 1.0),
        ("upwardDepth", 0.0),
        ("downwardDepth", 1.0),
        ("highBandEnabled", 0.0),
        ("lowBandEnabled", 0.0),
        ("aboveThresholdMid", threshold),
        ("aboveRatioMid", 99.99),
        ("outputVolume", 0.0),
        ("midOutputVolume", 0.0),
        ("knee", 0.0),
        ("depthScaling", 0.0),
    ]
}

/// What the unit is for: it takes the loud down above its threshold and lifts the quiet below its own
#[test]
fn it_compresses_both_ways() {
    // downward: a mid band alone, 4:1 over -30 dBFS (0 VU is -21 dBFS of RMS in the detector), full depth, no knee
    let mut down = mid_limiter(-30.0);
    down.push(("aboveRatioMid", 4.0));
    let loud = gain_at(&down, 0.0);
    // 9 dB over the threshold comes out 2.25 over: 6.75 dB less (the detector's own settling costs a little)
    assert!((-7.5..-6.0).contains(&loud), "downward at 0 VU: {loud}");
    assert!(gain_at(&down, -30.0).abs() < 0.3, "under the threshold nothing happens");
    // upward: a quiet signal is lifted (the default settings have it, at 4.17:1 under -36.6 dBFS)
    let up = [
        ("depth", 1.0),
        ("outputVolume", 0.0),
        ("midOutputVolume", 0.0),
        ("highBandEnabled", 0.0),
        ("lowBandEnabled", 0.0),
        ("depthScaling", 0.0),
        ("knee", 0.0),
    ];
    let quiet = gain_at(&up, -30.0);
    assert!(quiet > 4.0, "upward at -30 dB re 0 VU: {quiet}");
    // depth 0 is a wire
    assert!(gain_at(&FLAT, 0.0).abs() < 0.1 && gain_at(&FLAT, -40.0).abs() < 0.1);
    // one channel as well as two
    let mono = render(&DESCRIPTOR, 1, &FLAT, Signal::nominal(1000.0), 96_000);
    assert!(db(tone(&mono[0], 1000.0, 48_000) / NOMINAL).abs() < 0.1);
}

/// At its defaults the gain at 0 VU is the legacy algorithm's (3.175 dB measured on both)
#[test]
fn its_gain_at_rest_is_the_algorithms() {
    let new = gain_at(&[], 0.0);
    let mut old = Lomm::new(RATE as f32);
    let mut x: Vec<[f32; 2]> = (0..96_000).map(|i| [sine(i, 1000.0, NOMINAL); 2]).collect();
    old.process(&mut x, &LommSettings::default());
    let left: Vec<f32> = x.iter().map(|f| f[0]).collect();
    let was = db(tone(&left, 1000.0, 48_000) / NOMINAL);
    assert!((new - was).abs() < 0.2 && (new - 3.175).abs() < 0.1, "now {new} dB, legacy {was} dB");
}

/// The crossovers sum flat: three bands put together are the input, to a hundredth of a decibel, from the lowest
/// bass to 20 kHz, and also with the splits moved
#[test]
fn the_crossover_sums_flat() {
    for hz in [20.0, 31.5, 60.0, 88.3, 120.0, 400.0, 1000.0, 2500.0, 3500.0, 8000.0, 16_000.0, 20_000.0] {
        let g = gain_db(&DESCRIPTOR, &FLAT, hz);
        assert!(g.abs() < 0.03, "{hz} Hz: {g} dB");
    }
    let moved = [FLAT.to_vec(), vec![("highMidSplit", 400.0), ("midLowSplit", 300.0)]].concat();
    for hz in [50.0, 300.0, 350.0, 1000.0, 10_000.0] {
        let g = gain_db(&DESCRIPTOR, &moved, hz);
        assert!(g.abs() < 0.03, "splits moved, {hz} Hz: {g} dB");
    }
    // with a split off, its two bands are one
    let off = [FLAT.to_vec(), vec![("highMidSplitEnabled", 0.0)]].concat();
    assert!(gain_db(&DESCRIPTOR, &off, 2500.0).abs() < 0.03);
}

/// The bands: a tone far above the high split is in the high band, far under the low split in the low band: turning
/// a band off takes its tone away and leaves the others (a band's skirts, 24 dB an octave, leak a little)
#[test]
fn the_bands_are_where_the_splits_say() {
    let without = |key: &str, hz: f32| gain_db(&DESCRIPTOR, &[FLAT.to_vec(), vec![(key, 0.0)]].concat(), hz);
    assert!(without("highBandEnabled", 10_000.0) < -40.0 && without("highBandEnabled", 700.0).abs() < 0.3);
    assert!(without("midBandEnabled", 700.0) < -30.0 && without("midBandEnabled", 10_000.0).abs() < 0.1);
    assert!(without("lowBandEnabled", 30.0) < -30.0 && without("lowBandEnabled", 700.0).abs() < 0.1);
}

/// A clean unit: no distortion at 0 VU (op-amp stages 24 dB over), still none 20 dB hotter, and the knee of its
/// output amplifier far beyond: 8 dB over its clip the third harmonic is the voice of the clipping
#[test]
fn it_is_clean_until_its_rails() {
    for hz in [100.0, 1000.0, 5000.0] {
        let out = render(&DESCRIPTOR, 2, &FLAT, Signal::nominal(hz), 96_000);
        let (h2, h3) = harmonics(&out[0], hz, 48_000);
        assert!(h2 < 2e-4 && h3 < 2e-4, "{hz} Hz at 0 VU: h2 {h2} h3 {h3}");
        let hot = render(&DESCRIPTOR, 2, &FLAT, Signal::at(hz, 20.0), 96_000);
        let (h2, h3) = harmonics(&hot[0], hz, 48_000);
        assert!(h2 < 2e-4 && h3 < 2e-4, "{hz} Hz at +20 dB: h2 {h2} h3 {h3}");
        let rails = render(&DESCRIPTOR, 2, &FLAT, Signal::at(hz, 26.0), 96_000);
        let (h2, h3) = harmonics(&rails[0], hz, 48_000);
        assert!(h3 > 0.01 && h3 > 10.0 * h2, "{hz} Hz at +26 dB: h2 {h2} h3 {h3}");
        assert!(peak(&rails[0]) < 2.1, "the output amplifier holds its rails");
    }
}

/// Its own noise is the output amplifier's, with or without the compressor working, and the upward compression
/// does not lift it (it is added after the bands)
#[test]
fn its_noise_is_the_output_amplifiers() {
    for params in [&FLAT[..], &[]] {
        let n = noise_dbfs(&DESCRIPTOR, params);
        assert!((-94.0..-92.0).contains(&n), "{n} dBFS");
    }
    let boosted =
        noise_dbfs(&DESCRIPTOR, &[("depth", 1.0), ("upwardDepth", 2.0), ("range", 96.0), ("outputVolume", 24.0)]);
    assert!((-94.0..-92.0).contains(&boosted), "{boosted} dBFS");
}

/// The lookahead sees the whole stretch it looks over, not two points of it: a burst shorter than the lookahead is
/// held from its first cycle. (The old algorithm compared the detector's level now with its level one lookahead
/// later, which for a short burst was after it had gone.)
#[test]
fn the_lookahead_sees_a_short_burst_coming() {
    let burst: Script = |f, _| if (14_400..14_496).contains(&f) { sine(f, 2000.0, NOMINAL) } else { 0.0 };
    let mut p = mid_limiter(-50.0);
    p.extend([
        ("attackMid", 0.0),
        ("releaseMid", 1.0),
        ("rmsTime", 2.0),
        ("midInputVolume", 0.0),
        ("lookahead", 1.0),
        ("lookaheadLength", 10.0),
    ]);
    let latency = 963;
    let out = run_with(2, &p, burst, 30_000, &[]);
    let with = db(peak(&out[0][14_400 + latency..14_400 + latency + 48]));
    assert!(with < -40.0, "with the lookahead the first cycle is held: {with} dBFS");
    // the same burst without it goes through (and the legacy algorithm, with it, let the first cycle by)
    p.retain(|(k, _)| *k != "lookahead");
    let out = run_with(2, &p, burst, 30_000, &[]);
    let without = db(peak(&out[0][14_400..14_448]));
    assert!(without > with + 6.0, "without the lookahead: {without} dBFS, with it {with}");
    let mut old = Lomm::new(RATE as f32);
    let mut s = LommSettings::default();
    s.depth = 1.0;
    s.upward = 0.0;
    s.output = 0.0;
    s.bands.iter_mut().for_each(|b| b.output = 0.0);
    s.bands[0].enabled = false;
    s.bands[2].enabled = false;
    s.bands[1].above_threshold = -50.0;
    s.bands[1].above_ratio = 99.99;
    s.bands[1].attack = 0.0;
    s.bands[1].release = 1.0;
    s.rms_time = 2.0;
    s.knee = 0.0;
    s.lookahead_enabled = true;
    s.lookahead = 10.0;
    let mut x: Vec<[f32; 2]> =
        (0..30_000).map(|f| [if (14_400..14_496).contains(&f) { sine(f, 2000.0, NOMINAL) } else { 0.0 }; 2]).collect();
    old.process(&mut x, &s);
    let was = db(peak(&x[14_400 + latency..14_400 + latency + 48].iter().map(|f| f[0]).collect::<Vec<_>>()));
    assert!(was > with + 6.0, "the legacy first cycle: {was} dBFS");
}

/// The lookahead's delay is the latency the plugin reports, and the signal comes out that late
#[test]
fn the_lookahead_delays_by_its_latency() {
    let click: Script = |f, _| if f == 1000 { 0.1 } else { 0.0 };
    let mut b = bench(
        2,
        &[
            ("lookahead", 1.0),
            ("depth", 0.0),
            ("outputVolume", 0.0),
            ("highOutputVolume", 0.0),
            ("lowOutputVolume", 0.0),
        ],
        click,
    );
    let latency = b.processor_mut().latency() as usize;
    assert_eq!(latency, 963);
    let out = b.render(4000, 256, &[], false);
    let first = out[0].iter().position(|v| v.abs() > 0.02).unwrap();
    assert!((first as i64 - (1000 + latency) as i64).abs() <= 12, "the click comes out at {first}");
    let mut off = bench(2, &[], click);
    assert_eq!(off.processor_mut().latency(), 0);
}

/// Switching the lookahead on plays what the signal was a moment ago, not what the ring held the last time it was on
/// (the old algorithm only wrote the ring while the switch was on, so it played silence)
#[test]
fn the_lookahead_plays_no_stale_sound() {
    let hum: Script = |f, _| sine(f, 1000.0, NOMINAL);
    let events = [set("lookahead", 1.0, 24_000)];
    let out = run_with(2, &FLAT, hum, 26_000, &events);
    let after = rms(&out[0][24_100..25_000], 0) / rms(&out[0][20_000..24_000], 0);
    assert!((0.9..1.1).contains(&after), "the level after the switch, against before: {after}");
}

/// The mix knob's dry is the input, in step with the wet: with the lookahead on and the input volume up, the dry
/// is still unity (the old algorithm's dry carried the input volume and the balance when the lookahead was on)
#[test]
fn the_dry_is_the_input() {
    let p = [("mix", 0.0), ("lookahead", 1.0), ("inputVolume", 12.0), ("balance", 6.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let g = db(tone(&out[0], 1000.0, 48_000) / NOMINAL);
    assert!(g.abs() < 0.1, "{g} dB");
    let mut old = Lomm::new(RATE as f32);
    let mut s = LommSettings::default();
    s.mix = 0.0;
    s.lookahead_enabled = true;
    s.input = 12.0;
    let mut x: Vec<[f32; 2]> = (0..96_000).map(|i| [sine(i, 1000.0, NOMINAL); 2]).collect();
    old.process(&mut x, &s);
    let left: Vec<f32> = x.iter().map(|f| f[0]).collect();
    let was = db(tone(&left, 1000.0, 48_000) / NOMINAL);
    assert!(was > 10.0, "the legacy dry: {was} dB");
}

/// In feedback the detector hears what the gain gave, once: with 12 dB of input volume and a threshold just over
/// what the band then holds (a signal at 0 VU is -21 dBFS of RMS), nothing is compressed. (The old algorithm
/// multiplied what it heard by the input volume again, so the detector heard 12 dB more and took the level down by
/// half of it)
#[test]
fn feedback_hears_the_input_volume_once() {
    let mut p = mid_limiter(-7.0);
    p.extend([("feedback", 1.0), ("inputVolume", 12.0)]);
    let g = gain_at(&p, 0.0);
    assert!((g - 12.0).abs() < 0.7, "{g} dB for 12 of input volume");
    let mut old = Lomm::new(RATE as f32);
    let mut s = LommSettings::default();
    s.depth = 1.0;
    s.upward = 0.0;
    s.output = 0.0;
    s.feedback = true;
    s.input = 12.0;
    s.knee = 0.0;
    s.depth_scaling = false;
    s.bands.iter_mut().for_each(|b| b.output = 0.0);
    s.bands[0].enabled = false;
    s.bands[2].enabled = false;
    s.bands[1].above_threshold = -7.0;
    s.bands[1].above_ratio = 99.99;
    let mut x: Vec<[f32; 2]> = (0..96_000).map(|i| [sine(i, 1000.0, NOMINAL); 2]).collect();
    old.process(&mut x, &s);
    let left: Vec<f32> = x.iter().map(|f| f[0]).collect();
    let was = db(tone(&left, 1000.0, 48_000) / NOMINAL);
    assert!(was < g - 3.0, "the legacy gain: {was} dB");
}

/// A knob that sets a gain glides to it: 24 dB more of input volume at a crest of a sine is no step in the signal
/// (the old algorithm's knobs stepped, which clicks)
#[test]
fn the_volume_knobs_do_not_click() {
    let hum: Script = |f, _| sine(f, 100.0, NOMINAL * 0.5);
    let natural = 2.0 * std::f32::consts::PI * 100.0 * NOMINAL * 0.5 * 15.85 / RATE as f32;
    for key in ["inputVolume", "highInputVolume", "midInputVolume", "lowInputVolume"] {
        let events = [set(key, 24.0, 24_120)];
        let out = run_with(2, &FLAT, hum, 48_000, &events);
        let step = out[0][24_000..26_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // (the mid band holds the 100 Hz; the others hold what is left of it, the key's band gets the 24 dB)
        assert!(step < 1.5 * natural, "{key}: the largest step {step}, a sine's own {natural}");
    }
    let events = [set("inputVolume", 24.0, 24_120)];
    let out = run_with(2, &FLAT, hum, 48_000, &events);
    assert!((db(tone(&out[0], 100.0, 40_000) / (NOMINAL * 0.5)) - 24.0).abs() < 0.3, "it gets there");
}

/// A split that moves glides, and a band switched off fades: no step in the signal (a band muted at the crest of a
/// sine is a step of the sine's whole height)
#[test]
fn a_band_switch_does_not_click() {
    let hum: Script = |f, _| sine(f, 1000.0, NOMINAL);
    let natural = 2.0 * std::f32::consts::PI * 1000.0 * NOMINAL / RATE as f32;
    let events = [set("midBandEnabled", 0.0, 24_012)];
    let out = run_with(2, &FLAT, hum, 48_000, &events);
    let step = out[0][24_000..26_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 1.5 * natural, "the largest step {step}, a sine's own {natural}");
    // a split carried across the tone: the sum stays the sine to within a tenth of a decibel (the old algorithm's
    // step of the coefficients made the sine swell to 4 times its height)
    let events = [set("highMidSplit", 300.0, 24_000)];
    let out = run_with(2, &FLAT, hum, 48_000, &events);
    let swell = peak(&out[0][24_000..30_000]) / NOMINAL;
    assert!(swell < 1.03, "the sine swells to {swell} times");
}

/// A reset forgets the detectors: the same loud signal after it starts uncompressed (the sound at its beginning)
#[test]
fn a_reset_forgets_the_detectors() {
    let loud: Script = |f, _| sine(f, 1000.0, NOMINAL * 4.0);
    let mut p = mid_limiter(-40.0);
    p.extend([("rmsTime", 100.0), ("attackMid", 20.0)]);
    let events = [Timed::new(48_000, EventKind::AllSoundOff)];
    let out = run_with(2, &p, loud, 56_000, &events);
    let before = db(peak(&out[0][47_000..48_000]) / NOMINAL);
    let after = db(peak(&out[0][48_100..48_300]) / NOMINAL);
    assert!(after > before + 6.0, "before {before} dB, after {after} dB re 0 VU");
}

/// The sides: linked, the louder side takes both down; unlinked, each its own; mid/side on a mono signal puts it
/// all in the mid
#[test]
fn the_sides_link() {
    let lr: Script = |f, ch| sine(f, 1000.0, if ch == 0 { NOMINAL * 4.0 } else { NOMINAL * 0.4 });
    let mut p = mid_limiter(-40.0);
    let side = |p: &[(&str, f64)], ch: usize| {
        let out = run_with(2, p, lr, 96_000, &[]);
        db(tone(&out[ch], 1000.0, 48_000) / (NOMINAL * if ch == 0 { 4.0 } else { 0.4 }))
    };
    let unlinked = (side(&p, 0), side(&p, 1));
    p.push(("stereoLink", 1.0));
    let linked = (side(&p, 0), side(&p, 1));
    assert!(unlinked.0 < linked.1 - 3.0 || unlinked.1 > unlinked.0 + 3.0, "{unlinked:?}");
    assert!((linked.0 - linked.1).abs() < 0.5, "linked: {linked:?}");
    assert!(unlinked.1 > linked.1 + 3.0, "the quiet side is taken down with the loud one: {unlinked:?} {linked:?}");
}

/// The extremes: every control at its top, or at its bottom, with a signal 20 dB over 0 VU, on one and two channels
#[test]
fn the_extremes_hold() {
    let pick =
        |top: bool| -> Vec<(&'static str, f64)> { PARAMS.iter().map(|p| (p.0, if top { p.2 } else { p.1 })).collect() };
    for channels in [1u16, 2] {
        for top in [true, false] {
            for hz in [50.0, 1000.0, 9000.0] {
                let out = render(&DESCRIPTOR, channels, &pick(top), Signal::at(hz, 20.0), 48_000);
                assert!(sane(&out), "{channels} channels, top {top}, {hz} Hz");
            }
        }
    }
    // and with the lookahead, the feedback and mid/side each alone at the top
    for key in ["lookahead", "feedback", "midSide", "autoTime", "stereoLink"] {
        let mut p = pick(true);
        p.retain(|(k, _)| !["lookahead", "feedback", "midSide"].contains(k) || *k == key);
        let out = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 20.0), 48_000);
        assert!(sane(&out), "{key}");
    }
}

/// A split at the edges of the band stays stable and sums flat
#[test]
fn the_splits_at_the_edges_are_stable() {
    for (hi, lo) in [(20.0, 20.0), (20_000.0, 20_000.0), (20.0, 20_000.0), (20_000.0, 20.0)] {
        let p = [FLAT.to_vec(), vec![("highMidSplit", hi), ("midLowSplit", lo)]].concat();
        let out = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 6.0), 48_000);
        assert!(sane(&out) && peak(&out[0]) < 1.0, "{hi} {lo}");
    }
}
