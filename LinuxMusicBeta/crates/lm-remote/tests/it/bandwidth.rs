//! What the protocol costs in bytes (I-20.8): a 64-track project at the 60 Hz the interface asks for, idle and playing.
//! Printed for docs/remoto-auditoria.md, and bounded so that a regression shows.

use crate::common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TestCore;
use lm_port::{ActionId, CorePort, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig, Traffic};

fn run_for(core: &mut TestCore, server: &mut Server, client: &mut RemotePort, d: Duration) -> Traffic {
    let before = client.traffic();
    let end = Instant::now() + d;
    while Instant::now() < end {
        core.pump();
        server.pump(core);
        client.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    let after = client.traffic();
    Traffic {
        snapshots: after.snapshots - before.snapshots,
        messages: after.messages - before.messages,
        peaks: after.peaks - before.peaks,
        telemetry: after.telemetry - before.telemetry,
        displays: after.displays - before.displays,
        downloads: after.downloads - before.downloads,
    }
}

#[test]
fn an_idle_project_costs_almost_nothing_and_a_playing_one_a_known_amount() {
    let socket: PathBuf = std::env::temp_dir().join(format!("lmr-bw-{}", std::process::id()));
    let mut cfg = ServerConfig::new("bandwidth");
    cfg.socket = Some(socket.clone());
    let mut server = Server::start(cfg).unwrap();
    let mut core = TestCore::new(64);
    let mut c = ClientConfig::new(Endpoint::Unix(socket), Arc::new(lm_port_fake::demo::registry().unwrap()));
    c.telemetry_hz = 60.0;
    let mut connecting = RemotePort::start(c);
    let mut client = loop {
        core.pump();
        server.pump(&mut core);
        if let Some(r) = connecting.poll() {
            break r.unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    // settle the first frames, then three seconds with a card whose inputs move (the fake's), then three with nothing
    // moving at all (an idle project on a quiet card)
    run_for(&mut core, &mut server, &mut client, Duration::from_millis(500));
    let moving = run_for(&mut core, &mut server, &mut client, Duration::from_secs(3));
    let mut quiet = core.telemetry().clone();
    quiet.inputs = vec![0.0; 8];
    core.frozen = Some(quiet);
    run_for(&mut core, &mut server, &mut client, Duration::from_millis(300));
    let idle = run_for(&mut core, &mut server, &mut client, Duration::from_secs(3));
    core.frozen = None;
    let _ = client.run_action(ActionId::from("transport.play"), Value::NULL);
    run_for(&mut core, &mut server, &mut client, Duration::from_millis(300));
    let playing = run_for(&mut core, &mut server, &mut client, Duration::from_secs(3));
    eprintln!(
        "64 tracks, 60 Hz asked: inputs moving {} B/s, idle {} B/s of telemetry ({} B/s all), playing {} B/s of telemetry ({} B/s all)",
        moving.telemetry / 3,
        idle.telemetry / 3,
        idle.total() / 3,
        playing.telemetry / 3,
        playing.total() / 3
    );
    assert!(idle.total() / 3 < 3_000, "an idle project sent {} B/s", idle.total() / 3);
    assert!(playing.telemetry / 3 < 200_000, "playing sent {} B/s of telemetry", playing.telemetry / 3);
}
