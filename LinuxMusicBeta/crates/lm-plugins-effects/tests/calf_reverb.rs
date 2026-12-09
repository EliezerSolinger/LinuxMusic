//! Calf Reverb against the original: the port renders each case of `CASES` and the reference (the C++ run by
//! `tools/ladspa-ab/render`, from the veal library) is in `tests/data/calf/reverb/`, see its README. The residue must be
//! at least 90 dB under the reference's peak, on every case.
//!
//! To write the input files of the cases (for the renderer): `CALF_REVERB_WRITE=<dir> cargo test ... --test
//! calf_reverb write_inputs -- --ignored`.

use std::cell::RefCell;
use std::path::PathBuf;

use lm_plugin::testing::{test_resources, Bench};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::{Value, PARAMS_KEY};

use lm_plugins_effects::calf::reverb::DESCRIPTOR;

lm_plugin::contract_tests!(lm_plugins_effects::calf::reverb::DESCRIPTOR, "calf-reverb");

const RATE: u32 = 48_000;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// The test signals: fixed-seed noise, a burst, a sine, a burst on the left with the sine on the right
#[derive(Clone, Copy, Debug)]
enum Input {
    Burst,
    Hot,
    Sine,
    Mixed,
}

/// A case: its input and its length (the reference files must stay short: 300 KB a unit in all), the parameters (the
/// state's keys, in the state's units: s, Hz, %, ms, linear factors), the choice field (key, key of the choice)
struct Case {
    name: &'static str,
    input: Input,
    frames: usize,
    params: &'static [(&'static str, f64)],
    choices: &'static [(&'static str, &'static str)],
}

const CASES: [Case; 4] = [
    Case { name: "defaults", input: Input::Burst, frames: 14_400, params: &[], choices: &[] },
    Case {
        name: "small_predelay",
        input: Input::Mixed,
        frames: 9_600,
        params: &[
            ("decay_time", 0.8),
            ("hf_damp", 3000.0),
            ("diffusion", 0.2),
            ("amount", 0.5),
            ("dry", 0.7),
            ("predelay", 20.0),
            ("bass_cut", 150.0),
            ("treble_cut", 8000.0),
        ],
        choices: &[("room_size", "small")],
    },
    Case {
        name: "hot_tunnel",
        input: Input::Hot,
        frames: 4_800,
        params: &[
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("decay_time", 4.0),
            ("diffusion", 0.9),
            ("amount", 1.5),
            ("dry", 0.5),
        ],
        choices: &[("room_size", "tunnel")],
    },
    Case {
        name: "large_smooth_sine",
        input: Input::Sine,
        frames: 4_800,
        params: &[("decay_time", 10.0), ("hf_damp", 2000.0), ("predelay", 100.0)],
        choices: &[("room_size", "large_smooth")],
    },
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

/// The input of a case, stereo, `frames` frames: the same on every run
fn make_input(input: Input, frames: usize) -> Vec<[f32; 2]> {
    let mut noise = (Xorshift(0x2468_ACE1), Xorshift(0x1357_9BDF));
    (0..frames)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let sine = |hz: f32, phase: f32| 0.5 * (std::f32::consts::TAU * hz * t + phase).sin();
            match input {
                // a 50 ms burst at the start, then silence: the echoes show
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

thread_local! {
    static INPUT: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.borrow().get(frame as usize).map_or(0.0, |f| f[ch.min(1)]))
}

/// The port's output for `input` with the case's settings (interleaved, stereo)
fn render(params: &[(&str, f64)], choices: &[(&str, &str)], input: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, choice) in choices {
        state = state.with(key, Value::text(*choice));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = input.len();
    INPUT.with(|i| *i.borrow_mut() = input);
    let mut bench = Bench::effect(processor, spec, 2, 0, input_fn);
    let out = bench.render(frames, 256, &[], false);
    out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect()
}

fn reference_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/reverb").join(format!("{name}.f32"))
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

/// Each case, sample against sample, with the reference's residue at least 90 dB under its peak
#[test]
fn the_port_matches_the_original_on_every_case() {
    for case in &CASES {
        let port = render(case.params, case.choices, make_input(case.input, case.frames));
        let reference = read_f32(&reference_path(case.name));
        let db = residue_db(&port, &reference);
        eprintln!("reverb {}: residue {db:.1} dB", case.name);
        assert!(db <= -FLOOR_DB, "{}: residue {db:.1} dB", case.name);
    }
}

/// The inputs for the renderer, written to `CALF_REVERB_WRITE` (one `<case>.in.f32` each)
#[test]
#[ignore]
fn write_inputs() {
    let dir = std::env::var("CALF_REVERB_WRITE").expect("CALF_REVERB_WRITE=<dir>");
    for case in &CASES {
        let bytes: Vec<u8> =
            make_input(case.input, case.frames).iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        std::fs::write(PathBuf::from(&dir).join(format!("{}.in.f32", case.name)), bytes).unwrap();
    }
}
