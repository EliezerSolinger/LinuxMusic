//! Modulator Family: the contract; the A/B of each mode against its original (`tools/ladspa-ab`, the references in
//! `tests/data/modulatorfamily/ab/`, their commands in its README: swh's `ringmod_1188.so` for `lfo` and `external`,
//! cmt's `cmt.so` for `am`); and what the unit adds (audible at its defaults in every mode, the key, the carrier
//! offset, the note tuning, the follower). The inputs are made here; `LM_MOD_REFS_OUT=<dir>` writes them, one file per
//! case and side, with the renderer's command lines, for the references to be made again.
//!
//! The originals are mono: one instance per side. The references are therefore one renderer run per side, left and
//! right, each with that side's input (and key, for the two modes that take one).

lm_plugin::contract_tests!(lm_plugins_effects::modulator_family::DESCRIPTOR, "modulatorfamily");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, InputFn, Timed, note_off, note_on, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::modulator_family::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 4000 frames (83 ms) per side: the references stay small (16 KB a side, under 200 KB for the unit), and the carriers
/// of the cases at 37 Hz to 1 kHz run through their cycles
const FRAMES: usize = 4000;

/// A hash of (frame, side) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, side: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (side as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn sine_at(frame: u64, hz: f32, amp: f32, phase: f32) -> f32 {
    amp * (std::f32::consts::TAU * hz * frame as f32 / RATE as f32 + phase).sin()
}

/// A 50 ms noise burst at the start, then silence on the left; a sine on the right
fn burst_and_sine(frame: u64, side: usize, _rate: u32) -> f32 {
    if side == 0 { if frame < 1200 { 0.5 * noise(frame, 0) } else { 0.0 } } else { sine_at(frame, 1500.0, 0.5, 0.0) }
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case (the left a little louder)
fn sweep(frame: u64, side: usize, _rate: u32) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let total = FRAMES as f64 / f64::from(RATE);
    let phase = std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total));
    let gain = if side == 0 { 0.5 } else { 0.4 };
    (gain * phase.sin()) as f32
}

/// A sine of 1 kHz on the left, 1.5 kHz on the right
fn sine_pair(frame: u64, side: usize, _rate: u32) -> f32 {
    sine_at(frame, if side == 0 { 1000.0 } else { 1500.0 }, 0.5, 0.0)
}

/// Continuous noise near full scale (inside -1..1, as a modulator should be)
fn hot_noise(frame: u64, side: usize, _rate: u32) -> f32 {
    0.9 * noise(frame, side + 4)
}

/// A key of 180 Hz on the left and 240 Hz on the right
fn key_sines(frame: u64, side: usize, _rate: u32) -> f32 {
    sine_at(frame, if side == 0 { 180.0 } else { 240.0 }, 0.8, 0.3)
}

/// An am key over full scale (1.2 peak): the product is not limited
fn key_over_full(frame: u64, _side: usize, _rate: u32) -> f32 {
    sine_at(frame, 60.0, 1.2, 0.0)
}

fn ones(_frame: u64, _side: usize, _rate: u32) -> f32 {
    1.0
}

fn half(_frame: u64, _side: usize, _rate: u32) -> f32 {
    0.5
}

fn quiet(_frame: u64, _side: usize, _rate: u32) -> f32 {
    0.0005
}

fn loud(_frame: u64, _side: usize, _rate: u32) -> f32 {
    0.5
}

/// One A/B case: its input (and key), the port's settings (the state's keys, the fields by key), and the original's
/// (the library, the label, the ports by index, each given explicitly)
struct Case {
    name: &'static str,
    input: InputFn,
    key: Option<InputFn>,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    library: &'static str,
    label: &'static str,
    ladspa: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        name: "lfo_defaults",
        input: burst_and_sine,
        key: None,
        params: &[],
        fields: &[("mode", "lfo")],
        library: "ringmod_1188.so",
        label: "ringmod_1i1o1l",
        ladspa: &["0=2", "1=440", "2=1", "3=0", "4=0", "5=0"],
    },
    Case {
        name: "lfo_am_waves",
        input: sweep,
        key: None,
        params: &[
            ("depth", 1.0),
            ("freq", 37.0),
            ("sineLevel", 0.5),
            ("triLevel", 0.7),
            ("sawLevel", 0.3),
            ("squareLevel", -0.4),
        ],
        fields: &[("mode", "lfo")],
        library: "ringmod_1188.so",
        label: "ringmod_1i1o1l",
        ladspa: &["0=1", "1=37", "2=0.5", "3=0.7", "4=0.3", "5=-0.4"],
    },
    Case {
        name: "external_rm",
        input: sweep,
        key: Some(key_sines),
        params: &[("depth", 2.0)],
        fields: &[("mode", "external")],
        library: "ringmod_1188.so",
        label: "ringmod_2i1o",
        ladspa: &["0=2"],
    },
    Case {
        name: "external_am",
        input: sine_pair,
        key: Some(hot_noise),
        params: &[("depth", 1.0)],
        fields: &[("mode", "external")],
        library: "ringmod_1188.so",
        label: "ringmod_2i1o",
        ladspa: &["0=1"],
    },
    Case {
        name: "am_product",
        input: burst_and_sine,
        key: Some(key_over_full),
        params: &[("carrierOffset", 0.0), ("wet", 100.0)],
        fields: &[("mode", "am")],
        library: "cmt.so",
        label: "am",
        ladspa: &[],
    },
];

/// The port's output on `channels` channels over `input` (and the key, when given), with the settings and the events
fn render_with(
    params: &[(&str, f64)],
    fields: &[(&str, &str)],
    channels: u16,
    input: InputFn,
    key: Option<InputFn>,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (k, v) in fields {
        state = state.with(*k, Value::text(*v));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = match key {
        Some(key) => Bench::effect_keyed(processor, spec, usize::from(channels), 0, input, Some(key)),
        None => Bench::effect(processor, spec, usize::from(channels), 0, input),
    };
    bench.render(FRAMES, 256, events, false)
}

/// The port's output of a case: the two sides
fn port(case: &Case) -> Vec<Vec<f32>> {
    render_with(case.params, case.fields, 2, case.input, case.key, &[])
}

/// The input file of one side of a case: the signal, then the key when the case has one (the renderer's two inputs)
fn side_input(case: &Case, side: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 8);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, side, RATE).to_le_bytes());
        if let Some(key) = case.key {
            out.extend_from_slice(&key(frame, side, RATE).to_le_bytes());
        }
    }
    out
}

/// The renderer's command line for one side of a case (its output: `<case>-<side>.f32`)
fn command(case: &Case, side: &str) -> String {
    let mut line = format!(
        "render /Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/{} {} 48000 {}-{side}.in.f32 {}-{side}.f32",
        case.library, case.label, case.name, case.name
    );
    for arg in case.ladspa {
        line.push_str(&format!(" \"{arg}\""));
    }
    line
}

/// The originals' outputs of a case, per side (mono, as the renderer writes them)
fn reference(name: &str, side: &str) -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/modulatorfamily/ab").join(format!("{name}-{side}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every case, each side against its original: the largest difference, under 90 dB below the peak
#[test]
fn it_matches_the_originals_on_every_case() {
    for case in CASES {
        let ours = port(case);
        for (side, name) in [(0usize, "l"), (1, "r")] {
            let theirs = reference(case.name, name);
            assert_eq!(theirs.len(), FRAMES, "{}-{name}", case.name);
            let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.01, "{}-{name}: the reference is silent", case.name);
            let worst = ours[side].iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
            let residue = 20.0 * (worst / peak).max(1e-12).log10();
            println!("{}-{name}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
            assert!(residue < -90.0, "{}-{name}: residue {residue} dB", case.name);
        }
    }
}

/// Writes the inputs and the renderer's command lines (behind an env var, for the references to be made again)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_MOD_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        for (side, name) in [(0usize, "l"), (1, "r")] {
            fs::write(dir.join(format!("{}-{name}.in.f32", case.name)), side_input(case, side)).unwrap();
            commands.push_str(&command(case, name));
            commands.push('\n');
        }
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The peak of a side over frames (the whole run)
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// Every mode is heard at its defaults, with or without a key: the external and the am modes carry the built-in
/// carrier when nothing is routed to the key
#[test]
fn each_mode_is_audible_at_its_defaults() {
    for mode in ["lfo", "external", "am"] {
        let out = render_with(&[], &[("mode", mode)], 2, sine_pair, None, &[]);
        for side in &out {
            assert!(peak(side) > 0.1, "{mode} is silent at its defaults: {}", peak(side));
        }
    }
}

/// With nothing routed to the key, the two keyed modes are the built-in carrier: the same sound as `lfo` at the same
/// settings (the departure, stated in the header)
#[test]
fn without_a_key_the_carrier_is_the_built_in_one() {
    let lfo = render_with(&[("depth", 2.0)], &[("mode", "lfo")], 2, sine_pair, None, &[]);
    let external = render_with(&[("depth", 2.0)], &[("mode", "external")], 2, sine_pair, None, &[]);
    for side in 0..2 {
        let worst = lfo[side].iter().zip(&external[side]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(worst < 1e-6, "side {side}: {worst}");
    }
}

/// External ring modulation: the input times the key, exactly (a constant key of 0.5 halves a constant input)
#[test]
fn the_external_mode_multiplies_by_the_key() {
    let out = render_with(&[("depth", 2.0)], &[("mode", "external")], 2, ones, Some(half), &[]);
    for side in &out {
        let worst = side.iter().fold(0.0f32, |m, x| m.max((x - 0.5).abs()));
        assert!(worst < 1e-6, "{worst}");
    }
}

/// The carrier offset keeps the carrier: at 1 the key runs from 0 to 2 and the product is 1.5 for a key of 0.5; the
/// wet mix takes the product as a share of the dry input (0.5 of 1 at 0.5 wet with the key at 0.5: 0.75)
#[test]
fn the_am_offset_keeps_the_carrier_and_the_wet_mix_blends() {
    let offset = render_with(&[("carrierOffset", 1.0)], &[("mode", "am")], 2, ones, Some(half), &[]);
    let blend = render_with(&[("wet", 50.0)], &[("mode", "am")], 2, ones, Some(half), &[]);
    for side in 0..2 {
        assert!(offset[side].iter().all(|x| (x - 1.5).abs() < 1e-6), "offset");
        assert!(blend[side].iter().all(|x| (x - 0.75).abs() < 1e-6), "blend");
    }
}

/// The built-in carrier follows the last note held when the tuning is by note: the ring modulator of a sine carrier
/// crosses zero twice a cycle, so an octave up doubles the crossings. The note is held for the first half only
#[test]
fn the_carrier_takes_the_note_held() {
    let crossings = |x: &[f32]| x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
    // Over 2000 frames (41.7 ms): 880 Hz gives about 73 crossings, 440 Hz about 37
    let events = [note_on(0, 1, 81, 0.8), note_off((FRAMES / 2) as u64, 1, 81)];
    let held = render_with(&[("depth", 2.0)], &[("tuning", "note")], 2, ones, None, &events);
    let first = crossings(&held[0][..FRAMES / 2]);
    let second = crossings(&held[0][FRAMES / 2..]);
    assert!((first as i64 - 73).abs() <= 2, "held: {first} crossings");
    assert!((second as i64 - 37).abs() <= 2, "released: {second} crossings");
    // With no note, the knob's 440 Hz over the whole run (83 ms): about 73 crossings
    let free = render_with(&[("depth", 2.0)], &[("tuning", "note")], 2, ones, None, &[]);
    let knob = crossings(&free[0]);
    assert!((knob as i64 - 73).abs() <= 2, "no note: {knob} crossings");
}

/// The follower: a quiet input is passed with little modulation, a loud one with all of it (RM: the carrier alone)
#[test]
fn the_follower_lets_a_quiet_input_through_with_less_modulation() {
    let quiet_out = render_with(&[("depth", 2.0), ("follow", 100.0)], &[("mode", "lfo")], 2, quiet, None, &[]);
    let loud_out = render_with(&[("depth", 2.0), ("follow", 100.0)], &[("mode", "lfo")], 2, loud, None, &[]);
    assert!(peak(&quiet_out[0]) < 1e-4, "quiet: {}", peak(&quiet_out[0]));
    let tail = &loud_out[0][FRAMES / 2..];
    assert!(peak(tail) > 0.3, "loud: {}", peak(tail));
}

/// One tone, the same on both sides and on a mono channel
fn tone(frame: u64, _side: usize, _rate: u32) -> f32 {
    0.5 * sine_at(frame, 700.0, 1.0, 0.0)
}

/// The mono copy of each mode is the stereo unit on one signal: both sides alike, so the same wave
#[test]
fn the_mono_copy_of_every_mode_is_the_stereo_unit_on_one_signal() {
    for mode in ["lfo", "external", "am"] {
        let mono = render_with(&[], &[("mode", mode)], 1, tone, None, &[]);
        let stereo = render_with(&[], &[("mode", mode)], 2, tone, None, &[]);
        assert_eq!(mono.len(), 1);
        assert!(peak(&mono[0]) > 0.1, "{mode}: the mono copy is silent");
        for side in &stereo {
            let worst = mono[0].iter().zip(side).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(worst < 1e-6, "{mode}: mono against a side: {worst}");
        }
    }
}

/// The largest step between two frames of a side
fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
}

/// A control turned during a tone glides: the largest step after the turn stays within the tone's own steps (the
/// larger of the two settings held constant), where a jump in the gain would be a step of its own. The am mode with a
/// key of 1: the carrier offset and the wet mix move the gain between 1 and 2
#[test]
fn a_turned_control_glides_without_a_step() {
    let cases: [(&[(&str, f64)], &str, usize, f64, f64); 2] = [
        (&[("carrierOffset", 1.0)], "wet", 7, 100.0, 0.0),
        (&[("wet", 100.0)], "carrierOffset", 6, 0.0, 1.0),
    ];
    for (base, name, index, from, to) in cases {
        let with = |value: f64| {
            let mut params = base.to_vec();
            params.push((name, value));
            params
        };
        let own = [from, to]
            .iter()
            .map(|v| max_step(&render_with(&with(*v), &[("mode", "am")], 2, tone, Some(ones), &[])[0]))
            .fold(0.0f32, f32::max);
        let events = [Timed::new(2000, EventKind::Param { index: index as u32, value: to as f32 })];
        let swept = render_with(&with(from), &[("mode", "am")], 2, tone, Some(ones), &events);
        let worst = max_step(&swept[0]);
        assert!(worst < 1.1 * own, "{name}: a step of {worst} against the tone's own {own}");
    }
}
