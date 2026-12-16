//! Recording from the client's card (docs/gravacao-auditoria.md, docs/streaming-audio.md 8): a real session on the
//! Dummy device with the hub on the loopback, a real client with a cable from its output to its input. The metronome
//! is the click: it goes to the client through the tap of the master, comes back by the cable, and the take is placed
//! by the lag the card measured. A client that stops answering marks the take damaged; the main card is never
//! disturbed

use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::*;
use lm_base::Label;
use lm_netaudio::inbound::BufferMode;
use lm_netaudio::{AudioClient, ClientConfig};
use lm_session::Session;
use lm_session::client_card::ClientCardConfig;
use lm_state::{NodeId, PathStep, ROOT, Value};

const RATE: u32 = 48_000;
const BLOCK: usize = 64;

fn run_for(s: &mut Session, d: Duration) {
    let start = Instant::now();
    while start.elapsed() < d {
        s.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_until(s: &mut Session, what: &str, mut f: impl FnMut(&mut Session) -> bool) {
    let start = Instant::now();
    while !f(s) {
        assert!(start.elapsed() < Duration::from_secs(30), "{what}: {:?}", s.notices().keys());
        s.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn session_with_card(dir: &TempDir) -> Session {
    let mut c = config(dir);
    c.client_card = Some(ClientCardConfig {
        bind: "127.0.0.1:0".parse().expect("addr"),
        token: "t".into(),
        inputs: 2,
        outputs: 2,
        jitter_ms: 30,
    });
    Session::new(c).expect("session")
}

/// An audio track reading `device`'s channel 1
fn track(s: &mut Session, name: &str, device: &str) -> NodeId {
    let n = s.document().root().get("tracks").map_or(0, Value::len);
    let mut id = None;
    s.document_mut()
        .transact(Label::new("test.track"), |e| {
            let input = Value::object([("device", Value::text(device)), ("channels", Value::list([Value::int(1)]))]);
            let t = Value::object([("name", Value::text(name)), ("armed", Value::bool(true)), ("input", input)]);
            id = Some(e.insert(ROOT, "tracks", n, t)?);
            Ok(())
        })
        .expect("track");
    id.expect("id")
}

fn set_transport(s: &mut Session, path: &[&str], v: Value) {
    let mut p = vec![PathStep::key("transport")];
    p.extend(path.iter().map(|k| PathStep::key(*k)));
    s.document_mut().transact(Label::new("test.transport"), |e| e.set(ROOT, &p, v)).expect("transport");
}

fn items(s: &Session, t: NodeId) -> Vec<Value> {
    s.document().find(t).and_then(|t| t.get("items").map(|l| l.items().cloned().collect())).unwrap_or_default()
}

/// The client: its card is a cable from its output to its input (one block of latency, declared), until `pause` is
/// set (then it stops answering: a stalled network)
struct Client {
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    _client: AudioClient,
}

impl Client {
    fn connect(s: &Session) -> Client {
        Client::connect_with(s, false)
    }

    /// `play_on_click`: the client's musician plays a note on every click they hear (a MIDI message stamped with the
    /// instant the click came out of the client's card)
    fn connect_with(s: &Session, play_on_click: bool) -> Client {
        let card = s.client_card().expect("the card");
        let mut cfg = ClientConfig::new(card.server().local_addr(), "t", RATE);
        cfg.buffer = BufferMode::Fixed(1440);
        cfg.in_latency = BLOCK as u32;
        let mut client = AudioClient::connect(cfg).expect("the client connects");
        let mut audio = client.take_audio().expect("audio");
        let mut midi = client.take_midi().expect("midi");
        let (stop, pause) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (stop_t, pause_t) = (stop.clone(), pause.clone());
        let thread = std::thread::spawn(move || {
            let mut ins = vec![vec![0.0f32; BLOCK]; 2];
            let mut outs = vec![vec![0.0f32; BLOCK]; 2];
            let clock = Instant::now();
            let mut next = Instant::now();
            let (mut quiet, mut off_at) = (24_000usize, None::<u64>);
            while !stop_t.load(Ordering::Relaxed) {
                next += Duration::from_secs_f64(BLOCK as f64 / f64::from(RATE));
                if pause_t.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(2));
                    next = Instant::now();
                    continue;
                }
                ins[0].copy_from_slice(&outs[0]);
                ins[1].copy_from_slice(&outs[1]);
                let iref: Vec<&[f32]> = ins.iter().map(|v| &v[..]).collect();
                let mut oref: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[..]).collect();
                let host = clock.elapsed().as_nanos() as u64;
                let _ = audio.process_block(&iref, &mut oref, BLOCK, host);
                if play_on_click {
                    for (k, x) in outs[0].iter().enumerate() {
                        if x.abs() > 0.2 {
                            if quiet >= 12_000 {
                                let at = host + (k as f64 * 1e9 / f64::from(RATE)) as u64;
                                midi.send(&[0x90, 60, 100], at);
                                off_at = Some(at + 100_000_000);
                            }
                            quiet = 0;
                        } else {
                            quiet += 1;
                        }
                    }
                    if let Some(t) = off_at
                        && host >= t
                    {
                        midi.send(&[0x80, 60, 0], host);
                        off_at = None;
                    }
                }
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                }
            }
        });
        Client { stop, pause, thread: Some(thread), _client: client }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The onsets of the clicks in a mono take: the first frame over 0.2 after at least 0.25 s with nothing over it
fn onsets(path: &std::path::Path) -> Vec<usize> {
    let mut r = lm_sys_sndfile::Reader::open(path).expect("open");
    let ch = r.info().channels as usize;
    let frames = r.info().frames as usize;
    let mut buf = vec![0.0f32; frames * ch];
    let _ = r.read_f32(&mut buf).expect("read");
    let mut out = Vec::new();
    let mut quiet = 12_000usize;
    for f in 0..frames {
        if buf[f * ch].abs() > 0.2 {
            if quiet >= 12_000 {
                out.push(f);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    out
}

fn resource_path(s: &Session, item: &Value) -> std::path::PathBuf {
    let resource = item
        .at_path(&[PathStep::key("lanes"), PathStep::Index(0), PathStep::key("source")])
        .and_then(Value::as_resource)
        .cloned()
        .expect("resource");
    lm_io::resource_path(s.project().folder.root(), resource.key()).expect("path").expect("file")
}

/// A click from the project's metronome goes down to the client, comes back by its cable, and lands on the timeline
/// where it sounded: the take is placed by the lag the card measures, within a millisecond, and the main card's own
/// track in the same recording is not placed by it
#[test]
fn the_clients_input_is_recorded_and_placed_by_its_measured_lag() {
    let dir = TempDir::new("client-rec");
    let mut s = session_with_card(&dir);
    s.create(dir.join("song")).expect("create");
    let devices = s.input_devices();
    assert_eq!(devices.iter().map(|d| &*d.id).collect::<Vec<_>>(), ["main", "client"]);
    assert_eq!(devices[1].channels, 2);
    assert!(!devices[1].connected, "no client yet");
    let remote = track(&mut s, "Cliente", "client");
    let card = track(&mut s, "Placa", "main");
    set_transport(&mut s, &["metronome", "on"], Value::bool(true));
    settle(&mut s);
    // armed with no client connected: refused, with a notice, and the main card's track still records
    s.record(None).expect("the main card's track records");
    run_for(&mut s, Duration::from_millis(300));
    s.stop();
    wait_until(&mut s, "the take of the card", |s| items(s, card).len() == 1);
    assert!(items(&s, remote).is_empty(), "nothing is recorded from a card nobody is connected to");
    assert!(s.notices().keys().iter().any(|k| k.contains("client_not_connected")), "{:?}", s.notices().keys());
    s.document_mut().undo().expect("undo");

    let client = Client::connect(&s);
    wait_until(&mut s, "the client is connected", |s| s.input_devices()[1].connected);
    run_for(&mut s, Duration::from_millis(1500));
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(2600));
    s.stop();
    wait_until(&mut s, "both takes", |s| items(s, remote).len() == 1 && items(s, card).len() == 1);
    drop(client);
    let item = items(&s, remote).remove(0);
    let marks = onsets(&resource_path(&s, &item));
    assert!(marks.len() >= 3, "the clicks came back from the client: {marks:?}");
    // the clicks sounded on the beats: 24000 frames apart from the start of the song (120 bpm). The item starts on a
    // tick (25 frames): placed, a click is at start + its place in the file, minus the file's own offset
    let start = item.get("start").and_then(Value::as_int).expect("start") * 25;
    let offset = item
        .at_path(&[PathStep::key("lanes"), PathStep::Index(0), PathStep::key("sourceOffset")])
        .and_then(Value::as_int)
        .unwrap_or(0);
    // The take is placed by the lag its first frames had: the first click is on its beat within a millisecond (the
    // item starts on a tick of 25 frames). The later clicks drift with the network's own jitter (the test client
    // is paced by `sleep`): the take stays sample-continuous and the lag's later moves are recorded beside it
    let place = |m: usize| start + m as i64 - offset;
    let beat = |at: i64| (at as f64 / 24_000.0).round() as i64 * 24_000;
    let first = place(marks[0]);
    assert!(
        (first - beat(first)).abs() <= 48,
        "the first click lands at {first}: {marks:?} (start {start}, offset {offset})"
    );
    assert!(first < 1000 || (24_000 - first).abs() < 1000, "the first click is on the first beat: {first}");
    for m in &marks[1..3] {
        let at = place(*m);
        assert!((at - beat(at)).abs() <= 400, "a later click drifts too far: {at} vs {}", beat(at));
    }
    // the clean run has nothing marked damaged
    let lane = item.at_path(&[PathStep::key("lanes"), PathStep::Index(0)]).expect("lane");
    let gaps = lane.get("gaps").map_or(0, Value::len);
    assert!(gaps <= 2, "a clean run marks (almost) nothing: {gaps} gaps");
}

/// The client stops answering in the middle of a take (a stalled network): the frames that did not arrive are
/// marked damaged in the take, the take keeps going, and the main card's clock never notices
#[test]
fn a_stalled_client_marks_the_take_damaged_and_the_main_card_goes_on() {
    let dir = TempDir::new("client-rec-loss");
    let mut s = session_with_card(&dir);
    s.create(dir.join("song")).expect("create");
    let remote = track(&mut s, "Cliente", "client");
    set_transport(&mut s, &["metronome", "on"], Value::bool(true));
    settle(&mut s);
    let client = Client::connect(&s);
    wait_until(&mut s, "the client is connected", |s| s.input_devices()[1].connected);
    run_for(&mut s, Duration::from_millis(1500));
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(1200));
    let before = s.telemetry().position.samples;
    client.pause.store(true, Ordering::Release);
    run_for(&mut s, Duration::from_millis(600));
    client.pause.store(false, Ordering::Release);
    let after = s.telemetry().position.samples;
    assert!(after - before >= 25_000, "the main card kept its clock while the client was stalled: {before} -> {after}");
    run_for(&mut s, Duration::from_millis(1200));
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, remote).len() == 1);
    drop(client);
    let item = items(&s, remote).remove(0);
    let lane = item.at_path(&[PathStep::key("lanes"), PathStep::Index(0)]).expect("lane");
    let gaps: Vec<(i64, i64)> = lane
        .get("gaps")
        .map(|l| l.items().filter_map(|g| Some((g.get("frame")?.as_int()?, g.get("frames")?.as_int()?))).collect())
        .unwrap_or_default();
    let marked: i64 = gaps.iter().map(|g| g.1).sum();
    assert!(marked >= 10_000, "the stalled stretch (0.6 s) is marked damaged: {gaps:?}");
    let first = gaps.iter().map(|g| g.0).min().expect("a gap");
    assert!(first > 40_000, "nothing is marked before the stall (1.2 s in): {gaps:?}");
}

/// The client's musician plays a note on every click they hear: the notes are recorded on an instrument track at
/// the instant the musician heard (not when the message arrived over the network), so they sit on the beats
#[test]
fn the_clients_midi_is_recorded_where_the_musician_heard() {
    let dir = TempDir::new("client-rec-midi");
    let mut s = session_with_card(&dir);
    s.create(dir.join("song")).expect("create");
    let synth = add_synth_track(&mut s, "Synth");
    set(&mut s, synth, "armed", Value::bool(true));
    set_transport(&mut s, &["metronome", "on"], Value::bool(true));
    settle(&mut s);
    let client = Client::connect_with(&s, true);
    wait_until(&mut s, "the client is connected", |s| s.input_devices()[1].connected);
    run_for(&mut s, Duration::from_millis(1500));
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(2700));
    s.stop();
    let midi_items = |s: &Session| -> Vec<Value> {
        items(s, synth).into_iter().filter(|i| i.get("kind").and_then(Value::as_text) == Some("midi")).collect()
    };
    wait_until(&mut s, "the MIDI take", |s| !midi_items(s).is_empty());
    drop(client);
    let item = midi_items(&s).remove(0);
    let base = item.get("start").and_then(Value::as_int).unwrap_or(0);
    let mut starts: Vec<i64> = item
        .get("notes")
        .map(|l| l.entries().filter_map(|(_, n)| Some(base + n.get("start")?.as_int()?)).collect())
        .unwrap_or_default();
    starts.sort_unstable();
    assert!(starts.len() >= 3, "a note for each click: {starts:?}");
    // 120 bpm: a beat is 960 ticks
    for t in &starts[..3] {
        let beat = (*t as f64 / 960.0).round() as i64 * 960;
        assert!((t - beat).abs() <= 30, "a note on tick {t}, the click on {beat}: {starts:?} (30 ticks = 15 ms)");
    }
}
