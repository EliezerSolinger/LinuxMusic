//! Frequency Shifter: the contract, and the sound of its unit (a laboratory single-sideband shifter, hybrid: clean
//! and exact, docs/rack-sound.md). The figures of "the old algorithm" in the comments were measured on the legacy
//! port (`lm_dsp::frequency_shifter`) with the same signals.

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::frequency_shifter::DESCRIPTOR, "frequencyshifter");

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::frequency_shifter::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::*;
use std::cell::Cell;

/// A test input: a sine of `hz` and `peak` (until frame `stop`) over a DC offset
#[derive(Clone, Copy)]
struct Src {
    hz: f32,
    peak: f32,
    dc: f32,
    stop: u64,
}

thread_local! { static SRC: Cell<Src> = const { Cell::new(Src { hz: 0.0, peak: 0.0, dc: 0.0, stop: u64::MAX }) }; }

fn input(frame: u64, _c: usize, rate: u32) -> f32 {
    let s = SRC.with(Cell::get);
    let tone = if frame < s.stop {
        s.peak * (frame as f64 * f64::from(s.hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
    } else {
        0.0
    };
    tone + s.dc
}

/// The left side's output for a custom input, with parameter changes (frame, key, value) on the way
fn run(params: &[(&str, f64)], src: Src, frames: usize, changes: &[(u64, &str, f32)]) -> Vec<f32> {
    SRC.with(|t| t.set(src));
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    let events: Vec<Timed> = changes.iter().map(|&(at, key, v)| change(&DESCRIPTOR, key, v, at)).collect();
    bench.render(frames, 256, &events, false).remove(0)
}

fn sine(hz: f32, level_db: f32) -> Src {
    Src { hz, peak: NOMINAL * 10f32.powf(level_db / 20.0), dc: 0.0, stop: u64::MAX }
}

/// The level of the component at `hz` in `x` (second second on), dB re 0 VU; far under anything for `hz` off the band
fn level(x: &[f32], hz: f32) -> f32 {
    if hz > 0.0 && hz < 24_000.0 { db(tone(x, hz, 48_000) / NOMINAL) } else { -999.0 }
}

/// The phase, in turns, of the component at `hz` in `x[from..to]`
fn phase_turns(x: &[f32], hz: f64, from: usize, to: usize) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().take(to).skip(from) {
        let p = hz * std::f64::consts::TAU * i as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    c.atan2(s) / std::f64::consts::TAU
}

fn max_step(x: &[f32], from: usize, to: usize) -> f32 {
    (from.max(1)..to).map(|i| (x[i] - x[i - 1]).abs()).fold(0.0, f32::max)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, v| a.max(v.abs()))
}

fn shifted(f: f32, shift: f64, extra: &[(&str, f64)]) -> Vec<f32> {
    let mut p = vec![("frequencyShift", shift)];
    p.extend_from_slice(extra);
    render(&DESCRIPTOR, 2, &p, Signal::nominal(f), 96_000).remove(0)
}

/// The function still works: the sideband goes where the knob says, up or down, nothing is left of the carrier, the
/// ring modulator makes both sidebands, the anti-reflect switch takes the reflected one out, the spread sets the two
/// sides apart, and the phase knob turns the output
#[test]
fn it_is_still_a_frequency_shifter() {
    // up 1 kHz: 3 kHz becomes 4 kHz at 0 VU (+0.1 dB), the carrier -110 dB and the image -86 dB
    let up = shifted(3000.0, 1000.0, &[]);
    assert!(level(&up, 4000.0).abs() < 0.5, "{}", level(&up, 4000.0));
    assert!(level(&up, 3000.0) < -100.0, "carrier {}", level(&up, 3000.0));
    assert!(level(&up, 2000.0) < -80.0, "image {}", level(&up, 2000.0));
    // down 300 Hz: 1 kHz becomes 700 Hz (-0.4 dB), the image at 1.3 kHz -110 dB
    let down = shifted(1000.0, -300.0, &[]);
    assert!((level(&down, 700.0) + 0.4).abs() < 0.5, "{}", level(&down, 700.0));
    assert!(level(&down, 1300.0) < -100.0, "{}", level(&down, 1300.0));
    // the ring modulator: both sidebands, each 6 dB under the tone's level
    let ring = shifted(3000.0, 1000.0, &[("ring", 1.0)]);
    let (a, b) = (level(&ring, 4000.0), level(&ring, 2000.0));
    assert!((a + 6.0).abs() < 1.0 && (b + 6.0).abs() < 1.0, "{a} {b}");
    // a 100 Hz tone taken 300 Hz down is a tone at -200 Hz: heard as its reflection at 200 Hz, which the anti-reflect
    // switch takes out (the reflection is 0 dB with it off, under -40 dB with it on)
    let reflected = shifted(100.0, -300.0, &[]);
    let kept = shifted(100.0, -300.0, &[("antireflect", 1.0)]);
    assert!(level(&reflected, 200.0) > -3.0, "{}", level(&reflected, 200.0));
    assert!(level(&kept, 200.0) < -40.0, "{}", level(&kept, 200.0));
    // the spread: the left shifted by that less, the right by that more
    let both =
        render(&DESCRIPTOR, 2, &[("frequencyShift", 1000.0), ("spreadShift", 20.0)], Signal::nominal(3000.0), 96_000);
    assert!(level(&both[0], 3980.0) > -1.0 && level(&both[0], 4020.0) < -40.0);
    assert!(level(&both[1], 4020.0) > -1.0 && level(&both[1], 3980.0) < -40.0);
    // the phase knob: a quarter turn of the carrier is a quarter turn of the output (glide at its default settles)
    let p0 = shifted(3000.0, 1000.0, &[]);
    let p1 = shifted(3000.0, 1000.0, &[("phase", 0.25)]);
    let mut turn = phase_turns(&p1, 4000.0, 48_000, 96_000) - phase_turns(&p0, 4000.0, 48_000, 96_000);
    turn -= turn.round();
    assert!((turn.abs() - 0.25).abs() < 0.01, "{turn}");
    // the feedback repeats the burst after the delay, at the feedback's level (0.5 of it: -6.2 dB)
    let burst = Src { stop: 4800, ..sine(1000.0, 0.0) };
    let echo = run(&[("feedback", 0.5), ("delayLength", 100.0)], burst, 24_000, &[]);
    let first = rms(&echo[200..4600], 0);
    let second = rms(&echo[5000..9400], 0);
    assert!((db(second / first) + 6.2).abs() < 1.0, "{}", db(second / first));
    // and the delay puts it where the knob says: the burst's end and its repeat's end 2400 samples apart, plus the
    // two samples the Hilbert pair delays a 1 kHz tone each time round (2402 measured; the legacy: 2401 + that)
    let short = Src { stop: 1000, ..sine(1000.0, 0.0) };
    let echo = run(&[("feedback", 0.5), ("delayLength", 50.0)], short, 8_000, &[]);
    let end = |from: usize, to: usize| (from..to).rev().find(|&i| echo[i].abs() > 0.01).unwrap();
    let gap = end(2000, 4500) as i64 - end(0, 2000) as i64;
    assert!((gap - 2402).abs() <= 1, "{gap}");
}

/// The unit's character in numbers: unity gain, flat to the top of the band, nothing of its own but a floor of
/// -94 dBFS, clean at 0 VU and only the third harmonic of its op-amp stages when pushed
#[test]
fn its_character_is_clean_and_exact() {
    // gain at 0 VU (-0.36 dB at 1 kHz) and the band: within half a decibel from 40 Hz to 20 kHz (20 Hz is -4.9 dB)
    for hz in [40.0, 100.0, 1000.0, 5000.0, 12_000.0, 18_000.0, 19_000.0, 20_000.0] {
        let g = gain_db(&DESCRIPTOR, &[], hz);
        assert!(g.abs() < 0.5, "{hz} Hz: {g}");
    }
    // the floor with silence: -94 dBFS, with the unit at its defaults and shifting
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((floor + 94.0).abs() < 1.0, "{floor}");
    assert!((noise_dbfs(&DESCRIPTOR, &[("frequencyShift", 5000.0), ("feedback", 0.5)]) + 94.0).abs() < 1.0);
    // 0 VU: 0.0001 % second and 0.0003 % third harmonic, the rest is the floor (-94 dBFS)
    let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "{h2} {h3}");
    assert!(residue_dbfs(&out[0], 1000.0, 48_000) < -92.0);
    // 20 dB over 0 VU (the stage clips 22 dB over): third harmonic 0.12 %, the second nothing
    let out = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 20.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!((0.0008..0.002).contains(&h3), "{h3}");
    assert!(h2 < 1e-4, "{h2}");
}

/// The legacy accumulated each oscillator's phase in single precision: a 3 kHz tone shifted 1 kHz came out 0.1 Hz
/// off its place (a residue of -23 dBFS against the tone fitted at 4 kHz), here the residue is the floor (-94)
#[test]
fn the_carrier_is_exact() {
    for (f, s) in [(3000.0, 1000.0), (1000.0, 7777.0), (1000.0, 0.05)] {
        let out = shifted(f, s, &[]);
        let r = residue_dbfs(&out, (f as f64 + s) as f32, 48_000);
        assert!(r < -80.0, "{f} + {s}: {r}");
    }
    // 0.05 Hz over six seconds keeps its phase to a thousandth of a turn
    let out = run(&[("frequencyShift", 0.05)], sine(1000.0, 0.0), 48_000 * 6, &[]);
    let hz = 1000.05;
    let mut drift = phase_turns(&out, hz, 4 * 48_000, 5 * 48_000) - phase_turns(&out, hz, 48_000, 2 * 48_000);
    drift -= drift.round();
    assert!(drift.abs() < 0.001, "{drift}");
}

/// A direct current at the input (a coupling capacitor away) was modulated into a tone at the shift (-17 dB under
/// 0 VU in the legacy); the input is AC coupled, so the carrier does not leak: -102 dB
#[test]
fn a_direct_current_does_not_leak_the_carrier() {
    let dc = Src { hz: 0.0, peak: 0.0, dc: 0.05, stop: u64::MAX };
    let out = run(&[("frequencyShift", 1000.0)], dc, 96_000, &[]);
    assert!(level(&out, 1000.0) < -95.0, "{}", level(&out, 1000.0));
}

/// A tone shifted past the top of the band folded back into it (18 kHz taken 10 kHz up stood at 20 kHz, -6.8 dB);
/// the modulation runs at twice the rate and what has no place in the band goes out of it (-114 dB)
#[test]
fn a_shift_past_the_band_does_not_fold() {
    let out = run(&[("frequencyShift", 10_000.0)], sine(18_000.0, 0.0), 96_000, &[]);
    assert!(level(&out, 20_000.0) < -100.0, "{}", level(&out, 20_000.0));
    // and the oscillator's harmonics (the knob at full) keep their folded images out as well
    let out = run(&[("frequencyShift", 5000.0), ("harmonics", 1.0)], sine(3000.0, 0.0), 96_000, &[]);
    assert!(out.iter().all(|v| v.is_finite()));
}

/// The legacy glided its knobs from zero at its start (a chirp of -21 dBFS, a 3 kHz tone shifted 1 kHz was not at
/// 4 kHz until 50 ms later); the first piece sets the glides where the knobs are (-88 dBFS)
#[test]
fn it_starts_at_the_knobs_not_at_zero() {
    let out = run(&[("frequencyShift", 1000.0)], sine(3000.0, 0.0), 9600, &[]);
    assert!(residue_dbfs(&out, 4000.0, 1000) < -80.0, "{}", residue_dbfs(&out, 4000.0, 1000));
}

/// The loop's saturation (x * 16 / (16 + |x|)) bent the repeats at any level (-84 dBFS of distortion at 0 VU with
/// the feedback at 0.5), and let the loop reach +12 dBFS (3.85 with a tone 20 dB over 0 VU); here the loop is clean
/// to its rails (-94, the floor) and the feedback at its top stays under them (1.40)
#[test]
fn the_loop_is_clean_and_bounded() {
    let out = run(&[("feedback", 0.5), ("delayLength", 10.0)], sine(1000.0, 0.0), 96_000, &[]);
    assert!(residue_dbfs(&out, 1000.0, 48_000) < -92.0, "{}", residue_dbfs(&out, 1000.0, 48_000));
    let out = run(&[("feedback", 1.0), ("delayLength", 100.0)], sine(1000.0, 20.0), 48_000 * 10, &[]);
    assert!(peak(&out) < 1.6, "{}", peak(&out));
}

/// The anti-reflect switch changed to a filter that had not been fed (a jump of 0.11 on a 0.13 tone; the tone's own
/// steepest step is 0.019); the filter runs all the time and the switch crossfades (0.020)
#[test]
fn the_anti_reflect_switch_does_not_click() {
    let out = run(&[("frequencyShift", 200.0)], sine(1000.0, 0.0), 48_000, &[(24_000, "antireflect", 1.0)]);
    let steady = max_step(&out, 20_000, 23_000);
    let around = max_step(&out, 24_000, 24_600);
    assert!(around < steady * 1.3, "{around} against {steady}");
}

/// The extremes: every knob at its top, a tone 20 dB over 0 VU, on one channel and on two; and the other end of the
/// knobs
#[test]
fn the_extremes_are_sane() {
    let top: &[(&str, f64)] = &[
        ("mix", 1.0),
        ("frequencyShift", 20_000.0),
        ("spreadShift", 50.0),
        ("ring", 1.0),
        ("feedback", 1.0),
        ("delayLength", 2000.0),
        ("fineDelayLength", 20.0),
        ("lfoAmount", 2000.0),
        ("lfoRate", 200.0),
        ("lfoStereoPhase", 1.0),
        ("glide", 1.0),
        ("phase", 2.0),
        ("antireflect", 1.0),
        ("harmonics", 1.0),
    ];
    let low: &[(&str, f64)] = &[
        ("frequencyShift", -20_000.0),
        ("spreadShift", -50.0),
        ("feedback", 1.0),
        ("delayLength", 0.0),
        ("delayDamping", 100.0),
        ("delayGlide", 0.0),
        ("glide", 0.0),
        ("tone", 100.0),
        ("harmonics", 1.0),
        ("lfoAmount", 2000.0),
        ("lfoRate", 200.0),
    ];
    for params in [top, low] {
        for channels in [1u16, 2] {
            let out = render(&DESCRIPTOR, channels, params, Signal::at(1000.0, 20.0), 192_000);
            assert!(sane(&out), "{channels} channels");
            assert!(out.iter().all(|c| peak(c) < 4.0), "{channels} channels: {}", peak(&out[0]));
        }
    }
}
