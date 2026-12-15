//! The Zyn face's reading and writing of the plugin's state tree (`plugin:zyn`, see `lm_plugins_zyn::tree`): a value
//! by its dotted path (`items.0.add.voices.2.oscil.base_function`), from the state or, where the state does not have
//! it, from the default patch; and the edit that sets one. The state's lists are whole values, so a write is the edit
//! of the top field (`items`, `effects`, `macros`) with the new value inside it.

use std::sync::LazyLock;

use lm_port::{EditOp, NodeId, PathStep, Ref, Value};

/// The numeric steps of a dotted path are list positions
pub fn steps(path: &str) -> Vec<PathStep> {
    path.split('.').map(|s| s.parse::<usize>().map_or_else(|_| PathStep::key(s), PathStep::Index)).collect()
}

/// The state of a patch that has not been touched: one item with an ADD engine, three empty effects, no macros
static DEFAULT: LazyLock<Value> = LazyLock::new(|| {
    Value::empty_object()
        .with("items", Value::list([lm_plugins_zyn::tree::default_item_value()]))
        .with("effects", Value::list((0..3).map(|_| lm_plugins_zyn::tree::default_effect_value())))
        .with("macros", Value::list([]))
});

/// The default value of an engine (`add`, `sub`, `pad`) of an item
pub fn engine(name: &str) -> Value {
    lm_plugins_zyn::tree::default_engine_value(name).unwrap_or(Value::NULL)
}

/// A state with an item that has the three engines on, for the pictures of the face
pub fn full_state() -> Value {
    let item = lm_plugins_zyn::tree::default_item_value().with("sub", engine("sub")).with("pad", engine("pad"));
    Value::empty_object().with("name", Value::text("Conjunto de Cordas Lento")).with("items", Value::list([item]))
}

/// The default value at a path (a knob's double click goes back to it)
pub fn default_at(path: &str) -> Option<Value> {
    DEFAULT.at_path(&steps(path)).cloned()
}

/// The plugin's state, read by path
#[derive(Clone, Debug)]
pub struct Doc {
    pub state: Value,
}

impl Doc {
    pub fn new(state: Option<Value>) -> Doc {
        Doc { state: state.unwrap_or_else(Value::empty_object) }
    }

    /// The value at `path`: the state's, else the default patch's. `None` where an engine is off (a null on the way)
    pub fn get(&self, path: &str) -> Option<Value> {
        let mut s = Some(&self.state);
        let mut d = Some(&*DEFAULT);
        for step in steps(path) {
            s = match s {
                Some(v) if v.is_null() => return None,
                Some(v) => v.step(&step),
                None => None,
            };
            d = d.and_then(|v| v.step(&step));
        }
        match s {
            Some(v) if v.is_null() => None,
            Some(v) => Some(v.clone()),
            None => d.filter(|v| !v.is_null()).cloned(),
        }
    }

    pub fn has(&self, path: &str) -> bool {
        self.get(path).is_some()
    }

    pub fn real(&self, path: &str) -> f64 {
        self.get(path).and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64))).unwrap_or(0.0)
    }

    pub fn int(&self, path: &str) -> i64 {
        self.get(path).and_then(|v| v.as_int().or_else(|| v.as_real().map(|r| r.round() as i64))).unwrap_or(0)
    }

    pub fn flag(&self, path: &str) -> bool {
        self.get(path).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn text(&self, path: &str) -> String {
        self.get(path).and_then(|v| v.as_text().map(str::to_owned)).unwrap_or_default()
    }

    /// The numbers of a list
    pub fn list(&self, path: &str) -> Vec<f64> {
        self.get(path)
            .map(|v| v.items().map(|x| x.as_real().or_else(|| x.as_int().map(|i| i as f64)).unwrap_or(0.0)).collect())
            .unwrap_or_default()
    }

    /// How many items a list has
    pub fn len(&self, path: &str) -> usize {
        self.get(path).map_or(0, |v| v.len())
    }

    /// One parameter of the part (`volume`, `macro_3`): the state's, else `def`
    pub fn param(&self, key: &str, def: f64) -> f64 {
        self.state.get("params").and_then(|p| p.get(key)).and_then(Value::as_real).unwrap_or(def)
    }

    /// The edit that sets `path` to `v`: the top field with the value inside it. `None` where the path does not exist
    /// (an engine that is off)
    pub fn set_op(&self, node: NodeId, path: &str, v: Value) -> Option<EditOp> {
        let st = steps(path);
        let PathStep::Key(top) = st.first()?.clone() else { return None };
        let base = self.state.get(&top).or_else(|| DEFAULT.get(&top)).cloned()?;
        let new = if st.len() == 1 { v } else { base.with_path(&st[1..], v).ok()? };
        Some(EditOp::Set { id: Ref::Id(node), path: vec![PathStep::key("state"), PathStep::Key(top)], value: new })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_state_reads_the_default_patch() {
        let d = Doc::new(None);
        assert!(d.has("items.0.add.voices.0.oscil.base_function"));
        assert!(!d.has("items.0.sub"), "the default item has no SUB");
        assert_eq!(d.len("effects"), 3);
        assert_eq!(d.int("items.0.add.global.volume"), 90);
    }

    #[test]
    fn a_write_replaces_the_top_field_with_the_value_inside() {
        let d = Doc::new(None);
        let op = d.set_op(NodeId::new(b'i', 1).unwrap(), "items.0.add.global.volume", Value::int(33)).expect("an edit");
        let EditOp::Set { value, path, .. } = op else { panic!() };
        assert_eq!(path.len(), 2);
        let d2 = Doc::new(Some(Value::empty_object().with("items", value)));
        assert_eq!(d2.int("items.0.add.global.volume"), 33);
    }

    #[test]
    fn an_engine_that_is_off_hides_what_is_under_it() {
        let items = Value::list([lm_plugins_zyn::tree::default_item_value().with("add", Value::NULL)]);
        let d = Doc::new(Some(Value::empty_object().with("items", items)));
        assert!(!d.has("items.0.add"));
        assert!(!d.has("items.0.add.global.volume"));
        let on =
            d.set_op(NodeId::new(b'i', 1).unwrap(), "items.0.add", engine("add")).expect("the engine can be turned on");
        assert!(matches!(on, EditOp::Set { .. }));
    }
}
