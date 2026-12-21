//! Sprite atlas for `lm_gl_core::Atlas`: etagere rectangles, one list of textures per kind, and the GL
//! textures behind them.
//!
//! The allocation side (`allocate`, `upload`, `get`, `remove`) needs no GL and is tested without a
//! context. GL objects are touched only in `flush`, which the renderer calls on its own thread before a
//! frame: pending pixel data is copied there (as in `lm-gl-renderer/src/atlas.rs`).
//!
//! Texture formats are the gpui ones: monochrome tiles are one byte per texel (R8, sampled as `.r`);
//! polychrome tiles are four bytes per texel in BGRA order, uploaded as `GL_BGRA`. The same bytes
//! therefore give the same picture in both renderers.

use std::collections::HashMap;

use etagere::{AllocId, BucketedAtlasAllocator, size2};
use glow::HasContext;
use lm_gl_core::{Atlas, AtlasError, AtlasKey, AtlasTextureId, AtlasTile, TextureKind, TileId, TileRect};

/// Default side of a new texture, clamped to the GL maximum (as gpui's `push_texture`).
const DEFAULT_SIDE: u32 = 1024;

struct Texture {
    id: AtlasTextureId,
    /// Generation of this texture slot: pending uploads of a dead texture are dropped by comparing it.
    generation: u64,
    width: u32,
    height: u32,
    allocator: BucketedAtlasAllocator,
    /// Created by `flush`; `None` until then.
    gl: Option<glow::Texture>,
    live_tiles: u32,
}

struct PendingUpload {
    texture: AtlasTextureId,
    generation: u64,
    tile: TileRect,
    data: Vec<u8>,
}

struct Entry {
    tile: AtlasTile,
    alloc: AllocId,
}

/// The atlas of the GL backend. Implements `lm_gl_core::Atlas`.
pub struct GlAtlas {
    max_texture_size: u32,
    mono: Vec<Option<Texture>>,
    poly: Vec<Option<Texture>>,
    entries: HashMap<AtlasKey, Entry>,
    /// (texture, tile id) -> key, to find the entry of an `upload` call.
    by_tile: HashMap<(AtlasTextureId, TileId), AtlasKey>,
    pending: Vec<PendingUpload>,
    pending_deletes: Vec<glow::Texture>,
    next_generation: u64,
    /// Counter of the synthetic keys of anonymous tiles (`insert_anonymous`).
    next_anonymous: u64,
    /// Bumped on every change of the atlas content.
    version: u64,
}

impl GlAtlas {
    pub fn new(max_texture_size: u32) -> Self {
        Self {
            max_texture_size: max_texture_size.max(1),
            mono: Vec::new(),
            poly: Vec::new(),
            entries: HashMap::new(),
            by_tile: HashMap::new(),
            pending: Vec::new(),
            pending_deletes: Vec::new(),
            next_generation: 0,
            next_anonymous: 0,
            version: 0,
        }
    }

    /// Allocates a tile that has no caller-side key and copies `pixels` into it. For front ends that keep
    /// their own key table (the gpui adapter): they hand the tile back to `remove_tile` when done.
    /// The atlas stores it under a private key that no caller can build.
    pub fn insert_anonymous(&mut self, kind: TextureKind, width: u32, height: u32, pixels: &[u8]) -> Result<AtlasTile, AtlasError> {
        self.next_anonymous += 1;
        let n = self.next_anonymous;
        let key = match kind {
            TextureKind::Monochrome => AtlasKey::Svg { path: format!("\0anonymous-{n}"), width, height },
            TextureKind::Polychrome => AtlasKey::Image { image_id: u64::MAX - n, frame_index: u64::MAX },
        };
        let tile = self.allocate(&key, width, height, kind)?;
        if let Err(e) = self.upload(&tile, pixels) {
            self.remove(&key);
            return Err(e);
        }
        Ok(tile)
    }

    /// Frees a tile made by `insert_anonymous` (or any tile: it is found by its texture and tile id).
    pub fn remove_tile(&mut self, tile: &AtlasTile) {
        if let Some(key) = self.by_tile.get(&(tile.texture_id, tile.tile_id)).cloned() {
            self.remove(&key);
        }
    }

    /// Changes every time the content of the atlas changes.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Number of live tiles (allocated and not removed).
    pub fn tile_count(&self) -> usize {
        self.entries.len()
    }

    fn list(&self, kind: TextureKind) -> &Vec<Option<Texture>> {
        match kind {
            TextureKind::Monochrome => &self.mono,
            TextureKind::Polychrome => &self.poly,
        }
    }

    fn list_mut(&mut self, kind: TextureKind) -> &mut Vec<Option<Texture>> {
        match kind {
            TextureKind::Monochrome => &mut self.mono,
            TextureKind::Polychrome => &mut self.poly,
        }
    }

    fn texture_mut(&mut self, id: AtlasTextureId) -> Option<&mut Texture> {
        self.list_mut(id.kind).get_mut(id.index as usize).and_then(|t| t.as_mut())
    }

    /// GL texture and its size in texels, once `flush` has created it.
    pub fn gl_texture(&self, id: AtlasTextureId) -> Option<(glow::Texture, (u32, u32))> {
        let t = self.list(id.kind).get(id.index as usize)?.as_ref()?;
        Some((t.gl?, (t.width, t.height)))
    }

    /// Opens a texture of at least `width` x `height` (never smaller than the default, never larger
    /// than the GL maximum) and returns its index in the list of `kind`.
    fn push_texture(&mut self, width: u32, height: u32, kind: TextureKind) -> u32 {
        let max = self.max_texture_size;
        let side = |v: u32| v.min(max).max(DEFAULT_SIDE.min(max));
        let (w, h) = (side(width), side(height));
        let generation = self.next_generation;
        self.next_generation += 1;
        let list = self.list_mut(kind);
        let index = list.iter().position(|t| t.is_none()).unwrap_or(list.len());
        let id = AtlasTextureId { index: index as u32, kind };
        let texture = Texture {
            id,
            generation,
            width: w,
            height: h,
            allocator: BucketedAtlasAllocator::new(size2(w as i32, h as i32)),
            gl: None,
            live_tiles: 0,
        };
        if index == list.len() {
            list.push(Some(texture));
        } else {
            list[index] = Some(texture);
        }
        index as u32
    }

    /// Creates the GL textures that do not exist yet, deletes the released ones and copies the pending
    /// pixels into them.
    ///
    /// # Safety
    /// The GL context of `gl` must be current on this thread.
    pub unsafe fn flush(&mut self, gl: &glow::Context) {
        // SAFETY: forwarded from the caller (context is current).
        unsafe {
            for t in self.pending_deletes.drain(..) {
                gl.delete_texture(t);
            }
            for kind in [TextureKind::Monochrome, TextureKind::Polychrome] {
                for slot in self.list_mut(kind).iter_mut().flatten() {
                    if slot.gl.is_some() {
                        continue;
                    }
                    let tex = match gl.create_texture() {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("LM-GL-CORE: cannot create atlas texture: {e}");
                            continue;
                        }
                    };
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                    let (internal, format) = match kind {
                        TextureKind::Monochrome => (glow::R8, glow::RED),
                        TextureKind::Polychrome => (glow::RGBA8, glow::BGRA),
                    };
                    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        internal as i32,
                        slot.width as i32,
                        slot.height as i32,
                        0,
                        format,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    slot.gl = Some(tex);
                }
            }
            let pending = std::mem::take(&mut self.pending);
            for up in pending {
                let Some(slot) = self.list(up.texture.kind).get(up.texture.index as usize).and_then(|t| t.as_ref()) else {
                    continue;
                };
                if slot.generation != up.generation {
                    continue;
                }
                let Some(tex) = slot.gl else { continue };
                let format = match up.texture.kind {
                    TextureKind::Monochrome => glow::RED,
                    TextureKind::Polychrome => glow::BGRA,
                };
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    up.tile.x,
                    up.tile.y,
                    up.tile.width,
                    up.tile.height,
                    format,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&up.data)),
                );
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    /// Drops every texture and pending upload (after a context loss). Tiles are forgotten too.
    pub fn clear(&mut self) {
        self.mono.clear();
        self.poly.clear();
        self.entries.clear();
        self.by_tile.clear();
        self.pending.clear();
        self.pending_deletes.clear();
        self.version += 1;
    }
}

fn bytes_per_pixel(kind: TextureKind) -> usize {
    kind.bytes_per_pixel()
}

impl Atlas for GlAtlas {
    fn allocate(&mut self, key: &AtlasKey, width: u32, height: u32, kind: TextureKind) -> Result<AtlasTile, AtlasError> {
        if let Some(entry) = self.entries.get(key) {
            return Ok(entry.tile);
        }
        // Subpixel glyphs have no texture kind in F3 (see `AtlasKey::texture_kind`); the adapter must
        // not send them. Failing loudly here is better than a silent wrong texture.
        let key_kind = key.texture_kind().expect("LM-GL-CORE: subpixel glyph keys are not supported by the GL backend yet (F3)");
        assert_eq!(key_kind, kind, "LM-GL-CORE: key kind and requested kind differ");
        if width == 0 || height == 0 {
            return Err(AtlasError::Empty);
        }
        if width > self.max_texture_size || height > self.max_texture_size {
            return Err(AtlasError::TooLarge { width, height });
        }
        let size = size2(width as i32, height as i32);
        let mut found = None;
        for texture in self.list_mut(kind).iter_mut().rev().flatten() {
            if let Some(a) = texture.allocator.allocate(size) {
                texture.live_tiles += 1;
                found = Some((texture.id, a));
                break;
            }
        }
        let (texture_id, allocation) = match found {
            Some(f) => f,
            None => {
                let index = self.push_texture(width, height, kind);
                let id = AtlasTextureId { index, kind };
                let texture = self.texture_mut(id).expect("just pushed");
                match texture.allocator.allocate(size) {
                    Some(a) => {
                        texture.live_tiles += 1;
                        (id, a)
                    }
                    None => {
                        // Cannot fit even in an empty texture: undo the push.
                        self.list_mut(kind)[index as usize] = None;
                        return Err(AtlasError::Full);
                    }
                }
            }
        };
        let tile = AtlasTile {
            texture_id,
            tile_id: TileId(allocation.id.serialize()),
            padding: 0,
            bounds: TileRect {
                x: allocation.rectangle.min.x,
                y: allocation.rectangle.min.y,
                width: width as i32,
                height: height as i32,
            },
        };
        self.by_tile.insert((texture_id, tile.tile_id), key.clone());
        self.entries.insert(key.clone(), Entry { tile, alloc: allocation.id });
        self.version += 1;
        Ok(tile)
    }

    fn upload(&mut self, tile: &AtlasTile, pixels: &[u8]) -> Result<(), AtlasError> {
        let key = self.by_tile.get(&(tile.texture_id, tile.tile_id)).cloned().ok_or(AtlasError::UnknownTile)?;
        let entry = self.entries.get(&key).ok_or(AtlasError::UnknownTile)?;
        let stored = entry.tile;
        let expected = stored.bounds.width as usize * stored.bounds.height as usize * bytes_per_pixel(stored.texture_id.kind);
        if pixels.len() != expected {
            return Err(AtlasError::SizeMismatch { expected, got: pixels.len() });
        }
        let generation = self
            .list(stored.texture_id.kind)
            .get(stored.texture_id.index as usize)
            .and_then(|t| t.as_ref())
            .map(|t| t.generation)
            .ok_or(AtlasError::UnknownTile)?;
        self.pending.push(PendingUpload { texture: stored.texture_id, generation, tile: stored.bounds, data: pixels.to_vec() });
        self.version += 1;
        Ok(())
    }

    fn get(&self, key: &AtlasKey) -> Option<AtlasTile> {
        self.entries.get(key).map(|e| e.tile)
    }

    fn remove(&mut self, key: &AtlasKey) {
        let Some(entry) = self.entries.remove(key) else { return };
        let tile = entry.tile;
        self.by_tile.remove(&(tile.texture_id, tile.tile_id));
        let id = tile.texture_id;
        let Some(texture) = self.texture_mut(id) else { return };
        texture.allocator.deallocate(entry.alloc);
        texture.live_tiles = texture.live_tiles.saturating_sub(1);
        if texture.live_tiles == 0 {
            let generation = texture.generation;
            let gl = texture.gl;
            self.list_mut(id.kind)[id.index as usize] = None;
            self.pending.retain(|u| !(u.texture == id && u.generation == generation));
            if let Some(t) = gl {
                self.pending_deletes.push(t);
            }
        }
        self.version += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm_gl_core::FloatKey;

    fn glyph(id: u32) -> AtlasKey {
        AtlasKey::Glyph {
            font_id: 1,
            glyph_id: id,
            font_size: FloatKey::new(14.0),
            subpixel_variant: [0, 0],
            scale_factor: FloatKey::new(1.0),
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        }
    }

    fn image(id: u64) -> AtlasKey {
        AtlasKey::Image { image_id: id, frame_index: 0 }
    }

    #[test]
    fn same_key_gives_the_same_tile_until_removed() {
        let mut a = GlAtlas::new(256);
        let t1 = a.allocate(&glyph(1), 8, 8, TextureKind::Monochrome).unwrap();
        let t2 = a.allocate(&glyph(1), 8, 8, TextureKind::Monochrome).unwrap();
        assert_eq!(t1, t2);
        assert_eq!(a.get(&glyph(1)), Some(t1));
        assert_eq!(a.tile_count(), 1);
    }

    #[test]
    fn tiles_are_placed_without_overlap_and_use_the_default_texture_size() {
        let mut a = GlAtlas::new(4096);
        let mut seen: Vec<TileRect> = Vec::new();
        for i in 0..20 {
            let t = a.allocate(&glyph(i), 40, 30, TextureKind::Monochrome).unwrap();
            assert_eq!((t.bounds.width, t.bounds.height), (40, 30));
            for r in &seen {
                let overlap = t.bounds.x < r.x + r.width && r.x < t.bounds.x + t.bounds.width
                    && t.bounds.y < r.y + r.height && r.y < t.bounds.y + t.bounds.height;
                assert!(!overlap, "tiles overlap: {:?} and {:?}", t.bounds, r);
            }
            seen.push(t.bounds);
        }
        assert_eq!(a.mono.len(), 1, "20 small tiles fit one 1024 texture");
        assert_eq!((a.mono[0].as_ref().unwrap().width, a.mono[0].as_ref().unwrap().height), (1024, 1024));
    }

    #[test]
    fn kinds_go_to_separate_texture_lists() {
        let mut a = GlAtlas::new(256);
        let m = a.allocate(&glyph(1), 4, 4, TextureKind::Monochrome).unwrap();
        let p = a.allocate(&image(1), 4, 4, TextureKind::Polychrome).unwrap();
        assert_eq!(m.texture_id.kind, TextureKind::Monochrome);
        assert_eq!(p.texture_id.kind, TextureKind::Polychrome);
    }

    #[test]
    fn invalid_sizes_are_rejected_and_not_stored() {
        let mut a = GlAtlas::new(256);
        assert_eq!(a.allocate(&glyph(1), 0, 4, TextureKind::Monochrome), Err(AtlasError::Empty));
        assert_eq!(a.allocate(&glyph(2), 257, 4, TextureKind::Monochrome), Err(AtlasError::TooLarge { width: 257, height: 4 }));
        assert_eq!(a.get(&glyph(2)), None);
        assert_eq!(a.tile_count(), 0);
        assert!(a.allocate(&glyph(3), 256, 256, TextureKind::Monochrome).is_ok());
    }

    #[test]
    fn upload_checks_the_tile_and_the_byte_count() {
        let mut a = GlAtlas::new(256);
        let mono = a.allocate(&glyph(1), 2, 2, TextureKind::Monochrome).unwrap();
        let poly = a.allocate(&image(1), 2, 2, TextureKind::Polychrome).unwrap();
        assert_eq!(a.upload(&mono, &[0u8; 3]), Err(AtlasError::SizeMismatch { expected: 4, got: 3 }));
        assert_eq!(a.upload(&poly, &[0u8; 4]), Err(AtlasError::SizeMismatch { expected: 16, got: 4 }));
        assert_eq!(a.upload(&mono, &[255u8; 4]), Ok(()));
        assert_eq!(a.upload(&poly, &[0u8; 16]), Ok(()));
        assert_eq!(a.pending.len(), 2);
        let stranger = AtlasTile { tile_id: TileId(999), ..mono };
        assert_eq!(a.upload(&stranger, &[0u8; 4]), Err(AtlasError::UnknownTile));
    }

    #[test]
    fn remove_frees_the_space_and_drops_pending_uploads() {
        let mut a = GlAtlas::new(64);
        // A 64x64 texture holds one 64x64 tile: the second allocation needs a new texture.
        let first = a.allocate(&glyph(1), 64, 64, TextureKind::Monochrome).unwrap();
        a.upload(&first, &vec![9u8; 64 * 64]).unwrap();
        let second = a.allocate(&glyph(2), 64, 64, TextureKind::Monochrome).unwrap();
        assert_ne!(first.texture_id.index, second.texture_id.index);
        a.remove(&glyph(1));
        assert_eq!(a.get(&glyph(1)), None);
        assert!(a.pending.is_empty(), "the upload of the removed texture is dropped");
        assert_eq!(a.upload(&first, &vec![9u8; 64 * 64]), Err(AtlasError::UnknownTile));
        // The slot of the empty texture is reused.
        let third = a.allocate(&glyph(3), 64, 64, TextureKind::Monochrome).unwrap();
        assert_eq!(third.texture_id.index, first.texture_id.index);
        a.remove(&glyph(404));
        assert_eq!(a.tile_count(), 2);
    }

    #[test]
    fn anonymous_tiles_are_distinct_and_removable() {
        let mut a = GlAtlas::new(256);
        let t1 = a.insert_anonymous(TextureKind::Monochrome, 4, 4, &[1u8; 16]).unwrap();
        let t2 = a.insert_anonymous(TextureKind::Monochrome, 4, 4, &[2u8; 16]).unwrap();
        let p1 = a.insert_anonymous(TextureKind::Polychrome, 2, 2, &[3u8; 16]).unwrap();
        assert_ne!(t1.tile_id, t2.tile_id);
        assert_eq!(a.tile_count(), 3);
        assert_eq!(a.insert_anonymous(TextureKind::Monochrome, 4, 4, &[1u8; 3]), Err(AtlasError::SizeMismatch { expected: 16, got: 3 }));
        assert_eq!(a.tile_count(), 3, "a failed upload leaves nothing behind");
        a.remove_tile(&t1);
        a.remove_tile(&p1);
        assert_eq!(a.tile_count(), 1);
        a.remove_tile(&t1);
        assert_eq!(a.tile_count(), 1, "removing twice does nothing");
    }

    #[test]
    fn version_changes_with_content() {
        let mut a = GlAtlas::new(256);
        let v0 = a.version();
        let t = a.allocate(&glyph(1), 4, 4, TextureKind::Monochrome).unwrap();
        let v1 = a.version();
        a.upload(&t, &[1u8; 16]).unwrap();
        assert!(v0 < v1 && v1 < a.version());
    }

    #[test]
    #[should_panic(expected = "subpixel glyph keys are not supported")]
    fn subpixel_glyphs_are_refused_loudly() {
        let mut a = GlAtlas::new(256);
        let key = AtlasKey::Glyph {
            font_id: 1,
            glyph_id: 1,
            font_size: FloatKey::new(14.0),
            subpixel_variant: [0, 0],
            scale_factor: FloatKey::new(1.0),
            is_emoji: false,
            subpixel_rendering: true,
            dilation: 0,
        };
        let _ = a.allocate(&key, 4, 4, TextureKind::Monochrome);
    }
}
