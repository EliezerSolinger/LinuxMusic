//! F3/F5 parity check: the same synthetic scene drawn by the gpui renderer of this crate (offscreen) and by
//! the gpui-free backend `lm-gl-core-gl` (scene converted from the gpui one). Prints, for the full scene and
//! for each primitive kind alone, the number of differing pixels and the largest channel difference.
//!
//! Usage: core_parity [out_dir]   (with out_dir, writes the two full frames as PPM;
//! CORE_PARITY_PERTURB=1 changes one colour on the core side as a negative control)
//! The conversion below is a prototype of the F4 adapter: gpui structs -> lm-gl-core structs.
mod common;

use gpui::{DevicePixels, ScaledPixels, Scene, size};
use lm_gl_core::{
    Atlas, AtlasKey, AtlasTile, Background, BorderStyle, Bounds, ColorStop, ContentMask, Corners, Edges, MonoSprite,
    Path, PathVertex, Point, PolySprite, Quad, Rgba, Shadow, TextureKind, TransformationMatrix, Underline,
};
use lm_gl_core::Scene as CoreScene;
use lm_gl_core_gl::GlCoreRenderer;
use lm_gl_renderer::GlRenderer;

use common::scene::{H, W, build_scene};

/// CPU port of `hsla_to_rgba` in `common.glsl` (same operations in the same order).
fn hsla_to_rgba(h: f32, s: f32, l: f32, a: f32) -> Rgba {
    let h = h * 6.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let fmod = |a: f32, b: f32| a - b * (a / b).trunc();
    let x = c * (1.0 - (fmod(h, 2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (mut r, mut g, mut b) = (m, m, m);
    if h >= 0.0 && h < 1.0 {
        r += c;
        g += x;
    } else if h >= 1.0 && h < 2.0 {
        r += x;
        g += c;
    } else if h >= 2.0 && h < 3.0 {
        g += c;
        b += x;
    } else if h >= 3.0 && h < 4.0 {
        g += x;
        b += c;
    } else if h >= 4.0 && h < 5.0 {
        r += x;
        b += c;
    } else {
        r += c;
        b += x;
    }
    Rgba::new(r, g, b, a)
}

fn hsla(c: &gpui::Hsla) -> Rgba {
    hsla_to_rgba(c.h, c.s, c.l, c.a)
}

fn bounds(b: &gpui::Bounds<ScaledPixels>) -> Bounds {
    Bounds::new(b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0)
}

fn mask(m: &gpui::ContentMask<ScaledPixels>) -> ContentMask {
    ContentMask { bounds: bounds(&m.bounds) }
}

fn corners(c: &gpui::Corners<ScaledPixels>) -> Corners {
    Corners { top_left: c.top_left.0, top_right: c.top_right.0, bottom_right: c.bottom_right.0, bottom_left: c.bottom_left.0 }
}

fn edges(e: &gpui::Edges<ScaledPixels>) -> Edges {
    Edges { top: e.top.0, right: e.right.0, bottom: e.bottom.0, left: e.left.0 }
}

/// gpui `Background` has private fields: read its 18 words (repr(C), 72 bytes), as the renderer does.
fn background(bg: &gpui::Background) -> Background {
    assert_eq!(std::mem::size_of::<gpui::Background>(), 72);
    // SAFETY: `Background` is repr(C) with 18 four-byte words and no padding (checked above).
    let w: [u32; 18] = unsafe { std::mem::transmute_copy(bg) };
    let f = |i: usize| f32::from_bits(w[i]);
    assert_eq!(w[1], 0, "only sRGB gradients are in the parity scene");
    let solid = hsla_to_rgba(f(2), f(3), f(4), f(5));
    match w[0] {
        0 => Background::Solid(solid),
        1 => Background::LinearGradient {
            angle_deg: f(6),
            from: ColorStop { color: hsla_to_rgba(f(7), f(8), f(9), f(10)), percentage: f(11) },
            to: ColorStop { color: hsla_to_rgba(f(12), f(13), f(14), f(15)), percentage: f(16) },
        },
        tag => panic!("background tag {tag} is not in the parity scene"),
    }
}

/// gpui `PaddedBool32` is a private-module type holding a u32 that is 0 or 1 (`repr(transparent)`).
fn padded_bool<T>(b: &T) -> bool {
    assert_eq!(std::mem::size_of::<T>(), 4);
    // SAFETY: the value is a 4-byte repr(transparent) wrapper of u32 (checked above).
    let v: u32 = unsafe { std::ptr::read(b as *const T as *const u32) };
    v != 0
}

/// Tile data of the parity scene, the same bytes `build_scene` uploads to the gpui atlas.
fn ring_tile() -> Vec<u8> {
    let mut data = vec![0u8; 64 * 64];
    for y in 0..64 {
        for x in 0..64 {
            let dx = x as f32 - 31.5;
            let dy = y as f32 - 31.5;
            let d = (dx * dx + dy * dy).sqrt();
            let ring = (1.0 - ((d - 24.0).abs() - 3.0).clamp(0.0, 1.0)).max(0.0);
            let bar = if dx.abs() < 2.5 && dy < 0.0 && dy > -22.0 { 1.0 } else { 0.0 };
            data[y * 64 + x] = (ring.max(bar) * 255.0) as u8;
        }
    }
    data
}

fn gradient_tile() -> Vec<u8> {
    let mut data = vec![0u8; 64 * 64 * 4];
    for y in 0..64usize {
        for x in 0..64usize {
            let i = (y * 64 + x) * 4;
            let inside = x > 3 && x < 60 && y > 3 && y < 60;
            let a = if inside { 255u8 } else { 0 };
            data[i] = (x * 4) as u8;
            data[i + 1] = (y * 4) as u8;
            data[i + 2] = 255 - (x * 2) as u8;
            data[i + 3] = a;
        }
    }
    data
}

/// Tiles of the core atlas used by the converted scene: one monochrome and one polychrome tile.
struct CoreTiles {
    mono: AtlasTile,
    poly: AtlasTile,
}

fn upload_tiles(core: &mut GlCoreRenderer) -> anyhow::Result<CoreTiles> {
    let atlas = core.atlas();
    let mono_key = AtlasKey::Svg { path: "ring".to_string(), width: 64, height: 64 };
    let mono = atlas.allocate(&mono_key, 64, 64, TextureKind::Monochrome).map_err(|e| anyhow::anyhow!("{e}"))?;
    atlas.upload(&mono, &ring_tile()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let poly_key = AtlasKey::Image { image_id: 7, frame_index: 0 };
    let poly = atlas.allocate(&poly_key, 64, 64, TextureKind::Polychrome).map_err(|e| anyhow::anyhow!("{e}"))?;
    atlas.upload(&poly, &gradient_tile()).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(CoreTiles { mono, poly })
}

/// Converts a gpui scene (already finished) to the core scene. The sprites use the core tiles: the parity
/// scene has one monochrome and one polychrome tile, so every sprite maps to the tile of its kind.
fn convert(s: &Scene, tiles: &CoreTiles) -> CoreScene {
    let mut out = CoreScene::new();
    out.quads = s
        .quads
        .iter()
        .map(|q| Quad {
            order: q.order,
            border_style: match q.border_style {
                gpui::BorderStyle::Solid => BorderStyle::Solid,
                gpui::BorderStyle::Dashed => BorderStyle::Dashed,
            },
            bounds: bounds(&q.bounds),
            content_mask: mask(&q.content_mask),
            background: background(&q.background),
            border_color: hsla(&q.border_color),
            corner_radii: corners(&q.corner_radii),
            border_widths: edges(&q.border_widths),
        })
        .collect();
    out.shadows = s
        .shadows
        .iter()
        .map(|x| Shadow {
            order: x.order,
            blur_sigma: x.blur_radius.0,
            bounds: bounds(&x.bounds),
            corner_radii: corners(&x.corner_radii),
            content_mask: mask(&x.content_mask),
            color: hsla(&x.color),
            element_bounds: bounds(&x.element_bounds),
            element_corner_radii: corners(&x.element_corner_radii),
            inset: x.inset != 0,
        })
        .collect();
    out.underlines = s
        .underlines
        .iter()
        .map(|u| Underline {
            order: u.order,
            bounds: bounds(&u.bounds),
            content_mask: mask(&u.content_mask),
            color: hsla(&u.color),
            thickness: u.thickness.0,
            wavy: padded_bool(&u.wavy),
        })
        .collect();
    out.mono_sprites = s
        .monochrome_sprites
        .iter()
        .map(|m| MonoSprite {
            order: m.order,
            tile: tiles.mono,
            bounds: bounds(&m.bounds),
            content_mask: mask(&m.content_mask),
            color: hsla(&m.color),
            transformation: TransformationMatrix {
                rotation_scale: m.transformation.rotation_scale,
                translation: m.transformation.translation,
            },
        })
        .collect();
    out.poly_sprites = s
        .polychrome_sprites
        .iter()
        .map(|p| PolySprite {
            order: p.order,
            tile: tiles.poly,
            grayscale: padded_bool(&p.grayscale),
            opacity: p.opacity,
            bounds: bounds(&p.bounds),
            content_mask: mask(&p.content_mask),
            corner_radii: corners(&p.corner_radii),
            transformation: Default::default(),
        })
        .collect();
    out.paths = s
        .paths
        .iter()
        .map(|p| Path {
            order: p.order,
            bounds: bounds(&p.bounds),
            content_mask: mask(&p.content_mask),
            vertices: p
                .vertices
                .iter()
                .map(|v| PathVertex {
                    xy_position: Point { x: v.xy_position.x.0, y: v.xy_position.y.0 },
                    st_position: Point { x: v.st_position.x, y: v.st_position.y },
                    content_mask: mask(&v.content_mask),
                })
                .collect(),
            color: background(&p.color),
        })
        .collect();
    // Negative control (CORE_PARITY_PERTURB=1): a 0.002 change of one colour must show up as differences.
    if std::env::var("CORE_PARITY_PERTURB").is_ok_and(|v| v == "1") {
        for q in &mut out.quads {
            if let Background::Solid(c) = &mut q.background {
                c.r += 0.002;
            }
        }
    }
    out.finish();
    out
}

/// Counts pixels that differ in any channel and the largest channel difference.
fn compare(a: &[u8], b: &[u8]) -> (usize, u8, Option<(usize, usize)>) {
    assert_eq!(a.len(), b.len());
    let mut differing = 0usize;
    let mut max = 0u8;
    let mut first = None;
    for (i, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        let d = (0..4).map(|c| pa[c].abs_diff(pb[c])).max().unwrap_or(0);
        if d > 0 {
            differing += 1;
            if first.is_none() {
                first = Some((i % W as usize, i / W as usize));
            }
        }
        max = max.max(d);
    }
    (differing, max, first)
}

fn write_ppm(path: &str, rgba: &[u8]) {
    let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
    for p in rgba.chunks_exact(4) {
        ppm.extend_from_slice(&p[..3]);
    }
    std::fs::write(path, ppm).expect("write ppm");
}

fn only(scene: &Scene, kind: &str) -> Scene {
    let mut s = Scene::default();
    match kind {
        "quads" => s.quads = scene.quads.clone(),
        "shadows" => s.shadows = scene.shadows.clone(),
        // The page background under the shadows, so that the blur shows up in the pixels.
        "shadows_bg" => {
            let mut bg = scene.quads[0];
            bg.order = 0;
            s.quads = vec![bg];
            s.shadows = scene.shadows.clone();
        }
        "underlines" => s.underlines = scene.underlines.clone(),
        "mono" => s.monochrome_sprites = scene.monochrome_sprites.clone(),
        "poly" => s.polychrome_sprites = scene.polychrome_sprites.clone(),
        "paths" => s.paths = scene.paths.clone(),
        _ => s = scene_clone(scene),
    }
    s
}

fn scene_clone(scene: &Scene) -> Scene {
    let mut s = Scene::default();
    s.shadows = scene.shadows.clone();
    s.quads = scene.quads.clone();
    s.paths = scene.paths.clone();
    s.underlines = scene.underlines.clone();
    s.monochrome_sprites = scene.monochrome_sprites.clone();
    s.polychrome_sprites = scene.polychrome_sprites.clone();
    s
}

fn main() {
    let out_dir = std::env::args().nth(1);
    let mut gpui_r = GlRenderer::new_offscreen().expect("gpui offscreen renderer");
    let atlas = gpui_r.sprite_atlas().clone();
    let scene = build_scene(atlas.as_ref());

    let mut core = GlCoreRenderer::new_offscreen().expect("core offscreen renderer");
    let tiles = upload_tiles(&mut core).expect("core atlas");

    let target = size(DevicePixels(W), DevicePixels(H));
    let kinds = ["all", "quads", "shadows", "shadows_bg", "underlines", "mono", "poly", "paths"];
    for kind in kinds {
        let g_scene = if kind == "all" { scene_clone(&scene) } else { only(&scene, kind) };
        let c_scene = convert(&g_scene, &tiles);
        let g_img = gpui_r.render_to_image(&g_scene, target).expect("gpui render");
        let c_px = core.render_rgba(&c_scene, W as u32, H as u32).expect("core render");
        let (differing, max, first) = compare(g_img.as_raw(), &c_px);
        let lit = g_img.as_raw().chunks_exact(4).filter(|p| p[..3] != [0, 0, 0]).count();
        let lit_core = c_px.chunks_exact(4).filter(|p| p[..3] != [0, 0, 0]).count();
        println!(
            "parity {kind:<10} differing pixels {differing:>7}  max channel diff {max:>3}  first at {first:?}  (lit px gpui {lit}, core {lit_core})"
        );
        if kind == "all" {
            if let Some(dir) = &out_dir {
                write_ppm(&format!("{dir}/gpui-full.ppm"), g_img.as_raw());
                write_ppm(&format!("{dir}/core-full.ppm"), &c_px);
            }
        }
    }
}
