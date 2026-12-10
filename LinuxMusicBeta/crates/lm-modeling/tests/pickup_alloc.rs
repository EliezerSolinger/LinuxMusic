//! The real-time rule for the pickups: ticking, retuning and moving the controls never allocate.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_modeling::pickup::presets::{les_paul_params, strat_params};
use lm_modeling::pickup::{CoilMode, MagneticControls, MagneticPickup};
use lm_modeling::{Pickup, PickupInput, SampleRate, Stage};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn magnetic_pickup_does_not_allocate() {
    let rate = SampleRate::new(48_000.0);
    for p in [strat_params(true), les_paul_params()] {
        let mut s = MagneticPickup::new(&p, rate);
        let mut inp = [PickupInput::default(); 6];
        let mut y = 0.0;
        assert_no_alloc(|| {
            for i in 0..2000 {
                for (k, x) in inp.iter_mut().enumerate() {
                    x.motion = 1e-3 * ((i + k * 7) as f32 * 0.05).sin();
                    x.motion_h = 0.5e-3 * ((i + k) as f32 * 0.031).sin();
                    x.tap_count = 0;
                }
                y += s.tick(&inp);
                if i % 100 == 0 {
                    let mut c = MagneticControls::default();
                    c.wiring.switch = ((i / 100) % p.wiring.n_positions as usize) as u8;
                    c.wiring.volume[0] = 0.3 + 0.03 * (i / 100) as f32;
                    c.wiring.mode_override[0] = Some(CoilMode::Parallel);
                    s.set_controls(&c);
                }
                if i % 500 == 0 {
                    s.retune(&p, rate);
                }
            }
            s.reset();
        });
        assert!(y.is_finite());
    }
}
