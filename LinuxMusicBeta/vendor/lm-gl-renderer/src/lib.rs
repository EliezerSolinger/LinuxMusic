//! OpenGL 3.3 core renderer for gpui on X11.
//!
//! See `docs/plano-renderizador-gl33.md` of the LinuxMusic repository. The public surface mirrors
//! `gpui_wgpu::WgpuRenderer` so that the Linux platform layer can use either.
//!
//! Every GL, shader or EGL failure is printed to stderr with the prefix `LM-GL:`.

mod adapter;
mod atlas;
mod egl;
mod facade;
mod renderer;

pub use adapter::CoreAtlas;
pub use atlas::GlAtlas;
pub use facade::GlRenderer;
pub use renderer::GlSurfaceConfig;

#[cfg(feature = "headless")]
mod headless {
    use std::sync::Arc;

    use gpui::{DevicePixels, PlatformAtlas, PlatformHeadlessRenderer, Scene, Size};

    use crate::GlRenderer;

    /// Offscreen renderer for tests and screenshots: `gpui::PlatformHeadlessRenderer` on an EGL
    /// surfaceless context, the OpenGL counterpart of `gpui_wgpu::WgpuHeadlessRenderer`.
    pub struct GlHeadlessRenderer(GlRenderer);

    impl GlHeadlessRenderer {
        pub fn new() -> anyhow::Result<Self> {
            GlRenderer::new_offscreen().map(Self)
        }
    }

    impl PlatformHeadlessRenderer for GlHeadlessRenderer {
        fn render_scene_to_image(&mut self, scene: &Scene, size: Size<DevicePixels>) -> anyhow::Result<image::RgbaImage> {
            self.0.render_to_image(scene, size)
        }

        fn render_scene(&mut self, scene: &Scene, size: Size<DevicePixels>) -> anyhow::Result<()> {
            self.0.render_offscreen(scene, size)
        }

        fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
            self.0.sprite_atlas().clone()
        }
    }
}

#[cfg(feature = "headless")]
pub use headless::GlHeadlessRenderer;
