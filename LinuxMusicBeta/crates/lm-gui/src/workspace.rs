//! The shell: the transport bar over everything, the page tabs (Composition, Mixing: separate pages, the user's
//! decision of 19/11), the docks for the editors and side windows, the modals, the keys of the registry, and asking
//! before losing changes. It owns the `Core` entity and the page views, and redraws when the core says something
//! changed (it observes the entity) or, while playing, every display frame (the cursor).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, FontWeight, Render, SharedString, Subscription, Window,
    canvas, div, prelude::*, px,
};
use lm_port::trees::ui;
use lm_port::{CorePort, NodeId, PathStep, Value};

use crate::actions::*;
use crate::core::Core;
use crate::pages::composition::CompositionPage;
use crate::pages::desk::rgb as gear_rgb;
use crate::pages::mixing::MixingPage;
use crate::pages::ssl::{pal, panel_bg};
use crate::pages::{Page, gear, toolbar, transport};
use crate::screens::{self, Placement, Screen, ScreenCx};
use crate::ui::{THEME, button, c, tr};

pub const TABS_H: f32 = 30.0;
/// Height of what is above the page: the transport bar and the tabs
pub const CHROME_H: f32 = crate::view::TRANSPORT_H + TABS_H;
/// What is above the page in the window: the transport bar and the tabs, and the window's own menu bar when it draws
/// one (every platform but macOS): the pages size themselves to what is left
pub const fn chrome_h() -> f32 {
    CHROME_H + if crate::menus::in_window() { crate::menus::BAR_H } else { 0.0 }
}
const BOTTOM_DOCK_H: f32 = 300.0;
const SIDE_DOCK_W: f32 = 380.0;

/// What waits for the user's answer before losing changes
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Quit,
    Close,
    /// An action that replaces the project (`project.open`, `project.new`), run after the answer
    Run(String, Value),
}

pub struct Workspace {
    pub core: Entity<Core>,
    focus: FocusHandle,
    /// The whole shell: whether the focus is inside it says that the focused element is still drawn (a handle of a
    /// field that is no longer drawn takes every key to nothing: no shortcut works until a click)
    shell: FocusHandle,
    /// The focused handle that was not in the last frame at the last render (see `render`)
    focus_unseen: Option<FocusHandle>,
    pub page: Page,
    pub composition: Entity<CompositionPage>,
    pub mixing: Entity<MixingPage>,
    open: Vec<(Screen, AnyView)>,
    /// The plugin whose window is open (the instrument's or an effect's): the selection's `plugin` (I-21.2)
    focused_plugin: Option<NodeId>,
    pub display_format: transport::DisplayFormat,
    pub tempo_drag: Option<transport::TempoDrag>,
    /// Asking before losing changes
    pub confirm: Option<Pending>,
    /// The control the MIDI binding window shows (I-21.2)
    pub binding: Option<lm_port::MapTarget>,
    /// A screen closed: the focus comes back to the shell at the next render
    refocus: bool,
    /// The project shown (its folder and name): when it changes, the arrangement comes to the front (F-ARR-013)
    project_key: String,
    _observe: Subscription,
    /// The pages' changes: the selection goes to the interface document when it changes
    _pages: [Subscription; 2],
    /// The docks' sizes (the editors' height, the side windows' widths), dragged by their splitters and kept in the
    /// interface document (`docks`)
    pub docks: Docks,
    dock_drag: Option<(DockEdge, f32, f32)>,
    /// The docks folded away (a double click on the splitter folds and unfolds): bottom, left, right
    collapsed: [bool; 3],
    /// Tap Tempo's taps and the clock they are counted on
    pub tap: crate::tap::TapTempo,
    pub tap_clock: Instant,
    /// The time signature's editor is open in the transport
    pub sig_editor: bool,
    /// The pre-roll's or the count-in's typed value (right click on its chip)
    pub bars_field: Option<transport::BarsField>,
    /// The tempo typed in place (double click on it), with its subscription; and the tempo's click menu (right click)
    pub tempo_input: Option<(Entity<gpui_component::input::InputState>, Subscription)>,
    /// The tempo's menu (right click), open at the click
    pub tempo_menu: Option<gpui::Point<gpui::Pixels>>,
    /// The floating notices (F-JAN-013), and the notices already seen (id and how many times it came)
    pub toasts: Vec<Toast>,
    seen_notices: HashMap<u64, u32>,
    toast_seq: u64,
    /// Closes the open gestures when this window loses the focus
    _activation: gpui::Subscription,
    /// The in-window menu bar's open menu (Linux)
    pub menu_open: Option<usize>,
    /// The submenu open inside it (the recent projects, the templates)
    pub menu_sub: Option<crate::menus::Dynamic>,
    /// The time of the last autosave seen (`status.autosave.at`), and until when the Save button shows it (F-JAN-008)
    autosave_seen: String,
    save_flash: Option<Instant>,
    /// The window's title as last set (it is set again only when it changes)
    window_title: String,
    /// The recent projects and templates the native menu bar was last set with (it is set again when they change)
    native_menus: String,
    /// A fresh error about the audio device came: Settings opens on the Audio page (F-JAN-003)
    device_failed: bool,
    /// The pages and screens in a window of their own (F-JAN-006), with the window
    detached: Vec<(Detachable, gpui::AnyWindowHandle)>,
    /// The plugins whose panel is in a window of its own (too large for a dock), by node
    popups: Vec<(NodeId, gpui::AnyWindowHandle)>,
    /// The rack units opened large, in windows of their own (the zoom button on a unit)
    zooms: Vec<(NodeId, gpui::AnyWindowHandle)>,
}

/// What a detached window shows: the page or screen, with the guard that closes the gestures a release outside
/// the window or a lost focus would leave open (the main window has its own in the workspace)
struct Hosted {
    view: AnyView,
    core: Entity<Core>,
    activation: Option<gpui::Subscription>,
}

impl Render for Hosted {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activation.is_none() {
            self.activation = Some(lm_gui_plugins::guard_activation(self.core.clone(), window, cx));
        }
        div()
            .size_full()
            .child(self.view.clone())
            .child(lm_gui_plugins::release_guard(self.core.downgrade()))
            .children(crate::overlay::current(window, cx).map(|v| {
                div()
                    .id("file-scrim-detached")
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::rgba(THEME.scrim))
                    .child(v)
            }))
    }
}

/// A plugin's panel in a window of its own: it closes when its node is gone
struct PluginPopup {
    view: AnyView,
    core: Entity<Core>,
    node: NodeId,
    activation: Option<gpui::Subscription>,
    _observe: gpui::Subscription,
}

impl Render for PluginPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activation.is_none() {
            self.activation = Some(lm_gui_plugins::guard_activation(self.core.clone(), window, cx));
        }
        if self.core.read(cx).port().find(self.node).is_none() {
            window.remove_window();
        }
        div()
            .size_full()
            .bg(c(THEME.bg1))
            .child(self.view.clone())
            .child(lm_gui_plugins::release_guard(self.core.downgrade()))
    }
}

/// A rack unit's faceplate in a window of its own, drawn as large as the window lets it (the zoom of the rack's
/// unit): the same face as in the rack, with its POWER switch as the effect's bypass
struct ZoomPopup {
    panel: Entity<lm_gui_plugins::PluginPanel<Core>>,
    plugin: String,
    /// The face's own size (at zoom 1)
    base: (f32, f32),
    core: Entity<Core>,
    node: NodeId,
    activation: Option<gpui::Subscription>,
    _observe: gpui::Subscription,
}

impl Render for ZoomPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activation.is_none() {
            self.activation = Some(lm_gui_plugins::guard_activation(self.core.clone(), window, cx));
        }
        let Some(view) = self.core.read(cx).port().find(self.node) else {
            window.remove_window();
            return div().into_any_element();
        };
        let bypass = view.get("bypass").and_then(Value::as_bool).unwrap_or(false);
        // the face fills the window, its proportions kept
        let size = window.viewport_size();
        let zoom = (size.width.as_f32() / self.base.0).min(size.height.as_f32() / self.base.1).clamp(0.25, 4.0);
        self.panel.update(cx, |p, cx| p.set_zoom(zoom, cx));
        let (node, core) = (self.node, self.core.clone());
        div()
            .size_full()
            .bg(gpui::rgb(0x18191b))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w(px(self.base.0 * zoom))
                    .h(px(self.base.1 * zoom))
                    .when(bypass, |d| d.opacity(0.55))
                    .child(self.panel.clone())
                    .children(lm_gui_plugins::rack_power_area(&self.plugin).map(|(x, y, w, h)| {
                        div()
                            .id("zoom-power")
                            .absolute()
                            .left(px((x - w / 2.0) * zoom))
                            .top(px((y - h / 2.0) * zoom))
                            .w(px(w * zoom))
                            .h(px(h * zoom))
                            .cursor_pointer()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                crate::screens::instrument::apply_ops(
                                    &core,
                                    "Bypass",
                                    vec![lm_port::EditOp::set(node, &["bypass"], Value::bool(!bypass))],
                                    cx,
                                );
                            }))
                    })),
            )
            .child(lm_gui_plugins::release_guard(self.core.downgrade()))
            .into_any_element()
    }
}

/// A floating notice: its text, its color, and its number (it goes away by itself)
#[derive(Clone, Debug)]
pub struct Toast {
    pub seq: u64,
    pub notice: u64,
    pub text: String,
    pub color: u32,
}

/// How long the Save button stays lit after an autosave
const SAVE_FLASH: Duration = Duration::from_millis(1200);
/// How long a floating notice stays
const TOAST_LIFE: Duration = Duration::from_secs(4);
/// How many show at once
const TOASTS_MAX: usize = 4;

/// What can be in a window of its own: a page (the mixer) or a docked screen (an editor)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detachable {
    Page(Page),
    Screen(Screen),
}

impl Detachable {
    /// How the interface document remembers it
    pub fn key(self) -> String {
        match self {
            Detachable::Page(p) => format!("page:{p:?}"),
            Detachable::Screen(s) => format!("screen:{s:?}"),
        }
    }

    pub fn parse(key: &str) -> Option<Detachable> {
        let (kind, name) = key.split_once(':')?;
        match kind {
            "page" => {
                [Page::Composition, Page::Mixing].into_iter().find(|p| format!("{p:?}") == name).map(Detachable::Page)
            }
            "screen" => Screen::ALL
                .iter()
                .find(|s| format!("{s:?}") == name && s.placement() != Placement::Modal)
                .map(|s| Detachable::Screen(*s)),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Detachable::Page(p) => p.title(),
            Detachable::Screen(s) => s.title(),
        }
    }
}

/// The docks' sizes, in logical pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Docks {
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEdge {
    Bottom,
    Left,
    Right,
}

impl DockEdge {
    fn index(self) -> usize {
        match self {
            DockEdge::Bottom => 0,
            DockEdge::Left => 1,
            DockEdge::Right => 2,
        }
    }

    fn key(self) -> &'static str {
        match self {
            DockEdge::Bottom => "bottom",
            DockEdge::Left => "left",
            DockEdge::Right => "right",
        }
    }
    fn range(self) -> (f32, f32) {
        match self {
            DockEdge::Bottom => (140.0, 900.0),
            DockEdge::Left | DockEdge::Right => (220.0, 1000.0),
        }
    }
}

impl Workspace {
    pub fn new(port: Box<dyn CorePort>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let core = cx.new(|cx| Core::new(port, cx));
        let weak = cx.weak_entity();
        let composition = cx.new(|cx| CompositionPage::new(core.clone(), weak.clone(), cx));
        let mixing = cx.new(|cx| MixingPage::new(core.clone(), weak.clone(), cx));
        let observe = cx.observe(&core, |_, _, cx| cx.notify());
        let activation = lm_gui_plugins::guard_activation(core.clone(), window, cx);
        let pages = [
            cx.observe(&composition, |ws, _, cx| ws.write_selection(cx)),
            cx.observe(&mixing, |ws, _, cx| ws.write_selection(cx)),
        ];
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // the Biblioteca's fold, as the interface document kept it (`library.collapsed`)
        let mut collapsed = [false; 3];
        collapsed[DockEdge::Left.index()] = core
            .read(cx)
            .port()
            .ui()
            .get("library")
            .and_then(|l| l.get("collapsed"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let docks = {
            let saved = core.read(cx).port().ui().get("docks").cloned().unwrap_or_default();
            let size = |e: DockEdge, d: f32| {
                let (lo, hi) = e.range();
                saved.get(e.key()).and_then(lm_port::Value::as_int).map_or(d, |v| (v as f32).clamp(lo, hi))
            };
            Docks {
                bottom: size(DockEdge::Bottom, BOTTOM_DOCK_H),
                left: size(DockEdge::Left, SIDE_DOCK_W),
                right: size(DockEdge::Right, SIDE_DOCK_W),
            }
        };
        let mut ws = Workspace {
            core,
            focus,
            shell: cx.focus_handle(),
            focus_unseen: None,
            page: if std::env::var("LM_PAGE").as_deref() == Ok("mixing") { Page::Mixing } else { Page::Composition },
            composition,
            mixing,
            open: Vec::new(),
            focused_plugin: None,
            display_format: Default::default(),
            tempo_drag: None,
            confirm: None,
            binding: None,
            refocus: false,
            project_key: String::new(),
            _observe: observe,
            _pages: pages,
            docks,
            dock_drag: None,
            collapsed,
            tap: Default::default(),
            tap_clock: Instant::now(),
            sig_editor: false,
            bars_field: None,
            tempo_input: None,
            tempo_menu: None,
            toasts: Vec::new(),
            seen_notices: HashMap::new(),
            toast_seq: 0,
            menu_open: None,
            menu_sub: None,
            autosave_seen: String::new(),
            save_flash: None,
            window_title: String::new(),
            native_menus: String::new(),
            device_failed: false,
            detached: Vec::new(),
            popups: Vec::new(),
            zooms: Vec::new(),
            _activation: activation,
        };
        // the program's own file dialog answers for the files of the core's disk
        crate::screens::filedialog::install(cx.weak_entity(), ws.core.clone(), window, cx);
        // what is there at the start is not news: only the notices that come later float
        let first = ws.core.update(cx, |core, _| core.port_mut().notices());
        ws.seen_notices = first.iter().map(|n| (n.id, n.repeats)).collect();
        // LM_OPEN=Settings,PianoRoll... opens screens at start (screenshots, and each author's own testing)
        if let Ok(list) = std::env::var("LM_OPEN") {
            for name in list.split(',') {
                if let Some(s) = Screen::ALL.iter().find(|s| format!("{s:?}") == name.trim()) {
                    ws.open(*s, None, window, cx);
                }
            }
        }
        // the windows the last session left detached (the interface document), after the first frame
        let saved: Vec<Detachable> = ws
            .core
            .read(cx)
            .port()
            .ui()
            .get("detached")
            .map(|l| l.items().filter_map(|v| v.as_text().and_then(Detachable::parse)).collect())
            .unwrap_or_default();
        if !saved.is_empty() {
            cx.defer_in(window, move |ws, window, cx| {
                for d in saved {
                    if let Detachable::Screen(s) = d {
                        ws.open(s, None, window, cx);
                    }
                    ws.detach(d, cx);
                }
            });
        }
        ws
    }

    /// Opens a screen, on a node when it edits one (an item for the Piano Roll, a plugin for its window)
    pub fn open(&mut self, s: Screen, target: Option<NodeId>, window: &mut Window, cx: &mut Context<Self>) {
        let place = s.placement();
        // a screen opening in a folded area unfolds it
        match place {
            Placement::Bottom => self.collapsed[DockEdge::Bottom.index()] = false,
            Placement::Left => self.collapsed[DockEdge::Left.index()] = false,
            Placement::Right => self.collapsed[DockEdge::Right.index()] = false,
            _ => {}
        }
        if let Some(i) = self.open.iter().position(|(o, _)| *o == s) {
            if target.is_none() {
                return;
            }
            self.open.remove(i);
        }
        // one modal at a time, one screen per dock
        if let Some(d) = self.detached.iter().position(|(d, _)| *d == Detachable::Screen(s)) {
            // asking for a detached screen brings it back
            self.dock(self.detached[d].0, cx);
        }
        let detached: Vec<Screen> = self
            .detached
            .iter()
            .filter_map(|(d, _)| if let Detachable::Screen(s) = d { Some(*s) } else { None })
            .collect();
        self.open.retain(|(o, _)| o.placement() != place || detached.contains(o));
        if matches!(s, Screen::Effect | Screen::Instrument) {
            self.focused_plugin = target;
            // after the current update: the page that opened the window may be the one being updated
            let me = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = me.update(cx, |ws, cx| ws.write_selection(cx));
            });
        }
        let binding = if matches!(s, Screen::MidiBinding | Screen::Modulator) { self.binding.clone() } else { None };
        let scx = ScreenCx { core: self.core.clone(), workspace: cx.weak_entity(), screen: s, target, binding };
        let view = screens::open(scx, window, cx);
        self.open.push((s, view));
        cx.notify();
    }

    pub fn close(&mut self, s: Screen, cx: &mut Context<Self>) {
        if matches!(s, Screen::Effect | Screen::Instrument)
            && !self.open.iter().any(|(o, _)| *o != s && matches!(o, Screen::Effect | Screen::Instrument))
        {
            self.focused_plugin = None;
        }
        self.open.retain(|(o, _)| *o != s);
        if self.detached.iter().any(|(d, _)| *d == Detachable::Screen(s)) {
            self.dock(Detachable::Screen(s), cx);
        }
        // the screen may have held the focus: the shell takes it back at the next frame, or the keys reach nothing
        self.refocus = true;
        cx.notify();
    }

    pub fn is_open(&self, s: Screen) -> bool {
        self.open.iter().any(|(o, _)| *o == s)
    }

    /// An open screen's view (the tests reach the screen's own state through it)
    #[cfg(all(test, debug_assertions))]
    pub fn screen_view(&self, s: Screen) -> Option<AnyView> {
        self.open.iter().find(|(o, _)| *o == s).map(|(_, v)| v.clone())
    }

    fn docked(&self, p: Placement) -> Option<AnyView> {
        self.open
            .iter()
            .find(|(s, _)| s.placement() == p && !self.is_detached(Detachable::Screen(*s)))
            .map(|(_, v)| v.clone())
    }

    pub fn is_detached(&self, d: Detachable) -> bool {
        self.detached.iter().any(|(o, _)| *o == d)
    }

    /// The view a detachable shows
    fn view_of(&self, d: Detachable) -> Option<AnyView> {
        match d {
            Detachable::Page(Page::Composition) => Some(self.composition.clone().into()),
            Detachable::Page(Page::Mixing) => Some(self.mixing.clone().into()),
            Detachable::Screen(s) => self.open.iter().find(|(o, _)| *o == s).map(|(_, v)| v.clone()),
        }
    }

    /// Puts a page or an open screen in a window of its own (F-JAN-006); closing that window docks it back
    pub fn detach(&mut self, d: Detachable, cx: &mut Context<Self>) {
        if self.is_detached(d) {
            return;
        }
        let Some(view) = self.view_of(d) else { return };
        let me = cx.weak_entity();
        // where the window was last time (the interface document), else the default place
        let bounds = self.remembered_bounds(d, cx).unwrap_or_else(|| {
            gpui::Bounds::new(
                gpui::point(px(80.), px(80.)),
                gpui::size(px(crate::view::WINDOW_W * 0.7), px(crate::view::WINDOW_H * 0.7)),
            )
        });
        let on_top = self
            .core
            .read(cx)
            .port()
            .preferences()
            .get("plugins")
            .and_then(|p| p.get("windowsOnTop"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let options = gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(tr(d.title()).into()), ..Default::default() }),
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            // `plugins.windowsOnTop`: the windows of instruments and effects float over the others
            kind: if on_top && matches!(d, Detachable::Screen(Screen::Instrument | Screen::Effect)) {
                gpui::WindowKind::Floating
            } else {
                gpui::WindowKind::Normal
            },
            ..Default::default()
        };
        let core = self.core.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let back = me.clone();
            window.on_window_should_close(cx, move |window, cx| {
                // the user closed it: it goes back to the main window
                let bounds = window.bounds();
                let _ = back.update(cx, |ws, cx| {
                    ws.remember_bounds(d, bounds, cx);
                    ws.forget_detached(d, cx)
                });
                true
            });
            let hosted = cx.new(|_| Hosted { view, core, activation: None });
            cx.new(|cx| gpui_component::Root::new(hosted, window, cx))
        });
        if let Ok(handle) = opened {
            self.detached.push((d, handle.into()));
            self.write_detached(cx);
            cx.notify();
        }
    }

    /// The place and size a window had when it last closed or docked, kept in the interface document (`windows`)
    fn remembered_bounds(&self, d: Detachable, cx: &gpui::App) -> Option<gpui::Bounds<gpui::Pixels>> {
        let v = self.core.read(cx).port().ui().get("windows")?.get(&d.key())?.clone();
        let n = |k: &str| v.get(k).and_then(lm_port::Value::as_int);
        let (x, y, w, h) = (n("x")?, n("y")?, n("w")?, n("h")?);
        // a value from a file: kept on a sane screen area and a usable size
        if !(-4000..=8000).contains(&x)
            || !(-4000..=8000).contains(&y)
            || !(240..=8000).contains(&w)
            || !(160..=8000).contains(&h)
        {
            return None;
        }
        Some(gpui::Bounds::new(gpui::point(px(x as f32), px(y as f32)), gpui::size(px(w as f32), px(h as f32))))
    }

    fn remember_bounds(&mut self, d: Detachable, b: gpui::Bounds<gpui::Pixels>, cx: &mut Context<Self>) {
        let v = lm_port::Value::object([
            ("x", lm_port::Value::int(b.origin.x.as_f32().round() as i64)),
            ("y", lm_port::Value::int(b.origin.y.as_f32().round() as i64)),
            ("w", lm_port::Value::int(b.size.width.as_f32().round() as i64)),
            ("h", lm_port::Value::int(b.size.height.as_f32().round() as i64)),
        ]);
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.set_ui(vec![PathStep::key("windows"), PathStep::key(&d.key())], v));
        });
    }

    /// The window is closing by itself: only the record goes
    fn forget_detached(&mut self, d: Detachable, cx: &mut Context<Self>) {
        self.detached.retain(|(o, _)| *o != d);
        self.write_detached(cx);
        cx.notify();
    }

    /// Brings a detached page or screen back into the main window
    pub fn dock(&mut self, d: Detachable, cx: &mut Context<Self>) {
        let Some(i) = self.detached.iter().position(|(o, _)| *o == d) else { return };
        let (_, handle) = self.detached.remove(i);
        if let Ok(bounds) = handle.update(cx, |_, window, _| window.bounds()) {
            self.remember_bounds(d, bounds, cx);
        }
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        self.write_detached(cx);
        cx.notify();
    }

    pub fn dock_all(&mut self, cx: &mut Context<Self>) {
        let all: Vec<Detachable> = self.detached.iter().map(|(d, _)| *d).collect();
        for d in all {
            self.dock(d, cx);
        }
    }

    /// Every open editor and side window in a window of its own
    pub fn detach_all(&mut self, cx: &mut Context<Self>) {
        let screens: Vec<Screen> =
            self.open.iter().map(|(s, _)| *s).filter(|s| s.placement() != Placement::Modal).collect();
        for s in screens {
            self.detach(Detachable::Screen(s), cx);
        }
    }

    /// What is detached, remembered in the interface document (I-3.8): no undo, saved with the project
    fn write_detached(&mut self, cx: &mut Context<Self>) {
        let list = Value::list(self.detached.iter().map(|(d, _)| Value::text(d.key())));
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.set_ui(vec![PathStep::key("detached")], list));
        });
    }

    /// The floating notices: the new ones (or the ones that came again) join the stack, and go by themselves
    fn collect_toasts(&mut self, cx: &mut Context<Self>) {
        let list = self.core.update(cx, |core, _| core.port_mut().notices());
        let mut fresh = Vec::new();
        for n in &list {
            if self.seen_notices.get(&n.id) != Some(&n.repeats) {
                self.seen_notices.insert(n.id, n.repeats);
                if !n.read {
                    if n.severity == lm_port::Severity::Error && n.target == Some(lm_port::Target::Device) {
                        self.device_failed = true;
                    }
                    fresh.push(n.clone());
                }
            }
        }
        self.seen_notices.retain(|id, _| list.iter().any(|n| n.id == *id));
        // the errors of the calls the interface made (`Core::report`): one short line each, the same error again
        // replaces the one still showing
        let errors = self.core.update(cx, |core, _| core.take_errors());
        for e in errors {
            self.toast_seq += 1;
            let seq = self.toast_seq;
            let text = crate::screens::notices::error_text(&e);
            self.toasts.retain(|t| t.text != text);
            self.toasts.push(Toast {
                seq,
                notice: u64::MAX - seq,
                text,
                color: crate::screens::notices::severity_color(lm_port::Severity::Error),
            });
            if self.toasts.len() > TOASTS_MAX {
                self.toasts.remove(0);
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TOAST_LIFE).await;
                let _ = this.update(cx, |ws, cx| {
                    ws.toasts.retain(|t| t.seq != seq);
                    cx.notify();
                });
            })
            .detach();
        }
        for n in fresh {
            self.toast_seq += 1;
            let seq = self.toast_seq;
            self.toasts.retain(|t| t.notice != n.id);
            self.toasts.push(Toast {
                seq,
                notice: n.id,
                text: crate::screens::notices::notice_text(n.key, &n.args),
                color: crate::screens::notices::severity_color(n.severity),
            });
            if self.toasts.len() > TOASTS_MAX {
                self.toasts.remove(0);
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TOAST_LIFE).await;
                let _ = this.update(cx, |ws, cx| {
                    ws.toasts.retain(|t| t.seq != seq);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn render_toasts(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        div().absolute().right(px(16.)).bottom(px(16.)).flex().flex_col().items_end().gap(px(6.)).children(
            self.toasts.iter().map(|t| {
                let seq = t.seq;
                div()
                    .id(("toast", seq as usize))
                    .debug_selector(|| "toast".into())
                    .occlude()
                    .max_w(px(420.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(c(THEME.bg3))
                    .border_1()
                    .border_color(c(t.color))
                    .shadow_lg()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .child(t.text.clone())
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        ws.toasts.retain(|t| t.seq != seq);
                        cx.notify();
                    }))
            }),
        )
    }

    fn toggle_screen(&mut self, s: Screen, window: &mut Window, cx: &mut Context<Self>) {
        lm_base::trace::line("UI-030", &format!("screen toggle {s:?}"));
        if s == Screen::Browser {
            return self.toggle_library(window, cx);
        }
        if self.is_open(s) { self.close(s, cx) } else { self.open(s, None, window, cx) }
    }

    /// The Biblioteca's toggle (the toolbar, the View menu, Ctrl+8): shut, it opens; open, it folds away and unfolds
    fn toggle_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open(Screen::Browser) {
            self.open(Screen::Browser, None, window, cx);
            self.set_library_folded(false, cx);
        } else {
            let folded = !self.is_collapsed(DockEdge::Left);
            self.set_library_folded(folded, cx);
        }
    }

    /// Folds the Biblioteca's dock away or back, remembered in the interface document (`library.collapsed`)
    fn set_library_folded(&mut self, folded: bool, cx: &mut Context<Self>) {
        self.collapsed[DockEdge::Left.index()] = folded;
        let path = vec![PathStep::key("library"), PathStep::key("collapsed")];
        self.core.update(cx, |core, _| core.report(|pt| pt.set_ui(path, Value::bool(folded))));
        cx.notify();
    }

    pub(crate) fn run(&mut self, id: &str, params: Value, cx: &mut Context<Self>) {
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.run_action(id.into(), params));
        });
        cx.notify();
    }

    /// Quit, or close the window: first ask, when the project changed and the preference says so
    pub fn request(&mut self, what: Pending, window: &mut Window, cx: &mut Context<Self>) {
        let (modified, ask) = {
            let port = self.core.read(cx).port();
            (port.modified(), port.preferences().get("askBeforeClosing").and_then(Value::as_bool).unwrap_or(true))
        };
        if modified && ask {
            self.confirm = Some(what);
            cx.notify();
        } else {
            self.finish(what, window, cx);
        }
    }

    /// The selection, written to the interface document when it changed (I-3.8): the focused track, the selected
    /// desk channel and the focused plugin, which the selection-following MIDI targets follow (I-21.2)
    fn write_selection(&mut self, cx: &mut Context<Self>) {
        let root = self.core.read(cx).port().root().clone();
        let track = self.composition.read(cx).selected_track(&root);
        let channel = self.mixing.read(cx).selected;
        let plugin = self.focused_plugin;
        let text = |id: Option<NodeId>| id.map_or(Value::NULL, |id| Value::text(id.to_string()));
        let mut selection =
            self.core.read(cx).port().ui().get(ui::SELECTION).cloned().unwrap_or_else(Value::empty_object);
        let before = selection.clone();
        for (key, id) in [(ui::TRACK, track), (ui::CHANNEL, channel), (ui::PLUGIN, plugin)] {
            selection = selection.with(key, text(id));
        }
        if selection != before {
            self.core.update(cx, |core, _| {
                core.report(|pt| pt.set_ui(vec![PathStep::key(ui::SELECTION)], selection));
            });
        }
    }

    /// The project's own operation (opening, creating), over the pages from the first window on: nothing in its
    /// first 200 ms, then the shared loading component with its stage and Cancel (I-2)
    fn project_loading(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let loading = self.core.read(cx).port().loading(&lm_port::Target::Project);
        let core = self.core.clone();
        crate::ui::loading_component("project-loading", &loading, move |_, cx| {
            core.update(cx, |core, _| {
                let ops: Vec<_> = core
                    .port()
                    .activity()
                    .into_iter()
                    .filter(|a| a.target == lm_port::Target::Project)
                    .map(|a| a.id)
                    .collect();
                for op in ops {
                    core.port_mut().cancel(op);
                }
            })
        })
        .map(|l| {
            div().absolute().left(px(0.)).top(px(0.)).size_full().bg(c(THEME.bg1)).occlude().child(l).into_any_element()
        })
    }

    /// While a MIDI learn waits for a control: say so, with Cancel (I-21.2)
    fn learning_banner(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let id = self.core.read(cx).port().learning()?;
        let core = self.core.clone();
        Some(
            div().absolute().bottom(px(16.)).left(px(0.)).w_full().flex().justify_center().child(
                div()
                    .id("learning")
                    .debug_selector(|| "learning".into())
                    .occlude()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(c(THEME.bg3))
                    .border_1()
                    .border_color(c(THEME.yellow))
                    .shadow_lg()
                    .child(div().text_size(px(13.)).child(tr("Move a MIDI control…")))
                    .child(
                        button("learning-cancel", tr("Cancel"), false, 0)
                            .debug_selector(|| "learning-cancel".into())
                            .on_click(move |_, _, cx| {
                                core.update(cx, |core, cx| {
                                    core.port_mut().cancel_learn(id);
                                    cx.notify();
                                })
                            }),
                    ),
            ),
        )
    }

    /// The interface's actions that mapped MIDI controls reached (the `MidiUiAction` feed, I-21.2): run as if their
    /// keys were pressed, through the registry
    fn run_midi_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let actions = self.core.update(cx, |core, _| std::mem::take(&mut core.midi_ui));
        for a in actions {
            let Some(def) = crate::actions::find(a.action.as_str()) else { continue };
            if let Ok(action) = cx.build_action(def.gpui, None) {
                window.dispatch_action(action, cx);
            }
        }
    }

    fn finish(&mut self, what: Pending, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm = None;
        match what {
            // what becomes of the server (stop it, or leave it running) is decided before the window goes
            Pending::Quit => {
                self.closing(false, cx);
                let core = self.core.clone();
                crate::servers::closing(&core, window, |cx| cx.quit(), cx)
            }
            Pending::Close => {
                self.closing(false, cx);
                let (core, handle) = (self.core.clone(), window.window_handle());
                crate::servers::closing(
                    &core,
                    window,
                    move |cx| {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    },
                    cx,
                )
            }
            Pending::Run(id, params) => self.run(&id, params, cx),
        }
    }

    fn answer(&mut self, save: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(what) = self.confirm.clone() else { return };
        match save {
            None => {
                self.confirm = None;
                cx.notify();
            }
            Some(true) => {
                self.run("project.save", Value::NULL, cx);
                self.finish(what, window, cx);
            }
            Some(false) => {
                if matches!(what, Pending::Quit | Pending::Close) {
                    self.closing(true, cx);
                }
                self.finish(what, window, cx)
            }
        }
    }

    /// The routine on the way out (`session.closing`): the recording in progress, the journal on the disk and, when
    /// the changes are thrown away, no journal or autosave left to be offered back
    fn closing(&mut self, discard: bool, cx: &mut Context<Self>) {
        self.run("session.closing", Value::object([("discard", Value::bool(discard))]), cx);
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a screen that had the focus (a text field) closed: the keys go back to the pages
        let in_a_page = self.composition.read(cx).has_focus(window, cx) || self.mixing.read(cx).has_focus(window, cx);
        if (std::mem::take(&mut self.refocus) && !in_a_page) || window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        // the focus on something no longer drawn (a field of a screen that changed what it shows, with the screen
        // still open) takes every key to nothing. A field that has just opened is not in the last frame either, so
        // the second render in a row with the same focus out of the tree is the one that takes the focus back
        if !self.shell.contains_focused(window, cx) {
            let now = window.focused(cx);
            if now.is_some() && now == self.focus_unseen {
                self.focus_unseen = None;
                window.focus(&self.focus, cx);
            } else if now.is_some() && now != self.focus_unseen {
                self.focus_unseen = now;
                let me = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = me.update(cx, |_, cx| cx.notify());
                });
            } else {
                self.focus_unseen = None;
            }
        } else {
            self.focus_unseen = None;
        }
        // after opening a project: the arrangement in front, from its start (F-ARR-013)
        let key = {
            let st = self.core.read(cx).port().status();
            let p = st.get("project");
            let t = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_text).unwrap_or("").to_string();
            format!("{}/{}", t("folder"), t("name"))
        };
        if key != self.project_key {
            let first = std::mem::replace(&mut self.project_key, key).is_empty();
            if !first {
                self.page = Page::Composition;
                self.composition.update(cx, |c, cx| c.to_start(cx));
            }
        }
        self.sync_title(window, cx);
        self.watch_autosave(cx);
        if !crate::menus::in_window() {
            let status = self.core.read(cx).port().status().clone();
            let key = crate::menus::dynamic_key(&status);
            if key != self.native_menus {
                self.native_menus = key;
                cx.defer(move |cx| crate::menus::install_native(cx, &status));
            }
        }
        {
            let interface = self.core.read(cx).port().preferences().get("interface");
            let flag = |k: &str| interface.and_then(|i| i.get(k)).and_then(Value::as_bool).unwrap_or(true);
            crate::ui::set_tooltips(flag("tooltips"));
            crate::ui::set_note_names(flag("noteNames"));
        }
        let started = Instant::now();
        let (quit, probe, animate, position) = self.core.update(cx, |core, _| {
            let quit = core.bench.frame();
            let probe = core.bench.active().then(|| core.bench.work_probe());
            core.advance_meters(started);
            let pos = core.port().telemetry().position;
            (quit, probe, pos.playing || core.bench.view(started).is_some(), pos)
        });
        if quit {
            cx.quit();
        }
        self.run_midi_actions(window, cx);
        self.collect_toasts(cx);
        if std::mem::take(&mut self.device_failed) && !self.is_open(Screen::Settings) {
            cx.set_global(screens::palette::ScreenArg(Some("audio")));
            self.open(Screen::Settings, None, window, cx);
        }
        if animate || !self.toasts.is_empty() || self.save_flash.is_some() {
            lm_gui_plugins::pace::again(window, cx);
        }
        let page_view: AnyView = if self.is_detached(Detachable::Page(self.page)) {
            // the page is in a window of its own: here, the way back
            let page = self.page;
            let workspace = cx.weak_entity();
            cx.new(|_| DetachedNote { page, workspace }).into()
        } else {
            match self.page {
                Page::Composition => self.composition.clone().into(),
                Page::Mixing => self.mixing.clone().into(),
            }
        };
        let prefs = self.core.read(cx).port().preferences().clone();
        let modal = self.docked(Placement::Modal);
        let settings_modal = self.open.iter().any(|(s, _)| *s == Screen::Settings && s.placement() == Placement::Modal);
        if let Some((id, params)) = self.core.update(cx, |core, _| core.ask_first.take()) {
            self.confirm = Some(Pending::Run(id, params));
        }
        let confirm = self.confirm.clone();
        // the mixer's full screen: the desk has the window, without the bars and the docks
        let mixer_full = matches!(self.page, Page::Mixing)
            && !self.is_detached(Detachable::Page(Page::Mixing))
            && self.mixing.read(cx).fullscreen(cx);
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(c(THEME.window))
            .text_color(c(THEME.text))
            .font_family(".SystemUIFont")
            .key_context("Workspace")
            .track_focus(&self.shell)
            // (the shell is tracked only to know whether the focus is inside it: a click must not take the focus
            // into it, away from the pages whose keys are the shortcuts)
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_move(cx.listener(|ws, ev: &gpui::MouseMoveEvent, _, cx| {
                if ws.tempo_drag.is_some() {
                    transport::drag_tempo(
                        ws,
                        ev.position.y.as_f32(),
                        crate::keymap::holds("Transport", "transport.tempo_fine", &ev.modifiers),
                        cx,
                    );
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|ws, _: &gpui::MouseUpEvent, _, cx| transport::end_tempo(ws, cx)),
            )
            .child(lm_gui_plugins::release_guard(self.core.downgrade()))
            .on_action(cx.listener(|ws, _: &ShowComposition, window, cx| {
                ws.page = Page::Composition;
                // the page that had the focus may be gone: the keys go to the pages again
                window.focus(&ws.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|ws, _: &ShowMidiMaps, window, cx| ws.toggle_screen(Screen::MidiMaps, window, cx)))
            .on_action(cx.listener(|ws, _: &ShowMixing, window, cx| {
                ws.page = Page::Mixing;
                window.focus(&ws.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|ws, _: &NextPage, _, cx| {
                ws.page = match ws.page {
                    Page::Composition => Page::Mixing,
                    Page::Mixing => Page::Composition,
                };
                cx.notify();
            }))
            .on_action(cx.listener(|ws, _: &OpenPalette, window, cx| ws.toggle_screen(Screen::Palette, window, cx)))
            .on_action(cx.listener(|ws, _: &OpenSettings, window, cx| ws.toggle_screen(Screen::Settings, window, cx)))
            .map(|d| screens::palette::screen_actions(d, cx))
            .map(|d| crate::menus::dynamic_actions(d, cx))
            .on_action(cx.listener(|ws, _: &Undo, _, cx| {
                ws.core.update(cx, |core, _| {
                    core.report(|pt| pt.undo());
                });
                cx.notify();
            }))
            .on_action(cx.listener(|ws, _: &Redo, _, cx| {
                ws.core.update(cx, |core, _| {
                    core.report(|pt| pt.redo());
                });
                cx.notify();
            }))
            .on_action(cx.listener(|ws, _: &Save, _, cx| ws.run("project.save", Value::NULL, cx)))
            .on_action(cx.listener(|ws, _: &Quit, window, cx| ws.request(Pending::Quit, window, cx)))
            .on_action(cx.listener(|ws, _: &SaveVersion, _, cx| ws.run("project.save_version", Value::NULL, cx)))
            .on_action(cx.listener(|ws, _: &SaveTemplate, _, cx| ws.run("project.save_template", Value::NULL, cx)))
            .on_action(cx.listener(|ws, _: &SaveDefaultTemplate, _, cx| {
                ws.run("project.save_template", Value::object([("default", Value::bool(true))]), cx)
            }))
            .on_action(cx.listener(|ws, _: &ShowPianoRoll, window, cx| ws.toggle_screen(Screen::PianoRoll, window, cx)))
            .on_action(
                cx.listener(|ws, _: &ShowAutomation, window, cx| ws.toggle_screen(Screen::Automation, window, cx)),
            )
            .on_action(cx.listener(|ws, _: &ShowSteps, window, cx| ws.toggle_screen(Screen::Steps, window, cx)))
            .on_action(cx.listener(|ws, _: &ToggleBrowser, window, cx| ws.toggle_screen(Screen::Browser, window, cx)))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|ws, _: &ToggleMixerFullscreen, window, cx| {
                // from another page, the shortcut shows the mixer full screen; on it, the shortcut takes it back
                let was = matches!(ws.page, Page::Mixing) && ws.mixing.read(cx).fullscreen(cx);
                ws.page = Page::Mixing;
                ws.mixing.update(cx, |m, cx| m.set_fullscreen(!was, cx));
                window.focus(&ws.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|ws, _: &DetachPage, _, cx| {
                let d = Detachable::Page(ws.page);
                if ws.is_detached(d) { ws.dock(d, cx) } else { ws.detach(d, cx) }
            }))
            .on_action(cx.listener(|ws, _: &DetachAll, _, cx| ws.detach_all(cx)))
            .on_action(cx.listener(|ws, _: &DockAll, _, cx| ws.dock_all(cx)))
            .on_action(cx.listener(|ws, _: &TapTempo, _, cx| transport::tap_tempo(ws, cx)))
            .on_action(cx.listener(|ws, _: &ToggleMasterMute, _, cx| transport::toggle_master_mute(ws, cx)))
            .on_action(cx.listener(|ws, _: &OpenManual, window, cx| {
                cx.set_global(screens::palette::ScreenArg(Some("manual")));
                ws.open(Screen::About, None, window, cx);
            }))
            .on_action(cx.listener(|ws, _: &CloseModal, window, cx| {
                // Escape ends a mixer autoscroll first
                if ws.mixing.update(cx, |m, _| m.stop_autoscroll()) {
                    cx.notify();
                    return;
                }
                if crate::overlay::dismiss(cx) {
                    cx.notify();
                    return;
                }
                let modal_open = ws.open.iter().any(|(s, _)| s.placement() == Placement::Modal);
                if ws.confirm.take().is_none() {
                    if modal_open {
                        ws.open.retain(|(s, _)| s.placement() != Placement::Modal);
                    } else if matches!(ws.page, Page::Mixing) && ws.mixing.read(cx).fullscreen(cx) {
                        // Escape leaves the mixer's full screen when nothing else is open
                        ws.mixing.update(cx, |m, cx| m.set_fullscreen(false, cx));
                    }
                }
                // the closed modal may have had the focus (a text field): the keys go back to the pages
                window.focus(&ws.focus, cx);
                cx.notify();
            }))
            .children((!mixer_full && crate::menus::in_window()).then(|| self.render_bar(&prefs, cx)))
            .children((!mixer_full).then(|| transport::render(self, position, cx)))
            .children((!mixer_full).then(|| self.render_tabs(cx)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .key_context("Pages")
                    .track_focus(&self.focus)
                    .on_action(cx.listener(|ws, _: &TogglePlay, _, cx| ws.run("transport.toggle", Value::NULL, cx)))
                    .on_action(cx.listener(|ws, _: &Stop, _, cx| ws.run("transport.stop", Value::NULL, cx)))
                    .on_action(cx.listener(|ws, _: &Rewind, _, cx| ws.run("transport.locate", Value::int(0), cx)))
                    .on_action(cx.listener(|ws, _: &Record, _, cx| transport::record(ws, cx)))
                    .on_action(cx.listener(|ws, _: &ToggleLoop, _, cx| transport::toggle_loop(ws, cx)))
                    .on_action(cx.listener(|ws, _: &ToggleMetronome, _, cx| transport::toggle_metronome(ws, cx)))
                    .on_action(cx.listener(|ws, _: &TogglePunch, _, cx| transport::toggle_punch(ws, cx)))
                    .on_action(cx.listener(|ws, _: &ArmSelectedTrack, _, cx| transport::arm_selected(ws, cx)))
                    .children(
                        self.docked(Placement::Left)
                            .filter(|_| !mixer_full && !self.is_collapsed(DockEdge::Left))
                            .map(|v| div().w(px(self.docks.left)).h_full().child(v)),
                    )
                    .children(
                        self.docked(Placement::Left).filter(|_| !mixer_full).map(|_| self.splitter(DockEdge::Left, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_1()
                                    .relative()
                                    .overflow_hidden()
                                    .child(page_view)
                                    // the project opening (I-2: shown only past 200 ms, with its stage and Cancel)
                                    .children(self.project_loading(cx)),
                            )
                            .children(
                                self.docked(Placement::Bottom)
                                    .filter(|_| !mixer_full)
                                    .map(|_| self.splitter(DockEdge::Bottom, cx)),
                            )
                            .children(
                                self.docked(Placement::Bottom)
                                    .filter(|_| !mixer_full && !self.is_collapsed(DockEdge::Bottom))
                                    .map(|v| div().h(px(self.docks.bottom)).flex_none().child(v)),
                            ),
                    )
                    .children(
                        self.docked(Placement::Right)
                            .filter(|_| !mixer_full)
                            .map(|_| self.splitter(DockEdge::Right, cx)),
                    )
                    .children(
                        self.docked(Placement::Right)
                            .filter(|_| !mixer_full && !self.is_collapsed(DockEdge::Right))
                            .map(|v| div().w(px(self.docks.right)).h_full().child(v)),
                    ),
            )
            .children(self.dock_drag.is_some().then(|| {
                crate::screens::piano_roll::kit::capture(cx.weak_entity(), Self::splitter_move, Self::splitter_up)
            }))
            .children(modal.map(|v| {
                // B1: the settings page keeps its painted primitives while it is not told to change (it tells
                // itself when the core's preferences, status, rate, recording or input cards change, and on its
                // own events); `LM_CACHE_SETTINGS=0` draws it as before
                if settings_modal && cached_settings() {
                    let (w, h) = screens::settings::modal_size(window, 1040.0, 720.0);
                    let style = gpui::StyleRefinement::default().w(px(w)).h(px(h));
                    scrim("modal-scrim").child(v.cached(style))
                } else {
                    scrim("modal-scrim").child(v)
                }
            }))
            .children(crate::overlay::current(window, cx).map(|v| scrim("file-scrim").child(v)))
            .children(confirm.map(|what| self.render_confirm(what, cx)))
            .children(self.learning_banner(cx))
            .children((!self.toasts.is_empty()).then(|| self.render_toasts(cx)))
            // an open menu closes with a click anywhere else
            .children(self.menu_open.map(|_| {
                div()
                    .id("menu-backdrop")
                    .absolute()
                    .left(px(0.))
                    .top(px(crate::menus::BAR_H))
                    .size_full()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|ws, _, _, cx| {
                            ws.menu_open = None;
                            cx.notify();
                        }),
                    )
            }))
            // painted last: the cost of the frame, for the bench
            .children(probe.map(|probe| {
                canvas(|_, _, _| {}, move |_, _, _, _| probe(started)).absolute().size(px(0.))
            }))
    }
}

/// B1: whether the settings page is a cached view (`LM_CACHE_SETTINGS=0` turns it off, to compare)
fn cached_settings() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LM_CACHE_SETTINGS").is_none_or(|v| v != "0"))
}

/// The dimmed layer under a modal or a dialog. It occludes what is below: a click on a field of the modal must not
/// also reach the page behind it (whose mouse down takes the focus for the shortcuts), or the click would leave the
/// field without the focus and the typed letters would act as shortcuts
fn scrim(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .occlude()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(THEME.scrim))
}

/// The folder name of the session's own project before the first save
const UNTITLED_FOLDER: &str = "untitled";

/// The project's name as shown: an unsaved project is "Untitled", never its folder's unique id
pub fn shown_name(name: &str) -> String {
    if name.is_empty() || name == UNTITLED_FOLDER || name.starts_with("untitled-") {
        tr("Untitled").to_string()
    } else {
        name.to_string()
    }
}

/// The title of the window (F-JAN-007): the project, a bullet when it has changes not saved, read-only noted
pub fn window_title(name: &str, modified: bool, read_only: bool) -> String {
    let mut t = shown_name(name);
    if modified {
        t.push_str(" •");
    }
    if read_only {
        t.push_str(&format!(" ({})", tr("read only")));
    }
    format!("{t} - LinuxMusicBeta")
}

impl Workspace {
    /// The Save button lights for a moment when the autosave wrote (the first one seen is not news)
    fn watch_autosave(&mut self, cx: &mut Context<Self>) {
        let at = self
            .core
            .read(cx)
            .port()
            .status()
            .get("autosave")
            .and_then(|a| a.get("at"))
            .and_then(Value::as_text)
            .unwrap_or("")
            .to_string();
        if at != self.autosave_seen {
            let news = !self.autosave_seen.is_empty();
            self.autosave_seen = at;
            if news {
                self.save_flash = Some(Instant::now() + SAVE_FLASH);
            }
        }
        if self.save_flash.is_some_and(|t| Instant::now() >= t) {
            self.save_flash = None;
        }
    }

    /// The system window's title follows the project (name, changes not saved, read-only)
    fn sync_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, modified, read_only) = {
            let port = self.core.read(cx).port();
            let project = port.status().get("project");
            let name = project.and_then(|p| p.get("name")).and_then(Value::as_text).unwrap_or("").to_string();
            let read_only = project.and_then(|p| p.get("readOnly")).and_then(Value::as_bool).unwrap_or(false);
            (name, port.modified(), read_only)
        };
        let title = window_title(&name, modified, read_only);
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
    }

    fn render_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let modified = self.core.read(cx).port().modified();
        let name = shown_name(
            self.core
                .read(cx)
                .port()
                .status()
                .get("project")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_text)
                .unwrap_or(""),
        );
        let name_color = if modified { pal::LED_AMBER } else { pal::LEGEND_DIM };
        let tools = |list: &[Screen], cx: &Context<Self>| -> Vec<gpui::AnyElement> {
            list.iter()
                .map(|&s| {
                    gear::tool_key(s.title(), s.icon(), self.is_open(s), s.title())
                        .on_click(cx.listener(move |ws, _, window, cx| ws.toggle_screen(s, window, cx)))
                        .into_any_element()
                })
                .collect()
        };
        // one panel with the transport: the page selector and the project's name at the left, the tools of the
        // page, a divider, and the tools of both pages at the right
        div()
            .h(px(TABS_H))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .bg(panel_bg())
            .border_t_1()
            .border_color(gear_rgb(0x2a2c2f))
            .border_b_1()
            .border_color(gear_rgb(pal::SHADOW))
            .child(gear::slot().children([Page::Composition, Page::Mixing].into_iter().map(|p| {
                gear::selector_key(p.title(), tr(p.title()).to_uppercase(), self.page == p).on_click(cx.listener(
                    move |ws, _, _, cx| {
                        ws.page = p;
                        cx.notify();
                    },
                ))
            })))
            .child(gear::divider(16.))
            .child(
                div()
                    .id("project-name")
                    .debug_selector(|| "project-name".into())
                    .max_w(px(220.))
                    .overflow_hidden()
                    .text_size(px(10.))
                    .text_color(gear_rgb(name_color))
                    .child(if modified { format!("{name} •") } else { name }),
            )
            .child(
                gear::word_key(
                    "save-project",
                    tr("Save").to_uppercase(),
                    self.save_flash.is_some(),
                    pal::LED_GREEN,
                    38.,
                    16.,
                )
                .debug_selector(|| "save-project".into())
                .tooltip(crate::screens::piano_roll::kit::tip("Save"))
                .on_click(cx.listener(|ws, _, _, cx| ws.run("project.save", Value::NULL, cx))),
            )
            .child(div().flex_1())
            .child(div().flex().flex_row().gap(px(2.)).children(tools(toolbar::page_tools(self.page), cx)))
            .child(gear::divider(16.))
            .child(div().flex().flex_row().gap(px(2.)).children(tools(&toolbar::GLOBAL_TOOLS, cx)))
    }

    fn render_confirm(&self, what: Pending, cx: &Context<Self>) -> impl IntoElement {
        let title = match what {
            Pending::Quit => tr("Quit"),
            Pending::Close => tr("Close"),
            Pending::Run(ref id, _) if id == "project.new" => tr("New project"),
            Pending::Run(..) => tr("Open project"),
        };
        scrim("confirm-scrim").child(
            div()
                .id("confirm")
                .w(px(440.))
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .rounded(px(10.))
                .bg(c(THEME.bg2))
                .border_1()
                .border_color(c(THEME.line2))
                .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(SharedString::from(title)))
                .child(
                    div().text_size(px(12.)).text_color(c(THEME.text2)).child(tr("The project has unsaved changes.")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .justify_end()
                        .child(
                            button("confirm-cancel", tr("Cancel"), false, 0)
                                .on_click(cx.listener(|ws, _, window, cx| ws.answer(None, window, cx))),
                        )
                        .child(
                            button("confirm-discard", tr("Don't save"), false, 0)
                                .on_click(cx.listener(|ws, _, window, cx| ws.answer(Some(false), window, cx))),
                        )
                        .child(
                            button("confirm-save", tr("Save"), true, THEME.green)
                                .on_click(cx.listener(|ws, _, window, cx| ws.answer(Some(true), window, cx))),
                        ),
                ),
        )
    }
}

/// The app's start: language, theme and keys from the preferences, then the window
pub fn start(cx: &mut App, preferences: &Value) {
    crate::ui::i18n::set_language(preferences.get("language").and_then(Value::as_text));
    lm_gui_plugins::set_language(crate::ui::i18n::language());
    crate::ui::theme::set_theme(preferences.get("theme").and_then(Value::as_text));
    gpui_component::init(cx);
    let mode = if crate::ui::theme::theme_name() == "light" {
        gpui_component::ThemeMode::Light
    } else {
        gpui_component::ThemeMode::Dark
    };
    gpui_component::Theme::change(mode, None, cx);
    let _ = bind_keys(cx, preferences);
    lm_gui_plugins::pace::install(cx);
    crate::menus::install_native(cx, &Value::NULL);
}

// --- the docks' splitters ----------------------------------------------------------------------------------------

impl Workspace {
    fn is_collapsed(&self, edge: DockEdge) -> bool {
        self.collapsed[edge.index()]
    }

    /// The splitter between a dock and the page: dragging it resizes the dock
    fn splitter(&self, edge: DockEdge, cx: &Context<Self>) -> impl IntoElement {
        let id: &'static str = match edge {
            DockEdge::Bottom => "splitter-bottom",
            DockEdge::Left => "splitter-left",
            DockEdge::Right => "splitter-right",
        };
        let vertical = edge != DockEdge::Bottom;
        div()
            .id(id)
            .debug_selector(move || id.to_string())
            .flex_none()
            .when(vertical, |d| d.w(px(5.)).h_full().cursor(gpui::CursorStyle::ResizeLeftRight))
            .when(!vertical, |d| d.h(px(5.)).w_full().cursor(gpui::CursorStyle::ResizeUpDown))
            .bg(c(THEME.line))
            .hover(|s| s.bg(c(THEME.line2)))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |ws, ev: &gpui::MouseDownEvent, _, cx| {
                    if ev.click_count == 2 {
                        // fold the area away, or bring it back (the Biblioteca's fold is remembered)
                        if edge == DockEdge::Left {
                            let folded = !ws.is_collapsed(edge);
                            ws.set_library_folded(folded, cx);
                        } else {
                            ws.collapsed[edge.index()] = !ws.collapsed[edge.index()];
                        }
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if ws.is_collapsed(edge) {
                        return;
                    }
                    let at = if vertical { ev.position.x.as_f32() } else { ev.position.y.as_f32() };
                    let size = match edge {
                        DockEdge::Bottom => ws.docks.bottom,
                        DockEdge::Left => ws.docks.left,
                        DockEdge::Right => ws.docks.right,
                    };
                    ws.dock_drag = Some((edge, at, size));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    /// A plugin's panel in a window of its own, the panel's size (a panel too large for a dock): opened, or
    /// brought to the front when it is open already
    pub fn open_plugin_popup(&mut self, node: NodeId, plugin: &str, title: String, cx: &mut Context<Self>) {
        self.popups.retain(|(_, h)| h.update(cx, |_, _, _| ()).is_ok());
        if let Some((_, h)) = self.popups.iter().find(|(n, _)| *n == node) {
            let _ = h.update(cx, |_, window, _| window.activate_window());
            return;
        }
        let Some((w, h)) = lm_gui_plugins::panel_size(plugin) else { return };
        let core = self.core.clone();
        let plugin = plugin.to_owned();
        let options = gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                gpui::point(px(120.), px(120.)),
                gpui::size(px(w), px(h)),
            ))),
            is_resizable: false,
            kind: gpui::WindowKind::Floating,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let view = lm_gui_plugins::open(&plugin, node, core.clone(), window, cx)
                .unwrap_or_else(|| cx.new(|_| gpui::Empty).into());
            let popup = cx.new(|cx| PluginPopup {
                view,
                node,
                activation: None,
                _observe: cx.observe(&core, |_, _, cx| cx.notify()),
                core,
            });
            cx.new(|cx| gpui_component::Root::new(popup, window, cx))
        });
        if let Ok(handle) = opened {
            self.popups.push((node, handle.into()));
        }
    }

    /// A rack unit's faceplate (its face, or the panel that is its unit) in a window of its own, large: opened, or
    /// brought to the front when it is open already. The window opens at 1.6 times the face (as much as the screen
    /// lets it) and the face follows the window's size
    pub fn open_unit_zoom(&mut self, node: NodeId, plugin: &str, title: String, cx: &mut Context<Self>) {
        self.zooms.retain(|(_, h)| h.update(cx, |_, _, _| ()).is_ok());
        if let Some((_, h)) = self.zooms.iter().find(|(n, _)| *n == node) {
            let _ = h.update(cx, |_, window, _| window.activate_window());
            return;
        }
        let core = self.core.clone();
        let face = lm_gui_plugins::rack_face(plugin).is_some();
        let Some(base) =
            (if face { lm_gui_plugins::rack_face(plugin).map(|f| f.size) } else { lm_gui_plugins::panel_size(plugin) })
        else {
            return;
        };
        let zoom = 1.6f32.min(1500.0 / base.0).min(900.0 / base.1).max(0.5);
        let plugin = plugin.to_owned();
        let options = gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                gpui::point(px(100.), px(100.)),
                gpui::size(px(base.0 * zoom), px(base.1 * zoom)),
            ))),
            kind: gpui::WindowKind::Floating,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let panel = if face {
                lm_gui_plugins::open_face(&plugin, node, core.clone(), zoom, cx)
            } else {
                lm_gui_plugins::open_entity(&plugin, node, core.clone(), cx)
            };
            let Some(panel) = panel else {
                return cx.new(|cx| gpui_component::Root::new(cx.new(|_| gpui::Empty), window, cx));
            };
            let popup = cx.new(|cx| ZoomPopup {
                panel,
                plugin: plugin.clone(),
                base,
                node,
                activation: None,
                _observe: cx.observe(&core, |_, _, cx| cx.notify()),
                core,
            });
            cx.new(|cx| gpui_component::Root::new(popup, window, cx))
        });
        if let Ok(handle) = opened {
            self.zooms.push((node, handle.into()));
        }
    }

    /// The right dock at least `width` wide (within its range): a plugin's own panel is as wide as it is
    pub fn right_dock_at_least(&mut self, width: f32, cx: &mut Context<Self>) {
        let (lo, hi) = DockEdge::Right.range();
        let wanted = width.clamp(lo, hi);
        if self.docks.right < wanted {
            self.docks.right = wanted;
            cx.notify();
        }
    }

    fn splitter_move(&mut self, ev: &gpui::MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((edge, from, size)) = self.dock_drag else { return };
        let (lo, hi) = edge.range();
        // the bottom dock grows upward, the left one rightward, the right one leftward
        let d = match edge {
            DockEdge::Bottom => from - ev.position.y.as_f32(),
            DockEdge::Left => ev.position.x.as_f32() - from,
            DockEdge::Right => from - ev.position.x.as_f32(),
        };
        let v = (size + d).clamp(lo, hi);
        match edge {
            DockEdge::Bottom => self.docks.bottom = v,
            DockEdge::Left => self.docks.left = v,
            DockEdge::Right => self.docks.right = v,
        }
        cx.notify();
    }

    fn splitter_up(&mut self, _ev: &gpui::MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.dock_drag.take().is_none() {
            return;
        }
        // remembered in the interface document (I-3.8): no undo, saved with the project; the object whole, so it
        // exists the first time
        let d = self.docks;
        let docks = lm_port::Value::object([
            ("bottom", lm_port::Value::int(d.bottom.round() as i64)),
            ("left", lm_port::Value::int(d.left.round() as i64)),
            ("right", lm_port::Value::int(d.right.round() as i64)),
        ]);
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.set_ui(vec![lm_port::PathStep::key("docks")], docks));
        });
        cx.notify();
    }
}

/// What a detached page leaves in the main window: its name and the way back
struct DetachedNote {
    page: Page,
    workspace: gpui::WeakEntity<Workspace>,
}

impl Render for DetachedNote {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let (page, ws) = (self.page, self.workspace.clone());
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(div().text_size(px(13.)).text_color(c(THEME.text3)).child(tr(page.title())))
            .child(button("dock-back", tr("Dock"), false, 0).debug_selector(|| "dock-back".into()).on_click(
                move |_, _, cx| {
                    let _ = ws.update(cx, |ws, cx| ws.dock(Detachable::Page(page), cx));
                },
            ))
    }
}

#[cfg(test)]
mod detach_tests {
    use super::*;

    #[test]
    fn detached_keys_round_trip() {
        for d in
            [Detachable::Page(Page::Mixing), Detachable::Screen(Screen::PianoRoll), Detachable::Screen(Screen::Browser)]
        {
            assert_eq!(Detachable::parse(&d.key()), Some(d));
        }
    }

    #[test]
    fn a_modal_screen_cannot_be_detached() {
        assert_eq!(Detachable::parse("screen:Settings"), None);
        assert_eq!(Detachable::parse("nonsense"), None);
    }
}
