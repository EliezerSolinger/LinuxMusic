//! Distortion (the waveshaper, run at twice the rate), the EQ (up to 8 bands of the analog filter) and the dynamic
//! filter (an LFO and an envelope follower moving a filter of any category).

use libm::{expf, fabsf, logf, powf, sqrtf};

use super::{EffectLfo, Fx, GRID, Smooth, pan_gains, smooth_k};
use crate::analog_filter::AnalogFilter;
use crate::filter::{Filter, FilterParams};
use crate::flush;
use crate::halfband::{Decimator, Interpolator};
use crate::waveshape::wave_shape;

// ---- Distortion --------------------------------------------------------------------------------------------------

#[derive(Debug)]
pub struct Distortion {
    par: [u8; 64],
    insertion: bool,
    lpf: [AnalogFilter; 2],
    hpf: [AnalogFilter; 2],
    up: [Interpolator; 2],
    down: [Decimator; 2],
    pan_l: Smooth,
    pan_r: Smooth,
    cross: Smooth,
    inputvol: Smooth,
    level: Smooth,
    k: f32,
    outvol: f32,
    vol: f32,
}

impl Distortion {
    pub fn new(par: &[u8; 64], sr: f32, insertion: bool) -> Self {
        let mut d = Self {
            par: *par,
            insertion,
            lpf: [AnalogFilter::new(2, 22_000.0, 1.0, 0, sr), AnalogFilter::new(2, 22_000.0, 1.0, 0, sr)],
            hpf: [AnalogFilter::new(3, 20.0, 1.0, 0, sr), AnalogFilter::new(3, 20.0, 1.0, 0, sr)],
            up: [Interpolator::new(), Interpolator::new()],
            down: [Decimator::new(), Decimator::new()],
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            cross: Smooth::new(0.0),
            inputvol: Smooth::new(1.0),
            level: Smooth::new(1.0),
            k: smooth_k(sr),
            outvol: 0.0,
            vol: 0.0,
        };
        d.retarget();
        for s in [&mut d.pan_l, &mut d.pan_r, &mut d.cross, &mut d.inputvol, &mut d.level] {
            s.cur = s.tgt;
        }
        d
    }

    fn retarget(&mut self) {
        let p = &self.par;
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        self.cross.tgt = p[2] as f32 / 127.0;
        let mut iv = powf(5.0, (p[3] as f32 - 32.0) / 127.0);
        if p[6] != 0 {
            iv = -iv;
        }
        self.inputvol.tgt = iv;
        self.level.tgt = crate::db_to_rap(60.0 * p[4] as f32 / 127.0 - 40.0);
        let lp = expf(powf(p[7] as f32 / 127.0, 0.5) * logf(25_000.0)) + 40.0;
        let hp = expf(powf(p[8] as f32 / 127.0, 0.5) * logf(25_000.0)) + 20.0;
        for c in 0..2 {
            self.lpf[c].set_freq_and_q(lp, 1.0);
            self.hpf[c].set_freq_and_q(hp, 1.0);
        }
        let v = p[0] as f32 / 127.0;
        if self.insertion {
            self.outvol = v;
            self.vol = v;
        } else {
            self.outvol = powf(0.01, 1.0 - v) * 4.0;
            self.vol = 1.0;
        }
    }

    /// The waveshaper at twice the rate
    fn shape(&mut self, ch: usize, x: &mut [f32]) {
        let ty = self.par[5].min(13) + 1;
        let drive = self.par[3];
        for s in x.iter_mut() {
            let (a, b) = self.up[ch].push1(*s);
            let mut pair = [a, b];
            wave_shape(&mut pair, ty, drive);
            *s = self.down[ch].push2(pair[0], pair[1]);
        }
    }
}

impl Fx for Distortion {
    fn tick(&mut self) {
        let k = self.k;
        for s in [&mut self.pan_l, &mut self.pan_r, &mut self.cross, &mut self.inputvol, &mut self.level] {
            s.tick(k);
        }
    }

    fn run(&mut self, _ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let n = inl.len();
        let stereo = self.par[9] != 0;
        let pre = self.par[10] != 0;
        let iv = self.inputvol.cur;
        let mut l = [0.0f32; GRID];
        let mut r = [0.0f32; GRID];
        for i in 0..n {
            if stereo {
                l[i] = inl[i] * iv * self.pan_l.cur;
                r[i] = inr[i] * iv * self.pan_r.cur;
            } else {
                l[i] = (inl[i] * self.pan_l.cur + inr[i] * self.pan_r.cur) * iv;
            }
        }
        if pre {
            self.lpf[0].process(&mut l[..n]);
            self.hpf[0].process(&mut l[..n]);
            if stereo {
                self.lpf[1].process(&mut r[..n]);
                self.hpf[1].process(&mut r[..n]);
            }
        }
        self.shape(0, &mut l[..n]);
        if stereo {
            self.shape(1, &mut r[..n]);
        }
        if !pre {
            self.lpf[0].process(&mut l[..n]);
            self.hpf[0].process(&mut l[..n]);
            if stereo {
                self.lpf[1].process(&mut r[..n]);
                self.hpf[1].process(&mut r[..n]);
            }
        }
        if !stereo {
            r[..n].copy_from_slice(&l[..n]);
        }
        let (c, lv) = (self.cross.cur, self.level.cur);
        for i in 0..n {
            outl[i] = (l[i] * (1.0 - c) + r[i] * c) * 2.0 * lv;
            outr[i] = (r[i] * (1.0 - c) + l[i] * c) * 2.0 * lv;
        }
    }

    fn cleanup(&mut self) {
        for c in 0..2 {
            self.lpf[c].cleanup();
            self.hpf[c].cleanup();
            self.up[c].clear();
            self.down[c].clear();
        }
    }

    fn set_par(&mut self, n: usize, v: u8) -> bool {
        self.par[n] = v;
        self.retarget();
        if n == 0 && v == 0 {
            self.cleanup();
        }
        true
    }

    fn volume(&self) -> f32 {
        self.vol
    }

    fn out_volume(&self) -> f32 {
        self.outvol
    }
}

// ---- EQ ----------------------------------------------------------------------------------------------------------

const MAX_BANDS: usize = 8;

#[derive(Debug)]
pub struct Eq {
    par: [u8; 64],
    insertion: bool,
    bands: [[AnalogFilter; 2]; MAX_BANDS],
    active: [bool; MAX_BANDS],
    vol: Smooth,
    k: f32,
    outvol: f32,
}

impl Eq {
    pub fn new(par: &[u8; 64], sr: f32, insertion: bool) -> Self {
        let mk = || AnalogFilter::new(6, 1000.0, 1.0, 0, sr);
        let mut e = Self {
            par: *par,
            insertion,
            bands: core::array::from_fn(|_| [mk(), mk()]),
            active: [false; MAX_BANDS],
            vol: Smooth::new(1.0),
            k: smooth_k(sr),
            outvol: 1.0,
        };
        e.setup_all();
        e.vol.cur = e.vol.tgt;
        e
    }

    fn setup_all(&mut self) {
        for b in 0..MAX_BANDS {
            self.setup_band(b);
        }
        self.outvol = powf(0.005, 1.0 - self.par[0] as f32 / 127.0) * 10.0;
        self.vol.tgt = if self.insertion { self.outvol } else { 1.0 };
    }

    fn setup_band(&mut self, b: usize) {
        let base = 10 + b * 5;
        let (ty, freq, gain, q, stages) = (self.par[base], self.par[base + 1], self.par[base + 2], self.par[base + 3], self.par[base + 4]);
        let ty = if ty > 9 { 0 } else { ty };
        self.active[b] = ty != 0;
        for c in 0..2 {
            let f = &mut self.bands[b][c];
            if ty != 0 {
                f.set_type(ty - 1);
            }
            if f.stages_now() != (stages.min(4)) as usize {
                f.set_stages(stages.min(4) as usize);
            }
            f.set_gain_db(30.0 * (gain as f32 - 64.0) / 64.0);
            f.set_freq_and_q(600.0 * powf(30.0, (freq as f32 - 64.0) / 64.0), powf(30.0, (q as f32 - 64.0) / 64.0));
        }
    }

    /// The response in dB at `freq` (`getfreqresponse`)
    pub fn response_db(&self, freq: f32) -> f32 {
        let mut resp = 1.0f32;
        for b in 0..MAX_BANDS {
            if self.active[b] {
                resp *= self.bands[b][0].response(freq);
            }
        }
        20.0 * libm::log10f(resp * self.outvol)
    }
}

impl Fx for Eq {
    fn tick(&mut self) {
        self.vol.tick(self.k);
    }

    fn run(&mut self, _ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let v = self.vol.cur;
        for i in 0..inl.len() {
            outl[i] = inl[i] * v;
            outr[i] = inr[i] * v;
        }
        for b in 0..MAX_BANDS {
            if self.active[b] {
                self.bands[b][0].process(outl);
                self.bands[b][1].process(outr);
            }
        }
    }

    fn cleanup(&mut self) {
        for b in self.bands.iter_mut().flatten() {
            b.cleanup();
        }
    }

    fn set_par(&mut self, n: usize, v: u8) -> bool {
        self.par[n] = v;
        if n >= 10 && (n - 10) % 5 == 4 {
            return false; // the number of stages: the filter's state is cleared and its size changes
        }
        if n < 10 {
            self.setup_all();
        } else if (n - 10) / 5 < MAX_BANDS {
            self.setup_band((n - 10) / 5);
        }
        true
    }

    fn volume(&self) -> f32 {
        if self.insertion { self.outvol } else { 1.0 }
    }

    fn out_volume(&self) -> f32 {
        self.outvol
    }
}

// ---- Dynamic filter ----------------------------------------------------------------------------------------------

/// The original's per-buffer smoothing, 256 samples at 44.1 kHz
const REF_STEP_S: f32 = 256.0 / 44_100.0;

#[derive(Debug)]
pub struct DynamicFilter {
    par: [u8; 64],
    insertion: bool,
    filter_pars: FilterParams,
    lfo: EffectLfo,
    fl: Filter,
    fr: Filter,
    ms: [f32; 4],
    pan_l: Smooth,
    pan_r: Smooth,
    depth: Smooth,
    ampsns: Smooth,
    ampsmooth: f32,
    k: f32,
    k2: f32,
    outvol: f32,
    vol: f32,
    lfo_now: (f32, f32),
    sr: f32,
}

impl DynamicFilter {
    pub fn new(par: &[u8; 64], fp: &FilterParams, sr: f32, seed: u32, insertion: bool) -> Self {
        let mut d = Self {
            par: *par,
            insertion,
            filter_pars: *fp,
            lfo: EffectLfo::new(sr, seed),
            fl: Filter::new(fp, sr),
            fr: Filter::new(fp, sr),
            ms: [0.0; 4],
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            depth: Smooth::new(0.0),
            ampsns: Smooth::new(0.0),
            ampsmooth: 0.0,
            k: smooth_k(sr),
            k2: 0.0,
            outvol: 0.0,
            vol: 0.0,
            lfo_now: (0.0, 0.0),
            sr,
        };
        d.retarget();
        for s in [&mut d.pan_l, &mut d.pan_r, &mut d.depth, &mut d.ampsns] {
            s.cur = s.tgt;
        }
        d
    }

    fn retarget(&mut self) {
        let p = &self.par;
        (self.lfo.freq, self.lfo.randomness, self.lfo.lfotype, self.lfo.stereo) = (p[2], p[3], p[4], p[5]);
        self.lfo.update();
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        self.depth.tgt = powf(p[6] as f32 / 127.0, 2.0);
        let mut s = powf(p[7] as f32 / 127.0, 2.5) * 10.0;
        if p[8] != 0 {
            s = -s;
        }
        self.ampsns.tgt = s;
        self.ampsmooth = expf(-(p[9] as f32) / 127.0 * 10.0) * 0.99;
        let ampsmooth2 = powf(self.ampsmooth, 0.2) * 0.3;
        // the second stage's smoothing per control step, as the original's per 5.8 ms buffer
        self.k2 = 1.0 - powf(1.0 - ampsmooth2, GRID as f32 / self.sr / REF_STEP_S);
        self.outvol = p[0] as f32 / 127.0;
        self.vol = if self.insertion { self.outvol } else { 1.0 };
    }
}

impl Fx for DynamicFilter {
    fn tick(&mut self) {
        let k = self.k;
        for s in [&mut self.pan_l, &mut self.pan_r, &mut self.depth, &mut self.ampsns] {
            s.tick(k);
        }
        self.lfo_now = self.lfo.step();
        self.ms[1] += (self.ms[0] - self.ms[1]) * self.k2;
        self.ms[2] += (self.ms[1] - self.ms[2]) * self.k2;
        self.ms[3] += (self.ms[2] - self.ms[3]) * self.k2;
        let rms = sqrtf(self.ms[3].max(0.0)) * self.ampsns.cur;
        let (lfol, lfor) = (self.lfo_now.0 * self.depth.cur * 5.0, self.lfo_now.1 * self.depth.cur * 5.0);
        let freq = self.filter_pars.get_freq();
        let q = self.filter_pars.get_q();
        self.fl.set_freq_and_q(FilterParams::real_freq(freq + lfol + rms), q);
        self.fr.set_freq_and_q(FilterParams::real_freq(freq + lfor + rms), q);
    }

    fn run(&mut self, _ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let n = inl.len();
        outl.copy_from_slice(inl);
        outr.copy_from_slice(inr);
        for i in 0..n {
            let x = (fabsf(inl[i]) + fabsf(inr[i])) * 0.5;
            self.ms[0] = flush(self.ms[0] * (1.0 - self.ampsmooth) + x * self.ampsmooth + 1e-10);
        }
        self.fl.process(outl);
        self.fr.process(outr);
        for i in 0..n {
            outl[i] *= self.pan_l.cur;
            outr[i] *= self.pan_r.cur;
        }
    }

    fn cleanup(&mut self) {
        self.fl.cleanup();
        self.fr.cleanup();
        self.ms = [0.0; 4];
    }

    fn set_par(&mut self, n: usize, v: u8) -> bool {
        self.par[n] = v;
        self.retarget();
        true
    }

    fn volume(&self) -> f32 {
        self.vol
    }

    fn out_volume(&self) -> f32 {
        self.outvol
    }
}
