//! The panel view: one GPUI view per open plugin window, drawing a `PanelSpec` faithfully and moving the plugin's
//! state through the `CorePort` only (I-22): reading the plugin node in the port's tree, changing parameters by
//! gestures and `param_write`, choices and switches by edits, and nothing else. It works the same in the client.
//!
//! Drawing: the background is one image (GPUI draws the PNG or the SVG at the screen's scale); each control is one
//! image rasterized for its state at the screen's scale and cached (`raster`, `widgets`); the texts (labels, the
//! value float, the menu, the value entry) are text. A panel of 30 controls is ~35 primitives a frame.
//!
//! Gestures (F-CTL-005, F-CTL-006, from `FloatModelEditorBase` and `AutomatableButton`):
//! - knob and LCD: drag vertically (0.4 % of the range a pixel; Shift a quarter), one drag = one gesture = one undo
//!   step, the value reaching the audio at once by `param_write`; the wheel (100 notches the whole range, Shift 10,
//!   Ctrl 1000, Alt 2000); double click types a value (a volume knob in dBFS); the middle button resets;
//!   Shift+drag carries the value to another control of the panel; the value float while dragging and after
//!   700 ms over a control, for 2 s;
//! - button and LED: a click selects (a group's button) or toggles; the middle button resets;
//! - every control: the right button opens its menu: reset, copy and paste the value, MIDI learn and forget
//!   (I-21.2), add or remove its automation lane (I-21.5) and, on knobs, linear or logarithmic travel (P-06).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    App, Bounds, Context, DispatchPhase, FocusHandle, Focusable, FontWeight, Hitbox, HitboxBehavior, IntoElement,
    KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, RenderImage,
    ScrollDelta, ScrollEvent, SharedString, Subscription, Task, TextAlign, TextRun, WeakEntity, Window, canvas, div,
    img, point, prelude::*, px, rgb, size,
};
use lm_port::{
    Button, CorePort, EditOp, Label, MapScope, MapTarget, Mapping, NodeId, NodeRef, NodeSchema, PathStep, PeakBlock,
    Pending, Ref, Value,
};

use crate::raster::{Canvas, Rgba};
use crate::spec::{
    Bind, ButtonSpec, Kind, KnobSpec, NotesFn, PanelSpec, SurfaceCx, SurfaceHandle, Target, Text, ToggleSpec,
};
use crate::widgets::{self, Range, theme};
use crate::filepick::{self, FileRequest, Filter, Pick, Picked};
use crate::{Gesture, PortHost, assets};

/// The audio files the program reads (the "open" buttons' filter)
const AUDIO: &[&str] = &["wav", "flac", "ogg", "mp3", "aif", "aiff", "rf64", "w64", "opus"];

/// The value copied by "Copy value", for "Paste value" in any panel (the legacy keeps one for all controls)
static CLIPBOARD: Mutex<Option<f64>> = Mutex::new(None);

/// The hover delay and the display times of the value float (`FloatModelEditorBase::enterEvent`, `wheelEvent`)
pub const HOVER_DELAY: Duration = Duration::from_millis(700);
pub const HOVER_SHOW: Duration = Duration::from_millis(2000);
pub const WHEEL_SHOW: Duration = Duration::from_millis(1000);

/// Pixels of a trackpad's scroll that make one wheel notch (Qt's 120 of `angleDelta`)
const PIXELS_PER_NOTCH: f32 = 20.0;

/// A graph being drawn: one gesture, the samples as drawn so far
struct GraphDraw {
    ctrl: usize,
    gesture: Gesture,
    samples: Vec<f64>,
    last_x: f32,
    cursor: (f32, f32),
}

struct Drag {
    ctrl: usize,
    gesture: Gesture,
    last_y: f32,
    left_over: f64,
    value: f64,
    /// A fader: where in the knob it was grabbed (`m_knobCenterOffset`)
    offset: f32,
}

/// A wave view's state: the resource it shows, the window (fractions of its length) and the peaks fetched for it
struct WaveState {
    key: Option<String>,
    window: (f64, f64),
    /// The length (in samples) once known
    length: Option<u64>,
    block: Option<Arc<PeakBlock>>,
    /// What `block` is for: (level, first pair, last pair)
    asked: Option<(u8, u64, u64)>,
}

/// The peak pyramid's shape (I-20.4): 64 samples per pair at level 0, each level joins 4
const LEVEL0: u64 = 64;

/// The level whose pairs are at least one pixel wide (tiles are only stretched, never shrunk)
fn level_for(samples_per_px: f64) -> u8 {
    let mut level = 0u8;
    while level < 11 && ((LEVEL0 * 4u64.pow(u32::from(level))) as f64) < samples_per_px {
        level += 1;
    }
    level
}

/// A handle of a surface being dragged: one gesture
struct SurfDrag {
    ctrl: usize,
    handle: usize,
    gesture: Gesture,
    /// Where it began (surface-local) and the values of the parameters the surface reads then
    press: (f32, f32),
    base: Vec<(&'static str, f64)>,
}

/// A marker of a wave view being dragged: one gesture, the points as they are now
struct MarkerDrag {
    ctrl: usize,
    index: usize,
    points: Vec<f64>,
    gesture: Gesture,
}

/// What the value float shows and for whom
#[derive(Clone, Debug, PartialEq)]
struct Float {
    ctrl: usize,
    text: String,
}

/// An open context menu, at a panel point
struct Menu {
    ctrl: usize,
    x: f32,
    y: f32,
    /// a combo box's list of choices, not the control's menu
    choices: bool,
}

/// The value entry (`enterValue`) being typed
struct Entry {
    ctrl: usize,
    text: String,
    /// the whole text is selected: the next character replaces it, Backspace clears it
    selected: bool,
}

gpui::actions!(
    lm_panel,
    [
        /// Escape in a panel's value entry or text editor: leaves it without applying
        EntryCancel,
        /// Select all in a panel's value entry
        EntrySelectAll,
    ]
);

/// The key context of a panel while its value entry or text editor takes the typing: the interface's plain-key
/// shortcuts are off (`!TextEntry`) and these two actions own Escape and Select all
pub const ENTRY_CONTEXT: &str = "TextEntry PanelEntry";

/// The bindings of the panel's entry (the interface binds them with its own keymap, which is rebuilt on changes)
pub fn entry_bindings() -> Vec<gpui::KeyBinding> {
    vec![
        gpui::KeyBinding::new("escape", EntryCancel, Some("PanelEntry")),
        gpui::KeyBinding::new(
            if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" },
            EntrySelectAll,
            Some("PanelEntry"),
        ),
    ]
}

/// What a panel asks of the window that hosts it
#[derive(Clone, Debug, PartialEq)]
pub enum PanelEvent {
    /// "MIDI binding…": open the interface's binding window on this target (lm-gui's `ui::midi::open_binding`)
    OpenBinding(MapTarget),
    /// "Modulate…": the interface's modulator editor on this parameter (`ui::midi::open_modulator`)
    OpenModulator(MapTarget),
    /// The left button went down on the faceplate where no control is (window coordinates): a rack's unit is
    /// grabbed there to be moved
    Grab(gpui::Point<Pixels>),
}

/// The tempo sync choices of a `TempoSyncKnob`: the field's key and the legacy menu's text
pub const SYNC_NOTES: [(&str, &str); 8] = [
    ("off", "No Sync"),
    ("2/1", "Eight beats"),
    ("1/1", "Whole note"),
    ("1/2", "Half note"),
    ("1/4", "Quarter note"),
    ("1/8", "8th note"),
    ("1/16", "16th note"),
    ("1/32", "32nd note"),
];

/// One entry of the context menu
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Reset,
    Copy,
    Paste,
    MidiLearn,
    MidiForget,
    MidiBinding,
    Modulate,
    /// Takes the control off its modulator (its target is removed; the modulator stays)
    Unmodulate,
    AddLane,
    RemoveLane,
    ToggleLog,
    /// A tempo sync note of a `TempoSyncKnob`'s menu (an index in [`SYNC_NOTES`])
    Sync(usize),
}

/// Milliseconds since the first call (a scrolling surface is drawn again as the time passes)
fn epoch_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// The panel of one plugin node
pub struct PluginPanel<H: PortHost> {
    host: gpui::Entity<H>,
    node: NodeId,
    spec: &'static PanelSpec,
    schema: Option<NodeSchema>,
    focus: FocusHandle,
    drag: Option<Drag>,
    graph: Option<GraphDraw>,
    /// The panel's own view (a selected tab, graph or string): not saved in the plugin
    view: u8,
    /// How large the panel is drawn, 1 being its own size (the rack shows its units smaller)
    zoom: f32,
    surf: Option<SurfDrag>,
    /// The mouse over a surface: (the control, local x, local y)
    cursor: Option<(usize, f32, f32)>,
    marker: Option<MarkerDrag>,
    /// The parameters a surface's drag has moved in the gesture still open (what the tree will hold at its commit)
    overrides: HashMap<&'static str, f64>,
    /// The meters' levels with their fall-off, by control
    meters: HashMap<usize, [f32; 2]>,
    /// The wave views (surfaces with peaks): the part shown and the peaks of it, by control
    waves: HashMap<usize, WaveState>,
    /// The lists: the first row shown, and the (format, file) whose listing was last asked for, by control
    list_scroll: HashMap<usize, usize>,
    listed: HashMap<usize, (String, String)>,
    /// A live surface's frames of the last seconds, and its zoom (the wheel over a `SURFACE_ZOOM` one)
    history: HashMap<usize, std::collections::VecDeque<(std::time::Instant, Vec<f32>)>>,
    zooms: HashMap<usize, f32>,
    /// The panel's own switches and values (`Bind::Local`, `Bind::LocalStep`), by key: not saved in the plugin
    locals: HashMap<&'static str, f64>,
    /// When the panel was paused (the `PAUSE` local): the live surfaces' history is drawn at this time
    paused_at: Option<std::time::Instant>,
    /// The handle of a surface under the mouse: (the surface's control, the handle)
    surf_hover: Option<(usize, usize)>,
    /// The last x drawn on each graph (`m_lastCursorX`, for Shift+click lines)
    graph_last_x: HashMap<usize, f32>,
    /// A non-checkable button held down shows its active image
    pressed: Option<usize>,
    /// Shift+drag: the value carried, from this control
    carried: Option<(usize, f64)>,
    /// Ctrl+click, dropped on another control: the two are linked by a macro modulator (F-CTL-006)
    linking: Option<usize>,
    float: Option<Float>,
    hovered: Option<usize>,
    menu: Option<Menu>,
    /// The note a notes surface started and has not ended yet: (the track, the key)
    note: Option<(NodeId, u8)>,
    entry: Option<Entry>,
    /// The text editor being typed in (its control)
    editing: Option<usize>,
    /// P-06: the controls the user switched between linear and logarithmic travel (a display option)
    toggled_log: HashSet<Target>,
    images: crate::image_cache::ImageCache<(usize, u64)>,
    scroll_acc: f32,
    /// Files being imported for a file field: the request and the control
    imports: Vec<(lm_port::RequestId, usize)>,
    /// The same for the "open" buttons: the request, the control and the field
    open_imports: Vec<(lm_port::RequestId, usize, &'static str)>,
    timer: Option<Task<()>>,
    _observe: Subscription,
    /// Closes the open gestures when the window loses the focus (made by the first render, which has the window)
    _activation: Option<Subscription>,
    /// The window's activation: a window that loses the focus ends a note that sounds
    _note_activation: Option<Subscription>,
    /// The panel's close: a note that sounds ends with it
    _release: Subscription,
}

impl<H: PortHost> PluginPanel<H> {
    pub fn new(host: gpui::Entity<H>, node: NodeId, spec: &'static PanelSpec, cx: &mut Context<Self>) -> Self {
        let release = cx.on_release(|p: &mut Self, cx: &mut App| {
            let host = p.host.clone();
            Self::end_note(&host, &mut p.note, cx);
            // the pictures' textures stay in the window's atlas until dropped: the next frame of a window does it
            p.release_pictures(cx);
        });
        let schema = host.read(cx).port().plugin_schema(spec.plugin);
        // the port's pump notifies the host when something shown changed (an undo, automation, another client)
        let observe = cx.observe(&host, |p: &mut Self, _, cx| {
            p.collect_imports(cx);
            cx.notify();
        });
        PluginPanel {
            host,
            node,
            spec,
            schema,
            focus: cx.focus_handle(),
            drag: None,
            graph: None,
            view: 0,
            zoom: 1.0,
            surf: None,
            cursor: None,
            marker: None,
            overrides: HashMap::new(),
            meters: HashMap::new(),
            waves: HashMap::new(),
            list_scroll: HashMap::new(),
            listed: HashMap::new(),
            history: HashMap::new(),
            zooms: HashMap::new(),
            locals: HashMap::new(),
            paused_at: None,
            surf_hover: None,
            graph_last_x: HashMap::new(),
            pressed: None,
            carried: None,
            linking: None,
            float: None,
            hovered: None,
            menu: None,
            note: None,
            entry: None,
            editing: None,
            toggled_log: HashSet::new(),
            images: Default::default(),
            scroll_acc: 0.0,
            imports: Vec::new(),
            open_imports: Vec::new(),
            timer: None,
            _observe: observe,
            _activation: None,
            _note_activation: None,
            _release: release,
        }
    }

    pub fn node(&self) -> NodeId {
        self.node
    }

    /// Whether a control shows now: in the selected view and, if it has a condition, while its switch is so
    pub fn is_shown(&self, c: &crate::spec::Control, cx: &App) -> bool {
        c.in_view(self.view)
            && c.when.is_none_or(|(p, on)| (self.param(p, cx) >= 0.5) == on)
            && c.unless.is_none_or(|(f, v)| self.field(f, cx).as_text() != Some(v))
            && c.only.is_none_or(|(f, v)| match c.only_by {
                Some(key) => key(&|k: &str| self.field(k, cx)) == v,
                None => self.field(f, cx).as_text() == Some(v),
            })
    }

    fn control_at(&self, x: f32, y: f32, cx: &App) -> Option<usize> {
        self.spec.hit_if(x, y, |c| self.is_shown(c, cx) && !c.is_decoration())
    }

    /// The panel's selected view
    pub fn view(&self) -> u8 {
        self.view
    }

    /// Selects a view (what a selector button does)
    pub fn set_view(&mut self, v: u8, cx: &mut Context<Self>) {
        if self.view != v {
            self.view = v;
            self.float = None;
            cx.notify();
        }
    }

    /// The plugin's live frame (`CorePort::display`), empty when it has none
    fn display_frame(&self, cx: &App) -> Vec<f32> {
        self.host.read(cx).port().display(self.node).map(|d| d.frame.to_vec()).unwrap_or_default()
    }

    pub fn spec(&self) -> &'static PanelSpec {
        self.spec
    }

    // --- reading the state, through the port's tree

    fn state(&self, cx: &App) -> Option<Value> {
        self.host.read(cx).port().find(self.node).and_then(|n| n.get("state").cloned())
    }

    /// The node is bypassed (its `bypass` in the tree)
    pub fn bypassed(&self, cx: &App) -> bool {
        self.host.read(cx).port().find(self.node).and_then(|n| n.get("bypass").and_then(Value::as_bool)).unwrap_or(false)
    }

    /// A parameter's value: the one being dragged, the tree's, or the schema's default (the tree omits defaults)
    /// Hands every picture to the window's drop list (the panel is going away)
    pub(crate) fn release_pictures(&mut self, cx: &mut App) {
        let pictures = self.images.release();
        crate::image_cache::orphan(cx, pictures);
    }

    /// What the picture cache did (hits, misses, the last frame's working set) and the bytes it holds
    pub fn image_cache_stats(&self) -> (crate::image_cache::Stats, usize) {
        (self.images.stats(), self.images.bytes())
    }

    pub fn param(&self, key: &str, cx: &App) -> f64 {
        if let Some(v) = self.overrides.get(key) {
            return *v;
        }
        if let Some(keys) = self.choice_keys(key) {
            if let Some(d) = &self.drag
                && self.spec.controls[d.ctrl].target().key() == key
            {
                return d.value;
            }
            let v = self.field(key, cx);
            return keys.iter().position(|k| v.as_text() == Some(*k)).unwrap_or(0) as f64;
        }
        if self.is_real_field(key) {
            if let Some(d) = &self.drag
                && self.spec.controls[d.ctrl].target().key() == key
            {
                return d.value;
            }
            return self.field(key, cx).as_real().unwrap_or(0.0);
        }
        if self.is_int_field(key) {
            if let Some(d) = &self.drag
                && self.spec.controls[d.ctrl].target().key() == key
            {
                return d.value;
            }
            return self.field(key, cx).as_int().unwrap_or(0) as f64;
        }
        if let Some(d) = &self.drag
            && self.spec.controls[d.ctrl].target() == Target::Param(self.spec.controls[d.ctrl].target().key())
            && self.spec.controls[d.ctrl].target().key() == key
        {
            return d.value;
        }
        self.state(cx)
            .and_then(|s| s.get("params").and_then(|p| p.get(key)).and_then(Value::as_real))
            .or_else(|| self.schema.as_ref().and_then(|s| s.find_param(key)).map(|p| p.def))
            .unwrap_or(0.0)
    }

    /// Whether a knob turns this int field
    fn is_int_field(&self, field: &str) -> bool {
        self.spec.controls.iter().any(|c| matches!(&c.kind, Kind::Knob(k) if k.int_field && k.param == field))
    }

    /// Whether a knob turns this real field
    fn is_real_field(&self, field: &str) -> bool {
        self.spec.controls.iter().any(|c| matches!(&c.kind, Kind::Knob(k) if k.real_field && k.param == field))
    }

    /// The keys of a knob that turns this choice field, if one does
    fn choice_keys(&self, field: &str) -> Option<&'static [&'static str]> {
        self.spec.controls.iter().find_map(|c| match &c.kind {
            Kind::Knob(k) if k.param == field => k.choices,
            _ => None,
        })
    }

    /// A field's value, or its default
    pub fn field(&self, key: &str, cx: &App) -> Value {
        self.state(cx)
            .and_then(|s| s.get(key).cloned())
            .or_else(|| self.schema.as_ref().and_then(|s| s.find_field(key)).and_then(|f| f.default.clone()))
            .unwrap_or(Value::NULL)
    }

    /// A graph's samples: the one being drawn, the tree's list, or its default
    pub fn samples(&self, ctrl: usize, cx: &App) -> Vec<f64> {
        if let Some(d) = &self.graph
            && d.ctrl == ctrl
        {
            return d.samples.clone();
        }
        let Kind::Graph(g) = &self.spec.controls[ctrl].kind else { return Vec::new() };
        let v = self.field(g.field, cx);
        let mut out: Vec<f64> = v.items().map(|x| x.as_real().unwrap_or(0.0)).collect();
        if out.len() < g.length {
            out.resize(g.length, 0.0);
        }
        out
    }

    /// How many of a graph's samples show: its `length_param`, or all
    fn graph_len(&self, ctrl: usize, total: usize, cx: &App) -> usize {
        let Kind::Graph(g) = &self.spec.controls[ctrl].kind else { return total };
        match g.length_param {
            Some(p) => {
                let n = match self.schema.as_ref().and_then(|s| s.find_param(p)) {
                    Some(_) => self.param(p, cx),
                    None => self.field(p, cx).as_int().unwrap_or(total as i64) as f64,
                };
                (n.round().max(1.0) as usize).min(total)
            }
            None => total,
        }
    }

    fn samples_value(samples: &[f64]) -> Value {
        Value::list(samples.iter().map(|v| Value::real(*v).unwrap_or_default()))
    }

    fn graph_down(&mut self, ctrl: usize, x: f32, y: f32, shift: bool, cx: &mut Context<Self>) {
        let Kind::Graph(g) = &self.spec.controls[ctrl].kind else { return };
        let c = &self.spec.controls[ctrl];
        let (lx, ly) = (x - c.x, y - c.y);
        let mut samples = self.samples(ctrl, cx);
        let last = self.graph_last_x.get(&ctrl).copied().unwrap_or(lx);
        let n = self.graph_len(ctrl, samples.len(), cx);
        if shift {
            widgets::graph_line(g, &mut samples[..n], lx, ly, last);
        } else {
            widgets::graph_set(g, &mut samples[..n], lx, ly);
        }
        let field = g.field;
        let label = Label::new(c.name.key);
        let op = self.field_op(field, Self::samples_value(&samples));
        let gesture = self.host.update(cx, |h, _| {
            let gid = h.gesture_begin(label);
            h.gesture_apply(gid, vec![op]);
            gid
        });
        self.graph = Some(GraphDraw { ctrl, gesture, samples, last_x: lx, cursor: (lx, ly) });
        self.graph_last_x.insert(ctrl, lx);
        cx.notify();
    }

    fn graph_move(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(ctrl0) = self.graph.as_ref().map(|d| d.ctrl) else { return };
        let total = self.graph.as_ref().map_or(0, |d| d.samples.len());
        let n = self.graph_len(ctrl0, total, cx);
        let Some(d) = &mut self.graph else { return };
        let c = &self.spec.controls[d.ctrl];
        let Kind::Graph(g) = &c.kind else { return };
        // `Graph::mouseMoveEvent`: the cursor kept inside the graph's 2-pixel border
        let lx = (x - c.x).max(2.0).min(g.w - 3.0);
        let ly = (y - c.y).max(2.0).min(g.h - 3.0);
        widgets::graph_line(g, &mut d.samples[..n], lx, ly, d.last_x);
        d.last_x = lx;
        d.cursor = (lx, ly);
        let ctrl = d.ctrl;
        let value = Self::samples_value(&d.samples);
        let field = g.field;
        let op = self.field_op(field, value);
        self.graph_last_x.insert(ctrl, lx);
        let host = self.host.clone();
        let Some(d) = &self.graph else { return };
        host.update(cx, |h, _| h.gesture_apply(d.gesture, vec![op]));
        cx.notify();
    }

    fn graph_up(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.graph.take() {
            self.host.update(cx, |h, _| h.gesture_commit(d.gesture));
            cx.notify();
        }
    }

    fn range(&self, ctrl: usize) -> Range {
        let c = &self.spec.controls[ctrl];
        let (key, step, center, log) = match &c.kind {
            Kind::Knob(k) => (k.param, k.step, k.center, k.log),
            Kind::Lcd(l) => (l.param, l.step, None, false),
            Kind::Fader(f) => (f.param, 0.01, None, false),
            Kind::Slider(sl) => (sl.param, sl.step, None, false),
            Kind::Led(_)
            | Kind::Button(_)
            | Kind::Toggle(_)
            | Kind::Combo(_)
            | Kind::Graph(_)
            | Kind::Surface(_)
            | Kind::TextEdit(_)
            | Kind::List(_)
            | Kind::Readout(_) => (c.target().key(), 1.0, None, false),
        };
        let p = self.schema.as_ref().and_then(|s| s.find_param(key));
        let (min, max) = match self.choice_keys(key) {
            Some(keys) => (0.0, keys.len().saturating_sub(1) as f64),
            None if self.is_real_field(key) => {
                match self.schema.as_ref().and_then(|s| s.find_field(key)).map(|f| &f.kind) {
                    Some(lm_port::FieldKind::Real { min, max }) => (*min, *max),
                    _ => (0.0, 1.0),
                }
            }
            None if self.is_int_field(key) => {
                match self.schema.as_ref().and_then(|s| s.find_field(key)).map(|f| &f.kind) {
                    Some(lm_port::FieldKind::Int { min, max }) => (*min as f64, *max as f64),
                    _ => (0.0, 1.0),
                }
            }
            None => p.map_or((0.0, 1.0), |p| (p.min, p.max)),
        };
        let log = log != self.toggled_log.contains(&c.target());
        Range { min, max, step, center: center.unwrap_or(min), log }
    }

    fn default_of(&self, t: Target) -> Value {
        let s = self.schema.as_ref();
        match t {
            Target::Param(k) => s.and_then(|s| s.find_param(k)).and_then(|p| Value::real(p.def).ok()),
            Target::Field(k) => s.and_then(|s| s.find_field(k)).and_then(|f| f.default.clone()),
        }
        .unwrap_or(Value::NULL)
    }

    fn is_on(&self, bind: Bind, cx: &App) -> bool {
        match bind {
            Bind::Choice { field, key } => self.field(field, cx).as_text() == Some(key),
            Bind::Switch { param } => self.param(param, cx) >= 0.5,
            Bind::Step { param, value } => (self.param(param, cx) - value).abs() < 0.5,
            Bind::Flag { field } => self.field(field, cx).as_bool() == Some(true),
            Bind::View(n) => self.view == n,
            Bind::Local { key, def } => self.local(key).unwrap_or(f64::from(u8::from(def))) >= 0.5,
            Bind::LocalStep { key, value, def } => {
                (self.local(key).unwrap_or(f64::from(u8::from(def))) - value).abs() < 0.5
            }
            Bind::Press(_) | Bind::Momentary { .. } | Bind::Open { .. } | Bind::Action { .. } => false,
        }
    }

    /// The value that is 0 dBFS when the control is entered and shown in dBFS: a volume knob's, or a linear fader's
    fn volume_of(&self, ctrl: usize) -> Option<f64> {
        match &self.spec.controls[ctrl].kind {
            Kind::Knob(k) if k.volume => Some(k.zero_dbfs),
            Kind::Fader(f) if f.linear => Some(1.0),
            _ => None,
        }
    }

    /// The text a control shows in its float and its menu (`currentValueToText` + the hint and unit)
    pub fn value_text(&self, ctrl: usize, cx: &App) -> String {
        let c = &self.spec.controls[ctrl];
        match &c.kind {
            Kind::Knob(k) => {
                let r = self.range(ctrl);
                let v = r.rounded(self.param(k.param, cx));
                if k.volume {
                    widgets::volume_text(v, k.zero_dbfs)
                } else if let Some(f) = k.unit_of {
                    format!("{}{}", widgets::qt_number(v), f(v))
                } else {
                    format!("{}{}", widgets::qt_number(v), unit(k.unit))
                }
            }
            Kind::Lcd(l) => widgets::qt_number(self.param(l.param, cx)),
            Kind::Combo(cb) => {
                let v = self.field(cb.field, cx);
                cb.items.iter().find(|i| v.as_text() == Some(i.key)).map(|i| i.text.show()).unwrap_or_default()
            }
            Kind::Graph(_) | Kind::Surface(_) | Kind::Readout(_) | Kind::TextEdit(_) | Kind::List(_) => String::new(),
            Kind::Slider(sl) => {
                let v = self.range(ctrl).rounded(self.param(sl.param, cx));
                format!("{}{}", widgets::qt_number(v), unit(sl.unit))
            }
            Kind::Fader(f) => {
                let v = self.param(f.param, cx);
                if f.linear {
                    if v <= 0.0 {
                        "-inf".into()
                    } else {
                        widgets::qt_number((widgets::amp_to_db(v) * 100.0).round() / 100.0)
                    }
                } else {
                    widgets::qt_number((v * 100.0).round() / 100.0)
                }
            }
            Kind::Led(_) | Kind::Button(_) | Kind::Toggle(_) => match c.target() {
                Target::Param(k) => widgets::qt_number(self.param(k, cx)),
                Target::Field(k) => match self.field(k, cx) {
                    v if v.as_bool().is_some() => if v.as_bool() == Some(true) { "1" } else { "0" }.into(),
                    v => v.as_text().unwrap_or("").to_owned(),
                },
            },
        }
    }

    fn float_text(&self, ctrl: usize, cx: &App) -> String {
        let c = &self.spec.controls[ctrl];
        match &c.kind {
            Kind::Knob(k) => {
                let hint = k.hint.show();
                format!("{} {}", hint, self.value_text(ctrl, cx)).trim().to_owned()
            }
            Kind::Fader(f) => {
                format!("{} {}{}", f.hint.show(), self.value_text(ctrl, cx), unit(f.unit)).trim().to_owned()
            }
            Kind::Slider(s) => format!("{} {}", s.hint.show(), self.value_text(ctrl, cx)).trim().to_owned(),
            _ => c.tip.show(),
        }
    }

    // --- changing the state

    fn param_op(&self, key: &str, v: f64) -> Option<EditOp> {
        let value = Value::real(v).ok()?;
        Some(EditOp::Set {
            id: Ref::Id(self.node),
            path: vec![PathStep::key("state"), PathStep::key("params"), PathStep::key(key)],
            value,
        })
    }

    fn field_op(&self, key: &str, v: Value) -> EditOp {
        EditOp::Set { id: Ref::Id(self.node), path: vec![PathStep::key("state"), PathStep::key(key)], value: v }
    }

    /// One edit as one undo step, labelled with the control's name
    /// Back to the default: exactly the schema's value, not rounded to the control's step (a default need not lie on
    /// the step's grid, e.g. -0.707 with a step of 0.01)
    fn reset(&mut self, ctrl: usize, t: Target, cx: &mut Context<Self>) {
        self.set_with(ctrl, self.default_of(t), false, cx);
    }

    fn set(&mut self, ctrl: usize, value: Value, cx: &mut Context<Self>) {
        self.set_with(ctrl, value, true, cx);
    }

    /// [`Self::set`], with the value fitted to the control's step or (`fit` false) only kept within its range
    fn set_with(&mut self, ctrl: usize, value: Value, fit: bool, cx: &mut Context<Self>) {
        if matches!(self.spec.controls[ctrl].target(), Target::Param(_)) {
            self.unsync(ctrl, cx);
            self.wake(ctrl, cx);
        }
        let c = &self.spec.controls[ctrl];
        let label = Label::new(c.name.key);
        let node = self.node;
        let (op, live) = match c.target() {
            Target::Param(k) => {
                let Some(v) = value.as_real() else { return };
                let r = self.range(ctrl);
                let v = if fit { r.fit(v) } else { crate::widgets::fit_between(v, r.min, r.max) };
                (self.param_op(k, v), Some((k, v)))
            }
            Target::Field(k) => {
                let value = match (self.choice_keys(k), value.as_real()) {
                    (Some(keys), Some(i)) => Value::text(keys[(i.round().max(0.0) as usize).min(keys.len() - 1)]),
                    _ if self.is_real_field(k) => {
                        let v = value.as_real().or_else(|| value.as_int().map(|i| i as f64)).unwrap_or(0.0);
                        match Value::real(self.range(ctrl).fit(v)) {
                            Ok(v) => v,
                            Err(_) => return,
                        }
                    }
                    _ if self.is_int_field(k) => {
                        let v = value.as_real().or_else(|| value.as_int().map(|i| i as f64)).unwrap_or(0.0);
                        Value::int(self.range(ctrl).fit(v).round() as i64)
                    }
                    _ => value,
                };
                (Some(self.field_op(k, value)), None)
            }
        };
        let Some(op) = op else { return };
        self.host.update(cx, |h, _| {
            if let Some((k, v)) = live {
                h.port_mut().param_write(node, k, v as f32);
            }
            // a refusal (the node is gone, another client removed it) changes nothing; the view follows the tree
            h.report(|pt| pt.apply(label, vec![op]));
        });
        cx.notify();
    }

    /// Moving a control that wakes a switch turns it on (the Eq's band, `updateHandle`)
    fn wake(&mut self, ctrl: usize, cx: &mut Context<Self>) {
        let wakes = match &self.spec.controls[ctrl].kind {
            Kind::Knob(k) => k.wakes,
            Kind::Fader(f) => f.wakes,
            _ => None,
        };
        let Some(param) = wakes else { return };
        if self.param(param, cx) >= 0.5 {
            return;
        }
        if let Some(op) = self.param_op(param, 1.0) {
            let node = self.node;
            let label = Label::new("Turn on");
            self.host.update(cx, |h, _| {
                h.port_mut().param_write(node, param, 1.0);
                h.report(|pt| pt.apply(label, vec![op]));
            });
        }
    }

    /// Moving a `TempoSyncKnob` turns its sync off (the knob is the time again)
    fn unsync(&mut self, ctrl: usize, cx: &mut Context<Self>) {
        let Kind::Knob(KnobSpec { sync: Some(field), .. }) = &self.spec.controls[ctrl].kind else { return };
        let field = *field;
        if matches!(self.field(field, cx).as_text(), None | Some("off")) {
            return;
        }
        let op = self.field_op(field, Value::text("off"));
        let label = Label::new("Tempo Sync");
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.apply(label, vec![op]));
        });
    }

    fn begin_drag(&mut self, ctrl: usize, y: f32, cx: &mut Context<Self>) {
        self.unsync(ctrl, cx);
        self.wake(ctrl, cx);
        let key = self.spec.controls[ctrl].target().key();
        let value = self.param(key, cx);
        let label = Label::new(self.spec.controls[ctrl].name.key);
        let gesture = self.host.update(cx, |h, _| h.gesture_begin(label));
        self.drag = Some(Drag { ctrl, gesture, last_y: y, left_over: 0.0, value, offset: 0.0 });
        self.show_float(ctrl, None, cx);
    }

    fn drag_to(&mut self, y: f32, slow: bool, cx: &mut Context<Self>) {
        if let Some(d) = &self.drag
            && matches!(self.spec.controls[d.ctrl].kind, Kind::Fader(_))
        {
            self.fader_to(y, cx);
            return;
        }
        if let Some(d) = &self.drag
            && matches!(self.spec.controls[d.ctrl].kind, Kind::Slider(_))
        {
            self.slider_to(y, cx);
            return;
        }
        let Some(d) = &mut self.drag else { return };
        let dy = y - d.last_y;
        if dy == 0.0 {
            return;
        }
        d.last_y = y;
        let ctrl = d.ctrl;
        let r = self.range(ctrl);
        let Some(d) = &mut self.drag else { return };
        let v = r.drag(d.value, dy, slow, &mut d.left_over);
        if v == d.value {
            return;
        }
        d.value = v;
        let (op, live) = match self.spec.controls[ctrl].target() {
            Target::Param(key) => (self.param_op(key, v), Some(key)),
            Target::Field(key) => match self.choice_keys(key) {
                Some(keys) => (Some(self.field_op(key, Value::text(keys[(v as usize).min(keys.len() - 1)]))), None),
                None if self.is_real_field(key) => {
                    (Value::real(v).ok().map(|x| self.field_op(key, x)), None)
                }
                None if self.is_int_field(key) => (Some(self.field_op(key, Value::int(v.round() as i64))), None),
                None => (None, None),
            },
        };
        let Some(op) = op else { return };
        let node = self.node;
        let host = self.host.clone();
        let Some(d) = &self.drag else { return };
        host.update(cx, |h, _| {
            if let Some(key) = live {
                h.port_mut().param_write(node, key, v as f32);
            }
            h.gesture_apply(d.gesture, vec![op]);
        });
        self.show_float(ctrl, None, cx);
    }

    // --- the slider handle (`Draggable::mouseMoveEvent`): the model takes the track's progress under the mouse

    fn slider_to(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        let ctrl = d.ctrl;
        let Kind::Slider(s) = &self.spec.controls[ctrl].kind else { return };
        let r = self.range(ctrl);
        let progress = f64::from((y - s.a) / (s.b - s.a)).clamp(0.0, 1.0);
        let v = r.fit(r.min + progress * (r.max - r.min));
        let key = s.param;
        let Some(d) = &mut self.drag else { return };
        if v == d.value {
            return;
        }
        d.value = v;
        let node = self.node;
        let op = self.param_op(key, v);
        let host = self.host.clone();
        let Some(d) = &self.drag else { return };
        host.update(cx, |h, _| {
            h.port_mut().param_write(node, key, v as f32);
            if let Some(op) = op {
                h.gesture_apply(d.gesture, vec![op]);
            }
        });
        self.show_float(ctrl, None, cx);
    }

    // --- the fader (`Fader::mousePressEvent`, `mouseMoveEvent`)

    fn fader_down(&mut self, ctrl: usize, y: f32, cx: &mut Context<Self>) {
        let Kind::Fader(f) = &self.spec.controls[ctrl].kind else { return };
        let r = self.range(ctrl);
        let local = y - self.spec.controls[ctrl].y;
        let lower = widgets::fader_knob_y(f, self.param(f.param, cx), r.min, r.max);
        let on_knob = local >= lower - widgets::FADER_KNOB_H && local <= lower;
        self.begin_drag(ctrl, y, cx);
        if on_knob {
            // grabbed where it was clicked: no jump
            let center = lower - widgets::FADER_KNOB_H / 2.0;
            if let Some(d) = &mut self.drag {
                d.offset = local - center;
            }
        } else {
            self.fader_to(y, cx);
        }
    }

    fn fader_to(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        let ctrl = d.ctrl;
        let offset = d.offset;
        let c = &self.spec.controls[ctrl];
        let Kind::Fader(f) = &c.kind else { return };
        let r = self.range(ctrl);
        let v = widgets::fader_value_at(f, y - c.y - offset, r.min, r.max);
        let v = r.fit(v);
        let key = f.param;
        let Some(d) = &mut self.drag else { return };
        if v == d.value {
            return;
        }
        d.value = v;
        let node = self.node;
        let op = self.param_op(key, v);
        let host = self.host.clone();
        let Some(d) = &self.drag else { return };
        host.update(cx, |h, _| {
            h.port_mut().param_write(node, key, v as f32);
            if let Some(op) = op {
                h.gesture_apply(d.gesture, vec![op]);
            }
        });
        self.show_float(ctrl, None, cx);
    }

    // --- surfaces

    /// The project's sample rate (the document's settings)
    fn project_rate(&self, cx: &App) -> f64 {
        self.host
            .read(cx)
            .port()
            .root()
            .get("settings")
            .and_then(|s| s.get("sampleRate"))
            .and_then(Value::as_int)
            .map_or(48_000.0, |r| r as f64)
    }

    /// Keeps the wave views' peaks: asks the port for the part of the resource each shows (once per frame, in the
    /// render, where the port can be borrowed mutably); true while some are still being made
    fn refresh_waves(&mut self, cx: &mut Context<Self>) -> bool {
        let mut pending = false;
        for ctrl in 0..self.spec.controls.len() {
            let Kind::Surface(sf) = &self.spec.controls[ctrl].kind else { continue };
            let Some(pk) = sf.peaks else { continue };
            let res = self.field(pk.field, cx).as_resource().cloned();
            let (start, end) = (self.param(pk.start, cx), self.param(pk.end, cx));
            let key = res.as_ref().map(|r| r.key().to_owned());
            let st = self.waves.entry(ctrl).or_insert(WaveState {
                key: None,
                window: (0.0, 1.0),
                length: None,
                block: None,
                asked: None,
            });
            if st.key != key {
                // a new sample: the window is the played part with a tenth on each side (`updateSampleRange`)
                let margin = (end - start) * 0.1;
                *st = WaveState {
                    key: key.clone(),
                    window: ((start - margin).max(0.0), (end + margin).min(1.0)),
                    length: None,
                    block: None,
                    asked: None,
                };
            }
            // `updateGraph`: the window always holds the played part
            st.window.0 = st.window.0.min(start);
            st.window.1 = st.window.1.max(end);
            if st.window.1 <= st.window.0 {
                st.window = (0.0, 1.0);
            }
            let Some(res) = res else { continue };
            let window = st.window;
            let length = st.length;
            let have = st.asked;
            // the length first (one pair of the coarsest level), then the pairs of the window at the right level
            let (level, a, b) = match length {
                None => (11u8, 0u64, 1u64),
                Some(len) => {
                    let spp = (window.1 - window.0) * len as f64 / f64::from(pk.width);
                    let level = level_for(spp);
                    let fpp = LEVEL0 * 4u64.pow(u32::from(level));
                    let a = (window.0 * len as f64 / fpp as f64).floor() as u64;
                    let b = (window.1 * len as f64 / fpp as f64).ceil() as u64 + 1;
                    (level, a, b)
                }
            };
            if have == Some((level, a, b)) && length.is_some() {
                continue;
            }
            let got = self.host.update(cx, |h, _| h.port_mut().peaks(&res, level, a, b));
            let st = self.waves.get_mut(&ctrl).expect("the wave state was just made");
            match got {
                Pending::Ready(Ok(block)) => {
                    if length.is_none() {
                        st.length = Some(block.length);
                    } else {
                        st.asked = Some((level, a, b));
                        st.block = Some(Arc::new(block));
                    }
                    pending |= length.is_none();
                }
                Pending::Ready(Err(_)) | Pending::Waiting(_) => pending = true,
            }
        }
        pending
    }

    /// `AudioFileProcessorWaveView::zoom`: the window narrows toward the played part, or widens away from it
    fn wave_zoom(&mut self, ctrl: usize, out: bool, cx: &mut Context<Self>) {
        let Kind::Surface(sf) = &self.spec.controls[ctrl].kind else { return };
        let Some(pk) = sf.peaks else { return };
        // the tree's values are not trusted: `f64::clamp` panics on a minimum above the maximum or on NaN
        let unit = |v: f64| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
        let (start, end) = (unit(self.param(pk.start, cx)), unit(self.param(pk.end, cx)));
        let rate = self.project_rate(cx);
        let Some(st) = self.waves.get_mut(&ctrl) else { return };
        let len = st.length.unwrap_or(0).max(1) as f64;
        let (from, to) = st.window;
        let (d_from, d_to) = (start - from, to - end);
        let step = (d_from.max(d_to) / 10.0).max(1.0 / len);
        let (step_from, step_to) = if out { (-step, step) } else { (step, -step) };
        let bounded_from = widgets::fit_between(from + step_from, 0.0, start);
        let bounded_to = widgets::fit_between(to + step_to, end, 1.0);
        let comp = d_from.min(d_to) / d_from.max(d_to).max(1e-12);
        let to_step = step_from * if bounded_to == to { 1.0 } else { comp };
        let cond = (out && d_from < d_to) || (!out && d_to < d_from);
        let new_from = if cond { bounded_from } else { widgets::fit_between(from + to_step, 0.0, start) };
        let from_step = step_to * if bounded_from == from { 1.0 } else { comp };
        let new_to = if cond { widgets::fit_between(to + from_step, end, 1.0) } else { bounded_to };
        if (new_to - new_from) * len / rate > 0.05 {
            st.window = (new_from, new_to);
            st.asked = None;
        }
        cx.notify();
    }

    /// The entries the core listed for this plugin (`status.pluginInfo.<node>`): the file's key they are of, and
    /// (bank, program, name) of each
    fn list_entries(&self, cx: &App) -> (String, Vec<(i64, i64, String)>) {
        let host = self.host.read(cx);
        let status = host.port().status();
        let Some(info) = status.get("pluginInfo").and_then(|i| i.get(&self.node.to_string())) else {
            return (String::new(), Vec::new());
        };
        let key = info.get("key").and_then(Value::as_text).unwrap_or("").to_owned();
        let entries = info
            .get("presets")
            .map(|l| {
                l.items()
                    .map(|p| {
                        (
                            p.get("bank").and_then(Value::as_int).unwrap_or(0),
                            p.get("program").and_then(Value::as_int).unwrap_or(0),
                            p.get("name").and_then(Value::as_text).unwrap_or("").to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        (key, entries)
    }

    /// Asks the core to list the presets of the file a shown list reads, once for each file
    fn refresh_lists(&mut self, cx: &mut Context<Self>) {
        for ctrl in 0..self.spec.controls.len() {
            let c = &self.spec.controls[ctrl];
            let Kind::List(l) = &c.kind else { continue };
            if !self.is_shown(c, cx) {
                continue;
            }
            let format = self.field(l.format_field, cx).as_text().unwrap_or("").to_owned();
            let Some((_, file)) = l.files.iter().find(|(f, _)| *f == format) else { continue };
            let key = self.field(file, cx).as_resource().map(|r| r.key().to_owned()).unwrap_or_default();
            let want = (format, key.clone());
            if self.listed.get(&ctrl) == Some(&want) {
                continue;
            }
            let (have, _) = self.list_entries(cx);
            self.listed.insert(ctrl, want);
            if key.is_empty() || have == key {
                continue;
            }
            let params = Value::object([("node", Value::text(self.node.to_string()))]);
            let action = l.action;
            self.host.update(cx, |h, _| {
                h.report(|pt| pt.run_action(action.into(), params));
            });
        }
    }

    /// A click on a row of a list: its bank and program are the plugin's (one undo step)
    fn list_down(&mut self, ctrl: usize, y: f32, cx: &mut Context<Self>) {
        let c = &self.spec.controls[ctrl];
        let Kind::List(l) = &c.kind else { return };
        let (_, entries) = self.list_entries(cx);
        let row = ((y - c.y) / l.row).floor();
        if row < 0.0 {
            return;
        }
        let i = row as usize + self.list_scroll.get(&ctrl).copied().unwrap_or(0);
        let Some((bank, program, _)) = entries.get(i) else { return };
        let ops = vec![self.field_op(l.bank, Value::int(*bank)), self.field_op(l.program, Value::int(*program))];
        let label = Label::new(c.name.key);
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.apply(label, ops));
        });
        cx.notify();
    }

    /// The panel's own value under `key`, when one is set
    pub fn local(&self, key: &str) -> Option<f64> {
        self.locals.get(key).copied()
    }

    fn set_local(&mut self, key: &'static str, value: f64, cx: &mut Context<Self>) {
        self.locals.insert(key, value);
        cx.notify();
    }

    /// The parameter of the knob being dragged, if one is
    fn dragged_param(&self) -> Option<&'static str> {
        let d = self.drag.as_ref()?;
        match &self.spec.controls[d.ctrl].kind {
            Kind::Knob(k) => Some(k.param),
            _ => None,
        }
    }

    /// Runs `f` with what a surface sees of the plugin
    fn with_surface<R>(
        &self,
        ctrl: usize,
        frame: &[f32],
        active: Option<usize>,
        cx: &App,
        f: impl FnOnce(&crate::spec::SurfaceSpec, &SurfaceCx<'_>) -> R,
    ) -> Option<R> {
        let Kind::Surface(s) = &self.spec.controls[ctrl].kind else { return None };
        let param = |k: &str| self.param(k, cx);
        let field = |k: &str| self.field(k, cx);
        let local = |k: &str| self.local(k);
        let dragging = self.dragged_param();
        let range = |k: &str| self.schema.as_ref().and_then(|s| s.find_param(k)).map_or((0.0, 1.0), |p| (p.min, p.max));
        let wave = self.waves.get(&ctrl);
        let (press, held) = match &self.surf {
            Some(d) if d.ctrl == ctrl => (d.press, d.base.as_slice()),
            _ => ((0.0, 0.0), &[][..]),
        };
        let base = |k: &str| held.iter().find(|(n, _)| *n == k).map_or_else(|| self.param(k, cx), |(_, v)| *v);
        let hover = self.cursor.filter(|c| c.0 == ctrl).map(|c| (c.1, c.2));
        let sc = SurfaceCx {
            w: s.w,
            h: s.h,
            param: &param,
            field: &field,
            frame,
            active,
            range: &range,
            peaks: wave.and_then(|w| w.block.as_deref()),
            window: wave.map_or((0.0, 1.0), |w| w.window),
            rate: self.project_rate(cx),
            primary: s.primary,
            tag: s.tag,
            zoom: self.zoom_of_ctrl(ctrl, s.tag),
            history: &[],
            press,
            base: &base,
            hover,
            bypass: self.bypassed(cx),
            local: &local,
            dragging,
        };
        Some(f(s, &sc))
    }

    /// The panel-local zoom of a surface (its first value until the wheel changes it)
    fn zoom_of_ctrl(&self, ctrl: usize, tag: u32) -> f32 {
        self.zooms.get(&ctrl).copied().unwrap_or_else(|| crate::spec::zoom_of(tag).0)
    }

    /// The panel-local zoom of the surface `ctrl` now (the compressor's dB range)
    pub fn surface_zoom(&self, ctrl: usize) -> f32 {
        match &self.spec.controls[ctrl].kind {
            Kind::Surface(s) => self.zoom_of_ctrl(ctrl, s.tag),
            _ => 0.0,
        }
    }

    /// The surface handle under the mouse: (the surface's control, the handle)
    pub fn hovered_handle(&self) -> Option<(usize, usize)> {
        self.surf_hover
    }

    /// The handles of a surface now, in the surface's local pixels (the tests find them here)
    pub fn surface_handles(&self, ctrl: usize, cx: &App) -> Vec<SurfaceHandle> {
        let frame = self.display_frame(cx);
        self.with_surface(ctrl, &frame, None, cx, |s, sc| s.handles.map(|h| h(sc)).unwrap_or_default())
            .unwrap_or_default()
    }

    /// Starts the note a notes surface plays at the point (`x`, `y`) on the plugin's track, as a live note of the
    /// port (`CorePort::note_on`, the same as the test keyboard's); a note still sounding is ended first. Nothing plays
    /// where `notes` gives no key
    fn note_on(&mut self, ctrl: usize, notes: NotesFn, x: f32, y: f32, cx: &mut Context<Self>) {
        let c = &self.spec.controls[ctrl];
        let (lx, ly) = (x - c.x, y - c.y);
        let key = {
            let field = |k: &str| self.field(k, cx);
            notes(&field, lx, ly)
        };
        let Some(key) = key else { return };
        let Some(track) = self.owner(cx) else { return };
        self.note_off(cx);
        self.host.update(cx, |h, _| h.port_mut().note_on(track, key, 100));
        self.note = Some((track, key));
        cx.notify();
    }

    /// Ends the note `note_on` started, if one sounds
    fn note_off(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        Self::end_note(&host, &mut self.note, cx);
    }

    /// Ends the note in `note` (the track and the key) on the port, if one sounds: the one way a note stops
    fn end_note(host: &gpui::Entity<H>, note: &mut Option<(NodeId, u8)>, cx: &mut App) {
        if let Some((track, key)) = note.take() {
            host.update(cx, |h, _| h.port_mut().note_off(track, key));
        }
    }

    /// The note that sounds, for the tests: the track and the key
    #[cfg(test)]
    pub fn held_note(&self) -> Option<(NodeId, u8)> {
        self.note
    }

    fn surface_down(&mut self, ctrl: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let c = &self.spec.controls[ctrl];
        let (lx, ly) = (x - c.x, y - c.y);
        let frame = self.display_frame(cx);
        let found = self.with_surface(ctrl, &frame, None, cx, |s, sc| {
            let handles: Vec<SurfaceHandle> = s.handles.map(|h| h(sc)).unwrap_or_default();
            let mut best: Option<(usize, f32)> = None;
            for (i, h) in handles.iter().enumerate() {
                let d = (h.x - lx).hypot(h.y - ly);
                if d <= s.grab && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
            (best.map(|(i, _)| i), s.set_on_press)
        });
        let Some((Some(handle), set_on_press)) = found else { return };
        let label = Label::new(c.name.key);
        let gesture = self.host.update(cx, |h, _| h.gesture_begin(label));
        let base: Vec<(&'static str, f64)> = match &c.kind {
            Kind::Surface(s) => s.reads.iter().map(|k| (*k, self.param(k, cx))).collect(),
            _ => Vec::new(),
        };
        self.surf = Some(SurfDrag { ctrl, handle, gesture, press: (lx, ly), base });
        if set_on_press {
            self.surface_to(x, y, cx);
        }
        cx.notify();
    }

    fn surface_to(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(d) = &self.surf else { return };
        let (ctrl, handle) = (d.ctrl, d.handle);
        let c = &self.spec.controls[ctrl];
        let (lx, ly) = (x - c.x, y - c.y);
        let frame = self.display_frame(cx);
        let edits = self
            .with_surface(ctrl, &frame, Some(handle), cx, |s, sc| s.drag.map(|f| f(sc, handle, lx, ly)))
            .flatten()
            .unwrap_or_default();
        if edits.is_empty() {
            return;
        }
        let mut ops = Vec::new();
        let mut live = Vec::new();
        for (k, v) in edits {
            let (lo, hi) =
                self.schema.as_ref().and_then(|s| s.find_param(k)).map_or((f64::MIN, f64::MAX), |p| (p.min, p.max));
            let v = widgets::fit_between(v, lo, hi);
            self.overrides.insert(k, v);
            if let Some(op) = self.param_op(k, v) {
                ops.push(op);
            }
            live.push((k, v));
        }
        let node = self.node;
        let host = self.host.clone();
        let Some(d) = &self.surf else { return };
        host.update(cx, |h, _| {
            for (k, v) in &live {
                h.port_mut().param_write(node, k, *v as f32);
            }
            h.gesture_apply(d.gesture, ops);
        });
        cx.notify();
    }

    /// The points of a markers field now: the one being dragged, or the tree's list, sorted and kept in 0..1
    fn marker_points(&self, ctrl: usize, field: &str, cx: &App) -> Vec<f64> {
        if let Some(d) = &self.marker
            && d.ctrl == ctrl
        {
            return d.points.clone();
        }
        let mut v: Vec<f64> = self
            .field(field, cx)
            .items()
            .filter_map(Value::as_real)
            .filter(|p| p.is_finite())
            .map(|p| p.clamp(0.0, 1.0))
            .collect();
        v.sort_by(f64::total_cmp);
        v
    }

    /// The fraction of the resource at surface-local `lx`, for the part of it the view shows
    fn marker_fraction(&self, ctrl: usize, m: &crate::spec::MarkersSpec, lx: f32) -> f64 {
        let (from, to) = self.waves.get(&ctrl).map_or((0.0, 1.0), |w| w.window);
        (from + f64::from(lx - m.x0) * (to - from) / f64::from(m.width.max(1.0))).clamp(0.0, 1.0)
    }

    /// A press on a wave view with markers: the left button takes the point under it or adds one there and drags it;
    /// Shift or the right button removes the point under it
    fn marker_down(
        &mut self,
        ctrl: usize,
        m: crate::spec::MarkersSpec,
        x: f32,
        button: MouseButton,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let c = &self.spec.controls[ctrl];
        let lx = x - c.x;
        let label = Label::new(c.name.key);
        let (from, to) = self.waves.get(&ctrl).map_or((0.0, 1.0), |w| w.window);
        let at = |p: f64| m.x0 + ((p - from) * f64::from(m.width) / (to - from).max(1e-9)) as f32;
        let mut points = self.marker_points(ctrl, m.field, cx);
        let near = points
            .iter()
            .enumerate()
            .map(|(i, p)| (i, (at(*p) - lx).abs()))
            .filter(|(_, d)| *d <= m.grab)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        let is_end = |i: usize| m.fixed_ends && (i == 0 || i + 1 == points.len());
        if near.is_some_and(is_end) {
            return;
        }
        if button == MouseButton::Right || shift {
            if let Some(i) = near {
                points.remove(i);
                let op = self.field_op(m.field, Self::samples_value(&points));
                self.host.update(cx, |h, _| {
                    h.report(|pt| pt.apply(label, vec![op]));
                });
                cx.notify();
            }
            return;
        }
        if button != MouseButton::Left {
            return;
        }
        let index = match near {
            Some(i) => i,
            None => {
                let f = self.marker_fraction(ctrl, &m, lx);
                let i = points.partition_point(|p| *p < f);
                points.insert(i, f);
                i
            }
        };
        let op = self.field_op(m.field, Self::samples_value(&points));
        let gesture = self.host.update(cx, |h, _| {
            let gid = h.gesture_begin(label);
            h.gesture_apply(gid, vec![op]);
            gid
        });
        self.marker = Some(MarkerDrag { ctrl, index, points, gesture });
        cx.notify();
    }

    fn marker_move(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(d) = &self.marker else { return };
        let (ctrl, index) = (d.ctrl, d.index);
        let Kind::Surface(sf) = &self.spec.controls[ctrl].kind else { return };
        let Some(m) = sf.markers else { return };
        let lx = x - self.spec.controls[ctrl].x;
        // a point stays between its neighbours (the list is sorted)
        let f = self.marker_fraction(ctrl, &m, lx);
        let Some(d) = &mut self.marker else { return };
        let lo = if index > 0 { d.points[index - 1] } else { 0.0 };
        let hi = d.points.get(index + 1).copied().unwrap_or(1.0);
        d.points[index] = widgets::fit_between(f, lo, hi.max(lo));
        let (value, gesture) = (Self::samples_value(&d.points), d.gesture);
        let op = self.field_op(m.field, value);
        let host = self.host.clone();
        host.update(cx, |h, _| h.gesture_apply(gesture, vec![op]));
        cx.notify();
    }

    fn marker_up(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.marker.take() {
            self.host.update(cx, |h, _| h.gesture_commit(d.gesture));
            cx.notify();
        }
    }

    fn surface_up(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.surf.take() {
            self.host.update(cx, |h, _| h.gesture_commit(d.gesture));
            self.overrides.clear();
            cx.notify();
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.drag.take() {
            self.host.update(cx, |h, _| h.gesture_commit(d.gesture));
            self.float = None;
            cx.notify();
        }
    }

    // --- the value float

    fn show_float(&mut self, ctrl: usize, hide_after: Option<Duration>, cx: &mut Context<Self>) {
        let text = self.float_text(ctrl, cx);
        self.float = (!text.is_empty()).then_some(Float { ctrl, text });
        self.timer = hide_after.map(|d| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(d).await;
                let _ = this.update(cx, |p, cx| {
                    if p.drag.is_none() {
                        p.float = None;
                        cx.notify();
                    }
                });
            })
        });
        cx.notify();
    }

    fn hover(&mut self, ctrl: Option<usize>, cx: &mut Context<Self>) {
        if self.hovered == ctrl || self.drag.is_some() {
            return;
        }
        self.hovered = ctrl;
        if self.float.as_ref().is_some_and(|f| Some(f.ctrl) != ctrl) {
            self.float = None;
            cx.notify();
        }
        self.timer = ctrl.map(|c| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOVER_DELAY).await;
                let _ = this.update(cx, |p, cx| {
                    if p.hovered == Some(c) && p.drag.is_none() && p.menu.is_none() {
                        p.show_float(c, Some(HOVER_SHOW), cx);
                    }
                });
            })
        });
    }

    // --- mouse

    fn mouse_down(&mut self, x: f32, y: f32, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.entry.is_some() || self.menu.is_some() {
            return;
        }
        let hit = self.control_at(x, y, cx);
        if self.editing.take().is_some() {
            cx.notify();
        }
        let Some(ctrl) = hit else {
            if ev.button == MouseButton::Left {
                cx.emit(PanelEvent::Grab(ev.position));
            }
            return;
        };
        if matches!(self.spec.controls[ctrl].kind, Kind::TextEdit(_)) {
            // a text edit has no menu and no MIDI target: what is typed is a value a controller cannot enter, and the
            // number of a knob or fader is mapped through that control itself
            if ev.button == MouseButton::Left {
                self.editing = Some(ctrl);
                window.focus(&self.focus, cx);
                cx.notify();
            }
            return;
        }
        let c = &self.spec.controls[ctrl];
        let m = ev.modifiers;
        if let Some(notes) = c.notes {
            // a notes surface: a left press plays the note under the point until the release
            if ev.button == MouseButton::Left {
                self.note_on(ctrl, notes, x, y, cx);
            }
            return;
        }
        if let Kind::Surface(s) = &c.kind {
            // a surface without handles only shows; one with takes a handle on the left button and, being the
            // control of its primary parameter, has the middle button and the menu of it
            if let Some(m) = s.markers {
                self.marker_down(ctrl, m, x, ev.button, m_shift(ev), cx);
                return;
            }
            if s.handles.is_none() {
                return;
            }
            if ev.button == MouseButton::Left {
                self.surface_down(ctrl, x, y, cx);
                return;
            }
        }
        if let Kind::Graph(_) = &c.kind {
            // a graph has no model menu in the legacy: only the left button draws
            if ev.button == MouseButton::Left {
                self.graph_down(ctrl, x, y, m.shift, cx);
            }
            return;
        }
        let press = match &c.kind {
            Kind::Button(ButtonSpec { bind, .. }) | Kind::Toggle(ToggleSpec { bind, .. }) => {
                matches!(
                    bind,
                    Bind::Press(_)
                        | Bind::Momentary { .. }
                        | Bind::View(_)
                        | Bind::Local { .. }
                        | Bind::LocalStep { .. }
                        | Bind::Open { .. }
                        | Bind::Action { .. }
                )
            }
            _ => false,
        };
        if press && ev.button != MouseButton::Left {
            // a push button has no model: no reset, no menu, except the MIDI menu of a momentary or action button
            if ev.button == MouseButton::Right && self.is_midi_push(ctrl) {
                self.float = None;
                self.menu = Some(Menu { ctrl, x, y, choices: false });
                cx.notify();
            }
            return;
        }
        match ev.button {
            MouseButton::Middle => {
                let t = c.target();
                self.reset(ctrl, t, cx);
            }
            MouseButton::Right => {
                self.float = None;
                self.menu = Some(Menu { ctrl, x, y, choices: false });
                cx.notify();
            }
            MouseButton::Left => match &c.kind {
                Kind::Knob(_) | Kind::Lcd(_) | Kind::Slider(_) => {
                    if ev.click_count >= 2 {
                        self.end_drag(cx);
                        self.open_entry(ctrl, window, cx);
                    } else if m.shift {
                        self.carried = Some((ctrl, self.param(c.target().key(), cx)));
                    } else if m.control && !m.alt && matches!(c.target(), Target::Param(_)) {
                        self.linking = Some(ctrl);
                    } else if !m.control && !m.alt && !m.platform {
                        self.begin_drag(ctrl, y, cx);
                    }
                }
                Kind::Button(b) => {
                    let bind = b.bind;
                    self.click_button(ctrl, bind, ev.click_count, cx);
                }
                Kind::Led(l) => {
                    let bind = l.bind;
                    self.click_button(ctrl, bind, ev.click_count, cx);
                }
                Kind::Toggle(t) => {
                    let bind = t.bind;
                    self.click_button(ctrl, bind, ev.click_count, cx);
                }
                Kind::Graph(_) | Kind::Surface(_) | Kind::Readout(_) | Kind::TextEdit(_) => {}
                Kind::List(_) => self.list_down(ctrl, y, cx),
                Kind::Fader(_) => {
                    if ev.click_count >= 2 {
                        self.end_drag(cx);
                        self.open_entry(ctrl, window, cx);
                    } else if !m.control && !m.alt && !m.platform {
                        self.fader_down(ctrl, y, cx);
                    }
                }
                Kind::Combo(_) => {
                    // `ComboBox::mousePressEvent`: the list of the choices under the box
                    let c = &self.spec.controls[ctrl];
                    self.pressed = Some(ctrl);
                    self.float = None;
                    self.menu = Some(Menu { ctrl, x: c.x, y: c.y + c.size().1, choices: true });
                    cx.notify();
                }
            },
            _ => {}
        }
    }

    fn click_button(&mut self, ctrl: usize, bind: Bind, clicks: usize, cx: &mut Context<Self>) {
        match bind {
            Bind::Choice { key, .. } => {
                // a group's button: selecting the one already on changes nothing (`activateButton`)
                if !self.is_on(bind, cx) {
                    self.set(ctrl, Value::text(key), cx);
                }
                if clicks >= 2 {
                    self.double_clicked(ctrl, cx);
                }
            }
            Bind::Switch { .. } => {
                let on = self.is_on(bind, cx);
                self.set(ctrl, Value::real(if on { 0.0 } else { 1.0 }).unwrap_or_default(), cx);
            }
            Bind::Step { value, .. } => {
                // a group's button: selecting the one already on changes nothing
                if !self.is_on(bind, cx) {
                    self.set(ctrl, Value::real(value).unwrap_or_default(), cx);
                }
            }
            Bind::Flag { .. } => {
                let on = self.is_on(bind, cx);
                self.set(ctrl, Value::bool(!on), cx);
            }
            Bind::View(n) => self.set_view(n, cx),
            Bind::Local { key, .. } => {
                let on = self.is_on(bind, cx);
                self.set_local(key, if on { 0.0 } else { 1.0 }, cx);
            }
            Bind::LocalStep { key, value, .. } => {
                if !self.is_on(bind, cx) {
                    self.set_local(key, value, cx);
                }
            }
            Bind::Open { field, action, extensions } => {
                self.pressed = Some(ctrl);
                self.open_file(ctrl, field, action, extensions, cx);
            }
            Bind::Momentary { .. } => {
                self.pressed = Some(ctrl);
                self.set(ctrl, Value::real(1.0).unwrap_or_default(), cx);
            }
            Bind::Action { action } => {
                self.pressed = Some(ctrl);
                let params = Value::object([("node", Value::text(self.node.to_string()))]);
                self.host.update(cx, |h, _| {
                    h.report(|pt| pt.run_action(action.into(), params));
                });
            }
            Bind::Press(f) => {
                // a push button: its active image while held (`PixmapButton::mousePressEvent`), its edits in one step
                self.pressed = Some(ctrl);
                let mut seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0x9e37_79b9, |d| d.as_nanos() as u64)
                    | 1;
                let mut rand = move || {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed >> 11) as f64 / (1u64 << 53) as f64
                };
                let value = |k: &str| self.param(k, cx);
                let default = |k: &str| self.schema.as_ref().and_then(|s| s.find_param(k)).map_or(0.0, |p| p.def);
                let field = |k: &str| self.field(k, cx);
                let edits = f(&mut crate::spec::PressCx {
                    view: self.view,
                    value: &value,
                    field: &field,
                    default: &default,
                    rand: &mut rand,
                });
                let ops: Vec<EditOp> = edits
                    .into_iter()
                    .filter_map(|(t, v)| match t {
                        Target::Param(k) => v.as_real().and_then(|x| self.param_op(k, x)),
                        Target::Field(k) => Some(self.field_op(k, v)),
                    })
                    .collect();
                let label = Label::new(self.spec.controls[ctrl].name.key);
                self.host.update(cx, |h, _| {
                    h.report(|pt| pt.apply(label, ops));
                });
                cx.notify();
            }
        }
    }

    /// An "open" button: asks for a file, on the core's disk (the program's file dialog, with a remote core) or on this
    /// computer. An audio file is imported through the port and set in `field`; any other goes to the core's `action`
    fn open_file(
        &mut self,
        ctrl: usize,
        field: &'static str,
        action: Option<&'static str>,
        extensions: &'static [&'static str],
        cx: &mut Context<Self>,
    ) {
        let remote = self.host.read(cx).port().remote().is_some();
        let me = cx.weak_entity();
        let mut request = FileRequest::new(
            Text::new("Open audio file").show(),
            Pick::Open { multiple: false },
            move |picked, cx| {
                let _ = me.update(cx, |p, cx| p.picked_file(ctrl, field, action, extensions, picked, cx));
            },
        );
        if !extensions.is_empty() {
            request = request.filter(Filter::new(Text::new("Files").show(), extensions));
        } else if action.is_none() {
            request = request.filter(Filter::new(Text::new("Audio").show(), AUDIO));
        }
        filepick::ask(cx, remote, request);
    }

    /// The file the user picked for an "open" button
    fn picked_file(
        &mut self,
        ctrl: usize,
        field: &'static str,
        action: Option<&'static str>,
        extensions: &[&str],
        picked: Picked,
        cx: &mut Context<Self>,
    ) {
        let (Picked::Server(mut chosen) | Picked::Client(mut chosen)) = picked.clone();
        let server = matches!(picked, Picked::Server(_));
        let Some(path) = chosen.pop() else { return };
        let node = self.node;
        match action {
            None => self.import_open_from(ctrl, field, path, server, cx),
            Some(action) => {
                if !extensions.is_empty()
                    && !path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
                {
                    return;
                }
                if server {
                    self.send_open_server(action, node, field, path, cx);
                } else {
                    self.send_open(action, node, field, path, cx);
                }
            }
        }
    }

    /// Imports `path` through the port and sets `field` with it (the "open" button of an audio file): a file of this
    /// computer (uploaded with a remote core)
    pub fn import_open(&mut self, ctrl: usize, field: &'static str, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.import_open_from(ctrl, field, path, false, cx);
    }

    /// `import_open`; `server`: the file is the core's own (nothing is uploaded)
    pub fn import_open_from(
        &mut self,
        ctrl: usize,
        field: &'static str,
        path: std::path::PathBuf,
        server: bool,
        cx: &mut Context<Self>,
    ) {
        let pending = self.host.update(cx, |h, _| if server { h.import_server(path) } else { h.import(path) });
        match pending {
            Pending::Ready(Ok(res)) => self.field_imported(ctrl, field, res, cx),
            Pending::Ready(Err(_)) => {}
            Pending::Waiting(id) => self.open_imports.push((id, ctrl, field)),
        }
    }

    /// A file the core has, for a field of the node: the generic `plugin.load_into_field` names it
    pub fn send_open_server(
        &mut self,
        action: &'static str,
        node: NodeId,
        field: &str,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        debug_assert_eq!(action, "plugin.load_into_field", "the one loader of files into fields");
        let (action, params) = lm_port::FileUse::Field { node, field: field.to_owned() }.action();
        let params = params.with("path", Value::text(path.display().to_string()));
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.run_action(action.into(), params));
        });
    }

    fn field_imported(&mut self, ctrl: usize, field: &'static str, res: lm_port::Resource, cx: &mut Context<Self>) {
        let label = Label::new(self.spec.controls[ctrl].name.key);
        let op = self.field_op(field, Value::resource(res));
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.apply(label, vec![op]));
        });
        cx.notify();
    }

    /// Sends a file of the interface's machine to the core for a field of the node: the generic
    /// `plugin.load_into_field` (it imports a resource or reads a wave, in one undo step). The port moves the file: in
    /// the client it is uploaded (chunked, checked, with a progress) and the server's copy is what the core reads, so
    /// nothing here reads the file or names a path of the core's machine
    pub fn send_open(
        &mut self,
        action: &'static str,
        node: NodeId,
        field: &str,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        debug_assert_eq!(action, "plugin.load_into_field", "the one loader of files into fields");
        let use_ = lm_port::FileUse::Field { node, field: field.to_owned() };
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.send_file(path, use_));
        });
    }

    /// `PixmapButton::doubleClicked` on a button with a file field: asks for an audio file, imports it through the
    /// port (in the client the port uploads it) and sets the field and the button's choice in one step
    fn double_clicked(&mut self, ctrl: usize, cx: &mut Context<Self>) {
        let Kind::Button(b) = &self.spec.controls[ctrl].kind else { return };
        if b.file_field.is_none() {
            return;
        }
        let remote = self.host.read(cx).port().remote().is_some();
        let me = cx.weak_entity();
        let request = FileRequest::new(Text::new("Open audio file").show(), Pick::Open { multiple: false }, move |picked, cx| {
            let server = matches!(picked, Picked::Server(_));
            let (Picked::Server(mut chosen) | Picked::Client(mut chosen)) = picked;
            let Some(path) = chosen.pop() else { return };
            let _ = me.update(cx, |p, cx| p.import_file_from(ctrl, path, server, cx));
        })
        .filter(Filter::new(Text::new("Audio").show(), AUDIO));
        filepick::ask(cx, remote, request);
    }

    /// Files dropped on the panel: the first with one of `extensions` goes to the core's `action` through the port
    /// (`send_file`): the file is on the interface's machine, which in the client is not the core's
    pub fn drop_files(
        &mut self,
        action: &'static str,
        field: &'static str,
        extensions: &[&str],
        paths: &[std::path::PathBuf],
        cx: &mut Context<Self>,
    ) {
        let wanted = |p: &&std::path::PathBuf| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
        };
        let Some(path) = paths.iter().find(wanted).cloned() else { return };
        let node = self.node;
        self.send_open(action, node, field, path, cx);
    }

    /// Imports `path` for the file field of `ctrl` (also what the double click ends in; the tests call it)
    pub fn import_file(&mut self, ctrl: usize, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.import_file_from(ctrl, path, false, cx);
    }

    /// `import_file`; `server`: the file is the core's own (a pick in the program's dialog): nothing is uploaded
    pub fn import_file_from(&mut self, ctrl: usize, path: std::path::PathBuf, server: bool, cx: &mut Context<Self>) {
        let pending = self.host.update(cx, |h, _| if server { h.import_server(path) } else { h.import(path) });
        match pending {
            Pending::Ready(Ok(res)) => self.file_imported(ctrl, res, cx),
            Pending::Ready(Err(_)) => {}
            // over the network the answer comes later: the host hands it over (`PortHost::take_imported`)
            Pending::Waiting(id) => self.imports.push((id, ctrl)),
        }
    }

    fn file_imported(&mut self, ctrl: usize, res: lm_port::Resource, cx: &mut Context<Self>) {
        let c = &self.spec.controls[ctrl];
        let Kind::Button(b) = &c.kind else { return };
        let Some(field) = b.file_field else { return };
        let mut ops = vec![self.field_op(field, Value::resource(res))];
        if let Bind::Choice { field: choice, key } = b.bind {
            ops.push(self.field_op(choice, Value::text(key)));
        }
        let label = Label::new(c.name.key);
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.apply(label, ops));
        });
        cx.notify();
    }

    /// The imports answered since the last frame (the client's port answers them in a later pump)
    fn collect_imports(&mut self, cx: &mut Context<Self>) {
        let waiting = std::mem::take(&mut self.open_imports);
        for (id, ctrl, field) in waiting {
            match self.host.update(cx, |h, _| h.take_imported(id)) {
                Some(Ok(res)) => self.field_imported(ctrl, field, res, cx),
                Some(Err(_)) => {}
                None => self.open_imports.push((id, ctrl, field)),
            }
        }
        if self.imports.is_empty() {
            return;
        }
        let waiting = std::mem::take(&mut self.imports);
        for (id, ctrl) in waiting {
            match self.host.update(cx, |h, _| h.take_imported(id)) {
                Some(Ok(res)) => self.file_imported(ctrl, res, cx),
                Some(Err(_)) => {}
                None => self.imports.push((id, ctrl)),
            }
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32, ev: &MouseMoveEvent, inside: bool, cx: &mut Context<Self>) {
        if self.graph.is_some() {
            self.graph_move(x, y, cx);
            return;
        }
        if self.surf.is_some() {
            self.surface_to(x, y, cx);
            return;
        }
        if self.marker.is_some() {
            self.marker_move(x, cx);
            return;
        }
        if self.drag.is_some() {
            self.drag_to(y, ev.modifiers.shift, cx);
            return;
        }
        if inside && ev.pressed_button.is_none() {
            let over = self.control_at(x, y, cx);
            // (a surface that reads the mouse: the spectrum's cursor)
            let now = over.filter(|i| matches!(&self.spec.controls[*i].kind, Kind::Surface(_))).map(|i| {
                let c = &self.spec.controls[i];
                (i, x - c.x, y - c.y)
            });
            if now != self.cursor {
                self.cursor = now;
                cx.notify();
            }
            self.hover(over, cx);
            self.hover_handle(over, x, y, cx);
        } else if !inside {
            if self.cursor.take().is_some() {
                cx.notify();
            }
            self.hover(None, cx);
            self.hover_handle(None, x, y, cx);
        }
    }

    /// The handle of the surface under the mouse (the Eq's, which show their info box)
    fn hover_handle(&mut self, over: Option<usize>, x: f32, y: f32, cx: &mut Context<Self>) {
        let found = over.and_then(|ctrl| {
            let c = &self.spec.controls[ctrl];
            let (lx, ly) = (x - c.x, y - c.y);
            let frame = self.display_frame(cx);
            self.with_surface(ctrl, &frame, None, cx, |s, sc| {
                let handles = s.handles.map(|h| h(sc)).unwrap_or_default();
                handles
                    .iter()
                    .enumerate()
                    .map(|(i, h)| (i, (h.x - lx).hypot(h.y - ly)))
                    .filter(|(_, d)| *d <= s.grab)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| (ctrl, i))
            })
            .flatten()
        });
        if self.surf_hover != found {
            self.surf_hover = found;
            cx.notify();
        }
    }

    fn mouse_up(&mut self, x: f32, y: f32, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if ev.button != MouseButton::Left {
            return;
        }
        self.end_drag(cx);
        self.note_off(cx);
        self.graph_up(cx);
        self.surface_up(cx);
        self.marker_up(cx);
        if let Some(i) = self.pressed
            && let Kind::Button(b) = &self.spec.controls[i].kind
            && let Bind::Momentary { .. } = b.bind
        {
            self.set(i, Value::real(0.0).unwrap_or_default(), cx);
        }
        self.pressed = None;
        if let Some(from) = self.linking.take()
            && let Some(to) = self.control_at(x, y, cx)
            && to != from
            && matches!(self.spec.controls[to].target(), Target::Param(_))
        {
            let (a, b) = (self.spec.controls[from].target().key(), self.spec.controls[to].target().key());
            let params = Value::object([
                ("node", Value::text(self.node.to_string())),
                ("param", Value::text(a)),
                ("to_node", Value::text(self.node.to_string())),
                ("to_param", Value::text(b)),
            ]);
            self.host.update(cx, |h, _| {
                h.report(|pt| pt.run_action("modulator.link".into(), params));
            });
        }
        if let Some((from, v)) = self.carried.take()
            && let Some(to) = self.control_at(x, y, cx)
            && to != from
            && matches!(self.spec.controls[to].target(), Target::Param(_))
        {
            // Shift+drag dropped on another control: it takes the value (`dropEvent`, "float_value")
            self.set(to, Value::real(v).unwrap_or_default(), cx);
        }
    }

    fn scroll(&mut self, x: f32, y: f32, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(ctrl) = self.control_at(x, y, cx) else { return };
        if let Kind::Fader(_) = &self.spec.controls[ctrl].kind {
            self.fader_wheel(ctrl, ev, cx);
            return;
        }
        if let Kind::List(l) = &self.spec.controls[ctrl].kind {
            let (_, entries) = self.list_entries(cx);
            let max = entries.len().saturating_sub((l.h / l.row) as usize);
            let down = match ev.delta {
                ScrollDelta::Lines(d) => d.y < 0.0,
                ScrollDelta::Pixels(d) => d.y < px(0.),
            };
            let at = self.list_scroll.get(&ctrl).copied().unwrap_or(0);
            let to = if down { (at + 3).min(max) } else { at.saturating_sub(3) };
            self.list_scroll.insert(ctrl, to);
            cx.notify();
            return;
        }
        if let Kind::Surface(s) = &self.spec.controls[ctrl].kind
            && let Some(wheel) = s.wheel_at
        {
            // the wheel anywhere over the surface, with the cursor's place (the oscilloscope's zoom)
            let lx = x - self.spec.controls[ctrl].x;
            let frame = self.display_frame(cx);
            let up = match ev.delta {
                ScrollDelta::Lines(d) => d.y > 0.0,
                ScrollDelta::Pixels(d) => d.y > px(0.),
            };
            let fine = ev.modifiers.control;
            let edits = self
                .with_surface(ctrl, &frame, None, cx, |_, sc| wheel(sc, lx, if up { 1.0 } else { -1.0 }, fine))
                .unwrap_or_default();
            self.apply_surface_edits(ctrl, edits, cx);
            return;
        }
        if let Kind::Surface(s) = &self.spec.controls[ctrl].kind
            && let Some(wheel) = s.wheel_edit
        {
            // the wheel over a handle (`EqHandle::wheelEvent`): the nearest within reach
            let c = &self.spec.controls[ctrl];
            let (lx, ly) = (x - c.x, y - c.y);
            let frame = self.display_frame(cx);
            let up = match ev.delta {
                ScrollDelta::Lines(d) => d.y > 0.0,
                ScrollDelta::Pixels(d) => d.y > px(0.),
            };
            let fine = ev.modifiers.control;
            let grab = s.grab.min(12.0);
            let edits = self
                .with_surface(ctrl, &frame, None, cx, |s, sc| {
                    let handles = s.handles.map(|h| h(sc)).unwrap_or_default();
                    let near = handles
                        .iter()
                        .enumerate()
                        .map(|(i, h)| (i, (h.x - lx).hypot(h.y - ly)))
                        .filter(|(_, d)| *d <= grab)
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    near.map(|(i, _)| wheel(sc, i, if up { 1.0 } else { -1.0 }, fine)).unwrap_or_default()
                })
                .unwrap_or_default();
            self.apply_surface_edits(ctrl, edits, cx);
            return;
        }
        if let Kind::Surface(s) = &self.spec.controls[ctrl].kind
            && s.tag & crate::spec::SURFACE_ZOOM != 0
        {
            // a zoom of the panel's own (the compressor's dB range): up lowers it
            let up = match ev.delta {
                ScrollDelta::Lines(d) => d.y > 0.0,
                ScrollDelta::Pixels(d) => d.y > px(0.),
            };
            let (_, step, largest) = crate::spec::zoom_of(s.tag);
            let now = self.zoom_of_ctrl(ctrl, s.tag);
            let next = (now + if up { -step } else { step }).clamp(step, largest.max(step));
            self.zooms.insert(ctrl, next);
            cx.notify();
            return;
        }
        if let Kind::Surface(s) = &self.spec.controls[ctrl].kind
            && s.peaks.is_some()
        {
            // (a view with markers shows the whole resource: it does not zoom)
            if s.markers.is_some() {
                return;
            }
            // `AudioFileProcessorWaveView::wheelEvent`: up zooms out
            let up = match ev.delta {
                ScrollDelta::Lines(d) => d.y > 0.0,
                ScrollDelta::Pixels(d) => d.y > px(0.),
            };
            self.wave_zoom(ctrl, up, cx);
            return;
        }
        if let Kind::Combo(cb) = &self.spec.controls[ctrl].kind {
            // `ComboBox::wheelEvent`: down selects the next choice, up the previous
            let down = match ev.delta {
                ScrollDelta::Lines(d) => d.y < 0.0,
                ScrollDelta::Pixels(d) => d.y < px(0.),
            };
            let v = self.field(cb.field, cx);
            let i = cb.items.iter().position(|it| v.as_text() == Some(it.key)).unwrap_or(0);
            // the next choice that can be chosen (a dimmed one is skipped)
            let open = |j: &usize| !cb.disabled.contains(&cb.items[*j].key);
            let next = if down { (i + 1..cb.items.len()).find(open) } else { (0..i).rev().find(open) };
            if let Some(j) = next {
                self.set(ctrl, Value::text(cb.items[j].key), cx);
            }
            return;
        }
        if !matches!(&self.spec.controls[ctrl].kind, Kind::Knob(_) | Kind::Lcd(_) | Kind::Slider(_))
            && !matches!(&self.spec.controls[ctrl].kind, Kind::Surface(s) if s.wheel)
        {
            return;
        }
        let notches = match ev.delta {
            ScrollDelta::Lines(d) => {
                let v = if d.y != 0.0 { d.y } else { d.x };
                if v == 0.0 { 0 } else { v.signum() as i32 }
            }
            ScrollDelta::Pixels(d) => {
                let v = if d.y != px(0.) { d.y } else { d.x };
                self.scroll_acc += v.as_f32();
                let n = (self.scroll_acc / PIXELS_PER_NOTCH).trunc();
                self.scroll_acc -= n * PIXELS_PER_NOTCH;
                n as i32
            }
        };
        if notches == 0 {
            return;
        }
        let m = ev.modifiers;
        let steps = wheel_steps(m);
        let r = self.range(ctrl);
        let key = self.spec.controls[ctrl].target().key();
        let mut v = self.param(key, cx);
        for _ in 0..notches.unsigned_abs() {
            v = r.wheel(v, notches > 0, steps);
        }
        self.set(ctrl, Value::real(v).unwrap_or_default(), cx);
        self.show_float(ctrl, Some(WHEEL_SHOW), cx);
    }

    /// `Fader::wheelEvent`: a dB a notch (Shift 3, Ctrl 0.1, Alt none)
    /// The parameters a surface's wheel moved, as one undo step (held to their ranges)
    fn apply_surface_edits(&mut self, ctrl: usize, edits: Vec<(&'static str, f64)>, cx: &mut Context<Self>) {
        if edits.is_empty() {
            return;
        }
        let label = Label::new(self.spec.controls[ctrl].name.key);
        let node = self.node;
        let mut ops = Vec::new();
        for (k, v) in &edits {
            let (lo, hi) =
                self.schema.as_ref().and_then(|s| s.find_param(k)).map_or((f64::MIN, f64::MAX), |p| (p.min, p.max));
            if let Some(op) = self.param_op(k, widgets::fit_between(*v, lo, hi)) {
                ops.push(op);
            }
        }
        self.host.update(cx, |h, _| {
            for (k, v) in &edits {
                h.port_mut().param_write(node, k, *v as f32);
            }
            h.report(|pt| pt.apply(label, ops));
        });
        cx.notify();
    }

    fn fader_wheel(&mut self, ctrl: usize, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let up = match ev.delta {
            ScrollDelta::Lines(d) => d.y > 0.0,
            ScrollDelta::Pixels(d) => d.y > px(0.),
        };
        let m = ev.modifiers;
        let Kind::Fader(f) = &self.spec.controls[ctrl].kind else { return };
        // a notch is a dB on a linear or dB fader; the parameter's own unit otherwise (`notch`)
        let notch = if f.linear { 1.0 } else { f.notch };
        let step = if m.alt {
            return;
        } else if m.shift {
            3.0 * notch
        } else if m.control {
            0.1 * notch
        } else {
            notch
        };
        let delta = if up { step } else { -step };
        self.wake(ctrl, cx);
        let r = self.range(ctrl);
        let v = self.param(f.param, cx);
        let nv = if f.linear {
            if v <= 0.0 {
                if delta > 0.0 { widgets::db_to_amp(widgets::FADER_MIN_DB) } else { 0.0 }
            } else {
                let db = widgets::amp_to_db(v) + delta;
                if db < widgets::FADER_MIN_DB { 0.0 } else { widgets::db_to_amp(db) }
            }
        } else {
            widgets::fit_between(v + delta, r.min, r.max)
        };
        self.set(ctrl, Value::real(nv).unwrap_or_default(), cx);
        self.show_float(ctrl, Some(WHEEL_SHOW), cx);
    }

    // --- the value entry (`enterValue`)

    fn open_entry(&mut self, ctrl: usize, window: &mut Window, cx: &mut Context<Self>) {
        let c = &self.spec.controls[ctrl];
        let v = self.param(c.target().key(), cx);
        let r = self.range(ctrl);
        let text = match self.volume_of(ctrl) {
            Some(zero) => {
                let ratio = r.rounded(v).abs() / zero;
                let db = if ratio > 0.0 { 20.0 * ratio.log10() } else { -96.0 };
                format!("{db:.2}")
            }
            _ => format!("{:.*}", r.digits(), r.rounded(v)),
        };
        self.float = None;
        self.entry = Some(Entry { ctrl, text, selected: true });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn entry_bounds(&self, ctrl: usize) -> (f64, f64) {
        let r = self.range(ctrl);
        match self.volume_of(ctrl) {
            Some(zero) => {
                let magnitude = r.max.max(r.min.abs());
                (-96.0, 20.0 * (magnitude / zero).log10())
            }
            _ => (r.min, r.max),
        }
    }

    /// Applies the typed value: a number (comma or point), within the bounds; a volume knob's in dBFS
    pub fn commit_entry(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.entry.take() else { return };
        let Ok(typed) = e.text.trim().replace(',', ".").parse::<f64>() else {
            cx.notify();
            return;
        };
        let (lo, hi) = self.entry_bounds(e.ctrl);
        let typed = widgets::fit_between(typed, lo, hi);
        let value = match self.volume_of(e.ctrl) {
            Some(zero) => {
                let key = self.spec.controls[e.ctrl].target().key();
                let sign = if self.param(key, cx) < 0.0 { -1.0 } else { 1.0 };
                if typed <= -96.0 { 0.0 } else { sign * 10f64.powf(typed / 20.0) * zero }
            }
            _ => typed,
        };
        self.set(e.ctrl, Value::real(value).unwrap_or_default(), cx);
    }

    /// The field a text editor edits now: its view's
    fn text_field(&self, ctrl: usize) -> Option<&'static str> {
        match &self.spec.controls[ctrl].kind {
            Kind::TextEdit(t) => t.fields.get((self.view as usize).min(t.fields.len().saturating_sub(1))).copied(),
            _ => None,
        }
    }

    /// A key typed in the text editor: a character is appended, Backspace removes the last, Enter and Escape leave
    fn type_in_editor(&mut self, ctrl: usize, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(field) = self.text_field(ctrl) else { return };
        let mut text = self.field(field, cx).as_text().unwrap_or("").to_owned();
        let m = ev.keystroke.modifiers;
        match ev.keystroke.key.as_str() {
            "escape" | "enter" => {
                self.editing = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "backspace" => {
                text.pop();
            }
            _ => match ev.keystroke.key_char.as_deref() {
                Some(ch) if !m.control && !m.platform && ch.chars().all(|c| !c.is_control()) => text.push_str(ch),
                _ => return,
            },
        }
        let label = Label::new(self.spec.controls[ctrl].name.key);
        let op = self.field_op(field, Value::text(text));
        self.host.update(cx, |h, _| {
            h.report(|pt| pt.apply(label, vec![op]));
        });
        cx.stop_propagation();
        cx.notify();
    }

    fn key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(ctrl), None) = (self.editing, &self.entry) {
            self.type_in_editor(ctrl, ev, cx);
            return;
        }
        let Some(e) = &mut self.entry else {
            if ev.keystroke.key == "escape" && self.menu.take().is_some() {
                cx.notify();
            }
            return;
        };
        match ev.keystroke.key.as_str() {
            "enter" => self.commit_entry(cx),
            "escape" => self.entry = None,
            "backspace" => {
                if std::mem::take(&mut e.selected) {
                    e.text.clear();
                } else {
                    e.text.pop();
                }
            }
            _ => {
                if let Some(ch) = ev.keystroke.key_char.as_deref()
                    && !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.platform
                    && ch.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+'))
                {
                    if std::mem::take(&mut e.selected) {
                        e.text.clear();
                    }
                    e.text.push_str(ch);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    // --- the menu (F-CTL-005)

    /// The menu's entries for a control, with whether each is enabled
    pub fn menu_items(&self, ctrl: usize, cx: &App) -> Vec<(MenuItem, bool)> {
        if self.is_midi_push(ctrl) {
            // a push button has no value to reset, copy or modulate: its menu is its MIDI mapping
            return vec![
                (MenuItem::MidiLearn, true),
                (MenuItem::MidiForget, self.mappings(ctrl, cx) > 0),
                (MenuItem::MidiBinding, true),
            ];
        }
        let c = &self.spec.controls[ctrl];
        let param = matches!(c.target(), Target::Param(_));
        let mut items = vec![(MenuItem::Reset, true)];
        if param {
            items.push((MenuItem::Copy, true));
            items.push((MenuItem::Paste, clipboard().is_some()));
        }
        items.push((MenuItem::MidiLearn, true));
        items.push((MenuItem::MidiForget, self.mappings(ctrl, cx) > 0));
        items.push((MenuItem::MidiBinding, true));
        if param {
            items.push((MenuItem::Modulate, true));
            if self.modulator_target(ctrl, cx).is_some() {
                items.push((MenuItem::Unmodulate, true));
            }
        }
        if param {
            if self.lane(ctrl, cx).is_some() {
                items.push((MenuItem::RemoveLane, true));
            } else {
                items.push((MenuItem::AddLane, self.owner(cx).is_some()));
            }
        }
        if matches!(c.kind, Kind::Knob(_)) {
            items.push((MenuItem::ToggleLog, true));
        }
        if matches!(&c.kind, Kind::Knob(k) if k.sync.is_some()) {
            items.extend((0..SYNC_NOTES.len()).map(|i| (MenuItem::Sync(i), true)));
        }
        items
    }

    fn menu_label(&self, ctrl: usize, item: MenuItem, cx: &App) -> String {
        let c = &self.spec.controls[ctrl];
        let current = self.value_text(ctrl, cx);
        match item {
            MenuItem::Reset => {
                let d = self.default_of(c.target());
                let shown = match (&c.kind, d.as_real()) {
                    (Kind::Knob(k), Some(v)) if k.volume => widgets::volume_text(v, k.zero_dbfs),
                    (Kind::Knob(k), Some(v)) => format!("{}{}", widgets::qt_number(v), unit(k.unit)),
                    (_, Some(v)) => widgets::qt_number(v),
                    (_, None) => d.as_text().map(str::to_owned).unwrap_or_default(),
                };
                Text::new("&Reset (%1)").show().replace("%1", &shown).replace('&', "")
            }
            MenuItem::Copy => Text::new("&Copy value (%1)").show().replace("%1", &current).replace('&', ""),
            MenuItem::Paste => match clipboard() {
                Some(v) => Text::new("&Paste value (%1)").show().replace("%1", &widgets::qt_number(v)).replace('&', ""),
                None => Text::new("&Paste value").show().replace('&', ""),
            },
            MenuItem::MidiLearn => Text::new("MIDI learn").show(),
            MenuItem::MidiForget => Text::new("Remove MIDI mapping").show(),
            MenuItem::MidiBinding => Text::new("MIDI binding…").show(),
            MenuItem::Modulate => Text::new("Modulate…").show(),
            MenuItem::Unmodulate => Text::new("Remove modulation").show(),
            MenuItem::AddLane => Text::new("Add automation lane").show(),
            MenuItem::RemoveLane => Text::new("Remove automation lane").show(),
            MenuItem::ToggleLog => {
                if self.range(ctrl).log { Text::new("Set linear") } else { Text::new("Set logarithmic") }.show()
            }
            MenuItem::Sync(i) => {
                let on = matches!(&c.kind, Kind::Knob(k) if k.sync.is_some_and(|f| self.field(f, cx).as_text() == Some(SYNC_NOTES[i].0)));
                format!("{}{}", if on { "✓ " } else { "" }, Text::new(SYNC_NOTES[i].1).show())
            }
        }
    }

    /// Runs a menu entry
    pub fn run_menu(&mut self, ctrl: usize, item: MenuItem, cx: &mut Context<Self>) {
        self.menu = None;
        let c = &self.spec.controls[ctrl];
        let t = c.target();
        match item {
            MenuItem::Reset => self.reset(ctrl, t, cx),
            MenuItem::Copy => {
                let v = self.param(t.key(), cx);
                if let Ok(mut c) = CLIPBOARD.lock() {
                    *c = Some(v);
                }
            }
            MenuItem::Paste => {
                if let Some(v) = clipboard() {
                    self.set(ctrl, Value::real(v).unwrap_or_default(), cx);
                }
            }
            MenuItem::MidiLearn => {
                // the next controller moved becomes the source (I-21.2); the session shows the learning and its end
                let target = self.map_target(ctrl);
                // a momentary button's mapping holds its parameter while the key or the press is down
                let button = matches!(push_bind(&self.spec.controls[ctrl].kind), Some(Bind::Momentary { .. }))
                    .then_some(Button::Momentary);
                self.host.update(cx, |h, _| {
                    h.report(|pt| pt.midi_learn_button(target, MapScope::Project, button));
                });
            }
            MenuItem::MidiForget => {
                let target = self.map_target(ctrl);
                self.host.update(cx, |h, _| {
                    h.report(|pt| pt.unmap(&target, MapScope::Project));
                });
            }
            MenuItem::MidiBinding => cx.emit(PanelEvent::OpenBinding(self.map_target(ctrl))),
            MenuItem::Modulate => cx.emit(PanelEvent::OpenModulator(self.map_target(ctrl))),
            MenuItem::Unmodulate => {
                if let Some(target) = self.modulator_target(ctrl, cx) {
                    let params = Value::object([("target", Value::text(target.to_string()))]);
                    self.host.update(cx, |h, _| {
                        h.report(|pt| pt.run_action("modulator.remove_target".into(), params));
                    });
                }
            }
            MenuItem::AddLane => {
                if let Some(owner) = self.owner(cx) {
                    let lane = Value::object([
                        (
                            "target",
                            Value::object([
                                ("node", Value::text(self.node.to_string())),
                                ("param", Value::text(t.key())),
                            ]),
                        ),
                        ("points", Value::empty_list()),
                    ]);
                    let op = EditOp::Insert {
                        temp: 1,
                        parent: Ref::Id(owner),
                        list: "automation".into(),
                        index: usize::MAX,
                        node: lane,
                    };
                    let op = self.at_end(op, owner, cx);
                    let label = Label::new("Add automation lane");
                    self.host.update(cx, |h, _| {
                        h.report(|pt| pt.apply(label, vec![op]));
                    });
                }
            }
            MenuItem::RemoveLane => {
                if let Some(id) = self.lane(ctrl, cx) {
                    let label = Label::new("Remove automation lane");
                    self.host.update(cx, |h, _| {
                        h.report(|pt| pt.apply(label, vec![EditOp::Remove { id: Ref::Id(id) }]));
                    });
                }
            }
            MenuItem::ToggleLog => {
                if !self.toggled_log.remove(&t) {
                    self.toggled_log.insert(t);
                }
            }
            MenuItem::Sync(i) => {
                if let Kind::Knob(KnobSpec { sync: Some(field), .. }) = &c.kind {
                    let op = self.field_op(field, Value::text(SYNC_NOTES[i].0));
                    let label = Label::new("Tempo Sync");
                    self.host.update(cx, |h, _| {
                        h.report(|pt| pt.apply(label, vec![op]));
                    });
                }
            }
        }
        cx.notify();
    }

    fn at_end(&self, op: EditOp, owner: NodeId, cx: &App) -> EditOp {
        let n = self.host.read(cx).port().find(owner).and_then(|o| o.get("automation").map(Value::len)).unwrap_or(0);
        match op {
            EditOp::Insert { temp, parent, list, node, .. } => EditOp::Insert { temp, parent, list, index: n, node },
            other => other,
        }
    }

    /// Whether a control is a push button that MIDI can drive: a momentary one (its parameter, held while the key or
    /// the controller's press is down) or an action (run on the press). Press, view and open buttons are not mappable:
    /// a press is a closure with no name a mapping could hold, a view is panel-local state the session does not see,
    /// and an open button asks for a file with the system's dialog.
    fn is_midi_push(&self, ctrl: usize) -> bool {
        matches!(
            push_bind(&self.spec.controls[ctrl].kind),
            Some(Bind::Momentary { .. } | Bind::Action { .. })
        )
    }

    /// The control as a MIDI mapping's target (I-21.2): its parameter, or its field by path
    pub fn map_target(&self, ctrl: usize) -> MapTarget {
        let node = NodeRef::Id(self.node);
        if let Some(Bind::Action { action }) = push_bind(&self.spec.controls[ctrl].kind) {
            // the action of the button, on this plugin's node, as the click runs it (`click_button`)
            let params = Value::object([("node", Value::text(self.node.to_string()))]);
            return MapTarget::Action { id: action.into(), params, value_into: None };
        }
        match self.spec.controls[ctrl].target() {
            Target::Param(k) => MapTarget::Param { node, key: k.to_owned() },
            Target::Field(k) => MapTarget::Field { node, path: vec![PathStep::key("state"), PathStep::key(k)] },
        }
    }

    /// The target node of the modulator that moves this control, if one does
    fn modulator_target(&self, ctrl: usize, cx: &App) -> Option<NodeId> {
        let Target::Param(key) = self.spec.controls[ctrl].target() else { return None };
        let node = self.node.to_string();
        let mut found = None;
        self.host.read(cx).port().root().walk(&mut |_, v| {
            if found.is_some() {
                return;
            }
            let hit = v.get("node").and_then(Value::as_text) == Some(node.as_str())
                && v.get("param").and_then(Value::as_text) == Some(key)
                && v.get("amount").is_some();
            if hit {
                found = v.get("id").and_then(Value::as_text).and_then(|t| NodeId::parse(t).ok());
            }
        });
        found
    }

    /// The project's mappings that move this control
    fn mappings(&self, ctrl: usize, cx: &App) -> usize {
        let want = self.map_target(ctrl);
        let root = self.host.read(cx).port().root().clone();
        let Some(list) = root.get("midiMap") else { return 0 };
        list.items().filter_map(|m| Mapping::from_value(m).ok()).filter(|m| m.target == want).count()
    }

    /// The track, channel or master whose subtree holds this plugin: where its automation lanes live (I-21.5)
    fn owner(&self, cx: &App) -> Option<NodeId> {
        let root = self.host.read(cx).port().root().clone();
        let me = self.node.to_string();
        let mut found = None;
        let mut owners: Vec<(Vec<PathStep>, NodeId)> = Vec::new();
        root.walk(&mut |path, v| {
            if v.get("automation").is_some_and(Value::is_list)
                && let Some(id) = v.get("id").and_then(Value::as_text).and_then(|s| NodeId::parse(s).ok())
            {
                owners.push((path.to_vec(), id));
            }
            if v.get("plugin").is_some() && v.get("id").and_then(Value::as_text) == Some(me.as_str()) {
                found = Some(path.to_vec());
            }
        });
        let at = found?;
        owners.into_iter().filter(|(p, _)| at.starts_with(p)).max_by_key(|(p, _)| p.len()).map(|(_, id)| id)
    }

    /// The automation lane of this control's parameter, if there is one
    fn lane(&self, ctrl: usize, cx: &App) -> Option<NodeId> {
        let Target::Param(key) = self.spec.controls[ctrl].target() else { return None };
        let owner = self.owner(cx)?;
        let o = self.host.read(cx).port().find(owner)?;
        let me = self.node.to_string();
        o.get("automation")?.items().find_map(|l| {
            let t = l.get("target")?;
            (t.get("node").and_then(Value::as_text) == Some(me.as_str())
                && t.get("param").and_then(Value::as_text) == Some(key))
            .then(|| l.get("id").and_then(Value::as_text).and_then(|s| NodeId::parse(s).ok()))
            .flatten()
        })
    }

    // --- drawing

    /// The image of a control in its present state, at the screen's scale (cached by the state)
    /// Draws the panel `zoom` times its size (its controls answer the mouse where they are drawn)
    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(0.25, 4.0);
        if zoom != self.zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    fn control_image(&mut self, ctrl: usize, scale: f32, cx: &App) -> Arc<RenderImage> {
        let c = &self.spec.controls[ctrl];
        let (w, h) = c.size();
        let (state_key, draw): (u64, Draw) = match &c.kind {
            Kind::Knob(k) => {
                let r = self.range(ctrl);
                let angle = r.angle(self.param(k.param, cx));
                let center = r.angle(r.center);
                let style = k.style.clone();
                if rotates_as_sprite(&k.style) {
                    // B3: the line is drawn once, pointing up (angle 0), and `paint` turns the picture by the
                    // angle with a sprite transformation: no new image per degree
                    let key = k.style.cache_key() ^ 0x5eed_0b3;
                    return self.cache_image(ctrl, key, scale, Box::new(move |cv| widgets::draw_knob(cv, &style, 0, center, true)));
                }
                let key =
                    k.style.cache_key() ^ ((angle as i64 + 1000) as u64) << 20 ^ ((center as i64 + 1000) as u64) << 40;
                (key, Box::new(move |cv| widgets::draw_knob(cv, &style, angle, center, true)))
            }
            Kind::Button(b) => {
                let on = self.is_on(b.bind, cx) || self.pressed == Some(ctrl);
                let asset = if on { b.active } else { b.inactive };
                match widgets::wave_icon_of(asset.path) {
                    // the theme's wave icons are drawn as vectors
                    Some((name, lit)) => {
                        let name = name.to_owned();
                        (on as u64, Box::new(move |cv| widgets::draw_wave_icon(cv, &name, lit, w, h)))
                    }
                    None => (on as u64, Box::new(move |cv| cv.pixmap(assets::image(asset), 0.0, 0.0, false))),
                }
            }
            Kind::Toggle(t) => {
                let on = self.is_on(t.bind, cx) || self.pressed == Some(ctrl);
                let draw = t.draw;
                (on as u64, Box::new(move |cv| draw(cv, on)))
            }
            Kind::Led(l) => {
                let on = self.is_on(l.bind, cx);
                let color = l.color;
                (on as u64, Box::new(move |cv| widgets::draw_led(cv, color, on)))
            }
            Kind::Lcd(l) if l.frac > 0 => {
                let v = self.param(l.param, cx);
                let texts = widgets::lcd_float_texts(v, l.frac);
                let hsh = texts
                    .0
                    .bytes()
                    .chain(texts.1.bytes())
                    .fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64));
                let (sheet, whole, frac) = (l.sheet, l.digits, l.frac);
                (hsh, Box::new(move |cv| widgets::draw_lcd_float(cv, sheet, whole, frac, &texts, true)))
            }
            Kind::Lcd(l) => {
                let v = self.param(l.param, cx);
                let text = widgets::lcd_text(v, l.digits, l.leading_zero);
                let mut hsh = 0u64;
                for b in text.bytes() {
                    hsh = hsh.wrapping_mul(131).wrapping_add(b as u64);
                }
                let (sheet, digits) = (l.sheet, l.digits);
                (hsh, Box::new(move |cv| widgets::draw_lcd(cv, sheet, digits, &text, true)))
            }
            Kind::Graph(g) => {
                let mut samples = self.samples(ctrl, cx);
                let n = self.graph_len(ctrl, samples.len(), cx);
                samples.truncate(n);
                let cursor = self.graph.as_ref().filter(|d| d.ctrl == ctrl).map(|d| d.cursor);
                let mut h = std::hash::DefaultHasher::new();
                use std::hash::{Hash, Hasher};
                for v in &samples {
                    v.to_bits().hash(&mut h);
                }
                cursor.map(|(x, y)| (x.to_bits(), y.to_bits())).hash(&mut h);
                let g = g.clone();
                (h.finish(), Box::new(move |cv| widgets::draw_graph(cv, &g, &samples, cursor)))
            }
            Kind::Readout(_) => (0, Box::new(|_| {})),
            Kind::List(l) => {
                let (_, entries) = self.list_entries(cx);
                let scroll = self.list_scroll.get(&ctrl).copied().unwrap_or(0);
                let bank = self.field(l.bank, cx).as_int().unwrap_or(0);
                let program = self.field(l.program, cx).as_int().unwrap_or(0);
                let selected = entries.iter().position(|(b, p, _)| *b == bank && *p == program);
                let (rows, row, len) = ((l.h / l.row) as usize, l.row, entries.len());
                let mut hh = std::hash::DefaultHasher::new();
                use std::hash::{Hash, Hasher};
                (selected, scroll, len, entries.first().map(|e| e.2.clone())).hash(&mut hh);
                (
                    hh.finish(),
                    Box::new(move |cv| {
                        cv.fill_rect(0.0, 0.0, w, h, Rgba::rgb(0x23, 0x27, 0x2d));
                        for r in 0..rows {
                            let i = scroll + r;
                            if i >= len {
                                break;
                            }
                            let y = r as f32 * row;
                            if Some(i) == selected {
                                cv.fill_rect(0.0, y, w, row, Rgba::rgb(0x3d, 0x6f, 0xb0));
                            } else if r % 2 == 1 {
                                cv.fill_rect(0.0, y, w, row, Rgba::rgb(0x2a, 0x2f, 0x36));
                            }
                        }
                    }),
                )
            }
            Kind::TextEdit(_) => {
                // a thin outline while it has the keyboard
                let focused = self.editing == Some(ctrl);
                (
                    focused as u64,
                    Box::new(move |cv| {
                        if focused {
                            let col = Rgba::alpha(255, 144, 0, 200);
                            cv.fill_rect(0.0, 0.0, w, 1.0, col);
                            cv.fill_rect(0.0, h - 1.0, w, 1.0, col);
                            cv.fill_rect(0.0, 0.0, 1.0, h, col);
                            cv.fill_rect(w - 1.0, 0.0, 1.0, h, col);
                        }
                    }),
                )
            }
            Kind::Slider(s) => {
                let r = self.range(ctrl);
                let v = self.param(s.param, cx);
                let t = if r.max > r.min { ((v - r.min) / (r.max - r.min)).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let asset = match s.zero {
                    Some(z) if v == 0.0 => z,
                    _ => s.handle,
                };
                let img_h = assets::image(s.handle).height() as f32;
                // the handle's top is the track's point less half its height, as a whole pixel (`QWidget::move`)
                let coord = s.a + (s.b - s.a) * t;
                let top = (coord - img_h / 2.0).trunc() - c.y;
                (
                    ((top * 4.0) as i64 as u64) ^ (v == 0.0) as u64,
                    Box::new(move |cv| cv.pixmap(assets::image(asset), 0.0, top, false)),
                )
            }
            Kind::Fader(f) => {
                let r = self.range(ctrl);
                let value = self.param(f.param, cx);
                let peaks = f.meters.map(|(l, rr)| {
                    let frame = self.display_frame(cx);
                    let now = [frame.get(l).copied().unwrap_or(0.0), frame.get(rr).copied().unwrap_or(0.0)];
                    let now = now.map(|v| if v.is_nan() { 0.0 } else { v });
                    // the legacy meters fall by 1.07 each update, and a higher peak is taken at once
                    let old = self.meters.get(&ctrl).copied().unwrap_or([0.0; 2]);
                    let shown = [now[0].max(old[0] / 1.07), now[1].max(old[1] / 1.07)];
                    self.meters.insert(ctrl, shown);
                    (shown[0], shown[1])
                });
                let mut h = std::hash::DefaultHasher::new();
                use std::hash::{Hash, Hasher};
                value.to_bits().hash(&mut h);
                peaks.map(|(a, b)| ((a * 100.0) as i32, (b * 100.0) as i32)).hash(&mut h);
                let f = f.clone();
                (h.finish(), Box::new(move |cv| widgets::draw_fader(cv, &f, value, r.min, r.max, peaks)))
            }
            Kind::Surface(sf) => {
                let frame = if sf.live { self.display_frame(cx) } else { Vec::new() };
                // the frames of the last seconds, for a surface that scrolls them
                let now = std::time::Instant::now();
                // paused: no new frames, and the history is drawn at the time of the pause
                let paused = self.local(crate::spec::PAUSE).is_some_and(|v| v >= 0.5);
                let now = if paused {
                    *self.paused_at.get_or_insert(now)
                } else {
                    self.paused_at = None;
                    now
                };
                let fading = sf.tag & crate::spec::SURFACE_FADE != 0;
                let history: Vec<(f32, Vec<f32>)> = if fading && !frame.is_empty() {
                    // only the frames that changed, over the last 700 ms (at least the newest)
                    let h = self.history.entry(ctrl).or_default();
                    if h.back().is_none_or(|(_, f)| *f != frame) {
                        h.push_back((now, frame.clone()));
                    }
                    while h.len() > 1
                        && h.front().is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_millis(700))
                    {
                        h.pop_front();
                    }
                    h.iter().map(|(t, f)| (now.duration_since(*t).as_secs_f32() * 1000.0, f.clone())).collect()
                } else if sf.live && !frame.is_empty() {
                    let h = self.history.entry(ctrl).or_default();
                    if !paused {
                        h.push_back((now, frame.clone()));
                    }
                    while h.front().is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(6)) {
                        h.pop_front();
                    }
                    h.iter().map(|(t, f)| (now.duration_since(*t).as_secs_f32() * 1000.0, f.clone())).collect()
                } else {
                    Vec::new()
                };
                let bypass = self.bypassed(cx);
                let zoom = self.zoom_of_ctrl(ctrl, sf.tag);
                let hover = self.cursor.filter(|c| c.0 == ctrl).map(|c| (c.1, c.2));
                let peaks = self.waves.get(&ctrl).and_then(|w| w.block.clone());
                let window = self.waves.get(&ctrl).map_or((0.0, 1.0), |w| w.window);
                let rate = self.project_rate(cx);
                let active = self
                    .surf
                    .as_ref()
                    .filter(|d| d.ctrl == ctrl)
                    .map(|d| d.handle)
                    .or(self.surf_hover.filter(|h| h.0 == ctrl).map(|h| h.1));
                let range_of =
                    |k: &str| self.schema.as_ref().and_then(|s| s.find_param(k)).map_or((0.0, 1.0), |p| (p.min, p.max));
                let params: Vec<(&'static str, f64, (f64, f64))> =
                    sf.reads.iter().map(|k| (*k, self.param(k, cx), range_of(k))).collect();
                let fields: Vec<(&'static str, Value)> =
                    sf.field_reads.iter().map(|k| (*k, self.field(k, cx))).collect();
                // the panel's own values, in a fixed order (the picture is drawn again when one moves)
                let mut locals: Vec<(&'static str, f64)> = self.locals.iter().map(|(k, v)| (*k, *v)).collect();
                locals.sort_by(|a, b| a.0.cmp(b.0));
                let dragging = self.dragged_param();
                let mut h = std::hash::DefaultHasher::new();
                use std::hash::{Hash, Hasher};
                for (_, v, _) in &params {
                    v.to_bits().hash(&mut h);
                }
                for (_, v) in &fields {
                    format!("{v:?}").hash(&mut h);
                }
                for v in &frame {
                    v.to_bits().hash(&mut h);
                }
                active.hash(&mut h);
                bypass.hash(&mut h);
                zoom.to_bits().hash(&mut h);
                hover.map(|(x, y)| (x.to_bits(), y.to_bits())).hash(&mut h);
                for (k, v) in &locals {
                    k.hash(&mut h);
                    v.to_bits().hash(&mut h);
                }
                dragging.hash(&mut h);
                paused.hash(&mut h);
                if fading {
                    // a light that fades: drawn again every 33 ms while the last change is recent
                    if history.last().is_some_and(|(age, _)| *age < 700.0) {
                        (epoch_ms() / 33).hash(&mut h);
                    }
                    history.len().hash(&mut h);
                } else if !history.is_empty() {
                    // it scrolls with the time: a pixel is 6 ms
                    (epoch_ms() / 6).hash(&mut h);
                    history.len().hash(&mut h);
                }
                peaks.as_ref().map(|b| (b.level, b.from, b.pairs.len(), b.length)).hash(&mut h);
                (window.0.to_bits(), window.1.to_bits()).hash(&mut h);
                let sf = sf.clone();
                (
                    h.finish(),
                    Box::new(move |cv| {
                        let param = |k: &str| params.iter().find(|p| p.0 == k).map_or(0.0, |p| p.1);
                        let range = |k: &str| params.iter().find(|p| p.0 == k).map_or((0.0, 1.0), |p| p.2);
                        let field = |k: &str| fields.iter().find(|p| p.0 == k).map_or(Value::NULL, |p| p.1.clone());
                        let local = |k: &str| locals.iter().find(|p| p.0 == k).map(|p| p.1);
                        let sc = SurfaceCx {
                            w: sf.w,
                            h: sf.h,
                            param: &param,
                            field: &field,
                            frame: &frame,
                            active,
                            range: &range,
                            peaks: peaks.as_deref(),
                            window,
                            rate,
                            primary: sf.primary,
                            tag: sf.tag,
                            zoom,
                            history: &history,
                            press: (0.0, 0.0),
                            base: &param,
                            hover,
                            bypass,
                            local: &local,
                            dragging,
                        };
                        (sf.draw)(cv, &sc);
                    }),
                )
            }
            Kind::Combo(cb) => {
                let v = self.field(cb.field, cx);
                let i = cb.items.iter().position(|it| v.as_text() == Some(it.key));
                let icon = i.and_then(|i| cb.items[i].icon);
                let pressed = self.pressed == Some(ctrl) && self.menu.is_some();
                let w = cb.w;
                let gx = cb.gx;
                let skin = cb.skin;
                (
                    i.map_or(u64::MAX, |i| i as u64) ^ (pressed as u64) << 32,
                    Box::new(move |cv| {
                        if let Some(s) = skin {
                            (s.draw)(cv, w, s.h, s.tag);
                        } else if gx {
                            crate::gxwidgets::draw_selector(cv, w);
                        } else {
                            widgets::draw_combo(cv, w, icon.map(assets::image), pressed);
                        }
                    }),
                )
            }
        };
        self.cache_image(ctrl, state_key, scale, draw)
    }

    /// The cached image of `ctrl` for `state_key` at `scale`; `draw` rasterizes it when it is not there
    fn cache_image(&mut self, ctrl: usize, state_key: u64, scale: f32, draw: Draw) -> Arc<RenderImage> {
        let c = &self.spec.controls[ctrl];
        let (w, h) = c.size();
        let key = (ctrl, state_key ^ (scale.to_bits() as u64).rotate_left(7));
        if let Some(i) = self.images.get(&key) {
            return i;
        }
        IMAGES_RASTERIZED.with(|n| n.set(n.get() + 1));
        let mut canvas = Canvas::new(w, h, scale);
        draw(&mut canvas);
        let image = canvas.into_image();
        // one picture per state seen; a live display's frames never repeat, so they live for one frame only
        let transient = matches!(&self.spec.controls[ctrl].kind, Kind::Surface(sf) if sf.live)
            || matches!(&self.spec.controls[ctrl].kind, Kind::Fader(f) if f.meters.is_some());
        self.images.insert(key, Arc::clone(&image), transient);
        image
    }

    fn texts(&self, cx: &App) -> Vec<Txt> {
        let mut out = Vec::new();
        let base = |x: f32, y: f32, px: f32, text: String, color: u32, centered: bool| Txt {
            x,
            y,
            px,
            text,
            color,
            centered,
            top: false,
        };
        let frame = if self.spec.controls.iter().any(|c| matches!(&c.kind, Kind::Surface(s) if s.texts.is_some())) {
            self.display_frame(cx)
        } else {
            Vec::new()
        };
        for (ci, c) in self.spec.controls.iter().enumerate() {
            if !self.is_shown(c, cx) {
                continue;
            }
            let (w, h) = c.size();
            match &c.kind {
                Kind::Readout(r) => {
                    let v = self.field(r.field, cx);
                    let shown = readout_text(&v);
                    let (text, color) = if shown.is_empty() { (r.empty.show(), r.color) } else { (shown, r.color) };
                    out.push(Txt { x: c.x, y: c.y, px: r.px, text, color, centered: false, top: true });
                }
                Kind::Surface(sf) => {
                    if let Some(tf) = sf.texts {
                        let active = self.surf.as_ref().filter(|d| d.ctrl == ci).map(|d| d.handle);
                        let texts = self.with_surface(ci, &frame, active, cx, |_, sc| tf(sc)).unwrap_or_default();
                        for t in texts {
                            out.push(Txt {
                                x: c.x + t.x,
                                y: c.y + t.y,
                                px: t.px,
                                text: t.text,
                                color: t.color,
                                centered: t.centered,
                                top: false,
                            });
                        }
                    }
                }
                Kind::Fader(_) | Kind::Toggle(_) | Kind::Slider(_) => {}
                Kind::Knob(k) => {
                    if let Some(l) = &k.label {
                        // the legacy label: at the bottom of the widget, 2 pixels above its edge (`drawLabel`)
                        out.push(base(
                            c.x + w / 2.0,
                            c.y + h + 10.0 - 2.0,
                            theme::SMALL_FONT_PX,
                            l.show(),
                            0xffffff,
                            true,
                        ));
                    }
                }
                Kind::Led(l) => {
                    let t = l.text.show();
                    if !t.is_empty() {
                        // paintLegacy: a shadow (64, 64, 64) one pixel down-right, then white
                        out.push(base(c.x + w + 4.0, c.y + 11.0, theme::DEFAULT_FONT_PX, t.clone(), 0x404040, false));
                        out.push(base(c.x + w + 3.0, c.y + 10.0, theme::DEFAULT_FONT_PX, t, 0xffffff, false));
                    }
                }
                Kind::Lcd(l) => {
                    if let Some(t) = &l.label {
                        let t = t.show();
                        out.push(base(
                            c.x + w / 2.0 + 1.0,
                            c.y + h + 9.0,
                            theme::DEFAULT_FONT_PX,
                            t.clone(),
                            0x404040,
                            true,
                        ));
                        out.push(base(c.x + w / 2.0, c.y + h + 8.0, theme::DEFAULT_FONT_PX, t, 0xffffff, true));
                    }
                }
                Kind::Combo(cb) => {
                    let current = self.field(cb.field, cx);
                    if let (Some(skin), Some(item)) = (cb.skin, cb.items.iter().find(|i| current.as_text() == Some(i.key))) {
                        let (tx, ty, size) = (skin.text)(cb.w, skin.h, skin.tag);
                        out.push(base(c.x + tx, c.y + ty, size, item.text.show(), 0x000000, false));
                    } else if let (true, Some(item)) = (cb.gx, cb.items.iter().find(|i| current.as_text() == Some(i.key))) {
                        let (tx, ty) = crate::gxwidgets::selector_text_pos(cb.w);
                        out.push(base(c.x + tx, c.y + ty, 10.0, item.text.show(), crate::gxwidgets::ORANGE_HEX, true));
                    } else if let Some(item) = cb.items.iter().find(|i| current.as_text() == Some(i.key)) {
                        let tx = c.x + combo_text_x(item);
                        // `(height + fontMetrics.height) / 2 - 4`, the shadow one pixel down-right in (64, 64, 64)
                        let y = c.y + ((widgets::COMBO_HEIGHT + 15.0) / 2.0).floor() - 4.0;
                        let t = item.text.show();
                        out.push(base(tx + 1.0, y + 1.0, theme::DEFAULT_FONT_PX, t.clone(), 0x404040, false));
                        out.push(base(tx, y, theme::DEFAULT_FONT_PX, t, 0xe0e0e0, false));
                    }
                }
                Kind::TextEdit(t) => {
                    let field = self.text_field(ci).unwrap_or(t.fields[0]);
                    let mut text = self.field(field, cx).as_text().unwrap_or("").to_owned();
                    if self.editing == Some(ci) {
                        text.push('|');
                    }
                    // wrapped by the width (the font's average advance is about half its size)
                    let per = (((t.w - 8.0) / (t.px * 0.55)).floor() as usize).max(1);
                    let rows = (((t.h - 6.0) / (t.px + 2.0)).floor() as usize).max(1);
                    let chars: Vec<char> = text.chars().collect();
                    for (n, line) in chars.chunks(per).take(rows).enumerate() {
                        out.push(Txt {
                            x: c.x + 4.0,
                            y: c.y + 3.0 + n as f32 * (t.px + 2.0),
                            px: t.px,
                            text: line.iter().collect(),
                            color: t.color,
                            centered: false,
                            top: true,
                        });
                    }
                }
                Kind::List(l) => {
                    let (_, entries) = self.list_entries(cx);
                    let scroll = self.list_scroll.get(&ci).copied().unwrap_or(0);
                    let per = (((l.w - 12.0) / (theme::SMALL_FONT_PX * 0.55)).floor() as usize).max(1);
                    for r in 0..(l.h / l.row) as usize {
                        let Some((bank, program, name)) = entries.get(scroll + r) else { break };
                        let number = if *bank == 0 { format!("{program:03}") } else { format!("{bank}:{program}") };
                        out.push(Txt {
                            x: c.x + 6.0,
                            y: c.y + r as f32 * l.row + l.row - 4.0,
                            px: theme::SMALL_FONT_PX,
                            text: format!("{number} {name}").chars().take(per).collect(),
                            color: 0xd1d8e4,
                            centered: false,
                            top: false,
                        });
                    }
                }
                Kind::Button(_) | Kind::Graph(_) => {}
            }
        }
        for l in self.spec.labels.iter().filter(|l| l.view.is_none_or(|v| v == self.view)) {
            out.push(Txt { x: l.x, y: l.y, px: l.px, text: l.text.show(), color: l.color, centered: false, top: true });
        }
        out
    }
}

/// The last part of a path, as text
/// Ends the note a notes surface plays when the mouse button is let go anywhere in the window, or when the pointer moves
/// with no button down (it left the window while the note sounded, and the release came outside it). The window's
/// listeners see every event, so the note never stays on
fn note_guard<H: PortHost>(panel: WeakEntity<PluginPanel<H>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let up = panel.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    let panel = up.clone();
                    cx.defer(move |cx| {
                        let _ = panel.update(cx, |p, cx| p.note_off(cx));
                    });
                }
            });
            let moved = panel.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && ev.pressed_button.is_none() {
                    let panel = moved.clone();
                    cx.defer(move |cx| {
                        let _ = panel.update(cx, |p, cx| p.note_off(cx));
                    });
                }
            });
        },
    )
    .absolute()
    .size(px(0.))
}

fn m_shift(ev: &MouseDownEvent) -> bool {
    ev.modifiers.shift
}

/// The bind of a button or toggle (the push controls and the switches)
fn push_bind(kind: &Kind) -> Option<Bind> {
    match kind {
        Kind::Button(b) => Some(b.bind),
        Kind::Toggle(t) => Some(t.bind),
        _ => None,
    }
}

/// What a readout shows of a field: a resource's file name (its key is the file's content, so its name is the
/// last path part), a text, or a number
fn readout_text(v: &Value) -> String {
    if let Some(t) = v.as_text() {
        return t.rsplit(['/', '\\']).next().unwrap_or(t).to_owned();
    }
    if let Some(r) = v.as_resource() {
        // the file's name when the core kept it, else the content's hash: its first characters stand for the file
        if let Some(name) = r.name() {
            return name.to_owned();
        }
        return format!("{} {}", r.kind(), r.key().chars().take(8).collect::<String>());
    }
    String::new()
}

/// Where a combo box's text starts: after the icon (`tx = 5`, plus the icon's width and 3)
fn combo_text_x(item: &crate::spec::ComboItem) -> f32 {
    match item.icon {
        Some(a) => {
            let img = assets::image(a);
            let w = if img.height() > 16 {
                (img.width() as f32 * 16.0 / img.height() as f32).round()
            } else {
                img.width() as f32
            };
            5.0 + w + 3.0
        }
        None => 5.0,
    }
}

/// A text the panel paints: at its baseline (`top` false, as QPainter::drawText) or its top-left (a QLabel)
#[derive(Clone, Debug)]
struct Txt {
    x: f32,
    y: f32,
    px: f32,
    text: String,
    color: u32,
    centered: bool,
    top: bool,
}

/// A unit as the legacy hint writes it (`" " + tr("semitones")`): the word translated, the space kept
fn unit(u: &'static str) -> String {
    let word = u.trim_start();
    if word.chars().any(char::is_alphabetic) {
        format!("{}{}", &u[..u.len() - word.len()], crate::i18n::tr(word))
    } else {
        u.to_owned()
    }
}

fn clipboard() -> Option<f64> {
    CLIPBOARD.lock().ok().and_then(|c| *c)
}

/// The panel's own texts (menu, value entry), for the translation test
pub const TEXTS: &[&str] = &[
    "&Reset (%1)",
    "&Copy value (%1)",
    "&Paste value (%1)",
    "&Paste value",
    "MIDI learn",
    "Remove MIDI mapping",
    "MIDI binding…",
    "Add automation lane",
    "Remove automation lane",
    "Set linear",
    "Set logarithmic",
    "Set value",
    "Please enter a new value between %1 and %2:",
    "Please enter a new value between %1 dBFS and %2 dBFS:",
    "Cancel",
    "OK",
    "Open audio file",
    "No Sync",
    "Eight beats",
    "Whole note",
    "Half note",
    "Quarter note",
    "8th note",
    "16th note",
    "32nd note",
];

/// `FloatModelEditorBase::wheelEvent`: the notches of a whole sweep for the modifiers held
pub fn wheel_steps(m: Modifiers) -> f64 {
    if m.shift && !m.control && !m.alt {
        10.0
    } else if m.control && !m.shift && !m.alt {
        1000.0
    } else if m.alt && !m.shift && !m.control {
        2000.0
    } else {
        100.0
    }
}

impl<H: PortHost> std::fmt::Debug for PluginPanel<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginPanel")
            .field("plugin", &self.spec.plugin)
            .field("node", &self.node)
            .finish_non_exhaustive()
    }
}

impl<H: PortHost> gpui::EventEmitter<PanelEvent> for PluginPanel<H> {}

impl<H: PortHost> Focusable for PluginPanel<H> {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl<H: PortHost> Render for PluginPanel<H> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self._activation.is_none() {
            self._activation = Some(crate::host::guard_activation(self.host.clone(), window, cx));
        }
        if self._note_activation.is_none() {
            self._note_activation = Some(cx.observe_window_activation(window, |p: &mut Self, window, cx| {
                if !window.is_window_active() {
                    p.note_off(cx);
                }
            }));
        }
        let spec = self.spec;
        let z = self.zoom;
        let (w, h) = (spec.size.0 * z, spec.size.1 * z);
        // (the controls are rasterized at the zoom too, so they stay sharp)
        let scale = window.scale_factor() * z;
        let view = self.view;
        self.refresh_lists(cx);
        let waves_pending = self.refresh_waves(cx);
        if waves_pending {
            crate::pace::again(window, cx);
        }
        let shown: Vec<bool> = spec.controls.iter().map(|c| self.is_shown(c, cx)).collect();
        let live = spec.controls.iter().zip(&shown).any(|(c, s)| {
            *s && matches!(&c.kind, Kind::Surface(sf) if sf.live)
                || matches!(&c.kind, Kind::Fader(f) if *s && f.meters.is_some())
        });
        // (a live display moves only while its window is presented: `again` parks the view while it is covered or
        // minimized, and wakes it when the window is shown again)
        if live {
            crate::pace::again(window, cx);
        }
        self.images.begin_frame();
        let images: Vec<(Bounds<Pixels>, Arc<RenderImage>, Option<f32>)> = (0..spec.controls.len())
            .filter(|i| shown[*i] && !matches!(spec.controls[*i].kind, Kind::Readout(_)))
            .map(|i| {
                let c = &spec.controls[i];
                let (cw, ch) = c.size();
                let at = Bounds::new(point(px(c.x * z), px(c.y * z)), size(px(cw * z), px(ch * z)));
                let turn = match &c.kind {
                    Kind::Knob(k) if rotates_as_sprite(&k.style) => {
                        Some((self.range(i).angle(self.param(k.param, cx)) as f32).to_radians())
                    }
                    _ => None,
                };
                (at, self.control_image(i, scale, cx), turn)
            })
            .collect();
        let stale = self.images.take_stale();
        let texts = self.texts(cx);
        let weak = cx.entity().downgrade();

        let mut root = div()
            .id(SharedString::from(format!("panel-{}", spec.plugin)))
            .debug_selector(move || format!("panel-{}", spec.plugin))
            .track_focus(&self.focus)
            .when(self.entry.is_some() || self.editing.is_some(), |d| d.key_context(ENTRY_CONTEXT))
            .on_action(cx.listener(|p, _: &EntryCancel, _, cx| {
                if p.entry.take().is_some() || p.editing.take().is_some() {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|p, _: &EntrySelectAll, _, cx| {
                if let Some(e) = &mut p.entry {
                    e.selected = true;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .bg(rgb(spec.fill));
        if let Some(crate::spec::FileDrop::Action { action, field, extensions }) = spec.file_drop {
            root = root.on_drop(cx.listener(move |p, paths: &gpui::ExternalPaths, _, cx| {
                p.drop_files(action, field, extensions, paths.paths(), cx);
            }));
        }
        if let Some(bg) = spec.background_of(view) {
            root = root.child(img(bg.gpui_image()).absolute().top_0().left_0().w(px(w)).h(px(h)));
        }
        root = root.child(
            canvas(
                move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, cx| paint(bounds, hitbox, images, stale, texts, weak, z, window, cx),
            )
            .absolute()
            .top_0()
            .left_0()
            .w(px(w))
            .h(px(h)),
        );
        root = root.child(crate::host::release_guard(self.host.downgrade()));
        root = root.child(note_guard(cx.entity().downgrade()));
        // the controls' places, for the tests and the accessibility tree (no paint, no hitbox)
        // G2: these empty boxes exist only to carry a debug selector (test builds); in release they are layout nodes
        // with no paint and no handler, so they are not built
        if cfg!(any(test, debug_assertions)) {
            for c in spec.controls.iter().zip(&shown).filter(|(_, s)| **s).map(|(c, _)| c) {
                let (cw, ch) = c.size();
                let id = c.id;
                root = root.child(
                    div()
                        .absolute()
                        .left(px(c.x * z))
                        .top(px(c.y * z))
                        .w(px(cw * z))
                        .h(px(ch * z))
                        .debug_selector(move || id.to_string()),
                );
            }
        }
        if let Some(f) = &self.float {
            let c = &spec.controls[f.ctrl];
            let (cw, _) = c.size();
            root = root.child(
                div()
                    .absolute()
                    .left(px((c.x + cw) * z + 2.0))
                    .top(px(c.y * z))
                    .p(px(3.))
                    .bg(rgb(theme::FLOAT_BG))
                    .text_color(rgb(theme::FLOAT_TEXT))
                    .text_size(px(12.))
                    .whitespace_nowrap()
                    .debug_selector(|| "value-float".into())
                    .child(f.text.clone()),
            );
        }
        if let Some(m) = &self.menu {
            root = if m.choices {
                root.child(self.render_choices(m.ctrl, m.x * z, m.y * z, cx))
            } else {
                root.child(self.render_menu(m.ctrl, m.x * z, m.y * z, cx))
            };
        }
        if let Some(e) = &self.entry {
            root = root.child(self.render_entry(e.ctrl, &e.text, e.selected, cx));
        }
        root
    }
}

impl<H: PortHost> PluginPanel<H> {
    fn render_menu(&self, ctrl: usize, x: f32, y: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.spec.controls[ctrl];
        let items = self.menu_items(ctrl, cx);
        let mut menu = div()
            .id("control-menu")
            .debug_selector(|| "control-menu".into())
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .min_w(px(180.))
            .bg(rgb(theme::MENU_BG))
            .border_1()
            .border_color(rgb(theme::MENU_CAPTION))
            .text_size(px(12.))
            .text_color(rgb(theme::MENU_TEXT))
            .on_mouse_down_out(cx.listener(|p, _, _, cx| {
                p.menu = None;
                cx.notify();
            }))
            // the caption (`CaptionMenu`): the model's name
            .child(
                div()
                    .px(px(8.))
                    .py(px(3.))
                    .bg(rgb(theme::MENU_CAPTION))
                    .font_weight(FontWeight::BOLD)
                    .child(c.name.show()),
            );
        for (i, (item, enabled)) in items.into_iter().enumerate() {
            let label = self.menu_label(ctrl, item, cx);
            // G2: the selector's text is built only when a debug selector is compiled in (it is not in release)
            let name = menu_name(item);
            let mut row =
                div().id(("menu-item", i)).debug_selector(move || format!("menu-{name}")).px(px(8.)).py(px(3.)).child(label);
            if enabled {
                row = row.hover(|s| s.bg(rgb(theme::MENU_HOVER))).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        cx.stop_propagation();
                        p.run_menu(ctrl, item, cx);
                    }),
                );
            } else {
                row = row.text_color(rgb(theme::MENU_DISABLED));
            }
            menu = menu.child(row);
        }
        menu
    }

    /// A combo box's list (`ComboBox::mousePressEvent`'s QMenu): every choice with its icon; a click selects it
    fn render_choices(&self, ctrl: usize, x: f32, y: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let Kind::Combo(cb) = &self.spec.controls[ctrl].kind else { return div().into_any_element() };
        let current = self.field(cb.field, cx);
        let mut list = div()
            .id("combo-list")
            .debug_selector(|| "combo-list".into())
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .min_w(px(cb.w))
            .bg(rgb(theme::MENU_BG))
            .border_1()
            .border_color(rgb(theme::MENU_CAPTION))
            .text_size(px(theme::DEFAULT_FONT_PX))
            .text_color(rgb(theme::MENU_TEXT))
            .on_mouse_down_out(cx.listener(|p, _, _, cx| {
                p.menu = None;
                p.pressed = None;
                cx.notify();
            }));
        for (i, item) in cb.items.iter().enumerate() {
            let key = item.key;
            let on = current.as_text() == Some(key);
            let mut row = div()
                .id(("combo-item", i))
                .debug_selector(move || format!("choice-{key}"))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(2.))
                .hover(|s| s.bg(rgb(theme::MENU_HOVER)));
            if cb.disabled.contains(&key) {
                // a choice not yet available: dimmed, with "em breve", and no click
                row = row.text_color(rgb(theme::MENU_CAPTION)).child(item.text.show()).child(
                    div().text_size(px(theme::DEFAULT_FONT_PX - 2.0)).child(crate::i18n::tr("Coming soon")),
                );
                list = list.child(row);
                continue;
            }
            row = row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    p.menu = None;
                    p.pressed = None;
                    p.set(ctrl, Value::text(key), cx);
                }),
            );
            if on {
                row = row.bg(rgb(theme::MENU_CAPTION));
            }
            if let Some(icon) = item.icon {
                row = row.child(img(icon.gpui_image()).w(px(assets::image(icon).width() as f32)).h(px(16.)));
            }
            list = list.child(row.child(item.text.show()));
        }
        list.into_any_element()
    }

    fn render_entry(&self, ctrl: usize, text: &str, selected: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (lo, hi) = self.entry_bounds(ctrl);
        let volume = self.volume_of(ctrl).is_some();
        let prompt = if volume {
            Text::new("Please enter a new value between %1 dBFS and %2 dBFS:")
        } else {
            Text::new("Please enter a new value between %1 and %2:")
        }
        .show()
        .replace("%1", &widgets::qt_number(lo))
        .replace("%2", &widgets::qt_number(hi));
        // the panel's own size at its zoom: the popup is centered in it and never wider than it
        let (w, h) = (self.spec.size.0 * self.zoom, self.spec.size.1 * self.zoom);
        let pw = 240.0f32.min((w - 8.0).max(60.0));
        let ph = 74.0f32;
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(4.))
            .py(px(2.))
            .bg(rgb(theme::DIALOG_FIELD))
            .border_1()
            .border_color(rgb(theme::DIALOG_BORDER))
            .debug_selector(|| "value-entry-text".into())
            .child(if selected {
                div().bg(rgb(theme::MENU_CAPTION)).child(text.to_owned()).into_any_element()
            } else {
                div().child(format!("{text}|")).into_any_element()
            });
        let button = |id: &'static str, label: &'static str, sel: &'static str| {
            div()
                .id(id)
                .debug_selector(move || sel.into())
                .flex_none()
                .px(px(8.))
                .py(px(2.))
                .border_1()
                .border_color(rgb(theme::DIALOG_BORDER))
                .child(Text::new(label).show())
        };
        div()
            .id("value-entry")
            .debug_selector(|| "value-entry".into())
            .occlude()
            .absolute()
            .left(px(((w - pw) / 2.0).max(0.0)))
            .top(px(((h - ph) / 2.0).max(0.0)))
            .w(px(pw))
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .bg(rgb(theme::DIALOG_BG))
            .border_1()
            .border_color(rgb(theme::DIALOG_BORDER))
            .text_size(px(12.))
            .text_color(rgb(theme::DIALOG_TEXT))
            .child(div().font_weight(FontWeight::BOLD).child(Text::new("Set value").show()))
            .child(div().text_size(px(11.)).child(prompt))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(field)
                    .child(button("entry-cancel", "Cancel", "value-entry-cancel").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| {
                            cx.stop_propagation();
                            p.entry = None;
                            cx.notify();
                        }),
                    ))
                    .child(button("entry-ok", "OK", "value-entry-ok").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| {
                            cx.stop_propagation();
                            p.commit_entry(cx);
                        }),
                    )),
            )
    }
}

fn menu_name(item: MenuItem) -> &'static str {
    match item {
        MenuItem::Reset => "reset",
        MenuItem::Copy => "copy",
        MenuItem::Paste => "paste",
        MenuItem::MidiLearn => "midi-learn",
        MenuItem::MidiForget => "midi-forget",
        MenuItem::MidiBinding => "midi-binding",
        MenuItem::Modulate => "modulate",
        MenuItem::Unmodulate => "unmodulate",
        MenuItem::AddLane => "add-lane",
        MenuItem::RemoveLane => "remove-lane",
        MenuItem::ToggleLog => "toggle-log",
        MenuItem::Sync(i) => {
            ["sync-off", "sync-2/1", "sync-1/1", "sync-1/2", "sync-1/4", "sync-1/8", "sync-1/16", "sync-1/32"][i.min(7)]
        }
    }
}

/// How many control images this thread rasterized on the CPU since the start (B3: a turning `Styled` knob adds none).
/// Per thread, so the tests that run side by side do not count each other's pictures
thread_local! {
    pub static IMAGES_RASTERIZED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Whether a knob's indicator is turned by a sprite transformation (B3) instead of a new image per degree: only
/// the `Styled` knobs (a line over the plugin's own artwork, square, drawn about its centre). `LM_KNOB_SPRITE=0`
/// brings the old per-degree images back (for comparing).
fn rotates_as_sprite(style: &widgets::KnobStyle) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| std::env::var_os("LM_KNOB_SPRITE").is_none_or(|v| v != "0"));
    on && matches!(style, widgets::KnobStyle::Styled(s) if s.w == s.h && s.center == (s.w / 2.0, s.h / 2.0))
}

/// How a control's image is drawn for its present state
type Draw = Box<dyn Fn(&mut Canvas)>;

/// Paints the controls' images and texts, and listens to the mouse for the whole panel (a drag goes on outside it)
fn paint<H: PortHost>(
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
    images: Vec<(Bounds<Pixels>, Arc<RenderImage>, Option<f32>)>,
    stale: Vec<Arc<RenderImage>>,
    texts: Vec<Txt>,
    weak: WeakEntity<PluginPanel<H>>,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let o = bounds.origin;
    for (b, image, turn) in images {
        let at = Bounds::new(o + b.origin, b.size);
        match turn {
            Some(radians) => {
                let _ = window.paint_image_rotated(at, at, image, 0, radians);
            }
            None => {
                let _ = window.paint_image(at, at, Default::default(), image, 0, false);
            }
        }
    }
    // the pictures that left the cache, and those of panels that closed, leave the window's atlas too
    for image in stale {
        let _ = window.drop_image(image);
    }
    crate::image_cache::drop_orphans(window, cx);
    let font = window.text_style().font();
    let font_id = window.text_system().resolve_font(&font);
    for t in texts {
        let run = TextRun {
            len: t.text.len(),
            font: font.clone(),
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
        let left = if t.centered { t.x * zoom - lw / 2.0 } else { t.x * zoom };
        // a line box exactly ascent + descent high: its baseline is one ascent below its top
        let top = if t.top { px(t.y * zoom) } else { px(t.y * zoom) - ascent };
        let _ = line.paint(o + point(px(left), top), ascent + descent.abs(), TextAlign::Left, None, window, cx);
    }
    // (the panel works in its own pixels: the mouse's place is brought back from the zoom)
    let local = move |p: gpui::Point<Pixels>| ((p.x - o.x).as_f32() / zoom, (p.y - o.y).as_f32() / zoom);
    let w = weak.clone();
    let hb = hitbox.clone();
    window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !hb.is_hovered(window) {
            return;
        }
        let (x, y) = local(ev.position);
        let typing = w
            .update(cx, |p, cx| {
                let was = p.entry.is_some() || p.editing.is_some();
                p.mouse_down(x, y, ev, window, cx);
                !was && (p.entry.is_some() || p.editing.is_some())
            })
            .unwrap_or(false);
        // the click opened a text entry and gave it the focus: the page around the panel must not take it back
        // (its own mouse down focuses the page for the shortcuts)
        if typing {
            cx.stop_propagation();
        }
    });
    let w = weak.clone();
    let hb = hitbox.clone();
    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let (x, y) = local(ev.position);
        let inside = hb.is_hovered(window);
        let _ = w.update(cx, |p, cx| p.mouse_move(x, y, ev, inside, cx));
    });
    let w = weak.clone();
    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let (x, y) = local(ev.position);
        let _ = w.update(cx, |p, cx| p.mouse_up(x, y, ev, cx));
    });
    let w = weak;
    window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
            return;
        }
        let (x, y) = local(ev.position);
        let _ = w.update(cx, |p, cx| p.scroll(x, y, ev, cx));
    });
}

/// What `CorePort` answers a panel needs (the tests check it): the plugin's node and its schema
pub fn port_has_plugin(port: &dyn CorePort, node: NodeId, plugin: &str) -> bool {
    port.find(node).and_then(|n| n.get("plugin").and_then(Value::as_text).map(|p| p == plugin)).unwrap_or(false)
        && port.plugin_schema(plugin).is_some()
}
