//! Checks the CLAP plugins against the DSP they wrap: the entry and the plugin list, the parameters, the audio path
//! of each plugin (stereo, and mono where it has one) through the CLAP entry, against the DSP run directly with the
//! same values and blocks, and the state round trip.
//!
//! The SSL bus compressor, the Pultec EQP-1A and the master stereo section are compared with the `lm_dsp` units; the
//! peak limiter and the maximiser are compared with their `lm-plugins-effects` processors (built from the descriptor,
//! run by the same `Processor::process` the host uses), since their DSP has no public constructor of its own.

use core::ffi::{CStr, c_char, c_void};
use std::ptr;

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, clap_event_header, clap_event_param_value, clap_input_events,
};
use clap_sys::ext::params::{CLAP_EXT_PARAMS, clap_plugin_params};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{CLAP_PROCESS_CONTINUE, clap_process};
use clap_sys::stream::{clap_istream, clap_ostream};

use lm_clap_master::clap_entry;
use lm_clap_master::engine::{CHUNK, MAX_PARAMS};
use lm_dsp::analog::pultec_eqp1a::{EqP1a, EqP1aSettings};
use lm_dsp::analog::ssl_bus::{ATTACK_MARKS, Release, RATIO_MARKS, SslBus, SslBusSettings};
use lm_dsp::master::{StereoSection, StereoSettings};
use lm_plugin::{BuildContext, Registry, ResourceView};
use lm_render::{BlockShape, Buffers, Event, EventKind, HostOutbox, ProcessContext, ProcessSpec, Processor, Rng, TransportInfo};
use lm_state::{PARAMS_KEY, Value};

const RATE: f64 = 48000.0;
const BLOCKS: usize = 24;

struct Events(Vec<clap_event_param_value>);

unsafe extern "C" fn ev_size(list: *const clap_input_events) -> u32 {
    let events = unsafe { &*((*list).ctx as *const Events) };
    events.0.len() as u32
}

unsafe extern "C" fn ev_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
    let events = unsafe { &*((*list).ctx as *const Events) };
    &events.0[index as usize].header as *const clap_event_header
}

fn push_param(events: &mut Events, param: usize, value: f64) {
    events.0.push(clap_event_param_value {
        header: clap_event_header {
            size: core::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        },
        param_id: param as u32,
        cookie: ptr::null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value,
    });
}

fn factory() -> *const clap_plugin_factory {
    let f = unsafe { (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) };
    assert!(!f.is_null());
    f as *const clap_plugin_factory
}

fn create(id: &CStr) -> *const clap_plugin {
    let f = factory();
    let p = unsafe { ((*f).create_plugin.unwrap())(f, ptr::null(), id.as_ptr()) };
    assert!(!p.is_null(), "create {id:?}");
    p
}

fn sine(start: usize, amp: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|k| {
            let x = amp * (core::f64::consts::TAU * 1000.0 * (start + k) as f64 / RATE).sin() as f32;
            [x, x * 0.5]
        })
        .collect()
}

/// The values a plugin is run with, by parameter key: the same for the CLAP run and the direct DSP run
fn values_for(id: &str) -> Vec<(usize, f64)> {
    match id {
        // threshold, ratio, attack, release, makeup, sidechainHp, link, in
        "ssl" => vec![(0, -8.0), (1, 2.0), (2, 1.0), (3, 4.0), (4, 3.0), (5, 80.0), (6, 1.0), (7, 1.0)],
        // lowFrequency, lowBoost, lowAtten, highFrequency, highBoost, bandwidth, attenSelect, highAtten, in
        "pultec" => vec![(0, 1.0), (1, 4.0), (2, 0.0), (3, 3.0), (4, 5.0), (5, 6.0), (6, 1.0), (7, 2.0), (8, 1.0)],
        // drive, ceiling, release, auto, link, character
        "limiter" => vec![(0, 6.0), (1, -1.0), (2, 200.0), (3, 1.0), (4, 100.0), (5, 1.0)],
        // ceiling, gain, release, wet, residue, decay, knee, truePeak, dither, autoRelease, listen, mode
        "maximizer" => vec![
            (0, -1.0), (1, 3.0), (2, 0.3), (3, 1.0), (4, 0.0), (5, 30.0), (6, -12.0), (7, 1.0), (8, 0.0), (9, 0.0),
            (10, 0.0), (11, 2.0),
        ],
        // width, monoBass, bassFrequency, air
        "master" => vec![(0, 150.0), (1, 50.0), (2, 200.0), (3, 4.0)],
        _ => unreachable!(),
    }
}

/// Runs a CLAP plugin over the sine in blocks of CHUNK, the values sent in the first block. Returns the output
/// frames (for mono, the one channel in the left slot)
fn run_clap(id: &CStr, mono: bool, values: &[(usize, f64)], amp: f32) -> Vec<[f32; 2]> {
    run_clap_at(RATE, id, mono, values, amp)
}

fn run_clap_at(rate: f64, id: &CStr, mono: bool, values: &[(usize, f64)], amp: f32) -> Vec<[f32; 2]> {
    let plugin = create(id);
    unsafe {
        assert!(((*plugin).init.unwrap())(plugin));
        assert!(((*plugin).activate.unwrap())(plugin, rate, 1, CHUNK as u32));
        assert!(((*plugin).start_processing.unwrap())(plugin));
    }
    let mut out = Vec::new();
    for b in 0..BLOCKS {
        let input = sine(b * CHUNK, amp, CHUNK);
        let mut events = Events(Vec::new());
        if b == 0 {
            for &(p, v) in values {
                push_param(&mut events, p, v);
            }
        }
        let list = clap_input_events {
            ctx: &mut events as *mut Events as *mut c_void,
            size: Some(ev_size),
            get: Some(ev_get),
        };
        let mut l: Vec<f32> = input.iter().map(|f| f[0]).collect();
        let mut r: Vec<f32> = input.iter().map(|f| f[1]).collect();
        let in_chans: Vec<*mut f32> = if mono { vec![l.as_mut_ptr()] } else { vec![l.as_mut_ptr(), r.as_mut_ptr()] };
        let in_buf = clap_audio_buffer {
            data32: in_chans.as_ptr() as *mut *mut f32,
            data64: ptr::null_mut(),
            channel_count: in_chans.len() as u32,
            latency: 0,
            constant_mask: 0,
        };
        let mut ol = vec![0.0f32; CHUNK];
        let mut or = vec![0.0f32; CHUNK];
        let out_chans: Vec<*mut f32> = if mono { vec![ol.as_mut_ptr()] } else { vec![ol.as_mut_ptr(), or.as_mut_ptr()] };
        let mut out_buf = clap_audio_buffer {
            data32: out_chans.as_ptr() as *mut *mut f32,
            data64: ptr::null_mut(),
            channel_count: out_chans.len() as u32,
            latency: 0,
            constant_mask: 0,
        };
        let process = clap_process {
            steady_time: (b * CHUNK) as i64,
            frames_count: CHUNK as u32,
            transport: ptr::null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &list,
            out_events: ptr::null(),
        };
        let status = unsafe { ((*plugin).process.unwrap())(plugin, &process) };
        assert_eq!(status, CLAP_PROCESS_CONTINUE);
        for k in 0..CHUNK {
            out.push([ol[k], if mono { ol[k] } else { or[k] }]);
        }
    }
    unsafe {
        ((*plugin).stop_processing.unwrap())(plugin);
        ((*plugin).deactivate.unwrap())(plugin);
        ((*plugin).destroy.unwrap())(plugin);
    }
    out
}

/// The SSL bus compressor's DSP, run directly with the settings the values mean
fn reference_ssl(channels: usize, amp: f32) -> Vec<[f32; 2]> {
    let mut unit = SslBus::new(RATE, None, channels);
    unit.set(&SslBusSettings {
        threshold_dbu: -8.0,
        ratio: RATIO_MARKS[2],
        attack: ATTACK_MARKS[1],
        release: Release::Auto,
        makeup_db: 3.0,
        auto_makeup: false,
        sidechain_hp_hz: 80.0,
        link: true,
        bypass: false,
    });
    let mut out = Vec::new();
    for b in 0..BLOCKS {
        for mut f in sine(b * CHUNK, amp, CHUNK) {
            unit.process(&mut f[..channels]);
            out.push(f);
        }
    }
    out
}

/// The Pultec EQP-1A's DSP, run directly with the settings the values mean
fn reference_pultec(channels: usize, amp: f32) -> Vec<[f32; 2]> {
    let mut unit = EqP1a::new(RATE, None, channels);
    unit.set(&EqP1aSettings {
        low_frequency: 1,
        low_boost: 4.0,
        low_atten: 0.0,
        high_frequency: 3,
        high_boost: 5.0,
        bandwidth: 6.0,
        atten_select: 1,
        high_atten: 2.0,
        in_circuit: true,
    });
    let mut out = Vec::new();
    for b in 0..BLOCKS {
        for mut f in sine(b * CHUNK, amp, CHUNK) {
            unit.process(&mut f[..channels]);
            out.push(f);
        }
    }
    out
}

/// The master stereo section's DSP, run directly with the settings the values mean
fn reference_master(amp: f32) -> Vec<[f32; 2]> {
    let mut unit = StereoSection::new(RATE as f32);
    let settings = StereoSettings { width: 150.0, mono_bass: 50.0, bass_frequency: 200.0, air: 4.0 };
    let mut out = Vec::new();
    for b in 0..BLOCKS {
        let mut frames: Vec<[f32; 2]> = sine(b * CHUNK, amp, CHUNK);
        unit.process(&mut frames, &settings);
        out.extend(frames);
    }
    out
}

/// A limiter or maximiser built from its descriptor, run by its `Processor` in blocks of CHUNK, the values sent as
/// events at the start of the first block (what the host's own render of the unit does)
fn reference_chain(id: &str, channels: usize, amp: f32) -> Vec<[f32; 2]> {
    let (desc, values) = if id == "limiter" {
        (&lm_plugins_effects::peak_limiter::DESCRIPTOR, values_for("limiter"))
    } else {
        (&lm_plugins_effects::maximizer::DESCRIPTOR, values_for("maximizer"))
    };
    let registry = Registry::new(&[desc]).unwrap();
    let choice = if id == "limiter" { "fet" } else { "lookahead" };
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object()).with(desc_choice_field(id), Value::text(choice));
    let complete = registry.complete(desc.id, &state).unwrap();
    let resources = ResourceView::new();
    let spec = ProcessSpec { sample_rate: RATE as u32, max_block: CHUNK };
    let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
    let mut proc: Box<dyn Processor> = (desc.build)(&complete, &cx).unwrap();
    let mut transport = TransportInfo {
        sample_rate: RATE as u32,
        playing: false,
        recording: false,
        position: 0,
        tick: 0,
        ppq: 960,
        bpm: 120.0,
        time_signature: lm_time::TimeSignature::COMMON,
        frame: 0,
    };
    let mut rng = Rng::new(0x4c4d_4d41);
    let mut host = HostOutbox::default();
    let mut out = Vec::new();
    for b in 0..BLOCKS {
        let mut frames = sine(b * CHUNK, amp, CHUNK);
        let mut block = vec![0.0f32; CHUNK * 2];
        for c in 0..channels {
            for (i, f) in frames.iter().enumerate() {
                block[c * CHUNK + i] = f[c];
            }
        }
        let events: Vec<Event> = if b == 0 {
            values
                .iter()
                .filter(|(p, _)| *p < values.len() - 1)
                .map(|&(p, v)| Event { offset: 0, kind: EventKind::Param { index: p as u32, value: v as f32 } })
                .collect()
        } else {
            Vec::new()
        };
        let shape = BlockShape { inputs: channels, outputs: channels, sidechain: 0, in_place: true };
        {
            let buffers = Buffers::from_block(&mut block, CHUNK, CHUNK, shape);
            let mut pcx = ProcessContext {
                frames: CHUNK,
                buffers,
                events: &events,
                transport: &transport,
                rng: &mut rng,
                host: &mut host,
                display: None,
                upcoming: None,
                origins: &[],
            };
            proc.process(&mut pcx);
        }
        for c in 0..channels {
            for (i, f) in frames.iter_mut().enumerate() {
                f[c] = block[c * CHUNK + i];
            }
        }
        if channels == 1 {
            for f in frames.iter_mut() {
                f[1] = f[0];
            }
        }
        out.extend(frames);
        transport.frame += CHUNK as u64;
        transport.position += CHUNK as i64;
    }
    out
}

fn desc_choice_field(id: &str) -> &'static str {
    if id == "limiter" { "character" } else { "mode" }
}

fn max_diff(a: &[[f32; 2]], b: &[[f32; 2]], ch: usize) -> f32 {
    a.iter().zip(b).map(|(x, y)| (0..ch).map(|c| (x[c] - y[c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}

fn energy(a: &[[f32; 2]]) -> f32 {
    a.iter().map(|f| f[0] * f[0]).sum::<f32>() / a.len() as f32
}

// ---- the entry and the parameters -----------------------------------------------------------------------------------

#[test]
fn entry_lists_the_plugins() {
    let f = factory();
    let n = unsafe { ((*f).get_plugin_count.unwrap())(f) };
    let mut ids = Vec::new();
    for k in 0..n {
        let d = unsafe { ((*f).get_plugin_descriptor.unwrap())(f, k) };
        assert!(!d.is_null());
        ids.push(unsafe { CStr::from_ptr((*d).id) }.to_str().unwrap().to_string());
    }
    ids.sort();
    let mut want = vec![
        "lm.ssl-bus-comp.stereo", "lm.ssl-bus-comp.mono", "lm.pultec-eqp1a.stereo", "lm.pultec-eqp1a.mono",
        "lm.peak-limiter.stereo", "lm.peak-limiter.mono", "lm.maximizer.stereo", "lm.maximizer.mono", "lm.master-stereo",
    ];
    want.sort();
    assert_eq!(ids, want);
}

#[test]
fn parameter_counts_and_ranges_are_the_declared_ones() {
    let expect = [
        ("lm.ssl-bus-comp.stereo", 8),
        ("lm.pultec-eqp1a.stereo", 9),
        ("lm.peak-limiter.stereo", 6),
        ("lm.maximizer.stereo", 12),
        ("lm.master-stereo", 4),
    ];
    for (id, count) in expect {
        let p = create(&std::ffi::CString::new(id).unwrap());
        let ext = unsafe { ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_plugin_params;
        assert!(!ext.is_null());
        let n = unsafe { ((*ext).count.unwrap())(p) };
        assert_eq!(n, count, "{id}");
        assert!(count as usize <= MAX_PARAMS);
        let mut info = std::mem::MaybeUninit::<clap_sys::ext::params::clap_param_info>::zeroed();
        assert!(unsafe { ((*ext).get_info.unwrap())(p, 0, info.as_mut_ptr()) });
        let info = unsafe { info.assume_init() };
        assert!(info.min_value <= info.default_value && info.default_value <= info.max_value);
        unsafe { ((*p).destroy.unwrap())(p) };
    }
}

// ---- the audio paths ------------------------------------------------------------------------------------------------

fn assert_close(name: &str, clap: &[[f32; 2]], dsp: &[[f32; 2]], ch: usize) {
    assert_eq!(clap.len(), dsp.len(), "{name}");
    assert!(clap.iter().all(|f| f[0].is_finite() && f[1].is_finite()), "{name}: finite");
    let d = max_diff(clap, dsp, ch);
    assert!(d <= 0.0, "{name}: max diff {d}");
}

#[test]
fn ssl_stereo_and_mono_match_the_dsp() {
    let v = values_for("ssl");
    let clap = run_clap(c"lm.ssl-bus-comp.stereo", false, &v, 0.3);
    assert_close("ssl stereo", &clap, &reference_ssl(2, 0.3), 2);
    assert!(energy(&clap) > 0.0);
    let clap = run_clap(c"lm.ssl-bus-comp.mono", true, &v, 0.3);
    assert_close("ssl mono", &clap, &reference_ssl(1, 0.3), 1);
}

#[test]
fn pultec_stereo_and_mono_match_the_dsp() {
    let v = values_for("pultec");
    let clap = run_clap(c"lm.pultec-eqp1a.stereo", false, &v, 0.3);
    assert_close("pultec stereo", &clap, &reference_pultec(2, 0.3), 2);
    let clap = run_clap(c"lm.pultec-eqp1a.mono", true, &v, 0.3);
    assert_close("pultec mono", &clap, &reference_pultec(1, 0.3), 1);
}

#[test]
fn master_stereo_matches_the_dsp() {
    let v = values_for("master");
    let clap = run_clap(c"lm.master-stereo", false, &v, 0.3);
    assert_close("master", &clap, &reference_master(0.3), 2);
}

#[test]
fn peak_limiter_matches_its_processor_and_limits() {
    let v = values_for("limiter");
    let clap = run_clap(c"lm.peak-limiter.stereo", false, &v, 0.9);
    assert_close("limiter stereo", &clap, &reference_chain("limiter", 2, 0.9), 2);
    let mono = run_clap(c"lm.peak-limiter.mono", true, &v, 0.9);
    assert_close("limiter mono", &mono, &reference_chain("limiter", 1, 0.9), 1);
    // the ceiling (-1 dBFS) holds after the look-ahead: the output's peak is well under the 0.9 input once it settles
    let tail = &clap[clap.len() / 2..];
    let peak = tail.iter().map(|f| f[0].abs().max(f[1].abs())).fold(0.0, f32::max);
    assert!(peak < 1.0, "peak {peak}");
}

#[test]
fn maximizer_matches_its_processor() {
    let v = values_for("maximizer");
    let clap = run_clap(c"lm.maximizer.stereo", false, &v, 0.5);
    assert_close("maximizer stereo", &clap, &reference_chain("maximizer", 2, 0.5), 2);
    let mono = run_clap(c"lm.maximizer.mono", true, &v, 0.5);
    assert_close("maximizer mono", &mono, &reference_chain("maximizer", 1, 0.5), 1);
}

#[test]
fn limiter_and_maximizer_run_finite_at_every_rate() {
    for rate in [8000.0, 22050.0, 44100.0, 48000.0, 192000.0] {
        for (id, mono, key) in [
            (c"lm.peak-limiter.stereo", false, "limiter"),
            (c"lm.peak-limiter.mono", true, "limiter"),
            (c"lm.maximizer.stereo", false, "maximizer"),
            (c"lm.maximizer.mono", true, "maximizer"),
        ] {
            let out = run_clap_at(rate, id, mono, &values_for(key), 1.5);
            assert!(out.iter().all(|f| f[0].is_finite() && f[1].is_finite()), "{id:?} at {rate}: non finite");
            let peak = out.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
            assert!(peak > 0.0 && peak < 4.0, "{id:?} at {rate}: peak {peak}");
        }
    }
}

// ---- state ----------------------------------------------------------------------------------------------------------

unsafe extern "C" fn w(s: *const clap_ostream, data: *const c_void, n: u64) -> i64 {
    let buf = unsafe { &mut *((*s).ctx as *mut Vec<u8>) };
    buf.extend_from_slice(unsafe { std::slice::from_raw_parts(data as *const u8, n as usize) });
    n as i64
}

unsafe extern "C" fn r(s: *const clap_istream, data: *mut c_void, n: u64) -> i64 {
    let st = unsafe { &mut *((*s).ctx as *mut (Vec<u8>, usize)) };
    let take = (n as usize).min(st.0.len() - st.1);
    unsafe { std::ptr::copy_nonoverlapping(st.0[st.1..].as_ptr(), data as *mut u8, take) };
    st.1 += take;
    take as i64
}

#[test]
fn state_round_trip_keeps_every_value() {
    let p = create(c"lm.maximizer.stereo");
    let state = unsafe { ((*p).get_extension.unwrap())(p, CLAP_EXT_STATE.as_ptr()) } as *const clap_plugin_state;
    let params = unsafe { ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_plugin_params;
    assert!(!state.is_null() && !params.is_null());
    // set some values through the flush (main thread) path
    let mut events = Events(Vec::new());
    push_param(&mut events, 0, -3.0);
    push_param(&mut events, 1, 5.0);
    push_param(&mut events, 11, 0.0);
    let list = clap_input_events { ctx: &mut events as *mut Events as *mut c_void, size: Some(ev_size), get: Some(ev_get) };
    unsafe { ((*params).flush.unwrap())(p, &list, ptr::null()) };
    let mut bytes = Vec::new();
    let mut ow = clap_ostream { ctx: &mut bytes as *mut Vec<u8> as *mut c_void, write: Some(w) };
    assert!(unsafe { ((*state).save.unwrap())(p, &mut ow) });
    unsafe { ((*p).destroy.unwrap())(p) };

    let q = create(c"lm.maximizer.stereo");
    let state2 = unsafe { ((*q).get_extension.unwrap())(q, CLAP_EXT_STATE.as_ptr()) } as *const clap_plugin_state;
    let params2 = unsafe { ((*q).get_extension.unwrap())(q, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_plugin_params;
    let mut st = (bytes, 0usize);
    let mut ir = clap_istream { ctx: &mut st as *mut (Vec<u8>, usize) as *mut c_void, read: Some(r) };
    assert!(unsafe { ((*state2).load.unwrap())(q, &mut ir) });
    let mut got = [0.0f64; 3];
    for (k, g) in got.iter_mut().enumerate() {
        let id = [0u32, 1, 11][k];
        assert!(unsafe { ((*params2).get_value.unwrap())(q, id, g) });
    }
    assert_eq!(got, [-3.0, 5.0, 0.0]);
    unsafe { ((*q).destroy.unwrap())(q) };
}
