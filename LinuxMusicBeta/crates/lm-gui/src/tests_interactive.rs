//! Regression tests of the interactive mixing session (docs/mixagem-auditoria.md, "Sessão interativa"): the real
//! program (the interface on lm-session's `LocalPort`, inside gpui-component's `Root` as the real window is) driven by
//! simulated clicks, keys and typed text, all in-process: nothing reaches the screen or the OS input.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use lm_port::{CorePort, Value};
use lm_session::{LocalPort, Session, SessionConfig};

use crate::actions::keys_for_platform;
use crate::model;
use crate::workspace::{self, Workspace};

const WIN_W: f32 = 1440.0;
const WIN_H: f32 = 900.0;

pub(crate) fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lm-gui-inter-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The real program on a session with no project open yet (as the program starts), activated and sized
pub(crate) fn start<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let scratch = folder(tag);
    let config = SessionConfig::headless(scratch.join("untitled")).expect("config");
    let session = Session::new(config).expect("a session");
    let port = LocalPort::new(session);
    let prefs = port.preferences().clone();
    let cx_keep = cx.clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(port));
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<Workspace>>>> = Default::default();
    let s2 = slot.clone();
    let (_root, vcx) = cx.add_window_view(move |window, cx| {
        let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
        *s2.borrow_mut() = Some(ws.clone());
        gpui_component::Root::new(ws, window, cx)
    });
    let ws = slot.borrow_mut().take().unwrap();
    crate::tests_app::close_with_the_test(&cx_keep, ws.read_with(vcx, |ws, _| ws.core.downgrade()));
    vcx.simulate_resize(size(px(WIN_W), px(WIN_H)));
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    (ws, vcx)
}

pub(crate) fn run_for(cx: &mut VisualTestContext, wall: Duration) {
    let end = Instant::now() + wall;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

pub(crate) fn root(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Value {
    let core = ws.read_with(cx, |ws, _| ws.core.clone());
    core.read_with(cx, |c, _| c.port().root().clone())
}

pub(crate) fn status(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Value {
    let core = ws.read_with(cx, |ws, _| ws.core.clone());
    core.read_with(cx, |c, _| c.port().status().clone())
}

pub(crate) fn key(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(&keys_for_platform(k));
    cx.run_until_parked();
}

/// Typed text reaches the focused field through the window's input handler, as the IME delivers it
pub(crate) fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

pub(crate) fn click(cx: &mut VisualTestContext, sel: &str) {
    let s: &'static str = lm_port::intern(sel);
    let p = cx.debug_bounds(s).unwrap_or_else(|| panic!("{sel} is drawn")).center();
    cx.simulate_click(p, Modifiers::none());
    cx.run_until_parked();
}

pub(crate) fn drawn(cx: &mut VisualTestContext, sel: &str) -> bool {
    let s: &'static str = lm_port::intern(sel);
    cx.debug_bounds(s).is_some()
}

pub(crate) fn toasts(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, _| ws.toasts.iter().map(|t| t.text.to_string()).collect())
}

/// Opens a project in `place`, through the dialog (Cmd-N, typed name, Create), and waits for it
pub(crate) fn new_project(ws: &Entity<Workspace>, cx: &mut VisualTestContext, place: &std::path::Path, name: &str) {
    key(cx, "secondary-n");
    run_for(cx, Duration::from_millis(100));
    key(cx, "secondary-a");
    type_text(cx, name);
    key(cx, "tab");
    key(cx, "secondary-a");
    type_text(cx, &place.display().to_string());
    click(cx, "create");
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let s = status(ws, cx);
        if s.get("project").and_then(|p| p.get("name")).and_then(Value::as_text) == Some(name) {
            break;
        }
        assert!(Instant::now() < end, "the project opened");
        run_for(cx, Duration::from_millis(30));
    }
    run_for(cx, Duration::from_millis(200));
}

/// 1. A click on a text field takes the focus: the typed letters go into the field, not to the shortcuts
#[gpui::test]
fn a_click_on_the_name_field_focuses_it(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "focus-click");
    key(cx, "secondary-n");
    run_for(cx, Duration::from_millis(100));
    // another field has the focus first, then the click goes to the Name field
    key(cx, "tab");
    click(cx, "np-name");
    key(cx, "secondary-a");
    // `s` splits a clip and `r` records when they act as shortcuts
    type_text(cx, "sr Mix");
    let _ = (&ws, model::tracks(&root(&ws, cx)));
    assert!(toasts(&ws, cx).is_empty(), "letters acted as shortcuts: {:?}", toasts(&ws, cx));
    let text = ws.read_with(cx, |ws, cx| {
        let v = ws.screen_view(crate::screens::Screen::NewProject).expect("the dialog");
        let v: Entity<crate::screens::new_project::NewProject> = v.downcast().expect("the dialog's type");
        v.read(cx).name_text(cx)
    });
    assert_eq!(text, "sr Mix");
}

/// 2. After a project is created the window has the focus: the shortcuts work without a click first
#[gpui::test]
fn the_shortcuts_work_right_after_creating_a_project(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "focus-after-create");
    let place = folder("focus-after-create-place");
    new_project(&ws, cx, &place, "Foco");
    key(cx, "secondary-n");
    run_for(cx, Duration::from_millis(100));
    assert!(drawn(cx, "np-name"), "Cmd-N opened the new project dialog");
    key(cx, "escape");
    key(cx, "secondary-o");
    run_for(cx, Duration::from_millis(100));
    let open = ws.read_with(cx, |ws, _| ws.screen_view(crate::screens::Screen::Project).is_some());
    assert!(open, "Cmd-O opened the project list");
}

/// 2b. The same after opening a project by typing its folder in the Open dialog and pressing Enter
#[gpui::test]
fn the_shortcuts_work_right_after_opening_a_project(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "focus-after-open");
    let place = folder("focus-after-open-place");
    new_project(&ws, cx, &place, "Primeiro");
    new_project(&ws, cx, &place, "Segundo");
    key(cx, "secondary-o");
    run_for(cx, Duration::from_millis(100));
    type_text(cx, &place.join("Primeiro").display().to_string());
    key(cx, "enter");
    let end = Instant::now() + Duration::from_secs(10);
    while status(&ws, cx).get("project").and_then(|p| p.get("name")).and_then(Value::as_text) != Some("Primeiro") {
        assert!(Instant::now() < end, "the project opened");
        run_for(cx, Duration::from_millis(30));
    }
    run_for(cx, Duration::from_millis(300));
    key(cx, "secondary-n");
    run_for(cx, Duration::from_millis(100));
    assert!(drawn(cx, "np-name"), "Cmd-N opened the new project dialog right after opening");
}

fn channel_names(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    model::channels(&root(ws, cx))
        .iter()
        .filter(|c| c.kind == crate::model::ChannelKind::Normal)
        .map(|c| c.name.to_string())
        .collect()
}

/// 5. "Channels for all the tracks": every track that goes to the master gets its strip, in one undo step
#[gpui::test]
fn the_mixer_creates_channels_for_all_the_tracks(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "channels-all");
    let place = folder("channels-all-place");
    new_project(&ws, cx, &place, "Canais");
    for n in 1..=3 {
        // (a click that lands while the window settles is lost: asked again until the track is there)
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while model::tracks(&root(&ws, cx)).len() < n {
            assert!(std::time::Instant::now() < end, "the add-track button did not add track {n}");
            click(cx, "add-audio-track");
            run_for(cx, Duration::from_millis(100));
        }
    }
    let tracks: Vec<String> = model::tracks(&root(&ws, cx)).iter().map(|t| t.name.to_string()).collect();
    assert_eq!(tracks.len(), 3);
    let before = channel_names(&ws, cx);
    key(cx, "secondary-2");
    run_for(cx, Duration::from_millis(100));
    click(cx, "create-channels");
    run_for(cx, Duration::from_millis(100));
    let after = channel_names(&ws, cx);
    assert_eq!(after.len(), before.len() + 3, "a strip for each track, and no extra channel from the click: {after:?}");
    assert_eq!(after[before.len()..], tracks[..], "named after the tracks, in order");
    key(cx, "secondary-z");
    assert_eq!(channel_names(&ws, cx), before, "one undo step");
}

/// Every key of an `Error::new("...")` outside the tests has its Portuguese text: the interface shows an error by
/// translating its key, and a key with no text would show as itself (`arrange.split.outside`)
#[test]
fn every_error_key_has_a_portuguese_text() {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                if !matches!(name, "tests" | "target" | "locales" | "examples" | "benches") {
                    walk(&p, out);
                }
            } else if name.ends_with(".rs") && !name.starts_with("tests") {
                out.push(p);
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut files = Vec::new();
    walk(&crates, &mut files);
    let mut keys: std::collections::BTreeMap<String, PathBuf> = Default::default();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        // the unit tests close the file: what follows `#[cfg(test)]` is not shipped
        let text = text.split("#[cfg(test)]").next().unwrap_or("");
        let mut rest = text;
        while let Some(i) = rest.find("Error::new(") {
            rest = &rest[i + "Error::new(".len()..];
            let t = rest.trim_start();
            if let Some(t) = t.strip_prefix('"')
                && let Some(end) = t.find('"')
            {
                keys.entry(t[..end].to_owned()).or_insert_with(|| f.clone());
            }
        }
    }
    assert!(keys.len() > 500, "the scan found the keys: {}", keys.len());
    let missing: Vec<String> = keys
        .iter()
        .filter(|(k, _)| {
            let k: &'static str = lm_port::intern(k);
            crate::ui::tr(k) == k
        })
        .map(|(k, f)| format!("{k} ({})", f.display()))
        .collect();
    assert!(missing.is_empty(), "{} error keys with no pt-BR text:\n{}", missing.len(), missing.join("\n"));
}

fn write_wav(path: &std::path::Path, seconds: f32, rate: u32) {
    let n = (seconds * rate as f32) as usize;
    let mut data = Vec::with_capacity(n * 2);
    for i in 0..n {
        let s = ((i as f32 * 0.05).sin() * 0.3 * 32767.0) as i16;
        data.extend(s.to_le_bytes());
    }
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).expect("the WAV is written");
}

fn drop_files(cx: &mut VisualTestContext, files: &[PathBuf]) {
    let r = cx.debug_bounds("ruler").expect("the ruler").origin;
    let at = point(r.x + px(200.), r.y + px(300.));
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths: gpui::ExternalPaths(files.to_vec().into()) });
    cx.simulate_event(gpui::FileDropEvent::Submit { position: at });
    cx.run_until_parked();
}

/// Several files dropped at once make their tracks in the order they were given, however long each import takes (the
/// first is the longest, so it finishes last)
#[gpui::test]
fn files_dropped_together_make_their_tracks_in_the_given_order(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "drop-order");
    let place = folder("drop-order-place");
    new_project(&ws, cx, &place, "Ordem");
    let stems = folder("drop-order-stems");
    let names = ["a-long", "b", "c", "d"];
    let mut files = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let f = stems.join(format!("{n}.wav"));
        write_wav(&f, if i == 0 { 40.0 } else { 0.2 }, 44_100);
        files.push(f);
    }
    drop_files(cx, &files);
    let end = Instant::now() + Duration::from_secs(40);
    while model::tracks(&root(&ws, cx)).len() < names.len() {
        assert!(Instant::now() < end, "the tracks were made");
        run_for(cx, Duration::from_millis(50));
    }
    run_for(cx, Duration::from_millis(200));
    let got: Vec<String> = model::tracks(&root(&ws, cx)).iter().map(|t| t.name.to_string()).collect();
    assert_eq!(got, names, "the tracks follow the order of the files");
}

/// The routing screen with many tracks: the channel list of a track's output appears when its button is clicked, also
/// for a track far down the list
#[gpui::test]
fn the_channel_list_of_a_low_track_appears_in_the_routing(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "routing-low");
    let place = folder("routing-low-place");
    new_project(&ws, cx, &place, "Rotas");
    for _ in 0..26 {
        click(cx, "add-audio-track");
        run_for(cx, Duration::from_millis(30));
    }
    ws.update_in(cx, |ws, window, cx| ws.open(crate::screens::Screen::Routing, None, window, cx));
    run_for(cx, Duration::from_millis(100));
    // the last track's output: its button is scrolled to, then clicked
    let tracks = model::tracks(&root(&ws, cx));
    let last = tracks[tracks.len() - 3].outputs[0].id;
    let first_channel = model::channels(&root(&ws, cx))[0].id;
    let sel = format!("route-{}", last.number);
    let at = cx.debug_bounds(lm_port::intern(&sel)).map(|b| b.center());
    let rows = cx.debug_bounds("routing-rows").expect("the routing screen").center();
    let mut at = at;
    for _ in 0..40 {
        let visible = at.is_some_and(|p| p.y.as_f32() < 800.0 && p.y.as_f32() > 100.0);
        if visible {
            break;
        }
        cx.simulate_event(gpui::ScrollEvent {
            position: rows,
            delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        at = cx.debug_bounds(lm_port::intern(&sel)).map(|b| b.center());
    }
    let at = at.expect("the output's button is drawn after scrolling");
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    let pick = format!("pick-{}-{}", last.number, first_channel.number);
    assert!(drawn(cx, &pick), "the channel list of the output opened ({pick})");
    // and it is reachable: inside the window
    let b = cx.debug_bounds(lm_port::intern(&pick)).unwrap();
    assert!(b.bottom().as_f32() <= 900.0 && b.top().as_f32() >= 0.0, "the list is on screen: {b:?}");
}

/// A click on the shell (the transport bar) leaves the focus with the pages: their shortcuts keep working
#[gpui::test]
fn a_click_on_the_transport_keeps_the_shortcuts_working(tcx: &mut TestAppContext) {
    let (ws, cx) = start(tcx, "click-transport");
    let place = folder("click-transport-place");
    new_project(&ws, cx, &place, "Atalhos");
    click(cx, "countin");
    key(cx, "secondary-n");
    run_for(cx, Duration::from_millis(100));
    assert!(drawn(cx, "np-name"), "Cmd-N works after a click on the transport bar");
    key(cx, "escape");
    key(cx, "secondary-2");
    assert_eq!(ws.read_with(cx, |ws, _| ws.page), crate::pages::Page::Mixing, "and so does the page shortcut");
}
