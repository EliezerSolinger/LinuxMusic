//! Neve 1084 channel amplifier: the 1073's engine with the 1084's switch points (see [`crate::neve1073`] for the state):
//! the high shelf at 10, 12 or 16 kHz (`highFrequency`), the mid peak's ±12 or ±18 dB range (`midRange`) and high Q
//! (`midQ`), the high-pass at 45, 70, 160 or 360 Hz and the low-pass of 18 dB per octave (`lowPass`).

use lm_base::Result;
use lm_dsp::analog::neve1073::Model;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, Scale, Value};

use crate::neve1073::{Param, build_model, no_ports, schema};

pub const ID: &str = "neve1084";

/// The 1073's parameters and the 1084's own
pub(crate) const PARAMS: [Param; 17] = {
    let base = crate::neve1073::PARAMS;
    [
        base[0],
        base[1],
        base[2],
        base[3],
        base[4],
        base[5],
        base[6],
        base[7],
        base[8],
        base[9],
        base[10],
        base[11],
        base[12],
        ("highFrequency", 0.0, 2.0, 1.0, Scale::Stepped),
        ("midRange", 0.0, 1.0, 0.0, Scale::Stepped),
        ("midQ", 0.0, 1.0, 0.0, Scale::Stepped),
        ("lowPass", 0.0, 5.0, 0.0, Scale::Stepped),
    ]
};

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.neve1084.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    schema("plugin:neve1084", &PARAMS)
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    build_model(Model::N1084, &PARAMS, state, cx)
}
