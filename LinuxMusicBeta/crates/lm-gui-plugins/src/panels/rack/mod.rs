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
pub mod bd2;
pub mod bitcrush;
pub mod bodeshifter;
pub mod capsamp;
pub mod capscab;
pub mod chorus;
pub mod chorusfamily;
pub mod compressor;
pub mod crossovereq;
pub mod ce2;
pub mod curvedynamics;
pub mod deesser;
pub mod delay;
pub mod delaylab;
pub mod detaildyn;
pub mod dispersion;
pub mod doubler;
pub mod dd3;
pub mod dualfilter;
pub mod dynacomp;
pub mod dynamicsprocessor;
pub mod dynstrip;
pub mod echofamily;
pub mod eq;
pub mod exciter;
pub mod filterbank;
pub mod filterlab;
pub mod flanger;
pub mod frequencyshifter;
pub mod gong;
pub mod granularpitchshifter;
pub mod graphiceq;
pub mod graphiceqfamily;
pub mod harmonicgen;
pub mod hermesfilter;
pub mod isolator;
pub mod juicy_compressor;
pub mod juicy_limiter;
pub mod klon;
pub mod lomm;
pub mod maletomp;
pub mod maximizer;
pub mod modulatorfamily;
pub mod multitapecho;
pub mod flangerfamily;
pub mod noisegate;
pub mod ocd;
pub mod oscilloscope;
pub mod parameqfamily;
pub mod peaklimiter;
pub mod phase90;
pub mod phaselab;
pub mod phaser;
pub mod pitchfamily;
pub mod platefamily;
pub mod polish;
pub mod platereverb;
pub mod restoration;
pub mod resonator;
pub mod reverbsc;
pub mod roomreverbs;
pub mod rotarycab;
pub mod scatterdelay;
pub mod scdynamics;
pub mod slewdistortion;
pub mod spectrumanalyzer;
pub mod springreverb;
pub mod stereoenhancer;
pub mod stereoimage;
pub mod stereomatrix;
pub mod suboctave;
pub mod tapeecho;
pub mod tremolo;
pub mod tremolopan;
pub mod ts808;
pub mod ts9pedal;
pub mod valvewarmth;
pub mod vinyllofi;
pub mod vectorscope;
pub mod vibratodoppler;
pub mod vocoder16;
pub mod wavefolder;
pub mod waveshaper;

type SpecFn = fn() -> &'static PanelSpec;

/// `plugin id → face`
pub static FACES: &[(&str, SpecFn)] = &[
    (ampandir::ID, || &ampandir::FACE),
    (amplifier::ID, || &amplifier::FACE),
    (amplifikation::ID, || &amplifikation::FACE),
    (amplifikation::LITE_ID, || &amplifikation::LITE_FACE),
    (bassbooster::ID, || &bassbooster::FACE),
    (bassdrive::ID, || &bassdrive::FACE),
    (bd2::ID, || &bd2::FACE),
    (binauralpan::ID, || &binauralpan::FACE),
    (bitcrush::ID, || &bitcrush::FACE),
    (bodeshifter::ID, || &bodeshifter::FACE),
    (capsamp::ID, || &capsamp::FACE),
    (capscab::ID, || &capscab::FACE),
    (ce2::ID, || &ce2::FACE),
    (chorus::ID, || &chorus::FACE),
    (chorusfamily::ID, || &chorusfamily::FACE),
    (compressor::ID, || &compressor::FACE),
    (crossovereq::ID, || &crossovereq::FACE),
    (curvedynamics::ID, || &curvedynamics::FACE),
    (dd3::ID, || &dd3::FACE),
    (deesser::ID, || &deesser::FACE),
    (delay::ID, || &delay::FACE),
    (delaylab::ID, || &delaylab::FACE),
    (detaildyn::ID, || &detaildyn::FACE),
    (dispersion::ID, || &dispersion::FACE),
    (doubler::ID, || &doubler::FACE),
    (dualfilter::ID, || &dualfilter::FACE),
    (dynacomp::ID, || &dynacomp::FACE),
    (dynamicsprocessor::ID, || &dynamicsprocessor::FACE),
    (dynstrip::ID, || &dynstrip::FACE),
    (echofamily::ID, || &echofamily::FACE),
    (eq::ID, || &eq::FACE),
    (exciter::ID, || &exciter::FACE),
    (filterbank::ID, || &filterbank::FACE),
    (filterlab::ID, || &filterlab::FACE),
    (flanger::ID, || &flanger::FACE),
    (hermesfilter::ID, || &hermesfilter::FACE),
    (frequencyshifter::ID, || &frequencyshifter::FACE),
    (gong::ID, || &gong::FACE),
    (granularpitchshifter::ID, || &granularpitchshifter::FACE),
    (graphiceq::ID, || &graphiceq::FACE),
    (graphiceqfamily::ID, || &graphiceqfamily::FACE),
    (harmonicgen::ID, || &harmonicgen::FACE),
    (isolator::ID, || &isolator::FACE),
    (juicy_compressor::ID, || &juicy_compressor::FACE),
    (juicy_limiter::ID, || &juicy_limiter::FACE),
    (klon::ID, || &klon::FACE),
    (lomm::ID, || &lomm::FACE),
    (maletomp::ID, || &maletomp::FACE),
    (maximizer::ID, || &maximizer::FACE),
    (modulatorfamily::ID, || &modulatorfamily::FACE),
    (multitapecho::ID, || &multitapecho::FACE),
    (flangerfamily::ID, || &flangerfamily::FACE),
    (noisegate::ID, || &noisegate::FACE),
    (ocd::ID, || &ocd::FACE),
    (oscilloscope::ID, || &oscilloscope::FACE),
    (parameqfamily::ID, || &parameqfamily::FACE),
    (peaklimiter::ID, || &peaklimiter::FACE),
    (phase90::ID, || &phase90::FACE),
    (phaselab::ID, || &phaselab::FACE),
    (phaser::ID, || &phaser::FACE),
    (pitchfamily::ID, || &pitchfamily::FACE),
    (platefamily::ID, || &platefamily::FACE),
    (polish::ID, || &polish::FACE),
    (platereverb::ID, || &platereverb::FACE),
    (restoration::ID, || &restoration::FACE),
    (resonator::ID, || &resonator::FACE),
    (reverbsc::ID, || &reverbsc::FACE),
    (roomreverbs::ID, || &roomreverbs::FACE),
    (rotarycab::ID, || &rotarycab::FACE),
    (scatterdelay::ID, || &scatterdelay::FACE),
    (scdynamics::ID, || &scdynamics::FACE),
    (slewdistortion::ID, || &slewdistortion::FACE),
    (spectrumanalyzer::ID, || &spectrumanalyzer::FACE),
    (springreverb::ID, || &springreverb::FACE),
    (stereoenhancer::ID, || &stereoenhancer::FACE),
    (stereoimage::ID, || &stereoimage::FACE),
    (stereomatrix::ID, || &stereomatrix::FACE),
    (suboctave::ID, || &suboctave::FACE),
    (tapeecho::ID, || &tapeecho::FACE),
    (tremolo::ID, || &tremolo::FACE),
    (tremolopan::ID, || &tremolopan::FACE),
    (ts808::ID, || &ts808::FACE),
    (ts9pedal::ID, || &ts9pedal::FACE),
    (valvewarmth::ID, || &valvewarmth::FACE),
    (vinyllofi::ID, || &vinyllofi::FACE),
    (vectorscope::ID, || &vectorscope::FACE),
    (vibratodoppler::ID, || &vibratodoppler::FACE),
    (vocoder16::ID, || &vocoder16::FACE),
    (wavefolder::ID, || &wavefolder::FACE),
    (waveshaper::ID, || &waveshaper::FACE),
];

pub fn face(plugin: &str) -> Option<&'static PanelSpec> {
    FACES.iter().find(|(id, _)| *id == plugin).map(|(_, f)| f()).or_else(|| super::calf::calf_face(plugin))
}
