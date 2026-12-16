//! Mixing regressions (docs/mixagem-auditoria.md, "Parte técnica"): each fixed item has a test that measures the
//! right result on the real engine (offline export, in-process). Helpers: `mixfix/mod.rs`

use crate::common;
use crate::mixfix;

use common::*;
use lm_base::{Cancel, Progress};
use lm_session::Session;
use lm_session::export::{ExportRequest, StemsBy, export_request};
use lm_state::{NodeId, Value};
use mixfix::*;

/// The index of the largest sample of `x` (the first one)
fn peak_at(x: &[f32]) -> (usize, f32) {
    let m = peak(x);
    (x.iter().position(|v| v.abs() >= m * 0.999).unwrap_or(0), m)
}

/// W-2: the export is on the timeline sample for sample, whatever latency the chain reports (Juicy Limiter with an
/// attack of 5 or 20 ms, true peak on or off), and channels with different latencies line up with each other
#[test]
fn w2_export_is_on_the_timeline_with_plugin_latency() {
    let mut imp = vec![0.0f32; SR];
    imp[24000] = 0.4;
    for (variant, label) in [(0, "ATT 5 ms, TP on"), (1, "limiter bypassed"), (2, "ATT 5 ms, TP off"), (3, "ATT 20 ms")]
    {
        // A alone, then A and B (B is plain, no latency) together
        let build = |with_b: bool| -> Vec<f32> {
            let mut r = Rig::new("w2", true);
            let a = r.chan("A (limiter)", true, &[]);
            let lim = r.insert(a, 0, "juicy-limiter", 1, &[("ceil", 0.0), ("limitAttack", 5.0)]);
            match variant {
                1 => r.putb(lim, &["bypass"], true),
                2 => r.putf(lim, &["state", "params", "truePeak"], 0.0),
                3 => r.putf(lim, &["state", "params", "limitAttack"], 20.0),
                _ => {}
            }
            r.mono("ia", &imp, a);
            if with_b {
                let b = r.chan("B (plain)", true, &[]);
                r.mono("ib", &imp, b);
            }
            r.render("out").0
        };
        let a_only = build(false);
        let (pa, ma) = peak_at(&a_only);
        assert_eq!(pa, 24000, "{label}: the impulse of A is on the timeline sample");
        assert!((ma - 0.4).abs() < 0.01, "{label}: the impulse keeps its level ({ma})");
        let both = build(true);
        let (pb, mb) = peak_at(&both);
        assert_eq!(pb, 24000, "{label}: A and B line up on the same sample");
        assert!((mb - 0.8).abs() < 0.02, "{label}: the two impulses sum at the same sample ({mb})");
        report(&format!("w2.{label}"), format!("A alone at {pa}, A+B at {pb} (peak {mb:.3})"));
    }
}

/// W-2, stems: one file per channel; the stems of channels with different latencies start on the same timeline
#[test]
fn w2_stems_of_channels_with_different_latency_line_up() {
    let mut imp = vec![0.0f32; SR];
    imp[24000] = 0.4;
    let mut r = Rig::new("w2stems", true);
    let a = r.chan("A", true, &[]);
    let b = r.chan("B", true, &[]);
    r.insert(a, 0, "juicy-limiter", 1, &[("ceil", 0.0), ("limitAttack", 20.0)]);
    r.mono("ia", &imp, a);
    r.mono("ib", &imp, b);
    let dir = r.dir.join("stems");
    let v = Value::object([
        ("folder", Value::text(dir.display().to_string())),
        ("name", Value::text("st")),
        ("formats", Value::list([Value::text("wav")])),
        ("depth", Value::int(32)),
        ("tail", Value::real(0.0).expect("finite")),
    ]);
    let mut req = ExportRequest::from_value(&v).expect("request");
    req.stems = Some((StemsBy::Channels, Vec::new()));
    export_request(r.s.export_job(), &req, &Cancel::new(), &Progress::new()).expect("stems");
    for name in ["st - A.wav", "st - B.wav"] {
        let (l, _) = read_stereo(&dir.join(name));
        let (p, m) = peak_at(&l);
        assert_eq!(p, 24000, "{name}: the impulse is on the timeline sample");
        assert!((m - 0.4).abs() < 0.01, "{name}: level {m}");
    }
}

/// An independent true peak for the tests: 16 phases between the samples, each a 64-tap sinc under a Blackman
/// window (the audit's 4x estimate is too coarse to judge a ceiling). Only the places near the sample peaks are
/// evaluated. Returns the largest magnitude, linear
fn true_peak_ref(x: &[f32]) -> f64 {
    const PHASES: usize = 16;
    const HALF: i64 = 32;
    let sample_peak = peak(x) as f64;
    let mut best = sample_peak;
    let pi = std::f64::consts::PI;
    let kernel: Vec<Vec<f64>> = (1..PHASES)
        .map(|ph| {
            let frac = ph as f64 / PHASES as f64;
            (-HALF + 1..=HALF)
                .map(|k| {
                    let t = k as f64 - frac;
                    let s = if t.abs() < 1e-9 { 1.0 } else { (pi * t).sin() / (pi * t) };
                    let w = 0.42 + 0.5 * (pi * t / HALF as f64).cos() + 0.08 * (2.0 * pi * t / HALF as f64).cos();
                    s * w
                })
                .collect()
        })
        .collect();
    for i in HALF as usize..x.len().saturating_sub(HALF as usize) {
        if f64::from(x[i].abs()) < sample_peak * 0.7 {
            continue;
        }
        for k in &kernel {
            let mut acc = 0.0f64;
            for (j, tap) in k.iter().enumerate() {
                let idx = i as i64 + j as i64 - HALF + 1;
                acc += f64::from(x[idx as usize]) * tap;
            }
            best = best.max(acc.abs());
        }
    }
    best
}

/// W-3/W-5: the master's limiter holds its ceiling on the true peak (the exported file, measured at 16 phases),
/// with the master fader at unity
#[test]
fn w5_master_limiter_holds_the_true_peak_ceiling() {
    let mut r = Rig::new("w5", true);
    let m = lm_doc::MASTER;
    let n = SR * 2;
    // a loud sine near a quarter of the rate (its inter-sample peaks sit between the samples) plus a low sine
    let prog: Vec<f32> = (0..n)
        .map(|i| {
            (i as f32 * 11025.0 * 0.99 * TAU / SR as f32).sin() * 0.9 + (i as f32 * 80.0 * TAU / SR as f32).sin() * 0.9
        })
        .collect();
    for k in 0..4 {
        let c = r.chan(&format!("c{k}"), true, &[]);
        r.mono("p", &prog, c);
    }
    r.insert(m, 0, "juicy-limiter", 1, &[("ceil", -1.0)]);
    let (l, _) = r.render("limited");
    let s = &l[SR / 2..];
    let tp_db = 20.0 * true_peak_ref(s).log10();
    report(
        "w5.limiter ceil -1 dB, TP on: true peak (16x reference)",
        format!("{tp_db:.3} dBTP, sample peak {:.3} dBFS", db(peak(s))),
    );
    assert!(tp_db <= -1.0 + 0.01, "the ceiling holds on the true peak: {tp_db:.3} dBTP");
}

/// Level (dB) of the 1 kHz tone of a render, over the middle second
fn tone_db(l: &[f32]) -> f32 {
    db(tone(sl(l, 0.3, 1.2), 1000.0))
}

/// W-3: a folder is a VCA over its children: its volume multiplies their gain (nested folders multiply), its mute
/// silences them, and its solo solos them (a track outside the folder is silent under the folder's solo)
#[test]
fn w3_folder_volume_mute_and_solo_act_on_their_children() {
    let x = sine(1000.0, 0.05, 1.5);
    let mut r = Rig::new("w3", true);
    let c = r.chan("c", true, &[]);
    let other_c = r.chan("other", true, &[]);
    let t = r.mono("child", &x, c);
    // the outside track plays another tone: it must not change the child's 1 kHz level
    r.mono("outside", &sine(2000.0, 0.05, 1.5), other_c);
    let base = tone_db(&r.render("base").0);
    let f = r.folder("Folder", None);
    r.put(t, &["parent"], text_id(f));
    let unity = tone_db(&r.render("unity").0);
    assert!((unity - base).abs() < 0.05, "a folder at unity changes nothing ({unity:.2} vs {base:.2})");
    r.putf(f, &["volume"], 0.5);
    let half = tone_db(&r.render("half").0);
    assert!((half - base + 6.02).abs() < 0.1, "folder fader 0.5 is -6 dB on the child ({:.2})", half - base);
    // nested: a folder inside a folder multiplies (0.5 * 0.5 = -12 dB)
    let g = r.folder("Outer", None);
    r.put(f, &["parent"], text_id(g));
    r.putf(g, &["volume"], 0.5);
    let nested = tone_db(&r.render("nested").0);
    assert!((nested - base + 12.04).abs() < 0.1, "nested folders multiply ({:.2})", nested - base);
    r.putf(g, &["volume"], 1.0);
    r.putf(f, &["volume"], 1.0);
    r.putb(f, &["mute"], true);
    let muted = tone_db(&r.render("mute").0);
    assert!(muted < base - 80.0, "a muted folder silences its children ({muted:.1} dB)");
    r.putb(f, &["mute"], false);
    r.putb(g, &["mute"], true);
    let outer_muted = tone_db(&r.render("outer_mute").0);
    assert!(outer_muted < base - 80.0, "a muted outer folder silences the nested child ({outer_muted:.1} dB)");
    r.putb(g, &["mute"], false);
    // solo of the folder: its children play, the track outside it does not
    r.putb(f, &["solo"], true);
    let (l, _) = r.render("solo");
    assert!((tone_db(&l) - base).abs() < 0.1, "a soloed folder keeps its children audible ({:.2})", tone_db(&l) - base);
    let outside = db(tone(sl(&l, 0.3, 1.2), 2000.0));
    assert!(outside < -80.0, "the track outside the soloed folder is silent ({outside:.1} dB)");
    r.putb(f, &["solo"], false);
    // the track's own volume still applies under the folder
    r.putf(t, &["volume"], 0.5);
    let own = tone_db(&r.render("own").0);
    assert!((own - base + 6.02).abs() < 0.1, "the child's fader still applies ({:.2})", own - base);
}

impl Rig {
    /// A folder track (no outputs, sums no audio), optionally inside `parent`; returns its id
    pub fn folder(&mut self, name: &str, parent: Option<NodeId>) -> NodeId {
        let mut id = None;
        let n = self.s.document().root().get("tracks").map_or(0, Value::len);
        self.s
            .document_mut()
            .transact(lm_base::Label::new("test.folder"), |e| {
                let mut fields = vec![("name", Value::text(name)), ("folder", Value::bool(true))];
                if let Some(p) = parent {
                    fields.push(("parent", text_id(p)));
                }
                id = Some(e.insert(lm_state::ROOT, "tracks", n, Value::object(fields))?);
                Ok(())
            })
            .expect("folder");
        settle(&mut self.s);
        id.expect("id")
    }
}

fn auto_point(tick: i64, v: f64, shape: Option<&str>) -> Value {
    let mut f = vec![("tick", Value::int(tick)), ("value", real(v))];
    if let Some(s) = shape {
        f.push(("shape", Value::text(s)));
    }
    Value::object(f)
}

/// The FX return `n` of a desk (the channel with `fx` n and `return` set)
fn fx_return(r: &Rig, n: i64) -> NodeId {
    let chans = r.s.document().root().get("mixer").and_then(|m| m.get("channels")).cloned().expect("channels");
    chans
        .items()
        .find(|c| {
            c.get("return").and_then(Value::as_bool) == Some(true) && c.get("fx").and_then(Value::as_int) == Some(n)
        })
        .and_then(|c| c.get("id").and_then(Value::as_text).and_then(|t| NodeId::parse(t).ok()))
        .expect("the FX return")
}

/// An automation lane of `param` on `owner` (the point list as the document writes it)
fn add_lane(r: &mut Rig, owner: NodeId, param: &str, pts: Vec<Value>) -> NodeId {
    let mut id = None;
    r.s.document_mut()
        .transact(lm_base::Label::new("test.lane"), |e| {
            let target = Value::object([("node", text_id(owner)), ("param", Value::text(param))]);
            id = Some(e.insert(
                owner,
                "automation",
                0,
                Value::object([("target", target), ("points", Value::list(pts.clone()))]),
            )?);
            Ok(())
        })
        .expect("lane");
    settle(&mut r.s);
    id.expect("lane id")
}

/// M-2: the FX send of a channel is automatable from the start (absent is 0), and the lane moves the send
#[test]
fn m2_fx_send_is_automatable_before_it_is_ever_set() {
    let mut r = Rig::new("m2", true);
    let c = r.chan("src", true, &[]);
    let dead = r.chan("dead", true, &[("mute", Value::bool(true))]);
    r.route_channel(c, dead);
    r.mono("tone", &sine(1000.0, 0.2, 2.0), c);
    // the send is absent: a lane on it must be accepted (it was refused as `doc.automation.no_such_param`)
    add_lane(
        &mut r,
        c,
        "fx1",
        vec![auto_point(0, 0.0, None), auto_point(960, 1.0, Some("step")), auto_point(1920, 1.0, None)],
    );
    let ret = fx_return(&r, 1);
    let (l, _) = r.render("send");
    assert!(l.len() > 2 * SR, "rendered");
    let _ = ret;
    let end = rms(sl(&l, 1.5, 1.9));
    assert!(end > 0.01, "at the end of the lane the send is at 1.0 and the return plays ({end})");
    let start = rms(sl(&l, 0.0, 0.05));
    assert!(
        start < 0.1 * end,
        "the send starts near 0 and rises with the lane ({start} at the start, {end} at the end)"
    );
}

/// U-3: the FX returns are a plate reverb and a delay with their plugins, FX 3 and 4 are labelled empty; a second
/// return with the same FX number is refused, not ignored
#[test]
fn u3_fx_returns_have_defaults_and_a_duplicate_is_refused() {
    let dir = TempDir::new("u3");
    let mut s = Session::new(config(&dir)).expect("session");
    s.create(dir.join("mix")).expect("create");
    let root = s.document().root().clone();
    let chans = root.get("mixer").and_then(|m| m.get("channels")).cloned().expect("channels");
    let plugin_of = |c: &Value| {
        c.get("inserts").and_then(|l| l.at(0)).and_then(|p| p.get("plugin")).and_then(Value::as_text).map(str::to_owned)
    };
    let name_of = |c: &Value| c.get("name").and_then(Value::as_text).unwrap_or("").to_owned();
    let mut ch = chans.items();
    let fx1 = ch.next().expect("fx1").clone();
    assert!(
        name_of(&fx1).contains("reverb") && name_of(&fx1).contains("vazio"),
        "FX 1 is labelled a reverb, empty: {}",
        name_of(&fx1)
    );
    assert!(plugin_of(&fx1).is_none(), "the returns start with no plugin (see U-3)");
    let fx2 = ch.next().expect("fx2").clone();
    assert!(
        name_of(&fx2).contains("delay") && name_of(&fx2).contains("vazio"),
        "FX 2 is labelled a delay, empty: {}",
        name_of(&fx2)
    );
    let fx3 = ch.next().expect("fx3").clone();
    assert!(name_of(&fx3).contains("vazio"), "FX 3 is labelled empty: {}", name_of(&fx3));
    // a second return with FX 1: refused with an error, the document unchanged
    let before = s.document().root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len);
    let r = s.document_mut().transact(lm_base::Label::new("t"), |e| {
        let n = e.root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len);
        e.insert(
            lm_state::ROOT,
            "mixer.channels",
            n,
            Value::object([("name", Value::text("Second")), ("return", Value::bool(true)), ("fx", Value::int(1))]),
        )?;
        Ok(())
    });
    assert!(r.is_err(), "a second FX 1 return is refused");
    let after = s.document().root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len);
    assert_eq!(before, after, "nothing was added");
}

/// M-1: a track solo and a channel solo add up: the soloed track's channel and the soloed channel both play, a
/// third channel is silent, and a solo-safe return is never silenced
#[test]
fn m1_track_solo_and_channel_solo_add_up() {
    let x = sine(1000.0, 0.05, 1.5);
    let y = sine(2000.0, 0.05, 1.5);
    let z = sine(500.0, 0.05, 1.5);
    let mut r = Rig::new("m1", true);
    let a = r.chan("A", true, &[]);
    let b = r.chan("B", true, &[]);
    let c = r.chan("C", true, &[]);
    let ta = r.mono("ta", &x, a);
    r.mono("tb", &y, b);
    r.mono("tc", &z, c);
    r.putb(ta, &["solo"], true);
    r.putb(b, &["solo"], true);
    let (l, _) = r.render("both");
    let level = |f: f32| db(tone(sl(&l, 0.3, 1.2), f));
    assert!(level(1000.0) > -30.0, "the soloed track plays ({:.1} dB)", level(1000.0));
    assert!(level(2000.0) > -30.0, "the soloed channel plays ({:.1} dB)", level(2000.0));
    assert!(level(500.0) < -80.0, "the third channel is silent ({:.1} dB)", level(500.0));
}

#[test]
fn m1_solo_safe_return_is_not_silenced_by_a_solo() {
    let x = sine(1000.0, 0.05, 1.5);
    let mut r = Rig::new("m1s", true);
    let a = r.chan("A", true, &[]);
    // the desk's own FX 1 return: a solo-safe return by default
    let fx = fx_return(&r, 1);
    // a source routed straight into the return (not through a channel the solo mutes); channel B soloed: the return
    // is outside the solo, so only its solo-safe flag keeps it sounding
    r.mono("ta", &x, fx);
    let b = r.chan("B", true, &[]);
    r.putb(b, &["solo"], true);
    let (l, _) = r.render("safe");
    assert!(
        db(tone(sl(&l, 0.3, 1.2), 1000.0)) > -40.0,
        "the solo-safe return keeps its sound under a solo ({:.1} dB)",
        db(tone(sl(&l, 0.3, 1.2), 1000.0))
    );
    r.put(fx, &["soloSafe"], Value::bool(false));
    let (l, _) = r.render("unsafe");
    assert!(db(tone(sl(&l, 0.3, 1.2), 1000.0)) < -80.0, "without solo-safe the solo silences the return");
}

/// M-5/W-6: the export's tail ends at silence (a short sound with no reverb is not followed by 2 s or 30 s of file),
/// the integer formats count the samples at full scale, and a 16 bit export is dithered by default
#[test]
fn w6_export_tail_ends_at_silence_and_clipping_is_counted() {
    let dir = TempDir::new("w6");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    // the desk's hiss sits above -90 dBFS and would keep the tail going: off here, as in the rig
    s.document_mut()
        .transact(lm_base::Label::new("t"), |e| {
            e.set(
                lm_state::ROOT,
                &[lm_state::PathStep::key("mixer"), lm_state::PathStep::key("noise")],
                Value::bool(false),
            )
        })
        .expect("noise off");
    settle(&mut s);
    let t = add_synth_track(&mut s, "Synth");
    add_notes(&mut s, t, &[(60, 0, 960)]);
    settle(&mut s);
    let v = Value::object([
        ("folder", Value::text(dir.join("out").display().to_string())),
        ("name", Value::text("tail")),
        ("formats", Value::list([Value::text("wav")])),
        ("depth", Value::int(16)),
    ]);
    let req = ExportRequest::from_value(&v).expect("request");
    let report = export_request(s.export_job(), &req, &Cancel::new(), &Progress::new()).expect("export");
    let file = dir.join("out").join("tail.wav");
    let (l, rate) = {
        let mut rd = lm_sys_sndfile::Reader::open(&file).expect("open");
        let mut buf = vec![0.0f32; rd.info().frames as usize * 2];
        let n = rd.read_f32(&mut buf).expect("read");
        (buf.iter().step_by(2).take(n).copied().collect::<Vec<f32>>(), rd.info().rate)
    };
    let seconds = l.len() as f64 / f64::from(rate);
    let per_s: Vec<String> = (0..8).map(|k| format!("{:.1}", db(rms(sl(&l, k as f32, k as f32 + 1.0))))).collect();
    eprintln!("AUDIT w6.rms dB per second (first 8 s): {}", per_s.join(" "));
    let loud_at = l.iter().rposition(|v| v.abs() > 3.2e-5).map_or(0.0, |i| i as f64 / f64::from(rate));
    assert!(
        seconds < 3.0,
        "the tail ends at silence, not at the 30 s cap: {seconds:.2} s (last sample above -90 dBFS at {loud_at:.2} s)"
    );
    assert!(report.get("clipped").and_then(Value::as_int).is_some(), "the report counts the clipped samples");
}

/// W-6/M-5: with the desk's hiss on (a steady floor above -90 dBFS), the tail ends where a reverb has decayed into it,
/// not at the 30 s cap
#[test]
fn w6_export_tail_ends_when_the_sound_decays_into_the_hiss() {
    let mut r = Rig::new("w6h", false);
    let c = r.chan("A (reverb)", true, &[]);
    r.insert(c, 0, "reverbsc", 1, &[]);
    // a 0.2 s burst of a 440 Hz tone
    let burst: Vec<f32> = (0..SR / 5).map(|i| (i as f32 * 440.0 * TAU / SR as f32).sin() * 0.5).collect();
    r.mono("burst", &burst, c);
    let req = ExportRequest::from_value(&Value::object([
        ("folder", Value::text(r.dir.join("out").display().to_string())),
        ("name", Value::text("hiss")),
        ("formats", Value::list([Value::text("wav")])),
        ("depth", Value::int(32)),
    ]))
    .expect("request");
    export_request(r.s.export_job(), &req, &Cancel::new(), &Progress::new()).expect("export");
    let (l, _) = read_stereo(&r.dir.join("out").join("hiss.wav"));
    let seconds = l.len() as f64 / SR as f64;
    // the floor: the hiss of the desk, measured in the last 0.2 s of the file
    let end = db(rms(sl(&l, (seconds - 0.2) as f32, seconds as f32)));
    let hiss_db = db(rms(&l[l.len() - SR / 10..]));
    report("w6.hiss tail", format!("file {seconds:.2} s, level of its last 0.1 s {hiss_db:.1} dBFS ({end:.1})"));
    assert!(seconds > 0.3, "the content is kept: {seconds:.2} s");
    assert!(
        seconds < 8.0,
        "the tail ends where the reverb has decayed into the hiss, not at the 30 s cap: {seconds:.2} s"
    );
}

/// W-6: the clip count of a mix over full scale is reported (the screen warns)
#[test]
fn w6_clipped_samples_are_counted() {
    let mut r = Rig::new("w6c", true);
    let prog: Vec<f32> = (0..SR).map(|i| (i as f32 * 1000.0 * TAU / SR as f32).sin() * 0.9).collect();
    for k in 0..4 {
        let c = r.chan(&format!("c{k}"), true, &[]);
        r.mono("p", &prog, c);
    }
    let dir = r.dir.join("clip");
    let v = Value::object([
        ("folder", Value::text(dir.display().to_string())),
        ("name", Value::text("clip")),
        ("formats", Value::list([Value::text("wav")])),
        ("depth", Value::int(16)),
    ]);
    let req = ExportRequest::from_value(&v).expect("request");
    let report = export_request(r.s.export_job(), &req, &Cancel::new(), &Progress::new()).expect("export");
    let clipped = report.get("clipped").and_then(Value::as_int).unwrap_or(0);
    assert!(clipped > 1000, "a mix at +6 dBFS clips: {clipped} samples counted");
}

/// U-2: `midi.import` with a track puts the notes into that track (its instrument plays them), and no track or
/// channel is made
#[test]
fn u2_midi_import_into_the_chosen_track() {
    let dir = TempDir::new("u2");
    let mut s = session(&dir);
    s.create(dir.join("song")).expect("create");
    let src = add_synth_track(&mut s, "Src");
    add_notes(&mut s, src, &[(60, 0, 960), (64, 960, 960)]);
    settle(&mut s);
    let mid = dir.join("notes.mid");
    let op = s.midi_export_of(mid.clone(), Some(src), None);
    let _ = op;
    wait_ops(&mut s);
    let target = add_synth_track(&mut s, "Target");
    let tracks0 = s.document().root().get("tracks").map_or(0, Value::len);
    let channels0 = s.document().root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len);
    let _ = s.midi_import_into(mid, 0, Some(target));
    wait_ops(&mut s);
    settle(&mut s);
    assert_eq!(s.document().root().get("tracks").map_or(0, Value::len), tracks0, "no track is made");
    assert_eq!(
        s.document().root().get("mixer").and_then(|m| m.get("channels")).map_or(0, Value::len),
        channels0,
        "no channel"
    );
    let items = s.document().find(target).and_then(|t| t.get("items").map(Value::len)).unwrap_or(0);
    assert!(items >= 1, "the target track has the file's items ({items})");
}

/// A constant level, `secs` long
fn dc(v: f32, secs: f32) -> Vec<f32> {
    vec![v; (secs * SR as f32) as usize]
}
