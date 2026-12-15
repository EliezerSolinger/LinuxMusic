//! The interface over the network: the real `Workspace` on a `RemotePort`, against an in-process server whose core is a
//! real session with a temporary projects folder. The flows of the file boundary are driven through the interface's own
//! functions (the native dialogs are the machine's, not ours to drive) and the client's disk is looked at: nothing of the
//! project lands on it but the copy the user asked for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
use lm_port::{CorePort, PathStep, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};
use lm_session::{LocalPort, Session, SessionConfig};

use crate::core::Core;
use crate::model;
use crate::screens::files;
use crate::workspace::{self, Workspace};

pub(crate) fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lm-gui-remote-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A server in a thread of its own: a real session and its `LocalPort`, pumped with the network server as
/// `lm-headless serve` does, until dropped
pub(crate) struct Hosted {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub(crate) socket: PathBuf,
}

impl Hosted {
    pub(crate) fn start(root: &Path, projects: &Path) -> Hosted {
        let socket = root.join("server.sock");
        let stop = Arc::new(AtomicBool::new(false));
        let (s, sock, proj, up) = (stop.clone(), socket.clone(), projects.to_path_buf(), root.join("uploads"));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let untitled = root.join("untitled");
        let thread = std::thread::spawn(move || {
            let mut session = Session::new(SessionConfig::headless(untitled).expect("config")).expect("a session");
            session
                .set_preference(&[PathStep::key("projectsFolder")], Value::text(proj.display().to_string()))
                .expect("the projects folder");
            session.create(proj.join("song")).expect("a project");
            let mut port = LocalPort::new(session);
            let mut cfg = ServerConfig::new("test server");
            cfg.socket = Some(sock);
            cfg.uploads = up;
            let mut server = Server::start(cfg).expect("server");
            let _ = ready_tx.send(());
            while !s.load(Ordering::Relaxed) {
                port.pump();
                server.pump(&mut port);
                std::thread::sleep(Duration::from_millis(3));
            }
        });
        ready_rx.recv_timeout(Duration::from_secs(60)).expect("the server started");
        Hosted { stop, thread: Some(thread), socket }
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub(crate) fn open_client<'a>(
    cx: &'a mut TestAppContext,
    host: &Hosted,
) -> (Entity<Workspace>, Entity<Core>, &'a mut VisualTestContext) {
    let schemas = Arc::new(lm_session::internal_plugins().unwrap().project_schemas().unwrap());
    let port = RemotePort::connect(ClientConfig::new(Endpoint::Unix(host.socket.clone()), schemas)).expect("connect");
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(port));
    let (ws, vcx) = cx.add_window_view(move |window, cx| Workspace::new(p.take().unwrap(), window, cx));
    vcx.run_until_parked();
    let core = ws.read_with(vcx, |ws, _| ws.core.clone());
    (ws, core, vcx)
}

/// Lets real time pass (the server is another thread) until `done`, with the clock of GPUI running the pump
pub(crate) fn wait_for(cx: &mut VisualTestContext, what: &str, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done(cx) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

/// A 16-bit mono WAV of one second of a tone at 8 kHz
pub(crate) fn tone() -> Vec<u8> {
    let rate = 8000u32;
    let samples: Vec<u8> =
        (0..rate).flat_map(|n| (((f64::from(n) * 0.2).sin() * 8000.0) as i16).to_le_bytes()).collect();
    let data = samples.len() as u32;
    let mut v = Vec::new();
    v.extend(b"RIFF");
    v.extend((36 + data).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(rate.to_le_bytes());
    v.extend((rate * 2).to_le_bytes());
    v.extend(2u16.to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend(data.to_le_bytes());
    v.extend(samples);
    v
}

fn listing(dir: &Path) -> Vec<String> {
    fn walk(d: &Path, base: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.push(p.strip_prefix(base).unwrap().display().to_string());
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

#[gpui::test]
fn the_interface_over_the_network_moves_files_through_the_port_and_leaves_the_clients_disk_alone(
    cx: &mut TestAppContext,
) {
    let root = temp("root");
    let projects = root.join("projects");
    let client_disk = temp("client");
    std::fs::create_dir_all(&projects).unwrap();
    let host = Hosted::start(&root, &projects);
    let (_ws, core, cx) = open_client(cx, &host);

    // the interface knows its core is somewhere else
    assert!(!cx.update(|_, cx| files::local(&core, cx)));
    let info = core.read_with(cx, |c, _| c.port().remote()).expect("a remote core");
    assert_eq!(info.server, "test server");
    assert_eq!(info.link, lm_port::Link::Connected);

    // a sound dropped on the arrangement is uploaded and becomes an audio track with its item
    let dropped = client_disk.join("dropped.wav");
    std::fs::write(&dropped, tone()).unwrap();
    let tracks_before = core.read_with(cx, |c, _| model::tracks(c.port().root()).len());
    cx.update(|_, cx| files::import_paths(&core, std::slice::from_ref(&dropped), 0, cx));
    wait_for(cx, "the audio track", |cx| {
        core.read_with(cx, |c, _| model::tracks(c.port().root()).len() > tracks_before)
    });
    let track = core.read_with(cx, |c, _| model::tracks(c.port().root()).last().cloned()).unwrap();
    assert_eq!(track.items.len(), 1, "the item is at the drop");
    assert!(track.items[0].audio);

    // a MIDI file is uploaded and imported by the core from its own copy
    let midi = client_disk.join("riff.mid");
    let t = |tick, event| lm_smf::Timed { tick, event };
    let smf = lm_smf::Smf {
        format: 1,
        ppq: 480,
        tracks: vec![lm_smf::Track {
            events: vec![
                t(0, lm_smf::Event::TrackName("Riff".into())),
                t(0, lm_smf::Event::NoteOn { channel: 0, key: 60, velocity: 100 }),
                t(480, lm_smf::Event::NoteOff { channel: 0, key: 60, velocity: 0 }),
            ],
        }],
    };
    std::fs::write(&midi, lm_smf::write(&smf)).unwrap();
    let tracks_before = core.read_with(cx, |c, _| model::tracks(c.port().root()).len());
    cx.update(|_, cx| files::import_paths(&core, std::slice::from_ref(&midi), 0, cx));
    wait_for(cx, "the MIDI track", |cx| {
        core.read_with(cx, |c, _| model::tracks(c.port().root()).len() > tracks_before)
    });

    // a project folder dropped from this machine is refused with a notice, never sent as a path
    let folder = client_disk.join("someproject");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("projeto.json"), "{}").unwrap();
    cx.update(|_, cx| files::import_paths(&core, std::slice::from_ref(&folder), 0, cx));
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
    let open = core.read_with(cx, |c, _| {
        c.port().status().get("project").and_then(|p| p.get("folder")).and_then(Value::as_text).map(str::to_owned)
    });
    assert!(open.as_deref().is_some_and(|f| f.ends_with("song")), "the server's project did not change: {open:?}");

    // an export is written on the server and comes down as the copy the user asked for
    let to = client_disk.join("saved.mid");
    let first = core.read_with(cx, |c, _| model::tracks(c.port().root()).last().map(|t| t.id)).unwrap();
    cx.update(|_, cx| {
        files::export_to(
            &core,
            "midi.export",
            Value::object([("track", Value::text(first.to_string()))]),
            "riff.mid",
            to.clone(),
            cx,
        )
    });
    wait_for(cx, "the copy", |_| to.exists());
    let copy = std::fs::read(&to).unwrap();
    assert_eq!(&copy[..4], b"MThd", "a MIDI file came down");
    // and it is on the server too, inside its projects folder, where the action wrote it
    assert!(listing(&projects).iter().any(|f| f.ends_with("riff.mid")), "{:?}", listing(&projects));

    // the client's disk holds what the test put there and the one copy: no project, no peaks, no uploads, no parts
    let mut expected = vec!["dropped.wav", "riff.mid", "saved.mid", "someproject/projeto.json"];
    expected.sort();
    assert_eq!(listing(&client_disk), expected);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&client_disk);
}

/// The window opens before its core is there: it shows the stage while the server starts, then the workspace takes its
/// place; a failure stays on the window with its error
struct Script(Vec<crate::launcher::Launched>);

impl crate::launcher::Launch for Script {
    fn poll(&mut self) -> crate::launcher::Launched {
        self.0.remove(0)
    }
}

#[gpui::test]
fn the_window_shows_the_start_then_the_workspace(cx: &mut TestAppContext) {
    use crate::launcher::{Launched, Launcher};
    let fake = lm_port_fake::FakePort::new(lm_port_fake::Config { tracks: 2, slow_delay: None, slow_track: 0 }).unwrap();
    let prefs = fake.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let script = Script(vec![
        Launched::Waiting("app.server.starting"),
        Launched::Waiting("app.server.connecting"),
        Launched::Ready(Box::new(fake)),
    ]);
    let (launcher, cx) = cx.add_window_view(move |window, cx| {
        Launcher::new(
            script,
            None,
            |port, window, cx| cx.new(|cx| Workspace::new(port, window, cx)),
            window,
            cx,
        )
    });
    // nothing yet: the window is up and has no workspace
    cx.run_until_parked();
    assert!(launcher.read_with(cx, |l, _| l.workspace().is_none()));
    wait_for(cx, "the workspace", |cx| launcher.read_with(cx, |l, _| l.workspace().is_some()));

    let failing = Script(vec![Launched::Failed(lm_port::Error::new("app.server.exited"))]);
    let fake = lm_port_fake::FakePort::new(lm_port_fake::Config { tracks: 1, slow_delay: None, slow_track: 0 }).unwrap();
    let _keep = fake;
    let (launcher, cx2) = cx.add_window_view(move |window, cx| {
        Launcher::new(failing, None, |_, _, _| unreachable!("no port"), window, cx)
    });
    wait_for(cx2, "the failure", |cx| launcher.read_with(cx, |l, _| l.failure().is_some()));
    assert_eq!(launcher.read_with(cx2, |l, _| l.failure().map(|e| e.key())), Some("app.server.exited"));
}
