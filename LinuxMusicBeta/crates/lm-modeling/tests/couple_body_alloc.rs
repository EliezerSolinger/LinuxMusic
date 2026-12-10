//! The coupling and body stages never allocate while rendering (docs 2.8).

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_modeling::body::{
    BodyMode, CommutedExciter, CommutedGesture, HybridBody, HybridParams, IrBody, IrParams, ModalBody, ModalBodyParams,
    Radiated, RadiatedParams,
};
use lm_modeling::couple::{BridgeParams, SleepParams, SympatheticBank};
use lm_modeling::resonate::{StringParams, Waveguide};
use lm_modeling::{Body, Exciter, Feedback, MAX_ZONES, SampleRate, Stage};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn coupling_and_bodies_do_not_allocate() {
    let rate = SampleRate::new(48_000.0);
    let ir: &'static [f32] =
        Box::leak((0..2000).map(|i| (i as f32 * 0.01).sin() * 0.01).collect::<Vec<_>>().into_boxed_slice());
    let modal =
        ModalBodyParams::<2>::from_modes([0.1, 0.0], &[BodyMode { freq_hz: 100.0, t60_s: 0.3, gain: [1.0, 0.5] }]);
    let mut m = ModalBody::<2>::new(&modal, rate);
    let mut ib = IrBody::<2>::new(&IrParams::new([ir, ir]), rate);
    let mut hy = HybridBody::<2>::new(&HybridParams { modal, tail: IrParams::new([ir, ir]) }, rate);
    let mut rad = Radiated::<ModalBody<2>>::new(&RadiatedParams::flat(modal), rate);
    let mut bank = SympatheticBank::<Waveguide>::new(
        3,
        &StringParams::default(),
        &BridgeParams::default(),
        &SleepParams::default(),
        rate,
    );
    let mut ce = CommutedExciter::from_table(vec![1.0; 100], 1.0);
    let x: Vec<f32> = (0..700).map(|i| ((i * 7) % 13) as f32 / 13.0).collect();
    let mut out = vec![[0.0f32; MAX_ZONES]; 700];
    assert_no_alloc(|| {
        m.process_block(&x, &mut out);
        ib.process_block(&x, &mut out);
        hy.process_block(&x, &mut out);
        rad.process_block(&x, &mut out);
        ce.trigger(&CommutedGesture { velocity: 0.8 });
        for i in 0..2000 {
            let f = ce.force(&Feedback::default());
            bank.tick(&[f, 0.0, 0.0]);
            if i == 500 {
                bank.damp(1, 0.5);
                bank.coupling_mut().set_weight(2, 0.5);
            }
        }
        m.retune(&modal, rate);
        ib.retune(&IrParams::new([ir, ir]), rate);
        m.reset();
        ib.reset();
        bank.reset();
    });
    assert!(out.iter().all(|o| o[0].is_finite()));
}
