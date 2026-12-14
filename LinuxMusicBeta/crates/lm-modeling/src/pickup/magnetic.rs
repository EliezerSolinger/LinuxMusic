//! The magnetic pickup stage: coils with position, aperture, polarity, per-string weights and gap, the pole's
//! nonlinearity with ADAA, the derivative, the wiring circuit and the optional active preamp
//! (docs/pickup-simulation.md 1.1 to 1.10, 6.2, 6.3).

use super::circuit::{CoilElectrical, Load, MAX_COILS, PickupCircuit, WiringControls, WiringSchematic};
use super::pole::{Adaa, PoleMap};
use super::preamp::{ActivePreamp, Preamp, PreampControls};
use crate::numeric::{flush64, is_finite_or_zero, silence_floor};
use crate::rate::SampleRate;
use crate::stage::{MAX_TAPS, Pickup, PickupInput, Stage};

/// Most strings a magnetic pickup reads.
pub const MAX_STRINGS: usize = 8;
/// Tap points per coil (4-point Gauss-Legendre across the aperture).
pub const TAPS_PER_COIL: usize = 4;

/// Gauss-Legendre nodes on `[-1, 1]` and their weights normalised to sum 1.
const GAUSS_X: [f64; TAPS_PER_COIL] =
    [-0.861_136_311_594_052_6, -0.339_981_043_584_856_3, 0.339_981_043_584_856_3, 0.861_136_311_594_052_6];
const GAUSS_W: [f64; TAPS_PER_COIL] =
    [0.173_927_422_568_726_9, 0.326_072_577_431_273_1, 0.326_072_577_431_273_1, 0.173_927_422_568_726_9];

/// One coil: where it listens, how wide, which way, which strings, how far from them, and its electrical values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagneticCoil {
    /// Centre of the window along the string, metres from the bridge.
    pub pos_from_bridge_m: f32,
    /// Effective window width along the string, metres.
    pub aperture_m: f32,
    /// Winding sense, +1 or -1. The coil's EMF (from the string and from any external field) is multiplied by it
    /// once, in the wiring network ([`super::circuit::PickupCircuit`]); a unit's hookup may reverse it again.
    pub polarity: f32,
    /// Magnet orientation, +1 or -1: the sign of the string's flux change in this coil. A humbucker's second coil
    /// has the reverse magnet and the reverse winding, so the string's signal adds (both signs flip) while a
    /// uniform external field, which only sees the winding, cancels.
    pub magnet_sign: f32,
    /// Weight of each string (split coils, pole stagger, neighbour leakage).
    pub strings: [f32; MAX_STRINGS],
    /// Rest gap string to pole on string 0 (the bass side), metres.
    pub gap_bass_m: f32,
    /// Rest gap on the last string (the treble side), metres; in between, linear in the string index.
    pub gap_treble_m: f32,
    /// Effective pole radius, metres (sets how nonlinear the gap is; the even-harmonic coefficient of the map peaks
    /// when the gap equals it, so the model is monotonic in height only for gaps above it; 1.6 mm placeholder).
    pub pole_radius_m: f32,
    /// Output in volts per m/s of string velocity at the 3 mm reference gap (alnico 2 to ceramic).
    pub magnet_gain: f32,
    /// Magnetic pull strength, newtons: the force at one extra "slope ratio" (0 = no pull feedback).
    pub pull_n: f32,
    /// Sensitivity to the horizontal polarisation, `0..=1` (0: vertical only).
    pub pol_h: f32,
    /// Its electrical values.
    pub electrical: CoilElectrical,
}

impl MagneticCoil {
    /// The sign of this coil's string signal in the network: the winding sense times the magnet orientation. A
    /// humbucker's two coils have the same string sign (their signals add) and opposite winding senses (hum cancels).
    pub fn string_sign(&self) -> f32 {
        self.polarity * self.magnet_sign
    }

    /// A placeholder coil (silent): fill in what you use.
    pub const NONE: Self = Self {
        pos_from_bridge_m: 0.1,
        aperture_m: 0.006,
        polarity: 1.0,
        magnet_sign: 1.0,
        strings: [0.0; MAX_STRINGS],
        gap_bass_m: 0.003,
        gap_treble_m: 0.003,
        pole_radius_m: 0.0016,
        magnet_gain: 0.0,
        pull_n: 0.0,
        pol_h: 0.0,
        electrical: CoilElectrical::new(6000.0, 2.4, 100e-12),
    };
}

/// The constants of the whole magnetic pickup system of one instrument (all its pickups and its wiring).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagneticParams {
    /// Strings read (1..=MAX_STRINGS).
    pub n_strings: u8,
    /// Coils in use (1..=MAX_COILS).
    pub n_coils: u8,
    /// The coils; units refer to them by index.
    pub coils: [MagneticCoil; MAX_COILS],
    /// The wiring schematic (units, selector, pots, tones).
    pub wiring: WiringSchematic,
    /// What hangs on the output.
    pub load: Load,
    /// Active preamp, if the instrument has one.
    pub preamp: Option<ActivePreamp>,
}

/// The instrument's own controls of the stage.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MagneticControls {
    /// Selector, pots, push-pull.
    pub wiring: WiringControls,
    /// Active preamp knobs.
    pub preamp: PreampControls,
}

/// The transduction part alone: coils' EMFs from the strings (no circuit). Public so the maths can be tested and
/// reused.
#[derive(Clone, Debug)]
pub struct CoilBank {
    rate: f64,
    n_strings: usize,
    n_coils: usize,
    coils: [MagneticCoil; MAX_COILS],
    poles: [[PoleMap; MAX_STRINGS]; MAX_COILS],
    adaa: [[Adaa; MAX_STRINGS]; MAX_COILS],
    prev_flux: [[f64; MAX_STRINGS]; MAX_COILS],
    prev_lat: [[f64; MAX_STRINGS]; MAX_COILS],
    fresh: [bool; MAX_COILS],
    taps: [f32; MAX_TAPS],
    pull: [f32; MAX_STRINGS],
}

impl CoilBank {
    /// Build at `rate`.
    pub fn new(p: &MagneticParams, rate: SampleRate) -> Self {
        let blank = PoleMap::new(0.003, 0.0024);
        let mut b = Self {
            rate: rate.hz_f64(),
            n_strings: 0,
            n_coils: 0,
            coils: p.coils,
            poles: [[blank; MAX_STRINGS]; MAX_COILS],
            adaa: [[Adaa::default(); MAX_STRINGS]; MAX_COILS],
            prev_flux: [[0.0; MAX_STRINGS]; MAX_COILS],
            prev_lat: [[0.0; MAX_STRINGS]; MAX_COILS],
            fresh: [true; MAX_COILS],
            taps: [0.0; MAX_TAPS],
            pull: [0.0; MAX_STRINGS],
        };
        b.retune(p, rate);
        b
    }

    /// New constants (a height was changed), keeping the state where the geometry is the same.
    pub fn retune(&mut self, p: &MagneticParams, rate: SampleRate) {
        self.rate = rate.hz_f64();
        self.n_strings = (p.n_strings as usize).clamp(1, MAX_STRINGS);
        self.n_coils = (p.n_coils as usize).clamp(1, MAX_COILS);
        for c in 0..self.n_coils {
            let co = &p.coils[c];
            for s in 0..self.n_strings {
                let t = if self.n_strings > 1 { s as f64 / (self.n_strings - 1) as f64 } else { 0.0 };
                let gap = f64::from(co.gap_bass_m) + t * f64::from(co.gap_treble_m - co.gap_bass_m);
                let pole = PoleMap::new(gap, f64::from(co.pole_radius_m));
                if pole != self.poles[c][s] {
                    self.poles[c][s] = pole;
                    self.fresh[c] = true;
                }
            }
        }
        self.coils = p.coils;
        let mut taps = [0.0f32; MAX_TAPS];
        for c in 0..self.n_coils {
            for q in 0..TAPS_PER_COIL {
                let x =
                    f64::from(self.coils[c].pos_from_bridge_m) + GAUSS_X[q] * 0.5 * f64::from(self.coils[c].aperture_m);
                taps[c * TAPS_PER_COIL + q] = x.max(1e-4) as f32;
            }
        }
        self.taps = taps;
    }

    /// Positions the coils read, metres from the bridge.
    pub fn tap_positions(&self) -> &[f32] {
        &self.taps[..self.n_coils * TAPS_PER_COIL]
    }

    /// Forget the state.
    pub fn reset(&mut self) {
        self.fresh = [true; MAX_COILS];
        self.pull = [0.0; MAX_STRINGS];
    }

    /// The pull force on a string from the last sample, newtons towards the pole.
    pub fn pull_force(&self, element: usize) -> f32 {
        self.pull.get(element).copied().unwrap_or(0.0)
    }

    /// One sample: each used coil's EMF in volts (the others stay 0) without the string sign (winding times magnet),
    /// which the wiring network applies. Allocation-free.
    pub fn tick(&mut self, input: &[PickupInput], used: &[bool; MAX_COILS], out: &mut [f64; MAX_COILS]) {
        self.tick_with_hum(input, used, 0.0, out);
    }

    /// As [`CoilBank::tick`], with a uniform external field: `hum_v` is the EMF it induces in a coil of winding
    /// sense +1 (a hum field, the same for every coil; a humbucker's reversed winding cancels it).
    pub fn tick_with_hum(
        &mut self,
        input: &[PickupInput],
        used: &[bool; MAX_COILS],
        hum_v: f64,
        out: &mut [f64; MAX_COILS],
    ) {
        *out = [0.0; MAX_COILS];
        let fs = self.rate;
        let mut pull = [0.0f64; MAX_STRINGS];
        for c in 0..self.n_coils {
            if !used[c] {
                self.fresh[c] = true;
                continue;
            }
            let coil = self.coils[c];
            let mut sum = 0.0;
            for (s, inp) in input.iter().enumerate().take(self.n_strings) {
                let w = f64::from(coil.strings[s]);
                if w == 0.0 {
                    continue;
                }
                // the vertical and horizontal displacements averaged across the aperture (the coil's taps, Gauss
                // weights), or the element's single motion where the resonator gave no taps
                let tapped = inp.tap_count as usize >= (c + 1) * TAPS_PER_COIL;
                let (x, y) = if tapped {
                    let (mut a, mut b) = (0.0, 0.0);
                    for q in 0..TAPS_PER_COIL {
                        let at = c * TAPS_PER_COIL + q;
                        a += GAUSS_W[q] * f64::from(inp.taps[at]);
                        b += GAUSS_W[q] * f64::from(inp.taps_h[at]);
                    }
                    (a, b)
                } else {
                    (f64::from(inp.motion), f64::from(inp.motion_h))
                };
                let pole = &self.poles[c][s];
                let h = pole.contact_height(x);
                let lat = if coil.pol_h > 0.0 { f64::from(coil.pol_h) * pole.lateral_at(h, y) } else { 0.0 };
                if self.fresh[c] {
                    self.adaa[c][s].start(pole, x);
                    self.prev_flux[c][s] = flush64(pole.flux(x));
                    self.prev_lat[c][s] = flush64(lat);
                }
                let flux = self.adaa[c][s].step_at(pole, x, h);
                sum += w * fs * ((flux - self.prev_flux[c][s]) + (lat - self.prev_lat[c][s]));
                self.prev_flux[c][s] = flush64(flux);
                self.prev_lat[c][s] = flush64(lat);
                if coil.pull_n != 0.0 {
                    pull[s] += w * f64::from(coil.pull_n) * pole.pull_ratio_at(h);
                }
            }
            self.fresh[c] = false;
            // the string's signal leaves here without the winding sense; the network multiplies every coil by its
            // string sign (winding times magnet), so the hum is given the magnet sign alone and comes out with the
            // winding sense only: a uniform field cancels in a reversed winding
            out[c] = flush64(f64::from(coil.magnet_gain) * sum + f64::from(coil.magnet_sign) * hum_v);
        }
        for (d, s) in self.pull.iter_mut().zip(pull) {
            *d = is_finite_or_zero(s as f32);
        }
    }
}

/// The magnetic pickup system of an instrument, as a [`Pickup`] stage. The controls (selector, pots, preamp
/// knobs) are set with [`MagneticPickup::set_controls`]; everything is recomputed without allocating.
#[derive(Debug)]
pub struct MagneticPickup {
    rate: SampleRate,
    params: MagneticParams,
    controls: MagneticControls,
    bank: CoilBank,
    circuit: PickupCircuit,
    preamp: Preamp,
    used: [bool; MAX_COILS],
    /// The wiring network before the last glided control change, still running while it fades out.
    fading: PickupCircuit,
    used_fading: [bool; MAX_COILS],
    fade_pos: u32,
    fade_len: u32,
}

impl MagneticPickup {
    /// Build with the given controls.
    pub fn with_controls(p: &MagneticParams, c: &MagneticControls, rate: SampleRate) -> Self {
        let r = rate.hz_f64();
        let flat = ActivePreamp {
            gain: 1.0,
            bass_hz: 100.0,
            bass_range_db: 0.0,
            mid_hz: 500.0,
            mid_q: 1.0,
            mid_range_db: 0.0,
            treble_hz: 3000.0,
            treble_range_db: 0.0,
            headroom_v: 1e6,
        };
        let mut s = Self {
            rate,
            params: *p,
            controls: *c,
            bank: CoilBank::new(p, rate),
            circuit: PickupCircuit::new(r),
            preamp: Preamp::new(&p.preamp.unwrap_or(flat), &c.preamp, r),
            used: [false; MAX_COILS],
            fading: PickupCircuit::new(r),
            used_fading: [false; MAX_COILS],
            fade_pos: 0,
            fade_len: 0,
        };
        s.rebuild();
        s
    }

    fn rebuild(&mut self) {
        let p = &self.params;
        let mut el = [CoilElectrical::new(1.0, 1e-3, 0.0); MAX_COILS];
        let mut pol = [1.0f32; MAX_COILS];
        for c in 0..MAX_COILS {
            el[c] = p.coils[c].electrical;
            pol[c] = p.coils[c].string_sign();
        }
        self.circuit.set(&el, &pol, &p.wiring, &self.controls.wiring, &p.load);
        self.used = self.circuit.coils_used();
        if let Some(pre) = &p.preamp {
            self.preamp.set(pre, &self.controls.preamp, self.rate.hz_f64());
        }
    }

    /// A control moved: re-solve the wiring (allocation-free). The change is immediate: for a knob or switch moved
    /// while playing use [`glide_controls`](Self::glide_controls).
    pub fn set_controls(&mut self, c: &MagneticControls) {
        self.controls = *c;
        self.fade_len = 0;
        self.rebuild();
    }

    /// The controls now in force.
    pub fn controls(&self) -> &MagneticControls {
        &self.controls
    }

    /// A control moved while playing: the new wiring network takes over from the old one with a per-sample
    /// crossfade over `ms` (both networks run during the fade, from the same coil signals), so a tone, volume or
    /// selector move makes no click. Allocation-free. A second change during a fade starts from the network in
    /// force at that moment (the fade in progress is cut short).
    pub fn glide_controls(&mut self, c: &MagneticControls, ms: f32) {
        let len = (f64::from(ms.max(0.0)) * self.rate.hz_f64() / 1000.0).round() as u32;
        if len == 0 {
            self.set_controls(c);
            return;
        }
        self.fading = self.circuit.clone();
        self.used_fading = self.used;
        self.controls = *c;
        self.rebuild();
        self.fade_pos = 0;
        self.fade_len = len;
    }

    /// The solved wiring network.
    pub fn circuit(&self) -> &PickupCircuit {
        &self.circuit
    }

    /// The transduction part.
    pub fn bank_mut(&mut self) -> &mut CoilBank {
        &mut self.bank
    }
}

impl Stage for MagneticPickup {
    type Params = MagneticParams;

    fn new(p: &MagneticParams, rate: SampleRate) -> Self {
        Self::with_controls(p, &MagneticControls::default(), rate)
    }

    fn retune(&mut self, p: &MagneticParams, rate: SampleRate) {
        self.rate = rate;
        self.params = *p;
        self.bank.retune(p, rate);
        self.fade_len = 0;
        self.rebuild();
    }

    fn reset(&mut self) {
        self.bank.reset();
        self.circuit.reset();
        self.fade_len = 0;
        self.preamp.reset();
    }
}

impl MagneticPickup {
    /// One sample with a uniform external field: `hum_v` volts induced in a coil of winding sense +1 (the same in
    /// every coil). The output is the wiring network's voltage at the amplifier input.
    pub fn tick_with_hum(&mut self, string_motion: &[PickupInput], hum_v: f64) -> f32 {
        let mut emf = [0.0; MAX_COILS];
        let fading = self.fade_pos < self.fade_len;
        let mut used = self.used;
        if fading {
            for (u, o) in used.iter_mut().zip(self.used_fading) {
                *u |= o;
            }
        }
        self.bank.tick_with_hum(string_motion, &used, hum_v, &mut emf);
        let mut y = flush64(self.circuit.process(&emf));
        if fading {
            let g = f64::from(self.fade_pos + 1) / f64::from(self.fade_len);
            let old = flush64(self.fading.process(&emf));
            y = old + g * (y - old);
            self.fade_pos += 1;
        }
        if self.params.preamp.is_some() {
            y = self.preamp.process(y);
        }
        if y.is_finite() {
            silence_floor(y as f32)
        } else {
            self.reset();
            0.0
        }
    }
}

impl Pickup for MagneticPickup {
    fn tick(&mut self, string_motion: &[PickupInput]) -> f32 {
        self.tick_with_hum(string_motion, 0.0)
    }

    fn tap_positions(&self) -> &[f32] {
        self.bank.tap_positions()
    }

    fn pull_force(&self, element: usize) -> f32 {
        self.bank.pull_force(element)
    }
}
