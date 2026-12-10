//! Plate and Freeverb Family against the originals: each case renders the port and the reference (the C and C++ run by
//! `tools/ladspa-ab/render` from the compiled LADSPA libraries: caps.so (Plate, Plate2x2), cmt.so (freeverb3),
//! plate_1423.so (plate)), the references in `tests/data/platefamily/`, see its README.
//!
//! The residue of each case is at least 90 dB under the reference's peak. The block energies (256 frames) agree within
//! `ENERGY_DB`. The behaviour of the twists (pre-delay, freeze, duck) is tested on its own below.
//!
//! The mono models (the Plate and the steel plate) take one signal: the port gets it on both sides (its input is their
//! mean), the reference file is the one signal. The Plate2x2 and Freeverb take two.
//!
//! To write the input files and the renderer's command lines (for the README): `PLATE_FAMILY_WRITE=<dir> cargo test
//! ... --test plate_family write_inputs -- --ignored`, which writes `<case>.in.f32` and `commands.txt` in <dir>.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::EventKind;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

use lm_plugins_effects::plate_family::{DESCRIPTOR, MODEL_KEYS};

lm_plugin::contract_tests!(lm_plugins_effects::plate_family::DESCRIPTOR, "platefamily");

const RATE: u32 = 48_000;
/// The steel plate's crossfade, in frames (the unit's 100 ms)
const STEEL_FADE_S_FRAMES: usize = 4_800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;
/// The block energy tolerance, dB
const ENERGY_DB: f64 = 0.1;

/// The test signals: fixed-seed noise, a burst, a sine, a burst on the left with a sine on the right
#[derive(Clone, Copy, Debug)]
enum Input {
    Burst,
    Hot,
    Sine,
    Mixed,
}

/// A case: its model, its input, whether the model is mono (one input file column), its length (the references stay
/// short: 300 KB a unit in all), and the parameters that differ from the defaults (the state's keys, in their units)
struct Case {
    name: &'static str,
    model: &'static str,
    input: Input,
    mono: bool,
    frames: usize,
    params: &'static [(&'static str, f64)],
}

const CASES: [Case; 9] = [
    Case { name: "dattorro_defaults", model: "dattorro", input: Input::Burst, mono: true, frames: 4096, params: &[] },
    Case {
        name: "dattorro_bright_hot",
        model: "dattorro",
        input: Input::Hot,
        mono: true,
        frames: 4096,
        params: &[("dtBandwidth", 0.9), ("dtTail", 0.6), ("dtDamping", 0.3), ("dtBlend", 0.6)],
    },
    Case {
        name: "dattorro_stereo_defaults",
        model: "dattorroStereo",
        input: Input::Mixed,
        mono: false,
        frames: 4096,
        params: &[],
    },
    Case {
        name: "dattorro_stereo_sine",
        model: "dattorroStereo",
        input: Input::Sine,
        mono: false,
        frames: 4096,
        params: &[("dtTail", 0.7), ("dtBlend", 0.4)],
    },
    Case { name: "freeverb_defaults", model: "freeverb", input: Input::Mixed, mono: false, frames: 4096, params: &[] },
    Case {
        name: "freeverb_small_hot",
        model: "freeverb",
        input: Input::Hot,
        mono: false,
        frames: 4096,
        params: &[("fvRoomSize", 0.2), ("fvDamping", 0.2), ("fvWet", 0.6), ("fvDry", 0.3), ("fvWidth", 1.0)],
    },
    Case {
        // frozen from the start: the original's freeze gates the input, so the output is silence
        name: "freeverb_frozen_from_start",
        model: "freeverb",
        input: Input::Burst,
        mono: false,
        frames: 4096,
        params: &[("fvFreeze", 1.0), ("fvWet", 1.0), ("fvDry", 0.0)],
    },
    Case { name: "steel_defaults", model: "steelPlate", input: Input::Burst, mono: true, frames: 4096, params: &[] },
    Case {
        name: "steel_long_sine",
        model: "steelPlate",
        input: Input::Sine,
        mono: true,
        frames: 4096,
        params: &[("plTime", 8.0), ("plDamping", 0.8), ("plWet", 0.6)],
    },
];

/// The defaults of each model's parameters (the schema's), for the renderer's command lines
const DATTORRO_DEFAULTS: [(&str, f64); 4] =
    [("dtBandwidth", 0.502), ("dtTail", 0.3745), ("dtDamping", 0.250_375), ("dtBlend", 0.25)];
const FREEVERB_DEFAULTS: [(&str, f64); 6] =
    [("fvFreeze", 0.0), ("fvRoomSize", 0.5), ("fvDamping", 0.5), ("fvWet", 0.33), ("fvDry", 0.5), ("fvWidth", 0.5)];
const STEEL_DEFAULTS: [(&str, f64); 3] = [("plTime", 4.255), ("plDamping", 0.25), ("plWet", 0.25)];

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

/// The signal a case gives the port: the mono models get one signal on both sides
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

/// The port's output for `input` with the given model and parameters (interleaved, stereo)
fn render_with(model: &str, params: &[(&str, f64)], input: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    render_timed(model, params, input, &[])
}

/// A parameter of the plugin taking `value` at frame `at`, while the output plays
fn change(key: &str, value: f32, at: u64) -> Timed {
    let index =
        DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap_or_else(|| panic!("no parameter {key}"));
    Timed::new(at, EventKind::Param { index: index as u32, value })
}

/// [`render_with`] with parameter events (the timed changes of [`change`])
fn render_timed(model: &str, params: &[(&str, f64)], input: Vec<[f32; 2]>, events: &[Timed]) -> Vec<[f32; 2]> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("model", Value::text(model));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = input.len();
    INPUT.with(|i| *i.borrow_mut() = input);
    let mut bench = Bench::effect(processor, spec, 2, 0, input_fn);
    let out = bench.render(frames, 256, events, false);
    out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect()
}

/// A case's output
fn render(case: &Case, input: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    render_with(case.model, case.params, input)
}

fn reference_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/platefamily").join(format!("{name}.f32"))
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

fn rms(frames: &[[f32; 2]]) -> f64 {
    let s: f64 = frames.iter().flatten().map(|x| f64::from(*x).powi(2)).sum();
    (s / (2 * frames.len()) as f64).sqrt()
}

/// Each case, sample against sample: at least `FLOOR_DB` under the reference's peak, with the block energies within
/// `ENERGY_DB`
#[test]
fn the_port_matches_the_originals_on_every_case() {
    for case in &CASES {
        let port = render(case, case_input(case));
        let reference = read_f32(&reference_path(case.name));
        if reference.iter().flatten().all(|x| *x == 0.0) {
            // a silent original (the frozen-from-the-start Freeverb): the port must be silent too
            eprintln!("plate family {}: the original is silent; the port is silent too", case.name);
            assert!(
                port.iter().flatten().all(|x| *x == 0.0),
                "{}: the port sounds where the original is silent",
                case.name
            );
            continue;
        }
        let db = residue_db(&port, &reference);
        let energy = block_energy_db(&port, &reference);
        eprintln!("plate family {}: residue {db:.1} dB, block energy {energy:.3} dB", case.name);
        assert!(db <= -FLOOR_DB, "{}: residue {db:.1} dB", case.name);
        assert!(energy <= ENERGY_DB, "{}: block energy {energy:.3} dB", case.name);
    }
}

/// The inputs for the renderer and its command lines, written to `PLATE_FAMILY_WRITE` (`<case>.in.f32` each, and
/// `commands.txt`)
#[test]
#[ignore]
fn write_inputs() {
    let dir = PathBuf::from(std::env::var("PLATE_FAMILY_WRITE").expect("PLATE_FAMILY_WRITE=<dir>"));
    let mut commands = String::new();
    for case in &CASES {
        let stereo = make_input(case.input, case.frames);
        let bytes: Vec<u8> = if case.mono {
            stereo.iter().flat_map(|f| f[0].to_le_bytes()).collect()
        } else {
            stereo.iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
        };
        std::fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let set = |key: &str, def: f64| case.params.iter().find(|(k, _)| *k == key).map_or(def, |(_, v)| *v);
        let (lib, label, args): (&str, &str, String) = match case.model {
            "dattorro" | "dattorroStereo" => {
                let (lib, label, first) =
                    if case.model == "dattorro" { ("caps.so", "Plate", 1) } else { ("caps.so", "Plate2x2", 2) };
                let mut a = String::new();
                for (i, (key, def)) in DATTORRO_DEFAULTS.iter().enumerate() {
                    write!(a, " \"{}={}\"", first + i, set(key, *def)).unwrap();
                }
                (lib, label, a)
            }
            "freeverb" => {
                let mut a = String::new();
                for (i, (key, def)) in FREEVERB_DEFAULTS.iter().enumerate() {
                    write!(a, " \"{}={}\"", 4 + i, set(key, *def)).unwrap();
                }
                ("cmt.so", "freeverb3", a)
            }
            _ => {
                let mut a = String::new();
                for (i, (key, def)) in STEEL_DEFAULTS.iter().enumerate() {
                    write!(a, " \"{}={}\"", i, set(key, *def)).unwrap();
                }
                ("plate_1423.so", "plate", a)
            }
        };
        writeln!(commands, "render <build>/plugins/ladspa/{lib} {label} 48000 {n}.in.f32 {n}.f32{args}", n = case.name)
            .unwrap();
    }
    std::fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// At their defaults all four models sound: after the burst has gone (the last 1000 frames of the 4096), each still
/// rings, at a level (RMS) the test states
#[test]
fn every_model_rings_at_its_defaults() {
    for (model, mono) in [("dattorro", true), ("dattorroStereo", false), ("freeverb", false), ("steelPlate", true)] {
        let case = Case { name: "defaults", model, input: Input::Burst, mono, frames: 4096, params: &[] };
        let out = render(&case, case_input(&case));
        let tail: Vec<[f32; 2]> = out[3096..].to_vec();
        let db = 20.0 * rms(&tail).log10();
        eprintln!("plate family {model} at its defaults: tail {db:.1} dBFS RMS");
        assert!(db > -50.0, "{model}: the tail sounds at {db:.1} dBFS, under -50");
    }
}

/// The pre-delay: with the wet alone (blend 1, no dry) and a pre-delay of 100 ms, nothing comes out before the 100 ms,
/// while the same plate without it rings from the start (the burst is 50 ms long)
#[test]
fn pre_delay_holds_the_tail_back() {
    for (model, mono, key) in [("dattorro", true, "dtPreDelay"), ("freeverb", false, "fvPreDelay")] {
        let blend = if model == "dattorro" { ("dtBlend", 1.0) } else { ("fvDry", 0.0) };
        let wet_only: &[(&str, f64)] =
            if model == "dattorro" { &[("dtBlend", blend.1)] } else { &[("fvDry", 0.0), ("fvWet", 1.0)] };
        let case = Case { name: "pre", model, input: Input::Burst, mono, frames: 8192, params: &[] };
        let input = case_input(&case);
        let mut delayed: Vec<(&str, f64)> = wet_only.to_vec();
        delayed.push((key, 100.0));
        let early_plain = render_with(model, wet_only, input.clone());
        let early_delayed = render_with(model, &delayed, input);
        let peak = |o: &[[f32; 2]]| o.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let plain = peak(&early_plain[..4800]);
        let held = peak(&early_delayed[..4800]);
        eprintln!("plate family {model} pre-delay: peak before 100 ms {held:e} (plain {plain:.4})");
        assert!(plain > 0.01, "{model}: the plate without pre-delay is silent at its start");
        assert!(held < 1e-9, "{model}: the pre-delayed plate speaks at {held:e} before 100 ms");
    }
}

/// The freeze: with the burst gone, the plate frozen at frame 4000 holds its level (within 2 dB over 1000 frames),
/// while the same plate, not frozen, decays by more than 3 dB more over the same frames
#[test]
fn freeze_holds_the_tail() {
    let input = make_input(Input::Burst, 16_384);
    let mono_input: Vec<[f32; 2]> = input.iter().map(|f| [f[0], f[0]]).collect();
    for (model, key, stereo) in [("dattorro", "dtFreeze", false), ("freeverb", "fvFreeze", true)] {
        let src = if stereo { input.clone() } else { mono_input.clone() };
        let frozen = render_timed(model, &[("dtTail", 0.5)], src.clone(), &[change(key, 1.0, 4000)]);
        let free = render_timed(model, &[("dtTail", 0.5)], src, &[]);
        let window = |o: &[[f32; 2]], a: usize, b: usize| rms(&o[a..b]);
        let (f_early, f_late) = (window(&frozen, 6000, 7000), window(&frozen, 15_000, 16_000));
        let (u_early, u_late) = (window(&free, 6000, 7000), window(&free, 15_000, 16_000));
        let frozen_db = 20.0 * (f_late / f_early).log10();
        let free_db = 20.0 * (u_late / u_early).log10();
        eprintln!("plate family {model} freeze: frozen {frozen_db:.2} dB, free {free_db:.2} dB over 1000 frames");
        assert!(frozen_db > -2.0, "{model}: the frozen tail falls {frozen_db:.2} dB");
        assert!(
            free_db < frozen_db - 3.0,
            "{model}: the unfrozen tail falls {free_db:.2} dB, not more than the frozen"
        );
    }
}

/// The duck: with the wet alone and a loud sine, the ducked plate's wet turns down (over 10 dB) while the plain one
/// keeps ringing; the display's peak of the reduction reaches its full depth
#[test]
fn duck_turns_the_wet_down_under_a_loud_input() {
    let case = Case { name: "duck", model: "dattorro", input: Input::Sine, mono: true, frames: 16_384, params: &[] };
    let input = case_input(&case);
    let plain = render_with("dattorro", &[("dtBlend", 1.0), ("dtDuck", 0.0)], input.clone());
    let ducked = render_with("dattorro", &[("dtBlend", 1.0), ("dtDuck", 1.0)], input);
    let loud = |o: &[[f32; 2]]| rms(&o[4000..8000]);
    let drop_db = 20.0 * (loud(&ducked) / loud(&plain)).log10();
    eprintln!("plate family duck: the wet falls {drop_db:.1} dB under a sine at -6 dBFS");
    assert!(drop_db < -10.0, "the ducked wet falls only {drop_db:.1} dB");
    assert!(loud(&plain) > 0.0);
}

thread_local! {
    static MONO: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

fn mono_input_fn(frame: u64, _ch: usize, _rate: u32) -> f32 {
    MONO.with(|i| i.borrow().get(frame as usize).copied().unwrap_or(0.0))
}

/// The output on a mono channel (one signal in, one out) for `input`, with the model and parameters
fn render_mono(model: &str, params: &[(&str, f64)], input: Vec<f32>) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("model", Value::text(model));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = input.len();
    MONO.with(|i| *i.borrow_mut() = input);
    let mut bench = Bench::effect(processor, spec, 1, 0, mono_input_fn);
    bench.render(frames, 256, &[], false).remove(0)
}

/// On a mono channel each model is the mean of its two sides on a stereo channel fed the same signal: the mono channel
/// folds the algorithm, it does not run a different one
#[test]
fn on_a_mono_channel_each_model_is_the_fold_of_its_stereo() {
    let signal: Vec<f32> = make_input(Input::Hot, 4096).iter().map(|f| f[0]).collect();
    let stereo_signal: Vec<[f32; 2]> = signal.iter().map(|x| [*x, *x]).collect();
    for model in MODEL_KEYS {
        let mono = render_mono(model, &[], signal.clone());
        let stereo = render_with(model, &[], stereo_signal.clone());
        let worst = mono.iter().zip(&stereo).map(|(m, s)| (m - 0.5 * (s[0] + s[1])).abs()).fold(0.0f32, f32::max);
        eprintln!("plate family {model} on a mono channel: {worst:e} from the fold of its stereo");
        assert!(worst < 1e-5, "{model}: the mono channel is {worst} from the fold");
    }
}

/// Every model at the extremes of its controls stays finite and bounded, under a hot input
#[test]
fn every_model_is_sane_at_the_extremes() {
    let hot = make_input(Input::Hot, 8192).iter().map(|f| [f[0] * 4.0, f[1] * 4.0]).collect::<Vec<_>>();
    let cases: [(&str, &[(&str, f64)]); 4] = [
        (
            "dattorro",
            &[
                ("dtBandwidth", 0.999),
                ("dtTail", 0.749),
                ("dtDamping", 1.0),
                ("dtBlend", 1.0),
                ("dtPreDelay", 250.0),
                ("dtFreeze", 1.0),
                ("dtDuck", 1.0),
            ],
        ),
        ("dattorroStereo", &[("dtBandwidth", 0.999), ("dtTail", 0.749), ("dtDamping", 1.0), ("dtBlend", 1.0)]),
        (
            "freeverb",
            &[
                ("fvRoomSize", 1.0),
                ("fvDamping", 1.0),
                ("fvWet", 1.0),
                ("fvDry", 1.0),
                ("fvWidth", 1.0),
                ("fvPreDelay", 250.0),
            ],
        ),
        ("steelPlate", &[("plTime", 8.5), ("plDamping", 1.0), ("plWet", 1.0)]),
    ];
    for (model, params) in cases {
        let out = render_with(model, params, hot.clone());
        let worst = out.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        eprintln!("plate family {model} at the extremes: peak {worst:.3}");
        assert!(out.iter().flatten().all(|x| x.is_finite()), "{model}: a sample is not finite");
        assert!(worst < 50.0, "{model}: the peak is {worst}");
    }
}

/// No click on any control move: each continuous control of each model, swept from one end of its range to the other
/// and back during a sine, makes no output step bigger than the largest step the output itself makes before or after
/// (the other units' click tests). The freezes are swept too; the model is not (a choice rebuilds the unit).
#[test]
fn no_control_clicks() {
    let groups: [(&str, bool, &[&str]); 4] = [
        ("dattorro", true, &["dtBandwidth", "dtTail", "dtDamping", "dtBlend", "dtPreDelay", "dtDuck", "dtFreeze"]),
        ("dattorroStereo", false, &["dtBandwidth", "dtTail", "dtDamping", "dtBlend", "dtPreDelay", "dtDuck", "dtFreeze"]),
        ("freeverb", false, &["fvRoomSize", "fvDamping", "fvWet", "fvDry", "fvWidth", "fvPreDelay", "fvFreeze"]),
        ("steelPlate", true, &["plTime", "plDamping", "plWet"]),
    ];
    let frames = 96_000;
    let input: Vec<[f32; 2]> = make_input(Input::Sine, frames);
    let mono_input: Vec<[f32; 2]> = input.iter().map(|f| [f[0], f[0]]).collect();
    let mut worst = 0.0f32;
    let mut failed = Vec::new();
    for (model, mono, keys) in groups {
        let src = if mono { mono_input.clone() } else { input.clone() };
        for key in keys {
            let (lo, hi) = {
                let schema = DESCRIPTOR.schema();
                let p = schema.params.iter().find(|p| p.key == *key).unwrap();
                (p.min as f32, p.max as f32)
            };
            // at a peak of the 1 kHz sine (frame 48 * (k + 1/4)), where a step shows
            let events = [change(key, hi, 48_012), change(key, lo, 72_012)];
            let out = render_timed(model, &[], src.clone(), &events);
            let step = |a: usize, b: usize| {
                out[a..b].windows(2).map(|w| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs())).fold(0.0f32, f32::max)
            };
            let (before, after) = (step(40_000, 47_990), step(80_000, 95_990));
            let at = step(48_000, 52_000).max(step(72_000, 76_000));
            let own = before.max(after);
            let allowed = own * 4.0 + 1e-4;
            worst = worst.max(at / own.max(1e-9));
            eprintln!("plate family {model} {key} {lo} -> {hi} -> {lo}: step {at:e}, its own {own:e}");
            if at > allowed {
                failed.push(format!("{model} {key}: step {at:e} at the move, the output's own {own:e}"));
            }
        }
    }
    eprintln!("plate family: largest step around a control move, against the output's own: {worst}x");
    assert!(failed.is_empty(), "control moves click:\n{}", failed.join("\n"));
}

/// The tails of the models die away without denormal numbers (which cost the CPU a great deal): after a burst, no
/// sample of the 60 seconds of silence is subnormal, and the Plate and the Freeverb are at their floor by the end (the
/// Plate's dither of 5e-14, kept as the original keeps it, and the Freeverb's silence). The steel plate rings on at its
/// own level, as the original does (the original rendered for 70 seconds on the same burst: the same shape).
#[test]
fn the_tails_go_to_silence_without_denormals() {
    let frames = 48_000 * 70;
    let mut input = vec![[0.0f32; 2]; frames];
    let burst = make_input(Input::Burst, 2400);
    for (f, b) in input.iter_mut().zip(&burst) {
        *f = [b[0], b[0]];
    }
    for model in MODEL_KEYS {
        let out = render_with(model, &[], input.clone());
        let subnormal = out[10 * 48_000..].iter().flatten().filter(|x| **x != 0.0 && !x.is_normal()).count();
        let last = out[frames - 256..].iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        eprintln!("plate family {model}: {subnormal} subnormal samples after 10 s, last block peak {last:e}");
        assert_eq!(subnormal, 0, "{model}: {subnormal} subnormal samples in the tail");
        if model != "steelPlate" {
            assert!(last < 1e-10, "{model}: the tail is not at the floor at the end: {last:e}");
        }
    }
}

/// A change of the steel plate's time is a crossfade to a fresh engine: before the change the output is the default
/// plate's exactly, and once the crossfade is over (100 ms) it is a plate built at the new time, fed the same input from
/// the change on, exactly; no sample step at the change is bigger than the output's own (the sweep test)
#[test]
fn a_time_change_crossfades_to_a_fresh_plate() {
    let src: Vec<[f32; 2]> = make_input(Input::Sine, 96_000).iter().map(|f| [f[0], f[0]]).collect();
    let at = 48_012;
    let out = render_timed("steelPlate", &[], src.clone(), &[change("plTime", 8.0, at as u64)]);
    let default = render_with("steelPlate", &[], src[..at].to_vec());
    assert!(out[..at] == default[..], "the plate speaks differently before the change");
    let fresh = render_with("steelPlate", &[("plTime", 8.0)], src[at..].to_vec());
    let fade = (STEEL_FADE_S_FRAMES) as usize;
    let worst = (fade..fresh.len())
        .map(|n| (out[at + n][0] - fresh[n][0]).abs().max((out[at + n][1] - fresh[n][1]).abs()))
        .fold(0.0f32, f32::max);
    eprintln!("plate family steelPlate time change: {worst:e} from a fresh plate after the 100 ms crossfade");
    assert!(worst < 1e-6, "after the crossfade the plate is {worst:e} from a fresh one at the new time");
}
