//! The desk's zoom, its pan and the mixer's full screen. The desk's natural size is the one that fits the page's height
//! (100 %). The zoom is continuous from 50 % to 300 %: Ctrl (Cmd) with the wheel, a pinch, the buttons, or a typed
//! value. It is anchored at the pointer, so the point under the pointer stays under it. Above the natural size the
//! desk is larger than its view and pans in both directions: the wheel and the trackpad, a middle-button drag (the
//! desk follows the hand), and a middle click, which starts an autoscroll from its anchor until a click or Escape.
//! The zoom and the pan are kept in the interface document (`mixer.zoom`, `mixer.panX`, `mixer.panY`).

use std::time::Duration;

use gpui::{
    App, ClickEvent, Context, Div, InteractiveElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, Point, Pixels, ScrollEvent, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use lm_port::{PathStep, Value};

use super::{CTX, MixingPage, ssl};
use crate::keymap;
use crate::model::ChannelKind;
use crate::ui::{THEME, button, c, text_entry, tr};

/// The zoom's limits (1.0 is the natural size) and the steps the buttons take
pub(crate) const ZOOM_MIN: f32 = 0.5;
pub(crate) const ZOOM_MAX: f32 = 3.0;
const STEPS: [f32; 10] = [0.5, 0.6, 0.75, 0.9, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0];
/// The full screen's header, in pixels
pub(crate) const FS_HEAD_H: f32 = 28.0;
/// The autoscroll's dead zone around its anchor (px), and its speed: pixels per frame for each pixel past the zone
pub(crate) const AUTO_DEAD: f32 = 10.0;
const AUTO_SPEED: f32 = 0.12;
/// A middle press that moves further than this (px) is a pan by hand, not a click
const DRAG_SLOP: f32 = 4.0;

/// The zoom as the interface document keeps it (1.0 when nothing is kept), within the limits
pub fn zoom_of(ui: &Value) -> f32 {
    ui.get("mixer")
        .and_then(|m| m.get("zoom"))
        .and_then(Value::as_real)
        .map_or(1.0, |z| (z as f32).clamp(ZOOM_MIN, ZOOM_MAX))
}

/// The pan as the interface document keeps it, in pixels (0, 0 when nothing is kept)
pub fn pan_of(ui: &Value) -> (f32, f32) {
    let m = ui.get("mixer");
    let get = |k: &str| m.and_then(|m| m.get(k)).and_then(Value::as_real).unwrap_or(0.0) as f32;
    (get("panX").max(0.0), get("panY").max(0.0))
}

/// The desk's geometry at a scale: the strips (the ghost included), the returns and the masters in a row, the room
/// they leave in the view, and how far the desk pans
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    /// a strip's width and a master's width
    pub sw: f32,
    pub mw: f32,
    /// the room between the ghost and the returns when the strips do not fill the view
    pub spacer: f32,
    /// the desk's height (the view's when it fits: the big fader takes the rest)
    pub content_h: f32,
    pub max_x: f32,
    pub max_y: f32,
}

/// The layout at scale `u` for `n` normal channels (the ghost is one more), `r` returns and `m` masters, in a view
/// `vw` wide and `ih` high
pub(crate) fn layout(u: f32, n: usize, r: usize, m: usize, vw: f32, ih: f32) -> Layout {
    let sw = ssl::STRIP_W * u;
    let mw = ssl::MASTER_W * u;
    let used = (n + 1 + r) as f32 * sw + m as f32 * mw;
    let spacer = (vw - used).max(0.0);
    let content_w = used + spacer;
    let content_h = ih.max(ssl::FIXED_H * u + 40.0 * u + 9.0);
    Layout { sw, mw, spacer, content_h, max_x: (content_w - vw).max(0.0), max_y: (content_h - ih).max(0.0) }
}

/// The zoom at which `strips` (the ghost included), the returns and the masters fit a page `width` pixels wide beside
/// the rack column, the natural size being `natural_u`: what the fit button sets
pub(crate) fn fit_for_width(width: f32, strips: usize, returns: usize, masters: usize, natural_u: f32) -> f32 {
    let right = crate::screens::effect::RACK_OUTER_W + 14.0;
    let design = (strips + returns) as f32 * ssl::STRIP_W + masters as f32 * ssl::MASTER_W;
    let u = (width - right - 8.0) / design;
    (u / natural_u.max(0.01)).clamp(ZOOM_MIN, ZOOM_MAX)
}

/// The autoscroll's step for a distance from its anchor (px per frame): none in the dead zone, then growing with the
/// distance past it, in the direction of the pointer
pub(crate) fn autoscroll_step(d: f32) -> f32 {
    let a = d.abs();
    if a <= AUTO_DEAD { 0.0 } else { d.signum() * (a - AUTO_DEAD) * AUTO_SPEED }
}

impl MixingPage {
    /// The zoom now: 1.0 is the natural size of the desk
    pub(super) fn zoom(&self, cx: &App) -> f32 {
        zoom_of(self.core.read(cx).port().ui())
    }

    /// The pan now, in pixels (before the clamp to the desk's extent)
    pub fn pan(&self, cx: &App) -> (f32, f32) {
        pan_of(self.core.read(cx).port().ui())
    }

    /// The farthest the desk pans (x, y), as the last frame laid it out
    pub fn max_pan(&self) -> (f32, f32) {
        self.max_pan
    }

    /// Whether the mixer fills the window (the interface document's `mixer.fullscreen`)
    pub fn fullscreen(&self, cx: &App) -> bool {
        self.core
            .read(cx)
            .port()
            .ui()
            .get("mixer")
            .and_then(|m| m.get("fullscreen"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn toggle_fullscreen(&mut self, cx: &mut Context<Self>) {
        let on = !self.fullscreen(cx);
        self.set_fullscreen(on, cx);
    }

    pub fn set_fullscreen(&mut self, on: bool, cx: &mut Context<Self>) {
        self.write_mixer("fullscreen", Value::bool(on), cx);
    }

    fn write_mixer(&self, key: &'static str, v: Value, cx: &mut Context<Self>) {
        let path = vec![PathStep::key("mixer"), PathStep::key(key)];
        self.core.update(cx, |core, _| core.report(|pt| pt.set_ui(path, v)));
        cx.notify();
    }

    fn write_pan(&self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.write_mixer("panX", Value::real(x as f64).unwrap_or_default(), cx);
        self.write_mixer("panY", Value::real(y as f64).unwrap_or_default(), cx);
    }

    /// Brings a channel's strip into the view: the desk pans just far enough (the returns and the master are at the
    /// far end). The strip may be new (not in the last layout yet): the pan is clamped when the desk is laid out
    pub(super) fn reveal_strip(&mut self, id: lm_port::NodeId, cx: &mut Context<Self>) {
        let chs = super::channels(self.core.read(cx));
        let hidden = self.hidden(&chs);
        let normal: Vec<lm_port::NodeId> = chs
            .iter()
            .filter(|c| matches!(c.kind, ChannelKind::Normal | ChannelKind::Group) && !hidden.contains(&c.id))
            .map(|c| c.id)
            .collect();
        let (x, y) = self.pan(cx);
        let w = self.strip_w();
        let view = self.view_w;
        let want = match normal.iter().position(|c| *c == id) {
            Some(n) => {
                let (left, right) = (n as f32 * w, (n + 1) as f32 * w);
                if left < x {
                    left
                } else if right > x + view {
                    right - view
                } else {
                    x
                }
            }
            // a return or the master: the right end
            None => self.max_pan.0,
        };
        if (want - x).abs() > 0.5 {
            self.write_pan(want.max(0.0), y, cx);
        }
    }

    /// Pans the desk to (x, y) in pixels, within its extent
    pub fn set_pan(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.write_pan(x.clamp(0.0, self.max_pan.0), y.clamp(0.0, self.max_pan.1), cx);
    }

    /// Sets the zoom to any value within the limits, anchored at `at` (a window point, kept under the pointer) or,
    /// without one, at the view's corner. The pan follows the new size and stays within the desk's extent.
    pub fn zoom_to(&mut self, z: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let z = (z.clamp(ZOOM_MIN, ZOOM_MAX) * 1000.0).round() / 1000.0;
        let old_u = self.u.max(0.0001);
        let new_u = self.natural_u * z;
        let (x, y) = self.pan(cx);
        let (x2, y2) = match at {
            Some(p) => {
                let o = self.area.get().origin;
                let (lx, ly) = ((p.x - o.x).as_f32(), (p.y - o.y).as_f32());
                ((x + lx) / old_u * new_u - lx, (y + ly) / old_u * new_u - ly)
            }
            None => (x / old_u * new_u, y / old_u * new_u),
        };
        self.write_mixer("zoom", Value::real(z as f64).unwrap_or_default(), cx);
        let (n, r, m) = self.counts;
        let lay = layout(new_u, n, r, m, self.view_w, self.inner_h);
        self.max_pan = (lay.max_x, lay.max_y);
        self.write_pan(x2.clamp(0.0, lay.max_x), y2.clamp(0.0, lay.max_y), cx);
    }

    /// The view's centre, in window points: where the buttons zoom from
    fn centre(&self) -> Point<Pixels> {
        self.area.get().center()
    }

    /// The next step of the zoom up or down (the buttons)
    pub(super) fn zoom_step(&mut self, up: bool, cx: &mut Context<Self>) {
        let z = self.zoom(cx);
        let next = if up {
            STEPS.iter().copied().find(|s| *s > z + 0.001)
        } else {
            STEPS.iter().rev().copied().find(|s| *s < z - 0.001)
        };
        if let Some(n) = next {
            let at = Some(self.centre());
            self.zoom_to(n, at, cx);
        }
    }

    /// The zoom at which every channel (the ghost included) fits the page's width: the fit button
    pub(super) fn fit_zoom(&self, cx: &Context<Self>) -> Option<f32> {
        let chs = super::channels(self.core.read(cx));
        let hidden = self.hidden(&chs);
        let strips = chs
            .iter()
            .filter(|c| matches!(c.kind, ChannelKind::Normal | ChannelKind::Group) && !hidden.contains(&c.id))
            .count()
            + 1;
        let returns = chs.iter().filter(|c| c.kind == ChannelKind::Return).count();
        let masters = chs.iter().filter(|c| c.kind == ChannelKind::Master).count();
        let width = self.page.get().size.width.as_f32();
        (width > 0.0).then(|| fit_for_width(width, strips, returns, masters, self.natural_u))
    }

    pub(super) fn zoom_fit(&mut self, cx: &mut Context<Self>) {
        if let Some(z) = self.fit_zoom(cx) {
            let (_, y) = self.pan(cx);
            self.zoom_to(z, None, cx);
            self.set_pan(0.0, y, cx);
        }
    }

    /// Ctrl (Cmd on macOS) with the wheel zooms the desk, anchored at the pointer; the faders and knobs keep their own
    pub(super) fn on_zoom_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if keymap::pick_wheel(CTX, &["mix.desk.zoom"], &ev.modifiers).is_none() {
            return;
        }
        let dy = ev.delta.pixel_delta(px(16.0)).y.as_f32();
        if dy == 0.0 {
            return;
        }
        cx.stop_propagation();
        let z = self.zoom(cx) * (1.0 + dy / 300.0);
        self.zoom_to(z, Some(ev.position), cx);
    }

    /// A pinch on the trackpad: the zoom follows the fingers, anchored at the pinch's centre
    pub(super) fn on_pinch(&mut self, ev: &PinchEvent, cx: &mut Context<Self>) {
        let z = self.zoom(cx) * (1.0 + ev.delta);
        self.zoom_to(z, Some(ev.position), cx);
    }

    /// The wheel over the desk pans it: vertically when the desk is taller than the view and the wheel moves that way
    pub(super) fn on_pan_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let d = ev.delta.pixel_delta(px(16.0));
        let (dx, dy) = (d.x.as_f32(), d.y.as_f32());
        let (x, y) = self.pan(cx);
        if self.max_pan.1 > 0.0 && dy.abs() >= dx.abs() {
            self.set_pan(x, y - dy, cx);
        } else {
            let by = if dx.abs() > dy.abs() { dx } else { dy };
            self.set_pan(x - by, y, cx);
        }
    }

    /// A middle press: the start of a pan by hand, or the end of an autoscroll (a click ends it)
    pub fn pan_down(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        if ev.button != MouseButton::Middle {
            return;
        }
        if self.stop_autoscroll() {
            cx.notify();
            return;
        }
        let pan = self.pan(cx);
        self.pan_press = Some((ev.position, pan, false));
    }

    /// The hand moves with the middle button held: the desk follows it. Without the button, the press is over.
    pub fn pan_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.autoscroll.is_some() {
            self.pointer = ev.position;
        }
        if ev.pressed_button != Some(MouseButton::Middle) {
            self.pan_press = None;
            return;
        }
        let Some((start, (x0, y0), moved)) = self.pan_press else { return };
        let (dx, dy) = ((ev.position.x - start.x).as_f32(), (ev.position.y - start.y).as_f32());
        if !moved && dx.hypot(dy) <= DRAG_SLOP {
            return;
        }
        self.pan_press = Some((start, (x0, y0), true));
        self.set_pan(x0 - dx, y0 - dy, cx);
    }

    /// The middle button let go: a press that did not move starts the autoscroll from where it was pressed
    pub fn pan_up(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if ev.button != MouseButton::Middle {
            return;
        }
        let Some((start, _, moved)) = self.pan_press.take() else { return };
        if !moved {
            self.start_autoscroll(start, cx);
        }
    }

    fn start_autoscroll(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.autoscroll = Some(at);
        self.pointer = at;
        self.autoscroll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let Ok(go) = this.update(cx, |m, cx| m.autoscroll_tick(cx)) else { break };
                if !go {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// One frame of the autoscroll: the desk moves by the pointer's distance from the anchor. False once it ended.
    fn autoscroll_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(anchor) = self.autoscroll else { return false };
        let dx = autoscroll_step((self.pointer.x - anchor.x).as_f32());
        let dy = autoscroll_step((self.pointer.y - anchor.y).as_f32());
        if dx != 0.0 || dy != 0.0 {
            let (x, y) = self.pan(cx);
            self.set_pan(x + dx, y + dy, cx);
        }
        true
    }

    /// Ends the autoscroll (a click, Escape); true when one was running
    pub fn stop_autoscroll(&mut self) -> bool {
        self.autoscroll_task = None;
        self.autoscroll.take().is_some()
    }

    /// The autoscroll's anchor, when it runs
    pub fn autoscroll_anchor(&self) -> Option<Point<Pixels>> {
        self.autoscroll
    }

    /// The zoom typed in: a double click on the readout (the value in percent)
    pub(super) fn start_zoom_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pct = (self.zoom(cx) * 100.0).round() as i32;
        let state = cx.new(|cx| InputState::new(window, cx).default_value(pct.to_string()));
        state.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe_in(&state, window, move |p: &mut MixingPage, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                p.finish_zoom_input(cx);
            }
        });
        self.zoom_input = Some((state, sub));
        cx.notify();
    }

    /// The typed value takes effect (Enter, or the field loses the focus); a value that is not a number keeps the zoom
    pub fn finish_zoom_input(&mut self, cx: &mut Context<Self>) {
        let Some((state, _)) = self.zoom_input.take() else { return };
        let text = state.read(cx).value().to_string();
        if let Ok(v) = text.trim().trim_end_matches('%').trim().replace(',', ".").parse::<f32>() {
            if v > 0.0 {
                let at = Some(self.centre());
                self.zoom_to(v / 100.0, at, cx);
            }
        }
        cx.notify();
    }

    /// The zoom buttons: − and +, the readout in percent (double click to type it), "100 %", "fit channels", and the
    /// full screen
    pub(super) fn zoom_controls(&self, cx: &Context<Self>) -> Div {
        let pct = format!("{}%", (self.zoom(cx) * 100.0).round() as i32);
        let readout: gpui::AnyElement = match &self.zoom_input {
            Some((state, _)) => div()
                .w(px(56.))
                .debug_selector(|| "zoom-input".into())
                .child(text_entry(Input::new(state)))
                .into_any_element(),
            None => div()
                .id("zoom-readout")
                .debug_selector(|| "zoom-readout".into())
                .min_w(px(36.))
                .flex()
                .justify_center()
                .cursor_pointer()
                .text_size(px(10.5))
                .on_click(cx.listener(|p, ev: &ClickEvent, w, cx| {
                    if ev.click_count() >= 2 {
                        p.start_zoom_input(w, cx);
                    }
                }))
                .child(pct)
                .into_any_element(),
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_color(c(THEME.text))
            .child(
                button("zoom-out", "−", false, THEME.blue)
                    .debug_selector(|| "zoom-out".into())
                    .on_click(cx.listener(|p, _, _, cx| p.zoom_step(false, cx))),
            )
            .child(readout)
            .child(
                button("zoom-in", "+", false, THEME.blue)
                    .debug_selector(|| "zoom-in".into())
                    .on_click(cx.listener(|p, _, _, cx| p.zoom_step(true, cx))),
            )
            .child(
                button("zoom-100", "100 %", false, THEME.blue)
                    .debug_selector(|| "zoom-100".into())
                    .on_click(cx.listener(|p, _, _, cx| {
                        let at = Some(p.centre());
                        p.zoom_to(1.0, at, cx);
                    })),
            )
            .child(
                button("zoom-fit", tr("Fit channels"), false, THEME.blue)
                    .debug_selector(|| "zoom-fit".into())
                    .on_click(cx.listener(|p, _, _, cx| p.zoom_fit(cx))),
            )
            .child(
                button("zoom-full", tr("Mixer full screen"), self.fullscreen(cx), THEME.blue)
                    .debug_selector(|| "zoom-full".into())
                    .on_click(cx.listener(|p, _, _, cx| p.toggle_fullscreen(cx))),
            )
    }

    /// The full screen's header: the title, and the way back (Escape too)
    pub(super) fn fullscreen_header(&self, cx: &Context<Self>) -> Div {
        div()
            .h(px(FS_HEAD_H))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.))
            .bg(c(THEME.bg1))
            .border_b_1()
            .border_color(c(THEME.line2))
            .text_color(c(THEME.text))
            .child(div().text_size(px(11.)).font_weight(gpui::FontWeight::BOLD).child(tr("Mixing desk")))
            .child(
                button("fs-exit", tr("Exit full screen (Esc)"), false, THEME.blue)
                    .debug_selector(|| "fs-exit".into())
                    .on_click(cx.listener(|p, _, _, cx| p.set_fullscreen(false, cx))),
            )
    }
}
