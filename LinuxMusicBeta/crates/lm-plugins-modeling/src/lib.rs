//! LM Modeling: the native physical-modeling instruments (docs/lm-modeling-architecture.md).
//!
//! This crate is the only one that knows both the host contract (`lm-plugin`: descriptors, schemas, ports) and the
//! framework (`lm-modeling`). [`synth::ModelSynth`] turns any [`lm_modeling::Model`] into an
//! [`lm_plugin::element_instrument::ElementSynth`], the plugin kind built from physical elements that always exist.
//!
//! For now it holds the **`modeling-test`** shell ([`DESCRIPTOR`]): a hidden instrument on two test models
//! ([`testmodel`]) that proves the whole path under the generated contract tests: a MIDI note to the model's router,
//! the element, the chain and the output; MPE bend, pressure and timbre reaching the element; a keyswitch or the CC
//! lane changing the articulation; pedals on the dampers; grouped mic outputs; allocation-free rendering.
//!
//! * fields: `model` (a choice, permanent text keys), `articulationCc` (the CC lane), `keyswitchBase` (the first
//!   keyswitch key);
//! * parameters: the general controls (strings, pickup, tone, distance, noise) and the output level, see
//!   [`synth::p`].

#![forbid(unsafe_code)]

pub mod bass;
pub mod performed;
pub mod synth;
pub mod testmodel;

use std::sync::LazyLock;

use lm_base::Result;
use lm_modeling::{Controls, Model, OutputSpec, SampleRate};
use lm_plugin::element_instrument::{ElementInstrument, ElementNote, ElementOut, ElementSynth};
use lm_plugin::{BuildContext, Descriptor, PluginKind, Port, Ports, StateView, TestHints, Velocity};
use lm_render::{Expression, NoteId, ProcessSpec, Processor};
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use synth::{ModelSynth, p};
use testmodel::{MicsModel, SineModel};

/// The plugin's id
pub const ID: &str = "modeling-test";

/// The models of the shell, permanent keys (a new model is appended)
pub static MODELS: [&str; 2] = [SineModel::KEY, MicsModel::KEY];

/// The descriptor
pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.modeling-test.name",
    kind: PluginKind::Instrument,
    schemas,
    ports,
    velocity: Velocity::Timbre,
    display: None,
    build,
    tests: TestHints {
        tuning: None,
        // a different model is another chain: the old instrument plays its tail apart (U32)
        no_adopt: &["model"],
        voices: 16,
        max_level: 1.0e3,
        tail: lm_plugin::DEFAULT_TAIL,
    },
};

static PARAMS: LazyLock<Vec<ParamSpec>> = LazyLock::new(|| {
    let v = vec![
        ParamSpec::new("strings", 0.0, 1.0, 0.25),
        ParamSpec::new("pickup", 0.0, 1.0, 0.5),
        ParamSpec::new("tone", 0.0, 1.0, 1.0),
        ParamSpec::new("distance", 0.0, 1.0, 0.3),
        ParamSpec::new("noise", 0.0, 1.0, 0.5),
        ParamSpec::new("level", -24.0, 12.0, 0.0).unit("dB"),
    ];
    debug_assert_eq!(v.len(), p::COUNT);
    v
});

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:modeling-test", 1)
        .field(FieldSpec::choice("model", &MODELS, SineModel::KEY))
        .field(FieldSpec::int("articulationCc", 0, 127, 32))
        .field(FieldSpec::int("keyswitchBase", 0, 127, 24));
    for param in PARAMS.iter() {
        s = s.param(param.clone());
    }
    vec![s]
}

/// The key of a port: the output's name, lowercase, words joined with `-`
fn port_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            key.push(c.to_ascii_lowercase());
        } else if !key.ends_with('-') && !key.is_empty() {
            key.push('-');
        }
    }
    key.trim_end_matches('-').to_owned()
}

/// The ports a model's outputs make: one port per output, named by it; "Group - Name" puts the port in the group
/// `Group` (the host makes the desk channels of a group together, with a group master), a plain name is ungrouped.
/// The first port of a single-output model is the main one
pub fn ports_of(outputs: &[OutputSpec]) -> Ports {
    let mut v = Vec::with_capacity(outputs.len());
    for (i, o) in outputs.iter().enumerate() {
        let channels = u32::from(o.channels);
        let key = if outputs.len() == 1 && i == 0 { "main".to_owned() } else { port_key(o.name) };
        v.push(match o.name.split_once(" - ") {
            Some((group, _)) => Port::grouped(&key, channels, group),
            None => Port::new(&key, channels),
        });
    }
    Ports { outputs: v, sidechains: Vec::new() }
}

fn outputs_of(model: &str) -> &'static [OutputSpec] {
    if model == MicsModel::KEY { MicsModel::OUTPUTS } else { SineModel::OUTPUTS }
}

fn ports(state: &Value) -> Ports {
    ports_of(outputs_of(state.get("model").and_then(Value::as_text).unwrap_or(SineModel::KEY)))
}

/// The synth of the shell: one variant per model (each a different compiled chain)
#[derive(Debug)]
pub enum TestSynth {
    /// "test-sine"
    Sine(ModelSynth<SineModel>),
    /// "test-mics"
    Mics(ModelSynth<MicsModel>),
}

macro_rules! each {
    ($s:expr, $m:ident => $e:expr) => {
        match $s {
            TestSynth::Sine($m) => $e,
            TestSynth::Mics($m) => $e,
        }
    };
}

impl ElementSynth for TestSynth {
    const PARAMS: usize = p::COUNT;
    fn set_param(&mut self, i: usize, v: f32) {
        each!(self, m => m.set_param(i, v))
    }
    fn note_on(&mut self, n: &ElementNote) -> bool {
        each!(self, m => m.note_on(n))
    }
    fn note_off(&mut self, id: NoteId, v: f32) {
        each!(self, m => m.note_off(id, v))
    }
    fn expression(&mut self, id: NoteId, e: Expression, v: f32, ramp: u32) {
        each!(self, m => m.expression(id, e, v, ramp))
    }
    fn midi(&mut self, b: [u8; 3]) {
        each!(self, m => m.midi(b))
    }
    fn release_all(&mut self) {
        each!(self, m => m.release_all())
    }
    fn sound_off(&mut self) {
        each!(self, m => m.sound_off())
    }
    fn render(&mut self, out: &mut ElementOut<'_, '_>) {
        each!(self, m => m.render(out))
    }
    fn can_adopt(&self, old: &Self) -> bool {
        match (self, old) {
            (TestSynth::Sine(a), TestSynth::Sine(b)) => a.can_adopt(b),
            (TestSynth::Mics(a), TestSynth::Mics(b)) => a.can_adopt(b),
            _ => false,
        }
    }
    fn adopt(&mut self, old: &mut Self) {
        match (self, old) {
            (TestSynth::Sine(a), TestSynth::Sine(b)) => a.adopt(b),
            (TestSynth::Mics(a), TestSynth::Mics(b)) => a.adopt(b),
            _ => {}
        }
    }
}

/// The processor of a complete state (also for tests, which need the concrete type)
pub fn build_instrument(state: &Value, spec: &ProcessSpec) -> Result<ElementInstrument<TestSynth>> {
    let s = StateView::new(state);
    let model = s.choice("model", |k| MODELS.iter().position(|m| *m == k))?;
    let cc = s.int("articulationCc")? as u8;
    let base = s.int("keyswitchBase")? as u8;
    let controls = Controls {
        strings: s.param_f32("strings")?,
        pickup: s.param_f32("pickup")?,
        tone: s.param_f32("tone")?,
        distance: s.param_f32("distance")?,
        noise: s.param_f32("noise")?,
    };
    let rate = SampleRate::new(spec.sample_rate as f32);
    let synth = match model {
        0 => TestSynth::Sine(ModelSynth::new(rate, controls, base, cc)),
        _ => TestSynth::Mics(ModelSynth::new(rate, controls, base, cc)),
    };
    ElementInstrument::new(synth, &s, &PARAMS, spec)
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    Ok(Box::new(build_instrument(state, &cx.spec)?))
}
