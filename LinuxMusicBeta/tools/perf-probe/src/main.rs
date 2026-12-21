//! Perf probe (outside the workspace). Modes: plugins | telemetry
#![allow(clippy::print_stdout)]
use std::sync::Arc;
use std::time::Instant;

use lm_plugin::testing::{Bench, Timed, chord, test_input, test_resources};
use lm_plugin::{BuildContext, PluginKind, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use lm_sys_memtrap::{Trap, measure};

#[global_allocator]
static A: Trap = Trap;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

fn median(v: &mut Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn plugins(filter: Option<String>) {
    let descriptors = lm_session::internal_descriptors();
    let registry = Arc::new(Registry::new(&descriptors).unwrap());
    let block_ns = BLOCK as f64 / RATE as f64 * 1e9;
    println!("id|kind|build_ms|build_MB|build_maxMB|ns_block_median|ns_min|ns_max|pct_rt|onset_extra_B|steady_extra_B|status");
    for d in &descriptors {
        if let Some(f) = &filter && !d.id.contains(f.as_str()) { continue; }
        let id = d.id;
        let kind = d.kind;
        if kind == PluginKind::NoteEffect { continue; }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let state = registry.defaults(id).unwrap();
            let complete = registry.complete(id, &state).unwrap();
            let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
            let spec = ProcessSpec { sample_rate: RATE, max_block: BLOCK };
            let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
            let t0 = Instant::now();
            let (built, rep) = measure(usize::MAX, || registry.build(id, &state, &cx));
            let build_ms = t0.elapsed().as_secs_f64() * 1e3;
            let p = built.unwrap().unwrap();
            let ports = registry.ports(id, &state);
            let extras = ports.as_ref().map_or(0, |p| p.outputs.iter().filter(|p| !p.midi && &*p.key != "main").count());
            let mut bench = match kind {
                PluginKind::Instrument => {
                    let ch = ports.as_ref().map_or(2, |p| p.outputs.iter().map(|p| p.channels as usize).sum());
                    Bench::instrument(p, spec, ch, 0x5eed)
                }
                _ => if extras > 0 { Bench::effect_split(p, spec, 2, extras, 0x5eed, test_input) } else { Bench::effect(p, spec, 2, 0x5eed, test_input) },
            };
            let outs = match kind { PluginKind::Instrument => ports.as_ref().map_or(2, |p| p.outputs.iter().map(|p| p.channels as usize).sum()), _ => 2 + 2*extras };
            let events: Vec<Timed> = if kind == PluginKind::Instrument { chord(0, 1, 8, 0, None) } else { vec![] };
            // onset: first 20 blocks with notes
            let (_, onset) = measure(usize::MAX, || bench.run(20 * BLOCK, BLOCK, &events, false, &mut |_, _| {}));
            bench.run(100 * BLOCK, BLOCK, &[], false, &mut |_, _| {});
            let (_, steady) = measure(usize::MAX, || bench.run(20 * BLOCK, BLOCK, &[], false, &mut |_, _| {}));
            let harness = |blocks: usize| blocks * outs * 16; // refs Vec of the bench per block
            let mut reps = Vec::new();
            for _ in 0..7 {
                let t = Instant::now();
                bench.run(200 * BLOCK, BLOCK, &[], false, &mut |_, _| {});
                reps.push(t.elapsed().as_nanos() as f64 / 200.0);
            }
            let min = reps.iter().cloned().fold(f64::MAX, f64::min);
            let max = reps.iter().cloned().fold(0.0, f64::max);
            let med = median(&mut reps);
            (build_ms, rep.total, rep.max, med, min, max, onset.total.saturating_sub(harness(20)), steady.total.saturating_sub(harness(20)))
        }));
        match r {
            Ok((b, bt, bm, med, min, max, on, st)) => println!(
                "{id}|{kind:?}|{b:.1}|{:.2}|{:.2}|{med:.0}|{min:.0}|{max:.0}|{:.2}|{on}|{st}|ok",
                bt as f64 / 1048576.0, bm as f64 / 1048576.0, med / block_ns * 100.0),
            Err(_) => println!("{id}|{kind:?}|||||||||PANIC"),
        }
    }
}

fn telemetry() {
    use lm_port::{Position, TelemetryView};
    use lm_render::{METER_CHANNELS, Meter};
    use lm_base::HostTime;
    use std::collections::HashMap;
    println!("meters|ch|frame_bytes|encode_us_median|encode_us_min|encode_us_max|decode_us_median|MB_s_at_60Hz|MB_s_at_30Hz|MB_s_at_10Hz");
    for &n in &[1usize, 16, 64, 256, 1024, 2048] {
        for &ch in &[2u8, 8u8] {
            let mut meters = HashMap::new();
            for i in 0..n {
                let mut m = Meter { channels: ch, ..Meter::default() };
                for c in 0..METER_CHANNELS { m.peak[c] = 0.1 + (i % 7) as f32 * 0.1; m.rms[c] = 0.05; }
                meters.insert(lm_state::NodeId::new(b't', 1 + i as u64).unwrap(), m);
            }
            let t = TelemetryView {
                position: Position { samples: 12345, host_time: HostTime(1), sample_rate: 48_000, playing: true, recording: false },
                meters, inputs: vec![0.1; 2], input_devices: Vec::new(), recording: Vec::new(),
                counting_in: false, pre_roll: false, xruns: 0, xrun_marks: Vec::new(), load: 0.3, hand_won: Vec::new(),
            };
            let size = lm_remote::wire::telemetry_to(&t, None).len();
            let mut enc = Vec::new();
            let mut dec = Vec::new();
            let mut v = TelemetryView { meters: HashMap::new(), ..t.clone() };
            for _ in 0..9 {
                let t0 = Instant::now();
                let mut b = Vec::new();
                for _ in 0..200 { b = lm_remote::wire::telemetry_to(&t, None); }
                enc.push(t0.elapsed().as_secs_f64() * 1e6 / 200.0);
                let t1 = Instant::now();
                for _ in 0..200 { lm_remote::wire::telemetry_from(&b, &mut v).unwrap(); }
                dec.push(t1.elapsed().as_secs_f64() * 1e6 / 200.0);
            }
            let (mn, mx) = (enc.iter().cloned().fold(f64::MAX, f64::min), enc.iter().cloned().fold(0.0, f64::max));
            println!("{n}|{ch}|{size}|{:.1}|{mn:.1}|{mx:.1}|{:.1}|{:.3}|{:.3}|{:.3}", median(&mut enc), median(&mut dec),
                size as f64*60.0/1e6, size as f64*30.0/1e6, size as f64*10.0/1e6);
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("plugins") => plugins(a.get(2).cloned()),
        Some("telemetry") => telemetry(),
        Some("dsp") => dsp(),
        Some("remote") => remote(a.get(2).and_then(|x| x.parse().ok()).unwrap_or(8)),
        Some("clone") => frame_clone(),
        Some("idle") => idle(),
        Some("kit") => kit(a.get(2).cloned().unwrap_or("black-pearl".into())),
        Some("reopen") => reopen(a.get(2).and_then(|x| x.parse().ok()).unwrap_or(8)),
        Some("session") => session(a.get(2).and_then(|x| x.parse().ok()).unwrap_or(8)),
        _ => eprintln!("usage"),
    }
}

fn rss() -> (u64, u64) {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let g = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
    (g("VmRSS:"), g("VmHWM:"))
}

fn session(tracks: usize) {
    use lm_base::Label;
    use lm_session::{Session, SessionConfig};
    use lm_state::{PathStep, ROOT};
    let dir = std::env::temp_dir().join(format!("perf-probe-{}-{}", std::process::id(), tracks));
    std::fs::create_dir_all(&dir).unwrap();
    println!("rss_start_kB={:?}", rss());
    let t0 = Instant::now();
    let mut cfg = SessionConfig::headless(dir.join("untitled")).unwrap();
    if let Some(w) = std::env::var("PROBE_WORKERS").ok().and_then(|x| x.parse().ok()) { cfg.workers = w; }
    println!("workers={}", cfg.workers);
    let mut s = Session::new(cfg).unwrap();
    println!("Session::new ms={:.1} rss={:?}", t0.elapsed().as_secs_f64()*1e3, rss());
    let t1 = Instant::now();
    s.create(dir.join("song")).unwrap();
    println!("create ms={:.1}", t1.elapsed().as_secs_f64()*1e3);
    let t2 = Instant::now();
    for i in 0..tracks {
        let n = s.document().root().get("tracks").map_or(0, Value::len);
        let mut tid = None;
        s.document_mut().transact(Label::new("probe.track"), |e| {
            let instrument = Value::object([("plugin", Value::text("tripleoscillator")), ("version", Value::int(2)), ("state", Value::empty_object())]);
            let track = Value::object([("name", Value::text(format!("T{i}"))), ("instrument", instrument)]);
            tid = Some(e.insert(ROOT, "tracks", n, track)?);
            Ok(())
        }).unwrap();
        let track = tid.unwrap();
        s.document_mut().transact(Label::new("probe.item"), |e| {
            let item = Value::object([("kind", Value::text("midi")), ("start", Value::int(0)), ("length", Value::int(3840))]);
            let it = e.insert(track, "items", 0, item)?;
            for (key, start, length) in [(60i64, 0i64, 960i64), (64, 480, 960), (67, 960, 960), (48, 0, 1920)] {
                let note = Value::object([("key", Value::int(key)), ("start", Value::int(start)), ("length", Value::int(length)), ("velocity", Value::real(0.8)?)]);
                e.add_note(it, note)?;
            }
            Ok(())
        }).unwrap();
        let _ = PathStep::key("x");
    }
    println!("edit {tracks} tracks ms={:.1}", t2.elapsed().as_secs_f64()*1e3);
    let t3 = Instant::now();
    let mut seen: Vec<(String, f64)> = Vec::new();
    let mut last = String::new();
    let ok = loop {
        s.pump();
        let b = format!("{:?}", s.busy());
        if b != last { seen.push((b.clone(), t3.elapsed().as_secs_f64()*1e3)); last = b; }
        if s.settled() { break true; }
        if t3.elapsed().as_secs() > 120 { break false; }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    for (b, t) in &seen { println!("  settle-trace t={t:.0}ms busy={}", &b[..b.len().min(200)]); }
    println!("settle ok={ok} ms={:.1} rss={:?}", t3.elapsed().as_secs_f64()*1e3, rss());
    s.play();
    let mut pump = Vec::new();
    let mut loads = Vec::new();
    let mut tsize = Vec::new();
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < 6.0 {
        let t = Instant::now();
        s.pump();
        pump.push(t.elapsed().as_secs_f64()*1e6);
        loads.push(s.telemetry().load as f64);
        if pump.len() % 20 == 0 { tsize.push(lm_remote::wire::telemetry_to(s.telemetry(), None).len()); }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let n = pump.len();
    let mx = pump.iter().cloned().fold(0.0, f64::max);
    let mut sorted = pump.clone(); sorted.sort_by(|a,b| a.partial_cmp(b).unwrap());
    let p99 = sorted[sorted.len()*99/100]; let over1 = pump.iter().filter(|x| **x > 1000.0).count();
    let idx_max = pump.iter().position(|x| *x == mx).unwrap_or(0);
    println!("pump p99_us={p99:.1} count>1ms={over1} idx_of_max={idx_max}");
    let mut p2 = pump.clone();
    let med = median(&mut p2);
    let mut l2 = loads.clone();
    let lm = median(&mut l2);
    let lmax = loads.iter().cloned().fold(0.0, f64::max);
    println!("pumps={n} pump_us median={med:.1} max={mx:.1}; audio load median={lm:.3} max={lmax:.3}; meters={} telemetry_bytes={:?}", s.telemetry().meters.len(), tsize.last());
    println!("xruns={} rss_end={:?}", s.telemetry().xruns, rss());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

fn dsp() {
    use lm_plugins_ampandir::convolver::Convolver;
    println!("what|ns_block256_median|ns_min|ns_max|pct_rt48k|extra");
    let block_ns = 256.0 / 48000.0 * 1e9;
    for secs in [0.1f64, 0.5, 1.0, 2.0, 4.0, 8.0] {
        let len = (secs * 48000.0) as usize;
        let ir: Vec<f32> = (0..len).map(|i| ((i * 7919 % 1000) as f32 / 500.0 - 1.0) * (-(i as f32) / len as f32 * 6.0).exp()).collect();
        let t0 = Instant::now();
        let (c, rep) = measure(usize::MAX, || Convolver::new(&ir));
        let mut c = c.unwrap();
        let build_ms = t0.elapsed().as_secs_f64() * 1e3;
        let mut io = vec![0.1f32; 256];
        for _ in 0..50 { c.process(&mut io); }
        let mut reps = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            for k in 0..200 { for (i, x) in io.iter_mut().enumerate() { *x = ((k + i) % 17) as f32 / 17.0 - 0.5; } c.process(&mut io); }
            reps.push(t.elapsed().as_nanos() as f64 / 200.0);
        }
        let (mn, mx) = (reps.iter().cloned().fold(f64::MAX, f64::min), reps.iter().cloned().fold(0.0, f64::max));
        let med = median(&mut reps);
        println!("convolver IR {secs}s (1 channel)|{med:.0}|{mn:.0}|{mx:.0}|{:.2}|partitions={} build_ms={build_ms:.1} build_alloc_MB={:.2}", med/block_ns*100.0, c.partitions(), rep.total as f64/1048576.0);
    }
    let dir = std::path::Path::new("/home/eliezer/lmb/LinuxMusic/LinuxMusicBeta/crates/lm-sys-nam/tests/data");
    for name in ["lstm.nam", "wavenet.nam", "slimmable_wavenet.nam"] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let t0 = Instant::now();
        let mut m = lm_sys_nam::Model::load(&bytes).unwrap();
        m.reset(48_000.0, 256).unwrap();
        let load_ms = t0.elapsed().as_secs_f64() * 1e3;
        let mut io = vec![0.1f32; 256];
        for _ in 0..50 { m.process(&mut io); }
        let mut reps = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            for k in 0..200 { for (i, x) in io.iter_mut().enumerate() { *x = ((k + i) % 17) as f32 / 17.0 - 0.5; } m.process(&mut io); }
            reps.push(t.elapsed().as_nanos() as f64 / 200.0);
        }
        let (mn, mx) = (reps.iter().cloned().fold(f64::MAX, f64::min), reps.iter().cloned().fold(0.0, f64::max));
        let med = median(&mut reps);
        println!("NAM {name} ({} bytes)|{med:.0}|{mn:.0}|{mx:.0}|{:.2}|load_ms={load_ms:.1}", bytes.len(), med/block_ns*100.0);
    }
}

fn frame_clone() {
    use lm_render::{Meter, TelemetryFrame};
    println!("what|us_median|us_min|us_max|bytes");
    for (nodes, params) in [(1024usize, 8192usize), (2048, 16384)] {
        let frame = TelemetryFrame {
            generation: Default::default(), position: 0, tick: 0, host_time: lm_base::HostTime(0), playing: true, recording: false,
            periods: 0, frames: 0, xruns: 0, load: 0.0, flushing_denormals: true, protection: false, counting_in: false, pre_roll: false,
            inputs: vec![0.0; 8].into_boxed_slice(), meters: vec![Meter::default(); nodes].into_boxed_slice(), params: vec![0.0; params].into_boxed_slice(),
        };
        let bytes = nodes * std::mem::size_of::<Meter>() + params * 4;
        let mut reps = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            for _ in 0..2000 { let c = frame.clone(); std::hint::black_box(&c); }
            reps.push(t.elapsed().as_secs_f64() * 1e6 / 2000.0);
        }
        let (mn, mx) = (reps.iter().cloned().fold(f64::MAX, f64::min), reps.iter().cloned().fold(0.0, f64::max));
        println!("TelemetryFrame::clone nodes={nodes} params={params}|{:.1}|{mn:.1}|{mx:.1}|{bytes}", median(&mut reps));
    }
}

fn remote(tracks: usize) {
    use lm_base::Label;
    use lm_port::CorePort;
    use lm_remote::{ClientConfig, Endpoint, RemotePort, Server, ServerConfig};
    use lm_session::{LocalPort, Session, SessionConfig};
    use lm_state::ROOT;
    let dir = std::env::temp_dir().join(format!("perf-probe-r-{}-{}", std::process::id(), tracks));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(SessionConfig::headless(dir.join("untitled")).unwrap()).unwrap();
    s.create(dir.join("song")).unwrap();
    for i in 0..tracks {
        let n = s.document().root().get("tracks").map_or(0, Value::len);
        let mut tid = None;
        s.document_mut().transact(Label::new("probe.track"), |e| {
            let instrument = Value::object([("plugin", Value::text("tripleoscillator")), ("version", Value::int(2)), ("state", Value::empty_object())]);
            tid = Some(e.insert(ROOT, "tracks", n, Value::object([("name", Value::text(format!("T{i}"))), ("instrument", instrument)]))?);
            Ok(())
        }).unwrap();
        let track = tid.unwrap();
        s.document_mut().transact(Label::new("probe.item"), |e| {
            let it = e.insert(track, "items", 0, Value::object([("kind", Value::text("midi")), ("start", Value::int(0)), ("length", Value::int(3840))]))?;
            for (key, start, length) in [(60i64, 0i64, 960i64), (64, 480, 960), (67, 960, 960), (48, 0, 1920)] {
                e.add_note(it, Value::object([("key", Value::int(key)), ("start", Value::int(start)), ("length", Value::int(length)), ("velocity", Value::real(0.8)?)]))?;
            }
            Ok(())
        }).unwrap();
    }
    s.settle(std::time::Duration::from_secs(120));
    let schemas = s.schemas().clone();
    let socket = dir.join("sock");
    let mut cfg = ServerConfig::new("probe");
    cfg.socket = Some(socket.clone());
    let mut server = Server::start(cfg).unwrap();
    let mut port = LocalPort::new(s);
    let mut c = ClientConfig::new(Endpoint::Unix(socket), schemas);
    c.telemetry_hz = 60.0;
    let mut connecting = RemotePort::start(c);
    let t0 = Instant::now();
    let mut client = loop {
        port.pump();
        server.pump(&mut port);
        if let Some(r) = connecting.poll() { break r.unwrap(); }
        std::thread::sleep(std::time::Duration::from_millis(1));
        assert!(t0.elapsed().as_secs() < 60);
    };
    println!("connect+snapshot ms={:.1} traffic={:?}", t0.elapsed().as_secs_f64()*1e3, client.traffic());
    let run = |port: &mut LocalPort, server: &mut Server, client: &mut RemotePort, secs: f64| {
        let before = client.traffic();
        let end = Instant::now() + std::time::Duration::from_secs_f64(secs);
        let mut spump = Vec::new(); let mut cpump = Vec::new();
        while Instant::now() < end {
            port.pump();
            let t = Instant::now(); server.pump(port); spump.push(t.elapsed().as_secs_f64()*1e6);
            let t = Instant::now(); client.pump(); cpump.push(t.elapsed().as_secs_f64()*1e6);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let a = client.traffic();
        let d = |x: u64, y: u64| (x - y) as f64 / secs;
        println!("  {secs}s: telemetry {:.0} B/s, displays {:.0} B/s, messages {:.0} B/s, total {:.0} B/s | server.pump us median={:.1} max={:.1} | client.pump us median={:.1} max={:.1}",
            d(a.telemetry, before.telemetry), d(a.displays, before.displays), d(a.messages, before.messages), d(a.total(), before.total()),
            median(&mut spump.clone()), spump.iter().cloned().fold(0.0, f64::max), median(&mut cpump.clone()), cpump.iter().cloned().fold(0.0, f64::max));
    };
    println!("tracks={tracks} stopped:");
    run(&mut port, &mut server, &mut client, 3.0);
    port.session_mut().play();
    println!("playing:");
    run(&mut port, &mut server, &mut client, 3.0);
    println!("meters in telemetry={}", port.telemetry().meters.len());
    drop(client); drop(server); drop(port);
    let _ = std::fs::remove_dir_all(&dir);
}

fn idle() {
    use lm_base::Label;
    use lm_session::{Session, SessionConfig};
    use lm_state::ROOT;
    let dir = std::env::temp_dir().join(format!("perf-probe-i-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(SessionConfig::headless(dir.join("untitled")).unwrap()).unwrap();
    s.create(dir.join("song")).unwrap();
    s.document_mut().transact(Label::new("p"), |e| {
        let instrument = Value::object([("plugin", Value::text("tripleoscillator")), ("version", Value::int(2)), ("state", Value::empty_object())]);
        e.insert(ROOT, "tracks", 0, Value::object([("name", Value::text("T")), ("instrument", instrument)]))?;
        Ok(())
    }).unwrap();
    s.settle(std::time::Duration::from_secs(120));
    // stopped, nothing playing: successive telemetry frames, host time cut out
    let cut = |b: &[u8]| -> Vec<u8> { b[..lm_remote::wire::TELEMETRY_HOST_TIME.start].iter().chain(&b[lm_remote::wire::TELEMETRY_HOST_TIME.end..]).copied().collect() };
    let mut prev: Option<Vec<u8>> = None;
    let mut prev_noload: Option<Vec<u8>> = None;
    let (mut frames, mut diff, mut diff_noload) = (0, 0, 0);
    let mut offsets = std::collections::BTreeMap::new();
    let mut len = 0;
    let mut loads = Vec::new();
    for _ in 0..300 {
        s.pump();
        let t = s.telemetry();
        let b = cut(&lm_remote::wire::telemetry_to(t, None));
        let mut t2 = t.clone(); t2.load = 0.0;
        let b2 = cut(&lm_remote::wire::telemetry_to(&t2, None));
        len = b.len();
        loads.push(t.load);
        if let (Some(p), Some(p2)) = (&prev, &prev_noload) {
            frames += 1;
            if *p != b { diff += 1; for (i, (x, y)) in p.iter().zip(&b).enumerate() { if x != y { *offsets.entry(len - i).or_insert(0) += 1; } } }
            if *p2 != b2 { diff_noload += 1; }
        }
        if frames < 4 {
            let mut v: Vec<_> = t.meters.iter().collect(); v.sort_by_key(|(k, _)| **k);
            let desc: Vec<String> = v.iter().take(5).map(|(k, m)| format!("{}{}:pk={:.1}dB rms={:.1}dB", k.kind as char, k.number, 20.0*m.peak[0].max(1e-9).log10(), 20.0*m.rms[0].max(1e-9).log10())).collect();
            println!("  frame meters: {:?} inputs={:?}", desc, t.inputs);
        }
        prev = Some(b); prev_noload = Some(b2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    loads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("stopped project, {frames} consecutive frames (len {len} B w/o host time): differ={diff}; differ with load forced to 0={diff_noload}");
    println!("distinct loads={} min={} max={}; differing byte offsets from the end -> count: {:?}", { let mut l = loads.clone(); l.dedup(); l.len() }, loads[0], loads[loads.len()-1], offsets);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

fn kit(key: String) {
    let descriptors = lm_session::internal_descriptors();
    let registry = Arc::new(Registry::new(&descriptors).unwrap());
    let id = "sampler";
    let d = descriptors.iter().find(|d| d.id == id).unwrap();
    let state = registry.defaults(id).unwrap().with("format", Value::text("kit")).with("kit", Value::text(key.as_str()));
    let complete = registry.complete(id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: BLOCK };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let before = rss();
    let t0 = Instant::now();
    let (built, rep) = measure(usize::MAX, || registry.build(id, &state, &cx));
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let ok = built.as_ref().map(|b| b.is_ok());
    let after = rss();
    println!("kit {key}: build ms={ms:.0} ok={ok:?} requested_total_MB={:.1} largest_single_MB={:.1} rss_before_kB={:?} rss_after_kB(rss,peak)={:?}", rep.total as f64/1048576.0, rep.max as f64/1048576.0, before, after);
    if let Some(Ok(p)) = built {
        let mut bench = Bench::instrument(p, spec, 2, 1);
        let ev = chord(0, 1, 8, 0, None);
        let mut reps = Vec::new();
        bench.run(20 * BLOCK, BLOCK, &ev, false, &mut |_, _| {});
        for _ in 0..5 { let t = Instant::now(); bench.run(200 * BLOCK, BLOCK, &[], false, &mut |_, _| {}); reps.push(t.elapsed().as_nanos() as f64 / 200.0); }
        println!("  kit render ns/block (8 notes) median={:.0} -> {:.2} % rt", median(&mut reps), median(&mut reps) / (BLOCK as f64 / RATE as f64 * 1e9) * 100.0);
    }
}

fn reopen(tracks: usize) {
    use lm_base::Label;
    use lm_session::{Session, SessionConfig};
    use lm_state::ROOT;
    let dir = std::env::temp_dir().join(format!("perf-probe-o-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(SessionConfig::headless(dir.join("untitled")).unwrap()).unwrap();
    s.create(dir.join("song")).unwrap();
    for i in 0..tracks {
        let n = s.document().root().get("tracks").map_or(0, Value::len);
        let mut tid = None;
        s.document_mut().transact(Label::new("p"), |e| {
            let instrument = Value::object([("plugin", Value::text("tripleoscillator")), ("version", Value::int(2)), ("state", Value::empty_object())]);
            tid = Some(e.insert(ROOT, "tracks", n, Value::object([("name", Value::text(format!("T{i}"))), ("instrument", instrument)]))?);
            Ok(())
        }).unwrap();
    }
    s.settle(std::time::Duration::from_secs(120));
    let t = Instant::now();
    s.save().unwrap();
    s.settle(std::time::Duration::from_secs(60));
    println!("save ms={:.1}", t.elapsed().as_secs_f64()*1e3);
    s.close();
    let t = Instant::now();
    let mut s = Session::new(SessionConfig::headless(dir.join("untitled2")).unwrap()).unwrap();
    let _ = s.open(dir.join("song"));
    let ok = s.settle(std::time::Duration::from_secs(120));
    println!("reopen {tracks} tracks (plugin tables already warm in this process): ok={ok} ms={:.1} rss={:?}", t.elapsed().as_secs_f64()*1e3, rss());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
