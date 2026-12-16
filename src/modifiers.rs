//! Non-destructive modifiers. They change what is shown and exported, not the stored mesh.

use crate::math::{v3, V3};
use crate::mesh::Mesh;
use crate::sculpt::normals;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// Evaluated meshes never go past this many triangles.
const MAX_TRIS: usize = 120_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis3 {
    X,
    Y,
    Z,
}

impl Axis3 {
    pub const ALL: [Axis3; 3] = [Axis3::X, Axis3::Y, Axis3::Z];

    fn get(self, v: V3) -> f32 {
        match self {
            Axis3::X => v.x,
            Axis3::Y => v.y,
            Axis3::Z => v.z,
        }
    }

    fn set(self, v: &mut V3, to: f32) {
        match self {
            Axis3::X => v.x = to,
            Axis3::Y => v.y = to,
            Axis3::Z => v.z = to,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Loop subdivision: rounds the surface off. 1 to 3 levels.
    Subdivision { levels: u8 },
    Mirror { axis: Axis3 },
    /// `offset` is in multiples of the mesh's own size.
    Array { count: u8, offset: V3 },
    Solidify { thickness: f32 },
    Smooth { factor: f32, passes: u8 },
    /// Degrees of turn from one end of the axis to the other.
    Twist { axis: Axis3, angle: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Modifier {
    pub on: bool,
    pub kind: Kind,
}

impl Modifier {
    pub fn new(kind: Kind) -> Self {
        Modifier { on: true, kind }
    }

    pub fn label(&self) -> &'static str {
        match self.kind {
            Kind::Subdivision { .. } => "Subdivision Surface",
            Kind::Mirror { .. } => "Mirror",
            Kind::Array { .. } => "Array",
            Kind::Solidify { .. } => "Solidify",
            Kind::Smooth { .. } => "Smooth",
            Kind::Twist { .. } => "Twist",
        }
    }

    /// What the Add menu offers, with sensible starting values.
    pub fn presets() -> [Modifier; 6] {
        [
            Modifier::new(Kind::Subdivision { levels: 1 }),
            Modifier::new(Kind::Mirror { axis: Axis3::X }),
            Modifier::new(Kind::Array { count: 3, offset: v3(1.1, 0.0, 0.0) }),
            Modifier::new(Kind::Solidify { thickness: 0.05 }),
            Modifier::new(Kind::Smooth { factor: 0.5, passes: 2 }),
            Modifier::new(Kind::Twist { axis: Axis3::Y, angle: 90.0 }),
        ]
    }
}

pub fn evaluate(mesh: &Mesh, modifiers: &[Modifier]) -> Mesh {
    let mut m = mesh.clone();
    for modifier in modifiers.iter().filter(|m| m.on) {
        m = match &modifier.kind {
            Kind::Subdivision { levels } => subdivide_levels(m, *levels),
            Kind::Mirror { axis } => mirror(&m, *axis),
            Kind::Array { count, offset } => array(&m, *count, *offset),
            Kind::Solidify { thickness } => solidify(&m, *thickness),
            Kind::Smooth { factor, passes } => smooth(&m, *factor, *passes),
            Kind::Twist { axis, angle } => twist(&m, *axis, *angle),
        };
    }
    m
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn subdivide_levels(mut m: Mesh, levels: u8) -> Mesh {
    for _ in 0..levels.min(3) {
        if m.tris.len() * 4 > MAX_TRIS {
            break;
        }
        m = loop_subdivide(&m);
    }
    m
}

/// One round of Loop subdivision (smooth for closed surfaces, edges stay put on borders).
pub fn loop_subdivide(m: &Mesh) -> Mesh {
    // Triangles on each edge, and the vertex opposite the edge in each.
    let mut edges: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut neighbours: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); m.verts.len()];
    for t in &m.tris {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            edges.entry(key(a, b)).or_default().push(c);
            neighbours[a as usize].insert(b);
            neighbours[b as usize].insert(a);
        }
    }
    let boundary = |e: &(u32, u32)| edges.get(e).is_some_and(|o| o.len() == 1);
    let mut verts = Vec::with_capacity(m.verts.len() * 4);
    for (i, v) in m.verts.iter().enumerate() {
        let nb: Vec<u32> = neighbours[i].iter().copied().collect();
        let border: Vec<u32> = nb.iter().copied().filter(|&n| boundary(&key(i as u32, n))).collect();
        let moved = if border.len() == 2 {
            *v * 0.75 + (m.verts[border[0] as usize] + m.verts[border[1] as usize]) * 0.125
        } else if border.is_empty() && nb.len() >= 3 {
            let n = nb.len() as f32;
            let beta = if nb.len() == 3 { 3.0 / 16.0 } else { 3.0 / (8.0 * n) };
            let sum = nb.iter().fold(V3::default(), |s, &j| s + m.verts[j as usize]);
            *v * (1.0 - n * beta) + sum * beta
        } else {
            *v
        };
        verts.push(moved);
    }
    let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
    let mut keys: Vec<_> = edges.keys().copied().collect();
    keys.sort();
    for e in keys {
        let (a, b) = (m.verts[e.0 as usize], m.verts[e.1 as usize]);
        let opposite = &edges[&e];
        let p = if opposite.len() == 2 {
            (a + b) * 0.375 + (m.verts[opposite[0] as usize] + m.verts[opposite[1] as usize]) * 0.125
        } else {
            (a + b) * 0.5
        };
        mid.insert(e, verts.len() as u32);
        verts.push(p);
    }
    let mut tris = Vec::with_capacity(m.tris.len() * 4);
    for &[a, b, c] in &m.tris {
        let (ab, bc, ca) = (mid[&key(a, b)], mid[&key(b, c)], mid[&key(c, a)]);
        tris.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
    }
    Mesh { verts, tris }
}

fn mirror(m: &Mesh, axis: Axis3) -> Mesh {
    let n = m.verts.len() as u32;
    let mut out = m.clone();
    // Vertices on the mirror plane are shared, so the two halves join up.
    let mut twin = Vec::with_capacity(m.verts.len());
    for (i, v) in m.verts.iter().enumerate() {
        if axis.get(*v).abs() < 1e-4 {
            twin.push(i as u32);
        } else {
            let mut flipped = *v;
            axis.set(&mut flipped, -axis.get(*v));
            twin.push(out.verts.len() as u32);
            out.verts.push(flipped);
        }
    }
    let _ = n;
    for t in &m.tris {
        out.tris.push([twin[t[0] as usize], twin[t[2] as usize], twin[t[1] as usize]]);
    }
    out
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

fn array(m: &Mesh, count: u8, offset: V3) -> Mesh {
    let count = (count as usize).clamp(1, 32);
    let count = count.min((MAX_TRIS / m.tris.len().max(1)).max(1));
    let (lo, hi) = bounds(m);
    let step = (hi - lo).times(offset);
    let mut out = Mesh { verts: Vec::new(), tris: Vec::new() };
    for i in 0..count {
        let first = out.verts.len() as u32;
        let shift = step * i as f32;
        out.verts.extend(m.verts.iter().map(|&v| v + shift));
        out.tris.extend(m.tris.iter().map(|t| t.map(|k| k + first)));
    }
    out
}

fn solidify(m: &Mesh, thickness: f32) -> Mesh {
    let n = normals(&m.verts, &m.tris);
    let count = m.verts.len() as u32;
    let mut out = m.clone();
    out.verts.extend(m.verts.iter().zip(&n).map(|(&v, &n)| v - n * thickness));
    for t in &m.tris {
        out.tris.push([t[0] + count, t[2] + count, t[1] + count]);
    }
    // A wall along every border, so open surfaces become closed slabs.
    let mut directed: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            *directed.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    for (&(a, b), _) in directed.iter().filter(|(&(a, b), _)| !directed.contains_key(&(b, a))) {
        out.tris.push([b, a, a + count]);
        out.tris.push([b, a + count, b + count]);
    }
    out
}

fn smooth(m: &Mesh, factor: f32, passes: u8) -> Mesh {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    let mut nb: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); m.verts.len()];
    for t in &m.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *edges.entry(key(a, b)).or_default() += 1;
            nb[a as usize].insert(b);
            nb[b as usize].insert(a);
        }
    }
    let mut fixed = vec![false; m.verts.len()];
    for (&(a, b), &n) in &edges {
        if n == 1 {
            fixed[a as usize] = true;
            fixed[b as usize] = true;
        }
    }
    let mut verts = m.verts.clone();
    for _ in 0..passes.min(10) {
        let old = verts.clone();
        for i in 0..verts.len() {
            if fixed[i] || nb[i].is_empty() {
                continue;
            }
            let avg = nb[i].iter().fold(V3::default(), |s, &j| s + old[j as usize]) * (1.0 / nb[i].len() as f32);
            verts[i] = old[i] + (avg - old[i]) * factor.clamp(0.0, 1.0);
        }
    }
    Mesh { verts, tris: m.tris.clone() }
}

fn twist(m: &Mesh, axis: Axis3, angle: f32) -> Mesh {
    let (lo, hi) = bounds(m);
    let (low, span) = (axis.get(lo), (axis.get(hi) - axis.get(lo)).max(1e-6));
    let verts = m
        .verts
        .iter()
        .map(|&v| {
            let turn = (angle * ((axis.get(v) - low) / span - 0.5)).to_radians();
            let (s, c) = turn.sin_cos();
            match axis {
                Axis3::X => v3(v.x, v.y * c - v.z * s, v.y * s + v.z * c),
                Axis3::Y => v3(v.x * c + v.z * s, v.y, -v.x * s + v.z * c),
                Axis3::Z => v3(v.x * c - v.y * s, v.x * s + v.y * c, v.z),
            }
        })
        .collect();
    Mesh { verts, tris: m.tris.clone() }
}
