//! TAP Fractal Doubler: automatic double tracking (ADT). A stereo signal is delayed by two lines whose times wander
//! along a fractal path (25 to 50 ms, the Time Tracking knob sets the roughness of the wander), and their pitch
//! wobbles with a second fractal (the Pitch Tracking knob), so the copy never sits still against the dry track: the
//! sound of a voice sung twice. The dry signal and the wet (the two lines) each have a level and a stereo position of
//! their own. Ported from Tom Szilagyi's `tap_doubler.c` (the TAP plugins, Copyright (C) 2004 Tom Szilagyi, GPL), its
//! ring buffers, fractal and interpolation line by line.
//!
//! Signal path, per frame:
//! - both inputs go into their ring (0.06 s long at any rate: 11520 samples at 192 kHz, scaled);
//! - the pitch and the time wanderers step: each holds a value and a slope toward its next target, the targets are
//!   the points of a fractal noise table (1024 points, midpoint displacement, the Hurst exponent being the knob's
//!   tracking value) walked out one point per stretch (1 ms for the pitch, 0.1 s for the time);
//! - the wet read: the delay is (37.5 + 12.5 × time) ms, and the pitch sets a small depth (a few samples) in
//!   addition; the read is linear between the two samples around it;
//! - the output: the dry input at its level, the wet at its level, each spread over the two outputs by its two
//!   positions: out L = dryL × dry + (1 − dryR) × dry_R + wetL × wet + (1 − wetR) × wet_R, and out R the mirror of it.
//!
//! The tracking settings are read at the start of each run of the host (the original's `run`); the fractal tables are
//! rebuilt when the tracking knobs move, at the start of the run and at each stretch's end.
//!
//! Glide (a departure, the coordinator's rule for the LADSPA ports): the levels, the positions and the depth (which
//! the pitch knob sets) glide over each block from where they were to where they are (`knobs.ramp`), so that a turned
//! knob never steps a sample. The walks glide too: when a tracking knob moves, the original snaps the walk to its old
//! target (a step of up to 6 ms in the delay, or of the pitch); this port keeps the walk where it is and glides it to
//! the new table's first point over the stretch. Constant controls give the original's arithmetic exactly: the A/B
//! holds its controls constant, and the walks start at the table's first point, where both agree.
//!
//! Parameters (the TAP ports, their ranges and defaults): `time` (Time Tracking, 0 to 1, 0.5), `pitch` (Pitch Tracking,
//! 0 to 1, 0.5), `dryLevel` and `wetLevel` (dB, −90 to +20, 0; at −90 the side is off), `dryPosL` and `dryPosR` (0 to 1:
//! 0 and 1), `wetPosL` and `wetPosR` (0 to 1: 0 and 1). The stereo positions at their defaults are the plain stereo.
//!
//! Noise: the original draws its fractal from the C library's `rand()`, which is not seeded (the first numbers of a
//! process are a fixed sequence). The reference platform's `rand()` is the Park-Miller generator with RAND_MAX
//! 2147483647: this port uses exactly that, per instance, from seed 1, so its wander is the reference's wander (on a
//! platform whose `rand()` differs, the original's wander differs too, and the character is the same).
//!
//! Arithmetic: the original is built with the TAP CMake's `-ffast-math` (the reference library of the A/B is that build,
//! reproduced bit for bit from the source with its flags). Fast-math lets the compiler fuse a multiply and an add into
//! one rounding, and reorder the position arithmetic and the fractal's step; the port performs the same operations in
//! the same order (the fused ones with `mul_add`, the position as `buflen − 1 − 0.001 × sr × (12.5 d + 37.5) −
//! (1 − pm) × depth`, the table's scale as `2^−h` applied as `r ×`). Their effect is one rounding of the read position
//! (about 1e-4 of a sample), which is audible nowhere but shows against a 90 dB floor; with the same operations the
//! port agrees with the reference to about −135 dB.
//!
//! Not ported: the LADSPA add mode (`run_adding` and its gain), which the program never uses. Latency: none (the
//! original reports none). The mono channel: the two sides' knobs that set them apart stay at their defaults; the mean of
//! the two outputs does not depend on the positions, so the mono result is the dry and the wet, each at its level.
//!
//! Copyright (C) 2004 Tom Szilagyi (the TAP plugins, `tap_doubler.c`), GPL-2.0-or-later: the program's license.
//! Ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Value};

use crate::effect::{CellRamp, Effect, EffectProcessor, Knobs, cell_offset, no_ports};

pub const ID: &str = "doubler";

const TIME: usize = 0;
const PITCH: usize = 1;
const DRY_LEVEL: usize = 2;
const DRY_POS_L: usize = 3;
const DRY_POS_R: usize = 4;
const WET_LEVEL: usize = 5;
const WET_POS_L: usize = 6;
const WET_POS_R: usize = 7;
const KNOBS: usize = 8;

const KEYS: [&str; KNOBS] = ["time", "pitch", "dryLevel", "dryPosL", "dryPosR", "wetLevel", "wetPosL", "wetPosR"];

/// The ring of the TAP plugin at 192 kHz; scaled to the rate
const BUFLEN_192K: u64 = 11_520;
/// The fractal tables' length (points)
const NOISE_LEN: usize = 1024;
/// The C library's RAND_MAX on the reference platform, as a float (2^31 - 1 rounds to 2^31 in single precision)
const RAND_MAX: f32 = 2_147_483_647.0;
/// The original's 1 / 1000 with its sign, as the optimised code multiplies by it (the sample rate in ms)
const NEG_MS: f32 = -0.001;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.doubler.name",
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
        NodeSchema::new("plugin:doubler", 1)
            .param(ParamSpec::new(KEYS[TIME], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[PITCH], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[DRY_LEVEL], -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[DRY_POS_L], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[DRY_POS_R], 0.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[WET_LEVEL], -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[WET_POS_L], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[WET_POS_R], 0.0, 1.0, 1.0)),
    ]
}

/// C's LIMIT(v, l, u)
#[inline]
fn limit(v: f32, l: f32, u: f32) -> f32 {
    if v < l {
        l
    } else if v > u {
        u
    } else {
        v
    }
}

/// C's db2lin: 0 at or below −90 dB
#[inline]
fn db2lin(x: f32) -> f32 {
    if x > -90.0 { 10.0_f32.powf(x * 0.05) } else { 0.0 }
}

/// The C library's `rand()` on the reference platform: Park-Miller, seed 1 (an unseeded process starts there)
#[derive(Clone)]
struct Rand(u64);

impl Rand {
    fn next(&mut self) -> i32 {
        self.0 = self.0 * 16_807 % 2_147_483_647;
        self.0 as i32
    }
}

/// TAP's `fractal`: midpoint displacement over `v` (its length a power of two), with Hurst constant `h`
fn fractal(v: &mut [f32], h: f32, rng: &mut Rand) {
    let n = v.len();
    let mut l = n;
    let mut r = 1.0_f32;
    v[0] = 0.0;
    while l > 1 {
        let k = n / l;
        // the scale of the random step: 2 r / RAND_MAX, exact in single precision (a power of two)
        let scale = r * (2.0 / RAND_MAX);
        for c in 0..k {
            let base = c * l;
            let next = ((c + 1) * l) % n;
            let x = rng.next() as f32;
            let mean = (v[base] + v[next]) * 0.5;
            let value = scale.mul_add(x - RAND_MAX / 2.0, mean);
            v[base + l / 2] = limit(value, -1.0, 1.0);
        }
        l /= 2;
        // (the optimised original multiplies by 2 to the -h, as the reciprocal of 2 to the h)
        r *= (-h).exp2();
    }
}

/// A ring of samples read back at a delay (TAP's ring buffer: `push_buffer`, `read_buffer`)
#[derive(Clone)]
struct Ring {
    buf: Vec<f32>,
    pos: usize,
}

impl Ring {
    fn new(len: usize) -> Ring {
        Ring { buf: vec![0.0; len], pos: 0 }
    }

    /// Writes `x` at the position and returns the sample that was there (the oldest)
    #[inline]
    fn push(&mut self, x: f32) -> f32 {
        let out = self.buf[self.pos];
        self.buf[self.pos] = x;
        self.pos += 1;
        if self.pos >= self.buf.len() {
            self.pos = 0;
        }
        out
    }

    /// The sample `n` places after the oldest (`n` below the length); TAP's wrap of the index, as a modulo
    #[inline]
    fn read(&self, n: usize) -> f32 {
        self.buf[(n + self.pos) % self.buf.len()]
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }
}

/// One wandering value: the pitch or the delay. `value` is what is used now, `target` the point the walk is heading
/// to, `slope` the change per sample until then; a new target comes from the fractal table after `stretch` samples
#[derive(Clone)]
struct Wander {
    table: Ring,
    stretch: u64,
    n: u64,
    value: f32,
    target: f32,
    slope: f32,
}

impl Wander {
    fn new(stretch: u64) -> Wander {
        Wander { table: Ring::new(NOISE_LEN), stretch, n: stretch, value: 0.0, target: 0.0, slope: 0.0 }
    }

    /// A new tracking value: the table is redrawn and the walk glides from the value it is at to the new table's first
    /// point (the original snaps the value to its old target here, a step in the delay or the pitch; see the header)
    fn retarget(&mut self, h: f32, rng: &mut Rand) {
        fractal(&mut self.table.buf, h, rng);
        self.table.pos = 0;
        self.target = self.table.push(0.0);
        self.slope = (self.target - self.value) / self.stretch as f32;
        self.n = 0;
    }

    /// One sample of the walk
    #[inline]
    fn step(&mut self, h: f32, rng: &mut Rand) {
        if self.n < self.stretch {
            self.value += self.slope;
            self.n += 1;
        } else {
            self.value = self.target;
            let prev = self.target;
            if self.table.pos == 0 {
                fractal(&mut self.table.buf, h, rng);
            }
            self.target = self.table.push(0.0);
            self.slope = (self.target - prev) / self.stretch as f32;
            self.n = 0;
        }
    }

    fn clear(&mut self) {
        self.table.buf.fill(0.0);
        self.table.pos = 0;
        self.n = self.stretch;
        self.value = 0.0;
        self.target = 0.0;
        self.slope = 0.0;
    }
}

/// Everything the algorithm remembers between two samples (the rings, the walks, the generator, the last settings)
#[derive(Clone)]
struct Sound {
    ring_l: Ring,
    ring_r: Ring,
    pitch: Wander,
    time: Wander,
    rng: Rand,
    /// The tracking values the walks were last set for (TAP's `old_pitch` and `old_time`; −1 at the start)
    old_pitch: f32,
    old_time: f32,
}

impl Sound {
    fn new(rate: u32) -> Sound {
        let len = (BUFLEN_192K * u64::from(rate) / 192_000).max(2) as usize;
        Sound {
            ring_l: Ring::new(len),
            ring_r: Ring::new(len),
            pitch: Wander::new((u64::from(rate) / 1000).max(1)),
            time: Wander::new((u64::from(rate) / 10).max(1)),
            rng: Rand(1),
            old_pitch: -1.0,
            old_time: -1.0,
        }
    }

    /// The state of a fresh instance, in place (no allocation)
    fn clear(&mut self) {
        self.ring_l.clear();
        self.ring_r.clear();
        self.pitch.clear();
        self.time.clear();
        self.rng = Rand(1);
        self.old_pitch = -1.0;
        self.old_time = -1.0;
    }
}

/// The map of a knob's ramp (from the last piece's end to now) through a function of its value
fn ramped(knobs: &Knobs<KNOBS>, index: usize, f: impl Fn(f32) -> f32) -> CellRamp {
    knobs.cell_ramp(index).map(f)
}

/// The delay's depth in samples for a pitch knob value: a few samples, from 5 (at pitch 0) to 0.6 (at pitch 1), limited
/// to half the ring
fn depth_of(pitch: f32, rate: u32, ring_len: usize) -> f32 {
    let depth_f = (rate as f32 * (1.0 / 6000.0)) * (2.0 - limit(pitch, 0.0, 1.0) * 1.75);
    let half = (ring_len / 2) as f64;
    (f64::from(depth_f) * std::f64::consts::FRAC_1_PI).clamp(0.0, half) as f32
}

/// The settings of a block: the tracking values the walks are set for (taken at the block's start), and the ramps of
/// the rest over the block (each glides from where it was to where it is, so that no sample steps)
struct Settings {
    pitch_h: f32,
    time_h: f32,
    depth: CellRamp,
    dry: CellRamp,
    wet: CellRamp,
    dry_pos_l: CellRamp,
    dry_pos_r: CellRamp,
    wet_pos_l: CellRamp,
    wet_pos_r: CellRamp,
}

impl Settings {
    fn of(knobs: &Knobs<KNOBS>, rate: u32, ring_len: usize) -> Settings {
        let pitch_knob = limit(knobs.target(PITCH), 0.0, 1.0);
        Settings {
            pitch_h: pitch_knob + 0.75,
            time_h: limit(knobs.target(TIME), 0.0, 1.0) + 0.5,
            depth: ramped(knobs, PITCH, |p| depth_of(p, rate, ring_len)),
            dry: ramped(knobs, DRY_LEVEL, |x| db2lin(limit(x, -90.0, 20.0))),
            wet: ramped(knobs, WET_LEVEL, |x| db2lin(limit(x, -90.0, 20.0))),
            dry_pos_l: ramped(knobs, DRY_POS_L, |x| 1.0 - limit(x, 0.0, 1.0)),
            dry_pos_r: ramped(knobs, DRY_POS_R, |x| limit(x, 0.0, 1.0)),
            wet_pos_l: ramped(knobs, WET_POS_L, |x| 1.0 - limit(x, 0.0, 1.0)),
            wet_pos_r: ramped(knobs, WET_POS_R, |x| limit(x, 0.0, 1.0)),
        }
    }
}

struct Doubler {
    knobs: Knobs<KNOBS>,
    rate: u32,
    sound: Sound,
}

impl Doubler {
    fn new(knobs: Knobs<KNOBS>, rate: u32) -> Doubler {
        Doubler { knobs, rate, sound: Sound::new(rate) }
    }

    fn run(&mut self, frames: &mut [[f32; 2]]) {
        let ring_len = self.sound.ring_l.buf.len();
        let s = Settings::of(&self.knobs, self.rate, ring_len);
        let sr = self.rate as f32;
        let buflen = ring_len as f32;
        let off = cell_offset();
        let snd = &mut self.sound;

        // the tracking values changed: the walks glide to the new tables (TAP's run, at its start)
        if snd.old_pitch != s.pitch_h {
            snd.pitch.retarget(s.pitch_h, &mut snd.rng);
            snd.old_pitch = s.pitch_h;
        }
        if snd.old_time != s.time_h {
            snd.time.retarget(s.time_h, &mut snd.rng);
            snd.old_time = s.time_h;
        }

        for (f, frame) in frames.iter_mut().enumerate() {
            let (in_l, in_r) = (frame[0], frame[1]);
            snd.ring_l.push(in_l);
            snd.ring_r.push(in_r);
            snd.pitch.step(s.pitch_h, &mut snd.rng);
            snd.time.step(s.time_h, &mut snd.rng);

            let depth = s.depth.at(off + f);
            let delay = 12.5_f32.mul_add(snd.time.value, 37.5);
            let fpos = (snd.pitch.value - 1.0).mul_add(depth, (sr * NEG_MS).mul_add(delay, buflen - 1.0));
            let k_pos = fpos.floor();
            let rem = fpos - k_pos;
            let k = if k_pos > 0.0 { k_pos as usize } else { 0 };

            let (a_l, b_l) = (snd.ring_l.read(k), snd.ring_l.read(k + 1));
            let (a_r, b_r) = (snd.ring_r.read(k), snd.ring_r.read(k + 1));

            let dry = s.dry.at(off + f);
            let wet = s.wet.at(off + f);
            let dry_l = dry * in_l;
            let dry_r = dry * in_r;
            let wet_l = wet * ((1.0 - rem) * a_l + rem * b_l);
            let wet_r = wet * ((1.0 - rem) * a_r + rem * b_r);

            let (dpl, dpr) = (s.dry_pos_l.at(off + f), s.dry_pos_r.at(off + f));
            let (wpl, wpr) = (s.wet_pos_l.at(off + f), s.wet_pos_r.at(off + f));
            let out_l = dpl * dry_l + (1.0 - dpr) * dry_r + wpl * wet_l + (1.0 - wpr) * wet_r;
            let out_r = (1.0 - dpl) * dry_l + dpr * dry_r + (1.0 - wpl) * wet_l + wpr * wet_r;
            *frame = [out_l, out_r];
        }
    }
}

impl Effect for Doubler {
    /// The two sides' positions at rest: on a mono channel they stay at the stereo's plain values
    const MONO_REST: &'static [(usize, f32)] =
        &[(DRY_POS_L, 0.0), (DRY_POS_R, 1.0), (WET_POS_L, 0.0), (WET_POS_R, 1.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.run(frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.sound.clear();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.sound, &mut old.sound);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Doubler::new(knobs, rate)))
}
