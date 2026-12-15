//! Owner: agent C. The Biblioteca (library), the side panel that holds the files the program and the project have:
//! four tabs (Samples, Presets, Projects, Favourites), the Samples tab's two modes ("Do programa": the program's
//! samples; "Do projeto": the project's audio folder), one search field that filters the current tab, and a tree of
//! folders (collapsible, indented) with the files. Instruments and effects are not here: they are added from the
//! explorers (effect_picker.rs). A click previews a sample or preset; a double click or Enter sends the entry to the
//! active track or channel; the right button opens the menu (reveal, favourite, tags, the send actions); rows drag to
//! the arrangement and to the instrument window. The panel's state (tab, mode, hidden files) is kept in the
//! interface document under `library`. Everything goes through the browser service of the port (I-15).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, Global, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, Pixels, Point, Render, SharedString, Subscription, Window, anchored, deferred, div,
    prelude::*, px,
};
use gpui_component::Sizable;
use gpui_component::input::{Input, InputEvent, InputState};
use lm_port::{
    BrowseEntry, BrowsePage, EditOp, EntryId, EntryKind, PathStep, Pending, Ref, RequestId, ScanKind, Target, Value,
};

use super::ScreenCx;
use super::instrument::{apply_ops, cancel_target, run_action};
use crate::actions::{
    BrowserCloseFolder, BrowserDown, BrowserFind, BrowserOpenFolder, BrowserRefresh, BrowserSend, BrowserSendNew,
    BrowserUp,
};
use crate::model;
use crate::ui::{THEME, c, loading_component, tr, tr_str, trf};

/// What a row carries when dragged: a sample, a MIDI file, a preset or a project entry
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged(pub BrowseEntry);

/// The instrument track the browser sends to: the instrument window's, set by it (the legacy's "active instrument
/// track")
pub struct ActiveTrack(pub lm_port::NodeId);
impl Global for ActiveTrack {}

/// What the browser remembers between openings: the open folders, the hidden files (F-BRW-001/002). The tab and the
/// Samples mode are in the interface document (`library`), read when the panel opens
#[derive(Default)]
struct BrowserState {
    open: HashSet<EntryId>,
    hidden: bool,
}
impl Global for BrowserState {}

/// The panel's tabs. Instruments and effects are not among them: the explorers add those (effect_picker.rs)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Samples,
    Presets,
    Projects,
    Favorites,
}

const TABS: [Tab; 4] = [Tab::Samples, Tab::Presets, Tab::Projects, Tab::Favorites];

impl Tab {
    /// The tab's key in the interface document (`library.tab`)
    fn key(self) -> &'static str {
        match self {
            Tab::Samples => "samples",
            Tab::Presets => "presets",
            Tab::Projects => "projects",
            Tab::Favorites => "favorites",
        }
    }

    fn from_key(k: &str) -> Option<Tab> {
        TABS.into_iter().find(|t| t.key() == k)
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Samples => "Samples",
            Tab::Presets => "Presets",
            Tab::Projects => "Projects",
            Tab::Favorites => "Favourites",
        }
    }

    /// The word the core's search takes to keep the results to this tab (`type:` or `is:`)
    fn search_word(self) -> &'static str {
        match self {
            Tab::Samples => "type:samples",
            Tab::Presets => "type:presets",
            Tab::Projects => "type:projects",
            Tab::Favorites => "is:fav",
        }
    }
}

/// The Samples tab's two modes: the program's samples, or the current project's audio folder
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplesMode {
    Programa,
    Projeto,
}

impl SamplesMode {
    fn key(self) -> &'static str {
        match self {
            SamplesMode::Programa => "programa",
            SamplesMode::Projeto => "projeto",
        }
    }
    fn from_key(k: &str) -> SamplesMode {
        if k == "projeto" { SamplesMode::Projeto } else { SamplesMode::Programa }
    }
}

/// The legacy's file icons by kind (FileBrowser's): an open or closed folder, a sample, a MIDI file, a preset, a
/// project, a plugin
/// What a file loads into, from the core's table (`info.opened_by`, `info.format`, `info.field`)
struct Opener {
    plugin: Arc<str>,
    format: Option<String>,
    field: String,
    path: String,
}

fn opener(e: &BrowseEntry) -> Option<Opener> {
    let text = |k: &str| e.info.get(k).and_then(Value::as_text);
    Some(Opener {
        plugin: e.info.get("opened_by").and_then(Value::as_shared_text)?.clone(),
        format: text("format").map(str::to_owned),
        field: text("field")?.to_owned(),
        path: text("path")?.to_owned(),
    })
}

pub(crate) fn kind_icon_of(k: EntryKind, open: bool, ty: Option<&str>) -> &'static str {
    match (k, ty) {
        (EntryKind::Other, Some("soundfont" | "sfz" | "gig" | "patch" | "scale" | "keymap")) => return "soundfont_file",
        (EntryKind::Other, Some("drumsynth" | "voc" | "nam")) => return "sample_file",
        _ => {}
    }
    match k {
        EntryKind::Folder if open => "folder_opened",
        EntryKind::Folder => "folder",
        EntryKind::Audio => "sample_file",
        EntryKind::Midi => "midi_file",
        EntryKind::Preset => "preset_file",
        EntryKind::Project => "project_file",
        EntryKind::Plugin => "plugins",
        EntryKind::Other => "dont_know",
    }
}

const ROW_H: f32 = 18.0;

/// The text the core's search gets: the tab's word and what was typed
pub fn compose_query(tab: Tab, typed: &str) -> String {
    format!("{} {}", tab.search_word(), typed.trim()).trim().to_owned()
}

/// The waveform thumbnail's bars: `width` columns of (min, max) from the peak pairs, each in -1..1
pub fn thumb_columns(pairs: &[(i16, i16)], width: usize) -> Vec<(f32, f32)> {
    if pairs.is_empty() || width == 0 {
        return Vec::new();
    }
    (0..width)
        .map(|x| {
            let a = x * pairs.len() / width;
            let b = (((x + 1) * pairs.len()).div_ceil(width)).clamp(a + 1, pairs.len());
            let (lo, hi) = pairs[a..b].iter().fold((i16::MAX, i16::MIN), |(l, h), p| (l.min(p.0), h.max(p.1)));
            (f32::from(lo) / 32768.0, f32::from(hi) / 32768.0)
        })
        .collect()
}

pub struct Browser {
    scx: ScreenCx,
    tab: Tab,
    mode: SamplesMode,
    search: Entity<InputState>,
    query: String,
    results: Option<Vec<BrowseEntry>>,
    /// the children read so far, by folder (None: the page's top); a `Waiting` answer is asked again next frame
    children: HashMap<Option<EntryId>, Arc<[BrowseEntry]>>,
    sel: Option<EntryId>,
    /// the preview being prepared or playing
    preview: Option<(BrowseEntry, Option<lm_port::Preview>)>,
    /// the preview being prepared, by request
    preview_req: Option<RequestId>,
    /// listings and the search that wait for the core
    waiting: HashMap<Option<EntryId>, RequestId>,
    search_req: Option<RequestId>,
    /// the waveform of the preview: its pairs, for the thumbnail
    thumb: Option<(EntryId, Arc<[(i16, i16)]>)>,
    /// The preview whose peaks are on their way: its thumbnail is made when they come
    thumb_retry: Option<lm_port::Preview>,
    menu: Option<(BrowseEntry, Point<Pixels>)>,
    /// "Tags…" asked from the menu (the field is made when drawing, which has the window)
    tags_wanted: Option<BrowseEntry>,
    /// The tags being typed for a file: its path and the field (Enter keeps them)
    tags: Option<(String, Entity<InputState>)>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

/// The icon of a tab's empty state
pub fn empty_icon_of(tab: Tab) -> &'static str {
    match tab {
        Tab::Samples => "sample_file",
        Tab::Presets => "preset_file",
        Tab::Projects => "project_file",
        Tab::Favorites => "star",
    }
}

/// The name a row shows: a file's extension is left out (the type's icon says what it is)
fn shown_name(e: &BrowseEntry) -> String {
    match e.kind {
        EntryKind::Folder | EntryKind::Other => e.name.to_string(),
        _ => match e.name.rsplit_once('.') {
            Some((stem, ext))
                if !stem.is_empty()
                    && (1..=5).contains(&ext.len())
                    && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
            {
                stem.to_string()
            }
            _ => e.name.to_string(),
        },
    }
}

/// The project's name says it is saved: an untitled project has no name of its own (the core's placeholder)
pub fn is_saved_project(name: &str) -> bool {
    !(name.is_empty() || name == "untitled" || name.starts_with("untitled-"))
}

/// A sample's length as the row shows it: `m:ss`, from the core's `seconds`
fn duration_text(e: &BrowseEntry) -> Option<String> {
    let secs = e.info.get("seconds").and_then(|v| v.as_real().or(v.as_int().map(|i| i as f64)))?;
    let total = secs.round().max(0.0) as u64;
    Some(format!("{}:{:02}", total / 60, total % 60))
}

impl Browser {
    pub fn new(scx: ScreenCx, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search")));
        let sub = cx.subscribe(&search, |b: &mut Browser, input, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let q = input.read(cx).value().to_string();
                b.start_search(q, cx);
            }
        });
        let observe = cx.observe(&scx.core, |_, _, cx| cx.notify());
        // the tab, the mode and the hidden files as the interface document kept them (`library`)
        let lib = scx.core.read(cx).port().ui().get("library").cloned().unwrap_or(Value::NULL);
        let tab = lib.get("tab").and_then(Value::as_text).and_then(Tab::from_key).unwrap_or(Tab::Samples);
        let mode = SamplesMode::from_key(lib.get("samples").and_then(Value::as_text).unwrap_or(""));
        cx.default_global::<BrowserState>().hidden = lib.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        Browser {
            scx,
            tab,
            mode,
            search,
            query: String::new(),
            results: None,
            children: HashMap::new(),
            sel: None,
            preview: None,
            preview_req: None,
            waiting: HashMap::new(),
            search_req: None,
            thumb: None,
            thumb_retry: None,
            menu: None,
            tags_wanted: None,
            tags: None,
            focus: cx.focus_handle(),
            _subs: vec![sub, observe],
        }
    }

    /// Writes a key of the `library` object of the interface document
    fn remember(&self, key: &str, v: Value, cx: &mut Context<Self>) {
        let core = self.scx.core.clone();
        let path = vec![PathStep::key("library"), PathStep::key(key)];
        core.update(cx, |c, _| c.report(|pt| pt.set_ui(path, v)));
    }

    fn set_tab(&mut self, t: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.set_value("", window, cx));
        self.query.clear();
        self.tab = t;
        self.children.clear();
        self.results = None;
        self.remember("tab", Value::text(t.key()), cx);
        cx.notify();
    }

    fn set_mode(&mut self, m: SamplesMode, cx: &mut Context<Self>) {
        self.mode = m;
        self.children.clear();
        self.results = None;
        self.remember("samples", Value::text(m.key()), cx);
        cx.notify();
    }

    /// The core's page behind the tab: Samples in "Do projeto" is the project's audio folder
    fn list_page(&self) -> BrowsePage {
        match (self.tab, self.mode) {
            (Tab::Samples, SamplesMode::Programa) => BrowsePage::Samples,
            (Tab::Samples, SamplesMode::Projeto) => BrowsePage::ProjectFiles,
            (Tab::Presets, _) => BrowsePage::Presets,
            (Tab::Projects, _) => BrowsePage::Projects,
            (Tab::Favorites, _) => BrowsePage::Favorites,
        }
    }

    /// Whether the project has been saved (an untitled one has no folder of its own to list)
    fn project_saved(&self, cx: &App) -> bool {
        let name =
            self.scx.core.read(cx).port().status().get("project").and_then(|p| p.get("name")).and_then(Value::as_text);
        is_saved_project(name.unwrap_or(""))
    }

    /// A folder's children (or the page's top): asked to the port; a `Waiting` answer is taken in `poll`
    /// (shared: a listing is not copied each time it is asked for)
    fn children_of(&mut self, parent: Option<EntryId>, cx: &mut Context<Self>) -> Arc<[BrowseEntry]> {
        if let Some(v) = self.children.get(&parent) {
            return v.clone();
        }
        if self.waiting.contains_key(&parent) {
            return Arc::from(Vec::new());
        }
        let page = self.list_page();
        let hidden = cx.try_global::<BrowserState>().is_some_and(|s| s.hidden);
        match self.scx.core.update(cx, |core, _| core.browse(page, parent, hidden)) {
            Pending::Ready(Ok(v)) => {
                let shared: Arc<[BrowseEntry]> = Arc::from(v);
                self.children.insert(parent, shared.clone());
                shared
            }
            Pending::Waiting(id) => {
                self.waiting.insert(parent, id);
                Arc::from(Vec::new())
            }
            _ => Arc::from(Vec::new()),
        }
    }

    /// The answers that came from the core: listings, the search, the preview
    fn poll(&mut self, cx: &mut Context<Self>) {
        let core = self.scx.core.clone();
        if let Some(p) = self.thumb_retry.clone() {
            self.set_thumb(&p, cx);
        }
        let ids: Vec<(Option<EntryId>, RequestId)> = self.waiting.iter().map(|(k, v)| (*k, *v)).collect();
        for (parent, id) in ids {
            if let Some(answer) = core.update(cx, |c, _| c.take_entries(id)) {
                self.waiting.remove(&parent);
                self.children.insert(parent, Arc::from(answer.unwrap_or_default()));
            }
        }
        if let Some(id) = self.search_req
            && let Some(answer) = core.update(cx, |c, _| c.take_entries(id))
        {
            self.search_req = None;
            self.results = Some(answer.unwrap_or_default());
        }
        if let Some(id) = self.preview_req
            && let Some(answer) = core.update(cx, |c, _| c.take_preview(id))
        {
            self.preview_req = None;
            if let Ok(p) = answer {
                let entry = p.entry;
                self.set_thumb(&p, cx);
                core.update(cx, |c, _| c.port_mut().preview_play(entry, 0));
                if let Some((_, slot)) = self.preview.as_mut() {
                    *slot = Some(p);
                }
            } else {
                self.preview = None;
            }
        }
    }

    /// The waveform of a prepared preview, from the peaks service: the first level that fits a thumbnail. A core in
    /// another process answers later: `Err(())` says it is on its way (`poll` asks again when the core is heard from;
    /// the port keeps what arrived, and asks no second time what is in flight)
    #[allow(clippy::result_unit_err)]
    fn thumbnail(&self, p: &lm_port::Preview, cx: &mut Context<Self>) -> Result<Option<Arc<[(i16, i16)]>>, ()> {
        const WANT: u64 = 600;
        self.scx.core.update(cx, |c, _| {
            for level in 0..=12u8 {
                let head = match c.port_mut().peaks(&p.resource, level, 0, 1) {
                    Pending::Ready(Ok(h)) => h,
                    Pending::Waiting(_) => return Err(()),
                    Pending::Ready(Err(_)) => return Ok(None),
                };
                let pairs = head.length / head.samples_per_pair.max(1) + 1;
                if pairs <= WANT || level == 12 {
                    return match c.port_mut().peaks(&p.resource, level, 0, pairs) {
                        Pending::Ready(Ok(b)) => Ok(Some(b.pairs)),
                        Pending::Waiting(_) => Err(()),
                        Pending::Ready(Err(_)) => Ok(None),
                    };
                }
            }
            Ok(None)
        })
    }

    /// Makes the thumbnail of `p`, or keeps it to make when the peaks arrive
    fn set_thumb(&mut self, p: &lm_port::Preview, cx: &mut Context<Self>) {
        match self.thumbnail(p, cx) {
            Ok(t) => {
                self.thumb = t.map(|t| (p.entry, t));
                self.thumb_retry = None;
            }
            Err(()) => self.thumb_retry = Some(p.clone()),
        }
    }

    /// The search field: it filters the current tab. In "Do projeto" the project's files are filtered by name (they
    /// are few); elsewhere the core searches the tab's kind. A new search replaces the last one, whose answer is no
    /// longer waited for; its loading is on Scan(Library)
    fn start_search(&mut self, q: String, cx: &mut Context<Self>) {
        self.query = q;
        if let Some(old) = self.search_req.take() {
            self.scx.core.update(cx, |core, _| core.forget_request(old));
        }
        if self.query.trim().is_empty() || self.local_filter() {
            self.results = None;
        } else {
            let composed = compose_query(self.tab, &self.query);
            match self.scx.core.update(cx, |core, _| core.search(&composed)) {
                Pending::Ready(Ok(v)) => self.results = Some(v),
                Pending::Waiting(id) => self.search_req = Some(id),
                _ => {}
            }
        }
        cx.notify();
    }

    /// The Samples tab in "Do projeto" filters its listing itself
    fn local_filter(&self) -> bool {
        self.tab == Tab::Samples && self.mode == SamplesMode::Projeto
    }

    /// The rows shown, in order (what the keys walk), with their depth. Plugins are not listed here: instruments and
    /// effects are added from the explorers (effect_picker.rs)
    fn rows(&mut self, cx: &mut Context<Self>) -> Vec<(BrowseEntry, usize)> {
        if let Some(r) = &self.results {
            return r.iter().filter(|e| e.kind != EntryKind::Plugin).map(|e| (e.clone(), 0)).collect();
        }
        let mut out = Vec::new();
        if self.list_page() == BrowsePage::ProjectFiles {
            // the project's audio folder is the one top folder: its files are the list
            let top = self.children_of(None, cx);
            match &*top {
                [only] if only.kind == EntryKind::Folder => self.walk(Some(only.id), 0, &mut out, cx),
                _ => out.extend(top.iter().map(|e| (e.clone(), 0))),
            }
            if self.local_filter() && !self.query.trim().is_empty() {
                let q = self.query.trim().to_lowercase();
                out.retain(|(e, _)| e.kind != EntryKind::Folder && shown_name(e).to_lowercase().contains(&q));
            }
            return out;
        }
        self.walk(None, 0, &mut out, cx);
        out.retain(|(e, _)| e.kind != EntryKind::Plugin);
        out
    }

    fn walk(
        &mut self,
        parent: Option<EntryId>,
        depth: usize,
        out: &mut Vec<(BrowseEntry, usize)>,
        cx: &mut Context<Self>,
    ) {
        for e in self.children_of(parent, cx).iter().cloned() {
            let open =
                e.kind == EntryKind::Folder && cx.try_global::<BrowserState>().is_some_and(|s| s.open.contains(&e.id));
            let id = e.id;
            out.push((e, depth));
            if open {
                self.walk(Some(id), depth + 1, out, cx);
            }
        }
    }

    fn toggle_folder(&mut self, id: EntryId, open: Option<bool>, cx: &mut Context<Self>) {
        let s = cx.default_global::<BrowserState>();
        let now = s.open.contains(&id);
        if open.unwrap_or(!now) {
            s.open.insert(id);
        } else {
            s.open.remove(&id);
        }
        cx.notify();
    }

    /// A click on a file previews it (F-BRW-005): samples, presets and plugins of instruments
    fn select(&mut self, e: &BrowseEntry, preview: bool, cx: &mut Context<Self>) {
        self.sel = Some(e.id);
        self.menu = None;
        if e.kind == EntryKind::Folder {
            self.toggle_folder(e.id, None, cx);
            return;
        }
        if preview && matches!(e.kind, EntryKind::Audio | EntryKind::Preset | EntryKind::Plugin) {
            self.start_preview(e.clone(), cx);
        }
        cx.notify();
    }

    fn start_preview(&mut self, e: BrowseEntry, cx: &mut Context<Self>) {
        let id = e.id;
        self.thumb = None;
        self.thumb_retry = None;
        if let Some(old) = self.preview_req.take() {
            self.scx.core.update(cx, |core, _| core.forget_request(old));
        }
        let r = self.scx.core.update(cx, |core, _| core.prepare_preview(id));
        match r {
            Pending::Ready(Ok(p)) => {
                self.set_thumb(&p, cx);
                self.scx.core.update(cx, |core, _| core.port_mut().preview_play(id, 0));
                self.preview = Some((e, Some(p)));
            }
            // asked: `poll` plays it when it is prepared (the loading line shows meanwhile)
            Pending::Waiting(req) => {
                self.preview_req = Some(req);
                self.preview = Some((e, None));
            }
            _ => self.preview = None,
        }
        cx.notify();
    }

    fn stop_preview(&mut self, cx: &mut Context<Self>) {
        self.thumb_retry = None;
        if let Some(old) = self.preview_req.take() {
            self.scx.core.update(cx, |core, _| core.forget_request(old));
        }
        if self.preview.take().is_some() {
            self.scx.core.update(cx, |core, _| core.port_mut().preview_stop());
            cx.notify();
        }
    }

    fn step(&mut self, d: i32, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if rows.is_empty() {
            return;
        }
        let at = self
            .sel
            .and_then(|s| rows.iter().position(|(e, _)| e.id == s))
            .map_or(if d > 0 { -1 } else { 0 }, |k| k as i32);
        let (e, _) = rows[(at + d).clamp(0, rows.len() as i32 - 1) as usize].clone();
        self.sel = Some(e.id);
        // ↑/↓ preview the samples as they pass (F-BRW-005)
        if e.kind == EntryKind::Audio {
            self.start_preview(e, cx);
        }
        cx.notify();
    }

    fn selected(&mut self, cx: &mut Context<Self>) -> Option<BrowseEntry> {
        let s = self.sel?;
        self.rows(cx).into_iter().map(|(e, _)| e).find(|e| e.id == s)
    }

    /// The active instrument track: the instrument window's, else the first with an instrument
    fn active_track(&self, cx: &App) -> Option<(lm_port::NodeId, Option<Instrument>)> {
        let tracks = model::tracks(self.scx.core.read(cx).port().root());
        let want = cx.try_global::<ActiveTrack>().map(|a| a.0);
        tracks
            .iter()
            .find(|t| Some(t.id) == want)
            .or_else(|| tracks.iter().find(|t| t.instrument.is_some()))
            .map(|t| (t.id, t.instrument.clone()))
    }

    /// Double click / Enter (F-BRW-006): a preset loads on its plugin; a project opens
    fn send(&mut self, e: &BrowseEntry, cx: &mut Context<Self>) {
        let core = self.scx.core.clone();
        let plugin = e.info.get("plugin").and_then(Value::as_shared_text).cloned();
        let plugins = core.read(cx).port().plugins();
        match e.kind {
            EntryKind::Preset => {
                let Some(plugin) = plugin else { return };
                let root = core.read(cx).port().root().clone();
                // the instrument of the active track, or the first node of that plugin
                let node = self
                    .active_track(cx)
                    .and_then(|(_, i)| i)
                    .filter(|(_, p)| *p == plugin)
                    .map(|(n, _)| n)
                    .or_else(|| {
                        model::tracks(&root)
                            .into_iter()
                            .filter_map(|t| t.instrument)
                            .find(|(_, p)| *p == plugin)
                            .map(|(n, _)| n)
                    })
                    .or_else(|| {
                        model::channels(&root)
                            .into_iter()
                            .flat_map(|c| c.inserts)
                            .find(|x| x.plugin == plugin)
                            .map(|x| x.id)
                    });
                if let Some(node) = node {
                    let params =
                        Value::object([("node", Value::text(node.to_string())), ("entry", Value::int(e.id.0 as i64))]);
                    run_action(&core, "plugin.load_preset", params, cx);
                }
            }
            EntryKind::Project => run_action(&core, "project.open_entry", Value::int(e.id.0 as i64), cx),
            // a sample or a MIDI file: a new track at the playhead (F-BRW-006)
            EntryKind::Audio | EntryKind::Midi => {
                if let Some(path) = e.info.get("path").and_then(Value::as_text) {
                    let tick = super::browser_drop::playhead_tick(&core, cx);
                    super::files::import_server_paths(&core, &[std::path::PathBuf::from(path)], tick, cx);
                }
            }
            // a tuning file goes to the active track; a bank or a sample is loaded in the instrument that opens it
            EntryKind::Other => {
                let Some(path) = e.info.get("path").and_then(Value::as_text).map(str::to_owned) else { return };
                let Some((track, current)) = self.active_track(cx) else { return };
                match e.info.get("type").and_then(Value::as_text) {
                    Some(kind @ ("scale" | "keymap")) => {
                        let action = if kind == "scale" { "tuning.set_scale" } else { "tuning.set_keymap" };
                        let params =
                            Value::object([("track", Value::text(track.to_string())), ("path", Value::text(path))]);
                        run_action(&core, action, params, cx);
                    }
                    _ => {
                        let Some(o) = opener(e) else { return };
                        if plugins.iter().any(|x| x.id == o.plugin && x.instrument) {
                            self.load_bank(track, current, &o, cx);
                        }
                    }
                }
            }
            EntryKind::Folder | EntryKind::Plugin => {}
        }
    }

    /// A bank, an SFZ, a patch or a sample into the instrument of `track`: that plugin (swapped in when the track plays
    /// another), the source it needs, and the file in its field (`plugin.load_into_field`: one undo step)
    fn load_bank(&mut self, track: lm_port::NodeId, current: Option<Instrument>, o: &Opener, cx: &mut Context<Self>) {
        let core = self.scx.core.clone();
        let same = current.is_some_and(|(_, p)| p == o.plugin);
        let state = match &o.format {
            Some(f) => Value::object([("format", Value::text(f.as_str()))]),
            None => Value::empty_object(),
        };
        let ok = if !same {
            let node = Value::object([("plugin", Value::text(o.plugin.clone())), ("state", state)]);
            apply_ops(&core, "Swap the instrument", vec![EditOp::set(track, &["instrument"], node)], cx)
        } else if let Some(f) = &o.format {
            let op = EditOp::set(track, &["instrument", "state", "format"], Value::text(f.as_str()));
            apply_ops(&core, "Choose the source", vec![op], cx)
        } else {
            true
        };
        if ok {
            let params = Value::object([
                ("node", Value::text(track.to_string())),
                ("field", Value::text(o.field.as_str())),
                ("path", Value::text(o.path.as_str())),
            ]);
            run_action(&core, "plugin.load_into_field", params, cx);
        }
    }

    /// A new instrument track with `plugin`, made active; `None` when the core did not make it at once
    fn new_track(
        &mut self,
        name: &str,
        plugin: &str,
        state: Option<Value>,
        cx: &mut Context<Self>,
    ) -> Option<lm_port::NodeId> {
        let core = self.scx.core.clone();
        let index = model::tracks(core.read(cx).port().root()).len();
        let mut instrument = Value::object([("plugin", Value::text(plugin))]);
        if let Some(state) = state {
            instrument = instrument.with("state", state);
        }
        let node = Value::object([("name", Value::text(name)), ("instrument", instrument)]);
        let op = EditOp::Insert { temp: 1, parent: Ref::Id(lm_port::ROOT), list: "tracks".into(), index, node };
        if !apply_ops(&core, "Add instrument track", vec![op], cx) {
            return None;
        }
        let id = model::tracks(core.read(cx).port().root()).get(index).map(|t| t.id)?;
        cx.set_global(ActiveTrack(id));
        Some(id)
    }

    /// Shift+Enter and "New track" (F-BRW-006, F-BRW-008): the entry on a new instrument track of its own. A sample or
    /// a MIDI file already becomes a track at the playhead
    fn send_new(&mut self, e: &BrowseEntry, cx: &mut Context<Self>) {
        let plugins = self.scx.core.read(cx).port().plugins();
        let plugin = e.info.get("plugin").and_then(Value::as_shared_text).cloned();
        match e.kind {
            EntryKind::Preset => {
                if let Some(plugin) = plugin
                    && plugins.iter().any(|x| x.id == plugin && x.instrument)
                    && self.new_track(&e.name, &plugin, None, cx).is_some()
                {
                    self.send(e, cx);
                }
            }
            EntryKind::Other => {
                if let Some(o) = opener(e)
                    && plugins.iter().any(|x| x.id == o.plugin && x.instrument)
                    && let Some(track) = self.new_track(&e.name, &o.plugin, None, cx)
                {
                    self.load_bank(track, Some((track, o.plugin.clone())), &o, cx);
                }
            }
            _ => self.send(e, cx),
        }
    }

    /// A sample in a plugin that plays one (a Sampler, SlicerT) on a new track (F-BRW-008)
    fn sample_in(
        &mut self,
        e: &BrowseEntry,
        plugin: &'static str,
        format: Option<&str>,
        field: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = e.info.get("path").and_then(Value::as_text) else { return };
        let o = Opener {
            plugin: Arc::from(plugin),
            format: format.map(str::to_owned),
            field: field.to_owned(),
            path: path.to_owned(),
        };
        if let Some(track) = self.new_track(&e.name, plugin, None, cx) {
            self.load_bank(track, Some((track, o.plugin.clone())), &o, cx);
        }
    }

    /// The tabs: the four pages of the panel, as compact text tabs
    fn tabs(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .gap(px(2.))
            .px(px(8.))
            .pt(px(6.))
            .children(TABS.into_iter().map(|t| {
                let active = self.tab == t;
                div()
                    .id(SharedString::from(format!("br-tab-{t:?}")))
                    .debug_selector(move || format!("br-tab-{t:?}"))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .text_size(px(12.))
                    .text_color(c(if active { THEME.text } else { THEME.text2 }))
                    .when(active, |d| d.bg(c(THEME.bg4)).font_weight(FontWeight::SEMIBOLD))
                    .hover(|d| d.bg(c(THEME.bg3)))
                    .cursor_pointer()
                    .child(tr(t.label()))
                    .on_click(cx.listener(move |b, _, window, cx| b.set_tab(t, window, cx)))
            }))
            .into_any_element()
    }

    /// The Samples tab's two modes, a two-way toggle under the tabs (the Samples tab only)
    fn modes(&self, cx: &Context<Self>) -> AnyElement {
        let segment = |m: SamplesMode, label: &'static str| {
            let active = self.mode == m;
            let key = m.key();
            div()
                .id(SharedString::from(format!("br-mode-{key}")))
                .debug_selector(move || format!("br-mode-{key}"))
                .flex_1()
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_size(px(11.))
                .text_color(c(if active { THEME.text } else { THEME.text2 }))
                .when(active, |d| d.bg(c(THEME.bg4)))
                .cursor_pointer()
                .child(tr(label))
                .on_click(cx.listener(move |b, _, _, cx| b.set_mode(m, cx)))
        };
        div()
            .flex()
            .gap(px(2.))
            .mx(px(8.))
            .p(px(2.))
            .rounded(px(5.))
            .bg(c(THEME.bg2))
            .child(segment(SamplesMode::Programa, "Do programa"))
            .child(segment(SamplesMode::Projeto, "Do projeto"))
            .into_any_element()
    }

    /// The empty state of the current tab, in words the user can act on (pt-BR): its title and what to do
    fn empty_state(&self, cx: &App) -> Option<(&'static str, &'static str)> {
        match (self.tab, self.mode) {
            (Tab::Samples, SamplesMode::Projeto) if !self.project_saved(cx) => Some((
                "Save the project to see its files",
                "The recordings and the audio you import are kept in the project's folder.",
            )),
            (Tab::Samples, SamplesMode::Projeto) => {
                Some(("No project file yet", "Recordings, imported audio and renders appear here."))
            }
            (Tab::Samples, SamplesMode::Programa) => {
                Some(("No sample found", "Add sample folders in the program's settings."))
            }
            (Tab::Presets, _) => Some(("No preset yet", "Save a preset on an instrument or an effect.")),
            (Tab::Projects, _) => Some(("No project found", "The projects in the projects folder appear here.")),
            (Tab::Favorites, _) => Some(("No favourite yet", "Right-click an item and choose Add to the favourites.")),
        }
    }

    /// The icon of the empty state: the kind of thing the tab lists (`has_icon` holds every one of them)
    fn empty_icon(&self) -> &'static str {
        empty_icon_of(self.tab)
    }

    /// Enter in the tags field: the typed tags become the file's (`browser.set_tags`), and the search runs again
    fn save_tags(&mut self, typed: &str, cx: &mut Context<Self>) {
        let Some((path, _)) = self.tags.take() else { return };
        let tags = typed.split(',').map(|t| Value::text(t.trim()));
        let params = Value::object([("path", Value::text(path)), ("tags", Value::list(tags))]);
        let core = self.scx.core.clone();
        run_action(&core, "browser.set_tags", params, cx);
        let q = self.query.clone();
        self.start_search(q, cx);
        cx.notify();
    }

    fn set_favorite(&mut self, e: &BrowseEntry, on: bool, cx: &mut Context<Self>) {
        let id = e.id;
        self.scx.core.update(cx, |core, _| {
            core.report(|pt| pt.set_favorite(id, on));
        });
        self.children.clear();
        if let Some(r) = &mut self.results {
            for x in r.iter_mut().filter(|x| x.id == id) {
                x.favorite = on;
            }
        }
        cx.notify();
    }

    // --- drawing ----------------------------------------------------------------------------------------------

    fn row(&self, e: &BrowseEntry, depth: usize, cx: &Context<Self>) -> AnyElement {
        let id = e.id;
        let selected = self.sel == Some(id);
        let open = e.kind == EntryKind::Folder && cx.try_global::<BrowserState>().is_some_and(|s| s.open.contains(&id));
        let (ec, ed, er) = (e.clone(), e.clone(), e.clone());
        let label: SharedString = shown_name(e).into();
        let blocked = e.info.get("blocked").and_then(Value::as_bool).unwrap_or(false);
        let drag = Dragged(e.clone());
        let group: SharedString = format!("br-row-{}", id.0).into();
        let playable = e.kind == EntryKind::Audio;
        let play = {
            let x = e.clone();
            div()
                .id(("br-play", id.0 as usize))
                .debug_selector(move || format!("br-play-{}", id.0))
                .w(px(16.))
                .h(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .text_size(px(9.))
                .text_color(c(THEME.text2))
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .hover(|s| s.bg(c(THEME.bg4)).text_color(c(THEME.text)))
                .cursor_pointer()
                .child("▶")
                .on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.start_preview(x.clone(), cx);
                }))
        };
        div()
            .id(("br-row", id.0 as usize))
            .group(group)
            .debug_selector(move || format!("br-entry-{}", id.0))
            .h(px(ROW_H + 6.))
            .pl(px(8. + 16. * depth as f32))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(3.))
            .bg(c(if selected { THEME.bg4 } else { THEME.bg1 }))
            .text_size(px(12.))
            .text_color(c(if e.hidden || blocked { THEME.text3 } else { THEME.text }))
            .hover(|s| s.bg(c(THEME.bg3)))
            .cursor_pointer()
            .on_click(cx.listener(move |b, ev: &gpui::ClickEvent, _, cx| {
                if ev.click_count() == 2 {
                    b.send(&ed, cx);
                } else {
                    b.select(&ec, true, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |b, ev: &MouseDownEvent, _, cx| {
                    b.sel = Some(er.id);
                    b.menu = Some((er.clone(), ev.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|b, _, _, cx| {
                    // the preview stops when the button is let go, unless it is a sample (F-BRW-005)
                    if b.preview.as_ref().is_some_and(|(e, _)| e.kind != EntryKind::Audio) {
                        b.stop_preview(cx);
                    }
                }),
            )
            .when_some(e.info.get("description").and_then(Value::as_text).map(|d| tr_str(d)), |row, text| {
                row.tooltip(move |window, cx| row_tip(text, window, cx))
            })
            .on_drag(drag, move |_, _, _, cx| cx.new(|_| DragLabel(label.clone())))
            // the disclosure: a triangle big enough to aim at, in the text colour of the row
            .child(div().w(px(12.)).text_size(px(11.)).text_color(c(THEME.text2)).child(match e.kind {
                EntryKind::Folder if open => "▾",
                EntryKind::Folder => "▸",
                _ => "",
            }))
            .child(
                crate::ui::icon(kind_icon_of(e.kind, open, e.info.get("type").and_then(Value::as_text))).size(px(14.)),
            )
            .child(div().flex_1().overflow_hidden().whitespace_nowrap().child(shown_name(e)))
            .when(e.favorite, |d| d.child(crate::ui::icon("star").size(px(11.))))
            .when(blocked, |d| d.child(div().text_size(px(9.5)).text_color(c(THEME.red)).child(tr("blocked"))))
            .when(playable, |d| {
                d.when_some(duration_text(e), |d, t| {
                    d.child(
                        div().text_size(px(11.)).text_color(c(THEME.text3)).font_weight(FontWeight::MEDIUM).child(t),
                    )
                })
            })
            .when(playable, |d| d.child(play))
            .into_any_element()
    }

    fn menu_layer(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (e, at) = self.menu.clone()?;
        let mut items: Vec<(SharedString, bool, RowAction)> = Vec::new();
        let plugins = self.scx.core.read(cx).port().plugins();
        let plugin_id = e.info.get("plugin").and_then(Value::as_shared_text).cloned();
        let instrument = plugin_id.as_ref().is_some_and(|id| plugins.iter().any(|p| &p.id == id && p.instrument));
        let ty = e.info.get("type").and_then(Value::as_text).map(str::to_owned);
        let loads = opener(&e).is_some_and(|o| plugins.iter().any(|p| p.id == o.plugin && p.instrument));
        let mut add = |label: &'static str, run: RowAction| items.push((tr(label).into(), true, run));
        let x = e.clone();
        match e.kind {
            EntryKind::Preset => {
                add("Load on its plugin", std::rc::Rc::new(move |b, cx| b.send(&x, cx)));
                if instrument {
                    let x = e.clone();
                    add("New track", std::rc::Rc::new(move |b, cx| b.send_new(&x, cx)));
                }
            }
            EntryKind::Project => add("Open", std::rc::Rc::new(move |b, cx| b.send(&x, cx))),
            EntryKind::Midi => add("Import as a new track", std::rc::Rc::new(move |b, cx| b.send(&x, cx))),
            EntryKind::Audio => {
                add("New audio track", std::rc::Rc::new(move |b, cx| b.send(&x, cx)));
                let x = e.clone();
                add(
                    "New Sampler track",
                    std::rc::Rc::new(move |b, cx| b.sample_in(&x, "sampler", Some("audio"), "sample", cx)),
                );
                let x = e.clone();
                add("New SlicerT track", std::rc::Rc::new(move |b, cx| b.sample_in(&x, "slicert", None, "sample", cx)));
            }
            EntryKind::Other if matches!(ty.as_deref(), Some("scale" | "keymap")) => {
                add("Use as the active track's tuning", std::rc::Rc::new(move |b, cx| b.send(&x, cx)));
            }
            EntryKind::Other if loads => {
                add("Load in the active instrument", std::rc::Rc::new(move |b, cx| b.send(&x, cx)));
                let x = e.clone();
                add("New track", std::rc::Rc::new(move |b, cx| b.send_new(&x, cx)));
            }
            _ => {}
        }
        if e.kind != EntryKind::Folder && e.info.get("path").is_some() {
            let x = e.clone();
            add(
                "Tags…",
                std::rc::Rc::new(move |b, cx| {
                    b.tags_wanted = Some(x.clone());
                    cx.notify();
                }),
            );
        }
        {
            let x = e.clone();
            let label = if e.kind == EntryKind::Folder {
                "Open the folder in the file manager"
            } else {
                "Show in the file manager"
            };
            items.push((
                tr(label).into(),
                true,
                std::rc::Rc::new(move |b, cx| {
                    let core = b.scx.core.clone();
                    run_action(&core, "browser.reveal", Value::int(x.id.0 as i64), cx);
                }),
            ));
        }
        let fav = e.favorite;
        let x = e.clone();
        items.push((
            if fav { tr("Remove from the favourites") } else { tr("Add to the favourites") }.into(),
            true,
            std::rc::Rc::new(move |b, cx| b.set_favorite(&x, !fav, cx)),
        ));
        if let Some(path) = e.info.get("path").and_then(Value::as_text) {
            items.push((path.to_string().into(), false, std::rc::Rc::new(|_, _| {})));
        }
        Some(
            deferred(
                anchored().position(at).snap_to_window_with_margin(px(8.)).child(
                    div()
                        .id("br-menu")
                        .debug_selector(|| "br-menu".into())
                        .occlude()
                        .min_w(px(180.))
                        .py(px(3.))
                        .bg(c(THEME.bg3))
                        .border_1()
                        .border_color(c(THEME.line2))
                        .shadow_lg()
                        .child(
                            div()
                                .px(px(10.))
                                .py(px(3.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(THEME.text2))
                                .child(shown_name(&e)),
                        )
                        .on_mouse_down_out(cx.listener(|b, _, _, cx| {
                            b.menu = None;
                            cx.notify();
                        }))
                        .children(items.into_iter().enumerate().map(|(k, (label, enabled, action))| {
                            div()
                                .id(("br-menu-item", k))
                                .debug_selector(move || format!("br-menu-item-{k}"))
                                .px(px(10.))
                                .py(px(3.))
                                .text_size(px(12.))
                                .text_color(c(if enabled { THEME.text } else { THEME.text3 }))
                                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(c(THEME.bg4))))
                                .child(label)
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    if enabled {
                                        b.menu = None;
                                        action(b, cx);
                                        cx.notify();
                                    }
                                }))
                        })),
                ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The waveform of the preview, as bars (F-BRW-011): from the peaks service
    fn thumb_el(&self, entry: EntryId) -> Option<AnyElement> {
        let (id, pairs) = self.thumb.as_ref()?;
        if *id != entry {
            return None;
        }
        const W: usize = 240;
        let cols = thumb_columns(pairs, W);
        Some(
            div()
                .id("br-thumb")
                .debug_selector(|| "br-thumb".into())
                .h(px(28.))
                .mx(px(6.))
                .flex()
                .items_center()
                .children(cols.into_iter().map(|(lo, hi)| {
                    let h = ((hi - lo) * 13.0).clamp(1.0, 26.0);
                    div().flex_1().h(px(h)).bg(c(THEME.green))
                }))
                .into_any_element(),
        )
    }

    /// The line at the bottom: the search's or the preview's loading, or what is playing
    fn status(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let port = self.scx.core.read(cx).port();
        let core = self.scx.core.clone();
        let scan = Target::Scan(ScanKind::Library);
        if let Some(l) =
            loading_component("br-searching", &port.loading(&scan), move |_, cx| cancel_target(&core, scan.clone(), cx))
        {
            return Some(div().h(px(24.)).debug_selector(|| "br-searching".into()).child(l).into_any_element());
        }
        let (e, prepared) = self.preview.as_ref()?;
        if let Some(p) = prepared {
            let target = Target::Resource(p.resource.clone());
            let core = self.scx.core.clone();
            if let Some(l) = loading_component("br-loading", &port.loading(&target), move |_, cx| {
                cancel_target(&core, target.clone(), cx)
            }) {
                return Some(div().h(px(24.)).debug_selector(|| "br-loading".into()).child(l).into_any_element());
            }
        }
        let line = div()
            .id("br-playing")
            .debug_selector(|| "br-playing".into())
            .h(px(22.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(c(THEME.text2))
            .child(div().flex_1().overflow_hidden().whitespace_nowrap().child(trf("Preview: {0}", &[&e.name])))
            .child(
                div()
                    .id("br-stop")
                    .debug_selector(|| "br-stop".into())
                    .px(px(5.))
                    .cursor_pointer()
                    .text_color(c(THEME.text))
                    .child("■")
                    .on_click(cx.listener(|b, _, _, cx| b.stop_preview(cx))),
            )
            .into_any_element();
        Some(div().flex().flex_col().children(self.thumb_el(e.id)).child(line).into_any_element())
    }
}

/// A track's instrument: its node and its plugin
type Instrument = (lm_port::NodeId, Arc<str>);

/// What an item of a row's menu does
/// The tooltip of a row (a plugin's line), drawn only while `interface.tooltips` is on
fn row_tip(text: &'static str, window: &mut Window, cx: &mut App) -> gpui::AnyView {
    struct NoTip;
    impl Render for NoTip {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    if crate::ui::tooltips() {
        gpui_component::tooltip::Tooltip::new(text).build(window, cx)
    } else {
        cx.new(|_| NoTip).into()
    }
}

type RowAction = std::rc::Rc<dyn Fn(&mut Browser, &mut Context<Browser>)>;

/// The chip under the mouse while dragging
pub struct DragLabel(pub SharedString);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(6.))
            .py(px(2.))
            .bg(c(THEME.bg4))
            .border_1()
            .border_color(c(THEME.green))
            .text_size(px(11.))
            .text_color(c(THEME.text))
            .child(self.0.clone())
    }
}

impl Focusable for Browser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(e) = self.tags_wanted.take()
            && let Some(path) = e.info.get("path").and_then(Value::as_text).map(str::to_owned)
        {
            let current: Vec<String> = e
                .info
                .get("tags")
                .map(|l| l.items().filter_map(Value::as_text).map(str::to_owned).collect())
                .unwrap_or_default();
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(tr("Tags, separated by commas"))
                    .default_value(current.join(", "))
            });
            let sub = cx.subscribe(&field, |b: &mut Browser, input, ev: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    let typed = input.read(cx).value().to_string();
                    b.save_tags(&typed, cx);
                }
            });
            self._subs.push(sub);
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            self.tags = Some((path, field));
        }
        self.poll(cx);
        let rows = self.rows(cx);
        let mut list: Vec<AnyElement> = Vec::new();
        let mut factory_line = false;
        let searching = self.results.is_some();
        for (e, depth) in &rows {
            if depth == &0 && e.factory && !factory_line && !searching {
                list.push(
                    div()
                        .h(px(ROW_H))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(10.))
                        .text_color(c(THEME.text3))
                        .child(tr("Factory files"))
                        .child(div().flex_1().h(px(1.)).bg(c(THEME.line2)))
                        .into_any_element(),
                );
                factory_line = true;
            }
            list.push(self.row(e, *depth, cx));
        }
        if rows.is_empty() {
            if searching {
                list.push(
                    div()
                        .p(px(12.))
                        .text_size(px(11.))
                        .text_color(c(THEME.text3))
                        .child(tr("Nothing found."))
                        .into_any_element(),
                );
            } else if let Some((title, text)) = self.empty_state(cx) {
                list.push(
                    div()
                        .id("br-empty")
                        .debug_selector(|| "br-empty".into())
                        .px(px(16.))
                        .pt(px(28.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .text_center()
                        .child(
                            crate::ui::icon(self.empty_icon()).size(px(28.)).debug_selector(|| "br-empty-icon".into()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(THEME.text2))
                                .child(tr(title)),
                        )
                        .child(
                            div()
                                .max_w(px(220.))
                                .text_size(px(11.))
                                .line_height(px(15.))
                                .text_color(c(THEME.text3))
                                .child(tr(text)),
                        )
                        .into_any_element(),
                );
            }
        }
        let hidden = cx.try_global::<BrowserState>().is_some_and(|s| s.hidden);
        div()
            .id("browser")
            .debug_selector(|| "browser".into())
            .key_context("Browser")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(c(THEME.bg1))
            .text_color(c(THEME.text))
            .on_action(cx.listener(|b, _: &BrowserDown, _, cx| b.step(1, cx)))
            .on_action(cx.listener(|b, _: &BrowserUp, _, cx| b.step(-1, cx)))
            .on_action(cx.listener(|b, _: &BrowserSend, _, cx| {
                if let Some(e) = b.selected(cx) {
                    b.send(&e, cx);
                }
            }))
            .on_action(cx.listener(|b, _: &BrowserSendNew, _, cx| {
                if let Some(e) = b.selected(cx) {
                    b.send_new(&e, cx);
                }
            }))
            .on_action(cx.listener(|b, _: &BrowserOpenFolder, _, cx| {
                if let Some(e) = b.selected(cx).filter(|e| e.kind == EntryKind::Folder) {
                    b.toggle_folder(e.id, Some(true), cx);
                }
            }))
            .on_action(cx.listener(|b, _: &BrowserCloseFolder, _, cx| {
                if let Some(e) = b.selected(cx).filter(|e| e.kind == EntryKind::Folder) {
                    b.toggle_folder(e.id, Some(false), cx);
                }
            }))
            .on_action(cx.listener(|b, _: &BrowserRefresh, _, cx| {
                b.children.clear();
                let q = b.query.clone();
                b.start_search(q, cx);
            }))
            .on_action(cx.listener(|b, _: &BrowserFind, window, cx| b.search.update(cx, |i, cx| i.focus(window, cx))))
            // Space held previews the selected entry (F-BRW-005); keymap-ok: a key held, down and up, is not a command
            .on_key_down(cx.listener(|b, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "space"
                    && !ev.is_held
                    && let Some(e) = b.selected(cx).filter(|e| e.kind != EntryKind::Folder)
                {
                    b.start_preview(e, cx);
                    cx.stop_propagation();
                }
            }))
            // keymap-ok: a key held, down and up, is not a command
            .on_key_up(cx.listener(|b, ev: &KeyUpEvent, _, cx| {
                // keymap-ok: a key held, down and up, is not a command
                if ev.keystroke.key == "space" {
                    b.stop_preview(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _, window, cx| {
                    if !b.search.read(cx).focus_handle(cx).is_focused(window) {
                        window.focus(&b.focus, cx);
                    }
                }),
            )
            // the tabs, the Samples modes, then one search field for the current tab with the hidden files' switch
            .child(div().flex().items_center().child(self.tabs(cx)))
            .children((self.tab == Tab::Samples).then(|| div().pt(px(6.)).child(self.modes(cx))))
            .child(
                div()
                    .id("br-search")
                    .debug_selector(|| "br-search".into())
                    .px(px(8.))
                    .pt(px(6.))
                    .pb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(crate::ui::text_entry(Input::new(&self.search).small().cleanable(true))),
                    )
                    .child(
                        div()
                            .id("br-hidden")
                            .debug_selector(|| "br-hidden".into())
                            .mr(px(8.))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .text_size(px(11.))
                            .text_color(c(if hidden { THEME.text } else { THEME.text2 }))
                            .when(hidden, |d| d.bg(c(THEME.bg4)))
                            .hover(|d| d.bg(c(THEME.bg3)))
                            .cursor_pointer()
                            .child(tr("Hidden files"))
                            .on_click(cx.listener(|b, _, _, cx| {
                                let s = cx.default_global::<BrowserState>();
                                s.hidden = !s.hidden;
                                let on = s.hidden;
                                b.children.clear();
                                b.remember("hidden", Value::bool(on), cx);
                                cx.notify();
                            })),
                    ),
            )
            .children(self.tags.as_ref().map(|(_, field)| {
                div()
                    .id("br-tags")
                    .debug_selector(|| "br-tags".into())
                    .px(px(4.))
                    .pb(px(4.))
                    .child(crate::ui::text_entry(Input::new(field).small()))
            }))
            .child(div().id("br-list").flex_1().overflow_y_scroll().children(list))
            .children(self.status(cx))
            .children(self.menu_layer(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm_port::{BrowseEntry, EntryId};

    fn entry(kind: EntryKind, name: &str, info: Value) -> BrowseEntry {
        BrowseEntry {
            id: EntryId(1),
            parent: None,
            name: name.into(),
            kind,
            factory: false,
            hidden: false,
            favorite: false,
            info,
        }
    }

    #[test]
    fn an_untitled_project_is_not_saved() {
        assert!(is_saved_project("Demo"));
        assert!(!is_saved_project(""));
        assert!(!is_saved_project("untitled"));
        assert!(!is_saved_project("untitled-3f2a"));
    }

    #[test]
    fn a_file_shows_its_name_without_the_extension() {
        assert_eq!(shown_name(&entry(EntryKind::Audio, "take-1.rf64", Value::NULL)), "take-1");
        assert_eq!(shown_name(&entry(EntryKind::Folder, "Bateria.v2", Value::NULL)), "Bateria.v2");
        assert_eq!(shown_name(&entry(EntryKind::Audio, "mix.final.wav", Value::NULL)), "mix.final");
    }

    #[test]
    fn a_sample_shows_its_length_as_minutes_and_seconds() {
        let with =
            |s: f64| entry(EntryKind::Audio, "a.wav", Value::object([("seconds", Value::real(s).unwrap_or_default())]));
        assert_eq!(duration_text(&with(65.4)).as_deref(), Some("1:05"));
        assert_eq!(duration_text(&with(9.0)).as_deref(), Some("0:09"));
        assert_eq!(duration_text(&entry(EntryKind::Audio, "a.wav", Value::NULL)), None);
    }

    #[test]
    fn the_tabs_and_the_search_words_are_the_four_pages() {
        assert_eq!(TABS.map(Tab::key), ["samples", "presets", "projects", "favorites"]);
        assert_eq!(Tab::from_key("favorites"), Some(Tab::Favorites));
        assert_eq!(Tab::from_key("instruments"), None);
        assert_eq!(compose_query(Tab::Presets, "  pad "), "type:presets pad");
        assert_eq!(compose_query(Tab::Favorites, ""), "is:fav");
        assert_eq!(SamplesMode::from_key("projeto"), SamplesMode::Projeto);
        assert_eq!(SamplesMode::from_key(""), SamplesMode::Programa);
    }

    #[test]
    fn every_empty_state_has_an_icon_the_program_draws() {
        for tab in TABS {
            assert!(crate::ui::icons::has_icon(empty_icon_of(tab)), "{tab:?} has no icon");
        }
    }
}
