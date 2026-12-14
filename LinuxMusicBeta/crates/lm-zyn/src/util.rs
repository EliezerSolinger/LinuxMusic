//! The small maps of `Util.cpp` the engines use: velocity sensing, detune in cents, the fixed-frequency law, the
//! punch, the amplitude conversions.

use libm::{expf, floorf, powf};

/// `VELOCITY_MAX_SCALE`
const VELOCITY_MAX_SCALE: f32 = 8.0;

/// Velocity (0..1) through a sensing function of 0..127 (`VelF`): 64 is linear, 127 ignores velocity, lower is
/// more sensitive at the low end, higher flattens
pub fn vel_f(velocity: f32, scaling: u8) -> f32 {
    let x = powf(VELOCITY_MAX_SCALE, (64.0 - scaling as f32) / 64.0);
    if scaling == 127 || velocity > 0.99 { 1.0 } else { powf(velocity.max(0.0), x) }
}

/// The part's velocity: sensing function and offset (`Part::NoteOn`), 0..1
pub fn part_velocity(velocity: f32, sense: u8, offset: u8) -> f32 {
    (vel_f(velocity, sense) + (offset as f32 - 64.0) / 64.0).clamp(0.0, 1.0)
}

/// Cents of a detune setting (`getdetune`): `ty` the detune type (0/1 default "L35", 2 "L10", 3 "E100", 4 "E1200"
/// in the original's names), `coarse` the 0..16383 coarse word (octave in bits 10.., sign-folded), `fine` 0..16383
/// (8192 is zero)
pub fn get_detune(ty: u8, coarse: u16, fine: u16) -> f32 {
    let mut octave = (coarse / 1024) as i32;
    if octave >= 8 {
        octave -= 16;
    }
    let octdet = octave as f32 * 1200.0;
    let mut cdetune = (coarse % 1024) as i32;
    if cdetune > 512 {
        cdetune -= 1024;
    }
    let fdetune = fine as i32 - 8192;
    let (mut cdet, mut findet);
    match ty {
        2 => {
            cdet = (cdetune as f32 * 10.0).abs();
            findet = (fdetune as f32 / 8192.0).abs() * 10.0;
        }
        3 => {
            cdet = (cdetune as f32 * 100.0).abs();
            findet = powf(10.0, (fdetune as f32 / 8192.0).abs() * 3.0) / 10.0 - 0.1;
        }
        4 => {
            cdet = (cdetune as f32 * 701.955_0).abs(); // a perfect fifth
            findet = (powf(2.0, (fdetune as f32 / 8192.0).abs() * 12.0) - 1.0) / 4095.0 * 1200.0;
        }
        _ => {
            cdet = (cdetune as f32 * 50.0).abs();
            findet = (fdetune as f32 / 8192.0).abs() * 35.0;
        }
    }
    if fine < 8192 {
        findet = -findet;
    }
    if cdetune < 0 {
        cdet = -cdet;
    }
    octdet + cdet + findet
}

/// The frequency of a fixed-frequency voice for `midinote` (`fixedfreqET` follows the keyboard: 0 not at all)
pub fn fixed_freq(fixedfreq_et: u8, midinote: u8) -> f32 {
    let mut f = 440.0;
    if fixedfreq_et != 0 {
        let tmp = (midinote as f32 - 69.0) / 12.0 * (powf(2.0, (fixedfreq_et as f32 - 1.0) / 63.0) - 1.0);
        f *= if fixedfreq_et <= 64 { powf(2.0, tmp) } else { powf(3.0, tmp) };
    }
    f
}

/// The punch: a decaying boost of the start of the note
#[derive(Clone, Copy, Debug, Default)]
pub struct Punch {
    enabled: bool,
    t: f32,
    initial: f32,
    dt: f32,
}

impl Punch {
    /// `strength`, `time`, `stretch`, `vel_sense` are the 0..127 parameters
    pub fn new(strength: u8, time: u8, stretch: u8, vel_sense: u8, velocity: f32, freq: f32, sr: f32) -> Self {
        if strength == 0 {
            return Self::default();
        }
        let initial = (powf(10.0, 1.5 * strength as f32 / 127.0) - 1.0) * vel_f(velocity, vel_sense);
        let t = powf(10.0, 3.0 * time as f32 / 127.0) / 10_000.0; // 0.1 .. 100 ms
        let stretch = powf(440.0 / freq.max(1.0), stretch as f32 / 64.0);
        Self { enabled: true, t: 1.0, initial, dt: 1.0 / (t * sr * stretch) }
    }

    /// The gain of the next sample
    #[inline]
    pub fn next(&mut self) -> f32 {
        if !self.enabled {
            return 1.0;
        }
        let g = self.initial * self.t + 1.0;
        self.t -= self.dt;
        if self.t < 0.0 {
            self.enabled = false;
        }
        g
    }
}

/// `-60 dB..0 dB` of a 0..127 volume of a voice (`powf(0.1, 3 (1 - v/127))`)
#[inline]
pub fn voice_volume(v: u8) -> f32 {
    powf(0.1, 3.0 * (1.0 - v as f32 / 127.0))
}

/// The global volume of ADD and PAD notes (`4 * 0.1^(3 (1 - v/96))`) and of SUB without the 4
#[inline]
pub fn global_volume(v: u8) -> f32 {
    powf(0.1, 3.0 * (1.0 - v as f32 / 96.0))
}

/// The raised-cosine fade-in of a note start, `n` samples: gain of sample `i`
#[inline]
pub fn fade_in(i: usize, n: usize) -> f32 {
    if i >= n { 1.0 } else { 0.5 - libm::cosf(i as f32 / n as f32 * core::f32::consts::PI) * 0.5 }
}

#[allow(dead_code)]
fn _keep(x: f32) -> f32 {
    floorf(expf(x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocity_curves() {
        // 64: linear; 127: no sensing; lower: the quiet end is lifted less... (exponent 8^((64 - s)/64))
        assert!((vel_f(0.5, 64) - 0.5).abs() < 1e-6);
        assert_eq!(vel_f(0.2, 127), 1.0);
        assert_eq!(vel_f(1.0, 0), 1.0);
        // 0: exponent 8: very sensitive; 100: exponent 8^(-0.5625) = 0.31: flat
        assert!((vel_f(0.5, 0) - powf(0.5, 8.0)).abs() < 1e-6);
        assert!(vel_f(0.5, 100) > 0.7);
        // monotonic in velocity and in the scaling at fixed velocity
        for s in [0u8, 30, 64, 90, 126] {
            let mut last = 0.0;
            for i in 1..100 {
                let v = vel_f(i as f32 / 100.0, s);
                assert!(v >= last);
                last = v;
            }
        }
        assert!(vel_f(0.3, 20) < vel_f(0.3, 64) && vel_f(0.3, 64) < vel_f(0.3, 100));
        // the part: offset 64 is none, higher raises, clamped
        assert!((part_velocity(0.5, 64, 64) - 0.5).abs() < 1e-6);
        assert!(part_velocity(0.5, 64, 96) > 0.9);
        assert_eq!(part_velocity(0.9, 64, 127), 1.0);
    }

    #[test]
    fn detune_maps() {
        // fine detune 0 is zero cents in every type
        for t in 0..5u8 {
            assert!(get_detune(t, 0, 8192).abs() < 1e-4);
        }
        // type 1 (default): fine +/-35 cents at the extremes
        assert!((get_detune(1, 0, 16383) - 35.0).abs() < 0.1);
        assert!((get_detune(1, 0, 0) + 35.0).abs() < 0.1);
        // coarse: 50 cents per step; one octave up is bit 10
        assert!((get_detune(1, 2, 8192) - 100.0).abs() < 1e-3);
        assert!((get_detune(1, 1024, 8192) - 1200.0).abs() < 1e-3);
        assert!((get_detune(1, 1024 * 15, 8192) + 1200.0).abs() < 1e-3); // octave 15 = -1
        // -1 coarse step (1023 = -1)
        assert!((get_detune(1, 1023, 8192) + 50.0).abs() < 1e-3);
        // E1200 type: fine at the top is a whole octave
        assert!((get_detune(4, 0, 16383) - 1200.0).abs() < 2.0);
        // E100: coarse steps are semitones
        assert!((get_detune(3, 7, 8192) - 700.0).abs() < 1e-3);
    }

    #[test]
    fn punch_decays() {
        let mut p = Punch::new(100, 60, 64, 127, 1.0, 440.0, 48_000.0);
        let first = p.next();
        assert!(first > 1.5);
        let mut last = first;
        let mut n = 0;
        while p.next() > 1.0 && n < 1_000_000 {
            n += 1;
        }
        assert!(n > 100 && n < 20_000, "{n}");
        assert!(last > 1.0);
        last = p.next();
        assert_eq!(last, 1.0);
        assert_eq!(Punch::new(0, 60, 64, 72, 1.0, 440.0, 48_000.0).next(), 1.0);
    }

    #[test]
    fn fixed_frequency_law() {
        assert_eq!(fixed_freq(0, 100), 440.0);
        // ET 64: octave per... (2^(63/63) - 1) = 1 per 12 semitones: an octave per octave
        assert!((fixed_freq(64, 81) - 880.0).abs() < 0.01);
        assert!((fixed_freq(1, 100) - 440.0).abs() < 0.01);
    }
}
