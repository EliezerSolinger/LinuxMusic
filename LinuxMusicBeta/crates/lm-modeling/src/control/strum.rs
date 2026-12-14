//! Strumming a chord (docs/lm-modeling-architecture.md 4.17). The planner moved to `lm-performer::fretted::strum`
//! (docs/lm-performer-architecture.md 1.2); this module re-exports it under its old path, so every user compiles
//! unchanged. The strings are the element indices of [`fingering`](super::fingering) (index 0 the lowest string).

pub use lm_performer::fretted::strum::{Direction, StrumConfig, StrumPluck, plan, spread_s};
