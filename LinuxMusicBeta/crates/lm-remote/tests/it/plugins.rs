//! The plugin list over the network: the client has the server's list from the connection (it is what the explorers
//! list), and hears of plugins found while the core runs (a scan of third-party plugins), with their schemas, so that
//! the project's nodes of those plugins read on the client too

use crate::common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::TestCore;
use lm_port::{CorePort, PluginInfo};
use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Scale};

fn third_party() -> (PluginInfo, NodeSchema) {
    let id = "clap-0123456789abcdef";
    let type_name = lm_base::intern(&lm_doc::schemas::plugin_type(id));
    let schema = NodeSchema::new(type_name, 1)
        .field(FieldSpec::new("chunk", FieldKind::Text).optional())
        .param(ParamSpec::new("cutoff", 20.0, 20000.0, 1000.0).scale(Scale::Log))
        .param(ParamSpec::new("steps", 0.0, 8.0, 2.0).scale(Scale::Stepped));
    let info = PluginInfo {
        id: Arc::from(id),
        name: Arc::from("Found (CLAP)"),
        instrument: false,
        category: Arc::from("effect"),
        third_party: true,
        latency: 0,
        sidechain: false,
        outputs: Vec::new(),
    };
    (info, schema)
}

#[test]
fn the_client_has_the_servers_plugins_and_hears_of_the_ones_found_later() {
    let path = std::env::temp_dir().join(format!("lmr-plugins-{}.sock", std::process::id()));
    let mut cfg = ServerConfig::new("test");
    cfg.socket = Some(path.clone());
    let mut core = TestCore::new(3);
    let mut server = Server::start(cfg).expect("server");
    let schemas = Arc::new(lm_port_fake::demo::registry().expect("registry"));
    let mut connecting = RemotePort::start(ClientConfig::new(Endpoint::Unix(path), schemas));
    let mut client = loop {
        core.pump();
        server.pump(&mut core);
        if let Some(r) = connecting.poll() {
            break r.expect("connect");
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let mut step = |core: &mut TestCore, client: &mut RemotePort| {
        core.pump();
        server.pump(core);
        client.pump();
        std::thread::sleep(Duration::from_millis(2));
    };

    // at connection: the server's list, and a plugin's schema
    assert_eq!(client.plugins(), core.plugins());
    assert!(!client.plugins().is_empty());
    assert!(client.plugin_schema(&client.plugins()[0].id).is_some());

    // a scan finds a third-party plugin: the client hears of it, with its schema and its parameters' laws
    let (info, schema) = third_party();
    let id = info.id.clone();
    core.extra.push((info, schema));
    core.revision += 1;
    let end = Instant::now() + Duration::from_secs(10);
    while !client.plugins().iter().any(|p| p.id == id) {
        assert!(Instant::now() < end, "the client never heard of the new plugin");
        step(&mut core, &mut client);
    }
    let listed = client.plugins().into_iter().find(|p| p.id == id).unwrap();
    assert!(listed.third_party && !listed.instrument);
    let got = client.plugin_schema(&id).expect("its schema reached the client");
    assert_eq!(got.params.len(), 2);
    assert_eq!(got.params[0].key, "cutoff");
    assert!(matches!(got.params[0].scale, Scale::Log) && matches!(got.params[1].scale, Scale::Stepped));
    assert!((got.params[0].max - 20000.0).abs() < 1e-9);

    // and a new connection has it from its first snapshot
    let again = RemotePort::start(ClientConfig::new(
        Endpoint::Unix(std::env::temp_dir().join(format!("lmr-plugins-{}.sock", std::process::id()))),
        Arc::new(lm_port_fake::demo::registry().expect("registry")),
    ));
    let mut connecting = again;
    let second = loop {
        core.pump();
        server.pump(&mut core);
        if let Some(r) = connecting.poll() {
            break r.expect("connect again");
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(second.plugins().iter().any(|p| p.id == id));
    assert!(second.plugin_schema(&id).is_some());
}
