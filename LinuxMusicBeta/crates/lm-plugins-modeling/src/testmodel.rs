//! Two test models that prove the path from a MIDI note to the output, built on `lm_modeling::testing`'s stages:
//!
//! * [`SineModel`] ("test-sine", electric: one pickup signal): the testing impulse exciter into a decaying sine
//!   resonator (a coupled-form oscillator, pitched, T60 from the strings control, rate independent), keys 36 to 96
//!   as 61 elements. Its articulations (keyswitch offsets 0, 1, 2 and the CC lane) scale the strike: fingerstyle 1,
//!   slap 0.5, muted 0.25.
//! * [`MicsModel`] ("test-mics", acoustic: four mic signals in two grouped stereo outputs, "Test - Close" and
//!   "Test - Room"): the impulse exciter into the testing pass-through resonator, a one-zone body and a four-mic
//!   stage whose mic `k` is `(k + 1) / 4` of the zone. Pedals on (CC64, CC66, CC67 drive the dampers).
//!
//! Neither is meant to sound like anything: they are the smallest chains that make every part of the framework
//! observable.

use lm_modeling::control::{Articulation, ArticulationMap, ArticulationSet, IdentityRouter};
use lm_modeling::stage::{NoParams, ResonatorOut, SumParams};
use lm_modeling::testing::{Hit, ImpulseExciter, ImpulseParams, PassResonator, SumPickup};
use lm_modeling::{
    Acoustic, Body, Chain, ChainParams, Controls, Family, GestureInput, MAX_MICS, MAX_ZONES, Model, NoAcoustic, NoBody,
    OutputSpec, Resonator, SampleRate, Stage, SumCoupling,
};

// ------------------------------------------------------------------------------------------------------------
// the decaying sine resonator

/// T60 of the string, seconds (the strings control moves it)
#[derive(Clone, Copy, Debug)]
pub struct SineParams {
    /// Seconds for the sound to fall 60 dB
    pub t60: f32,
}

/// Damped time of a fully damped element, seconds
const DAMPED_T60: f32 = 0.05;

/// A pitched, decaying resonator: a rotation by the pitch's angle with a per-sample decay. Parameters are in Hz and
/// seconds, so it sounds the same at any rate.
#[derive(Debug)]
pub struct SineResonator {
    rate: f32,
    t60: f32,
    hz: f32,
    damp: f32,
    c: f32,
    s: f32,
    r: f32,
    x: f32,
    y: f32,
    driven: f32,
}

impl SineResonator {
    /// The pitch it was set to, Hz
    pub fn hz(&self) -> f32 {
        self.hz
    }

    fn coefficients(&mut self) {
        let theta = 2.0 * core::f64::consts::PI * f64::from(self.hz) / f64::from(self.rate);
        self.c = libm::cos(theta) as f32;
        self.s = libm::sin(theta) as f32;
        let t60 = self.t60 + (DAMPED_T60 - self.t60) * self.damp;
        self.r = libm::pow(10.0, -3.0 / (f64::from(t60.max(1.0e-3)) * f64::from(self.rate))) as f32;
    }
}

impl Stage for SineResonator {
    type Params = SineParams;
    fn new(p: &SineParams, rate: SampleRate) -> Self {
        let mut s = Self {
            rate: rate.hz(),
            t60: p.t60,
            hz: 0.0,
            damp: 0.0,
            c: 1.0,
            s: 0.0,
            r: 1.0,
            x: 0.0,
            y: 0.0,
            driven: 0.0,
        };
        s.coefficients();
        s
    }
    fn retune(&mut self, p: &SineParams, rate: SampleRate) {
        self.rate = rate.hz();
        self.t60 = p.t60;
        self.coefficients();
    }
    fn reset(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
        self.driven = 0.0;
    }
}

impl Resonator for SineResonator {
    fn set_pitch(&mut self, hz: f32) {
        self.hz = hz.clamp(0.0, self.rate * 0.45);
        self.coefficients();
    }
    fn damp(&mut self, amount: f32) {
        self.damp = amount.clamp(0.0, 1.0);
        self.coefficients();
    }
    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        let f = force_in + core::mem::take(&mut self.driven);
        let x = self.r * (self.c * self.x - self.s * self.y);
        let y = self.r * (self.s * self.x + self.c * self.y) + f;
        self.x = lm_modeling::numeric::flush(x);
        self.y = lm_modeling::numeric::flush(y);
        ResonatorOut { bridge_force: self.y, contact_velocity: self.y, motion: self.y }
    }
    fn drive(&mut self, force: f32) {
        self.driven += force;
    }
}

// ------------------------------------------------------------------------------------------------------------
// shared bits

/// The articulation map of the sine model: fingerstyle (default), slap and muted.
pub static SINE_ARTICULATIONS: ArticulationMap = ArticulationMap {
    available: ArticulationSet::of(&[Articulation::Fingerstyle, Articulation::Slap, Articulation::Muted]),
    default: Articulation::Fingerstyle,
    keyswitches: &[(0, Articulation::Fingerstyle), (1, Articulation::Slap), (2, Articulation::Muted)],
    ranges: &[(0, 42, Articulation::Fingerstyle), (43, 85, Articulation::Slap), (86, 127, Articulation::Muted)],
    alternate_fingers: false,
};

/// The strike scale of an articulation of the sine model
pub fn strike_scale(a: Articulation) -> f32 {
    match a {
        Articulation::Slap => 0.5,
        Articulation::Muted => 0.25,
        _ => 1.0,
    }
}

/// The lowest key of the test models
pub const FIRST_KEY: u8 = 36;
/// How many keys (elements)
pub const KEYS: u8 = 61;

// ------------------------------------------------------------------------------------------------------------
// the sine model

/// The chain of [`SineModel`]
pub type SineChain = Chain<ImpulseExciter, SineResonator, SumCoupling, NoBody, SumPickup, NoAcoustic>;

fn sine_params(c: &Controls) -> ChainParams<ImpulseExciter, SineResonator, SumCoupling, NoBody, SumPickup, NoAcoustic> {
    ChainParams {
        elements: usize::from(KEYS),
        exciter: ImpulseParams { scale: 0.3 * (0.5 + 0.5 * c.tone) },
        resonator: SineParams { t60: 1.2 * (1.0 - 0.5 * c.strings) },
        coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
        body: NoParams,
        pickup: NoParams,
        acoustic: NoParams,
    }
}

/// "test-sine": see the module documentation
#[derive(Debug)]
pub struct SineModel;

impl Model for SineModel {
    type Chain = SineChain;
    type Router = IdentityRouter;
    const KEY: &'static str = "test-sine";
    const FAMILY: Family = Family::Keyboard;
    const ELEMENTS: usize = KEYS as usize;
    const OUTPUTS: &'static [OutputSpec] = &[OutputSpec { name: "Main", channels: 2 }];
    const ARTICULATIONS: &'static ArticulationMap = &SINE_ARTICULATIONS;

    fn build(rate: SampleRate, c: &Controls) -> SineChain {
        SineChain::new(&sine_params(c), rate)
    }
    fn router(_: &Controls) -> IdentityRouter {
        IdentityRouter { first: FIRST_KEY, count: KEYS }
    }
    fn gesture(i: &GestureInput) -> Hit {
        Hit { velocity: i.velocity * strike_scale(i.articulation) }
    }
    fn retune(chain: &mut SineChain, rate: SampleRate, c: &Controls) {
        chain.retune(&sine_params(c), rate);
    }
}

// ------------------------------------------------------------------------------------------------------------
// the mics model

/// A body with one zone: the bridge force.
#[derive(Debug)]
pub struct CopyBody;

impl Stage for CopyBody {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {}
}

impl Body for CopyBody {
    const ZONES: usize = 1;
    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]) {
        *out = [0.0; MAX_ZONES];
        out[0] = bridge;
    }
    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        for (b, o) in bridge.iter().zip(out.iter_mut()) {
            self.tick(*b, o);
        }
    }
}

/// Four mics: mic `k` hears `(k + 1) / 4` of zone 0.
#[derive(Debug)]
pub struct FourMics;

impl Stage for FourMics {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {}
}

impl Acoustic for FourMics {
    const MICS: usize = 4;
    fn process_block(&mut self, zones: &[[f32; MAX_ZONES]], out: &mut [[f32; MAX_MICS]]) {
        for (z, o) in zones.iter().zip(out.iter_mut()) {
            for (k, m) in o.iter_mut().enumerate() {
                *m = z[0] * (k + 1) as f32 * 0.25;
            }
        }
    }
}

/// The chain of [`MicsModel`]
pub type MicsChain = Chain<ImpulseExciter, PassResonator, SumCoupling, CopyBody, SumPickup, FourMics>;

/// The articulation map of the mics model: one way of playing.
pub static MICS_ARTICULATIONS: ArticulationMap = ArticulationMap::single(Articulation::Fingerstyle);

/// "test-mics": see the module documentation
#[derive(Debug)]
pub struct MicsModel;

impl Model for MicsModel {
    type Chain = MicsChain;
    type Router = IdentityRouter;
    const KEY: &'static str = "test-mics";
    const FAMILY: Family = Family::Piano;
    const ELEMENTS: usize = KEYS as usize;
    const OUTPUTS: &'static [OutputSpec] =
        &[OutputSpec { name: "Test - Close", channels: 2 }, OutputSpec { name: "Test - Room", channels: 2 }];
    const ARTICULATIONS: &'static ArticulationMap = &MICS_ARTICULATIONS;
    const PEDALS: bool = true;
    const MICS: usize = 4;

    fn build(rate: SampleRate, _: &Controls) -> MicsChain {
        MicsChain::new(
            &ChainParams {
                elements: usize::from(KEYS),
                exciter: ImpulseParams { scale: 0.3 },
                resonator: NoParams,
                coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
                body: NoParams,
                pickup: NoParams,
                acoustic: NoParams,
            },
            rate,
        )
    }
    fn router(_: &Controls) -> IdentityRouter {
        IdentityRouter { first: FIRST_KEY, count: KEYS }
    }
    fn gesture(i: &GestureInput) -> Hit {
        Hit { velocity: i.velocity }
    }
}
