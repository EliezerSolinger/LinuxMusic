//! The scene: one list per primitive kind, sorted by `order`, and the batch rule that splits it
//! into draw calls. The rule is the one of gpui's `Scene::batches` (vendor/gpui-pre/src/scene.rs):
//! take the head with the smallest `(order, kind)`; the batch keeps taking items of its kind while
//! `(order, kind)` is below the next head's `(order, kind)`; sprite batches also stop when the
//! atlas texture changes. Kind rank (tie-break): shadow, quad, path, underline, mono, poly.

use std::ops::Range;

use crate::{
    atlas::AtlasTextureId,
    geom::Bounds,
    primitives::{MonoSprite, Path, PolySprite, Quad, Shadow, Underline},
};

/// One draw call: a range of the matching list of the scene.
#[derive(Clone, Debug, PartialEq)]
pub enum Batch {
    Shadows(Range<usize>),
    Quads(Range<usize>),
    Paths(Range<usize>),
    Underlines(Range<usize>),
    MonochromeSprites { texture_id: AtlasTextureId, range: Range<usize> },
    PolychromeSprites { texture_id: AtlasTextureId, range: Range<usize> },
}

// Kind ranks, same order as gpui's `PrimitiveKind` (the tie-break of equal orders).
const SHADOW: u8 = 0;
const QUAD: u8 = 1;
const PATH: u8 = 2;
const UNDERLINE: u8 = 3;
const MONO: u8 = 4;
const POLY: u8 = 5;
const KINDS: usize = 6;

/// Ordered primitives of one frame. `push_*` keeps a primitive only when its bounds clipped by its
/// content mask are not empty (gpui does the same in `insert_primitive`). `finish` sorts each list
/// by `order`; `batches` then yields the draw calls.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub shadows: Vec<Shadow>,
    pub quads: Vec<Quad>,
    pub paths: Vec<Path>,
    pub underlines: Vec<Underline>,
    pub mono_sprites: Vec<MonoSprite>,
    pub poly_sprites: Vec<PolySprite>,
}

fn visible(bounds: &Bounds, clip: &Bounds) -> bool {
    !bounds.intersect(clip).is_empty()
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes every primitive; keeps the allocations.
    pub fn clear(&mut self) {
        self.shadows.clear();
        self.quads.clear();
        self.paths.clear();
        self.underlines.clear();
        self.mono_sprites.clear();
        self.poly_sprites.clear();
    }

    /// True when no list has a primitive.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of stored primitives of all kinds.
    pub fn len(&self) -> usize {
        self.shadows.len()
            + self.quads.len()
            + self.paths.len()
            + self.underlines.len()
            + self.mono_sprites.len()
            + self.poly_sprites.len()
    }

    /// Stores the primitive unless it is clipped away. Returns whether it was stored.
    pub fn push_shadow(&mut self, s: Shadow) -> bool {
        let keep = visible(&s.bounds, &s.content_mask.bounds);
        if keep {
            self.shadows.push(s);
        }
        keep
    }

    pub fn push_quad(&mut self, q: Quad) -> bool {
        let keep = visible(&q.bounds, &q.content_mask.bounds);
        if keep {
            self.quads.push(q);
        }
        keep
    }

    pub fn push_path(&mut self, p: Path) -> bool {
        let keep = visible(&p.bounds, &p.content_mask.bounds);
        if keep {
            self.paths.push(p);
        }
        keep
    }

    pub fn push_underline(&mut self, u: Underline) -> bool {
        let keep = visible(&u.bounds, &u.content_mask.bounds);
        if keep {
            self.underlines.push(u);
        }
        keep
    }

    pub fn push_mono_sprite(&mut self, s: MonoSprite) -> bool {
        let keep = visible(&s.bounds, &s.content_mask.bounds);
        if keep {
            self.mono_sprites.push(s);
        }
        keep
    }

    pub fn push_poly_sprite(&mut self, s: PolySprite) -> bool {
        let keep = visible(&s.bounds, &s.content_mask.bounds);
        if keep {
            self.poly_sprites.push(s);
        }
        keep
    }

    /// Sorts every list by `order` (stable). Sprites sort by `(order, texture index)` so that a
    /// texture's sprites are adjacent inside one order.
    pub fn finish(&mut self) {
        self.shadows.sort_by_key(|s| s.order);
        self.quads.sort_by_key(|q| q.order);
        self.paths.sort_by_key(|p| p.order);
        self.underlines.sort_by_key(|u| u.order);
        self.mono_sprites.sort_by_key(|s| (s.order, s.tile.texture_id.index));
        self.poly_sprites.sort_by_key(|s| (s.order, s.tile.texture_id.index));
    }

    /// Draw calls in painter's order. Call `finish` first; on an unsorted scene the result is
    /// still well formed but not in draw order.
    pub fn batches(&self) -> Vec<Batch> {
        let lens = [
            self.shadows.len(),
            self.quads.len(),
            self.paths.len(),
            self.underlines.len(),
            self.mono_sprites.len(),
            self.poly_sprites.len(),
        ];
        let mut heads = [0usize; KINDS];
        let mut out = Vec::new();
        loop {
            // Heads of the non-empty lists as (order, kind), smallest first.
            let mut order_kinds: Vec<(u32, u8)> = Vec::with_capacity(KINDS);
            for kind in 0..KINDS {
                if heads[kind] < lens[kind] {
                    order_kinds.push((self.order_at(kind, heads[kind]), kind as u8));
                }
            }
            if order_kinds.is_empty() {
                break;
            }
            order_kinds.sort();
            let (_, kind) = order_kinds[0];
            // The batch continues while its items sort before the second head.
            let limit = order_kinds.get(1).copied();
            let start = heads[kind as usize];
            let mut end = start + 1;
            while end < lens[kind as usize] {
                let item = (self.order_at(kind as usize, end), kind);
                let below = match limit {
                    Some(l) => item < l,
                    None => true,
                };
                if !below || !self.same_texture(kind, start, end) {
                    break;
                }
                end += 1;
            }
            heads[kind as usize] = end;
            out.push(match kind {
                SHADOW => Batch::Shadows(start..end),
                QUAD => Batch::Quads(start..end),
                PATH => Batch::Paths(start..end),
                UNDERLINE => Batch::Underlines(start..end),
                MONO => Batch::MonochromeSprites { texture_id: self.mono_sprites[start].tile.texture_id, range: start..end },
                _ => Batch::PolychromeSprites { texture_id: self.poly_sprites[start].tile.texture_id, range: start..end },
            });
        }
        out
    }

    fn order_at(&self, kind: usize, index: usize) -> u32 {
        match kind as u8 {
            SHADOW => self.shadows[index].order,
            QUAD => self.quads[index].order,
            PATH => self.paths[index].order,
            UNDERLINE => self.underlines[index].order,
            MONO => self.mono_sprites[index].order,
            _ => self.poly_sprites[index].order,
        }
    }

    /// Sprite batches only: whether item `end` uses the texture of item `start`.
    /// Non-sprite kinds always return true.
    fn same_texture(&self, kind: u8, start: usize, end: usize) -> bool {
        match kind {
            MONO => self.mono_sprites[start].tile.texture_id == self.mono_sprites[end].tile.texture_id,
            POLY => self.poly_sprites[start].tile.texture_id == self.poly_sprites[end].tile.texture_id,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        atlas::{AtlasTile, TextureKind},
        geom::{ContentMask, Rgba},
    };

    fn clip() -> ContentMask {
        ContentMask { bounds: Bounds::new(0.0, 0.0, 100.0, 100.0) }
    }

    fn quad(order: u32) -> Quad {
        Quad { order, bounds: Bounds::new(0.0, 0.0, 10.0, 10.0), content_mask: clip(), ..Default::default() }
    }

    fn shadow(order: u32) -> Shadow {
        Shadow { order, bounds: Bounds::new(0.0, 0.0, 10.0, 10.0), content_mask: clip(), ..Default::default() }
    }

    fn mono(order: u32, texture: u32) -> MonoSprite {
        let tile = AtlasTile {
            texture_id: AtlasTextureId { index: texture, kind: TextureKind::Monochrome },
            ..Default::default()
        };
        MonoSprite { order, tile, bounds: Bounds::new(0.0, 0.0, 4.0, 4.0), content_mask: clip(), color: Rgba::new(1.0, 1.0, 1.0, 1.0), ..Default::default() }
    }

    #[test]
    fn empty_scene_has_no_batches() {
        let mut s = Scene::new();
        s.finish();
        assert!(s.is_empty());
        assert_eq!(s.len(), 0);
        assert!(s.batches().is_empty());
    }

    #[test]
    fn clipped_primitive_is_not_stored() {
        let mut s = Scene::new();
        let mut q = quad(0);
        q.content_mask = ContentMask { bounds: Bounds::new(50.0, 50.0, 5.0, 5.0) };
        assert!(!s.push_quad(q));
        assert!(s.push_quad(quad(0)));
        assert_eq!(s.quads.len(), 1);
    }

    #[test]
    fn zero_size_primitive_is_not_stored() {
        let mut s = Scene::new();
        let mut q = quad(0);
        q.bounds = Bounds::new(0.0, 0.0, 0.0, 10.0);
        assert!(!s.push_quad(q));
        assert!(s.is_empty());
    }

    #[test]
    fn finish_sorts_each_list_by_order() {
        let mut s = Scene::new();
        s.push_quad(quad(5));
        s.push_quad(quad(1));
        s.push_quad(quad(3));
        s.finish();
        let orders: Vec<u32> = s.quads.iter().map(|q| q.order).collect();
        assert_eq!(orders, vec![1, 3, 5]);
    }

    #[test]
    fn batches_follow_order_across_kinds() {
        // quad(1) < shadow(2) < quad(3): three draw calls, in that order.
        let mut s = Scene::new();
        s.push_quad(quad(1));
        s.push_shadow(shadow(2));
        s.push_quad(quad(3));
        s.finish();
        assert_eq!(
            s.batches(),
            vec![Batch::Quads(0..1), Batch::Shadows(0..1), Batch::Quads(1..2)]
        );
    }

    #[test]
    fn same_kind_run_is_one_batch() {
        let mut s = Scene::new();
        for o in 0..4 {
            s.push_quad(quad(o));
        }
        s.finish();
        assert_eq!(s.batches(), vec![Batch::Quads(0..4)]);
    }

    #[test]
    fn equal_order_uses_kind_rank_shadow_before_quad() {
        let mut s = Scene::new();
        s.push_quad(quad(7));
        s.push_shadow(shadow(7));
        s.finish();
        assert_eq!(s.batches(), vec![Batch::Shadows(0..1), Batch::Quads(0..1)]);
    }

    #[test]
    fn sprite_batch_breaks_on_texture_change() {
        let mut s = Scene::new();
        s.push_mono_sprite(mono(0, 1));
        s.push_mono_sprite(mono(1, 1));
        s.push_mono_sprite(mono(2, 2));
        s.finish();
        let b = s.batches();
        assert_eq!(b.len(), 2);
        assert_eq!(
            b[0],
            Batch::MonochromeSprites { texture_id: AtlasTextureId { index: 1, kind: TextureKind::Monochrome }, range: 0..2 }
        );
        assert_eq!(
            b[1],
            Batch::MonochromeSprites { texture_id: AtlasTextureId { index: 2, kind: TextureKind::Monochrome }, range: 2..3 }
        );
    }

    #[test]
    fn batch_ranges_cover_every_primitive_once() {
        let mut s = Scene::new();
        for o in [4, 0, 2, 2, 9] {
            s.push_quad(quad(o));
            s.push_shadow(shadow(o + 1));
        }
        s.push_mono_sprite(mono(3, 0));
        s.finish();
        let mut quads = 0;
        let mut shadows = 0;
        let mut sprites = 0;
        for b in s.batches() {
            match b {
                Batch::Quads(r) => quads += r.len(),
                Batch::Shadows(r) => shadows += r.len(),
                Batch::MonochromeSprites { range, .. } => sprites += range.len(),
                _ => {}
            }
        }
        assert_eq!((quads, shadows, sprites), (5, 5, 1));
    }

    #[test]
    fn clear_keeps_scene_usable() {
        let mut s = Scene::new();
        s.push_quad(quad(0));
        s.clear();
        assert!(s.is_empty());
        assert!(s.push_quad(quad(1)));
    }
}
