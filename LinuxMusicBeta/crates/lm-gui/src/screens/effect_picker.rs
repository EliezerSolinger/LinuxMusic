//! The explorers (I-23.5): a popup window that looks like a file explorer of gear. At the left the categories as a
//! tree (a category opens into its subcategories, each with how many units it holds), at the top a search field and
//! the origin chips (Calf, Guitarix, LADSPA port, Classic), in the middle the grid of cards (the unit's faceplate as the
//! rack draws it, a badge with its origin, and its name under it) and at the bottom the selected unit with its
//! description and the Add button. A category shows all of its subcategories' units; the search looks in all of them.
//!
//! One window serves three explorers, by what it is aimed at ([`Target`]): the **effect** explorer (add an effect to
//! a channel, or replace an insert and keep its place), the **instrument** explorer (a new instrument track, or the
//! instrument window's "Swap": the Sampler's formats and drum kits are entries of their own) and the **MIDI effects**
//! explorer (a note effect on an instrument track).
//!
//! One at a time (opening it again focuses it, aimed at the new target; another kind replaces it); it closes on
//! Escape, on adding, and when its target is gone. A click selects, a double click or Enter adds, the arrows move.
//!
//! The pictures ([`lm_gui_plugins::thumbs`]) are drawn off the main thread, a few at a time in the order the cards are
//! shown, and kept for the whole run: a card shows a neutral plate of its unit's proportions until its picture is
//! ready, a unit without a face shows a generic plate with its name.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, App, Context, Entity, FocusHandle, Focusable, FontWeight, Global, KeyDownEvent, ObjectFit, Render,
    RenderImage, ScrollHandle, SharedString, StatefulInteractiveElement, Subscription, WeakEntity, Window, WindowKind,
    WindowOptions, div, img, prelude::*, px,
};
use gpui_component::Sizable;
use gpui_component::input::{Input, InputEvent, InputState};
use lm_port::{BrowsePage, EditOp, EntryKind, NodeId, Pending, PluginInfo, Ref, RequestId, Value};

use super::instrument::{apply_ops, plugin_name, schema_of};
use crate::core::Core;
use crate::model;
use crate::ui::gradient::{Along, Gradient};
use crate::ui::{THEME, c, tr, tr_str, trf};

/// Cards per row: the window is not resizable, so the grid has a fixed number of columns (the arrows walk by it)
const COLS: usize = 2;
const CARD_W: f32 = 410.0;
const CARD_GAP: f32 = 14.0;
/// The picture's box inside a card
/// (the units are wide and low: the picture fills the card's width, its height follows the unit's proportions)
const PICTURE_W: f32 = 390.0;
/// The tallest a picture gets
const PICTURE_MAX_H: f32 = 190.0;
/// The height of the plate of a unit without a face
const PLATE_H: f32 = 56.0;
/// How wide the faceplates are drawn (device pixels): the box at the window's scale factor, so a picture has the
/// pixels it is shown with and no more (390 px on a 1x screen, 780 on a 2x one)
fn picture_width(scale: f32) -> u32 {
    (PICTURE_W * scale.max(1.0)).round() as u32
}
/// How many pictures are drawn at once
const DRAWING_AT_ONCE: usize = 3;

pub const WINDOW_W: f32 = 1100.0;
pub const WINDOW_H: f32 = 640.0;

// ---- adding and replacing (what the menus did, and still do for the rack's own use) -------------------------------

fn new_node(plugin: &str) -> Value {
    Value::object([("plugin", Value::text(plugin)), ("state", Value::empty_object())])
}

/// Adds the effect to the end of the channel's inserts (or at `index`): one undo step
pub(crate) fn add_to<V: 'static>(
    core: &Entity<Core>,
    channel: NodeId,
    plugin: &str,
    index: Option<usize>,
    cx: &mut Context<V>,
) {
    let Some(ch) = model::channels(core.read(cx).port().root()).into_iter().find(|c| c.id == channel) else { return };
    let op = EditOp::Insert {
        temp: 1,
        parent: Ref::Id(channel),
        list: "inserts".into(),
        index: index.unwrap_or(ch.inserts.len()).min(ch.inserts.len()),
        node: new_node(plugin),
    };
    apply_ops(core, "Add an effect", vec![op], cx);
}

/// Replaces the insert with another effect in the same place: one undo step
pub(crate) fn replace_in<V: 'static>(
    core: &Entity<Core>,
    channel: NodeId,
    insert: NodeId,
    plugin: &str,
    cx: &mut Context<V>,
) {
    let Some(ch) = model::channels(core.read(cx).port().root()).into_iter().find(|c| c.id == channel) else { return };
    let Some(at) = ch.inserts.iter().position(|x| x.id == insert) else { return };
    let op =
        EditOp::Insert { temp: 1, parent: Ref::Id(channel), list: "inserts".into(), index: at, node: new_node(plugin) };
    apply_ops(core, "Replace an effect", vec![EditOp::Remove { id: Ref::Id(insert) }, op], cx);
}

// ---- the pictures -------------------------------------------------------------------------------------------------

enum Picture {
    /// being drawn
    Drawing,
    Ready(Arc<RenderImage>),
    /// the drawing failed: the card is a generic one
    Failed,
}

/// The pictures drawn so far, kept for the run (a plugin's defaults do not change)
#[derive(Default)]
struct Pictures {
    by_plugin: HashMap<Arc<str>, Picture>,
    drawing: usize,
}
impl Global for Pictures {}

/// What the window adds to, and so which explorer it is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// An effect on the channel's inserts, or in place of the insert `replace`
    Effect { channel: NodeId, replace: Option<NodeId> },
    /// A new instrument track at the end of the arrangement
    NewTrack,
    /// The instrument of the track, swapped for the one chosen (the track stays)
    Swap { track: NodeId },
    /// A note effect at the end of the track's chain
    NoteEffect { track: NodeId },
}

/// Which explorer a target opens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Effects,
    Instruments,
    MidiEffects,
}

impl Target {
    pub fn kind(self) -> Kind {
        match self {
            Target::Effect { .. } => Kind::Effects,
            Target::NewTrack | Target::Swap { .. } => Kind::Instruments,
            Target::NoteEffect { .. } => Kind::MidiEffects,
        }
    }
}

/// The one window open, if any
struct PickerWindow {
    window: AnyWindowHandle,
    view: WeakEntity<EffectPicker>,
    kind: Kind,
}
impl Global for PickerWindow {}

/// Opens the effect explorer for `channel` (replacing the insert `replace` when given), or focuses the one open, aimed
/// at it
pub fn open(core: Entity<Core>, channel: NodeId, replace: Option<NodeId>, cx: &mut App) {
    open_for(core, Target::Effect { channel, replace }, cx);
}

/// Opens the instrument explorer for a new instrument track (the arrangement's "+ Instrument track")
pub fn open_new_track(core: Entity<Core>, cx: &mut App) {
    open_for(core, Target::NewTrack, cx);
}

/// Opens the instrument explorer to swap the instrument of `track` (the instrument window's "Swap")
pub fn open_swap(core: Entity<Core>, track: NodeId, cx: &mut App) {
    open_for(core, Target::Swap { track }, cx);
}

/// Opens the MIDI effects explorer to add a note effect to `track` (the instrument window's note effects tab)
pub fn open_note_effects(core: Entity<Core>, track: NodeId, cx: &mut App) {
    open_for(core, Target::NoteEffect { track }, cx);
}

/// Opens the explorer for `target`; the one open of the same kind is aimed at it and focused, one of another kind is
/// closed first
pub fn open_for(core: Entity<Core>, target: Target, cx: &mut App) {
    if let Some((window, view, kind)) = cx.try_global::<PickerWindow>().map(|g| (g.window, g.view.clone(), g.kind)) {
        if kind == target.kind()
            && view.update(cx, |p, cx| p.retarget(target, cx)).is_ok()
            && window.update(cx, |_, window, _| window.activate_window()).is_ok()
        {
            return;
        }
        // (another kind, or a window already gone)
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    let title = title_of(target);
    let bounds = gpui::Bounds::centered(None, gpui::size(px(WINDOW_W), px(WINDOW_H)), cx);
    let options = WindowOptions {
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        is_resizable: false,
        kind: WindowKind::Floating,
        ..Default::default()
    };
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<EffectPicker>>>> = Default::default();
    let made = slot.clone();
    let opened = cx.open_window(options, move |window, cx| {
        let picker = cx.new(|cx| EffectPicker::new(core, target, window, cx));
        *made.borrow_mut() = Some(picker.clone());
        cx.new(|cx| gpui_component::Root::new(picker, window, cx))
    });
    if let (Ok(handle), Some(view)) = (opened, slot.borrow_mut().take()) {
        cx.set_global(PickerWindow { window: handle.into(), view: view.downgrade(), kind: target.kind() });
    }
}

fn title_of(target: Target) -> &'static str {
    match target {
        Target::Effect { replace: Some(_), .. } => tr("Replace effect"),
        Target::Effect { replace: None, .. } => tr("Add effect"),
        Target::NewTrack => tr("Add instrument"),
        Target::Swap { .. } => tr("Swap instrument"),
        Target::NoteEffect { .. } => tr("Add MIDI effect"),
    }
}

// ---- adding what was chosen to the instrument window's track and to the arrangement -------------------------------

/// The node of an instrument: the plugin with its state (a Sampler variant's source format and kit; none: the defaults)
fn instrument_node(plugin: &str, state: Option<&Value>) -> Value {
    Value::object([("plugin", Value::text(plugin)), ("state", state.cloned().unwrap_or_else(Value::empty_object))])
}

/// A new instrument track at the end, with the instrument; its main output goes to the master (I-3.9)
pub(crate) fn add_instrument_track<V: 'static>(
    core: &Entity<Core>,
    name: &str,
    plugin: &str,
    state: Option<&Value>,
    cx: &mut Context<V>,
) -> bool {
    let index = model::tracks(core.read(cx).port().root()).len();
    let node = Value::object([("name", Value::text(name)), ("instrument", instrument_node(plugin, state))]);
    let op = EditOp::Insert { temp: 0, parent: Ref::Id(lm_port::ROOT), list: "tracks".into(), index, node };
    apply_ops(core, "Add instrument track", vec![op], cx)
}

/// Swaps the instrument of the track without removing it: a new node, whose id the document gives (design 05)
pub(crate) fn swap_instrument<V: 'static>(
    core: &Entity<Core>,
    track: NodeId,
    plugin: &str,
    state: Option<&Value>,
    cx: &mut Context<V>,
) -> bool {
    apply_ops(
        core,
        "Swap the instrument",
        vec![EditOp::set(track, &["instrument"], instrument_node(plugin, state))],
        cx,
    )
}

/// Adds a note effect at the end of the track's chain: one undo step
pub(crate) fn add_note_effect<V: 'static>(core: &Entity<Core>, track: NodeId, plugin: &str, cx: &mut Context<V>) {
    let len = {
        let root = core.read(cx).port().root().clone();
        model::list(&root, "tracks")
            .find(|x| model::id_of(x) == Some(track))
            .map_or(0, |n| model::list(n, "noteEffects").count())
    };
    let node = Value::object([("plugin", Value::text(plugin)), ("state", Value::empty_object())]);
    let op = EditOp::Insert { temp: 1, parent: Ref::Id(track), list: "noteEffects".into(), index: len, node };
    apply_ops(core, "Add a note effect", vec![op], cx);
}

// ---- the catalogue ------------------------------------------------------------------------------------------------

/// One unit of the window: a plugin, or a way to start the Sampler (a format, a drum kit)
#[derive(Clone)]
struct Item {
    /// Its own key: the plugin's id, or the Sampler variant's (`sampler/kit/tr808`)
    id: Arc<str>,
    /// The plugin it adds
    plugin: Arc<str>,
    /// The state the plugin starts with (a Sampler variant's source format and kit); none: its defaults
    state: Option<Value>,
    name: SharedString,
    /// What the search looks into: the name, the id and the origin, lower case, without accents
    key: String,
    /// The category and the subcategory: their keys, their names in English as the core gives them, their places
    category: Arc<str>,
    folder: Arc<str>,
    sub: Arc<str>,
    sub_name: Arc<str>,
    category_order: i64,
    sub_order: i64,
    /// Where it comes from: `classic`, `calf`, `guitarix`, `ladspa` (a badge on the card and a filter)
    origin: Option<Arc<str>>,
    description: Option<SharedString>,
}

/// The choices of the fields a way to start an instrument sets (the Sampler's source and kit), for its card's picture:
/// the keys of the kits are the tables' own, kept for the program's life
fn picture_fields(state: Option<&Value>) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for key in ["format", "kit"] {
        if let Some(v) = state.and_then(|s| s.get(key)).and_then(Value::as_text) {
            static KEPT: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
            let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            let text = match kept.iter().find(|k| **k == v) {
                Some(k) => *k,
                None => {
                    let leaked: &'static str = Box::leak(v.to_owned().into_boxed_str());
                    kept.push(leaked);
                    leaked
                }
            };
            out.push((if key == "format" { "format" } else { "kit" }, text));
        }
    }
    out
}

/// Plugins the explorers never list: test fixtures
const HIDDEN: &[&str] = &["testsine", "modeling-test"];

/// The order of the categories of a core that does not give one (the fake port's): the known ones, then the rest
fn fallback_order(key: &str) -> i64 {
    match key {
        "synth" => 0,
        "sampler" | "drums" => 1,
        "dynamics" => 1,
        "eq" | "filter" => 2,
        "distortion" => 3,
        "delay-reverb" | "time" => 5,
        "note" => 0,
        "other" => 900,
        _ => 100,
    }
}

/// The name of a category when the core does not give one (the fake port's categories, an unknown one)
fn fallback_label(key: &str) -> &'static str {
    match key {
        "synth" => "Synths",
        "sampler" | "drums" => "Samplers and drums",
        "note" => "Notes",
        "dynamics" => "Dynamics",
        "filter" | "eq" => "EQ and filters",
        "delay-reverb" | "time" => "Delay and echo",
        "stereo" => "Stereo and spatial",
        "pitch" => "Pitch",
        "third_party" => "Third party",
        _ => "Other",
    }
}

/// Lower case without accents, to compare what was typed with a name
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|ch| match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// What the core says about a plugin beyond `plugins()`: its place (two levels), its origin, its one-line description,
/// and, for a way to start the Sampler, its key and its state
struct Info {
    plugin: Arc<str>,
    variant: Option<(Arc<str>, Value)>,
    name: Arc<str>,
    category: Arc<str>,
    folder: Arc<str>,
    sub: Arc<str>,
    sub_name: Arc<str>,
    category_order: i64,
    sub_order: i64,
    origin: Option<Arc<str>>,
    description: Option<Arc<str>>,
}

/// A listing of the core's page the window asked for: it is here, or it waits for the core's answer (a core in another
/// process answers later)
enum Slot {
    Waiting(RequestId),
    Done(Vec<lm_port::BrowseEntry>),
}

impl Slot {
    fn of(pending: Pending<Vec<lm_port::BrowseEntry>>) -> Slot {
        match pending {
            Pending::Ready(Ok(v)) => Slot::Done(v),
            Pending::Waiting(id) => Slot::Waiting(id),
            // (a listing that failed: the core already told the user; the units are the plugins alone)
            Pending::Ready(Err(_)) => Slot::Done(Vec::new()),
        }
    }

    /// Takes the answer if it came
    fn take(&mut self, core: &Entity<Core>, cx: &mut App) {
        if let Slot::Waiting(id) = *self
            && let Some(answer) = core.update(cx, |c, _| c.take_entries(id))
        {
            *self = Slot::Done(answer.unwrap_or_default());
        }
    }

    fn entries(&self) -> &[lm_port::BrowseEntry] {
        match self {
            Slot::Done(v) => v,
            Slot::Waiting(_) => &[],
        }
    }
}

/// The core's page of the explorer's kind (the page stays in the core; the window is what shows it): the top listing
/// and the listing of each folder in it, each asked once and waited for until it comes
struct Fetch {
    page: BrowsePage,
    top: Slot,
    kids: Option<Vec<(lm_port::BrowseEntry, Slot)>>,
}

impl Fetch {
    fn start(core: &Entity<Core>, kind: Kind, cx: &mut App) -> Fetch {
        let page = if kind == Kind::Instruments { BrowsePage::Instruments } else { BrowsePage::Effects };
        let top = Slot::of(core.update(cx, |c, _| c.browse(page, None, false)));
        Fetch { page, top, kids: None }
    }

    /// Takes what came and asks what can be asked now; `true` when the whole page is here
    fn advance(&mut self, core: &Entity<Core>, cx: &mut App) -> bool {
        self.top.take(core, cx);
        if self.kids.is_none() && matches!(self.top, Slot::Done(_)) {
            let page = self.page;
            let folders: Vec<lm_port::BrowseEntry> =
                self.top.entries().iter().filter(|e| e.kind == EntryKind::Folder).cloned().collect();
            self.kids = Some(
                folders
                    .into_iter()
                    .map(|e| {
                        let slot = Slot::of(core.update(cx, |c, _| c.browse(page, Some(e.id), false)));
                        (e, slot)
                    })
                    .collect(),
            );
        }
        let Some(kids) = self.kids.as_mut() else { return false };
        for (_, slot) in kids.iter_mut() {
            slot.take(core, cx);
        }
        kids.iter().all(|(_, s)| matches!(s, Slot::Done(_)))
    }

    /// What the core says about each plugin of the page (once it is all here)
    fn infos(&self) -> Vec<Info> {
        let mut out = Vec::new();
        let text = |e: &lm_port::BrowseEntry, k: &str| e.info.get(k).and_then(Value::as_shared_text).cloned();
        let int = |e: &lm_port::BrowseEntry, k: &str| e.info.get(k).and_then(Value::as_int);
        let mut take = |e: &lm_port::BrowseEntry, folder: Option<&lm_port::BrowseEntry>| {
            let Some(plugin) = text(e, "plugin") else { return };
            let category = text(e, "category")
                .or_else(|| folder.and_then(|f| text(f, "category")))
                .unwrap_or_else(|| "other".into());
            // (a core that gives one level only: the category is the subcategory too)
            let label = text(e, "category_name")
                .or_else(|| folder.map(|f| f.name.clone()))
                .unwrap_or_else(|| Arc::<str>::from(fallback_label(&category)));
            let sub = text(e, "sub").unwrap_or_else(|| category.clone());
            let sub_name = text(e, "sub_name").unwrap_or_else(|| label.clone());
            let variant = text(e, "variant").and_then(|v| Some((v, e.info.get("state")?.clone())));
            out.push(Info {
                plugin,
                variant,
                name: e.name.clone(),
                folder: label,
                sub,
                sub_name,
                category_order: int(e, "category_order").unwrap_or_else(|| fallback_order(&category)),
                sub_order: int(e, "sub_order").unwrap_or(0),
                category,
                origin: text(e, "origin"),
                description: text(e, "description"),
            });
        };
        for e in self.top.entries() {
            if e.kind == EntryKind::Plugin {
                take(e, None);
            }
        }
        for (folder, slot) in self.kids.iter().flatten() {
            for k in slot.entries().iter().filter(|k| k.kind == EntryKind::Plugin) {
                take(k, Some(folder));
            }
        }
        out
    }
}

/// The English name of an origin (translated when shown)
fn origin_label(origin: &str) -> &'static str {
    match origin {
        "classic" => "Classic",
        "calf" => "Calf",
        "guitarix" => "Guitarix",
        "ladspa" => "LADSPA port",
        _ => "",
    }
}

/// The origins the chips offer, in order
const ORIGINS: &[&str] = &["classic", "calf", "guitarix", "ladspa"];

fn items_of(core: &Entity<Core>, kind: Kind, more: &[Info], cx: &mut App) -> Vec<Item> {
    let plugins: Vec<PluginInfo> = core.read(cx).port().plugins();
    let wanted = |p: &PluginInfo| match kind {
        Kind::Effects => !p.instrument && &*p.category != "note",
        Kind::Instruments => p.instrument,
        Kind::MidiEffects => &*p.category == "note",
    };
    let make =
        |id: Arc<str>, plugin: Arc<str>, state: Option<Value>, name: SharedString, m: Option<&Info>, p: &PluginInfo| {
            let category = m.map_or_else(|| p.category.clone(), |m| m.category.clone());
            let folder = m.map_or_else(|| Arc::<str>::from(fallback_label(&category)), |m| m.folder.clone());
            let origin = m.and_then(|m| m.origin.clone());
            Item {
                key: format!(
                    "{} {} {}",
                    fold(&name),
                    fold(&id),
                    origin.as_deref().map(|o| fold(tr_str(origin_label(o)))).unwrap_or_default()
                ),
                description: m.and_then(|m| m.description.as_ref()).map(|d| SharedString::from(tr_str(d))),
                category_order: m.map_or_else(|| fallback_order(&category), |m| m.category_order),
                sub: m.map_or_else(|| category.clone(), |m| m.sub.clone()),
                sub_name: m.map_or_else(|| folder.clone(), |m| m.sub_name.clone()),
                sub_order: m.map_or(0, |m| m.sub_order),
                id,
                plugin,
                state,
                name,
                category,
                folder,
                origin,
            }
        };
    let mut items: Vec<Item> = Vec::new();
    for p in plugins.iter().filter(|p| wanted(p) && !HIDDEN.contains(&&*p.id)) {
        let m = more.iter().find(|m| m.plugin == p.id && m.variant.is_none());
        // (the Sampler is its formats and its kits here: the plugin alone is one entry too many)
        if &*p.id == "sampler" && more.iter().any(|m| m.variant.is_some()) {
            continue;
        }
        items.push(make(p.id.clone(), p.id.clone(), None, plugin_name(&plugins, &p.id), m, p));
    }
    // a way to start the Sampler: a format, a drum kit
    for m in more.iter().filter(|m| m.variant.is_some()) {
        let Some(p) = plugins.iter().find(|p| p.id == m.plugin) else { continue };
        let (id, state) = m.variant.clone().expect("a variant");
        items.push(make(id, m.plugin.clone(), Some(state), SharedString::from(tr_str(&m.name)), Some(m), p));
    }
    items.sort_by_key(|i| (i.category_order, i.sub_order, i.name.to_lowercase()));
    items
}

/// The tree of the units, in order of appearance
fn folders_of(items: &[Item]) -> Vec<Folder> {
    let mut folders: Vec<Folder> = Vec::new();
    for i in items {
        let at = match folders.iter().position(|f| f.key == i.category) {
            Some(at) => at,
            None => {
                folders.push(Folder {
                    key: i.category.clone(),
                    name: SharedString::from(tr_str(&i.folder)),
                    subs: Vec::new(),
                });
                folders.len() - 1
            }
        };
        if !folders[at].subs.iter().any(|(k, _)| *k == i.sub) {
            folders[at].subs.push((i.sub.clone(), SharedString::from(tr_str(&i.sub_name))));
        }
    }
    folders
}

// ---- the view -----------------------------------------------------------------------------------------------------

/// A category of the tree: its key, its name and its subcategories (key and name), in order
struct Folder {
    key: Arc<str>,
    name: SharedString,
    subs: Vec<(Arc<str>, SharedString)>,
}

pub struct EffectPicker {
    core: Entity<Core>,
    target: Target,
    items: Vec<Item>,
    /// The core's page still on its way (a core in another process): the window says it is loading, and shows the
    /// units when the whole page is here, never a part of it
    fetch: Option<Fetch>,
    /// The tree, in order
    folders: Vec<Folder>,
    /// The category shown while the search is empty (`None`: All) and its subcategory (`None`: the whole category)
    folder: Option<Arc<str>>,
    sub: Option<Arc<str>>,
    /// The categories opened in the tree (the one chosen is always open)
    open: Vec<Arc<str>>,
    /// Only what comes from there (`classic`, `calf`, `guitarix`, `ladspa`)
    origin: Option<Arc<str>>,
    selected: Option<Arc<str>>,
    search: Entity<InputState>,
    query: String,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// The window's scale factor (the pictures are drawn at the pixels they are shown with)
    scale: f32,
    _subs: Vec<Subscription>,
}

impl EffectPicker {
    pub fn new(core: Entity<Core>, target: Target, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut fetch = Fetch::start(&core, target.kind(), cx);
        let (items, fetch) = if fetch.advance(&core, cx) {
            (items_of(&core, target.kind(), &fetch.infos(), cx), None)
        } else {
            (Vec::new(), Some(fetch))
        };
        let folders = folders_of(&items);
        let placeholder = match target.kind() {
            Kind::Effects => tr("Search effects"),
            Kind::Instruments => tr("Search instruments"),
            Kind::MidiEffects => tr("Search MIDI effects"),
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let typed = cx.subscribe(&search, |p: &mut EffectPicker, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let text = input.read(cx).value().to_string();
                p.set_query(&text, cx);
            }
        });
        let observe = cx.observe(&core, |p: &mut EffectPicker, _, cx| p.arrived(cx));
        let handle = search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        let mut p = EffectPicker {
            core,
            target,
            items,
            fetch,
            folders,
            folder: None,
            sub: None,
            open: Vec::new(),
            origin: None,
            selected: None,
            search,
            query: String::new(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            scale: window.scale_factor(),
            _subs: vec![typed, observe],
        };
        // (LM_PICKER=<category key> starts on that folder, for screenshots; `<category>/<sub>` on a subcategory)
        if let Ok(k) = std::env::var("LM_PICKER") {
            let (cat, sub) = k.split_once('/').map_or((k.as_str(), None), |(c, s)| (c, Some(s)));
            p.folder = p.folders.iter().find(|f| *f.key == *cat).map(|f| f.key.clone());
            p.sub = sub.and_then(|s| {
                p.folders.iter().find(|f| *f.key == *cat)?.subs.iter().find(|(k, _)| **k == *s).map(|(k, _)| k.clone())
            });
            p.open.extend(p.folder.clone());
        }
        p.fix_selection(cx);
        p.pump(cx);
        p
    }

    /// The core was heard from: the page it was asked for may be here now, and the units are made from it
    fn arrived(&mut self, cx: &mut Context<Self>) {
        if let Some(mut fetch) = self.fetch.take() {
            let core = self.core.clone();
            if fetch.advance(&core, cx) {
                self.items = items_of(&core, self.target.kind(), &fetch.infos(), cx);
                self.folders = folders_of(&self.items);
                self.fix_selection(cx);
                self.pump(cx);
            } else {
                self.fetch = Some(fetch);
            }
        }
        cx.notify();
    }

    /// What is typed in the search field: it filters by name across all the folders
    fn set_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = fold(text.trim());
        self.fix_selection(cx);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.pump(cx);
        cx.notify();
    }

    /// Aims the open window at another target of its kind
    fn retarget(&mut self, target: Target, cx: &mut Context<Self>) {
        self.target = target;
        cx.notify();
    }

    /// Whether a unit passes the search and the origin chip (not the tree)
    fn matches(&self, i: &Item) -> bool {
        self.origin.as_ref().is_none_or(|o| i.origin.as_ref() == Some(o))
            && self.query.split_whitespace().all(|w| i.key.contains(w))
    }

    /// The units shown: the search's matches in every folder while it has text, else the category's or the
    /// subcategory's (or all)
    fn shown(&self) -> Vec<&Item> {
        let searching = !self.query.is_empty();
        self.items
            .iter()
            .filter(|i| self.matches(i))
            .filter(|i| {
                searching
                    || match (&self.folder, &self.sub) {
                        (Some(f), Some(s)) => i.category == *f && i.sub == *s,
                        (Some(f), None) => i.category == *f,
                        _ => true,
                    }
            })
            .collect()
    }

    /// The selection stays when it is still shown; else it goes to the first card
    fn fix_selection(&mut self, _cx: &mut Context<Self>) {
        let first = {
            let shown = self.shown();
            if self.selected.as_ref().is_some_and(|s| shown.iter().any(|i| i.id == *s)) {
                return;
            }
            shown.first().map(|i| i.id.clone())
        };
        self.selected = first;
    }

    /// Chooses a category (its whole content) or a subcategory of it; `None`: All. A category chosen again closes
    /// and opens in the tree
    fn select_folder(&mut self, folder: Option<Arc<str>>, sub: Option<Arc<str>>, cx: &mut Context<Self>) {
        if let Some(f) = &folder {
            let again = self.folder.as_ref() == Some(f) && sub.is_none() && self.sub.is_none();
            if again && self.open.contains(f) {
                self.open.retain(|o| o != f);
            } else if !self.open.contains(f) {
                self.open.push(f.clone());
            }
        }
        self.folder = folder;
        self.sub = sub;
        self.fix_selection(cx);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.pump(cx);
        cx.notify();
    }

    /// An origin chip: only what comes from there; the same chip again shows all
    fn select_origin(&mut self, origin: Option<Arc<str>>, cx: &mut Context<Self>) {
        self.origin = if self.origin == origin { None } else { origin };
        self.fix_selection(cx);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.pump(cx);
        cx.notify();
    }

    fn select(&mut self, id: Arc<str>, cx: &mut Context<Self>) {
        self.selected = Some(id);
        cx.notify();
    }

    /// Moves the selection by `d` places (the arrows: a row is `COLS`)
    fn step(&mut self, d: isize, cx: &mut Context<Self>) {
        let (at, last) = {
            let shown = self.shown();
            if shown.is_empty() {
                return;
            }
            let at = self.selected.as_ref().and_then(|s| shown.iter().position(|i| i.id == *s));
            let next = match at {
                Some(a) => (a as isize + d).clamp(0, shown.len() as isize - 1) as usize,
                None => 0,
            };
            (next, shown[next].id.clone())
        };
        self.selected = Some(last);
        self.scroll.scroll_to_item(at);
        cx.notify();
    }

    /// Adds the selected unit (or replaces the insert with it) and closes
    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        self.add(&id, cx);
        window.remove_window();
    }

    /// What the explorer does with a unit, by its target
    fn add(&mut self, id: &str, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let Some(item) = self.items.iter().find(|i| &*i.id == id).cloned() else { return };
        match self.target {
            Target::Effect { channel, replace: Some(insert) } => replace_in(&core, channel, insert, &item.plugin, cx),
            Target::Effect { channel, replace: None } => add_to(&core, channel, &item.plugin, None, cx),
            Target::NewTrack => {
                add_instrument_track(&core, &item.name, &item.plugin, item.state.as_ref(), cx);
            }
            Target::Swap { track } => {
                swap_instrument(&core, track, &item.plugin, item.state.as_ref(), cx);
            }
            Target::NoteEffect { track } => add_note_effect(&core, track, &item.plugin, cx),
        }
    }

    /// Whether what the window adds to (the channel and the insert to replace, the track) is still there
    fn target_alive(&self, cx: &App) -> bool {
        let root = self.core.read(cx).port().root();
        match self.target {
            Target::Effect { channel, replace } => {
                model::channels(root).iter().find(|c| c.id == channel).is_some_and(|c| match replace {
                    Some(ins) => c.inserts.iter().any(|x| x.id == ins),
                    None => true,
                })
            }
            Target::NewTrack => true,
            Target::Swap { track } | Target::NoteEffect { track } => model::tracks(root).iter().any(|t| t.id == track),
        }
    }

    // --- the pictures

    /// Starts drawing the pictures of the units shown that have none yet, a few at a time, in the order they are shown
    fn pump(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<(Arc<str>, Arc<str>, Vec<(&'static str, &'static str)>)> = self
            .shown()
            .into_iter()
            // (a way to start the Sampler has the Sampler's face, in that source)
            .filter(|i| lm_gui_plugins::thumbs::has_faceplate(&i.plugin))
            .map(|i| (i.id.clone(), i.plugin.clone(), picture_fields(i.state.as_ref())))
            .collect();
        for (id, plugin_id, fields) in wanted {
            let busy = {
                let pics = cx.default_global::<Pictures>();
                if pics.drawing >= DRAWING_AT_ONCE {
                    return;
                }
                pics.by_plugin.contains_key(&id)
            };
            if busy {
                continue;
            }
            let defaults: lm_gui_plugins::thumbs::Defaults = schema_of(&self.core, &plugin_id, cx)
                .map(|s| s.params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect())
                .unwrap_or_default();
            let svg = cx.svg_renderer();
            let width = picture_width(self.scale);
            // (LM_PICKER, the screenshots' hook: a window nobody looks at is not painted, so the pictures are drawn
            // before its first frame)
            if std::env::var_os("LM_PICKER").is_some() {
                let image = lm_gui_plugins::thumbs::render_with(&plugin_id, &defaults, &fields, width, &svg);
                cx.default_global::<Pictures>().by_plugin.insert(id, image.map_or(Picture::Failed, Picture::Ready));
                continue;
            }
            let pics = cx.default_global::<Pictures>();
            pics.by_plugin.insert(id.clone(), Picture::Drawing);
            pics.drawing += 1;
            cx.spawn(async move |this, cx| {
                let plugin = plugin_id.clone();
                let image = cx
                    .background_executor()
                    .spawn(async move { lm_gui_plugins::thumbs::render_with(&plugin, &defaults, &fields, width, &svg) })
                    .await;
                cx.update(|app| {
                    let pics = app.default_global::<Pictures>();
                    pics.drawing = pics.drawing.saturating_sub(1);
                    pics.by_plugin.insert(id, image.map_or(Picture::Failed, Picture::Ready));
                });
                let _ = this.update(cx, |p, cx| {
                    p.pump(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // --- drawing

    /// A row of the tree: All (`key` none), a category, or a subcategory of one (`sub`)
    fn folder_row(
        &self,
        key: Option<Arc<str>>,
        sub: Option<Arc<str>>,
        name: SharedString,
        count: usize,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let searching = !self.query.is_empty();
        let on = if searching { key.is_none() } else { self.folder == key && self.sub == sub };
        let opened = key.as_ref().is_some_and(|k| sub.is_none() && (searching || self.open.contains(k)));
        let (target, target_sub) = (key.clone(), sub.clone());
        let id: SharedString = match (&key, &sub) {
            (None, _) => "ep-folder-all".into(),
            (Some(k), None) => format!("ep-folder-{k}").into(),
            (Some(k), Some(s)) => format!("ep-folder-{k}-{s}").into(),
        };
        let is_sub = sub.is_some();
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .h(px(if is_sub { 27. } else { 32. }))
            .pl(px(if is_sub { 40. } else { 12. }))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(9.))
            .cursor_pointer()
            .bg(c(if on { THEME.bg4 } else { THEME.bg2 }))
            .border_l_2()
            .border_color(c(if on { THEME.blue } else { THEME.bg2 }))
            .text_color(c(if on { THEME.text } else { THEME.text2 }))
            .when(!is_sub, |d| {
                d.child(crate::ui::icon(if opened || on { "folder_opened" } else { "folder" }).size(px(18.)))
            })
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(if is_sub { 12. } else { 12.5 }))
                    .child(name),
            )
            .child(div().text_size(px(11.)).text_color(c(THEME.text3)).child(count.to_string()))
            .on_click(cx.listener(move |p, _, _, cx| p.select_folder(target.clone(), target_sub.clone(), cx)))
            .into_any_element()
    }

    /// The picture of a unit inside its box: the faceplate at its proportions, a neutral plate while it is drawn, or
    /// the generic plate with the name for a unit without a face
    fn picture(&self, item: &Item, cx: &App) -> gpui::AnyElement {
        let plate = |w: f32, h: f32| div().w(px(w)).h(px(h)).flex().items_center().justify_center();
        let Some((fw, fh)) = lm_gui_plugins::thumbs::faceplate_size(&item.plugin) else {
            return generic_plate(&item.name, PICTURE_W, PLATE_H);
        };
        // the card's full width, at the unit's own aspect ratio
        // (a panel of its own, nearly square, is held to a height: it is a card, not the unit)
        let k = (PICTURE_W / fw).min(PICTURE_MAX_H / fh);
        let (w, h) = ((fw * k).round(), (fh * k).round());
        match cx.try_global::<Pictures>().and_then(|p| p.by_plugin.get(&item.id)) {
            Some(Picture::Ready(image)) => {
                plate(w, h).child(img(image.clone()).w(px(w)).h(px(h)).object_fit(ObjectFit::Fill)).into_any_element()
            }
            Some(Picture::Failed) => generic_plate(&item.name, PICTURE_W, PLATE_H),
            // being drawn, or about to be
            _ => plate(w, h).bg(c(THEME.bg3)).rounded(px(2.)).opacity(0.5).into_any_element(),
        }
    }

    fn card(&self, item: &Item, cx: &Context<Self>) -> gpui::AnyElement {
        let on = self.selected.as_ref() == Some(&item.id);
        let id = item.id.clone();
        let sid: SharedString = format!("ep-card-{}", item.id).into();
        let (pick, add) = (id.clone(), id);
        div()
            .id(sid.clone())
            .debug_selector(move || sid.to_string())
            .w(px(CARD_W))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(6.))
            .border_2()
            .border_color(if on { c(THEME.blue) } else { c(THEME.line) })
            .bg(c(THEME.bg2))
            .cursor_pointer()
            .overflow_hidden()
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, window, cx| {
                p.select(pick.clone(), cx);
                if ev.click_count() >= 2 {
                    p.selected = Some(add.clone());
                    p.commit(window, cx);
                }
            }))
            .child(
                div()
                    .relative()
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gradient(Along::Down, gpui::rgb(0x1b1c1f), gpui::rgb(0x0b0b0c), 0.0)
                    .child(self.picture(item, cx))
                    // where it comes from: a small badge on the corner of the picture
                    .children(item.origin.as_deref().map(|o| {
                        div()
                            .absolute()
                            .top(px(8.))
                            .left(px(8.))
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(3.))
                            .bg(gpui::rgba(0x000000b0))
                            .border_1()
                            .border_color(gpui::rgba(0xffffff30))
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::rgb(0xd7d9df))
                            .child(tr_str(origin_label(o)))
                    })),
            )
            .child(
                div()
                    .h(px(26.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.))
                    .text_color(c(if on { THEME.text } else { THEME.text2 }))
                    .font_weight(if on { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .child(item.name.clone()),
            )
            .into_any_element()
    }

    fn detail(&self, cx: &Context<Self>) -> gpui::AnyElement {
        let item = self.selected.as_ref().and_then(|s| self.items.iter().find(|i| i.id == *s));
        let replacing = matches!(self.target, Target::Effect { replace: Some(_), .. } | Target::Swap { .. });
        let (name, category, description) = match item {
            Some(i) => (
                i.name.clone(),
                {
                    // "Category › Subcategory", and where it comes from
                    let cat =
                        self.folders.iter().find(|f| f.key == i.category).map(|f| f.name.clone()).unwrap_or_default();
                    let sub = tr_str(&i.sub_name);
                    let mut line =
                        if sub == &*cat || i.sub == i.category { cat.to_string() } else { format!("{cat} › {sub}") };
                    if let Some(o) = i.origin.as_deref() {
                        line = format!("{line} · {}", tr_str(origin_label(o)));
                    }
                    SharedString::from(line)
                },
                i.description.clone(),
            ),
            None => (SharedString::default(), SharedString::default(), None),
        };
        div()
            .h(px(104.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(18.))
            .border_t_1()
            .border_color(c(THEME.line))
            .bg(c(THEME.bg2))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(name))
                    .child(div().text_size(px(11.)).text_color(c(THEME.text3)).child(category))
                    .child(
                        div()
                            .debug_selector(|| "ep-description".into())
                            .text_size(px(12.))
                            .text_color(c(THEME.text2))
                            .child(description.unwrap_or_default()),
                    ),
            )
            .child(
                div()
                    .id("ep-add")
                    .debug_selector(|| "ep-add".into())
                    .w(px(120.))
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .bg(c(if item.is_some() { THEME.green } else { THEME.bg4 }))
                    .text_color(c(THEME.on_accent))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .child(if replacing { tr("Replace") } else { tr("Add") })
                    .on_click(cx.listener(|p, _, window, cx| p.commit(window, cx))),
            )
            .into_any_element()
    }

    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let searching = !self.search.read(cx).value().is_empty();
        // keymap-ok: the picker is a search field with a grid: its arrows, Enter and Escape are the field's
        let key = ev.keystroke.key.as_str();
        match key {
            "escape" => window.remove_window(),
            "enter" => self.commit(window, cx),
            "down" => self.step(COLS as isize, cx),
            "up" => self.step(-(COLS as isize), cx),
            // (the sideways arrows are the field's while it has text)
            "right" if !searching => self.step(1, cx),
            "left" if !searching => self.step(-1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// A unit without a face: a plain dark plate with its name in the middle
fn generic_plate(name: &SharedString, w: f32, h: f32) -> gpui::AnyElement {
    div()
        .w(px(w))
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .px(px(10.))
        .rounded(px(3.))
        .bg(gpui::rgb(0x25262a))
        .border_1()
        .border_color(gpui::rgb(0x3a3b40))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::rgb(0xb9bbc2))
        .child(name.clone())
        .into_any_element()
}

impl Focusable for EffectPicker {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for EffectPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.target_alive(cx) {
            window.remove_window();
        }
        let shown: Vec<Item> = self.shown().into_iter().cloned().collect();
        // (pictures being drawn: another frame, so the window never waits for the next event to show them)
        if cx.try_global::<Pictures>().is_some_and(|p| p.drawing > 0) {
            lm_gui_plugins::pace::again(window, cx);
        }
        let searching = !self.query.is_empty();
        // the tree's counts: what the search and the origin chip leave in each, else what each holds
        let count_in = |key: Option<&Arc<str>>, sub: Option<&Arc<str>>| -> usize {
            self.items
                .iter()
                .filter(|i| key.is_none_or(|k| i.category == *k) && sub.is_none_or(|s| i.sub == *s))
                .filter(|i| self.matches(i))
                .count()
        };
        let mut folders = vec![self.folder_row(None, None, SharedString::from(tr("All")), count_in(None, None), cx)];
        for f in &self.folders {
            let n = count_in(Some(&f.key), None);
            if searching && n == 0 {
                continue;
            }
            folders.push(self.folder_row(Some(f.key.clone()), None, f.name.clone(), n, cx));
            // (a category opens into its subcategories; one that has only itself has none to open)
            let has_subs = f.subs.len() > 1 || f.subs.first().is_some_and(|(k, _)| *k != f.key);
            if has_subs && (searching || self.open.contains(&f.key)) {
                for (sk, sn) in &f.subs {
                    let n = count_in(Some(&f.key), Some(sk));
                    if !searching || n > 0 {
                        folders.push(self.folder_row(Some(f.key.clone()), Some(sk.clone()), sn.clone(), n, cx));
                    }
                }
            }
        }
        // the origin chips: the origins this explorer has
        let chips: Vec<gpui::AnyElement> = ORIGINS
            .iter()
            .filter(|o| self.items.iter().any(|i| i.origin.as_deref() == Some(**o)))
            .map(|o| {
                let on = self.origin.as_deref() == Some(*o);
                let key: Arc<str> = Arc::from(*o);
                let id: SharedString = format!("ep-origin-{o}").into();
                div()
                    .id(id.clone())
                    .debug_selector(move || id.to_string())
                    .h(px(24.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(c(if on { THEME.blue } else { THEME.line }))
                    .bg(c(if on { THEME.bg4 } else { THEME.bg2 }))
                    .text_size(px(11.))
                    .text_color(c(if on { THEME.text } else { THEME.text2 }))
                    .cursor_pointer()
                    .child(tr_str(origin_label(o)))
                    .on_click(cx.listener(move |p, _, _, cx| p.select_origin(Some(key.clone()), cx)))
                    .into_any_element()
            })
            .collect();
        let cards: Vec<gpui::AnyElement> = shown.iter().map(|i| self.card(i, cx)).collect();
        let empty = cards.is_empty();
        let grid_w = COLS as f32 * CARD_W + (COLS as f32 - 1.0) * CARD_GAP;
        div()
            .id("effect-picker")
            .debug_selector(|| "effect-picker".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(c(THEME.bg1))
            .text_color(c(THEME.text))
            .track_focus(&self.focus)
            // keymap-ok: text entry with a list, see `key_down`
            .capture_key_down(cx.listener(|p, ev: &KeyDownEvent, window, cx| p.key_down(ev, window, cx)))
            .child(
                div()
                    .h(px(52.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .border_b_1()
                    .border_color(c(THEME.line))
                    .bg(c(THEME.bg2))
                    .child(
                        div()
                            .id("ep-search")
                            .debug_selector(|| "ep-search".into())
                            .flex_1()
                            .child(crate::ui::text_entry(Input::new(&self.search).small().cleanable(true))),
                    )
                    .children(chips)
                    .child(div().text_size(px(11.)).text_color(c(THEME.text3)).child(if shown.len() == 1 {
                        tr("1 unit").to_string()
                    } else {
                        trf("{0} units", &[&shown.len()])
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .child(
                        div()
                            .id("ep-folders")
                            .w(px(220.))
                            .flex_none()
                            .overflow_y_scroll()
                            .py(px(6.))
                            .bg(c(THEME.bg2))
                            .border_r_1()
                            .border_color(c(THEME.line))
                            .children(folders),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("ep-grid")
                                    .flex_1()
                                    .min_h(px(0.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(
                                        div()
                                            .w(px(grid_w))
                                            .mx_auto()
                                            .py(px(14.))
                                            .flex()
                                            .flex_wrap()
                                            .gap(px(CARD_GAP))
                                            .content_start()
                                            .items_start()
                                            .children(cards)
                                            .when(empty, |d| {
                                                d.child(
                                                    div()
                                                        .debug_selector(|| "ep-empty".into())
                                                        .text_size(px(13.))
                                                        .text_color(c(THEME.text3))
                                                        .child(match self.target.kind() {
                                                            _ if self.fetch.is_some() => tr("Loading…"),
                                                            Kind::Effects => tr("No effect found"),
                                                            Kind::Instruments => tr("No instrument found"),
                                                            Kind::MidiEffects => tr("No MIDI effect found"),
                                                        }),
                                                )
                                            }),
                                    ),
                            )
                            .child(self.detail(cx)),
                    ),
            )
    }
}

/// The ids of the plugins that have a picture ready (the tests wait for them)
#[cfg(test)]
pub(crate) fn pictures_ready(cx: &App) -> std::collections::HashSet<Arc<str>> {
    cx.try_global::<Pictures>()
        .map(|p| p.by_plugin.iter().filter(|(_, v)| matches!(v, Picture::Ready(_))).map(|(k, _)| k.clone()).collect())
        .unwrap_or_default()
}

// ---- what the tests look at ---------------------------------------------------------------------------------------

/// The window open, if any: its view and its window
#[cfg(test)]
pub(crate) fn current(cx: &App) -> Option<(Entity<EffectPicker>, AnyWindowHandle)> {
    let g = cx.try_global::<PickerWindow>()?;
    Some((g.view.upgrade()?, g.window))
}

/// Adds what is selected, from inside the window's own context (what Enter and the button do)
#[cfg(test)]
pub(crate) fn add_selected_in_window(cx: &mut gpui::VisualTestContext) {
    use gpui::AppContext as _;
    let (view, handle) = cx.update(|_, app| current(app)).expect("the window is open");
    cx.update_window(handle, |_, window, app| view.update(app, |p, cx| p.add_selected(window, cx))).unwrap();
    cx.run_until_parked();
}

/// Chooses `id` in the open explorer and adds it (what a click on the card and Enter do)
#[cfg(test)]
pub(crate) fn pick_in_window(cx: &mut gpui::VisualTestContext, id: &str) {
    use gpui::AppContext as _;
    let (view, _) = cx.update(|_, app| current(app)).expect("the explorer is open");
    view.update(cx, |p, cx| p.choose(id, cx));
    add_selected_in_window(cx);
    // (the add was made from the explorer's window: the main one draws again to show it)
    // (a window closed under the main one: the pump runs and the main window draws before the next click)
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(20));
    cx.run_until_parked();
    cx.update(|w, app| {
        w.refresh();
        let _ = w.draw(app);
    });
    cx.executor().advance_clock(std::time::Duration::from_millis(20));
    cx.run_until_parked();
}

/// Draws the window once more (it notices there that its channel is gone)
#[cfg(test)]
pub(crate) fn redraw(cx: &mut gpui::VisualTestContext) {
    use gpui::AppContext as _;
    let handle = cx.update(|_, app| current(app).expect("the window is open").1);
    cx.update_window(handle, |_, window, _| window.refresh()).ok();
    cx.run_until_parked();
}

#[cfg(test)]
impl EffectPicker {
    /// The plugin ids shown, in order
    pub(crate) fn shown_ids(&self) -> Vec<String> {
        self.shown().iter().map(|i| i.id.to_string()).collect()
    }

    /// The categories: key and how many units each holds
    pub(crate) fn folder_list(&self) -> Vec<(String, usize)> {
        self.folders
            .iter()
            .map(|f| (f.key.to_string(), self.items.iter().filter(|i| i.category == f.key).count()))
            .collect()
    }

    /// The subcategories of a category: key, name and how many units each holds
    pub(crate) fn sub_list(&self, category: &str) -> Vec<(String, String, usize)> {
        let Some(f) = self.folders.iter().find(|f| &*f.key == category) else { return Vec::new() };
        f.subs
            .iter()
            .map(|(k, n)| {
                let count = self.items.iter().filter(|i| i.category == f.key && i.sub == *k).count();
                (k.to_string(), n.to_string(), count)
            })
            .collect()
    }

    /// The origin chips offered
    pub(crate) fn origins(&self) -> Vec<String> {
        ORIGINS
            .iter()
            .filter(|o| self.items.iter().any(|i| i.origin.as_deref() == Some(**o)))
            .map(|o| o.to_string())
            .collect()
    }

    /// The origin of a unit
    pub(crate) fn origin_of(&self, id: &str) -> Option<String> {
        self.items.iter().find(|i| &*i.id == id).and_then(|i| i.origin.as_deref().map(str::to_owned))
    }

    /// The category and the subcategory of a unit
    pub(crate) fn place_of(&self, id: &str) -> Option<(String, String)> {
        self.items.iter().find(|i| &*i.id == id).map(|i| (i.category.to_string(), i.sub.to_string()))
    }

    pub(crate) fn choose_sub(&mut self, category: &str, sub: &str, cx: &mut Context<Self>) {
        let (Some(c), Some(s)) = (
            self.folders.iter().find(|f| &*f.key == category).map(|f| f.key.clone()),
            self.folders
                .iter()
                .find(|f| &*f.key == category)
                .and_then(|f| f.subs.iter().find(|(k, _)| &**k == sub).map(|(k, _)| k.clone())),
        ) else {
            return;
        };
        self.select_folder(Some(c), Some(s), cx);
    }

    pub(crate) fn choose_origin(&mut self, origin: Option<&str>, cx: &mut Context<Self>) {
        self.select_origin(origin.map(Arc::from), cx);
    }

    /// The target it is aimed at
    pub(crate) fn target(&self) -> Target {
        self.target
    }

    pub(crate) fn selected_id(&self) -> Option<String> {
        self.selected.as_ref().map(|s| s.to_string())
    }

    pub(crate) fn choose_folder(&mut self, key: Option<&str>, cx: &mut Context<Self>) {
        let key = key.and_then(|k| self.folders.iter().find(|f| *f.key == *k).map(|f| f.key.clone()));
        self.select_folder(key, None, cx);
    }

    pub(crate) fn type_in_search(&mut self, text: &str, cx: &mut Context<Self>) {
        self.set_query(text, cx);
    }

    pub(crate) fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        self.select(Arc::from(id), cx);
    }

    pub(crate) fn add_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
    }

    pub(crate) fn arrow(&mut self, d: isize, cx: &mut Context<Self>) {
        self.step(d, cx);
    }

    pub(crate) fn replacing(&self) -> Option<NodeId> {
        match self.target {
            Target::Effect { replace, .. } => replace,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn the_search_ignores_case_and_accents() {
        assert_eq!(fold("Compréssor Ótimo ÇÃO"), "compressor otimo cao");
    }
}
