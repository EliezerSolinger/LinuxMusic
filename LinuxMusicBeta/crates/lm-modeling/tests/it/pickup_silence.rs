//! The pickup stages' long silence (docs/pickup-simulation.md 4.18): after a loud burst, six seconds of silence
//! end in exact zeros, and no output sample is ever subnormal (the denormal guard of every recursive state).

use core::f64::consts::PI;
use lm_modeling::pickup::presets::{les_paul_params, precision_params};
use lm_modeling::pickup::{
    CoilElectrical, ElectrostaticParams, ElectrostaticPickup, Load, MAX_STRINGS, MagneticPickup, PiezoEq, PiezoMount,
    PiezoParams, PiezoPickup, TineParams, TinePickup,
};
use lm_modeling::{Pickup, PickupInput, SampleRate, Stage};

const FS: f64 = 48_000.0;
const BURST: usize = 24_000; // half a second
const SILENCE: usize = 6 * 48_000;

/// Drive `s` with a burst of `input(amp, n)` frames, then silence; returns the silent tail's outputs and checks every
/// output on the way.
fn burst_then_silence<S: Pickup>(s: &mut S, input: impl Fn(f64, usize) -> Vec<PickupInput>) -> Vec<f32> {
    let mut tail = Vec::with_capacity(SILENCE);
    let check = |y: f32| {
        assert!(y == 0.0 || y.is_normal(), "a subnormal output sample: {y:e}");
        assert!(y.is_finite());
        y
    };
    for n in 0..BURST {
        let t = n as f64 / FS;
        let f = input(0.9 * (2.0 * PI * 110.0 * t).sin(), n);
        check(s.tick(&f));
    }
    let zero = input(0.0, 0);
    for n in 0..SILENCE {
        let y = check(s.tick(&zero));
        if n + 100_000 >= SILENCE {
            tail.push(y);
        }
    }
    tail
}

#[test]
fn magnetic_stages_end_in_exact_silence() {
    for p in [precision_params(), les_paul_params()] {
        let mut s = MagneticPickup::new(&p, SampleRate::new(FS as f32));
        let taps = s.tap_positions().to_vec();
        let tail = burst_then_silence(&mut s, |a, _| {
            (0..p.n_strings as usize)
                .map(|k| {
                    let mut inp =
                        PickupInput { element: k as u8, tap_count: taps.len() as u8, ..PickupInput::default() };
                    for t in inp.taps.iter_mut().take(taps.len()) {
                        *t = (2e-3 * a) as f32;
                    }
                    inp
                })
                .collect()
        });
        let last = tail.iter().rev().take(5).collect::<Vec<_>>();
        println!("magnetic tail: max {:e}, last {:?}", tail.iter().fold(0f32, |a, v| a.max(v.abs())), last);
        assert!(tail.iter().all(|&y| y == 0.0), "the magnetic pickup is silent after six seconds");
    }
}

#[test]
fn piezo_stage_ends_in_exact_silence() {
    let p = PiezoParams {
        n_strings: 1,
        weights: [1.0; MAX_STRINGS],
        sens_v_per_n: 1.0,
        c_p_f: 1e-9,
        mount: [PiezoMount { hz: 2000.0, q: 2.0, gain_db: 0.0 }; 2],
        preamp_in_ohm: 1e6,
        c_load_f: 1e-10,
        eq: PiezoEq::FLAT,
    };
    let mut s = PiezoPickup::new(&p, SampleRate::new(FS as f32));
    let tail = burst_then_silence(&mut s, |a, _| {
        vec![PickupInput { bridge_force: (2.0 * a) as f32, ..PickupInput::default() }]
    });
    assert!(tail.iter().all(|&y| y == 0.0));
}

#[test]
fn electrostatic_stage_ends_in_exact_silence() {
    let p = ElectrostaticParams {
        elements: 1,
        bias_v: 170.0,
        gap_m: 1e-3,
        c_rest_f: 3e-12,
        c_stray_f: 7e-12,
        r_in_ohm: 22e6,
    };
    let mut s = ElectrostaticPickup::new(&p, SampleRate::new(FS as f32));
    let tail =
        burst_then_silence(&mut s, |a, _| vec![PickupInput { motion: (0.4e-3 * a) as f32, ..PickupInput::default() }]);
    assert!(tail.iter().all(|&y| y == 0.0));
}

#[test]
fn tine_stage_ends_in_exact_silence() {
    let p = TineParams {
        elements: 1,
        gap_m: 0.004,
        pole_radius_m: 0.0024,
        offset_m: 0.001,
        magnet_gain: 1.0,
        coil: CoilElectrical::new(1500.0, 0.3, 30e-12),
        load: Load { cable_f: 100e-12, amp_r_ohm: 1e6, amp_c_f: 0.0 },
    };
    let mut s = TinePickup::new(&p, SampleRate::new(FS as f32));
    let tail =
        burst_then_silence(&mut s, |a, _| vec![PickupInput { motion: (0.4e-3 * a) as f32, ..PickupInput::default() }]);
    assert!(tail.iter().all(|&y| y == 0.0));
}
