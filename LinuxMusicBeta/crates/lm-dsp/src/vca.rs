//! The sound of a voltage-controlled amplifier, the gain cell a 4000's faders and compressors pass the audio through.
//!
//! The 4000 G's VCA cards carry a dbx 202X module or a dbx 2151 IC (the console's service manual, the VCA cards'
//! component views), both Blackmer class AB cells. The numbers here are the 2150 series datasheet's (THAT
//! Corporation, rev. 10/25/96), for the 2151/2150A in its application circuit (20 kΩ in and out):
//!
//! - distortion (the table, and figures 10 to 12): 0.004 to 0.005 % at unity gain and 1 V, rising gently with the
//!   level (about 0.03 % at 9 V), and several times higher away from unity gain: 0.025 to 0.05 % at ±15 dB. It is
//!   mostly second harmonic (the residue of the symmetry trim), proportional to the level;
//! - noise (the table and figure 5): -98 dBV at unity gain, -88 dBV at +15 dB, falling to a floor near -109 dBV
//!   under -30 dB: it rises 10 dB for 15 dB of gain;
//! - noise modulation (the text): the floor rises 4 dB with a 1 V signal at unity, the core's shot noise growing
//!   with the square root of the signal current.
//!
//! The levels are the desk's: 0 VU is +4 dBu (1.228 V RMS) and -18 dBFS, so 1 V RMS is a sine of 0.1026 peak. The
//! gain itself is not applied here: the fader and the compressor apply theirs, clean. This adds what the cell adds
//! at that gain. What is not modelled: the control feedthrough (a thump on a fast gain change, trimmed out on the
//! console), the rise of the distortion above 2 kHz (figure 13), and the clipping of the output amplifier.

/// The peak of a 1 V RMS sine, on the desk's scale (0 VU = 1.228 V RMS = a sine of 0.126 peak)
const VOLT: f32 = 0.1026;
/// The second harmonic: 0.005 % at unity gain with 1 V in, proportional to the level (`A2 * peak / 2`)
const A2: f32 = 2.0 * 5.0e-5 / VOLT;
/// The third: far under the second at working levels, 0.01 % at full scale (`A3 * peak² / 4`)
const A3: f32 = 4.0e-4;
/// How much the distortion grows per dB of gain or attenuation, on the larger of the cell's input and output
/// levels: four times at ±15 dB (figures 10 and 12 against 11)
const PER_DB: f32 = 0.2;
/// The gain range the curves cover, dB
const GAIN_LIMIT: f32 = 40.0;
/// The output noise at unity gain, RMS: -98 dBV
const NOISE_UNITY: f32 = 1.259e-5 * VOLT * std::f32::consts::FRAC_1_SQRT_2;
/// The floor it falls to with attenuation, RMS: -109 dBV
const NOISE_FLOOR: f32 = 3.548e-6 * VOLT * std::f32::consts::FRAC_1_SQRT_2;
/// The noise modulation: the noise power grows by this per unit of instantaneous level (2.5 times, 4 dB, for the
/// mean of a 1 V sine)
const MODULATION: f32 = 1.5 / (0.637 * VOLT);
/// Hz, the corner under which the second harmonic's own DC is taken out
const DC_CORNER: f32 = 8.0;
/// The level past which the curve is not followed further (far beyond the console's own clipping)
const LIMIT: f32 = 4.0;
/// The lowest gain the cell is computed for: under it (a closed fader, a shut gate) nothing passes to color
const CLOSED: f32 = 1.0e-3;

/// What the cell adds at a gain: the factors of the second and third harmonics and the hiss, for the signal as it
/// is seen (`post`: after the gain; else before it)
fn terms(gain: f32, post: bool) -> (f32, f32, f32) {
    let g = gain.clamp(CLOSED, 100.0);
    let db = (20.0 * g.log10()).abs().min(GAIN_LIMIT);
    let growth = 1.0 + PER_DB * db;
    // the distortion is relative to the larger of the input and the output levels; as a factor on the signal seen
    let reference = if post { g.max(1.0) / g } else { g.max(1.0) };
    let out_noise = (NOISE_FLOOR * NOISE_FLOOR + (NOISE_UNITY * g.powf(2.0 / 3.0)).powi(2)).sqrt();
    let noise = if post { out_noise } else { out_noise / g };
    (A2 * growth * reference, A3 * growth * reference * reference, noise)
}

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

    /// A uniform value in -1..1 with an RMS of 1 (xorshift32)
    #[inline]
    fn noise(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0) * 1.732
    }

    /// Colors the frames in place for a cell at `gain` (linear: the fader's, or what a compressor is applying).
    /// `post`: the frames already went through that gain (a compressor's output); else they are about to (the
    /// fader's input). `distortion` and `hiss` choose what the cell adds: its harmonics, its noise (the desk's
    /// two switches). The hiss is there with or without signal, as the real cell's; a closed cell (under -60 dB)
    /// adds nothing. Neither allocates nor locks
    pub fn process(&mut self, frames: &mut [[f32; 2]], gain: f32, post: bool, distortion: bool, hiss: bool) {
        if !gain.is_finite() || gain < CLOSED || !(distortion || hiss) {
            self.mean = [0.0; 2];
            return;
        }
        let (k2, k3, level) = terms(gain, post);
        let (k2, k3) = if distortion { (k2, k3) } else { (0.0, 0.0) };
        let hiss = if hiss { level } else { 0.0 };
        // the level at the cell's input, for the noise modulation
        let to_input = if post { 1.0 / gain.max(CLOSED) } else { 1.0 };
        for f in frames.iter_mut() {
            for (side, x) in f.iter_mut().enumerate() {
                let v = x.clamp(-LIMIT, LIMIT);
                let square = v * v;
                self.mean[side] += (square - self.mean[side]) * self.dc_step;
                let modulated = hiss * (1.0 + MODULATION * (v * to_input).abs()).sqrt();
                *x += k2 * (square - self.mean[side]) - k3 * square * v + self.noise() * modulated;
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

    fn thd(volts: f32, gain: f32, post: bool) -> f32 {
        let mut vca = Vca::new(48000.0, 7);
        let mut x = sine(volts * VOLT * if post { gain } else { 1.0 }, 48000);
        vca.process(&mut x, gain, post, true, true);
        let (h2, h3) = (harmonic(&x[4800..], 2.0), harmonic(&x[4800..], 3.0));
        (h2 * h2 + h3 * h3).sqrt() * 100.0
    }

    /// The hiss is the cell's own: there in silence at the datasheet's level when its switch is on, absent when
    /// it is off; and a closed cell adds nothing
    #[test]
    fn the_hiss_is_always_there_when_on_and_never_when_off() {
        let mut vca = Vca::new(48000.0, 7);
        let mut quiet = vec![[0.0f32; 2]; 48000];
        vca.process(&mut quiet, 1.0, false, true, true);
        let rms = (quiet.iter().map(|f| f64::from(f[0]) * f64::from(f[0])).sum::<f64>() / quiet.len() as f64).sqrt();
        let dbv = 20.0 * (rms / f64::from(VOLT * std::f32::consts::FRAC_1_SQRT_2)).log10();
        assert!((dbv + 98.0).abs() < 1.0, "the hiss in silence at unity: {dbv} dBV");
        let mut quiet = vec![[0.0f32; 2]; 480];
        vca.process(&mut quiet, 1.0, false, true, false);
        assert!(quiet.iter().all(|f| f[0] == 0.0 && f[1] == 0.0), "no hiss with its switch off");
        let mut closed = sine(0.5, 480);
        let before = closed.clone();
        vca.process(&mut closed, 0.0, false, true, true);
        assert_eq!(closed, before);
        // the hiss alone leaves the signal's harmonics out
        let mut clean = sine(0.5, 48000);
        vca.process(&mut clean, 1.0, false, false, true);
        assert!(harmonic(&clean[4800..], 2.0) < 1e-5);
    }

    /// The datasheet's table and figures 10 to 12
    #[test]
    fn the_distortion_is_the_datasheets() {
        // unity gain: 0.004 to 0.005 % at 1 V, about 0.03 % at 9 V
        let unity = thd(1.0, 1.0, false);
        assert!((0.003..0.008).contains(&unity), "1 V at 0 dB: {unity} %");
        let hot = thd(9.0, 1.0, false);
        assert!((0.02..0.07).contains(&hot), "9 V at 0 dB: {hot} %");
        // ±15 dB: 0.025 to 0.05 % typical for 1 V at the larger side
        let down = thd(1.0, 0.178, false);
        assert!((0.012..0.07).contains(&down), "1 V in at -15 dB: {down} %");
        let up = thd(0.178, 5.62, false);
        assert!((0.012..0.07).contains(&up), "1 V out at +15 dB: {up} %");
        // a compressor's cell seen after its gain: the same as before it
        let post = thd(1.0, 0.178, true);
        assert!((post / down - 1.0).abs() < 0.2, "post {post} against pre {down}");
    }

    /// The datasheet's noise: -98 dBV at unity, -88 dBV at +15 dB, a floor near -109 dBV; without signal modulation
    #[test]
    fn the_noise_follows_the_gain() {
        let dbv = |gain: f32| {
            let (_, _, n) = terms(gain, true);
            20.0 * (n / (VOLT * std::f32::consts::FRAC_1_SQRT_2)).log10()
        };
        assert!((dbv(1.0) + 98.0).abs() < 0.6, "{}", dbv(1.0));
        assert!((dbv(5.62) + 88.0).abs() < 0.6, "{}", dbv(5.62));
        assert!((dbv(0.0316) + 108.5).abs() < 1.0, "{}", dbv(0.0316));
    }

    #[test]
    fn the_level_does_not_move_and_no_dc_is_left() {
        let mut vca = Vca::new(48000.0, 7);
        let mut x = sine(0.126, 48000);
        vca.process(&mut x, 1.0, false, true, true);
        let tail = &x[24000..];
        let peak = tail.iter().fold(0.0f32, |m, f| m.max(f[0].abs()));
        assert!((peak / 0.126 - 1.0).abs() < 0.0005, "{peak}");
        let mean = tail.iter().map(|f| f[0]).sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 1e-6, "{mean}");
    }

    #[test]
    fn the_same_seed_gives_the_same_output() {
        let run = |seed| {
            let mut vca = Vca::new(48000.0, seed);
            let mut x = sine(0.2, 2000);
            vca.process(&mut x, 0.5, false, true, true);
            x
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }
}
