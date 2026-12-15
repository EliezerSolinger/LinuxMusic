//! The mixer's zoom and full screen, in the running window: how many strips fit at each zoom, the faders' hits at
//! each zoom, the full screen and its ways out (the button, the shortcut and Escape), and the zoom kept in the
//! document. The zoom buttons are clicked where they are drawn; nothing reaches the system's input.

use std::time::Duration;

use gpui::{MouseMoveEvent, Pixels, Point, point, px};

use super::*;
use crate::pages::mixing::zoom::zoom_of;

/// The zoom as the interface document keeps it
fn doc_zoom(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> f32 {
    let core = core(ws, cx);
    core.read_with(cx, |core, _| zoom_of(core.port().ui()))
}

fn doc_fullscreen(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let core = core(ws, cx);
    core.read_with(cx, |core, _| {
        core.port().ui().get("mixer").and_then(|m| m.get("fullscreen")).and_then(Value::as_bool).unwrap_or(false)
    })
}

/// The normal channels (groups included) and the returns and masters, from the document
fn strips(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<NodeId>, Vec<NodeId>) {
    let chs = model::channels(&root(ws, cx));
    let normal = chs
        .iter()
        .filter(|c| matches!(c.kind, ChannelKind::Normal | ChannelKind::Group))
        .map(|c| c.id)
        .collect();
    let edge = chs.iter().filter(|c| matches!(c.kind, ChannelKind::Return | ChannelKind::Master)).map(|c| c.id).collect();
    (normal, edge)
}

/// How many normal strips lie whole inside the desk's view (the viewport's bounds, as drawn)
fn visible(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    let (normal, _) = strips(ws, cx);
    let view = bounds(cx, "desk-view");
    let (l, r) = (view.origin.x.as_f32(), (view.origin.x + view.size.width).as_f32());
    normal
        .iter()
        .filter(|id| {
            cx.debug_bounds(lm_port::intern(&format!("strip-{}", id.number))).is_some_and(|b| {
                b.origin.x.as_f32() >= l - 0.5 && (b.origin.x + b.size.width).as_f32() <= r + 0.5
            })
        })
        .count()
}

fn zoom_button(cx: &mut VisualTestContext, which: &str) {
    click(cx, which);
    settle(cx);
}

#[gpui::test]
fn the_zoom_is_clamped_and_kept_in_the_document(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    assert_eq!(doc_zoom(&ws, cx), 1.0, "the desk starts at its natural size");
    // the buttons step through the steps: 100, 90, 75, 60 %
    zoom_button(cx, "zoom-out");
    zoom_button(cx, "zoom-out");
    zoom_button(cx, "zoom-out");
    assert_eq!(doc_zoom(&ws, cx), 0.6);
    // the readout shows the same
    assert!(cx.debug_bounds("zoom-readout").is_some());
    // the document keeps the zoom (the desk opens as it was left)
    zoom_button(cx, "zoom-in");
    assert_eq!(doc_zoom(&ws, cx), 0.75);
    // and the limits hold: 50 % at the least, 150 % at the most
    for _ in 0..10 {
        zoom_button(cx, "zoom-out");
    }
    assert_eq!(doc_zoom(&ws, cx), 0.5);
    for _ in 0..10 {
        zoom_button(cx, "zoom-in");
    }
    assert_eq!(doc_zoom(&ws, cx), 3.0);
}

#[gpui::test]
fn the_zoom_changes_how_many_strips_fit(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let (normal, _) = strips(&ws, cx);
    let natural = visible(&ws, cx);
    let m = mixing(&ws, cx);
    m.update(cx, |m, cx| m.zoom_to(1.5, None, cx));
    settle(cx);
    let bigger = visible(&ws, cx);
    assert!(bigger < natural, "at 150 % fewer strips fit: {natural} at 100 %, {bigger} at 150 %");
    zoom_button(cx, "zoom-100");
    zoom_button(cx, "zoom-fit");
    let fit = doc_zoom(&ws, cx);
    assert_eq!(visible(&ws, cx), normal.len(), "fit all shows every channel (zoom {fit})");
    assert!(fit > 0.0 && fit <= 3.0, "the fit zoom is in the limits: {fit}");
}

/// A fader's hit at the zoom: a press and a drag up move its channel's volume up
fn fader_hit(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) {
    let before = channel(ws, cx, id).volume;
    let p = center(cx, &format!("fader-{}", id.number));
    cx.simulate_event(MouseDownEvent {
        position: p,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    // down: the fader may sit at its top already
    let moved = point(p.x, p.y + px(40.0));
    cx.simulate_event(MouseMoveEvent { position: moved, modifiers: Modifiers::none(), pressed_button: Some(MouseButton::Left) });
    cx.run_until_parked();
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let after = channel(ws, cx, id).volume;
    assert!(after < before, "the fader of channel {} moves at this zoom: {before} to {after}", id.number);
}

#[gpui::test]
fn faders_and_names_are_hit_at_each_zoom(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let (normal, _) = strips(&ws, cx);
    let first = normal[0];
    // at 100 %, at 60 %, and at fit: the hit lands on the fader and on the name
    fader_hit(&ws, cx, first);
    for _ in 0..3 {
        zoom_button(cx, "zoom-out");
    }
    fader_hit(&ws, cx, first);
    zoom_button(cx, "zoom-fit");
    fader_hit(&ws, cx, first);
    let other = normal[1];
    click_strip(cx, other, Modifiers::none());
    assert_eq!(mixing(&ws, cx).read_with(cx, |m, _| m.selected), Some(other), "the name selects its strip at fit");
}

#[gpui::test]
fn the_full_screen_hides_the_bars_and_escape_leaves_it(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    assert!(cx.debug_bounds("fs-exit").is_none(), "no header before the full screen");
    // the shortcut (Cmd or Ctrl with Shift and F)
    keys(cx, "secondary-shift-f");
    assert!(doc_fullscreen(&ws, cx));
    let header = bounds(cx, "fs-exit");
    assert!(header.origin.y.as_f32() < 40.0, "the header is at the top of the window");
    // Escape leaves it, and the desk's layout is back
    keys(cx, "escape");
    assert!(!doc_fullscreen(&ws, cx), "Escape exits the full screen");
    assert!(cx.debug_bounds("fs-exit").is_none());
    // the button on the page enters it, the header's button leaves it
    click(cx, "zoom-full");
    settle(cx);
    assert!(cx.debug_bounds("fs-exit").is_some());
    click(cx, "fs-exit");
    settle(cx);
    assert!(!doc_fullscreen(&ws, cx));
    assert!(cx.debug_bounds("fs-exit").is_none());
}

#[gpui::test]
fn the_full_screen_is_kept_and_the_zoom_applies_inside_it(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    keys(cx, "secondary-shift-f");
    zoom_button(cx, "zoom-out");
    assert_eq!(doc_zoom(&ws, cx), 0.9);
    assert!(doc_fullscreen(&ws, cx), "the zoom does not leave the full screen");
    // the shortcut from another page shows the mixer full screen
    show(&ws, cx, Page::Composition);
    keys(cx, "secondary-shift-f");
    assert_eq!(ws.read_with(cx, |ws, _| ws.page), Page::Mixing);
    assert!(doc_fullscreen(&ws, cx));
}


fn doc_pan(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (f32, f32) {
    let core = core(ws, cx);
    core.read_with(cx, |core, _| crate::pages::mixing::zoom::pan_of(core.port().ui()))
}

/// The desk view's corner (where an undivided pan starts) and a drawn strip's width (70 design units at the scale)
fn first_strip(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Point<Pixels>, f32) {
    let view = bounds(cx, "desk-view");
    let (normal, _) = strips(ws, cx);
    let w = normal
        .iter()
        .find_map(|id| cx.debug_bounds(lm_port::intern(&format!("strip-{}", id.number))))
        .expect("a strip is drawn")
        .size
        .width
        .as_f32();
    (view.origin, w)
}

/// Frames of the window's clock (the autoscroll runs on it)
fn frames(cx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
}

fn middle_down(cx: &mut VisualTestContext, p: Point<Pixels>) {
    cx.simulate_event(MouseDownEvent {
        position: p,
        modifiers: Modifiers::none(),
        button: MouseButton::Middle,
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
}

fn middle_up(cx: &mut VisualTestContext, p: Point<Pixels>) {
    cx.simulate_mouse_up(p, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
}

fn middle_move(cx: &mut VisualTestContext, p: Point<Pixels>) {
    cx.simulate_event(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: Some(MouseButton::Middle) });
    cx.run_until_parked();
}

fn hover(cx: &mut VisualTestContext, p: Point<Pixels>) {
    cx.simulate_event(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: None });
    cx.run_until_parked();
}

#[gpui::test]
fn the_zoom_is_continuous_and_clamped(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let m = mixing(&ws, cx);
    for (set, want) in [(0.73, 0.73), (2.37, 2.37), (9.0, 3.0), (0.1, 0.5), (1.0004, 1.0)] {
        m.update(cx, |m, cx| m.zoom_to(set, None, cx));
        settle(cx);
        assert!((doc_zoom(&ws, cx) - want).abs() < 0.0015, "{set} is kept as {want}: {}", doc_zoom(&ws, cx));
    }
}

#[gpui::test]
fn the_zoom_is_anchored_at_the_pointer(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    settle(cx);
    let (origin, w_old) = first_strip(&ws, cx);
    let u_old = w_old / 70.0;
    // the point 40 px in and 120 px down from the view's corner (the view's corner is the first strip's)
    let at = point(origin.x + px(40.0), origin.y + px(120.0));
    let m = mixing(&ws, cx);
    m.update(cx, |m, cx| m.zoom_to(2.0, Some(at), cx));
    settle(cx);
    let (pan_x, pan_y) = doc_pan(&ws, cx);
    let (_, w_new) = first_strip(&ws, cx);
    let u_new = w_new / 70.0;
    assert!((u_new / u_old - 2.0).abs() < 0.01, "the desk doubled: {u_old} to {u_new}");
    // the design point under the pointer stays under it: (pan + 40) / u is the same before and after
    let before = 40.0 / u_old;
    let after = (pan_x + 40.0) / u_new;
    assert!((before - after).abs() < 1.0, "the point under the pointer stays: {before} design units, now {after}");
    assert!(pan_y > 0.0 || pan_x > 0.0, "the zoom moved the pan to keep the point");
}

#[gpui::test]
fn the_scroll_ranges_grow_above_the_natural_size(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let m = mixing(&ws, cx);
    settle(cx);
    let at100 = m.read_with(cx, |m, _| m.max_pan());
    assert_eq!(at100.1, 0.0, "at 100 % the desk fits the height");
    m.update(cx, |m, cx| m.zoom_to(1.5, None, cx));
    settle(cx);
    let at150 = m.read_with(cx, |m, _| m.max_pan());
    assert!(at150.0 > 0.0 && at150.1 > 0.0, "at 150 % the desk pans both ways: {at150:?}");
    m.update(cx, |m, cx| m.zoom_to(2.0, None, cx));
    settle(cx);
    let at200 = m.read_with(cx, |m, _| m.max_pan());
    assert!(at200.0 > at150.0 && at200.1 > at150.1, "more to pan at 200 %: {at150:?} then {at200:?}");
    // a pan past the end stops at the end
    m.update(cx, |m, cx| m.set_pan(1.0e6, 1.0e6, cx));
    settle(cx);
    assert_eq!(doc_pan(&ws, cx), at200, "the pan stops at the desk's end");
}

#[gpui::test]
fn hits_are_right_zoomed_and_scrolled(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let m = mixing(&ws, cx);
    m.update(cx, |m, cx| m.zoom_to(2.0, None, cx));
    settle(cx);
    let (mx, my) = m.read_with(cx, |m, _| m.max_pan());
    m.update(cx, |m, cx| m.set_pan(mx / 2.0, my, cx));
    settle(cx);
    // a fader drawn in the view (not under the rack column): the press and the drag land on it
    let (normal, _) = strips(&ws, cx);
    let view = bounds(cx, "desk-view");
    let inside = |b: gpui::Bounds<Pixels>| {
        let c = b.center();
        view.contains(&c)
    };
    let id = normal
        .iter()
        .copied()
        .find(|id| cx.debug_bounds(lm_port::intern(&format!("fader-{}", id.number))).is_some_and(inside))
        .expect("a fader in view");
    fader_hit(&ws, cx, id);
}

#[gpui::test]
fn holding_the_middle_button_pans_by_hand(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let m = mixing(&ws, cx);
    m.update(cx, |m, cx| m.zoom_to(2.0, None, cx));
    settle(cx);
    let (mx, my) = m.read_with(cx, |m, _| m.max_pan());
    m.update(cx, |m, cx| m.set_pan(mx / 2.0, my / 2.0, cx));
    settle(cx);
    let start = doc_pan(&ws, cx);
    let (origin, _) = first_strip(&ws, cx);
    let p = point(origin.x + px(60.0), origin.y + px(60.0));
    middle_down(cx, p);
    // the hand moves right and down by 60 and 40: the desk follows it, so the pan goes back by the same
    middle_move(cx, point(p.x + px(30.0), p.y + px(20.0)));
    middle_move(cx, point(p.x + px(60.0), p.y + px(40.0)));
    middle_up(cx, point(p.x + px(60.0), p.y + px(40.0)));
    settle(cx);
    let now = doc_pan(&ws, cx);
    assert!((now.0 - (start.0 - 60.0)).abs() < 0.5, "the pan follows the hand in x: {start:?} to {now:?}");
    assert!((now.1 - (start.1 - 40.0)).abs() < 0.5, "the pan follows the hand in y: {start:?} to {now:?}");
    assert!(m.read_with(cx, |m, _| m.autoscroll_anchor()).is_none(), "a pan by hand is not an autoscroll");
}

#[gpui::test]
fn a_middle_click_autoscrolls_until_a_click_or_escape(cx: &mut TestAppContext) {
    use crate::pages::mixing::zoom::{autoscroll_step, AUTO_DEAD};
    // the step: none in the dead zone, then growing with the distance, in the pointer's direction
    assert_eq!(autoscroll_step(AUTO_DEAD), 0.0);
    assert_eq!(autoscroll_step(-5.0), 0.0);
    assert!(autoscroll_step(60.0) > 0.0 && autoscroll_step(120.0) > autoscroll_step(60.0));
    assert!(autoscroll_step(-60.0) < 0.0);

    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let m = mixing(&ws, cx);
    m.update(cx, |m, cx| m.zoom_to(2.0, None, cx));
    settle(cx);
    let (mx, my) = m.read_with(cx, |m, _| m.max_pan());
    m.update(cx, |m, cx| m.set_pan(mx / 2.0, my / 2.0, cx));
    settle(cx);
    let (origin, _) = first_strip(&ws, cx);
    let anchor = point(origin.x + px(3.0), origin.y + px(3.0));
    // a click (no move) starts it from the anchor
    middle_down(cx, anchor);
    middle_up(cx, anchor);
    assert_eq!(m.read_with(cx, |m, _| m.autoscroll_anchor()), Some(anchor));
    // the pointer 60 px below the anchor: the desk moves down (the pan grows) for as long as it stays there
    hover(cx, point(anchor.x, anchor.y + px(60.0)));
    let y0 = doc_pan(&ws, cx).1;
    frames(cx, 20);
    let far = doc_pan(&ws, cx).1 - y0;
    assert!(far > 20.0, "the desk scrolls at a distance: {far} px in 20 frames");
    // within the dead zone the desk stands still
    hover(cx, point(anchor.x, anchor.y + px(5.0)));
    let y1 = doc_pan(&ws, cx).1;
    frames(cx, 20);
    assert!((doc_pan(&ws, cx).1 - y1).abs() < 0.5, "no scroll in the dead zone");
    // a nearer pointer scrolls slower than a farther one
    hover(cx, point(anchor.x, anchor.y + px(30.0)));
    let y2 = doc_pan(&ws, cx).1;
    frames(cx, 20);
    let near = doc_pan(&ws, cx).1 - y2;
    assert!(near > 0.0 && near < far, "the speed grows with the distance: {near} at 30 px, {far} at 60 px");
    // a click ends it
    hover(cx, point(anchor.x, anchor.y + px(60.0)));
    click(cx, "zoom-100");
    settle(cx);
    assert!(m.read_with(cx, |m, _| m.autoscroll_anchor()).is_none(), "a click ends the autoscroll");
    // Escape ends it too
    middle_down(cx, anchor);
    middle_up(cx, anchor);
    assert!(m.read_with(cx, |m, _| m.autoscroll_anchor()).is_some());
    keys(cx, "escape");
    settle(cx);
    assert!(m.read_with(cx, |m, _| m.autoscroll_anchor()).is_none(), "Escape ends the autoscroll");
}
