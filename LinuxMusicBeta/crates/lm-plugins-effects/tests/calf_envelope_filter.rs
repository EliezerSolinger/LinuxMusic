//! Calf Envelope Filter against the original: the port renders each case of `CASES` and the reference (the C++ run by
//! `tools/ladspa-ab/render`, from the veal library) is in `tests/data/calf/envelopefilter/`, see its README. The residue
//! must be at least 90 dB under the reference's peak, on every case.
//!
//! The keyed cases (`key: Some(..)`, `sidechain_enable` on) route a second stereo signal to the effect's sidechain
//! input; their references come from the renderer's `--keyed` mode, which puts the key into the module's own key inputs
//! (the LADSPA build does not expose them), the input file then having four channels (L R keyL keyR).
//!
//! To write the input files of the cases (for the renderer): `CALF_EF_WRITE=<dir> cargo test ... --test
//! calf_envelope_filter write_inputs -- --ignored`.

use std::cell::RefCell;
use std::path::PathBuf;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

use lm_plugins_effects::calf::envelope_filter::DESCRIPTOR;

lm_plugin::contract_tests!(lm_plugins_effects::calf::envelope_filter::DESCRIPTOR, "calf-envelopefilter");

const RATE: u32 = 48_000;
/// 0.15 s of stereo: short, as the reference files must be (300 KB a unit in all)
const FRAMES: usize = 7_200;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// The test signals: fixed-seed noise, bursts of a tone over a body, a sweep, a hot sine over the hits
#[derive(Clone, Copy, Debug)]
enum Input {
    Hits,
    Noise,
    Hot,
    Sweep,
}

/// A case: the input, the parameters (the state's keys, in the state's units: linear gains, ms, Hz, fractions), the
/// choice fields (key, key of the choice)
struct Case {
    name: &'static str,
    input: Input,
    /// The signal routed to the key input, if any
    key: Option<Input>,
    params: &'static [(&'static str, f64)],
    choices: &'static [(&'static str, &'static str)],
}

const CASES: [Case; 8] = [
    Case { name: "defaults", input: Input::Hits, key: None, params: &[], choices: &[] },
    Case {
        name: "lp36",
        key: None,
        input: Input::Noise,
        params: &[
            ("level_in", 2.0),
            ("res", 6.0),
            ("response", 0.5),
            ("upper", 4000.0),
            ("lower", 200.0),
            ("attack", 5.0),
            ("release", 50.0),
        ],
        choices: &[("mode", "36db_lp")],
    },
    Case {
        name: "hp24_hot",
        key: None,
        input: Input::Hot,
        params: &[("mix", 0.5), ("response", -0.6), ("gain", 2.0), ("res", 1.2), ("level_out", 0.5)],
        choices: &[("mode", "24db_hp")],
    },
    Case {
        name: "br18_sweep",
        key: None,
        input: Input::Sweep,
        params: &[
            ("res", 3.0),
            ("attack", 100.0),
            ("release", 1000.0),
            ("response", 0.3),
            ("upper", 8000.0),
            ("lower", 300.0),
        ],
        choices: &[("mode", "18db_br")],
    },
    Case {
        name: "allpass",
        key: None,
        input: Input::Hits,
        params: &[("mix", 1.0), ("response", 1.0), ("attack", 1.0), ("release", 10.0), ("upper", 6000.0), ("lower", 100.0)],
        choices: &[("mode", "allpass")],
    },
    // the detector hears the key: a steady noise filtered by the hits' envelope
    Case {
        name: "key_hits",
        input: Input::Noise,
        key: Some(Input::Hits),
        params: &[("sidechain_enable", 1.0), ("mix", 1.0), ("res", 4.0), ("attack", 2.0), ("release", 60.0)],
        choices: &[("mode", "24db_lp")],
    },
    // a hot key, the activation down, the band-pass: the key's level against the signal's
    Case {
        name: "key_hot",
        input: Input::Hits,
        key: Some(Input::Hot),
        params: &[("sidechain_enable", 1.0), ("gain", 0.25), ("res", 2.5), ("response", -0.4), ("upper", 5000.0)],
        choices: &[("mode", "12db_bp")],
    },
    // the switch off with a key routed: the detector listens to the signal, the key is ignored
    Case {
        name: "key_ignored",
        input: Input::Hits,
        key: Some(Input::Sweep),
        params: &[("sidechain_enable", 0.0), ("mix", 0.7)],
        choices: &[("mode", "36db_hp")],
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

/// The input of a case, stereo, `FRAMES` frames: the same on every run
fn make_input(input: Input) -> Vec<[f32; 2]> {
    let mut noise = (Xorshift(0x1234_5678), Xorshift(0x9e37_79b9));
    (0..FRAMES)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let k = n % 2400;
            // a tone burst every 50 ms, decaying, over a steady body
            let hits = 0.5 * (-(k as f32) / 400.0).exp() * (t * 1000.0 * std::f32::consts::TAU).sin();
            let body = 0.2 * (t * 200.0 * std::f32::consts::TAU).sin();
            match input {
                Input::Hits => {
                    let l = hits + body;
                    [l, 0.7 * l]
                }
                Input::Noise => {
                    let gate = if n % 3600 < 900 { 1.0 } else { 0.1 };
                    [0.3 * gate * noise.0.next(), 0.3 * gate * noise.1.next()]
                }
                Input::Hot => {
                    let hot = 2.0 * (t * 2000.0 * std::f32::consts::TAU).sin();
                    let l = hot * 0.5 + hits + body;
                    [l, 0.9 * l]
                }
                Input::Sweep => {
                    // 20 Hz to 20 kHz over the case, the phase integrated
                    let tf = t as f64;
                    let total = FRAMES as f64 / RATE as f64;
                    let phase = std::f64::consts::TAU * (20.0 * tf + (20_000.0 - 20.0) * tf * tf / (2.0 * total));
                    let s = (0.5 * phase.sin()) as f32;
                    [s, 0.5 * s]
                }
            }
        })
        .collect()
}

thread_local! {
    static INPUT: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
    static KEY: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
}

fn key_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    KEY.with(|i| i.borrow().get(frame as usize).map_or(0.0, |f| f[ch.min(1)]))
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.borrow().get(frame as usize).map_or(0.0, |f| f[ch.min(1)]))
}

/// The port's output for `input` with the case's settings (interleaved, stereo)
fn render(
    params: &[(&str, f64)],
    choices: &[(&str, &str)],
    input: Vec<[f32; 2]>,
    key: Option<Vec<[f32; 2]>>,
) -> Vec<[f32; 2]> {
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
    let routed = key.is_some();
    KEY.with(|k| *k.borrow_mut() = key.unwrap_or_default());
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, input_fn, routed.then_some(key_fn as _));
    let out = bench.render(frames, 256, &[], false);
    out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect()
}

fn reference_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/envelopefilter").join(format!("{name}.f32"))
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
        let port = render(case.params, case.choices, make_input(case.input), case.key.map(make_input));
        let reference = read_f32(&reference_path(case.name));
        if let Ok(dir) = std::env::var("CALF_EF_OUT") {
            let bytes: Vec<u8> = port.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            std::fs::write(PathBuf::from(dir).join(format!("{}.port.f32", case.name)), bytes).unwrap();
        }
        let db = residue_db(&port, &reference);
        eprintln!("envelopefilter {}: residue {db:.1} dB", case.name);
        assert!(db <= -FLOOR_DB, "{}: residue {db:.1} dB", case.name);
    }
}

/// The inputs for the renderer, written to `CALF_EF_WRITE` (one `<case>.in.f32` each)
#[test]
#[ignore]
fn write_inputs() {
    let dir = std::env::var("CALF_EF_WRITE").expect("CALF_EF_WRITE=<dir>");
    for case in &CASES {
        let signal = make_input(case.input);
        let key = case.key.map(make_input);
        // (L R, then keyL keyR for a keyed case)
        let bytes: Vec<u8> = (0..FRAMES)
            .flat_map(|n| {
                let k = key.as_ref().map_or(&[][..], |k| &k[n][..]);
                signal[n].iter().chain(k).flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()
            })
            .collect();
        std::fs::write(PathBuf::from(&dir).join(format!("{}.in.f32", case.name)), bytes).unwrap();
    }
}

/// The key is what the detector hears: the same case with the key left unrouted (the detector then follows the
/// signal) sounds different, and with `sidechain_enable` off the routed key changes nothing
#[test]
fn the_detector_follows_the_key_only_when_the_switch_is_on_and_a_key_is_routed() {
    let case = CASES.iter().find(|c| c.name == "key_hits").unwrap();
    let keyed = render(case.params, case.choices, make_input(case.input), case.key.map(make_input));
    let unrouted = render(case.params, case.choices, make_input(case.input), None);
    let apart = keyed.iter().zip(&unrouted).fold(0.0f32, |m, (a, b)| m.max((a[0] - b[0]).abs()));
    assert!(apart > 0.05, "the key changes the sound: {apart}");
    // the switch off: a routed key and none are the same
    let off: Vec<(&str, f64)> = case.params.iter().map(|&(k, v)| (k, if k == "sidechain_enable" { 0.0 } else { v })).collect();
    let a = render(&off, case.choices, make_input(case.input), case.key.map(make_input));
    let b = render(&off, case.choices, make_input(case.input), None);
    assert_eq!(a, b, "switch off: the key is ignored");
    // the switch on and nothing routed: the signal is the key (the same as the switch off)
    assert_eq!(unrouted, b, "nothing routed: the effect uses its own signal");
}
