//! Opens each mastering plugin's window the way a host does (C entry points, embedded in a parent window on this X
//! server), drives one knob of it with real X mouse events (XTest), captures it with xwd, then sends a host change.
//!
//! Usage: window_check <output dir>. For each plugin writes <name>_before.png, <name>_after_drag.png and
//! <name>_after_host.png there (xwd and python3 -I ~/lmb/xwd2png.py are run for the captures). Prints the values and
//! the output events. Needs DISPLAY and the XTEST extension. Not part of the plugin: a manual check tool.

use core::ffi::{c_char, c_void, CStr};
use std::cell::RefCell;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{thread, time::Duration};

use clap_sys::events::{clap_event_header, clap_event_param_value, clap_input_events, clap_output_events, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, CLAP_EVENT_PARAM_GESTURE_BEGIN, CLAP_EVENT_PARAM_GESTURE_END};
use clap_sys::ext::gui::{clap_plugin_gui, clap_window, clap_window_handle, CLAP_EXT_GUI, CLAP_WINDOW_API_X11};
use clap_sys::ext::params::{clap_host_params, clap_plugin_params, CLAP_EXT_PARAMS};
use clap_sys::ext::timer_support::{clap_host_timer_support, clap_plugin_timer_support, CLAP_EXT_TIMER_SUPPORT};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::version::CLAP_VERSION;

use lm_clap_master::clap_entry;
use lm_clap_master::engine::{Kind, MAX_PARAMS};
use lm_clap_master::ui::panel::Panel;
use lm_clap_master::ui::specs;
use lm_clap_master::value_text;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, EventMask, WindowClass};
use x11rb::protocol::xtest::ConnectionExt as _;

static FLUSH_REQUESTS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn host_get_extension(_h: *const clap_host, ext: *const c_char) -> *const c_void {
    let ext = unsafe { CStr::from_ptr(ext) };
    if ext == CLAP_EXT_TIMER_SUPPORT {
        &TIMER_HOST as *const _ as *const c_void
    } else if ext == CLAP_EXT_PARAMS {
        &PARAMS_HOST as *const _ as *const c_void
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn register_timer(_h: *const clap_host, _period: u32, id: *mut u32) -> bool {
    unsafe { *id = 1 };
    true
}
unsafe extern "C" fn unregister_timer(_h: *const clap_host, _id: u32) -> bool {
    true
}
unsafe extern "C" fn request_flush(_h: *const clap_host) {
    FLUSH_REQUESTS.fetch_add(1, Ordering::Relaxed);
}

struct SyncBox<T>(T);
unsafe impl<T> Sync for SyncBox<T> {}
static TIMER_HOST: SyncBox<clap_host_timer_support> = SyncBox(clap_host_timer_support { register_timer: Some(register_timer), unregister_timer: Some(unregister_timer) });
static PARAMS_HOST: SyncBox<clap_host_params> = SyncBox(clap_host_params { rescan: None, clear: None, request_flush: Some(request_flush) });
static HOST_NAME: &CStr = c"check-host";

fn host() -> clap_host {
    let mut h: clap_host = unsafe { std::mem::zeroed() };
    h.clap_version = CLAP_VERSION;
    h.name = HOST_NAME.as_ptr();
    h.get_extension = Some(host_get_extension);
    h
}

// Output events collected by `flush`
thread_local! {
    static OUT: RefCell<Vec<(u16, u32, f64)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn out_try_push(_l: *const clap_output_events, ev: *const clap_event_header) -> bool {
    let h = unsafe { *ev };
    let value = if h.type_ == CLAP_EVENT_PARAM_VALUE {
        unsafe { (*(ev as *const clap_event_param_value)).value }
    } else {
        0.0
    };
    let pid = if h.type_ == CLAP_EVENT_PARAM_VALUE {
        unsafe { (*(ev as *const clap_event_param_value)).param_id }
    } else {
        unsafe { (*(ev as *const clap_event_param_gesture)).param_id }
    };
    OUT.with(|o| o.borrow_mut().push((h.type_, pid, value)));
    true
}

use clap_sys::events::clap_event_param_gesture;

/// Input events for a flush (a host change)
struct Input {
    events: Vec<clap_event_param_value>,
}
unsafe extern "C" fn in_size(l: *const clap_input_events) -> u32 {
    let input = unsafe { &*((*l).ctx as *const Input) };
    input.events.len() as u32
}
unsafe extern "C" fn in_get(l: *const clap_input_events, i: u32) -> *const clap_event_header {
    let input = unsafe { &*((*l).ctx as *const Input) };
    &input.events[i as usize].header as *const clap_event_header
}

fn ev(id: u32, value: f64) -> clap_event_param_value {
    clap_event_param_value {
        header: clap_event_header { size: std::mem::size_of::<clap_event_param_value>() as u32, time: 0, space_id: CLAP_CORE_EVENT_SPACE_ID, type_: CLAP_EVENT_PARAM_VALUE, flags: 0 },
        param_id: id,
        cookie: std::ptr::null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value,
    }
}

fn capture(child: u32, path: &str, dir: &str) {
    let xwd = format!("{dir}/{path}.xwd");
    let png = format!("{dir}/{path}.png");
    let ok = Command::new("xwd").args(["-id", &child.to_string(), "-silent", "-out", &xwd]).status().map(|s| s.success()).unwrap_or(false);
    let home = std::env::var("HOME").unwrap_or_default();
    let conv = Command::new("python3").args(["-I", &format!("{home}/lmb/xwd2png.py"), &xwd, &png]).status();
    println!("capture {path}: xwd {} png {:?}", if ok { "ok" } else { "FAILED" }, conv.map(|s| s.success()).ok());
    let _ = std::fs::remove_file(&xwd);
}

/// Plugin id, kind, the knob dragged with the mouse (id), and a host change (id, value)
const PLUGINS: [(&CStr, Kind, usize, (usize, f64)); 5] = [
    (c"lm.ssl-bus-comp.stereo", Kind::Ssl, 0, (1, 2.0)),
    (c"lm.pultec-eqp1a.stereo", Kind::Pultec, 1, (0, 3.0)),
    (c"lm.peak-limiter.stereo", Kind::Limiter, 2, (5, 2.0)),
    (c"lm.maximizer.stereo", Kind::Maximizer, 2, (11, 0.0)),
    (c"lm.master-stereo", Kind::Master, 1, (0, 150.0)),
];

fn main() {
    let dir = std::env::args().nth(1).expect("usage: window_check <output dir>");
    let (conn, screen) = x11rb::connect(None).expect("X server");
    let root = conn.setup().roots[screen].root;
    let xtest = conn.extension_information("XTEST").expect("query").is_some();
    println!("XTEST extension present: {xtest}");
    for (name, kind, drag_id, (host_id, host_value)) in PLUGINS {
        println!("== {}", name.to_str().unwrap());
        let tag = name.to_str().unwrap().trim_start_matches("lm.").replace('.', "_").replace('-', "_");
        run_one(&conn, root, name, kind, drag_id, host_id, host_value, &dir, &tag);
    }
    println!("done");
}

#[allow(clippy::too_many_arguments)]
fn run_one(conn: &impl Connection, root: u32, name: &CStr, kind: Kind, drag_id: usize, host_id: usize, host_value: f64, dir: &str, tag: &str) {
    let factory = unsafe { (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) } as *const clap_plugin_factory;
    let h_ = Box::leak(Box::new(host()));
    let plugin: *const clap_plugin = unsafe { ((*factory).create_plugin.unwrap())(factory, h_, name.as_ptr()) };
    assert!(!plugin.is_null());
    unsafe { ((*plugin).init.unwrap())(plugin) };
    let gui = unsafe { ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_GUI.as_ptr()) } as *const clap_plugin_gui;
    let params_ext = unsafe { ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_plugin_params;
    let timer = unsafe { ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_TIMER_SUPPORT.as_ptr()) } as *const clap_plugin_timer_support;
    let gui = unsafe { &*gui };
    unsafe {
        assert!((gui.is_api_supported.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), false));
        assert!((gui.create.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), false));
    }
    // size: the plugin's own default (fits this screen), or a forced one (argument WxH, as a host's set_size)
    let (mut w, mut h) = (0u32, 0u32);
    unsafe { assert!((gui.get_size.unwrap())(plugin, &mut w, &mut h)) };
    println!("{tag}: default size from get_size: {w}x{h} (design {:?})", specs::default_size(kind));
    if let Some(forced) = std::env::args().nth(2) {
        let (fw, fh) = forced.split_once('x').expect("WxH");
        let (mut aw, mut ah) = (fw.parse::<u32>().unwrap(), fh.parse::<u32>().unwrap());
        unsafe {
            assert!((gui.adjust_size.unwrap())(plugin, &mut aw, &mut ah));
            assert!((gui.set_size.unwrap())(plugin, aw, ah));
            assert!((gui.get_size.unwrap())(plugin, &mut w, &mut h));
        }
        println!("{tag}: forced {forced}: adjusted and set to {w}x{h}");
    }
    let ui_scale = w as f32 / specs::default_size(kind).0 as f32;
    let parent = conn.generate_id().unwrap();
    conn.create_window(0, parent, root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().event_mask(EventMask::EXPOSURE).override_redirect(1)).unwrap();
    // override-redirect: the window manager neither places nor decorates the window, so it gets the pointer presses
    conn.map_window(parent).unwrap();
    conn.flush().unwrap();
    thread::sleep(Duration::from_millis(300));

    unsafe {
        let win = clap_window { api: CLAP_WINDOW_API_X11.as_ptr(), specific: clap_window_handle { x11: parent as _ } };
        assert!((gui.set_parent.unwrap())(plugin, &win));
        assert!((gui.show.unwrap())(plugin));
    }
    let tick = |n: u32| {
        for _ in 0..n {
            thread::sleep(Duration::from_millis(40));
            unsafe { ((*timer).on_timer.unwrap())(plugin, 1) };
        }
    };
    tick(10);
    let child = conn.query_tree(parent).unwrap().reply().unwrap().children[0];
    let origin = (0i16, 0i16);
    let count = kind.params().len();
    let values = || -> [f64; MAX_PARAMS] {
        let mut v = [0.0; MAX_PARAMS];
        for (i, slot) in v.iter_mut().enumerate().take(count) {
            let mut out = 0.0;
            unsafe { ((*params_ext).get_value.unwrap())(plugin, i as u32, &mut out) };
            *slot = out;
        }
        v
    };
    let before = values();
    println!("{tag}: drag control {} before: {}", drag_id, value_text(kind, drag_id, before[drag_id]));
    capture(child, &format!("{tag}_before"), dir);

    // a real drag on the knob: move to it, press, drag 60 px up in steps, release
    let p = Panel::new(kind);
    let c = p.layout.controls.iter().find(|c| c.id == drag_id).unwrap();
    let (x, y) = (origin.0 + ((c.rect.x + c.rect.w / 2.0) * ui_scale) as i16, origin.1 + ((c.rect.y + c.rect.h / 2.0) * ui_scale) as i16);
    let fake = |t: u8, d: u8, rx: i16, ry: i16| {
        conn.xtest_fake_input(t, d, 0, root, rx, ry, 0).unwrap();
        conn.flush().unwrap();
    };
    fake(6, 0, x, y); // MotionNotify (absolute)
    tick(2);
    fake(4, 1, x, y); // ButtonPress 1
    tick(2);
    for s in 1..=12i16 {
        fake(6, 0, x, y - 5 * s);
        tick(1);
    }
    fake(5, 1, x, y - 60); // ButtonRelease 1
    tick(3);
    let after = values();
    println!("{tag}: after real drag: {} (was {}), changed params: {}", value_text(kind, drag_id, after[drag_id]), value_text(kind, drag_id, before[drag_id]), (0..count).filter(|&i| after[i] != before[i]).count());
    capture(child, &format!("{tag}_after_drag"), dir);

    OUT.with(|o| o.borrow_mut().clear());
    let out = clap_output_events { ctx: std::ptr::null_mut(), try_push: Some(out_try_push) };
    unsafe { ((*params_ext).flush.unwrap())(plugin, std::ptr::null(), &out) };
    let events = OUT.with(|o| o.borrow().clone());
    let n = |t: u16| events.iter().filter(|e| e.0 == t).count();
    println!(
        "{tag}: output events at flush: gesture begin {} value {} gesture end {}; flush requests: {}",
        n(CLAP_EVENT_PARAM_GESTURE_BEGIN),
        n(CLAP_EVENT_PARAM_VALUE),
        n(CLAP_EVENT_PARAM_GESTURE_END),
        FLUSH_REQUESTS.load(Ordering::Relaxed)
    );

    // a host change: the window redraws on its own (timer)
    let mut input = Input { events: vec![ev(host_id as u32, host_value)] };
    let list = clap_input_events { ctx: &mut input as *mut Input as *mut c_void, size: Some(in_size), get: Some(in_get) };
    unsafe { ((*params_ext).flush.unwrap())(plugin, &list, std::ptr::null()) };
    tick(3);
    let now = values();
    println!("{tag}: host change: {} = {}", host_id, value_text(kind, host_id, now[host_id]));
    capture(child, &format!("{tag}_after_host"), dir);

    unsafe {
        ((*gui).hide.unwrap())(plugin);
        ((*gui).destroy.unwrap())(plugin);
        ((*plugin).destroy.unwrap())(plugin);
    }
    let _ = conn.destroy_window(parent);
    let _ = conn.flush();
}
