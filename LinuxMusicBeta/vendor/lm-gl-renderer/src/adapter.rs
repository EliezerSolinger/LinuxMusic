//! F4: the gpui adapter over `lm-gl-core` / `lm-gl-core-gl`.
//!
//! This renderer owns what only a gpui window needs (the EGL window surface, vsync, swap failures, device
//! loss and `recover`, `GpuSpecs`, the "identical frame" skip) and hands the drawing to
//! `lm_gl_core_gl::GlCoreRenderer` on that context. Each frame the finished gpui `Scene` is converted to the
//! core scene (through the public accessors of the gpui fork) and drawn; the sprite atlas is the core atlas
//! behind `gpui::PlatformAtlas`.
//!
//! The conversion keeps the order of the gpui lists (they are already sorted by gpui's `finish`), so the
//! batches, and with them the picture, are the ones of the previous renderer (`renderer.rs`, still
//! selectable with `LM_RENDERER=gl-old`).

use std::{borrow::Cow, sync::Arc};

use anyhow::{Context as _, Result, anyhow, ensure};
use gpui::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureKind, BackgroundKind, ColorSpace, DevicePixels, GpuSpecs,
    PlatformAtlas, Scene, ScaledPixels, Size, get_gamma_correction_ratios,
};
use lm_gl_core as core;
use lm_gl_core_gl::{GlAtlas as CoreGlAtlas, GlCoreRenderer};
use parking_lot::Mutex;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{
    egl::EglContext,
    renderer::{GlSurfaceConfig, hash_bytes, slice_bytes},
};

/// Consecutive `eglSwapBuffers` failures after which the context counts as lost.
const SWAP_FAILURES_LOST: u32 = 60;

// ---------------------------------------------------------------------------------------------------------
// Atlas

/// `gpui::PlatformAtlas` over the core atlas. gpui keeps the keys (`AtlasState`); the core atlas allocates the
/// rectangles and holds the pixels until the renderer flushes them on the GL thread.
pub struct CoreAtlas(Mutex<AtlasState<CoreBackend>>);

struct CoreBackend {
    inner: Arc<Mutex<CoreGlAtlas>>,
}

fn to_gpui_tile(t: core::AtlasTile) -> gpui::AtlasTile {
    gpui::AtlasTile {
        texture_id: gpui::AtlasTextureId {
            index: t.texture_id.index,
            kind: match t.texture_id.kind {
                core::TextureKind::Monochrome => AtlasTextureKind::Monochrome,
                core::TextureKind::Polychrome => AtlasTextureKind::Polychrome,
            },
        },
        tile_id: gpui::TileId(t.tile_id.0),
        padding: t.padding,
        bounds: gpui::Bounds {
            origin: gpui::Point { x: DevicePixels(t.bounds.x), y: DevicePixels(t.bounds.y) },
            size: Size { width: DevicePixels(t.bounds.width), height: DevicePixels(t.bounds.height) },
        },
    }
}

/// `None` for subpixel tiles: the core has no such texture.
fn to_core_tile(t: &gpui::AtlasTile) -> Option<core::AtlasTile> {
    let kind = match t.texture_id.kind {
        AtlasTextureKind::Monochrome => core::TextureKind::Monochrome,
        AtlasTextureKind::Polychrome => core::TextureKind::Polychrome,
        AtlasTextureKind::Subpixel => return None,
    };
    Some(core::AtlasTile {
        texture_id: core::AtlasTextureId { index: t.texture_id.index, kind },
        tile_id: core::TileId(t.tile_id.0),
        padding: t.padding,
        bounds: core::TileRect {
            x: t.bounds.origin.x.0,
            y: t.bounds.origin.y.0,
            width: t.bounds.size.width.0,
            height: t.bounds.size.height.0,
        },
    })
}

impl AtlasBackend for CoreBackend {
    fn insert(&mut self, kind: AtlasTextureKind, size: Size<DevicePixels>, bytes: &[u8]) -> Result<gpui::AtlasTile> {
        let kind = match kind {
            AtlasTextureKind::Monochrome => core::TextureKind::Monochrome,
            AtlasTextureKind::Polychrome => core::TextureKind::Polychrome,
            AtlasTextureKind::Subpixel => anyhow::bail!("subpixel atlas tiles are not supported by the GL renderer"),
        };
        let (w, h) = (size.width.0.max(0) as usize, size.height.0.max(0) as usize);
        let expected = w * h * kind.bytes_per_pixel();
        ensure!(bytes.len() >= expected, "atlas tile data too short: {} < {expected}", bytes.len());
        let tile = self
            .inner
            .lock()
            .insert_anonymous(kind, w as u32, h as u32, &bytes[..expected])
            .map_err(|e| anyhow!("{e}"))
            .context("failed to allocate an atlas tile")?;
        Ok(to_gpui_tile(tile))
    }

    fn remove(&mut self, tile: gpui::AtlasTile) {
        if let Some(t) = to_core_tile(&tile) {
            self.inner.lock().remove_tile(&t);
        }
    }
}

impl PlatformAtlas for CoreAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<gpui::AtlasTile>> {
        self.0.lock().get_or_insert_with(key, build)
    }

    fn remove(&self, key: &AtlasKey) {
        self.0.lock().remove(key);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Scene conversion

/// CPU port of `hsla_to_rgba` in the (old) `common.glsl`: same operations in the same order.
fn hsla_to_rgba(h: f32, s: f32, l: f32, a: f32) -> core::Rgba {
    let h = h * 6.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let fmod = |a: f32, b: f32| a - b * (a / b).trunc();
    let x = c * (1.0 - (fmod(h, 2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (mut r, mut g, mut b) = (m, m, m);
    if (0.0..1.0).contains(&h) {
        r += c;
        g += x;
    } else if (1.0..2.0).contains(&h) {
        r += x;
        g += c;
    } else if (2.0..3.0).contains(&h) {
        g += c;
        b += x;
    } else if (3.0..4.0).contains(&h) {
        g += x;
        b += c;
    } else if (4.0..5.0).contains(&h) {
        r += x;
        b += c;
    } else {
        r += c;
        b += x;
    }
    core::Rgba::new(r, g, b, a)
}

fn hsla(c: &gpui::Hsla) -> core::Rgba {
    hsla_to_rgba(c.h, c.s, c.l, c.a)
}

fn bounds(b: &gpui::Bounds<ScaledPixels>) -> core::Bounds {
    core::Bounds::new(b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0)
}

fn mask(m: &gpui::ContentMask<ScaledPixels>) -> core::ContentMask {
    core::ContentMask { bounds: bounds(&m.bounds) }
}

fn corners(c: &gpui::Corners<ScaledPixels>) -> core::Corners {
    core::Corners { top_left: c.top_left.0, top_right: c.top_right.0, bottom_right: c.bottom_right.0, bottom_left: c.bottom_left.0 }
}

fn edges(e: &gpui::Edges<ScaledPixels>) -> core::Edges {
    core::Edges { top: e.top.0, right: e.right.0, bottom: e.bottom.0, left: e.left.0 }
}

/// Fills the core scene model has no equivalent for (patterns, Oklab gradients) are drawn as their solid
/// colour; the count is reported once.
static UNSUPPORTED_FILLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn background(bg: &gpui::Background) -> core::Background {
    match bg.kind() {
        BackgroundKind::Solid(c) => core::Background::Solid(hsla(&c)),
        BackgroundKind::LinearGradient { color_space: ColorSpace::Srgb, angle, from, to } => core::Background::LinearGradient {
            angle_deg: angle,
            from: core::ColorStop { color: hsla(&from.color), percentage: from.percentage },
            to: core::ColorStop { color: hsla(&to.color), percentage: to.percentage },
        },
        BackgroundKind::LinearGradient { from, .. } => {
            note_unsupported("Oklab gradient");
            core::Background::Solid(hsla(&from.color))
        }
        BackgroundKind::Pattern { color, .. } => {
            note_unsupported("pattern fill");
            core::Background::Solid(hsla(&color))
        }
    }
}

fn note_unsupported(what: &str) {
    if UNSUPPORTED_FILLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
        eprintln!("LM-GL: {what} is not supported by the core renderer; drawn as a solid colour (reported once)");
    }
}

/// Converts the finished gpui scene into `out` (lists keep their order; nothing is sorted again).
/// Subpixel sprites and surfaces are not drawn by this renderer and are left out.
fn convert(s: &Scene, out: &mut core::Scene) {
    out.clear();
    out.quads.extend(s.quads.iter().map(|q| core::Quad {
        order: q.order,
        border_style: match q.border_style {
            gpui::BorderStyle::Solid => core::BorderStyle::Solid,
            gpui::BorderStyle::Dashed => core::BorderStyle::Dashed,
        },
        bounds: bounds(&q.bounds),
        content_mask: mask(&q.content_mask),
        background: background(&q.background),
        border_color: hsla(&q.border_color),
        corner_radii: corners(&q.corner_radii),
        border_widths: edges(&q.border_widths),
    }));
    out.shadows.extend(s.shadows.iter().map(|x| core::Shadow {
        order: x.order,
        blur_sigma: x.blur_radius.0,
        bounds: bounds(&x.bounds),
        corner_radii: corners(&x.corner_radii),
        content_mask: mask(&x.content_mask),
        color: hsla(&x.color),
        element_bounds: bounds(&x.element_bounds),
        element_corner_radii: corners(&x.element_corner_radii),
        inset: x.inset != 0,
    }));
    out.underlines.extend(s.underlines.iter().map(|u| core::Underline {
        order: u.order,
        bounds: bounds(&u.bounds),
        content_mask: mask(&u.content_mask),
        color: hsla(&u.color),
        thickness: u.thickness.0,
        wavy: u.wavy.get(),
    }));
    out.mono_sprites.extend(s.monochrome_sprites.iter().filter_map(|m| {
        Some(core::MonoSprite {
            order: m.order,
            tile: to_core_tile(&m.tile)?,
            bounds: bounds(&m.bounds),
            content_mask: mask(&m.content_mask),
            color: hsla(&m.color),
            transformation: core::TransformationMatrix {
                rotation_scale: m.transformation.rotation_scale,
                translation: m.transformation.translation,
            },
        })
    }));
    out.poly_sprites.extend(s.polychrome_sprites.iter().filter_map(|p| {
        Some(core::PolySprite {
            order: p.order,
            tile: to_core_tile(&p.tile)?,
            grayscale: p.grayscale.get(),
            opacity: p.opacity,
            bounds: bounds(&p.bounds),
            content_mask: mask(&p.content_mask),
            corner_radii: corners(&p.corner_radii),
            transformation: core::TransformationMatrix {
                rotation_scale: p.transformation.rotation_scale,
                translation: p.transformation.translation,
            },
        })
    }));
    out.paths.extend(s.paths.iter().map(|p| core::Path {
        order: p.order,
        // The record of a path holds its clipped bounds (as the previous renderer did).
        bounds: bounds(&p.clipped_bounds()),
        content_mask: mask(&p.content_mask),
        vertices: p
            .vertices
            .iter()
            .map(|v| core::PathVertex {
                xy_position: core::Point { x: v.xy_position.x.0, y: v.xy_position.y.0 },
                st_position: core::Point { x: v.st_position.x, y: v.st_position.y },
                content_mask: mask(&v.content_mask),
            })
            .collect(),
        color: background(&p.color),
    }));
}

// ---------------------------------------------------------------------------------------------------------
// Renderer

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

pub struct CoreAdapterRenderer {
    // Drop order: the core renderer first (its GL objects die with the context), then the context.
    core: Option<GlCoreRenderer>,
    egl: Option<EglContext>,
    atlas: Arc<CoreAtlas>,
    atlas_dyn: Arc<dyn PlatformAtlas>,
    inner_atlas: Arc<Mutex<CoreGlAtlas>>,
    scene: core::Scene,
    size: Size<DevicePixels>,
    max_texture_size: u32,
    transparent: bool,
    has_alpha: bool,
    renderer_name: String,
    version_string: String,
    last_hash: Option<u64>,
    stats_enabled: bool,
    stats: Stats,
    last_stats_print: std::time::Instant,
    swap_errors: u32,
    consecutive_swap_failures: u32,
    context_lost: bool,
    warned_zero_size: bool,
}

impl CoreAdapterRenderer {
    pub fn new<W: HasWindowHandle + HasDisplayHandle>(window: &W, config: GlSurfaceConfig) -> Result<Self> {
        Self::create(window, config, None)
    }

    fn create<W: HasWindowHandle + HasDisplayHandle>(
        window: &W,
        config: GlSurfaceConfig,
        atlas: Option<(Arc<CoreAtlas>, Arc<Mutex<CoreGlAtlas>>)>,
    ) -> Result<Self> {
        let display = window.display_handle().map_err(|e| anyhow!("no display handle: {e}"))?.as_raw();
        let handle = window.window_handle().map_err(|e| anyhow!("no window handle: {e}"))?.as_raw();
        let egl = EglContext::new(display, handle).context("creating the EGL/GL context")?;
        let vsync = std::env::var("LM_GL_VSYNC").map(|v| v != "0").unwrap_or(true);
        egl.set_swap_interval(if vsync { 1 } else { 0 });
        Self::init(egl, config, vsync, atlas)
    }

    /// A renderer with no window (surfaceless EGL context) that draws into its own framebuffer.
    pub fn new_offscreen() -> Result<Self> {
        let egl = EglContext::new_headless().context("creating the offscreen EGL/GL context")?;
        let config = GlSurfaceConfig { size: gpui::size(DevicePixels(1), DevicePixels(1)), transparent: false };
        Self::init(egl, config, false, None)
    }

    fn init(
        egl: EglContext,
        config: GlSurfaceConfig,
        vsync: bool,
        atlas: Option<(Arc<CoreAtlas>, Arc<Mutex<CoreGlAtlas>>)>,
    ) -> Result<Self> {
        // SAFETY: the EGL context was made current on this thread by its constructor; the loader resolves the
        // entry points of that context.
        let mut core = unsafe { GlCoreRenderer::from_loader(|name| egl.proc_address(name)) }?;
        let max_texture_size = core.max_texture_size();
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
        debug_assert_eq!(core::gamma_correction_ratios(gamma), get_gamma_correction_ratios(gamma));
        core.set_text_params(gamma, contrast);
        let (renderer_name, version_string) = core.gl_strings();
        eprintln!(
            "LM-GL: info: GL_RENDERER={renderer_name} | GL_VERSION={version_string} | context={} | {} | vsync={} | initial size={}x{} transparent={} | core adapter",
            egl.profile, egl.config_info, vsync, config.size.width.0, config.size.height.0, config.transparent
        );
        let (atlas, inner_atlas) = atlas.unwrap_or_else(|| {
            let inner = Arc::new(Mutex::new(CoreGlAtlas::new(max_texture_size)));
            (Arc::new(CoreAtlas(Mutex::new(AtlasState::new(CoreBackend { inner: inner.clone() })))), inner)
        });
        let atlas_dyn: Arc<dyn PlatformAtlas> = atlas.clone();
        let has_alpha = egl.alpha_size > 0;
        Ok(Self {
            core: Some(core),
            egl: Some(egl),
            atlas,
            atlas_dyn,
            inner_atlas,
            scene: core::Scene::new(),
            size: config.size,
            max_texture_size,
            transparent: config.transparent && std::env::var("LM_GL_TRANSPARENT").is_ok_and(|v| v == "1"),
            has_alpha,
            renderer_name,
            version_string,
            last_hash: None,
            stats_enabled: std::env::var("LM_GL_STATS").is_ok(),
            stats: Stats::default(),
            last_stats_print: std::time::Instant::now(),
            swap_errors: 0,
            consecutive_swap_failures: 0,
            context_lost: false,
            warned_zero_size: false,
        })
    }

    pub fn update_drawable_size(&mut self, size: Size<DevicePixels>) {
        if size != self.size {
            self.size = size;
            self.last_hash = None;
        }
    }

    pub fn update_transparency(&mut self, transparent: bool) {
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

    pub fn sprite_atlas(&self) -> &Arc<dyn PlatformAtlas> {
        &self.atlas_dyn
    }

    pub fn gpu_specs(&self) -> Option<GpuSpecs> {
        let lower = self.renderer_name.to_lowercase();
        Some(GpuSpecs {
            is_software_emulated: lower.contains("llvmpipe") || lower.contains("softpipe") || lower.contains("swrast"),
            device_name: self.renderer_name.clone(),
            driver_name: "OpenGL 3.3 (lm-gl-core adapter)".to_string(),
            driver_info: self.version_string.clone(),
        })
    }

    pub fn max_texture_size(&self) -> u32 {
        self.max_texture_size
    }

    pub fn unconfigure_surface(&mut self) {
        self.last_hash = None;
    }

    pub fn replace_surface(&mut self, config: GlSurfaceConfig) {
        self.size = config.size;
        self.last_hash = None;
    }

    pub fn destroy(&mut self) {
        // Dropping the EGL context releases every GL object with it.
        self.core = None;
        self.egl = None;
    }

    pub fn device_lost(&self) -> bool {
        self.context_lost
    }

    pub fn invalidate(&mut self) {
        self.last_hash = None;
    }

    /// Rebuilds the context and the core renderer after a loss. The atlas is kept (gpui holds its handle) but
    /// emptied: its textures died with the old context and are recreated on demand. On error `self` is left
    /// unchanged, still lost.
    pub fn recover<W: HasWindowHandle + HasDisplayHandle>(&mut self, window: &W) -> Result<()> {
        let config = GlSurfaceConfig { size: self.size, transparent: self.transparent };
        let shared = (self.atlas.clone(), self.inner_atlas.clone());
        let new = Self::create(window, config, Some(shared)).map_err(|e| {
            eprintln!("LM-GL: recover failed: {e:#}");
            e
        })?;
        self.atlas.0.lock().clear(|b| b.inner.lock().clear());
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

    /// An identical scene (and identical atlas content, size, transparency) draws the same picture.
    fn hash_scene(&self, scene: &Scene) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        h = hash_bytes(h, &(self.size.width.0 as u64 | (self.size.height.0 as u64) << 32).to_le_bytes());
        h = hash_bytes(h, &[self.transparent as u8]);
        h = hash_bytes(h, &self.inner_atlas.lock().version().to_le_bytes());
        h = hash_bytes(h, slice_bytes(&scene.quads));
        h = hash_bytes(h, slice_bytes(&scene.shadows));
        h = hash_bytes(h, slice_bytes(&scene.underlines));
        h = hash_bytes(h, slice_bytes(&scene.monochrome_sprites));
        h = hash_bytes(h, slice_bytes(&scene.polychrome_sprites));
        for p in &scene.paths {
            h = hash_bytes(h, slice_bytes(&p.vertices));
            h = hash_bytes(h, slice_bytes(std::slice::from_ref(&p.color)));
            h = hash_bytes(h, slice_bytes(std::slice::from_ref(&p.bounds)));
            h = hash_bytes(h, slice_bytes(std::slice::from_ref(&p.content_mask)));
            h = hash_bytes(h, &(p.order as u64).to_le_bytes());
        }
        h = hash_bytes(h, &(scene.paths.len() as u64).to_le_bytes());
        h = hash_bytes(h, &(scene.subpixel_sprites.len() as u64).to_le_bytes());
        h = hash_bytes(h, &(scene.surfaces.len() as u64).to_le_bytes());
        h
    }

    pub fn draw(&mut self, scene: &Scene) -> bool {
        if self.context_lost || self.egl.is_none() || self.core.is_none() {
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

        convert(scene, &mut self.scene);
        let premultiplied = self.transparent && self.has_alpha;
        let clear_alpha = if premultiplied { 0.0 } else { 1.0 };
        let result = {
            let core = self.core.as_mut().expect("checked above");
            let mut atlas = self.inner_atlas.lock();
            core.draw_external(&mut atlas, &self.scene, width as u32, height as u32, None, [0.0, 0.0, 0.0, clear_alpha], premultiplied)
        };
        if let Err(e) = result {
            eprintln!("LM-GL: draw failed: {e:#}");
            return false;
        }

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
        if self.stats_enabled {
            self.stats.batches += scene.batches().count() as u64;
            self.stats.quads += scene.quads.len() as u64;
            self.stats.shadows += scene.shadows.len() as u64;
            self.stats.paths += scene.paths.len() as u64;
            self.stats.underlines += scene.underlines.len() as u64;
            self.stats.mono += scene.monochrome_sprites.len() as u64;
            self.stats.subpixel += scene.subpixel_sprites.len() as u64;
            self.stats.poly += scene.polychrome_sprites.len() as u64;
            self.stats.surfaces += scene.surfaces.len() as u64;
        }
        self.maybe_print_stats();
        true
    }

    /// Render `scene` into the offscreen target without reading it back.
    pub fn render_offscreen(&mut self, scene: &Scene, size: Size<DevicePixels>) -> Result<()> {
        let egl = self.egl.as_ref().context("the renderer was destroyed")?;
        if !egl.is_current() {
            egl.make_current()?;
        }
        let (w, h) = (size.width.0, size.height.0);
        ensure!(w > 0 && h > 0, "invalid offscreen render target size {w}x{h}");
        convert(scene, &mut self.scene);
        let core = self.core.as_mut().context("the renderer was destroyed")?;
        let mut atlas = self.inner_atlas.lock();
        core.draw_to_target(&mut atlas, &self.scene, w as u32, h as u32)?;
        self.size = size;
        Ok(())
    }

    /// Render `scene` offscreen and return the picture (top row first), like gpui's headless renderers.
    pub fn render_to_image(&mut self, scene: &Scene, size: Size<DevicePixels>) -> Result<image::RgbaImage> {
        self.render_offscreen(scene, size)?;
        let flipped = self.core.as_mut().context("the renderer was destroyed")?.read_target()?;
        image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, flipped).context("offscreen image size mismatch")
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

impl Drop for CoreAdapterRenderer {
    fn drop(&mut self) {
        // The EGL context (dropped with `egl`) owns the GL objects; make it current so they can go.
        if let Some(egl) = &self.egl {
            let _ = egl.make_current();
        }
    }
}
