//! The pickup stages (docs/pickup-simulation.md, section 6): magnetic (single coils, humbuckers, split coils), the
//! wiring network between the coils and the amplifier, the optional active preamp, piezo, electrostatic (Wurlitzer)
//! and tine (Rhodes) pickups.
//!
//! The common signal path of a magnetic pickup, per voice:
//!
//! 1. the resonator's displacement at the taps the pickup published (4 Gauss points across each coil's aperture,
//!    so the position comb and the aperture low-pass both come out of the geometry);
//! 2. per string and coil, the static nonlinearity of the pole (a magnetic-charge model after Horton and Moore,
//!    set by the string-pole gap: bass side and treble side differ), anti-aliased by first-order antiderivative
//!    anti-aliasing (ADAA), then the derivative (Faraday): the coil's EMF;
//! 3. the wiring network of the instrument (selector position, volume and tone pots, treble bleed, tone caps, cable,
//!    amplifier input), solved by nodal equations (`lm_dsp::analog::network`) whenever a control moves, one small
//!    state-space filter per EMF source (superposition), summed;
//! 4. an optional active preamp (StingRay-style EQ with headroom).
//!
//! Positions are metres from the bridge, displacements metres, everything in Hz-true units. Nothing in `tick`
//! allocates; `retune` (a control moved) does not either.

pub mod adapter;
pub mod biquad;
pub mod circuit;
pub mod electrostatic;
pub mod magnetic;
pub mod piezo;
pub mod pole;
pub mod preamp;
pub mod presets;
pub mod tine;

pub use adapter::{AdaptError, FULL_SCALE_V, magnetic_params, magnetic_params_with, volts_to_dbfs};
pub use circuit::{
    Bleed, CoilElectrical, CoilMode, Load, MAX_BRANCHES, MAX_COILS, MAX_POSITIONS, MAX_TONES, MAX_UNITS, MAX_VOLUMES,
    PickupCircuit, PotSpec, SwitchPosition, Taper, ToneSpec, UnitHookup, UnitSpec, WiringControls, WiringSchematic,
};
pub use electrostatic::{ElectrostaticParams, ElectrostaticPickup};
pub use magnetic::{
    CoilBank, MAX_STRINGS, MagneticCoil, MagneticControls, MagneticParams, MagneticPickup, TAPS_PER_COIL,
};
pub use piezo::{PiezoEq, PiezoMount, PiezoParams, PiezoPickup};
pub use pole::PoleMap;
pub use preamp::{ActivePreamp, PreampControls};
pub use tine::{TineParams, TinePickup};
