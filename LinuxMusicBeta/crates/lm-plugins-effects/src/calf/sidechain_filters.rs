//! The side-chain filters the Sidechain Compressor and the Sidechain Gate share. Ported from Calf's
//! `sidechaincompressor_audio_module` and `sidechaingate_audio_module` (`modules_comp.cpp`, by Markus Schmidt; the
//! filters are `biquad_d2` of `biquad.h`): the two modules have the same ten S/C modes (the gate's "high gate" and
//! "low gate" are the compressor's "deesser" and "derumbler"), the same settings of F1 and F2 for each, and the same
//! walk of the signal through them; only what the detector's result is applied by (the compressor's gain computer, the
//! gate's expander) differs, and the caller passes it in.
//! Calf's copyright (the source file, `modules_comp.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use std::f64::consts::PI;

use crate::calf::primitives::Biquad;

/// `biquad_d2::set_bp_rbj(fc, q, esr, gain)` (`biquad.h`): RBJ's band-pass (constant 0 dB peak gain Q)
pub fn set_bp_rbj(f: &mut Biquad, fc: f64, q: f64, esr: f64, gain: f64) {
    let omega = 2.0 * PI * fc / esr;
    let (sn, cs) = (omega.sin(), omega.cos());
    let alpha = sn / (2.0 * q);
    let inv = 1.0 / (1.0 + alpha);
    f.a0 = gain * inv * alpha;
    f.a1 = 0.0;
    f.a2 = -gain * inv * alpha;
    f.b1 = -2.0 * cs * inv;
    f.b2 = (1.0 - alpha) * inv;
}

/// Calf's `CalfScModes`, by index (the gate's names in brackets)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Wideband,
    /// Deesser wide (High gate wide): F1 bell, F2 high-pass
    DeesserWide,
    /// Deesser split (High gate split): F1 off, F2 high-pass
    DeesserSplit,
    /// Derumbler wide (Low gate wide): F1 low-pass, F2 bell
    DerumblerWide,
    /// Derumbler split (Low gate split): F1 low-pass, F2 off
    DerumblerSplit,
    Weighted1,
    Weighted2,
    Weighted3,
    Bandpass1,
    Bandpass2,
}

impl Mode {
    pub fn from_index(i: usize) -> Mode {
        [
            Mode::Wideband,
            Mode::DeesserWide,
            Mode::DeesserSplit,
            Mode::DerumblerWide,
            Mode::DerumblerSplit,
            Mode::Weighted1,
            Mode::Weighted2,
            Mode::Weighted3,
            Mode::Bandpass1,
            Mode::Bandpass2,
        ][i.min(9)]
    }
}

/// The filters of the side chain (Calf's `f1L`, `f1R`, `f2L`, `f2R`), their settings as last computed, and the two LEDs
#[derive(Clone, Copy, Debug)]
pub struct ScFilters {
    mode: Mode,
    rate: u32,
    f1: [Biquad; 2],
    f2: [Biquad; 2],
    f1_freq_old: f32,
    f2_freq_old: f32,
    f1_level_old: f32,
    f2_level_old: f32,
    /// The LEDs' values (0, 0.5 or 1), written when the filters are set
    pub f1_active: f32,
    pub f2_active: f32,
}

impl ScFilters {
    pub fn new(mode: Mode, rate: u32) -> ScFilters {
        ScFilters {
            mode,
            rate,
            f1: [Biquad::default(); 2],
            f2: [Biquad::default(); 2],
            f1_freq_old: 0.0,
            f2_freq_old: 0.0,
            f1_level_old: 0.0,
            f2_level_old: 0.0,
            f1_active: 0.0,
            f2_active: 0.0,
        }
    }

    /// Calf's `params_changed` for the filters: when a setting moved, each mode's coefficients (the second side takes
    /// the first side's, its memories kept)
    pub fn params_changed(&mut self, f1: f32, f2: f32, l1: f32, l2: f32) {
        if f1 == self.f1_freq_old && l1 == self.f1_level_old && f2 == self.f2_freq_old && l2 == self.f2_level_old {
            return;
        }
        // (a float Q: Calf's `float q = 0.707`)
        let q = 0.707_f32;
        let sr = self.rate as f32;
        let (q64, sr64) = (f64::from(q), f64::from(sr));
        // (Calf multiplies a float frequency by a double, then takes the float)
        let around = |f: f32, by: f64| (f64::from(f) * by) as f32;
        let (mut a, mut b) = (self.f1[0], self.f2[0]);
        let (fa, fb) = match self.mode {
            Mode::Wideband => {
                a.set_hp_rbj(f1, q, sr, l1);
                b.set_lp_rbj(f2, q, sr, l2);
                (0.0, 0.0)
            }
            Mode::DeesserWide => {
                a.set_peakeq_rbj(f64::from(f1), q64, f64::from(l1), sr64);
                b.set_hp_rbj(f2, q, sr, l2);
                (0.5, 1.0)
            }
            Mode::DeesserSplit => {
                a.set_lp_rbj(around(f2, 1.0 + 0.17), q, sr, 1.0);
                b.set_hp_rbj(around(f2, 1.0 - 0.17), q, sr, l2);
                (0.0, 1.0)
            }
            Mode::DerumblerWide => {
                a.set_lp_rbj(f1, q, sr, l1);
                b.set_peakeq_rbj(f64::from(f2), q64, f64::from(l2), sr64);
                (1.0, 0.5)
            }
            Mode::DerumblerSplit => {
                a.set_lp_rbj(around(f1, 1.0 + 0.17), q, sr, l1);
                b.set_hp_rbj(around(f1, 1.0 - 0.17), q, sr, 1.0);
                (1.0, 0.0)
            }
            Mode::Weighted1 => {
                a.set_lowshelf_rbj(f1, q, l1, sr);
                b.set_highshelf_rbj(f2, q, l2, sr);
                (0.5, 0.5)
            }
            Mode::Weighted2 => {
                a.set_lowshelf_rbj(f1, q, l1, sr);
                b.set_peakeq_rbj(f64::from(f2), q64, f64::from(l2), sr64);
                (0.5, 0.5)
            }
            Mode::Weighted3 => {
                a.set_peakeq_rbj(f64::from(f1), q64, f64::from(l1), sr64);
                b.set_highshelf_rbj(f2, q, l2, sr);
                (0.5, 0.5)
            }
            Mode::Bandpass1 => {
                set_bp_rbj(&mut a, f64::from(f1), q64, sr64, f64::from(l1));
                // (Calf passes the level where the sample rate goes and the other way round: this filter is not used
                // in this mode, as in the original)
                b.set_hp_rbj(f2, q, l2, sr);
                (1.0, 0.0)
            }
            Mode::Bandpass2 => {
                a.set_hp_rbj(f1, q, sr, l1);
                b.set_lp_rbj(f2, q, sr, l2);
                (1.0, 1.0)
            }
        };
        for s in 0..2 {
            self.f1[s].copy_coeffs(&a);
            self.f2[s].copy_coeffs(&b);
        }
        self.f1_active = fa;
        self.f2_active = fb;
        self.f1_freq_old = f1;
        self.f2_freq_old = f2;
        self.f1_level_old = l1;
        self.f2_level_old = l2;
    }

    /// F1 then F2 over side `s` (a float, as the original keeps it)
    #[inline]
    fn both(&mut self, s: usize, x: f32) -> f32 {
        self.f2[s].process(self.f1[s].process(f64::from(x))) as f32
    }

    #[inline]
    fn first(&mut self, s: usize, x: f32) -> f32 {
        self.f1[s].process(f64::from(x)) as f32
    }

    #[inline]
    fn second(&mut self, s: usize, x: f32) -> f32 {
        self.f2[s].process(f64::from(x)) as f32
    }

    /// One frame through the mode: `input` is the signal after Input, `sc` the side chain before the filters (the
    /// input times S/C Level, or the routed key times it), `route` S/C Route. `dynamics(pair, detector)` is the unit's
    /// gain applied to `pair` by what the detector (the side chain) says. Returns the audio and the monitor (what the
    /// detector heard: S/C Listen's output)
    #[inline]
    pub fn run(
        &mut self,
        input: [f32; 2],
        sc: [f32; 2],
        route: bool,
        mut dynamics: impl FnMut(&mut [f32; 2], [f32; 2]),
    ) -> ([f32; 2], [f32; 2]) {
        let mut ac = input;
        let mut sc = sc;
        let mc;
        match self.mode {
            Mode::Wideband => {
                dynamics(&mut ac, sc);
                mc = sc;
            }
            Mode::DeesserWide
            | Mode::DerumblerWide
            | Mode::Weighted1
            | Mode::Weighted2
            | Mode::Weighted3
            | Mode::Bandpass2 => {
                sc = [self.both(0, sc[0]), self.both(1, sc[1])];
                mc = sc;
                dynamics(&mut ac, sc);
            }
            Mode::Bandpass1 => {
                sc = [self.first(0, sc[0]), self.first(1, sc[1])];
                mc = sc;
                dynamics(&mut ac, sc);
            }
            Mode::DeesserSplit | Mode::DerumblerSplit => {
                let mut tc = input;
                if self.mode == Mode::DeesserSplit {
                    tc = [self.second(0, tc[0]), self.second(1, tc[1])];
                    ac = [self.first(0, ac[0]), self.first(1, ac[1])];
                } else {
                    tc = [self.first(0, tc[0]), self.first(1, tc[1])];
                    ac = [self.second(0, ac[0]), self.second(1, ac[1])];
                }
                if !route {
                    sc = tc;
                }
                dynamics(&mut tc, sc);
                mc = sc;
                ac = [ac[0] + tc[0], ac[1] + tc[1]];
            }
        }
        (ac, mc)
    }

    /// `sanitize` of the four filters (the end of a run)
    pub fn sanitize(&mut self) {
        for f in self.f1.iter_mut().chain(self.f2.iter_mut()) {
            f.sanitize();
        }
    }

    /// The memories to zero (the panic command); the coefficients stay
    pub fn clear_state(&mut self) {
        for f in self.f1.iter_mut().chain(self.f2.iter_mut()) {
            f.clear_state();
        }
    }
}
