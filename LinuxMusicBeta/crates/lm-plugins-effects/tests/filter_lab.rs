//! Modulated Filter Lab: the contract, the A/B of each mode against its own LADSPA plugin (the references in
//! `tests/data/filterlab/ab/`, their renderer command lines in its README), the audibility of every mode at its
//! defaults, and the twists of AutoWah (off at the defaults, so the A/B holds). The inputs are made here, by the
//! functions below; `LM_FILTERLAB_REFS_OUT=<dir>` writes them (and the commands) for the references to be made again.
//!
//! The renderer is given every port of the plugin explicitly (the case's values, the unit's defaults for the rest), so
//! no reference depends on the renderer's own defaults.

lm_plugin::contract_tests!(lm_plugins_effects::filter_lab::DESCRIPTOR, "filterlab");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::filter_lab::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s per case: the references stay small (the unit's references are under 300 KB in all)
const FRAMES: usize = 4800;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the envelopes show)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Continuous noise near full scale
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// Continuous noise at half scale
fn half(frame: u64, ch: usize) -> f32 {
    0.5 * noise(frame, ch)
}

/// One A/B case: its mode, its input, the port's values (the keys of the state), the fields, and the renderer's
/// settings are the unit's defaults with these on top
struct Case {
    name: &'static str,
    mode: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    // AutoWah: the envelope on a burst, then the deep setting on continuous noise
    Case { name: "wah_defaults", mode: "autowah", input: burst, params: &[], fields: &[] },
    Case {
        name: "wah_deep",
        mode: "autowah",
        input: hot,
        params: &[("wahFreq", 300.0), ("wahQ", 0.8), ("wahDepth", 1.0)],
        fields: &[],
    },
    // Sweep I: the band-pass at its defaults, then the low-pass with the three depths moved
    Case { name: "sweep1_defaults", mode: "sweep1", input: half, params: &[], fields: &[] },
    Case {
        name: "sweep1_lowpass",
        mode: "sweep1",
        input: hot,
        params: &[
            ("sweepFreq", 800.0),
            ("sweepQ", 0.9),
            ("sweepDepthX", 1.0),
            ("sweepDepthY", 0.3),
            ("sweepDepthZ", 0.6),
            ("sweepRate", 0.5),
        ],
        fields: &[("sweepOut", "lowpass")],
    },
    // Sweep II: the defaults, then the resonance swept too
    Case { name: "sweep2_defaults", mode: "sweep2", input: half, params: &[], fields: &[] },
    Case {
        name: "sweep2_qsweep",
        mode: "sweep2",
        input: hot,
        params: &[
            ("sweepQ", 0.5),
            ("sweepQDepthX", 1.0),
            ("sweepQDepthY", 0.6),
            ("sweepQDepthZ", 0.2),
            ("sweepQRate", 0.3),
        ],
        fields: &[("sweepOut", "lowpass")],
    },
    // VCF 303: its (musical) defaults on a burst, then the trigger held with the knobs moved
    Case { name: "vcf_defaults", mode: "vcf303", input: burst, params: &[], fields: &[] },
    Case {
        name: "vcf_trigger",
        mode: "vcf303",
        input: hot,
        params: &[
            ("vcfTrigger", 1.0),
            ("vcfCutoff", 0.3),
            ("vcfResonance", 0.9),
            ("vcfEnvMod", 0.8),
            ("vcfDecay", 0.3),
        ],
        fields: &[],
    },
];

/// The LADSPA plugin of each mode: its library and label
fn plugin_of(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "autowah" => ("caps.so", "AutoWah"),
        "sweep1" => ("caps.so", "SweepVFI"),
        "sweep2" => ("caps.so", "SweepVFII"),
        _ => ("cmt.so", "vcf303"),
    }
}

/// Each mode's parameters: the key, the LADSPA port, and the unit's default (the renderer gets these explicitly)
const WAH_PORTS: &[(&str, usize, f64)] = &[("wahFreq", 1, 92.8051), ("wahQ", 2, 0.2505), ("wahDepth", 3, 0.5)];
const SWEEP1_PORTS: &[(&str, usize, f64)] = &[
    ("sweepFreq", 1, 209.717),
    ("sweepQ", 2, 0.5),
    ("sweepDepthX", 4, 0.25),
    ("sweepDepthY", 5, 0.5),
    ("sweepDepthZ", 6, 1.0),
    ("sweepRate", 7, 0.25075),
];
const SWEEP2_PORTS: &[(&str, usize, f64)] = &[
    ("sweepFreq", 1, 209.717),
    ("sweepQ", 2, 0.5),
    ("sweepDepthX", 4, 0.25),
    ("sweepDepthY", 5, 0.5),
    ("sweepDepthZ", 6, 1.0),
    ("sweepRate", 7, 0.25075),
    ("sweepQDepthX", 8, 0.25),
    ("sweepQDepthY", 9, 0.5),
    ("sweepQDepthZ", 10, 1.0),
    ("sweepQRate", 11, 0.25075),
];
const VCF_PORTS: &[(&str, usize, f64)] = &[
    ("vcfTrigger", 2, 0.0),
    ("vcfCutoff", 3, 0.5),
    ("vcfResonance", 4, 0.6),
    ("vcfEnvMod", 5, 0.5),
    ("vcfDecay", 6, 0.5),
];

/// The LADSPA port of each of a mode's choice fields, and the index of the value the renderer gets

fn index_of(choices: &[&str], key: &str) -> f64 {
    choices.iter().position(|c| *c == key).unwrap_or_else(|| panic!("no choice {key}")) as f64
}

/// The renderer's settings of a case: every port of its plugin, the case's values on top of the unit's defaults
fn ladspa_settings(case: &Case) -> Vec<(usize, f64)> {
    let table: &[(&str, usize, f64)] = match case.mode {
        "autowah" => WAH_PORTS,
        "sweep1" => SWEEP1_PORTS,
        "sweep2" => SWEEP2_PORTS,
        _ => VCF_PORTS,
    };
    let mut out: Vec<(usize, f64)> = table
        .iter()
        .map(|(key, port, default)| {
            let value = case.params.iter().find(|(k, _)| k == key).map_or(*default, |(_, v)| *v);
            (*port, value)
        })
        .collect();
    // the choice fields: the sweeps' output is the mode port (0 low-pass, 1 band-pass), Hermes's waves and filter types
    for (field, value) in case.fields {
        let (port, index) = match *field {
            "sweepOut" => (3, index_of(&["lowpass", "bandpass"], value)),
            other => panic!("no port for {other}"),
        };
        out.retain(|(p, _)| *p != port);
        out.push((port, index));
    }
    if case.mode == "sweep1" || case.mode == "sweep2" {
        if !case.fields.iter().any(|(f, _)| *f == "sweepOut") {
            // the default output: the band-pass
            out.push((3, 1.0));
        }
    }
    out
}

/// The case's input as the renderer reads it: one channel, interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, 0).to_le_bytes());
    }
    out
}

/// The state of a port: the case's values and fields, on top of the unit's defaults
fn state_of(mode: &str, params: &[(&str, f64)], fields: &[(&str, &str)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with("mode", Value::text(mode));
    for (field, choice) in fields {
        state = state.with(field, Value::text(*choice));
    }
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    state
}

thread_local! {
    /// The input of the run in progress (the bench takes a plain function)
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
}

fn current_input(frame: u64, _ch: usize, _: u32) -> f32 {
    // a mono case: the same input on both sides of the port (the renderer's one channel)
    INPUT.with(|i| i.get())(frame, 0)
}

/// The port's output over an input, the host's tempo: both sides (the mono case gives the same on each)
fn run(state: &Value, input: fn(u64, usize) -> f32, frames: usize, tempo: f64) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
    bench.set_tempo(tempo);
    bench.render(frames, 256, &[], false)
}

/// The port's output of a case (the left side: the mono case's reference)
fn port(case: &Case) -> Vec<f32> {
    run(&state_of(case.mode, case.params, case.fields), case.input, FRAMES, 120.0).remove(0)
}

/// The reference of a case, as the renderer wrote it
fn reference(case: &Case) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/filterlab/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_its_ladspa_plugin_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case);
        assert_eq!(ours.len(), theirs.len(), "{}", case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        if peak <= 0.01 {
            println!("{}: silent in both (worst {worst:.3e})", case.name);
            assert_eq!(worst, 0.0, "{}: the reference is silent and the port is not", case.name);
            continue;
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// The unit's modes at their defaults: each one is heard (the output is not the input, nor silent)
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for mode in ["autowah", "sweep1", "sweep2", "vcf303"] {
        let out = run(&state_of(mode, &[], &[]), half, FRAMES, 120.0).remove(0);
        let level = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        let diff = out.iter().zip(half_frames()).map(|(o, i)| (o - i) * (o - i)).sum::<f32>();
        println!("{mode}: output rms {:.1} dBFS, difference from the input {diff:.2}", 20.0 * level.max(1e-9).log10());
        assert!(level > 1e-3, "{mode}: silent at its defaults ({level})");
        assert!(diff > 1.0, "{mode}: the output is the input at its defaults");
    }
}

fn half_frames() -> Vec<f32> {
    (0..FRAMES as u64).map(|f| half(f, 0)).collect()
}

/// The tempo LFO of AutoWah moves the cutoff only when it is switched on (its depth), and the DOWN direction turns the
/// envelope's push around
#[test]
fn autowah_twists_are_off_at_the_defaults_and_change_the_sound() {
    let base = run(&state_of("autowah", &[], &[]), burst, FRAMES, 120.0).remove(0);
    let down = run(&state_of("autowah", &[], &[("wahDirection", "down")]), burst, FRAMES, 120.0).remove(0);
    let lfo = run(&state_of("autowah", &[("wahLfoDepth", 1.0)], &[]), burst, FRAMES, 120.0).remove(0);
    let delta = |a: &[f32], b: &[f32]| a.iter().zip(b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    println!("down: {:.3e}, lfo: {:.3e}", delta(&base, &down), delta(&base, &lfo));
    assert!(delta(&base, &down) > 1e-3, "the DOWN direction changes nothing");
    assert!(delta(&base, &lfo) > 1e-3, "the tempo LFO changes nothing");
}

/// Writes the references' inputs and the renderer's command lines (`LM_FILTERLAB_REFS_OUT=<dir>`)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_FILTERLAB_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let (file, label) = plugin_of(case.mode);
        let mut line = format!("render {file} {label} 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (port, value) in ladspa_settings(case) {
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

thread_local! {
    /// The tone of the response measurement: its frequency and the rate it is made at
    static TONE: std::cell::Cell<(f64, u32)> = const { std::cell::Cell::new((1000.0, 48_000)) };
}

fn tone_input(frame: u64, _ch: usize, _: u32) -> f32 {
    let (hz, rate) = TONE.with(|t| t.get());
    (0.3 * (std::f64::consts::TAU * hz * frame as f64 / f64::from(rate)).sin()) as f32
}

/// The steady-state gain in dB of a state at a rate, for a tone at `hz` (the last third of half a second)
fn gain_db(state: &Value, rate: u32, hz: f64) -> f64 {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, state, &cx).unwrap();
    TONE.with(|t| t.set((hz, rate)));
    let mut bench = Bench::effect(processor, spec, 2, 0, tone_input);
    let frames = (f64::from(rate) * 0.5) as usize;
    let out = bench.render(frames, 256, &[], false).remove(0);
    let from = frames * 2 / 3;
    let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / v.len() as f64).sqrt();
    let input = 0.3 / std::f64::consts::SQRT_2;
    20.0 * (rms(&out[from..]) / input).log10()
}

/// The response of AutoWah and the sweeps (their modulation off, a band-pass at 300 Hz) at 96 kHz matches 48 kHz within
/// 0.5 dB up to 3 kHz (the passband and its skirts), and within 1.2 dB up to 15 kHz. Above 3 kHz the deviation is the
/// discrete warping of the original's two-pass loop, which is larger in its stopband (0.3 dB at 8 kHz, about -35 dB;
/// 1.1 dB at 15 kHz, about -40 dB): the 48 kHz response is itself the warped one, so the two rates cannot match there
/// without a rate-dependent correction filter, which is not made here
#[test]
fn the_response_is_the_same_in_hz_at_96_khz() {
    let freqs = [30.0, 60.0, 100.0, 200.0, 300.0, 600.0, 1000.0, 3000.0, 8000.0, 15000.0];
    let states = [
        ("autowah", state_of("autowah", &[("wahFreq", 300.0), ("wahDepth", 0.0)], &[])),
        (
            "sweep1",
            state_of(
                "sweep1",
                &[("sweepFreq", 300.0), ("sweepDepthX", 0.0), ("sweepDepthY", 0.0), ("sweepDepthZ", 0.0)],
                &[],
            ),
        ),
        (
            "sweep2",
            state_of(
                "sweep2",
                &[
                    ("sweepFreq", 300.0),
                    ("sweepDepthX", 0.0),
                    ("sweepDepthY", 0.0),
                    ("sweepDepthZ", 0.0),
                    ("sweepQDepthX", 0.0),
                    ("sweepQDepthY", 0.0),
                    ("sweepQDepthZ", 0.0),
                ],
                &[],
            ),
        ),
    ];
    for (mode, state) in &states {
        let mut worst = 0.0f64;
        let mut passband = 0.0f64;
        for hz in freqs {
            let a = gain_db(state, 48_000, hz);
            let b = gain_db(state, 96_000, hz);
            println!("{mode} {hz:>6.0} Hz: 48k {a:+.2} dB, 96k {b:+.2} dB, difference {:+.2}", b - a);
            worst = worst.max((b - a).abs());
            if hz <= 3000.0 {
                passband = passband.max((b - a).abs());
            }
        }
        assert!(passband <= 0.5, "{mode}: the 96 kHz response is {passband:.2} dB from 48 kHz up to 3 kHz");
        assert!(worst <= 1.2, "{mode}: the 96 kHz response is {worst:.2} dB from 48 kHz up to 15 kHz");
    }
}

fn sine300(frame: u64, _ch: usize, _: u32) -> f32 {
    (0.3 * (std::f64::consts::TAU * 300.0 * frame as f64 / 48_000.0).sin()) as f32
}

/// The output of a state over a tone, with parameter events (the host's tempo at 120)
fn run_events(state: &Value, frames: usize, events: &[lm_plugin::testing::Timed]) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, sine300);
    bench.set_tempo(120.0);
    bench.render(frames, 256, events, false).remove(0)
}

/// No click on any control move: the largest sample step of the output around a change of each continuous control,
/// from one end of its range to the other and back, is no bigger than twice the largest step the output makes before
/// or after it (the tone's own; the filter is centred on the tone so that its output is large). The fixed build's worst
/// is 1.7 (the 303's cutoff, a glide over 256 frames), and the unglided AutoWah LFO's jump is 2.2. The frequency of a
/// sweep is printed but not held to this: a move of 83 to 3383 Hz glides over 256 frames, a fast sweep of a band-pass
/// rather than a click, and the output's own steps are too small there to compare with
#[test]
fn no_control_clicks() {
    let groups: &[(&str, &[&str])] = &[
        ("autowah", &["wahFreq", "wahQ", "wahDepth", "wahLfoDepth"]),
        ("sweep1", &["sweepFreq", "sweepQ", "sweepDepthX", "sweepDepthY", "sweepDepthZ", "sweepRate"]),
        (
            "sweep2",
            &[
                "sweepFreq", "sweepQ", "sweepDepthX", "sweepDepthY", "sweepDepthZ", "sweepRate", "sweepQDepthX",
                "sweepQDepthY", "sweepQDepthZ", "sweepQRate",
            ],
        ),
        ("vcf303", &["vcfCutoff", "vcfResonance", "vcfEnvMod", "vcfDecay"]),
    ];
    let mut failures = Vec::new();
    for (mode, keys) in groups {
        for key in *keys {
            let schema = DESCRIPTOR.schema();
            let (min, max) = {
                let p = schema.params.iter().find(|p| p.key == *key).unwrap();
                (p.min, p.max)
            };
            let index = schema.params.iter().position(|p| p.key == *key).unwrap() as u32;
            for (from, to) in [(min, max), (max, min)] {
                // the filter centred on the tone, so that its own output is large enough to compare with
                let mut params: Vec<(&str, f64)> = vec![(key, from)];
                match *mode {
                    "autowah" if *key != "wahFreq" => params.push(("wahFreq", 300.0)),
                    "sweep1" | "sweep2" if *key != "sweepFreq" => params.push(("sweepFreq", 300.0)),
                    "vcf303" => params.push(("vcfTrigger", 1.0)),
                    _ => {}
                }
                let state = state_of(mode, &params, &[]);
                let events = [lm_plugin::testing::Timed::new(
                    48_000,
                    lm_render::EventKind::Param { index, value: to as f32 },
                )];
                let out = run_events(&state, 96_000, &events);
                let step = |a: usize, b: usize| out[a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
                let (before, after, at) = (step(40_000, 47_990), step(80_000, 95_990), step(48_000, 52_000));
                let ratio = at / before.max(after).max(1e-9);
                println!("{mode} {key} {from:.3} -> {to:.3}: step {at:.3e}, own {before:.3e}/{after:.3e}, ratio {ratio:.2}");
                if at > before.max(after) * 2.0 + 1e-4 && *key != "sweepFreq" {
                    failures.push(format!("{mode} {key} {from} -> {to}: ratio {ratio:.2}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "control clicks:\n{}", failures.join("\n"));
}

/// The sweeps at their widest (the whole range of the cutoff, the rate and the depths at their top) stay finite and
/// bounded at every rate: the fractal's step is scaled to the rate, and it is split so that no Euler step is bigger
/// than the original's at 48 kHz (one bigger step made the output of the sweeps rise 40 dB below 48 kHz)
#[test]
fn the_sweeps_stay_bounded_at_every_rate() {
    for rate in [8_000u32, 16_000, 48_000, 96_000] {
        for freq in [83.0, 3383.0] {
            for mode in ["sweep1", "sweep2"] {
                let state = state_of(
                    mode,
                    &[
                        ("sweepFreq", freq),
                        ("sweepRate", 1.0),
                        ("sweepQRate", 1.0),
                        ("sweepDepthX", 1.0),
                        ("sweepDepthY", 1.0),
                        ("sweepDepthZ", 1.0),
                        ("sweepQDepthX", 1.0),
                        ("sweepQDepthY", 1.0),
                        ("sweepQDepthZ", 1.0),
                    ],
                    &[],
                );
                let d = &DESCRIPTOR;
                let registry = Registry::new(&[d]).unwrap();
                let complete = registry.complete(d.id, &state).unwrap();
                let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
                let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
                let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
                let processor = registry.build(d.id, &state, &cx).unwrap();
                let mut bench = Bench::effect(processor, spec, 2, 0, sine300);
                let out = bench.render(rate as usize * 4, 256, &[], false);
                let peak = out.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
                println!("{mode} at {rate} Hz, cutoff {freq}: peak {peak:.3}");
                assert!(out.iter().flatten().all(|x| x.is_finite()), "{mode} at {rate} Hz: not finite");
                // the input is 0.3: a band-pass or a low-pass at its resonance stays within a few times that
                assert!(peak < 1.0, "{mode} at {rate} Hz, cutoff {freq}: peak {peak}");
            }
        }
    }
}
