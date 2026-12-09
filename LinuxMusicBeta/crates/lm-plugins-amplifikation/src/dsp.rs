//! The amp of Amplifikation Lite as measured (the legacy `AmpLiteDsp`, ported): mono, at 48 kHz.
//!
//! input gain -> the gain knob's filter -> the input highpass and shaping -> stage 1 (oversampled table) -> drive ->
//! tone stack -> coupling and Miller filters -> the FIR between the stages -> stage 2 (oversampled table and the
//! output transformer's flux) -> the power amp's response (a 4096-tap FIR, partitioned) -> presence -> volume ->
//! the built-in cabinet (256 taps directly, the rest partitioned, so without latency of its own).
//!
//! What differs from the legacy, all of it only where a knob moves (a steady knob gives the legacy's samples, to the
//! float's last bits: `tests/ab.rs`): the input and volume gains glide over 5 ms; the tone knobs glide over 100 ms,
//! the tone stack's coefficients recomputed every 8 samples on the way, and its section is in direct form I (the
//! legacy's was transposed, whose memory is a sum of terms far larger than the signal). The legacy stepped all of
//! them at the block's start; a jump of the tone stack made it ring at +60 dB.
//!
//! Made off the audio thread; [`AmpLiteDsp::process`] and [`AmpLiteDsp::set`] neither allocate nor lock.

use lm_plugins_ampandir::convolver::{BLOCK, Convolver};

use crate::data::{
    CABINET_HEAD, GAIN_STEPS, MID_LATENCY, MODEL_RATE, Mode, NL_LUT_SIZE, NL_LUT_U_0, NL_LUT_W, OVERSAMPLE,
    POST_LATENCY, PRESENCE_STEPS, TABLES, Tables, tone_stack_analog,
};

/// The bilinear transform's constant (no prewarping, as the original)
const K: f64 = 2.0 * MODEL_RATE;
/// The smoothing of the input and volume gains, seconds
const SMOOTHING: f64 = 0.005;
/// The tone stack's knobs glide over this long (seconds), updated every `TONE_STEP` samples: its slow low-frequency
/// poles ring a long time after a coefficient jump, so a knob that jumps (automation, a MIDI controller) would be
/// heard as a burst (the legacy moved the knobs at the block's start, a jump)
const TONE_SMOOTHING: f64 = 0.1;
const TONE_STEP: usize = 8;

/// A biquad, transposed direct form II, in double
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }
}

impl Biquad {
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// New coefficients, the memory kept
    fn keep(&mut self, next: Biquad) {
        let (z1, z2) = (self.z1, self.z2);
        *self = next;
        self.z1 = z1;
        self.z2 = z2;
    }
}

/// The tone stack's 3rd-order section (the bilinear transform of the analog circuit), in direct form I: its memory
/// is the signal's own last samples, so a knob moved while it rings only changes the filter from there on. (The
/// legacy used the transposed form, whose memory is a sum of terms a thousand times larger than the signal: moving
/// a knob rewrote it and the section rang at +60 dB.)
#[derive(Clone, Copy, Debug)]
struct Cubic {
    b: [f64; 4],
    a: [f64; 4],
    /// The last three inputs and outputs, newest first
    x: [f64; 3],
    y: [f64; 3],
}

impl Default for Cubic {
    fn default() -> Self {
        Self { b: [1.0, 0.0, 0.0, 0.0], a: [1.0, 0.0, 0.0, 0.0], x: [0.0; 3], y: [0.0; 3] }
    }
}

impl Cubic {
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] + self.b[3] * self.x[2]
            - self.a[1] * self.y[0]
            - self.a[2] * self.y[1]
            - self.a[3] * self.y[2];
        self.x = [x, self.x[0], self.x[1]];
        self.y = [y, self.y[0], self.y[1]];
        y
    }

    fn reset(&mut self) {
        self.x = [0.0; 3];
        self.y = [0.0; 3];
    }
}

/// H(s) = (n1 s + n0) / (d1 s + d0), a first-order section
fn first_order(n1: f64, n0: f64, d1: f64, d0: f64) -> Biquad {
    let norm = d1 * K + d0;
    Biquad { b0: (n1 * K + n0) / norm, b1: (n0 - n1 * K) / norm, a1: (d0 - d1 * K) / norm, ..Biquad::default() }
}

fn highpass(hz: f64) -> Biquad {
    first_order(1.0, 0.0, 1.0, 2.0 * std::f64::consts::PI * hz)
}

fn lowpass(hz: f64) -> Biquad {
    first_order(0.0, 1.0, 1.0 / (2.0 * std::f64::consts::PI * hz), 1.0)
}

/// (1 + s/zero) / (1 + s/pole)
fn shelf(zero_hz: f64, pole_hz: f64) -> Biquad {
    let tau = 2.0 * std::f64::consts::PI;
    first_order(1.0 / (tau * zero_hz), 1.0, 1.0 / (tau * pole_hz), 1.0)
}

/// Polynomial (in z^-1) product
fn poly_mul(p: &[f64], q: &[f64], out: &mut [f64]) {
    for o in out.iter_mut().take(p.len() + q.len() - 1) {
        *o = 0.0;
    }
    for (i, a) in p.iter().enumerate() {
        for (j, b) in q.iter().enumerate() {
            out[i + j] += a * b;
        }
    }
}

/// The 3rd-order analog section b(s)/a(s) through the bilinear transform
fn bilinear3(b: &[f64; 4], a: &[f64; 4], c: &mut Cubic) {
    // s^k (1+q)^3 -> K^k (1-q)^k (1+q)^(3-k), q = z^-1
    let mut basis = [[0.0f64; 4]; 4];
    let minus = [1.0, -1.0];
    let plus = [1.0, 1.0];
    for (k, row) in basis.iter_mut().enumerate() {
        let mut acc = [1.0, 0.0, 0.0, 0.0];
        let mut n = 1;
        #[allow(clippy::explicit_counter_loop)]
        for i in 0..3 {
            let mut next = [0.0; 4];
            poly_mul(&acc[..n], if i < k { &minus } else { &plus }, &mut next);
            n += 1;
            acc[..n].copy_from_slice(&next[..n]);
        }
        let scale = K.powi(k as i32);
        for j in 0..4 {
            row[j] = acc[j] * scale;
        }
    }
    let mut big_b = [0.0; 4];
    let mut big_a = [0.0; 4];
    for k in 0..4 {
        for j in 0..4 {
            big_b[j] += b[k] * basis[k][j];
            big_a[j] += a[k] * basis[k][j];
        }
    }
    for j in 0..4 {
        c.b[j] = big_b[j] / big_a[0];
        c.a[j] = big_a[j] / big_a[0];
    }
}

/// The stage's curve: its table, linearly interpolated, held beyond its range (uniform in asinh(u / U0))
#[inline]
fn shape(table: &[f32], u: f64) -> f64 {
    let x = ((u / NL_LUT_U_0).asinh() + NL_LUT_W) / (2.0 * NL_LUT_W) * (NL_LUT_SIZE - 1) as f64;
    if x <= 0.0 {
        return f64::from(table[0]);
    }
    if x >= (NL_LUT_SIZE - 1) as f64 {
        return f64::from(table[NL_LUT_SIZE - 1]);
    }
    let i = x as usize;
    let frac = x - i as f64;
    f64::from(table[i]) + f64::from(table[i + 1] - table[i]) * frac
}

/// Polyphase oversampler: up, then down, by the same prototype
#[derive(Clone, Debug)]
struct Oversampler {
    up_history: Vec<f64>,
    down_history: Vec<f64>,
}

impl Oversampler {
    fn new(taps: usize) -> Self {
        Self { up_history: vec![0.0; 2 * (taps / OVERSAMPLE)], down_history: vec![0.0; 2 * taps] }
    }

    /// One input sample to `OVERSAMPLE` samples
    #[inline]
    fn up(&mut self, fir: &[f64], x: f64, out: &mut [f64; OVERSAMPLE]) {
        let n = fir.len() / OVERSAMPLE;
        self.up_history.copy_within(0..n - 1, 1);
        self.up_history[0] = x;
        for (phase, o) in out.iter_mut().enumerate() {
            let mut acc = 0.0;
            for j in 0..n {
                acc += fir[j * OVERSAMPLE + phase] * self.up_history[j];
            }
            *o = acc;
        }
    }

    /// `OVERSAMPLE` samples to one
    #[inline]
    fn down(&mut self, fir: &[f64], input: &[f64; OVERSAMPLE]) -> f64 {
        let taps = fir.len();
        self.down_history.copy_within(0..taps - OVERSAMPLE, OVERSAMPLE);
        for (i, v) in input.iter().enumerate() {
            self.down_history[OVERSAMPLE - 1 - i] = *v;
        }
        let mut acc = 0.0;
        for (c, h) in fir.iter().zip(&self.down_history) {
            acc += c * h;
        }
        acc / OVERSAMPLE as f64
    }

    fn reset(&mut self) {
        self.up_history.fill(0.0);
        self.down_history.fill(0.0);
    }
}

/// The knobs, 0..1 (the legacy `AmpLiteDsp::Settings`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// 0 clean, 1 rhythm, 2 lead
    pub channel: usize,
    pub input: f32,
    pub gain: f32,
    pub bass: f32,
    pub middle: f32,
    pub treble: f32,
    pub presence: f32,
    pub volume: f32,
    /// The built-in cabinet (INT)
    pub internal_cabinet: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            channel: 0,
            input: 0.2,
            gain: 0.5,
            bass: 0.5,
            middle: 0.5,
            treble: 0.5,
            presence: 0.5,
            volume: 0.5,
            internal_cabinet: true,
        }
    }
}

/// A gain that moves to its target over [`SMOOTHING`], per sample, and settles exactly on it
#[derive(Clone, Copy, Debug)]
struct Gain {
    target: f64,
    now: f64,
}

impl Gain {
    #[inline]
    fn next(&mut self, coefficient: f64) -> f64 {
        let d = self.target - self.now;
        self.now =
            if d.abs() <= 1.0e-6 * self.target.abs().max(1.0e-3) { self.target } else { self.now + d * coefficient };
        self.now
    }
}

/// Scratch for the cabinet's tail and the most frames a piece may hold at once
const TAIL: usize = 8192;

/// The measured model (see `data`)
#[derive(Debug)]
pub struct AmpLiteDsp {
    tables: &'static Tables,
    fir: Vec<f64>,
    settings: Settings,
    mode: usize,

    k1: f64,
    mid: f64,
    flux_alpha: f64,
    flux_saturation: f64,
    flux_amount: f64,
    flux: f64,
    stage0: bool,
    stage0_drive: f64,
    a_hp: Biquad,
    a_lp: Biquad,

    gain_filter: Biquad,
    pre_hp: Biquad,
    pre_shelf: Biquad,
    pre_lp: Biquad,
    tone_stack: Cubic,
    /// The tone knobs (treble, middle, bass) the tone stack is heading to, and where it is now
    tone_target: [f64; 3],
    tone_now: [f64; 3],
    tone_tick: usize,
    e_hp: Biquad,
    e_lp: Biquad,
    presence: Biquad,
    input_gain: Gain,
    volume_gain: Gain,
    tone_coefficient: f64,
    started: bool,
    coefficient: f64,

    os0: Oversampler,
    os1: Oversampler,
    os2: Oversampler,
    mid_history: [f64; 512],
    mid_pos: usize,

    post: [Convolver; 3],
    cabinet_tail: Convolver,
    cabinet_history: Vec<f32>,
    cabinet_pos: usize,
    tail: Vec<f32>,
}

impl AmpLiteDsp {
    /// The model at rest, with `settings` (built off the audio thread)
    pub fn new(settings: Settings) -> Self {
        let tables = &*TABLES;
        let taps = tables.oversample_fir.len();
        let mut dsp = Self {
            tables,
            fir: tables.oversample_fir.iter().map(|&c| f64::from(c)).collect(),
            settings,
            mode: usize::MAX,
            k1: 1.0,
            mid: 1.0,
            flux_alpha: 0.0,
            flux_saturation: 1.0,
            flux_amount: 0.0,
            flux: 0.0,
            stage0: false,
            stage0_drive: 1.0,
            a_hp: Biquad::default(),
            a_lp: Biquad::default(),
            gain_filter: Biquad::default(),
            pre_hp: Biquad::default(),
            pre_shelf: Biquad::default(),
            pre_lp: Biquad::default(),
            tone_stack: Cubic::default(),
            tone_target: [0.5; 3],
            tone_now: [0.5; 3],
            tone_tick: 0,
            e_hp: Biquad::default(),
            e_lp: Biquad::default(),
            presence: Biquad::default(),
            input_gain: Gain { target: 1.0, now: 1.0 },
            volume_gain: Gain { target: 1.0, now: 1.0 },
            coefficient: 1.0 - (-1.0 / (SMOOTHING * MODEL_RATE)).exp(),
            tone_coefficient: 1.0 - (-(TONE_STEP as f64) / (TONE_SMOOTHING * MODEL_RATE)).exp(),
            started: false,
            os0: Oversampler::new(taps),
            os1: Oversampler::new(taps),
            os2: Oversampler::new(taps),
            mid_history: [0.0; 512],
            mid_pos: 0,
            post: [0, 1, 2].map(|m| Convolver::new(&tables.modes[m].post_fir)),
            cabinet_tail: Convolver::new(&tables.cabinet_ir[CABINET_HEAD..]),
            cabinet_history: vec![0.0; 2 * CABINET_HEAD],
            cabinet_pos: 0,
            tail: vec![0.0; TAIL],
        };
        dsp.set(&settings);
        dsp.started = true;
        // (the gains start where the knobs are: nothing to glide from)
        dsp.input_gain.now = dsp.input_gain.target;
        dsp.volume_gain.now = dsp.volume_gain.target;
        dsp
    }

    /// The knobs now (the model's own cabinet is the settings' `internal_cabinet`)
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn mode_data(&self) -> &'static Mode {
        &self.tables.modes[self.mode]
    }

    fn set_mode(&mut self, channel: usize) {
        self.mode = channel.min(2);
        let data = self.mode_data();
        self.k1 = data.k1;
        self.mid = data.mid;
        // the output transformer: the flux (a leaky integral of stage 2's input) saturating, at the oversampled rate
        self.flux_alpha =
            1.0 - (-2.0 * std::f64::consts::PI * data.transformer[0] / (MODEL_RATE * OVERSAMPLE as f64)).exp();
        self.flux_saturation = data.transformer[1];
        self.flux_amount = data.transformer[2];
        self.stage0 = data.stage0[0] > 0.5;
        self.stage0_drive = data.stage0[1];
        self.pre_hp.keep(highpass(data.pre_hp));
        self.pre_shelf.keep(shelf(data.pre_x[0], data.pre_x[1]));
        self.pre_lp.keep(lowpass(data.pre_x[2]));
        self.e_hp.keep(highpass(data.e_hp));
        self.e_lp.keep(lowpass(data.e_lp));
        if self.stage0 {
            self.a_hp.keep(highpass(data.stage0[2]));
            self.a_lp.keep(lowpass(data.stage0[3]));
        }
    }

    /// New knob values (cheap: coefficients only)
    pub fn set(&mut self, s: &Settings) {
        if s.channel.min(2) != self.mode {
            self.set_mode(s.channel);
        }
        let data = self.mode_data();
        self.input_gain.target = f64::from(s.input) / data.input_ref;

        // the gain knob's filter: the table of its biquads (relative to gain 1), interpolated
        {
            let position = f64::from(s.gain).clamp(0.0, 1.0) * (GAIN_STEPS - 1) as f64;
            let i = (position as usize).min(GAIN_STEPS - 2);
            let frac = position - i as f64;
            let lo = &data.gain_table[i * 5..i * 5 + 5];
            let hi = &data.gain_table[i * 5 + 5..i * 5 + 10];
            let mix = |a: f64, b: f64| a + (b - a) * frac;
            self.gain_filter.b0 = mix(lo[0], hi[0]);
            self.gain_filter.b1 = mix(lo[1], hi[1]);
            self.gain_filter.b2 = mix(lo[2], hi[2]);
            self.gain_filter.a1 = mix(lo[3], hi[3]);
            self.gain_filter.a2 = mix(lo[4], hi[4]);
        }

        // the tone stack: it glides to the knobs (see `TONE_SMOOTHING`)
        self.tone_target = [
            f64::from(s.treble).clamp(0.0, 1.0),
            f64::from(s.middle).clamp(0.0, 1.0),
            f64::from(s.bass).clamp(0.0, 1.0),
        ];
        if !self.started {
            self.tone_now = self.tone_target;
            self.apply_tone();
        }

        // presence: the table of P(v)/P(1), interpolated
        let position = f64::from(s.presence).clamp(0.0, 1.0) * (PRESENCE_STEPS - 1) as f64;
        let i = (position as usize).min(PRESENCE_STEPS - 2);
        let frac = position - i as f64;
        let mut row = [0.0; 6];
        for (k, r) in row.iter_mut().enumerate() {
            *r = self.tables.presence[i * 6 + k] * (1.0 - frac) + self.tables.presence[(i + 1) * 6 + k] * frac;
        }
        self.presence.b0 = row[0] / row[3];
        self.presence.b1 = row[1] / row[3];
        self.presence.b2 = row[2] / row[3];
        self.presence.a1 = row[4] / row[3];
        self.presence.a2 = row[5] / row[3];

        // the model was measured at volume 0.5
        self.volume_gain.target = f64::from(s.volume) / 0.5;
        self.settings = *s;
    }

    /// The tone stack's coefficients for the knobs it is at now (bass: its pot's resistance goes with the square of
    /// the knob)
    fn apply_tone(&mut self) {
        let mut b = [0.0; 4];
        let mut a = [0.0; 4];
        let [treble, middle, bass] = self.tone_now;
        tone_stack_analog(treble, middle, bass * bass, &mut b, &mut a);
        if a[0] == 0.0 && a[1] == 0.0 {
            a[0] = 1.0;
        }
        bilinear3(&b, &a, &mut self.tone_stack);
    }

    /// One step of the tone knobs toward their targets (every `TONE_STEP` samples)
    fn glide_tone(&mut self) {
        for (now, target) in self.tone_now.iter_mut().zip(self.tone_target) {
            let d = target - *now;
            if d.abs() <= 1.0e-5 {
                *now = target;
            } else {
                *now += d * self.tone_coefficient;
            }
        }
        self.apply_tone();
    }

    /// From rest again
    pub fn reset(&mut self) {
        for q in [
            &mut self.gain_filter,
            &mut self.pre_hp,
            &mut self.pre_shelf,
            &mut self.pre_lp,
            &mut self.e_hp,
            &mut self.e_lp,
            &mut self.presence,
            &mut self.a_hp,
            &mut self.a_lp,
        ] {
            q.reset();
        }
        self.os0.reset();
        self.tone_stack.reset();
        self.os1.reset();
        self.os2.reset();
        self.mid_history.fill(0.0);
        self.flux = 0.0;
        for post in &mut self.post {
            post.reset();
        }
        self.cabinet_tail.reset();
        self.cabinet_history.fill(0.0);
    }

    /// Samples the output comes after the input (the response's FIR and its partitions, the oversamplers'
    /// linear-phase filters, one more for the lead)
    pub fn latency(&self) -> usize {
        let stages = if self.stage0 { 3 } else { 2 };
        POST_LATENCY + MID_LATENCY + BLOCK + stages * self.tables.oversample_fir.len() / OVERSAMPLE
    }

    /// `io`, mono at 48 kHz, in place
    pub fn process(&mut self, io: &mut [f32]) {
        let data = self.mode_data();
        let mut up = [0.0f64; OVERSAMPLE];
        let mid_len = data.mid_fir.len();
        let ring = self.mid_history.len() / 2;
        for sample in io.iter_mut() {
            if self.tone_now != self.tone_target {
                self.tone_tick += 1;
                if self.tone_tick >= TONE_STEP {
                    self.tone_tick = 0;
                    self.glide_tone();
                }
            }
            // the input, the gain knob's filter, the input shaping
            let scale = self.input_gain.next(self.coefficient);
            let mut x = f64::from(*sample) * scale;
            x = self.gain_filter.process(x);
            x = self.pre_lp.process(self.pre_shelf.process(self.pre_hp.process(x)));
            x *= self.k1;

            // the lead's first stage, its coupling (highpass) and Miller (lowpass) filters
            if self.stage0 {
                self.os0.up(&self.fir, x, &mut up);
                for v in &mut up {
                    *v = shape(&data.nl0, *v);
                }
                x = self.a_lp.process(self.a_hp.process(self.os0.down(&self.fir, &up) * self.stage0_drive));
            }

            // stage 1
            self.os1.up(&self.fir, x, &mut up);
            for v in &mut up {
                *v = shape(&data.nl1, *v);
            }
            let mut y = self.os1.down(&self.fir, &up);

            // the drive into the tone stack, the tone stack, coupling and Miller filters, the decimation filter
            y = self.tone_stack.process(y * self.mid);
            y = self.e_lp.process(self.e_hp.process(y));
            self.mid_pos = (self.mid_pos + ring - 1) % ring;
            self.mid_history[self.mid_pos] = y;
            self.mid_history[self.mid_pos + ring] = y;
            let mut acc = 0.0;
            for k in 0..mid_len {
                acc += f64::from(data.mid_fir[k]) * self.mid_history[self.mid_pos + k];
            }
            y = acc;

            // stage 2, with the output transformer's flux
            self.os2.up(&self.fir, y, &mut up);
            for v in &mut up {
                self.flux += self.flux_alpha * (*v - self.flux);
                let saturated = self.flux - self.flux_saturation * (self.flux / self.flux_saturation).tanh();
                *v = shape(&data.nl2, *v) - self.flux_amount * saturated;
            }
            *sample = self.os2.down(&self.fir, &up) as f32;
        }

        // the power amp's response (FIR, partitioned), presence, volume
        self.post[self.mode].process(io);
        for sample in io.iter_mut() {
            let volume = self.volume_gain.next(self.coefficient);
            *sample = (self.presence.process(f64::from(*sample)) * volume) as f32;
        }

        // the built-in cabinet (INT): the head directly, the tail partitioned
        if !self.settings.internal_cabinet {
            return;
        }
        let cabinet = &self.tables.cabinet_ir;
        for chunk in io.chunks_mut(TAIL) {
            let count = chunk.len();
            self.tail[..count].copy_from_slice(chunk);
            self.cabinet_tail.process(&mut self.tail[..count]);
            for (f, out) in chunk.iter_mut().enumerate() {
                self.cabinet_pos = (self.cabinet_pos + CABINET_HEAD - 1) % CABINET_HEAD;
                self.cabinet_history[self.cabinet_pos] = *out;
                self.cabinet_history[self.cabinet_pos + CABINET_HEAD] = *out;
                let x = &self.cabinet_history[self.cabinet_pos..self.cabinet_pos + CABINET_HEAD];
                let mut acc = 0.0f32;
                for k in 0..CABINET_HEAD {
                    acc += cabinet[k] * x[k];
                }
                *out = acc + self.tail[f];
            }
        }
    }
}
