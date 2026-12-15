//! The channel strip's compressors that are the real units, by their equations: the dbx 160X, the UREI 1176, the
//! Teletronix LA-2A and the Fairchild 670, then the API 2500, the SSL 4000 G channel compressor, the Gates Sta-Level, the
//! Altec 436C and the RCA BA-6A (`analog`), played in place of the strip's behavioural engines. The strip's
//! controls (COMP, RATIO, speed, release) are mapped onto each unit's own; the make-up gain is what a sine at the
//! desk's nominal level (+4 dBu) comes out short of its input at, settled (the tables `strip_units_fit.rs`, made by
//! `tests/strip_units_fit.rs`).
//!
//! Levels are the desk's: a sample of 1 is the units' `VOLTS_PER_UNIT` volts peak, in the strip and in the units.

use crate::analog::altec436::{Altec436, Altec436Settings};
use crate::analog::api2500::{self, Api2500, Api2500Settings};
use crate::analog::dbx160x::{Dbx160x, Dbx160xSettings};
use crate::analog::fairchild670::{Fairchild670, Fairchild670Settings, Mode};
use crate::analog::gates_sta_level::{GatesStaLevel, GatesStaLevelSettings};
use crate::analog::la2a::{La2a, La2aSettings};
use crate::analog::rca_ba6a::{self, RcaBa6a, RcaBa6aSettings};
use crate::analog::ssl_bus::{self, SslBus};
use crate::analog::t4::T4Params;
use crate::analog::urei1176::{self, Ratio, Urei1176, Urei1176Settings};
use crate::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, fairchild_position, step};
use crate::strip_units_fit as fit;
use crate::strip_units_fit_plugged as plugged_fit;

/// The strip's models that are played by their units (the first four are driven by name below; the others are
/// PLUGGED: see [`StripEngine`] and [`PLUGS`])
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Real {
    Dbx160,
    Urei1176,
    La2a,
    Fairchild670,
    Api2500,
    Ssl,
    GatesStaLevel,
    Altec436,
    RcaBa6a,
}

/// The unit that plays @p model, if it has one (the other models stay with the strip's behavioural engines)
pub fn real_of(model: CompressorModel) -> Option<Real> {
    match model {
        CompressorModel::Dbx160 => Some(Real::Dbx160),
        CompressorModel::Urei1176 => Some(Real::Urei1176),
        CompressorModel::La2a => Some(Real::La2a),
        CompressorModel::Fairchild670 => Some(Real::Fairchild670),
        _ => PLUGS.iter().find(|p| p.model == model).map(|p| p.real),
    }
}

/// What a unit needs to play a strip's compressor besides its own equations: the way in which the strip's controls
/// (COMP, RATIO, speed, release) become its own, and its input and output stages as the strip sees them. A unit
/// that has the DSP of its plugin (`analog`) implements this and is listed in [`PLUGS`]; the strip does the rest
/// (its make-up, ceiling, meter, and the choice of model).
pub trait StripEngine: core::fmt::Debug + Send {
    /// The unit's controls from the strip's
    fn set(&mut self, s: &CompressorSettings);
    fn reset(&mut self);
    /// One stereo frame, in place, in the desk's levels (a sample of 1 is the unit's `VOLTS_PER_UNIT` volts peak)
    fn process(&mut self, frame: &mut [f32; 2]);
    /// The gain reduction (dB, positive) its meter shows
    fn reduction(&self) -> f32;
}

/// How a unit is plugged into the strip: to add one, give `Real` a variant, write its [`StripEngine`] and put a row
/// here. `pre_gain_db` is what the strip puts in front of the unit (dB) and `makeup_db` what it adds after it, beyond
/// what the unit does by itself (a unit with an automatic make-up has none to add: 0)
pub struct Plug {
    pub real: Real,
    pub model: CompressorModel,
    pub make: fn(sample_rate: f64) -> Box<dyn StripEngine>,
    pub pre_gain_db: fn(&CompressorSettings) -> f64,
    pub makeup_db: fn(&CompressorSettings) -> f32,
}

impl core::fmt::Debug for Plug {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Plug").field("real", &self.real).field("model", &self.model).finish_non_exhaustive()
    }
}

/// The plugged units
pub static PLUGS: [Plug; 5] = [
    Plug {
        real: Real::Api2500,
        model: CompressorModel::Api2500,
        make: |rate| Box::new(Api2500Engine::new(rate)),
        pre_gain_db: |_| 0.0,
        // (the 2500's automatic make-up stops at its 24 dB: the strip adds what COMP and RATIO ask beyond it)
        makeup_db: |s| (api2500::steady_reduction_db(&api2500_settings(s), NOMINAL_DBU) - 24.0).max(0.0) as f32,
    },
    Plug {
        real: Real::Ssl,
        model: CompressorModel::Ssl,
        make: |rate| Box::new(SslEngine::new(rate)),
        pre_gain_db: |_| 0.0,
        // (the SSL's make-up is automatic, inside the engine: a +4 dBu sine comes out at +4 dBu)
        makeup_db: |_| 0.0,
    },
    Plug {
        real: Real::GatesStaLevel,
        model: CompressorModel::GatesStaLevel,
        make: |rate| Box::new(GatesEngine::new(rate)),
        pre_gain_db: |_| 0.0,
        makeup_db: |s| plugged_makeup(&plugged_fit::GATES, s),
    },
    Plug {
        real: Real::Altec436,
        model: CompressorModel::Altec436,
        make: |rate| Box::new(AltecEngine::new(rate)),
        pre_gain_db: |_| 0.0,
        makeup_db: |s| plugged_makeup(&plugged_fit::ALTEC, s),
    },
    Plug {
        real: Real::RcaBa6a,
        model: CompressorModel::RcaBa6a,
        make: |rate| Box::new(RcaEngine::new(rate)),
        pre_gain_db: |_| 0.0,
        makeup_db: |s| plugged_makeup(&plugged_fit::RCA, s),
    },
];

fn plug_of(real: Real) -> Option<usize> {
    PLUGS.iter().position(|p| p.real == real)
}

/// The API 2500 as the strip sets it: THRESH from COMP (+10 to -20 dBu), RATIO from the 2500's seven (1.5:1 to
/// infinity), ATTACK from the speed (0.3 / 3 / 30 ms), RELEASE from its position (50 ms to 3 s: the 2500's variable),
/// KNEE medium, THRUST LOUD and TYPE OLD (the detector reads the output: the strip's API has always been the
/// feedback one), the pair linked at 100 %, the make-up AUTO (the 2500's own: a +4 dBu sine comes out at +4 dBu), no
/// output transformer (the strip has its own)
pub fn api2500_settings(s: &CompressorSettings) -> Api2500Settings {
    let marks = [1.5, 2.0, 3.0, 4.0, 6.0, 10.0, api2500::INFINITY_RATIO];
    Api2500Settings {
        threshold_dbu: f64::from(CompressorModel::Api2500.threshold_for(s.amount)),
        ratio: marks[step(s.ratio, marks.len())],
        attack: [0.0003, 0.003, 0.03][match s.speed {
            CompressorSpeed::Fast => 0,
            CompressorSpeed::Norm => 1,
            CompressorSpeed::Slow => 2,
        }],
        release: f64::from(CompressorModel::Api2500.release_for(s.release)),
        knee: api2500::Knee::Med,
        thrust: api2500::Thrust::Loud,
        topology: api2500::Topology::FeedBack,
        link: 1.0,
        link_shape: api2500::LinkShape::Slow,
        manual_gain: false,
        makeup_db: 0.0,
        blend: api2500::Blend::Off,
        mix: 1.0,
        compress_in: true,
        bypass: false,
        transformer: false,
    }
}

/// The API 2500's [`StripEngine`]: the unit of the `api2500` plugin, the reference one, both channels
#[derive(Debug)]
pub struct Api2500Engine {
    unit: Api2500,
}

impl Api2500Engine {
    pub fn new(sample_rate: f64) -> Self {
        Self { unit: Api2500::new(sample_rate, None, 2) }
    }
}

impl StripEngine for Api2500Engine {
    fn set(&mut self, s: &CompressorSettings) {
        self.unit.set(&api2500_settings(s));
    }
    fn reset(&mut self) {
        self.unit.reset();
    }
    #[inline]
    fn process(&mut self, frame: &mut [f32; 2]) {
        self.unit.process(frame);
    }
    fn reduction(&self) -> f32 {
        self.unit.reduction(0) as f32
    }
}

/// The SSL 4000 G channel compressor as the strip sets it: `ssl_bus::desk_settings` (THRESHOLD +10 to -20 dBu from COMP,
/// RATIO 1 to infinity continuous, ATTACK 1 / 10 / 30 ms from the speed and 0.1 ms with FAST ATT, RELEASE 0.1 to 4 s,
/// the make-up AUTOMATIC: the engine's own, a +4 dBu sine comes out at +4 dBu)
pub fn ssl_settings(s: &CompressorSettings) -> ssl_bus::SslBusSettings {
    ssl_bus::desk_settings(s)
}

/// The SSL's [`StripEngine`]: the `ssl_bus_comp` plugin's engine, the pair linked (one detector, one VCA control)
#[derive(Debug)]
pub struct SslEngine {
    unit: SslBus,
}

impl SslEngine {
    pub fn new(sample_rate: f64) -> Self {
        Self { unit: SslBus::new(sample_rate, None, 2) }
    }
}

impl StripEngine for SslEngine {
    fn set(&mut self, s: &CompressorSettings) {
        self.unit.set(&ssl_settings(s));
    }
    fn reset(&mut self) {
        self.unit.reset();
    }
    #[inline]
    fn process(&mut self, frame: &mut [f32; 2]) {
        self.unit.process(frame);
    }
    fn reduction(&self) -> f32 {
        self.unit.reduction(0) as f32
    }
}

/// The make-up tables' rows of the variable-mu units: RATIO at every quarter, linearly between; and their columns: COMP at
/// every twentieth (the units' onsets are steep: a tenth's step is too coarse for a straight line between)
pub const PLUGGED_RATIOS: usize = 5;
pub const PLUGGED_AMOUNTS: usize = 21;

/// The Gates Sta-Level's INPUT travel for COMP 0 to 1 (the 500 k dual pot's rotation: at the factory ratio and the
/// nominal level the leveler starts to work at 0.05 and takes about 26 dB at 0.65, past which the 6386s are out of
/// their table), its OUTPUT (the make-up table takes the rest of the gain: 60 dB at both full) and the fixed pad of the
/// strip's alignment
pub const GATES_INPUT_LOW: f64 = 0.05;
pub const GATES_INPUT_SPAN: f64 = 0.60;
pub const GATES_OUTPUT: f64 = 0.6;

/// The Gates Sta-Level as the strip sets it: COMP to INPUT (the leveler is driven harder into its fixed output: the
/// reduction is what INPUT exceeds the level it holds by), RATIO to the delay's resistor R29 (0: 12 k, about 2:1; 1: 47 k,
/// 7:1: the factory's 27 k is at 0.594), RELEASE (a factor, 0.32 to 1.6, on the factory's recovery) to R24, the speed to
/// DUAL (FAST: the first time constant branch alone, NORM and SLOW: both, the factory's), the 6AL5 in
pub fn gates_settings(s: &CompressorSettings) -> GatesStaLevelSettings {
    GatesStaLevelSettings {
        input: GATES_INPUT_LOW + GATES_INPUT_SPAN * f64::from(s.amount.clamp(0.0, 1.0)),
        output: GATES_OUTPUT,
        ratio: f64::from(s.ratio.clamp(0.0, 1.0)),
        recovery: f64::from(s.release.clamp(0.0, 1.0)),
        dual: s.speed != CompressorSpeed::Fast,
        leveling: true,
    }
}

/// The Gates Sta-Level's [`StripEngine`]: the plugin's engine, a unit per channel (the 6386 amplifier is mono; the two
/// sides are not linked)
#[derive(Debug)]
pub struct GatesEngine {
    unit: GatesStaLevel,
}

impl GatesEngine {
    pub fn new(sample_rate: f64) -> Self {
        Self { unit: GatesStaLevel::new(sample_rate, None, 2) }
    }
}

impl StripEngine for GatesEngine {
    fn set(&mut self, s: &CompressorSettings) {
        self.unit.set(&gates_settings(s));
    }
    fn reset(&mut self) {
        self.unit.reset();
    }
    #[inline]
    fn process(&mut self, frame: &mut [f32; 2]) {
        self.unit.process(frame);
    }
    fn reduction(&self) -> f32 {
        self.unit.reduction(0).max(self.unit.reduction(1)) as f32
    }
}

/// The Altec 436C's GAIN travel for COMP 0 to 1 (the ganged 50 k pots' rotation: at the lowest threshold the unit
/// takes 5 dB at 0.3 and 26 dB at 1.0 from a +4 dBu input)
pub const ALTEC_GAIN_LOW: f64 = 0.2;
pub const ALTEC_GAIN_SPAN: f64 = 0.8;

/// The Altec 436C as the strip sets it: COMP to INPUT GAIN (0.2 to 1.0: more gain into the same threshold, 0 to 26 dB
/// of compression), RATIO to the THRESHOLD pot P3 (0: compression from 0 dBm output at 2:1; 1: from +16 dBm at 4:1: the
/// unit's ratio and threshold are the one pot, so a higher RATIO is a harder slope that starts later), RELEASE to P2
/// (0.3 to 1.3 s: the position's seconds minus 0.3); the speed has no counterpart (the 436C's attack is fixed, 50 ms)
pub fn altec_settings(s: &CompressorSettings) -> Altec436Settings {
    Altec436Settings {
        gain: ALTEC_GAIN_LOW + ALTEC_GAIN_SPAN * f64::from(s.amount.clamp(0.0, 1.0)),
        threshold: f64::from(s.ratio.clamp(0.0, 1.0)),
        release: f64::from(CompressorModel::Altec436.release_for(s.release) - 0.3).clamp(0.0, 1.0),
    }
}

/// The Altec 436C's [`StripEngine`]: the plugin's engine, a unit per channel (the 436C is mono; unlinked)
#[derive(Debug)]
pub struct AltecEngine {
    unit: Altec436,
}

impl AltecEngine {
    pub fn new(sample_rate: f64) -> Self {
        Self { unit: Altec436::new(sample_rate, 2) }
    }
}

impl StripEngine for AltecEngine {
    fn set(&mut self, s: &CompressorSettings) {
        self.unit.set(&altec_settings(s));
    }
    fn reset(&mut self) {
        self.unit.reset();
    }
    #[inline]
    fn process(&mut self, frame: &mut [f32; 2]) {
        self.unit.process(frame);
    }
    fn reduction(&self) -> f32 {
        self.unit.reduction(0).max(self.unit.reduction(1)) as f32
    }
}

/// The BA-6A's INPUT ATTEN travel for COMP 0 to 1 (rotation: 0.25 is 3.5 dB of limiting from a +4 dBu input at the
/// factory bias, 0.85 is 26 dB), and its OUTPUT ATTEN (the make-up table takes the rest of the gain: the unit has 54 dB)
pub const RCA_INPUT_LOW: f64 = 0.25;
pub const RCA_INPUT_SPAN: f64 = 0.60;
pub const RCA_OUTPUT: f64 = 0.6;

/// The RCA BA-6A as the strip sets it: COMP to INPUT ATTEN (0.25 to 0.85: the limiter is driven harder, its output
/// held), RATIO to the 6H6's diode bias (0.5 at RATIO 0: the limiting starts late and soft; 0 at 1: from the first
/// volt, the factory's 0.17 is at 0.66), the speed to the BALANCE-LIMIT switch (FAST: SINGLE, 0.6 ms attack and 0.33 s
/// recovery; NORM and SLOW: DUAL, with the 2 s recovery); the BA-6A has no RELEASE knob (a switch's two times), so RELEASE
/// has no effect on it
pub fn rca_settings(s: &CompressorSettings) -> RcaBa6aSettings {
    RcaBa6aSettings {
        input: RCA_INPUT_LOW + RCA_INPUT_SPAN * f64::from(s.amount.clamp(0.0, 1.0)),
        output: RCA_OUTPUT,
        mode: if s.speed == CompressorSpeed::Fast { rca_ba6a::Mode::Single } else { rca_ba6a::Mode::Dual },
        bias: 0.5 * (1.0 - f64::from(s.ratio.clamp(0.0, 1.0))),
    }
}

/// The BA-6A's [`StripEngine`]: the plugin's engine, a unit per channel (the BA-6A is mono; unlinked)
#[derive(Debug)]
pub struct RcaEngine {
    unit: RcaBa6a,
}

impl RcaEngine {
    pub fn new(sample_rate: f64) -> Self {
        Self { unit: RcaBa6a::new(sample_rate, 2) }
    }
}

impl StripEngine for RcaEngine {
    fn set(&mut self, s: &CompressorSettings) {
        self.unit.set(&rca_settings(s));
    }
    fn reset(&mut self) {
        self.unit.reset();
    }
    #[inline]
    fn process(&mut self, frame: &mut [f32; 2]) {
        self.unit.process(frame);
    }
    fn reduction(&self) -> f32 {
        self.unit.reduction(0).max(self.unit.reduction(1)) as f32
    }
}

/// A variable-mu unit's make-up (dB) at @p s from its table (rows: RATIO at every quarter; columns: COMP at every twentieth)
fn plugged_makeup(table: &[[f32; PLUGGED_AMOUNTS]; PLUGGED_RATIOS], s: &CompressorSettings) -> f32 {
    let at = |row: &[f32; PLUGGED_AMOUNTS]| {
        let p = s.amount.clamp(0.0, 1.0) * (PLUGGED_AMOUNTS - 1) as f32;
        let i = (p as usize).min(PLUGGED_AMOUNTS - 2);
        row[i] + (p - i as f32) * (row[i + 1] - row[i])
    };
    let p = s.ratio.clamp(0.0, 1.0) * (PLUGGED_RATIOS - 1) as f32;
    let i = (p as usize).min(PLUGGED_RATIOS - 2);
    let (a, b) = (at(&table[i]), at(&table[i + 1]));
    a + (p - i as f32) * (b - a)
}

/// The amounts (COMP) at which the make-up tables are measured: every tenth
pub const AMOUNTS: usize = 11;
/// The 1176's ratio buttons, the LA-2A's COMPRESS and LIMIT, the 670's curve shapes (RATIO at every quarter) in the
/// tables
pub const UREI_RATIOS: usize = 5;
pub const LA2A_MODES: usize = 2;
pub const FAIRCHILD_SHAPES: usize = 5;
/// The 160X's RATIO at 0 (1:1: none), then every eighth, in its table
pub const DBX_RATIOS: usize = 9;

/// The level of the sine the make-up is for: +4 dBu RMS (the desk's alignment is the units': a sample peak of -18 dBFS)
pub const NOMINAL_DBU: f64 = 4.0;

/// The 160X as the strip sets it: THRESHOLD from COMP (+12 to -38 dBu), RATIO from 1:1 to its infinity
pub fn dbx_settings(s: &CompressorSettings) -> Dbx160xSettings {
    let ratio = f64::from(s.ratio.clamp(0.0, 1.0));
    let r = crate::math::pow(20.0, ratio);
    let k = if r >= 19.99 { 1.0 - 1.0 / 120.0 } else { 1.0 - 1.0 / r };
    Dbx160xSettings {
        threshold_dbu: f64::from(CompressorModel::Dbx160.threshold_for(s.amount)).clamp(-40.0, 20.0),
        ratio: k,
        output_db: 0.0,
        over_easy: true,
        bypass: false,
        link: true,
    }
}

/// The 1176 as the strip sets it: the button from RATIO, INPUT from COMP (the attenuation that puts the 4:1's onset at
/// the strip's threshold, the unit's own onset -27.5 dBu with INPUT full), OUTPUT for unity gain, ATTACK from the speed,
/// RELEASE from its position
pub fn urei_settings(s: &CompressorSettings) -> Urei1176Settings {
    let index = step(s.ratio, UREI_RATIOS);
    let ratio = [Ratio::Four, Ratio::Eight, Ratio::Twelve, Ratio::Twenty, Ratio::All][index];
    let onset = f64::from(CompressorModel::Urei1176.threshold_for(s.amount));
    let attenuation = (onset + 27.5).clamp(0.0, 48.0);
    Urei1176Settings {
        input: urei1176::input_for_attenuation(attenuation),
        output: urei1176::output_for_unity(attenuation),
        attack: match s.speed {
            CompressorSpeed::Fast => 7.0,
            CompressorSpeed::Norm => 4.0,
            CompressorSpeed::Slow => 1.0,
        },
        release: 7.0 - 6.0 * f64::from(s.release.clamp(0.0, 1.0)),
        ratio,
        off: false,
        link: true,
    }
}

/// The LA-2A as the strip sets it: PEAK REDUCTION from COMP, LIMIT from the upper half of RATIO, GAIN at the pad's unity
pub fn la2a_settings(s: &CompressorSettings) -> La2aSettings {
    La2aSettings {
        gain: 50.0,
        peak_reduction: f64::from(s.amount.clamp(0.0, 1.0)) * 100.0,
        limit: s.ratio >= 0.5,
        emphasis: 0.0,
        link: true,
    }
}

/// The 670 as the strip sets it: INPUT GAIN from COMP (the step that puts the onset at the strip's threshold, the
/// factory's curve starting at about +2 dBu with the 13 dB step), the DC THRESHOLD from RATIO (the limiter's curve
/// at its top, the compressor's at its bottom), the TIME CONSTANT from the release's position, the sum and the
/// difference limited (a stereo disc's)
pub fn fairchild_settings(s: &CompressorSettings) -> Fairchild670Settings {
    let onset = f64::from(CompressorModel::Fairchild670.threshold_for(s.amount));
    let input_db = (13.0 + onset - 2.0).clamp(0.0, 20.0).round();
    let dc = 0.9 - 0.8 * f64::from(s.ratio.clamp(0.0, 1.0));
    let position = fairchild_position(s.release) as u8 + 1;
    Fairchild670Settings {
        input_db: [input_db; 2],
        ac_threshold: [1.0; 2],
        dc_threshold: [dc; 2],
        time_constant: [position; 2],
        mode: Mode::LatVert,
    }
}

/// The LA-2A's jumper plug pad (dB: the unit's gain at GAIN 50), which its plugin puts in front of it too
pub const LA2A_PAD_DB: f64 = 22.18;

/// The gain (dB) put in front of @p real's unit: the LA-2A's pad (negative), and for the 1176 and the 670, whose INPUT
/// ranges end (the 1176's onset at -27.5 dBu, the 670's at -11 dBu with its INPUT at 0 dB), the drive that COMP asks
/// beyond them (the make-up takes it off; the 670's to 8 dB)
pub fn pre_gain_db(real: Real, s: &CompressorSettings) -> f64 {
    match real {
        Real::Api2500 | Real::Ssl | Real::GatesStaLevel | Real::Altec436 | Real::RcaBa6a => {
            (PLUGS[plug_of(real).unwrap_or(0)].pre_gain_db)(s)
        }
        Real::Dbx160 => 0.0,
        Real::Urei1176 => (-27.5 - f64::from(CompressorModel::Urei1176.threshold_for(s.amount))).max(0.0),
        Real::La2a => -LA2A_PAD_DB,
        // (to 8 dB: past it the 670's tubes are out of their curves)
        Real::Fairchild670 => {
            (-11.0 - f64::from(CompressorModel::Fairchild670.threshold_for(s.amount))).clamp(0.0, 8.0)
        }
    }
}

/// The strip's ceiling, put after the make-up: a unit's attack takes some samples to catch a hard onset (a switch of model, a note after silence)
/// and the make-up is already on, so that its output may overshoot; past 0.9 of full scale it is bent softly toward 1
#[inline]
pub fn ceiling(x: f32) -> f32 {
    const KNEE: f32 = 0.9;
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    // (tanh by its exponential: the same curve, no libm call per sample on the common path)
    let t = (a - KNEE) * 10.0;
    let e = crate::math::expf(-2.0 * t);
    x.signum() * (KNEE + 0.1 * (1.0 - e) / (1.0 + e))
}

/// A table's value at @p x (0 to 1 over `AMOUNTS` points)
fn along(row: &[f32; AMOUNTS], x: f32) -> f32 {
    let p = x.clamp(0.0, 1.0) * (AMOUNTS - 1) as f32;
    let i = (p as usize).min(AMOUNTS - 2);
    let f = p - i as f32;
    row[i] + f * (row[i + 1] - row[i])
}

/// The make-up gain (dB) of @p model at @p s: the gain that brings a sine at the nominal level out where it went in
pub fn makeup_db(real: Real, s: &CompressorSettings) -> f32 {
    match real {
        Real::Api2500 | Real::Ssl | Real::GatesStaLevel | Real::Altec436 | Real::RcaBa6a => {
            (PLUGS[plug_of(real).unwrap_or(0)].makeup_db)(s)
        }
        Real::Dbx160 => {
            let p = s.ratio.clamp(0.0, 1.0) * (DBX_RATIOS - 1) as f32;
            let i = (p as usize).min(DBX_RATIOS - 2);
            let f = p - i as f32;
            let (a, b) = (along(&fit::DBX[i], s.amount), along(&fit::DBX[i + 1], s.amount));
            a + f * (b - a)
        }
        Real::Urei1176 => along(&fit::UREI[step(s.ratio, UREI_RATIOS)], s.amount),
        Real::La2a => along(&fit::LA2A[usize::from(s.ratio >= 0.5)], s.amount),
        Real::Fairchild670 => {
            // between the three shapes' rows
            let p = s.ratio.clamp(0.0, 1.0) * (FAIRCHILD_SHAPES - 1) as f32;
            let i = (p as usize).min(FAIRCHILD_SHAPES - 2);
            let f = p - i as f32;
            let (a, b) = (along(&fit::FAIRCHILD[i], s.amount), along(&fit::FAIRCHILD[i + 1], s.amount));
            a + f * (b - a)
        }
    }
}

/// The four units, ready to play (made when preparing: choosing a model allocates nothing)
#[derive(Debug)]
pub struct StripUnits {
    sample_rate: f32,
    dbx: Dbx160x,
    urei: Urei1176,
    la2a: La2a,
    fairchild: Fairchild670,
    /// The plugged units, in the order of [`PLUGS`]
    plugged: [Box<dyn StripEngine>; PLUGS.len()],
    /// The gain in front of the unit playing (linear)
    pre: f32,
}

impl Clone for StripUnits {
    /// A clone is a fresh set at the same rate
    fn clone(&self) -> Self {
        Self::new(self.sample_rate)
    }
}

impl StripUnits {
    pub fn new(sample_rate: f32) -> Self {
        let rate = f64::from(sample_rate);
        Self {
            sample_rate,
            dbx: Dbx160x::new(rate, None, 2),
            urei: Urei1176::new(rate, None, 2),
            la2a: La2a::new(rate, T4Params::REFERENCE, None, 2),
            fairchild: Fairchild670::new(rate, None, 2),
            plugged: core::array::from_fn(|i| (PLUGS[i].make)(rate)),
            pre: 1.0,
        }
    }

    /// The controls of @p real's unit, from the strip's
    pub fn set(&mut self, real: Real, s: &CompressorSettings) {
        self.pre = crate::math::pow(10.0, pre_gain_db(real, s) / 20.0) as f32;
        match real {
            Real::Dbx160 => self.dbx.set(&dbx_settings(s)),
            Real::Urei1176 => self.urei.set(&urei_settings(s)),
            Real::La2a => self.la2a.set(&la2a_settings(s)),
            Real::Fairchild670 => self.fairchild.set(&fairchild_settings(s)),
            plugged => self.plugged[plug_of(plugged).unwrap_or(0)].set(s),
        }
    }

    pub fn reset(&mut self) {
        self.dbx.reset();
        self.urei.reset();
        self.la2a.reset();
        self.fairchild.reset();
        for p in &mut self.plugged {
            p.reset();
        }
    }

    /// One stereo frame through @p real's unit, in place
    #[inline]
    pub fn process(&mut self, real: Real, frame: &mut [f32; 2]) {
        frame[0] *= self.pre;
        frame[1] *= self.pre;
        match real {
            Real::Dbx160 => self.dbx.process(frame),
            Real::Urei1176 => self.urei.process(frame),
            Real::La2a => self.la2a.process(frame),
            Real::Fairchild670 => self.fairchild.process(frame),
            plugged => self.plugged[plug_of(plugged).unwrap_or(0)].process(frame),
        }
    }

    /// The gain reduction (dB, positive) @p real's unit shows
    pub fn reduction(&self, real: Real) -> f32 {
        (match real {
            Real::Dbx160 => self.dbx.reduction(0),
            Real::Urei1176 => self.urei.reduction(0),
            Real::La2a => self.la2a.reduction(0),
            Real::Fairchild670 => self.fairchild.reduction(0),
            plugged => f64::from(self.plugged[plug_of(plugged).unwrap_or(0)].reduction()),
        }) as f32
    }
}
