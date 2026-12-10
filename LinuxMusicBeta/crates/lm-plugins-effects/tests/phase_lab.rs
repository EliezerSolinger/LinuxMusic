//! Phase Lab: the contract, the A/B of each mode against its original (the compiled LADSPA plugins of the legacy sets,
//! run by `tools/ladspa-ab/render`; the references in `tests/data/phaselab/ab/`, their commands in its README), and what
//! the unit adds (the tempo lock, the stereo offset, the mix, every mode audible at its defaults).
//!
//! The A/B inputs are made here (`make_input`) and written to the renderer as they are, so both see the same bits:
//! `LM_PHASELAB_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test phase_lab write_references_inputs` writes them
//! with `commands.txt`, the renderer's command lines.

lm_plugin::contract_tests!(lm_plugins_effects::phase_lab::DESCRIPTOR, "phaselab");

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry, StateView};
use lm_plugins_effects::phase_lab::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

mod measure;
use measure::change;

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (19 KB a case, mono)
const FRAMES: usize = 4_800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// The largest difference of the blocks' levels, dB, over the blocks of the reference that carry a signal
fn block_energy_db(port: &[f32], reference: &[f32]) -> f64 {
    let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / v.len() as f64).sqrt();
    port.chunks(800)
        .zip(reference.chunks(800))
        .filter(|(_, r)| rms(r) > 1e-3)
        .map(|(p, r)| (20.0 * (rms(p) / rms(r)).log10()).abs())
        .fold(0.0, f64::max)
}
const LIB: &str = "/Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa";

/// The unit's defaults, by key (checked against the schema by `the_defaults_are_the_schemas`)
const DEFAULTS: [(&str, f64); 18] = [
    ("rate", 1.0),
    ("fractalRate", 0.25),
    ("lfoRate", 2.0),
    ("depth", 50.0),
    ("feedback", 0.5),
    ("spread", 1.0),
    ("attack", 0.25),
    ("decay", 0.25),
    ("mix", 50.0),
    ("stereo", 0.0),
    ("freq1", 5000.75),
    ("freq2", 10_000.5),
    ("freq3", 15_000.2),
    ("freq4", 20_000.0),
    ("fb1", 0.0),
    ("fb2", 0.0),
    ("fb3", 0.0),
    ("fb4", 0.0),
];

fn default_of(key: &str) -> f64 {
    DEFAULTS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap()
}

/// The test signals: a tone, a sweep, fixed-seed noise, noise near full scale, noise in bursts
#[derive(Clone, Copy, Debug)]
enum Input {
    Tone,
    Sweep,
    Noise,
    Hot,
    Burst,
}

/// xorshift noise in [-1, 1), the same on every run
struct Xorshift(u32);

impl Xorshift {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / 2_147_483_648.0 - 1.0
    }
}

/// The input of a case, mono, `FRAMES` frames
fn make_input(input: Input) -> Vec<f32> {
    let mut noise = Xorshift(0x2468_ACE1);
    (0..FRAMES)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            match input {
                Input::Tone => 0.5 * (std::f32::consts::TAU * 1000.0 * t).sin(),
                Input::Sweep => {
                    // 20 Hz to 8 kHz over the case, the phase integrated
                    let tf = f64::from(t);
                    let total = FRAMES as f64 / f64::from(RATE);
                    let phase = std::f64::consts::TAU * (20.0 * tf + (8_000.0 - 20.0) * tf * tf / (2.0 * total));
                    (0.5 * phase.sin()) as f32
                }
                Input::Noise => 0.3 * noise.next(),
                Input::Hot => 0.9 * noise.next(),
                // 25 ms of noise, 25 ms of silence
                Input::Burst => {
                    let x = 0.5 * noise.next();
                    if (n / 1200) % 2 == 0 { x } else { 0.0 }
                }
            }
        })
        .collect()
}

/// One A/B case: the unit's mode, its input, and the settings it changes from the defaults (the keys of the unit)
struct Case {
    name: &'static str,
    mode: &'static str,
    input: Input,
    params: &'static [(&'static str, f64)],
}

const CASES: [Case; 18] = [
    Case { name: "sine_defaults", mode: "sine", input: Input::Tone, params: &[] },
    Case {
        name: "sine_sweep",
        mode: "sine",
        input: Input::Sweep,
        params: &[("rate", 6.0), ("depth", 100.0), ("spread", 0.5), ("feedback", 0.9)],
    },
    Case {
        name: "sine_hot",
        mode: "sine",
        input: Input::Hot,
        params: &[("rate", 0.3), ("depth", 80.0), ("spread", 1.8), ("feedback", 0.6)],
    },
    Case { name: "fractal_defaults", mode: "fractal", input: Input::Tone, params: &[] },
    Case {
        name: "fractal_fast",
        mode: "fractal",
        input: Input::Noise,
        params: &[("fractalRate", 0.9), ("depth", 100.0), ("spread", 0.3), ("feedback", 0.9)],
    },
    Case {
        name: "fractal_hot",
        mode: "fractal",
        input: Input::Hot,
        params: &[("fractalRate", 0.5), ("depth", 60.0), ("spread", 1.5), ("feedback", 0.4)],
    },
    Case { name: "envelope_defaults", mode: "envelope", input: Input::Burst, params: &[("mix", 100.0)] },
    Case {
        name: "envelope_fast",
        mode: "envelope",
        input: Input::Burst,
        params: &[
            ("attack", 0.01),
            ("decay", 0.3),
            ("depth", 100.0),
            ("feedback", -0.5),
            ("spread", 2.0),
            ("mix", 100.0),
        ],
    },
    Case {
        name: "envelope_hot",
        mode: "envelope",
        input: Input::Hot,
        params: &[
            ("attack", 0.05),
            ("decay", 0.05),
            ("depth", 30.0),
            ("feedback", 0.9),
            ("spread", 0.2),
            ("mix", 100.0),
        ],
    },
    Case { name: "fourpole_defaults", mode: "fourPole", input: Input::Noise, params: &[("mix", 100.0)] },
    Case {
        name: "fourpole_low",
        mode: "fourPole",
        input: Input::Noise,
        params: &[
            ("freq1", 300.0),
            ("freq2", 900.0),
            ("freq3", 2700.0),
            ("freq4", 7000.0),
            ("fb1", 0.3),
            ("fb2", 0.6),
            ("fb3", -0.4),
            ("fb4", 0.8),
            ("mix", 100.0),
        ],
    },
    Case {
        name: "fourpole_hot",
        mode: "fourPole",
        input: Input::Hot,
        params: &[
            ("freq1", 40.0),
            ("freq2", 200.0),
            ("freq3", 1000.0),
            ("freq4", 15_000.0),
            ("fb1", 0.9),
            ("fb2", -0.9),
            ("fb3", 0.5),
            ("fb4", 0.0),
            ("mix", 100.0),
        ],
    },
    Case { name: "lfo_defaults", mode: "lfo", input: Input::Tone, params: &[("mix", 100.0)] },
    Case {
        name: "lfo_fast",
        mode: "lfo",
        input: Input::Tone,
        params: &[("lfoRate", 25.0), ("depth", 100.0), ("feedback", 0.8), ("spread", 0.5), ("mix", 100.0)],
    },
    Case {
        name: "lfo_slow",
        mode: "lfo",
        input: Input::Sweep,
        params: &[("lfoRate", 0.3), ("depth", 60.0), ("feedback", -0.5), ("spread", 2.0), ("mix", 100.0)],
    },
    Case {
        name: "lfo_hot",
        mode: "lfo",
        input: Input::Hot,
        params: &[("lfoRate", 7.3), ("depth", 40.0), ("feedback", 0.95), ("mix", 100.0)],
    },
    Case {
        name: "lfo_burst",
        mode: "lfo",
        input: Input::Burst,
        params: &[("lfoRate", 1.2), ("depth", 70.0), ("mix", 100.0)],
    },
    Case { name: "fractal_burst", mode: "fractal", input: Input::Burst, params: &[("depth", 90.0)] },
];

/// The keys of a mode's original, with the renderer's port names and the mapping of our units to the originals' units:
/// (library, label, the ports as (port name, our key, scale)). Our depth and mix are percentages.
fn original(mode: &str) -> (&'static str, &'static str, &'static [(&'static str, &'static str, f64)]) {
    match mode {
        "sine" => (
            "caps.so",
            "PhaserI",
            &[
                ("rate (Hz)", "rate", 1.0),
                ("depth", "depth", 0.01),
                ("spread", "spread", 1.0),
                ("feedback", "feedback", 1.0),
            ],
        ),
        "fractal" => (
            "caps.so",
            "PhaserII",
            &[
                ("rate", "fractalRate", 1.0),
                ("depth", "depth", 0.01),
                ("spread", "spread", 1.0),
                ("feedback", "feedback", 1.0),
            ],
        ),
        "envelope" => (
            "phasers_1217.so",
            "autoPhaser",
            &[
                ("Attack time (s)", "attack", 1.0),
                ("Decay time (s)", "decay", 1.0),
                ("Modulation depth", "depth", 0.01),
                ("Feedback", "feedback", 1.0),
                ("Spread (octaves)", "spread", 1.0),
            ],
        ),
        "fourPole" => (
            "phasers_1217.so",
            "fourByFourPole",
            &[
                ("Frequency 1", "freq1", 1.0),
                ("Feedback 1", "fb1", 1.0),
                ("Frequency 2", "freq2", 1.0),
                ("Feedback 2", "fb2", 1.0),
                ("Frequency 3", "freq3", 1.0),
                ("Feedback 3", "fb3", 1.0),
                ("Frequency 4", "freq4", 1.0),
                ("Feedback 4", "fb4", 1.0),
            ],
        ),
        "lfo" => (
            "phasers_1217.so",
            "lfoPhaser",
            &[
                ("LFO rate (Hz)", "lfoRate", 1.0),
                ("LFO depth", "depth", 0.01),
                ("Feedback", "feedback", 1.0),
                ("Spread (octaves)", "spread", 1.0),
            ],
        ),
        other => panic!("no original for {other}"),
    }
}

/// The value of a key in a case: the case's own, else the default
fn value(case: &Case, key: &str) -> f64 {
    case.params.iter().rev().find(|(k, _)| *k == key).map_or_else(|| default_of(key), |(_, v)| *v)
}

/// The renderer's settings of a case: every port of its original, with the case's values
fn renderer_settings(case: &Case) -> Vec<(&'static str, String)> {
    original(case.mode).2.iter().map(|(port, key, scale)| (*port, format!("{}", value(case, key) * scale))).collect()
}

/// The unit's output for a mono `input` in both channels, with `mode`, `sync` and `params` over the defaults
fn render(mode: &str, sync: &str, params: &[(&str, f64)], input: &[[f32; 2]]) -> Vec<[f32; 2]> {
    render_events(mode, sync, params, input, &[])
}

/// [`render`] with parameters changing while it plays (`events`, the frames of `measure::change`)
fn render_events(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: &[[f32; 2]],
    events: &[Timed],
) -> Vec<[f32; 2]> {
    thread_local! {
        static INPUT: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
    }
    INPUT.with(|i| *i.borrow_mut() = input.to_vec());
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state =
        Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode)).with("sync", Value::text(sync));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |frame, ch, _| {
        INPUT.with(|i| i.borrow().get(frame as usize).map_or(0.0, |f| f[ch.min(1)]))
    });
    let out = bench.render(input.len(), 256, events, false);
    out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect()
}

fn stereo(mono: &[f32]) -> Vec<[f32; 2]> {
    mono.iter().map(|x| [*x, *x]).collect()
}

fn reference_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/phaselab/ab").join(format!("{name}.f32"))
}

fn read_f32(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The residue of the port against the reference, in dB under the reference's peak
fn residue_db(port: &[f32], reference: &[f32]) -> f64 {
    assert_eq!(port.len(), reference.len());
    let peak = reference.iter().fold(0.0f64, |m, x| m.max(f64::from(x.abs())));
    let diff = port.iter().zip(reference).fold(0.0f64, |m, (p, r)| m.max(f64::from((p - r).abs())));
    20.0 * (diff.max(1e-30) / peak).log10()
}

/// Each mode, case by case, sample against sample with its original (mono: the left side of the unit against the
/// one-channel reference), the residue at least 90 dB under the reference's peak
#[test]
fn the_port_matches_the_original_on_every_case() {
    let mut failed = Vec::new();
    for case in &CASES {
        let input = make_input(case.input);
        // the renderer clamps a control to its port's range: the CAPS feedback is 0 to 0.999 in the original
        if matches!(case.mode, "sine" | "fractal") {
            assert!(value(case, "feedback") >= 0.0, "{}: the original's feedback range is 0 to 0.999", case.name);
        }
        if matches!(case.mode, "envelope" | "fourPole" | "lfo") {
            assert!(case.params.iter().any(|(k, v)| *k == "mix" && *v == 100.0), "{}: the mix must be 100", case.name);
        }
        let port = render(case.mode, "free", case.params, &stereo(&input));
        let left: Vec<f32> = port.iter().map(|f| f[0]).collect();
        let reference = read_f32(&reference_path(case.name));
        let peak = reference.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let db = residue_db(&left, &reference);
        eprintln!("phaselab {}: residue {db:.1} dB (peak {peak:.4})", case.name);
        if db > -FLOOR_DB {
            failed.push(format!("{}: residue {db:.1} dB", case.name));
        }
        if case.mode == "envelope" {
            let energy = block_energy_db(&left, &reference);
            assert!(energy < 0.01, "{}: the block energies differ by {energy:.3} dB", case.name);
        }
    }
    assert!(failed.is_empty(), "above the floor: {failed:?}");
}

/// Every mode, at its defaults, is heard: the output is not the input (the phasers' sweep and feedback change the
/// sound, the mix puts the wet against the dry)
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for mode in ["sine", "fractal", "envelope", "fourPole", "lfo"] {
        let input = make_input(Input::Noise);
        let out = render(mode, "free", &[], &stereo(&input));
        let diff: f64 = out.iter().zip(&input).map(|(f, x)| f64::from((f[0] - x).powi(2))).sum::<f64>().sqrt();
        let dry: f64 = input.iter().map(|x| f64::from(x * x)).sum::<f64>().sqrt();
        let ratio = diff / dry;
        eprintln!("phaselab {mode} at its defaults: the output differs from the dry by {ratio:.3} of its level");
        assert!(ratio > 0.1, "{mode}: at its defaults the unit does nothing audible ({ratio:.4})");
    }
}

/// The modes with a mix give the dry signal at 0 % (the wet is off), so the unit can sit in a chain
#[test]
fn the_mix_at_zero_is_the_dry_signal() {
    for mode in ["envelope", "fourPole", "lfo"] {
        let input = make_input(Input::Hot);
        let out = render(mode, "free", &[("mix", 0.0)], &stereo(&input));
        let worst = out.iter().zip(&input).fold(0.0f32, |m, (f, x)| m.max((f[0] - x).abs()));
        assert!(worst < 1e-6, "{mode}: at mix 0 the output is off the dry by {worst}");
    }
}

/// The tempo lock: a quarter note at 120 BPM (one LFO cycle per beat, 24000 frames), on a signal that repeats every
/// 24000 frames too, repeats its output: the sweep is in step with the bar. Free, the same LFO is not in step
#[test]
fn the_lfo_locks_to_the_tempo() {
    const PERIOD: usize = 24_000;
    let input: Vec<[f32; 2]> = (0..4 * PERIOD)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let x = 0.3 * (std::f32::consts::TAU * 1000.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 500.0 * t).sin();
            [x, x]
        })
        .collect();
    let params = [("depth", 100.0), ("feedback", 0.6), ("spread", 1.0), ("mix", 100.0)];
    let locked = render("lfo", "quarter", &params, &input);
    let mut worst_locked = 0.0f32;
    let mut worst_free = 0.0f32;
    let free = render("lfo", "free", &params, &input);
    for n in 2 * PERIOD..3 * PERIOD {
        worst_locked = worst_locked.max((locked[n][0] - locked[n + PERIOD][0]).abs());
        worst_free = worst_free.max((free[n][0] - free[n + PERIOD][0]).abs());
    }
    eprintln!("phaselab tempo lock: repeat error {worst_locked:.2e} (free {worst_free:.2e})");
    assert!(worst_locked < 2e-3, "locked: the output repeats to {worst_locked}");
    assert!(worst_free > 10.0 * worst_locked.max(1e-6), "free: the same repeat must not hold ({worst_free})");
}

/// The stereo offset: at 0 the two sides are the same sound; at 90 degrees the right side trails the left
#[test]
fn the_right_side_trails_the_left_by_the_stereo_offset() {
    let input = make_input(Input::Tone);
    let same = render("lfo", "free", &[("depth", 100.0), ("mix", 100.0), ("stereo", 0.0)], &stereo(&input));
    let apart = render("lfo", "free", &[("depth", 100.0), ("mix", 100.0), ("stereo", 90.0)], &stereo(&input));
    let gap = |o: &[[f32; 2]]| o.iter().fold(0.0f32, |m, f| m.max((f[0] - f[1]).abs()));
    assert_eq!(gap(&same), 0.0, "at 0 degrees the sides must be the same");
    assert!(gap(&apart) > 0.05, "at 90 degrees the sides must differ ({})", gap(&apart));
}

/// The defaults of the test are the schema's (the A/B cases and the audible test rely on them)
#[test]
fn the_defaults_are_the_schemas() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let complete = registry.complete(DESCRIPTOR.id, &Value::empty_object()).unwrap();
    let view = StateView::new(&complete);
    for (key, default) in DEFAULTS {
        let got = f64::from(view.param_f32(key).unwrap());
        assert!((got - default).abs() < 1e-3 * default.abs().max(1.0), "{key}: schema {got}, test {default}");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_PHASELAB_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in &CASES {
        let bytes: Vec<u8> = make_input(case.input).iter().flat_map(|x| x.to_le_bytes()).collect();
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let (lib, label, _) = original(case.mode);
        let mut line = format!("render {LIB}/{lib} {label} 48000 {0}.in.f32 {0}.f32", case.name);
        for (port, value) in renderer_settings(case) {
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// Temporary diagnostic: dumps the port's left output of a case (LM_PHASELAB_DUMP=<case>:<path>)
#[test]
fn dump_case_for_diagnosis() {
    let Ok(spec) = std::env::var("LM_PHASELAB_DUMP") else { return };
    let (name, path) = spec.split_once(':').unwrap();
    let case = CASES.iter().find(|c| c.name == name).unwrap();
    let input = make_input(case.input);
    let port = render(case.mode, "free", case.params, &stereo(&input));
    let bytes: Vec<u8> = port.iter().map(|f| f[0]).flat_map(|x| x.to_le_bytes()).collect();
    fs::write(path, bytes).unwrap();
}

/// The largest step between two samples
fn largest_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// A control swept during a tone glides: the output's steps across the sweep are no larger than the steps the
/// output takes at rest, at either end of the sweep or on the tone itself (a jump of a control would step further)
#[test]
fn a_swept_control_glides() {
    let input = stereo(&make_input(Input::Tone));
    let tone_step = largest_step(&make_input(Input::Tone));
    let sweeps: [(&str, &str, f64); 8] = [
        ("sine", "depth", 100.0),
        ("sine", "feedback", 0.9),
        ("envelope", "depth", 100.0),
        ("fractal", "spread", 2.0),
        ("fourPole", "freq1", 200.0),
        ("fourPole", "fb2", 0.9),
        ("lfo", "stereo", 180.0),
        ("lfo", "mix", 100.0),
    ];
    for (mode, key, to) in sweeps {
        let at = 2_400;
        let swept = render_events(mode, "free", &[], &input, &[change(&DESCRIPTOR, key, to as f32, at)]);
        let left: Vec<f32> = swept.iter().map(|f| f[0]).collect();
        let from = render(mode, "free", &[], &input);
        let from: Vec<f32> = from.iter().map(|f| f[0]).collect();
        let end = render(mode, "free", &[(key, to)], &input);
        let end: Vec<f32> = end.iter().map(|f| f[0]).collect();
        let worst = largest_step(&left);
        let at_rest = largest_step(&from).max(largest_step(&end)).max(tone_step);
        eprintln!("phaselab {mode} {key} swept: largest step {worst:.5} (at rest {at_rest:.5})");
        assert!(
            worst <= at_rest * 1.05,
            "{mode} {key}: a sample step of {worst} while swept (at rest {at_rest})"
        );
    }
}
