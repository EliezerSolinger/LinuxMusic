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

/// The least a panel's cache may keep (bytes): small panels never evict anything they could show again
pub const FLOOR: usize = 16 << 20;
/// The most it keeps, whatever is visible: a hard stop for a panel gone wrong
pub const CEILING: usize = 128 << 20;
/// The budget is this much of the pictures shown in a frame (the working set), so what is visible never competes
/// with itself: a cache smaller than the working set redraws pictures every frame
pub const HEADROOM: f64 = 1.5;
/// ... and at most this many pictures
pub const ENTRIES: usize = 4096;

/// The size of a picture in bytes (RGBA)
pub fn bytes_of(image: &RenderImage) -> usize {
    let s = image.size(0);
    s.width.0.max(0) as usize * s.height.0.max(0) as usize * 4
}

/// What the cache says about itself (the tests and the measurements read it)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub hits: u64,
    pub misses: u64,
    /// Bytes of the pictures shown in the last complete frame
    pub working_set: usize,
}

struct Entry {
    image: Arc<RenderImage>,
    /// The frame it was last asked for in
    frame: u64,
    /// Its state never repeats (a live display's frame): it is dropped when a frame does not ask for it again
    transient: bool,
}

pub struct ImageCache<K> {
    map: HashMap<K, Entry>,
    bytes: usize,
    frame: u64,
    /// Bytes of the pictures asked for in the frame being built, and in the last one
    shown: usize,
    last_shown: usize,
    stats: Stats,
    /// What left and is not yet dropped from the window's atlas
    stale: Vec<Arc<RenderImage>>,
}

impl<K> std::fmt::Debug for ImageCache<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageCache").field("entries", &self.map.len()).field("bytes", &self.bytes).finish()
    }
}

impl<K: std::hash::Hash + Eq + Clone> Default for ImageCache<K> {
    fn default() -> Self {
        ImageCache {
            map: HashMap::new(),
            bytes: 0,
            frame: 0,
            shown: 0,
            last_shown: 0,
            stats: Stats::default(),
            stale: Vec::new(),
        }
    }
}

impl<K: std::hash::Hash + Eq + Clone> ImageCache<K> {
    /// A new frame starts: the last one's pictures are its working set; the pictures of a live display (transient)
    /// that the last frame did not ask for are dropped (a display at rest asks for the same one again and hits)
    pub fn begin_frame(&mut self) {
        self.last_shown = self.shown;
        self.stats.working_set = self.shown;
        self.shown = 0;
        self.frame += 1;
        let frame = self.frame;
        let gone: Vec<K> =
            self.map.iter().filter(|(_, e)| e.transient && e.frame + 1 < frame).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.remove(&k);
        }
    }

    fn remove(&mut self, key: &K) {
        if let Some(e) = self.map.remove(key) {
            self.bytes -= bytes_of(&e.image);
            self.stale.push(e.image);
        }
    }

    pub fn get(&mut self, key: &K) -> Option<Arc<RenderImage>> {
        let frame = self.frame;
        let Some(e) = self.map.get_mut(key) else {
            self.stats.misses += 1;
            return None;
        };
        if e.frame != frame {
            e.frame = frame;
            self.shown += bytes_of(&e.image);
        }
        self.stats.hits += 1;
        Some(Arc::clone(&e.image))
    }

    /// The bytes this cache may hold now: headroom over the working set (this frame's or the last one's, whichever
    /// is larger), between the floor and the ceiling
    pub fn budget(&self) -> usize {
        let set = self.shown.max(self.last_shown) as f64;
        ((set * HEADROOM) as usize).clamp(FLOOR, CEILING)
    }

    /// Keeps the picture, shown in this frame. `transient` is for a state that never repeats (a live display's
    /// frame): it is kept for this frame only. While the budget is over, the pictures not shown in this frame leave,
    /// the least recently shown first; what is shown leaves only past the ceiling
    pub fn insert(&mut self, key: K, image: Arc<RenderImage>, transient: bool) {
        let size = bytes_of(&image);
        self.bytes += size;
        self.shown += size;
        if let Some(old) = self.map.insert(key, Entry { image, frame: self.frame, transient }) {
            self.bytes -= bytes_of(&old.image);
            self.shown = self.shown.saturating_sub(bytes_of(&old.image));
            self.stale.push(old.image);
        }
        let (frame, budget) = (self.frame, self.budget());
        while (self.bytes > budget || self.map.len() > ENTRIES) && self.map.len() > 1 {
            let oldest =
                self.map.iter().filter(|(_, e)| e.frame != frame).min_by_key(|(_, e)| e.frame).map(|(k, _)| k.clone());
            let Some(oldest) = oldest else { break };
            self.remove(&oldest);
        }
        // past the ceiling even what is shown goes (the oldest first): a panel cannot take the machine
        while self.bytes > CEILING && self.map.len() > 1 {
            let Some(oldest) = self.map.iter().min_by_key(|(_, e)| e.frame).map(|(k, _)| k.clone()) else { break };
            self.remove(&oldest);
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

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// The pictures to drop from the window's atlas (after painting the frame that may still show them)
    pub fn take_stale(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.stale)
    }

    /// Everything, as stale (the panel is going away)
    pub fn release(&mut self) -> Vec<Arc<RenderImage>> {
        let mut all = self.take_stale();
        all.extend(self.map.drain().map(|(_, e)| e.image));
        self.bytes = 0;
        all
    }
}

/// The pictures of panels that closed: a painting window drops them from its atlas at its next frame
#[derive(Default, Debug)]
pub struct Orphans(Vec<Arc<RenderImage>>);

impl Global for Orphans {}

/// Bytes of the pictures waiting to be dropped from a window's atlas
pub fn orphan_bytes(cx: &App) -> usize {
    cx.try_global::<Orphans>().map_or(0, |o| o.0.iter().map(|i| bytes_of(i)).sum())
}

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

    /// A live display draws a picture no state has shown before, every frame, for as long as it is open: its
    /// pictures are transient, so the cache holds one frame of them and hands the rest to the atlas
    #[test]
    fn a_live_display_cannot_grow_the_cache() {
        let mut c: ImageCache<(usize, u64)> = ImageCache::default();
        let one = bytes_of(&picture(300, 200));
        let mut dropped = 0usize;
        for frame in 0..30 * 60 * 10 {
            // ten minutes at 30 frames a second
            c.begin_frame();
            c.insert((0, frame as u64), picture(300, 200), true);
            assert!(c.bytes() <= 2 * one && c.len() <= 2, "{} bytes", c.bytes());
            dropped += c.take_stale().len();
        }
        assert_eq!(dropped + c.len(), 30 * 60 * 10);
    }

    /// Static states shown every frame stay: with a working set far over the floor the cache grows to hold it, and
    /// every later frame hits, so nothing is drawn again
    #[test]
    fn a_working_set_over_the_floor_is_kept_whole() {
        let mut c: ImageCache<u32> = ImageCache::default();
        let one = bytes_of(&picture(512, 512));
        let n = (3 * FLOOR / one) as u32;
        for frame in 0..5 {
            c.begin_frame();
            for k in 0..n {
                if c.get(&k).is_none() {
                    assert_eq!(frame, 0, "picture {k} was drawn again in frame {frame}");
                    c.insert(k, picture(512, 512), false);
                }
            }
        }
        assert_eq!(c.len(), n as usize);
        assert_eq!((c.stats().misses, c.stats().hits), (n as u64, 4 * n as u64));
        assert!(c.bytes() <= CEILING);
    }

    /// What is not shown any more leaves when the budget needs the room, and what is shown does not
    #[test]
    fn what_is_not_shown_leaves_first() {
        let mut c: ImageCache<u32> = ImageCache::default();
        let one = bytes_of(&picture(512, 512));
        let n = (FLOOR / one) as u32;
        c.begin_frame();
        for k in 0..n {
            c.insert(k, picture(512, 512), false);
        }
        c.begin_frame();
        for k in n..2 * n {
            c.insert(k, picture(512, 512), false);
        }
        assert!((n..2 * n).all(|k| c.get(&k).is_some()), "the shown ones stay");
        assert!(c.bytes() <= (FLOOR as f64 * HEADROOM) as usize, "the ones not shown made room");
    }

    #[test]
    fn a_picture_past_the_ceiling_is_not_kept_forever() {
        let mut c: ImageCache<u32> = ImageCache::default();
        let one = bytes_of(&picture(1024, 1024));
        c.begin_frame();
        for k in 0..(2 * CEILING / one) as u32 {
            c.insert(k, picture(1024, 1024), false);
            assert!(c.bytes() <= CEILING);
        }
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
