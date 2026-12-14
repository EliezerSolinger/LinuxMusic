//! The allocation guard of this crate's tests (section 3.4): the performer's per-step path must not allocate. The
//! workspace's `assert_no_alloc` traps an allocation inside a guarded closure; the crate has no other global allocator.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// Run `f` with the allocation trap armed: an allocation inside it aborts the test.
pub(crate) fn no_alloc<R>(f: impl FnOnce() -> R) -> R {
    assert_no_alloc(f)
}
