//! The LOW LATENCY switch of the effects that are heavy on latency: one field, `lowLatency`, a choice `off` or `on`,
//! `off` by default. `off` is the plugin's sound as it always was; `on` trades a slight loss of fidelity for a lower
//! latency (and, with the lighter methods, a lower CPU). A change of the field builds the processor again, and the
//! plugin's `adopt` takes the old memory over only when the two modes can share it (else the engine's replacement
//! crossfade covers the change).

use lm_base::Result;
use lm_plugin::StateView;
use lm_state::{FieldSpec, Value};

/// The field's key
pub const KEY: &str = "lowLatency";
/// The choices
pub const KEYS: [&str; 2] = ["off", "on"];

/// The field, off
pub fn field() -> FieldSpec {
    FieldSpec::choice(KEY, &KEYS, "off")
}

/// The field of a state: `true` when the switch is on
pub fn read(state: &Value) -> Result<bool> {
    Ok(StateView::new(state).choice(KEY, |k| match k {
        "off" => Some(false),
        "on" => Some(true),
        _ => None,
    })?)
}

/// The upgrade of the version before the switch: the old state has it off
pub fn upgrade(state: Value) -> Result<Value> {
    if state.get(KEY).is_some() { Ok(state) } else { Ok(state.with(KEY, Value::text("off"))) }
}
