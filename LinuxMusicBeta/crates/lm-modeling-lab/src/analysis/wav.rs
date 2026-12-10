//! WAV reading and writing for the lab (through `hound`; lab only).

use std::path::Path;

/// A decoded WAV file: samples as f64 in `[-1, 1]`, one `Vec` per channel.
#[derive(Clone, Debug)]
pub struct Wav {
    pub rate: f64,
    pub channels: Vec<Vec<f64>>,
}

impl Wav {
    /// The mean of the channels.
    pub fn mono(&self) -> Vec<f64> {
        let n = self.channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let k = self.channels.len().max(1) as f64;
        (0..n).map(|i| self.channels.iter().map(|c| c[i]).sum::<f64>() / k).collect()
    }
}

/// Reads an integer (8 to 32 bit) or float WAV file.
pub fn read_wav(path: &Path) -> Result<Wav, String> {
    let mut r = hound::WavReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let spec = r.spec();
    let nch = spec.channels as usize;
    let mut channels = vec![Vec::new(); nch];
    match spec.sample_format {
        hound::SampleFormat::Float => {
            for (i, s) in r.samples::<f32>().enumerate() {
                channels[i % nch].push(s.map_err(|e| e.to_string())? as f64);
            }
        }
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f64;
            for (i, s) in r.samples::<i32>().enumerate() {
                channels[i % nch].push(s.map_err(|e| e.to_string())? as f64 * scale);
            }
        }
    }
    Ok(Wav { rate: spec.sample_rate as f64, channels })
}

/// Writes a mono 32-bit float WAV file.
pub fn write_wav_mono(path: &Path, rate: f64, x: &[f64]) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate as u32,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for &v in x {
        w.write_sample(v as f32).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_float_and_int16() {
        let dir = std::env::temp_dir().join(format!("lmlab-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let x: Vec<f64> = (0..1000).map(|i| 0.5 * libm::sin(i as f64 * 0.05)).collect();
        let p = dir.join("a.wav");
        write_wav_mono(&p, 44_100.0, &x).unwrap();
        let w = read_wav(&p).unwrap();
        assert_eq!(w.rate, 44_100.0);
        assert!(w.mono().iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6));

        let p16 = dir.join("b.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wr = hound::WavWriter::create(&p16, spec).unwrap();
        for i in 0..100i16 {
            wr.write_sample(i * 100).unwrap();
            wr.write_sample(-i * 100).unwrap();
        }
        wr.finalize().unwrap();
        let w = read_wav(&p16).unwrap();
        assert_eq!(w.channels.len(), 2);
        assert!(
            (w.channels[0][50] - 5000.0 / 32768.0).abs() < 1e-9 && (w.channels[1][50] + 5000.0 / 32768.0).abs() < 1e-9
        );
        assert!(w.mono().iter().all(|v| v.abs() < 1e-12));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
