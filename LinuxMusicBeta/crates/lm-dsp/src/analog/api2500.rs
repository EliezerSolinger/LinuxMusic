//! The API 2500 stereo bus compressor (the 2500+'s controls: BLEND/MIX and the output transformer included).
//!
//! What is published, and where it comes from (`docs/analogicos.md`, "API 2500"): API's manuals (the 2500's and the
//! 2500+'s) give the controls, their ranges and steps (THRESH -20 to +20 dBu, ATTACK 30 us to 30 ms in seven steps,
//! RATIO 1.5:1 to infinity in seven, RELEASE six steps and a 50 ms to 3 s variable, make-up 0 to +24 dB, KNEE hard / med /
//! soft, THRUST norm / med / loud, TYPE new (feed forward) / old (feed back), L/R LINK IND or 50 to 100 %, BLEND off /
//! crossfade / parallel with MIX), the block diagram (input 2510 -> three VCAs per channel -> blend -> make-up -> 2520 ->
//! transformer; the sidechain THRUST filter -> RMS detector -> THRESHOLD, ATTACK, RELEASE, RATIO, KNEE -> SHAPE, L/R
//! LINK), THRUST's graphs (the filters in front of the detector) and the knees' graph, the spec sheet (+32 dBu maximum,
//! 120 dB signal to noise, 20 Hz to 50 kHz within 0.5 dB; the 2500's brochure: output clips at +28 dBu). The chips are
//! THAT's: the 2252 RMS detector and the 2180/2181 VCA (their datasheets). The schematic is not published: everything
//! between is our reconstruction, and each piece says so where it is.
//!
//! - **The detector, the 2252** (datasheet): the mean square of its input, averaged exponentially over its time
//!   constant, its output 6.1 mV/dB of the rms level (its 0 V at 0 dBu here; the threshold is read against that). Its
//!   time constant is [`RMS_TIME`] (CT 1.3 uF and IT 6.7 uA: ours, the manual gives none). The detector cannot have an
//!   attack and a release of its own, so ATTACK and RELEASE are an RC (a diode charging, a resistor discharging) on
//!   the control voltage after it, which in volts at 6.1 mV/dB is a one-pole in dB.
//! - **THRUST** (the manual's graphs): the filter before the detector, `spice/api2500-thrust-*.cir`: cascaded lead
//!   stages fitted to the graphs (LOUD 10 dB/decade, -15 dB at 20 Hz to +15 dB at 20 kHz; MED 15 dB/decade below 200 Hz
//!   and above 2 kHz, flat between, within 1.4 dB of the drawn corners).
//! - **KNEE** (the manual's graph, widths read off an unlabelled grid): `spice/api2500-control.cir`, rectifiers whose
//!   thresholds spread over the knee's width (HARD 0, MED 6 dB, SOFT 12 dB).
//! - **TYPE** (the manual): NEW, the detector reads the input; OLD, the output of the VCA, a loop; COMBO (ours, the
//!   brief's third setting): the detector reads a signal at half the reduction (the output of a second VCA at half the
//!   control voltage: the 2181's gain is exponential, so it is the square root of the first's), half way between the
//!   other two in dB. RATIO means the same output slope in each (the loop's gain differs with the topology).
//! - **The VCA** (2181A datasheet): exponential gain, 6.1 mV/dB; its second harmonic from the datasheet's THD (0.0025 %
//!   at 0 dBV unity, 0.018 % at +10 dBV and 15 dB of reduction); GR up to 30 dB (the manual).
//! - **LINK** (manual): each channel keeps its own detector; the control voltages are mixed, at 100 % both channels
//!   get the same gain. SHAPE (the 2500+'s FAST / SLOW / BOTH) is ours: the cross term's own smoothing.
//! - **AUTO make-up** (manual): the gain that keeps +4 dBu coming out at +4 dBu however THRESH and RATIO are set, from the
//!   steady-state reduction of a 1 kHz +4 dBu sine.
//! - **The output** (`spice/api2500-output.cir`, ours): the 2520 as a soft clip at +28 dBu and a 1:1 transformer with a
//!   saturating core, as equations ([`Transformer`]).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{exp, log10};

pub const THRUST_MED_NETLIST: &str = include_str!("../../spice/api2500-thrust-med.cir");
pub const THRUST_LOUD_NETLIST: &str = include_str!("../../spice/api2500-thrust-loud.cir");
pub const CONTROL_NETLIST: &str = include_str!("../../spice/api2500-control.cir");
pub const OUTPUT_NETLIST: &str = include_str!("../../spice/api2500-output.cir");

/// The 2252's and the 2181's control constant (V per dB, the datasheets)
pub const MV_PER_DB: f64 = 0.0061;
/// The 2252's time constant: CT 1.3 uF and IT 6.7 uA: CT 0.0259 / IT (the datasheet's formula; the parts ours)
pub const RMS_TIME: f64 = 1.3e-6 * 0.0259 / 6.7e-6;
/// The meters' detector (the VU's integration, 300 ms to 99 %)
const METER_TIME: f64 = 0.065;
/// 0 dBu squared (volts rms)
const DBU_SQUARED: f64 = 0.7746 * 0.7746;
/// The most gain reduction (dB, the manual: "the compressor can compress up to 30 dB")
pub const MAX_REDUCTION: f64 = 30.0;
/// The effective ratio of INF (the manual: "INF:1 or above 20:1")
pub const INFINITY_RATIO: f64 = 100.0;
/// The 2520's clip (the 2500's brochure: +28 dBu), volts peak
const OUTPUT_SWING: f64 = 27.5;
/// The unit's noise (the spec sheet: 120 dB signal to noise against the +32 dBu maximum: -88 dBu), 20 kHz band
pub const NOISE_DBU: f64 = -88.0;
const NOISE_BAND: f64 = 20000.0;
/// The VCA's second harmonic per volt of peak at unity (2181A: 0.0025 % at 1 V rms), and its growth with reduction
/// (0.018 % at +10 dBV and 15 dB down is 4.5 times the unity figure at that level)
const VCA_SECOND: f64 = 3.5e-5;
const VCA_SECOND_PER_DB: f64 = 0.23;

/// THRUST's stages: (zero, pole) in Hz, and the gain in front, from `spice/api2500-thrust-*.cir`
pub const THRUST_MED: ([(f64, f64); 6], f64) = (
    [(19.6, 45.6), (40.1, 95.4), (63.2, 93.5), (3780.9, 5864.3), (4580.6, 10516.3), (9052.3, 22013.9)],
    0.121_982_382_794_471_2,
);
pub const THRUST_LOUD: ([(f64, f64); 8], f64) = (
    [
        (8.3928, 14.9248),
        (26.5405, 47.1964),
        (83.9284, 149.2481),
        (265.4048, 471.9639),
        (839.2836, 1492.4808),
        (2654.0478, 4719.6386),
        (8392.8361, 14924.8076),
        (26540.478, 47196.3856),
    ],
    0.099_759_077_054_497_3,
);

const MAX_STAGES: usize = 8;

/// THRUST's three positions
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrust {
    Norm,
    Med,
    Loud,
}

/// KNEE's three positions
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knee {
    Hard,
    Med,
    Soft,
}

/// TYPE (and the third setting)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    /// NEW: the detector reads the input
    FeedForward,
    /// OLD: the detector reads the VCA's output
    FeedBack,
    /// Half way between: the detector reads a VCA at half the reduction
    Combo,
}

/// BLEND
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// 100 % compressed
    Off,
    /// X: MIX crossfades dry to compressed
    Crossfade,
    /// ||: the dry at full level, MIX adds the compressed
    Parallel,
}

/// SHAPE, the speed of the link between the channels
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkShape {
    Fast,
    Slow,
    Both,
}

/// The front panel (shared by the two channels)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Api2500Settings {
    /// THRESH (dBu), -20 to +20
    pub threshold_dbu: f64,
    /// RATIO: the output slope's reciprocal above the threshold (1.5 to [`INFINITY_RATIO`])
    pub ratio: f64,
    /// ATTACK and RELEASE (seconds)
    pub attack: f64,
    pub release: f64,
    pub knee: Knee,
    pub thrust: Thrust,
    pub topology: Topology,
    /// L/R LINK: 0 (IND) or 0.5 to 1
    pub link: f64,
    pub link_shape: LinkShape,
    /// MANUAL make-up GAIN in use, and its value (dB, 0 to 24); otherwise the automatic one
    pub manual_gain: bool,
    pub makeup_db: f64,
    pub blend: Blend,
    /// MIX, 0 to 1
    pub mix: f64,
    /// IN: the compression in
    pub compress_in: bool,
    /// BYP: the relay bypass (the input straight to the output)
    pub bypass: bool,
    /// The output transformer (the 2500+'s) in the path
    pub transformer: bool,
}

impl Default for Api2500Settings {
    fn default() -> Self {
        Self {
            threshold_dbu: 0.0,
            ratio: 4.0,
            attack: 0.003,
            release: 0.2,
            knee: Knee::Med,
            thrust: Thrust::Norm,
            topology: Topology::FeedForward,
            link: 1.0,
            link_shape: LinkShape::Slow,
            manual_gain: false,
            makeup_db: 0.0,
            blend: Blend::Off,
            mix: 1.0,
            compress_in: true,
            bypass: false,
            transformer: true,
        }
    }
}

/// The knee's curve (dB of compression at @p over dB of the detector above the threshold): the sum of four (one for
/// HARD) rectifiers' slopes, each 1/n, their thresholds spread over the width ([`spice/api2500-control.cir`])
#[inline]
pub fn knee_db(knee: Knee, over: f64) -> f64 {
    let (n, width) = match knee {
        Knee::Hard => return over.max(0.0),
        Knee::Med => (4, 6.0),
        Knee::Soft => (4, 12.0),
    };
    if over <= -0.5 * width {
        return 0.0;
    }
    if over >= 0.5 * width {
        return over;
    }
    let mut sum = 0.0;
    for k in 0..n {
        let t = -0.5 * width + width * (k as f64 + 0.5) / n as f64;
        sum += (over - t).max(0.0);
    }
    sum / n as f64
}

/// What RATIO means for the control: the compression is [`control_slope`] times the knee's curve, so that the output
/// rises 1 dB per `ratio` dB of the input above the threshold in each topology
pub fn control_slope(ratio: f64, topology: Topology) -> f64 {
    let r = ratio.max(1.0);
    match topology {
        Topology::FeedForward => (r - 1.0) / r,
        Topology::FeedBack => r - 1.0,
        Topology::Combo => 2.0 * (r - 1.0) / (r + 1.0),
    }
}

/// The 2252's input after the topology: dB the detector's level differs from the input's at a reduction of @p gr dB
#[inline]
fn detector_shift(topology: Topology, gr: f64) -> f64 {
    match topology {
        Topology::FeedForward => 0.0,
        Topology::FeedBack => -gr,
        Topology::Combo => -0.5 * gr,
    }
}

/// THRUST's gain (dB) at @p hz, the analog stages' (what the circuit gives, `spice/api2500-thrust-*.cir`)
pub fn thrust_response_db(thrust: Thrust, hz: f64) -> f64 {
    let (stages, gain): (&[(f64, f64)], f64) = match thrust {
        Thrust::Norm => return 0.0,
        Thrust::Med => (&THRUST_MED.0, THRUST_MED.1),
        Thrust::Loud => (&THRUST_LOUD.0, THRUST_LOUD.1),
    };
    let mut power = gain * gain;
    for (z, p) in stages {
        power *= (1.0 + (hz / z) * (hz / z)) / (1.0 + (hz / p) * (hz / p));
    }
    10.0 * log10(power)
}

/// The gain reduction (dB) a steady sine at @p level_dbu (rms, 1 kHz) settles at, in the reference unit: for the auto
/// make-up and the tests
pub fn steady_reduction_db(s: &Api2500Settings, level_dbu: f64) -> f64 {
    let base = level_dbu + thrust_response_db(s.thrust, 1000.0) - s.threshold_dbu;
    let k = control_slope(s.ratio, s.topology);
    let f = |gr: f64| gr - k * knee_db(s.knee, base + detector_shift(s.topology, gr));
    if f(MAX_REDUCTION) <= 0.0 {
        return MAX_REDUCTION;
    }
    let (mut lo, mut hi) = (0.0, MAX_REDUCTION);
    if f(lo) >= 0.0 {
        return 0.0;
    }
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if f(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// THRUST: the stages as bilinear sections, each prewarped at its own geometric mean (capped under Nyquist)
#[derive(Clone, Copy, Debug)]
struct ThrustFilter {
    /// (b0, b1, a1) per stage
    stages: [[f64; 3]; MAX_STAGES],
    count: usize,
    gain: f64,
}

impl ThrustFilter {
    const NORM: Self = Self { stages: [[0.0; 3]; MAX_STAGES], count: 0, gain: 1.0 };

    fn new(thrust: Thrust, rate: f64) -> Self {
        let (stages, gain): (&[(f64, f64)], f64) = match thrust {
            Thrust::Norm => return Self::NORM,
            Thrust::Med => (&THRUST_MED.0, THRUST_MED.1),
            Thrust::Loud => (&THRUST_LOUD.0, THRUST_LOUD.1),
        };
        let mut f = Self { stages: [[0.0; 3]; MAX_STAGES], count: stages.len(), gain };
        for (i, (z, p)) in stages.iter().enumerate() {
            let reference = (z * p).sqrt().min(0.4 * rate);
            let c =
                2.0 * core::f64::consts::PI * reference / crate::math::tan(core::f64::consts::PI * reference / rate);
            let zw = 2.0 * core::f64::consts::PI * z;
            let pw = 2.0 * core::f64::consts::PI * p;
            let den = 1.0 + c / pw;
            f.stages[i] = [(1.0 + c / zw) / den, (1.0 - c / zw) / den, (1.0 - c / pw) / den];
        }
        f
    }
}

/// THRUST's gain (dB) at @p hz as the discrete filter at @p rate plays it
pub fn thrust_discrete_response_db(thrust: Thrust, rate: f64, hz: f64) -> f64 {
    let f = ThrustFilter::new(thrust, rate);
    let w = 2.0 * core::f64::consts::PI * hz / rate;
    let (c, s) = (crate::math::cos(w), crate::math::sin(w));
    let mut power = f.gain * f.gain;
    for [b0, b1, a1] in f.stages.iter().take(f.count) {
        // |b0 + b1 e^-jw|^2 / |1 + a1 e^-jw|^2
        let num = b0 * b0 + b1 * b1 + 2.0 * b0 * b1 * c;
        let den = 1.0 + a1 * a1 + 2.0 * a1 * c;
        power *= num / den;
        let _ = s;
    }
    10.0 * log10(power)
}

/// One channel's THRUST filter state
#[derive(Clone, Copy, Debug, Default)]
struct ThrustState([f64; MAX_STAGES]);

impl ThrustState {
    #[inline]
    fn run(&mut self, f: &ThrustFilter, x: f64) -> f64 {
        let mut x = x * f.gain;
        for (s, [b0, b1, a1]) in self.0.iter_mut().zip(f.stages.iter()).take(f.count) {
            let y = b0 * x + *s;
            *s = b1 * x - a1 * y;
            x = y;
        }
        x
    }
}

/// The 2252: the mean square averaged exponentially, its level in dB re 0 dBu
#[derive(Clone, Copy, Debug)]
struct Rms {
    mean_square: f64,
    coefficient: f64,
}

impl Rms {
    fn new(seconds: f64, rate: f64) -> Self {
        Self { mean_square: 0.0, coefficient: 1.0 - exp(-1.0 / (seconds * rate)) }
    }

    /// One sample (volts in), the level (dBu)
    #[inline]
    fn step(&mut self, v: f64) -> f64 {
        self.mean_square += self.coefficient * (v * v - self.mean_square);
        self.level()
    }

    fn level(&self) -> f64 {
        10.0 * log10((self.mean_square / DBU_SQUARED).max(1e-14))
    }
}

/// The output transformer, 1:1, as equations (`spice/api2500-output.cir`): the flux across the primary (the integral
/// of the voltage), the magnetizing current it makes (linear plus the cube the circuit's `CORE` element gives), and
/// that current's drop across the amplifier's and the winding's resistance
#[derive(Clone, Copy, Debug)]
pub struct Transformer {
    flux: f64,
    dt: f64,
}

/// The source's resistance (the amplifier's build-out and the winding), the primary's inductance, the core's
/// saturation flux and the load (the circuit's values)
pub const TRANSFORMER_SOURCE: f64 = 40.0;
pub const TRANSFORMER_INDUCTANCE: f64 = 2.0;
pub const TRANSFORMER_SATURATION: f64 = 0.35;
pub const TRANSFORMER_LOAD: f64 = 10e3;

impl Transformer {
    pub fn new(sample_rate: f64) -> Self {
        Self { flux: 0.0, dt: 1.0 / sample_rate }
    }

    pub fn reset(&mut self) {
        self.flux = 0.0;
    }

    /// One sample: the amplifier's voltage in, the secondary's out
    #[inline]
    pub fn run(&mut self, v_in: f64) -> f64 {
        let f = self.flux;
        let magnetizing =
            f / TRANSFORMER_INDUCTANCE * (1.0 + f * f / (TRANSFORMER_SATURATION * TRANSFORMER_SATURATION));
        let v = (v_in - TRANSFORMER_SOURCE * magnetizing) / (1.0 + TRANSFORMER_SOURCE / TRANSFORMER_LOAD);
        self.flux += self.dt * v;
        v
    }
}

/// A unit's own parts: each channel's threshold offset (dB) and its time constants' factor
#[derive(Clone, Copy, Debug)]
struct Parts {
    threshold_db: f64,
    times: f64,
}

impl Parts {
    fn drawn(seed: u64, i: u64) -> Self {
        let draw = |k: u64| {
            let mut z = seed ^ i.wrapping_mul(0x2500_2252_2181) ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        Self { threshold_db: 0.5 * draw(1), times: 1.0 + 0.05 * draw(2) }
    }
}

/// What the settings and the rate fix (computed when they change, not at each sample)
#[derive(Clone, Copy, Debug)]
struct Derived {
    thrust: ThrustFilter,
    slope: f64,
    attack: f64,
    release: f64,
    /// The cross-link term's smoothing and its gain
    cross: f64,
    cross_scale: f64,
    /// The compressed path's make-up (linear)
    makeup: f64,
    makeup_db: f64,
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    thrust: ThrustState,
    rms: Rms,
    /// The control (dB of reduction) after ATTACK / RELEASE: this channel's own, and what it uses (linked)
    own: f64,
    used: f64,
    /// The cross term's smoothed value
    cross: f64,
    /// The VCA's gain of the last sample (what the feedback detector reads), and the half-way VCA's (its square root:
    /// what the combo's detector reads)
    gain: f64,
    gain_half: f64,
    /// IN's smoothing: 1 when in
    in_amount: f64,
    meters: [Rms; 2],
    /// The detector's level over the threshold (dB) of the last sample
    over: f64,
    transformer: Transformer,
}

/// An API 2500: one channel, or the stereo pair
#[derive(Debug)]
pub struct Api2500 {
    rate: f64,
    channels: Vec<Channel>,
    parts: Vec<Parts>,
    noise: Vec<super::noise::Noise>,
    noise_sigma: f64,
    settings: Api2500Settings,
    derived: Derived,
    thrust_filters: [ThrustFilter; 3],
    in_coefficient: f64,
}

impl Api2500 {
    /// @p channels (1 or 2) of the unit whose seed is @p unit (`None`: the reference unit). Allocates: never on the
    /// audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let rms = Rms::new(RMS_TIME, sample_rate);
        let channel = Channel {
            thrust: ThrustState::default(),
            rms,
            own: 0.0,
            used: 0.0,
            cross: 0.0,
            gain: 1.0,
            gain_half: 1.0,
            in_amount: 1.0,
            meters: [Rms::new(METER_TIME, sample_rate); 2],
            over: -100.0,
            transformer: Transformer::new(sample_rate),
        };
        let parts = (0..n as u64)
            .map(|i| match unit {
                Some(seed) => Parts::drawn(seed, i),
                None => Parts { threshold_db: 0.0, times: 1.0 },
            })
            .collect();
        let noise = (0..n as u64)
            .map(|i| {
                super::noise::Noise::new(unit.unwrap_or(0x2500) ^ super::noise::SALT ^ i.wrapping_mul(0x9e37_79b9))
            })
            .collect();
        let thrust_filters = [
            ThrustFilter::NORM,
            ThrustFilter::new(Thrust::Med, sample_rate),
            ThrustFilter::new(Thrust::Loud, sample_rate),
        ];
        let mut u = Self {
            rate: sample_rate,
            channels: vec![channel; n],
            parts,
            noise,
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
            settings: Api2500Settings::default(),
            derived: Derived {
                thrust: ThrustFilter::NORM,
                slope: 0.0,
                attack: 0.0,
                release: 0.0,
                cross: 0.0,
                cross_scale: 1.0,
                makeup: 1.0,
                makeup_db: 0.0,
            },
            thrust_filters,
            in_coefficient: 1.0 - exp(-1.0 / (0.005 * sample_rate)),
        };
        u.derive();
        u
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn set(&mut self, s: &Api2500Settings) {
        if *s != self.settings {
            self.settings = *s;
            self.derive();
        }
    }

    fn derive(&mut self) {
        let s = self.settings;
        let coefficient = |seconds: f64| 1.0 - exp(-1.0 / (seconds.max(1e-6) * self.rate));
        self.derived.thrust = match s.thrust {
            Thrust::Norm => self.thrust_filters[0],
            Thrust::Med => self.thrust_filters[1],
            Thrust::Loud => self.thrust_filters[2],
        };
        self.derived.slope = control_slope(s.ratio, s.topology);
        self.derived.attack = coefficient(s.attack);
        self.derived.release = coefficient(s.release);
        let (cross_time, scale) = match s.link_shape {
            LinkShape::Fast => (0.001, 1.0),
            LinkShape::Slow => (0.03, 1.0),
            LinkShape::Both => (0.03, 0.5),
        };
        self.derived.cross = coefficient(cross_time);
        self.derived.cross_scale = scale;
        let auto = steady_reduction_db(&s, 4.0).clamp(0.0, 24.0);
        let db = if s.manual_gain { s.makeup_db.clamp(0.0, 24.0) } else { auto };
        self.derived.makeup_db = db;
        self.derived.makeup = exp(db * core::f64::consts::LN_10 / 20.0);
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        for c in &mut self.channels {
            c.thrust = ThrustState::default();
            c.rms.mean_square = 0.0;
            c.own = 0.0;
            c.used = 0.0;
            c.cross = 0.0;
            c.gain = 1.0;
            c.gain_half = 1.0;
            c.in_amount = 1.0;
            c.meters.iter_mut().for_each(|m| m.mean_square = 0.0);
            c.over = -100.0;
            c.transformer.reset();
        }
    }

    /// The make-up gain in use (dB)
    pub fn makeup_db(&self) -> f64 {
        self.derived.makeup_db
    }

    /// The gain reduction channel @p c's meter reads (dB, positive)
    pub fn reduction(&self, c: usize) -> f64 {
        let ch = &self.channels[c.min(self.channels.len() - 1)];
        (ch.used * ch.in_amount).max(0.0)
    }

    /// Channel @p c's levels (dBu, rms, the meter's detector): input and output
    pub fn levels(&self, c: usize) -> [f64; 2] {
        self.channels[c.min(self.channels.len() - 1)].meters.map(|m| m.level())
    }

    /// Whether channel @p c's detector is over the threshold (the red LED)
    pub fn over(&self, c: usize) -> bool {
        self.channels[c.min(self.channels.len() - 1)].over > 0.0
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.len().min(frame.len());
        let s = self.settings;
        let d = self.derived;
        let volts: [f64; 2] = [0, 1].map(|c| f64::from(frame[c.min(n - 1)]) * f64::from(VOLTS_PER_UNIT));
        if s.bypass {
            for (c, x) in frame.iter_mut().enumerate().take(n) {
                let ch = &mut self.channels[c];
                ch.meters[0].step(volts[c]);
                ch.meters[1].step(volts[c]);
                *x = (volts[c] / f64::from(VOLTS_PER_UNIT)) as f32;
            }
            return;
        }
        // The detectors and the controls, each channel's own
        let in_target = if s.compress_in { 1.0 } else { 0.0 };
        for c in 0..n {
            let ch = &mut self.channels[c];
            let parts = self.parts[c];
            let v = volts[c];
            ch.in_amount += self.in_coefficient * (in_target - ch.in_amount);
            let detector = match s.topology {
                Topology::FeedForward => v,
                Topology::FeedBack => ch.gain * v,
                Topology::Combo => ch.gain_half * v,
            };
            let level = ch.rms.step(ch.thrust.run(&d.thrust, detector));
            let over = level - s.threshold_dbu - parts.threshold_db;
            ch.over = over;
            let target = (d.slope * knee_db(s.knee, over)).min(MAX_REDUCTION);
            let coefficient = if target > ch.own { d.attack } else { d.release };
            ch.own += coefficient / parts.times * (target - ch.own);
        }
        // LINK: the control voltages mixed (the cross term, smoothed by SHAPE)
        if n == 2 && s.link > 0.0 {
            let half = 0.5 * s.link;
            let (a, b) = (self.channels[0].own, self.channels[1].own);
            self.channels[0].cross += d.cross * (b - self.channels[0].cross);
            self.channels[1].cross += d.cross * (a - self.channels[1].cross);
            let (xa, xb) = (self.channels[0].cross, self.channels[1].cross);
            let k = d.cross_scale;
            self.channels[0].used = a + half * (k * xa - a);
            self.channels[1].used = b + half * (k * xb - b);
        } else {
            for ch in &mut self.channels {
                ch.used = ch.own;
            }
        }
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let ch = &mut self.channels[c];
            let v = volts[c];
            let gr = (ch.used * ch.in_amount).clamp(0.0, MAX_REDUCTION);
            let g = exp(-gr * (core::f64::consts::LN_10 / 20.0));
            ch.gain = g;
            ch.gain_half = exp(-0.5 * gr * (core::f64::consts::LN_10 / 20.0));
            // The VCAs (their second harmonic grows with the reduction), then the make-up on the compressed path
            let h2 = VCA_SECOND * (1.0 + VCA_SECOND_PER_DB * gr);
            let vca = g * (v + h2 * v * v);
            let makeup = 1.0 + ch.in_amount * (d.makeup - 1.0);
            let wet = vca * makeup;
            let mixed = match s.blend {
                Blend::Off => wet,
                Blend::Crossfade => (1.0 - s.mix) * v + s.mix * wet,
                Blend::Parallel => v + s.mix * wet,
            };
            // The 2520's swing, then the transformer
            let driven = super::dyn_fast::clip8(mixed, OUTPUT_SWING);
            let y = if s.transformer { ch.transformer.run(driven) } else { driven };
            ch.meters[0].step(v);
            ch.meters[1].step(y);
            let y = y + self.noise[c].sample() * self.noise_sigma;
            *x = (y / f64::from(VOLTS_PER_UNIT)) as f32;
        }
    }
}
