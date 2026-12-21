//! GL 3.3 offscreen backend of `lm-gl-core`: draws a `lm_gl_core::Scene` into an RGBA8 buffer.
//!
//! No gpui and no window: an EGL surfaceless context (Mesa), the GLSL of `vendor/lm-gl-renderer/src/shaders`
//! (copied; the only change is that colours arrive as RGBA, see `shaders/common.glsl`), an etagere atlas
//! behind `lm_gl_core::Atlas`, and read-back of the frame. Phase F3 of `docs/plano-nucleo-gl-independente.md`.
//!
//! Errors of the GL side are returned as `anyhow::Error`; shader and link failures include the GL log.

#![deny(unsafe_op_in_unsafe_fn)]

mod atlas;
mod egl;
pub mod pack;
mod renderer;

pub use atlas::GlAtlas;
pub use renderer::GlCoreRenderer;
