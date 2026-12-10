//! The Bode frequency shifter: the contract, the A/B against the two swh originals (`bode_shifter_1431.so`
//! `bodeShifter` for the `shifter` mode, `bode_shifter_cv_1432.so` `bodeShifterCV` for the `cv` mode), and the
//! properties the originals do not have (the feedback's stability, the LFO, the sideband, the audible defaults).
//! The references are in `tests/data/bodeshifter/ab/`, their renderer command lines in its README. The inputs are made
//! here by the functions below; `LM_BODE_REFS_OUT=<dir>` writes them (and the commands) for the references to be made
//! again.

lm_plugin::contract_tests!(lm_plugins_effects::bode_shifter::DESCRIPTOR, "bodeshifter");

use std::f64::consts::TAU;
use std::fs;
use std::path::Path;

mod measure;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::bode_shifter::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.125 s: the references stay small (one or two columns of f32 per frame)
const FRAMES: usize = 6000;

/// A hash of (frame, channel) into -1..1, the same noise for the port and for the renderer's input file
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise near full scale
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// A sine at 1 kHz, half scale
fn tone(frame: u64, _ch: usize) -> f32 {
    0.5 * (TAU * 1000.0 * frame as f64 / f64::from(RATE)).sin() as f32
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case, half scale
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let total = FRAMES as f64 / f64::from(RATE);
    (0.5 * (TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total))).sin()) as f32
}

/// The CV of the `cv` cases: a ramp from 0 to 5 over the case
fn cv_ramp(frame: u64, _ch: usize) -> f32 {
    5.0 * frame as f32 / FRAMES as f32
}

/// The CV of the second `cv` case: a wobble of 3 Hz between 0 and 5
fn cv_wobble(frame: u64, _ch: usize) -> f32 {
    2.5 + 2.5 * (TAU * 3.0 * frame as f64 / f64::from(RATE)).sin() as f32
}

/// One A/B case. Its input is one column (the `shifter` mode) or two (input, CV, the `cv` mode); the port is set to
/// `params` and `mode` and the renderer to `ladspa` (its control names, values), and `column` of the renderer's output
/// is the reference (the up sideband is column 1 of `shifter`, the down column 0; the `cv` mode's mix out is column 2).
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    cv: Option<fn(u64, usize) -> f32>,
    mode: &'static str,
    params: &'static [(&'static str, f64)],
    ladspa: &'static str,
    column: usize,
}

const CASES: &[Case] = &[
    Case {
        name: "shifter_up",
        input: sweep,
        cv: None,
        mode: "shifter",
        params: &[("shift", 100.0), ("mix", -1.0)],
        ladspa: "\"Frequency shift=100\"",
        column: 1,
    },
    Case {
        name: "shifter_down_hot",
        input: hot,
        cv: None,
        mode: "shifter",
        params: &[("shift", 440.0), ("mix", 1.0)],
        ladspa: "\"Frequency shift=440\"",
        column: 0,
    },
    Case {
        name: "cv_ramp_up",
        input: tone,
        cv: Some(cv_ramp),
        mode: "cv",
        params: &[("shift", 100.0), ("mix", -1.0), ("cvAtten", 1.0)],
        ladspa: "\"Base shift=100\" \"Mix (-1=down, +1=up)=-1\" \"CV Attenuation=1\"",
        column: 2,
    },
    Case {
        name: "cv_wobble_down",
        input: hot,
        cv: Some(cv_wobble),
        mode: "cv",
        params: &[("shift", 200.0), ("mix", 1.0), ("cvAtten", 0.5)],
        ladspa: "\"Base shift=200\" \"Mix (-1=down, +1=up)=1\" \"CV Attenuation=0.5\"",
        column: 2,
    },
];

/// The input of a case as the renderer reads it: its columns interleaved (input, then CV), f32 little-endian
fn input_bytes(case: &Case) -> Vec<u8> {
    let cols = if case.cv.is_some() { 2 } else { 1 };
    let mut out = Vec::with_capacity(FRAMES * cols * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, 0).to_le_bytes());
        if let Some(cv) = case.cv {
            out.extend_from_slice(&cv(frame, 0).to_le_bytes());
        }
    }
    out
}

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(tone);
    static KEY: std::cell::Cell<Option<fn(u64, usize) -> f32>> = const { std::cell::Cell::new(None) };
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

fn key_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    KEY.with(|k| k.get()).map_or(0.0, |f| f(frame, ch))
}

/// The port's output on both sides (the same signal on each), over `frames` frames: the input, the CV (when the
/// case has one, routed to the key), the mode and the settings
fn render(
    mode: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    cv: Option<fn(u64, usize) -> f32>,
    frames: usize,
) -> Vec<Vec<f32>> {
    render_events(mode, params, input, cv, &[], frames)
}

/// [`render`] with parameters changing while it plays (`events`, the bench's time line)
fn render_events(
    mode: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    cv: Option<fn(u64, usize) -> f32>,
    events: &[Timed],
    frames: usize,
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    KEY.with(|k| k.set(cv));
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, input_fn, cv.map(|_| key_fn as fn(u64, usize, u32) -> f32));
    bench.render(frames, 256, events, false)
}

fn port(case: &Case) -> Vec<f32> {
    render(case.mode, case.params, case.input, case.cv, FRAMES).swap_remove(0)
}

/// The renderer's output of a case: the column of its reference, from the file (interleaved, `cols` per frame)
fn reference(case: &Case) -> Vec<f32> {
    let cols = if case.mode == "cv" { 3 } else { 2 };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bodeshifter/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    floats.chunks_exact(cols).map(|frame| frame[case.column]).collect()
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_the_swh_originals_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case);
        assert_eq!(ours.len(), theirs.len(), "{}", case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        // the latency the original reports (99 samples) is the same in both: compare the frames as they are
        let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        let bar = if case.mode == "cv" { -80.0 } else { -90.0 };
        assert!(residue < bar, "{}: residue {residue} dB (bar {bar})", case.name);
        // every 256-frame block of the level: within 0.01 dB of the reference (the cv residue is operation order)
        for (b, (ob, rb)) in ours.chunks(256).zip(theirs.chunks(256)).enumerate() {
            let (eo, er) = (rms(ob), rms(rb));
            let d = 20.0 * (eo / er).log10();
            assert!(d.abs() < 0.01, "{}: block {b} level {d:.4} dB off", case.name);
        }
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_BODE_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let (so, label) = if case.mode == "cv" {
            ("bode_shifter_cv_1432.so", "bodeShifterCV")
        } else {
            ("bode_shifter_1431.so", "bodeShifter")
        };
        commands.push_str(&format!(
            "render <build>/plugins/ladspa/{so} {label} 48000 {name}.in.f32 {name}.f32 {settings}\n",
            name = case.name,
            settings = case.ladspa,
        ));
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The level of a signal over its frames (rms)
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// The amplitude of a sine of `hz` in `x` (a single-bin DFT over the whole piece)
fn amplitude_at(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let ph = TAU * hz * i as f64 / f64::from(RATE);
        re += f64::from(*v) * ph.cos();
        im += f64::from(*v) * ph.sin();
    }
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}

/// The sideband: a steady tone at 1 kHz shifted up by 100 Hz comes out at 1100 Hz, and nothing at 900 Hz is left
/// over (the other sideband is cancelled), to 40 dB on the steady part
#[test]
fn a_tone_shifted_up_is_one_sideband() {
    let out = render("shifter", &[("shift", 100.0), ("mix", -1.0)], tone, None, 24_000).swap_remove(0);
    let steady = &out[8000..];
    let up = amplitude_at(steady, 1100.0);
    let down = amplitude_at(steady, 900.0);
    assert!(up > 0.1, "the up sideband is at {up}");
    assert!(20.0 * (down / up).log10() < -40.0, "the other sideband is {} dB", 20.0 * (down / up).log10());
}

/// The defaults are audible in both modes (the shift at 100 Hz, the CV unpatched in the `cv` mode)
#[test]
fn the_defaults_are_audible_in_each_mode() {
    let shifter = render("shifter", &[], sweep, None, FRAMES).swap_remove(0);
    assert!(rms(&shifter) > 0.05, "shifter defaults: rms {}", rms(&shifter));
    let cv = render("cv", &[], tone, None, FRAMES).swap_remove(0);
    assert!(rms(&cv) > 0.05, "cv defaults: rms {}", rms(&cv));
}

/// The feedback at its top: the barberpole loop stays bounded (a pass halves the sideband), with noise through it
#[test]
fn the_feedback_at_its_top_stays_bounded() {
    let out = render("shifter", &[("shift", 300.0), ("feedback", 1.0), ("mix", -1.0)], hot, None, 48_000);
    let peak = out[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak.is_finite() && peak < 1.5, "the feedback loop peaked at {peak}");
}

/// The feedback is a loop: with it on, the output differs from the plain shift (it is not inert)
#[test]
fn the_feedback_changes_the_sound() {
    let plain = render("shifter", &[("shift", 300.0), ("mix", -1.0)], tone, None, FRAMES).swap_remove(0);
    let looped = render("shifter", &[("shift", 300.0), ("mix", -1.0), ("feedback", 0.7)], tone, None, FRAMES).swap_remove(0);
    let diff = plain.iter().zip(&looped).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(diff > 0.05, "the feedback changed nothing: {diff}");
}

/// The LFO moves the shift: with it on the output is not the steady shift's
#[test]
fn the_lfo_moves_the_shift() {
    let steady = render("shifter", &[("shift", 300.0), ("mix", -1.0)], tone, None, FRAMES).swap_remove(0);
    let moved = render(
        "shifter",
        &[("shift", 300.0), ("mix", -1.0), ("lfoAmount", 200.0), ("lfoRate", 4.0)],
        tone,
        None,
        FRAMES,
    )
    .swap_remove(0);
    let diff = steady.iter().zip(&moved).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(diff > 0.05, "the LFO changed nothing: {diff}");
}

/// The latency the originals report (99 samples), in the descriptor's state
#[test]
fn the_latency_is_the_originals() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object()).with("mode", Value::text("shifter"));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    assert_eq!(processor.latency(), 99);
}


/// The largest step between two samples of `x` over `range`
fn largest_step(x: &[f32], range: std::ops::Range<usize>) -> f32 {
    x[range.clone()].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// A constant CV of 2 (the CV cases of the sweep)
fn cv_two(_frame: u64, _ch: usize) -> f32 {
    2.0
}

/// Every continuous control moved in the middle of a steady tone (at frame 24000) makes no step larger than the tone's
/// own: the largest step across the move is within 10 % of the largest step of the steady tone before it. The crate's
/// rule is that every continuous control glides; the A/B cases hold their controls, so they do not see this
#[test]
fn a_control_swept_during_a_tone_does_not_step() {
    // (mode, the settings before the move, the control, its value after the move, the CV input, the frame of the move)
    let cases: [(&str, &[(&str, f64)], &str, f32, Option<fn(u64, usize) -> f32>); 7] = [
        ("shifter", &[("shift", 300.0), ("mix", -1.0)], "mix", 1.0, None),
        ("shifter", &[("shift", 300.0), ("mix", -1.0)], "feedback", 0.7, None),
        ("shifter", &[("shift", 300.0), ("mix", -1.0)], "lfoAmount", 200.0, None),
        ("shifter", &[("shift", 300.0), ("mix", -1.0), ("lfoAmount", 200.0), ("lfoRate", 0.5)], "lfoRate", 4.0, None),
        ("cv", &[("shift", 100.0), ("mix", -1.0), ("cvAtten", 0.5)], "cvAtten", 1.0, Some(cv_two)),
        ("cv", &[("shift", 100.0), ("mix", -1.0), ("cvAtten", 0.5)], "shift", 400.0, Some(cv_two)),
        ("cv", &[("shift", 100.0), ("mix", -1.0), ("cvAtten", 0.5)], "mix", 1.0, Some(cv_two)),
    ];
    let at = 24_000u64;
    for (mode, params, key, to, cv) in cases {
        let events = [measure::change(&DESCRIPTOR, key, to, at)];
        let out = render_events(mode, params, tone, cv, &events, 60_000).swap_remove(0);
        // the tone's own step: at the level before the move, or after it (a feedback raises the level it comes out at)
        let own = largest_step(&out, 8_000..23_000).max(largest_step(&out, 45_000..55_000));
        let across = largest_step(&out, 23_000..30_000);
        assert!(own > 0.0, "{mode} {key}: the steady tone is silent");
        assert!(across <= own * 1.1, "{mode} {key}: a step of {across} across the move, the tone's own is {own}");
    }
}

/// The latency the port reports is where its click comes out: an impulse at frame 1000, with the shift at zero and
/// the mix at the middle, is heard at 1000 plus the reported latency (the delayed input at half level)
#[test]
fn the_reported_latency_is_where_a_click_comes_out() {
    fn impulse(frame: u64, _ch: usize) -> f32 {
        if frame == 1000 { 1.0 } else { 0.0 }
    }
    let out = render("shifter", &[("shift", 0.0), ("mix", 0.0)], impulse, None, 2000).swap_remove(0);
    let (at, _) = out
        .iter()
        .enumerate()
        .fold((0usize, 0.0f32), |best, (i, v)| if v.abs() > best.1 { (i, v.abs()) } else { best });
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object()).with("mode", Value::text("shifter"));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let reported = registry.build(DESCRIPTOR.id, &state, &cx).unwrap().latency() as usize;
    assert_eq!(at, 1000 + reported, "the click came out at {at}, the latency reports {reported}");
}

/// A non-finite sample on the input or on the CV is taken as silence: with the feedback on, a NaN on the input would
/// otherwise stay in the loop, and a NaN CV would hold the oscillator's phase, both until the next reset
#[test]
fn a_non_finite_sample_does_not_stay() {
    fn nan_input(frame: u64, ch: usize) -> f32 {
        if frame == 100 { f32::NAN } else { tone(frame, ch) }
    }
    fn nan_cv(frame: u64, _ch: usize) -> f32 {
        if frame == 100 { f32::NAN } else { 2.0 }
    }
    let looped = render("shifter", &[("shift", 300.0), ("feedback", 0.7), ("mix", -1.0)], nan_input, None, 4000);
    assert!(looped[0].iter().all(|x| x.is_finite()), "the feedback kept a NaN");
    assert!(rms(&looped[0][3000..]) > 0.05, "the loop went silent");
    let cv = render("cv", &[("shift", 100.0), ("mix", -1.0)], tone, Some(nan_cv), 4000);
    assert!(cv[0].iter().all(|x| x.is_finite()), "the CV's NaN held the oscillator");
    assert!(rms(&cv[0][3000..]) > 0.05, "the CV's NaN silenced the shift");
}
