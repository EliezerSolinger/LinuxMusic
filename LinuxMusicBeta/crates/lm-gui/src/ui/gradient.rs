//! Two-color gradients drawn once.
//!
//! A gradient background is recomputed by the GPU for every frame the element is drawn in. The panels' gradients
//! never change, so each is rendered once to a strip of pixels (one pixel wide or high, as long as the gradient needs
//! to be smooth) and kept; an element shows it as a picture stretched over its box, which the GPU samples (bilinear)
//! as it does any texture. The strips are shared by color pair and direction, so a rack of identical units holds one.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Div, ImageSource, ObjectFit, ParentElement, RenderImage, Rgba, Styled, StyledImage, img, px};
use image::{Frame, RgbaImage};

/// The strip's length in pixels: 8-bit colors cannot show a finer step than this between two close colors, and the
/// sampler interpolates between them
const STRIP: u32 = 64;

/// Which way the colors run
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Along {
    /// `from` at the top, `to` at the bottom (CSS 180 degrees)
    Down,
    /// `from` at the left, `to` at the right (CSS 90 degrees)
    Right,
}

type Key = (u32, u32, Along);

thread_local! {
    static STRIPS: RefCell<HashMap<Key, Arc<RenderImage>>> = RefCell::new(HashMap::new());
}

fn pack(c: Rgba) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    b(c.r) << 24 | b(c.g) << 16 | b(c.b) << 8 | b(c.a)
}

fn unpack(p: u32) -> [f32; 4] {
    [(p >> 24) as f32, (p >> 16 & 255) as f32, (p >> 8 & 255) as f32, (p & 255) as f32].map(|v| v / 255.0)
}

/// The strip for the pair (built the first time, then shared)
pub fn strip(from: Rgba, to: Rgba, along: Along) -> Arc<RenderImage> {
    let key = (pack(from), pack(to), along);
    STRIPS.with(|s| s.borrow_mut().entry(key).or_insert_with(|| Arc::new(render(key))).clone())
}

fn render((from, to, along): Key) -> RenderImage {
    let (a, b) = (unpack(from), unpack(to));
    let (w, h) = if along == Along::Down { (1, STRIP) } else { (STRIP, 1) };
    let mut buf = RgbaImage::new(w, h);
    for i in 0..STRIP {
        // (pixel centers)
        let t = (i as f32 + 0.5) / STRIP as f32;
        let mix = |k: usize| (a[k] + (b[k] - a[k]) * t).clamp(0.0, 1.0);
        // straight alpha, stored BGRA as GPUI's images are
        let px8 = |v: f32| (v * 255.0 + 0.5) as u8;
        let p = image::Rgba([px8(mix(2)), px8(mix(1)), px8(mix(0)), px8(mix(3))]);
        match along {
            Along::Down => buf.put_pixel(0, i, p),
            Along::Right => buf.put_pixel(i, 0, p),
        }
    }
    RenderImage::new(vec![Frame::new(buf)])
}

/// A box with a gradient background that is drawn once: the strip as a picture over the whole box (the box must be
/// positioned, `relative()` or `absolute()`, and the gradient is the first thing in it so the rest draws above)
pub trait Gradient: Sized {
    fn gradient(self, along: Along, from: impl Into<Rgba>, to: impl Into<Rgba>, radius: f32) -> Self;
}

impl Gradient for Div {
    fn gradient(self, along: Along, from: impl Into<Rgba>, to: impl Into<Rgba>, radius: f32) -> Self {
        let picture = img(ImageSource::Render(strip(from.into(), to.into(), along)))
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .object_fit(ObjectFit::Fill)
            .rounded(px(radius));
        self.child(picture)
    }
}
