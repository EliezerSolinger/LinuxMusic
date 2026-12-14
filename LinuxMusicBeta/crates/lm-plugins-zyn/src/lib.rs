//! **zyn**: the additive, subtractive and PAD synthesizer (docs/zyn-port-plan.md, docs/zyn-architecture.md), on
//! [`lm_zyn`]. One instrument with up to 16 kit items, each with an ADD (8 voices with unison and FM), a SUB and a
//! PAD engine, three insert effects, eight macros, and the framework's instrument functions (pitch and bend, poly,
//! mono and legato, glide).
//!
//! # State (schema `plugin:zyn`)
//!
//! * **Parameters** (automatable, glided by the host): `volume` and `pan` of the part (0..127, the original's
//!   96 and 64), `macro_1`..`macro_8` (0..1, 0.5 is the patch as authored), and the live performance values
//!   `filter_cutoff` (octaves), `filter_q` (a multiplier of every filter's Q), `bandwidth`, `fm_amount` and `modwheel`
//!   (multipliers); then the instrument functions' (pitch, bend range, glide, the sound shaping).
//! * **Fields**: `name`, `kit_mode` (`off`, `multi`, `single`), `velocity_sense` and `velocity_offset` (the part's),
//!   `items` (the kit, up to 16 nodes of [`tree::T_ITEM`], each with `add`, `sub` and `pad` engines or null),
//!   `effects` (three nodes of [`tree::T_EFFECT`]), `macros` (each a name and a list of targets: a path such as
//!   `items.0.add.global.filter.freq`, a range and a curve) and `voiceMode` (poly, mono, legato) from the instrument
//!   functions. Every number keeps the original's 0..127 meaning; see [`tree`].
//!
//! # Building and changing
//!
//! A build (`lm_zyn::Built::build`: the wave tables of every key, the PAD banks) runs in the host's build operation,
//! off the audio thread, with the old sound playing until it is ready. A change of a field is a rebuild adopted by
//! the framework (the sounding notes crossfade); a change of the effects crossfades the chains (see [`processor`]).
//! A macro or a live parameter only moves values in the built patch.

#![forbid(unsafe_code)]

pub mod processor;
pub mod synth;
pub mod tree;

use lm_base::{Error, Result};
use lm_plugin::instrument::{Instrument, add_instrument_functions};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, TuningProbe, Velocity};
use lm_render::Processor;
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Value};
use lm_zyn::Rng;
use lm_zyn::fx::EffectParams;
use lm_zyn::kit::Built;
use lm_zyn::params::{Instrument as Patch, KitItem};
use lm_zyn::xiz::Customs;

use processor::ZynProcessor;
use synth::{MacroRt, Target, ZynSynth, p, release_bound_ms};
use tree::{
    CURVES, KIT_MODES, T_EFFECT, T_ITEM, T_MACRO, nested_schemas, path_get, take_effect, take_item,
};

pub const ID: &str = "zyn";
pub const VOICES: usize = 32;
/// The most memory one PAD may take, bytes (a quality that asks for more is lowered until it fits)
pub const PAD_BUDGET: usize = 96 << 20;

const MACRO_KEYS: [&str; 8] = ["macro_1", "macro_2", "macro_3", "macro_4", "macro_5", "macro_6", "macro_7", "macro_8"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.zyn.name",
    kind: PluginKind::Instrument,
    schemas,
    ports: stereo_out,
    velocity: Velocity::Timbre,
    display: None,
    build,
    tests: TestHints {
        tuning: Some(TuningProbe { state: probe_state, key: 57, hz: 220.0 }),
        voices: VOICES,
        ..TestHints::new()
    },
};

/// The default sound is a sine: its pitch is the probe
fn probe_state() -> Value {
    Value::empty_object()
}

fn stereo_out(_: &Value) -> lm_plugin::Ports {
    lm_plugin::Ports { outputs: vec![lm_plugin::Port::new("main", 2)], sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut root = NodeSchema::new("plugin:zyn", 1)
        .field(FieldSpec::text("name", ""))
        .field(FieldSpec::choice("kit_mode", &KIT_MODES, "off"))
        .field(FieldSpec::int("velocity_sense", 0, 127, 64))
        .field(FieldSpec::int("velocity_offset", 0, 127, 64))
        .field(
            FieldSpec::new("items", FieldKind::List(Box::new(FieldKind::Object(T_ITEM))))
                .default(Value::list([tree::default_item_value()])),
        )
        .field(
            FieldSpec::new("effects", FieldKind::List(Box::new(FieldKind::Object(T_EFFECT))))
                .default(Value::list((0..3).map(|_| tree::default_effect_value()))),
        )
        .field(FieldSpec::new("macros", FieldKind::List(Box::new(FieldKind::Object(T_MACRO)))).default(Value::list([])))
        .param(ParamSpec::new("volume", 0.0, 127.0, 96.0))
        .param(ParamSpec::new("pan", 0.0, 127.0, 64.0));
    for k in MACRO_KEYS {
        root = root.param(ParamSpec::new(k, 0.0, 1.0, 0.5));
    }
    root = root
        .param(ParamSpec::new("filter_cutoff", -4.0, 4.0, 0.0).unit("oct"))
        .param(ParamSpec::new("filter_q", 0.25, 4.0, 1.0))
        .param(ParamSpec::new("bandwidth", 0.0, 2.0, 1.0))
        .param(ParamSpec::new("fm_amount", 0.0, 2.0, 1.0))
        .param(ParamSpec::new("modwheel", 0.0, 2.0, 1.0));
    let mut all = vec![add_instrument_functions(root)];
    all.extend(nested_schemas());
    all
}

/// Lowers the PAD qualities until each bank fits the budget (a bank of 64 samples of 2^20 points is 256 MB)
fn clamp_pads(items: &mut [KitItem]) {
    for it in items {
        if let Some(pad) = it.pad.as_mut() {
            while pad.quality.samplesize > 0 && lm_zyn::pad::PadBank::sample_count(pad) * lm_zyn::pad::PadBank::sample_size(pad) * 4 > PAD_BUDGET {
                pad.quality.samplesize -= 1;
            }
        }
    }
}

fn read_macros(s: &StateView<'_>, built: &mut Built) -> Vec<MacroRt> {
    use tree::{BuiltItemsRoot, path_steps};
    let mut out = Vec::new();
    let Some(list) = s.value().get("macros") else { return out };
    for m in list.items().take(8) {
        let mut rt = MacroRt::default();
        for t in m.get("targets").into_iter().flat_map(Value::items).take(16) {
            let Some(path) = t.get("path").and_then(Value::as_text) else { continue };
            let from = t.get("from").and_then(Value::as_real).unwrap_or(0.0);
            let to = t.get("to").and_then(Value::as_real).unwrap_or(127.0);
            let curve = t.get("curve").and_then(Value::as_text).and_then(|c| CURVES.iter().position(|k| *k == c)).unwrap_or(0) as u8;
            let parts: Vec<String> = path_steps(path).into_iter().map(String::from).collect();
            if parts.len() > 16 {
                continue;
            }
            let mut root = BuiltItemsRoot(&mut built.items);
            if let Some(base) = path_get(&mut root, path) {
                rt.targets.push(Target { parts, from, to, curve, base });
            }
        }
        out.push(rt);
    }
    out
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let kit_mode = s.choice("kit_mode", |k| KIT_MODES.iter().position(|m| *m == k))? as u8;
    let velocity_sense = s.int("velocity_sense")? as u8;
    let velocity_offset = s.int("velocity_offset")? as u8;
    let name = s.text("name")?.to_string();
    // the kit: each item built with its own custom base functions
    let rate = cx.spec.sample_rate as f32;
    let mut patch = Patch { name, kit_mode, items: Vec::new() };
    let mut per_item: Vec<Customs> = Vec::new();
    for item in state.get("items").into_iter().flat_map(Value::items).take(16) {
        let mut c = Customs::default();
        patch.items.push(take_item(item, &mut c));
        per_item.push(c);
    }
    clamp_pads(&mut patch.items);
    let key_hz = Built::equal_temperament();
    let mut built = Built { sample_rate: rate, instrument: patch.clone(), items: Vec::new() };
    let mut rng = Rng::new(0x2f9a_71c5);
    for (item, customs) in patch.items.iter().zip(&per_item) {
        let single = Patch { name: String::new(), kit_mode: 1, items: vec![item.clone()] };
        let mut one = Built::build(&single, customs, rate, rng.next_u32(), &key_hz, &mut |_, _| {});
        built.items.push(one.items.remove(0));
    }
    let macros = read_macros(&s, &mut built);
    let lowest = patch.items.iter().map(|i| if kit_mode == 0 { 0 } else { i.min_key }).min().unwrap_or(0);
    let release = release_bound_ms(&patch.items, key_hz[lowest as usize]);
    let synth = ZynSynth::new(built, velocity_sense, velocity_offset, macros, release);
    let mut effects: Vec<EffectParams> =
        state.get("effects").into_iter().flat_map(Value::items).take(3).map(take_effect).collect();
    effects.resize(3, EffectParams::default());
    let params = &DESCRIPTOR.schema().params;
    let inner = Instrument::new(synth, &s, params, &cx.spec, cx.resources, VOICES)?;
    let seed = 0x7a79_6e00;
    let _ = Error::new("plugin.zyn.unused");
    Ok(Box::new(ZynProcessor::new(inner, effects, cx.spec.sample_rate, cx.spec.max_block, seed)))
}

#[allow(dead_code)]
fn _kinds() {
    let _ = p::COUNT;
}
