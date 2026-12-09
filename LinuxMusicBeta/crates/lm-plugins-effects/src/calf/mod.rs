//! The Calf Studio Gear effects, ported from the C++ (`legado/plugins/LadspaEffect/calf/veal/src`, LGPL-2.1-or-later,
//! Copyright (C) Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and the other Calf authors; see
//! `legado/plugins/LadspaEffect/calf/veal/AUTHORS`). Each unit is its own module, proven against the original by an
//! A/B test (`tests/calf_<unit>.rs`, references made with `tools/ladspa-ab`), and has a rack face of the Calf family
//! (`lm-gui-plugins/src/panels/rack/calf_<unit>.rs`). The port is a derived work of the LGPL code, distributed under
//! the program's GPL-2.0-or-later as the LGPL allows.

pub mod compressor;
pub mod deesser;
pub mod envelope_filter;
pub mod equalizer;
pub mod equalizer8;
pub mod flanger;
pub mod gate;
pub mod limiter;
pub mod multi_chorus;
pub mod primitives;
pub mod pulsator;
pub mod multiband_compressor;
pub mod phaser;
pub mod reverb;
pub mod ring_modulator;
pub mod rotary_speaker;
pub mod saturator;
pub mod tape_simulator;
pub mod transient_designer;
pub mod vintage_delay;
