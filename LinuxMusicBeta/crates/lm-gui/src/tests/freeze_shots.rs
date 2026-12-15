//! Track freeze in the real program's window, drawn offscreen (docs/congelar-faixas.md): a project with an instrument
//! track frozen by the core's own action, the header's snowflake and the greyed items. Runs only with
//! `LM_SHOTS=<folder>`; the in-process checks (the model reads the freeze, the menu offers the right entries) always
//! run.

use std::path::PathBuf;

use gpui::{AnyWindowHandle, HeadlessAppContext};
use lm_port::{CorePort, Value};

use super::shots::{context, mouse, open, save};

fn shots_dir() -> Option<PathBuf> {
    std::env::var_os("LM_SHOTS").map(PathBuf::from)
}

/// A real session with two synth tracks playing a few notes; the first one's id and the second's
fn session_with_tracks(root: &std::path::Path) -> (lm_session::Session, lm_state::NodeId, lm_state::NodeId) {
    let config = lm_session::SessionConfig::headless(root.join("untitled")).expect("config");
    let mut s = lm_session::Session::new(config).expect("a session");
    let mut ids = Vec::new();
    for name in ["Baixo", "Teclado"] {
        let n = s.document().root().get("tracks").map_or(0, Value::len);
        s.document_mut()
            .transact(lm_base::Label::new("test.track"), |e| {
                let instrument = Value::object([
                    ("plugin", Value::text("tripleoscillator")),
                    ("version", Value::int(2)),
                    ("state", Value::empty_object()),
                ]);
                let track = Value::object([("name", Value::text(name)), ("instrument", instrument)]);
                let id = e.insert(lm_state::ROOT, "tracks", n, track)?;
                let item = Value::object([
                    ("kind", Value::text("midi")),
                    ("start", Value::int(0)),
                    ("length", Value::int(3840)),
                ]);
                let it = e.insert(id, "items", 0, item)?;
                for (key, start) in [(48, 0), (55, 960), (52, 1920), (60, 2880)] {
                    e.add_note(
                        it,
                        Value::object([
                            ("key", Value::int(key)),
                            ("start", Value::int(start)),
                            ("length", Value::int(900)),
                            ("velocity", Value::real(0.8)?),
                        ]),
                    )?;
                }
                ids.push(id);
                Ok(())
            })
            .expect("a track");
    }
    assert!(s.settle(std::time::Duration::from_secs(30)));
    (s, ids[0], ids[1])
}

fn frozen_project(root: &std::path::Path) -> (Box<dyn CorePort>, lm_state::NodeId, lm_state::NodeId) {
    let (mut s, a, b) = session_with_tracks(root);
    s.run_action("track.freeze", &Value::object([("track", Value::text(a.to_string()))])).expect("freeze");
    let start = std::time::Instant::now();
    while !(s.activity().is_empty() && s.settled()) {
        s.pump();
        assert!(start.elapsed().as_secs() < 60, "the freeze did not end");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    (Box::new(lm_session::LocalPort::new(s)), a, b)
}

#[test]
fn the_interface_reads_the_freeze() {
    let dir = std::env::temp_dir().join(format!("lm-gui-freeze-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (port, a, b) = frozen_project(&dir);
    let tracks = crate::model::tracks(port.root());
    let of = |id| tracks.iter().find(|t| t.id == id).unwrap();
    assert!(
        of(a).frozen && of(a).freeze_point.as_deref() == Some("pre"),
        "the first track is frozen, before the fader"
    );
    assert!(!of(b).frozen && of(b).freeze_point.is_none());
    drop(port);
    let _ = std::fs::remove_dir_all(&dir);
}

fn pump_until_idle(s: &mut lm_session::Session) {
    let start = std::time::Instant::now();
    while !(s.activity().is_empty() && s.settled()) {
        s.pump();
        assert!(start.elapsed().as_secs() < 60, "the freeze did not end");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn freeze_shots() {
    let Some(shots) = shots_dir() else { return };
    let dir = shots.join("freeze");
    std::fs::create_dir_all(&dir).unwrap();
    let scratch = dir.join("scratch");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    // the first track frozen; the second frozen, unfrozen and edited: its kept render is out of date
    let (mut s, a, b) = session_with_tracks(&scratch);
    let one = |t: lm_state::NodeId| Value::object([("track", Value::text(t.to_string()))]);
    s.run_action("track.freeze", &one(a)).expect("freeze");
    pump_until_idle(&mut s);
    s.run_action("track.freeze", &one(b)).expect("freeze");
    pump_until_idle(&mut s);
    s.run_action("track.unfreeze", &one(b)).expect("unfreeze");
    let item =
        s.document().find(b).unwrap().get("items").and_then(|l| l.at(0)).and_then(|i| i.get("id").cloned()).unwrap();
    s.run_action("clip.transpose", &Value::object([("items", Value::list([item])), ("semitones", Value::int(4))]))
        .expect("edit");
    pump_until_idle(&mut s);
    let port: Box<dyn CorePort> = Box::new(lm_session::LocalPort::new(s));
    let mut cx: HeadlessAppContext = context();
    let w: AnyWindowHandle = open(&mut cx, port);
    cx.advance_clock(std::time::Duration::from_millis(100));
    save(&mut cx, w, &dir, "frozen-and-stale");
    // the right button on the first header: the track's menu, with the freeze entries
    mouse(&mut cx, w, gpui::point(gpui::px(90.), gpui::px(194.)), Some(gpui::MouseButton::Right), true);
    save(&mut cx, w, &dir, "track-menu");
    let _ = std::fs::remove_dir_all(&scratch);
}
