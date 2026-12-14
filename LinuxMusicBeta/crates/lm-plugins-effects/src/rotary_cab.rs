//! Rotary Cabinet: a rotating-horn and rotating-drum speaker cabinet, the TAP Rotary Speaker (Tom Szilagyi, LADSPA set
//! `tap_rotspeak`), ported to the program's Rust and proven against the original (tests/rotary_cab.rs).
//!
//! Source: `legado/plugins/LadspaEffect/tap/tap-plugins/tap_rotspeak.c`, "Copyright (C) 2004 Tom Szilagyi", GPL-2.0-or-later
//! (with `tap_utils.h` and `tap_platform.h` of the same set). Ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! The unit (its rack face: a 60s organ rotating-horn cabinet, docs/rack-faces.md) splits the signal at 1 kHz, with a
//! +8 dB peak at the split as the original's: the high band goes to the horn, the low band to the drum (the rotor).
//! Each band is delayed by a ring of `buflen = ceil(0.3 * rate / pi)` samples, read at a position that swings with a
//! cosine (the Doppler of a source going round a circle), and the horn's and the drum's cosines also make the level
//! swing (the amplitude of the moving microphone's distance). The left and right sides hear the rotation half a turn
//! apart, which is the stereo of the cabinet. The horn/drum balance sets the mix of the two bands.
//!
//! Twist, the speed switch of a real cabinet: a Leslie runs two speeds, slow and fast, and its rotors do not change
//! at once: the horn and the drum are heavy and spin up or down over a second or more (inertia). Here the switch is
//! the parameter `fast`. Each rotor has its own slow and fast speed (Hz), and its speed moves toward the target of the
//! switch at a constant rate of change, which is the motor and the rotor's inertia: the horn at 4 Hz/s up and 2.5 Hz/s
//! down, the drum (heavier) at 1.6 Hz/s up and 1 Hz/s down. The speed is updated per piece of the engine's grid (32
//! frames, so the result does not depend on the host's block size), and the Doppler depth follows the speed as in the
//! original, so a rotor that slows also swings less far. Snapped at build: a unit built at a speed starts there.
//!
//! Corrections made to the original (said here and proven by the references of tests/data/rotarycab/ab/README, which
//! are the original rebuilt with its read centred, the same flags as the CMake build, and compared with this unit):
//! - the original reads each band's delay at `buflen - n` where `n = depth * (1 - cos)`: its delay swings between
//!   `buflen - 2 * depth` and `buflen`, centred on `buflen - depth`, a delay that changes with the speed. The original
//!   reports a latency of `buflen / 2` whatever the speed, which is the true delay only at the largest depth. Here the
//!   read is centred on the reported latency: `n = buflen / 2 - depth * cos`, so the delay is `buflen / 2` plus or minus
//!   the depth, and the latency reported is the delay the signal comes out at. The depth is limited (as the original)
//!   to half the ring, so the delay never goes below 0.
//! The rest is the original's arithmetic: the split and its coefficients, the depth law of the speed, the cosine table
//! (1024 entries, one turn), the phases of the horn and the drum and the stereo half turn, the mic distance's level, the
//! balance. The original is compiled with `-ffast-math`, which fuses multiply-adds and takes the rate over 200 before the
//! level (`a * (rate / 200)`, one float ulp of the Doppler depth against `(a * rate) / 200`): the port keeps the order of
//! the compiled code, and runs in single precision where the C does (the crossover's sine and cosine are stored as
//! floats, as the `bq_t` of the original).
//!
//! Defaults. The original's own defaults are silent (speed 0 Hz: the rotors stand still and the sound is a plain delay
//! with a fixed level, a stereo offset and no rotation), so the unit rests at a slow speed (horn 0.8 Hz, drum 0.7 Hz),
//! fast at 6.7 Hz (horn) and 5.9 Hz (drum), the mic distance at the original's 25 % and the balance at its middle.
//!
//! Latency: `buflen / 2` samples (2292 at 48 kHz), the delay the signal comes out at. The crossover's own group delay
//! (a few samples, the two bands' are not the same) is not counted, as the original does not count it.
//!
//! State, version 1: parameters `hornSlow`, `hornFast`, `rotorSlow`, `rotorFast` (0 to 30 Hz; 0.8, 6.7, 0.7, 5.9),
//! `micDistance` (0 to 100 %, 25), `hornBalance` (0 to 1, 0.5: 0 is the drum only, 1 the horn only), `fast` (0 or 1,
//! stepped: the speed switch, 0). The live frame: the horn's and the drum's speed now, in Hz, two little-endian `f32`.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, cell_frames, cell_offset, ends_cell, no_ports, put_f32s};

pub const ID: &str = "rotarycab";

// The parameters, in the schema's order
const HORN_SLOW: usize = 0;
const HORN_FAST: usize = 1;
const ROTOR_SLOW: usize = 2;
const ROTOR_FAST: usize = 3;
const MIC: usize = 4;
const BALANCE: usize = 5;
const FAST: usize = 6;

const KEYS: [&str; 7] = ["hornSlow", "hornFast", "rotorSlow", "rotorFast", "micDistance", "hornBalance", "fast"];

/// TAP's limits: the rotors' speed (Hz), the mic distance (%)
const PM_FREQ: f32 = 30.0;
const MIC_MAX: f32 = 100.0;
/// TAP's constants: the crossover, the speed of sound and the Doppler's pitch coefficient
const SPLIT_FREQ: f32 = 1000.0;
const SPLIT_BW: f32 = 1.0;
const C_AIR: f32 = 340.0;
const FREQ_PITCH: f32 = 1.6;
/// The cosine table: one turn of the rotor in 1024 entries
const COS_TABLE_SIZE: usize = 1024;
const TURN: f32 = COS_TABLE_SIZE as f32;
/// The engine's grid: the pieces the speeds and the phases are updated on (32 frames, as the renderer of the references)
const GRID: usize = 32;

/// The speed's inertia, in Hz per second: the horn spins up in about 1.5 s from slow to fast and slows in about 2.4 s;
/// the heavier drum takes about 3 s up and 5 s down
const HORN_UP: f32 = 4.0;
const HORN_DOWN: f32 = 2.5;
const ROTOR_UP: f32 = 1.6;
const ROTOR_DOWN: f32 = 1.0;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.rotarycab.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:rotarycab", 1)
            .param(ParamSpec::new("hornSlow", 0.0, PM_FREQ as f64, 0.8).unit("Hz"))
            .param(ParamSpec::new("hornFast", 0.0, PM_FREQ as f64, 6.7).unit("Hz"))
            .param(ParamSpec::new("rotorSlow", 0.0, PM_FREQ as f64, 0.7).unit("Hz"))
            .param(ParamSpec::new("rotorFast", 0.0, PM_FREQ as f64, 5.9).unit("Hz"))
            .param(ParamSpec::new("micDistance", 0.0, MIC_MAX as f64, 25.0).unit("%"))
            .param(ParamSpec::new("hornBalance", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("fast", 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// LADSPA's `LIMIT`, on floats (below `lo` gives `lo`, above `hi` gives `hi`)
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

/// The ring length in samples: `ceil(0.3 * rate / pi)` in the original's arithmetic (2292 * 2 = 4584 at 48 kHz)
fn ring_len(rate: u32) -> usize {
    (f64::from(0.3f32 * rate as f32) / std::f64::consts::PI).ceil() as usize
}

/// The cosine table: `cos(i * pi / 512)`, computed as the C does (a double argument, a float cosine)
fn cos_table() -> Vec<f32> {
    (0..COS_TABLE_SIZE).map(|i| ((i as f64 * std::f64::consts::PI / 512.0) as f32).cos()).collect()
}

/// TAP's `push_buffer`: the sample falling out of a ring, and the new one going in
#[inline]
fn push(ring: &mut [f32], pos: &mut usize, x: f32) -> f32 {
    let out = ring[*pos];
    ring[*pos] = x;
    *pos += 1;
    if *pos >= ring.len() {
        *pos = 0;
    }
    out
}

/// TAP's `read_buffer`: `n` past the position (0 is the oldest sample), wrapped into the ring
#[inline]
fn read(ring: &[f32], pos: usize, n: usize) -> f32 {
    let buflen = ring.len();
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

/// TAP's `wrap` of a phase: while it is a turn or more, a turn less
#[inline]
fn wrap(mut p: f32) -> f32 {
    while p >= TURN {
        p -= TURN;
    }
    p
}

/// The depth of a rotor's Doppler in samples, from its speed: the original's law, with the double-precision division and
/// the clip to half the ring (the centred read's half swing, so the delay never goes below 0). At speed 0 the depth is
/// the clip
fn depth(freq: f32, rate: f32, buflen: usize) -> f32 {
    let a: f32 = 1.0 / (1.0 + FREQ_PITCH * freq / C_AIR);
    // the original is built with -ffast-math, which takes the rate over 200 first: a * (rate / 200)
    let b: f32 = a * (rate / 200.0);
    let c = f64::from(b) / std::f64::consts::PI / f64::from(freq);
    let half = (buflen / 2) as f64;
    let clamped = if c < 0.0 {
        0.0
    } else if c > half {
        half
    } else {
        c
    };
    clamped as f32
}

/// One RBJ-style biquad, as TAP's `biquad`: coefficients and the memories, with the flush of a denormal to zero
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
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let mut y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 + self.a1 * self.y1 + self.a2 * self.y2;
        if y.to_bits() & 0x7f80_0000 == 0 {
            y = 0.0;
        }
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    /// TAP's `eq_set_params`: a peaking filter of `gain` dB at `fc`, of `bw` octaves
    fn peak(fc: f32, gain: f32, bw: f32, fs: f32) -> Self {
        let w: f32 = (2.0 * std::f64::consts::PI * f64::from(limit(fc, 1.0, fs / 2.0)) / f64::from(fs)) as f32;
        let cw = w.cos();
        let sw = w.sin();
        let j: f32 = 10f64.powf(f64::from(gain * 0.025)) as f32;
        let g = sw * (0.346_573_59_f32 * limit(bw, 0.0001, 4.0) * w / sw).sinh();
        let a0r = 1.0 / (1.0 + (g / j));
        let b1 = (-2.0 * cw) * a0r;
        Self {
            b0: (1.0 + (g * j)) * a0r,
            b1,
            b2: (1.0 - (g * j)) * a0r,
            a1: -b1,
            a2: ((g / j) - 1.0) * a0r,
            ..Self::default()
        }
    }

    /// The angle, the RBJ prototype's shared part: `omega` and the bandwidth's `alpha`, in double as TAP's
    /// `lp_set_params` and `hp_set_params` compute them
    fn omega_alpha(fc: f32, bw: f32, fs: f32) -> (f32, f64, f32) {
        let omega: f32 = (2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs)) as f32;
        // sin and cos are stored in the original's `bq_t` (float) before they are used
        let sn = f64::from(f64::from(omega).sin() as f32);
        let cs = f64::from(f64::from(omega).cos() as f32);
        let alpha: f32 = (sn * ((std::f64::consts::LN_2 / 2.0) * f64::from(bw) * f64::from(omega) / sn).sinh()) as f32;
        (omega, cs, alpha)
    }

    /// TAP's `lp_set_params`: a low-pass of `fc`, of `bw` octaves
    fn low(fc: f32, bw: f32, fs: f32) -> Self {
        let (_, cs, alpha) = Self::omega_alpha(fc, bw, fs);
        let a0r: f32 = (1.0 / (1.0 + f64::from(alpha))) as f32;
        let a0 = f64::from(a0r);
        let b0 = (a0 * (1.0 - cs) * 0.5) as f32;
        Self {
            b0,
            b1: (a0 * (1.0 - cs)) as f32,
            b2: b0,
            a1: (a0 * (2.0 * cs)) as f32,
            a2: (a0 * (f64::from(alpha) - 1.0)) as f32,
            ..Self::default()
        }
    }

    /// TAP's `hp_set_params`: a high-pass of `fc`, of `bw` octaves
    fn high(fc: f32, bw: f32, fs: f32) -> Self {
        let (_, cs, alpha) = Self::omega_alpha(fc, bw, fs);
        let a0r: f32 = (1.0 / (1.0 + f64::from(alpha))) as f32;
        let a0 = f64::from(a0r);
        let b0 = (a0 * (1.0 + cs) * 0.5) as f32;
        Self {
            b0,
            b1: (a0 * -(1.0 + cs)) as f32,
            b2: b0,
            a1: (a0 * (2.0 * cs)) as f32,
            a2: (a0 * (f64::from(alpha) - 1.0)) as f32,
            ..Self::default()
        }
    }
}

/// One channel's band filters and rings: the split's peak, the low-pass (drum) and the high-pass (horn), each band in its
/// own ring of `buflen` samples
#[derive(Clone)]
struct Side {
    eq: Biquad,
    lo: Biquad,
    hi: Biquad,
    ring_h: Vec<f32>,
    pos_h: usize,
    ring_b: Vec<f32>,
    pos_b: usize,
}

/// The engine: both sides, the phases of the horn and the drum (the right side is half a turn behind the left), and the
/// speeds the rotors have reached
#[derive(Clone)]
struct Engine {
    sides: [Side; 2],
    phase_h: f32,
    phase_b: f32,
    horn: f32,
    drum: f32,
}

impl Engine {
    fn new(buflen: usize, rate: f32, horn: f32, drum: f32) -> Self {
        let side = || Side {
            eq: Biquad::peak(SPLIT_FREQ, 8.0, SPLIT_BW, rate),
            lo: Biquad::low(SPLIT_FREQ, SPLIT_BW, rate),
            hi: Biquad::high(SPLIT_FREQ, SPLIT_BW, rate),
            ring_h: vec![0.0; buflen],
            pos_h: 0,
            ring_b: vec![0.0; buflen],
            pos_b: 0,
        };
        Self { sides: [side(), side()], phase_h: 0.0, phase_b: 0.0, horn, drum }
    }

    /// The memories of the filters and the rings, and the phases: as TAP's `activate`
    fn reset(&mut self) {
        for s in &mut self.sides {
            for b in [&mut s.eq, &mut s.lo, &mut s.hi] {
                b.x1 = 0.0;
                b.x2 = 0.0;
                b.y1 = 0.0;
                b.y2 = 0.0;
            }
            s.ring_h.fill(0.0);
            s.ring_b.fill(0.0);
            s.pos_h = 0;
            s.pos_b = 0;
        }
        self.phase_h = 0.0;
        self.phase_b = 0.0;
    }
}

/// The speed's inertia: a rotor moves toward its target at its rate, up or down, and stops on the target
fn ramp(speed: &mut f32, target: f32, up: f32, down: f32, dt: f32) {
    let delta = target - *speed;
    let step = (if delta > 0.0 { up } else { down }) * dt;
    if delta.abs() <= step {
        *speed = target;
    } else {
        *speed += step.copysign(delta);
    }
}

/// The cosine table at a phase, the index clamped to its last entry
#[inline]
fn cos_at(cos: &[f32], phase: f32) -> f32 {
    cos[(phase as usize).min(COS_TABLE_SIZE - 1)]
}

struct RotaryCab {
    knobs: Knobs<7>,
    rate: u32,
    buflen: usize,
    cos: Vec<f32>,
    engine: Engine,
}

impl RotaryCab {
    fn new(knobs: Knobs<7>, rate: u32) -> Self {
        let buflen = ring_len(rate);
        let (horn, drum) = Self::targets(&knobs);
        let engine = Engine::new(buflen, rate as f32, horn, drum);
        Self { knobs, rate, buflen, cos: cos_table(), engine }
    }

    /// The speeds the switch asks for: the horn's and the drum's, slow or fast, in Hz
    fn targets(knobs: &Knobs<7>) -> (f32, f32) {
        if knobs.on(FAST) {
            (limit(knobs.get(HORN_FAST), 0.0, PM_FREQ), limit(knobs.get(ROTOR_FAST), 0.0, PM_FREQ))
        } else {
            (limit(knobs.get(HORN_SLOW), 0.0, PM_FREQ), limit(knobs.get(ROTOR_SLOW), 0.0, PM_FREQ))
        }
    }

    /// One piece of the engine's grid (at most [`GRID`] frames), in place
    fn run_piece(&mut self, frames: &mut [[f32; 2]], first: usize, total: usize) {
        let n = frames.len();
        let rate_f = self.rate as f32;
        // the mic distance and the balance glide over the block (a level, as the other effects' levels)
        let (mic_ramp, bal_ramp) = (self.knobs.ramp(MIC), self.knobs.ramp(BALANCE));
        let cos = &self.cos;
        let e = &mut self.engine;
        let freq_h = e.horn;
        let freq_b = e.drum;
        let pmdepth_h = depth(freq_h, rate_f, self.buflen);
        let pmdepth_b = depth(freq_b, rate_f, self.buflen);
        let base = (self.buflen / 2) as f32;
        // (the phases count from the cell's start: the host's blocks end where they like)
        let offset = cell_offset();

        for (k, frame) in frames.iter_mut().enumerate() {
            let t = first + k;
            let mic = limit(mic_ramp.at(t, total), 0.0, MIC_MAX);
            let hrbal = limit(bal_ramp.at(t, total), 0.0, 1.0);
            let k = (offset + k) as f32;
            let mut x = [frame[0], frame[1]];
            let mut lo = [0.0f32; 2];
            let mut hi = [0.0f32; 2];
            for c in 0..2 {
                let s = &mut e.sides[c];
                let eq = s.eq.run(x[c]);
                lo[c] = s.lo.run(eq);
                hi[c] = s.hi.run(eq);
                x[c] = eq;
            }

            // the phases: the horn's and the drum's, the right side half a turn behind the left
            let phase_h_l = wrap(TURN * freq_h * k / rate_f + e.phase_h);
            let phase_b_l = wrap(TURN * freq_b * k / rate_f + e.phase_b);
            let phase_h = [phase_h_l, wrap(phase_h_l + 512.0)];
            let phase_b = [phase_b_l, wrap(phase_b_l + 512.0)];
            let phase_pm_h = [wrap(phase_h[0] + 256.0), wrap(phase_h[1] + 256.0)];
            let phase_pm_b = [wrap(phase_b[0] + 256.0), wrap(phase_b[1] + 256.0)];

            let mut out = [0.0f32; 2];
            for c in 0..2 {
                let s = &mut e.sides[c];
                push(&mut s.ring_h, &mut s.pos_h, hi[c]);
                push(&mut s.ring_b, &mut s.pos_b, lo[c]);

                // the centred read: the delay swings about the latency (the half ring), by the depth and the cosine
                let fpos_h = (-pmdepth_h).mul_add(cos_at(cos, phase_pm_h[c]), base);
                let n_h = fpos_h.floor();
                let rem_h = fpos_h - n_h;
                let sa_h = read(&s.ring_h, s.pos_h, buffer_offset(n_h));
                let sb_h = read(&s.ring_h, s.pos_h, buffer_offset(n_h) + 1);
                let pm_h = (1.0 - rem_h) * sa_h + rem_h * sb_h;

                let fpos_b = (-pmdepth_b).mul_add(cos_at(cos, phase_pm_b[c]), base);
                let n_b = fpos_b.floor();
                let rem_b = fpos_b - n_b;
                let sa_b = read(&s.ring_b, s.pos_b, buffer_offset(n_b));
                let sb_b = read(&s.ring_b, s.pos_b, buffer_offset(n_b) + 1);
                let pm_b = (1.0 - rem_b) * sa_b + rem_b * sb_b;

                // the mic distance's level swing of each rotor
                let depth_mic = 0.5 * mic / 100.0;
                let amp_h = depth_mic.mul_add(cos_at(cos, phase_h[c]), 1.0);
                let amp_b = depth_mic.mul_add(cos_at(cos, phase_b[c]), 1.0);
                out[c] = hrbal * pm_h * amp_h + (1.0 - hrbal) * pm_b * amp_b;
            }
            frame[0] = out[0];
            frame[1] = out[1];
        }

        // the phases go on by the cell's length, when the cell is done
        if ends_cell() {
            let count = cell_frames(n) as f32;
            e.phase_h = wrap(e.phase_h + TURN * freq_h * count / rate_f);
            e.phase_b = wrap(e.phase_b + TURN * freq_b * count / rate_f);
        }
    }
}

impl Effect for RotaryCab {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let total = frames.len();
        for (i, piece) in frames.chunks_mut(GRID).enumerate() {
            self.run_piece(piece, i * GRID, total);
            // the speeds move toward the switch's targets over the cell's length (when the cell is done)
            if ends_cell() {
                let (horn_target, drum_target) = Self::targets(&self.knobs);
                let dt = cell_frames(piece.len()) as f32 / self.rate as f32;
                let e = &mut self.engine;
                ramp(&mut e.horn, horn_target, HORN_UP, HORN_DOWN, dt);
                ramp(&mut e.drum, drum_target, ROTOR_UP, ROTOR_DOWN, dt);
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        (self.buflen / 2) as u32
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.engine.horn, self.engine.drum]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(RotaryCab::new(knobs, rate)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The unit's knobs at the defaults, the speed switch as given
    fn unit(fast: f32) -> RotaryCab {
        RotaryCab::new(Knobs::from_values([0.8, 6.7, 0.7, 5.9, 25.0, 0.5, fast]), 48_000)
    }

    /// Runs `seconds` of silence through the unit, in blocks of 256 frames
    fn run(r: &mut RotaryCab, seconds: f32) {
        let frames = (seconds * 48_000.0) as usize;
        let mut block = [[0.0f32; 2]; 256];
        for _ in 0..frames / 256 {
            r.process(&mut block);
        }
    }

    #[test]
    fn a_unit_built_at_a_speed_starts_there() {
        let slow = unit(0.0);
        assert_eq!((slow.engine.horn, slow.engine.drum), (0.8, 0.7));
        let fast = unit(1.0);
        assert_eq!((fast.engine.horn, fast.engine.drum), (6.7, 5.9));
    }

    #[test]
    fn the_switch_spins_the_horn_up_fast_and_the_drum_slowly_and_back() {
        let mut r = unit(0.0);
        r.set_param(FAST, 1.0);
        run(&mut r, 1.0);
        // the horn at 4 Hz/s: 0.8 + 4 after a second; the drum at 1.6 Hz/s: 0.7 + 1.6
        assert!((r.engine.horn - 4.8).abs() < 0.02, "horn after 1 s: {}", r.engine.horn);
        assert!((r.engine.drum - 2.3).abs() < 0.02, "drum after 1 s: {}", r.engine.drum);
        run(&mut r, 3.0);
        assert_eq!((r.engine.horn, r.engine.drum), (6.7, 5.9), "both reach the fast speeds and stop there");

        // back to slow: the horn coasts down at 2.5 Hz/s, the drum at 1 Hz/s
        r.set_param(FAST, 0.0);
        run(&mut r, 1.0);
        assert!((r.engine.horn - 4.2).abs() < 0.02, "horn after 1 s down: {}", r.engine.horn);
        assert!((r.engine.drum - 4.9).abs() < 0.02, "drum after 1 s down: {}", r.engine.drum);
        run(&mut r, 6.0);
        assert_eq!((r.engine.horn, r.engine.drum), (0.8, 0.7));
    }

    #[test]
    fn the_ramp_never_overshoots_its_target() {
        let mut speed = 0.0f32;
        for _ in 0..100_000 {
            ramp(&mut speed, 3.0, 4.0, 2.5, 32.0 / 48_000.0);
            assert!(speed <= 3.0 + 1e-6);
        }
        assert_eq!(speed, 3.0);
    }
}
