//! F1 test: opens an X11 window, creates the GL 3.3 context on it, prints GL_RENDERER / GL_VERSION
//! and clears the screen with a few colours (drawing an empty `Scene`).
mod common;

use gpui::{DevicePixels, Scene, size};
use lm_gl_renderer::{GlRenderer, GlSurfaceConfig};

fn main() {
    let win = common::TestWindow::new(640, 360, "lm-gl clear");
    let config = GlSurfaceConfig { size: size(DevicePixels(640), DevicePixels(360)), transparent: false };
    let mut renderer = match GlRenderer::new(&win, config) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("LM-GL: renderer creation failed: {e:#}");
            std::process::exit(1);
        }
    };
    let specs = renderer.gpu_specs().unwrap();
    println!("GL_RENDERER = {}", specs.device_name);
    println!("GL_VERSION  = {}", specs.driver_info);
    println!("max texture = {}", renderer.max_texture_size());
    let mut scene = Scene::default();
    scene.finish();
    for i in 0..60 {
        let _ = i;
        renderer.draw(&scene);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    println!("drew 60 frames of an empty scene without error");
}
