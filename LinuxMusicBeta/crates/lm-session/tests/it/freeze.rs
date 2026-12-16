//! Track freeze (docs/congelar-faixas.md): the frozen track plays its render and is the live track's sound; its
//! instrument is not built; unfreezing is exact; edits are refused; save and reopen keep it; progress and cancel

use crate::common;

use std::path::Path;

use common::*;
use lm_base::{Cancel, Progress};
use lm_session::export::{ExportTarget, export};
use lm_state::{NodeId, PathStep, Value};

fn samples(path: &Path) -> Vec<f32> {
    let mut r = lm_sys_sndfile::Reader::open(path).expect("open");
    let frames = r.info().frames as usize;
    let mut buf = vec![0.0f32; frames * r.info().channels];
    let n = r.read_f32(&mut buf).expect("read");
    buf.truncate(n * r.info().channels);
    buf
}

fn render(s: &mut lm_session::Session, dir: &TempDir, name: &str) -> Vec<f32> {
    let path = dir.join(name);
    export(s.export_job(), &ExportTarget::wav(path.clone()), &Cancel::new(), &Progress::new()).expect("export");
    samples(&path)
}

fn track(s: &lm_session::Session, id: NodeId) -> Value {
    s.document().find(id).expect("track")
}

fn freeze_of(s: &lm_session::Session, id: NodeId) -> Option<Value> {
    track(s, id).get("freeze").filter(|f| !f.is_null()).cloned()
}

fn params(t: NodeId, point: &str) -> Value {
    Value::object([("track", Value::text(t.to_string())), ("point", Value::text(point))])
}

fn just(t: NodeId) -> Value {
    Value::object([("track", Value::text(t.to_string()))])
}

fn freeze(s: &mut lm_session::Session, t: NodeId, point: &str) {
    s.run_action("track.freeze", &params(t, point)).expect("freeze");
    wait_ops(s);
    settle(s);
}

fn instrument_built(s: &lm_session::Session) -> bool {
    s.table().nodes.keys().any(|k| matches!(k, lm_compile::NodeKey::Instrument(_)))
}

#[test]
fn a_frozen_track_is_the_live_track_sample_for_sample() {
    for point in ["pre", "post"] {
        let dir = TempDir::new("freeze-equal");
        let mut s = session(&dir);
        s.create(dir.join("song")).expect("create");
        let t = song(&mut s);
        if point == "post" {
            set(&mut s, t, "volume", Value::real(0.6).unwrap());
        }
        settle(&mut s);
        assert!(instrument_built(&s));
        let live = render(&mut s, &dir, "live.wav");
        freeze(&mut s, t, point);
        let f = freeze_of(&s, t).expect("frozen");
        assert_eq!(f.get("on").and_then(Value::as_bool), Some(true));
        assert_eq!(f.get("point").and_then(Value::as_text), Some(point));
        assert!(!instrument_built(&s), "the instrument is not in the program: no node, nothing built");
        let frozen = render(&mut s, &dir, "frozen.wav");
        assert_eq!(live.len(), frozen.len());
        // The file ends where the track's sound falls below -100 dBFS (the documented tail cut): up to there the
        // frozen track is the live one bit for bit, after it they differ by less than that
        let end = f.get("start").and_then(Value::as_int).unwrap() as usize
            + f.get("frames").and_then(Value::as_int).unwrap() as usize;
        let cut = (end * 2).min(live.len());
        assert!(live[..cut].iter().zip(&frozen[..cut]).all(|(a, b)| a == b), "{point}: bit for bit inside the file");
        let tail = live[cut..].iter().zip(&frozen[cut..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(tail <= 1.0e-5, "{point}: past the file the live track is under -100 dBFS: {tail}");
        assert!(live.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.01, "the song sounds");
    }
}

#[test]
fn the_frozen_render_does_not_depend_on_the_engine_block() {
    // the same project frozen twice gives the same file (the key is its hash): a re-render is the same bits
    let dir = TempDir::new("freeze-det");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = song(&mut s);
    settle(&mut s);
    freeze(&mut s, t, "pre");
    let first = freeze_of(&s, t).unwrap().get("render").and_then(Value::as_resource).unwrap().clone();
    s.run_action("track.unfreeze", &just(t)).expect("unfreeze");
    // changing something that does not matter (the colour) and freezing again is not stale: the same file, at once
    set(&mut s, t, "color", Value::int(0x336699));
    freeze(&mut s, t, "pre");
    assert_eq!(freeze_of(&s, t).unwrap().get("render").and_then(Value::as_resource), Some(&first));
    // and a render from nothing gives the same key: unfreeze, drop the kept freeze, render again
    s.run_action("track.unfreeze", &just(t)).expect("unfreeze");
    s.document_mut()
        .transact(lm_base::Label::new("test"), |e| e.set(t, &[PathStep::key("freeze")], Value::NULL))
        .unwrap();
    freeze(&mut s, t, "pre");
    assert_eq!(
        freeze_of(&s, t).unwrap().get("render").and_then(Value::as_resource),
        Some(&first),
        "same bits, same key"
    );
}

#[test]
fn unfreezing_restores_the_track_exactly_and_each_is_one_undo_step() {
    let dir = TempDir::new("freeze-undo");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = song(&mut s);
    settle(&mut s);
    let before = track(&s, t);
    freeze(&mut s, t, "pre");
    let frozen = track(&s, t);
    assert_eq!(frozen.without("freeze"), before, "freezing changes nothing of the track but its freeze");
    s.run_action("track.unfreeze", &just(t)).expect("unfreeze");
    settle(&mut s);
    let unfrozen = track(&s, t);
    assert_eq!(unfrozen.without("freeze"), before, "unfreezing leaves the instrument, items and state as they were");
    assert_eq!(unfrozen.get("freeze").and_then(|f| f.get("on")).and_then(Value::as_bool), Some(false));
    assert!(instrument_built(&s), "the instrument is built again");
    // one step each
    s.document_mut().undo().expect("undo the unfreeze");
    assert_eq!(track(&s, t), frozen);
    s.document_mut().undo().expect("undo the freeze");
    assert_eq!(track(&s, t), before);
    s.document_mut().redo().expect("redo the freeze");
    assert_eq!(track(&s, t), frozen);
    settle(&mut s);
    assert!(!instrument_built(&s));
}

#[test]
fn a_frozen_track_refuses_edits_and_lets_the_mix_through() {
    let dir = TempDir::new("freeze-edits");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = song(&mut s);
    settle(&mut s);
    freeze(&mut s, t, "pre");
    let item = track(&s, t)
        .get("items")
        .unwrap()
        .items()
        .next()
        .and_then(|i| i.get("id"))
        .and_then(Value::as_text)
        .and_then(|x| NodeId::parse(x).ok())
        .unwrap();
    let e = s
        .document_mut()
        .transact(lm_base::Label::new("test"), |e| e.set(item, &[PathStep::key("start")], Value::int(960)))
        .unwrap_err();
    assert_eq!(e.key(), "doc.track.frozen");
    let e = s
        .run_action(
            "clip.transpose",
            &Value::object([("items", Value::list([Value::text(item.to_string())])), ("semitones", Value::int(2))]),
        )
        .unwrap_err();
    assert_eq!(e.key(), "doc.track.frozen", "an action reaches the same rule");
    set(&mut s, t, "volume", Value::real(0.5).unwrap());
    set(&mut s, t, "mute", Value::bool(true));
    set(&mut s, t, "name", Value::text("Bass"));
    settle(&mut s);
}

#[test]
fn a_frozen_project_saves_and_reopens_frozen() {
    let dir = TempDir::new("freeze-save");
    let folder = dir.join("song");
    let key;
    {
        let mut s = session(&dir);
        s.create(folder.clone()).expect("create");
        let t = song(&mut s);
        settle(&mut s);
        freeze(&mut s, t, "pre");
        key = freeze_of(&s, t).unwrap().get("render").and_then(Value::as_resource).unwrap().key().to_owned();
        s.save().expect("save");
        wait_ops(&mut s);
        s.close();
    }
    assert!(folder.join("audio").join(format!("{key}.wav")).exists(), "the render is a project resource");
    let dir2 = TempDir::new("freeze-save-2");
    let mut s = session(&dir2);
    open(&mut s, folder);
    settle(&mut s);
    let t = s
        .document()
        .root()
        .get("tracks")
        .unwrap()
        .items()
        .next()
        .and_then(|t| t.get("id"))
        .and_then(Value::as_text)
        .and_then(|x| NodeId::parse(x).ok())
        .unwrap();
    assert_eq!(freeze_of(&s, t).and_then(|f| f.get("on").and_then(Value::as_bool)), Some(true));
    assert!(!instrument_built(&s), "reopened frozen: the instrument is not built");
    let heard = render(&mut s, &dir2, "heard.wav");
    assert!(heard.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.01, "and it sounds");
}

#[test]
fn an_edit_after_unfreezing_makes_the_kept_render_stale() {
    let dir = TempDir::new("freeze-stale");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = song(&mut s);
    settle(&mut s);
    freeze(&mut s, t, "pre");
    let first = freeze_of(&s, t).unwrap();
    s.run_action("track.unfreeze", &just(t)).expect("unfreeze");
    let item = track(&s, t)
        .get("items")
        .unwrap()
        .items()
        .next()
        .and_then(|i| i.get("id"))
        .and_then(Value::as_text)
        .and_then(|x| NodeId::parse(x).ok())
        .unwrap();
    s.run_action(
        "clip.transpose",
        &Value::object([("items", Value::list([Value::text(item.to_string())])), ("semitones", Value::int(5))]),
    )
    .expect("edit");
    settle(&mut s);
    freeze(&mut s, t, "pre");
    let second = freeze_of(&s, t).unwrap();
    assert_ne!(first.get("hash"), second.get("hash"));
    assert_ne!(first.get("render"), second.get("render"), "rendered again");
}

#[test]
fn freezing_a_track_with_nothing_or_armed_is_refused() {
    let dir = TempDir::new("freeze-refuse");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let empty = add_synth_track(&mut s, "Empty");
    let e = s.run_action("track.freeze", &just(empty)).unwrap_err();
    assert_eq!(e.key(), "session.freeze.empty");
    let t = song(&mut s);
    set(&mut s, t, "armed", Value::bool(true));
    let e = s.run_action("track.freeze", &just(t)).unwrap_err();
    assert_eq!(e.key(), "session.freeze.armed");
    assert!(freeze_of(&s, t).is_none() && freeze_of(&s, empty).is_none(), "nothing changed");
}

#[test]
fn a_cancelled_freeze_leaves_nothing() {
    let dir = TempDir::new("freeze-cancel");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = song(&mut s);
    settle(&mut s);
    let before = track(&s, t);
    s.run_action("track.freeze", &params(t, "pre")).expect("freeze");
    let ops = s.activity();
    assert_eq!(ops.len(), 1, "the freeze shows as an operation: {ops:?}");
    assert!(ops[0].cancellable);
    s.cancel(ops[0].id);
    wait_ops(&mut s);
    settle(&mut s);
    assert_eq!(track(&s, t), before, "the project is as it was");
    let audio = dir.join("song").join("audio");
    let left = std::fs::read_dir(&audio)
        .map(|d| d.flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".tmp")).count())
        .unwrap_or(0);
    assert_eq!(left, 0, "no scratch file left");
    assert!(instrument_built(&s));
}

#[test]
fn freezing_a_folder_freezes_each_child_in_one_undo_step() {
    let dir = TempDir::new("freeze-folder");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let folder = {
        let mut id = None;
        s.document_mut()
            .transact(lm_base::Label::new("test"), |e| {
                id = Some(e.insert(
                    lm_state::ROOT,
                    "tracks",
                    0,
                    Value::object([("name", Value::text("Bus")), ("folder", Value::bool(true))]),
                )?);
                Ok(())
            })
            .unwrap();
        id.unwrap()
    };
    let a = song(&mut s);
    let b = song(&mut s);
    set(&mut s, a, "parent", Value::text(folder.to_string()));
    set(&mut s, b, "parent", Value::text(folder.to_string()));
    settle(&mut s);
    s.run_action("track.freeze", &just(folder)).expect("freeze the folder");
    wait_ops(&mut s);
    settle(&mut s);
    assert!(freeze_of(&s, a).is_some() && freeze_of(&s, b).is_some());
    assert!(!instrument_built(&s));
    s.document_mut().undo().expect("one step");
    assert!(freeze_of(&s, a).is_none() && freeze_of(&s, b).is_none(), "both children in one step");
}

#[test]
fn the_render_of_an_unfrozen_track_is_not_loaded_when_the_project_opens() {
    let dir = TempDir::new("freeze-lazy");
    let folder = dir.join("song");
    let key;
    {
        let mut s = session(&dir);
        s.create(folder.clone()).expect("create");
        let t = song(&mut s);
        settle(&mut s);
        freeze(&mut s, t, "pre");
        key = freeze_of(&s, t).unwrap().get("render").and_then(Value::as_resource).unwrap().clone();
        s.run_action("track.unfreeze", &just(t)).expect("unfreeze");
        settle(&mut s);
        s.save().expect("save");
        wait_ops(&mut s);
        s.close();
    }
    let dir2 = TempDir::new("freeze-lazy-2");
    let mut s = session(&dir2);
    open(&mut s, folder);
    settle(&mut s);
    assert_eq!(s.resource_state_of(&key), lm_io::ResourceState::Absent, "kept on the disk, not in memory");
    // frozen again, with nothing edited: it loads then, and plays
    let t = s
        .document()
        .root()
        .get("tracks")
        .unwrap()
        .items()
        .next()
        .and_then(|t| t.get("id"))
        .and_then(Value::as_text)
        .and_then(|x| NodeId::parse(x).ok())
        .unwrap();
    freeze(&mut s, t, "pre");
    assert!(matches!(s.resource_state_of(&key), lm_io::ResourceState::Ready | lm_io::ResourceState::OnDisk));
}

#[test]
fn a_kept_render_is_reported_stale_when_the_track_changes() {
    let dir = TempDir::new("freeze-stale-status");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = song(&mut s);
    settle(&mut s);
    freeze(&mut s, t, "pre");
    s.run_action("track.unfreeze", &just(t)).expect("unfreeze");
    let stale = |s: &mut lm_session::Session| -> bool {
        s.pump();
        s.status().get("freezeStale").is_some_and(|l| l.items().any(|v| v.as_text() == Some(t.to_string().as_str())))
    };
    assert!(!stale(&mut s), "nothing edited: the render is current");
    set(&mut s, t, "color", Value::int(0x336699));
    assert!(!stale(&mut s), "a colour is not sound");
    let item = track(&s, t)
        .get("items")
        .unwrap()
        .items()
        .next()
        .and_then(|i| i.get("id"))
        .and_then(Value::as_text)
        .and_then(|x| NodeId::parse(x).ok())
        .unwrap();
    s.run_action(
        "clip.transpose",
        &Value::object([("items", Value::list([Value::text(item.to_string())])), ("semitones", Value::int(3))]),
    )
    .expect("edit");
    assert!(stale(&mut s), "an edited item makes it stale");
    freeze(&mut s, t, "pre");
    assert!(!stale(&mut s), "frozen again: current");
}
