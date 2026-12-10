//! Vinyl and Lo-Fi against the originals: each mode is A/B'd with its own LADSPA plugin, run by `tools/ladspa-ab/render`
//! from the compiled plugins (`build/plugins/ladspa/`). The references are in `tests/data/vinyllofi/ab/`, their command
//! lines in the README there. The residue must be at least 90 dB under the reference's peak, on every case, and both
//! sides of the port must carry the same sound.
//!
//! The inputs are made here; `LM_VINYLLOFI_REFS_OUT=<dir>` writes them (mono cases one channel, stereo cases L R
//! interleaved, as the renderer reads them) and `commands.txt` with the renderer's command lines.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::vinyl_lofi::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::vinyl_lofi::DESCRIPTOR, "vinyllofi");

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;
/// The floor of the one case whose residue is the last bit amplified: the defaults' 80 Hz high-pass has its pole at
/// 0.9989, which multiplies the rounding of the coefficients (the compiled plugin's own, under -ffast-math) by about 900.
/// It is held to 80 dB here, and the block energies of both sides must agree to 0.01 dB (`energy_of_defaults`)
const DEFAULTS_FLOOR_DB: f64 = 80.0;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64) -> f32 {
    if frame < 2400 { 0.5 * noise(frame) } else { 0.0 }
}

/// A sine at 1 kHz, half scale
fn sine(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.5 * (std::f64::consts::TAU * 1000.0 * t).sin()) as f32
}

/// A sweep from 20 Hz to 20 kHz over the piece, half scale
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the curves)
fn hot(frame: u64) -> f32 {
    0.9 * noise(frame)
}

/// The right side of the stereo cases: a different signal (a sine at 523 Hz, a third of scale, with a swell)
fn right(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.33 * (std::f64::consts::TAU * 523.0 * t).sin() * (0.5 + 0.5 * (std::f64::consts::TAU * 3.0 * t).sin())) as f32
}

/// One A/B case: its mode, its input (mono, or stereo with `stereo` on the right), the port's settings (the state's
/// keys, in the plugin's units) and the renderer's settings (the LADSPA port names of that plugin)
struct Case {
    name: &'static str,
    label: &'static str,
    so: &'static str,
    mode: &'static str,
    stereo: bool,
    input: fn(u64) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    ladspa: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        name: "vinyl_defaults",
        label: "vynil",
        so: "vynil_1905.so",
        mode: "vinyl",
        stereo: true,
        input: hot,
        params: &[],
        fields: &[],
        ladspa: &[],
    },
    Case {
        name: "vinyl_worn",
        label: "vynil",
        so: "vynil_1905.so",
        mode: "vinyl",
        stereo: true,
        input: sweep,
        params: &[("year", 1950.0), ("rpm", 45.0), ("warp", 0.6), ("crackle", 0.5), ("wear", 0.4)],
        fields: &[],
        ladspa: &[("Year", "1950"), ("RPM", "45"), ("Surface warping", "0.6"), ("Crackle", "0.5"), ("Wear", "0.4")],
    },
    Case {
        name: "lofi_defaults",
        label: "lofi",
        so: "cmt.so",
        mode: "lofi",
        stereo: true,
        input: sine,
        params: &[],
        fields: &[],
        ladspa: &[("Opamp Bandwidth Limiting (Hz)", "8000")],
    },
    Case {
        name: "lofi_driven",
        label: "lofi",
        so: "cmt.so",
        mode: "lofi",
        stereo: true,
        input: hot,
        params: &[("crackling", 30.0), ("overload", 60.0), ("bandwidth", 3000.0)],
        fields: &[],
        ladspa: &[
            ("Crackling (%)", "30"),
            ("Powersupply Overloading (%)", "60"),
            ("Opamp Bandwidth Limiting (Hz)", "3000"),
        ],
    },
    Case {
        name: "gsm_defaults",
        label: "gsm",
        so: "gsm_1215.so",
        mode: "gsm",
        stereo: false,
        input: sweep,
        params: &[],
        fields: &[],
        ladspa: &[],
    },
    Case {
        name: "gsm_error",
        label: "gsm",
        so: "gsm_1215.so",
        mode: "gsm",
        stereo: false,
        input: burst,
        params: &[("drywet", 0.7), ("passes", 2.0), ("error", 3.0)],
        fields: &[],
        ladspa: &[("Dry/wet mix", "0.7"), ("Number of passes", "2"), ("Error rate (bits/block)", "3")],
    },
    Case {
        name: "alias_defaults",
        label: "alias",
        so: "alias_1407.so",
        mode: "alias",
        stereo: false,
        input: sine,
        params: &[],
        fields: &[],
        ladspa: &[("Aliasing level", "0.3")],
    },
    Case {
        name: "decimator_defaults",
        label: "decimator",
        so: "decimator_1202.so",
        mode: "decimator",
        stereo: false,
        input: sweep,
        params: &[],
        fields: &[],
        ladspa: &[("Bit depth", "8"), ("Sample rate (Hz)", "12000")],
    },
    Case {
        name: "decimator_low",
        label: "decimator",
        so: "decimator_1202.so",
        mode: "decimator",
        stereo: false,
        input: hot,
        params: &[("bits", 4.0), ("decimRate", 0.5)],
        fields: &[],
        ladspa: &[("Bit depth", "4"), ("Sample rate (Hz)", "24000")],
    },
    Case {
        name: "smooth_defaults",
        label: "smoothDecimate",
        so: "smooth_decimate_1414.so",
        mode: "smoothDecimate",
        stereo: false,
        input: sweep,
        params: &[],
        fields: &[],
        ladspa: &[("Resample rate", "12000"), ("Smoothing", "1")],
    },
    Case {
        name: "smooth_soft",
        label: "smoothDecimate",
        so: "smooth_decimate_1414.so",
        mode: "smoothDecimate",
        stereo: false,
        input: hot,
        params: &[("smoothRate", 0.5), ("smoothing", 0.5)],
        fields: &[],
        ladspa: &[("Resample rate", "24000"), ("Smoothing", "0.5")],
    },
];

/// The case's input as the renderer reads it: little-endian f32, one channel, or L R interleaved
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64)
        .flat_map(|frame| {
            let l = (case.input)(frame).to_le_bytes();
            if case.stereo { [l.as_slice(), right(frame).to_le_bytes().as_slice()].concat() } else { l.to_vec() }
        })
        .collect()
}

thread_local! {
    static INPUT: Cell<(fn(u64) -> f32, bool)> = Cell::new((burst, false));
}

/// The port's output over the case's input, one vector per channel
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(case.mode));
    for (key, value) in case.fields {
        state = state.with(key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let channels = if case.stereo { 2 } else { 1 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| {
        let (input, stereo) = INPUT.with(|i| i.get());
        if c == 1 && stereo { right(f) } else { input(f) }
    });
    let _ = channels;
    bench.render(FRAMES, 256, &[], false)
}

/// The reference, read as the renderer wrote it: `channels` interleaved channels of f32, split per channel
fn reference(name: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/vinyllofi/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let all: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    (0..channels).map(|ch| all.iter().skip(ch).step_by(channels).copied().collect()).collect()
}

/// Every mode's A/B: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_its_original_on_every_case() {
    let mut failures = Vec::new();
    for case in CASES {
        INPUT.with(|i| i.set((case.input, case.stereo)));
        let ours = port(case);
        let channels = if case.stereo { 2 } else { 1 };
        let theirs = reference(case.name, channels);
        for ch in 0..channels {
            let peak = theirs[ch].iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.01, "{}: the reference is silent", case.name);
            assert_eq!(ours[ch].len(), theirs[ch].len(), "{}", case.name);
            let worst = ours[ch].iter().zip(&theirs[ch]).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
            let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
            println!("{} ch{ch}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
            let floor = if case.name == "vinyl_defaults" { DEFAULTS_FLOOR_DB } else { FLOOR_DB };
            if residue >= -floor {
                failures.push(format!("{} ch{ch}: residue {residue:.1} dB", case.name));
            }
        }
        if !case.stereo {
            assert_eq!(ours[0], ours[1], "{}: the two sides differ", case.name);
        }
    }
    assert!(failures.is_empty(), "residues above the floor: {failures:?}");
}

/// The VyNil defaults' block energies (256 frames) agree between the port and the renderer to 0.01 dB
#[test]
fn energy_of_defaults() {
    let case = CASES.iter().find(|c| c.name == "vinyl_defaults").unwrap();
    INPUT.with(|i| i.set((case.input, case.stereo)));
    let ours = port(case);
    let theirs = reference(case.name, 2);
    for ch in 0..2 {
        for (b, (o, t)) in ours[ch].chunks(256).zip(theirs[ch].chunks(256)).enumerate() {
            let eo: f64 = o.iter().map(|x| f64::from(x * x)).sum();
            let et: f64 = t.iter().map(|x| f64::from(x * x)).sum();
            let db = 10.0 * (eo.max(1e-30) / et.max(1e-30)).log10();
            assert!(db.abs() < 0.01, "block {b} ch{ch}: {db:.4} dB");
        }
    }
}

/// Every mode is heard at its defaults: its output differs from the dry signal by more than a little (the noise input,
/// which the filters and the codecs change the most)
#[test]
fn every_mode_is_heard_at_its_defaults() {
    for mode in ["vinyl", "lofi", "gsm", "alias", "decimator", "smoothDecimate"] {
        // (the GSM simulator's pre-filter cuts 50 dB above 3.5 kHz, so its input is a tone in the speech band)
        let input: fn(u64) -> f32 = if mode == "gsm" { sine } else { hot };
        let case = Case {
            name: "heard",
            label: "",
            so: "",
            mode,
            stereo: false,
            input,
            params: &[],
            fields: &[],
            ladspa: &[],
        };
        INPUT.with(|i| i.set((case.input, false)));
        let out = port(&case);
        let dry: Vec<f32> = (0..FRAMES as u64).map(input).collect();
        // (the GSM simulator's delay is its frame: compare the whole piece's energy of the difference). A difference
        // alone also holds for a mute, so the output must keep the input's energy to a tenth at least
        let diff: f32 = out[0].iter().zip(&dry).map(|(y, x)| (y - x) * (y - x)).sum::<f32>() / FRAMES as f32;
        let energy: f32 = dry.iter().map(|x| x * x).sum::<f32>() / FRAMES as f32;
        let out_energy: f32 = out[0].iter().map(|y| y * y).sum::<f32>() / FRAMES as f32;
        assert!(out_energy > 0.1 * energy, "{mode}: the output is nearly silent at its defaults ({out_energy})");
        assert!(diff.sqrt() > 0.02 * energy.sqrt(), "{mode}: no effect heard at its defaults");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_VINYLLOFI_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!(
            "render /Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/{so} {label} 48000 {name}.in.f32 {name}.f32",
            so = case.so,
            label = case.label,
            name = case.name
        );
        for (k, v) in case.ladspa {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The audio thread allocates nothing in Lo Fi: the crackle's pops come and go (at the crackling's most, four seconds of
/// them), and an all-sound-off, which resets the unit on the audio thread, makes no allocation either (the bench traps
/// every allocation of the processing when it is asked to)
#[test]
fn lofi_allocates_nothing_on_the_audio_thread() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let params = Value::empty_object().with("crackling", Value::real(100.0).unwrap());
    let state = Value::empty_object().with(PARAMS_KEY, params).with("mode", Value::text("lofi"));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _, _| hot(f));
    let events = [Timed::new(2 * u64::from(RATE), EventKind::AllSoundOff)];
    bench.render(4 * RATE as usize, 256, &events, true);
}

/// The index of a parameter in the schema
fn index_of(key: &str) -> u32 {
    DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap() as u32
}

/// A bench of one mode with the given settings, fed the tone of `tone`
fn bench_of(mode: &str, params: &[(&str, f64)]) -> Bench {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, 2, 0, |f, _, _| tone(f))
}

/// A 1 kHz sine at half scale, for the whole of a long piece
fn tone(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.5 * (std::f64::consts::TAU * 1000.0 * t).sin()) as f32
}

/// The controls glide: a control moved during a tone, from one end of its range to the other and back, makes no step
/// in the output bigger than the tone's own (the largest step before and after the move, times a margin). Each mode's
/// continuous controls are moved in their mode; the choice fields rebuild the unit and are not in this test
#[test]
fn no_control_clicks() {
    let controls: [(&str, &str); 14] = [
        ("vinyl", "year"),
        ("vinyl", "rpm"),
        ("vinyl", "warp"),
        ("vinyl", "crackle"),
        ("vinyl", "wear"),
        ("lofi", "crackling"),
        ("lofi", "overload"),
        ("lofi", "bandwidth"),
        ("gsm", "drywet"),
        ("alias", "level"),
        ("decimator", "mix"),
        ("decimator", "decimRate"),
        ("smoothDecimate", "smoothRate"),
        ("smoothDecimate", "smoothing"),
    ];
    let frames = 96_000usize;
    let mut failures = Vec::new();
    for (mode, key) in controls {
        let schema = DESCRIPTOR.schema();
        let spec = schema.params.iter().find(|p| p.key == key).unwrap();
        for (from, to) in [(spec.min, spec.max), (spec.max, spec.min)] {
            let mut bench = bench_of(mode, &[(key, from)]);
            let events = [Timed::new(48_000, EventKind::Param { index: index_of(key), value: to as f32 })];
            let out = bench.render(frames, 256, &events, false);
            let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            let (before, after, at) = (step(40_000, 47_990), step(80_000, 95_990), step(47_990, 52_000));
            let allowed = before.max(after) * 4.0 + 1e-4;
            println!("{mode} {key} {from} -> {to}: step {at:.5} against {before:.5} / {after:.5}");
            if at > allowed {
                failures.push(format!("{mode} {key} {from} -> {to}: step {at} against {before} / {after}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
