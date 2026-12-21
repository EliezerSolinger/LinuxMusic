//! Checks the CLAP plugins against the DSP: the entry, the two plugins, the parameters, the audio path (stereo and
//! mono against `ChannelStrip` run directly with the same settings), and the state round trip.

use core::ffi::{c_char, c_void, CStr};
use std::ptr;

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::{clap_event_header, clap_event_param_value, clap_input_events, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE};
use clap_sys::ext::params::clap_plugin_params;
use clap_sys::ext::state::clap_plugin_state;
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::plugin::clap_plugin;
use clap_sys::process::clap_process;
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::ext::params::CLAP_EXT_PARAMS;
use clap_sys::ext::state::CLAP_EXT_STATE;

use lm_clap_strip::clap_entry;
use lm_clap_strip::params::{self, id, PARAM_COUNT};
use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings};
use lm_dsp::dynamics::{CompressorModel, CompressorSpeed, GateMode};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::ssl_eq::Series;
use lm_dsp::tolerance::ChannelTolerance;

const RATE: f64 = 48000.0;
const BLOCK: usize = 512;
const BLOCKS: usize = 40;

struct Events(Vec<clap_event_param_value>);

unsafe extern "C" fn ev_size(list: *const clap_input_events) -> u32 {
    let events = unsafe { &*((*list).ctx as *const Events) };
    events.0.len() as u32
}

unsafe extern "C" fn ev_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
    let events = unsafe { &*((*list).ctx as *const Events) };
    &events.0[index as usize].header as *const clap_event_header
}

fn set_param(events: &mut Events, param: usize, value: f64, time: u32) {
    events.0.push(clap_event_param_value {
        header: clap_event_header {
            size: core::mem::size_of::<clap_event_param_value>() as u32,
            time,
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

/// The settings used for the audio check, as parameter values (a bit of everything)
fn check_values() -> Vec<(usize, f64)> {
    vec![
        (id::GAIN, 0.35),
        (id::DRIVE, 4.0),
        (id::HIGH_PASS, 80.0),
        (id::HIGH_PASS_IN, 1.0),
        (id::LOW_PASS, 12000.0),
        (id::LOW_PASS_IN, 1.0),
        (id::MONO_BASS, 30.0),
        (id::PRE_EQ, 1.0),
        (id::COMP_AMOUNT, 0.5),
        (id::COMP_RATIO, 0.5),
        (id::COMP_RELEASE, 0.4),
        (id::GATE_THRESHOLD, -25.0),
        (id::GATE_RANGE, 10.0),
        (id::HMF_GAIN, 6.0),
        (id::HMF_FREQUENCY, 2000.0),
        (id::LF_GAIN, -4.0),
        (id::LF_BELL, 1.0),
        (id::EQ_SERIES, 0.0),
    ]
}

/// The DSP settings the same values mean, written out by hand (not through the plugin's own mapping)
fn reference_settings() -> StripSettings {
    let mut s = StripSettings::default();
    s.gain = 0.35;
    s.drive = GainModel::Tube12AX7;
    s.high_pass = 80.0;
    s.high_pass_in = true;
    s.low_pass = 12000.0;
    s.low_pass_in = true;
    s.mono_bass = 30.0;
    s.pre_eq = true;
    s.compressor.model = CompressorModel::Ssl;
    s.compressor.amount = 0.5;
    s.compressor.ratio = 0.5;
    s.compressor.release = 0.4;
    s.compressor.speed = CompressorSpeed::Norm;
    s.gate.threshold = -25.0;
    s.gate.range = 10.0;
    s.gate.mode = GateMode::Std;
    s.eq.hmf = (6.0, 2000.0, 1.0, false);
    s.eq.lf = (-4.0, 100.0, true);
    s.eq.series = Series::G;
    s
}

fn sine_block(start: usize, amp: f32) -> Vec<f32> {
    (0..BLOCK)
        .map(|k| amp * (core::f64::consts::TAU * 1000.0 * (start + k) as f64 / RATE).sin() as f32)
        .collect()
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

/// Runs the plugin over the sine (in blocks), with the check values sent at the first block. Returns the output
/// channels (left, right; for mono, the one output twice) and the input
fn run_plugin(mono: bool) -> (Vec<f32>, Vec<f32>) {
    let plugin = create(if mono { c"lm.channel-strip.mono" } else { c"lm.channel-strip.stereo" });
    unsafe {
        assert!(((*plugin).init.unwrap())(plugin));
        assert!(((*plugin).activate.unwrap())(plugin, RATE, 1, BLOCK as u32));
        assert!(((*plugin).start_processing.unwrap())(plugin));
    }
    let mut out_l = Vec::new();
    let mut out_r = Vec::new();
    for b in 0..BLOCKS {
        let input = sine_block(b * BLOCK, 0.3);
        let mut events = Events(Vec::new());
        if b == 0 {
            for (p, v) in check_values() {
                set_param(&mut events, p, v, 0);
            }
        }
        let list = clap_input_events {
            ctx: &mut events as *mut Events as *mut c_void,
            size: Some(ev_size),
            get: Some(ev_get),
        };
        let mut l = input.clone();
        let mut r = input.clone();
        let in_chans = if mono { [l.as_mut_ptr()].to_vec() } else { [l.as_mut_ptr(), r.as_mut_ptr()].to_vec() };
        let in_buf = clap_audio_buffer {
            data32: in_chans.as_ptr() as *mut *mut f32,
            data64: ptr::null_mut(),
            channel_count: in_chans.len() as u32,
            latency: 0,
            constant_mask: 0,
        };
        let mut ol = vec![0.0f32; BLOCK];
        let mut or = vec![0.0f32; BLOCK];
        let out_chans = if mono { [ol.as_mut_ptr()].to_vec() } else { [ol.as_mut_ptr(), or.as_mut_ptr()].to_vec() };
        let mut out_buf = clap_audio_buffer {
            data32: out_chans.as_ptr() as *mut *mut f32,
            data64: ptr::null_mut(),
            channel_count: out_chans.len() as u32,
            latency: 0,
            constant_mask: 0,
        };
        let process = clap_process {
            steady_time: (b * BLOCK) as i64,
            frames_count: BLOCK as u32,
            transport: ptr::null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &list,
            out_events: ptr::null(),
        };
        let status = unsafe { ((*plugin).process.unwrap())(plugin, &process) };
        assert_eq!(status, clap_sys::process::CLAP_PROCESS_CONTINUE);
        out_l.extend_from_slice(&ol);
        out_r.extend_from_slice(if mono { &ol } else { &or });
    }
    unsafe {
        ((*plugin).stop_processing.unwrap())(plugin);
        ((*plugin).deactivate.unwrap())(plugin);
        ((*plugin).destroy.unwrap())(plugin);
    }
    (out_l, out_r)
}

/// The DSP run directly, in the same blocks, with the same settings
fn run_reference() -> (Vec<f32>, Vec<f32>) {
    let mut strip = ChannelStrip::new(RATE as f32);
    let settings = reference_settings();
    let mut out = Vec::new();
    let mut out_r = Vec::new();
    for b in 0..BLOCKS {
        let mut frames: Vec<[f32; 2]> = sine_block(b * BLOCK, 0.3).into_iter().map(|x| [x, x]).collect();
        let had = frames.iter().any(|f| f[0] != 0.0);
        strip.process(&mut frames, &settings, had, &ChannelTolerance::NONE, InsertPoint::PostEq, None);
        out.extend(frames.iter().map(|f| f[0]));
        out_r.extend(frames.iter().map(|f| f[1]));
    }
    (out, out_r)
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn rms(a: &[f32]) -> f32 {
    (a.iter().map(|x| x * x).sum::<f32>() / a.len() as f32).sqrt()
}

#[test]
fn entry_lists_two_plugins() {
    unsafe {
        assert!(((clap_entry).init.unwrap())(ptr::null()));
    }
    let f = factory();
    unsafe {
        assert_eq!(((*f).get_plugin_count.unwrap())(f), 2);
        let ids: Vec<String> = (0..2)
            .map(|i| {
                let d = ((*f).get_plugin_descriptor.unwrap())(f, i);
                CStr::from_ptr((*d).id).to_string_lossy().into_owned()
            })
            .collect();
        assert_eq!(ids, ["lm.channel-strip.stereo", "lm.channel-strip.mono"]);
    }
}

#[test]
fn parameters_cover_the_whole_strip() {
    let p = create(c"lm.channel-strip.stereo");
    unsafe {
        let ext = ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        assert!(!ext.is_null());
        let count = ((*ext).count.unwrap())(p);
        assert_eq!(count as usize, PARAM_COUNT);
        let mut names = Vec::new();
        for i in 0..count {
            let mut info = core::mem::MaybeUninit::uninit();
            assert!(((*ext).get_info.unwrap())(p, i, info.as_mut_ptr()));
            let info = info.assume_init();
            assert!(info.min_value <= info.default_value && info.default_value <= info.max_value, "param {i}");
            names.push(CStr::from_ptr(info.name.as_ptr()).to_string_lossy().into_owned());
        }
        assert_eq!(names.len(), PARAM_COUNT);
        // every drive model has its text
        let mut buf = [0 as c_char; 64];
        for m in 0..9 {
            assert!(((*ext).value_to_text.unwrap())(p, id::DRIVE as u32, m as f64, buf.as_mut_ptr(), 64));
            assert!(!CStr::from_ptr(buf.as_ptr()).to_string_lossy().is_empty());
        }
        ((*p).destroy.unwrap())(p);
    }
    // the defaults are the DSP's own defaults
    assert_eq!(params::settings(&params::defaults()), StripSettings::default());
}

#[test]
fn stereo_matches_the_dsp_and_is_finite() {
    let (l, r) = run_plugin(false);
    let (reference, reference_r) = run_reference();
    println!("dsp own L/R asymmetry: {:e}", max_diff(&reference, &reference_r));
    assert!(l.iter().all(|x| x.is_finite()));
    assert!(rms(&l) > 0.01, "silent output: {}", rms(&l));
    let d_l = max_diff(&l, &reference);
    let d_r = max_diff(&r, &reference_r);
    println!("stereo: rms {:.5}, max diff L {d_l:e}, R {d_r:e}", rms(&l));
    assert!(d_l < 1e-6 && d_r < 1e-6, "{d_l} {d_r}");
}

#[test]
fn mono_matches_the_dsp_and_is_finite() {
    let (m, _) = run_plugin(true);
    let (reference, _) = run_reference();
    assert!(m.iter().all(|x| x.is_finite()));
    assert!(rms(&m) > 0.01);
    let d = max_diff(&m, &reference);
    println!("mono: rms {:.5}, max diff {d:e}", rms(&m));
    assert!(d < 1e-6, "{d}");
}

#[test]
fn state_round_trip() {
    struct Buf(Vec<u8>, usize);
    unsafe extern "C" fn w(s: *const clap_ostream, data: *const c_void, n: u64) -> i64 {
        unsafe {
            let b = &mut *((*s).ctx as *mut Vec<u8>);
            b.extend_from_slice(core::slice::from_raw_parts(data as *const u8, n as usize));
        }
        n as i64
    }
    unsafe extern "C" fn r(s: *const clap_istream, data: *mut c_void, n: u64) -> i64 {
        unsafe {
            let st = &mut *((*s).ctx as *mut Buf);
            let k = (n as usize).min(st.0.len() - st.1);
            core::ptr::copy_nonoverlapping(st.0[st.1..].as_ptr(), data as *mut u8, k);
            st.1 += k;
            k as i64
        }
    }
    let p = create(c"lm.channel-strip.stereo");
    unsafe {
        assert!(((*p).init.unwrap())(p));
        let mut events = Events(Vec::new());
        set_param(&mut events, id::HMF_GAIN, 7.5, 0);
        set_param(&mut events, id::DRIVE, 6.0, 0);
        let list = clap_input_events { ctx: &mut events as *mut Events as *mut c_void, size: Some(ev_size), get: Some(ev_get) };
        let ext = ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        ((*ext).flush.unwrap())(p, &list, ptr::null());
        let mut value = 0.0;
        assert!(((*ext).get_value.unwrap())(p, id::HMF_GAIN as u32, &mut value));
        assert_eq!(value, 7.5);

        let st = &*(((*p).get_extension.unwrap())(p, CLAP_EXT_STATE.as_ptr()) as *const clap_plugin_state);
        let mut saved: Vec<u8> = Vec::new();
        let os = clap_ostream { ctx: &mut saved as *mut Vec<u8> as *mut c_void, write: Some(w) };
        assert!(st.save.unwrap()(p, &os));
        ((*p).destroy.unwrap())(p);

        // a new instance loads it
        let q = create(c"lm.channel-strip.stereo");
        assert!(((*q).init.unwrap())(q));
        let mut input = Buf(saved, 0);
        let is = clap_istream { ctx: &mut input as *mut Buf as *mut c_void, read: Some(r) };
        let st2 = &*(((*q).get_extension.unwrap())(q, CLAP_EXT_STATE.as_ptr()) as *const clap_plugin_state);
        assert!(st2.load.unwrap()(q, &is));
        let ext2 = ((*q).get_extension.unwrap())(q, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        let mut v2 = 0.0;
        assert!(((*ext2).get_value.unwrap())(q, id::HMF_GAIN as u32, &mut v2));
        assert_eq!(v2, 7.5);
        let mut d2 = 0.0;
        assert!(((*ext2).get_value.unwrap())(q, id::DRIVE as u32, &mut d2));
        assert_eq!(d2, 6.0);
        ((*q).destroy.unwrap())(q);
    }
}
