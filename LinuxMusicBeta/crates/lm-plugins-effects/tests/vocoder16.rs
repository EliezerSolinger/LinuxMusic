//! Vocoder 16: the contract, and the A/B against the swh-plugins `vocoder` (`tools/ladspa-ab`, the references in
//! `tests/data/vocoder16/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_VOCODER16_REFS_OUT=<dir>` writes them and the renderer's command lines, for the references to be made again.
//!
//! The renderer's input has two channels per frame: the modulator (Formant-in) and the carrier (Carrier-in), both mono;
//! the port gets the same value on both sides of each. Every control is given to both sides explicitly (the port's
//! defaults differ from the original's: see the header of `vocoder16.rs`), so each case is the complete settings.

lm_plugin::contract_tests!(lm_plugins_effects::vocoder16::DESCRIPTOR, "vocoder16");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::vocoder16::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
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

/// A carrier with some body: two partials
fn tone(frame: u64, _ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.5 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.25 * (std::f32::consts::TAU * 1375.0 * t).sin()
}

/// Continuous noise near full scale (a carrier with every band in it)
fn hiss(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch + 5)
}

/// A modulator like speech: noise, opened and closed at about 5 Hz
fn talk(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.7 * noise(frame, ch + 30) * (std::f32::consts::TAU * 5.0 * t).sin().max(0.0)
}

/// A hot modulator: noise near full scale
fn hot_key(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch + 40)
}

/// One A/B case: its carrier, its modulator, and the settings that change from the defaults (the port's keys)
struct Case {
    name: &'static str,
    carrier: Signal,
    key: Option<Signal>,
    params: &'static [(&'static str, f64)],
}

const CASES: &[Case] = &[
    Case { name: "defaults", carrier: tone, key: Some(talk), params: &[] },
    Case {
        name: "eight_bands",
        carrier: hiss,
        key: Some(talk),
        params: &[
            ("bands", 8.0),
            ("level1", 1.0),
            ("level2", 0.2),
            ("level3", 0.8),
            ("level4", 0.0),
            ("level5", 0.5),
            ("level6", 1.0),
            ("level7", 0.3),
            ("level8", 0.7),
        ],
    },
    Case { name: "pan_left", carrier: tone, key: Some(hot_key), params: &[("pan", -60.0)] },
    Case {
        name: "three_bands_right",
        carrier: tone,
        key: Some(talk),
        params: &[
            ("bands", 3.0),
            ("pan", 40.0),
            ("level1", 1.0),
            ("level2", 1.0),
            ("level3", 1.0),
            ("level4", 0.0),
            ("level5", 0.0),
            ("level6", 0.0),
            ("level7", 0.0),
            ("level8", 0.0),
            ("level9", 0.0),
            ("level10", 0.0),
            ("level11", 0.0),
            ("level12", 0.0),
            ("level13", 0.0),
            ("level14", 0.0),
            ("level15", 0.0),
            ("level16", 0.0),
        ],
    },
    Case {
        name: "hot",
        carrier: hiss,
        key: Some(hot_key),
        params: &[
            ("level1", 1.0),
            ("level2", 1.0),
            ("level3", 1.0),
            ("level4", 1.0),
            ("level5", 1.0),
            ("level6", 1.0),
            ("level7", 1.0),
            ("level8", 1.0),
            ("level9", 1.0),
            ("level10", 1.0),
            ("level11", 1.0),
            ("level12", 1.0),
            ("level13", 1.0),
            ("level14", 1.0),
            ("level15", 1.0),
            ("level16", 1.0),
        ],
    },
    Case { name: "one_band", carrier: tone, key: Some(talk), params: &[("bands", 1.0)] },
];

/// The schema's defaults (the port's own), every parameter
fn defaults() -> Vec<(&'static str, f64)> {
    let node = (DESCRIPTOR.schemas)().into_iter().next().expect("the unit's schema");
    node.params.iter().map(|p| (p.key, p.def)).collect()
}

/// The renderer's name of each port (as the swh plugin declares it)
fn ladspa_name(key: &str) -> String {
    match key {
        "bands" => "Number of bands".to_string(),
        "pan" => "Left/Right".to_string(),
        other => {
            let n: usize = other.strip_prefix("level").expect("a level").parse().expect("a band");
            format!("Band {n} Level")
        }
    }
}

/// The complete settings of a case: the defaults with the case's own on top
fn settings(case: &Case) -> Vec<(&'static str, f64)> {
    let mut params = defaults();
    for &(k, v) in case.params {
        params.retain(|(name, _)| *name != k);
        params.push((k, v));
    }
    params
}

/// The renderer's settings of a case: every control, by the original's port names
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    settings(case).into_iter().map(|(key, value)| (ladspa_name(key), format!("{value}"))).collect()
}

/// The case's input as the renderer reads it: interleaved little-endian f32, modulator then carrier, both mono
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 8);
    for frame in 0..FRAMES as u64 {
        let key = case.key.unwrap_or(case.carrier);
        out.extend_from_slice(&key(frame, 0).to_le_bytes());
        out.extend_from_slice(&(case.carrier)(frame, 0).to_le_bytes());
    }
    out
}

thread_local! {
    static CARRIER: std::cell::Cell<Signal> = std::cell::Cell::new(tone);
    static KEY: std::cell::Cell<Signal> = std::cell::Cell::new(tone);
}

fn carrier_of(frame: u64, _ch: usize, _: u32) -> f32 {
    // the same mono value on both sides
    CARRIER.with(|i| i.get())(frame, 0)
}

fn key_of(frame: u64, _ch: usize, _: u32) -> f32 {
    KEY.with(|i| i.get())(frame, 0)
}

/// The port's output over the case's carrier (the settings of the case); the modulator routed, or nothing routed
fn port_with(case: &Case, key: Option<Signal>) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (k, value) in settings(case) {
        p = p.with(k, Value::real(value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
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

/// The references, read as the renderer wrote them: interleaved f32, left and right
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/vocoder16").join(format!("{name}.f32"));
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

fn peak(sides: &[Vec<f32>]) -> f32 {
    sides.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()))
}

/// The index of a parameter of the unit, for a parameter event
fn index_of(key: &str) -> u32 {
    DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap_or_else(|| panic!("no parameter {key}")) as u32
}

/// The largest step between two neighbouring samples of `x` over frames from..to
fn largest_step(x: &[f32], from: usize, to: usize) -> f32 {
    x[from..to].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// Two seconds of a steady tone through the defaults (the carrier its own modulator), with `events` as changes
fn render_swept(events: &[Timed]) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (k, value) in defaults() {
        p = p.with(k, Value::real(value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    CARRIER.with(|i| i.set(tone));
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, carrier_of, None);
    bench.render(2 * RATE as usize, 256, events, false)
}

/// A control swept linearly from `from` to `to` over `len` frames from `start`, as an event every `every` frames (the
/// way a host sends a moving knob)
fn sweep(key: &str, from: f32, to: f32, start: u64, len: u64, every: u64) -> Vec<Timed> {
    let steps = len / every;
    let index = index_of(key);
    (0..=steps)
        .map(|k| {
            let value = from + (to - from) * k as f32 / steps as f32;
            Timed::new(start + k * every, EventKind::Param { index, value })
        })
        .collect()
}

/// The levels and the pan, moved during a tone, glide: no sample step is larger than the tone's own (as the other
/// units' click tests measure it). Moved at once, and swept (half a second, a value every piece). The tone's own is
/// the larger of its steps before the move and after it (the levels end higher: the output's steps grow with them)
#[test]
fn a_control_moved_during_a_tone_does_not_click() {
    const AT: u64 = 48_000;
    const LEN: u64 = 24_000;
    // every level to 1.0 at once, or the pan to -100 at once
    let at_once = |keys: &[&str]| -> Vec<Timed> {
        keys.iter()
            .map(|key| {
                let value = if *key == "pan" { -100.0 } else { 1.0 };
                Timed::new(AT, EventKind::Param { index: index_of(key), value })
            })
            .collect()
    };
    let levels: Vec<String> = (1..=16).map(|n| format!("level{n}")).collect();
    let level_keys: Vec<&str> = levels.iter().map(String::as_str).collect();
    let mut swept_levels = Vec::new();
    for key in &level_keys {
        swept_levels.extend(sweep(key, 0.5, 1.0, AT, LEN, 256));
    }
    let cases: [(&str, Vec<Timed>, usize); 4] = [
        ("levels at once", at_once(&level_keys), 600),
        ("levels swept", swept_levels, LEN as usize),
        ("pan at once", at_once(&["pan"]), 600),
        ("pan swept", sweep("pan", 0.0, -100.0, AT, LEN, 256), LEN as usize),
    ];
    for (name, events, span) in cases {
        let out = render_swept(&events);
        for (side, x) in out.iter().enumerate() {
            let own = largest_step(x, 40_000, 47_000).max(largest_step(x, (AT + LEN) as usize + 4_000, 90_000));
            // the bench applies a change at the start of the piece it falls in, up to a piece (256 frames) early
            let during = largest_step(x, AT as usize - 512, AT as usize + span);
            assert!(during <= 1.5 * own, "{name} on side {side}: a step of {during}, the tone's own {own}");
        }
    }
}

/// The band count changed during a tone: the old bank fades out over 30 ms while the re-tuned one fades in, so no
/// sample step is larger than the tone's own (before the change and after it)
#[test]
fn a_band_count_change_during_a_tone_does_not_click() {
    const AT: u64 = 48_000;
    let events = [Timed::new(AT, EventKind::Param { index: index_of("bands"), value: 8.0 })];
    for (side, x) in render_swept(&events).iter().enumerate() {
        let own = largest_step(x, 40_000, 47_000).max(largest_step(x, 60_000, 90_000));
        // the bench applies a change at the start of the piece it falls in, up to a piece (256 frames) early
        let during = largest_step(x, AT as usize - 512, AT as usize + 2_000);
        assert!(during <= 1.5 * own, "bands on side {side}: a step of {during}, the tone's own {own}");
    }
}

/// Two band-count changes 10 ms apart, during a tone: the second waits for the first fade and then fades in, so no
/// sample step is larger than the tone's own (before the changes and after them)
#[test]
fn two_band_count_changes_10_ms_apart_do_not_click() {
    const AT: u64 = 48_000;
    let events = [
        Timed::new(AT, EventKind::Param { index: index_of("bands"), value: 8.0 }),
        Timed::new(AT + 480, EventKind::Param { index: index_of("bands"), value: 4.0 }),
    ];
    for (side, x) in render_swept(&events).iter().enumerate() {
        let own = largest_step(x, 40_000, 47_000).max(largest_step(x, 60_000, 90_000));
        let during = largest_step(x, AT as usize - 512, AT as usize + 4_000);
        assert!(during <= 1.5 * own, "two changes on side {side}: a step of {during}, the tone's own {own}");
    }
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the signal's peak
#[test]
fn it_matches_the_original_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case.name);
        let p = peak(&theirs);
        assert!(p > 0.01, "{}: the reference is silent", case.name);
        let worst = worst_difference(&ours, &theirs);
        let residue = 20.0 * (worst / p).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {p:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// Nothing routed to the key: the carrier is its own modulator (the same as a key of the carrier)
#[test]
fn nothing_routed_takes_the_carrier_as_the_modulator() {
    let case = CASES.iter().find(|c| c.name == "defaults").unwrap();
    let carrier_as_key = Case { key: Some(tone), ..*case };
    assert_eq!(port_with(case, None), port_with(&carrier_as_key, Some(tone)));
}

/// The routed modulator is what the bands follow: another modulator, another sound
#[test]
fn the_routed_modulator_drives_the_bands() {
    let case = CASES.iter().find(|c| c.name == "defaults").unwrap();
    let routed = port_with(case, Some(talk));
    let other = port_with(case, Some(hot_key));
    let apart = worst_difference(&routed, &other);
    assert!(apart > 0.05, "the modulator changes the sound: {apart}");
}

/// Audible at the defaults, with a modulator routed and with none
#[test]
fn it_is_audible_at_its_defaults() {
    let case = CASES.iter().find(|c| c.name == "defaults").unwrap();
    let routed = peak(&port_with(case, Some(talk)));
    let unrouted = peak(&port_with(case, None));
    assert!(routed > 0.01, "routed: peak {routed}");
    assert!(unrouted > 0.01, "unrouted: peak {unrouted}");
}

/// The pan: a pan to the right (+) takes the left down, as the original does (at +100 the left is silent), and the
/// centre is the same on both sides
#[test]
fn the_pan_sets_the_sides_as_the_original_does() {
    let base = CASES.iter().find(|c| c.name == "defaults").unwrap();
    let left_only = Case { params: &[("pan", 100.0)], ..*base };
    let out = port_with(&left_only, Some(talk));
    assert!(peak(&out[..1]) == 0.0, "pan +100 mutes the left");
    assert!(peak(&out[1..]) > 0.01, "pan +100 keeps the right");
    let centre = port_with(base, Some(talk));
    assert_eq!(centre[0], centre[1], "pan 0 is the same on both sides");
}

/// The band count is a real choice: one band and sixteen are different sounds
#[test]
fn the_band_count_is_a_real_choice() {
    let one = CASES.iter().find(|c| c.name == "one_band").unwrap();
    let base = CASES.iter().find(|c| c.name == "defaults").unwrap();
    let sixteen = Case { params: &[], ..*base };
    let apart = worst_difference(&port_with(one, Some(talk)), &port_with(&sixteen, Some(talk)));
    assert!(apart > 0.01, "one band and sixteen differ: {apart}");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_VOCODER16_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!("render vocoder_1337.so vocoder 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
