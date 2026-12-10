//! Chaos oscillator: the contract, and the A/B against the CAPS "Lorenz" and "Roessler" plugins (`caps.so`, rendered
//! with `tools/ladspa-ab/render`; the commands are in `data/chaososc/ab/README`). The port is bit-exact over the whole
//! run of each reference: the chaotic orbits would carry any last-bit difference apart, so this is the strict test.

lm_plugin::contract_tests!(lm_plugins_instruments::chaos_osc::DESCRIPTOR, "chaososc");

use lm_plugin::testing::{Bench, Timed, note_off, note_on, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_instruments::chaos_osc::{DESCRIPTOR, Mode, Source, crossings_per_step, port_step, step_for_hz};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48_000;
const SEED: u64 = 9;

/// The Park-Miller sequence of the plugin's `rand()` (seed 1), as f32 draws
fn park_miller(n: usize) -> Vec<f32> {
    let mut s: u64 = 1;
    (0..n)
        .map(|_| {
            s = s * 16807 % 2_147_483_647;
            s as f32 / 2_147_483_647.0
        })
        .collect()
}

fn reference(name: &str) -> Vec<f32> {
    let path = format!("{}/tests/data/chaososc/ab/{name}.f32", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap().chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The residue of `a` against `b`, in dB (the error energy over the signal energy)
fn residue_db(a: &[f32], b: &[f32]) -> f64 {
    let sig: f64 = b.iter().map(|v| f64::from(*v).powi(2)).sum();
    let err: f64 = a.iter().zip(b).map(|(x, y)| f64::from(x - y).powi(2)).sum();
    10.0 * (err / sig).log10()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

/// The source as the reference drives it: `frames` samples from the start draws, in blocks of 256 (the renderer's)
fn ours(mode: Mode, h: f32, mix: [f32; 3], volume: f32, frames: usize) -> Vec<f32> {
    let draws = park_miller(2);
    let mut src = Source::new(mode, volume, [draws[0], draws[1]]);
    let mut out = vec![0.0f32; frames];
    let mut view = vec![[0.0f32; 2]; 256];
    for chunk in out.chunks_mut(256) {
        let len = chunk.len();
        src.render(port_step(mode, h), mix, volume, chunk, &mut view[..len]);
    }
    out
}

/// The four references are bit-exact: the port fuses the operations as the reference's compiler does (see the module
/// header), so the residue is the floor of the arithmetic (no difference at all), and the test asks for at least -150 dB
#[test]
fn ab_lorenz_a_matches_the_original_over_the_whole_run() {
    let r = reference("lorenz_a");
    let o = ours(Mode::Lorenz, 0.3, [1.0, 0.0, 0.0], 0.5, r.len());
    assert!(residue_db(&o, &r) < -150.0, "residue {:.1} dB", residue_db(&o, &r));
}

#[test]
fn ab_lorenz_b_matches_the_original_over_the_whole_run() {
    let r = reference("lorenz_b");
    let o = ours(Mode::Lorenz, 0.05, [0.3, 1.0, 0.7], 1.0, r.len());
    assert!(residue_db(&o, &r) < -150.0, "residue {:.1} dB", residue_db(&o, &r));
}

#[test]
fn ab_rossler_a_matches_the_original_over_the_whole_run() {
    let r = reference("rossler_a");
    let o = ours(Mode::Rossler, 0.1, [1.0, 0.5, 0.0], 0.5, r.len());
    assert!(residue_db(&o, &r) < -150.0, "residue {:.1} dB", residue_db(&o, &r));
}

#[test]
fn ab_rossler_b_matches_the_original_over_the_whole_run() {
    let r = reference("rossler_b");
    let o = ours(Mode::Rossler, 0.05, [0.5, 0.0, 1.0], 0.8, r.len());
    assert!(residue_db(&o, &r) < -150.0, "residue {:.1} dB", residue_db(&o, &r));
}

/// One render of the instrument in a state, as the host builds it
fn render(state: &Value, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let complete = registry.complete("chaososc", state).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let resources = test_resources(registry.schemas(), "plugin:chaososc", &complete, RATE);
    let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
    let mut bench = Bench::instrument(registry.build("chaososc", state, &cx).unwrap(), spec, 2, SEED);
    bench.render(frames, 256, events, false)
}

fn state(mode: &str, params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    Value::empty_object().with("mode", Value::text(mode)).with(lm_state::PARAMS_KEY, p)
}

#[test]
fn both_modes_are_audible_at_their_defaults() {
    for mode in ["lorenz", "rossler"] {
        let x = render(&state(mode, &[]), RATE as usize, &[note_on(0, 1, 45, 1.0)]);
        assert!(rms(&x[0][RATE as usize / 4..]) > 0.05, "{mode}: silent at the defaults");
        assert_eq!(x[0], x[1], "{mode}: a mono note on both sides");
    }
}

#[test]
fn the_two_modes_sound_different() {
    let a = render(&state("lorenz", &[]), 24_000, &[note_on(0, 1, 45, 1.0)]);
    let b = render(&state("rossler", &[]), 24_000, &[note_on(0, 1, 45, 1.0)]);
    let d: Vec<f32> = a[0].iter().zip(&b[0]).map(|(x, y)| x - y).collect();
    assert!(rms(&d) > 0.05, "the modes differ by {}", rms(&d));
}

/// The output crosses zero as often as the note's frequency says (two crossings a cycle), from 110 Hz to 1.76 kHz (MIDI
/// key 45 is A2, 110 Hz; each octave doubles it): within 100 cents for Lorenz, whose orbit's rate differs by up to about
/// 60 cents from one start to another, and within 60 cents for Rössler
#[test]
fn the_crossing_rate_is_the_note_in_both_modes() {
    for mode in ["lorenz", "rossler"] {
        for (key, hz) in [(45u8, 110.0f64), (57, 220.0), (69, 440.0), (81, 880.0), (93, 1760.0)] {
            // (six seconds: the Lorenz orbit switches lobes at random, which two seconds do not average)
            let frames = 6 * RATE as usize;
            let x = render(&state(mode, &[]), frames, &[note_on(0, 1, key, 1.0)]);
            let s = &x[0][RATE as usize / 5..];
            let mean = s.iter().map(|v| f64::from(*v)).sum::<f64>() / s.len() as f64;
            let c = s.windows(2).filter(|w| (f64::from(w[0]) - mean) * (f64::from(w[1]) - mean) < 0.0).count();
            let measured = c as f64 / 2.0 / (s.len() as f64 / f64::from(RATE));
            let cents = 1200.0 * (measured / hz).log2();
            let tolerance = if mode == "lorenz" { 100.0 } else { 60.0 };
            assert!(cents.abs() < tolerance, "{mode} key {key}: {measured:.1} Hz for {hz} Hz ({cents:+.0} cents)");
        }
    }
}

#[test]
fn the_step_follows_the_note_and_stays_in_the_sub_stepping_range() {
    // the crossing rate the step gives (two crossings a cycle) is the note
    for mode in [Mode::Lorenz, Mode::Rossler] {
        let step = step_for_hz(mode, 440.0, 48_000.0);
        let hz = crossings_per_step(mode) * step * 48_000.0 / 2.0;
        assert!((hz - 440.0).abs() < 1e-9, "{mode:?}: {hz}");
    }
    assert!(step_for_hz(Mode::Rossler, 1.0e6, 48_000.0) <= 0.32 + 1e-12);
}

#[test]
fn velocity_is_the_level() {
    let full = render(&state("lorenz", &[]), 24_000, &[note_on(0, 1, 45, 1.0)]);
    let half = render(&state("lorenz", &[]), 24_000, &[note_on(0, 1, 45, 0.5)]);
    let ratio = rms(&half[0][4000..]) / rms(&full[0][4000..]);
    assert!((ratio - 0.5).abs() < 0.01, "ratio {ratio}");
}

#[test]
fn a_note_lets_go_unless_it_is_a_drone() {
    let frames = RATE as usize * 2;
    let release_at = u64::from(RATE) / 2;
    let held = render(&state("rossler", &[]), frames, &[note_on(0, 1, 45, 1.0), note_off(release_at, 1, 45)]);
    let tail = &held[0][RATE as usize * 3 / 2..];
    assert!(rms(tail) < 1e-6, "silent after the release: {}", rms(tail));

    let drone =
        render(&state("rossler", &[("drone", 1.0)]), frames, &[note_on(0, 1, 45, 1.0), note_off(release_at, 1, 45)]);
    assert!(rms(&drone[0][RATE as usize * 3 / 2..]) > 0.05, "a drone sounds past its note-off");
}
