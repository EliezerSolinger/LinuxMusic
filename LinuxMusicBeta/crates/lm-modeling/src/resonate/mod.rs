//! The resonator algorithms (docs section 4.1 to 4.5): fractional-delay waveguide string, extended
//! Karplus-Strong, dispersion allpass design, frequency-dependent loss fitting, and the modal bank. They implement
//! [`Stage`](crate::Stage) and [`Resonator`](crate::Resonator).
//!
//! The fractional delay itself lives in `lm_dsp::fractional_delay`.

pub mod dispersion;
pub mod eks;
pub mod loss;
pub mod modal;
pub mod waveguide;

pub use dispersion::{Dispersion, DispersionFit};
pub use eks::Eks;
pub use loss::{LossFilter, LossFit, T60Curve};
pub use modal::{MAX_MODES, ModalBank, ModalParams, ModeSpec};
pub use waveguide::{DesignTable, LoopDesign, StringParams, TuningGrid, Waveguide, design_loop, design_loop_biquad};
