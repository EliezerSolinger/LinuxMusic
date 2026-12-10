//! The Calf Studio Gear effects, ported from the C++ (`legado/plugins/LadspaEffect/calf/veal/src`, LGPL-2.1-or-later,
//! Copyright (C) Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and the other Calf authors; see
//! `legado/plugins/LadspaEffect/calf/veal/AUTHORS`). Each unit is its own module, proven against the original by an
//! A/B test (`tests/calf_<unit>.rs`, references made with `tools/ladspa-ab`), and has a rack face of the Calf family
//! (`lm-gui-plugins/src/panels/rack/calf_<unit>.rs`). The port is a derived work of the LGPL code, distributed under
//! the program's GPL-2.0-or-later as the LGPL allows.

pub mod analyzer;
pub mod bass_enhancer;
pub mod compensation_delay;
pub mod compressor;
pub mod crusher;
pub mod deesser;
pub mod emphasis;
pub mod envelope_filter;
pub mod equalizer;
pub mod equalizer5;
pub mod equalizer12;
pub mod equalizer30;
pub mod equalizer8;
pub mod exciter;
pub mod filter;
pub mod filterclavier;
pub mod flanger;
pub mod gate;
pub mod haas_enhancer;
pub mod limiter;
pub mod mono_compressor;
pub mod mono_input;
pub mod multi_chorus;
pub mod primitives;
pub mod psy_clipper;
pub mod pulsator;
pub mod multiband_compressor;
pub mod multiband_enhancer;
pub mod multiband_gate;
pub mod multiband_limiter;
pub mod multi_spread;
pub mod phaser;
pub mod reverb;
pub mod reverse_delay;
pub mod ring_modulator;
pub mod rotary_speaker;
pub mod saturator;
pub mod sidechain_compressor;
pub mod sidechain_filters;
pub mod sidechain_gate;
pub mod sidechain_limiter;
pub mod stereo_tools;
pub mod tape_simulator;
pub mod transient_designer;
pub mod vintage_delay;
pub mod vocoder;
pub mod xover;
pub mod xover2band;
pub mod xover3band;
pub mod xover4band;
