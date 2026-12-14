//! Gong: a physical model of a metal gong, excited by its input. Ported from the swh-plugins LADSPA set (Steve Harris's
//! `gong_1424`, the "Gong model", and his `gong_beater_1439`, the "Gong beater"; the sources in the legacy tree at
//! `legado/plugins/LadspaEffect/swh/ladspa/`, `gong_1424.c`, `gong_beater_1439.c` and `util/waveguide_nl.h`, the same
//! algorithm line by line, in f32 as the C is). The gong model is Josep Comajuncosas' gong explorer (Sync Modular),
//! reimplemented by Steve Harris: eight linear waveguides with nonlinear (stiffness) filters at their ends, meeting at
//! wave junctions over a membrane of four inner and four outer segments.
//!
//! The unit is an effect: its input excites the gong, its output is the gong's sound (the dry signal is the host's, as
//! for every effect of the program). Two exciters, a choice field `exciter`:
//!  - `input` (the default): the input is the gong's excitation as it is: the gong rings with whatever is fed into it;
//!  - `beater`: a built-in beater strikes the gong. The beater is the original's `gongBeater` in each side: a strike
//!    (a pressure wave of `strikeDuration` seconds, at `strikeGain`, its level the input's transient, which is the
//!    trigger above 0.05 of full scale) mixed with the input at `impGain`, and fed to the gong. A MIDI note on the
//!    track starts a strike as well, at the note's sample, with its velocity as the level (only in this mode).
//!
//! Signal path, per side of a stereo channel (each side is its own gong; a mono channel is one signal on both sides):
//! the exciter's output, the eight waveguides (four inner of the maximum length 0.03643242 s, four outer of 0.05722782 s,
//! each a delay line of two directions with a one-pole low-pass at its end, `damping`, and a stiffness filter, the
//! `+`/`-` pair of each waveguide, moved by the nonlinear shaping of the wave at the line's end), the junctions of the
//! eight, and the output at the microphone: a mix of the centre and the rim of the membrane, `micPos` from the centre
//! (0) to the rim (1).
//!
//! State: parameters `dampInner`, `dampOuter` (0-1, 0.5), `micPos` (0-1, 0.25), and for each of the eight waveguides
//! `innerSize1`..`innerSize4` and `outerSize1`..`outerSize4` (the length, 0-1, 0.5), `innerStiffPlus1`.. and
//! `innerStiffMinus1`..`outerStiffMinus4` (the two stiffnesses, 0-1, 0.5); the beater's `impGain` (-70 to 0 dB, -70),
//! `strikeGain` (-70 to 0 dB, 0) and `strikeDuration` (1 to 200 ms, 100.5 ms); the choice field `exciter` (`input`,
//! `beater`; `input` by default). The window's live frame: the peak of the output since the last frame, and whether a
//! strike is sounding (1 or 0), two little-endian `f32`.
//!
//! Defaults: the original's (its hints' defaults, which are the renderer's: every control at the middle, the mic at a
//! quarter, the beater at no impulse and full strike, the duration at its middle). Audible at each exciter's defaults.
//!
//! Departures from the original, not kept or kept on purpose:
//!  - a reset (the panic command, an activation) clears the junction values too: the original's activate clears only
//!    the waveguides, so a gong re-activated after a sound would start with the old junctions in it. A fresh unit is
//!    the same as the original's (the junctions start at zero);
//!  - the strike of a MIDI note starts at the note's sample (the input's trigger starts it one sample after the
//!    transient, as the original does);
//!  - the trigger of a note is not held back by a strike sounding: a new note restarts the strike;
//!  - the waveguides' states and rings are flushed to zero below the normal range (the original lets a long tail
//!    decay through denormals, which cost time; the flush is below any audible level);
//!  - the continuous knobs glide over each block (the mic, the dampings, the waveguides' sizes and stiffnesses, the
//!    strike's gains and duration): the original sets them once per block, which clicks when they move.
//! Latency: none (the original reports none).
//!
//! Copyright of the sources: Steve Harris (`gong_1424.xml` and `gong_beater_1439.xml`, `meta copyright` "GPL"; the
//! waveguide of `util/waveguide_nl.h`, the same author). The swh set is GPL; this port is distributed under the
//! program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, midi_ports, put_f32s};

pub const ID: &str = "gong";

/// The knobs, in the order of the schema's params: the membrane's damping and the microphone, then the eight
/// waveguides (length, `+` stiffness, `-` stiffness: three each, inner 0 to 3, outer 4 to 7), then the beater
const DAMP_INNER: usize = 0;
const DAMP_OUTER: usize = 1;
const MIC: usize = 2;
const WG_BASE: usize = 3;
const IMP_GAIN: usize = 27;
const STRIKE_GAIN: usize = 28;
const STRIKE_DURATION: usize = 29;
pub const KEYS: [&str; 30] = [
    "dampInner",
    "dampOuter",
    "micPos",
    "innerSize1",
    "innerStiffPlus1",
    "innerStiffMinus1",
    "innerSize2",
    "innerStiffPlus2",
    "innerStiffMinus2",
    "innerSize3",
    "innerStiffPlus3",
    "innerStiffMinus3",
    "innerSize4",
    "innerStiffPlus4",
    "innerStiffMinus4",
    "outerSize1",
    "outerStiffPlus1",
    "outerStiffMinus1",
    "outerSize2",
    "outerStiffPlus2",
    "outerStiffMinus2",
    "outerSize3",
    "outerStiffPlus3",
    "outerStiffMinus3",
    "outerSize4",
    "outerStiffPlus4",
    "outerStiffMinus4",
    "impGain",
    "strikeGain",
    "strikeDuration",
];

/// The exciter choice: the input excites the gong, or the built-in beater strikes it
const EXCITER_KEYS: [&str; 2] = ["input", "beater"];

/// The live frame: the output's peak since the last frame, and whether a strike sounds
pub const FRAME_BYTES: usize = 2 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.gong.name",
    kind: PluginKind::Effect,
    schemas,
    ports: midi_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    tests: TestHints { no_adopt: &["exciter"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:gong", 1)
        .param(ParamSpec::new(KEYS[DAMP_INNER], 0.0, 1.0, 0.5))
        .param(ParamSpec::new(KEYS[DAMP_OUTER], 0.0, 1.0, 0.5))
        .param(ParamSpec::new(KEYS[MIC], 0.0, 1.0, 0.25));
    for &key in &KEYS[WG_BASE..IMP_GAIN] {
        schema = schema.param(ParamSpec::new(key, 0.0, 1.0, 0.5));
    }
    vec![
        schema
            .param(ParamSpec::new(KEYS[IMP_GAIN], -70.0, 0.0, -70.0).unit("dB"))
            .param(ParamSpec::new(KEYS[STRIKE_GAIN], -70.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[STRIKE_DURATION], 0.001, 0.2, 0.1005).unit("s"))
            .field(FieldSpec::choice("exciter", &EXCITER_KEYS, "input")),
    ]
}

/// The maximum lengths of the inner and the outer waveguides, in seconds (the original's, times the rate, truncated)
const INNER_SECONDS: f32 = 0.03643242;
const OUTER_SECONDS: f32 = 0.05722782;
/// The junctions' average factor, a third of the four waveguides meeting (the original's 0.666666666666f)
const JUNCTION_SHARE: f32 = 0.666_666_666_666;
/// The strike's trigger: a transient above this of full scale starts a strike
const TRIGGER: f32 = 0.05;
/// The angular step of the strike's oscillators (the original's 6.2831852f, a rounded 2 pi)
const TAU: f32 = 6.2831852;

/// The gain of a level in dB, as the original's `DB_CO`: silent below -90 dB
fn db_co(db: f32) -> f32 {
    if db > -90.0 { 10.0f32.powf(db * 0.05) } else { 0.0 }
}

/// `flush_to_zero`: denormals and the tiny go to zero (a long tail decays through them, and they cost time)
#[inline]
fn flush(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// One waveguide of the gong model: two directions of a delay line (the ring of `buf`), a one-pole low-pass at its
/// end (`fc`, the damping) and a first-order allpass stiffness filter whose coefficient moves with the wave's level
/// (`a1a` at its most positive, `a1b` at its most negative): swh's `waveguide_nl`
struct Waveguide {
    size: usize,
    buf: [Vec<f32>; 2],
    ptr: usize,
    delay: usize,
    fc: f32,
    lp: [f32; 2],
    a1a: f32,
    a1b: f32,
    zm1: [f32; 2],
}

impl Waveguide {
    fn new(size: usize) -> Waveguide {
        Waveguide {
            size,
            buf: [vec![0.0; size], vec![0.0; size]],
            ptr: 0,
            delay: size,
            fc: 0.5,
            lp: [0.0; 2],
            a1a: 1.0,
            a1b: 1.0,
            zm1: [0.0; 2],
        }
    }

    /// `waveguide_nl_reset`: the rings and the filters' memories (the pointer and the delay stay)
    fn reset(&mut self) {
        for b in &mut self.buf {
            b.fill(0.0);
        }
        self.lp = [0.0; 2];
        self.zm1 = [0.0; 2];
    }

    /// `waveguide_nl_set_delay`: the delay in frames, clamped to the ring
    fn set_delay(&mut self, delay: f32) {
        let d = delay as i64;
        self.delay = if d > self.size as i64 {
            self.size
        } else if d < 1 {
            1
        } else {
            d as usize
        };
    }

    /// `waveguide_nl_set_ap`: the stiffness coefficients of the two ends
    fn set_ap(&mut self, da: f32, db: f32) {
        self.a1a = (1.0 - da) / (1.0 + da);
        self.a1b = (1.0 - db) / (1.0 + db);
    }

    /// The stiffness coefficient at the level `x`: the original's `b` is computed in double, as its `1.0` is
    #[inline]
    fn coefficient(&self, x: f32) -> f32 {
        let mut b = ((f64::from(x) + 1.0) * 6.0) as f32;
        if b > 1.0 {
            b = 1.0;
        }
        if b < 0.0 {
            b = 0.0;
        }
        b * self.a1a + (1.0 - b) * self.a1b
    }

    /// `waveguide_nl_process`: one frame, the inputs written into the rings, the two outputs read from them
    #[inline]
    fn process(&mut self, in0: f32, in1: f32) -> (f32, f32) {
        let idx = (self.ptr + self.delay) % self.size;

        let mut o0 = self.buf[0][idx];
        o0 = flush(self.lp[0] * (self.fc - 1.0) + self.fc * o0);
        self.lp[0] = o0;
        let a1 = self.coefficient(o0);
        let t0 = flush(o0 * -a1 + self.zm1[0]);
        self.zm1[0] = flush(t0 * a1 + o0);

        let mut o1 = self.buf[1][idx];
        o1 = flush(self.lp[1] * (self.fc - 1.0) + self.fc * o1);
        self.lp[1] = o1;
        let a1 = self.coefficient(o1);
        let t1 = flush(o1 * -a1 + self.zm1[1]);
        self.zm1[1] = flush(t1 * a1 + o1);

        self.buf[0][self.ptr] = flush(in0);
        self.buf[1][self.ptr] = flush(in1);
        self.ptr = if self.ptr == 0 { self.size - 1 } else { self.ptr - 1 };
        (t0, t1)
    }
}

/// The beater of one side: the strike's frames left, the two oscillators of the pressure wave, and the level of the
/// strike (the input's transient, the note's velocity)
#[derive(Clone, Copy)]
struct Beater {
    running: u32,
    x: f32,
    y: f32,
    xm: f32,
    ym: f32,
    imp_level: f32,
}

impl Beater {
    /// The original's start: the oscillators at (0.5, 0) and (0.5, 0)
    fn new() -> Beater {
        Beater { running: 0, x: 0.5, y: 0.0, xm: 0.5, ym: 0.0, imp_level: 0.0 }
    }

    /// `activate`: no strike, the oscillators back at their start
    fn reset(&mut self) {
        *self = Beater { imp_level: self.imp_level, ..Beater::new() };
    }

    /// One frame of the beater's run loop (the original's two loops, one sample at a time): the frame at the trigger
    /// passes at its impulse gain, the strike starts with the next one
    #[inline]
    fn step(&mut self, x: f32, p: &Strike) -> f32 {
        if self.running == 0 {
            if x.abs() > TRIGGER {
                self.running = p.length;
                self.imp_level = x.abs();
            }
            return x * p.imp_amp;
        }
        if x.abs() > self.imp_level {
            self.imp_level = x.abs();
        }
        self.x -= p.omega * self.y;
        self.y += p.omega * self.x;
        self.xm -= p.omega * 0.5 * self.ym;
        self.ym += p.omega * 0.5 * self.xm;
        let out = x * p.imp_amp + self.y * p.strike_amp * self.imp_level * 4.0 * self.ym;
        self.running -= 1;
        out
    }
}

/// The beater's settings for a piece
#[derive(Clone, Copy)]
struct Strike {
    imp_amp: f32,
    strike_amp: f32,
    omega: f32,
    length: u32,
}

/// One side of the stereo channel: its gong (the eight waveguides and the junctions) and its beater
struct Side {
    wg: Vec<Waveguide>,
    out: [f32; 16],
    beat: Beater,
}

impl Side {
    fn new(inner: usize, outer: usize) -> Side {
        let wg = (0..8).map(|i| Waveguide::new(if i < 4 { inner } else { outer })).collect();
        Side { wg, out: [0.0; 16], beat: Beater::new() }
    }

    /// One frame of the gong model (the original's `runGong` loop body): the junctions from the last frame's
    /// deflections, the eight waveguides fed and read, the output at the microphone
    #[inline]
    fn gong(&mut self, input: f32, micpos: f32) -> f32 {
        let out = &mut self.out;
        let alpha = (out[0] + out[2] + out[4] + out[6]) * 0.5 + input;
        let beta = (out[1] + out[9] + out[14]) * JUNCTION_SHARE;
        let gamma = (out[3] + out[8] + out[11]) * JUNCTION_SHARE;
        let delta = (out[5] + out[10] + out[13]) * JUNCTION_SHARE;
        let epsilon = (out[7] + out[12] + out[15]) * JUNCTION_SHARE;
        // (junction a, junction b) of each waveguide, as the original's RUN_WG calls
        let junctions = [
            (beta, alpha),
            (gamma, alpha),
            (delta, alpha),
            (epsilon, alpha),
            (beta, gamma),
            (gamma, delta),
            (delta, epsilon),
            (epsilon, beta),
        ];
        for (n, (ja, jb)) in junctions.into_iter().enumerate() {
            let (o0, o1) = self.wg[n].process(ja - out[2 * n + 1], jb - out[2 * n]);
            out[2 * n] = o0;
            out[2 * n + 1] = o1;
        }
        (1.0 - micpos) * alpha + micpos * delta
    }
}

struct Gong {
    knobs: Knobs<30>,
    rate: f32,
    beater: bool,
    inner: usize,
    outer: usize,
    sides: [Side; 2],
    peak: f32,
    striking: bool,
}

impl Gong {
    fn new(knobs: Knobs<30>, rate: u32, beater: bool) -> Gong {
        let fs = rate as f32;
        let inner = (fs * INNER_SECONDS) as usize;
        let outer = (fs * OUTER_SECONDS) as usize;
        Gong {
            knobs,
            rate: fs,
            beater,
            inner,
            outer,
            sides: [Side::new(inner, outer), Side::new(inner, outer)],
            peak: 0.0,
            striking: false,
        }
    }

    /// The waveguides' delays, stiffnesses and damping at frame `f` of a block of `n` frames: each knob glides from
    /// where the last block ended to now (the original sets them once per block)
    fn tune(&mut self, f: usize, n: usize) {
        let k = &self.knobs;
        let fc_inner = 1.0 - k.ramp(DAMP_INNER).at(f, n) * 0.1423;
        let fc_outer = 1.0 - k.ramp(DAMP_OUTER).at(f, n) * 0.19543;
        for side in &mut self.sides {
            for (i, wg) in side.wg.iter_mut().enumerate() {
                let (maxsize, fc) = if i < 4 { (self.inner, fc_inner) } else { (self.outer, fc_outer) };
                let base = WG_BASE + 3 * i;
                wg.set_delay(maxsize as f32 * k.ramp(base).at(f, n));
                wg.set_ap(k.ramp(base + 1).at(f, n), k.ramp(base + 2).at(f, n));
                wg.fc = fc;
            }
        }
    }

    /// The beater's settings at frame `f` of a block of `n` frames
    fn strike(&self, f: usize, n: usize) -> Strike {
        let k = &self.knobs;
        let duration = k.ramp(STRIKE_DURATION).at(f, n);
        Strike {
            imp_amp: db_co(k.ramp(IMP_GAIN).at(f, n)),
            strike_amp: db_co(k.ramp(STRIKE_GAIN).at(f, n)),
            omega: TAU / (duration * self.rate),
            length: (duration * self.rate) as u32,
        }
    }
}

impl Effect for Gong {
    const MIDI: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let beater = self.beater;
        for (f, frame) in frames.iter_mut().enumerate() {
            self.tune(f, n);
            let strike = self.strike(f, n);
            let micpos = self.knobs.ramp(MIC).at(f, n);
            for (side, state) in self.sides.iter_mut().enumerate() {
                let x = frame[side];
                let input = if beater { state.beat.step(x, &strike) } else { x };
                let y = state.gong(input, micpos);
                self.peak = self.peak.max(y.abs());
                frame[side] = y;
                self.striking |= state.beat.running > 0;
            }
        }
    }

    /// The beater's strike of a note, from the note's sample on (only with the beater as the exciter)
    fn note_on(&mut self, _channel: u8, _key: u8, velocity: f32) {
        if !self.beater {
            return;
        }
        let length = (self.knobs.get(STRIKE_DURATION) * self.rate) as u32;
        for state in &mut self.sides {
            state.beat.running = length;
            state.beat.imp_level = velocity;
        }
    }

    fn reset(&mut self) {
        for state in &mut self.sides {
            for wg in &mut state.wg {
                wg.reset();
            }
            state.out = [0.0; 16];
            state.beat.reset();
        }
        self.peak = 0.0;
        self.striking = false;
    }

    /// The gong's sound is its state: the sides go on where they were. An exciter other than the old one is not
    /// adopted (`no_adopt`): the old unit plays its tail
    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.beater != self.beater {
            return false;
        }
        std::mem::swap(&mut self.sides, &mut old.sides);
        true
    }

    /// The live frame: the peak of the output since the last frame, and whether a strike sounds
    fn display(&mut self, frame: &mut [u8]) {
        let striking = self.striking || self.sides.iter().any(|s| s.beat.running > 0);
        put_f32s(frame, &[self.peak, f32::from(u8::from(striking))]);
        self.peak = 0.0;
        self.striking = false;
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let beater = view.choice("exciter", |k| match k {
        "input" => Some(false),
        "beater" => Some(true),
        _ => None,
    })?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Gong::new(knobs, rate, beater)))
}
