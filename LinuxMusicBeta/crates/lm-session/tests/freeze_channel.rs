//! Freeze with latency and with a desk channel's strip (docs/congelar-faixas.md 10): the render is on the timeline
//! sample for sample, the strip's nodes are not in the program, a shared channel freezes as a channel

mod common;

use std::any::Any;

use common::*;
use lm_base::{Cancel, Label, Progress, Result};
use lm_plugin::{BuildContext, Descriptor, PluginKind, Port, Ports, TestHints, Velocity};
use lm_render::{EventKind, ProcessContext, Processor};
use lm_session::Session;
use lm_session::export::{ExportTarget, export};
use lm_state::{NodeId, NodeSchema, PathStep, ROOT, Value};

const LATENCY: usize = 100;

/// An instrument that clicks `LATENCY` samples after the note and says so
struct LateClick {
    now: u64,
    due: Vec<u64>,
}

impl Processor for LateClick {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        for e in cx.events {
            if let EventKind::NoteOn { .. } = e.kind {
                self.due.push(self.now + u64::from(e.offset) + LATENCY as u64);
            }
        }
        let n = cx.buffers.output(0).len() as u64;
        for ch in 0..cx.buffers.outputs() {
            for d in &self.due {
                if *d >= self.now && *d < self.now + n {
                    cx.buffers.output(ch)[(*d - self.now) as usize] = 1.0;
                }
            }
        }
        self.due.retain(|d| *d >= self.now + n);
        self.now += n;
    }
    fn latency(&self) -> u32 {
        LATENCY as u32
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

struct Click;
impl Processor for Click {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        for e in cx.events {
            if let EventKind::NoteOn { .. } = e.kind {
                for ch in 0..cx.buffers.outputs() {
                    cx.buffers.output(ch)[e.offset as usize] = 1.0;
                }
            }
        }
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

struct Late {
    memory: Vec<Vec<f32>>,
    pos: usize,
}
impl Processor for Late {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let start = self.pos;
        for ch in 0..cx.buffers.outputs() {
            let mut pos = start;
            let mem = &mut self.memory[ch];
            for x in cx.buffers.in_out(ch).iter_mut() {
                std::mem::swap(&mut mem[pos], x);
                pos = (pos + 1) % LATENCY;
            }
            self.pos = pos;
        }
    }
    fn latency(&self) -> u32 {
        LATENCY as u32
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn late_click(_: &Value, _: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    Ok(Box::new(LateClick { now: 0, due: Vec::new() }))
}
fn click(_: &Value, _: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    Ok(Box::new(Click))
}
fn late(_: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    Ok(Box::new(Late { memory: vec![vec![0.0; LATENCY]; usize::from(cx.channels).max(1)], pos: 0 }))
}

static LATECLICK: Descriptor = Descriptor {
    id: "lateclick",
    name: "plugin.lateclick.name",
    kind: PluginKind::Instrument,
    schemas: || vec![NodeSchema::new("plugin:lateclick", 1)],
    ports: |_| Ports { outputs: vec![Port::new("main", 2)], sidechains: Vec::new() },
    velocity: Velocity::Ignored,
    display: None,
    build: late_click,
    tests: TestHints::new(),
};
static CLICK: Descriptor = Descriptor {
    id: "click",
    name: "plugin.click.name",
    kind: PluginKind::Instrument,
    schemas: || vec![NodeSchema::new("plugin:click", 1)],
    ports: |_| Ports { outputs: vec![Port::new("main", 2)], sidechains: Vec::new() },
    velocity: Velocity::Ignored,
    display: None,
    build: click,
    tests: TestHints::new(),
};
static LATE: Descriptor = Descriptor {
    id: "late",
    name: "plugin.late.name",
    kind: PluginKind::Effect,
    schemas: || vec![NodeSchema::new("plugin:late", 1)],
    ports: |_| Ports::default(),
    velocity: Velocity::Ignored,
    display: None,
    build: late,
    tests: TestHints::new(),
};

// The instrument and the insert of the memory test: processors that count the ones alive (only that test uses them)
static LIVE_INSTRUMENTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LIVE_INSERTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct CountedClick(Click);
impl Processor for CountedClick {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        self.0.process(cx)
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
impl Drop for CountedClick {
    fn drop(&mut self) {
        LIVE_INSTRUMENTS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}
struct CountedLate(Late);
impl Processor for CountedLate {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        self.0.process(cx)
    }
    fn latency(&self) -> u32 {
        self.0.latency()
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
impl Drop for CountedLate {
    fn drop(&mut self) {
        LIVE_INSERTS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}
fn counted_click(_: &Value, _: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    LIVE_INSTRUMENTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(Box::new(CountedClick(Click)))
}
fn counted_late(_: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    LIVE_INSERTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(Box::new(CountedLate(Late { memory: vec![vec![0.0; LATENCY]; usize::from(cx.channels).max(1)], pos: 0 })))
}
static COUNTED: Descriptor = Descriptor {
    id: "counted",
    name: "plugin.counted.name",
    kind: PluginKind::Instrument,
    schemas: || vec![NodeSchema::new("plugin:counted", 1)],
    ports: |_| Ports { outputs: vec![Port::new("main", 2)], sidechains: Vec::new() },
    velocity: Velocity::Ignored,
    display: None,
    build: counted_click,
    tests: TestHints::new(),
};
static COUNTEDFX: Descriptor = Descriptor {
    id: "countedfx",
    name: "plugin.countedfx.name",
    kind: PluginKind::Effect,
    schemas: || vec![NodeSchema::new("plugin:countedfx", 1)],
    ports: |_| Ports::default(),
    velocity: Velocity::Ignored,
    display: None,
    build: counted_late,
    tests: TestHints::new(),
};

fn new_session(dir: &TempDir) -> Session {
    let mut config = config(dir);
    let mut all: Vec<&'static Descriptor> =
        vec![&CLICK, &LATE, &LATECLICK, &COUNTED, &COUNTEDFX, &lm_plugins_testsine::DESCRIPTOR];
    all.extend(lm_plugins_effects::ALL.iter().copied());
    config.registry = lm_plugin::Registry::new(&all).expect("registry");
    Session::new(config).expect("session")
}

fn render(s: &Session, dir: &TempDir, name: &str) -> Vec<f32> {
    let path = dir.join(name);
    export(s.export_job(), &ExportTarget::wav(path.clone()), &Cancel::new(), &Progress::new()).expect("export");
    let mut r = lm_sys_sndfile::Reader::open(&path).expect("open");
    let mut buf = vec![0.0f32; r.info().frames as usize * 2];
    let n = r.read_f32(&mut buf).expect("read");
    buf.truncate(n * 2);
    buf
}

/// A track playing one note at tick 480 on `plugin`, as the last track; its id
fn add_click_track(s: &mut Session, plugin: &str) -> NodeId {
    let mut id = None;
    s.document_mut()
        .transact(Label::new("test.track"), |e| {
            let n = e.find(ROOT).and_then(|r| r.get("tracks").map(Value::len)).unwrap_or(0);
            let inst = Value::object([("plugin", Value::text(plugin)), ("version", Value::int(1))]);
            let t = e.insert(ROOT, "tracks", n, Value::object([("instrument", inst)]))?;
            let it =
                e.insert(t, "items", 0, Value::object([("kind", Value::text("midi")), ("length", Value::int(960))]))?;
            e.add_note(
                it,
                Value::object([("key", Value::int(60)), ("start", Value::int(480)), ("length", Value::int(240))]),
            )?;
            id = Some(t);
            Ok(())
        })
        .expect("track");
    id.expect("track")
}

fn route(s: &mut Session, track: NodeId, channel: NodeId) {
    s.document_mut()
        .transact(Label::new("route"), |e| {
            let out =
                e.find(track).and_then(|n| n.get("outputs").and_then(|l| l.at(0)).and_then(|o| o.get("id").cloned()));
            let out = NodeId::parse(out.and_then(|v| v.as_text().map(str::to_owned)).unwrap_or_default().as_str())?;
            e.set(out, &[PathStep::key("to")], Value::text(channel.to_string()))
        })
        .expect("route");
}

/// A stereo channel with `LATE` at its strip, without the cells' hiss
fn add_strip(s: &mut Session) -> (NodeId, NodeId) {
    add_strip_of(s, "late")
}

/// The same with another insert
fn add_strip_of(s: &mut Session, plugin: &str) -> (NodeId, NodeId) {
    let mut ids = None;
    s.document_mut()
        .transact(Label::new("test.channel"), |e| {
            for key in ["vca", "noise"] {
                e.set(ROOT, &[PathStep::key("mixer"), PathStep::key(key)], Value::bool(false))?;
            }
            let inserts: Vec<Value> = if plugin.is_empty() {
                Vec::new()
            } else {
                vec![Value::object([("plugin", Value::text(plugin)), ("version", Value::int(1))])]
            };
            let c = e.insert(
                ROOT,
                "mixer.channels",
                0,
                Value::object([("inserts", Value::list(inserts)), ("stereo", Value::bool(true))]),
            )?;
            let p = e.find(c).and_then(|n| n.get("inserts")).and_then(|l| l.at(0)).and_then(|p| p.get("id").cloned());
            let p = p.and_then(|v| v.as_text().and_then(|t| NodeId::parse(t).ok())).unwrap_or(c);
            ids = Some((c, p));
            Ok(())
        })
        .expect("channel");
    ids.expect("ids")
}

/// The positions of the clicks in an interleaved stereo render (two per frame)
fn hits(x: &[f32]) -> Vec<usize> {
    x.iter().enumerate().filter(|(_, v)| v.abs() > 0.1).map(|(i, _)| i).collect()
}

fn freeze_on(s: &Session, node: NodeId) -> bool {
    s.document().find(node).and_then(|n| n.get("freeze").cloned()).and_then(|f| f.get("on").and_then(Value::as_bool))
        == Some(true)
}

fn run(s: &mut Session, action: &str, key: &str, id: NodeId, point: Option<&str>) {
    let mut p = Value::object([(key, Value::text(id.to_string()))]);
    if let Some(point) = point {
        p = p.with("point", Value::text(point));
    }
    s.run_action(action, &p).expect(action);
    wait_ops(s);
    settle(s);
}

#[test]
fn a_track_that_reports_latency_is_placed_on_the_timeline_exactly() {
    let dir = TempDir::new("freeze-lat");
    let mut s = new_session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = add_click_track(&mut s, "lateclick");
    settle(&mut s);
    let live = render(&s, &dir, "live.wav");
    let live_hits = hits(&live);
    assert_eq!(live_hits.len(), 2, "one click, on both sides: {live_hits:?}");
    run(&mut s, "track.freeze", "track", t, Some("pre"));
    assert!(freeze_on(&s, t));
    let frozen = render(&s, &dir, "frozen.wav");
    let frozen_hits = hits(&frozen);
    assert_eq!(frozen_hits.len(), 2, "{frozen_hits:?}");
    // The live click comes out LATENCY samples after the note (the plugin's own delay, kept by the PDC as it
    // goes through); the frozen one is on the note: the render compensated what the plugin reported
    assert_eq!(live_hits[0], frozen_hits[0] + 2 * LATENCY, "live {live_hits:?} frozen {frozen_hits:?}");
    // (the master's tube and transformer drift with time: the same click a hundred samples later is the same to
    // a few parts per million, not to the bit; the bit-for-bit comparison is the zero-latency one)
    assert!((live[live_hits[0]] - frozen[frozen_hits[0]]).abs() < 1.0e-4, "the same click");
}

#[test]
fn a_frozen_channel_carries_its_strip_in_the_render_and_builds_none_of_it() {
    let dir = TempDir::new("freeze-strip");
    let mut s = new_session(&dir);
    s.create(dir.join("song")).expect("create");
    let (c, insert) = add_strip(&mut s);
    let t = add_click_track(&mut s, "click");
    route(&mut s, t, c);
    settle(&mut s);
    let live = render(&s, &dir, "live.wav");
    assert!(s.table().nodes.keys().any(|k| matches!(k, lm_compile::NodeKey::Insert(i) if *i == insert)));
    run(&mut s, "track.freeze", "track", t, Some("channel"));
    assert!(freeze_on(&s, c) && freeze_on(&s, t), "the channel and its track");
    // the strip is not in the running program: no insert, no rack stage of the channel, no instrument
    let keys: Vec<_> = s.table().nodes.keys().copied().collect();
    assert!(
        !keys.iter().any(|k| matches!(k, lm_compile::NodeKey::Insert(_) | lm_compile::NodeKey::Instrument(_))),
        "{keys:?}"
    );
    assert!(!keys.iter().any(|k| matches!(k, lm_compile::NodeKey::Rack(id, _) if *id == c)), "{keys:?}");
    assert!(s.table().processors.iter().all(|p| !matches!(p.node, lm_compile::NodeKey::Insert(_))));
    let frozen = render(&s, &dir, "frozen.wav");
    let (lh, fh) = (hits(&live), hits(&frozen));
    assert_eq!(lh.len(), fh.len(), "{lh:?} {fh:?}");
    // the strip's latency (the insert's) is out of the frozen track: live comes out LATENCY later, sample for sample
    assert_eq!(lh[0], fh[0] + 2 * LATENCY, "(interleaved: two sides)");
    let n = frozen.len() - 2 * LATENCY;
    let worst = (0..n).fold(0.0f32, |m, i| m.max((live[i + 2 * LATENCY] - frozen[i]).abs()));
    assert!(worst < 1.0e-4, "the frozen channel is the live one, {LATENCY} samples earlier: {worst}");
    // edits of the strip are refused, the fader is not
    let e = s
        .document_mut()
        .transact(Label::new("x"), |e| e.set(insert, &[PathStep::key("bypass")], Value::bool(true)))
        .unwrap_err();
    assert_eq!(e.key(), "doc.channel.frozen");
    set(&mut s, c, "volume", Value::real(0.5).unwrap());
    // unfreezing brings the strip and the instrument back, the state as it was
    let before = s.document().find(c).unwrap().without("freeze");
    run(&mut s, "track.unfreeze", "track", t, None);
    assert!(!freeze_on(&s, c) && !freeze_on(&s, t));
    assert!(s.table().nodes.keys().any(|k| matches!(k, lm_compile::NodeKey::Insert(i) if *i == insert)));
    assert_eq!(s.document().find(c).unwrap().without("freeze"), before);
}

#[test]
fn a_shared_channel_freezes_as_a_channel() {
    let dir = TempDir::new("freeze-shared");
    let mut s = new_session(&dir);
    s.create(dir.join("song")).expect("create");
    let (c, insert) = add_strip(&mut s);
    let a = add_click_track(&mut s, "click");
    let b = add_click_track(&mut s, "click");
    route(&mut s, a, c);
    route(&mut s, b, c);
    settle(&mut s);
    let e = s
        .run_action(
            "track.freeze",
            &Value::object([("track", Value::text(a.to_string())), ("point", Value::text("channel"))]),
        )
        .unwrap_err();
    assert_eq!(e.key(), "session.freeze.shared_channel");
    run(&mut s, "channel.freeze", "channel", c, None);
    assert!(freeze_on(&s, c) && freeze_on(&s, a) && freeze_on(&s, b), "the channel and both feeders");
    assert!(!s.table().nodes.keys().any(|k| matches!(k, lm_compile::NodeKey::Insert(i) if *i == insert)));
    run(&mut s, "channel.unfreeze", "channel", c, None);
    assert!(!freeze_on(&s, c) && !freeze_on(&s, a) && !freeze_on(&s, b));
}

#[test]
fn a_frozen_channel_without_latency_is_the_live_channel_bit_for_bit() {
    let dir = TempDir::new("freeze-strip-exact");
    let mut s = new_session(&dir);
    s.create(dir.join("song")).expect("create");
    // (a strip of the rack alone: its stages are the whole of it, and none has latency)
    let (c, _) = add_strip_of(&mut s, "");
    let t = add_click_track(&mut s, "click");
    route(&mut s, t, c);
    settle(&mut s);
    let live = render(&s, &dir, "live.wav");
    assert!(!hits(&live).is_empty());
    let rack = |s: &Session| s.table().nodes.keys().any(|k| matches!(k, lm_compile::NodeKey::Rack(id, _) if *id == c));
    assert!(rack(&s), "the live channel has its rack");
    run(&mut s, "track.freeze", "track", t, Some("channel"));
    assert!(!rack(&s), "the frozen one builds none of it");
    let frozen = render(&s, &dir, "frozen.wav");
    let f = s.document().find(c).unwrap().get("freeze").cloned().unwrap();
    let end =
        (f.get("start").and_then(Value::as_int).unwrap() + f.get("frames").and_then(Value::as_int).unwrap()) as usize;
    let cut = (end * 2).min(live.len());
    let first = live[..cut].iter().zip(&frozen[..cut]).position(|(a, b)| a != b);
    assert!(
        first.is_none(),
        "bit for bit inside the file: first difference at {first:?} of {cut}: live {:?} frozen {:?}",
        first.map(|i| live[i]),
        first.map(|i| frozen[i])
    );
    let tail = live[cut..].iter().zip(&frozen[cut..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(tail <= 1.0e-5, "past the file: under -100 dBFS: {tail}");
}

#[test]
fn a_frozen_track_and_strip_release_their_processors() {
    use std::sync::atomic::Ordering::SeqCst;
    let dir = TempDir::new("freeze-memory");
    let mut s = new_session(&dir);
    s.create(dir.join("song")).expect("create");
    let (c, _) = add_strip_of(&mut s, "countedfx");
    let t = add_click_track(&mut s, "counted");
    route(&mut s, t, c);
    settle(&mut s);
    assert_eq!((LIVE_INSTRUMENTS.load(SeqCst), LIVE_INSERTS.load(SeqCst)), (1, 1), "built and alive");
    // the track alone: its instrument goes, the insert stays
    run(&mut s, "track.freeze", "track", t, Some("pre"));
    for _ in 0..200 {
        s.pump();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(LIVE_INSTRUMENTS.load(SeqCst), 0, "the frozen instrument is dropped, not parked");
    assert_eq!(LIVE_INSERTS.load(SeqCst), 1);
    run(&mut s, "track.unfreeze", "track", t, None);
    assert_eq!(LIVE_INSTRUMENTS.load(SeqCst), 1, "built again from the untouched state");
    // with its channel: the strip goes too
    run(&mut s, "track.freeze", "track", t, Some("channel"));
    for _ in 0..200 {
        s.pump();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!((LIVE_INSTRUMENTS.load(SeqCst), LIVE_INSERTS.load(SeqCst)), (0, 0), "nothing of the chain is alive");
    run(&mut s, "track.unfreeze", "track", t, None);
    assert_eq!((LIVE_INSTRUMENTS.load(SeqCst), LIVE_INSERTS.load(SeqCst)), (1, 1));
}
