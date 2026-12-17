//! Water: a particle fluid (position based fluids) that sloshes inside an object's box.
//! Three quality levels trade detail for speed by changing the particle count.

use crate::math::{v3, V3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Low,
    Medium,
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

    pub fn name(self) -> &'static str {
        match self {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High => "High",
        }
    }

    /// Roughly how many particles fill the water.
    pub fn particles(self) -> usize {
        match self {
            Quality::Low => 500,
            Quality::Medium => 1500,
            Quality::High => 3500,
        }
    }
}

/// The inside of the tank: an axis-aligned box.
#[derive(Clone, Copy)]
pub struct Tank {
    pub lo: V3,
    pub hi: V3,
}

impl Tank {
    pub fn of(pos: V3, size: V3) -> Tank {
        let half = size * 0.5;
        Tank { lo: pos - half, hi: pos + half }
    }
}

/// Where the particles start: a block of water resting on the tank's floor, `fill` (0..1) of its height.
/// Returns the positions and the spacing between particles.
pub fn initial(tank: Tank, fill: f32, quality: Quality) -> (Vec<V3>, f32) {
    let size = tank.hi - tank.lo;
    let depth = size.y * fill.clamp(0.05, 0.95);
    let volume = (size.x * depth * size.z).max(1e-3);
    let mut spacing = (volume / quality.particles() as f32).cbrt().max(0.02);
    let count = |s: f32| ((size.x / s) as usize) * ((depth / s) as usize) * ((size.z / s) as usize);
    // Fine-tune so the lattice holds about the wanted number.
    while count(spacing) > quality.particles() * 12 / 10 {
        spacing *= 1.03;
    }
    while count(spacing) < quality.particles() * 8 / 10 && spacing > 0.03 {
        spacing *= 0.97;
    }
    let (nx, ny, nz) = ((size.x / spacing) as usize, (depth / spacing) as usize, (size.z / spacing) as usize);
    let mut out = Vec::with_capacity(nx * ny * nz);
    let origin = tank.lo + v3(spacing * 0.5, spacing * 0.5, spacing * 0.5);
    for y in 0..ny {
        for z in 0..nz {
            for x in 0..nx {
                // A small offset keeps the lattice from locking into rigid columns.
                let jitter = ((x * 7 + y * 13 + z * 29) % 17) as f32 / 17.0 * spacing * 0.1;
                out.push(origin + v3(x as f32 * spacing + jitter, y as f32 * spacing, z as f32 * spacing - jitter));
            }
        }
    }
    (out, spacing)
}

pub struct Fluid {
    pub pos: Vec<V3>,
    vel: Vec<V3>,
    pub spacing: f32,
    h: f32,
    rest: f32,
}

const GRAVITY: f32 = 120.0;
const SUBSTEP: f32 = 1.0 / 90.0;

impl Fluid {
    pub fn new(tank: Tank, fill: f32, quality: Quality) -> Fluid {
        let (pos, spacing) = initial(tank, fill, quality);
        let n = pos.len();
        Fluid { pos, vel: vec![V3::default(); n], spacing, h: spacing * 2.2, rest: 1.0 / spacing.powi(3) }
    }

    /// Gives every particle the same push, to start the water sloshing.
    pub fn kick(&mut self, v: V3) {
        for p in &mut self.vel {
            *p = *p + v;
        }
    }

    /// Speed of particle `i`, for colouring.
    /// Pushes water out of a solid box that sits in the tank, and drags it along with the box.
    pub fn push_out(&mut self, tank: Tank, lo: V3, hi: V3, speed: V3) {
        let r = self.spacing * 0.5;
        let (lo, hi) = (lo - v3(r, r, r), hi + v3(r, r, r));
        for i in 0..self.pos.len() {
            let p = self.pos[i];
            if p.x <= lo.x || p.x >= hi.x || p.y <= lo.y || p.y >= hi.y || p.z <= lo.z || p.z >= hi.z {
                continue;
            }
            // Leave by the nearest face.
            let gaps = [p.x - lo.x, hi.x - p.x, p.y - lo.y, hi.y - p.y, p.z - lo.z, hi.z - p.z];
            let face = (0..6).min_by(|&a, &b| gaps[a].total_cmp(&gaps[b])).unwrap_or(3);
            let mut q = p;
            match face {
                0 => q.x = lo.x,
                1 => q.x = hi.x,
                2 => q.y = lo.y,
                3 => q.y = hi.y,
                4 => q.z = lo.z,
                _ => q.z = hi.z,
            }
            self.pos[i] = v3(
                q.x.clamp(tank.lo.x + r, (tank.hi.x - r).max(tank.lo.x + r)),
                q.y.clamp(tank.lo.y + r, (tank.hi.y - r).max(tank.lo.y + r)),
                q.z.clamp(tank.lo.z + r, (tank.hi.z - r).max(tank.lo.z + r)),
            );
            self.vel[i] = self.vel[i] + speed * 0.7;
        }
    }

    pub fn speed(&self, i: usize) -> f32 {
        self.vel[i].len()
    }

    /// Advances by `dt` seconds (several small steps).
    pub fn step(&mut self, tank: Tank, dt: f32) {
        let steps = ((dt.min(0.05) / SUBSTEP).round() as usize).clamp(1, 3);
        for _ in 0..steps {
            self.substep(tank, SUBSTEP);
        }
    }

    fn substep(&mut self, tank: Tank, dt: f32) {
        let n = self.pos.len();
        let r = self.spacing * 0.5;
        let (lo, hi) = (tank.lo + v3(r, r, r), tank.hi - v3(r, r, r));
        let clamp = |p: V3| v3(p.x.clamp(lo.x, lo.x.max(hi.x)), p.y.clamp(lo.y, lo.y.max(hi.y)), p.z.clamp(lo.z, lo.z.max(hi.z)));
        let mut pred: Vec<V3> = (0..n)
            .map(|i| {
                self.vel[i].y -= GRAVITY * dt;
                clamp(self.pos[i] + self.vel[i] * dt)
            })
            .collect();
        let h = self.h;
        let (h2, poly, spiky) = (h * h, 315.0 / (64.0 * std::f32::consts::PI * h.powi(9)), -45.0 / (std::f32::consts::PI * h.powi(6)));

        // Neighbour lists, built once per step from a flat grid (counting sort).
        let gx = (((tank.hi.x - tank.lo.x) / h) as usize + 2).max(2);
        let gy = (((tank.hi.y - tank.lo.y) / h) as usize + 2).max(2);
        let gz = (((tank.hi.z - tank.lo.z) / h) as usize + 2).max(2);
        let cell = |p: V3| {
            let c = |v: f32, o: f32, m: usize| (((v - o) / h).max(0.0) as usize).min(m - 1);
            (c(p.x, tank.lo.x, gx), c(p.y, tank.lo.y, gy), c(p.z, tank.lo.z, gz))
        };
        let mut start = vec![0u32; gx * gy * gz + 1];
        let ids: Vec<usize> = pred.iter().map(|p| { let c = cell(*p); (c.2 * gy + c.1) * gx + c.0 }).collect();
        for &id in &ids {
            start[id + 1] += 1;
        }
        for k in 0..start.len() - 1 {
            start[k + 1] += start[k];
        }
        let mut fill = start.clone();
        let mut sorted = vec![0u32; n];
        for (i, &id) in ids.iter().enumerate() {
            sorted[fill[id] as usize] = i as u32;
            fill[id] += 1;
        }
        let reach = h2 * 1.3;
        let mut offs = Vec::with_capacity(n + 1);
        let mut nbr: Vec<u32> = Vec::with_capacity(n * 30);
        offs.push(0u32);
        for i in 0..n {
            let c = cell(pred[i]);
            for z in c.2.saturating_sub(1)..=(c.2 + 1).min(gz - 1) {
                for y in c.1.saturating_sub(1)..=(c.1 + 1).min(gy - 1) {
                    let row = (z * gy + y) * gx;
                    let (x0, x1) = (c.0.saturating_sub(1), (c.0 + 1).min(gx - 1));
                    for k in start[row + x0] as usize..start[row + x1 + 1] as usize {
                        let j = sorted[k] as usize;
                        if j != i && nbr.len() - (offs[i] as usize) < 40 {
                            let d = pred[i] - pred[j];
                            if d.dot(d) < reach {
                                nbr.push(j as u32);
                            }
                        }
                    }
                }
            }
            offs.push(nbr.len() as u32);
        }

        let mut lambda = vec![0.0_f32; n];
        let mut delta = vec![V3::default(); n];
        let dq = 0.2 * h;
        let wq = poly * (h2 - dq * dq).powi(3);
        for _ in 0..2 {
            for i in 0..n {
                let (mut rho, mut grad_i, mut sum) = (poly * h2.powi(3), V3::default(), 0.0_f32);
                for &j in &nbr[offs[i] as usize..offs[i + 1] as usize] {
                    let d = pred[i] - pred[j as usize];
                    let r2 = d.dot(d);
                    if r2 < h2 {
                        rho += poly * (h2 - r2).powi(3);
                        let len = r2.sqrt().max(1e-6);
                        let g = d * (spiky * (h - len).powi(2) / len / self.rest);
                        grad_i = grad_i + g;
                        sum += g.dot(g);
                    }
                }
                let c = rho / self.rest - 1.0;
                lambda[i] = if c > 0.0 { -c / (sum + grad_i.dot(grad_i) + 100.0) } else { 0.0 };
            }
            for i in 0..n {
                let mut d = V3::default();
                for &j in &nbr[offs[i] as usize..offs[i + 1] as usize] {
                    let j = j as usize;
                    let diff = pred[i] - pred[j];
                    let r2 = diff.dot(diff);
                    if r2 < h2 && r2 > 1e-10 {
                        let len = r2.sqrt();
                        let w = poly * (h2 - r2).powi(3);
                        let tension = -0.1 * (w / wq).powi(4);
                        d = d + diff * ((lambda[i] + lambda[j] + tension) * spiky * (h - len).powi(2) / len / self.rest);
                    }
                }
                delta[i] = d;
            }
            for i in 0..n {
                pred[i] = clamp(pred[i] + delta[i]);
            }
        }
        for i in 0..n {
            // Slight damping keeps the surface calm.
            self.vel[i] = (pred[i] - self.pos[i]) * (0.998 / dt);
            self.pos[i] = pred[i];
        }
        // Viscosity: neighbours drift towards each other's velocity.
        let old = self.vel.clone();
        for i in 0..n {
            let mut add = V3::default();
            for &j in &nbr[offs[i] as usize..offs[i + 1] as usize] {
                let j = j as usize;
                let d = self.pos[i] - self.pos[j];
                let r2 = d.dot(d);
                if r2 < h2 {
                    add = add + (old[j] - old[i]) * (poly * (h2 - r2).powi(3) / self.rest * 0.02);
                }
            }
            self.vel[i] = old[i] + add;
        }
    }
}
