//! The rack faces (interfaces.md, I-22.3): a rack unit's faceplate for an effect of the program, drawn with the
//! [`crate::rackkit`], shown in the effects' rack. An effect with few controls has them all on its face; a larger one
//! has the ones used most and its meters, and the rack opens its whole panel from there.
//!
//! To add one: its file (see `bassbooster.rs`, `delay.rs`, `compressor.rs`, `stereoenhancer.rs`, the models), its
//! line in `FACES`, and its picture is saved by the test `tests::rack_faces` to be looked at.

use crate::spec::PanelSpec;

pub mod amplifier;
pub mod bassbooster;
pub mod bitcrush;
pub mod compressor;
pub mod crossovereq;
pub mod delay;
pub mod dispersion;
pub mod dualfilter;
pub mod flanger;
pub mod frequencyshifter;
pub mod granularpitchshifter;
pub mod multitapecho;
pub mod reverbsc;
pub mod stereoenhancer;
pub mod stereomatrix;

type SpecFn = fn() -> &'static PanelSpec;

/// `plugin id → face`
pub static FACES: &[(&str, SpecFn)] = &[
    (amplifier::ID, || &amplifier::FACE),
    (bassbooster::ID, || &bassbooster::FACE),
    (bitcrush::ID, || &bitcrush::FACE),
    (compressor::ID, || &compressor::FACE),
    (crossovereq::ID, || &crossovereq::FACE),
    (delay::ID, || &delay::FACE),
    (dispersion::ID, || &dispersion::FACE),
    (dualfilter::ID, || &dualfilter::FACE),
    (flanger::ID, || &flanger::FACE),
    (frequencyshifter::ID, || &frequencyshifter::FACE),
    (granularpitchshifter::ID, || &granularpitchshifter::FACE),
    (multitapecho::ID, || &multitapecho::FACE),
    (reverbsc::ID, || &reverbsc::FACE),
    (stereoenhancer::ID, || &stereoenhancer::FACE),
    (stereomatrix::ID, || &stereomatrix::FACE),
];

pub fn face(plugin: &str) -> Option<&'static PanelSpec> {
    FACES.iter().find(|(id, _)| *id == plugin).map(|(_, f)| f())
}
