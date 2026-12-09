//! The "Add effect" window (I-23.5): a popup window that looks like a file explorer of gear. At the left the categories
//! as folders (with how many units each holds), at the top a search field, in the middle the grid of cards (the unit's
//! faceplate as the rack draws it, and its name under it) and at the bottom the selected unit with its description and
//! the Add button. The same window serves "Replace with" on an insert (it keeps its place in the chain).
//!
//! One at a time (opening it again focuses it, aimed at the new target); it closes on Escape, on adding, and when its
//! channel (or the insert it replaces) is gone. A click selects, a double click or Enter adds, the arrows move.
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
use lm_port::{BrowsePage, EditOp, EntryKind, NodeId, Pending, PluginInfo, Ref, Value};

use super::instrument::{apply_ops, plugin_name, schema_of};
use crate::core::Core;
use crate::model;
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
/// How wide the faceplates are drawn (device pixels): twice the box, for a sharp picture on a dense screen
const PICTURE_DEVICE_W: u32 = 800;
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

/// The one window open, if any
struct PickerWindow {
    window: AnyWindowHandle,
    view: WeakEntity<EffectPicker>,
}
impl Global for PickerWindow {}

/// Opens the window for `channel` (replacing the insert `replace` when given), or focuses the one open, aimed at it
pub fn open(core: Entity<Core>, channel: NodeId, replace: Option<NodeId>, cx: &mut App) {
    if let Some(open) = cx.try_global::<PickerWindow>().map(|g| (g.window, g.view.clone())) {
        let (window, view) = open;
        if view.update(cx, |p, cx| p.retarget(channel, replace, cx)).is_ok()
            && window.update(cx, |_, window, _| window.activate_window()).is_ok()
        {
            return;
        }
    }
    let title = title_of(replace.is_some());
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
        let picker = cx.new(|cx| EffectPicker::new(core, channel, replace, window, cx));
        *made.borrow_mut() = Some(picker.clone());
        cx.new(|cx| gpui_component::Root::new(picker, window, cx))
    });
    if let (Ok(handle), Some(view)) = (opened, slot.borrow_mut().take()) {
        cx.set_global(PickerWindow { window: handle.into(), view: view.downgrade() });
    }
}

fn title_of(replacing: bool) -> &'static str {
    if replacing { tr("Replace effect") } else { tr("Add effect") }
}

// ---- the catalogue ------------------------------------------------------------------------------------------------

/// One unit of the window
#[derive(Clone)]
struct Item {
    id: Arc<str>,
    name: SharedString,
    /// What the search looks into: the name and the id, lower case, without accents
    key: String,
    category: Arc<str>,
    /// The folder's name, in English, as the core gives it
    folder: Arc<str>,
    description: Option<SharedString>,
}

/// The order of the folders: what is not here comes before "Other" and the third-party formats
const ORDER: &[&str] = &[
    "classics",
    "dynamics",
    "filter",
    "eq",
    "distortion",
    "time",
    "delay-reverb",
    "stereo",
    "pitch",
    "guitar",
    "calf",
    "effect",
    "other",
    "third_party_clap",
    "third_party_vst3",
    "third_party_lv2",
    "third_party_ladspa",
    "third_party",
];

fn order_of(key: &str) -> usize {
    match ORDER.iter().position(|k| *k == key) {
        Some(i) => i,
        // an unknown category: after the known ones and before "Other"
        None => ORDER.iter().position(|k| *k == "effect").unwrap_or(ORDER.len()),
    }
}

/// The name of a folder when the core does not give one (the fake port's categories, an unknown one)
fn fallback_label(key: &str) -> &'static str {
    match key {
        "classics" => "Analog classics",
        "dynamics" => "Dynamics",
        "filter" | "eq" => "Filters and EQ",
        "distortion" => "Distortion",
        "time" | "delay-reverb" => "Delay, reverb and modulation",
        "stereo" => "Stereo",
        "pitch" => "Pitch and frequency",
        "guitar" => "Guitar rack",
        "calf" => "Calf Studio Gear",
        "third_party_clap" => "CLAP",
        "third_party_vst3" => "VST3",
        "third_party_lv2" => "LV2",
        "third_party_ladspa" => "LADSPA",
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

/// What the core says about the effects beyond `plugins()`: each one's category (key and the folder's name) and its
/// one-line description, from the browser's Effects page (the page stays in the core; the window is what shows it)
fn catalogue(core: &Entity<Core>, cx: &mut App) -> HashMap<Arc<str>, (Arc<str>, Arc<str>, Option<Arc<str>>)> {
    let mut out = HashMap::new();
    let Pending::Ready(Ok(top)) = core.update(cx, |c, _| c.browse(BrowsePage::Effects, None, false)) else {
        return out;
    };
    let text = |e: &lm_port::BrowseEntry, k: &str| e.info.get(k).and_then(Value::as_shared_text).cloned();
    let mut take = |e: &lm_port::BrowseEntry, folder: Option<&lm_port::BrowseEntry>| {
        let Some(id) = text(e, "plugin") else { return };
        let key =
            text(e, "category").or_else(|| folder.and_then(|f| text(f, "category"))).unwrap_or_else(|| "other".into());
        let label = folder.map_or_else(|| Arc::<str>::from(fallback_label(&key)), |f| f.name.clone());
        out.insert(id, (key, label, text(e, "description")));
    };
    for e in &top {
        match e.kind {
            EntryKind::Folder => {
                if let Pending::Ready(Ok(kids)) =
                    core.update(cx, |c, _| c.browse(BrowsePage::Effects, Some(e.id), false))
                {
                    for k in kids.iter().filter(|k| k.kind == EntryKind::Plugin) {
                        take(k, Some(e));
                    }
                }
            }
            EntryKind::Plugin => take(e, None),
            _ => {}
        }
    }
    out
}

fn items_of(core: &Entity<Core>, cx: &mut App) -> Vec<Item> {
    let plugins: Vec<PluginInfo> = core.read(cx).port().plugins();
    let more = catalogue(core, cx);
    let mut items: Vec<Item> = plugins
        .iter()
        .filter(|p| !p.instrument && &*p.category != "note")
        .map(|p| {
            let name = plugin_name(&plugins, &p.id);
            let category = more.get(&p.id).map_or_else(|| p.category.clone(), |m| m.0.clone());
            let folder = more.get(&p.id).map_or_else(|| Arc::<str>::from(fallback_label(&category)), |m| m.1.clone());
            Item {
                folder,
                key: format!("{} {}", fold(&name), fold(&p.id)),
                description: more.get(&p.id).and_then(|m| m.2.as_ref()).map(|d| SharedString::from(tr_str(d))),
                id: p.id.clone(),
                name,
                category,
            }
        })
        .collect();
    items.sort_by_key(|i| (order_of(&i.category), i.name.to_lowercase()));
    items
}

// ---- the view -----------------------------------------------------------------------------------------------------

pub struct EffectPicker {
    core: Entity<Core>,
    channel: NodeId,
    replace: Option<NodeId>,
    items: Vec<Item>,
    /// The folders, in order: key and name
    folders: Vec<(Arc<str>, SharedString)>,
    /// The folder shown while the search is empty (`None`: All)
    folder: Option<Arc<str>>,
    selected: Option<Arc<str>>,
    search: Entity<InputState>,
    query: String,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EffectPicker {
    pub fn new(
        core: Entity<Core>,
        channel: NodeId,
        replace: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let items = items_of(&core, cx);
        let mut folders: Vec<(Arc<str>, SharedString)> = Vec::new();
        for i in &items {
            if !folders.iter().any(|(k, _)| *k == i.category) {
                folders.push((i.category.clone(), SharedString::from(tr_str(&i.folder))));
            }
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search effects")));
        let typed = cx.subscribe(&search, |p: &mut EffectPicker, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let text = input.read(cx).value().to_string();
                p.set_query(&text, cx);
            }
        });
        let observe = cx.observe(&core, |_, _, cx| cx.notify());
        let handle = search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        let mut p = EffectPicker {
            core,
            channel,
            replace,
            items,
            folders,
            folder: None,
            selected: None,
            search,
            query: String::new(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _subs: vec![typed, observe],
        };
        // (LM_PICKER=<category key> starts on that folder, for screenshots)
        p.folder = std::env::var("LM_PICKER")
            .ok()
            .and_then(|k| p.folders.iter().find(|(f, _)| **f == *k).map(|(f, _)| f.clone()));
        p.fix_selection(cx);
        p.pump(cx);
        p
    }

    /// What is typed in the search field: it filters by name across all the folders
    fn set_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = fold(text.trim());
        self.fix_selection(cx);
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.pump(cx);
        cx.notify();
    }

    /// Aims the open window at another channel or insert
    fn retarget(&mut self, channel: NodeId, replace: Option<NodeId>, cx: &mut Context<Self>) {
        self.channel = channel;
        self.replace = replace;
        cx.notify();
    }

    /// The units shown: the search's matches in every folder while it has text, else the folder's (or all)
    fn shown(&self) -> Vec<&Item> {
        if !self.query.is_empty() {
            let words: Vec<&str> = self.query.split_whitespace().collect();
            return self.items.iter().filter(|i| words.iter().all(|w| i.key.contains(w))).collect();
        }
        match &self.folder {
            Some(f) => self.items.iter().filter(|i| i.category == *f).collect(),
            None => self.items.iter().collect(),
        }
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

    fn select_folder(&mut self, folder: Option<Arc<str>>, cx: &mut Context<Self>) {
        self.folder = folder;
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

    fn add(&mut self, id: &str, cx: &mut Context<Self>) {
        let core = self.core.clone();
        match self.replace {
            Some(insert) => replace_in(&core, self.channel, insert, id, cx),
            None => add_to(&core, self.channel, id, None, cx),
        }
    }

    /// Whether the channel (and the insert to replace) are still there
    fn target_alive(&self, cx: &App) -> bool {
        let chs = model::channels(self.core.read(cx).port().root());
        chs.iter().find(|c| c.id == self.channel).is_some_and(|c| match self.replace {
            Some(ins) => c.inserts.iter().any(|x| x.id == ins),
            None => true,
        })
    }

    // --- the pictures

    /// Starts drawing the pictures of the units shown that have none yet, a few at a time, in the order they are shown
    fn pump(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<Arc<str>> = self
            .shown()
            .into_iter()
            .filter(|i| lm_gui_plugins::thumbs::has_faceplate(&i.id))
            .map(|i| i.id.clone())
            .collect();
        for id in wanted {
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
            let defaults: lm_gui_plugins::thumbs::Defaults = schema_of(&self.core, &id, cx)
                .map(|s| s.params.iter().map(|p| (p.key, p.def, p.min, p.max)).collect())
                .unwrap_or_default();
            let svg = cx.svg_renderer();
            // (LM_PICKER, the screenshots' hook: a window nobody looks at is not painted, so the pictures are drawn
            // before its first frame)
            if std::env::var_os("LM_PICKER").is_some() {
                let image = lm_gui_plugins::thumbs::render(&id, &defaults, PICTURE_DEVICE_W, &svg);
                cx.default_global::<Pictures>().by_plugin.insert(id, image.map_or(Picture::Failed, Picture::Ready));
                continue;
            }
            let pics = cx.default_global::<Pictures>();
            pics.by_plugin.insert(id.clone(), Picture::Drawing);
            pics.drawing += 1;
            cx.spawn(async move |this, cx| {
                let plugin = id.clone();
                let image = cx
                    .background_executor()
                    .spawn(async move { lm_gui_plugins::thumbs::render(&plugin, &defaults, PICTURE_DEVICE_W, &svg) })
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

    fn folder_row(
        &self,
        key: Option<Arc<str>>,
        name: SharedString,
        count: usize,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let on = if self.query.is_empty() { self.folder == key } else { key.is_none() };
        let target = key.clone();
        let id: SharedString = format!("ep-folder-{}", key.as_deref().unwrap_or("all")).into();
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(9.))
            .cursor_pointer()
            .bg(c(if on { THEME.bg4 } else { THEME.bg2 }))
            .border_l_2()
            .border_color(c(if on { THEME.blue } else { THEME.bg2 }))
            .text_color(c(if on { THEME.text } else { THEME.text2 }))
            .child(crate::ui::icon(if on { "folder_opened" } else { "folder" }).size(px(18.)))
            .child(div().flex_1().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(12.5)).child(name))
            .child(div().text_size(px(11.)).text_color(c(THEME.text3)).child(count.to_string()))
            .on_click(cx.listener(move |p, _, _, cx| p.select_folder(target.clone(), cx)))
            .into_any_element()
    }

    /// The picture of a unit inside its box: the faceplate at its proportions, a neutral plate while it is drawn, or
    /// the generic plate with the name for a unit without a face
    fn picture(&self, item: &Item, cx: &App) -> gpui::AnyElement {
        let plate = |w: f32, h: f32| div().w(px(w)).h(px(h)).flex().items_center().justify_center();
        let Some((fw, fh)) = lm_gui_plugins::thumbs::faceplate_size(&item.id) else {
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
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(gpui::rgb(0x1b1c1f), 0.0),
                        gpui::linear_color_stop(gpui::rgb(0x0b0b0c), 1.0),
                    ))
                    .child(self.picture(item, cx)),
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
        let replacing = self.replace.is_some();
        let (name, category, description) = match item {
            Some(i) => (
                i.name.clone(),
                self.folders.iter().find(|(k, _)| *k == i.category).map(|(_, n)| n.clone()).unwrap_or_default(),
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
            window.request_animation_frame();
        }
        let searching = !self.query.is_empty();
        // the folders' counts: what the search found in each while it has text, else what each holds
        let count_in = |key: Option<&Arc<str>>| -> usize {
            let words: Vec<&str> = self.query.split_whitespace().collect();
            self.items
                .iter()
                .filter(|i| key.is_none_or(|k| i.category == *k))
                .filter(|i| words.iter().all(|w| i.key.contains(w)))
                .count()
        };
        let mut folders = vec![self.folder_row(None, SharedString::from(tr("All")), count_in(None), cx)];
        for (key, name) in &self.folders {
            let n = count_in(Some(key));
            if !searching || n > 0 {
                folders.push(self.folder_row(Some(key.clone()), name.clone(), n, cx));
            }
        }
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
                    .child(
                        div().text_size(px(11.)).text_color(c(THEME.text3)).child(trf("{0} units", &[&shown.len()])),
                    ),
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
                                                        .child(tr("No effect found")),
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

    /// The folders: key, name and how many units each holds
    pub(crate) fn folder_list(&self) -> Vec<(String, usize)> {
        self.folders
            .iter()
            .map(|(k, _)| (k.to_string(), self.items.iter().filter(|i| i.category == *k).count()))
            .collect()
    }

    pub(crate) fn selected_id(&self) -> Option<String> {
        self.selected.as_ref().map(|s| s.to_string())
    }

    pub(crate) fn choose_folder(&mut self, key: Option<&str>, cx: &mut Context<Self>) {
        let key = key.and_then(|k| self.folders.iter().find(|(f, _)| **f == *k).map(|(f, _)| f.clone()));
        self.select_folder(key, cx);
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
        self.replace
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
