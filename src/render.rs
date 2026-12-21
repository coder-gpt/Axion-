//! Orbit camera, a small software rasterizer and ray picking.
//! Running on the CPU keeps it identical on desktop and in phone browsers.

use crate::math::{v3, V3};
use crate::mesh::Mesh;
use crate::sculpt::normals;
use eframe::egui::{Color32, ColorImage, Pos2, Rect};

#[derive(Clone, Copy)]
pub struct Camera {
    pub target: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { target: v3(0.0, 2.0, 0.0), yaw: 0.7, pitch: 0.5, distance: 22.0 }
    }
}

const NEAR: f32 = 0.1;

/// A camera fixed to one viewport rectangle.
#[derive(Clone, Copy)]
pub struct View {
    pub eye: V3,
    pub forward: V3,
    pub right: V3,
    pub up: V3,
    focal: f32,
    center: Pos2,
}

impl Camera {
    pub fn view(&self, rect: Rect) -> View {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let back = v3(sy * cp, sp, cy * cp);
        let right = v3(cy, 0.0, -sy);
        View {
            eye: self.target + back * self.distance,
            forward: -back,
            right,
            up: back.cross(right),
            focal: rect.width().min(rect.height()) * 1.2,
            center: rect.center(),
        }
    }
}

impl View {
    fn to_camera(&self, p: V3) -> V3 {
        let d = p - self.eye;
        v3(d.dot(self.right), d.dot(self.up), d.dot(self.forward))
    }

    fn screen(&self, c: V3) -> Pos2 {
        Pos2::new(
            self.center.x + c.x * self.focal / c.z,
            self.center.y - c.y * self.focal / c.z,
        )
    }

    pub fn project(&self, p: V3) -> Option<Pos2> {
        let c = self.to_camera(p);
        (c.z > NEAR).then(|| self.screen(c))
    }

    pub fn ray(&self, at: Pos2) -> V3 {
        let x = (at.x - self.center.x) / self.focal;
        let y = (self.center.y - at.y) / self.focal;
        (self.forward + self.right * x + self.up * y).norm()
    }

    /// World units covered by one screen point at the depth of `p`.
    pub fn units_per_point(&self, p: V3) -> f32 {
        self.to_camera(p).z.max(NEAR) / self.focal
    }
}

pub struct Hit {
    pub object: usize,
    pub point: V3,
    pub normal: V3,
    pub tri: usize,
}

/// Nearest triangle under the ray.
pub fn pick(meshes: &[Mesh], origin: V3, dir: V3) -> Option<Hit> {
    let mut best: Option<(f32, Hit)> = None;
    for (object, m) in meshes.iter().enumerate() {
        for (ti, t) in m.tris.iter().enumerate() {
            let [a, b, c] = t.map(|i| m.verts[i as usize]);
            let (e1, e2) = (b - a, c - a);
            let p = dir.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-9 {
                continue;
            }
            let s = origin - a;
            let u = s.dot(p) / det;
            let q = s.cross(e1);
            let v = dir.dot(q) / det;
            let dist = e2.dot(q) / det;
            if u < 0.0 || v < 0.0 || u + v > 1.0 || dist <= NEAR {
                continue;
            }
            if best.as_ref().is_none_or(|(d, _)| dist < *d) {
                let mut normal = e1.cross(e2).norm();
                if normal.dot(dir) > 0.0 {
                    normal = -normal;
                }
                best = Some((dist, Hit { object, point: origin + dir * dist, normal, tri: ti }));
            }
        }
    }
    best.map(|(_, h)| h)
}

/// A texture and the object-space position of every vertex, for textured drawing.
pub struct TexMap<'a> {
    pub tex: &'a crate::texture::Texture,
    pub local: &'a [V3],
    pub scale: f32,
}

pub struct Canvas {
    pub image: ColorImage,
    depth: Vec<f32>,
    /// Pixels where the selected object is in front, for its outline.
    mask: Vec<bool>,
    selecting: bool,
    /// Pixels per screen point.
    scale: f32,
    origin: Pos2,
}

impl Canvas {
    pub fn new(rect: Rect, scale: f32) -> Self {
        let w = ((rect.width() * scale) as usize).max(1);
        let h = ((rect.height() * scale) as usize).max(1);
        Canvas {
            image: ColorImage::filled([w, h], Color32::from_rgb(57, 57, 57)),
            depth: vec![0.0; w * h],
            mask: vec![false; w * h],
            selecting: false,
            scale,
            origin: rect.min,
        }
    }

    /// Depth is stored as 1/z, so larger means closer.
    fn pixel(&mut self, x: usize, y: usize, inv_z: f32, color: Color32) {
        let i = y * self.image.size[0] + x;
        if inv_z > self.depth[i] {
            self.depth[i] = inv_z;
            self.image.pixels[i] = color;
            self.mask[i] = self.selecting;
        }
    }

    fn triangle_with(&mut self, p: [(f32, f32, f32); 3], mut color: impl FnMut(f32, f32, f32, f32) -> Color32) {
        let [w, h] = self.image.size;
        let edge = |a: (f32, f32, f32), b: (f32, f32, f32), x: f32, y: f32| {
            (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
        };
        let area = edge(p[0], p[1], p[2].0, p[2].1);
        if area.abs() < 1e-8 {
            return;
        }
        let low_x = p[0].0.min(p[1].0).min(p[2].0).floor().max(0.0) as usize;
        let low_y = p[0].1.min(p[1].1).min(p[2].1).floor().max(0.0) as usize;
        let high_x = (p[0].0.max(p[1].0).max(p[2].0).ceil().max(0.0) as usize).min(w);
        let high_y = (p[0].1.max(p[1].1).max(p[2].1).ceil().max(0.0) as usize).min(h);
        for y in low_y..high_y {
            for x in low_x..high_x {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = edge(p[1], p[2], fx, fy) / area;
                let w1 = edge(p[2], p[0], fx, fy) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                    let inv_z = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                    if inv_z > self.depth[y * w + x] {
                        let c = color(w0, w1, w2, inv_z);
                        self.pixel(x, y, inv_z, c);
                    }
                }
            }
        }
    }

    fn triangle(&mut self, p: [(f32, f32, f32); 3], color: Color32) {
        self.triangle_with(p, |_, _, _, _| color);
    }

    fn to_pixel(&self, view: &View, c: V3) -> (f32, f32, f32) {
        let s = view.screen(c);
        ((s.x - self.origin.x) * self.scale, (s.y - self.origin.y) * self.scale, 1.0 / c.z)
    }

    pub fn mesh(&mut self, view: &View, m: &Mesh, color: [u8; 3], selected: bool) {
        self.mesh_tex(view, m, color, selected, None);
    }

    /// Like `mesh`, but with an optional texture sampled per pixel.
    pub fn mesh_tex(&mut self, view: &View, m: &Mesh, color: [u8; 3], selected: bool, tex: Option<TexMap>) {
        let smooth = normals(&m.verts, &m.tris);
        let cam: Vec<V3> = m.verts.iter().map(|&v| view.to_camera(v)).collect();
        let light = v3(0.4, 0.8, 0.45).norm();
        for t in &m.tris {
            let idx = t.map(|i| i as usize);
            let [a, b, c] = idx.map(|i| m.verts[i]);
            let face = (b - a).cross(c - a).norm();
            // Soft edges stay smooth, sharp edges stay crisp.
            let mut n = V3::default();
            for i in idx {
                n = n + if smooth[i].dot(face) > 0.8 { smooth[i] } else { face };
            }
            let n = n.norm();
            let lit = 0.35 + 0.65 * n.dot(light).max(0.0) + 0.1 * n.dot(-view.forward).max(0.0);
            let rgb = color.map(|c| (c as f32 * lit).min(255.0) as u8);
            let axis = tex.as_ref().map_or(0, |t| {
                let [l0, l1, l2] = idx.map(|i| t.local[i]);
                crate::texture::axis_of((l1 - l0).cross(l2 - l0))
            });
            let shade = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            self.selecting = selected;

            // Clip against the near plane, then fill the resulting fan.
            let tri = idx.map(|i| cam[i]);
            let attr = idx.map(|i| tex.as_ref().map_or(V3::default(), |t| t.local[i]));
            let mut poly: Vec<(V3, V3)> = Vec::with_capacity(4);
            for k in 0..3 {
                let (p, q) = (tri[k], tri[(k + 1) % 3]);
                if p.z > NEAR {
                    poly.push((p, attr[k]));
                }
                if (p.z > NEAR) != (q.z > NEAR) {
                    let t = (NEAR - p.z) / (q.z - p.z);
                    poly.push((p + (q - p) * t, attr[k] + (attr[(k + 1) % 3] - attr[k]) * t));
                }
            }
            for k in 1..poly.len().saturating_sub(1) {
                let corners = [poly[0], poly[k], poly[k + 1]];
                let pts = corners.map(|c| self.to_pixel(view, c.0));
                match &tex {
                    None => self.triangle(pts, shade),
                    Some(t) => {
                        let over = corners.map(|c| c.1);
                        self.triangle_with(pts, |w0, w1, w2, inv_z| {
                            let p = (over[0] * (w0 * pts[0].2) + over[1] * (w1 * pts[1].2) + over[2] * (w2 * pts[2].2)) * (1.0 / inv_z);
                            let (u, v) = crate::texture::uv(p, axis, t.scale);
                            let [r, g, b] = t.tex.sample(u, v).map(|c| (c as f32 * lit).min(255.0) as u8);
                            Color32::from_rgb(r, g, b)
                        });
                    }
                }
            }
        }
    }

    /// Fills the empty background with a sky gradient (the Eevee look). Call before drawing.
    pub fn sky(&mut self) {
        let [w, h] = self.image.size;
        for y in 0..h {
            let t = y as f32 / h as f32;
            let c = Color32::from_rgb((46.0 + 30.0 * (1.0 - t)) as u8, (52.0 + 36.0 * (1.0 - t)) as u8, (64.0 + 48.0 * (1.0 - t)) as u8);
            for x in 0..w {
                self.image.pixels[y * w + x] = c;
            }
        }
    }

    /// Screen-space ambient occlusion, a soft glow on bright pixels and a light vignette:
    /// the real-time "Eevee" look. Call after drawing, before the outline.
    pub fn eevee(&mut self) {
        let [w, h] = self.image.size;
        let (radius, offsets) = ((w.min(h) as f32 * 0.018).max(2.0), [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)]);
        let mut ao = vec![1.0_f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let z = self.depth[y * w + x];
                if z <= 0.0 {
                    continue;
                }
                let mut hits = 0.0;
                for (k, (dx, dy)) in offsets.iter().enumerate() {
                    let r = radius * (1.0 + (k % 2) as f32);
                    let (sx, sy) = ((x as f32 + dx * r) as isize, (y as f32 + dy * r) as isize);
                    if sx < 0 || sy < 0 || sx as usize >= w || sy as usize >= h {
                        continue;
                    }
                    let n = self.depth[sy as usize * w + sx as usize];
                    // A neighbour clearly closer to the camera, but not a different object far in front.
                    if n > z * 1.012 && n < z * 1.6 {
                        hits += 1.0;
                    }
                }
                ao[y * w + x] = 1.0 - 0.5 * hits / offsets.len() as f32;
            }
        }
        let mut glow = vec![0.0_f32; w * h * 3];
        for i in 0..w * h {
            let c = self.image.pixels[i];
            let l = (c.r() as f32 * 0.3 + c.g() as f32 * 0.59 + c.b() as f32 * 0.11) / 255.0;
            if l > 0.82 && self.depth[i] > 0.0 {
                let k = (l - 0.82) * 5.0;
                glow[i * 3] = c.r() as f32 * k;
                glow[i * 3 + 1] = c.g() as f32 * k;
                glow[i * 3 + 2] = c.b() as f32 * k;
            }
        }
        let r = (w / 80).max(2);
        for _ in 0..2 {
            glow = blur3(&glow, w, h, r, true);
            glow = blur3(&glow, w, h, r, false);
        }
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let (dx, dy) = (x as f32 / w as f32 - 0.5, y as f32 / h as f32 - 0.5);
                let vignette = 1.0 - (dx * dx + dy * dy) * 0.5;
                let c = self.image.pixels[i];
                let f = |v: u8, g: f32| ((v as f32 * ao[i] + g * 1.6) * vignette).clamp(0.0, 255.0) as u8;
                self.image.pixels[i] = Color32::from_rgb(f(c.r(), glow[i * 3]), f(c.g(), glow[i * 3 + 1]), f(c.b(), glow[i * 3 + 2]));
            }
        }
    }

    /// Traces the edge of the selected object's visible pixels.
    pub fn outline(&mut self, color: Color32) {
        let [w, h] = self.image.size;
        for y in 0..h {
            for x in 0..w {
                if self.mask[y * w + x] {
                    continue;
                }
                let near = |dx: isize, dy: isize| {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h
                        && self.mask[ny as usize * w + nx as usize]
                };
                if [(-2, 0), (2, 0), (0, -2), (0, 2), (-1, -1), (1, 1), (-1, 1), (1, -1)]
                    .iter()
                    .any(|&(dx, dy)| near(dx, dy))
                {
                    self.image.pixels[y * w + x] = color;
                }
            }
        }
    }

    /// Floor line that objects can hide.
    pub fn line(&mut self, view: &View, a: V3, b: V3, color: Color32) {
        let (mut a, mut b) = (view.to_camera(a), view.to_camera(b));
        if a.z <= NEAR && b.z <= NEAR {
            return;
        }
        if a.z <= NEAR {
            a = a + (b - a) * ((NEAR - a.z) / (b.z - a.z));
        }
        if b.z <= NEAR {
            b = b + (a - b) * ((NEAR - b.z) / (a.z - b.z));
        }
        let (p, q) = (self.to_pixel(view, a), self.to_pixel(view, b));
        self.selecting = false;
        let steps = (q.0 - p.0).abs().max((q.1 - p.1).abs()).ceil().clamp(1.0, 4000.0) as usize;
        let [w, h] = self.image.size;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let (x, y) = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
            if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h {
                self.pixel(x as usize, y as usize, p.2 + (q.2 - p.2) * t, color);
            }
        }
    }
}

fn blur3(src: &[f32], w: usize, h: usize, r: usize, horizontal: bool) -> Vec<f32> {
    let mut out = vec![0.0; src.len()];
    let norm = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            for k in 0..3 {
                let mut sum = 0.0;
                for d in -(r as i64)..=r as i64 {
                    let (sx, sy) = if horizontal { ((x as i64 + d).clamp(0, w as i64 - 1), y as i64) } else { (x as i64, (y as i64 + d).clamp(0, h as i64 - 1)) };
                    sum += src[(sy as usize * w + sx as usize) * 3 + k];
                }
                out[(y * w + x) * 3 + k] = sum * norm;
            }
        }
    }
    out
}
