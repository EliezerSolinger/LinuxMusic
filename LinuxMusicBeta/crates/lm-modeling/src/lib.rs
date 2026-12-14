//! LM Modeling: the physical-modeling instrument framework (`docs/lm-modeling-architecture.md`).
//!
//! An instrument is a signal path of stages, `exciter -> resonator -> coupling -> body -> (pickup | acoustic)`,
//! fixed per model and compiled as a generic [`Chain`] (static dispatch, no `dyn` in the audio path).
//!
//! Real-time rules (section 2.8), binding on every stage:
//!
//! * `Stage::new` allocates; `retune`, `reset`, `tick` and `process_block` never allocate, lock or wait.
//! * Parameters are in Hz, seconds and metres, never in samples, so a model sounds the same at any rate
//!   ([`SampleRate`] only enters in `new`/`retune`).
//! * f32 at every stage interface; phases and time counters in f64 or integers; math through `libm`
//!   (deterministic). No `unsafe`.
//! * Every recursive state flushes denormals ([`numeric::flush`]); a non-finite output resets the stage.
//! * Presets are Rust constants resolved to a flat `Copy` block at build time ([`preset`]).
//!
//! The crate depends on `lm-dsp` and `lm-microfones` only; it knows nothing of `lm-plugin`, `lm-state` or the GUI.

pub mod acoustic;
pub mod body;
pub mod chain;
pub mod components;
pub mod control;
pub mod couple;
pub mod element;
pub mod excite;
pub mod golden;
pub mod model_preset;
pub mod models;
pub mod numeric;
pub mod pickup;
pub mod preset;
pub mod rate;
pub mod resonate;
pub mod stage;
#[doc(hidden)]
pub mod testmodel;

#[doc(hidden)]
pub use chain::test_stages as testing;
pub use chain::{Chain, ChainOps, ChainOut, ChainParams};
pub use control::{Articulation, ArticulationMap, ArticulationSelector, ArticulationSet, NoteTable, Pedals};
pub use element::{Element, ElementBank, GestureHint, NoteId, Placement, ReleaseAction, RouteCtx, Router};
pub use model_preset::{ControlSpec, DataQuality, ModelOverrides, ModelParams, ModelPreset, Pick, Tuned};
pub use preset::{Layer, MAX_DEPTH, Overrides, PresetError, Resolve, Resolved};
pub use rate::{MAX_BLOCK, MAX_MICS, MAX_ZONES, SampleRate};
pub use stage::{
    Acoustic, Body, ContinuousControl, Coupling, Exciter, Feedback, NoAcoustic, NoBody, NoPickup, Pickup, PickupInput,
    Resonator, ResonatorOut, Stage, SumCoupling, TapReading, MAX_TAPS,
};

/// The instrument family of a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Bass guitars and upright basses.
    Bass,
    /// Pianos.
    Piano,
    /// Electric and electronic keyboards.
    Keyboard,
    /// Acoustic guitars.
    AcousticGuitar,
    /// Electric guitars.
    ElectricGuitar,
}

/// A desk output of a model: a name and a channel count (the plugin turns it into a host port).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputSpec {
    /// Port name, e.g. "Piano - Pair".
    pub name: &'static str,
    /// Channel count.
    pub channels: u8,
}

/// The few general controls of a model, all `0..=1` (section 3.4). A model reads the ones it declares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    /// Strings new (0) to old (1).
    pub strings: f32,
    /// Pickup blend (bridge to neck) or choice position.
    pub pickup: f32,
    /// The instrument's own tone control.
    pub tone: f32,
    /// Mic distance, close (0) to far (1).
    pub distance: f32,
    /// Mechanical noise level, 0 = clean.
    pub noise: f32,
}

impl Default for Controls {
    fn default() -> Self {
        Self { strings: 0.25, pickup: 0.5, tone: 1.0, distance: 0.3, noise: 0.5 }
    }
}

/// What a note-on gives the model to make its exciter's gesture from (see [`Model::gesture`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GestureInput {
    /// Velocity, `0..=1`.
    pub velocity: f32,
    /// Where the router put the note.
    pub placement: Placement,
    /// The articulation of the note.
    pub articulation: Articulation,
    /// The plucking finger alternated (a humaniser the model may use to shift the contact a little).
    pub alternate_finger: bool,
    /// The continuous controls the note starts with (pressure, timbre, bend).
    pub control: stage::ContinuousControl,
    /// Una corda pedal, `0..=1`.
    pub una_corda: f32,
}

/// A model: a type that names its chain and carries its constants. The preset (`ModelPreset`, section 3.2) is
/// added with the preset step; a model's `build` resolves it.
pub trait Model: Send + 'static {
    /// The compiled chain of this model.
    type Chain: ChainOps;
    /// Stable text key stored in state, e.g. "bass.fender-precision".
    const KEY: &'static str;
    /// Family of the model.
    const FAMILY: Family;
    /// Strings / keys / pieces that always exist.
    const ELEMENTS: usize;
    /// Names and channel counts of the desk outputs.
    const OUTPUTS: &'static [OutputSpec];
    /// The router that decides which element a key sounds on.
    type Router: Router;
    /// The articulations of the model: keyswitch offsets, CC ranges, what exists.
    const ARTICULATIONS: &'static ArticulationMap;
    /// Whether the dampers follow the pedals (CC64, CC66, CC67): pianos and keyboards.
    const PEDALS: bool = false;
    /// How many mic signals the chain's acoustic stage makes (0: an electric chain whose pickup signal feeds the
    /// first output's channels). The mics fill the output channels in order.
    const MICS: usize = 0;
    /// Build the chain (allocates; off the audio thread).
    fn build(rate: SampleRate, controls: &Controls) -> Self::Chain;
    /// Build the chain on the project's tuning grid (A4, temperament, stretch): a string model passes it to its
    /// strings' `StringParams::tuning`, so the design table has a node on every key the instrument plays. The
    /// default ignores the grid (models without string designs).
    fn build_tuned(rate: SampleRate, controls: &Controls, tuning: &resonate::TuningGrid) -> Self::Chain {
        let _ = tuning;
        Self::build(rate, controls)
    }
    /// A new router (allocates; off the audio thread).
    fn router(controls: &Controls) -> Self::Router;
    /// The exciter gesture of a note-on.
    fn gesture(input: &GestureInput) -> <Self::Chain as ChainOps>::Gesture;
    /// A general control moved while the chain plays: re-tune it without allocating. The default keeps the chain
    /// as it is (a model with no live controls).
    fn retune(chain: &mut Self::Chain, rate: SampleRate, controls: &Controls) {
        let _ = (chain, rate, controls);
    }
}
