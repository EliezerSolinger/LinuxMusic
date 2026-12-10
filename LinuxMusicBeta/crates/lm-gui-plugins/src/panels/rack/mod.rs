//! The rack faces (interfaces.md, I-22.3): a rack unit's faceplate for an effect of the program, drawn with the
//! [`crate::rackkit`], shown in the effects' rack. An effect with few controls has them all on its face; a larger one
//! has the ones used most and its meters, and the rack opens its whole panel from there.
//!
//! To add one: its file (see `bassbooster.rs`, `delay.rs`, `compressor.rs`, `stereoenhancer.rs`, the models), its
//! line in `FACES`, and its picture is saved by the test `tests::rack_faces` to be looked at.

use crate::spec::PanelSpec;

pub mod ampandir;
pub mod amplifier;
pub mod amplifikation;
pub mod bassbooster;
pub mod bassdrive;
pub mod binauralpan;
pub mod bitcrush;
pub mod chorus;
pub mod compressor;
pub mod crossovereq;
pub mod curvedynamics;
pub mod deesser;
pub mod delay;
pub mod delaylab;
pub mod dispersion;
pub mod doubler;
pub mod dualfilter;
pub mod dynamicsprocessor;
pub mod echofamily;
pub mod eq;
pub mod exciter;
pub mod filterlab;
pub mod flanger;
pub mod frequencyshifter;
pub mod granularpitchshifter;
pub mod graphiceq;
pub mod harmonicgen;
pub mod hermesfilter;
pub mod isolator;
pub mod lomm;
pub mod maletomp;
pub mod multitapecho;
pub mod noisegate;
pub mod oscilloscope;
pub mod peaklimiter;
pub mod phaser;
pub mod polish;
pub mod platereverb;
pub mod restoration;
pub mod reverbsc;
pub mod roomreverbs;
pub mod scatterdelay;
pub mod scdynamics;
pub mod slewdistortion;
pub mod spectrumanalyzer;
pub mod springreverb;
pub mod stereoenhancer;
pub mod stereomatrix;
pub mod suboctave;
pub mod tapeecho;
pub mod tremolo;
pub mod ts9pedal;
pub mod valvewarmth;
pub mod vinyllofi;
pub mod vectorscope;
pub mod vibratodoppler;
pub mod wavefolder;
pub mod waveshaper;

type SpecFn = fn() -> &'static PanelSpec;

/// `plugin id → face`
pub static FACES: &[(&str, SpecFn)] = &[
    (ampandir::ID, || &ampandir::FACE),
    (amplifier::ID, || &amplifier::FACE),
    (amplifikation::ID, || &amplifikation::FACE),
    (bassbooster::ID, || &bassbooster::FACE),
    (bassdrive::ID, || &bassdrive::FACE),
    (binauralpan::ID, || &binauralpan::FACE),
    (bitcrush::ID, || &bitcrush::FACE),
    (chorus::ID, || &chorus::FACE),
    (compressor::ID, || &compressor::FACE),
    (crossovereq::ID, || &crossovereq::FACE),
    (curvedynamics::ID, || &curvedynamics::FACE),
    (deesser::ID, || &deesser::FACE),
    (delay::ID, || &delay::FACE),
    (delaylab::ID, || &delaylab::FACE),
    (dispersion::ID, || &dispersion::FACE),
    (doubler::ID, || &doubler::FACE),
    (dualfilter::ID, || &dualfilter::FACE),
    (dynamicsprocessor::ID, || &dynamicsprocessor::FACE),
    (echofamily::ID, || &echofamily::FACE),
    (eq::ID, || &eq::FACE),
    (exciter::ID, || &exciter::FACE),
    (filterlab::ID, || &filterlab::FACE),
    (flanger::ID, || &flanger::FACE),
    (hermesfilter::ID, || &hermesfilter::FACE),
    (frequencyshifter::ID, || &frequencyshifter::FACE),
    (granularpitchshifter::ID, || &granularpitchshifter::FACE),
    (graphiceq::ID, || &graphiceq::FACE),
    (harmonicgen::ID, || &harmonicgen::FACE),
    (isolator::ID, || &isolator::FACE),
    (lomm::ID, || &lomm::FACE),
    (maletomp::ID, || &maletomp::FACE),
    (multitapecho::ID, || &multitapecho::FACE),
    (noisegate::ID, || &noisegate::FACE),
    (oscilloscope::ID, || &oscilloscope::FACE),
    (peaklimiter::ID, || &peaklimiter::FACE),
    (phaser::ID, || &phaser::FACE),
    (polish::ID, || &polish::FACE),
    (platereverb::ID, || &platereverb::FACE),
    (restoration::ID, || &restoration::FACE),
    (reverbsc::ID, || &reverbsc::FACE),
    (roomreverbs::ID, || &roomreverbs::FACE),
    (scatterdelay::ID, || &scatterdelay::FACE),
    (scdynamics::ID, || &scdynamics::FACE),
    (slewdistortion::ID, || &slewdistortion::FACE),
    (spectrumanalyzer::ID, || &spectrumanalyzer::FACE),
    (springreverb::ID, || &springreverb::FACE),
    (stereoenhancer::ID, || &stereoenhancer::FACE),
    (stereomatrix::ID, || &stereomatrix::FACE),
    (suboctave::ID, || &suboctave::FACE),
    (tapeecho::ID, || &tapeecho::FACE),
    (tremolo::ID, || &tremolo::FACE),
    (ts9pedal::ID, || &ts9pedal::FACE),
    (valvewarmth::ID, || &valvewarmth::FACE),
    (vinyllofi::ID, || &vinyllofi::FACE),
    (vectorscope::ID, || &vectorscope::FACE),
    (vibratodoppler::ID, || &vibratodoppler::FACE),
    (wavefolder::ID, || &wavefolder::FACE),
    (waveshaper::ID, || &waveshaper::FACE),
];

pub fn face(plugin: &str) -> Option<&'static PanelSpec> {
    FACES.iter().find(|(id, _)| *id == plugin).map(|(_, f)| f()).or_else(|| super::calf::calf_face(plugin))
}
