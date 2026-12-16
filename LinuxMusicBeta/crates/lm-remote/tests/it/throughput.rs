//! How fast the bulk transfers go over the machine's own Unix socket (the always-remote local case), for the decision
//! on a same-machine fast path (docs/remoto-auditoria.md). Printed; bounded loosely so that a collapse shows.

use crate::common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TestCore;
use lm_port::{CorePort, Finished, PathStep, Pending, Value};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lmr-thr-{name}-{}", std::process::id()))
}

#[test]
fn bulk_transfers_over_the_local_socket_are_fast_enough_to_need_no_second_path() {
    let socket = temp("sock");
    let projects = temp("projects");
    std::fs::create_dir_all(projects.join("song/exports")).unwrap();
    let mut cfg = ServerConfig::new("throughput");
    cfg.socket = Some(socket.clone());
    cfg.uploads = temp("uploads");
    let mut server = Server::start(cfg).unwrap();
    let mut core = TestCore::new(2);
    let p = core.set_preference(vec![PathStep::key("projectsFolder")], Value::text(projects.display().to_string()));
    assert!(matches!(p, Pending::Ready(Ok(()))));
    let mut c = ClientConfig::new(Endpoint::Unix(socket), Arc::new(lm_port_fake::demo::registry().unwrap()));
    c.telemetry_hz = 0.0;
    let mut connecting = RemotePort::start(c);
    let mut client = loop {
        core.pump();
        server.pump(&mut core);
        if let Some(r) = connecting.poll() {
            break r.unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let mb = 192usize;
    let bytes: Vec<u8> = (0..mb << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let file = projects.join("song/exports/big.wav");
    std::fs::write(&file, &bytes).unwrap();
    let mut wait = |client: &mut RemotePort, core: &mut TestCore, server: &mut Server, id: u64| {
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            core.pump();
            server.pump(core);
            client.pump();
            if let Some(i) = client.finished().iter().position(|(r, _)| *r == id) {
                let _ = i;
                return;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_micros(200));
        }
    };
    // the download: hash and send, write and check
    let to = temp("saved.wav");
    let t = Instant::now();
    let Pending::Waiting(id) = client.download(&file.display().to_string(), to.clone()) else { panic!() };
    let mut done = false;
    let end = Instant::now() + Duration::from_secs(120);
    while !done {
        core.pump();
        server.pump(&mut core);
        client.pump();
        done = client.finished().iter().any(|(r, f)| *r == id && matches!(f, Finished::Done(Ok(_))));
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_micros(200));
    }
    let down = t.elapsed();
    assert_eq!(std::fs::metadata(&to).unwrap().len(), bytes.len() as u64);
    // the upload (hash, send, check, name)
    let t = Instant::now();
    let Pending::Waiting(id) = client.import(to.clone()) else { panic!() };
    wait(&mut client, &mut core, &mut server, id);
    let up = t.elapsed();
    let rate = |d: Duration| mb as f64 / d.as_secs_f64();
    eprintln!(
        "{mb} MiB over the Unix socket: download {:.0} MiB/s ({down:?}), upload {:.0} MiB/s ({up:?})",
        rate(down),
        rate(up)
    );
    assert!(rate(down) > 40.0 && rate(up) > 40.0);
    let _ = std::fs::remove_file(&to);
    let _ = std::fs::remove_dir_all(&projects);
}
