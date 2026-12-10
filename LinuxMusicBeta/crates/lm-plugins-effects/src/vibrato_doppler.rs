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
//! Glides (the coordinator's rule): every continuous knob ramps over the piece in which it changed: the vibrato's
//! frequency (its phase is the integral of it), its depth in samples, the levels; the reflector's fragment length is
//! read per sample and the levels ramp. A constant knob is the original's value exactly, so the A/B cases prove the
//! same sound; a moving one is measured by a test (no sample step larger than the tone's own).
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
use lm_dsp::small_effects::Ramp;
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

/// The vibrato's settings, each a ramp over the piece (a knob that moved glides from its old value to its new one; the
/// original's are constant over a call, and a constant ramp is the original's value exactly)
#[derive(Clone, Copy)]
struct VibRamps {
    /// Hz
    freq: Ramp,
    /// samples: the depth of the delay's swing
    depth: Ramp,
    /// linear gains
    dry: Ramp,
    wet: Ramp,
}

/// The depth in samples of a vibrato at `percent` and `freq`, as the original's `run` computes it: the percentage of
/// the maximum, over the rate and the frequency (the original's double-precision division), limited to the half swing
/// of the delay (the wet delay is centred on the dry's, so it must not go below 0). At a frequency of 0 there is no
/// modulation
fn vibrato_depth(freq: f32, percent: f32, buflen: usize, rate: u32) -> f32 {
    if freq == 0.0 {
        return 0.0;
    }
    let half = vibrato_half_swing(buflen) as f64;
    let d = f64::from(percent * rate as f32 / 200.0) / std::f64::consts::PI / f64::from(freq);
    let clamped = if d < 0.0 {
        0.0
    } else if d > half {
        half
    } else {
        d
    };
    clamped as f32
}

/// A ramp over the frames `base..base + len` of a piece of `total` frames: the same ramp, cut (a ramp that holds is
/// returned as it is)
fn part(r: Ramp, base: usize, len: usize, total: usize) -> Ramp {
    if r.from == r.to {
        return r;
    }
    let end = if base + len >= total { r.to } else { r.at(base + len, total) };
    Ramp { from: r.at(base, total), to: end }
}

impl VibRamps {
    fn from_knobs(k: &Knobs<7>, buflen: usize, rate: u32) -> Self {
        let (f, p, d, w) = (k.ramp(VIB_FREQ), k.ramp(VIB_DEPTH), k.ramp(VIB_DRY), k.ramp(VIB_WET));
        let freq = Ramp { from: limit(f.from, 0.0, PM_FREQ), to: limit(f.to, 0.0, PM_FREQ) };
        let depth = Ramp {
            from: vibrato_depth(freq.from, limit(p.from, 0.0, PM_DEPTH), buflen, rate),
            to: vibrato_depth(freq.to, limit(p.to, 0.0, PM_DEPTH), buflen, rate),
        };
        let gain = |v: f32| db2lin(limit(v, -90.0, 20.0));
        Self {
            freq,
            depth,
            dry: Ramp { from: gain(d.from), to: gain(d.to) },
            wet: Ramp { from: gain(w.from), to: gain(w.to) },
        }
    }

    /// The settings of the frames `base..base + len` of a piece of `total` frames
    fn part(&self, base: usize, len: usize, total: usize) -> Self {
        Self {
            freq: part(self.freq, base, len, total),
            depth: part(self.depth, base, len, total),
            dry: part(self.dry, base, len, total),
            wet: part(self.wet, base, len, total),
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
    /// `COS_TABLE_SIZE * freq * sample_index / sample_rate`, in single precision. The frequency glides linearly over the
    /// piece, so the phase is the integral of it: with a frequency that holds, the terms are the original's
    fn run(&mut self, x: &mut [f32], s: &VibRamps, cos: &[f32], buflen: usize, rate: u32) {
        let rate_f = rate as f32;
        let c = COS_TABLE_SIZE as f32;
        let len = x.len();
        let lenf = len as f32;
        let f0 = s.freq.from;
        // the frequency's change per sample over the piece (0 when it holds)
        let slope = if s.freq.from == s.freq.to { 0.0 } else { (s.freq.to - s.freq.from) / lenf };
        for (k, sample) in x.iter_mut().enumerate() {
            let kf = k as f32;
            let input = *sample;
            let mut phase = (c * f0 * kf + c * slope * kf * kf * 0.5) / rate_f + self.phase;
            while phase >= c {
                phase -= c;
            }
            push(&mut self.ring, buflen, &mut self.pos, input);
            // `depth * (1 - cos)` as the original's fast-math build fuses it: one multiply-add, depth - depth * cos
            // the wet read is centred on the dry's read position (buflen / 2): its delay is the dry's delay plus
            // depth * cos, so the vibrato swings both ways about the latency
            let base = (buflen / 2) as f32;
            let depth = s.depth.at(k, len);
            let fpos = (-depth).mul_add(cos[(phase as usize).min(COS_TABLE_SIZE - 1)], base);
            let whole = fpos.floor();
            let rem = fpos - whole;
            let s_a = read(&self.ring, buflen, self.pos, buffer_offset(whole));
            let s_b = read(&self.ring, buflen, self.pos, buffer_offset(whole) + 1);
            let (wet, dry) = (s.wet.at(k, len), s.dry.at(k, len));
            *sample = wet * ((1.0 - rem) * s_a + rem * s_b) + dry * read(&self.ring, buflen, self.pos, buflen / 2);
        }
        self.phase += (c * f0 * lenf + c * slope * lenf * lenf * 0.5) / rate_f;
        while self.phase >= c {
            self.phase -= c;
        }
    }
}

/// The reflector's settings, each a ramp over the piece: the fragment's length (ms), and the dry and the wet (linear; the
/// wet with the original's 1/3 factor for the three taps)
#[derive(Clone, Copy)]
struct ReflRamps {
    fragment: Ramp,
    dry: Ramp,
    wet: Ramp,
}

impl ReflRamps {
    fn from_knobs(k: &Knobs<7>) -> Self {
        let (f, d, w) = (k.ramp(REFL_FRAGMENT), k.ramp(REFL_DRY), k.ramp(REFL_WET));
        let frag = |v: f32| limit(v, MIN_FRAGMENT_MS, MAX_FRAGMENT_MS);
        let gain = |v: f32| db2lin(limit(v, -90.0, 20.0));
        Self {
            fragment: Ramp { from: frag(f.from), to: frag(f.to) },
            dry: Ramp { from: gain(d.from), to: gain(d.to) },
            wet: Ramp { from: 0.333_333_f32 * gain(w.from), to: 0.333_333_f32 * gain(w.to) },
        }
    }

    /// The settings of the frames `base..base + len` of a piece of `total` frames
    fn part(&self, base: usize, len: usize, total: usize) -> Self {
        Self {
            fragment: part(self.fragment, base, len, total),
            dry: part(self.dry, base, len, total),
            wet: part(self.wet, base, len, total),
        }
    }
}

/// The fragment's length in samples (the original's `buflen0`): `2 * fragment * rate / 1000` in single precision,
/// truncated
fn fragment_len(ms: f32, rate: u32) -> usize {
    (2.0f32 * ms * rate as f32 / 1000.0) as usize
}

/// A position brought into its ring of `len` samples (a ring that shrank under it)
fn wrap_into(pos: &mut usize, len: usize) {
    let len = len.max(1);
    if *pos >= len {
        *pos %= len;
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

    /// A piece of one side, in place: the original's `run`, sample by sample, with the fragment's length, the dry and
    /// the wet of each sample (the ramps over the piece; read as whole samples, as the original does, while they hold)
    fn run(&mut self, x: &mut [f32], s: &ReflRamps, cos: &[f32], rate: u32) {
        let total = x.len();
        for (k, sample) in x.iter_mut().enumerate() {
            let len = fragment_len(s.fragment.at(k, total), rate).max(1);
            let (d1, d2) = (len / 3, 2 * len / 3);
            let (dry, wet) = (s.dry.at(k, total), s.wet.at(k, total));
            let input = *sample;
            // a fragment or a position past a ring that shrank is brought back into it (the original reads a negative
            // index there)
            wrap_into(&mut self.frag, len);
            wrap_into(&mut self.pos0, len);
            wrap_into(&mut self.pos1, len);
            wrap_into(&mut self.pos2, len);
            wrap_into(&mut self.dpos1, d1);
            wrap_into(&mut self.dpos2, d2);

            let in1 = push(&mut self.delay1, d1, &mut self.dpos1, input);
            let in2 = push(&mut self.delay2, d2, &mut self.dpos2, input);

            push(&mut self.ring0, len, &mut self.pos0, in2);
            push(&mut self.ring1, len, &mut self.pos1, in1);
            push(&mut self.ring2, len, &mut self.pos2, input);

            let fp1 = (self.frag + len / 3) % len;
            let fp2 = (self.frag + 2 * len / 3) % len;

            let out0 = read(&self.ring0, len, self.pos0, len - self.frag - 1);
            let out1 = read(&self.ring1, len, self.pos1, len - fp1 - 1);
            let out2 = read(&self.ring2, len, self.pos2, len - fp2 - 1);

            self.frag += 2;
            if self.frag >= len {
                self.frag = 0;
            }

            let arg0 = ((self.frag as f32 / len as f32) * COS_TABLE_SIZE as f32) as usize;
            let arg1 = ((fp1 as f32 / len as f32) * COS_TABLE_SIZE as f32) as usize;
            let arg2 = ((fp2 as f32 / len as f32) * COS_TABLE_SIZE as f32) as usize;
            let am0 = 1.0 - cos[arg0.min(COS_TABLE_SIZE - 1)];
            let am1 = 1.0 - cos[arg1.min(COS_TABLE_SIZE - 1)];
            let am2 = 1.0 - cos[arg2.min(COS_TABLE_SIZE - 1)];

            *sample = dry * input + wet * (am0 * out0 + am1 * out1 + am2 * out2);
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
        let total = frames.len();
        // the pieces of at most 4096 frames: a side is gathered in this buffer
        const CHUNK: usize = 4096;
        match &mut self.engine {
            Engine::Vibrato { buflen, sides } => {
                let buflen = *buflen;
                let ramps = VibRamps::from_knobs(&self.knobs, buflen, rate);
                // each side is one copy of the mono algorithm: gather its channel, run it, put it back
                let mut side_buf = [0.0f32; CHUNK];
                for (c, side) in sides.iter_mut().enumerate() {
                    for (i, chunk) in frames.chunks_mut(CHUNK).enumerate() {
                        let n = chunk.len();
                        for (dst, f) in side_buf[..n].iter_mut().zip(chunk.iter()) {
                            *dst = f[c];
                        }
                        let part = ramps.part(i * CHUNK, n, total);
                        side.run(&mut side_buf[..n], &part, cos, buflen, rate);
                        for (f, src) in chunk.iter_mut().zip(side_buf[..n].iter()) {
                            f[c] = *src;
                        }
                    }
                }
            }
            Engine::Reflector { sides } => {
                let ramps = ReflRamps::from_knobs(&self.knobs);
                let mut side_buf = [0.0f32; CHUNK];
                for (c, side) in sides.iter_mut().enumerate() {
                    for (i, chunk) in frames.chunks_mut(CHUNK).enumerate() {
                        let n = chunk.len();
                        for (dst, f) in side_buf[..n].iter_mut().zip(chunk.iter()) {
                            *dst = f[c];
                        }
                        let part = ramps.part(i * CHUNK, n, total);
                        side.run(&mut side_buf[..n], &part, cos, rate);
                        for (f, src) in chunk.iter_mut().zip(side_buf[..n].iter()) {
                            f[c] = *src;
                        }
                    }
                }
            }
        }
        self.knobs.settle();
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
