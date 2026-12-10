//! CAPS loudspeaker cabinets against the originals: the port renders each case of `CASES` and the reference (CAPS's own
//! C++, run by `tools/ladspa-ab/render` from the compiled caps library) is in `tests/data/caps/cab/`, its command lines
//! in the README there. The residue must be at least 90 dB under the reference's peak, on every case, for a mono
//! channel and for the left side of a stereo channel. Every speaker of both designs is a case, CabinetII's four tables
//! (44.1, 48, 88.2 and 96 kHz) are each one, and the gain knob has its own.
//!
//! `LM_CAPS_REFS_OUT=<dir>` writes the inputs and the renderer's command lines (`commands.txt`) for the references to be
//! made again: `LM_CAPS_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test caps_cab write_references_inputs`.

lm_plugin::contract_tests!(lm_plugins_effects::caps_cab::DESCRIPTOR, "capscab");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::caps_cab::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

/// 0.1 s: the references stay small
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, seed: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise at half scale
fn hiss(frame: u64) -> f32 {
    0.5 * noise(frame, 1)
}

/// A sweep from 20 Hz to 20 kHz over the piece
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / 48_000.0;
    let duration = FRAMES as f64 / 48_000.0;
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// The speakers by the original's `model` index, as the unit's choice keys
const SPEAKERS: [&str; 8] =
    ["none", "unmatchedOffAxis", "unmatchedOnAxis", "supertramp", "littleWing68", "martial", "mesa", "proJr"];

/// One A/B case: the original's label, its `model` and `gain (dB)` ports, the rate and the input
struct Case {
    name: &'static str,
    label: &'static str,
    model: usize,
    gain: f64,
    rate: u32,
    input: fn(u64) -> f32,
}

const fn case(
    name: &'static str,
    label: &'static str,
    model: usize,
    gain: f64,
    rate: u32,
    input: fn(u64) -> f32,
) -> Case {
    Case { name, label, model, gain, rate, input }
}

const CASES: &[Case] = &[
    case("cab1_none", "CabinetI", 0, 0.0, 44_100, hiss),
    case("cab1_off_axis", "CabinetI", 1, 0.0, 44_100, hiss),
    case("cab1_on_axis", "CabinetI", 2, 0.0, 44_100, sweep),
    case("cab1_supertramp", "CabinetI", 3, 0.0, 44_100, hiss),
    case("cab1_little_wing", "CabinetI", 4, 6.0, 44_100, hiss),
    case("cab1_martial", "CabinetI", 5, -6.0, 44_100, sweep),
    case("cab1_clamped", "CabinetI", 7, 0.0, 44_100, hiss),
    case("cab2_none", "CabinetII", 0, 0.0, 48_000, hiss),
    case("cab2_off_axis", "CabinetII", 1, 0.0, 48_000, hiss),
    case("cab2_on_axis", "CabinetII", 2, 0.0, 48_000, sweep),
    case("cab2_supertramp", "CabinetII", 3, 0.0, 48_000, hiss),
    case("cab2_little_wing", "CabinetII", 4, 12.0, 48_000, hiss),
    case("cab2_martial", "CabinetII", 5, 0.0, 48_000, sweep),
    case("cab2_mesa", "CabinetII", 6, -12.0, 48_000, hiss),
    case("cab2_pro_jr", "CabinetII", 7, 0.0, 48_000, hiss),
    case("cab2_44100", "CabinetII", 3, 0.0, 44_100, hiss),
    case("cab2_88200", "CabinetII", 5, 3.0, 88_200, hiss),
    case("cab2_96000", "CabinetII", 6, 0.0, 96_000, sweep),
];

thread_local! {
    /// The case's signal for the bench's input (a plain function, as the bench takes it)
    static INPUT: std::cell::Cell<fn(u64) -> f32> = std::cell::Cell::new(hiss);
}

/// The input as the renderer reads it: little-endian f32, one channel
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64).flat_map(|f| (case.input)(f).to_le_bytes()).collect()
}

/// The port's output over the case's input, on `channels` channels (1: a mono channel; 2: the case's signal on the left
/// and noise on the right), with the case's controls
fn port(case: &Case, channels: u16) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object()
        .with(PARAMS_KEY, Value::empty_object().with("gain", Value::real(case.gain).unwrap()))
        .with("design", Value::text(if case.label == "CabinetI" { "cabinetI" } else { "cabinetII" }))
        .with("speaker", Value::text(SPEAKERS[case.model]));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, case.rate);
    let spec = ProcessSpec { sample_rate: case.rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, |f, c, _| {
        if c == 0 { INPUT.with(|i| i.get())(f) } else { hiss(f + 7) }
    });
    bench.render(FRAMES, 256, &[], false)
}

/// The references, read as the renderer wrote them: little-endian f32, one channel
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/caps/cab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The residue of `ours` against `theirs`: the largest difference, in dB under the reference's peak
fn residue(name: &str, ours: &[f32], theirs: &[f32]) -> f64 {
    assert_eq!(ours.len(), theirs.len(), "{name}");
    let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.001, "{name}: the reference is silent");
    let worst = ours.iter().zip(theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    let db = 20.0 * f64::from(worst / peak).max(1e-12).log10();
    println!("{name}: residue {db:.1} dB (peak {peak:.4}, worst {worst:.3e})");
    db
}

/// The A/B of every case, on a mono channel and on the left side of a stereo channel: under 90 dB below the reference
#[test]
fn it_matches_caps_on_every_case() {
    for case in CASES {
        let theirs = reference(case.name);
        assert_eq!(theirs.len(), FRAMES, "{}: the reference's length", case.name);
        let mono = port(case, 1);
        let db = residue(&format!("{} (mono)", case.name), &mono[0], &theirs);
        assert!(db < -FLOOR_DB, "{}: mono residue {db} dB", case.name);
        let stereo = port(case, 2);
        let db = residue(&format!("{} (stereo, left)", case.name), &stereo[0], &theirs);
        assert!(db < -FLOOR_DB, "{}: stereo residue {db} dB", case.name);
    }
}

/// The unit is audible at its defaults: the default speaker colours the noise (the output is not the input)
#[test]
fn it_is_audible_at_its_defaults() {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, 48_000);
    let spec = ProcessSpec { sample_rate: 48_000, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 1, 0, |f, _, _| hiss(f));
    let out = bench.render(FRAMES, 256, &[], false);
    let (mut d2, mut e) = (0.0f64, 0.0f64);
    for (f, y) in out[0].iter().enumerate() {
        let x = hiss(f as u64);
        d2 += f64::from((y - x) * (y - x));
        e += f64::from(x * x);
    }
    assert!(e > 0.0 && d2 / e > 0.05, "the default cabinet changes the signal: {}", d2 / e);
}

/// No click on a gain move: the gain swept from one end of its range to the other, and back, during a tone, gives no
/// sample step bigger than the largest step the output makes before or after the move
#[test]
fn no_gain_click() {
    let d = &DESCRIPTOR;
    let index = d.schema().params.iter().position(|p| p.key == "gain").unwrap() as u32;
    let tone = |f: u64, _: usize, _: u32| 0.5 * (std::f64::consts::TAU * 1000.0 * f as f64 / 48_000.0).sin() as f32;
    for (from, to) in [(-24.0f32, 24.0f32), (24.0, -24.0)] {
        let registry = Registry::new(&[d]).unwrap();
        let state = Value::empty_object()
            .with(PARAMS_KEY, Value::empty_object().with("gain", Value::real(f64::from(from)).unwrap()));
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, 48_000);
        let spec = ProcessSpec { sample_rate: 48_000, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        let events = [Timed::new(48_000, EventKind::Param { index, value: to })];
        let mut bench = Bench::effect(processor, spec, 1, 0, tone);
        let out = bench.render(96_000, 256, &events, false);
        let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let (before, after, at) = (step(40_000, 47_990), step(80_000, 95_990), step(48_000, 52_000));
        let allowed = before.max(after) * 4.0 + 1e-4;
        println!("gain {from} -> {to}: step {at} against the signal's own {before} / {after}");
        assert!(at <= allowed, "gain {from} -> {to}: step {at}, signal's own {before} / {after}");
    }
}

/// The unit's processor at a rate and voicing, at 0 dB, mono
fn speaker_at(rate: u32, design: &str, speaker: &str) -> (Box<dyn lm_render::Processor>, ProcessSpec) {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object()
        .with("design", Value::text(design))
        .with("speaker", Value::text(speaker));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    (registry.build(d.id, &state, &cx).unwrap(), spec)
}

/// The frames of an impulse response: 250 ms at the rate, so every rate sees the same span of the response
fn response_frames(rate: u32) -> usize {
    (f64::from(rate) * 0.25) as usize
}

/// A unit's impulse response
fn impulse_response(rate: u32, design: &str, speaker: &str) -> Vec<f32> {
    fn impulse(f: u64, _: usize, _: u32) -> f32 {
        if f == 0 { 1.0 } else { 0.0 }
    }
    let (p, spec) = speaker_at(rate, design, speaker);
    let mut bench = Bench::effect(p, spec, 1, 0, impulse);
    bench.render(response_frames(rate), 256, &[], false).remove(0)
}

/// The magnitude of a response at a frequency (dB), by the transform of the impulse response
fn magnitude_db(h: &[f32], rate: f64, hz: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, x) in h.iter().enumerate() {
        let phase = std::f64::consts::TAU * hz * n as f64 / rate;
        re += f64::from(*x) * phase.cos();
        im -= f64::from(*x) * phase.sin();
    }
    20.0 * (re * re + im * im).sqrt().max(1e-30).log10()
}

/// CabinetI off 44.1 kHz: the speaker's response in Hz against the original's at 44.1 kHz, up to 16 kHz: within 1 dB at
/// 48 kHz (its own fit), and at 88.2 and 176.4 kHz (the original taps on the decimated signal) and at 96 and 192 kHz (the
/// 48 kHz fit on the decimated signal)
#[test]
fn cabinet_i_keeps_its_response_in_hz_at_other_rates() {
    let origin = impulse_response(44_100, "cabinetI", "martial");
    for rate in [48_000u32, 88_200, 96_000, 176_400, 192_000] {
        let bound = 1.0;
        let h = impulse_response(rate, "cabinetI", "martial");
        let mut worst = (0.0f64, 0.0f64);
        for hz in (100..=16_000).step_by(100) {
            let hz = f64::from(hz);
            let diff = (magnitude_db(&h, f64::from(rate), hz) - magnitude_db(&origin, 44_100.0, hz)).abs();
            if diff > worst.0 {
                worst = (diff, hz);
            }
        }
        println!("CabinetI martial at {rate} Hz: worst difference {:.3} dB at {:.0} Hz", worst.0, worst.1);
        assert!(worst.0 <= bound, "{rate} Hz: {:.3} dB off at {:.0} Hz (bound {bound})", worst.0, worst.1);
    }
}

/// A change of speaker while a tone sounds crossfades: no step beyond the tone's own, and a change during the fade
/// (the latest one waits for it) is no click either
#[test]
fn a_change_of_speaker_does_not_click() {
    fn tone(f: u64, _: usize, _: u32) -> f32 {
        0.5 * (std::f64::consts::TAU * 1000.0 * f as f64 / 48_000.0).sin() as f32
    }
    let (first, spec) = speaker_at(48_000, "cabinetI", "supertramp");
    let mut bench = Bench::effect(first, spec, 1, 0, tone);
    let mut out = bench.render(48_000, 256, &[], false);
    let (second, _) = speaker_at(48_000, "cabinetI", "littleWing68");
    let (adopted, _) = bench.replace(second, false);
    assert_eq!(adopted, lm_render::Adopted::Yes, "a change of speaker adopts the sound it replaces");
    out[0].extend_from_slice(&bench.render(12_000, 256, &[], false)[0]);
    let (third, _) = speaker_at(48_000, "cabinetI", "mesa");
    let (adopted, _) = bench.replace(third, false);
    assert_eq!(adopted, lm_render::Adopted::Yes);
    out[0].extend_from_slice(&bench.render(48_000, 256, &[], false)[0]);
    let step = |x: usize, y: usize| out[0][x..y].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (before, after, at) = (step(40_000, 47_990), step(90_000, 95_990), step(47_990, 60_000));
    println!("speaker change: step {at} against the tone's own {before} / {after}");
    assert!(at <= before.max(after) * 2.5 + 1e-4, "step {at} against {before} / {after}");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CAPS_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        commands.push_str(&format!(
            "render <caps.so> {} {} {name}.in.f32 {name}.f32 \"model={}\" \"gain (dB)={}\"\n",
            case.label,
            case.rate,
            case.model,
            case.gain,
            name = case.name
        ));
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The latency reported is where a click comes out: through the identity speaker ("none", the taps are the identity) a
/// click at the host's rate comes out at the sample `latency()` says, at 88.2, 96, 176.4 and 192 kHz (and none at 48)
#[test]
fn the_latency_is_where_a_click_comes_out() {
    fn click(f: u64, _: usize, _: u32) -> f32 {
        if f == 0 { 1.0 } else { 0.0 }
    }
    for rate in [48_000u32, 88_200, 96_000, 176_400, 192_000] {
        let (p, spec) = speaker_at(rate, "cabinetI", "none");
        let reported = p.latency();
        let mut bench = Bench::effect(p, spec, 1, 0, click);
        let out = bench.render(4096, 256, &[], false).remove(0);
        let (peak, _) = out.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap();
        assert_eq!(peak as u32, reported, "{rate} Hz: the click comes out at {peak}, the latency is {reported}");
    }
}
