//! The stage traits (docs/lm-modeling-architecture.md 2.1).
//!
//! Every stage has the same `new` / `retune` / `reset` shape; a chain is generic over them and monomorphised.
//! All sample types are `f32` (internals may use `f64` or a numerically safe form).

use crate::rate::{MAX_MICS, MAX_ZONES, SampleRate};
use core::fmt::Debug;

/// MPE / aftertouch continuous input of a sounding note.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContinuousControl {
    /// Pressure, `0..=1`.
    pub pressure: f32,
    /// Timbre (CC74), `0..=1`.
    pub timbre: f32,
    /// Pitch bend in semitones.
    pub bend_semitones: f32,
}

/// What the resonator hands back to an exciter whose force depends on it (bow, hammer-string contact).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feedback {
    /// Resonator velocity at the contact point.
    pub contact_velocity: f32,
}

/// One sample of a resonator's output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResonatorOut {
    /// Force on the bridge, the coupling's input.
    pub bridge_force: f32,
    /// Velocity at the excitation (contact) point.
    pub contact_velocity: f32,
    /// Displacement/motion a pickup reads (at its position).
    pub motion: f32,
}

/// What a pickup reads from one element.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickupInput {
    /// Which element (string) this is.
    pub element: u8,
    /// The element's motion at the pickup position.
    pub motion: f32,
    /// Velocity of the motion.
    pub velocity: f32,
}

/// The common part of every stage.
pub trait Stage: Send + Debug + 'static {
    /// The constant parameter block produced by preset resolution; `Copy`, plain data.
    type Params: Copy + Debug + Send + 'static;
    /// Build (allocates). Called in the plugin's `build`, never on the audio thread.
    fn new(p: &Self::Params, rate: SampleRate) -> Self;
    /// Re-tune without allocation (a control moved).
    fn retune(&mut self, p: &Self::Params, rate: SampleRate);
    /// Silence the state (voice stolen, transport stop). No allocation.
    fn reset(&mut self);
}

/// Excitation: produces force into the resonator for one element.
pub trait Exciter: Stage {
    /// What a note-on gives: velocity, position, pressure...
    type Gesture: Copy + Debug + Send;
    /// A note starts.
    fn trigger(&mut self, g: &Self::Gesture);
    /// The note ends.
    fn release(&mut self, velocity: f32);
    /// MPE/aftertouch continuous input.
    fn control(&mut self, c: &ContinuousControl);
    /// One sample of force; may read the resonator's contact velocity.
    fn force(&mut self, feedback: &Feedback) -> f32;
}

/// Resonator: a string, bar, tine, membrane, tube. One sample at a time, one element each.
pub trait Resonator: Stage {
    /// Hz-true pitch; internally computes delay lengths / modal frequencies.
    fn set_pitch(&mut self, hz: f32);
    /// Finger/felt/palm mute: 0 = free, 1 = fully damped.
    fn damp(&mut self, amount: f32);
    /// One sample: input force at the excitation point.
    fn tick(&mut self, force_in: f32) -> ResonatorOut;
    /// Sympathetic input: force arriving from the coupling.
    fn drive(&mut self, force: f32);
}

/// Coupling/bridge: sums the elements' bridge forces and feeds a coupled portion back to every element.
pub trait Coupling: Stage {
    /// `forces` and `feedback` have one entry per element; returns the driving force into the body.
    fn tick(&mut self, forces: &[f32], feedback: &mut [f32]) -> f32;
}

/// Body/soundboard: linear, one input, up to `ZONES` radiation outputs.
pub trait Body: Stage {
    /// Radiation zones this body fills (at most `MAX_ZONES`).
    const ZONES: usize;
    /// One sample.
    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]);
    /// A block (FFT / partitioned IR form); `bridge.len() == out.len()`.
    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]);
}

/// Pickup (electric instruments): reads the strings' motion, not the bridge.
pub trait Pickup: Stage {
    /// One sample.
    fn tick(&mut self, string_motion: &[PickupInput]) -> f32;
}

/// Acoustic stage (last, acoustic instruments only): radiation zones to up to 4 mics via `lm-microfones`.
pub trait Acoustic: Stage {
    /// Mics produced (at most `MAX_MICS`).
    const MICS: usize;
    /// A block; `zones.len() == out.len()`.
    fn process_block(&mut self, zones: &[[f32; MAX_ZONES]], out: &mut [[f32; MAX_MICS]]);
}

// ---- null stages: the absent tail of electric instruments and the trivial coupling ----

/// Plain-data marker params of the null stages.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoParams;

/// Coupling that sums the forces with one weight and feeds back `feedback_gain` of the sum into every element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SumParams {
    /// Weight of every element in the output.
    pub weight: f32,
    /// Share of the summed force fed back to every element on the next sample.
    pub feedback_gain: f32,
}

/// See [`SumParams`].
#[derive(Debug)]
pub struct SumCoupling {
    p: SumParams,
}

impl Stage for SumCoupling {
    type Params = SumParams;
    fn new(p: &SumParams, _rate: SampleRate) -> Self {
        Self { p: *p }
    }
    fn retune(&mut self, p: &SumParams, _rate: SampleRate) {
        self.p = *p;
    }
    fn reset(&mut self) {}
}

impl Coupling for SumCoupling {
    fn tick(&mut self, forces: &[f32], feedback: &mut [f32]) -> f32 {
        let sum: f32 = forces.iter().sum();
        feedback.fill(sum * self.p.feedback_gain);
        sum * self.p.weight
    }
}

/// An absent body (electric instruments): no zones.
#[derive(Debug)]
pub struct NoBody;

impl Stage for NoBody {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {}
}

impl Body for NoBody {
    const ZONES: usize = 0;
    fn tick(&mut self, _bridge: f32, out: &mut [f32; MAX_ZONES]) {
        *out = [0.0; MAX_ZONES];
    }
    fn process_block(&mut self, _bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        out.fill([0.0; MAX_ZONES]);
    }
}

/// An absent pickup (acoustic instruments): silence.
#[derive(Debug)]
pub struct NoPickup;

impl Stage for NoPickup {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {}
}

impl Pickup for NoPickup {
    fn tick(&mut self, _: &[PickupInput]) -> f32 {
        0.0
    }
}

/// An absent acoustic stage (electric instruments): no mics.
#[derive(Debug)]
pub struct NoAcoustic;

impl Stage for NoAcoustic {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {}
}

impl Acoustic for NoAcoustic {
    const MICS: usize = 0;
    fn process_block(&mut self, _: &[[f32; MAX_ZONES]], out: &mut [[f32; MAX_MICS]]) {
        out.fill([0.0; MAX_MICS]);
    }
}
