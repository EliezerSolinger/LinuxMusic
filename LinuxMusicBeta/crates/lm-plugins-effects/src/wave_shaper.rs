//! Wave Shaper (F-EFX: legacy `plugins/WaveShaper`): an input gain, a drawn transfer curve (mirrored for the
//! negative side), an output gain. Rack face: "DUNMORE HS-20 Harmonic Saturator", a hybrid of the late seventies, an
//! op-amp front end, a curve with no folding back, a transistor output stage.
//!
//! The unit is the signal path of such a box (docs/rack-sound.md), with the legacy curve at its heart:
//! - an input coupling capacitor (8 Hz, one pole) and an op-amp buffer that is clean up to 22 dB over 0 VU and then
//!   rounds off (`Colour::OpAmp`, its curve used directly);
//! - the input gain, then the drawn curve; the whole nonlinear part runs at 4 times the engine's rate, so what the
//!   curve, the clip and the output stage make does not fold back below half the rate;
//! - the curve is read between its points by a cubic through them (the legacy one by straight lines, whose corners
//!   are harmonics of their own), odd about the origin, and past full scale it goes on with the slope it ended with
//!   (0 to 2: a straight line stays straight, a curve drawn flat at the top stays flat);
//! - the input clip switch is the box's hard clip at full scale, ahead of the curve;
//! - the transistor output stage: a soft symmetric curve `x / sqrt(1 + (x / c)^2)`, c 22 dB over 0 VU, unity for
//!   small signals, third harmonic first (A^2 / 8 of it at the peak A / c) and a compression of the loud ones;
//! - the box's floor, -90 dBFS of hiss, ahead of the output level (so the level knob takes it along), then the
//!   output gain.
//!
//! Defects of the legacy algorithm, fixed: it ran at the engine's rate, so the corners of a drawn curve and the hard
//! clip folded back (a 7 kHz tone through the hard clip at gain 5 left its folded products only 21 dB under it, now
//! 71 dB; a drawn curve with corners, -32 and -7 dB, now -60 and -40; see the tests); past full scale it went on at `value * last point`, so a curve drawn flat at the top
//! turned back into a straight line (a 4 times louder input came out 4 times louder, not clipped); a non-finite
//! input came out as it was (here it is taken as silence, so a bad sample cannot stay in the filters).
//!
//! State, version 1: parameters `inputGain` and `outputGain` (0–5, 1; ramped over the piece in which they change, as
//! the legacy value buffers over a period), `clipInput` (a switch, off); field `shape`: the curve, 200 points from 0
//! to 1 for the input levels 1/200 to 1 (a straight line by default). A curve of another length is read as a curve
//! over the same range (resampled linearly).
//!
//! Live frame (8 bytes): the peak of each side after the input gain since the last frame, two little-endian f32.
//!
//! Measured (48 kHz, a sine at 0 VU = -18 dBFS, left side): gain at 1 kHz -0.03 dB at the defaults (-0.05 at 100 Hz,
//! -0.67 at 20 Hz, -2.2 at 10 Hz, -0.02 at 20 kHz); harmonics of 997 Hz at 0 VU: third 0.078 %, second 0.00005 %;
//! at +8 dB 0.49 % (gain -0.13 dB), at +18 dB (full scale) 4.1 % (gain -1.1 dB), the second never above 1e-6; floor
//! with silence -90.0 dBFS (+6 dB with the level at 2); a 7 kHz tone clipped at gain 5 has its folded products at
//! -71 dB (legacy -21); a gain change of 1 to 5 on a 0.05 tone at 100 Hz steps 0.0067 at most.

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, NOMINAL, db};
use lm_dsp::distortion_effects::{WaveShape, default_wave_shape};
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, reals};

pub const ID: &str = "waveshaper";
const KEYS: [&str; 3] = ["inputGain", "outputGain", "clipInput"];
pub const POINTS: usize = 200;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.waveshaper.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    // The curve's window shows where the input is on the curve: the peak of each side after the input gain since the
    // last frame, two little-endian f32
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let line = Value::list(default_wave_shape().iter().map(|v| Value::real(f64::from(*v)).unwrap_or(Value::NULL)));
    vec![
        NodeSchema::new("plugin:waveshaper", 1)
            .param(ParamSpec::new("inputGain", 0.0, 5.0, 1.0))
            .param(ParamSpec::new("outputGain", 0.0, 5.0, 1.0))
            .param(ParamSpec::new("clipInput", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(
                FieldSpec::new("shape", FieldKind::List(Box::new(FieldKind::Real { min: 0.0, max: 1.0 })))
                    .default(line),
            ),
    ]
}

/// The state's curve, resampled to [`POINTS`] points if it has another length (an empty one is the straight line)
pub fn curve(points: &[f64]) -> WaveShape {
    match points.len() {
        0 => default_wave_shape(),
        1 => [points[0] as f32; POINTS],
        n if n == POINTS => core::array::from_fn(|i| points[i] as f32),
        n => core::array::from_fn(|i| {
            let x = i as f64 * (n - 1) as f64 / (POINTS - 1) as f64;
            let j = (x.floor() as usize).min(n - 2);
            let t = x - j as f64;
            (points[j] + (points[j + 1] - points[j]) * t) as f32
        }),
    }
}

/// The engine's rate is oversampled by this much around the curve
const OS: usize = 4;
/// Where the input buffer and the output stage round off, dB over 0 VU
const INPUT_HEADROOM: f32 = 22.0;
const OUTPUT_HEADROOM: f32 = 22.0;
/// The box's floor, dBFS RMS
const FLOOR: f32 = -90.0;
/// The input coupling's corner, Hz
const COUPLING: f32 = 8.0;
/// The curve's points as a table: the mirror of the first, the origin, the 200 points, and one more that goes on
/// along the last segment, so that the cubic of every segment has its four neighbours
type Knots = [f32; POINTS + 3];

fn knots(shape: &WaveShape) -> Knots {
    let mut k = [0.0; POINTS + 3];
    k[0] = -shape[0];
    k[2..POINTS + 2].copy_from_slice(shape);
    k[POINTS + 2] = 2.0 * shape[POINTS - 1] - shape[POINTS - 2];
    k
}

/// The curve at a level `a` (0 or more): Catmull-Rom through the points inside full scale, the last slope (0 to 2)
/// beyond it
#[inline]
fn curve_at(k: &Knots, slope: f32, a: f32) -> f32 {
    let pos = a * POINTS as f32;
    if pos >= POINTS as f32 {
        return k[POINTS + 1] + slope * (a - 1.0);
    }
    let j = pos as usize;
    let t = pos - j as f32;
    let p = [k[j], k[j + 1], k[j + 2], k[j + 3]];
    let v = p[1]
        + 0.5
            * t
            * (p[2] - p[0]
                + t * (2.0 * p[0] - 5.0 * p[1] + 4.0 * p[2] - p[3] + t * (3.0 * (p[1] - p[2]) + p[3] - p[0])));
    v.clamp(0.0, 1.0)
}

struct Shaper {
    knobs: Knobs<3>,
    knots: Knots,
    slope: f32,
    band: Band,
    up: [Upsampler<2>; 2],
    down: [Downsampler<2>; 2],
    hiss: Hiss,
    /// The input's peaks after the input gain, for the window
    peaks: [f32; 2],
}

impl Shaper {
    fn new(knobs: Knobs<3>, shape: WaveShape, rate: f32, seed: u64) -> Self {
        let slope = ((shape[POINTS - 1] - shape[POINTS - 2]) * POINTS as f32).clamp(0.0, 2.0);
        Self {
            knobs,
            knots: knots(&shape),
            slope,
            band: Band::new(COUPLING, rate, rate),
            up: [Upsampler::new(rate), Upsampler::new(rate)],
            down: [Downsampler::new(rate), Downsampler::new(rate)],
            hiss: Hiss::new(seed),
            peaks: [0.0; 2],
        }
    }
}

impl Effect for Shaper {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        5
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let (gain, level, clip) = (k.ramp(0), k.ramp(1), k.on(2));
        let n = frames.len();
        let (c_in, c_out) = (NOMINAL * db(INPUT_HEADROOM), NOMINAL * db(OUTPUT_HEADROOM));
        // (a sample that is not a number would stay in the filters)
        for frame in frames.iter_mut() {
            for v in frame.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        self.band.process(frames);
        for (f, frame) in frames.iter_mut().enumerate() {
            let g = gain.at(f, n);
            self.peaks = [self.peaks[0].max((frame[0] * g).abs()), self.peaks[1].max((frame[1] * g).abs())];
            for ch in 0..2 {
                let mut buf = [0.0f32; 8];
                self.up[ch].process(&mut buf, frame[ch]);
                for (i, x) in buf[..OS].iter_mut().enumerate() {
                    // the buffer, the gain (gliding over the frame's four points), the clip, the curve
                    let g = gain.at_over(f * OS + i, n, OS);
                    let mut v = Colour::OpAmp.shape(*x / c_in) * c_in * g;
                    if clip {
                        v = v.clamp(-1.0, 1.0);
                    }
                    let y = curve_at(&self.knots, self.slope, v.abs()).copysign(v);
                    *x = y / (1.0 + (y / c_out) * (y / c_out)).sqrt();
                }
                frame[ch] = self.down[ch].process(&mut buf);
            }
        }
        self.hiss.add(frames, FLOOR);
        for (f, frame) in frames.iter_mut().enumerate() {
            let g = level.at(f, n);
            frame[0] *= g;
            frame[1] *= g;
        }
        self.knobs.settle();
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.peaks);
        self.peaks = [0.0; 2];
    }

    fn reset(&mut self) {
        self.band.reset();
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.band, &mut old.band);
        std::mem::swap(&mut self.up, &mut old.up);
        std::mem::swap(&mut self.down, &mut old.down);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let shape = curve(&reals(state, "shape")?);
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x77a5_e200u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Shaper::new(knobs, shape, rate, seed))
    })
}
