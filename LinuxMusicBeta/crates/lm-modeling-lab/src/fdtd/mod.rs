//! Our own FDTD reference solvers (6.1), f64, high rate. Offline only.
//!
//! - [`string`]: the stiff string with frequency-dependent loss, pluck / strike, bridge and pickup readouts, and
//!   fret / fretboard collisions by a conservative penalty method.
//! - [`membrane`]: the damped membrane (rectangle, circle on a mask).
//! - [`plate`]: the Kirchhoff plate (simply supported / clamped), point drive and read-out.
//! - [`tube`]: the 1-D Webster tube with closed / open ends.
//!
//! Each has its energy test (exact conservation without loss, monotone decay with loss), its analytic mode test and
//! a convergence test with grid refinement. The beam (5.1) is not done yet.

pub mod membrane;
pub mod plate;
pub mod string;
pub mod tube;
