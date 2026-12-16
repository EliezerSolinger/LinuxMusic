//! The key input of the program's own effects, through the session: a send routed to an insert's `sidechain` port
//! (what the mixer's "Sidechain input from" menu makes) is what the noise gate hears as its key, and the export plays
//! it: no send, the gate opens on its own program; a send from a silent channel, it stays shut; a send from a
//! channel that sounds (its fader down: the send is taken before it), it opens.

use crate::common;

use common::*;
use lm_base::{Cancel, Label, Progress};
use lm_session::Session;
use lm_session::export::{ExportTarget, export};
use lm_state::{NodeId, PathStep, ROOT, Value};

fn peak_of(s: &Session, dir: &TempDir, name: &str) -> f32 {
    let path = dir.join(name);
    export(s.export_job(), &ExportTarget::wav(path.clone()), &Cancel::new(), &Progress::new()).expect("export");
    let mut r = lm_sys_sndfile::Reader::open(&path).expect("open");
    let mut buf = vec![0.0f32; r.info().frames as usize * r.info().channels];
    let n = r.read_f32(&mut buf).expect("read");
    buf.truncate(n * r.info().channels);
    buf.iter().fold(0.0f32, |p, v| p.max(v.abs()))
}

fn id_text(id: NodeId) -> Value {
    Value::text(id.to_string())
}

/// A sine track (a held note), its output not yet routed
fn sine_track(e: &mut lm_doc::Edit<'_>, index: usize) -> lm_base::Result<NodeId> {
    let inst = Value::object([
        ("plugin", Value::text("testsine")),
        ("version", Value::int(2)),
        ("state", Value::empty_object()),
    ]);
    let t = e.insert(ROOT, "tracks", index, Value::object([("instrument", inst)]))?;
    let it = e.insert(t, "items", 0, Value::object([("kind", Value::text("midi")), ("length", Value::int(1920))]))?;
    e.add_note(
        it,
        Value::object([("key", Value::int(69)), ("length", Value::int(1920)), ("velocity", Value::real(1.0)?)]),
    )?;
    Ok(t)
}

/// The track's output goes to channel `c`
fn route(e: &mut lm_doc::Edit<'_>, t: NodeId, c: NodeId) -> lm_base::Result<()> {
    let out = e.find(t).and_then(|n| n.get("outputs").and_then(|l| l.at(0)).and_then(|o| o.get("id").cloned()));
    let out = NodeId::parse(out.and_then(|v| v.as_text().map(str::to_owned)).unwrap_or_default().as_str())?;
    e.set(out, &[PathStep::key("to")], id_text(c))
}

#[test]
fn a_send_to_the_sidechain_port_is_the_key_the_noise_gate_hears() {
    let dir = TempDir::new("sidechain");
    let mut config = config(&dir);
    let mut all: Vec<&'static lm_plugin::Descriptor> = vec![&lm_plugins_testsine::DESCRIPTOR];
    all.extend(lm_plugins_effects::ALL.iter().copied());
    config.registry = lm_plugin::Registry::new(&all).expect("registry");
    let mut s = Session::new(config).expect("session");
    s.create(dir.join("sc")).expect("create");
    let (mut gate, mut silent, mut loud, mut main) = (None, None, None, None);
    let mut tracks = None;
    s.document_mut()
        .transact(Label::new("test"), |e| {
            for key in ["vca", "noise"] {
                e.set(ROOT, &[PathStep::key("mixer"), PathStep::key(key)], Value::bool(false))?;
            }
            let stereo = Value::object([("stereo", Value::bool(true))]);
            let c = e.insert(ROOT, "mixer.channels", 0, stereo.clone())?;
            // a threshold far down: the program itself opens the gate; a full gate when shut
            let params = Value::object([("threshold", Value::real(-60.0)?), ("range", Value::real(90.0)?)]);
            let state = Value::object([("params", params)]);
            let p = Value::object([("plugin", Value::text("noisegate")), ("version", Value::int(1)), ("state", state)]);
            gate = Some(e.insert(c, "inserts", 0, p)?);
            // the silent source: a channel with nothing in it
            silent = Some(e.insert(ROOT, "mixer.channels", 1, stereo)?);
            // the loud source: a channel with a sine, its fader down (so it adds nothing to the mix)
            let quiet = Value::object([("stereo", Value::bool(true)), ("volume", Value::real(0.0)?)]);
            let k = e.insert(ROOT, "mixer.channels", 2, quiet)?;
            loud = Some(k);
            main = Some(c);
            tracks = Some((sine_track(e, 0)?, sine_track(e, 1)?));
            Ok(())
        })
        .expect("setup");
    let (t0, t1) = tracks.expect("tracks");
    let (main, loud_c) = (main.expect("main"), loud.expect("loud"));
    s.document_mut()
        .transact(Label::new("test.route"), |e| {
            route(e, t0, main)?;
            route(e, t1, loud_c)
        })
        .expect("route");
    settle(&mut s);
    let (gate, silent, loud) = (gate.expect("gate"), silent.expect("silent"), loud.expect("loud"));
    let own = peak_of(&s, &dir, "own.wav");
    assert!(own > 0.05, "no send: the gate opens on its own program: {own}");
    let send = |s: &mut Session, from: NodeId| -> NodeId {
        let mut id = None;
        s.document_mut()
            .transact(Label::new("test.send"), |e| {
                let send = Value::object([
                    ("to", id_text(gate)),
                    ("port", Value::text("sidechain")),
                    ("pre", Value::bool(true)),
                ]);
                id = Some(e.insert(from, "sends", 0, send)?);
                Ok(())
            })
            .expect("send");
        settle(s);
        id.expect("send id")
    };
    let to_silent = send(&mut s, silent);
    let shut = peak_of(&s, &dir, "silent-key.wav");
    assert!(shut < own * 0.01, "the key is silent: the gate stays shut: {shut} against {own}");
    // the silent source's send away, the loud source's in
    s.document_mut().transact(Label::new("test.unsend"), |e| e.remove(to_silent)).expect("remove");
    settle(&mut s);
    send(&mut s, loud);
    let open = peak_of(&s, &dir, "loud-key.wav");
    assert!(open > own * 0.9, "the key sounds: the gate opens: {open} against {own}");
}
