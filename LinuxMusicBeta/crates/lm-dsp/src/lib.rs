//! LinuxMusic's DSP: the algorithms alone, with no knowledge of the project, the threads or the interface
//! (interfaces.md, Parte 3, and the user's decision of 19/11 that the analog desk's rack is ported).
//!
//! The rules every algorithm here follows:
//! - **preparing apart from processing:** `new()` (or `prepare`) allocates and works out what is costly; processing
//!   never allocates, locks or waits;
//! - **deterministic:** the math is the pure `libm` crate, never the system's (V2; `clippy.toml` forbids the
//!   standard float functions), and phases and time counters are `f64` or integers (U35);
//! - **no `unsafe`** (the workspace forbids it);
//! - **ported from the legacy program with an A/B test** against it (U34: see `tests/ab.rs` and `ab/`).
//!
//! The analog desk's rack, from the legacy program:
//! - [`filters`]: biquads matched to their analog prototypes, and the desk's 4-band EQ;
//! - [`tolerance`]: each channel's component tolerances, and the output transformer;
//! - [`tube`], [`gain_stage`]: the op-amps and the tubes of the gain stage, oversampled ([`oversampling`]);
//! - [`dynamics`]: the compressors of nine units, and the gate;
//! - [`mono_bass`], [`channel_strip`]: the channel's whole strip;
//! - [`master`]: the master section.
//!
//! The instruments' sources and shaping:
//! - [`basic_filters`]: the general filters (every instrument's filter, the DualFilter's);
//! - [`instrument`]: what every legacy instrument's notes get (the fade-in, the release fade);
//! - [`band_limited_wave`]: the legacy band-limited saw, square, triangle and Moog tables;
//! - [`lb302`]: the LB302;
//! - [`kicker`]: the Kicker's swept sine;
//! - [`bit_invader`]: the BitInvader's voice;
//! - [`drum_machines`]: the Drum Machines' voices;
//! - [`drumsynth`]: DrumSynth, the .ds percussion synthesizer;
//! - [`drawn_wave`]: a drawn wave's band-limited tables (the BitInvader's, the Watsyn's);
//! - [`envelope`], [`sound_shaping`]: every instrument's envelopes and LFOs, and its filter;
//! - [`monstro`]: the Monstro;
//! - [`nes`]: the Nescaline;
//! - [`organic`]: the Organic's voice;
//! - [`oscillator`]: the legacy program's oscillator (the TripleOscillator's), with its band-limited tables;
//! - [`vibed`]: the Vibed's plucked strings;
//! - [`sfxr`]: the sfxr;
//! - [`watsyn`]: the Watsyn;
//! - [`xpressive`]: the Xpressive (notes from mathematical expressions, on `lm-expr`);
//! - [`patman`]: the PatMan (Gravis Ultrasound patches);
//! - [`slicert`]: the SlicerT's slices;
//! - [`sample_player`]: playing a sample (the AudioFileProcessor's and the sample clips').
//!
//! - [`fft`]: the real FFT (the convolver's and the Spectrum Analyzer's), and the analyzer's windows.
//!
//! The effects of the validation plugins:
//! - [`compressor`]: the Compressor;
//! - [`delay`]: the Delay;
//! - [`distortion_effects`]: the Dispersion, the Wave Shaper and the Bitcrush;
//! - [`dynamics_processor`]: the Dynamics Processor;
//! - [`eq`]: the Eq;
//! - [`frequency_shifter`]: the Frequency Shifter;
//! - [`filter_effects`]: the Dual Filter and the Crossover EQ;
//! - [`modulation_effects`]: the Multitap Echo and the Flanger;
//! - [`granular_pitch_shifter`]: the Granular Pitch Shifter;
//! - [`lomm`]: the LOMM (multiband upward and downward compressor);
//! - [`slew_distortion`]: the Slew Distortion;
//! - [`small_effects`]: the Amplifier, the Stereo Matrix, the Stereo Enhancer and the Bass Booster;
//! - [`reverb_sc`]: the ReverbSC (Csound's reverbsc).

// The ports keep the legacy program's index loops and its literal constants, so that a reader can set the two side by
// side line by line (the A/B is against that code)
#![allow(clippy::needless_range_loop, clippy::excessive_precision)]

pub mod analog;
pub mod band_limited_wave;
pub mod basic_filters;
pub mod bit_invader;
pub mod channel_strip;
pub mod character;
pub mod circuit;
pub mod compressor;
pub mod delay;
pub mod distortion_effects;
pub mod drawn_wave;
pub mod drum_machines;
pub mod drumsynth;
pub mod dynamics;
pub mod dynamics_processor;
pub mod strip_units;
pub mod strip_units_fit;
pub mod strip_units_fit_plugged;
pub mod envelope;
pub mod eq;
pub mod fft;
pub mod fractional_delay;
pub mod filter_effects;
pub mod filters;
pub mod frequency_shifter;
pub mod gain_stage;
pub mod granular_pitch_shifter;
pub mod instrument;
pub mod kicker;
pub mod lb302;
pub mod lomm;
pub mod loudness;
pub mod master;
pub mod math;
pub mod modulation_effects;
pub mod mono_bass;
pub mod monstro;
pub mod nes;
pub mod noise;
pub mod organic;
pub mod oscillator;
pub mod oversampling;
pub mod patman;
pub mod rbj;
pub mod reverb_sc;
pub mod sample_player;
pub mod sfxr;
pub mod slew_distortion;
pub mod slicert;
pub mod small_effects;
pub mod sound_shaping;
pub mod stereo_module;
pub mod spectrum;
pub mod ssl_eq;
pub mod tolerance;
pub mod tube;
pub mod vca;
pub mod vibed;
pub mod watsyn;
pub mod xpressive;
