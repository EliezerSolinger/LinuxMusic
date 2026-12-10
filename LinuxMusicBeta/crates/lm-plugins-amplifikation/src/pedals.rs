//! Three pedals from the Amplifikation Lite model: Kuassa Clean, Kuassa Rhythm and Kuassa Lead. Each is the amp of
//! [`crate`] fixed on one channel (the same measured model, the same knobs and ranges, the same cabinet), as its own
//! plugin; the amp itself, with its channel switch, stays as it is.
//!
//! State, version 1, per pedal: the parameters `input` (0.2), `gain`, `bass`, `middle`, `treble`, `presence`, `volume`
//! (0.5 each), 0 to 1, and the fields `cabinet` (`int`, `off`, `ext`) and `ir`, as in the amp. Ids: `kuassa-clean`,
//! `kuassa-rhythm`, `kuassa-lead`.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, Ports, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Value};

use crate::{CABINETS, build_channel};

macro_rules! pedal {
    ($descriptor:ident, $id:literal, $name:literal, $node:literal, $channel:literal, $schemas:ident, $build:ident) => {
        pub static $descriptor: Descriptor = Descriptor {
            id: $id,
            name: $name,
            kind: PluginKind::Effect,
            schemas: $schemas,
            ports,
            velocity: Velocity::Ignored,
            display: None,
            build: $build,
            tests: TestHints::new(),
        };

        fn $schemas() -> Vec<NodeSchema> {
            vec![schema($node)]
        }

        fn $build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
            build_channel(state, cx, Some($channel))
        }
    };
}

pedal!(CLEAN, "kuassa-clean", "plugin.kuassa-clean.name", "plugin:kuassa-clean", 0, clean_schemas, clean_build);
pedal!(RHYTHM, "kuassa-rhythm", "plugin.kuassa-rhythm.name", "plugin:kuassa-rhythm", 1, rhythm_schemas, rhythm_build);
pedal!(LEAD, "kuassa-lead", "plugin.kuassa-lead.name", "plugin:kuassa-lead", 2, lead_schemas, lead_build);

/// The three pedals
pub static PEDALS: &[&Descriptor] = &[&CLEAN, &RHYTHM, &LEAD];

fn ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schema(node: &'static str) -> NodeSchema {
    NodeSchema::new(node, 1)
        .param(ParamSpec::new("input", 0.0, 1.0, 0.2))
        .param(ParamSpec::new("gain", 0.0, 1.0, 0.5))
        .param(ParamSpec::new("bass", 0.0, 1.0, 0.5))
        .param(ParamSpec::new("middle", 0.0, 1.0, 0.5))
        .param(ParamSpec::new("treble", 0.0, 1.0, 0.5))
        .param(ParamSpec::new("presence", 0.0, 1.0, 0.5))
        .param(ParamSpec::new("volume", 0.0, 1.0, 0.5))
        .field(FieldSpec::choice("cabinet", CABINETS, "int"))
        .field(FieldSpec::new("ir", FieldKind::Resource("audio")).nullable().default(Value::NULL))
}
