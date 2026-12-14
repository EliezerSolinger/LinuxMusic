//! API 550A (`lm_dsp::analog::api550`, the shared body in `api550_plugin`): three bands (low, mid, high), seven frequencies each, the low and high peak or shelf, a band-pass switch; gains in the panel's steps
//! (0, 2, 4, 6, 9, 12 dB, boost or cut) and IN. State version 2 (version 1 had five frequencies a band: `api550_plugin::upgrade_a_1` maps them): the panel's controls (`lowFrequency` ... `in`), fields
//! `unit` (the instance's unit, drawn when it is inserted) and `reference` (the reference unit instead; off).

use lm_base::Result;
use lm_dsp::analog::api550::Model;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, Value};

use crate::api550_plugin;

pub const ID: &str = "api550a";

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.api550a.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints { no_adopt: &["unit", "reference"], ..TestHints::new() },
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    api550_plugin::schemas(Model::A, "plugin:api550a")
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    api550_plugin::build(Model::A, state, cx)
}
