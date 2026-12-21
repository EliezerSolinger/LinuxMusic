//! Live meter check: opens the plugin's window (embedded in an override-redirect parent window on this X server, as
//! `window_check` does), runs a sine through the plugin's `process` on a real-time paced audio thread while the
//! window is open, and captures the window at two input levels.
//!
//! Usage: meter_check <output dir> <plugin id> <level A dBFS> <level B dBFS> [index=value ...]
//! The `index=value` pairs set parameters (by index, through a flush with input events) before the sine starts.
//! Writes `level_a.png`, `level_b.png` and `silence.png` (after the sine stops and the meters fell). Needs DISPLAY
//! and `xwd`. Not part of the plugin: a manual check tool.

use core::ffi::{c_char, c_void, CStr};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::{thread, time::Duration};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::{clap_event_header, clap_event_param_value, clap_input_events, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE};
use clap_sys::ext::gui::{clap_plugin_gui, clap_window, clap_window_handle, CLAP_EXT_GUI, CLAP_WINDOW_API_X11};
use clap_sys::ext::params::{clap_plugin_params, CLAP_EXT_PARAMS};
use clap_sys::ext::timer_support::{clap_host_timer_support, clap_plugin_timer_support, CLAP_EXT_TIMER_SUPPORT};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::clap_process;
use clap_sys::version::CLAP_VERSION;

use lm_clap_master::clap_entry;
use lm_clap_master::engine::Kind;
use lm_clap_master::ui::specs;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, EventMask, WindowClass};

unsafe extern "C" fn host_get_extension(_h: *const clap_host, ext: *const c_char) -> *const c_void {
    if unsafe { CStr::from_ptr(ext) } == CLAP_EXT_TIMER_SUPPORT { &TIMER_HOST as *const _ as *const c_void } else { std::ptr::null() }
}
unsafe extern "C" fn register_timer(_h: *const clap_host, _period: u32, id: *mut u32) -> bool {
    unsafe { *id = 1 };
    true
}
unsafe extern "C" fn unregister_timer(_h: *const clap_host, _id: u32) -> bool {
    true
}
struct SyncBox<T>(T);
unsafe impl<T> Sync for SyncBox<T> {}
static TIMER_HOST: SyncBox<clap_host_timer_support> = SyncBox(clap_host_timer_support { register_timer: Some(register_timer), unregister_timer: Some(unregister_timer) });

struct Events(Vec<clap_event_param_value>);
unsafe extern "C" fn in_size(l: *const clap_input_events) -> u32 {
    unsafe { (&*((*l).ctx as *const Events)).0.len() as u32 }
}
unsafe extern "C" fn in_get(l: *const clap_input_events, i: u32) -> *const clap_event_header {
    unsafe {
        let events = &*((*l).ctx as *const Events);
        &events.0[i as usize].header as *const clap_event_header
    }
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

fn capture(child: u32, name: &str, dir: &str) {
    let xwd = format!("{dir}/{name}.xwd");
    let png = format!("{dir}/{name}.png");
    let ok = Command::new("xwd").args(["-id", &child.to_string(), "-silent", "-out", &xwd]).status().map(|s| s.success()).unwrap_or(false);
    let home = std::env::var("HOME").unwrap_or_default();
    let conv = Command::new("python3").args(["-I", &format!("{home}/lmb/xwd2png.py"), &xwd, &png]).status();
    println!("capture {name}: xwd {} png {:?}", if ok { "ok" } else { "FAILED" }, conv.map(|s| s.success()).ok());
    let _ = std::fs::remove_file(&xwd);
}

const RATE: f64 = 48000.0;
const BLOCK: usize = 512;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("usage: meter_check <dir> <plugin id> <dBFS A> <dBFS B> [index=value ...]");
    let name = std::ffi::CString::new(args.next().expect("plugin id")).unwrap();
    let level_a: f32 = args.next().expect("level A").parse().unwrap();
    let level_b: f32 = args.next().expect("level B").parse().unwrap();
    let sets: Vec<(u32, f64)> = args.map(|a| {
        let (i, v) = a.split_once('=').expect("index=value");
        (i.parse().unwrap(), v.parse().unwrap())
    }).collect();

    let (conn, screen) = x11rb::connect(None).expect("X server");
    let root = conn.setup().roots[screen].root;
    let kind = match name.to_str().unwrap() {
        n if n.contains("ssl") => Kind::Ssl,
        n if n.contains("pultec") => Kind::Pultec,
        n if n.contains("limiter") => Kind::Limiter,
        n if n.contains("maximizer") => Kind::Maximizer,
        _ => Kind::Master,
    };
    let (w, h) = specs::default_size(kind);
    let parent = conn.generate_id().unwrap();
    conn.create_window(0, parent, root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().event_mask(EventMask::EXPOSURE).override_redirect(1)).unwrap();
    conn.map_window(parent).unwrap();
    conn.flush().unwrap();
    thread::sleep(Duration::from_millis(300));

    let factory = unsafe { (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) } as *const clap_plugin_factory;
    let mut host: clap_host = unsafe { std::mem::zeroed() };
    host.clap_version = CLAP_VERSION;
    host.name = c"meter-check".as_ptr();
    host.get_extension = Some(host_get_extension);
    let host = Box::leak(Box::new(host));
    let plugin: *const clap_plugin = unsafe { ((*factory).create_plugin.unwrap())(factory, host, name.as_ptr()) };
    assert!(!plugin.is_null(), "no such plugin id");
    unsafe { ((*plugin).init.unwrap())(plugin) };
    let gui = unsafe { &*(((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_GUI.as_ptr()) as *const clap_plugin_gui) };
    let params_ext = unsafe { ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_plugin_params;
    let timer = unsafe { ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_TIMER_SUPPORT.as_ptr()) } as *const clap_plugin_timer_support;

    // parameters first (a flush with input events), then activate and start
    let mut events = Events(sets.iter().map(|&(i, v)| ev(i, v)).collect());
    let list = clap_input_events { ctx: &mut events as *mut Events as *mut c_void, size: Some(in_size), get: Some(in_get) };
    unsafe { ((*params_ext).flush.unwrap())(plugin, &list, std::ptr::null()) };
    unsafe {
        assert!(((*plugin).activate.unwrap())(plugin, RATE, 1, BLOCK as u32));
        assert!(((*plugin).start_processing.unwrap())(plugin));
        assert!((gui.create.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), false));
        let win = clap_window { api: CLAP_WINDOW_API_X11.as_ptr(), specific: clap_window_handle { x11: parent as _ } };
        assert!((gui.set_parent.unwrap())(plugin, &win));
        assert!((gui.show.unwrap())(plugin));
    }

    // the audio thread: a 997 Hz sine at the current level (amplitude bits in an atomic), paced like real time
    let amp = Arc::new(AtomicU32::new(0f32.to_bits()));
    let stop = Arc::new(AtomicBool::new(false));
    let audio = {
        let (amp, stop) = (amp.clone(), stop.clone());
        let p = plugin as usize;
        thread::spawn(move || {
            let plugin = p as *const clap_plugin;
            let mut phase = 0.0f64;
            let mut steady = 0i64;
            let mut l = vec![0.0f32; BLOCK];
            let mut r = vec![0.0f32; BLOCK];
            let mut ol = vec![0.0f32; BLOCK];
            let mut or = vec![0.0f32; BLOCK];
            let empty = Events(Vec::new());
            let list = clap_input_events { ctx: &empty as *const Events as *mut c_void, size: Some(in_size), get: Some(in_get) };
            while !stop.load(Ordering::Relaxed) {
                let a = f32::from_bits(amp.load(Ordering::Relaxed));
                for k in 0..BLOCK {
                    let s = a * phase.sin() as f32;
                    l[k] = s;
                    r[k] = s;
                    phase += 2.0 * std::f64::consts::PI * 997.0 / RATE;
                }
                let ins = [l.as_mut_ptr(), r.as_mut_ptr()];
                let in_buf = clap_audio_buffer { data32: ins.as_ptr() as *mut *mut f32, data64: std::ptr::null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
                let outs = [ol.as_mut_ptr(), or.as_mut_ptr()];
                let mut out_buf = clap_audio_buffer { data32: outs.as_ptr() as *mut *mut f32, data64: std::ptr::null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
                let process = clap_process {
                    steady_time: steady,
                    frames_count: BLOCK as u32,
                    transport: std::ptr::null(),
                    audio_inputs: &in_buf,
                    audio_outputs: &mut out_buf,
                    audio_inputs_count: 1,
                    audio_outputs_count: 1,
                    in_events: &list,
                    out_events: std::ptr::null(),
                };
                unsafe { ((*plugin).process.unwrap())(plugin, &process) };
                steady += BLOCK as i64;
                thread::sleep(Duration::from_micros((BLOCK as f64 / RATE * 1e6) as u64));
            }
        })
    };

    let tick = |n: u32| {
        for _ in 0..n {
            thread::sleep(Duration::from_millis(33));
            unsafe { ((*timer).on_timer.unwrap())(plugin, 1) };
        }
    };
    let db = |d: f32| 10f32.powf(d / 20.0);
    let child = conn.query_tree(parent).unwrap().reply().unwrap().children[0];
    tick(10);
    amp.store(db(level_a).to_bits(), Ordering::Relaxed);
    tick(45);
    capture(child, "level_a", &dir);
    amp.store(db(level_b).to_bits(), Ordering::Relaxed);
    tick(45);
    capture(child, "level_b", &dir);
    amp.store(0f32.to_bits(), Ordering::Relaxed);
    tick(120); // hold 300 ms, then 20 dB/s: well under the floor after 4 s
    capture(child, "silence", &dir);

    stop.store(true, Ordering::Relaxed);
    audio.join().unwrap();
    unsafe {
        ((*plugin).stop_processing.unwrap())(plugin);
        (gui.hide.unwrap())(plugin);
        (gui.destroy.unwrap())(plugin);
        ((*plugin).deactivate.unwrap())(plugin);
        ((*plugin).destroy.unwrap())(plugin);
    }
    let _ = conn.destroy_window(parent);
    let _ = conn.flush();
    println!("done (levels {level_a} and {level_b} dBFS)");
}
