//! The panels' picture cache with a budget (docs/cliente-leve.md, memory).
//!
//! A panel draws each control to a picture on the CPU and keeps it by the control's state, so a knob at an angle it
//! has shown does not draw again. The states of a live display (a spectrum, a scope, a limiter's screen) never
//! repeat: one new picture every frame, and a cache that only grows takes the memory of the machine in minutes (and
//! GPUI keeps a texture in the window's atlas for every picture it has painted, until told to drop it).
//!
//! So: a byte budget (and an entry count), the least recently used picture leaves first, and what leaves, or what a
//! closed panel held, is handed to the window to drop from its atlas (`Window::drop_image`) after the frame is
//! painted ([`Stale`], and [`Orphans`] for the panels that are gone).

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Global, RenderImage, Window};

/// Bytes of pictures one panel keeps (normal, light mode)
pub const BUDGET: usize = 24 << 20;
pub const BUDGET_LIGHT: usize = 12 << 20;
/// ... and at most this many
pub const ENTRIES: usize = 4096;

/// The size of a picture in bytes (RGBA)
pub fn bytes_of(image: &RenderImage) -> usize {
    let s = image.size(0);
    s.width.0.max(0) as usize * s.height.0.max(0) as usize * 4
}

#[derive(Debug)]
pub struct ImageCache<K> {
    map: HashMap<K, (Arc<RenderImage>, u64)>,
    bytes: usize,
    tick: u64,
    /// What left and is not yet dropped from the window's atlas
    stale: Vec<Arc<RenderImage>>,
}

impl<K: std::hash::Hash + Eq + Clone> Default for ImageCache<K> {
    fn default() -> Self {
        ImageCache { map: HashMap::new(), bytes: 0, tick: 0, stale: Vec::new() }
    }
}

impl<K: std::hash::Hash + Eq + Clone> ImageCache<K> {
    pub fn get(&mut self, key: &K) -> Option<Arc<RenderImage>> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(key).map(|(i, used)| {
            *used = t;
            Arc::clone(i)
        })
    }

    /// Keeps the picture; the least recently used ones leave while the budget is over
    pub fn insert(&mut self, key: K, image: Arc<RenderImage>, budget: usize) {
        self.tick += 1;
        self.bytes += bytes_of(&image);
        if let Some((old, _)) = self.map.insert(key, (image, self.tick)) {
            self.bytes -= bytes_of(&old);
            self.stale.push(old);
        }
        while (self.bytes > budget || self.map.len() > ENTRIES) && self.map.len() > 1 {
            let Some(oldest) = self.map.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| k.clone()) else {
                break;
            };
            if let Some((gone, _)) = self.map.remove(&oldest) {
                self.bytes -= bytes_of(&gone);
                self.stale.push(gone);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The pictures to drop from the window's atlas (after painting the frame that may still show them)
    pub fn take_stale(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.stale)
    }

    /// Everything, as stale (the panel is going away)
    pub fn release(&mut self) -> Vec<Arc<RenderImage>> {
        let mut all = self.take_stale();
        all.extend(self.map.drain().map(|(_, (i, _))| i));
        self.bytes = 0;
        all
    }
}

/// The pictures of panels that closed: a painting window drops them from its atlas at its next frame
#[derive(Default, Debug)]
pub struct Orphans(Vec<Arc<RenderImage>>);

impl Global for Orphans {}

pub fn orphan(cx: &mut App, images: Vec<Arc<RenderImage>>) {
    if !images.is_empty() {
        cx.default_global::<Orphans>().0.extend(images);
    }
}

/// Drops the pictures of closed panels from this window's atlas (call from a paint that has the window)
pub fn drop_orphans(window: &mut Window, cx: &mut App) {
    if let Some(o) = cx.try_global_mut_orphans() {
        for i in std::mem::take(&mut o.0) {
            let _ = window.drop_image(i);
        }
    }
}

trait TryGlobalMut {
    fn try_global_mut_orphans(&mut self) -> Option<&mut Orphans>;
}

impl TryGlobalMut for App {
    fn try_global_mut_orphans(&mut self) -> Option<&mut Orphans> {
        if self.has_global::<Orphans>() { Some(self.global_mut::<Orphans>()) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::RenderImage;
    use image::{Frame, RgbaImage};

    fn picture(w: u32, h: u32) -> Arc<RenderImage> {
        Arc::new(RenderImage::new(vec![Frame::new(RgbaImage::new(w, h))]))
    }

    /// A live display draws a picture no state has shown before, every frame, for as long as it is open: the cache
    /// stays inside its budget and hands what left to the atlas
    #[test]
    fn a_live_display_cannot_grow_the_cache() {
        let mut c: ImageCache<(usize, u64)> = ImageCache::default();
        let one = bytes_of(&picture(300, 200));
        let mut dropped = 0usize;
        for frame in 0..30 * 60 * 10 {
            // ten minutes at 30 frames a second
            c.insert((0, frame as u64), picture(300, 200), 4 * one);
            assert!(c.bytes() <= 4 * one && c.len() <= 4);
            dropped += c.take_stale().len();
        }
        assert_eq!(dropped + c.len(), 30 * 60 * 10);
    }

    #[test]
    fn the_least_recently_used_leaves_first() {
        let mut c: ImageCache<u32> = ImageCache::default();
        let one = bytes_of(&picture(10, 10));
        for k in 0..3 {
            c.insert(k, picture(10, 10), 3 * one);
        }
        assert!(c.get(&0).is_some()); // 0 is the newest now
        c.insert(3, picture(10, 10), 3 * one);
        assert!(c.get(&1).is_none(), "1 was the oldest");
        assert!(c.get(&0).is_some() && c.get(&2).is_some() && c.get(&3).is_some());
        assert_eq!(c.release().len(), 4, "the stale one and the three kept");
        assert!(c.is_empty() && c.bytes() == 0);
    }

    /// A panel's spec is built once per plugin and lives for the program (its texts and keys are leaked, so a
    /// spec built again at every open would grow the memory with each face opened or each model switched)
    #[test]
    fn every_panel_spec_is_built_once() {
        for id in crate::plugins_with_panels() {
            let (a, b) = (crate::panels::spec(id).unwrap(), crate::panels::spec(id).unwrap());
            assert!(std::ptr::eq(a, b), "{id}: the spec is built again at each call");
        }
    }
}
