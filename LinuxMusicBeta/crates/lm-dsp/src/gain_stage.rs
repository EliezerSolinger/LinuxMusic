//! The gain stage of an analog desk, of a choice of op-amps and tubes (legacy `GainStage`).

use std::sync::OnceLock;

use crate::math::{amp_to_dbfs, f32c::PI, tanhf};
use crate::oversampling::{Downsampler, Upsampler};
use crate::rbj::{CrossfadedBiquad, Shape};
use crate::tube::{Triode, TubeCircuit, TubeModel, TubeStage};

thread_local! {
    static EXACT_CIRCUIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the tubes' circuit mode of this thread's gain stages solve with the exact formulas (`libm` `pow` and `exp` at
/// each Newton iteration) instead of the tables: the reference the tables are checked against (slow; for tests)
pub fn use_exact_tube_circuit(exact: bool) {
    EXACT_CIRCUIT.with(|e| e.set(exact));
}

/// 4 times
const OVERSAMPLING_STAGES: usize = 2;
const OVERSAMPLING: usize = 1 << OVERSAMPLING_STAGES;
/// Volts per unit of the signal, the desk's one calibration (its meters', its bus compressor's and its VCAs'):
/// 0 VU is +4 dBu, a sine of 1.228 V RMS, at -18 dBFS. So the op-amps, on the +-18 V of a large desk, swing
/// 16 V, +1.3 dBFS: 19 dB over 0 VU, a real desk's headroom
pub const VOLTS_PER_UNIT: f32 = 1.228 * std::f32::consts::SQRT_2 / 0.125_892_54;
/// Where the 12AX7 stage starts to clip with the GAIN pot in the middle, linear: a tube desk's maximum output of
/// +20 dBm (the Universal Audio 610 preamp's, a 12AX7 and a 12AT7 in two class A stages, as its maker's manual of
/// the 2-610 gives it), 16 dB over 0 VU: -2 dBFS
pub const TUBE_CLIP_LEVEL: f32 = 7.745_967 * std::f32::consts::SQRT_2 / VOLTS_PER_UNIT;
const DC_BLOCKER_FREQUENCY: f32 = 5.0;
/// The CLIP LED lights this close to the limit (-3 dB)
const CLIP_WARNING: f32 = 0.708;
/// The SAT LED of a tube spans this range, around where it starts to clip (dB)
const TUBE_COLOR_RANGE: f32 = 12.0;

/// The models. Their keys are saved with projects and never change (interfaces.md, U30).
/// - Flat: nothing, the gain is clean.
/// - Op-amps, saturating softly from their knee towards their rails: the headroom of a desk above its nominal level,
///   so they are clean at usual levels and saturate when the gain is pushed (datasheet slew rates; knee and rails
///   approximate each chip's output swing):
///   - 4558, of many Soundcraft and Mackie desks: knee at 8 V (-4.7 dBFS), the negative rail 5% lower (even harmonics),
///     slow (1.7 V/us), its swing giving way a little into 600 ohms, and the crossover distortion of its class AB
///     output stage, which its feedback reduces less the higher the frequency (always there, very low);
///   - TL072, JFET input, of Mackie desks and much studio gear: knee at 8.9 V (-3.8 dBFS), rails a little lower and slightly
///     asymmetric, 13 V/us, weak into 600 ohms, and its output flipping to the positive rail when its input goes
///     past its common mode range (negative peaks of 14 V, +0.1 dBFS): its ugly overload;
///   - NE5534, the op-amp of most clean desks (SSL, Neve, Amek, Mackie Onyx): knee at 11.2 V (-1.8 dBFS), symmetric rails,
///     13 V/us, made to drive 600 ohms. The NE5532 is its dual and was a model of its own, which only differed
///     by a slew rate (9 V/us) that no signal ever met: its key now means this one.
/// - Tubes, preamp triodes in a common cathode stage (Norman Koren's model, see [`TubeStage`]), driven in volts:
///   with the GAIN pot in the middle, the 12AX7 starts to clip at [`TUBE_CLIP_LEVEL`] (+20 dBu, -2 dBFS), so it
///   colors from -8 dBFS; the others clip at their own levels:
///   - 12AX7, the usual stage;
///   - 12AX7 V (vintage): biased cold, clipping first towards cutoff, rich in even harmonics;
///   - 12AX7 H (hot): biased hot on a higher supply, clipping alike on both sides, stronger in odd harmonics;
///   - 12AT7 and 12AU7: less gain, so more headroom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GainModel {
    Flat,
    OpAmp4558,
    Tube12AX7,
    Tube12AX7Vintage,
    Tube12AX7Hot,
    OpAmp5534,
    OpAmpTL072,
    Tube12AT7,
    Tube12AU7,
}

impl GainModel {
    /// The order the models are offered in: flat, the op-amps, the tubes
    pub const DISPLAY_ORDER: [GainModel; 9] = [
        GainModel::Flat,
        GainModel::OpAmp4558,
        GainModel::OpAmpTL072,
        GainModel::OpAmp5534,
        GainModel::Tube12AX7,
        GainModel::Tube12AX7Vintage,
        GainModel::Tube12AX7Hot,
        GainModel::Tube12AT7,
        GainModel::Tube12AU7,
    ];

    /// The permanent key of the model, as saved in projects
    pub fn key(self) -> &'static str {
        match self {
            GainModel::Flat => "flat",
            GainModel::OpAmp4558 => "4558",
            GainModel::Tube12AX7 => "12ax7",
            GainModel::Tube12AX7Vintage => "12ax7-vintage",
            GainModel::Tube12AX7Hot => "12ax7-hot",
            GainModel::OpAmp5534 => "5534",
            GainModel::OpAmpTL072 => "tl072",
            GainModel::Tube12AT7 => "12at7",
            GainModel::Tube12AU7 => "12au7",
        }
    }

    pub fn from_key(key: &str) -> Option<GainModel> {
        // "5532" was a model of its own, the same as the 5534 in all that was ever heard
        let key = if key == "5532" { "5534" } else { key };
        Self::DISPLAY_ORDER.into_iter().find(|m| m.key() == key)
    }

    /// The op-amp's equivalent input noise voltage, V per root Hz (the datasheets' typical figures at 1 kHz:
    /// NE5534 3.5 nV, RC4558 8 nV, TL072 18 nV); a tube's, at its grid: its shot noise as the thermal noise of
    /// 2.5 / gm ohms (the datasheets' transconductances: 12AX7 1.6 mA/V, 5.1 nV; 12AT7 5.5 mA/V, 2.7 nV; 12AU7
    /// 2.2 mA/V, 4.3 nV), without its flicker noise; `None` for FLAT
    pub fn noise_density(self) -> Option<f32> {
        match self {
            GainModel::Tube12AX7 | GainModel::Tube12AX7Vintage | GainModel::Tube12AX7Hot => Some(5.1e-9),
            GainModel::Tube12AT7 => Some(2.7e-9),
            GainModel::Tube12AU7 => Some(4.3e-9),
            GainModel::OpAmp5534 => Some(3.5e-9),
            GainModel::OpAmp4558 => Some(8.0e-9),
            GainModel::OpAmpTL072 => Some(18.0e-9),
            _ => None,
        }
    }

    /// The RMS, in the signal's units, of the stage's noise at its output over the whole band of `sample_rate`.
    /// A tube's is its grid's, on the grid's own scale (the pot drives the grid and the stage is brought back to
    /// unity, so it does not follow the pot). An op-amp's is
    /// for a stage of gain `gain` (its noise gain is that, and never under 1): the voltage noise alone, on the
    /// desk's scale ([`VOLTS_PER_UNIT`]). The source's and the feedback network's thermal noise
    /// and the op-amp's current noise are not in it
    pub fn noise_rms(self, gain: f32, sample_rate: f32) -> Option<f32> {
        let density = self.noise_density()?;
        if self.is_tube() {
            return Some(density * (sample_rate * 0.5).max(0.0).sqrt() / tube_models().volts_per_unit);
        }
        Some(density * (sample_rate * 0.5).max(0.0).sqrt() * gain.max(1.0) / VOLTS_PER_UNIT)
    }

    pub fn is_tube(self) -> bool {
        matches!(
            self,
            GainModel::Tube12AX7
                | GainModel::Tube12AX7Vintage
                | GainModel::Tube12AX7Hot
                | GainModel::Tube12AT7
                | GainModel::Tube12AU7
        )
    }

    pub fn is_op_amp(self) -> bool {
        matches!(self, GainModel::OpAmp4558 | GainModel::OpAmp5534 | GainModel::OpAmpTL072)
    }
}

/// What an op-amp model is like
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpAmpSpec {
    /// Where it starts to saturate, linear
    pub knee: f32,
    /// Where it saturates towards with no load, linear
    pub rail: f32,
    /// The negative side's knee and rail relative to the positive one's
    pub negative_rail_ratio: f32,
    /// V/us
    pub slew_rate: f32,
    /// A it can drive before its swing gives way
    pub output_current: f32,
    /// Hz
    pub gain_bandwidth: f32,
    /// V of its output stage's dead band (class AB), 0 for none worth modelling
    pub crossover: f32,
    /// Below this input (linear) its output flips to the positive rail; 0 for none
    pub common_mode_limit: f32,
}

/// The load the op-amps drive, as a desk's line driver does: 600 ohms
pub const LOAD: f32 = 600.0;
/// Where FLAT would clip on a desk, for its CLIP LED (an op-amp's rail of 16 V, +1.3 dBFS)
pub const FLAT_CLIP_LEVEL: f32 = 16.0 / VOLTS_PER_UNIT;

pub fn op_amp_spec(model: GainModel) -> OpAmpSpec {
    // Knee and rail in volts (on +-18 V), negative side, slew rate, output current into 600 ohms, gain bandwidth,
    // crossover dead band, common mode limit (V- + 4 V, in units)
    let spec =
        |knee: f32, rail: f32, negative_rail_ratio, slew_rate, output_current, gain_bandwidth, crossover, limit| {
            OpAmpSpec {
                knee: knee / VOLTS_PER_UNIT,
                rail: rail / VOLTS_PER_UNIT,
                negative_rail_ratio,
                slew_rate,
                output_current,
                gain_bandwidth,
                crossover,
                common_mode_limit: limit,
            }
        };
    match model {
        GainModel::OpAmp5534 => spec(11.22, 16.0, 1.0, 13.0, 0.026, 10e6, 0.0, 0.0),
        GainModel::OpAmpTL072 => spec(8.91, 14.8, 0.97, 13.0, 0.015, 3e6, 0.0, -14.0 / VOLTS_PER_UNIT),
        _ => spec(8.0, 16.0, 0.95, 1.7, 0.02, 3e6, 0.04, 0.0), // 4558
    }
}

/// Where an op-amp's output saturates towards, linear: its rail, or lower if it cannot drive the load that far
pub fn op_amp_rail(model: GainModel) -> f32 {
    let spec = op_amp_spec(model);
    spec.rail.min(spec.output_current * LOAD / VOLTS_PER_UNIT)
}

/// The op-amp's transfer function: linear up to the knee, then softly towards the rail (see [`op_amp_rail`]); for
/// the TL072, the output flips to the positive rail when the input goes past its common mode range
pub fn op_amp(model: GainModel, sample: f32) -> f32 {
    op_amp_with(&op_amp_spec(model), op_amp_rail(model), sample)
}

/// [`op_amp`] with the model's spec and rail worked out by the caller (once per block, not at each sample)
#[inline]
pub fn op_amp_with(spec: &OpAmpSpec, rail: f32, sample: f32) -> f32 {
    if spec.common_mode_limit != 0.0 && sample < spec.common_mode_limit {
        return rail; // phase reversal
    }
    let scale = if sample < 0.0 { spec.negative_rail_ratio } else { 1.0 };
    let knee = spec.knee * scale;
    let magnitude = sample.abs();
    if magnitude <= knee {
        return sample;
    }
    let span = (rail - spec.knee) * scale;
    (knee + span * tanhf((magnitude - knee) / span)).copysign(sample)
}

/// The tubes' stages, built once for the whole program (when the first gain stage is prepared)
struct TubeModels {
    ax7: TubeModel,
    ax7_cold: TubeModel,
    ax7_hot: TubeModel,
    at7: TubeModel,
    au7: TubeModel,
    /// Volts at the grid per unit of the signal with the GAIN pot in the middle: the 12AX7 starts to clip at
    /// [`TUBE_CLIP_LEVEL`]; the other tubes, at their own levels
    volts_per_unit: f32,
}

/// The tubes, in the common cathode stage of [`TubeCircuit`]. Koren's parameters (mu, ex, kg1, kp, kvb) and the
/// datasheets' capacitances (grid to plate, grid to cathode); usual plate and cathode resistors for each tube. The
/// 12AX7 V and H are the 12AX7 biased cold (a larger cathode resistor: it clips first towards cutoff, rich in even
/// harmonics) and hot on a higher supply (a smaller cathode resistor: both sides clip alike, stronger in odd
/// harmonics).
fn tube_models() -> &'static TubeModels {
    static MODELS: OnceLock<TubeModels> = OnceLock::new();
    MODELS.get_or_init(|| {
        let triode = |mu, ex, kg1, kp, kvb, grid_to_plate, grid_to_cathode| Triode {
            mu,
            ex,
            kg1,
            kp,
            kvb,
            grid_to_plate,
            grid_to_cathode,
        };
        let ax7 = triode(100.0, 1.4, 1060.0, 600.0, 300.0, 1.7e-12, 1.6e-12);
        let at7 = triode(60.0, 1.35, 460.0, 300.0, 300.0, 1.5e-12, 2.2e-12);
        let au7 = triode(21.5, 1.3, 1180.0, 84.0, 300.0, 1.5e-12, 1.6e-12);
        let ax7_model = TubeModel::new(TubeCircuit::new(ax7, 250.0, 100e3, 1.5e3, 22e-6));
        let volts_per_unit = ax7_model.headroom as f32 / TUBE_CLIP_LEVEL;
        TubeModels {
            ax7: ax7_model,
            ax7_cold: TubeModel::new(TubeCircuit::new(ax7, 250.0, 100e3, 2.7e3, 22e-6)),
            ax7_hot: TubeModel::new(TubeCircuit::new(ax7, 330.0, 100e3, 1.0e3, 22e-6)),
            at7: TubeModel::new(TubeCircuit::new(at7, 250.0, 47e3, 820.0, 22e-6)),
            au7: TubeModel::new(TubeCircuit::new(au7, 250.0, 47e3, 1.5e3, 22e-6)),
            volts_per_unit,
        }
    })
}

fn tube_model(model: GainModel) -> &'static TubeModel {
    let m = tube_models();
    match model {
        GainModel::Tube12AX7Vintage => &m.ax7_cold,
        GainModel::Tube12AX7Hot => &m.ax7_hot,
        GainModel::Tube12AT7 => &m.at7,
        GainModel::Tube12AU7 => &m.au7,
        _ => &m.ax7,
    }
}

/// The triode of a tube model (its Koren parameters), for checking it against the tube's datasheet
pub fn tube_triode(model: GainModel) -> Triode {
    tube_model(model).circuit.tube
}

/// The op-amp's full power bandwidth (Hz) at @p volts peak: the highest frequency at which a sine of that amplitude
/// is not limited by the slew rate, SR / (2 pi V) (the datasheets' definition)
pub fn full_power_bandwidth(model: GainModel, volts: f32) -> f32 {
    op_amp_spec(model).slew_rate * 1e6 / (2.0 * PI * volts)
}

/// The op-amp's closed loop bandwidth (Hz) at a noninverting gain of @p gain: the gain bandwidth product over it
/// (the datasheets' GBW)
pub fn closed_loop_bandwidth(model: GainModel, gain: f32) -> f32 {
    op_amp_spec(model).gain_bandwidth / gain.max(1.0)
}

/// The tube's static curve, with unity gain and the same polarity for small signals, and no offset
pub fn tube(model: GainModel, sample: f32) -> f32 {
    let stage = tube_model(model);
    let volts = tube_models().volts_per_unit;
    stage.at(sample * volts).plate / (stage.gain * f64::from(volts)) as f32
}

/// Where a tube starts to clip, linear, with the GAIN pot in the middle ([`TUBE_CLIP_LEVEL`] for the 12AX7)
pub fn tube_clip_level(model: GainModel) -> f32 {
    tube_model(model).headroom as f32 / tube_models().volts_per_unit
}

/// The gain stage of an analog desk, used by the channels' strips and the master. It works at 4 times the sample
/// rate, so that its harmonics do not alias:
/// - op-amps: only the part the op-amp changes (its output minus its input, which is 0 below the knee) goes through
///   the oversampling, then is added to the signal, so below the knee the signal is untouched, bit for bit; blocks
///   far below the knee skip the oversampling. The op-amp's slew rate limits very loud, very high frequencies.
/// - tubes: the whole signal goes through a tube stage, in volts at its grid: the GAIN pot sets how hard it is
///   driven, and its output is brought back to unity gain. Either light (its curve, with the Miller capacitance,
///   blocking and sag approximated around it, then a DC blocker) or realistic (its circuit solved at each sample).
///
/// It measures how far it saturates and when it nears its limit, for the SAT and CLIP LEDs.
#[derive(Clone, Debug)]
pub struct GainStage {
    sample_rate: f32,
    upsamplers: [Upsampler<OVERSAMPLING_STAGES>; 2],
    downsamplers: [Downsampler<OVERSAMPLING_STAGES>; 2],
    /// The op-amp's output, which the slew rate limits
    slewed: [f32; 2],
    /// Of the last frame
    crossover_error: [f32; 2],
    dc_blocker: CrossfadedBiquad,
    /// Whether the oversamplers carry signal
    oversampling: bool,
    /// What they last carried
    model: GainModel,
    realistic: bool,
    tubes: [TubeStage; 2],
    saturation: f32,
    clip: bool,
}

impl GainStage {
    /// Prepared for @p sample_rate. The first one made also works out the tubes' curves, which takes a while.
    pub fn new(sample_rate: f32) -> Self {
        let tube = TubeStage::new(tube_model(GainModel::Tube12AX7), f64::from(sample_rate) * OVERSAMPLING as f64);
        let mut dc_blocker = CrossfadedBiquad::new(Shape::HighPass);
        dc_blocker.set_parameters(sample_rate, DC_BLOCKER_FREQUENCY, core::f32::consts::FRAC_1_SQRT_2, 1.0);
        Self {
            sample_rate,
            upsamplers: [Upsampler::new(sample_rate), Upsampler::new(sample_rate)],
            downsamplers: [Downsampler::new(sample_rate), Downsampler::new(sample_rate)],
            slewed: [0.0; 2],
            crossover_error: [0.0; 2],
            dc_blocker,
            oversampling: false,
            model: GainModel::Flat,
            realistic: false,
            tubes: [tube.clone(), tube],
            saturation: 0.0,
            clip: false,
        }
    }

    /// Forgets the oversamplers', the DC blocker's and the tubes' state
    pub fn reset(&mut self) {
        self.clear();
        self.slewed = [0.0; 2];
        self.crossover_error = [0.0; 2];
    }

    fn clear(&mut self) {
        for u in &mut self.upsamplers {
            u.reset();
        }
        for d in &mut self.downsamplers {
            d.reset();
        }
        self.dc_blocker.clear();
        if self.model.is_tube() {
            let model = tube_model(self.model);
            for t in &mut self.tubes {
                t.reset(model);
            }
        }
        self.oversampling = false;
    }

    fn use_model(&mut self, next: GainModel, realistic: bool) {
        if next == self.model && realistic == self.realistic {
            return;
        }
        self.model = next;
        self.realistic = realistic;
        self.crossover_error = [0.0; 2];
        if next.is_tube() {
            // No allocation: a tube stage is a few small matrices
            let stage = TubeStage::new(tube_model(next), f64::from(self.sample_rate) * OVERSAMPLING as f64);
            self.tubes = [stage.clone(), stage];
        }
        self.clear();
    }

    /// Processes both channels of @p frames with @p model, and measures them for the LEDs.
    /// @p realistic: for a tube, its circuit solved at each sample rather than approximated around its curve;
    /// @p drive: a factor on its input, undone at its output: where it saturates (a channel's tolerance)
    pub fn process(&mut self, frames: &mut [[f32; 2]], model: GainModel, realistic: bool, drive: f32) {
        if drive != 1.0 && model != GainModel::Flat {
            for frame in frames.iter_mut() {
                frame[0] *= drive;
                frame[1] *= drive;
            }
            self.process(frames, model, realistic, 1.0);
            let undo = 1.0 / drive;
            for frame in frames.iter_mut() {
                frame[0] *= undo;
                frame[1] *= undo;
            }
            return;
        }

        self.use_model(model, realistic && model.is_tube());

        let peak = frames.iter().fold(0.0f32, |p, f| p.max(f[0].abs()).max(f[1].abs()));
        self.measure(peak, model);
        if model == GainModel::Flat {
            return;
        }

        let mut oversampled = [0.0f32; 8];
        if model.is_tube() {
            // In volts at the grid, and back to unity gain and the same polarity
            let stage = tube_model(model);
            let volts = tube_models().volts_per_unit;
            let back = 1.0 / (stage.gain * f64::from(volts)) as f32;
            let exact = EXACT_CIRCUIT.with(std::cell::Cell::get);
            for frame in frames.iter_mut() {
                for ch in 0..2 {
                    self.upsamplers[ch].process(&mut oversampled, frame[ch]);
                    let tube = &mut self.tubes[ch];
                    if self.realistic {
                        // The circuit's coupling capacitors take the offset away
                        if exact {
                            for sample in &mut oversampled[..OVERSAMPLING] {
                                *sample = tube.process_circuit_exact(stage, *sample * volts) * back;
                            }
                        } else {
                            for sample in &mut oversampled[..OVERSAMPLING] {
                                *sample = tube.process_circuit(stage, *sample * volts) * back;
                            }
                        }
                        frame[ch] = self.downsamplers[ch].process(&mut oversampled);
                    } else {
                        for sample in &mut oversampled[..OVERSAMPLING] {
                            *sample = tube.process_light(stage, *sample * volts) * back;
                        }
                        let down = self.downsamplers[ch].process(&mut oversampled);
                        frame[ch] = self.dc_blocker.process(down, ch, 1.0);
                    }
                }
            }
            self.oversampling = true;
            return;
        }

        let spec = op_amp_spec(model);
        if spec.crossover > 0.0 {
            self.process_crossover(frames, &spec);
        }

        // Op-amp: far below the knee, nothing more to do
        if peak < spec.knee * spec.negative_rail_ratio / 4.0 {
            if self.oversampling {
                self.clear();
            }
            if let Some(last) = frames.last() {
                self.slewed = *last;
            }
            return;
        }

        let rail = op_amp_rail(model);
        // The slew rate in units per oversampled frame
        let max_step = spec.slew_rate * 1e6 / VOLTS_PER_UNIT / (self.sample_rate * OVERSAMPLING as f32);
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                // What the op-amp changes, at the oversampled rate
                self.upsamplers[ch].process(&mut oversampled, frame[ch]);
                for sample in &mut oversampled[..OVERSAMPLING] {
                    let target = op_amp_with(&spec, rail, *sample);
                    self.slewed[ch] += (target - self.slewed[ch]).clamp(-max_step, max_step);
                    *sample = self.slewed[ch] - *sample;
                }
                frame[ch] += self.downsamplers[ch].process(&mut oversampled);
            }
        }
        self.oversampling = true;
    }

    fn measure(&mut self, peak: f32, model: GainModel) {
        let mut saturation = 0.0f32;
        let mut limit = FLAT_CLIP_LEVEL;
        if model.is_op_amp() {
            let spec = op_amp_spec(model);
            let knee = spec.knee * spec.negative_rail_ratio;
            let rail = op_amp_rail(model) * spec.negative_rail_ratio;
            saturation = ((peak - knee) / (rail - knee)).clamp(0.0, 1.0);
            limit = rail;
        } else if model.is_tube() {
            // From 6 dB below where it starts to clip to 6 dB above, where it clips hard
            let clip = tube_clip_level(model);
            let level = if peak > 0.0 { amp_to_dbfs(peak / clip) } else { -TUBE_COLOR_RANGE };
            saturation = ((level + TUBE_COLOR_RANGE / 2.0) / TUBE_COLOR_RANGE).clamp(0.0, 1.0);
            limit = clip * 2.0;
        }
        // The LEDs show the most since they were last read
        self.saturation = self.saturation.max(saturation);
        if peak >= limit * CLIP_WARNING {
            self.clip = true;
        }
    }

    /// How far the stage saturated since the last call, 0 (clean) to 1 (fully), for the SAT LED: for an op-amp,
    /// from its knee to its rail; for a tube, from 6 dB below where it starts to clip to 6 dB above
    pub fn take_saturation(&mut self) -> f32 {
        core::mem::take(&mut self.saturation)
    }

    /// Whether the stage came within 3 dB of clipping since the last call, for the CLIP LED
    pub fn take_clip(&mut self) -> bool {
        core::mem::take(&mut self.clip)
    }

    /// The 4558's crossover distortion, at every level: the output stage's dead band, -d tanh(x / d), as the
    /// op-amp's feedback reduces it: divided by its loop gain, its open loop gain at low frequencies and its gain
    /// bandwidth over the frequency above (so its derivative)
    fn process_crossover(&mut self, frames: &mut [[f32; 2]], spec: &OpAmpSpec) {
        const OPEN_LOOP_GAIN: f32 = 2e5;
        let band = spec.crossover / VOLTS_PER_UNIT;
        let derivative = self.sample_rate / (2.0 * PI * spec.gain_bandwidth);
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                let error = -band * tanhf(frame[ch] / band);
                frame[ch] += (error - self.crossover_error[ch]) * derivative + error / OPEN_LOOP_GAIN;
                self.crossover_error[ch] = error;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 5532's key still reads (as the 5534), and the op-amps' noise is their datasheets': over 20 kHz at
    /// unity gain, the 5534's 3.5 nV per root Hz is 0.5 uV, 150 dB under its 16 V rail (-124 dBu, 128 dB under
    /// 0 VU)
    #[test]
    fn the_5532_key_and_the_op_amps_noise() {
        assert_eq!(GainModel::from_key("5532"), Some(GainModel::OpAmp5534));
        assert!(GainModel::DISPLAY_ORDER.iter().all(|m| m.key() != "5532"));
        let rms = GainModel::OpAmp5534.noise_rms(1.0, 40000.0).unwrap();
        let below_rail = 20.0 * (rms * VOLTS_PER_UNIT / 16.0).log10();
        assert!((below_rail + 150.2).abs() < 0.5, "{below_rail}");
        let below_vu = 20.0 * (rms / (0.125_892_54 * std::f32::consts::FRAC_1_SQRT_2)).log10();
        assert!((below_vu + 127.9).abs() < 0.5, "{below_vu}");
        // the desk's headroom: the 5534 starts to saturate 16 dB over 0 VU and its rail is 19 dB over it
        let spec = op_amp_spec(GainModel::OpAmp5534);
        assert!(
            (20.0 * spec.knee.log10() + 1.8).abs() < 0.2
                && (20.0 * op_amp_rail(GainModel::OpAmp5534).log10() - 1.1).abs() < 0.2
        );
        // more with gain, never less than at unity; the noisier chips are noisier; a tube or flat has none here
        assert!((GainModel::OpAmp5534.noise_rms(4.0, 40000.0).unwrap() / rms - 4.0).abs() < 1e-3);
        assert_eq!(GainModel::OpAmp5534.noise_rms(0.1, 40000.0), Some(rms));
        assert!(
            GainModel::OpAmpTL072.noise_rms(1.0, 40000.0).unwrap()
                > GainModel::OpAmp4558.noise_rms(1.0, 40000.0).unwrap()
        );
        assert!(GainModel::OpAmp4558.noise_rms(1.0, 40000.0).unwrap() > rms);
        // a tube's noise is its grid's, whatever the pot: the 12AX7's 0.7 uV over 20 kHz against a grid that
        // clips at about a volt, so more than 100 dB under 0 VU
        let tube = GainModel::Tube12AX7.noise_rms(1.0, 40000.0).unwrap();
        assert_eq!(GainModel::Tube12AX7.noise_rms(8.0, 40000.0), Some(tube));
        let below_vu = 20.0 * (tube / (0.125_892_54 * std::f32::consts::FRAC_1_SQRT_2)).log10();
        assert!(below_vu < -100.0 && below_vu > -125.0, "{below_vu}");
        assert_eq!(GainModel::Flat.noise_rms(1.0, 40000.0), None);
    }

    #[test]
    fn op_amps_are_clean_below_their_knee() {
        for model in GainModel::DISPLAY_ORDER.into_iter().filter(|m| m.is_op_amp()) {
            assert_eq!(op_amp(model, 0.25), 0.25);
            assert!(op_amp(model, 3.0) <= op_amp_rail(model) + 1e-4);
        }
    }

    #[test]
    fn tubes_are_unity_for_small_signals() {
        for model in GainModel::DISPLAY_ORDER.into_iter().filter(|m| m.is_tube()) {
            let y = tube(model, 0.01);
            assert!((y / 0.01 - 1.0).abs() < 0.02, "{model:?}: {y}");
        }
        assert!((tube_clip_level(GainModel::Tube12AX7) - TUBE_CLIP_LEVEL).abs() < 1e-6);
        // +20 dBu: 16 dB over 0 VU
        assert!((20.0 * TUBE_CLIP_LEVEL.log10() + 2.0).abs() < 0.1);
    }

    #[test]
    fn keys_round_trip() {
        for model in GainModel::DISPLAY_ORDER {
            assert_eq!(GainModel::from_key(model.key()), Some(model));
        }
    }
}
