//! LinuxMusic's graphical interface, in GPUI, on the `CorePort` only (interfaces.md, I-15): it never names the
//! session, the document or the engine; whoever starts it hands it a port (the session's LocalPort, a client's
//! RemotePort, or the fake in the tests and the demo: `cargo run -p lm-gui --example demo`).
//!
//! Layout of the code (docs/prototipo-interface.md, section 8):
//! - `core`: the `Core` entity that owns the port and the 10 ms pump (H2);
//! - `workspace`: the shell (transport bar, page tabs, docks, modals, keys, asking before losing changes);
//! - `pages`: Composition and Mixing, separate pages, and the transport bar;
//! - `screens`: every other screen, one file each, registered in `screens/mod.rs`;
//! - `ui`: theme as data (`themes/*.txt`, dark and light), translation as data (`locales/*/*.txt`, `LM_LANG`),
//!   widgets, the loading component;
//! - `actions`: the action registry and the keybindings built from it;
//! - `model`: typed readings of the project tree; `view`: layout and number formats; `tiles`: the waveform cache.

#![forbid(unsafe_code)]

mod actions;
mod bench;
mod core;
pub mod launcher;
mod keymap;
mod menus;
mod model;
mod overlay;
mod pages;
pub mod servers;
mod screens;
mod tap;
mod tiles;
mod ui;
mod view;
mod workspace;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, point, px, size};
use gpui_component::Root;
use lm_port::CorePort;

/// How the program starts (the application binary's choices)
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The window's title
    pub title: Option<String>,
    /// Show the recent projects at the start (no project was given)
    pub recents: bool,
    /// The first run on this machine (no preferences file yet): Settings opens on its own (F-JAN-003)
    pub first_run: bool,
}

/// Starts the interface on a port, in a GPUI application, and runs until the user quits
pub fn run(make_port: impl FnOnce() -> Box<dyn CorePort> + 'static) {
    run_with(make_port, Options::default())
}

/// `run`, with the start's options
pub fn run_with(make_port: impl FnOnce() -> Box<dyn CorePort> + 'static, options: Options) {
    gpui_platform::application().run(move |cx: &mut App| {
        let port = make_port();
        if let Some(dir) = port.config_dir() {
            keymap::set_user_presets(keymap::presets::load_user(&dir));
        }
        workspace::start(cx, port.preferences());
        // (LM_WINDOW_W=<pixels> opens a narrower window, to look at the layout at 1280 px)
        let width = std::env::var("LM_WINDOW_W").ok().and_then(|w| w.parse::<f32>().ok()).unwrap_or(view::WINDOW_W);
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(width), px(view::WINDOW_H)));
        let titlebar =
            options.title.clone().map(|t| gpui::TitlebarOptions { title: Some(t.into()), ..Default::default() });
        let recents = options.recents;
        let first_run = options.first_run;
        let opened = cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), titlebar, ..Default::default() },
            |window, cx| {
                let ws = build_workspace(port, recents, first_run, window, cx);
                cx.new(|cx| Root::new(ws, window, cx))
            },
        );
        if let Err(e) = &opened {
            eprintln!("could not open the main window: {e:?}");
        }
        if let Ok(main) = &opened {
            // Only the main window ends the program: a plugin's popup or the Add effect window closing (it closes
            // itself after adding) must not take the program with it
            let main = main.window_id();
            cx.on_window_closed(move |cx, closed| {
                if closed == main {
                    cx.quit();
                }
            })
            .detach();
            // (LM_NO_FOCUS leaves the focus where it is: a window opened only to be looked at)
            if std::env::var_os("LM_NO_FOCUS").is_none() {
                cx.activate(true);
            }
        }
    });
}

/// The workspace on its port, with the start's choices: Settings on the first run, the recent projects when no project was
/// given (and the `LM_*` variables that open a screen straight away, for screenshots)
fn build_workspace(
    port: Box<dyn CorePort>,
    recents: bool,
    first_run: bool,
    window: &mut gpui::Window,
    cx: &mut App,
) -> gpui::Entity<workspace::Workspace> {
    let ws = cx.new(|cx| workspace::Workspace::new(port, window, cx));
    if first_run {
        ws.update(cx, |ws, cx| ws.open(screens::Screen::Settings, None, window, cx));
    } else if recents && std::env::var_os("LM_PAGE").is_none() {
        // (LM_PAGE opens straight on a page, for screenshots: the recents would cover it)
        // no project was given: the recent projects, to open one (the Project screen's Open)
        ws.update(cx, |ws, cx| ws.open(screens::Screen::Project, None, window, cx));
    }
    // (LM_EFFECT=<plugin>[,<plugin>...] puts these effects on the master and opens its effects, for
    // screenshots: nothing has to be clicked)
    if let Some(list) = std::env::var_os("LM_EFFECT").and_then(|v| v.into_string().ok()) {
        ws.update(cx, |ws, cx| {
            let ops: Vec<lm_port::EditOp> = list
                .split(',')
                .filter(|id| !id.is_empty())
                .enumerate()
                .map(|(i, id)| lm_port::EditOp::Insert {
                    temp: i as u32 + 1,
                    parent: lm_port::Ref::Id(lm_port::NodeId { kind: b'm', number: 0 }),
                    list: "inserts".into(),
                    index: i,
                    node: lm_port::Value::object([
                        ("plugin", lm_port::Value::text(id)),
                        ("state", lm_port::Value::empty_object()),
                    ]),
                })
                .collect();
            ws.core.update(cx, |core, _| core.report(|pt| pt.apply(lm_port::Label::new("Add an effect"), ops)));
            // (on the mixing page the rack is at the right of the desk already)
            if std::env::var("LM_PAGE").as_deref() != Ok("mixing") {
                ws.open(screens::Screen::Effect, Some(lm_port::NodeId { kind: b'm', number: 0 }), window, cx);
            }
        });
    }
    // (LM_TRACKS=<n> adds n audio tracks and their desk channels at start, to measure a full mixer: no clip, no sound)
    if let Some(n) = std::env::var("LM_TRACKS").ok().and_then(|v| v.parse::<usize>().ok()) {
        ws.update(cx, |ws, cx| {
            let ops: Vec<lm_port::EditOp> = (0..n)
                .map(|i| lm_port::EditOp::Insert {
                    temp: 0,
                    parent: lm_port::Ref::Id(lm_port::ROOT),
                    list: "tracks".into(),
                    index: i,
                    node: lm_port::Value::object([("name", lm_port::Value::text(format!("Audio {}", i + 1)))]),
                })
                .collect();
            ws.core.update(cx, |core, _| {
                core.report(|pt| pt.apply(lm_port::Label::new("Add audio tracks"), ops));
                core.report(|pt| pt.run_action("mixer.create_channels_for_tracks".into(), lm_port::Value::NULL));
            });
        });
    }
    // (LM_PICKER=1 opens the "Add effect" window on the master at start, for screenshots)
    if std::env::var_os("LM_PICKER").is_some() {
        let core = ws.read(cx).core.clone();
        cx.defer(move |cx| screens::effect_picker::open(core, lm_port::NodeId { kind: b'm', number: 0 }, None, cx));
    }
    // the window's close button asks before losing changes, like Quit
    let weak = ws.downgrade();
    window.on_window_should_close(cx, move |window, cx| {
        weak.update(cx, |ws, cx| {
            ws.request(workspace::Pending::Close, window, cx);
            false
        })
        .unwrap_or(true)
    });
    ws
}

/// `run_with` for a core that takes time to be there (a server to find or start, then to connect to): the window opens at
/// once, shows what is going on, and the workspace takes its place when `launch` says the port is ready (see `launcher`)
pub fn run_launching(launch: impl launcher::Launch, options: Options) {
    run_launching_with(launch, None, options)
}

/// `run_launching` for an application that keeps a list of servers: the window can switch to another one (the picker,
/// reachable while the start goes and from the File menu) and asks what to do with the server when it closes
pub fn run_launching_with(
    launch: impl launcher::Launch,
    book: Option<std::rc::Rc<dyn servers::ServerBook>>,
    options: Options,
) {
    gpui_platform::application().run(move |cx: &mut App| {
        let width = std::env::var("LM_WINDOW_W").ok().and_then(|w| w.parse::<f32>().ok()).unwrap_or(view::WINDOW_W);
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(width), px(view::WINDOW_H)));
        let titlebar =
            options.title.clone().map(|t| gpui::TitlebarOptions { title: Some(t.into()), ..Default::default() });
        let (recents, first_run) = (options.recents, options.first_run);
        let mut launch = Some(launch);
        let book = book.clone();
        let opened = cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), titlebar, ..Default::default() },
            move |window, cx| {
                let launch = launch.take().expect("the window is made once");
                // (switching to another server makes the workspace again: the program-wide start is made once)
                let started = std::cell::Cell::new(false);
                let build = move |port: Box<dyn CorePort>, window: &mut gpui::Window, cx: &mut gpui::Context<launcher::Launcher>| {
                    if !started.replace(true) {
                        if let Some(dir) = port.config_dir() {
                            keymap::set_user_presets(keymap::presets::load_user(&dir));
                        }
                        workspace::start(cx, port.preferences());
                    }
                    build_workspace(port, recents, first_run, window, cx)
                };
                let view = cx.new(|cx| launcher::Launcher::new(launch, book.clone(), build, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            },
        );
        if let Ok(main) = &opened {
            let main = main.window_id();
            cx.on_window_closed(move |cx, closed| {
                if closed == main {
                    cx.quit();
                }
            })
            .detach();
            if std::env::var_os("LM_NO_FOCUS").is_none() {
                cx.activate(true);
            }
        }
    });
}

// The tests drive the views by GPUI's debug selectors, which GPUI records only in builds with debug assertions
// (InteractiveElement::debug_selector): they run in the debug test builds, and a release test build leaves them
// out rather than fail on selectors it cannot see
#[cfg(all(test, debug_assertions))]
mod tests;
#[cfg(all(test, debug_assertions))]
mod tests_app;
#[cfg(all(test, debug_assertions))]
mod tests_record;
#[cfg(all(test, debug_assertions))]
mod tests_interactive;
