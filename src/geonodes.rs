//! Geometry nodes: a chain of procedural steps that rebuilds an object's mesh. Each step takes
//! the geometry from the step before it, so a few cards can make a field of trees, a ring of
//! columns or a rippling sheet. The chain runs before the modifiers and never changes the
//! stored mesh.

use crate::math::{v3, V3};
use crate::mesh::{Mesh, Shape};
use crate::sculpt::normals;
use serde::{Deserialize, Serialize};

/// Evaluated meshes never go past this many triangles.
const MAX_TRIS: usize = 120_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Copies in a line. `offset` is in multiples of the geometry's size.
    Array { count: u8, offset: V3 },
    /// Copies in a ring around the Y axis.
    Radial { count: u8, radius: f32 },
    /// A grid of copies on the ground plane.
    Grid { x: u8, z: u8, gap: f32 },
    /// Small shapes sprinkled over the surface of the geometry.
    Scatter { count: u16, seed: u32, shape: Shape, size: f32 },
    /// Random bumps along the surface.
    Noise { strength: f32, scale: f32, seed: u32 },
    /// A sine wave along the surface.
    Wave { amount: f32, length: f32, vertical: bool },
    /// Moves every point towards a ball (positive) or away from it (negative).
    Spherify { amount: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub on: bool,
    pub kind: Kind,
}

impl Node {
    pub fn new(kind: Kind) -> Self {
        Node { on: true, kind }
    }
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Array { .. } => "Array",
            Kind::Radial { .. } => "Radial array",
            Kind::Grid { .. } => "Grid",
            Kind::Scatter { .. } => "Scatter on surface",
            Kind::Noise { .. } => "Noise",
            Kind::Wave { .. } => "Wave",
            Kind::Spherify { .. } => "Spherify",
        }
    }

    /// What the Add menu offers, with starting values.
    pub fn presets() -> Vec<Kind> {
        vec![
            Kind::Array { count: 4, offset: v3(1.2, 0.0, 0.0) },
            Kind::Radial { count: 8, radius: 3.0 },
            Kind::Grid { x: 4, z: 4, gap: 1.3 },
            Kind::Scatter { count: 40, seed: 1, shape: Shape::Ball, size: 0.12 },
            Kind::Noise { strength: 0.15, scale: 3.0, seed: 1 },
            Kind::Wave { amount: 0.15, length: 1.0, vertical: true },
            Kind::Spherify { amount: 0.6 },
        ]
    }
}

/// The node chain of one object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
}

impl Graph {
    pub fn active(&self) -> bool {
        self.nodes.iter().any(|n| n.on)
    }

    pub fn eval(&self, base: &Mesh) -> Mesh {
        let mut m = base.clone();
        for n in self.nodes.iter().filter(|n| n.on) {
            m = step(&m, &n.kind);
        }
        m
    }
}

fn bounds(m: &Mesh) -> (V3, V3) {
    let mut lo = v3(f32::MAX, f32::MAX, f32::MAX);
    let mut hi = v3(f32::MIN, f32::MIN, f32::MIN);
    for v in &m.verts {
        lo = v3(lo.x.min(v.x), lo.y.min(v.y), lo.z.min(v.z));
        hi = v3(hi.x.max(v.x), hi.y.max(v.y), hi.z.max(v.z));
    }
    if m.verts.is_empty() {
        (V3::default(), V3::default())
    } else {
        (lo, hi)
    }
}

/// Appends `src` moved by `at` after scaling by `scale`.
fn push_copy(out: &mut Mesh, src: &Mesh, at: V3, scale: f32) -> bool {
    if out.tris.len() + src.tris.len() > MAX_TRIS {
        return false;
    }
    let base = out.verts.len() as u32;
    out.verts.extend(src.verts.iter().map(|&v| v * scale + at));
    out.tris.extend(src.tris.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
    true
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca6b) ^ (z as u32).wrapping_mul(0xc2b2_ae35) ^ seed.wrapping_mul(0x27d4_eb2f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// Smooth value noise in -1..1.
fn noise(p: V3, seed: u32) -> f32 {
    let (fx, fy, fz) = (p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty, tz) = (s(p.x - fx), s(p.y - fy), s(p.z - fz));
    let mut sum = 0.0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let w = (if dx == 1 { tx } else { 1.0 - tx }) * (if dy == 1 { ty } else { 1.0 - ty }) * (if dz == 1 { tz } else { 1.0 - tz });
                sum += w * hash(ix + dx, iy + dy, iz + dz, seed);
            }
        }
    }
    sum * 2.0 - 1.0
}

fn step(m: &Mesh, kind: &Kind) -> Mesh {
    match kind {
        Kind::Array { count, offset } => {
            let (lo, hi) = bounds(m);
            let size = hi - lo;
            let mut out = Mesh { verts: Vec::new(), tris: Vec::new() };
            for i in 0..(*count).clamp(1, 64) {
                let at = size.times(*offset) * i as f32;
                if !push_copy(&mut out, m, at, 1.0) {
                    break;
                }
            }
            out
        }
        Kind::Radial { count, radius } => {
            let mut out = Mesh { verts: Vec::new(), tris: Vec::new() };
            let n = (*count).clamp(1, 64) as usize;
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                let rotated = Mesh { verts: m.verts.iter().map(|v| v3(v.x * c + v.z * s, v.y, -v.x * s + v.z * c)).collect(), tris: m.tris.clone() };
                if !push_copy(&mut out, &rotated, v3(c * radius, 0.0, -s * radius), 1.0) {
                    break;
                }
            }
            out
        }
        Kind::Grid { x, z, gap } => {
            let (lo, hi) = bounds(m);
            let size = hi - lo;
            let (nx, nz) = ((*x).clamp(1, 32) as usize, (*z).clamp(1, 32) as usize);
            let mut out = Mesh { verts: Vec::new(), tris: Vec::new() };
            'grid: for i in 0..nx {
                for j in 0..nz {
                    let at = v3((i as f32 - (nx - 1) as f32 / 2.0) * size.x * gap, 0.0, (j as f32 - (nz - 1) as f32 / 2.0) * size.z * gap);
                    if !push_copy(&mut out, m, at, 1.0) {
                        break 'grid;
                    }
                }
            }
            out
        }
        Kind::Scatter { count, seed, shape, size } => {
            let mut out = m.clone();
            if m.tris.is_empty() {
                return out;
            }
            let instance = shape.light_mesh();
            let areas: Vec<f32> = m
                .tris
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| m.verts[i as usize]);
                    (b - a).cross(c - a).len() * 0.5
                })
                .collect();
            let total: f32 = areas.iter().sum();
            if total <= 1e-9 {
                return out;
            }
            let (lo, hi) = bounds(m);
            let unit = (hi - lo).len().max(0.01);
            let mut rng = Rng(seed.wrapping_mul(2_654_435_761) | 1);
            for _ in 0..(*count).min(2000) {
                let mut pick = rng.next() * total;
                let mut t = 0;
                while t + 1 < areas.len() && pick > areas[t] {
                    pick -= areas[t];
                    t += 1;
                }
                let [a, b, c] = m.tris[t].map(|i| m.verts[i as usize]);
                let (mut u, mut v) = (rng.next(), rng.next());
                if u + v > 1.0 {
                    u = 1.0 - u;
                    v = 1.0 - v;
                }
                let at = a + (b - a) * u + (c - a) * v;
                let scale = unit * size * (0.6 + 0.8 * rng.next());
                if !push_copy(&mut out, &instance, at, scale) {
                    break;
                }
            }
            out
        }
        Kind::Noise { strength, scale, seed } => {
            let n = normals(&m.verts, &m.tris);
            let verts = m.verts.iter().zip(&n).map(|(&v, &n)| v + n * (noise(v * *scale, *seed) * *strength)).collect();
            Mesh { verts, tris: m.tris.clone() }
        }
        Kind::Wave { amount, length, vertical } => {
            let k = std::f32::consts::TAU / length.max(0.05);
            let verts = m
                .verts
                .iter()
                .map(|&v| {
                    let d = (v.x * k + v.z * k * 0.5).sin() * amount;
                    if *vertical { v3(v.x, v.y + d, v.z) } else { v3(v.x + d, v.y, v.z) }
                })
                .collect();
            Mesh { verts, tris: m.tris.clone() }
        }
        Kind::Spherify { amount } => {
            let (lo, hi) = bounds(m);
            let centre = (lo + hi) * 0.5;
            let r = ((hi - lo).len() * 0.35).max(0.01);
            let verts = m
                .verts
                .iter()
                .map(|&v| {
                    let d = v - centre;
                    let l = d.len();
                    if l < 1e-6 { v } else { v + (centre + d * (r / l) - v) * *amount }
                })
                .collect();
            Mesh { verts, tris: m.tris.clone() }
        }
    }
}
