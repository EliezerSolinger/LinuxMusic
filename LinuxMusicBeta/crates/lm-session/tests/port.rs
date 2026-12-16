//! The LocalPort (I-15), paste between projects (H13), the loading states with the injected clock (I-2, T10), and
//! the session made and destroyed while playing

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use lm_base::{HostTime, Label, ManualClock};
use lm_port::{ActionId, CorePort, EditOp, Loading, Pending, Ref, Target};
use lm_session::{LocalPort, Session};
use lm_state::{NodeId, PathStep, ROOT, Value};

fn synth() -> Value {
    Value::object([
        ("name", Value::text("Port")),
        ("instrument", Value::object([("plugin", Value::text("tripleoscillator")), ("state", Value::empty_object())])),
    ])
}

fn instrument_of(port: &LocalPort, track: NodeId) -> NodeId {
    let inst = port.find(track).and_then(|t| t.get("instrument").cloned()).expect("instrument");
    NodeId::parse(inst.get("id").and_then(Value::as_text).expect("id")).expect("p:")
}

#[test]
fn edits_as_data_undo_redo_gestures_and_parameters() {
    let dir = TempDir::new("port");
    let mut port = LocalPort::new(session(&dir));
    let r = port.apply(
        Label::new("add"),
        vec![
            EditOp::Insert { temp: 1, parent: Ref::Id(ROOT), list: "tracks".into(), index: 0, node: synth() },
            EditOp::Set { id: Ref::Temp(1), path: vec![PathStep::key("volume")], value: Value::real(0.5).expect("r") },
        ],
    );
    let Pending::Ready(Ok(applied)) = r else { panic!("apply") };
    let track = applied.created[0].1;
    assert_eq!(port.find(track).and_then(|t| t.get("volume").and_then(Value::as_real)), Some(0.5));
    assert!(port.can_undo());
    let _ = port.undo();
    assert!(port.find(track).is_none());
    let _ = port.redo();
    assert!(port.find(track).is_some());
    let s = port.session_mut();
    settle(s);
    let p = instrument_of(&port, track);
    // A plugin parameter, through the edit: its slot exists once the instrument is installed
    let set = EditOp::Set {
        id: Ref::Id(p),
        path: vec![PathStep::key("state"), PathStep::key("params"), PathStep::key("vol1")],
        value: Value::real(80.0).expect("r"),
    };
    assert!(port.apply(Label::new("vol"), vec![set]).ok().is_some());
    assert!(!port.session().table().slots_of(p, "vol1").is_empty());
    // A gesture: many updates, one step
    let g = port.begin_gesture(Label::new("drag"));
    for v in [0.1, 0.2, 0.3] {
        port.gesture_apply(&g, vec![EditOp::set(track, &["volume"], Value::real(v).expect("r"))]);
    }
    port.gesture_commit(g);
    port.pump();
    assert_eq!(port.find(track).and_then(|t| t.get("volume").and_then(Value::as_real)), Some(0.3));
    let _ = port.undo();
    assert_eq!(port.find(track).and_then(|t| t.get("volume").and_then(Value::as_real)), Some(0.5));
    // The status and preferences trees have their keys
    assert!(port.status().get("project").is_some() && port.preferences().get("audio").is_some());
}

/// The interface never sees the unique id of an unsaved project's folder: it is "untitled" until the first save
#[test]
fn an_unsaved_project_is_untitled_to_the_interface() {
    let dir = TempDir::new("untitled-name");
    let port = LocalPort::new(session(&dir));
    let project = |port: &LocalPort, key: &str| port.status().get("project").and_then(|p| p.get(key)).cloned();
    assert_eq!(project(&port, "name").and_then(|v| v.as_text().map(str::to_owned)).as_deref(), Some("untitled"));
    assert_eq!(project(&port, "untitled").and_then(|v| v.as_bool()), Some(true));
}

#[test]
fn paste_between_projects_never_repeats_ids() {
    let dir = TempDir::new("paste");
    let mut port = LocalPort::new(session(&dir));
    let folder = |n: &str| Value::object([("folder", Value::text(dir.join(n).display().to_string()))]);
    assert!(port.run_action(ActionId::from("project.new"), folder("a")).ok().is_some());
    let Pending::Ready(Ok(applied)) = port.apply(
        Label::new("add"),
        vec![EditOp::Insert { temp: 1, parent: Ref::Id(ROOT), list: "tracks".into(), index: 0, node: synth() }],
    ) else {
        panic!()
    };
    let track = applied.created[0].1;
    assert!(port.run_action(ActionId::from("edit.copy"), Value::text(track.to_string())).ok().is_some());
    assert!(port.run_action(ActionId::from("project.new"), folder("b")).ok().is_some());
    // Pasted twice into another project, and once more in the same one
    for _ in 0..2 {
        assert!(port.run_action(ActionId::from("edit.paste"), Value::empty_object()).ok().is_some());
    }
    let tracks = port.root().get("tracks").expect("tracks").clone();
    assert_eq!(tracks.len(), 2);
    let mut ids = Vec::new();
    port.root().walk(&mut |_, v| {
        if let Some(t) = v.as_text()
            && let Ok(id) = NodeId::parse(t)
        {
            ids.push(id);
        }
    });
    // Every id given out exactly once (references count their target again, so compare the nodes' own ids)
    let own: Vec<NodeId> = port.session().document().index().ids().map(|(id, _)| *id).collect();
    let mut sorted = own.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), own.len());
    settle(port.session_mut());
}

#[test]
fn a_node_never_shows_a_state_in_between_with_the_injected_clock() {
    let dir = TempDir::new("loading");
    let clock = ManualClock::new(HostTime(1_000_000_000));
    let mut config = config(&dir);
    config.clock = Arc::new(clock.clone());
    config.delay = Duration::from_millis(400);
    let mut s = Session::new(config).expect("session");
    let track = add_synth_track(&mut s, "Slow");
    s.pump();
    let p = {
        let inst = s.document().find(track).and_then(|t| t.get("instrument").cloned()).expect("instrument");
        NodeId::parse(inst.get("id").and_then(Value::as_text).expect("id")).expect("p:")
    };
    let mut saw_pending = false;
    let mut saw_visible = false;
    let start = std::time::Instant::now();
    loop {
        s.pump();
        let l = s.loading(&Target::Node(p));
        match l {
            Loading::Ready => {
                assert!(!s.is_waiting(p), "ready while still being built");
                if !s.settled() {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                break;
            }
            Loading::Pending => {
                assert!(s.is_waiting(p));
                saw_pending = true;
                // The clock moves only when the test moves it: past 200 ms the loading shows
                clock.advance_millis(50);
            }
            Loading::Visible { .. } => {
                assert!(s.is_waiting(p));
                saw_visible = true;
            }
            other => panic!("{other:?}"),
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(saw_pending && saw_visible);
}

#[test]
fn a_session_made_and_destroyed_while_playing_many_times() {
    let cycles: usize = std::env::var("LM_SESSION_CYCLES").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
    let dir = TempDir::new("cycles");
    for i in 0..cycles {
        let mut s = Session::new(config(&dir)).expect("session");
        if i % 50 == 0 {
            add_synth_track(&mut s, "Cycle");
        }
        s.play();
        for _ in 0..3 {
            s.pump();
        }
        drop(s);
    }
}

fn wav(path: &std::path::Path) {
    wav_at(path, 48_000);
}

fn wav_at(path: &std::path::Path, rate: u32) {
    let spec = lm_sys_sndfile::WriteSpec {
        format: lm_sys_sndfile::WriteFormat::Wav(lm_sys_sndfile::Sample::Float32),
        rate,
        channels: 1,
    };
    let mut w = lm_sys_sndfile::Writer::create(path, spec, lm_sys_sndfile::Existing::Replace).expect("create");
    let samples: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    w.write_f32(&samples).expect("write");
    w.close().expect("close");
}

#[test]
fn import_through_the_port_and_a_full_disk_refuses_it_before_copying() {
    let dir = TempDir::new("import");
    let mut port = LocalPort::new(session(&dir));
    let folder = Value::object([("folder", Value::text(dir.join("song").display().to_string()))]);
    assert!(port.run_action(ActionId::from("project.new"), folder).ok().is_some());
    let source = dir.join("tone.wav");
    wav(&source);
    // A full disk: refused, nothing copied
    port.session().faults().set_full(true);
    let Pending::Waiting(id) = port.import(source.clone()) else { panic!("waiting") };
    let result = wait_for(&mut port, id);
    let lm_port::Finished::Imported(Err(e)) = result else { panic!("refused: {result:?}") };
    assert_eq!(e.key(), "session.disk.full");
    let audio = port.session().project().folder.audio();
    assert_eq!(std::fs::read_dir(&audio).map(|d| d.count()).unwrap_or(0), 0);
    // Room again: imported, loaded
    port.session().faults().set_full(false);
    let Pending::Waiting(id) = port.import(source) else { panic!("waiting") };
    let lm_port::Finished::Imported(Ok(resource)) = wait_for(&mut port, id) else { panic!("imported") };
    assert_eq!(port.session().resource_state(resource.key()), lm_io::ResourceState::Ready);
    assert!(port.plugins().iter().any(|p| &*p.id == "tripleoscillator"));
    assert!(port.plugin_schema("tripleoscillator").is_some_and(|s| s.find_param("vol1").is_some()));
    // Closing leaves an untitled project
    assert!(port.run_action(ActionId::from("project.close"), Value::NULL).ok().is_some());
    assert!(port.session().project().untitled);
}

fn wait_for(port: &mut LocalPort, id: lm_port::RequestId) -> lm_port::Finished {
    let start = std::time::Instant::now();
    loop {
        port.pump();
        if let Some((_, f)) = port.finished().into_iter().find(|(r, _)| *r == id) {
            return f;
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Material at another rate than the project's is converted (the conversion is right) and the user is told once for the
/// whole batch of imports, with both rates; material at the project's rate says nothing
#[test]
fn a_rate_conversion_on_import_is_announced_once_per_batch() {
    let dir = TempDir::new("import-rate");
    let mut port = LocalPort::new(session(&dir));
    let folder = Value::object([("folder", Value::text(dir.join("song").display().to_string()))]);
    assert!(port.run_action(ActionId::from("project.new"), folder).ok().is_some());
    let rate = port.session().spec().sample_rate;
    let other = if rate == 44_100 { 48_000 } else { 44_100 };
    let count = |port: &mut LocalPort| {
        port.session_mut()
            .notices()
            .all()
            .into_iter()
            .filter(|n| n.key == "session.import.converted")
            .map(|n| (n.repeats, n.args))
            .collect::<Vec<_>>()
    };
    let same = dir.join("same.wav");
    wav_at(&same, rate);
    let Pending::Waiting(id) = port.import(same) else { panic!("waiting") };
    wait_for(&mut port, id);
    assert!(count(&mut port).is_empty(), "no conversion, no notice");
    // three files at once: one batch
    let mut ids = Vec::new();
    for k in 0..3 {
        let f = dir.join(&format!("other{k}.wav"));
        wav_at(&f, other);
        let Pending::Waiting(id) = port.import(f) else { panic!("waiting") };
        ids.push(id);
    }
    for id in ids {
        wait_for(&mut port, id);
    }
    let notices = count(&mut port);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].0, 0, "said once, not counted again: {notices:?}");
    let get = |k: &str| notices[0].1.iter().find(|(n, _)| *n == k).and_then(|(_, v)| v.as_int());
    assert_eq!((get("from"), get("to")), (Some(i64::from(other)), Some(i64::from(rate))));
}
