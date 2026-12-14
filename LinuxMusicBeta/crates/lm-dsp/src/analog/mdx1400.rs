//! The Behringer AUTOCOM PRO MDX1400 (two channels of expander/gate, compressor/limiter and enhancer), by equations.
//! Neither its schematic nor its specifications could be had here: its controls' ranges are its panel's markings
//! (its maker's front view); each section's working is an estimate, written down where it is used.
//!
//! Each channel: the EXPANDER/GATE (THRESHOLD OFF, -45 to +10 dB; 1:4 under it; RELEASE FAST 100 ms or SLOW 1 s); the
//! COMPRESSOR/LIMITER (THRESHOLD -40 to +20 dB; RATIO 1:1 to infinity:1; INTERACTIVE, Behringer's "interactive knee":
//! a 10 dB soft knee in place of the hard one; ATTACK 0.1 to 200 ms and RELEASE 0.05 to 4 s, or AUTO, both from the
//! program (the attack quicker and the release slower the deeper the reduction); SC FILTER, a high-pass at 150 Hz in
//! the detector's path; OUTPUT -20 to +20 dB); the ENHANCER (PROCESS: the band over 3 kHz, its harmonics brought out,
//! added in to 6); IN/OUT. COUPLE: the second channel follows the first's controls, both reduced alike (the larger of
//! the two). SC EXT and SC MON need a side chain: the plugin has none.
//!
//! The levels in dB of the panel are dBu. Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak.

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, log10, pow, sin, tanh};

/// The op-amps' swing (V peak: +21 dBu)
const SWING: f64 = 12.3;
/// A rectified 0 dBu sine's average (V)
const AVERAGE_0DBU: f64 = 0.7746 * core::f64::consts::SQRT_2 * 2.0 / core::f64::consts::PI;
/// The expander/gate's THRESHOLD at its OFF end
pub const EXPANDER_OFF: f64 = -46.0;

/// One channel's front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelSettings {
    /// The expander's THRESHOLD (dB): OFF at [`EXPANDER_OFF`] and under
    pub exp_threshold: f64,
    pub exp_slow: bool,
    pub threshold: f64,
    /// RATIO's n (n:1), infinity as f64::INFINITY
    pub ratio: f64,
    pub interactive: bool,
    pub sc_filter: bool,
    /// ATTACK (s), RELEASE (s)
    pub attack: f64,
    pub release: f64,
    pub auto: bool,
    pub output_db: f64,
    /// PROCESS 0 (off) to 6
    pub process: f64,
    pub engaged: bool,
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self {
            exp_threshold: EXPANDER_OFF,
            exp_slow: false,
            threshold: 0.0,
            ratio: 2.0,
            interactive: true,
            sc_filter: false,
            attack: 0.01,
            release: 0.5,
            auto: false,
            output_db: 0.0,
            process: 0.0,
            engaged: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Settings {
    pub channels: [ChannelSettings; 2],
    pub couple: bool,
}

/// What a channel's LEDs read since the last call
#[derive(Clone, Copy, Debug, Default)]
pub struct ChannelMeters {
    /// The expander: under its threshold (-) or over it (+)
    pub under: bool,
    pub over: bool,
    /// The gain reduction (dB, the most)
    pub reduction: f64,
    /// The input's and the output's level (dBu, peak as a sine's rms)
    pub input_dbu: f64,
    pub output_dbu: f64,
}

/// A second-order section (the cookbook's high-pass), transposed direct form II
#[derive(Clone, Copy, Debug, Default)]
struct HighPass {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl HighPass {
    fn new(f: f64, rate: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * f / rate;
        let alpha = sin(w) / (2.0 * core::f64::consts::FRAC_1_SQRT_2);
        let c = cos(w);
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    sc: HighPass,
    exp_rms: f64,
    exp_gr: f64,
    env: f64,
    /// The compressor's gain reduction (dB), and AUTO's slow memory of it
    gr: f64,
    memory: f64,
    band: HighPass,
    meters: ChannelMeters,
    peaks: [f64; 2],
}

/// An MDX1400 (its two channels)
#[derive(Debug)]
pub struct Mdx1400 {
    rate: f64,
    settings: Settings,
    /// The one-pole steps the rate fixes (the detector's 1 ms, the expander's RMS 5 ms, its gate's 1 ms, 100 ms and 1 s,
    /// AUTO's memory 1 s) and each channel's ATTACK's and RELEASE's (the settings')
    steps: [f64; 6],
    ballistics: [(f64, f64); 2],
    channels: [Channel; 2],
}

/// A time's one-pole step at @p rate
fn step_of(t: f64, rate: f64) -> f64 {
    1.0 - exp(-1.0 / (t.max(1e-5) * rate))
}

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

/// The compressor's static law: the gain reduction (dB) for @p over dB over the threshold
pub fn reduction(over: f64, ratio: f64, interactive: bool) -> f64 {
    let slope = if ratio.is_infinite() { 1.0 } else { 1.0 - 1.0 / ratio.max(1.0) };
    if !interactive {
        return slope * over.max(0.0);
    }
    let knee = 10.0;
    if over <= -knee / 2.0 {
        0.0
    } else if over >= knee / 2.0 {
        slope * over
    } else {
        slope * (over + knee / 2.0) * (over + knee / 2.0) / (2.0 * knee)
    }
}

impl Mdx1400 {
    pub fn new(sample_rate: f64) -> Self {
        let channel = Channel {
            sc: HighPass::new(150.0, sample_rate),
            exp_rms: 0.0,
            exp_gr: 0.0,
            env: 0.0,
            gr: 0.0,
            memory: 0.0,
            band: HighPass::new(3000.0, sample_rate),
            meters: ChannelMeters { input_dbu: -100.0, output_dbu: -100.0, ..Default::default() },
            peaks: [0.0; 2],
        };
        let steps = [0.001, 0.005, 0.001, 0.1, 1.0, 1.0].map(|t| step_of(t, sample_rate));
        let mut u = Self {
            rate: sample_rate,
            settings: Settings::default(),
            steps,
            ballistics: [(0.0, 0.0); 2],
            channels: [channel; 2],
        };
        u.derive();
        u
    }

    pub fn set(&mut self, s: &Settings) {
        if *s != self.settings {
            self.settings = *s;
            self.derive();
        }
    }

    fn derive(&mut self) {
        let r = self.rate;
        self.ballistics = self.settings.channels.map(|c| (step_of(c.attack, r), step_of(c.release, r)));
    }

    pub fn reset(&mut self) {
        let s = self.settings;
        *self = Self::new(self.rate);
        self.settings = s;
        self.derive();
    }

    pub fn take_meters(&mut self, c: usize) -> ChannelMeters {
        let ch = &mut self.channels[c.min(1)];
        let level = |p: f64| db(p / core::f64::consts::SQRT_2 / 0.7746);
        ch.meters.input_dbu = level(ch.peaks[0]);
        ch.meters.output_dbu = level(ch.peaks[1]);
        ch.peaks = [0.0; 2];
        std::mem::replace(&mut ch.meters, ChannelMeters { input_dbu: -100.0, output_dbu: -100.0, ..Default::default() })
    }

    /// One sample of each channel (1 or 2), in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = frame.len().min(2);
        let r = self.rate;
        let k = |t: f64| step_of(t, r);
        let [k_env, k_rms, k_gate_fast, k_gate_norm, k_gate_slow, k_memory] = self.steps;
        let volts = f64::from(VOLTS_PER_UNIT);
        let couple = n == 2 && self.settings.couple;
        let mut v = [0.0f64; 2];
        let mut target = [0.0f64; 2];
        // The detectors and the laws
        for c in 0..n {
            let s = self.settings.channels[if couple { 0 } else { c }];
            let ch = &mut self.channels[c];
            v[c] = f64::from(frame[c]) * volts;
            ch.peaks[0] = ch.peaks[0].max(v[c].abs());
            let side = if s.sc_filter { ch.sc.run(v[c]) } else { v[c] };
            ch.env += k_env * (side.abs() - ch.env);
            target[c] = reduction(db(ch.env / AVERAGE_0DBU) - s.threshold, s.ratio, s.interactive);
        }
        if couple {
            let most = target[0].max(target[1]);
            target = [most; 2];
        }
        for c in 0..n {
            let s = self.settings.channels[if couple { 0 } else { c }];
            let ch = &mut self.channels[c];
            if !s.engaged {
                ch.peaks[1] = ch.peaks[1].max(v[c].abs());
                continue;
            }
            // The expander/gate: true RMS (5 ms), 1:4 under its threshold, opening in 1 ms
            let mut gain_db = 0.0;
            if s.exp_threshold > EXPANDER_OFF {
                ch.exp_rms += k_rms * (v[c] * v[c] - ch.exp_rms);
                let level = 10.0 * log10((ch.exp_rms / (0.7746 * 0.7746)).max(1e-14));
                let under = (s.exp_threshold - level).max(0.0);
                ch.meters.under |= under > 0.0;
                ch.meters.over |= under <= 0.0;
                let want = (3.0 * under).min(60.0);
                let step = if want < ch.exp_gr {
                    k_gate_fast
                } else if s.exp_slow {
                    k_gate_slow
                } else {
                    k_gate_norm
                };
                ch.exp_gr += step * (want - ch.exp_gr);
                gain_db -= ch.exp_gr;
            }
            // The compressor's ballistics: the set times, or AUTO's (the attack quicker and the release slower the
            // deeper the reduction: 20 ms to 2 ms, 0.15 s to 1.5 s with its memory)
            let rising = target[c] > ch.gr;
            let step = if s.auto {
                ch.memory += k_memory * (ch.gr - ch.memory);
                let depth = (ch.memory / 20.0).clamp(0.0, 1.0);
                k(if rising { 0.02 * pow(0.1, depth) } else { 0.15 * pow(10.0, depth) })
            } else {
                let (attack, release) = self.ballistics[if couple { 0 } else { c }];
                if rising { attack } else { release }
            };
            ch.gr += step * (target[c] - ch.gr);
            ch.meters.reduction = ch.meters.reduction.max(ch.gr + ch.exp_gr);
            // (the expander's and the compressor's gains, with OUTPUT, in one power of ten)
            let mut x = v[c] * from_db(gain_db + s.output_db - ch.gr);
            // The enhancer: the band over 3 kHz through a soft curve (its harmonics), added in
            if s.process > 0.0 {
                let band = ch.band.run(x);
                x += 0.08 * s.process.clamp(0.0, 6.0) * SWING * tanh(2.0 * band / SWING);
            }
            let y = rails(x);
            ch.peaks[1] = ch.peaks[1].max(y.abs());
            frame[c] = (y / volts) as f32;
        }
    }
}
