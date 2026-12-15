//! A harder note is a louder note, on every key of the bass, for each exciter (fingertip, pick, slap), straight from
//! the library's exciters into the waveguide. The constants these exciters carry were chosen so that this holds
//! (a sticking time that does not grow with the velocity in the pad and the pick; a fret gap of 1.7 mm in the slap):
//! the one-key checks that picked them could not show that the choice holds across the neck, this does, over keys
//! 28..=63 and a fine velocity sweep. (The same sweep through the whole instrument, and the level against the sample
//! rate, are `lm-plugins-modeling/tests/bass_rate_level.rs`.)

use lm_modeling::SampleRate;
use lm_modeling::components::ROUNDWOUND_NICKEL_045_105;
use lm_modeling::control::key_hz;
use lm_modeling::excite::{
    ContactExciter, Pick, PickHit, PickParams, Pluck, PluckGesture, PluckParams, Slap, SlapHit, SlapParams,
};
use lm_modeling::pickup::presets::BASS_SCALE_M;
use lm_modeling::preset::Resolve;
use lm_modeling::resonate::{StringParams, T60Curve, TuningGrid, Waveguide};
use lm_modeling::stage::{Exciter, Resonator, Stage};

const FS: f32 = 48_000.0;
const OPEN: [u8; 4] = [28, 33, 38, 43];
const VELOCITIES: [f32; 9] = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];

/// The string of a key: the highest open string at or under it, its impedance from the string set.
fn string_of(key: u8) -> (Waveguide, f32) {
    let s = OPEN.iter().rposition(|&o| o <= key).unwrap_or(0);
    let open = key_hz(OPEN[s]);
    let z = ROUNDWOUND_NICKEL_045_105.try_resolve().unwrap().impedance_at(BASS_SCALE_M, open);
    let hz = key_hz(key);
    let pts: Vec<(f32, f32)> = [(1.0, 15.0), (2.0, 11.0), (3.0, 8.7), (5.0, 5.3), (10.0, 2.69), (20.0, 2.31)]
        .iter()
        .map(|&(n, t)| (n * hz, t))
        .collect();
    let p = StringParams {
        pitch_hz: hz,
        inharmonicity: [1.2e-4, 1.4e-4, 9.5e-5, 5.4e-5][s],
        sections: 4,
        t60: T60Curve::from_points(&pts),
        damped_t60_s: 0.08,
        excite_pos: 0.09,
        min_pitch_hz: 30.0,
        length_m: BASS_SCALE_M,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    (Waveguide::new(&p, SampleRate::new(FS)), z)
}

/// Level (dB, RMS of the bridge force from 50 ms to 400 ms) of one strike.
fn level_db<E: ContactExciter>(w: &mut Waveguide, mut e: E) -> f64 {
    w.reset();
    let n = (0.4 * FS) as usize;
    let mut e2 = 0.0f64;
    let mut count = 0usize;
    for i in 0..n {
        let f = e.force_at(w.contact_state());
        let y = w.tick(f).bridge_force;
        if i >= (0.05 * FS) as usize {
            e2 += f64::from(y) * f64::from(y);
            count += 1;
        }
    }
    10.0 * (e2 / count as f64).max(1e-24).log10()
}

fn sweep(label: &str, mut level: impl FnMut(u8, f32) -> f64) {
    let mut bad = Vec::new();
    let mut least_step = f64::MAX;
    let mut least_range = f64::MAX;
    for key in 28..=63u8 {
        let l: Vec<f64> = VELOCITIES.iter().map(|&v| level(key, v)).collect();
        for w in l.windows(2) {
            least_step = least_step.min(w[1] - w[0]);
        }
        if l.windows(2).any(|w| w[1] < w[0] + 0.3) {
            bad.push(format!("key {key}: {l:.2?}"));
        }
        // and a real range: the hardest note is clearly louder than the softest (not only barely monotonic)
        least_range = least_range.min(l[l.len() - 1] - l[0]);
        assert!(
            l[l.len() - 1] - l[0] > 5.0,
            "{label} key {key}: only {:.1} dB between velocity 0.2 and 1 (measured at least 6.2 dB, the slap's): {l:.1?}",
            l[l.len() - 1] - l[0]
        );
    }
    println!(
        "{label}: smallest step between neighbouring velocities {least_step:.2} dB, smallest 0.2..1 range {least_range:.1} dB, over keys 28..=63"
    );
    assert!(
        bad.is_empty(),
        "{label}: the level does not grow by 0.3 dB or more per step of 0.1 of velocity (measured: at least 0.56 dB):\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_fingertip_gets_louder_with_the_velocity_on_every_key() {
    sweep("finger", |key, vel| {
        let (mut w, z) = string_of(key);
        let mut e = Pluck::new(
            &PluckParams::fingertip().with_scale_length(BASS_SCALE_M).with_impedance(z),
            SampleRate::new(FS),
        );
        e.trigger(&PluckGesture { velocity: vel, position: 0.09, hz: key_hz(key) });
        level_db(&mut w, e)
    });
}

#[test]
fn the_pick_gets_louder_with_the_velocity_on_every_key() {
    sweep("pick", |key, vel| {
        let (mut w, z) = string_of(key);
        let mut e = Pick::new(&PickParams::bass_pick().with_impedance(z), SampleRate::new(FS));
        e.trigger(&PickHit { velocity: vel, angle: 0.6 });
        level_db(&mut w, e)
    });
}

#[test]
fn the_slap_gets_louder_with_the_velocity_on_every_key() {
    sweep("slap", |key, vel| {
        let (mut w, z) = string_of(key);
        let sp = SlapParams::for_string(z);
        let mut e = Slap::new(&sp, SampleRate::new(FS));
        e.trigger(&SlapHit { velocity: vel, pop: false });
        level_db(&mut w, e)
    });
}
