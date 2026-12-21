//! The primitives the renderer draws. Each carries its `order` (the painter's order from the
//! producer), its `bounds` and its `content_mask`, as the gpui scene does.

use crate::{
    background::Background,
    geom::{Bounds, ContentMask, Corners, Edges, Point, Rgba},
    atlas::AtlasTile,
};

/// Painter's order of a primitive. Lower values are drawn first. Same meaning as gpui `DrawOrder`.
pub type DrawOrder = u32;

/// Style of a quad border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderStyle {
    #[default]
    Solid,
    Dashed,
}

/// A rounded rectangle with a fill and an optional border.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub order: DrawOrder,
    pub border_style: BorderStyle,
    pub bounds: Bounds,
    pub content_mask: ContentMask,
    pub background: Background,
    pub border_color: Rgba,
    pub corner_radii: Corners,
    pub border_widths: Edges,
}

/// A blurred shadow of a rounded rectangle. `inset` shadows are drawn inside `element_bounds`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shadow {
    pub order: DrawOrder,
    /// Gaussian sigma of the blur, in the same units as `bounds` (device pixels: the gpui value is
    /// `ScaledPixels`, already multiplied by the window scale factor). It is a sigma, not a radius: the
    /// GL shader (`lm-gl-renderer/src/shaders/shadow.glsl`) uses it directly as sigma (the Gaussian is
    /// `exp(-x^2 / (2 sigma^2)) / (sqrt(2 pi) sigma)`), and the drawn area grows by `3 * blur_sigma`
    /// on each side of `bounds` for drop shadows. gpui names the same value `blur_radius`.
    /// `0.0` draws a sharp shape.
    pub blur_sigma: f32,
    pub bounds: Bounds,
    pub corner_radii: Corners,
    pub content_mask: ContentMask,
    pub color: Rgba,
    pub element_bounds: Bounds,
    pub element_corner_radii: Corners,
    pub inset: bool,
}

/// A horizontal line, straight or wavy.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Underline {
    pub order: DrawOrder,
    pub bounds: Bounds,
    pub content_mask: ContentMask,
    pub color: Rgba,
    pub thickness: f32,
    pub wavy: bool,
}

/// One vertex of a path: position in the scene plus the Loop-Blinn texture coordinate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathVertex {
    pub xy_position: Point,
    pub st_position: Point,
    pub content_mask: ContentMask,
}

/// A filled path (triangles with Loop-Blinn coordinates) with one fill.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub order: DrawOrder,
    pub bounds: Bounds,
    pub content_mask: ContentMask,
    pub vertices: Vec<PathVertex>,
    pub color: Background,
}

/// 2x2 linear part and translation of a sprite, applied before the sprite is placed in `bounds`.
///
/// Same layout as gpui `TransformationMatrix` (`vendor/gpui-pre/src/scene.rs`): `rotation_scale` is
/// row-major, `[[a, b], [c, d]]`, and a point maps to `(a*x + b*y + tx, c*x + d*y + ty)`. The shader
/// (`common.glsl`, `apply_transform`) uses the same formula. `Default` is the identity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformationMatrix {
    /// Row-major: [[a, b], [c, d]].
    pub rotation_scale: [[f32; 2]; 2],
    /// `[tx, ty]`, added after the linear part.
    pub translation: [f32; 2],
}

impl TransformationMatrix {
    /// Maps a point with the formula above (`apply` in gpui).
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let [[a, b], [c, d]] = self.rotation_scale;
        (a * x + b * y + self.translation[0], c * x + d * y + self.translation[1])
    }
}

impl Default for TransformationMatrix {
    fn default() -> Self {
        Self { rotation_scale: [[1.0, 0.0], [0.0, 1.0]], translation: [0.0, 0.0] }
    }
}

/// A glyph or icon from a monochrome atlas texture. The colour multiplies the coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MonoSprite {
    pub order: DrawOrder,
    pub tile: AtlasTile,
    pub bounds: Bounds,
    pub content_mask: ContentMask,
    pub color: Rgba,
    pub transformation: TransformationMatrix,
}

/// An image from a polychrome atlas texture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PolySprite {
    pub order: DrawOrder,
    pub tile: AtlasTile,
    pub grayscale: bool,
    pub opacity: f32,
    pub bounds: Bounds,
    pub content_mask: ContentMask,
    pub corner_radii: Corners,
    /// Applied to the corners of `bounds` (device pixels), like `MonoSprite`. Identity by default.
    /// A transformed sprite is drawn without its rounded-corner mask (`corner_radii` is ignored).
    pub transformation: TransformationMatrix,
}

#[cfg(test)]
mod poly_transform_tests {
    use super::*;

    fn corners_of(s: &PolySprite) -> [(f32, f32); 4] {
        let b = s.bounds;
        let (x0, y0, x1, y1) = (b.origin.x, b.origin.y, b.origin.x + b.size.width, b.origin.y + b.size.height);
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| s.transformation.apply(x, y))
    }

    #[test]
    fn a_poly_sprite_defaults_to_the_identity() {
        let s = PolySprite { bounds: Bounds::new(3.0, 3.0, 2.0, 2.0), ..Default::default() };
        assert_eq!(s.transformation, TransformationMatrix::default());
        assert_eq!(corners_of(&s), [(3.0, 3.0), (5.0, 3.0), (3.0, 5.0), (5.0, 5.0)]);
    }

    #[test]
    fn a_2x2_tile_turned_90_degrees_about_its_centre_swaps_its_corners() {
        // Centre (4, 4): R = [[0, -1], [1, 0]]; t = c - R c = (4 + 4, 4 - 4) = (8, 0).
        let s = PolySprite {
            bounds: Bounds::new(3.0, 3.0, 2.0, 2.0),
            transformation: TransformationMatrix { rotation_scale: [[0.0, -1.0], [1.0, 0.0]], translation: [8.0, 0.0] },
            ..Default::default()
        };
        // top-left -> top-right, top-right -> bottom-right, bottom-left -> top-left, bottom-right -> bottom-left.
        assert_eq!(corners_of(&s), [(5.0, 3.0), (5.0, 5.0), (3.0, 3.0), (3.0, 5.0)]);
    }

    #[test]
    fn a_translation_moves_every_corner_by_the_same_amount() {
        let s = PolySprite {
            bounds: Bounds::new(3.0, 3.0, 2.0, 2.0),
            transformation: TransformationMatrix { rotation_scale: [[1.0, 0.0], [0.0, 1.0]], translation: [6.0, -1.0] },
            ..Default::default()
        };
        assert_eq!(corners_of(&s), [(9.0, 2.0), (11.0, 2.0), (9.0, 4.0), (11.0, 4.0)]);
    }
}
