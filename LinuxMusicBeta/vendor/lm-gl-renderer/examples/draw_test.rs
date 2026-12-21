//! F2/F3/F6b visual test: draws one of every primitive and keeps the window open for a few
//! seconds so that a screenshot can be taken (`xwd -root`). Frames after the first are identical
//! and must be skipped (F6a); the example prints the skip counters through LM_GL_STATS.
mod common;

use gpui::{DevicePixels, size};
use lm_gl_renderer::{GlRenderer, GlSurfaceConfig};

use common::scene::{H, W, build_scene};

fn main() {
    let win = common::TestWindow::new(W as u16, H as u16, "lm-gl draw test");
    let config = GlSurfaceConfig { size: size(DevicePixels(W), DevicePixels(H)), transparent: false };
    let mut r = GlRenderer::new(&win, config).unwrap_or_else(|e| {
        eprintln!("LM-GL: renderer creation failed: {e:#}");
        std::process::exit(1)
    });
    let atlas = r.sprite_atlas().clone();
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(6);
    let start = std::time::Instant::now();
    let (mut frames, mut drawn) = (0u64, 0u64);
    while start.elapsed().as_secs() < secs {
        let scene = build_scene(atlas.as_ref());
        if r.draw(&scene) {
            drawn += 1;
        }
        frames += 1;
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    println!("frames requested: {frames}, actually drawn: {drawn}, skipped: {}", frames - drawn);
}
