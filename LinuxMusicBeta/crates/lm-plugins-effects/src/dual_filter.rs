//! Dual Filter (F-FX-013: legacy `plugins/DualFilter`): two of the legacy filters on the same input, each with its
//! type, cutoff, resonance and gain, mixed from all the first to all the second.
//!
//! The unit (its rack face: "HALDEN Systems Dual Filter, a synthesizer filter module of the seventies") is the
//! signal path of a pair of transistor filter cells (docs/rack-sound.md), not the legacy algorithms with a coat of
//! paint (figures measured at 48 kHz, controls at their defaults unless said):
//! - each side has the cell's own noise, white, at the filter's input (-84 dBFS), so it is filtered with the
//!   signal and rises at a resonance: -93.5 dBFS out of the default low-pass pair, -90 dBFS for a high-pass, and it
//!   is what starts a filter singing;
//! - the filter itself is rebuilt for each of the 22 types on three cells, all run at twice the rate (the
//!   half-band filters that do it delay the signal by 3.8 samples, reported as 4 in `latency()`), so what the
//!   cells' saturation makes does not fold back (a 9.1 kHz tone at +10 dB through a resonant low-pass leaves its
//!   folded third harmonic under the noise floor);
//! - the two-pole types (low-pass, high-pass, both band-passes, notch, all-pass, the RC 12 and the state-variable
//!   ones) are a state-variable cell with trapezoidal integrators, whose first integrator's output is limited by
//!   a tanh clipping 18 dB over 0 VU: the legacy responses to the figure (-3.0 dB at the cutoff for a Q of 0.7071,
//!   12 dB an octave, +20 dB at a Q of 10 at -40 dB), moved at any speed without a click. The double and the 24 dB
//!   types are two cells in series, the formants six (three band-passes for each of the two formants);
//! - the ladders (Moog, double Moog, and the three-pole one) are a transistor ladder: four (three) one-pole
//!   stages, the input pair and every stage limited, the feedback solved in the same sample so the resonance is
//!   not detuned by a delay. It loses its bass to the resonance as a ladder does (-6.9 dB at 100 Hz for a cutoff of
//!   1 kHz and a Q of 0.7071). The knob's resonance reaches the feedback that makes a filter sing at 2.5 for every
//!   synth-style type (the legacy RC filters' own figure), and goes on beyond it;
//! - a resonance that sings: the Moog and the double Moog at a resonance of 10 oscillate by themselves near their
//!   cutoff at -24 dBFS (peak 0.09), the three-pole one at -26 (it sings at about 1.7 times its cutoff, as a
//!   three-pole loop does), the RC 12 at -12 and the RC 24 at -8 (peak 0.57); under 1 it is silent (< -85 dBFS).
//!   The state-variable types, by their own knob law, ring but do not sing (a Q of 10 at the top);
//! - the resonance compresses: a low-pass at 1 kHz with a Q of 10 gives 19.95 dB at the cutoff for a tone at
//!   -40 dB, 17.5 at -20, 7.2 at 0 VU and 0.9 at +10 dB; the Moog at 1 kHz with a Q of 2 gives 1.9 dB at -30 dB and
//!   -8.9 at +6 dB. Distortion is the cell's: third harmonic only (the second stays under 0.0002 %), 0.12 % at 0 VU
//!   on the cutoff of a Q of 0.7071 and 1.2 % at +12 dB (0.056 % at 0 VU on the cutoff of a Q of 0.5, under 0.01 %
//!   well away from it);
//! - the output is an op-amp stage clipping at full scale (18 dB over 0 VU), after the sum of the two sides with
//!   their gains and the blend; with the controls at their defaults the unit passes 1 kHz within 0.2 dB of unity.
//!
//! What the old algorithms got wrong, and how it is fixed here:
//! - the Moog and the state-variable filters had no ceiling: their feedback grew to a clamp of 10 (Moog) or not at
//!   all (state-variable), and the Moog's output curve y - y^3/6 turns over beyond 1.4. At a resonance of 3 to 10
//!   the legacy peaks were 4 to 7 for a Moog and 33 for the state-variable low-pass at 10 (+12 to +30 dBFS). Now
//!   the cells saturate in their loops: peaks of 0.05 to 0.4 on the same signals;
//! - the unit delay in the legacy feedback of the Moog and the RC filters (detuned resonance), the hard clamps
//!   of the RC loops (harsh clipping that folds back), and no oversampling anywhere: all gone with the cells;
//! - a filter switched off stopped computing at once (a step in the output, heard as a click) and kept its memory,
//!   which rang when it came back. The switch now fades in 2 ms, and a filter that is off is cleared;
//! - a type change (a rebuilt effect adopting the old one) kept the old memory in the new filter, or began the new
//!   one from nothing, with a step. The old filter now plays on under the new one and fades out over 10 ms.
//!
//! State, version 1: per filter `n` (1, 2): parameters `filter<n>Enabled` (a switch, on), `cutoff<n>` (1-20 000 Hz,
//! 7000), `resonance<n>` (0.01-10, 0.5), `gain<n>` (0-200 %, 100); field `filter<n>Type` (a filter key, `lowpass`);
//! parameter `mix` (-1 all the first, 1 all the second; 0, linear). Cutoff, resonance, gain and mix ramp over the
//! piece in which they change, frame by frame.

use std::f32::consts::PI;
use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::basic_filters::{FilterType, MIN_FREQ, MIN_Q};
use lm_dsp::character::{Colour, NOMINAL, db};
use lm_dsp::math::{TanhTable, fast_tanhf};
use lm_dsp::noise::White;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "dualfilter";
const KEYS: [&str; 9] =
    ["filter1Enabled", "cutoff1", "resonance1", "gain1", "mix", "filter2Enabled", "cutoff2", "resonance2", "gain2"];
const TYPE_FIELDS: [&str; 2] = ["filter1Type", "filter2Type"];

static TYPE_KEYS: LazyLock<Box<[&'static str]>> = LazyLock::new(|| FilterType::ALL.iter().map(|t| t.key()).collect());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dualfilter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn side_params(s: NodeSchema, n: usize) -> NodeSchema {
    let k = |i: usize| KEYS[if n == 1 { i } else { 5 + i }];
    s.param(ParamSpec::new(k(0), 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(k(1), 1.0, 20_000.0, 7000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(k(2), f64::from(MIN_Q), 10.0, 0.5))
        .param(ParamSpec::new(k(3), 0.0, 200.0, 100.0).unit("%"))
}

fn schemas() -> Vec<NodeSchema> {
    let s = side_params(NodeSchema::new("plugin:dualfilter", 1), 1).param(ParamSpec::new("mix", -1.0, 1.0, 0.0));
    let s = side_params(s, 2);
    let low = FilterType::LowPass.key();
    vec![s.field(FieldSpec::choice(TYPE_FIELDS[0], &TYPE_KEYS, low)).field(FieldSpec::choice(
        TYPE_FIELDS[1],
        &TYPE_KEYS,
        low,
    ))]
}

/// Where the filters' integrators and the ladder's stages saturate, 18 dB over 0 VU (an op-amp or transistor cell:
/// 0.12 % third harmonic at 0 VU on the resonance of a Q of 0.7071)
const CORE_HEADROOM: f32 = 18.0;
/// The op-amp at the output clips 18 dB over 0 VU (full scale)
const OUTPUT_HEADROOM: f32 = 18.0;
/// The filter cell's own noise, white, at the input of each filter, dBFS RMS
const CELL_NOISE: f32 = -84.0;
/// The resonance at which every synth-style filter starts to sing by itself (the legacy RC filters' own figure)
const SING_AT: f32 = 2.5;
/// What the two 2x half-band filters delay the signal by, samples (measured)
const LATENCY: u32 = 4;
/// How fast a filter's switch fades, and how long an old filter fades out when the type changes, ms
const SWITCH_MS: f32 = 2.0;
const CROSSFADE_MS: f32 = 10.0;

/// The formants of a, e, i, o, u, a (the legacy table)
const FORMANTS: [[f32; 2]; 6] =
    [[1000.0, 1400.0], [500.0, 2300.0], [320.0, 3200.0], [500.0, 1000.0], [320.0, 800.0], [1000.0, 1400.0]];

/// A signal's soft limit: the cell's transfer, unity for small signals, 1 at the clip level
#[inline]
fn sat(v: f32, clip: f32) -> f32 {
    clip * fast_tanhf(v / clip)
}

/// The damping of a synth-style two-pole cell for a resonance knob of `q`: critical (2) at none, 0 at `SING_AT`, and
/// negative above (it grows until the cell's saturation holds it: the filter sings by itself)
fn synth_damping(q: f32) -> f32 {
    if q <= SING_AT { 2.0 - q * (2.0 / SING_AT) } else { -0.1 * (q - SING_AT) }
}

/// The feedback of a ladder of `poles` poles: it sings from `SING_AT`, at the loop gain that cancels its own
/// attenuation (4 for four poles, 8 for three), and goes on a little above
fn ladder_feedback(q: f32, loop_gain: f32) -> f32 {
    if q <= SING_AT { loop_gain * q / SING_AT } else { loop_gain * (1.0 + 0.25 * (q - SING_AT)) }
}

/// What a frame's knobs make of a filter: worked out once for both sides and both oversampled samples
#[derive(Clone, Copy, Debug, Default)]
struct Coef {
    /// The integrators' gain (a state-variable cell), its damping and 1 / (1 + g (g + k))
    g: f32,
    k: f32,
    d: f32,
    /// The gain of the bandpass that comes out with unity at its centre
    norm: f32,
    /// The ladder's one-pole gain g / (1 + g) and its feedback
    big_g: f32,
    feedback: f32,
    /// The two formants' integrator gains
    formant_g: [f32; 2],
}

impl Coef {
    fn cell(g: f32, k: f32) -> Self {
        Self { g, k, d: 1.0 / (1.0 + g * (g + k)), norm: k.max(0.1), ..Self::default() }
    }

    /// For a `kind` of filter at `cutoff` Hz and a resonance knob `q`, at the oversampled rate `fs2` (cutoffs up to
    /// `top`)
    fn new(kind: FilterType, cutoff: f32, q: f32, fs2: f32, top: f32) -> Self {
        let q = q.max(MIN_Q);
        let fc = cutoff.clamp(MIN_FREQ, top);
        let warp = |hz: f32| (PI * hz / fs2).tan();
        let ladder = |loop_gain: f32| {
            let g = warp(fc);
            Self { g, big_g: g / (1.0 + g), feedback: ladder_feedback(q, loop_gain), ..Self::default() }
        };
        match kind {
            FilterType::Moog | FilterType::DoubleMoog => ladder(4.0),
            FilterType::Tripole => ladder(8.0),
            FilterType::Formant | FilterType::FastFormant => {
                // 1 Hz to 14 kHz sweeps a to u, then on to a at 17.5 kHz; above it, that a
                let vowelf = (fc * 4.0 / 14_000.0).min(5.0);
                let vowel = (vowelf as usize).min(4);
                let fract = vowelf - vowel as f32;
                let at = |i: usize| FORMANTS[vowel][i] + (FORMANTS[vowel + 1][i] - FORMANTS[vowel][i]) * fract;
                let mut c = Self::cell(warp(at(0)), synth_damping(q).max(0.1));
                c.formant_g = [c.g, warp(at(1))];
                c
            }
            FilterType::LowpassRc12
            | FilterType::BandpassRc12
            | FilterType::HighpassRc12
            | FilterType::LowpassRc24
            | FilterType::BandpassRc24
            | FilterType::HighpassRc24 => Self::cell(warp(fc), synth_damping(q).max(-0.5)),
            // (the state-variable types' own knob law: 2 at none to 0.005 at the top; held at 0.1, a Q of 10)
            FilterType::LowpassSv | FilterType::BandpassSv | FilterType::HighpassSv | FilterType::NotchSv => {
                Self::cell(warp(fc), (2.0 - q * 0.1995).max(0.1))
            }
            _ => Self::cell(warp(fc), 1.0 / q),
        }
    }
}

/// A state-variable cell (trapezoidal integrators, so the knobs can move it at any speed): low-pass, band-pass
/// (unnormalised, a peak of 1 / k at the centre) and high-pass. The first integrator's output is limited, as the
/// cell's own transistors do, which is what holds the resonance
#[derive(Clone, Copy, Debug, Default)]
struct Svf {
    s1: f32,
    s2: f32,
}

impl Svf {
    #[inline]
    fn run(&mut self, x: f32, c: &Coef, clip: f32) -> [f32; 3] {
        let hp = (x - (c.g + c.k) * self.s1 - self.s2) * c.d;
        let v1 = c.g * hp;
        let bp = sat(v1 + self.s1, clip);
        let v2 = c.g * bp;
        let lp = v2 + self.s2;
        self.s1 = bp + v1;
        self.s2 = lp + v2;
        [lp, bp, hp]
    }
}

/// A transistor ladder of up to four poles: the input pair and every stage limit, the feedback is solved in the
/// same sample (no unit delay to detune the resonance)
#[derive(Clone, Copy, Debug, Default)]
struct Ladder {
    s: [f32; 4],
}

impl Ladder {
    #[inline]
    fn run<const N: usize>(&mut self, x: f32, c: &Coef, clip: f32) -> f32 {
        let big_g = c.big_g;
        // the output the linear ladder would give, to close the loop
        let mut tail = 0.0;
        let mut gain = 1.0;
        for i in (0..N).rev() {
            tail += gain * (1.0 - big_g) * self.s[i];
            gain *= big_g;
        }
        let linear = (gain * x + tail) / (1.0 + c.feedback * gain);
        let mut v = sat(x - c.feedback * linear, clip);
        for s in &mut self.s[..N] {
            let step = big_g * (v - *s);
            v = sat(step + *s, clip);
            *s = v + step;
        }
        v
    }
}

/// One of the unit's filters, per side: the type's cell or ladder, run at twice the rate, and the cell's noise
#[derive(Clone, Debug)]
struct Side {
    kind: FilterType,
    clip: f32,
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
    svf: [[Svf; 6]; 2],
    ladder: [[Ladder; 2]; 2],
    noise: White,
}

impl Side {
    fn new(kind: FilterType, rate: f32, seed: u64) -> Self {
        Self {
            kind,
            clip: NOMINAL * db(CORE_HEADROOM),
            up: [Upsampler::new(rate), Upsampler::new(rate)],
            down: [Downsampler::new(rate), Downsampler::new(rate)],
            svf: [[Svf::default(); 6]; 2],
            ladder: [[Ladder::default(); 2]; 2],
            noise: White::new(seed),
        }
    }

    fn clear(&mut self) {
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.svf = [[Svf::default(); 6]; 2];
        self.ladder = [[Ladder::default(); 2]; 2];
    }

    /// One sample of a channel at the oversampled rate
    #[inline]
    fn tick(&mut self, ch: usize, x: f32, c: &Coef) -> f32 {
        let clip = self.clip;
        let st = &mut self.svf[ch];
        let ld = &mut self.ladder[ch];
        match self.kind {
            FilterType::LowPass => st[0].run(x, c, clip)[0],
            FilterType::HiPass => st[0].run(x, c, clip)[2],
            FilterType::BandPassCsg => st[0].run(x, c, clip)[1],
            FilterType::BandPassCzpg => st[0].run(x, c, clip)[1] * c.k,
            FilterType::Notch | FilterType::NotchSv => x - c.k * st[0].run(x, c, clip)[1],
            FilterType::AllPass => x - 2.0 * c.k * st[0].run(x, c, clip)[1],
            FilterType::DoubleLowPass | FilterType::LowpassRc24 | FilterType::LowpassSv => {
                let a = st[0].run(x, c, clip)[0];
                st[1].run(a, c, clip)[0]
            }
            FilterType::LowpassRc12 => st[0].run(x, c, clip)[0],
            FilterType::HighpassRc12 | FilterType::HighpassSv => st[0].run(x, c, clip)[2],
            FilterType::BandpassRc12 => st[0].run(x, c, clip)[1] * c.norm,
            FilterType::HighpassRc24 => {
                let a = st[0].run(x, c, clip)[2];
                st[1].run(a, c, clip)[2]
            }
            FilterType::BandpassRc24 | FilterType::BandpassSv => {
                let a = st[0].run(x, c, clip)[1] * c.norm;
                st[1].run(a, c, clip)[1] * c.norm
            }
            FilterType::Moog => ld[0].run::<4>(x, c, clip),
            FilterType::DoubleMoog => {
                let a = ld[0].run::<4>(x, c, clip);
                ld[1].run::<4>(a, c, clip)
            }
            FilterType::Tripole => ld[0].run::<3>(x, c, clip),
            FilterType::Formant | FilterType::FastFormant => {
                // each formant three band-passes at its frequency; the two sum
                let mut sum = 0.0;
                for f in 0..2 {
                    let cf = Coef { g: c.formant_g[f], d: 1.0 / (1.0 + c.formant_g[f] * (c.formant_g[f] + c.k)), ..*c };
                    let mut v = x;
                    for stage in &mut st[3 * f..3 * f + 3] {
                        v = stage.run(v, &cf, clip)[1] * c.norm;
                    }
                    sum += v;
                }
                sum
            }
        }
    }

    /// A frame through the filter, with the cell's own noise of `noise` (linear) at its input
    #[inline]
    fn run(&mut self, x: [f32; 2], c: &Coef, noise: f32) -> [f32; 2] {
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let mut buf = [0.0f32; 8];
            self.up[ch].process(&mut buf, x[ch] + self.noise.next() * noise);
            for s in &mut buf[..2] {
                *s = self.tick(ch, *s, c);
            }
            out[ch] = self.down[ch].process(&mut buf);
        }
        out
    }
}

struct Dual {
    knobs: Knobs<9>,
    rate: f32,
    /// The highest cutoff the rate allows
    top: f32,
    sides: [Side; 2],
    /// The filters the types replaced, fading out
    ghosts: [Side; 2],
    fade: [f32; 2],
    /// Each filter's switch, as a level that glides
    on: [f32; 2],
    switch_step: f32,
    fade_step: f32,
    out_clip: f32,
}

impl Dual {
    fn new(knobs: Knobs<9>, types: [FilterType; 2], rate: f32, seed: u64) -> Self {
        let side = |i: usize| Side::new(types[i], rate, seed.wrapping_add(i as u64 * 0x9e37_79b9));
        let on = [0, 5].map(|o| if knobs.on(o) { 1.0 } else { 0.0 });
        Self {
            knobs,
            rate,
            top: (rate * 0.45).min(20_000.0),
            sides: [side(0), side(1)],
            ghosts: [side(0), side(1)],
            fade: [0.0; 2],
            on,
            switch_step: 1.0 - (-1.0 / (SWITCH_MS * 0.001 * rate)).exp(),
            fade_step: 1.0 / (CROSSFADE_MS * 0.001 * rate),
            out_clip: NOMINAL * db(OUTPUT_HEADROOM),
        }
    }
}

impl Effect for Dual {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let k = &self.knobs;
        let [cutoff, resonance, gain] = [0, 1, 2].map(|j| [k.ramp(1 + j), k.ramp(6 + j)]);
        let mix = k.ramp(4);
        let want = [if k.on(0) { 1.0 } else { 0.0 }, if k.on(5) { 1.0 } else { 0.0 }];
        let noise = db(CELL_NOISE);
        let tab = TanhTable::get();
        let fs2 = 2.0 * self.rate;
        let mut last: [Option<(FilterType, f32, f32, Coef)>; 2] = [None; 2];
        for (f, frame) in frames.iter_mut().enumerate() {
            let second = ((mix.at(f, n) + 1.0) * 0.5).clamp(0.0, 1.0);
            let weight = [1.0 - second, second];
            let mut out = [0.0f32; 2];
            for i in 0..2 {
                self.on[i] += (want[i] - self.on[i]) * self.switch_step;
                if want[i] == 0.0 && self.on[i] < 1e-4 {
                    // switched off for good: its memory goes, so it comes back clean
                    if self.on[i] != 0.0 {
                        self.on[i] = 0.0;
                        self.sides[i].clear();
                        self.fade[i] = 0.0;
                    }
                    continue;
                }
                let (cut, res) = (cutoff[i].at(f, n), resonance[i].at(f, n));
                // (the coefficients again only when what they come from has moved)
                let kind = self.sides[i].kind;
                let c = match last[i] {
                    Some((k, ct, rs, c)) if k == kind && ct == cut && rs == res => c,
                    _ => {
                        let c = Coef::new(kind, cut, res, fs2, self.top);
                        last[i] = Some((kind, cut, res, c));
                        c
                    }
                };
                let mut y = self.sides[i].run(*frame, &c, noise);
                if self.fade[i] > 0.0 {
                    let cg = Coef::new(self.ghosts[i].kind, cut, res, fs2, self.top);
                    let old = self.ghosts[i].run(*frame, &cg, 0.0);
                    let a = self.fade[i];
                    for ch in 0..2 {
                        y[ch] += (old[ch] - y[ch]) * a;
                    }
                    self.fade[i] = (a - self.fade_step).max(0.0);
                }
                let w = gain[i].at(f, n).max(0.0) * 0.01 * weight[i] * self.on[i];
                out[0] += y[0] * w;
                out[1] += y[1] * w;
            }
            let clip = self.out_clip;
            *frame = out.map(|v| Colour::OpAmp.shape_fast(tab, v / clip) * clip);
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        for side in self.sides.iter_mut().chain(&mut self.ghosts) {
            side.clear();
        }
        self.fade = [0.0; 2];
        self.on = [0, 5].map(|o| if self.knobs.on(o) { 1.0 } else { 0.0 });
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        for i in 0..2 {
            if self.sides[i].kind == old.sides[i].kind {
                std::mem::swap(&mut self.sides[i], &mut old.sides[i]);
                std::mem::swap(&mut self.ghosts[i], &mut old.ghosts[i]);
                self.fade[i] = old.fade[i];
            } else {
                // another type: the old filter plays on under the new one, and fades
                std::mem::swap(&mut self.ghosts[i], &mut old.sides[i]);
                self.fade[i] = 1.0;
            }
        }
        self.on = old.on;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        LATENCY
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let types =
        [view.choice(TYPE_FIELDS[0], FilterType::from_key)?, view.choice(TYPE_FIELDS[1], FilterType::from_key)?];
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x0d0a_1f17u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Dual::new(knobs, types, rate, seed))
    })
}
