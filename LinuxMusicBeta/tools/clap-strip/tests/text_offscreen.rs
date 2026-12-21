//! F8 milestone: one label is drawn through the GL atlas into an offscreen target. The picture must not be blank,
//! the ink must sit inside the text's box, and two runs must give the same bytes.
//! Needs the EGL surfaceless context (Mesa), as the other GL tests of the crates do.

use lm_clap_strip::text::{draw_label, Font, Label};
use lm_gl_core::{Bounds, Rgba, Scene};
use lm_gl_core_gl::GlCoreRenderer;

const W: u32 = 160;
const H: u32 = 32;
const PX: f32 = 16.0;
const X: f32 = 4.0;
const BASELINE: f32 = 24.0;

/// Draws "GAIN" in white on the black clear colour of the offscreen target, with `renderer`.
fn render_label(renderer: &mut GlCoreRenderer, font: &Font) -> Vec<u8> {
    let mut scene = Scene::new();
    let label = Label { text: "GAIN", px: PX, x: X, baseline: BASELINE, color: Rgba::new(1.0, 1.0, 1.0, 1.0) };
    let clip = Bounds::new(0.0, 0.0, W as f32, H as f32);
    draw_label(font, renderer.atlas(), &mut scene, &label, 0, clip).expect("atlas accepts the glyphs");
    scene.finish();
    renderer.render_rgba(&scene, W, H).expect("offscreen render")
}

/// Bounding box (x0, y0, x1, y1), exclusive ends, of the pixels with any red coverage. None when blank.
fn ink_box(buf: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..H {
        for x in 0..W {
            let i = ((y * W + x) * 4) as usize;
            if buf[i] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x0 <= x1 && x1 > 0).then_some((x0, y0, x1, y1))
}

#[test]
fn label_is_drawn_through_the_atlas_and_is_deterministic() {
    let font = Font::load().expect("bundled font");
    let width = font.text_width("GAIN", PX);
    assert!(width > 30.0, "advance of GAIN at {PX} px: {width}");

    // first run
    let mut first = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let a = render_label(&mut first, &font);
    assert_eq!(a.len(), (W * H * 4) as usize);
    let bbox = ink_box(&a).expect("the picture is not blank");

    // the box holds the text: it starts at the pen, is about as wide as the advance, and has the cap height
    let (x0, y0, x1, y1) = bbox;
    assert!(x0 >= X as u32 && x0 <= X as u32 + 2, "left edge {x0}");
    assert!((x1 as f32) > X + width * 0.6 && (x1 as f32) <= X + width + 2.0, "right edge {x1} for advance {width}");
    assert!(y0 < BASELINE as u32 && y1 <= BASELINE as u32 + 4, "top {y0}, bottom {y1} around baseline {BASELINE}");
    assert!(y1 - y0 >= 8, "ink is {} rows tall", y1 - y0);
    assert!(x1 - x0 >= 25, "ink is {} columns wide", x1 - x0);

    // same renderer again: the atlas already holds the glyphs, the bytes do not change
    let b = render_label(&mut first, &font);
    assert_eq!(a, b, "second frame with the same renderer differs");

    // second run: a new context, a new atlas, the same bytes
    let mut second = GlCoreRenderer::new_offscreen().expect("offscreen GL context");
    let c = render_label(&mut second, &font);
    assert_eq!(a, c, "second run differs from the first");
}
