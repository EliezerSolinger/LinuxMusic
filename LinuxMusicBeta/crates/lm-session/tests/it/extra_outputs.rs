//! An effect's extra outputs and its MIDI input, end to end: a crossover's band routed to another channel is heard
//! there, and a Filterclavier on a track's channel follows the notes the track plays.

use crate::common;

use common::*;
use lm_base::{Cancel, Label, Progress};
use lm_session::Session;
use lm_session::export::{ExportTarget, export};
use lm_state::{NodeId, PathStep, ROOT, Value};

fn left(path: &std::path::Path) -> Vec<f32> {
    let mut r = lm_sys_sndfile::Reader::open(path).expect("open");
    let mut buf = vec![0.0f32; r.info().frames as usize * 2];
    let n = r.read_f32(&mut buf).expect("read");
    buf.truncate(n * 2);
    buf.iter().step_by(2).copied().collect()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |p, v| p.max(v.abs()))
}

/// The peak of the master, past the first quarter of a second (the filters have settled)
fn heard(s: &Session, dir: &TempDir, name: &str) -> f32 {
    let path = dir.join(name);
    export(s.export_job(), &ExportTarget::wav(path.clone()), &Cancel::new(), &Progress::new()).expect("export");
    let l = left(&path);
    peak(&l[l.len().min(12_000)..])
}

/// A project of one sine track (A4, two beats) into the channel `x`, and a second channel `y`, both to the master.
/// Returns (the track, x, y)
fn project(s: &mut Session, dir: &TempDir) -> (NodeId, NodeId, NodeId) {
    s.create(dir.join("project")).expect("create");
    let mut ids = None;
    s.document_mut()
        .transact(Label::new("test"), |e| {
            for key in ["vca", "noise"] {
                e.set(ROOT, &[PathStep::key("mixer"), PathStep::key(key)], Value::bool(false))?;
            }
            let stereo = Value::object([("stereo", Value::bool(true))]);
            let x = e.insert(ROOT, "mixer.channels", 0, stereo.clone())?;
            let y = e.insert(ROOT, "mixer.channels", 1, stereo)?;
            let inst = Value::object([
                ("plugin", Value::text("testsine")),
                ("version", Value::int(2)),
                ("state", Value::empty_object()),
            ]);
            let t = e.insert(ROOT, "tracks", 0, Value::object([("instrument", inst)]))?;
            let it =
                e.insert(t, "items", 0, Value::object([("kind", Value::text("midi")), ("length", Value::int(1920))]))?;
            e.add_note(
                it,
                Value::object([("key", Value::int(69)), ("length", Value::int(1920)), ("velocity", Value::real(1.0)?)]),
            )?;
            ids = Some((t, x, y));
            Ok(())
        })
        .expect("setup");
    let (t, x, y) = ids.expect("ids");
    // the track plays into x
    s.document_mut()
        .transact(Label::new("test.route"), |e| {
            let out = e.find(t).and_then(|n| n.get("outputs").and_then(|l| l.at(0)).and_then(|o| o.get("id").cloned()));
            let out = NodeId::parse(out.and_then(|v| v.as_text().map(str::to_owned)).unwrap_or_default().as_str())?;
            e.set(out, &[PathStep::key("to")], Value::text(x.to_string()))
        })
        .expect("route");
    settle(s);
    (t, x, y)
}

fn insert(s: &mut Session, channel: NodeId, plugin: &str, params: &[(&str, f64)], fields: &[(&str, &str)]) -> NodeId {
    let mut id = None;
    s.document_mut()
        .transact(Label::new("test.insert"), |e| {
            let mut p = Value::empty_object();
            for (k, v) in params {
                p = p.with(k, Value::real(*v)?);
            }
            let mut state = Value::empty_object().with("params", p);
            for (k, v) in fields {
                state = state.with(k, Value::text(*v));
            }
            let node = Value::object([("plugin", Value::text(plugin)), ("version", Value::int(1)), ("state", state)]);
            id = Some(e.insert(channel, "inserts", 0, node)?);
            Ok(())
        })
        .expect("insert");
    settle(s);
    id.expect("insert")
}

fn set(s: &mut Session, id: NodeId, key: &str, v: Value) {
    s.document_mut().transact(Label::new("test"), |e| e.set(id, &[PathStep::key(key)], v)).expect("set");
    settle(s);
}

/// A band send of the channel `owner`: the insert's port to the channel `to`
fn band_send(s: &mut Session, owner: NodeId, insert: NodeId, port: &str, to: NodeId) -> Result<NodeId, String> {
    let mut id = None;
    s.document_mut()
        .transact(Label::new("test.send"), |e| {
            let send = Value::object([
                ("to", Value::text(to.to_string())),
                ("source", Value::text(insert.to_string())),
                ("sourcePort", Value::text(port)),
            ]);
            id = Some(e.insert(owner, "sends", 0, send)?);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    settle(s);
    Ok(id.expect("send"))
}

/// The crossover at 2 kHz splits the 440 Hz sine into a low band (all of it) and a high band (next to nothing). With
/// the channel's fader down, only a band that is sent elsewhere is heard, and it is heard on the channel it is sent to
#[test]
fn a_band_output_sent_to_a_channel_is_heard_there() {
    let dir = TempDir::new("bands");
    let mut s = session(&dir);
    let (_, x, y) = project(&mut s, &dir);
    let xover = insert(&mut s, x, "calf-xover2band", &[("freq0", 2000.0)], &[("mode", "lr4")]);
    // the crossover's main output (the sum of the bands) is the channel's: heard
    let through = heard(&s, &dir, "through.wav");
    assert!(through > 0.05, "the sum of the bands passes the channel: {through}");
    // the fader down: nothing of the channel is heard
    set(&mut s, x, "volume", Value::real(0.0).expect("r"));
    assert!(heard(&s, &dir, "silent.wav") < 1.0e-4, "the channel is silent with its fader down");
    // the low band to y: heard (y's fader is at unity; the band is not the channel's, so the fader of x does not hold it)
    let low = band_send(&mut s, x, xover, "band1", y).expect("a send from the band");
    let low_heard = heard(&s, &dir, "low.wav");
    assert!(low_heard > 0.5 * through, "the low band is heard on the other channel: {low_heard} against {through}");
    // the high band instead: next to nothing of a 440 Hz sine
    s.document_mut().transact(Label::new("test.rm"), |e| e.remove(low)).expect("remove");
    settle(&mut s);
    band_send(&mut s, x, xover, "band2", y).expect("a send from the other band");
    let high_heard = heard(&s, &dir, "high.wav");
    assert!(high_heard < 0.05 * through, "the high band of a low tone is nearly silent: {high_heard}");
}

/// A send names an output port the insert's plugin declares, and an insert of its own channel
#[test]
fn a_band_send_must_name_a_real_port_of_an_insert_of_its_channel() {
    let dir = TempDir::new("badport");
    let mut s = session(&dir);
    let (_, x, y) = project(&mut s, &dir);
    let xover = insert(&mut s, x, "calf-xover2band", &[], &[]);
    let eq = insert(&mut s, y, "calf-xover2band", &[], &[]);
    assert!(band_send(&mut s, x, xover, "band9", y).is_err(), "no such port");
    assert!(band_send(&mut s, x, eq, "band1", y).is_err(), "an insert of another channel");
    assert!(band_send(&mut s, x, xover, "band1", y).is_ok());
}

/// A band that goes to a channel that leads back is a loop: refused
#[test]
fn a_band_send_that_makes_a_loop_is_refused() {
    let dir = TempDir::new("loop");
    let mut s = session(&dir);
    let (_, x, y) = project(&mut s, &dir);
    // y feeds x, then x's band to y would loop
    set(&mut s, y, "output", Value::text(x.to_string()));
    let xover = insert(&mut s, x, "calf-xover2band", &[], &[]);
    assert!(band_send(&mut s, x, xover, "band1", y).is_err(), "a loop");
}

/// A Filterclavier on the channel a track plays into follows the track's notes: with TRANSPOSE up 36 the cutoff of the
/// A4 the track plays is at 3.5 kHz and the tone passes, where the filter that hears no note sits at note -1 + 36
/// (61 Hz) and holds the tone back. The notes reach the channels the track's outputs go to, and no further: the same
/// filter on the channel after that one hears none
#[test]
fn a_filterclavier_follows_the_notes_of_the_track_that_plays_into_its_channel() {
    let dir = TempDir::new("clavier");
    let mut s = session(&dir);
    let (_, x, y) = project(&mut s, &dir);
    let dry = heard(&s, &dir, "dry.wav");
    assert!(dry > 0.05, "the track is heard: {dry}");
    let params = [("transpose", 36.0), ("maxres", 0.707), ("inertia", 5.0)];
    let fields = [("mode", "24db_oct_lowpass")];
    let clavier = insert(&mut s, x, "calf-filterclavier", &params, &fields);
    let followed = heard(&s, &dir, "followed.wav");
    assert!(followed > 0.6 * dry, "the cutoff follows the note: {followed} against {dry}");
    // the filter on the channel after (x goes to y, the filter moves to y): the track does not play into y
    set(&mut s, x, "output", Value::text(y.to_string()));
    s.document_mut().transact(Label::new("test.rm"), |e| e.remove(clavier)).expect("remove");
    settle(&mut s);
    insert(&mut s, y, "calf-filterclavier", &params, &fields);
    let unfollowed = heard(&s, &dir, "unfollowed.wav");
    assert!(
        unfollowed < 0.15 * dry,
        "no note reaches a channel the track does not play into: {unfollowed} against {dry}"
    );
}
