//! The server picker and the question at closing: the picker's flows against a book kept in memory (add, edit, remove,
//! status and latency, switching), the window reconnecting through the launcher, and what the window does with the
//! server when it closes, over a real connection to an in-process server.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
use lm_port::CorePort;

use super::remote_flows::{Hosted, open_client, temp, wait_for};
use crate::launcher::{Launch, Launched, Launcher};
use crate::servers::{self, OnClose, Probed, ServerBook, ServerEntry, ServerList, ServerPicker};
use crate::workspace::{self, Workspace};

/// A book in memory: the list, what was launched, probed and stopped
#[derive(Default)]
pub(crate) struct State {
    pub(crate) list: ServerList,
    launched: Vec<Option<String>>,
    stopped: Vec<Option<String>>,
}

pub(crate) struct Memory(pub(crate) Rc<RefCell<State>>);

/// Starts "reaching" a server by handing the window a fake core with as many tracks as the server's name is long
struct Reach(Option<Box<dyn CorePort>>);

impl Launch for Reach {
    fn poll(&mut self) -> Launched {
        match self.0.take() {
            Some(p) => Launched::Ready(p),
            None => Launched::Failed(lm_port::Error::new("app.server.exited")),
        }
    }
}

fn fake(tracks: usize) -> Box<dyn CorePort> {
    Box::new(
        lm_port_fake::FakePort::new(lm_port_fake::Config { tracks, slow_delay: None, slow_track: 0 }).expect("a fake"),
    )
}

impl ServerBook for Memory {
    fn load(&self) -> ServerList {
        self.0.borrow().list.clone()
    }

    fn save(&self, list: &ServerList) -> lm_port::Result<()> {
        self.0.borrow_mut().list = list.clone();
        Ok(())
    }

    fn launch(&self, server: Option<&str>) -> Box<dyn Launch> {
        self.0.borrow_mut().launched.push(server.map(str::to_owned));
        Box::new(Reach(Some(fake(server.map_or(1, str::len)))))
    }

    fn probe(&self, server: Option<&str>) -> Box<dyn FnOnce() -> Probed + Send> {
        let name = server.map(str::to_owned);
        Box::new(move || match name.as_deref() {
            None => Probed { reachable: true, latency_ms: 0.4, name: "this".into(), error: None },
            Some("studio") => Probed { reachable: true, latency_ms: 23.0, name: "studio".into(), error: None },
            Some(_) => Probed {
                reachable: false,
                latency_ms: 0.0,
                name: String::new(),
                error: Some(lm_port::Error::new("remote.io")),
            },
        })
    }

    fn stop(&self, server: Option<&str>) -> Box<dyn FnOnce() -> lm_port::Result<()> + Send> {
        self.0.borrow_mut().stopped.push(server.map(str::to_owned));
        Box::new(|| Ok(()))
    }
}

pub(crate) fn entry(name: &str, endpoint: &str) -> ServerEntry {
    ServerEntry { name: name.into(), endpoint: endpoint.into(), token: None }
}

pub(crate) fn book_with(entries: Vec<ServerEntry>) -> (Rc<RefCell<State>>, Rc<dyn ServerBook>) {
    let state = Rc::new(RefCell::new(State {
        list: ServerList { entries, last: None, on_close: OnClose::Ask },
        ..State::default()
    }));
    (state.clone(), Rc::new(Memory(state)))
}

fn picker(cx: &mut VisualTestContext) -> Entity<ServerPicker> {
    cx.update(|_, cx| crate::overlay::any(cx))
        .expect("the picker is open")
        .downcast::<ServerPicker>()
        .expect("it is the server picker")
}

#[gpui::test]
fn the_picker_lists_this_computer_and_the_servers_with_their_status_and_latency(cx: &mut TestAppContext) {
    let (_state, book) = book_with(vec![entry("studio", "127.0.0.1:7400"), entry("away", "10.0.0.9:7400")]);
    let fake =
        lm_port_fake::FakePort::new(lm_port_fake::Config { tracks: 1, slow_delay: None, slow_track: 0 }).unwrap();
    let prefs = fake.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(fake));
    let (ws, cx) = cx.add_window_view(move |window, cx| Workspace::new(p.take().unwrap(), window, cx));
    cx.update(|_, cx| servers::install(book, cx));
    let core = ws.read_with(cx, |ws, _| ws.core.clone());
    cx.update(|window, cx| servers::open_picker(&core, window, cx));
    let pk = picker(cx);
    // probed in the background: "this computer" answers fast, the studio is 23 ms away, the other is not there
    wait_for(cx, "the probes", |cx| pk.read_with(cx, |p, _| p.t_status().iter().all(|(_, r, _)| r.is_some())));
    let status = pk.read_with(cx, |p, _| p.t_status());
    assert_eq!(status[0], (None, Some(true), 0.4));
    assert_eq!(status[1], (Some("studio".into()), Some(true), 23.0));
    assert_eq!(status[2], (Some("away".into()), Some(false), 0.0));
}

#[gpui::test]
fn servers_are_added_edited_and_removed_and_the_book_keeps_them(cx: &mut TestAppContext) {
    let (state, book) = book_with(vec![entry("studio", "127.0.0.1:7400")]);
    let fake =
        lm_port_fake::FakePort::new(lm_port_fake::Config { tracks: 1, slow_delay: None, slow_track: 0 }).unwrap();
    let prefs = fake.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(fake));
    let (ws, cx) = cx.add_window_view(move |window, cx| Workspace::new(p.take().unwrap(), window, cx));
    cx.update(|_, cx| servers::install(book, cx));
    let core = ws.read_with(cx, |ws, _| ws.core.clone());
    cx.update(|window, cx| servers::open_picker(&core, window, cx));
    let pk = picker(cx);

    // add: a name and an address are needed; a name in use is refused
    cx.update(|window, cx| pk.update(cx, |p, cx| p.t_add(window, cx)));
    assert!(pk.read_with(cx, |p, _| p.t_form_open()));
    pk.update(cx, |p, cx| p.t_save(cx));
    assert_eq!(pk.read_with(cx, |p, _| p.t_form_error()), Some("A name and an address are needed"));
    cx.update(|window, cx| pk.update(cx, |p, cx| p.t_fill("studio", "1.2.3.4:5", "", window, cx)));
    pk.update(cx, |p, cx| p.t_save(cx));
    assert_eq!(pk.read_with(cx, |p, _| p.t_form_error()), Some("A server of that name is already in the list"));
    cx.update(|window, cx| pk.update(cx, |p, cx| p.t_fill("garage", "192.168.1.5:7400", "S3CRET", window, cx)));
    pk.update(cx, |p, cx| p.t_save(cx));
    assert!(!pk.read_with(cx, |p, _| p.t_form_open()));
    let list = state.borrow().list.clone();
    assert_eq!(list.entries.len(), 2);
    assert_eq!(
        list.entries[1],
        ServerEntry { name: "garage".into(), endpoint: "192.168.1.5:7400".into(), token: Some("S3CRET".into()) }
    );

    // edit: the address changes, the name stays; the token is kept when it is not touched
    cx.update(|window, cx| pk.update(cx, |p, cx| p.t_edit("garage", window, cx)));
    cx.update(|window, cx| pk.update(cx, |p, cx| p.t_fill("garage", "192.168.1.6:7400", "S3CRET", window, cx)));
    pk.update(cx, |p, cx| p.t_save(cx));
    assert_eq!(state.borrow().list.entries[1].endpoint, "192.168.1.6:7400");
    assert_eq!(state.borrow().list.entries.len(), 2);

    // remove
    pk.update(cx, |p, cx| p.t_remove("studio", cx));
    let names: Vec<String> = state.borrow().list.entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, ["garage"]);

    // "when the window closes" is kept too
    pk.update(cx, |p, cx| p.t_on_close(OnClose::Leave, cx));
    assert_eq!(state.borrow().list.on_close, OnClose::Leave);
}

#[gpui::test]
fn choosing_a_server_reconnects_the_window_and_remembers_the_choice(cx: &mut TestAppContext) {
    let (state, book) = book_with(vec![entry("studio", "127.0.0.1:7400")]);
    let first = fake(2);
    let prefs = first.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let script = Reach(Some(first));
    let b = book.clone();
    let (launcher, cx) = cx.add_window_view(move |window, cx| {
        Launcher::new(script, Some(b), |port, window, cx| cx.new(|cx| Workspace::new(port, window, cx)), window, cx)
    });
    wait_for(cx, "the first workspace", |cx| launcher.read_with(cx, |l, _| l.workspace().is_some()));
    let tracks_of = |cx: &mut VisualTestContext, l: &Entity<Launcher>| {
        let ws = l.read_with(cx, |l, _| l.workspace().cloned()).expect("a workspace");
        ws.read_with(cx, |ws, cx| crate::model::tracks(ws.core.read(cx).port().root()).len())
    };
    // (what a fake of n tracks shows, counted on a fresh one: the window is on the right core when it matches)
    let shows = |n: usize| crate::model::tracks(fake(n).root()).len();
    assert_eq!(tracks_of(cx, &launcher), shows(2));

    // from the File menu's picker: connect to "studio" (a core of 6 tracks, by the name's length)
    let core = launcher.read_with(cx, |l, _| l.workspace().cloned()).unwrap().read_with(cx, |ws, _| ws.core.clone());
    cx.update(|window, cx| servers::open_picker(&core, window, cx));
    let pk = picker(cx);
    pk.update(cx, |p, cx| p.t_connect(Some("studio"), cx));
    cx.run_until_parked();
    assert_eq!(state.borrow().launched, [Some("studio".to_string())], "the book was asked to reach the server");
    wait_for(cx, "the other server", |cx| {
        launcher.read_with(cx, |l, _| l.workspace().is_some()) && tracks_of(cx, &launcher) == shows(6)
    });
    assert_eq!(state.borrow().launched, [Some("studio".to_string())]);
    assert_eq!(state.borrow().list.last.as_deref(), Some("studio"), "the choice is remembered");
    assert!(cx.update(|_, cx| crate::overlay::any(cx)).is_none(), "the picker closed");
    assert_eq!(cx.update(|_, cx| servers::current(cx)).as_deref(), Some("studio"));

    // and back to this computer
    let core = launcher.read_with(cx, |l, _| l.workspace().cloned()).unwrap().read_with(cx, |ws, _| ws.core.clone());
    cx.update(|window, cx| servers::open_picker(&core, window, cx));
    let pk = picker(cx);
    pk.update(cx, |p, cx| p.t_connect(None, cx));
    wait_for(cx, "this computer", |cx| {
        launcher.read_with(cx, |l, _| l.workspace().is_some()) && tracks_of(cx, &launcher) == shows(1)
    });
    assert_eq!(state.borrow().list.last, None);
}

/// Connected to a real in-process server, so the window's core is a remote one and closing has a server to decide about
fn connected<'a>(
    cx: &'a mut TestAppContext,
    book: Rc<dyn ServerBook>,
    name: &str,
) -> (Hosted, Entity<crate::core::Core>, &'a mut VisualTestContext) {
    let root = temp(name);
    let projects = root.join("projects");
    std::fs::create_dir_all(&projects).unwrap();
    let host = Hosted::start(&root, &projects);
    let (_ws, core, vcx) = open_client(cx, &host);
    vcx.update(|_, cx| servers::install(book, cx));
    (host, core, vcx)
}

#[gpui::test]
fn closing_asks_whether_to_stop_the_server_and_can_remember_the_answer(cx: &mut TestAppContext) {
    let (state, book) = book_with(Vec::new());
    let (_host, core, cx) = connected(cx, book, "close-ask");
    let ran = Arc::new(AtomicUsize::new(0));
    let close = |cx: &mut VisualTestContext, ran: &Arc<AtomicUsize>| {
        let ran = ran.clone();
        cx.update(|window, cx| {
            servers::closing(
                &core,
                window,
                move |_| {
                    ran.fetch_add(1, Ordering::SeqCst);
                },
                cx,
            )
        });
        cx.run_until_parked();
    };
    let prompt = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::overlay::any(cx)).map(|v| v.downcast::<crate::servers::ClosePrompt>())
    };
    // asking: nothing closes until the user answers; Cancel keeps the window
    close(cx, &ran);
    let p = prompt(cx).expect("the question is on the window").expect("it is the question");
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    cx.update(|_, cx| p.update(cx, |p, cx| p.t_cancel(cx)));
    cx.run_until_parked();
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert!(prompt(cx).is_none());

    // "leave it running", remembered: the window closes, the server is not stopped, and the next time nothing is asked
    close(cx, &ran);
    let p = prompt(cx).unwrap().unwrap();
    cx.update(|window, cx| p.update(cx, |p, cx| p.t_choose(OnClose::Leave, true, window, cx)));
    cx.run_until_parked();
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert!(state.borrow().stopped.is_empty());
    assert_eq!(state.borrow().list.on_close, OnClose::Leave);
    close(cx, &ran);
    assert!(prompt(cx).is_none(), "the choice was remembered");
    assert_eq!(ran.load(Ordering::SeqCst), 2);

    // "stop", remembered: the server is stopped (a thread) and then the window closes
    state.borrow_mut().list.on_close = OnClose::Ask;
    close(cx, &ran);
    let p = prompt(cx).unwrap().unwrap();
    cx.update(|window, cx| p.update(cx, |p, cx| p.t_choose(OnClose::Stop, true, window, cx)));
    wait_for(cx, "the window to close after the stop", |_| ran.load(Ordering::SeqCst) == 3);
    assert_eq!(state.borrow().stopped, [None]);
    assert_eq!(state.borrow().list.on_close, OnClose::Stop);
    close(cx, &ran);
    wait_for(cx, "the second stop", |_| ran.load(Ordering::SeqCst) == 4);
    assert_eq!(state.borrow().stopped, [None, None], "with the choice remembered it stops without asking");
}

#[gpui::test]
fn a_window_on_a_core_in_its_own_process_closes_without_a_question(cx: &mut TestAppContext) {
    let (state, book) = book_with(Vec::new());
    let fake =
        lm_port_fake::FakePort::new(lm_port_fake::Config { tracks: 1, slow_delay: None, slow_track: 0 }).unwrap();
    let prefs = fake.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(fake));
    let (ws, cx) = cx.add_window_view(move |window, cx| Workspace::new(p.take().unwrap(), window, cx));
    cx.update(|_, cx| servers::install(book, cx));
    let core = ws.read_with(cx, |ws, _| ws.core.clone());
    let ran = Arc::new(AtomicUsize::new(0));
    let r = ran.clone();
    cx.update(|window, cx| {
        servers::closing(
            &core,
            window,
            move |_| {
                r.fetch_add(1, Ordering::SeqCst);
            },
            cx,
        )
    });
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert!(state.borrow().stopped.is_empty());
}
