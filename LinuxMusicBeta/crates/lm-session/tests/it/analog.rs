//! The analog units in a project: each instance its own unit, drawn when it is inserted and kept

use crate::common;

use common::*;
use lm_base::Label;
use lm_state::{PathStep, ROOT, Value};

fn la2a(state: Value) -> Value {
    Value::object([("plugin", Value::text("la2a")), ("version", Value::int(2)), ("state", state)])
}

/// The units of the inserts of the first channel
fn units(s: &lm_session::Session) -> Vec<Option<i64>> {
    let path = [PathStep::key("mixer"), PathStep::key("channels"), PathStep::Index(0), PathStep::key("inserts")];
    let inserts = s.document().root().at_path(&path).expect("inserts").clone();
    inserts.items().map(|p| p.get("state").and_then(|st| st.get("unit")).and_then(Value::as_int)).collect()
}

#[test]
fn each_inserted_unit_is_its_own_and_keeps_it() {
    let dir = TempDir::new("analog-units");
    let mut s = session(&dir);
    s.create(dir.join("units")).expect("create");
    s.document_mut()
        .transact(Label::new("test.insert"), |e| {
            let given = la2a(Value::object([("unit", Value::int(42))]));
            let channel = Value::object([(
                "inserts",
                Value::list([la2a(Value::empty_object()), la2a(Value::empty_object()), given]),
            )]);
            e.insert(ROOT, "mixer.channels", 0, channel)?;
            Ok(())
        })
        .expect("insert");
    let drawn = units(&s);
    assert_eq!(drawn.len(), 3);
    let (a, b) = (drawn[0].expect("drawn"), drawn[1].expect("drawn"));
    assert_ne!(a, b, "two instances, two units");
    assert_eq!(drawn[2], Some(42), "a given unit is kept");
    // Saved and opened again, they are the same units
    s.save().expect("save");
    let path = s.project().folder.root().to_path_buf();
    drop(s);
    let mut t = session(&dir);
    open(&mut t, path);
    assert_eq!(units(&t), drawn);
}
