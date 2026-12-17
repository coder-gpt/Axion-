//! A small physics preview: objects with Anchored turned off fall and collide.
//! Everything is treated as a box (rotated boxes by their bounding box), which is plenty
//! for dropping things onto a baseplate and seeing how they stack and bounce.

use crate::math::{v3, V3};
use crate::fluid::{Fluid, Tank};
use crate::scene::{Component, Object};

/// Roblox gravity in studs per second squared.
const GRAVITY: f32 = 196.2;
const SUBSTEPS: usize = 4;

pub struct Sim {
    saved: Vec<Object>,
    vel: Vec<V3>,
    /// Water in each tank object: (object index, fluid).
    water: Vec<(usize, Fluid)>,
}

/// A box that other things can land on.
struct Solid {
    pos: V3,
    half: V3,
    bounce: f32,
    friction: f32,
}

/// A tank's box and the height its water reaches.
struct WaterBox {
    index: usize,
    lo: V3,
    hi: V3,
    level: f32,
}

fn is_tank(o: &Object) -> bool {
    o.components.iter().any(|c| matches!(c, Component::Water { .. }))
}

fn tanks(objects: &[Object]) -> Vec<WaterBox> {
    let mut out = Vec::new();
    for (index, o) in objects.iter().enumerate() {
        if let Some(Component::Water { fill, .. }) = o.components.iter().find(|c| matches!(c, Component::Water { .. })) {
            let t = Tank::of(o.pos, o.size);
            out.push(WaterBox { index, lo: t.lo, hi: t.hi, level: t.lo.y + (t.hi.y - t.lo.y) * fill });
        }
    }
    out
}

/// Roblox's own densities: a part floats when it is lighter than water (1.0).
fn density(m: crate::scene::Material) -> f32 {
    use crate::scene::Material::*;
    match m {
        Plastic | SmoothPlastic | Neon => 0.7,
        Wood => 0.35,
        Grass => 0.9,
        Ice => 0.92,
        Brick => 1.92,
        Concrete | Glass => 2.4,
        Metal => 7.85,
    }
}

/// How much of a box (centre, half sizes) is under the water, from 0 to 1.
fn submerged(pos: V3, half: V3, t: &WaterBox) -> f32 {
    let part = |c: f32, h: f32, lo: f32, hi: f32| ((c + h).min(hi) - (c - h).max(lo)).max(0.0) / (2.0 * h).max(1e-4);
    part(pos.x, half.x, t.lo.x, t.hi.x) * part(pos.y, half.y, t.lo.y, t.level) * part(pos.z, half.z, t.lo.z, t.hi.z)
}

fn half_extents(o: &Object) -> V3 {
    let rows = o.rotation().0;
    let half = o.size * 0.5;
    let h = |r: V3| r.x.abs() * half.x + r.y.abs() * half.y + r.z.abs() * half.z;
    v3(h(rows[0]), h(rows[1]), h(rows[2]))
}

impl Sim {
    pub fn start(objects: &[Object]) -> Sim {
        let mut water = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            if let Some(Component::Water { quality, fill }) = o.components.iter().find(|c| matches!(c, Component::Water { .. })) {
                let mut fluid = Fluid::new(Tank::of(o.pos, o.size), *fill, *quality);
                fluid.kick(v3(12.0, 0.0, 0.0));
                water.push((i, fluid));
            }
        }
        Sim { saved: objects.to_vec(), vel: vec![V3::default(); objects.len()], water }
    }

    /// The objects as they were when the simulation began.
    pub fn saved(&self) -> &[Object] {
        &self.saved
    }

    pub fn water(&self) -> &[(usize, Fluid)] {
        &self.water
    }

    pub fn step(&mut self, objects: &mut [Object], dt: f32) {
        self.step_objects(objects, dt);
        for (i, fluid) in &mut self.water {
            let Some(o) = objects.get(*i) else { continue };
            let tank = Tank::of(o.pos, o.size);
            fluid.step(tank, dt);
            // Everything else in the scene displaces the water, and splashes it if it is moving.
            for (k, other) in objects.iter().enumerate() {
                if k == *i || is_tank(other) {
                    continue;
                }
                let half = half_extents(other);
                let speed = self.vel.get(k).copied().unwrap_or_default();
                fluid.push_out(tank, other.pos - half, other.pos + half, speed);
            }
        }
    }

    fn step_objects(&mut self, objects: &mut [Object], dt: f32) {
        self.vel.resize(objects.len(), V3::default());
        let h = dt.min(0.05) / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            let tanks = tanks(objects);
            for (i, (o, v)) in objects.iter_mut().zip(&mut self.vel).enumerate() {
                if !o.anchored {
                    v.y -= GRAVITY * h;
                    // Water floats things that are lighter than it and slows everything down.
                    if !tanks.is_empty() && !is_tank(o) {
                        let density = density(o.material);
                        let half = half_extents(o);
                        for t in tanks.iter().filter(|t| t.index != i) {
                            let frac = submerged(o.pos, half, t);
                            if frac > 0.0 {
                                v.y += GRAVITY * frac / density * h;
                                let drag = (1.0 - 3.0 * frac * h).clamp(0.0, 1.0);
                                *v = *v * drag;
                            }
                        }
                    }
                    o.pos = o.pos + *v * h;
                }
            }
            for i in 0..objects.len() {
                if objects[i].anchored || !objects[i].collide {
                    continue;
                }
                for j in 0..objects.len() {
                    if i != j && objects[j].collide && !is_tank(&objects[j]) {
                        self.resolve(objects, i, j, h);
                    }
                }
                // A tank has no solid walls, but things that fall in come to rest on its floor.
                if !is_tank(&objects[i]) {
                    for t in &tanks {
                        if t.index != i {
                            let floor = Solid {
                                pos: v3((t.lo.x + t.hi.x) * 0.5, t.lo.y - 0.25, (t.lo.z + t.hi.z) * 0.5),
                                half: v3((t.hi.x - t.lo.x) * 0.5, 0.25, (t.hi.z - t.lo.z) * 0.5),
                                bounce: 0.0,
                                friction: 0.6,
                            };
                            self.resolve_solid(objects, i, &floor, None, h);
                        }
                    }
                }
            }
        }
    }

    /// Pushes object `i` out of object `j` along the way that takes the least movement.
    fn resolve(&mut self, objects: &mut [Object], i: usize, j: usize, h: f32) {
        let o = &objects[j];
        let solid = Solid { pos: o.pos, half: half_extents(o), bounce: o.bounce, friction: o.friction };
        self.resolve_solid(objects, i, &solid, Some(j), h);
    }

    fn resolve_solid(&mut self, objects: &mut [Object], i: usize, other: &Solid, j: Option<usize>, h: f32) {
        let (a, b) = (half_extents(&objects[i]), other.half);
        let d = objects[i].pos - other.pos;
        let overlap = [a.x + b.x - d.x.abs(), a.y + b.y - d.y.abs(), a.z + b.z - d.z.abs()];
        if overlap.iter().any(|&o| o <= 0.0) {
            return;
        }
        let axis = (0..3).min_by(|&p, &q| overlap[p].total_cmp(&overlap[q])).unwrap_or(1);
        let sign = |n: f32| if n < 0.0 { -1.0 } else { 1.0 };
        let (mut push, mut vel) = (V3::default(), self.vel[i]);
        let (n, speed) = match axis {
            0 => (sign(d.x), &mut vel.x),
            1 => (sign(d.y), &mut vel.y),
            _ => (sign(d.z), &mut vel.z),
        };
        let amount = overlap[axis] * n;
        match axis {
            0 => push.x = amount,
            1 => push.y = amount,
            _ => push.z = amount,
        }
        // Only the part of the speed that drives into the other object is bounced.
        if *speed * n < 0.0 {
            let bounce = objects[i].bounce.max(other.bounce).clamp(0.0, 1.0);
            let hit = -*speed * bounce;
            *speed = if hit < 4.0 { 0.0 } else { hit * n };
        }
        // Rubbing along the surface slows the object down.
        let grip = (objects[i].friction * other.friction.max(0.05)).sqrt().clamp(0.0, 1.0);
        let slow = (1.0 - grip * 30.0 * h).clamp(0.0, 1.0);
        if axis != 0 {
            vel.x *= slow;
        }
        if axis != 2 {
            vel.z *= slow;
        }
        if axis == 1 && n > 0.0 {
            // Standing on something: no sliding below a crawl.
            if vel.x.abs() < 0.05 {
                vel.x = 0.0;
            }
            if vel.z.abs() < 0.05 {
                vel.z = 0.0;
            }
        }
        self.vel[i] = vel;
        match j {
            Some(j) if !objects[j].anchored => {
                objects[i].pos = objects[i].pos + push * 0.5;
                objects[j].pos = objects[j].pos - push * 0.5;
            }
            _ => objects[i].pos = objects[i].pos + push,
        }
    }
}
