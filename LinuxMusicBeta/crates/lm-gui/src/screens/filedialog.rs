//! The program's own file dialog: it browses the CORE's disk (the server's, in the client), confined to what the
//! server lets a client reach (`BrowsePage::Files`: the projects folder, the sample folders, the factory content; a
//! link that leaves them is not shown). It replaces the system's dialog for every file the server owns: open and save a
//! project, import, choose a folder, the pickers of a tuning, a sound font, an impulse response, a model, a preset.
//!
//! What it has: places and the recently used folders; breadcrumbs, back, forward and up; a filter box and a type
//! filter; sorting by name, size, date and kind; hidden files; the keyboard (arrows, Enter, Backspace, Alt+arrows,
//! Space to hear a sound, Ctrl/Cmd+F); the audio preview (played by the core: the server's sound, or the client's
//! card when the audio is routed to it); and the second source, "Deste computador…": the system's dialog, whose answer
//! is a file of THIS computer to upload (open) or where to put a copy of what the server made (save).
//!
//! Nothing here reads or writes a file: it asks the port for listings (a `Pending` that arrives later, with a
//! loading line after 200 ms) and answers the caller with paths. The dialog is an overlay of the workspace, over any
//! modal, so a screen that asks for a file stays where it was.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, Render, ScrollStrategy,
    SharedString, Subscription, UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use gpui_component::input::{Input, InputEvent, InputState};
use lm_gui_plugins::filepick::{FileRequest, Filter, Pick, Picked};
use lm_port::{BrowseEntry, BrowsePage, EntryId, EntryKind, PathStep, Pending, RequestId, Value};

use super::settings::modal_size;
use crate::core::Core;
use crate::ui::{THEME, button, c, caption, tbutton, tr, tr_str, trf};
use crate::workspace::Workspace;

const ROW_H: f32 = 22.0;
/// How many folders the "recent" list keeps
const RECENT_KEEP: usize = 8;
/// A listing that takes longer than this shows its loading line
const LOADING_AFTER: Duration = Duration::from_millis(200);

/// Makes the dialog the window's file dialog: a request for a file of the core's disk (`filepick::ask`) opens it as an
/// overlay of this workspace. Called by the workspace when it is made
pub fn install(workspace: WeakEntity<Workspace>, core: Entity<Core>, window: &mut Window, cx: &mut App) {
    let main = window.window_handle();
    // weak: the global outlives the window, and a strong core here kept the whole session (its engine, lead and audio
    // threads) alive after the workspace was gone
    let core = core.downgrade();
    cx.set_global(lm_gui_plugins::filepick::FileDialogHook(std::rc::Rc::new(move |request, cx| {
        let Some(core) = core.upgrade() else { return };
        let ws = workspace.clone();
        // in the window the user is working in (a detached editor asks in its own window), else the main one
        let handle = cx.active_window().unwrap_or(main);
        // after the update that asked (a click's handler): the window is not borrowed then
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| open(request, core, ws, window, cx));
        });
    })));
}

fn open(request: FileRequest, core: Entity<Core>, ws: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| FileDialog::new(request, core, ws.clone(), window, cx));
    crate::overlay::show(window.window_handle(), view.into(), cx);
    let _ = ws.update(cx, |_, cx| cx.notify());
}

fn close_overlay(ws: &WeakEntity<Workspace>, cx: &mut App) {
    crate::overlay::dismiss(cx);
    let _ = ws.update(cx, |_, cx| cx.notify());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
    Kind,
}

impl SortKey {
    const ALL: [SortKey; 4] = [SortKey::Name, SortKey::Size, SortKey::Modified, SortKey::Kind];
    fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Size => "Size",
            SortKey::Modified => "Modified",
            SortKey::Kind => "Type",
        }
    }
}

fn info_int(e: &BrowseEntry, key: &str) -> i64 {
    e.info.get(key).and_then(Value::as_int).unwrap_or(0)
}

/// The path an entry names on the core's disk
pub fn path_of(e: &BrowseEntry) -> Option<PathBuf> {
    e.info.get("path").and_then(Value::as_text).map(PathBuf::from)
}

fn kind_rank(k: EntryKind) -> u8 {
    match k {
        EntryKind::Folder => 0,
        EntryKind::Project => 1,
        EntryKind::Audio => 2,
        EntryKind::Midi => 3,
        EntryKind::Preset => 4,
        EntryKind::Plugin => 5,
        EntryKind::Other => 6,
    }
}

/// What a listing shows: the entries the request can use, matching the filter box and the type filter, in the sort
/// order. Folders come first whatever the order (they are how one moves), except when sorting by size or date, where
/// they follow the same key
pub fn arrange(
    entries: &[BrowseEntry],
    query: &str,
    filter: &Filter,
    folders_only: bool,
    project_is_folder: bool,
    sort: SortKey,
    ascending: bool,
) -> Vec<BrowseEntry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut rows: Vec<BrowseEntry> = entries
        .iter()
        .filter(|e| {
            let folder = e.kind == EntryKind::Folder || (project_is_folder && e.kind == EntryKind::Project);
            if folders_only && !folder {
                return false;
            }
            // a project is a folder the program opens: the type filter is about files
            if !folder && e.kind != EntryKind::Project && !filter.matches(&e.name) {
                return false;
            }
            let name = e.name.to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        })
        .cloned()
        .collect();
    rows.sort_by(|a, b| {
        let dir = |e: &BrowseEntry| e.kind == EntryKind::Folder || (project_is_folder && e.kind == EntryKind::Project);
        let (fa, fb) = (dir(a), dir(b));
        if fa != fb {
            return fb.cmp(&fa);
        }
        let by = match sort {
            SortKey::Name => natural(&a.name, &b.name),
            SortKey::Size => info_int(a, "bytes").cmp(&info_int(b, "bytes")).then_with(|| natural(&a.name, &b.name)),
            SortKey::Modified => {
                info_int(a, "modified").cmp(&info_int(b, "modified")).then_with(|| natural(&a.name, &b.name))
            }
            SortKey::Kind => kind_rank(a.kind)
                .cmp(&kind_rank(b.kind))
                .then_with(|| extension(&a.name).cmp(&extension(&b.name)))
                .then_with(|| natural(&a.name, &b.name)),
        };
        if ascending { by } else { by.reverse() }
    });
    rows
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or_else(String::new, |(_, e)| e.to_lowercase())
}

/// "kick 2" before "kick 10": digits compare as numbers, the rest ignoring case
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut n = String::new();
                    while let Some(d) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(d);
                        it.next();
                    }
                    n
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let by = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if by != std::cmp::Ordering::Equal {
                    return by;
                }
            }
            (Some(p), Some(q)) => {
                let by = p.to_lowercase().cmp(q.to_lowercase());
                if by != std::cmp::Ordering::Equal {
                    return by;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// A size as the dialog shows it
pub fn size_text(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    let (v, unit) = if b >= 1e9 {
        (b / 1e9, "GB")
    } else if b >= 1e6 {
        (b / 1e6, "MB")
    } else if b >= 1e3 {
        (b / 1e3, "kB")
    } else {
        return format!("{bytes} B");
    };
    format!("{v:.1} {unit}").replace('.', ",")
}

/// A date (UTC) as `2026-12-15` from seconds since the epoch: the civil-from-days algorithm. A day is the most the
/// client can say without knowing the server's time zone
pub fn date_text(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

struct Loading {
    folder: EntryId,
    req: RequestId,
    since: Instant,
}

/// The sound being heard (the core plays it)
struct Hearing {
    entry: EntryId,
    req: Option<RequestId>,
    playing: bool,
}

pub struct FileDialog {
    core: Entity<Core>,
    workspace: WeakEntity<Workspace>,
    title: String,
    pick: Pick,
    /// The request's filters, then "All files"
    filters: Vec<Filter>,
    filter: usize,
    this_computer: bool,
    start: Option<PathBuf>,
    then: Option<Box<dyn FnOnce(Picked, &mut App)>>,

    places: Vec<BrowseEntry>,
    places_req: Option<RequestId>,
    /// From a place's root to the folder shown
    chain: Vec<BrowseEntry>,
    back: Vec<Vec<BrowseEntry>>,
    forward: Vec<Vec<BrowseEntry>>,
    /// The listings read, by folder (a visit to a folder read once is instant); a refresh clears it
    cache: HashMap<EntryId, Arc<[BrowseEntry]>>,
    loading: Option<Loading>,
    failed: Option<lm_port::Error>,
    /// The folders still to descend into to reach the start folder (names, in order)
    goto: Vec<String>,
    /// What the folder holds as shown: filtered and sorted
    rows: Arc<Vec<BrowseEntry>>,
    selected: Vec<EntryId>,
    anchor: Option<EntryId>,
    query: Entity<InputState>,
    name: Entity<InputState>,
    sort: SortKey,
    ascending: bool,
    hidden: bool,
    hearing: Option<Hearing>,
    recent: Vec<String>,
    /// A name to put in the name field and, when `pending_confirm`, to answer with (the field is written while
    /// drawing, which has the window)
    pending_name: Option<String>,
    pending_confirm: bool,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

impl FileDialog {
    pub fn new(
        request: FileRequest,
        core: Entity<Core>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let FileRequest { title, pick, mut filters, start, this_computer, then } = request;
        filters.push(Filter::new(tr("All files"), &[]));
        let initial = match &pick {
            Pick::Save { name } => name.clone(),
            _ => String::new(),
        };
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Filter files")));
        let name = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        match pick {
            Pick::Save { .. } => name.update(cx, |n, cx| n.focus(window, cx)),
            _ => query.update(cx, |q, cx| q.focus(window, cx)),
        }
        let recent: Vec<String> = core
            .read(cx)
            .port()
            .ui()
            .get("filedialog")
            .and_then(|f| f.get("recent"))
            .map(|l| l.items().filter_map(Value::as_text).map(str::to_owned).collect())
            .unwrap_or_default();
        let subs = vec![
            cx.subscribe(&query, |d: &mut FileDialog, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    d.refresh_rows(cx);
                }
            }),
            cx.subscribe(&name, |d: &mut FileDialog, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => d.confirm(cx),
                _ => {}
            }),
            cx.observe(&core, |_, _, cx| cx.notify()),
            // whichever way the dialog goes away, a sound it started stops
            cx.on_release(|d: &mut FileDialog, cx| d.stop_hearing(cx)),
        ];
        let mut me = FileDialog {
            core,
            workspace,
            title,
            pick,
            filters,
            filter: 0,
            this_computer,
            start,
            then: Some(then),
            places: Vec::new(),
            places_req: None,
            chain: Vec::new(),
            back: Vec::new(),
            forward: Vec::new(),
            cache: HashMap::new(),
            loading: None,
            failed: None,
            goto: Vec::new(),
            rows: Arc::new(Vec::new()),
            selected: Vec::new(),
            anchor: None,
            query,
            name,
            sort: SortKey::Name,
            ascending: true,
            hidden: false,
            hearing: None,
            recent,
            pending_name: None,
            pending_confirm: false,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            _subs: subs,
        };
        me.load_places(cx);
        me
    }

    fn save_mode(&self) -> bool {
        matches!(self.pick, Pick::Save { .. })
    }

    /// A folder, or a project when the dialog is not about opening one (a project is a folder the program opens)
    fn is_dir(&self, e: &BrowseEntry) -> bool {
        e.kind == EntryKind::Folder || (e.kind == EntryKind::Project && !matches!(self.pick, Pick::Open { .. }))
    }

    fn folders_only(&self) -> bool {
        self.pick == Pick::Folder
    }

    fn multiple(&self) -> bool {
        matches!(self.pick, Pick::Open { multiple: true })
    }

    /// The projects folder of the core: the one place a client may write to
    fn projects(&self, cx: &App) -> Option<PathBuf> {
        self.core.read(cx).port().preferences().get("projectsFolder").and_then(Value::as_text).map(PathBuf::from)
    }

    fn writable(&self, folder: &std::path::Path, cx: &App) -> bool {
        self.projects(cx).is_some_and(|p| folder.starts_with(&p))
    }

    // ---- reading the core's listings ----

    fn load_places(&mut self, cx: &mut Context<Self>) {
        match self.core.update(cx, |c, _| c.browse(BrowsePage::Files, None, self.hidden)) {
            Pending::Ready(Ok(v)) => self.places_arrived(v, cx),
            Pending::Ready(Err(e)) => self.failed = Some(e),
            Pending::Waiting(id) => self.places_req = Some(id),
        }
    }

    fn places_arrived(&mut self, mut v: Vec<BrowseEntry>, cx: &mut Context<Self>) {
        if self.save_mode() {
            // only the places a client may write to
            let keep: Vec<BrowseEntry> =
                v.iter().filter(|p| path_of(p).is_some_and(|p| self.writable(&p, cx))).cloned().collect();
            v = keep;
        }
        self.places = v;
        // where to start: the request's folder, else the one used last, else the first place
        let wanted = self
            .start
            .clone()
            .or_else(|| self.recent.first().map(PathBuf::from))
            .filter(|p| self.place_of(p).is_some());
        match wanted.or_else(|| self.places.first().and_then(path_of)) {
            Some(p) => self.go_to_path(&p, false, cx),
            None => cx.notify(),
        }
    }

    /// The place a path is inside of
    fn place_of(&self, path: &std::path::Path) -> Option<&BrowseEntry> {
        self.places
            .iter()
            .filter(|pl| path_of(pl).is_some_and(|p| path.starts_with(&p)))
            .max_by_key(|pl| path_of(pl).map_or(0, |p| p.components().count()))
    }

    /// Goes to a folder by its path: from its place, one folder at a time (each listing says which entry is the next)
    fn go_to_path(&mut self, path: &std::path::Path, remember: bool, cx: &mut Context<Self>) {
        let Some(place) = self.place_of(path).cloned() else { return };
        let root = path_of(&place).unwrap_or_default();
        self.goto = path
            .strip_prefix(&root)
            .map(|rest| rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        self.set_chain(vec![place], remember, cx);
    }

    fn set_chain(&mut self, chain: Vec<BrowseEntry>, remember: bool, cx: &mut Context<Self>) {
        if remember && !self.chain.is_empty() && self.chain != chain {
            self.back.push(std::mem::replace(&mut self.chain, chain));
            self.forward.clear();
        } else {
            self.chain = chain;
        }
        self.selected.clear();
        self.anchor = None;
        self.stop_hearing(cx);
        self.open_current(cx);
    }

    /// Reads the folder the chain ends in (or takes it from the cache)
    fn open_current(&mut self, cx: &mut Context<Self>) {
        self.failed = None;
        let Some(folder) = self.chain.last().cloned() else { return };
        if let Some(listing) = self.cache.get(&folder.id).cloned() {
            self.loading = None;
            self.listed(listing, cx);
            return;
        }
        self.rows = Arc::new(Vec::new());
        match self.core.update(cx, |c, _| c.browse(BrowsePage::Files, Some(folder.id), self.hidden)) {
            Pending::Ready(Ok(v)) => {
                let listing: Arc<[BrowseEntry]> = Arc::from(v);
                self.cache.insert(folder.id, listing.clone());
                self.loading = None;
                self.listed(listing, cx);
            }
            Pending::Ready(Err(e)) => {
                self.loading = None;
                self.failed = Some(e);
                cx.notify();
            }
            Pending::Waiting(req) => {
                self.loading = Some(Loading { folder: folder.id, req, since: Instant::now() });
                // the loading line shows once the wait passes 200 ms, whether or not anything else redraws
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(LOADING_AFTER + Duration::from_millis(20)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
                cx.notify();
            }
        }
    }

    /// A folder's listing is here: when the start folder is still some levels down, goes on down; else shows it
    fn listed(&mut self, listing: Arc<[BrowseEntry]>, cx: &mut Context<Self>) {
        if let Some(next) = self.goto.first().cloned() {
            self.goto.remove(0);
            if let Some(child) = listing
                .iter()
                .find(|e| matches!(e.kind, EntryKind::Folder | EntryKind::Project) && *e.name == *next)
                .cloned()
            {
                self.chain.push(child);
                self.open_current(cx);
                return;
            }
            self.goto.clear();
        }
        self.refresh_rows_from(listing, cx);
    }

    fn listing(&self) -> Arc<[BrowseEntry]> {
        self.chain.last().and_then(|f| self.cache.get(&f.id).cloned()).unwrap_or_else(|| Arc::from(Vec::new()))
    }

    fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        let listing = self.listing();
        self.refresh_rows_from(listing, cx);
    }

    fn refresh_rows_from(&mut self, listing: Arc<[BrowseEntry]>, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().to_string();
        let filter = self.filters[self.filter].clone();
        self.rows = Arc::new(arrange(
            &listing,
            &query,
            &filter,
            self.folders_only(),
            !matches!(self.pick, Pick::Open { .. }),
            self.sort,
            self.ascending,
        ));
        self.selected.retain(|s| self.rows.iter().any(|r| r.id == *s));
        cx.notify();
    }

    /// The answers that came from the core: the places, a listing, the preview
    fn poll(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        if let Some(id) = self.places_req
            && let Some(answer) = core.update(cx, |c, _| c.take_entries(id))
        {
            self.places_req = None;
            match answer {
                Ok(v) => self.places_arrived(v, cx),
                Err(e) => self.failed = Some(e),
            }
        }
        if let Some(l) = &self.loading
            && let Some(answer) = core.update(cx, |c, _| c.take_entries(l.req))
        {
            let folder = l.folder;
            self.loading = None;
            match answer {
                Ok(v) => {
                    let listing: Arc<[BrowseEntry]> = Arc::from(v);
                    self.cache.insert(folder, listing.clone());
                    if self.chain.last().is_some_and(|f| f.id == folder) {
                        self.listed(listing, cx);
                    }
                }
                Err(e) => self.failed = Some(e),
            }
        }
        if let Some(h) = &self.hearing
            && let Some(req) = h.req
            && let Some(answer) = core.update(cx, |c, _| c.take_preview(req))
        {
            let entry = h.entry;
            match answer {
                Ok(_) => {
                    core.update(cx, |c, _| c.port_mut().preview_play(entry, 0));
                    if let Some(h) = self.hearing.as_mut() {
                        h.req = None;
                        h.playing = true;
                    }
                }
                Err(_) => self.hearing = None,
            }
        }
    }

    // ---- moving around ----

    fn enter(&mut self, folder: BrowseEntry, cx: &mut Context<Self>) {
        let mut chain = self.chain.clone();
        chain.push(folder);
        self.goto.clear();
        self.set_chain(chain, true, cx);
        self.query.update(cx, |_, _| {});
    }

    fn go_place(&mut self, place: BrowseEntry, cx: &mut Context<Self>) {
        self.goto.clear();
        self.set_chain(vec![place], true, cx);
    }

    fn go_crumb(&mut self, depth: usize, cx: &mut Context<Self>) {
        if depth + 1 >= self.chain.len() {
            return;
        }
        let chain = self.chain[..=depth].to_vec();
        self.goto.clear();
        self.set_chain(chain, true, cx);
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if self.chain.len() > 1 {
            self.go_crumb(self.chain.len() - 2, cx);
        }
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.chain, prev));
            self.goto.clear();
            let chain = self.chain.clone();
            self.set_chain(chain, false, cx);
        }
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.chain, next));
            self.goto.clear();
            let chain = self.chain.clone();
            self.set_chain(chain, false, cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.cache.clear();
        self.open_current(cx);
    }

    fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.hidden = !self.hidden;
        self.refresh(cx);
    }

    fn current_folder(&self) -> Option<PathBuf> {
        self.chain.last().and_then(path_of)
    }

    fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        if self.sort == key {
            self.ascending = !self.ascending;
        } else {
            self.sort = key;
            self.ascending = true;
        }
        self.refresh_rows(cx);
    }

    fn set_filter(&mut self, i: usize, cx: &mut Context<Self>) {
        self.filter = i;
        self.refresh_rows(cx);
    }

    // ---- the selection ----

    fn select_one(&mut self, id: EntryId, cx: &mut Context<Self>) {
        if self.selected != [id] {
            self.stop_hearing(cx);
        }
        self.selected = vec![id];
        self.anchor = Some(id);
        if let Some(i) = self.rows.iter().position(|r| r.id == id) {
            self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
            // a file picked in a save dialog proposes its name (to overwrite it, or to edit)
            if self.save_mode() && !self.is_dir(&self.rows[i]) {
                self.name_to_be(self.rows[i].name.to_string(), cx);
            }
        }
        cx.notify();
    }

    fn name_to_be(&mut self, name: String, cx: &mut Context<Self>) {
        self.pending_name = Some(name);
        cx.notify();
    }

    fn click(&mut self, e: &BrowseEntry, shift: bool, toggle: bool, cx: &mut Context<Self>) {
        if self.multiple() && toggle {
            if let Some(at) = self.selected.iter().position(|s| *s == e.id) {
                self.selected.remove(at);
            } else {
                self.selected.push(e.id);
            }
            self.anchor = Some(e.id);
            cx.notify();
        } else if self.multiple() && shift {
            let from = self.anchor.and_then(|a| self.rows.iter().position(|r| r.id == a)).unwrap_or(0);
            let to = self.rows.iter().position(|r| r.id == e.id).unwrap_or(from);
            let (a, b) = (from.min(to), from.max(to));
            self.selected = self.rows[a..=b].iter().filter(|r| !self.is_dir(r)).map(|r| r.id).collect();
            cx.notify();
        } else {
            self.select_one(e.id, cx);
        }
    }

    fn step(&mut self, d: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let at = self.selected.last().and_then(|s| self.rows.iter().position(|r| r.id == *s));
        let to = match at {
            Some(i) => (i as isize + d).clamp(0, self.rows.len() as isize - 1) as usize,
            None if d > 0 => 0,
            None => self.rows.len() - 1,
        };
        let id = self.rows[to].id;
        self.select_one(id, cx);
    }

    fn selected_entries(&self) -> Vec<BrowseEntry> {
        self.selected.iter().filter_map(|s| self.rows.iter().find(|r| r.id == *s).cloned()).collect()
    }

    /// Double click or Enter on a row: a folder is entered; a file is the answer
    fn activate(&mut self, e: BrowseEntry, cx: &mut Context<Self>) {
        if self.is_dir(&e) {
            self.enter(e, cx);
            return;
        }
        if self.save_mode() {
            self.name_to_be(e.name.to_string(), cx);
            self.pending_confirm = true;
            cx.notify();
            return;
        }
        self.selected = vec![e.id];
        self.confirm(cx);
    }

    // ---- the answer ----

    /// What the answer would be, or `None` while nothing valid is chosen
    fn answer(&self, cx: &App) -> Option<Vec<PathBuf>> {
        match &self.pick {
            Pick::Open { .. } => {
                let files: Vec<PathBuf> =
                    self.selected_entries().iter().filter(|e| !self.is_dir(e)).filter_map(path_of).collect();
                (!files.is_empty()).then_some(files)
            }
            Pick::Folder => {
                let picked = self.selected_entries().into_iter().find(|e| self.is_dir(e));
                picked.as_ref().and_then(path_of).or_else(|| self.current_folder()).map(|p| vec![p])
            }
            Pick::Save { .. } => {
                let name = self.name.read(cx).value().trim().to_string();
                let folder = self.current_folder()?;
                let valid = !name.is_empty() && !name.contains('/') && name != "." && name != "..";
                (valid && self.writable(&folder, cx)).then(|| vec![folder.join(name)])
            }
        }
    }

    fn overwrites(&self, cx: &App) -> bool {
        if !self.save_mode() {
            return false;
        }
        let name = self.name.read(cx).value().trim().to_string();
        self.listing().iter().any(|e| *e.name == *name)
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        // Enter on a folder goes into it (Open and Save); in the folder picker it chooses
        if !self.folders_only()
            && let [one] = self.selected_entries().as_slice()
            && self.is_dir(one)
        {
            self.enter(one.clone(), cx);
            return;
        }
        let Some(paths) = self.answer(cx) else { return };
        if let Some(folder) = self.current_folder() {
            self.remember_folder(&folder, cx);
        }
        self.finish(Picked::Server(paths), cx);
    }

    fn finish(&mut self, picked: Picked, cx: &mut Context<Self>) {
        self.stop_hearing(cx);
        let then = self.then.take();
        close_overlay(&self.workspace, cx);
        if let Some(then) = then {
            cx.defer(move |cx| then(picked, cx));
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.then = None;
        self.stop_hearing(cx);
        close_overlay(&self.workspace, cx);
    }

    /// "Deste computador…": the system's dialog; its answer is this computer's (to upload, or where to save a copy)
    fn this_computer(&mut self, cx: &mut Context<Self>) {
        let Some(then) = self.then.take() else { return };
        let request = FileRequest {
            title: self.title.clone(),
            pick: self.pick.clone(),
            filters: Vec::new(),
            start: None,
            this_computer: false,
            then: Box::new(move |picked, cx| {
                let picked = match picked {
                    Picked::Server(paths) | Picked::Client(paths) => Picked::Client(paths),
                };
                then(picked, cx);
            }),
        };
        close_overlay(&self.workspace, cx);
        // the dialog is gone before the system's opens: its answer must not need it
        cx.defer(move |cx| lm_gui_plugins::filepick::system_dialog(cx, true, request));
    }

    fn remember_folder(&mut self, folder: &std::path::Path, cx: &mut Context<Self>) {
        let text = folder.display().to_string();
        self.recent.retain(|r| *r != text);
        self.recent.insert(0, text);
        self.recent.truncate(RECENT_KEEP);
        let doc = Value::object([("recent", Value::list(self.recent.iter().map(|r| Value::text(r.as_str()))))]);
        let path = vec![PathStep::key("filedialog")];
        self.core.update(cx, |c, _| c.report(|pt| pt.set_ui(path, doc)));
    }

    // ---- the preview ----

    fn heard_entry(&self, cx: &App) -> Option<BrowseEntry> {
        let _ = cx;
        match self.selected.as_slice() {
            [one] => self.rows.iter().find(|r| r.id == *one && r.kind == EntryKind::Audio).cloned(),
            _ => None,
        }
    }

    fn toggle_hearing(&mut self, cx: &mut Context<Self>) {
        if self.hearing.is_some() {
            self.stop_hearing(cx);
            return;
        }
        let Some(e) = self.heard_entry(cx) else { return };
        match self.core.update(cx, |c, _| c.prepare_preview(e.id)) {
            Pending::Ready(Ok(_)) => {
                self.core.update(cx, |c, _| c.port_mut().preview_play(e.id, 0));
                self.hearing = Some(Hearing { entry: e.id, req: None, playing: true });
            }
            Pending::Waiting(req) => self.hearing = Some(Hearing { entry: e.id, req: Some(req), playing: false }),
            Pending::Ready(Err(_)) => {}
        }
        cx.notify();
    }

    fn stop_hearing(&mut self, cx: &mut App) {
        if let Some(h) = self.hearing.take() {
            self.core.update(cx, |c, _| {
                if let Some(req) = h.req {
                    c.forget_request(req);
                }
                c.port_mut().preview_stop();
            });
        }
    }

    // ---- the keyboard ----

    fn typing(&self, window: &Window, cx: &App) -> bool {
        self.query.read(cx).focus_handle(cx).is_focused(window)
            || self.name.read(cx).focus_handle(cx).is_focused(window)
    }

    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // keymap-ok: the dialog is a text field with a list, its arrows, Enter, Escape and Backspace are the field's
        let key = ev.keystroke.key.as_str();
        let m = ev.keystroke.modifiers;
        let typing = self.typing(window, cx);
        match key {
            "escape" => self.cancel(cx),
            "enter" => {
                if m.shift && self.save_mode() {
                    return;
                }
                match self.selected_entries().as_slice() {
                    [one] if self.is_dir(one) && !self.folders_only() => self.activate(one.clone(), cx),
                    _ => self.confirm(cx),
                }
            }
            "left" if m.alt => self.go_back(cx),
            "right" if m.alt => self.go_forward(cx),
            "up" if m.alt => self.up(cx),
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "pagedown" => self.step(10, cx),
            "pageup" => self.step(-10, cx),
            "backspace" if !typing => self.up(cx),
            "space" if !typing => self.toggle_hearing(cx),
            "f" if m.secondary(cx) => self.query.update(cx, |q, cx| q.focus(window, cx)),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Focusable for FileDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn place_name(p: &BrowseEntry) -> SharedString {
    SharedString::from(tr_str(&p.name))
}

impl FileDialog {
    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let nav = |id: &'static str, label: &'static str, on: bool| {
            let b = button(id, label, false, 0).h(px(24.)).w(px(26.)).debug_selector(move || id.into());
            if on { b } else { b.opacity(0.35).cursor_default() }
        };
        let mut crumbs = div().flex_1().min_w_0().flex().items_center().gap(px(2.)).overflow_hidden();
        let last = self.chain.len().saturating_sub(1);
        for (i, f) in self.chain.iter().enumerate() {
            let label: SharedString = if i == 0 { place_name(f) } else { f.name.to_string().into() };
            if i > 0 {
                crumbs = crumbs.child(div().text_color(c(THEME.text3)).child("›"));
            }
            crumbs = crumbs.child(
                div()
                    .id(("crumb", i))
                    .debug_selector(move || format!("crumb-{i}"))
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(3.))
                    .text_size(px(12.))
                    .whitespace_nowrap()
                    .font_weight(if i == last { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(c(if i == last { THEME.text } else { THEME.text2 }))
                    .when(i != last, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(c(THEME.bg3)))
                            .on_click(cx.listener(move |d, _, _, cx| d.go_crumb(i, cx)))
                    })
                    .child(label),
            );
        }
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(nav("fd-back", "‹", !self.back.is_empty()).on_click(cx.listener(|d, _, _, cx| d.go_back(cx))))
            .child(
                nav("fd-forward", "›", !self.forward.is_empty()).on_click(cx.listener(|d, _, _, cx| d.go_forward(cx))),
            )
            .child(nav("fd-up", "↑", self.chain.len() > 1).on_click(cx.listener(|d, _, _, cx| d.up(cx))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(26.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .bg(c(THEME.bg1))
                    .border_1()
                    .border_color(c(THEME.line))
                    .child(crumbs),
            )
            .child(
                button("fd-hidden", tr("Hidden"), self.hidden, THEME.green)
                    .h(px(24.))
                    .px(px(7.))
                    .debug_selector(|| "fd-hidden".into())
                    .on_click(cx.listener(|d, _, _, cx| d.toggle_hidden(cx))),
            )
            .child(
                button("fd-refresh", "⟳", false, 0)
                    .h(px(24.))
                    .w(px(26.))
                    .on_click(cx.listener(|d, _, _, cx| d.refresh(cx))),
            )
            .into_any_element()
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let at = self.chain.first().map(|p| p.id);
        let mut col = div()
            .w(px(176.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(8.))
            .border_r_1()
            .border_color(c(THEME.line))
            .child(caption(tr("Places")));
        for (i, p) in self.places.iter().enumerate() {
            let place = p.clone();
            let on = Some(p.id) == at;
            col = col.child(
                div()
                    .id(("place", i))
                    .debug_selector(move || format!("place-{i}"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .h(px(24.))
                    .rounded(px(4.))
                    .text_size(px(12.))
                    .when(on, |d| d.bg(gpui::rgba(THEME.selection)))
                    .hover(|s| s.bg(c(THEME.bg3)))
                    .cursor_pointer()
                    .child(crate::ui::icon(if p.factory { "folder_opened" } else { "folder" }).size(px(14.)))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(place_name(p)))
                    .on_click(cx.listener(move |d, _, _, cx| d.go_place(place.clone(), cx))),
            );
        }
        if !self.recent.is_empty() {
            col = col.child(div().h(px(8.))).child(caption(tr("Recent")));
            for (i, r) in self.recent.iter().enumerate() {
                let path = PathBuf::from(r);
                let shown = path.file_name().map_or_else(|| r.clone(), |n| n.to_string_lossy().into_owned());
                col = col.child(
                    div()
                        .id(("recent", i))
                        .debug_selector(move || format!("recent-{i}"))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(6.))
                        .h(px(22.))
                        .rounded(px(4.))
                        .text_size(px(11.5))
                        .text_color(c(THEME.text2))
                        .hover(|s| s.bg(c(THEME.bg3)))
                        .cursor_pointer()
                        .tooltip(crate::pages::gear::tip_text(r.clone()))
                        .child(crate::ui::icon("folder").size(px(12.)))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(shown))
                        .on_click(cx.listener(move |d, _, _, cx| d.go_to_path(&path, true, cx))),
                );
            }
        }
        col.into_any_element()
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let cell = |key: SortKey, w: Option<f32>, cx: &mut Context<Self>| {
            let on = self.sort == key;
            let arrow = if !on {
                ""
            } else if self.ascending {
                " ▲"
            } else {
                " ▼"
            };
            let d = div()
                .id(("sort", key as usize))
                .debug_selector(move || format!("sort-{}", key as usize))
                .h_full()
                .flex()
                .items_center()
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(c(if on { THEME.text } else { THEME.text3 }))
                .cursor_pointer()
                .hover(|s| s.text_color(c(THEME.text)))
                .child(format!("{}{arrow}", tr(key.label())))
                .on_click(cx.listener(move |d, _, _, cx| d.set_sort(key, cx)));
            match w {
                Some(w) => d.w(px(w)).flex_none().justify_end().pr(px(8.)),
                None => d.flex_1().min_w_0().pl(px(26.)),
            }
        };
        div()
            .h(px(22.))
            .flex_none()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c(THEME.line))
            .child(cell(SortKey::Name, None, cx))
            .child(cell(SortKey::Kind, Some(64.), cx))
            .child(cell(SortKey::Size, Some(78.), cx))
            .child(cell(SortKey::Modified, Some(92.), cx))
            .into_any_element()
    }

    fn row(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let e = self.rows[i].clone();
        let on = self.selected.contains(&e.id);
        let folder = self.is_dir(&e);
        // in a save dialog the files are shown to name one of them, dimmed beside the folders
        let dim = self.save_mode() && !folder;
        let ty = e.info.get("type").and_then(Value::as_text).map(str::to_owned);
        let icon = super::browser::kind_icon_of(e.kind, false, ty.as_deref());
        let (pick, open) = (e.clone(), e.clone());
        div()
            .id(("fd-row", i))
            .debug_selector(move || format!("fd-row-{i}"))
            .h(px(ROW_H))
            .w_full()
            .flex()
            .items_center()
            .text_size(px(12.))
            .when(on, |d| d.bg(gpui::rgba(THEME.selection)))
            .when(dim && !on, |d| d.text_color(c(THEME.text3)))
            .hover(|s| s.bg(c(THEME.bg3)))
            .cursor_pointer()
            .on_click(cx.listener(move |d, ev: &gpui::ClickEvent, window, cx| {
                window.focus(&d.focus, cx);
                if ev.click_count() >= 2 {
                    d.activate(open.clone(), cx);
                } else {
                    // keymap-ok: Shift and Ctrl/Cmd on a click extend the selection of a list, as in any file dialog
                    let m = ev.modifiers();
                    let toggle = m.secondary(cx);
                    d.click(&pick, m.shift, toggle, cx);
                }
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(6.))
                    .child(crate::ui::icon(icon).size(px(14.)))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(e.name.to_string())),
            )
            .child(self.cell(64., kind_text(e.kind, ty.as_deref())))
            .child(self.cell(78., if folder { String::new() } else { size_text(info_int(&e, "bytes")) }))
            .child(self.cell(92., date_text(info_int(&e, "modified"))))
            .into_any_element()
    }

    fn cell(&self, w: f32, text: String) -> gpui::Div {
        div()
            .w(px(w))
            .flex_none()
            .pr(px(8.))
            .flex()
            .justify_end()
            .text_size(px(11.))
            .text_color(c(THEME.text3))
            .whitespace_nowrap()
            .child(text)
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let loading = self.loading.as_ref().is_some_and(|l| l.since.elapsed() >= LOADING_AFTER);
        let body: AnyElement = if let Some(e) = &self.failed {
            div()
                .p(px(14.))
                .text_size(px(12.))
                .text_color(c(THEME.red))
                .child(super::notices::error_text(e))
                .into_any_element()
        } else if loading || self.places_req.is_some() {
            div().p(px(14.)).text_size(px(12.)).text_color(c(THEME.text3)).child(tr("Loading…")).into_any_element()
        } else if self.loading.is_some() {
            // under 200 ms: nothing yet, and never a half-loaded list
            div().into_any_element()
        } else if self.places.is_empty() {
            div()
                .p(px(14.))
                .text_size(px(12.))
                .text_color(c(THEME.text3))
                .child(tr("No places to browse"))
                .into_any_element()
        } else if self.rows.is_empty() {
            let asked = !self.query.read(cx).value().is_empty() || self.filter + 1 < self.filters.len();
            div()
                .p(px(14.))
                .text_size(px(12.))
                .text_color(c(THEME.text3))
                .child(if asked { tr("Nothing matches the filter") } else { tr("This folder is empty") })
                .into_any_element()
        } else {
            uniform_list(
                "fd-list",
                self.rows.len(),
                cx.processor(|d: &mut FileDialog, range: std::ops::Range<usize>, _, cx| {
                    range.map(|i| d.row(i, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .into_any_element()
        };
        div().id("fd-listing").debug_selector(|| "fd-listing".into()).flex_1().min_h_0().child(body).into_any_element()
    }

    fn type_filters(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(3.))
            .children(self.filters.iter().enumerate().map(|(i, f)| {
                button(("fd-filter", i), f.label.clone(), i == self.filter, THEME.green)
                    .h(px(22.))
                    .px(px(7.))
                    .debug_selector(move || format!("fd-filter-{i}"))
                    .on_click(cx.listener(move |d, _, _, cx| d.set_filter(i, cx)))
            }))
            .into_any_element()
    }

    fn preview_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = self.heard_entry(cx)?;
        let playing = self.hearing.is_some();
        let secs = e.info.get("seconds").and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64)));
        let detail = secs.map(|s| {
            let t = s.round().max(0.0) as u64;
            format!("{}:{:02}", t / 60, t % 60)
        });
        Some(
            div()
                .id("fd-preview")
                .debug_selector(|| "fd-preview".into())
                .flex_none()
                .h(px(30.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(c(THEME.line))
                .bg(c(THEME.bg1))
                .child(
                    button("fd-play", if playing { tr("Stop") } else { tr("Listen") }, playing, THEME.green)
                        .h(px(22.))
                        .px(px(8.))
                        .debug_selector(|| "fd-play".into())
                        .on_click(cx.listener(|d, _, _, cx| d.toggle_hearing(cx))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .child(e.name.to_string()),
                )
                .children(detail.map(|t| div().text_size(px(11.)).text_color(c(THEME.text3)).child(t)))
                .into_any_element(),
        )
    }
}

fn kind_text(k: EntryKind, ty: Option<&str>) -> String {
    let key = match (k, ty) {
        (EntryKind::Folder, _) => "Folder",
        (EntryKind::Audio, _) => "Audio",
        (EntryKind::Midi, _) => "MIDI",
        (EntryKind::Preset, _) => "Preset",
        (EntryKind::Project, _) => "Project",
        (EntryKind::Plugin, _) => "Plugin",
        (EntryKind::Other, Some("soundfont")) => "Sound font",
        (EntryKind::Other, Some("scale" | "keymap")) => "Tuning",
        (EntryKind::Other, _) => "File",
    };
    tr(key).to_string()
}

impl Render for FileDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll(cx);
        if let Some(name) = self.pending_name.take() {
            self.name.update(cx, |n, cx| n.set_value(name, window, cx));
            if std::mem::take(&mut self.pending_confirm) {
                cx.defer_in(window, |d, _, cx| d.confirm(cx));
            }
        }
        let (w, h) = modal_size(window, 900.0, 600.0);
        let remote = self.core.read(cx).port().remote();
        let server = remote.as_ref().map_or_else(String::new, |r| r.server.clone());
        let save = self.save_mode();
        let answer = self.answer(cx);
        let overwrite = self.overwrites(cx);
        let read_only = save && self.current_folder().is_some_and(|f| !self.writable(&f, cx));
        let action = match (&self.pick, overwrite) {
            (Pick::Open { .. }, _) => tr("Open"),
            (Pick::Folder, _) => tr("Choose"),
            (Pick::Save { .. }, true) => tr("Replace"),
            (Pick::Save { .. }, false) => tr("Save"),
        };
        let go_color = if overwrite { THEME.orange } else { THEME.green };
        let can = answer.is_some();
        let preview = self.preview_bar(cx);
        div()
            .id("file-dialog")
            .debug_selector(|| "file-dialog".into())
            .w(px(w))
            .h(px(h))
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(c(THEME.bg2))
            .border_1()
            .border_color(c(THEME.line2))
            .shadow_lg()
            .overflow_hidden()
            .text_color(c(THEME.text))
            .track_focus(&self.focus)
            // keymap-ok: the dialog is a text field with a list, see `key_down`
            .capture_key_down(cx.listener(|d, ev: &KeyDownEvent, window, cx| d.key_down(ev, window, cx)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::BOLD).child(self.title.clone()))
                    .children((!server.is_empty()).then(|| {
                        div()
                            .id("fd-server")
                            .debug_selector(|| "fd-server".into())
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(10.))
                            .bg(c(THEME.bg3))
                            .text_size(px(11.))
                            .text_color(c(THEME.text2))
                            .child(trf("Server: {0}", &[&server]))
                    })),
            )
            .child(div().flex_none().px(px(14.)).pb(px(8.)).child(self.toolbar(cx)))
            .child(
                div().flex_1().min_h_0().flex().border_t_1().border_color(c(THEME.line)).child(self.sidebar(cx)).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(8.))
                                .py(px(6.))
                                .child(
                                    div().w(px(220.)).flex_none().child(crate::ui::text_entry(Input::new(&self.query))),
                                )
                                .child(self.type_filters(cx)),
                        )
                        .child(self.header(cx))
                        .child(self.list(cx))
                        .children(preview),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(14.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(c(THEME.line))
                    .children(self.this_computer.then(|| {
                        button(
                            "fd-this-computer",
                            if save { tr("Save a copy on this computer…") } else { tr("From this computer…") },
                            false,
                            0,
                        )
                        .h(px(26.))
                        .px(px(10.))
                        .debug_selector(|| "fd-this-computer".into())
                        .on_click(cx.listener(|d, _, _, cx| d.this_computer(cx)))
                    }))
                    .children(save.then(|| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_none().text_size(px(12.)).text_color(c(THEME.text2)).child(tr("Name")))
                            .child(div().flex_1().min_w_0().child(crate::ui::text_entry(Input::new(&self.name))))
                    }))
                    .children((!save).then(|| div().flex_1()))
                    .children(read_only.then(|| {
                        div().text_size(px(11.)).text_color(c(THEME.orange)).child(tr("This place is read-only"))
                    }))
                    .child(
                        button("fd-cancel", tr("Cancel"), false, 0)
                            .h(px(26.))
                            .px(px(12.))
                            .debug_selector(|| "fd-cancel".into())
                            .on_click(cx.listener(|d, _, _, cx| d.cancel(cx))),
                    )
                    .child(
                        tbutton("fd-go", action, can, go_color)
                            .debug_selector(|| "fd-go".into())
                            .when(!can, |b| b.opacity(0.5).cursor_default())
                            .when(can, |b| b.on_click(cx.listener(|d, _, _, cx| d.confirm(cx)))),
                    ),
            )
    }
}

/// What the tests look at and drive: the dialog's state by names, and its moves by the names of the entries (the
/// clicks and keys go through the same methods)
#[cfg(test)]
impl FileDialog {
    pub(crate) fn t_places(&self) -> Vec<String> {
        self.places.iter().map(|p| p.name.to_string()).collect()
    }

    pub(crate) fn t_crumbs(&self) -> Vec<String> {
        self.chain.iter().map(|p| p.name.to_string()).collect()
    }

    pub(crate) fn t_rows(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.name.to_string()).collect()
    }

    pub(crate) fn t_selected(&self) -> Vec<String> {
        self.selected_entries().iter().map(|r| r.name.to_string()).collect()
    }

    pub(crate) fn t_recent(&self) -> Vec<String> {
        self.recent.clone()
    }

    pub(crate) fn t_debug(&self) -> String {
        format!(
            "places {:?} (req {:?}) chain {:?} loading {} goto {:?} failed {:?}",
            self.t_places(),
            self.places_req,
            self.t_crumbs(),
            self.loading.is_some(),
            self.goto,
            self.failed
        )
    }

    pub(crate) fn t_failed(&self) -> bool {
        self.failed.is_some()
    }

    /// Listing for the current folder arrived
    pub(crate) fn t_ready(&self) -> bool {
        self.places_req.is_none() && self.loading.is_none() && self.goto.is_empty() && !self.chain.is_empty()
    }

    pub(crate) fn t_hearing(&self) -> Option<bool> {
        self.hearing.as_ref().map(|h| h.playing)
    }

    pub(crate) fn t_overwrites(&self, cx: &App) -> bool {
        self.overwrites(cx)
    }

    pub(crate) fn t_answer(&self, cx: &App) -> Option<Vec<PathBuf>> {
        self.answer(cx)
    }

    pub(crate) fn t_go_place(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(p) = self.places.iter().find(|p| &*p.name == name).cloned() {
            self.go_place(p, cx);
        }
    }

    pub(crate) fn t_enter(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(r) = self.rows.iter().find(|r| &*r.name == name).cloned() {
            self.activate(r, cx);
        }
    }

    pub(crate) fn t_select(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(r) = self.rows.iter().find(|r| &*r.name == name).cloned() {
            self.click(&r, false, false, cx);
        }
    }

    pub(crate) fn t_up(&mut self, cx: &mut Context<Self>) {
        self.up(cx);
    }

    pub(crate) fn t_back(&mut self, cx: &mut Context<Self>) {
        self.go_back(cx);
    }

    pub(crate) fn t_forward(&mut self, cx: &mut Context<Self>) {
        self.go_forward(cx);
    }

    pub(crate) fn t_crumb(&mut self, depth: usize, cx: &mut Context<Self>) {
        self.go_crumb(depth, cx);
    }

    pub(crate) fn t_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_value(text.to_owned(), window, cx));
        // (typing is told by the field's event; a value set from outside is not)
        self.refresh_rows(cx);
    }

    pub(crate) fn t_name(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |q, cx| q.set_value(text.to_owned(), window, cx));
        cx.notify();
    }

    pub(crate) fn t_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        self.set_filter(index, cx);
    }

    pub(crate) fn t_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        self.set_sort(key, cx);
    }

    pub(crate) fn t_hidden(&mut self, cx: &mut Context<Self>) {
        self.toggle_hidden(cx);
    }

    pub(crate) fn t_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm(cx);
    }

    pub(crate) fn t_cancel(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }

    pub(crate) fn t_this_computer(&mut self, cx: &mut Context<Self>) {
        self.this_computer(cx);
    }

    pub(crate) fn t_hear(&mut self, cx: &mut Context<Self>) {
        self.toggle_hearing(cx);
    }

    pub(crate) fn t_step(&mut self, d: isize, cx: &mut Context<Self>) {
        self.step(d, cx);
    }

    pub(crate) fn t_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ev = KeyDownEvent {
            keystroke: gpui::Keystroke::parse(lm_port::intern(key)).expect("a keystroke"),
            is_held: false,
            prefer_character_input: false,
        };
        self.key_down(&ev, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: EntryKind, bytes: i64, modified: i64) -> BrowseEntry {
        BrowseEntry {
            id: EntryId(name.len() as u64 * 1000 + bytes as u64),
            parent: None,
            name: Arc::from(name),
            kind,
            factory: false,
            hidden: false,
            favorite: false,
            info: Value::object([("bytes", Value::int(bytes)), ("modified", Value::int(modified))]),
        }
    }

    fn names(v: &[BrowseEntry]) -> Vec<&str> {
        v.iter().map(|e| &*e.name).collect()
    }

    #[test]
    fn numbers_in_names_sort_as_numbers_and_folders_come_first() {
        let list = vec![
            entry("kick 10.wav", EntryKind::Audio, 5, 0),
            entry("zoo", EntryKind::Folder, 0, 0),
            entry("Kick 2.wav", EntryKind::Audio, 9, 0),
            entry("kick 1.wav", EntryKind::Audio, 1, 0),
        ];
        let all = Filter::new("All", &[]);
        let up = arrange(&list, "", &all, false, false, SortKey::Name, true);
        assert_eq!(names(&up), ["zoo", "kick 1.wav", "Kick 2.wav", "kick 10.wav"]);
        let down = arrange(&list, "", &all, false, false, SortKey::Name, false);
        assert_eq!(names(&down), ["zoo", "kick 10.wav", "Kick 2.wav", "kick 1.wav"]);
        let by_size = arrange(&list, "", &all, false, false, SortKey::Size, false);
        assert_eq!(names(&by_size), ["zoo", "Kick 2.wav", "kick 10.wav", "kick 1.wav"]);
    }

    #[test]
    fn the_filters_keep_folders_and_projects_and_the_query_is_every_word() {
        let list = vec![
            entry("drums", EntryKind::Folder, 0, 0),
            entry("song", EntryKind::Project, 0, 0),
            entry("a kick.wav", EntryKind::Audio, 1, 0),
            entry("a kick.mid", EntryKind::Midi, 1, 0),
            entry("notes.txt", EntryKind::Other, 1, 0),
        ];
        let audio = Filter::new("Audio", &["wav"]);
        assert_eq!(
            names(&arrange(&list, "", &audio, false, false, SortKey::Name, true)),
            ["drums", "a kick.wav", "song"]
        );
        assert_eq!(names(&arrange(&list, "KICK a", &audio, false, false, SortKey::Name, true)), ["a kick.wav"]);
        // a folder picker shows the folders (and the projects, which are folders the program opens, when it says so)
        let all = Filter::new("All", &[]);
        assert_eq!(names(&arrange(&list, "", &all, true, false, SortKey::Name, true)), ["drums"]);
        assert_eq!(names(&arrange(&list, "", &all, true, true, SortKey::Name, true)), ["drums", "song"]);
    }

    #[test]
    fn sizes_and_dates_are_shown_in_the_users_units() {
        assert_eq!(size_text(12), "12 B");
        assert_eq!(size_text(1_500), "1,5 kB");
        assert_eq!(size_text(2_500_000), "2,5 MB");
        assert_eq!(date_text(0), "");
        assert_eq!(date_text(1_765_800_000), "2025-12-15");
        assert_eq!(date_text(951_782_400), "2000-02-29");
    }
}
