//! Echo, chorus, phaser and alienwah: the effects built on delay lines, all-pass chains and complex feedback.

use libm::{cosf, expf, fabsf, floorf, fmodf, powf, sinf, sqrtf};

use super::{EffectLfo, Fx, GRID, Smooth, pan_gains, smooth_k};
use crate::flush;

fn vol_pair(par: &[u8; 64], insertion: bool, system_curve: bool) -> (f32, f32) {
    // (outvolume, volume)
    let p = par[0] as f32 / 127.0;
    if system_curve && !insertion {
        (powf(0.01, 1.0 - p) * 4.0, 1.0)
    } else if insertion {
        (p, p)
    } else {
        (p, 1.0)
    }
}

// ---- Echo --------------------------------------------------------------------------------------------------------

const ECHO_MAX_DELAY_S: f32 = 2.0;

#[derive(Debug)]
pub struct Echo {
    par: [u8; 64],
    insertion: bool,
    sr: f32,
    len: usize,
    dl: Vec<f32>,
    dr: Vec<f32>,
    pos: [usize; 2],
    delta: [i64; 2],
    ndelta: [i64; 2],
    old: [f32; 2],
    pan_l: Smooth,
    pan_r: Smooth,
    cross: Smooth,
    fb: Smooth,
    hidamp: Smooth,
    k: f32,
    outvol: f32,
    vol: f32,
}

impl Echo {
    pub fn new(par: &[u8; 64], sr: f32, insertion: bool) -> Self {
        let len = (ECHO_MAX_DELAY_S * sr) as usize;
        let mut e = Self {
            par: *par,
            insertion,
            sr,
            len,
            dl: vec![0.0; len],
            dr: vec![0.0; len],
            pos: [0; 2],
            delta: [1; 2],
            ndelta: [1; 2],
            old: [0.0; 2],
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            cross: Smooth::new(0.0),
            fb: Smooth::new(0.0),
            hidamp: Smooth::new(1.0),
            k: smooth_k(sr),
            outvol: 0.0,
            vol: 0.0,
        };
        e.retarget();
        e.pan_l.cur = e.pan_l.tgt;
        e.pan_r.cur = e.pan_r.tgt;
        e.cross.cur = e.cross.tgt;
        e.fb.cur = e.fb.tgt;
        e.hidamp.cur = e.hidamp.tgt;
        e.delta = e.ndelta;
        e
    }

    fn retarget(&mut self) {
        let p = &self.par;
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        self.cross.tgt = p[4] as f32 / 127.0;
        self.fb.tgt = p[5] as f32 / 128.0;
        self.hidamp.tgt = 1.0 - p[6] as f32 / 127.0;
        (self.outvol, self.vol) = vol_pair(p, self.insertion, true);
        let avg = p[2] as f32 / 127.0 * 1.5;
        let mut lr = (powf(2.0, fabsf(p[3] as f32 - 64.0) / 64.0 * 9.0) - 1.0) / 1000.0;
        if p[3] < 64 {
            lr = -lr;
        }
        let dl = avg - lr;
        let dr = avg + lr;
        self.ndelta = [((dl * self.sr) as i64).max(1), ((dr * self.sr) as i64).max(1)];
        self.ndelta[0] = self.ndelta[0].min(self.len as i64 - 1);
        self.ndelta[1] = self.ndelta[1].min(self.len as i64 - 1);
    }
}

impl Fx for Echo {
    fn tick(&mut self) {
        let k = self.k;
        self.pan_l.tick(k);
        self.pan_r.tick(k);
        self.cross.tick(k);
        self.fb.tick(k);
        self.hidamp.tick(k);
    }

    fn run(&mut self, _ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let len = self.len;
        let (cross, fb, hid) = (self.cross.cur, self.fb.cur, self.hidamp.cur);
        for i in 0..inl.len() {
            let mut ldl = self.dl[self.pos[0]];
            let mut rdl = self.dr[self.pos[1]];
            ldl = ldl * (1.0 - cross) + rdl * cross;
            rdl = rdl * (1.0 - cross) + ldl * cross;
            outl[i] = ldl * 2.0;
            outr[i] = rdl * 2.0;
            ldl = inl[i] * self.pan_l.cur - ldl * fb;
            rdl = inr[i] * self.pan_r.cur - rdl * fb;
            self.old[0] = flush(ldl * hid + self.old[0] * (1.0 - hid));
            self.old[1] = flush(rdl * hid + self.old[1] * (1.0 - hid));
            let (wl, wr) = ((self.pos[0] + self.delta[0] as usize) % len, (self.pos[1] + self.delta[1] as usize) % len);
            self.dl[wl] = self.old[0];
            self.dr[wr] = self.old[1];
            self.pos[0] = (self.pos[0] + 1) % len;
            self.pos[1] = (self.pos[1] + 1) % len;
            // the delay time glides (one sixteenth of the way per sample)
            self.delta[0] = (15 * self.delta[0] + self.ndelta[0]) / 16;
            self.delta[1] = (15 * self.delta[1] + self.ndelta[1]) / 16;
        }
    }

    fn cleanup(&mut self) {
        self.dl.fill(0.0);
        self.dr.fill(0.0);
        self.old = [0.0; 2];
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

// ---- Chorus ------------------------------------------------------------------------------------------------------

const MAX_CHORUS_DELAY_MS: f32 = 250.0;

#[derive(Debug)]
pub struct Chorus {
    par: [u8; 64],
    insertion: bool,
    sr: f32,
    lfo: EffectLfo,
    max: usize,
    dl: Vec<f32>,
    dr: Vec<f32>,
    k_w: usize,
    d1: [f32; 2],
    d2: [f32; 2],
    pan_l: Smooth,
    pan_r: Smooth,
    cross: Smooth,
    fb: Smooth,
    depth: Smooth,
    delay: Smooth,
    k: f32,
    outvol: f32,
    vol: f32,
}

impl Chorus {
    pub fn new(par: &[u8; 64], sr: f32, seed: u32, insertion: bool) -> Self {
        let max = (MAX_CHORUS_DELAY_MS / 1000.0 * sr) as usize;
        let mut c = Self {
            par: *par,
            insertion,
            sr,
            lfo: EffectLfo::new(sr, seed),
            max,
            dl: vec![0.0; max],
            dr: vec![0.0; max],
            k_w: 0,
            d1: [0.0; 2],
            d2: [0.0; 2],
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            cross: Smooth::new(0.0),
            fb: Smooth::new(0.0),
            depth: Smooth::new(0.0),
            delay: Smooth::new(0.0),
            k: smooth_k(sr),
            outvol: 0.0,
            vol: 0.0,
        };
        c.retarget();
        for s in [&mut c.pan_l, &mut c.pan_r, &mut c.cross, &mut c.fb, &mut c.depth, &mut c.delay] {
            s.cur = s.tgt;
        }
        let (l, r) = c.lfo.step();
        c.d2 = [c.get_delay(l), c.get_delay(r)];
        c.d1 = c.d2;
        c
    }

    fn retarget(&mut self) {
        let p = &self.par;
        (self.lfo.freq, self.lfo.randomness, self.lfo.lfotype, self.lfo.stereo) = (p[2], p[3], p[4], p[5]);
        self.lfo.update();
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        self.depth.tgt = (powf(8.0, p[6] as f32 / 127.0 * 2.0) - 1.0) / 1000.0;
        self.delay.tgt = (powf(10.0, p[7] as f32 / 127.0 * 2.0) - 1.0) / 1000.0;
        self.fb.tgt = (p[8] as f32 - 64.0) / 64.1;
        self.cross.tgt = p[9] as f32 / 127.0;
        self.outvol = p[0] as f32 / 127.0;
        self.vol = if self.insertion { self.outvol } else { 1.0 };
    }

    fn get_delay(&self, x: f32) -> f32 {
        let r = if self.par[10] > 0 { 0.0 } else { (self.delay.cur + x * self.depth.cur) * self.sr };
        r.min(self.max as f32 - 2.0)
    }
}

impl Fx for Chorus {
    fn tick(&mut self) {
        let k = self.k;
        for s in [&mut self.pan_l, &mut self.pan_r, &mut self.cross, &mut self.fb, &mut self.depth, &mut self.delay] {
            s.tick(k);
        }
        self.d1 = self.d2;
        let (l, r) = self.lfo.step();
        self.d2 = [self.get_delay(l), self.get_delay(r)];
    }

    fn run(&mut self, ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let max = self.max;
        let (cross, fb) = (self.cross.cur, self.fb.cur);
        let sub = self.par[11] > 0;
        for i in 0..inl.len() {
            let x = (ph + i) as f32 / GRID as f32;
            let (il, ir) = (inl[i] * (1.0 - cross) + inr[i] * cross, inr[i] * (1.0 - cross) + inl[i] * cross);
            self.k_w += 1;
            if self.k_w >= max {
                self.k_w = 0;
            }
            for ch in 0..2 {
                let mdel = self.d1[ch] * (1.0 - x) + self.d2[ch] * x;
                let buf = if ch == 0 { &mut self.dl } else { &mut self.dr };
                // one sample further back than the delay, as the original reads (hi-1, hi)
                let pos = self.k_w as f32 - mdel - 1.0 + max as f32 * 2.0;
                let hi = floorf(pos);
                let frac = pos - hi;
                let a = (hi as usize) % max;
                let b = (a + 1) % max;
                let out = buf[a] * (1.0 - frac) + buf[b] * frac;
                buf[self.k_w] = flush(if ch == 0 { il } else { ir } + out * fb);
                let (pg, o) = if ch == 0 { (self.pan_l.cur, &mut outl[i]) } else { (self.pan_r.cur, &mut outr[i]) };
                *o = if sub { -out } else { out } * pg;
            }
        }
    }

    fn cleanup(&mut self) {
        self.dl.fill(0.0);
        self.dr.fill(0.0);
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

// ---- Phaser ------------------------------------------------------------------------------------------------------

const MAX_STAGES: usize = 12;
const ONE_: f32 = 0.99999;
const ZERO_: f32 = 0.00001;

#[derive(Debug)]
pub struct Phaser {
    par: [u8; 64],
    insertion: bool,
    lfo: EffectLfo,
    old: [[f32; MAX_STAGES * 2]; 2],
    xn1: [[f32; MAX_STAGES]; 2],
    yn1: [[f32; MAX_STAGES]; 2],
    hpf: [f32; 2],
    fb_state: [f32; 2],
    oldgain: [f32; 2],
    gain: [f32; 2],
    pan_l: Smooth,
    pan_r: Smooth,
    cross: Smooth,
    feedback: Smooth,
    depth: Smooth,
    width: Smooth,
    phase: Smooth,
    offset: Smooth,
    distortion: Smooth,
    k: f32,
    cfs: f32,
    outvol: f32,
    vol: f32,
}

const PH_OFFSET: [f32; 12] = [
    -0.2509303, 0.9408924, 0.998, -0.3486182, -0.2762545, -0.5215785, 0.2509303, -0.9408924, -0.998, 0.3486182, 0.2762545,
    0.5215785,
];

impl Phaser {
    pub fn new(par: &[u8; 64], sr: f32, seed: u32, insertion: bool) -> Self {
        let mut p = Self {
            par: *par,
            insertion,
            lfo: EffectLfo::new(sr, seed),
            old: [[0.0; MAX_STAGES * 2]; 2],
            xn1: [[0.0; MAX_STAGES]; 2],
            yn1: [[0.0; MAX_STAGES]; 2],
            hpf: [0.0; 2],
            fb_state: [0.0; 2],
            oldgain: [0.0; 2],
            gain: [0.0; 2],
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            cross: Smooth::new(0.0),
            feedback: Smooth::new(0.0),
            depth: Smooth::new(0.0),
            width: Smooth::new(0.0),
            phase: Smooth::new(0.0),
            offset: Smooth::new(0.0),
            distortion: Smooth::new(0.0),
            k: smooth_k(sr),
            cfs: 2.0 * sr * 0.000_000_05,
            outvol: 0.0,
            vol: 0.0,
        };
        p.retarget();
        for s in [&mut p.pan_l, &mut p.pan_r, &mut p.cross, &mut p.feedback, &mut p.depth, &mut p.width, &mut p.phase, &mut p.offset, &mut p.distortion] {
            s.cur = s.tgt;
        }
        p
    }

    fn stages(&self) -> usize {
        (self.par[8] as usize).min(MAX_STAGES)
    }

    fn retarget(&mut self) {
        let p = &self.par;
        (self.lfo.freq, self.lfo.randomness, self.lfo.lfotype, self.lfo.stereo) = (p[2], p[3], p[4], p[5]);
        self.lfo.update();
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        self.depth.tgt = p[6] as f32 / 127.0;
        self.feedback.tgt = (p[7] as f32 - 64.0) / 64.2;
        self.cross.tgt = p[9] as f32 / 127.0;
        self.offset.tgt = p[9] as f32 / 127.0;
        self.phase.tgt = p[11] as f32 / 127.0;
        self.width.tgt = p[11] as f32 / 127.0;
        self.distortion.tgt = p[13] as f32 / 127.0;
        self.outvol = p[0] as f32 / 127.0;
        self.vol = if self.insertion { self.outvol } else { 1.0 };
    }

    fn apply_analog(&mut self, ch: usize, mut x: f32, g: f32) -> f32 {
        let stages = self.stages();
        let (rmin, rmx) = (625.0f32, 625.0f32 / 22_000.0);
        let fb = self.fb_state[ch];
        for j in 0..stages {
            let mis = 1.0 + self.offset.cur * PH_OFFSET[j];
            let d = (1.0 + 2.0 * (0.25 + g) * self.hpf[ch] * self.hpf[ch] * self.distortion.cur) * mis;
            let rconst = 1.0 + mis * rmx;
            let b = (rconst - g) / (d * rmin);
            let gain = (self.cfs - b) / (self.cfs + b);
            self.yn1[ch][j] = flush(gain * (x + self.yn1[ch][j]) - self.xn1[ch][j]);
            self.hpf[ch] = self.yn1[ch][j] + (1.0 - gain) * self.xn1[ch][j];
            self.xn1[ch][j] = x;
            x = self.yn1[ch][j];
            if j == 1 {
                x += fb;
            }
        }
        x
    }

    fn apply_normal(&mut self, ch: usize, mut x: f32, g: f32) -> f32 {
        for j in 0..self.stages() * 2 {
            let tmp = self.old[ch][j];
            self.old[ch][j] = flush(g * tmp + x);
            x = tmp - g * self.old[ch][j];
        }
        x
    }
}

impl Fx for Phaser {
    fn tick(&mut self) {
        let k = self.k;
        for s in [&mut self.pan_l, &mut self.pan_r, &mut self.cross, &mut self.feedback, &mut self.depth, &mut self.width, &mut self.phase, &mut self.offset, &mut self.distortion] {
            s.tick(k);
        }
        self.oldgain = self.gain;
        let (ll, lr) = self.lfo.step();
        let lfo = [ll, lr];
        for ch in 0..2 {
            if self.par[14] != 0 {
                let mut m = lfo[ch] * self.width.cur + (self.depth.cur - 0.5);
                m = m.clamp(ZERO_, ONE_);
                if self.par[12] > 0 {
                    m *= m;
                }
                self.gain[ch] = sqrtf(1.0 - m);
            } else {
                let shape = 2.0;
                let g = (expf(lfo[ch] * shape) - 1.0) / (expf(shape) - 1.0);
                let g = 1.0 - self.phase.cur * (1.0 - self.depth.cur) - (1.0 - self.phase.cur) * g * self.depth.cur;
                self.gain[ch] = g.clamp(ZERO_, ONE_);
            }
        }
    }

    fn run(&mut self, ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let analog = self.par[14] != 0;
        let barber = self.par[4] == 2;
        let sub = self.par[10] > 0;
        for i in 0..inl.len() {
            let x = (ph + i + 1) as f32 / GRID as f32;
            let mut g = [self.oldgain[0] * (1.0 - x) + self.gain[0] * x, self.oldgain[1] * (1.0 - x) + self.gain[1] * x];
            let fbk = self.feedback.cur;
            let mut o = [0.0f32; 2];
            if analog {
                if barber {
                    g[0] = fmodf(g[0] + 0.25, ONE_);
                    g[1] = fmodf(g[1] + 0.25, ONE_);
                }
                let xl = self.apply_analog(0, inl[i] * self.pan_l.cur, g[0]);
                let xr = self.apply_analog(1, inr[i] * self.pan_r.cur, g[1]);
                self.fb_state = [xl * fbk, xr * fbk];
                o = [xl, xr];
            } else {
                let xl = self.apply_normal(0, inl[i] * self.pan_l.cur + self.fb_state[0], g[0]);
                let xr = self.apply_normal(1, inr[i] * self.pan_r.cur + self.fb_state[1], g[1]);
                let c = self.cross.cur;
                let (a, b) = (xl * (1.0 - c) + xr * c, xr * (1.0 - c) + xl * c);
                self.fb_state = [flush(a * fbk), flush(b * fbk)];
                o = [a, b];
            }
            outl[i] = if sub { -o[0] } else { o[0] };
            outr[i] = if sub { -o[1] } else { o[1] };
        }
    }

    fn cleanup(&mut self) {
        self.old = [[0.0; MAX_STAGES * 2]; 2];
        self.xn1 = [[0.0; MAX_STAGES]; 2];
        self.yn1 = [[0.0; MAX_STAGES]; 2];
        self.fb_state = [0.0; 2];
        self.hpf = [0.0; 2];
        self.oldgain = self.gain;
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

// ---- Alienwah ----------------------------------------------------------------------------------------------------

const MAX_ALIENWAH_DELAY: usize = 100;

#[derive(Clone, Copy, Debug, Default)]
struct C {
    re: f32,
    im: f32,
}

impl C {
    fn mul(self, o: C) -> C {
        C { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
}

#[derive(Debug)]
pub struct Alienwah {
    par: [u8; 64],
    insertion: bool,
    lfo: EffectLfo,
    len: usize,
    l: Vec<C>,
    r: Vec<C>,
    k_pos: usize,
    old_c: [C; 2],
    new_c: [C; 2],
    pan_l: Smooth,
    pan_r: Smooth,
    cross: Smooth,
    fb: Smooth,
    depth: Smooth,
    phase: Smooth,
    k: f32,
    outvol: f32,
    vol: f32,
}

impl Alienwah {
    pub fn new(par: &[u8; 64], sr: f32, seed: u32, insertion: bool) -> Self {
        // the delay is in samples of the original's 44.1 kHz, scaled to the rate
        let len = (((par[8] as usize).min(MAX_ALIENWAH_DELAY) as f32 * sr / 44_100.0).round() as usize).max(1);
        let mut a = Self {
            par: *par,
            insertion,
            lfo: EffectLfo::new(sr, seed),
            len,
            l: vec![C::default(); len],
            r: vec![C::default(); len],
            k_pos: 0,
            old_c: [C::default(); 2],
            new_c: [C::default(); 2],
            pan_l: Smooth::new(1.0),
            pan_r: Smooth::new(1.0),
            cross: Smooth::new(0.0),
            fb: Smooth::new(0.0),
            depth: Smooth::new(0.0),
            phase: Smooth::new(0.0),
            k: smooth_k(sr),
            outvol: 0.0,
            vol: 0.0,
        };
        a.retarget();
        for s in [&mut a.pan_l, &mut a.pan_r, &mut a.cross, &mut a.fb, &mut a.depth, &mut a.phase] {
            s.cur = s.tgt;
        }
        a.old_c = [C { re: a.fb.cur, im: 0.0 }; 2];
        a.new_c = a.old_c;
        a
    }

    fn retarget(&mut self) {
        let p = &self.par;
        (self.lfo.freq, self.lfo.randomness, self.lfo.lfotype, self.lfo.stereo) = (p[2], p[3], p[4], p[5]);
        self.lfo.update();
        let (a, b) = pan_gains(p[1]);
        self.pan_l.tgt = a;
        self.pan_r.tgt = b;
        self.depth.tgt = p[6] as f32 / 127.0;
        let mut fb = sqrtf(fabsf((p[7] as f32 - 64.0) / 64.1));
        if fb < 0.4 {
            fb = 0.4;
        }
        if p[7] < 64 {
            fb = -fb;
        }
        self.fb.tgt = fb;
        self.cross.tgt = p[9] as f32 / 127.0;
        self.phase.tgt = (p[10] as f32 - 64.0) / 64.0 * core::f32::consts::PI;
        self.outvol = p[0] as f32 / 127.0;
        self.vol = if self.insertion { self.outvol } else { 1.0 };
    }
}

impl Fx for Alienwah {
    fn tick(&mut self) {
        let k = self.k;
        for s in [&mut self.pan_l, &mut self.pan_r, &mut self.cross, &mut self.fb, &mut self.depth, &mut self.phase] {
            s.tick(k);
        }
        self.old_c = self.new_c;
        let (ll, lr) = self.lfo.step();
        for (ch, l) in [ll, lr].into_iter().enumerate() {
            let a = l * self.depth.cur * core::f32::consts::PI * 2.0 + self.phase.cur;
            self.new_c[ch] = C { re: cosf(a) * self.fb.cur, im: sinf(a) * self.fb.cur };
        }
    }

    fn run(&mut self, ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]) {
        let fb = self.fb.cur;
        for i in 0..inl.len() {
            let x = (ph + i) as f32 / GRID as f32;
            let x1 = 1.0 - x;
            let mut res = [0.0f32; 2];
            for ch in 0..2 {
                let tmp = C {
                    re: self.new_c[ch].re * x + self.old_c[ch].re * x1,
                    im: self.new_c[ch].im * x + self.old_c[ch].im * x1,
                };
                let buf = if ch == 0 { &mut self.l } else { &mut self.r };
                let mut out = tmp.mul(buf[self.k_pos]);
                let (input, pg) = if ch == 0 { (inl[i], self.pan_l.cur) } else { (inr[i], self.pan_r.cur) };
                out.re += (1.0 - fabsf(fb)) * input * pg;
                out.re = flush(out.re);
                out.im = flush(out.im);
                buf[self.k_pos] = out;
                res[ch] = out.re * 10.0 * (fb + 0.1);
            }
            self.k_pos += 1;
            if self.k_pos >= self.len {
                self.k_pos = 0;
            }
            let c = self.cross.cur;
            outl[i] = res[0] * (1.0 - c) + res[1] * c;
            outr[i] = res[1] * (1.0 - c) + res[0] * c;
        }
    }

    fn cleanup(&mut self) {
        self.l.fill(C::default());
        self.r.fill(C::default());
        self.k_pos = 0;
    }

    fn set_par(&mut self, n: usize, v: u8) -> bool {
        self.par[n] = v;
        if n == 8 {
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
