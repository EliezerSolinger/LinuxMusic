//! Plain-Rust primitives of the LinuxMusic GL renderer: quads, shadows, underlines, paths, sprites,
//! the ordered `Scene` with its batch rule, and the `Atlas` contract. No gpui, no GL, no EGL.
//!
//! The renderer that draws these lives in `vendor/lm-gl-renderer` (today, through gpui types). The
//! mapping from each gpui type to the type here is in `docs/progresso-nucleo-gl-independente-f1.md`.
//! Nothing in the app or in the renderer uses this crate yet (phase F1 of `docs/plano-nucleo-gl-independente.md`).

#![forbid(unsafe_code)]

pub mod atlas;
pub mod background;
pub mod gamma;
pub mod geom;
pub mod primitives;
pub mod scene;

pub use atlas::{Atlas, AtlasError, AtlasKey, AtlasTextureId, AtlasTile, FloatKey, TextureKind, TileId, TileRect};
pub use gamma::gamma_correction_ratios;
pub use background::{Background, ColorStop};
pub use geom::{Bounds, ContentMask, Corners, Edges, Point, Rgba, Size};
pub use primitives::{
    BorderStyle, DrawOrder, MonoSprite, Path, PathVertex, PolySprite, Quad, Shadow, TransformationMatrix, Underline,
};
pub use scene::{Batch, Scene};

#[cfg(test)]
mod tests {
    use super::*;

    // Sizes of the plain types (f32 fields, no padding): these hold for any build.
    #[test]
    fn geometry_sizes_are_plain_f32_sums() {
        assert_eq!(std::mem::size_of::<Point>(), 8);
        assert_eq!(std::mem::size_of::<Size>(), 8);
        assert_eq!(std::mem::size_of::<Bounds>(), 16);
        assert_eq!(std::mem::size_of::<Corners>(), 16);
        assert_eq!(std::mem::size_of::<Edges>(), 16);
        assert_eq!(std::mem::size_of::<Rgba>(), 16);
        assert_eq!(std::mem::size_of::<ContentMask>(), 16);
    }

    #[test]
    fn bounds_intersection_and_emptiness() {
        let a = Bounds::new(0.0, 0.0, 10.0, 10.0);
        let b = Bounds::new(5.0, 5.0, 10.0, 10.0);
        let i = a.intersect(&b);
        assert_eq!(i, Bounds::new(5.0, 5.0, 5.0, 5.0));
        assert!(!i.is_empty());
        let far = Bounds::new(20.0, 20.0, 1.0, 1.0);
        assert!(a.intersect(&far).is_empty());
        assert!(Bounds::new(0.0, 0.0, 0.0, 5.0).is_empty());
        assert!(Bounds::new(0.0, 0.0, 5.0, -1.0).is_empty());
    }

    #[test]
    fn premultiplied_scales_channels_and_keeps_alpha() {
        let c = Rgba::new(1.0, 0.5, 0.0, 0.5).premultiplied();
        assert_eq!(c, Rgba::new(0.5, 0.25, 0.0, 0.5));
        assert_eq!(Rgba::TRANSPARENT.premultiplied(), Rgba::TRANSPARENT);
    }

    #[test]
    fn corners_and_edges_all_fill_every_side() {
        assert_eq!(Corners::all(3.0).bottom_left, 3.0);
        assert_eq!(Edges::all(1.5).left, 1.5);
    }

    #[test]
    fn texture_kind_bytes_per_pixel() {
        assert_eq!(TextureKind::Monochrome.bytes_per_pixel(), 1);
        assert_eq!(TextureKind::Polychrome.bytes_per_pixel(), 4);
    }

    #[test]
    fn transformation_matrix_is_row_major_with_translation_last() {
        let m = TransformationMatrix { rotation_scale: [[2.0, 3.0], [4.0, 5.0]], translation: [10.0, 20.0] };
        assert_eq!(m.apply(1.0, 1.0), (15.0, 29.0));
        assert_eq!(TransformationMatrix::default().apply(7.0, -2.0), (7.0, -2.0));
    }
}
