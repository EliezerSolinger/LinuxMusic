//! Screenshots for the visual checks, rendered offscreen. GPUI's headless app context draws the real program's
//! window on the headless Metal renderer, with the Apple text system (the real fonts), and reads the pixels back.
//! The window is never shown and no input reaches the system: the states are set in the interface document before
//! the panel opens, and a hover or a menu is a simulated event on that window. Runs only when `LM_SHOTS=<folder>` is
//! set; it writes one PNG per state there.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, AppContext, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, point, px, size,
};
use gpui_component::Root;
use lm_port::{CorePort, PathStep, Value};
use lm_port_fake::{Config, FakePort};

use crate::model::ChannelKind;
use crate::workspace::{self, Workspace};

fn shots_dir() -> Option<PathBuf> {
    std::env::var_os("LM_SHOTS").map(PathBuf::from)
}

fn fake_port() -> Box<dyn CorePort> {
    Box::new(FakePort::new(Config { tracks: 12, slow_delay: None, slow_track: usize::MAX }).expect("the demo project"))
}

/// Sets a key of the interface document before the window is built (the panels read it when they open)
#[allow(dead_code)]
fn seed(port: &mut dyn CorePort, path: &[&str], value: Value) {
    let steps = path.iter().map(|k| PathStep::key(k)).collect();
    let _ = port.set_ui(steps, value);
}

/// The text system of the screenshots: Apple's on macOS, the platform's own (cosmic-text) elsewhere
pub(crate) fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(gpui_apple::AppleTextSystem::new())
    }
    #[cfg(not(target_os = "macos"))]
    {
        gpui_platform::current_platform(true).text_system()
    }
}

/// A headless app context on the real text system and the headless Metal renderer
pub(crate) fn context() -> HeadlessAppContext {
    let text = text_system();
    HeadlessAppContext::with_platform(text, Arc::new(()), || gpui_platform::current_headless_renderer())
}

/// Opens the program's window on `port` (never shown), and lets its first frames run
pub(crate) fn open(cx: &mut HeadlessAppContext, port: Box<dyn CorePort>) -> AnyWindowHandle {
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

/// Saves the window's pixels to `dir/name.png`
pub(crate) fn save(cx: &mut HeadlessAppContext, window: AnyWindowHandle, dir: &Path, name: &str) {
    // a frame after the last event: the hover and the focus of the events are drawn
    cx.update_window(window, |_, w, _| w.refresh()).expect("the window is there");
    cx.run_until_parked();
    cx.advance_clock(std::time::Duration::from_millis(50));
    cx.run_until_parked();
    let img = cx.capture_screenshot(window).expect("the window renders");
    let path = dir.join(format!("{name}.png"));
    img.save(&path).expect("the PNG is written");
    eprintln!("shot: {}", path.display());
}

/// A mono 16-bit WAV: a sine that dies away over `secs`
fn write_wav(path: &Path, secs: f32, freq: f32) {
    let rate = 44_100u32;
    let n = (secs * rate as f32) as u32;
    let mut data = Vec::with_capacity(n as usize * 2);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let env = (1.0 - i as f32 / n as f32).powi(2);
        let s = (t * freq * std::f32::consts::TAU).sin() * env * 0.5;
        data.extend(((s * 32767.0) as i16).to_le_bytes());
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

/// The real session on a folder: saved (a project with audio files in its audio folder) or untitled
fn real_port(root: &Path, saved: bool) -> Box<dyn CorePort> {
    let config = lm_session::SessionConfig::headless(root.join("untitled")).expect("config");
    let mut session = lm_session::Session::new(config).expect("a session");
    if saved {
        session.create(root.join("Musica Teste")).expect("a new project");
        let audio = session.project().folder.audio();
        std::fs::create_dir_all(&audio).unwrap();
        write_wav(&audio.join("bateria-loop.wav"), 2.0, 110.0);
        write_wav(&audio.join("voz-take-3.wav"), 4.5, 330.0);
        write_wav(&audio.join("chuva-ambiente.wav"), 12.25, 220.0);
    }
    Box::new(lm_session::LocalPort::new(session))
}

pub(crate) fn mouse(cx: &mut HeadlessAppContext, w: AnyWindowHandle, at: Point<Pixels>, button: Option<MouseButton>, down: bool) {
    let event = match (down, button) {
        (true, Some(b)) => PlatformInput::MouseDown(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: b,
            click_count: 1,
            first_mouse: false,
        }),
        _ => PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            modifiers: Modifiers::none(),
            pressed_button: button,
        }),
    };
    cx.update_window(w, |_, window, cx| {
        window.dispatch_event(event, cx);
    })
    .expect("the window takes the event");
    cx.run_until_parked();
}

fn click(cx: &mut HeadlessAppContext, w: AnyWindowHandle, at: Point<Pixels>) {
    mouse(cx, w, at, None, false);
    for down in [true, false] {
        let button = MouseButton::Left;
        let event = if down {
            PlatformInput::MouseDown(MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button,
                click_count: 1,
                first_mouse: false,
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent { position: at, modifiers: Modifiers::none(), button, click_count: 1 })
        };
        cx.update_window(w, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .expect("the window takes the event");
        cx.run_until_parked();
    }
}

/// Shows the Biblioteca (the View menu's action) in the window
fn show_library(cx: &mut HeadlessAppContext, w: AnyWindowHandle) {
    cx.update_window(w, |_, window, cx| window.dispatch_action(Box::new(crate::actions::ToggleBrowser), cx))
        .expect("the window takes the action");
    cx.run_until_parked();
}

/// One state of the Biblioteca: the interface document seeded, the panel shown, and what `then` does before the shot
fn library_shot(
    dir: &Path,
    name: &str,
    port: Box<dyn CorePort>,
    then: impl FnOnce(&mut HeadlessAppContext, AnyWindowHandle),
) {
    let mut cx = context();
    let w = open(&mut cx, port);
    show_library(&mut cx, w);
    then(&mut cx, w);
    save(&mut cx, w, dir, name);
}

fn with_tab(tab: &str) -> Box<dyn CorePort> {
    let mut p = fake_port();
    seed(&mut *p, &["library", "tab"], Value::text(tab));
    p
}

#[test]
fn library_shots() {
    let Some(dir) = shots_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let scratch = dir.join("scratch");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();

    library_shot(&dir, "lib-samples-programa", fake_port(), |_, _| {});
    // "Do projeto" is clicked (the segment's place in the panel), the real session's document has no `library` field
    let do_projeto = |cx: &mut HeadlessAppContext, w: AnyWindowHandle| click(cx, w, point(px(281.), px(134.)));
    library_shot(&dir, "lib-samples-projeto-saved", real_port(&scratch.join("saved"), true), |cx, w| do_projeto(cx, w));
    library_shot(&dir, "lib-samples-projeto-unsaved", real_port(&scratch.join("unsaved"), false), |cx, w| {
        do_projeto(cx, w)
    });
    // "Minhas amostras" selected, then opened with the right arrow: its samples are listed under it
    let open_folder = |cx: &mut HeadlessAppContext, w: AnyWindowHandle| {
        click(cx, w, point(px(90.), px(196.)));
        cx.update_window(w, |_, window, cx| window.dispatch_action(Box::new(crate::actions::BrowserOpenFolder), cx))
            .expect("the window takes the action");
        cx.run_until_parked();
    };
    library_shot(&dir, "lib-samples-folder-open", fake_port(), |cx, w| open_folder(cx, w));
    library_shot(&dir, "lib-samples-hover", fake_port(), |cx, w| {
        open_folder(cx, w);
        mouse(cx, w, point(px(150.), px(244.)), None, false);
    });
    library_shot(&dir, "lib-presets", with_tab("presets"), |_, _| {});
    library_shot(&dir, "lib-projects", with_tab("projects"), |_, _| {});
    library_shot(&dir, "lib-favorites-empty", with_tab("favorites"), |_, _| {});
    library_shot(&dir, "lib-menu", fake_port(), |cx, w| {
        open_folder(cx, w);
        mouse(cx, w, point(px(150.), px(244.)), Some(MouseButton::Right), true);
    });
    library_shot(&dir, "lib-collapsed", fake_port(), |cx, w| {
        cx.update_window(w, |_, window, cx| window.dispatch_action(Box::new(crate::actions::ToggleBrowser), cx))
            .expect("the window takes the action");
        cx.run_until_parked();
    });
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn mixing_shots() {
    let Some(dir) = shots_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let mut cx = context();
    let w = open(&mut cx, fake_port());
    cx.update_window(w, |_, window, cx| window.dispatch_action(Box::new(crate::actions::ShowMixing), cx))
        .expect("the window takes the action");
    cx.run_until_parked();
    save(&mut cx, w, &dir, "mix-default");
    // the transformer of the first channel, clicked in-process (its coil sits right of the gain knob)
    click(&mut cx, w, point(px(28.), px(136.)));
    save(&mut cx, w, &dir, "mix-coil-on");
}

/// One state of the mixer's zoom: the interface document seeded with `mixer`, the mixing page shown, and the shot
fn mixer_shot(dir: &Path, name: &str, mixer: Value) {
    let mut p = fake_port();
    seed(&mut *p, &["mixer"], mixer);
    let mut cx = context();
    let w = open(&mut cx, p);
    cx.update_window(w, |_, window, cx| window.dispatch_action(Box::new(crate::actions::ShowMixing), cx))
        .expect("the window takes the action");
    cx.run_until_parked();
    save(&mut cx, w, dir, name);
}

/// The desk at 100 %, 60 %, fit-all and in the full screen (`LM_SHOTS=<folder>`)
#[test]
fn mixer_zoom_shots() {
    let Some(dir) = shots_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    // the fit zoom of the window the shots are taken in (1280 x 800, the page's height as the desk takes it)
    let root = fake_port().root().clone();
    let chs = crate::model::channels(&root);
    let normal = chs.iter().filter(|c| matches!(c.kind, ChannelKind::Normal | ChannelKind::Group)).count();
    let returns = chs.iter().filter(|c| c.kind == ChannelKind::Return).count();
    let masters = chs.iter().filter(|c| c.kind == ChannelKind::Master).count();
    let natural = ((800.0 - workspace::CHROME_H - 8.0 - 4.0) / 940.0).clamp(0.55, 1.5);
    let fit = crate::pages::mixing::zoom::fit_for_width(1280.0, normal + 1, returns, masters, natural);
    eprintln!("normal={normal} returns={returns} masters={masters} natural={natural} fit={fit}");
    let zoom = |z: f32| Value::object([("zoom", Value::real(z as f64).expect("a real"))]);
    mixer_shot(&dir, "mix-zoom-100", Value::empty_object());
    mixer_shot(&dir, "mix-zoom-60", zoom(0.6));
    mixer_shot(&dir, "mix-zoom-fit", zoom(fit));
    // 150 % and panned right and down: the desk larger than its view, both ways
    mixer_shot(
        &dir,
        "mix-zoom-150-scrolled",
        Value::object([
            ("zoom", Value::real(1.5).expect("a real")),
            ("panX", Value::real(420.0).expect("a real")),
            ("panY", Value::real(260.0).expect("a real")),
        ]),
    );
    mixer_shot(
        &dir,
        "mix-zoom-fullscreen",
        Value::object([("zoom", Value::real(1.0).expect("a real")), ("fullscreen", Value::bool(true))]),
    );
}
