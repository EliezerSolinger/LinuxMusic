//! The real program, driven without a window: the interface on lm-session's `LocalPort` (the real document, the
//! real engine on the Dummy device, the real TripleOscillator), through the interface's own gestures and keys.
//! A track is added, a clip made and notes drawn in the Piano Roll; playing moves the meters; the project is saved,
//! opened again from its folder, and the tree compared.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use lm_port::{CorePort, Loading, Target, Value};
use lm_session::{LocalPort, Session, SessionConfig};

use crate::actions::keys_for_platform;
use crate::core::Core;
use crate::model;
use crate::screens::Screen;
use crate::screens::piano_roll::PianoRoll;
use crate::workspace::{self, Workspace};

#[path = "tests_remote.rs"]
pub(crate) mod remote_flows;
#[path = "tests_remote_files.rs"]
pub(crate) mod remote_files;
#[path = "tests_remote_explorer.rs"]
mod explorer_flows;
#[path = "tests_servers.rs"]
pub(crate) mod servers_flows;

pub(crate) fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lm-gui-app-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// A real session (engine, lead and audio threads, 100 to 500 MB) must end with its test. The test App is never freed
/// after the test (`quit` is a no-op on the test platform and the macro does not shut the App down), so the
/// entities, the Core and its session stayed alive for the rest of the run: 24 sessions with 4 tests running, 6.3 GB.
/// Each opener registers its core here: the session is dropped when the thread of the test ends, or when the next test
/// of the same thread opens one (the harness runs a single-threaded run on the main thread)
pub(crate) fn close_with_the_test(cx: &TestAppContext, core: gpui::WeakEntity<Core>) {
    OPEN.with(|o| {
        o.borrow_mut().close_all();
        o.borrow_mut().0.push((cx.clone(), core));
    });
}

#[derive(Default)]
struct Open(Vec<(TestAppContext, gpui::WeakEntity<Core>)>);

impl Open {
    fn close_all(&mut self) {
        for (cx, core) in self.0.drain(..) {
            // the port is dropped inside the update: its threads are joined by the time this returns
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                cx.update(|app| {
                    let _ = core.update(app, |c, _| c.close_port());
                })
            }));
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.close_all();
    }
}

thread_local! {
    static OPEN: std::cell::RefCell<Open> = std::cell::RefCell::new(Open::default());
}

/// The interface on a real session, with a project made in `song`
pub(crate) fn open_real<'a>(cx: &'a mut TestAppContext, song: &std::path::Path) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let config = SessionConfig::headless(song.with_file_name("untitled")).expect("config");
    let mut session = Session::new(config).expect("a session");
    session.create(song.to_path_buf()).expect("a new project");
    let port = LocalPort::new(session);
    let prefs = port.preferences().clone();
    let cx_keep = cx.clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(port));
    let (ws, vcx) = cx.add_window_view(move |window, cx| Workspace::new(p.take().unwrap(), window, cx));
    vcx.run_until_parked();
    close_with_the_test(&cx_keep, ws.read_with(vcx, |ws, _| ws.core.downgrade()));
    // The interface answers input only after its first pumps (the clock of the test runs them): a click made at t=0
    // was lost (the "+ Instrument track" button drawn but not hit), which depended on the thread's scheduling
    for _ in 0..12 {
        vcx.executor().advance_clock(Duration::from_millis(50));
        vcx.run_until_parked();
    }
    (ws, vcx)
}

fn core(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<Core> {
    ws.read_with(cx, |ws, _| ws.core.clone())
}

fn root(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Value {
    let core = core(ws, cx);
    core.read_with(cx, |c, _| c.port().root().clone())
}

/// Lets real time pass for the engine while GPUI's clock runs the pump
fn run_for(cx: &mut VisualTestContext, wall: Duration) {
    let end = Instant::now() + wall;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

fn center(cx: &mut VisualTestContext, selector: &'static str) -> Point<Pixels> {
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center()
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let p = center(cx, selector);
    cx.simulate_click(p, Modifiers::none());
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(&keys_for_platform(k));
    cx.run_until_parked();
}

fn the_project(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Value {
    root(ws, cx).without("meta")
}

#[gpui::test]
fn the_real_program_makes_music_saves_and_reopens(cx: &mut TestAppContext) {
    let song = folder("song");
    let (ws, cx) = open_real(cx, &song);

    // a TripleOscillator track, at the end of the arrangement
    let comp = ws.read_with(cx, |ws, _| ws.composition.clone());
    click(cx, "add-instrument-track");
    crate::screens::effect_picker::pick_in_window(cx, "tripleoscillator");
    let tracks = model::tracks(&root(&ws, cx));
    let t = tracks.last().expect("a track").clone();
    assert_eq!(t.instrument.as_ref().map(|i| i.1.to_string()), Some("tripleoscillator".into()), "{tracks:?}");

    // a double click on its row: a clip, opened in the Piano Roll (the new track's row is laid out and the engine has
    // taken the track before the click: real time passes for it, which a loaded machine needs more of)
    run_for(cx, Duration::from_millis(150));
    let row = comp.read_with(cx, |c, _| c.track_row(t.id)).expect("the track's row is drawn");
    let tl = cx.debug_bounds("timeline").expect("the timeline");
    let p = point(tl.origin.x + px(20.0), tl.origin.y + px(row.0 + row.1 / 2.0));
    cx.simulate_event(MouseDownEvent {
        position: p,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let item = model::tracks(&root(&ws, cx)).last().unwrap().items.first().expect("a clip").clone();
    assert!(!item.audio);
    let pr: Entity<PianoRoll> = ws
        .read_with(cx, |ws, _| ws.screen_view(Screen::PianoRoll))
        .expect("the Piano Roll is open")
        .downcast()
        .expect("a Piano Roll");

    // four notes drawn with clicks, on the beats of the bar
    let grid_bounds = cx.debug_bounds("pr-grid").expect("the grid");
    let grid = grid_bounds.origin;
    let beat = model::ppq(&root(&ws, cx)) as f64;
    // four keys the grid shows, a few apart
    let shown: Vec<i32> = pr.read_with(cx, |pr, _| {
        (0..128)
            .rev()
            .filter(|k| {
                let y = pr.key_to_y(*k);
                y > 4.0 && y < grid_bounds.size.height.as_f32() - 20.0
            })
            .collect()
    });
    assert!(shown.len() >= 12, "the grid shows keys");
    let chord = [shown[2], shown[5], shown[8], shown[11]];
    for (k, key) in chord.into_iter().enumerate() {
        let at = pr.read_with(cx, |pr, _| {
            grid + point(px(pr.tick_to_x(beat * k as f64 + 10.0) + 1.0), px(pr.key_to_y(key) + pr.key_h / 2.0))
        });
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }
    let notes = pr.read_with(cx, |pr, cx| pr.clip(cx).map(|c| c.notes.len()).unwrap_or(0));
    assert_eq!(notes, 4, "four notes drawn");

    // playing through the Dummy device moves the meters: the Piano Roll closed, the arrangement in focus
    ws.update(cx, |ws, cx| ws.close(Screen::PianoRoll, cx));
    cx.run_until_parked();
    let ruler = cx.debug_bounds("ruler").expect("the ruler");
    cx.simulate_click(ruler.origin + point(px(1.0), px(4.0)), Modifiers::none());
    cx.run_until_parked();
    keys(cx, "space");
    let core = core(&ws, cx);
    let mut loudest = 0.0f32;
    let end = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < end {
        run_for(cx, Duration::from_millis(20));
        let peak = core.read_with(cx, |c, _| {
            c.port().telemetry().meters.values().flat_map(|m| m.peak.iter().copied()).fold(0.0f32, f32::max)
        });
        loudest = loudest.max(peak);
    }
    let playing = core.read_with(cx, |c, _| c.port().telemetry().position.playing);
    keys(cx, "shift-space");
    run_for(cx, Duration::from_millis(100));
    assert!(playing, "the transport ran");
    assert!(loudest > 0.0, "the meters moved");

    // saved, then opened again from its folder: the same project
    keys(cx, "secondary-s");
    run_for(cx, Duration::from_millis(300));
    assert!(!core.read_with(cx, |c, _| c.port().modified()), "saved");
    let before = the_project(&ws, cx);
    core.update(cx, |c, _| {
        let _ = c
            .port_mut()
            .run_action("project.open".into(), Value::object([("folder", Value::text(song.to_string_lossy()))]));
    });
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        run_for(cx, Duration::from_millis(50));
        if core.read_with(cx, |c, _| c.port().loading(&Target::Project)) == Loading::Ready {
            break;
        }
        assert!(Instant::now() < end, "the project opened");
    }
    let after = the_project(&ws, cx);
    assert_eq!(after, before, "the reopened project is the saved one");
    let _ = std::fs::remove_dir_all(song.parent().unwrap().join(format!("lm-gui-app-{}-untitled", std::process::id())));
    let _ = std::fs::remove_dir_all(&song);
}

/// The thin client's rule (docs/cliente-leve.md): nothing moves, nothing is drawn; and what moves is drawn at the
/// pace and no faster, however often the pump finds news
#[gpui::test]
fn the_interface_redraws_on_change_and_at_the_pace(cx: &mut TestAppContext) {
    let song = folder("pace").join("song");
    let (ws, cx) = open_real(cx, &song);
    let core = core(&ws, cx);
    // let the project settle (what finishes after the opening, as a preview or a scan, tells the interface once; on a
    // loaded machine that lands later), then stand still for 10 s of GPUI's clock
    let mut quiet = 0;
    let mut last = core.read_with(cx, |c, _| c.notified);
    let end = Instant::now() + Duration::from_secs(60);
    while quiet < 3 && Instant::now() < end {
        run_for(cx, Duration::from_millis(500));
        let now = core.read_with(cx, |c, _| c.notified);
        quiet = if now == last { quiet + 1 } else { 0 };
        last = now;
    }
    let (pumps, told) = core.read_with(cx, |c, _| (c.pumps, c.notified));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    let (pumps2, told2) = core.read_with(cx, |c, _| (c.pumps, c.notified));
    assert!(pumps2 - pumps >= 900, "the pump ran: {}", pumps2 - pumps);
    assert!(told2 - told <= 3, "a stopped project told the interface {} times in 10 s", told2 - told);
    // the transport rolls: the meters and the cursor move, the interface is told no more often than the pace
    core.update(cx, |c, _| {
        let _ = c.port_mut().run_action("transport.play".into(), Value::NULL);
    });
    let (pumps, told) = core.read_with(cx, |c, _| (c.pumps, c.notified));
    let (urgent, state) = core.read_with(cx, |c, _| (c.told_urgent, c.told_state));
    for _ in 0..200 {
        run_for(cx, Duration::from_millis(10));
    }
    let (pumps2, told2) = core.read_with(cx, |c, _| (c.pumps, c.notified));
    let seconds = (pumps2 - pumps) as f64 / 100.0;
    let rate = (told2 - told) as f64 / seconds;
    let (urgent2, state2) = core.read_with(cx, |c, _| (c.told_urgent, c.told_state));
    assert!(
        rate <= lm_gui_plugins::pace::HZ + 2.0,
        "told {rate:.1} times a second, the pace is 30 ({} for errors/MIDI/peaks, {} for a changed state; which: {:?})",
        urgent2 - urgent,
        state2 - state,
        core.read_with(cx, |c, _| c.state_hits)
    );
    let _ = std::fs::remove_dir_all(song.parent().unwrap());
}
