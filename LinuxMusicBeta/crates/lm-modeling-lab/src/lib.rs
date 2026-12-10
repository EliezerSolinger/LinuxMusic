//! The offline lab of the modeling framework (docs/lm-modeling-architecture.md 6): FDTD reference solvers,
//! analysis, fitting and metrics. Tools only: no runtime crate may depend on this one.
//!
//! The lab runs offline and in f64; it uses `lm-modeling` and `lm-microfones` to measure them, never the other
//! way round. The modules are stubs filled by the lab agents; `metrics` has its first working metrics.

pub mod analysis;
pub mod fdtd;
pub mod fit;
pub mod metrics;
