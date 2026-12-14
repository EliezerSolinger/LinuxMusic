//! The Empirical Labs Distressor EL8-X, by equations: its schematic is not published, so this is its manual's
//! behaviour (the "Distressor" manual from empiricallabs.com), its numbers where the manual gives them and estimates
//! (written down where they are used) where it does not.
//!
//! The path (the manual's block diagram): INPUT gain, the distortion generator, the VCA, the 80 Hz high-pass (HP in the
//! audio modes), the OUTPUT amplifier, the true bypass. The detector: from the VCA's input, through its own high-pass
//! (HP in the detector modes) and its 6 kHz band emphasis, summed with the other unit's (Link); its envelope: ATTACK
//! 50 us to 30 ms, RELEASE 50 ms to 3.5 s (the knobs' 0 to 10), 20 s in Opto.
//!
//! The ratio modes set both the threshold and the curve: 1:1 (none: the "warming" circuits only), the parabolic knees
//! of 2:1 (15 dB long) and 3:1, the steeper 4:1, 6:1 (its ratio still rising past its knee), 10:1 "Opto" (separate
//! detector circuitry, its release in two stages and program dependent), 20:1 and "Nuke" (brick wall, its release
//! logarithmic: quick at first, then slow). The thresholds are estimates (the manual gives none): about 0 dBu at the
//! detector with INPUT on 5.
//!
//! The audio modes: clean (THD 0.025 to 0.3 %), Dist 2 (2nd harmonic, 0.05 to 3 %, growing with the compression), Dist
//! 3 (the VCA's output driven into a symmetrical saturation, as tape: 0.1 to 20 %). The THD lights (1 % and REDLINE,
//! 3 %) read the generator's own distortion. The EL8-X's switches: Stereo Image Link (both units reduced alike) and
//! British Mode (the 1176's "all buttons in": a new curve in 1:1 and quicker times on every ratio).

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, log10, pow, sin, tan, tanh};
use crate::oversampling::{Downsampler, Upsampler};

/// The ratio modes, in the RATIO button's order
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ratio {
    One,
    Two,
    Three,
    Four,
    #[default]
    Six,
    Opto,
    Twenty,
    Nuke,
}

impl Ratio {
    pub const ALL: [Ratio; 8] =
        [Ratio::One, Ratio::Two, Ratio::Three, Ratio::Four, Ratio::Six, Ratio::Opto, Ratio::Twenty, Ratio::Nuke];
}

/// The audio modes' distortion
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Distortion {
    #[default]
    Clean,
    Two,
    Three,
}

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The four knobs, 0 to 10.5 as numbered
    pub input: f64,
    pub attack: f64,
    pub release: f64,
    pub output: f64,
    pub ratio: Ratio,
    /// The detector modes
    pub detector_hp: bool,
    pub band_emphasis: bool,
    pub link: bool,
    /// The audio modes
    pub audio_hp: bool,
    pub distortion: Distortion,
    pub bypass: bool,
    /// The EL8-X's switches
    pub image_link: bool,
    pub british: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: 5.0,
            attack: 5.0,
            release: 5.0,
            output: 5.0,
            ratio: Ratio::Six,
            detector_hp: false,
            band_emphasis: false,
            link: false,
            audio_hp: false,
            distortion: Distortion::Clean,
            bypass: false,
            image_link: false,
            british: false,
        }
    }
}

/// What the LEDs read since the last call
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    /// The gain reduction (dB, the most)
    pub reduction: f64,
    /// The distortion generator's THD (%, the most over 20 ms windows)
    pub thd: f64,
}

/// A 0 dBu sine's peak (V)
const DBU_PEAK: f64 = 0.7746 * core::f64::consts::SQRT_2;
/// The distortion generator's reference (V): its "1" (estimate: a 0 dBu sine's peak)
const REFERENCE: f64 = DBU_PEAK;
/// The output amplifier's swing (V peak; estimate: "no hard clipping until a few dB past Redline")
const SWING: f64 = 13.0;

fn db(x: f64) -> f64 {
    20.0 * log10(x.max(1e-12))
}

fn from_db(x: f64) -> f64 {
    pow(10.0, x / 20.0)
}

/// An op-amp's swing: linear to near its rails, then flat
#[inline]
fn rails(v: f64) -> f64 {
    super::dyn_fast::clip8(v, SWING)
}

/// A knob's gain (INPUT and OUTPUT): unity on 5, @p per_step dB a number, fading out under 1
pub fn knob_gain(position: f64, per_step: f64) -> f64 {
    let p = position.clamp(0.0, 10.5);
    from_db(per_step * (p.max(1.0) - 5.0)) * p.min(1.0)
}

/// ATTACK's time (s): 50 us on 0 to 30 ms on 10, log
pub fn attack_time(position: f64) -> f64 {
    50e-6 * pow(600.0, position.clamp(0.0, 10.5) / 10.0)
}

/// RELEASE's time (s): 50 ms on 0 to 3.5 s on 10, log
pub fn release_time(position: f64) -> f64 {
    0.05 * pow(70.0, position.clamp(0.0, 10.5) / 10.0)
}

/// A soft knee: the gain reduction (dB) of a curve of @p slope (1 - 1/ratio) with a knee @p knee dB wide, centred on
/// the threshold, @p over dB over it
fn knee(over: f64, slope: f64, knee: f64) -> f64 {
    if over <= -knee / 2.0 {
        0.0
    } else if over >= knee / 2.0 {
        slope * over
    } else {
        slope * (over + knee / 2.0) * (over + knee / 2.0) / (2.0 * knee)
    }
}

/// A ratio mode's threshold (dBu at the detector; estimates)
pub fn threshold(ratio: Ratio, british: bool) -> f64 {
    match ratio {
        Ratio::One if british => -4.0,
        Ratio::One => 0.0,
        Ratio::Two => -8.0,
        Ratio::Three => -6.0,
        Ratio::Four => -4.0,
        Ratio::Six => -2.0,
        Ratio::Opto => -2.0,
        Ratio::Twenty => 0.0,
        Ratio::Nuke => -2.0,
    }
}

/// A ratio mode's static curve: the gain reduction (dB) @p over dB over its threshold
pub fn curve(ratio: Ratio, british: bool, over: f64) -> f64 {
    let slope = |r: f64| 1.0 - 1.0 / r;
    match ratio {
        // (the British 1:1, the 1176's "all buttons in": about 20:1 on a short knee, and past +6 dB more than all of
        // it, its output falling: estimate)
        Ratio::One if british => knee(over, slope(20.0), 4.0) + 0.1 * (over - 6.0).max(0.0),
        Ratio::One => 0.0,
        Ratio::Two => knee(over, slope(2.0), 15.0),
        Ratio::Three => knee(over, slope(3.0), 12.0),
        Ratio::Four => knee(over, slope(4.0), 10.0),
        // (its ratio still rising after the knee: to 20:1 by 10 dB over)
        Ratio::Six => knee(over, slope(6.0), 8.0) + knee(over - 10.0, slope(20.0) - slope(6.0), 10.0),
        Ratio::Opto => knee(over, slope(10.0), 6.0),
        Ratio::Twenty => knee(over, slope(20.0), 2.0),
        Ratio::Nuke => knee(over, slope(100.0), 1.0),
    }
}

/// A second-order section, transposed direct form II
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn high_pass(f: f64, q: f64, rate: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * f / rate;
        let (c, alpha) = (cos(w), sin(w) / (2.0 * q));
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn peak(f: f64, q: f64, gain_db: f64, rate: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * f / rate;
        let (c, alpha) = (cos(w), sin(w) / (2.0 * q));
        let a = pow(10.0, gain_db / 40.0);
        let a0 = 1.0 + alpha / a;
        Self {
            b: [(1.0 + alpha * a) / a0, -2.0 * c / a0, (1.0 - alpha * a) / a0],
            a: [-2.0 * c / a0, (1.0 - alpha / a) / a0],
            z: [0.0; 2],
        }
    }

    /// A first-order high-pass (bilinear, prewarped)
    fn high_pass_1(f: f64, rate: f64) -> Self {
        let k = core::f64::consts::PI * f / rate;
        let t = tan(k);
        let a0 = 1.0 + t;
        Self { b: [1.0 / a0, -1.0 / a0, 0.0], a: [(t - 1.0) / a0, 0.0], z: [0.0; 2] }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The audio HP: a third-order Bessel high-pass, 3 dB down at 65 Hz (the manual: -12 dB at 30 Hz, 18 dB an octave)
#[derive(Clone, Copy, Debug)]
struct Bessel {
    first: Biquad,
    second: Biquad,
}

impl Bessel {
    fn new(rate: f64) -> Self {
        // The low-pass prototype's poles for -3 dB at 1 rad/s: -1.3226 and -1.0474 +- 0.9992j; as a high-pass the
        // corners divide
        const FC: f64 = 65.0;
        let w0 = (1.0474f64 * 1.0474 + 0.9992 * 0.9992).sqrt();
        Self {
            first: Biquad::high_pass_1(FC / 1.3226, rate),
            second: Biquad::high_pass(FC / w0, w0 / (2.0 * 1.0474), rate),
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.second.run(self.first.run(x))
    }
}

#[derive(Clone, Debug)]
struct Channel {
    det_hp: Biquad,
    band: Biquad,
    audio_hp: Bessel,
    dc: Biquad,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// The envelope's gain reduction (dB); Opto's two stages and its memory
    gr: f64,
    opto_fast: f64,
    opto_slow: f64,
    opto_level: f64,
    memory: f64,
    /// The THD estimate's energies (the generator's error, its signal)
    error: f64,
    signal: f64,
    meters: Meters,
}

impl Channel {
    fn new(rate: f64) -> Self {
        Self {
            det_hp: Biquad::high_pass(100.0, core::f64::consts::FRAC_1_SQRT_2, rate),
            band: Biquad::peak(6000.0, 1.0, 10.0, rate),
            audio_hp: Bessel::new(rate),
            dc: Biquad::high_pass_1(4.0, rate),
            up: Upsampler::new(rate as f32),
            down: Downsampler::new(rate as f32),
            gr: 0.0,
            opto_fast: 0.0,
            opto_slow: 0.0,
            opto_level: 0.0,
            memory: 0.0,
            error: 0.0,
            signal: 0.0,
            meters: Meters::default(),
        }
    }
}

/// What the settings and the rate fix (computed when they change, not at each sample): the knobs' gains, the
/// ballistics' times and their one-pole steps
#[derive(Clone, Copy, Debug, Default)]
struct Derived {
    input: f64,
    output: f64,
    /// ATTACK's and RELEASE's times (s, British mode's quickening in) and their steps
    release: f64,
    k_attack: f64,
    k_release: f64,
    /// The detectors' and the memories' constant steps: Opto's average (10 ms), its memory (5 s), the generator's
    /// energy window (20 ms), and the memory of the gain reduction's 20 ms
    k_opto_level: f64,
    k_memory: f64,
    window: f64,
    /// Opto: RELEASE's scale, the fast stage's step
    opto_scale: f64,
    k_opto_fast: f64,
}

/// A Distressor, or two strapped as a stereo pair (their settings alike)
#[derive(Debug)]
pub struct Distressor {
    rate: f64,
    settings: Settings,
    derived: Derived,
    channels: [Channel; 2],
}

impl Distressor {
    pub fn new(sample_rate: f64) -> Self {
        let mut d = Self {
            rate: sample_rate,
            settings: Settings::default(),
            derived: Derived::default(),
            channels: [Channel::new(sample_rate), Channel::new(sample_rate)],
        };
        d.derive();
        d
    }

    pub fn set(&mut self, s: &Settings) {
        if *s != self.settings {
            self.settings = *s;
            self.derive();
        }
    }

    pub fn reset(&mut self) {
        let s = self.settings;
        *self = Self::new(self.rate);
        self.settings = s;
        self.derive();
    }

    /// The settings' derived values
    fn derive(&mut self) {
        let s = self.settings;
        let r = self.rate;
        let k = |t: f64| 1.0 - exp(-1.0 / (t.max(1e-6) * r));
        let quick = if s.british { 0.5 } else { 1.0 };
        let scale = pow(4.0, s.release.clamp(0.0, 10.5) / 10.0);
        let attack = attack_time(s.attack) * quick;
        let release = release_time(s.release) * quick;
        self.derived = Derived {
            input: knob_gain(s.input, 6.0),
            output: knob_gain(s.output, 4.0),
            release,
            k_attack: k(attack),
            k_release: k(release),
            k_opto_level: k(0.01),
            k_memory: k(5.0),
            window: 1.0 - exp(-1.0 / (0.02 * r)),
            opto_scale: scale,
            k_opto_fast: k(0.06 * scale * quick),
        };
    }

    pub fn take_meters(&mut self, c: usize) -> Meters {
        std::mem::take(&mut self.channels[c.min(1)].meters)
    }

    /// The envelope of one channel: its target gain reduction (dB) to its envelope's
    fn envelope(&mut self, c: usize, level: f64, target: f64) -> f64 {
        let s = self.settings;
        let d = self.derived;
        let r = self.rate;
        let k = |t: f64| 1.0 - exp(-1.0 / (t.max(1e-6) * r));
        let quick = if s.british { 0.5 } else { 1.0 };
        let ch = &mut self.channels[c];
        if s.ratio == Ratio::Opto {
            // Opto: its own detector (the average, 10 ms), the cell's two stages (the fast 60 ms, the slow 0.5 to 5 s
            // with its memory of the reduction), RELEASE lengthening both (to about 20 s on 10)
            ch.opto_level += d.k_opto_level * (level - ch.opto_level);
            let want = curve(Ratio::Opto, s.british, db(ch.opto_level / DBU_PEAK) - threshold(Ratio::Opto, s.british));
            ch.memory += d.k_memory * (ch.gr - ch.memory);
            let slow = (0.5 + 0.45 * ch.memory.clamp(0.0, 10.0)) * d.opto_scale;
            let fast = ch.opto_fast;
            ch.opto_fast += (if want > fast { d.k_attack } else { d.k_opto_fast }) * (want - fast);
            let stage = ch.opto_slow;
            ch.opto_slow += (if want > stage { d.k_attack } else { k(slow * quick) }) * (want - stage);
            ch.gr = 0.5 * (ch.opto_fast + ch.opto_slow);
            return ch.gr;
        }
        if target > ch.gr {
            ch.gr += d.k_attack * (target - ch.gr);
        } else {
            // The release's shape: Nuke's (and 20:1's, less) "logarithmic" (quicker the deeper the reduction)
            let shape = match s.ratio {
                Ratio::Nuke => 0.6,
                Ratio::Twenty => 0.3,
                _ => 0.0,
            };
            let step = if shape == 0.0 { d.k_release } else { k(d.release / pow((ch.gr / 10.0).max(0.1), shape)) };
            ch.gr += step * (target - ch.gr);
        }
        ch.gr
    }

    /// One sample of each channel (1 or 2), in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = frame.len().min(2);
        let s = self.settings;
        let volts = f64::from(VOLTS_PER_UNIT);
        let (input, output) = (self.derived.input, self.derived.output);
        let mut x = [0.0f64; 2];
        let mut side = [0.0f64; 2];
        for c in 0..n {
            x[c] = f64::from(frame[c]) * volts * input;
            let ch = &mut self.channels[c];
            let mut d = x[c];
            if s.detector_hp {
                d = ch.det_hp.run(d);
            }
            if s.band_emphasis {
                d = ch.band.run(d);
            }
            side[c] = d;
        }
        // Link: the two detectors summed (half each: a unit alone in Link sees half its signal)
        if s.link {
            let sum = if n == 2 { 0.5 * (side[0] + side[1]) } else { 0.5 * side[0] };
            side = [sum; 2];
        }
        let mut gr = [0.0f64; 2];
        for c in 0..n {
            let level = side[c].abs();
            let target = curve(s.ratio, s.british, db(level / DBU_PEAK) - threshold(s.ratio, s.british));
            gr[c] = self.envelope(c, level, target);
        }
        // Stereo Image Link: both reduced by the more
        if n == 2 && s.image_link {
            let most = gr[0].max(gr[1]);
            gr = [most; 2];
        }
        let window = self.derived.window;
        for c in 0..n {
            let dry = f64::from(frame[c]);
            if s.bypass {
                frame[c] = dry as f32;
                continue;
            }
            let ch = &mut self.channels[c];
            ch.meters.reduction = ch.meters.reduction.max(gr[c]);
            let vca = x[c] * from_db(-gr[c]);
            // The distortion generator (at twice the rate): its 2nd harmonic (h2) and its saturation's drive (g), both
            // growing with the reduction (estimates fitted to the manual's THD ranges)
            let squeeze = 1.0 + gr[c] * gr[c] * 0.09;
            let grunge = if s.british && s.attack > 3.0 { 1.0 + (s.attack - 3.0) / 3.0 } else { 1.0 };
            let (h2, g) = match s.distortion {
                Distortion::Clean => (if s.british { 0.0005 } else { 0.001 }, 0.0),
                Distortion::Two => (0.002 * squeeze * grunge, 0.0),
                Distortion::Three => (0.001 * squeeze * grunge, 0.16 * pow(10.0, 0.95 * gr[c] / 20.0) * grunge),
            };
            let mut buffer = [0.0f32; 8];
            ch.up.process(&mut buffer, (vca / REFERENCE) as f32);
            // (the THD estimate: the generator's error against its input, by their energies over 20 ms)
            let (mut err, mut lin) = (0.0, 0.0);
            for v in buffer.iter_mut().take(2) {
                let u = f64::from(*v);
                let sat = if g > 0.0 { tanh(g * u) / g } else { u };
                let w = sat + h2 * sat * sat;
                err += (w - u) * (w - u);
                lin += u * u;
                *v = w as f32;
            }
            let shaped = f64::from(ch.down.process(&mut buffer)) * REFERENCE;
            ch.error += window * (err / 2.0 - ch.error);
            ch.signal += window * (lin / 2.0 - ch.signal);
            if ch.signal > 1e-8 {
                ch.meters.thd = ch.meters.thd.max(100.0 * (ch.error / ch.signal).sqrt());
            }
            let mut y = ch.dc.run(shaped);
            if s.audio_hp {
                y = ch.audio_hp.run(y);
            }
            let out = rails(y * output);
            frame[c] = (out / volts) as f32;
        }
    }
}
