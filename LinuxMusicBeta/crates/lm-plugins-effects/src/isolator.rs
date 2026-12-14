//! Isolator: a three-band DJ isolator, the kill-and-boost tone stage of a club mixer. Three knobs: the low band (a peak
//! at 100 Hz), the mid band (a peak at 1 kHz) and the high band (a shelf at 10 kHz), each from -70 dB (killed) to +6 dB,
//! 0 dB at rest.
//!
//! Ported to Rust from the swh-plugins `dj_eq_1901` (LADSPA label `dj_eq`, `dj_eq_mono`; Steve Harris, the descriptor's
//! copyright line "GPL"), distributed under the program's GPL-2.0-or-later. The sound is the original's, sample by
//! sample: the same peak and shelf biquads (the RBJ-style "eq_set_params" and "hs_set_params" of the swh `util/biquad.h`,
//! the peak's bandwidth 0.3 octaves, the shelf's slope 1.5 limited to 1), in the original's single precision, run in
//! the order low, mid, high on each side, and recomputed from the knobs at every piece. A mono channel is the mono
//! variant of the original: one signal through the chain, the same as a stereo channel carrying it on both sides.
//!
//! Signal path, per side: the low peak, then the mid peak, then the high shelf (all direct form I, `flush_to_zero` on
//! each output as in the original). The original sets its coefficients once per host piece, so a moved knob steps
//! there; here the gains glide over the piece (`Knobs::ramp`), and the coefficients follow them every
//! glide step, so a moved knob does not click. With the knobs still, the two are the same.
//!
//! The original reports a latency of 3 samples with an `XXX is this right?` comment. The chain is three causal IIR
//! sections with no lookahead, so the true latency is 0 samples; `latency()` is therefore the default 0 here, and the
//! A/B compares the outputs without any offset.
//!
//! The defaults are 0 dB on all three bands: the unit starts flat, as an isolator or EQ does, and the sound comes from
//! moving the knobs. (Its effect is heard as soon as a band is moved.)
//!
//! A non-finite input sample is taken as 0, so a NaN or infinity cannot poison the filters' memories.
//!
//! State, version 1: parameters `lowGain`, `midGain`, `highGain` (-70 to +6 dB, 0). No live frame: the original
//! publishes no measurement.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, mid, no_ports, starts_step};

pub const ID: &str = "isolator";
const KEYS: [&str; 3] = ["lowGain", "midGain", "highGain"];

/// The centres of the three bands (Hz), as the original
const LOW_HZ: f32 = 100.0;
const MID_HZ: f32 = 1000.0;
const HIGH_HZ: f32 = 10_000.0;
/// The peak bands' bandwidth (octaves) and the shelf's slope, as the original
const PEAK_BW: f32 = 0.3;
const SHELF_SLOPE: f32 = 1.5;
/// `LN_2_2` of the swh biquad: ln(2) / 2
const LN_2_2: f32 = 0.346_573_59;
/// A band's centre stays below this fraction of the sample rate: at the Nyquist frequency sin(w) is 0 and the peak's
/// coefficients would be infinite
const MAX_FRACTION: f32 = 0.45;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.isolator.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:isolator", 1)
            .param(ParamSpec::new("lowGain", -70.0, 6.0, 0.0).unit("dB"))
            .param(ParamSpec::new("midGain", -70.0, 6.0, 0.0).unit("dB"))
            .param(ParamSpec::new("highGain", -70.0, 6.0, 0.0).unit("dB")),
    ]
}

/// The original's `flush_to_zero`: an output whose exponent is below 2^-111 (or any denormal) becomes 0
#[inline]
fn flush_to_zero(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// One direct form I section of the swh biquad: `y = b0 x + b1 x1 + b2 x2 + a1 y1 + a2 y2`
#[derive(Clone, Copy, Default)]
struct Biquad {
    a1: f32,
    a2: f32,
    b0: f32,
    b1: f32,
    b2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    /// The original's `eq_set_params`: a peak of `gain` dB at `fc`, `bw` octaves wide
    fn peak(&mut self, fc: f32, gain: f32, bw: f32, fs: f32) {
        // (the original's LIMIT and its `2.0f * M_PI` make the frequency a double before it is stored as a float)
        let w = (2.0f64 * std::f64::consts::PI * f64::from(fc.clamp(1.0, MAX_FRACTION * fs)) / f64::from(fs)) as f32;
        let cw = w.cos();
        let sw = w.sin();
        let j = 10f64.powf(f64::from(gain * 0.025)) as f32;
        let g = sw * (LN_2_2 * bw.clamp(0.0001, 4.0) * w / sw).sinh();
        let a0r = 1.0 / (1.0 + (g / j));
        self.b0 = (1.0 + (g * j)) * a0r;
        self.b1 = (-2.0 * cw) * a0r;
        self.b2 = (1.0 - (g * j)) * a0r;
        self.a1 = -self.b1;
        self.a2 = ((g / j) - 1.0) * a0r;
    }

    /// The original's `hs_set_params`: a high shelf of `gain` dB at `fc`, with `slope` limited to 0.0001..1
    fn shelf(&mut self, fc: f32, gain: f32, slope: f32, fs: f32) {
        let w = (2.0f64 * std::f64::consts::PI * f64::from(fc.clamp(1.0, MAX_FRACTION * fs)) / f64::from(fs)) as f32;
        let cw = w.cos();
        let sw = w.sin();
        let a = 10f32.powf(gain * 0.025);
        let b = (f64::from((1.0 + a * a) / slope.clamp(0.0001, 1.0) - (a - 1.0) * (a - 1.0))).sqrt() as f32;
        let apc = cw * (a + 1.0);
        let amc = cw * (a - 1.0);
        let bs = b * sw;
        let a0r = 1.0 / (a + 1.0 - amc + bs);
        self.b0 = a0r * a * (a + 1.0 + amc + bs);
        self.b1 = a0r * -2.0 * a * (a - 1.0 + apc);
        self.b2 = a0r * a * (a + 1.0 + amc - bs);
        self.a1 = a0r * -2.0 * (a - 1.0 - apc);
        self.a2 = a0r * (-a - 1.0 + amc + bs);
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 + self.a1 * self.y1 + self.a2 * self.y2;
        let y = flush_to_zero(y);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    /// The memories only (the coefficients are set from the knobs at every piece)
    fn memory(&self) -> [f32; 4] {
        [self.x1, self.x2, self.y1, self.y2]
    }

    fn set_memory(&mut self, m: [f32; 4]) {
        [self.x1, self.x2, self.y1, self.y2] = m;
    }
}

/// One side's chain: the low peak, the mid peak, the high shelf
#[derive(Clone, Copy, Default)]
struct Chain {
    bands: [Biquad; 3],
}

struct Isolator {
    knobs: Knobs<3>,
    rate: f32,
    /// One chain per side
    sides: [Chain; 2],
}

impl Isolator {
    fn new(knobs: Knobs<3>, rate: f32) -> Self {
        Self { knobs, rate, sides: [Chain::default(); 2] }
    }

    /// The coefficients of the three bands for the gains (dB, the same on both sides)
    fn retune(&mut self, [lo, mid, hi]: [f32; 3]) {
        let rate = self.rate;
        for chain in &mut self.sides {
            chain.bands[0].peak(LOW_HZ, lo, PEAK_BW, rate);
            chain.bands[1].peak(MID_HZ, mid, PEAK_BW, rate);
            chain.bands[2].shelf(HIGH_HZ, hi, SHELF_SLOPE, rate);
        }
    }
}

impl Effect for Isolator {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let ramps = [0, 1, 2].map(|i| self.knobs.ramp(i));
        // (the coefficients follow the glide once for each of its steps, from the middle of the step, and are kept for
        // the pieces that go on with it: the host's blocks end where they like)
        let gliding = ramps.iter().any(|r| r.from != r.to);
        if !gliding || starts_step() {
            self.retune(ramps.map(mid));
        }
        {
            let (start, piece) = (0, n);
            for frame in &mut frames[start..piece] {
                for (side, chain) in self.sides.iter_mut().enumerate() {
                    // (a non-finite sample is taken as silence, so it cannot reach the memories)
                    let mut x = if frame[side].is_finite() { frame[side] } else { 0.0 };
                    for band in &mut chain.bands {
                        x = band.run(x);
                    }
                    frame[side] = x;
                }
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        for chain in &mut self.sides {
            for band in &mut chain.bands {
                band.set_memory([0.0; 4]);
            }
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the filters' memories go on where they were; the coefficients follow the knobs, and the gains' ramps
        // start where the old effect's ended
        for (new, old) in self.sides.iter_mut().zip(&old.sides) {
            for (n, o) in new.bands.iter_mut().zip(&old.bands) {
                n.set_memory(o.memory());
            }
        }
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(Isolator::new(knobs, rate)))
}
