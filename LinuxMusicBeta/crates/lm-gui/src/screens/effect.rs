//! Owner: agent C. The effect window: a desk channel's effects rack, as the legacy's `EffectRackView` (F-FX-001/002;
//! the layout, the density and the look are the legacy's, changed only where the new model forces it, each change
//! in decisoes-autonomas.md). One card per insert in chain order: the LED that bypasses it, the gear that opens its
//! controls (the generic plugin editor, under the card), its name; a vertical drag moves it up or down; the right
//! button opens its menu (move up, move down, replace with, presets, its point, remove). "Add effect" at the end.
//! Every card shows its point among the rack's sections (P-20).
//!
//! Opened on a channel or on one of its inserts (that insert's controls open). Through the port only.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, Bounds, Context, Entity, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Render, Subscription, Window, canvas, div, prelude::*, px,
};
use lm_port::{EditOp, Feed, Loading, NodeId, Pending, PluginInfo, Ref, Target, Topic, Value};

use super::ScreenCx;
use super::instrument::{
    EditorState, MenuItem, ParamHost, Popup, PresetList, apply_ops, cancel_target, controls_of, drag_end, drag_move,
    grouped, plugin_chip, plugin_name, popup_layer, run_action, schema_of,
};
use super::rack_flow::{self, COLUMNS, Home, Rect, Slot};
use crate::core::Core;
use crate::model::{self, ChannelView, PluginView};
use crate::ui::gradient::{Along, Gradient};
use crate::ui::{THEME, button, c, caption, loading_component, tr, trf};

/// The points among the rack's sections (lm-doc's `INSERT_POINTS`, P-20)
const POINTS: [&str; 6] = ["pre-gain", "post-gain", "post-filter", "post-dynamics", "post-eq", "pre-pan"];

fn point_label(p: &str) -> &'static str {
    match p {
        "pre-gain" => "Before the gain",
        "post-gain" => "After the gain",
        "post-filter" => "After the filters",
        "post-dynamics" => "After the dynamics",
        "pre-pan" => "Before the pan",
        _ => "After the EQ",
    }
}

/// The legacy's card: 60 px tall
const CARD_H: f32 = 62.0;
/// The rack's ears, at each side of every unit and card
const EAR_W: f32 = 16.0;
/// How large the rack shows its units (1 is the panels' own size): a rack of 760 pixels would take half a screen
pub const RACK_ZOOM: f32 = 0.7;
/// A unit's width and a rack unit's height as the rack shows them
const UNIT_W: f32 = lm_gui_plugins::RACK_W * RACK_ZOOM;
const UNIT_U: f32 = lm_gui_plugins::RACK_U * RACK_ZOOM;
/// The rack's whole width: the units, the two ears, the two wooden sides and the room around them
pub const RACK_OUTER_W: f32 = UNIT_W + 2.0 * EAR_W + 18.0 + 12.0;

/// An ear of the rack: the rail's strip with a screw at each end, as high as the row it is in (the rows touch, so
/// the ears of a rack make its two rails)
pub(crate) fn rack_ear(w: f32) -> gpui::Div {
    rack_ear_with(w, Vec::new())
}

/// [`rack_ear`] with `between` its two screws (a unit's bypass light, its panel's button)
pub(crate) fn rack_ear_with(w: f32, between: Vec<AnyElement>) -> gpui::Div {
    let d = (w - 6.0).clamp(4.0, 8.0);
    let screw = move || {
        div()
            .size(px(d))
            .flex_none()
            .rounded(px(d / 2.0))
            .bg(gpui::rgb(0x8a8c90))
            .border_1()
            .border_color(gpui::rgb(0x2a2b2d))
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(d - 3.0)).h(px(1.)).bg(gpui::rgb(0x3a3b3e)))
    };
    div()
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .py(px(4.))
        .relative()
        .gradient(Along::Right, gpui::rgb(0x2b2c30), gpui::rgb(0x1b1c1f), 0.0)
        .border_l_1()
        .border_r_1()
        .border_color(gpui::rgb(0x0e0f10))
        .child(screw())
        .children(between)
        .child(screw())
}

/// What an insert is in the rack as a unit: its panel when that is a rack unit, else its rack face
/// (`lm_gui_plugins::rack_face`); `None` for an effect shown as a card. The flag says it is a face
fn unit_of(plugin: &str) -> Option<(u8, lm_gui_plugins::RackWidth, bool)> {
    if let Some((units, width)) = lm_gui_plugins::rack_format(plugin) {
        return Some((units, width, false));
    }
    let (units, width) = lm_gui_plugins::rack_format_of(lm_gui_plugins::rack_face(plugin)?.size)?;
    Some((units, width, true))
}

/// A side of the rack's cabinet: wood, as high as the rack
pub(crate) fn rack_cheek() -> gpui::Div {
    div()
        .w(px(9.))
        .flex_none()
        .relative()
        .gradient(Along::Right, gpui::rgb(0x6b4526), gpui::rgb(0x3d2613), 0.0)
        .border_l_1()
        .border_r_1()
        .border_color(gpui::rgb(0x21140a))
}

/// A row of the rack: what it holds between its two ears
pub(crate) fn rack_row(ear_w: f32, content: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .child(rack_ear(ear_w))
        .child(div().flex_1().min_w(px(0.)).child(content))
        .child(rack_ear(ear_w))
}

#[derive(Clone, Debug)]
pub enum EfPopup {
    Channels,
    Menu(NodeId),
    Presets(NodeId),
    Point(NodeId),
    Sidechain(NodeId),
}

/// The channels a channel feeds: by its output, and by its sends (to a channel, or to an insert's sidechain, which
/// feeds the insert's channel)
fn feeds(chs: &[ChannelView], from: NodeId, to: NodeId) -> bool {
    let mut seen = vec![from];
    let mut at = 0;
    while at < seen.len() {
        let id = seen[at];
        at += 1;
        if id == to {
            return true;
        }
        let Some(ch) = chs.iter().find(|c| c.id == id) else { continue };
        let mut next: Vec<NodeId> = ch.output.into_iter().collect();
        for s in &ch.sends {
            let dest = chs.iter().find(|c| c.id == s.to || c.inserts.iter().any(|x| x.id == s.to)).map(|c| c.id);
            next.extend(dest);
        }
        for n in next {
            if !seen.contains(&n) {
                seen.push(n);
            }
        }
    }
    false
}

/// The sends feeding an insert's sidechain port: (the source channel, the send)
fn sidechain_sends(chs: &[ChannelView], ins: NodeId) -> Vec<(NodeId, NodeId)> {
    chs.iter().flat_map(|c| c.sends.iter().filter(|s| s.to == ins).map(|s| (c.id, s.id)).collect::<Vec<_>>()).collect()
}

/// A unit or card being dragged to another place in the chain: grabbed at `from` (the window's coordinates), it
/// starts to move after a few pixels (a plain click on it is not a drag), and the slot is where it would drop
struct UnitDrag {
    id: NodeId,
    from: (f32, f32),
    moved: bool,
    slot: Option<Slot>,
}

/// A unit's width in the rack's columns: 4 (the whole row) for a card
fn columns_of(plugin: &str) -> u8 {
    unit_of(plugin).map_or(COLUMNS, |u| u.1.columns())
}

/// A blank panel of the rack: the cells a row leaves empty, and the space under a unit shorter than its row
fn blank_panel(w: f32, h: f32) -> AnyElement {
    let screw =
        || div().size(px(6.)).rounded(px(3.)).bg(gpui::rgb(0x6c6e72)).border_1().border_color(gpui::rgb(0x242527));
    div()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .flex()
        .flex_col()
        .justify_between()
        .p(px(4.))
        .relative()
        .gradient(Along::Down, gpui::rgb(0x1d1e20), gpui::rgb(0x161719), 0.0)
        .border_1()
        .border_color(gpui::rgb(0x0c0d0e))
        .child(div().flex().justify_between().child(screw()).child(screw()))
        .child(div().flex().justify_between().child(screw()).child(screw()))
        .into_any_element()
}

pub struct EffectWindow {
    scx: ScreenCx,
    channel: Option<NodeId>,
    feed: Option<Feed>,
    /// the inserts whose controls are open (the legacy's gear opened a window per effect)
    open: Vec<NodeId>,
    unit_drag: Option<UnitDrag>,
    /// Where each unit and card was last drawn (window coordinates), for the drop's place
    slots: Rc<RefCell<HashMap<NodeId, Bounds<Pixels>>>>,
    /// Where the rack's grid was last drawn
    grid: Rc<Cell<Bounds<Pixels>>>,
    presets: PresetList,
    editor: EditorState<EfPopup>,
    /// The open inserts' own panels (I-22, lm-gui-plugins), by insert, for the plugin they were made for
    panels: HashMap<NodeId, (Arc<str>, AnyView, Subscription)>,
    /// The rack faces of the inserts that have one, always shown
    faces: HashMap<NodeId, (Arc<str>, AnyView, Subscription)>,
    /// Inside the mixing page (its rack of effects): no title bar, the page chooses the channel
    embedded: bool,
    _subs: Vec<Subscription>,
}

impl EffectWindow {
    pub fn new(scx: ScreenCx, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&scx.core, |w: &mut Self, _, cx| {
            let core = w.scx.core.clone();
            w.presets.poll(&core, cx);
            cx.notify();
        });
        let (channel, open) = {
            let chs = model::channels(scx.core.read(cx).port().root());
            match scx.target {
                Some(t) if t.kind == b'm' => (Some(t), Vec::new()),
                Some(t) => (chs.iter().find(|c| c.inserts.iter().any(|x| x.id == t)).map(|c| c.id), vec![t]),
                None => (chs.iter().find(|c| !c.inserts.is_empty()).or(chs.first()).map(|c| c.id), Vec::new()),
            }
        };
        let mut w = EffectWindow {
            scx,
            channel: None,
            feed: None,
            open,
            unit_drag: None,
            slots: Rc::default(),
            grid: Rc::default(),
            presets: PresetList::default(),
            editor: EditorState::default(),
            panels: HashMap::new(),
            faces: HashMap::new(),
            embedded: false,
            _subs: vec![observe],
        };
        w.set_channel(channel, cx);
        w
    }

    /// The rack as a part of the mixing page: it shows the channel the page gives it
    pub(crate) fn embed(&mut self) {
        self.embedded = true;
    }

    /// Opens an insert's controls: its panel in a window of its own when that is large, else pulled out under it
    pub(crate) fn show_insert(&mut self, insert: NodeId, cx: &mut Context<Self>) {
        let plugin =
            self.channel_view(cx).and_then(|c| c.inserts.into_iter().find(|x| x.id == insert)).map(|x| x.plugin);
        let Some(plugin) = plugin else { return };
        if lm_gui_plugins::panel_place(&plugin) == Some(lm_gui_plugins::PanelPlace::Popup) {
            let title = plugin_name(&self.scx.core.read(cx).port().plugins(), &plugin).to_string();
            let _ = self.scx.workspace.update(cx, |ws, cx| ws.open_plugin_popup(insert, &plugin, title, cx));
        } else if !self.open.contains(&insert) {
            self.open.push(insert);
        }
        cx.notify();
    }

    pub(crate) fn shown_channel(&self) -> Option<NodeId> {
        self.channel
    }

    pub(crate) fn set_channel(&mut self, ch: Option<NodeId>, cx: &mut Context<Self>) {
        if ch != self.channel {
            self.feed = ch.map(|c| self.scx.core.update(cx, |core, _| core.port_mut().feed(Topic::Node(c))));
        }
        self.channel = ch;
        cx.notify();
    }

    fn channel_view(&self, cx: &gpui::App) -> Option<ChannelView> {
        let id = self.channel?;
        model::channels(self.scx.core.read(cx).port().root()).into_iter().find(|c| c.id == id)
    }

    fn step_channel(&mut self, d: i32, cx: &mut Context<Self>) {
        let ids: Vec<NodeId> = model::channels(self.scx.core.read(cx).port().root()).iter().map(|c| c.id).collect();
        if ids.is_empty() {
            return;
        }
        let at = self.channel.and_then(|c| ids.iter().position(|x| *x == c)).unwrap_or(0) as i32;
        self.set_channel(Some(ids[(at + d).rem_euclid(ids.len() as i32) as usize]), cx);
    }

    fn move_to(&mut self, id: NodeId, index: usize, cx: &mut Context<Self>) {
        let Some(ch) = self.channel else { return };
        let core = self.scx.core.clone();
        let op = EditOp::Move { id: Ref::Id(id), parent: Ref::Id(ch), list: "inserts".into(), index };
        apply_ops(&core, "Move an effect", vec![op], cx);
    }

    /// A unit or a card is grabbed at `at`: it follows the pointer from here
    fn begin_drag(&mut self, id: NodeId, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        self.unit_drag = Some(UnitDrag { id, from: (at.x.as_f32(), at.y.as_f32()), moved: false, slot: None });
        cx.notify();
    }

    /// The units' rectangles in the chain's order, as last drawn, with whether each takes the whole row
    fn drawn_slots(&self, inserts: &[PluginView]) -> Vec<(usize, Rect, bool)> {
        let slots = self.slots.borrow();
        inserts
            .iter()
            .enumerate()
            .filter_map(|(k, x)| {
                let b = slots.get(&x.id)?;
                let r = Rect {
                    x: b.origin.x.as_f32(),
                    y: b.origin.y.as_f32(),
                    w: b.size.width.as_f32(),
                    h: b.size.height.as_f32(),
                };
                Some((k, r, columns_of(&x.plugin) == COLUMNS))
            })
            .collect()
    }

    /// The pointer moved with a unit grabbed: past a few pixels it is a drag, and the slot follows the pointer
    fn drag_to(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let Some(d) = &mut self.unit_drag else { return };
        let p = (at.x.as_f32(), at.y.as_f32());
        if !d.moved && (p.0 - d.from.0).hypot(p.1 - d.from.1) > 6.0 {
            d.moved = true;
        }
        if !d.moved {
            return;
        }
        let Some(ch) = self.channel_view(cx) else { return };
        let drawn = self.drawn_slots(&ch.inserts);
        let rects: Vec<(Rect, bool)> = drawn.iter().map(|(_, r, w)| (*r, *w)).collect();
        let slot = rack_flow::drop_slot(&rects, p).map(|s| Slot { item: drawn[s.item].0, after: s.after });
        if let Some(d) = &mut self.unit_drag {
            d.slot = slot;
        }
        cx.notify();
    }

    /// The button went up: a drag that moved drops the unit where its marker was, in one step
    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.unit_drag.take() else { return };
        cx.notify();
        let (true, Some(slot)) = (d.moved, d.slot) else { return };
        let Some(ch) = self.channel_view(cx) else { return };
        let Some(from) = ch.inserts.iter().position(|x| x.id == d.id) else { return };
        if let Some(to) = rack_flow::target_index(from, slot) {
            self.move_to(d.id, to, cx);
        }
    }

    /// Records where an element is drawn, for the drop's place
    fn track(&self, id: NodeId) -> impl IntoElement {
        let slots = self.slots.clone();
        canvas(
            move |b, _, _| {
                slots.borrow_mut().insert(id, b);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn reopen(&mut self, p: EfPopup, cx: &mut Context<Self>) {
        let at = self.editor.popup.as_ref().map_or(gpui::point(px(40.), px(80.)), |(_, at)| *at);
        self.editor.popup = Some((Popup::Own(p), at));
        cx.notify();
    }

    fn refresh_presets(&mut self, plugin: &str, cx: &mut Context<Self>) {
        let core = self.scx.core.clone();
        self.presets.ask(&core, plugin, cx);
    }

    /// The legacy's card for one insert
    fn card(&self, index: usize, x: &PluginView, plugins: &[PluginInfo], cx: &Context<Self>) -> AnyElement {
        let id = x.id;
        let on = !x.bypass;
        let info = plugins.iter().find(|p| p.id == x.plugin);
        let installed = info.is_some();
        let loading = self.scx.core.read(cx).port().loading(&Target::Node(id));
        let failed = matches!(loading, Loading::Failed(_));
        let open = self.open.contains(&id);
        let latency = info.map_or(0, |i| i.latency);
        let point: Arc<str> = x.point.clone();
        let dragging = self.unit_drag.as_ref().is_some_and(|d| d.id == id && d.moved);
        div()
            .id(("ef-card", id.number as usize))
            .debug_selector(move || format!("ef-card-{index}"))
            .h(px(CARD_H))
            .flex_none()
            .relative()
            .rounded(px(3.))
            .border_1()
            .border_color(c(if failed { THEME.red } else { THEME.line2 }))
            .bg(c(THEME.bg3))
            .when(dragging, |d| d.opacity(0.3))
            .cursor_grab()
            .child(self.track(id))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, ev: &MouseDownEvent, _, cx| w.begin_drag(id, ev.position, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                    w.editor.popup = Some((Popup::Own(EfPopup::Menu(id)), ev.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            // the LED: on or bypassed (red when the plugin did not build)
            .child(
                div()
                    .id(("ef-led", id.number as usize))
                    .debug_selector(move || format!("ef-led-{index}"))
                    .absolute()
                    .left(px(4.))
                    .top(px(4.))
                    .cursor_pointer()
                    // the legacy's LED images: green on, off, red when the plugin did not build
                    .child(
                        crate::ui::icon(if failed {
                            "led_red"
                        } else if on {
                            "led_green"
                        } else {
                            "led_off"
                        })
                        .size(px(14.)),
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |w, _, _, cx| {
                        let core = w.scx.core.clone();
                        apply_ops(&core, "Bypass", vec![EditOp::set(id, &["bypass"], Value::bool(on))], cx);
                    })),
            )
            // W/D: the insert's wet/dry mix (the legacy EffectView's knob; the field `wet`, absent = all wet)
            .child(div().absolute().left(px(26.)).top(px(3.)).child(self.wet_knob(id, x, cx)))
            // the gear: the effect's controls
            .when(installed, |d| {
                let gear_plugin = x.plugin.clone();
                d.child(
                    div()
                        .id(("ef-gear", id.number as usize))
                        .debug_selector(move || format!("ef-gear-{index}"))
                        .absolute()
                        .right(px(6.))
                        .top(px(10.))
                        .size(px(24.))
                        .rounded(px(3.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(c(if open { THEME.bg4 } else { THEME.bg2 }))
                        .border_1()
                        .border_color(c(THEME.line2))
                        .cursor_pointer()
                        .child(crate::ui::icon("gear").size(px(18.)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |w, _, _, cx| {
                            // a panel too large for the dock opens in a window of its own
                            if lm_gui_plugins::panel_place(&gear_plugin) == Some(lm_gui_plugins::PanelPlace::Popup) {
                                let title =
                                    plugin_name(&w.scx.core.read(cx).port().plugins(), &gear_plugin).to_string();
                                let plugin = gear_plugin.clone();
                                let _ =
                                    w.scx.workspace.update(cx, |ws, cx| ws.open_plugin_popup(id, &plugin, title, cx));
                                return;
                            }
                            if let Some(k) = w.open.iter().position(|x| *x == id) {
                                w.open.remove(k);
                            } else {
                                w.open.push(id);
                            }
                            cx.notify();
                        })),
                )
            })
            // I-22: a third-party plugin opens its own window (the helper makes it)
            .when(info.is_some_and(|i| i.third_party), |d| {
                d.child(
                    div()
                        .id(("ef-window", id.number as usize))
                        .debug_selector(move || format!("ef-window-{index}"))
                        .absolute()
                        .right(px(36.))
                        .top(px(32.))
                        .text_size(px(9.5))
                        .text_color(c(THEME.purple))
                        .cursor_pointer()
                        .child(tr("Open the plugin's window"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |w, _, _, cx| {
                            let core = w.scx.core.clone();
                            let params = Value::object([("node", Value::text(id.to_string()))]);
                            run_action(&core, "plugin.show_window", params, cx);
                        })),
                )
            })
            // the point among the sections (P-20)
            .child(
                div()
                    .id(("ef-point", id.number as usize))
                    .debug_selector(move || format!("ef-point-{index}"))
                    .absolute()
                    .left(px(60.))
                    .top(px(3.))
                    .text_size(px(9.5))
                    .text_color(c(THEME.text3))
                    .cursor_pointer()
                    .child(format!("{} ▾", tr(point_label(&point))))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                            w.editor.popup = Some((Popup::Own(EfPopup::Point(id)), ev.position));
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
            .when(latency > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(36.))
                        .top(px(3.))
                        .text_size(px(9.))
                        .text_color(c(THEME.yellow))
                        .child(trf("{0} smp", &[&latency])),
                )
            })
            // the name, bold, at the bottom (the legacy's place); the plugin's chip before it
            .child(
                div()
                    .absolute()
                    .left(px(5.))
                    .bottom(px(4.))
                    .right(px(36.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(plugin_chip(info, &x.plugin))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(if !installed || !on { THEME.text3 } else { THEME.text }))
                            .child(if installed {
                                plugin_name(plugins, &x.plugin)
                            } else {
                                trf("{0} (not installed)", &[&x.plugin]).into()
                            }),
                    ),
            )
            .into_any_element()
    }

    /// The W/D knob of a card: a small knob of the generic editor's gestures (drag, wheel, middle click, menu)
    fn wet_knob(&self, id: NodeId, x: &PluginView, cx: &Context<Self>) -> AnyElement {
        let wet =
            self.scx.core.read(cx).port().find(id).and_then(|n| n.get("wet").and_then(Value::as_real)).unwrap_or(1.0);
        let k = super::instrument::Ctl {
            node: id,
            plugin: x.plugin.clone(),
            slot: super::instrument::Slot::Wet,
            kind: super::instrument::CtlKind::Knob { min: 0.0, max: 1.0, def: 1.0, log: false },
            unit: "",
            automatable: true,
            value: wet,
            choice: Arc::from(""),
            automated: super::instrument::lanes_of(self.scx.core.read(cx).port().root(), id)
                .iter()
                .any(|l| &*l.2 == "wet"),
            enabled: true,
            shown: None,
        };
        let (kd, km) = (k.clone(), k);
        div()
            .id(("ef-wet", id.number as usize))
            .debug_selector(move || format!("ef-wet-{}", id.number))
            .flex()
            .flex_col()
            .items_center()
            .cursor_ns_resize()
            .child(crate::ui::knob_face(wet, 22.0))
            .child(div().text_size(px(8.5)).text_color(c(THEME.text2)).child(tr("W/D")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                    super::instrument::begin_drag(w, kd.clone(), ev, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                    w.editor.popup = Some((Popup::Param(km.clone()), ev.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// The dock at least `width` wide (nothing to widen inside the mixing page: its column is the rack's)
    fn widen_dock(&self, width: f32, cx: &mut Context<Self>) {
        if self.embedded {
            return;
        }
        let workspace = self.scx.workspace.clone();
        cx.defer(move |cx| {
            let _ = workspace.update(cx, |ws, cx| ws.right_dock_at_least(width, cx));
        });
    }

    /// A unit's bypass light on its ear: green when it works, dark when bypassed; a click turns it
    fn ear_light(&self, index: usize, x: &PluginView, cx: &Context<Self>) -> AnyElement {
        let (id, bypass) = (x.id, x.bypass);
        div()
            .id(("ef-ear-led", id.number as usize))
            .debug_selector(move || format!("ef-ear-led-{index}"))
            .size(px(9.))
            .flex_none()
            .rounded(px(4.5))
            .border_1()
            .border_color(gpui::rgb(0x0a0a0a))
            .bg(gpui::rgb(if bypass { 0x1d2a1f } else { 0x38e070 }))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, _, _, cx| {
                let core = w.scx.core.clone();
                apply_ops(&core, "Bypass", vec![EditOp::set(id, &["bypass"], Value::bool(!bypass))], cx);
            }))
            .into_any_element()
    }

    /// The button of a face's whole panel on its ear: the plugin's own panel (in a window of its own when it is
    /// large) or its controls, pulled out under the unit. None for a unit that is its whole panel already
    fn ear_button(&self, index: usize, x: &PluginView, cx: &Context<Self>) -> Option<AnyElement> {
        if !unit_of(&x.plugin).is_some_and(|u| u.2) {
            return None;
        }
        let id = x.id;
        let plugin = x.plugin.clone();
        let open = self.open.contains(&id);
        Some(
            div()
                .id(("ef-ear-open", id.number as usize))
                .debug_selector(move || format!("ef-ear-open-{index}"))
                .w(px(12.))
                .h(px(12.))
                .flex_none()
                .rounded(px(2.))
                .border_1()
                .border_color(gpui::rgb(0x0a0a0a))
                .bg(gpui::rgb(if open { 0xc8ccd0 } else { 0x5a5d62 }))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(8.))
                .text_color(gpui::rgb(0x101112))
                .child("\u{2261}")
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |w, _, _, cx| {
                    if lm_gui_plugins::panel_place(&plugin) == Some(lm_gui_plugins::PanelPlace::Popup) {
                        let title = plugin_name(&w.scx.core.read(cx).port().plugins(), &plugin).to_string();
                        let p = plugin.clone();
                        let _ = w.scx.workspace.update(cx, |ws, cx| ws.open_plugin_popup(id, &p, title, cx));
                        return;
                    }
                    if let Some(k) = w.open.iter().position(|o| *o == id) {
                        w.open.remove(k);
                    } else {
                        w.open.push(id);
                    }
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// The zoom button on a unit's ear: the same faceplate, large, in a window of its own
    fn ear_zoom(&self, index: usize, x: &PluginView, cx: &Context<Self>) -> Option<AnyElement> {
        let face = unit_of(&x.plugin).is_some_and(|u| u.2);
        let unit = lm_gui_plugins::panel_place(&x.plugin) == Some(lm_gui_plugins::PanelPlace::RackUnit);
        if !face && !unit {
            return None;
        }
        let id = x.id;
        let plugin = x.plugin.clone();
        Some(
            div()
                .id(("ef-ear-zoom", id.number as usize))
                .debug_selector(move || format!("ef-ear-zoom-{index}"))
                .w(px(12.))
                .h(px(12.))
                .flex_none()
                .rounded(px(2.))
                .border_1()
                .border_color(gpui::rgb(0x0a0a0a))
                .bg(gpui::rgb(0x5a5d62))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(9.))
                .text_color(gpui::rgb(0x101112))
                .child("+")
                .cursor_pointer()
                .tooltip(|window, cx| {
                    gpui_component::tooltip::Tooltip::new(tr("Open large in a window")).build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |w, _, _, cx| {
                    let title = plugin_name(&w.scx.core.read(cx).port().plugins(), &plugin).to_string();
                    let p = plugin.clone();
                    let _ = w.scx.workspace.update(cx, |ws, cx| ws.open_unit_zoom(id, &p, title, cx));
                }))
                .into_any_element(),
        )
    }

    /// A rack unit: its panel as its faceplate, always shown. A click with the right button on it opens the
    /// effect's menu; bypassed, it is dimmed
    fn rack_unit(&self, index: usize, x: &PluginView, pill: bool, cx: &Context<Self>) -> AnyElement {
        let id = x.id;
        let is_face = unit_of(&x.plugin).is_some_and(|u| u.2);
        let (w, h) = if is_face {
            lm_gui_plugins::rack_face(&x.plugin).map_or((lm_gui_plugins::RACK_W, lm_gui_plugins::RACK_U), |f| f.size)
        } else {
            lm_gui_plugins::panel_size(&x.plugin).unwrap_or((lm_gui_plugins::RACK_W, lm_gui_plugins::RACK_U))
        };
        let (w, h) = (w * RACK_ZOOM, h * RACK_ZOOM);
        let face = if is_face {
            self.faces.get(&id).filter(|(p, ..)| *p == x.plugin).map(|(_, view, _)| view.clone())
        } else {
            self.panels.get(&id).filter(|(p, ..)| *p == x.plugin).map(|(_, view, _)| view.clone())
        };
        div()
            .id(("ef-unit", id.number as usize))
            .debug_selector(move || format!("ef-unit-{index}"))
            .w(px(w))
            .h(px(h))
            .flex_none()
            .bg(gpui::rgb(0x18191b))
            .relative()
            .when(x.bypass, |d| d.opacity(0.55))
            .when(self.unit_drag.as_ref().is_some_and(|d| d.id == id && d.moved), |d| d.opacity(0.35))
            .children(face)
            .child(self.track(id))
            // a unit between others has no ear of its own: its light and button sit on its corner
            .when(pill, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(3.))
                        .top(px(3.))
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .px(px(3.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(gpui::rgba(0x000000a0))
                        .child(self.ear_light(index, x, cx))
                        .children(self.ear_button(index, x, cx))
                        .children(self.ear_zoom(index, x, cx)),
                )
            })
            // the faceplate's POWER switch is the effect's bypass
            .children(lm_gui_plugins::rack_power_area(&x.plugin).map(|(px_, py_, pw, ph)| {
                let bypass = x.bypass;
                div()
                    .id(("ef-power", id.number as usize))
                    .debug_selector(move || format!("ef-power-{index}"))
                    .absolute()
                    .left(px((px_ - pw / 2.0) * RACK_ZOOM))
                    .top(px((py_ - ph / 2.0) * RACK_ZOOM))
                    .w(px(pw * RACK_ZOOM))
                    .h(px(ph * RACK_ZOOM))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |w, _, _, cx| {
                        let core = w.scx.core.clone();
                        apply_ops(&core, "Bypass", vec![EditOp::set(id, &["bypass"], Value::bool(!bypass))], cx);
                    }))
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                    w.editor.popup = Some((Popup::Own(EfPopup::Menu(id)), ev.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// The controls of an open insert, under its card: the loading in their place while it builds (I-2.3)
    fn controls(&self, x: &PluginView, plugins: &[PluginInfo], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let target = Target::Node(x.id);
        let loading = self.scx.core.read(cx).port().loading(&target);
        let core = self.scx.core.clone();
        if let Some(l) =
            loading_component("ef-loading", &loading, move |_, cx| cancel_target(&core, target.clone(), cx))
        {
            return vec![div().h(px(28.)).debug_selector(|| "ef-loading".into()).child(l).into_any_element()];
        }
        let core = self.scx.core.clone();
        let Some(schema) = schema_of(&core, &x.plugin, cx) else { return Vec::new() };
        let port = core.read(cx).port();
        let Some(node) = port.find(x.id) else { return Vec::new() };
        // the plugin's own look, faithful to the legacy (I-22)
        if let Some((p, view, _)) = self.panels.get(&x.id)
            && *p == x.plugin
        {
            let (w, h) = lm_gui_plugins::panel_size(&x.plugin).unwrap_or((250.0, 250.0));
            return vec![div().flex_none().w(px(w)).h(px(h)).child(view.clone()).into_any_element()];
        }
        let ctls = controls_of(x.id, &node, &schema, port.root());
        grouped(self, ctls, &plugin_name(plugins, &x.plugin), cx)
    }

    /// Keeps a panel for each open insert whose plugin has one, remade when the plugin changes (I-22)
    fn update_panels(&mut self, inserts: &[PluginView], window: &mut Window, cx: &mut Context<Self>) {
        // the faces first: one for each insert shown as a face
        let faces: Vec<(NodeId, Arc<str>)> = inserts
            .iter()
            .filter(|x| unit_of(&x.plugin).is_some_and(|u| u.2))
            .map(|x| (x.id, x.plugin.clone()))
            .collect();
        self.faces.retain(|id, (p, ..)| faces.iter().any(|(w, wp)| w == id && wp == p));
        for (id, plugin) in faces {
            if !self.faces.contains_key(&id)
                && let Some(entity) = lm_gui_plugins::open_face(&plugin, id, self.scx.core.clone(), RACK_ZOOM, cx)
            {
                // (a face has no menu of its own to open: only the faceplate's grab matters)
                let sub = cx.subscribe_in(&entity, window, move |w, _, e: &lm_gui_plugins::PanelEvent, _, cx| {
                    if let lm_gui_plugins::PanelEvent::Grab(at) = e {
                        w.begin_drag(id, *at, cx);
                    }
                });
                self.faces.insert(id, (plugin, entity.into(), sub));
                self.widen_dock(RACK_OUTER_W + 16.0, cx);
            }
        }
        let want: Vec<(NodeId, Arc<str>)> = inserts
            .iter()
            .filter(|x| match lm_gui_plugins::panel_place(&x.plugin) {
                // a rack unit is always in the rack, a large panel is in a window of its own
                Some(lm_gui_plugins::PanelPlace::RackUnit) => true,
                Some(lm_gui_plugins::PanelPlace::Popup) | None => false,
                Some(_) => self.open.contains(&x.id),
            })
            .map(|x| (x.id, x.plugin.clone()))
            .collect();
        self.panels.retain(|id, (p, ..)| want.iter().any(|(w, wp)| w == id && wp == p));
        for (id, plugin) in want {
            if self.panels.contains_key(&id) {
                continue;
            }
            let Some(entity) = lm_gui_plugins::open_entity(&plugin, id, self.scx.core.clone(), cx) else { continue };
            // a rack unit is shown at the rack's size, as the faces are
            let unit = lm_gui_plugins::panel_place(&plugin) == Some(lm_gui_plugins::PanelPlace::RackUnit);
            if unit {
                entity.update(cx, |p, cx| p.set_zoom(RACK_ZOOM, cx));
            }
            let workspace = self.scx.workspace.clone();
            let core = self.scx.core.clone();
            let sub =
                cx.subscribe_in(&entity, window, move |w, _, e: &lm_gui_plugins::PanelEvent, window, cx| match e {
                    lm_gui_plugins::PanelEvent::Grab(at) => w.begin_drag(id, *at, cx),
                    lm_gui_plugins::PanelEvent::OpenBinding(target) => {
                        crate::ui::midi::open_binding(&workspace, target.clone(), window, cx)
                    }
                    lm_gui_plugins::PanelEvent::OpenModulator(target) => {
                        crate::ui::midi::open_modulator(&core, &workspace, target.clone(), window, cx)
                    }
                });
            // the dock opens as wide as the panel (it scrolls sideways when the window has no room for that)
            if let Some((w, _)) = lm_gui_plugins::panel_size(&plugin) {
                self.widen_dock(if unit { RACK_OUTER_W + 16.0 } else { w + 2.0 * EAR_W + 60.0 }, cx);
            }
            self.panels.insert(id, (plugin, entity.into(), sub));
        }
    }
}

impl ParamHost<EfPopup> for EffectWindow {
    const KEYMAP: &'static str = "Effect";

    fn core(&self) -> &Entity<Core> {
        &self.scx.core
    }
    fn editor(&mut self) -> &mut EditorState<EfPopup> {
        &mut self.editor
    }
    fn editor_ref(&self) -> &EditorState<EfPopup> {
        &self.editor
    }
    fn workspace(&self) -> gpui::WeakEntity<crate::workspace::Workspace> {
        self.scx.workspace.clone()
    }
    fn own_menu(&self, p: &EfPopup, cx: &Context<Self>) -> Vec<MenuItem<Self>> {
        let port = self.scx.core.read(cx).port();
        let chs = model::channels(port.root());
        let Some(ch) = self.channel.and_then(|id| chs.iter().find(|c| c.id == id)) else { return Vec::new() };
        let chid = ch.id;
        let plugins = port.plugins();
        match p {
            EfPopup::Channels => chs
                .iter()
                .map(|c| {
                    let id = c.id;
                    MenuItem::new(c.name.to_string(), move |w: &mut Self, _, cx| w.set_channel(Some(id), cx))
                        .checked(id == chid)
                })
                .collect(),
            EfPopup::Menu(ins) => {
                let ins = *ins;
                let Some(at) = ch.inserts.iter().position(|x| x.id == ins) else { return Vec::new() };
                let x = &ch.inserts[at];
                let installed = plugins.iter().any(|p| p.id == x.plugin);
                let len = ch.inserts.len();
                let plugin = x.plugin.clone();
                let bypass = x.bypass;
                let mut items = Vec::new();
                // (a rack unit has no card with the LED: it is bypassed here)
                if lm_gui_plugins::rack_format(&x.plugin).is_some() {
                    items.push(
                        MenuItem::new(tr("Bypass"), move |w: &mut Self, _, cx| {
                            let core = w.scx.core.clone();
                            apply_ops(&core, "Bypass", vec![EditOp::set(ins, &["bypass"], Value::bool(!bypass))], cx);
                        })
                        .checked(bypass),
                    );
                }
                items.extend([
                    MenuItem::new(tr("Move up"), move |w: &mut Self, _, cx| w.move_to(ins, at.saturating_sub(1), cx))
                        .enabled(at > 0),
                    MenuItem::new(tr("Move down"), move |w: &mut Self, _, cx| w.move_to(ins, at + 1, cx))
                        .enabled(at + 1 < len),
                    MenuItem::new(tr("Replace with…"), move |w: &mut Self, _, cx| {
                        // the "Add effect" window, aimed at this insert: the new one takes its place
                        super::effect_picker::open(w.scx.core.clone(), chid, Some(ins), cx)
                    }),
                    MenuItem::new(tr("Load preset…"), move |w: &mut Self, _, cx| {
                        w.refresh_presets(&plugin, cx);
                        w.reopen(EfPopup::Presets(ins), cx);
                    })
                    .enabled(installed),
                    MenuItem::new(tr("Save preset"), move |w: &mut Self, _, cx| {
                        let name = format!("{} {}", tr("Preset"), ins.number);
                        let params = Value::object([
                            ("node", Value::text(ins.to_string())),
                            ("name", Value::text(name.as_str())),
                        ]);
                        let core = w.scx.core.clone();
                        run_action(&core, "plugin.save_preset", params, cx);
                    })
                    .enabled(installed),
                ]);
                if plugins.iter().any(|p| p.id == x.plugin && p.sidechain) {
                    items.push(MenuItem::new(tr("Sidechain source…"), move |w: &mut Self, _, cx| {
                        w.reopen(EfPopup::Sidechain(ins), cx)
                    }));
                }
                items.push(MenuItem::new(tr("Point in the rack…"), move |w: &mut Self, _, cx| {
                    w.reopen(EfPopup::Point(ins), cx)
                }));
                items.push(MenuItem::new(tr("Remove this plugin"), move |w: &mut Self, _, cx| {
                    let core = w.scx.core.clone();
                    apply_ops(&core, "Remove an effect", vec![EditOp::Remove { id: Ref::Id(ins) }], cx);
                    w.open.retain(|x| *x != ins);
                }));
                items
            }
            EfPopup::Presets(ins) => {
                let ins = *ins;
                let mut items: Vec<MenuItem<Self>> = self
                    .presets
                    .entries
                    .iter()
                    .map(|(entry, name, _)| {
                        let entry = *entry;
                        MenuItem::new(name.to_string(), move |w: &mut Self, _, cx| {
                            let params = Value::object([
                                ("node", Value::text(ins.to_string())),
                                ("entry", Value::int(entry.0 as i64)),
                            ]);
                            let core = w.scx.core.clone();
                            run_action(&core, "plugin.load_preset", params, cx);
                        })
                    })
                    .collect();
                if self.presets.loading() {
                    items.push(MenuItem::heading(tr("Loading…")));
                } else if items.is_empty() {
                    items.push(MenuItem::heading(tr("No presets")));
                }
                items
            }
            EfPopup::Sidechain(ins) => {
                // the source is a send from another channel to the insert's sidechain port (arquitetura-nova.md
                // item 3); a channel this one feeds would make a loop: shown, refused
                let ins = *ins;
                let current = sidechain_sends(&chs, ins);
                let remove: Vec<EditOp> = current.iter().map(|(_, s)| EditOp::Remove { id: Ref::Id(*s) }).collect();
                let none = remove.clone();
                let mut items = vec![
                    MenuItem::new(tr("None"), move |w: &mut Self, _, cx| {
                        let core = w.scx.core.clone();
                        apply_ops(&core, "Sidechain source", none.clone(), cx);
                    })
                    .checked(current.is_empty()),
                ];
                for src in chs.iter().filter(|c| c.id != chid && c.kind != model::ChannelKind::Master) {
                    let (sid, count) = (src.id, src.sends.len());
                    let looped = feeds(&chs, chid, sid);
                    let checked = current.iter().any(|(c, _)| *c == sid);
                    let mut ops = remove.clone();
                    let node = Value::object([
                        ("to", Value::text(ins.to_string())),
                        ("port", Value::text("sidechain")),
                        ("amount", Value::real(1.0).unwrap_or_default()),
                        ("pre", Value::bool(false)),
                    ]);
                    let index = count - current.iter().filter(|(c, _)| *c == sid).count();
                    ops.push(EditOp::Insert { temp: 1, parent: Ref::Id(sid), list: "sends".into(), index, node });
                    items.push(
                        MenuItem::new(src.name.to_string(), move |w: &mut Self, _, cx| {
                            let core = w.scx.core.clone();
                            apply_ops(&core, "Sidechain source", ops.clone(), cx);
                        })
                        .checked(checked)
                        .enabled(!looped),
                    );
                }
                items
            }
            EfPopup::Point(ins) => {
                let ins = *ins;
                let cur = ch.inserts.iter().find(|x| x.id == ins).map_or(Arc::from("post-eq"), |x| x.point.clone());
                POINTS
                    .iter()
                    .map(|p| {
                        let p: &'static str = p;
                        MenuItem::new(tr(point_label(p)), move |w: &mut Self, _, cx| {
                            let core = w.scx.core.clone();
                            apply_ops(&core, "Insert point", vec![EditOp::set(ins, &["point"], Value::text(p))], cx);
                        })
                        .checked(*cur == *p)
                    })
                    .collect()
            }
        }
    }
}

impl Render for EffectWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // U38: follow the channel by its feed; a removed channel goes to the master; removed inserts close
        if let Some(feed) = self.feed.as_mut() {
            let _ = self.scx.core.read(cx).port().drain(feed);
        }
        let mut ch = self.channel_view(cx);
        if ch.is_none() && self.channel.is_some() {
            let master = model::channels(self.scx.core.read(cx).port().root())
                .into_iter()
                .find(|c| c.kind == model::ChannelKind::Master);
            self.set_channel(master.as_ref().map(|m| m.id), cx);
            ch = master;
        }
        let Some(ch) = ch else {
            return div().id("effect-window").size_full().bg(c(THEME.bg1)).p(px(10.)).child(caption(tr("No channel.")));
        };
        self.open.retain(|x| ch.inserts.iter().any(|i| i.id == *x));
        self.update_panels(&ch.inserts, window, cx);
        let plugins = self.scx.core.read(cx).port().plugins();
        let latency: u32 =
            ch.inserts.iter().map(|x| plugins.iter().find(|p| p.id == x.plugin).map_or(0, |p| p.latency)).sum();
        let mut rows: Vec<AnyElement> = Vec::new();
        // The rack: a grid of four columns, the chain's order its layout (`rack_flow`): the units fill a row from
        // the left, and one that does not fit in what is left of the row starts the next. A rack unit is its own
        // faceplate, always there; any other effect is its card on a row of its own, with its controls under it
        // when open
        let has_units = ch.inserts.iter().any(|x| unit_of(&x.plugin).is_some());
        let cols: Vec<u8> = ch.inserts.iter().map(|x| columns_of(&x.plugin)).collect();
        let cell_w = UNIT_W / f32::from(COLUMNS);
        for row in rack_flow::flow(&cols) {
            let first = row[0].index;
            if unit_of(&ch.inserts[first].plugin).is_none() {
                let x = &ch.inserts[first];
                rows.push(rack_row(EAR_W, self.card(first, x, &plugins, cx)).into_any_element());
                if self.open.contains(&x.id) {
                    // its controls, pulled out under it, between the same rails
                    let ctl = self.controls(x, &plugins, cx);
                    let drawer = div().flex().flex_col().gap(px(6.)).p(px(6.)).bg(c(THEME.bg1)).children(ctl);
                    rows.push(rack_row(EAR_W, drawer).into_any_element());
                }
                continue;
            }
            // a row is as high as its tallest unit; the shorter ones sit at the top, a blank panel under them
            let height_of = |k: usize| unit_of(&ch.inserts[k].plugin).map_or(1, |u| u.0);
            let h = row.iter().map(|p| f32::from(height_of(p.index)) * UNIT_U).fold(0.0, f32::max);
            let mut cells: Vec<AnyElement> = Vec::new();
            let (mut left, mut right) = (Vec::new(), Vec::new());
            for p in &row {
                let x = &ch.inserts[p.index];
                let uh = f32::from(height_of(p.index)) * UNIT_U;
                let home = p.home();
                match home {
                    Home::Left => {
                        left.push(self.ear_light(p.index, x, cx));
                        left.extend(self.ear_button(p.index, x, cx));
                        left.extend(self.ear_zoom(p.index, x, cx));
                    }
                    Home::Right => {
                        right.push(self.ear_light(p.index, x, cx));
                        right.extend(self.ear_button(p.index, x, cx));
                        right.extend(self.ear_zoom(p.index, x, cx));
                    }
                    Home::Both => {
                        left.push(self.ear_light(p.index, x, cx));
                        right.extend(self.ear_button(p.index, x, cx));
                        right.extend(self.ear_zoom(p.index, x, cx));
                    }
                    Home::Inside => {}
                }
                let mut cell = div()
                    .w(px(f32::from(p.cols) * cell_w))
                    .h(px(h))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(self.rack_unit(p.index, x, home == Home::Inside, cx));
                if uh < h {
                    cell = cell.child(blank_panel(f32::from(p.cols) * cell_w, h - uh));
                }
                cells.push(cell.into_any_element());
            }
            let end = row.last().map_or(0, |p| p.col + p.cols);
            if end < COLUMNS {
                cells.push(blank_panel(f32::from(COLUMNS - end) * cell_w, h));
            }
            // an ear grabs the unit at its side
            let (first_id, last_id) = (ch.inserts[first].id, ch.inserts[row[row.len() - 1].index].id);
            rows.push(
                div()
                    .flex()
                    .flex_none()
                    .child(rack_ear_with(EAR_W, left).cursor_grab().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, ev: &MouseDownEvent, _, cx| w.begin_drag(first_id, ev.position, cx)),
                    ))
                    .child(div().w(px(UNIT_W)).h(px(h)).flex().children(cells))
                    .child(rack_ear_with(EAR_W, right).cursor_grab().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, ev: &MouseDownEvent, _, cx| w.begin_drag(last_id, ev.position, cx)),
                    ))
                    .into_any_element(),
            );
            for p in &row {
                let u = &ch.inserts[p.index];
                if self.open.contains(&u.id) {
                    let ctl = self.controls(u, &plugins, cx);
                    let drawer = div().flex().flex_col().gap(px(6.)).p(px(6.)).bg(c(THEME.bg1)).children(ctl);
                    rows.push(rack_row(EAR_W, drawer).into_any_element());
                }
            }
        }
        if ch.inserts.is_empty() {
            rows.push(caption(tr("No effects")).into_any_element());
            // the add affordance where the eye is: in the empty rack, as well as the footer's button
            rows.push(
                button("ef-add-empty", tr("Add effect"), false, 0)
                    .h(px(24.))
                    .w_full()
                    .debug_selector(|| "ef-add-empty".into())
                    .on_click(cx.listener(|w, _, _, cx| {
                        if let Some(channel) = w.channel {
                            super::effect_picker::open(w.scx.core.clone(), channel, None, cx);
                        }
                    }))
                    .into_any_element(),
            );
        }
        // while a unit is dragged: a lit bar where it would drop (relative to the grid, which holds it)
        let marker = self.unit_drag.as_ref().filter(|d| d.moved).and_then(|d| {
            let slot = d.slot?;
            let from = ch.inserts.iter().position(|x| x.id == d.id)?;
            rack_flow::target_index(from, slot)?;
            let b = *self.slots.borrow().get(&ch.inserts[slot.item].id)?;
            let r = Rect {
                x: b.origin.x.as_f32(),
                y: b.origin.y.as_f32(),
                w: b.size.width.as_f32(),
                h: b.size.height.as_f32(),
            };
            let (bar, vertical) = rack_flow::marker(r, cols[slot.item] == COLUMNS, slot.after, 4.0);
            let o = self.grid.get().origin;
            Some((bar.x - o.x.as_f32(), bar.y - o.y.as_f32(), bar.w, bar.h, vertical))
        });
        let grid = self.grid.clone();
        div()
            .id("effect-window")
            .debug_selector(|| "effect-window".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(c(THEME.bg1))
            .text_color(c(THEME.text))
            .on_mouse_move(cx.listener(|w, ev: &MouseMoveEvent, _, cx| {
                // a unit grabbed and moved: the marker follows the pointer (a button released outside ends it)
                if w.unit_drag.is_some() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        w.drag_to(ev.position, cx);
                    } else {
                        w.unit_drag = None;
                        cx.notify();
                    }
                    return;
                }
                drag_move(w, ev, cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|w, _: &MouseUpEvent, _, cx| {
                    w.finish_drag(cx);
                    drag_end(w, cx)
                }),
            )
            .child(
                div()
                    // (inside the mixing page the page has the title and chooses the channel)
                    .h(px(if self.embedded { 0. } else { 28. }))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .bg(c(THEME.bg2))
                    .when(!self.embedded, |d| d.border_b_1())
                    .border_color(c(THEME.line))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(THEME.text2))
                            .child(tr("EFFECTS CHAIN")),
                    )
                    .child(button("ef-prev", "‹", false, 0).on_click(cx.listener(|w, _, _, cx| w.step_channel(-1, cx))))
                    .child(
                        button("ef-channel", format!("{} ▾", ch.name), false, 0)
                            .debug_selector(|| "ef-channel".into())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|w, ev: &MouseDownEvent, _, cx| {
                                    w.editor.popup = Some((Popup::Own(EfPopup::Channels), ev.position));
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(button("ef-next", "›", false, 0).on_click(cx.listener(|w, _, _, cx| w.step_channel(1, cx))))
                    .child(div().flex_1())
                    .when(latency > 0, |d| {
                        d.child(
                            div()
                                .debug_selector(|| "ef-latency".into())
                                .text_size(px(10.))
                                .text_color(c(THEME.yellow))
                                .child(trf("Latency {0} smp", &[&latency])),
                        )
                    })
                    .child(button("ef-close", "×", false, 0).on_click(cx.listener(|w, _, _, cx| w.scx.close(cx)))),
            )
            .child(
                div()
                    .id("ef-rack")
                    .flex_1()
                    .overflow_scroll()
                    .p(px(6.))
                    .bg(gpui::rgb(0x0c0c0d))
                    // the cabinet: its two wooden sides, the units stacked between the rails, an empty space under
                    // them
                    .child(
                        div()
                            .flex()
                            .min_h_full()
                            .when(has_units || self.embedded, |d| d.w(px(UNIT_W + 2.0 * EAR_W + 18.0)).flex_none())
                            .child(rack_cheek())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .bg(gpui::rgb(0x121314))
                                    .relative()
                                    .child(canvas(move |b, _, _| grid.set(b), |_, _, _, _| {}).absolute().size_full())
                                    .children(rows)
                                    .children(marker.map(|(x, y, w, h, _)| {
                                        div()
                                            .absolute()
                                            .left(px(x))
                                            .top(px(y))
                                            .w(px(w))
                                            .h(px(h))
                                            .rounded(px(2.))
                                            .bg(c(THEME.yellow))
                                            .shadow_sm()
                                    }))
                                    .child(rack_row(EAR_W, div().h(px(UNIT_U)).bg(gpui::rgb(0x08080a))).flex_1()),
                            )
                            .child(rack_cheek()),
                    ),
            )
            .child(
                div().p(px(6.)).border_t_1().border_color(c(THEME.line)).child(
                    button("ef-add", tr("Add effect"), false, 0)
                        .h(px(24.))
                        .w_full()
                        .debug_selector(|| "ef-add".into())
                        .on_click(cx.listener(|w, _, _, cx| {
                            // the "Add effect" window, for the channel this rack shows
                            if let Some(channel) = w.channel {
                                super::effect_picker::open(w.scx.core.clone(), channel, None, cx);
                            }
                        })),
                ),
            )
            .children(popup_layer(self, cx))
    }
}
