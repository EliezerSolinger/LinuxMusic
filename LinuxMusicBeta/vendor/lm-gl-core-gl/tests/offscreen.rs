//! GL tests of the offscreen backend: each needs the EGL surfaceless context (Mesa), as the renderer does.
use lm_gl_core::{
    Background, Bounds, BorderStyle, ContentMask, Corners, Edges, PolySprite, Quad, Rgba, Scene, Shadow,
    TextureKind, TransformationMatrix,
};
use lm_gl_core_gl::GlCoreRenderer;

fn px(buf: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn clip(w: f32, h: f32) -> ContentMask {
    ContentMask { bounds: Bounds::new(0.0, 0.0, w, h) }
}

fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| x.abs_diff(*y) <= tol)
}

#[test]
fn empty_scene_is_opaque_black() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let buf = r.render_rgba(&Scene::new(), 32, 16).unwrap();
    assert_eq!(buf.len(), 32 * 16 * 4);
    assert!(buf.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
}

#[test]
fn solid_quad_fills_its_bounds_and_nothing_else() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let mut s = Scene::new();
    s.quads.push(Quad {
        order: 0,
        bounds: Bounds::new(4.0, 4.0, 16.0, 8.0),
        content_mask: clip(32.0, 16.0),
        background: Background::Solid(Rgba::new(0.25, 0.5, 0.75, 1.0)),
        ..Default::default()
    });
    s.finish();
    let (w, h) = (32usize, 16usize);
    let buf = r.render_rgba(&s, w as u32, h as u32).unwrap();
    // Row 0 is the top of the picture: the quad spans rows 4..12 and columns 4..20.
    assert!(close(px(&buf, w, 10, 8), [64, 128, 191, 255], 1), "inside: {:?}", px(&buf, w, 10, 8));
    assert_eq!(px(&buf, w, 0, 0), [0, 0, 0, 255]);
    assert_eq!(px(&buf, w, 25, 8), [0, 0, 0, 255]);
    assert_eq!(px(&buf, w, 10, 2), [0, 0, 0, 255]);
    assert_eq!(px(&buf, w, 10, 14), [0, 0, 0, 255]);
}

#[test]
fn rounded_quad_clips_its_corner_and_a_shadow_spreads_outside() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let mut s = Scene::new();
    s.shadows.push(Shadow {
        order: 0,
        blur_sigma: 2.0,
        bounds: Bounds::new(10.0, 10.0, 12.0, 12.0),
        corner_radii: Corners::all(0.0),
        content_mask: clip(40.0, 40.0),
        color: Rgba::new(1.0, 1.0, 1.0, 1.0),
        element_bounds: Bounds::new(10.0, 10.0, 12.0, 12.0),
        element_corner_radii: Corners::all(0.0),
        inset: false,
    });
    s.quads.push(Quad {
        order: 1,
        border_style: BorderStyle::Solid,
        bounds: Bounds::new(10.0, 10.0, 12.0, 12.0),
        content_mask: clip(40.0, 40.0),
        background: Background::Solid(Rgba::new(1.0, 0.0, 0.0, 1.0)),
        corner_radii: Corners::all(6.0),
        border_widths: Edges::all(0.0),
        ..Default::default()
    });
    s.finish();
    let (w, h) = (40usize, 40usize);
    let buf = r.render_rgba(&s, w as u32, h as u32).unwrap();
    // The rounded corner at the top left (10,10) is not painted by the quad, but the shadow is there.
    assert_ne!(px(&buf, w, 10, 10)[0], 255, "corner must not be solid red");
    assert_eq!(px(&buf, w, 16, 16), [255, 0, 0, 255]);
    // Outside the quad the white blurred shadow leaves a grey halo (not black).
    let halo = px(&buf, w, 8, 16);
    assert!(halo[0] > 0 && halo[0] < 255, "halo {halo:?}");
}

#[test]
fn two_frames_in_a_row_do_not_leak_state() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let mut s = Scene::new();
    s.quads.push(Quad {
        bounds: Bounds::new(0.0, 0.0, 8.0, 8.0),
        content_mask: clip(8.0, 8.0),
        background: Background::Solid(Rgba::new(0.0, 1.0, 0.0, 1.0)),
        ..Default::default()
    });
    s.finish();
    let a = r.render_rgba(&s, 8, 8).unwrap();
    let b = r.render_rgba(&Scene::new(), 8, 8).unwrap();
    let c = r.render_rgba(&s, 8, 8).unwrap();
    assert_eq!(a, c);
    assert!(b.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
}

#[test]
fn bad_sizes_are_errors_not_panics() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    assert!(r.render_rgba(&Scene::new(), 0, 4).is_err());
    let too_big = r.max_texture_size() + 1;
    assert!(r.render_rgba(&Scene::new(), too_big, 4).is_err());
}

/// A 2x2 colour tile (red, green / blue, white) drawn 1:1 at (3, 3), so every texel lands on one pixel.
fn poly_scene(r: &mut GlCoreRenderer, t: TransformationMatrix) -> Scene {
    let pixels: Vec<u8> = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [255, 255, 255, 255]].concat(); // BGRA, as gpui images are
    let tile = r.atlas().insert_anonymous(TextureKind::Polychrome, 2, 2, &pixels).unwrap();
    let mut s = Scene::new();
    s.poly_sprites.push(PolySprite {
        bounds: Bounds::new(3.0, 3.0, 2.0, 2.0),
        content_mask: clip(16.0, 8.0),
        tile,
        opacity: 1.0,
        transformation: t,
        ..Default::default()
    });
    s.finish();
    s
}

#[test]
fn polychrome_sprite_with_the_identity_draws_the_tile_as_is() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let s = poly_scene(&mut r, TransformationMatrix::default());
    let w = 16usize;
    let buf = r.render_rgba(&s, w as u32, 8).unwrap();
    assert!(close(px(&buf, w, 3, 3), [255, 0, 0, 255], 2));
    assert!(close(px(&buf, w, 4, 3), [0, 255, 0, 255], 2));
    assert!(close(px(&buf, w, 3, 4), [0, 0, 255, 255], 2));
    assert!(close(px(&buf, w, 4, 4), [255, 255, 255, 255], 2));
    assert_eq!(px(&buf, w, 2, 3), [0, 0, 0, 255]);
}

#[test]
fn polychrome_sprite_turned_90_degrees_and_moved_lands_where_the_matrix_says() {
    let mut r = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    // 90 degrees about the centre (4, 4): R = [[0, -1], [1, 0]], t = (8, 0). Red (top-left) goes to the
    // top-right, green to the bottom-right, blue to the top-left, white to the bottom-left.
    let turned = TransformationMatrix { rotation_scale: [[0.0, -1.0], [1.0, 0.0]], translation: [8.0, 0.0] };
    let s = poly_scene(&mut r, turned);
    let w = 16usize;
    let buf = r.render_rgba(&s, w as u32, 8).unwrap();
    assert!(close(px(&buf, w, 4, 3), [255, 0, 0, 255], 2), "top-right: {:?}", px(&buf, w, 4, 3));
    assert!(close(px(&buf, w, 4, 4), [0, 255, 0, 255], 2), "bottom-right: {:?}", px(&buf, w, 4, 4));
    assert!(close(px(&buf, w, 3, 3), [0, 0, 255, 255], 2), "top-left: {:?}", px(&buf, w, 3, 3));
    assert!(close(px(&buf, w, 3, 4), [255, 255, 255, 255], 2), "bottom-left: {:?}", px(&buf, w, 3, 4));
    // Same turn, then 6 pixels to the right.
    let moved = TransformationMatrix { rotation_scale: [[0.0, -1.0], [1.0, 0.0]], translation: [14.0, 0.0] };
    let s = poly_scene(&mut r, moved);
    let buf = r.render_rgba(&s, w as u32, 8).unwrap();
    assert!(close(px(&buf, w, 10, 3), [255, 0, 0, 255], 2), "moved top-right: {:?}", px(&buf, w, 10, 3));
    assert_eq!(px(&buf, w, 4, 3), [0, 0, 0, 255]);
}
