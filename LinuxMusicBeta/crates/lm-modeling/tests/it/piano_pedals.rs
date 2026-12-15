//! Piano pedals and dampers in sequence: key down with the pedal, the sostenuto catching held keys, the half pedal,
//! and the open strings ringing sympathetically with the sustain down.

use crate::common;

use lm_modeling::control::damper::DamperParams;
use lm_modeling::control::key_hz;
use lm_modeling::control::{DamperRack, PianoPedals};
use lm_modeling::couple::{BridgeParams, SleepParams, SympatheticBank};
use lm_modeling::resonate::{StringParams, T60Curve, Waveguide};
use lm_modeling::{Resonator, SampleRate};

const FS: f32 = 48_000.0;
const LOW: u8 = 60;

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

fn string_params(key: u8) -> StringParams {
    StringParams {
        pitch_hz: key_hz(key),
        t60: T60Curve::two_point(100.0, 4.0, 4000.0, 4.0),
        glide_s: 0.0,
        ..StringParams::default()
    }
}

/// A bank of `keys` strings from `LOW` with dampers, a [`DamperRack`] over them, and the pedals.
struct Piano {
    bank: SympatheticBank<Waveguide>,
    rack: DamperRack,
    pedals: PianoPedals,
    forces: Vec<f32>,
}

impl Piano {
    fn new(keys: usize, conductance: f32, gating: bool) -> Self {
        let p = string_params(LOW);
        let bridge = BridgeParams { conductance, ..BridgeParams::default() };
        let mut bank = SympatheticBank::<Waveguide>::new(keys, &p, &bridge, &SleepParams::default(), rate());
        bank.set_gating(gating);
        for i in 0..keys {
            bank.element_mut(i).unwrap().set_pitch(key_hz(LOW + i as u8));
        }
        let rack = DamperRack::new(&DamperParams::default(), rate(), LOW, keys);
        Self { bank, rack, pedals: PianoPedals::new(), forces: vec![0.0; keys] }
    }

    /// Run `secs` seconds in control blocks of 64 samples; `strike` is one sample of force for each listed
    /// element at the first sample. Returns the force of element `watch` per sample.
    fn run(&mut self, secs: f32, strike: &[usize], watch: usize) -> Vec<f32> {
        let n = (secs * FS) as usize;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            if i % 64 == 0 {
                self.rack.update(&self.pedals, &mut self.bank, 1, 64);
            }
            self.forces.iter_mut().for_each(|f| *f = 0.0);
            if i == 0 {
                for &k in strike {
                    self.forces[k] = 1.0;
                }
            }
            self.rack.thump_into(&mut self.forces, 1);
            self.bank.tick(&self.forces);
            out.push(self.bank.last_force_of(watch));
        }
        out
    }
}

/// Seconds for the level of `x` to fall `db` below its level at `t0`.
fn fall_time(x: &[f32], t0: f32, db: f64) -> f32 {
    let level = |t: f32| -> f64 {
        let a = (t * FS) as usize;
        let b = (a + (0.02 * FS) as usize).min(x.len());
        let e: f64 = x[a..b].iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / (b - a).max(1) as f64;
        e.sqrt()
    };
    let target = level(t0 - 0.05) * 10f64.powf(-db / 20.0);
    let mut t = t0;
    while t < x.len() as f32 / FS - 0.03 {
        if level(t) < target {
            return t - t0;
        }
        t += 0.002;
    }
    f32::INFINITY
}

#[test]
fn key_down_pedal_down_key_up_keeps_ringing_until_the_pedal_comes_up() {
    let mut p = PianoPedals::new();
    p.note_on(60);
    assert!(p.control_change(64, 127));
    p.note_off(60);
    assert!(p.is_lifted(60), "sustain down: the released key's damper stays up");
    assert_eq!(p.damper_amount(60), 0.0);
    assert!(p.control_change(64, 0));
    assert_eq!(p.damper_amount(60), 1.0, "pedal up: the damper falls");
    assert!(!p.is_lifted(60));
}

#[test]
fn the_sostenuto_catches_only_the_keys_held_when_it_went_down() {
    let mut p = PianoPedals::new();
    p.note_on(60);
    p.control_change(66, 127);
    p.note_on(64);
    p.note_off(60);
    p.note_off(64);
    assert!(p.is_lifted(60), "held when the sostenuto went down: kept up");
    assert_eq!(p.damper_amount(64), 1.0, "played after it: damped");
    let lifted = p.lifted_keys();
    assert_ne!(lifted & (1u128 << 60), 0);
    assert_eq!(lifted & (1u128 << 64), 0);
    p.control_change(66, 0);
    assert_eq!(p.damper_amount(60), 1.0, "sostenuto up: the captured key falls");
}

#[test]
fn the_half_pedal_gives_an_intermediate_decay() {
    // one damped string: release with the pedal at 0 (full damping), at half (partial), and at full (ringing)
    let decay = |pedal: u8| -> f32 {
        let mut pi = Piano::new(1, 0.0, false);
        pi.pedals.control_change(64, pedal);
        pi.pedals.note_on(LOW);
        // the key is held (its damper up) while it is struck, then released at 0.5 s
        let _ = pi.run(0.5, &[0], 0);
        pi.pedals.note_off(LOW);
        let x = pi.run(3.0, &[], 0);
        fall_time(&x, 0.0, 20.0)
    };
    let full = decay(0);
    let half = decay(64);
    let ring = decay(127);
    eprintln!("release with pedal 0: {full:.3} s, half {half:.3} s, full sustain {ring:.3} s");
    assert!(full < half && half < ring, "the half pedal lies between: {full} {half} {ring}");
    assert!(full < 0.3 && ring > 0.8, "fully damped quick, sustained long: {full} {ring}");
}

#[test]
fn with_the_sustain_down_the_open_strings_ring_sympathetically() {
    // key 60 played; key 67 (a fifth up) is not. Pedal down: its damper is up and it rings from the bridge.
    let run = |pedal: u8| -> f32 {
        let mut pi = Piano::new(8, 0.02, true);
        pi.pedals.control_change(64, pedal);
        pi.run(0.05, &[], 7);
        pi.pedals.note_on(LOW);
        pi.run(0.2, &[0], 7);
        pi.pedals.note_off(LOW);
        let y = pi.run(1.5, &[], 7);
        let rms: f64 = y[..FS as usize].iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / FS as f64;
        rms.sqrt() as f32
    };
    let down = run(127);
    let up = run(0);
    eprintln!("open fifth after the key 60 release: pedal down {down:.2e}, up {up:.2e}");
    assert!(down > 10.0 * up, "the open string rings with the pedal down: {down:e} vs {up:e}");
}

#[test]
fn the_top_keys_are_up_and_ring_on_after_release() {
    let mut p = PianoPedals::new();
    p.note_on(95);
    p.note_off(95);
    assert!(p.is_lifted(95), "no damper up there: the top ring on");
    assert_eq!(p.lifted_keys() & (1u128 << 95), 1u128 << 95);
}
