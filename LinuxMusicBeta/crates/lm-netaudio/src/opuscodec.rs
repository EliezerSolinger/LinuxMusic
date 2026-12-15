//! Opus behind the `opus` feature. Without it the types exist and refuse to be made (`netaudio.opus.unavailable`), so
//! the rest of the crate has one code path and the PCM codecs keep working on a machine without libopus.

use lm_base::{Error, Result};

#[cfg(feature = "opus")]
mod real {
    use super::{Error, Result};
    use lm_sys_opus as o;

    #[derive(Debug)]
    pub struct Enc {
        inner: o::Encoder,
        pub channels: usize,
    }

    impl Enc {
        pub fn new(rate: u32, channels: usize, bitrate: i32, fec: bool) -> Result<Self> {
            if !o::is_supported_rate(rate) {
                return Err(Error::new("netaudio.opus.rate").arg("rate", i64::from(rate)));
            }
            let cfg = o::EncoderConfig {
                bitrate,
                // CELT low-delay has no FEC: FEC needs the other mode (and its extra delay)
                application: if fec { o::Application::Audio } else { o::Application::LowDelay },
                fec,
                ..o::EncoderConfig::default()
            };
            Ok(Self { inner: o::Encoder::new(rate, channels, cfg)?, channels })
        }
        pub fn lookahead(&self) -> usize {
            self.inner.lookahead()
        }
        pub fn encode(&mut self, pcm: &[f32], frames: usize, out: &mut [u8]) -> Result<usize> {
            self.inner.encode(pcm, frames, out)
        }
    }

    #[derive(Debug)]
    pub struct Dec {
        inner: o::Decoder,
    }

    impl Dec {
        pub fn new(rate: u32, channels: usize) -> Result<Self> {
            if !o::is_supported_rate(rate) {
                return Err(Error::new("netaudio.opus.rate").arg("rate", i64::from(rate)));
            }
            Ok(Self { inner: o::Decoder::new(rate, channels)? })
        }
        pub fn decode(&mut self, packet: &[u8], out: &mut [f32], frames: usize, fec: bool) -> Result<usize> {
            self.inner.decode(packet, out, frames, fec)
        }
        pub fn lost(&mut self, out: &mut [f32], frames: usize) -> Result<usize> {
            self.inner.decode_lost(out, frames)
        }
    }

    pub fn valid_frame(rate: u32, frames: usize) -> bool {
        o::is_valid_frame(rate, frames)
    }
}

#[cfg(not(feature = "opus"))]
mod real {
    use super::{Error, Result};

    #[derive(Debug)]
    pub struct Enc {
        pub channels: usize,
    }
    impl Enc {
        pub fn new(_: u32, _: usize, _: i32, _: bool) -> Result<Self> {
            Err(Error::new("netaudio.opus.unavailable"))
        }
        pub fn lookahead(&self) -> usize {
            0
        }
        pub fn encode(&mut self, _: &[f32], _: usize, _: &mut [u8]) -> Result<usize> {
            Err(Error::new("netaudio.opus.unavailable"))
        }
    }
    #[derive(Debug)]
    pub struct Dec;
    impl Dec {
        pub fn new(_: u32, _: usize) -> Result<Self> {
            Err(Error::new("netaudio.opus.unavailable"))
        }
        pub fn decode(&mut self, _: &[u8], _: &mut [f32], _: usize, _: bool) -> Result<usize> {
            Err(Error::new("netaudio.opus.unavailable"))
        }
        pub fn lost(&mut self, _: &mut [f32], _: usize) -> Result<usize> {
            Err(Error::new("netaudio.opus.unavailable"))
        }
    }
    pub fn valid_frame(_: u32, _: usize) -> bool {
        false
    }
}

pub use real::{Dec, Enc, valid_frame};
