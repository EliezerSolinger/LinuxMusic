//! The resonator-to-pickup interface (docs/pickup-simulation.md 6.1): taps at several positions, both polarisations,
//! the bridge force. Each pickup reads what it needs and nothing else.

use lm_modeling::chain::test_stages::{RecordParams, RecordPickup, TapResonator};
use lm_modeling::components::STRAT_SINGLE;
use lm_modeling::pickup::adapter::coil_electrical;
use lm_modeling::pickup::presets::{single_coil, strat_params};
use lm_modeling::Resolve;
use lm_modeling::pickup::{
    CoilBank, MAX_COILS, MAX_STRINGS, MagneticCoil, MagneticParams, PiezoEq, PiezoMount, PiezoParams, PiezoPickup,
};
use lm_modeling::stage::{NoParams, SumParams};
use lm_modeling::testing::{Hit, ImpulseExciter, ImpulseParams};
use lm_modeling::{
    Chain, ChainOps, ChainOut, ChainParams, NoAcoustic, NoBody, Pickup, PickupInput, SampleRate, Stage, SumCoupling,
};

type TapChain = Chain<ImpulseExciter, TapResonator, SumCoupling, NoBody, RecordPickup, NoAcoustic>;

const TAPS: [f32; 3] = [0.1, 0.3, 0.5];

fn tap_chain(n: usize) -> TapChain {
    TapChain::new(
        &ChainParams {
            elements: n,
            exciter: ImpulseParams { scale: 1.0 },
            resonator: NoParams,
            coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
            body: NoParams,
            pickup: RecordParams { taps: TAPS },
            acoustic: NoParams,
        },
        SampleRate::new(48_000.0),
    )
}

#[test]
fn every_element_hands_each_tap_both_polarisations_and_the_bridge_force_to_the_pickup() {
    let mut c = tap_chain(2);
    c.note_on(1, 110.0, &Hit { velocity: 0.5 });
    let mut pk = [0.0f32; 1];
    c.render(&mut ChainOut { pickup: &mut pk, mics: &mut [] });
    let rec = c.pickup().last.clone();
    assert_eq!(rec.len(), 2);
    let m = rec[1];
    assert_eq!(m.element, 1);
    assert_eq!(m.tap_count, 3, "the pickup's three positions reached the resonator");
    assert_eq!(&m.taps[..3], &[0.5, 1.0, 1.5], "vertical displacement at each tap");
    assert_eq!(&m.taps_h[..3], &[-0.25, -0.5, -0.75], "horizontal displacement at each tap");
    assert_eq!(m.motion_h, -0.25, "the first tap's horizontal motion, kept for old readers");
    assert_eq!(m.bridge_force, 0.5);
    let silent = rec[0];
    assert_eq!(silent.tap_count, 3);
    assert!(silent.taps.iter().chain(&silent.taps_h).all(|v| *v == 0.0));
    assert_eq!(silent.bridge_force, 0.0);
}

fn piezo_params() -> PiezoParams {
    let mut weights = [0.0f32; MAX_STRINGS];
    weights[0] = 1.0;
    weights[1] = 0.5;
    PiezoParams {
        n_strings: 2,
        weights,
        sens_v_per_n: 1.0,
        c_p_f: 1.0e-9,
        mount: [PiezoMount { hz: 1000.0, q: 1.0, gain_db: 0.0 }; 2],
        preamp_in_ohm: 1.0e6,
        c_load_f: 0.0,
        eq: PiezoEq::FLAT,
    }
}

#[test]
fn the_piezo_reads_the_bridge_force_and_nothing_else() {
    let rate = SampleRate::new(48_000.0);
    let mut a = PiezoPickup::new(&piezo_params(), rate);
    let mut b = PiezoPickup::new(&piezo_params(), rate);
    let mut loud = PiezoPickup::new(&piezo_params(), rate);
    let mut plain = [PickupInput::default(); 2];
    let mut tapped = [PickupInput::default(); 2];
    let mut changed = [PickupInput::default(); 2];
    let mut y_a = Vec::new();
    let mut y_b = Vec::new();
    let mut y_loud = Vec::new();
    for i in 0..400 {
        let f = (i as f32 * 0.07).sin();
        for k in 0..2 {
            plain[k] = PickupInput { element: k as u8, bridge_force: f * (k as f32 + 1.0) * 0.1, ..Default::default() };
            tapped[k] = plain[k];
            tapped[k].motion = 1.0;
            tapped[k].velocity = -3.0;
            tapped[k].motion_h = 2.0;
            tapped[k].tap_count = 3;
            tapped[k].taps = [9.0; 16];
            tapped[k].taps_h = [-7.0; 16];
            changed[k] = plain[k];
            changed[k].bridge_force *= 2.0;
        }
        y_a.push(a.tick(&plain));
        y_b.push(b.tick(&tapped));
        y_loud.push(loud.tick(&changed));
    }
    assert!(y_a.iter().any(|v| v.abs() > 1e-4), "the piezo does respond to the bridge force");
    assert_eq!(
        y_a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        y_b.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        "taps, velocity and horizontal motion do not change the piezo"
    );
    assert!(y_a.iter().zip(&y_loud).any(|(x, y)| (x - y).abs() > 1e-4), "the bridge force does");
}

/// The Strat's single coil, from the component table.
fn strat_el() -> lm_modeling::pickup::CoilElectrical {
    coil_electrical(&STRAT_SINGLE.try_resolve().expect("resolves"), 0.0)
}

fn coil_at(pos: f32) -> MagneticCoil {
    let mut c = single_coil(1, pos, strat_el(), 0.003, 0.003);
    c.aperture_m = 0.004;
    c.magnet_gain = 1.0;
    c.pol_h = 1.0;
    c
}

fn two_coil_params() -> MagneticParams {
    let mut p = strat_params(false);
    p.n_strings = 1;
    p.n_coils = 2;
    p.coils[0] = coil_at(0.16);
    p.coils[1] = coil_at(0.45);
    p
}

/// The EMF of each coil after the input `(taps, taps_h)` of its first frame, from a bank at rest.
fn emf_after(taps_h: impl Fn(usize) -> f32) -> [f64; MAX_COILS] {
    let p = two_coil_params();
    let mut bank = CoilBank::new(&p, SampleRate::new(48_000.0));
    let used = [true, true, false, false];
    let n = bank.tap_positions().len();
    let mut emf = [0.0f64; MAX_COILS];
    let rest = PickupInput { element: 0, tap_count: n as u8, ..PickupInput::default() };
    bank.tick(&[rest], &used, &mut emf);
    let mut moved = rest;
    for (i, h) in moved.taps_h.iter_mut().enumerate().take(n) {
        *h = taps_h(i);
    }
    bank.tick(&[moved], &used, &mut emf);
    emf
}

#[test]
fn a_coil_sees_the_horizontal_motion_at_its_own_taps() {
    // horizontal motion at the first coil's four taps only (indices 0 to 3)
    let on_first = emf_after(|i| if i < 4 { 1.0e-3 } else { 0.0 });
    assert!(on_first[0].abs() > 1e-12, "the first coil hears its own taps: {on_first:?}");
    assert_eq!(on_first[1], 0.0, "the second coil's taps are still at rest");
    // the same motion at the second coil's taps only (indices 4 to 7)
    let on_second = emf_after(|i| if i >= 4 { 1.0e-3 } else { 0.0 });
    assert_eq!(on_second[0], 0.0);
    assert!(on_second[1].abs() > 1e-12, "{on_second:?}");
    // and no horizontal motion, no EMF from the polarisation
    let none = emf_after(|_| 0.0);
    assert!(none.iter().all(|v| *v == 0.0), "{none:?}");
}
