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
    let instrument = Value::object([
        ("plugin", Value::text(plugin)),
        ("state", state.unwrap_or_else(Value::empty_object)),
    ]);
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

#[test]
fn baixo_lm_window() {
    let Some(dir) = shots_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    instrument_shot(&dir, "baixo-lm", "baixo-lm", None);
}
