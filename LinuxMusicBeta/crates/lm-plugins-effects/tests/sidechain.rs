//! The key (sidechain) input of effects (`Effect::SIDECHAIN`, `process_keyed`): a probe effect that plays back the key
//! it is given. It gets exactly the frames routed to its port, aligned with its own, at any block size and on any
//! channel layout; none when nothing is routed; and the descriptor's ports declare the input where the compiler and
//! the GUI's sidechain menus look.

use lm_base::Result;
use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, PluginKind, Registry, TestHints, Velocity};
use lm_plugins_effects::effect::{Effect, EffectProcessor, Knobs, sidechain_ports};
use lm_render::{ProcessSpec, Processor};
use lm_state::{NodeSchema, PARAMS_KEY, ParamSpec, Value};

const RATE: u32 = 48_000;

/// Outputs its key (`Some`) or a marker (`None`) in place of its signal, and counts the calls of each kind
struct Probe;

const NONE_MARK: f32 = 9.0;

impl Effect for Probe {
    const SIDECHAIN: bool = true;

    fn set_param(&mut self, _: usize, _: f32) {}

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        match key {
            Some(k) => {
                assert_eq!(k.len(), frames.len(), "the key has the signal's frames");
                // the signal is on the key's side too: the output carries both (signal + key * 1000)
                for (f, k) in frames.iter_mut().zip(k) {
                    *f = [f[0] + k[0] * 1000.0, f[1] + k[1] * 1000.0];
                }
            }
            None => {
                for f in frames.iter_mut() {
                    *f = [NONE_MARK, NONE_MARK];
                }
            }
        }
    }

    fn reset(&mut self) {}

    fn adopt(&mut self, _: &mut Self) -> bool {
        true
    }
}

fn schemas() -> Vec<NodeSchema> {
    vec![NodeSchema::new("plugin:sidechain-probe", 1).param(ParamSpec::new("x", 0.0, 1.0, 0.0))]
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let _ = Knobs::<1>::from_state(state, &["x"])?;
    EffectProcessor::build(cx, || Ok(Probe))
}

static DESCRIPTOR: Descriptor = Descriptor {
    id: "sidechain-probe",
    name: "plugin.sidechain-probe.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

/// The signal: distinct per sample and channel
fn signal(frame: u64, ch: usize, _: u32) -> f32 {
    0.001 * (frame % 1000) as f32 + 0.0001 * ch as f32
}

/// The key: another function, so that mixing them up would show. Channel 0 and 1 of the sidechain: its left and right
fn key(frame: u64, ch: usize, _: u32) -> f32 {
    0.002 * ((frame * 7) % 500) as f32 - 0.5 + 0.05 * ch as f32
}

fn play(channels: usize, block: usize, key_fn: Option<fn(u64, usize, u32) -> f32>, frames: usize) -> Vec<Vec<f32>> {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object());
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect_keyed(processor, spec, channels, 0, signal, key_fn);
    bench.render(frames, block, &[], true)
}

#[test]
fn the_descriptor_declares_one_stereo_sidechain_port() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = registry.defaults(DESCRIPTOR.id).unwrap();
    let ports = registry.ports(DESCRIPTOR.id, &state).unwrap();
    assert!(ports.outputs.is_empty());
    assert_eq!(ports.sidechains.len(), 1);
    assert_eq!(&*ports.sidechains[0].key, "sidechain");
    assert_eq!(ports.sidechains[0].channels, 2);
}

#[test]
fn a_stereo_effect_gets_exactly_the_routed_frames_at_any_block_size() {
    let n = 1500;
    for block in [1, 7, 37, 64, 100, 255, 256] {
        let out = play(2, block, Some(key), n);
        for f in 0..n {
            for ch in 0..2 {
                let want = signal(f as u64, ch, RATE) + 1000.0 * key(f as u64, ch, RATE);
                assert!((out[ch][f] - want).abs() < 1e-2, "block {block} frame {f} ch {ch}: {} vs {want}", out[ch][f]);
            }
        }
    }
}

#[test]
fn nothing_routed_means_none() {
    for block in [1, 64, 256] {
        for channels in [1, 2, 3, 4] {
            let out = play(channels, block, None, 600);
            for (ch, c) in out.iter().enumerate() {
                assert!(c.iter().all(|x| (*x - NONE_MARK).abs() < 1e-6), "block {block} channels {channels} ch {ch}");
            }
        }
    }
}

#[test]
fn every_pair_hears_the_same_key_and_a_mono_channel_the_mean_of_its_sides() {
    let n = 600;
    // four channels: two pairs, both hear the key's left and right
    let out = play(4, 100, Some(key), n);
    for f in 0..n {
        for ch in 0..4 {
            let want = signal(f as u64, ch, RATE) + 1000.0 * key(f as u64, ch % 2, RATE);
            assert!((out[ch][f] - want).abs() < 1e-2, "frame {f} ch {ch}");
        }
    }
    // three channels: the odd last one is mono: its two sides are the same signal, so the output is the mean of
    // (signal + key left) and (signal + key right)
    let out = play(3, 64, Some(key), n);
    for f in 0..n {
        let want = signal(f as u64, 2, RATE) + 1000.0 * 0.5 * (key(f as u64, 0, RATE) + key(f as u64, 1, RATE));
        assert!((out[2][f] - want).abs() < 1e-2, "frame {f}");
    }
}
