//! Black Box Analog Design HG-2 (`lm_dsp::analog::bad_hg2`): the stereo mix-bus harmonic generator. Tubes and
//! transformers in a signal path the maker's manual describes, modeled by equations (no netlist).
//!
//! # Engine API (for the plugin)
//!
//! - [`Hg2::new`]`(rate, channels)`: `channels` 1 or 2 (the unit is stereo: one path per side, each with its own trim).
//!   Builds the shaper tables and the filters: allocates, never on the audio thread.
//! - [`Hg2::set`]`(&`[`Hg2Settings`]`)`: cheap when nothing changed (the filters are recomputed only on change).
//! - [`Hg2::process`]`(&mut [f32])`: one frame (1 or 2 samples), in place. A sample of 1.0 is full scale (0 dBFS).
//!   No allocation, no libm on the audio path (exp/sin/cos only in `set`; the tables carry the tubes and transformers).
//! - [`Hg2::vu_db`]: the VU reading per side (dBFS, 300 ms), for the meter.
//!
//! # What the manual says (Black Box Analog Design, HG-2 manual rev 3.6 and the rev of Feb 2016)
//!
//! Read: the signal path is the input transformers, then the PENTODE gain stage, then the TRIODE gain stage, then a
//! passive OUTPUT attenuation, then a pair of output transformers. A parallel path splits off the input transformers into
//! a pair of 12AT7 (rev 3.6) or 12AX7 (rev Feb 2016) tubes; the SATURATION knob mixes that path into the dry signal
//! before the PENTODE; the IN/OUT switch engages the path. SAT. FREQ (Low / Flat / High) filters what enters that path
//! (Low: "only the low mid and bass", High: "only the high mid and high frequencies"). ALT TUBE selects a second set of
//! tubes "voiced slightly more aggressively". AIR is "a gentle high frequency lift that begins around 10 kHz and gently
//! increases as it approaches 20 kHz", inserted at the TRIODE stage. TRIM is left/right, about 0.4 dB in total. The
//! meter has VU, VU/Peak and Center modes. The product page names the pentode as a 6U8A; the triode is not named; the
//! transformers are "custom" (the Feb 2016 manual says Cinemag output transformers). Unity: SATURATION off, PENTODE and
//! TRIODE at noon, output "until levels match when bypassed".
//!
//! # What is not published, and what is ours
//!
//! No schematic, no block diagram with values, no gain range in dB, no frequency response, no THD, no noise and no
//! level spec are published (the manual's calibration section gives the adjustments, not the numbers). So this is a
//! BLOCK-DIAGRAM RECONSTRUCTION: no `spice/` reference exists for it, and the A/B tests are against the reconstruction's
//! own intended behaviour (the manual's statements), not against a circuit. Everything below that is a number is ours:
//!
//! - **Gains**: PENTODE 0 to +14 dB, TRIODE 0 to +12 dB, OUTPUT -24 to 0 dB (linear in the dial's dB). SATURATION: the
//!   mix is the dial squared.
//! - **Stages** (changed 2026-12-15; the earlier curves were `knee(z + a z|z|)`, an ODD function that made no even
//!   harmonic at all, while the manual says the PENTODE makes "even order" harmonics and the TRIODE "third order"):
//!   each is `R * S(G * x / R)`, where `S` is the STATIC TRANSFER CURVE of a real tube stage, AC coupled, scaled to unit
//!   small-signal gain (so the levels at low drive are what they were) and with z = 1 where its slope has fallen to half.
//!   The curve is made once per process in `Tables::new` by solving the stage's circuit (the desk's `TubeModel` with the
//!   Koren triodes, and for the pentode the same equations in `circuit/devices.rs`) over the table's grid voltages, so the
//!   audio path is the same table lookup as before (no libm, no allocation). The tubes:
//!   - PENTODE: the manual names the 6U8A. Model `6U8A_P` (fitted to GE's and TungSol's operating points, see
//!     `tests/tube_6u8a.rs`; no plate curves were published, the shape is Koren's with exponent 1.5), at 250 V, screen 110 V,
//!     cathode 68 ohm (-0.92 V grid bias, the TungSol sheet's point), plate load 10 k with a 1 M coupling. Its curve is
//!     asymmetric: 2nd harmonic -50 dB at -40 dBFS in, -43 dB at -30, -23 dB at -20 (H3 -77, -54, -24): even-led until it
//!     clips.
//!   - TRIODE: the manual does not name the tube (DEDUCED: a 12AX7, the manual's parallel-path tube, biased HOT: 300 V,
//!     100 k, 330 ohm cathode, so it clips on both sides alike and its 3rd harmonic leads: "third order, grittier" is what the
//!     manual says). Series with the pentode ("the pentode drive also pushes the triode harder"): both at 10, -40 dBFS in:
//!     H2 -64, H3 -47.
//!   - Parallel path: 12AX7 at 250 V, 100 k, 1.5 k (the 2016 manual's tube; rev 3.6 says 12AT7); ALT TUBE is the same tube
//!     biased cold (2.7 k): more asymmetric, more 2nd harmonic (-38 against -46 dB at -30 dBFS with SATURATION 10).
//!   Calibration: not fitted to a measurement of the unit (none is published); the numbers are the tube equations'
//!   at those biases. They land where tube stages do: a triode stage at 0.3 of its headroom has H2 about -33 dB, H3 about
//!   -60 dB. The rails keep the old peak levels: each table's output peaks, on average over its two sides, at the old
//!   curves' peak (pentode 1.2, triode 0.77, parallel 0.8). A 3 Hz one-pole high-pass after the pentode and a 2 Hz one after
//!   the output iron take out the DC an asymmetric curve makes (the stage is AC coupled; the iron's odd residual of an
//!   asymmetric wave has a DC of its own); the other paths already had one (the output transformer's 8 Hz, the parallel
//!   path's 20 Hz). DC at the output stays below -115 dBFS at hot levels.
//! - **Transformers**: a 1-pole high-pass at 15 Hz (input) and 8 Hz (output), a second-order low-pass at 60 kHz (input) and
//!   50 kHz (output). The iron is a residual on the low band only: the band below 120 Hz goes through `tanh` with a
//!   knee (3.0 input, 1.6 output) and the residual `tanh(z) - z` is added back, so bass saturates first and the mids
//!   stay clean (ours, from the manual's "custom transformers" and "harmonic enhancement"; no measurement).
//! - **SAT. FREQ**: Low is a second-order low-pass at 700 Hz, High a second-order high-pass at 1.5 kHz, Q 0.707 (ours).
//! - **AIR**: a high shelf at 10 kHz, +4 dB, slope 1 (ours, the manual's "gentle lift").
//! - **Meter**: VU, the 300 ms rectified-square one-pole (the manual's VU mode); the other modes are display only.
//!
//! The sound is the same for the meter modes (the manual's modes are the display's). No wet/dry mix exists on the unit
//! (none is in the manual, so none is in the plugin).

use crate::circuit::devices::{Pentode, PENTODES};
use crate::math::{cos, exp, pow, sin, tanh};
use crate::tube::{Triode, TubeCircuit, TubeModel};

/// The shaper tables cover z in [-DOMAIN, DOMAIN]: beyond it the curves are at their rails.
const DOMAIN: f64 = 4.0;
/// The table steps over the domain
const STEPS: usize = 2048;
/// The rails (the output's maximum in units of full scale) of the pentode, triode and 12AT7 stages
const PEAK_PENTODE: f64 = 1.2;
const PEAK_TRIODE: f64 = 0.77;
const PEAK_12AX7: f64 = 0.8;
/// The transformers' knees (the residual's `tanh` knee, full scale) and the band they saturate in (Hz)
const KNEE_IN: f64 = 3.0;
const KNEE_OUT: f64 = 1.6;
const LF_BAND_HZ: f64 = 120.0;
/// The input transformer's high-pass (Hz), the output transformer's (Hz), the low-passes (Hz)
const IN_HP_HZ: f64 = 15.0;
const OUT_HP_HZ: f64 = 8.0;
const IN_LP_HZ: f64 = 60000.0;
const OUT_LP_HZ: f64 = 50000.0;
/// The parallel path's filters (Hz) and the AIR shelf (Hz, dB)
const SAT_LOW_HZ: f64 = 700.0;
const SAT_HIGH_HZ: f64 = 1500.0;
const AIR_HZ: f64 = 10000.0;
const AIR_DB: f64 = 4.0;
/// The gains (dB at the dial's full sweep), the output's range (dB)
const PENTODE_DB: f64 = 14.0;
const TRIODE_DB: f64 = 12.0;
const OUTPUT_MIN_DB: f64 = -24.0;
/// The alt tube's extra drive (dB)
const ALT_DB: f64 = 6.0;
/// The calibration shelf's corner (Hz)
const CALIB_HZ: f64 = 6000.0;
/// The VU's time constant (s)
const VU_TIME: f64 = 0.3;

/// SAT. FREQ: what enters the parallel path
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SatFreq {
    Low,
    Flat,
    High,
}

/// The HG-2 MS's SAT. FREQ filter types (the plain HG-2 does not use them)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SatShape {
    Flat,
    HighPass,
    LowPass,
    BandPass,
    BandStop,
}

/// What the HG-2 MS adds to one channel's engine (see `bad_hg2ms`); `None` in [`Hg2::set_ext`] is the plain HG-2
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hg2Ext {
    /// The parallel path's filter: the type, the corner or centre (Hz), the Q of the band types, the slope of the
    /// high-pass and low-pass in 6 dB/octave steps (1 to 5)
    pub shape: SatShape,
    pub hz: f64,
    pub q: f64,
    pub order: usize,
    /// DENSITY: gain into the pentode, undone after the triode (dB)
    pub drive_db: f64,
    /// CALIBRATION: the high-frequency shelf of the hardware's internal trim (dB)
    pub calibration_db: f64,
    /// TMT: the component tolerances of this channel number (dB on the pentode, triode and parallel path)
    pub pentode_tol_db: f64,
    pub triode_tol_db: f64,
    pub sat_tol_db: f64,
    /// SOLO: only the saturated part is heard
    pub solo_sat: bool,
}

/// The front panel. The knobs are fractions of their sweep (0 to 1; the noon position is 0.5); the trims are dB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hg2Settings {
    /// TRIM left and right (dB, -0.2 to +0.2)
    pub trim_db: [f64; 2],
    /// IN/OUT: the parallel path engaged
    pub sat_on: bool,
    /// SATURATION (0 to 1)
    pub saturation: f64,
    /// SAT. FREQ
    pub sat_freq: SatFreq,
    /// ALT TUBE: the aggressive set of the parallel path's tubes
    pub alt: bool,
    /// PENTODE gain (0 to 1)
    pub pentode: f64,
    /// TRIODE gain (0 to 1)
    pub triode: f64,
    /// AIR
    pub air: bool,
    /// AIR AMOUNT: the lift above 10 kHz when AIR is in (dB, 0 to 12); the hardware's is fixed at [`AIR_DB`] (4 dB), and
    /// so is the default.
    pub air_amount: f64,
    /// OUTPUT attenuation (0 to 1, 1 is unity)
    pub output: f64,
}

impl Default for Hg2Settings {
    /// The manual's neutral setting: PENTODE at 12 o'clock, TRIODE at 10 to 11 o'clock, parallel path off, AIR off
    fn default() -> Self {
        Self {
            trim_db: [0.0; 2],
            sat_on: false,
            saturation: 0.0,
            sat_freq: SatFreq::Flat,
            alt: false,
            pentode: 0.5,
            triode: 0.4,
            air: false,
            air_amount: AIR_DB,
            output: 0.6,
        }
    }
}

/// A shaper: a table of a curve over [-DOMAIN, DOMAIN], linear between the steps
#[derive(Debug)]
struct Shaper {
    tab: Vec<f64>,
    /// The rail the stage uses with this table: its nominal output peak over the table's own (mean) peak
    rail: f64,
}

impl Shaper {
    fn new(f: impl Fn(f64) -> f64) -> Self {
        let tab = (0..=STEPS)
            .map(|i| f(-DOMAIN + 2.0 * DOMAIN * i as f64 / STEPS as f64))
            .collect();
        Self { tab, rail: 1.0 }
    }

    /// A table of a tube stage's measured curve: its output peaks at @p peak (units of full scale) on average over
    /// the two sides, whatever the tube's own swing
    fn tube(f: impl Fn(f64) -> f64, peak: f64) -> Self {
        let mut s = Self::new(f);
        let mean = 0.5 * (s.tab[STEPS].abs() + s.tab[0].abs());
        s.rail = peak / mean;
        s
    }

    #[inline]
    fn eval(&self, z: f64) -> f64 {
        let p = (z + DOMAIN) * (STEPS as f64 / (2.0 * DOMAIN));
        if !(p > 0.0) {
            return self.tab[0];
        }
        if p >= STEPS as f64 {
            return self.tab[STEPS];
        }
        let i = p as usize;
        let f = p - i as f64;
        self.tab[i] + f * (self.tab[i + 1] - self.tab[i])
    }
}

/// The stages' tube circuits (see the module header: which tubes, biases and loads, and what is deduced)
/// The stages' coupling high-pass (Hz): the DC of an even curve out, nothing audible lost (the transformers' are at 8 and 15 Hz)
const STAGE_HP_HZ: f64 = 3.0;
const SUPPLY: f64 = 250.0;
const COUPLING_LOAD: f64 = 1e6;

fn bisect(f: impl Fn(f64) -> f64, mut low: f64, mut high: f64) -> f64 {
    for _ in 0..44 {
        let mid = 0.5 * (low + high);
        if f(mid) < 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    0.5 * (low + high)
}

/// The curve of a tube stage for the shaper: @p plate maps the grid's AC voltage to the plate's AC voltage (the AC
/// coupled stage's static transfer). Normalised to unit small-signal gain, and with z = 1 at the input where the slope
/// has fallen to half (the stage's "headroom"), so it is the same kind of axis as the old curves. The DC the even
/// part makes is left in (the stage's output high-pass takes it out)
fn stage_curve(plate: impl Fn(f64) -> f64) -> impl Fn(f64) -> f64 {
    let step = 1e-3;
    let gain = (plate(step) - plate(-step)) / (2.0 * step);
    let clips_at = |direction: f64| {
        let d = 0.02;
        let mut v = d;
        let mut here = plate(direction * v);
        while v < 20.0 {
            let next = plate(direction * (v + d));
            if ((next - here) / (direction * d)).abs() < 0.5 * gain.abs() {
                return v;
            }
            here = next;
            v += d;
        }
        20.0
    };
    let vref = clips_at(1.0).min(clips_at(-1.0));
    move |z| plate(z * vref) / (gain * vref)
}

/// A triode stage's plate AC voltage (12AT7 or 12AX7: Koren's parameters from the desk's gain stage), at the grid's
/// AC voltage: the model's own load line, grid current and bias
fn triode_stage(tube: Triode, supply: f64, plate_resistor: f64, cathode_resistor: f64) -> impl Fn(f64) -> f64 {
    let model = TubeModel::new(TubeCircuit::new(tube, supply, plate_resistor, cathode_resistor, 22e-6));
    move |v| f64::from(model.at(v as f32).plate)
}

/// A pentode stage's plate AC voltage at the grid's AC voltage: screen fixed (bypassed), cathode bypassed, the grid
/// biased at @p bias and the plate on its load line through the coupling (the same solution as the triode's)
fn pentode_stage(tube: Pentode, screen: f64, bias: f64, plate_resistor: f64) -> impl Fn(f64) -> f64 {
    let load = plate_resistor * COUPLING_LOAD / (plate_resistor + COUPLING_LOAD);
    let i0 = bisect(|i| i - tube.currents(bias, screen, SUPPLY - i * plate_resistor).plate, 0.0, SUPPLY / plate_resistor);
    let v0 = SUPPLY - i0 * plate_resistor;
    move |input| {
        // A 68 k stopper with the grid's own current limits the positive swing
        let stopper = 68e3;
        let grid = bisect(
            |g| g + stopper * tube.currents(g - 0.0 + bias, screen, v0).grid - (input + bias),
            (input + bias).min(bias) - 2.0,
            input + bias,
        );
        let vp = bisect(|v| v - v0 + load * (tube.currents(grid, screen, v).plate - i0), 0.0, v0 + load * i0);
        vp - v0
    }
}

/// The curves, as tables over z = G x / R
#[derive(Debug)]
struct Tables {
    pentode: Shaper,
    triode: Shaper,
    tube12: Shaper,
    tube12_alt: Shaper,
    /// tanh(z) - z: the transformers' residual on the low band
    residual: Shaper,
}

impl Tables {
    /// The tables, built once for the process (they take some milliseconds: the stages' circuits are solved for them)
    fn shared() -> &'static Tables {
        static TABLES: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
        TABLES.get_or_init(Tables::new)
    }

    fn new() -> Self {
        let find = |name: &str| PENTODES.iter().find(|p| p.0 == name).expect("pentode").1;
        // Each curve solves its tube's circuit over its table (the triodes' models take about 120 ms each): side by side
        std::thread::scope(|scope| {
            let triode = scope.spawn(|| Shaper::tube(stage_curve(triode_stage(AX7, 300.0, 100e3, 330.0)), PEAK_TRIODE));
            let tube12 = scope.spawn(|| Shaper::tube(stage_curve(triode_stage(AX7, SUPPLY, 100e3, 1.5e3)), PEAK_12AX7));
            let tube12_alt = scope.spawn(|| Shaper::tube(stage_curve(triode_stage(AX7, SUPPLY, 100e3, 2.7e3)), PEAK_12AX7));
            let pentode = Shaper::tube(stage_curve(pentode_stage(find("6U8A_P"), 110.0, -0.92, 10e3)), PEAK_PENTODE);
            Self {
                pentode,
                triode: triode.join().expect("the triode's curve"),
                tube12: tube12.join().expect("the parallel path's curve"),
                tube12_alt: tube12_alt.join().expect("the alt curve"),
            residual: Shaper::new(|z| tanh(z) - z),
            }
        })
    }
}

const AX7: Triode = Triode { mu: 100.0, ex: 1.4, kg1: 1060.0, kp: 600.0, kvb: 300.0, grid_to_plate: 1.7e-12, grid_to_cathode: 1.6e-12 };

/// A second-order section (direct form I, normalised), in f64
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    fn bypass() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }

    fn set(&mut self, b: [f64; 3], a: [f64; 3]) {
        let a0 = a[0];
        self.b0 = b[0] / a0;
        self.b1 = b[1] / a0;
        self.b2 = b[2] / a0;
        self.a1 = a[1] / a0;
        self.a2 = a[2] / a0;
    }

    /// The corners are kept below 0.45 of the rate: a 60 kHz corner at 44.1 kHz would be unstable
    fn lowpass(&mut self, rate: f64, hz: f64, q: f64) {
        let w = 2.0 * std::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let al = s / (2.0 * q);
        self.set([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]);
    }

    fn highpass(&mut self, rate: f64, hz: f64, q: f64) {
        let w = 2.0 * std::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let al = s / (2.0 * q);
        self.set([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]);
    }

    /// RBJ band-pass, constant 0 dB peak
    fn bandpass(&mut self, rate: f64, hz: f64, q: f64) {
        let w = 2.0 * std::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let al = s / (2.0 * q);
        self.set([al, 0.0, -al], [1.0 + al, -2.0 * c, 1.0 - al]);
    }

    /// RBJ notch
    fn notch(&mut self, rate: f64, hz: f64, q: f64) {
        let w = 2.0 * std::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let al = s / (2.0 * q);
        self.set([1.0, -2.0 * c, 1.0], [1.0 + al, -2.0 * c, 1.0 - al]);
    }

    /// A first-order section (bilinear, prewarped) in biquad form
    fn first_order(&mut self, rate: f64, hz: f64, high: bool) {
        let k = crate::math::tan(std::f64::consts::PI * hz.min(0.45 * rate) / rate);
        let a0 = 1.0 + k;
        if high {
            self.set([1.0, -1.0, 0.0], [a0, k - 1.0, 0.0]);
        } else {
            self.set([k, k, 0.0], [a0, k - 1.0, 0.0]);
        }
    }

    /// RBJ high shelf, slope 1
    fn high_shelf(&mut self, rate: f64, hz: f64, db: f64) {
        let w = 2.0 * std::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let a = pow(10.0, db / 40.0);
        let al = s / 2.0 * std::f64::consts::SQRT_2;
        let sq = 2.0 * a.sqrt() * al;
        self.set(
            [
                a * ((a + 1.0) + (a - 1.0) * c + sq),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - sq),
            ],
            [(a + 1.0) - (a - 1.0) * c + sq, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - sq],
        );
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    fn clear(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

/// A one-pole low-pass (the high-pass is its complement)
#[derive(Clone, Copy, Debug)]
struct OnePole {
    a: f64,
    y: f64,
}

impl OnePole {
    fn new(rate: f64, hz: f64) -> Self {
        Self { a: 1.0 - exp(-2.0 * std::f64::consts::PI * hz / rate), y: 0.0 }
    }

    #[inline]
    fn lowpass(&mut self, x: f64) -> f64 {
        self.y += self.a * (x - self.y);
        self.y
    }
}

/// One side of the stereo unit
#[derive(Debug)]
struct Side {
    trim: f64,
    in_hp: OnePole,
    in_lp: Biquad,
    in_lf: OnePole,
    sat_filter: Biquad,
    sat_dc: OnePole,
    /// The pentode stage's coupling: its even part's DC out
    pentode_dc: OnePole,
    /// After the output iron: its odd residual of an asymmetric wave has a DC of its own
    out_dc: OnePole,
    air: Biquad,
    out_lp: Biquad,
    out_hp: OnePole,
    out_lf: OnePole,
    vu: f64,
    /// The HG-2 MS's filter chain (up to 3 sections), the calibration shelf
    chain: [Biquad; 3],
    calib: Biquad,
}

impl Side {
    /// The parallel path's filter for @p x: the sections used (0 for FLAT)
    fn set_chain(&mut self, rate: f64, x: &Hg2Ext) -> usize {
        let hz = x.hz.clamp(10.0, 20000.0);
        match x.shape {
            SatShape::Flat => 0,
            SatShape::HighPass | SatShape::LowPass => {
                let n = x.order.clamp(1, 5);
                let hp = x.shape == SatShape::HighPass;
                let mut used = 0;
                // Pairs of poles are biquads, an odd order adds a first-order section (as a biquad with b2 = a2 = 0)
                for k in 0..n / 2 {
                    let q = 1.0 / (2.0 * sin((2.0 * k as f64 + 1.0) * std::f64::consts::PI / (2.0 * n as f64)));
                    if hp {
                        self.chain[used].highpass(rate, hz, q);
                    } else {
                        self.chain[used].lowpass(rate, hz, q);
                    }
                    used += 1;
                }
                if n % 2 == 1 {
                    self.chain[used].first_order(rate, hz, hp);
                    used += 1;
                }
                used
            }
            SatShape::BandPass => {
                self.chain[0].bandpass(rate, hz, x.q.max(0.05));
                1
            }
            SatShape::BandStop => {
                self.chain[0].notch(rate, hz, x.q.max(0.05));
                1
            }
        }
    }

    fn new(rate: f64) -> Self {
        let mut in_lp = Biquad::bypass();
        in_lp.lowpass(rate, IN_LP_HZ, std::f64::consts::FRAC_1_SQRT_2);
        let mut out_lp = Biquad::bypass();
        out_lp.lowpass(rate, OUT_LP_HZ, std::f64::consts::FRAC_1_SQRT_2);
        Self {
            trim: 1.0,
            in_hp: OnePole::new(rate, IN_HP_HZ),
            in_lp,
            in_lf: OnePole::new(rate, LF_BAND_HZ),
            sat_filter: Biquad::bypass(),
            sat_dc: OnePole::new(rate, 20.0),
            pentode_dc: OnePole::new(rate, STAGE_HP_HZ),
            out_dc: OnePole::new(rate, 2.0),
            air: Biquad::bypass(),
            out_lp,
            out_hp: OnePole::new(rate, OUT_HP_HZ),
            out_lf: OnePole::new(rate, LF_BAND_HZ),
            vu: 0.0,
            chain: [Biquad::bypass(); 3],
            calib: Biquad::bypass(),
        }
    }

    fn clear(&mut self) {
        for b in [&mut self.in_lp, &mut self.sat_filter, &mut self.air, &mut self.out_lp, &mut self.calib]
            .into_iter()
            .chain(self.chain.iter_mut())
        {
            b.clear();
        }
        self.in_hp.y = 0.0;
        self.in_lf.y = 0.0;
        self.sat_dc.y = 0.0;
        self.pentode_dc.y = 0.0;
        self.out_dc.y = 0.0;
        self.out_hp.y = 0.0;
        self.out_lf.y = 0.0;
        self.vu = 0.0;
    }
}

/// The unit: the tables, the filters and the sides
#[derive(Debug)]
pub struct Hg2 {
    rate: f64,
    tables: &'static Tables,
    sides: Vec<Side>,
    settings: Hg2Settings,
    applied: bool,
    /// The gains and the shapers in use (set on change)
    pentode_gain: f64,
    triode_gain: f64,
    sat_gain: f64,
    sat_amount: f64,
    output_gain: f64,
    alt: bool,
    air_on: bool,
    vu_a: f64,
    ext: Option<Hg2Ext>,
    /// The chain's section count, DENSITY's drive and its undoing, the calibration's use
    chain_len: usize,
    drive: f64,
    undrive: f64,
    solo: bool,
}

impl Hg2 {
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let mut unit = Self {
            rate: sample_rate,
            tables: Tables::shared(),
            sides: (0..channels.clamp(1, 2)).map(|_| Side::new(sample_rate)).collect(),
            settings: Hg2Settings::default(),
            applied: false,
            pentode_gain: 1.0,
            triode_gain: 1.0,
            sat_gain: 1.0,
            sat_amount: 0.0,
            output_gain: 1.0,
            alt: false,
            air_on: false,
            vu_a: 1.0 - exp(-1.0 / (VU_TIME * sample_rate)),
            ext: None,
            chain_len: 0,
            drive: 1.0,
            undrive: 1.0,
            solo: false,
        };
        unit.set(&Hg2Settings::default());
        unit
    }

    pub fn channels(&self) -> usize {
        self.sides.len()
    }

    pub fn set(&mut self, s: &Hg2Settings) {
        if self.applied && *s == self.settings {
            return;
        }
        self.applied = true;
        let rate = self.rate;
        self.settings = *s;
        let e = self.ext;
        let tol = |f: fn(&Hg2Ext) -> f64| e.as_ref().map_or(0.0, f);
        self.pentode_gain = pow(10.0, (PENTODE_DB * s.pentode + tol(|x| x.pentode_tol_db)) / 20.0);
        self.triode_gain = pow(10.0, (TRIODE_DB * s.triode + tol(|x| x.triode_tol_db)) / 20.0);
        self.alt = s.alt;
        self.sat_gain = pow(10.0, (if s.alt { ALT_DB } else { 0.0 } + tol(|x| x.sat_tol_db)) / 20.0);
        self.drive = pow(10.0, tol(|x| x.drive_db) / 20.0);
        self.undrive = 1.0 / self.drive;
        self.solo = e.is_some_and(|x| x.solo_sat);
        self.sat_amount = if s.sat_on { s.saturation * s.saturation } else { 0.0 };
        self.output_gain = pow(10.0, (OUTPUT_MIN_DB * (1.0 - s.output)) / 20.0);
        self.air_on = s.air;
        for (c, side) in self.sides.iter_mut().enumerate() {
            side.trim = pow(10.0, s.trim_db[c.min(1)] / 20.0);
            match s.sat_freq {
                SatFreq::Low => side.sat_filter.lowpass(rate, SAT_LOW_HZ, std::f64::consts::FRAC_1_SQRT_2),
                SatFreq::High => side.sat_filter.highpass(rate, SAT_HIGH_HZ, std::f64::consts::FRAC_1_SQRT_2),
                SatFreq::Flat => side.sat_filter = Biquad::bypass(),
            }
            if s.air {
                side.air.high_shelf(rate, AIR_HZ, s.air_amount);
            } else {
                side.air = Biquad::bypass();
            }
            match e {
                Some(x) => {
                    self.chain_len = side.set_chain(rate, &x);
                    if x.calibration_db == 0.0 {
                        side.calib = Biquad::bypass();
                    } else {
                        side.calib.high_shelf(rate, CALIB_HZ, x.calibration_db);
                    }
                }
                None => {
                    self.chain_len = 0;
                    side.calib = Biquad::bypass();
                }
            }
        }
    }

    /// The HG-2 MS's additions (or `None`: the plain HG-2); cheap when nothing changed. Allocation free.
    pub fn set_ext(&mut self, e: Option<&Hg2Ext>) {
        if self.applied && self.ext.as_ref() == e {
            return;
        }
        self.ext = e.copied();
        let s = self.settings;
        self.applied = false;
        self.set(&s);
    }

    pub fn reset(&mut self) {
        for side in &mut self.sides {
            side.clear();
        }
    }

    /// The VU reading of @p c (dBFS)
    pub fn vu_db(&self, c: usize) -> f64 {
        let v = self.sides.get(c).map_or(0.0, |s| s.vu);
        10.0 * crate::math::log10(v.max(1e-12))
    }

    pub fn latency(&self) -> u32 {
        0
    }

    /// One frame, in place: one sample per side (`frame.len()` is the channel count, 1 or 2)
    pub fn process(&mut self, frame: &mut [f32]) {
        let t = self.tables;
        for (side, x) in self.sides.iter_mut().zip(frame.iter_mut()) {
            // The input transformer: a high-pass, the low-pass, the low band's iron
            let dry_in = f64::from(*x);
            let mut v = dry_in * side.trim;
            v -= side.in_hp.lowpass(v);
            v = side.in_lp.process(v);
            let lf = side.in_lf.lowpass(v);
            v += KNEE_IN * t.residual.eval(lf / KNEE_IN);

            // The parallel path, mixed into the dry signal before the pentode
            let mut m = v;
            let mut sat_only = 0.0;
            if self.sat_amount > 0.0 {
                let f = if self.chain_len > 0 {
                    let mut f = v;
                    for b in &mut side.chain[..self.chain_len] {
                        f = b.process(f);
                    }
                    f
                } else if matches!(self.ext, Some(Hg2Ext { shape: SatShape::Flat, .. })) {
                    v
                } else {
                    side.sat_filter.process(v)
                };
                let shaper = if self.alt { &t.tube12_alt } else { &t.tube12 };
                let s = shaper.rail * shaper.eval(self.sat_gain * f / shaper.rail);
                sat_only = self.sat_amount * (s - side.sat_dc.lowpass(s));
                m += sat_only;
            }
            if self.solo {
                side.vu += self.vu_a * (sat_only * sat_only - side.vu);
                *x = sat_only as f32;
                continue;
            }
            m *= self.drive;

            // The pentode, then the triode with AIR in its path, each a gain into a rail
            let p = t.pentode.rail * t.pentode.eval(self.pentode_gain * m / t.pentode.rail);
            let p = p - side.pentode_dc.lowpass(p);
            let p = if self.air_on { side.air.process(p) } else { p };
            let q = t.triode.rail * t.triode.eval(self.triode_gain * p / t.triode.rail) * self.undrive;

            // The passive output attenuation, then the output transformer
            let mut o = q * self.output_gain;
            o = side.out_lp.process(o);
            o -= side.out_hp.lowpass(o);
            let lf = side.out_lf.lowpass(o);
            o += KNEE_OUT * t.residual.eval(lf / KNEE_OUT);
            o -= side.out_dc.lowpass(o);
            if self.chain_len > 0 || self.ext.is_some() {
                o = side.calib.process(o);
            }

            side.vu += self.vu_a * (o * o - side.vu);
            *x = o as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_about_its_dial_gains() {
        // Neutral: pentode 0.5 (+7 dB), triode 0.4 (+4.8 dB), output 0.6 (-9.6 dB), so about +2.2 dB at 1 kHz
        let mut u = Hg2::new(48000.0, 1);
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let mut f = [0.001 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin()];
            u.process(&mut f);
            if i > 24000 {
                peak = peak.max(f[0].abs());
            }
        }
        let db = 20.0 * (peak / 0.001).log10();
        assert!((db - 2.2).abs() < 0.6, "{db}");
    }

    #[test]
    fn tables_are_linear_at_zero_and_saturate() {
        let t = Tables::new();
        for s in [&t.pentode, &t.triode, &t.tube12, &t.tube12_alt] {
            assert!((s.eval(0.01) - 0.01).abs() < 2e-4);
            // The tube curves are asymmetric: the rail is their mean peak, one side swings further
            assert!(s.rail * s.eval(3.9).abs() <= 1.4 && s.rail * s.eval(-3.9).abs() <= 1.4);
        }
    }
}

