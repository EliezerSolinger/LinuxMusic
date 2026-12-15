//! Safe binding to libopus, the system's library found by pkg-config: the encoder and decoder of the audio streaming
//! (`lm-netaudio`), in the restricted low-delay mode, with in-band FEC and packet-loss concealment.
//!
//! Only `f32` PCM is used (the engine's sample type). Frame sizes are Opus' own: 2.5, 5, 10, 20 ms at the stream's rate
//! (120, 240, 480, 960 frames at 48 kHz); other sizes are refused with `opus.bad_frame` before reaching the library.
//!
//! # Safety sheet (ficha, interfaces.md I-17)
//!
//! | Question | Answer |
//! |---|---|
//! | Who owns each handle? | `OpusEncoder*`: one [`Encoder`], freed by `opus_encoder_destroy` in `Drop`. `OpusDecoder*`: one [`Decoder`], freed by `opus_decoder_destroy`. Nothing else holds a C pointer. |
//! | Which thread may call each function? | Both are `Send` (plain heap state, no thread affinity, no global mutable state in libopus) and not `Sync`; every call takes `&mut self`, so two threads never use one state at once. |
//! | Allocates, locks, does I/O? | `new` allocates. `encode`, `decode` and `decode_lost` do not allocate, lock or do I/O (libopus works in the state it was made with and on the caller's buffers; the stack use is bounded). `Drop` frees: not on an audio thread. The streaming runs them on its network threads anyway. |
//! | Creates threads? | No. |
//! | Calls back into our code? | No. |
//! | Tests | `tests/roundtrip.rs`: the signal survives (SNR), loss concealment, FEC recovery, bad arguments refused. |

use lm_base::{Error, Result};
use std::ffi::{CStr, c_char, c_int};
use std::fmt;
use std::ptr::NonNull;

mod ffi {
    use super::{c_char, c_int};

    #[repr(C)]
    pub struct OpusEncoder {
        _private: [u8; 0],
    }
    #[repr(C)]
    pub struct OpusDecoder {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        pub fn opus_encoder_create(fs: i32, channels: c_int, application: c_int, error: *mut c_int)
        -> *mut OpusEncoder;
        pub fn opus_encoder_destroy(st: *mut OpusEncoder);
        pub fn opus_encoder_ctl(st: *mut OpusEncoder, request: c_int, ...) -> c_int;
        pub fn opus_encode_float(
            st: *mut OpusEncoder,
            pcm: *const f32,
            frame_size: c_int,
            data: *mut u8,
            max_data_bytes: i32,
        ) -> i32;
        pub fn opus_decoder_create(fs: i32, channels: c_int, error: *mut c_int) -> *mut OpusDecoder;
        pub fn opus_decoder_destroy(st: *mut OpusDecoder);
        pub fn opus_decode_float(
            st: *mut OpusDecoder,
            data: *const u8,
            len: i32,
            pcm: *mut f32,
            frame_size: c_int,
            decode_fec: c_int,
        ) -> c_int;
        pub safe fn opus_strerror(error: c_int) -> *const c_char;
        pub safe fn opus_get_version_string() -> *const c_char;
    }
}

const OPUS_APPLICATION_AUDIO: c_int = 2049;
const OPUS_APPLICATION_RESTRICTED_LOWDELAY: c_int = 2051;
const OPUS_SET_BITRATE: c_int = 4002;
const OPUS_SET_COMPLEXITY: c_int = 4010;
const OPUS_SET_VBR: c_int = 4006;
const OPUS_SET_INBAND_FEC: c_int = 4012;
const OPUS_SET_PACKET_LOSS_PERC: c_int = 4014;
const OPUS_GET_LOOKAHEAD: c_int = 4027;

/// The largest packet the encoder may write (libopus' own recommendation for any frame)
pub const MAX_PACKET: usize = 1276;

/// The library's version string
pub fn version() -> &'static str {
    // SAFETY: `opus_get_version_string` returns a pointer to a static NUL-terminated string
    unsafe { CStr::from_ptr(ffi::opus_get_version_string()) }.to_str().unwrap_or("opus")
}

fn library_error(key: &'static str, code: c_int) -> Error {
    // SAFETY: `opus_strerror` returns a pointer to a static NUL-terminated string for any code
    let text = unsafe { CStr::from_ptr(ffi::opus_strerror(code)) }.to_string_lossy().into_owned();
    Error::new(key).arg("code", i64::from(code)).arg("detail", text)
}

/// Opus runs at 8, 12, 16, 24 and 48 kHz only
pub fn is_supported_rate(rate: u32) -> bool {
    matches!(rate, 8000 | 12000 | 16000 | 24000 | 48000)
}

/// Frame sizes Opus accepts at `rate`: 2.5, 5, 10 and 20 ms
pub fn is_valid_frame(rate: u32, frames: usize) -> bool {
    let r = rate as usize;
    [r / 400, r / 200, r / 100, r / 50].contains(&frames) && r.is_multiple_of(400)
}

/// What the encoder is for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Application {
    /// Restricted low delay: CELT only, 2.5 ms of look-ahead. The streaming's mode
    LowDelay,
    /// Best quality, more delay (about 6.5 ms)
    Audio,
}

/// The encoder's settings
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EncoderConfig {
    pub bitrate: i32,
    pub application: Application,
    /// 0 to 10
    pub complexity: i32,
    /// In-band FEC and the loss it is tuned for (percent). LowDelay mode (CELT) has no FEC: it only takes effect with
    /// `Application::Audio`
    pub fec: bool,
    pub expected_loss: i32,
    /// Constant bit rate: a predictable packet size, which the streaming prefers
    pub cbr: bool,
}

impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            bitrate: 128_000,
            application: Application::LowDelay,
            complexity: 5,
            fec: false,
            expected_loss: 5,
            cbr: true,
        }
    }
}

/// An Opus encoder for interleaved `f32`
pub struct Encoder {
    state: NonNull<ffi::OpusEncoder>,
    channels: usize,
    rate: u32,
    lookahead: i32,
}

// SAFETY: see the safety sheet: plain heap state, no thread affinity; `&mut self` on every use and no `Sync`
unsafe impl Send for Encoder {}

impl fmt::Debug for Encoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Encoder").field("rate", &self.rate).field("channels", &self.channels).finish()
    }
}

impl Encoder {
    pub fn new(rate: u32, channels: usize, config: EncoderConfig) -> Result<Self> {
        if !is_supported_rate(rate) {
            return Err(Error::new("opus.bad_rate").arg("rate", i64::from(rate)));
        }
        if !(1..=2).contains(&channels) {
            return Err(Error::new("opus.bad_channels").arg("channels", channels as i64));
        }
        let app = match config.application {
            Application::LowDelay => OPUS_APPLICATION_RESTRICTED_LOWDELAY,
            Application::Audio => OPUS_APPLICATION_AUDIO,
        };
        let mut error: c_int = 0;
        // SAFETY: `error` is a valid out pointer; the arguments were validated (libopus checks them too)
        let raw = unsafe { ffi::opus_encoder_create(rate as i32, channels as c_int, app, &mut error) };
        let Some(state) = NonNull::new(raw) else {
            return Err(library_error("opus.new_failed", error));
        };
        let mut e = Self { state, channels, rate, lookahead: 0 };
        e.ctl(OPUS_SET_BITRATE, config.bitrate)?;
        e.ctl(OPUS_SET_COMPLEXITY, config.complexity.clamp(0, 10))?;
        e.ctl(OPUS_SET_VBR, i32::from(!config.cbr))?;
        e.ctl(OPUS_SET_INBAND_FEC, i32::from(config.fec))?;
        e.ctl(OPUS_SET_PACKET_LOSS_PERC, config.expected_loss.clamp(0, 100))?;
        let mut look: i32 = 0;
        // SAFETY: the state is valid; the GET request takes an `i32*` out argument
        let code = unsafe { ffi::opus_encoder_ctl(e.state.as_ptr(), OPUS_GET_LOOKAHEAD, &mut look as *mut i32) };
        if code < 0 {
            return Err(library_error("opus.ctl_failed", code));
        }
        e.lookahead = look;
        Ok(e)
    }

    fn ctl(&mut self, request: c_int, value: i32) -> Result<()> {
        // SAFETY: the state is valid and exclusively ours; every SET request used here takes one `i32`
        let code = unsafe { ffi::opus_encoder_ctl(self.state.as_ptr(), request, value) };
        if code < 0 { Err(library_error("opus.ctl_failed", code)) } else { Ok(()) }
    }

    /// Changes the bit rate on the fly
    pub fn set_bitrate(&mut self, bitrate: i32) -> Result<()> {
        self.ctl(OPUS_SET_BITRATE, bitrate)
    }

    /// The algorithmic delay of the encoder, in frames at its rate
    pub fn lookahead(&self) -> usize {
        usize::try_from(self.lookahead).unwrap_or(0)
    }

    /// Encodes `frames` interleaved frames into `out`; returns the packet's length. Does not allocate
    pub fn encode(&mut self, pcm: &[f32], frames: usize, out: &mut [u8]) -> Result<usize> {
        if !is_valid_frame(self.rate, frames) || pcm.len() < frames * self.channels {
            return Err(Error::new("opus.bad_frame").arg("frames", frames as i64));
        }
        let max = out.len().min(MAX_PACKET);
        // SAFETY: the state is valid and exclusively ours; `pcm` holds at least `frames * channels` floats (checked),
        // `out` at least `max` bytes
        let n = unsafe {
            ffi::opus_encode_float(self.state.as_ptr(), pcm.as_ptr(), frames as c_int, out.as_mut_ptr(), max as i32)
        };
        usize::try_from(n).map_err(|_| library_error("opus.encode_failed", n))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: the state came from `opus_encoder_create` and is destroyed once
        unsafe { ffi::opus_encoder_destroy(self.state.as_ptr()) }
    }
}

/// An Opus decoder to interleaved `f32`
pub struct Decoder {
    state: NonNull<ffi::OpusDecoder>,
    channels: usize,
    rate: u32,
}

// SAFETY: see the safety sheet
unsafe impl Send for Decoder {}

impl fmt::Debug for Decoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoder").field("rate", &self.rate).field("channels", &self.channels).finish()
    }
}

impl Decoder {
    pub fn new(rate: u32, channels: usize) -> Result<Self> {
        if !is_supported_rate(rate) {
            return Err(Error::new("opus.bad_rate").arg("rate", i64::from(rate)));
        }
        if !(1..=2).contains(&channels) {
            return Err(Error::new("opus.bad_channels").arg("channels", channels as i64));
        }
        let mut error: c_int = 0;
        // SAFETY: `error` is a valid out pointer; the arguments were validated
        let raw = unsafe { ffi::opus_decoder_create(rate as i32, channels as c_int, &mut error) };
        let Some(state) = NonNull::new(raw) else {
            return Err(library_error("opus.new_failed", error));
        };
        Ok(Self { state, channels, rate })
    }

    /// Decodes one packet into `out` (`frames` frames of room); returns the frames written. With `fec`, decodes the
    /// *previous* frame from the redundancy the packet carries (`frames` is that frame's size)
    pub fn decode(&mut self, packet: &[u8], out: &mut [f32], frames: usize, fec: bool) -> Result<usize> {
        if !is_valid_frame(self.rate, frames) || out.len() < frames * self.channels || packet.is_empty() {
            return Err(Error::new("opus.bad_frame").arg("frames", frames as i64));
        }
        let Ok(len) = i32::try_from(packet.len()) else {
            return Err(Error::new("opus.bad_frame"));
        };
        // SAFETY: the state is valid and exclusively ours; `packet` is `len` readable bytes; `out` has room for
        // `frames * channels` floats (checked)
        let n = unsafe {
            ffi::opus_decode_float(
                self.state.as_ptr(),
                packet.as_ptr(),
                len,
                out.as_mut_ptr(),
                frames as c_int,
                c_int::from(fec),
            )
        };
        usize::try_from(n).map_err(|_| library_error("opus.decode_failed", n))
    }

    /// Conceals a lost frame of `frames` frames (the decoder's own packet-loss concealment)
    pub fn decode_lost(&mut self, out: &mut [f32], frames: usize) -> Result<usize> {
        if !is_valid_frame(self.rate, frames) || out.len() < frames * self.channels {
            return Err(Error::new("opus.bad_frame").arg("frames", frames as i64));
        }
        // SAFETY: the state is valid and exclusively ours; a null packet with length 0 asks for concealment; `out`
        // has room for `frames * channels` floats (checked)
        let n = unsafe {
            ffi::opus_decode_float(self.state.as_ptr(), std::ptr::null(), 0, out.as_mut_ptr(), frames as c_int, 0)
        };
        usize::try_from(n).map_err(|_| library_error("opus.decode_failed", n))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the state came from `opus_decoder_create` and is destroyed once
        unsafe { ffi::opus_decoder_destroy(self.state.as_ptr()) }
    }
}
