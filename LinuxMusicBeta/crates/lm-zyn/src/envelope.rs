//! Envelopes (`EnvelopeParams` + `Envelope`): up to 40 points of (time, value), a sustain point, an optional forced
//! release, a stretch with the note's pitch, and the five modes (amplitude, amplitude in dB, frequency, filter,
//! bandwidth). The ADSR/ASR forms are the *simple mode* of the same data: [`EnvelopeParams::convert_to_free`] turns
//! them into points (the original does this every time a note starts if `freemode` is off; so does [`Envelope::new`],
//! on a copy).
//!
//! The original stepped the envelope once per audio buffer, its times being fractions of the buffer; here every call
//! of [`Envelope::out`] / [`Envelope::out_db`] is a step of `dt` seconds (the engine's fixed control grid), so the
//! envelope is the same for any block size.
//!
//! Defects fixed: the forced release applied the stretch twice; segments shorter than a step could skip the
//! sustain check; an envelope with one point indexed past its data.

use crate::{MAX_ENVELOPE_POINTS, MIN_ENVELOPE_DB};

const MAXP: usize = MAX_ENVELOPE_POINTS;

/// The envelope's parameters, the original's 0..127 integers (`EnvelopeParams`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopeParams {
    /// Time of the segment that ends at point i, 0..127 (index 0 unused)
    pub envdt: [u8; MAXP],
    /// Value of point i, 0..127
    pub envval: [u8; MAXP],
    /// How many points are used
    pub envpoints: u8,
    /// The sustain point (0: none)
    pub envsustain: u8,
    /// Time stretch with the note's pitch, 0..127 (64: none)
    pub envstretch: u8,
    /// A released note goes straight to the release segment from wherever it is
    pub forcedrelease: bool,
    /// Amplitude envelope drawn linearly instead of in dB
    pub linearenvelope: bool,
    /// Whether the points are the truth (free mode) or the ADSR fields (the points are made from them)
    pub freemode: bool,
    /// 1 amplitude (linear), 2 amplitude (dB), 3 frequency, 4 filter, 5 bandwidth
    pub envmode: u8,
    pub a_dt: u8,
    pub d_dt: u8,
    pub r_dt: u8,
    pub a_val: u8,
    pub d_val: u8,
    pub s_val: u8,
    pub r_val: u8,
}

impl EnvelopeParams {
    /// The constructor's defaults of the original (`Penvstretch_`, `Pforcedrelease_`)
    pub fn new(envstretch: u8, forcedrelease: bool) -> Self {
        let mut envdt = [32u8; MAXP];
        envdt[0] = 0;
        Self {
            envdt,
            envval: [64; MAXP],
            envpoints: 1,
            envsustain: 1,
            envstretch,
            forcedrelease,
            linearenvelope: false,
            freemode: true,
            envmode: 1,
            a_dt: 10,
            d_dt: 10,
            r_dt: 10,
            a_val: 64,
            d_val: 64,
            s_val: 64,
            r_val: 64,
        }
    }

    /// Milliseconds of the segment ending at point `i` (`getdt`)
    pub fn get_dt(&self, i: usize) -> f32 {
        (libm::powf(2.0, self.envdt[i.min(MAXP - 1)] as f32 / 127.0 * 12.0) - 1.0) * 10.0
    }

    /// `ADSRinit`: amplitude, linear
    pub fn adsr_init(&mut self, a_dt: u8, d_dt: u8, s_val: u8, r_dt: u8) {
        self.envmode = 1;
        (self.a_dt, self.d_dt, self.s_val, self.r_dt) = (a_dt, d_dt, s_val, r_dt);
        self.freemode = false;
        self.convert_to_free();
    }

    /// `ADSRinit_dB`: amplitude in dB
    pub fn adsr_init_db(&mut self, a_dt: u8, d_dt: u8, s_val: u8, r_dt: u8) {
        self.adsr_init(a_dt, d_dt, s_val, r_dt);
        self.envmode = 2;
        self.convert_to_free();
    }

    /// `ASRinit`: frequency
    pub fn asr_init(&mut self, a_val: u8, a_dt: u8, r_val: u8, r_dt: u8) {
        self.envmode = 3;
        (self.a_val, self.a_dt, self.r_val, self.r_dt) = (a_val, a_dt, r_val, r_dt);
        self.freemode = false;
        self.convert_to_free();
    }

    /// `ADSRinit_filter`
    pub fn adsr_init_filter(&mut self, a_val: u8, a_dt: u8, d_val: u8, d_dt: u8, r_dt: u8, r_val: u8) {
        self.envmode = 4;
        (self.a_val, self.a_dt, self.d_val, self.d_dt, self.r_dt, self.r_val) = (a_val, a_dt, d_val, d_dt, r_dt, r_val);
        self.freemode = false;
        self.convert_to_free();
    }

    /// `ASRinit_bw`: bandwidth
    pub fn asr_init_bw(&mut self, a_val: u8, a_dt: u8, r_val: u8, r_dt: u8) {
        self.asr_init(a_val, a_dt, r_val, r_dt);
        self.envmode = 5;
        self.convert_to_free();
    }

    /// The simple fields as points (`converttofree`)
    pub fn convert_to_free(&mut self) {
        match self.envmode {
            1 | 2 => {
                self.envpoints = 4;
                self.envsustain = 2;
                self.envval[0] = 0;
                self.envdt[1] = self.a_dt;
                self.envval[1] = 127;
                self.envdt[2] = self.d_dt;
                self.envval[2] = self.s_val;
                self.envdt[3] = self.r_dt;
                self.envval[3] = 0;
            }
            3 | 5 => {
                self.envpoints = 3;
                self.envsustain = 1;
                self.envval[0] = self.a_val;
                self.envdt[1] = self.a_dt;
                self.envval[1] = 64;
                self.envdt[2] = self.r_dt;
                self.envval[2] = self.r_val;
            }
            4 => {
                self.envpoints = 4;
                self.envsustain = 2;
                self.envval[0] = self.a_val;
                self.envdt[1] = self.a_dt;
                self.envval[1] = self.d_val;
                self.envdt[2] = self.d_dt;
                self.envval[2] = 64;
                self.envdt[3] = self.r_dt;
                self.envval[3] = self.r_val;
            }
            _ => {}
        }
    }
}

#[inline]
fn db_to_rap(db: f32) -> f32 {
    (libm::powf(10.0, db / 20.0) - 0.01) / 0.99
}

#[inline]
fn rap_to_db(rap: f32) -> f32 {
    20.0 * libm::log10f(rap * 0.99 + 0.01)
}

/// One note's envelope
#[derive(Clone, Debug)]
pub struct Envelope {
    points: usize,
    /// -1: no sustain point
    sustain: i32,
    forced_release: bool,
    linear: bool,
    /// Seconds of the segment ending at point i (stretch included)
    seg: [f32; MAXP],
    val: [f32; MAXP],
    current: usize,
    released: bool,
    t: f32,
    finish: bool,
    outval: f32,
}

impl Envelope {
    /// `basefreq` is the note's frequency (the stretch is relative to 440 Hz)
    pub fn new(params: &EnvelopeParams, basefreq: f32) -> Self {
        let mut p = *params;
        if !p.freemode {
            p.convert_to_free();
        }
        let points = (p.envpoints as usize).clamp(1, MAXP);
        let stretch = libm::powf(440.0 / basefreq.max(1.0), p.envstretch as f32 / 64.0);
        let mut mode = p.envmode;
        // amplitude envelopes: the linear flag chooses between the two forms
        if mode == 1 && !p.linearenvelope {
            mode = 2;
        }
        if mode == 2 && p.linearenvelope {
            mode = 1;
        }
        let mut seg = [0.0; MAXP];
        let mut val = [0.0; MAXP];
        for i in 0..MAXP {
            seg[i] = p.get_dt(i) / 1000.0 * stretch;
            let v = p.envval[i] as f32;
            val[i] = match mode {
                2 => (1.0 - v / 127.0) * -40.0,
                3 => {
                    let m = (libm::powf(2.0, 6.0 * (v - 64.0).abs() / 64.0) - 1.0) * 100.0;
                    if v < 64.0 { -m } else { m }
                }
                4 => (v - 64.0) / 64.0 * 6.0,
                5 => (v - 64.0) / 64.0 * 10.0,
                _ => v / 127.0,
            };
        }
        Self {
            points,
            sustain: if p.envsustain == 0 { -1 } else { p.envsustain as i32 },
            forced_release: p.forcedrelease,
            linear: p.linearenvelope,
            seg,
            val,
            current: 1,
            released: false,
            t: 0.0,
            finish: false,
            outval: 0.0,
        }
    }

    /// Step per call of a segment ending at point `i`: the fraction of it a `dt` covers, or 2 (more than a whole one)
    /// when the segment is shorter than the step
    #[inline]
    fn inc(&self, i: usize, dt: f32) -> f32 {
        let s = self.seg[i.min(MAXP - 1)];
        if s > dt { dt / s } else { 2.0 }
    }

    /// The key is let go (`relasekey`)
    pub fn release(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        if self.forced_release {
            self.t = 0.0;
        }
    }

    pub fn finished(&self) -> bool {
        self.finish
    }

    /// The next value, in the mode's unit (amplitude 0..1, cents, octaves...), one step of `dt` seconds (`envout`)
    pub fn out(&mut self, dt: f32) -> f32 {
        let last = self.points - 1;
        if self.finish {
            self.outval = self.val[last];
            return self.outval;
        }
        // sustaining
        if self.sustain >= 0 && self.current as i32 == self.sustain + 1 && !self.released {
            self.outval = self.val[(self.sustain as usize).min(MAXP - 1)];
            return self.outval;
        }
        if self.released && self.forced_release {
            let tmp = if self.sustain < 0 { last } else { (self.sustain as usize + 1).min(MAXP - 1) };
            let inc = self.inc(tmp, dt);
            let out = if inc < 1.0e-8 { self.val[tmp] } else { self.outval + (self.val[tmp] - self.outval) * self.t };
            self.t += inc;
            if self.t >= 1.0 {
                self.current = (self.sustain + 2).max(0) as usize;
                self.forced_release = false;
                self.t = 0.0;
                if self.current >= self.points || self.sustain < 0 {
                    self.finish = true;
                }
            }
            return out;
        }
        let cur = self.current.min(MAXP - 1);
        let inc = self.inc(cur, dt);
        let out = if inc >= 1.0 {
            self.val[cur]
        } else {
            self.val[cur - 1] + (self.val[cur] - self.val[cur - 1]) * self.t
        };
        self.t += inc;
        if self.t >= 1.0 {
            if self.current >= last {
                self.finish = true;
            } else {
                self.current += 1;
            }
            self.t = 0.0;
        }
        self.outval = out;
        out
    }

    /// The next value of an amplitude envelope as a linear gain, 0..1 (`envout_dB`): the dB form interpolates in dB,
    /// the first segment (the attack) in amplitude
    pub fn out_db(&mut self, dt: f32) -> f32 {
        if self.linear {
            return self.out(dt);
        }
        if self.current == 1 && (!self.released || !self.forced_release) {
            let v1 = db_to_rap(self.val[0]);
            let v2 = db_to_rap(self.val[1]);
            let mut out = v1 + (v2 - v1) * self.t;
            self.t += self.inc(1, dt);
            if self.t >= 1.0 {
                self.t = 0.0;
                self.current += 1;
                out = v2;
                // an envelope of one segment is over with it
                if self.current >= self.points {
                    self.finish = true;
                }
            }
            self.outval = if out > 0.001 { rap_to_db(out) } else { MIN_ENVELOPE_DB };
            out
        } else {
            db_to_rap(self.out(dt))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.001;

    fn adsr(a: u8, d: u8, s: u8, r: u8, db: bool, linear: bool) -> EnvelopeParams {
        let mut p = EnvelopeParams::new(64, false);
        p.linearenvelope = linear;
        if db {
            p.adsr_init_db(a, d, s, r);
        } else {
            p.adsr_init(a, d, s, r);
        }
        p
    }

    fn ms(dt: u8) -> f32 {
        (libm::powf(2.0, dt as f32 / 127.0 * 12.0) - 1.0) * 10.0
    }

    #[test]
    fn times_follow_the_dt_law() {
        // 127 is 40950 ms; 64 is about 10*(2^6.05-1) = 650 ms; 0 is instant
        assert!((ms(127) - 40_950.0).abs() < 0.5);
        let p = EnvelopeParams::new(64, false);
        assert_eq!(p.get_dt(0), 0.0);
        let mut p = p;
        p.envdt[1] = 64;
        assert!((p.get_dt(1) - ms(64)).abs() < 1e-3);
    }

    #[test]
    fn linear_adsr_shape_and_times() {
        // attack ~ 0.3 s, decay ~ 0.3 s to 0.5, release ~ 0.3 s
        let (a, d, r) = (50u8, 50u8, 50u8);
        let p = adsr(a, d, 64, r, false, true);
        let mut e = Envelope::new(&p, 440.0);
        let sec = ms(a) / 1000.0;
        let mut t = 0.0;
        let mut peak: f32 = 0.0;
        let mut at_attack_end = 0.0;
        // up to the end of the attack and the decay
        while t < 3.0 * sec {
            let v = e.out(DT);
            if t <= sec + DT {
                peak = peak.max(v);
                at_attack_end = v;
            }
            t += DT;
        }
        assert!(peak > 0.97, "peak {peak}");
        assert!(at_attack_end > 0.9);
        // sustaining at 64/127
        for _ in 0..1000 {
            let v = e.out(DT);
            assert!((v - 64.0 / 127.0).abs() < 1e-5, "{v}");
        }
        assert!(!e.finished());
        // release: reaches zero after ~ the release time
        e.release();
        let mut n = 0;
        while !e.finished() && n < 100_000 {
            e.out(DT);
            n += 1;
        }
        let secs = n as f32 * DT;
        assert!((secs - sec).abs() < 0.02, "release took {secs} s, wanted {sec}");
        assert!(e.out(DT).abs() < 1e-6);
    }

    #[test]
    fn block_independent_by_construction_and_monotonic_attack() {
        let p = adsr(40, 40, 100, 40, false, true);
        let mut e = Envelope::new(&p, 440.0);
        let mut last = -1.0;
        let sec = ms(40) / 1000.0;
        for _ in 0..(sec / DT) as usize - 2 {
            let v = e.out(DT);
            assert!(v >= last);
            last = v;
        }
    }

    #[test]
    fn db_mode_decays_in_db() {
        // sustain at 0: -40 dB; the decay in dB passes -20 dB (gain ~0.1) half way
        let p = adsr(0, 60, 0, 60, true, false);
        let mut e = Envelope::new(&p, 440.0);
        // attack of 0 ms: first value is the start (0) then the peak
        let mut v = 0.0;
        for _ in 0..3 {
            v = e.out_db(DT);
        }
        assert!(v > 0.9, "after the attack {v}");
        let dsec = ms(60) / 1000.0;
        let steps = (dsec / 2.0 / DT) as usize;
        for _ in 0..steps {
            v = e.out_db(DT);
        }
        // half way down 0 dB -> -40 dB: -20 dB, gain (10^-1 - 0.01)/0.99 = 0.0909
        assert!((v - 0.0909).abs() < 0.01, "{v}");
        // a long time later it sits at the sustain: -40 dB is gain 0 (the offset form)
        for _ in 0..(2.0 * dsec / DT) as usize {
            v = e.out_db(DT);
        }
        assert!(v.abs() < 1e-3, "{v}");
    }

    #[test]
    fn forced_release_goes_from_where_it_is() {
        let mut p = adsr(60, 60, 100, 50, false, true);
        p.forcedrelease = true;
        let mut e = Envelope::new(&p, 440.0);
        let sec = ms(60) / 1000.0;
        // release in the middle of the attack
        for _ in 0..(sec / 2.0 / DT) as usize {
            e.out(DT);
        }
        let before = e.out(DT);
        assert!(before > 0.3 && before < 0.7, "{before}");
        e.release();
        let first = e.out(DT);
        assert!((first - before).abs() < 0.02, "continues from {before}, got {first}");
        let mut last = first;
        let mut n = 0;
        while !e.finished() && n < 100_000 {
            let v = e.out(DT);
            assert!(v <= last + 1e-6, "falls");
            last = v;
            n += 1;
        }
        // the release takes the release segment's time (not the stretch twice)
        let want = ms(50) / 1000.0;
        assert!(((n as f32 * DT) - want).abs() < 0.03, "took {} wanted {want}", n as f32 * DT);
        assert!(last < 0.02);
    }

    #[test]
    fn stretch_with_pitch() {
        // stretch 64: one octave up halves the times (440 -> 880: (440/880)^1)
        let mut p = adsr(70, 10, 127, 10, false, true);
        p.envstretch = 64;
        let time_to_peak = |f: f32| {
            let mut e = Envelope::new(&p, f);
            let mut n = 0;
            while e.out(DT) < 0.99 && n < 200_000 {
                n += 1;
            }
            n as f32 * DT
        };
        let lo = time_to_peak(440.0);
        let hi = time_to_peak(880.0);
        assert!((hi / lo - 0.5).abs() < 0.02, "{hi} {lo}");
    }

    #[test]
    fn free_mode_points_and_sustain() {
        let mut p = EnvelopeParams::new(64, false);
        p.freemode = true;
        p.linearenvelope = true;
        p.envpoints = 4;
        p.envsustain = 2;
        p.envval[..4].copy_from_slice(&[0, 127, 32, 0]);
        p.envdt[1] = 40;
        p.envdt[2] = 40;
        p.envdt[3] = 40;
        let mut e = Envelope::new(&p, 440.0);
        let sec = ms(40) / 1000.0;
        let mut seen_peak = false;
        for _ in 0..(3.0 * sec / DT) as usize {
            if e.out(DT) > 0.99 {
                seen_peak = true;
            }
        }
        assert!(seen_peak);
        assert!((e.out(DT) - 32.0 / 127.0).abs() < 1e-5);
    }

    #[test]
    fn frequency_filter_and_bandwidth_modes() {
        // frequency: value 64 is 0 cents, 127 is (2^6 - 1) * 100 = 6300 cents
        let mut p = EnvelopeParams::new(64, false);
        p.freemode = true;
        p.envmode = 3;
        p.envpoints = 2;
        p.envsustain = 1;
        p.envval[0] = 64;
        p.envval[1] = 127;
        p.envdt[1] = 0;
        let mut e = Envelope::new(&p, 440.0);
        e.out(DT);
        let v = e.out(DT);
        let want = (libm::powf(2.0, 6.0 * 63.0 / 64.0) - 1.0) * 100.0;
        assert!((v - want).abs() < 1.0, "{v} {want}");
        // filter: 6 octaves at the top
        p.envmode = 4;
        let mut e = Envelope::new(&p, 440.0);
        e.out(DT);
        assert!((e.out(DT) - 63.0 / 64.0 * 6.0).abs() < 1e-4);
        // bandwidth: 10
        p.envmode = 5;
        let mut e = Envelope::new(&p, 440.0);
        e.out(DT);
        assert!((e.out(DT) - 63.0 / 64.0 * 10.0).abs() < 1e-4);
    }
}
