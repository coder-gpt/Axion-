//! Welded triangle meshes for the built-in shapes (all fit a 1x1x1 box).

use crate::math::{v3, V3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mesh {
    pub verts: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    Block,
    Ball,
    Cylinder,
    Wedge,
    /// A free-form mesh: the triangles live in the object's `sculpted` field.
    Mesh,
    /// A camera. Looks along its own -Z.
    Camera,
}

impl Shape {
    /// The four Roblox-style parts.
    pub const ALL: [Shape; 4] = [Shape::Block, Shape::Ball, Shape::Cylinder, Shape::Wedge];
    /// Everything that needs a base mesh in the library.
    pub const EVERY: [Shape; 6] =
        [Shape::Block, Shape::Ball, Shape::Cylinder, Shape::Wedge, Shape::Mesh, Shape::Camera];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Block => "Block",
            Shape::Ball => "Ball",
            Shape::Cylinder => "Cylinder",
            Shape::Wedge => "Wedge",
            Shape::Mesh => "Mesh",
            Shape::Camera => "Camera",
        }
    }

    /// The same shape with few triangles, for drawing in the viewport. The full mesh is
    /// made for sculpting and is far too heavy to draw hundreds of times per frame on a phone.
    pub fn light_mesh(self) -> Mesh {
        let mut b = Builder::default();
        match self {
            Shape::Block => cube(&mut b, 1, |p| p),
            Shape::Ball => cube(&mut b, 8, |p| p.norm() * 0.5),
            Shape::Cylinder => cylinder(&mut b, 32, 1, 1),
            Shape::Wedge => wedge(&mut b, 1),
            Shape::Mesh => {}
            Shape::Camera => camera(&mut b),
        }
        b.mesh
    }

    pub fn mesh(self) -> Mesh {
        let mut b = Builder::default();
        match self {
            Shape::Block => cube(&mut b, 16, |p| p),
            // A cube pushed onto a sphere gives evenly sized triangles for sculpting.
            Shape::Ball => cube(&mut b, 16, |p| p.norm() * 0.5),
            Shape::Cylinder => cylinder(&mut b, 48, 12, 6),
            Shape::Wedge => wedge(&mut b, 16),
            Shape::Mesh => {}
            Shape::Camera => camera(&mut b),
        }
        b.mesh
    }
}

/// The ten mesh shapes in the Add > Mesh menu. They become free-form meshes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    Plane,
    Cube,
    Circle,
    UvSphere,
    IcoSphere,
    Cylinder,
    Cone,
    Torus,
    Grid,
    Capsule,
}

impl Primitive {
    pub const ALL: [Primitive; 10] = [
        Primitive::Plane,
        Primitive::Cube,
        Primitive::Circle,
        Primitive::UvSphere,
        Primitive::IcoSphere,
        Primitive::Cylinder,
        Primitive::Cone,
        Primitive::Torus,
        Primitive::Grid,
        Primitive::Capsule,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Primitive::Plane => "Plane",
            Primitive::Cube => "Cube",
            Primitive::Circle => "Circle",
            Primitive::UvSphere => "UV Sphere",
            Primitive::IcoSphere => "Ico Sphere",
            Primitive::Cylinder => "Cylinder",
            Primitive::Cone => "Cone",
            Primitive::Torus => "Torus",
            Primitive::Grid => "Grid",
            Primitive::Capsule => "Capsule",
        }
    }

    /// Fits a 1x1x1 box, like the built-in shapes, so Size scales it.
    pub fn mesh(self) -> Mesh {
        use std::f32::consts::{PI, TAU};
        let mut b = Builder::default();
        let rim = |a: f32, r: f32, y: f32| {
            let t = a.fract() * TAU;
            v3(t.cos() * r, y, -t.sin() * r)
        };
        match self {
            Primitive::Plane => b.grid(1, 1, |s, t| v3(t - 0.5, 0.0, s - 0.5)),
            Primitive::Grid => b.grid(10, 10, |s, t| v3(t - 0.5, 0.0, s - 0.5)),
            Primitive::Cube => cube(&mut b, 1, |p| p),
            Primitive::Circle => {
                let center = b.vert(V3::default());
                let n = 32;
                for i in 0..n {
                    let (p, q) = (rim(i as f32 / n as f32, 0.5, 0.0), rim((i + 1) as f32 / n as f32, 0.5, 0.0));
                    let (p, q) = (b.vert(p), b.vert(q));
                    b.tri(center, p, q);
                }
            }
            Primitive::UvSphere => b.grid(32, 16, |a, t| {
                let theta = t * PI;
                rim(a, 0.5 * theta.sin(), 0.5 * theta.cos())
            }),
            Primitive::IcoSphere => ico_sphere(&mut b, 2),
            Primitive::Cylinder => cylinder(&mut b, 32, 2, 1),
            Primitive::Cone => {
                b.grid(32, 2, |a, h| rim(a, 0.5 * (1.0 - h), h - 0.5));
                b.grid(32, 1, |a, r| rim(a, 0.5 * r, -0.5));
            }
            Primitive::Torus => b.grid(32, 16, |u, v| {
                let ring = 0.35 + 0.15 * (v * TAU).cos();
                rim(u, ring, 0.15 * (v * TAU).sin())
            }),
            Primitive::Capsule => {
                let (r, half) = (0.25, 0.25);
                b.grid(32, 8, |a, t| {
                    let th = t * PI / 2.0;
                    rim(a, r * th.sin(), half + r * th.cos())
                });
                b.grid(32, 2, |a, h| rim(a, r, half - h * 2.0 * half));
                b.grid(32, 8, |a, t| {
                    let th = PI / 2.0 + t * PI / 2.0;
                    rim(a, r * th.sin(), -half + r * th.cos())
                });
            }
        }
        let mut mesh = b.mesh;
        if mesh.is_closed() && mesh.signed_volume() < 0.0 {
            mesh.flip();
        }
        mesh
    }
}

impl Mesh {
    /// Every edge is shared by exactly two triangles.
    pub fn is_closed(&self) -> bool {
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &self.tris {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        !edges.is_empty() && edges.iter().all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1))
    }

    /// Positive when the triangles face outwards.
    pub fn signed_volume(&self) -> f32 {
        self.tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.verts[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    pub fn flip(&mut self) {
        for t in &mut self.tris {
            t.swap(1, 2);
        }
    }
}

/// A box with a lens, small enough to sit in a scene. It looks along -Z.
fn camera(b: &mut Builder) {
    // Body: a box from z = -0.1 to 0.5, a lens barrel in front, as plain boxes.
    let mut part = |lo: V3, hi: V3| {
        let mut sub = Builder::default();
        cube(&mut sub, 1, |p| p);
        let first = b.mesh.verts.len() as u32;
        for v in &sub.mesh.verts {
            let at = lo + (*v + v3(0.5, 0.5, 0.5)).times(hi - lo);
            b.mesh.verts.push(at);
        }
        for t in &sub.mesh.tris {
            b.mesh.tris.push(t.map(|i| i + first));
        }
    };
    part(v3(-0.3, -0.2, -0.05), v3(0.3, 0.2, 0.5));
    part(v3(-0.18, -0.12, -0.35), v3(0.18, 0.12, -0.05));
    part(v3(-0.1, 0.2, 0.05), v3(0.1, 0.3, 0.3));
}

fn ico_sphere(b: &mut Builder, levels: usize) {
    let t = (1.0 + 5.0_f32.sqrt()) / 2.0;
    let base = [
        (-1.0, t, 0.0), (1.0, t, 0.0), (-1.0, -t, 0.0), (1.0, -t, 0.0),
        (0.0, -1.0, t), (0.0, 1.0, t), (0.0, -1.0, -t), (0.0, 1.0, -t),
        (t, 0.0, -1.0), (t, 0.0, 1.0), (-t, 0.0, -1.0), (-t, 0.0, 1.0),
    ];
    let faces = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
        [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
        [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    let mut tris: Vec<[V3; 3]> = faces
        .iter()
        .map(|f| f.map(|i| v3(base[i].0, base[i].1, base[i].2).norm()))
        .collect();
    for _ in 0..levels {
        tris = tris
            .iter()
            .flat_map(|&[a, c, d]| {
                let (ab, cd, da) = ((a + c).norm(), (c + d).norm(), (d + a).norm());
                [[a, ab, da], [c, cd, ab], [d, da, cd], [ab, cd, da]]
            })
            .collect();
    }
    for [x, y, z] in tris {
        let (x, y, z) = (b.vert(x * 0.5), b.vert(y * 0.5), b.vert(z * 0.5));
        b.tri(x, y, z);
    }
}

#[derive(Default)]
pub struct Builder {
    mesh: Mesh,
    seen: HashMap<[i32; 3], u32>,
}

impl Default for Mesh {
    fn default() -> Self {
        Mesh { verts: Vec::new(), tris: Vec::new() }
    }
}

impl Builder {
    /// Shared positions become one vertex so sculpting never tears the surface.
    fn vert(&mut self, p: V3) -> u32 {
        let key = [
            (p.x * 1e5).round() as i32,
            (p.y * 1e5).round() as i32,
            (p.z * 1e5).round() as i32,
        ];
        *self.seen.entry(key).or_insert_with(|| {
            self.mesh.verts.push(p);
            (self.mesh.verts.len() - 1) as u32
        })
    }

    fn tri(&mut self, a: u32, b: u32, c: u32) {
        if a != b && b != c && a != c {
            self.mesh.tris.push([a, b, c]);
        }
    }

    /// A grid over `point(u, v)`; the front faces `du x dv`.
    fn grid(&mut self, nu: usize, nv: usize, point: impl Fn(f32, f32) -> V3) {
        for i in 0..nu {
            for j in 0..nv {
                let at = |i: usize, j: usize| point(i as f32 / nu as f32, j as f32 / nv as f32);
                let a = self.vert(at(i, j));
                let b = self.vert(at(i + 1, j));
                let c = self.vert(at(i + 1, j + 1));
                let d = self.vert(at(i, j + 1));
                self.tri(a, b, c);
                self.tri(a, c, d);
            }
        }
    }
}

fn cube(b: &mut Builder, n: usize, shape: impl Fn(V3) -> V3) {
    // (normal, u axis, v axis) with u x v = normal.
    let faces = [
        (V3::X, V3::Y, V3::Z),
        (-V3::X, V3::Z, V3::Y),
        (V3::Y, V3::Z, V3::X),
        (-V3::Y, V3::X, V3::Z),
        (V3::Z, V3::X, V3::Y),
        (-V3::Z, V3::Y, V3::X),
    ];
    for (nrm, u, v) in faces {
        b.grid(n, n, |s, t| shape(nrm * 0.5 + u * (s - 0.5) + v * (t - 0.5)));
    }
}

fn cylinder(b: &mut Builder, around: usize, high: usize, rings: usize) {
    let rim = |a: f32, r: f32, y: f32| {
        let t = a.fract() * std::f32::consts::TAU;
        v3(t.cos() * r, y, -t.sin() * r)
    };
    b.grid(around, high, |a, h| rim(a, 0.5, h - 0.5));
    b.grid(around, rings, |a, r| rim(a, 0.5 * (1.0 - r), 0.5));
    b.grid(around, rings, |a, r| rim(a, 0.5 * r, -0.5));
}

/// Matches a Roblox WedgePart: flat back at +Z, slope rising from the front.
fn wedge(b: &mut Builder, n: usize) {
    // Bottom.
    b.grid(n, n, |s, t| v3(s - 0.5, -0.5, t - 0.5));
    // Back.
    b.grid(n, n, |s, t| v3(s - 0.5, t - 0.5, 0.5));
    // Slope.
    b.grid(n, n, |s, t| v3(t - 0.5, s - 0.5, s - 0.5));
    // Triangular sides (a grid with one edge collapsed to a point).
    b.grid(n, n, |s, t| v3(-0.5, -0.5 + t * s, -0.5 + s));
    b.grid(n, n, |s, t| v3(0.5, -0.5 + s * t, -0.5 + t));
}
