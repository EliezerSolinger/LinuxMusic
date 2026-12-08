//! The sound of a voltage-controlled amplifier, the gain cell a 4000's faders and compressors pass the audio through
//! (a dbx 202 class cell): a little second and third harmonic that grow with the level, more when the cell is
//! working away from unity (a compressor reducing), and the cell's own hiss while signal passes.
//!
//! The numbers are ours, set from what is published for that class of cell (about 0.03 % of distortion at the
//! nominal level, a noise floor some 90 dB under it), not measured on a console: at 0 VU (-18 dBFS) the second
//! harmonic is near 0.04 % and the third near 0.005 %; at full scale, 0.3 % each. The gain itself is not here: the
//! fader and the compressor apply theirs, clean; this is only what the cell adds.

/// The second harmonic's coefficient: `A2 * x²`, without its DC
const A2: f32 = 0.006;
/// The third's: `-A3 * x³` (the cell compresses a little at the peaks)
const A3: f32 = 0.012;
/// The hiss, linear RMS: -104 dBFS
const NOISE: f32 = 6.3e-6;
/// Hz, the corner under which the second harmonic's own DC is taken out
const DC_CORNER: f32 = 8.0;
/// The level past which the curve is not followed further (it would fold back)
const LIMIT: f32 = 2.5;

/// One stereo cell
#[derive(Debug, Clone)]
pub struct Vca {
    /// The running mean of each side's squared signal (the DC of the second harmonic)
    mean: [f32; 2],
    dc_step: f32,
    rng: u32,
}

impl Vca {
    /// `seed` makes each cell's hiss its own, and the same on every render
    pub fn new(sample_rate: f32, seed: u64) -> Self {
        let dc_step = 1.0 - (-std::f32::consts::TAU * DC_CORNER / sample_rate.max(1.0)).exp();
        let rng = (seed as u32) ^ ((seed >> 32) as u32) ^ 0x9e37_79b9;
        Self { mean: [0.0; 2], dc_step, rng: if rng == 0 { 0x1234_5678 } else { rng } }
    }

    pub fn reset(&mut self) {
        self.mean = [0.0; 2];
    }

    #[inline]
    fn noise(&mut self) -> f32 {
        // xorshift32, to a uniform value in -1..1 scaled to the hiss's RMS (a uniform's RMS is 1/sqrt(3))
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0) * NOISE * 1.732
    }

    /// Colors the frames in place. `had_input`: whether the piece carries signal (a silent piece stays silent, and
    /// the cell's state is cleared: no tail of its own). `depth` scales the distortion: 1 for a cell near unity, more
    /// for one that is reducing the gain. Neither allocates nor locks
    pub fn process(&mut self, frames: &mut [[f32; 2]], had_input: bool, depth: f32) {
        if !had_input {
            self.mean = [0.0; 2];
            return;
        }
        let (a2, a3) = (A2 * depth, A3 * depth);
        for f in frames.iter_mut() {
            for (side, x) in f.iter_mut().enumerate() {
                let v = x.clamp(-LIMIT, LIMIT);
                let square = v * v;
                self.mean[side] += (square - self.mean[side]) * self.dc_step;
                let hiss = self.noise();
                *x += a2 * (square - self.mean[side]) - a3 * square * v + hiss;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amplitude: f32, n: usize) -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let s = amplitude * (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin();
                [s, s]
            })
            .collect()
    }

    /// The level of the `harmonic` of 1 kHz in the left side, relative to the fundamental's
    fn harmonic(frames: &[[f32; 2]], harmonic: f32) -> f32 {
        let bin = |f: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, fr) in frames.iter().enumerate() {
                let a = std::f64::consts::TAU * f64::from(f) * i as f64 / 48000.0;
                re += f64::from(fr[0]) * a.cos();
                im += f64::from(fr[0]) * a.sin();
            }
            (re * re + im * im).sqrt()
        };
        (bin(1000.0 * harmonic) / bin(1000.0)) as f32
    }

    #[test]
    fn silence_stays_silent() {
        let mut vca = Vca::new(48000.0, 7);
        let mut loud = sine(0.5, 4800);
        vca.process(&mut loud, true, 1.0);
        let mut quiet = vec![[0.0f32; 2]; 480];
        vca.process(&mut quiet, false, 1.0);
        assert!(quiet.iter().all(|f| f[0] == 0.0 && f[1] == 0.0));
    }

    #[test]
    fn the_harmonics_are_small_at_the_nominal_level_and_grow_with_it() {
        let mut vca = Vca::new(48000.0, 7);
        let mut nominal = sine(0.126, 48000);
        vca.process(&mut nominal, true, 1.0);
        let second = harmonic(&nominal[4800..], 2.0);
        let third = harmonic(&nominal[4800..], 3.0);
        assert!((0.0002..0.0008).contains(&second), "second at 0 VU: {second}");
        assert!(third < 0.0002, "third at 0 VU: {third}");
        let mut vca = Vca::new(48000.0, 7);
        let mut hot = sine(1.0, 48000);
        vca.process(&mut hot, true, 1.0);
        assert!(harmonic(&hot[4800..], 2.0) > 4.0 * second);
        assert!((0.001..0.006).contains(&harmonic(&hot[4800..], 3.0)));
    }

    #[test]
    fn the_level_barely_moves_and_no_dc_is_left() {
        let mut vca = Vca::new(48000.0, 7);
        let mut x = sine(0.126, 48000);
        vca.process(&mut x, true, 1.0);
        let tail = &x[24000..];
        let peak = tail.iter().fold(0.0f32, |m, f| m.max(f[0].abs()));
        assert!((peak / 0.126 - 1.0).abs() < 0.002, "{peak}");
        let mean = tail.iter().map(|f| f[0]).sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 1e-5, "{mean}");
    }

    #[test]
    fn the_same_seed_gives_the_same_output() {
        let run = |seed| {
            let mut vca = Vca::new(48000.0, seed);
            let mut x = sine(0.2, 2000);
            vca.process(&mut x, true, 1.5);
            x
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }
}
