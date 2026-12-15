//! The threads this crate starts, counted: every one is spawned through [`spawn`], and [`running`] says how many are
//! alive right now. A test that checks nothing is left behind counts these, not the process's threads, which another
//! test (or the program) may be growing at the same time

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;

static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Decrements the count when the thread's closure ends, by return or by panic
struct Alive;

impl Drop for Alive {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `std::thread::Builder::new().name(name).spawn(f)`, counted
pub fn spawn<T, F>(name: String, f: F) -> io::Result<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    RUNNING.fetch_add(1, Ordering::AcqRel);
    let r = std::thread::Builder::new().name(name).spawn(move || {
        let _alive = Alive;
        f()
    });
    if r.is_err() {
        RUNNING.fetch_sub(1, Ordering::AcqRel);
    }
    r
}

/// How many threads started by this crate are alive
pub fn running() -> usize {
    RUNNING.load(Ordering::Acquire)
}
