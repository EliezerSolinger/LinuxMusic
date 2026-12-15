//! The lead ring (docs/processamento-antecipado.md, sections 2 and 3): frames rendered ahead of the playhead by the
//! lead engine, read in lock step by the live engine.
//!
//! One ring carries the output of one anticipated node that feeds a live node (all its channels). Frames are
//! numbered by a global counter that only goes up. An **epoch** starts every time the transport is moved (play, stop,
//! locate): the lead thread stores where the epoch starts (`base`) and then its number; the live engine, whose own
//! epoch counts the same commands, adopts the ring when the numbers meet and reads from `base` on, one block after
//! another. Frames of older epochs are never read.
//!
//! Wait-free on both sides, atomics only (no lock, no `unsafe`, no allocation after [`lead_link`]):
//! - the writer never overwrites a frame the reader has not read, so a read in the epoch it was adopted is never torn;
//! - a new epoch makes the older frames dead, so the writer may reuse their slots at once; a reader that was in the
//!   middle of copying them notices (the epoch is read again after the copy, like a seqlock) and plays silence;
//! - a reader that finds fewer frames than it needs plays exact silence for the missing ones, keeps its place (the
//!   writer skips what the reader has gone past) and counts the lost frames.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

const NOT_ADOPTED: u64 = u64::MAX;

struct Shared {
    channels: usize,
    capacity: usize,
    /// `channels` planes of `capacity` frames, as `f32` bits
    data: Box<[AtomicU32]>,
    /// Frames written, global, only the writer stores it
    written: AtomicU64,
    /// Frames read (or skipped), global, only the reader stores it
    read: AtomicU64,
    epoch: AtomicU64,
    base: AtomicU64,
    /// The epoch the reader has adopted ([`NOT_ADOPTED`] before the first)
    adopted: AtomicU64,
    /// Frames the reader needed and did not find
    missing: AtomicU64,
}

impl Shared {
    fn slot(&self, ch: usize, global: u64) -> &AtomicU32 {
        &self.data[ch * self.capacity + (global % self.capacity as u64) as usize]
    }
}

/// The lead engine's end. Cloning shares the ring: a new program of the lead engine is given a clone of the writer of
/// a boundary that stays, and only one program is ever running, so one writer writes at a time (the swap is atomic)
#[derive(Clone)]
pub struct LeadWriter {
    shared: Arc<Shared>,
}

/// The live engine's end. Cloning shares the ring and its position, so a new program can be given the same reader
#[derive(Clone)]
pub struct LeadReader {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for LeadReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeadReader").field("channels", &self.shared.channels).finish()
    }
}

impl std::fmt::Debug for LeadWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeadWriter").field("channels", &self.shared.channels).finish()
    }
}

/// A ring of `channels` channels holding at most `capacity` frames
pub fn lead_link(channels: usize, capacity: usize) -> (LeadWriter, LeadReader) {
    assert!(channels > 0 && capacity > 0, "an empty lead ring");
    let shared = Arc::new(Shared {
        channels,
        capacity,
        data: (0..channels * capacity).map(|_| AtomicU32::new(0)).collect(),
        written: AtomicU64::new(0),
        read: AtomicU64::new(0),
        epoch: AtomicU64::new(0),
        base: AtomicU64::new(0),
        adopted: AtomicU64::new(NOT_ADOPTED),
        missing: AtomicU64::new(0),
    });
    (LeadWriter { shared: shared.clone() }, LeadReader { shared })
}

impl LeadWriter {
    pub fn channels(&self) -> usize {
        self.shared.channels
    }

    /// The epoch the ring is in
    pub fn epoch(&self) -> u64 {
        self.shared.epoch.load(Ordering::Acquire)
    }

    /// Frames the ring can hold
    pub fn capacity(&self) -> usize {
        self.shared.capacity
    }

    /// Like [`write`](Self::write), reading channel `c`'s `n` frames at `buffer[offset(c)..]` (what the renderer
    /// does with a node's block: no list of slices is made)
    pub fn write_from(&mut self, buffer: &[f32], n: usize, offset: impl Fn(usize) -> usize) {
        let s = &*self.shared;
        let written = s.written.load(Ordering::Relaxed);
        let skip = (s.read.load(Ordering::Acquire).saturating_sub(written)).min(n as u64) as usize;
        for ch in 0..s.channels {
            let o = offset(ch);
            for (k, x) in buffer[o..o + n].iter().enumerate().skip(skip) {
                s.slot(ch, written + k as u64).store(x.to_bits(), Ordering::Relaxed);
            }
        }
        s.written.store(written + n as u64, Ordering::Release);
    }

    /// Starts epoch `e` here: what was written before is dead
    pub fn begin_epoch(&mut self, e: u64) {
        let s = &*self.shared;
        s.base.store(s.written.load(Ordering::Relaxed), Ordering::Relaxed);
        s.epoch.store(e, Ordering::Release);
        // The frames written from now on must not become visible before the epoch store (the reader's seqlock)
        fence(Ordering::Release);
    }

    /// Frames that can be written now without overwriting unread ones
    pub fn free(&self) -> usize {
        let s = &*self.shared;
        let written = s.written.load(Ordering::Relaxed);
        let from = s.read.load(Ordering::Acquire).max(s.base.load(Ordering::Relaxed));
        s.capacity.saturating_sub(written.saturating_sub(from) as usize)
    }

    /// Frames of the current epoch written and not yet read
    pub fn queued(&self) -> usize {
        let s = &*self.shared;
        let written = s.written.load(Ordering::Relaxed);
        let from = s.read.load(Ordering::Acquire).max(s.base.load(Ordering::Relaxed));
        written.saturating_sub(from) as usize
    }

    /// Frames of the current epoch written so far (what a session waits on before it moves the live transport)
    pub fn primed(&self) -> usize {
        let s = &*self.shared;
        s.written.load(Ordering::Relaxed).saturating_sub(s.base.load(Ordering::Relaxed)) as usize
    }

    /// Writes `n` frames (`channels[c][..n]`); the caller has checked [`free`](Self::free). Frames the reader has
    /// already gone past (it ran dry) are rendered but not stored
    pub fn write(&mut self, channels: &[&[f32]], n: usize) {
        let s = &*self.shared;
        debug_assert!(channels.len() >= s.channels && n <= s.capacity);
        let written = s.written.load(Ordering::Relaxed);
        let skip = (s.read.load(Ordering::Acquire).saturating_sub(written)).min(n as u64) as usize;
        for (ch, src) in channels.iter().take(s.channels).enumerate() {
            for (k, x) in src[..n].iter().enumerate().skip(skip) {
                s.slot(ch, written + k as u64).store(x.to_bits(), Ordering::Relaxed);
            }
        }
        s.written.store(written + n as u64, Ordering::Release);
    }
}

impl LeadReader {
    pub fn channels(&self) -> usize {
        self.shared.channels
    }

    /// Whether the writer has written anything in the epoch the ring is in (before that, a reader finds nothing
    /// because nothing was due yet, not because the writer is late)
    pub fn flowing(&self) -> bool {
        let s = &*self.shared;
        s.written.load(Ordering::Acquire) > s.base.load(Ordering::Relaxed)
    }

    /// Frames the reader needed and did not find, since the ring was made
    pub fn missing(&self) -> u64 {
        self.shared.missing.load(Ordering::Relaxed)
    }

    /// Reads the next `n` frames of epoch `want` into `buffer`, channel `c` at `offset(c)`. Frames that are not
    /// there are exact silence; returns how many (0 when all were). The reader's place moves by `n` either way
    pub fn read(&self, want: u64, n: usize, buffer: &mut [f32], offset: impl Fn(usize) -> usize) -> usize {
        let s = &*self.shared;
        if s.epoch.load(Ordering::Acquire) == want && s.adopted.load(Ordering::Relaxed) != want {
            s.read.store(s.base.load(Ordering::Relaxed), Ordering::Release);
            s.adopted.store(want, Ordering::Relaxed);
        }
        let adopted = s.adopted.load(Ordering::Relaxed) == want;
        let at = s.read.load(Ordering::Relaxed);
        let have = if adopted { s.written.load(Ordering::Acquire).saturating_sub(at) as usize } else { 0 };
        let mut got = have.min(n);
        for ch in 0..s.channels {
            let o = offset(ch);
            let dst = &mut buffer[o..o + n];
            for (k, d) in dst.iter_mut().enumerate().take(got) {
                *d = f32::from_bits(s.slot(ch, at + k as u64).load(Ordering::Relaxed));
            }
        }
        // A new epoch may have reused the slots while they were copied: then none of it is played
        fence(Ordering::Acquire);
        if got > 0 && s.epoch.load(Ordering::Relaxed) != want {
            got = 0;
        }
        for ch in 0..s.channels {
            let o = offset(ch);
            buffer[o + got..o + n].fill(0.0);
        }
        if adopted {
            s.read.store(at + n as u64, Ordering::Release);
        }
        let lost = n - got;
        if lost > 0 {
            s.missing.fetch_add(lost as u64, Ordering::Relaxed);
        }
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(r: &LeadReader, want: u64, n: usize) -> (Vec<f32>, usize) {
        let mut b = vec![9.0; n];
        let lost = r.read(want, n, &mut b, |_| 0);
        (b, lost)
    }

    #[test]
    fn frames_come_out_in_order_and_a_dry_ring_is_silence() {
        let (mut w, r) = lead_link(1, 8);
        w.begin_epoch(0);
        w.write(&[&[1.0, 2.0, 3.0]], 3);
        assert_eq!(read(&r, 0, 2), (vec![1.0, 2.0], 0));
        assert_eq!(read(&r, 0, 3), (vec![3.0, 0.0, 0.0], 2));
        // The reader went past: the writer renders those frames but does not store them
        w.write(&[&[4.0, 5.0, 6.0]], 3);
        assert_eq!(read(&r, 0, 1), (vec![6.0], 0));
        assert_eq!(read(&r, 0, 2), (vec![0.0, 0.0], 2));
        w.write(&[&[7.0]], 1);
        w.write(&[&[8.0, 9.0, 10.0]], 3);
        assert_eq!(read(&r, 0, 1), (vec![9.0], 0));
        assert_eq!(r.missing(), 4);
    }

    #[test]
    fn the_writer_never_overwrites_unread_frames() {
        let (mut w, r) = lead_link(1, 4);
        w.begin_epoch(0);
        assert_eq!(w.free(), 4);
        w.write(&[&[1.0, 2.0, 3.0, 4.0]], 4);
        assert_eq!(w.free(), 0);
        assert_eq!(read(&r, 0, 3).0, vec![1.0, 2.0, 3.0]);
        assert_eq!(w.free(), 3);
        w.write(&[&[5.0, 6.0, 7.0]], 3);
        assert_eq!(read(&r, 0, 4).0, vec![4.0, 5.0, 6.0, 7.0]);
    }

    #[test]
    fn a_new_epoch_kills_older_frames_and_waits_for_the_reader_to_arrive() {
        let (mut w, r) = lead_link(2, 8);
        w.begin_epoch(0);
        w.write(&[&[1.0; 6], &[1.0; 6]], 6);
        let mut b = vec![0.0; 8];
        assert_eq!(r.read(0, 2, &mut b, |c| c * 4), 0);
        // The lead thread moved on to epoch 1 before the reader's command: the reader (still in 0) gets silence
        w.begin_epoch(1);
        assert_eq!(w.free(), 8, "stale frames do not hold the writer back");
        assert_eq!(w.primed(), 0);
        w.write(&[&[5.0; 3], &[6.0; 3]], 3);
        assert_eq!(w.primed(), 3);
        assert_eq!(r.read(0, 2, &mut b, |c| c * 4), 2);
        // The reader catches up and starts epoch 1 at its first frame
        let lost = r.read(1, 3, &mut b, |c| c * 4);
        assert_eq!(lost, 0);
        assert_eq!(&b[..3], &[5.0; 3]);
        assert_eq!(&b[4..7], &[6.0; 3]);
    }

    #[test]
    fn it_survives_a_writer_and_a_reader_on_two_threads() {
        let (mut w, r) = lead_link(1, 64);
        let total = 200_000u32;
        let t = std::thread::spawn(move || {
            w.begin_epoch(0);
            let mut next = 0u32;
            while next < total {
                let n = w.free().min(37).min((total - next) as usize);
                if n == 0 {
                    std::thread::yield_now();
                    continue;
                }
                let block: Vec<f32> = (next..next + n as u32).map(|x| x as f32).collect();
                w.write(&[&block], n);
                next += n as u32;
            }
        });
        let mut seen = 0u32;
        let mut b = vec![0.0; 16];
        while seen < total {
            let n = 16.min((total - seen) as usize);
            let lost = r.read(0, n, &mut b, |_| 0);
            for (k, x) in b[..n - lost].iter().enumerate() {
                assert_eq!(*x, (seen + k as u32) as f32, "frame {} torn or out of order", seen + k as u32);
            }
            seen += n as u32;
        }
        t.join().unwrap();
    }
}
