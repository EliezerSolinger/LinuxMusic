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

pub mod chain;
pub mod element;
pub mod numeric;
pub mod preset;
pub mod rate;
pub mod stage;

#[doc(hidden)]
pub use chain::test_stages as testing;
pub use chain::{Chain, ChainOps, ChainOut, ChainParams};
pub use element::{Element, ElementBank, GestureHint, NoteId, Placement, ReleaseAction, RouteCtx, Router};
pub use preset::{Layer, MAX_DEPTH, Overrides, PresetError, Resolve, Resolved};
pub use rate::{MAX_BLOCK, MAX_MICS, MAX_ZONES, SampleRate};
pub use stage::{
    Acoustic, Body, ContinuousControl, Coupling, Exciter, Feedback, NoAcoustic, NoBody, NoPickup, Pickup, PickupInput,
    Resonator, ResonatorOut, Stage, SumCoupling,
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
    /// Build the chain (allocates; off the audio thread).
    fn build(rate: SampleRate, controls: &Controls) -> Self::Chain;
}
