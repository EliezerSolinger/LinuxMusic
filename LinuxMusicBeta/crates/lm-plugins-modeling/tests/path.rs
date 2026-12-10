//! The whole path, proved: a MIDI note through the router to the element, the chain and the output; MPE bend,
//! pressure and timbre reaching the element; keyswitch and CC changing the articulation; pedals on the dampers;
//! grouped mic outputs; allocation-free rendering (the trap is the test binary's allocator)

use lm_plugin::testing::{AllocDisabler, Bench, Timed, note_off, note_on};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_modeling::synth::ModelSynth;
use lm_plugins_modeling::testmodel::{MicsModel, SineModel};
use lm_plugins_modeling::{DESCRIPTOR, TestSynth, build_instrument};
use lm_render::{EventKind, Expression, NoteId, ProcessSpec};
use lm_state::Value;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOC: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
const SPEC: ProcessSpec = ProcessSpec { sample_rate: RATE, max_block: 1024 };

fn state(model: &str) -> Value {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    registry.complete("modeling-test", &Value::empty_object().with("model", Value::text(model))).expect("complete")
}

fn bench(model: &str) -> (Bench, usize) {
    let st = state(model);
    let ports = (DESCRIPTOR.ports)(&st);
    let channels = ports.outputs.iter().map(|p| p.channels as usize).sum();
    let i = build_instrument(&st, &SPEC).expect("build");
    (Bench::instrument(Box::new(i), SPEC, channels, 1), channels)
}

fn with_synth<R>(b: &mut Bench, f: impl FnOnce(&mut TestSynth) -> R) -> R {
    let i = b
        .processor_mut()
        .as_any_mut()
        .downcast_mut::<lm_plugin::element_instrument::ElementInstrument<TestSynth>>()
        .expect("the shell's processor");
    f(i.synth_mut())
}

fn midi(at: u64, b: [u8; 3]) -> Timed {
    Timed::new(at, EventKind::Midi { bytes: b })
}

fn expr(at: u64, id: u32, e: Expression, value: f32) -> Timed {
    Timed::new(at, EventKind::NoteExpression { note: NoteId(id), expression: e, value, ramp: 0 })
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

#[test]
fn a_note_goes_through_the_router_the_element_and_the_chain_to_both_channels() {
    let (mut b, channels) = bench("test-sine");
    assert_eq!(channels, 2);
    let out = b.render(4_800, 64, &[note_on(100, 1, 60, 1.0)], true);
    assert_eq!(peak(&out[0][..100]), 0.0, "silent before the note");
    assert!(peak(&out[0][100..400]) > 0.2, "the note sounds from its sample");
    assert_eq!(out[0], out[1], "the pickup signal feeds both channels of the main output");
    // the element is the key's: key 60 is element 24 and it holds the pitch of key 60
    with_synth(&mut b, |s| match s {
        TestSynth::Sine(m) => assert_eq!(m.notes().get(lm_modeling::NoteId(1)).unwrap().element, 60 - 36),
        _ => unreachable!(),
    });
    // a key outside the instrument's range sounds nothing
    let (mut b, _) = bench("test-sine");
    let out = b.render(2_400, 64, &[note_on(0, 1, 20, 1.0), note_on(0, 2, 100, 1.0)], true);
    assert_eq!(peak(&out[0]), 0.0);
}

#[test]
fn the_element_rings_at_the_pitch_of_the_key() {
    let (mut b, _) = bench("test-sine");
    let out = b.render(24_000, 256, &[note_on(0, 1, 69, 1.0)], true);
    // count rising zero crossings over 0.1 s .. 0.4 s: 440 Hz
    let x = &out[0][4_800..19_200];
    let rising = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    let hz = rising as f32 / (14_400.0 / RATE as f32);
    assert!((hz - 440.0).abs() < 3.0, "{hz}");
}

#[test]
fn mpe_bend_pressure_and_timbre_reach_the_element() {
    let (mut b, _) = bench("test-sine");
    let events = [
        note_on(0, 1, 69, 1.0),
        expr(100, 1, Expression::Pressure, 0.75),
        expr(100, 1, Expression::Timbre, 0.2),
        expr(200, 1, Expression::Tuning, 12.0),
    ];
    let out = b.render(24_000, 256, &events, true);
    with_synth(&mut b, |s| match s {
        TestSynth::Sine(m) => {
            let e = m.chain_mut().bank_mut().get_mut(69 - 36).unwrap();
            let c = e.exciter.last_control;
            assert_eq!((c.pressure, c.timbre, c.bend_semitones), (0.75, 0.2, 12.0));
            let s = m.notes().get(lm_modeling::NoteId(1)).unwrap();
            assert!((s.hz() - 880.0).abs() < 0.01, "{}", s.hz());
        }
        _ => unreachable!(),
    });
    // and the pitch followed: an octave up from the bend on
    let x = &out[0][9_600..19_200];
    let rising = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    let hz = rising as f32 / (9_600.0 / RATE as f32);
    assert!((hz - 880.0).abs() < 6.0, "{hz}");
}

#[test]
fn a_plain_channel_pitch_bend_moves_a_model_that_bends() {
    let (mut b, _) = bench("test-sine");
    b.render(512, 64, &[note_on(0, 1, 69, 1.0), midi(100, [0xE0, 0x7F, 0x7F])], true);
    with_synth(&mut b, |s| match s {
        TestSynth::Sine(m) => {
            let hz = m.chain_mut().bank_mut().get_mut(69 - 36).unwrap().resonator.hz();
            assert!((hz - 440.0 * 2f32.powf(2.0 * 8191.0 / 8192.0 / 12.0)).abs() < 0.5, "{hz}");
        }
        _ => unreachable!(),
    });
}

#[test]
fn keyswitch_and_the_cc_lane_change_the_articulation() {
    let level = |events: &[Timed]| {
        let (mut b, _) = bench("test-sine");
        let out = b.render(4_800, 64, events, true);
        peak(&out[0][1_000..3_000])
    };
    // keyswitch base 24: offset 1 is slap (0.5), offset 2 muted (0.25); the keyswitch itself makes no sound
    let plain = level(&[note_on(1_000, 2, 60, 1.0)]);
    let slap = level(&[note_on(0, 1, 25, 1.0), note_off(10, 1, 25), note_on(1_000, 2, 60, 1.0)]);
    let muted = level(&[note_on(0, 1, 26, 1.0), note_off(10, 1, 26), note_on(1_000, 2, 60, 1.0)]);
    assert!((slap / plain - 0.5).abs() < 0.02, "{slap} {plain}");
    assert!((muted / plain - 0.25).abs() < 0.02, "{muted} {plain}");
    let ks_only = {
        let (mut b, _) = bench("test-sine");
        peak(&b.render(2_000, 64, &[note_on(0, 1, 25, 1.0)], true)[0])
    };
    assert_eq!(ks_only, 0.0, "a keyswitch is not played");
    // CC32 (the lane): 100 is muted, 60 is slap, 0 fingerstyle
    let cc = |v: u8| level(&[midi(0, [0xB0, 32, v]), note_on(1_000, 2, 60, 1.0)]);
    assert!((cc(60) / plain - 0.5).abs() < 0.02);
    assert!((cc(100) / plain - 0.25).abs() < 0.02);
    assert!((cc(0) / plain - 1.0).abs() < 0.02);
    // the base and the lane are fields: another base moves the keyswitches
    let st = state("test-sine").with("keyswitchBase", Value::int(30)).with("articulationCc", Value::int(20));
    let mut b = Bench::instrument(Box::new(build_instrument(&st, &SPEC).unwrap()), SPEC, 2, 1);
    let out = b.render(4_800, 64, &[note_on(0, 1, 31, 1.0), note_on(1_000, 2, 60, 1.0)], true);
    assert!((peak(&out[0][1_000..3_000]) / plain - 0.5).abs() < 0.02, "slap through the moved base");
}

#[test]
fn pedals_hold_the_dampers_up_and_follow_the_half_pedal() {
    let damped = |events: &[Timed], key: u8, upto: usize| {
        let (mut b, _) = bench("test-mics");
        b.render(upto, 64, events, true);
        with_synth(&mut b, |s| match s {
            TestSynth::Mics(m) => m.chain_mut().bank_mut().get_mut(usize::from(key - 36)).unwrap().resonator.damped,
            _ => unreachable!(),
        })
    };
    // no pedal: the note-off damps fully
    assert_eq!(damped(&[note_on(0, 1, 60, 1.0), note_off(500, 1, 60)], 60, 1_000), 1.0);
    // sustain down before the note-off: the damper stays up; then the pedal comes up: damped
    let held = [midi(0, [0xB0, 64, 127]), note_on(100, 1, 60, 1.0), note_off(500, 1, 60)];
    assert_eq!(damped(&held, 60, 1_000), 0.0);
    let mut released = held.to_vec();
    released.push(midi(2_000, [0xB0, 64, 0]));
    assert_eq!(damped(&released, 60, 3_000), 1.0);
    // a half pedal in between, continuous
    let mut half = held.to_vec();
    half.push(midi(2_000, [0xB0, 64, 64]));
    let d = damped(&half, 60, 3_000);
    assert!((d - (1.0 - 64.0 / 127.0)).abs() < 1e-5, "{d}");
}

#[test]
fn grouped_mic_outputs_arrive_on_their_own_channels() {
    let st = state("test-mics");
    let ports = (DESCRIPTOR.ports)(&st);
    assert_eq!(ports.outputs.len(), 2);
    assert_eq!((&*ports.outputs[0].key, ports.outputs[0].group.as_deref()), ("test-close", Some("Test")));
    assert_eq!((&*ports.outputs[1].key, ports.outputs[1].group.as_deref()), ("test-room", Some("Test")));
    let (mut b, channels) = bench("test-mics");
    assert_eq!(channels, 4);
    let out = b.render(256, 64, &[note_on(0, 1, 60, 1.0)], true);
    // the impulse of the pass-through element: mic k hears (k + 1) / 4 of it, channels in port order
    let x = out.iter().map(|c| c[0]).collect::<Vec<_>>();
    assert!((x[0] - 0.075).abs() < 1e-6 && (x[3] - 0.3).abs() < 1e-6, "{x:?}");
    assert!((x[1] / x[0] - 2.0).abs() < 1e-5 && (x[2] / x[0] - 3.0).abs() < 1e-5);
    // the single-output model has no group
    let sine = (DESCRIPTOR.ports)(&state("test-sine"));
    assert_eq!((&*sine.outputs[0].key, sine.outputs[0].group.as_deref()), ("main", None));
}

#[test]
fn a_new_note_on_a_sounding_element_cuts_the_old_one() {
    let (mut b, _) = bench("test-sine");
    b.render(2_000, 64, &[note_on(0, 1, 60, 1.0), note_on(1_000, 2, 60, 1.0)], true);
    with_synth(&mut b, |s| match s {
        TestSynth::Sine(m) => {
            assert_eq!(m.notes().len(), 1);
            assert!(m.notes().get(lm_modeling::NoteId(2)).is_some() && m.notes().get(lm_modeling::NoteId(1)).is_none());
        }
        _ => unreachable!(),
    });
}

#[test]
fn changing_the_model_is_not_adopted_but_the_same_model_is() {
    let (mut b, _) = bench("test-sine");
    b.render(2_000, 64, &[note_on(0, 1, 60, 1.0)], true);
    let same = build_instrument(&state("test-sine").with("keyswitchBase", Value::int(30)), &SPEC).unwrap();
    let (adopted, _) = b.replace(Box::new(same), true);
    assert_eq!(adopted, lm_render::Adopted::Yes);
    assert!(peak(&b.render(500, 64, &[], true)[0]) > 0.0, "the element went on ringing in the new instrument");
    let other = build_instrument(&state("test-mics"), &SPEC).unwrap();
    let (adopted, _) = b.replace(Box::new(other), true);
    assert_eq!(adopted, lm_render::Adopted::No);
}

#[test]
fn rendering_a_busy_stream_does_not_allocate_and_stays_finite() {
    // (`render(.., true)` runs every block under the allocation trap, and this binary's allocator aborts on an allocation)
    for model in ["test-sine", "test-mics"] {
        let (mut b, _) = bench(model);
        let mut events = Vec::new();
        for i in 0..60u32 {
            let at = u64::from(i) * 97;
            events.push(note_on(at, i + 1, 36 + (i % 61) as u8, 0.9));
            events.push(expr(at + 5, i + 1, Expression::Tuning, (i % 5) as f32 - 2.0));
            events.push(expr(at + 5, i + 1, Expression::Pressure, 0.5));
            events.push(note_off(at + 4_000, i + 1, 36 + (i % 61) as u8));
        }
        events.push(midi(500, [0xB0, 64, 127]));
        events.push(midi(3_000, [0xB0, 32, 100]));
        events.push(midi(7_000, [0xB0, 64, 0]));
        events.push(Timed::new(8_000, EventKind::AllNotesRelease));
        let out = b.render(24_000, 128, &events, true);
        assert!(out.iter().flatten().all(|v| v.is_finite()), "{model}");
    }
}

#[test]
fn the_instrument_is_built_from_the_registry_like_any_plugin() {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    let st = state("test-sine");
    let r = lm_plugin::ResourceView::new();
    let cx = BuildContext { spec: SPEC, resources: &r, channels: 0, offline: false };
    registry.build("modeling-test", &st, &cx).expect("build");
    let _ = (ModelSynth::<SineModel>::new, ModelSynth::<MicsModel>::new);
}
