//! The hybrid transient player (docs 4.15): a short recorded attack (finger noise, slap click, fret noise, pick
//! click) played from a table with velocity layers as the exciter's force, so the string, pickup and body shape
//! it like any other excitation. [`Hybrid`] runs a physical exciter and a transient together; the physical
//! exciter stays the sustain, and after the table ends its force is untouched.
//!
//! A table holds at most [`MAX_LAYERS`] layers (recorded at increasing velocity), each at the table's rate. A
//! note's velocity picks the two nearest layers and crossfades them linearly (layer `i` is centred on
//! `i / (n - 1)`); playback resamples by linear interpolation to the sample rate, so a table recorded at 44.1 kHz
//! plays at the right speed at any rate. Tables are plain data built off the audio thread; the licensed real
//! tables come from the lab (`analysis/transient`), for now [`TransientTable::synthetic`] makes a test table
//! (decaying lowpassed noise whose brightness and level rise with the layer).

use crate::rate::SampleRate;
use crate::stage::{ContinuousControl, Exciter, Feedback, Stage};
use std::sync::OnceLock;

/// Layers a table can have.
pub const MAX_LAYERS: usize = 4;

/// The recorded attacks.
#[derive(Clone, Debug, PartialEq)]
pub struct TransientTable {
    /// Sample rate the layers were recorded at, Hz.
    pub rate_hz: f32,
    /// The layers, softest first (1 to 4), each at most 80 ms of force-equivalent samples.
    pub layers: Vec<Vec<f32>>,
}

impl TransientTable {
    /// A synthetic table: 4 layers of 60 ms of lowpassed noise with an exponential decay (deterministic seed).
    /// Brighter, louder and shorter with the layer.
    pub fn synthetic(rate_hz: f32) -> Self {
        let n = (0.06 * rate_hz) as usize;
        let mut layers = Vec::with_capacity(MAX_LAYERS);
        let mut s = 0x2545_F491_4F6C_DD1Du64;
        for l in 0..MAX_LAYERS {
            let lf = l as f32 / (MAX_LAYERS - 1) as f32;
            let tau = (0.014 - 0.008 * lf) * rate_hz;
            let cutoff = 800.0 + 7000.0 * lf;
            let g = 1.0 - libm::expf(-core::f32::consts::TAU * cutoff / rate_hz);
            let amp = 0.15 + 0.85 * lf;
            let mut lp = 0.0f32;
            let mut layer = Vec::with_capacity(n);
            for i in 0..n {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                let r = (s >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
                lp += g * (r - lp);
                let fade_in = (i as f32 / 8.0).min(1.0);
                layer.push(amp * lp * libm::expf(-(i as f32) / tau) * fade_in);
            }
            layers.push(layer);
        }
        Self { rate_hz, layers }
    }

    /// The synthetic table at 48 kHz, built once.
    pub fn synthetic_static() -> &'static TransientTable {
        static T: OnceLock<TransientTable> = OnceLock::new();
        T.get_or_init(|| TransientTable::synthetic(48_000.0))
    }

    fn sample(layer: &[f32], pos: f64) -> f32 {
        let i = pos as usize;
        if i + 1 >= layer.len() {
            return 0.0;
        }
        let f = (pos - i as f64) as f32;
        layer[i] * (1.0 - f) + layer[i + 1] * f
    }
}

/// Constants of the transient player.
#[derive(Clone, Copy, Debug)]
pub struct TransientParams {
    /// The recorded attacks.
    pub table: &'static TransientTable,
    /// Gain applied to the table, in wave-force units.
    pub gain: f32,
}

impl Default for TransientParams {
    fn default() -> Self {
        Self { table: TransientTable::synthetic_static(), gain: 1.0 }
    }
}

/// A note-on of the transient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransientGesture {
    /// Velocity `0..=1`: picks and crossfades the layers.
    pub velocity: f32,
}

/// The transient player.
#[derive(Clone, Copy, Debug)]
pub struct Transient {
    p: TransientParams,
    fs: f64,
    pos: f64,
    step: f64,
    lo: usize,
    hi: usize,
    mix: f32,
    playing: bool,
}

impl Stage for Transient {
    type Params = TransientParams;
    fn new(p: &TransientParams, rate: SampleRate) -> Self {
        Self { p: *p, fs: rate.hz_f64(), pos: 0.0, step: 1.0, lo: 0, hi: 0, mix: 0.0, playing: false }
    }
    fn retune(&mut self, p: &TransientParams, rate: SampleRate) {
        self.p = *p;
        self.fs = rate.hz_f64();
    }
    fn reset(&mut self) {
        self.playing = false;
    }
}

impl Transient {
    /// True while the table is playing.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// One sample of the transient (no feedback needed).
    #[inline]
    pub fn next(&mut self) -> f32 {
        if !self.playing {
            return 0.0;
        }
        let t = self.p.table;
        let a = TransientTable::sample(&t.layers[self.lo], self.pos);
        let out = if self.hi == self.lo {
            a
        } else {
            let b = TransientTable::sample(&t.layers[self.hi], self.pos);
            a * (1.0 - self.mix) + b * self.mix
        };
        self.pos += self.step;
        let end = t.layers[self.lo].len().max(t.layers[self.hi].len()) as f64;
        if self.pos + 1.0 >= end {
            self.playing = false;
        }
        out * self.p.gain
    }
}

impl Exciter for Transient {
    type Gesture = TransientGesture;
    fn trigger(&mut self, g: &TransientGesture) {
        let t = self.p.table;
        let n = t.layers.len().min(MAX_LAYERS);
        if n == 0 {
            self.playing = false;
            return;
        }
        let v = if g.velocity.is_finite() { g.velocity.clamp(0.0, 1.0) } else { 0.0 };
        let x = v * (n - 1) as f32;
        self.lo = (x as usize).min(n - 1);
        self.hi = (self.lo + 1).min(n - 1);
        self.mix = x - self.lo as f32;
        self.pos = 0.0;
        self.step = f64::from(t.rate_hz) / self.fs;
        self.playing = true;
    }
    fn release(&mut self, _velocity: f32) {}
    fn control(&mut self, _c: &ContinuousControl) {}
    fn force(&mut self, _fb: &Feedback) -> f32 {
        self.next()
    }
}

/// A physical exciter plus a transient.
#[derive(Clone, Copy, Debug)]
pub struct Hybrid<E: Exciter + Copy> {
    /// The physical exciter (the sustain).
    pub main: E,
    /// The attack transient.
    pub transient: Transient,
}

/// Constants of a [`Hybrid`].
#[derive(Clone, Copy, Debug)]
pub struct HybridParams<E: Exciter> {
    /// The physical exciter's constants.
    pub main: E::Params,
    /// The transient's constants.
    pub transient: TransientParams,
}

/// Gesture of a [`Hybrid`]: the physical exciter's gesture and the velocity for the transient layers.
#[derive(Clone, Copy, Debug)]
pub struct HybridGesture<G> {
    /// The physical exciter's gesture.
    pub main: G,
    /// Velocity `0..=1` for the transient.
    pub velocity: f32,
}

impl<E: Exciter + Copy> Stage for Hybrid<E> {
    type Params = HybridParams<E>;
    fn new(p: &HybridParams<E>, rate: SampleRate) -> Self {
        Self { main: E::new(&p.main, rate), transient: Transient::new(&p.transient, rate) }
    }
    fn retune(&mut self, p: &HybridParams<E>, rate: SampleRate) {
        self.main.retune(&p.main, rate);
        self.transient.retune(&p.transient, rate);
    }
    fn reset(&mut self) {
        self.main.reset();
        self.transient.reset();
    }
}

impl<E: Exciter + Copy> Exciter for Hybrid<E> {
    type Gesture = HybridGesture<E::Gesture>;
    fn trigger(&mut self, g: &Self::Gesture) {
        self.main.trigger(&g.main);
        self.transient.trigger(&TransientGesture { velocity: g.velocity });
    }
    fn release(&mut self, velocity: f32) {
        self.main.release(velocity);
    }
    fn control(&mut self, c: &ContinuousControl) {
        self.main.control(c);
    }
    fn force(&mut self, fb: &Feedback) -> f32 {
        // the transient's force is on the string too, so the main exciter must not see it as the string's own
        // motion: hand it the velocity minus what the transient added last sample is not tracked (it is a few
        // ms of low-level noise); the main contact laws are self-consistent through their own `prev_wave`.
        self.main.force(fb) + self.transient.next()
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::pluck::{Pluck, PluckGesture, PluckParams};
    use super::*;

    fn play(vel: f32, n: usize, rate: f32) -> Vec<f32> {
        let mut e = Transient::new(&TransientParams::default(), SampleRate::new(rate));
        e.trigger(&TransientGesture { velocity: vel });
        (0..n).map(|_| e.force(&Feedback::default())).collect()
    }

    #[test]
    fn layers_follow_velocity_and_end_within_80_ms() {
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let (a, b, c) = (play(0.0, 4800, FS), play(0.5, 4800, FS), play(1.0, 4800, FS));
        assert!(rms(&a) < rms(&b) && rms(&b) < rms(&c));
        assert!(centroid(&a, 12_000.0) < centroid(&c, 12_000.0));
        for x in [&a, &b, &c] {
            let last = x.iter().rposition(|v| *v != 0.0).unwrap();
            assert!(last < (0.08 * FS) as usize, "{last}");
        }
        // crossfade is continuous in velocity
        let d1 = play(0.50, 600, FS);
        let d2 = play(0.51, 600, FS);
        let maxd = d1.iter().zip(&d2).fold(0.0f32, |m, (p, q)| m.max((p - q).abs()));
        assert!(maxd < 0.1 * d1.iter().fold(0.0f32, |m, v| m.max(v.abs())) + 1e-6);
    }

    #[test]
    fn plays_at_the_same_speed_at_any_rate() {
        let len = |rate: f32| {
            let x = play(0.8, (0.2 * rate) as usize, rate);
            x.iter().rposition(|v| *v != 0.0).unwrap() as f32 / rate
        };
        assert!((len(48_000.0) - len(96_000.0)).abs() < 0.002);
        assert!((len(48_000.0) - len(44_100.0)).abs() < 0.002);
    }

    #[test]
    fn hybrid_leaves_the_sustain_untouched_after_the_table() {
        let rate = SampleRate::new(FS);
        let pp = PluckParams::default();
        let g = PluckGesture { velocity: 0.7, position: 0.3, hz: 110.0 };
        let mut solo = Pluck::new(&pp, rate);
        solo.trigger(&g);
        let mut hy = Hybrid::<Pluck>::new(&HybridParams { main: pp, transient: TransientParams::default() }, rate);
        hy.trigger(&HybridGesture { main: g, velocity: 0.7 });
        let n = 9600;
        let fb = Feedback::default();
        let (a, b): (Vec<f32>, Vec<f32>) = (0..n).map(|_| (solo.force(&fb), hy.force(&fb))).unzip();
        assert!(a[..1000] != b[..1000]);
        let end = (0.08 * FS) as usize;
        assert_eq!(a[end..], b[end..]);
    }
}
