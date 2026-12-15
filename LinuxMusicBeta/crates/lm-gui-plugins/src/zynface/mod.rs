//! The face of the Zyn instrument (docs/zyn-port-plan.md, Z5), from the approved mockup: an orange hardware synthesizer.
//! The simple face has the preset display, the eight macros, volume and pan, the preset and bank keys and EDIT; the
//! editor opens from it with six tabs (ADD, SUB, PAD, envelopes and LFOs, filters, effects), bound to the plugin's
//! state tree (`plugin:zyn`, [`doc`]). The PAD's build shows on the display while the core builds its tables.
//!
//! Not a `PluginPanel`: the state is a deep tree, and a control is bound by a path into it, not by a parameter or a
//! field of the top. The face is a [`scene`] of prims (drawn alone and cached, [`art`]), texts drawn by GPUI, and
//! places the mouse acts on. The window asks the face for its preset keys through [`Ev`].

pub mod art;
pub mod calc;
pub mod doc;
mod layout;
pub mod scene;

use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, Bounds, Context, DispatchPhase, Entity, FontWeight, Hitbox, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, RenderImage, ScrollDelta, ScrollEvent, Subscription,
    TextAlign, TextRun, WeakEntity, Window, canvas, div, point, prelude::*, px, rgb, size,
};
use lm_port::{EditOp, Label, MapTarget, NodeId, NodeRef, PathStep, Ref, Value};

use crate::image_cache::ImageCache;
use crate::{Gesture, PanelEvent, PortHost};
use doc::Doc;
use scene::{Act, Al, Ev, H, Hit, Scene, Tgt, Txt, Ui, W};

pub use scene::Ev as ZynEvent;
pub use scene::{Building, Tab, UiState};

/// The plugin's id
pub const ID: &str = "zyn";
/// The face's size (the simple face and the editor are the same box)
pub const SIZE: (f32, f32) = (W, H);

/// The face as a picture without a window, `width` device pixels wide, of a state in a view: the texts are
/// silk-screened with the kit's font (capitals; the live face draws them with GPUI). The explorer's card, and the
/// face's pictures for review
pub fn preview(state: Option<Value>, ui: &UiState, building: &Building, width: u32) -> Arc<RenderImage> {
    let scale = width as f32 / W;
    let scene = layout::build(&Doc::new(state), ui, building, 40.0);
    let mut out = crate::raster::Canvas::new(W, H, scale);
    for p in &scene.prims {
        let c = p.draw(scale);
        out.composite(&c, p.x, p.y);
    }
    for t in &scene.texts {
        let al = match t.al {
            Al::L => crate::rackkit::Align::Left,
            Al::C => crate::rackkit::Align::Center,
            Al::R => crate::rackkit::Align::Right,
        };
        let size = (t.px * 0.62).max(4.0);
        let mut text = t.text.clone();
        let room = if al == crate::rackkit::Align::Center { 2.0 * (t.x.min(W - t.x)) } else { W - t.x - 40.0 };
        let width = crate::rackkit::text_width(&text, size);
        let size = if width > room && room > 20.0 { size * room / width } else { size };
        text = text.to_uppercase();
        crate::rackkit::text(&mut out, t.x, t.y - size, &text, size, t.color, al);
    }
    out.into_image()
}

/// The simple face at the defaults, for the explorer's card
pub fn thumb(width: u32) -> Arc<RenderImage> {
    preview(None, &UiState::default(), &Building::default(), width)
}

enum Drag {
    Knob { hit: usize, start_y: f32, start: f64, gesture: Gesture, last: f64 },
    Bars { hit: usize, gesture: Gesture, vals: Vec<f64> },
    Point { hit: usize, gesture: Gesture, start: (f32, f32), dt: f64, val: f64 },
}

pub struct ZynFace<H: PortHost> {
    host: Entity<H>,
    node: NodeId,
    ui: UiState,
    images: ImageCache<u64>,
    scene: Scene,
    drag: Option<Drag>,
    zoom: f32,
    started: Instant,
    /// The value shown beside the knob being turned
    shown: Option<(f32, f32, String)>,
    _observe: Subscription,
    _release: Subscription,
}

impl<H: PortHost> gpui::EventEmitter<PanelEvent> for ZynFace<H> {}
impl<H: PortHost> gpui::EventEmitter<Ev> for ZynFace<H> {}

impl<H: PortHost> std::fmt::Debug for ZynFace<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZynFace").field("node", &self.node).finish_non_exhaustive()
    }
}

/// The face of a Zyn node
pub fn open<H: PortHost>(node: NodeId, host: Entity<H>, cx: &mut App) -> Entity<ZynFace<H>> {
    cx.new(|cx| ZynFace::new(host, node, cx))
}

impl<H: PortHost> ZynFace<H> {
    pub fn new(host: Entity<H>, node: NodeId, cx: &mut Context<Self>) -> Self {
        let release = cx.on_release(|f: &mut Self, cx: &mut App| {
            let pictures = f.images.release();
            crate::image_cache::orphan(cx, pictures);
            let host = f.host.clone();
            host.update(cx, |h, _| {
                h.close_gestures();
            });
        });
        let observe = cx.observe(&host, |_, _, cx| cx.notify());
        ZynFace {
            host,
            node,
            ui: UiState::default(),
            images: ImageCache::default(),
            scene: Scene::default(),
            drag: None,
            zoom: 1.0,
            started: Instant::now(),
            shown: None,
            _observe: observe,
            _release: release,
        }
    }

    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(0.25, 4.0);
        if zoom != self.zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    /// Opens the editor on a tab (the tests and the window's shortcuts)
    pub fn show_editor(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.ui.editing = true;
        self.ui.tab = tab;
        cx.notify();
    }

    pub fn ui(&self) -> &UiState {
        &self.ui
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    fn doc(&self, cx: &App) -> Doc {
        Doc::new(self.host.read(cx).port().find(self.node).and_then(|n| n.get("state").cloned()))
    }

    fn building(&self, cx: &App) -> Building {
        use lm_port::{Loading, Target as T};
        let port = self.host.read(cx).port();
        let load = port.loading(&T::Node(self.node));
        let (active, progress) = match load {
            Loading::Visible { progress, .. } => (true, progress),
            Loading::Pending => (true, None),
            _ => (false, None),
        };
        let cancellable = port.activity().iter().any(|a| a.target == T::Node(self.node) && a.cancellable);
        Building { active, progress, cancellable }
    }

    // ---- writing

    fn param_op(&self, key: &str, v: f64) -> Option<EditOp> {
        let value = Value::real(v).ok()?;
        Some(EditOp::Set {
            id: Ref::Id(self.node),
            path: vec![PathStep::key("state"), PathStep::key("params"), PathStep::key(key)],
            value,
        })
    }

    /// The edit that sets a target to a number (or a value)
    fn op_for(&self, t: &Tgt, v: Value, cx: &App) -> Option<(EditOp, Option<(&'static str, f64)>)> {
        match t {
            Tgt::Param(k) => {
                let x = v.as_real().or_else(|| v.as_int().map(|i| i as f64))?;
                Some((self.param_op(k, x)?, Some((*k, x))))
            }
            Tgt::Path(p) => Some((self.doc(cx).set_op(self.node, p, v)?, None)),
        }
    }

    /// One edit as one undo step
    fn apply(&mut self, name: &str, t: &Tgt, v: Value, cx: &mut Context<Self>) {
        let Some((op, live)) = self.op_for(t, v, cx) else { return };
        let node = self.node;
        let label = Label::new(name_label(name));
        self.host.update(cx, |h, _| {
            if let Some((k, x)) = live {
                h.port_mut().param_write(node, k, x as f32);
            }
            h.report(|pt| pt.apply(label, vec![op]));
        });
        cx.notify();
    }

    /// One step of a drag
    fn step(&mut self, g: Gesture, t: &Tgt, v: Value, cx: &mut Context<Self>) {
        let Some((op, live)) = self.op_for(t, v, cx) else { return };
        let node = self.node;
        self.host.update(cx, |h, _| {
            if let Some((k, x)) = live {
                h.port_mut().param_write(node, k, x as f32);
            }
            h.gesture_apply(g, vec![op]);
        });
        cx.notify();
    }

    fn begin(&mut self, name: &str, cx: &mut Context<Self>) -> Gesture {
        let label = Label::new(name_label(name));
        self.host.update(cx, |h, _| h.gesture_begin(label))
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        let g = match self.drag.take() {
            Some(Drag::Knob { gesture, .. } | Drag::Bars { gesture, .. } | Drag::Point { gesture, .. }) => gesture,
            None => return,
        };
        self.shown = None;
        self.host.update(cx, |h, _| h.gesture_commit(g));
        cx.notify();
    }

    fn number(v: f64, int: bool) -> Value {
        if int { Value::int(v.round() as i64) } else { Value::real(v).unwrap_or_default() }
    }

    fn current(&self, t: &Tgt, cx: &App) -> f64 {
        match t {
            Tgt::Param(k) => self.doc(cx).param(k, 0.0),
            Tgt::Path(p) => self.doc(cx).real(p),
        }
    }

    // ---- the mouse

    fn hit_at(&self, x: f32, y: f32) -> Option<usize> {
        self.scene.hits.iter().rposition(|h| x >= h.x && x < h.x + h.w && y >= h.y && y < h.y + h.h)
    }

    fn mouse_down(&mut self, x: f32, y: f32, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(i) = self.hit_at(x, y) else { return };
        let hit = self.scene.hits[i].clone();
        if ev.button == MouseButton::Right {
            if let Act::Knob { t, .. } = &hit.act {
                let node = NodeRef::Id(self.node);
                let target = match t {
                    Tgt::Param(k) => MapTarget::Param { node, key: (*k).to_owned() },
                    Tgt::Path(p) => {
                        let mut path = vec![PathStep::key("state")];
                        path.extend(doc::steps(p));
                        MapTarget::Field { node, path }
                    }
                };
                cx.emit(PanelEvent::OpenBinding(target));
            }
            return;
        }
        if ev.button != MouseButton::Left && ev.button != MouseButton::Middle {
            return;
        }
        match hit.act {
            Act::Knob { t, lo, hi, int, def } => {
                if ev.button == MouseButton::Middle || ev.click_count >= 2 {
                    self.apply(&hit.name, &t, Self::number(def.clamp(lo, hi), int), cx);
                    return;
                }
                if let Tgt::Param(k) = &t {
                    if let Some(m) = layout::MACROS.iter().position(|m| m == k) {
                        self.ui.last_macro = m;
                    }
                }
                let start = self.current(&t, cx);
                let gesture = self.begin(&hit.name, cx);
                self.shown = Some((hit.x + hit.w / 2.0, hit.y, fmt_value(start, int)));
                self.drag = Some(Drag::Knob { hit: i, start_y: y, start, gesture, last: start });
                cx.notify();
            }
            Act::Set { t, v } => self.apply(&hit.name, &t, v, cx),
            Act::Toggle { t } => {
                let on = match &t {
                    Tgt::Path(p) => self.doc(cx).flag(p),
                    Tgt::Param(_) => false,
                };
                self.apply(&hit.name, &t, Value::bool(!on), cx);
            }
            Act::Ui(u) => self.ui_act(u, cx),
            Act::Event(e) => cx.emit(e),
            Act::Cancel => {
                let ops: Vec<_> = self
                    .host
                    .read(cx)
                    .port()
                    .activity()
                    .iter()
                    .filter(|a| a.target == lm_port::Target::Node(self.node) && a.cancellable)
                    .map(|a| a.id)
                    .collect();
                self.host.update(cx, |h, _| {
                    for id in ops {
                        h.port_mut().cancel(id);
                    }
                });
            }
            Act::Bars { path, n, hi, centered } => {
                let mut vals = self.doc(cx).list(&path);
                vals.resize(n, 0.0);
                let gesture = self.begin(&hit.name, cx);
                self.drag = Some(Drag::Bars { hit: i, gesture, vals });
                self.bars_to(i, x, y, &path, n, hi, centered, cx);
            }
            Act::Point { path, i: idx } => {
                let dts = self.doc(cx).list(&format!("{path}.point_dt"));
                let vals = self.doc(cx).list(&format!("{path}.point_val"));
                let gesture = self.begin(&hit.name, cx);
                self.drag = Some(Drag::Point {
                    hit: i,
                    gesture,
                    start: (x, y),
                    dt: dts.get(idx).copied().unwrap_or(0.0),
                    val: vals.get(idx).copied().unwrap_or(0.0),
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn bars_to(
        &mut self,
        hit: usize,
        x: f32,
        y: f32,
        path: &str,
        n: usize,
        hi: f64,
        centered: bool,
        cx: &mut Context<Self>,
    ) {
        let h = self.scene.hits[hit].clone();
        let k = (((x - h.x) / h.w * n as f32) as isize).clamp(0, n as isize - 1) as usize;
        let frac = (1.0 - f64::from((y - h.y) / h.h)).clamp(0.0, 1.0);
        // (an additive harmonic is silent at 64: the bar's height is how far above it)
        let v = if centered { (64.0 + frac * 63.0).round() } else { (frac * hi).round() };
        let Some(Drag::Bars { gesture, vals, .. }) = &mut self.drag else { return };
        vals[k] = v;
        let (g, list) = (*gesture, Value::list(vals.iter().map(|v| Value::int(*v as i64))));
        self.step(g, &Tgt::Path(path.to_owned()), list, cx);
    }

    fn mouse_move(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        match &self.drag {
            Some(Drag::Knob { hit, start_y, start, gesture, last }) => {
                let (hit, start_y, start, g, last) = (*hit, *start_y, *start, *gesture, *last);
                let Act::Knob { t, lo, hi, int, .. } = self.scene.hits[hit].act.clone() else { return };
                let v = (start + f64::from(start_y - y) / 200.0 * (hi - lo)).clamp(lo, hi);
                let v = if int { v.round() } else { v };
                self.shown = Some((
                    self.scene.hits[hit].x + self.scene.hits[hit].w / 2.0,
                    self.scene.hits[hit].y,
                    fmt_value(v, int),
                ));
                if v != last {
                    if let Some(Drag::Knob { last, .. }) = &mut self.drag {
                        *last = v;
                    }
                    self.step(g, &t, Self::number(v, int), cx);
                } else {
                    cx.notify();
                }
            }
            Some(Drag::Bars { hit, .. }) => {
                let hit = *hit;
                let Act::Bars { path, n, hi, centered } = self.scene.hits[hit].act.clone() else { return };
                self.bars_to(hit, x, y, &path, n, hi, centered, cx);
            }
            Some(Drag::Point { hit, gesture, start, dt, val }) => {
                let (hit, g, start, dt, val) = (*hit, *gesture, *start, *dt, *val);
                let Act::Point { path, i } = self.scene.hits[hit].act.clone() else { return };
                let nv = (val - f64::from(y - start.1) / 120.0 * 127.0).clamp(0.0, 127.0).round();
                let ndt = if i == 0 { dt } else { (dt + f64::from(x - start.0) / 4.0).clamp(0.0, 127.0).round() };
                let mut dts = self.doc(cx).list(&format!("{path}.point_dt"));
                let mut vals = self.doc(cx).list(&format!("{path}.point_val"));
                dts.resize(40, 0.0);
                vals.resize(40, 0.0);
                dts[i] = ndt;
                vals[i] = nv;
                let list = |v: &[f64]| Value::list(v.iter().map(|x| Value::int(*x as i64)));
                self.step(g, &Tgt::Path(format!("{path}.point_dt")), list(&dts), cx);
                self.step(g, &Tgt::Path(format!("{path}.point_val")), list(&vals), cx);
            }
            None => {}
        }
    }

    fn scroll(&mut self, x: f32, y: f32, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(i) = self.hit_at(x, y) else { return };
        let Act::Knob { t, lo, hi, int, .. } = self.scene.hits[i].act.clone() else { return };
        let up = match ev.delta {
            ScrollDelta::Lines(d) => d.y > 0.0,
            ScrollDelta::Pixels(d) => d.y > px(0.),
        };
        let step = if int && hi - lo <= 200.0 { 1.0 } else { (hi - lo) / 100.0 };
        let v = (self.current(&t, cx) + if up { step } else { -step }).clamp(lo, hi);
        let name = self.scene.hits[i].name.clone();
        self.apply(&name, &t, Self::number(v, int), cx);
    }

    fn ui_act(&mut self, u: Ui, cx: &mut Context<Self>) {
        match u {
            Ui::Edit => self.ui.editing = true,
            Ui::Back => self.ui.editing = false,
            Ui::Tab(t) => self.ui.tab = t,
            Ui::Voice(v) => self.ui.voice = v,
            Ui::Item(i) => self.ui.item = i,
            Ui::EnvOwner(o) => {
                self.ui.env_owner = o;
                self.ui.env_kind = 0;
            }
            Ui::EnvKind(k) => self.ui.env_kind = k,
            Ui::FilterOwner(o) => self.ui.filter_owner = o,
            Ui::Slot(s) => self.ui.slot = s,
        }
        cx.notify();
    }
}

fn fmt_value(v: f64, int: bool) -> String {
    if int { format!("{}", v.round() as i64) } else { format!("{v:.2}") }
}

/// A label is a static text of the undo list: the control's name, kept for the program's lifetime
fn name_label(name: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{LazyLock, Mutex};
    static NAMES: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
    let mut set = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = set.get(name) {
        return s;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    set.insert(leaked);
    leaked
}

impl<H: PortHost> Render for ZynFace<H> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let z = self.zoom;
        let doc = self.doc(cx);
        let building = self.building(cx);
        if building.active {
            crate::pace::again(window, cx);
        }
        let phase = (self.started.elapsed().as_secs_f32() * 300.0) % 360.0;
        // (an item that is gone: the selection goes back to the first)
        let items = doc.len("items").max(1);
        if self.ui.item >= items {
            self.ui.item = 0;
        }
        self.scene = layout::build(&doc, &self.ui, &building, phase);
        let scale = window.scale_factor() * z;
        self.images.begin_frame();
        let mut images: Vec<(Bounds<Pixels>, Arc<RenderImage>)> = Vec::with_capacity(self.scene.prims.len());
        for p in &self.scene.prims {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            format!("{:?}", p.what).hash(&mut hasher);
            (p.w.to_bits(), p.h.to_bits(), scale.to_bits()).hash(&mut hasher);
            let key = hasher.finish();
            let image = match self.images.get(&key) {
                Some(i) => i,
                None => {
                    let i = p.draw(scale).into_image();
                    self.images.insert(key, i.clone(), false);
                    i
                }
            };
            let at = Bounds::new(point(px(p.x * z), px(p.y * z)), size(px(p.w * z), px(p.h * z)));
            images.push((at, image));
        }
        let stale = self.images.take_stale();
        let mut texts = self.scene.texts.clone();
        if let Some((x, y, s)) = &self.shown {
            texts.push(Txt { x: *x, y: *y - 4.0, px: 13.0, text: s.clone(), color: 0xffffff, al: Al::C, bold: true });
        }
        let weak = cx.entity().downgrade();
        let (w, h) = (W * z, H * z);
        div()
            .id("zyn-face")
            .debug_selector(|| "panel-zyn".into())
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .bg(rgb(0x0b0c0d))
            .child(
                canvas(
                    move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, cx| paint(bounds, hitbox, images, stale, texts, weak, z, window, cx),
                )
                .absolute()
                .top_0()
                .left_0()
                .w(px(w))
                .h(px(h)),
            )
            .child(crate::host::release_guard(self.host.downgrade()))
    }
}

#[allow(clippy::too_many_arguments)]
fn paint<H: PortHost>(
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
    images: Vec<(Bounds<Pixels>, Arc<RenderImage>)>,
    stale: Vec<Arc<RenderImage>>,
    texts: Vec<Txt>,
    weak: WeakEntity<ZynFace<H>>,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let o = bounds.origin;
    for (b, image) in images {
        let at = Bounds::new(o + b.origin, b.size);
        let _ = window.paint_image(at, at, Default::default(), image, 0, false);
    }
    for image in stale {
        let _ = window.drop_image(image);
    }
    crate::image_cache::drop_orphans(window, cx);
    let font = window.text_style().font();
    for t in texts {
        let mut f = font.clone();
        if t.bold {
            f.weight = FontWeight::BOLD;
        }
        let font_id = window.text_system().resolve_font(&f);
        let run = TextRun {
            len: t.text.len(),
            font: f,
            color: rgb(t.color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size_px = px(t.px * zoom);
        let ascent = window.text_system().ascent(font_id, size_px);
        let descent = window.text_system().descent(font_id, size_px);
        let line = window.text_system().shape_line(t.text.into(), size_px, &[run], None);
        let lw = line.width.as_f32();
        let left = match t.al {
            Al::L => t.x * zoom,
            Al::C => t.x * zoom - lw / 2.0,
            Al::R => t.x * zoom - lw,
        };
        let top = px(t.y * zoom) - ascent;
        let _ = line.paint(o + point(px(left), top), ascent + descent.abs(), TextAlign::Left, None, window, cx);
    }
    let local = move |p: gpui::Point<Pixels>| ((p.x - o.x).as_f32() / zoom, (p.y - o.y).as_f32() / zoom);
    let w = weak.clone();
    let hb = hitbox.clone();
    window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !hb.is_hovered(window) {
            return;
        }
        let (x, y) = local(ev.position);
        let _ = w.update(cx, |f, cx| f.mouse_down(x, y, ev, cx));
    });
    let w = weak.clone();
    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Bubble || ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (x, y) = local(ev.position);
        let _ = w.update(cx, |f, cx| f.mouse_move(x, y, cx));
    });
    let w = weak.clone();
    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
        if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
            return;
        }
        let _ = w.update(cx, |f, cx| f.end(cx));
    });
    window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
            return;
        }
        let (x, y) = local(ev.position);
        let _ = weak.update(cx, |f, cx| f.scroll(x, y, ev, cx));
    });
}

#[allow(dead_code)]
fn _unused(_: &Hit) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every state of the face draws: the simple one and each tab of the editor, with the PAD building; the pictures
    /// are saved to be looked at when `LM_THUMBS=<dir>` is set
    #[test]
    fn every_state_of_the_face_draws() {
        let dir = std::env::var_os("LM_THUMBS").map(std::path::PathBuf::from);
        let state = Some(doc::full_state());
        let mut shots: Vec<(String, UiState, Building)> =
            vec![("simple".into(), UiState::default(), Building::default())];
        let names = ["add", "sub", "pad", "env", "filters", "effects"];
        for (t, n) in Tab::ALL.iter().zip(names) {
            let ui = UiState { editing: true, tab: *t, ..UiState::default() };
            let building = Building { active: *t == Tab::Pad, progress: Some(0.58), cancellable: true };
            shots.push((format!("editor-{n}"), ui, building));
        }
        shots.push((
            "editor-env-sub".into(),
            UiState { editing: true, tab: Tab::Env, env_owner: 2, ..UiState::default() },
            Building::default(),
        ));
        shots.push((
            "editor-filters-formant".into(),
            UiState { editing: true, tab: Tab::Filters, filter_owner: 2, ..UiState::default() },
            Building::default(),
        ));
        for (name, ui, building) in shots {
            let image = preview(state.clone(), &ui, &building, 1100);
            assert_eq!(image.size(0).width.0, 1100, "{name}");
            if let Some(dir) = &dir {
                std::fs::create_dir_all(dir).unwrap();
                let (bytes, n) = (image.as_bytes(0).unwrap(), 1100u32);
                let mut rgba = image::RgbaImage::new(n, image.size(0).height.0 as u32);
                for (i, p) in bytes.chunks_exact(4).enumerate() {
                    rgba.put_pixel(i as u32 % n, i as u32 / n, image::Rgba([p[2], p[1], p[0], p[3]]));
                }
                rgba.save(dir.join(format!("zyn-{name}.png"))).unwrap();
            }
        }
    }
}
