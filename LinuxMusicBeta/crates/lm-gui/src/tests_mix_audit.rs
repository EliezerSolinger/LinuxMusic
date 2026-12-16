//! Throwaway audit of the mixing workflow (docs/mixagem-auditoria.md). A 24-channel session built on the real document,
//! the mixer page opened with its action, rendered offscreen (LM_SHOTS=<folder>). No OS input: the window is never
//! shown and every event is a simulated one on that window.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, AppContext, HeadlessAppContext, px, size};
use gpui_component::Root;
use lm_base::Label;
use lm_port::{CorePort, NodeId, ROOT, Value};
use lm_session::{LocalPort, Session, SessionConfig};

use crate::workspace::{self, Workspace};

fn context() -> HeadlessAppContext {
    let text = Arc::new(gpui_apple::AppleTextSystem::new());
    HeadlessAppContext::with_platform(text, Arc::new(()), || gpui_platform::current_headless_renderer())
}

fn open(cx: &mut HeadlessAppContext, port: Box<dyn CorePort>) -> AnyWindowHandle {
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p = Some(port);
    let handle = cx
        .open_window(size(px(1920.), px(1080.)), move |window, cx| {
            let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
            cx.new(|cx| Root::new(ws, window, cx))
        })
        .expect("the window opens");
    cx.run_until_parked();
    handle.into()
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

fn action(cx: &mut HeadlessAppContext, w: AnyWindowHandle, a: Box<dyn gpui::Action>) {
    cx.update_window(w, |_, window, cx| window.dispatch_action(a, cx)).expect("the window takes the action");
    cx.run_until_parked();
}

/// (name, fader 0..1.5 linear, mute, solo, mono, phase invert, return-send amount to the reverb / delay)
const CHANNELS: &[(&str, f64, bool, bool, bool, bool)] = &[
    ("Kick In", 0.8, false, false, false, false),
    ("Kick Out", 0.7, false, false, false, true),
    ("Snare Top", 0.8, false, false, false, false),
    ("Snare Bottom", 0.6, false, false, false, true),
    ("Hi-Hat", 0.5, false, false, false, false),
    ("Tom 1", 0.7, false, false, false, false),
    ("Tom 2", 0.7, false, false, false, false),
    ("Tom 3", 0.7, false, false, false, false),
    ("Overhead L", 0.6, false, false, false, false),
    ("Overhead R", 0.6, false, false, false, false),
    ("Room", 0.4, false, false, false, false),
    ("Baixo DI", 0.9, false, false, true, false),
    ("Baixo Amp", 0.8, false, false, false, false),
    ("Guitarra 1", 0.7, false, false, false, false),
    ("Guitarra 2", 0.7, false, false, false, false),
    ("Guitarra 3", 0.5, false, false, false, false),
    ("Teclado Zyn", 0.6, false, false, false, false),
    ("Voz Lead", 0.9, false, false, false, false),
    ("Backing 1", 0.5, false, false, false, false),
    ("Backing 2", 0.5, false, false, false, false),
    ("Backing 3", 0.5, true, false, false, false),
    ("Baixo LM", 0.7, false, true, false, false),
    ("Sampler Loop", 0.6, false, false, false, false),
    ("Efeito", 0.3, false, false, false, false),
];

fn session(dir: &std::path::Path) -> (Session, Vec<NodeId>) {
    let mut config = SessionConfig::headless(dir.join("untitled")).expect("config");
    config.dummy_source = Some(|| Box::new(lm_session::FanNoise::default()));
    let mut s = Session::new(config).expect("a session");
    s.create(dir.join("Mix Audit")).expect("a project");
    let mut ids = Vec::new();
    s.document_mut()
        .transact(Label::new("mixaudit.channels"), |e| {
            // two returns first: the reverb and the delay (kind Return: the routing sends to them)
            for name in ["Reverb Return", "Delay Return"] {
                let n = e.insert(ROOT, "mixer.channels", ids.len(), Value::object([("name", Value::text(name))]))?;
                ids.push(n);
            }
            for (name, vol, mute, solo, mono, phase) in CHANNELS {
                let node = Value::object([
                    ("name", Value::text(*name)),
                    ("volume", Value::real(*vol)?),
                    ("mute", Value::bool(*mute)),
                    ("solo", Value::bool(*solo)),
                    ("mono", Value::bool(*mono)),
                    ("phaseInvert", Value::bool(*phase)),
                ]);
                let n = e.insert(ROOT, "mixer.channels", ids.len(), node)?;
                ids.push(n);
            }
            // sends: the first channels to the reverb (0.25) and the delay (0.15), like an aux send at the desk
            let (reverb, delay) = (ids[0], ids[1]);
            for &c in &ids[2..] {
                let to_rev = Value::object([("to", Value::text(reverb.to_string())), ("amount", Value::real(0.25)?)]);
                e.insert(c, "sends", 0, to_rev)?;
                let to_del = Value::object([("to", Value::text(delay.to_string())), ("amount", Value::real(0.15)?)]);
                e.insert(c, "sends", 1, to_del)?;
            }
            Ok(())
        })
        .expect("the channels");
    let _ = s.settle(Duration::from_secs(10));
    (s, ids)
}

#[test]
fn mix_audit_shots() {
    let Some(dir) = std::env::var_os("LM_SHOTS").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let scratch = std::env::temp_dir().join(format!("lm-mix-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();

    let (s, ids) = session(&scratch);
    eprintln!("channels built: {}", ids.len());
    let mut cx = context();
    let w = open(&mut cx, Box::new(LocalPort::new(s)));
    run_for(&mut cx, Duration::from_millis(500));
    action(&mut cx, w, Box::new(crate::actions::ShowMixing));
    run_for(&mut cx, Duration::from_millis(800));
    shot(&mut cx, w, &dir, "mix-01-desk-24ch");
    run_for(&mut cx, Duration::from_millis(1500));
    shot(&mut cx, w, &dir, "mix-02-desk-meters-live");
}
