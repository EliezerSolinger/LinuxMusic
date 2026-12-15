//! A client never disturbs the server: the audio of a session served to clients that stall, flood and come and go is
//! bit for bit the audio of the same session with nobody connected, and the server's pump on the session's main
//! thread keeps to its time budget whatever the clients do.

use std::io::Write;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lm_base::{Cancel, Label, Progress};
use lm_port::CorePort;
use lm_remote::{Role, Server, ServerConfig, wire};
use lm_session::export::{ExportTarget, export};
use lm_session::{LocalPort, Session, SessionConfig};
use lm_state::{NodeId, ROOT, Value};

fn temp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("lmr-iso-{name}-{}-{}", std::process::id(), lm_io::new_uuid()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A session with a short song: a TripleOscillator playing a chord, and its export job
fn song(dir: &std::path::Path) -> (Session, lm_session::export::ExportJob) {
    let mut s = Session::new(SessionConfig::headless(dir.join("untitled")).unwrap()).unwrap();
    s.create(dir.join("song")).unwrap();
    let n = s.document().root().get("tracks").map_or(0, Value::len);
    let mut track: Option<NodeId> = None;
    s.document_mut()
        .transact(Label::new("test.track"), |e| {
            let instrument = Value::object([
                ("plugin", Value::text("tripleoscillator")),
                ("version", Value::int(2)),
                ("state", Value::empty_object()),
            ]);
            let t = Value::object([("name", Value::text("Synth")), ("instrument", instrument)]);
            track = Some(e.insert(ROOT, "tracks", n, t)?);
            Ok(())
        })
        .unwrap();
    let track = track.unwrap();
    s.document_mut()
        .transact(Label::new("test.item"), |e| {
            let item =
                Value::object([("kind", Value::text("midi")), ("start", Value::int(0)), ("length", Value::int(1920))]);
            let it = e.insert(track, "items", 0, item)?;
            for (key, start, length) in [(60, 0, 960), (64, 480, 960), (67, 960, 960), (48, 0, 1920)] {
                e.add_note(
                    it,
                    Value::object([
                        ("key", Value::int(key)),
                        ("start", Value::int(start)),
                        ("length", Value::int(length)),
                        ("velocity", Value::real(0.8)?),
                    ]),
                )?;
            }
            Ok(())
        })
        .unwrap();
    assert!(s.settle(Duration::from_secs(30)), "the session settles");
    let job = s.export_job();
    (s, job)
}

fn hello(token: &str) -> Vec<u8> {
    let v = Value::object([
        ("t", Value::text("hello")),
        ("protocol", Value::int(lm_remote::PROTOCOL)),
        ("program", Value::text(lm_remote::PROGRAM)),
        ("mode", Value::text("gui")),
        ("token", Value::text(token)),
        ("name", Value::text("hostile")),
    ]);
    wire::json(&v).unwrap()
}

fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = (payload.len() as u32).to_le_bytes().to_vec();
    v.push(kind);
    v.extend_from_slice(payload);
    v
}

fn json_frame(v: &Value) -> Vec<u8> {
    frame(wire::KIND_JSON, &wire::json(v).unwrap())
}

/// Every misbehaviour at once, from threads that stop when `stop` is set
fn hostile_clients(
    addr: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    sent: Arc<AtomicU64>,
) -> Vec<std::thread::JoinHandle<()>> {
    let mut threads = Vec::new();
    // 1. stalls: asks for everything and never reads a byte
    for _ in 0..3 {
        let stop = stop.clone();
        threads.push(std::thread::spawn(move || {
            let Ok(mut s) = TcpStream::connect(addr) else { return };
            let _ = s.write_all(&frame(wire::KIND_JSON, &hello("T")));
            let _ = s.write_all(&json_frame(&Value::object([
                ("t", Value::text("telemetry")),
                ("hz", Value::real(60.0).unwrap()),
            ])));
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }));
    }
    // 2. floods: valid requests as fast as the socket takes them (pings, parameter writes, loading watches,
    // actions), then garbage and frames of the largest size
    for k in 0..3u64 {
        let (stop, sent) = (stop.clone(), sent.clone());
        threads.push(std::thread::spawn(move || {
            // the server cuts a client that does not read its answers: this one comes back
            while !stop.load(Ordering::Relaxed) {
                let Ok(mut s) = TcpStream::connect(addr) else { continue };
                // a write that cannot go (the server is not reading: backpressure) gives up, so the thread can stop
                let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
                let _ = s.write_all(&frame(wire::KIND_JSON, &hello("T")));
                let ping = json_frame(&Value::object([("t", Value::text("ping")), ("id", Value::int(1))]));
                let act = json_frame(&Value::object([
                    ("t", Value::text("run_action")),
                    ("id", Value::int(2)),
                    ("action", Value::text("transport.stop")),
                    ("params", Value::NULL),
                ]));
                let junk = frame(wire::KIND_JSON, b"{not json");
                let big = frame(wire::KIND_UPLOAD, &vec![0u8; 8 << 20]);
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let f = match (n + k) % 50 {
                        0 => &junk,
                        1 => &big,
                        x if x % 2 == 0 => &ping,
                        _ => &act,
                    };
                    if s.write_all(f).is_err() {
                        break;
                    }
                    n += 1;
                    sent.fetch_add(1, Ordering::Relaxed);
                }
            }
        }));
    }
    // 3. comes and goes: connects, sends half a frame, leaves
    {
        let stop = stop.clone();
        threads.push(std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if let Ok(mut s) = TcpStream::connect(addr) {
                    let _ = s.write_all(&frame(wire::KIND_JSON, &hello("T"))[..9]);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }));
    }
    threads
}

/// The song rendered in ONE session: once with nobody connected, then twice while the hostile clients do their worst.
/// (Two sessions are not the comparison: node numbers come from a counter of the process and seed the voices.) Returns
/// the renders, the slowest `Server::pump` and how many hostile messages were sent
fn render_alone_then_served(dir: &std::path::Path) -> (Vec<Vec<u8>>, Duration, u64) {
    let (session, job) = song(dir);
    let mut port = LocalPort::new(session);
    let mut cfg = ServerConfig::new("iso");
    cfg.tcp = Some("127.0.0.1:0".parse().unwrap());
    cfg.tokens = vec![("T".into(), Role::Admin)];
    cfg.uploads = dir.join("uploads");
    let mut server = Server::start(cfg).unwrap();
    let addr = server.tcp_addr().unwrap();
    let mut worst = Duration::ZERO;
    // the session's main thread: the port's pump and the server's, every 10 ms, as `lm-headless serve` does
    let mut pumps = |port: &mut LocalPort, server: &mut Server, worst: &mut Duration| {
        port.pump();
        let t = Instant::now();
        server.pump(port);
        *worst = (*worst).max(t.elapsed());
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut render = |port: &mut LocalPort, server: &mut Server, worst: &mut Duration, name: String| {
        let out = dir.join(name);
        let (job, target) = (job.clone(), out.clone());
        let t = std::thread::spawn(move || {
            export(job, &ExportTarget::wav(target), &Cancel::new(), &Progress::new()).expect("export");
        });
        let end = Instant::now() + Duration::from_secs(900);
        while !t.is_finished() && Instant::now() < end {
            pumps(port, server, worst);
        }
        t.join().unwrap();
        std::fs::read(&out).unwrap()
    };
    let mut files = vec![render(&mut port, &mut server, &mut worst, "alone.wav".into())];
    // the clients get going, then the same render twice
    let stop = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(AtomicU64::new(0));
    let threads = hostile_clients(addr, stop.clone(), sent.clone());
    let ramp = Instant::now() + Duration::from_millis(500);
    while Instant::now() < ramp {
        pumps(&mut port, &mut server, &mut worst);
    }
    for i in 0..2 {
        files.push(render(&mut port, &mut server, &mut worst, format!("served-{i}.wav")));
    }
    stop.store(true, Ordering::Relaxed);
    for t in threads {
        let _ = t.join();
    }
    (files, worst, sent.load(Ordering::Relaxed))
}

#[test]
fn clients_that_stall_flood_and_leave_do_not_change_a_sample() {
    let dir = temp("audio");
    let (files, worst_pump, sent) = render_alone_then_served(&dir);
    eprintln!("hostile messages sent: {sent}; the server's slowest pump: {worst_pump:?}");
    assert!(sent > 1000, "the clients really flooded: {sent}");
    assert!(files[0].len() > 1000, "the song sounds");
    for (i, r) in files.iter().enumerate().skip(1) {
        assert!(*r == files[0], "render {i} is bit for bit the render with nobody connected");
    }
    // the pump's budget is 4 ms of requests; the rest of a pump is the session's own state going out. Even with a
    // flood it stays far from a stall of the main thread
    assert!(worst_pump < Duration::from_millis(100), "the server's pump took {worst_pump:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
