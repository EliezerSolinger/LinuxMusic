//! The machine's server as a process of its own (the program's window always talks to one): started when absent, found
//! again when running, alive after a client that vanishes, stopped by `app.shutdown`. The window's own launch code
//! (`lm-gui-app/src/server.rs`) is the code under test, run against the real `lm-headless` binary.

#![cfg(unix)]

#[path = "../../lm-gui-app/src/server.rs"]
#[allow(dead_code)]
mod server;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lm_port::{CorePort, Finished, Pending, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort};

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lmh-daemon-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn connect(socket: &std::path::Path) -> RemotePort {
    let schemas = Arc::new(lm_session::internal_plugins().unwrap().project_schemas().unwrap());
    RemotePort::connect(ClientConfig::new(Endpoint::Unix(socket.to_path_buf()), schemas)).expect("connect")
}

fn wait_gone(socket: &std::path::Path) {
    let end = Instant::now() + Duration::from_secs(30);
    while server::alive(socket) {
        assert!(Instant::now() < end, "the server did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_server_starts_is_found_again_survives_a_client_and_stops_when_asked() {
    let root = temp("root");
    // the daemon reads the machine's preferences and data folder: a folder of its own for each
    let socket = root.join("s.sock");
    let log = root.join("logs/server.log");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_lm-headless"));
    assert!(!server::alive(&socket));

    let found = server::ensure_with_env(
        &program,
        &socket,
        None,
        &log,
        &[("LINUXMUSIC_DATA", root.join("data")), ("LINUXMUSIC_CONFIG", root.join("config"))],
    )
    .expect("the server starts");
    let server::Found::Started(took) = found else { panic!("it was not running") };
    eprintln!("the server started in {} ms", took.as_millis());
    assert!(server::alive(&socket));

    // a second start finds it
    let again = server::ensure_with_env(&program, &socket, None, &log, &[]).expect("found");
    assert_eq!(again, server::Found::Reused);

    // a client connects, makes the server play, and vanishes without a goodbye
    let mut first = connect(&socket);
    let p = first.run_action("transport.play".into(), Value::NULL);
    if let Pending::Waiting(id) = p {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            first.pump();
            if first.finished().iter().any(|(i, f)| *i == id && matches!(f, Finished::Done(_))) {
                break;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    drop(first);
    assert!(server::alive(&socket), "the server outlives its client");

    // a new client finds the transport as the first left it
    let mut second = connect(&socket);
    let end = Instant::now() + Duration::from_secs(10);
    while !second.telemetry().position.playing {
        second.pump();
        assert!(Instant::now() < end, "the second client does not see the server playing");
        std::thread::sleep(Duration::from_millis(5));
    }

    // an admin stops it
    let p = second.run_action("app.shutdown".into(), Value::NULL);
    if let Pending::Waiting(id) = p {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            second.pump();
            if second.finished().iter().any(|(i, _)| *i == id) {
                break;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    wait_gone(&socket);
    let _ = std::fs::remove_dir_all(&root);
}

/// The window stays connected: a client that behaves as the interface does (telemetry at 30 Hz, watches, the browser, the
/// devices) is still connected after seconds, and a lost connection is retried, never fatal
#[test]
fn a_connected_window_stays_connected_and_a_lost_link_is_retried() {
    let root = temp("stay");
    let socket = root.join("s.sock");
    let log = root.join("logs/server.log");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_lm-headless"));
    let env = [("LINUXMUSIC_DATA", root.join("data")), ("LINUXMUSIC_CONFIG", root.join("config"))];
    server::ensure_with_env(&program, &socket, None, &log, &env).expect("the server starts");
    let schemas = Arc::new(lm_session::internal_plugins().unwrap().project_schemas().unwrap());
    let mut cfg = ClientConfig::new(Endpoint::Unix(socket.clone()), schemas);
    cfg.telemetry_hz = 30.0;
    let mut client = RemotePort::connect(cfg).expect("connect");
    let begin = Instant::now();
    let mut asked = false;
    while begin.elapsed() < Duration::from_secs(8) {
        client.pump();
        let _ = client.finished();
        if !asked && begin.elapsed() > Duration::from_millis(300) {
            asked = true;
            let _ = client.devices();
            let _ = client.browse(lm_port::BrowsePage::Samples, None, false);
            let _ = client.loading(&lm_port::Target::Project);
            let _ = client.loading(&lm_port::Target::Scan(lm_port::ScanKind::Library));
        }
        assert!(
            matches!(client.connection(), lm_remote::Connection::Connected { .. }),
            "lost the server after {:?}: {:?}\n{}",
            begin.elapsed(),
            client.connection(),
            std::fs::read_to_string(&log).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // a cut link: the window shows the notice and retries, and is back
    client.disconnect();
    let end = Instant::now() + Duration::from_secs(20);
    let mut saw_notice = false;
    loop {
        client.pump();
        saw_notice |= client.notices().iter().any(|n| n.key == "remote.link.lost");
        if saw_notice && matches!(client.connection(), lm_remote::Connection::Connected { .. }) {
            break;
        }
        assert!(Instant::now() < end, "did not come back: {:?}", client.connection());
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = client.run_action("app.shutdown".into(), Value::NULL);
    wait_gone(&socket);
    let _ = std::fs::remove_dir_all(&root);
}

/// A server program that ends at once (an old `lm-headless`, a broken install) is an error that names the log, never a
/// connection that fails later
#[test]
fn a_server_that_ends_at_once_is_reported_with_its_log() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp("dies");
    let program = root.join("fake-lm-headless");
    std::fs::write(&program, "#!/bin/sh\necho 'serving; close the standard input to stop' >&2\nexit 3\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let socket = root.join("s.sock");
    let log = root.join("logs/server.log");
    let e = server::ensure(&program, &socket, None, &log).unwrap_err();
    assert_eq!(e.key(), "app.server.exited", "{e}");
    assert!(std::fs::read_to_string(&log).unwrap().contains("close the standard input"));
    let _ = std::fs::remove_dir_all(&root);
}

/// Replacing a server (the window does it when the version check refuses a server of another build): the one running is
/// stopped, even though it cannot be talked to as an interface, and a fresh one starts in its place
#[test]
fn a_running_server_is_stopped_as_a_tool_and_a_fresh_one_takes_its_place() {
    let root = temp("replace");
    let socket = root.join("s.sock");
    let log = root.join("logs/server.log");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_lm-headless"));
    let env = [("LINUXMUSIC_DATA", root.join("data")), ("LINUXMUSIC_CONFIG", root.join("config"))];
    let first = server::ensure_with_env(&program, &socket, None, &log, &env).expect("the server starts");
    assert!(matches!(first, server::Found::Started(_)));
    // a client that already holds the first server's session must see it end
    let mut witness = connect(&socket);
    let endpoint = Endpoint::Unix(socket.clone());
    server::stop(&endpoint, &socket).expect("stopped");
    assert!(!server::alive(&socket));
    let end = Instant::now() + Duration::from_secs(10);
    while matches!(witness.connection(), lm_remote::Connection::Connected { .. }) {
        witness.pump();
        assert!(Instant::now() < end, "the old server's client was not told");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(witness);
    // the fresh one
    let again = server::ensure_with_env(&program, &socket, None, &log, &env).expect("starts again");
    assert!(matches!(again, server::Found::Started(_)), "{again:?}");
    let mut c = connect(&socket);
    c.pump();
    assert!(matches!(c.connection(), lm_remote::Connection::Connected { .. }));
    drop(c);
    server::stop(&endpoint, &socket).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}
