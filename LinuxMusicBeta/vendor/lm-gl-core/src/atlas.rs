//! Texture atlas: what the renderer needs from a sprite store, without any framework type.
//!
//! The core only fixes the contract (`Atlas`) and the keys. Allocation (etagere in `lm-gl-renderer` today)
//! and the GL textures move to the backend in F3; the core ships a test double only, so it stays free of
//! dependencies. Keys mirror the gpui ones: `RenderGlyphParams`, `RenderImageParams` and `RenderSvgParams`
//! (see `vendor/gpui-pre/src/text_system.rs`, `assets.rs`, `svg_renderer.rs`, and `AtlasKey` in `platform.rs`).

use std::fmt;

/// Kind of atlas texture: one channel (coverage, for glyphs) or four (colour, for images).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureKind {
    #[default]
    Monochrome,
    Polychrome,
}

impl TextureKind {
    /// Bytes per pixel that `Atlas::upload` expects.
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            TextureKind::Monochrome => 1,
            TextureKind::Polychrome => 4,
        }
    }
}

/// Identity of an atlas texture. `index` is unique among the textures of the same kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AtlasTextureId {
    pub index: u32,
    pub kind: TextureKind,
}

/// Identity of a tile inside its texture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TileId(pub u32);

/// Integer rectangle inside an atlas texture, in texels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A placed tile: texture, id, padding and the texel rectangle it occupies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtlasTile {
    pub texture_id: AtlasTextureId,
    pub tile_id: TileId,
    pub padding: u32,
    pub bounds: TileRect,
}

/// An `f32` that can be a hash key. Stores the bit pattern, with `-0.0` folded into `0.0`, so two keys
/// are equal exactly when the gpui key (which compares `f32` bits in its `Hash`) would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FloatKey(u32);

impl FloatKey {
    pub fn new(value: f32) -> Self {
        Self(if value == 0.0 { 0 } else { value.to_bits() })
    }

    pub fn value(self) -> f32 {
        f32::from_bits(self.0)
    }
}

/// Key of an atlas entry. Two keys are the same entry when every field is equal; the producer fills them
/// from the same parameters the gpui side uses (mapping in `docs/progresso-nucleo-gl-independente-f2.md`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AtlasKey {
    /// A glyph, as `RenderGlyphParams`. Monochrome, polychrome (emoji) or subpixel (see `texture_kind`).
    Glyph {
        /// `FontId.0`.
        font_id: u32,
        /// `GlyphId.0`.
        glyph_id: u32,
        /// `font_size` in pixels.
        font_size: FloatKey,
        /// `subpixel_variant`: the subpixel offset of the glyph origin, as `Point<u8>`.
        subpixel_variant: [u8; 2],
        /// `scale_factor` of the window (device pixels per logical pixel).
        scale_factor: FloatKey,
        is_emoji: bool,
        subpixel_rendering: bool,
        /// `dilation`: outline dilation in texels.
        dilation: u8,
    },
    /// A decoded raster image frame, as `RenderImageParams`. Polychrome.
    Image {
        /// `ImageId.0` (`usize` in gpui; widened to `u64`).
        image_id: u64,
        /// `frame_index` (`usize` in gpui; widened to `u64`).
        frame_index: u64,
    },
    /// A rasterised SVG, as `RenderSvgParams`. Monochrome (coverage).
    Svg {
        /// `path` (`SharedString` in gpui; owned here).
        path: String,
        /// `size` in device pixels (`Size<DevicePixels>`, `i32` in gpui; a negative size is not valid).
        width: u32,
        height: u32,
    },
}

impl AtlasKey {
    /// Texture kind the entry is stored in, as gpui `AtlasKey::texture_kind`.
    /// `None` for subpixel glyphs: the core has no subpixel texture kind yet (F1 decision), so the
    /// backend keeps that path for now.
    pub fn texture_kind(&self) -> Option<TextureKind> {
        match self {
            AtlasKey::Glyph { is_emoji: true, .. } => Some(TextureKind::Polychrome),
            AtlasKey::Glyph { subpixel_rendering: true, .. } => None,
            AtlasKey::Glyph { .. } => Some(TextureKind::Monochrome),
            AtlasKey::Image { .. } => Some(TextureKind::Polychrome),
            AtlasKey::Svg { .. } => Some(TextureKind::Monochrome),
        }
    }
}

/// Failures of the atlas contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtlasError {
    /// A tile with a zero width or height.
    Empty,
    /// The tile is larger than the largest texture side the atlas allows.
    TooLarge { width: u32, height: u32 },
    /// No free space left (the caller may evict and retry).
    Full,
    /// `upload` got a tile that the atlas does not know.
    UnknownTile,
    /// `upload` got a pixel buffer of the wrong length.
    SizeMismatch { expected: usize, got: usize },
}

impl fmt::Display for AtlasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AtlasError::Empty => write!(f, "tile has no pixels"),
            AtlasError::TooLarge { width, height } => write!(f, "tile {width}x{height} does not fit an atlas texture"),
            AtlasError::Full => write!(f, "atlas is full"),
            AtlasError::UnknownTile => write!(f, "tile is not in this atlas"),
            AtlasError::SizeMismatch { expected, got } => {
                write!(f, "pixel buffer has {got} bytes, expected {expected}")
            }
        }
    }
}

impl std::error::Error for AtlasError {}

/// A sprite store keyed by `AtlasKey`.
///
/// Contract: `allocate` is get-or-insert (the same key gives the same tile until it is removed); `upload`
/// takes `width * height * kind.bytes_per_pixel()` bytes, row-major; `remove` frees the tile, and an
/// unknown key does nothing. The backend decides the texture size and layout; callers only see tiles.
pub trait Atlas {
    /// Returns the tile for `key`, allocating a `width` x `height` tile of `kind` if the key is new.
    /// Calling it again with the same key returns the same tile.
    fn allocate(&mut self, key: &AtlasKey, width: u32, height: u32, kind: TextureKind) -> Result<AtlasTile, AtlasError>;

    /// Copies `pixels` (row-major, `bytes_per_pixel` per texel) into the tile.
    fn upload(&mut self, tile: &AtlasTile, pixels: &[u8]) -> Result<(), AtlasError>;

    /// The tile of `key`, if it is allocated.
    fn get(&self, key: &AtlasKey) -> Option<AtlasTile>;

    /// Frees the tile of `key`. Does nothing when the key is unknown.
    fn remove(&mut self, key: &AtlasKey);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Test double of an allocator: one texture, a largest side, and a texel budget (`Full` when the
    /// tiles would exceed it). It stands in for the etagere allocator that the backend will provide.
    struct FakeAtlas {
        max_side: u32,
        budget_texels: u64,
        used_texels: u64,
        tiles: HashMap<AtlasKey, AtlasTile>,
        pixels: HashMap<TileId, Vec<u8>>,
        next_id: u32,
    }

    impl FakeAtlas {
        fn new(max_side: u32, budget_texels: u64) -> Self {
            Self { max_side, budget_texels, used_texels: 0, tiles: HashMap::new(), pixels: HashMap::new(), next_id: 0 }
        }
    }

    impl Atlas for FakeAtlas {
        fn allocate(&mut self, key: &AtlasKey, width: u32, height: u32, kind: TextureKind) -> Result<AtlasTile, AtlasError> {
            if let Some(tile) = self.tiles.get(key) {
                return Ok(*tile);
            }
            if width == 0 || height == 0 {
                return Err(AtlasError::Empty);
            }
            if width > self.max_side || height > self.max_side {
                return Err(AtlasError::TooLarge { width, height });
            }
            let area = u64::from(width) * u64::from(height);
            if self.used_texels + area > self.budget_texels {
                return Err(AtlasError::Full);
            }
            self.used_texels += area;
            self.next_id += 1;
            let tile = AtlasTile {
                texture_id: AtlasTextureId { index: 0, kind },
                tile_id: TileId(self.next_id),
                padding: 0,
                bounds: TileRect { x: 0, y: 0, width: width as i32, height: height as i32 },
            };
            self.tiles.insert(key.clone(), tile);
            Ok(tile)
        }

        fn upload(&mut self, tile: &AtlasTile, pixels: &[u8]) -> Result<(), AtlasError> {
            if !self.tiles.values().any(|t| t.tile_id == tile.tile_id) {
                return Err(AtlasError::UnknownTile);
            }
            let expected = (tile.bounds.width as usize) * (tile.bounds.height as usize) * tile.texture_id.kind.bytes_per_pixel();
            if pixels.len() != expected {
                return Err(AtlasError::SizeMismatch { expected, got: pixels.len() });
            }
            self.pixels.insert(tile.tile_id, pixels.to_vec());
            Ok(())
        }

        fn get(&self, key: &AtlasKey) -> Option<AtlasTile> {
            self.tiles.get(key).copied()
        }

        fn remove(&mut self, key: &AtlasKey) {
            if let Some(tile) = self.tiles.remove(key) {
                self.pixels.remove(&tile.tile_id);
                self.used_texels -= (tile.bounds.width as u64) * (tile.bounds.height as u64);
            }
        }
    }

    fn glyph(glyph_id: u32) -> AtlasKey {
        AtlasKey::Glyph {
            font_id: 1,
            glyph_id,
            font_size: FloatKey::new(14.0),
            subpixel_variant: [0, 0],
            scale_factor: FloatKey::new(1.0),
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        }
    }

    fn image(image_id: u64, frame_index: u64) -> AtlasKey {
        AtlasKey::Image { image_id, frame_index }
    }

    fn svg(path: &str, width: u32, height: u32) -> AtlasKey {
        AtlasKey::Svg { path: path.to_string(), width, height }
    }

    fn set_of<T: std::hash::Hash + Eq>(items: &[T]) -> std::collections::HashSet<&T> {
        items.iter().collect()
    }

    // ---- key equality ----

    #[test]
    fn same_params_make_the_same_key() {
        assert_eq!(glyph(7), glyph(7));
        assert_eq!(image(3, 0), image(3, 0));
        assert_eq!(svg("icons/play.svg", 16, 16), svg("icons/play.svg", 16, 16));
        // Equal keys hash equally, so a HashMap lookup finds the entry.
        let keys = [glyph(7), image(3, 0), svg("a.svg", 8, 8)];
        let again = [glyph(7), image(3, 0), svg("a.svg", 8, 8)];
        assert_eq!(set_of(&keys).len(), 3);
        assert!(again.iter().all(|k| set_of(&keys).contains(k)));
    }

    #[test]
    fn each_glyph_field_changes_the_key() {
        let base = glyph(7);
        let AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant, scale_factor, is_emoji, subpixel_rendering, dilation } =
            base.clone()
        else {
            panic!("glyph key expected")
        };
        let variants = [
            AtlasKey::Glyph { font_id: font_id + 1, glyph_id, font_size, subpixel_variant, scale_factor, is_emoji, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id: glyph_id + 1, font_size, subpixel_variant, scale_factor, is_emoji, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size: FloatKey::new(15.0), subpixel_variant, scale_factor, is_emoji, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant: [1, 0], scale_factor, is_emoji, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant: [0, 1], scale_factor, is_emoji, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant, scale_factor: FloatKey::new(2.0), is_emoji, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant, scale_factor, is_emoji: true, subpixel_rendering, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant, scale_factor, is_emoji, subpixel_rendering: true, dilation },
            AtlasKey::Glyph { font_id, glyph_id, font_size, subpixel_variant, scale_factor, is_emoji, subpixel_rendering, dilation: 1 },
        ];
        for v in &variants {
            assert_ne!(v, &base, "a changed field must give a different key: {v:?}");
        }
        assert_eq!(set_of(&variants).len(), variants.len());
    }

    #[test]
    fn image_and_svg_fields_change_the_key() {
        assert_ne!(image(3, 0), image(4, 0));
        assert_ne!(image(3, 0), image(3, 1));
        assert_ne!(svg("a.svg", 16, 16), svg("b.svg", 16, 16));
        assert_ne!(svg("a.svg", 16, 16), svg("a.svg", 32, 16));
        assert_ne!(svg("a.svg", 16, 16), svg("a.svg", 16, 32));
        // The same numbers in different variants are different keys.
        assert_ne!(image(16, 16), svg("16", 16, 16));
    }

    #[test]
    fn float_key_folds_negative_zero_and_keeps_other_values() {
        assert_eq!(FloatKey::new(-0.0), FloatKey::new(0.0));
        assert_eq!(FloatKey::new(1.5).value(), 1.5);
        assert_ne!(FloatKey::new(1.0), FloatKey::new(1.0000001));
    }

    #[test]
    fn texture_kind_follows_gpui_rules() {
        let glyph_with = |is_emoji: bool, subpixel_rendering: bool| AtlasKey::Glyph {
            font_id: 1,
            glyph_id: 1,
            font_size: FloatKey::new(14.0),
            subpixel_variant: [0, 0],
            scale_factor: FloatKey::new(1.0),
            is_emoji,
            subpixel_rendering,
            dilation: 0,
        };
        assert_eq!(glyph_with(false, false).texture_kind(), Some(TextureKind::Monochrome));
        assert_eq!(glyph_with(true, false).texture_kind(), Some(TextureKind::Polychrome));
        assert_eq!(glyph_with(false, true).texture_kind(), None);
        assert_eq!(image(1, 0).texture_kind(), Some(TextureKind::Polychrome));
        assert_eq!(svg("a.svg", 4, 4).texture_kind(), Some(TextureKind::Monochrome));
    }

    // ---- allocator contract (test double) ----

    #[test]
    fn allocate_same_key_returns_same_tile() {
        let mut a = FakeAtlas::new(256, 1 << 20);
        let t1 = a.allocate(&glyph(7), 8, 8, TextureKind::Monochrome).unwrap();
        let t2 = a.allocate(&glyph(7), 8, 8, TextureKind::Monochrome).unwrap();
        assert_eq!(t1, t2);
        assert_eq!(a.get(&glyph(7)), Some(t1));
        assert_eq!(a.get(&glyph(8)), None);
    }

    #[test]
    fn allocate_distinct_keys_get_distinct_tiles() {
        let mut a = FakeAtlas::new(256, 1 << 20);
        let g = a.allocate(&glyph(1), 4, 4, TextureKind::Monochrome).unwrap();
        let i = a.allocate(&image(1, 0), 4, 4, TextureKind::Polychrome).unwrap();
        assert_ne!(g.tile_id, i.tile_id);
        assert_eq!(i.texture_id.kind, TextureKind::Polychrome);
    }

    #[test]
    fn allocate_rejects_empty_and_oversized_tiles() {
        let mut a = FakeAtlas::new(256, 1 << 20);
        assert_eq!(a.allocate(&glyph(1), 0, 4, TextureKind::Monochrome), Err(AtlasError::Empty));
        assert_eq!(a.allocate(&glyph(1), 4, 0, TextureKind::Monochrome), Err(AtlasError::Empty));
        assert_eq!(
            a.allocate(&glyph(2), 257, 4, TextureKind::Monochrome),
            Err(AtlasError::TooLarge { width: 257, height: 4 })
        );
        assert_eq!(
            a.allocate(&glyph(2), 4, 257, TextureKind::Monochrome),
            Err(AtlasError::TooLarge { width: 4, height: 257 })
        );
        // The largest allowed side is accepted.
        assert!(a.allocate(&glyph(3), 256, 256, TextureKind::Monochrome).is_ok());
        assert_eq!(a.get(&glyph(2)), None, "a rejected key is not stored");
    }

    #[test]
    fn allocate_reports_full_and_remove_gives_the_space_back() {
        let mut a = FakeAtlas::new(256, 64); // room for four 4x4 tiles
        for g in 0..4 {
            a.allocate(&glyph(g), 4, 4, TextureKind::Monochrome).unwrap();
        }
        assert_eq!(a.allocate(&glyph(9), 4, 4, TextureKind::Monochrome), Err(AtlasError::Full));
        a.remove(&glyph(0));
        assert!(a.allocate(&glyph(9), 4, 4, TextureKind::Monochrome).is_ok());
    }

    #[test]
    fn upload_checks_the_tile_and_the_byte_count() {
        let mut a = FakeAtlas::new(256, 1 << 20);
        let mono = a.allocate(&glyph(1), 2, 2, TextureKind::Monochrome).unwrap();
        let poly = a.allocate(&image(1, 0), 2, 2, TextureKind::Polychrome).unwrap();
        assert_eq!(a.upload(&mono, &[0u8; 4]), Ok(()));
        assert_eq!(a.upload(&mono, &[0u8; 3]), Err(AtlasError::SizeMismatch { expected: 4, got: 3 }));
        assert_eq!(a.upload(&poly, &[0u8; 4]), Err(AtlasError::SizeMismatch { expected: 16, got: 4 }));
        assert_eq!(a.upload(&poly, &[0u8; 16]), Ok(()));
        let stranger = AtlasTile { tile_id: TileId(999), ..mono };
        assert_eq!(a.upload(&stranger, &[0u8; 4]), Err(AtlasError::UnknownTile));
    }

    #[test]
    fn remove_forgets_the_tile_and_unknown_keys_do_nothing() {
        let mut a = FakeAtlas::new(256, 1 << 20);
        let t = a.allocate(&glyph(3), 1, 1, TextureKind::Monochrome).unwrap();
        a.upload(&t, &[255]).unwrap();
        a.remove(&glyph(3));
        assert_eq!(a.get(&glyph(3)), None);
        assert_eq!(a.upload(&t, &[255]), Err(AtlasError::UnknownTile));
        a.remove(&glyph(3));
        a.remove(&glyph(404));
        assert_eq!(a.used_texels, 0);
    }

    #[test]
    fn atlas_error_has_readable_text() {
        let text = AtlasError::SizeMismatch { expected: 16, got: 4 }.to_string();
        assert!(text.contains("16"));
        assert!(AtlasError::TooLarge { width: 300, height: 1 }.to_string().contains("300"));
    }
}
