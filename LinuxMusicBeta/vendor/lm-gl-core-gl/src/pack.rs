//! Packing of the core primitives into the instance buffers the shaders read.
//!
//! Each primitive becomes the same 32-bit words the gpui structs had (`Quad` 160 bytes, `Shadow` 112,
//! `Underline` 64, `MonochromeSprite` 112, `PolychromeSprite` 96), so the attribute layout in the
//! renderer and the reads in `src/shaders/*.glsl` do not change. The word order of each primitive is
//! written next to its function; `tests` checks the sizes and a few offsets.
//!
//! Floats are stored as their bit patterns (little endian), integers as they are. Colours are the RGBA
//! of `lm_gl_core::Rgba` (the shaders skip the HSLA conversion, see `shaders/common.glsl`).

use lm_gl_core::{
    Background, Bounds, ContentMask, Corners, Edges, MonoSprite, Path, PolySprite, Quad, Rgba, Shadow, TileRect,
    TransformationMatrix, Underline,
    primitives::BorderStyle,
};

/// Words of one instance of each kind (bytes / 4).
pub const QUAD_WORDS: usize = 40;
pub const SHADOW_WORDS: usize = 28;
pub const UNDERLINE_WORDS: usize = 16;
pub const MONO_WORDS: usize = 28;
pub const POLY_WORDS: usize = 32;
/// One path vertex: xy and st (floats) and the index of the path in the frame.
pub const PATH_VERTEX_WORDS: usize = 5;
/// One path record: clipped bounds (4), background (18), padding (2): six 16-byte texels.
pub const PATH_RECORD_WORDS: usize = 24;

/// Growable list of 32-bit words.
#[derive(Default)]
pub struct Words(pub Vec<u32>);

impl Words {
    pub fn f(&mut self, v: f32) {
        self.0.push(v.to_bits());
    }
    pub fn u(&mut self, v: u32) {
        self.0.push(v);
    }
    pub fn i(&mut self, v: i32) {
        self.0.push(v as u32);
    }
    pub fn bounds(&mut self, b: &Bounds) {
        self.f(b.origin.x);
        self.f(b.origin.y);
        self.f(b.size.width);
        self.f(b.size.height);
    }
    pub fn mask(&mut self, m: &ContentMask) {
        self.bounds(&m.bounds);
    }
    pub fn rgba(&mut self, c: &Rgba) {
        self.f(c.r);
        self.f(c.g);
        self.f(c.b);
        self.f(c.a);
    }
    /// Corners in the shader order: top left, top right, bottom right, bottom left.
    pub fn corners(&mut self, c: &Corners) {
        self.f(c.top_left);
        self.f(c.top_right);
        self.f(c.bottom_right);
        self.f(c.bottom_left);
    }
    /// Edges in the shader order: top, right, bottom, left.
    pub fn edges(&mut self, e: &Edges) {
        self.f(e.top);
        self.f(e.right);
        self.f(e.bottom);
        self.f(e.left);
    }

    /// The 18 words of a `Background` (gpui layout): tag, colour space, solid (4), angle, colour 0 (4),
    /// stop 0 (1), colour 1 (4), stop 1 (1), padding. Solid uses the tag 0 and the `solid` words;
    /// linear gradients use the tag 1 and the two stops. The colour space is always sRGB (0).
    pub fn background(&mut self, bg: &Background) {
        match bg {
            Background::Solid(c) => {
                self.u(0);
                self.u(0);
                self.rgba(c);
                self.f(0.0);
                for _ in 0..4 {
                    self.f(0.0);
                }
                self.f(0.0);
                for _ in 0..4 {
                    self.f(0.0);
                }
                self.f(0.0);
                self.u(0);
            }
            Background::LinearGradient { angle_deg, from, to } => {
                self.u(1);
                self.u(0);
                for _ in 0..4 {
                    self.f(0.0);
                }
                self.f(*angle_deg);
                self.rgba(&from.color);
                self.f(from.percentage);
                self.rgba(&to.color);
                self.f(to.percentage);
                self.u(0);
            }
        }
    }
}

/// `Quad` (40 words). Shader reads: i0 = order, border style (y), bounds origin (z, w); i1 = size, mask
/// origin; i2 = mask size, tag, colour space; i3 = solid; i4..i6 = gradient; i7 = border colour;
/// i8 = corner radii; i9 = border widths.
pub fn push_quad(w: &mut Words, q: &Quad) {
    w.u(q.order);
    w.u(match q.border_style {
        BorderStyle::Solid => 0,
        BorderStyle::Dashed => 1,
    });
    w.bounds(&q.bounds);
    w.mask(&q.content_mask);
    w.background(&q.background);
    w.rgba(&q.border_color);
    w.corners(&q.corner_radii);
    w.edges(&q.border_widths);
}

/// `Shadow` (28 words): order, blur sigma, bounds, corner radii, mask, colour, element bounds, element
/// radii, inset flag, padding.
pub fn push_shadow(w: &mut Words, s: &Shadow) {
    w.u(s.order);
    w.f(s.blur_sigma);
    w.bounds(&s.bounds);
    w.corners(&s.corner_radii);
    w.mask(&s.content_mask);
    w.rgba(&s.color);
    w.bounds(&s.element_bounds);
    w.corners(&s.element_corner_radii);
    w.u(s.inset as u32);
    w.u(0);
}

/// `Underline` (16 words): order, padding, bounds, mask, colour, thickness, wavy flag.
pub fn push_underline(w: &mut Words, u: &Underline) {
    w.u(u.order);
    w.u(0);
    w.bounds(&u.bounds);
    w.mask(&u.content_mask);
    w.rgba(&u.color);
    w.f(u.thickness);
    w.u(u.wavy as u32);
}

fn push_tile(w: &mut Words, index: u32, kind: u32, tile_id: u32, padding: u32, rect: &TileRect) {
    w.u(index);
    w.u(kind);
    w.u(tile_id);
    w.u(padding);
    w.i(rect.x);
    w.i(rect.y);
    w.i(rect.width);
    w.i(rect.height);
}

fn push_matrix(w: &mut Words, t: &TransformationMatrix) {
    let [[a, b], [c, d]] = t.rotation_scale;
    w.f(a);
    w.f(b);
    w.f(c);
    w.f(d);
    w.f(t.translation[0]);
    w.f(t.translation[1]);
}

/// `MonoSprite` (28 words): order, padding, tile (texture index, kind, tile id, padding, rect),
/// bounds, mask, colour, 2x2 matrix (row-major), translation.
pub fn push_mono(w: &mut Words, s: &MonoSprite) {
    w.u(s.order);
    w.u(0);
    push_tile(
        w,
        s.tile.texture_id.index,
        s.tile.texture_id.kind as u32,
        s.tile.tile_id.0,
        s.tile.padding,
        &s.tile.bounds,
    );
    w.bounds(&s.bounds);
    w.mask(&s.content_mask);
    w.rgba(&s.color);
    push_matrix(w, &s.transformation);
}

/// `PolySprite` (32 words): order, padding, tile, grayscale flag, opacity, bounds, mask, radii,
/// 2x2 matrix (row-major), translation, 2 words of padding (so the instance is 8 uvec4).
pub fn push_poly(w: &mut Words, s: &PolySprite) {
    w.u(s.order);
    w.u(0);
    push_tile(
        w,
        s.tile.texture_id.index,
        s.tile.texture_id.kind as u32,
        s.tile.tile_id.0,
        s.tile.padding,
        &s.tile.bounds,
    );
    w.u(s.grayscale as u32);
    w.f(s.opacity);
    w.bounds(&s.bounds);
    w.mask(&s.content_mask);
    w.corners(&s.corner_radii);
    push_matrix(w, &s.transformation);
    w.u(0);
    w.u(0);
}

/// Path data of one frame: the vertices (5 words each), the per-path records (24 words each), and the
/// index of the first vertex of every path (plus one end entry).
pub struct PathData {
    pub vertices: Vec<u32>,
    pub records: Vec<u32>,
    pub vertex_starts: Vec<usize>,
}

pub fn path_data(paths: &[Path]) -> PathData {
    let mut vertices = Words::default();
    let mut records = Words::default();
    let mut vertex_starts = Vec::with_capacity(paths.len() + 1);
    let mut count = 0usize;
    for (index, p) in paths.iter().enumerate() {
        vertex_starts.push(count);
        for v in &p.vertices {
            vertices.f(v.xy_position.x);
            vertices.f(v.xy_position.y);
            vertices.f(v.st_position.x);
            vertices.f(v.st_position.y);
            vertices.u(index as u32);
            count += 1;
        }
        let clipped = p.bounds.intersect(&p.content_mask.bounds);
        records.bounds(&clipped);
        records.background(&p.color);
        records.u(0);
        records.u(0);
    }
    vertex_starts.push(count);
    PathData { vertices: vertices.0, records: records.0, vertex_starts }
}

/// Bytes of a word list, little endian.
pub fn as_bytes(words: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4);
    for w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm_gl_core::{AtlasTextureId, AtlasTile, ColorStop, TextureKind, TileId, primitives::PathVertex};

    fn f(words: &[u32], i: usize) -> f32 {
        f32::from_bits(words[i])
    }

    fn clip() -> ContentMask {
        ContentMask { bounds: Bounds::new(1.0, 2.0, 300.0, 400.0) }
    }

    #[test]
    fn instance_sizes_match_the_gpui_structs() {
        let mut w = Words::default();
        push_quad(&mut w, &Quad::default());
        assert_eq!(w.0.len() * 4, 160);
        let mut w = Words::default();
        push_shadow(&mut w, &Shadow::default());
        assert_eq!(w.0.len() * 4, 112);
        let mut w = Words::default();
        push_underline(&mut w, &Underline::default());
        assert_eq!(w.0.len() * 4, 64);
        let mut w = Words::default();
        push_mono(&mut w, &MonoSprite::default());
        assert_eq!(w.0.len() * 4, 112);
        let mut w = Words::default();
        push_poly(&mut w, &PolySprite::default());
        assert_eq!(w.0.len() * 4, 128);
        assert_eq!(POLY_WORDS * 4, 128);
        assert_eq!(QUAD_WORDS * 4, 160);
        assert_eq!(PATH_RECORD_WORDS * 4, 96);
    }

    #[test]
    fn poly_matrix_sits_in_the_last_two_attributes() {
        let p = PolySprite {
            order: 3,
            opacity: 0.5,
            transformation: TransformationMatrix { rotation_scale: [[0.0, -1.0], [1.0, 0.0]], translation: [7.0, 9.0] },
            ..Default::default()
        };
        let mut w = Words::default();
        push_poly(&mut w, &p);
        assert_eq!(w.0.len(), POLY_WORDS);
        // i6 = words 24..28 (row-major matrix), i7 = words 28..30 (translation).
        let m: Vec<f32> = (24..30).map(|i| f(&w.0, i)).collect();
        assert_eq!(m, vec![0.0, -1.0, 1.0, 0.0, 7.0, 9.0]);
    }

    #[test]
    fn quad_fields_sit_where_the_shader_reads_them() {
        let q = Quad {
            order: 9,
            border_style: BorderStyle::Dashed,
            bounds: Bounds::new(10.0, 20.0, 30.0, 40.0),
            content_mask: clip(),
            background: Background::LinearGradient {
                angle_deg: 45.0,
                from: ColorStop { color: Rgba::new(0.1, 0.2, 0.3, 0.4), percentage: 0.0 },
                to: ColorStop { color: Rgba::new(0.5, 0.6, 0.7, 0.8), percentage: 1.0 },
            },
            border_color: Rgba::new(1.0, 0.0, 0.0, 1.0),
            corner_radii: Corners { top_left: 1.0, top_right: 2.0, bottom_right: 3.0, bottom_left: 4.0 },
            border_widths: Edges { top: 5.0, right: 6.0, bottom: 7.0, left: 8.0 },
        };
        let mut w = Words::default();
        push_quad(&mut w, &q);
        let v = &w.0;
        assert_eq!(v[0], 9); // i0.x order
        assert_eq!(v[1], 1); // i0.y border style
        assert_eq!(f(v, 2), 10.0); // i0.z bounds origin x
        assert_eq!(f(v, 5), 40.0); // i1.y bounds size h
        assert_eq!(f(v, 6), 1.0); // i1.z mask origin x
        assert_eq!(v[10], 1); // i2.z tag: gradient
        assert_eq!(f(v, 16), 45.0); // i4.x angle
        assert_eq!(f(v, 17), 0.1); // i4.y colour 0 r
        assert_eq!(f(v, 21), 0.0); // i5.y stop 0
        assert_eq!(f(v, 22), 0.5); // i5.z colour 1 r
        assert_eq!(f(v, 26), 1.0); // i6.z stop 1
        assert_eq!(f(v, 28), 1.0); // i7.x border colour r
        assert_eq!(f(v, 32), 1.0); // i8.x top left
        assert_eq!(f(v, 35), 4.0); // i8.w bottom left
        assert_eq!(f(v, 36), 5.0); // i9.x top width
        assert_eq!(f(v, 39), 8.0); // i9.w left width
    }

    #[test]
    fn solid_background_uses_tag_zero_and_solid_words() {
        let mut w = Words::default();
        w.background(&Background::Solid(Rgba::new(0.25, 0.5, 0.75, 1.0)));
        assert_eq!(w.0.len(), 18);
        assert_eq!(w.0[0], 0);
        assert_eq!(f(&w.0, 2), 0.25);
        assert_eq!(f(&w.0, 5), 1.0);
    }

    #[test]
    fn shadow_and_underline_offsets() {
        let s = Shadow {
            order: 3,
            blur_sigma: 2.5,
            bounds: Bounds::new(1.0, 2.0, 3.0, 4.0),
            color: Rgba::new(0.0, 0.0, 0.0, 0.5),
            inset: true,
            ..Default::default()
        };
        let mut w = Words::default();
        push_shadow(&mut w, &s);
        assert_eq!(w.0[0], 3);
        assert_eq!(f(&w.0, 1), 2.5); // i0.y blur
        assert_eq!(f(&w.0, 2), 1.0); // i0.z bounds x
        assert_eq!(f(&w.0, 17), 0.5); // i4.y colour a
        assert_eq!(w.0[26], 1); // i6.z inset

        let u = Underline { order: 4, thickness: 2.0, wavy: true, color: Rgba::new(1.0, 1.0, 1.0, 1.0), ..Default::default() };
        let mut w = Words::default();
        push_underline(&mut w, &u);
        assert_eq!(w.0[0], 4);
        assert_eq!(f(&w.0, 14), 2.0); // thickness
        assert_eq!(w.0[15], 1); // wavy
    }

    #[test]
    fn mono_sprite_tile_and_matrix_offsets() {
        let s = MonoSprite {
            order: 1,
            tile: AtlasTile {
                texture_id: AtlasTextureId { index: 2, kind: TextureKind::Monochrome },
                tile_id: TileId(7),
                padding: 0,
                bounds: TileRect { x: 16, y: 32, width: 64, height: 64 },
            },
            transformation: TransformationMatrix { rotation_scale: [[1.0, 2.0], [3.0, 4.0]], translation: [5.0, 6.0] },
            ..Default::default()
        };
        let mut w = Words::default();
        push_mono(&mut w, &s);
        let v = &w.0;
        assert_eq!(v[2], 2); // i0.z texture index
        assert_eq!(v[4], 7); // i1.x tile id
        assert_eq!(v[6] as i32, 16); // i1.z tile x
        assert_eq!(v[8] as i32, 64); // i2.x tile width
        assert_eq!(f(v, 22), 1.0); // i5.z matrix a (row-major [[a, b], [c, d]])
        assert_eq!(f(v, 23), 2.0); // i5.w b
        assert_eq!(f(v, 24), 3.0); // i6.x c
        assert_eq!(f(v, 25), 4.0); // i6.y d
        assert_eq!(f(v, 26), 5.0); // i6.z tx
        assert_eq!(f(v, 27), 6.0); // i6.w ty
    }

    #[test]
    fn path_data_counts_and_clips() {
        let vertex = |x: f32| PathVertex { xy_position: lm_gl_core::Point { x, y: 1.0 }, st_position: lm_gl_core::Point { x: 0.5, y: 0.5 }, content_mask: ContentMask::default() };
        let p0 = Path {
            bounds: Bounds::new(0.0, 0.0, 10.0, 10.0),
            content_mask: ContentMask { bounds: Bounds::new(0.0, 0.0, 5.0, 5.0) },
            vertices: vec![vertex(1.0), vertex(2.0), vertex(3.0)],
            ..Default::default()
        };
        let p1 = Path { vertices: vec![vertex(4.0)], bounds: Bounds::new(0.0, 0.0, 1.0, 1.0), content_mask: clip(), ..Default::default() };
        let d = path_data(&[p0, p1]);
        assert_eq!(d.vertex_starts, vec![0, 3, 4]);
        assert_eq!(d.vertices.len(), 4 * PATH_VERTEX_WORDS);
        assert_eq!(d.vertices[4], 0); // index of the first path
        assert_eq!(d.vertices[19], 1); // index of the second path (last vertex)
        assert_eq!(d.records.len(), 2 * PATH_RECORD_WORDS);
        assert_eq!(f(&d.records, 2), 5.0); // clipped width of the first path
    }
}
