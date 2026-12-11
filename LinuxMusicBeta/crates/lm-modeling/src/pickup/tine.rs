//! The Rhodes tine pickup (docs/pickup-simulation.md 2.1): `v = -d/dt f(x - offset)`. The tine moves in front of
//! a magnetised pole; the same pole map as the guitar's (so voicing, the distance and alignment of the pickup,
//! sets the even harmonics: close and off-axis is the bark), anti-aliased with ADAA, then the coil, cable and
//! amplifier input as a network. One pole per tine (element).

use super::circuit::{CoilElectrical, Load, PickupCircuit, WiringControls, WiringSchematic};
use super::pole::{Adaa, PoleMap};
use crate::numeric::is_finite_or_zero;
use crate::rate::SampleRate;
use crate::stage::{Pickup, PickupInput, Stage};

/// The constants of a Rhodes pickup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TineParams {
    /// Tines (elements).
    pub elements: u16,
    /// Rest distance from the tine tip to the pole, metres.
    pub gap_m: f32,
    /// Pole radius, metres.
    pub pole_radius_m: f32,
    /// Voicing offset: how much nearer the pole the tine rests (positive nearer), metres.
    pub offset_m: f32,
    /// Volts per m/s at the 3 mm reference gap.
    pub magnet_gain: f32,
    /// The pickup coil.
    pub coil: CoilElectrical,
    /// Cable and amplifier input.
    pub load: Load,
}

#[derive(Clone, Copy, Debug, Default)]
struct TineState {
    adaa: Adaa,
    prev: f64,
    fresh: bool,
}

/// The tine stage.
#[derive(Clone, Debug)]
pub struct TinePickup {
    rate: f64,
    p: TineParams,
    pole: PoleMap,
    tines: Vec<TineState>,
    circuit: PickupCircuit,
}

impl TinePickup {
    fn design(&mut self) {
        let eff_gap = (f64::from(self.p.gap_m) - f64::from(self.p.offset_m)).max(1e-4);
        let pole = PoleMap::new(eff_gap, f64::from(self.p.pole_radius_m));
        if pole != self.pole {
            self.pole = pole;
            for t in &mut self.tines {
                t.fresh = true;
            }
        }
        let mut el = [CoilElectrical::new(1.0, 1e-3, 0.0); 4];
        el[0] = self.p.coil;
        self.circuit.set(&el, &[1.0; 4], &WiringSchematic::single_pickup(), &WiringControls::default(), &self.p.load);
    }

    /// The coil network's closed-form response magnitude at `f` (tests).
    pub fn circuit_response(&self, f: f64) -> f64 {
        self.circuit.response(f)
    }
}

impl Stage for TinePickup {
    type Params = TineParams;

    fn new(p: &TineParams, rate: SampleRate) -> Self {
        let mut s = Self {
            rate: rate.hz_f64(),
            p: *p,
            pole: PoleMap::new(0.003, 0.0024),
            tines: vec![TineState { fresh: true, ..TineState::default() }; p.elements.max(1) as usize],
            circuit: PickupCircuit::new(rate.hz_f64()),
        };
        s.design();
        s
    }

    fn retune(&mut self, p: &TineParams, rate: SampleRate) {
        self.rate = rate.hz_f64();
        self.p = TineParams { elements: self.p.elements, ..*p };
        self.design();
    }

    fn reset(&mut self) {
        for t in &mut self.tines {
            t.fresh = true;
        }
        self.circuit.reset();
    }
}

impl Pickup for TinePickup {
    fn tick(&mut self, string_motion: &[PickupInput]) -> f32 {
        let fs = self.rate;
        let mut sum = 0.0;
        for (t, inp) in self.tines.iter_mut().zip(string_motion) {
            let x = f64::from(inp.motion);
            if t.fresh {
                t.adaa.start(&self.pole, x);
                t.prev = self.pole.flux(x);
                t.fresh = false;
            }
            let f = t.adaa.step(&self.pole, x);
            sum += fs * (f - t.prev);
            t.prev = f;
        }
        let emf = -f64::from(self.p.magnet_gain) * sum;
        let y = self.circuit.process(&[emf, 0.0, 0.0, 0.0]);
        crate::numeric::silence_floor(is_finite_or_zero(y as f32))
    }
}
