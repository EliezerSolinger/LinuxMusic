//! The instruments' drawing kit: what a realistic vector drawing of a physically-modelled instrument (a bass, a piano,
//! an electric piano) is made of, by code and with no artwork files, like the rack faces ([`crate::rackkit`]).
//!
//! Where a rack face is flat plates and round knobs, an instrument is organic: curved outlines, wood with grain, lacquer
//! that reflects a room, polished metal. So this kit has its own small renderer, per pixel, over a [`Layer`]:
//! - **shapes**: a [`Path`] (lines, bezier curves, splines through control points, offsets) rasterized to a [`Mask`]
//!   (exact antialiased coverage; blur, union, difference, stroke);
//! - **surfaces**: a mask is painted with a colour function through [`shade_surface`], which lights it from the
//!   upper left from a height field made from the mask's own edge ([`Relief`]: a bevel, a rounded belly), with a
//!   [`Gloss`] (matte to mirror, a reflected softbox, metal);
//! - **materials**: [`Wood`] (species, figure, grain), [`Coat`] (the finish over it: clear, sunburst, translucent,
//!   solid nitro, metallic, aged), [`Metal`], [`Lacquer`] (piano black), keys, plastics, tortoiseshell;
//! - **parts**: strings, frets and inlays, pickups, pickguards, hardware, headstocks, necks, bodies from control
//!   points, a grand piano seen from above, keyboards, electric-piano cabinets;
//! - **logos**: [`Logo`], vector strokes or outlines drawn in paint, gold, chrome or as an inlay (the actual logos
//!   are drawn later, per model, with this mechanism).
//!
//! Light comes from the upper left, as in the rest of the kit. Coordinates are logical pixels (y down); a [`Layer`]
//! is made at the scale of the [`Canvas`] it will be drawn on ([`Layer::draw_on`]). Everything is deterministic (the
//! textures come from seeds), so a drawing is the same at every draw.

use std::f32::consts::TAU;

use crate::rackkit::{glyph_of, mix, noise, with_alpha};
use crate::raster::{Canvas, Rgba};

pub type P = (f32, f32);

// ---- noise -----------------------------------------------------------------------------------------------------

fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    noise((x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77).rotate_left(13) ^ seed.wrapping_mul(0xc2b2_ae3d))
}

/// Smooth value noise, 0 to 1, one lattice cell per unit
pub fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (xi, yi) = (xi as i32, yi as i32);
    let a = hash2(xi, yi, seed);
    let b = hash2(xi + 1, yi, seed);
    let c = hash2(xi, yi + 1, seed);
    let d = hash2(xi + 1, yi + 1, seed);
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}

/// Fractal noise: `octaves` of [`vnoise`], 0 to 1 (centred on one half)
pub fn fbm(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0);
    for o in 0..octaves {
        sum += amp * vnoise(x * f, y * f, seed.wrapping_add(o * 101));
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

fn smooth(v: f32, a: f32, b: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn rgb(c: u32) -> Rgba {
    Rgba::hex(c)
}

fn scale_rgb(c: Rgba, k: f32) -> Rgba {
    Rgba { r: (c.r * k).clamp(0.0, 1.0), g: (c.g * k).clamp(0.0, 1.0), b: (c.b * k).clamp(0.0, 1.0), a: c.a }
}

fn add_rgb(c: Rgba, k: f32) -> Rgba {
    Rgba { r: (c.r + k).clamp(0.0, 1.0), g: (c.g + k).clamp(0.0, 1.0), b: (c.b + k).clamp(0.0, 1.0), a: c.a }
}

// ---- paths -----------------------------------------------------------------------------------------------------

/// A set of closed outlines (flattened to short segments), in logical pixels. A hole is an outline wound the other way
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub subpaths: Vec<Vec<P>>,
}

fn flatten_cubic(out: &mut Vec<P>, p0: P, p1: P, p2: P, p3: P) {
    let len = (p1.0 - p0.0).hypot(p1.1 - p0.1) + (p2.0 - p1.0).hypot(p2.1 - p1.1) + (p3.0 - p2.0).hypot(p3.1 - p2.1);
    let n = ((len / 1.2).ceil() as usize).clamp(3, 64);
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        out.push((
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
        ));
    }
}

impl Path {
    pub fn new() -> Path {
        Path::default()
    }

    pub fn move_to(&mut self, p: P) -> &mut Path {
        self.subpaths.push(vec![p]);
        self
    }

    pub fn line_to(&mut self, p: P) -> &mut Path {
        if let Some(s) = self.subpaths.last_mut() {
            s.push(p);
        } else {
            self.subpaths.push(vec![p]);
        }
        self
    }

    pub fn quad_to(&mut self, c: P, p: P) -> &mut Path {
        let from = self.last();
        let c1 = (from.0 + 2.0 / 3.0 * (c.0 - from.0), from.1 + 2.0 / 3.0 * (c.1 - from.1));
        let c2 = (p.0 + 2.0 / 3.0 * (c.0 - p.0), p.1 + 2.0 / 3.0 * (c.1 - p.1));
        self.cubic_to(c1, c2, p)
    }

    pub fn cubic_to(&mut self, c1: P, c2: P, p: P) -> &mut Path {
        let from = self.last();
        if let Some(s) = self.subpaths.last_mut() {
            flatten_cubic(s, from, c1, c2, p);
        }
        self
    }

    fn last(&self) -> P {
        self.subpaths.last().and_then(|s| s.last()).copied().unwrap_or((0.0, 0.0))
    }

    /// A polygon through `pts`
    pub fn polygon(pts: &[P]) -> Path {
        Path { subpaths: vec![pts.to_vec()] }
    }

    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Path {
        Path::polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
    }

    pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        if r < 0.05 {
            return Path::rect(x, y, w, h);
        }
        let n = ((r * 1.6) as usize).clamp(4, 16);
        let mut pts = Vec::new();
        for (cx, cy, a0) in [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)] {
            for k in 0..=n {
                let a = (a0 + 90.0 * k as f32 / n as f32).to_radians();
                pts.push((cx + r * a.cos(), cy + r * a.sin()));
            }
        }
        Path::polygon(&pts)
    }

    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
        let n = ((rx.max(ry) * 2.5) as usize).clamp(16, 160);
        Path::polygon(&(0..n).map(|k| {
            let a = TAU * k as f32 / n as f32;
            (cx + rx * a.cos(), cy + ry * a.sin())
        }).collect::<Vec<_>>())
    }

    pub fn circle(cx: f32, cy: f32, r: f32) -> Path {
        Path::ellipse(cx, cy, r, r)
    }

    /// A tapered stick from `a` (half-width `ra`) to `b` (half-width `rb`), flat ends
    pub fn stick(a: P, b: P, ra: f32, rb: f32) -> Path {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy).max(1e-6);
        let (nx, ny) = (-dy / l, dx / l);
        Path::polygon(&[(a.0 + nx * ra, a.1 + ny * ra), (b.0 + nx * rb, b.1 + ny * rb), (b.0 - nx * rb, b.1 - ny * rb), (a.0 - nx * ra, a.1 - ny * ra)])
    }

    /// A smooth closed (or open) curve through `pts` (Catmull-Rom as beziers)
    pub fn spline(pts: &[P], closed: bool) -> Path {
        let flags: Vec<(f32, f32, bool)> = pts.iter().map(|p| (p.0, p.1, false)).collect();
        Path::spline_corners(&flags, closed)
    }

    /// [`Path::spline`] where a point flagged `true` is a corner (the curve arrives and leaves it straight, as at the
    /// tip of a horn)
    pub fn spline_corners(pts: &[(f32, f32, bool)], closed: bool) -> Path {
        let n = pts.len();
        if n < 3 {
            return Path::polygon(&pts.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>());
        }
        let at = |i: isize| -> (f32, f32, bool) {
            if closed {
                pts[(i.rem_euclid(n as isize)) as usize]
            } else {
                pts[i.clamp(0, n as isize - 1) as usize]
            }
        };
        let tangent = |i: isize| -> P {
            let (p, a, b) = (at(i), at(i - 1), at(i + 1));
            if p.2 { (0.0, 0.0) } else { ((b.0 - a.0) / 6.0, (b.1 - a.1) / 6.0) }
        };
        let mut path = Path::new();
        let first = at(0);
        path.move_to((first.0, first.1));
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs as isize {
            let (p1, p2) = (at(i), at(i + 1));
            let (t1, t2) = (tangent(i), tangent(i + 1));
            // a corner's neighbour leans toward it, so the segment stays straight at the corner
            path.cubic_to((p1.0 + t1.0, p1.1 + t1.1), (p2.0 - t2.0, p2.1 - t2.1), (p2.0, p2.1));
        }
        if closed
            && let Some(s) = path.subpaths.last_mut()
        {
            s.pop();
        }
        path
    }

    pub fn map(&self, f: &dyn Fn(P) -> P) -> Path {
        Path { subpaths: self.subpaths.iter().map(|s| s.iter().map(|&p| f(p)).collect()).collect() }
    }

    pub fn translate(&self, dx: f32, dy: f32) -> Path {
        self.map(&|p| (p.0 + dx, p.1 + dy))
    }

    pub fn scale_about(&self, c: P, sx: f32, sy: f32) -> Path {
        self.map(&|p| (c.0 + (p.0 - c.0) * sx, c.1 + (p.1 - c.1) * sy))
    }

    pub fn rotate_about(&self, c: P, degrees: f32) -> Path {
        let (s, co) = degrees.to_radians().sin_cos();
        self.map(&|p| (c.0 + (p.0 - c.0) * co - (p.1 - c.1) * s, c.1 + (p.0 - c.0) * s + (p.1 - c.1) * co))
    }

    /// The mirror image across the vertical line `x = axis`
    pub fn mirror_x(&self, axis: f32) -> Path {
        self.map(&|p| (2.0 * axis - p.0, p.1))
    }

    /// The mirror image across the horizontal line `y = axis`
    pub fn mirror_y(&self, axis: f32) -> Path {
        self.map(&|p| (p.0, 2.0 * axis - p.1))
    }

    /// The outline moved by `d` px outward (inward if negative); good for smooth outlines and small `d`
    pub fn offset(&self, d: f32) -> Path {
        let mut out = Path::new();
        for s in &self.subpaths {
            let n = s.len();
            if n < 3 {
                continue;
            }
            let area: f32 = (0..n).map(|i| s[i].0 * s[(i + 1) % n].1 - s[(i + 1) % n].0 * s[i].1).sum();
            let sign = if area > 0.0 { 1.0 } else { -1.0 };
            let normal = |a: P, b: P| -> P {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l = dx.hypot(dy).max(1e-6);
                (dy / l * sign, -dx / l * sign)
            };
            let pts: Vec<P> = (0..n)
                .map(|i| {
                    let (a, b, c) = (s[(i + n - 1) % n], s[i], s[(i + 1) % n]);
                    let (n1, n2) = (normal(a, b), normal(b, c));
                    let (mx, my) = (n1.0 + n2.0, n1.1 + n2.1);
                    let ml = mx.hypot(my).max(1e-6);
                    let (mx, my) = (mx / ml, my / ml);
                    let cos = (mx * n1.0 + my * n1.1).max(0.4);
                    (b.0 + mx * d / cos, b.1 + my * d / cos)
                })
                .collect();
            out.subpaths.push(pts);
        }
        out
    }

    /// The smallest box that holds the path: (x0, y0, x1, y1)
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in &self.subpaths {
            for &(x, y) in s {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        if x0 > x1 { (0.0, 0.0, 0.0, 0.0) } else { (x0, y0, x1, y1) }
    }

    /// Both paths' outlines (one on top of the other: to cut a hole, reverse the second with [`Path::reversed`])
    pub fn join(mut self, other: Path) -> Path {
        self.subpaths.extend(other.subpaths);
        self
    }

    pub fn reversed(&self) -> Path {
        Path { subpaths: self.subpaths.iter().map(|s| s.iter().rev().copied().collect()).collect() }
    }

    /// The point at `t` (0 to 1) along the first outline's length
    pub fn point_at(&self, t: f32) -> P {
        let Some(s) = self.subpaths.first() else { return (0.0, 0.0) };
        let n = s.len();
        let lens: Vec<f32> = (0..n).map(|i| (s[(i + 1) % n].0 - s[i].0).hypot(s[(i + 1) % n].1 - s[i].1)).collect();
        let total: f32 = lens.iter().sum();
        let mut want = t.rem_euclid(1.0) * total;
        for i in 0..n {
            if want <= lens[i] {
                let k = want / lens[i].max(1e-6);
                return (lerp(s[i].0, s[(i + 1) % n].0, k), lerp(s[i].1, s[(i + 1) % n].1, k));
            }
            want -= lens[i];
        }
        s[0]
    }
}

// ---- masks -----------------------------------------------------------------------------------------------------

/// Antialiased coverage of a shape on the device pixels of a layer: the shape's pixels are `x0..x0+w`, `y0..y0+h`
#[derive(Clone, Debug)]
pub struct Mask {
    pub x0: i32,
    pub y0: i32,
    pub w: usize,
    pub h: usize,
    pub scale: f32,
    cov: Vec<f32>,
}

impl Mask {
    pub fn empty(scale: f32) -> Mask {
        Mask { x0: 0, y0: 0, w: 0, h: 0, scale, cov: Vec::new() }
    }

    fn blank(x0: i32, y0: i32, w: usize, h: usize, scale: f32) -> Mask {
        Mask { x0, y0, w, h, scale, cov: vec![0.0; w * h] }
    }

    /// The coverage at device pixel `(x, y)`
    pub fn get(&self, x: i32, y: i32) -> f32 {
        let (lx, ly) = (x - self.x0, y - self.y0);
        if lx < 0 || ly < 0 || lx >= self.w as i32 || ly >= self.h as i32 { 0.0 } else { self.cov[ly as usize * self.w + lx as usize] }
    }

    /// The exact coverage of a path (signed-area accumulation; outlines wound the other way are holes)
    pub fn from_path(path: &Path, scale: f32) -> Mask {
        let (bx0, by0, bx1, by1) = path.bounds();
        if bx1 <= bx0 && by1 <= by0 {
            return Mask::empty(scale);
        }
        let x0 = (bx0 * scale).floor() as i32 - 1;
        let y0 = (by0 * scale).floor() as i32 - 1;
        let w = ((bx1 * scale).ceil() as i32 - x0 + 2).max(2) as usize;
        let h = ((by1 * scale).ceil() as i32 - y0 + 2).max(2) as usize;
        let mut acc = vec![0.0f32; w * h + 2];
        for s in &path.subpaths {
            let n = s.len();
            if n < 3 {
                continue;
            }
            for i in 0..n {
                let a = s[i];
                let b = s[(i + 1) % n];
                let pa = (a.0 * scale - x0 as f32, a.1 * scale - y0 as f32);
                let pb = (b.0 * scale - x0 as f32, b.1 * scale - y0 as f32);
                accumulate_line(&mut acc, w, h, pa, pb);
            }
        }
        let mut m = Mask::blank(x0, y0, w, h, scale);
        for y in 0..h {
            let mut sum = 0.0;
            for x in 0..w {
                sum += acc[y * w + x];
                m.cov[y * w + x] = sum.abs().min(1.0);
            }
        }
        m
    }

    /// A stroke along `points`, `width` px wide with round ends and joins
    pub fn stroke(points: &[P], width: f32, scale: f32) -> Mask {
        Mask::stroke_var(points, &vec![width; points.len()], scale)
    }

    /// A stroke whose width changes along it: `widths[i]` at `points[i]`
    pub fn stroke_var(points: &[P], widths: &[f32], scale: f32) -> Mask {
        if points.is_empty() {
            return Mask::empty(scale);
        }
        let wmax = widths.iter().cloned().fold(0.0f32, f32::max).max(1.0 / scale);
        let pad = wmax / 2.0 + 1.5 / scale;
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let dx0 = ((x0 - pad) * scale).floor() as i32;
        let dy0 = ((y0 - pad) * scale).floor() as i32;
        let dw = (((x1 + pad) * scale).ceil() as i32 - dx0 + 1).max(1) as usize;
        let dh = (((y1 + pad) * scale).ceil() as i32 - dy0 + 1).max(1) as usize;
        let mut m = Mask::blank(dx0, dy0, dw, dh, scale);
        let segs = if points.len() == 1 { 1 } else { points.len() - 1 };
        for i in 0..segs {
            let a = points[i];
            let b = points[(i + 1).min(points.len() - 1)];
            let (wa, wb) = (widths[i] * scale / 2.0, widths[(i + 1).min(points.len() - 1)] * scale / 2.0);
            let (ax, ay, bx, by) = (a.0 * scale, a.1 * scale, b.0 * scale, b.1 * scale);
            let (sx, sy) = (bx - ax, by - ay);
            let l2 = (sx * sx + sy * sy).max(1e-9);
            let r = wa.max(wb) + 1.5;
            let xa = ((ax.min(bx) - r).floor() as i32 - dx0).max(0);
            let xb = ((ax.max(bx) + r).ceil() as i32 - dx0).min(dw as i32 - 1);
            let ya = ((ay.min(by) - r).floor() as i32 - dy0).max(0);
            let yb = ((ay.max(by) + r).ceil() as i32 - dy0).min(dh as i32 - 1);
            for yy in ya..=yb {
                for xx in xa..=xb {
                    let (px, py) = ((xx + dx0) as f32 + 0.5, (yy + dy0) as f32 + 0.5);
                    let t = (((px - ax) * sx + (py - ay) * sy) / l2).clamp(0.0, 1.0);
                    let d = (px - ax - sx * t).hypot(py - ay - sy * t);
                    let rad = lerp(wa, wb, t);
                    let eff = rad.max(0.5);
                    let cov = (0.5 - (d - eff)).clamp(0.0, 1.0) * (rad / eff).min(1.0);
                    let cell = &mut m.cov[yy as usize * dw + xx as usize];
                    if cov > *cell {
                        *cell = cov;
                    }
                }
            }
        }
        m
    }

    fn grown(&self, pad: usize) -> Mask {
        let mut out = Mask::blank(self.x0 - pad as i32, self.y0 - pad as i32, self.w + 2 * pad, self.h + 2 * pad, self.scale);
        for y in 0..self.h {
            let dst = (y + pad) * out.w + pad;
            out.cov[dst..dst + self.w].copy_from_slice(&self.cov[y * self.w..(y + 1) * self.w]);
        }
        out
    }

    /// The mask blurred by about `radius` px (logical) on each side: its edge becomes a ramp that a [`Relief`] lights
    pub fn blurred(&self, radius: f32) -> Mask {
        let rd = radius * self.scale;
        let half = ((rd / 2.0).round() as usize).max(1);
        let mut m = self.grown(2 * half + 2);
        for _ in 0..2 {
            box_blur(&mut m.cov, m.w, m.h, half);
        }
        m
    }

    /// The mask moved by (`dx`, `dy`) logical px
    pub fn translated(&self, dx: f32, dy: f32) -> Mask {
        let mut m = self.clone();
        m.x0 += (dx * self.scale).round() as i32;
        m.y0 += (dy * self.scale).round() as i32;
        m
    }

    /// Every coverage times `k`
    pub fn times(&self, k: f32) -> Mask {
        let mut m = self.clone();
        for v in &mut m.cov {
            *v *= k;
        }
        m
    }

    fn zip(&self, o: &Mask, whole: bool, f: &dyn Fn(f32, f32) -> f32) -> Mask {
        if self.w == 0 {
            return if whole { o.clone() } else { Mask::empty(self.scale) };
        }
        let (x0, y0, x1, y1) = if whole && o.w > 0 {
            (self.x0.min(o.x0), self.y0.min(o.y0), (self.x0 + self.w as i32).max(o.x0 + o.w as i32), (self.y0 + self.h as i32).max(o.y0 + o.h as i32))
        } else {
            (self.x0, self.y0, self.x0 + self.w as i32, self.y0 + self.h as i32)
        };
        let mut m = Mask::blank(x0, y0, (x1 - x0) as usize, (y1 - y0) as usize, self.scale);
        for y in y0..y1 {
            for x in x0..x1 {
                m.cov[(y - y0) as usize * m.w + (x - x0) as usize] = f(self.get(x, y), o.get(x, y));
            }
        }
        m
    }

    /// Where either covers
    pub fn union(&self, o: &Mask) -> Mask {
        self.zip(o, true, &|a, b| a.max(b))
    }

    /// Where both cover
    pub fn intersect(&self, o: &Mask) -> Mask {
        self.zip(o, false, &|a, b| a * b)
    }

    /// Where this covers and `o` does not
    pub fn minus(&self, o: &Mask) -> Mask {
        self.zip(o, false, &|a, b| a * (1.0 - b))
    }

    /// The box of the mask in logical px: (x0, y0, x1, y1)
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let s = self.scale;
        (self.x0 as f32 / s, self.y0 as f32 / s, (self.x0 + self.w as i32) as f32 / s, (self.y0 + self.h as i32) as f32 / s)
    }

    /// The mask of a path, shorthand
    pub fn of(path: &Path, layer: &Layer) -> Mask {
        Mask::from_path(path, layer.scale)
    }
}

fn accumulate_line(a: &mut [f32], w: usize, h: usize, p0: P, p1: P) {
    if (p0.1 - p1.1).abs() < 1e-9 {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 { (1.0f32, p0, p1) } else { (-1.0f32, p1, p0) };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let mut x = p0.0;
    let y0 = p0.1.max(0.0) as usize;
    if p0.1 < 0.0 {
        x -= p0.1 * dxdy;
    }
    let yend = (p1.1.ceil().max(0.0) as usize).min(h);
    for y in y0..yend {
        let ls = y * w;
        let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(p0.1);
        let xnext = x + dxdy * dy;
        let d = dy * dir;
        let (xa, xb) = if x < xnext { (x, xnext) } else { (xnext, x) };
        let xa = xa.clamp(0.0, (w - 2) as f32);
        let xb = xb.clamp(0.0, (w - 2) as f32);
        let x0f = xa.floor();
        let x0i = x0f as usize;
        let x1c = xb.ceil();
        let x1i = x1c as usize;
        if x1i <= x0i + 1 {
            let xmf = 0.5 * (xa + xb) - x0f;
            a[ls + x0i] += d - d * xmf;
            a[ls + x0i + 1] += d * xmf;
        } else {
            let s = 1.0 / (xb - xa);
            let x0fr = xa - x0f;
            let a0 = 0.5 * s * (1.0 - x0fr) * (1.0 - x0fr);
            let x1fr = xb - x1c + 1.0;
            let am = 0.5 * s * x1fr * x1fr;
            a[ls + x0i] += d * a0;
            if x1i == x0i + 2 {
                a[ls + x0i + 1] += d * (1.0 - a0 - am);
            } else {
                let a1 = s * (1.5 - x0fr);
                a[ls + x0i + 1] += d * (a1 - a0);
                for xi in x0i + 2..x1i - 1 {
                    a[ls + xi] += d * s;
                }
                let a2 = a1 + (x1i - x0i - 3) as f32 * s;
                a[ls + x1i - 1] += d * (1.0 - a2 - am);
            }
            a[ls + x1i] += d * am;
        }
        x = xnext;
    }
}

fn box_blur(buf: &mut [f32], w: usize, h: usize, r: usize) {
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut tmp = vec![0.0f32; w.max(h)];
    for y in 0..h {
        let row = &mut buf[y * w..(y + 1) * w];
        let mut sum: f32 = row[..r.min(w)].iter().sum();
        for x in 0..w {
            if x + r < w {
                sum += row[x + r];
            }
            tmp[x] = sum * norm;
            if x >= r {
                sum -= row[x - r];
            }
        }
        row.copy_from_slice(&tmp[..w]);
    }
    for x in 0..w {
        let mut sum = 0.0;
        for y in 0..r.min(h) {
            sum += buf[y * w + x];
        }
        for y in 0..h {
            if y + r < h {
                sum += buf[(y + r) * w + x];
            }
            tmp[y] = sum * norm;
            if y >= r {
                sum -= buf[(y - r) * w + x];
            }
        }
        for y in 0..h {
            buf[y * w + x] = tmp[y];
        }
    }
}

// ---- the layer -------------------------------------------------------------------------------------------------

/// A drawing surface for the instruments: premultiplied colour at `scale` device pixels per logical pixel
pub struct Layer {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    dw: usize,
    dh: usize,
    px: Vec<[f32; 4]>,
}

impl Layer {
    pub fn new(w: f32, h: f32, scale: f32) -> Layer {
        let dw = (w * scale).ceil().max(1.0) as usize;
        let dh = (h * scale).ceil().max(1.0) as usize;
        Layer { w, h, scale, dw, dh, px: vec![[0.0; 4]; dw * dh] }
    }

    fn over(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if x < 0 || y < 0 || x >= self.dw as i32 || y >= self.dh as i32 {
            return;
        }
        let a = c.a * cov;
        if a <= 0.0 {
            return;
        }
        let p = &mut self.px[y as usize * self.dw + x as usize];
        let k = 1.0 - a;
        p[0] = c.r * a + p[0] * k;
        p[1] = c.g * a + p[1] * k;
        p[2] = c.b * a + p[2] * k;
        p[3] = a + p[3] * k;
    }

    /// The straight colour already drawn at device pixel `(x, y)` (what is under, for tints), black if nothing
    pub fn under(&self, x: i32, y: i32) -> Rgba {
        if x < 0 || y < 0 || x >= self.dw as i32 || y >= self.dh as i32 {
            return Rgba::alpha(0, 0, 0, 0);
        }
        let p = self.px[y as usize * self.dw + x as usize];
        if p[3] <= 0.0 { Rgba::alpha(0, 0, 0, 0) } else { Rgba { r: p[0] / p[3], g: p[1] / p[3], b: p[2] / p[3], a: p[3] } }
    }

    /// Paints the mask with `paint(x, y)`, called at each pixel's centre in logical px
    pub fn fill(&mut self, mask: &Mask, paint: &dyn Fn(f32, f32) -> Rgba) {
        let s = self.scale;
        for y in 0..mask.h {
            for x in 0..mask.w {
                let cov = mask.cov[y * mask.w + x];
                if cov < 0.003 {
                    continue;
                }
                let (dx, dy) = (x as i32 + mask.x0, y as i32 + mask.y0);
                let c = paint((dx as f32 + 0.5) / s, (dy as f32 + 0.5) / s);
                self.over(dx, dy, c, cov);
            }
        }
    }

    /// Paints the mask in one colour
    pub fn fill_color(&mut self, mask: &Mask, color: Rgba) {
        self.fill(mask, &|_, _| color);
    }

    /// Paints a path in one colour
    pub fn fill_path(&mut self, path: &Path, color: Rgba) {
        let m = Mask::from_path(path, self.scale);
        self.fill_color(&m, color);
    }

    /// A line `width` px wide with round ends
    pub fn line(&mut self, a: P, b: P, width: f32, color: Rgba) {
        let m = Mask::stroke(&[a, b], width, self.scale);
        self.fill_color(&m, color);
    }

    /// A polyline `width` px wide
    pub fn polyline(&mut self, pts: &[P], width: f32, color: Rgba) {
        let m = Mask::stroke(pts, width, self.scale);
        self.fill_color(&m, color);
    }

    /// The outline of a path, `width` px wide, drawn on its edge
    pub fn outline(&mut self, path: &Path, width: f32, color: Rgba) {
        let outer = Mask::from_path(&path.offset(width / 2.0), self.scale);
        let inner = Mask::from_path(&path.offset(-width / 2.0), self.scale);
        self.fill_color(&outer.minus(&inner), color);
    }

    /// A soft shadow of `mask`, moved by (`dx`, `dy`), blurred by `blur` px, of strength `alpha`
    pub fn drop_shadow(&mut self, mask: &Mask, dx: f32, dy: f32, blur: f32, alpha: f32) {
        let sh = mask.translated(dx, dy).blurred(blur);
        self.fill_color(&sh, Rgba { r: 0.0, g: 0.0, b: 0.0, a: alpha });
    }

    fn bgra(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            data.extend_from_slice(&[q(p[2]), q(p[1]), q(p[0]), q(p[3])]);
        }
        data
    }

    /// The layer as a canvas (of the layer's scale)
    pub fn to_canvas(&self) -> Canvas {
        let mut c = Canvas::new(self.w, self.h, self.scale);
        c.draw_bgra_premultiplied(&self.bgra(), self.dw, self.dh);
        c
    }

    /// Draws the layer over `c` with its top-left corner at logical `(x, y)`; `c` must be at the layer's scale
    pub fn draw_on(&self, c: &mut Canvas, x: f32, y: f32) {
        c.composite(&self.to_canvas(), x, y);
    }
}

// ---- light, relief, gloss ---------------------------------------------------------------------------------------

/// The surface's shape as light sees it: height fields made by blurring the mask, so the edge bevels and a broad one
/// rounds the whole piece. Each field: (blur radius px, edge slope: 1 is a 45 degree bevel)
pub struct Relief {
    fields: Vec<(Mask, f32, f32)>,
    /// How much the edges are darkened (the ambient light that does not reach a bevel's foot), 0 to 1
    pub ao: f32,
}

impl Relief {
    pub fn new(mask: &Mask, fields: &[(f32, f32)]) -> Relief {
        Relief { fields: fields.iter().map(|&(r, k)| (mask.blurred(r), r * mask.scale, k)).collect(), ao: 0.3 }
    }

    pub fn flat(mask: &Mask) -> Relief {
        Relief { fields: vec![(mask.clone(), 1.0, 0.0)], ao: 0.0 }
    }

    pub fn with_ao(mut self, ao: f32) -> Relief {
        self.ao = ao;
        self
    }

    fn normal(&self, x: i32, y: i32) -> (f32, f32, f32) {
        let (mut sx, mut sy) = (0.0, 0.0);
        for (m, r, k) in &self.fields {
            let gx = (m.get(x + 1, y) - m.get(x - 1, y)) * 0.5;
            let gy = (m.get(x, y + 1) - m.get(x, y - 1)) * 0.5;
            sx -= gx * r * k;
            sy -= gy * r * k;
        }
        let l = (sx * sx + sy * sy + 1.0).sqrt();
        (sx / l, sy / l, 1.0 / l)
    }

    fn inside(&self, x: i32, y: i32) -> f32 {
        self.fields.first().map_or(1.0, |f| f.0.get(x, y))
    }
}

/// How a surface answers the light
#[derive(Clone, Copy, Debug)]
pub struct Gloss {
    /// How much the bevels' lighting changes the colour (0 flat, 1 normal)
    pub diffuse: f32,
    /// The sharp highlight's strength and its tightness (a higher `shin` is a tighter one)
    pub spec: f32,
    pub shin: f32,
    /// The room reflected in it, 0 to 1 (a softbox up left, a dark horizon, the floor)
    pub env: f32,
    /// A broad diagonal glare across the whole piece, 0 to 1
    pub sheen: f32,
    /// A metal takes its colour from the reflected room alone
    pub metal: bool,
    /// How much a flat piece reflects a gradient of the room anyway (a curve it would not have), 0 to 1.5
    pub curve: f32,
}

impl Gloss {
    pub const MATTE: Gloss = Gloss { diffuse: 0.85, spec: 0.0, shin: 8.0, env: 0.0, sheen: 0.0, metal: false, curve: 0.0 };
    pub const SATIN: Gloss = Gloss { diffuse: 0.9, spec: 0.12, shin: 14.0, env: 0.05, sheen: 0.05, metal: false, curve: 0.0 };
    pub const GLOSS: Gloss = Gloss { diffuse: 0.9, spec: 0.5, shin: 60.0, env: 0.30, sheen: 0.20, metal: false, curve: 0.5 };
    pub const MIRROR: Gloss = Gloss { diffuse: 0.7, spec: 0.8, shin: 120.0, env: 0.55, sheen: 0.32, metal: false, curve: 0.9 };
    pub const METAL: Gloss = Gloss { diffuse: 0.5, spec: 0.5, shin: 90.0, env: 1.0, sheen: 0.0, metal: true, curve: 1.1 };

    pub fn with_sheen(mut self, s: f32) -> Gloss {
        self.sheen = s;
        self
    }

    pub fn with_curve(mut self, c: f32) -> Gloss {
        self.curve = c;
        self
    }
}

/// The room a shiny surface mirrors: `up` is how far the reflected ray points up (-1 down, 1 up), `side` left (-1) to
/// right (1). A bright sky, a dark horizon, a lighter floor, a big softbox up left and a small one right
fn studio(side: f32, up: f32) -> f32 {
    let mut v = 0.30 + 0.38 * smooth(up, -0.15, 0.7) + 0.12 * smooth(-up, 0.1, 0.9);
    v -= 0.26 * (-((up + 0.02) / 0.14).powi(2)).exp();
    v += 0.95 * (-(((side + 0.45) / 0.35).powi(2) + ((up - 0.5) / 0.28).powi(2))).exp();
    v += 0.5 * (-(((side - 0.62) / 0.18).powi(2) + ((up - 0.3) / 0.4).powi(2))).exp();
    v.clamp(0.0, 1.4)
}

/// Light from the upper left, a little toward the viewer
fn light_dir() -> (f32, f32, f32) {
    let (x, y, z) = (-0.5f32, -0.6f32, 0.62f32);
    let l = (x * x + y * y + z * z).sqrt();
    (x / l, y / l, z / l)
}

/// Paints `mask` with `base(x, y)` lit through `relief` and `gloss`
pub fn shade_surface(layer: &mut Layer, mask: &Mask, relief: &Relief, gloss: Gloss, base: &dyn Fn(f32, f32) -> Rgba) {
    let s = layer.scale;
    let l = light_dir();
    let hv = {
        let (x, y, z) = (l.0, l.1, l.2 + 1.0);
        let n = (x * x + y * y + z * z).sqrt();
        (x / n, y / n, z / n)
    };
    let (bx0, by0, bx1, by1) = mask.bounds();
    let diag = ((bx1 - bx0) + (by1 - by0)).max(1.0);
    for y in 0..mask.h {
        for x in 0..mask.w {
            let cov = mask.cov[y * mask.w + x];
            if cov < 0.003 {
                continue;
            }
            let (dx, dy) = (x as i32 + mask.x0, y as i32 + mask.y0);
            let (lx, ly) = ((dx as f32 + 0.5) / s, (dy as f32 + 0.5) / s);
            let col = base(lx, ly);
            let n = relief.normal(dx, dy);
            let ndl = (n.0 * l.0 + n.1 * l.1 + n.2 * l.2).max(0.0);
            let lum = 1.0 + gloss.diffuse * (ndl / l.2 - 1.0) * 0.75;
            let ao = 1.0 - relief.ao * (1.0 - relief.inside(dx, dy)).powi(2) * 2.0;
            let ndh = (n.0 * hv.0 + n.1 * hv.1 + n.2 * hv.2).max(0.0);
            let spec = ndh.powf(gloss.shin) * gloss.spec;
            // the reflected ray
            let t = ((lx - bx0) + (ly - by0)) / diag;
            let curve_y = (ly - by0) / (by1 - by0).max(1.0) - 0.5;
            let curve_x = (lx - bx0) / (bx1 - bx0).max(1.0) - 0.5;
            let (rx, ry) = (2.0 * n.0 * n.2 + curve_x * gloss.curve * 0.6, 2.0 * n.1 * n.2 + curve_y * gloss.curve);
            let env = studio(rx, -ry);
            let mut out;
            if gloss.metal {
                let k = (0.10 + gloss.env * 1.05 * env) * (0.55 + 0.45 * lum) * ao;
                out = scale_rgb(col, k);
                out = add_rgb(out, spec * 0.8);
            } else {
                out = scale_rgb(col, lum * ao);
                // a dielectric reflects more at a grazing angle
                let fres = 0.25 + 0.75 * (1.0 - n.2).powf(0.6);
                let e = gloss.env * fres * (env - 0.28).max(0.0);
                out = add_rgb(out, e + spec);
                out = add_rgb(out, gloss.sheen * 0.35 * ((-((t - 0.28) / 0.09).powi(2)).exp() + 0.45 * (-((t - 0.62) / 0.05).powi(2)).exp()));
            }
            layer.over(dx, dy, with_alpha(out, col.a), cov);
        }
    }
}

// ---- wood ------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Alder,
    Ash,
    Maple,
    Mahogany,
    Rosewood,
    Ebony,
    Spruce,
    Walnut,
    Basswood,
}

/// The figure of the wood
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Plain,
    /// Tiger stripes across the grain that shift with the light
    Flame,
    /// Bubbled quilting
    Quilt,
    /// Small dark eyes
    Birdseye,
}

#[derive(Clone, Copy, Debug)]
pub struct Wood {
    pub species: Species,
    pub figure: Figure,
    /// The grain's direction in degrees (0 runs along x, 90 along y)
    pub angle: f32,
    /// 1 is natural (a ring every few px); bigger is a coarser grain
    pub scale: f32,
    pub seed: u32,
    /// A dye over the wood (0xRRGGBB), blended by `dye_amount`
    pub dye: Option<u32>,
    pub dye_amount: f32,
}

impl Wood {
    pub fn new(species: Species) -> Wood {
        Wood { species, figure: Figure::Plain, angle: 0.0, scale: 1.0, seed: 1, dye: None, dye_amount: 0.0 }
    }

    pub fn figure(mut self, f: Figure) -> Wood {
        self.figure = f;
        self
    }

    pub fn angle(mut self, a: f32) -> Wood {
        self.angle = a;
        self
    }

    pub fn scale(mut self, s: f32) -> Wood {
        self.scale = s;
        self
    }

    pub fn seed(mut self, s: u32) -> Wood {
        self.seed = s;
        self
    }

    pub fn dyed(mut self, color: u32, amount: f32) -> Wood {
        self.dye = Some(color);
        self.dye_amount = amount;
        self
    }
}

struct Grain {
    light: u32,
    dark: u32,
    freq: f32,
    ring: f32,
    warp: f32,
    cath: f32,
    fiber: f32,
    pores: f32,
    pore_freq: f32,
    streak: f32,
}

fn grain_of(s: Species) -> Grain {
    match s {
        Species::Alder => Grain { light: 0xd2ab78, dark: 0xa4733f, freq: 0.20, ring: 0.55, warp: 22.0, cath: 14.0, fiber: 0.16, pores: 0.10, pore_freq: 2.8, streak: 0.0 },
        Species::Ash => Grain { light: 0xe6d3a6, dark: 0xb28a52, freq: 0.17, ring: 0.62, warp: 26.0, cath: 20.0, fiber: 0.18, pores: 0.34, pore_freq: 3.4, streak: 0.0 },
        Species::Maple => Grain { light: 0xf0dcae, dark: 0xcdae6c, freq: 0.34, ring: 0.28, warp: 8.0, cath: 5.0, fiber: 0.10, pores: 0.03, pore_freq: 4.0, streak: 0.0 },
        Species::Mahogany => Grain { light: 0x965640, dark: 0x5c2c1f, freq: 0.22, ring: 0.30, warp: 14.0, cath: 6.0, fiber: 0.30, pores: 0.16, pore_freq: 3.0, streak: 0.5 },
        Species::Rosewood => Grain { light: 0x56301f, dark: 0x1c0d09, freq: 0.15, ring: 0.18, warp: 12.0, cath: 3.0, fiber: 0.35, pores: 0.20, pore_freq: 2.2, streak: 1.0 },
        Species::Ebony => Grain { light: 0x2a2421, dark: 0x0e0c0b, freq: 0.28, ring: 0.10, warp: 6.0, cath: 0.0, fiber: 0.35, pores: 0.04, pore_freq: 2.0, streak: 0.8 },
        Species::Spruce => Grain { light: 0xead8a8, dark: 0xc6a266, freq: 0.9, ring: 0.45, warp: 3.0, cath: 0.0, fiber: 0.10, pores: 0.0, pore_freq: 4.0, streak: 0.0 },
        Species::Walnut => Grain { light: 0x735238, dark: 0x3a2417, freq: 0.20, ring: 0.45, warp: 18.0, cath: 10.0, fiber: 0.28, pores: 0.12, pore_freq: 3.0, streak: 0.6 },
        Species::Basswood => Grain { light: 0xe9d6ab, dark: 0xd1b784, freq: 0.20, ring: 0.18, warp: 12.0, cath: 4.0, fiber: 0.08, pores: 0.0, pore_freq: 3.0, streak: 0.0 },
    }
}

/// The colour of `wood` at each point: the function paints grain, rings, pores and figure
pub fn wood_fn(w: Wood) -> impl Fn(f32, f32) -> Rgba {
    let g = grain_of(w.species);
    let (sa, ca) = w.angle.to_radians().sin_cos();
    let (light, dark) = (rgb(g.light), rgb(g.dark));
    let sc = w.scale.max(0.05);
    let seed = w.seed;
    move |x, y| {
        let u = (x * ca + y * sa) / sc;
        let v = (-x * sa + y * ca) / sc;
        let warp = (fbm(u * 0.011, v * 0.045, seed, 3) - 0.5) * g.warp;
        let cath = g.cath * ((u * 0.0075 + seed as f32).sin() * 0.7 + (v * 0.021).sin() * 0.3);
        let ph = (v + warp + cath) * g.freq + seed as f32 * 0.37;
        let t = ph - ph.floor();
        let ring = t.powf(2.4) * g.ring;
        let fine = vnoise(u * 0.11, v * 5.5, seed + 7) - 0.5;
        let mid = vnoise(u * 0.035, v * 1.3, seed + 3) - 0.5;
        let mut d = ring + fine * g.fiber + mid * g.fiber * 0.7;
        if g.pores > 0.0 {
            let p = vnoise(u * 0.55, v * g.pore_freq, seed + 9);
            d += smooth(p, 0.72, 0.9) * g.pores;
        }
        if g.streak > 0.0 {
            let st = vnoise(u * 0.02, v * 1.1, seed + 13);
            d += (smooth(st, 0.55, 0.85) - 0.3) * 0.5 * g.streak;
        }
        let blotch = fbm(x * 0.01, y * 0.01, seed + 21, 2) - 0.5;
        d += blotch * 0.16;
        let mut col = mix(light, dark, d.clamp(0.0, 1.0));
        let mut lum = 1.0;
        match w.figure {
            Figure::Plain => {}
            Figure::Flame => {
                let wob = fbm(u * 0.025, v * 0.13, seed + 31, 3);
                let b = ((u * 0.085 + wob * 9.0).sin() * 0.5 + 0.5).powf(1.5);
                lum += (b - 0.45) * 0.52;
            }
            Figure::Quilt => {
                let q = fbm(u * 0.065, v * 0.065, seed + 41, 3);
                lum += (q * 22.0).sin() * 0.14;
            }
            Figure::Birdseye => {
                let e = vnoise(u * 0.35, v * 0.35, seed + 51);
                let eye = smooth(e, 0.80, 0.97);
                col = mix(col, dark, eye * 0.8);
                lum += (vnoise(u * 0.7, v * 0.7, seed + 52) - 0.5) * 0.1;
            }
        }
        if let Some(dye) = w.dye {
            col = mix(col, scale_rgb(rgb(dye), 0.55 + 0.9 * luma(col)), w.dye_amount);
        }
        scale_rgb(col, lum)
    }
}

fn luma(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

// ---- finishes --------------------------------------------------------------------------------------------------

/// The coat over a body's wood
#[derive(Clone, Copy, Debug)]
pub enum Coat {
    /// Clear lacquer: the wood as it is, a little amber (`amber`, 0 to 1)
    Natural { amber: f32 },
    /// Burst: the wood (or `inner`, a tint over it) in the middle, `mid` then `outer` toward the edge, over a `width`
    /// px band (a two-tone burst has `mid == outer`)
    Sunburst { inner: Option<u32>, mid: u32, outer: u32, width: f32 },
    /// A transparent colour: the grain shows through (`amount` 0 to 1)
    Translucent { tint: u32, amount: f32 },
    /// Solid nitrocellulose colour with a faint orange peel
    Solid { color: u32 },
    /// Metallic paint with flake
    Metallic { color: u32, flake: f32 },
}

/// A body's whole surface: its wood, the coat, the gloss, the age (`wear`, 0 new to 1 well worn: edges worn to the
/// wood, scratches, checking, dirt and yellowing) and its relief (`bevel`: the contour's rolled edge in px; `belly`: the
/// broad rounding in px, 0 for none)
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub wood: Wood,
    pub coat: Coat,
    pub gloss: Gloss,
    pub wear: f32,
    pub bevel: f32,
    pub belly: f32,
}

impl Surface {
    pub fn new(wood: Wood, coat: Coat) -> Surface {
        Surface { wood, coat, gloss: Gloss::GLOSS, wear: 0.0, bevel: 3.5, belly: 26.0 }
    }

    pub fn worn(mut self, wear: f32) -> Surface {
        self.wear = wear;
        self
    }

    pub fn gloss(mut self, g: Gloss) -> Surface {
        self.gloss = g;
        self
    }

    pub fn relief(mut self, bevel: f32, belly: f32) -> Surface {
        self.bevel = bevel;
        self.belly = belly;
        self
    }
}

/// Paints a body (or any wooden piece) over `mask` with the surface's wood, coat, wear and light
pub fn paint_surface(layer: &mut Layer, mask: &Mask, s: &Surface) {
    let sc = layer.scale;
    let wood = wood_fn(s.wood);
    let burst_w = match s.coat {
        Coat::Sunburst { width, .. } => width,
        _ => 8.0,
    };
    let edge = mask.blurred(burst_w);
    let near = mask.blurred(5.0);
    let edge_of = move |m: &Mask, x: f32, y: f32| -> f32 {
        let h = m.get((x * sc).floor() as i32, (y * sc).floor() as i32);
        (1.0 - (h - 0.5) * 2.0).clamp(0.0, 1.0)
    };
    let (coat, wear, seed) = (s.coat, s.wear, s.wood.seed);
    let base = move |x: f32, y: f32| -> Rgba {
        let wd = wood(x, y);
        let mut col = match coat {
            Coat::Natural { amber } => mix(wd, mix(wd, rgb(0xd29a3c), 0.5), amber),
            Coat::Sunburst { inner, mid, outer, .. } => {
                let e = edge_of(&edge, x, y);
                let mut c = match inner {
                    Some(t) => mix(wd, scale_rgb(rgb(t), 0.7 + 0.5 * luma(wd)), 0.6),
                    None => mix(wd, rgb(0xd29a3c), 0.28),
                };
                let m = smooth(e, 0.04, 0.62);
                c = mix(c, scale_rgb(rgb(mid), 0.55 + 0.7 * luma(wd)), m * 0.9);
                let o = smooth(e, 0.55, 0.98);
                mix(c, scale_rgb(rgb(outer), 0.4 + 0.9 * luma(wd)), o * 0.97)
            }
            Coat::Translucent { tint, amount } => {
                let t = rgb(tint);
                let k = 0.3 + 0.9 * luma(wd);
                mix(wd, Rgba { r: t.r * k, g: t.g * k, b: t.b * k, a: 1.0 }, amount)
            }
            Coat::Solid { color } => {
                let peel = fbm(x * 1.7, y * 1.7, seed + 5, 2) - 0.5;
                scale_rgb(rgb(color), 1.0 + peel * 0.035)
            }
            Coat::Metallic { color, flake } => {
                let c = rgb(color);
                let f = hash2((x * 1.4) as i32, (y * 1.4) as i32, seed + 3);
                let sparkle = if f > 0.93 { (f - 0.93) * 8.0 * flake } else { 0.0 };
                let cloud = fbm(x * 0.2, y * 0.2, seed + 9, 2) - 0.5;
                add_rgb(scale_rgb(c, 1.0 + cloud * 0.12 * flake), sparkle * 0.7)
            }
        };
        if wear > 0.0 {
            let e = edge_of(&near, x, y);
            let patch = fbm(x * 0.09, y * 0.09, seed + 61, 3);
            let nick = vnoise(x * 0.9, y * 0.9, seed + 62);
            // the paint worn through to the wood at the edges and where the arm and the belt rub
            let rub = (e.powf(1.4) * 0.9 + (patch - 0.5) * 0.8 + (nick - 0.5) * 0.25) * wear;
            let bare = smooth(rub, 0.42, 0.52);
            let raw = scale_rgb(mix(wd, rgb(0xb98f5a), 0.25), 0.9);
            // yellowing of the coat, dirt along the edges
            let yellow = mix(rgb(0xd7a548), col, 1.0 - 0.28 * wear);
            col = mix(yellow, scale_rgb(yellow, 0.72), e * wear * 0.6);
            // checking: hairline cracks in the lacquer
            let ck = (vnoise(x * 0.14, y * 0.14, seed + 63) - 0.5).abs();
            let ck2 = (vnoise(x * 0.31 + 9.0, y * 0.05, seed + 64) - 0.5).abs();
            let crack = (smooth(0.012 - ck.min(ck2), 0.0, 0.012)) * 0.35 * wear;
            col = scale_rgb(col, 1.0 - crack);
            // light scratches
            let sc2 = vnoise(x * 0.04 + y * 0.5, y * 0.06 - x * 0.45, seed + 65);
            col = add_rgb(col, smooth(sc2, 0.88, 0.95) * 0.10 * wear);
            col = mix(col, raw, bare * 0.85);
        }
        col
    };
    let mut relief_fields = vec![(s.bevel, 1.0)];
    if s.belly > 0.0 {
        relief_fields.push((s.belly, 0.2));
    }
    let relief = Relief::new(mask, &relief_fields).with_ao(0.28);
    let mut gloss = s.gloss;
    gloss.spec *= 1.0 - 0.6 * s.wear;
    gloss.env *= 1.0 - 0.6 * s.wear;
    gloss.sheen *= 1.0 - 0.6 * s.wear;
    shade_surface(layer, mask, &relief, gloss, &base);
}

/// A piece of bare or clear-coated wood (a neck, a fretboard, a key-slip): `wood` over the mask with a rolled edge
pub fn paint_wood(layer: &mut Layer, mask: &Mask, wood: Wood, gloss: Gloss, bevel: f32) {
    let f = wood_fn(wood);
    let relief = Relief::new(mask, &[(bevel, 1.1)]).with_ao(0.2);
    shade_surface(layer, mask, &relief, gloss, &f);
}

// ---- metals, lacquer, plastics ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metal {
    Chrome,
    Nickel,
    Brass,
    Gold,
    /// Satin steel, as on a bridge's saddles
    Steel,
    BlackChrome,
    /// Chrome gone dull and spotted, aged hardware
    Aged,
}

impl Metal {
    fn tint(self) -> Rgba {
        match self {
            Metal::Chrome => rgb(0xe6ebf0),
            Metal::Nickel => rgb(0xcfcbc0),
            Metal::Brass => rgb(0xe0b05a),
            Metal::Gold => rgb(0xe9c24a),
            Metal::Steel => rgb(0xb4b8bc),
            Metal::BlackChrome => rgb(0x5a5c60),
            Metal::Aged => rgb(0xb9b5a8),
        }
    }

    fn gloss(self) -> Gloss {
        match self {
            Metal::Steel => Gloss { env: 0.7, spec: 0.25, shin: 40.0, ..Gloss::METAL },
            Metal::Aged => Gloss { env: 0.62, spec: 0.2, shin: 30.0, ..Gloss::METAL },
            Metal::Brass | Metal::Gold => Gloss { env: 0.95, ..Gloss::METAL },
            _ => Gloss::METAL,
        }
    }
}

/// Polished metal over `mask`: its colour is the reflected room, bent by a rolled edge of `bevel` px (a piece's
/// roundness: a big bevel looks like a tube or a dome)
pub fn metal(layer: &mut Layer, mask: &Mask, m: Metal, bevel: f32) {
    metal_with(layer, mask, m, bevel, 1.3, Gloss::METAL.curve);
}

/// [`metal`] with the edge's slope and how much a flat piece reflects a gradient of the room
pub fn metal_with(layer: &mut Layer, mask: &Mask, m: Metal, bevel: f32, slope: f32, curve: f32) {
    let relief = Relief::new(mask, &[(bevel, slope)]).with_ao(0.12);
    let tint = m.tint();
    let gloss = m.gloss().with_curve(curve);
    let aged = m == Metal::Aged;
    let steel = m == Metal::Steel;
    let sc = layer.scale;
    let base = move |x: f32, y: f32| -> Rgba {
        let mut c = tint;
        if aged {
            let spot = fbm(x * 0.8, y * 0.8, 5, 3);
            c = scale_rgb(mix(c, rgb(0x7c6f55), smooth(spot, 0.55, 0.8) * 0.8), 0.9);
        }
        if steel {
            let streak = vnoise(x * 0.08, y * 3.0, 11) - 0.5;
            c = scale_rgb(c, 1.0 + streak * 0.14);
        }
        let _ = sc;
        c
    };
    shade_surface(layer, mask, &relief, gloss, &base);
}

/// Piano black lacquer over `mask`: a deep black that mirrors the room, with a rolled edge and a broad belly
pub fn lacquer(layer: &mut Layer, mask: &Mask, color: u32, bevel: f32, belly: f32) {
    let relief = Relief::new(mask, &[(bevel, 1.0), (belly.max(1.0), 0.28)]).with_ao(0.15);
    let c = rgb(color);
    shade_surface(layer, mask, &relief, Gloss::MIRROR, &move |x, y| {
        let r = fbm(x * 0.7, y * 0.7, 2, 2) - 0.5;
        scale_rgb(c, 1.0 + r * 0.03)
    });
}

/// Moulded plastic over `mask`: a smooth colour with a soft highlight and a rolled edge
pub fn plastic(layer: &mut Layer, mask: &Mask, color: u32, bevel: f32, gloss: Gloss) {
    let relief = Relief::new(mask, &[(bevel, 1.0)]).with_ao(0.2);
    let c = rgb(color);
    shade_surface(layer, mask, &relief, gloss, &move |x, y| scale_rgb(c, 1.0 + (vnoise(x * 1.9, y * 1.9, 4) - 0.5) * 0.025));
}

/// Tolex (pebbled vinyl) over `mask`: a fine leathery grain, black or any colour, a rolled edge and a faint sheen
pub fn tolex_cover(layer: &mut Layer, mask: &Mask, color: u32, bevel: f32) {
    let relief = Relief::new(mask, &[(bevel, 0.9)]).with_ao(0.25);
    let c = rgb(color);
    shade_surface(layer, mask, &relief, Gloss { spec: 0.22, shin: 25.0, env: 0.1, ..Gloss::SATIN }, &move |x, y| {
        let a = vnoise(x * 2.1, y * 2.1, 17);
        let b = vnoise(x * 4.3 + 3.0, y * 4.3, 18);
        scale_rgb(c, 0.88 + 0.28 * (a * 0.6 + b * 0.4))
    });
}

/// Tortoiseshell over `mask`: translucent amber with dark mottling, as celluloid pickguards have
pub fn tortoiseshell(layer: &mut Layer, mask: &Mask, seed: u32) {
    let relief = Relief::new(mask, &[(1.6, 1.0)]).with_ao(0.2);
    shade_surface(layer, mask, &relief, Gloss { spec: 0.35, shin: 50.0, env: 0.15, ..Gloss::SATIN }, &move |x, y| {
        let a = fbm(x * 0.05, y * 0.07, seed, 3);
        let b = fbm(x * 0.11 + 7.0, y * 0.09, seed + 1, 3);
        let amber = mix(rgb(0xe0a53a), rgb(0x9a4a14), smooth(b, 0.35, 0.7));
        let blot = smooth(a, 0.46, 0.60);
        let dark = mix(amber, rgb(0x2a1308), blot * 0.92);
        let speck = smooth(fbm(x * 0.4, y * 0.4, seed + 3, 2), 0.62, 0.8) * 0.3;
        scale_rgb(dark, 1.0 - speck)
    });
}

/// A fiber-lined, grainy dark pad, or any flat dull colour with a gentle noise (felt, cloth)
pub fn felt(layer: &mut Layer, mask: &Mask, color: u32) {
    let c = rgb(color);
    layer.fill(mask, &move |x, y| scale_rgb(c, 0.9 + 0.22 * vnoise(x * 3.1, y * 3.1, 23)));
}

// ---- strings ---------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringKind {
    /// A plain steel string
    Plain,
    /// A roundwound string: a helix of nickel-plated steel or stainless over a core
    Roundwound(Metal),
    /// A flatwound string: ground smooth, dark, with only a faint lay
    Flatwound,
    /// A nylon string, translucent
    Nylon,
    /// A copper or bronze wound string (acoustic basses, a piano's bass strings)
    Bronze,
}

/// A string from `a` to `b`, `gauge` px thick, lit from the upper left; wound ones show the helix, plain ones a
/// highlight. `shadow` casts a soft line of shadow on what is below
pub fn string(layer: &mut Layer, a: P, b: P, gauge: f32, kind: StringKind, shadow: bool) {
    let m = Mask::stroke(&[a, b], gauge, layer.scale);
    if shadow {
        layer.drop_shadow(&m, 0.9, 1.6 + gauge * 0.3, 1.2 + gauge * 0.4, 0.38);
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-6);
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (-uy, ux);
    let hw = (gauge / 2.0).max(0.4);
    let tint = match kind {
        StringKind::Plain => rgb(0xdfe2e6),
        StringKind::Roundwound(m) => scale_rgb(m_tint(m), 0.95),
        StringKind::Flatwound => rgb(0x9ea1a4),
        StringKind::Nylon => rgb(0xe9e4d2),
        StringKind::Bronze => rgb(0xc99a58),
    };
    let l = light_dir();
    layer.fill(&m, &move |x, y| {
        let (rx, ry) = (x - a.0, y - a.1);
        let along = rx * ux + ry * uy;
        let d = ((rx * px + ry * py) / hw).clamp(-1.0, 1.0);
        let nz = (1.0 - d * d).max(0.0).sqrt();
        let n = (px * d, py * d, nz);
        let ndl = (n.0 * l.0 + n.1 * l.1 + n.2 * l.2).max(0.0);
        let mut k = 0.35 + 0.8 * ndl;
        let mut col = tint;
        match kind {
            StringKind::Roundwound(_) | StringKind::Bronze => {
                let pitch = (gauge * 0.42).max(0.55);
                let ph = (along / pitch + d * 0.6).sin() * 0.5 + 0.5;
                k *= 0.62 + 0.52 * ph;
            }
            StringKind::Flatwound => {
                let ph = (along / (gauge * 1.4) + d * 0.3).sin() * 0.5 + 0.5;
                k *= 0.92 + 0.08 * ph;
            }
            StringKind::Nylon => {
                k *= 0.9;
                col = mix(col, rgb(0xcfc8b0), (1.0 - nz) * 0.7);
            }
            StringKind::Plain => {}
        }
        let spec = ((n.0 * 0.0 + n.1 * l.1 + n.2 * (l.2 + 1.0)) * 0.7).max(0.0).powf(22.0) * 0.7;
        add_rgb(scale_rgb(col, k), spec)
    });
}

fn m_tint(m: Metal) -> Rgba {
    m.tint()
}

// ---- frets, fretboards, inlays -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlayKind {
    None,
    /// Round dots (fret 3, 5, 7, 9, a pair at 12, 15, 17, 19, 21)
    Dots,
    /// Rectangular blocks, the bass-guitar kind
    Blocks,
    /// Trapezoids, the Les Paul kind
    Trapezoids,
}

/// A fretboard in the drawing: the nut end's two corners, the far end's two, how many frets, and the scale length (nut
/// to bridge, px) from which the frets' places follow
#[derive(Clone, Copy, Debug)]
pub struct Fretboard {
    pub nut_top: P,
    pub nut_bottom: P,
    pub end_top: P,
    pub end_bottom: P,
    pub frets: u32,
    pub scale_length: f32,
}

impl Fretboard {
    fn axis_len(&self) -> f32 {
        let (cx0, cy0) = ((self.nut_top.0 + self.nut_bottom.0) / 2.0, (self.nut_top.1 + self.nut_bottom.1) / 2.0);
        let (cx1, cy1) = ((self.end_top.0 + self.end_bottom.0) / 2.0, (self.end_top.1 + self.end_bottom.1) / 2.0);
        (cx1 - cx0).hypot(cy1 - cy0)
    }

    /// The two ends of fret `n` (0 is the nut), along the board's edges
    pub fn fret_line(&self, n: u32) -> (P, P) {
        let t = (self.scale_length * (1.0 - 2f32.powf(-(n as f32) / 12.0)) / self.axis_len()).clamp(0.0, 1.2);
        let at = |a: P, b: P| (lerp(a.0, b.0, t), lerp(a.1, b.1, t));
        (at(self.nut_top, self.end_top), at(self.nut_bottom, self.end_bottom))
    }

    /// The point between frets `n - 1` and `n` at `across` (0 top edge, 1 bottom edge)
    pub fn slot(&self, n: u32, across: f32) -> P {
        let (a0, b0) = self.fret_line(n - 1);
        let (a1, b1) = self.fret_line(n);
        let top = ((a0.0 + a1.0) / 2.0, (a0.1 + a1.1) / 2.0);
        let bottom = ((b0.0 + b1.0) / 2.0, (b0.1 + b1.1) / 2.0);
        (lerp(top.0, bottom.0, across), lerp(top.1, bottom.1, across))
    }

    pub fn outline(&self) -> Path {
        Path::polygon(&[self.nut_top, self.end_top, self.end_bottom, self.nut_bottom])
    }

    fn angle(&self) -> f32 {
        let (cx0, cy0) = ((self.nut_top.0 + self.nut_bottom.0) / 2.0, (self.nut_top.1 + self.nut_bottom.1) / 2.0);
        let (cx1, cy1) = ((self.end_top.0 + self.end_bottom.0) / 2.0, (self.end_top.1 + self.end_bottom.1) / 2.0);
        (cy1 - cy0).atan2(cx1 - cx0).to_degrees()
    }
}

/// A fretboard: its wood (grain along the neck), a lit cylindrical radius, the nut, nickel-silver frets with a highlight
/// and a shadow, the inlays and optional binding
pub fn fretboard(layer: &mut Layer, fb: &Fretboard, wood: Wood, inlays: InlayKind, inlay_color: u32, binding: Option<u32>) {
    let outline = fb.outline();
    let m = Mask::from_path(&outline, layer.scale);
    let w = wood.angle(fb.angle());
    let f = wood_fn(w);
    let (nt, nb, et, eb) = (fb.nut_top, fb.nut_bottom, fb.end_top, fb.end_bottom);
    // the board is lit as a shallow cylinder: lighter toward its top edge, darker toward its bottom edge
    let (cxn, cyn) = ((nt.0 + nb.0) / 2.0, (nt.1 + nb.1) / 2.0);
    let (ax, ay) = (((et.0 + eb.0) / 2.0) - cxn, ((et.1 + eb.1) / 2.0) - cyn);
    let al = ax.hypot(ay).max(1e-6);
    let (nxv, nyv) = (ay / al, -ax / al);
    let half = ((nb.0 - nt.0).hypot(nb.1 - nt.1)).max(1.0) * 0.5;
    let relief = Relief::flat(&m);
    shade_surface(layer, &m, &relief, Gloss { spec: 0.06, shin: 10.0, env: 0.0, ..Gloss::SATIN }, &move |x, y| {
        let c = f(x, y);
        // distance across the board, towards the top edge is negative: normal x,y of the board's up side
        let across = ((x - cxn) * nxv + (y - cyn) * nyv) / half;
        scale_rgb(c, 1.0 + across.clamp(-1.5, 1.5) * 0.10 * if nyv < 0.0 { 1.0 } else { -1.0 })
    });
    if let Some(bc) = binding {
        layer.line(nt, et, 2.2, rgb(bc));
        layer.line(nb, eb, 2.2, rgb(bc));
        layer.line(nt, et, 0.8, with_alpha(rgb(0xffffff), 0.25));
    }
    // inlays under the frets' lines
    let marks: &[(u32, bool)] = &[(3, false), (5, false), (7, false), (9, false), (12, true), (15, false), (17, false), (19, false), (21, false), (24, true)];
    for &(n, double) in marks {
        if n > fb.frets || inlays == InlayKind::None {
            continue;
        }
        let across: &[f32] = if double { &[0.3, 0.7] } else { &[0.5] };
        for &a in across {
            let p = fb.slot(n, a);
            let width = (fb.fret_line(n).0.0 - fb.fret_line(n - 1).0.0).hypot(fb.fret_line(n).0.1 - fb.fret_line(n - 1).0.1);
            let board = ((nb.0 - nt.0).hypot(nb.1 - nt.1)).max(1.0);
            let r = (board * 0.085).min(width * 0.28).max(1.2);
            let ang = fb.angle();
            match inlays {
                InlayKind::Dots => inlay_dot(layer, p, r, inlay_color),
                InlayKind::Blocks => inlay_block(layer, p, (width * 0.62).max(2.0), board * 0.5 * if double { 0.5 } else { 1.0 }, ang, inlay_color),
                InlayKind::Trapezoids => inlay_block(layer, p, (width * 0.55).max(2.0), board * 0.46, ang, inlay_color),
                InlayKind::None => {}
            }
        }
    }
    // the nut and the frets
    let nut_dir = ((et.0 - nt.0), (et.1 - nt.1));
    let nl = nut_dir.0.hypot(nut_dir.1).max(1e-6);
    let (nux, nuy) = (nut_dir.0 / nl, nut_dir.1 / nl);
    let nut = Path::polygon(&[
        (nt.0 - nux * 3.4, nt.1 - nuy * 3.4),
        (nt.0, nt.1),
        (nb.0, nb.1),
        (nb.0 - nux * 3.4, nb.1 - nuy * 3.4),
    ]);
    let nm = Mask::from_path(&nut, layer.scale);
    layer.drop_shadow(&nm, 0.8, 0.8, 1.2, 0.35);
    plastic(layer, &nm, 0xe9e0c8, 1.0, Gloss::SATIN);
    for n in 1..=fb.frets {
        let (a, b) = fb.fret_line(n);
        fret_wire(layer, a, b, 1.7);
    }
}

/// One fret wire from `a` to `b`: a shadow below it, the polished wire, a bright line along its crown
pub fn fret_wire(layer: &mut Layer, a: P, b: P, width: f32) {
    layer.line((a.0 + 0.7, a.1 + 0.9), (b.0 + 0.7, b.1 + 0.9), width + 0.6, Rgba::alpha(0, 0, 0, 90));
    layer.line(a, b, width, rgb(0xb7b9bb));
    layer.line((a.0 - 0.1, a.1 - 0.25), (b.0 - 0.1, b.1 - 0.25), width * 0.45, rgb(0xf4f5f6));
    layer.line((a.0 + 0.0, a.1 + width * 0.42), (b.0 + 0.0, b.1 + width * 0.42), width * 0.3, rgb(0x7a7c7f));
}

/// A pearloid dot inlay
pub fn inlay_dot(layer: &mut Layer, c: P, r: f32, color: u32) {
    let m = Mask::from_path(&Path::circle(c.0, c.1, r), layer.scale);
    layer.drop_shadow(&m, 0.3, 0.5, 0.7, 0.35);
    let col = rgb(color);
    let relief = Relief::new(&m, &[(r * 0.8, 0.9)]).with_ao(0.1);
    shade_surface(layer, &m, &relief, Gloss { spec: 0.4, shin: 30.0, env: 0.1, ..Gloss::SATIN }, &move |x, y| {
        let t = vnoise(x * 0.9, y * 0.9, 8);
        mix(col, mix(rgb(0xf0d6e6), rgb(0xcfe8e2), t), 0.22)
    });
}

/// A block (a rectangle across the board) inlay of `w` by `h`, turned by `angle` degrees along the neck
pub fn inlay_block(layer: &mut Layer, c: P, w: f32, h: f32, angle: f32, color: u32) {
    let p = Path::rect(c.0 - w / 2.0, c.1 - h / 2.0, w, h).rotate_about(c, angle);
    let m = Mask::from_path(&p, layer.scale);
    layer.drop_shadow(&m, 0.3, 0.5, 0.7, 0.3);
    let col = rgb(color);
    let relief = Relief::new(&m, &[(1.4, 0.8)]).with_ao(0.1);
    shade_surface(layer, &m, &relief, Gloss { spec: 0.3, shin: 25.0, env: 0.08, ..Gloss::SATIN }, &move |x, y| {
        mix(col, mix(rgb(0xf0d6e6), rgb(0xcfe8e2), vnoise(x * 0.5, y * 0.5, 9)), 0.2)
    });
}

// ---- screws ----------------------------------------------------------------------------------------------------

/// A screw head: a bevelled metal disc with a cross (`phillips`) or a slot turned by `angle` degrees
pub fn screw_head(layer: &mut Layer, c: P, r: f32, m: Metal, phillips: bool, angle: f32) {
    let disc = Mask::from_path(&Path::circle(c.0, c.1, r), layer.scale);
    layer.drop_shadow(&disc, 0.4, 0.7, 0.9, 0.4);
    metal_with(layer, &disc, m, r * 0.9, 1.0, 0.0);
    let dark = Rgba::alpha(20, 20, 22, 200);
    let a = angle.to_radians();
    let (s, co) = a.sin_cos();
    let k = r * 0.7;
    layer.line((c.0 - co * k, c.1 - s * k), (c.0 + co * k, c.1 + s * k), (r * 0.28).max(0.5), dark);
    if phillips {
        layer.line((c.0 + s * k, c.1 - co * k), (c.0 - s * k, c.1 + co * k), (r * 0.28).max(0.5), dark);
    }
}

// ---- pickups ---------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupKind {
    /// A Stratocaster-style single coil: a plastic cover with six pole pieces
    SingleCoil,
    /// A split-coil (the Precision Bass's): two staggered halves, two poles each
    SplitCoil,
    /// A Jazz Bass single coil: a narrow cover with four pole pieces
    Jazz,
    /// A humbucker under a nickel cover
    HumbuckerCovered,
    /// A humbucker with its bobbins showing: six slugs and six screws
    HumbuckerOpen,
    /// A chrome lipstick tube
    Lipstick,
    /// A P-90 soapbar
    Soapbar,
}

/// A pickup under the strings, centred at `c`, `w` wide (along the strings) and `h` tall (across them); `color` is the
/// cover's plastic (0xRRGGBB, ignored by the metal ones). The strings run along x
pub fn pickup(layer: &mut Layer, kind: PickupKind, c: P, w: f32, h: f32, color: u32) {
    let (x, y) = (c.0 - w / 2.0, c.1 - h / 2.0);
    // the cavity cut in the wood, a little larger than the pickup, dark inside
    let cavity_path = Path::rrect(x - 1.8, y - 1.8, w + 3.6, h + 3.6, (w * 0.35).min(6.0));
    let cav = Mask::from_path(&cavity_path, layer.scale);
    let hole = Relief::new(&cav, &[(2.0, 0.5)]);
    shade_surface(layer, &cav, &hole, Gloss::MATTE, &|_, _| rgb(0x0c0a09));
    match kind {
        PickupKind::SingleCoil | PickupKind::Jazz => {
            let poles = if kind == PickupKind::Jazz { 4 } else { 6 };
            let body = Mask::from_path(&Path::rrect(x, y, w, h, (w * 0.5).min(h * 0.5)), layer.scale);
            layer.drop_shadow(&body, 0.8, 1.4, 1.8, 0.5);
            plastic(layer, &body, color, (w * 0.3).min(3.5), Gloss { env: 0.12, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
            let pr = (w * 0.24).min(h / (poles as f32 * 2.6));
            let span = h * 0.78;
            for i in 0..poles {
                let py = c.1 - span / 2.0 + span * i as f32 / (poles - 1) as f32;
                pole_piece(layer, (c.0, py), pr, Metal::Nickel);
            }
        }
        PickupKind::SplitCoil => {
            let half = h / 2.0;
            let top = Path::rrect(x - w * 0.12, y, w * 1.0, half + 1.0, 2.6);
            let bot = Path::rrect(x + w * 0.12, y + half - 1.0, w * 1.0, half + 1.0, 2.6);
            let mt = Mask::from_path(&top, layer.scale);
            let mb = Mask::from_path(&bot, layer.scale);
            let both = mt.union(&mb);
            layer.drop_shadow(&both, 0.8, 1.4, 1.8, 0.5);
            plastic(layer, &mt, color, 2.6, Gloss { env: 0.12, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
            plastic(layer, &mb, color, 2.6, Gloss { env: 0.12, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
            let pr = (w * 0.2).min(half * 0.18);
            for (i, py) in [y + half * 0.5 - half * 0.22, y + half * 0.5 + half * 0.22, y + half * 1.5 - half * 0.22, y + half * 1.5 + half * 0.22].into_iter().enumerate() {
                let px = if i < 2 { c.0 - w * 0.12 } else { c.0 + w * 0.12 };
                pole_piece(layer, (px, py), pr, Metal::Nickel);
            }
        }
        PickupKind::HumbuckerCovered => {
            let ring = Mask::from_path(&Path::rrect(x - 1.0, y - 1.0, w + 2.0, h + 2.0, 3.0), layer.scale);
            layer.drop_shadow(&ring, 0.8, 1.5, 2.0, 0.5);
            plastic(layer, &ring, 0xe8e1cc, 1.2, Gloss::SATIN);
            let cover = Mask::from_path(&Path::rrect(x + 1.2, y + 1.2, w - 2.4, h - 2.4, 2.2), layer.scale);
            metal_with(layer, &cover, Metal::Nickel, 2.6, 1.0, 0.9);
        }
        PickupKind::HumbuckerOpen => {
            let ring = Mask::from_path(&Path::rrect(x - 1.0, y - 1.0, w + 2.0, h + 2.0, 3.0), layer.scale);
            layer.drop_shadow(&ring, 0.8, 1.5, 2.0, 0.5);
            plastic(layer, &ring, 0xe8e1cc, 1.2, Gloss::SATIN);
            let (bw, bh) = ((w - 3.0) / 2.0, h - 3.0);
            for k in 0..2 {
                let bx = x + 1.2 + k as f32 * (bw + 0.6);
                let m = Mask::from_path(&Path::rrect(bx, y + 1.5, bw, bh, 1.6), layer.scale);
                let color = if k == 0 { 0xe6dfca } else { 0x1b1a19 };
                plastic(layer, &m, color, 1.4, Gloss::SATIN);
                for i in 0..6 {
                    let py = y + 1.5 + bh * (0.08 + 0.84 * i as f32 / 5.0);
                    pole_piece(layer, (bx + bw / 2.0, py), (bw * 0.3).min(1.8), if k == 0 { Metal::Steel } else { Metal::Nickel });
                }
            }
        }
        PickupKind::Lipstick => {
            let body = Mask::from_path(&Path::rrect(x, y, w, h, w * 0.5), layer.scale);
            layer.drop_shadow(&body, 0.8, 1.5, 1.8, 0.5);
            metal_with(layer, &body, Metal::Chrome, w * 0.48, 1.6, 0.0);
            let rim = Mask::from_path(&Path::rrect(x - 0.5, y - 0.5, w + 1.0, h + 1.0, w * 0.55), layer.scale);
            layer.fill_color(&rim.minus(&body), Rgba::alpha(30, 28, 26, 220));
        }
        PickupKind::Soapbar => {
            let body = Mask::from_path(&Path::rrect(x, y, w, h, 4.0), layer.scale);
            layer.drop_shadow(&body, 0.8, 1.5, 2.0, 0.5);
            plastic(layer, &body, color, 3.0, Gloss::SATIN);
            for i in 0..6 {
                let py = y + h * (0.14 + 0.72 * i as f32 / 5.0);
                pole_piece(layer, (c.0, py), (w * 0.16).min(2.0), Metal::Steel);
            }
            screw_head(layer, (c.0, y + 3.0), 1.8, Metal::Nickel, false, 30.0);
            screw_head(layer, (c.0, y + h - 3.0), 1.8, Metal::Nickel, false, 110.0);
        }
    }
}

/// A pole piece: a polished dome set in the pickup
pub fn pole_piece(layer: &mut Layer, c: P, r: f32, m: Metal) {
    let ring = Mask::from_path(&Path::circle(c.0, c.1, r + 0.5), layer.scale);
    layer.fill_color(&ring, Rgba::alpha(0, 0, 0, 120));
    let d = Mask::from_path(&Path::circle(c.0, c.1, r), layer.scale);
    metal_with(layer, &d, m, r * 0.95, 1.2, 0.0);
}

/// A piezo saddle (an under-saddle or bridge piezo): a long thin bone or brass bar with a slim dark slot beside it
pub fn piezo_saddle(layer: &mut Layer, c: P, w: f32, h: f32) {
    let slot = Mask::from_path(&Path::rrect(c.0 - w / 2.0 - 1.0, c.1 - h / 2.0 - 1.0, w + 2.0, h + 2.0, 1.5), layer.scale);
    layer.fill_color(&slot, Rgba::alpha(0, 0, 0, 200));
    let bar = Mask::from_path(&Path::rrect(c.0 - w / 2.0, c.1 - h / 2.0, w, h, 1.0), layer.scale);
    plastic(layer, &bar, 0xefe7d2, 1.0, Gloss::SATIN);
    layer.line((c.0 + w * 0.2, c.1 - h / 2.0 + 0.8), (c.0 + w * 0.2, c.1 + h / 2.0 - 0.8), 0.5, Rgba::alpha(60, 50, 40, 90));
}

// ---- pickguards --------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    /// White, black, white laminate: the bevel shows the plies
    ThreePlyWhite,
    /// Black, white, black laminate
    ThreePlyBlack,
    /// Brown tortoiseshell celluloid
    Tortoise,
    /// White pearloid, a swirl of pearl
    Pearloid,
    /// A plain black plastic
    Black,
    /// Aged white: yellowed, darker at the edge
    AgedWhite,
    /// Aged mint green three-ply
    MintGreen,
}

/// A pickguard over `outline`: beveled edge, laminate plies, tortoise mottling, with its screws at `screws`
pub fn pickguard(layer: &mut Layer, outline: &Path, kind: Guard, screws: &[P], seed: u32) {
    let m = Mask::from_path(outline, layer.scale);
    layer.drop_shadow(&m, 0.7, 1.3, 1.8, 0.45);
    let gl = Gloss { spec: 0.35, shin: 40.0, env: 0.12, ..Gloss::SATIN };
    match kind {
        Guard::ThreePlyWhite | Guard::ThreePlyBlack | Guard::MintGreen => {
            let (outer, mid, top) = match kind {
                Guard::ThreePlyWhite => (0xeee9dc, 0x141414, 0xeee9dc),
                Guard::ThreePlyBlack => (0x161616, 0xeee9dc, 0x161616),
                _ => (0xb9d6c0, 0x151515, 0xb9d6c0),
            };
            plastic(layer, &m, outer, 0.8, gl);
            let m2 = Mask::from_path(&outline.offset(-0.7), layer.scale);
            layer.fill_color(&m2, rgb(mid));
            let m3 = Mask::from_path(&outline.offset(-1.45), layer.scale);
            plastic(layer, &m3, top, 1.0, gl);
            if kind == Guard::MintGreen {
                let tinted = m3.times(0.0).union(&m3);
                layer.fill(&tinted, &|x, y| Rgba::alpha(190, 170, 90, (fbm(x * 0.03, y * 0.03, seed, 2) * 60.0) as u8));
            }
        }
        Guard::Black => plastic(layer, &m, 0x141414, 1.2, gl),
        Guard::Pearloid => {
            let relief = Relief::new(&m, &[(1.4, 1.0)]).with_ao(0.15);
            shade_surface(layer, &m, &relief, gl, &move |x, y| {
                let a = fbm(x * 0.06, y * 0.05, seed, 3);
                let hue = (a * 9.0).sin() * 0.5 + 0.5;
                mix(mix(rgb(0xf3eee2), rgb(0xe9edf0), hue), rgb(0xf0dfe6), smooth(a, 0.5, 0.7) * 0.5)
            });
        }
        Guard::AgedWhite => {
            let near = m.blurred(6.0);
            let sc = layer.scale;
            let relief = Relief::new(&m, &[(1.4, 1.0)]).with_ao(0.2);
            shade_surface(layer, &m, &relief, gl, &move |x, y| {
                let e = (1.0 - (near.get((x * sc) as i32, (y * sc) as i32) - 0.5) * 2.0).clamp(0.0, 1.0);
                let blot = fbm(x * 0.04, y * 0.04, seed, 3);
                mix(mix(rgb(0xe8dcb4), rgb(0xcdb784), blot * 0.7), rgb(0xa88c58), e * 0.55)
            });
        }
        Guard::Tortoise => tortoiseshell(layer, &m, seed),
    }
    for (i, &s) in screws.iter().enumerate() {
        screw_head(layer, s, 1.9, Metal::Nickel, true, 20.0 + i as f32 * 41.0);
    }
}

// ---- hardware --------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunerKind {
    /// An open-gear vintage tuner: a small post and a keystone button on a long shaft
    Vintage,
    /// A modern sealed tuner: a plate and a round button
    Modern,
    /// A Kluson-style tuner with a big cream plastic button
    Kluson,
}

/// A tuning machine seen from the front: the post (the string's hole) at `post`, and the button toward `dir`
/// (-1 above the post, 1 below it)
pub fn tuner(layer: &mut Layer, kind: TunerKind, post: P, dir: f32, m: Metal) {
    let shaft_to = (post.0, post.1 + dir * 15.0);
    match kind {
        TunerKind::Vintage => {
            layer.line((post.0, post.1), shaft_to, 2.4, Rgba::alpha(0, 0, 0, 90));
            let plate = Mask::from_path(&Path::rrect(post.0 - 3.6, post.1.min(shaft_to.1) + if dir < 0.0 { 9.0 } else { 0.0 }, 7.2, 6.0, 1.2), layer.scale);
            metal_with(layer, &plate, m, 1.2, 1.0, 0.7);
            layer.line((post.0, post.1), shaft_to, 1.6, rgb(0xb8bbbe));
            let b = Path::ellipse(shaft_to.0, shaft_to.1 + dir * 3.0, 3.8, 5.4);
            let bm = Mask::from_path(&b, layer.scale);
            layer.drop_shadow(&bm, 0.6, 1.1, 1.4, 0.45);
            metal_with(layer, &bm, m, 3.0, 1.2, 0.5);
        }
        TunerKind::Modern => {
            let plate = Mask::from_path(&Path::rrect(post.0 - 5.0, post.1.min(shaft_to.1) - 1.0 + if dir < 0.0 { 4.0 } else { 0.0 }, 10.0, 18.0, 2.4), layer.scale);
            layer.drop_shadow(&plate, 0.6, 1.1, 1.4, 0.4);
            metal_with(layer, &plate, Metal::BlackChrome, 2.0, 1.0, 0.8);
            let bm = Mask::from_path(&Path::circle(shaft_to.0, shaft_to.1 + dir * 4.0, 5.6), layer.scale);
            layer.drop_shadow(&bm, 0.6, 1.1, 1.4, 0.45);
            metal_with(layer, &bm, m, 4.4, 1.2, 0.5);
        }
        TunerKind::Kluson => {
            let housing = Mask::from_path(&Path::rrect(post.0 - 3.4, post.1 - 3.4, 6.8, 12.0, 1.6), layer.scale);
            metal_with(layer, &housing, m, 1.4, 1.0, 0.7);
            layer.line((post.0, post.1), shaft_to, 1.6, rgb(0xb8bbbe));
            let bm = Mask::from_path(&Path::ellipse(shaft_to.0, shaft_to.1 + dir * 3.4, 4.4, 5.8), layer.scale);
            layer.drop_shadow(&bm, 0.6, 1.1, 1.4, 0.45);
            plastic(layer, &bm, 0xe4dcc2, 3.0, Gloss::SATIN);
        }
    }
    let ring = Mask::from_path(&Path::circle(post.0, post.1, 3.5), layer.scale);
    layer.drop_shadow(&ring, 0.4, 0.8, 1.0, 0.4);
    metal_with(layer, &ring, m, 2.4, 1.2, 0.0);
    let hole = Mask::from_path(&Path::circle(post.0, post.1, 1.4), layer.scale);
    layer.fill_color(&hole, rgb(0x0c0b0a));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeKind {
    /// A vintage bass bridge: a chrome plate with four saddles
    BassVintage,
    /// A tune-o-matic bridge with its thumbwheels and the stop tailpiece behind
    TuneOMatic,
    /// A synchronized tremolo bridge: a plate and six steel saddle blocks
    Tremolo,
    /// An acoustic bridge: a wing of ebony with a bone saddle and six pins
    Acoustic,
}

/// A bridge centred at `c`, `h` tall across the strings; the strings run along x and cross at `strings` saddles. Its
/// length follows its kind
pub fn bridge(layer: &mut Layer, kind: BridgeKind, c: P, h: f32, strings: u32) {
    let n = strings.max(1);
    match kind {
        BridgeKind::BassVintage => {
            let w = h * 0.62;
            let plate = Mask::from_path(&Path::rrect(c.0 - w / 2.0, c.1 - h / 2.0, w, h, 4.0), layer.scale);
            layer.drop_shadow(&plate, 1.0, 1.8, 2.6, 0.55);
            metal_with(layer, &plate, Metal::Chrome, 3.0, 1.0, 1.2);
            // a raised lip along the rear edge
            let rear = Mask::from_path(&Path::rrect(c.0 + w / 2.0 - 5.0, c.1 - h / 2.0 + 2.0, 3.5, h - 4.0, 1.5), layer.scale);
            metal_with(layer, &rear, Metal::Chrome, 1.4, 1.2, 0.3);
            for i in 0..n {
                let sy = c.1 - h / 2.0 + h * (i as f32 + 0.5) / n as f32;
                let sw = h / n as f32 * 0.72;
                let sad = Mask::from_path(&Path::rrect(c.0 - w * 0.32, sy - sw / 2.0, w * 0.5, sw, 1.4), layer.scale);
                layer.drop_shadow(&sad, 0.6, 1.2, 1.4, 0.45);
                metal_with(layer, &sad, Metal::Steel, 1.6, 1.2, 0.8);
                // the groove the string rides, the intonation screw and its spring
                layer.line((c.0 - w * 0.17, sy - sw / 2.0 + 0.8), (c.0 - w * 0.17, sy + sw / 2.0 - 0.8), 0.9, Rgba::alpha(30, 30, 32, 150));
                pole_piece(layer, (c.0 + w * 0.34 - 2.0, sy), sw * 0.26, Metal::Steel);
            }
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                screw_head(layer, (c.0 + sx * w * 0.4, c.1 + sy * (h / 2.0 - 4.5)), 2.0, Metal::Chrome, true, 30.0 + sx * 20.0 + sy * 11.0);
            }
        }
        BridgeKind::TuneOMatic => {
            // the stop tailpiece behind
            let tail = Mask::from_path(&Path::rrect(c.0 + 26.0, c.1 - h * 0.52, 9.0, h * 1.04, 3.0), layer.scale);
            layer.drop_shadow(&tail, 1.0, 1.8, 2.4, 0.5);
            metal_with(layer, &tail, Metal::Chrome, 3.2, 1.2, 0.8);
            for i in 0..n {
                let sy = c.1 - h * 0.4 + h * 0.8 * (i as f32 + 0.5) / n as f32;
                pole_piece(layer, (c.0 + 30.5, sy), 1.5, Metal::Steel);
            }
            let bar = Mask::from_path(&Path::rrect(c.0 - 4.0, c.1 - h * 0.5, 8.0, h, 2.5), layer.scale);
            layer.drop_shadow(&bar, 1.0, 1.8, 2.4, 0.5);
            metal_with(layer, &bar, Metal::Chrome, 3.2, 1.2, 0.9);
            for i in 0..n {
                let sy = c.1 - h * 0.37 + h * 0.74 * (i as f32 + 0.5) / n as f32;
                let sad = Mask::from_path(&Path::rrect(c.0 - 2.0, sy - 2.4, 3.6, 4.8, 1.2), layer.scale);
                metal_with(layer, &sad, Metal::Nickel, 1.4, 1.2, 0.3);
            }
            for s in [-1.0f32, 1.0] {
                let wheel = Mask::from_path(&Path::circle(c.0, c.1 + s * (h * 0.5 + 4.0), 4.4), layer.scale);
                layer.drop_shadow(&wheel, 0.6, 1.0, 1.2, 0.4);
                metal_with(layer, &wheel, Metal::Chrome, 3.0, 1.3, 0.2);
                for k in 0..8 {
                    let a = k as f32 * TAU / 8.0;
                    layer.line((c.0 + a.cos() * 2.4, c.1 + s * (h * 0.5 + 4.0) + a.sin() * 2.4), (c.0 + a.cos() * 4.2, c.1 + s * (h * 0.5 + 4.0) + a.sin() * 4.2), 0.5, Rgba::alpha(20, 20, 20, 120));
                }
            }
        }
        BridgeKind::Tremolo => {
            let w = h * 0.5;
            let plate = Mask::from_path(&Path::rrect(c.0 - w / 2.0, c.1 - h / 2.0, w, h, 2.4), layer.scale);
            layer.drop_shadow(&plate, 1.0, 1.8, 2.6, 0.55);
            metal_with(layer, &plate, Metal::Chrome, 2.6, 1.0, 1.2);
            for i in 0..n {
                let sy = c.1 - h / 2.0 + h * (i as f32 + 0.5) / n as f32;
                let sw = h / n as f32 * 0.8;
                let blk = Mask::from_path(&Path::rrect(c.0 - w * 0.36, sy - sw / 2.0, w * 0.5, sw, 1.0), layer.scale);
                layer.drop_shadow(&blk, 0.5, 1.0, 1.2, 0.4);
                metal_with(layer, &blk, Metal::Steel, 1.4, 1.2, 0.6);
                pole_piece(layer, (c.0 + w * 0.3, sy), 1.3, Metal::Steel);
                layer.line((c.0 - w * 0.2, sy - sw / 2.0 + 0.5), (c.0 - w * 0.2, sy + sw / 2.0 - 0.5), 0.7, Rgba::alpha(20, 20, 20, 140));
            }
            for s in [-1.0f32, 1.0] {
                screw_head(layer, (c.0 - w * 0.5 + 3.0, c.1 + s * (h / 2.0 - 3.0)), 1.8, Metal::Chrome, true, 30.0);
            }
        }
        BridgeKind::Acoustic => {
            let w = h * 0.2;
            let wing = Path::spline(&[(c.0 - w, c.1 - h / 2.0 + 3.0), (c.0 - w * 0.3, c.1 - h / 2.0 - 1.0), (c.0 + w, c.1 - h / 2.0 + 3.0), (c.0 + w * 0.9, c.1), (c.0 + w, c.1 + h / 2.0 - 3.0), (c.0 - w * 0.3, c.1 + h / 2.0 + 1.0), (c.0 - w, c.1 + h / 2.0 - 3.0), (c.0 - w * 0.8, c.1)], true);
            let m = Mask::from_path(&wing, layer.scale);
            layer.drop_shadow(&m, 0.9, 1.6, 2.2, 0.5);
            paint_wood(layer, &m, Wood::new(Species::Rosewood).seed(3), Gloss::SATIN, 2.4);
            // the saddle slot and its bone
            let slot = Mask::from_path(&Path::rrect(c.0 - 2.0, c.1 - h * 0.46, 3.2, h * 0.92, 0.8), layer.scale);
            plastic(layer, &slot, 0xefe8d4, 1.0, Gloss::SATIN);
            for i in 0..n {
                let sy = c.1 - h * 0.38 + h * 0.76 * (i as f32 + 0.5) / n as f32;
                let pin = Mask::from_path(&Path::circle(c.0 + w * 0.5, sy, 2.0), layer.scale);
                layer.drop_shadow(&pin, 0.4, 0.7, 0.9, 0.4);
                plastic(layer, &pin, 0xf1ecdc, 1.6, Gloss::SATIN);
                let dot = Mask::from_path(&Path::circle(c.0 + w * 0.5, sy, 0.7), layer.scale);
                layer.fill_color(&dot, rgb(0x1a1612));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobTop {
    /// A vintage skirted knob: black plastic, a fluted skirt and a metal cap with a pointer line
    Skirted(u32),
    /// A chrome dome with a pointer
    ChromeDome,
    /// A Telecaster-style flat chrome knob with a knurled edge
    Knurled,
    /// A strat-style barrel: a plastic knob seen from above with a pointer notch
    Barrel(u32),
}

/// A control knob seen from above, centred at `c`, `r` its radius, its pointer toward `angle` degrees (0 up, clockwise)
pub fn knob_top(layer: &mut Layer, kind: KnobTop, c: P, r: f32, angle: f32) {
    let outer = Mask::from_path(&Path::circle(c.0, c.1, r), layer.scale);
    layer.drop_shadow(&outer, 1.0, 1.8, r * 0.3 + 1.0, 0.55);
    let a = angle.to_radians();
    let tip = (c.0 + a.sin() * r * 0.8, c.1 - a.cos() * r * 0.8);
    match kind {
        KnobTop::Skirted(color) => {
            plastic(layer, &outer, color, r * 0.45, Gloss::GLOSS);
            for k in 0..24 {
                let b = k as f32 * TAU / 24.0;
                layer.line((c.0 + b.cos() * r * 0.82, c.1 + b.sin() * r * 0.82), (c.0 + b.cos() * r * 0.97, c.1 + b.sin() * r * 0.97), (r * 0.06).max(0.5), Rgba::alpha(0, 0, 0, 110));
            }
            let cap = Mask::from_path(&Path::circle(c.0, c.1, r * 0.62), layer.scale);
            metal_with(layer, &cap, Metal::Chrome, r * 0.4, 1.2, 0.3);
            layer.line((c.0 + a.sin() * r * 0.15, c.1 - a.cos() * r * 0.15), tip, (r * 0.12).max(0.7), Rgba::alpha(20, 20, 20, 210));
        }
        KnobTop::ChromeDome => {
            metal_with(layer, &outer, Metal::Chrome, r * 0.95, 1.4, 0.0);
            layer.line((c.0 + a.sin() * r * 0.1, c.1 - a.cos() * r * 0.1), tip, (r * 0.1).max(0.6), Rgba::alpha(20, 20, 20, 200));
        }
        KnobTop::Knurled => {
            metal_with(layer, &outer, Metal::Chrome, r * 0.5, 1.2, 0.4);
            for k in 0..32 {
                let b = k as f32 * TAU / 32.0;
                layer.line((c.0 + b.cos() * r * 0.86, c.1 + b.sin() * r * 0.86), (c.0 + b.cos() * r * 0.99, c.1 + b.sin() * r * 0.99), (r * 0.07).max(0.45), Rgba::alpha(30, 30, 30, 120));
            }
            let top = Mask::from_path(&Path::circle(c.0, c.1, r * 0.72), layer.scale);
            metal_with(layer, &top, Metal::Chrome, r * 0.3, 1.0, 0.7);
            layer.line((c.0 + a.sin() * r * 0.2, c.1 - a.cos() * r * 0.2), (c.0 + a.sin() * r * 0.66, c.1 - a.cos() * r * 0.66), (r * 0.09).max(0.6), Rgba::alpha(30, 30, 30, 200));
        }
        KnobTop::Barrel(color) => {
            plastic(layer, &outer, color, r * 0.55, Gloss::GLOSS);
            let top = Mask::from_path(&Path::circle(c.0, c.1, r * 0.7), layer.scale);
            plastic(layer, &top, shade_color(color, 0.08), r * 0.25, Gloss::GLOSS);
            layer.line((c.0 + a.sin() * r * 0.35, c.1 - a.cos() * r * 0.35), (c.0 + a.sin() * r * 0.92, c.1 - a.cos() * r * 0.92), (r * 0.12).max(0.7), Rgba::alpha(0, 0, 0, 140));
        }
    }
}

fn shade_color(c: u32, amount: f32) -> u32 {
    let m = crate::rackkit::shade(rgb(c), amount);
    ((m.r * 255.0) as u32) << 16 | ((m.g * 255.0) as u32) << 8 | (m.b * 255.0) as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchKind {
    /// A three-way toggle (a Les Paul's): a chrome collar, a bat lever with an amber tip, seen from above
    Toggle3,
    /// A five-way blade switch with its slot (a Stratocaster's)
    Blade5,
    /// A slide switch
    Slide,
}

/// A selector switch centred at `c`; `pos` is the position, 0 to 1
pub fn selector_switch(layer: &mut Layer, kind: SwitchKind, c: P, pos: f32) {
    match kind {
        SwitchKind::Toggle3 => {
            let washer = Mask::from_path(&Path::circle(c.0, c.1, 6.0), layer.scale);
            layer.drop_shadow(&washer, 0.8, 1.4, 1.8, 0.5);
            metal_with(layer, &washer, Metal::Chrome, 3.0, 1.2, 0.3);
            let collar = Mask::from_path(&Path::circle(c.0, c.1, 3.8), layer.scale);
            metal_with(layer, &collar, Metal::Nickel, 2.4, 1.3, 0.2);
            let tip = (c.0 - 5.0 + pos * 10.0, c.1 - 11.0);
            layer.line(c, tip, 2.6, Rgba::alpha(0, 0, 0, 80));
            layer.line(c, tip, 1.8, rgb(0xcfd2d4));
            let cap = Mask::from_path(&Path::circle(tip.0, tip.1, 3.2), layer.scale);
            layer.drop_shadow(&cap, 0.5, 1.0, 1.2, 0.4);
            plastic(layer, &cap, 0xe9a642, 2.6, Gloss::GLOSS);
        }
        SwitchKind::Blade5 => {
            let slot = Mask::from_path(&Path::rrect(c.0 - 18.0, c.1 - 1.8, 36.0, 3.6, 1.8), layer.scale);
            layer.fill_color(&slot, rgb(0x0b0a09));
            let blade = Mask::from_path(&Path::rrect(c.0 - 18.0 + pos * 30.0, c.1 - 3.8, 6.0, 7.6, 1.4), layer.scale);
            layer.drop_shadow(&blade, 0.6, 1.1, 1.4, 0.45);
            plastic(layer, &blade, 0xf1ebd8, 2.0, Gloss::GLOSS);
        }
        SwitchKind::Slide => {
            let slot = Mask::from_path(&Path::rrect(c.0 - 9.0, c.1 - 2.0, 18.0, 4.0, 2.0), layer.scale);
            layer.fill_color(&slot, rgb(0x0b0a09));
            let nub = Mask::from_path(&Path::rrect(c.0 - 9.0 + pos * 12.0, c.1 - 4.0, 6.0, 8.0, 1.6), layer.scale);
            layer.drop_shadow(&nub, 0.6, 1.1, 1.4, 0.45);
            plastic(layer, &nub, 0x1c1c1c, 2.0, Gloss::GLOSS);
        }
    }
}

/// A jack plate: an oval or a round chrome plate with the jack's barrel and its hole
pub fn jack_plate(layer: &mut Layer, c: P, round: bool, angle: f32) {
    let path = if round { Path::circle(c.0, c.1, 8.0) } else { Path::ellipse(c.0, c.1, 14.0, 8.4).rotate_about(c, angle) };
    let m = Mask::from_path(&path, layer.scale);
    layer.drop_shadow(&m, 0.9, 1.6, 2.2, 0.5);
    metal_with(layer, &m, Metal::Chrome, 2.4, 1.0, 1.0);
    let ring = Mask::from_path(&Path::circle(c.0, c.1, 4.2), layer.scale);
    metal_with(layer, &ring, Metal::Nickel, 2.4, 1.3, 0.0);
    let hole = Mask::from_path(&Path::circle(c.0, c.1, 2.5), layer.scale);
    layer.fill_color(&hole, rgb(0x080707));
    if !round {
        let a = angle.to_radians();
        for s in [-1.0f32, 1.0] {
            screw_head(layer, (c.0 + a.cos() * s * 9.6, c.1 + a.sin() * s * 9.6), 1.5, Metal::Chrome, true, 40.0 + s * 30.0);
        }
    }
}

/// A strap button
pub fn strap_button(layer: &mut Layer, c: P) {
    let base = Mask::from_path(&Path::circle(c.0, c.1, 4.6), layer.scale);
    layer.drop_shadow(&base, 0.8, 1.4, 1.8, 0.5);
    metal_with(layer, &base, Metal::Chrome, 2.4, 1.2, 0.2);
    let head = Mask::from_path(&Path::circle(c.0, c.1, 2.8), layer.scale);
    metal_with(layer, &head, Metal::Chrome, 2.8, 1.4, 0.0);
}

/// A chrome (or any metal) control plate over `outline`, with its screws
pub fn control_plate(layer: &mut Layer, outline: &Path, m: Metal, screws: &[P]) {
    let mask = Mask::from_path(outline, layer.scale);
    layer.drop_shadow(&mask, 0.9, 1.6, 2.2, 0.5);
    metal_with(layer, &mask, m, 2.2, 1.0, 1.0);
    for (i, &s) in screws.iter().enumerate() {
        screw_head(layer, s, 1.8, m, true, 25.0 + 37.0 * i as f32);
    }
}

// ---- outlines, necks, headstocks ---------------------------------------------------------------------------------

impl Path {
    /// The path scaled by `k` about the origin and moved to `origin` (the presets are drawn at 1 px per mm)
    pub fn placed(&self, origin: P, k: f32) -> Path {
        self.map(&|p| (origin.0 + p.0 * k, origin.1 + p.1 * k))
    }
}

/// A preset body outline, in mm-like units: the neck joins at x = 0 on the centre line y = 0, the body extends along +x,
/// the bass side is the top (negative y). Place it with [`Path::placed`]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outline {
    PrecisionBass,
    JazzBass,
    Stratocaster,
    LesPaul,
    /// A dreadnought acoustic guitar's top, neck at x = 0
    Dreadnought,
}

/// The body outline of a preset, a closed smooth curve
pub fn outline(kind: Outline) -> Path {
    // (x, y) of the upper (bass) side from the neck pocket round to the tail, then the lower (treble) side back; the
    // two end points at x = 0 are corners
    let (top, bottom): (&[(f32, f32)], &[(f32, f32)]) = match kind {
        Outline::PrecisionBass => (
            &[(-14.0, -58.0), (-26.0, -96.0), (-10.0, -134.0), (30.0, -148.0), (72.0, -136.0), (106.0, -112.0), (150.0, -96.0), (196.0, -104.0), (250.0, -130.0), (310.0, -152.0), (362.0, -150.0), (398.0, -118.0), (412.0, -60.0), (414.0, 0.0)],
            &[(406.0, 64.0), (380.0, 122.0), (336.0, 152.0), (284.0, 148.0), (236.0, 124.0), (196.0, 104.0), (164.0, 110.0), (130.0, 122.0), (92.0, 130.0), (50.0, 132.0), (12.0, 120.0), (-12.0, 96.0), (-12.0, 60.0)],
        ),
        Outline::JazzBass => (
            &[(-12.0, -58.0), (-18.0, -98.0), (6.0, -134.0), (46.0, -138.0), (84.0, -128.0), (116.0, -110.0), (150.0, -96.0), (196.0, -86.0), (250.0, -108.0), (310.0, -138.0), (366.0, -142.0), (402.0, -108.0), (414.0, -50.0), (416.0, 0.0)],
            &[(410.0, 56.0), (392.0, 112.0), (350.0, 140.0), (296.0, 134.0), (248.0, 108.0), (208.0, 94.0), (168.0, 104.0), (130.0, 120.0), (92.0, 124.0), (52.0, 120.0), (14.0, 104.0), (-8.0, 84.0), (-10.0, 58.0)],
        ),
        Outline::Stratocaster => (
            &[(-14.0, -58.0), (-22.0, -98.0), (-4.0, -136.0), (36.0, -148.0), (80.0, -134.0), (116.0, -108.0), (158.0, -92.0), (200.0, -98.0), (250.0, -120.0), (306.0, -148.0), (360.0, -152.0), (392.0, -120.0), (402.0, -60.0), (404.0, 0.0)],
            &[(396.0, 68.0), (372.0, 124.0), (326.0, 150.0), (276.0, 142.0), (232.0, 116.0), (196.0, 100.0), (162.0, 108.0), (128.0, 126.0), (90.0, 132.0), (48.0, 130.0), (10.0, 116.0), (-12.0, 92.0), (-12.0, 58.0)],
        ),
        Outline::LesPaul => (
            &[(-8.0, -56.0), (4.0, -94.0), (40.0, -118.0), (96.0, -126.0), (150.0, -110.0), (172.0, -98.0), (206.0, -100.0), (260.0, -128.0), (330.0, -150.0), (396.0, -148.0), (436.0, -112.0), (450.0, -50.0), (452.0, 0.0)],
            &[(446.0, 56.0), (424.0, 112.0), (386.0, 142.0), (330.0, 150.0), (268.0, 128.0), (218.0, 104.0), (186.0, 106.0), (158.0, 120.0), (108.0, 128.0), (56.0, 120.0), (16.0, 98.0), (-6.0, 60.0)],
        ),
        Outline::Dreadnought => (
            &[(24.0, -62.0), (60.0, -92.0), (100.0, -110.0), (150.0, -104.0), (185.0, -90.0), (205.0, -90.0), (250.0, -110.0), (310.0, -140.0), (375.0, -150.0), (430.0, -128.0), (458.0, -76.0), (462.0, 0.0)],
            &[(458.0, 76.0), (430.0, 128.0), (375.0, 150.0), (310.0, 140.0), (250.0, 110.0), (205.0, 90.0), (185.0, 90.0), (150.0, 104.0), (100.0, 110.0), (60.0, 92.0), (24.0, 62.0)],
        ),
    };
    let half = if kind == Outline::Dreadnought { 36.0 } else { 34.0 };
    let mut pts = vec![(0.0, -half, true)];
    pts.extend(top.iter().map(|&(x, y)| (x, y, false)));
    pts.extend(bottom.iter().map(|&(x, y)| (x, y, false)));
    pts.push((0.0, half, true));
    Path::spline_corners(&pts, true)
}

/// A neck: the fretboard on its neck wood, from the nut to the body, with its look
#[derive(Clone, Copy, Debug)]
pub struct Neck {
    /// The centre of the nut and of the neck's end at the body
    pub nut: P,
    pub end: P,
    /// The widths there
    pub width_nut: f32,
    pub width_end: f32,
    pub frets: u32,
    pub scale_length: f32,
    /// The neck's own wood (seen at the edge of the board and on a one-piece neck) and the board's
    pub neck_wood: Wood,
    pub board_wood: Wood,
    pub inlays: InlayKind,
    pub inlay_color: u32,
    pub binding: Option<u32>,
}

impl Neck {
    pub fn fretboard(&self) -> Fretboard {
        let (dx, dy) = (self.end.0 - self.nut.0, self.end.1 - self.nut.1);
        let l = dx.hypot(dy).max(1e-6);
        let (nx, ny) = (-dy / l, dx / l);
        let (a, b) = (self.width_nut / 2.0 - 1.4, self.width_end / 2.0 - 1.4);
        Fretboard {
            nut_top: (self.nut.0 - nx * a, self.nut.1 - ny * a),
            nut_bottom: (self.nut.0 + nx * a, self.nut.1 + ny * a),
            end_top: (self.end.0 - nx * b, self.end.1 - ny * b),
            end_bottom: (self.end.0 + nx * b, self.end.1 + ny * b),
            frets: self.frets,
            scale_length: self.scale_length,
        }
    }

    /// The neck's whole silhouette (the wood under the board)
    pub fn outline(&self) -> Path {
        let (dx, dy) = (self.end.0 - self.nut.0, self.end.1 - self.nut.1);
        let l = dx.hypot(dy).max(1e-6);
        let (nx, ny) = (-dy / l, dx / l);
        let (a, b) = (self.width_nut / 2.0, self.width_end / 2.0);
        Path::polygon(&[
            (self.nut.0 - nx * a, self.nut.1 - ny * a),
            (self.end.0 - nx * b, self.end.1 - ny * b),
            (self.end.0 + nx * b, self.end.1 + ny * b),
            (self.nut.0 + nx * a, self.nut.1 + ny * a),
        ])
    }
}

/// Draws the neck: the wood, then the board with nut, frets, inlays and binding
pub fn neck(layer: &mut Layer, n: &Neck) {
    let o = n.outline();
    let m = Mask::from_path(&o, layer.scale);
    layer.drop_shadow(&m, 1.2, 2.2, 3.0, 0.5);
    let (dx, dy) = (n.end.0 - n.nut.0, n.end.1 - n.nut.1);
    let ang = dy.atan2(dx).to_degrees();
    paint_wood(layer, &m, n.neck_wood.angle(ang), Gloss::SATIN, 1.6);
    fretboard(layer, &n.fretboard(), n.board_wood, n.inlays, n.inlay_color, n.binding);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadStyle {
    /// A Fender-style bass headstock: a long flat paddle with all four tuners on one edge
    FenderBass4,
    /// A Stratocaster's: the big curved headstock, six tuners in a row
    Strat6,
    /// A Gibson's: a tapered paddle with three tuners on each side
    Gibson3x3,
    /// A classical guitar's: a slotted headstock with three tuners on each side
    Classical,
}

/// What a headstock gives back to the drawing: where each string's post stands
pub struct Headstock {
    pub outline: Path,
    pub posts: Vec<P>,
}

/// The headstock's geometry for a neck whose nut centre is `nut`, `k` px per mm, the neck running to +x (the head to -x)
pub fn headstock_shape(style: HeadStyle, nut: P, k: f32) -> Headstock {
    let at = |x: f32, y: f32| (nut.0 + x * k, nut.1 + y * k);
    match style {
        HeadStyle::FenderBass4 => {
            let pts = [
                (0.0, -21.0, true),
                (-30.0, -25.0, false),
                (-90.0, -31.0, false),
                (-140.0, -33.0, false),
                (-176.0, -26.0, false),
                (-188.0, -10.0, false),
                (-180.0, 10.0, false),
                (-150.0, 24.0, false),
                (-100.0, 28.0, false),
                (-50.0, 25.0, false),
                (0.0, 21.0, true),
            ];
            let o = Path::spline_corners(&pts.iter().map(|&(x, y, c)| { let p = at(x, y); (p.0, p.1, c) }).collect::<Vec<_>>(), true);
            let posts = (0..4).map(|i| at(-52.0 - i as f32 * 30.0, -18.0 + i as f32 * 4.0)).collect();
            Headstock { outline: o, posts }
        }
        HeadStyle::Strat6 => {
            let pts = [
                (0.0, -20.0, true),
                (-30.0, -24.0, false),
                (-80.0, -30.0, false),
                (-130.0, -40.0, false),
                (-170.0, -42.0, false),
                (-190.0, -30.0, false),
                (-186.0, -8.0, false),
                (-168.0, 6.0, false),
                (-150.0, 22.0, false),
                (-110.0, 24.0, false),
                (-60.0, 22.0, false),
                (0.0, 20.0, true),
            ];
            let o = Path::spline_corners(&pts.iter().map(|&(x, y, c)| { let p = at(x, y); (p.0, p.1, c) }).collect::<Vec<_>>(), true);
            let posts = (0..6).map(|i| at(-44.0 - i as f32 * 25.0, -30.0 + (i as f32).min(3.0) * 0.0 + i as f32 * 5.0)).collect();
            Headstock { outline: o, posts }
        }
        HeadStyle::Gibson3x3 => {
            let pts = [
                (0.0, -22.0, true),
                (-40.0, -28.0, false),
                (-100.0, -40.0, false),
                (-150.0, -50.0, false),
                (-186.0, -46.0, false),
                (-192.0, -24.0, false),
                (-190.0, 0.0, false),
                (-192.0, 24.0, false),
                (-186.0, 46.0, false),
                (-150.0, 50.0, false),
                (-100.0, 40.0, false),
                (-40.0, 28.0, false),
                (0.0, 22.0, true),
            ];
            let o = Path::spline_corners(&pts.iter().map(|&(x, y, c)| { let p = at(x, y); (p.0, p.1, c) }).collect::<Vec<_>>(), true);
            let posts = (0..6)
                .map(|i| {
                    let side = if i < 3 { -1.0 } else { 1.0 };
                    at(-70.0 - (i % 3) as f32 * 40.0, side * 36.0)
                })
                .collect();
            Headstock { outline: o, posts }
        }
        HeadStyle::Classical => {
            let pts = [
                (0.0, -26.0, true),
                (-60.0, -30.0, false),
                (-140.0, -32.0, false),
                (-196.0, -32.0, false),
                (-198.0, 0.0, false),
                (-196.0, 32.0, false),
                (-140.0, 32.0, false),
                (-60.0, 30.0, false),
                (0.0, 26.0, true),
            ];
            let o = Path::spline_corners(&pts.iter().map(|&(x, y, c)| { let p = at(x, y); (p.0, p.1, c) }).collect::<Vec<_>>(), true);
            let posts = (0..6)
                .map(|i| {
                    let side = if i < 3 { -1.0 } else { 1.0 };
                    at(-80.0 - (i % 3) as f32 * 36.0, side * 26.0)
                })
                .collect();
            Headstock { outline: o, posts }
        }
    }
}

/// Paints a headstock: the shape's wood or paint (`surface`), the slots of a classical one, its tuners (a Fender's on the
/// top edge pointing up, a three-a-side's out to both sides) and the string guide
pub fn headstock(layer: &mut Layer, style: HeadStyle, nut: P, k: f32, surface: &Surface, tuners: TunerKind, hardware: Metal) -> Headstock {
    let h = headstock_shape(style, nut, k);
    let m = Mask::from_path(&h.outline, layer.scale);
    layer.drop_shadow(&m, 1.2, 2.2, 3.0, 0.5);
    let mut s = *surface;
    s.belly = 0.0;
    s.bevel = 2.2;
    paint_surface(layer, &m, &s);
    if style == HeadStyle::Classical {
        for i in 0..2 {
            let x = nut.0 + (-60.0 - i as f32 * 80.0) * k;
            let slot = Mask::from_path(&Path::rrect(x - 26.0 * k, nut.1 - 12.0 * k, 52.0 * k, 24.0 * k, 4.0), layer.scale);
            layer.fill_color(&slot, rgb(0x0a0908));
        }
    }
    for (i, &post) in h.posts.iter().enumerate() {
        let dir = match style {
            HeadStyle::FenderBass4 | HeadStyle::Strat6 => -1.0,
            _ => {
                if i < 3 { -1.0 } else { 1.0 }
            }
        };
        tuner(layer, tuners, post, dir, hardware);
    }
    h
}

// ---- a complete drawing: a Precision-style bass ----------------------------------------------------------------------

/// A Precision-style bass drawn whole into `layer` with its headstock at `origin` (the headstock's left end at x), the
/// instrument 1150 mm long at `k` px per mm, the neck to the right: the construction of any electric bass or guitar
/// drawing, and the proof of the kit. `wear` ages it (0 new, 1 relic)
pub fn draw_precision_bass(layer: &mut Layer, origin: P, k: f32, wear: f32) {
    let nut = (origin.0 + 190.0 * k, origin.1);
    let scale_len = 864.0 * k;
    let bridge_x = nut.0 + scale_len;
    let body_origin = (nut.0 + 540.0 * k, origin.1);
    // the body
    let body_path = outline(Outline::PrecisionBass).placed(body_origin, k);
    let body = Mask::from_path(&body_path, layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.55);
    let wood = Wood::new(Species::Alder).angle(0.0).seed(4);
    let surface = Surface::new(wood, Coat::Sunburst { inner: Some(0xe9b24c), mid: 0xc4551c, outer: 0x1c0b07, width: 34.0 * k }).worn(wear);
    paint_surface(layer, &body, &surface);
    // the neck, with its headstock
    let nk = Neck {
        nut,
        end: (nut.0 + 0.685 * scale_len + 8.0 * k, origin.1),
        width_nut: 42.0 * k,
        width_end: 62.0 * k,
        frets: 20,
        scale_length: scale_len,
        neck_wood: Wood::new(Species::Maple).seed(9),
        board_wood: Wood::new(Species::Rosewood).seed(5),
        inlays: InlayKind::Dots,
        inlay_color: 0xf2ecd8,
        binding: None,
    };
    let maple = Surface::new(Wood::new(Species::Maple).seed(9), Coat::Natural { amber: 0.35 }).worn(wear).relief(2.0, 0.0);
    let hs = headstock(layer, HeadStyle::FenderBass4, nut, k, &maple, TunerKind::Vintage, Metal::Chrome);
    neck(layer, &nk);
    // the pickguard and the parts, in mm in the body's frame
    let b = |x: f32, y: f32| (body_origin.0 + x * k, body_origin.1 + y * k);
    let guard = Path::spline(&[b(68.0, -58.0), b(104.0, -88.0), b(146.0, -88.0), b(196.0, -80.0), b(238.0, -62.0), b(258.0, -24.0), b(252.0, 24.0), b(262.0, 70.0), b(240.0, 98.0), b(198.0, 94.0), b(150.0, 106.0), b(104.0, 106.0), b(74.0, 82.0), b(66.0, 40.0), b(66.0, -20.0)], true);
    let screws = [b(76.0, -56.0), b(150.0, -78.0), b(240.0, -56.0), b(246.0, 80.0), b(150.0, 96.0), b(80.0, 70.0)];
    pickguard(layer, &guard, if wear > 0.4 { Guard::AgedWhite } else { Guard::ThreePlyWhite }, &screws, 6);
    pickup(layer, PickupKind::SplitCoil, b(150.0, -4.0), 22.0 * k, 104.0 * k, 0x151515);
    let plate = Path::spline(&[b(226.0, 56.0), b(276.0, 50.0), b(330.0, 72.0), b(334.0, 118.0), b(300.0, 134.0), b(250.0, 122.0)], true);
    control_plate(layer, &plate, Metal::Chrome, &[b(236.0, 64.0), b(322.0, 78.0), b(310.0, 124.0), b(258.0, 116.0)]);
    knob_top(layer, KnobTop::Skirted(0x0f0f10), b(268.0, 82.0), 13.0 * k, 40.0);
    knob_top(layer, KnobTop::Skirted(0x0f0f10), b(302.0, 102.0), 13.0 * k, -20.0);
    strap_button(layer, b(408.0, -2.0));
    strap_button(layer, b(46.0, -128.0));
    // strings: from each tuner post, through the nut, to its saddle
    let bridge_c = (bridge_x, origin.1);
    let kinds = [StringKind::Roundwound(Metal::Nickel); 4];
    let gauges = [2.5, 2.1, 1.7, 1.4];
    let nut_off = [-15.0f32, -5.0, 5.0, 15.0].map(|v| v * k * 0.9);
    let br_off = [-28.5f32, -9.5, 9.5, 28.5].map(|v| v * k * 0.9);
    bridge(layer, BridgeKind::BassVintage, bridge_c, 74.0 * k, 4);
    for i in 0..4 {
        let post = hs.posts[i];
        let nut_pt = (nut.0, nut.1 + nut_off[i]);
        let end = (bridge_x - 4.0 * k, origin.1 + br_off[i]);
        string(layer, post, nut_pt, gauges[i] * 0.8, kinds[i], false);
        string(layer, nut_pt, end, gauges[i], kinds[i], true);
    }
}

pub fn instrument_canvas(w: f32, h: f32, scale: f32, draw: &dyn Fn(&mut Layer)) -> Canvas {
    let mut l = Layer::new(w, h, scale);
    draw(&mut l);
    l.to_canvas()
}

// ---- keys ------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// Ivory (aged: a faint grain and yellowing) whites and ebony blacks: a piano's
    Ivory,
    /// Plastic whites and blacks: a synthesizer's or a Rhodes'
    Plastic,
    /// Waterfall keys, square at the front, as on an organ or a vintage synthesizer
    Waterfall,
}

fn is_white(midi: u32) -> bool {
    matches!(midi % 12, 0 | 2 | 4 | 5 | 7 | 9 | 11)
}

/// A keyboard of keys from MIDI note `first` to `last` in `rect` (x, y, w, h), the back (where the keys disappear under
/// the key-slip) at the top and the front at the bottom. `pressed` lists the notes that sound: they sit lower and darker
pub fn keyboard(layer: &mut Layer, rect: (f32, f32, f32, f32), first: u32, last: u32, kind: KeyKind, pressed: &[u32]) {
    let (x, y, w, h) = rect;
    let whites: Vec<u32> = (first..=last).filter(|&n| is_white(n)).collect();
    let nw = whites.len().max(1) as f32;
    let ww = w / nw;
    // the key bed: dark felt under the gaps, and a shadow where the keys go under the slip
    let bed = Mask::from_path(&Path::rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0), layer.scale);
    felt(layer, &bed, 0x1a1210);
    let gap = (ww * 0.07).clamp(0.45, 1.0);
    let (white_light, white_dark, front_lip) = match kind {
        KeyKind::Ivory => (0xf3ecd6, 0xe0d4b2, 0xcfc29f),
        KeyKind::Plastic => (0xf4f3ee, 0xe2e1da, 0xc8c7bf),
        KeyKind::Waterfall => (0xf1efe4, 0xdddbcc, 0xbab8a8),
    };
    let round = if kind == KeyKind::Waterfall { 0.4 } else { (ww * 0.12).min(2.2) };
    let lip = if kind == KeyKind::Waterfall { h * 0.06 } else { h * 0.045 };
    for (i, &n) in whites.iter().enumerate() {
        let down = if pressed.contains(&n) { 1.4 } else { 0.0 };
        let kx = x + i as f32 * ww + gap / 2.0;
        let m = Mask::from_path(&Path::rrect(kx, y + down, ww - gap, h - down, round), layer.scale);
        let relief = Relief::new(&m, &[(1.0, 0.7)]).with_ao(0.05);
        let seed = n;
        let top = rgb(white_light);
        let bottom = rgb(white_dark);
        let press = if down > 0.0 { 0.9 } else { 1.0 };
        let yy0 = y;
        shade_surface(layer, &m, &relief, Gloss { spec: 0.18, shin: 30.0, env: 0.0, ..Gloss::SATIN }, &move |px, py| {
            let t = ((py - yy0) / h).clamp(0.0, 1.0);
            let mut c = mix(bottom, top, smooth(t, 0.0, 0.55) * 0.5 + 0.5 * (1.0 - t));
            if kind == KeyKind::Ivory {
                let g = vnoise(px * 3.0, py * 0.08, seed);
                c = scale_rgb(mix(c, rgb(0xe6d6a8), (g - 0.4).max(0.0) * 0.6), 1.0 - (vnoise(px * 5.0, py * 0.2, seed + 5) - 0.5) * 0.05);
            }
            scale_rgb(c, press)
        });
        // the front face, in shadow
        let lip_rect = Mask::from_path(&Path::rrect(kx, y + h - lip + down * 0.2, ww - gap, lip, round.min(1.2)), layer.scale);
        layer.fill_color(&lip_rect, with_alpha(rgb(front_lip), 0.9));
        layer.fill_color(&Mask::from_path(&Path::rect(kx, y + h - lip, ww - gap, 0.5), layer.scale), Rgba::alpha(0, 0, 0, 50));
    }
    // a soft shadow under the key-slip across the whole keyboard
    let band = Mask::from_path(&Path::rect(x, y, w, h * 0.12), layer.scale).blurred(h * 0.05);
    layer.fill(&band, &|_, _| Rgba::alpha(0, 0, 0, 90));
    // the black keys
    let offsets = |pc: u32| -> f32 {
        match pc {
            1 => -0.13,
            3 => 0.13,
            6 => -0.16,
            8 => 0.0,
            10 => 0.16,
            _ => 0.0,
        }
    };
    let bw = ww * 0.58;
    let bh = h * 0.62;
    let mut blacks = Vec::new();
    for n in first..=last {
        if is_white(n) {
            continue;
        }
        // the white key just below this note
        let below = whites.iter().position(|&wn| wn + 1 == n);
        let Some(i) = below else { continue };
        let cx = x + (i as f32 + 1.0) * ww + offsets(n % 12) * ww;
        blacks.push((n, cx));
    }
    for &(n, cx) in &blacks {
        let down = if pressed.contains(&n) { 1.0 } else { 0.0 };
        let m = Mask::from_path(&Path::rrect(cx - bw / 2.0, y + down, bw, bh - down * 0.5, (bw * 0.12).min(1.4)), layer.scale);
        layer.drop_shadow(&m, 1.2, 2.2 - down, 1.6, 0.55);
    }
    for &(n, cx) in &blacks {
        let down = if pressed.contains(&n) { 1.0 } else { 0.0 };
        let body = Mask::from_path(&Path::rrect(cx - bw / 2.0, y + down, bw, bh - down * 0.5, (bw * 0.12).min(1.4)), layer.scale);
        let (c0, c1) = if kind == KeyKind::Ivory { (0x1b1a1c, 0x070707) } else { (0x222225, 0x0a0a0b) };
        let relief = Relief::new(&body, &[(bw * 0.16, 0.9)]).with_ao(0.1);
        let (cc0, cc1) = (rgb(c0), rgb(c1));
        let (top_y, bot_y) = (y, y + bh);
        let seed = n;
        shade_surface(layer, &body, &relief, Gloss { spec: 0.5, shin: 45.0, env: 0.25, ..Gloss::GLOSS }, &move |px, py| {
            let t = ((py - top_y) / (bot_y - top_y)).clamp(0.0, 1.0);
            let c = mix(cc0, cc1, t);
            scale_rgb(c, 1.0 + (vnoise(px * 4.0, py * 0.15, seed) - 0.5) * 0.25)
        });
        // the sloped front of the key: darker, narrower
        let front = Mask::from_path(&Path::rect(cx - bw / 2.0 + bw * 0.12, y + bh * 0.80, bw * 0.76, bh * 0.2 - down * 0.5), layer.scale);
        layer.fill_color(&front, Rgba::alpha(0, 0, 0, 90));
        // the lit top edge, a thin highlight on the flat top
        layer.fill_color(&Mask::from_path(&Path::rect(cx - bw * 0.30, y + bh * 0.06, bw * 0.12, bh * 0.66), layer.scale), Rgba::alpha(255, 255, 255, if kind == KeyKind::Ivory { 38 } else { 26 }));
    }
}

// ---- a grand piano seen from above --------------------------------------------------------------------------------

/// The case outline of a grand piano in plan, in a unit box: x 0 (the straight spine, the bass side) to 1 (the treble
/// side), y 0 (the tail) to 1 (the keyboard end)
fn grand_case_unit() -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (0.0, 1.0, true),
        (0.0, 0.10, false),
        (0.03, 0.035, false),
        (0.12, 0.0, false),
        (0.26, 0.006, false),
        (0.42, 0.05, false),
        (0.56, 0.12, false),
        (0.68, 0.22, false),
        (0.80, 0.34, false),
        (0.90, 0.48, false),
        (0.97, 0.62, false),
        (1.0, 0.78, false),
        (1.0, 1.0, true),
    ];
    Path::spline_corners(pts, true)
}

/// A grand piano seen from above, in `rect` (x, y, w, h; a concert grand is about 0.58 as wide as long): black polished
/// lacquer, the harp with its gilded plate and fan of strings, the keyboard and the open lid. `lid_open` raises the lid
/// on its prop (we see it foreshortened over the bass side); `pressed` lists the notes that sound
pub fn grand_piano(layer: &mut Layer, rect: (f32, f32, f32, f32), lid_open: bool, pressed: &[u32]) {
    let (rx, ry, rw, rh) = rect;
    let g = |u: f32, v: f32| (rx + u * rw, ry + v * rh);
    let case = grand_case_unit().map(&|p| g(p.0, p.1));
    let case_mask = Mask::from_path(&case, layer.scale);
    layer.drop_shadow(&case_mask, 6.0, 12.0, 16.0, 0.6);
    lacquer(layer, &case_mask, 0x0b0b0d, 3.0, 40.0);
    // the inside of the case: the soundboard and the gilded plate, under the rim's inner edge
    let rim = rw * 0.035;
    let inner = case.offset(-rim);
    let front_cut = Path::rect(rx - 20.0, ry + rh * 0.872, rw + 40.0, rh);
    let inner_mask = Mask::from_path(&inner, layer.scale).minus(&Mask::from_path(&front_cut, layer.scale));
    let sb = Wood::new(Species::Spruce).angle(90.0).seed(12).scale(1.0);
    let sbf = wood_fn(sb);
    layer.fill(&inner_mask, &|x, y| scale_rgb(sbf(x, y), 0.72));
    // the rim's inner shoulder: a shadow on the soundboard from the rim
    let sh = inner_mask.minus(&inner_mask.translated(2.5, 4.0)).blurred(3.0).intersect(&inner_mask);
    layer.fill_color(&sh, Rgba::alpha(0, 0, 0, 150));
    // the cast-iron plate
    let plate_path = Path::spline_corners(
        &[
            (0.07, 0.83, true),
            (0.07, 0.22, false),
            (0.13, 0.08, false),
            (0.30, 0.07, false),
            (0.50, 0.15, false),
            (0.70, 0.30, false),
            (0.86, 0.50, false),
            (0.92, 0.66, false),
            (0.93, 0.83, true),
        ]
        .map(|p| (rx + p.0 * rw, ry + p.1 * rh, p.2)),
        true,
    );
    let plate_mask = Mask::from_path(&plate_path, layer.scale).intersect(&inner_mask);
    layer.drop_shadow(&plate_mask, 1.5, 3.0, 3.0, 0.5);
    let relief = Relief::new(&plate_mask, &[(2.2, 1.1), (10.0, 0.25)]);
    shade_surface(layer, &plate_mask, &relief, Gloss { env: 0.5, spec: 0.35, shin: 30.0, curve: 0.4, ..Gloss::METAL }, &|x, y| {
        let n = fbm(x * 0.04, y * 0.04, 31, 3);
        scale_rgb(mix(rgb(0xf0cc6a), rgb(0xd49c3c), n), 1.5)
    });
    // the plate's openings: braced windows through which the soundboard shows
    for &(u, v, a, b) in &[(0.30, 0.30, 0.05, 0.035), (0.52, 0.42, 0.06, 0.04), (0.73, 0.58, 0.045, 0.045), (0.22, 0.58, 0.04, 0.05), (0.46, 0.66, 0.05, 0.045), (0.74, 0.76, 0.04, 0.03)] {
        let hole = Mask::from_path(&Path::ellipse(rx + u * rw, ry + v * rh, a * rw, b * rh), layer.scale).intersect(&plate_mask);
        layer.fill(&hole, &|x, y| scale_rgb(sbf(x, y), 0.3));
        let rimm = hole.minus(&hole.translated(1.2, 1.8)).blurred(1.2).intersect(&hole);
        layer.fill_color(&rimm, Rgba::alpha(0, 0, 0, 160));
    }
    // the strings: a fan from the pin block to the bridge, the bass strings overstrung across the rest
    let pin_y = 0.845;
    let treble_n = 66;
    for i in 0..treble_n {
        let u = i as f32 / (treble_n - 1) as f32;
        let xp = 0.27 + 0.66 * u;
        let far = 0.78 - 0.62 * (1.0 - u).powf(1.35);
        let a = g(xp, pin_y);
        let b = g(xp + 0.012 * (1.0 - u), far);
        string(layer, a, b, if u < 0.35 { 0.6 } else { 0.45 }, StringKind::Plain, false);
    }
    for i in 0..22 {
        let u = i as f32 / 21.0;
        let a = g(0.10 + 0.17 * u, pin_y);
        let b = g(0.07 + 0.30 * (u * 0.8 + 0.2) + 0.12, 0.10 + 0.13 * (1.0 - u));
        string(layer, a, b, 0.85 - 0.3 * u, StringKind::Bronze, false);
    }
    // the bridges: maple strips curved along the strings' far ends, with their pins
    let long_bridge: Vec<P> = (0..40)
        .map(|i| {
            let u = i as f32 / 39.0;
            g(0.27 + 0.66 * u + 0.012 * (1.0 - u), 0.78 - 0.62 * (1.0 - u).powf(1.35))
        })
        .collect();
    let bm = Mask::stroke(&long_bridge, rw * 0.018, layer.scale);
    layer.drop_shadow(&bm, 0.8, 1.6, 1.6, 0.5);
    paint_wood(layer, &bm, Wood::new(Species::Maple).seed(2).angle(70.0), Gloss::SATIN, 1.6);
    for p in long_bridge.iter() {
        pole_piece(layer, *p, 0.5, Metal::Brass);
    }
    let bass_bridge_pts: Vec<P> = (0..16)
        .map(|i| {
            let u = i as f32 / 15.0;
            g(0.19 + 0.25 * u, 0.23 - 0.14 * u)
        })
        .collect();
    let bbm = Mask::stroke(&bass_bridge_pts, rw * 0.018, layer.scale);
    layer.drop_shadow(&bbm, 0.8, 1.6, 1.6, 0.5);
    paint_wood(layer, &bbm, Wood::new(Species::Maple).seed(3).angle(0.0), Gloss::SATIN, 1.6);
    // the capo bar and the pins above the strings' front end
    let capo = Mask::stroke(&[g(0.08, pin_y - 0.045), g(0.93, pin_y - 0.045)], rw * 0.012, layer.scale);
    metal_with(layer, &capo, Metal::Brass, 2.0, 1.2, 0.0);
    for i in 0..88 {
        let u = i as f32 / 87.0;
        let p = g(0.11 + 0.82 * u, pin_y + 0.02);
        pole_piece(layer, p, (rw * 0.0018).max(0.9), Metal::Nickel);
    }
    // the fallboard and key-slip, the keyboard, the music desk
    let fall = Mask::from_path(&Path::rect(rx, ry + rh * 0.872, rw, rh * 0.128), layer.scale).intersect(&case_mask);
    lacquer(layer, &fall, 0x0c0c0e, 2.4, 20.0);
    let kb = (rx + rw * 0.088, ry + rh * 0.915, rw * 0.824, rh * 0.078);
    keyboard(layer, kb, 21, 108, KeyKind::Ivory, pressed);
    let slip = Mask::from_path(&Path::rect(rx + rw * 0.088, ry + rh * 0.895, rw * 0.824, rh * 0.021), layer.scale);
    lacquer(layer, &slip, 0x0e0e10, 1.2, 4.0);
    let desk = Mask::from_path(&Path::rrect(rx + rw * 0.20, ry + rh * 0.838, rw * 0.6, rh * 0.026, 2.0), layer.scale);
    layer.drop_shadow(&desk, 1.0, 2.2, 2.4, 0.5);
    lacquer(layer, &desk, 0x0d0d0f, 1.6, 6.0);
    // the open lid, foreshortened over the bass side, on its prop
    if lid_open {
        let k = 0.27;
        let lid = grand_case_unit().map(&|p| (rx + p.0 * k * rw, ry + (p.1 * 0.86 - 0.004) * rh));
        let lid_mask = Mask::from_path(&lid, layer.scale);
        // the lid's shadow falls on the inside of the case
        layer.drop_shadow(&lid_mask, 7.0, 5.0, 8.0, 0.55);
        lacquer(layer, &lid_mask, 0x0d0d0f, 2.4, 12.0);
        // the prop stick
        let stick = Mask::stroke(&[g(0.30, 0.50), g(0.36, 0.66)], 1.8, layer.scale);
        metal_with(layer, &stick, Metal::Brass, 1.0, 1.0, 0.0);
        // the hinge line along the spine
        let hinge = Mask::stroke(&[g(0.0, 0.12), g(0.0, 0.82)], 1.4, layer.scale);
        metal_with(layer, &hinge, Metal::Brass, 1.0, 1.0, 0.0);
    }
}

// ---- electric-piano cabinets -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpKind {
    /// A Rhodes suitcase: black tolex lid, a brushed metal name rail above the keys
    Rhodes,
    /// A Wurlitzer 200A: moulded plastic in two greys, a control panel on the left
    Wurlitzer,
    /// A Clavinet: a black plastic deck between wooden end cheeks, a bank of rocker switches
    Clavinet,
}

/// An electric piano seen from above in `rect` (x, y, w, h): the cabinet, its name rail or panel (empty: the model's
/// name is drawn over it with [`Logo`]) and the keyboard. Returns the rectangle of the name area (x, y, w, h)
pub fn ep_cabinet(layer: &mut Layer, rect: (f32, f32, f32, f32), kind: EpKind, pressed: &[u32]) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = rect;
    let body = Mask::from_path(&Path::rrect(x, y, w, h, 8.0), layer.scale);
    layer.drop_shadow(&body, 3.0, 6.0, 9.0, 0.55);
    match kind {
        EpKind::Rhodes => {
            tolex_cover(layer, &body, 0x151517, 6.0);
            let lid = Mask::from_path(&Path::rrect(x + w * 0.014, y + h * 0.03, w * 0.972, h * 0.55, 7.0), layer.scale);
            layer.drop_shadow(&lid, 0.8, 1.6, 2.0, 0.4);
            tolex_cover(layer, &lid, 0x1b1b1e, 4.0);
            layer.line((x + w * 0.02, y + h * 0.52), (x + w * 0.98, y + h * 0.52), 0.8, Rgba::alpha(0, 0, 0, 160));
            let rail = Mask::from_path(&Path::rrect(x + w * 0.01, y + h * 0.60, w * 0.98, h * 0.08, 1.6), layer.scale);
            layer.drop_shadow(&rail, 0.8, 1.6, 1.8, 0.5);
            metal_with(layer, &rail, Metal::Steel, 1.8, 1.0, 1.0);
            let cut = Mask::from_path(&Path::rect(x + w * 0.012, y + h * 0.628, w * 0.976, h * 0.026), layer.scale);
            layer.fill_color(&cut, Rgba::alpha(10, 10, 12, 210));
            for s in [0.03f32, 0.97] {
                screw_head(layer, (x + w * s, y + h * 0.64), 2.0, Metal::Chrome, true, 20.0 + s * 90.0);
            }
            let kbd = (x + w * 0.05, y + h * 0.70, w * 0.90, h * 0.26);
            keyboard(layer, kbd, 28, 100, KeyKind::Plastic, pressed);
            (x + w * 0.20, y + h * 0.628, w * 0.6, h * 0.026)
        }
        EpKind::Wurlitzer => {
            plastic(layer, &body, 0x2c2e31, 6.0, Gloss::SATIN.with_sheen(0.1));
            let deck = Mask::from_path(&Path::rrect(x + w * 0.014, y + h * 0.03, w * 0.972, h * 0.55, 6.0), layer.scale);
            plastic(layer, &deck, 0x3a3d41, 4.0, Gloss::SATIN.with_sheen(0.12));
            layer.line((x + w * 0.02, y + h * 0.5), (x + w * 0.98, y + h * 0.5), 0.9, Rgba::alpha(0, 0, 0, 150));
            let panel = Mask::from_path(&Path::rrect(x + w * 0.03, y + h * 0.585, w * 0.40, h * 0.105, 2.0), layer.scale);
            layer.drop_shadow(&panel, 0.8, 1.5, 1.8, 0.5);
            plastic(layer, &panel, 0x8d8f90, 1.6, Gloss::SATIN);
            knob_top(layer, KnobTop::Barrel(0x1a1a1b), (x + w * 0.10, y + h * 0.638), h * 0.034, 40.0);
            knob_top(layer, KnobTop::Barrel(0x1a1a1b), (x + w * 0.19, y + h * 0.638), h * 0.034, -30.0);
            selector_switch(layer, SwitchKind::Slide, (x + w * 0.31, y + h * 0.638), 0.0);
            let strip = Mask::from_path(&Path::rrect(x + w * 0.47, y + h * 0.60, w * 0.50, h * 0.07, 2.0), layer.scale);
            plastic(layer, &strip, 0x23252a, 1.4, Gloss::SATIN);
            let kbd = (x + w * 0.05, y + h * 0.71, w * 0.90, h * 0.25);
            keyboard(layer, kbd, 33, 96, KeyKind::Plastic, pressed);
            (x + w * 0.50, y + h * 0.612, w * 0.44, h * 0.044)
        }
        EpKind::Clavinet => {
            paint_wood(layer, &body, Wood::new(Species::Walnut).seed(5).angle(90.0), Gloss::SATIN, 4.0);
            let cheek = w * 0.055;
            let deck = Mask::from_path(&Path::rrect(x + cheek, y + h * 0.02, w - 2.0 * cheek, h * 0.96, 3.0), layer.scale);
            layer.drop_shadow(&deck, 0.6, 1.2, 1.6, 0.4);
            plastic(layer, &deck, 0x1b1b1d, 3.0, Gloss::SATIN.with_sheen(0.1));
            let upper = Mask::from_path(&Path::rrect(x + cheek + 6.0, y + h * 0.06, w - 2.0 * cheek - 12.0, h * 0.48, 3.0), layer.scale);
            plastic(layer, &upper, 0x232326, 2.0, Gloss::SATIN);
            for i in 0..5 {
                let rx = x + cheek + 18.0 + i as f32 * (w * 0.032);
                let r = Mask::from_path(&Path::rrect(rx, y + h * 0.12, w * 0.022, h * 0.12, 1.5), layer.scale);
                layer.drop_shadow(&r, 0.4, 0.8, 1.0, 0.4);
                plastic(layer, &r, if i % 2 == 0 { 0xe8e6dc } else { 0x1e1e20 }, 1.2, Gloss::GLOSS);
            }
            for i in 0..4 {
                knob_top(layer, KnobTop::Barrel(0x101011), (x + w * 0.62 + i as f32 * w * 0.07, y + h * 0.17), h * 0.036, i as f32 * 40.0 - 40.0);
            }
            let strip = Mask::from_path(&Path::rrect(x + cheek + 6.0, y + h * 0.56, w - 2.0 * cheek - 12.0, h * 0.07, 1.6), layer.scale);
            metal_with(layer, &strip, Metal::Steel, 1.4, 1.0, 1.0);
            let kbd = (x + cheek + 8.0, y + h * 0.66, w - 2.0 * cheek - 16.0, h * 0.30);
            keyboard(layer, kbd, 29, 88, KeyKind::Plastic, pressed);
            (x + w * 0.35, y + h * 0.575, w * 0.3, h * 0.04)
        }
    }
}

// ---- logos -----------------------------------------------------------------------------------------------------

/// How a logo's ink looks on the instrument
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogoInk {
    /// Flat paint or decal in the colour
    Paint(u32),
    /// A decal with an outline: (fill, edge)
    Decal(u32, u32),
    /// Gilded letters (brass-gold, lit)
    Gold,
    /// Chrome lettering, raised
    Chrome,
    /// Pearl inlay set in the wood
    Pearl,
    /// Engraved: dark and recessed
    Engraved,
}

/// A brand mark as vector paths in a box `aspect` wide and 1 high: pen strokes (written, smoothed) and filled outlines.
/// Draw the actual logos per model with [`Logo::from_strokes`] (scripts, hand-lettered words), [`Logo::from_svg_path`]
/// (any outline: a path in the SVG path notation, `M L H V C Q Z` absolute and relative) or [`Logo::block_text`] (the
/// kit's stroke capitals), then [`Logo::draw`] it in any ink
#[derive(Clone, Debug, Default)]
pub struct Logo {
    /// The pen strokes: polylines in the unit box (smoothed when drawn)
    pub strokes: Vec<Vec<P>>,
    /// The filled shapes, in the unit box
    pub fills: Vec<Path>,
    pub aspect: f32,
    /// The pen's width relative to the logo's height; and its calligraphic nib angle in degrees (None: round pen)
    pub pen: f32,
    pub nib: Option<f32>,
}

impl Logo {
    /// A logo written with a pen: each stroke is a list of points in the unit box (x 0..`aspect`, y 0..1, y down)
    pub fn from_strokes(strokes: &[&[P]], aspect: f32, pen: f32, nib: Option<f32>) -> Logo {
        Logo { strokes: strokes.iter().map(|s| s.to_vec()).collect(), fills: Vec::new(), aspect, pen, nib }
    }

    /// A logo from SVG path data in a `view` box of (width, height) (paths with several subpaths are fine; y down)
    pub fn from_svg_path(d: &str, view: (f32, f32)) -> Logo {
        let mut path = parse_svg_path(d);
        let (vw, vh) = view;
        path = path.map(&|p| (p.0 / vh, p.1 / vh));
        Logo { strokes: Vec::new(), fills: vec![path], aspect: vw / vh, pen: 0.1, nib: None }
    }

    /// `text` in the kit's stroke capitals (letters, digits and a few signs), `pen` relative to the height
    pub fn block_text(text: &str, pen: f32) -> Logo {
        let mut strokes = Vec::new();
        let mut x = 0.0f32;
        for ch in text.chars() {
            let (gs, gw) = glyph_of(ch);
            for s in gs {
                strokes.push(s.iter().map(|&(px, py)| ((x + px as f32) / 6.0, py as f32 / 6.0)).collect());
            }
            x += gw + 1.7;
        }
        Logo { strokes, fills: Vec::new(), aspect: (x - 1.7).max(0.1) / 6.0, pen, nib: None }
    }

    fn smoothed(points: &[P]) -> Vec<P> {
        if points.len() < 3 {
            return points.to_vec();
        }
        let p = Path::spline(points, false);
        p.subpaths.into_iter().next().unwrap_or_default()
    }

    /// The mask of the logo with its top-left corner at `at`, `height` px tall, turned by `angle` degrees about its centre
    pub fn mask(&self, at: P, height: f32, angle: f32, scale: f32) -> Mask {
        let aspect = self.aspect;
        let center = (at.0 + aspect * height / 2.0, at.1 + height / 2.0);
        let place = |p: P| -> P {
            let q = (at.0 + p.0 * height, at.1 + p.1 * height);
            let (s, c) = angle.to_radians().sin_cos();
            (center.0 + (q.0 - center.0) * c - (q.1 - center.1) * s, center.1 + (q.0 - center.0) * s + (q.1 - center.1) * c)
        };
        let mut mask = Mask::empty(scale);
        for s in &self.strokes {
            let pts: Vec<P> = Logo::smoothed(s).into_iter().map(place).collect();
            let widths: Vec<f32> = (0..pts.len())
                .map(|i| {
                    let base = self.pen * height;
                    match self.nib {
                        None => base,
                        Some(nib) => {
                            let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(pts.len() - 1)]);
                            let dir = (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
                            base * (0.28 + 0.72 * (dir - nib - angle).to_radians().sin().abs())
                        }
                    }
                })
                .collect();
            mask = mask.union(&Mask::stroke_var(&pts, &widths, scale));
        }
        for f in &self.fills {
            mask = mask.union(&Mask::from_path(&f.map(&|p| place(p)), scale));
        }
        mask
    }

    /// Draws the logo on `layer` in `ink`
    pub fn draw(&self, layer: &mut Layer, at: P, height: f32, angle: f32, ink: LogoInk) {
        let m = self.mask(at, height, angle, layer.scale);
        let r = (height * self.pen * 0.5).max(0.7);
        match ink {
            LogoInk::Paint(c) => layer.fill_color(&m, rgb(c)),
            LogoInk::Decal(c, edge) => {
                let halo = m.blurred(0.6).times(2.2).union(&m);
                layer.fill_color(&halo, rgb(edge));
                layer.fill_color(&m, rgb(c));
            }
            LogoInk::Gold => {
                layer.drop_shadow(&m, 0.5, 0.9, 1.0, 0.45);
                metal_with(layer, &m, Metal::Gold, r, 1.4, 0.6);
            }
            LogoInk::Chrome => {
                layer.drop_shadow(&m, 0.6, 1.0, 1.2, 0.5);
                metal_with(layer, &m, Metal::Chrome, r, 1.5, 0.6);
            }
            LogoInk::Pearl => {
                layer.drop_shadow(&m, 0.3, 0.5, 0.7, 0.4);
                let relief = Relief::new(&m, &[(r, 0.9)]).with_ao(0.1);
                shade_surface(layer, &m, &relief, Gloss { spec: 0.4, shin: 30.0, env: 0.1, ..Gloss::SATIN }, &|x, y| {
                    mix(rgb(0xf2ecdc), mix(rgb(0xf0d6e6), rgb(0xcfe8e2), vnoise(x * 0.4, y * 0.4, 8)), 0.3)
                });
            }
            LogoInk::Engraved => {
                let lit = m.translated(0.6, 0.9).minus(&m);
                layer.fill_color(&lit, Rgba::alpha(255, 255, 255, 60));
                layer.fill_color(&m, Rgba::alpha(10, 8, 8, 215));
            }
        }
    }
}

fn parse_svg_path(d: &str) -> Path {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            tokens.push(ch.to_string());
        } else if ch == ',' || ch.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else if ch == '-' && !cur.is_empty() && !cur.ends_with('e') {
            tokens.push(std::mem::take(&mut cur));
            cur.push(ch);
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let mut path = Path::new();
    let (mut cx, mut cy) = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut i = 0;
    let mut cmd = 'M';
    let num = |tokens: &Vec<String>, i: &mut usize| -> f32 {
        let v = tokens.get(*i).and_then(|t| t.parse::<f32>().ok()).unwrap_or(0.0);
        *i += 1;
        v
    };
    while i < tokens.len() {
        if tokens[i].len() == 1 && tokens[i].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            cmd = tokens[i].chars().next().unwrap_or('M');
            i += 1;
            if cmd == 'Z' || cmd == 'z' {
                (cx, cy) = start;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let (x, y) = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                path.move_to((x, y));
                (cx, cy) = (x, y);
                start = (x, y);
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let (x, y) = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                path.line_to((x, y));
                (cx, cy) = (x, y);
            }
            'H' => {
                let x = ox + num(&tokens, &mut i);
                path.line_to((x, cy));
                cx = x;
            }
            'V' => {
                let y = oy + num(&tokens, &mut i);
                path.line_to((cx, y));
                cy = y;
            }
            'C' => {
                let c1 = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                let c2 = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                let p = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                path.cubic_to(c1, c2, p);
                (cx, cy) = p;
            }
            'Q' => {
                let c1 = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                let p = (ox + num(&tokens, &mut i), oy + num(&tokens, &mut i));
                path.quad_to(c1, p);
                (cx, cy) = p;
            }
            _ => {
                i += 1;
            }
        }
    }
    path
}

// ---- the catalogue page ------------------------------------------------------------------------------------------

/// The size of the instruments' catalogue page
pub const CATALOGUE_SIZE: (f32, f32) = (1120.0, 1760.0);

fn tile(layer: &Layer, x: f32, y: f32, w: f32, h: f32, r: f32) -> Mask {
    Mask::from_path(&Path::rrect(x, y, w, h, r), layer.scale)
}

/// The whole page: two demo drawings (a Precision-style bass, a grand piano seen from above with its lid open) and a
/// swatch of every material, part and finish of the kit. Drawn over `c`, which must be [`CATALOGUE_SIZE`] logical px
pub fn catalogue_page(c: &mut Canvas) {
    use crate::rackkit::{Align, gradient_rect, text, text_bold};
    let s = c.scale;
    let (w, h) = CATALOGUE_SIZE;
    gradient_rect(c, 0.0, 0.0, w, h, Rgba::hex(0x3f4247), Rgba::hex(0x232529));
    let ink = 0xd4d6da;
    text_bold(c, 12.0, 8.0, "INSTRUMENTS: THE DRAWING KIT", 9.0, ink, Align::Left);

    // the Precision-style bass
    let mut bass = Layer::new(1100.0, 340.0, s);
    draw_precision_bass(&mut bass, (14.0, 172.0), 0.9, 0.0);
    bass.draw_on(c, 10.0, 24.0);
    text(c, 14.0, 364.0, "PRECISION-STYLE BASS: ALDER, THREE-TONE BURST, ROSEWOOD BOARD, THREE-PLY GUARD, SPLIT-COIL", 4.4, ink, Align::Left);

    // the grand piano
    let mut piano = Layer::new(420.0, 680.0, s);
    grand_piano(&mut piano, (30.0, 14.0, 360.0, 640.0), true, &[60, 64, 67]);
    piano.draw_on(c, 10.0, 380.0);
    text(c, 14.0, 1060.0, "GRAND PIANO FROM ABOVE: BLACK LACQUER, OPEN LID, GILDED PLATE, THREE KEYS DOWN", 4.4, ink, Align::Left);

    // the materials
    let mut m = Layer::new(680.0, 680.0, s);
    let mut labels: Vec<(f32, f32, &str)> = Vec::new();
    let woods: [(&str, Wood); 11] = [
        ("ALDER", Wood::new(Species::Alder).seed(2)),
        ("ASH", Wood::new(Species::Ash).seed(3)),
        ("MAPLE", Wood::new(Species::Maple).seed(4)),
        ("MAHOGANY", Wood::new(Species::Mahogany).seed(5)),
        ("ROSEWOOD", Wood::new(Species::Rosewood).seed(6)),
        ("EBONY", Wood::new(Species::Ebony).seed(7)),
        ("SPRUCE TOP", Wood::new(Species::Spruce).seed(8).angle(90.0)),
        ("WALNUT", Wood::new(Species::Walnut).seed(9)),
        ("FLAME", Wood::new(Species::Maple).figure(Figure::Flame).seed(10).dyed(0xb4631a, 0.45)),
        ("QUILT", Wood::new(Species::Maple).figure(Figure::Quilt).seed(11).dyed(0x1f5d86, 0.25)),
        ("BIRDSEYE", Wood::new(Species::Maple).figure(Figure::Birdseye).seed(12)),
    ];
    labels.push((0.0, 0.0, "WOODS"));
    for (i, (name, wd)) in woods.iter().enumerate() {
        let x = i as f32 * 62.0;
        let t = tile(&m, x, 10.0, 56.0, 56.0, 6.0);
        paint_wood(&mut m, &t, *wd, Gloss::GLOSS, 3.0);
        labels.push((x, 68.0, name));
    }
    labels.push((0.0, 84.0, "FINISHES OVER ALDER"));
    let base = Wood::new(Species::Alder).seed(21);
    let ash = Wood::new(Species::Ash).seed(22);
    let finishes: [(&str, Surface); 7] = [
        ("TWO-TONE BURST", Surface::new(base, Coat::Sunburst { inner: None, mid: 0x1c0d07, outer: 0x1c0d07, width: 22.0 })),
        ("THREE-TONE BURST", Surface::new(base, Coat::Sunburst { inner: Some(0xe9b24c), mid: 0xc4551c, outer: 0x1c0b07, width: 24.0 })),
        ("TRANSLUCENT", Surface::new(ash, Coat::Translucent { tint: 0x1d5a9a, amount: 0.8 })),
        ("SOLID NITRO", Surface::new(base, Coat::Solid { color: 0xcc3a2a })),
        ("METALLIC", Surface::new(base, Coat::Metallic { color: 0x2c8a6a, flake: 1.0 }).gloss(Gloss::MIRROR)),
        ("RELIC", Surface::new(base, Coat::Solid { color: 0xe6dcc0 }).worn(0.9)),
        ("NATURAL", Surface::new(ash, Coat::Natural { amber: 0.4 })),
    ];
    for (i, (name, sf)) in finishes.iter().enumerate() {
        let x = i as f32 * 96.0;
        let t = tile(&m, x, 96.0, 88.0, 56.0, 20.0);
        m.drop_shadow(&t, 1.5, 3.0, 4.0, 0.5);
        paint_surface(&mut m, &t, &sf.relief(3.0, 14.0));
        labels.push((x, 154.0, name));
    }
    labels.push((0.0, 170.0, "METALS"));
    for (i, (name, mt)) in [("CHROME", Metal::Chrome), ("NICKEL", Metal::Nickel), ("BRASS", Metal::Brass), ("GOLD", Metal::Gold), ("STEEL", Metal::Steel), ("AGED", Metal::Aged), ("BLACK", Metal::BlackChrome)].into_iter().enumerate() {
        let x = i as f32 * 96.0;
        let t = tile(&m, x, 182.0, 88.0, 40.0, 12.0);
        metal(&mut m, &t, mt, 12.0);
        labels.push((x, 224.0, name));
    }
    labels.push((0.0, 240.0, "LACQUER, PLASTIC, TOLEX, TORTOISE, FELT"));
    let t = tile(&m, 0.0, 252.0, 88.0, 44.0, 10.0);
    lacquer(&mut m, &t, 0x0b0b0d, 3.0, 20.0);
    let t = tile(&m, 96.0, 252.0, 88.0, 44.0, 10.0);
    plastic(&mut m, &t, 0x2c2e31, 5.0, Gloss::SATIN.with_sheen(0.1));
    let t = tile(&m, 192.0, 252.0, 88.0, 44.0, 10.0);
    tolex_cover(&mut m, &t, 0x161618, 5.0);
    let t = tile(&m, 288.0, 252.0, 88.0, 44.0, 10.0);
    tortoiseshell(&mut m, &t, 4);
    let t = tile(&m, 384.0, 252.0, 88.0, 44.0, 6.0);
    felt(&mut m, &t, 0x7a1f1c);
    let t = tile(&m, 480.0, 252.0, 88.0, 44.0, 10.0);
    plastic(&mut m, &t, 0xd8d2b8, 5.0, Gloss::GLOSS);
    for (i, n) in ["PIANO BLACK", "MOULDED", "TOLEX", "TORTOISE", "FELT", "IVOROID"].iter().enumerate() {
        labels.push((i as f32 * 96.0, 298.0, n));
    }
    labels.push((0.0, 314.0, "PICKGUARDS"));
    let guards = [("3-PLY WHITE", Guard::ThreePlyWhite), ("3-PLY BLACK", Guard::ThreePlyBlack), ("MINT 3-PLY", Guard::MintGreen), ("TORTOISE", Guard::Tortoise), ("PEARLOID", Guard::Pearloid), ("AGED WHITE", Guard::AgedWhite), ("BLACK", Guard::Black)];
    for (i, (name, g)) in guards.into_iter().enumerate() {
        let x = i as f32 * 96.0;
        let p = Path::rrect(x + 4.0, 326.0, 80.0, 44.0, 14.0);
        pickguard(&mut m, &p, g, &[(x + 14.0, 338.0), (x + 74.0, 358.0)], 7 + i as u32);
        labels.push((x, 374.0, name));
    }
    labels.push((0.0, 390.0, "STRINGS"));
    let back = tile(&m, 0.0, 402.0, 420.0, 40.0, 4.0);
    paint_wood(&mut m, &back, Wood::new(Species::Rosewood).seed(3), Gloss::SATIN, 2.0);
    let skinds = [StringKind::Plain, StringKind::Roundwound(Metal::Nickel), StringKind::Roundwound(Metal::Steel), StringKind::Flatwound, StringKind::Nylon, StringKind::Bronze];
    for (i, k) in skinds.into_iter().enumerate() {
        let y = 406.0 + i as f32 * 6.0;
        string(&mut m, (8.0, y), (410.0, y), 2.6 + (i % 3) as f32 * 0.4, k, true);
    }
    for (i, n) in ["PLAIN", "ROUNDWOUND", "STAINLESS", "FLATWOUND", "NYLON", "BRONZE"].iter().enumerate() {
        labels.push((430.0, 400.0 + i as f32 * 7.0, n));
    }
    labels.push((0.0, 456.0, "KEYS: IVORY, PLASTIC, WATERFALL, ONE KEY DOWN"));
    for (i, k) in [KeyKind::Ivory, KeyKind::Plastic, KeyKind::Waterfall].into_iter().enumerate() {
        keyboard(&mut m, (i as f32 * 226.0, 468.0, 216.0, 56.0), 60, 83, k, if i == 1 { &[64] } else { &[] });
    }
    labels.push((0.0, 534.0, "PICKUPS"));
    let pk = [PickupKind::SingleCoil, PickupKind::SplitCoil, PickupKind::Jazz, PickupKind::HumbuckerCovered, PickupKind::HumbuckerOpen, PickupKind::Lipstick, PickupKind::Soapbar];
    let colors = [0xf0ebd8, 0x151515, 0x151515, 0, 0, 0, 0xe0d9bc];
    for (i, k) in pk.into_iter().enumerate() {
        let x = 10.0 + i as f32 * 96.0;
        let t = tile(&m, x - 6.0, 546.0, 76.0, 92.0, 8.0);
        paint_wood(&mut m, &t, Wood::new(Species::Alder).seed(30 + i as u32).angle(0.0), Gloss::SATIN, 3.0);
        let (pw, ph) = match k {
            PickupKind::SingleCoil => (14.0, 70.0),
            PickupKind::SplitCoil => (30.0, 70.0),
            PickupKind::Jazz => (11.0, 66.0),
            PickupKind::HumbuckerCovered | PickupKind::HumbuckerOpen => (34.0, 66.0),
            PickupKind::Lipstick => (10.0, 70.0),
            PickupKind::Soapbar => (36.0, 66.0),
        };
        pickup(&mut m, k, (x + 32.0, 592.0), pw, ph, colors[i]);
    }
    for (i, n) in ["SINGLE", "SPLIT", "JAZZ", "HUMBUCKER", "OPEN HB", "LIPSTICK", "P-90"].iter().enumerate() {
        labels.push((i as f32 * 96.0, 642.0, n));
    }
    m.draw_on(c, 430.0, 380.0);
    for (x, y, t) in labels {
        text(c, 430.0 + x, 380.0 + y, t, 4.2, ink, Align::Left);
    }

    // the parts and the electric pianos
    let mut b = Layer::new(1100.0, 520.0, s);
    let mut bl: Vec<(f32, f32, &str)> = Vec::new();
    let wood = Surface::new(Wood::new(Species::Maple).seed(9), Coat::Natural { amber: 0.35 }).relief(2.0, 0.0);
    let dark = Surface::new(Wood::new(Species::Mahogany).seed(14), Coat::Solid { color: 0x171512 });
    for (i, (style, tk, name)) in [(HeadStyle::FenderBass4, TunerKind::Vintage, "BASS 4-INLINE"), (HeadStyle::Strat6, TunerKind::Vintage, "6-INLINE"), (HeadStyle::Gibson3x3, TunerKind::Kluson, "3 + 3"), (HeadStyle::Classical, TunerKind::Modern, "SLOTTED")].into_iter().enumerate() {
        let nut = (214.0 + i as f32 * 270.0, 52.0);
        let sf = if style == HeadStyle::Gibson3x3 { &dark } else { &wood };
        let _hs = headstock(&mut b, style, nut, 0.95, sf, tk, Metal::Chrome);
        let nk = Neck { nut, end: (nut.0 + 62.0, nut.1), width_nut: 40.0, width_end: 46.0, frets: 3, scale_length: 330.0, neck_wood: Wood::new(Species::Maple).seed(9), board_wood: Wood::new(Species::Rosewood).seed(5), inlays: InlayKind::Dots, inlay_color: 0xf2ecd8, binding: if i == 2 { Some(0xe8e0c8) } else { None } };
        neck(&mut b, &nk);
        bl.push((nut.0 - 180.0, 92.0, name));
    }
    let bodies = [
        (Outline::PrecisionBass, Surface::new(Wood::new(Species::Alder).seed(31), Coat::Sunburst { inner: Some(0xe9b24c), mid: 0xc4551c, outer: 0x1c0b07, width: 22.0 }), "PRECISION BASS"),
        (Outline::JazzBass, Surface::new(Wood::new(Species::Ash).seed(32), Coat::Natural { amber: 0.3 }), "JAZZ BASS"),
        (Outline::Stratocaster, Surface::new(Wood::new(Species::Alder).seed(33), Coat::Solid { color: 0x8c2a22 }).worn(0.5), "STRATOCASTER, RELIC"),
        (Outline::LesPaul, Surface::new(Wood::new(Species::Maple).figure(Figure::Flame).seed(34), Coat::Sunburst { inner: None, mid: 0xb2410f, outer: 0x2a0c04, width: 24.0 }), "LES PAUL, FLAME"),
    ];
    for (i, (o, sf, name)) in bodies.iter().enumerate() {
        let origin = (30.0 + i as f32 * 272.0, 190.0);
        let p = outline(*o).placed(origin, 0.55);
        let mk = Mask::from_path(&p, s);
        b.drop_shadow(&mk, 1.5, 3.0, 4.0, 0.5);
        paint_surface(&mut b, &mk, &sf.relief(3.0, 16.0));
        bl.push((origin.0 - 10.0, 266.0, name));
    }
    let hx = 10.0;
    for (i, k) in [TunerKind::Vintage, TunerKind::Modern, TunerKind::Kluson].into_iter().enumerate() {
        tuner(&mut b, k, (hx + 14.0 + i as f32 * 34.0, 306.0), -1.0, Metal::Chrome);
    }
    bl.push((hx, 332.0, "TUNERS"));
    for (i, k) in [BridgeKind::BassVintage, BridgeKind::TuneOMatic, BridgeKind::Tremolo, BridgeKind::Acoustic].into_iter().enumerate() {
        bridge(&mut b, k, (hx + 160.0 + i as f32 * 80.0, 312.0), 50.0, 4);
    }
    bl.push((hx + 130.0, 348.0, "BRIDGES"));
    for (i, k) in [KnobTop::Skirted(0x101010), KnobTop::ChromeDome, KnobTop::Knurled, KnobTop::Barrel(0xe8e0c8)].into_iter().enumerate() {
        knob_top(&mut b, k, (hx + 490.0 + i as f32 * 40.0, 306.0), 14.0, 30.0 + i as f32 * 25.0);
    }
    bl.push((hx + 480.0, 332.0, "KNOBS"));
    selector_switch(&mut b, SwitchKind::Toggle3, (hx + 690.0, 314.0), 0.0);
    selector_switch(&mut b, SwitchKind::Blade5, (hx + 740.0, 308.0), 0.5);
    selector_switch(&mut b, SwitchKind::Slide, (hx + 810.0, 308.0), 0.5);
    jack_plate(&mut b, (hx + 870.0, 308.0), false, 0.0);
    jack_plate(&mut b, (hx + 920.0, 308.0), true, 0.0);
    strap_button(&mut b, (hx + 960.0, 308.0));
    bl.push((hx + 690.0, 332.0, "SWITCHES, JACKS, STRAP BUTTON"));
    for (i, ik) in [InlayKind::Dots, InlayKind::Blocks, InlayKind::Trapezoids].into_iter().enumerate() {
        let nutx = hx + 640.0 + i as f32 * 150.0 - 60.0;
        let fb = Fretboard { nut_top: (nutx, 366.0), nut_bottom: (nutx, 404.0), end_top: (nutx + 140.0, 364.0), end_bottom: (nutx + 140.0, 406.0), frets: 12, scale_length: 330.0 };
        fretboard(&mut b, &fb, Wood::new(if i == 1 { Species::Ebony } else { Species::Rosewood }).seed(3 + i as u32), ik, 0xf2ecd8, if i == 2 { Some(0xe8e0c8) } else { None });
    }
    bl.push((hx + 580.0, 412.0, "INLAYS: DOTS, BLOCKS, TRAPEZOIDS"));
    let logo = Logo::block_text("MODEL 7", 0.24);
    let script = Logo::from_strokes(&[&[(0.0, 0.6), (0.08, 0.1), (0.14, 0.7), (0.22, 0.12), (0.3, 0.7)], &[(0.36, 0.45), (0.46, 0.4), (0.5, 0.62), (0.44, 0.72), (0.38, 0.6), (0.56, 0.3)], &[(0.6, 0.7), (0.66, 0.35), (0.74, 0.62), (0.82, 0.32), (0.9, 0.7)]], 0.95, 0.15, Some(35.0));
    let flourish = Logo::from_svg_path("M 10 60 C 30 0 60 0 70 40 S 40 100 20 70 C 60 90 120 80 160 30 L 170 40 C 130 100 50 110 10 60 Z", (180.0, 110.0));
    let plate = tile(&b, hx, 366.0, 240.0, 64.0, 6.0);
    lacquer(&mut b, &plate, 0x0c0c0e, 2.0, 8.0);
    logo.draw(&mut b, (hx + 10.0, 376.0), 16.0, 0.0, LogoInk::Gold);
    script.draw(&mut b, (hx + 10.0, 400.0), 22.0, 0.0, LogoInk::Chrome);
    flourish.draw(&mut b, (hx + 140.0, 380.0), 36.0, 0.0, LogoInk::Pearl);
    bl.push((hx, 436.0, "LOGOS: BLOCK, SCRIPT, OUTLINE"));
    b.draw_on(c, 10.0, 1070.0);
    for (x, y, t) in bl {
        text(c, 10.0 + x, 1070.0 + y, t, 4.2, ink, Align::Left);
    }
    // electric pianos
    let mut e = Layer::new(1100.0, 180.0, s);
    let names = ["RHODES: TOLEX AND METAL RAIL", "WURLITZER 200A: PLASTIC", "CLAVINET: WOOD CHEEKS"];
    for (i, k) in [EpKind::Rhodes, EpKind::Wurlitzer, EpKind::Clavinet].into_iter().enumerate() {
        ep_cabinet(&mut e, (10.0 + i as f32 * 362.0, 8.0, 340.0, 160.0), k, &[]);
    }
    e.draw_on(c, 10.0, 1070.0 + 500.0);
    for (i, n) in names.iter().enumerate() {
        text(c, 20.0 + i as f32 * 362.0, 1070.0 + 500.0 + 176.0, n, 4.2, ink, Align::Left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out_dir() -> std::path::PathBuf {
        let d = std::env::var("LM_RACK_FACES").map_or_else(
            |_| std::path::PathBuf::from("/private/tmp/claude-501/s/854307269177/scratchpad/instkit/pics"),
            std::path::PathBuf::from,
        );
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn wip_page() {
        for scale in [0.7f32, 2.0] {
            let (w, h) = CATALOGUE_SIZE;
            let mut c = Canvas::new(w, h, scale);
            catalogue_page(&mut c);
            c.save_png(&out_dir().join(format!("page-{scale}.png")).to_string_lossy());
        }
    }
}
