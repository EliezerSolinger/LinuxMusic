//! What the three note types share: the control grid, the controllers, the global section (envelopes, LFOs, filter,
//! volume, pan, punch) of ADD and PAD notes, and the cubic wave-table read.
//!
//! **Block-size invariance.** A note counts its own samples. Every [`TICK`] of them the controls step (envelopes and
//! LFOs by `TICK / sample_rate` seconds, filter targets, unison vibrato, frequencies) and amplitudes are
//! interpolated linearly across the next tick. How the caller cuts its blocks changes none of this.

use libm::{expf, powf};

use crate::envelope::Envelope;
use crate::filter::{Filter, FilterParams};
use crate::lfo::Lfo;
use crate::params::Global;
use crate::rng::Rng;
use crate::util::{Punch, fixed_freq, get_detune, global_volume, vel_f};

/// Samples per control step. The instrument framework's own grid is 32, a multiple of the filters' 16
pub const TICK: usize = 32;

/// The controllers a note listens to while it sounds (`Controller`): all neutral at 1 (0 for the cutoff offset)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    /// How much the frequency LFO reaches (mod wheel), 1 normally
    pub modwheel: f32,
    /// Filter cutoff offset in octaves
    pub filter_cutoff: f32,
    /// Multiplier of the filter's Q
    pub filter_q: f32,
    /// Multiplier of the bandwidth (the voices' fine detune, SUB's bandwidth)
    pub bandwidth: f32,
    /// Multiplier of the FM amplitude
    pub fm_amp: f32,
}

impl Default for Controls {
    fn default() -> Self {
        Self { modwheel: 1.0, filter_cutoff: 0.0, filter_q: 1.0, bandwidth: 1.0, fm_amp: 1.0 }
    }
}

/// Noise in -1..1 as a function of the seed and the sample counter: the same for any way the caller cuts its blocks
#[inline]
pub fn noise_at(seed: u32, counter: u64) -> f32 {
    let mut z = (counter as u32 ^ (counter >> 32) as u32).wrapping_add(seed.wrapping_mul(0x9E37_79B9)).wrapping_add(0x7F4A_7C15);
    z = (z ^ (z >> 16)).wrapping_mul(0x21F0_AAAD);
    z = (z ^ (z >> 15)).wrapping_mul(0x735A_2D97);
    z ^= z >> 15;
    (z >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
}

/// A wave table of a power-of-two length read with a 4-point Hermite curve at fractional position `pos` (in points)
#[inline]
pub fn read_cubic(table: &[f32], pos: f64) -> f32 {
    let mask = table.len() - 1;
    let i = pos as usize;
    let frac = (pos - i as f64) as f32;
    let x0 = table[(i + mask) & mask];
    let x1 = table[i & mask];
    let x2 = table[(i + 1) & mask];
    let x3 = table[(i + 2) & mask];
    lm_dsp::math::hermite(x0, x1, x2, x3, frac)
}

/// Pan gains of a 0..1 position (0.5 centre): the linear law of the original, ×2 so the centre is unity. Right is
/// at higher values (the original's `Panning` weighted the left channel; see docs/zyn-architecture.md, defect 18)
#[inline]
pub fn pan_gains(p: f32) -> (f32, f32) {
    ((1.0 - p) * 2.0, p * 2.0)
}

/// The global section of an ADD or PAD note
#[derive(Debug)]
pub struct Gl {
    pub freq_env: Envelope,
    pub freq_lfo: Lfo,
    pub amp_env: Envelope,
    pub amp_lfo: Lfo,
    pub filter_env: Envelope,
    pub filter_lfo: Lfo,
    pub filter_l: Filter,
    pub filter_r: Filter,
    pub volume: f32,
    pub panning: f32,
    pub filter_center: f32,
    pub filter_q: f32,
    pub filter_tracking: f32,
    pub punch: Punch,
    pub old_amp: f32,
    pub new_amp: f32,
    /// Cents
    pub detune: f32,
    pub pitch: f32,
}

impl Gl {
    pub fn new(g: &Global, sr: f32) -> Self {
        let env = |p| Envelope::new(p, 440.0);
        let lfo = |p| Lfo::new(p, 440.0, 0.0, 1);
        Self {
            freq_env: env(&g.freq_env),
            freq_lfo: lfo(&g.freq_lfo),
            amp_env: env(&g.amp_env),
            amp_lfo: lfo(&g.amp_lfo),
            filter_env: env(&g.filter_env),
            filter_lfo: lfo(&g.filter_lfo),
            filter_l: Filter::new(&g.filter, sr),
            filter_r: Filter::new(&g.filter, sr),
            volume: 1.0,
            panning: 0.5,
            filter_center: 0.0,
            filter_q: 1.0,
            filter_tracking: 0.0,
            punch: Punch::default(),
            old_amp: 0.0,
            new_amp: 0.0,
            detune: 0.0,
            pitch: 0.0,
        }
    }

    /// Starts a note (the `Global::initparameters` of the original, plus the part-independent bits of the
    /// constructors)
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, g: &Global, basefreq: f32, velocity: f32, time_s: f32, rng: &mut Rng, sr: f32, dt: f32, stereo: bool) {
        let seed = rng.next_u32();
        self.freq_env = Envelope::new(&g.freq_env, basefreq);
        self.freq_lfo = Lfo::new(&g.freq_lfo, basefreq, time_s, seed);
        self.amp_env = Envelope::new(&g.amp_env, basefreq);
        self.amp_lfo = Lfo::new(&g.amp_lfo, basefreq, time_s, seed.wrapping_add(1));
        self.filter_env = Envelope::new(&g.filter_env, basefreq);
        self.filter_lfo = Lfo::new(&g.filter_lfo, basefreq, time_s, seed.wrapping_add(2));
        self.filter_l.restart(&g.filter, sr);
        self.filter_r.restart(&g.filter, sr);
        let _ = stereo;
        self.volume = 4.0 * global_volume(g.volume) * vel_f(velocity, g.amp_vel_sense);
        self.panning = if g.panning == 0 { rng.next_f32() } else { g.panning as f32 / 128.0 };
        self.filter_center = g.filter.get_freq()
            + g.filter_vel_scale as f32 / 127.0 * 6.0 * (vel_f(velocity, g.filter_vel_func) - 1.0);
        self.filter_q = g.filter.get_q();
        self.filter_tracking = g.filter.get_freq_tracking(basefreq);
        self.punch = Punch::new(g.punch_strength, g.punch_time, g.punch_stretch, g.punch_vel_sense, velocity, basefreq, sr);
        self.detune = get_detune(g.detune_type, g.coarse_detune, g.detune);
        // the first envelope output is discarded (the attack starts from the second)
        self.amp_env.out_db(dt);
        self.new_amp = self.volume * self.amp_env.out_db(dt) * self.amp_lfo.amp_out(dt);
        self.old_amp = self.new_amp;
        self.pitch = 0.0;
    }

    /// One control step: returns nothing, sets `pitch` (semitones from the global frequency section), `old_amp`,
    /// `new_amp` and the global filter's target
    pub fn tick(&mut self, g: &Global, ctl: &Controls, dt: f32, stereo: bool) {
        self.pitch = 0.01 * (self.freq_env.out(dt) + self.freq_lfo.out(dt) * ctl.modwheel);
        self.old_amp = self.new_amp;
        self.new_amp = self.volume * self.amp_env.out_db(dt) * self.amp_lfo.amp_out(dt);
        let gp = self.filter_env.out(dt) + self.filter_lfo.out(dt) + self.filter_center;
        let f = FilterParams::real_freq(gp + ctl.filter_cutoff + self.filter_tracking);
        let q = self.filter_q * ctl.filter_q;
        self.filter_l.set_freq_and_q(f, q);
        if stereo {
            self.filter_r.set_freq_and_q(f, q);
        }
        let _ = g;
    }
}

/// Base frequency of an engine with fixed-frequency option
pub fn engine_base_freq(freq: f32, fixed: bool, et: u8, midinote: u8) -> f32 {
    if fixed { fixed_freq(et, midinote) } else { freq }
}

/// `exp(x)` and `pow` re-exported for the engines' tests
#[allow(dead_code)]
pub fn _m(x: f32) -> f32 {
    expf(powf(x, 1.0))
}

clone_fields!(Gl { freq_env, freq_lfo, amp_env, amp_lfo, filter_env, filter_lfo, filter_l, filter_r, volume, panning, filter_center, filter_q, filter_tracking, punch, old_amp, new_amp, detune, pitch });
