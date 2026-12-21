//! The CLAP GUI of the channel strip (`clap.gui`, API "x11"): a window with an OpenGL 3.3 core context, drawn by
//! `lm-gl-core-gl` (phase F7 of `docs/plano-nucleo-gl-independente.md`).
//!
//! F7: the window opens, the context is created and the frame is presented. F8: text. F9 (this): the panel of
//! `panel.rs` (knobs, faders, switches, choices, meter) painted by `paint.rs`, with the mouse in the event pump.
//! A mouse change is applied like a host change: `Instance::set_value` (the audio thread picks it up), then a
//! CLAP output event (gesture begin, value, gesture end) that the host gets at the next `flush`, and
//! `request_flush`. The window redraws on expose, on a resize, on a change of its own and when the host changes a
//! value (checked on the timer).
//!
//! - Floating: the plugin creates a top-level X window on the root window when the host shows it.
//! - Embedded: the host gives a parent X window (`set_parent`); the plugin creates a child window of it, the size
//!   of the GUI, and draws there. The host's window is never drawn into directly.
//! - The X visual is queried from the window (`GetWindowAttributes`) and passed to EGL, so the EGL config matches it.
//! - Events are read from a `clap.timer-support` timer when the host offers it (the timer also redraws after an
//!   expose or a resize). Without the timer the frame is drawn at show, set_parent and set_size only.
//!
//! Main thread only, as the CLAP gui extension requires. Nothing here runs on the audio thread, and the audio code
//! (`process`, params, state) does not use this module. Every failure returns `false` (no panics across the C ABI).

use core::ffi::{c_char, CStr};

use clap_sys::events::{
    clap_event_header, clap_event_param_gesture, clap_event_param_value, clap_output_events, CLAP_CORE_EVENT_SPACE_ID,
    CLAP_EVENT_PARAM_GESTURE_BEGIN, CLAP_EVENT_PARAM_GESTURE_END, CLAP_EVENT_PARAM_VALUE,
};
use clap_sys::ext::gui::{clap_gui_resize_hints, clap_plugin_gui, clap_window, CLAP_WINDOW_API_X11};
use clap_sys::ext::params::{clap_host_params, CLAP_EXT_PARAMS};
use clap_sys::ext::timer_support::{clap_host_timer_support, clap_plugin_timer_support, CLAP_EXT_TIMER_SUPPORT};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;

use lm_gl_core_gl::GlCoreRenderer;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::meter;
use crate::panel::{self, Action, Input, Panel};
use crate::params::PARAM_COUNT;
use crate::paint;
use crate::text::Font;
use crate::{inst, Instance};

/// Largest size accepted (the GL target and the X window limit).
const MAX_SIZE: u32 = 4096;
/// Period of the event timer, in milliseconds.
const TIMER_PERIOD_MS: u32 = 33;

/// Clear colour (RGBA) of the window (the panel's background).
const CLEAR: [f32; 4] = [0.10, 0.10, 0.12, 1.0];

/// A change the window made, waiting for the host's next flush (the CLAP output events)
#[derive(Clone, Copy, Debug, PartialEq)]
enum Out {
    Begin(usize),
    Value(usize, f64),
    End(usize),
}

/// The size of a new window: the design size, or smaller (same aspect ratio) to fit the screen (the host may set
/// another with `set_size`).
fn default_size(screen: Option<(u32, u32)>) -> (u32, u32) {
    let design = panel::default_size();
    screen.map_or(design, |sc| panel::size_for_screen(design, sc))
}

fn design() -> (u32, u32) {
    panel::default_size()
}

/// The GUI state of one instance. Lives in `Instance::gui` (None until `create`).
pub struct Gui {
    // Declared first so that it is dropped (its GL context destroyed) before the X connection goes.
    renderer: Option<GlCoreRenderer>,
    conn: RustConnection,
    root: u32,
    /// The host's window when embedded (None when floating)
    parent: Option<u32>,
    /// Our X window: a child of `parent`, or a top-level window on the root
    window: Option<u32>,
    /// The visual of `window` (EGL config is chosen from it)
    visual: u32,
    width: u32,
    height: u32,
    mapped: bool,
    /// Set when the frame must be drawn again (expose, resize, a change)
    dirty: bool,
    /// The values the last frame was drawn with (None before the first frame)
    drawn: Option<[f64; PARAM_COUNT]>,
    host: *const clap_host,
    timer_id: Option<u32>,
    /// The font of the labels and values (F8), loaded once
    font: Font,
    /// The panel: the controls' places and the mouse state
    panel: Panel,
    /// Changes waiting for the host's flush (emitted as CLAP output events)
    out: Vec<Out>,
    /// The meters as the window shows them (hold and fall), and when they were last advanced
    meters: meter::View,
    last_tick: std::time::Instant,
}

impl Gui {
    fn connect(host: *const clap_host) -> Result<Self, String> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| format!("cannot connect to the X server: {e}"))?;
        let sc = conn.setup().roots.get(screen).ok_or("no X screen")?;
        let root = sc.root;
        let screen_px = (sc.width_in_pixels as u32, sc.height_in_pixels as u32);
        let font = Font::load()?;
        let (width, height) = default_size(Some(screen_px));
        let mut panel = Panel::new();
        panel.set_ui_scale(panel::fit_scale(design(), width, height));
        Ok(Self {
            font,
            renderer: None,
            conn,
            root,
            parent: None,
            window: None,
            visual: 0,
            width,
            height,
            mapped: false,
            dirty: true,
            drawn: None,
            host,
            timer_id: None,
            panel,
            out: Vec::new(),
            meters: meter::View::new(),
            last_tick: std::time::Instant::now(),
        })
    }

    /// Creates our window under `parent` (or the root window when floating) and reads its visual.
    fn create_window(&mut self, parent: u32) -> Result<(), String> {
        let wid = self.conn.generate_id().map_err(|e| e.to_string())?;
        let aux = CreateWindowAux::new().event_mask(
            EventMask::EXPOSURE
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION,
        );
        self.conn
            .create_window(
                x11rb::COPY_FROM_PARENT as u8,
                wid,
                parent,
                0,
                0,
                self.width as u16,
                self.height as u16,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &aux,
            )
            .map_err(|e| e.to_string())?;
        let attrs = self.conn.get_window_attributes(wid).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        self.visual = attrs.visual;
        self.window = Some(wid);
        self.conn.flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn start_timer(&mut self) {
        if self.timer_id.is_some() || self.host.is_null() {
            return;
        }
        // SAFETY: the host pointer is valid for the instance's life (CLAP); the extension is read on the main thread.
        unsafe {
            let host = &*self.host;
            let Some(get_extension) = host.get_extension else { return };
            let ext = get_extension(self.host, CLAP_EXT_TIMER_SUPPORT.as_ptr()) as *const clap_host_timer_support;
            if ext.is_null() {
                return;
            }
            if let Some(register) = (*ext).register_timer {
                let mut id = 0u32;
                if register(self.host, TIMER_PERIOD_MS, &mut id) {
                    self.timer_id = Some(id);
                }
            }
        }
    }

    fn stop_timer(&mut self) {
        let Some(id) = self.timer_id.take() else { return };
        // SAFETY: as in `start_timer`.
        unsafe {
            let host = &*self.host;
            let Some(get_extension) = host.get_extension else { return };
            let ext = get_extension(self.host, CLAP_EXT_TIMER_SUPPORT.as_ptr()) as *const clap_host_timer_support;
            if !ext.is_null() {
                if let Some(unregister) = (*ext).unregister_timer {
                    unregister(self.host, id);
                }
            }
        }
    }

    fn show(&mut self, values: &[f64; PARAM_COUNT]) -> Result<(), String> {
        if self.window.is_none() {
            let root = self.root;
            self.create_window(root)?;
        }
        let wid = self.window.ok_or("no window")?;
        self.conn.map_window(wid).map_err(|e| e.to_string())?;
        self.conn.flush().map_err(|e| e.to_string())?;
        self.mapped = true;
        self.dirty = true;
        self.start_timer();
        self.draw(values)
    }

    fn hide(&mut self) {
        if let Some(wid) = self.window {
            let _ = self.conn.unmap_window(wid);
            let _ = self.conn.flush();
        }
        self.mapped = false;
    }

    fn configure(&mut self) {
        if let Some(wid) = self.window {
            let aux = ConfigureWindowAux::new()
                .width(self.width)
                .height(self.height);
            let _ = self.conn.configure_window(wid, &aux);
            let _ = self.conn.flush();
        }
        self.dirty = true;
    }

    /// Reads the pending X events and applies the mouse ones to the panel. Then draws if the frame is dirty:
    /// after an expose, a resize, a change of a value, or a value the host changed (compared with the last frame).
    /// Main thread only. Returns true when the host must flush (a change was made here).
    fn pump(&mut self, inst: &Instance) -> bool {
        let mut inputs = Vec::new();
        while let Ok(Some(event)) = self.conn.poll_for_event() {
            match event {
                Event::Expose(e) if e.count == 0 => self.dirty = true,
                Event::ConfigureNotify(e) if Some(e.window) == self.window => {
                    let (w, h) = (e.width as u32, e.height as u32);
                    if w > 0 && h > 0 && (w != self.width || h != self.height) {
                        self.width = w;
                        self.height = h;
                        self.panel.set_ui_scale(panel::fit_scale(design(), w, h));
                        self.dirty = true;
                    }
                }
                Event::ButtonPress(e) if Some(e.event) == self.window => {
                    let (x, y) = (e.event_x as f32, e.event_y as f32);
                    let shift = u16::from(e.state) & 1 != 0;
                    match e.detail {
                        1 => inputs.push(Input::Press { x, y, time_ms: e.time, shift }),
                        4 => inputs.push(Input::Wheel { x, y, up: true, shift }),
                        5 => inputs.push(Input::Wheel { x, y, up: false, shift }),
                        _ => {}
                    }
                }
                Event::ButtonRelease(e) if Some(e.event) == self.window && e.detail == 1 => {
                    inputs.push(Input::Release { x: e.event_x as f32, y: e.event_y as f32 });
                }
                Event::MotionNotify(e) if Some(e.event) == self.window => {
                    let shift = u16::from(e.state) & 1 != 0;
                    inputs.push(Input::Motion { x: e.event_x as f32, y: e.event_y as f32, shift });
                }
                _ => {}
            }
        }
        let mut values = inst.snapshot();
        let mut changed = false;
        for input in inputs {
            let actions = self.panel.handle(input, &values);
            if !actions.is_empty() {
                changed = true;
                self.apply(inst, &actions);
                values = inst.snapshot();
            }
        }
        if self.drawn != Some(values) {
            self.dirty = true;
        }
        // the meters: read the audio thread's levels, advance hold and fall; the frame is redrawn only when a bar
        // moved by a visible step (0.5 dB), so an idle window (silence, nothing changing) is not redrawn at all
        let now = std::time::Instant::now();
        let dt_ms = now.duration_since(self.last_tick).as_secs_f32() * 1000.0;
        self.last_tick = now;
        if self.mapped {
            if self.meters.poll(&inst.meters, dt_ms) {
                self.dirty = true;
            }
        }
        if self.mapped && self.dirty {
            if let Err(e) = self.draw(&values) {
                eprintln!("LM-CLAP-GUI: error: {e}");
            }
        }
        changed
    }

    /// Applies the panel's actions the way a host change is applied: the instance's value (for the audio thread),
    /// and the gesture and value as output events for the host's next flush.
    fn apply(&mut self, inst: &Instance, actions: &[Action]) {
        for a in actions {
            match *a {
                Action::Begin(id) => self.out.push(Out::Begin(id)),
                Action::Set(id, v) => {
                    inst.set_value(id, v);
                    self.out.push(Out::Value(id, inst.value(id)));
                }
                Action::End(id) => self.out.push(Out::End(id)),
            }
        }
    }

    /// Writes the pending changes as CLAP output events (called from `params.flush`, main thread)
    fn emit(&mut self, out: *const clap_output_events) {
        let Some(try_push) = (unsafe { (*out).try_push }) else {
            self.out.clear();
            return;
        };
        for e in self.out.drain(..) {
            let header = |size: usize, type_: u16| clap_event_header {
                size: size as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_,
                flags: 0,
            };
            match e {
                Out::Value(id, value) => {
                    let ev = clap_event_param_value {
                        header: header(core::mem::size_of::<clap_event_param_value>(), CLAP_EVENT_PARAM_VALUE),
                        param_id: id as u32,
                        cookie: core::ptr::null_mut(),
                        note_id: -1,
                        port_index: -1,
                        channel: -1,
                        key: -1,
                        value,
                    };
                    unsafe { try_push(out, &ev.header) };
                }
                Out::Begin(id) | Out::End(id) => {
                    let type_ = if matches!(e, Out::Begin(_)) { CLAP_EVENT_PARAM_GESTURE_BEGIN } else { CLAP_EVENT_PARAM_GESTURE_END };
                    let ev = clap_event_param_gesture {
                        header: header(core::mem::size_of::<clap_event_param_gesture>(), type_),
                        param_id: id as u32,
                    };
                    unsafe { try_push(out, &ev.header) };
                }
            }
        }
    }

    /// Clears the window and draws the panel, then presents. Creates the GL context on first use.
    fn draw(&mut self, values: &[f64; PARAM_COUNT]) -> Result<(), String> {
        let wid = self.window.ok_or("no window")?;
        if self.renderer.is_none() {
            self.renderer = Some(GlCoreRenderer::new_window(wid, self.visual).map_err(|e| format!("{e:#}"))?);
        }
        let (w, h) = (self.width as f32, self.height as f32);
        let renderer = self.renderer.as_mut().ok_or("no renderer")?;
        let scene = paint::build_scene(&self.panel.layout, values, &self.meters.frame(), &self.font, renderer.atlas(), w, h, self.panel.ui_scale())?;
        renderer.present_window(&scene, self.width, self.height, CLEAR).map_err(|e| format!("{e:#}"))?;
        self.drawn = Some(*values);
        self.dirty = false;
        Ok(())
    }
}

impl Drop for Gui {
    fn drop(&mut self) {
        self.stop_timer();
        self.renderer = None;
        if let Some(wid) = self.window.take() {
            let _ = self.conn.destroy_window(wid);
            let _ = self.conn.flush();
        }
    }
}

// ---- the extension --------------------------------------------------------------------------------------------------

fn is_x11(api: *const c_char) -> bool {
    !api.is_null() && unsafe { CStr::from_ptr(api) } == CLAP_WINDOW_API_X11
}

/// The instance's GUI, if created
unsafe fn gui_of<'a>(plugin: *const clap_plugin) -> Option<&'a mut Gui> {
    let i: &mut Instance = unsafe { inst(plugin) };
    i.gui.as_mut()
}

unsafe extern "C" fn g_is_api_supported(_plugin: *const clap_plugin, api: *const c_char, _is_floating: bool) -> bool {
    is_x11(api)
}

unsafe extern "C" fn g_get_preferred_api(_plugin: *const clap_plugin, api: *mut *const c_char, is_floating: *mut bool) -> bool {
    if api.is_null() || is_floating.is_null() {
        return false;
    }
    unsafe {
        *api = CLAP_WINDOW_API_X11.as_ptr();
        *is_floating = false;
    }
    true
}

unsafe extern "C" fn g_create(plugin: *const clap_plugin, api: *const c_char, _is_floating: bool) -> bool {
    if !is_x11(api) {
        return false;
    }
    let i = unsafe { inst(plugin) };
    if i.gui.is_some() {
        return true;
    }
    match Gui::connect(i.host) {
        Ok(g) => {
            i.gui = Some(g);
            true
        }
        Err(e) => {
            eprintln!("LM-CLAP-GUI: error: {e}");
            false
        }
    }
}

unsafe extern "C" fn g_destroy(plugin: *const clap_plugin) {
    unsafe { inst(plugin) }.gui = None;
}

unsafe extern "C" fn g_set_scale(_plugin: *const clap_plugin, _scale: f64) -> bool {
    // the window is in device pixels; the host scales nothing for us
    false
}

unsafe extern "C" fn g_get_size(plugin: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    if width.is_null() || height.is_null() {
        return false;
    }
    let (w, h) = unsafe { gui_of(plugin) }.map_or_else(|| default_size(None), |g| (g.width, g.height));
    unsafe {
        *width = w;
        *height = h;
    }
    true
}

unsafe extern "C" fn g_can_resize(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn g_get_resize_hints(_plugin: *const clap_plugin, hints: *mut clap_gui_resize_hints) -> bool {
    if hints.is_null() {
        return false;
    }
    let d = design();
    unsafe {
        *hints = clap_gui_resize_hints {
            can_resize_horizontally: true,
            can_resize_vertically: true,
            preserve_aspect_ratio: true,
            aspect_ratio_width: d.0,
            aspect_ratio_height: d.1,
        };
    }
    true
}

unsafe extern "C" fn g_adjust_size(_plugin: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    if width.is_null() || height.is_null() {
        return false;
    }
    let (w, h) = panel::adjust_size(design(), unsafe { *width }, unsafe { *height });
    unsafe {
        *width = w;
        *height = h;
    }
    true
}

unsafe extern "C" fn g_set_size(plugin: *const clap_plugin, width: u32, height: u32) -> bool {
    if width == 0 || height == 0 || width > MAX_SIZE || height > MAX_SIZE {
        return false;
    }
    let Some(g) = (unsafe { gui_of(plugin) }) else { return false };
    // the interface keeps its aspect ratio: the window takes the adjusted size
    let (width, height) = panel::adjust_size(design(), width, height);
    g.width = width;
    g.height = height;
    g.panel.set_ui_scale(panel::fit_scale(design(), width, height));
    g.configure();
    true
}

unsafe extern "C" fn g_set_parent(plugin: *const clap_plugin, window: *const clap_window) -> bool {
    if window.is_null() {
        return false;
    }
    let w = unsafe { &*window };
    if !is_x11(w.api) {
        return false;
    }
    let parent = unsafe { w.specific.x11 } as u32;
    let Some(g) = (unsafe { gui_of(plugin) }) else { return false };
    if g.window.is_some() {
        return false;
    }
    g.parent = Some(parent);
    match g.create_window(parent) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("LM-CLAP-GUI: error: cannot create the window under the host's window: {e}");
            g.parent = None;
            false
        }
    }
}

unsafe extern "C" fn g_set_transient(_plugin: *const clap_plugin, _window: *const clap_window) -> bool {
    false
}

unsafe extern "C" fn g_suggest_title(_plugin: *const clap_plugin, _title: *const c_char) {}

unsafe extern "C" fn g_show(plugin: *const clap_plugin) -> bool {
    let i = unsafe { inst(plugin) };
    let values = i.snapshot();
    let Some(g) = i.gui.as_mut() else { return false };
    match g.show(&values) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("LM-CLAP-GUI: error: show: {e}");
            false
        }
    }
}

unsafe extern "C" fn g_hide(plugin: *const clap_plugin) -> bool {
    let Some(g) = (unsafe { gui_of(plugin) }) else { return false };
    g.hide();
    true
}

pub(crate) static GUI_EXT: clap_plugin_gui = clap_plugin_gui {
    is_api_supported: Some(g_is_api_supported),
    get_preferred_api: Some(g_get_preferred_api),
    create: Some(g_create),
    destroy: Some(g_destroy),
    set_scale: Some(g_set_scale),
    get_size: Some(g_get_size),
    can_resize: Some(g_can_resize),
    get_resize_hints: Some(g_get_resize_hints),
    adjust_size: Some(g_adjust_size),
    set_size: Some(g_set_size),
    set_parent: Some(g_set_parent),
    set_transient: Some(g_set_transient),
    suggest_title: Some(g_suggest_title),
    show: Some(g_show),
    hide: Some(g_hide),
};

unsafe extern "C" fn t_on_timer(plugin: *const clap_plugin, timer_id: u32) {
    let i = unsafe { inst(plugin) };
    // the GUI is taken out while it runs, so that it can read the instance (main thread, so nothing else looks)
    let Some(mut g) = i.gui.take() else { return };
    if g.timer_id != Some(timer_id) {
        i.gui = Some(g);
        return;
    }
    let flush = g.pump(i);
    let host = i.host;
    i.gui = Some(g);
    if flush {
        request_flush(host);
    }
}

/// Asks the host to call `params.flush` soon (through its `clap.params` extension, when it has one)
pub(crate) fn request_flush(host: *const clap_host) {
    if host.is_null() {
        return;
    }
    unsafe {
        let h = &*host;
        let Some(get_extension) = h.get_extension else { return };
        let ext = get_extension(host, CLAP_EXT_PARAMS.as_ptr()) as *const clap_host_params;
        if ext.is_null() {
            return;
        }
        if let Some(request) = (*ext).request_flush {
            request(host);
        }
    }
}

/// The window's pending changes go to the host's output events (called from `params.flush`, main thread)
pub(crate) fn emit_pending(i: &mut Instance, out: *const clap_output_events) {
    if let Some(g) = i.gui.as_mut() {
        g.emit(out);
    }
}

pub(crate) static TIMER_EXT: clap_plugin_timer_support = clap_plugin_timer_support { on_timer: Some(t_on_timer) };
