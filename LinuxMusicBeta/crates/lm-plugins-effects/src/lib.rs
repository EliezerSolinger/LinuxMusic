//! The legacy program's effect plugins (F-EFX), each on its effect ported to `lm-dsp` with its A/B: one module and
//! one `static Descriptor` per effect, the shared processor in [`effect`].
//!
//! Every effect gives the wet signal only: the dry/wet mix is the host's (as in the legacy program). The parameter
//! keys are the legacy knobs' names in camelCase, with their ranges, defaults and units; a legacy switch is a stepped
//! parameter of 0 to 1, a legacy list of named options a `Choice` field (U30).

#![forbid(unsafe_code)]

pub mod effect;

pub mod amplifier;
pub mod bass_booster;
pub mod bass_drive;
pub mod binaural_pan;
pub mod bitcrush;
pub mod bode_shifter;
pub mod caps_amp;
pub mod caps_cab;
pub mod calf;
pub mod chorus;
pub mod chorus_family;
pub mod compressor;
pub mod crossover_eq;
pub mod curve_dynamics;
pub mod deesser;
pub mod delay;
pub mod delay_lab;
pub mod detail_dyn;
pub mod dispersion;
pub mod doubler;
pub mod dual_filter;
pub mod dyn_strip;
pub mod dynamics_processor;
pub mod echo_family;
pub mod eq;
pub mod exciter;
pub mod filter_bank;
pub mod filter_lab;
pub mod flanger;
pub mod flanger_family;
pub mod frequency_shifter;
pub mod gong;
pub mod graphic_eq;
pub mod graphic_eq_family;
pub mod granular_pitch_shifter;
pub mod harmonic_gen;
pub mod hermes_filter;
pub mod isolator;
pub mod juicy_compressor;
pub mod juicy_core;
pub mod juicy_limiter;
pub mod lomm;
pub mod maletomp;
pub mod low_latency;
pub mod maximizer;
pub mod modulator_family;
pub mod multitap_echo;
pub mod noise_gate;
pub mod oscilloscope;
pub mod param_eq_family;
pub mod peak_limiter;
pub mod polish;
pub mod phase_lab;
pub mod phaser;
#[doc(hidden)]
pub mod phaser_old; // TEMP-NEVE
#[doc(hidden)]
pub mod bass_drive_old; // TEMP-NEVE
pub mod pitch_family;
pub mod plate_family;
pub mod plate_reverb;
pub mod restoration;
pub mod resonator;
pub mod reverb_sc;
pub mod rotary_cab;
pub mod room_reverbs;
pub mod sc_dynamics;
pub mod scatter_delay;
pub mod slew_distortion;
pub mod spectrum_analyzer;
pub mod spring_reverb;
pub mod stereo_enhancer;
pub mod stereo_image;
pub mod stereo_matrix;
pub mod sub_octave;
pub mod tape_echo;
pub mod tremolo;
pub mod tremolo_pan;
pub mod valve_warmth;
pub mod vinyl_lofi;
pub mod vectorscope;
pub mod vibrato_doppler;
pub mod vocoder16;
pub mod wave_folder;
pub mod wave_shaper;

use lm_plugin::Descriptor;

/// Every effect of this crate, for the registry
pub static ALL: &[&Descriptor] = &[
    &amplifier::DESCRIPTOR,
    &bass_booster::DESCRIPTOR,
    &bass_drive::DESCRIPTOR,
    &binaural_pan::DESCRIPTOR,
    &bitcrush::DESCRIPTOR,
    &bode_shifter::DESCRIPTOR,
    &caps_amp::DESCRIPTOR,
    &caps_cab::DESCRIPTOR,
    &chorus::DESCRIPTOR,
    &chorus_family::DESCRIPTOR,
    &compressor::DESCRIPTOR,
    &crossover_eq::DESCRIPTOR,
    &curve_dynamics::DESCRIPTOR,
    &calf::analyzer::DESCRIPTOR,
    &calf::bass_enhancer::DESCRIPTOR,
    &calf::compensation_delay::DESCRIPTOR,
    &calf::compressor::DESCRIPTOR,
    &calf::crusher::DESCRIPTOR,
    &calf::deesser::DESCRIPTOR,
    &calf::emphasis::DESCRIPTOR,
    &calf::envelope_filter::DESCRIPTOR,
    &calf::equalizer5::DESCRIPTOR,
    &calf::equalizer8::DESCRIPTOR,
    &calf::equalizer12::DESCRIPTOR,
    &calf::equalizer30::DESCRIPTOR,
    &calf::exciter::DESCRIPTOR,
    &calf::filter::DESCRIPTOR,
    &calf::filterclavier::DESCRIPTOR,
    &calf::flanger::DESCRIPTOR,
    &calf::gate::DESCRIPTOR,
    &calf::haas_enhancer::DESCRIPTOR,
    &calf::limiter::DESCRIPTOR,
    &calf::mono_compressor::DESCRIPTOR,
    &calf::mono_input::DESCRIPTOR,
    &calf::multi_chorus::DESCRIPTOR,
    &calf::multiband_compressor::DESCRIPTOR,
    &calf::multiband_enhancer::DESCRIPTOR,
    &calf::multiband_gate::DESCRIPTOR,
    &calf::multiband_limiter::DESCRIPTOR,
    &calf::multi_spread::DESCRIPTOR,
    &calf::phaser::DESCRIPTOR,
    &calf::psy_clipper::DESCRIPTOR,
    &calf::pulsator::DESCRIPTOR,
    &calf::reverb::DESCRIPTOR,
    &calf::reverse_delay::DESCRIPTOR,
    &calf::ring_modulator::DESCRIPTOR,
    &calf::rotary_speaker::DESCRIPTOR,
    &calf::saturator::DESCRIPTOR,
    &calf::sidechain_compressor::DESCRIPTOR,
    &calf::sidechain_gate::DESCRIPTOR,
    &calf::sidechain_limiter::DESCRIPTOR,
    &calf::stereo_tools::DESCRIPTOR,
    &calf::tape_simulator::DESCRIPTOR,
    &calf::transient_designer::DESCRIPTOR,
    &calf::vintage_delay::DESCRIPTOR,
    &calf::vocoder::DESCRIPTOR,
    &calf::xover2band::DESCRIPTOR,
    &calf::xover3band::DESCRIPTOR,
    &calf::xover4band::DESCRIPTOR,
    &deesser::DESCRIPTOR,
    &delay::DESCRIPTOR,
    &delay_lab::DESCRIPTOR,
    &detail_dyn::DESCRIPTOR,
    &dispersion::DESCRIPTOR,
    &doubler::DESCRIPTOR,
    &dual_filter::DESCRIPTOR,
    &dyn_strip::DESCRIPTOR,
    &dynamics_processor::DESCRIPTOR,
    &echo_family::DESCRIPTOR,
    &eq::DESCRIPTOR,
    &exciter::DESCRIPTOR,
    &filter_bank::DESCRIPTOR,
    &filter_lab::DESCRIPTOR,
    &hermes_filter::DESCRIPTOR,
    &flanger::DESCRIPTOR,
    &flanger_family::DESCRIPTOR,
    &frequency_shifter::DESCRIPTOR,
    &gong::DESCRIPTOR,
    &graphic_eq::DESCRIPTOR,
    &graphic_eq_family::DESCRIPTOR,
    &granular_pitch_shifter::DESCRIPTOR,
    &harmonic_gen::DESCRIPTOR,
    &isolator::DESCRIPTOR,
    &juicy_compressor::DESCRIPTOR,
    &juicy_limiter::DESCRIPTOR,
    &lomm::DESCRIPTOR,
    &maletomp::DESCRIPTOR,
    &maximizer::DESCRIPTOR,
    &modulator_family::DESCRIPTOR,
    &multitap_echo::DESCRIPTOR,
    &noise_gate::DESCRIPTOR,
    &oscilloscope::DESCRIPTOR,
    &param_eq_family::DESCRIPTOR,
    &peak_limiter::DESCRIPTOR,
    &polish::DESCRIPTOR,
    &phase_lab::DESCRIPTOR,
    &phaser::DESCRIPTOR,
    &pitch_family::DESCRIPTOR,
    &plate_family::DESCRIPTOR,
    &plate_reverb::DESCRIPTOR,
    &restoration::DESCRIPTOR,
    &resonator::DESCRIPTOR,
    &reverb_sc::DESCRIPTOR,
    &room_reverbs::DESCRIPTOR,
    &rotary_cab::DESCRIPTOR,
    &sc_dynamics::DESCRIPTOR,
    &scatter_delay::DESCRIPTOR,
    &slew_distortion::DESCRIPTOR,
    &spectrum_analyzer::DESCRIPTOR,
    &spring_reverb::DESCRIPTOR,
    &stereo_enhancer::DESCRIPTOR,
    &stereo_image::DESCRIPTOR,
    &stereo_matrix::DESCRIPTOR,
    &sub_octave::DESCRIPTOR,
    &tape_echo::DESCRIPTOR,
    &tremolo::DESCRIPTOR,
    &tremolo_pan::DESCRIPTOR,
    &valve_warmth::DESCRIPTOR,
    &vinyl_lofi::DESCRIPTOR,
    &vectorscope::DESCRIPTOR,
    &vibrato_doppler::DESCRIPTOR,
    &vocoder16::DESCRIPTOR,
    &wave_folder::DESCRIPTOR,
    &wave_shaper::DESCRIPTOR,
];
