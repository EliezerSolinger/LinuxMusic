//! The Calf parametric equalizer, generic over its number of peaking bands: the core of the Equalizer 8 Band (this
//! unit's `equalizer8.rs`), and of the 5, 12 bands to come. Ported from Calf's `equalizerNband_audio_module`
//! (`modules_filter.cpp`, the "EQUALIZER N BAND" section; the parameters of `metadata.cpp`, the layout of
//! `calf/metadata.h`).
//!
//! Signal path, per sample and per side (the sides are alike unless a filter's switch says otherwise): the raw input
//! times Input Gain; then, if the unit has them, the high-pass and the low-pass (RBJ, each of 1, 2 or 3 sections as
//! its mode says: 12, 24 or 36 dB/oct); the low shelf, the high shelf, and the peaking bands in order; then Output
//! Gain. A filter's switch (a choice field: off, on, left, right, mid, side) picks the sides it works on: left,
//! right, or on the mid (L+R)/2 or the side (L-R) of the pair, as Calf's per-sample code does.
//!
//! Glide (what makes this unit a Calf one): a moved frequency does not jump. Calf's `glide` takes the frequency from
//! its last value towards its target by a factor of 1.003 per step (and a 0.1 Hz step from zero), and the coefficients
//! are recomputed at each step, so the sweep takes a few tenths of a second. The steps happen in Calf's own schedule:
//! `params_changed` once per block of the host (the LADSPA run), and at every eight samples of a block while a
//! frequency is gliding (twice at each of them, as the original's nested call does). This port keeps that schedule on
//! the absolute grid of 256 frames (the block size of the reference renderer, and of Calf's own host), so the audio
//! does not depend on how the host cuts its blocks: the eight-sample points fall on the grid's multiples of eight, and
//! the knobs are read at the grid's points, as Calf reads them at a block's start.
//!
//! Calf's coefficient memories are kept as Calf keeps them: the high- and low-pass Q memory is never stored, so their
//! branch is taken at every call (the coefficients come out the same; it is a cost, not a sound).
//!
//! Not ported: the bypass (the rack bypasses; the switch is not a parameter here); the analyzer and the individual
//! curves' drawing (display only: the parameters are kept for the face, their sound is nil). Calf's "Individual
//! Filters", "Zoom", "Analyzer Active" and "Analyzer Mode" therefore change no sample.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading), in the order in / in R / out L / out R. On a mono
//! channel the switches that pick a side are on (a mono signal has one side to pick).
//!
//! Calf's copyright (the source file, `modules_filter.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use crate::calf::primitives::{Biquad, Vumeter};
use crate::effect::{Effect, Knobs, put_f32s};

/// The choices of a filter's switch (Calf's `active_mode_names`), in its order: the index is what the C code tests
pub const ACTIVE_KEYS: [&str; 6] = ["off", "on", "left", "right", "mid", "side"];
/// The slopes of the high- and low-pass (Calf's `rolloff_mode_names`), in its order
pub const ROLLOFF_KEYS: [&str; 3] = ["12db", "24db", "36db"];
/// The live frame: eight little-endian `f32`s (the four levels, then the four clip lights)
pub const FRAME_BYTES: usize = 8 * 4;

/// Where each parameter sits in the knobs. The same for every band count, for the parts they share; the high- and
/// low-pass (on the units that have them) come last.
pub mod at {
    pub const LEVEL_IN: usize = 0;
    pub const LEVEL_OUT: usize = 1;
    pub const ZOOM: usize = 2;
    pub const INDIVIDUALS: usize = 3;
    pub const ANALYZER: usize = 4;
    pub const LS_LEVEL: usize = 5;
    pub const LS_FREQ: usize = 6;
    pub const LS_Q: usize = 7;
    pub const HS_LEVEL: usize = 8;
    pub const HS_FREQ: usize = 9;
    pub const HS_Q: usize = 10;
    /// The first peaking band's level; a band takes three places in order: level, freq, q
    const BAND: usize = 11;

    /// Band `b` (from 0): its level, freq and q are at `band(b)`, `band(b) + 1`, `band(b) + 2`
    pub const fn band(b: usize) -> usize {
        BAND + 3 * b
    }

    /// The high-pass freq (the q after it), then the low-pass freq and q: from here, on the units that have them
    pub const fn lphp(bands: usize) -> usize {
        BAND + 3 * bands
    }

    /// The number of knobs of a unit with `bands` peaking bands
    pub const fn count(bands: usize, lphp: bool) -> usize {
        BAND + 3 * bands + if lphp { 4 } else { 0 }
    }
}

/// The choice fields of a unit: each filter's switch and the two slopes. Read at the build; a change of them rebuilds
/// the unit (they are not knobs, as Calf's are not ramped)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Switches<const B: usize> {
    /// Indices into [`ACTIVE_KEYS`]
    pub hp_active: usize,
    pub lp_active: usize,
    pub ls_active: usize,
    pub hs_active: usize,
    pub band_active: [usize; B],
    /// Indices into [`ROLLOFF_KEYS`]
    pub hp_mode: usize,
    pub lp_mode: usize,
}

impl<const B: usize> Switches<B> {
    /// On a mono channel the sides are one: a filter switched to left, right, mid or side is on
    pub fn on_mono(mut self) -> Self {
        let on = |a: usize| if a >= 2 { 1 } else { a };
        self.hp_active = on(self.hp_active);
        self.lp_active = on(self.lp_active);
        self.ls_active = on(self.ls_active);
        self.hs_active = on(self.hs_active);
        for a in &mut self.band_active {
            *a = on(*a);
        }
        self
    }
}

/// Calf's `diff_ms`: the mid and the side of a pair (the mid in the left, the side in the right)
#[inline]
fn diff_ms(left: &mut f32, right: &mut f32) {
    let tmp = (*left + *right) / 2.0;
    *right = *left - *right;
    *left = tmp;
}

/// Calf's `undiff_ms`: back from the mid and the side to the pair
#[inline]
fn undiff_ms(left: &mut f32, right: &mut f32) {
    let tmp = *left + *right / 2.0;
    *right = *left - *right / 2.0;
    *left = tmp;
}

/// One filter of a side pair, on the switch's sides (Calf's `active` tests, in order: the mid/side pair when the switch
/// is above 3, then the sides it works on)
#[inline]
fn stage(active: usize, left: &mut f32, right: &mut f32, fl: &mut Biquad, fr: &mut Biquad) {
    if active > 3 {
        diff_ms(left, right);
    }
    if active == 1 || active == 2 || active == 4 {
        *left = fl.process(f64::from(*left)) as f32;
    }
    if active == 1 || active == 3 || active == 5 {
        *right = fr.process(f64::from(*right)) as f32;
    }
    if active > 3 {
        undiff_ms(left, right);
    }
}

/// Calf's `glide`: the value moves towards the target by a factor of 1.003 a step (and by 0.1 from zero), and the
/// caller is told that it is still moving
#[inline]
fn glide(value: f64, target: f64, keep_gliding: &mut bool) -> f64 {
    if target == value {
        return value;
    }
    *keep_gliding = true;
    if target > value { target.min((value + 0.1) * 1.003) } else { target.max(value / 1.003 - 0.1) }
}

/// The high- or low-pass of `n` sections (one for 12 dB/oct, two for 24, three for 36) on the switch's sides: each
/// side's sections run in order, in double, and the result is a float (Calf's `process_hplp`)
#[inline]
fn cascade(stages: &mut [[Biquad; 2]; 3], channel: usize, n: usize, x: f32) -> f32 {
    let mut y = f64::from(x);
    for stage in stages.iter_mut().take(n) {
        y = stage[channel].process(y);
    }
    y as f32
}

#[inline]
fn pass(stages: &mut [[Biquad; 2]; 3], active: usize, mode: usize, left: &mut f32, right: &mut f32) {
    if active == 0 {
        return;
    }
    if active > 3 {
        diff_ms(left, right);
    }
    if active == 1 || active == 2 || active == 4 {
        *left = cascade(stages, 0, mode + 1, *left);
    }
    if active == 1 || active == 3 || active == 5 {
        *right = cascade(stages, 1, mode + 1, *right);
    }
    if active > 3 {
        undiff_ms(left, right);
    }
}

/// Calf's `copy_lphp`: the sections of a slope take the coefficients of the first one (the states stay)
fn copy_lphp(filters: &mut [[Biquad; 2]; 3]) {
    let c = filters[0][0];
    for (i, row) in filters.iter_mut().enumerate() {
        for (j, f) in row.iter_mut().enumerate() {
            if i > 0 || j > 0 {
                f.copy_coeffs(&c);
            }
        }
    }
}

/// The equalizer with `N` knobs (the layout of [`at`]), `B` peaking bands, and the high- and low-pass when `LPHP`.
/// Its memories are Calf's: the coefficients are those of the settings it last computed (`*_old`), each at the glided
/// value of its frequency.
#[derive(Debug)]
pub struct Equalizer<const N: usize, const B: usize, const LPHP: bool> {
    knobs: Knobs<N>,
    /// The knobs as the current block (grid point) sees them: Calf's block-start values
    snap: [f32; N],
    rate: u32,
    /// Calf's `(float)srate`
    srate: f32,
    sw: Switches<B>,
    hp: [[Biquad; 2]; 3],
    lp: [[Biquad; 2]; 3],
    ls: [Biquad; 2],
    hs: [Biquad; 2],
    band: [[Biquad; 2]; B],
    hp_freq_old: f32,
    lp_freq_old: f32,
    ls_level_old: f32,
    ls_freq_old: f32,
    ls_q_old: f32,
    hs_level_old: f32,
    hs_freq_old: f32,
    hs_q_old: f32,
    band_level_old: [f32; B],
    band_freq_old: [f32; B],
    band_q_old: [f32; B],
    keep_gliding: bool,
    /// The frames processed since the start: the grid of the schedule
    pos: u64,
    /// In L, in R, out L, out R
    meters: [Vumeter; 4],
}

impl<const N: usize, const B: usize, const LPHP: bool> Equalizer<N, B, LPHP> {
    /// A new unit, its coefficients set as Calf's `activate` sets them
    pub fn new(knobs: Knobs<N>, rate: u32, sw: Switches<B>) -> Self {
        debug_assert_eq!(N, at::count(B, LPHP), "the knobs are laid out as the unit's bands");
        let mut e = Self {
            knobs,
            snap: [0.0; N],
            rate,
            srate: rate as f32,
            sw,
            hp: [[Biquad::default(); 2]; 3],
            lp: [[Biquad::default(); 2]; 3],
            ls: [Biquad::default(); 2],
            hs: [Biquad::default(); 2],
            band: [[Biquad::default(); 2]; B],
            hp_freq_old: 0.0,
            lp_freq_old: 0.0,
            ls_level_old: 0.0,
            ls_freq_old: 0.0,
            ls_q_old: 0.0,
            hs_level_old: 0.0,
            hs_freq_old: 0.0,
            hs_q_old: 0.0,
            band_level_old: [0.0; B],
            band_freq_old: [0.0; B],
            band_q_old: [0.0; B],
            keep_gliding: false,
            pos: 0,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
        };
        e.snapshot();
        e.params_changed();
        e
    }

    fn snapshot(&mut self) {
        for (i, s) in self.snap.iter_mut().enumerate() {
            *s = self.knobs.get(i);
        }
    }

    /// Calf's `params_changed`: the filters whose setting moved take new coefficients, at the glided frequency
    fn params_changed(&mut self) {
        self.keep_gliding = false;
        let s = self.snap;
        if LPHP {
            let hp = at::lphp(B);
            let (hp_freq, hp_q) = (s[hp], s[hp + 1]);
            // (Calf never stores the high-pass Q, so this branch is taken at every call: see the header)
            if hp_freq != self.hp_freq_old || hp_q != 0.0 {
                let f = glide(f64::from(self.hp_freq_old), f64::from(hp_freq), &mut self.keep_gliding) as f32;
                self.hp[0][0].set_hp_rbj(f, hp_q, self.srate, 1.0);
                copy_lphp(&mut self.hp);
                self.hp_freq_old = f;
            }
            let lp = at::lphp(B) + 2;
            let (lp_freq, lp_q) = (s[lp], s[lp + 1]);
            // (the low-pass Q memory is not stored either: the branch is taken at every call)
            if lp_freq != self.lp_freq_old || lp_q != 0.0 {
                let f = glide(f64::from(self.lp_freq_old), f64::from(lp_freq), &mut self.keep_gliding) as f32;
                self.lp[0][0].set_lp_rbj(f, lp_q, self.srate, 1.0);
                copy_lphp(&mut self.lp);
                self.lp_freq_old = f;
            }
        }
        let (ls_level, ls_freq, ls_q) = (s[at::LS_LEVEL], s[at::LS_FREQ], s[at::LS_Q]);
        if ls_freq != self.ls_freq_old || ls_level != self.ls_level_old || ls_q != self.ls_q_old {
            let f = glide(f64::from(self.ls_freq_old), f64::from(ls_freq), &mut self.keep_gliding) as f32;
            self.ls[0].set_lowshelf_rbj(f, ls_q, ls_level, self.srate);
            let c = self.ls[0];
            self.ls[1].copy_coeffs(&c);
            self.ls_level_old = ls_level;
            self.ls_freq_old = f;
            self.ls_q_old = ls_q;
        }
        let (hs_level, hs_freq, hs_q) = (s[at::HS_LEVEL], s[at::HS_FREQ], s[at::HS_Q]);
        if hs_freq != self.hs_freq_old || hs_level != self.hs_level_old || hs_q != self.hs_q_old {
            let f = glide(f64::from(self.hs_freq_old), f64::from(hs_freq), &mut self.keep_gliding) as f32;
            self.hs[0].set_highshelf_rbj(f, hs_q, hs_level, self.srate);
            let c = self.hs[0];
            self.hs[1].copy_coeffs(&c);
            self.hs_level_old = hs_level;
            self.hs_freq_old = f;
            self.hs_q_old = hs_q;
        }
        for i in 0..B {
            let k = at::band(i);
            let (level, freq, q) = (s[k], s[k + 1], s[k + 2]);
            if freq != self.band_freq_old[i] || level != self.band_level_old[i] || q != self.band_q_old[i] {
                let f = glide(f64::from(self.band_freq_old[i]), f64::from(freq), &mut self.keep_gliding) as f32;
                self.band[i][0].set_peakeq_rbj(f64::from(f), f64::from(q), f64::from(level), f64::from(self.srate));
                let c = self.band[i][0];
                self.band[i][1].copy_coeffs(&c);
                self.band_freq_old[i] = f;
                self.band_level_old[i] = level;
                self.band_q_old[i] = q;
            }
        }
    }

    /// Calf's `process`, one frame: the chain of filters on the pair, with the meters
    #[inline]
    fn sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        let level_in = self.snap[at::LEVEL_IN];
        let level_out = self.snap[at::LEVEL_OUT];
        let in_l = input[0] * level_in;
        let in_r = input[1] * level_in;
        let (mut left, mut right) = (in_l, in_r);
        if LPHP {
            // (Calf's order: the low-pass, then the high-pass)
            pass(&mut self.lp, self.sw.lp_active, self.sw.lp_mode, &mut left, &mut right);
            pass(&mut self.hp, self.sw.hp_active, self.sw.hp_mode, &mut left, &mut right);
        }
        let [ls_l, ls_r] = &mut self.ls;
        stage(self.sw.ls_active, &mut left, &mut right, ls_l, ls_r);
        let [hs_l, hs_r] = &mut self.hs;
        stage(self.sw.hs_active, &mut left, &mut right, hs_l, hs_r);
        for (band, active) in self.band.iter_mut().zip(self.sw.band_active) {
            let [l, r] = band;
            stage(active, &mut left, &mut right, l, r);
        }
        let out_l = left * level_out;
        let out_r = right * level_out;
        let values = [in_l, in_r, out_l, out_r];
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        [out_l, out_r]
    }

    /// The grid's schedule of `params_changed` before the frame at `pos` (a multiple of eight): at a grid point, the
    /// block start of Calf's run (the knobs are read again); then, while a frequency glides, twice at each eight-sample
    /// point (once at the last one of the grid piece)
    #[inline]
    fn schedule(&mut self) {
        let in_grid = self.pos % 256;
        if in_grid == 0 {
            self.snapshot();
            self.params_changed();
        }
        if in_grid / 8 < 31 {
            if self.keep_gliding {
                self.params_changed();
                if self.keep_gliding {
                    self.params_changed();
                }
            }
        } else if self.keep_gliding {
            self.params_changed();
        }
    }

    /// The live frame's values: the four levels, then the four clip lights
    fn live(&self) -> [f32; 8] {
        let mut v = [0.0f32; 8];
        for (i, m) in self.meters.iter().enumerate() {
            v[i] = m.level;
            v[4 + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        v
    }
}

impl<const N: usize, const B: usize, const LPHP: bool> Effect for Equalizer<N, B, LPHP> {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            if self.pos % 8 == 0 {
                self.schedule();
            }
            *frame = self.sample(*frame);
            self.pos += 1;
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// The memories go (the filters' states, the meters, the grid); the coefficients and the glide stay where they are
    fn reset(&mut self) {
        let clear = |f: &mut Biquad| f.clear_state();
        self.hp.iter_mut().flatten().for_each(clear);
        self.lp.iter_mut().flatten().for_each(clear);
        self.ls.iter_mut().for_each(clear);
        self.hs.iter_mut().for_each(clear);
        self.band.iter_mut().flatten().for_each(clear);
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
        self.pos = 0;
    }

    /// The sound of the unit it replaces: its filter memories and its glide, with the new settings
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.hp = old.hp;
        self.lp = old.lp;
        self.ls = old.ls;
        self.hs = old.hs;
        self.band = old.band;
        self.hp_freq_old = old.hp_freq_old;
        self.lp_freq_old = old.lp_freq_old;
        self.ls_level_old = old.ls_level_old;
        self.ls_freq_old = old.ls_freq_old;
        self.ls_q_old = old.ls_q_old;
        self.hs_level_old = old.hs_level_old;
        self.hs_freq_old = old.hs_freq_old;
        self.hs_q_old = old.hs_q_old;
        self.band_level_old = old.band_level_old;
        self.band_freq_old = old.band_freq_old;
        self.band_q_old = old.band_q_old;
        self.keep_gliding = old.keep_gliding;
        self.pos = old.pos;
        self.meters = old.meters;
        self.snapshot();
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.live());
    }
}
