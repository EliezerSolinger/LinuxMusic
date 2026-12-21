//! LinuxMusic G1: per-frame cost counters, enabled by `LM_FRAME_STATS=1`.
//!
//! Off by default. Every entry point starts with `enabled()`, which reads a
//! cached `OnceLock<bool>` (one atomic load); no env read or allocation happens
//! per frame. When on, counters are relaxed atomics, and once per window
//! (`WINDOW_SECS`) `tick()` prints one `LM-FRAME:` line to stderr with
//! per-drawn-frame averages.

use crate::scene::Scene;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW_SECS: u64 = 5;

static ENABLED: OnceLock<bool> = OnceLock::new();
static WINDOW_START: Mutex<Option<Instant>> = Mutex::new(None);

pub(crate) static DRAWN: AtomicU64 = AtomicU64::new(0);
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);
pub(crate) static PLATFORM_REQUESTS: AtomicU64 = AtomicU64::new(0);
pub(crate) static DRAW_US: AtomicU64 = AtomicU64::new(0);
pub(crate) static REQUEST_LAYOUT_US: AtomicU64 = AtomicU64::new(0);
pub(crate) static PREPAINT_US: AtomicU64 = AtomicU64::new(0);
pub(crate) static PAINT_US: AtomicU64 = AtomicU64::new(0);
pub(crate) static VIEWS_REBUILT: AtomicU64 = AtomicU64::new(0);
pub(crate) static TAFFY_NODES: AtomicU64 = AtomicU64::new(0);
pub(crate) static HITBOXES: AtomicU64 = AtomicU64::new(0);
pub(crate) static QUADS: AtomicU64 = AtomicU64::new(0);
pub(crate) static SHADOWS: AtomicU64 = AtomicU64::new(0);
pub(crate) static PATHS: AtomicU64 = AtomicU64::new(0);
pub(crate) static UNDERLINES: AtomicU64 = AtomicU64::new(0);
pub(crate) static MONO_SPRITES: AtomicU64 = AtomicU64::new(0);
pub(crate) static POLY_SPRITES: AtomicU64 = AtomicU64::new(0);

/// True when `LM_FRAME_STATS=1`. The env var is read once per process.
#[inline]
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("LM_FRAME_STATS").is_some_and(|v| v == "1"))
}

/// Starts a timing lap; `None` (and no clock read) when disabled.
#[inline]
pub fn start() -> Option<Instant> {
    if enabled() { Some(Instant::now()) } else { None }
}

/// Adds the microseconds elapsed since `t0` to `counter`.
#[inline]
pub fn add_lap(counter: &AtomicU64, t0: Option<Instant>) {
    if let Some(t0) = t0 {
        counter.fetch_add(t0.elapsed().as_micros() as u64, Relaxed);
    }
}

#[inline]
pub fn note_drawn() {
    if enabled() {
        DRAWN.fetch_add(1, Relaxed);
    }
}

/// A frame callback that did not draw (nothing dirty, or throttled).
#[inline]
pub fn note_skipped() {
    if enabled() {
        SKIPPED.fetch_add(1, Relaxed);
    }
}

/// A frame request reached the platform layer (called from the Linux fork).
#[inline]
pub fn note_platform_request() {
    if enabled() {
        PLATFORM_REQUESTS.fetch_add(1, Relaxed);
    }
}

/// A view's `render` ran (its element tree was rebuilt).
#[inline]
pub fn note_view_rebuilt() {
    if enabled() {
        VIEWS_REBUILT.fetch_add(1, Relaxed);
    }
}

/// A taffy node was created this frame.
#[inline]
pub fn note_taffy_node() {
    if enabled() {
        TAFFY_NODES.fetch_add(1, Relaxed);
    }
}

/// Records the scene primitives and hitboxes of a frame that was drawn.
pub fn record_scene(scene: &Scene, hitboxes: usize) {
    if !enabled() {
        return;
    }
    HITBOXES.fetch_add(hitboxes as u64, Relaxed);
    QUADS.fetch_add(scene.quads.len() as u64, Relaxed);
    SHADOWS.fetch_add(scene.shadows.len() as u64, Relaxed);
    PATHS.fetch_add(scene.paths.len() as u64, Relaxed);
    UNDERLINES.fetch_add(scene.underlines.len() as u64, Relaxed);
    MONO_SPRITES.fetch_add(scene.monochrome_sprites.len() as u64, Relaxed);
    POLY_SPRITES.fetch_add(scene.polychrome_sprites.len() as u64, Relaxed);
}

/// Called once per frame callback. Prints the summary line when the window
/// has elapsed; the first call only opens the window.
pub fn tick() {
    if !enabled() {
        return;
    }
    let now = Instant::now();
    let mut start = WINDOW_START.lock().unwrap_or_else(|e| e.into_inner());
    let Some(t0) = *start else {
        *start = Some(now);
        return;
    };
    let elapsed = now.duration_since(t0);
    if elapsed < Duration::from_secs(WINDOW_SECS) {
        return;
    }
    *start = Some(now);
    drop(start);

    let drawn = DRAWN.swap(0, Relaxed);
    let skipped = SKIPPED.swap(0, Relaxed);
    let platform = PLATFORM_REQUESTS.swap(0, Relaxed);
    let per = |c: &AtomicU64| -> f64 {
        let v = c.swap(0, Relaxed) as f64;
        if drawn == 0 { 0.0 } else { v / drawn as f64 }
    };
    let draw_us = per(&DRAW_US);
    let req_us = per(&REQUEST_LAYOUT_US);
    let pre_us = per(&PREPAINT_US);
    let paint_us = per(&PAINT_US);
    let views = per(&VIEWS_REBUILT);
    let taffy = per(&TAFFY_NODES);
    let hit = per(&HITBOXES);
    let quads = per(&QUADS);
    let shadows = per(&SHADOWS);
    let paths = per(&PATHS);
    let underlines = per(&UNDERLINES);
    let mono = per(&MONO_SPRITES);
    let poly = per(&POLY_SPRITES);
    eprintln!(
        "LM-FRAME: window_s={:.1} drawn={drawn} skipped={skipped} platform_requests={platform} \
         per_drawn_frame: draw_us={draw_us:.1} request_layout_us={req_us:.1} prepaint_us={pre_us:.1} \
         paint_us={paint_us:.1} views_rebuilt={views:.1} taffy_nodes={taffy:.1} hitboxes={hit:.1} \
         quads={quads:.1} shadows={shadows:.1} paths={paths:.1} underlines={underlines:.1} \
         mono_sprites={mono:.1} poly_sprites={poly:.1}",
        elapsed.as_secs_f64(),
    );
}
