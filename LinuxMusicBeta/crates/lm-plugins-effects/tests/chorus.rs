//! Chorus: the contract, and what the unit does (a bucket-brigade chorus / ensemble: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::chorus::DESCRIPTOR, "chorus");

use lm_plugins_effects::chorus::{DESCRIPTOR, MAX_SWEEP};
use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::chorus::Mode;
use lm_render::{ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, change, db, harmonics, residue_dbfs, rms, sane, tone};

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

/// The unit built with `params` over its defaults; a `("mode", n)` among them is the mode field, n being the place in
/// the list of the modes (0 chorus, 1 ensemble, 2 vibrato): measure's tools take numbers only
fn build(params: &[(&str, f64)], channels: u16) -> (Box<dyn Processor>, ProcessSpec) {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    let mut mode = Mode::Chorus;
    for (key, value) in params {
        if *key == "mode" {
            mode = Mode::ALL[*value as usize];
        } else {
            p = p.with(key, Value::real(*value).unwrap());
        }
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode.key()));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    (registry.build(DESCRIPTOR.id, &state, &cx).unwrap(), spec)
}

/// Two channels
fn render(params: &[(&str, f64)], signal: Signal, frames: usize) -> Vec<Vec<f32>> {
    render_ch(2, params, signal, frames)
}

fn render_ch(channels: u16, params: &[(&str, f64)], signal: Signal, frames: usize) -> Vec<Vec<f32>> {
    render_with(channels, params, signal, frames, &[])
}

fn render_with(
    channels: u16,
    params: &[(&str, f64)],
    signal: Signal,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SIGNAL.with(|s| s.set(signal));
    let (processor, spec) = build(params, channels);
    Bench::effect(processor, spec, usize::from(channels), 0, input).render(frames, 256, events, false)
}

fn gain_db(params: &[(&str, f64)], hz: f32) -> f32 {
    let out = render(params, Signal::nominal(hz), 96_000);
    db(tone(&out[0], hz, 48_000) / NOMINAL)
}

fn noise_dbfs(params: &[(&str, f64)]) -> f32 {
    let out = render(params, Signal::SILENCE, 96_000);
    db(rms(&out[0], 48_000))
}

/// A wet-only unit with nothing swept: a plain analog delay, for the line's own figures
const LINE: [(&str, f64); 2] = [("mode", 2.0), ("depth", 0.0)];

/// The delay of a tone through the unit over time, in seconds: its phase in windows of 20 ms (hop 10 ms), unwrapped
fn delays(x: &[f32], hz: f32, from: usize) -> Vec<f32> {
    let w = (RATE / 50) as usize;
    let hop = w / 2;
    let mut phases = Vec::new();
    let mut at = from;
    while at + w <= x.len() {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for i in 0..w {
            let p = f64::from(hz) * std::f64::consts::TAU * (at + i) as f64 / f64::from(RATE);
            s += f64::from(x[at + i]) * p.sin();
            c += f64::from(x[at + i]) * p.cos();
        }
        phases.push(c.atan2(s));
        at += hop;
    }
    let mut out = Vec::new();
    let mut offset = 0.0f64;
    let mut last = phases[0];
    for p in &phases {
        let mut d = *p - last;
        while d > std::f64::consts::PI {
            d -= std::f64::consts::TAU;
        }
        while d < -std::f64::consts::PI {
            d += std::f64::consts::TAU;
        }
        offset += d;
        last = *p;
        out.push((-(phases[0] + offset) / (std::f64::consts::TAU * f64::from(hz))) as f32);
    }
    out
}

/// The phase of a tone of `hz` in `x` from frame `from`, radians
fn phase(x: &[f32], hz: f32, from: usize) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().skip(from) {
        let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    c.atan2(s)
}

/// The group delay in seconds between 1000 Hz and 1050 Hz (minus the slope of the phase)
fn group_delay(params: &[(&str, f64)]) -> f32 {
    let (f1, f2) = (1000.0f32, 1050.0f32);
    let a = render(params, Signal::at(f1, -10.0), 96_000);
    let b = render(params, Signal::at(f2, -10.0), 96_000);
    let mut dp = phase(&b[0], f2, 24_000) - phase(&a[0], f1, 24_000);
    while dp > std::f64::consts::PI {
        dp -= std::f64::consts::TAU;
    }
    while dp < -std::f64::consts::PI {
        dp += std::f64::consts::TAU;
    }
    let d = (-dp / (std::f64::consts::TAU * f64::from(f2 - f1))) as f32;
    // (the 50 Hz between the tones leave a 20 ms ambiguity)
    if d < 0.0 { d + 0.02 } else { d }
}

/// Mean of a slice
fn mean(x: &[f32]) -> f32 {
    x.iter().sum::<f32>() / x.len() as f32
}

/// The test tones for the mono-sum and the width: 14 tones from 100 Hz to 8 kHz
const TONES: [f32; 14] =
    [100.0, 130.0, 160.0, 200.0, 250.0, 320.0, 500.0, 800.0, 1200.0, 2000.0, 3000.0, 4500.0, 6000.0, 8000.0];

/// With the box at its defaults, a mono source (the same on both sides) gives a wide stereo that adds back to
/// mono without hollowing out: the sum's level, over three seconds, is within 1.6 dB under and 1.1 dB over the
/// dry's at every tone (the wet's high-pass and the two lines' opposite sweeps keep the combs shallow), and the
/// sides are not alike: the difference is 8.3 dB under the sum, from 500 Hz to 6 kHz
#[test]
fn it_is_wide_and_sums_to_mono() {
    let (mut worst, mut best) = (99.0f32, -99.0f32);
    let (mut side_sum, mut side_n) = (0.0f32, 0);
    for hz in TONES {
        let out = render(&[], Signal::nominal(hz), 4 * 48_000);
        let mid: Vec<f32> = out[0].iter().zip(&out[1]).map(|(a, b)| 0.5 * (a + b)).collect();
        let side: Vec<f32> = out[0].iter().zip(&out[1]).map(|(a, b)| 0.5 * (a - b)).collect();
        let sum = db(rms(&mid, 48_000) / (NOMINAL / 2f32.sqrt()));
        worst = worst.min(sum);
        best = best.max(sum);
        if (500.0..=6000.0).contains(&hz) {
            side_sum += db(rms(&side, 48_000) / rms(&mid, 48_000));
            side_n += 1;
        }
    }
    let side = side_sum / side_n as f32;
    assert!(worst > -1.8 && best < 1.4, "the sum against the dry: {worst} to {best} dB");
    assert!(side > -9.5, "the difference against the sum: {side} dB");
}

/// The ensemble's three lines spread less than the chorus's two (the difference is 12.3 dB under the sum), and the
/// sum is within 1.9 dB under the dry's
#[test]
fn the_ensemble_sums_to_mono_too() {
    let mut worst = 99.0f32;
    let mut side_sum = 0.0f32;
    let mut n = 0;
    for hz in [100.0, 160.0, 250.0, 500.0, 1200.0, 3000.0, 6000.0] {
        let out = render(&[("mode", 1.0)], Signal::nominal(hz), 4 * 48_000);
        let mid: Vec<f32> = out[0].iter().zip(&out[1]).map(|(a, b)| 0.5 * (a + b)).collect();
        let side: Vec<f32> = out[0].iter().zip(&out[1]).map(|(a, b)| 0.5 * (a - b)).collect();
        worst = worst.min(db(rms(&mid, 48_000) / (NOMINAL / 2f32.sqrt())));
        if hz >= 500.0 {
            side_sum += db(rms(&side, 48_000) / rms(&mid, 48_000));
            n += 1;
        }
    }
    assert!(worst > -2.3, "the sum against the dry: {worst} dB");
    assert!(side_sum / n as f32 > -13.5, "the difference against the sum: {} dB", side_sum / n as f32);
}

/// In chorus the two sides are swept in opposite directions: where a tone's level follows the delay (a small sweep),
/// the two sides' levels move against each other (their correlation is -0.99 at 700 Hz); with SPREAD at 0 the sides are
/// the same
#[test]
fn the_sides_are_swept_in_opposite_directions() {
    let env = |x: &[f32]| -> Vec<f32> { x[48_000..].chunks(480).map(|c| rms(c, 0)).collect() };
    let out = render(&[("depth", 8.0), ("rate", 1.0)], Signal::nominal(700.0), 5 * 48_000);
    let (a, b) = (env(&out[0]), env(&out[1]));
    let (ma, mb) = (mean(&a), mean(&b));
    let cov: f32 = a.iter().zip(&b).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let (va, vb): (f32, f32) = (a.iter().map(|x| (x - ma).powi(2)).sum(), b.iter().map(|y| (y - mb).powi(2)).sum());
    let r = cov / (va * vb).sqrt();
    assert!(r < -0.95, "correlation of the two sides' levels: {r}");
    // SPREAD 0: one wet mix on both sides
    let out = render(&[("spread", 0.0)], Signal::nominal(700.0), 48_000);
    let diff = out[0].iter().zip(&out[1]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(diff < 5e-4, "SPREAD at 0: the sides differ by {diff}"); // (by the hiss, which each side has of its own)
}

/// MANUAL is the delay: the group delay of the wet line (vibrato, nothing swept) is what the knob says, to within
/// 0.07 ms (the filters', the high-pass's and the stage's own delay are taken off the line)
#[test]
fn manual_is_the_delay() {
    for manual in [2.0f32, 3.0, 4.0, 7.0, 10.0] {
        let d = group_delay(&[("mode", 2.0), ("depth", 0.0), ("manual", f64::from(manual))]) * 1000.0;
        assert!((d - manual).abs() < 0.07, "MANUAL {manual} ms: {d} ms");
    }
}

/// DEPTH sets the sweep and RATE its speed: in vibrato (the wet alone, one line) the delay of a 600 Hz tone follows
/// the LFO, +-2.8 ms at 100 % (5.58 ms peak to peak, measured), half of it at 50 % (2.80 ms), nothing at 0; and
/// it turns 2 Hz of RATE into 15 zero crossings in 4 s (7.5 cycles), 0.8 Hz into 6 (3 cycles)
#[test]
fn depth_and_rate_set_the_sweep() {
    let sweep = |depth: f64, rate: f64| {
        let out = render(&[("mode", 2.0), ("depth", depth), ("rate", rate)], Signal::nominal(600.0), 5 * 48_000);
        let d = delays(&out[0], 600.0, 48_000);
        let (lo, hi) = d.iter().fold((9.0f32, -9.0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
        let m = mean(&d);
        let crossings = d.windows(2).filter(|w| (w[0] - m) * (w[1] - m) < 0.0).count();
        ((hi - lo) * 1000.0, crossings)
    };
    let (full, crossings) = sweep(100.0, 2.0);
    assert!((full - 2.0 * MAX_SWEEP * 1000.0).abs() < 0.2, "DEPTH 100 %: {full} ms peak to peak");
    assert!((14..=16).contains(&crossings), "2 Hz: {crossings} crossings in 4 s");
    let (half, crossings) = sweep(50.0, 0.8);
    assert!((half - MAX_SWEEP * 1000.0).abs() < 0.2, "DEPTH 50 %: {half} ms peak to peak");
    assert!((5..=7).contains(&crossings), "0.8 Hz: {crossings} crossings in 4 s");
    let (none, _) = sweep(0.0, 2.0);
    assert!(none < 0.05, "DEPTH 0: {none} ms");
}

/// A bucket brigade's band follows its clock, so the longer the delay the darker the unit: the wet line's gain at
/// 5 kHz and 8 kHz is -1.1 / -2.9 dB with MANUAL at 4 ms (the filters at their 11 kHz top, doubled by the
/// expander) and -12 / -38 dB at 10 ms (the filters at 5.1 kHz)
#[test]
fn a_longer_delay_is_a_darker_one() {
    let at = |manual: f64, hz: f32| gain_db(&[("mode", 2.0), ("depth", 0.0), ("manual", manual)], hz);
    let (a5, a8) = (at(4.0, 5000.0), at(4.0, 8000.0));
    let (b5, b8) = (at(10.0, 5000.0), at(10.0, 8000.0));
    assert!((-2.0..-0.5).contains(&a5) && (-4.0..-2.0).contains(&a8), "4 ms: {a5} {a8}");
    assert!((-14.0..-10.0).contains(&b5) && (-42.0..-34.0).contains(&b8), "10 ms: {b5} {b8}");
    // and at the shortest delays the band stays at its top: 2 ms and 4 ms are the same
    assert!((at(2.0, 8000.0) - a8).abs() < 0.1);
}

/// The line's character at 0 VU (the wet alone, nothing swept): the soft shoulder makes third harmonic, 0.64 %, the
/// second 0.004 %; at +12 dB 2.4 % third and the output 1.0 dB under what it would be, no hard edge; the line is 1.3 dB
/// under unity at 1 kHz
#[test]
fn the_line_has_a_soft_grit() {
    let out = render(&LINE, Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!((0.004..0.009).contains(&h3) && h2 < 0.001, "at 0 VU: {h2} {h3}");
    let gain = db(tone(&out[0], 1000.0, 48_000) / NOMINAL);
    assert!((-1.7..-0.9).contains(&gain), "gain {gain} dB");
    let hot = render(&LINE, Signal::at(1000.0, 12.0), 96_000);
    let (_, h3_hot) = harmonics(&hot[0], 1000.0, 48_000);
    assert!((0.018..0.032).contains(&h3_hot), "at +12 dB: {h3_hot}");
    let hot_gain = db(tone(&hot[0], 1000.0, 48_000) / (NOMINAL * 4.0));
    assert!(hot_gain < gain - 0.7 && hot_gain > gain - 1.6, "compression at +12 dB: {} dB", hot_gain - gain);
}

/// The line's noise breathes with the compander: under a tone of 0 VU the residue is -63.5 dBFS (the grit's
/// distortion among it), under -20 dB it is -76.7 and under -40 dB -85.6, and with nothing at the input the line is
/// shut and only the box's hiss, -92 dBFS, is left
#[test]
fn the_noise_breathes() {
    let residue = |level: f32| {
        let out = render(&LINE, Signal::at(1000.0, level), 96_000);
        residue_dbfs(&out[0], 1000.0, 48_000)
    };
    let (r0, r20, r40) = (residue(0.0), residue(-20.0), residue(-40.0));
    assert!((-66.0..-61.0).contains(&r0), "0 VU: {r0}");
    assert!((-79.0..-74.0).contains(&r20), "-20 dB: {r20}");
    assert!((-88.0..-83.0).contains(&r40), "-40 dB: {r40}");
    let floor = noise_dbfs(&[]);
    assert!((-93.5..-90.5).contains(&floor), "floor {floor} dBFS");
}

/// LEVEL at 0 leaves the dry alone: flat from 100 Hz to 15 kHz within 0.2 dB, the op-amp stages far under a tenth of a
/// percent at 0 VU
#[test]
fn with_no_level_it_is_a_wire() {
    for hz in [100.0, 1000.0, 5000.0, 15_000.0] {
        let g = gain_db(&[("level", 0.0)], hz);
        assert!(g.abs() < 0.2, "{hz} Hz: {g} dB");
    }
    // (the 20 Hz coupling capacitor is -0.66 dB at 50 Hz)
    assert!((-0.8..-0.5).contains(&gain_db(&[("level", 0.0)], 50.0)));
    let out = render(&[("level", 0.0)], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 0.001 && h3 < 0.001, "{h2} {h3}");
}

/// LEVEL is the wet's gain over a dry of unity: the tone's level at 100 Hz, under the wet's high-pass, does not move,
/// and a swept chorus at 100 % is louder than at 30 %
#[test]
fn level_brings_the_wet_in() {
    let low = |level: f64| gain_db(&[("level", level)], 100.0);
    assert!((low(100.0) - low(0.0)).abs() < 1.5, "100 Hz: {} / {}", low(0.0), low(100.0));
    let loud = |level: f64| {
        let out = render(&[("level", level)], Signal::nominal(2000.0), 3 * 48_000);
        rms(&out[0], 48_000)
    };
    assert!(loud(100.0) > loud(30.0) * 1.1);
}

/// Vibrato has no dry and takes no LEVEL: the pitch wobbles and nothing is added; a mono input gives the same on both
/// sides
#[test]
fn vibrato_is_wet_only() {
    let a = render(&[("mode", 2.0), ("level", 0.0)], Signal::nominal(500.0), 48_000);
    let b = render(&[("mode", 2.0), ("level", 100.0)], Signal::nominal(500.0), 48_000);
    assert_eq!(a, b);
    assert!(a[0].iter().zip(&a[1]).all(|(l, r)| (l - r).abs() < 5e-4));
    // the delay is there (a dry would give 0): at the start the line is empty (no dry in the first 3 ms)
    assert!(a[0][..90].iter().all(|v| v.abs() < NOMINAL * 0.05), "dry heard at the start");
}

/// A knob turned while a tone plays does not click: the delay glides over 30 ms, and the output's largest step
/// from one sample to the next is under twice what the steady tone has (a jump would be many times that). A change
/// of mode rebuilds the unit, which adopts the old one's lines and glides to the new mode: the same bound holds
#[test]
fn a_turned_knob_does_not_click() {
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let steady = |params: &[(&str, f64)]| step(&render(params, Signal::at(500.0, 0.0), 96_000)[0][30_000..]);
    let base = steady(&[]).max(steady(&[("mode", 2.0)]));
    for (key, value) in [("manual", 9.0), ("depth", 100.0), ("level", 0.0), ("spread", 0.0), ("manual", 2.0)] {
        let events = [change(&DESCRIPTOR, key, value, 48_000)];
        let out = render_with(2, &[], Signal::at(500.0, 0.0), 96_000, &events);
        let s = step(&out[0][40_000..]);
        assert!(s < base * 2.0, "{key} -> {value}: step {s} against {base}");
    }
    for (from, to) in [(0.0, 1.0), (0.0, 2.0), (1.0, 0.0), (1.0, 2.0), (2.0, 0.0), (2.0, 1.0)] {
        SIGNAL.with(|s| s.set(Signal::at(500.0, 0.0)));
        let (first, spec) = build(&[("mode", from)], 2);
        let mut bench = Bench::effect(first, spec, 2, 0, input);
        bench.render(48_000, 256, &[], false);
        let (second, _) = build(&[("mode", to)], 2);
        let (adopted, _old) = bench.replace(second, false);
        assert!(matches!(adopted, lm_render::Adopted::Yes), "{from} -> {to}");
        let out = bench.render(48_000, 256, &[], false);
        let s = step(&out[0]);
        assert!(s < base * 2.0, "mode {from} -> {to}: step {s} against {base}");
    }
}

/// At the extremes nothing breaks, on one channel or two: everything at its largest, a signal 20 dB over 0 VU; and
/// everything at its least
#[test]
fn it_holds_at_the_extremes() {
    for mode in [0.0, 1.0, 2.0] {
        let hi =
            [("rate", 10.0), ("depth", 100.0), ("mode", mode), ("level", 100.0), ("spread", 100.0), ("manual", 10.0)];
        let lo = [("rate", 0.1), ("depth", 0.0), ("mode", mode), ("level", 0.0), ("spread", 0.0), ("manual", 2.0)];
        let short = [("rate", 10.0), ("depth", 100.0), ("mode", mode), ("level", 100.0), ("manual", 2.0)];
        for channels in [1, 2] {
            for p in [&hi[..], &lo[..], &short[..]] {
                for signal in [Signal::at(100.0, 20.0), Signal::at(9000.0, 20.0), Signal::SILENCE] {
                    let out = render_ch(channels, p, signal, 48_000);
                    assert!(sane(&out), "mode {mode}, {channels} channels, {p:?}");
                }
            }
        }
    }
}
