//! The instrument functions' behaviour, with a probe synth whose output is its pitch (a constant: `freq / 10000` on
//! both sides), so that the sum heard tells which keys sound

use lm_base::Result;
use lm_render::{EventKind, NoteId, ProcessSpec, Processor, Rng};
use lm_state::{NodeSchema, Value};

use super::*;
use crate::descriptor::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use crate::registry::Registry;
use crate::testing::{Bench, Timed, note_off, note_on};
use crate::{Port, Ports};

#[derive(Clone, Debug)]
struct Probe;

impl Synth for Probe {
    type Voice = ();
    const PARAMS: usize = 0;
    fn voice(&self) {}
    fn set_param(&mut self, _: usize, _: f32) {}
    fn start(&self, _: &mut (), _: &NoteStart, _: &mut Rng) {}
    fn render(&self, _: &mut (), freq: f32, left: &mut [f32], right: &mut [f32]) {
        left.fill(freq / 10_000.0);
        right.fill(freq / 10_000.0);
    }
}

fn schemas() -> Vec<NodeSchema> {
    vec![add_instrument_functions(NodeSchema::new("plugin:probe", 1))]
}

fn ports(_: &Value) -> Ports {
    Ports { outputs: vec![Port::new("main", 2)], sidechains: Vec::new() }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let params = schemas().remove(0).params;
    Ok(Box::new(Instrument::new(Probe, &s, &params, &cx.spec, cx.resources, 16)?))
}

static PROBE: Descriptor = Descriptor {
    id: "probe",
    name: "plugin.probe.name",
    kind: PluginKind::Instrument,
    schemas,
    ports,
    velocity: Velocity::Level,
    display: None,
    build,
    tests: TestHints::new(),
};

const RATE: u32 = 48_000;

/// A bench for the defaults with these parameters and fields changed
fn bench(params: &[(&str, f64)], fields: &[(&str, &str)]) -> Bench {
    bench_at(RATE, params, fields)
}

/// The same at a sample rate
fn bench_at(rate: u32, params: &[(&str, f64)], fields: &[(&str, &str)]) -> Bench {
    let registry = Registry::new(&[&PROBE]).expect("registry");
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).expect("real"));
    }
    let mut state = Value::empty_object().with("params", p);
    for (k, v) in fields {
        state = state.with(k, Value::text(*v));
    }
    let spec = ProcessSpec { sample_rate: rate, max_block: 1024 };
    let resources = ResourceView::new();
    let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
    Bench::instrument(registry.build("probe", &state, &cx).expect("build"), spec, 2, 1)
}

fn hz(key: f64) -> f32 {
    (440.0 * libm::exp2((key - 69.0) / 12.0)) as f32 / 10_000.0
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0e-5 * b.abs().max(1.0)
}

fn left(events: &[Timed], frames: usize, b: &mut Bench) -> Vec<f32> {
    b.render(frames, 256, events, true).swap_remove(0)
}

#[test]
fn a_note_sounds_its_key_after_the_fade_in() {
    let mut b = bench(&[], &[]);
    let x = left(&[note_on(0, 1, 69, 1.0)], 1000, &mut b);
    assert!(x[0] == 0.0 && x[10] < hz(69.0), "fades in");
    assert!(close(x[500], hz(69.0)), "{} {}", x[500], hz(69.0));
    let mut b = bench(&[("pitch", 50.0)], &[]);
    let x = left(&[note_on(0, 1, 69, 0.5)], 1000, &mut b);
    assert!(close(x[500], 0.5 * hz(69.5)), "pitch in cents and velocity as level");
}

#[test]
fn mono_plays_the_last_key_held_and_goes_back() {
    let mut b = bench(&[], &[("voiceMode", "mono")]);
    let ev = [note_on(0, 1, 60, 1.0), note_on(2000, 2, 67, 1.0), note_off(4000, 2, 67), note_off(6000, 1, 60)];
    let x = left(&ev, 8000, &mut b);
    assert!(close(x[1500], hz(60.0)));
    assert!(close(x[3500], hz(67.0)), "only the last key sounds");
    assert!(close(x[5500], hz(60.0)), "back to the key still held");
    assert!(x[7900].abs() < 1.0e-6, "all released");
}

#[test]
fn legato_glides_the_same_voice() {
    let glide = 100.0;
    let mut b = bench(&[("glide", glide)], &[("voiceMode", "legato")]);
    let ev = [note_on(0, 1, 60, 1.0), note_on(2000, 2, 72, 1.0)];
    let x = left(&ev, 2000 + 4800 + 1000, &mut b);
    let half = x[2000 + 2400];
    assert!(half > hz(61.0) && half < hz(71.0), "half way through the glide: {half}");
    assert!(close(x[2000 + 4800 + 500], hz(72.0)), "arrived");
    // The voice did not start again: no fade-in at the new key
    assert!(x[2001] > 0.9 * hz(60.0));
}

#[test]
fn the_sustain_pedal_holds_released_notes() {
    let mut b = bench(&[], &[]);
    let ev = [
        Timed::new(0, EventKind::Midi { bytes: [0xB0, 64, 127] }),
        note_on(10, 1, 69, 1.0),
        note_off(1000, 1, 69),
        Timed::new(3000, EventKind::Midi { bytes: [0xB0, 64, 0] }),
    ];
    let x = left(&ev, 4000, &mut b);
    assert!(close(x[2500], hz(69.0)), "held by the pedal");
    assert!(x[3500].abs() < 1.0e-6, "released with the pedal");
}

#[test]
fn pitch_bend_follows_the_range() {
    let mut b = bench(&[("bendRange", 12.0)], &[]);
    let ev = [note_on(0, 1, 57, 1.0), Timed::new(1000, EventKind::Midi { bytes: [0xE0, 0x00, 0x60] })];
    let x = left(&ev, 2000, &mut b);
    // 0x60 << 7 = 12288: half way up, six semitones
    assert!(close(x[1500], hz(63.0)), "{} {}", x[1500], hz(63.0));
}

#[test]
fn notes_of_no_length_and_all_release() {
    let mut b = bench(&[], &[]);
    let ev = [
        note_on(100, 1, 60, 1.0),
        note_off(100, 1, 60),
        note_on(200, 2, 62, 1.0),
        note_on(201, 3, 64, 1.0),
        Timed::new(3000, EventKind::AllNotesRelease),
    ];
    let x = left(&ev, 4000, &mut b);
    assert!(close(x[1000], hz(62.0) + hz(64.0)), "the note of no length is gone");
    assert!(x[3900].abs() < 1.0e-6);
    let _ = NoteId(0);
}

// ---- the generated suite on the probe, and the registry ----

#[test]
fn the_probe_passes_the_generated_suite() {
    let d = &PROBE;
    crate::testing::defaults_round_trip(d);
    crate::testing::random_states_round_trip(d);
    crate::testing::no_hidden_state(d);
    crate::testing::adopt_while_playing(d);
    crate::testing::param_sweep(d);
    crate::testing::every_choice(d);
    crate::testing::short_notes(d);
    crate::testing::block_sizes(d);
    crate::testing::velocity(d);
    crate::testing::ports_follow_the_state(d);
}

fn panics(_: &Value, _: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    panic!("a build that panics")
}

static PANICS: Descriptor =
    Descriptor { id: "panics", build: panics, schemas: || vec![NodeSchema::new("plugin:panics", 1)], ..PROBE };

#[test]
fn the_registry() {
    let registry = Registry::new(&[&PROBE, &PANICS]).expect("registry");
    assert!(Registry::new(&[&PROBE, &PROBE]).is_err(), "an id twice");
    assert_eq!(registry.param_index("probe", "pitch"), Some(0));
    assert_eq!(registry.param_index("probe", "glide"), Some(p::GLIDE as u32));
    assert_eq!(registry.param_index("probe", "nothing"), None);
    let ports = registry.ports_fn();
    assert_eq!(ports("probe", &Value::empty_object()).map(|p| p.outputs.len()), Some(1));
    assert!(ports("nobody", &Value::empty_object()).is_none());
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let resources = ResourceView::new();
    let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
    let bad = Value::empty_object().with("voiceMode", Value::text("no-such-mode"));
    assert!(registry.build("probe", &bad, &cx).is_err(), "an invalid state is refused");
    let e = registry.build("panics", &Value::empty_object(), &cx).err().map(|e| e.key());
    assert_eq!(e, Some("plugin.build.panicked"));
    let project = registry.project_schemas().expect("project schemas");
    assert!(project.find("plugin:probe").is_some() && project.find("project").is_some());
}

fn expression(at: u64, note: u32, expression: lm_render::Expression, value: f32, ramp: u32) -> Timed {
    Timed::new(at, EventKind::NoteExpression { note: NoteId(note), expression, value, ramp })
}

fn both(events: &[Timed], frames: usize, b: &mut Bench) -> (Vec<f32>, Vec<f32>) {
    let mut out = b.render(frames, 256, events, true);
    let right = out.swap_remove(1);
    (out.swap_remove(0), right)
}

#[test]
fn a_tuning_expression_moves_its_note_and_ramps() {
    use lm_render::Expression::Tuning;
    let mut b = bench(&[], &[]);
    let ev = [note_on(0, 1, 60, 1.0), note_on(0, 2, 72, 1.0), expression(1000, 1, Tuning, 2.0, 0)];
    let x = left(&ev, 2000, &mut b);
    assert!(close(x[900], hz(60.0) + hz(72.0)));
    assert!(close(x[1500], hz(62.0) + hz(72.0)), "the note named moves, the other stays");
    // A ramp of 3200 frames: half way at 1600 (by piece: the value at the piece's start)
    let mut b = bench(&[], &[]);
    let ev = [note_on(0, 1, 69, 1.0), expression(1024, 1, Tuning, 12.0, 3200)];
    let x = left(&ev, 6000, &mut b);
    assert!(close(x[1024 + 1600], hz(75.0)), "{} {}", x[1024 + 1600], hz(75.0));
    assert!(close(x[5000], hz(81.0)), "arrived");
}

#[test]
fn a_pan_expression_is_a_balance_after_the_velocity() {
    use lm_render::Expression::Pan;
    let mut b = bench(&[], &[]);
    let ev = [note_on(0, 1, 69, 0.5), expression(1024, 1, Pan, 0.5, 0), expression(2048, 1, Pan, -1.0, 0)];
    let (l, r) = both(&ev, 3000, &mut b);
    let full = 0.5 * hz(69.0);
    assert!(close(l[900], full) && close(r[900], full));
    assert!(close(l[1500], 0.5 * full) && close(r[1500], full), "right: the left at 1 - p");
    assert!(close(l[2500], full) && r[2500].abs() < 1.0e-7, "hard left: the right silent");
    // A ramp moves sample by sample: never a step
    let mut b = bench(&[], &[]);
    let ev = [note_on(0, 1, 69, 1.0), expression(1024, 1, Pan, 1.0, 1000)];
    let (l, _) = both(&ev, 3000, &mut b);
    let steps = (1025..2024).map(|i| (l[i] - l[i - 1]).abs()).fold(0.0f32, f32::max);
    assert!(steps < 2.0 * hz(69.0) / 1000.0, "the largest step {steps}");
    assert!(close(l[1524], 0.5 * hz(69.0)) && l[2500].abs() < 1.0e-7);
}

#[test]
fn expressions_do_not_depend_on_the_block_size() {
    use lm_render::Expression::{Pan, Tuning};
    let ev = [note_on(0, 1, 60, 1.0), expression(333, 1, Pan, 0.7, 777), expression(1111, 1, Tuning, -3.5, 1234)];
    let a = bench(&[], &[]).render(4096, 32, &ev, true);
    let b = bench(&[], &[]).render(4096, 1024, &ev, true);
    assert_eq!(a, b);
}

/// A synth whose voice ends by itself after 100 frames
#[derive(Clone, Debug)]
struct Short;

impl Synth for Short {
    type Voice = u32;
    const PARAMS: usize = 0;
    fn voice(&self) -> u32 {
        0
    }
    fn set_param(&mut self, _: usize, _: f32) {}
    fn start(&self, v: &mut u32, _: &NoteStart, _: &mut Rng) {
        *v = 0;
    }
    fn render(&self, v: &mut u32, _: f32, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = if *v < 100 { 0.5 } else { 0.0 };
            *l = x;
            *r = x;
            *v += 1;
        }
    }
    fn finished(&self, v: &u32) -> bool {
        *v >= 100
    }
}

#[test]
fn a_voice_the_synth_ends_is_freed_without_a_note_off() {
    let registry = Registry::new(&[&PROBE]).expect("registry");
    let complete = registry.complete("probe", &Value::empty_object()).expect("complete");
    let params = schemas().remove(0).params;
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let inst = Instrument::new(Short, &StateView::new(&complete), &params, &spec, &ResourceView::new(), 4).expect("ok");
    let mut b = Bench::instrument(Box::new(inst), spec, 2, 1);
    let x = b.render(256, 256, &[note_on(0, 1, 60, 1.0)], true).swap_remove(0);
    assert!(x[50] > 0.0 && x[200] == 0.0);
    let inst = b.processor_mut().as_any_mut().downcast_mut::<Instrument<Short>>().expect("instrument");
    assert_eq!(inst.active_voices(), 0, "its only voice ended at 100 frames although the note is held");
}

#[test]
fn version_two_drops_the_chords_and_the_arpeggio() {
    let real = |v: f64| Value::real(v).expect("finite");
    let old = Value::empty_object()
        .with("chord", Value::text("major"))
        .with("arpMode", Value::text("sync"))
        .with("voiceMode", Value::text("mono"))
        .with(
            lm_state::PARAMS_KEY,
            Value::empty_object().with("chordOn", real(1.0)).with("arpTime", real(100.0)).with("glide", real(30.0)),
        );
    let new = super::drop_chords_and_arpeggio(old).expect("upgrade");
    assert!(new.get("chord").is_none() && new.get("arpMode").is_none());
    assert_eq!(new.get("voiceMode").and_then(Value::as_text), Some("mono"), "mono stays");
    let params = new.get(lm_state::PARAMS_KEY).expect("params");
    assert!(params.get("chordOn").is_none() && params.get("arpTime").is_none());
    assert_eq!(params.get("glide").and_then(Value::as_real), Some(30.0), "glide stays");
    // The schema declares the step: version 2, opening from 1
    let schema = schemas().remove(0);
    assert_eq!((schema.version, schema.oldest_version()), (2, 1));
}

/// The probe again, but a synth with envelopes of its own (`OWN_ENVELOPES`)
#[derive(Clone, Debug)]
struct OwnProbe;

impl Synth for OwnProbe {
    type Voice = ();
    const PARAMS: usize = 0;
    const OWN_ENVELOPES: bool = true;
    fn voice(&self) {}
    fn set_param(&mut self, _: usize, _: f32) {}
    fn start(&self, _: &mut (), _: &NoteStart, _: &mut Rng) {}
    fn render(&self, _: &mut (), _: f32, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.5);
        right.fill(0.5);
    }
}

/// The note's first channel for `frames` frames, from a probe with these parameters
fn shaped<S: Synth>(synth: S, params: &[(&str, f64)], frames: usize) -> Vec<f32> {
    let registry = Registry::new(&[&PROBE]).expect("registry");
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).expect("real"));
    }
    let complete = registry.complete("probe", &Value::empty_object().with("params", p)).expect("complete");
    let specs = schemas().remove(0).params;
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let inst = Instrument::new(synth, &StateView::new(&complete), &specs, &spec, &ResourceView::new(), 4).expect("ok");
    let mut b = Bench::instrument(Box::new(inst), spec, 2, 1);
    b.render(frames, 256, &[note_on(0, 1, 60, 1.0)], true).swap_remove(0)
}

/// A volume envelope that falls to nothing in a few milliseconds
const FALLING: [(&str, f64); 4] = [("volAmount", 1.0), ("volHold", 0.0), ("volDecay", 0.02), ("volSustain", 0.0)];

#[test]
fn the_envelope_shapes_the_voice_of_a_synth_without_envelopes() {
    let plain = shaped(Probe, &[], 4800);
    let falling = shaped(Probe, &FALLING, 4800);
    assert!(plain[4000] > 0.01, "sustains: {}", plain[4000]);
    assert!(falling[4000].abs() < 1.0e-3, "the envelope took it to nothing: {}", falling[4000]);
}

#[test]
fn a_synth_with_envelopes_of_its_own_is_not_shaped_unless_the_project_set_it() {
    // the shaping at its defaults is not run: the same sound as a synth without it
    let own = shaped(OwnProbe, &[], 4800);
    assert!(own[4000] > 0.2, "no envelope of the shaping on it: {}", own[4000]);
    // a project that set it keeps its sound (the migration): the envelope still applies
    let kept = shaped(OwnProbe, &FALLING, 4800);
    assert!(kept[4000].abs() < 1.0e-3, "kept from the imported project: {}", kept[4000]);
    let filtered = shaped(OwnProbe, &[("filterOn", 1.0), ("cutoff", 100.0)], 4800);
    assert!(filtered[100] < own[100], "the filter in use is kept too");
}

// ---- a parameter turned during a note glides ----

fn pitch_turn(block: usize, at: u64) -> Vec<f32> {
    let mut b = bench(&[], &[]);
    let ev = [note_on(0, 1, 69, 1.0), Timed::new(at, EventKind::Param { index: p::PITCH as u32, value: 100.0 })];
    b.render(3000, block, &ev, true).swap_remove(0)
}

#[test]
fn a_continuous_parameter_glides_to_its_new_value_in_twenty_milliseconds() {
    // (the probe plays its frequency as a level: a semitone up, 0 to 100 cents, would be a step of 0.0026 at once)
    let x = pitch_turn(256, 1000);
    assert!(close(x[999], hz(69.0)), "before the turn");
    let worst = x[990..2500].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 0.0003, "no step: {worst}");
    assert!(x[1000..1900].windows(2).all(|w| w[1] >= w[0]), "it rises all the way");
    // 20 ms = 960 frames, from the first 16-frame boundary after the event
    assert!(x[1500] > hz(69.0) && x[1500] < hz(70.0), "under way");
    assert!(close(x[2200], hz(70.0)), "arrived: {} {}", x[2200], hz(70.0));
}

#[test]
fn the_glide_is_the_same_for_any_block_size() {
    let reference = pitch_turn(32, 1001);
    for block in [64, 256, 1024] {
        assert_eq!(reference, pitch_turn(block, 1001), "blocks of {block}");
    }
}

#[test]
fn a_parameter_set_before_any_audio_applies_at_once() {
    let mut b = bench(&[], &[]);
    let ev = [Timed::new(0, EventKind::Param { index: p::PITCH as u32, value: 100.0 }), note_on(0, 1, 69, 1.0)];
    let x = left(&ev, 1000, &mut b);
    assert!(close(x[500], hz(70.0)), "{}", x[500]);
}

// ---- per-sample constants and a pitch that moves sample by sample ----

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

#[test]
fn the_stealing_level_decays_with_the_same_half_life_at_every_rate() {
    for rate in RATES {
        let d = level_decay(rate as f32);
        let half_ms = -std::f64::consts::LN_2 / f64::from(d).ln() / f64::from(rate) * 1000.0;
        assert!((half_ms - f64::from(LEVEL_HALF_LIFE_MS)).abs() < 2.0e-3, "{rate}: {half_ms} ms");
    }
    // (at 44.1 kHz it is the 0.98 per sample the level was first tuned to)
    assert!((level_decay(44_100.0) - 0.98).abs() < 0.001, "{}", level_decay(44_100.0));
}

/// The probe's level (its frequency) while a legato glide of `glide` ms goes from key 60 to 72, from the glide's start
fn glide_run(rate: u32, glide: f64, block: usize) -> Vec<f32> {
    let mut b = bench_at(rate, &[("glide", glide)], &[("voiceMode", "legato")]);
    let start = (rate / 10) as u64;
    let frames = (rate as usize) / 10 + (glide * f64::from(rate) / 1000.0) as usize + rate as usize / 20;
    let ev = [note_on(0, 1, 60, 1.0), note_on(start, 2, 72, 1.0)];
    b.render(frames, block, &ev, true).swap_remove(0).split_off(start as usize)
}

#[test]
fn a_pitch_glide_moves_every_sample_and_the_same_in_time_at_every_rate() {
    let glide = 100.0;
    let mut at_half = Vec::new();
    for rate in RATES {
        let x = glide_run(rate, glide, 256);
        let n = (glide * f64::from(rate) / 1000.0) as usize;
        let (lo, hi) = (hz(60.0), hz(72.0));
        // strictly rising across the whole glide (a staircase would repeat values), with no step larger than the
        // curve's own steepest slope (the end of an exponential in the key, 2 ln 2 times the mean for an octave)
        let mean = (hi - lo) / n as f32;
        for i in 1..n - 1 {
            let d = x[i] - x[i - 1];
            assert!(d > 0.0, "{rate}: sample {i} did not rise ({d})");
            assert!(d < 1.45 * mean, "{rate}: sample {i} stepped {d}, the mean is {mean}");
        }
        assert!(close(x[n + rate as usize / 100], hi), "{rate}: arrived");
        at_half.push(x[n / 2]);
    }
    for v in &at_half {
        assert!((v - at_half[0]).abs() < 1.0e-3 * at_half[0], "half way through the glide: {at_half:?}");
    }
}

#[test]
fn a_tuning_ramp_moves_every_sample_at_every_rate() {
    use lm_render::Expression::Tuning;
    for rate in RATES {
        let ramp = rate / 5;
        let mut b = bench_at(rate, &[], &[]);
        let ev = [note_on(0, 1, 60, 1.0), expression(2000, 1, Tuning, 12.0, ramp)];
        let x = b.render(2000 + ramp as usize + 500, 256, &ev, true).swap_remove(0);
        for i in 2002..2000 + ramp as usize - 1 {
            assert!(x[i] > x[i - 1], "{rate}: sample {i} did not rise");
        }
    }
}

#[test]
fn the_pitch_glide_and_the_tuning_ramp_are_bit_identical_for_any_block_cut() {
    use lm_render::Expression::Tuning;
    let ev = [
        note_on(0, 1, 60, 1.0),
        note_on(1500, 2, 72, 1.0),
        expression(777, 1, Tuning, 3.0, 2345),
        expression(3001, 1, Tuning, -2.0, 1111),
    ];
    for rate in [44_100, 192_000] {
        let render = |block: usize| {
            let mut b = bench_at(rate, &[("glide", 80.0)], &[("voiceMode", "legato")]);
            b.render(9000, block, &ev, true)
        };
        let reference = render(32);
        for block in [64, 100, 256, 441, 1024] {
            assert_eq!(reference, render(block), "{rate} Hz, blocks of {block}");
        }
    }
}

#[test]
fn the_pitch_knob_glides_every_sample_in_twenty_milliseconds_at_every_rate_for_any_block_cut() {
    let turn = |rate: u32, block: usize| {
        let mut b = bench_at(rate, &[("bendRange", 2.0)], &[]);
        let at = u64::from(rate) / 20 + 7;
        let ev = [note_on(0, 1, 69, 1.0), Timed::new(at, EventKind::Param { index: p::PITCH as u32, value: 100.0 })];
        (at as usize, b.render(rate as usize / 5, block, &ev, true).swap_remove(0))
    };
    for rate in RATES {
        let (at, x) = turn(rate, 256);
        let n = (f64::from(rate) * 0.02).round() as usize;
        for i in at + 1..at + n - 1 {
            assert!(x[i] > x[i - 1], "{rate}: sample {i} did not rise");
        }
        assert!(close(x[at + n + 10], hz(70.0)), "{rate}: arrived");
        // half way after 10 ms, whatever the rate
        let half = x[at + n / 2];
        assert!(half > hz(69.45) && half < hz(69.55), "{rate}: {half}");
        for block in [32, 64, 100, 441, 1024] {
            assert_eq!(x, turn(rate, block).1, "{rate} Hz, blocks of {block}");
        }
    }
}
