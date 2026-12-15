//! The consuming half of a stream, in the audio callback (docs/streaming-audio.md, section 5): reads the ring the
//! receiver fills, resamples it to the consumer's clock with a ratio steered by a delay-locked loop on the ring's fill
//! level, and never makes an abrupt step: an underrun fades the signal out, the return fades it in, an overrun skips
//! frames under an equal-power crossfade.
//!
//! [`Playout::pull`] neither allocates, locks nor makes a system call: everything it touches was made in
//! [`Playout::new`]. (`tests/realtime.rs` runs it under the allocation trap.)

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use lm_base::Result;
use lm_base::ring::Consumer;
use lm_sys_samplerate::{Quality, Resampler};

use crate::inbound::Mark;
use crate::packet::{MAX_CHANNELS, NO_HEARD};
use crate::stats::{Counters, LatencyMonitor};

/// Length of the fades and of the skip crossfade, in frames
pub const FADE: usize = 64;
/// The most the resample ratio moves from 1
pub const MAX_ADJUST: f64 = 0.005;
/// Loop bandwidth (Hz) and the fill filter's time constant (s): fast while the drift is being acquired, then slow. The
/// fill measured at each block carries a sawtooth from the packets' arrival that beats against the callback's own
/// period at the clocks' difference (up to a few hundred ppm: a fraction of a hertz); a loop narrower than that beat
/// passes little of it into the resample ratio, so the pitch does not wobble
const LOOP_HZ_FAST: f64 = 0.3;
const FILL_TAU_FAST: f64 = 0.15;
const LOOP_HZ_SLOW: f64 = 0.03;
const FILL_TAU_SLOW: f64 = 0.6;
/// Seconds of the fast loop after a start or a flush, and after an underrun
const FAST_START: f64 = 10.0;
const FAST_AFTER_UNDERRUN: f64 = 4.0;

#[derive(Clone, Debug)]
pub struct PlayoutConfig {
    pub rate: u32,
    /// Channels of the ring's frames
    pub channels: usize,
    /// The largest block `pull` is asked for
    pub max_block: usize,
    pub quality: Quality,
    /// The fill the loop aims at, in frames (the receiver may move it in `Auto` mode)
    pub target: Arc<AtomicU32>,
    /// Beyond `target + this` frames of fill the playout skips (docs: 50 ms)
    pub overrun: u32,
    /// In `Auto` mode an underrun raises the target, up to this
    pub auto_max: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    /// Waiting for the buffer to fill (silence)
    Priming,
    Playing,
}

/// What a pull tells the caller
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PullInfo {
    /// Stream position of the first frame of the block (of the frame that was next to be played)
    pub position: Option<u64>,
    /// `heard` of the stream at that frame (uplink streams)
    pub heard: Option<i64>,
    pub state: PlayState,
    /// The block has silence or a fade that real data did not fill
    pub damaged: bool,
}

pub struct Playout {
    cfg: PlayoutConfig,
    ring: Consumer<f32>,
    marks: Consumer<Mark>,
    counters: Arc<Counters>,
    latency: Arc<LatencyMonitor>,
    epoch: Arc<AtomicU32>,
    seen_epoch: u32,
    resampler: Resampler,
    /// Stream index of the next output frame, followed through the resampler by the ratio it ran at (libsamplerate
    /// takes input ahead of what it has output, so the difference of the two counts is no measure of position)
    out_pos: f64,
    scratch_in: Vec<f32>,
    scratch_out: Vec<f32>,
    xfade: Vec<f32>,
    carry: usize,
    popped: u64,
    state: PlayState,
    fill_f: f64,
    integ: f64,
    fade_in: usize,
    last_adj: f64,
    fast_left: f64,
    last: [f32; MAX_CHANNELS],
    cur: Option<Mark>,
}

impl std::fmt::Debug for Playout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playout").field("state", &self.state).field("fill", &self.fill_f).finish()
    }
}

impl Playout {
    /// Allocates everything. Not for the audio thread
    pub fn new(
        cfg: PlayoutConfig,
        ring: Consumer<f32>,
        marks: Consumer<Mark>,
        counters: Arc<Counters>,
        latency: Arc<LatencyMonitor>,
        epoch: Arc<AtomicU32>,
    ) -> Result<Self> {
        let ch = cfg.channels.clamp(1, MAX_CHANNELS);
        let resampler = Resampler::new(cfg.quality, ch, 1.0)?;
        let cap = 2 * cfg.max_block + 512;
        Ok(Self {
            out_pos: 0.0,
            resampler,
            scratch_in: vec![0.0; cap * ch],
            scratch_out: vec![0.0; cfg.max_block * ch],
            xfade: vec![0.0; 2 * FADE * ch],
            carry: 0,
            popped: 0,
            state: PlayState::Priming,
            fill_f: 0.0,
            integ: 0.0,
            fade_in: 0,
            last_adj: 0.0,
            fast_left: FAST_START,
            last: [0.0; MAX_CHANNELS],
            cur: None,
            seen_epoch: epoch.load(Ordering::Relaxed),
            cfg: PlayoutConfig { channels: ch, ..cfg },
            ring,
            marks,
            counters,
            latency,
            epoch,
        })
    }

    pub fn state(&self) -> PlayState {
        self.state
    }

    /// The filtered fill the loop sees, in frames
    pub fn fill_frames(&self) -> f64 {
        self.fill_f
    }

    /// The whole adjustment the last block used (proportional and integral)
    pub fn last_adjustment(&self) -> f64 {
        self.last_adj
    }

    /// The loop's integral term (the drift it found) (for tests and the display)
    pub fn adjustment(&self) -> f64 {
        self.integ
    }

    fn flush(&mut self) {
        let n = self.ring.slots();
        if let Ok(chunk) = self.ring.read_chunk(n) {
            chunk.commit_all();
        }
        while self.marks.pop().is_ok() {}
        self.carry = 0;
        self.popped = 0;
        self.out_pos = 0.0;
        self.cur = None;
        self.state = PlayState::Priming;
        self.integ = 0.0;
        self.fill_f = 0.0;
        self.fast_left = FAST_START;
        self.last = [0.0; MAX_CHANNELS];
        let _ = self.resampler.reset();
    }

    fn locate(&mut self) -> (Option<u64>, Option<i64>) {
        let idx_now = self.out_pos.max(0.0).round() as u64;
        while let Ok(m) = self.marks.peek() {
            if m.idx <= idx_now {
                self.cur = Some(*m);
                let _ = self.marks.pop();
            } else {
                break;
            }
        }
        match self.cur {
            Some(m) => {
                let d = idx_now - m.idx;
                (Some(m.pos + d), (m.heard != NO_HEARD).then(|| m.heard.saturating_add(d as i64)))
            }
            None => (None, None),
        }
    }

    /// Fills `out[c][..frames]` for the stream's channels (other slices are silenced)
    pub fn pull(&mut self, out: &mut [&mut [f32]], frames: usize) -> PullInfo {
        let ch = self.cfg.channels;
        let frames = frames.min(self.cfg.max_block);
        let epoch = self.epoch.load(Ordering::Relaxed);
        if epoch != self.seen_epoch {
            self.seen_epoch = epoch;
            self.flush();
        }
        let (position, heard) = self.locate();
        let target = self.cfg.target.load(Ordering::Relaxed).max(1);
        let dt = frames as f64 / f64::from(self.cfg.rate);
        let fill_now = self.ring.slots() / ch + self.carry;
        let mut damaged = false;

        if self.state == PlayState::Priming {
            if fill_now >= target as usize && self.ring.slots() > 0 {
                self.state = PlayState::Playing;
                self.fill_f = fill_now as f64;
                self.fade_in = FADE;
                let _ = self.resampler.reset();
                self.carry = 0;
                self.out_pos = self.popped as f64;
            } else {
                self.silence(out, frames);
                self.latency.set_playout(target, fill_now as u32);
                return PullInfo { position, heard, state: PlayState::Priming, damaged: true };
            }
        }

        // The loop
        let (hz, tau) = if self.fast_left > 0.0 {
            self.fast_left -= dt;
            (LOOP_HZ_FAST, FILL_TAU_FAST)
        } else {
            (LOOP_HZ_SLOW, FILL_TAU_SLOW)
        };
        self.fill_f += (fill_now as f64 - self.fill_f) * (1.0 - (-dt / tau).exp());
        let w = 2.0 * std::f64::consts::PI * hz;
        let err = (self.fill_f - f64::from(target)) / f64::from(self.cfg.rate);
        self.integ = (self.integ + w * w * err * dt).clamp(-MAX_ADJUST * 0.8, MAX_ADJUST * 0.8);
        let adj = (2.0 * w * err + self.integ).clamp(-MAX_ADJUST, MAX_ADJUST);
        let prev_adj = std::mem::replace(&mut self.last_adj, adj);
        let _ = self.resampler.set_ratio(1.0 / (1.0 + adj));

        if fill_now > target as usize + self.cfg.overrun as usize {
            self.skip(fill_now - target as usize);
        }

        let mut made = 0usize;
        let mut guard = 0;
        while made < frames && guard < 4 {
            guard += 1;
            let want = (((frames - made) as f64) * (1.0 + adj)).ceil() as usize + 16;
            let cap = self.scratch_in.len() / ch;
            let take = want.saturating_sub(self.carry).min(self.ring.slots() / ch).min(cap - self.carry);
            if take > 0 {
                self.read_ring(take);
            }
            if self.carry == 0 {
                break;
            }
            let Ok(done) = self
                .resampler
                .process(&self.scratch_in[..self.carry * ch], &mut self.scratch_out[made * ch..frames * ch])
            else {
                break;
            };
            self.scratch_in.copy_within(done.input_frames * ch..self.carry * ch, 0);
            self.carry -= done.input_frames;
            made += done.output_frames;
            if done.input_frames == 0 && done.output_frames == 0 {
                break;
            }
        }

        // The position the next block starts at: what was output, at the ratio it was output at (the ratio glides over
        // the block, so the mean of its two ends)
        self.out_pos += made as f64 * (1.0 + 0.5 * (prev_adj + adj));

        // The fade in after a priming
        if self.fade_in > 0 {
            let n = self.fade_in.min(made);
            for f in 0..n {
                let g = (FADE - self.fade_in + f) as f32 / FADE as f32;
                for c in 0..ch {
                    self.scratch_out[f * ch + c] *= g;
                }
            }
            self.fade_in -= n;
        }

        if made < frames {
            // Underrun: the signal fades out from where it was, the rest is silence, and the buffer fills again
            damaged = true;
            Counters::add(&self.counters.underruns, 1);
            let start = if made > 0 { made - 1 } else { 0 };
            for c in 0..ch {
                let v = if made > 0 { self.scratch_out[start * ch + c] } else { self.last[c] };
                for f in made..frames {
                    let g = (1.0 - (f - made + 1) as f32 / FADE as f32).max(0.0);
                    self.scratch_out[f * ch + c] = v * g;
                }
            }
            self.state = PlayState::Priming;
            self.fast_left = self.fast_left.max(FAST_AFTER_UNDERRUN);
            if let Some(max) = self.cfg.auto_max {
                let t = self.cfg.target.load(Ordering::Relaxed);
                self.cfg.target.store((t + t / 2 + 16).min(max), Ordering::Relaxed);
            }
        }

        for c in 0..ch {
            self.last[c] = self.scratch_out[(frames - 1) * ch + c];
            if let Some(o) = out.get_mut(c) {
                for f in 0..frames {
                    o[f] = self.scratch_out[f * ch + c];
                }
            }
        }
        for o in out.iter_mut().skip(ch) {
            o[..frames].fill(0.0);
        }
        self.latency.set_playout(target, self.fill_f.max(0.0) as u32);
        PullInfo { position, heard, state: self.state, damaged }
    }

    fn silence(&mut self, out: &mut [&mut [f32]], frames: usize) {
        for o in out.iter_mut() {
            o[..frames].fill(0.0);
        }
        self.last = [0.0; MAX_CHANNELS];
    }

    fn read_ring(&mut self, frames: usize) {
        let ch = self.cfg.channels;
        if let Ok(chunk) = self.ring.read_chunk(frames * ch) {
            let (a, b) = chunk.as_slices();
            let at = self.carry * ch;
            self.scratch_in[at..at + a.len()].copy_from_slice(a);
            self.scratch_in[at + a.len()..at + a.len() + b.len()].copy_from_slice(b);
            chunk.commit_all();
            self.carry += frames;
            self.popped += frames as u64;
        }
    }

    /// Drops `skip` frames of the ring, crossfading the continuation of what was going to play into what follows
    fn skip(&mut self, skip: usize) {
        let ch = self.cfg.channels;
        let avail = self.ring.slots() / ch;
        let cap = self.scratch_in.len() / ch;
        if avail < FADE * 2 || self.carry + FADE > cap {
            return;
        }
        let skip = skip.min(avail - FADE);
        let total = (skip + FADE) * ch;
        let Ok(chunk) = self.ring.read_chunk(total) else { return };
        let (a, b) = chunk.as_slices();
        let sample = |i: usize| if i < a.len() { a[i] } else { b[i - a.len()] };
        for i in 0..FADE * ch {
            let f = i / ch;
            let w = (f as f32 + 0.5) / FADE as f32;
            let (ca, cb) = ((w * std::f32::consts::FRAC_PI_2).cos(), (w * std::f32::consts::FRAC_PI_2).sin());
            self.xfade[i] = sample(i) * ca + sample(skip * ch + i) * cb;
        }
        chunk.commit_all();
        let at = self.carry * ch;
        self.scratch_in[at..at + FADE * ch].copy_from_slice(&self.xfade[..FADE * ch]);
        self.carry += FADE;
        self.popped += (skip + FADE) as u64;
        self.out_pos += skip as f64;
        Counters::add(&self.counters.skips, 1);
    }
}
