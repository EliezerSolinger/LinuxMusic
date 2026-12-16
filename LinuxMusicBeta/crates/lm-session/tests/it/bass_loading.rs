//! The first build of a string set of the bass takes seconds (it designs the loops of every key its strings can play), so
//! it must be a loading state the interface can draw, and it must not block the main thread or the audio: the session
//! builds it in an operation (`session.building`) and the old instrument keeps sounding until the new one is complete.

use crate::common;

use common::*;
use lm_base::Label;
use lm_port::{Loading, Target};
use lm_state::{PathStep, Value};
use std::time::{Duration, Instant};

// the design of a string set takes seconds in a release build and minutes in a debug one
#[test]
#[cfg_attr(debug_assertions, ignore = "designs a string set: minutes without optimisation")]
fn a_first_build_of_a_new_string_set_shows_as_loading_and_never_blocks_the_main_thread() {
    let dir = TempDir::new("bass-loading");
    let mut s = session(&dir);
    let n = s.document().root().get("tracks").map_or(0, Value::len);
    // the plugin's current schema version (a literal goes stale with every upgrade step)
    let registry = s.registry().clone();
    let id = registry.descriptors().find(|d| d.id == "baixo-lm").map(|d| d.id).expect("baixo-lm registered");
    let version = i64::from(registry.version(id).expect("version"));
    let mut track = None;
    s.document_mut()
        .transact(Label::new("test.track"), |e| {
            let instrument = Value::object([
                ("plugin", Value::text("baixo-lm")),
                ("version", Value::int(version)),
                ("state", Value::empty_object()),
            ]);
            track = Some(e.insert(
                lm_state::ROOT,
                "tracks",
                n,
                Value::object([("name", Value::text("Bass")), ("instrument", instrument)]),
            )?);
            Ok(())
        })
        .expect("add track");
    let track = track.expect("track");
    settle(&mut s);
    assert_eq!(s.loading(&Target::Node(track)), Loading::Ready, "the default set built");
    // the factory sets come with their design tables (a first note loads them in microseconds, see
    // `lm-plugins-modeling/tests/bass_tables.rs`): the default set just loaded from them. This test is about a build that
    // takes seconds, so the next one is made without the shipped tables and without the folder of tables kept between runs
    lm_plugins_modeling::bass::without_shipped_tables();
    // a string set no build has made yet: heavy gauge, one step down
    let state = s.document().find(track).unwrap().get("instrument").unwrap().get("state").unwrap().clone();
    let state = state.with("gauge", Value::text("heavy")).with("tuning", Value::text("one_step_down"));
    s.document_mut()
        .transact(Label::new("test.change"), |e| {
            e.set(track, &[PathStep::key("instrument"), PathStep::key("state")], state.clone())
        })
        .expect("change");
    let (start, mut worst_pump, mut visible, mut building) = (Instant::now(), Duration::ZERO, None::<Duration>, false);
    loop {
        let t = Instant::now();
        s.pump();
        worst_pump = worst_pump.max(t.elapsed());
        // the build is an operation of the session: the target it names is what the interface asks `loading` about
        for info in s.activity().iter().filter(|i| i.label.key == "session.building") {
            building = true;
            match s.loading(&info.target) {
                Loading::Visible { since, .. } => visible = Some(since),
                Loading::Failed(e) => panic!("the build failed: {e:?}"),
                _ => {}
            }
        }
        if s.settled() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "the build did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
    let took = start.elapsed();
    eprintln!("the build took {took:.2?}; the longest pump of the main thread {worst_pump:.2?}");
    assert!(took > Duration::from_millis(200), "a build this heavy outlasts the 200 ms rule ({took:?})");
    assert!(building, "the build is an operation of the session (`session.building`)");
    let since = visible.expect("past 200 ms the build shows as Loading::Visible");
    assert!(since >= lm_port::LOADING_THRESHOLD, "Visible only after the 200 ms threshold: {since:?}");
    assert!(worst_pump < Duration::from_millis(50), "the main thread was held {worst_pump:?} by the build");
    assert_eq!(s.loading(&Target::Node(track)), Loading::Ready);
}
