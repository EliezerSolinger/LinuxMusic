//! Vectorscope: the contract, and the proof that this measuring instrument does not colour the sound: the audio
//! passes bit for bit on any number of channels and for any block size, with either switch, at any level. What its
//! live frame shows (the pairs, their order and count, block-size independence, a mono channel) is proved on the
//! plugin's own tests (`src/vectorscope.rs`), where the frame can be read.

mod measure;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::vectorscope::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::vectorscope::DESCRIPTOR, "vectorscope");

const RATE: u32 = 48_000;

/// A different signal on every channel (a swap or a mix between channels would show), with steps, a hot
/// stretch past full scale, and a tiny stretch in the denormals
fn input(frame: u64, ch: usize, rate: u32) -> f32 {
    let t = frame as f64 / f64::from(rate);
    let hz = 220.0 * (ch as f64 + 1.5);
    let base = (0.5 / (ch as f64 + 1.0) * (t * hz * std::f64::consts::TAU).sin()) as f32;
    match frame % 4000 {
        0..=99 => if frame % 2 == 0 { 1.5 } else { -1.5 },
        100..=199 => 1.0e-39 * (ch as f32 + 1.0),
        _ => base,
    }
}

fn run(channels: u16, block: usize, params: &[(&str, f64)], frames: usize) -> (Vec<Vec<f32>>, u32) {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let latency = processor.latency();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    (bench.render(frames, block, &[], false), latency)
}

fn expected(channels: usize, frames: usize) -> Vec<Vec<f32>> {
    (0..channels).map(|ch| (0..frames as u64).map(|i| input(i, ch, RATE)).collect()).collect()
}

fn same_bits(a: &[Vec<f32>], b: &[Vec<f32>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits()))
}

#[test]
fn the_audio_passes_bit_for_bit_on_one_to_four_channels() {
    for channels in 1..=4u16 {
        let (out, latency) = run(channels, 256, &[], 20_000);
        assert_eq!(latency, 0, "no latency");
        assert!(same_bits(&out, &expected(usize::from(channels), 20_000)), "{channels} channels");
    }
}

#[test]
fn the_audio_is_the_same_for_any_block_size() {
    for channels in [1u16, 2] {
        for block in [1usize, 3, 64, 255, 256] {
            let (out, _) = run(channels, block, &[], 9_000);
            assert!(same_bits(&out, &expected(usize::from(channels), 9_000)), "{channels} channels, blocks of {block}");
        }
    }
}

#[test]
fn neither_switch_touches_the_audio() {
    for params in [&[("logarithmic", 1.0)][..], &[("linesMode", 0.0)], &[("logarithmic", 1.0), ("linesMode", 0.0)]] {
        for channels in [1u16, 2] {
            let (out, _) = run(channels, 256, params, 9_000);
            assert!(same_bits(&out, &expected(usize::from(channels), 9_000)), "{params:?} on {channels}");
        }
    }
}

#[test]
fn a_tone_keeps_its_level_to_the_last_digit_and_adds_no_harmonic_or_noise() {
    for channels in [1u16, 2] {
        for db in [-60.0f32, 0.0, 20.0] {
            let out = measure::render(&DESCRIPTOR, channels, &[], measure::Signal::at(1000.0, db), 96_000);
            let peak = measure::Signal::at(1000.0, db).peak;
            // measured: the gain and the residue are the correlation's own rounding, nothing the unit adds
            assert!(measure::db(measure::tone(&out[0], 1000.0, 48_000) / peak).abs() < 1e-3, "{channels} ch, {db} dB");
            assert!(measure::residue_dbfs(&out[0], 1000.0, 48_000) < measure::db(peak) - 100.0, "{channels} ch, {db} dB");
            let (h2, h3) = measure::harmonics(&out[0], 1000.0, 48_000);
            assert!(h2 < 1e-4 && h3 < 1e-4, "harmonics {h2} {h3}");
        }
    }
}

#[test]
fn silence_stays_exactly_silent() {
    for channels in [1u16, 2] {
        let out = measure::render(&DESCRIPTOR, channels, &[], measure::Signal::SILENCE, 20_000);
        assert!(out.iter().all(|c| c.iter().all(|x| x.to_bits() == 0)), "no noise, no DC");
    }
}

#[test]
fn the_extremes_are_sane_on_one_and_two_channels() {
    for channels in [1u16, 2] {
        let params = [("logarithmic", 1.0), ("linesMode", 1.0)];
        let out = measure::render(&DESCRIPTOR, channels, &params, measure::Signal::at(997.0, 20.0), 48_000);
        assert!(measure::sane(&out));
    }
}
