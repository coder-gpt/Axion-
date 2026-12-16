//! Editing a mesh by hand: select vertices, edges or faces, extrude, subdivide, delete.
//!
//! A selection is a set of vertices. A face counts as selected when all three corners are,
//! an edge when both ends are. That one rule serves all three selection modes.

use crate::math::V3;
use crate::mesh::Mesh;
use std::collections::{BTreeSet, HashMap, HashSet};

pub type Selection = BTreeSet<u32>;

/// Triangles with every corner selected.
pub fn selected_faces(m: &Mesh, sel: &Selection) -> Vec<usize> {
    m.tris
        .iter()
        .enumerate()
        .filter(|(_, t)| t.iter().all(|v| sel.contains(v)))
        .map(|(i, _)| i)
        .collect()
}

/// Pushes the selected faces out as a new layer joined to the rest by side walls.
/// Returns the new selection: the copies of the selected vertices.
pub fn extrude(m: &mut Mesh, sel: &Selection) -> Selection {
    let faces = selected_faces(m, sel);
    if faces.is_empty() {
        return sel.clone();
    }
    let used: BTreeSet<u32> = faces.iter().flat_map(|&f| m.tris[f]).collect();
    let mut copy: HashMap<u32, u32> = HashMap::new();
    for &v in &used {
        copy.insert(v, m.verts.len() as u32);
        m.verts.push(m.verts[v as usize]);
    }
    // Edges on the border of the selected region, in the direction the faces use them.
    let mut directed: HashSet<(u32, u32)> = HashSet::new();
    for &f in &faces {
        let t = m.tris[f];
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    let border: Vec<(u32, u32)> = directed.iter().copied().filter(|&(a, b)| !directed.contains(&(b, a))).collect();
    for &f in &faces {
        m.tris[f] = m.tris[f].map(|v| copy[&v]);
    }
    for (a, b) in border {
        let (a2, b2) = (copy[&a], copy[&b]);
        m.tris.push([a, b, b2]);
        m.tris.push([a, b2, a2]);
    }
    used.iter().map(|v| copy[v]).collect()
}

/// Splits triangles into four. Selected faces are split (all faces if nothing is selected).
/// Neighbours get matching cuts so no gaps open up.
pub fn subdivide(m: &mut Mesh, sel: &Selection) -> Selection {
    let mut chosen: HashSet<usize> = selected_faces(m, sel).into_iter().collect();
    if chosen.is_empty() {
        chosen = (0..m.tris.len()).collect();
    }
    let mut cut: HashMap<(u32, u32), u32> = HashMap::new();
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    for &f in &chosen {
        let t = m.tris[f];
        for k in 0..3 {
            let e = key(t[k], t[(k + 1) % 3]);
            if !cut.contains_key(&e) {
                let p = (m.verts[e.0 as usize] + m.verts[e.1 as usize]) * 0.5;
                cut.insert(e, m.verts.len() as u32);
                m.verts.push(p);
            }
        }
    }
    let mut out = Vec::with_capacity(m.tris.len() * 2);
    let mut grown = Selection::new();
    for (i, &[a, b, c]) in m.tris.iter().enumerate() {
        let mid = [cut.get(&key(a, b)), cut.get(&key(b, c)), cut.get(&key(c, a))];
        let splits = mid.iter().filter(|m| m.is_some()).count();
        match splits {
            0 => out.push([a, b, c]),
            3 => {
                let (ab, bc, ca) = (*mid[0].unwrap(), *mid[1].unwrap(), *mid[2].unwrap());
                out.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
                if chosen.contains(&i) {
                    grown.extend([a, b, c, ab, bc, ca]);
                }
            }
            1 => {
                // Rotate so the cut edge is the first one.
                let r = mid.iter().position(|m| m.is_some()).unwrap();
                let (p, q, s) = [[a, b, c], [b, c, a], [c, a, b]][r].into();
                let n = *mid[r].unwrap();
                out.extend([[p, n, s], [n, q, s]]);
            }
            _ => {
                // Two cuts: rotate so the uncut edge is the last one.
                let r = mid.iter().position(|m| m.is_none()).unwrap();
                let [p, q, s] = [[c, a, b], [a, b, c], [b, c, a]][r];
                let (m1, m2) = ([mid[(r + 1) % 3], mid[(r + 2) % 3]][0], [mid[(r + 1) % 3], mid[(r + 2) % 3]][1]);
                let (m1, m2) = (*m1.unwrap(), *m2.unwrap());
                // Cut edges are p-q (m1) and q-s (m2); s-p is whole.
                out.extend([[m1, q, m2], [p, m1, m2], [p, m2, s]]);
            }
        }
    }
    m.tris = out;
    if grown.is_empty() {
        sel.clone()
    } else {
        grown
    }
}

/// Removes the selected faces, and any vertices left unused.
pub fn delete_faces(m: &mut Mesh, sel: &Selection) {
    let gone: HashSet<usize> = selected_faces(m, sel).into_iter().collect();
    let kept: Vec<[u32; 3]> = m.tris.iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, t)| *t).collect();
    let mut index: HashMap<u32, u32> = HashMap::new();
    let mut verts: Vec<V3> = Vec::new();
    let tris = kept
        .iter()
        .map(|t| {
            t.map(|v| {
                *index.entry(v).or_insert_with(|| {
                    verts.push(m.verts[v as usize]);
                    (verts.len() - 1) as u32
                })
            })
        })
        .collect();
    *m = Mesh { verts, tris };
}

// ---- picking and transforming in the viewport ----

use crate::math::{v3, M3};
use crate::render::{pick, View};
use crate::scene::Object;
use eframe::egui::{Pos2, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SelMode {
    Vertex,
    Edge,
    Face,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Move,
    Rotate,
    Resize,
}

pub fn world_verts(o: &Object) -> Vec<V3> {
    o.sculpted.as_ref().map_or_else(Vec::new, |m| m.verts.iter().map(|&v| o.to_world(v)).collect())
}

/// What a tap at `at` would select: the vertices of the nearest vertex, edge or face.
pub fn pick_element(o: &Object, view: &View, at: Pos2, mode: SelMode) -> Option<Vec<u32>> {
    let m = o.sculpted.as_ref()?;
    let world = world_verts(o);
    let closed = m.is_closed();
    let normal = crate::sculpt::normals(&world, &m.tris);
    let facing = |i: usize| !closed || normal[i].dot(view.eye - world[i]) > 0.0;
    let screen: Vec<Option<Pos2>> = world.iter().map(|&p| view.project(p)).collect();
    match mode {
        SelMode::Vertex => (0..world.len())
            .filter(|&i| facing(i))
            .filter_map(|i| Some((i, screen[i]?.distance(at))))
            .filter(|&(_, d)| d < 26.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| vec![i as u32]),
        SelMode::Edge => {
            let mut seen = HashSet::new();
            let mut best: Option<(f32, [u32; 2])> = None;
            for t in &m.tris {
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    if !seen.insert((a.min(b), a.max(b))) || !(facing(a as usize) || facing(b as usize)) {
                        continue;
                    }
                    let (Some(p), Some(q)) = (screen[a as usize], screen[b as usize]) else { continue };
                    let ab = q - p;
                    let s = if ab.length_sq() > 1e-6 { ((at - p).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
                    let d = (p + ab * s).distance(at);
                    if d < 22.0 && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, [a, b]));
                    }
                }
            }
            best.map(|(_, e)| e.to_vec())
        }
        SelMode::Face => {
            let shown = Mesh { verts: world, tris: m.tris.clone() };
            let hit = pick(&[shown], view.eye, view.ray(at))?;
            Some(m.tris[hit.tri].to_vec())
        }
    }
}

/// Toggles an element: if all its vertices are selected it is deselected, otherwise selected.
pub fn toggle(sel: &mut Selection, element: &[u32]) {
    if element.iter().all(|v| sel.contains(v)) {
        for v in element {
            sel.remove(v);
        }
    } else {
        sel.extend(element.iter().copied());
    }
}

pub fn centroid(o: &Object, sel: &Selection) -> Option<V3> {
    let m = o.sculpted.as_ref()?;
    let pts: Vec<V3> = sel.iter().filter_map(|&v| m.verts.get(v as usize)).map(|&v| o.to_world(v)).collect();
    (!pts.is_empty()).then(|| pts.iter().fold(V3::default(), |s, &p| s + p) * (1.0 / pts.len() as f32))
}

/// Moves, turns or scales the selected vertices from where they started.
/// `axis` is a world direction, or None for free movement.
pub fn transform_selection(o: &mut Object, start: &Mesh, sel: &Selection, total: Vec2, op: Op, axis: Option<V3>, view: &View) {
    let (r, pos, size) = (o.rotation(), o.pos, o.size);
    let to_world = |v: V3| r.apply(v.times(size)) + pos;
    let to_local = |w: V3| r.unapply(w - pos).over(size);
    let pts: Vec<V3> = sel.iter().filter_map(|&v| start.verts.get(v as usize)).map(|&v| to_world(v)).collect();
    if pts.is_empty() {
        return;
    }
    let c = pts.iter().fold(V3::default(), |s, &p| s + p) * (1.0 / pts.len() as f32);
    let k = view.units_per_point(c);
    let along = |d: V3| -> f32 {
        match (view.project(c), view.project(c + d)) {
            (Some(a), Some(b)) if (b - a).length_sq() > 4.0 => total.dot(b - a) / (b - a).length_sq(),
            _ => 0.0,
        }
    };
    let offset = match (op, axis) {
        (Op::Move, Some(d)) => d * along(d),
        (Op::Move, None) => view.right * (total.x * k) - view.up * (total.y * k),
        _ => V3::default(),
    };
    let turn = match (op, axis) {
        (Op::Rotate, None) => M3::from_degrees(v3(total.y * 0.6, total.x * 0.6, 0.0)),
        (Op::Rotate, Some(d)) => {
            let deg = (total.x + total.y) * 0.6;
            M3::from_degrees(v3(d.x * deg, d.y * deg, d.z * deg))
        }
        _ => M3::from_degrees(V3::default()),
    };
    let grow = ((total.x - total.y) * 0.006).exp();
    let Some(out) = o.sculpted.as_mut() else { return };
    for &v in sel {
        let Some(&original) = start.verts.get(v as usize) else { continue };
        let w = to_world(original);
        let moved = match op {
            Op::Move => w + offset,
            Op::Rotate => c + turn.apply(w - c),
            Op::Resize => match axis {
                None => c + (w - c) * grow,
                Some(d) => w + d * ((w - c).dot(d) * (grow - 1.0)),
            },
        };
        if let Some(slot) = out.verts.get_mut(v as usize) {
            *slot = to_local(moved);
        }
    }
}
