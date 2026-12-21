//! The windows of the mastering plugins (phase F9 of `docs/plano-nucleo-gl-independente.md`): each plugin's panel with
//! knobs, faders, switches and choices for all its parameters, drawn with `lm-gl-core-gl` and driven by the mouse.
//!
//! The framework is copied from `tools/clap-strip` (its `panel.rs`, `paint.rs`, `gui.rs`, `text.rs`) and made generic
//! over the plugin's kind. `specs` holds the five windows; `gui` is the CLAP GUI extension and the X event pump.

pub mod gui;
pub mod paint;
pub mod panel;
pub mod specs;
pub mod text;
