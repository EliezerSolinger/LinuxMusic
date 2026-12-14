//! The SUBsynth note (`SUBnote`): white noise through a bank of band-pass filters (up to 64 harmonics, 1..5 stages
//! each), with amplitude, frequency and bandwidth envelopes and an optional global filter.
//!
//! The filter coefficients are recomputed on the control step only when something moved them (the frequency or
//! bandwidth envelope, or the pitch changed), as in the original; the stages' recurrences keep their state across
//! recomputations.

use libm::{cosf, sinf, sinhf, sqrtf};

use crate::envelope::Envelope;
use crate::filter::{Filter, FilterParams};
use crate::note::{Controls, TICK, noise_at, pan_gains};
use crate::params::{MAX_SUB_HARMONICS, SubParams};
use crate::rng::Rng;
use crate::util::{Punch, fade_in, fixed_freq, get_detune, global_volume, vel_f};

const MAX_STAGES: usize = 5;

#[derive(Clone, Copy, Debug, Default)]
struct Bp {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    xn1: f32,
    xn2: f32,
    yn1: f32,
    yn2: f32,
    amp: f32,
    freq: f32,
    bw: f32,
}

#[derive(Debug)]
pub struct SubNote {
    sr: f32,
    dt: f32,
    active: bool,
    ending: bool,
    stereo: bool,
    numstages: usize,
    numharm: usize,
    basefreq: f32,
    start_freq: f32,
    volume: f32,
    panning: f32,
    old_amp: f32,
    new_amp: f32,
    overtone_freq: [f32; MAX_SUB_HARMONICS],
    overtone_rolloff: [f32; MAX_SUB_HARMONICS],
    lf: Vec<Bp>,
    rf: Vec<Bp>,
    amp_env: Envelope,
    freq_env: Option<Envelope>,
    bw_env: Option<Envelope>,
    gfilter_l: Option<Filter>,
    gfilter_r: Option<Filter>,
    gfilter_env: Option<Envelope>,
    gf_center: f32,
    gf_q: f32,
    gf_tracking: f32,
    rng: Rng,
    played: usize,
    fade_len: usize,
    punch: Punch,
    last_ratio: f32,
    noise_seed: u32,
}

fn rolloff(freq: f32, sr: f32) -> f32 {
    let (lower_limit, lower_width, upper_width) = (10.0f32, 10.0f32, 200.0f32);
    let upper = sr / 2.0;
    if freq > lower_limit + lower_width && freq < upper - upper_width {
        return 1.0;
    }
    if freq <= lower_limit || freq >= upper {
        return 0.0;
    }
    if freq <= lower_limit + lower_width {
        return (1.0 - cosf(core::f32::consts::PI * (freq - lower_limit) / lower_width)) / 2.0;
    }
    (1.0 - cosf(core::f32::consts::PI * (freq - upper) / upper_width)) / 2.0
}

fn coefs(f: &mut Bp, freq: f32, bw: f32, gain: f32, sr: f32) {
    let freq = freq.min(sr / 2.0 - 200.0);
    let omega = 2.0 * core::f32::consts::PI * freq / sr;
    let sn = sinf(omega);
    let cs = cosf(omega);
    let mut alpha = sn * sinhf(core::f32::consts::LN_2 / 2.0 * bw * omega / sn);
    if alpha > 1.0 {
        alpha = 1.0;
    }
    if alpha > bw {
        alpha = bw;
    }
    f.b0 = alpha / (1.0 + alpha) * f.amp * gain;
    f.b2 = -alpha / (1.0 + alpha) * f.amp * gain;
    f.a1 = -2.0 * cs / (1.0 + alpha);
    f.a2 = (1.0 - alpha) / (1.0 + alpha);
}

impl SubNote {
    pub fn new(p: &SubParams, sr: f32) -> Self {
        let slots = MAX_SUB_HARMONICS * MAX_STAGES;
        Self {
            sr,
            dt: TICK as f32 / sr,
            active: false,
            ending: false,
            stereo: p.stereo,
            numstages: 1,
            numharm: 0,
            basefreq: 440.0,
            start_freq: 440.0,
            volume: 1.0,
            panning: 0.5,
            old_amp: 0.0,
            new_amp: 0.0,
            overtone_freq: [0.0; MAX_SUB_HARMONICS],
            overtone_rolloff: [1.0; MAX_SUB_HARMONICS],
            lf: vec![Bp::default(); slots],
            rf: vec![Bp::default(); if p.stereo { slots } else { 0 }],
            amp_env: Envelope::new(&p.amp_env, 440.0),
            freq_env: None,
            bw_env: None,
            gfilter_l: p.filter_enabled.then(|| Filter::new(&p.filter, sr)),
            gfilter_r: (p.filter_enabled && p.stereo).then(|| Filter::new(&p.filter, sr)),
            gfilter_env: None,
            gf_center: 0.0,
            gf_q: 1.0,
            gf_tracking: 0.0,
            rng: Rng::new(1),
            played: 0,
            fade_len: ((sr * 0.0015) as usize).max(8),
            punch: Punch::default(),
            last_ratio: 1.0,
            noise_seed: 1,
        }
    }

    pub fn finished(&self) -> bool {
        !self.active
    }

    pub fn active(&self) -> bool {
        self.active
    }

    fn init_bp(&mut self, right: bool, idx: usize, freq: f32, bw: f32, amp: f32, mag: f32, start: u8) {
        let sr = self.sr;
        let (a, mut yn1, mut yn2) = (0.1 * mag, 0.0, 0.0);
        if start != 0 {
            let ph = self.rng.next_f32() * 2.0 * core::f32::consts::PI;
            let mut a = a;
            if start == 1 {
                a *= self.rng.next_f32();
            }
            yn1 = a * cosf(ph);
            yn2 = a * cosf(ph + freq * 2.0 * core::f32::consts::PI / sr);
            if freq > sr * 0.96 {
                yn1 = 0.0;
                yn2 = 0.0;
            }
        }
        let f = if right { &mut self.rf[idx] } else { &mut self.lf[idx] };
        *f = Bp { xn1: 0.0, xn2: 0.0, yn1, yn2, amp, freq, bw, ..Bp::default() };
        coefs(f, freq, bw, 1.0, sr);
    }

    pub fn start(&mut self, p: &SubParams, key: u8, freq: f32, velocity: f32, seed: u32, time_s: f32) {
        let _ = time_s;
        self.rng = Rng::new(seed);
        self.noise_seed = self.rng.next_u32();
        self.active = true;
        self.ending = false;
        self.played = 0;
        self.stereo = p.stereo;
        self.start_freq = freq;
        self.last_ratio = 1.0;
        let mut volume = global_volume(p.volume) * vel_f(velocity, p.amp_vel_sense);
        self.panning = if p.panning != 0 { p.panning as f32 / 127.0 } else { self.rng.next_f32() };
        let mut basefreq = if p.fixed_freq { fixed_freq(p.fixed_freq_et, key) } else { freq };
        basefreq *= libm::powf(2.0, get_detune(p.detune_type, p.coarse_detune, p.detune) / 1200.0);
        self.basefreq = basefreq;
        self.gf_center = p.filter.get_freq() + p.filter_vel_scale as f32 / 127.0 * 6.0 * (vel_f(velocity, p.filter_vel_func) - 1.0);
        let mut pos = [0usize; MAX_SUB_HARMONICS];
        let mut harmonics = 0;
        for n in 0..MAX_SUB_HARMONICS {
            if p.hmag[n] != 0 {
                pos[harmonics] = n;
                harmonics += 1;
            }
        }
        self.numharm = harmonics;
        self.numstages = (p.num_stages as usize).clamp(1, MAX_STAGES);
        if harmonics == 0 {
            self.active = false;
            return;
        }
        let mut reduceamp = 0.0;
        let st = self.numstages;
        for n in 0..harmonics {
            let f = basefreq * p.overtone_mult(pos[n]);
            self.overtone_freq[n] = f;
            self.overtone_rolloff[n] = rolloff(f, self.sr);
            let mut bw = libm::powf(10.0, (p.bandwidth as f32 - 127.0) / 127.0 * 4.0) * st as f32;
            bw *= libm::powf(1000.0 / f, (p.bw_scale as f32 - 64.0) / 64.0 * 3.0);
            bw *= libm::powf(100.0, (p.hrelbw[pos[n]] as f32 - 64.0) / 64.0);
            if bw > 25.0 {
                bw = 25.0;
            }
            let gain = sqrtf(1500.0 / (bw * f));
            let hmagnew = 1.0 - p.hmag[pos[n]] as f32 / 127.0;
            let hgain = match p.hmag_type {
                1 => libm::expf(hmagnew * libm::logf(0.01)),
                2 => libm::expf(hmagnew * libm::logf(0.001)),
                3 => libm::expf(hmagnew * libm::logf(0.0001)),
                4 => libm::expf(hmagnew * libm::logf(0.00001)),
                _ => 1.0 - hmagnew,
            };
            let gain = gain * hgain;
            reduceamp += hgain;
            for nph in 0..st {
                let amp = if nph == 0 { gain } else { 1.0 };
                self.init_bp(false, nph + n * st, f, bw, amp, hgain, p.start);
                if p.stereo {
                    self.init_bp(true, nph + n * st, f, bw, amp, hgain, p.start);
                }
            }
        }
        if reduceamp < 0.001 {
            reduceamp = 1.0;
        }
        volume /= reduceamp;
        self.volume = volume;
        let envfreq = if p.fixed_freq { basefreq / 440.0 * freq } else { basefreq };
        self.amp_env = Envelope::new(&p.amp_env, envfreq);
        self.freq_env = p.freq_env_enabled.then(|| Envelope::new(&p.freq_env, envfreq));
        self.bw_env = p.bandwidth_env_enabled.then(|| Envelope::new(&p.bandwidth_env, envfreq));
        if p.filter_enabled {
            self.gf_q = p.filter.get_q();
            if let Some(f) = self.gfilter_l.as_mut() {
                f.restart(&p.filter, self.sr);
            }
            if let Some(f) = self.gfilter_r.as_mut() {
                f.restart(&p.filter, self.sr);
            }
            self.gfilter_env = Some(Envelope::new(&p.filter_env, envfreq));
            self.gf_tracking = p.filter.get_freq_tracking(basefreq);
        }
        self.punch = Punch::default();
        self.new_amp = self.volume * self.amp_env.out_db(self.dt) * 2.0;
        self.old_amp = self.new_amp;
    }

    pub fn release(&mut self) {
        self.amp_env.release();
        if let Some(e) = self.freq_env.as_mut() {
            e.release();
        }
        if let Some(e) = self.bw_env.as_mut() {
            e.release();
        }
        if let Some(e) = self.gfilter_env.as_mut() {
            e.release();
        }
    }

    /// The control step
    pub fn begin_tick(&mut self, _p: &SubParams, ctl: &Controls, freq_now: f32) {
        let dt = self.dt;
        let ratio = freq_now / self.start_freq.max(1.0e-3);
        let moving = self.freq_env.is_some() || self.bw_env.is_some() || (ratio - self.last_ratio).abs() > 1.0e-6 || ctl.bandwidth != 1.0;
        let mut envfreq = 1.0;
        let mut envbw = 1.0;
        if let Some(e) = self.freq_env.as_mut() {
            envfreq = libm::powf(2.0, e.out(dt) / 1200.0);
        }
        envfreq *= ratio;
        if let Some(e) = self.bw_env.as_mut() {
            envbw = libm::powf(2.0, e.out(dt));
        }
        envbw *= ctl.bandwidth;
        if moving {
            self.last_ratio = ratio;
            let tmpgain = 1.0 / sqrtf(envbw * envfreq);
            let st = self.numstages;
            for n in 0..self.numharm {
                self.overtone_rolloff[n] = rolloff(self.overtone_freq[n] * envfreq, self.sr);
                for nph in 0..st {
                    let gain = if nph == 0 { tmpgain } else { 1.0 };
                    let i = nph + n * st;
                    let (f, b) = (self.lf[i].freq, self.lf[i].bw);
                    coefs(&mut self.lf[i], f * envfreq, b * envbw, gain, self.sr);
                    if self.stereo {
                        let (f, b) = (self.rf[i].freq, self.rf[i].bw);
                        coefs(&mut self.rf[i], f * envfreq, b * envbw, gain, self.sr);
                    }
                }
            }
        }
        self.old_amp = self.new_amp;
        self.new_amp = self.volume * self.amp_env.out_db(dt) * 2.0;
        if self.amp_env.finished() {
            self.ending = true;
        }
        if let (Some(fl), Some(env)) = (self.gfilter_l.as_mut(), self.gfilter_env.as_mut()) {
            let pitch = self.gf_center + env.out(dt);
            let f = FilterParams::real_freq(pitch + ctl.filter_cutoff + self.gf_tracking);
            let q = self.gf_q * ctl.filter_q;
            fl.set_freq_and_q(f, q);
            if let Some(fr) = self.gfilter_r.as_mut() {
                fr.set_freq_and_q(f, q);
            }
        }
    }

    pub fn end_tick(&mut self) {
        if self.ending {
            self.active = false;
        }
    }

    fn channel(bank: &mut [Bp], numharm: usize, st: usize, roll: &[f32], seed: u32, counter: u64, out: &mut [f32]) {
        let n = out.len();
        let mut rnd = [0.0f32; TICK];
        for (i, r) in rnd[..n].iter_mut().enumerate() {
            *r = noise_at(seed, counter + i as u64);
        }
        for h in 0..numharm {
            let mut tmp = rnd;
            for nph in 0..st {
                let f = &mut bank[nph + h * st];
                let (b0, b2, a1, a2) = (f.b0, f.b2, -f.a1, -f.a2);
                let (mut x1, mut x2, mut y1, mut y2) = (f.xn1, f.xn2, f.yn1, f.yn2);
                for s in tmp[..n].iter_mut() {
                    let y = *s * b0 + x2 * b2 + y1 * a1 + y2 * a2;
                    x2 = x1;
                    x1 = *s;
                    y2 = y1;
                    y1 = y;
                    *s = y;
                }
                f.xn1 = crate::flush(x1);
                f.xn2 = crate::flush(x2);
                f.yn1 = crate::flush(y1);
                f.yn2 = crate::flush(y2);
            }
            for i in 0..n {
                out[i] += tmp[i] * roll[h];
            }
        }
    }

    pub fn chunk(&mut self, phase: usize, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        let mut ol = [0.0f32; TICK];
        let mut or = [0.0f32; TICK];
        let st = self.numstages;
        let nh = self.numharm;
        let roll = self.overtone_rolloff;
        Self::channel(&mut self.lf, nh, st, &roll, self.noise_seed, self.played as u64, &mut ol[..n]);
        if let Some(f) = self.gfilter_l.as_mut() {
            f.process(&mut ol[..n]);
        }
        if self.stereo {
            Self::channel(&mut self.rf, nh, st, &roll, self.noise_seed ^ 0x5555_5555, self.played as u64, &mut or[..n]);
            if let Some(f) = self.gfilter_r.as_mut() {
                f.process(&mut or[..n]);
            }
        } else {
            or[..n].copy_from_slice(&ol[..n]);
        }
        let (pl, pr) = pan_gains(self.panning);
        let inv = 1.0 / TICK as f32;
        for i in 0..n {
            let t = (phase + i) as f32 * inv;
            let amp = self.old_amp + (self.new_amp - self.old_amp) * t;
            let fade = fade_in(self.played + i, self.fade_len) * if self.ending { 1.0 - t } else { 1.0 };
            let g = amp * fade * self.punch.next();
            left[i] += ol[i] * g * pl * 0.5;
            right[i] += or[i] * g * pr * 0.5;
        }
        self.played += n;
    }
}

clone_fields!(SubNote { sr, dt, active, ending, stereo, numstages, numharm, basefreq, start_freq, volume, panning, old_amp, new_amp, overtone_freq, overtone_rolloff, lf, rf, amp_env, freq_env, bw_env, gfilter_l, gfilter_r, gfilter_env, gf_center, gf_q, gf_tracking, rng, played, fade_len, punch, last_ratio, noise_seed });
