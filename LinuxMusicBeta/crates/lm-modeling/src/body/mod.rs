//! The body stage (docs 2.1, 4.11): the soundboard / the instrument's box as a linear filter from the bridge force
//! to the radiation zones.
//!
//! * [`ModalBody`]: a few strong modes (air / Helmholtz, top and back plates) as coupled-form resonators.
//! * [`IrBody`]: a measured or modelled impulse response by uniformly partitioned FFT convolution, with a short
//!   direct head for zero latency.
//! * [`HybridBody`]: the modal set for the low modes plus a short FIR for the rest (docs 4.11).
//! * [`commuted`]: the body folded into the excitation, when the chain after the exciter is linear and
//!   time-invariant.
//! * [`Radiated`]: the radiation hand-off to the acoustic stage: per-zone gain and radiation efficiency.

pub mod commuted;
pub mod ir;
pub mod modal_body;
pub mod radiation;

pub use commuted::{Commutability, CommutedExciter, CommutedGesture, CommutedParams, bake_commuted, bake_ir};
pub use ir::{HybridBody, HybridParams, IrBody, IrParams, PartitionedConvolver};
pub use modal_body::{BodyMode, MAX_BODY_MODES, ModalBody, ModalBodyParams};
pub use radiation::{Radiated, RadiatedParams};
