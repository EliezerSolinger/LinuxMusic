//! LinuxMusic's channel strip as a CLAP plugin: two plugins in one library, `lm.channel-strip.stereo` (2 channels)
//! and `lm.channel-strip.mono` (1 channel). The DSP is `lm_dsp::channel_strip::ChannelStrip`, unchanged.
//!
//! The GUI (`gui` module, phase F7): a window with an OpenGL 3.3 context, on the main thread only.
//!
//! Real-time rules: `process` does not allocate, lock or wait. Parameter values live in atomics, so the main thread
//! (flush, state load) and the audio thread never block each other; the audio thread rebuilds the strip's settings
//! when a value changed. Events are applied at their own frame (the block is cut at each event).

pub mod gui;
pub mod meter;
pub mod panel;
pub mod paint;
pub mod params;
pub mod text;

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    clap_event_header, clap_event_param_value, clap_input_events, clap_output_events, CLAP_CORE_EVENT_SPACE_ID,
    CLAP_EVENT_PARAM_VALUE,
};
use clap_sys::ext::audio_ports::{
    clap_audio_port_info, clap_plugin_audio_ports, CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_MONO,
    CLAP_PORT_STEREO,
};
use clap_sys::ext::params::{
    clap_host_params, clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE,
    CLAP_PARAM_IS_ENUM, CLAP_PARAM_IS_STEPPED, CLAP_PARAM_RESCAN_VALUES,
};
use clap_sys::ext::gui::CLAP_EXT_GUI;
use clap_sys::ext::state::{clap_plugin_state, CLAP_EXT_STATE};
use clap_sys::ext::timer_support::CLAP_EXT_TIMER_SUPPORT;
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{clap_process, clap_process_status, CLAP_PROCESS_CONTINUE};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::string_sizes::{CLAP_NAME_SIZE, CLAP_PATH_SIZE};
use clap_sys::version::CLAP_VERSION;

use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings};
use lm_dsp::tolerance::ChannelTolerance;
use params::{normalize, PARAM_COUNT, PARAMS};

/// Wrapper to put raw pointers in statics
struct SyncPtrs<T>(T);
unsafe impl<T> Sync for SyncPtrs<T> {}

static STEREO_FEATURES: SyncPtrs<[*const c_char; 3]> = SyncPtrs([
    c"audio-effect".as_ptr(),
    c"stereo".as_ptr(),
    ptr::null(),
]);
static MONO_FEATURES: SyncPtrs<[*const c_char; 3]> = SyncPtrs([
    c"audio-effect".as_ptr(),
    c"mono".as_ptr(),
    ptr::null(),
]);

static DESC_STEREO: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"lm.channel-strip.stereo".as_ptr(),
    name: c"LM Channel Strip (stereo)".as_ptr(),
    vendor: c"LinuxMusic".as_ptr(),
    url: c"".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: c"0.1.0".as_ptr(),
    description: c"The LinuxMusic mixer's channel strip, stereo. Window GUI with the panel (F9).".as_ptr(),
    features: STEREO_FEATURES.0.as_ptr(),
};

static DESC_MONO: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"lm.channel-strip.mono".as_ptr(),
    name: c"LM Channel Strip (mono)".as_ptr(),
    vendor: c"LinuxMusic".as_ptr(),
    url: c"".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: c"0.1.0".as_ptr(),
    description: c"The LinuxMusic mixer's channel strip, mono. Window GUI with the panel (F9).".as_ptr(),
    features: MONO_FEATURES.0.as_ptr(),
};

/// One plugin instance. `plugin` is the first field, so the host's pointer is the instance's pointer
#[repr(C)]
struct Instance {
    plugin: clap_plugin,
    mono: bool,
    /// The host that created the instance (valid for the instance's life, per CLAP)
    host: *const clap_host,
    /// The values, as f64 bits (written by the host's events, flush or state load)
    values: Box<[AtomicU64]>,
    /// Set when a value changed, so the audio thread rebuilds the settings
    dirty: AtomicBool,
    /// The audio thread's levels and gain reductions, read by the window (lock-free)
    meters: meter::Shared,
    // audio thread only
    settings: StripSettings,
    strip: Option<ChannelStrip>,
    scratch: Vec<[f32; 2]>,
    // main thread only (the gui extension); None until the host creates the GUI
    gui: Option<gui::Gui>,
}

impl Instance {
    fn value(&self, id: usize) -> f64 {
        f64::from_bits(self.values[id].load(Ordering::Relaxed))
    }

    fn set_value(&self, id: usize, value: f64) {
        self.values[id].store(normalize(id, value).to_bits(), Ordering::Relaxed);
        self.dirty.store(true, Ordering::Release);
    }

    fn snapshot(&self) -> [f64; PARAM_COUNT] {
        std::array::from_fn(|i| self.value(i))
    }

    fn refresh_settings(&mut self) {
        if self.dirty.swap(false, Ordering::Acquire) {
            self.settings = params::settings(&self.snapshot());
        }
    }

    /// Applies one event if it is a parameter change
    unsafe fn apply(&self, header: *const clap_event_header) {
        unsafe {
            if (*header).space_id != CLAP_CORE_EVENT_SPACE_ID || (*header).type_ != CLAP_EVENT_PARAM_VALUE {
                return;
            }
            let event = &*(header as *const clap_event_param_value);
            let id = event.param_id as usize;
            if id < PARAM_COUNT {
                self.set_value(id, event.value);
            }
        }
    }
}

/// The instance behind the host's plugin pointer
pub(crate) unsafe fn inst<'a>(plugin: *const clap_plugin) -> &'a mut Instance {
    unsafe { &mut *(plugin as *mut Instance) }
}

// ---- the plugin ----------------------------------------------------------------------------------------------------

unsafe extern "C" fn p_init(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn p_destroy(plugin: *const clap_plugin) {
    unsafe { drop(Box::from_raw(plugin as *mut Instance)) };
}

unsafe extern "C" fn p_activate(plugin: *const clap_plugin, sample_rate: f64, _min: u32, max: u32) -> bool {
    let i = unsafe { inst(plugin) };
    if !(sample_rate > 0.0 && sample_rate.is_finite()) {
        return false;
    }
    // allocation happens here, not in process
    i.strip = Some(ChannelStrip::new(sample_rate as f32));
    i.scratch = vec![[0.0; 2]; max.max(1) as usize];
    i.dirty.store(true, Ordering::Release);
    i.refresh_settings();
    true
}

unsafe extern "C" fn p_deactivate(plugin: *const clap_plugin) {
    let i = unsafe { inst(plugin) };
    i.strip = None;
    i.scratch = Vec::new();
}

unsafe extern "C" fn p_start(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn p_stop(_plugin: *const clap_plugin) {}

unsafe extern "C" fn p_reset(plugin: *const clap_plugin) {
    if let Some(strip) = unsafe { inst(plugin) }.strip.as_mut() {
        strip.reset();
    }
}

/// The channel's data of a buffer, or null
unsafe fn channel(buffers: *const clap_audio_buffer, c: u32) -> *mut f32 {
    if buffers.is_null() {
        return ptr::null_mut();
    }
    unsafe {
        let b = &*buffers;
        if b.data32.is_null() || c >= b.channel_count {
            return ptr::null_mut();
        }
        *b.data32.add(c as usize)
    }
}

/// Runs frames [from, to) of the block: reads the input, runs the strip, writes the output (in place is allowed)
unsafe fn render(i: &mut Instance, input: *const clap_audio_buffer, output: *mut clap_audio_buffer, from: usize, to: usize) {
    let channels = if i.mono { 1 } else { 2 };
    let mut f = from;
    while f < to {
        let n = (to - f).min(i.scratch.len());
        if n == 0 {
            break;
        }
        // read the input, mono or stereo, into the scratch
        for c in 0..2usize {
            let src_c = if i.mono { 0 } else { c as u32 };
            let src = unsafe { channel(input, src_c) };
            for k in 0..n {
                i.scratch[k][c] = if src.is_null() { 0.0 } else { unsafe { *src.add(f + k) } };
            }
        }
        if i.mono {
            for k in 0..n {
                i.scratch[k][1] = i.scratch[k][0];
            }
        }
        let in_peak = meter::block_peak(&i.scratch[..n]);
        i.refresh_settings();
        let had_input = i.scratch[..n].iter().any(|x| x[0] != 0.0 || x[1] != 0.0);
        let settings = i.settings;
        if let Some(strip) = i.strip.as_mut() {
            strip.process(
                &mut i.scratch[..n],
                &settings,
                had_input,
                &ChannelTolerance::NONE,
                InsertPoint::PostEq,
                None,
            );
        } else {
            for frame in i.scratch[..n].iter_mut() {
                *frame = [0.0; 2];
            }
        }
        // the meters (reads only: the audio is not touched)
        {
            let out = meter::block_stats(&i.scratch[..n]);
            let m = &i.meters;
            for c in 0..2 {
                m.peak_max(meter::IN_PEAK_L + c, in_peak[c]);
                m.peak_max(meter::OUT_PEAK_L + c, out.peak[c]);
                m.put(meter::OUT_RMS_L + c, (out.sum_sq[c] / n as f32).sqrt());
            }
            if let Some(strip) = i.strip.as_ref() {
                let (gate, comp) = strip.reductions();
                m.peak_max(meter::GR_A, comp.abs());
                m.peak_max(meter::GR_B, gate.abs());
            }
        }
        // write the output
        for c in 0..channels {
            let dst = unsafe { channel(output as *const clap_audio_buffer, c as u32) };
            if dst.is_null() {
                continue;
            }
            for k in 0..n {
                // subnormal results are written as 0 (inaudible; hosts' validators reject subnormal output)
                let v = i.scratch[k][c];
                let v = if v.abs() < f32::MIN_POSITIVE { 0.0 } else { v };
                unsafe { *dst.add(f + k) = v };
            }
        }
        f += n;
    }
}

unsafe extern "C" fn p_process(plugin: *const clap_plugin, process: *const clap_process) -> clap_process_status {
    let i = unsafe { inst(plugin) };
    let p = unsafe { &*process };
    let frames = p.frames_count as usize;
    let input = if p.audio_inputs_count > 0 && !p.audio_inputs.is_null() { p.audio_inputs } else { ptr::null() };
    let output = if p.audio_outputs_count > 0 && !p.audio_outputs.is_null() {
        p.audio_outputs
    } else {
        return CLAP_PROCESS_CONTINUE;
    };
    let events = p.in_events;
    let n_events = if events.is_null() {
        0
    } else {
        match unsafe { (*events).size } {
            Some(size) => unsafe { size(events) },
            None => 0,
        }
    };
    let get = |k: u32| -> *const clap_event_header {
        match unsafe { (*events).get } {
            Some(get) => unsafe { get(events, k) },
            None => ptr::null(),
        }
    };
    // Events are applied at their frame: the block is cut at each one
    let mut pos = 0usize;
    let mut ev = 0u32;
    loop {
        while ev < n_events {
            let h = get(ev);
            if h.is_null() {
                ev += 1;
                continue;
            }
            let t = (unsafe { (*h).time } as usize).min(frames);
            if t > pos {
                break;
            }
            unsafe { i.apply(h) };
            ev += 1;
        }
        if pos >= frames {
            break;
        }
        let next = if ev < n_events {
            let h = get(ev);
            if h.is_null() { frames } else { (unsafe { (*h).time } as usize).min(frames) }
        } else {
            frames
        };
        unsafe { render(i, input, output, pos, next) };
        pos = next;
    }
    CLAP_PROCESS_CONTINUE
}

unsafe extern "C" fn p_get_extension(_plugin: *const clap_plugin, id: *const c_char) -> *const c_void {
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_AUDIO_PORTS {
        &AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &PARAMS_EXT as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &STATE_EXT as *const _ as *const c_void
    } else if id == CLAP_EXT_GUI {
        &gui::GUI_EXT as *const _ as *const c_void
    } else if id == CLAP_EXT_TIMER_SUPPORT {
        &gui::TIMER_EXT as *const _ as *const c_void
    } else {
        ptr::null()
    }
}

unsafe extern "C" fn p_on_main_thread(_plugin: *const clap_plugin) {}

// ---- audio ports ----------------------------------------------------------------------------------------------------

static AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(ap_count), get: Some(ap_get) };

unsafe extern "C" fn ap_count(plugin: *const clap_plugin, _is_input: bool) -> u32 {
    let _ = plugin;
    1
}

unsafe extern "C" fn ap_get(plugin: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    if index != 0 || info.is_null() {
        return false;
    }
    let mono = unsafe { inst(plugin) }.mono;
    let mut out = clap_audio_port_info {
        id: if is_input { 0 } else { 1 },
        name: [0; CLAP_NAME_SIZE],
        flags: CLAP_AUDIO_PORT_IS_MAIN,
        channel_count: if mono { 1 } else { 2 },
        port_type: if mono { CLAP_PORT_MONO.as_ptr() } else { CLAP_PORT_STEREO.as_ptr() },
        in_place_pair: if is_input { 1 } else { 0 },
    };
    copy_name(&mut out.name, if is_input { "Input" } else { "Output" });
    unsafe { *info = out };
    true
}

// ---- parameters -----------------------------------------------------------------------------------------------------

static PARAMS_EXT: clap_plugin_params = clap_plugin_params {
    count: Some(pr_count),
    get_info: Some(pr_get_info),
    get_value: Some(pr_get_value),
    value_to_text: Some(pr_value_to_text),
    text_to_value: Some(pr_text_to_value),
    flush: Some(pr_flush),
};

unsafe extern "C" fn pr_count(_plugin: *const clap_plugin) -> u32 {
    PARAM_COUNT as u32
}

fn copy_name(dst: &mut [c_char], text: &str) {
    let cap = dst.len() - 1;
    for (d, s) in dst.iter_mut().zip(text.bytes().take(cap)) {
        *d = s as c_char;
    }
}

unsafe extern "C" fn pr_get_info(_plugin: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    let idx = index as usize;
    if idx >= PARAM_COUNT || info.is_null() {
        return false;
    }
    let def = &PARAMS[idx];
    let mut flags = CLAP_PARAM_IS_AUTOMATABLE;
    if !matches!(def.kind, params::Kind::Float) {
        flags |= CLAP_PARAM_IS_STEPPED;
    }
    if matches!(def.kind, params::Kind::Choice(_)) {
        flags |= CLAP_PARAM_IS_ENUM;
    }
    let mut out = clap_param_info {
        id: index,
        flags,
        cookie: ptr::null_mut(),
        name: [0; CLAP_NAME_SIZE],
        module: [0; CLAP_PATH_SIZE],
        min_value: def.min,
        max_value: def.max,
        default_value: def.default,
    };
    copy_name(&mut out.name, def.name);
    copy_name(&mut out.module, def.module);
    unsafe { *info = out };
    true
}

unsafe extern "C" fn pr_get_value(plugin: *const clap_plugin, id: u32, out: *mut f64) -> bool {
    let idx = id as usize;
    if idx >= PARAM_COUNT || out.is_null() {
        return false;
    }
    unsafe { *out = inst(plugin).value(idx) };
    true
}

unsafe extern "C" fn pr_value_to_text(
    _plugin: *const clap_plugin,
    id: u32,
    value: f64,
    buffer: *mut c_char,
    capacity: u32,
) -> bool {
    let idx = id as usize;
    if idx >= PARAM_COUNT || buffer.is_null() || capacity == 0 {
        return false;
    }
    let text = params::value_text(idx, value);
    let cap = capacity as usize;
    let bytes = text.as_bytes();
    let n = bytes.len().min(cap - 1);
    unsafe {
        for (k, b) in bytes[..n].iter().enumerate() {
            *buffer.add(k) = *b as c_char;
        }
        *buffer.add(n) = 0;
    }
    true
}

unsafe extern "C" fn pr_text_to_value(
    _plugin: *const clap_plugin,
    id: u32,
    text: *const c_char,
    out: *mut f64,
) -> bool {
    let idx = id as usize;
    if idx >= PARAM_COUNT || text.is_null() || out.is_null() {
        return false;
    }
    let Ok(s) = unsafe { CStr::from_ptr(text) }.to_str() else { return false };
    match params::text_value(idx, s) {
        Some(v) => {
            unsafe { *out = v };
            true
        }
        None => false,
    }
}

unsafe extern "C" fn pr_flush(plugin: *const clap_plugin, input: *const clap_input_events, out: *const clap_output_events) {
    let i = unsafe { inst(plugin) };
    if !input.is_null() {
        if let (Some(size), Some(get)) = (unsafe { (*input).size }, unsafe { (*input).get }) {
            for k in 0..unsafe { size(input) } {
                let h = unsafe { get(input, k) };
                if !h.is_null() {
                    unsafe { i.apply(h) };
                }
            }
        }
    }
    // the window's own changes since the last flush go out as the host's events (gesture and value)
    if !out.is_null() {
        gui::emit_pending(i, out);
    }
}

// ---- state ----------------------------------------------------------------------------------------------------------

const STATE_MAGIC: &[u8; 4] = b"LMCS";
const STATE_VERSION: u32 = 1;

static STATE_EXT: clap_plugin_state = clap_plugin_state { save: Some(st_save), load: Some(st_load) };

fn write_all(stream: *const clap_ostream, bytes: &[u8]) -> bool {
    let Some(write) = (unsafe { (*stream).write }) else { return false };
    let mut done = 0usize;
    while done < bytes.len() {
        let n = unsafe { write(stream, bytes[done..].as_ptr() as *const c_void, (bytes.len() - done) as u64) };
        if n <= 0 {
            return false;
        }
        done += n as usize;
    }
    true
}

fn read_all(stream: *const clap_istream, bytes: &mut [u8]) -> bool {
    let Some(read) = (unsafe { (*stream).read }) else { return false };
    let mut done = 0usize;
    while done < bytes.len() {
        let n = unsafe { read(stream, bytes[done..].as_mut_ptr() as *mut c_void, (bytes.len() - done) as u64) };
        if n <= 0 {
            return false;
        }
        done += n as usize;
    }
    true
}

/// Format: "LMCS", version (u32 LE), count (u32 LE), then the values as f64 LE
unsafe extern "C" fn st_save(plugin: *const clap_plugin, stream: *const clap_ostream) -> bool {
    if stream.is_null() {
        return false;
    }
    let i = unsafe { inst(plugin) };
    let mut bytes = Vec::with_capacity(12 + 8 * PARAM_COUNT);
    bytes.extend_from_slice(STATE_MAGIC);
    bytes.extend_from_slice(&STATE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(PARAM_COUNT as u32).to_le_bytes());
    for v in i.snapshot() {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    write_all(stream, &bytes)
}

unsafe extern "C" fn st_load(plugin: *const clap_plugin, stream: *const clap_istream) -> bool {
    if stream.is_null() {
        return false;
    }
    let i = unsafe { inst(plugin) };
    let mut head = [0u8; 12];
    if !read_all(stream, &mut head) || &head[0..4] != STATE_MAGIC {
        return false;
    }
    let version = u32::from_le_bytes(head[4..8].try_into().unwrap());
    let count = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    if version != STATE_VERSION || count > PARAM_COUNT {
        return false;
    }
    let mut body = vec![0u8; 8 * count];
    if !read_all(stream, &mut body) {
        return false;
    }
    let defaults = params::defaults();
    for id in 0..PARAM_COUNT {
        let v = if id < count {
            f64::from_le_bytes(body[8 * id..8 * id + 8].try_into().unwrap())
        } else {
            defaults[id]
        };
        // a NaN from a damaged state is replaced by the default
        let v = if v.is_finite() { v } else { defaults[id] };
        i.set_value(id, v);
    }
    // the values changed outside process: tell the host (CLAP params rescan, main thread)
    rescan_values(i);
    true
}

/// Asks the host to re-read the parameter values, through its `clap.params` extension when it has one
fn rescan_values(i: &Instance) {
    if i.host.is_null() {
        return;
    }
    unsafe {
        let host = &*i.host;
        let Some(get_extension) = host.get_extension else { return };
        let ext = get_extension(i.host, CLAP_EXT_PARAMS.as_ptr()) as *const clap_host_params;
        if ext.is_null() {
            return;
        }
        if let Some(rescan) = (*ext).rescan {
            rescan(i.host, CLAP_PARAM_RESCAN_VALUES);
        }
    }
}

// ---- factory and entry ----------------------------------------------------------------------------------------------

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(fa_count),
    get_plugin_descriptor: Some(fa_descriptor),
    create_plugin: Some(fa_create),
};

unsafe extern "C" fn fa_count(_factory: *const clap_plugin_factory) -> u32 {
    2
}

unsafe extern "C" fn fa_descriptor(_factory: *const clap_plugin_factory, index: u32) -> *const clap_plugin_descriptor {
    match index {
        0 => &DESC_STEREO,
        1 => &DESC_MONO,
        _ => ptr::null(),
    }
}

unsafe extern "C" fn fa_create(
    _factory: *const clap_plugin_factory,
    host: *const clap_host,
    plugin_id: *const c_char,
) -> *const clap_plugin {
    if plugin_id.is_null() {
        return ptr::null();
    }
    let id = unsafe { CStr::from_ptr(plugin_id) };
    let (desc, mono) = if id == c"lm.channel-strip.stereo" {
        (&DESC_STEREO, false)
    } else if id == c"lm.channel-strip.mono" {
        (&DESC_MONO, true)
    } else {
        return ptr::null();
    };
    let defaults = params::defaults();
    let values: Box<[AtomicU64]> = defaults.iter().map(|v| AtomicU64::new(v.to_bits())).collect();
    let instance = Box::new(Instance {
        plugin: clap_plugin {
            desc,
            plugin_data: ptr::null_mut(),
            init: Some(p_init),
            destroy: Some(p_destroy),
            activate: Some(p_activate),
            deactivate: Some(p_deactivate),
            start_processing: Some(p_start),
            stop_processing: Some(p_stop),
            reset: Some(p_reset),
            process: Some(p_process),
            get_extension: Some(p_get_extension),
            on_main_thread: Some(p_on_main_thread),
        },
        mono,
        host,
        values,
        dirty: AtomicBool::new(true),
        meters: meter::Shared::new(),
        settings: params::settings(&defaults),
        strip: None,
        scratch: Vec::new(),
        gui: None,
    });
    Box::into_raw(instance) as *const clap_plugin
}

unsafe extern "C" fn entry_init(_plugin_path: *const c_char) -> bool {
    true
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_get_factory(factory_id: *const c_char) -> *const c_void {
    if factory_id.is_null() {
        return ptr::null();
    }
    if unsafe { CStr::from_ptr(factory_id) } == CLAP_PLUGIN_FACTORY_ID {
        &FACTORY as *const _ as *const c_void
    } else {
        ptr::null()
    }
}

/// The library's entry point, as the CLAP standard names it
#[unsafe(no_mangle)]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_get_factory),
};

