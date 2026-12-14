//! Frequency Shifter (F-FX-017: legacy `plugins/FrequencyShifter`): a single-sideband frequency shifter (or ring
//! modulator) with a delay in its feedback, an LFO on the shift, and the barberpole phaser it makes.
//!
//! The unit (rack face: "KESTREL FS-2, laboratory single sideband", a hybrid instrument of the eighties) is made
//! clean and exact on purpose (docs/rack-sound.md): its work is in the defects of the legacy port, which are fixed
//! here. The signal path:
//! - the input: AC coupled (5 Hz, so a direct current is not modulated into a tone at the shift), an op-amp stage
//!   that clips 22 dB over 0 VU;
//! - the Hilbert pair (the legacy's 12-pole IIR: flat to about a third of a decibel from 40 Hz to 20 kHz, 20 Hz is
//!   -4.9 dB, 21 kHz -25 dB) giving the analytic signal, which goes to twice the rate and is multiplied by the
//!   oscillator there (what the shift or the oscillator's harmonics take past the band goes out of it, not folded);
//!   the oscillators run in double precision, the legacy ones in single (a 3 kHz tone shifted 1 kHz came out 0.1 Hz
//!   off); the knobs start where they are, not gliding from zero; the carrier is -110 dB under the signal and the
//!   other sideband -86 dB;
//! - the anti-reflect switch (the positive frequencies of the product, a second pair that runs all the time, crossfaded
//!   so the switch does not click);
//! - the feedback loop: the delay (Hermite read, the time the knob's, the oversampler's own 3.5 samples taken off;
//!   the Hilbert pair adds 2 samples at 1 kHz each time round), the rails of the loop (an op-amp, 24 dB over 0 VU,
//!   clean until near them; the legacy bent everything at any level), the damping low-pass (none at the top of its
//!   knob), the feedback at 0.98 of the knob at the most (the loop never reaches unity);
//! - the output: the tone low-pass (none at the top of its knob), the mix, an op-amp stage (22 dB over 0 VU) and the
//!   box's floor, -94 dBFS.
//! The mix, ring, feedback, harmonics and anti-reflect knobs ramp over the piece in which they change.
//!
//! Measured (48 kHz, left side, a sine at 0 VU): gain 1 kHz -0.36 dB; at 0 VU the harmonics are 0.0001 % and 0.0003 %
//! and the rest -94 dBFS (the floor), 20 dB over 0 VU the third harmonic is 0.12 %; the feedback at 0.5 leaves a
//! residue at the floor (the legacy -84), at its top and 20 dB over 0 VU the loop peaks at 1.40 (the legacy 3.85);
//! 18 kHz taken 10 kHz up leaves -114 dB at the folded 20 kHz (the legacy -6.8 dB); a direct current of 0.05 leaves
//! -102 dB at the shift (the legacy -17); the first 100 ms of a shifted tone are at the floor (the legacy -21).
//!
//! State, version 1: parameters `mix` (0–1, 1), `frequencyShift` (−20 000–20 000 Hz, 0), `spreadShift` (−50–50 Hz,
//! 0), `ring` (0–1, 0), `feedback` (0–1, 0), `delayLength` (0–2000 ms, 0), `fineDelayLength` (0–20 ms, 0),
//! `delayDamping` (100–22 000 Hz, 22 000), `delayGlide` (0–1 s, 0.05), `lfoAmount` (0–2000 Hz, 0), `lfoRate`
//! (0–200 Hz, 0.2), `lfoStereoPhase` (0–1 turn, 0), `glide` (0–1 s, 0.05), `tone` (100–22 000 Hz, 22 000), `phase`
//! (−2–2 turns, 0), `antireflect` (a switch, off), `harmonics` (0–1, 0), and the buttons `resetShifter` and
//! `resetLfo` (0–1: going to 1 restarts the shifter's oscillators or the LFO, as the legacy buttons); field
//! `routeMode` (`series`, `parallel-add`, `parallel-mix`; `series`).

use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, NOMINAL, Stage, db};
use lm_dsp::frequency_shifter::{HilbertIir, RouteMode};
use lm_dsp::math::hermite;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "frequencyshifter";
const KEYS: [&str; 19] = [
    "mix",
    "frequencyShift",
    "spreadShift",
    "ring",
    "feedback",
    "delayLength",
    "fineDelayLength",
    "delayDamping",
    "delayGlide",
    "lfoAmount",
    "lfoRate",
    "lfoStereoPhase",
    "glide",
    "tone",
    "phase",
    "antireflect",
    "harmonics",
    "resetShifter",
    "resetLfo",
];
const RESET_SHIFTER: usize = 17;
const RESET_LFO: usize = 18;

static ROUTE_KEYS: LazyLock<Box<[&'static str]>> = LazyLock::new(|| RouteMode::ALL.iter().map(|m| m.key()).collect());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.frequencyshifter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let p = ParamSpec::new;
    let switch = |key| ParamSpec::new(key, 0.0, 1.0, 0.0).scale(Scale::Stepped);
    vec![
        NodeSchema::new("plugin:frequencyshifter", 1)
            .param(p("mix", 0.0, 1.0, 1.0))
            .param(p("frequencyShift", -20_000.0, 20_000.0, 0.0).unit("Hz"))
            .param(p("spreadShift", -50.0, 50.0, 0.0).unit("Hz"))
            .param(p("ring", 0.0, 1.0, 0.0))
            .param(p("feedback", 0.0, 1.0, 0.0))
            .param(p("delayLength", 0.0, 2000.0, 0.0).unit("ms"))
            .param(p("fineDelayLength", 0.0, 20.0, 0.0).unit("ms"))
            .param(p("delayDamping", 100.0, 22_000.0, 22_000.0).scale(Scale::Log).unit("Hz"))
            .param(p("delayGlide", 0.0, 1.0, 0.05).unit("s"))
            .param(p("lfoAmount", 0.0, 2000.0, 0.0).unit("Hz"))
            .param(p("lfoRate", 0.0, 200.0, 0.2).unit("Hz"))
            .param(p("lfoStereoPhase", 0.0, 1.0, 0.0))
            .param(p("glide", 0.0, 1.0, 0.05).unit("s"))
            .param(p("tone", 100.0, 22_000.0, 22_000.0).scale(Scale::Log).unit("Hz"))
            .param(p("phase", -2.0, 2.0, 0.0))
            .param(switch("antireflect"))
            .param(p("harmonics", 0.0, 1.0, 0.0))
            .param(switch("resetShifter"))
            .param(switch("resetLfo"))
            .field(FieldSpec::choice("routeMode", &ROUTE_KEYS, RouteMode::Series.key())),
    ]
}

/// The unit's levels (dBFS, dB over 0 VU): the clean op-amp stages at its input and output, the loop's rails, the
/// box's floor
const IO_HEADROOM: f32 = 22.0;
const LOOP_HEADROOM: f32 = 24.0;
const FLOOR: f32 = -94.0;
/// The AC coupling of the input, Hz
const COUPLING: f32 = 5.0;
/// The most of the feedback knob that gets round the loop: a regeneration just under unity, so that the loop's
/// ripple (the Hilbert pair's gain is flat to about a third of a decibel) never adds up to a growth
const REGENERATION: f32 = 0.98;
/// The longest delay, ms (the coarse and the fine knobs' tops), and the shortest, in samples (the interpolation
/// needs two samples between the read and the write)
const MAX_DELAY_MS: f32 = 2000.0 + 20.0;
const MIN_DELAY: f64 = 2.0;
/// What the oversampler's pair of half-band filters delay the signal, samples
const OVERSAMPLER_DELAY: f64 = 3.5;
/// Below this the output passes a one-pole low-pass of the knob's corner; at the top of the knob none
const OPEN: f32 = 22_000.0;

/// The pole of a one-pole low-pass of corner `hz`, fading to none as the knob reaches the top of its range (the knob
/// at its top is no filter at all, not a corner just above the band)
fn pole(hz: f32, rate: f32) -> f32 {
    if hz >= OPEN {
        return 0.0;
    }
    (-std::f32::consts::TAU * hz / rate).exp() * ((OPEN - hz) / 1500.0).min(1.0)
}

/// The oscillator's distortion knob: the sine bent by a soft curve (with a rational shaper), crossfaded with it
fn bend(x: f32, harmonics: f32) -> f32 {
    let driven = (x * (harmonics * 20.0 + 1.0)).clamp(-3.0, 3.0);
    let x2 = driven * driven;
    let shaped = driven * (27.0 + x2) / (27.0 + 9.0 * x2) / (harmonics * 0.3 + 1.0);
    x + (shaped - x) * harmonics
}

/// What the unit does to the knobs' values, per piece
#[derive(Clone, Copy)]
struct Settings {
    mix: Ramp,
    ring: Ramp,
    feedback: Ramp,
    harmonics: Ramp,
    antireflect: Ramp,
    damp: Ramp,
    tone: Ramp,
    shift: f64,
    spread: f64,
    delay_ms: f64,
    delay_glide: f32,
    lfo_amount: f32,
    lfo_rate: f64,
    lfo_stereo: f64,
    glide: f32,
    phase: f64,
    route: RouteMode,
}

/// The shifter's signal path and its state (what `adopt` takes over)
struct Core {
    rate: f32,
    /// The AC coupling's memory
    coupling: [f32; 2],
    input: Stage,
    output: Stage,
    hiss: Hiss,
    hilbert: HilbertIir,
    /// The positive frequencies of the modulated signal, for the anti-reflect switch
    positive: HilbertIir,
    up: [[Upsampler<1>; 2]; 2],
    down: [[Downsampler<1>; 2]; 2],
    line: Vec<[f32; 2]>,
    write: usize,
    /// The oscillators' and the LFO's phases, radians: in double precision, as their steps are millionths of a turn
    phase: [f64; 2],
    lfo: f64,
    /// The knobs as they glide: the shift of each side (Hz), the delay (samples), the phase (radians)
    shift: [f64; 2],
    delay: f64,
    offset: f64,
    damp: [f32; 2],
    tone: [f32; 2],
    /// The first piece sets the glides where the knobs are, not where silence was
    primed: bool,
    /// Alternates the sign of the tiny offset that keeps the filters out of the denormals
    flip: f32,
}

impl Core {
    fn new(rate: f32, seed: u64) -> Self {
        let size = (MAX_DELAY_MS * 0.001 * rate) as usize + 8;
        let band = (rate * 0.4375).min(21_000.0);
        let up = || Upsampler::<1>::with_passband(rate, band);
        let down = || Downsampler::<1>::with_passband(rate, band);
        Self {
            rate,
            coupling: [0.0; 2],
            input: Stage::new(Colour::OpAmp, IO_HEADROOM, rate),
            output: Stage::new(Colour::OpAmp, IO_HEADROOM, rate),
            hiss: Hiss::new(seed),
            hilbert: HilbertIir::new(rate, 2.0),
            positive: HilbertIir::new(rate, 2.0),
            up: [[up(), up()], [up(), up()]],
            down: [[down(), down()], [down(), down()]],
            line: vec![[0.0; 2]; size],
            write: 0,
            phase: [0.0; 2],
            lfo: 0.0,
            shift: [0.0; 2],
            delay: MIN_DELAY,
            offset: 0.0,
            damp: [0.0; 2],
            tone: [0.0; 2],
            primed: false,
            flip: 1.0,
        }
    }

    fn reset(&mut self) {
        self.coupling = [0.0; 2];
        self.input.reset();
        self.output.reset();
        self.hilbert.reset();
        self.positive.reset();
        self.up.iter_mut().flatten().for_each(Upsampler::reset);
        self.down.iter_mut().flatten().for_each(Downsampler::reset);
        self.line.fill([0.0; 2]);
        self.write = 0;
        self.phase = [0.0; 2];
        self.lfo = 0.0;
        self.damp = [0.0; 2];
        self.tone = [0.0; 2];
    }

    /// The four-point Hermite read of the line at `at` samples back from the write point
    #[inline]
    fn read(&self, back: f64) -> [f32; 2] {
        let size = self.line.len();
        let mut at = self.write as f64 - back;
        if at < 0.0 {
            at += size as f64;
        }
        let floor = (at as usize).min(size - 1);
        let frac = (at - floor as f64) as f32;
        let wrap = |i: usize| if i >= size { i - size } else { i };
        let (i0, i1, i2, i3) = (if floor == 0 { size - 1 } else { floor - 1 }, floor, wrap(floor + 1), wrap(floor + 2));
        let l = &self.line;
        std::array::from_fn(|ch| hermite(l[i0][ch], l[i1][ch], l[i2][ch], l[i3][ch], frac))
    }

    fn process(&mut self, frames: &mut [[f32; 2]], s: &Settings) {
        let n = frames.len();
        let rate = self.rate;
        let sr = f64::from(rate);
        let tau = std::f64::consts::TAU;

        // the input: AC coupled, then the op-amp stage (clean until it clips, 22 dB over 0 VU)
        let hp = 1.0 - (-std::f32::consts::TAU * COUPLING / rate).exp();
        for frame in frames.iter_mut() {
            self.flip = -self.flip;
            for ch in 0..2 {
                self.coupling[ch] += (frame[ch] - self.coupling[ch]) * hp;
                frame[ch] = frame[ch] - self.coupling[ch] + 1e-15 * self.flip;
            }
        }
        self.input.process(frames, 1.0);

        let max_delay = (self.line.len() - 4) as f64;
        // (the knob's time is the loop's: the oversampler's own delay is taken off the line's)
        let target_delay = (s.delay_ms * 0.001 * sr - OVERSAMPLER_DELAY).clamp(MIN_DELAY, max_delay);
        let base = [s.shift - s.spread, s.shift + s.spread];
        if !self.primed {
            self.primed = true;
            self.shift = base;
            self.delay = target_delay;
            self.offset = s.phase * tau;
        }
        let glide = if s.glide > 0.0 { (-1.0 / (f64::from(s.glide) * sr)).exp() } else { 0.0 };
        let delay_glide = if s.delay_glide > 0.0 { (-1.0 / (f64::from(s.delay_glide) * sr)).exp() } else { 0.0 };
        let lfo_step = s.lfo_rate / sr * tau;
        let lfo_apart = s.lfo_stereo * tau;
        let to_rad = tau / sr;
        let parallel = s.route != RouteMode::Series;
        let add = s.route == RouteMode::ParallelAdd;
        let clip = NOMINAL * db(LOOP_HEADROOM);

        for (f, frame) in frames.iter_mut().enumerate() {
            let (mix, ring, fb) = (s.mix.at(f, n), s.ring.at(f, n), s.feedback.at(f, n) * REGENERATION);
            let (harmonics, anti) = (s.harmonics.at(f, n), s.antireflect.at(f, n));
            let (damp, tone) = (s.damp.at(f, n), s.tone.at(f, n));
            let (lfo0, lfo1) = if s.lfo_amount > 0.0 {
                let a = f64::from(s.lfo_amount);
                (self.lfo.sin() * a, (self.lfo + lfo_apart).sin() * a)
            } else {
                (0.0, 0.0)
            };
            self.lfo = (self.lfo + lfo_step) % tau;

            // the knobs glide
            for ch in 0..2 {
                self.shift[ch] = (1.0 - glide) * base[ch] + glide * self.shift[ch];
            }
            self.delay = ((1.0 - delay_glide) * target_delay + delay_glide * self.delay).clamp(MIN_DELAY, max_delay);
            self.offset = (1.0 - glide) * s.phase * tau + glide * self.offset;

            let delayed = self.read(self.delay);
            let dry = *frame;
            let inv_ring = 1.0 - ring;
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                let fx_in = if parallel { delayed[ch] * fb } else { dry[ch] + delayed[ch] * fb } + 1e-15 * self.flip;
                let analytic = self.hilbert.process_real(fx_in, ch);
                // the analytic signal at twice the rate, modulated there: what the oscillator's harmonics and a
                // shift past the top of the band make go out of the band, not fold back into it
                let mut re = [0.0f32; 8];
                let mut im = [0.0f32; 8];
                self.up[ch][0].process(&mut re, analytic[0]);
                self.up[ch][1].process(&mut im, analytic[1]);
                let step = (self.shift[ch] + if ch == 0 { lfo0 } else { lfo1 }) * to_rad;
                for sub in 0..2 {
                    let (sin, cos) = (self.phase[ch] + self.offset + step * 0.5 * sub as f64).sin_cos();
                    let (c, sn) = (bend(cos as f32, harmonics), bend(sin as f32, harmonics) * inv_ring);
                    // a ring modulator shifts down and up at once: the imaginary part of its oscillator is gone
                    let (a, b) = (re[sub], im[sub]);
                    re[sub] = a * c - b * sn;
                    im[sub] = a * sn + b * c;
                }
                let real = self.down[ch][0].process(&mut re);
                let imag = self.down[ch][1].process(&mut im);
                // the anti-reflect switch takes the negative frequencies out (what is left of the real part)
                let kept = self.positive.process_complex([real, imag], ch)[0] * 0.5;
                out[ch] = real + (kept - real) * anti;
                self.phase[ch] = (self.phase[ch] + step) % tau;
            }

            for ch in 0..2 {
                // the loop's rails: an op-amp, clean until near them
                let mut into = out[ch] + if parallel { dry[ch] } else { 0.0 };
                into = clip * Colour::OpAmp.shape(into / clip);
                self.damp[ch] = (1.0 - damp) * into + damp * self.damp[ch];
                self.tone[ch] = (1.0 - tone) * out[ch] + tone * self.tone[ch];
                let wet = self.tone[ch];
                frame[ch] = if add { dry[ch] + mix * wet } else { (1.0 - mix) * dry[ch] + mix * wet };
            }
            let at = self.write;
            self.line[at] = self.damp;
            self.write = if at + 1 == self.line.len() { 0 } else { at + 1 };
        }

        self.output.process(frames, 1.0);
        self.hiss.add(frames, FLOOR);
    }
}

struct Shifter {
    knobs: Knobs<19>,
    route: RouteMode,
    core: Core,
}

impl Effect for Shifter {
    // the shift apart on each side, the phase between the sides' LFOs
    const MONO_REST: &'static [(usize, f32)] = &[(2, 0.0), (11, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        // The buttons act when pressed (going to 1), like the legacy ones
        let pressed = value >= 0.5 && !self.knobs.on(index.min(KEYS.len() - 1));
        if index == RESET_SHIFTER && pressed {
            self.core.phase = [0.0; 2];
        }
        if index == RESET_LFO && pressed {
            self.core.lfo = 0.0;
        }
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let rate = self.core.rate;
        // (the switch is the crossfade's weight: the knob's glide, not a threshold, is its 20 ms crossfade)
        let on = |r: Ramp| Ramp { from: r.from.clamp(0.0, 1.0), to: r.to.clamp(0.0, 1.0) };
        let pole_of = |r: Ramp| Ramp { from: pole(r.from, rate), to: pole(r.to, rate) };
        let s = Settings {
            mix: k.ramp(0),
            ring: k.ramp(3),
            feedback: k.ramp(4),
            harmonics: k.ramp(16),
            antireflect: on(k.ramp(15)),
            damp: pole_of(k.ramp(7)),
            tone: pole_of(k.ramp(13)),
            shift: f64::from(k.get(1)),
            spread: f64::from(k.get(2)),
            delay_ms: f64::from(k.get(5) + k.get(6)),
            delay_glide: k.get(8),
            lfo_amount: k.get(9),
            lfo_rate: f64::from(k.get(10)),
            lfo_stereo: f64::from(k.get(11)),
            glide: k.get(12),
            phase: f64::from(k.get(14)),
            route: self.route,
        };
        self.core.process(frames, &s);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.core.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.core, &mut old.core);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let route = StateView::new(state).choice("routeMode", RouteMode::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x6f21_5ad3u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Shifter { knobs, route, core: Core::new(rate, seed) })
    })
}
