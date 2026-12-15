//! The one view the window shows above everything else, scrim included: the file dialog, the server picker, the
//! question asked when the window closes. At most one at a time (a new one replaces the old: the old is dropped, which
//! is a cancel for it). It belongs to a window: the one that asked (a detached window asking for a file gets its dialog
//! in that window). Above the modals, so a screen that asks for a file or a server stays where it was.

use gpui::{AnyView, AnyWindowHandle, App, Global, Window};

#[derive(Default)]
struct Overlay(Option<(AnyWindowHandle, AnyView)>);
impl Global for Overlay {}

/// Shows `view` over the window `at`
pub fn show(at: AnyWindowHandle, view: AnyView, cx: &mut App) {
    let old = cx.try_global::<Overlay>().and_then(|o| o.0.as_ref().map(|(h, _)| *h));
    cx.set_global(Overlay(Some((at, view))));
    refresh(old, cx);
    refresh(Some(at), cx);
}

/// The view to draw over `window`, when there is one for it
pub fn current(window: &Window, cx: &App) -> Option<AnyView> {
    let me = window.window_handle();
    cx.try_global::<Overlay>().and_then(|o| o.0.as_ref()).filter(|(h, _)| *h == me).map(|(_, v)| v.clone())
}

/// The view shown, whatever the window (the tests)
#[cfg(test)]
pub fn any(cx: &App) -> Option<AnyView> {
    cx.try_global::<Overlay>().and_then(|o| o.0.as_ref()).map(|(_, v)| v.clone())
}

/// Takes the view away; true when there was one
pub fn dismiss(cx: &mut App) -> bool {
    let had = cx.try_global::<Overlay>().and_then(|o| o.0.as_ref().map(|(h, _)| *h));
    if had.is_some() {
        cx.set_global(Overlay(None));
        cx.defer(move |cx| refresh(had, cx));
    }
    had.is_some()
}

/// The window draws again (the overlay changed; a window that is not the workspace's is not notified by the dialog)
fn refresh(at: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(h) = at {
        let _ = h.update(cx, |_, window, _| window.refresh());
    }
}
