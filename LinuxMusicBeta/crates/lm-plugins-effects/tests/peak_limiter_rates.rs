//! Peak limiter at every sample rate the app supports: the look-ahead and the ceiling history used to be sized from
//! the rate, and below about 21.3 kHz the look-ahead sits at its least (32 samples, equal to the detector's delay),
//! which left no room for the ceiling history and aborted the first sample (a modulo by zero). These tests hold the
//! unit to a finite output and the wall at 8, 16, 22.05, 32, 96 and 192 kHz, and hold 44.1 and 48 kHz to the
//! output the unit gave before that fix (the golden hashes below were taken from the unfixed code).

use std::cell::RefCell;

use lm_plugin::testing::Bench;
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::peak_limiter::{DESCRIPTOR, latency_in, look_ahead};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

thread_local! {
    static SOURCE: RefCell<Option<Box<dyn Fn(u64, usize) -> f32>>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

/// dBFS to linear
fn lin(level: f32) -> f32 {
    10f32.powf(level / 20.0)
}

/// A deterministic noise in -1 ..= 1 for a counter
fn noise(n: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(0x1234_5678_9abc_def1);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    ((x >> 40) as f32 / (1u64 << 23) as f32) - 1.0
}

/// Runs the limiter at `rate` on `channels` channels, with `params` and `character`, over `frames` frames of `f`
fn render(rate: u32, channels: u16, character: &str, params: &[(&str, f64)], frames: usize, f: impl Fn(u64, usize) -> f32 + 'static) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("character", Value::text(character));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = lm_plugin::testing::test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, usize::from(channels), 0, source).render(frames, 256, &[], false)
}

/// FNV-1a over the bit patterns of every sample, both channels
fn hash(out: &[Vec<f32>]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for c in out {
        for v in c {
            for b in v.to_bits().to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

/// The stereo input the golden hashes are taken on: two loud tones and a noise bed
fn stereo_input(n: u64, ch: usize) -> f32 {
    let t = n as f32 / 48_000.0;
    let tone = if ch == 0 { 1.7 * (t * 997.0 * std::f32::consts::TAU).sin() } else { 1.4 * (t * 3_100.0 * std::f32::consts::TAU).sin() };
    tone + 0.2 * noise(n * 2 + ch as u64)
}

const GOLDEN_SETTINGS: [&[(&str, f64)]; 3] = [
    &[("drive", 12.0), ("ceiling", -1.0), ("release", 50.0), ("auto", 0.0), ("link", 100.0)],
    &[("drive", 24.0), ("ceiling", -6.0), ("release", 200.0), ("auto", 1.0), ("link", 50.0)],
    &[("drive", 6.0), ("ceiling", -3.0), ("auto", 0.0), ("link", 0.0)],
];

/// The output of the unfixed code, as hashes: (rate, character, setting index, hash)
const GOLDEN: &[(u32, &str, usize, u64)] = &[
    (44100, "clean", 0, 0xfa04594a457d5152),
    (44100, "clean", 1, 0x6972bbff603c2734),
    (44100, "clean", 2, 0x120d41c064d5f05c),
    (44100, "fet", 0, 0xb6cf4d5958e51153),
    (44100, "fet", 1, 0x1c8d2fab2a15d10d),
    (44100, "fet", 2, 0x7b14b16f12dfc704),
    (44100, "diode", 0, 0xb752ee3f2e12a9df),
    (44100, "diode", 1, 0x95e0a7720254702d),
    (44100, "diode", 2, 0xb53774577cc83375),
    (48000, "clean", 0, 0x348c548983da64e2),
    (48000, "clean", 1, 0xdba9c115be20a886),
    (48000, "clean", 2, 0xf0046715440fdb3b),
    (48000, "fet", 0, 0x2014e03f4041918b),
    (48000, "fet", 1, 0x4d2ad3698696723c),
    (48000, "fet", 2, 0xf87d401a83c77552),
    (48000, "diode", 0, 0x05e8b4db7537e216),
    (48000, "diode", 1, 0xf6080e099b7c77f7),
    (48000, "diode", 2, 0x5316648e9ab03dfc),
];

#[test]
fn the_golden_output_at_44_1_and_48_khz_is_unchanged() {
    for &(rate, character, i, want) in GOLDEN {
        let out = render(rate, 2, character, GOLDEN_SETTINGS[i], 30_000, stereo_input);
        assert_eq!(hash(&out), want, "{rate} {character} setting {i}: output changed");
    }
}

#[test]
fn the_look_ahead_is_at_least_the_detector_delay_at_every_rate() {
    for rate in [8_000u32, 16_000, 22_050, 32_000, 44_100, 48_000, 96_000, 192_000] {
        let look = look_ahead(rate as f32);
        assert!(look >= 32, "{rate}: look-ahead {look}");
        assert_eq!(latency_in(rate as f32, false) as usize, look + 24, "{rate}: latency");
    }
}

/// A loud sine at each rate: the output is finite, and its sample peak is at or below the ceiling (0.1 dB)
#[test]
fn a_loud_sine_is_held_under_the_ceiling_at_every_rate() {
    let ceiling_db = -1.0f32;
    let wall = lin(ceiling_db) * lin(0.1);
    for rate in [8_000u32, 16_000, 22_050, 32_000, 96_000, 192_000] {
        for character in ["clean", "fet", "diode"] {
            for channels in [1u16, 2] {
                let params = [("drive", 24.0), ("ceiling", f64::from(ceiling_db)), ("release", 50.0), ("auto", 0.0)];
                let hz = 1_000.0f32.min(rate as f32 / 8.0);
                let out = render(rate, channels, character, &params, rate as usize / 2, move |n, _| {
                    1.8 * (n as f32 / rate as f32 * hz * std::f32::consts::TAU).sin()
                });
                for c in &out {
                    assert!(c.iter().all(|v| v.is_finite()), "{rate} {character} {channels} ch: not finite");
                    let top = c.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                    assert!(top <= wall, "{rate} {character} {channels} ch: peak {top} over {wall}");
                }
                println!("rate {rate} {character} {channels} ch: peak {:.4} dBFS", 20.0 * out[0].iter().fold(0.0f32, |m, v| m.max(v.abs())).log10());
            }
        }
    }
}

/// The maximiser (the clap-master floor is kept for it until it is checked): every mode runs finite at the low rates
#[test]
fn the_maximiser_runs_finite_at_the_low_rates() {
    use lm_plugins_effects::maximizer::DESCRIPTOR as MAX;
    for rate in [8_000u32, 16_000, 22_050] {
        for mode in ["hard", "scaling", "lookahead", "maximiser"] {
            SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(move |n, _| 1.8 * (n as f32 / rate as f32 * 500.0 * std::f32::consts::TAU).sin())));
            let registry = Registry::new(&[&MAX]).unwrap();
            let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object()).with("mode", Value::text(mode));
            let complete = registry.complete(MAX.id, &state).unwrap();
            let resources = lm_plugin::testing::test_resources(registry.schemas(), &MAX.type_name(), &complete, rate);
            let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
            let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
            let processor = registry.build(MAX.id, &state, &cx).unwrap();
            let out = Bench::effect(processor, spec, 2, 0, source).render(rate as usize / 2, 256, &[], false);
            assert!(out.iter().all(|c| c.iter().all(|v| v.is_finite())), "maximiser {mode} at {rate}: not finite");
        }
    }
}
