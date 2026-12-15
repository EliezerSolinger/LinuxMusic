#![allow(clippy::print_stdout, clippy::needless_range_loop, clippy::type_complexity)]
//! The client can never disturb the server (docs/streaming-audio.md, section 0): the server's own card gets exactly the
//! same samples with no client, a client playing, a client that stalls, a client that floods, and a client that
//! disconnects and comes back; the engine's callback never waits; and what the sessions made is freed.

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lm_base::HostTime;
use lm_io::DeviceCallback;
use lm_netaudio::inbound::BufferMode;
use lm_netaudio::{
    AudioClient, ClientConfig, HubConfig, StreamSpec, TeeCallback, Transport, audio_hub, connect_and_stall,
};
use lm_render::DeviceBlock;

const RATE: u32 = 48000;
const BLOCK: usize = 128;
const BLOCKS: usize = 900;

/// The engine: an output that depends on nothing but its own counter and the card's inputs
struct Gen {
    counter: u64,
    hashes: Arc<Mutex<Vec<u64>>>,
}

impl DeviceCallback for Gen {
    fn process(&mut self, block: DeviceBlock<'_, '_>) {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for (c, o) in block.outputs.iter_mut().enumerate() {
            for (f, x) in o[..block.frames].iter_mut().enumerate() {
                // The card's two inputs are in the mix; the client's (after them) are not routed
                let card = block.inputs.iter().take(2).map(|i| i[f]).sum::<f32>();
                *x = ((self.counter + f as u64) as f32 * (0.01 + 0.001 * c as f32)).sin() * 0.4 + card;
                h = (h ^ u64::from(x.to_bits())).wrapping_mul(0x100_0000_01b3);
            }
        }
        self.counter += block.frames as u64;
        self.hashes.lock().unwrap().push(h);
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

struct Result {
    hashes: Vec<u64>,
    times: Vec<Duration>,
}

fn drive(cb: &mut dyn DeviceCallback, hashes: &Arc<Mutex<Vec<u64>>>) -> Result {
    let silent = vec![0.0f32; BLOCK];
    let mut outs = [vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]];
    let mut times = Vec::new();
    let mut next = Instant::now();
    for _ in 0..BLOCKS {
        let ins: [&[f32]; 2] = [&silent, &silent];
        let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[..]).collect();
        let t = Instant::now();
        cb.process(DeviceBlock {
            frames: BLOCK,
            host_time: HostTime::now(),
            inputs: &ins,
            outputs: &mut o,
            capture_lost: 0,
            late_by: 0,
        });
        times.push(t.elapsed());
        next += Duration::from_secs_f64(BLOCK as f64 / f64::from(RATE));
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        }
    }
    Result { hashes: std::mem::take(&mut *hashes.lock().unwrap()), times }
}

fn hub_config() -> HubConfig {
    let mut c = HubConfig::new(RATE, 2, 2, "tok");
    c.bind = "127.0.0.1:0".parse().unwrap();
    c.buffer_up = BufferMode::Fixed(480);
    c.max_backlog_ms = 50;
    c.stall_timeout = Duration::from_secs(1);
    c
}

fn client_config(server: std::net::SocketAddr, transport: Transport, spec: StreamSpec) -> ClientConfig {
    let mut c = ClientConfig::new(server, "tok", RATE);
    c.transport = transport;
    c.down = spec;
    c.up = spec;
    c.buffer = BufferMode::Fixed(960);
    c
}

/// A client card running at the client's pace until `stop`
fn run_client(mut client: AudioClient, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut audio = client.take_audio().unwrap();
        let ins = vec![vec![0.1f32; 64]; 2];
        let mut outs = vec![vec![0.0f32; 64]; 2];
        let mut next = Instant::now();
        let t0 = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            let i: Vec<&[f32]> = ins.iter().map(|v| &v[..]).collect();
            let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[..]).collect();
            audio.process_block(&i, &mut o, 64, t0.elapsed().as_nanos() as u64);
            next += Duration::from_secs_f64(64.0 / f64::from(RATE));
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            }
        }
    })
}

fn median(t: &[Duration]) -> Duration {
    let mut v = t.to_vec();
    v.sort();
    v[v.len() / 2]
}

fn tee_run(
    scenario: impl FnOnce(&lm_netaudio::AudioServer, std::net::SocketAddr) -> Box<dyn FnOnce() + Send>,
) -> (Result, usize) {
    let hashes = Arc::new(Mutex::new(Vec::new()));
    let (server, device) = audio_hub(hub_config()).unwrap();
    let addr = server.local_addr();
    let finish = scenario(&server, addr);
    let mut tee = TeeCallback::new(Box::new(Gen { counter: 0, hashes: hashes.clone() }), device, 2, 256);
    let r = drive(&mut tee, &hashes);
    finish();
    let dropped = server.down_counters().snapshot().dropped_frames as usize
        + server.down_counters().snapshot().unsent_packets as usize;
    drop(server);
    (r, dropped)
}

#[test]
fn the_servers_card_is_the_same_with_any_client_or_none() {
    let _one_at_a_time = serial();
    // The reference: the engine alone, no tee, no hub
    let hashes = Arc::new(Mutex::new(Vec::new()));
    let mut engine = Gen { counter: 0, hashes: hashes.clone() };
    let reference = drive(&mut engine, &hashes);
    let ref_median = median(&reference.times);

    let mut report = Vec::new();
    let mut scenarios: Vec<(
        &str,
        Box<dyn FnOnce(&lm_netaudio::AudioServer, std::net::SocketAddr) -> Box<dyn FnOnce() + Send>>,
    )> = Vec::new();
    scenarios.push(("no client", Box::new(|_, _| Box::new(|| {}))));
    scenarios.push((
        "a client playing",
        Box::new(|_, addr| {
            let client = AudioClient::connect(client_config(addr, Transport::Udp, StreamSpec::pcm24(64))).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let t = run_client(client, stop.clone());
            Box::new(move || {
                stop.store(true, Ordering::Release);
                t.join().unwrap();
            })
        }),
    ));
    scenarios.push((
        "a client that stalls (TCP, never reads)",
        Box::new(|server, addr| {
            let mut cfg = client_config(addr, Transport::Tcp, StreamSpec::f32(64));
            cfg.in_channels = 2;
            let held = connect_and_stall(&cfg).unwrap();
            let _ = server;
            Box::new(move || drop(held))
        }),
    ));
    scenarios.push((
        "a client that floods",
        Box::new(|server, addr| {
            let udp_port = server.udp_port();
            let stop = Arc::new(AtomicBool::new(false));
            let s2 = stop.clone();
            let flood = std::thread::spawn(move || {
                let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
                let mut junk = [0u8; 1200];
                let mut x = 0x1234_5678u64;
                let target: std::net::SocketAddr = format!("127.0.0.1:{udp_port}").parse().unwrap();
                while !s2.load(Ordering::Relaxed) {
                    for b in junk.iter_mut() {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        *b = x as u8;
                    }
                    junk[0] = 0xA7;
                    let _ = sock.send_to(&junk, target);
                    // Connections to the control port too, that say nothing
                    if x.is_multiple_of(64) {
                        let _ = std::net::TcpStream::connect(addr);
                    }
                }
            });
            // A real client playing at the same time
            let client = AudioClient::connect(client_config(addr, Transport::Udp, StreamSpec::pcm24(64))).unwrap();
            let stop_c = Arc::new(AtomicBool::new(false));
            let t = run_client(client, stop_c.clone());
            Box::new(move || {
                stop.store(true, Ordering::Release);
                stop_c.store(true, Ordering::Release);
                flood.join().unwrap();
                t.join().unwrap();
            })
        }),
    ));
    scenarios.push((
        "a client that disconnects and comes back",
        Box::new(|_, addr| {
            let stop = Arc::new(AtomicBool::new(false));
            let s2 = stop.clone();
            let t = std::thread::spawn(move || {
                while !s2.load(Ordering::Relaxed) {
                    let client =
                        AudioClient::connect(client_config(addr, Transport::Udp, StreamSpec::lossless(64))).unwrap();
                    let stop_c = Arc::new(AtomicBool::new(false));
                    let t = run_client(client, stop_c.clone());
                    std::thread::sleep(Duration::from_millis(500));
                    stop_c.store(true, Ordering::Release);
                    t.join().unwrap();
                }
            });
            Box::new(move || {
                stop.store(true, Ordering::Release);
                t.join().unwrap();
            })
        }),
    ));

    for (name, scenario) in scenarios {
        let (r, dropped) = tee_run(scenario);
        assert_eq!(r.hashes.len(), reference.hashes.len(), "{name}: blocks");
        let wrong = r.hashes.iter().zip(&reference.hashes).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{name}: {wrong} blocks of the server's card differ from the engine alone");
        let (med, max) = (median(&r.times), r.times.iter().max().copied().unwrap());
        report.push(format!("{name}: median {med:?}, max {max:?}, frames/packets dropped for the client {dropped}"));
        // The callback does a copy and a flag check for the client: it stays within a small multiple of the engine
        // alone and a few tens of microseconds, and never waits for anything (a wait on a stalled socket or a lock would
        // take a second or more)
        assert!(med < ref_median + Duration::from_micros(150), "{name}: median {med:?} vs {ref_median:?}");
        assert!(max < Duration::from_millis(100), "{name}: one block took {max:?}");
    }
    println!("engine alone: median {ref_median:?}, max {:?}", reference.times.iter().max().unwrap());
    for l in report {
        println!("{l}");
    }
}

/// The tests of this file run one at a time: each counts the threads of the crate, and another test's hub and
/// clients are threads of the crate too
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The threads lm-netaudio itself has running: not the process's (another test in the same binary has its own)
fn thread_count() -> usize {
    lm_netaudio::threads::running()
}

fn rss_kb() -> i64 {
    if let Ok(s) = std::fs::read_to_string("/proc/self/statm") {
        return s.split_whitespace().nth(1).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) * 4;
    }
    let out =
        std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

#[test]
fn clients_coming_and_going_leave_nothing_behind() {
    let _one_at_a_time = serial();
    let (server, _device) = audio_hub(hub_config()).unwrap();
    let addr = server.local_addr();
    let cycle = |transport: Transport, spec: StreamSpec| {
        let client = AudioClient::connect(client_config(addr, transport, spec)).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let t = run_client(client, stop.clone());
        std::thread::sleep(Duration::from_millis(120));
        assert!(server.session().is_some(), "the server does not see the client");
        stop.store(true, Ordering::Release);
        t.join().unwrap();
        // `run_client` owned the client and dropped it: the server sees the end
        let t0 = Instant::now();
        while server.session().is_some() && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(server.session().is_none(), "the session did not end");
    };
    for _ in 0..3 {
        cycle(Transport::Udp, StreamSpec::pcm24(64));
        cycle(Transport::Tcp, StreamSpec::lossless(64));
    }
    std::thread::sleep(Duration::from_millis(300));
    let (threads0, rss0) = (thread_count(), rss_kb());
    for _ in 0..30 {
        cycle(Transport::Udp, StreamSpec::pcm24(64));
        cycle(Transport::Tcp, StreamSpec::lossless(64));
    }
    std::thread::sleep(Duration::from_millis(300));
    let (threads1, rss1) = (thread_count(), rss_kb());
    println!("after 6 cycles: {threads0} threads, {rss0} KB; after 66: {threads1} threads, {rss1} KB");
    assert!(threads1 <= threads0, "threads were left behind: {threads0} -> {threads1}");
    assert!(rss1 - rss0 <= 2048, "memory grew with the sessions: {rss0} KB -> {rss1} KB");
    drop(server);
    std::thread::sleep(Duration::from_millis(300));
    assert!(thread_count() < threads0, "the server's threads outlived it");
}
