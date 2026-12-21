//! LinuxMusic's mastering effects as CLAP plugins, each with a window GUI (see `src/ui`). One library per feature (see Cargo.toml): each feature
//! builds a file that holds that effect's plugins (stereo, and mono where the effect makes sense):
//!
//! - `ssl`: `lm.ssl-bus-comp.stereo`, `lm.ssl-bus-comp.mono` (SSL 4000 G bus compressor)
//! - `pultec`: `lm.pultec-eqp1a.stereo`, `lm.pultec-eqp1a.mono` (Pultec EQP-1A)
//! - `limiter`: `lm.peak-limiter.stereo`, `lm.peak-limiter.mono`
//! - `maximizer`: `lm.maximizer.stereo`, `lm.maximizer.mono`
//! - `master-stereo`: `lm.master-stereo` (WIDTH, BASS mono, AIR; stereo only)
//!
//! Real-time rules: `process` does not allocate, lock or wait. Parameter values live in atomics, so the main thread
//! (flush, state load) and the audio thread never block each other. Events are applied at their own frame (the block
//! is cut at each one).

pub mod engine;
pub mod meter;
pub mod ui;

use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, clap_event_header, clap_event_param_value, clap_input_events,
    clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_MONO, CLAP_PORT_STEREO, clap_audio_port_info,
    clap_plugin_audio_ports,
};
use clap_sys::ext::gui::CLAP_EXT_GUI;
use clap_sys::ext::timer_support::CLAP_EXT_TIMER_SUPPORT;
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_ENUM, CLAP_PARAM_IS_STEPPED, CLAP_PARAM_RESCAN_VALUES,
    clap_host_params, clap_param_info, clap_plugin_params,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{CLAP_PROCESS_CONTINUE, clap_process, clap_process_status};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::string_sizes::{CLAP_NAME_SIZE, CLAP_PATH_SIZE};
use clap_sys::version::CLAP_VERSION;

use engine::{CHUNK, Engine, Kind, MAX_PARAMS};

/// Wrapper to put raw pointers in statics
struct SyncPtrs<T>(T);
unsafe impl<T> Sync for SyncPtrs<T> {}

const FEAT_AE_STEREO: SyncPtrs<[*const c_char; 4]> =
    SyncPtrs([c"audio-effect".as_ptr(), c"stereo".as_ptr(), c"mastering".as_ptr(), ptr::null()]);
const FEAT_AE_MONO: SyncPtrs<[*const c_char; 4]> =
    SyncPtrs([c"audio-effect".as_ptr(), c"mono".as_ptr(), c"mastering".as_ptr(), ptr::null()]);

macro_rules! descriptor {
    ($name:ident, $id:expr, $label:expr, $desc:expr, $features:expr) => {
        static $name: clap_plugin_descriptor = clap_plugin_descriptor {
            clap_version: CLAP_VERSION,
            id: $id.as_ptr(),
            name: $label.as_ptr(),
            vendor: c"LinuxMusic".as_ptr(),
            url: c"".as_ptr(),
            manual_url: c"".as_ptr(),
            support_url: c"".as_ptr(),
            version: c"0.1.0".as_ptr(),
            description: $desc.as_ptr(),
            features: $features.0.as_ptr(),
        };
    };
}

descriptor!(D_SSL_S, c"lm.ssl-bus-comp.stereo", c"LM SSL Bus Compressor (stereo)", c"SSL 4000 G bus compressor, stereo. Window GUI.", FEAT_AE_STEREO);
descriptor!(D_SSL_M, c"lm.ssl-bus-comp.mono", c"LM SSL Bus Compressor (mono)", c"SSL 4000 G bus compressor, mono. Window GUI.", FEAT_AE_MONO);
descriptor!(D_PUL_S, c"lm.pultec-eqp1a.stereo", c"LM Pultec EQP-1A (stereo)", c"Pultec EQP-1A equalizer, stereo. Window GUI.", FEAT_AE_STEREO);
descriptor!(D_PUL_M, c"lm.pultec-eqp1a.mono", c"LM Pultec EQP-1A (mono)", c"Pultec EQP-1A equalizer, mono. Window GUI.", FEAT_AE_MONO);
descriptor!(D_LIM_S, c"lm.peak-limiter.stereo", c"LM Peak Limiter (stereo)", c"Look-ahead true-peak limiter, stereo. Window GUI.", FEAT_AE_STEREO);
descriptor!(D_LIM_M, c"lm.peak-limiter.mono", c"LM Peak Limiter (mono)", c"Look-ahead true-peak limiter, mono. Window GUI.", FEAT_AE_MONO);
descriptor!(D_MAX_S, c"lm.maximizer.stereo", c"LM Maximizer (stereo)", c"Brickwall maximiser with true peak and dither, stereo. Window GUI.", FEAT_AE_STEREO);
descriptor!(D_MAX_M, c"lm.maximizer.mono", c"LM Maximizer (mono)", c"Brickwall maximiser with true peak and dither, mono. Window GUI.", FEAT_AE_MONO);
descriptor!(D_MST_S, c"lm.master-stereo", c"LM Master Stereo", c"Master stereo section: width, mono bass, air. Stereo only. Window GUI.", FEAT_AE_STEREO);

/// One plugin the library holds: its id, descriptor, what it runs, and its channel count
struct Entry {
    id: &'static CStr,
    desc: &'static clap_plugin_descriptor,
    kind: Kind,
    mono: bool,
}

/// The plugins this build holds (its features)
fn catalogue() -> Vec<Entry> {
    let mut v = Vec::new();
    let mut add = |id: &'static CStr, desc, kind, mono| v.push(Entry { id, desc, kind, mono });
    #[cfg(feature = "ssl")]
    {
        add(c"lm.ssl-bus-comp.stereo", &D_SSL_S, Kind::Ssl, false);
        add(c"lm.ssl-bus-comp.mono", &D_SSL_M, Kind::Ssl, true);
    }
    #[cfg(feature = "pultec")]
    {
        add(c"lm.pultec-eqp1a.stereo", &D_PUL_S, Kind::Pultec, false);
        add(c"lm.pultec-eqp1a.mono", &D_PUL_M, Kind::Pultec, true);
    }
    #[cfg(feature = "limiter")]
    {
        add(c"lm.peak-limiter.stereo", &D_LIM_S, Kind::Limiter, false);
        add(c"lm.peak-limiter.mono", &D_LIM_M, Kind::Limiter, true);
    }
    #[cfg(feature = "maximizer")]
    {
        add(c"lm.maximizer.stereo", &D_MAX_S, Kind::Maximizer, false);
        add(c"lm.maximizer.mono", &D_MAX_M, Kind::Maximizer, true);
    }
    #[cfg(feature = "master-stereo")]
    add(c"lm.master-stereo", &D_MST_S, Kind::Master, false);
    v
}

/// One plugin instance. `plugin` is the first field, so the host's pointer is the instance's pointer
#[repr(C)]
struct Instance {
    plugin: clap_plugin,
    kind: Kind,
    mono: bool,
    /// The host that created the instance (valid for the instance's life, per CLAP)
    host: *const clap_host,
    /// The window (main thread only); None until the host creates it
    gui: Option<Box<ui::gui::Gui>>,
    /// The values, as f64 bits (written by the host's events, flush or state load)
    values: Box<[AtomicU64]>,
    /// Set when a value changed, so the audio thread hands the new values to the engine
    dirty: AtomicBool,
    // audio thread only
    /// The audio thread's levels and gain reductions, read by the window (lock-free)
    meters: meter::Shared,
    engine: Option<Box<dyn Engine>>,
    scratch: Vec<[f32; 2]>,
}

impl Instance {
    fn count(&self) -> usize {
        self.kind.params().len()
    }

    fn value(&self, id: usize) -> f64 {
        f64::from_bits(self.values[id].load(Ordering::Relaxed))
    }

    fn set_value(&self, id: usize, value: f64) {
        self.values[id].store(self.kind.normalize(id, value).to_bits(), Ordering::Relaxed);
        self.dirty.store(true, Ordering::Release);
    }

    fn snapshot(&self) -> [f64; MAX_PARAMS] {
        let mut out = [0.0; MAX_PARAMS];
        for (i, o) in out.iter_mut().enumerate().take(self.count()) {
            *o = self.value(i);
        }
        out
    }

    /// Hands the values to the engine when one changed
    fn refresh(&mut self) {
        if self.dirty.swap(false, Ordering::Acquire) {
            let snap = self.snapshot();
            let n = self.count();
            if let Some(e) = self.engine.as_mut() {
                e.apply(&snap[..n]);
            }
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
            if id < self.count() {
                self.set_value(id, event.value);
            }
        }
    }
}

/// The instance behind the host's plugin pointer
unsafe fn inst<'a>(plugin: *const clap_plugin) -> &'a mut Instance {
    unsafe { &mut *(plugin as *mut Instance) }
}

// ---- the plugin -----------------------------------------------------------------------------------------------------

unsafe extern "C" fn p_init(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn p_destroy(plugin: *const clap_plugin) {
    unsafe { drop(Box::from_raw(plugin as *mut Instance)) };
}

unsafe extern "C" fn p_activate(plugin: *const clap_plugin, sample_rate: f64, _min: u32, _max: u32) -> bool {
    let i = unsafe { inst(plugin) };
    if !(sample_rate > 0.0 && sample_rate.is_finite()) {
        return false;
    }
    let channels = if i.mono { 1 } else { 2 };
    // allocation happens here, not in process: the engine and the scratch
    match engine::make(i.kind, sample_rate, channels) {
        Ok(e) => i.engine = Some(e),
        Err(_) => return false,
    }
    i.scratch = vec![[0.0; 2]; CHUNK];
    i.dirty.store(true, Ordering::Release);
    i.refresh();
    true
}

unsafe extern "C" fn p_deactivate(plugin: *const clap_plugin) {
    let i = unsafe { inst(plugin) };
    i.engine = None;
    i.scratch = Vec::new();
}

unsafe extern "C" fn p_start(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn p_stop(_plugin: *const clap_plugin) {}

unsafe extern "C" fn p_reset(plugin: *const clap_plugin) {
    if let Some(e) = unsafe { inst(plugin) }.engine.as_mut() {
        e.reset();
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

/// Runs frames [from, to) of the block: reads the input, runs the engine, writes the output (in place is allowed)
unsafe fn render(i: &mut Instance, input: *const clap_audio_buffer, output: *mut clap_audio_buffer, from: usize, to: usize) {
    let channels = if i.mono { 1 } else { 2 };
    let mut f = from;
    while f < to {
        let n = (to - f).min(i.scratch.len());
        if n == 0 {
            break;
        }
        for c in 0..2usize {
            let src_c = if i.mono { 0 } else { c as u32 };
            let src = unsafe { channel(input, src_c) };
            for k in 0..n {
                i.scratch[k][c] = if src.is_null() { 0.0 } else { unsafe { *src.add(f + k) } };
            }
        }
        let in_peak = meter::block_peak(&i.scratch[..n]);
        match i.engine.as_mut() {
            Some(e) => e.process(&mut i.scratch[..n], channels),
            None => i.scratch[..n].iter_mut().for_each(|x| *x = [0.0; 2]),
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
            if let Some(e) = i.engine.as_ref() {
                let gr = e.reduction();
                m.peak_max(meter::GR_A, gr[0]);
                m.peak_max(meter::GR_B, gr[1]);
            }
        }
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
        i.refresh();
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
        &ui::gui::GUI_EXT as *const _ as *const c_void
    } else if id == CLAP_EXT_TIMER_SUPPORT {
        &ui::gui::TIMER_EXT as *const _ as *const c_void
    } else {
        ptr::null()
    }
}

unsafe extern "C" fn p_on_main_thread(_plugin: *const clap_plugin) {}

// ---- audio ports ----------------------------------------------------------------------------------------------------

static AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(ap_count), get: Some(ap_get) };

unsafe extern "C" fn ap_count(_plugin: *const clap_plugin, _is_input: bool) -> u32 {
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

unsafe extern "C" fn pr_count(plugin: *const clap_plugin) -> u32 {
    unsafe { inst(plugin) }.count() as u32
}

fn copy_name(dst: &mut [c_char], text: &str) {
    let cap = dst.len() - 1;
    for (d, s) in dst.iter_mut().zip(text.bytes().take(cap)) {
        *d = s as c_char;
    }
}

unsafe extern "C" fn pr_get_info(plugin: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    let i = unsafe { inst(plugin) };
    let idx = index as usize;
    if idx >= i.count() || info.is_null() {
        return false;
    }
    let def = &i.kind.params()[idx];
    let mut flags = CLAP_PARAM_IS_AUTOMATABLE;
    if def.stepped {
        flags |= CLAP_PARAM_IS_STEPPED;
    }
    if !def.choices.is_empty() {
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
    copy_name(&mut out.name, def.key);
    copy_name(&mut out.module, "");
    unsafe { *info = out };
    true
}

unsafe extern "C" fn pr_get_value(plugin: *const clap_plugin, id: u32, out: *mut f64) -> bool {
    let i = unsafe { inst(plugin) };
    let idx = id as usize;
    if idx >= i.count() || out.is_null() {
        return false;
    }
    unsafe { *out = i.value(idx) };
    true
}

/// The text of a value: the choice's key for a choice, else the number and the unit
/// The names of a stepped parameter's values (what the host shows instead of a number): the choices, the SSL's ratio,
/// attack and release marks, the Pultec's frequency selectors, and on/off for the switches. None for a continuous one.
pub fn stepped_names(kind: Kind, idx: usize) -> Option<&'static [&'static str]> {
    use ui::specs::{ATTACKS, PULTEC_ATTEN, PULTEC_HIGH, PULTEC_LOW, RATIOS, RELEASES};
    let def = &kind.params()[idx];
    if !def.choices.is_empty() {
        return Some(def.choices);
    }
    if !def.stepped {
        return None;
    }
    match (kind, idx) {
        (Kind::Ssl, 1) => Some(RATIOS),
        (Kind::Ssl, 2) => Some(ATTACKS),
        (Kind::Ssl, 3) => Some(RELEASES),
        (Kind::Pultec, 0) => Some(PULTEC_LOW),
        (Kind::Pultec, 3) => Some(PULTEC_HIGH),
        (Kind::Pultec, 6) => Some(PULTEC_ATTEN),
        _ if def.min == 0.0 && def.max == 1.0 => Some(&["off", "on"]),
        _ => None,
    }
}

pub fn value_text(kind: Kind, idx: usize, value: f64) -> String {
    let def = &kind.params()[idx];
    if let Some(names) = stepped_names(kind, idx) {
        let k = (value.round().max(0.0) as usize).min(names.len() - 1);
        return names[k].to_string();
    }
    if def.stepped {
        format!("{}", value.round())
    } else if def.unit.is_empty() {
        format!("{value:.2}")
    } else {
        format!("{value:.2} {}", def.unit)
    }
}

unsafe extern "C" fn pr_value_to_text(
    plugin: *const clap_plugin,
    id: u32,
    value: f64,
    buffer: *mut c_char,
    capacity: u32,
) -> bool {
    let i = unsafe { inst(plugin) };
    let idx = id as usize;
    if idx >= i.count() || buffer.is_null() || capacity == 0 {
        return false;
    }
    let text = value_text(i.kind, idx, value);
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
    plugin: *const clap_plugin,
    id: u32,
    text: *const c_char,
    out: *mut f64,
) -> bool {
    let i = unsafe { inst(plugin) };
    let idx = id as usize;
    if idx >= i.count() || text.is_null() || out.is_null() {
        return false;
    }
    let Ok(s) = unsafe { CStr::from_ptr(text) }.to_str() else { return false };
    let def = &i.kind.params()[idx];
    let named = stepped_names(i.kind, idx).and_then(|names| names.iter().position(|c| c.eq_ignore_ascii_case(s.trim())));
    let v = if let Some(k) = named {
        Some(k as f64)
    } else {
        s.trim().trim_end_matches(def.unit).trim().parse::<f64>().ok()
    };
    match v {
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
        ui::gui::emit_pending(i, out);
    }
}

// ---- state ----------------------------------------------------------------------------------------------------------

const STATE_MAGIC: &[u8; 4] = b"LMCM";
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

/// Format: "LMCM", version (u32 LE), count (u32 LE), then the values as f64 LE
unsafe extern "C" fn st_save(plugin: *const clap_plugin, stream: *const clap_ostream) -> bool {
    if stream.is_null() {
        return false;
    }
    let i = unsafe { inst(plugin) };
    let n = i.count();
    let mut bytes = Vec::with_capacity(12 + 8 * n);
    bytes.extend_from_slice(STATE_MAGIC);
    bytes.extend_from_slice(&STATE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(n as u32).to_le_bytes());
    for v in i.snapshot().iter().take(n) {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    write_all(stream, &bytes)
}

unsafe extern "C" fn st_load(plugin: *const clap_plugin, stream: *const clap_istream) -> bool {
    if stream.is_null() {
        return false;
    }
    let i = unsafe { inst(plugin) };
    let n = i.count();
    let mut head = [0u8; 12];
    if !read_all(stream, &mut head) || &head[0..4] != STATE_MAGIC {
        return false;
    }
    let version = u32::from_le_bytes(head[4..8].try_into().unwrap());
    let count = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    if version != STATE_VERSION || count > n {
        return false;
    }
    let mut body = vec![0u8; 8 * count];
    if !read_all(stream, &mut body) {
        return false;
    }
    let defaults = i.kind.defaults();
    for id in 0..n {
        let v = if id < count {
            f64::from_le_bytes(body[8 * id..8 * id + 8].try_into().unwrap())
        } else {
            defaults[id]
        };
        // a NaN from a damaged state is replaced by the default; out-of-range values are clamped
        i.set_value(id, if v.is_finite() { v } else { defaults[id] });
    }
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
    catalogue().len() as u32
}

unsafe extern "C" fn fa_descriptor(_factory: *const clap_plugin_factory, index: u32) -> *const clap_plugin_descriptor {
    match catalogue().get(index as usize) {
        Some(e) => e.desc,
        None => ptr::null(),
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
    let Some(entry) = catalogue().into_iter().find(|e| e.id == id) else { return ptr::null() };
    let defaults = entry.kind.defaults();
    let values: Box<[AtomicU64]> = defaults.iter().map(|v| AtomicU64::new(v.to_bits())).collect();
    let instance = Box::new(Instance {
        plugin: clap_plugin {
            desc: entry.desc,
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
        kind: entry.kind,
        mono: entry.mono,
        host,
        gui: None,
        values,
        dirty: AtomicBool::new(true),
        meters: meter::Shared::new(),
        engine: None,
        scratch: Vec::new(),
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

#[cfg(test)]
mod text_tests {
    use super::*;

    #[test]
    fn stepped_parameters_show_names_and_parse_them_back() {
        assert_eq!(value_text(Kind::Ssl, 1, 2.0), "10:1");
        assert_eq!(value_text(Kind::Ssl, 3, 4.0), "AUTO");
        assert_eq!(value_text(Kind::Ssl, 6, 1.0), "on");
        assert_eq!(value_text(Kind::Pultec, 0, 3.0), "100 Hz");
        assert_eq!(value_text(Kind::Pultec, 3, 6.0), "16 kHz");
        assert_eq!(value_text(Kind::Limiter, 5, 1.0), "fet");
        assert_eq!(value_text(Kind::Limiter, 3, 0.0), "off");
        assert_eq!(value_text(Kind::Maximizer, 11, 2.0), "lookahead");
        // a continuous one stays a number
        assert_eq!(value_text(Kind::Limiter, 1, -1.0), "-1.00 dB");
        // every stepped parameter has a name for each of its values, and the names are unique
        for kind in [Kind::Ssl, Kind::Pultec, Kind::Limiter, Kind::Maximizer, Kind::Master] {
            for (idx, def) in kind.params().iter().enumerate() {
                if !def.stepped {
                    assert!(stepped_names(kind, idx).is_none(), "{kind:?} {idx}");
                    continue;
                }
                let names = stepped_names(kind, idx).unwrap_or_else(|| panic!("{kind:?} {idx} has no names"));
                assert_eq!(names.len(), (def.max - def.min) as usize + 1, "{kind:?} {idx}");
                for (k, n) in names.iter().enumerate() {
                    assert_eq!(value_text(kind, idx, def.min + k as f64), *n);
                    assert_eq!(names.iter().filter(|m| *m == n).count(), 1, "{kind:?} {idx} {n}");
                }
            }
        }
    }
}
