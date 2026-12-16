//! A keyboard plugged into the client's machine plays on the server: listed with the server's own ports ("<device>
//! (deste computador)" in the interface), configured in the same preference, forwarded with the instant it was played,
//! and usable for mappings and MIDI learn like a device on the server. Against a real session, over a real connection.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lm_base::{HostTime, Label};
use lm_midimap::{DocSource, MapScope, MapTarget, Mapping, Message, NodeRef, Transform};
use lm_port::{CorePort, PathStep, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};
use lm_session::{LocalPort, Session, SessionConfig};
use lm_state::{NodeId, ROOT};

fn temp(name: &str) -> PathBuf {
    // (a Unix socket path is short: the name stays short)
    let p = std::path::PathBuf::from("/tmp").join(format!("lmc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn volume(root: &Value, t: NodeId) -> f64 {
    root.get("tracks")
        .into_iter()
        .flat_map(Value::items)
        .find(|v| v.get("id").and_then(Value::as_text) == Some(t.to_string().as_str()))
        .and_then(|v| v.get("volume").and_then(Value::as_real))
        .unwrap_or(-1.0)
}

struct Hosted {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    socket: PathBuf,
    track: NodeId,
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A server whose session has a synth track, the client's keyboard configured as the port "Keys" (the way the user does
/// it in the MIDI settings), and a mapping of its CC 7 to the track's volume
fn host(root: &std::path::Path, configured: bool) -> Hosted {
    let socket = root.join("server.sock");
    let stop = Arc::new(AtomicBool::new(false));
    let (s, sock, up) = (stop.clone(), socket.clone(), root.join("uploads"));
    let untitled = root.join("untitled");
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let mut session = Session::new(SessionConfig::headless(untitled).expect("config")).expect("a session");
        let n = session.document().root().get("tracks").map_or(0, Value::len);
        let mut id = None;
        session
            .document_mut()
            .transact(Label::new("test.track"), |e| {
                let instrument = Value::object([
                    ("plugin", Value::text("tripleoscillator")),
                    ("version", Value::int(2)),
                    ("state", Value::empty_object()),
                ]);
                id = Some(e.insert(
                    ROOT,
                    "tracks",
                    n,
                    Value::object([("name", Value::text("Synth")), ("instrument", instrument)]),
                )?);
                Ok(())
            })
            .expect("a track");
        let track = id.unwrap();
        assert!(session.settle(Duration::from_secs(30)));
        if configured {
            let port = Value::object([
                ("client", Value::text("remote")),
                ("port", Value::text("Test Keys")),
                ("backend", Value::text("remote")),
                ("alias", Value::text("Keys")),
                ("role", Value::text("both")),
                ("input", Value::bool(true)),
            ]);
            session
                .set_preference(&[PathStep::key("midi"), PathStep::key("ports")], Value::list([port]))
                .expect("the port");
            session.midi_refresh();
            let target = MapTarget::Param { node: NodeRef::Id(track), key: "volume".into() };
            let m = Mapping {
                id: None,
                source: DocSource { port: "Keys".into(), channel: Some(0), message: Message::Cc { number: 7 } },
                touch: None,
                target,
                transform: Transform { takeover: lm_midimap::Takeover::Jump, ..Transform::default() },
                feedback: false,
                consume: true,
                feedback_to: None,
            };
            session.midi_add_mapping(&m, MapScope::Project, Label::new("test")).expect("a mapping");
            assert!(session.settle(Duration::from_secs(30)));
        }
        let mut port = LocalPort::new(session);
        let mut cfg = ServerConfig::new("midi server");
        cfg.socket = Some(sock);
        cfg.uploads = up;
        let mut server = Server::start(cfg).expect("server");
        let _ = tx.send(track);
        while !s.load(Ordering::Relaxed) {
            port.pump();
            server.pump(&mut port);
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    let track = rx.recv_timeout(Duration::from_secs(60)).expect("started");
    Hosted { stop, thread: Some(thread), socket, track }
}

fn client(h: &Hosted) -> RemotePort {
    let schemas = Arc::new(lm_session::internal_plugins().unwrap().project_schemas().unwrap());
    RemotePort::connect(ClientConfig::new(Endpoint::Unix(h.socket.clone()), schemas)).expect("connect")
}

fn until(port: &mut RemotePort, what: &str, mut f: impl FnMut(&mut RemotePort) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(port) {
        assert!(Instant::now() < end, "timed out: {what}");
        port.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ms(n: u64) -> u64 {
    n * 1_000_000
}

#[test]
fn the_keyboard_of_the_client_is_listed_with_the_servers_ports_and_withdrawn_when_the_client_leaves() {
    let root = temp("list");
    let h = host(&root, false);
    let mut a = client(&h);
    let forward = a.midi_forward();
    forward.devices(vec!["Test Keys".into(), "Pad".into()]);
    let listed = |p: &mut RemotePort| -> Vec<(String, String)> {
        p.status()
            .get("midiPorts")
            .map(|l| {
                l.items()
                    .map(|e| {
                        (
                            e.get("port").and_then(Value::as_text).unwrap_or("").to_owned(),
                            e.get("backend").and_then(Value::as_text).unwrap_or("").to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    until(&mut a, "the devices are listed", |p| listed(p).len() == 2);
    // (listed by name, whatever the order the client gave them in)
    assert_eq!(listed(&mut a), [("Pad".into(), "remote".into()), ("Test Keys".into(), "remote".into())]);
    // a second interface sees them too (they are the server's list, by owner), and when the first goes they go
    let mut b = client(&h);
    until(&mut b, "the second client sees them", |p| listed(p).len() == 2);
    drop(a);
    until(&mut b, "they are withdrawn", |p| listed(p).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_configured_keyboard_of_the_client_drives_a_mapping_and_learning_and_keeps_the_players_rhythm() {
    let root = temp("play");
    let h = host(&root, true);
    let mut a = client(&h);
    let forward = a.midi_forward();
    forward.devices(vec!["Test Keys".into()]);
    until(&mut a, "the port is connected", |p| {
        p.status()
            .get("midiPorts")
            .is_some_and(|l| l.items().any(|e| e.get("connected").and_then(Value::as_bool) == Some(true)))
    });

    // the clock first: this machine's monotonic clock, as the forwarder keeps it
    forward.sync(HostTime::now().0);
    std::thread::sleep(Duration::from_millis(30));

    // a CC 7 of the keyboard moves the volume of the track it is mapped to
    let before = volume(a.root(), h.track);
    forward.events(&[(0, [0xB0, 7, 127], HostTime::now().0)]);
    until(&mut a, "the mapped volume moves", |p| volume(p.root(), h.track) > before + 1.0);

    // learn: the first movement of a control of this machine's keyboard is what the server learns
    let since = a.midi_activity(0).0;
    // the played instants of three notes 100 ms apart, sent together a quarter second late (a slow network)
    let t0 = HostTime::now().0;
    std::thread::sleep(Duration::from_millis(250));
    forward.events(&[(0, [0x90, 60, 100], t0), (0, [0x80, 60, 0], t0 + ms(100)), (0, [0x90, 64, 100], t0 + ms(200))]);
    until(&mut a, "the activity shows the notes", |p| p.midi_activity(since).1.len() >= 3);
    let (_, acts) = a.midi_activity(since);
    assert!(acts.iter().all(|x| &*x.port == "Keys"), "they came by the configured port: {acts:?}");
    let t: Vec<u64> = acts.iter().map(|x| x.time.0).collect();
    let (d1, d2) = (t[1] - t[0], t[2] - t[1]);
    let near = |d: u64| (d as i64 - ms(100) as i64).abs() < ms(8) as i64;
    assert!(near(d1) && near(d2), "the spacing is the player's (100 ms), not the network's: {d1} {d2}");
    assert!(t[2] <= HostTime::now().0, "never in the future");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_device_that_is_not_configured_is_listed_and_plays_nothing() {
    let root = temp("unconfigured");
    let h = host(&root, false);
    let mut a = client(&h);
    let forward = a.midi_forward();
    forward.devices(vec!["Test Keys".into()]);
    until(&mut a, "listed", |p| p.status().get("midiPorts").is_some_and(|l| l.len() == 1));
    let since = a.midi_activity(0).0;
    forward.events(&[(0, [0x90, 60, 100], HostTime::now().0)]);
    for _ in 0..30 {
        a.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(a.midi_activity(since).1.is_empty(), "nothing is taken from a device the user has not configured");
    let _ = std::fs::remove_dir_all(&root);
}
