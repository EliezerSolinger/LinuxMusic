//! Syn Drum: the contract, the A/B against the compiled cmt `syndrum` (references in `tests/data/syndrum/ab/`, the
//! commands in its README), and the instrument's behaviour (the pitch of the note, the ring out, the velocity).

lm_plugin::contract_tests!(lm_plugins_instruments::syndrum::DESCRIPTOR, "syndrum");

use lm_plugin::instrument::{NoteStart, Synth};
use lm_plugin::testing::{Bench, note_off, note_on, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_instruments::syndrum::{DESCRIPTOR, SynDrum};
use lm_render::{ProcessSpec, Rng};
use lm_state::Value;

const RATE: u32 = 48_000;
const FRAMES: usize = 24_000;

/// A reference: little-endian f32, mono, 0.5 s at 48 kHz
fn reference(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// One strike of the port, as the instrument's synth makes it: the note's start, then the piece of [`FRAMES`]
fn strike(decay_time: f32, ratio: f32, freq: f32, velocity: f32) -> Vec<f32> {
    let synth = SynDrum::new(RATE as f32, decay_time, ratio);
    let mut voice = synth.voice();
    let mut rng = Rng::new(1);
    synth.start(&mut voice, &NoteStart { key: 45, velocity, freq }, &mut rng);
    let mut left = vec![0.0f32; FRAMES];
    let mut right = vec![0.0f32; FRAMES];
    synth.render(&mut voice, freq, &mut left, &mut right);
    assert_eq!(left, right, "mono");
    left
}

/// The port's residue against its reference: the largest difference, in dB under the reference's peak
fn residue_db(ours: &[f32], theirs: &[f32]) -> f64 {
    let peak = theirs.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let diff = ours.iter().zip(theirs).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    if diff == 0.0 { f64::NEG_INFINITY } else { 20.0 * f64::from(diff / peak).log10() }
}

fn ab(decay_time: f32, ratio: f32, freq: f32, velocity: f32, theirs: &[f32]) {
    let ours = strike(decay_time, ratio, freq, velocity);
    assert_eq!(ours.len(), theirs.len());
    let db = residue_db(&ours, theirs);
    assert!(db <= -90.0, "residue {db:.1} dB (decay {decay_time}, ratio {ratio}, {freq} Hz, velocity {velocity})");
}

#[test]
fn ab_against_the_compiled_plugin_at_the_defaults() {
    ab(0.35, 1.0, 110.0, 1.0, &reference(include_bytes!("data/syndrum/ab/defaults.f32")));
}

#[test]
fn ab_against_the_compiled_plugin_hard_and_fast() {
    ab(0.1, 4.0, 55.0, 0.5, &reference(include_bytes!("data/syndrum/ab/hard.f32")));
}

#[test]
fn ab_against_the_compiled_plugin_high_and_long() {
    ab(0.6, 0.3, 330.0, 0.8, &reference(include_bytes!("data/syndrum/ab/high.f32")));
}

fn render_state(state: &Value, frames: usize, release_at: Option<u64>) -> Vec<Vec<f32>> {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let complete = registry.complete("syndrum", state).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let resources = test_resources(registry.schemas(), "plugin:syndrum", &complete, RATE);
    let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
    let mut bench = Bench::instrument(registry.build("syndrum", state, &cx).unwrap(), spec, 2, 9);
    let mut events = vec![note_on(0, 1, 45, 1.0)];
    if let Some(at) = release_at {
        events.push(note_off(at, 1, 45));
    }
    bench.render(frames, 256, &events, false)
}

fn state(params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    Value::empty_object().with(lm_state::PARAMS_KEY, p)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The musical defaults sound at once: a strike at the note's velocity peaks near its full level
#[test]
fn the_defaults_are_audible_at_once() {
    let x = render_state(&state(&[]), 4_800, None);
    let p = peak(&x[0]);
    assert!((0.5..=1.5).contains(&p), "peak {p}");
    assert!(x[0][0].abs() < 1.0e-3, "it starts from rest");
}

/// Without the sweep (ratio 0) the note sounds at its pitch: 110 Hz (A2) within a cent, over 0.5 s
#[test]
fn the_pitch_is_the_notes_at_every_rate() {
    for rate in [44_100u32, 48_000, 96_000] {
        let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
        let st = state(&[("ratio", 0.0), ("decay", 1.0)]);
        let complete = registry.complete("syndrum", &st).unwrap();
        let spec = ProcessSpec { sample_rate: rate, max_block: 1024 };
        let resources = test_resources(registry.schemas(), "plugin:syndrum", &complete, rate);
        let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
        let mut bench = Bench::instrument(registry.build("syndrum", &st, &cx).unwrap(), spec, 2, 9);
        let x = bench.render(rate as usize / 2, 256, &[note_on(0, 1, 45, 1.0)], false);
        let ups: Vec<usize> = (1..x[0].len()).filter(|&i| x[0][i - 1] < 0.0 && x[0][i] >= 0.0).collect();
        let (a, b) = (ups[1], ups[ups.len() - 1]);
        let hz = (ups.len() - 2) as f64 * f64::from(rate) / (b - a) as f64;
        let cents = 1200.0 * (hz / 110.0).log2();
        assert!(cents.abs() < 1.0, "{rate} Hz: {hz} Hz, {cents:.3} cents");
    }
}

/// A drum is not let go: the note-off changes nothing, the strike rings out as without one
#[test]
fn the_note_off_does_not_cut_the_ring() {
    let st = state(&[("decay", 0.2)]);
    let held = render_state(&st, 2 * RATE as usize, None);
    let released = render_state(&st, 2 * RATE as usize, Some(RATE as u64 / 20));
    assert_eq!(held, released);
}

/// The ring ends on its own: rung out (below -120 dB) about 9.3 decay times after the strike, then silent
#[test]
fn the_ring_ends_and_frees_its_voice() {
    let x = render_state(&state(&[("decay", 0.2)]), 2 * RATE as usize, None);
    let end = (9.3 * 0.2 * f64::from(RATE)) as usize + 1;
    assert!(x[0][end..].iter().all(|v| *v == 0.0), "silent after the ring");
    assert!(peak(&x[0][..end]) > 0.1, "it rang");
}

/// The strike's force is its velocity: a louder strike is louder, and never quieter
#[test]
fn a_harder_strike_is_louder() {
    let softer = peak(&strike(0.35, 1.0, 110.0, 0.25));
    let harder = peak(&strike(0.35, 1.0, 110.0, 0.5));
    let full = peak(&strike(0.35, 1.0, 110.0, 1.0));
    assert!(softer < harder && harder < full, "{softer} {harder} {full}");
}

/// The largest sample-to-sample step of `x`, from index `from` on
fn max_step(x: &[f32], from: usize) -> f32 {
    x[from.max(1)..].iter().zip(&x[from.max(1) - 1..]).fold(0.0f32, |m, (b, a)| m.max((b - a).abs()))
}

/// The sweep at the top of the keyboard stays finite: the explicit step of the spring is stable only below 2 rad a
/// sample, and a sweep that starts above that (a high note with a sweep) used to blow up to NaN, which never frees
/// its voice
#[test]
fn a_sweep_at_the_top_of_the_keyboard_stays_finite() {
    for (freq, ratio) in [(12_543.0f32, 1.0f32), (8_372.0, 1.0), (2_093.0, 10.0), (12_543.0, 10.0)] {
        let x = strike(0.35, ratio, freq, 1.0);
        assert!(x.iter().all(|v| v.is_finite()), "{freq} Hz, ratio {ratio}: not finite");
        assert!(peak(&x) < 4.0, "{freq} Hz, ratio {ratio}: peak {}", peak(&x));
    }
}

/// A decay or a sweep changed during a tone gives no step larger than the tone's own (a click)
#[test]
fn a_control_changed_during_a_tone_gives_no_click() {
    let mut synth = SynDrum::new(RATE as f32, 0.5, 1.0);
    let mut voice = synth.voice();
    let mut rng = Rng::new(1);
    synth.start(&mut voice, &NoteStart { key: 45, velocity: 1.0, freq: 110.0 }, &mut rng);
    let mut left = vec![0.0f32; 4 * 256];
    let mut right = vec![0.0f32; 4 * 256];
    for (i, block) in (0..4).enumerate() {
        match block {
            2 => synth.set_param(1, 6.0),
            3 => synth.set_param(0, 0.1),
            _ => {}
        }
        let (l, r) = (&mut left[i * 256..(i + 1) * 256], &mut right[i * 256..(i + 1) * 256]);
        synth.render(&mut voice, 110.0, l, r);
    }
    let before = max_step(&left, 1);
    let at_change = max_step(&left, 2 * 256 - 1).max(max_step(&left, 3 * 256 - 1));
    assert!(at_change <= before * 1.05, "a step of {at_change} after the change, {before} before it");
}

/// A note struck again while it rings starts without a click: the second strike's voice begins from rest
#[test]
fn a_retrigger_while_ringing_gives_no_click() {
    let st = state(&[("decay", 0.5)]);
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let complete = registry.complete("syndrum", &st).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let resources = test_resources(registry.schemas(), "plugin:syndrum", &complete, RATE);
    let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
    let mut bench = Bench::instrument(registry.build("syndrum", &st, &cx).unwrap(), spec, 2, 9);
    let retrigger = RATE as u64 / 2;
    let events = [note_on(0, 1, 45, 1.0), note_on(retrigger, 2, 45, 1.0)];
    let x = bench.render(RATE as usize, 256, &events, false);
    let at = retrigger as usize;
    let before = max_step(&x[0], 1);
    let after = max_step(&x[0], at);
    assert!(after <= before * 1.05, "a step of {after} at the retrigger, {before} before it");
}
