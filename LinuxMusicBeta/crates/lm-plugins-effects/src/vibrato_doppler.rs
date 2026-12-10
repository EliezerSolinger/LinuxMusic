//! Vibrato and Doppler: two effects of the LADSPA sets in one rack unit, a mode each. The unit (its rack face: a 60s
//! rotary-and-vibrato effects box) has both algorithms ported from their C sources, sample by sample against the
//! compiled originals (tests/vibrato_doppler.rs):
//!
//! - VIBRATO (TAP Vibrato, Tom Szilagyi, GPL, `tap_vibrato.c`): pure pitch modulation. A ring of `buflen` samples,
//!   `buflen = ceil(0.2 * rate / pi)`, is read at a position that swings with a cosine: a delay of
//!   `depth * (1 - cos(phase))` samples, interpolated linearly, where the depth is set so that the peak pitch
//!   deviation is the depth in percent (2 % is a gentle vibrato at 5 Hz). Dry and wet levels are the original's.
//! - REFLECTOR (TAP Reflector, Tom Szilagyi, GPL, `tap_reflector.c`): a moving reflector, the Doppler of a sound
//!   bounced off a surface that moves. The input is split into two delayed copies (1/3 and 2/3 of a fragment) and
//!   three rings (the input and the two delayed copies) are read at three points that move through the fragment; each
//!   read is weighted by a raised cosine of its position in the fragment, so the three taps cross-fade as the
//!   fragment turns. The fragment length (20 to 1600 ms) sets the rate of the sweep.
//!
//! Both are mono algorithms: each side of a stereo channel runs its own copy, fed its own side, and a mono channel is
//! one signal on both sides (the mean of the two sides is the algorithm's output).
//!
//! Defaults. The originals' own defaults are silent for the vibrato (0 Hz, 0 %: no modulation, a plain delay) and the
//! unit is for hearing, so the vibrato rests at 5 Hz and 2 % (a gentle vibrato), with the dry level off and the wet at
//! 0 dB as the original. The reflector's are the original's: a 415 ms fragment, the dry off, the wet at 0 dB.
//!
//! Latency and centring: the vibrato's delay is centred on its latency. The dry path is read `buflen - 1 - buflen / 2`
//! samples back (1527 at 48 kHz, measured on the original's impulse response), and the wet path is read at the same
//! centre, `buflen / 2`, moved by `depth * cos(phase)`: its delay is the latency plus or minus the depth, so the
//! vibrato swings both ways about the latency. The original reads its wet at `buflen - 1 - depth * (1 - cos)`, which
//! is centred on the latency only at its largest depth; at the defaults the wet was 2903 samples late against the dry's
//! 1527, and a dry and wet mix was comb-filtered. The depth is limited to the half swing (the latency itself), so the
//! delay never goes below 0: the latency is what the largest depth needs, 1527 at 48 kHz (the original's clip was one
//! sample more, `buflen / 2`). The reflector has no latency (the original reports none).
//!
//! Departures from the originals: the wet centring and the depth limit (the A/B proves them against the original with
//! that one change, tests/data/vibratodoppler/ab/README), and, in the state that the A/B does not reach: when the fragment knob shrinks while
//! the fragment's position is past the new length, the original's read index underflows (an unsigned wrap); the port
//! brings the position into the ring first, and does the same for the rings' positions. The cosine table index is
//! clamped to its last entry as a guard (float rounding at the end of a fragment can reach the table's end).
//!
//! The original is compiled with `-ffast-math` (the renderer runs that build), which fuses multiply-adds: the port keeps
//! the operation order of the C and runs in single precision where the C does, and the one fused step that moves the
//! delay (the wet read, `buflen / 2 - depth * cos`, with one rounding) is the same fused step. Its
//! references are rendered in blocks of 32 frames, the engine's grid, where the original's phase accumulates as the
//! port's does (at 256 the phase is accumulated at other points and single samples flip the cosine's table index).
//!
//! State, version 1: parameters `vibFreq` (0 to 30 Hz, 5), `vibDepth` (0 to 20 %, 2), `vibDry`, `reflDry` (-90 to 20
//! dB, -90), `vibWet`, `reflWet` (-90 to 20 dB, 0), `reflFragment` (20 to 1600 ms, 415); field `mode` (`vibrato`,
//! `reflector`; `vibrato`). A change of mode rebuilds the unit (the old sound is not carried over). No live frame: the
//! originals publish no measurement.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "vibratodoppler";

// The parameters, in the schema's order
const VIB_FREQ: usize = 0;
const VIB_DEPTH: usize = 1;
const VIB_DRY: usize = 2;
const VIB_WET: usize = 3;
const REFL_FRAGMENT: usize = 4;
const REFL_DRY: usize = 5;
const REFL_WET: usize = 6;

const KEYS: [&str; 7] = ["vibFreq", "vibDepth", "vibDry", "vibWet", "reflFragment", "reflDry", "reflWet"];

/// TAP Vibrato's limits: the frequency (Hz) and the depth (% of its maximum)
const PM_FREQ: f32 = 30.0;
const PM_DEPTH: f32 = 20.0;
/// TAP Reflector's fragment limits (ms)
const MIN_FRAGMENT_MS: f32 = 20.0;
const MAX_FRAGMENT_MS: f32 = 1600.0;
/// The cosine table of both (the original's `COS_TABLE_SIZE`)
const COS_TABLE_SIZE: usize = 1024;

/// The two algorithms
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Vibrato,
    Reflector,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Vibrato, Mode::Reflector];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Vibrato => "vibrato",
            Mode::Reflector => "reflector",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 2] = ["vibrato", "reflector"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.vibratodoppler.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    // (a change of mode is a different algorithm: the unit is rebuilt and the old sound is not carried over)
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:vibratodoppler", 1)
            .param(ParamSpec::new("vibFreq", 0.0, PM_FREQ as f64, 5.0).unit("Hz"))
            .param(ParamSpec::new("vibDepth", 0.0, PM_DEPTH as f64, 2.0).unit("%"))
            .param(ParamSpec::new("vibDry", -90.0, 20.0, -90.0).unit("dB"))
            .param(ParamSpec::new("vibWet", -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("reflFragment", MIN_FRAGMENT_MS as f64, MAX_FRAGMENT_MS as f64, 415.0).unit("ms"))
            .param(ParamSpec::new("reflDry", -90.0, 20.0, -90.0).unit("dB"))
            .param(ParamSpec::new("reflWet", -90.0, 20.0, 0.0).unit("dB"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Vibrato.key())),
    ]
}

/// LADSPA's `LIMIT`, on floats (the C macro: below `lo` gives `lo`, above `hi` gives `hi`)
#[inline]
fn limit(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// The plugins' `db2lin`: 0 at -90 dB and under
#[inline]
fn db2lin(x: f32) -> f32 {
    if x > -90.0 { 10f32.powf(x * 0.05) } else { 0.0 }
}

/// The cosine table: `cos(i * 2 pi / 1024)`, computed as the C does (a double argument, a float cosine)
fn cos_table() -> Vec<f32> {
    (0..COS_TABLE_SIZE)
        .map(|i| {
            let arg = f64::from(i as f32 * 2.0f32) * std::f64::consts::PI / COS_TABLE_SIZE as f64;
            (arg as f32).cos()
        })
        .collect()
}

/// TAP's `push_buffer`: the sample falling out of a ring, and the new one going in
#[inline]
fn push(ring: &mut [f32], buflen: usize, pos: &mut usize, x: f32) -> f32 {
    let out = ring[*pos];
    ring[*pos] = x;
    *pos += 1;
    if *pos >= buflen {
        *pos = 0;
    }
    out
}

/// TAP's `read_buffer`: `n` past the position (0 is the oldest sample), wrapped into the ring
#[inline]
fn read(ring: &[f32], buflen: usize, pos: usize, n: usize) -> f32 {
    let mut i = n + pos;
    while i >= buflen {
        i -= buflen;
    }
    ring[i]
}

/// TAP's `buffer_offset`: a fractional delay position as an index, below 0 the oldest sample
#[inline]
fn buffer_offset(n: f32) -> usize {
    if n > 0.0 { n as usize } else { 0 }
}

/// The vibrato's half swing in samples: the delay's largest excursion either side of the latency, which is the
/// latency itself (`buflen - 1 - buflen / 2`, 1527 at 48 kHz)
fn vibrato_half_swing(buflen: usize) -> usize {
    buflen - 1 - buflen / 2
}

/// The vibrato's ring length in samples: `ceil(0.2 * rate / pi)` in the original's arithmetic
fn vibrato_buflen(rate: u32) -> usize {
    (f64::from(0.2f32 * rate as f32) / std::f64::consts::PI).ceil() as usize
}

/// The vibrato's settings of a piece, as the original's `run` computes them
#[derive(Clone, Copy)]
struct VibSet {
    freq: f32,
    depth: f32,
    dry: f32,
    wet: f32,
}

impl VibSet {
    fn from_knobs(k: &Knobs<7>, buflen: usize, rate: u32) -> Self {
        let freq = limit(k.get(VIB_FREQ), 0.0, PM_FREQ);
        // the depth in samples: the percentage of the maximum, over the rate and the frequency (the original's
        // double-precision division), limited to the half swing of the delay: the wet delay is centred on the dry's
        // delay, so it must not go below 0
        let half = vibrato_half_swing(buflen) as f64;
        let percent = limit(k.get(VIB_DEPTH), 0.0, PM_DEPTH);
        let d = f64::from(percent * rate as f32 / 200.0) / std::f64::consts::PI / f64::from(freq);
        let clamped = if d < 0.0 {
            0.0
        } else if d > half {
            half
        } else {
            d
        };
        // (at a frequency of 0 the original's depth is 0: no modulation)
        let depth = if freq == 0.0 { 0.0 } else { clamped as f32 };
        Self {
            freq,
            depth,
            dry: db2lin(limit(k.get(VIB_DRY), -90.0, 20.0)),
            wet: db2lin(limit(k.get(VIB_WET), -90.0, 20.0)),
        }
    }
}

/// One side of the vibrato: its ring and the phase of its cosine
struct VibratoSide {
    ring: Vec<f32>,
    pos: usize,
    phase: f32,
}

impl VibratoSide {
    fn new(buflen: usize) -> Self {
        Self { ring: vec![0.0; buflen], pos: 0, phase: 0.0 }
    }

    fn reset(&mut self) {
        self.ring.fill(0.0);
        self.pos = 0;
        self.phase = 0.0;
    }

    /// A piece of one side, in place. The phase of each sample is the block's start plus the original's
    /// `COS_TABLE_SIZE * freq * sample_index / sample_rate`, in single precision
    fn run(&mut self, x: &mut [f32], s: &VibSet, cos: &[f32], buflen: usize, rate: u32) {
        let rate_f = rate as f32;
        for (k, sample) in x.iter_mut().enumerate() {
            let input = *sample;
            let mut phase = COS_TABLE_SIZE as f32 * s.freq * (k as f32) / rate_f + self.phase;
            while phase >= COS_TABLE_SIZE as f32 {
                phase -= COS_TABLE_SIZE as f32;
            }
            push(&mut self.ring, buflen, &mut self.pos, input);
            // `depth * (1 - cos)` as the original's fast-math build fuses it: one multiply-add, depth - depth * cos
            // the wet read is centred on the dry's read position (buflen / 2): its delay is the dry's delay plus
            // depth * cos, so the vibrato swings both ways about the latency
            let base = (buflen / 2) as f32;
            let fpos = (-s.depth).mul_add(cos[(phase as usize).min(COS_TABLE_SIZE - 1)], base);
            let n = fpos.floor();
            let rem = fpos - n;
            let s_a = read(&self.ring, buflen, self.pos, buffer_offset(n));
            let s_b = read(&self.ring, buflen, self.pos, buffer_offset(n) + 1);
            *sample = s.wet * ((1.0 - rem) * s_a + rem * s_b) + s.dry * read(&self.ring, buflen, self.pos, buflen / 2);
        }
        let count = x.len() as f32;
        self.phase += COS_TABLE_SIZE as f32 * s.freq * count / rate_f;
        while self.phase >= COS_TABLE_SIZE as f32 {
            self.phase -= COS_TABLE_SIZE as f32;
        }
    }
}

/// The reflector's settings of a piece
#[derive(Clone, Copy)]
struct ReflSet {
    /// The fragment's length in samples (the original's `buflen0`), and the two delayed copies'
    len: usize,
    delay1: usize,
    delay2: usize,
    dry: f32,
    /// The wet level with the original's 1/3 factor for the three taps
    wet: f32,
}

impl ReflSet {
    fn from_knobs(k: &Knobs<7>, rate: u32) -> Self {
        let fragment = limit(k.get(REFL_FRAGMENT), MIN_FRAGMENT_MS, MAX_FRAGMENT_MS);
        // 2 * fragment * rate / 1000, in single precision, truncated to samples
        let len = (2.0f32 * fragment * rate as f32 / 1000.0) as usize;
        Self {
            len,
            delay1: len / 3,
            delay2: 2 * len / 3,
            dry: db2lin(limit(k.get(REFL_DRY), -90.0, 20.0)),
            wet: 0.333_333_f32 * db2lin(limit(k.get(REFL_WET), -90.0, 20.0)),
        }
    }
}

/// One side of the reflector: the two delayed copies, the three rings, their positions and the fragment's position
struct ReflectorSide {
    delay1: Vec<f32>,
    dpos1: usize,
    delay2: Vec<f32>,
    dpos2: usize,
    ring0: Vec<f32>,
    pos0: usize,
    ring1: Vec<f32>,
    pos1: usize,
    ring2: Vec<f32>,
    pos2: usize,
    frag: usize,
}

impl ReflectorSide {
    /// Sized for the longest fragment at this rate
    fn new(max: usize) -> Self {
        Self {
            delay1: vec![0.0; max],
            dpos1: 0,
            delay2: vec![0.0; max],
            dpos2: 0,
            ring0: vec![0.0; max],
            pos0: 0,
            ring1: vec![0.0; max],
            pos1: 0,
            ring2: vec![0.0; max],
            pos2: 0,
            frag: 0,
        }
    }

    fn reset(&mut self) {
        for v in [&mut self.delay1, &mut self.delay2, &mut self.ring0, &mut self.ring1, &mut self.ring2] {
            v.fill(0.0);
        }
        self.dpos1 = 0;
        self.dpos2 = 0;
        self.pos0 = 0;
        self.pos1 = 0;
        self.pos2 = 0;
        self.frag = 0;
    }

    /// A piece of one side, in place: the original's `run`, sample by sample
    fn run(&mut self, x: &mut [f32], s: &ReflSet, cos: &[f32]) {
        let (bl0, bl1, bl2) = (s.len, s.len, s.len);
        // a fragment that shrank under the read position (or a position past a shorter ring) is brought back into
        // its ring; the original reads a negative index there
        if self.frag >= bl0 {
            self.frag %= bl0;
        }
        if self.pos0 >= bl0 {
            self.pos0 %= bl0;
        }
        if self.pos1 >= bl1 {
            self.pos1 %= bl1;
        }
        if self.pos2 >= bl2 {
            self.pos2 %= bl2;
        }
        if self.dpos1 >= s.delay1.max(1) {
            self.dpos1 %= s.delay1.max(1);
        }
        if self.dpos2 >= s.delay2.max(1) {
            self.dpos2 %= s.delay2.max(1);
        }
        for sample in x.iter_mut() {
            let input = *sample;
            let in1 = push(&mut self.delay1, s.delay1, &mut self.dpos1, input);
            let in2 = push(&mut self.delay2, s.delay2, &mut self.dpos2, input);

            push(&mut self.ring0, bl0, &mut self.pos0, in2);
            push(&mut self.ring1, bl1, &mut self.pos1, in1);
            push(&mut self.ring2, bl2, &mut self.pos2, input);

            let fp1 = (self.frag + bl0 / 3) % bl0;
            let fp2 = (self.frag + 2 * bl1 / 3) % bl1;

            let out0 = read(&self.ring0, bl0, self.pos0, bl0 - self.frag - 1);
            let out1 = read(&self.ring1, bl1, self.pos1, bl1 - fp1 - 1);
            let out2 = read(&self.ring2, bl2, self.pos2, bl2 - fp2 - 1);

            self.frag += 2;
            if self.frag >= bl0 {
                self.frag = 0;
            }

            let arg0 = ((self.frag as f32 / bl0 as f32) * COS_TABLE_SIZE as f32) as usize;
            let arg1 = ((fp1 as f32 / bl1 as f32) * COS_TABLE_SIZE as f32) as usize;
            let arg2 = ((fp2 as f32 / bl2 as f32) * COS_TABLE_SIZE as f32) as usize;
            let am0 = 1.0 - cos[arg0.min(COS_TABLE_SIZE - 1)];
            let am1 = 1.0 - cos[arg1.min(COS_TABLE_SIZE - 1)];
            let am2 = 1.0 - cos[arg2.min(COS_TABLE_SIZE - 1)];

            *sample = s.dry * input + s.wet * (am0 * out0 + am1 * out1 + am2 * out2);
        }
    }
}

/// The two algorithms' state, both sides
enum Engine {
    Vibrato { buflen: usize, sides: [VibratoSide; 2] },
    Reflector { sides: [ReflectorSide; 2] },
}

struct VibratoDoppler {
    knobs: Knobs<7>,
    mode: Mode,
    rate: u32,
    cos: Vec<f32>,
    engine: Engine,
}

impl VibratoDoppler {
    fn new(knobs: Knobs<7>, mode: Mode, rate: u32) -> Self {
        let engine = match mode {
            Mode::Vibrato => {
                let buflen = vibrato_buflen(rate);
                Engine::Vibrato { buflen, sides: [VibratoSide::new(buflen), VibratoSide::new(buflen)] }
            }
            Mode::Reflector => {
                // the longest fragment's ring (2 * 1600 ms), with the delay copies inside it
                let max = (2.0f32 * MAX_FRAGMENT_MS * rate as f32 / 1000.0) as usize + 2;
                Engine::Reflector { sides: [ReflectorSide::new(max), ReflectorSide::new(max)] }
            }
        };
        Self { knobs, mode, rate, cos: cos_table(), engine }
    }

    /// The dry path's delay of the vibrato, in samples: measured on the original's impulse response
    fn vibrato_dry_delay(buflen: usize) -> u32 {
        (buflen - 1 - buflen / 2) as u32
    }
}

impl Effect for VibratoDoppler {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let rate = self.rate;
        let cos = &self.cos;
        match &mut self.engine {
            Engine::Vibrato { buflen, sides } => {
                let set = VibSet::from_knobs(&self.knobs, *buflen, rate);
                // each side is one copy of the mono algorithm: gather its channel, run it, put it back
                let mut side_buf = [0.0f32; 4096];
                for (c, side) in sides.iter_mut().enumerate() {
                    for chunk in frames.chunks_mut(side_buf.len()) {
                        let n = chunk.len();
                        for (dst, f) in side_buf[..n].iter_mut().zip(chunk.iter()) {
                            *dst = f[c];
                        }
                        side.run(&mut side_buf[..n], &set, cos, *buflen, rate);
                        for (f, src) in chunk.iter_mut().zip(side_buf[..n].iter()) {
                            f[c] = *src;
                        }
                    }
                }
            }
            Engine::Reflector { sides } => {
                let set = ReflSet::from_knobs(&self.knobs, rate);
                let mut side_buf = [0.0f32; 4096];
                for (c, side) in sides.iter_mut().enumerate() {
                    for chunk in frames.chunks_mut(side_buf.len()) {
                        let n = chunk.len();
                        for (dst, f) in side_buf[..n].iter_mut().zip(chunk.iter()) {
                            *dst = f[c];
                        }
                        side.run(&mut side_buf[..n], &set, cos);
                        for (f, src) in chunk.iter_mut().zip(side_buf[..n].iter()) {
                            f[c] = *src;
                        }
                    }
                }
            }
        }
    }

    fn reset(&mut self) {
        match &mut self.engine {
            Engine::Vibrato { sides, .. } => sides.iter_mut().for_each(VibratoSide::reset),
            Engine::Reflector { sides } => sides.iter_mut().for_each(ReflectorSide::reset),
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        match &self.engine {
            Engine::Vibrato { buflen, .. } => Self::vibrato_dry_delay(*buflen),
            Engine::Reflector { .. } => 0,
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?;
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(VibratoDoppler::new(knobs, mode, rate)))
}
