//! `GlRenderer`: the public renderer of the crate. By default the gpui adapter over `lm-gl-core-gl`
//! (`adapter.rs`); with `LM_RENDERER=gl-old` the previous self-contained renderer (`renderer.rs`).

use std::sync::Arc;

use anyhow::Result;
use gpui::{DevicePixels, GpuSpecs, PlatformAtlas, Scene, Size};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{
    adapter::CoreAdapterRenderer,
    renderer::{GlSurfaceConfig, LegacyGlRenderer},
};

pub enum GlRenderer {
    Core(Box<CoreAdapterRenderer>),
    Legacy(Box<LegacyGlRenderer>, Arc<dyn PlatformAtlas>),
}

fn want_legacy() -> bool {
    std::env::var("LM_RENDERER").is_ok_and(|v| v.eq_ignore_ascii_case("gl-old"))
}

macro_rules! each {
    ($self:expr, $r:ident => $body:expr) => {
        match $self {
            GlRenderer::Core($r) => $body,
            GlRenderer::Legacy($r, _) => $body,
        }
    };
}

impl GlRenderer {
    pub fn new<W: HasWindowHandle + HasDisplayHandle>(window: &W, config: GlSurfaceConfig) -> Result<Self> {
        if want_legacy() {
            eprintln!("LM-GL: info: LM_RENDERER=gl-old, using the previous renderer");
            let r = LegacyGlRenderer::new(window, config)?;
            let atlas: Arc<dyn PlatformAtlas> = r.sprite_atlas().clone();
            Ok(GlRenderer::Legacy(Box::new(r), atlas))
        } else {
            Ok(GlRenderer::Core(Box::new(CoreAdapterRenderer::new(window, config)?)))
        }
    }

    /// A renderer with no window (surfaceless EGL context) that draws into its own framebuffer;
    /// see [`GlRenderer::render_to_image`]. Used by the offscreen screenshot tests.
    pub fn new_offscreen() -> Result<Self> {
        if want_legacy() {
            let r = LegacyGlRenderer::new_offscreen()?;
            let atlas: Arc<dyn PlatformAtlas> = r.sprite_atlas().clone();
            Ok(GlRenderer::Legacy(Box::new(r), atlas))
        } else {
            Ok(GlRenderer::Core(Box::new(CoreAdapterRenderer::new_offscreen()?)))
        }
    }

    pub fn update_drawable_size(&mut self, size: Size<DevicePixels>) {
        each!(self, r => r.update_drawable_size(size))
    }

    pub fn set_subpixel_layout(&mut self, _is_bgr: bool) {}

    pub fn update_transparency(&mut self, transparent: bool) {
        each!(self, r => r.update_transparency(transparent))
    }

    pub fn viewport_size(&self) -> Size<DevicePixels> {
        each!(self, r => r.viewport_size())
    }

    pub fn sprite_atlas(&self) -> &Arc<dyn PlatformAtlas> {
        match self {
            GlRenderer::Core(r) => r.sprite_atlas(),
            GlRenderer::Legacy(_, atlas) => atlas,
        }
    }

    pub fn supports_dual_source_blending(&self) -> bool {
        false
    }

    pub fn gpu_specs(&self) -> Option<GpuSpecs> {
        each!(self, r => r.gpu_specs())
    }

    pub fn max_texture_size(&self) -> u32 {
        each!(self, r => r.max_texture_size())
    }

    pub fn unconfigure_surface(&mut self) {
        each!(self, r => r.unconfigure_surface())
    }

    pub fn replace_surface<W: HasWindowHandle + HasDisplayHandle>(
        &mut self,
        window: &W,
        config: GlSurfaceConfig,
    ) -> Result<()> {
        match self {
            GlRenderer::Core(r) => {
                r.replace_surface(config);
                Ok(())
            }
            GlRenderer::Legacy(r, _) => r.replace_surface(window, config),
        }
    }

    pub fn destroy(&mut self) {
        each!(self, r => r.destroy())
    }

    /// True after the GL context was lost; the window must then call `recover`.
    pub fn device_lost(&self) -> bool {
        each!(self, r => r.device_lost())
    }

    pub fn needs_redraw(&mut self) -> bool {
        false
    }

    /// Forget the last drawn frame so that the next `draw` really paints (after an Expose, for example).
    pub fn invalidate(&mut self) {
        each!(self, r => r.invalidate())
    }

    pub fn recover<W: HasWindowHandle + HasDisplayHandle>(&mut self, window: &W) -> Result<()> {
        each!(self, r => r.recover(window))
    }

    pub fn draw(&mut self, scene: &Scene) -> bool {
        each!(self, r => r.draw(scene))
    }

    pub fn render_offscreen(&mut self, scene: &Scene, size: Size<DevicePixels>) -> Result<()> {
        each!(self, r => r.render_offscreen(scene, size))
    }

    pub fn render_to_image(&mut self, scene: &Scene, size: Size<DevicePixels>) -> Result<image::RgbaImage> {
        each!(self, r => r.render_to_image(scene, size))
    }
}
