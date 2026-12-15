//! Screenshots of the mixer's visual fixes (docs/mixagem-auditoria.md), at 1920x1080 so the strips show at 100 %.
//! Rendered offscreen like tests/shots.rs; runs only with `LM_SHOTS=<folder>` set, and writes one PNG per state.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, AppContext, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point, px, size,
};
use gpui_component::Root;
use lm_port::CorePort;
use lm_port_fake::{Config, FakePort};

use crate::workspace::{self, Workspace};

fn shots_dir() -> Option<PathBuf> {
    std::env::var_os("LM_SHOTS").map(PathBuf::from)
}

fn fake_port() -> Box<dyn CorePort> {
    Box::new(FakePort::new(Config { tracks: 12, slow_delay: None, slow_track: usize::MAX }).expect("the demo project"))
}

/// The program's window at 1920x1080 (never shown), its first frames run
fn open_big(cx: &mut HeadlessAppContext) -> AnyWindowHandle {
    let port = fake_port();
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p = Some(port);
    let handle = cx
        .open_window(size(px(1920.), px(1080.)), move |window, cx| {
            let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
            cx.new(|cx| Root::new(ws, window, cx))
        })
        .expect("the window opens");
    cx.run_until_parked();
    handle.into()
}

/// One press and release at a point, dispatched to the window (in-process; nothing reaches the system)
fn press(cx: &mut HeadlessAppContext, w: AnyWindowHandle, at: Point<Pixels>) {
    for down in [true, false] {
        let button = MouseButton::Left;
        let event = if down {
            PlatformInput::MouseDown(MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button,
                click_count: 1,
                first_mouse: false,
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent { position: at, modifiers: Modifiers::none(), button, click_count: 1 })
        };
        cx.update_window(w, |_, window, cx| window.dispatch_event(event, cx)).expect("the window takes the event");
        cx.run_until_parked();
    }
}

#[test]
fn mixer_fix_shots() {
    let Some(dir) = shots_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let mut cx = super::shots::context();
    let w = open_big(&mut cx);
    cx.update_window(w, |_, window, cx| window.dispatch_action(Box::new(crate::actions::ShowMixing), cx))
        .expect("the window takes the action");
    cx.run_until_parked();
    super::shots::save(&mut cx, w, &dir, "mix-fix-desk");
    // the Ø of the first channel (its button at the top of the input section), pressed in-process: the phase is
    // inverted, so the lit lamp beside the button shows it
    press(&mut cx, w, point(px(201.), px(151.)));
    super::shots::save(&mut cx, w, &dir, "mix-fix-desk-phase");
}
