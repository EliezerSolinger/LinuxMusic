//! Screenshots of the remote mode's screens, rendered offscreen like `shots.rs`: the file dialog over a real in-process
//! server (an open and a save), the server picker, the question when the window closes, the launcher's way to another
//! server and the MIDI settings with a keyboard of the client's machine. Run only when `LM_SHOTS=<folder>` is set.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, AppContext, HeadlessAppContext, px, size};
use gpui_component::Root;
use lm_gui_plugins::filepick::{self, FileRequest, Filter, Pick};
use lm_port::CorePort;
use lm_remote::{ClientConfig, Endpoint, RemotePort};

use super::shots::{context, save};
use crate::servers;
use crate::tests_app::remote_flows::{Hosted, temp, tone};
use crate::tests_app::servers_flows::{book_with, entry};
use crate::workspace::{self, Workspace};

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("LM_SHOTS").map(PathBuf::from)
}

/// Lets real time pass (the server is another thread) while the headless clock runs the window
fn settle(cx: &mut HeadlessAppContext, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        cx.advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A server with something to browse: a library of samples and a few projects
fn server(root: &Path) -> Hosted {
    let projects = root.join("projects");
    let samples = projects.join("Samples");
    let mut long = tone();
    for _ in 0..6 {
        long.extend(tone());
    }
    for (name, bytes) in [
        ("drums/kick 1.wav", tone()),
        ("drums/kick 2.wav", tone()),
        ("drums/kick 10.wav", tone()),
        ("drums/snare.wav", long.clone()),
        ("drums/hat closed.wav", tone()),
        ("drums/hat open.flac", tone()),
        ("drums/README.txt", b"kit notes".to_vec()),
        ("drums/groove.mid", b"MThd".to_vec()),
        ("loops/amen break.wav", long.clone()),
        ("loops/bass 90 bpm.wav", long.clone()),
        ("voice.wav", tone()),
    ] {
        write(&samples.join(name), &bytes);
    }
    for p in ["Midnight Drive", "Garage Demo", "Sketch 04"] {
        write(&projects.join(p).join("projeto.json"), b"{}");
    }
    Hosted::start(root, &projects)
}

/// The window on a RemotePort to `host`, never shown
fn window(cx: &mut HeadlessAppContext, host: &Hosted) -> (AnyWindowHandle, lm_remote::MidiForward) {
    let schemas = Arc::new(lm_session::internal_plugins().unwrap().project_schemas().unwrap());
    let port = RemotePort::connect(ClientConfig::new(Endpoint::Unix(host.socket.clone()), schemas)).expect("connect");
    let forward = port.midi_forward();
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(port));
    let handle = cx
        .open_window(size(px(1280.), px(800.)), move |window, cx| {
            let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
            cx.new(|cx| Root::new(ws, window, cx))
        })
        .expect("the window opens");
    cx.run_until_parked();
    (handle.into(), forward)
}

#[test]
fn remote_shots() {
    let Some(dir) = out_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let root = temp("remote-shots");
    let host = server(&root);
    let projects = root.join("projects");

    // the file dialog, open: in the drums folder, the audio filter, a sound selected (its preview bar)
    let mut cx = context();
    let (w, _) = window(&mut cx, &host);
    let request = FileRequest::new("Importar áudio ou MIDI", Pick::Open { multiple: true }, |_, _| {})
        .start(projects.join("Samples/drums"))
        .filter(Filter::new("Áudio e MIDI", &["wav", "flac", "mid"]))
        .filter(Filter::new("Áudio", &["wav", "flac"]));
    cx.update(|cx| filepick::ask(cx, true, request));
    settle(&mut cx, 600);
    save(&mut cx, w, &dir, "dialog-open");
    // a click on "snare" (its row), then the shot: the preview bar and the selection
    let dialog = cx
        .update(|cx| crate::overlay::any(cx))
        .expect("a dialog")
        .downcast::<crate::screens::filedialog::FileDialog>()
        .ok()
        .expect("the file dialog");
    cx.update(|cx| dialog.update(cx, |d, cx| d.t_select("snare.wav", cx)));
    settle(&mut cx, 200);
    save(&mut cx, w, &dir, "dialog-open-selected");
    cx.update(|cx| dialog.update(cx, |d, cx| d.t_cancel(cx)));

    // the same dialog to save, over the projects folder (the only place that is written to)
    let request = FileRequest::new("Exportar MIDI", Pick::Save { name: "Midnight Drive.mid".into() }, |_, _| {})
        .start(&projects)
        .filter(Filter::new("MIDI", &["mid"]));
    cx.update(|cx| filepick::ask(cx, true, request));
    settle(&mut cx, 600);
    save(&mut cx, w, &dir, "dialog-save");
    let dialog = cx
        .update(|cx| crate::overlay::any(cx))
        .unwrap()
        .downcast::<crate::screens::filedialog::FileDialog>()
        .ok()
        .unwrap();
    cx.update(|cx| dialog.update(cx, |d, cx| d.t_cancel(cx)));

    // the server picker over the window, and the question at closing
    let (_, book) =
        book_with(vec![entry("Estúdio i7", "studio.example.com:7400"), entry("Garagem", "192.168.1.20:7400")]);
    cx.update(|cx| servers::install(book, cx));
    cx.update_window(w, |_, window, cx| {
        let ws = Root::read(window, cx).view().clone().downcast::<Workspace>().ok().expect("the workspace");
        let core = ws.read(cx).core.clone();
        servers::open_picker(&core, window, cx);
    })
    .expect("the window takes it");
    settle(&mut cx, 900);
    save(&mut cx, w, &dir, "server-picker");
    cx.update(|cx| {
        crate::overlay::dismiss(cx);
    });
    cx.update_window(w, |_, window, cx| {
        let ws = Root::read(window, cx).view().clone().downcast::<Workspace>().ok().expect("the workspace");
        let core = ws.read(cx).core.clone();
        servers::closing(&core, window, |_| {}, cx);
    })
    .expect("the window takes it");
    settle(&mut cx, 300);
    save(&mut cx, w, &dir, "close-prompt");
    cx.update(|cx| {
        crate::overlay::dismiss(cx);
    });

    // the MIDI settings with a keyboard of this computer listed beside the server's ports
    let (w2, forward) = window(&mut cx, &host);
    forward.devices(vec!["KeyStation 49 MK3".into(), "Launchpad Mini".into()]);
    settle(&mut cx, 600);
    cx.update(|cx| cx.set_global(crate::screens::palette::ScreenArg(Some("midi"))));
    cx.update_window(w2, |_, window, cx| window.dispatch_action(Box::new(crate::actions::OpenSettings), cx))
        .expect("the window takes the action");
    settle(&mut cx, 600);
    save(&mut cx, w2, &dir, "midi-settings-client-device");

    // the launcher when the server cannot be reached: the way to another server, then the picker in its place
    let mut cx2 = context();
    let (_, book) = book_with(vec![entry("Estúdio i7", "studio.example.com:7400")]);
    let launcher = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = launcher.clone();
    cx2.update(|cx| workspace::start(cx, &lm_port::Value::empty_object()));
    let w3 = cx2
        .open_window(size(px(1280.), px(800.)), move |window, cx| {
            struct Down;
            impl crate::launcher::Launch for Down {
                fn poll(&mut self) -> crate::launcher::Launched {
                    crate::launcher::Launched::Failed(lm_port::Error::new("app.server.exited"))
                }
            }
            let l = cx.new(|cx| {
                crate::launcher::Launcher::new(
                    Down,
                    Some(book),
                    |port, window, cx| cx.new(|cx| Workspace::new(port, window, cx)),
                    window,
                    cx,
                )
            });
            *slot.borrow_mut() = Some(l.clone());
            cx.new(|cx| Root::new(l, window, cx))
        })
        .expect("the window opens");
    settle(&mut cx2, 300);
    save(&mut cx2, w3.into(), &dir, "launcher-failed");
    cx2.update_window(w3.into(), |_, window, cx| {
        let l = launcher.borrow().clone().expect("the launcher");
        l.update(cx, |l, cx| l.open_picker(window, cx));
    })
    .expect("the window takes it");
    settle(&mut cx2, 900);
    save(&mut cx2, w3.into(), &dir, "launcher-picker");
    drop(host);
    let _ = std::fs::remove_dir_all(&root);
}

/// The explorer over the network, drawn (LM_SHOTS=<folder>): `explorer-remote.png`
#[test]
fn explorer_remote_shot() {
    let Some(dir) = out_dir() else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let root = temp("explorer-shot");
    let host = Hosted::start(&root, &root.join("projects"));
    let mut cx = context();
    let (w, _) = window(&mut cx, &host);
    let core = cx
        .update_window(w, |root, _, cx| {
            let root = root.downcast::<Root>().ok().expect("the root");
            root.read(cx).view().clone().downcast::<Workspace>().ok().expect("the workspace").read(cx).core.clone()
        })
        .expect("the window");
    cx.update(|cx| crate::screens::effect_picker::open_new_track(core, cx));
    settle(&mut cx, 800);
    let (_, picker) = cx.update(|cx| crate::screens::effect_picker::current(cx)).expect("the explorer is open");
    save(&mut cx, picker, &dir, "explorer-remote");
}
