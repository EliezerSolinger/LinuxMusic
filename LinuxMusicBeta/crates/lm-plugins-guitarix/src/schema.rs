//! Each unit's plan: its schema made from what it registers, and how its parameters, fields and outputs map to the
//! unit's (made once per unit, the first time it is asked for, and kept for the program's life: the keys are
//! `&'static str`s of the schema).

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use lm_plugin::Ports;
use lm_base::Result;
use lm_state::{FieldSpec, NodeSchema, PARAMS_KEY, ParamSpec, Scale, Value};
use lm_sys_guitarix::{ParamDesc, UnitDesc, VarType};

/// The plugin window's live frame: the unit's outputs (its meters), in the order of [`outputs`], as little-endian
/// `f32`s, the rest zeros (the most a unit has is 11: the graphic EQ's bands)
pub const DISPLAY_BYTES: usize = 64;

/// A selector: a `Choice` field, its keys the values' Guitarix ids, each key the unit's value at its place
#[derive(Debug)]
pub struct Choice {
    pub key: &'static str,
    /// Its parameter in the unit ([`UnitDesc::params`])
    pub desc: usize,
    pub keys: &'static [&'static str],
    /// The unit's value for each key
    pub values: Vec<f32>,
    pub default: &'static str,
}

/// How a unit's state maps onto it
#[derive(Debug)]
pub struct Plan {
    pub unit: &'static UnitDesc,
    pub id: &'static str,
    pub type_name: &'static str,
    /// The schema's parameters, in order (an event's index is a place here)
    pub params: Vec<ParamSpec>,
    /// Each parameter's place in the unit's
    pub param_desc: Vec<usize>,
    pub choices: Vec<Choice>,
    /// The outputs' places in the unit's parameters (the display frame's order)
    pub outputs: Vec<usize>,
    /// The fixed block the unit runs in, if its sound depends on the size of each call ([`fixed_block`])
    pub fixed: Option<u32>,
    /// The unit's place in [`UnitDesc::params`] of a level whose gain comes last in the unit (the cabinet's and the
    /// amp impulse's): the unit runs at 1 and the processor applies the gain per piece, outside the fixed block
    pub gain_desc: Option<usize>,
    /// The phaser's loop: its feedback and the settings the closed loop depends on (see `loop_stability`)
    pub loop_descs: Option<LoopDescs>,
}

/// The places (in [`UnitDesc::params`]) of the phaser's feedback and of the settings its closed loop depends on
#[derive(Clone, Copy, Debug)]
pub struct LoopDescs {
    pub feedback: usize,
    pub width: usize,
    pub min: usize,
    pub max: usize,
    pub notch: usize,
}

/// Guitarix's id of a parameter made a state key: every character other than an ASCII letter, a digit or `_` made
/// `_` (`ring_modulator.dry/wet` → `ring_modulator_dry_wet`)
pub fn key_of(id: &str) -> String {
    let mut key: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if !key.starts_with(|c: char| c.is_ascii_alphabetic()) {
        key.insert(0, 'p');
    }
    key
}

/// The plugin id of a unit: `gx-` and its Guitarix id in lower case, every run of other characters a `-`
pub fn plugin_id(unit: &str) -> String {
    let mut id = String::from("gx-");
    let mut dash = false;
    for c in unit.chars() {
        if c.is_ascii_alphanumeric() {
            if dash && !id.ends_with('-') {
                id.push('-');
            }
            dash = false;
            id.push(c.to_ascii_lowercase());
        } else {
            dash = true;
        }
    }
    id
}

/// The settings a unit reads only when it starts (the legacy program redid that start on its main thread when one
/// changed: GuitarixUnits.h, `update`): changing one builds the unit anew, and the new one cannot take over the old
/// one's sound (its convolver or its FFT buffers are made for the old setting)
pub fn rebuilds(unit: &str) -> &'static [&'static str] {
    match unit {
        "cab" => &["cab.select"],
        "pre" => &["pre.select"],
        "smbPitchShift" => &["smbPitchShift.latency"],
        _ => &[],
    }
}

/// The fixed block of the units whose sound depends on how many frames each call gets: the convolving ones (their
/// zita-convolver partitions are the block: 64 frames, the least it runs without its threads, a latency of 64) and
/// the amp head (its presence is a convolver, and its noise gate measures each call), and the Detune (it works only
/// on calls of exactly its block: 256, the legacy program's period, as its latency settings were made for it)
pub fn fixed_block(unit: &str) -> Option<u32> {
    match unit {
        "cab" | "pre" | "ampstack" => Some(lm_sys_guitarix::MIN_CONVOLVER_BLOCK),
        "smbPitchShift" => Some(256),
        _ => None,
    }
}

/// The delay a unit has of its own, in frames of its rate (48 kHz), besides the block it waits for (which is the
/// path's): only the Detune has one, by its latency setting, and its 256-frame calls. Measured on a noise burst at no
/// shift and all wet (tests/detune_latency.rs): 4224, 2176 and 640 in all, of which the block is 256. `choices` are
/// the plan's selector values, in the plan's order
pub fn own_delay(plan: &Plan, choices: &[f32]) -> u32 {
    if plan.unit.id != "smbPitchShift" {
        return 0;
    }
    let setting = plan
        .choices
        .iter()
        .zip(choices)
        .find(|(c, _)| plan.unit.params[c.desc].id == "smbPitchShift.latency")
        .map_or(0, |(_, v)| v.round() as i32);
    // high quality (frames of 512), low quality (256), realtime (64)
    match setting {
        1 => 2176 - 256,
        2 => 640 - 256,
        _ => 4224 - 256,
    }
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn param_spec(key: &'static str, p: &ParamDesc) -> ParamSpec {
    let (min, max) = (f64::from(p.low), f64::from(p.up));
    let def = f64::from(p.default).clamp(min, max);
    let whole = |x: f64| x.fract() == 0.0;
    let spec = ParamSpec::new(key, min, max, def);
    match p.var {
        VarType::Int | VarType::Bool => spec.scale(Scale::Stepped),
        VarType::Float if p.is_log() && min > 0.0 => spec.scale(Scale::Log),
        VarType::Float if p.step >= 1.0 && whole(f64::from(p.step)) && whole(min) && whole(max) && whole(def) => {
            spec.scale(Scale::Stepped)
        }
        VarType::Float => spec,
    }
}

fn make_plan(unit: &'static UnitDesc) -> Plan {
    let id = leak(plugin_id(&unit.id));
    let type_name = leak(lm_plugin::plugin_type(id));
    let mut plan = Plan {
        unit,
        id,
        type_name,
        params: Vec::new(),
        param_desc: Vec::new(),
        choices: Vec::new(),
        outputs: Vec::new(),
        fixed: fixed_block(&unit.id),
        gain_desc: None,
        loop_descs: None,
    };
    plan.gain_desc = match unit.id.as_str() {
        "cab" => unit.params.iter().position(|p| p.id == "cab.Level"),
        "pre" => unit.params.iter().position(|p| p.id == "pre.Level"),
        _ => None,
    };
    if unit.id == "phaser" {
        let at = |id: &str| unit.params.iter().position(|p| p.id == id);
        plan.loop_descs = match (
            at("phaser.feedback gain"),
            at("phaser.Notch width"),
            at("phaser.MinNotch1Freq"),
            at("phaser.MaxNotch1Freq"),
            at("phaser.NotchFreq"),
        ) {
            (Some(feedback), Some(width), Some(min), Some(max), Some(notch)) => {
                Some(LoopDescs { feedback, width, min, max, notch })
            }
            _ => None,
        };
    }
    for (i, p) in unit.params.iter().enumerate() {
        if p.is_output() {
            plan.outputs.push(i);
            continue;
        }
        let key = leak(key_of(&p.id));
        if p.is_selector() {
            let mut keys: Vec<&'static str> = Vec::new();
            for (n, (vid, _)) in p.values.iter().enumerate() {
                let mut k = vid.trim().to_owned();
                if k.is_empty() || k.len() > 64 || keys.contains(&k.as_str()) {
                    k = format!("{n}");
                }
                keys.push(leak(k));
            }
            let values: Vec<f32> = (0..keys.len()).map(|n| p.low + n as f32).collect();
            let at = ((p.default - p.low).round().max(0.0) as usize).min(keys.len() - 1);
            let default = keys[at];
            plan.choices.push(Choice { key, desc: i, keys: Box::leak(keys.into_boxed_slice()), values, default });
        } else {
            // (a setting the unit reads only at its start is a selector: [`rebuilds`])
            assert!(!rebuilds(&unit.id).contains(&p.id.as_str()), "{}: {} is a selector", unit.id, p.id);
            plan.params.push(param_spec(key, p));
            plan.param_desc.push(i);
        }
    }
    plan
}

/// The plan of the unit with this Guitarix id (made the first time)
pub fn plan(unit: &str) -> &'static Plan {
    static PLANS: LazyLock<Mutex<BTreeMap<String, &'static Plan>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
    let mut plans = PLANS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(p) = plans.get(unit) {
        return p;
    }
    let desc = lm_sys_guitarix::unit(unit).unwrap_or_else(|| panic!("Guitarix has no unit {unit}"));
    let made: &'static Plan = Box::leak(Box::new(make_plan(desc)));
    plans.insert(unit.to_owned(), made);
    made
}

/// The unit's schema version: 2 for the amp head, whose presence level is a parameter (version 1 kept it as a field),
/// 1 for the others
pub fn version_of(unit: &str) -> u32 {
    if unit == "ampstack" { 2 } else { 1 }
}

/// Version 1 of the amp head kept the presence level as a field of its own: version 2 carries it into the parameters,
/// unchanged (absent: its default, 1)
fn presence_level_param(state: Value) -> Result<Value> {
    let level = state.get("con_Level").cloned().map_or_else(|| Value::real(1.0), Ok)?;
    let params = state.get(PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object).with("con_Level", level);
    Ok(state.without("con_Level").with(PARAMS_KEY, params))
}

/// The unit's schema
pub fn schemas(unit: &str) -> Vec<NodeSchema> {
    let plan = plan(unit);
    let version = version_of(unit);
    let mut s = NodeSchema::new(plan.type_name, version);
    if version == 2 {
        s = s.upgrade(1, presence_level_param);
    }
    for p in &plan.params {
        s = s.param(p.clone());
    }
    for c in &plan.choices {
        s = s.field(FieldSpec::choice(c.key, c.keys, c.default));
    }
    vec![s]
}

/// An effect works in place on its channel's channels: no ports
pub fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// The name Guitarix gives the parameter, field or output with this state key (for the window)
pub fn name_of(unit: &str, key: &str) -> Option<&'static str> {
    let plan = plan(unit);
    plan.unit.params.iter().find(|p| key_of(&p.id) == key).map(|p| p.name.as_str())
}

/// The unit's outputs (its meters), in the display frame's order: (Guitarix's id, name, low, up)
pub fn outputs(unit: &str) -> Vec<(&'static str, &'static str, f32, f32)> {
    let plan = plan(unit);
    plan.outputs
        .iter()
        .map(|&i| {
            let p = &plan.unit.params[i];
            (p.id.as_str(), p.name.as_str(), p.low, p.up)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Version 1's presence level moves into the parameters as it was saved (2.333 stays 2.333)
    #[test]
    fn presence_level_carried_unchanged() {
        let v1 = Value::object([
            ("con_Level", Value::real(2.333).unwrap()),
            ("params", Value::object([("con_on_off", Value::real(1.0).unwrap())])),
        ]);
        let v2 = presence_level_param(v1).unwrap();
        assert!(v2.get("con_Level").is_none(), "the field is gone");
        let params = v2.get(PARAMS_KEY).unwrap();
        assert_eq!(params.get("con_Level").and_then(Value::as_real), Some(2.333));
        assert_eq!(params.get("con_on_off").and_then(Value::as_real), Some(1.0));
    }

    /// A version 1 node without the level gets its default
    #[test]
    fn presence_level_defaults_when_absent() {
        let v2 = presence_level_param(Value::empty_object()).unwrap();
        assert_eq!(v2.get(PARAMS_KEY).unwrap().get("con_Level").and_then(Value::as_real), Some(1.0));
    }
}
