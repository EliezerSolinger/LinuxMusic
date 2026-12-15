//! Phaser: a phase shifter. A chain of first-order all-pass stages (4, 6, 8 or 12) swept by an LFO and mixed back with
//! the dry signal, so that notches walk up and down the spectrum; with feedback round the chain for resonance.
//!
//! The unit (its rack face: "KELVARD Phase Shifter PS-12", a studio rack box of the seventies) is the signal path of
//! a JFET/OTA phase shifter of the Phase 90 and Bi-Phase family (docs/rack-sound.md). Figures measured at 48 kHz,
//! controls at their defaults unless said:
//! - everything runs at twice the engine's rate (a half-band pair in front and behind, in each side), so the cells'
//!   harmonics do not fold back: a 15 kHz tone at +12 dB over 0 VU leaves a residue of -69.8 dBFS (-64 dB under the
//!   tone; driven 18 dB into the cells as well it is -45.8, the harmonics of a squared-off wave being many). The
//!   pair delays the signal, dry and wet alike (they are mixed inside the unit), by `LATENCY` samples (measured on
//!   the dry signal at 300 to 600 Hz, within 0.6);
//! - an input coupling at 10 Hz and an op-amp input stage, clipping 18 dB over 0 VU;
//! - DRIVE (0 to 18 dB) pushes the signal into the cells and takes it out after them, so the level stays (18 dB
//!   costs 0.18 dB at 1 kHz) and only the color grows. The dry signal does not go through the cells;
//! - the cells: each all-pass stage is an OTA/FET integrator (a transconductor into a capacitor), `v = G curve(x -
//!   s)`, so it is not a perfect all-pass: its curve (a biased one, `Colour::Tube`, clipping 12 dB over 0 VU) brings
//!   a second harmonic first. With all the wet (MIX 100 %), 1 kHz: second 0.52 % and third 0.10 % at 0 VU, second
//!   2.9 % and third 0.45 % at +12 dB; at 300 Hz second 1.6 %; with DRIVE 18 dB at 0 VU second 6.5 % and third
//!   4.0 %. Each stage's frequency has its own tolerance (+-3 %, a fixed pattern), as no two real cells match. The
//!   stages are first-order all-passes in the topology-preserving form, stable and click-free while their frequency
//!   moves, at any sweep speed. The curve is lopsided, so a DC builds up along the chain: the wet side has its own
//!   coupling at 10 Hz;
//! - the sweep: a sine LFO moves the stages' frequency `f0` in octaves, not in hertz: `f0 = MANUAL * 2^(2 DEPTH
//!   LFO)` (LFO from -1 to 1, so DEPTH 100 % sweeps two octaves each way from MANUAL), computed for every sample.
//!   With N stages the notches of the mix lie at `f0 tan((2k+1) pi / 2N)` (k = 0, 1, ... under N/2): for 4 stages
//!   0.414 f0 and 2.414 f0, for 6 0.268, 1 and 3.73 f0, for 8 0.199, 0.668, 1.50, 5.03 f0, for 12 0.131 ... 7.60 f0.
//!   Measured at MANUAL 800 Hz, DEPTH 0, FEEDBACK 0, each of the 4 + 6 + 8 + 12 notches is within 2 % of that and
//!   more than 25 dB deep (4 stages: 329 and 1914 Hz against 331 and 1931). At 1 Hz, DEPTH 100 %, the notch passes
//!   a tone at the times the exponential law gives (within 12 ms);
//! - STAGES is a choice among the taps of one chain of 12 (4, 6, 8, 12): changing it crossfades the taps over 30 ms;
//! - the feedback takes the chosen tap back to the input of the first stage (through a coupling high-pass at 30 Hz,
//!   and one sample of delay at the doubled rate), `FEEDBACK` from -92 % to +92 %: positive feedback peaks where
//!   the chain's phase is a whole turn (at `f0 tan(k pi / N)`: f0 itself for 4 stages), negative peaks at the
//!   notches. At 4 stages, MIX 50 %: +80 % gives +7.3 dB at f0 (0 dB with none), -80 % gives -2.1 dB there and
//!   fills the notch at 331 Hz (-39 dB with none) up to +2.6 dB. The all-passes' gain is 1 and the cells bound the
//!   loop, so it never grows: at 100 % the unit's silence stays at -75.9 dBFS (the cells' noise, round the loop);
//! - MIX is a plain cross-fade of dry and wet: 50 % (the default) has the deepest notches, 100 % is only the phase;
//!   the unit is flat in level at 0 and at 100 % (-0.05 and -0.09 dB at 100 Hz, the couplings, nothing above);
//! - STEREO sets the angle between the two sides' LFOs, 0 to 180 degrees. A mono channel keeps it at 0;
//! - the cells' hiss, -84 dBFS before the chain (wet side only), and the output op-amp stage clipping 18 dB over
//!   0 VU, then the box's floor, -92 dBFS. The unit's noise: -92.0 dBFS with MIX 0, -89.5 at the default, -85.8 with
//!   all the wet.
//!
//! Every knob glides over 30 ms (the rate and the manual frequency in the logarithm), so a turned knob never clicks.
//!
//! LOW LATENCY (field `lowLatency`, off): the chain runs at the engine's rate instead of twice it (no half-band pair:
//! the latency is 0 instead of `LATENCY`; the cells' harmonics fold back more, and the feedback's one sample of delay is
//! twice as long) and only the cells up to the tap in use are computed (the crossfade of a change of STAGES keeps the
//! two taps' cells running). Measured in `docs/analogicos.md`.
//!
//! State, version 2 (1 had no `lowLatency`): parameters `rate` (0.02-12 Hz, 0.5), `depth` (0-100 %, 70), `manual` (80-3200 Hz, 800),
//! `feedback` (-100 to 100 %, 0), `stereo` (0-180 degrees, 0: the sides sweep together, as a mono phaser does), `mix`
//! (0-100 %, 50), `drive` (0-18 dB, 0); field `stages` (a choice: `4`, `6`, `8`, `12`; `6`). A change of STAGES rebuilds the unit, which adopts the old one's chain, loop and glides, so the taps still crossfade over 30 ms. The window's live frame: the stages' frequency `f0` in Hz and the LFO's
//! value (-1 to 1) of each side, four little-endian `f32` (left f0, right f0, left LFO, right LFO).

use lm_base::Result;
use lm_dsp::character::{Colour, NOMINAL, db};
use lm_dsp::math::TanhTable;
use lm_dsp::noise::White;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::low_latency;

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "phaser";
const KEYS: [&str; 7] = ["rate", "depth", "manual", "feedback", "stereo", "mix", "drive"];
/// The choice field `stages`: its keys, the number of stages each names
pub const STAGE_KEYS: [&str; 4] = ["4", "6", "8", "12"];
const DEFAULT_STAGES: usize = 1;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.phaser.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    // (the two modes' converters differ: a change of mode replaces the processor, the engine crossfades)
    tests: TestHints { no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:phaser", 2)
            .upgrade(1, low_latency::upgrade)
            .param(ParamSpec::new("rate", 0.02, 12.0, 0.5).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("depth", 0.0, 100.0, 70.0).unit("%"))
            .param(ParamSpec::new("manual", 80.0, 3200.0, 800.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("feedback", -100.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("stereo", 0.0, 180.0, 0.0).unit("°"))
            .param(ParamSpec::new("mix", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("drive", 0.0, 18.0, 0.0).unit("dB"))
            .field(FieldSpec::choice("stages", &STAGE_KEYS, STAGE_KEYS[DEFAULT_STAGES]))
            .field(low_latency::field()),
    ]
}

/// What the half-band pair in front and behind each side delays the signal by, samples (measured, dry, at 300 Hz)
pub const LATENCY: u32 = 4;
/// The stages of the chain, and the taps the STAGES knob chooses among
const CELLS: usize = 12;
pub const TAPS: [usize; 4] = [4, 6, 8, 12];
/// The cells' tolerance: each stage's own frequency, relative
const TOLERANCE: [f32; CELLS] = [1.0, 0.97, 1.03, 0.985, 1.02, 0.99, 1.015, 0.975, 1.025, 1.0, 0.98, 1.01];
/// How far DEPTH at 100 % sweeps the stages' frequency each way, octaves
pub const SWEEP_OCTAVES: f32 = 2.0;
/// The most the feedback brings back
const FEEDBACK_MAX: f32 = 0.92;
/// How fast the knobs are followed, ms
const GLIDE_MS: f32 = 30.0;
/// Where the cells clip, dB over 0 VU; the input and output op-amps likewise
const CELL_HEADROOM: f32 = 12.0;
const OP_AMP_HEADROOM: f32 = 18.0;
/// The cells' hiss (before the chain, wet side) and the box's floor, dBFS
const CELL_NOISE: f32 = -84.0;
const HISS: f32 = -92.0;
/// The couplings, Hz: at the input and round the feedback
const INPUT_COUPLING: f32 = 10.0;
const LOOP_COUPLING: f32 = 30.0;

/// The stages' frequency (Hz) for a MANUAL, a DEPTH (0 to 100) and an LFO value (-1 to 1): exponential in frequency
pub fn sweep_hz(manual: f32, depth: f32, lfo: f32) -> f32 {
    manual * (depth.clamp(0.0, 100.0) / 100.0 * SWEEP_OCTAVES * lfo).exp2()
}

#[inline]
fn flush(v: f32) -> f32 {
    if v.abs() < 1e-18 { 0.0 } else { v }
}

/// One side: its half-band pair, the cells' memories and the loop's
#[derive(Clone)]
struct Side {
    /// The half-band pair (none in the low latency mode: the chain runs at the engine's rate)
    pair: Option<(Upsampler<1>, Downsampler<1>)>,
    coupling: f32,
    /// The wet side's coupling capacitor's memory (the cells' curve is lopsided, and a DC builds up along the chain)
    wet_low: f32,
    cells: [f32; CELLS],
    /// What the chosen tap gave the last sample, after the loop's coupling, and the coupling's memory
    loop_out: f32,
    loop_low: f32,
    noise: White,
    hiss: White,
}

impl Side {
    fn new(rate: f32, seed: u64, doubled: bool) -> Self {
        Self {
            pair: doubled.then(|| (Upsampler::new(rate), Downsampler::new(rate))),
            coupling: 0.0,
            wet_low: 0.0,
            cells: [0.0; CELLS],
            loop_out: 0.0,
            loop_low: 0.0,
            noise: White::new(seed),
            hiss: White::new(seed ^ 0x9e37_79b9),
        }
    }

    fn reset(&mut self) {
        if let Some((up, down)) = self.pair.as_mut() {
            up.reset();
            down.reset();
        }
        self.coupling = 0.0;
        self.wet_low = 0.0;
        self.cells = [0.0; CELLS];
        self.loop_out = 0.0;
        self.loop_low = 0.0;
    }
}

struct Phaser {
    knobs: Knobs<7>,
    /// The tap in use (an index of `TAPS`), the field `stages`
    stage: usize,
    /// The rate the chain runs at (twice the engine's; the engine's in the low latency mode) and the factor
    rate: f32,
    factor: usize,
    low_latency: bool,
    sides: [Side; 2],
    /// Followed from the knobs, sample by sample: the sweep's rate, its depth, ln of MANUAL, the feedback, the
    /// stereo angle (radians), the mix, the drive, and each tap's weight
    rate_now: f32,
    depth: f32,
    ln_manual: f32,
    feedback: f32,
    offset: f32,
    mix: f32,
    drive: f32,
    weights: [f32; 4],
    phase: f64,
    /// The sweep now: f0 and the LFO of each side, for the live frame
    shown: [f32; 4],
}

/// The target of every knob, in the units the loop follows
struct Targets {
    rate: f32,
    depth: f32,
    ln_manual: f32,
    feedback: f32,
    offset: f32,
    mix: f32,
    drive: f32,
    weights: [f32; 4],
}

impl Phaser {
    fn new(knobs: Knobs<7>, stage: usize, rate: f32, seed: u64, low_latency: bool) -> Self {
        let t = Self::targets(&knobs, stage);
        let factor = if low_latency { 1 } else { 2 };
        Self {
            knobs,
            stage,
            rate: rate * factor as f32,
            factor,
            low_latency,
            sides: [
                Side::new(rate, seed, !low_latency),
                Side::new(rate, seed.rotate_left(17) ^ 0x51ed_270b, !low_latency),
            ],
            rate_now: t.rate,
            depth: t.depth,
            ln_manual: t.ln_manual,
            feedback: t.feedback,
            offset: t.offset,
            mix: t.mix,
            drive: t.drive,
            weights: t.weights,
            phase: 0.0,
            shown: [t.ln_manual.exp(), t.ln_manual.exp(), 0.0, 0.0],
        }
    }

    fn targets(k: &Knobs<7>, stage: usize) -> Targets {
        let mut weights = [0.0; 4];
        weights[stage.min(3)] = 1.0;
        Targets {
            rate: k.get(0).clamp(0.02, 12.0),
            depth: k.get(1).clamp(0.0, 100.0),
            ln_manual: k.get(2).clamp(80.0, 3200.0).ln(),
            feedback: k.get(3).clamp(-100.0, 100.0) / 100.0 * FEEDBACK_MAX,
            offset: k.get(4).clamp(0.0, 180.0).to_radians(),
            mix: k.get(5).clamp(0.0, 100.0) / 100.0,
            drive: db(k.get(6).clamp(0.0, 18.0)),
            weights,
        }
    }
}

impl Effect for Phaser {
    // the angle between the sides' LFOs
    const MONO_REST: &'static [(usize, f32)] = &[(4, 0.0)];

    fn latency(&self) -> u32 {
        if self.low_latency { 0 } else { LATENCY }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let t = Self::targets(&self.knobs, self.stage);
        // (the glide is per sample at the engine's rate)
        let factor = self.factor;
        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * self.rate / factor as f32)).exp();
        let rate2 = self.rate;
        let input_hp = 1.0 - (-std::f32::consts::TAU * INPUT_COUPLING / rate2).exp();
        let loop_hp = 1.0 - (-std::f32::consts::TAU * LOOP_COUPLING / rate2).exp();
        let cell_clip = NOMINAL * db(CELL_HEADROOM);
        let op_clip = NOMINAL * db(OP_AMP_HEADROOM);
        let (cell_noise, hiss) = (db(CELL_NOISE), db(HISS));
        let nyquist = rate2 * 0.4;
        let tab = TanhTable::get();
        let inv_cell_clip = 1.0 / cell_clip;

        for frame in frames.iter_mut() {
            self.rate_now += (t.rate - self.rate_now) * glide;
            self.depth += (t.depth - self.depth) * glide;
            self.ln_manual += (t.ln_manual - self.ln_manual) * glide;
            self.feedback += (t.feedback - self.feedback) * glide;
            self.offset += (t.offset - self.offset) * glide;
            self.mix += (t.mix - self.mix) * glide;
            self.drive += (t.drive - self.drive) * glide;
            for (w, to) in self.weights.iter_mut().zip(t.weights) {
                *w += (to - *w) * glide;
            }
            self.phase = (self.phase + f64::from(self.rate_now) * std::f64::consts::TAU * factor as f64 / f64::from(rate2))
                % std::f64::consts::TAU;

            let lfo = [self.phase.sin() as f32, (self.phase + f64::from(self.offset)).sin() as f32];
            let manual = self.ln_manual.exp();
            let f0 = [sweep_hz(manual, self.depth, lfo[0]), sweep_hz(manual, self.depth, lfo[1])];
            self.shown = [f0[0], f0[1], lfo[0], lfo[1]];

            // (the two sides run in step through the chain: their cells are independent, and each cell waits for the
            // one before it, so side by side the processor has two chains of work to overlap)
            let mut ups = [[0.0f32; 8]; 2];
            let mut outs = [[0.0f32; 8]; 2];
            let mut big_gs = [[0.0f32; CELLS]; 2];
            for ch in 0..2 {
                let x = if frame[ch].is_finite() { frame[ch] } else { 0.0 };
                match self.sides[ch].pair.as_mut() {
                    Some((up, _)) => up.process(&mut ups[ch], x),
                    None => ups[ch][0] = x,
                }
                // (the sweep's frequency is the same for the two samples of the pair)
                let f = f0[ch].clamp(10.0, nyquist);
                let g = (std::f32::consts::PI * f / rate2).tan();
                for (b, tol) in big_gs[ch].iter_mut().zip(TOLERANCE) {
                    let gi = g * tol;
                    *b = gi / (1.0 + gi);
                }
            }
            // (the low latency mode computes the cells up to the highest tap that is heard, with a margin of the glide)
            let cells = if self.low_latency {
                (0..4).filter(|t| self.weights[*t] > 1e-5).map(|t| TAPS[t]).max().unwrap_or(0)
            } else {
                CELLS
            };
            for k in 0..factor {
                let mut dry = [0.0f32; 2];
                let mut v = [0.0f32; 2];
                for ch in 0..2 {
                    let side = &mut self.sides[ch];
                    // the input: coupling, op-amp
                    side.coupling += (ups[ch][k] - side.coupling) * input_hp;
                    dry[ch] = Colour::OpAmp.shape_fast(tab, (ups[ch][k] - side.coupling) / op_clip) * op_clip;
                    // the chain, driven: what comes back from the loop is summed in at its input
                    v[ch] = dry[ch] * self.drive + side.noise.next() * cell_noise + side.loop_out * self.feedback;
                }
                let mut wet = [0.0f32; 2];
                let mut tap = 0;
                let [side0, side1] = &mut self.sides;
                for i in 0..cells {
                    for (ch, side) in [&mut *side0, &mut *side1].into_iter().enumerate() {
                        let s = &mut side.cells[i];
                        let step = big_gs[ch][i] * Colour::Tube.shape_fast(tab, (v[ch] - *s) * inv_cell_clip) * cell_clip;
                        let lp = step + *s;
                        *s = flush(lp + step);
                        v[ch] = 2.0 * lp - v[ch];
                    }
                    if tap < 4 && i + 1 == TAPS[tap] {
                        wet[0] += self.weights[tap] * v[0];
                        wet[1] += self.weights[tap] * v[1];
                        tap += 1;
                    }
                }
                for ch in 0..2 {
                    let side = &mut self.sides[ch];
                    side.loop_low += (wet[ch] - side.loop_low) * loop_hp;
                    side.loop_out = flush(wet[ch] - side.loop_low);
                    side.wet_low = flush(side.wet_low + (wet[ch] - side.wet_low) * input_hp);
                    let w = (wet[ch] - side.wet_low) / self.drive;
                    let mixed = dry[ch] + (w - dry[ch]) * self.mix;
                    outs[ch][k] = Colour::OpAmp.shape_fast(tab, mixed / op_clip) * op_clip;
                }
            }
            for ch in 0..2 {
                let side = &mut self.sides[ch];
                let y = match side.pair.as_mut() {
                    Some((_, down)) => down.process(&mut outs[ch]),
                    None => outs[ch][0],
                };
                frame[ch] = y + side.hiss.next() * hiss;
            }
        }
    }

    fn reset(&mut self) {
        self.sides.iter_mut().for_each(Side::reset);
        self.phase = 0.0;
        // (the knobs' own glides are not sound: they start from where the knobs are)
        let t = Self::targets(&self.knobs, self.stage);
        (self.rate_now, self.depth, self.ln_manual, self.feedback) = (t.rate, t.depth, t.ln_manual, t.feedback);
        (self.offset, self.mix, self.drive, self.weights) = (t.offset, t.mix, t.drive, t.weights);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.sides, &mut old.sides);
        (self.rate_now, self.depth, self.ln_manual, self.feedback) =
            (old.rate_now, old.depth, old.ln_manual, old.feedback);
        (self.offset, self.mix, self.drive, self.weights) = (old.offset, old.mix, old.drive, old.weights);
        self.phase = old.phase;
        self.shown = old.shown;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let stage = StateView::new(state).choice("stages", |k| STAGE_KEYS.iter().position(|s| *s == k))?;
    let rate = cx.spec.sample_rate as f32;
    let low = low_latency::read(state)?;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x9ba5_e711u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Phaser::new(knobs, stage, rate, seed, low))
    })
}
