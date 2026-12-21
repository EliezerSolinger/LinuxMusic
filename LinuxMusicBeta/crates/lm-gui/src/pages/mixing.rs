//! The mixing page: the analog desk, an SSL 4000 G (the legacy's layout in legado/src/gui: MixerView.cpp,
//! MixerChannelView.cpp, MasterSectionView.cpp; the program has this one desk only, decisoes-autonomas.md, 09/12).
//!
//! - The channels in a row, then the ghost channel that adds one; the effect returns at the right, next to the master
//!   with its master section; on the far right the meters' reading, the selected channel's settings and its effects
//!   rack.
//! - A strip, from the top: the send button or the receive arrow, the knob of the selected channel's send to it, the
//!   channel's number; the strip of the 4000 G (INPUT, FILTER, DYN, EQ); the sends to the effect returns; the pan; the
//!   fader over its meters with the peak above it, and beside it M, S, Ø, ⇄ and the effects as LEDs; the name.
//!
//! What differs from the legacy, and why, is written in decisoes-autonomas.md ("A mesa nova e a do legado").
//!
//! Knobs and faders: drag = one gesture (Shift = fine); double click or the middle button = default; the right
//! button opens the menu. Keys (registry, context "Mixing"): ←/→ select, Alt+←/→ move the channel, ↑/↓ the fader
//! 1 dB (Shift 3, Alt 0.1), Delete removes the channel, Enter or F2 renames it, Shift+Insert adds one.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, Div, Entity, FocusHandle, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, ScrollEvent, SharedString, Stateful, Subscription, WeakEntity, Window, canvas,
    deferred, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use lm_gui_plugins::Gesture;
use lm_port::{EditOp, Label, NodeId, PathStep, ROOT, Ref, Value};

mod ssl;
mod ssl_config;
mod ssl_master;
mod ssl_models;
mod strip_cache;
pub(crate) mod zoom;

use super::desk::{self, Slot, col, rgb};
use crate::actions::{
    AddChannel, FaderDown, FaderDownCoarse, FaderDownFine, FaderUp, FaderUpCoarse, FaderUpFine, MoveChannelLeft,
    MoveChannelRight, RemoveChannel, RenameChannel, SelectLeft, SelectRight,
};
use crate::core::Core;
use crate::keymap;
use crate::model::{self, ChannelKind, ChannelView};
use crate::screens::Screen;
use crate::ui::{THEME, c, midi, tr, trf};
use crate::view::{self, MeterMode};
use crate::workspace::Workspace;

// --- the controls, as the legacy lays them out -----------------------------------------------------------------

/// How a control's travel maps to its value
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    Lin(f64, f64),
    /// frequencies
    Log(f64, f64),
    /// a fader or a send: linear gain, 0 dB at 75 % of the travel
    Gain,
    Pan,
    /// a stepped knob over a choice's keys
    Choice(&'static [&'static str]),
    Int(i64, i64),
}

/// One knob of a strip: the section's key in `rack`, or a key of the channel itself (`sec` empty)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    pub sec: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub name: &'static str,
    pub cap: u32,
    pub scale: Scale,
    pub default: f64,
    pub unit: &'static str,
}

#[allow(clippy::too_many_arguments)]
const CTX: &str = "Mixing";

/// The mouse actions of the desk (`keymap/mouse_defs.rs`): the gestures are the user's, never read from the event
fn holds(id: &str, m: &gpui::Modifiers) -> bool {
    keymap::holds(CTX, id, m)
}

fn fires(id: &str, button: MouseButton, clicks: usize, m: &gpui::Modifiers) -> bool {
    keymap::fires(CTX, id, button, clicks, m)
}

const fn knob(
    sec: &'static str,
    key: &'static str,
    label: &'static str,
    name: &'static str,
    cap: u32,
    scale: Scale,
    default: f64,
    unit: &'static str,
) -> Knob {
    Knob { sec, key, label, name, cap, scale, default, unit }
}

pub const GAIN_MODELS: &[&str] =
    &["flat", "4558", "tl072", "5534", "12ax7", "12ax7-vintage", "12ax7-hot", "12at7", "12au7"];
pub const COMPRESSOR_MODELS: &[&str] =
    &["ssl", "api2500", "dbx160", "urei1176", "la2a", "fairchild670", "gates-sta-level", "altec436", "rca-ba6a"];
pub const COMPRESSOR_SPEEDS: &[&str] = &["fast", "norm", "slow"];
pub const GATE_MODES: &[&str] = &["std", "kick", "snare", "toms", "vox", "guitar", "bass", "noise", "expander"];
pub const BUS_RATIOS: &[&str] = &["2", "4", "10"];
pub const INSERT_POINTS: &[&str] = &["pre-gain", "post-gain", "post-filter", "post-dynamics", "post-eq", "pre-pan"];

use desk::col::{BUS, GREY, RED};

pub const GAIN: Knob = knob("tube", "drive", "GAIN", "Gain", RED, Scale::Lin(0.0, 1.0), 0.25, "gain");
pub const TRIM: Knob = knob("", "trim", "TRIM", "Input trim", GREY, Scale::Lin(-60.0, 24.0), 0.0, "dB");
pub const PAN: Knob = knob("", "pan", "PAN", "Panning", desk::col::PAN, Scale::Pan, 0.0, "%");
/// The stereo module's IMAGE section (I-23.14): the width from stereo (left) through mono (the middle) to reversed
pub const IMAGE_WIDTH: Knob =
    knob("", "imageWidth", "WIDTH", "Image width", desk::col::GREY, Scale::Lin(1.0, -1.0), 1.0, "");
pub const IMAGE_PAN: Knob = knob("", "imagePan", "PAN", "Image pan", desk::col::PAN, Scale::Pan, 0.0, "%");
/// An insert's wet/dry mix (EffectView's W/D): absent is all wet
pub const WET: Knob = knob("", "wet", "W/D", "Wet/dry", desk::col::GREY, Scale::Lin(0.0, 1.0), 1.0, "");

/// A channel's own stereo width (the master's is `WIDTH`, in its stereo section)
pub const CH_WIDTH: Knob = knob("", "width", "WIDTH", "Channel width", GREY, Scale::Lin(0.0, 200.0), 100.0, "%");
pub const WIDTH: Knob = knob("stereo", "width", "WIDTH", "Stereo width", GREY, Scale::Lin(0.0, 200.0), 100.0, "%");
pub const M_BASS: Knob = knob("stereo", "monoBass", "BASS", "Mono bass", GREY, Scale::Lin(0.0, 100.0), 0.0, "%");
pub const M_FREQ: Knob =
    knob("stereo", "bassFrequency", "FREQ", "Mono bass frequency", GREY, Scale::Log(20.0, 500.0), 120.0, "Hz");
pub const AIR: Knob = knob("stereo", "air", "AIR", "Air", GREY, Scale::Lin(-12.0, 12.0), 0.0, "dB");
pub const THR: Knob = knob("dynamics", "threshold", "THR", "Threshold", BUS, Scale::Lin(-15.0, 15.0), 5.0, "dB");
pub const B_RATIO: Knob = knob("dynamics", "ratio", "RATIO", "Ratio", BUS, Scale::Choice(BUS_RATIOS), 1.0, ":1");
pub const MAKE: Knob = knob("dynamics", "makeup", "MAKE", "Make-up gain", BUS, Scale::Lin(-5.0, 15.0), 0.0, "dB");
pub const B_ATK: Knob = knob("dynamics", "attack", "ATK", "Attack", BUS, Scale::Int(0, 5), 4.0, "");
pub const B_REL: Knob = knob("dynamics", "release", "REL", "Release", BUS, Scale::Int(0, 4), 4.0, "");

/// Every knob of a channel's analog strip, in the legacy's order (the tests check each key is in the document)
#[cfg(all(test, debug_assertions))]
pub const STRIP_KNOBS: &[Knob] = &[
    GAIN,
    TRIM,
    PAN,
    CH_WIDTH,
    ssl::HPF_K,
    ssl::LPF_K,
    ssl::MONO_BASS,
    ssl::MONO_FREQ,
    ssl::C_THRESH,
    ssl::C_RATIO,
    ssl::C_REL,
    ssl::G_RANGE,
    ssl::G_THRESH,
    ssl::G_REL,
];
/// Every knob of the master section
#[cfg(all(test, debug_assertions))]
pub const MASTER_KNOBS: &[Knob] = &[WIDTH, M_BASS, M_FREQ, AIR, THR, B_RATIO, MAKE, B_ATK, B_REL];

/// The bus compressor's steps (MasterSection::AttackTimes, ReleaseTimes)
const ATTACK_MS: [f64; 6] = [0.1, 0.3, 1.0, 3.0, 10.0, 30.0];
const RELEASE_S: [f64; 4] = [0.1, 0.3, 0.6, 1.2];

// --- what a gesture moves ---------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Target {
    /// a knob of a node: the channel's rack (`sec`) or the channel itself
    Knob(NodeId, Knob),
    /// a fader: the channel's volume, or one of the master's PRE faders (`preLeft`, `preRight`)
    Fader(NodeId, &'static str),
    /// a send's amount
    Send(NodeId),
    /// the monitor's level (preferences, not the document)
    Monitor,
}

struct Drag {
    target: Target,
    start_y: f32,
    start_t: f64,
    travel: f32,
    gesture: Option<Gesture>,
    /// the linked faders and the other PRE fader, with their starting travels
    linked: Vec<(Target, f64)>,
}

enum Menu {
    Knob(Target),
    /// a switch's menu: only the MIDI items (its node and field path)
    Switch(NodeId, &'static [&'static str]),
    Strip(NodeId),
    Effect(NodeId, NodeId),
}

/// What a mapping to this control points at (I-21.2): a parameter for the continuous controls, a field for the
/// stepped ones; the monitoring is the machine's and is not mapped here
fn map_target(t: &Target) -> Option<lm_port::MapTarget> {
    Some(match t {
        Target::Knob(id, k) if matches!(k.scale, Scale::Choice(_)) => midi::field(*id, &path_of(k)),
        // the insert's mix is the parameter "insert.wet" (lm-doc's param key)
        Target::Knob(id, k) if k.key == "wet" => midi::param(*id, "insert.wet"),
        Target::Knob(id, k) => midi::param(*id, &path_of(k).join(".")),
        Target::Fader(id, key) => midi::param(*id, key),
        Target::Send(sid) => midi::param(*sid, "amount"),
        Target::Monitor => return None,
    })
}

fn path_of(k: &Knob) -> Vec<&'static str> {
    if k.sec.is_empty() { vec![k.key] } else { vec!["rack", k.sec, k.key] }
}

fn to_travel(scale: Scale, v: &Value, default: f64) -> f64 {
    let num = v.as_real().or_else(|| v.as_int().map(|i| i as f64));
    let t = match scale {
        Scale::Lin(a, b) => (num.unwrap_or(default) - a) / (b - a),
        Scale::Log(a, b) => (num.unwrap_or(default).max(a) / a).ln() / (b / a).ln(),
        Scale::Gain => view::gain_to_travel(num.unwrap_or(default)),
        Scale::Pan => (num.unwrap_or(default) + 1.0) / 2.0,
        Scale::Choice(ch) => {
            let i = v.as_text().and_then(|t| ch.iter().position(|c| *c == t)).map_or(default, |i| i as f64);
            i / (ch.len() as f64 - 1.0)
        }
        Scale::Int(a, b) => (num.unwrap_or(default) - a as f64) / (b - a) as f64,
    };
    t.clamp(0.0, 1.0)
}

fn from_travel(scale: Scale, t: f64) -> Value {
    let t = t.clamp(0.0, 1.0);
    let real = |v: f64| Value::real(v).unwrap_or_default();
    match scale {
        Scale::Lin(a, b) => real(a + t * (b - a)),
        Scale::Log(a, b) => real(a * (b / a).powf(t)),
        Scale::Gain => real(view::travel_to_gain(t)),
        Scale::Pan => real(t * 2.0 - 1.0),
        Scale::Choice(ch) => Value::text(ch[(t * (ch.len() as f64 - 1.0)).round() as usize]),
        Scale::Int(a, b) => Value::int(a + (t * (b - a) as f64).round() as i64),
    }
}

fn default_travel(scale: Scale, default: f64) -> f64 {
    match scale {
        Scale::Choice(ch) => default / (ch.len() as f64 - 1.0),
        _ => to_travel(scale, &Value::real(default).unwrap_or_default(), default),
    }
}

/// A value as the legacy's hint shows it, in its unit
fn value_text(k: &Knob, v: &Value) -> String {
    let n = v.as_real().or_else(|| v.as_int().map(|i| i as f64)).unwrap_or(k.default);
    match (k.scale, k.unit) {
        (Scale::Choice(_), unit) => format!("{}{unit}", v.as_text().unwrap_or("")),
        (_, "gain") => view::format_db(if n <= 0.0 { f64::NEG_INFINITY } else { 20.0 * (n / 0.25).log10() }),
        (Scale::Pan, _) => format!("{:.0}%", n * 100.0),
        (Scale::Int(..), _) if k.label == "ATK" => format!("{} ms", ATTACK_MS[(n as usize).min(5)]),
        (Scale::Int(..), _) if k.label == "REL" => {
            if n >= 4.0 {
                tr("Auto").to_string()
            } else {
                format!("{} s", RELEASE_S[n as usize])
            }
        }
        (_, "Hz") if n >= 1000.0 => format!("{:.1} kHz", n / 1000.0),
        (_, "") => format!("{n:.2}"),
        (_, u) => format!("{n:.1} {u}"),
    }
}

// --- the page ---------------------------------------------------------------------------------------------------

/// A channel's live readings from the engine (`CorePort::display`, `trees::rack_display`), this frame
#[derive(Clone, Debug, Default)]
struct Reading {
    /// the gain stage's saturation, 0..1
    sat: f32,
    /// the CLIP LED (lit for a moment after a block clipped)
    clip: bool,
    /// the master's bus compressor gain reduction, dB
    bus_gr: f32,
    /// the channel's compressor and gate gain reductions, dB (the LEDs of the dynamics)
    comp_gr: f32,
    gate_gr: f32,
    correlation: f32,
    /// (side, mid) points of the master's output
    gonio: Vec<(f32, f32)>,
    /// the master's loudness (BS.1770): momentary, short-term, integrated LUFS, true peak dBTP, range LU; NaN
    /// before anything passed
    loudness: [f32; 5],
}

/// How long the CLIP LED stays lit after a clipped block (SaturationLeds::ClipHold: 10 GUI updates)
const CLIP_HOLD: std::time::Duration = std::time::Duration::from_millis(400);

pub struct MixingPage {
    core: Entity<Core>,
    workspace: WeakEntity<Workspace>,
    focus: FocusHandle,
    pub selected: Option<NodeId>,
    multi: BTreeSet<NodeId>,
    /// linked faders (P-18): the interface's state
    linked: BTreeSet<NodeId>,
    /// group channels whose members are hidden (F-MIX-011): the interface's state, as in the legacy
    collapsed: HashSet<NodeId>,
    drag: Option<Drag>,
    /// The effects' rack of the selected channel, at the right of the desk
    rack: Option<Entity<crate::screens::effect::EffectWindow>>,
    menu: Option<(Menu, Point<Pixels>)>,
    /// the strip menu's submenu that is open (its key), and whether it opens to the left (no room at the right)
    strip_sub: Option<&'static str>,
    sub_left: bool,
    clipboard: Option<f64>,
    /// the highest peak since the last click, per channel, in dB (PeakIndicator)
    peaks: HashMap<NodeId, f32>,
    /// The meter mode the held peaks were taken in (a change clears them)
    held_mode: MeterMode,
    renaming: Option<(NodeId, Entity<InputState>, Subscription)>,
    /// A channel others use, waiting for "remove it?" (MixerChannelView::confirmRemoval), and "don't ask again"
    confirm_remove: Option<(NodeId, bool)>,
    /// the hint of the value being dragged (SimpleTextFloat)
    hint: Option<(String, Point<Pixels>)>,
    area: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The engine's readings this frame, and each channel's clip count with when its LED goes off
    readings: HashMap<NodeId, Reading>,
    clips: HashMap<NodeId, (f32, std::time::Instant)>,
    /// the page's bounds in the window: the menus and the hint are placed in its coordinates
    page: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    fader_h: f32,
    /// The analog desk's scale this frame (1.0 = the design size that fits a 1080p window), the big fader's height
    /// and the master section's, in pixels
    u: f32,
    /// the desk's scale at its natural size (the zoom's 100 %), and the master section's fader height
    natural_u: f32,
    /// the layout as the last frame laid it out: the counts (normal channels, returns, masters), the view's width and
    /// height, and how far the desk pans
    counts: (usize, usize, usize),
    view_w: f32,
    inner_h: f32,
    max_pan: (f32, f32),
    /// a middle press: where it was, the pan then, and whether the hand has moved (a pan, not a click)
    pan_press: Option<(Point<Pixels>, (f32, f32), bool)>,
    /// the autoscroll: where its middle click was (the anchor), the pointer, and the task that moves the desk
    autoscroll: Option<Point<Pixels>>,
    pointer: Point<Pixels>,
    autoscroll_task: Option<gpui::Task<()>>,
    /// the zoom as typed, while the readout is edited
    zoom_input: Option<(Entity<InputState>, Subscription)>,
    master_fader_h: f32,
    /// The channel whose "configure" panel is open
    config: Option<NodeId>,
    /// The VU needles (left, right, 0..1) with their ballistics, the bus compressor's, and when they last moved
    needles: HashMap<NodeId, (f32, f32)>,
    gr_needle: f32,
    last_frame: Option<std::time::Instant>,
    /// the channels as this frame's render read them (the cached strips build from them), and the strips' views
    frame: std::rc::Rc<Vec<ChannelView>>,
    strips: HashMap<NodeId, Entity<strip_cache::StripView>>,
}

fn channels(core: &Core) -> Vec<ChannelView> {
    model::channels(core.port().root())
}

impl MixingPage {
    pub fn new(core: Entity<Core>, workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        // the master is selected at the start, as in the legacy
        let master = channels(core.read(cx)).into_iter().find(|c| c.kind == ChannelKind::Master).map(|c| c.id);
        // the linked faders (P-18) are the interface's state: kept in the interface document (I-3.8)
        let linked: BTreeSet<NodeId> = core
            .read(cx)
            .port()
            .ui()
            .get("desk")
            .and_then(|d| d.get("linked"))
            .map(|l| l.items().filter_map(|v| v.as_text().and_then(|t| NodeId::parse(t).ok())).collect())
            .unwrap_or_default();
        // the old Link of the interface document is a VCA group now (I-23.7): the action takes the set over
        let linked = if linked.len() > 1 {
            let list = Value::list(linked.iter().map(|id| Value::text(id.to_string())));
            let params = Value::object([("channels", list), ("group", Value::int(0))]);
            core.update(cx, |c, _| {
                c.report(|pt| pt.run_action("mixer.vca.group".into(), params));
                c.report(|pt| pt.set_ui(vec![PathStep::key("desk")], Value::object([("linked", Value::list([]))])));
            });
            BTreeSet::new()
        } else {
            linked
        };
        MixingPage {
            core,
            workspace,
            focus: cx.focus_handle(),
            selected: master,
            multi: BTreeSet::new(),
            linked,
            collapsed: HashSet::new(),
            drag: None,
            rack: None,
            menu: None,
            strip_sub: None,
            sub_left: false,
            clipboard: None,
            peaks: HashMap::new(),
            held_mode: MeterMode::Peak,
            renaming: None,
            confirm_remove: None,
            hint: None,
            area: Default::default(),
            readings: HashMap::new(),
            clips: HashMap::new(),
            page: Default::default(),
            fader_h: 300.0,
            u: 1.0,
            natural_u: 1.0,
            counts: (0, 0, 0),
            view_w: 0.0,
            inner_h: 0.0,
            max_pan: (0.0, 0.0),
            pan_press: None,
            autoscroll: None,
            pointer: Point::default(),
            autoscroll_task: None,
            zoom_input: None,
            master_fader_h: 200.0,
            config: None,
            needles: HashMap::new(),
            gr_needle: 0.0,
            last_frame: None,
            frame: Default::default(),
            strips: HashMap::new(),
        }
    }

    fn channel(&self, id: NodeId, cx: &Context<Self>) -> Option<ChannelView> {
        channels(self.core.read(cx)).into_iter().find(|c| c.id == id)
    }

    /// The strips in the order they are shown: the channels (minus the hidden members of collapsed groups), the
    /// effect returns, the master
    fn order(&self, chs: &[ChannelView]) -> Vec<NodeId> {
        let hidden = self.hidden(chs);
        let normal = chs
            .iter()
            .filter(|c| matches!(c.kind, ChannelKind::Normal | ChannelKind::Group) && !hidden.contains(&c.id));
        let returns = chs.iter().filter(|c| c.kind == ChannelKind::Return);
        let master = chs.iter().filter(|c| c.kind == ChannelKind::Master);
        normal.chain(returns).chain(master).map(|c| c.id).collect()
    }

    /// The channels hidden by collapsed groups: whose output goes to a collapsed group, or to a hidden one
    fn hidden(&self, chs: &[ChannelView]) -> HashSet<NodeId> {
        let mut hidden = HashSet::new();
        for c in chs {
            let mut at = c.output;
            for _ in 0..=chs.len() {
                let Some(o) = at else { break };
                if self.collapsed.contains(&o) {
                    hidden.insert(c.id);
                    break;
                }
                at = chs.iter().find(|x| x.id == o).and_then(|x| x.output);
            }
        }
        hidden
    }

    // --- values and edits ----------------------------------------------------------------------------------

    fn value_of(&self, t: &Target, cx: &Context<Self>) -> Value {
        let port = self.core.read(cx).port();
        match t {
            Target::Knob(id, k) => port.find(*id).and_then(|n| model::at(&n, &path_of(k)).cloned()).unwrap_or_default(),
            Target::Fader(id, key) => port.find(*id).and_then(|n| n.get(key).cloned()).unwrap_or_default(),
            Target::Send(sid) => port.find(*sid).and_then(|n| n.get("amount").cloned()).unwrap_or_default(),
            Target::Monitor => model::at(port.preferences(), &["monitor", "level"]).cloned().unwrap_or_default(),
        }
    }

    fn scale_of(t: &Target) -> (Scale, f64) {
        match t {
            Target::Knob(_, k) => (k.scale, k.default),
            Target::Fader(..) | Target::Send(_) => (Scale::Gain, 1.0),
            Target::Monitor => (Scale::Lin(-60.0, 12.0), 0.0),
        }
    }

    fn travel_of(&self, t: &Target, cx: &Context<Self>) -> f64 {
        let (scale, default) = Self::scale_of(t);
        to_travel(scale, &self.value_of(t, cx), default)
    }

    fn op_of(t: &Target, travel: f64) -> Option<EditOp> {
        let (scale, _) = Self::scale_of(t);
        let value = from_travel(scale, travel);
        Some(match t {
            Target::Knob(id, k) => EditOp::set(*id, &path_of(k), value),
            Target::Fader(id, key) => EditOp::set(*id, &[key], value),
            Target::Send(sid) => EditOp::set(*sid, &["amount"], value),
            Target::Monitor => return None,
        })
    }

    fn apply(&mut self, label: &'static str, ops: Vec<EditOp>, cx: &mut Context<Self>) {
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.apply(Label::new(label), ops));
        });
        cx.notify();
    }

    fn set_travel(&mut self, t: &Target, travel: f64, label: &'static str, cx: &mut Context<Self>) {
        match Self::op_of(t, travel) {
            Some(op) => self.apply(label, vec![op], cx),
            None => self.set_monitor(&["level"], from_travel(Scale::Lin(-60.0, 12.0), travel), cx),
        }
    }

    fn set_monitor(&mut self, key: &[&str], v: Value, cx: &mut Context<Self>) {
        let mut path = vec![PathStep::key("monitor")];
        path.extend(key.iter().map(|k| PathStep::key(k)));
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.set_preference(path, v));
        });
        cx.notify();
    }

    fn toggle(&mut self, id: NodeId, path: &[&str], now: bool, cx: &mut Context<Self>) {
        self.apply("Toggle", vec![EditOp::set(id, path, Value::bool(!now))], cx);
    }

    /// The analog desk's channel as a stereo one or a mono one (I-23.13). The older `mono` switch goes off with
    /// it: it would keep a channel marked stereo mono
    pub(super) fn set_stereo(&mut self, id: NodeId, stereo: bool, cx: &mut Context<Self>) {
        let mut ops = vec![EditOp::set(id, &["stereo"], Value::bool(stereo))];
        if stereo {
            ops.push(EditOp::set(id, &["mono"], Value::bool(false)));
        }
        self.apply("Stereo channel", ops, cx);
    }

    fn set_choice(&mut self, id: NodeId, sec: &str, key: &str, v: &str, cx: &mut Context<Self>) {
        self.apply("Choice", vec![EditOp::set(id, &["rack", sec, key], Value::text(v))], cx);
    }

    /// A desk switch's click: the next choice (ChoiceButton, DriveButton)
    fn next_choice(
        &mut self,
        id: NodeId,
        sec: &str,
        key: &str,
        choices: &'static [&'static str],
        now: &str,
        cx: &mut Context<Self>,
    ) {
        let i = choices.iter().position(|c| *c == now).map_or(0, |i| (i + 1) % choices.len());
        self.set_choice(id, sec, key, choices[i], cx);
    }

    // --- gestures ------------------------------------------------------------------------------------------

    fn press(
        &mut self,
        t: Target,
        travel: f32,
        channel: NodeId,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.select(channel, false, cx);
        cx.stop_propagation();
        let (scale, default) = Self::scale_of(&t);
        match ev.button {
            MouseButton::Right => {
                self.menu = Some((Menu::Knob(t), ev.position));
                return cx.notify();
            }
            MouseButton::Middle => return self.set_travel(&t, default_travel(scale, default), "Default", cx),
            _ => {}
        }
        if fires("mix.knob.reset", ev.button, ev.click_count, &ev.modifiers) {
            return self.set_travel(&t, default_travel(scale, default), "Default", cx);
        }
        let start_t = self.travel_of(&t, cx);
        let mut linked = Vec::new();
        match &t {
            Target::Fader(id, "volume") if self.linked.contains(id) => {
                for c in channels(self.core.read(cx)) {
                    if c.id != *id && self.linked.contains(&c.id) {
                        linked.push((Target::Fader(c.id, "volume"), view::gain_to_travel(c.volume)));
                    }
                }
            }
            Target::Fader(id, side @ ("preLeft" | "preRight")) if self.channel(*id, cx).is_some_and(|c| c.pre.2) => {
                let other = if *side == "preLeft" { "preRight" } else { "preLeft" };
                let o = Target::Fader(*id, other);
                let ot = self.travel_of(&o, cx);
                linked.push((o, ot));
            }
            _ => {}
        }
        let prev = self.drag.take();
        let monitor = t == Target::Monitor;
        let gesture = self.core.update(cx, |core, _| {
            if let Some(g) = prev.and_then(|d| d.gesture) {
                core.gesture_commit(g);
            }
            (!monitor).then(|| core.begin_gesture(Label::new("Mix")))
        });
        self.drag = Some(Drag { target: t, start_y: ev.position.y.as_f32(), start_t, travel, gesture, linked });
        cx.notify();
    }

    fn drag_to(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        let fine = if holds("mix.fader.fine", &ev.modifiers) { 10.0 } else { 1.0 };
        let dt = -((ev.position.y.as_f32() - d.start_y) / (d.travel * fine)) as f64;
        let t = (d.start_t + dt).clamp(0.0, 1.0);
        let target = d.target.clone();
        let mut ops: Vec<EditOp> = Self::op_of(&target, t).into_iter().collect();
        for (o, start) in &d.linked {
            ops.extend(Self::op_of(o, start + dt));
        }
        if let Target::Fader(id, "volume") = target {
            // the fader's value reaches the audio at once (I-6); the edit follows in the gesture
            let g = view::travel_to_gain(t) as f32;
            self.core.update(cx, |core, _| core.port_mut().param_write(id, "volume", g));
        }
        if d.gesture.is_some() {
            let drag = self.drag.as_ref();
            self.core.update(cx, |core, _| {
                if let Some(g) = drag.and_then(|d| d.gesture.as_ref()) {
                    core.gesture_apply(*g, ops);
                }
            });
        } else {
            self.set_monitor(&["level"], from_travel(Scale::Lin(-60.0, 12.0), t), cx);
        }
        // the hint: the value, beside the pointer
        let text = self.hint_text(&target, cx);
        self.hint = Some((text, ev.position));
        cx.notify();
    }

    fn hint_text(&self, t: &Target, cx: &Context<Self>) -> String {
        let v = self.value_of(t, cx);
        match t {
            Target::Knob(_, k) => format!("{}: {}", tr(k.name), value_text(k, &v)),
            Target::Fader(..) => format!("{} {}", tr("Volume:"), view::format_gain(v.as_real().unwrap_or(1.0))),
            Target::Send(_) => format!("{} {}", tr("Send:"), view::format_gain(v.as_real().unwrap_or(0.0))),
            Target::Monitor => format!("{} {:.1} dB", tr("Monitor level:"), v.as_real().unwrap_or(0.0)),
        }
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.drag.take() {
            if let Some(g) = d.gesture {
                self.core.update(cx, |core, _| core.gesture_commit(g));
            }
            self.hint = None;
            cx.notify();
        }
    }

    // --- selection, keys, channel commands -----------------------------------------------------------------

    fn select(&mut self, id: NodeId, ctrl: bool, cx: &mut Context<Self>) {
        if ctrl {
            if let Some(prev) = self.selected {
                self.multi.insert(prev);
            }
            if !self.multi.remove(&id) {
                self.multi.insert(id);
            }
        } else {
            self.multi.clear();
        }
        self.selected = Some(id);
        self.menu = None;
        cx.notify();
    }

    /// Whether the focus is in this page (its keys work)
    pub fn has_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// Shows a channel (the FX button of a track's header, P-28)
    pub fn select_channel(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let chs = channels(self.core.read(cx));
        if !chs.iter().any(|c| c.id == id) {
            return;
        }
        self.selected = Some(id);
        self.multi.clear();
        self.reveal_strip(id, cx);
        cx.notify();
    }

    /// The faders' Link is a VCA group (I-23.7): the selected channels go to one group, or
    /// leave it when they are all in one already
    fn link_selected(&mut self, cx: &mut Context<Self>) {
        let mut set = self.multi.clone();
        set.extend(self.selected);
        let vca = |p: &Self, id: NodeId, cx: &Context<Self>| {
            p.core.read(cx).port().find(id).and_then(|n| n.get("vca").and_then(Value::as_int)).unwrap_or(0)
        };
        let groups: Vec<i64> = set.iter().map(|id| vca(self, *id, cx)).collect();
        if set.len() > 1 && !(groups[0] > 0 && groups.iter().all(|g| *g == groups[0])) {
            self.vca_group(set.into_iter().collect(), cx);
        } else {
            let ops = set.iter().map(|id| EditOp::set(*id, &["vca"], Value::int(0))).collect();
            self.apply("VCA group", ops, cx);
        }
    }

    /// `mixer.vca.group`: the channels into the first VCA group nothing else is in
    fn vca_group(&mut self, ids: Vec<NodeId>, cx: &mut Context<Self>) {
        let list = Value::list(ids.iter().map(|id| Value::text(id.to_string())));
        let params = Value::object([("channels", list), ("group", Value::int(0))]);
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.run_action("mixer.vca.group".into(), params));
        });
        cx.notify();
    }

    /// The fader and the wheel: the legacy's steps (Fader::determineAdjustmentDelta): 1 dB, Shift 3 dB, Ctrl (Cmd on
    /// macOS) 0.1 dB, for one channel
    fn nudge_channel(&mut self, id: NodeId, db: f64, cx: &mut Context<Self>) {
        // linked faders (P-18) move together, each by the same number of dB (one undo step)
        let mut ids = vec![id];
        if self.linked.contains(&id) {
            ids.extend(self.linked.iter().copied().filter(|c| *c != id));
        }
        let mut ops = Vec::new();
        for c in ids {
            let Some(ch) = self.channel(c, cx) else { continue };
            let v = (view::gain_to_db(ch.volume).max(-60.0) + db).clamp(-60.0, 12.0);
            ops.push(EditOp::set(c, &["volume"], Value::real(view::db_to_gain(v)).unwrap_or_default()));
        }
        if !ops.is_empty() {
            self.apply("Fader", ops, cx);
        }
    }

    fn wheel_fader(&mut self, id: NodeId, ev: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let dy = ev.delta.pixel_delta(px(16.0)).y.as_f32();
        if dy == 0.0 {
            return;
        }
        let ids = ["mix.fader.wheel_coarse", "mix.fader.wheel_fine", "mix.fader.wheel"];
        let step = match keymap::pick_wheel(CTX, &ids, &ev.modifiers) {
            Some("mix.fader.wheel_coarse") => 3.0,
            Some("mix.fader.wheel_fine") => 0.1,
            Some(_) => 1.0,
            None => return,
        };
        self.nudge_channel(id, if dy > 0.0 { step } else { -step }, cx);
    }

    /// The wheel on a knob (Knob::wheelEvent): a step of its travel each notch, Shift finer
    fn wheel_knob(&mut self, t: Target, ev: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let dy = ev.delta.pixel_delta(px(16.0)).y.as_f32();
        if dy == 0.0 {
            return;
        }
        let step = match keymap::pick_wheel(CTX, &["mix.knob.wheel_fine", "mix.knob.wheel"], &ev.modifiers) {
            Some("mix.knob.wheel_fine") => 0.001,
            Some(_) => 0.01,
            None => return,
        };
        let travel = self.travel_of(&t, cx) + if dy > 0.0 { step } else { -step };
        self.set_travel(&t, travel, "Knob", cx);
    }

    fn nudge(&mut self, db: f64, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.nudge_channel(id, db, cx);
        }
    }

    fn move_selection(&mut self, by: isize, cx: &mut Context<Self>) {
        let chs = channels(self.core.read(cx));
        let order = self.order(&chs);
        if order.is_empty() {
            return;
        }
        let i = self.selected.and_then(|s| order.iter().position(|c| *c == s)).unwrap_or(0) as isize;
        let j = (i + by).clamp(0, order.len() as isize - 1) as usize;
        self.selected = order.get(j).copied();
        self.multi.clear();
        if let Some(id) = self.selected {
            self.reveal_strip(id, cx);
        }
        cx.notify();
    }

    /// Alt+←/→ and the menu's Move left/right: the channel's place in the document's list
    fn move_channel(&mut self, id: NodeId, by: isize, cx: &mut Context<Self>) {
        let list: Vec<NodeId> = model::at(self.core.read(cx).port().root(), &["mixer", "channels"])
            .map(|l| l.items().filter_map(model::id_of).collect())
            .unwrap_or_default();
        let Some(i) = list.iter().position(|c| *c == id) else { return };
        let j = i as isize + by;
        if j < 0 || j as usize >= list.len() {
            return;
        }
        let op =
            EditOp::Move { id: Ref::Id(id), parent: Ref::Id(ROOT), list: "mixer.channels".into(), index: j as usize };
        self.apply("Move channel", vec![op], cx);
    }

    /// A new channel after the last one (the ghost channel, Shift+Insert)
    fn add_channel(&mut self, cx: &mut Context<Self>) {
        let n = model::at(self.core.read(cx).port().root(), &["mixer", "channels"]).map_or(0, |l| l.len());
        let name = trf("Channel {0}", &[&(n + 1)]);
        let op = EditOp::Insert {
            temp: 0,
            parent: Ref::Id(ROOT),
            list: "mixer.channels".into(),
            index: n,
            node: Value::object([("name", Value::text(name))]),
        };
        let created = self.core.update(cx, |core, _| core.report(|pt| pt.apply(Label::new("Add channel"), vec![op])));
        if let Some(id) = created.and_then(|a| a.created.first().map(|(_, id)| *id)) {
            self.selected = Some(id);
            self.reveal_strip(id, cx);
        }
        cx.notify();
    }

    /// Remove: a channel something feeds asks first, unless the user said not to ask again
    /// (MixerChannelView::confirmRemoval, the preference `interface.confirmChannelRemoval`)
    fn remove_channel(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if !self.channel(id, cx).is_some_and(|c| c.kind != ChannelKind::Master) {
            return;
        }
        let ask = model::at(self.core.read(cx).port().preferences(), &["interface", "confirmChannelRemoval"])
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if ask && self.in_use(cx).contains(&id) {
            self.confirm_remove = Some((id, false));
            cx.notify();
            return;
        }
        self.remove_now(id, cx);
    }

    fn remove_now(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.apply("Remove channel", vec![EditOp::Remove { id: Ref::Id(id) }], cx);
        self.move_selection(0, cx);
    }

    fn answer_remove(&mut self, yes: bool, cx: &mut Context<Self>) {
        let Some((id, dont_ask)) = self.confirm_remove.take() else { return };
        if dont_ask {
            self.core.update(cx, |core, _| {
                let path = vec![PathStep::key("interface"), PathStep::key("confirmChannelRemoval")];
                core.report(|pt| pt.set_preference(path, Value::bool(false)));
            });
        }
        if yes {
            self.remove_now(id, cx);
        }
        cx.notify();
    }

    /// The channels something feeds: a track's output, another channel's output or send
    fn in_use(&self, cx: &Context<Self>) -> HashSet<NodeId> {
        let root = self.core.read(cx).port().root().clone();
        let mut used: HashSet<NodeId> =
            model::tracks(&root).iter().flat_map(|t| t.outputs.iter().map(|o| o.to)).collect();
        for c in model::channels(&root) {
            used.extend(c.output);
            used.extend(c.sends.iter().map(|s| s.to));
        }
        used
    }

    /// "Arrange channels like the tracks" (Mixer::arrangeChannelsByTracks): the channels the tracks feed, in the
    /// tracks' order, then the others as they were; one undo step
    fn arrange_like_tracks(&mut self, cx: &mut Context<Self>) {
        let root = self.core.read(cx).port().root().clone();
        let mut current: Vec<NodeId> = model::at(&root, &["mixer", "channels"])
            .map(|l| l.items().filter_map(model::id_of).collect())
            .unwrap_or_default();
        let mut wanted: Vec<NodeId> = Vec::new();
        for t in model::tracks(&root) {
            for o in &t.outputs {
                if current.contains(&o.to) && !wanted.contains(&o.to) {
                    wanted.push(o.to);
                }
            }
        }
        wanted.extend(current.iter().copied().filter(|c| !wanted.contains(c)).collect::<Vec<_>>());
        let mut ops = Vec::new();
        for (index, id) in wanted.iter().enumerate() {
            if current.get(index) != Some(id) {
                current.retain(|c| c != id);
                current.insert(index, *id);
                ops.push(EditOp::Move {
                    id: Ref::Id(*id),
                    parent: Ref::Id(ROOT),
                    list: "mixer.channels".into(),
                    index,
                });
            }
        }
        if !ops.is_empty() {
            self.apply("Arrange channels like the tracks", ops, cx);
        }
    }

    /// The selected channels into a new group channel (P-18): the group made before the first of them, their
    /// outputs into it, in one step (the core's `mixer.group`)
    fn group_selected(&mut self, cx: &mut Context<Self>) {
        let mut set: Vec<NodeId> = self.multi.iter().copied().collect();
        set.extend(self.selected.filter(|s| !set.contains(s)));
        let chs = channels(self.core.read(cx));
        set.retain(|id| chs.iter().any(|c| c.id == *id && c.kind != ChannelKind::Master));
        if set.is_empty() {
            return;
        }
        let params = Value::object([("channels", Value::list(set.iter().map(|id| Value::text(id.to_string()))))]);
        self.core.update(cx, |core, _| {
            core.report(|pt| pt.run_action("mixer.group".into(), params));
        });
        self.multi.clear();
        cx.notify();
    }

    /// The first insert of a channel whose plugin has a sidechain input
    fn sidechain_insert(&self, ch: &ChannelView, cx: &Context<Self>) -> Option<NodeId> {
        let plugins = self.core.read(cx).port().plugins();
        ch.inserts.iter().find(|i| plugins.iter().any(|p| p.id == i.plugin && p.sidechain)).map(|i| i.id)
    }

    /// The sidechain send from a source channel to one insert, made or removed (a send with `port: "sidechain"`,
    /// as the effect window's source). A loop is refused here and by the document (`doc.routing.cycle`)
    fn toggle_sidechain(&mut self, from: NodeId, target: NodeId, cx: &mut Context<Self>) {
        let chs = channels(self.core.read(cx));
        let Some(src) = chs.iter().find(|c| c.id == from) else { return };
        let existing = src.sends.iter().find(|s| s.to == target).map(|s| s.id);
        let op = match existing {
            Some(sid) => EditOp::Remove { id: Ref::Id(sid) },
            None => {
                let Some(owner) = chs.iter().find(|c| c.inserts.iter().any(|i| i.id == target)).map(|c| c.id) else {
                    return;
                };
                if owner == from || leads_to(&chs, owner, from) {
                    return;
                }
                EditOp::Insert {
                    temp: 0,
                    parent: Ref::Id(from),
                    list: "sends".into(),
                    index: src.sends.len(),
                    node: Value::object([("to", Value::text(target.to_string())), ("port", Value::text("sidechain"))]),
                }
            }
        };
        self.apply("Sidechain", vec![op], cx);
    }

    /// The send of an insert's extra output port to a channel, made or removed (a send of the channel that holds the
    /// insert, with `source` and `sourcePort`). A loop is refused here and by the document (`doc.routing.cycle`)
    fn toggle_output_send(&mut self, channel: NodeId, insert: NodeId, port: &str, to: NodeId, cx: &mut Context<Self>) {
        let chs = channels(self.core.read(cx));
        let Some(owner) = chs.iter().find(|c| c.id == channel) else { return };
        let existing = owner
            .sends
            .iter()
            .find(|s| s.to == to && s.source.as_ref().is_some_and(|(i, k)| *i == insert && &**k == port))
            .map(|s| s.id);
        let op = match existing {
            Some(sid) => EditOp::Remove { id: Ref::Id(sid) },
            None => {
                if to == channel || leads_to(&chs, to, channel) {
                    return;
                }
                EditOp::Insert {
                    temp: 0,
                    parent: Ref::Id(channel),
                    list: "sends".into(),
                    index: owner.sends.len(),
                    node: Value::object([
                        ("to", Value::text(to.to_string())),
                        ("source", Value::text(insert.to_string())),
                        ("sourcePort", Value::text(port)),
                    ]),
                }
            }
        };
        self.apply("Send output", vec![op], cx);
    }

    /// Remove unused channels: nothing outputs or sends to them, and no track's output goes to them
    fn remove_unused(&mut self, cx: &mut Context<Self>) {
        let root = self.core.read(cx).port().root().clone();
        let chs = model::channels(&root);
        let mut used: HashSet<NodeId> =
            model::tracks(&root).iter().flat_map(|t| t.outputs.iter().map(|o| o.to)).collect();
        for c in &chs {
            used.extend(c.output);
            used.extend(c.sends.iter().map(|s| s.to));
        }
        let ops: Vec<EditOp> = chs
            .iter()
            .filter(|c| c.kind != ChannelKind::Master && !used.contains(&c.id))
            .map(|c| EditOp::Remove { id: Ref::Id(c.id) })
            .collect();
        if !ops.is_empty() {
            self.apply("Remove unused channels", ops, cx);
        }
    }

    fn start_rename(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ch) = self.channel(id, cx) else { return };
        let state = cx.new(|cx| InputState::new(window, cx).default_value(ch.name.to_string()));
        state.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe_in(&state, window, move |p: &mut MixingPage, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                p.finish_rename(cx);
            }
        });
        self.renaming = Some((id, state, sub));
        self.menu = None;
        cx.notify();
    }

    /// The new name, when the edit ends (Enter, or the field loses the focus: MixerChannelView::renameFinished)
    fn finish_rename(&mut self, cx: &mut Context<Self>) {
        let Some((id, state, _)) = self.renaming.take() else { return };
        let name = state.read(cx).value().trim().to_string();
        if !name.is_empty() && self.channel(id, cx).is_some_and(|c| *c.name != name) {
            self.apply("Rename channel", vec![EditOp::set(id, &["name"], Value::text(name))], cx);
        }
        cx.notify();
    }

    /// The send button: the selected channel's send to this one, made or removed (Mixer::toggledSend)
    fn toggle_send(&mut self, to: NodeId, cx: &mut Context<Self>) {
        let Some(from) = self.selected.and_then(|s| self.channel(s, cx)) else { return };
        match from.sends.iter().find(|s| s.to == to && s.source.is_none()) {
            Some(s) => self.apply("Send", vec![EditOp::Remove { id: Ref::Id(s.id) }], cx),
            None => {
                let node = Value::object([("to", Value::text(to.to_string()))]);
                let op = EditOp::Insert {
                    temp: 0,
                    parent: Ref::Id(from.id),
                    list: "sends".into(),
                    index: from.sends.len(),
                    node,
                };
                self.apply("Send", vec![op], cx);
            }
        }
    }

    /// An effect's controls: in the page's own rack (the channel of the insert is selected, so the rack shows it)
    fn open_effect(&mut self, insert: NodeId, _window: &mut Window, cx: &mut Context<Self>) {
        let owner = channels(self.core.read(cx)).into_iter().find(|c| c.inserts.iter().any(|x| x.id == insert));
        if let Some(ch) = owner {
            self.selected = Some(ch.id);
        }
        if let Some(rack) = &self.rack {
            let selected = self.selected;
            rack.update(cx, |r, cx| {
                r.set_channel(selected, cx);
                r.show_insert(insert, cx);
            });
        }
        cx.notify();
    }

    /// The rack shows the selected channel (made at the first frame: it needs the window)
    fn update_rack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rack = match &self.rack {
            Some(r) => r.clone(),
            None => {
                let scx = crate::screens::ScreenCx {
                    core: self.core.clone(),
                    workspace: self.workspace.clone(),
                    screen: Screen::Effect,
                    target: self.selected.filter(|s| s.kind == b'm'),
                    binding: None,
                };
                let r = cx.new(|cx| {
                    let mut w = crate::screens::effect::EffectWindow::new(scx, window, cx);
                    w.embed();
                    w
                });
                self.rack = Some(r.clone());
                r
            }
        };
        let selected = self.selected;
        if rack.read(cx).shown_channel() != selected {
            rack.update(cx, |r, cx| r.set_channel(selected, cx));
        }
    }

    /// "Add effect": the window of the effects, to add to this channel (EffectRackView::addEffect)
    fn add_effect(&mut self, channel: NodeId, _window: &mut Window, cx: &mut Context<Self>) {
        crate::screens::effect_picker::open(self.core.clone(), channel, None, cx);
    }

    fn move_effect(&mut self, channel: NodeId, insert: NodeId, by: isize, cx: &mut Context<Self>) {
        let Some(ch) = self.channel(channel, cx) else { return };
        let Some(i) = ch.inserts.iter().position(|p| p.id == insert) else { return };
        let j = i as isize + by;
        if j >= 0 && (j as usize) < ch.inserts.len() {
            let op = EditOp::Move {
                id: Ref::Id(insert),
                parent: Ref::Id(channel),
                list: "inserts".into(),
                index: j as usize,
            };
            self.apply("Move effect", vec![op], cx);
        }
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // Ctrl (Cmd) with the wheel zooms the desk instead (the root's listener)
        if keymap::pick_wheel(CTX, &["mix.desk.zoom"], &ev.modifiers).is_some() {
            return;
        }
        self.on_pan_scroll(ev, cx);
    }
}

// -----------------------------------------------------------------------------------------------------------------
// A strip

/// The channel meter's mode (the preference `interface.channelMeter`)
fn meter_mode(core: &Core) -> MeterMode {
    MeterMode::from_key(
        model::at(core.port().preferences(), &["interface", "channelMeter"]).and_then(Value::as_text).unwrap_or(""),
    )
}

/// The two sides of a node's meter, as the bar fill 0..1: the peak with its fall, or the RMS as the mode smooths it
fn meter_sides(core: &Core, id: NodeId, mode: MeterMode) -> [f32; 2] {
    if mode != MeterMode::Peak {
        let [l, r] = core.rms_sides(id, mode.window());
        return [view::meter_fill(l), view::meter_fill(r)];
    }
    let shown = core.meter(id);
    let Some(m) = core.port().telemetry().meters.get(&id) else { return [0.0; 2] };
    let last = (m.channels as usize).max(1) - 1;
    let f = |i: usize| view::meter_fill(m.peak[i.min(last)]);
    let (l, r) = (f(0), f(1));
    let max = l.max(r);
    if max <= 0.0 { [0.0; 2] } else { [shown * l / max, shown * r / max] }
}

/// What the indicator holds, in dBFS: the peak, or the louder side's RMS (the mode's offset is added when drawn)
fn peak_db(core: &Core, id: NodeId, mode: MeterMode) -> f32 {
    let p = if mode == MeterMode::Peak {
        core.port().telemetry().peak(id)
    } else {
        core.rms_sides(id, mode.window()).into_iter().fold(0.0, f32::max)
    };
    if p <= 0.0 { -100.0 } else { 20.0 * p.log10() }
}

impl MixingPage {
    /// A switch's right button: its menu, with the MIDI items
    fn switch_menu(
        &self,
        id: NodeId,
        path: &'static [&'static str],
        cx: &Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            p.menu = Some((Menu::Switch(id, path), ev.position));
            cx.notify();
        })
    }

    /// The engine's readings of every channel this frame (`CorePort::display`, the rack layout). The CLIP LED lights when the clip count moves and stays lit a moment
    fn read_engine(&mut self, chs: &[ChannelView], cx: &Context<Self>) {
        use lm_port::trees::rack_display as d;
        let now = std::time::Instant::now();
        let port = self.core.read(cx).port();
        let num = |f: &[f32], i: usize| f.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
        self.readings.clear();
        for c in chs {
            let Some(view) = port.display(c.id).filter(|v| &*v.kind == d::KIND) else { continue };
            let f = &view.frame;
            let count = num(f, d::CLIP);
            let (last, until) = self.clips.get(&c.id).copied().unwrap_or((count, now));
            let until = if count != last { now + CLIP_HOLD } else { until };
            self.clips.insert(c.id, (count, until));
            let gonio = (0..d::POINTS)
                .filter_map(|i| {
                    let (l, r) = (f.get(d::GONIO + 2 * i)?, f.get(d::GONIO + 2 * i + 1)?);
                    (l.is_finite() && r.is_finite())
                        .then(|| ((l - r) * std::f32::consts::FRAC_1_SQRT_2, (l + r) * std::f32::consts::FRAC_1_SQRT_2))
                })
                .collect();
            self.readings.insert(
                c.id,
                Reading {
                    sat: num(f, d::SAT).clamp(0.0, 1.0),
                    clip: now < until,
                    bus_gr: num(f, d::BUS_GR),
                    comp_gr: num(f, d::COMP_GR),
                    gate_gr: num(f, d::GATE_GR),
                    correlation: num(f, d::CORRELATION),
                    gonio,
                    loudness: [d::LUFS_M, d::LUFS_S, d::LUFS_I, d::TRUE_PEAK, d::LRA]
                        .map(|i| f.get(i).copied().filter(|v| v.is_finite()).unwrap_or(f32::NAN)),
                },
            );
        }
    }

    /// The effects as LEDs beside the fader (EffectLeds): five slots, the last standing for the
    /// rest; a double click opens the slot's effect (or adds one in an empty slot), the right button its menu
    fn effect_leds(&self, ch: &ChannelView, slots: Vec<Slot>, inserts: Vec<NodeId>, cx: &Context<Self>) -> Div {
        let id = ch.id;
        let n = inserts.len();
        div().w(px(desk::LED_W)).flex().flex_col().children((0..desk::SLOTS).map(|k| {
            let mut state = slots.get(k).copied();
            if k == desk::SLOTS - 1 && slots.iter().skip(k + 1).any(|s| *s == Slot::On) {
                state = Some(Slot::On);
            }
            let insert = inserts.get(k).copied().filter(|_| !(k == desk::SLOTS - 1 && n > desk::SLOTS));
            let led = div()
                .id(SharedString::from(format!("led-{}-{k}", id.number)))
                .debug_selector(move || format!("led-{}-{k}", id.number))
                .w(px(desk::LED_W))
                .h(px(desk::LED_H))
                .mb(px(desk::LED_PITCH - desk::LED_H))
                .p(px(1.))
                .bg(rgb(0x0c0d0f))
                .child(div().size_full().bg(rgb(desk::slot_color(state))))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, ev: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        p.select(id, false, cx);
                        if ev.click_count == 2 {
                            match insert {
                                Some(i) => p.open_effect(i, w, cx),
                                None if k >= n => p.add_effect(id, w, cx),
                                None => {}
                            }
                        }
                    }),
                );
            match insert {
                Some(i) => led.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        p.menu = Some((Menu::Effect(id, i), ev.position));
                        cx.notify();
                    }),
                ),
                None => led,
            }
        }))
    }

    /// A strip of the desk: the master section, or the 4000 G channel
    fn strip(&self, ch: &ChannelView, number: Option<usize>, chs: &[ChannelView], cx: &Context<Self>) -> AnyElement {
        match ch.kind {
            ChannelKind::Master => self.ssl_master(ch, cx).into_any_element(),
            _ => self.ssl_strip(ch, number, chs, cx).into_any_element(),
        }
    }
}

/// Whether `from`'s routes lead to `to` (Mixer::isInfiniteLoop): outputs and sends
fn leads_to(chs: &[ChannelView], from: NodeId, to: NodeId) -> bool {
    // a send to an insert's sidechain input leads to the insert's channel
    let owner = |n: NodeId| chs.iter().find(|c| c.inserts.iter().any(|i| i.id == n)).map_or(n, |c| c.id);
    let mut seen = HashSet::new();
    let mut stack = vec![from];
    while let Some(n) = stack.pop() {
        if n == to {
            return true;
        }
        if !seen.insert(n) {
            continue;
        }
        if let Some(c) = chs.iter().find(|c| c.id == n) {
            stack.extend(c.output);
            stack.extend(c.sends.iter().map(|s| owner(s.to)));
        }
    }
    false
}

fn elide(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}

/// A plugin's name as the effect slots show it
fn effect_name(plugin: &str) -> String {
    let mut c = plugin.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// A choice's name on its desk switch (DriveButton::name, ChannelCompressor::name, ChannelGate::modeName)
fn choice_name(key: &str, v: &str) -> String {
    match (key, v) {
        ("model", "flat") => tr("FLAT").to_string(),
        ("model", "12ax7-vintage") => "12AX7 V".into(),
        ("model", "12ax7-hot") => "12AX7 H".into(),
        ("model", m) => m.to_uppercase(),
        ("compModel", m) => match m {
            "ssl" => "4000 G",
            "api2500" => "API 2500",
            "dbx160" => "dbx 160",
            "urei1176" => "1176",
            "la2a" => "LA-2A",
            "fairchild670" => "670",
            "gates-sta-level" => "STA-LVL",
            "altec436" => "436",
            "rca-ba6a" => "BA-6A",
            other => other,
        }
        .into(),
        ("gateMode", m) => tr(match m {
            "std" => "GATE",
            "kick" => "KICK",
            "snare" => "SNARE",
            "toms" => "TOMS",
            "vox" => "VOX",
            "guitar" => "GTR",
            "bass" => "BASS",
            "noise" => "NOISE",
            _ => "EXP",
        })
        .to_string(),
        (_, v) => v.to_string(),
    }
}

// -----------------------------------------------------------------------------------------------------------------
// The master section

impl MixingPage {
    /// The master's loudness (BS.1770-4, EBU R 128) from the engine: M, S and I in LUFS, the true peak and the range;
    /// a click resets the integrated value, the range and the peak hold (the core's `loudness.reset`)
    fn loudness_readout(&self, r: &Reading, w: f32, cx: &Context<Self>) -> impl IntoElement {
        let show = |v: f32, unit: &str| if v.is_finite() { format!("{v:.1}{unit}") } else { "—".to_owned() };
        let [m, st, i, tp, lra] = r.loudness;
        let cell = |label: &'static str, text: String, red: bool| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(div().text_size(px(6.)).text_color(rgb(col::DIM)).child(label))
                .child(
                    div()
                        .text_size(px(8.))
                        .font_family("Menlo")
                        .text_color(rgb(if red { col::LED_RED } else { col::GREEN_LED }))
                        .child(text),
                )
        };
        div()
            .id("loudness")
            .debug_selector(|| "loudness".into())
            .w(px(w))
            .h(px(24.))
            .px(px(2.))
            .flex()
            .justify_between()
            .items_center()
            .rounded(px(2.))
            .bg(rgb(0x0c0d0f))
            .cursor_pointer()
            .child(cell("M", show(m, ""), false))
            .child(cell("S", show(st, ""), false))
            .child(cell("I LUFS", show(i, ""), false))
            .child(cell("TP", show(tp, ""), tp.is_finite() && tp > -1.0))
            .child(cell("LRA", show(lra, ""), false))
            .on_click(cx.listener(|p, _, _, cx| {
                p.core.update(cx, |core, _| {
                    core.report(|pt| pt.run_action("loudness.reset".into(), Value::empty_object()));
                });
                cx.notify();
            }))
    }
}

// -----------------------------------------------------------------------------------------------------------------
// The right column: the meters' reading, the selected channel's settings, its effects rack

impl MixingPage {
    fn right_column(&self, chs: &[ChannelView], cx: &Context<Self>) -> Div {
        let meter_now = meter_mode(self.core.read(cx));
        let column = div()
            .w(px(crate::screens::effect::RACK_OUTER_W + 14.0))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(c(THEME.bg1))
            .border_l_1()
            .border_color(rgb(col::STROKE_INNER))
            .child(
                div()
                    .flex()
                    .px(px(6.))
                    .pt(px(4.))
                    .pb(px(2.))
                    // the channel meters' reading: a click goes to the next one
                    .child(
                        div()
                            .id("meter-mode")
                            .debug_selector(|| "meter-mode".into())
                            .ml_auto()
                            .px(px(6.))
                            .py(px(2.))
                            .border_1()
                            .border_color(rgb(col::STROKE_INNER))
                            .bg(rgb(0x262b30))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(col::TEXT))
                            .cursor_pointer()
                            .child(meter_now.label())
                            .on_click(cx.listener(move |p, _, _, cx| {
                                let path = vec![PathStep::key("interface"), PathStep::key("channelMeter")];
                                let to = Value::text(meter_now.next().key());
                                p.core.update(cx, |core, _| core.report(|pt| pt.set_preference(path, to)));
                                cx.notify();
                            })),
                    ),
            )
            .child(div().flex().px(px(6.)).pb(px(4.)).child(self.zoom_controls(cx)));
        // the selected channel's controls (the transformer, STEREO, TOL, LINK, the PAN) are on its strip now
        if self.selected.and_then(|s| chs.iter().find(|c| c.id == s)).or_else(|| chs.last()).is_none() {
            return column;
        }
        // the effects' rack of the selected channel (one rack in the program: the same the effects' screen shows)
        column
            .children(self.ssl_config(chs, cx))
            .child(div().id("rack").flex_1().min_h(px(0.)).children(self.rack.clone()))
    }
}

impl MixingPage {
    /// "This channel is being used" (MixerChannelView::confirmRemoval): Cancel by default, "Don't ask again"
    fn render_confirm_remove(&self, id: NodeId, dont_ask: bool, cx: &Context<Self>) -> AnyElement {
        let name = self.channel(id, cx).map_or_else(String::new, |c| c.name.to_string());
        div()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000080))
            .occlude()
            .child(
                div()
                    .id("confirm-remove")
                    .w(px(380.))
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .bg(c(THEME.bg2))
                    .border_1()
                    .border_color(c(THEME.line2))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).child(tr("Confirm removal")))
                    .child(
                        div()
                            .text_size(px(12.))
                            .child(trf("The channel {0} is being used. Are you sure you want to remove it?", &[&name])),
                    )
                    .child(
                        div()
                            .id("confirm-dont-ask")
                            .debug_selector(|| "confirm-dont-ask".into())
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .child(div().size(px(10.)).rounded(px(2.)).bg(rgb(if dont_ask {
                                col::GREEN_LED
                            } else {
                                col::LED_OFF
                            })))
                            .child(div().text_size(px(11.)).child(tr("Don't ask again")))
                            .on_click(cx.listener(|p, _, _, cx| {
                                if let Some((_, d)) = p.confirm_remove.as_mut() {
                                    *d = !*d;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                crate::ui::button("confirm-cancel", tr("Cancel"), false, 0)
                                    .debug_selector(|| "confirm-cancel".into())
                                    .on_click(cx.listener(|p, _, _, cx| p.answer_remove(false, cx))),
                            )
                            .child(
                                crate::ui::button("confirm-ok", tr("OK"), true, THEME.red)
                                    .debug_selector(|| "confirm-ok".into())
                                    .on_click(cx.listener(|p, _, _, cx| p.answer_remove(true, cx))),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// An insert point's name (the effects' insert point combo of MixerView)
fn point_name(p: &str) -> &'static str {
    match p {
        "pre-gain" => "Pre gain",
        "post-gain" => "Post gain",
        "post-filter" => "Post filter",
        "post-dynamics" => "Post dynamics",
        "post-eq" => "Post EQ",
        _ => "Pre pan",
    }
}

// -----------------------------------------------------------------------------------------------------------------
// Menus

fn menu_item(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
    let id: SharedString = id.into();
    let sel = id.to_string();
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .px(px(10.))
        .py(px(3.))
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|d| d.bg(c(THEME.bg4)))
        .child(label.into())
}

fn separator() -> AnyElement {
    div().my(px(3.)).h(px(1.)).bg(c(THEME.line)).into_any_element()
}

/// The text of an extra output port's key: `band2` is "Band 2"; any other key is shown as it is
fn output_label(key: &str) -> String {
    match key.strip_prefix("band").and_then(|n| n.parse::<u32>().ok()) {
        Some(n) => trf("Band {0}", &[&n]),
        None => key.to_owned(),
    }
}

fn caption_row(text: &'static str) -> AnyElement {
    div().px(px(10.)).text_size(px(10.)).text_color(c(THEME.text3)).child(tr(text)).into_any_element()
}

impl MixingPage {
    /// A row of the strip menu that opens a submenu beside it (as the bar's: while the pointer is on the row, or after
    /// a click), the way the menus keep a long menu short
    fn sub_row(
        &self,
        key: &'static str,
        label: impl Into<SharedString>,
        children: Vec<AnyElement>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let open = self.strip_sub == Some(key);
        let left = self.sub_left;
        div()
            .id(SharedString::from(format!("menu-sub-{key}")))
            .debug_selector(move || format!("menu-sub-{key}"))
            .relative()
            .px(px(10.))
            .py(px(3.))
            .flex()
            .flex_row()
            .justify_between()
            .text_size(px(12.))
            .cursor_pointer()
            .when(open, |d| d.bg(c(THEME.bg4)))
            .hover(|d| d.bg(c(THEME.bg4)))
            .child(label.into())
            .child(div().text_color(c(THEME.text3)).child("›"))
            .on_hover(cx.listener(move |p, hovered: &bool, _, cx| {
                if *hovered && p.strip_sub != Some(key) {
                    p.strip_sub = Some(key);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |p, _, _, cx| {
                p.strip_sub = Some(key);
                cx.notify();
            }))
            .when(open, |d| {
                d.child(deferred(
                    div()
                        .id(SharedString::from(format!("menu-sub-list-{key}")))
                        .absolute()
                        .top(px(-4.))
                        .when(left, |d| d.right(gpui::relative(1.0)))
                        .when(!left, |d| d.left(gpui::relative(1.0)))
                        .min_w(px(140.))
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .py(px(4.))
                        .rounded(px(6.))
                        .bg(c(THEME.bg3))
                        .border_1()
                        .border_color(c(THEME.line2))
                        .shadow_lg()
                        .occlude()
                        .children(children),
                ))
            })
            .into_any_element()
    }

    fn render_menu(&self, menu: &Menu, chs: &[ChannelView], cx: &Context<Self>) -> Vec<AnyElement> {
        let mut items: Vec<AnyElement> = Vec::new();
        match menu {
            Menu::Knob(t) => {
                // a send: before or after the fader (the model's `pre`)
                if let Target::Send(sid) = t {
                    let sid = *sid;
                    let pre = chs.iter().flat_map(|c| c.sends.iter()).find(|s| s.id == sid).is_some_and(|s| s.pre);
                    items.push(
                        menu_item(
                            "menu-send-pre",
                            format!("{}{}", if pre { "✓ " } else { "" }, tr("Before the fader")),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.toggle(sid, &["pre"], pre, cx);
                        }))
                        .into_any_element(),
                    );
                    items.push(separator());
                }
                let (t1, t2, t3) = (t.clone(), t.clone(), t.clone());
                items.push(
                    menu_item("menu-default", tr("Reset"))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            let (scale, default) = Self::scale_of(&t1);
                            p.set_travel(&t1, default_travel(scale, default), "Default", cx);
                        }))
                        .into_any_element(),
                );
                items.push(
                    menu_item("menu-copy", tr("Copy value"))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.clipboard = Some(p.travel_of(&t2, cx));
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                items.push(
                    menu_item("menu-paste", tr("Paste value"))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            match p.clipboard {
                                Some(v) => p.set_travel(&t3, v, "Paste value", cx),
                                None => cx.notify(),
                            }
                        }))
                        .into_any_element(),
                );
                if let Some(mt) = map_target(t) {
                    items.extend(self.midi_items(mt, cx));
                }
            }
            Menu::Switch(id, path) => items.extend(self.midi_items(midi::field(*id, path), cx)),
            Menu::Effect(channel, insert) => {
                let (ch, ins) = (*channel, *insert);
                items.push(
                    menu_item("menu-effect-up", tr("Move up"))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.move_effect(ch, ins, -1, cx);
                        }))
                        .into_any_element(),
                );
                items.push(
                    menu_item("menu-effect-down", tr("Move down"))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.move_effect(ch, ins, 1, cx);
                        }))
                        .into_any_element(),
                );
                // The sidechain source of this insert (per insert): every channel that makes no loop
                let plugins = self.core.read(cx).port().plugins();
                let owner = chs.iter().find(|c| c.id == ch);
                let has_port = owner
                    .and_then(|c| c.inserts.iter().find(|i| i.id == ins))
                    .is_some_and(|i| plugins.iter().any(|p| p.id == i.plugin && p.sidechain));
                if has_port {
                    items.push(separator());
                    items.push(caption_row("Sidechain input from"));
                    for src in
                        chs.iter().filter(|c| c.id != ch && c.kind != ChannelKind::Master && !leads_to(chs, ch, c.id))
                    {
                        let sid = src.id;
                        let on = src.sends.iter().any(|s| s.to == ins && s.port.as_deref() == Some("sidechain"));
                        items.push(
                            menu_item(
                                format!("menu-effect-sc-{}", sid.number),
                                format!("{}{}", if on { "✓ " } else { "" }, src.name),
                            )
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.menu = None;
                                p.toggle_sidechain(sid, ins, cx);
                            }))
                            .into_any_element(),
                        );
                    }
                    items.push(separator());
                }
                // The extra outputs of this insert (a crossover's bands): each can be sent to a channel (a send of this
                // channel taken from the output port); the channels that would make a loop are left out
                let outputs: Vec<Arc<str>> = owner
                    .and_then(|c| c.inserts.iter().find(|i| i.id == ins))
                    .and_then(|i| plugins.iter().find(|p| p.id == i.plugin))
                    .map(|p| p.outputs.clone())
                    .unwrap_or_default();
                for port in outputs {
                    let mut sub = Vec::new();
                    for dest in chs.iter().filter(|d| d.id != ch && !leads_to(chs, d.id, ch)) {
                        let to = dest.id;
                        let on = owner.is_some_and(|c| {
                            c.sends.iter().any(|s| {
                                s.to == to && s.source.as_ref().is_some_and(|(i, k)| *i == ins && *k == port)
                            })
                        });
                        let key = Arc::clone(&port);
                        sub.push(
                            menu_item(
                                format!("menu-effect-out-{}-{}", port, to.number),
                                format!("{}{}", if on { "✓ " } else { "" }, dest.name),
                            )
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.menu = None;
                                p.toggle_output_send(ch, ins, &key, to, cx);
                            }))
                            .into_any_element(),
                        );
                    }
                    items.push(separator());
                    // (a sub-menu of its own for each output: the list of channels is long)
                    let key = lm_port::intern(&format!("out-{}-{}", ins.number, port));
                    items.push(self.sub_row(key, trf("Send {0} to", &[&output_label(&port)]), sub, cx));
                }
                items.push(separator());
                items.push(
                    menu_item("menu-effect-remove", tr("Remove this plugin"))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.apply("Remove effect", vec![EditOp::Remove { id: Ref::Id(ins) }], cx);
                        }))
                        .into_any_element(),
                );
            }
            Menu::Strip(id) => self.strip_menu(*id, chs, &mut items, cx),
        }
        items
    }

    /// The MIDI items of a control's menu (I-21.2): learn, remove the mapping, the binding window
    fn midi_items(&self, target: lm_port::MapTarget, cx: &Context<Self>) -> Vec<AnyElement> {
        let me = cx.weak_entity();
        let close = move |cx: &mut gpui::App| {
            let _ = me.update(cx, |p, cx| {
                p.menu = None;
                cx.notify();
            });
        };
        midi::menu_items(&self.core, &self.workspace, target, close, cx)
    }

    /// The strip's menu (MixerChannelView::contextMenuEvent), with the output (free routing) in place of the
    /// legacy's sidechain menus
    fn strip_menu(&self, id: NodeId, chs: &[ChannelView], items: &mut Vec<AnyElement>, cx: &Context<Self>) {
        let Some(chv) = chs.iter().find(|c| c.id == id) else { return };
        let master = chv.kind == ChannelKind::Master;
        if !master {
            items.push(
                menu_item("menu-left", tr("Move left"))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.menu = None;
                        p.move_channel(id, -1, cx);
                    }))
                    .into_any_element(),
            );
            items.push(
                menu_item("menu-right", tr("Move right"))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.menu = None;
                        p.move_channel(id, 1, cx);
                    }))
                    .into_any_element(),
            );
        }
        items.push(
            menu_item("menu-rename", tr("Rename channel"))
                .on_click(cx.listener(move |p, _, w, cx| p.start_rename(id, w, cx)))
                .into_any_element(),
        );
        items.push(separator());
        if !master {
            items.push(
                menu_item("menu-remove", tr("Remove channel"))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.menu = None;
                        p.remove_channel(id, cx);
                    }))
                    .into_any_element(),
            );
            items.push(separator());
        }
        items.push(
            menu_item("menu-remove-unused", tr("Remove unused channels"))
                .on_click(cx.listener(|p, _, _, cx| {
                    p.menu = None;
                    p.remove_unused(cx);
                }))
                .into_any_element(),
        );
        items.push(separator());
        items.push(
            menu_item("menu-arrange", tr("Arrange channels like the tracks"))
                .on_click(cx.listener(|p, _, _, cx| {
                    p.menu = None;
                    p.arrange_like_tracks(cx);
                }))
                .into_any_element(),
        );
        items.push(separator());
        // Color (ColorChooser's mixer palette: 8 hues in 6 shades), reset, a random one of it
        let color = vec![
            menu_item("menu-color-reset", tr("Reset"))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.menu = None;
                    p.apply("Color", vec![EditOp::set(id, &["color"], Value::NULL)], cx);
                }))
                .into_any_element(),
            menu_item("menu-color-random", tr("Pick random"))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.menu = None;
                    let color = crate::ui::color::random(crate::ui::color::random_seed());
                    p.apply("Color", vec![EditOp::set(id, &["color"], Value::text(format!("#{color:06x}")))], cx);
                }))
                .into_any_element(),
            div()
                .px(px(10.))
                .py(px(3.))
                .child(crate::ui::color::grid("menu-color", None, 14.0, 8, cx, move |p: &mut Self, color, _, cx| {
                    p.menu = None;
                    p.apply("Color", vec![EditOp::set(id, &["color"], Value::text(format!("#{color:06x}")))], cx);
                }))
                .into_any_element(),
        ];
        items.push(self.sub_row("color", tr("Color"), color, cx));
        if !master && (self.multi.len() + 1) > 1 {
            items.push(separator());
            items.push(
                menu_item("menu-group-selected", tr("Group the selected channels"))
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.menu = None;
                        p.group_selected(cx);
                    }))
                    .into_any_element(),
            );
        }
        // Sidechain, either way (the legacy's "Sidechain input from" and "Send as sidechain to"): a send to an
        // insert's sidechain input; the channels that would make a loop are left out
        if !master {
            let plugins = self.core.read(cx).port().plugins();
            let has_sidechain =
                |c: &ChannelView| c.inserts.iter().any(|i| plugins.iter().any(|p| p.id == i.plugin && p.sidechain));
            let feeds = |from: &ChannelView, to: &ChannelView| {
                from.sends
                    .iter()
                    .any(|s| s.port.as_deref() == Some("sidechain") && to.inserts.iter().any(|i| i.id == s.to))
            };
            if has_sidechain(chv) {
                let mut sub = Vec::new();
                for src in
                    chs.iter().filter(|c| c.id != id && c.kind != ChannelKind::Master && !leads_to(chs, id, c.id))
                {
                    let sid = src.id;
                    let Some(target) = self.sidechain_insert(chv, cx) else { continue };
                    let on = feeds(src, chv);
                    sub.push(
                        menu_item(
                            format!("menu-sc-from-{}", sid.number),
                            format!("{}{}", if on { "✓ " } else { "" }, src.name),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.toggle_sidechain(sid, target, cx);
                        }))
                        .into_any_element(),
                    );
                }
                items.push(separator());
                items.push(self.sub_row("sc-from", tr("Sidechain input from"), sub, cx));
            }
            let targets: Vec<&ChannelView> =
                chs.iter().filter(|c| c.id != id && has_sidechain(c) && !leads_to(chs, c.id, id)).collect();
            if !targets.is_empty() {
                let mut sub = Vec::new();
                for to in targets {
                    let tid = to.id;
                    let Some(target) = self.sidechain_insert(to, cx) else { continue };
                    let on = feeds(chv, to);
                    sub.push(
                        menu_item(
                            format!("menu-sc-to-{}", tid.number),
                            format!("{}{}", if on { "✓ " } else { "" }, to.name),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.menu = None;
                            p.toggle_sidechain(id, target, cx);
                        }))
                        .into_any_element(),
                    );
                }
                items.push(self.sub_row("sc-to", tr("Send as sidechain to"), sub, cx));
            }
        }
        if master {
            return;
        }
        // Track channels: the main pair and the auxiliary pairs
        items.push(separator());
        let channels = [2i64, 4, 6, 8, 12, 16]
            .into_iter()
            .map(|n| {
                let on = chv.channels == n;
                menu_item(format!("menu-channels-{n}"), format!("{}{n}", if on { "✓ " } else { "" }))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.menu = None;
                        p.apply("Track channels", vec![EditOp::set(id, &["channels"], Value::int(n))], cx);
                    }))
                    .into_any_element()
            })
            .collect();
        items.push(self.sub_row("channels", tr("Track channels"), channels, cx));
        // Output (free routing): every channel that makes no loop, and the master
        let mut outputs = Vec::new();
        for to in chs.iter().filter(|c| c.id != id && !leads_to(chs, c.id, id)) {
            let tid = to.id;
            let on = chv.output == Some(tid);
            outputs.push(
                menu_item(format!("menu-output-{}", tid.number), format!("{}{}", if on { "✓ " } else { "" }, to.name))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.menu = None;
                        p.apply("Output", vec![EditOp::set(id, &["output"], Value::text(tid.to_string()))], cx);
                    }))
                    .into_any_element(),
            );
        }
        items.push(self.sub_row("output", tr("Output"), outputs, cx));
        if chv.kind == ChannelKind::Group {
            let collapsed = self.collapsed.contains(&id);
            items.push(separator());
            let label = if collapsed { tr("Show the group's channels") } else { tr("Hide the group's channels") };
            items.push(
                menu_item("menu-group", label)
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.menu = None;
                        if !p.collapsed.remove(&id) {
                            p.collapsed.insert(id);
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
    }
}

// -----------------------------------------------------------------------------------------------------------------
// The page

impl Render for MixingPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let chs = channels(self.core.read(cx));
        self.frame = std::rc::Rc::new(chs.clone());
        if self.selected.is_none_or(|s| !chs.iter().any(|c| c.id == s)) {
            self.selected = chs.iter().find(|c| c.kind == ChannelKind::Master).map(|c| c.id);
        }
        self.update_rack(window, cx);
        // the peaks since the last click
        {
            let core = self.core.read(cx);
            let mode = meter_mode(core);
            if self.held_mode != mode {
                self.held_mode = mode;
                self.peaks.clear();
            }
            for c in &chs {
                let db = peak_db(core, c.id, mode);
                let e = self.peaks.entry(c.id).or_insert(-100.0);
                *e = e.max(db);
            }
        }
        self.read_engine(&chs, cx);
        // the 4000 G: the whole channel is as tall as the page and the desk scales to it, no vertical scroll
        // the full screen has the window's height: no transport bar and tabs, but its own header
        let fullscreen = self.fullscreen(cx);
        let chrome = if fullscreen { zoom::FS_HEAD_H } else { crate::workspace::chrome_h() };
        let page_h = viewport.height.as_f32() - chrome - 4.0;
        let inner_h = page_h - 4.0;
        // the natural size fits the height; the zoom scales the desk from it
        self.natural_u = Self::ssl_scale(inner_h);
        self.u = self.natural_u * self.zoom(cx);
        self.update_needles(&chs, cx);
        let hidden = self.hidden(&chs);
        let mut number = 0;
        let normal: Vec<(Option<usize>, &ChannelView)> = chs
            .iter()
            .filter(|c| matches!(c.kind, ChannelKind::Normal | ChannelKind::Group))
            .map(|c| {
                number += 1;
                (Some(number), c)
            })
            .filter(|(_, c)| !hidden.contains(&c.id))
            .collect();
        // the view: the strips, the returns and the master pan in both directions when the desk is larger than the view
        // (above 100 %); only the strips in view are built
        let view_w = self.area.get().size.width.as_f32();
        let r_count = chs.iter().filter(|c| c.kind == ChannelKind::Return).count();
        let m_count = chs.iter().filter(|c| c.kind == ChannelKind::Master).count();
        let lay = zoom::layout(self.u, normal.len(), r_count, m_count, view_w, inner_h);
        self.counts = (normal.len(), r_count, m_count);
        self.view_w = view_w;
        self.inner_h = inner_h;
        self.max_pan = (lay.max_x, lay.max_y);
        // the borders and the rounding of the sections do not scale: a few pixels more stay out of the fader
        self.fader_h = (lay.content_h - ssl::FIXED_H * self.u - 9.0).max(40.0 * self.u);
        // the master's and the groups' faders are in the faders' row, as long as the channels' ones
        self.master_fader_h = self.fader_h;
        let (x0, y0) = self.pan(cx);
        let pan_x = x0.clamp(0.0, lay.max_x);
        let pan_y = y0.clamp(0.0, lay.max_y);
        let strip_w = lay.sw;
        let first = (pan_x / strip_w).floor() as usize;
        let fit = (view_w.max(viewport.width.as_f32()) / strip_w).ceil() as usize + 1;
        let offset = first as f32 * strip_w - pan_x;
        let content_h = lay.content_h;
        let rm_left = (normal.len() + 1) as f32 * strip_w + lay.spacer - pan_x;
        let cached = strip_cache::enabled();
        self.strips.retain(|id, _| chs.iter().any(|c| c.id == *id));
        let strips: Vec<AnyElement> = normal
            .iter()
            .skip(first)
            .take(fit)
            .map(|(n, c)| if cached { self.cached_strip(c, *n, window, cx) } else { self.strip(c, *n, &chs, cx) })
            .collect();
        let show_ghost = first + fit > normal.len();
        let returns: Vec<AnyElement> = chs
            .iter()
            .filter(|c| c.kind == ChannelKind::Return)
            .map(|c| if cached { self.cached_strip(c, None, window, cx) } else { self.strip(c, None, &chs, cx) })
            .collect();
        let master: Vec<AnyElement> =
            chs.iter().filter(|c| c.kind == ChannelKind::Master).map(|c| self.strip(c, None, &chs, cx)).collect();
        let area = self.area.clone();
        let page = self.page.clone();
        let origin = page.get().origin;
        let size = page.get().size;
        if self.menu.is_none() {
            self.strip_sub = None;
        }
        self.sub_left = self.menu.as_ref().is_some_and(|(_, p)| p.x - origin.x > size.width - px(500.));
        let menu_is_strip = matches!(self.menu, Some((Menu::Strip(_), _)));
        let menu = self.menu.as_ref().map(|(m, p)| (self.render_menu(m, &chs, cx), *p));
        let hint = self.hint.clone();
        let right = self.right_column(&chs, cx);
        let head = fullscreen.then(|| self.fullscreen_header(cx));
        div().id("mixing-page").size_full().overflow_y_scroll().children(head).child(
            div()
                .id("mixing")
                .w_full()
                .h(px(page_h))
                .relative()
                .flex()
                .flex_row()
                .pt(px(4.))
                .bg(rgb(0x2a2c2a))
                .child(canvas(move |b, _, _| page.set(b), |_, _, _, _| {}).absolute().size_full())
                .key_context("Mixing")
                .track_focus(&self.focus)
                .on_action(cx.listener(|p, _: &SelectLeft, _, cx| p.move_selection(-1, cx)))
                .on_action(cx.listener(|p, _: &SelectRight, _, cx| p.move_selection(1, cx)))
                .on_action(cx.listener(|p, _: &FaderUp, _, cx| p.nudge(1.0, cx)))
                .on_action(cx.listener(|p, _: &FaderDown, _, cx| p.nudge(-1.0, cx)))
                .on_action(cx.listener(|p, _: &FaderUpCoarse, _, cx| p.nudge(3.0, cx)))
                .on_action(cx.listener(|p, _: &FaderDownCoarse, _, cx| p.nudge(-3.0, cx)))
                .on_action(cx.listener(|p, _: &FaderUpFine, _, cx| p.nudge(0.1, cx)))
                .on_action(cx.listener(|p, _: &FaderDownFine, _, cx| p.nudge(-0.1, cx)))
                .on_action(cx.listener(|p, _: &AddChannel, _, cx| p.add_channel(cx)))
                .on_action(cx.listener(|p, _: &MoveChannelLeft, _, cx| {
                    if let Some(id) = p.selected {
                        p.move_channel(id, -1, cx)
                    }
                }))
                .on_action(cx.listener(|p, _: &MoveChannelRight, _, cx| {
                    if let Some(id) = p.selected {
                        p.move_channel(id, 1, cx)
                    }
                }))
                .on_action(cx.listener(|p, _: &RemoveChannel, _, cx| {
                    if let Some(id) = p.selected {
                        p.remove_channel(id, cx)
                    }
                }))
                .on_action(cx.listener(|p, _: &RenameChannel, w, cx| {
                    // Enter or F2: renames the selected channel, or ends the renaming (MixerChannelView::keyPressEvent)
                    if p.renaming.is_some() {
                        p.finish_rename(cx)
                    } else if let Some(id) = p.selected {
                        p.start_rename(id, w, cx)
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, window, cx| {
                        window.focus(&p.focus, cx);
                        // a click ends an autoscroll
                        if p.stop_autoscroll() {
                            cx.notify();
                        }
                        if p.menu.take().is_some() {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(MouseButton::Middle, cx.listener(|p, ev: &MouseDownEvent, _, cx| p.pan_down(ev, cx)))
                .on_scroll(cx.listener(Self::on_zoom_scroll))
                .on_pinch(cx.listener(|p, ev: &gpui::PinchEvent, _, cx| p.on_pinch(ev, cx)))
                .on_mouse_move(cx.listener(|p, ev: &MouseMoveEvent, _, cx| {
                    p.pan_move(ev, cx);
                    p.drag_to(ev, cx);
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|p, _: &MouseUpEvent, _, cx| p.release(cx)))
                .on_mouse_up(MouseButton::Middle, cx.listener(|p, ev: &MouseUpEvent, _, cx| p.pan_up(ev, cx)))
                .child(
                    div()
                        .id("channels")
                        .debug_selector(|| "desk-view".into())
                        .flex_1()
                        .h_full()
                        .relative()
                        .overflow_hidden()
                        .on_scroll(cx.listener(Self::on_scroll))
                        .child(canvas(move |b, _, _| area.set(b), |_, _, _, _| {}).absolute().size_full())
                        .child(
                            div()
                                .absolute()
                                .left(px(offset))
                                .top(px(-pan_y))
                                .h(px(content_h))
                                .flex()
                                .flex_row()
                                .children(strips)
                                .when(show_ghost, |d| {
                                    d.child(
                                        desk::ghost("ghost")
                                            .w(px(strip_w))
                                            .debug_selector(|| "ghost".into())
                                            .relative()
                                            .on_click(cx.listener(|p, _, _, cx| p.add_channel(cx)))
                                            // every track that goes straight to the master gets its strip
                                            .child(
                                                div().absolute().left(px(6.)).right(px(6.)).bottom(px(10.)).child(
                                                    crate::ui::button(
                                                        "create-channels",
                                                        tr("Channels for all the tracks"),
                                                        false,
                                                        0,
                                                    )
                                                    .h_auto()
                                                    .py(px(4.))
                                                    .text_size(px(10.))
                                                    .debug_selector(|| "create-channels".into())
                                                    .on_click(
                                                        cx.listener(|p, _, _, cx| {
                                                            cx.stop_propagation();
                                                            p.core.update(cx, |core, _| {
                                                                core.report(|pt| {
                                                                    pt.run_action(
                                                                        "mixer.create_channels_for_tracks".into(),
                                                                        Value::NULL,
                                                                    )
                                                                });
                                                            });
                                                            cx.notify();
                                                        }),
                                                    ),
                                                ),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(rm_left))
                                .top(px(-pan_y))
                                .h(px(content_h))
                                .flex()
                                .flex_row()
                                .children(returns)
                                .children(master),
                        ),
                )
                .child(right)
                .children(menu.map(|(items, pos)| {
                    let x = (pos.x - origin.x).min(size.width - px(250.)).max(px(0.));
                    let y = (pos.y - origin.y).min(size.height - px(420.)).max(px(0.));
                    div()
                        .id("menu")
                        .absolute()
                        .left(x)
                        .top(y)
                        .w(px(240.))
                        // (the strip menu is short, its lists open beside it: no scrolling, which would clip them)
                        .when(!menu_is_strip, |d| d.max_h(px(420.)).overflow_y_scroll())
                        .occlude()
                        .py(px(4.))
                        .rounded(px(6.))
                        .bg(c(THEME.bg3))
                        .border_1()
                        .border_color(c(THEME.line2))
                        .shadow_lg()
                        .text_color(c(THEME.text))
                        .children(items)
                }))
                .children(self.confirm_remove.map(|(id, dont_ask)| self.render_confirm_remove(id, dont_ask, cx)))
                .children(hint.map(|(text, pos)| {
                    div()
                        .absolute()
                        .left(pos.x - origin.x + px(14.))
                        .top(pos.y - origin.y - px(8.))
                        .px(px(4.))
                        .py(px(1.))
                        .bg(rgb(0x0c0d0f))
                        .border_1()
                        .border_color(rgb(col::DIM))
                        .text_size(px(10.))
                        .text_color(rgb(col::TEXT))
                        .child(text)
                })),
        )
    }
}
