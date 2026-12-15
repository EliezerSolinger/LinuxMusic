//! The resonator algorithms (docs section 4.1 to 4.5): fractional-delay waveguide string, extended
//! Karplus-Strong, dispersion allpass design, frequency-dependent loss fitting, and the modal bank. They implement
//! [`Stage`](crate::Stage) and [`Resonator`](crate::Resonator).
//!
//! The fractional delay itself lives in `lm_dsp::fractional_delay`.

pub mod age;
pub mod dead_spots;
pub mod dispersion;
pub mod eks;
pub mod loss;
pub mod modal;
pub mod polarisation;
pub mod rail_read;
pub mod waveguide;

pub use dispersion::{Dispersion, DispersionFit};
pub use eks::Eks;
pub use loss::{DEFAULT_HF_B3, LossFilter, LossFit, T60Curve};
pub use modal::{MAX_MODES, ModalBank, ModalParams, ModeSpec};
pub use waveguide::{DESIGN_VERSION, clear_shipped_tables, register_shipped_tables, set_table_cache_dir, table_bundle};
pub use waveguide::{DesignTable, LoopDesign, StringParams, TuningGrid, Waveguide, design_loop, design_loop_biquad};
pub use age::{AgeLaw, BeatBank};
pub use dead_spots::{DeadSpotTable, FLEISCHER_STYLE_EXAMPLE, NeckMode};
pub use polarisation::PolarisationParams;
