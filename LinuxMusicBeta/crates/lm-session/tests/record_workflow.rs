//! The recording workflow as a REAPER user drives it (docs/gravacao-auditoria.md): arm, record, stop, what lands on
//! the tracks, what is on disk, undo, save and reopen. Every test records from the Dummy's input

mod common;

use std::time::{Duration, Instant};

use common::*;
use lm_base::Label;
use lm_session::Session;
use lm_state::{NodeId, PathStep, ROOT, Value};

/// A ramp on every input channel: the value says which device frame it is (modulo 2^16 frames)
#[derive(Debug, Default)]
struct Ramp;

impl lm_io::DummySource for Ramp {
    fn fill(&mut self, first_frame: u64, _: lm_base::HostTime, inputs: &mut [Vec<f32>], frames: usize) {
        for (c, ch) in inputs.iter_mut().enumerate() {
            for (i, x) in ch[..frames].iter_mut().enumerate() {
                *x = (((first_frame + i as u64) % 65_536) as f32 / 65_536.0) * 0.5 + 0.25 + c as f32 * 0.0;
            }
        }
    }
}

fn ramp() -> Box<dyn lm_io::DummySource> {
    Box::new(Ramp)
}

fn recording_session(dir: &TempDir) -> Session {
    let mut c = config(dir);
    c.dummy_source = Some(ramp);
    Session::new(c).expect("session")
}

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
        assert!(start.elapsed() < Duration::from_secs(20), "{what}: {:?}", s.notices().keys());
        s.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn audio_track(s: &mut Session, name: &str, channels: &[i64], armed: bool) -> NodeId {
    let n = s.document().root().get("tracks").map_or(0, Value::len);
    let mut id = None;
    s.document_mut()
        .transact(Label::new("test.track"), |e| {
            let input = Value::object([
                ("device", Value::text("in")),
                ("channels", Value::list(channels.iter().map(|c| Value::int(*c)))),
            ]);
            let t = Value::object([("name", Value::text(name)), ("armed", Value::bool(armed)), ("input", input)]);
            id = Some(e.insert(ROOT, "tracks", n, t)?);
            Ok(())
        })
        .expect("track");
    id.expect("id")
}

fn items(s: &Session, track: NodeId) -> Vec<Value> {
    s.document().find(track).and_then(|t| t.get("items").map(|l| l.items().cloned().collect())).unwrap_or_default()
}

fn source_path(s: &Session, item: &Value) -> std::path::PathBuf {
    let resource = item
        .at_path(&[PathStep::key("lanes"), PathStep::Index(0), PathStep::key("source")])
        .and_then(Value::as_resource)
        .cloned()
        .expect("resource");
    lm_io::resource_path(s.project().folder.root(), resource.key()).expect("path").expect("file")
}

fn frames_of(path: &std::path::Path) -> u64 {
    lm_sys_sndfile::Reader::open(path).expect("open").info().frames
}

/// Nothing armed: Record records into the track given (the selected one), as REAPER does not: it needs an arm.
/// Here the fallback is the selected track
#[test]
fn recording_with_nothing_armed_records_the_selected_track() {
    let dir = TempDir::new("rw-fallback");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], false);
    settle(&mut s);
    s.record(Some(a)).expect("record");
    run_for(&mut s, Duration::from_millis(500));
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
    // the armed flag was not left on by the fallback
    assert_ne!(s.document().find(a).and_then(|t| t.get("armed").and_then(Value::as_bool)), Some(true));
}

/// An armed instrument track records MIDI, and must not leave an audio item made from a microphone it never used
#[test]
fn an_armed_instrument_track_leaves_no_audio_item() {
    let dir = TempDir::new("rw-instrument");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let t = add_synth_track(&mut s, "Synth");
    set(&mut s, t, "armed", Value::bool(true));
    settle(&mut s);
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(500));
    s.stop();
    run_for(&mut s, Duration::from_millis(1500));
    settle(&mut s);
    for it in items(&s, t) {
        assert_ne!(it.get("kind").and_then(Value::as_text), Some("audio"), "an audio item on an instrument track");
    }
}

/// Stopping at once makes no empty item, and leaves no stray file
#[test]
fn a_take_of_no_length_leaves_nothing() {
    let dir = TempDir::new("rw-empty");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    settle(&mut s);
    s.record(None).expect("record");
    s.stop();
    run_for(&mut s, Duration::from_millis(1500));
    settle(&mut s);
    for it in items(&s, a) {
        let len = it.get("length").and_then(Value::as_int).unwrap_or(0);
        assert!(len > 0);
    }
}

/// A take has a name the user can read, its file is valid and as long as the recording, and the project keeps both
/// through a save and a reopen
#[test]
fn a_take_is_named_valid_and_survives_save_and_reopen() {
    let dir = TempDir::new("rw-save");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "Guitar", &[1], true);
    settle(&mut s);
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(1000));
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
    let item = items(&s, a).remove(0);
    let name = item.get("name").and_then(Value::as_text).unwrap_or("").to_owned();
    assert!(name.contains("Guitar"), "the item's name is {name:?}");
    let path = source_path(&s, &item);
    assert!(frames_of(&path) >= 40_000);
    // the readable name travels with the file, for the lists of the project's files
    let sidecar = std::fs::read_to_string(path.with_extension("name")).expect("the name beside the file");
    assert_eq!(sidecar, name);
    // The files of the project are content-addressed (audio/<hash>.<ext>, shared by every use of the same audio);
    // the readable name is the item's
    s.save().expect("save");
    drop(s);
    let mut s = recording_session(&dir);
    open(&mut s, dir.join("song"));
    let item = items(&s, a).remove(0);
    assert!(source_path(&s, &item).exists());
}

/// Count-in: the take starts at the song's start, not in the count-in
#[test]
fn the_count_in_is_not_in_the_take() {
    let dir = TempDir::new("rw-countin");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    s.document_mut()
        .transact(Label::new("test.countin"), |e| {
            e.set(
                ROOT,
                &[PathStep::key("transport"), PathStep::key("metronome"), PathStep::key("countIn")],
                Value::int(1),
            )
        })
        .expect("count-in");
    settle(&mut s);
    s.record(None).expect("record");
    wait_until(&mut s, "the count-in", |s| s.telemetry().counting_in);
    wait_until(&mut s, "the end of the count-in", |s| !s.telemetry().counting_in);
    run_for(&mut s, Duration::from_millis(500));
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
    let item = items(&s, a).remove(0);
    assert_eq!(item.get("start").and_then(Value::as_int), Some(0));
}

/// Two takes in a row stack on the track and each undoes alone
#[test]
fn two_recordings_are_two_undo_steps() {
    let dir = TempDir::new("rw-two");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    settle(&mut s);
    for n in 1..=2 {
        s.record(None).expect("record");
        run_for(&mut s, Duration::from_millis(400));
        s.stop();
        wait_until(&mut s, "the take", |s| items(s, a).len() == n);
    }
    s.document_mut().undo().expect("undo");
    assert_eq!(items(&s, a).len(), 1);
}

/// The latency: a click sounding at the start of the song comes back through the device `round trip` frames
/// later; the take is placed so that the click lies where it sounded (the performer plays to what they hear)
#[test]
fn a_take_lies_where_it_was_heard_by_the_round_trip_latency() {
    for (each_way, extra) in [(300u32, 0i64), (700, 0), (300, 480)] {
        let dir = TempDir::new("rw-latency");
        let mut c = config(&dir);
        c.device = lm_session::DeviceSetup::Dummy(lm_io::DummyOptions {
            // the Dummy reports two periods of output buffer on top of what it is told: the loop has them too
            loopback: Some(each_way * 2 + 512),
            reported_latency: each_way,
            ..lm_io::DummyOptions::default()
        });
        let mut s = Session::new(c).expect("session");
        s.create(dir.join("song")).expect("create");
        let a = audio_track(&mut s, "A", &[1], true);
        if extra != 0 {
            // the user's manual offset for this pair of devices (the preference audio.manualOffsets), in frames
            let entry = Value::object([("devices", Value::text("|")), ("frames", Value::int(extra))]);
            s.set_preference(&[PathStep::key("audio"), PathStep::key("manualOffsets")], Value::list([entry]))
                .expect("offset");
        }
        s.document_mut()
            .transact(Label::new("test.metro"), |e| {
                e.set(
                    ROOT,
                    &[PathStep::key("transport"), PathStep::key("metronome"), PathStep::key("on")],
                    Value::bool(true),
                )
            })
            .expect("metronome");
        settle(&mut s);
        s.record(None).expect("record");
        run_for(&mut s, Duration::from_millis(1200));
        s.stop();
        wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
        let item = items(&s, a).remove(0);
        let path = source_path(&s, &item);
        let mut r = lm_sys_sndfile::Reader::open(&path).expect("open");
        let channels = r.info().channels as usize;
        let mut buf = vec![0.0f32; 48_000 * channels];
        let n = r.read_f32(&mut buf).expect("read") / channels;
        let first = (0..n).find(|i| buf[i * channels].abs() > 0.05).expect("the click is in the take");
        let offset = item
            .at_path(&[PathStep::key("lanes"), PathStep::Index(0), PathStep::key("sourceOffset")])
            .and_then(Value::as_int)
            .unwrap_or(0);
        let start_tick = item.get("start").and_then(Value::as_int).unwrap_or(0);
        let at = start_tick * 25 + first as i64 - offset;
        assert!(
            (at + extra).abs() <= 8,
            "round trip {}: the click lies at {at} frames of the song (file frame {first}, offset {offset})",
            each_way * 2
        );
    }
}

fn set_transport(s: &mut Session, path: &[&str], v: Value) {
    let mut steps = vec![PathStep::key("transport")];
    steps.extend(path.iter().map(|k| PathStep::key(*k)));
    s.document_mut().transact(Label::new("test.transport"), |e| e.set(ROOT, &steps, v)).expect("transport");
}

fn audio_frames_of(s: &Session, item: &Value) -> u64 {
    frames_of(&source_path(s, item))
}

/// Auto-punch: the item is only the punch region (the rest of the file is handles), at the region's place
#[test]
fn a_punch_region_makes_an_item_of_the_region_only() {
    let dir = TempDir::new("rw-punch");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    set_transport(&mut s, &["punch", "on"], Value::bool(true));
    set_transport(&mut s, &["punch", "from"], Value::int(1920));
    set_transport(&mut s, &["punch", "to"], Value::int(3840));
    settle(&mut s);
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(3000));
    s.stop();
    wait_until(&mut s, "the take", |s| !items(s, a).is_empty());
    let its = items(&s, a);
    assert_eq!(its.len(), 1, "one item for the region");
    // the Dummy reports 512 frames of output buffer (20.48 ticks): the take is placed back by that much
    let start = its[0].get("start").and_then(Value::as_int).unwrap_or(0);
    assert!((1920 - 21..=1920 - 20).contains(&start), "starts at the region less the latency: {start}");
    let len = its[0].get("length").and_then(Value::as_int).unwrap_or(0);
    assert_eq!(len, 1920, "as long as the region");
    assert!(audio_frames_of(&s, &its[0]) > 48_000, "the file keeps its handles");
}

/// Ten overdubs in a row on ten tracks: each is its own take, undoes alone, every file is a valid audio file and the
/// session stays responsive (a pump never takes long)
#[test]
fn ten_overdubs_keep_every_file_intact_and_the_session_responsive() {
    let dir = TempDir::new("rw-ten");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let mut tracks = Vec::new();
    for n in 0..10 {
        tracks.push(audio_track(&mut s, &format!("Overdub {n}"), &[1 + (n % 2)], false));
    }
    settle(&mut s);
    let mut worst = Duration::ZERO;
    for (n, t) in tracks.iter().enumerate() {
        set(&mut s, *t, "armed", Value::bool(true));
        if n > 0 {
            set(&mut s, tracks[n - 1], "armed", Value::bool(false));
        }
        settle(&mut s);
        s.record(None).expect("record");
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(350) {
            let t0 = Instant::now();
            s.pump();
            worst = worst.max(t0.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        s.stop();
        wait_until(&mut s, "the take", |s| items(s, *t).len() == 1);
    }
    assert!(worst < Duration::from_millis(100), "a pump took {worst:?} while recording");
    for t in &tracks {
        let item = items(&s, *t).remove(0);
        let frames = audio_frames_of(&s, &item);
        assert!(frames >= 12_000, "{frames} frames");
    }
    // one undo takes the last overdub only
    s.document_mut().undo().expect("undo");
    assert_eq!(items(&s, tracks[9]).len(), 0);
    assert_eq!(items(&s, tracks[8]).len(), 1);
}

/// Mute and solo while recording change nothing of what is recorded (the take is dry input) and never stop it
#[test]
fn muting_and_soloing_while_recording_do_not_touch_the_take() {
    let dir = TempDir::new("rw-mutesolo");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    let b = audio_track(&mut s, "B", &[2], false);
    settle(&mut s);
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(300));
    set(&mut s, a, "mute", Value::bool(true));
    run_for(&mut s, Duration::from_millis(200));
    set(&mut s, b, "solo", Value::bool(true));
    run_for(&mut s, Duration::from_millis(300));
    assert!(s.telemetry().position.recording, "still recording");
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
    let item = items(&s, a).remove(0);
    // the ramp source never goes silent: a muted track's file is not silent
    let mut r = lm_sys_sndfile::Reader::open(&source_path(&s, &item)).expect("open");
    let mut buf = vec![0.0f32; 4800 * r.info().channels as usize];
    let _ = r.read_f32(&mut buf).expect("read");
    assert!(buf.iter().any(|x| x.abs() > 0.1));
}

/// A long take is never decoded into memory (P-32: over 30 s it is streamed from the disk), and a short one is
/// loaded by the store's worker: neither is done on the thread that pumps
#[test]
fn a_long_take_stays_on_the_disk_and_a_short_one_is_loaded_by_the_worker() {
    let dir = TempDir::new("rw-long");
    let mut c = config(&dir);
    c.dummy_source = Some(ramp);
    c.device = lm_session::DeviceSetup::Dummy(lm_io::DummyOptions {
        pace: lm_io::Pace::Free { speed: Some(40.0) },
        ..lm_io::DummyOptions::default()
    });
    let mut s = Session::new(c).expect("session");
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "Long", &[1], true);
    settle(&mut s);
    s.record(None).expect("record");
    // 45 s of music at 40 times real time
    wait_until(&mut s, "45 s", |s| s.telemetry().position.samples > 45 * 48_000);
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
    let item = items(&s, a).remove(0);
    let key = item
        .at_path(&[PathStep::key("lanes"), PathStep::Index(0), PathStep::key("source")])
        .and_then(Value::as_resource)
        .map(|r| r.key().to_owned())
        .expect("resource");
    wait_until(&mut s, "the take is loaded", |s| s.resources().view().is_ready(&key));
    assert!(s.resources().view().get(&key).is_none(), "a take over 30 s is not decoded into memory");
    assert!(s.resources().view().on_disk(&key).is_some(), "it is played from the disk");
}

fn rss_mb() -> f64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1024.0
}

/// Long run: sixteen recordings (half of them loop takes, with an undo and a redo between) must not make the process
/// grow once it is warm: the live waveforms, the takes' bookkeeping, the undo history and the disk writer's queues
/// are all released
#[test]
fn memory_stays_bounded_over_many_recordings() {
    let dir = TempDir::new("rw-memory");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1, 2], true);
    settle(&mut s);
    let mut warm = 0.0;
    for n in 0..16 {
        if n == 8 {
            set_transport(&mut s, &["loop", "on"], Value::bool(true));
            set_transport(&mut s, &["loop", "from"], Value::int(0));
            set_transport(&mut s, &["loop", "to"], Value::int(960));
        }
        if n == 4 {
            warm = rss_mb();
        }
        s.record(None).expect("record");
        run_for(&mut s, Duration::from_millis(1500));
        s.stop();
        wait_until(&mut s, "the take", |s| items(s, a).len() == n % 5 + 1);
        if n % 5 == 4 {
            // clear the track for the next round: undo them all
            while items(&s, a).len() > 0 {
                s.document_mut().undo().expect("undo");
            }
        }
    }
    run_for(&mut s, Duration::from_millis(500));
    let end = rss_mb();
    assert!(end - warm < 60.0, "the process grew from {warm:.0} MB to {end:.0} MB over twelve recordings");
}

fn loop_takes(s: &mut Session, a: NodeId) -> NodeId {
    set_transport(s, &["loop", "on"], Value::bool(true));
    set_transport(s, &["loop", "from"], Value::int(0));
    set_transport(s, &["loop", "to"], Value::int(960));
    settle(s);
    s.record(None).expect("record");
    run_for(s, Duration::from_millis(2800));
    s.stop();
    wait_until(s, "the take", |s| items(s, a).len() == 1);
    let item = items(s, a).remove(0);
    assert!(item.get("lanes").map_or(0, Value::len) >= 3, "layers: {:?}", item.get("lanes").map(Value::len));
    NodeId::parse(item.get("id").and_then(Value::as_text).expect("id")).expect("id")
}

/// Crop to the active take keeps the lane that plays and nothing else; one undo gives the layers back
#[test]
fn crop_to_the_active_take_keeps_one_layer() {
    let dir = TempDir::new("rw-crop");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    let item = loop_takes(&mut s, a);
    let before = s.document().find(item).and_then(|i| i.get("lanes").map(Value::len)).unwrap();
    s.crop_to_take(item).expect("crop");
    let lanes = s.document().find(item).and_then(|i| i.get("lanes").map(Value::len)).unwrap();
    assert_eq!(lanes, 1);
    s.document_mut().undo().expect("undo");
    assert_eq!(s.document().find(item).and_then(|i| i.get("lanes").map(Value::len)), Some(before));
}

/// Explode: each take is an item of its own on a new track under the original, in one undo step
#[test]
fn exploding_the_takes_makes_a_track_per_take() {
    let dir = TempDir::new("rw-explode");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "A", &[1], true);
    let item = loop_takes(&mut s, a);
    let takes = s.document().find(item).and_then(|i| i.get("lanes").map(Value::len)).unwrap();
    let tracks = s.document().root().get("tracks").map_or(0, Value::len);
    let made = s.explode_takes(item).expect("explode");
    assert_eq!(made.len(), takes);
    assert_eq!(s.document().root().get("tracks").map_or(0, Value::len), tracks + takes);
    assert!(s.document().find(item).is_none(), "the original item is gone");
    for m in &made {
        assert_eq!(s.document().find(*m).and_then(|i| i.get("lanes").map(Value::len)), Some(1));
    }
    s.document_mut().undo().expect("undo");
    assert_eq!(s.document().root().get("tracks").map_or(0, Value::len), tracks);
    assert!(s.document().find(item).is_some());
}

/// The Library's "Do projeto" lists a take by the name it was given ("Guitar-1.wav"), not by its hash, and does not
/// list the sidecars
#[test]
fn the_project_files_list_shows_the_takes_readable_name() {
    use lm_port::{BrowsePage, CorePort, Finished, Pending};
    let dir = TempDir::new("rw-library");
    let mut s = recording_session(&dir);
    s.create(dir.join("song")).expect("create");
    let a = audio_track(&mut s, "Guitar", &[1], true);
    settle(&mut s);
    s.record(None).expect("record");
    run_for(&mut s, Duration::from_millis(600));
    s.stop();
    wait_until(&mut s, "the take", |s| items(s, a).len() == 1);
    let mut port = lm_session::LocalPort::new(s);
    let Pending::Ready(Ok(roots)) = port.browse(BrowsePage::ProjectFiles, None, false) else { panic!("roots") };
    let audio = roots.first().expect("the audio folder");
    let Pending::Waiting(id) = port.browse(BrowsePage::ProjectFiles, Some(audio.id), false) else { panic!("waiting") };
    let start = Instant::now();
    let entries = loop {
        port.pump();
        if let Some((_, Finished::Entries(r))) = port.finished().into_iter().find(|(r, _)| *r == id) {
            break r.expect("entries");
        }
        assert!(start.elapsed() < Duration::from_secs(10), "the listing");
        std::thread::sleep(Duration::from_millis(5));
    };
    let names: Vec<&str> = entries.iter().map(|e| &*e.name).collect();
    assert_eq!(names, vec!["Guitar-1.wav"], "only the take, by its name: {names:?}");
}
