//! The "Render image" path: a small ray tracer with a sun, point lights, soft shadows,
//! reflections (metal, glass, ice), glow (neon and emissive things bloom and light their
//! surroundings) and a sky. It runs on the CPU across all cores.

use crate::math::{v3, V3};
use crate::mesh::Shape;
use crate::scene::{Component, Library, Material, Project};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy)]
pub struct Cam {
    pub eye: V3,
    pub forward: V3,
    pub up: V3,
    /// Vertical field of view, degrees.
    pub fov: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    Draft,
    Good,
    Best,
}

/// Which renderer makes the still image.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Engine {
    /// The quick ray tracer: direct light, soft shadows, reflections.
    #[default]
    Fast,
    /// Path tracing: light bounces around the scene, so colours bleed and shadows fill in softly.
    Path,
}

impl Engine {
    pub const ALL: [Engine; 2] = [Engine::Fast, Engine::Path];

    pub fn name(self) -> &'static str {
        match self {
            Engine::Fast => "Fast",
            Engine::Path => "Path tracing",
        }
    }
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Draft, Quality::Good, Quality::Best];

    pub fn name(self) -> &'static str {
        match self {
            Quality::Draft => "Draft 480x270",
            Quality::Good => "Good 800x450",
            Quality::Best => "Best 1280x720",
        }
    }

    /// Samples per pixel when path tracing.
    pub fn path_samples(self) -> usize {
        match self {
            Quality::Draft => 12,
            Quality::Good => 40,
            Quality::Best => 96,
        }
    }

    /// Width, height, samples per pixel.
    pub fn size(self) -> (usize, usize, usize) {
        match self {
            Quality::Draft => (480, 270, 1),
            Quality::Good => (800, 450, 4),
            Quality::Best => (1280, 720, 6),
        }
    }
}

/// The camera object to render through, or None when the scene has no camera.
pub fn scene_camera(project: &Project, prefer: Option<usize>) -> Option<Cam> {
    let is_cam = |o: &&crate::scene::Object| o.shape == Shape::Camera;
    let o = prefer.and_then(|i| project.objects.get(i)).filter(is_cam).or_else(|| project.objects.iter().find(is_cam))?;
    let r = o.rotation();
    Some(Cam { eye: o.pos, forward: r.apply(v3(0.0, 0.0, -1.0)), up: r.apply(v3(0.0, 1.0, 0.0)), fov: o.fov })
}

#[derive(Clone, Copy)]
struct Surf {
    color: V3,
    /// Mirror strength at head-on view.
    refl: f32,
    /// 1 for metals: reflections take the surface colour.
    metal: f32,
    emit: f32,
    alpha: f32,
    spec: f32,
    shiny: f32,
}

struct Tri {
    a: V3,
    e1: V3,
    e2: V3,
    n: [V3; 3],
    surf: u32,
    /// Texture index (u32::MAX for none), object-space corners, projection axis and repeats.
    tex: u32,
    tp: [V3; 3],
    axis: u8,
    tscale: f32,
}

struct Light {
    pos: V3,
    color: V3,
    range: f32,
}

#[derive(Clone, Copy)]
struct Node {
    lo: V3,
    hi: V3,
    /// Inner node: index of the left child (right is the next one after its subtree is
    /// built, stored in `b`). Leaf: first triangle.
    a: u32,
    b: u32,
    count: u32,
}

pub struct Scene {
    tris: Vec<Tri>,
    surfs: Vec<Surf>,
    lights: Vec<Light>,
    nodes: Vec<Node>,
    ground: bool,
    textures: Vec<crate::texture::Texture>,
}

fn lin(c: [u8; 3]) -> V3 {
    let f = |x: u8| (x as f32 / 255.0).powf(2.2);
    v3(f(c[0]), f(c[1]), f(c[2]))
}

fn surface(o: &crate::scene::Object) -> Surf {
    let color = lin(o.color);
    let base = Surf { color, refl: 0.0, metal: 0.0, emit: 0.0, alpha: 1.0 - o.transparency.clamp(0.0, 1.0), spec: 0.12, shiny: 24.0 };
    match o.material {
        Material::Plastic => base,
        Material::SmoothPlastic => Surf { refl: 0.06, spec: 0.5, shiny: 80.0, ..base },
        Material::Neon => Surf { emit: 1.6, spec: 0.0, ..base },
        Material::Wood | Material::Brick | Material::Concrete | Material::Grass => Surf { spec: 0.03, shiny: 8.0, ..base },
        Material::Metal => Surf { refl: 0.85, metal: 1.0, spec: 1.0, shiny: 120.0, ..base },
        Material::Ice => Surf { refl: 0.12, spec: 0.6, shiny: 90.0, alpha: base.alpha.min(0.7), ..base },
        Material::Glass => Surf { refl: 0.1, spec: 0.9, shiny: 150.0, alpha: base.alpha.min(0.25), ..base },
    }
}

impl Scene {
    pub fn build(project: &Project, library: &Library, ground: bool) -> Scene {
        let mut tris = Vec::new();
        let mut surfs = Vec::new();
        let mut lights = Vec::new();
        for o in &project.objects {
            if o.shape == Shape::Camera || o.transparency >= 0.999 {
                continue;
            }
            let s = surface(o);
            let sid = surfs.len() as u32;
            surfs.push(s);
            for c in &o.components {
                if let Component::Light { color, brightness, range, .. } = c {
                    lights.push(Light { pos: o.pos, color: lin(*color) * *brightness, range: *range });
                }
            }
            if s.emit > 0.0 {
                let reach = o.size.x.max(o.size.y).max(o.size.z) * 3.0 + 4.0;
                lights.push(Light { pos: o.pos, color: s.color * 1.4, range: reach });
            }
            let m = o.world_mesh(library.get(o.shape));
            let tex = o
                .texture
                .as_ref()
                .and_then(|name| project.textures.iter().position(|t| &t.name == name))
                .map_or(u32::MAX, |i| i as u32);
            let rot = o.rotation();
            let local = |p: V3| rot.unapply(p - o.pos);
            let face: Vec<V3> = m
                .tris
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| m.verts[i as usize]);
                    (b - a).cross(c - a).norm()
                })
                .collect();
            // Vertex normals that round off gentle curves but keep hard edges crisp.
            let mut around: Vec<Vec<u32>> = vec![Vec::new(); m.verts.len()];
            for (f, t) in m.tris.iter().enumerate() {
                for &v in t {
                    around[v as usize].push(f as u32);
                }
            }
            for (f, t) in m.tris.iter().enumerate() {
                let [a, b, c] = t.map(|i| m.verts[i as usize]);
                let n = t.map(|v| {
                    let mut sum = V3::default();
                    for &g in &around[v as usize] {
                        if face[g as usize].dot(face[f]) > 0.8 {
                            sum = sum + face[g as usize];
                        }
                    }
                    if sum.len() < 1e-6 {
                        face[f]
                    } else {
                        sum.norm()
                    }
                });
                let tp = [local(a), local(b), local(c)];
                let axis = crate::texture::axis_of((tp[1] - tp[0]).cross(tp[2] - tp[0]));
                tris.push(Tri { a, e1: b - a, e2: c - a, n, surf: sid, tex, tp, axis, tscale: o.tex_scale });
            }
        }
        let mut sc = Scene { tris, surfs, lights, nodes: Vec::new(), ground, textures: project.textures.clone() };
        sc.build_bvh();
        sc
    }

    fn build_bvh(&mut self) {
        let n = self.tris.len();
        if n == 0 {
            return;
        }
        let centers: Vec<V3> = self.tris.iter().map(|t| t.a + (t.e1 + t.e2) * (1.0 / 3.0)).collect();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::with_capacity(n);
        self.split(&mut order, 0, n, &centers, &mut nodes);
        let tris = std::mem::take(&mut self.tris);
        let mut slots: Vec<Option<Tri>> = tris.into_iter().map(Some).collect();
        self.tris = order.iter().map(|&i| slots[i as usize].take().unwrap()).collect();
        self.nodes = nodes;
    }

    fn bounds_of(&self, order: &[u32]) -> (V3, V3) {
        let mut lo = v3(f32::MAX, f32::MAX, f32::MAX);
        let mut hi = v3(f32::MIN, f32::MIN, f32::MIN);
        for &i in order {
            let t = &self.tris[i as usize];
            for p in [t.a, t.a + t.e1, t.a + t.e2] {
                lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
                hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
            }
        }
        (lo, hi)
    }

    fn split(&self, order: &mut [u32], from: usize, to: usize, centers: &[V3], nodes: &mut Vec<Node>) -> u32 {
        let (lo, hi) = self.bounds_of(&order[from..to]);
        let id = nodes.len() as u32;
        nodes.push(Node { lo, hi, a: from as u32, b: 0, count: (to - from) as u32 });
        if to - from <= 4 {
            return id;
        }
        let ext = hi - lo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let key = |i: &u32| {
            let c = centers[*i as usize];
            [c.x, c.y, c.z][axis]
        };
        order[from..to].sort_by(|a, b| key(a).total_cmp(&key(b)));
        let mid = (from + to) / 2;
        let left = self.split(order, from, mid, centers, nodes);
        let right = self.split(order, mid, to, centers, nodes);
        nodes[id as usize].a = left;
        nodes[id as usize].b = right;
        nodes[id as usize].count = 0;
        id
    }

    /// Nearest hit: distance, triangle index, barycentrics.
    fn closest(&self, o: V3, d: V3, tmax: f32) -> Option<(f32, usize, f32, f32)> {
        self.walk(o, d, tmax, false)
    }

    fn blocked(&self, o: V3, d: V3, tmax: f32) -> bool {
        self.walk(o, d, tmax, true).is_some()
    }

    fn walk(&self, o: V3, d: V3, tmax: f32, any: bool) -> Option<(f32, usize, f32, f32)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = v3(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut best: Option<(f32, usize, f32, f32)> = None;
        let mut limit = tmax;
        let mut stack = [0u32; 64];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let n = &self.nodes[stack[top] as usize];
            let (t1, t2) = ((n.lo.x - o.x) * inv.x, (n.hi.x - o.x) * inv.x);
            let (u1, u2) = ((n.lo.y - o.y) * inv.y, (n.hi.y - o.y) * inv.y);
            let (w1, w2) = ((n.lo.z - o.z) * inv.z, (n.hi.z - o.z) * inv.z);
            let near = t1.min(t2).max(u1.min(u2)).max(w1.min(w2));
            let far = t1.max(t2).min(u1.max(u2)).min(w1.max(w2));
            if far < near.max(0.0) || near > limit {
                continue;
            }
            if n.count == 0 {
                if top + 2 <= stack.len() {
                    stack[top] = n.b;
                    stack[top + 1] = n.a;
                    top += 2;
                }
                continue;
            }
            for i in n.a as usize..(n.a + n.count) as usize {
                let t = &self.tris[i];
                if any && self.surfs[t.surf as usize].alpha < 0.5 {
                    continue;
                }
                let p = d.cross(t.e2);
                let det = t.e1.dot(p);
                if det.abs() < 1e-9 {
                    continue;
                }
                let k = 1.0 / det;
                let s = o - t.a;
                let u = s.dot(p) * k;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let q = s.cross(t.e1);
                let v = d.dot(q) * k;
                if v < 0.0 || u + v > 1.0 {
                    continue;
                }
                let dist = t.e2.dot(q) * k;
                if dist > 1e-4 && dist < limit {
                    limit = dist;
                    best = Some((dist, i, u, v));
                    if any {
                        return best;
                    }
                }
            }
        }
        best
    }
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    fn unit(&mut self) -> V3 {
        loop {
            let v = v3(self.next() * 2.0 - 1.0, self.next() * 2.0 - 1.0, self.next() * 2.0 - 1.0);
            let l = v.len();
            if l > 0.05 && l <= 1.0 {
                return v * (1.0 / l);
            }
        }
    }
}

fn sky(d: V3) -> V3 {
    let t = d.y.clamp(0.0, 1.0).powf(0.6);
    let horizon = v3(0.62, 0.72, 0.85);
    let zenith = v3(0.16, 0.34, 0.68);
    let below = v3(0.18, 0.19, 0.22);
    if d.y < 0.0 {
        below
    } else {
        horizon * (1.0 - t) + zenith * t
    }
}

const SUN: V3 = V3 { x: -0.45, y: 0.8, z: 0.4 };

impl Scene {
    /// Nearest surface along the ray: its material, normal facing the ray, and the point.
    fn intersect(&self, o: V3, d: V3) -> Option<(Surf, V3, V3)> {
        let tri_hit = self.closest(o, d, 1e9);
        let ground_t = (self.ground && d.y < -1e-5 && o.y > 0.0).then(|| -o.y / d.y);
        let (t, surf, n, p) = match (tri_hit, ground_t) {
            (Some((t, i, u, v)), g) if g.is_none_or(|gt| t < gt) => {
                let tr = &self.tris[i];
                let n = (tr.n[0] * (1.0 - u - v) + tr.n[1] * u + tr.n[2] * v).norm();
                let mut surf = self.surfs[tr.surf as usize];
                if let Some(tex) = self.textures.get(tr.tex as usize) {
                    let local = tr.tp[0] * (1.0 - u - v) + tr.tp[1] * u + tr.tp[2] * v;
                    let (tu, tv) = crate::texture::uv(local, tr.axis, tr.tscale);
                    surf.color = lin(tex.sample(tu, tv));
                }
                (t, surf, n, o + d * t)
            }
            (_, Some(gt)) => {
                let p = o + d * gt;
                let check = ((p.x.floor() + p.z.floor()) as i64).rem_euclid(2) == 0;
                let c = if check { 0.2 } else { 0.14 };
                let fade = (gt / 160.0).min(1.0).powi(2);
                let col = v3(c, c, c * 1.02) * (1.0 - fade) + v3(0.2, 0.22, 0.26) * fade;
                (gt, Surf { color: col, refl: 0.04, metal: 0.0, emit: 0.0, alpha: 1.0, spec: 0.05, shiny: 20.0 }, v3(0.0, 1.0, 0.0), p)
            }
            _ => return None,
        };
        let _ = t;
        let n = if n.dot(d) > 0.0 { -n } else { n };
        Some((surf, n, p))
    }

    /// One path-traced sample: diffuse light bounces, glossy reflection, glass pass-through.
    fn path(&self, mut o: V3, mut d: V3, rng: &mut Rng, glow: &mut V3) -> V3 {
        let mut through = v3(1.0, 1.0, 1.0);
        let mut sum = V3::default();
        for bounce in 0..5 {
            let Some((surf, n, p)) = self.intersect(o, d) else {
                sum = sum + through.times(sky(d) * 1.1);
                break;
            };
            let eps = p + n * 1e-3;
            if surf.emit > 0.0 {
                let e = surf.color * (surf.emit * 1.5);
                sum = sum + through.times(e);
                if bounce == 0 {
                    *glow = *glow + e * 0.5;
                }
            }
            // Clear glass lets the ray carry on straight through.
            if surf.alpha < 0.999 && rng.next() > surf.alpha {
                through = through.times(surf.color * 0.4 + v3(0.6, 0.6, 0.6));
                o = p - n * 1e-3;
                continue;
            }
            // Direct light from the sun and lamps, so small lights don't need luck to be found.
            let view = -d;
            let mut direct = V3::default();
            let mut lamp = |l: V3, color: V3, dist: f32| {
                let ndl = n.dot(l);
                if ndl > 0.0 && !self.blocked(eps, l, dist) {
                    direct = direct + surf.color.times(color) * ndl;
                }
            };
            lamp((SUN.norm() + rng.unit() * 0.06).norm(), v3(1.15, 1.05, 0.9) * 0.9, 1e9);
            for l in &self.lights {
                let to = l.pos + rng.unit() * 0.2 - p;
                let dist = to.len();
                if dist < l.range && dist > 1e-3 {
                    lamp(to * (1.0 / dist), l.color * ((1.0 - dist / l.range).powi(2) * 1.6), dist - 0.05);
                }
            }
            sum = sum + through.times(direct) * (1.0 - surf.metal * 0.8);
            // Pick the next direction: mirror-like for shiny things, diffuse for the rest.
            let cosine = n.dot(view).max(0.0);
            let fresnel = surf.refl + (1.0 - surf.refl) * if surf.refl > 0.0 { (1.0 - cosine).powi(5) * 0.6 } else { 0.0 };
            if rng.next() < fresnel {
                let tint = surf.color * surf.metal + v3(1.0, 1.0, 1.0) * (1.0 - surf.metal);
                through = through.times(tint);
                d = (d - n * (2.0 * d.dot(n)) + rng.unit() * (0.35 / (1.0 + surf.shiny * 0.05))).norm();
                if d.dot(n) < 0.0 {
                    d = d - n * (2.0 * d.dot(n));
                }
            } else {
                through = through.times(surf.color);
                d = (n + rng.unit()).norm();
            }
            o = eps;
            if bounce >= 2 {
                // Russian roulette keeps long paths cheap.
                let keep = through.x.max(through.y).max(through.z).clamp(0.1, 0.95);
                if rng.next() > keep {
                    break;
                }
                through = through * (1.0 / keep);
            }
        }
        // Clamp fireflies from rare bright paths.
        let m = sum.x.max(sum.y).max(sum.z);
        if m > 8.0 { sum * (8.0 / m) } else { sum }
    }

    fn trace(&self, o: V3, d: V3, depth: u32, rng: &mut Rng, glow: &mut V3) -> V3 {
        let Some((surf, n, p)) = self.intersect(o, d) else { return sky(d) };
        let eps = p + n * 1e-3;
        let mut c = V3::default();
        let albedo = surf.color;
        // Ambient light from the sky above and the ground below, darkened where tucked in.
        let up = n.y * 0.5 + 0.5;
        let mut ao = 1.0;
        if depth == 0 {
            let dir = (n + rng.unit()).norm();
            if self.blocked(eps, dir, 1.6) {
                ao = 0.45;
            }
        }
        let ambient = sky(v3(0.0, 1.0, 0.0)) * (0.45 * up) + v3(0.2, 0.2, 0.22) * (0.5 * (1.0 - up));
        c = c + albedo.times(ambient) * ao;
        let view = -d;
        let mut add_light = |l: V3, color: V3, c: &mut V3, dist: f32, sc: &Scene, rng: &mut Rng| {
            let ndl = n.dot(l);
            if ndl <= 0.0 || sc.blocked(eps, l, dist) {
                return;
            }
            let h = (l + view).norm();
            let sp = surf.spec * n.dot(h).max(0.0).powf(surf.shiny);
            let tint = albedo * surf.metal + v3(1.0, 1.0, 1.0) * (1.0 - surf.metal);
            *c = *c + albedo.times(color) * ndl * (1.0 - surf.metal * 0.8) + tint.times(color) * sp;
            let _ = rng;
        };
        let sun = (SUN.norm() + rng.unit() * 0.05).norm();
        add_light(sun, v3(1.15, 1.05, 0.9), &mut c, 1e9, self, rng);
        for l in &self.lights {
            let to = l.pos + rng.unit() * 0.2 - p;
            let dist = to.len();
            if dist > l.range || dist < 1e-3 {
                continue;
            }
            let fall = (1.0 - dist / l.range).powi(2);
            add_light(to * (1.0 / dist), l.color * (fall * 1.6), &mut c, dist - 0.05, self, rng);
        }
        if surf.emit > 0.0 {
            c = c + albedo * surf.emit;
            if depth == 0 {
                *glow = *glow + albedo * surf.emit;
            }
        }
        if depth < 3 {
            let cosine = n.dot(view).max(0.0);
            let fresnel = surf.refl + (1.0 - surf.refl) * if surf.refl > 0.0 { (1.0 - cosine).powi(5) * 0.6 } else { 0.0 };
            if fresnel > 0.01 {
                let r = d - n * (2.0 * d.dot(n));
                let mut ignore = V3::default();
                let rc = self.trace(eps, r, depth + 2, rng, &mut ignore);
                let tint = albedo * surf.metal + v3(1.0, 1.0, 1.0) * (1.0 - surf.metal);
                c = c * (1.0 - fresnel) + rc.times(tint) * fresnel;
            }
            if surf.alpha < 0.999 {
                let behind = self.trace(p - n * 1e-3, d, depth + 1, rng, glow);
                c = c * surf.alpha + behind * (1.0 - surf.alpha);
            }
        }
        c
    }
}

pub struct Job {
    pub width: usize,
    pub height: usize,
    pub rows_done: AtomicUsize,
    pub cancel: AtomicBool,
    pub result: Mutex<Option<Vec<u8>>>,
}

impl Job {
    pub fn new(width: usize, height: usize) -> Self {
        Job { width, height, rows_done: AtomicUsize::new(0), cancel: AtomicBool::new(false), result: Mutex::new(None) }
    }

    pub fn progress(&self) -> f32 {
        self.rows_done.load(Ordering::Relaxed) as f32 / self.height as f32
    }
}

/// Renders into `job.result` as RGBA bytes. Blocks until done (or cancelled).
pub fn render(scene: &Scene, cam: Cam, quality: Quality, job: &Job) {
    render_with(scene, cam, quality, Engine::Fast, job);
}

/// Like `render`, with a choice of engine.
pub fn render_with(scene: &Scene, cam: Cam, quality: Quality, engine: Engine, job: &Job) {
    let (w, h) = (job.width, job.height);
    let spp = if engine == Engine::Path { quality.path_samples() } else { quality.size().2 };
    let forward = cam.forward.norm();
    let right = forward.cross(cam.up).norm();
    let up = right.cross(forward);
    let half = (cam.fov.to_radians() * 0.5).tan();
    let aspect = w as f32 / h as f32;
    let next = AtomicUsize::new(0);
    let buf = Mutex::new(vec![0.0_f32; w * h * 6]);
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    let work = || loop {
        let y = next.fetch_add(1, Ordering::Relaxed);
        if y >= h || job.cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut row = vec![0.0_f32; w * 6];
        for x in 0..w {
            let mut rng = Rng((x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663) ^ 0x9e37_79b9 | 1);
            let (mut c, mut g) = (V3::default(), V3::default());
            for s in 0..spp {
                let (jx, jy) = if spp == 1 { (0.5, 0.5) } else { ((s as f32 + rng.next()) / spp as f32, rng.next()) };
                let px = ((x as f32 + jx) / w as f32 * 2.0 - 1.0) * half * aspect;
                let py = (1.0 - (y as f32 + jy) / h as f32 * 2.0) * half;
                let dir = (forward + right * px + up * py).norm();
                let mut glow = V3::default();
                c = c + if engine == Engine::Path { scene.path(cam.eye, dir, &mut rng, &mut glow) } else { scene.trace(cam.eye, dir, 0, &mut rng, &mut glow) };
                g = g + glow;
            }
            let k = 1.0 / spp as f32;
            row[x * 6..x * 6 + 6].copy_from_slice(&[c.x * k, c.y * k, c.z * k, g.x * k, g.y * k, g.z * k]);
        }
        buf.lock().unwrap()[y * w * 6..(y + 1) * w * 6].copy_from_slice(&row);
        job.rows_done.fetch_add(1, Ordering::Relaxed);
    };
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(&work);
        }
    });
    if job.cancel.load(Ordering::Relaxed) {
        return;
    }
    let buf = buf.into_inner().unwrap();
    *job.result.lock().unwrap() = Some(finish(&buf, w, h));
}

/// Bloom from the glow layer, tone mapping, gamma and a light vignette.
fn finish(buf: &[f32], w: usize, h: usize) -> Vec<u8> {
    let mut glow: Vec<f32> = (0..w * h).flat_map(|i| [buf[i * 6 + 3], buf[i * 6 + 4], buf[i * 6 + 5]]).collect();
    let radius = (w / 90).max(2);
    for _ in 0..3 {
        glow = blur(&glow, w, h, radius, true);
        glow = blur(&glow, w, h, radius, false);
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let (dx, dy) = (x as f32 / w as f32 - 0.5, y as f32 / h as f32 - 0.5);
            let vignette = 1.0 - (dx * dx + dy * dy) * 0.55;
            for k in 0..3 {
                let v = (buf[i * 6 + k] + glow[i * 3 + k] * 2.2) * vignette;
                let mapped = 1.0 - (-v * 1.15).exp();
                out.push((mapped.powf(1.0 / 2.2) * 255.0 + 0.5).clamp(0.0, 255.0) as u8);
            }
            out.push(255);
        }
    }
    out
}

fn blur(src: &[f32], w: usize, h: usize, r: usize, horizontal: bool) -> Vec<f32> {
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

/// Minimal PNG writer (uncompressed deflate), so no extra crate is needed.
pub fn png(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    fn crc(bytes: &[&[u8]]) -> u32 {
        let mut table = [0u32; 256];
        for (n, slot) in table.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        let mut c = 0xffff_ffff_u32;
        for part in bytes {
            for &b in *part {
                c = table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
            }
        }
        c ^ 0xffff_ffff
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(kind);
        out.extend(data);
        out.extend(crc(&[kind, data]).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0);
        raw.extend(&rgba[y * w * 4..(y + 1) * w * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut s) = (1u32, 0u32);
    for &b in &raw {
        a = (a + b as u32) % 65_521;
        s = (s + a) % 65_521;
    }
    z.extend(((s << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut head = Vec::new();
    head.extend((w as u32).to_be_bytes());
    head.extend((h as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A small picture of one object on a transparent background (menu and website icons).
pub fn render_icon(scene: &Scene, cam: Cam, size: usize, samples: usize) -> Vec<u8> {
    let forward = cam.forward.norm();
    let right = forward.cross(cam.up).norm();
    let up = right.cross(forward);
    let half = (cam.fov.to_radians() * 0.5).tan();
    let mut out = Vec::with_capacity(size * size * 4);
    let mut rng = Rng(0x1234_5679);
    for y in 0..size {
        for x in 0..size {
            let (mut c, mut hits) = (V3::default(), 0.0_f32);
            for s in 0..samples {
                let (jx, jy) = ((s as f32 + 0.5) / samples as f32, rng.next());
                let px = ((x as f32 + jx) / size as f32 * 2.0 - 1.0) * half;
                let py = (1.0 - (y as f32 + jy) / size as f32 * 2.0) * half;
                let dir = (forward + right * px + up * py).norm();
                if scene.closest(cam.eye, dir, 1e9).is_some() {
                    let mut glow = V3::default();
                    c = c + scene.trace(cam.eye, dir, 0, &mut rng, &mut glow);
                    hits += 1.0;
                }
            }
            let rgb = if hits > 0.0 { c * (1.0 / hits) } else { V3::default() };
            for v in [rgb.x, rgb.y, rgb.z] {
                out.push(((1.0 - (-v * 1.15).exp()).powf(1.0 / 2.2) * 255.0 + 0.5).clamp(0.0, 255.0) as u8);
            }
            out.push((hits / samples as f32 * 255.0 + 0.5) as u8);
        }
    }
    out
}
