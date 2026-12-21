//! Checks the GUI extension (`clap.gui`, API "x11") through the C ABI, as a host calls it.
//!
//! The pure checks (API names, size limits) always run. The window check needs an X server (DISPLAY): it creates an
//! unmapped parent window, embeds the GUI in it, shows it (EGL context, one frame presented) and destroys it. When no
//! X server is reachable it says so and returns: the window path is then NOT verified.

use core::ffi::{c_char, c_void, CStr};
use std::ptr;

use clap_sys::ext::gui::{clap_plugin_gui, clap_window, CLAP_EXT_GUI, CLAP_WINDOW_API_X11};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::version::CLAP_VERSION;

use lm_clap_strip::clap_entry;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, WindowClass};

unsafe extern "C" fn no_extension(_host: *const clap_host, _id: *const c_char) -> *const c_void {
    ptr::null()
}

static HOST: clap_host = clap_host {
    clap_version: CLAP_VERSION,
    host_data: ptr::null_mut(),
    name: c"gui-test-host".as_ptr(),
    vendor: c"test".as_ptr(),
    url: c"".as_ptr(),
    version: c"0".as_ptr(),
    get_extension: Some(no_extension),
    request_restart: None,
    request_process: None,
    request_callback: None,
};

/// A plugin instance from the entry's factory, and its gui extension (or null)
unsafe fn make_plugin(id: &CStr) -> (*const clap_plugin, *const clap_plugin_gui) {
    unsafe {
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
        assert!(!factory.is_null());
        let plugin = ((*factory).create_plugin.unwrap())(factory, &HOST, id.as_ptr());
        assert!(!plugin.is_null());
        assert!((((*plugin).init).unwrap())(plugin));
        let gui = ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_GUI.as_ptr()) as *const clap_plugin_gui;
        (plugin, gui)
    }
}

#[test]
fn api_is_x11_and_embedded_by_preference() {
    unsafe {
        let (plugin, gui) = make_plugin(c"lm.channel-strip.stereo");
        let gui = &*gui;
        assert!((gui.is_api_supported.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), false));
        assert!((gui.is_api_supported.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), true));
        assert!(!(gui.is_api_supported.unwrap())(plugin, c"win32".as_ptr(), false));
        assert!(!(gui.is_api_supported.unwrap())(plugin, ptr::null(), false));
        let mut api: *const c_char = ptr::null();
        let mut floating = true;
        assert!((gui.get_preferred_api.unwrap())(plugin, &mut api, &mut floating));
        assert_eq!(CStr::from_ptr(api), CLAP_WINDOW_API_X11);
        assert!(!floating);
        ((*plugin).destroy.unwrap())(plugin);
    }
}

#[test]
fn size_is_kept_and_checked_without_a_window() {
    unsafe {
        let (plugin, gui) = make_plugin(c"lm.channel-strip.mono");
        let gui = &*gui;
        let (mut w, mut h) = (0u32, 0u32);
        assert!((gui.get_size.unwrap())(plugin, &mut w, &mut h));
        assert_eq!((w, h), lm_clap_strip::panel::default_size());
        // the GUI exists only after `create`, which needs an X server: without one, the size checks are skipped
        if !(gui.create.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), false) {
            eprintln!("gui_window: no X server: the size checks with a created GUI are skipped");
            ((*plugin).destroy.unwrap())(plugin);
            return;
        }
        assert!(!(gui.set_size.unwrap())(plugin, 0, 100));
        assert!(!(gui.set_size.unwrap())(plugin, 100, 100_000));
        // the size is adjusted to the design's aspect ratio (800x500 is limited by its width)
        let (dw, dh) = lm_clap_strip::panel::default_size();
        assert!((gui.set_size.unwrap())(plugin, 800, 500));
        assert!((gui.get_size.unwrap())(plugin, &mut w, &mut h));
        assert_eq!(w, (dw as f32 * (500.0 / dh as f32)).round() as u32);
        assert_eq!(h, 500);
        assert!((gui.can_resize.unwrap())(plugin));
        let (mut aw, mut ah) = (10u32, 10u32);
        assert!((gui.adjust_size.unwrap())(plugin, &mut aw, &mut ah));
        assert!(aw as f32 >= dw as f32 * 0.6 - 1.0);
        (gui.destroy.unwrap())(plugin);
        ((*plugin).destroy.unwrap())(plugin);
    }
}

#[test]
fn embedded_window_opens_draws_and_closes_on_the_x_server() {
    let Ok((conn, screen)) = x11rb::connect(None) else {
        eprintln!("gui_window: no X server reachable (DISPLAY unset or refused): the window path is NOT verified");
        return;
    };
    let root = conn.setup().roots[screen].root;
    // an unmapped parent: nothing appears on the desktop
    let parent = conn.generate_id().unwrap();
    conn.create_window(
        x11rb::COPY_FROM_PARENT as u8,
        parent,
        root,
        0,
        0,
        320,
        200,
        0,
        WindowClass::INPUT_OUTPUT,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )
    .unwrap();
    conn.flush().unwrap();

    unsafe {
        let (plugin, gui) = make_plugin(c"lm.channel-strip.stereo");
        let gui = &*gui;
        assert!((gui.create.unwrap())(plugin, CLAP_WINDOW_API_X11.as_ptr(), false), "create");
        let window = clap_window { api: CLAP_WINDOW_API_X11.as_ptr(), specific: clap_sys::ext::gui::clap_window_handle { x11: parent as u64 } };
        assert!((gui.set_parent.unwrap())(plugin, &window), "set_parent");
        assert!((gui.show.unwrap())(plugin), "show (GL 3.3 context and one presented frame)");
        assert!((gui.hide.unwrap())(plugin), "hide");
        assert!((gui.show.unwrap())(plugin), "show again");
        (gui.destroy.unwrap())(plugin);
        ((*plugin).destroy.unwrap())(plugin);
    }
    conn.destroy_window(parent).unwrap();
    conn.flush().unwrap();
    eprintln!("gui_window: embedded window path verified on the X server (not a real host)");
}
