//! Reads and allocations bounded by a cap, for every size that comes from outside the program (a file the user
//! picked, a header, a socket, a project's JSON). A hostile or mistaken size is an error with a key, never a request
//! of gigabytes: the program once showed 150-200 GB because an unbounded read grew without limit.

use std::io::Read;
use std::path::Path;

use crate::{Error, Result};

/// The caps, by kind of data
pub mod cap {
    /// A text file the user keeps (project, preset, keymap, theme, tuning, sfz, journal): 256 MiB
    pub const TEXT: u64 = 256 << 20;
    /// A binary document (MIDI file, preset, SoundFont index, plugin state): 512 MiB
    pub const DOCUMENT: u64 = 512 << 20;
    /// A sample or instrument file read whole (WAV for the sampler, SoundFont, kit): 4 GiB
    pub const SAMPLE: u64 = 4 << 30;
    /// A length in samples of decoded audio (f32): 2^32 samples (16 GiB)
    pub const AUDIO_SAMPLES: u64 = 1 << 32;
    /// A delay line, FIFO or impulse response, in seconds of audio
    pub const SECONDS: f64 = 600.0;
}

fn too_big(what: &'static str, size: u64, max: u64) -> Error {
    Error::new("io.too_big").arg("what", what).arg("bytes", size.min(i64::MAX as u64) as i64).arg("max", max.min(i64::MAX as u64) as i64)
}

/// [`read_file`] for call sites that map an `io::Error` themselves: a file over `max` is `InvalidData`
pub fn read_io(path: impl AsRef<Path>, max: u64) -> std::io::Result<Vec<u8>> {
    let file = std::fs::File::open(path.as_ref())?;
    let size = file.metadata()?.len();
    let too_big = |n: u64| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("file too big: {n} bytes, at most {max}"));
    if size > max {
        return Err(too_big(size));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(max)).unwrap_or(0));
    file.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(too_big(bytes.len() as u64));
    }
    Ok(bytes)
}

/// [`read_io`] as UTF-8 text
pub fn read_text_io(path: impl AsRef<Path>, max: u64) -> std::io::Result<String> {
    String::from_utf8(read_io(path, max)?).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// The whole file, refused when it is over `max` bytes (checked by the size the file system reports and again while
/// reading, so a file that grows or a special file such as `/dev/zero` cannot pass)
pub fn read_file(path: &Path, max: u64, what: &'static str) -> Result<Vec<u8>> {
    let io = |e: std::io::Error| Error::new("io.read_failed").arg("path", path.display().to_string()).arg("error", e.to_string());
    let file = std::fs::File::open(path).map_err(io)?;
    let size = file.metadata().map_err(io)?.len();
    if size > max {
        return Err(too_big(what, size, max));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(max)).unwrap_or(0));
    file.take(max + 1).read_to_end(&mut bytes).map_err(io)?;
    if bytes.len() as u64 > max {
        return Err(too_big(what, bytes.len() as u64, max));
    }
    Ok(bytes)
}

/// [`read_file`] as UTF-8 text
pub fn read_text(path: &Path, max: u64, what: &'static str) -> Result<String> {
    let bytes = read_file(path, max, what)?;
    String::from_utf8(bytes)
        .map_err(|_| Error::new("io.read_failed").arg("path", path.display().to_string()).arg("error", "not UTF-8"))
}

/// `n` items of `item` bytes each as a length, refused over `max_bytes` (or when the product overflows)
pub fn checked_len(n: u64, item: usize, max_bytes: u64, what: &'static str) -> Result<usize> {
    let bytes = n.checked_mul(item as u64).ok_or_else(|| too_big(what, u64::MAX, max_bytes))?;
    if bytes > max_bytes {
        return Err(too_big(what, bytes, max_bytes));
    }
    usize::try_from(n).map_err(|_| too_big(what, bytes, max_bytes))
}

/// Frames of a stream header (`frames` samples of `channels`) as a count of f32 samples, refused when the product
/// is over [`cap::AUDIO_SAMPLES`] or beyond what `file_bytes` can hold at `max_ratio` decoded bytes per file byte
/// (a header declaring far more audio than the file carries is damaged or hostile)
pub fn declared_samples(frames: u64, channels: usize, file_bytes: u64, max_ratio: u64, what: &'static str) -> Result<usize> {
    let samples = frames.checked_mul(channels as u64).ok_or_else(|| too_big(what, u64::MAX, cap::AUDIO_SAMPLES))?;
    if samples > cap::AUDIO_SAMPLES {
        return Err(too_big(what, samples.saturating_mul(4), cap::AUDIO_SAMPLES * 4));
    }
    let room = file_bytes.saturating_mul(max_ratio).saturating_add(16 << 20);
    if samples.saturating_mul(4) > room {
        return Err(too_big(what, samples.saturating_mul(4), room));
    }
    usize::try_from(samples).map_err(|_| too_big(what, samples.saturating_mul(4), room))
}

/// A frame count from seconds at a rate, refused over `max_seconds` (or when the rate is 0)
pub fn seconds_to_frames(seconds: f64, rate: u32, max_seconds: f64, what: &'static str) -> Result<usize> {
    if !(seconds.is_finite() && (0.0..=max_seconds).contains(&seconds)) || rate == 0 {
        return Err(Error::new("io.too_big").arg("what", what).arg("seconds", seconds.clamp(-1.0e9, 1.0e9) as i64));
    }
    Ok((seconds * f64::from(rate)).ceil() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_file_and_a_special_file_are_refused() {
        let dir = std::env::temp_dir().join(format!("lm-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.bin");
        std::fs::write(&f, vec![1u8; 1000]).unwrap();
        assert_eq!(read_file(&f, 1000, "x").unwrap().len(), 1000);
        assert_eq!(read_file(&f, 999, "x").unwrap_err().key(), "io.too_big");
        assert_eq!(read_text(&f, 2000, "x").unwrap().len(), 1000);
        #[cfg(unix)]
        assert_eq!(read_file(Path::new("/dev/zero"), 1 << 20, "x").map(|b| b.len()).unwrap_or(0), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lengths_are_checked() {
        assert!(checked_len(10, 4, 100, "x").is_ok());
        assert!(checked_len(26, 4, 100, "x").is_err());
        assert!(checked_len(u64::MAX, 4, u64::MAX, "x").is_err());
        assert!(declared_samples(1_000, 2, 10, 4096, "x").is_ok());
        assert!(declared_samples(0xFFFF_FFFF, 65_535, 1 << 20, 4096, "x").is_err());
        assert!(declared_samples(1 << 31, 2, 100, 4096, "x").is_err());
        assert!(seconds_to_frames(1.0, 48_000, 600.0, "x").is_ok());
        assert!(seconds_to_frames(f64::NAN, 48_000, 600.0, "x").is_err());
        assert!(seconds_to_frames(1.0, 0, 600.0, "x").is_err());
    }
}
