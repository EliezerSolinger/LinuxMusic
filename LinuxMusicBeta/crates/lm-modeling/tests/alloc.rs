//! The real-time rule: rendering, note events and retuning never allocate (docs 2.8, 4.18).

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_modeling::testing::{Hit, ImpulseParams, TestChain, params};
use lm_modeling::{ChainOps, ChainOut, ContinuousControl, SampleRate};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn render_and_events_do_not_allocate() {
    let rate = SampleRate::new(48_000.0);
    let mut chain = TestChain::new(&params(6, 0.1), rate);
    let mut pickup = vec![0.0f32; 1000];
    assert_no_alloc(|| {
        chain.note_on(2, 110.0, &Hit { velocity: 0.7 });
        chain.control(2, &ContinuousControl { pressure: 0.5, timbre: 0.5, bend_semitones: 0.0 });
        chain.set_pitch(2, 111.0);
        chain.damp(2, 0.2);
        chain.render(&mut ChainOut { pickup: &mut pickup, mics: &mut [] });
        chain.note_off(2, 0.5);
        let mut p = params(6, 0.1);
        p.exciter = ImpulseParams { scale: 0.5 };
        chain.retune(&p, rate);
        chain.render(&mut ChainOut { pickup: &mut pickup, mics: &mut [] });
        chain.reset();
    });
    assert!(pickup.iter().all(|v| v.is_finite()));
}
