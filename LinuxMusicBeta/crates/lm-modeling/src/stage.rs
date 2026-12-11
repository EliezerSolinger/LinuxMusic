//! The stage traits (docs/lm-modeling-architecture.md 2.1).
//!
//! Every stage has the same `new` / `retune` / `reset` shape; a chain is generic over them and monomorphised.
//! All sample types are `f32` (internals may use `f64` or a numerically safe form).

use crate::rate::{MAX_MICS, MAX_ZONES, SampleRate};
use core::fmt::Debug;

/// MPE / aftertouch continuous input of a sounding note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContinuousControl {
    /// Pressure, `0..=1`.
    pub pressure: f32,
    /// Timbre (CC74), `0..=1`.
    pub timbre: f32,
    /// Pitch bend in semitones.
    pub bend_semitones: f32,
}

impl Default for ContinuousControl {
    /// The neutral position of every control: no pressure, no bend, timbre in the middle (CC74 at 64 is 0.5).
    fn default() -> Self {
        Self { pressure: 0.0, timbre: 0.5, bend_semitones: 0.0 }
    }
}

/// The contact point of a resonator, for an exciter whose force depends on the string's motion there. Exact for
/// the waveguide (see `resonate::waveguide`): the contact equation of the exciter is
/// `v = free_velocity + coupling * F` with `F` its wave-unit force of this sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContactState {
    /// Contact velocity without this sample's force, wave units.
    pub free_velocity: f32,
    /// Change of the contact velocity per unit of this sample's wave-unit force: 1 on an integer sample, below 1 at
    /// a fractional contact point (a linear split of the force between two samples only returns part of it).
    pub coupling: f32,
}

/// What the resonator hands back to an exciter whose force depends on it (bow, hammer-string contact).
///
/// `contact_velocity` is the resonator's velocity at the contact point. With `coupling: None` (a resonator without
/// an exact contact, see [`Resonator::exact_contact`]) it is the read-back after the previous force, and the exciter
/// takes the nominal coupling and removes its own previous force itself. With `coupling: Some(c)` it is the exact
/// free velocity of this sample (before the exciter's force) and `c` the coupling: no bookkeeping, no lag.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feedback {
    /// Resonator velocity at the contact point (see the type's notes).
    pub contact_velocity: f32,
    /// The exact coupling, when the resonator gives its contact state.
    pub coupling: Option<f32>,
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

/// Most points along a string a pickup can ask a resonator to read (4 per coil, up to 4 coils).
pub const MAX_TAPS: usize = 16;

/// What a resonator reads at the points a pickup asked for (see [`Resonator::set_taps`]).
///
/// Kept apart from [`ResonatorOut`] so that resonators written before the pickup stage still compile: a resonator
/// that cannot read taps leaves the default (`count == 0`) and the pickup falls back to `motion`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapReading {
    /// How many entries of `displacement`/`velocity` are valid (0: the resonator has no taps).
    pub count: u8,
    /// Vertical (towards the pole) displacement in metres at each requested position.
    pub displacement: [f32; MAX_TAPS],
    /// Vertical velocity in m/s at each requested position (optional: 0 when the resonator does not give it).
    pub velocity: [f32; MAX_TAPS],
    /// Horizontal (across the pole) displacement in metres at each requested position, the second polarisation.
    /// Zero when the resonator is single-polarisation (all of them are then 0).
    pub displacement_h: [f32; MAX_TAPS],
    /// Horizontal displacement at the first tap only. Kept for resonators written before `displacement_h`; new code
    /// reads `displacement_h`. Zero when the resonator is single-polarisation.
    pub motion_h: f32,
}

impl Default for TapReading {
    fn default() -> Self {
        Self {
            count: 0,
            displacement: [0.0; MAX_TAPS],
            velocity: [0.0; MAX_TAPS],
            displacement_h: [0.0; MAX_TAPS],
            motion_h: 0.0,
        }
    }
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
    /// Force on the bridge (piezo under-saddle).
    pub bridge_force: f32,
    /// Horizontal motion (polarisation) at the element's first tap, metres; 0 when the resonator is
    /// single-polarisation. Used only when `tap_count` is 0 (then it stands for the horizontal motion everywhere).
    pub motion_h: f32,
    /// How many `taps` are valid; 0 means the resonator gave none and `motion` stands for all of them.
    pub tap_count: u8,
    /// Vertical displacement in metres at the positions the pickup published ([`Pickup::tap_positions`]).
    pub taps: [f32; MAX_TAPS],
    /// Vertical velocity at the same positions (optional, 0 when not given).
    pub tap_velocity: [f32; MAX_TAPS],
    /// Horizontal displacement in metres at the same positions; 0 when the resonator is single-polarisation.
    pub taps_h: [f32; MAX_TAPS],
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
    /// True when the state is below the silence level ([`crate::chain::SLEEP_LEVEL`]) and nothing but an event can
    /// make it louder: the chain may then stop computing this stage's element until the next event, and `reset`
    /// changes nothing audible. The default is `false`: a stage that does not say never lets its element sleep.
    /// Must not allocate.
    fn is_quiet(&self) -> bool {
        false
    }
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

/// The fretting finger's end condition at the fret (docs 4.17): what the wave that arrives at the fretted end meets.
/// Passive by construction: `gain <= 1`, a unity-DC-gain low-pass and a one-sided limiter never add energy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FretContact {
    /// Extra reflection magnitude per round trip on top of the string's own nut reflection, `0 ..= 1` (1 = none).
    pub gain: f32,
    /// Corner of the flesh/fret low-pass in Hz; at or above 0.45 of the rate it is bypassed.
    pub cutoff_hz: f32,
    /// Share of fret rattle (a one-sided limiter relative to the wave's own envelope), `0 ..= 1`.
    pub buzz: f32,
    /// Clearance of the string over the next frets, in the units of the string's displacement taps (the string
    /// rattles only while its excursion there exceeds it): a neck-setup value (action, relief). `INFINITY` = never.
    pub clearance: f32,
}

impl FretContact {
    /// No fretting element: the string's own nut reflection exactly.
    pub const OFF: FretContact = FretContact { gain: 1.0, cutoff_hz: f32::INFINITY, buzz: 0.0, clearance: f32::INFINITY };
}

/// Resonator: a string, bar, tine, membrane, tube. One sample at a time, one element each.
pub trait Resonator: Stage {
    /// The fretting finger's end condition (see [`FretContact`]), smoothed inside; control rate, never allocates.
    /// The default has no fretted end.
    fn set_fret_contact(&mut self, c: &FretContact) {
        let _ = c;
    }
    /// Hz-true pitch; internally computes delay lengths / modal frequencies.
    fn set_pitch(&mut self, hz: f32);
    /// Finger/felt/palm mute: 0 = free, 1 = fully damped.
    fn damp(&mut self, amount: f32);
    /// One sample: input force at the excitation point.
    fn tick(&mut self, force_in: f32) -> ResonatorOut;
    /// Sympathetic input: force arriving from the coupling.
    fn drive(&mut self, force: f32);
    /// The pickup's tap positions, metres from the bridge along the string (at most `MAX_TAPS`); called when the
    /// pickup is built or changed, never per sample. The default ignores them (no taps).
    fn set_taps(&mut self, positions_m: &[f32]) {
        let _ = positions_m;
    }
    /// Read the displacements at the positions given to [`Resonator::set_taps`], after `tick`. The default leaves
    /// `out.count == 0`. Must not allocate.
    fn read_taps(&self, out: &mut TapReading) {
        out.count = 0;
    }
    /// The exact contact state at the excitation point for the next sample's force, when the resonator has one
    /// (the waveguide does). The chain passes it to the exciter as [`Feedback`] with `coupling: Some(..)`. The
    /// default is `None`: the exciter then works from the read-back, as before.
    fn exact_contact(&self) -> Option<ContactState> {
        None
    }
    /// Take the prebuilt design data of `fresh` (a resonator of the same kind built off the audio thread for new
    /// parameters) and leave this one's old data in it, so the old data is dropped off the audio thread with
    /// `fresh`. A retune of the new parameters follows. The default has nothing to take.
    fn swap_design(&mut self, fresh: &mut Self)
    where
        Self: Sized,
    {
        let _ = fresh;
    }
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
    /// The positions along the string (metres from the bridge) this pickup reads; the chain hands them to every
    /// resonator. Changes only when the pickup selection changes.
    fn tap_positions(&self) -> &[f32] {
        &[]
    }
    /// Magnetic pull on a string (newtons, towards the pole), to be fed to `Resonator::drive`; 0 when off.
    fn pull_force(&self, element: usize) -> f32 {
        let _ = element;
        0.0
    }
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
