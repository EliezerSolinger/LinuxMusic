//! The rack faces (interfaces.md, I-22.3): a rack unit's faceplate for an effect of the program, drawn with the
//! [`crate::rackkit`], shown in the effects' rack. An effect with few controls has them all on its face; a larger one
//! has the ones used most and its meters, and the rack opens its whole panel from there.
//!
//! To add one: its file (see `bassbooster.rs`, `delay.rs`, `compressor.rs`, `stereoenhancer.rs`, the models), its
//! line in `FACES`, and its picture is saved by the test `tests::rack_faces` to be looked at.

use crate::spec::PanelSpec;

pub mod bassbooster;
pub mod compressor;
pub mod delay;
pub mod stereoenhancer;

type SpecFn = fn() -> &'static PanelSpec;

/// `plugin id → face`
pub static FACES: &[(&str, SpecFn)] = &[
    (bassbooster::ID, || &bassbooster::FACE),
    (compressor::ID, || &compressor::FACE),
    (delay::ID, || &delay::FACE),
    (stereoenhancer::ID, || &stereoenhancer::FACE),
];

pub fn face(plugin: &str) -> Option<&'static PanelSpec> {
    FACES.iter().find(|(id, _)| *id == plugin).map(|(_, f)| f())
}
