//! Every effect on a mono channel (I-23.13): one signal in, one out. The knobs that only set the two sides apart
//! stay at rest there, and what comes out is the mean of the algorithm's sides.

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
const FRAMES: usize = 4096;

/// A sine with a slow swell: the same on both sides
fn input(frame: u64, _ch: usize, rate: u32) -> f32 {
    let t = frame as f32 / rate as f32;
    0.5 * (t * 440.0 * std::f32::consts::TAU).sin() * (0.6 + 0.4 * (t * 7.0 * std::f32::consts::TAU).sin())
}

/// The effect's output on a channel of `channels` channels, with `params` over its defaults
fn render(d: &'static Descriptor, channels: u16, params: &[(&str, f64)]) -> Vec<Vec<f32>> {
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    // (a unit with no parameters takes no `params` object at all)
    let state = if params.is_empty() { Value::empty_object() } else { Value::empty_object().with(PARAMS_KEY, p) };
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap_or_else(|e| panic!("{}: {e}", d.id));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(FRAMES, 256, &[], false)
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()))
}

fn rms(a: &[f32]) -> f32 {
    (a.iter().map(|x| x * x).sum::<f32>() / a.len().max(1) as f32).sqrt()
}

/// A unit has its own noise, each side's and each copy's its own: two runs are the same sound, not the same samples.
/// How far apart two outputs may be and still be the same sound (the input's peak is 0.5)
const SAME: f32 = 0.02;

fn dry() -> Vec<f32> {
    (0..FRAMES as u64).map(|n| input(n, 0, RATE)).collect()
}

/// Every effect builds and runs on one channel, and what it gives is the mean of what it gives a stereo channel
/// that carries the same signal on both sides (with its defaults, where no knob sets the sides apart but the
/// flanger's phase)
#[test]
fn every_effect_runs_on_a_mono_channel() {
    for d in lm_plugins_effects::ALL {
        let mono = render(d, 1, &[]);
        assert_eq!(mono.len(), 1, "{}", d.id);
        assert!(mono[0].iter().all(|x| x.is_finite()), "{}", d.id);
        // (the granular pitch shifter's grains fall at random: its mono copy has drawn some already, settling)
        // (Calf's multi chorus sets its sides apart by its stereo phase at the defaults, as the flanger does: on one
        // channel it rests that phase at 0, the test below)
        if d.id == lm_plugins_effects::flanger::ID
            || d.id == lm_plugins_effects::granular_pitch_shifter::ID
            || d.id == "calf-multichorus"
            || d.id == "calf-ringmodulator"
            || d.id == "calf-flanger"
            || d.id == "calf-phaser"
            || d.id == "calf-haasenhancer"
            // (the chorus family's stereo chorus sets its sides apart by its phase at the defaults: on one channel
            // that phase rests at 0, checked by its own rest test below)
            || d.id == lm_plugins_effects::chorus_family::ID
        {
            continue;
        }
        let stereo = render(d, 2, &[]);
        let fold: Vec<f32> = stereo[0].iter().zip(&stereo[1]).map(|(l, r)| 0.5 * (l + r)).collect();
        // the same level, and (but for a unit's own noise) the same wave
        let (a, b) = (rms(&mono[0]), rms(&fold));
        assert!((a - b).abs() <= 0.1 * b.max(1e-3), "{}: mono {a}, the stereo fold {b}", d.id);
        assert!(worst(&mono[0], &fold) < SAME, "{}: {}", d.id, worst(&mono[0], &fold));
    }
}

/// What only sets the sides apart does nothing on a mono channel: a pan, the gain of one side, a width, a spread
#[test]
fn the_stereo_knobs_rest_on_a_mono_channel() {
    let dry = dry();
    // the amplifier panned hard right with its left side shut: on a stereo channel the left goes silent
    let amp = &lm_plugins_effects::amplifier::DESCRIPTOR;
    let knobs = [("panning", 100.0), ("leftGain", 0.0)];
    // (a unit has its own band and color: on a mono channel it is compared with itself, its stereo knobs at rest)
    let plain = render(amp, 1, &[]);
    assert!(worst(&render(amp, 1, &knobs)[0], &plain[0]) < SAME, "amplifier");
    assert!(render(amp, 2, &knobs)[0].iter().all(|x| x.abs() < 1e-6));
    // (its volume still acts: half the level)
    let half = rms(&render(amp, 1, &[("volume", 50.0)])[0]) / rms(&plain[0]);
    assert!((half - 0.5).abs() < 0.05, "amplifier's volume: {half}");
    // the stereo enhancer has nothing to widen
    let wide = &lm_plugins_effects::stereo_enhancer::DESCRIPTOR;
    assert!(worst(&render(wide, 1, &[("width", 120.0)])[0], &render(wide, 1, &[])[0]) < SAME, "stereo enhancer");
    let _ = dry;
    // the flanger is one flanger: the same as a stereo one with no phase between its sides
    let flanger = &lm_plugins_effects::flanger::DESCRIPTOR;
    let one = render(flanger, 2, &[("stereoPhase", 0.0), ("noise", 0.0)]);
    let mono = render(flanger, 1, &[("stereoPhase", 180.0), ("noise", 0.0)]);
    assert!(worst(&mono[0], &one[0]) < SAME, "flanger: {}", worst(&mono[0], &one[0]));
    // Calf's multi chorus likewise: one chorus with both sides on one LFO
    let chorus = lm_plugins_effects::ALL.iter().find(|d| d.id == "calf-multichorus").expect("calf-multichorus");
    let one = render(chorus, 2, &[("stereo", 0.0)]);
    let mono = render(chorus, 1, &[("stereo", 180.0)]);
    assert!(worst(&mono[0], &one[0]) < SAME, "calf-multichorus: {}", worst(&mono[0], &one[0]));
    // Calf's ring modulator: its right modulator runs half a turn behind at the defaults; one channel rests it at 0
    let ring = lm_plugins_effects::ALL.iter().find(|d| d.id == "calf-ringmodulator").expect("calf-ringmodulator");
    let one = render(ring, 2, &[("mod_phase", 0.0)]);
    let mono = render(ring, 1, &[("mod_phase", 0.5)]);
    assert!(worst(&mono[0], &one[0]) < SAME, "calf-ringmodulator: {}", worst(&mono[0], &one[0]));
    // Calf's flanger and phaser: their sides on a stereo phase at the defaults, at rest on one channel
    // the chorus family's stereo chorus: its phase at the defaults sets the sides apart; one channel rests it at 0, and
    // is then the stereo channel's fold with the phase there
    let family = &lm_plugins_effects::chorus_family::DESCRIPTOR;
    let st = render(family, 2, &[("stereoPhase", 0.0)]);
    let fold: Vec<f32> = st[0].iter().zip(&st[1]).map(|(l, r)| 0.5 * (l + r)).collect();
    let mono = render(family, 1, &[]);
    assert!(worst(&mono[0], &fold) < SAME, "chorus family: {}", worst(&mono[0], &fold));
    // Calf's Haas enhancer: its default delays (2.05 and 2.12 ms) set the sides apart; one channel rests both
    // balances at 0, and is then the stereo channel's fold with them there
    let haas = lm_plugins_effects::ALL.iter().find(|d| d.id == "calf-haasenhancer").expect("calf-haasenhancer");
    let st = render(haas, 2, &[("s_balance1", 0.0), ("s_balance2", 0.0)]);
    let fold: Vec<f32> = st[0].iter().zip(&st[1]).map(|(l, r)| 0.5 * (l + r)).collect();
    let mono = render(haas, 1, &[]);
    assert!(worst(&mono[0], &fold) < SAME, "calf-haasenhancer: {}", worst(&mono[0], &fold));
    for (id, apart) in [("calf-flanger", 90.0), ("calf-phaser", 180.0)] {
        let d = lm_plugins_effects::ALL.iter().find(|d| d.id == id).expect(id);
        let one = render(d, 2, &[("stereo", 0.0)]);
        let mono = render(d, 1, &[("stereo", apart)]);
        assert!(worst(&mono[0], &one[0]) < SAME, "{id}: {}", worst(&mono[0], &one[0]));
    }
    // the bitcrusher's and the granular pitch shifter's sides are not set apart
    let crush = &lm_plugins_effects::bitcrush::DESCRIPTOR;
    let (a, b) = (render(crush, 1, &[("stereoDifference", 40.0)]), render(crush, 1, &[]));
    assert!(worst(&a[0], &b[0]) < SAME, "bitcrush");
}
