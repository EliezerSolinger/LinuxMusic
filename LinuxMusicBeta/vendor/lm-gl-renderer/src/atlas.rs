//! Sprite atlas on GL textures. Implements `gpui::PlatformAtlas`.
//!
//! gpui calls the atlas while painting (any thread that paints), but GL objects may only be touched
//! on the thread that owns the context. So `insert` only allocates rectangles and queues the pixel
//! data; `flush` (called by the renderer at the start of a frame) creates the textures and uploads.

use std::{borrow::Cow, ops};

use anyhow::{Context as _, Result};
use etagere::{BucketedAtlasAllocator, size2};
use glow::HasContext;
use gpui::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTextureList,
    AtlasTile, Bounds, DevicePixels, PlatformAtlas, Point, Size,
};
use parking_lot::Mutex;

pub struct GlAtlas(Mutex<AtlasState<GlAtlasTextures>>);

struct PendingUpload {
    id: AtlasTextureId,
    generation: u64,
    bounds: Bounds<DevicePixels>,
    data: Vec<u8>,
}

pub(crate) struct GlAtlasTextures {
    max_texture_size: u32,
    storage: Storage,
    pending_uploads: Vec<PendingUpload>,
    pending_deletes: Vec<glow::Texture>,
    next_generation: u64,
    /// Bumped on every change of atlas content; the renderer uses it to know whether an
    /// identical `Scene` would still draw the same picture.
    version: u64,
}

#[derive(Default)]
struct Storage {
    monochrome: AtlasTextureList<AtlasTexture>,
    polychrome: AtlasTextureList<AtlasTexture>,
    subpixel: AtlasTextureList<AtlasTexture>,
}

impl ops::Index<AtlasTextureKind> for Storage {
    type Output = AtlasTextureList<AtlasTexture>;
    fn index(&self, kind: AtlasTextureKind) -> &Self::Output {
        match kind {
            AtlasTextureKind::Monochrome => &self.monochrome,
            AtlasTextureKind::Polychrome => &self.polychrome,
            AtlasTextureKind::Subpixel => &self.subpixel,
        }
    }
}

impl ops::IndexMut<AtlasTextureKind> for Storage {
    fn index_mut(&mut self, kind: AtlasTextureKind) -> &mut Self::Output {
        match kind {
            AtlasTextureKind::Monochrome => &mut self.monochrome,
            AtlasTextureKind::Polychrome => &mut self.polychrome,
            AtlasTextureKind::Subpixel => &mut self.subpixel,
        }
    }
}

impl Storage {
    fn get(&self, id: AtlasTextureId) -> Option<&AtlasTexture> {
        self[id.kind].textures.get(id.index as usize).and_then(|t| t.as_ref())
    }
    fn get_mut(&mut self, id: AtlasTextureId) -> Option<&mut AtlasTexture> {
        self[id.kind].textures.get_mut(id.index as usize).and_then(|t| t.as_mut())
    }
}

struct AtlasTexture {
    id: AtlasTextureId,
    generation: u64,
    size: Size<DevicePixels>,
    allocator: BucketedAtlasAllocator,
    gl_texture: Option<glow::Texture>,
    live_atlas_keys: u32,
}

impl AtlasTexture {
    fn allocate(&mut self, size: Size<DevicePixels>) -> Option<AtlasTile> {
        let allocation = self.allocator.allocate(size2(size.width.0, size.height.0))?;
        self.live_atlas_keys += 1;
        Some(AtlasTile {
            texture_id: self.id,
            tile_id: allocation.id.into(),
            padding: 0,
            bounds: Bounds {
                origin: Point {
                    x: DevicePixels(allocation.rectangle.min.x),
                    y: DevicePixels(allocation.rectangle.min.y),
                },
                size,
            },
        })
    }
}

fn bytes_per_pixel(kind: AtlasTextureKind) -> usize {
    match kind {
        AtlasTextureKind::Monochrome => 1,
        _ => 4,
    }
}

impl GlAtlas {
    pub(crate) fn new(max_texture_size: u32) -> Self {
        GlAtlas(Mutex::new(AtlasState::new(GlAtlasTextures {
            max_texture_size,
            storage: Storage::default(),
            pending_uploads: Vec::new(),
            pending_deletes: Vec::new(),
            next_generation: 0,
            version: 0,
        })))
    }

    pub(crate) fn version(&self) -> u64 {
        self.0.lock().backend.version
    }

    /// GL texture and size of an atlas texture, if it still exists and has been flushed.
    pub(crate) fn texture(&self, id: AtlasTextureId) -> Option<(glow::Texture, Size<DevicePixels>)> {
        let lock = self.0.lock();
        let texture = lock.backend.storage.get(id)?;
        Some((texture.gl_texture?, texture.size))
    }

    /// Create missing GL textures, upload queued pixels and delete released textures.
    ///
    /// # Safety
    /// The GL context that `gl` belongs to must be current.
    pub(crate) unsafe fn flush(&self, gl: &glow::Context) {
        let mut lock = self.0.lock();
        let backend = &mut lock.backend;
        // SAFETY: forwarded from the caller (context is current).
        unsafe {
            for texture in backend.pending_deletes.drain(..) {
                gl.delete_texture(texture);
            }
            for kind in [AtlasTextureKind::Monochrome, AtlasTextureKind::Polychrome, AtlasTextureKind::Subpixel] {
                for slot in backend.storage[kind].textures.iter_mut().flatten() {
                    if slot.gl_texture.is_some() {
                        continue;
                    }
                    let tex = match gl.create_texture() {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("LM-GL: cannot create atlas texture: {e}");
                            continue;
                        }
                    };
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                    let (internal, format) = match kind {
                        AtlasTextureKind::Monochrome => (glow::R8, glow::RED),
                        _ => (glow::RGBA8, glow::BGRA),
                    };
                    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        internal as i32,
                        slot.size.width.0,
                        slot.size.height.0,
                        0,
                        format,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    slot.gl_texture = Some(tex);
                }
            }
            for upload in backend.pending_uploads.drain(..) {
                let Some(texture) = backend.storage.get(upload.id) else { continue };
                if texture.generation != upload.generation {
                    continue;
                }
                let Some(tex) = texture.gl_texture else { continue };
                let format = match upload.id.kind {
                    AtlasTextureKind::Monochrome => glow::RED,
                    _ => glow::BGRA,
                };
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    upload.bounds.origin.x.0,
                    upload.bounds.origin.y.0,
                    upload.bounds.size.width.0,
                    upload.bounds.size.height.0,
                    format,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&upload.data)),
                );
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    /// Forget everything (context loss): textures are recreated lazily by the next paint.
    pub(crate) fn clear(&self) {
        self.0.lock().clear(|b| {
            b.storage = Storage::default();
            b.pending_uploads.clear();
            b.pending_deletes.clear();
            b.version += 1;
        });
    }
}

impl PlatformAtlas for GlAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        self.0.lock().get_or_insert_with(key, build)
    }

    fn remove(&self, key: &AtlasKey) {
        self.0.lock().remove(key);
    }
}

impl AtlasBackend for GlAtlasTextures {
    fn insert(&mut self, kind: AtlasTextureKind, size: Size<DevicePixels>, bytes: &[u8]) -> Result<AtlasTile> {
        let expected = size.width.0.max(0) as usize * size.height.0.max(0) as usize * bytes_per_pixel(kind);
        anyhow::ensure!(bytes.len() >= expected, "atlas tile data too short: {} < {expected}", bytes.len());
        let tile = self.allocate(size, kind).context("failed to allocate an atlas tile")?;
        let generation = self.storage.get(tile.texture_id).map_or(0, |t| t.generation);
        self.pending_uploads.push(PendingUpload {
            id: tile.texture_id,
            generation,
            bounds: tile.bounds,
            data: bytes[..expected].to_vec(),
        });
        self.version += 1;
        Ok(tile)
    }

    fn remove(&mut self, tile: AtlasTile) {
        let id = tile.texture_id;
        let Some(texture) = self.storage.get_mut(id) else { return };
        texture.allocator.deallocate(tile.tile_id.into());
        texture.live_atlas_keys = texture.live_atlas_keys.saturating_sub(1);
        if texture.live_atlas_keys == 0 {
            let generation = texture.generation;
            let gl_texture = texture.gl_texture;
            self.storage[id.kind].textures[id.index as usize] = None;
            self.storage[id.kind].free_list.push(id.index as usize);
            self.pending_uploads.retain(|u| !(u.id == id && u.generation == generation));
            if let Some(t) = gl_texture {
                self.pending_deletes.push(t);
            }
        }
        self.version += 1;
    }
}

impl GlAtlasTextures {
    fn allocate(&mut self, size: Size<DevicePixels>, kind: AtlasTextureKind) -> Option<AtlasTile> {
        if let Some(tile) = self.storage[kind]
            .textures
            .iter_mut()
            .rev()
            .flatten()
            .find_map(|texture| texture.allocate(size))
        {
            return Some(tile);
        }
        // A tile larger than the limit can never fit: fail before creating a texture that would
        // stay allocated (and empty) for the rest of the session.
        let max = self.max_texture_size as i32;
        if size.width.0 > max || size.height.0 > max {
            return None;
        }
        let texture = self.push_texture(size, kind);
        let index = texture.id.index as usize;
        match texture.allocate(size) {
            Some(tile) => Some(tile),
            None => {
                // Undo the push so that a failed allocation leaves no empty texture behind.
                self.storage[kind].textures[index] = None;
                self.storage[kind].free_list.push(index);
                None
            }
        }
    }

    fn push_texture(&mut self, min_size: Size<DevicePixels>, kind: AtlasTextureKind) -> &mut AtlasTexture {
        const DEFAULT: i32 = 1024;
        let max = self.max_texture_size as i32;
        let size = Size {
            width: DevicePixels(min_size.width.0.min(max).max(DEFAULT.min(max))),
            height: DevicePixels(min_size.height.0.min(max).max(DEFAULT.min(max))),
        };
        let list = &mut self.storage[kind];
        let free = list.free_list.pop();
        let generation = self.next_generation;
        self.next_generation += 1;
        let texture = AtlasTexture {
            id: AtlasTextureId { index: free.unwrap_or(list.textures.len()) as u32, kind },
            generation,
            size,
            allocator: BucketedAtlasAllocator::new(size2(size.width.0, size.height.0)),
            gl_texture: None,
            live_atlas_keys: 0,
        };
        match free {
            Some(ix) => {
                list.textures[ix] = Some(texture);
                list.textures[ix].as_mut().expect("just inserted")
            }
            None => {
                list.textures.push(Some(texture));
                list.textures.last_mut().and_then(|t| t.as_mut()).expect("just pushed")
            }
        }
    }
}
