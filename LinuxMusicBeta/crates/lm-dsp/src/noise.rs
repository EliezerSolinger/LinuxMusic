//! White noise for the desk's own noises (the op-amps' and the gain cells' hiss): a small generator seeded per
//! channel, so each channel's noise is its own and the same on every render.

/// A white noise source (xorshift32)
#[derive(Debug, Clone)]
pub struct White {
    state: u32,
}

impl White {
    pub fn new(seed: u64) -> Self {
        let state = (seed as u32) ^ ((seed >> 32) as u32) ^ 0x9e37_79b9;
        Self { state: if state == 0 { 0x1234_5678 } else { state } }
    }

    /// A uniform value in -1..1 scaled to an RMS of 1
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        (self.state as f32 / u32::MAX as f32 * 2.0 - 1.0) * 1.732
    }

    /// Adds noise of `rms` to both sides of the frames, each side its own. Neither allocates nor locks
    pub fn add(&mut self, frames: &mut [[f32; 2]], rms: f32) {
        if !(rms > 0.0) {
            return;
        }
        for f in frames.iter_mut() {
            f[0] += self.next() * rms;
            f[1] += self.next() * rms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rms_is_the_one_asked_and_the_seed_decides_the_noise() {
        let mut w = White::new(5);
        let mut x = vec![[0.0f32; 2]; 96000];
        w.add(&mut x, 0.01);
        let rms = (x.iter().map(|f| f64::from(f[0]) * f64::from(f[0])).sum::<f64>() / x.len() as f64).sqrt();
        assert!((rms / 0.01 - 1.0).abs() < 0.02, "{rms}");
        let run = |seed| {
            let mut w = White::new(seed);
            let mut x = vec![[0.0f32; 2]; 64];
            w.add(&mut x, 1.0);
            x
        };
        assert_eq!(run(1), run(1));
        assert_ne!(run(1), run(2));
        let mut none = vec![[0.5f32; 2]; 8];
        White::new(1).add(&mut none, 0.0);
        assert!(none.iter().all(|f| f[0] == 0.5));
    }
}
