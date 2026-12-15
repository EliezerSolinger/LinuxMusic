//! The bidirectional digital waveguide string (docs 4.1) and the loop design it shares with the extended
//! Karplus-Strong string (`eks`).
//!
//! ```text
//!            right rail (velocity wave, nut -> bridge)
//!   nut  +-----------------[ delay ]----------------+  bridge
//!    ^   |                                          v     rb (-1: rigid), force out, sympathetic drive in
//!    |   +-----------------[ delay ]----------------+
//!    |        left rail (bridge -> nut)             |
//!    +-- dispersion allpass, loss filter, nut reflection (-1)
//! ```
//!
//! Waves are *velocity* waves with unit wave impedance: the string velocity at a point is the sum of the two
//! rails there, a force at a point adds half of itself to each rail, the force on the bridge is `a (1 - rb)`
//! (`2 a` for a rigid bridge). The excitation and the contact velocity sit at a fraction `excite_pos` of the length
//! measured from the bridge (pluck near the bridge is bright); the pickup reads at `pickup_pos`.
//!
//! Tuning (Hz-true): the fundamental is pinned exactly. The loop's phase condition `w tau(w) = 2 pi` is solved
//! at the sounding fundamental with the *actual* phase delays of the loss filter, the dispersion cascade and the two
//! fractional reads; the dispersion coefficient is fitted so the higher partials land on
//! `f_k = k f_1 sqrt(1 + B k^2) / sqrt(1 + B)`. See `dispersion`, `loss`.
//!
//! Re-termination (legato, hammer-on, pull-off, fret change): `set_pitch` on a string that still has energy does
//! not re-excite it, it glides both rails' delays to the new length over `glide_s` (the reads are first-order
//! allpasses whose coefficient follows the delay, `rail_read`), while the loss and dispersion filters switch to their new design. `set_nut_reflection` is the finger
//! or fret termination: a gain below 1 in magnitude loses energy at every nut bounce.
//!
//! Cost of a design: one loss fit (a Levenberg-Marquardt search, 15 to 50 ms), one dispersion fit and a few
//! trigonometric sweeps over at most 20 partials, about 40 ms in all: never at note start or per sample. A string's
//! designs for every key it can play are made once, in a `DesignTable` built off the audio thread.

use super::age::{AgeLaw, BEAT_PARTIALS, BeatBank};
use super::dead_spots::{DeadSpotTable, EndAbsorber};
use super::dispersion::{self, BiquadDispersion, BiquadFit, DispersionFit, MAX_BIQUADS, MAX_FIT_PARTIALS};
use super::loss::{self, LN_1000, LossFilter, LossFit, T60Curve, TWO_PI};
use super::polarisation::{Plane, PolarisationParams};
use super::rail_read::{self, RailRead};
use crate::numeric::flush;
use crate::rate::SampleRate;
use crate::stage::{MAX_TAPS, Resonator, ResonatorOut, Stage, TapReading};
use lm_dsp::fractional_delay::{FractionalDelay, allpass1_phase_delay};
use std::sync::{Arc, Mutex};

mod table_store;
pub use table_store::{
    DESIGN_VERSION, bundle as table_bundle, clear_shipped as clear_shipped_tables,
    register_shipped as register_shipped_tables, set_cache_dir as set_table_cache_dir,
};

/// The pitch of every key of a project: A4, a temperament (cents from equal temperament per pitch class) and a
/// stretch (cents added per octave from A4), as the model receives them. Plain `Copy` data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TuningGrid {
    /// Pitch of key 69 (A4), Hz.
    pub a4_hz: f32,
    /// Offset of each pitch class (C = 0 .. B = 11) from equal temperament, cents; A's own offset is removed so A4
    /// stays at `a4_hz`.
    pub cents: [f32; 12],
    /// Cents added per octave away from A4 (piano stretch; negative below A4 flattens it).
    pub stretch_cents_per_octave: f32,
}

impl TuningGrid {
    /// Equal temperament on A4 = 440 Hz.
    pub const EQUAL: TuningGrid = TuningGrid { a4_hz: 440.0, cents: [0.0; 12], stretch_cents_per_octave: 0.0 };

    /// Equal temperament on another A4.
    pub const fn equal(a4_hz: f32) -> TuningGrid {
        TuningGrid { a4_hz, cents: [0.0; 12], stretch_cents_per_octave: 0.0 }
    }

    /// Pitch of MIDI key `key` (69 = A4), Hz.
    pub fn key_hz(&self, key: i32) -> f64 {
        let semis = f64::from(key - 69);
        let pc = key.rem_euclid(12) as usize;
        let cents = semis * 100.0
            + f64::from(self.cents[pc] - self.cents[9])
            + f64::from(self.stretch_cents_per_octave) * semis / 12.0;
        f64::from(self.a4_hz) * libm::pow(2.0, cents / 1200.0)
    }

    /// The key whose pitch is nearest `hz` (ratio), and that pitch.
    pub fn nearest_key(&self, hz: f64) -> (i32, f64) {
        let k0 = libm::round(69.0 + 12.0 * libm::log2(hz / f64::from(self.a4_hz))) as i32;
        let mut best = (k0, self.key_hz(k0));
        for k in k0 - 3..=k0 + 3 {
            let h = self.key_hz(k);
            if libm::fabs(libm::log(hz / h)) < libm::fabs(libm::log(hz / best.1)) {
                best = (k, h);
            }
        }
        best
    }
}

/// Parameters of a string (waveguide or EKS). Hz, seconds and fractions only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringParams {
    /// Sounding fundamental the string is built at, Hz (`set_pitch` changes it).
    pub pitch_hz: f32,
    /// Inharmonicity coefficient `B` (0 = harmonic).
    pub inharmonicity: f32,
    /// Dispersion allpass sections: for the EKS first-order sections (0 = none; see `dispersion::choose_sections`);
    /// for the waveguide 0 = none and anything else turns the second-order design on: it takes the fewest sections
    /// that reach [`BIQUAD_TOL_CENTS`], [`WAVEGUIDE_MAX_SECTIONS`] at most (2 to 12 for bass and piano strings).
    pub sections: u8,
    /// Decay time against frequency.
    pub t60: T60Curve,
    /// T60 at full `damp(1)`, seconds.
    pub damped_t60_s: f32,
    /// Bridge reflection, `-1` rigid; magnitude at most 1 (waveguide only).
    pub bridge_reflection: f32,
    /// Nut / fret reflection, `-1` rigid; magnitude at most 1 (waveguide only).
    pub nut_reflection: f32,
    /// Excitation point as a fraction of the length from the bridge (pluck comb in the EKS), `0 < x < 1`.
    pub excite_pos: f32,
    /// Pickup point as a fraction of the length from the bridge (waveguide).
    pub pickup_pos: f32,
    /// Lowest pitch the string will be asked for, Hz (sizes the delay lines).
    pub min_pitch_hz: f32,
    /// Length of the glide of a re-termination, seconds.
    pub glide_s: f32,
    /// Vibrating length in metres (scale length or fretted length): only turns the pickup's tap positions in
    /// metres from the bridge into fractions of the string.
    pub length_m: f32,
    /// The pitch grid of the project (A4, temperament, stretch): the waveguide's design table has a node on every
    /// key of it, so a note-on at a key lands on a node.
    pub tuning: TuningGrid,
    /// The second polarisation (off by default: single plane, bit for bit).
    pub polarisation: PolarisationParams,
    /// String age `0 ..= 1` (0 new): the waveguide applies the pitch drift and the false beats from it; the T60
    /// curve and inharmonicity are aged by [`StringParams::aged`](StringParams::aged), which also sets this.
    pub age: f32,
    /// The law `age` follows.
    pub age_law: AgeLaw,
    /// Neck dead-spot table (`None`: no extra loss at the fretted end). Needs [`Waveguide::set_fret`].
    pub dead_spots: Option<&'static DeadSpotTable>,
}

impl Default for StringParams {
    fn default() -> Self {
        Self {
            pitch_hz: 110.0,
            inharmonicity: 0.0,
            sections: 0,
            t60: T60Curve::two_point(100.0, 4.0, 4000.0, 0.8),
            damped_t60_s: 0.08,
            bridge_reflection: -1.0,
            nut_reflection: -1.0,
            excite_pos: 0.2,
            pickup_pos: 0.15,
            min_pitch_hz: 20.0,
            glide_s: 0.005,
            length_m: 0.65,
            tuning: TuningGrid::EQUAL,
            polarisation: PolarisationParams::OFF,
            age: 0.0,
            age_law: AgeLaw::NEW,
            dead_spots: None,
        }
    }
}

/// The highest pitch a string is built for, as a fraction of the sample rate.
pub const MAX_PITCH_RATIO: f64 = 1.0 / 16.0;

pub use crate::stage::{ContactState, FretContact};

/// The product of a loop design.
#[derive(Clone, Copy, Debug)]
pub struct LoopDesign {
    /// First-order dispersion cascade (the EKS; empty in a waveguide design).
    pub dispersion: DispersionFit,
    /// Second-order dispersion cascade (the waveguide; empty in an EKS design).
    pub biquad: BiquadFit,
    /// Loss filter.
    pub loss: LossFit,
    /// Effective delay (samples) of each line, `read-after-write` semantics; the lines sum to the pure delay.
    pub tau_eff: [f64; 2],
    /// Argument of the 4-point read of each line (feed to the reader).
    pub read_delay: [f64; 2],
    /// Lines used (1 or 2).
    pub lines: usize,
    /// Period of the fundamental in samples.
    pub period: f64,
    /// Total loop phase delay of the loss filter and the dispersion at the fundamental.
    pub tau_filters: f64,
}

/// Most second-order sections a waveguide string's dispersion may take.
pub const WAVEGUIDE_MAX_SECTIONS: usize = 16;

/// Worst partial error in cents a waveguide's second-order dispersion design aims for (partials 2 to 20).
pub const BIQUAD_TOL_CENTS: f64 = 0.25;

/// Which dispersion cascade a loop design uses.
#[derive(Clone, Copy)]
enum Kind {
    /// Identical first-order sections: this many (the EKS).
    First(usize),
    /// Second-order sections: at most this many (the waveguide).
    Second(usize),
}

/// Design the loop of an EKS string (first-order dispersion cascade of `sections` sections) at the sounding
/// fundamental `f1` (Hz) at rate `fs`.
///
/// `offsets[i]` is how many samples later than its read argument line `i` is effectively read (1 for a line
/// read before it is written in the tick, 0 after): one entry for a single-loop (EKS) string, two for the
/// waveguide's rails.
pub fn design_loop(fs: f64, f1: f64, b: f64, sections: usize, curve: &T60Curve, offsets: &[f64]) -> LoopDesign {
    design_loop_kind(fs, f1, b, Kind::First(sections), curve, offsets)
}

/// As [`design_loop`] with a second-order dispersion cascade of at most `max_sections` sections
/// (`BIQUAD_TOL_CENTS`): the waveguide's design. Build-time work (tens of milliseconds): the waveguide makes these
/// in a [`DesignTable`], never at note-on.
pub fn design_loop_biquad(
    fs: f64,
    f1: f64,
    b: f64,
    max_sections: usize,
    curve: &T60Curve,
    offsets: &[f64],
) -> LoopDesign {
    design_loop_kind(fs, f1, b, Kind::Second(max_sections.min(MAX_BIQUADS)), curve, offsets)
}

/// Share of a partial's loss target left for the loss filter (after the interpolators' own loss) at which its weight in
/// the loss fit is full, and at which it is none.
const FIT_FADE_FULL: f64 = 0.6;
const FIT_FADE_NONE: f64 = 0.3;
/// Weight of the fundamental in the loss fit (the partials carry 1 each at full share): the fundamental is the decay the
/// string is asked for, and the partials can only follow the curve when it is held.
const FUND_WEIGHT: f64 = 8.0;
/// The low partials weigh more: partial `k` (from 1 at the fundamental) carries `1 + RANK_WEIGHT / k`.
const RANK_WEIGHT: f64 = 6.0;
/// Weight every partial carries besides its rank share.
const PARTIAL_WEIGHT: f64 = 3.0;
/// The loss fit is made at this rate, whatever the loop's: the same problem at every rate.
const FIT_RATE_HZ: f64 = 48_000.0;
/// The shortest rail a string's loop may be left with, samples (the kernels' reach, and the margins of the excitation and
/// pickup points: see `positions`).
const MIN_RAIL: f64 = 8.0;
/// The most loss per pass the floor above the partials asks (nepers): dead is dead.
const GUARD_MAX_NEPERS: f64 = 3.0;
/// Share of its weight a partial above the curve's end carries (it is asked only the extension).
const EXT_PARTIAL_WEIGHT: f64 = 0.3;
/// Share of the fundamental's loss that the band below it must lose at least (see `design_loop_kind`).
const LOW_FLOOR_SHARE: f64 = 0.8;
/// The extension starts at the curve's last point or here, whichever is higher (a flat preset has its one point at 1 Hz).
pub const HF_START_HZ: f64 = 4000.0;
/// `0` below 0, `1` above 1, the cubic smooth step between (continuous in value and slope).
fn smooth_step(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Where the extension of the T60 above the curve begins.
fn extension_start(curve: &T60Curve) -> f64 {
    curve.points().last().map_or(0.0, |(hz, _)| f64::from(hz)).max(HF_START_HZ)
}

/// The T60 the loop is designed to at `f`: the curve, and above its last point (at least `HF_START_HZ`) the continued
/// fall by the visco-elastic law (`T60Curve::hf_b3`): a string keeps losing more as the frequency rises, and with the loop's
/// reads lossless a flat end of the curve would leave the top of the band a nearly lossless place.
fn extended_t60(curve: &T60Curve, f: f64) -> f64 {
    let last = extension_start(curve);
    if f > last {
        let (w, wl) = (TWO_PI * f, TWO_PI * last);
        LN_1000 / (LN_1000 / curve.at(last) + f64::from(curve.hf_b3()) * (w * w - wl * wl))
    } else {
        curve.at(f)
    }
}

fn design_loop_kind(fs: f64, f1: f64, b: f64, kind: Kind, curve: &T60Curve, offsets: &[f64]) -> LoopDesign {
    let lines = offsets.len().clamp(1, 2);
    let w1 = TWO_PI * f1 / fs;
    let p1 = fs / f1;
    // partials below 0.45 fs, up to the limit
    let mut n = 0;
    let mut w = [0.0f64; MAX_FIT_PARTIALS];
    let mut gains = [0.0f64; MAX_FIT_PARTIALS];
    for k in 1..=MAX_FIT_PARTIALS.min(20) {
        let f = f1 * dispersion::partial_ratio(k, b);
        if f > 0.45 * fs && k > 1 {
            break;
        }
        w[k - 1] = TWO_PI * f / fs;
        // a partial loses its per-pass gain once per trip of its energy round the loop, which takes the loop's group
        // delay at the partial, `2 pi / (dw/dk)`: shorter than the fundamental's period for a stiff string (the
        // higher partials travel faster), so a per-period gain would shorten their decay by the same ratio
        let kf = k as f64;
        let dw_dk = w1 / libm::sqrt(1.0 + b) * (1.0 + 2.0 * b * kf * kf) / libm::sqrt(1.0 + b * kf * kf);
        let trip_hz = fs * dw_dk / TWO_PI;
        gains[k - 1] = loss::period_gain(trip_hz, extended_t60(curve, f));
        n = k;
    }
    let first_sections = if let Kind::First(s) = kind { s } else { 0 };
    let mut disp = DispersionFit { a: 0.0, sections: first_sections, rms_cents: 0.0, max_cents: 0.0 };
    let mut bq = BiquadFit::NONE;
    let mut loss_fit = LossFit::flat(0.999);
    let mut read = [1.0f64; 2];
    let mut tau_eff = [p1 / lines as f64; 2];
    for i in 0..lines {
        read[i] = (tau_eff[i] - offsets[i]).max(1.0);
    }
    for pass in 0..3 {
        // loss with the interpolation gain compensated
        let mut targets = [(0.0f64, 0.0f64); MAX_FIT_PARTIALS];
        let mut weights = [1.0f64; MAX_FIT_PARTIALS];
        let mut m = 0;
        for k in 0..n {
            // the rails' reads are allpasses (`rail_read`): they lose nothing, so the loss filter carries the whole
            // asked loss (the share left is 1 at every partial)
            let interp_nepers = 0.0;
            // what is left for the loss filter once the interpolators' own HF loss is paid. A partial the
            // interpolators alone already lose about as much as its target (a high partial at a low rate, where it
            // sits at a good fraction of the sample rate) cannot be helped by the filter, which only adds loss, and
            // fitting it (to a loss near zero, weighted by the inverse of that loss) drags the decay of the low
            // partials out with it, differently at each rate (a 311 Hz string had a T60 of 3.2 s at 44.1 kHz and
            // 1.5 s at 96 kHz from one curve). Its weight in the fit fades out as the share left falls from
            // `FIT_FADE_FULL` to `FIT_FADE_NONE` of the target (a smooth step), so that it never enters or leaves
            // the fit in one jump as the pitch or the rate moves (a cut at one share moved the fit, and with it
            // the T60 of every other partial, wherever a partial crossed it); it then decays at the interpolators'
            // loss. The fundamental is always fitted in full.
            let want = -libm::log(gains[k]);
            let left = want - interp_nepers;
            let share = if want > 0.0 { left / want } else { 1.0 };
            let weight = if k == 0 {
                FUND_WEIGHT
            } else {
                (PARTIAL_WEIGHT + RANK_WEIGHT / (k + 1) as f64)
                    * smooth_step((share - FIT_FADE_NONE) / (FIT_FADE_FULL - FIT_FADE_NONE))
            };
            targets[m] = (w[k], libm::exp(-left.max(0.15 * want)));
            // a partial above where the curve ends is asked only the extension (see `extended_t60`): a soft target
            let f_k = w[k] * fs / TWO_PI;
            weights[m] = if f_k > extension_start(curve) { weight * EXT_PARTIAL_WEIGHT } else { weight };
            m += 1;
        }
        // the fit is made at `FIT_RATE_HZ` and carried to the loop's rate by the bilinear map
        // (`LossFit::at_rate`): a loss shape that lives below a few hundred Hz is a pair of poles a hair from z = 1 at
        // 192 kHz, which the fit finds hard and finds differently at every rate
        let ratio = fs / FIT_RATE_HZ;
        let mut tw = [(0.0f64, 0.0f64); MAX_FIT_PARTIALS];
        for i in 0..m {
            tw[i] = (loss::warp_angle(targets[i].0, ratio), targets[i].1);
        }
        // the band above the highest fitted partial: a dense floor of the loss on the extended curve (see
        // `extended_t60`), at the angles of the fit's own domain (the same problem at every rate), each at the
        // frequency it has at the loop's rate, capped at `GUARD_MAX_NEPERS` per pass: dead is dead
        let f_top = w[n - 1] * fs / TWO_PI;
        let mut dense = [0.0f64; loss::FLOOR_POINTS];
        for (i, d) in dense.iter_mut().enumerate() {
            let w_d = core::f64::consts::PI * i as f64 / (loss::FLOOR_POINTS - 1) as f64;
            let w_real = 2.0 * libm::atan(libm::tan(0.5 * w_d) / ratio);
            let f_real = w_real * fs / TWO_PI;
            if f_real < 0.9 * f1 {
                // below the fundamental the loop has no mode of the string; a component there (the DC the two
                // reflections hand back unchanged) must not outlast the fundamental: at least what it loses
                *d = LOW_FLOOR_SHARE * LN_1000 / (f1 * extended_t60(curve, f1));
            } else if f_real > f_top * 1.05 {
                let t60 = extended_t60(curve, f_real).max(LN_1000 / (f1 * GUARD_MAX_NEPERS));
                *d = LN_1000 / (f1 * t60);
            }
        }
        let m_fit = m;
        let w1_fit = loss::warp_angle(w1, ratio);
        // the loss targets do not depend on the other filters (the reads lose nothing), so the fit is made once
        if pass == 0 {
            let fit = loss::fit_loss_floored(&tw[..m_fit], &weights[..m_fit], w1_fit, 0.125 * p1 / ratio, &dense);
            loss_fit = fit.at_rate(ratio);
        }
        // everything but the pure delay and the dispersion, per partial
        let mut other = [0.0f64; MAX_FIT_PARTIALS];
        for k in 0..n {
            let mut t = loss_fit.phase_delay(w[k]);
            for i in 0..lines {
                t += rail_read::read_phase_delay(read[i], w1, w[k]);
            }
            other[k] = t;
        }
        let tau_ap1 = match kind {
            Kind::First(sections) => {
                disp = dispersion::fit(sections, &w[..n], &other[..n]);
                dispersion::cascade_phase_delay(disp.a, disp.sections, w1)
            }
            Kind::Second(max) => {
                // the first pass designs; the later ones only follow the other filters' small changes
                bq = if pass == 0 || bq.sections == 0 {
                    // the cascade's delay comes out of the loop's length: past what the rails need (`MIN_RAIL` samples
                    // each, for the kernels that read and inject on them) a stiff string at a high pitch gets fewer
                    // sections, and the partials a little less exact, rather than rails with no room
                    let room = p1 - loss_fit.phase_delay(w1) - MIN_RAIL * lines as f64;
                    let mut sections = max;
                    loop {
                        let fit = dispersion::fit_biquads(sections, BIQUAD_TOL_CENTS, &w[..n], &other[..n]);
                        if fit.delay0 <= room || fit.sections <= 1 {
                            break fit;
                        }
                        sections = fit.sections - 1;
                    }
                } else {
                    dispersion::refit_biquads(&bq, &w[..n], &other[..n])
                };
                bq.delay0
            }
        };
        let tau_loss1 = loss_fit.phase_delay(w1);
        let l_target = (p1 - tau_loss1 - tau_ap1).max(MIN_RAIL * lines as f64);
        for i in 0..lines {
            tau_eff[i] = l_target / lines as f64;
            read[i] = (tau_eff[i] - offsets[i]).max(1.0);
        }
    }
    let tau_disp = match kind {
        Kind::First(_) => disp.sections as f64 * allpass1_phase_delay(disp.a, w1),
        Kind::Second(_) => bq.phase_delay(w1),
    };
    let tau_filters = loss_fit.phase_delay(w1) + tau_disp;
    LoopDesign {
        dispersion: disp,
        biquad: bq,
        loss: loss_fit,
        tau_eff,
        read_delay: read,
        lines,
        period: p1,
        tau_filters,
    }
}

/// Loop designs of a waveguide string for every key it can be asked for, made once at build time: a node on every
/// key of the project's [`TuningGrid`] (A4, temperament, stretch) from the string's lowest pitch up to its highest,
/// so a note-on at a key is a table lookup of its own design (a design takes 1 to 150 ms and ~80 KB of stack: never
/// at note-on). A pitch between keys (a bend, a microtone) takes the nearest node (at most half a semitone off; the
/// tuning is exact, the partials follow the design a little less closely: about 1 cent at partial 8 at half a
/// semitone). Shared between strings of the same parameters ([`DesignTable::for_params`]); built off the audio
/// thread.
#[derive(Debug)]
pub struct DesignTable {
    fs: f64,
    key: TableKey,
    /// Key of the first node.
    first: i32,
    nodes: Vec<LoopDesign>,
}

/// A cache entry: filled once, by whichever caller builds the table first.
type Slot = Arc<std::sync::OnceLock<Arc<DesignTable>>>;

/// What a table's designs depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TableKey {
    fs: f64,
    inharmonicity: f32,
    sections: u8,
    t60: T60Curve,
    min_pitch_hz: f32,
    tuning: TuningGrid,
    top_hz: f64,
}

/// Distinct parameter sets whose design tables the cache keeps (round and flat sets, a few ages, tunings and rates: 16
/// string sets of up to 6 strings).
pub const TABLES_KEPT: usize = 96;

/// Most bytes of built tables the cache keeps (the count above alone is no bound: a table of a low string at a high rate
/// holds a hundred nodes). Past it the least recently used tables go, whether a string still holds one or not (a string
/// that does keeps it alive through its own `Arc`; the cache only stops pinning it).
pub const TABLES_MAX_BYTES: usize = 16 << 20;

impl DesignTable {
    fn key_of(fs: f64, p: &StringParams) -> TableKey {
        let lo = f64::from(p.min_pitch_hz).max(1.0);
        let top = (fs * MAX_PITCH_RATIO).min((f64::from(p.pitch_hz) * 4.0).max(2.0 * lo));
        TableKey {
            fs,
            inharmonicity: p.inharmonicity,
            sections: p.sections,
            t60: p.t60,
            min_pitch_hz: p.min_pitch_hz,
            tuning: p.tuning,
            top_hz: top,
        }
    }

    /// Build the table of a string's parameters at rate `fs`: the designs for every key of `p.tuning` from
    /// `min_pitch_hz` to four times `pitch_hz` (or the highest pitch a string takes). Slow (seconds for a stiff
    /// string, on all cores): build time only.
    pub fn build(fs: f64, p: &StringParams) -> DesignTable {
        Self::build_many(fs, &[*p]).pop().expect("one table")
    }

    /// The tables of several parameter sets at once. Every node of every table is one job of one queue that all the
    /// threads draw from, so the threads stay busy to the last job (a table at a time, each cut in equal chunks,
    /// leaves a thread idle at the end of every table, and a loaded machine stretches that tail) and the strings of a
    /// set are designed together instead of one after the other.
    pub fn build_many(fs: f64, ps: &[StringParams]) -> Vec<DesignTable> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cap = fs * MAX_PITCH_RATIO;
        // (key, first node's key, node count) of each table
        let shape: Vec<(TableKey, i32, usize)> = ps
            .iter()
            .map(|p| {
                let key = Self::key_of(fs, p);
                let (first, count) = Self::span_of(&key);
                (key, first, count)
            })
            .collect();
        // job `j` is node `j - starts[table]` of the table whose range holds it
        let mut starts = Vec::with_capacity(shape.len() + 1);
        let mut total = 0;
        for (_, _, count) in &shape {
            starts.push(total);
            total += count;
        }
        starts.push(total);
        let design = |job: usize| {
            let table = starts.partition_point(|&s| s <= job) - 1;
            let p = &ps[table];
            let (_, first, _) = shape[table];
            let i = job - starts[table];
            design_loop_biquad(
                fs,
                p.tuning.key_hz(first + i as i32).min(cap),
                f64::from(p.inharmonicity),
                waveguide_sections(p),
                &p.t60,
                &[0.0, 1.0],
            )
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(total.max(1));
        let next = AtomicUsize::new(0);
        let mut done: Vec<Vec<(usize, LoopDesign)>> = Vec::new();
        std::thread::scope(|sc| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    let (design, next) = (&design, &next);
                    sc.spawn(move || {
                        let mut mine = Vec::new();
                        loop {
                            let job = next.fetch_add(1, Ordering::Relaxed);
                            if job >= total {
                                return mine;
                            }
                            mine.push((job, design(job)));
                        }
                    })
                })
                .collect();
            for h in handles {
                done.push(h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
            }
        });
        let mut slots: Vec<Option<LoopDesign>> = vec![None; total];
        for (job, d) in done.into_iter().flatten() {
            slots[job] = Some(d);
        }
        let mut slots = slots.into_iter();
        shape
            .into_iter()
            .map(|(key, first, count)| DesignTable {
                fs,
                key,
                first,
                nodes: slots.by_ref().take(count).map(|d| d.expect("every node designed")).collect(),
            })
            .collect()
    }

    /// [`DesignTable::build_many`] of the distinct tables among `ps` (the tool that makes the shipped tables asks every
    /// string of every factory configuration, which share many).
    pub fn build_unique(fs: f64, ps: &[StringParams]) -> Vec<DesignTable> {
        let mut seen: Vec<TableKey> = Vec::new();
        let distinct: Vec<StringParams> = ps
            .iter()
            .filter(|p| {
                let key = Self::key_of(fs, p);
                let fresh = !seen.contains(&key);
                if fresh {
                    seen.push(key);
                }
                fresh
            })
            .copied()
            .collect();
        Self::build_many(fs, &distinct)
    }

    /// The distinct tables among `ps` at rate `fs`, each as its parameters and its node count (nothing is designed).
    pub fn distinct(fs: f64, ps: &[StringParams]) -> Vec<(StringParams, usize)> {
        let mut seen: Vec<TableKey> = Vec::new();
        let mut out = Vec::new();
        for p in ps {
            let key = Self::key_of(fs, p);
            if !seen.contains(&key) {
                out.push((*p, Self::span_of(&key).1));
                seen.push(key);
            }
        }
        out
    }

    /// The table of these parameters from the shipped bundle only (checked on load), `None` if it is not in it.
    pub fn shipped(fs: f64, p: &StringParams) -> Option<DesignTable> {
        table_store::load_shipped(&Self::key_of(fs, p))
    }

    /// The table as its stored bytes (exact bits): two tables are the same when these are.
    pub fn encoded(&self) -> Option<Vec<u8>> {
        table_store::encode(self)
    }

    /// Number of nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Makes ready the tables of all of a string set's strings at once ([`DesignTable::build_many`]), so that the
    /// strings' own `for_params` find them. Those already built are kept as they are. Like `for_params`, build time
    /// only. (Two threads asking for the same new table at the same moment would both build it; the first to finish
    /// keeps its table.)
    pub fn prefetch(fs: f64, ps: &[StringParams]) {
        let missing: Vec<StringParams> = {
            let cache = Self::cache().lock().unwrap_or_else(|e| e.into_inner());
            let mut seen: Vec<TableKey> = Vec::new();
            ps.iter()
                .filter(|p| {
                    let key = Self::key_of(fs, p);
                    let built = cache.iter().any(|(k, slot)| *k == key && slot.get().is_some());
                    let fresh = !built && !seen.contains(&key);
                    if fresh {
                        seen.push(key);
                    }
                    fresh
                })
                .copied()
                .collect()
        };
        // the stored ones first (shipped, or built before on this machine); the rest are built together
        let mut tables = Vec::new();
        let mut to_build = Vec::new();
        for p in missing {
            match table_store::load(&Self::key_of(fs, &p)) {
                Some(t) => tables.push(t),
                None => to_build.push(p),
            }
        }
        if !to_build.is_empty() {
            let built = Self::build_many(fs, &to_build);
            built.iter().for_each(table_store::save);
            tables.extend(built);
        }
        for table in tables {
            let slot = Self::slot(table.key);
            let _ = slot.set(Arc::new(table));
        }
        Self::trim_now();
    }

    fn cache() -> &'static Mutex<Vec<(TableKey, Slot)>> {
        static CACHE: Mutex<Vec<(TableKey, Slot)>> = Mutex::new(Vec::new());
        &CACHE
    }

    /// The cache's slot of `key` (made if there is none), most recently used last.
    fn slot(key: TableKey) -> Slot {
        let mut cache = Self::cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            let entry = cache.remove(i);
            let slot = Arc::clone(&entry.1);
            cache.push(entry);
            slot
        } else {
            let slot: Slot = Arc::new(std::sync::OnceLock::new());
            cache.push((key, Arc::clone(&slot)));
            Self::trim(&mut cache, TABLES_KEPT, TABLES_MAX_BYTES);
            slot
        }
    }

    /// The keys a table of `key` spans: the first node's and the node count. One key below the lowest pitch and one
    /// above the highest, so the nearest node of any pitch in range exists.
    fn span_of(key: &TableKey) -> (i32, usize) {
        let t = key.tuning;
        let lo = f64::from(key.min_pitch_hz).max(1.0);
        let cap = key.fs * MAX_PITCH_RATIO;
        let first = t.nearest_key(lo).0 - 1;
        let mut last = t.nearest_key(key.top_hz.max(lo)).0 + 1;
        while t.key_hz(last) > cap && last > first {
            last -= 1;
        }
        (first, (last - first + 1) as usize)
    }

    /// The table of these parameters from the shipped bundle or the folder of files, else built (and written to the
    /// folder). Build time only.
    fn stored_or_built(fs: f64, p: &StringParams) -> DesignTable {
        let key = Self::key_of(fs, p);
        table_store::load(&key).unwrap_or_else(|| {
            let t = Self::build(fs, p);
            table_store::save(&t);
            t
        })
    }

    /// Bytes this table holds.
    pub fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.nodes.capacity() * std::mem::size_of::<LoopDesign>()
    }

    /// Drops the least recently used entries until there are at most `count` and the built ones hold at most `bytes`
    /// (the newest entry always stays: it is being built or has just been).
    fn trim(cache: &mut Vec<(TableKey, Slot)>, count: usize, bytes: usize) {
        let held = |c: &Vec<(TableKey, Slot)>| c.iter().map(|(_, s)| s.get().map_or(0, |t| t.bytes())).sum::<usize>();
        while cache.len() > 1 && (cache.len() > count || held(cache) > bytes) {
            cache.remove(0);
        }
    }

    /// Applies the bounds again once a table is built (its size was not known when its slot was made).
    fn trim_now() {
        let mut cache = Self::cache().lock().unwrap_or_else(|e| e.into_inner());
        Self::trim(&mut cache, TABLES_KEPT, TABLES_MAX_BYTES);
    }

    /// The shared table of these parameters: the one built already (kept for the last [`TABLES_KEPT`] distinct
    /// parameter sets, whether a string still holds it or not: a note after a note, a change of technique or of any
    /// field of an instrument that rebuilds the strings, finds its tables again), else built now. One cache; the build
    /// (tens of designs of tens of milliseconds, on every core) runs outside its lock, once per key: a second caller of
    /// the same key waits for the first one's table, a caller of another key is not held up. Allocates and may build for
    /// a long time: call it at build time, never from the audio thread.
    pub fn for_params(fs: f64, p: &StringParams) -> Arc<DesignTable> {
        let slot = Self::slot(Self::key_of(fs, p));
        let table = Arc::clone(slot.get_or_init(|| Arc::new(Self::stored_or_built(fs, p))));
        Self::trim_now();
        table
    }

    /// True when this table was built for these parameters at this rate (the designs still apply).
    pub fn matches(&self, fs: f64, p: &StringParams) -> bool {
        let k = Self::key_of(fs, p);
        self.fs == fs
            && self.key.inharmonicity == k.inharmonicity
            && self.key.sections == k.sections
            && self.key.t60 == k.t60
            && self.key.min_pitch_hz == k.min_pitch_hz
            && self.key.tuning == k.tuning
    }

    /// The design of the node nearest `hz` and that node's pitch, or `None` outside the table's range (the
    /// caller then designs, which is slow).
    pub fn nearest(&self, hz: f64) -> Option<(&LoopDesign, f64)> {
        if !(hz > 0.0) {
            return None;
        }
        let (k, node_hz) = self.key.tuning.nearest_key(hz);
        let i = k - self.first;
        if i < 0 || i as usize >= self.nodes.len() {
            return None;
        }
        Some((&self.nodes[i as usize], node_hz.min(self.fs * MAX_PITCH_RATIO)))
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True when the table has no node (never, for a built one).
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// The section budget of a waveguide's design: none, or [`WAVEGUIDE_MAX_SECTIONS`].
fn waveguide_sections(p: &StringParams) -> usize {
    if p.sections == 0 { 0 } else { WAVEGUIDE_MAX_SECTIONS }
}

/// Per-round-trip loss the damper adds at full `damp(1)`: nepers per period of the fundamental.
fn damper_nepers(f1: f64, damped_t60: f64) -> f64 {
    LN_1000 / (damped_t60.max(0.005) * f1)
}

/// The fretted end's state: a smoothed gain, a unity-DC one-pole low-pass (the finger's flesh and the fret) and a
/// one-sided limiter (rattle). Bypassed exactly (bit for bit) while `on` is false.
#[derive(Debug)]
pub(super) struct FretEnd {
    on: bool,
    g: f32,
    a: f32,
    buzz: f32,
    gt: f32,
    at: f32,
    buzzt: f32,
    clear: f32,
    /// Displacement of the string a fret spacing from the fretted end (leaky integral of its velocity), tap units.
    disp: f32,
    pub(super) y: f32,
    /// Peak envelope of the wave arriving at the fret (decays over ~40 ms at 48 kHz).
    env: f32,
    /// Phase delay of the low-pass at the sounding pitch, samples (the loop is shortened by it).
    delay: f64,
}

impl FretEnd {
    pub(super) fn new() -> Self {
        Self {
            on: false,
            g: 1.0,
            a: 0.0,
            buzz: 0.0,
            gt: 1.0,
            at: 0.0,
            buzzt: 0.0,
            clear: f32::INFINITY,
            disp: 0.0,
            y: 0.0,
            env: 0.0,
            delay: 0.0,
        }
    }

    /// The finger's targets (smoothed inside).
    pub(super) fn set_target(&mut self, g: f32, a: f32, buzz: f32, clear: f32) {
        let off = g >= 1.0 && a == 0.0 && buzz == 0.0;
        if !off && !self.on {
            self.y = 0.0;
        }
        self.on = !off;
        self.gt = g;
        self.at = a;
        self.buzzt = buzz;
        self.clear = clear;
    }

    #[inline]
    pub(super) fn tick(&mut self, x: f32, vel: f32, pole: f32, gain: f32) -> f32 {
        self.disp = flush(self.disp * pole + vel * gain);
        self.env = (self.env * 0.9995).max(x.abs());
        let env = self.env;
        const K: f32 = 1.0 / 96.0;
        self.g += (self.gt - self.g) * K;
        self.a += (self.at - self.a) * K;
        self.buzz += (self.buzzt - self.buzz) * K;
        self.y = flush((1.0 - self.a) * x + self.a * self.y);
        let mut v = self.y;
        if self.buzz > 1e-4 {
            // the string meets the fret on one side only: the peak beyond the gap is returned at a quarter
            // (never more than arrived: passive), the gap shrinks with the rattle share
            // only while the excursion at the next frets exceeds the clearance, and by how far it does
            let e = self.disp;
            let over = if e > self.clear { ((e - self.clear) / self.clear).min(1.0) } else { 0.0 };
            // each hit on a fret also loses energy
            v *= 1.0 - 0.6 * self.buzz * over;
            let thr = env * (1.0 - 0.9 * self.buzz * over.min(1.0));
            if v > thr {
                v = thr + 0.25 * (v - thr);
            }
        }
        let out = self.g * v;
        if !self.on && (self.g - 1.0).abs() < 1e-6 && self.a < 1e-6 && self.buzz < 1e-4 {
            // settled back to bypass
            self.g = 1.0;
            self.a = 0.0;
            self.buzz = 0.0;
        }
        out
    }

    pub(super) fn settled_off(&self) -> bool {
        !self.on && self.g == 1.0 && self.a == 0.0 && self.buzz == 0.0
    }
}

/// A waveguide string, one element. See the module docs.
#[derive(Debug)]
pub struct Waveguide {
    fs: f64,
    p: StringParams,
    pitch: f64,
    design: LoopDesign,
    right: FractionalDelay,
    left: FractionalDelay,
    dr: f64,
    dl: f64,
    dr_step: f64,
    dl_step: f64,
    ramp: u32,
    wr: RailRead,
    wl: RailRead,
    disp: BiquadDispersion,
    loss: LossFilter,
    base_g: f32,
    damp: f32,
    drive: f32,
    env: f32,
    mot: f32,
    mot_pole: f32,
    mot_gain: f32,
    nut_gain: f32,
    fret: FretEnd,
    bridge_gain: f32,
    exc_age_r: f64,
    exc_age_l: f64,
    /// The excitation point's band-limited kernels on each rail (see [`PointKernel`]).
    exc_kr: PointKernel,
    exc_kl: PointKernel,
    pick_age_r: f64,
    pick_age_l: f64,
    /// Tap positions, samples of the bridge-side rail from the bridge (the string's physical place: fixed while the
    /// vibrating length changes, see `positions`).
    tap_d: [f64; MAX_TAPS],
    tap_age_r: [f64; MAX_TAPS],
    tap_age_l: [f64; MAX_TAPS],
    tap_disp: [f32; MAX_TAPS],
    tap_vel: [f32; MAX_TAPS],
    tap_count: usize,
    tap_pole: f32,
    tap_gain: f32,
    /// Consecutive ticks in which every signal of the loop and the outputs stayed below the sleep level.
    quiet_run: usize,
    /// The run that proves the rails (the whole delay, plus the filters' short memory) are silent.
    quiet_need: usize,
    /// Pitch the loop filters (loss, dispersion) were designed at; bends within [`BEND_RANGE`] keep them.
    design_hz: f64,
    /// Loop designs made at run time so far: only the fallbacks (a pitch outside the table, parameters changed by
    /// `retune` without a new table). Note-ons and bends look the design up and make none.
    design_calls: u32,
    /// The designs for every pitch of this string (shared; see [`DesignTable`]).
    table: Arc<DesignTable>,
    /// False once `retune` changed the filter parameters without a new table: designs are then made at run time.
    table_ok: bool,
    /// Current rail lengths in samples (glide with the bends) and their targets and per-sample steps.
    tau_now: [f64; 2],
    tau_target: [f64; 2],
    tau_step: [f64; 2],
    /// Read delays of the rails at the target pitch.
    read_target: [f64; 2],
    /// The rails' lengths at construction (the open string, samples): the physical scale of the excitation point,
    /// the pickup and the taps, which are fixed on the string and do not move when the vibrating length changes.
    ref_tau: [f64; 2],
    /// The horizontal plane (always allocated at construction, so enabling it never allocates), and whether it runs.
    pol: Option<Box<Plane>>,
    pol_on: bool,
    /// Cosine and sine of the bridge rotation between the planes.
    rot: (f32, f32),
    /// Cosine and sine of the pluck's angle between the planes.
    pluck: (f32, f32),
    /// Parallel resonators of the false beats (polarisations off) and the ratio of each tap's mode shape at each
    /// partial to the pickup's.
    beat: BeatBank,
    beat_tap: [[f32; BEAT_PARTIALS]; MAX_TAPS],
    /// The fretted end's neck absorber (dead spots) and the fret it is set for.
    absorber: EndAbsorber,
    fret_n: u8,
}

/// Taps of the excitation point's kernel.
const KERNEL_TAPS: usize = 8;
/// Taps before the point's sample (the kernel covers ages `floor(d) - 3 ..= floor(d) + 4`).
const KERNEL_BEFORE: usize = 3;
/// Phases of the kernel table over one sample of position (linear between them).
const KERNEL_PHASES: usize = 512;
/// Bandwidth of the point kernel, as a fraction of the Nyquist frequency. A force injected and read back through the
/// same band-limited kernel returns, in the same sample, the sum of the squares of the weights (about 0.708 for this
/// bandwidth and window, a little under the bandwidth itself because the window and the unit-sum normalisation take
/// some of the main lobe), and that sum varies by well under one per cent with the point's place between samples:
/// unlike the two-tap linear split, whose return swings between a half and one.
const KERNEL_BANDWIDTH: f64 = 0.8;
/// Kaiser shape of the kernel's window.
const KERNEL_BETA: f64 = 4.0;
/// Least distance of the excitation point from either rail's end, samples (kernel reach and a sample of read-ahead).
const EXC_MARGIN: f64 = 5.0;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        let h = x / (2.0 * k as f64);
        term *= h * h;
        sum += term;
    }
    sum
}

/// The kernel weights of every phase (`phase / KERNEL_PHASES` of a sample), made once: a Kaiser-windowed sinc of
/// `KERNEL_BANDWIDTH`, normalised to a sum of exactly 1 (a constant field reads and injects at unit gain).
fn kernel_table() -> &'static [[f32; KERNEL_TAPS]; KERNEL_PHASES + 1] {
    static TABLE: std::sync::OnceLock<Box<[[f32; KERNEL_TAPS]; KERNEL_PHASES + 1]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Box::new([[0.0f32; KERNEL_TAPS]; KERNEL_PHASES + 1]);
        let half = KERNEL_TAPS as f64 / 2.0;
        for (p, row) in t.iter_mut().enumerate() {
            let f = p as f64 / KERNEL_PHASES as f64;
            let mut w = [0.0f64; KERNEL_TAPS];
            for (k, wk) in w.iter_mut().enumerate() {
                let x = k as f64 - KERNEL_BEFORE as f64 - f;
                let sinc = if x == 0.0 {
                    1.0
                } else {
                    libm::sin(core::f64::consts::PI * KERNEL_BANDWIDTH * x)
                        / (core::f64::consts::PI * KERNEL_BANDWIDTH * x)
                };
                let r = (x / half).abs().min(1.0);
                *wk =
                    KERNEL_BANDWIDTH * sinc * bessel_i0(KERNEL_BETA * libm::sqrt(1.0 - r * r)) / bessel_i0(KERNEL_BETA);
            }
            let sum: f64 = w.iter().sum();
            for (o, wk) in row.iter_mut().zip(w) {
                *o = (wk / sum) as f32;
            }
        }
        t
    })
}

/// A point of a rail between two samples, as a band-limited kernel: the weights of the eight samples around it. The
/// same weights inject a force (the point's share of it into each sample) and read the field back, so the same-sample
/// admittance of the point (`power`, the sum of the squares) does not depend on where the point falls between the
/// samples, and the contact the exciters solve against it is the same at every sample rate.
#[derive(Clone, Copy, Debug)]
struct PointKernel {
    /// Age of the first tap, samples.
    base: usize,
    w: [f32; KERNEL_TAPS],
}

impl PointKernel {
    /// The kernel of the point `age` samples old (`age >= KERNEL_BEFORE + 1`).
    fn at(age: f64) -> Self {
        let age = age.max(KERNEL_BEFORE as f64 + 1.0);
        let i = age as usize;
        let x = (age - i as f64) * KERNEL_PHASES as f64;
        let p = (x as usize).min(KERNEL_PHASES - 1);
        let t = (x - p as f64) as f32;
        let tab = kernel_table();
        let mut w = [0.0f32; KERNEL_TAPS];
        for k in 0..KERNEL_TAPS {
            w[k] = tab[p][k] + (tab[p + 1][k] - tab[p][k]) * t;
        }
        Self { base: i - KERNEL_BEFORE, w }
    }

    /// Sum of the squares of the weights.
    fn power(&self) -> f32 {
        self.w.iter().map(|v| v * v).sum()
    }

    /// The field at the point `ahead` samples later than the rail now stands (the rail's samples are that much older
    /// by then).
    #[inline]
    fn read(&self, rail: &FractionalDelay, ahead: usize) -> f32 {
        let b = self.base - ahead;
        let mut acc = 0.0;
        for (k, w) in self.w.iter().enumerate() {
            acc += w * rail.tap(b + k);
        }
        acc
    }

    /// Inject `x` through the kernel.
    #[inline]
    fn add(&self, rail: &mut FractionalDelay, x: f32) {
        // the weights and the base index are fixed when the position changes (`at`): whole slots, no fractional split
        for (k, w) in self.w.iter().enumerate() {
            rail.add_tap(self.base + k, x * w);
        }
    }
}

/// The most the second plane's rails may differ from the first's, samples (the injection ages keep clear of the
/// rail ends by 3).
const PLANE_MAX_OFFSET: f64 = 2.5;

/// Bends up to this many semitones (either way) from the designed pitch keep the loop's filters as designed; the
/// rail lengths and reads move with the pitch, the filter phases are evaluated at the new pitch.
const BEND_RANGE: f64 = 2.0;

impl Waveguide {
    /// The loop design in use (fit quality, delays).
    pub fn design(&self) -> &LoopDesign {
        &self.design
    }

    /// The sounding fundamental in Hz.
    pub fn pitch_hz(&self) -> f64 {
        self.pitch
    }

    /// True once the string has decayed to nothing (the voice can be reclaimed).
    pub fn is_silent(&self) -> bool {
        self.env < 1e-9
    }

    /// Sum of squares of the two rails (a measure of the energy in the string, for tests and voice management).
    pub fn rail_energy(&self) -> f64 {
        // the samples each rail holds now (its current length), with the rails' energy gains
        let (lr, ll) = (self.tau_now[0] as usize + 8, self.tau_now[1] as usize + 8);
        let mut e = 0.0f64;
        for n in 0..lr.min(self.right.max_delay()) {
            let a = f64::from(self.right.tap(n));
            e += a * a;
        }
        for n in 0..ll.min(self.left.max_delay()) {
            let b = f64::from(self.left.tap(n));
            e += b * b;
        }
        if let (Some(pl), true) = (self.pol.as_deref(), self.pol_on) {
            for n in 0..lr.min(pl.right.max_delay()) {
                let a = f64::from(pl.right.tap(n));
                e += a * a;
            }
            for n in 0..ll.min(pl.left.max_delay()) {
                let b = f64::from(pl.left.tap(n));
                e += b * b;
            }
        }
        e
    }

    /// Velocity of the string at a fraction `x` of its length from the bridge.
    pub fn velocity_at(&self, x: f32) -> f32 {
        let x = f64::from(x).clamp(0.0, 1.0);
        let lr = self.tau_now[0];
        let ll = self.tau_now[1];
        self.right.read_linear(lr * (1.0 - x)) + self.left.read_linear(ll * x)
    }

    /// The contact point's state for the exciter's force of the next [`tick`](Stage::tick). Computed from the
    /// rails as they stand (after the last tick, after any retune), so it is exact for that tick: the contact
    /// reads of the next tick are the rails one sample older, at one sample less of age, and nothing else
    /// touches them before the injection. No bookkeeping of past injections is needed.
    pub fn contact_state(&self) -> ContactState {
        let (kr, kl) = (&self.exc_kr, &self.exc_kl);
        let mut free = kr.read(&self.right, 1) + kl.read(&self.left, 1);
        if let (Some(pl), true) = (self.pol.as_deref(), self.pol_on) {
            // the pluck's force splits between the planes, the contact reads the same mix back
            let fh = kr.read(&pl.right, 1) + kl.read(&pl.left, 1);
            free = self.pluck.0 * free + self.pluck.1 * fh;
        }
        // same-sample read-back: each rail gets half the force through its kernel and the contact reads the same
        // kernel back, so a rail returns half of the kernel's sum of squares of it. The kernel is band-limited, so
        // that sum is the same (the kernel's bandwidth) wherever the point falls in the sample grid. With two planes
        // the read-back is the same: the force splits cos, sin and the contact reads cos, sin
        let coupling = 0.5 * (kr.power() + kl.power());
        ContactState { free_velocity: free, coupling }
    }

    /// Displacement a fret spacing from the fretted end (tap units): what the rattle is gated by.
    pub fn fret_excursion(&self) -> f32 {
        self.fret.disp
    }

    /// Finger or fret termination at the nut end: reflection `-1 .. 0` (magnitude is the share of the wave
    /// that comes back); `-1` rigid.
    pub fn set_nut_reflection(&mut self, r: f32) {
        self.nut_gain = r.clamp(-1.0, 0.0);
    }

    /// Rail lengths and targets of a pitch from the loop's filters (the phase condition of `design_loop`, solved
    /// with the filters as they stand: the loss and dispersion phases at `hz`, no fit). `(tau, read)`.
    fn loop_targets(fs: f64, hz: f64, d: &LoopDesign) -> ([f64; 2], [f64; 2]) {
        let w1 = TWO_PI * hz / fs;
        let p1 = fs / hz;
        let offsets = [0.0, 1.0];
        let tau_filters = d.loss.phase_delay(w1) + d.biquad.phase_delay(w1);
        let l_target = (p1 - tau_filters).max(MIN_RAIL * d.lines as f64);
        let mut tau = [0.0f64; 2];
        let mut read = [1.0f64; 2];
        for i in 0..2 {
            tau[i] = l_target / d.lines.max(1) as f64;
            read[i] = (tau[i] - offsets[i]).max(1.0);
        }
        (tau, read)
    }

    /// The excitation, pickup and tap ages. They sit at a fixed distance from the bridge (`ref_tau` scale: the
    /// open string), so a fretted note (a shorter vibrating length) keeps the pickup at its physical place and the
    /// injection point does not slide along the rails during a glide (which pumps energy into the string). The
    /// length change is all on the nut side. The bridge-side rail's age is the distance from the bridge; the other
    /// rail's age is the rest of its length.
    fn positions(&mut self) {
        let lr = self.tau_now[0];
        let ll = self.tau_now[1];
        let hi = lr.min(ll) - 4.0;
        let at = |d: f64| {
            let d = d.clamp(3.0, hi);
            (d, lr - d)
        };
        let scale = self.ref_tau[1];
        // the excitation kernel reaches three samples either side of the point and one more, and one more again for
        // the read of the next sample: the point keeps that clear of both rail ends
        let d =
            (f64::from(self.p.excite_pos) * scale).clamp(EXC_MARGIN, (lr.min(ll) - EXC_MARGIN - 2.0).max(EXC_MARGIN));
        let (le, re) = (d, lr - d);
        self.exc_age_l = le;
        self.exc_age_r = re;
        self.exc_kl = PointKernel::at(le);
        self.exc_kr = PointKernel::at(re);
        let (lp, rp) = at(f64::from(self.p.pickup_pos) * scale);
        self.pick_age_l = lp;
        self.pick_age_r = rp;
        for i in 0..self.tap_count {
            let (lt, rt) = at(self.tap_d[i]);
            self.tap_age_l[i] = lt;
            self.tap_age_r[i] = rt;
        }
    }

    /// One sample of the re-termination glide: the rails' read delays and lengths step to the target. Called at the
    /// end of every tick, so the state between two ticks (what the exciter's contact state is read from) is the
    /// state of the next tick.
    fn advance_glide(&mut self) {
        if self.ramp == 0 {
            return;
        }
        self.dr += self.dr_step;
        self.dl += self.dl_step;
        for i in 0..2 {
            self.tau_now[i] += self.tau_step[i];
        }
        self.ramp -= 1;
        if self.ramp == 0 {
            self.dr = self.read_target[0];
            self.dl = self.read_target[1];
            self.tau_now = self.tau_target;
        }
        self.wr.set(self.dr);
        self.wl.set(self.dl);
        self.sync_plane_weights();
        self.positions();
    }

    /// The horizontal plane's read weights follow the vertical's by a constant offset.
    fn sync_plane_weights(&mut self) {
        if let (Some(pl), true) = (self.pol.as_deref_mut(), self.pol_on) {
            pl.wr.set_fundamental(self.wr.fundamental());
            pl.wl.set_fundamental(self.wl.fundamental());
            pl.wr.set((self.dr + pl.read_off[0]).max(1.0));
            pl.wl.set((self.dl + pl.read_off[1]).max(1.0));
        }
    }

    /// Velocity gain of a rail read whose delay changes by `step` samples per sample (a termination that moves: the
    /// fret sliding). The rail holds a displacement shape that a moving end returns unchanged but stretched in time;
    /// the read takes input time `n - D(n)`, which advances `1 - step` per output sample, so the velocity (the shape's
    /// time derivative) is the stored one times `1 - step`: exactly, not an approximation. A bare time-varying delay
    /// keeps the velocity and so pumps energy into the string as it lengthens (the wave's duration grows with its
    /// height unchanged) and takes it out as it shortens; with this gain a receding fret costs the wave energy and an
    /// advancing one gives it (the adiabatic rule, energy following frequency).
    #[inline]
    fn doppler(&self, step: f64) -> f32 {
        if self.ramp == 0 { 1.0 } else { (1.0 - step).clamp(0.0, 2.0) as f32 }
    }

    fn apply_damp_gain(&mut self) {
        let n = damper_nepers(self.pitch, f64::from(self.p.damped_t60_s));
        let g = f64::from(self.base_g) * libm::exp(-f64::from(self.damp) * n);
        self.loss.set_gain_target(g as f32);
        if let Some(pl) = self.pol.as_deref_mut() {
            pl.loss.set_gain_target(g as f32 * self.p.polarisation.loss_scale.clamp(0.0, 1.0));
        }
    }

    /// Set the fret the string is pressed at (0 = open), for the neck dead-spot table. Control rate.
    pub fn set_fret(&mut self, fret: u8) {
        self.fret_n = fret;
        self.absorber.set(self.p.dead_spots, fret, self.fs);
        if let Some(pl) = self.pol.as_deref_mut() {
            pl.absorber.set(self.p.dead_spots, fret, self.fs);
        }
    }

    /// True while the horizontal plane runs.
    pub fn polarisations_on(&self) -> bool {
        self.pol_on
    }

    /// Pitch of the second plane relative to the first and the rotation at the bridge now, `(cents, coupling)`:
    /// the polarisation parameters plus the false beats of the string's age.
    pub fn plane_detune_and_coupling(&self) -> (f32, f32) {
        let g = self.p.age_law.beat_gate(self.p.age);
        let pp = &self.p.polarisation;
        (
            pp.detune_cents + self.p.age_law.beat_cents * g,
            (pp.coupling + self.p.age_law.coupling_max * g).clamp(0.0, 0.5),
        )
    }

    /// Horizontal plane: offsets of its rails against the first's for the pitch `hz` (the first's `tau`, `read`).
    fn plane_offsets(&self, hz: f64) -> ([f64; 2], [f64; 2]) {
        let (cents, _) = self.plane_detune_and_coupling();
        let (t1, r1) = Self::loop_targets(self.fs, hz, &self.design);
        let big = t1[0].max(t1[1]).max(1.0);
        let lim = 1731.2 * PLANE_MAX_OFFSET / big;
        let cents = f64::from(cents).clamp(-20.0, 20.0).clamp(-lim, lim);
        let hz_h = hz * libm::pow(2.0, cents / 1200.0);
        let (t1h, r1h) = Self::loop_targets(self.fs, hz_h, &self.design);
        ([t1h[0] - t1[0], t1h[1] - t1[1]], [r1h[0] - r1[0], r1h[1] - r1[1]])
    }

    /// Everything the polarisations and the false beats derive from the parameters and the pitch: the second
    /// plane (preallocated at construction), its offsets, the bridge rotation and the pluck split, the
    /// beat bank and its tap ratios. Control rate.
    fn retarget_planes(&mut self, hz: f64) {
        let pp = self.p.polarisation;
        let want = pp.enabled;
        if want != self.pol_on {
            let (g, a, bz, cl) = (self.fret.gt, self.fret.at, self.fret.buzzt, self.fret.clear);
            if let Some(pl) = self.pol.as_deref_mut() {
                pl.clear();
                pl.fret.set_target(g, a, bz, cl);
                pl.absorber.set(self.p.dead_spots, self.fret_n, self.fs);
            }
            self.pol_on = want;
        }
        if self.pol_on {
            let (_, eps) = self.plane_detune_and_coupling();
            let eps = eps.clamp(0.0, 0.5);
            self.rot = (libm::sqrtf(1.0 - eps * eps), eps);
            let th = pp.pluck_h.clamp(0.0, 1.0) * core::f32::consts::FRAC_PI_2;
            self.pluck = if th == 0.0 { (1.0, 0.0) } else { (libm::cosf(th), libm::sinf(th)) };
            let (to, ro) = self.plane_offsets(hz);
            let bs = pp.bridge_scale.clamp(0.0, 1.0);
            let (design, fs, bridge) = (self.design, self.fs, self.bridge_gain);
            if let Some(pl) = self.pol.as_deref_mut() {
                pl.tau_off = to;
                pl.read_off = ro;
                pl.bridge_gain = bridge * bs;
                pl.disp.set(&design.biquad);
                pl.loss.set(&design.loss, fs);
            }
            self.beat.design(self.fs, hz, 0.0, 0.0, 0.0, &self.p.t60);
        } else {
            let g = self.p.age_law.beat_gate(self.p.age);
            let depth = self.p.age_law.beat_depth * g;
            self.beat.design(
                self.fs,
                hz,
                f64::from(self.p.inharmonicity),
                self.p.age_law.beat_cents * g,
                depth,
                &self.p.t60,
            );
        }
        self.sync_plane_weights();
    }

    /// Ratio of each beat resonator's mode shape at each tap to its shape at the pickup (`sin(k pi x)`, the
    /// resonators are fed and read at the pickup).
    fn beat_ratios(&mut self) {
        if !self.beat.is_on() {
            return;
        }
        let lr = self.tau_now[0].max(8.0);
        let scale = self.ref_tau[1];
        let frac = |d: f64| (d.clamp(3.0, lr - 3.0) / lr) as f32;
        let xp = frac(f64::from(self.p.pickup_pos) * scale);
        for i in 0..self.tap_count {
            let xt = frac(self.tap_d[i]);
            for j in 0..self.beat.len() {
                let k = f32::from(self.beat.order[j]);
                let sp = libm::sinf(k * core::f32::consts::PI * xp);
                let st = libm::sinf(k * core::f32::consts::PI * xt);
                let den = if sp < 0.0 { -sp.abs().max(0.25) } else { sp.max(0.25) };
                self.beat_tap[i][j] = (st / den).clamp(-4.0, 4.0);
            }
        }
    }

    /// Re-terminate at `hz` with an explicit glide time (seconds); 0 jumps. A bend within [`BEND_RANGE`] of the
    /// designed pitch makes no design: see [`set_pitch`](Resonator::set_pitch).
    pub fn retermination(&mut self, hz: f32, glide_s: f32) {
        self.retermination_with(hz, glide_s, false);
    }

    /// Take the table of `fresh` (a string of the same kind built off the audio thread for the new parameters) and
    /// leave this string's old table in it, to be dropped off the audio thread with `fresh`. Follow with `retune`
    /// of the new parameters, which then designs nothing.
    pub fn swap_design(&mut self, fresh: &mut Waveguide) {
        std::mem::swap(&mut self.table, &mut fresh.table);
    }

    /// The design table in use.
    pub fn table(&self) -> &Arc<DesignTable> {
        &self.table
    }

    /// Retune to new parameters with their prebuilt table (`DesignTable::for_params`, made off the audio thread):
    /// no design, no allocation. Returns the old table so the caller drops it off the audio thread.
    pub fn retune_with_table(&mut self, p: &StringParams, table: Arc<DesignTable>) -> Arc<DesignTable> {
        let old = std::mem::replace(&mut self.table, table);
        self.retune(p, SampleRate::new(self.fs as f32));
        old
    }

    /// Number of loop designs made at run time so far: only fallbacks (a pitch outside the table; parameters
    /// changed by `retune` without a new table). Note-ons, bends and re-terminations within the table make none.
    pub fn design_calls(&self) -> u32 {
        self.design_calls
    }

    fn retermination_with(&mut self, hz: f32, glide_s: f32, force_design: bool) {
        let fs = self.fs;
        let hz_set = f64::from(hz).clamp(f64::from(self.p.min_pitch_hz), fs * MAX_PITCH_RATIO);
        // string creep: the age lowers the sounding pitch, the nominal pitch is kept (a retune does not compound it)
        let trim = self.p.age_law.pitch_ratio(self.p.age);
        let hz_play = if trim == 1.0 { hz_set } else { hz_set * trim };
        // the fretted end's low-pass adds phase delay at the fundamental: the rails are shortened by it so the
        // string sounds at the pitch asked for
        let hz = (fs / (fs / hz_play - self.fret.delay).max(4.0))
            .clamp(f64::from(self.p.min_pitch_hz), fs * MAX_PITCH_RATIO);
        // within the bend range, in semitones
        let near = (hz / self.design_hz).log2().abs() * 12.0 <= BEND_RANGE;
        if force_design || !near {
            let from_table = if self.table_ok { self.table.nearest(hz) } else { None };
            let (d, at) = match from_table {
                Some((d, node_hz)) => (*d, node_hz),
                None => {
                    // outside the table, or its parameters are gone: the slow path, counted
                    self.design_calls = self.design_calls.wrapping_add(1);
                    let d = design_loop_biquad(
                        fs,
                        hz,
                        f64::from(self.p.inharmonicity),
                        waveguide_sections(&self.p),
                        &self.p.t60,
                        &[0.0, 1.0],
                    );
                    (d, hz)
                }
            };
            self.disp.set(&d.biquad);
            self.loss.set(&d.loss, fs);
            self.base_g = d.loss.g as f32;
            self.design = d;
            self.design_hz = at;
        }
        // the design's own lengths and reads at its pitch, moved by the pitch-dependent part of the phase condition:
        // at the designed pitch this is the design exactly (a note-on sounds as designed), and a bend starts with no jump
        let (t0, r0) = Self::loop_targets(fs, self.design_hz, &self.design);
        let (t1, r1) = Self::loop_targets(fs, hz, &self.design);
        let tau = [self.design.tau_eff[0] + t1[0] - t0[0], self.design.tau_eff[1] + t1[1] - t0[1]];
        let read = [self.design.read_delay[0] + r1[0] - r0[0], self.design.read_delay[1] + r1[1] - r0[1]];
        self.pitch = hz_set;
        self.wr.set_fundamental(TWO_PI * hz / fs);
        self.wl.set_fundamental(TWO_PI * hz / fs);
        self.mot_gain = (TWO_PI * hz / fs) as f32;
        self.mot_pole = libm::exp(-TWO_PI * hz / fs / 8.0) as f32;
        self.tap_pole = libm::exp(-TWO_PI * hz / fs / 16.0) as f32;
        self.retarget_planes(hz);
        self.apply_damp_gain();
        self.tau_target = tau;
        self.read_target = read;
        self.quiet_run = 0;
        self.quiet_need = 2 * (tau[0] + tau[1]) as usize + 64;
        let glide = (f64::from(glide_s) * fs) as u32;
        if self.env > 1e-5 && glide > 1 {
            let g = f64::from(glide);
            self.ramp = glide;
            self.dr_step = (read[0] - self.dr) / g;
            self.dl_step = (read[1] - self.dl) / g;
            for i in 0..2 {
                self.tau_step[i] = (tau[i] - self.tau_now[i]) / g;
            }
        } else {
            self.ramp = 0;
            self.dr = read[0];
            self.dl = read[1];
            self.tau_now = tau;
            self.wr.set(self.dr);
            self.wl.set(self.dl);
        }
        self.sync_plane_weights();
        self.positions();
        self.beat_ratios();
    }
}

impl Stage for Waveguide {
    type Params = StringParams;

    fn new(p: &StringParams, rate: SampleRate) -> Self {
        let fs = rate.hz_f64();
        let min = f64::from(p.min_pitch_hz).max(1.0);
        let cap = (fs / min) as usize / 2 + 16;
        let table = DesignTable::for_params(fs, p);
        let (design, design_hz) = match table.nearest(f64::from(p.pitch_hz)) {
            Some((d, node_hz)) => (*d, node_hz),
            None => (
                design_loop_biquad(
                    fs,
                    f64::from(p.pitch_hz),
                    f64::from(p.inharmonicity),
                    waveguide_sections(p),
                    &p.t60,
                    &[0.0, 1.0],
                ),
                f64::from(p.pitch_hz),
            ),
        };
        let mut w = Self {
            fs,
            p: *p,
            pitch: f64::from(p.pitch_hz),
            design,
            right: FractionalDelay::new(cap),
            left: FractionalDelay::new(cap),
            dr: 1.0,
            dl: 1.0,
            dr_step: 0.0,
            dl_step: 0.0,
            ramp: 0,
            wr: RailRead::new(TWO_PI * f64::from(p.pitch_hz) / fs, 1.0),
            wl: RailRead::new(TWO_PI * f64::from(p.pitch_hz) / fs, 1.0),
            disp: BiquadDispersion::new(&design.biquad),
            loss: LossFilter::new(&design.loss, fs),
            base_g: design.loss.g as f32,
            damp: 0.0,
            drive: 0.0,
            env: 0.0,
            mot: 0.0,
            mot_pole: 0.0,
            mot_gain: 0.0,
            nut_gain: p.nut_reflection.clamp(-1.0, 0.0),
            fret: FretEnd::new(),
            bridge_gain: p.bridge_reflection.clamp(-1.0, 0.0),
            exc_age_r: 0.0,
            exc_age_l: 0.0,
            exc_kr: PointKernel::at(4.0),
            exc_kl: PointKernel::at(4.0),
            pick_age_r: 0.0,
            pick_age_l: 0.0,
            tap_d: [0.0; MAX_TAPS],
            tap_age_r: [0.0; MAX_TAPS],
            tap_age_l: [0.0; MAX_TAPS],
            tap_disp: [0.0; MAX_TAPS],
            tap_vel: [0.0; MAX_TAPS],
            tap_count: 0,
            tap_pole: 0.0,
            tap_gain: (1.0 / fs) as f32,
            quiet_run: 0,
            quiet_need: 0,
            design_hz,
            design_calls: 0,
            table,
            table_ok: true,
            tau_now: design.tau_eff,
            tau_target: design.tau_eff,
            tau_step: [0.0; 2],
            read_target: design.read_delay,
            ref_tau: design.tau_eff,
            // the second plane's rails are always allocated here: enabling the polarisations later only flips a flag
            pol: Some(Box::new(Plane::new(&design, fs, cap + 64))),
            pol_on: false,
            rot: (1.0, 0.0),
            pluck: (1.0, 0.0),
            beat: BeatBank::off(),
            beat_tap: [[0.0; BEAT_PARTIALS]; MAX_TAPS],
            absorber: EndAbsorber::off(),
            fret_n: 0,
        };
        w.retermination(p.pitch_hz, 0.0);
        w.absorber.set(p.dead_spots, 0, fs);
        w
    }

    fn retune(&mut self, p: &StringParams, _rate: SampleRate) {
        self.p = *p;
        self.nut_gain = p.nut_reflection.clamp(-1.0, 0.0);
        self.bridge_gain = p.bridge_reflection.clamp(-1.0, 0.0);
        let glide = p.glide_s;
        // new parameters change the filters: the design comes from the table when it was built for them; if not, a
        // full design at run time (counted): the model should hand over a new table first (`retune_with_table`)
        self.table_ok = self.table.matches(self.fs, p);
        self.retermination_with(self.pitch as f32, glide, true);
        let n = self.fret_n;
        self.set_fret(n);
    }

    fn reset(&mut self) {
        self.right.clear();
        self.left.clear();
        self.disp.reset();
        self.loss.reset();
        self.fret.y = 0.0;
        self.absorber.reset();
        self.beat.reset();
        if let Some(pl) = self.pol.as_deref_mut() {
            pl.clear();
        }
        self.drive = 0.0;
        self.env = 0.0;
        self.mot = 0.0;
        self.tap_disp = [0.0; MAX_TAPS];
        self.tap_vel = [0.0; MAX_TAPS];
        self.ramp = 0;
        self.quiet_run = 0;
        self.dr = self.read_target[0];
        self.dl = self.read_target[1];
        self.tau_now = self.tau_target;
        self.wr.set(self.dr);
        self.wl.set(self.dl);
        self.wr.clear();
        self.wl.clear();
        self.sync_plane_weights();
        self.positions();
    }

    /// Asleep-able once a whole loop delay (and more) has passed with every signal below the sleep level: the
    /// rails then hold nothing above it, and the filters, which remember only a few samples, hold nothing either.
    /// A note wakes it (any new force, or the chain's `reset`, which starts a clean run).
    fn is_quiet(&self) -> bool {
        self.quiet_run >= self.quiet_need && self.drive == 0.0 && self.ramp == 0
    }
}

impl Resonator for Waveguide {
    fn swap_design(&mut self, fresh: &mut Self) {
        Waveguide::swap_design(self, fresh);
    }

    fn exact_contact(&self) -> Option<ContactState> {
        Some(self.contact_state())
    }

    fn set_pitch(&mut self, hz: f32) {
        let glide = self.p.glide_s;
        self.retermination(hz, glide);
    }

    fn set_fret_contact(&mut self, c: &FretContact) {
        let g = if c.gain.is_finite() { c.gain.clamp(0.0, 1.0) } else { 1.0 };
        let nyq_part = 0.45 * self.fs as f32;
        let a = if c.cutoff_hz.is_finite() && c.cutoff_hz < nyq_part {
            libm::exp(-TWO_PI * f64::from(c.cutoff_hz.max(20.0)) / self.fs) as f32
        } else {
            0.0
        };
        let buzz = if c.buzz.is_finite() { c.buzz.clamp(0.0, 1.0) } else { 0.0 };
        let clear = if c.clearance > 0.0 { c.clearance } else { f32::INFINITY };
        self.fret.set_target(g, a, buzz, clear);
        if let Some(pl) = self.pol.as_deref_mut() {
            pl.fret.set_target(g, a, buzz, clear);
        }
        let f = &mut self.fret;
        let w = TWO_PI * self.pitch / self.fs;
        let delay = if a > 0.0 {
            let a = f64::from(a);
            libm::atan2(a * libm::sin(w), 1.0 - a * libm::cos(w)) / w
        } else {
            0.0
        };
        if (delay - f.delay).abs() > 0.02 {
            f.delay = delay;
            let (hz, glide) = (self.pitch as f32, self.p.glide_s);
            self.retermination(hz, glide);
        }
    }

    fn damp(&mut self, amount: f32) {
        self.damp = amount.clamp(0.0, 1.0);
        self.apply_damp_gain();
    }

    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        let force_in = if force_in.is_finite() { force_in } else { 0.0 };
        let dop_l = self.doppler(self.dl_step);
        let dop_r = self.doppler(self.dr_step);
        let two = self.pol_on && self.pol.is_some();
        // nut end: left rail out -> dispersion -> loss -> reflection -> right rail in
        let b = dop_l * self.wl.read(&self.left);
        let d = self.disp.tick(b);
        let lo = self.loss.tick(d);
        let lo = if self.fret.settled_off() {
            self.fret.y = lo;
            lo
        } else {
            // string velocity a fret spacing (1/18 of the length) from the fretted end: where it clears the next frets
            let lr = self.tau_now[0];
            let d = (lr * (1.0 - 1.0 / 18.0)).clamp(3.0, lr.min(self.tau_now[1]) - 4.0);
            let vel = self.right.read_linear(lr - d) + self.left.read_linear(d);
            self.fret.tick(lo, vel, self.tap_pole, self.tap_gain)
        };
        let lo = if self.absorber.is_on() { self.absorber.tick(lo) } else { lo };
        let c = flush(self.nut_gain * lo);
        if !c.is_finite() {
            self.reset();
            return ResonatorOut::default();
        }
        self.right.write(c);
        // the second plane's nut end
        let mut bh = 0.0f32;
        if two && let Some(pl) = self.pol.as_deref_mut() {
            bh = dop_l * pl.wl.read(&pl.left);
            let dh = pl.disp.tick(bh);
            let loh = pl.loss.tick(dh);
            let loh = if pl.fret.settled_off() {
                pl.fret.y = loh;
                loh
            } else {
                let lr = self.tau_now[0];
                let d = (lr * (1.0 - 1.0 / 18.0)).clamp(3.0, lr.min(self.tau_now[1]) - 4.0);
                let vel = pl.right.read_linear(lr - d) + pl.left.read_linear(d);
                pl.fret.tick(loh, vel, self.tap_pole, self.tap_gain)
            };
            let loh = if pl.absorber.is_on() { pl.absorber.tick(loh) } else { loh };
            let ch = flush(self.nut_gain * loh);
            pl.right.write(if ch.is_finite() { ch } else { 0.0 });
        }
        // bridge end
        let a = dop_r * self.wr.read(&self.right);
        let mut ah = 0.0f32;
        let bridge_force;
        if two && let Some(pl) = self.pol.as_deref_mut() {
            ah = dop_r * pl.wr.read(&pl.right);
            // the bridge couples the planes by a rotation (energy-preserving), then each reflects with its own gain
            let (cr, sr) = self.rot;
            let mv = cr * a + sr * ah;
            let mh = cr * ah - sr * a;
            let vl = flush(self.bridge_gain * mv + self.drive);
            self.drive = 0.0;
            self.left.write(vl);
            pl.left.write(flush(pl.bridge_gain * mh));
            bridge_force = a - self.bridge_gain * mv;
        } else {
            let vl = flush(self.bridge_gain * a + self.drive);
            self.drive = 0.0;
            self.left.write(vl);
            bridge_force = a - self.bridge_gain * a;
        }
        // excitation, then what the contact and the pickup see
        let contact;
        let (kr, kl) = (self.exc_kr, self.exc_kl);
        if two && let Some(pl) = self.pol.as_deref_mut() {
            if force_in != 0.0 {
                let (fv, fh) = (self.pluck.0 * force_in, self.pluck.1 * force_in);
                kr.add(&mut self.right, 0.5 * fv);
                kl.add(&mut self.left, 0.5 * fv);
                kr.add(&mut pl.right, 0.5 * fh);
                kl.add(&mut pl.left, 0.5 * fh);
            }
            let cv = kr.read(&self.right, 0) + kl.read(&self.left, 0);
            let ch = kr.read(&pl.right, 0) + kl.read(&pl.left, 0);
            contact = self.pluck.0 * cv + self.pluck.1 * ch;
        } else {
            if force_in != 0.0 {
                kr.add(&mut self.right, 0.5 * force_in);
                kl.add(&mut self.left, 0.5 * force_in);
            }
            contact = kr.read(&self.right, 0) + kl.read(&self.left, 0);
        }
        let mut pick_v = self.right.read_linear(self.pick_age_r) + self.left.read_linear(self.pick_age_l);
        if two && let Some(pl) = self.pol.as_deref() {
            let rh = self.p.polarisation.read_h;
            if rh > 0.0 {
                let ph = pl.right.read_linear(self.pick_age_r) + pl.left.read_linear(self.pick_age_l);
                pick_v += rh.min(1.0) * (ph - pick_v);
            }
        }
        let mut beat_loud = false;
        if self.beat.is_on() {
            pick_v += self.beat.tick(pick_v);
            beat_loud = !self.beat.is_quiet(crate::chain::SLEEP_LEVEL);
        }
        self.mot = flush(self.mot * self.mot_pole + pick_v * self.mot_gain);
        let level = crate::chain::SLEEP_LEVEL;
        let mut loud =
            beat_loud || [b, d, lo, a, force_in, contact, pick_v, self.mot, bh, ah].iter().any(|v| v.abs() >= level);
        for i in 0..self.tap_count {
            let mut v = self.right.read_linear(self.tap_age_r[i]) + self.left.read_linear(self.tap_age_l[i]);
            if self.beat.is_on() {
                for j in 0..self.beat.len() {
                    v += self.beat.out[j] * self.beat_tap[i][j];
                }
            }
            self.tap_vel[i] = v;
            self.tap_disp[i] = flush(self.tap_disp[i] * self.tap_pole + v * self.tap_gain);
            loud |= v.abs() >= level || self.tap_disp[i].abs() >= level;
            if two && let Some(pl) = self.pol.as_deref_mut() {
                let vh = pl.right.read_linear(self.tap_age_r[i]) + pl.left.read_linear(self.tap_age_l[i]);
                pl.tap_vel[i] = vh;
                pl.tap_disp[i] = flush(pl.tap_disp[i] * self.tap_pole + vh * self.tap_gain);
                loud |= vh.abs() >= level || pl.tap_disp[i].abs() >= level;
            }
        }
        self.quiet_run = if loud { 0 } else { self.quiet_run.saturating_add(1) };
        self.env = (self.env * 0.9998).max(a.abs()).max(ah.abs()).max(force_in.abs());
        // the glide moves the rails for the next sample: it is applied after this sample's reads, so the contact
        // state the exciter takes before the next tick (`contact_state`) is at the very ages that tick will use
        self.advance_glide();
        ResonatorOut { bridge_force, contact_velocity: contact, motion: self.mot }
    }

    fn drive(&mut self, force: f32) {
        self.drive += 0.5 * force;
    }

    /// Taps in metres from the bridge (fractions of `length_m`). Each reads the sum of the two travelling waves
    /// there, linearly interpolated, and integrates it (a leaky integrator with its corner at a sixteenth of the
    /// fundamental) to the displacement, in the units of the string's force input divided by the rate. A tap at
    /// `L/4` therefore sees no 4th or 8th harmonic. Needs `length_m > 0`.
    fn set_taps(&mut self, positions_m: &[f32]) {
        let n = positions_m.len().min(MAX_TAPS);
        let len = f64::from(self.p.length_m).max(1e-3);
        let scale = self.ref_tau[1] / len;
        for i in 0..n {
            self.tap_d[i] = f64::from(positions_m[i]).max(0.0) * scale;
        }
        self.tap_count = n;
        self.positions();
        self.beat_ratios();
    }

    /// Single polarisation (the default): the horizontal displacement and motion are zero. With
    /// `polarisation.enabled` they are the second plane's taps.
    fn read_taps(&self, out: &mut TapReading) {
        out.count = self.tap_count as u8;
        out.displacement = self.tap_disp;
        out.velocity = self.tap_vel;
        match self.pol.as_deref() {
            Some(pl) if self.pol_on => {
                out.displacement_h = pl.tap_disp;
                out.motion_h = pl.tap_disp[0];
            }
            _ => {
                out.displacement_h = [0.0; MAX_TAPS];
                out.motion_h = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of `nodes` copies of one design, made in no time (the cache's bounds do not depend on what is in it)
    fn fake_table(key: TableKey, nodes: usize) -> DesignTable {
        static DESIGN: std::sync::OnceLock<LoopDesign> = std::sync::OnceLock::new();
        let d = *DESIGN
            .get_or_init(|| design_loop_biquad(48000.0, 110.0, 1e-4, 4, &StringParams::default().t60, &[0.0, 1.0]));
        DesignTable { fs: key.fs, key, first: 0, nodes: vec![d; nodes] }
    }

    /// The tables the tests store go to a folder of their own, not the user's.
    fn test_folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lm-design-tables-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn small_params(f1: f32) -> StringParams {
        StringParams { pitch_hz: f1, min_pitch_hz: f1, inharmonicity: 1e-4, ..StringParams::default() }
    }

    fn same_bits(a: &DesignTable, b: &DesignTable) -> bool {
        table_store::encode(a) == table_store::encode(b) && a.first == b.first && a.nodes.len() == b.nodes.len()
    }

    /// A stored table is the built one bit for bit, and a table that is damaged, of another key or of another design
    /// version is not loaded.
    #[test]
    fn a_stored_table_equals_the_built_one_and_a_stale_or_damaged_one_is_refused() {
        let p = small_params(110.0);
        let built = DesignTable::build(48000.0, &p);
        let bytes = table_store::encode(&built).expect("encodes");
        let key = DesignTable::key_of(48000.0, &p);
        let back = table_store::decode(&bytes, &key).expect("decodes");
        assert!(same_bits(&built, &back), "the decoded table differs");
        for (a, b) in built.nodes.iter().zip(&back.nodes) {
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "a node differs");
        }
        // another key
        let other = DesignTable::key_of(44100.0, &p);
        assert!(table_store::decode(&bytes, &other).is_none(), "a table of another key was taken");
        // one flipped bit anywhere
        for at in [5, bytes.len() / 2, bytes.len() - 9, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[at] ^= 0x10;
            assert!(table_store::decode(&bad, &key).is_none(), "a damaged table (byte {at}) was loaded");
        }
        // truncated
        assert!(table_store::decode(&bytes[..bytes.len() - 20], &key).is_none());
        // another design version (the checksum is made valid again: only the version differs)
        let mut old = bytes.clone();
        old[4..8].copy_from_slice(&(DESIGN_VERSION + 1).to_le_bytes());
        let n = old.len() - 8;
        let sum = table_store::fnv64_for_tests(&old[..n]);
        old[n..].copy_from_slice(&sum.to_le_bytes());
        assert!(table_store::decode(&old, &key).is_none(), "a table of another design version was loaded");
    }

    /// The folder: written when built, found by the next run, rebuilt when its file is damaged; a shipped bundle is
    /// found before the folder.
    #[test]
    fn the_folder_and_the_shipped_bundle_serve_the_tables() {
        let dir = test_folder("serve");
        table_store::set_cache_dir(Some(dir.clone()));
        let p = small_params(123.0);
        let key = DesignTable::key_of(48000.0, &p);
        assert!(table_store::load(&key).is_none(), "nothing stored yet");
        let first = DesignTable::stored_or_built(48000.0, &p);
        // (other tests that build tables meanwhile write their own files here: this table's alone is looked at)
        let path = table_store::path_of(&key).expect("a folder");
        assert!(path.exists(), "the file was written");
        let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(&stem))
            .collect();
        assert_eq!(left.len(), 1, "one file for the table and no temporary left");
        let again = table_store::load(&key).expect("found in the folder");
        assert!(same_bits(&first, &again));
        // damage the file: it is built again and the file is whole again
        let mut bytes = std::fs::read(&path).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(table_store::load(&key).is_none(), "a damaged file is refused");
        let rebuilt = DesignTable::stored_or_built(48000.0, &p);
        assert!(same_bits(&first, &rebuilt));
        assert!(table_store::load(&key).is_some(), "the file was rewritten");
        // a bundle in the program: found with the folder gone
        let bundle: &'static [u8] = Box::leak(table_bundle(&[rebuilt]).into_boxed_slice());
        table_store::register_shipped(bundle);
        let _ = std::fs::remove_dir_all(&dir);
        let shipped = table_store::load(&key).expect("found in the bundle");
        assert!(same_bits(&first, &shipped));
        table_store::set_cache_dir(None);
    }

    /// The design code's fingerprint: one design's exact bits. It changes when the algorithm (or a constant it uses)
    /// changes a design, and then `DESIGN_VERSION` must be bumped (the stored and shipped tables are of the old code) and
    /// this value updated with it.
    #[test]
    fn the_design_fingerprint_holds() {
        let curve = T60Curve::from_points(&[
            (110.0, 15.0),
            (220.0, 11.0),
            (330.0, 8.7),
            (550.0, 5.3),
            (1100.0, 2.69),
            (2200.0, 2.31),
        ]);
        let d = design_loop_biquad(48000.0, 110.0, 1.2e-4, 4, &curve, &[0.0, 1.0]);
        let mut w = Vec::new();
        let table = DesignTable {
            fs: 48000.0,
            key: DesignTable::key_of(48000.0, &small_params(110.0)),
            first: 0,
            nodes: vec![d],
        };
        w.extend(table_store::encode(&table).unwrap());
        let fp = table_store::fnv64_for_tests(&w[..w.len() - 8]);
        eprintln!("design fingerprint {fp:#018x}");
        assert_eq!(
            (DESIGN_VERSION, fp),
            (2, 11180976211944643651),
            "the design changed (or the fingerprint was never set): bump DESIGN_VERSION and set the fingerprint to the printed value"
        );
    }

    /// Many different settings (string sets, tunings, rates: each a new key) in a row: the cache holds at most its
    /// count and its bytes, however long it goes on, and what it drops is freed once no string holds it.
    #[test]
    fn the_table_cache_is_bounded_in_count_and_in_bytes() {
        let key0 = DesignTable::key_of(48000.0, &StringParams::default());
        let one = fake_table(key0, 100);
        eprintln!(
            "LoopDesign {} bytes; a 100-node table {} bytes; the cache's bound {} bytes",
            std::mem::size_of::<LoopDesign>(),
            one.bytes(),
            TABLES_MAX_BYTES
        );
        let mut cache: Vec<(TableKey, Slot)> = Vec::new();
        let mut weak = Vec::new();
        let mut worst = 0;
        for i in 0..2000u32 {
            let key = TableKey { inharmonicity: 1e-5 * (i + 1) as f32, ..key0 };
            let slot: Slot = Arc::new(std::sync::OnceLock::new());
            let table = Arc::new(fake_table(key, 40 + (i as usize % 80)));
            weak.push(Arc::downgrade(&table));
            let _ = slot.set(table);
            cache.push((key, slot));
            DesignTable::trim(&mut cache, TABLES_KEPT, TABLES_MAX_BYTES);
            let held: usize = cache.iter().map(|(_, s)| s.get().map_or(0, |t| t.bytes())).sum();
            assert!(cache.len() <= TABLES_KEPT, "count {} after {i} settings", cache.len());
            assert!(held <= TABLES_MAX_BYTES, "{held} bytes after {i} settings");
            worst = worst.max(held);
        }
        let alive = weak.iter().filter(|w| w.strong_count() > 0).count();
        eprintln!("worst held {worst} bytes; {alive} of {} tables alive", weak.len());
        assert!(alive <= TABLES_KEPT, "tables dropped from the cache are freed ({alive} alive)");
    }

    pub(crate) fn pluck(w: &mut Waveguide, n: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let o = w.tick(if i == 0 { 1.0 } else { 0.0 });
            out.push(o.bridge_force);
        }
        out
    }

    #[test]
    fn design_pins_the_fundamental_phase_exactly() {
        for &fs in &[44100.0, 48000.0, 96000.0] {
            for &f1 in &[41.2, 110.0, 440.0, 1760.0] {
                let d = design_loop(fs, f1, 3e-4, 2, &T60Curve::two_point(100.0, 4.0, 4000.0, 0.8), &[0.0, 1.0]);
                let w1 = TWO_PI * f1 / fs;
                let total = rail_read::read_phase_delay(d.read_delay[0], w1, w1)
                    + 0.0
                    + rail_read::read_phase_delay(d.read_delay[1], w1, w1)
                    + 1.0
                    + d.tau_filters;
                assert!((total - fs / f1).abs() < 1e-8, "fs {fs} f {f1}: {total} vs {}", fs / f1);
            }
        }
    }

    #[test]
    fn silence_stays_exactly_silent_and_reset_works() {
        let rate = SampleRate::new(48000.0);
        let mut w = Waveguide::new(&StringParams::default(), rate);
        for _ in 0..1000 {
            let o = w.tick(0.0);
            assert_eq!(o.bridge_force, 0.0);
            assert_eq!(o.motion, 0.0);
        }
        pluck(&mut w, 300);
        w.reset();
        assert!(w.is_silent());
        assert_eq!(w.tick(0.0), ResonatorOut::default());
    }

    /// Worst error of the contact read-back against the exact identity `read = free + coupling * F`, over a
    /// force sequence at a fractional contact position; also the worst error of the nominal identity
    /// `read = free + F` (what the exciters assumed before the contact state).
    fn read_back_errors(excite_pos: f32, hz: f32) -> (f32, f32) {
        let p = StringParams { pitch_hz: hz, excite_pos, ..StringParams::default() };
        let mut w = Waveguide::new(&p, SampleRate::new(48000.0));
        w.set_pitch(hz);
        let (mut exact, mut nominal) = (0.0f32, 0.0f32);
        for i in 0..6000 {
            // a pulse train with a wide spectrum, then free ringing
            let f = if i < 2000 { 0.7 * libm::sinf(0.37 * i as f32) * (-(i as f32) / 400.0).exp() } else { 0.0 };
            let s = w.contact_state();
            let out = w.tick(f);
            let read = out.contact_velocity;
            exact = exact.max((read - (s.free_velocity + s.coupling * f)).abs());
            nominal = nominal.max((read - (s.free_velocity + f)).abs());
        }
        (exact, nominal)
    }

    #[test]
    fn contact_read_back_is_the_exact_sum_of_the_rails_after_the_force() {
        for &x in &[0.1f32, 0.2, 0.2137, 0.25, 0.3333, 0.5, 0.71] {
            for &hz in &[98.0f32, 261.6, 440.0] {
                let (exact, nominal) = read_back_errors(x, hz);
                assert!(exact < 1e-5, "x {x} hz {hz}: exact identity off by {exact}");
                // the nominal identity is off at fractional positions: that is the error the exciters had
                if (x * 1.0).fract() > 0.05 {
                    assert!(nominal > 1e-3, "x {x} hz {hz}: nominal identity not off ({nominal})");
                }
            }
        }
    }

    /// Least and greatest sum of squares of the kernel weights over every phase of the table.
    fn kernel_power_range() -> (f32, f32) {
        kernel_table()
            .iter()
            .map(|r| r.iter().map(|v| v * v).sum::<f32>())
            .fold((f32::MAX, 0.0), |(lo, hi), p| (lo.min(p), hi.max(p)))
    }

    #[test]
    fn the_kernels_same_sample_return_is_the_sum_of_squares_and_nearly_flat_in_phase() {
        let (lo, hi) = kernel_power_range();
        let mean = 0.5 * (lo + hi);
        println!("kernel same-sample return: {lo:.5} ..= {hi:.5}");
        assert!(hi - lo < 0.01 * mean, "the return swings with the phase: {lo}..{hi}");
        // not the bandwidth (0.8): the window and the unit-sum normalisation take part of it
        assert!(mean < KERNEL_BANDWIDTH as f32 && mean > 0.6, "{mean}");
        // an interpolated kernel (between table rows) stays inside the table's range
        for i in 0..200 {
            let k = PointKernel::at(7.0 + f64::from(i) * 0.0173);
            assert!(k.power() >= lo - 1e-4 && k.power() <= hi + 1e-4);
        }
    }

    #[test]
    fn the_kernels_read_and_injection_are_the_whole_slot_forms_of_the_fractional_ones_bit_for_bit() {
        // reference: the earlier `add_at` per tap (f64 age, split between two slots, the second with a zero weight)
        let mut a = FractionalDelay::new(64);
        let mut b = FractionalDelay::new(64);
        let mut state = 12345u32;
        let mut rnd = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        for step in 0..3000 {
            let x = rnd();
            a.write(x);
            b.write(x);
            let k = PointKernel::at(5.0 + (step % 97) as f64 * 0.31);
            let f = rnd();
            k.add(&mut a, f);
            for (j, w) in k.w.iter().enumerate() {
                b.add_at((k.base + j) as f64, f * w);
            }
            let ahead = step % 2;
            let r_new = k.read(&a, ahead);
            let r_ref: f32 =
                k.w.iter()
                    .enumerate()
                    .map(|(j, w)| (j, w))
                    .fold(0.0, |acc, (j, w)| acc + w * b.tap(k.base - ahead + j));
            assert_eq!(r_new.to_bits(), r_ref.to_bits(), "step {step}");
        }
        for n in 0..60 {
            assert_eq!(a.tap(n) + 0.0, b.tap(n) + 0.0, "slot {n}");
        }
    }

    #[test]
    fn a_partials_weight_in_the_loss_fit_fades_continuously_between_the_two_shares() {
        let w = |share: f64| smooth_step((share - FIT_FADE_NONE) / (FIT_FADE_FULL - FIT_FADE_NONE));
        assert_eq!(w(0.0), 0.0);
        assert_eq!(w(FIT_FADE_NONE), 0.0);
        assert_eq!(w(FIT_FADE_FULL), 1.0);
        assert_eq!(w(2.0), 1.0);
        let mut last = 0.0;
        let mut biggest = 0.0f64;
        for i in 0..=1000 {
            let v = w(f64::from(i) * 0.001);
            assert!(v >= last, "the weight never falls as the share grows");
            biggest = biggest.max(v - last);
            last = v;
        }
        // the cut it replaces moved from 0 to 1 in one step; this moves by at most 1.5 / 300 per 0.001 of share
        assert!(biggest < 0.006, "largest step per 0.001 of share: {biggest}");
    }

    #[test]
    fn coupling_is_constant_wherever_the_point_falls_in_the_grid() {
        // the band-limited kernel returns the same share of a force in the same sample at every fractional position
        // (the two-tap linear split swung between 0.5 and 1), and the state's coupling is exactly that return
        for hz in [41.2f32, 55.0, 110.0, 196.0, 392.0] {
            for fs in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
                for pos in [0.08f32, 0.13, 0.2, 0.237] {
                    let p = StringParams { pitch_hz: hz, excite_pos: pos, ..StringParams::default() };
                    let w = Waveguide::new(&p, SampleRate::new(fs));
                    let c = w.contact_state().coupling;
                    // the expected return is the sum of the squares of the kernel's weights, from the table: the
                    // two rails' kernels sit at ages `d` and `L - d`, so the range over every phase bounds it
                    let (lo, hi) = kernel_power_range();
                    assert!(
                        c >= lo - 1e-4 && c <= hi + 1e-4,
                        "{hz} Hz at {fs}: coupling {c} outside the table's {lo}..{hi}"
                    );
                    let k = PointKernel::at(w.exc_age_r);
                    assert!((k.w.iter().sum::<f32>() - 1.0).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn a_passive_contact_never_adds_energy_at_fractional_positions() {
        // a dashpot on the contact, F = -g v with v = free + c F: its power F v = -g free^2 / (1 + c g)^2 is never
        // positive, whatever c (checked on the exact read-back, per sample)
        for &x in &[0.2137f32, 0.3333, 0.5] {
            let p = StringParams { pitch_hz: 110.0, excite_pos: x, ..StringParams::default() };
            let mut w = Waveguide::new(&p, SampleRate::new(48000.0));
            let _ = pluck(&mut w, 1);
            let g = 2.0f64;
            for _ in 0..4000 {
                let s = w.contact_state();
                let f = -g * f64::from(s.free_velocity) / (1.0 + f64::from(s.coupling) * g);
                let out = w.tick(f as f32);
                let v_post = f64::from(out.contact_velocity);
                assert!(f * v_post <= 1e-6, "x {x}: dashpot power {}", f * v_post);
            }
            // the tap sum is not the loop's whole energy (the loss filter's state is not in it), so the damping is
            // checked on the rails' level: the dashpot has taken the string down
            assert!(w.rail_energy() < 1e-3, "x {x}: the dashpot did not damp: {}", w.rail_energy());
        }
    }

    #[test]
    fn a_plucked_damped_string_sleeps_and_wakes_like_a_fresh_one() {
        let p = StringParams::default();
        let mut a = Waveguide::new(&p, SampleRate::new(48000.0));
        a.damp(1.0);
        let _ = pluck(&mut a, 1);
        let mut n = 0;
        while !a.is_quiet() {
            a.tick(0.0);
            n += 1;
            assert!(n < 200_000, "the string never slept");
        }
        // asleep means the outputs are below the level too
        assert!(a.tick(0.0).bridge_force.abs() < crate::chain::SLEEP_LEVEL);
        // the chain resets a sleeping element; a new note on it must match the same note on a fresh string
        a.reset();
        let mut fresh = Waveguide::new(&p, SampleRate::new(48000.0));
        fresh.damp(1.0);
        // a never-slept string has settled its gain glide and holds nothing: the same state the reset gives
        for _ in 0..2000 {
            fresh.tick(0.0);
        }
        let (x, y) = (pluck(&mut a, 3000), pluck(&mut fresh, 3000));
        for (i, (u, v)) in x.iter().zip(&y).enumerate() {
            assert!((u - v).abs() < 1e-6, "sample {i}: woken {u} vs fresh {v}");
        }
    }

    /// Frequency of the strongest partial of `x` within `hz +- 2`, to a few hundredths of a hertz.
    fn peak_hz(x: &[f32], hz: f64) -> f64 {
        let fs = 48000.0;
        let best = |f: f64| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, &v) in x.iter().enumerate() {
                let ph = core::f64::consts::TAU * f * i as f64 / fs;
                re += f64::from(v) * libm::cos(ph);
                im -= f64::from(v) * libm::sin(ph);
            }
            re * re + im * im
        };
        let mut f = hz - 2.0;
        let (mut bf, mut bm) = (f, -1.0);
        while f <= hz + 2.0 {
            let m = best(f);
            if m > bm {
                bm = m;
                bf = f;
            }
            f += 0.02;
        }
        bf
    }

    #[test]
    fn a_bend_within_two_semitones_makes_no_design_and_follows_the_pitch() {
        let fs = 48000.0;
        for &note in &[110.0f32, 147.0, 196.0, 220.0, 262.0, 330.0] {
            let p = StringParams { pitch_hz: note, ..StringParams::default() };
            let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
            let base = w.design_calls();
            // a bend sweep of +-1.5 semitones, a message every 64 samples (the chain's bend rate)
            let mut t = 0usize;
            for k in 0..200 {
                let st = 1.5 * libm::sinf(k as f32 * 0.1);
                w.set_pitch(note * libm::powf(2.0, st / 12.0));
                for _ in 0..64 {
                    w.tick(0.0);
                    t += 1;
                }
            }
            assert_eq!(w.design_calls(), base, "note {note}: a bend made a design");
            assert!(t > 0);
        }
    }

    #[test]
    fn a_bend_follows_the_pitch_within_a_cent_and_does_not_click() {
        let fs = 48000.0;
        let note = 220.0f32;
        let target = f64::from(note) * libm::pow(2.0, 1.5 / 12.0);
        let p = StringParams { pitch_hz: note, ..StringParams::default() };
        // reference: the same string, same pluck, not bent: its steps over the same window
        let mut steady = Waveguide::new(&p, SampleRate::new(fs as f32));
        let _ = pluck(&mut steady, 6000);
        let ref_out: Vec<f32> = (0..63 * 64).map(|_| steady.tick(0.0).bridge_force).collect();
        let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
        let mut out = pluck(&mut w, 6000);
        // the bend: up 1.5 semitones over 4000 samples in messages of 64, then hold
        let mut bend_out = Vec::new();
        for k in 0..63 {
            w.set_pitch((f64::from(note) * libm::pow(2.0, 1.5 * (k as f64 + 1.0) / 63.0 / 12.0)) as f32);
            for _ in 0..64 {
                bend_out.push(w.tick(0.0).bridge_force);
            }
        }
        out.extend(bend_out.iter().copied());
        for _ in 0..16384 {
            out.push(w.tick(0.0).bridge_force);
        }
        assert_eq!(w.design_calls(), 0, "the bend made a design");
        // pitch: the held tail (the last 16384 samples) against the target
        let tail = &out[out.len() - 16384..];
        let f = peak_hz(tail, target);
        let cents = 1200.0 * libm::log2(f / target);
        println!("BEND pitch {f:.3} Hz target {target:.3} Hz error {cents:.3} cents");
        assert!(cents.abs() < 1.0, "pitch {f} Hz vs target {target} Hz: {cents} cents");
        // no click: the largest sample step during the bend is comparable to the steady string's
        let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let steady_step = step(&ref_out);
        let bend_step = step(&bend_out);
        println!("BEND step {bend_step:.5} unbent {steady_step:.5} ratio {:.3}", bend_step / steady_step);
        assert!(bend_step < 1.5 * steady_step, "bend step {bend_step} vs unbent {steady_step}");
    }

    #[test]
    fn nan_input_resets_the_string() {
        let mut w = Waveguide::new(&StringParams::default(), SampleRate::new(48000.0));
        let _ = w.tick(f32::NAN);
        for _ in 0..4000 {
            let o = w.tick(0.0);
            assert!(o.bridge_force.is_finite() && o.motion.is_finite());
        }
    }

    fn stiff_params(hz: f32, b: f32, sections: u8) -> StringParams {
        StringParams {
            pitch_hz: hz,
            inharmonicity: b,
            sections,
            min_pitch_hz: 40.0,
            excite_pos: 0.13,
            t60: T60Curve::two_point(100.0, 6.0, 4000.0, 3.0),
            ..StringParams::default()
        }
    }

    #[test]
    fn note_on_looks_the_design_up_and_makes_none() {
        let fs = 48000.0;
        let p = stiff_params(110.0, 3e-4, 8);
        let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
        assert!(w.table().len() > 10);
        assert_eq!(w.design_calls(), 0, "building the string made a run-time design");
        // notes across the table, between its nodes and far apart (re-terminations: legato, fret changes)
        for &hz in &[41.0f32, 55.0, 73.4, 98.0, 110.0, 123.5, 155.6, 196.0, 247.3, 311.1, 392.0, 440.0] {
            w.set_pitch(hz);
            assert!((w.pitch_hz() - f64::from(hz)).abs() < 1e-9);
            for _ in 0..8 {
                w.tick(0.0);
            }
        }
        assert_eq!(w.design_calls(), 0, "a note-on made a design");
        // outside the table (above four times the built pitch) the slow path runs, and is counted
        w.set_pitch(1500.0);
        assert_eq!(w.design_calls(), 1);
        w.set_pitch(110.0);
        // the same parameters share one table
        let w2 = Waveguide::new(&p, SampleRate::new(fs as f32));
        assert!(Arc::ptr_eq(w.table(), w2.table()));
        // a retune with a new table makes no design either, and hands back the old table
        let p2 = stiff_params(110.0, 5e-4, 8);
        let t2 = DesignTable::for_params(fs, &p2);
        let calls = w.design_calls();
        let old = w.retune_with_table(&p2, t2);
        assert!(old.matches(fs, &p));
        w.set_pitch(220.0);
        assert_eq!(w.design_calls(), calls, "a retune with a table made a design");
    }

    /// Frequency of the partial of `x` near `hz`: Hann-windowed DFT scan, then parabolic refinement.
    fn partial_hz(x: &[f32], hz: f64) -> f64 {
        let fs = 48000.0;
        let n = x.len() as f64;
        let mag = |f: f64| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, &v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * libm::cos(TWO_PI * i as f64 / n);
                let ph = TWO_PI * f * i as f64 / fs;
                re += w * f64::from(v) * libm::cos(ph);
                im -= w * f64::from(v) * libm::sin(ph);
            }
            re * re + im * im
        };
        let step = 0.02;
        let (mut bf, mut bm) = (hz, -1.0);
        let mut f = hz * 0.99;
        while f <= hz * 1.01 {
            let m = mag(f);
            if m > bm {
                bm = m;
                bf = f;
            }
            f += step * hz.max(100.0) / 100.0;
        }
        // golden-section polish
        let (mut lo, mut hi) = (bf - step * hz.max(100.0) / 100.0, bf + step * hz.max(100.0) / 100.0);
        for _ in 0..30 {
            let (a, b) = (lo + 0.382 * (hi - lo), lo + 0.618 * (hi - lo));
            if mag(a) > mag(b) {
                hi = b;
            } else {
                lo = a;
            }
        }
        0.5 * (lo + hi)
    }

    #[test]
    fn a_rendered_string_has_the_inharmonic_partials_of_its_design() {
        let fs = 48000.0;
        for &(hz, b, k) in &[(110.0f32, 3e-4f32, 8u8), (82.4, 5e-4, 8), (220.0, 2e-4, 8)] {
            let p = stiff_params(hz, b, k);
            let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
            let design = *w.design();
            let out = pluck(&mut w, 1 + 65536);
            let x = &out[2000..];
            let f1 = f64::from(hz);
            // the measured fundamental sets the reference: partial j is j f sqrt(1 + B j^2)/sqrt(1 + B)
            let mut worst = 0.0f64;
            for j in 1..=8usize {
                let want = f1 * dispersion::partial_ratio(j, f64::from(b));
                let got = partial_hz(x, want);
                let c = 1200.0 * libm::log2(got / want);
                println!("  partial {j}: {c:.3} c");
                worst = worst.max(c.abs());
            }
            println!(
                "rendered {hz} Hz B {b:.0e}: {} sections, design worst {:.3} c, rendered worst (partials 1..8) {worst:.3} c",
                design.biquad.sections, design.biquad.max_cents
            );
            assert!(design.biquad.sections > 0 && design.biquad.max_cents <= 0.3, "{:?}", design.biquad);
            assert!(
                worst <= design.biquad.max_cents + 0.2,
                "{hz} Hz: rendered {worst} c, design {}",
                design.biquad.max_cents
            );
        }
    }

    #[test]
    fn the_table_sits_on_the_projects_tuning_grid() {
        let fs = 48000.0;
        // a 432 Hz project with a stretch and a temperament: every key of it is a node, not just those of A = 440
        let mut tuning = TuningGrid::equal(432.0);
        tuning.stretch_cents_per_octave = 2.0;
        tuning.cents[4] = -13.7; // E, a just third
        let p = StringParams { tuning, ..stiff_params(216.0, 3e-4, 8) };
        let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
        assert_eq!(w.design_calls(), 0);
        for key in 36..=80 {
            let hz = tuning.key_hz(key);
            let (_, at) = w.table().nearest(hz).expect("in the table");
            assert!((at / hz - 1.0).abs() < 1e-9, "key {key}: node {at} for {hz}");
            w.set_pitch(hz as f32);
        }
        assert_eq!(w.design_calls(), 0, "a key of the grid made a design");
        // the design at a key is that key's own: its period is the key's
        let (d, at) = w.table().nearest(tuning.key_hz(57)).unwrap();
        assert!((d.period - fs / at).abs() < 1e-9);
        // a table for another grid is another table
        let q = StringParams { tuning: TuningGrid::EQUAL, ..p };
        assert!(!w.table().matches(fs, &q));
        // a pitch between keys takes the nearest node and still tunes exactly
        let hz = 0.5 * (tuning.key_hz(60) + tuning.key_hz(61));
        w.set_pitch(hz as f32);
        assert!((w.pitch_hz() / f64::from(hz as f32) - 1.0).abs() < 1e-9);
        assert_eq!(w.design_calls(), 0);
    }

    #[test]
    fn a_note_on_at_a_432_hz_a4_hits_its_node_exactly_with_no_fallback() {
        let fs = 48000.0;
        let tuning = TuningGrid::equal(432.0);
        let p = StringParams { tuning, ..stiff_params(216.0, 3e-4, 8) };
        let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
        for key in [57, 64, 69, 76] {
            let hz = crate::control::key_hz_in(&tuning, key as u8);
            let (_, node) = w.table().nearest(f64::from(hz)).expect("in the table");
            assert_eq!(node as f32, hz, "key {key}: the node is the key's pitch");
            w.set_pitch(hz);
            assert_eq!(w.pitch_hz() as f32, hz);
        }
        assert_eq!(crate::control::key_hz_in(&tuning, 69), 432.0);
        assert_eq!(w.design_calls(), 0, "a note-on fell back to a design");
        // on the 440 grid the same string would put A4 between nodes (432 is 32 cents flat of 440)
        let other = DesignTable::for_params(fs, &StringParams { tuning: TuningGrid::EQUAL, ..p });
        let (_, n) = other.nearest(432.0).unwrap();
        assert!((n - 432.0).abs() > 1.0);
    }

    #[test]
    fn a_string_takes_the_prebuilt_table_of_a_fresh_one_and_hands_back_its_own() {
        let fs = 48000.0;
        let rate = SampleRate::new(fs as f32);
        let p1 = stiff_params(110.0, 3e-4, 8);
        let p2 = stiff_params(110.0, 6e-4, 8);
        let mut running = Waveguide::new(&p1, rate);
        let mut fresh = Waveguide::new(&p2, rate); // built off the audio thread
        let _ = pluck(&mut running, 100);
        running.swap_design(&mut fresh);
        assert!(fresh.table().matches(fs, &p1), "the old table went back in the fresh string");
        running.retune(&p2, rate);
        running.set_pitch(146.8);
        assert_eq!(running.design_calls(), 0, "the retune with the swapped table made a design");
        assert!(running.table().matches(fs, &p2));
        // and the string rings on at the new design's partials
        let out = pluck(&mut running, 30000);
        assert!(out.iter().all(|v| v.is_finite()));
    }
}
