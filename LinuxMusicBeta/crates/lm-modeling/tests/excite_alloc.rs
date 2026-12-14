//! The exciters never allocate while playing (docs 2.8): trigger, release, control, force, retune, reset.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_modeling::excite::*;
use lm_modeling::resonate::{StringParams, Waveguide};
use lm_modeling::{ContinuousControl, Exciter, Feedback, Resonator, SampleRate, Stage};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn play<E: Exciter>(e: &mut E, w: &mut Waveguide, g: &E::Gesture) {
    assert_no_alloc(|| {
        e.trigger(g);
        e.control(&ContinuousControl { pressure: 0.5, timbre: 0.5, bend_semitones: 0.0 });
        let mut v = 0.0;
        for i in 0..4000 {
            let f = e.force(&Feedback { contact_velocity: v, ..Default::default() });
            v = w.tick(f).contact_velocity;
            if i == 2000 {
                e.release(0.4);
            }
        }
        e.reset();
    });
}

#[test]
fn exciters_do_not_allocate() {
    let rate = SampleRate::new(48_000.0);
    let mut w = Waveguide::new(&StringParams { pitch_hz: 220.0, ..StringParams::default() }, rate);
    let mut hammer = Hammer::new(&HammerParams::default(), rate);
    play(&mut hammer, &mut w, &HammerHit { velocity: 0.8 });
    let mut pluck = Pluck::new(&PluckParams::default(), rate);
    play(&mut pluck, &mut w, &PluckGesture { velocity: 0.7, position: 0.2, hz: 220.0 });
    let mut pick = Pick::new(&PickParams::default(), rate);
    play(&mut pick, &mut w, &PickHit { velocity: 0.7, angle: 0.3 });
    let mut slap = Slap::new(&SlapParams::for_string(1.5), rate);
    play(&mut slap, &mut w, &SlapHit { velocity: 0.9, pop: false });
    play(&mut slap, &mut w, &SlapHit { velocity: 0.9, pop: true });
    let mut bow = Bow::new(&BowParams::default(), rate);
    play(&mut bow, &mut w, &BowStroke { speed_mps: 0.3, force_n: 0.4 });
    let mut hybrid = Hybrid::<Pluck>::new(
        &HybridParams { main: PluckParams::default(), transient: TransientParams::default() },
        rate,
    );
    play(
        &mut hybrid,
        &mut w,
        &HybridGesture { main: PluckGesture { velocity: 0.7, position: 0.2, hz: 220.0 }, velocity: 0.7 },
    );
    assert_no_alloc(|| {
        hammer.retune(&HammerParams::mallet_rubber(), rate);
        slap.retune(&SlapParams::for_string(1.5), rate);
    });
}
