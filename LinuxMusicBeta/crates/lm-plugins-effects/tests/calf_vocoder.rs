//! Calf Vocoder: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/vocoder/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command lines, for the references to be made again.
//!
//! The renderer restores the values it is given after connecting the ports (Calf writes its own defaults into them),
//! and the LADSPA hints differ from `metadata.cpp` for several ports: so every control is given explicitly, to both
//! sides, from the schema's defaults (the metadata.cpp defaults) with each case's changes on top. The unit's input
//! has four channels (L R keyL keyR): Calf's LADSPA build exposes its modulator as two audio inputs, so the renderer
//! needs no `--keyed` mode for this unit.

/// The state the contract suite plays: with nothing routed to the key the modulator is silence, and the defaults give
/// no sound, so the suite plays the dry carrier on top of them (a level for its probes)
fn playing() -> Value {
    Value::empty_object().with(PARAMS_KEY, Value::empty_object().with("carrier", Value::real(0.5).unwrap()))
}

const SETUP: lm_plugin::testing::Setup =
    lm_plugin::testing::Setup { resources: None, playing: Some(playing), key_map: None };

lm_plugin::contract_tests!(lm_plugins_effects::calf::vocoder::DESCRIPTOR, "calf-vocoder", setup = SETUP);

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::vocoder::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample: 38 KB a case)
const FRAMES: usize = 4800;

type Signal = fn(u64, usize) -> f32;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A carrier with some body: two partials, a different phase on each side
fn tone(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.5 * (std::f32::consts::TAU * 220.0 * t + ch as f32).sin() + 0.25 * (std::f32::consts::TAU * 1375.0 * t).sin()
}

/// Continuous noise near full scale (a carrier with every band in it)
fn hiss(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch + 5)
}

/// A modulator like speech: noise, opened and closed at about 5 Hz
fn talk(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.7 * noise(frame, ch + 30) * (std::f32::consts::TAU * 5.0 * t + 0.3 * ch as f32).sin().max(0.0)
}

/// A hot modulator: noise near full scale, on both sides
fn hot_key(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch + 40)
}

/// No modulator at all (a silent key, the value the port takes when nothing is routed)
fn silence(_: u64, _: usize) -> f32 {
    0.0
}

/// One A/B case: its carrier, the modulator routed to the key input (if any), the settings that change from the
/// defaults (the state's keys, the choices by key)
struct Case {
    name: &'static str,
    carrier: Signal,
    key: Option<Signal>,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case { name: "defaults", carrier: tone, key: Some(talk), params: &[], fields: &[] },
    Case {
        name: "narrow_32",
        carrier: hiss,
        key: Some(talk),
        params: &[
            ("bands", 4.0),
            ("hiq", 1.0),
            ("order", 6.5),
            ("attack", 2.0),
            ("release", 30.0),
            ("carrier", 0.5),
            ("lower", 200.0),
            ("upper", 6000.0),
        ],
        fields: &[],
    },
    Case {
        name: "tilt_solo_pan",
        carrier: tone,
        key: Some(talk),
        params: &[
            ("bands", 1.0),
            ("tilt", -0.5),
            ("lower", 100.0),
            ("upper", 8000.0),
            ("solo3", 1.0),
            ("solo5", 1.0),
            ("pan2", -0.8),
            ("pan4", 0.5),
            ("pan5", 1.0),
            ("link", 0.0),
            ("carrier", 0.5),
        ],
        fields: &[],
    },
    Case {
        name: "noise_link",
        carrier: tone,
        key: Some(talk),
        params: &[
            ("link", 1.0),
            ("noise1", 0.5),
            ("noise2", 0.5),
            ("noise3", 0.5),
            ("noise9", 0.5),
            ("noise10", 0.5),
            ("carrier", 0.3),
            ("modulator", 0.5),
            ("processed", 0.8),
            ("out", 2.0),
            ("mod3", 0.3),
            ("volume5", 4.0),
            ("volume6", 0.5),
            ("bands", 0.0),
        ],
        fields: &[],
    },
    Case {
        name: "hot",
        carrier: hiss,
        key: Some(hot_key),
        params: &[
            ("carrier_in", 4.0),
            ("mod_in", 8.0),
            ("out", 0.5),
            ("order", 2.0),
            ("bands", 3.0),
            ("attack", 1.0),
            ("release", 20.0),
            ("modulator", 0.5),
        ],
        fields: &[],
    },
    // nothing routed to the key: the modulator is silence, the dry carrier is what is heard
    Case { name: "no_key", carrier: tone, key: Some(silence), params: &[("carrier", 0.5)], fields: &[] },
];

/// Calf's Analyzer list, by the keys of the port (the spectrum display: no sound)
const ANALYZER: [&str; 5] = ["off", "carrier", "modulator", "processed", "output"];

/// The schema's defaults (the metadata.cpp defaults), every parameter
fn defaults() -> Vec<(&'static str, f64)> {
    let node = (DESCRIPTOR.schemas)().into_iter().next().expect("the unit's schema");
    node.params.iter().map(|p| (p.key, p.def)).collect()
}

/// The renderer's name of each parameter (the LADSPA port's name as the plugin declares it)
fn ladspa_name(key: &str) -> String {
    let band = |prefix: &str| key.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
    if let Some(n) = band("volume") {
        return format!("Vol {n}");
    }
    if let Some(n) = band("pan") {
        return format!("Pan {n}");
    }
    if let Some(n) = band("noise") {
        return format!("Noise {n}");
    }
    if let Some(n) = band("mod") {
        return format!("Dry {n}");
    }
    if let Some(n) = band("solo") {
        return format!("Solo {n}");
    }
    if let Some(n) = band("q") {
        return format!("Q {n}");
    }
    let name = match key {
        "link" => "Link",
        "detectors" => "Detectors",
        "carrier_in" => "Carrier In",
        "mod_in" => "Modulator In",
        "out" => "Out",
        "carrier" => "Carrier",
        "modulator" => "Modulator",
        "processed" => "Processed",
        "order" => "Isolation",
        "bands" => "Bands",
        "hiq" => "High-Q",
        "attack" => "Attack",
        "release" => "Release",
        "lower" => "Lower",
        "upper" => "Upper",
        "tilt" => "Tilt",
        other => panic!("no port for {other}"),
    };
    name.to_string()
}

/// The complete settings of a case: the defaults with the case's own on top
fn settings(case: &Case) -> (Vec<(&'static str, f64)>, Vec<(&'static str, &'static str)>) {
    let mut params = defaults();
    for &(k, v) in case.params {
        params.retain(|(name, _)| *name != k);
        params.push((k, v));
    }
    let fields = case.fields.to_vec();
    (params, fields)
}

/// The renderer's settings of a case: every control, the Bypass at rest (the port does not have it) and the analyzer's
/// index (its choice, by Calf's list)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let (params, fields) = settings(case);
    let mut out = vec![("Bypass".to_string(), "0".to_string())];
    for (key, value) in params {
        out.push((ladspa_name(key), format!("{value}")));
    }
    let analyzer = fields.iter().find(|(k, _)| *k == "analyzer").map_or("off", |(_, v)| v);
    let index = ANALYZER.iter().position(|a| *a == analyzer).expect("an analyzer");
    out.push(("Analyzer".to_string(), index.to_string()));
    out
}

/// The case's input as the renderer reads it: interleaved little-endian f32, L R keyL keyR
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 16);
    for frame in 0..FRAMES as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.carrier)(frame, ch).to_le_bytes());
        }
        for ch in 0..2 {
            let key = case.key.unwrap_or(silence);
            out.extend_from_slice(&key(frame, ch).to_le_bytes());
        }
    }
    out
}

thread_local! {
    static CARRIER: std::cell::Cell<Signal> = std::cell::Cell::new(tone);
    static KEY: std::cell::Cell<Signal> = std::cell::Cell::new(silence);
}

fn carrier_of(frame: u64, ch: usize, _: u32) -> f32 {
    CARRIER.with(|i| i.get())(frame, ch)
}

fn key_of(frame: u64, ch: usize, _: u32) -> f32 {
    KEY.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's carrier (the settings of the case, every key given); the modulator routed or not
fn port_with(case: &Case, key: Option<Signal>) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let (params, fields) = settings(case);
    let mut p = Value::empty_object();
    for (k, value) in &params {
        p = p.with(k, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (k, value) in &fields {
        state = state.with(*k, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    CARRIER.with(|i| i.set(case.carrier));
    if let Some(k) = key {
        KEY.with(|c| c.set(k));
    }
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, carrier_of, key.map(|_| key_of as _));
    bench.render(FRAMES, 256, &[], false)
}

fn port(case: &Case) -> Vec<Vec<f32>> {
    port_with(case, case.key)
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/vocoder").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

fn worst_difference(a: &[Vec<f32>], b: &[Vec<f32>]) -> f32 {
    let mut worst = 0.0f32;
    for (a, b) in a.iter().zip(b) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            worst = worst.max((x - y).abs());
        }
    }
    worst
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the signal's peak
#[test]
fn it_matches_calf_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let worst = worst_difference(&ours, &theirs);
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// Nothing routed to the key is the modulator at silence (Calf's envelopes then decay to nothing, with the bands)
#[test]
fn nothing_routed_is_a_silent_modulator() {
    let case = CASES.iter().find(|c| c.name == "defaults").unwrap();
    assert_eq!(port_with(case, None), port_with(case, Some(silence)));
}

/// The routed modulator is what the bands follow: another modulator, another sound
#[test]
fn the_routed_modulator_drives_the_bands() {
    let case = CASES.iter().find(|c| c.name == "defaults").unwrap();
    let routed = port_with(case, Some(talk));
    let silent = port_with(case, Some(silence));
    let apart = worst_difference(&routed, &silent);
    assert!(apart > 0.05, "the modulator changes the sound: {apart}");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!("render <veal.so> Vocoder 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
