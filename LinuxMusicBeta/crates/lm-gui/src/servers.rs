//! Which server the window talks to. The program is always a client of a server, even on one machine: "Este computador"
//! is the server the program starts and finds by itself; the user may add others (another machine, reached by an SSH
//! tunnel with a token). This module is the interface's half: the picker (a list with status and latency, add, edit and
//! remove, connect), and the question asked when the window closes ("stop the server or leave it running?").
//! The application binary is the other half: it keeps the list (`servers.json`), starts and stops servers, and
//! implements [`ServerBook`].
//!
//! Switching is reconnecting: the launcher drops the workspace (and with it the old port, which closes the
//! connection), and starts reaching the other server, with the same loading screen as the first start.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, FontWeight, Global, IntoElement, KeyDownEvent, Render, SharedString, Subscription, Window,
    div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use lm_port::Link;

use crate::core::Core;
use crate::launcher::Launch;
use crate::ui::{THEME, button, c, caption, tbutton, tr, trf};

/// One server of the user's list
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerEntry {
    pub name: String,
    /// `host:port` (a tunnel's end) or a socket path
    pub endpoint: String,
    pub token: Option<String>,
}

/// What to do with the server when the window closes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnClose {
    /// Ask each time
    #[default]
    Ask,
    /// Stop it (the session is saved and closed, the audio stops)
    Stop,
    /// Leave it running (it goes on playing and recording; the next start finds it)
    Leave,
}

impl OnClose {
    pub fn key(self) -> &'static str {
        match self {
            OnClose::Ask => "ask",
            OnClose::Stop => "stop",
            OnClose::Leave => "leave",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "stop" => OnClose::Stop,
            "leave" => OnClose::Leave,
            _ => OnClose::Ask,
        }
    }
}

/// The servers the user keeps, the last one chosen (`None`: this computer's own), and what the window does with the
/// server when it closes
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerList {
    pub entries: Vec<ServerEntry>,
    pub last: Option<String>,
    pub on_close: OnClose,
}

/// What a probe of a server found
#[derive(Clone, Debug, PartialEq)]
pub struct Probed {
    /// The server answered the handshake
    pub reachable: bool,
    /// The handshake's round trip, in milliseconds (the connection's own latency, without the server's work)
    pub latency_ms: f64,
    /// Its name, when it said
    pub name: String,
    /// Why it was not reachable (a translatable key with its arguments), when it was not
    pub error: Option<lm_port::Error>,
}

/// What the application gives the interface to manage servers. Every method that may take time hands back a closure for
/// the interface to run on a thread of its own (nothing here blocks the window, rule 2.1)
pub trait ServerBook: 'static {
    fn load(&self) -> ServerList;
    fn save(&self, list: &ServerList) -> lm_port::Result<()>;
    /// How to reach `server` (`None`: this computer's): the launcher polls it like the first start
    fn launch(&self, server: Option<&str>) -> Box<dyn Launch>;
    /// A look at the server: the handshake, timed. Run on a thread
    fn probe(&self, server: Option<&str>) -> Box<dyn FnOnce() -> Probed + Send>;
    /// Asks the server to stop and waits until it is gone. Run on a thread
    fn stop(&self, server: Option<&str>) -> Box<dyn FnOnce() -> lm_port::Result<()> + Send>;
}

#[derive(Clone)]
struct Book(Rc<dyn ServerBook>);
impl Global for Book {}

/// The server the window is on (`None`: this computer's)
struct Current(Option<String>);
impl Global for Current {}

/// What the launcher gives the picker to switch with: reconnect to this server
#[derive(Clone)]
pub struct Switch(pub Rc<dyn Fn(Option<String>, &mut App)>);
impl Global for Switch {}

/// Makes the book the program's. Called by the launcher when the window is made
pub fn install(book: Rc<dyn ServerBook>, cx: &mut App) {
    let last = book.load().last;
    cx.set_global(Current(last));
    cx.set_global(Book(book));
}

fn book(cx: &App) -> Option<Rc<dyn ServerBook>> {
    cx.try_global::<Book>().map(|b| b.0.clone())
}

/// The name of the server the window is on
pub fn current(cx: &App) -> Option<String> {
    cx.try_global::<Current>().and_then(|c| c.0.clone())
}

/// Whether this program knows servers (the application binary installed a book)
pub fn available(cx: &App) -> bool {
    book(cx).is_some()
}

/// Reconnects the window to `server`
pub fn switch_to(server: Option<String>, cx: &mut App) {
    if let Some(Switch(f)) = cx.try_global::<Switch>().cloned() {
        cx.set_global(Current(server.clone()));
        f(server, cx);
    }
}

/// The window is closing: what happens with the server. Runs `then` (the closing itself) when it is decided and done
/// (the server stopped, if it was to be). Without a book (a core in this process) it runs at once
pub fn closing(core: &Entity<Core>, window: &mut Window, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let Some(book) = book(cx) else { return then(cx) };
    if core.read(cx).port().remote().is_none() {
        return then(cx);
    }
    let list = book.load();
    let server = current(cx);
    let then: Box<dyn FnOnce(&mut App)> = Box::new(then);
    match list.on_close {
        OnClose::Leave => then(cx),
        OnClose::Stop => stop_then(book, server, then, window, cx),
        OnClose::Ask => {
            let view = cx.new(|cx| ClosePrompt::new(book, server, then, window, cx));
            crate::overlay::show(window.window_handle(), view.into(), cx);
        }
    }
}

/// Stops the server (on a thread, with its own overlay while it takes), then runs `then`
fn stop_then(
    book: Rc<dyn ServerBook>,
    server: Option<String>,
    then: Box<dyn FnOnce(&mut App)>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| Stopping::new(book, server, then, window, cx));
    crate::overlay::show(window.window_handle(), view.into(), cx);
}

// ---- the question at closing ----

pub(crate) struct ClosePrompt {
    book: Rc<dyn ServerBook>,
    server: Option<String>,
    then: Option<Box<dyn FnOnce(&mut App)>>,
    remember: bool,
    focus: gpui::FocusHandle,
}

impl ClosePrompt {
    fn new(
        book: Rc<dyn ServerBook>,
        server: Option<String>,
        then: Box<dyn FnOnce(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        ClosePrompt { book, server, then: Some(then), remember: false, focus }
    }

    fn choose(&mut self, choice: OnClose, window: &mut Window, cx: &mut Context<Self>) {
        if self.remember {
            let mut list = self.book.load();
            list.on_close = choice;
            if let Err(e) = self.book.save(&list) {
                lm_base::trace::line("ERR-002", &format!("server list not saved key={}", e.key()));
            }
        }
        let Some(then) = self.then.take() else { return };
        crate::overlay::dismiss(cx);
        match choice {
            OnClose::Stop => stop_then(self.book.clone(), self.server.clone(), then, window, cx),
            _ => then(cx),
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.then = None;
        crate::overlay::dismiss(cx);
    }
}

impl gpui::Focusable for ClosePrompt {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}

impl Render for ClosePrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.server.clone().unwrap_or_else(|| tr("This computer").to_string());
        div()
            .id("close-prompt")
            .debug_selector(|| "close-prompt".into())
            .track_focus(&self.focus)
            // keymap-ok: a question with buttons: Escape answers "cancel"
            .on_key_down(cx.listener(|p, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    p.cancel(cx);
                }
            }))
            .w(px(460.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(c(THEME.bg2))
            .border_1()
            .border_color(c(THEME.line2))
            .shadow_lg()
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .child(tr("Stop the server or leave it running?")),
            )
            .child(div().text_size(px(12.)).text_color(c(THEME.text2)).child(trf("Server: {0}", &[&name])))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(THEME.text2))
                    .child(tr("Left running, it keeps playing and recording, and the next start finds it.")),
            )
            .child(
                div().flex().child(
                    button("remember", tr("Remember my choice"), self.remember, THEME.green)
                        .h(px(24.))
                        .px(px(8.))
                        .debug_selector(|| "remember".into())
                        .on_click(cx.listener(|p, _, _, cx| {
                            p.remember = !p.remember;
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button("close-cancel", tr("Cancel"), false, 0)
                            .h(px(26.))
                            .px(px(12.))
                            .debug_selector(|| "close-cancel".into())
                            .on_click(cx.listener(|p, _, _, cx| p.cancel(cx))),
                    )
                    .child(
                        button("close-stop", tr("Stop the server"), false, 0)
                            .h(px(26.))
                            .px(px(12.))
                            .debug_selector(|| "close-stop".into())
                            .on_click(cx.listener(|p, _, window, cx| p.choose(OnClose::Stop, window, cx))),
                    )
                    .child(
                        tbutton("close-leave", tr("Leave it running"), true, THEME.green)
                            .debug_selector(|| "close-leave".into())
                            .on_click(cx.listener(|p, _, window, cx| p.choose(OnClose::Leave, window, cx))),
                    ),
            )
    }
}

/// The server is stopping (it may take seconds: the loading shows, then the window closes)
struct Stopping {
    done: std::sync::mpsc::Receiver<lm_port::Result<()>>,
    then: Option<Box<dyn FnOnce(&mut App)>>,
    failed: Option<lm_port::Error>,
    began: Instant,
}

impl Stopping {
    fn new(
        book: Rc<dyn ServerBook>,
        server: Option<String>,
        then: Box<dyn FnOnce(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = book.stop(server.as_deref());
        std::thread::Builder::new()
            .name("lm-stop-server".into())
            .spawn(move || {
                let _ = tx.send(stop());
            })
            .ok();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let Ok(finished) = this.update(cx, |s, cx| s.poll(cx)) else { return };
                if finished {
                    return;
                }
            }
        })
        .detach();
        Stopping { done: rx, then: Some(then), failed: None, began: Instant::now() }
    }

    fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        match self.done.try_recv() {
            Ok(Ok(())) => {
                crate::overlay::dismiss(cx);
                if let Some(then) = self.then.take() {
                    cx.defer(move |cx| then(cx));
                }
                true
            }
            // it did not stop (not an admin of that server, say): the window still closes, and the user is told
            Ok(Err(e)) => {
                self.failed = Some(e);
                cx.notify();
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                cx.notify();
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => true,
        }
    }
}

impl Render for Stopping {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.began.elapsed() >= Duration::from_millis(200);
        div()
            .id("stopping")
            .debug_selector(|| "stopping".into())
            .w(px(420.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(10.))
            .bg(c(THEME.bg2))
            .border_1()
            .border_color(c(THEME.line2))
            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(if shown || self.failed.is_some() {
                tr("Stopping the server…")
            } else {
                ""
            }))
            .children(self.failed.as_ref().map(|e| {
                div().text_size(px(12.)).text_color(c(THEME.red)).child(crate::screens::notices::error_text(e))
            }))
            .children(self.failed.as_ref().map(|_| {
                div().flex().justify_end().child(tbutton("stopping-close", tr("Close"), true, THEME.green).on_click(
                    cx.listener(|s, _, _, cx| {
                        crate::overlay::dismiss(cx);
                        if let Some(then) = s.then.take() {
                            cx.defer(move |cx| then(cx));
                        }
                    }),
                ))
            }))
    }
}

// ---- the picker ----

/// The ping that tells how far a server is, repeated while the picker is open
const PROBE_EVERY: Duration = Duration::from_secs(3);

struct Form {
    /// The entry being edited (`None`: a new one)
    editing: Option<String>,
    name: Entity<InputState>,
    address: Entity<InputState>,
    token: Entity<InputState>,
    error: Option<&'static str>,
}

pub struct ServerPicker {
    book: Rc<dyn ServerBook>,
    list: ServerList,
    /// The server the window is on, as the core reports it (a name; empty when it did not say)
    connected: Option<lm_port::RemoteInfo>,
    probes: HashMap<Option<String>, (Probed, Instant)>,
    inflight: HashMap<Option<String>, std::sync::mpsc::Receiver<Probed>>,
    started: HashMap<Option<String>, Instant>,
    form: Option<Form>,
    /// Closes the picker (the overlay, or the launcher's own view)
    done: Rc<dyn Fn(&mut App)>,
    _subs: Vec<Subscription>,
}

impl ServerPicker {
    pub fn new(
        book: Rc<dyn ServerBook>,
        connected: Option<lm_port::RemoteInfo>,
        done: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = book.load();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                if this.update(cx, |p, cx| p.tick(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        ServerPicker {
            book,
            list,
            connected,
            probes: HashMap::new(),
            inflight: HashMap::new(),
            started: HashMap::new(),
            form: None,
            done,
            _subs: Vec::new(),
        }
    }

    fn keys(&self) -> Vec<Option<String>> {
        std::iter::once(None).chain(self.list.entries.iter().map(|e| Some(e.name.clone()))).collect()
    }

    /// Collects the answers of the probes and starts the ones that are due
    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        let keys: Vec<Option<String>> = self.inflight.keys().cloned().collect();
        for k in keys {
            if let Some(rx) = self.inflight.get(&k)
                && let Ok(p) = rx.try_recv()
            {
                self.inflight.remove(&k);
                self.probes.insert(k, (p, Instant::now()));
                changed = true;
            }
        }
        for k in self.keys() {
            let due = self.started.get(&k).is_none_or(|t| t.elapsed() >= PROBE_EVERY);
            if due && !self.inflight.contains_key(&k) {
                let (tx, rx) = std::sync::mpsc::channel();
                let probe = self.book.probe(k.as_deref());
                let spawned = std::thread::Builder::new().name("lm-probe".into()).spawn(move || {
                    let _ = tx.send(probe());
                });
                if spawned.is_ok() {
                    self.inflight.insert(k.clone(), rx);
                }
                self.started.insert(k, Instant::now());
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn connect(&mut self, server: Option<String>, cx: &mut Context<Self>) {
        let mut list = self.book.load();
        list.last = server.clone();
        lm_base::trace::line("SRV-002", &format!("server chosen name={}", server.as_deref().unwrap_or("local")));
        if let Err(e) = self.book.save(&list) {
            lm_base::trace::line("ERR-002", &format!("server list not saved key={}", e.key()));
        }
        let done = self.done.clone();
        done(cx);
        switch_to(server, cx);
    }

    fn remove(&mut self, name: &str, cx: &mut Context<Self>) {
        self.list.entries.retain(|e| e.name != name);
        if self.list.last.as_deref() == Some(name) {
            self.list.last = None;
        }
        let _ = self.book.save(&self.list);
        self.probes.remove(&Some(name.to_owned()));
        cx.notify();
    }

    fn open_form(&mut self, editing: Option<ServerEntry>, window: &mut Window, cx: &mut Context<Self>) {
        let (name, address, token) = match &editing {
            Some(e) => (e.name.clone(), e.endpoint.clone(), e.token.clone().unwrap_or_default()),
            None => (String::new(), String::new(), String::new()),
        };
        let input = |v: String, ph: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(v).placeholder(tr(ph)))
        };
        let (n, a, t) = (
            input(name, "Name", window, cx),
            input(address, "host:port or a socket path", window, cx),
            input(token, "Token (optional)", window, cx),
        );
        n.update(cx, |i, cx| i.focus(window, cx));
        for field in [&n, &a, &t] {
            self._subs.push(cx.subscribe(field, |p: &mut ServerPicker, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    p.save_form(cx);
                }
            }));
        }
        self.form = Some(Form { editing: editing.map(|e| e.name), name: n, address: a, token: t, error: None });
        cx.notify();
    }

    fn save_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_mut() else { return };
        let name = form.name.read(cx).value().trim().to_owned();
        let endpoint = form.address.read(cx).value().trim().to_owned();
        let token = Some(form.token.read(cx).value().trim().to_owned()).filter(|t| !t.is_empty());
        let clash = self.list.entries.iter().any(|e| e.name == name && Some(&e.name) != form.editing.as_ref());
        if name.is_empty() || endpoint.is_empty() {
            form.error = Some("A name and an address are needed");
        } else if clash {
            form.error = Some("A server of that name is already in the list");
        } else {
            let editing = form.editing.clone();
            if let Some(old) = &editing {
                self.list.entries.retain(|e| &e.name != old);
                if self.list.last.as_ref() == Some(old) {
                    self.list.last = Some(name.clone());
                }
                self.probes.remove(&Some(old.clone()));
            }
            self.list.entries.push(ServerEntry { name: name.clone(), endpoint, token });
            let _ = self.book.save(&self.list);
            self.started.remove(&Some(name));
            self.form = None;
        }
        cx.notify();
    }

    fn set_on_close(&mut self, on: OnClose, cx: &mut Context<Self>) {
        self.list.on_close = on;
        let _ = self.book.save(&self.list);
        cx.notify();
    }

    fn row(&self, key: Option<String>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let here = current(cx) == key;
        let entry = key.as_ref().and_then(|k| self.list.entries.iter().find(|e| &e.name == k).cloned());
        let title: SharedString = match &key {
            None => tr("This computer").into(),
            Some(n) => n.clone().into(),
        };
        let detail: String = match &entry {
            None => tr("Started by the program, on this machine").to_string(),
            Some(e) => e.endpoint.clone(),
        };
        let (dot, status) = match self.probes.get(&key) {
            Some((p, _)) if p.reachable => (
                THEME.green,
                if p.latency_ms < 1.0 { tr("under 1 ms").to_string() } else { format!("{:.0} ms", p.latency_ms) },
            ),
            Some((p, _)) => (
                THEME.red,
                match (&key, &p.error) {
                    (None, None) => tr("Not running (it starts when you connect)").to_string(),
                    (_, Some(e)) => crate::screens::notices::error_text(e),
                    _ => tr("Unreachable").to_string(),
                },
            ),
            None => (THEME.text3, tr("Checking…").to_string()),
        };
        let link = if here {
            match self.connected.as_ref().map(|r| &r.link) {
                Some(Link::Connected) => Some(tr("Connected")),
                Some(Link::Reconnecting { .. }) => Some(tr("Reconnecting…")),
                Some(Link::Failed(_)) => Some(tr("Refused")),
                None => None,
            }
        } else {
            None
        };
        let (k1, k2, k3) = (key.clone(), key.clone(), entry.clone());
        let name_key = key.clone().unwrap_or_else(|| "this".into());
        let eid = |what: &str| SharedString::from(format!("{what}-{name_key}"));
        div()
            .id(eid("server"))
            .debug_selector({
                let n = name_key.clone();
                move || format!("server-{n}")
            })
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(6.))
            .border_1()
            .border_color(c(if here { THEME.green } else { THEME.line }))
            .bg(c(if here { THEME.bg3 } else { THEME.bg2 }))
            .child(div().size(px(9.)).flex_none().rounded(px(5.)).bg(c(dot)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).child(title))
                            .children(link.map(|l| div().text_size(px(10.5)).text_color(c(THEME.green)).child(l))),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c(THEME.text3))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(detail),
                    ),
            )
            .child(div().flex_none().text_size(px(11.)).text_color(c(THEME.text2)).child(status))
            .children(entry.is_some().then(|| {
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        button(eid("edit"), tr("Edit"), false, 0)
                            .h(px(22.))
                            .px(px(7.))
                            .debug_selector({
                                let n = name_key.clone();
                                move || format!("edit-{n}")
                            })
                            .on_click(cx.listener(move |p, _, window, cx| p.open_form(k3.clone(), window, cx))),
                    )
                    .child(
                        button(eid("remove"), tr("Remove"), false, 0)
                            .h(px(22.))
                            .px(px(7.))
                            .debug_selector({
                                let n = name_key.clone();
                                move || format!("remove-{n}")
                            })
                            .on_click(cx.listener(move |p, _, _, cx| {
                                if let Some(n) = &k2 {
                                    p.remove(n, cx);
                                }
                            })),
                    )
            }))
            .child(
                tbutton(eid("connect"), if here { tr("Reconnect") } else { tr("Connect") }, !here, THEME.green)
                    .debug_selector(move || format!("connect-{name_key}"))
                    .on_click(cx.listener(move |p, _, _, cx| p.connect(k1.clone(), cx))),
            )
            .into_any_element()
    }
}

impl Render for ServerPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (w, _) = crate::screens::settings::modal_size(window, 640.0, 520.0);
        let rows: Vec<gpui::AnyElement> = self.keys().into_iter().map(|k| self.row(k, cx)).collect();
        let on_close = self.list.on_close;
        let done = self.done.clone();
        let form = self.form.as_ref().map(|f| {
            let error = f.error.map(|e| div().text_size(px(11.)).text_color(c(THEME.red)).child(tr(e)));
            div()
                .id("server-form")
                .debug_selector(|| "server-form".into())
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .rounded(px(6.))
                .border_1()
                .border_color(c(THEME.line2))
                .bg(c(THEME.bg1))
                .child(caption(if f.editing.is_some() { tr("Edit server") } else { tr("Add server") }))
                .child(crate::screens::settings::form_row(tr("Name"), crate::ui::text_entry(Input::new(&f.name))))
                .child(crate::screens::settings::form_row(tr("Address"), crate::ui::text_entry(Input::new(&f.address))))
                .child(crate::screens::settings::form_row(tr("Token"), crate::ui::text_entry(Input::new(&f.token))))
                .children(error)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .child(button("form-cancel", tr("Cancel"), false, 0).h(px(24.)).px(px(10.)).on_click(
                            cx.listener(|p, _, _, cx| {
                                p.form = None;
                                cx.notify();
                            }),
                        ))
                        .child(
                            tbutton("form-save", tr("Save"), true, THEME.green)
                                .debug_selector(|| "form-save".into())
                                .on_click(cx.listener(|p, _, _, cx| p.save_form(cx))),
                        ),
                )
        });
        let choices = [(OnClose::Ask, "Ask"), (OnClose::Stop, "Stop the server"), (OnClose::Leave, "Leave it running")];
        div()
            .id("server-picker")
            .debug_selector(|| "server-picker".into())
            .w(px(w))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(10.))
            .bg(c(THEME.bg2))
            .border_1()
            .border_color(c(THEME.line2))
            .shadow_lg()
            .text_color(c(THEME.text))
            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(tr("Server")))
            .child(div().flex().flex_col().gap(px(6.)).children(rows))
            .children(form)
            .child(
                div().flex().items_center().gap(px(8.)).child(
                    button("add-server", tr("Add server…"), false, 0)
                        .h(px(24.))
                        .px(px(10.))
                        .debug_selector(|| "add-server".into())
                        .on_click(cx.listener(|p, _, window, cx| p.open_form(None, window, cx))),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(c(THEME.line))
                    .child(div().text_size(px(12.)).text_color(c(THEME.text2)).child(tr("When the window closes:")))
                    .children(choices.into_iter().map(|(on, label)| {
                        button(("on-close", on as usize), tr(label), on_close == on, THEME.green)
                            .h(px(22.))
                            .px(px(7.))
                            .debug_selector(move || format!("on-close-{}", on.key()))
                            .on_click(cx.listener(move |p, _, _, cx| p.set_on_close(on, cx)))
                    })),
            )
            .child(
                div().flex().justify_end().child(
                    tbutton("server-close", tr("Close"), false, 0)
                        .debug_selector(|| "server-close".into())
                        .on_click(move |_, _, cx| done(cx)),
                ),
            )
    }
}

/// Opens the picker over the window (the workspace's overlay), from a menu or the palette
pub fn open_picker(core: &Entity<Core>, window: &mut Window, cx: &mut App) {
    let Some(book) = book(cx) else { return };
    let connected = core.read(cx).port().remote();
    let done: Rc<dyn Fn(&mut App)> = Rc::new(|cx| {
        crate::overlay::dismiss(cx);
    });
    let view = cx.new(|cx| ServerPicker::new(book, connected, done, window, cx));
    crate::overlay::show(window.window_handle(), view.into(), cx);
}

/// What the tests look at and drive
#[cfg(test)]
impl ServerPicker {
    /// (name, reachable, latency in ms) of each row, once probed
    pub(crate) fn t_status(&self) -> Vec<(Option<String>, Option<bool>, f64)> {
        self.keys()
            .into_iter()
            .map(|k| {
                let p = self.probes.get(&k).map(|(p, _)| p);
                (k, p.map(|p| p.reachable), p.map_or(0.0, |p| p.latency_ms))
            })
            .collect()
    }

    pub(crate) fn t_form_open(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn t_form_error(&self) -> Option<&'static str> {
        self.form.as_ref().and_then(|f| f.error)
    }

    pub(crate) fn t_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_form(None, window, cx);
    }

    pub(crate) fn t_edit(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let e = self.list.entries.iter().find(|e| e.name == name).cloned();
        self.open_form(e, window, cx);
    }

    pub(crate) fn t_fill(
        &mut self,
        name: &str,
        address: &str,
        token: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(f) = &self.form else { return };
        f.name.update(cx, |i, cx| i.set_value(name.to_owned(), window, cx));
        f.address.update(cx, |i, cx| i.set_value(address.to_owned(), window, cx));
        f.token.update(cx, |i, cx| i.set_value(token.to_owned(), window, cx));
    }

    pub(crate) fn t_save(&mut self, cx: &mut Context<Self>) {
        self.save_form(cx);
    }

    pub(crate) fn t_remove(&mut self, name: &str, cx: &mut Context<Self>) {
        self.remove(name, cx);
    }

    pub(crate) fn t_connect(&mut self, server: Option<&str>, cx: &mut Context<Self>) {
        self.connect(server.map(str::to_owned), cx);
    }

    pub(crate) fn t_on_close(&mut self, on: OnClose, cx: &mut Context<Self>) {
        self.set_on_close(on, cx);
    }
}

#[cfg(test)]
impl ClosePrompt {
    pub(crate) fn t_choose(&mut self, choice: OnClose, remember: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.remember = remember;
        self.choose(choice, window, cx);
    }

    pub(crate) fn t_cancel(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }
}
