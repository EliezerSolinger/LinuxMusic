//! The status tree is rebuilt when something it shows changes, not on every pump, and the disk is scanned for
//! interrupted takes only when a project opens or its takes are recovered or discarded.

mod common;

use common::*;
use lm_state::Value;

#[test]
fn the_status_is_built_on_change_and_the_takes_are_scanned_at_open() {
    let dir = TempDir::new("status-events");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    settle(&mut s);
    let (builds, scans) = s.status_work();
    assert!(scans >= 1, "the open scanned for interrupted takes");
    for _ in 0..200 {
        s.pump();
    }
    assert_eq!(s.status_work(), (builds, scans), "a quiet session builds nothing and scans nothing");
    // an edit of the project, a preference and the safe mode's state each reach the status
    add_synth_track(&mut s, "Piano");
    s.pump();
    let (after_edit, scans2) = s.status_work();
    assert!(after_edit > builds, "an edit rebuilt the status");
    assert_eq!(scans2, scans, "an edit does not scan the disk for takes");
    s.set_preference(&[lm_state::PathStep::key("general"), lm_state::PathStep::key("reopenLast")], Value::bool(true))
        .expect("preference");
    s.pump();
    assert!(s.status_work().0 > after_edit, "a preference rebuilt the status");
    // discarding takes scans again, and the status shows the result
    s.run_action("takes.discard", &Value::empty_object()).expect("discard");
    assert!(s.status_work().1 > scans, "discarding scans the takes");
    assert_eq!(s.status().get("interruptedTakes").map(|l| l.len()), Some(0));
}
