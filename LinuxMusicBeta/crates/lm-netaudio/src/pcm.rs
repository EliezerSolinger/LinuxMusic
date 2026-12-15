#![allow(clippy::chunks_exact_to_as_chunks)]
//! The PCM payloads: `f32` as it is, 24-bit packed and `i16`. Encoding and decoding are plain loops over preallocated
//! buffers (the only per-sample work of the codec on the client).

use crate::packet::Codec;

/// Appends `samples` (interleaved) as `codec` to `out`. `Opus` is not PCM: nothing is written
pub fn encode(codec: Codec, samples: &[f32], out: &mut Vec<u8>) {
    match codec {
        Codec::PcmF32 => {
            for s in samples {
                out.extend_from_slice(&s.to_le_bytes());
            }
        }
        Codec::PcmS24 => {
            for s in samples {
                let v = (s.clamp(-1.0, 1.0) * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                out.extend_from_slice(&v.to_le_bytes()[..3]);
            }
        }
        Codec::PcmS16 => {
            for s in samples {
                let v = (s.clamp(-1.0, 1.0) * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        Codec::Opus | Codec::Lossless => {}
    }
}

/// Decodes `payload` into `out` (which has the right length); false when the sizes do not match
pub fn decode(codec: Codec, payload: &[u8], out: &mut [f32]) -> bool {
    let Some(b) = codec.sample_bytes() else { return false };
    if payload.len() != out.len() * b {
        return false;
    }
    match codec {
        Codec::PcmF32 => {
            for (o, c) in out.iter_mut().zip(payload.chunks_exact(4)) {
                *o = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                // A hostile packet can carry NaN or infinity; the engine never sees them
                if !o.is_finite() {
                    *o = 0.0;
                }
            }
        }
        Codec::PcmS24 => {
            for (o, c) in out.iter_mut().zip(payload.chunks_exact(3)) {
                let v = i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8;
                *o = v as f32 / 8_388_608.0;
            }
        }
        Codec::PcmS16 => {
            for (o, c) in out.iter_mut().zip(payload.chunks_exact(2)) {
                *o = f32::from(i16::from_le_bytes([c[0], c[1]])) / 32768.0;
            }
        }
        Codec::Opus | Codec::Lossless => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f32_is_bit_exact() {
        let x: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.37).sin() * 0.9 + f32::MIN_POSITIVE * i as f32).collect();
        let mut b = Vec::new();
        encode(Codec::PcmF32, &x, &mut b);
        let mut y = vec![0.0; x.len()];
        assert!(decode(Codec::PcmF32, &b, &mut y));
        assert!(x.iter().zip(&y).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn s24_is_exact_on_its_grid_and_clamps() {
        let x: Vec<f32> = (-8_388_608i32..8_388_608).step_by(997).map(|v| v as f32 / 8_388_608.0).collect();
        let mut b = Vec::new();
        encode(Codec::PcmS24, &x, &mut b);
        let mut y = vec![0.0; x.len()];
        assert!(decode(Codec::PcmS24, &b, &mut y));
        assert_eq!(x, y);
        let mut b = Vec::new();
        encode(Codec::PcmS24, &[2.0, -2.0], &mut b);
        let mut y = [0.0; 2];
        assert!(decode(Codec::PcmS24, &b, &mut y));
        assert!(y[0] > 0.999 && y[1] == -1.0);
    }

    #[test]
    fn hostile_floats_are_silenced() {
        let mut b = Vec::new();
        encode(Codec::PcmF32, &[f32::NAN, f32::INFINITY, 0.5], &mut b);
        let mut y = [1.0; 3];
        assert!(decode(Codec::PcmF32, &b, &mut y));
        assert_eq!(y, [0.0, 0.0, 0.5]);
    }
}
