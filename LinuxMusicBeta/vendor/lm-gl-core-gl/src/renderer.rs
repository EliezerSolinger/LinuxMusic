//! GL 3.3 renderer of `lm_gl_core::Scene` into an offscreen RGBA8 framebuffer.
//!
//! Same passes, same order and same blending as `vendor/lm-gl-renderer/src/renderer.rs` (the gpui
//! renderer), for an opaque target with no premultiplied output. Paths are drawn per batch with the
//! per-fragment Loop-Blinn antialiasing of `path_raster.glsl` (no MSAA).

use anyhow::{Context as _, Result, anyhow, ensure};
use glow::HasContext;
use lm_gl_core::{Batch, Scene, gamma_correction_ratios};

use crate::{
    atlas::GlAtlas,
    egl::EglContext,
    pack::{
        MONO_WORDS, POLY_WORDS, QUAD_WORDS, SHADOW_WORDS, UNDERLINE_WORDS, Words, as_bytes, path_data, push_mono,
        push_poly, push_quad, push_shadow, push_underline,
    },
};

const COMMON: &str = include_str!("shaders/common.glsl");

/// Gamma and contrast of the text, the defaults of the gpui renderer (`ZED_FONTS_GAMMA`, `..._ENHANCED_CONTRAST`).
const GAMMA: f32 = 1.8;
const CONTRAST: f32 = 1.0;

/// Bytes of one instance of each kind (words * 4); the same as the gpui struct sizes.
const QUAD_BYTES: usize = QUAD_WORDS * 4;
const SHADOW_BYTES: usize = SHADOW_WORDS * 4;
const UNDERLINE_BYTES: usize = UNDERLINE_WORDS * 4;
const MONO_BYTES: usize = MONO_WORDS * 4;
const POLY_BYTES: usize = POLY_WORDS * 4;
/// Path vertex: 20 bytes (xy, st as floats, then the path index); path record: 6 texels of 16 bytes.
const PATH_VERTEX_BYTES: usize = 20;
const PATH_RECORD_TEXELS: usize = 6;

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

struct Target {
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    width: u32,
    height: u32,
}

/// Offscreen renderer of the core scene. Owns an OpenGL 3.3 context (surfaceless EGL).
pub struct GlCoreRenderer {
    gl: glow::Context,
    programs: Programs,
    vaos: Vaos,
    instance_vbo: glow::Buffer,
    path_buffer: glow::Buffer,
    path_tex: glow::Texture,
    max_path_texels: usize,
    max_texture_size: u32,
    atlas: GlAtlas,
    gamma_ratios: [f32; 4],
    target: Option<Target>,
    /// Start of each instance section in `instance_vbo`: quads, shadows, underlines, mono, poly, paths.
    offsets: [usize; 6],
    gamma_ratios_contrast: f32,
    gl_renderer: String,
    gl_version: String,
    // Declared last: the context is destroyed after every GL object above was dropped. `None` when the
    // caller owns the context (`from_loader`).
    egl: Option<EglContext>,
}

impl GlCoreRenderer {
    /// Creates the context, compiles the programs and makes the context current on this thread.
    pub fn new_offscreen() -> Result<Self> {
        let egl = EglContext::new_offscreen().context("creating the offscreen EGL/GL context")?;
        Self::from_context(egl)
    }

    /// A renderer on a context the caller owns (the gpui adapter): `loader` resolves GL entry points of that
    /// context, which must be current on this thread now and for every later call. The renderer never makes it
    /// current, swaps or destroys it, and its GL objects live until the caller destroys the context. Use
    /// `draw_external` / `draw_to_target` with the caller's atlas.
    ///
    /// # Safety
    /// The context behind `loader` must be a current OpenGL 3.3 core (or compatible) context.
    pub unsafe fn from_loader(loader: impl FnMut(&str) -> *const std::ffi::c_void) -> Result<Self> {
        // SAFETY: forwarded from the caller.
        let gl = unsafe { glow::Context::from_loader_function(loader) };
        Self::from_gl(gl, None)
    }

    /// Same renderer, drawing into the X11 window `xid` (see `EglContext::new_window`). `present_window` draws
    /// and swaps. The window must be on the X server named by `DISPLAY`.
    pub fn new_window(xid: u32, visual_id: u32) -> Result<Self> {
        let egl = EglContext::new_window(xid, visual_id).context("creating the window EGL/GL context")?;
        Self::from_context(egl)
    }

    /// Draws `scene` into the window at `width` x `height` (device pixels), cleared to `clear` (RGBA, 0..1), and
    /// presents it. The window's default framebuffer is the target; its rows run from the bottom in GL, so the
    /// scene's top is the window's top, as in `render_rgba`.
    pub fn present_window(&mut self, scene: &Scene, width: u32, height: u32, clear: [f32; 4]) -> Result<()> {
        ensure!(width > 0 && height > 0, "invalid window size {width}x{height}");
        ensure!(
            width <= self.max_texture_size && height <= self.max_texture_size,
            "window {width}x{height} exceeds the maximum texture size {}",
            self.max_texture_size
        );
        self.egl.as_ref().ok_or_else(|| anyhow!("this renderer draws on a caller-owned context"))?.make_current()?;
        let paths = path_data(&scene.paths);
        // SAFETY: context current.
        unsafe { self.atlas.flush(&self.gl) };
        self.upload_instances(scene, &paths.vertices);
        self.render(&self.atlas, scene, &paths, width as i32, height as i32, None, clear, false);
        self.egl.as_ref().ok_or_else(|| anyhow!("no EGL context"))?.swap()
    }

    fn from_context(egl: EglContext) -> Result<Self> {
        // SAFETY: the context is current; the loader resolves the GL entry points.
        let gl = unsafe { glow::Context::from_loader_function(|name| egl.proc_address(name)) };
        Self::from_gl(gl, Some(egl))
    }

    fn from_gl(gl: glow::Context, egl: Option<EglContext>) -> Result<Self> {
        // SAFETY: context current.
        let (renderer, version, max_texture_size, max_path_texels) = unsafe {
            (
                gl.get_parameter_string(glow::RENDERER),
                gl.get_parameter_string(glow::VERSION),
                gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE).max(1024) as u32,
                gl.get_parameter_i32(glow::MAX_TEXTURE_BUFFER_SIZE).max(65536) as usize,
            )
        };
        eprintln!("LM-GL-CORE: info: GL_RENDERER={renderer} | GL_VERSION={version} | max texture {max_texture_size}");

        let programs = Programs {
            quad: Program::new(&gl, "quad", include_str!("shaders/quad.glsl"))?,
            shadow: Program::new(&gl, "shadow", include_str!("shaders/shadow.glsl"))?,
            underline: Program::new(&gl, "underline", include_str!("shaders/underline.glsl"))?,
            mono: Program::new(&gl, "mono", include_str!("shaders/mono.glsl"))?,
            poly: Program::new(&gl, "poly", include_str!("shaders/poly.glsl"))?,
            path_raster: Program::new(&gl, "path_raster", include_str!("shaders/path_raster.glsl"))?,
        };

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
            // Per-instance (divisor 1) integer attributes, one per 16-byte group of the instance.
            for (vao, count) in [(vaos.quad, 10), (vaos.shadow, 7), (vaos.underline, 4), (vaos.mono, 7), (vaos.poly, 8)] {
                gl.bind_vertex_array(Some(vao));
                for i in 0..count {
                    gl.enable_vertex_attrib_array(i);
                    gl.vertex_attrib_divisor(i, 1);
                }
            }
            gl.bind_vertex_array(Some(vaos.path_raster));
            gl.enable_vertex_attrib_array(0);
            gl.enable_vertex_attrib_array(1);
            gl.bind_vertex_array(None);
            let path_buffer = gl.create_buffer().map_err(|e| anyhow!("create_buffer: {e}"))?;
            let path_tex = gl.create_texture().map_err(|e| anyhow!("create_texture: {e}"))?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(path_buffer));
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_texture(glow::TEXTURE_BUFFER, Some(path_tex));
            gl.tex_buffer(glow::TEXTURE_BUFFER, glow::RGBA32UI, Some(path_buffer));
            gl.bind_texture(glow::TEXTURE_BUFFER, None);
            (vaos, instance_vbo, path_buffer, path_tex)
        };

        Ok(Self {
            gl,
            programs,
            vaos,
            instance_vbo,
            path_buffer,
            path_tex,
            max_path_texels: max_path_texels,
            max_texture_size,
            atlas: GlAtlas::new(max_texture_size),
            gamma_ratios: gamma_correction_ratios(GAMMA),
            gamma_ratios_contrast: CONTRAST,
            gl_renderer: renderer.clone(),
            gl_version: version.clone(),
            target: None,
            offsets: [0; 6],
            egl,
        })
    }

    /// The atlas the scene's sprites refer to. Allocate and upload tiles here before rendering.
    pub fn atlas(&mut self) -> &mut GlAtlas {
        &mut self.atlas
    }

    pub fn max_texture_size(&self) -> u32 {
        self.max_texture_size
    }

    /// `GL_RENDERER` and `GL_VERSION` of the context.
    pub fn gl_strings(&self) -> (String, String) {
        (self.gl_renderer.clone(), self.gl_version.clone())
    }

    /// Gamma (1.0..2.2) and contrast (>= 0) of the monochrome text; the defaults are 1.8 and 1.0.
    pub fn set_text_params(&mut self, gamma: f32, contrast: f32) {
        self.gamma_ratios = gamma_correction_ratios(gamma);
        self.gamma_ratios_contrast = contrast;
    }

    /// Draws `scene` into the current framebuffer binding target `target` (None: the default framebuffer of
    /// the caller's surface), cleared to `clear`, with `atlas` (flushed first). The context is the
    /// caller's and must be current. With `premultiplied`, colours are blended as premultiplied alpha.
    /// Nothing is swapped.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_external(
        &mut self,
        atlas: &mut GlAtlas,
        scene: &Scene,
        width: u32,
        height: u32,
        target: Option<glow::Framebuffer>,
        clear: [f32; 4],
        premultiplied: bool,
    ) -> Result<()> {
        ensure!(width > 0 && height > 0, "invalid size {width}x{height}");
        ensure!(
            width <= self.max_texture_size && height <= self.max_texture_size,
            "size {width}x{height} exceeds the maximum texture size {}",
            self.max_texture_size
        );
        let paths = path_data(&scene.paths);
        // SAFETY: the caller keeps the context current.
        unsafe { atlas.flush(&self.gl) };
        self.upload_instances(scene, &paths.vertices);
        self.render(atlas, scene, &paths, width as i32, height as i32, target, clear, premultiplied);
        Ok(())
    }

    /// Like `draw_external`, into the renderer's own RGBA8 target (cleared to opaque black), which
    /// `read_target` reads back. For a caller-owned offscreen context.
    pub fn draw_to_target(&mut self, atlas: &mut GlAtlas, scene: &Scene, width: u32, height: u32) -> Result<()> {
        ensure!(width > 0 && height > 0, "invalid render target size {width}x{height}");
        ensure!(
            width <= self.max_texture_size && height <= self.max_texture_size,
            "render target {width}x{height} exceeds the maximum texture size {}",
            self.max_texture_size
        );
        self.ensure_target(width, height)?;
        let fbo = self.target.as_ref().map(|t| t.fbo);
        self.draw_external(atlas, scene, width, height, fbo, [0.0, 0.0, 0.0, 1.0], false)
    }

    /// The pixels of the target of the last `draw_to_target` / `render_rgba`, top row first.
    pub fn read_target(&mut self) -> Result<Vec<u8>> {
        let Some(t) = self.target.as_ref() else { return Err(anyhow!("no render target yet")) };
        let (w, h) = (t.width as usize, t.height as usize);
        let mut raw = vec![0u8; w * h * 4];
        // SAFETY: context current; `raw` holds exactly w*h*4 bytes.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            self.gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut raw)));
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        let stride = w * 4;
        let mut flipped = vec![0u8; raw.len()];
        for y in 0..h {
            flipped[y * stride..(y + 1) * stride].copy_from_slice(&raw[(h - 1 - y) * stride..(h - y) * stride]);
        }
        Ok(flipped)
    }

    /// Draws `scene` into a `width` x `height` RGBA8 target cleared to opaque black and returns the
    /// pixels, row-major, top row first (`width * height * 4` bytes).
    pub fn render_rgba(&mut self, scene: &Scene, width: u32, height: u32) -> Result<Vec<u8>> {
        ensure!(width > 0 && height > 0, "invalid render target size {width}x{height}");
        ensure!(
            width <= self.max_texture_size && height <= self.max_texture_size,
            "render target {width}x{height} exceeds the maximum texture size {}",
            self.max_texture_size
        );
        if let Some(egl) = &self.egl {
            egl.make_current()?;
        }
        self.ensure_target(width, height)?;

        let paths = path_data(&scene.paths);
        // SAFETY: context current.
        unsafe { self.atlas.flush(&self.gl) };
        self.upload_instances(scene, &paths.vertices);
        let target = self.target.as_ref().map(|t| t.fbo);
        self.render(&self.atlas, scene, &paths, width as i32, height as i32, target, [0.0, 0.0, 0.0, 1.0], false);

        let (w, h) = (width as usize, height as usize);
        let mut raw = vec![0u8; w * h * 4];
        // SAFETY: context current; `raw` holds exactly w*h*4 bytes.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, self.target.as_ref().map(|t| t.fbo));
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            self.gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut raw)));
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        // GL rows start at the bottom; the result is top row first.
        let stride = w * 4;
        let mut flipped = vec![0u8; raw.len()];
        for y in 0..h {
            flipped[y * stride..(y + 1) * stride].copy_from_slice(&raw[(h - 1 - y) * stride..(h - y) * stride]);
        }
        Ok(flipped)
    }

    fn ensure_target(&mut self, width: u32, height: u32) -> Result<()> {
        if self.target.as_ref().is_some_and(|t| t.width == width && t.height == height) {
            return Ok(());
        }
        // SAFETY: context current.
        unsafe {
            let gl = &self.gl;
            if let Some(old) = self.target.take() {
                gl.delete_framebuffer(old.fbo);
                gl.delete_texture(old.texture);
            }
            let texture = gl.create_texture().map_err(|e| anyhow!("target texture: {e}"))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                width as i32,
                height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            let fbo = gl.create_framebuffer().map_err(|e| anyhow!("target framebuffer: {e}"))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            ensure!(status == glow::FRAMEBUFFER_COMPLETE, "framebuffer incomplete (0x{status:04X})");
            self.target = Some(Target { fbo, texture, width, height });
        }
        Ok(())
    }

    /// Packs the instances of every kind into the instance buffer, in the section order of `offsets`.
    fn upload_instances(&mut self, scene: &Scene, path_vertices: &[u32]) {
        let mut quads = Words::default();
        for q in &scene.quads {
            push_quad(&mut quads, q);
        }
        let mut shadows = Words::default();
        for s in &scene.shadows {
            push_shadow(&mut shadows, s);
        }
        let mut underlines = Words::default();
        for u in &scene.underlines {
            push_underline(&mut underlines, u);
        }
        let mut mono = Words::default();
        for s in &scene.mono_sprites {
            push_mono(&mut mono, s);
        }
        let mut poly = Words::default();
        for s in &scene.poly_sprites {
            push_poly(&mut poly, s);
        }
        let sections: [Vec<u8>; 6] = [
            as_bytes(&quads.0),
            as_bytes(&shadows.0),
            as_bytes(&underlines.0),
            as_bytes(&mono.0),
            as_bytes(&poly.0),
            as_bytes(path_vertices),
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
            // Orphan the previous storage so the driver does not wait for earlier draws.
            self.gl.buffer_data_size(glow::ARRAY_BUFFER, total.max(16) as i32, glow::STREAM_DRAW);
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
                self.gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            } else {
                self.gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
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
            gl.uniform_1_f32(p.u_contrast.as_ref(), self.gamma_ratios_contrast);
            gl.uniform_1_i32(p.u_tex.as_ref(), 0);
        }
    }

    /// Points the `attribs` per-instance attributes of `vao` at `base`, with `stride` bytes per instance.
    fn point_attribs(&self, vao: glow::VertexArray, attribs: u32, stride: usize, base: usize) {
        // SAFETY: context current.
        unsafe {
            self.gl.bind_vertex_array(Some(vao));
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
            for i in 0..attribs {
                self.gl.vertex_attrib_pointer_i32(i, 4, glow::INT, stride as i32, (base + i as usize * 16) as i32);
            }
        }
    }

    /// Draws the scene into `target` (None: the default framebuffer), cleared to `clear`.
    #[allow(clippy::too_many_arguments)]
    fn render(
        &self,
        atlas: &GlAtlas,
        scene: &Scene,
        paths: &crate::pack::PathData,
        width: i32,
        height: i32,
        target: Option<glow::Framebuffer>,
        clear: [f32; 4],
        premultiplied: bool,
    ) {
        let offsets = self.offsets;
        // SAFETY: context current; `target` is a complete framebuffer of this context (or the default one).
        unsafe {
            let gl = &self.gl;
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
            gl.viewport(0, 0, width, height);
            gl.enable(glow::BLEND);
            gl.clear_color(clear[0], clear[1], clear[2], clear[3]);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.set_blend(premultiplied);

        for batch in scene.batches() {
            match batch {
                Batch::Quads(range) => {
                    self.use_program(&self.programs.quad, width, height, premultiplied);
                    self.point_attribs(self.vaos.quad, 10, QUAD_BYTES, offsets[0] + range.start * QUAD_BYTES);
                    // SAFETY: context current.
                    unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
                }
                Batch::Shadows(range) => {
                    self.use_program(&self.programs.shadow, width, height, premultiplied);
                    self.point_attribs(self.vaos.shadow, 7, SHADOW_BYTES, offsets[1] + range.start * SHADOW_BYTES);
                    // SAFETY: context current.
                    unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
                }
                Batch::Underlines(range) => {
                    self.use_program(&self.programs.underline, width, height, premultiplied);
                    self.point_attribs(self.vaos.underline, 4, UNDERLINE_BYTES, offsets[2] + range.start * UNDERLINE_BYTES);
                    // SAFETY: context current.
                    unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, range.len() as i32) };
                }
                Batch::MonochromeSprites { texture_id, range } => {
                    self.draw_sprites(atlas, texture_id, width, height, premultiplied, true, range.start, range.len());
                }
                Batch::PolychromeSprites { texture_id, range } => {
                    self.draw_sprites(atlas, texture_id, width, height, premultiplied, false, range.start, range.len());
                }
                Batch::Paths(range) => {
                    self.draw_paths(paths, range.start..range.end, width, height);
                    self.set_blend(premultiplied);
                }
            }
        }
        // SAFETY: context current.
        unsafe { self.gl.bind_vertex_array(None) };
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sprites(&self, atlas: &GlAtlas, texture_id: lm_gl_core::AtlasTextureId, width: i32, height: i32, premultiplied: bool, mono: bool, start: usize, count: usize) {
        // Every tile of the batch was flushed before the frame; a missing texture means a stale tile.
        let Some((texture, (tw, th))) = atlas.gl_texture(texture_id) else { return };
        let (program, vao, attribs, stride, base) = if mono {
            (&self.programs.mono, self.vaos.mono, 7, MONO_BYTES, self.offsets[3])
        } else {
            (&self.programs.poly, self.vaos.poly, 8, POLY_BYTES, self.offsets[4])
        };
        self.use_program(program, width, height, premultiplied);
        // SAFETY: context current.
        unsafe {
            self.gl.uniform_2_f32(program.u_atlas_size.as_ref(), tw as f32, th as f32);
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        }
        self.point_attribs(vao, attribs, stride, base + start * stride);
        // SAFETY: context current.
        unsafe { self.gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, count as i32) };
    }

    /// Paths of a batch, in scene order; the records of at most `max_path_texels / 6` paths per draw.
    fn draw_paths(&self, paths: &crate::pack::PathData, range: std::ops::Range<usize>, width: i32, height: i32) {
        let per_chunk = (self.max_path_texels / PATH_RECORD_TEXELS).max(1);
        let mut start = range.start;
        while start < range.end {
            let end = (start + per_chunk).min(range.end);
            self.draw_path_chunk(paths, start..end, width, height);
            start = end;
        }
    }

    fn draw_path_chunk(&self, paths: &crate::pack::PathData, range: std::ops::Range<usize>, width: i32, height: i32) {
        let first_vertex = paths.vertex_starts[range.start];
        let vertex_count = paths.vertex_starts[range.end] - first_vertex;
        if vertex_count == 0 {
            return;
        }
        let record_words = crate::pack::PATH_RECORD_WORDS;
        let records = &paths.records[range.start * record_words..range.end * record_words];
        let p = &self.programs.path_raster;
        // SAFETY: context current; the record buffer is only read by this draw.
        unsafe {
            let gl = &self.gl;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.path_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &as_bytes(records), glow::STREAM_DRAW);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_BUFFER, Some(self.path_tex));
        }
        self.set_blend(true);
        self.use_program(p, width, height, false);
        // SAFETY: context current; attribute 0 is vec4 (xy, st), attribute 1 the int path index.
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
}

impl Program {
    fn new(gl: &glow::Context, name: &str, body: &str) -> Result<Self> {
        // SAFETY: context current.
        unsafe {
            let vs = compile(gl, name, glow::VERTEX_SHADER, &format!("#version 330 core\n#define VERTEX_SHADER 1\n{COMMON}\n{body}"))?;
            let fs = compile(gl, name, glow::FRAGMENT_SHADER, &format!("#version 330 core\n#define FRAGMENT_SHADER 1\n{COMMON}\n{body}"))?;
            let program = gl.create_program().map_err(|e| anyhow!("create_program({name}): {e}"))?;
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let log = gl.get_program_info_log(program);
                anyhow::bail!("program '{name}' failed to link: {log}");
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

/// # Safety
/// The GL context of `gl` must be current on this thread.
unsafe fn compile(gl: &glow::Context, name: &str, kind: u32, source: &str) -> Result<glow::Shader> {
    // SAFETY: forwarded from the caller.
    unsafe {
        let shader = gl.create_shader(kind).map_err(|e| anyhow!("create_shader({name}): {e}"))?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let log = gl.get_shader_info_log(shader);
            let stage = if kind == glow::VERTEX_SHADER { "vertex" } else { "fragment" };
            anyhow::bail!("{stage} shader '{name}' failed to compile: {log}");
        }
        Ok(shader)
    }
}
