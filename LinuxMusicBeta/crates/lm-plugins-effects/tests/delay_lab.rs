//! Stereo Delay Lab: the contract, and the A/B of each of its three modes against the LADSPA originals (`render` of
//! tools/ladspa-ab, the references in `tests/data/delaylab/ab/`, their command lines in its README). The inputs are
//! made here, by the functions below; `LM_DELAYLAB_REFS_OUT=<dir>` writes them (and the renderer's command lines).

lm_plugin::contract_tests!(lm_plugins_effects::delay_lab::DESCRIPTOR, "delaylab");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::delay_lab::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (the sum of the cases under 300 KB)
const FRAMES: usize = 4800;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 20 ms at the start, then silence (the echoes show)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 960 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Continuous noise near full scale (a hot signal into the feedback)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The burst on the left, a sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 {
        burst(frame, ch)
    } else {
        let t = frame as f32 / RATE as f32;
        0.5 * (std::f32::consts::TAU * 1500.0 * t).sin()
    }
}

/// The mono input of the Scape references: the left side of the burst
fn mono(frame: u64, _ch: usize) -> f32 {
    burst(frame, 0)
}

/// Which LADSPA label a case renders: the unit's mode
#[derive(Clone, Copy)]
enum Original {
    Lcr,
    Canyon,
    Scape,
}

impl Original {
    fn label(self) -> &'static str {
        match self {
            Original::Lcr => "lcrDelay",
            Original::Canyon => "canyon_delay",
            Original::Scape => "Scape",
        }
    }

    fn library(self) -> &'static str {
        match self {
            Original::Lcr => "lcr_delay_1436.so",
            Original::Canyon => "cmt.so",
            Original::Scape => "caps.so",
        }
    }
}

/// One A/B case: its mode, its input, the port's settings (the state's keys, percent as the unit reads), the host
/// tempo, the field choices, and the renderer's settings (the LADSPA port names, the originals' own values)
struct Case {
    name: &'static str,
    original: Original,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    tempo: f64,
    ladspa: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        name: "lcr_defaults",
        original: Original::Lcr,
        input: mixed,
        params: &[
            ("leftDelay", 675.0),
            ("leftLevel", 25.0),
            ("centreDelay", 675.0),
            ("centreLevel", 25.0),
            ("rightDelay", 675.0),
            ("rightLevel", 25.0),
            ("feedback", 0.0),
            ("highDamp", 50.0),
            ("lowDamp", 50.0),
            ("spread", 25.0),
            ("wet", 0.0),
        ],
        fields: &[],
        tempo: 120.0,
        ladspa: &[],
    },
    Case {
        name: "lcr_taps",
        original: Original::Lcr,
        input: burst,
        params: &[
            ("leftDelay", 30.0),
            ("leftLevel", 40.0),
            ("centreDelay", 60.0),
            ("centreLevel", 30.0),
            ("rightDelay", 45.0),
            ("rightLevel", 35.0),
            ("feedback", 40.0),
            ("highDamp", 30.0),
            ("lowDamp", 20.0),
            ("spread", 40.0),
            ("wet", 60.0),
        ],
        fields: &[],
        tempo: 120.0,
        ladspa: &[
            ("L delay (ms)", "30"),
            ("L level", "40"),
            ("C delay (ms)", "60"),
            ("C level", "30"),
            ("R delay (ms)", "45"),
            ("R level", "35"),
            ("Feedback", "40"),
            ("High damp (%)", "30"),
            ("Low damp (%)", "20"),
            ("Spread", "40"),
            ("Dry/Wet level", "0.6"),
        ],
    },
    Case {
        name: "lcr_hot",
        original: Original::Lcr,
        input: hot,
        params: &[
            ("leftDelay", 12.0),
            ("leftLevel", 50.0),
            ("centreDelay", 0.0),
            ("centreLevel", 50.0),
            ("rightDelay", 20.0),
            ("rightLevel", 50.0),
            ("feedback", 90.0),
            ("highDamp", 0.0),
            ("lowDamp", 100.0),
            ("spread", 50.0),
            ("wet", 100.0),
        ],
        fields: &[],
        tempo: 120.0,
        ladspa: &[
            ("L delay (ms)", "12"),
            ("L level", "50"),
            ("C delay (ms)", "0"),
            ("C level", "50"),
            ("R delay (ms)", "20"),
            ("R level", "50"),
            ("Feedback", "90"),
            ("High damp (%)", "0"),
            ("Low damp (%)", "100"),
            ("Spread", "50"),
            ("Dry/Wet level", "1"),
        ],
    },
    Case {
        name: "canyon_cross",
        original: Original::Canyon,
        input: burst,
        params: &[
            ("leftToRightTime", 0.02),
            ("leftToRightFeedback", 50.0),
            ("rightToLeftTime", 0.03),
            ("rightToLeftFeedback", -60.0),
            ("cutoff", 3000.0),
        ],
        fields: &[("mode", "canyon")],
        tempo: 120.0,
        ladspa: &[
            ("Left to Right Time (Seconds)", "0.02"),
            ("Left to Right Feedback (Percent)", "0.5"),
            ("Right to Left Time (Seconds)", "0.03"),
            ("Right to Left Feedback (Percent)", "-0.6"),
            ("Low-Pass Cutoff (Hz)", "3000"),
        ],
    },
    Case {
        name: "canyon_hot",
        original: Original::Canyon,
        input: mixed,
        params: &[
            ("leftToRightTime", 0.5),
            ("leftToRightFeedback", 90.0),
            ("rightToLeftTime", 0.25),
            ("rightToLeftFeedback", 80.0),
            ("cutoff", 800.0),
        ],
        fields: &[("mode", "canyon")],
        tempo: 120.0,
        ladspa: &[
            ("Left to Right Time (Seconds)", "0.5"),
            ("Left to Right Feedback (Percent)", "0.9"),
            ("Right to Left Time (Seconds)", "0.25"),
            ("Right to Left Feedback (Percent)", "0.8"),
            ("Low-Pass Cutoff (Hz)", "800"),
        ],
    },
    Case {
        name: "scape_defaults",
        original: Original::Scape,
        input: mono,
        params: &[("bpm", 82.5), ("scapeFeedback", 25.0), ("scapeDry", 25.0), ("scapeBlend", 75.0)],
        fields: &[("mode", "scape")],
        tempo: 120.0,
        ladspa: &[],
    },
    Case {
        name: "scape_host",
        original: Original::Scape,
        input: mono,
        params: &[("bpm", 240.0), ("scapeFeedback", 60.0), ("scapeDry", 40.0), ("scapeBlend", 100.0)],
        fields: &[("mode", "scape"), ("division", "half"), ("tempo", "host")],
        tempo: 240.0,
        ladspa: &[("bpm", "240"), ("divider", "2"), ("feedback", "0.6"), ("dry", "0.4"), ("blend", "1")],
    },
];

/// The case's input as the renderer reads it: interleaved little-endian f32, one column for a mono original
fn input_bytes(case: &Case) -> Vec<u8> {
    let cols = match case.original {
        Original::Scape => 1,
        _ => 2,
    };
    let mut out = Vec::with_capacity(FRAMES * cols * 4);
    for frame in 0..FRAMES as u64 {
        for ch in 0..cols {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
}

/// The bench's input: the current case's (the bench takes a plain function)
fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input, the host's tempo at the case's
fn port(case: &Case) -> Vec<Vec<f32>> {
    port_for(case, FRAMES)
}

/// The same over @p frames (the tempo test needs a beat of Scape's)
fn port_for(case: &Case, frames: usize) -> Vec<Vec<f32>> {
    render_with(case, frames, &[])
}

/// The same, with the parameter events (at their frames) the case is played with
fn render_with(case: &Case, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, choice) in case.fields {
        state = state.with(key, Value::text(*choice));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.set_tempo(case.tempo);
    bench.render(frames, 256, events, false)
}

/// The references, read as the renderer wrote them: interleaved f32, two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/delaylab/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_the_originals_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (a, b) in ours.iter().zip(&theirs) {
            assert_eq!(a.len(), b.len(), "{}", case.name);
            for (x, y) in a.iter().zip(b) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_DELAYLAB_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!(
            "render <{lib}> {label} 48000 {name}.in.f32 {name}.f32",
            lib = case.original.library(),
            label = case.original.label(),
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

/// Scape on the host's tempo is the same sound as Scape set to that tempo by its knob: the transport is what it follows
#[test]
fn scape_on_the_host_tempo_is_the_knob_at_that_tempo() {
    let knob = Case {
        name: "tempo_knob",
        original: Original::Scape,
        input: mono,
        params: &[("bpm", 240.0), ("scapeFeedback", 60.0), ("scapeBlend", 100.0)],
        fields: &[("mode", "scape")],
        tempo: 120.0,
        ladspa: &[],
    };
    let host = Case {
        name: "tempo_host",
        original: Original::Scape,
        input: mono,
        params: &[("bpm", 40.0), ("scapeFeedback", 60.0), ("scapeBlend", 100.0)],
        fields: &[("mode", "scape"), ("tempo", "host")],
        tempo: 240.0,
        ladspa: &[],
    };
    // half a second: at 240 BPM the first tap is a quarter second on, the second (half of it) an eighth
    let frames = 24_000;
    let (a, b) = (port_for(&knob, frames), port_for(&host, frames));
    assert_eq!(a, b, "the host's tempo is not followed");
    let echoes: f32 = a[0][6_000..].iter().map(|x| x.abs()).sum();
    assert!(echoes > 1.0, "no echo at the tempo: {echoes}");
}

/// Each mode at its defaults is audible: after the burst, the output carries delayed energy (not just the dry input)
#[test]
fn each_mode_is_audible_at_its_defaults() {
    const MODES: [(&str, &[(&str, &str)]); 3] =
        [("lcr", &[("mode", "lcr")]), ("canyon", &[("mode", "canyon")]), ("scape", &[("mode", "scape")])];
    for (mode, fields) in MODES {
        let case = Case {
            name: "audible",
            original: Original::Lcr,
            input: burst,
            params: &[],
            fields,
            tempo: 120.0,
            ladspa: &[],
        };
        let out = port_for(&case, 24_000);
        // the burst ends at 960 frames: what sounds after it is the delays'
        let tail: f32 = out.iter().flat_map(|side| side[1_000..].iter()).map(|x| x * x).sum();
        let rms = (tail / (2.0 * 23_000.0)).sqrt();
        println!("{mode} at its defaults: tail rms {rms:.5}");
        assert!(rms > 0.001, "{mode} is silent after its input at the defaults: rms {rms}");
    }
}

/// The tails die out in normal floats: no output sample of any mode is subnormal (the slow path of the processor) once
/// its input has ended, at the defaults and with a long Canyon time
#[test]
fn tails_have_no_subnormal_samples() {
    const MODES: [(&str, &[(&str, &str)], &[(&str, f64)]); 3] = [
        ("lcr", &[("mode", "lcr")], &[("feedback", 99.0), ("lowDamp", 0.0)]),
        ("canyon", &[("mode", "canyon")], &[("leftToRightFeedback", 99.0), ("rightToLeftFeedback", -99.0)]),
        ("scape", &[("mode", "scape")], &[("scapeFeedback", 100.0), ("scapeBlend", 100.0)]),
    ];
    for (mode, fields, params) in MODES {
        let case = Case {
            name: "tails",
            original: Original::Lcr,
            input: burst,
            params,
            fields,
            tempo: 120.0,
            ladspa: &[],
        };
        let out = port_for(&case, 96_000);
        let subnormal = out.iter().flat_map(|side| side.iter()).filter(|x| **x != 0.0 && !x.is_normal()).count();
        println!("{mode}: {subnormal} subnormal samples");
        assert_eq!(subnormal, 0, "{mode}: subnormal samples in the tail");
    }
}

/// A tone for the control tests: 700 Hz at -12 dBFS, from the start
fn tone(frame: u64, _ch: usize) -> f32 {
    0.25 * (2.0 * std::f32::consts::PI * 700.0 * frame as f32 / RATE as f32).sin()
}

/// No click on a control move: the largest step of the output around a move of each continuous control (to its far
/// end, at a frame) is at most four times the largest step the tone itself makes before or after it. The times are
/// left out: a delay time that moves is a pitch glide of the tone, by design, not a click
#[test]
fn control_moves_do_not_click() {
    let modes: [(&str, Original, &[(&str, &str)], &[&str]); 3] = [
        (
            "lcr",
            Original::Lcr,
            &[("mode", "lcr")],
            &["feedback", "highDamp", "lowDamp", "spread", "wet", "leftLevel", "centreLevel", "rightLevel"],
        ),
        ("canyon", Original::Lcr, &[("mode", "canyon")], &["leftToRightFeedback", "rightToLeftFeedback", "cutoff"]),
        ("scape", Original::Scape, &[("mode", "scape")], &["scapeFeedback", "scapeDry", "scapeBlend"]),
    ];
    let mut worst = 0.0f32;
    for (mode, original, fields, keys) in modes {
        for key in keys {
            let spec = DESCRIPTOR.schema().params.into_iter().find(|p| p.key == *key).unwrap();
            let to = if spec.def > (spec.min + spec.max) / 2.0 { spec.min } else { spec.max };
            let case = Case {
                name: "click",
                original,
                input: tone,
                params: &[],
                fields,
                tempo: 120.0,
                ladspa: &[],
            };
            let event = Timed::new(48_000, EventKind::Param { index: index_of(key), value: to as f32 });
            let out = render_with(&case, 96_000, &[event]);
            let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            let (before, after, at) = (step(40_000, 47_990), step(80_000, 95_990), step(48_000, 52_000));
            let allowed = before.max(after) * 4.0 + 1e-3;
            worst = worst.max(at / before.max(after).max(1e-6));
            assert!(at <= allowed, "{mode} {key} -> {to}: step {at} against the tone's {before} / {after}");
        }
    }
    println!("largest step around a control move, against the tone's own: {worst}x");
}

fn index_of(key: &str) -> u32 {
    DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap() as u32
}
