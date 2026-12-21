//! A musician's recording session through the interface on the real program (the real document and engine on the
//! Dummy device with a noise on its inputs): what the user does and what they would see (docs/gravacao-auditoria.md,
//! "Perspectiva do usuário"). Mouse and keys are GPUI's in-process simulated events, never the screen's

use std::time::{Duration, Instant};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use lm_port::{CorePort, Loading, NodeId, Target, Value};
use lm_session::{FanNoise, LocalPort, Session, SessionConfig};

use crate::actions::keys_for_platform;
use crate::core::Core;
use crate::model;
use crate::tests_app::folder;
use crate::workspace::{self, Workspace};

fn open_with_input<'a>(
    cx: &'a mut TestAppContext,
    song: &std::path::Path,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    open_session(cx, song, false)
}

/// The same with the client's card offered (two inputs, on the loopback)
fn open_session<'a>(
    cx: &'a mut TestAppContext,
    song: &std::path::Path,
    client_card: bool,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let mut config = SessionConfig::headless(song.with_file_name("untitled")).expect("config");
    config.dummy_source = Some(|| Box::new(FanNoise::default()));
    if client_card {
        config.client_card = Some(lm_session::client_card::ClientCardConfig {
            bind: "127.0.0.1:0".parse().expect("addr"),
            token: "t".into(),
            inputs: 2,
            outputs: 2,
            jitter_ms: 30,
        });
    }
    let mut session = Session::new(config).expect("a session");
    session.create(song.to_path_buf()).expect("a new project");
    let port = LocalPort::new(session);
    let prefs = port.preferences().clone();
    let cx_keep = cx.clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(port));
    let (ws, vcx) = cx.add_window_view(move |window, cx| Workspace::new(p.take().unwrap(), window, cx));
    vcx.run_until_parked();
    crate::tests_app::close_with_the_test(&cx_keep, ws.read_with(vcx, |ws, _| ws.core.downgrade()));
    // the interface answers input only after its first pumps: a click at t=0 was lost on a busy machine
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
    core(ws, cx).read_with(cx, |c, _| c.port().root().clone())
}

fn run_for(cx: &mut VisualTestContext, wall: Duration) {
    let end = Instant::now() + wall;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

fn run_until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !f(cx) {
        assert!(Instant::now() < end, "waited for: {what}");
        run_for(cx, Duration::from_millis(20));
    }
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let s: &'static str = lm_port::intern(selector);
    // a busy machine draws a menu some frames later: wait for it (with a deadline) instead of failing at once
    let end = Instant::now() + Duration::from_secs(10);
    while cx.debug_bounds(s).is_none() && Instant::now() < end {
        run_for(cx, Duration::from_millis(20));
    }
    let p = cx.debug_bounds(s).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    cx.simulate_click(p, Modifiers::none());
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(&keys_for_platform(k));
    cx.run_until_parked();
}

/// The first audio track, by the button: the click is repeated while the window settles (the first one can land
/// before the page took its place on a busy machine)
fn add_first_track(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    for _ in 0..6 {
        click(cx, "add-audio-track");
        run_for(cx, Duration::from_millis(300));
        if !tracks(ws, cx).is_empty() {
            return;
        }
    }
    panic!("the add-track button did not add a track");
}

fn tracks(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<model::TrackView> {
    model::tracks(&root(ws, cx))
}

fn telemetry<T>(ws: &Entity<Workspace>, cx: &mut VisualTestContext, f: impl FnOnce(&lm_port::TelemetryView) -> T) -> T {
    core(ws, cx).read_with(cx, |c, _| f(c.port().telemetry()))
}

/// The musician: a new audio track, armed, the meter alive before recording, a take with a count-in, its undo and
/// redo, a drag, a split, and the project saved and opened again
#[gpui::test]
fn a_musician_records_a_take_and_edits_it(cx: &mut TestAppContext) {
    let song = folder("rec-session");
    let (ws, cx) = open_with_input(cx, &song);

    // 1. a new audio track: what the user wants is to arm it and play, so it must already have an input
    run_until(cx, "the device reports its inputs", |cx| telemetry(&ws, cx, |t| !t.inputs.is_empty()));
    click(cx, "add-audio-track");
    run_for(cx, Duration::from_millis(100));
    let notes = core(&ws, cx).update(cx, |c, _| c.take_errors());
    let t = tracks(&ws, cx).pop().unwrap_or_else(|| panic!("the new track: {notes:?}"));
    assert!(!t.input.is_empty(), "a new audio track listens to an input (REAPER: the first one), not to nothing");

    // 2. arming it: the track shows it is armed, and the input meter moves without playing
    click(cx, &format!("arm-{}", t.index));
    assert!(tracks(&ws, cx)[t.index].armed, "the arm button arms");
    run_until(cx, "the input meter moves", |cx| telemetry(&ws, cx, |t| t.inputs.iter().any(|l| *l > 0.001)));

    // 3. the count-in: one bar (the chip cycles 0, 1, 2), then Record
    click(cx, "countin");
    assert_eq!(model::song(&root(&ws, cx)).count_in, 1);
    run_for(cx, Duration::from_millis(400));
    click(cx, "rec");
    run_until(cx, "the count-in is announced", |cx| telemetry(&ws, cx, |t| t.counting_in));
    run_until(cx, "the take is recording", |cx| telemetry(&ws, cx, |t| t.position.recording && !t.counting_in));
    run_until(cx, "the live take grows", |cx| telemetry(&ws, cx, |t| t.recording.iter().any(|r| r.length > 4800)));
    assert!(tracks(&ws, cx)[t.index].items.is_empty(), "the item enters the tree at Stop; the live take is drawn");
    keys(cx, "shift-space");
    run_until(cx, "the take is an item", |cx| tracks(&ws, cx)[t.index].items.len() == 1);
    let item = tracks(&ws, cx)[t.index].items[0].clone();
    assert!(item.audio && item.length > 0);
    assert_eq!(item.comp.len(), 1, "a take with no comp written shows (and plays) its newest lane over the whole item");
    assert_eq!(item.comp[0].lane, Some(item.lanes[0].id));
    assert!(item.name.contains(&*t.name), "the take is named after its track: {:?}", item.name);
    assert_eq!(item.start, 0, "the count-in is not in the take");
    assert!(!telemetry(&ws, cx, |t| t.position.recording), "recording is over");
    // its waveform can be drawn: the peaks of the file are there (the live ones were handed over)
    let resource = item.lanes[0].source.clone().expect("the take's file");
    run_until(cx, "the take's peaks", |cx| {
        let r = resource.clone();
        core(&ws, cx).update(cx, |c, _| matches!(c.port_mut().peaks(&r, 3, 0, 64), lm_port::Pending::Ready(Ok(_))))
    });

    // 4. undo takes the whole take away, redo brings it back
    keys(cx, "secondary-z");
    assert!(tracks(&ws, cx)[t.index].items.is_empty(), "undo");
    keys(cx, "secondary-shift-z");
    assert_eq!(tracks(&ws, cx)[t.index].items.len(), 1, "redo");

    // 5. dragging the item along the timeline moves it, snapped
    let comp = ws.read_with(cx, |ws, _| ws.composition.clone());
    // a loaded machine draws the redone item some frames later: its point is read after they ran
    run_for(cx, Duration::from_millis(400));
    let p = comp.read_with(cx, |c, _| c.item_point(item.id)).expect("the take is drawn");
    cx.simulate_click(p, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_down(p, gpui::MouseButton::Left, Modifiers::none());
    for k in 1..=10 {
        cx.simulate_mouse_move(point(p.x + px(12.0 * k as f32), p.y), gpui::MouseButton::Left, Modifiers::none());
    }
    cx.simulate_mouse_up(point(p.x + px(120.0), p.y), gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let moved = tracks(&ws, cx)[t.index].items[0].start;
    assert!(moved > 0 && moved % 960 == 0, "moved to {moved}, on the beat");
    keys(cx, "secondary-z");
    assert_eq!(tracks(&ws, cx)[t.index].items[0].start, 0, "undo puts it back exactly");

    // 6. split at the cursor
    let it = tracks(&ws, cx)[t.index].items[0].clone();
    core(&ws, cx).update(cx, |c, _| {
        c.port_mut().run_action("transport.locate".into(), Value::int(it.start + it.length / 2)).ok()
    });
    run_for(cx, Duration::from_millis(100));
    comp.update(cx, |c, _| c.selected_item = Some(it.id));
    // the locate reaches the engine in its own time (a loaded machine takes long): the split is asked again until it
    // is made, with a deadline (a split away from the cursor does nothing)
    for _ in 0..50 {
        keys(cx, "s");
        if tracks(&ws, cx)[t.index].items.len() >= 2 {
            break;
        }
        run_for(cx, Duration::from_millis(100));
    }
    assert_eq!(tracks(&ws, cx)[t.index].items.len(), 2, "split");

    // 7. saved and opened again: the same project, the files in place
    keys(cx, "secondary-s");
    run_for(cx, Duration::from_millis(300));
    let before = root(&ws, cx).without("meta");
    core(&ws, cx).update(cx, |c, _| {
        let _ = c
            .port_mut()
            .run_action("project.open".into(), Value::object([("folder", Value::text(song.to_string_lossy()))]));
    });
    run_until(cx, "the project opens", |cx| {
        core(&ws, cx).read_with(cx, |c, _| c.port().loading(&Target::Project)) == Loading::Ready
    });
    assert_eq!(root(&ws, cx).without("meta"), before, "the reopened project is the saved one");
    let _: Option<NodeId> = None;
    let _ = std::fs::remove_dir_all(&song);
}

fn right_click_at(cx: &mut VisualTestContext, p: gpui::Point<gpui::Pixels>) {
    cx.simulate_event(gpui::MouseDownEvent {
        position: p,
        modifiers: Modifiers::none(),
        button: gpui::MouseButton::Right,
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_mouse_up(p, gpui::MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

fn right_click(cx: &mut VisualTestContext, selector: &str) {
    let s: &'static str = lm_port::intern(selector);
    let p = cx.debug_bounds(s).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    right_click_at(cx, p);
}

/// Types `text` in the field (it replaces what was there) and presses Enter
fn type_in(cx: &mut VisualTestContext, selector: &str, text: &str) {
    click(cx, selector);
    keys(cx, "secondary-a");
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// The pre-roll and the count-in take any number: a popover on the chip (right click), bars and, for the pre-roll,
/// seconds; Enter applies in one undo step; a value out of range is not applied; a click outside closes it; the
/// quick steps of the plain click stay; the values are in the project; and the pre-roll in seconds plays before a
/// take that starts where the playhead was
#[gpui::test]
fn the_pre_roll_and_the_count_in_take_free_values(cx: &mut TestAppContext) {
    let song = folder("rec-free-preroll");
    let (ws, cx) = open_with_input(cx, &song);
    run_until(cx, "the device reports its inputs", |cx| telemetry(&ws, cx, |t| !t.inputs.is_empty()));
    add_first_track(&ws, cx);

    // the quick steps still work on a plain click: 0 -> 1 -> 2 -> 4
    click(cx, "preroll");
    click(cx, "preroll");
    assert_eq!(model::song(&root(&ws, cx)).pre_roll, 2);

    // the popover: 3 bars and 0,5 s (a comma, as typed in Brazil), Enter
    right_click(cx, "preroll");
    assert!(cx.debug_bounds("preroll-pop").is_some(), "the popover opens at the chip");
    assert!(cx.debug_bounds("preroll-seconds").is_some(), "the pre-roll has a seconds field too");
    type_in(cx, "preroll-bars", "3");
    type_in(cx, "preroll-seconds", "0,5");
    keys(cx, "enter");
    assert!(cx.debug_bounds("preroll-pop").is_none(), "Enter applies and closes");
    let song_now = model::song(&root(&ws, cx));
    assert_eq!((song_now.pre_roll, song_now.pre_roll_seconds), (3, 0.5));
    keys(cx, "secondary-z");
    let song_now = model::song(&root(&ws, cx));
    assert_eq!((song_now.pre_roll, song_now.pre_roll_seconds), (2, 0.0), "both fields are one undo step");
    keys(cx, "secondary-shift-z");

    // a value out of range is not applied and the popover stays to be corrected
    right_click(cx, "preroll");
    type_in(cx, "preroll-bars", "99");
    keys(cx, "enter");
    assert!(cx.debug_bounds("preroll-pop").is_some(), "99 bars is refused, the card stays");
    assert_eq!(model::song(&root(&ws, cx)).pre_roll, 3);
    // a click outside closes without applying
    cx.simulate_click(point(px(5.0), px(400.0)), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("preroll-pop").is_none());
    assert_eq!(model::song(&root(&ws, cx)).pre_roll, 3);

    // the count-in: bars only
    right_click(cx, "countin");
    assert!(cx.debug_bounds("preroll-seconds").is_none(), "the count-in has no seconds field");
    type_in(cx, "countin-bars", "7");
    keys(cx, "enter");
    assert_eq!(model::song(&root(&ws, cx)).count_in, 7);
    // a plain click on a pre-roll that has seconds turns it off (the quick steps are bars only)
    click(cx, "preroll");
    let off = model::song(&root(&ws, cx));
    assert_eq!((off.pre_roll, off.pre_roll_seconds), (0, 0.0));

    // recording with a pre-roll of 1 s and no count-in: the pre-roll is announced, then the take starts at the
    // playhead (bar 2 = tick 1920 = 2 s)
    right_click(cx, "countin");
    type_in(cx, "countin-bars", "0");
    keys(cx, "enter");
    right_click(cx, "preroll");
    type_in(cx, "preroll-bars", "0");
    type_in(cx, "preroll-seconds", "1");
    keys(cx, "enter");
    let t = tracks(&ws, cx).pop().expect("the track");
    click(cx, &format!("arm-{}", t.index));
    core(&ws, cx).update(cx, |c, _| c.port_mut().run_action("transport.locate".into(), Value::int(1920)).ok());
    run_for(cx, Duration::from_millis(200));
    keys(cx, "r");
    run_until(cx, "the pre-roll is announced", |cx| telemetry(&ws, cx, |t| t.pre_roll));
    run_until(cx, "recording", |cx| telemetry(&ws, cx, |t| t.position.recording && !t.pre_roll));
    run_for(cx, Duration::from_millis(500));
    keys(cx, "shift-space");
    run_until(cx, "the take", |cx| tracks(&ws, cx)[t.index].items.len() == 1);
    let start = tracks(&ws, cx)[t.index].items[0].start;
    assert!((1920 - 60..=1920).contains(&start), "the take starts at the playhead, not a second earlier: {start}");
    let _ = std::fs::remove_dir_all(&song);
}

/// The audio track's arm menu (right button): the record modes, the monitoring and the input; each choice is the
/// track's, one undo step, and it is what the menu shows ticked afterwards
#[gpui::test]
fn the_audio_arm_menu_chooses_the_record_mode_and_the_monitoring(cx: &mut TestAppContext) {
    let song = folder("rec-arm-menu");
    let (ws, cx) = open_with_input(cx, &song);
    run_until(cx, "the device reports its inputs", |cx| telemetry(&ws, cx, |t| !t.inputs.is_empty()));
    add_first_track(&ws, cx);
    let t = tracks(&ws, cx).pop().expect("the track");
    assert_eq!(&*t.record_mode, "input", "a new track records its input");
    right_click(cx, &format!("arm-{}", t.index));
    assert!(cx.debug_bounds("arm-menu").is_some(), "the arm button's menu opens");
    click(cx, "arm-menu-3");
    assert_eq!(&*tracks(&ws, cx)[t.index].record_mode, "output");
    right_click(cx, &format!("arm-{}", t.index));
    click(cx, "arm-menu-4");
    assert_eq!(&*tracks(&ws, cx)[t.index].record_mode, "output-mono");
    right_click(cx, &format!("arm-{}", t.index));
    click(cx, "arm-menu-9");
    assert_eq!(&*tracks(&ws, cx)[t.index].monitor, "on");
    keys(cx, "secondary-z");
    assert_eq!(&*tracks(&ws, cx)[t.index].monitor, "auto", "one undo step");
    keys(cx, "secondary-z");
    assert_eq!(&*tracks(&ws, cx)[t.index].record_mode, "output");
    // "disabled": armed, listening, and Record writes no take
    right_click(cx, &format!("arm-{}", t.index));
    click(cx, "arm-menu-5");
    assert_eq!(&*tracks(&ws, cx)[t.index].record_mode, "off");
    click(cx, &format!("arm-{}", t.index));
    run_for(cx, Duration::from_millis(300));
    keys(cx, "r");
    run_until(cx, "recording", |cx| telemetry(&ws, cx, |t| t.position.recording));
    run_for(cx, Duration::from_millis(500));
    keys(cx, "shift-space");
    run_for(cx, Duration::from_millis(600));
    assert!(tracks(&ws, cx)[t.index].items.is_empty(), "a disabled track records nothing");
    // "Input and output…" opens the I/O menu
    right_click(cx, &format!("arm-{}", t.index));
    click(cx, "arm-menu-12");
    assert!(cx.debug_bounds("io-menu").is_some());
    let _ = std::fs::remove_dir_all(&song);
}

fn device_name_main(devices: &[lm_port::InputDeviceView]) -> String {
    crate::pages::composition::device_name("main", devices)
}

/// With the client's card offered, a track's header says the device as well as the channels, and the input menu lists
/// the channels of each card under its name; picking one of the client's changes the track's device
#[gpui::test]
fn the_header_names_the_input_device_and_the_menu_lists_both_cards(cx: &mut TestAppContext) {
    let song = folder("rec-input-devices");
    let (ws, cx) = open_session(cx, &song, true);
    run_until(cx, "the device reports its inputs", |cx| telemetry(&ws, cx, |t| !t.inputs.is_empty()));
    let devices = telemetry(&ws, cx, |t| t.input_devices.clone());
    assert_eq!(devices.iter().map(|d| &*d.id).collect::<Vec<_>>(), ["main", "client"]);
    let main_inputs = i64::from(devices[0].channels);
    add_first_track(&ws, cx);
    let t = tracks(&ws, cx).pop().expect("the track");
    assert_eq!(&*t.input_device, "main");
    let (short, full) = crate::pages::composition::input_summary(&t, &devices);
    assert!(short.ends_with(" · 1"), "the header says the channel after the device: {short}");
    assert!(short.contains(" · ") && !short.starts_with("1"), "and the device: {short}");
    assert!(
        full.contains("Ent. 1") && full.contains(&*device_name_main(&devices)),
        "the tooltip says it in full: {full}"
    );
    // the menu: None, then each card under its name: its channels and its stereo pairs
    click(cx, &format!("input-{}", t.index));
    assert!(cx.debug_bounds("io-menu").is_some());
    let pairs = (1..main_inputs.min(32)).step_by(2).count() as i64;
    let first_client_input = 2 + 1 + main_inputs.min(32) + pairs + 1;
    click(cx, &format!("io-menu-{first_client_input}"));
    let t = tracks(&ws, cx).pop().expect("the track");
    assert_eq!((&*t.input_device, t.input.clone()), ("client", vec![1]));
    let (short, _) = crate::pages::composition::input_summary(&t, &devices);
    assert!(short.starts_with("Placa do") || short.starts_with("Client c"), "the client\'s card by its name: {short}");
    assert!(short.ends_with(" · 1"), "{short}");
    keys(cx, "secondary-z");
    assert_eq!(&*tracks(&ws, cx).pop().expect("the track").input_device, "main", "one undo step");
    let _ = std::fs::remove_dir_all(&song);
}

/// A take that is being recorded is never left out of the window: the page turns when the cursor reaches its end, even
/// with the automatic scroll off (the default)
#[gpui::test]
fn the_page_turns_while_recording(cx: &mut TestAppContext) {
    let song = folder("rec-follow");
    let (ws, cx) = open_with_input(cx, &song);
    run_until(cx, "the device reports its inputs", |cx| telemetry(&ws, cx, |t| !t.inputs.is_empty()));
    add_first_track(&ws, cx);
    let t = tracks(&ws, cx).pop().expect("the track");
    click(cx, &format!("arm-{}", t.index));
    let comp = ws.read_with(cx, |ws, _| ws.composition.clone());
    // zoomed in: the window shows about a second
    comp.update(cx, |c, cx| {
        c.view.ticks_per_px = 1.0;
        cx.notify();
    });
    assert_eq!(comp.read_with(cx, |c, _| c.view.scroll_ticks), 0.0);
    keys(cx, "r");
    run_until(cx, "recording", |cx| telemetry(&ws, cx, |t| t.position.recording));
    run_until(cx, "the cursor is past the first window", |cx| telemetry(&ws, cx, |t| t.position.samples > 3 * 48_000));
    run_for(cx, Duration::from_millis(200));
    let scrolled = comp.read_with(cx, |c, _| c.view.scroll_ticks);
    assert!(scrolled > 0.0, "the page turned: {scrolled}");
    keys(cx, "shift-space");
    let _ = std::fs::remove_dir_all(&song);
}

/// A musician's overdub session through the interface: a guide, loop takes on a second track (the take switch, crop),
/// a nudge, a fade, a few more overdubs, undo of each step, save and reopen
#[gpui::test]
fn a_musician_overdubs_through_the_interface(cx: &mut TestAppContext) {
    let song = folder("rec-overdub");
    let (ws, cx) = open_with_input(cx, &song);
    run_until(cx, "the device reports its inputs", |cx| telemetry(&ws, cx, |t| t.inputs.len() >= 2));
    let comp = ws.read_with(cx, |ws, _| ws.composition.clone());
    let set = |ws: &Entity<Workspace>, cx: &mut VisualTestContext, path: &[&str], v: Value| {
        core(ws, cx).update(cx, |c, _| {
            c.report(|pt| pt.apply(lm_port::Label::new("test"), vec![lm_port::EditOp::set(lm_port::ROOT, path, v)]));
        });
        cx.run_until_parked();
    };

    // the guide: one take on track 1
    click(cx, "add-audio-track");
    click(cx, "add-audio-track");
    run_for(cx, Duration::from_millis(200));
    assert_eq!(tracks(&ws, cx).len(), 2);
    assert_eq!(tracks(&ws, cx).iter().map(|t| t.input.clone()).collect::<Vec<_>>(), vec![vec![1], vec![2]]);
    click(cx, "arm-0");
    run_for(cx, Duration::from_millis(300));
    keys(cx, "r");
    run_until(cx, "recording", |cx| telemetry(&ws, cx, |t| t.position.recording));
    run_for(cx, Duration::from_millis(1500));
    keys(cx, "shift-space");
    run_until(cx, "the guide", |cx| tracks(&ws, cx)[0].items.len() == 1);
    run_for(cx, Duration::from_millis(400));
    let guide = tracks(&ws, cx)[0].items[0].clone();
    assert_eq!(comp.read_with(cx, |c, _| c.selected_item), Some(guide.id), "the new take is selected after Stop");

    // overdub on track 2 over a one-bar loop: three laps become three takes of one item
    click(cx, "arm-0");
    click(cx, "arm-1");
    assert!(!tracks(&ws, cx)[0].armed && tracks(&ws, cx)[1].armed);
    set(&ws, cx, &["transport", "loop", "on"], Value::bool(true));
    set(&ws, cx, &["transport", "loop", "from"], Value::int(0));
    set(&ws, cx, &["transport", "loop", "to"], Value::int(1920));
    run_for(cx, Duration::from_millis(300));
    keys(cx, "r");
    run_for(cx, Duration::from_millis(7000));
    keys(cx, "shift-space");
    run_until(cx, "the loop takes", |cx| tracks(&ws, cx)[1].items.len() == 1);
    run_for(cx, Duration::from_millis(400));
    let item = tracks(&ws, cx)[1].items[0].clone();
    assert!(item.lanes.len() >= 3, "{} takes", item.lanes.len());
    assert_eq!(item.comp.len(), 1, "the newest take plays");
    assert_eq!(comp.read_with(cx, |c, _| c.selected_item), Some(item.id));

    // the take switch on the item (the musician zooms in to see it): the next take plays; undo puts the newest back
    comp.update(cx, |c, cx| {
        c.view.ticks_per_px = 8.0;
        cx.notify();
    });
    run_for(cx, Duration::from_millis(100));
    let before = item.comp[0].lane;
    click(cx, &format!("take-next-{}", item.id.number));
    let after = tracks(&ws, cx)[1].items[0].comp[0].lane;
    assert_ne!(before, after, "the switch changes the take that plays");
    keys(cx, "secondary-z");
    assert_eq!(tracks(&ws, cx)[1].items[0].comp[0].lane, before);

    // a fade, and a nudge with the keys: each is its own undo step
    set(&ws, cx, &["transport", "loop", "on"], Value::bool(false));
    core(&ws, cx).update(cx, |c, _| {
        c.report(|pt| {
            pt.apply(lm_port::Label::new("Fade"), vec![lm_port::EditOp::set(item.id, &["fadeIn"], Value::int(240))])
        });
    });
    assert_eq!(tracks(&ws, cx)[1].items[0].fade_in, 240);
    let start = tracks(&ws, cx)[1].items[0].start;
    keys(cx, "alt-right");
    assert_ne!(tracks(&ws, cx)[1].items[0].start, start, "the item moved by the nudge key");
    keys(cx, "secondary-z");
    assert_eq!(tracks(&ws, cx)[1].items[0].start, start);

    // the item's menu (right button): crop to the active take leaves one layer, explode makes a track per take;
    // each is one undo step
    let right_click = |cx: &mut VisualTestContext, p: gpui::Point<gpui::Pixels>| {
        cx.simulate_event(gpui::MouseDownEvent {
            position: p,
            modifiers: Modifiers::none(),
            button: gpui::MouseButton::Right,
            click_count: 1,
            first_mouse: false,
        });
        cx.simulate_mouse_up(p, gpui::MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    };
    let at = comp.read_with(cx, |c, _| c.item_point(item.id)).expect("the item is drawn");
    right_click(cx, at);
    click(cx, "clip-menu-crop");
    run_for(cx, Duration::from_millis(100));
    assert_eq!(tracks(&ws, cx)[1].items[0].lanes.len(), 1);
    keys(cx, "secondary-z");
    assert!(tracks(&ws, cx)[1].items[0].lanes.len() >= 3);
    let n_tracks = tracks(&ws, cx).len();
    let takes = tracks(&ws, cx)[1].items[0].lanes.len();
    right_click(cx, at);
    click(cx, "clip-menu-explode");
    run_for(cx, Duration::from_millis(100));
    assert_eq!(tracks(&ws, cx).len(), n_tracks + takes, "a track per take");
    keys(cx, "secondary-z");
    assert_eq!(tracks(&ws, cx).len(), n_tracks);

    // slip: the sound moves inside the item (10 ms later with Alt+., 1 ms earlier with Shift+Alt+,), the item stays
    comp.update(cx, |c, _| c.selected_item = Some(item.id));
    let offset = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| tracks(ws, cx)[1].items[0].lanes[0].offset;
    let (o0, start0) = (offset(&ws, cx), tracks(&ws, cx)[1].items[0].start);
    keys(cx, "alt-.");
    assert_eq!(offset(&ws, cx), o0 - 480, "10 ms at 48 kHz");
    keys(cx, "shift-alt-,");
    assert_eq!(offset(&ws, cx), o0 - 480 + 48, "1 ms the other way");
    assert_eq!(tracks(&ws, cx)[1].items[0].start, start0, "the item stays");
    keys(cx, "secondary-z");
    keys(cx, "secondary-z");
    assert_eq!(offset(&ws, cx), o0);
    // and with the mouse: Alt+drag inside the item slides the sound, free of the grid, the item staying; one undo step
    let alt = Modifiers { alt: true, ..Modifiers::none() };
    run_for(cx, Duration::from_millis(400));
    let at = comp.read_with(cx, |c, _| c.item_point(item.id)).expect("the item is drawn");
    cx.simulate_mouse_down(at, gpui::MouseButton::Left, alt);
    for k in 1..=10 {
        cx.simulate_mouse_move(point(at.x - px(4.0 * k as f32), at.y), gpui::MouseButton::Left, alt);
    }
    cx.simulate_mouse_up(point(at.x - px(40.0), at.y), gpui::MouseButton::Left, alt);
    cx.run_until_parked();
    // 40 px at 8 ticks a pixel, 25 frames a tick: the sound moved 8000 frames earlier in the item
    assert!((offset(&ws, cx) - (o0 + 8000)).abs() <= 2, "{} -> {}", o0, offset(&ws, cx));
    assert_eq!(tracks(&ws, cx)[1].items[0].start, start0, "the item stays");
    keys(cx, "secondary-z");
    assert_eq!(offset(&ws, cx), o0, "one undo step");

    // punch in over part of a take, with a bar of pre-roll: a new track, armed alone, the punch region two beats
    // inside bar 3, the cursor in bar 2
    click(cx, "add-audio-track");
    run_for(cx, Duration::from_millis(150));
    let last = tracks(&ws, cx).len() - 1;
    for t in tracks(&ws, cx) {
        if t.armed {
            click(cx, &format!("arm-{}", t.index));
        }
    }
    click(cx, &format!("arm-{last}"));
    set(&ws, cx, &["transport", "punch", "from"], Value::int(5760));
    set(&ws, cx, &["transport", "punch", "to"], Value::int(7680));
    set(&ws, cx, &["transport", "preRoll", "bars"], Value::int(1));
    keys(cx, "secondary-shift-p");
    assert!(model::song(&root(&ws, cx)).punch_on, "Ctrl/Cmd+Shift+P turns the punch on");
    core(&ws, cx).update(cx, |c, _| c.port_mut().run_action("transport.locate".into(), Value::int(3840)).ok());
    run_for(cx, Duration::from_millis(200));
    keys(cx, "r");
    run_until(cx, "the pre-roll is announced", |cx| telemetry(&ws, cx, |t| t.pre_roll));
    run_until(cx, "recording", |cx| telemetry(&ws, cx, |t| t.position.recording));
    run_until(cx, "past the punch", |cx| telemetry(&ws, cx, |t| t.position.samples > 8000 * 25));
    keys(cx, "shift-space");
    run_until(cx, "the punched take", |cx| tracks(&ws, cx)[last].items.len() == 1);
    let punched = tracks(&ws, cx)[last].items[0].clone();
    assert!(
        (5700..=5760).contains(&punched.start),
        "the item starts at the punch-in (less the latency): {}",
        punched.start
    );
    assert_eq!(punched.length, 1920, "and is as long as the region");
    keys(cx, "secondary-shift-p");
    set(&ws, cx, &["transport", "preRoll", "bars"], Value::int(0));

    // four more overdubs on new tracks, each armed alone: the project stays responsive
    let mut worst = Duration::ZERO;
    for n in 0..4 {
        click(cx, "add-audio-track");
        run_for(cx, Duration::from_millis(150));
        let count = tracks(&ws, cx).len();
        for t in tracks(&ws, cx) {
            if t.armed {
                click(cx, &format!("arm-{}", t.index));
            }
        }
        click(cx, &format!("arm-{}", count - 1));
        keys(cx, "r");
        let end = Instant::now() + Duration::from_millis(900);
        while Instant::now() < end {
            let t0 = Instant::now();
            run_for(cx, Duration::from_millis(20));
            worst = worst.max(t0.elapsed() - Duration::from_millis(20));
        }
        keys(cx, "shift-space");
        run_until(cx, "the overdub", |cx| tracks(&ws, cx)[count - 1].items.len() == 1);
        assert_eq!(tracks(&ws, cx).len(), 4 + n);
    }
    assert!(worst < Duration::from_millis(250), "a frame took {worst:?} while recording");

    // saved and opened again: the same project
    keys(cx, "secondary-s");
    run_for(cx, Duration::from_millis(400));
    let before = root(&ws, cx).without("meta");
    core(&ws, cx).update(cx, |c, _| {
        let _ = c
            .port_mut()
            .run_action("project.open".into(), Value::object([("folder", Value::text(song.to_string_lossy()))]));
    });
    run_until(cx, "the project opens", |cx| {
        core(&ws, cx).read_with(cx, |c, _| c.port().loading(&Target::Project)) == Loading::Ready
    });
    assert_eq!(root(&ws, cx).without("meta"), before);
    let _ = std::fs::remove_dir_all(&song);
}

// ---------------------------------------------------------------------------------------------------------------
// Screenshots of a recording session (LM_SHOTS=<folder>), rendered offscreen with the pattern of tests/shots.rs: the
// headless app context on the real text system, the window never shown, events dispatched on that window

mod shots {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use gpui::{
        AnyWindowHandle, AppContext, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
        MouseUpEvent, Pixels, PlatformInput, Point, point, px, size,
    };
    use gpui_component::Root;
    use lm_base::Label;
    use lm_port::*;
    use lm_session::{LocalPort, Session, SessionConfig};
    use lm_state::{PathStep, ROOT, Value};

    use crate::workspace::{self, Workspace};

    /// Short tone bursts, one every half second: a waveform that looks like a played part
    #[derive(Default)]
    struct Burst;

    impl lm_io::DummySource for Burst {
        fn fill(&mut self, first: u64, _: lm_base::HostTime, inputs: &mut [Vec<f32>], frames: usize) {
            for (c, ch) in inputs.iter_mut().enumerate() {
                for (i, x) in ch[..frames].iter_mut().enumerate() {
                    let f = first + i as u64;
                    let t = (f % 24_000) as f32 / 48_000.0;
                    let env = (-t * 9.0).exp() * if f % 24_000 < 24_000 { 1.0 } else { 0.0 };
                    let hz = 196.0 * (1.0 + c as f32 * 0.5);
                    *x = (t * hz * std::f32::consts::TAU).sin() * env * 0.6;
                }
            }
        }
    }

    fn context() -> HeadlessAppContext {
        let text = crate::tests::shots_text_system();
        HeadlessAppContext::with_platform(text, Arc::new(()), || gpui_platform::current_headless_renderer())
    }

    fn open(cx: &mut HeadlessAppContext, port: Box<dyn CorePort>) -> AnyWindowHandle {
        let prefs = port.preferences().clone();
        cx.update(|cx| workspace::start(cx, &prefs));
        let mut p = Some(port);
        let handle = cx
            .open_window(size(px(1280.), px(800.)), move |window, cx| {
                let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
                cx.new(|cx| Root::new(ws, window, cx))
            })
            .expect("the window opens");
        cx.run_until_parked();
        handle.into()
    }

    /// Harness only, for the STATIC shots: the port as it is, except that `telemetry()` answers the snapshot taken when
    /// the window opened, with the meters, the input levels and the load at zero. The live meters come from the audio
    /// thread, so a static shot would differ between two runs. The flag is switched off before a live shot.
    struct Frozen {
        inner: Box<dyn CorePort>,
        frozen: Arc<AtomicBool>,
        view: TelemetryView,
    }

    impl CorePort for Frozen {
        fn pump(&mut self) -> bool {
            self.inner.pump()
        }
        fn finished(&mut self) -> Vec<(RequestId, Finished)> {
            self.inner.finished()
        }
        fn root(&self) -> &Value {
            self.inner.root()
        }
        fn find(&self, id: NodeId) -> Option<Value> {
            self.inner.find(id)
        }
        fn feed(&mut self, topic: Topic) -> Feed {
            self.inner.feed(topic)
        }
        fn drain(&self, feed: &mut Feed) -> Option<Diff> {
            self.inner.drain(feed)
        }
        fn modified(&self) -> bool {
            self.inner.modified()
        }
        fn can_undo(&self) -> bool {
            self.inner.can_undo()
        }
        fn can_redo(&self) -> bool {
            self.inner.can_redo()
        }
        fn apply(&mut self, label: Label, ops: Vec<EditOp>) -> Pending<Applied> {
            self.inner.apply(label, ops)
        }
        fn run_action(&mut self, action: ActionId, params: Value) -> Pending<()> {
            self.inner.run_action(action, params)
        }
        fn undo(&mut self) -> Pending<()> {
            self.inner.undo()
        }
        fn redo(&mut self) -> Pending<()> {
            self.inner.redo()
        }
        fn begin_gesture(&mut self, label: Label) -> GestureId {
            self.inner.begin_gesture(label)
        }
        fn gesture_apply(&mut self, g: &GestureId, ops: Vec<EditOp>) {
            self.inner.gesture_apply(g, ops)
        }
        fn gesture_commit(&mut self, g: GestureId) {
            self.inner.gesture_commit(g)
        }
        fn gesture_cancel(&mut self, g: GestureId) {
            self.inner.gesture_cancel(g)
        }
        fn param_write(&mut self, node: NodeId, param: &str, value: f32) {
            self.inner.param_write(node, param, value)
        }
        fn note_on(&mut self, track: NodeId, key: u8, velocity: u8) {
            self.inner.note_on(track, key, velocity)
        }
        fn note_off(&mut self, track: NodeId, key: u8) {
            self.inner.note_off(track, key)
        }
        fn all_notes_off(&mut self, track: NodeId) {
            self.inner.all_notes_off(track)
        }
        fn loading(&self, target: &Target) -> Loading {
            self.inner.loading(target)
        }
        fn activity(&self) -> Vec<OperationInfo> {
            self.inner.activity()
        }
        fn cancel(&mut self, op: OperationId) {
            self.inner.cancel(op)
        }
        fn notices(&mut self) -> Vec<Notice> {
            self.inner.notices()
        }
        fn dismiss_notice(&mut self, id: u64) {
            self.inner.dismiss_notice(id)
        }
        fn telemetry(&self) -> &TelemetryView {
            if self.frozen.load(Ordering::SeqCst) { &self.view } else { self.inner.telemetry() }
        }
        fn peaks(&mut self, resource: &Resource, level: u8, from: u64, to: u64) -> Pending<PeakBlock> {
            self.inner.peaks(resource, level, from, to)
        }
        fn tempo_map(&self) -> Arc<TempoMap> {
            self.inner.tempo_map()
        }
        fn display(&self, node: NodeId) -> Option<DisplayView> {
            self.inner.display(node)
        }
        fn param_range(&self, node: NodeId, key: &str) -> Option<ParamRange> {
            self.inner.param_range(node, key)
        }
        fn preferences(&self) -> &Value {
            self.inner.preferences()
        }
        fn set_preference(&mut self, path: Vec<PathStep>, value: Value) -> Pending<()> {
            self.inner.set_preference(path, value)
        }
        fn config_dir(&self) -> Option<std::path::PathBuf> {
            self.inner.config_dir()
        }
        fn status(&self) -> &Value {
            self.inner.status()
        }
        fn devices(&mut self) -> Pending<Vec<DeviceInfo>> {
            self.inner.devices()
        }
        fn browse(&mut self, page: BrowsePage, parent: Option<EntryId>, show_hidden: bool) -> Pending<Vec<BrowseEntry>> {
            self.inner.browse(page, parent, show_hidden)
        }
        fn search(&mut self, query: &str) -> Pending<Vec<BrowseEntry>> {
            self.inner.search(query)
        }
        fn prepare_preview(&mut self, entry: EntryId) -> Pending<Preview> {
            self.inner.prepare_preview(entry)
        }
        fn preview_play(&mut self, entry: EntryId, from: i64) {
            self.inner.preview_play(entry, from)
        }
        fn preview_stop(&mut self) {
            self.inner.preview_stop()
        }
        fn set_favorite(&mut self, entry: EntryId, on: bool) -> Pending<()> {
            self.inner.set_favorite(entry, on)
        }
        fn import(&mut self, path: std::path::PathBuf) -> Pending<Resource> {
            self.inner.import(path)
        }
        fn import_server(&mut self, path: std::path::PathBuf) -> Pending<Resource> {
            self.inner.import_server(path)
        }
        fn send_file(&mut self, path: std::path::PathBuf, use_: FileUse) -> Pending<()> {
            self.inner.send_file(path, use_)
        }
        fn download(&mut self, file: &str, to: std::path::PathBuf) -> Pending<()> {
            self.inner.download(file, to)
        }
        fn library_roots(&self) -> Vec<std::path::PathBuf> {
            self.inner.library_roots()
        }
        fn remote(&self) -> Option<RemoteInfo> {
            self.inner.remote()
        }
        fn plugins(&self) -> Vec<PluginInfo> {
            self.inner.plugins()
        }
        fn plugin_schema(&self, plugin: &str) -> Option<NodeSchema> {
            self.inner.plugin_schema(plugin)
        }
        fn ui(&self) -> &Value {
            self.inner.ui()
        }
        fn set_ui(&mut self, path: Vec<PathStep>, value: Value) -> Pending<()> {
            self.inner.set_ui(path, value)
        }
        fn midi_learn(&mut self, target: MapTarget, scope: MapScope) -> Pending<LearnId> {
            self.inner.midi_learn(target, scope)
        }
        fn midi_learn_button(&mut self, target: MapTarget, scope: MapScope, button: Option<Button>) -> Pending<LearnId> {
            self.inner.midi_learn_button(target, scope, button)
        }
        fn cancel_learn(&mut self, id: LearnId) {
            self.inner.cancel_learn(id)
        }
        fn learning(&self) -> Option<LearnId> {
            self.inner.learning()
        }
        fn unmap(&mut self, target: &MapTarget, scope: MapScope) -> Pending<()> {
            self.inner.unmap(target, scope)
        }
        fn drain_midi_ui(&mut self, out: &mut Vec<MidiUiAction>) {
            self.inner.drain_midi_ui(out)
        }
        fn midi_activity(&self, since: u64) -> (u64, Vec<MidiActivity>) {
            self.inner.midi_activity(since)
        }
        fn client_midi_devices(&mut self, owner: u64, devices: Vec<String>) {
            self.inner.client_midi_devices(owner, devices)
        }
        fn client_midi(&mut self, owner: u64, device: &str, bytes: [u8; 3], at: HostTime) {
            self.inner.client_midi(owner, device, bytes, at)
        }
    }

    /// Opens the window with the port frozen (see `Frozen`); the flag is returned to switch it off for live shots
    fn open_frozen(cx: &mut HeadlessAppContext, port: Box<dyn CorePort>) -> (AnyWindowHandle, Arc<AtomicBool>) {
        let mut view = port.telemetry().clone();
        view.meters.clear();
        view.inputs.iter_mut().for_each(|x| *x = 0.0);
        view.load = 0.0;
        let frozen = Arc::new(AtomicBool::new(true));
        let wrapped = Box::new(Frozen { inner: port, frozen: frozen.clone(), view });
        (open(cx, wrapped), frozen)
    }

    fn run_for(cx: &mut HeadlessAppContext, wall: Duration) {
        let end = Instant::now() + wall;
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            cx.advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
    }

    fn shot(cx: &mut HeadlessAppContext, w: AnyWindowHandle, dir: &PathBuf, name: &str) {
        cx.update_window(w, |_, window, _| window.refresh()).expect("the window");
        cx.run_until_parked();
        let img = cx.capture_screenshot(w).expect("the window renders");
        img.save(dir.join(format!("{name}.png"))).expect("the PNG is written");
        eprintln!("shot: {name}");
    }

    fn dispatch(cx: &mut HeadlessAppContext, w: AnyWindowHandle, event: PlatformInput) {
        cx.update_window(w, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .expect("the window takes the event");
        cx.run_until_parked();
    }

    fn press(cx: &mut HeadlessAppContext, w: AnyWindowHandle, at: Point<Pixels>, button: MouseButton) {
        dispatch(
            cx,
            w,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: at,
                modifiers: Modifiers::none(),
                pressed_button: None,
            }),
        );
        dispatch(
            cx,
            w,
            PlatformInput::MouseDown(MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button,
                click_count: 1,
                first_mouse: false,
            }),
        );
        dispatch(
            cx,
            w,
            PlatformInput::MouseUp(MouseUpEvent { position: at, modifiers: Modifiers::none(), button, click_count: 1 }),
        );
    }

    fn click_at(cx: &mut HeadlessAppContext, w: AnyWindowHandle, at: Point<Pixels>) {
        press(cx, w, at, MouseButton::Left);
    }

    fn right_click(cx: &mut HeadlessAppContext, w: AnyWindowHandle, at: Point<Pixels>) {
        press(cx, w, at, MouseButton::Right);
    }

    fn action(cx: &mut HeadlessAppContext, w: AnyWindowHandle, a: Box<dyn gpui::Action>) {
        cx.update_window(w, |_, window, cx| window.dispatch_action(a, cx)).expect("the window takes the action");
        cx.run_until_parked();
    }

    fn track(s: &mut Session, name: &str, channel: i64, armed: bool) {
        let n = s.document().root().get("tracks").map_or(0, Value::len);
        s.document_mut()
            .transact(Label::new("shots.track"), |e| {
                let input =
                    Value::object([("device", Value::text("main")), ("channels", Value::list([Value::int(channel)]))]);
                let t = Value::object([("name", Value::text(name)), ("armed", Value::bool(armed)), ("input", input)]);
                e.insert(ROOT, "tracks", n, t)?;
                Ok(())
            })
            .expect("track");
    }

    fn transport(s: &mut Session, path: &[&str], v: Value) {
        let mut steps = vec![PathStep::key("transport")];
        steps.extend(path.iter().map(|k| PathStep::key(*k)));
        s.document_mut().transact(Label::new("shots.transport"), |e| e.set(ROOT, &steps, v)).expect("transport");
    }

    fn session(dir: &std::path::Path) -> Session {
        let mut config = SessionConfig::headless(dir.join("untitled")).expect("config");
        config.dummy_source = Some(|| Box::new(Burst));
        let mut s = Session::new(config).expect("a session");
        s.create(dir.join("Sessao")).expect("a project");
        track(&mut s, "Violao", 1, true);
        track(&mut s, "Voz", 2, false);
        track(&mut s, "Baixo", 1, false);
        let _ = s.settle(Duration::from_secs(10));
        s
    }

    #[test]
    fn recording_shots() {
        let Some(dir) = std::env::var_os("LM_SHOTS").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let scratch = std::env::temp_dir().join(format!("lm-rec-shots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();

        // 1. armed and idle: the meter lives, the armed track is told apart
        let mut cx = context();
        let (w, frozen) = open_frozen(&mut cx, Box::new(LocalPort::new(session(&scratch.join("a")))));
        run_for(&mut cx, Duration::from_millis(800));
        shot(&mut cx, w, &dir, "01-armed-idle");
        frozen.store(false, Ordering::SeqCst);

        // 2. Record (count-in off): the live take grows
        action(&mut cx, w, Box::new(crate::actions::Record));
        run_for(&mut cx, Duration::from_millis(1500));
        shot(&mut cx, w, &dir, "02-recording-1s");
        run_for(&mut cx, Duration::from_millis(1500));
        shot(&mut cx, w, &dir, "03-recording-3s");

        // 3. Stop: the item
        action(&mut cx, w, Box::new(crate::actions::Stop));
        run_for(&mut cx, Duration::from_millis(300));
        shot(&mut cx, w, &dir, "04a-stopped-300ms");
        run_for(&mut cx, Duration::from_millis(4000));
        shot(&mut cx, w, &dir, "04-stopped-take");
        drop(cx);

        // 4. loop recording over a two-bar selection with punch on: takes
        let mut s = session(&scratch.join("b"));
        transport(&mut s, &["loop", "on"], Value::bool(true));
        transport(&mut s, &["loop", "from"], Value::int(0));
        transport(&mut s, &["loop", "to"], Value::int(7680));
        transport(&mut s, &["punch", "on"], Value::bool(true));
        transport(&mut s, &["punch", "from"], Value::int(1920));
        transport(&mut s, &["punch", "to"], Value::int(6720));
        transport(&mut s, &["metronome", "countIn"], Value::int(1));
        let mut cx = context();
        let (w, frozen) = open_frozen(&mut cx, Box::new(LocalPort::new(s)));
        run_for(&mut cx, Duration::from_millis(500));
        shot(&mut cx, w, &dir, "05-loop-and-punch-set");
        frozen.store(false, Ordering::SeqCst);
        action(&mut cx, w, Box::new(crate::actions::Record));
        run_for(&mut cx, Duration::from_millis(700));
        shot(&mut cx, w, &dir, "06-count-in");
        run_for(&mut cx, Duration::from_millis(12000));
        shot(&mut cx, w, &dir, "07-loop-recording");
        action(&mut cx, w, Box::new(crate::actions::Stop));
        run_for(&mut cx, Duration::from_millis(2000));
        shot(&mut cx, w, &dir, "08-loop-takes-done");

        drop(cx);

        // 5. the pre-roll's popover, the chip with bars and seconds, the arm menu, the input menu with both cards
        let mut config = SessionConfig::headless(scratch.join("c").join("untitled")).expect("config");
        config.dummy_source = Some(|| Box::new(Burst));
        config.client_card = Some(lm_session::client_card::ClientCardConfig {
            bind: "127.0.0.1:0".parse().expect("addr"),
            token: "t".into(),
            inputs: 2,
            outputs: 2,
            jitter_ms: 30,
        });
        let mut s = Session::new(config).expect("a session");
        s.create(scratch.join("c").join("Sessao")).expect("a project");
        track(&mut s, "Violao", 1, true);
        track(&mut s, "Voz", 2, false);
        s.document_mut()
            .transact(Label::new("shots.client"), |e| {
                let input =
                    Value::object([("device", Value::text("client")), ("channels", Value::list([Value::int(1)]))]);
                let t =
                    Value::object([("name", Value::text("Cliente")), ("armed", Value::bool(false)), ("input", input)]);
                e.insert(ROOT, "tracks", 2, t)?;
                Ok(())
            })
            .expect("track");
        transport(&mut s, &["preRoll", "bars"], Value::int(1));
        transport(&mut s, &["preRoll", "seconds"], Value::real(0.5).expect("real"));
        transport(&mut s, &["metronome", "countIn"], Value::int(7));
        let _ = s.settle(Duration::from_secs(10));
        let mut cx = context();
        let (w, _frozen) = open_frozen(&mut cx, Box::new(LocalPort::new(s)));
        run_for(&mut cx, Duration::from_millis(600));
        shot(&mut cx, w, &dir, "10-chips-with-seconds-and-a-free-count-in");
        right_click(&mut cx, w, point(px(841.), px(17.)));
        shot(&mut cx, w, &dir, "11-pre-roll-popover");
        click_at(&mut cx, w, point(px(300.), px(600.)));
        right_click(&mut cx, w, point(px(917.), px(17.)));
        shot(&mut cx, w, &dir, "12-count-in-popover");
        click_at(&mut cx, w, point(px(300.), px(600.)));
        right_click(&mut cx, w, point(px(37.), px(193.)));
        shot(&mut cx, w, &dir, "13-arm-menu-of-an-audio-track");
        click_at(&mut cx, w, point(px(300.), px(600.)));
        click_at(&mut cx, w, point(px(148.), px(219.)));
        shot(&mut cx, w, &dir, "14-input-menu-with-both-cards");
        click_at(&mut cx, w, point(px(900.), px(600.)));
        shot(&mut cx, w, &dir, "15-headers-with-the-devices");
        drop(cx);

        let _ = std::fs::remove_dir_all(&scratch);
    }
}
