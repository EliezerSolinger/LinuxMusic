//! Track freeze through the RemotePort (docs/congelar-faixas.md 8): the client only sends the action and shows the
//! operation's progress and the document it mirrors; the render, the file and the one transaction are the server's.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use lm_base::Label;
use lm_port::{CorePort, EditOp, Finished, NodeId, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};
use lm_session::{LocalPort, Session, SessionConfig};
use lm_state::ROOT;

fn socket() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!("lmf-{}-{}.sock", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

struct Rig {
    server_port: LocalPort,
    server: Server,
    client: RemotePort,
    done: Vec<Finished>,
    _dir: PathBuf,
}

impl Rig {
    fn step(&mut self) {
        self.server_port.pump();
        self.server.pump(&mut self.server_port);
        self.client.pump();
        self.done.extend(self.client.finished().into_iter().map(|(_, f)| f));
    }

    fn until(&mut self, what: &str, mut ok: impl FnMut(&mut Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !ok(self) {
            assert!(Instant::now() < end, "timed out: {what}");
            self.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn rig(name: &str) -> (Rig, NodeId) {
    let dir = std::env::temp_dir().join(format!("lm-remote-freeze-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = Session::new(SessionConfig::headless(dir.join("untitled")).expect("config")).expect("session");
    session.create(dir.join("song")).expect("project");
    let mut track = None;
    session
        .document_mut()
        .transact(Label::new("test"), |e| {
            let inst = Value::object([
                ("plugin", Value::text("tripleoscillator")),
                ("version", Value::int(2)),
                ("state", Value::empty_object()),
            ]);
            let t =
                e.insert(ROOT, "tracks", 0, Value::object([("name", Value::text("Baixo")), ("instrument", inst)]))?;
            let it = e.insert(
                t,
                "items",
                0,
                Value::object([("kind", Value::text("midi")), ("start", Value::int(0)), ("length", Value::int(1920))]),
            )?;
            for (k, s) in [(48, 0), (55, 960)] {
                e.add_note(
                    it,
                    Value::object([
                        ("key", Value::int(k)),
                        ("start", Value::int(s)),
                        ("length", Value::int(900)),
                        ("velocity", Value::real(0.8)?),
                    ]),
                )?;
            }
            track = Some(t);
            Ok(())
        })
        .expect("track");
    assert!(session.settle(Duration::from_secs(30)));
    let mut server_port = LocalPort::new(session);
    let path = socket();
    let mut cfg = ServerConfig::new("freeze");
    cfg.socket = Some(path.clone());
    let mut server = Server::start(cfg).expect("server");
    let schemas = Arc::new(lm_session::internal_plugins().unwrap().project_schemas().unwrap());
    let mut connecting = RemotePort::start(ClientConfig::new(Endpoint::Unix(path), schemas));
    let client = loop {
        server_port.pump();
        server.pump(&mut server_port);
        if let Some(r) = connecting.poll() {
            break r.expect("connect");
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    (Rig { server_port, server, client, done: Vec::new(), _dir: dir }, track.expect("track"))
}

fn frozen(c: &dyn CorePort, t: NodeId) -> Option<bool> {
    c.find(t)
        .and_then(|n| n.get("freeze").cloned())
        .filter(|f| !f.is_null())
        .and_then(|f| f.get("on").and_then(Value::as_bool))
}

#[test]
fn the_client_freezes_and_unfreezes_a_track_on_the_server() {
    let (mut r, t) = rig("act");
    assert_eq!(frozen(&r.client, t), None);
    let params = Value::object([("track", Value::text(t.to_string()))]);
    let _ = r.client.run_action("track.freeze".into(), params.clone());
    // the operation is on the client's activity (progress and cancel come from the server), then the document
    // changes by the one transaction
    let mut saw_activity = false;
    r.until("the freeze shows on the client", |r| {
        saw_activity |= r.client.activity().iter().any(|o| o.cancellable);
        frozen(&r.client, t) == Some(true)
    });
    assert!(saw_activity, "the client saw the operation, with its cancel");
    // the server's tree is the client's
    assert_eq!(frozen(&r.server_port, t), Some(true));
    assert!(r.client.find(t).unwrap().get("freeze").and_then(|f| f.get("render")).is_some());
    // an edit of the frozen track from the client is refused by the server's rule
    let item = r.client.find(t).unwrap().get("items").and_then(|l| l.at(0)).and_then(|i| i.get("id").cloned()).unwrap();
    let item = NodeId::parse(item.as_text().unwrap()).unwrap();
    r.done.clear();
    let _ = r.client.apply(Label::new("edit"), vec![EditOp::set(item, &["start"], Value::int(960))]);
    r.until("the refusal", |r| !r.done.is_empty());
    assert!(
        r.done.iter().any(|f| matches!(f, Finished::Applied(Err(e)) if e.key() == "doc.track.frozen")),
        "{:?}",
        r.done
    );
    let _ = r.client.run_action("track.unfreeze".into(), params);
    r.until("the unfreeze", |r| frozen(&r.client, t) == Some(false));
    // the render stays with the track (off), for a quick freeze again
    assert!(r.client.find(t).unwrap().get("freeze").and_then(|f| f.get("render")).is_some());
}
