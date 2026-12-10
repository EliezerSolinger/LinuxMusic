//! What the three X-Over tests share: the cases' inputs, the port's rendering with its band outputs, the comparison
//! with the references (`tests/data/calf/xover<n>band/`, made by `tools/ladspa-ab/render`; their commands are in each
//! folder's README and are written by `write_references_inputs` behind `LM_CALF_REFS_OUT=<dir>`).
//!
//! The renderer restores the values it is given after connecting the ports (Calf writes its own defaults into them),
//! and the LADSPA hints differ from `metadata.cpp` (the transitions' defaults): every control is given explicitly, to
//! both sides, from the metadata.cpp defaults with each case's changes on top.
#![allow(dead_code)]

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

pub const RATE: u32 = 48_000;

/// Frames of silence before each case's signal. The original calls `params_changed` at the start of every block, and
/// the transitions of its 4-band unit take three calls to reach their settings (each is held between neighbours that
/// are not in place yet), so for the first two blocks of the renderer (256 frames each) its first transition is at
/// 10 Hz; the port has every transition in place from the first sample. The filters have no memory of the silence,
/// so from the first frame of the signal the two have the same coefficients and the same states
pub const LEAD: usize = 256;

/// A unit under test
pub struct Unit {
    pub bands: usize,
    pub descriptor: &'static Descriptor,
    /// The folder of its references under `tests/data/calf/`, and the renderer's label
    pub dir: &'static str,
    pub label: &'static str,
    /// The transitions' defaults (metadata.cpp)
    pub freqs: &'static [f64],
    /// The frames of every case (the references stay under 300 KB a unit)
    pub frames: usize,
}

pub struct Case {
    pub name: &'static str,
    pub input: fn(u64, usize) -> f32,
    pub params: &'static [(&'static str, f64)],
    /// `lr2`, `lr4` or `lr8`
    pub mode: &'static str,
}

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise at half scale
pub fn steady(frame: u64, ch: usize) -> f32 {
    0.5 * noise(frame, ch)
}

/// Noise near full scale, hotter on the left
pub fn hot(frame: u64, ch: usize) -> f32 {
    (if ch == 0 { 1.4 } else { 0.9 }) * noise(frame, ch)
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the first 2400 frames, then 600 Hz, a different level on each side
pub fn sweep(frame: u64, ch: usize) -> f32 {
    let total = 2400.0f64 / f64::from(RATE);
    let t = frame as f64 / f64::from(RATE);
    let phase = if frame < 2400 {
        std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total))
    } else {
        std::f64::consts::TAU * 600.0 * t
    };
    let gain = if ch == 0 { 0.5 } else { 0.4 };
    (gain * phase.sin()) as f32
}

/// A click at the start and another 100 ms on, on a quiet tone: the delays and the ring's wrap show in it
pub fn clicks(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let tone = 0.1 * (std::f32::consts::TAU * (300.0 + 100.0 * ch as f32) * t).sin();
    let click = if frame == 10 || frame == 4810 { 0.8 } else { 0.0 };
    tone + click
}

/// Every control of the unit at its metadata.cpp default, by the state's key
fn defaults(unit: &Unit) -> Vec<(String, f64)> {
    let mut out = vec![("level".to_owned(), 1.0)];
    for (i, f) in unit.freqs.iter().enumerate() {
        out.push((format!("freq{i}"), *f));
    }
    for b in 1..=unit.bands {
        out.push((format!("level{b}"), 1.0));
        out.push((format!("active{b}"), 1.0));
        out.push((format!("phase{b}"), 0.0));
        out.push((format!("delay{b}"), 0.0));
    }
    out
}

fn settings(unit: &Unit, case: &Case) -> Vec<(String, f64)> {
    let mut out = defaults(unit);
    for (k, v) in case.params {
        match out.iter_mut().find(|(name, _)| name == k) {
            Some(slot) => slot.1 = *v,
            None => panic!("{}: no parameter {k}", case.name),
        }
    }
    out
}

/// The renderer's name of a state key
fn ladspa_name(key: &str) -> String {
    if key == "level" {
        return "Gain".to_owned();
    }
    if let Some(i) = key.strip_prefix("freq") {
        return format!("Transition {}", i.parse::<usize>().unwrap() + 1);
    }
    for (prefix, name) in [("level", "Gain"), ("active", "Active"), ("phase", "Phase"), ("delay", "Delay")] {
        if let Some(n) = key.strip_prefix(prefix) {
            return format!("{name} {n}");
        }
    }
    panic!("{key}")
}

fn mode_index(mode: &str) -> usize {
    ["lr2", "lr4", "lr8"].iter().position(|m| *m == mode).unwrap()
}

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(steady);
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    if (frame as usize) < LEAD { 0.0 } else { INPUT.with(|i| i.get())(frame - LEAD as u64, ch) }
}

/// The port's output over a case: the main pair, then each band's pair (`2 + 2 * bands` channels)
pub fn render_port(unit: &Unit, case: &Case) -> Vec<Vec<f32>> {
    render_with(unit, &settings(unit, case), case.mode, 2, case.input, LEAD + unit.frames)
}

/// The port's output for `channels` channels of the effect (1: a mono channel) over `input`
pub fn render_with(
    unit: &Unit,
    params: &[(String, f64)],
    mode: &str,
    channels: u16,
    input: fn(u64, usize) -> f32,
    frames: usize,
) -> Vec<Vec<f32>> {
    let d = unit.descriptor;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect_split(processor, spec, usize::from(channels), unit.bands, 0, input_fn);
    bench.render(frames, 256, &[], false)
}

fn reference(unit: &Unit, name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf").join(unit.dir).join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let n = 2 * unit.bands;
    let mut chans = vec![Vec::new(); n];
    for frame in floats.chunks_exact(n) {
        for (c, x) in frame.iter().enumerate() {
            chans[c].push(*x);
        }
    }
    chans
}

/// The A/B of every case: each band's two sides against the renderer's, and the main output against the sum of the
/// renderer's bands (in the order the port adds them), under 90 dB below the references' peak. Prints the residues
pub fn check_against_reference(unit: &Unit, cases: &[Case]) {
    for case in cases {
        let ours = render_port(unit, case);
        let theirs = reference(unit, case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (k, reference) in theirs.iter().enumerate() {
            assert_eq!(ours[2 + k].len(), reference.len(), "{}", case.name);
            for (x, y) in ours[2 + k].iter().zip(reference) {
                worst = worst.max((x - y).abs());
            }
        }
        let mut worst_main = 0.0f32;
        for side in 0..2 {
            for i in 0..LEAD + unit.frames {
                let mut sum = 0.0f32;
                for b in 0..unit.bands {
                    sum += theirs[2 * b + side][i];
                }
                worst_main = worst_main.max((ours[side][i] - sum).abs());
            }
        }
        let bands = 20.0 * (worst / peak).max(1e-12).log10();
        let main = 20.0 * (worst_main / peak).max(1e-12).log10();
        println!("{} {}: bands residue {bands:.1} dB, main {main:.1} dB (peak {peak:.4})", unit.dir, case.name);
        assert!(bands < -90.0, "{}: the bands' residue {bands} dB", case.name);
        assert!(main < -90.0, "{}: the main output's residue {main} dB", case.name);
    }
}

/// Writes the inputs and the renderer's command lines for the references (behind `LM_CALF_REFS_OUT`)
pub fn write_references_inputs(unit: &Unit, cases: &[Case]) {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir).join(unit.dir);
    fs::create_dir_all(&dir).unwrap();
    let mut commands = String::new();
    for case in cases {
        let mut bytes = Vec::new();
        for frame in 0..(LEAD + unit.frames) as u64 {
            for ch in 0..2 {
                let x = if (frame as usize) < LEAD { 0.0 } else { (case.input)(frame - LEAD as u64, ch) };
                bytes.extend_from_slice(&x.to_le_bytes());
            }
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let mut line = format!(
            "render <veal.so> {} 48000 {name}.in.f32 {name}.f32 \"Filter Mode={}\"",
            unit.label,
            mode_index(case.mode),
            name = case.name
        );
        for (k, v) in settings(unit, case) {
            line.push_str(&format!(" \"{}={v}\"", ladspa_name(&k)));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The main output is the sum of the bands, in the order the port adds them, bit for bit
pub fn main_is_the_sum_of_the_bands(unit: &Unit, case: &Case) {
    let out = render_port(unit, case);
    for side in 0..2 {
        for i in 0..LEAD + unit.frames {
            let mut sum = 0.0f32;
            for b in 0..unit.bands {
                sum += out[2 + 2 * b + side][i];
            }
            assert_eq!(out[side][i].to_bits(), sum.to_bits(), "{} side {side} frame {i}", case.name);
        }
    }
}

/// A mono channel: the effect hears one signal on both sides; the main output is the one signal, the bands as the
/// stereo unit's on the same signal
pub fn mono_channel_is_the_unit_with_both_sides_alike(unit: &Unit) {
    fn tone(frame: u64, _ch: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * 700.0 * frame as f32 / RATE as f32).sin()
    }
    let params = defaults(unit);
    let mono = render_with(unit, &params, "lr4", 1, tone, 2400);
    let stereo = render_with(unit, &params, "lr4", 2, tone, 2400);
    assert_eq!(mono.len(), 1 + 2 * unit.bands);
    assert_eq!(stereo.len(), 2 + 2 * unit.bands);
    let peak = mono[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.01, "the mono channel is silent");
    for i in 0..2400 {
        assert!((mono[0][i] - stereo[0][i]).abs() < 1e-6, "main, frame {i}");
        for b in 0..2 * unit.bands {
            assert_eq!(mono[1 + b][i].to_bits(), stereo[2 + b][i].to_bits(), "output {b}, frame {i}");
        }
    }
}
