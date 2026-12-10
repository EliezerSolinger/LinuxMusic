//! Calf X-Over 4 Band: the crossover of `xover.rs` at 4 bands. The bands are the effect's extra outputs (`band1`..`band4`),
//! its main output the sum of them; see `xover.rs` for the algorithm, the parameters and the live frame.
//! Calf's copyright line (`modules_filter.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald
//! Johansen and others.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_plugin::{Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_state::NodeSchema;

use crate::calf::xover::{self, frame_bytes};
use crate::effect::split_ports;

pub const ID: &str = "calf-xover4band";
const BANDS: usize = 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-xover4band.name",
    kind: PluginKind::Effect,
    schemas,
    ports: split_ports::<BANDS>,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: frame_bytes(BANDS) }),
    build: xover::build::<BANDS>,
    // the input gain and a band's gain (36 dB each), the bands summed on the main output, and the filters' transients when
    // a transition moves at every sample (the contract sweeps every parameter at random): the original does the same
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    xover::schema("plugin:calf-xover4band", &[50.0, 500.0, 5000.0])
}
