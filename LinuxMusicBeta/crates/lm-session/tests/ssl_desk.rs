//! The 4000 G desk through the engine (exports): VCA groups, FX sends and the channel EQ, in the analog and digital modes

mod common;

use common::*;
use lm_base::{Cancel, Label, Progress};
use lm_session::Session;
use lm_session::export::{ExportTarget, export};
use lm_state::{NodeId, PathStep, ROOT, Value};

fn stereo(path: &std::path::Path) -> (Vec<f32>, Vec<f32>) {
    let mut r = lm_sys_sndfile::Reader::open(path).expect("open");
    let mut buf = vec![0.0f32; r.info().frames as usize * 2];
    let n = r.read_f32(&mut buf).expect("read");
    buf.truncate(n * 2);
    (buf.iter().step_by(2).copied().collect(), buf.iter().skip(1).step_by(2).copied().collect())
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |p, v| p.max(v.abs()))
}

/// A digital desk: a sine track into a hard-left channel, into the channel under test `c`
fn setup(s: &mut Session, dir: &TempDir, mode: &str) -> NodeId {
    s.create(dir.join("desk")).expect("create");
    let mut ch = None;
    let mut track = None;
    let mut src = None;
    s.document_mut()
        .transact(Label::new("test"), |e| {
            e.set(ROOT, &[PathStep::key("mixer"), PathStep::key("mode")], Value::text(mode))?;
            // The channel under test receives a hard-left channel (the pan before it)
            let c = e.insert(ROOT, "mixer.channels", 0, Value::empty_object())?;
            let left = e.insert(ROOT, "mixer.channels", 1, Value::object([("pan", Value::real(-1.0)?)]))?;
            e.set(left, &[PathStep::key("output")], Value::text(c.to_string()))?;
            src = Some(left);
            let inst = Value::object([
                ("plugin", Value::text("testsine")),
                ("version", Value::int(2)),
                ("state", Value::empty_object()),
            ]);
            let t = e.insert(ROOT, "tracks", 0, Value::object([("instrument", inst)]))?;
            let it =
                e.insert(t, "items", 0, Value::object([("kind", Value::text("midi")), ("length", Value::int(960))]))?;
            e.add_note(
                it,
                Value::object([("key", Value::int(69)), ("length", Value::int(960)), ("velocity", Value::real(1.0)?)]),
            )?;
            track = Some(t);
            ch = Some(c);
            Ok(())
        })
        .expect("setup");
    let (c, t) = (ch.expect("channel"), track.expect("track"));
    s.document_mut()
        .transact(Label::new("test.route"), |e| {
            let out = e.find(t).and_then(|n| n.get("outputs").and_then(|l| l.at(0)).and_then(|o| o.get("id").cloned()));
            let out = NodeId::parse(out.and_then(|v| v.as_text().map(str::to_owned)).unwrap_or_default().as_str())?;
            e.set(out, &[PathStep::key("to")], Value::text(src.map(|x| x.to_string()).unwrap_or_default()))
        })
        .expect("route");
    settle(s);
    c
}

fn render(s: &Session, dir: &TempDir, name: &str) -> (Vec<f32>, Vec<f32>) {
    let path = dir.join(name);
    export(s.export_job(), &ExportTarget::wav(path.clone()), &Cancel::new(), &Progress::new()).expect("export");
    stereo(&path)
}

fn set(s: &mut Session, id: NodeId, key: &str, v: Value) {
    s.document_mut().transact(Label::new("test"), |e| e.set(id, &[PathStep::key(key)], v)).expect("set");
    settle(s);
}

fn set_path(s: &mut Session, id: NodeId, path: &[&str], v: Value) {
    let steps: Vec<PathStep> = path.iter().map(|k| PathStep::key(k)).collect();
    s.document_mut().transact(Label::new("test"), |e| e.set(id, &steps, v)).expect("set");
    settle(s);
}

fn real(v: f64) -> Value {
    Value::real(v).expect("finite")
}

/// A VCA master multiplies the fader of each channel of its group: 0.5 halves, its mute silences, no group is untouched
#[test]
fn a_vca_master_scales_its_groups_channels() {
    let dir = TempDir::new("vca");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "digital");
    let (l0, _) = render(&s, &dir, "plain.wav");
    assert!(peak(&l0) > 0.1);
    // The master's group 1 at 0.5, but the channel is in no group yet
    set_path(&mut s, lm_doc::MASTER, &["vca1"], real(0.5));
    let (l, _) = render(&s, &dir, "no-group.wav");
    assert!((peak(&l) / peak(&l0) - 1.0).abs() < 1e-3, "no group");
    set_path(&mut s, c, &["vca"], Value::int(1));
    let (l, _) = render(&s, &dir, "half.wav");
    assert!((peak(&l) / peak(&l0) - 0.5).abs() < 0.01, "half: {}", peak(&l) / peak(&l0));
    // dB add: the fader at 0.5 and the VCA at 0.5 make 0.25
    set_path(&mut s, c, &["volume"], real(0.5));
    let (l, _) = render(&s, &dir, "quarter.wav");
    assert!((peak(&l) / peak(&l0) - 0.25).abs() < 0.01, "quarter");
    set_path(&mut s, lm_doc::MASTER, &["vcaMute1"], Value::bool(true));
    let (l, _) = render(&s, &dir, "muted.wav");
    assert!(peak(&l) < 1e-6, "muted");
}

/// FX 1 send: the return marked `fx` 1 gets the channel at the send's level, post-fader unless PRE
#[test]
fn an_fx_send_reaches_its_return() {
    let dir = TempDir::new("fx");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "digital");
    let mut ret = None;
    s.document_mut()
        .transact(Label::new("test.return"), |e| {
            ret = Some(e.insert(
                ROOT,
                "mixer.channels",
                0,
                Value::object([("return", Value::bool(true)), ("fx", Value::int(1))]),
            )?);
            Ok(())
        })
        .expect("return");
    settle(&mut s);
    let (l0, _) = render(&s, &dir, "plain.wav");
    set_path(&mut s, c, &["fx1"], real(1.0));
    let (l, _) = render(&s, &dir, "fx.wav");
    // the dry signal plus the same again through the return
    assert!((peak(&l) / peak(&l0) - 2.0).abs() < 0.02, "fx: {}", peak(&l) / peak(&l0));
    // post-fader: the fader at 0 silences the send; PRE keeps it
    set_path(&mut s, c, &["volume"], real(0.0));
    let (l, _) = render(&s, &dir, "post.wav");
    assert!(peak(&l) < 1e-6, "post");
    set_path(&mut s, c, &["fxPre1"], Value::bool(true));
    let (l, _) = render(&s, &dir, "pre.wav");
    assert!((peak(&l) / peak(&l0) - 1.0).abs() < 0.02, "pre: {}", peak(&l) / peak(&l0));
    assert!(ret.is_some());
}

/// The EQ through the whole engine: a +12 dB bell on the test tone (A 440) and EQ IN
#[test]
fn the_channel_eq_acts_through_the_engine() {
    let dir = TempDir::new("eq");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "analog");
    // the fader down, as on a desk: boosted 12 dB at full level the tone would meet the master's op-amp's rail
    // (19 dB over 0 VU)
    set_path(&mut s, c, &["volume"], real(0.25));
    let (l0, _) = render(&s, &dir, "plain.wav");
    set_path(&mut s, c, &["rack", "eq", "lmfFreq"], real(440.0));
    set_path(&mut s, c, &["rack", "eq", "lmfGain"], real(12.0));
    let (l, _) = render(&s, &dir, "bell.wav");
    let gain = peak(&l) / peak(&l0);
    assert!((gain - 3.98).abs() < 0.5, "bell: {gain}");
    set_path(&mut s, c, &["rack", "eq", "on"], Value::bool(false));
    let (l, _) = render(&s, &dir, "in-off.wav");
    assert!((peak(&l) / peak(&l0) - 1.0).abs() < 0.02, "EQ IN off");
    // PRE EQ does not change a linear chain
    set_path(&mut s, c, &["rack", "eq", "on"], Value::bool(true));
    set_path(&mut s, c, &["rack", "dynamics", "preEq"], Value::bool(true));
    let (l, _) = render(&s, &dir, "pre-eq.wav");
    assert!((peak(&l) / peak(&l0) - gain).abs() < 0.1, "pre eq: {}", peak(&l) / peak(&l0));
}

/// `mixer.vca.group` puts the channels in a group (0: the first free one), in one undo step
#[test]
fn the_vca_action_groups_channels() {
    let dir = TempDir::new("vca-action");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "digital");
    let params = Value::object([("channels", Value::list([Value::text(c.to_string())])), ("group", Value::int(0))]);
    s.run_action("mixer.vca.group", &params).expect("action");
    let vca = s.document().find(c).and_then(|n| n.get("vca").and_then(Value::as_int));
    assert_eq!(vca, Some(1));
    let bad = Value::object([("channels", Value::list([Value::text(c.to_string())])), ("group", Value::int(9))]);
    assert!(s.run_action("mixer.vca.group", &bad).is_err());
}

/// The sound of the VCAs (`mixer.vca`, I-23.12): off, the analog desk renders as it did; on, the gain cells color the
/// signal very little (the 2150 series' figures: thousandths of a percent near unity gain), the same on every
/// render, and more with the fader far from unity; the digital desk has none
#[test]
fn the_vca_sound_colors_the_analog_desk_only() {
    let dir = TempDir::new("vca-sound");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "analog");
    // a new project has it on
    assert_eq!(s.document().root().get("mixer").and_then(|m| m.get("vca")).and_then(Value::as_bool), Some(true));
    // what the cells add, relative to the signal, with the channel's fader at `volume`
    let mut added = |s: &mut Session, volume: f64, name: &str| {
        set_path(s, c, &["volume"], real(volume));
        set_path(s, ROOT, &["mixer", "vca"], Value::bool(false));
        let (off, _) = render(s, &dir, &format!("{name}-off.wav"));
        set_path(s, ROOT, &["mixer", "vca"], Value::bool(true));
        let (on, _) = render(s, &dir, &format!("{name}-on.wav"));
        let (again, _) = render(s, &dir, &format!("{name}-again.wav"));
        assert_eq!(on, again, "the same on every render");
        let n = off.len().min(on.len());
        let diff = off[..n].iter().zip(&on[..n]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!((peak(&on) / peak(&off) - 1.0).abs() < 0.005, "the level does not move");
        diff / peak(&off)
    };
    let unity = added(&mut s, 1.0, "unity");
    assert!(unity > 1e-6, "the cells add something: {unity}");
    assert!(unity < 0.005, "and very little: {unity}");
    // the fader 20 dB down: its cell works far from unity and distorts several times more
    let down = added(&mut s, 0.1, "down");
    assert!(down > 1.3 * unity, "more with the fader down: {down} against {unity}");
    assert!(down < 0.02, "still little: {down}");
    // the desk's noise has its own switch (on in a new project): the cells' hiss, far under the signal, the same
    // on every render, and there with the VCAs' sound off too
    assert_eq!(s.document().root().get("mixer").and_then(|m| m.get("noise")).and_then(Value::as_bool), Some(true));
    set_path(&mut s, c, &["volume"], real(1.0));
    set_path(&mut s, ROOT, &["mixer", "vca"], Value::bool(false));
    let (hiss, _) = render(&s, &dir, "hiss.wav");
    let (hiss_again, _) = render(&s, &dir, "hiss-again.wav");
    assert_eq!(hiss, hiss_again);
    set_path(&mut s, ROOT, &["mixer", "noise"], Value::bool(false));
    let (clean, _) = render(&s, &dir, "clean.wav");
    let n = hiss.len().min(clean.len());
    let noise = hiss[..n].iter().zip(&clean[..n]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(noise > 1e-8 && noise < 1e-4, "the hiss: {noise}");
    set_path(&mut s, ROOT, &["mixer", "noise"], Value::bool(true));
    set_path(&mut s, ROOT, &["mixer", "vca"], Value::bool(true));
    set_path(&mut s, ROOT, &["mixer", "mode"], Value::text("digital"));
    let (digital_on, _) = render(&s, &dir, "digital-on.wav");
    set_path(&mut s, ROOT, &["mixer", "vca"], Value::bool(false));
    set_path(&mut s, ROOT, &["mixer", "noise"], Value::bool(false));
    let (digital_off, _) = render(&s, &dir, "digital-off.wav");
    assert_eq!(digital_on, digital_off, "the digital desk has no VCA and no noise");
}

/// Two channels in one VCA group follow the same master
#[test]
fn two_channels_share_a_vca_group() {
    let dir = TempDir::new("vca-two");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "digital");
    let other = s
        .document()
        .root()
        .get("mixer")
        .and_then(|m| m.get("channels"))
        .and_then(|l| l.at(1))
        .and_then(|v| v.get("id").and_then(Value::as_text).map(str::to_owned))
        .expect("the source channel");
    let other = NodeId::parse(&other).expect("id");
    let (l0, _) = render(&s, &dir, "plain.wav");
    set_path(&mut s, c, &["vca"], Value::int(1));
    set_path(&mut s, other, &["vca"], Value::int(1));
    set_path(&mut s, lm_doc::MASTER, &["vca1"], real(0.5));
    let (l, _) = render(&s, &dir, "both.wav");
    // the source goes through both channels: the master halves each
    assert!((peak(&l) / peak(&l0) - 0.25).abs() < 0.01, "both: {}", peak(&l) / peak(&l0));
}

/// The analog desk's channels are mono, as the 4000's (I-23.13): what reaches one is summed, processed as one signal
/// and placed by the pan at equal power; marked `stereo`, it is the stereo channel it was; the digital desk does
/// not read the mark
#[test]
fn an_analog_channel_is_mono_unless_marked_stereo() {
    let dir = TempDir::new("mono");
    let mut s = session(&dir);
    // (the hiss of each cell is its own: off, to compare the sides sample by sample)
    let c = setup(&mut s, &dir, "analog");
    set_path(&mut s, ROOT, &["mixer", "noise"], Value::bool(false));
    // the source is hard left, and comes out in the middle: the same on both sides
    let (l, r) = render(&s, &dir, "mono.wav");
    assert!(peak(&l) > 0.01);
    assert_eq!(l, r, "one signal, in the middle");
    let centre = peak(&l);
    // the pan places it: all of it on one side, 3 dB over each side of the middle
    set_path(&mut s, c, &["pan"], real(-1.0));
    let (l, r) = render(&s, &dir, "left.wav");
    assert!(peak(&r) < 1e-6 * peak(&l), "nothing on the right: {}", peak(&r));
    assert!((peak(&l) / centre - 2f32.sqrt()).abs() < 0.01, "equal power: {}", peak(&l) / centre);
    set_path(&mut s, c, &["pan"], real(0.0));
    // marked stereo: the hard-left source stays on the left, whole (it was halved by the sum to mono)
    set_path(&mut s, c, &["stereo"], Value::bool(true));
    let (l, r) = render(&s, &dir, "stereo.wav");
    assert!(peak(&r) < 1e-6 * peak(&l), "stereo keeps the sides: {}", peak(&r));
    assert!((peak(&l) / centre - 2.0 * 2f32.sqrt()).abs() < 0.03, "whole: {}", peak(&l) / centre);
    // the digital desk's channels are stereo with or without the mark
    set_path(&mut s, c, &["stereo"], Value::bool(false));
    set_path(&mut s, ROOT, &["mixer", "mode"], Value::text("digital"));
    let (l, r) = render(&s, &dir, "digital.wav");
    assert!(peak(&l) > 0.01 && peak(&r) < 1e-6 * peak(&l), "digital: {}", peak(&r));
}

/// The stereo module's own controls (I-23.14, the SL 611S), through the engine: the input section's switches and
/// the IMAGE section act on a channel marked stereo, and a mono channel does not read them
#[test]
fn the_stereo_modules_input_and_image_sections() {
    let dir = TempDir::new("stereo-module");
    let mut s = session(&dir);
    let c = setup(&mut s, &dir, "analog");
    set_path(&mut s, ROOT, &["mixer", "noise"], Value::bool(false));
    set_path(&mut s, ROOT, &["mixer", "vca"], Value::bool(false));
    set_path(&mut s, c, &["stereo"], Value::bool(true));
    // the source is hard left
    let (l0, r0) = render(&s, &dir, "plain.wav");
    let whole = peak(&l0);
    assert!(whole > 0.01 && peak(&r0) < 1e-6 * whole);
    // MONO L: the left input on both sides; MONO R: the (silent) right one
    set_path(&mut s, c, &["monoLeft"], Value::bool(true));
    let (l, r) = render(&s, &dir, "mono-l.wav");
    assert!((peak(&l) / whole - 1.0).abs() < 0.01 && (peak(&r) / whole - 1.0).abs() < 0.01, "MONO L");
    set_path(&mut s, c, &["monoLeft"], Value::bool(false));
    set_path(&mut s, c, &["monoRight"], Value::bool(true));
    let (l, r) = render(&s, &dir, "mono-r.wav");
    assert!(peak(&l) < 1e-6 * whole && peak(&r) < 1e-6 * whole, "MONO R");
    set_path(&mut s, c, &["monoRight"], Value::bool(false));
    // Ø L turns the left input over
    set_path(&mut s, c, &["phaseLeft"], Value::bool(true));
    let (l, _) = render(&s, &dir, "phase-l.wav");
    let n = l.len().min(l0.len());
    assert!(l[..n].iter().zip(&l0[..n]).all(|(a, b)| (a + b).abs() < 1e-4 * whole.max(1.0)), "Ø L");
    set_path(&mut s, c, &["phaseLeft"], Value::bool(false));
    // IMAGE, out of circuit until IN: the width at its detent is mono, reversed trades the sides
    set_path(&mut s, c, &["imageWidth"], real(0.0));
    let (_, r) = render(&s, &dir, "image-out.wav");
    assert!(peak(&r) < 1e-6 * whole, "IMAGE is out");
    set_path(&mut s, c, &["imageIn"], Value::bool(true));
    let (l, r) = render(&s, &dir, "image-mono.wav");
    assert!((peak(&l) / whole - 0.5).abs() < 0.01 && (peak(&r) / whole - 0.5).abs() < 0.01, "mono image");
    // IMAGE PAN places the mono image: all of it on the right
    set_path(&mut s, c, &["imagePan"], real(1.0));
    let (l, r) = render(&s, &dir, "image-pan.wav");
    assert!(peak(&l) < 1e-4 * whole && (peak(&r) / whole - 0.5 * 2f32.sqrt()).abs() < 0.01, "image pan");
    set_path(&mut s, c, &["imagePan"], real(0.0));
    set_path(&mut s, c, &["imageWidth"], real(-1.0));
    let (l, r) = render(&s, &dir, "image-reverse.wav");
    assert!(peak(&l) < 1e-4 * whole && (peak(&r) / whole - 1.0).abs() < 0.01, "reversed");
    // a mono channel has no stereo module: the same switches left on do nothing
    set_path(&mut s, c, &["stereo"], Value::bool(false));
    let (a, _) = render(&s, &dir, "mono-with.wav");
    for key in ["imageIn"] {
        set_path(&mut s, c, &[key], Value::bool(false));
    }
    let (b, _) = render(&s, &dir, "mono-without.wav");
    assert_eq!(a, b, "a mono channel does not read them");
}
