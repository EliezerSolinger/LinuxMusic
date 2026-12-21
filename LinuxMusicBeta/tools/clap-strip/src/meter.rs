//! Live meters: the levels the audio thread measures and the window draws (item 7 of `docs/roteiro-mestre.md` 5n).
//!
//! Audio side (`Shared`): a few `AtomicU32` slots holding `f32` bits. `process` writes with `peak_max` (a lock-free
//! maximum: for a non-negative `f32` the bit pattern orders like the number, so `fetch_max` on the bits is the
//! maximum of the numbers) and the window reads with `take` (a swap with 0), so a peak between two window polls is
//! never lost. No allocation, no lock, no syscall: a few instructions per sample (the peak and the sum of squares of
//! the output) and a handful of atomic operations per block.
//!
//! Window side (`View`): turns the slots into dB, holds a peak for 300 ms and lets it fall at 20 dB/s (`Ballistic`),
//! and says whether anything moved by a visible step (0.5 dB), so the window redraws only then.
//!
//! Pure: no X, no GL. This file is the same in `tools/clap-strip` and `tools/clap-master`.

use std::sync::atomic::{AtomicU32, Ordering};

/// Slots of `Shared`
pub const IN_PEAK_L: usize = 0;
pub const IN_PEAK_R: usize = 1;
pub const OUT_PEAK_L: usize = 2;
pub const OUT_PEAK_R: usize = 3;
pub const OUT_RMS_L: usize = 4;
pub const OUT_RMS_R: usize = 5;
/// Gain reductions, dB, positive (strip: A = compressor, B = gate; SSL bus: A, B = left, right; limiter: left, right;
/// maximizer: A)
pub const GR_A: usize = 6;
pub const GR_B: usize = 7;
const SLOTS: usize = 8;

/// A peak is held this long (ms) before it falls
pub const HOLD_MS: f32 = 300.0;
/// ... and then falls at this rate (dB per second)
pub const FALL_DB_PER_S: f32 = 20.0;
/// A change smaller than this (dB) is not drawn
pub const STEP_DB: f32 = 0.5;
/// The lowest level shown (dBFS); at or below it a meter is empty
pub const FLOOR_DB: f32 = -100.0;
/// Below this the meters count as idle (nothing is drawn again while they stay there)
pub const IDLE_DB: f32 = -90.0;
/// The gain-reduction meter's full scale (dB)
pub const GR_MAX_DB: f32 = 20.0;

/// The audio thread's measurements, shared with the window (one per plugin instance)
pub struct Shared {
    slots: [AtomicU32; SLOTS],
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    pub fn new() -> Self {
        Self { slots: std::array::from_fn(|_| AtomicU32::new(0)) }
    }

    /// Raises `slot` to `v` if `v` is larger (negative and NaN values are ignored). Audio thread.
    #[inline]
    pub fn peak_max(&self, slot: usize, v: f32) {
        if v > 0.0 && v.is_finite() {
            self.slots[slot].fetch_max(v.to_bits(), Ordering::Relaxed);
        }
    }

    /// Sets `slot` (negative and NaN become 0). Audio thread.
    #[inline]
    pub fn put(&self, slot: usize, v: f32) {
        let v = if v > 0.0 && v.is_finite() { v } else { 0.0 };
        self.slots[slot].store(v.to_bits(), Ordering::Relaxed);
    }

    /// Reads `slot` and resets it to 0 (the next block raises it again). Window thread.
    pub fn take(&self, slot: usize) -> f32 {
        f32::from_bits(self.slots[slot].swap(0, Ordering::Relaxed))
    }
}

/// Peak and sum of squares of each side of a block
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockStats {
    pub peak: [f32; 2],
    pub sum_sq: [f32; 2],
}

/// The peak (largest absolute sample) and the sum of squares of each side of `frames`. A NaN sample is skipped.
#[inline]
pub fn block_stats(frames: &[[f32; 2]]) -> BlockStats {
    let mut peak = [0.0f32; 2];
    let mut sum_sq = [0.0f32; 2];
    for f in frames {
        for c in 0..2 {
            let a = f[c].abs();
            if a > peak[c] {
                peak[c] = a;
            }
            if a.is_finite() {
                sum_sq[c] += a * a;
            }
        }
    }
    BlockStats { peak, sum_sq }
}

/// The peak of each side of `frames` only (for the input, before the processing)
#[inline]
pub fn block_peak(frames: &[[f32; 2]]) -> [f32; 2] {
    let mut peak = [0.0f32; 2];
    for f in frames {
        for c in 0..2 {
            let a = f[c].abs();
            if a > peak[c] {
                peak[c] = a;
            }
        }
    }
    peak
}

/// A linear level in dBFS, not below `FLOOR_DB`
pub fn to_db(lin: f32) -> f32 {
    if lin > 1e-5 { (20.0 * lin.log10()).max(FLOOR_DB) } else { FLOOR_DB }
}

/// The meter's ballistics for a value where more is higher (a level in dB, or a gain reduction in dB): a rise is
/// taken at once and held for `HOLD_MS`, then the value falls at `FALL_DB_PER_S`, never below the input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ballistic {
    pub value: f32,
    hold_ms: f32,
    floor: f32,
}

impl Ballistic {
    pub fn new(floor: f32) -> Self {
        Self { value: floor, hold_ms: 0.0, floor }
    }

    /// Advances by `dt_ms` with the newest measurement `input`
    pub fn update(&mut self, dt_ms: f32, input: f32) {
        let input = input.max(self.floor);
        if input >= self.value {
            self.value = input;
            self.hold_ms = HOLD_MS;
        } else if self.hold_ms > 0.0 {
            self.hold_ms -= dt_ms;
        } else {
            self.value = (self.value - FALL_DB_PER_S * dt_ms / 1000.0).max(input).max(self.floor);
        }
    }
}

/// What the window draws: levels in dBFS (`FLOOR_DB` when silent) and gain reductions in dB (0 or more)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub in_peak: [f32; 2],
    pub out_peak: [f32; 2],
    pub out_rms: [f32; 2],
    pub gr: [f32; 2],
}

impl Frame {
    pub const SILENT: Frame = Frame { in_peak: [FLOOR_DB; 2], out_peak: [FLOOR_DB; 2], out_rms: [FLOOR_DB; 2], gr: [0.0; 2] };

    fn steps(&self) -> [i32; 10] {
        let q = |v: f32| (v / STEP_DB).round() as i32;
        [
            q(self.in_peak[0]),
            q(self.in_peak[1]),
            q(self.out_peak[0]),
            q(self.out_peak[1]),
            q(self.out_rms[0]),
            q(self.out_rms[1]),
            q(self.gr[0]),
            q(self.gr[1]),
            0,
            0,
        ]
    }

    /// Whether every level is at rest below `IDLE_DB` and no gain is reduced
    pub fn idle(&self) -> bool {
        self.in_peak.iter().chain(&self.out_peak).chain(&self.out_rms).all(|&v| v <= IDLE_DB) && self.gr.iter().all(|&g| g < 0.05)
    }
}

/// The window's view of the meters: ballistics for each bar and the last drawn step of each
pub struct View {
    in_peak: [Ballistic; 2],
    out_peak: [Ballistic; 2],
    out_rms: [Ballistic; 2],
    gr: [Ballistic; 2],
    shown: [i32; 10],
}

impl Default for View {
    fn default() -> Self {
        Self::new()
    }
}

impl View {
    pub fn new() -> Self {
        let l = Ballistic::new(FLOOR_DB);
        let g = Ballistic::new(0.0);
        Self { in_peak: [l; 2], out_peak: [l; 2], out_rms: [l; 2], gr: [g; 2], shown: Frame::SILENT.steps() }
    }

    /// Reads the shared slots (resetting them), advances the ballistics by `dt_ms`, and returns whether the picture
    /// moved by a visible step since the last call that returned true
    pub fn poll(&mut self, shared: &Shared, dt_ms: f32) -> bool {
        for c in 0..2 {
            self.in_peak[c].update(dt_ms, to_db(shared.take(IN_PEAK_L + c)));
            self.out_peak[c].update(dt_ms, to_db(shared.take(OUT_PEAK_L + c)));
            self.out_rms[c].update(dt_ms, to_db(shared.take(OUT_RMS_L + c)));
            self.gr[c].update(dt_ms, shared.take(GR_A + c).min(60.0));
        }
        let steps = self.frame().steps();
        if steps != self.shown {
            self.shown = steps;
            true
        } else {
            false
        }
    }

    pub fn frame(&self) -> Frame {
        Frame {
            in_peak: [self.in_peak[0].value, self.in_peak[1].value],
            out_peak: [self.out_peak[0].value, self.out_peak[1].value],
            out_rms: [self.out_rms[0].value, self.out_rms[1].value],
            gr: [self.gr[0].value, self.gr[1].value],
        }
    }
}

/// The marks of a level scale (dBFS), spaced evenly along the bar
pub const LEVEL_MARKS: [f32; 7] = [-60.0, -40.0, -30.0, -20.0, -12.0, -6.0, 0.0];

/// The position (0..1) of a level on the bar, piecewise linear through `LEVEL_MARKS`
pub fn level_pos(db: f32) -> f32 {
    let n = LEVEL_MARKS.len() - 1;
    if !(db > LEVEL_MARKS[0]) {
        return 0.0;
    }
    if db >= LEVEL_MARKS[n] {
        return 1.0;
    }
    for k in 0..n {
        let (a, b) = (LEVEL_MARKS[k], LEVEL_MARKS[k + 1]);
        if db < b {
            return (k as f32 + (db - a) / (b - a)) / n as f32;
        }
    }
    1.0
}

/// The fraction (0..1) of the gain-reduction bar a reduction of `db` fills (0 to `GR_MAX_DB`)
pub fn gr_fraction(db: f32) -> f32 {
    (db / GR_MAX_DB).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amp: f32, n: usize) -> Vec<[f32; 2]> {
        // 997 Hz at 48 kHz, whole periods are not needed: the peak is reached within a few hundred samples
        (0..n)
            .map(|k| {
                let s = amp * (2.0 * std::f32::consts::PI * 997.0 * k as f32 / 48000.0).sin();
                [s, s * 0.5]
            })
            .collect()
    }

    #[test]
    fn a_sine_of_known_amplitude_reads_its_dbfs() {
        // 0.5 peak = -6.02 dBFS; its RMS is the peak / sqrt 2 = -9.03 dBFS (a whole number of periods: 48000 frames)
        let frames = sine(0.5, 48000);
        let s = block_stats(&frames);
        assert!((to_db(s.peak[0]) - -6.02).abs() < 0.01, "peak {}", to_db(s.peak[0]));
        let rms = (s.sum_sq[0] / frames.len() as f32).sqrt();
        assert!((to_db(rms) - -9.03).abs() < 0.02, "rms {}", to_db(rms));
        // the right side is half as loud: 6.02 dB lower
        assert!((to_db(s.peak[1]) - -12.04).abs() < 0.01);
        assert_eq!(block_peak(&frames), s.peak);
        // full scale and silence
        assert!((to_db(1.0)).abs() < 1e-6);
        assert_eq!(to_db(0.0), FLOOR_DB);
    }

    #[test]
    fn nan_is_skipped_and_the_slots_are_a_lock_free_maximum() {
        let s = block_stats(&[[f32::NAN, 0.25], [0.5, f32::NAN]]);
        assert_eq!(s.peak, [0.5, 0.25]);
        let sh = Shared::new();
        sh.peak_max(OUT_PEAK_L, 0.2);
        sh.peak_max(OUT_PEAK_L, 0.7);
        sh.peak_max(OUT_PEAK_L, 0.3);
        sh.peak_max(OUT_PEAK_L, f32::NAN);
        sh.peak_max(OUT_PEAK_L, -4.0);
        assert_eq!(sh.take(OUT_PEAK_L), 0.7);
        assert_eq!(sh.take(OUT_PEAK_L), 0.0, "take resets");
        sh.put(GR_A, 3.5);
        assert_eq!(sh.take(GR_A), 3.5);
    }

    #[test]
    fn a_peak_is_held_300_ms_then_falls_20_db_per_second() {
        let mut b = Ballistic::new(FLOOR_DB);
        b.update(33.0, -6.0);
        assert_eq!(b.value, -6.0);
        // silence: held for 300 ms (9 ticks of 33 ms = 297 ms), still -6
        for _ in 0..9 {
            b.update(33.0, FLOOR_DB);
        }
        assert_eq!(b.value, -6.0, "held");
        b.update(33.0, FLOOR_DB); // hold runs out (-3 ms left), no fall yet
        assert_eq!(b.value, -6.0);
        // one second of falling: 20 dB lower
        for _ in 0..100 {
            b.update(10.0, FLOOR_DB);
        }
        assert!((b.value - -26.0).abs() < 0.01, "fell to {}", b.value);
        // a new higher peak is taken at once, a lower one while falling does not lift it
        b.update(10.0, -10.0);
        assert_eq!(b.value, -10.0);
        b.update(10.0, -50.0);
        assert_eq!(b.value, -10.0, "held again");
        // the value never goes under the floor
        let mut g = Ballistic::new(0.0);
        g.update(1000.0, 12.0);
        for _ in 0..200 {
            g.update(100.0, 0.0);
        }
        assert_eq!(g.value, 0.0);
    }

    #[test]
    fn the_view_redraws_only_on_a_visible_step_and_goes_quiet_when_idle() {
        let sh = Shared::new();
        let mut v = View::new();
        assert!(!v.poll(&sh, 33.0), "silence at start: nothing to draw");
        assert!(v.frame().idle());
        // a -6 dBFS peak: a step
        sh.peak_max(OUT_PEAK_L, 0.5);
        assert!(v.poll(&sh, 33.0));
        // the same level again (held): no step, no redraw
        sh.peak_max(OUT_PEAK_L, 0.5);
        assert!(!v.poll(&sh, 33.0));
        // 0.1 dB louder is under the step; 1 dB louder is not
        sh.peak_max(OUT_PEAK_L, 0.5 * 1.0116);
        let moved_small = v.poll(&sh, 33.0);
        sh.peak_max(OUT_PEAK_L, 0.5 * 1.12);
        assert!(v.poll(&sh, 33.0) || moved_small);
        // silence: after hold and fall it reaches the floor, redraws on the way, then stays quiet
        let mut draws = 0;
        for _ in 0..400 {
            if v.poll(&sh, 33.0) {
                draws += 1;
            }
        }
        assert!(draws > 0, "the fall is drawn");
        assert!(v.frame().idle(), "fell to {:?}", v.frame().out_peak);
        for _ in 0..100 {
            assert!(!v.poll(&sh, 33.0), "idle: no redraw");
        }
    }

    #[test]
    fn the_scale_is_monotonic_and_hits_its_marks() {
        assert_eq!(level_pos(-100.0), 0.0);
        assert_eq!(level_pos(0.0), 1.0);
        assert_eq!(level_pos(6.0), 1.0);
        assert!((level_pos(-30.0) - 2.0 / 6.0).abs() < 1e-6);
        assert!((level_pos(-9.0) - 4.5 / 6.0).abs() < 1e-6);
        let mut last = -1.0;
        for k in 0..=1200 {
            let p = level_pos(-60.0 + k as f32 * 0.05);
            assert!(p >= last);
            last = p;
        }
        assert_eq!(gr_fraction(-3.0), 0.0);
        assert_eq!(gr_fraction(10.0), 0.5);
        assert_eq!(gr_fraction(99.0), 1.0);
    }
}
