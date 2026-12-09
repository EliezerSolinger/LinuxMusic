//! What the contract's generated tests and the A/B do not reach: the reported latency, the mono sum on both sides,
//! no click when a knob moves, the extremes on one, two and three channels, the external cabinet and its latency, a
//! changed channel crossfading instead of ringing, and the reset. All under the allocation trap.

use std::sync::Arc;

use lm_plugin::testing::{Bench, Timed, largest_step, test_input};
use lm_plugin::{BuildContext, Loaded, Registry, ResourceView};
use lm_plugins_amplifikation::{DESCRIPTOR, KNOBS};
use lm_render::{EventKind, ProcessSpec, Processor, SampleData};
use lm_state::{PARAMS_KEY, Resource, Value};

struct Setup<'a> {
    channel: &'a str,
    cabinet: &'a str,
    knobs: [f64; 7],
    rate: u32,
    channels: u16,
    ir: Option<usize>,
}

impl Default for Setup<'_> {
    fn default() -> Self {
        Self {
            channel: "clean",
            cabinet: "int",
            knobs: [0.2, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5],
            rate: 48_000,
            channels: 2,
            ir: None,
        }
    }
}

fn state_of(s: &Setup<'_>) -> (Value, ResourceView) {
    let mut params = Value::empty_object();
    for (key, v) in KNOBS.iter().zip(s.knobs) {
        params = params.with(key, Value::real(v).unwrap());
    }
    let mut state = Value::empty_object()
        .with(PARAMS_KEY, params)
        .with("channel", Value::text(s.channel))
        .with("cabinet", Value::text(s.cabinet))
        .with("ir", Value::NULL);
    let mut resources = ResourceView::new();
    if let Some(frames) = s.ir {
        let key = Resource::of_content("audio", b"behaviour-ir").unwrap();
        let ir: Vec<f32> =
            (0..frames).map(|i| (-(i as f32) / 100.0).exp() * (((i * 7919) % 101) as f32 / 101.0 - 0.5)).collect();
        resources =
            resources.with(key.clone(), Loaded::Audio(Arc::new(SampleData::from_channels(s.rate, vec![ir]).unwrap())));
        state = state.with("ir", Value::resource(key));
    }
    (state, resources)
}

fn build(s: &Setup<'_>) -> (Box<dyn Processor>, ProcessSpec) {
    let (state, resources) = state_of(s);
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let spec = ProcessSpec { sample_rate: s.rate, max_block: 1024 };
    let cx = BuildContext { spec, resources: &resources, channels: s.channels, offline: false };
    (registry.build(DESCRIPTOR.id, &state, &cx).unwrap(), spec)
}

fn render(s: &Setup<'_>, total: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    let (p, spec) = build(s);
    Bench::effect(p, spec, usize::from(s.channels), 0, test_input).render(total, 100, events, true)
}

#[test]
fn the_latency_is_the_models_the_resamplings_and_the_external_cabinets() {
    // the legacy's `latency()`: 64 + 32 + 256 + 2 stages of 48 (the lead has a third)
    assert_eq!(build(&Setup::default()).0.latency(), 448);
    assert_eq!(build(&Setup { channel: "lead", ..Setup::default() }).0.latency(), 496);
    // 44.1 kHz: the model's 448 at the engine's rate, and the cushion of 256 (the converters add about nothing)
    let at_44100 = build(&Setup { rate: 44_100, ..Setup::default() }).0.latency();
    assert!((448 * 44_100 / 48_000 + 256..=448 * 44_100 / 48_000 + 256 + 8).contains(&at_44100), "{at_44100}");
    // the external cabinet convolves in blocks of 256, when there is an impulse response to convolve with
    assert_eq!(build(&Setup { cabinet: "ext", ir: Some(500), ..Setup::default() }).0.latency(), 448 + 256);
    assert_eq!(build(&Setup { cabinet: "ext", ..Setup::default() }).0.latency(), 448);
    assert_eq!(build(&Setup { cabinet: "off", ir: Some(500), ..Setup::default() }).0.latency(), 448);
}

#[test]
fn the_amp_is_mono_the_mean_of_the_sides_on_both() {
    let out = render(&Setup { channel: "rhythm", ..Setup::default() }, 8000, &[]);
    assert!(out[0][3000..].iter().any(|x| x.abs() > 0.01), "silent");
    assert_eq!(out[0], out[1], "the sides differ");
    // (the test input differs on the two channels: the result is of their mean, not of the left alone)
    let mono = render(&Setup { channel: "rhythm", channels: 1, ..Setup::default() }, 8000, &[]);
    assert!(mono[0][3000..].iter().any(|x| x.abs() > 0.01), "a mono channel is silent");
    assert_ne!(mono[0], out[0], "the mono channel heard the mean of two sides");
}

#[test]
fn moving_a_knob_does_not_click() {
    for channel in ["clean", "rhythm", "lead"] {
        for (index, key) in KNOBS.iter().enumerate() {
            for (from, to) in [(0.2, 0.9), (0.9, 0.1)] {
                let mut knobs = [0.5; 7];
                knobs[index] = from;
                let setup = Setup { channel, cabinet: "off", knobs, ..Setup::default() };
                let at = 12_000u64;
                let events = [Timed::new(at, EventKind::Param { index: index as u32, value: to as f32 })];
                let out = render(&setup, 16_000, &events);
                // the steady sound's own largest step, before the move and (a new level) well after it
                let steady = largest_step(&out[0], 8_000..12_000).max(largest_step(&out[0], 15_000..16_000));
                // (the output trails the input by the latency: from the move to a little after it)
                let step = largest_step(&out[0], 12_000..15_000);
                assert!(step <= 2.0 * steady + 0.01, "{channel} {key} {from}->{to}: a step of {step} against {steady}");
            }
        }
    }
}

#[test]
fn the_extremes_are_sane_on_one_two_and_three_channels() {
    for channels in [1u16, 2, 3] {
        for channel in ["clean", "rhythm", "lead"] {
            for cabinet in ["int", "off", "ext"] {
                for level in [0.0, 1.0] {
                    let setup =
                        Setup { channel, cabinet, knobs: [level; 7], channels, ir: Some(1500), ..Setup::default() };
                    let out = render(&setup, 6000, &[]);
                    assert_eq!(out.len(), usize::from(channels));
                    for ch in &out {
                        assert!(
                            ch.iter().all(|x| x.is_finite() && x.abs() < 100.0),
                            "{channels} {channel} {cabinet} {level}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_changed_channel_crossfades_instead_of_ringing() {
    // clean at full tilt, then the rhythm channel at full tilt: the old chain plays out, the new starts from rest
    let hot = |channel| Setup { channel, knobs: [1.0; 7], ..Setup::default() };
    let (p, spec) = build(&hot("clean"));
    let mut bench = Bench::effect(p, spec, 2, 0, test_input);
    let before = bench.render(10_000, 100, &[], true);
    let peak = before[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    for channel in ["rhythm", "lead", "clean"] {
        let (new, _) = build(&hot(channel));
        let (_, old) = bench.replace(new, true);
        drop(old);
        let out = bench.render(10_000, 100, &[], true);
        let swing = out[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(swing < 2.0 * peak, "{channel}: {swing} after a clean at {peak}");
    }
}

/// Noise for the first 6000 frames, then silence
fn burst(frame: u64, _channel: usize, _rate: u32) -> f32 {
    if frame >= 6000 {
        return 0.0;
    }
    let mut z = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((z >> 40) as f32 / 16_777_216.0 - 0.5) * 0.8
}

#[test]
fn a_reset_takes_the_whole_memory() {
    for channel in ["clean", "rhythm", "lead"] {
        let setup = Setup { channel, knobs: [1.0; 7], ..Setup::default() };
        // without the reset the amp rings on after the burst (its latency alone is 448 frames); with it, nothing
        let ring = |events: &[Timed]| {
            let (p, spec) = build(&setup);
            Bench::effect(p, spec, 2, 0, burst).render(9000, 100, events, true)
        };
        let rings = ring(&[]);
        assert!(rings[0][6100..6400].iter().any(|x| x.abs() > 1.0e-3), "{channel}: nothing rings after the burst");
        let reset = ring(&[Timed::new(6000, EventKind::AllSoundOff)]);
        assert!(reset[0][6000..].iter().all(|x| *x == 0.0), "{channel}: the reset left sound");
    }
}
