//! The Library's state in the interface document (`library`): a real session accepts the keys the Biblioteca writes,
//! refuses a value outside its choices and gives them back after a save and a reopen

use crate::common;

use common::*;
use lm_state::{PathStep, Value};

fn library(s: &lm_session::Session) -> Value {
    s.ui_document().root().get("library").cloned().expect("the library object")
}

#[test]
fn the_library_state_is_accepted_refused_and_restored() {
    let dir = TempDir::new("ui-library");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    settle(&mut s);
    let lib = library(&s);
    assert_eq!(lib.get("collapsed").and_then(Value::as_bool), Some(false));
    assert_eq!(lib.get("tab").and_then(Value::as_text), Some("samples"));
    assert_eq!(lib.get("samples").and_then(Value::as_text), Some("programa"));
    assert_eq!(lib.get("hidden").and_then(Value::as_bool), Some(false));
    let key = |k: &str| [PathStep::key("library"), PathStep::key(k)];
    s.set_ui(&key("collapsed"), Value::bool(true)).expect("collapsed");
    s.set_ui(&key("tab"), Value::text("favorites")).expect("tab");
    s.set_ui(&key("samples"), Value::text("projeto")).expect("mode");
    s.set_ui(&key("hidden"), Value::bool(true)).expect("hidden");
    assert!(s.set_ui(&key("tab"), Value::text("nowhere")).is_err(), "a tab that does not exist");
    assert!(s.set_ui(&key("unknown"), Value::bool(true)).is_err(), "a key the Library does not have");
    s.save().expect("save");
    drop(s);
    let mut s = session(&dir);
    open(&mut s, dir.join("song"));
    let lib = library(&s);
    assert_eq!(lib.get("collapsed").and_then(Value::as_bool), Some(true));
    assert_eq!(lib.get("tab").and_then(Value::as_text), Some("favorites"));
    assert_eq!(lib.get("samples").and_then(Value::as_text), Some("projeto"));
    assert_eq!(lib.get("hidden").and_then(Value::as_bool), Some(true));
}
