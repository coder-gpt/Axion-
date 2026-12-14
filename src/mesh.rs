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
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Block, Shape::Ball, Shape::Cylinder, Shape::Wedge];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Block => "Block",
            Shape::Ball => "Ball",
            Shape::Cylinder => "Cylinder",
            Shape::Wedge => "Wedge",
        }
    }

    pub fn mesh(self) -> Mesh {
        let mut b = Builder::default();
        match self {
            Shape::Block => cube(&mut b, 16, |p| p),
            // A cube pushed onto a sphere gives evenly sized triangles for sculpting.
            Shape::Ball => cube(&mut b, 16, |p| p.norm() * 0.5),
            Shape::Cylinder => cylinder(&mut b, 48, 12, 6),
            Shape::Wedge => wedge(&mut b, 16),
        }
        b.mesh
    }
}

#[derive(Default)]
struct Builder {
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
