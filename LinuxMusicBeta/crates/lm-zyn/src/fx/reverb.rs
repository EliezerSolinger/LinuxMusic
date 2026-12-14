//! The reverb (`Reverb`): eight comb filters and four all-passes per channel (Freeverb's tunings) after an optional
//! initial delay and low/high cuts; the "bandwidth" type adds the 50-voice delay-line [`Unison`] in front.
//! Type, room size and initial delay size the delay lines: changing them is structural (a new [`super::Effect`]).

use libm::{expf, fabsf, logf, powf, sqrtf};

use super::{Fx, GRID, Smooth, pan_gains, smooth_k};
use crate::analog_filter::AnalogFilter;
use crate::flush;
use crate::rng::Rng;
use crate::unison::Unison;

const COMBS: usize = 8;
const APS: usize = 4;
const COMB_TUNINGS: [i32; COMBS] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const AP_TUNINGS: [i32; APS] = [225, 341, 441, 556];

#[derive(Debug)]
pub struct Reverb {
    par: [u8; 64],
    insertion: bool,
    sr: f32,
    comb: Vec<Vec<f32>>,
    comb_k: [usize; COMBS * 2],
    lpcomb: [f32; COMBS * 2],
    combfb: [Smooth; COMBS * 2],
    comblen: [usize; COMBS * 2],
    ap: Vec<Vec<f32>>,
    ap_k: [usize; APS * 2],
    idelay: Vec<f32>,
    idelay_k: usize,
    idelayfb: f32,
    lpf: AnalogFilter,
    hpf: AnalogFilter,
    use_lpf: bool,
    use_hpf: bool,
    bandwidth: Option<Unison>,
    scratch: [f32; GRID],
    lohifb: Smooth,
    pan_l: Smooth,
    pan_r: Smooth,
    k: f32,
    rs: f32,
    outvol: f32,
    vol: f32,
}

impl Reverb {
    pub fn new(par: &[u8; 64], sr: f32, seed: u32, insertion: bool) -> Self {
        let mut rng = Rng::new(seed);
        let ptype = (par[10] as usize).min(2);
        let mut roomsize_p = par[11];
        if roomsize_p == 0 {
            roomsize_p = 64;
        }
        let mut roomsize = (roomsize_p as f32 - 64.0) / 64.0;
        if roomsize > 0.0 {
            roomsize *= 2.0;
        }
        let roomsize = powf(10.0, roomsize);
        let rs = sqrtf(roomsize);
        let adjust = sr / 44_100.0;
        let mut comblen = [0usize; COMBS * 2];
        let mut comb = Vec::with_capacity(COMBS * 2);
        for i in 0..COMBS * 2 {
            let mut t = if ptype == 0 { 800.0 + (rng.next_f32() * 1400.0).floor() } else { COMB_TUNINGS[i % COMBS] as f32 };
            t *= roomsize;
            if i > COMBS {
                t += 23.0; // (the original's `i > REV_COMBS`: the first right comb is not offset)
            }
            t *= adjust;
            comblen[i] = (t.max(10.0)) as usize;
            comb.push(vec![0.0; comblen[i]]);
        }
        let mut ap = Vec::with_capacity(APS * 2);
        for i in 0..APS * 2 {
            let mut t = if ptype == 0 { 500.0 + (rng.next_f32() * 500.0).floor() } else { AP_TUNINGS[i % APS] as f32 };
            t *= roomsize;
            if i > APS {
                t += 23.0;
            }
            t *= adjust;
            ap.push(vec![0.0; (t.max(10.0)) as usize]);
        }
        let delay_ms = powf(50.0 * par[3] as f32 / 127.0, 2.0) - 1.0;
        let idelay_len = (sr * delay_ms / 1000.0) as usize;
        let idelay = if idelay_len > 1 { vec![0.0; idelay_len] } else { Vec::new() };
        let bandwidth = (ptype == 2).then(|| {
            let mut u = Unison::new(50, 64, 2.0, sr, seed ^ 0x55);
            u.set_size(50);
            u.set_base_frequency(1.0);
            u.set_bandwidth(powf(par[12] as f32 / 127.0, 2.0) * 200.0);
            u
        });
        let mut r = Self {
            par: *par,
            insertion,
            sr,
            comb,
            comb_k: [0; COMBS * 2],
            lpcomb: [0.0; COMBS * 2],
            combfb: [Smooth::new(-0.97); COMBS * 2],
            comblen,
            ap,
            ap_k: [0; APS * 2],
            idelay,
            idelay_k: 0,
            idelayfb: par[4] as f32 / 128.0,
            lpf: AnalogFilter::new(2, 1000.0, 1.0, 0, sr),
            hpf: AnalogFilter::new(3, 1000.0, 1.0, 0, sr),
            use_lpf: false,
            use_hpf: false,
            bandwidth,
            scratch: [0.0; GRID],
            lohifb: Smooth::new(0.0),
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            k: smooth_k(sr),
            rs,
            outvol: 0.0,
            vol: 0.0,
        };
        r.retarget();
        for f in r.combfb.iter_mut() {
            f.cur = f.tgt;
        }
        r.lohifb.cur = r.lohifb.tgt;
        r.pan_l.cur = r.pan_l.tgt;
        r.pan_r.cur = r.pan_r.tgt;
        r
    }

    fn retarget(&mut self) {
        let p = &self.par;
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        let t = powf(60.0, p[2] as f32 / 127.0) - 0.97;
        for i in 0..COMBS * 2 {
            self.combfb[i].tgt = -expf(self.comblen[i] as f32 / self.sr * logf(0.001) / t);
        }
        self.idelayfb = p[4] as f32 / 128.0;
        let lohi = p[9].max(64);
        self.lohifb.tgt = if lohi == 64 {
            0.0
        } else {
            let x = fabsf((lohi as f32 - 64.0) / 64.1);
            x * x
        };
        self.use_hpf = p[8] != 0;
        if self.use_hpf {
            let fr = expf(powf(p[8] as f32 / 127.0, 0.5) * logf(10_000.0)) + 20.0;
            self.hpf.set_freq_and_q(fr, 1.0);
        }
        self.use_lpf = p[7] != 127;
        if self.use_lpf {
            let fr = expf(powf(p[7] as f32 / 127.0, 0.5) * logf(25_000.0)) + 40.0;
            self.lpf.set_freq_and_q(fr, 1.0);
        }
        if let Some(u) = self.bandwidth.as_mut() {
            u.set_bandwidth(powf(p[12] as f32 / 127.0, 2.0) * 200.0);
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
}

impl Fx for Reverb {
    fn tick(&mut self) {
        let k = self.k;
        for f in self.combfb.iter_mut() {
            f.tick(k);
        }
        self.lohifb.tick(k);
        self.pan_l.tick(k);
        self.pan_r.tick(k);
    }

    fn run(&mut self, _ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let n = inl.len();
        if self.par[0] == 0 && self.insertion {
            outl.fill(0.0);
            outr.fill(0.0);
            return;
        }
        let mut input = self.scratch;
        for i in 0..n {
            input[i] = (inl[i] + inr[i]) / 2.0;
        }
        if !self.idelay.is_empty() {
            let len = self.idelay.len();
            for s in input[..n].iter_mut() {
                let tmp = *s + self.idelay[self.idelay_k] * self.idelayfb;
                *s = self.idelay[self.idelay_k];
                self.idelay[self.idelay_k] = flush(tmp);
                self.idelay_k += 1;
                if self.idelay_k >= len {
                    self.idelay_k = 0;
                }
            }
        }
        if let Some(u) = self.bandwidth.as_mut() {
            let src = input;
            u.process(&src[..n], &mut input[..n]);
        }
        if self.use_lpf {
            self.lpf.process(&mut input[..n]);
        }
        if self.use_hpf {
            self.hpf.process(&mut input[..n]);
        }
        let lohifb = self.lohifb.cur;
        for ch in 0..2 {
            let out = if ch == 0 { &mut *outl } else { &mut *outr };
            out.fill(0.0);
            for j in COMBS * ch..COMBS * (ch + 1) {
                let len = self.comblen[j];
                let fbk = self.combfb[j].cur;
                let buf = &mut self.comb[j];
                let mut ck = self.comb_k[j];
                let mut lp = self.lpcomb[j];
                for i in 0..n {
                    let mut fbout = buf[ck] * fbk;
                    fbout = fbout * (1.0 - lohifb) + lp * lohifb;
                    lp = flush(fbout);
                    buf[ck] = flush(input[i] + fbout);
                    out[i] += fbout;
                    ck += 1;
                    if ck >= len {
                        ck = 0;
                    }
                }
                self.comb_k[j] = ck;
                self.lpcomb[j] = lp;
            }
            for j in APS * ch..APS * (ch + 1) {
                let buf = &mut self.ap[j];
                let len = buf.len();
                let mut ak = self.ap_k[j];
                for o in out[..n].iter_mut() {
                    let tmp = buf[ak];
                    buf[ak] = flush(0.7 * tmp + *o);
                    *o = tmp - 0.7 * buf[ak];
                    ak += 1;
                    if ak >= len {
                        ak = 0;
                    }
                }
                self.ap_k[j] = ak;
            }
        }
        let mut lvol = self.rs / COMBS as f32 * self.pan_l.cur;
        let mut rvol = self.rs / COMBS as f32 * self.pan_r.cur;
        if self.insertion {
            lvol *= 2.0;
            rvol *= 2.0;
        }
        for i in 0..n {
            outl[i] *= lvol;
            outr[i] *= rvol;
        }
    }

    fn cleanup(&mut self) {
        for c in self.comb.iter_mut().chain(self.ap.iter_mut()) {
            c.fill(0.0);
        }
        self.idelay.fill(0.0);
        self.lpcomb = [0.0; COMBS * 2];
        self.lpf.cleanup();
        self.hpf.cleanup();
    }

    fn set_par(&mut self, n: usize, v: u8) -> bool {
        self.par[n] = v;
        if matches!(n, 3 | 10 | 11) {
            return false;
        }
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
