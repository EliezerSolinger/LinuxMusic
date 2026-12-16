//! The modulators as actions: a parameter's modulator, its targets, one per parameter

use crate::common;

use common::*;
use lm_state::{NodeId, Value};

fn modulators(s: &lm_session::Session, owner: NodeId) -> Vec<Value> {
    s.document()
        .find(owner)
        .and_then(|o| o.get("modulators").cloned())
        .map(|l| l.items().cloned().collect())
        .unwrap_or_default()
}

fn attach(s: &mut lm_session::Session, node: NodeId, param: &str) -> lm_base::Result<()> {
    s.run_action(
        "modulator.attach",
        &Value::object([("node", Value::text(node.to_string())), ("param", Value::text(param))]),
    )
}

#[test]
fn attach_makes_one_lfo_per_parameter_and_undoes_in_one_step() {
    let dir = TempDir::new("modulators");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = add_synth_track(&mut s, "Synth");
    attach(&mut s, t, "volume").expect("attach");
    let ms = modulators(&s, t);
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].get("kind").and_then(Value::as_text), Some("lfo"));
    assert_eq!(ms[0].get("targets").map(Value::len), Some(1));
    // The same parameter again: the one it has
    attach(&mut s, t, "volume").expect("again");
    assert_eq!(modulators(&s, t).len(), 1);
    // Another parameter: another modulator, and a second target on the first is refused
    attach(&mut s, t, "cc.1").expect("other");
    assert_eq!(modulators(&s, t).len(), 2);
    let first = NodeId::parse(ms[0].get("id").and_then(Value::as_text).unwrap()).unwrap();
    let again = Value::object([
        ("modulator", Value::text(first.to_string())),
        ("node", Value::text(t.to_string())),
        ("param", Value::text("cc.1")),
    ]);
    assert!(s.run_action("modulator.add_target", &again).is_err());
    s.document_mut().undo().expect("undo");
    assert_eq!(modulators(&s, t).len(), 1);
    s.run_action("modulator.remove", &Value::object([("modulator", Value::text(first.to_string()))])).expect("remove");
    assert!(modulators(&s, t).is_empty());
}

#[test]
fn link_ties_two_controls_with_a_macro() {
    let dir = TempDir::new("modulators-link");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = add_synth_track(&mut s, "Synth");
    let link = |s: &mut lm_session::Session, a: &str, b: &str| {
        s.run_action(
            "modulator.link",
            &Value::object([
                ("node", Value::text(t.to_string())),
                ("param", Value::text(a)),
                ("to_node", Value::text(t.to_string())),
                ("to_param", Value::text(b)),
            ]),
        )
    };
    link(&mut s, "volume", "cc.1").expect("link");
    let ms = modulators(&s, t);
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].get("kind").and_then(Value::as_text), Some("macro"));
    assert_eq!(ms[0].get("targets").map(Value::len), Some(2));
    // a third control joins the first one's modulator; one already moved is refused
    link(&mut s, "volume", "cc.2").expect("third");
    assert_eq!(modulators(&s, t)[0].get("targets").map(Value::len), Some(3));
    assert!(link(&mut s, "volume", "cc.2").is_err());
    assert_eq!(modulators(&s, t).len(), 1);
}

#[test]
fn a_modulator_takes_its_user_wave_by_the_generic_file_action() {
    let dir = TempDir::new("modulators-wave");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = add_synth_track(&mut s, "Synth");
    attach(&mut s, t, "volume").expect("attach");
    let m = NodeId::parse(modulators(&s, t)[0].get("id").and_then(Value::as_text).unwrap()).unwrap();
    // a file that does not exist is refused by the operation, never by a panic; a field that is not the wave is refused at once
    let bad = Value::object([
        ("node", Value::text(m.to_string())),
        ("field", Value::text("kind")),
        ("path", Value::text("/nowhere.wav")),
    ]);
    assert!(s.run_action("plugin.load_into_field", &bad).is_err());
}
