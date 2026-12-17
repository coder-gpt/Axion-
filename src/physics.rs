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
            if let Some(o) = objects.get(*i) {
                fluid.step(Tank::of(o.pos, o.size), dt);
            }
        }
    }

    fn step_objects(&mut self, objects: &mut [Object], dt: f32) {
        self.vel.resize(objects.len(), V3::default());
        let h = dt.min(0.05) / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            for (o, v) in objects.iter_mut().zip(&mut self.vel) {
                if !o.anchored {
                    v.y -= GRAVITY * h;
                    o.pos = o.pos + *v * h;
                }
            }
            for i in 0..objects.len() {
                if objects[i].anchored || !objects[i].collide {
                    continue;
                }
                for j in 0..objects.len() {
                    if i != j && objects[j].collide {
                        self.resolve(objects, i, j, h);
                    }
                }
            }
        }
    }

    /// Pushes object `i` out of object `j` along the way that takes the least movement.
    fn resolve(&mut self, objects: &mut [Object], i: usize, j: usize, h: f32) {
        let (a, b) = (half_extents(&objects[i]), half_extents(&objects[j]));
        let d = objects[i].pos - objects[j].pos;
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
            let bounce = objects[i].bounce.max(objects[j].bounce).clamp(0.0, 1.0);
            let hit = -*speed * bounce;
            *speed = if hit < 4.0 { 0.0 } else { hit * n };
        }
        // Rubbing along the surface slows the object down.
        let grip = (objects[i].friction * objects[j].friction.max(0.05)).sqrt().clamp(0.0, 1.0);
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
        if objects[j].anchored {
            objects[i].pos = objects[i].pos + push;
        } else {
            objects[i].pos = objects[i].pos + push * 0.5;
            objects[j].pos = objects[j].pos - push * 0.5;
        }
    }
}
