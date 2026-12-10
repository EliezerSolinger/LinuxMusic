//! The analog units' own noise: a seeded white source (the same every render of a unit), at a level the unit's
//! specification gives, injected where the unit's own stages shape it.

/// What a unit's seed is mixed with, so that its noise is not another stream of the unit's
pub const SALT: u64 = 0x006e_015e;

/// A white noise source: zero mean, unit variance (a sum of four uniforms: close enough to Gaussian for noise at
/// -65 dBu), from a seed
#[derive(Clone, Copy, Debug)]
pub struct Noise {
    seed: u64,
    state: u64,
}

impl Noise {
    pub fn new(seed: u64) -> Self {
        let seed = seed | 1;
        Self { seed, state: seed }
    }

    /// Back to the seed's first sample
    pub fn reset(&mut self) {
        self.state = self.seed;
    }

    /// The next sample: zero mean, unit variance
    #[inline]
    pub fn sample(&mut self) -> f64 {
        let mut sum = 0.0;
        for _ in 0..4 {
            // (xorshift64*)
            self.state ^= self.state >> 12;
            self.state ^= self.state << 25;
            self.state ^= self.state >> 27;
            let bits = self.state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11;
            sum += bits as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        }
        // four uniforms on -1..1 have a variance of 4/3
        sum * 0.866_025_403_784_438_6
    }
}

/// The volts (RMS) of a noise at @p dbu (dBu: 0.7746 V RMS at 0 dBu)
pub fn dbu_to_volts(dbu: f64) -> f64 {
    0.7746 * crate::math::pow(10.0, dbu / 20.0)
}

/// The sigma (volts) of a white source whose noise measures @p dbu over @p band_hz (what a manual states), at
/// @p sample_rate: the same density at every rate, so that the band's noise is the manual's whatever the rate
pub fn white_sigma(dbu: f64, band_hz: f64, sample_rate: f64) -> f64 {
    dbu_to_volts(dbu) * (0.5 * sample_rate / band_hz).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_mean_unit_variance_and_repeatable() {
        let mut n = Noise::new(7);
        let first: Vec<f64> = (0..200_000).map(|_| n.sample()).collect();
        let mean = first.iter().sum::<f64>() / first.len() as f64;
        let var = first.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / first.len() as f64;
        assert!(mean.abs() < 0.01, "{mean}");
        assert!((var - 1.0).abs() < 0.02, "{var}");
        n.reset();
        assert_eq!(n.sample(), first[0]);
        assert!((dbu_to_volts(0.0) - 0.7746).abs() < 1e-9);
    }
}
