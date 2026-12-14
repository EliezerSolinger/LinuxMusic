//! The PADsynth note (`PADnote`): reads the bank's cyclic sample closest to the note, at the right speed, through
//! the global section (envelopes, LFOs, filter, punch).

use crate::note::{Controls, Gl, TICK, pan_gains, read_cubic};
use crate::pad::PadBank;
use crate::params::PadParams;
use crate::rng::Rng;
use crate::util::{fade_in, fixed_freq};

#[derive(Debug)]
pub struct PadNote {
    sr: f32,
    dt: f32,
    active: bool,
    ending: bool,
    stereo: bool,
    gl: Gl,
    nsample: usize,
    pos_l: f64,
    pos_r: f64,
    basefreq: f32,
    start_freq: f32,
    played: usize,
    fade_len: usize,
}

impl PadNote {
    pub fn new(p: &PadParams, sr: f32) -> Self {
        Self {
            sr,
            dt: TICK as f32 / sr,
            active: false,
            ending: false,
            stereo: p.global.stereo,
            gl: Gl::new(&p.global, sr),
            nsample: 0,
            pos_l: 0.0,
            pos_r: 0.0,
            basefreq: 440.0,
            start_freq: 440.0,
            played: 0,
            fade_len: ((sr * 0.0015) as usize).max(8),
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn finished(&self) -> bool {
        !self.active
    }

    pub fn start(&mut self, p: &PadParams, bank: &PadBank, key: u8, freq: f32, velocity: f32, seed: u32, time_s: f32) {
        let mut rng = Rng::new(seed);
        self.active = !bank.samples.is_empty();
        self.ending = false;
        self.played = 0;
        self.stereo = p.global.stereo;
        self.start_freq = freq;
        self.basefreq = if p.fixed_freq { fixed_freq(p.fixed_freq_et, key) } else { freq };
        let dt = self.dt;
        self.gl.start(&p.global, self.basefreq, velocity, time_s, &mut rng, self.sr, dt, self.stereo);
        if bank.samples.is_empty() {
            return;
        }
        // the closest sample to the note, detune included
        let det = self.gl.detune;
        self.nsample = bank.closest(self.basefreq * libm::powf(2.0, det / 1200.0));
        let size = bank.samples[self.nsample].data.len();
        self.pos_l = (rng.next_f32() * (size - 1) as f32) as usize as f64;
        self.pos_r = if self.stereo { (self.pos_l + (size / 2) as f64) % size as f64 } else { self.pos_l };
    }

    pub fn release(&mut self) {
        self.gl.freq_env.release();
        self.gl.filter_env.release();
        self.gl.amp_env.release();
    }

    pub fn begin_tick(&mut self, p: &PadParams, ctl: &Controls, _freq_now: f32) {
        self.gl.tick(&p.global, ctl, self.dt, self.stereo);
        if self.gl.amp_env.finished() {
            self.ending = true;
        }
    }

    pub fn end_tick(&mut self) {
        if self.ending {
            self.active = false;
        }
    }

    pub fn chunk(&mut self, bank: &PadBank, freq_now: f32, phase: usize, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        let s = &bank.samples[self.nsample];
        let size = s.data.len();
        let ratio = freq_now / self.start_freq.max(1.0e-3);
        let realfreq = self.basefreq * ratio * libm::powf(2.0, self.gl.pitch / 12.0 + self.gl.detune / 1200.0);
        let step = (realfreq / s.basefreq) as f64;
        let mut ol = [0.0f32; TICK];
        let mut or = [0.0f32; TICK];
        for i in 0..n {
            ol[i] = read_cubic(&s.data, self.pos_l);
            or[i] = read_cubic(&s.data, self.pos_r);
            self.pos_l = (self.pos_l + step) % size as f64;
            self.pos_r = (self.pos_r + step) % size as f64;
        }
        for i in 0..n {
            let f = fade_in(self.played + i, self.fade_len);
            ol[i] *= f;
            or[i] *= f;
        }
        self.played += n;
        self.gl.filter_l.process(&mut ol[..n]);
        if self.stereo {
            self.gl.filter_r.process(&mut or[..n]);
        } else {
            or[..n].copy_from_slice(&ol[..n]);
        }
        let (pl, pr) = pan_gains(self.gl.panning);
        let inv = 1.0 / TICK as f32;
        for i in 0..n {
            let t = (phase + i) as f32 * inv;
            let amp = self.gl.old_amp + (self.gl.new_amp - self.gl.old_amp) * t;
            let fade = if self.ending { 1.0 - t } else { 1.0 };
            let g = amp * fade * self.gl.punch.next();
            left[i] += ol[i] * g * pl * 0.5;
            right[i] += or[i] * g * pr * 0.5;
        }
    }
}

clone_fields!(PadNote { sr, dt, active, ending, stereo, gl, nsample, pos_l, pos_r, basefreq, start_freq, played, fade_len });
