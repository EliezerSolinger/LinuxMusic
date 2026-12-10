//! Room Reverbs against the originals: each case renders the port and the reference (the C and C++ run by
//! `tools/ladspa-ab/render` from the compiled LADSPA libraries: gverb_1216.so, caps.so, tap_reverb.so), the references in
//! `tests/data/roomreverbs/`, see its README.
//!
//! GVerb and JVRev: the residue at least 90 dB under the reference's peak. TAP: its references are built with
//! `-ffast-math`, which reassociates and fuses the float sums of its filters differently at each call site (the source
//! built with the same flags is bit-identical to the shipped library; without them it is not), so the port drifts from
//! them by integer LSBs that the feedback carries. The test asserts for TAP a residue at least `TAP_FLOOR_DB` under the
//! peak, and that the energy of every 256-frame block agrees within `TAP_ENERGY_DB`.
//!
//! The mono algorithms (GVerb, JVRev) take one signal: the port gets it on both sides (its input is their mean), the
//! reference file is the one signal. TAP takes two.
//!
//! To write the input files and the renderer's command lines (for the README): `ROOM_REVERBS_WRITE=<dir> cargo test
//! ... --test room_reverbs write_inputs -- --ignored`, which writes `<case>.in.f32` and `commands.txt` in <dir>.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

use lm_plugins_effects::room_reverbs::{DESCRIPTOR, ROOM_KEYS};

lm_plugin::contract_tests!(lm_plugins_effects::room_reverbs::DESCRIPTOR, "roomreverbs");

const RATE: u32 = 48_000;
/// The residue's floor, dB under the reference's peak (GVerb and JVRev)
const FLOOR_DB: f64 = 90.0;
/// TAP's residue floor and block energy tolerance (see the header)
const TAP_FLOOR_DB: f64 = 60.0;
const TAP_ENERGY_DB: f64 = 0.1;

/// The test signals: fixed-seed noise, a burst, a sine, a burst on the left with a sine on the right
#[derive(Clone, Copy, Debug)]
enum Input {
    Burst,
    Hot,
    Sine,
    Mixed,
}

/// A case: its algorithm, its room (TAP), its input, whether the algorithm is mono, its length (the references stay
/// short: 300 KB a unit in all), and the parameters that differ from the defaults (the state's keys, in their units)
struct Case {
    name: &'static str,
    algorithm: &'static str,
    room: &'static str,
    input: Input,
    mono: bool,
    frames: usize,
    params: &'static [(&'static str, f64)],
}

const CASES: [Case; 7] = [
    Case {
        name: "gverb_defaults",
        algorithm: "gverb",
        room: "afterBurn",
        input: Input::Burst,
        mono: true,
        frames: 4800,
        params: &[],
    },
    Case {
        name: "gverb_small_hot",
        algorithm: "gverb",
        room: "afterBurn",
        input: Input::Hot,
        mono: true,
        frames: 4800,
        params: &[
            ("gvRoomSize", 12.0),
            ("gvRevTime", 1.2),
            ("gvDamping", 0.3),
            ("gvBandwidth", 0.4),
            ("gvDry", -20.0),
            ("gvEarly", -6.0),
            ("gvTail", -9.0),
        ],
    },
    Case {
        name: "jvrev_defaults",
        algorithm: "jvrev",
        room: "afterBurn",
        input: Input::Burst,
        mono: true,
        frames: 4800,
        params: &[],
    },
    Case {
        name: "jvrev_long_sine",
        algorithm: "jvrev",
        room: "afterBurn",
        input: Input::Sine,
        mono: true,
        frames: 4800,
        params: &[("jvT60", 4.0), ("jvBlend", 0.25)],
    },
    Case {
        name: "tap_room00_defaults",
        algorithm: "tap",
        room: "afterBurn",
        input: Input::Burst,
        mono: false,
        frames: 4800,
        params: &[],
    },
    Case {
        name: "tap_room42_mixed",
        algorithm: "tap",
        room: "warehouseHd",
        input: Input::Mixed,
        mono: false,
        frames: 4800,
        params: &[("tapStereo", 0.0), ("tapAllpasses", 0.0)],
    },
    Case {
        name: "tap_room22_hot",
        algorithm: "tap",
        room: "pulseChamberReverse",
        input: Input::Hot,
        mono: false,
        frames: 4800,
        params: &[("tapDecay", 4000.0), ("tapDry", -6.0), ("tapWet", 3.0)],
    },
];

/// The defaults of each algorithm's parameters (the schema's), for the renderer's command lines
const GVERB_DEFAULTS: [(&str, f64); 7] = [
    ("gvRoomSize", 75.75),
    ("gvRevTime", 7.575),
    ("gvDamping", 0.5),
    ("gvBandwidth", 0.75),
    ("gvDry", -70.0),
    ("gvEarly", 0.0),
    ("gvTail", -17.5),
];
const JVREV_DEFAULTS: [(&str, f64); 2] = [("jvT60", 2.3), ("jvBlend", 0.07)];
const TAP_DEFAULTS: [(&str, f64); 7] = [
    ("tapDecay", 2500.0),
    ("tapDry", 0.0),
    ("tapWet", 0.0),
    ("tapCombs", 1.0),
    ("tapAllpasses", 1.0),
    ("tapBandpass", 1.0),
    ("tapStereo", 1.0),
];

/// Fixed-seed noise in [-1, 1)
struct Xorshift(u32);

impl Xorshift {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / 2_147_483_648.0 - 1.0
    }
}

/// The input of a case, stereo (the mono cases use the left side), `frames` frames: the same on every run
fn make_input(input: Input, frames: usize) -> Vec<[f32; 2]> {
    let mut noise = (Xorshift(0x2468_ACE1), Xorshift(0x1357_9BDF));
    (0..frames)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let sine = |hz: f32, phase: f32| 0.5 * (std::f32::consts::TAU * hz * t + phase).sin();
            match input {
                // a 50 ms burst at the start, then silence: the reflections show
                Input::Burst => {
                    let b = if n < 2400 { 0.5 * noise.0.next() } else { 0.0 };
                    [b, 0.8 * b]
                }
                Input::Hot => {
                    let h = 0.9 * noise.0.next();
                    [h, 0.7 * h + 0.1 * noise.1.next()]
                }
                Input::Sine => [sine(1000.0, 0.0), sine(1500.0, 1.0)],
                Input::Mixed => {
                    let b = if n < 2400 { 0.5 * noise.0.next() } else { 0.0 };
                    [b, sine(1500.0, 1.0)]
                }
            }
        })
        .collect()
}

/// The signal a case gives the port: the mono algorithms get one signal on both sides
fn case_input(case: &Case) -> Vec<[f32; 2]> {
    let stereo = make_input(case.input, case.frames);
    if case.mono { stereo.iter().map(|f| [f[0], f[0]]).collect() } else { stereo }
}

thread_local! {
    static INPUT: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.borrow().get(frame as usize).map_or(0.0, |f| f[ch.min(1)]))
}

/// The port's output for `input` with the case's settings (interleaved, stereo)
fn render(case: &Case, input: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    render_at(case, input, RATE)
}

/// The same at a sample rate
fn render_at(case: &Case, input: Vec<[f32; 2]>, rate: u32) -> Vec<[f32; 2]> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object()
        .with(PARAMS_KEY, p)
        .with("algorithm", Value::text(case.algorithm))
        .with("tapRoom", Value::text(case.room));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = input.len();
    INPUT.with(|i| *i.borrow_mut() = input);
    let mut bench = Bench::effect(processor, spec, 2, 0, input_fn);
    let out = bench.render(frames, 256, &[], false);
    out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect()
}

fn reference_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/roomreverbs").join(format!("{name}.f32"))
}

fn read_f32(path: &PathBuf) -> Vec<[f32; 2]> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let flat: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    flat.chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

/// The residue of the port against the reference, in dB under the reference's peak
fn residue_db(port: &[[f32; 2]], reference: &[[f32; 2]]) -> f64 {
    assert_eq!(port.len(), reference.len());
    let peak = reference.iter().flatten().fold(0.0f64, |m, x| m.max(f64::from(x.abs())));
    let diff = port
        .iter()
        .zip(reference)
        .flat_map(|(p, r)| [(p[0] - r[0]).abs(), (p[1] - r[1]).abs()])
        .fold(0.0f64, |m, x| m.max(f64::from(x)));
    20.0 * (diff.max(1e-30) / peak).log10()
}

/// The worst energy disagreement of the port and the reference over the 256-frame blocks, dB
fn block_energy_db(port: &[[f32; 2]], reference: &[[f32; 2]]) -> f64 {
    port.chunks(256)
        .zip(reference.chunks(256))
        .filter_map(|(p, r)| {
            let ep: f64 = p.iter().flatten().map(|x| f64::from(*x).powi(2)).sum();
            let er: f64 = r.iter().flatten().map(|x| f64::from(*x).powi(2)).sum();
            (er > 0.0).then(|| 10.0 * (ep.max(1e-30) / er).log10())
        })
        .fold(0.0f64, |m, db| m.max(db.abs()))
}

/// A large room at a high rate: the early section's tap reaches 69 000 samples back at 192 kHz with the room at 300 m,
/// past the line it used to be kept in (44 000 samples). The output stays finite and rings, and the port does not read
/// outside its line
#[test]
fn big_room_at_192_khz_stays_finite_and_rings() {
    let case = Case {
        name: "big_room_192k",
        algorithm: "gverb",
        room: "afterBurn",
        input: Input::Burst,
        mono: true,
        frames: 19_200,
        params: &[("gvRoomSize", 300.0)],
    };
    let out = render_at(&case, case_input(&case), 192_000);
    assert!(out.iter().flatten().all(|x| x.is_finite()), "the output is not finite");
    let tail: Vec<f32> = out[9600..].iter().flatten().copied().collect();
    let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
    let db = 20.0 * f64::from(rms).log10();
    eprintln!("room reverb gverb 300 m at 192 kHz: tail {db:.1} dBFS RMS");
    assert!(db > -50.0, "the tail sounds at {db:.1} dBFS, under -50");
}

/// The renderer's events: a control changed at a frame of a tone (1 kHz, 0.5), the output compared with the same run
/// without the change. The difference of the two must not step by more than the tone itself does (0.5 * 2 pi 1 kHz /
/// 48 kHz): a control that jumps would step the difference by its own size times the signal
fn render_change(algorithm: &'static str, changes: &[(u64, u32, f32)], frames: usize) -> Vec<f32> {
    TONE.with(|t| t.set((1000.0, 0.5)));
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = Value::empty_object().with("algorithm", Value::text(algorithm)).with("tapRoom", Value::text("afterBurn"));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, tone_fn);
    let events: Vec<Timed> =
        changes.iter().map(|&(at, index, value)| Timed::new(at, EventKind::Param { index, value })).collect();
    bench.render(frames, 256, &events, false).remove(0)
}

thread_local! {
    static TONE: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((1000.0, 0.5)) };
}

fn tone_fn(frame: u64, _ch: usize, _rate: u32) -> f32 {
    let (hz, peak) = TONE.with(|t| t.get());
    peak * (std::f32::consts::TAU * hz * frame as f32 / RATE as f32).sin()
}

/// Every continuous control, changed in the middle of a tone, glides: no sample of the difference from the unchanged run
/// steps by more than the tone does
#[test]
fn a_control_change_does_not_click() {
    let changes: [(&str, usize, f32); 11] = [
        ("gverb", 4, -10.0),
        ("gverb", 5, -20.0),
        ("gverb", 6, -3.0),
        ("gverb", 2, 0.1),
        ("gverb", 3, 0.2),
        ("gverb", 1, 2.0),
        ("jvrev", 7, 0.5),
        ("jvrev", 8, 0.25),
        ("tap", 9, 500.0),
        ("tap", 10, -10.0),
        ("tap", 11, -10.0),
    ];
    let at = 2400u64;
    let frames = 4800;
    let bound = 0.5 * std::f32::consts::TAU * 1000.0 / RATE as f32;
    let mut failed = Vec::new();
    for (algorithm, index, value) in changes {
        let reference = render_change(algorithm, &[], frames);
        let changed = render_change(algorithm, &[(at, index as u32, value)], frames);
        let diff: Vec<f32> = changed.iter().zip(&reference).map(|(a, b)| a - b).collect();
        let worst = diff[at as usize..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        eprintln!("room reverb {algorithm} key {index} -> {value}: largest step {worst:.4} (the tone's {bound:.4})");
        if worst > bound {
            failed.push(format!("{algorithm} key {index} -> {value} steps by {worst:.4}"));
        }
    }
    assert!(failed.is_empty(), "the tone steps by {bound:.4}; {}", failed.join("; "));
}

/// A change of room is a crossfade (100 ms) from the old engine to a new one started at the new room: the output
/// steps no more than the reverb itself does (the unchanged run's largest step over the same frames, plus the tone's
/// own step), so there is no click where the change falls, and the old room's tail is faded out, not cut
#[test]
fn a_room_size_change_does_not_click() {
    let at = 2400usize;
    let frames = 9600;
    let reference = render_change("gverb", &[], frames);
    let changed = render_change("gverb", &[(at as u64, 0, 20.0)], frames);
    let worst = |out: &[f32]| out[at..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let bound = 0.5 * std::f32::consts::TAU * 1000.0 / RATE as f32;
    let (got, own) = (worst(&changed), worst(&reference));
    eprintln!("room reverb gverb 75 -> 20 m: largest step {got:.4}, the unchanged run's {own:.4}");
    assert!(got <= own + bound, "the room steps by {got:.4}; the unchanged run by {own:.4}, the tone by {bound:.4}");
}

/// Two changes of room 30 ms apart: the second waits for the first fade (a pending room), and neither steps the output
/// more than the reverb itself does
#[test]
fn two_room_changes_30_ms_apart_do_not_click() {
    let at = 2400usize;
    let frames = 14_400;
    let reference = render_change("gverb", &[], frames);
    let changed = render_change("gverb", &[(at as u64, 0, 20.0), (at as u64 + 1440, 0, 40.0)], frames);
    let worst = |out: &[f32]| out[at..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let bound = 0.5 * std::f32::consts::TAU * 1000.0 / RATE as f32;
    let (got, own) = (worst(&changed), worst(&reference));
    eprintln!("room reverb gverb 75 -> 20 -> 40 m, 30 ms apart: largest step {got:.4}, the unchanged run's {own:.4}");
    assert!(got <= own + bound, "the rooms step by {got:.4}; the unchanged run by {own:.4}, the tone by {bound:.4}");
}

/// A long silent tail (60 s at the shortest time, 0.1 s): no output sample is subnormal. A regression guard: the feedback
/// lines and filters are flushed below the flush floor (where a processor slows down); the output does not reach the
/// subnormal range within this tail even without the flushes, so this test does not show the flushes by itself
#[test]
fn a_long_silent_tail_has_no_subnormals() {
    let case = Case {
        name: "silent_tail",
        algorithm: "gverb",
        room: "afterBurn",
        input: Input::Burst,
        mono: true,
        frames: 48_000 * 60,
        params: &[("gvRevTime", 0.1)],
    };
    let out = render(&case, case_input(&case));
    let subnormal = out.iter().flatten().filter(|x| x.is_subnormal()).count();
    eprintln!("room reverb gverb silent tail: {subnormal} subnormal samples");
    assert_eq!(subnormal, 0, "the tail has {subnormal} subnormal samples");
}

/// Each case, sample against sample: GVerb and JVRev at least 90 dB under the reference's peak; TAP at least
/// `TAP_FLOOR_DB` under, with its block energies within `TAP_ENERGY_DB` (see the header)
#[test]
fn the_port_matches_the_originals_on_every_case() {
    for case in &CASES {
        let port = render(case, case_input(case));
        let reference = read_f32(&reference_path(case.name));
        let db = residue_db(&port, &reference);
        let energy = block_energy_db(&port, &reference);
        eprintln!("room reverb {}: residue {db:.1} dB, block energy {energy:.3} dB", case.name);
        if case.algorithm == "tap" {
            assert!(db <= -TAP_FLOOR_DB, "{}: residue {db:.1} dB", case.name);
            assert!(energy <= TAP_ENERGY_DB, "{}: block energy {energy:.3} dB", case.name);
        } else {
            assert!(db <= -FLOOR_DB, "{}: residue {db:.1} dB", case.name);
        }
    }
}

/// The inputs for the renderer and its command lines, written to `ROOM_REVERBS_WRITE` (`<case>.in.f32` each, and
/// `commands.txt`)
#[test]
#[ignore]
fn write_inputs() {
    let dir = PathBuf::from(std::env::var("ROOM_REVERBS_WRITE").expect("ROOM_REVERBS_WRITE=<dir>"));
    let mut commands = String::new();
    for case in &CASES {
        let stereo = make_input(case.input, case.frames);
        let bytes: Vec<u8> = if case.mono {
            stereo.iter().flat_map(|f| f[0].to_le_bytes()).collect()
        } else {
            stereo.iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
        };
        std::fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let set = |key: &str| case.params.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        let (lib, label, defaults): (&str, &str, Vec<(&str, f64)>) = match case.algorithm {
            "gverb" => ("gverb_1216.so", "gverb", GVERB_DEFAULTS.to_vec()),
            "jvrev" => ("caps.so", "JVRev", JVREV_DEFAULTS.to_vec()),
            _ => ("tap_reverb.so", "tap_reverb", TAP_DEFAULTS.to_vec()),
        };
        let mut args = String::new();
        for (i, (key, def)) in defaults.iter().enumerate() {
            let value = set(key).unwrap_or(*def);
            let port = if case.algorithm == "jvrev" { i + 1 } else { i };
            write!(args, " \"{port}={value}\"").unwrap();
        }
        if case.algorithm == "tap" {
            let room = ROOM_KEYS.iter().position(|k| *k == case.room).unwrap();
            write!(args, " \"7={room}\"").unwrap();
        }
        writeln!(commands, "render <build>/plugins/ladspa/{lib} {label} 48000 {n}.in.f32 {n}.f32{args}", n = case.name)
            .unwrap();
    }
    std::fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// At their defaults all three algorithms sound: after the burst has gone (the last 1800 frames of the 4800), each still
/// rings, at a level (RMS, dBFS) the test states
#[test]
fn every_algorithm_rings_at_its_defaults() {
    for (algorithm, mono) in [("gverb", true), ("jvrev", true), ("tap", false)] {
        let case = Case {
            name: "defaults",
            algorithm,
            room: "afterBurn",
            input: Input::Burst,
            mono,
            frames: 4800,
            params: &[],
        };
        let out = render(&case, case_input(&case));
        let tail: Vec<f32> = out[3000..].iter().flatten().copied().collect();
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        let db = 20.0 * f64::from(rms).log10();
        eprintln!("room reverb {algorithm} at its defaults: tail {db:.1} dBFS RMS");
        assert!(db > -50.0, "{algorithm}: the tail sounds at {db:.1} dBFS, under -50");
    }
}
