//! The instrument window and the instrument explorer drawn offscreen (like `shots`): every instrument the user can
//! add, in its window, and the explorer's cards. Runs only with `LM_SHOTS=<folder>` set.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyWindowHandle, AppContext, Entity, HeadlessAppContext, px, size};
use gpui_component::Root;
use lm_port::{CorePort, EditOp, Label, Ref, Value};

use crate::screens::Screen;
use crate::workspace::{self, Workspace};

fn shots_dir() -> Option<PathBuf> {
    std::env::var_os("LM_SHOTS").map(PathBuf::from)
}

fn context() -> HeadlessAppContext {
    let text = Arc::new(gpui_apple::AppleTextSystem::new());
    HeadlessAppContext::with_platform(text, Arc::new(()), || gpui_platform::current_headless_renderer())
}

/// A real session with one instrument track on `plugin` (and its state); the track's id
fn port_with(root: &std::path::Path, plugin: &str, state: Option<Value>) -> (Box<dyn CorePort>, lm_port::NodeId) {
    let config = lm_session::SessionConfig::headless(root.join("untitled")).expect("config");
    let session = lm_session::Session::new(config).expect("a session");
    let mut port = lm_session::LocalPort::new(session);
    let instrument =
        Value::object([("plugin", Value::text(plugin)), ("state", state.unwrap_or_else(Value::empty_object))]);
    let node = Value::object([("name", Value::text(plugin)), ("instrument", instrument)]);
    let index = crate::model::tracks(port.root()).len();
    let op = EditOp::Insert { temp: 0, parent: Ref::Id(lm_port::ROOT), list: "tracks".into(), index, node };
    let _ = port.apply(Label::new("Add instrument track"), vec![op]);
    let track = crate::model::tracks(port.root()).last().expect("the track").id;
    (Box::new(port), track)
}

fn open_window(
    cx: &mut HeadlessAppContext,
    port: Box<dyn CorePort>,
    w: f32,
    h: f32,
) -> (AnyWindowHandle, Entity<Workspace>) {
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p = Some(port);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let s2 = slot.clone();
    let handle = cx
        .open_window(size(px(w), px(h)), move |window, cx| {
            let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
            *s2.borrow_mut() = Some(ws.clone());
            cx.new(|cx| Root::new(ws, window, cx))
        })
        .expect("the window opens");
    cx.run_until_parked();
    let ws = slot.borrow_mut().take().unwrap();
    (handle.into(), ws)
}

/// The instrument window of a track with `plugin`, saved as `name.png`
fn instrument_shot(dir: &std::path::Path, name: &str, plugin: &str, state: Option<Value>) {
    let scratch = dir.join("scratch").join(name);
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let mut cx = context();
    let (port, track) = port_with(&scratch, plugin, state);
    let (w, ws) = open_window(&mut cx, port, 1500., 1000.);
    cx.update_window(w, |_, window, cx| {
        ws.update(cx, |ws, cx| ws.open(Screen::Instrument, Some(track), window, cx));
    })
    .expect("the window");
    cx.run_until_parked();
    super::shots::save(&mut cx, w, dir, name);
    let _ = std::fs::remove_dir_all(&scratch);
}

/// Every instrument of the explorer in its window (LM_SHOTS): `instrument-<id>.png`; the Baixo LM in two models
#[test]
fn instrument_windows() {
    let Some(dir) = shots_dir() else { return };
    let dir = dir.join("windows");
    std::fs::create_dir_all(&dir).unwrap();
    let model = |m: &str| Some(Value::object([("model", Value::text(m))]));
    instrument_shot(&dir, "baixo-lm", "baixo-lm", None);
    instrument_shot(&dir, "baixo-lm-jazz", "baixo-lm", model("jazz"));
    instrument_shot(&dir, "baixo-lm-stingray", "baixo-lm", model("stingray"));
    for id in [
        "cmtanalogue",
        "lb302",
        "monstro",
        "tripleoscillator",
        "bitinvader",
        "cmtphasemod",
        "organic",
        "watsyn",
        "xpressive",
        "zyn",
        "cmtorgan",
        "chaososc",
        "sampler",
        "slicert",
        "kicker",
        "syndrum",
        "freeboy",
        "nes",
        "opulenz",
        "sid",
        "sfxr",
        "mallets",
        "vibed",
    ] {
        instrument_shot(&dir, id, id, None);
    }
    let format = |f: &str| Some(Value::object([("format", Value::text(f))]));
    instrument_shot(&dir, "sampler-audio", "sampler", format("audio"));
    instrument_shot(&dir, "sampler-sf2", "sampler", format("sf2"));
    instrument_shot(&dir, "sampler-pads", "sampler", format("pads"));
}

/// The instrument explorer's cards, a shot for each subcategory (LM_SHOTS): `cards-<category>-<sub>.png`
#[test]
fn explorer_cards() {
    let Some(dir) = shots_dir() else { return };
    let dir = dir.join("cards");
    std::fs::create_dir_all(&dir).unwrap();
    // (run with LM_PICKER=1: the pictures are drawn before the first frame, nobody looks at the window until it is
    // captured)
    let scratch = dir.join("scratch");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let mut cx = context();
    let config = lm_session::SessionConfig::headless(scratch.join("untitled")).expect("config");
    let port: Box<dyn CorePort> =
        Box::new(lm_session::LocalPort::new(lm_session::Session::new(config).expect("a session")));
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let core = cx.update(|cx| cx.new(|cx| crate::core::Core::new(port, cx)));
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let s2 = slot.clone();
    let handle = cx
        .open_window(
            size(px(crate::screens::effect_picker::WINDOW_W), px(crate::screens::effect_picker::WINDOW_H)),
            move |window, cx| {
                let p = cx.new(|cx| {
                    crate::screens::effect_picker::EffectPicker::new(
                        core.clone(),
                        crate::screens::effect_picker::Target::NewTrack,
                        window,
                        cx,
                    )
                });
                *s2.borrow_mut() = Some(p.clone());
                cx.new(|cx| Root::new(p, window, cx))
            },
        )
        .expect("the window opens");
    cx.run_until_parked();
    let picker = slot.borrow_mut().take().unwrap();
    let w: AnyWindowHandle = handle.into();
    let folders = picker.read_with(&cx, |p, _| p.folder_list());
    for (cat, _, _) in folders.iter().map(|f| (f.0.clone(), 0, 0)) {
        let subs = picker.read_with(&cx, |p, _| p.sub_list(&cat));
        for sub in subs.iter().map(|s| s.0.clone()) {
            picker.update(&mut cx, |p, cx| p.choose_sub(&cat, &sub, cx));
            cx.run_until_parked();
            super::shots::save(&mut cx, w, &dir, &format!("cards-{cat}-{sub}"));
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
}

// ---- the faces of the instruments the user can add -----------------------------------------------------------------

use gpui::{TestAppContext, VisualTestContext};

use crate::core::Core;
use crate::model;

fn core_of(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<Core> {
    ws.read_with(cx, |ws, _| ws.core.clone())
}

/// A track with `plugin` made on the real session of the window, the instrument window opened on it
fn open_instrument(ws: &Entity<Workspace>, cx: &mut VisualTestContext, plugin: &str) -> lm_port::NodeId {
    let core = core_of(ws, cx);
    let instrument = Value::object([("plugin", Value::text(plugin)), ("state", Value::empty_object())]);
    let node = Value::object([("name", Value::text(plugin)), ("instrument", instrument)]);
    let index = core.read_with(cx, |c, _| model::tracks(c.port().root()).len());
    let op = EditOp::Insert { temp: 0, parent: Ref::Id(lm_port::ROOT), list: "tracks".into(), index, node };
    core.update(cx, |c, _| {
        let _ = c.port_mut().apply(Label::new("Add instrument track"), vec![op]);
    });
    let track = core.read_with(cx, |c, _| model::tracks(c.port().root()).last().expect("the track").id);
    ws.update_in(cx, |ws, window, cx| ws.open(Screen::Instrument, Some(track), window, cx));
    cx.run_until_parked();
    track
}

/// The Baixo LM's window shows the whole face: the panel is in the window, not cut off by its right edge, and the
/// window does not keep redrawing while nothing moves
#[gpui::test]
fn the_baixo_lm_window_shows_its_face_whole_and_is_idle(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("baixo-face");
    let (ws, cx) = crate::tests_app::open_real(cx, &song);
    open_instrument(&ws, cx, "baixo-lm");
    // the instrument is built and installed on worker threads, in real time (GPUI's clock does not move them): the
    // window is idle only once the core shows no operation running (a late arrival redraws the window, rightly)
    let core = core_of(&ws, cx);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !core.read_with(cx, |c, _| c.port().activity().is_empty()) {
        assert!(std::time::Instant::now() < end, "the Baixo LM does not finish loading");
        std::thread::yield_now();
        cx.executor().advance_clock(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    // (the width the dock gives is measured on a frame and the zoom follows on the next)
    for _ in 0..3 {
        cx.executor().advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
    }
    let face = cx.debug_bounds("panel-baixo-lm").expect("the Baixo LM's face is drawn");
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(face.right() <= viewport.width, "the face is cut by the window's edge: {face:?} in {viewport:?}");
    assert!(face.size.width > gpui::px(300.), "{face:?}");
    // idle: after the frames settle, nothing asks for another one
    let before = crate::screens::instrument::RENDERS.with(std::cell::Cell::get);
    for _ in 0..4 {
        cx.executor().advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
    }
    let after = crate::screens::instrument::RENDERS.with(std::cell::Cell::get);
    assert!(after - before <= 2, "an idle window keeps redrawing: {before} -> {after}");
}

/// Every instrument of the explorer has its own face in the instrument window and its own picture on its card: the
/// Sampler's ways to start have the Sampler's face (in their own source), and the fixtures are not listed
#[gpui::test]
fn every_instrument_of_the_explorer_has_a_face_and_a_card_picture(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("instrument-faces");
    let (_ws, cx) = crate::tests_app::open_real(cx, &song);
    super::click(cx, "add-instrument-track");
    let picker = cx.update(|_, app| crate::screens::effect_picker::current(app)).expect("the explorer is open").0;
    let ids = picker.read_with(cx, |p, _| p.shown_ids());
    assert!(ids.len() > 40, "{ids:?}");
    let mut missing = Vec::new();
    for id in &ids {
        let plugin = id.split('/').next().unwrap_or(id);
        if !lm_gui_plugins::has_panel(plugin) {
            missing.push(format!("{id}: no face"));
        }
        if !lm_gui_plugins::thumbs::has_faceplate(plugin) {
            missing.push(format!("{id}: no card picture"));
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
    assert!(!ids.iter().any(|i| i == "testsine" || i == "modeling-test"), "the fixtures are hidden");
}
