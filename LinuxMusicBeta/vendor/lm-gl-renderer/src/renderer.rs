use std::{mem::size_of, sync::Arc};

use anyhow::{Context as _, Result, anyhow};
use glow::HasContext;
use gpui::{
    DevicePixels, GpuSpecs, MonochromeSprite, PolychromeSprite, PrimitiveBatch, Quad, Scene, Shadow, Size, Underline,
    get_gamma_correction_ratios,
};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{atlas::GlAtlas, egl::EglContext};

const COMMON: &str = include_str!("shaders/common.glsl");

/// Path vertex in the GPU buffer: xy, st (f32 x 4) and the index of the path in the frame (i32).
const PATH_VERTEX_WORDS: usize = 5;
const PATH_VERTEX_BYTES: usize = PATH_VERTEX_WORDS * 4;
/// Per-path record in the texture buffer: bounds and Background, 6 texels (uvec4) of 4 words.
const PATH_RECORD_TEXELS: usize = 6;
const PATH_RECORD_WORDS: usize = PATH_RECORD_TEXELS * 4;
/// Consecutive `eglSwapBuffers` failures after which the context counts as lost.
const SWAP_FAILURES_LOST: u32 = 60;

#[derive(Clone, Copy, Debug)]
pub struct GlSurfaceConfig {
    pub size: Size<DevicePixels>,
    pub transparent: bool,
}

struct Program {
    program: glow::Program,
    u_viewport: Option<glow::UniformLocation>,
    u_premultiplied: Option<glow::UniformLocation>,
    u_gamma_ratios: Option<glow::UniformLocation>,
    u_contrast: Option<glow::UniformLocation>,
    u_atlas_size: Option<glow::UniformLocation>,
    u_tex: Option<glow::UniformLocation>,
    u_path: Option<glow::UniformLocation>,
    u_path_base: Option<glow::UniformLocation>,
}

#[derive(Default, Clone, Copy)]
struct Stats {
    frames_drawn: u64,
    frames_skipped: u64,
    batches: u64,
    quads: u64,
    shadows: u64,
    paths: u64,
    underlines: u64,
    mono: u64,
    subpixel: u64,
    poly: u64,
    surfaces: u64,
}

struct Programs {
    quad: Program,
    shadow: Program,
    underline: Program,
    mono: Program,
    poly: Program,
    path_raster: Program,
}

struct Vaos {
    quad: glow::VertexArray,
    shadow: glow::VertexArray,
    underline: glow::VertexArray,
    mono: glow::VertexArray,
    poly: glow::VertexArray,
    path_raster: glow::VertexArray,
}

pub struct LegacyGlRenderer {
    // Field order matters for drop: GL objects are released explicitly in `destroy`.
    egl: Option<EglContext>,
    gl: glow::Context,
    programs: Programs,
    vaos: Vaos,
    instance_vbo: glow::Buffer,
    instance_capacity: usize,
    /// Path records of one batch, read by `path_raster.glsl` through `path_tex`.
    path_buffer: glow::Buffer,
    path_tex: glow::Texture,
    max_path_texels: usize,
    atlas: Arc<GlAtlas>,
    size: Size<DevicePixels>,
    max_texture_size: u32,
    transparent: bool,
    has_alpha: bool,
    gamma_ratios: [f32; 4],
    contrast: f32,
    renderer_name: String,
    version_string: String,
    path_words: Vec<u32>,
    path_records: Vec<u32>,
    path_vertex_starts: Vec<usize>,
    offsets: [usize; 6],
    last_hash: Option<u64>,
    stats_enabled: bool,
    stats: Stats,
    last_stats_print: std::time::Instant,
    error_count: u32,
    swap_errors: u32,
    consecutive_swap_failures: u32,
    /// Set when the GL context is lost; nothing is drawn until `recover` succeeds.
    context_lost: bool,
    warned_zero_size: bool,
    /// Offscreen mode: frames go to this framebuffer instead of the window's.
    target_fbo: Option<glow::Framebuffer>,
    offscreen: Option<Offscreen>,
}

struct Offscreen {
    size: (i32, i32),
    fbo: glow::Framebuffer,
    texture: glow::Texture,
}

impl LegacyGlRenderer {
    pub fn new<W: HasWindowHandle + HasDisplayHandle>(window: &W, config: GlSurfaceConfig) -> Result<Self> {
        Self::create(window, config, None)
    }

    fn create<W: HasWindowHandle + HasDisplayHandle>(
        window: &W,
        config: GlSurfaceConfig,
        atlas: Option<Arc<GlAtlas>>,
    ) -> Result<Self> {
        let display = window
            .display_handle()
            .map_err(|e| anyhow!("no display handle: {e}"))?
            .as_raw();
        let handle = window
            .window_handle()
            .map_err(|e| anyhow!("no window handle: {e}"))?
            .as_raw();
        let egl = EglContext::new(display, handle).context("creating the EGL/GL context")?;
        let vsync = std::env::var("LM_GL_VSYNC").map(|v| v != "0").unwrap_or(true);
        egl.set_swap_interval(if vsync { 1 } else { 0 });
        Self::init(egl, config, vsync, atlas)
    }

    /// A renderer with no window (surfaceless EGL context) that draws into its own framebuffer;
    /// see [`LegacyGlRenderer::render_to_image`]. Used by the offscreen screenshot tests.
    pub fn new_offscreen() -> Result<Self> {
        let egl = EglContext::new_headless().context("creating the offscreen EGL/GL context")?;
        let config = GlSurfaceConfig { size: gpui::size(DevicePixels(1), DevicePixels(1)), transparent: false };
        Self::init(egl, config, false, None)
    }

    fn init(egl: EglContext, config: GlSurfaceConfig, vsync: bool, atlas: Option<Arc<GlAtlas>>) -> Result<Self> {
        // SAFETY: the context is current on this thread; the loader resolves GL entry points.
        let gl = unsafe { glow::Context::from_loader_function(|name| egl.proc_address(name)) };

        // SAFETY: context current.
        let (renderer_name, version_string, max_texture_size, max_path_texels) = unsafe {
            (
                gl.get_parameter_string(glow::RENDERER),
                gl.get_parameter_string(glow::VERSION),
                gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE).max(1024) as u32,
                gl.get_parameter_i32(glow::MAX_TEXTURE_BUFFER_SIZE).max(65536) as usize,
            )
        };
        log::info!("LM-GL: {renderer_name} / {version_string} ({} context)", egl.profile);
        // One line that tells what happened on a machine we cannot inspect (always printed).
        eprintln!(
            "LM-GL: info: GL_RENDERER={renderer_name} | GL_VERSION={version_string} | context={} | {} | vsync={} | initial size={}x{} transparent={}",
            egl.profile, egl.config_info, vsync, config.size.width.0, config.size.height.0, config.transparent
        );

        let programs = Programs {
            quad: Program::new(&gl, "quad", include_str!("shaders/quad.glsl"))?,
            shadow: Program::new(&gl, "shadow", include_str!("shaders/shadow.glsl"))?,
            underline: Program::new(&gl, "underline", include_str!("shaders/underline.glsl"))?,
            mono: Program::new(&gl, "mono", include_str!("shaders/mono.glsl"))?,
            poly: Program::new(&gl, "poly", include_str!("shaders/poly.glsl"))?,
            path_raster: Program::new(&gl, "path_raster", include_str!("shaders/path_raster.glsl"))?,
        };

        assert_eq!(size_of::<Quad>(), 160);
        assert_eq!(size_of::<Shadow>(), 112);
        assert_eq!(size_of::<Underline>(), 64);
        assert_eq!(size_of::<MonochromeSprite>(), 112);
        assert_eq!(size_of::<PolychromeSprite>(), 120);

        // SAFETY: context current.
        let (vaos, instance_vbo, path_buffer, path_tex) = unsafe {
            let mk = || gl.create_vertex_array().map_err(|e| anyhow!("create_vertex_array: {e}"));
            let vaos = Vaos {
                quad: mk()?,
                shadow: mk()?,
                underline: mk()?,
                mono: mk()?,
                poly: mk()?,
                path_raster: mk()?,
            };
            let instance_vbo = gl.create_buffer().map_err(|e| anyhow!("create_buffer: {e}"))?;
            // Per-instance (divisor 1) integer attributes for the instanced programs.
            for (vao, count) in [
                (vaos.quad, 10),
                (vaos.shadow, 7),
                (vaos.underline, 4),
                (vaos.mono, 7),
                (vaos.poly, 6),
            ] {
                gl.bind_vertex_array(Some(vao));
                for i in 0..count {
                    gl.enable_vertex_attrib_array(i);
                    gl.vertex_attrib_divisor(i, 1);
                }
            }
            // Path rasterization: per-vertex (divisor 0), position+st and the path index.
            gl.bind_vertex_array(Some(vaos.path_raster));
            gl.enable_vertex_attrib_array(0);
            gl.enable_vertex_attrib_array(1);
            gl.bind_vertex_array(None);
            // Per-path records live in a texture buffer (RGBA32UI) read with texelFetch.
            let path_buffer = gl.create_buffer().map_err(|e| anyhow!("create_buffer: {e}"))?;
            let path_tex = gl.create_texture().map_err(|e| anyhow!("create_texture: {e}"))?;
            // A buffer name must be bound once before another object can refer to it.
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(path_buffer));
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_texture(glow::TEXTURE_BUFFER, Some(path_tex));
            gl.tex_buffer(glow::TEXTURE_BUFFER, glow::RGBA32UI, Some(path_buffer));
            gl.bind_texture(glow::TEXTURE_BUFFER, None);
            (vaos, instance_vbo, path_buffer, path_tex)
        };

        let gamma = std::env::var("ZED_FONTS_GAMMA")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.8_f32)
            .clamp(1.0, 2.2);
        let contrast = std::env::var("ZED_FONTS_GRAYSCALE_ENHANCED_CONTRAST")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0_f32)
            .max(0.0);
        let has_alpha = egl.alpha_size > 0;
        let atlas = atlas.unwrap_or_else(|| Arc::new(GlAtlas::new(max_texture_size)));

        let mut this = Self {
            egl: Some(egl),
            gl,
            programs,
            vaos,
            instance_vbo,
            instance_capacity: 0,
            path_buffer,
            path_tex,
            max_path_texels,
            atlas,
            size: config.size,
            max_texture_size,
            transparent: config.transparent && std::env::var("LM_GL_TRANSPARENT").is_ok_and(|v| v == "1"),
            has_alpha,
            gamma_ratios: get_gamma_correction_ratios(gamma),
            contrast,
            renderer_name,
            version_string,
            path_words: Vec::new(),
            path_records: Vec::new(),
            path_vertex_starts: Vec::new(),
            offsets: [0; 6],
            last_hash: None,
            stats_enabled: std::env::var("LM_GL_STATS").is_ok(),
            stats: Stats::default(),
            last_stats_print: std::time::Instant::now(),
            error_count: 0,
            swap_errors: 0,
            consecutive_swap_failures: 0,
            context_lost: false,
            warned_zero_size: false,
            target_fbo: None,
            offscreen: None,
        };
        this.check_errors("initialization");
        Ok(this)
    }

    pub fn update_drawable_size(&mut self, size: Size<DevicePixels>) {
        if size != self.size {
            self.size = size;
            self.last_hash = None;
        }
    }

    pub fn set_subpixel_layout(&mut self, _is_bgr: bool) {}

    pub fn update_transparency(&mut self, transparent: bool) {
        // The window must never depend on a compositor: a transparent request is honoured only with
        // LM_GL_TRANSPARENT=1 (and an alpha visual); otherwise the frame stays opaque.
        let allowed = std::env::var("LM_GL_TRANSPARENT").is_ok_and(|v| v == "1");
        let transparent = transparent && allowed;
        if self.transparent != transparent {
            self.transparent = transparent;
            self.last_hash = None;
        }
    }

    pub fn viewport_size(&self) -> Size<DevicePixels> {
        self.size
    }

    pub fn sprite_atlas(&self) -> &Arc<GlAtlas> {
        &self.atlas
    }

    pub fn supports_dual_source_blending(&self) -> bool {
        false
    }

    pub fn gpu_specs(&self) -> Option<GpuSpecs> {
        let lower = self.renderer_name.to_lowercase();
        Some(GpuSpecs {
            is_software_emulated: lower.contains("llvmpipe") || lower.contains("softpipe") || lower.contains("swrast"),
            device_name: self.renderer_name.clone(),
            driver_name: "OpenGL 3.3 (lm-gl-renderer)".to_string(),
            driver_info: self.version_string.clone(),
        })
    }

    pub fn max_texture_size(&self) -> u32 {
        self.max_texture_size
    }

    pub fn unconfigure_surface(&mut self) {
        self.last_hash = None;
    }

    pub fn replace_surface<W: HasWindowHandle + HasDisplayHandle>(
        &mut self,
        _window: &W,
        config: GlSurfaceConfig,
    ) -> Result<()> {
        self.size = config.size;
        self.last_hash = None;
        Ok(())
    }

    pub fn destroy(&mut self) {
        // Dropping the EGL context releases every GL object with it.
        self.egl = None;
    }

    /// True after the GL context was lost (GL_CONTEXT_LOST, EGL_BAD_CONTEXT, or swaps that keep
    /// failing). The window must then call `recover`.
    pub fn device_lost(&self) -> bool {
        self.context_lost
    }

    pub fn needs_redraw(&mut self) -> bool {
        false
    }

    /// Forget the last drawn frame so that the next `draw` really paints (after an Expose, for example).
    pub fn invalidate(&mut self) {
        self.last_hash = None;
    }

    /// Rebuild the context and every GL object after a loss. The atlas is kept (gpui holds its
    /// handle) but emptied: its textures died with the old context and are recreated on demand.
    /// On error `self` is left unchanged, still lost.
    pub fn recover<W: HasWindowHandle + HasDisplayHandle>(&mut self, window: &W) -> Result<()> {
        let config = GlSurfaceConfig { size: self.size, transparent: self.transparent };
        let atlas = self.atlas.clone();
        let new = Self::create(window, config, Some(atlas.clone())).map_err(|e| {
            eprintln!("LM-GL: recover failed: {e:#}");
            e
        })?;
        atlas.clear();
        // The old renderer is dropped here; its context is already dead, so its drop is best effort.
        let old = std::mem::replace(self, new);
        drop(old);
        if let Some(egl) = &self.egl {
            egl.make_current().context("LM-GL: recover: making the new context current")?;
        }
        eprintln!("LM-GL: info: GL context recovered ({}x{})", self.size.width.0, self.size.height.0);
        Ok(())
    }

    fn lose_context(&mut self, why: &str) {
        if !self.context_lost {
            self.context_lost = true;
            self.last_hash = None;
            eprintln!("LM-GL: GL context lost ({why}); nothing is drawn until the window calls recover()");
        }
    }

    /// Debug builds only: `glGetError` after each stage. Release builds never call it.
    fn check_errors(&mut self, what: &str) {
        if !cfg!(debug_assertions) {
            return;
        }
        // SAFETY: context current.
        loop {
            let error = unsafe { self.gl.get_error() };
            if error == glow::NO_ERROR {
                break;
            }
            self.error_count += 1;
            if self.error_count <= 20 || self.error_count % 1000 == 0 {
                eprintln!("LM-GL: OpenGL error 0x{error:04X} during {what} (count {})", self.error_count);
            }
            // GL_CONTEXT_LOST (GL 4.5 / KHR_robustness).
            if error == 0x0507 {
                self.lose_context(what);
            }
            if self.error_count > 100000 {
                break;
            }
        }
    }

    /// Build the per-vertex and per-path GPU data of every path of the scene.
    fn build_path_vertices(&mut self, scene: &Scene) {
        self.path_words.clear();
        self.path_records.clear();
        self.path_vertex_starts.clear();
        for (index, path) in scene.paths.iter().enumerate() {
            self.path_vertex_starts.push(self.path_words.len() / PATH_VERTEX_WORDS);
            for v in &path.vertices {
                let w = &mut self.path_words;
                w.push(v.xy_position.x.0.to_bits());
                w.push(v.xy_position.y.0.to_bits());
                w.push(v.st_position.x.to_bits());
                w.push(v.st_position.y.to_bits());
                w.push(index as u32);
            }
            let bounds = path.clipped_bounds();
            let color: [u32; 18] = {
                assert_eq!(size_of::<gpui::Background>(), 72);
                // SAFETY: `Background` is a `repr(C)` struct of 18 4-byte words without padding.
                unsafe { std::mem::transmute_copy(&path.color) }
            };
            let r = &mut self.path_records;
            r.extend_from_slice(&[
                bounds.origin.x.0.to_bits(),
                bounds.origin.y.0.to_bits(),
                bounds.size.width.0.to_bits(),
                bounds.size.height.0.to_bits(),
            ]);
            r.extend_from_slice(&color);
            r.extend_from_slice(&[0, 0]);
        }
        self.path_vertex_starts.push(self.path_words.len() / PATH_VERTEX_WORDS);
    }

    pub fn draw(&mut self, scene: &Scene) -> bool {
        if self.context_lost || self.egl.is_none() {
            return false;
        }
        let (width, height) = (self.size.width.0, self.size.height.0);
        if width <= 0 || height <= 0 {
            if !self.warned_zero_size {
                self.warned_zero_size = true;
                eprintln!("LM-GL: draw skipped: zero-size surface ({width}x{height}); nothing will be shown until the window has a size");
            }
            return false;
        }
        self.warned_zero_size = false;

        self.build_path_vertices(scene);

        // An identical scene (and identical atlas content, size, transparency) draws the same picture,
        // so neither drawing nor swapping is needed.
        let scene_hash = self.hash_scene(scene);
        if self.last_hash == Some(scene_hash) {
            self.stats.frames_skipped += 1;
            self.maybe_print_stats();
            return false;
        }

        let egl = self.egl.as_ref().expect("checked above");
        if !egl.is_current() {
            if let Err(e) = egl.make_current() {
                let code = egl.last_error();
                eprintln!("LM-GL: {e:#}");
                if code == Some(khronos_egl::Error::BadContext) {
                    self.lose_context("eglMakeCurrent: bad context");
                }
                return false;
            }
        }

        // SAFETY: the context is current on this thread for the rest of the function.
        unsafe {
            self.atlas.flush(&self.gl);
        }
        self.upload_instances(scene);
        self.render(scene, width, height);
        self.check_errors("frame");

        let swap = match &self.egl {
            Some(egl) => egl.swap_buffers().map_err(|e| (e, egl.last_error())),
            None => Ok(()),
        };
        if let Err((e, code)) = swap {
            self.swap_errors += 1;
            self.consecutive_swap_failures += 1;
            if self.swap_errors <= 10 || self.swap_errors % 1000 == 0 {
                eprintln!("LM-GL: {e:#} (swap failure #{}); the window may stay blank", self.swap_errors);
            }
            if code == Some(khronos_egl::Error::BadContext) || self.consecutive_swap_failures >= SWAP_FAILURES_LOST {
                self.lose_context("eglSwapBuffers keeps failing");
            }
            return false;
        }
        self.consecutive_swap_failures = 0;
        self.last_hash = Some(scene_hash);
        if self.stats.frames_drawn == 0 {
            eprintln!(
                "LM-GL: info: first frame drawn and swapped ok ({width}x{height}, {} quads, {} shadows, {} paths, {} mono, {} poly sprites)",
                scene.quads.len(), scene.shadows.len(), scene.paths.len(), scene.monochrome_sprites.len(), scene.polychrome_sprites.len()
            );
        }
        self.stats.frames_drawn += 1;
        self.maybe_print_stats();
        true
    }

    fn ensure_offscreen(&mut self, size: Size<DevicePixels>) -> Result<()> {
        let (w, h) = (size.width.0, size.height.0);
        anyhow::ensure!(w > 0 && h > 0, "invalid offscreen render target size {w}x{h}");
        anyhow::ensure!(
            w as u32 <= self.max_texture_size && h as u32 <= self.max_texture_size,
            "offscreen render target {w}x{h} exceeds the maximum texture size {}",
            self.max_texture_size
        );
        if self.offscreen.as_ref().is_some_and(|o| o.size == (w, h)) {
            self.target_fbo = self.offscreen.as_ref().map(|o| o.fbo);
            self.size = size;
            return Ok(());
        }
        // SAFETY: context current (offscreen contexts are made current at creation and never moved).
        unsafe {
            let gl = &self.gl;
            if let Some(o) = self.offscreen.take() {
                gl.delete_framebuffer(o.fbo);
                gl.delete_texture(o.texture);
            }
            let texture = gl.create_texture().map_err(|e| anyhow!("offscreen texture: {e}"))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            let fbo = gl.create_framebuffer().map_err(|e| anyhow!("offscreen framebuffer: {e}"))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_texture(glow::TEXTURE_2D, None);
            anyhow::ensure!(status == glow::FRAMEBUFFER_COMPLETE, "LM-GL: offscreen framebuffer incomplete (0x{status:04X})");
            self.offscreen = Some(Offscreen { size: (w, h), fbo, texture });
            self.target_fbo = Some(fbo);
        }
        self.size = size;
        Ok(())
    }

    /// Render `scene` into the offscreen target without reading it back.
    pub fn render_offscreen(&mut self, scene: &Scene, size: Size<DevicePixels>) -> Result<()> {
        let egl = self.egl.as_ref().context("the renderer was destroyed")?;
        if !egl.is_current() {
            egl.make_current()?;
        }
        self.ensure_offscreen(size)?;
        self.build_path_vertices(scene);
        // SAFETY: context current.
        unsafe { self.atlas.flush(&self.gl) };
        self.upload_instances(scene);
        self.render(scene, size.width.0, size.height.0);
        self.check_errors("offscreen frame");
        Ok(())
    }

    /// Render `scene` offscreen and return the picture (top row first), like gpui's headless renderers.
    pub fn render_to_image(&mut self, scene: &Scene, size: Size<DevicePixels>) -> Result<image::RgbaImage> {
        self.render_offscreen(scene, size)?;
        let (w, h) = (size.width.0 as usize, size.height.0 as usize);
        let mut raw = vec![0u8; w * h * 4];
        // SAFETY: context current; the buffer is exactly w*h*4 bytes.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, self.target_fbo);
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            self.gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut raw)));
        }
        self.check_errors("offscreen readback");
        let stride = w * 4;
        let mut flipped = vec![0u8; raw.len()];
        for y in 0..h {
            flipped[y * stride..(y + 1) * stride].copy_from_slice(&raw[(h - 1 - y) * stride..(h - y) * stride]);
        }
        image::RgbaImage::from_raw(w as u32, h as u32, flipped).context("offscreen image size mismatch")
    }

    fn hash_scene(&self, scene: &Scene) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        h = hash_bytes(h, &(self.size.width.0 as u64 | (self.size.height.0 as u64) << 32).to_le_bytes());
        h = hash_bytes(h, &[self.transparent as u8]);
        h = hash_bytes(h, &self.atlas.version().to_le_bytes());
        h = hash_bytes(h, slice_bytes(&scene.quads));
        h = hash_bytes(h, slice_bytes(&scene.shadows));
        h = hash_bytes(h, slice_bytes(&scene.underlines));
        h = hash_bytes(h, slice_bytes(&scene.monochrome_sprites));
        h = hash_bytes(h, slice_bytes(&scene.polychrome_sprites));
        h = hash_bytes(h, slice_bytes(&self.path_words));
        h = hash_bytes(h, slice_bytes(&self.path_records));
        // Batch boundaries depend on the draw order of every kind.
        h = hash_bytes(h, &(scene.subpixel_sprites.len() as u64).to_le_bytes());
        h = hash_bytes(h, &(scene.surfaces.len() as u64).to_le_bytes());
        h
    }

    fn upload_instances(&mut self, scene: &Scene) {
        let sections: [&[u8]; 6] = [
            slice_bytes(&scene.quads),
            slice_bytes(&scene.shadows),
            slice_bytes(&scene.underlines),
            slice_bytes(&scene.monochrome_sprites),
            slice_bytes(&scene.polychrome_sprites),
            slice_bytes(&self.path_words),
        ];
        let mut offsets = [0usize; 6];
        let mut total = 0usize;
        for (i, s) in sections.iter().enumerate() {
            offsets[i] = total;
            total += (s.len() + 15) & !15;
        }
        self.offsets = offsets;
        // SAFETY: context current.
        unsafe {
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
            if total > self.instance_capacity {
                self.instance_capacity = total.next_power_of_two().max(1 << 16);
            }
            // Orphan the previous storage so the driver never waits for the GPU to finish with it.
            self.gl
                .buffer_data_size(glow::ARRAY_BUFFER, self.instance_capacity as i32, glow::STREAM_DRAW);
            for (i, s) in sections.iter().enumerate() {
                if !s.is_empty() {
                    self.gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, offsets[i] as i32, s);
                }
            }
        }
    }

    fn set_blend(&self, premultiplied_output: bool) {
        // SAFETY: context current.
        unsafe {
            if premultiplied_output {
                self.gl
                    .blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            } else {
                self.gl.blend_func_separate(
                    glow::SRC_ALPHA,
                    glow::ONE_MINUS_SRC_ALPHA,
                    glow::ONE,
                    glow::ONE_MINUS_SRC_ALPHA,
                );
            }
        }
    }

    fn use_program(&self, p: &Program, width: i32, height: i32, premultiplied: bool) {
        // SAFETY: context current.
        unsafe {
            let gl = &self.gl;
            gl.use_program(Some(p.program));
            gl.uniform_2_f32(p.u_viewport.as_ref(), width as f32, height as f32);
            gl.uniform_1_i32(p.u_premultiplied.as_ref(), premultiplied as i32);
            gl.uniform_4_f32_slice(p.u_gamma_ratios.as_ref(), &self.gamma_ratios);
            gl.uniform_1_f32(p.u_contrast.as_ref(), self.contrast);
            gl.uniform_1_i32(p.u_tex.as_ref(), 0);
        }
    }

    /// Point the per-instance attributes of `vao` at `count` words-groups of `stride` bytes.
    fn point_attribs(&self, vao: glow::VertexArray, attribs: u32, stride: usize, base: usize) {
        // SAFETY: context current; the instance VBO is bound to ARRAY_BUFFER by the caller of render().
        unsafe {
            self.gl.bind_vertex_array(Some(vao));
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
            for i in 0..attribs {
                self.gl.vertex_attrib_pointer_i32(
                    i,
                    4,
                    glow::INT,
                    stride as i32,
                    (base + i as usize * 16) as i32,
                );
            }
        }
    }

    fn render(&mut self, scene: &Scene, width: i32, height: i32) {
        let premultiplied = self.transparent && self.has_alpha;
        let offsets = self.offsets;
        // SAFETY: context current.
        unsafe {
            let gl = &self.gl;
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, self.target_fbo);
            gl.viewport(0, 0, width, height);
            gl.enable(glow::BLEND);
            let alpha = if self.transparent && self.has_alpha { 0.0 } else { 1.0 };
            gl.clear_color(0.0, 0.0, 0.0, alpha);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.set_blend(premultiplied);

        for batch in scene.batches() {
            self.stats.batches += 1;
            match batch {
                PrimitiveBatch::Quads(range) => {
                    self.stats.quads += range.len() as u64;
                    self.use_program(&self.programs.quad, width, height, premultiplied);
                    self.point_attribs(self.vaos.quad, 10, size_of::<Quad>(), offsets[0] + range.start * size_of::<Quad>());
                    // SAFETY: context current.
                    unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
                }
                PrimitiveBatch::Shadows(range) => {
                    self.stats.shadows += range.len() as u64;
                    self.use_program(&self.programs.shadow, width, height, premultiplied);
                    self.point_attribs(self.vaos.shadow, 7, size_of::<Shadow>(), offsets[1] + range.start * size_of::<Shadow>());
                    // SAFETY: context current.
                    unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
                }
                PrimitiveBatch::Underlines(range) => {
                    self.stats.underlines += range.len() as u64;
                    self.use_program(&self.programs.underline, width, height, premultiplied);
                    self.point_attribs(self.vaos.underline, 4, size_of::<Underline>(), offsets[2] + range.start * size_of::<Underline>());
                    // SAFETY: context current.
                    unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
                }
                PrimitiveBatch::MonochromeSprites { texture_id, range } => {
                    self.stats.mono += range.len() as u64;
                    self.draw_sprites(texture_id, width, height, premultiplied, true, range);
                }
                PrimitiveBatch::PolychromeSprites { texture_id, range } => {
                    self.stats.poly += range.len() as u64;
                    self.draw_sprites(texture_id, width, height, premultiplied, false, range);
                }
                PrimitiveBatch::SubpixelSprites { range, .. } => {
                    // Subpixel text needs dual-source blending, which this renderer reports as unsupported.
                    self.stats.subpixel += range.len() as u64;
                }
                PrimitiveBatch::Surfaces(range) => {
                    self.stats.surfaces += range.len() as u64;
                }
                PrimitiveBatch::Paths(range) => {
                    self.stats.paths += range.len() as u64;
                    self.draw_paths(range, width, height);
                    self.set_blend(premultiplied);
                }
            }
        }
        // SAFETY: context current.
        unsafe { self.gl.bind_vertex_array(None) };
    }

    fn draw_sprites(
        &self,
        texture_id: gpui::AtlasTextureId,
        width: i32,
        height: i32,
        premultiplied: bool,
        mono: bool,
        range: std::ops::Range<usize>,
    ) {
        // The atlas released this texture: the batch belongs to a stale paint.
        let Some((texture, tex_size)) = self.atlas.texture(texture_id) else { return };
        let (program, vao, attribs, stride, base) = if mono {
            (&self.programs.mono, self.vaos.mono, 7, size_of::<MonochromeSprite>(), self.offsets[3])
        } else {
            (&self.programs.poly, self.vaos.poly, 6, size_of::<PolychromeSprite>(), self.offsets[4])
        };
        self.use_program(program, width, height, premultiplied);
        // SAFETY: context current.
        unsafe {
            self.gl
                .uniform_2_f32(program.u_atlas_size.as_ref(), tex_size.width.0 as f32, tex_size.height.0 as f32);
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        }
        self.point_attribs(vao, attribs, stride, base + range.start * stride);
        // SAFETY: context current.
        unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
    }

    /// Draw the paths of a batch straight into the current target, in scene order. Each path's
    /// curved edges are antialiased per fragment; the records of at most `max_path_texels / 6`
    /// paths are uploaded at a time.
    fn draw_paths(&self, range: std::ops::Range<usize>, width: i32, height: i32) {
        let per_chunk = (self.max_path_texels / PATH_RECORD_TEXELS).max(1);
        let mut start = range.start;
        while start < range.end {
            let end = (start + per_chunk).min(range.end);
            self.draw_path_chunk(start..end, width, height);
            start = end;
        }
    }

    fn draw_path_chunk(&self, range: std::ops::Range<usize>, width: i32, height: i32) {
        let first_vertex = self.path_vertex_starts[range.start];
        let vertex_count = self.path_vertex_starts[range.end] - first_vertex;
        if vertex_count == 0 {
            return;
        }
        let records = &self.path_records[range.start * PATH_RECORD_WORDS..range.end * PATH_RECORD_WORDS];
        let p = &self.programs.path_raster;
        // SAFETY: context current; the record buffer is only read by this draw.
        unsafe {
            let gl = &self.gl;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.path_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, slice_bytes(records), glow::STREAM_DRAW);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_BUFFER, Some(self.path_tex));
        }
        self.set_blend(true);
        self.use_program(p, width, height, false);
        // SAFETY: context current; attribute 0 is vec4, attribute 1 is the int path index.
        unsafe {
            let gl = &self.gl;
            gl.uniform_1_i32(p.u_path.as_ref(), 1);
            gl.uniform_1_i32(p.u_path_base.as_ref(), range.start as i32);
            gl.bind_vertex_array(Some(self.vaos.path_raster));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
            let base = self.offsets[5] + first_vertex * PATH_VERTEX_BYTES;
            gl.vertex_attrib_pointer_f32(0, 4, glow::FLOAT, false, PATH_VERTEX_BYTES as i32, base as i32);
            gl.vertex_attrib_pointer_i32(1, 1, glow::INT, PATH_VERTEX_BYTES as i32, (base + 16) as i32);
            gl.draw_arrays(glow::TRIANGLES, 0, vertex_count as i32);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    fn maybe_print_stats(&mut self) {
        if !self.stats_enabled || self.last_stats_print.elapsed().as_secs() < 5 {
            return;
        }
        let s = self.stats;
        eprintln!(
            "LM-GL-STATS: frames_drawn={} frames_skipped={} batches={} quads={} shadows={} paths={} underlines={} mono={} subpixel={} poly={} surfaces={}",
            s.frames_drawn, s.frames_skipped, s.batches, s.quads, s.shadows, s.paths, s.underlines, s.mono,
            s.subpixel, s.poly, s.surfaces
        );
        self.last_stats_print = std::time::Instant::now();
    }
}

impl Drop for LegacyGlRenderer {
    fn drop(&mut self) {
        // The EGL context (dropped with `egl`) owns the GL objects; make it current so they can go.
        if let Some(egl) = &self.egl {
            let _ = egl.make_current();
        }
    }
}

impl Program {
    fn new(gl: &glow::Context, name: &str, body: &str) -> Result<Self> {
        // SAFETY: context current.
        unsafe {
            let vs = compile(gl, name, glow::VERTEX_SHADER, &format!("#version 330 core\n#define VERTEX_SHADER 1\n{COMMON}\n{body}"))?;
            let fs = compile(gl, name, glow::FRAGMENT_SHADER, &format!("#version 330 core\n#define FRAGMENT_SHADER 1\n{COMMON}\n{body}"))?;
            let program = gl.create_program().map_err(|e| anyhow!("LM-GL: create_program({name}): {e}"))?;
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let log = gl.get_program_info_log(program);
                eprintln!("LM-GL: link error in program '{name}':\n{log}");
                anyhow::bail!("LM-GL: program '{name}' failed to link: {log}");
            }
            gl.detach_shader(program, vs);
            gl.detach_shader(program, fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            let loc = |n: &str| gl.get_uniform_location(program, n);
            Ok(Self {
                u_viewport: loc("u_viewport"),
                u_premultiplied: loc("u_premultiplied"),
                u_gamma_ratios: loc("u_gamma_ratios"),
                u_contrast: loc("u_contrast"),
                u_atlas_size: loc("u_atlas_size"),
                u_tex: loc("u_tex"),
                u_path: loc("u_path"),
                u_path_base: loc("u_path_base"),
                program,
            })
        }
    }
}

unsafe fn compile(gl: &glow::Context, name: &str, kind: u32, source: &str) -> Result<glow::Shader> {
    // SAFETY: forwarded; context current.
    unsafe {
        let shader = gl.create_shader(kind).map_err(|e| anyhow!("LM-GL: create_shader({name}): {e}"))?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let log = gl.get_shader_info_log(shader);
            let stage = if kind == glow::VERTEX_SHADER { "vertex" } else { "fragment" };
            eprintln!("LM-GL: {stage} shader '{name}' failed to compile:\n{log}");
            anyhow::bail!("LM-GL: {stage} shader '{name}' failed to compile: {log}");
        }
        Ok(shader)
    }
}

pub(crate) fn slice_bytes<T>(s: &[T]) -> &[u8] {
    // SAFETY: only used with `repr(C)` plain-data types (scene primitives, f32, u32) without padding.
    unsafe { std::slice::from_raw_parts(s.as_ptr() as *const u8, std::mem::size_of_val(s)) }
}

pub(crate) fn hash_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        h = (h.rotate_left(5) ^ u64::from_le_bytes(c.try_into().expect("8 bytes"))).wrapping_mul(K);
    }
    for &b in chunks.remainder() {
        h = (h.rotate_left(5) ^ b as u64).wrapping_mul(K);
    }
    (h.rotate_left(5) ^ bytes.len() as u64).wrapping_mul(K)
}
