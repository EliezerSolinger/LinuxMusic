//! Memory stays bounded: clients that come and go, minutes of telemetry, transfers over and over, watches that are
//! opened and forgotten. Two measures: the sizes of the collections the port and the server hold (exact), and the
//! resident memory of the process (the workspace has no counting allocator: it would need `unsafe`, see
//! lm-state's notes_10k). After the warm-up neither grows with the iterations, and nothing of a closed client is
//! left in the server.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TestCore;
use lm_port::{CorePort, Finished, NodeId, PathStep, Pending, Target, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};

/// The resident memory of this process, in bytes (`/proc/self/status`, or `ps` elsewhere)
fn live() -> isize {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(kb) = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))
    {
        return kb.trim().trim_end_matches("kB").trim().parse::<isize>().expect("kB") * 1024;
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse::<isize>().expect("kB") * 1024
}

/// The threads of this process (a thread left behind by a closed client is a leak)
fn threads() -> usize {
    if let Ok(d) = std::fs::read_dir("/proc/self/task") {
        return d.count();
    }
    let out =
        std::process::Command::new("ps").args(["-M", "-p", &std::process::id().to_string()]).output().expect("ps");
    String::from_utf8_lossy(&out.stdout).lines().count().saturating_sub(1)
}

/// The tests measure the process's memory, so they run one at a time
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lmr-leak-{name}-{}", std::process::id()))
}

fn schemas() -> Arc<lm_state::SchemaRegistry> {
    Arc::new(lm_port_fake::demo::registry().unwrap())
}

struct World {
    core: TestCore,
    server: Server,
    socket: PathBuf,
    projects: PathBuf,
}

impl World {
    fn pump(&mut self) {
        self.core.pump();
        self.server.pump(&mut self.core);
    }

    fn connect(&mut self, hz: f64) -> RemotePort {
        let mut c = ClientConfig::new(Endpoint::Unix(self.socket.clone()), schemas());
        c.telemetry_hz = hz;
        let mut connecting = RemotePort::start(c);
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            self.pump();
            if let Some(r) = connecting.poll() {
                return r.expect("connect");
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_micros(500));
        }
    }

    /// Until `done` says so, with both ends pumped
    fn until(&mut self, client: &mut RemotePort, mut done: impl FnMut(&mut RemotePort) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            self.pump();
            client.pump();
            if done(client) {
                return;
            }
            assert!(Instant::now() < end, "timed out");
            std::thread::sleep(Duration::from_micros(300));
        }
    }
}

#[test]
fn clients_telemetry_and_transfers_leave_nothing_behind() {
    let _one_at_a_time = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let socket = temp("sock");
    let projects = temp("projects");
    std::fs::create_dir_all(projects.join("song/exports")).unwrap();
    let file = projects.join("song/exports/mix.wav");
    std::fs::write(&file, vec![7u8; 300_000]).unwrap();
    let up = temp("up.mid");
    std::fs::write(&up, vec![1u8; 20_000]).unwrap();
    let mut cfg = ServerConfig::new("leaks");
    cfg.socket = Some(socket.clone());
    cfg.uploads = temp("uploads");
    let server = Server::start(cfg).unwrap();
    let mut core = TestCore::new(8);
    let p = core.set_preference(vec![PathStep::key("projectsFolder")], Value::text(projects.display().to_string()));
    assert!(matches!(p, Pending::Ready(Ok(()))));
    let mut w = World { core, server, socket, projects };

    let round = |w: &mut World, n: u32| {
        // a client comes, takes telemetry for a while, imports, downloads, and leaves
        let mut c = w.connect(60.0);
        for _ in 0..20 {
            w.pump();
            c.pump();
            std::thread::sleep(Duration::from_millis(1));
        }
        let Pending::Waiting(id) = c.import(up.clone()) else { panic!() };
        w.until(&mut c, |c| c.finished().iter().any(|(i, f)| *i == id && matches!(f, Finished::Imported(Ok(_)))));
        let to = temp(&format!("down-{n}"));
        let Pending::Waiting(id) = c.download(&file.display().to_string(), to.clone()) else { panic!() };
        w.until(&mut c, |c| c.finished().iter().any(|(i, f)| *i == id && matches!(f, Finished::Done(Ok(_)))));
        assert_eq!(std::fs::metadata(&to).unwrap().len(), 300_000);
        let _ = std::fs::remove_file(&to);
        drop(c);
        // the server forgets the closed client
        let end = Instant::now() + Duration::from_secs(10);
        while w.server.connections() > 0 {
            w.pump();
            assert!(Instant::now() < end, "a closed client is still held: {}", w.server.connections());
            std::thread::sleep(Duration::from_millis(1));
        }
    };

    // warm-up: the caches that fill once (interned keys, thread-local buffers, the uploads folder)
    for n in 0..10 {
        round(&mut w, n);
    }
    let base = live();
    for n in 10..110 {
        round(&mut w, n);
        if n % 20 == 0 {
            eprintln!("round {n}: resident {} KiB, {} threads", live() >> 10, threads());
        }
    }
    let grown = live() - base;
    eprintln!("100 clients later the live bytes grew by {grown}");
    assert!(grown < 4 << 20, "100 clients of connect, telemetry, import, download and leave left {grown} bytes");

    // one client for a long time: two simulated minutes of telemetry at 60 Hz, with the project changing
    let mut c = w.connect(60.0);
    for _ in 0..200 {
        w.pump();
        c.pump();
    }
    let base = live();
    let mut frames = 0u64;
    for i in 0..7200u64 {
        w.pump();
        c.pump();
        frames += 1;
        if i % 600 == 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let grown = live() - base;
    eprintln!("{frames} pumps of one client later the live bytes grew by {grown}");
    assert!(grown < 2 << 20, "a long session grew by {grown} bytes");
    let _ = std::fs::remove_dir_all(&w.projects);
    let _ = std::fs::remove_file(&up);
}

/// Watches the interface opened and stopped reading (a window closed, a clip scrolled away) are taken off, on both
/// ends: neither the port nor the server keeps them
#[test]
fn watches_nobody_reads_any_more_are_dropped_on_both_ends() {
    let _one_at_a_time = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let socket = temp("sock-watch");
    let mut cfg = ServerConfig::new("watches");
    cfg.socket = Some(socket.clone());
    let server = Server::start(cfg).unwrap();
    let mut w = World { core: TestCore::new(4), server, socket, projects: temp("projects-watch") };
    let mut c = ClientConfig::new(Endpoint::Unix(w.socket.clone()), schemas());
    c.telemetry_hz = 0.0;
    c.idle_watch = Duration::from_millis(150);
    let mut connecting = RemotePort::start(c);
    let mut client = loop {
        w.pump();
        if let Some(r) = connecting.poll() {
            break r.unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    // many watches asked, as a long session of opening and closing windows does
    for n in 0..300u64 {
        let node = NodeId { kind: b't', number: n % 200 + 1 };
        client.loading(&Target::Node(node));
        client.display(node);
    }
    for _ in 0..20 {
        w.pump();
        client.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    let held = client.held();
    assert!(held.loadings >= 100 && held.displays >= 100, "{held:?}");
    // nobody reads them any more
    let end = Instant::now() + Duration::from_secs(10);
    while client.held().loadings > 0 || client.held().displays > 0 {
        w.pump();
        client.pump();
        assert!(Instant::now() < end, "the idle watches were kept: {:?}", client.held());
        std::thread::sleep(Duration::from_millis(5));
    }
    // and the connection is as it was: the same read asks again
    client.loading(&Target::Node(NodeId { kind: b't', number: 1 }));
    client.pump();
    assert_eq!(client.held().loadings, 1);
    let _ = client.finished();
}

/// The memory cache of peak blocks is bounded
#[test]
fn the_peaks_in_memory_are_bounded() {
    let _one_at_a_time = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let socket = temp("sock-peaks");
    let mut cfg = ServerConfig::new("peaks");
    cfg.socket = Some(socket.clone());
    let server = Server::start(cfg).unwrap();
    let mut w = World { core: TestCore::new(2), server, socket, projects: temp("projects-peaks") };
    let mut client = w.connect(0.0);
    for n in 0..400u64 {
        let res = lm_port::Resource::of_content("audio", format!("clip {n}").as_bytes()).unwrap();
        // a 1 MiB block of pairs each (the biggest the interface asks for)
        if let Pending::Waiting(id) = client.peaks(&res, 3, 0, 262_144) {
            w.until(&mut client, |c| c.finished().iter().any(|(i, f)| *i == id && matches!(f, Finished::Peaks(_))));
        }
    }
    let held = client.held();
    assert!(held.peaks_bytes <= 48 << 20, "{held:?}");
    assert!(held.peaks < 400, "{held:?}");
}
