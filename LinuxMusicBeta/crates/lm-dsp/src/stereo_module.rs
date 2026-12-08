//! What the 4000 G's stereo channel module (SL 611S) does to its two sides, from the console's operator's manual
//! (section 3): the input section's switches and the IMAGE section.

/// The input section's switches
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputSwitches {
    /// Ø L and Ø R: the polarity of each input
    pub phase_left: bool,
    pub phase_right: bool,
    /// M/S: the left input is the sum and the right one the difference; decoded to left and right
    pub ms: bool,
    /// MONO L: the left input to both sides, the right one cut. MONO R: the other way. Both: the sum of the two,
    /// each 3 dB down
    pub mono_left: bool,
    pub mono_right: bool,
}

impl InputSwitches {
    pub fn any(self) -> bool {
        self != Self::default()
    }
}

/// The input section: polarity of each input, the M/S matrix (`L = (sum + difference) / 2`,
/// `R = (sum - difference) / 2`, the manual's), then MONO L and MONO R
pub fn input_section(frames: &mut [[f32; 2]], s: InputSwitches) {
    if !s.any() {
        return;
    }
    let (pl, pr) = (if s.phase_left { -1.0 } else { 1.0 }, if s.phase_right { -1.0 } else { 1.0 });
    for f in frames.iter_mut() {
        let (mut l, mut r) = (f[0] * pl, f[1] * pr);
        if s.ms {
            (l, r) = ((l + r) * 0.5, (l - r) * 0.5);
        }
        *f = match (s.mono_left, s.mono_right) {
            (true, true) => {
                let sum = (l + r) * std::f32::consts::FRAC_1_SQRT_2;
                [sum, sum]
            }
            (true, false) => [l, l],
            (false, true) => [r, r],
            (false, false) => [l, r],
        };
    }
}

/// The side signal's gain with EXTRA WIDE in. The manual only says the circuit "expands the image outside the
/// normal stereo picture": 6 dB is an estimate
pub const EXTRA_WIDE: f32 = 2.0;
/// FILTER keeps EXTRA WIDE from what is below this (Hz)
pub const FILTER_FREQUENCY: f32 = 250.0;

/// The IMAGE section's settings. `width`: 1 is full stereo, 0 mono (the knob's detent), -1 the sides reversed.
/// `pan`: -1 left to 1 right
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageSettings {
    pub width: f32,
    pub pan: f32,
    pub extra_wide: bool,
    pub filter: bool,
}

/// The IMAGE section: IMAGE WIDTH takes the image from stereo through mono to reversed; IMAGE PAN places it, a
/// mono image as a pan does (at equal power, unity in the middle) and a wider one less, a full stereo one not at
/// all; EXTRA WIDE raises the side signal, with FILTER only above 250 Hz
#[derive(Clone, Copy, Debug)]
pub struct Image {
    /// The knobs at the last frame (NaN before the first call, which starts at the knobs)
    width: f32,
    pan: f32,
    /// The side signal's low-pass, for FILTER
    low: f32,
    coefficient: f32,
}

impl Image {
    pub fn new(sample_rate: f32) -> Self {
        let coefficient = 1.0 - (-std::f32::consts::TAU * FILTER_FREQUENCY / sample_rate.max(1.0)).exp();
        Self { width: f32::NAN, pan: f32::NAN, low: 0.0, coefficient }
    }

    pub fn reset(&mut self) {
        self.low = 0.0;
        self.width = f32::NAN;
        self.pan = f32::NAN;
    }

    /// The gains of the two sides for a pan of `amount` (-1 to 1): equal power, 1 each in the middle
    fn pan_gains(amount: f32) -> (f32, f32) {
        let a = (amount.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        (std::f32::consts::SQRT_2 * a.cos(), std::f32::consts::SQRT_2 * a.sin())
    }

    /// In place; the knobs ramp over the call
    pub fn process(&mut self, frames: &mut [[f32; 2]], s: &ImageSettings) {
        let (width, pan) = (s.width.clamp(-1.0, 1.0), s.pan.clamp(-1.0, 1.0));
        if self.width.is_nan() {
            (self.width, self.pan) = (width, pan);
        }
        let count = frames.len().max(1) as f32;
        let (w0, p0) = (self.width, self.pan);
        let moving = w0 != width || p0 != pan;
        let mut gains = Self::pan_gains(pan * (1.0 - width.abs()));
        for (i, f) in frames.iter_mut().enumerate() {
            let t = (i + 1) as f32 / count;
            let w = w0 + (width - w0) * t;
            if moving {
                gains = Self::pan_gains((p0 + (pan - p0) * t) * (1.0 - w.abs()));
            }
            let mid = (f[0] + f[1]) * 0.5;
            let mut side = (f[0] - f[1]) * 0.5;
            self.low += (side - self.low) * self.coefficient;
            if s.extra_wide {
                side = if s.filter { self.low + (side - self.low) * EXTRA_WIDE } else { side * EXTRA_WIDE };
            }
            side *= w;
            *f = [(mid + side) * gains.0, (mid - side) * gains.1];
        }
        (self.width, self.pan) = (width, pan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
    }

    #[test]
    fn the_input_switches() {
        let run = |s: InputSwitches| {
            let mut f = [[0.5, -0.2]];
            input_section(&mut f, s);
            f[0]
        };
        let d = InputSwitches::default();
        assert_eq!(run(d), [0.5, -0.2]);
        assert_eq!(run(InputSwitches { phase_left: true, ..d }), [-0.5, -0.2]);
        assert_eq!(run(InputSwitches { phase_right: true, ..d }), [0.5, 0.2]);
        assert_eq!(run(InputSwitches { mono_left: true, ..d }), [0.5, 0.5]);
        assert_eq!(run(InputSwitches { mono_right: true, ..d }), [-0.2, -0.2]);
        // both: the sum, each 3 dB down
        let both = run(InputSwitches { mono_left: true, mono_right: true, ..d });
        assert!(close(both, [0.3 * 0.707_106_77, 0.3 * 0.707_106_77]));
        // M/S: sum 0.5 and difference -0.2 are left 0.15 and right 0.35
        assert!(close(run(InputSwitches { ms: true, ..d }), [0.15, 0.35]));
    }

    #[test]
    fn the_image_section() {
        let run = |width: f32, pan: f32, extra_wide: bool| {
            let mut f = [[0.6, 0.2]; 4];
            Image::new(48000.0).process(&mut f, &ImageSettings { width, pan, extra_wide, filter: false });
            f[3]
        };
        // full stereo is the signal, and the pan does nothing to it
        assert!(close(run(1.0, 0.0, false), [0.6, 0.2]));
        assert!(close(run(1.0, -1.0, false), [0.6, 0.2]));
        // the detent is mono, reversed is the sides traded
        assert!(close(run(0.0, 0.0, false), [0.4, 0.4]));
        assert!(close(run(-1.0, 0.0, false), [0.2, 0.6]));
        // a mono image is panned as a pan does: all of it on one side at the end, 3 dB up
        let left = run(0.0, -1.0, false);
        assert!((left[0] - 0.4 * 2f32.sqrt()).abs() < 1e-5 && left[1].abs() < 1e-6);
        // extra wide: the side signal doubled
        assert!(close(run(1.0, 0.0, true), [0.8, 0.0]));
    }

    /// FILTER leaves what is below 250 Hz as wide as it was
    #[test]
    fn the_filter_keeps_the_lows_from_extra_wide() {
        let side_gain = |hz: f32| {
            let mut image = Image::new(48000.0);
            let mut f: Vec<[f32; 2]> = (0..48000)
                .map(|n| {
                    let x = (n as f32 * hz * std::f32::consts::TAU / 48000.0).sin();
                    [x, -x]
                })
                .collect();
            image.process(&mut f, &ImageSettings { width: 1.0, pan: 0.0, extra_wide: true, filter: true });
            f[24000..].iter().fold(0.0f32, |m, v| m.max(v[0].abs()))
        };
        assert!(side_gain(30.0) < 1.1, "{}", side_gain(30.0));
        assert!(side_gain(4000.0) > 1.9, "{}", side_gain(4000.0));
    }
}
