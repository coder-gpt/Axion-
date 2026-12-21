//! Sculpting brushes. Brush maths happens in world space so stretched objects behave.

use crate::math::V3;
use crate::mesh::Mesh;
use crate::scene::Object;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brush {
    Draw,
    Carve,
    Inflate,
    Smooth,
    Grab,
    /// Levels the surface towards a plane.
    Flatten,
    /// Pulls the surface in towards the brush centre, sharpening edges.
    Pinch,
    /// Cuts a sharp groove.
    Crease,
    /// Builds up material while levelling it.
    Clay,
}

impl Brush {
    pub const ALL: [Brush; 9] =
        [Brush::Draw, Brush::Carve, Brush::Inflate, Brush::Smooth, Brush::Grab, Brush::Flatten, Brush::Pinch, Brush::Crease, Brush::Clay];

    /// Short label for brushes that have no icon.
    pub fn short(self) -> &'static str {
        match self {
            Brush::Flatten => "Flat",
            Brush::Pinch => "Pinch",
            Brush::Crease => "Crease",
            Brush::Clay => "Clay",
            _ => "",
        }
    }
}

/// Area-weighted vertex normals.
pub fn normals(verts: &[V3], tris: &[[u32; 3]]) -> Vec<V3> {
    let mut n = vec![V3::default(); verts.len()];
    for t in tris {
        let [a, b, c] = t.map(|i| verts[i as usize]);
        let f = (b - a).cross(c - a);
        for &i in t {
            n[i as usize] = n[i as usize] + f;
        }
    }
    n.into_iter().map(V3::norm).collect()
}

fn falloff(distance: f32, radius: f32) -> f32 {
    let t = (1.0 - distance / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Turns the object into an editable mesh the first time it is sculpted.
pub fn begin<'a>(o: &'a mut Object, base: &Mesh) -> &'a mut Mesh {
    o.sculpted.get_or_insert_with(|| base.clone())
}

/// One brush stamp at `center`. `surface` is the surface normal there.
pub fn dab(o: &mut Object, brush: Brush, center: V3, surface: V3, radius: f32, strength: f32) {
    let Some(mesh) = o.sculpted.as_ref() else { return };
    let world: Vec<V3> = mesh.verts.iter().map(|&v| o.to_world(v)).collect();
    let mut moved: Vec<(usize, V3)> = Vec::new();
    let step = radius * 0.12 * strength;

    match brush {
        Brush::Draw | Brush::Carve | Brush::Inflate => {
            let vn = if brush == Brush::Inflate {
                normals(&world, &mesh.tris)
            } else {
                Vec::new()
            };
            let sign = if brush == Brush::Carve { -1.0 } else { 1.0 };
            for (i, &p) in world.iter().enumerate() {
                let f = falloff((p - center).len(), radius);
                if f > 0.0 {
                    let dir = if brush == Brush::Inflate { vn[i] } else { surface };
                    moved.push((i, p + dir * (sign * step * f)));
                }
            }
        }
        Brush::Smooth => {
            let mut sum = vec![V3::default(); world.len()];
            let mut count = vec![0u32; world.len()];
            for t in &mesh.tris {
                for k in 0..3 {
                    let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                    sum[a] = sum[a] + world[b];
                    count[a] += 1;
                    sum[b] = sum[b] + world[a];
                    count[b] += 1;
                }
            }
            for (i, &p) in world.iter().enumerate() {
                let f = falloff((p - center).len(), radius) * strength;
                if f > 0.0 && count[i] > 0 {
                    let average = sum[i] * (1.0 / count[i] as f32);
                    moved.push((i, p + (average - p) * f));
                }
            }
        }
        Brush::Flatten | Brush::Clay => {
            // The plane passes through the surface points under the brush, weighted by the falloff.
            let (mut centre, mut total) = (V3::default(), 0.0);
            for &p in &world {
                let f = falloff((p - center).len(), radius);
                centre = centre + p * f;
                total += f;
            }
            if total > 1e-6 {
                let plane = centre * (1.0 / total);
                let lift = if brush == Brush::Clay { radius * 0.05 * strength } else { 0.0 };
                for (i, &p) in world.iter().enumerate() {
                    let f = falloff((p - center).len(), radius);
                    if f > 0.0 {
                        let off = (p - plane).dot(surface);
                        let k = f * (strength * 0.6).min(1.0);
                        moved.push((i, p - surface * (off * k) + surface * (lift * f)));
                    }
                }
            }
        }
        Brush::Pinch | Brush::Crease => {
            for (i, &p) in world.iter().enumerate() {
                let f = falloff((p - center).len(), radius);
                if f > 0.0 {
                    let towards = (center - p) * (f * strength * 0.3);
                    let groove = if brush == Brush::Crease { surface * (-step * f) } else { V3::default() };
                    moved.push((i, p + towards + groove));
                }
            }
        }
        Brush::Grab => {}
    }
    apply(o, &moved);
}

/// Pulls the area around `center` along `delta`. `start` is the mesh when the drag began.
pub fn grab(o: &mut Object, start: &Mesh, center: V3, delta: V3, radius: f32) {
    let moved: Vec<(usize, V3)> = start
        .verts
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let p = o.to_world(v);
            (i, p + delta * falloff((p - center).len(), radius))
        })
        .collect();
    apply(o, &moved);
}

fn apply(o: &mut Object, moved: &[(usize, V3)]) {
    let local: Vec<(usize, V3)> = moved.iter().map(|&(i, p)| (i, o.to_local(p))).collect();
    if let Some(m) = o.sculpted.as_mut() {
        for (i, p) in local {
            m.verts[i] = p;
        }
    }
}
