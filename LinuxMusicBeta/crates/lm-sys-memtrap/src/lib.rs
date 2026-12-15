//! A global allocator for tests: it records, per thread, the largest single request and the total requested while a
//! trap is armed, and refuses (by unwinding) a request above a cap. A test binary installs [`Trap`] as its
//! `#[global_allocator]` and wraps the code under test in [`measure`].
//!
//! Safety sheet (I-17): the only unsafe code is the `GlobalAlloc` impl, which forwards every call unchanged to the
//! system allocator after bookkeeping in thread-locals that never allocate.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! {
    static CAP: Cell<usize> = const { Cell::new(usize::MAX) };
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static MAX: Cell<usize> = const { Cell::new(0) };
    static TOTAL: Cell<usize> = const { Cell::new(0) };
}
static OFFENDER: AtomicUsize = AtomicUsize::new(0);

/// The counting allocator
#[derive(Debug, Default)]
pub struct Trap;

fn note(size: usize) {
    let _ = ARMED.try_with(|armed| {
        if !armed.get() {
            return;
        }
        let _ = MAX.try_with(|m| m.set(m.get().max(size)));
        let _ = TOTAL.try_with(|t| t.set(t.get().saturating_add(size)));
        if size > CAP.try_with(Cell::get).unwrap_or(usize::MAX) {
            armed.set(false);
            OFFENDER.store(size, Ordering::SeqCst);
            std::panic::resume_unwind(Box::new(()));
        }
    });
}

// SAFETY: every method forwards to `System` with the same arguments; `note` only touches const-initialised
// thread-locals (no allocation) and may unwind to refuse an over-cap request, which the caller catches in `measure`
unsafe impl GlobalAlloc for Trap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size());
        // SAFETY: same layout as asked of us
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note(l.size());
        // SAFETY: same layout as asked of us
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: `p` came from this allocator with `l`
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note(n);
        // SAFETY: `p` came from this allocator with `l`
        unsafe { System.realloc(p, l, n) }
    }
}

/// What a measured call asked of the allocator
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The largest single request (bytes)
    pub max: usize,
    /// The sum of the requests
    pub total: usize,
    /// The request that was refused for passing the cap (0: none)
    pub refused: usize,
}

/// Runs `f` on this thread with the trap armed. A request above `cap` bytes is refused: `f` unwinds, the result is
/// `None` and the report names the request
pub fn measure<R>(cap: usize, f: impl FnOnce() -> R) -> (Option<R>, Report) {
    CAP.with(|c| c.set(cap));
    MAX.with(|m| m.set(0));
    TOTAL.with(|t| t.set(0));
    OFFENDER.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok();
    ARMED.with(|a| a.set(false));
    let report = Report {
        max: MAX.with(Cell::get),
        total: TOTAL.with(Cell::get),
        refused: OFFENDER.load(Ordering::SeqCst),
    };
    (r, report)
}
