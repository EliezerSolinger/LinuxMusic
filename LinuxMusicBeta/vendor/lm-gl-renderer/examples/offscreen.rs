//! Offscreen test: renders the draw_test scene with no window (surfaceless EGL) and writes a PPM.
//! Usage: offscreen <out.ppm>
mod common;

use gpui::{DevicePixels, size};
use lm_gl_renderer::GlRenderer;

use common::scene::{H, W, build_scene};

fn main() {
    let out = std::env::args().nth(1).expect("usage: offscreen <out.ppm>");
    let mut r = GlRenderer::new_offscreen().unwrap_or_else(|e| {
        eprintln!("LM-GL: offscreen renderer creation failed: {e:#}");
        std::process::exit(1)
    });
    let atlas = r.sprite_atlas().clone();
    let scene = build_scene(atlas.as_ref());
    let img = r.render_to_image(&scene, size(DevicePixels(W), DevicePixels(H))).expect("render");
    let mut ppm = format!("P6\n{} {}\n255\n", img.width(), img.height()).into_bytes();
    for p in img.pixels() {
        ppm.extend_from_slice(&p.0[..3]);
    }
    std::fs::write(&out, ppm).expect("write");
    println!("offscreen render ok: {}x{}", img.width(), img.height());
}
