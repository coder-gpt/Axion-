//! Projects and the objects inside them.

use crate::math::{v3, M3, V3};
use crate::mesh::{Mesh, Shape};
use serde::{Deserialize, Serialize};

/// One animation keyframe: where the object is at time `t` (seconds).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Key {
    pub t: f32,
    pub pos: V3,
    pub rot: V3,
    pub size: V3,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Object {
    pub name: String,
    pub shape: Shape,
    pub pos: V3,
    /// Degrees.
    pub rot: V3,
    /// Studs.
    pub size: V3,
    pub color: [u8; 3],
    /// Present once the object has been sculpted.
    pub sculpted: Option<Mesh>,
    /// Animation keyframes, sorted by time. Empty when the object isn't animated.
    #[serde(default)]
    pub keys: Vec<Key>,
}

const KEY_GAP: f32 = 0.02;

impl Object {
    pub fn new(shape: Shape, name: String) -> Self {
        Object {
            name,
            shape,
            pos: v3(0.0, 2.0, 0.0),
            rot: V3::default(),
            size: v3(4.0, 4.0, 4.0),
            color: [163, 162, 165],
            sculpted: None,
            keys: Vec::new(),
        }
    }

    /// Position, rotation and size at time `t`, or None if there are no keyframes.
    /// Rotation is blended per angle, so a turn from 0 to 360 spins all the way round.
    pub fn pose_at(&self, t: f32) -> Option<(V3, V3, V3)> {
        let first = self.keys.first()?;
        let last = self.keys.last()?;
        if t <= first.t {
            return Some((first.pos, first.rot, first.size));
        }
        if t >= last.t {
            return Some((last.pos, last.rot, last.size));
        }
        let i = self.keys.iter().position(|k| k.t >= t)?;
        let (a, b) = (self.keys[i - 1], self.keys[i]);
        let k = (t - a.t) / (b.t - a.t);
        let mix = |p: V3, q: V3| p + (q - p) * k;
        Some((mix(a.pos, b.pos), mix(a.rot, b.rot), mix(a.size, b.size)))
    }

    /// Moves the object to where its animation has it at time `t`.
    pub fn follow(&mut self, t: f32) {
        if let Some((pos, rot, size)) = self.pose_at(t) {
            self.pos = pos;
            self.rot = rot;
            self.size = size;
        }
    }

    /// Records the current transform as a keyframe at `t`, replacing one already there.
    pub fn set_key(&mut self, t: f32) {
        let key = Key { t, pos: self.pos, rot: self.rot, size: self.size };
        match self.keys.iter().position(|k| (k.t - t).abs() < KEY_GAP) {
            Some(i) => self.keys[i] = Key { t: self.keys[i].t, ..key },
            None => {
                self.keys.push(key);
                self.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
            }
        }
    }

    /// Like `set_key`, for an edit made at `t`. An object with no animation yet also gets
    /// a keyframe at time 0 holding `before`, so it starts where it was.
    pub fn auto_key(&mut self, t: f32, before: &Object) {
        if self.keys.is_empty() && t >= KEY_GAP {
            let (pos, rot, size) = (self.pos, self.rot, self.size);
            (self.pos, self.rot, self.size) = (before.pos, before.rot, before.size);
            self.set_key(0.0);
            (self.pos, self.rot, self.size) = (pos, rot, size);
        }
        self.set_key(t);
    }

    /// Removes the keyframe nearest to `t`, if one is within a tenth of a second.
    pub fn delete_key_near(&mut self, t: f32) -> bool {
        let nearest = self
            .keys
            .iter()
            .enumerate()
            .map(|(i, k)| (i, (k.t - t).abs()))
            .filter(|&(_, d)| d <= 0.1)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match nearest {
            Some((i, _)) => {
                self.keys.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn rotation(&self) -> M3 {
        M3::from_degrees(self.rot)
    }

    pub fn to_world(&self, local: V3) -> V3 {
        self.rotation().apply(local.times(self.size)) + self.pos
    }

    pub fn to_local(&self, world: V3) -> V3 {
        self.rotation().unapply(world - self.pos).over(self.size)
    }

    /// Mesh in world space. `base` is the unit mesh used while unsculpted.
    pub fn world_mesh(&self, base: &Mesh) -> Mesh {
        let m = self.sculpted.as_ref().unwrap_or(base);
        let r = self.rotation();
        Mesh {
            verts: m
                .verts
                .iter()
                .map(|v| r.apply(v.times(self.size)) + self.pos)
                .collect(),
            tris: m.tris.clone(),
        }
    }
}

/// Unit meshes, built once.
pub struct Library([Mesh; 4]);

impl Library {
    pub fn new() -> Self {
        Library(Shape::ALL.map(Shape::mesh))
    }
    pub fn get(&self, s: Shape) -> &Mesh {
        &self.0[s as usize]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub objects: Vec<Object>,
    /// Animation length in seconds.
    #[serde(default = "default_length")]
    pub length: f32,
    #[serde(default = "default_loop")]
    pub looping: bool,
}

fn default_length() -> f32 {
    2.0
}

fn default_loop() -> bool {
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Template {
    Empty,
    Block,
    Baseplate,
    Sculpt,
}

impl Project {
    pub fn new(name: String, template: Template) -> Self {
        let mut p = Project { name, objects: Vec::new(), length: default_length(), looping: true };
        match template {
            Template::Empty => {}
            Template::Block => p.add(Shape::Block),
            Template::Sculpt => {
                p.add(Shape::Ball);
                p.objects[0].pos = v3(0.0, 3.0, 0.0);
                p.objects[0].size = v3(6.0, 6.0, 6.0);
            }
            Template::Baseplate => {
                let mut base = Object::new(Shape::Block, "Baseplate".into());
                base.pos = v3(0.0, -0.5, 0.0);
                base.size = v3(32.0, 1.0, 32.0);
                base.color = [91, 93, 105];
                p.objects.push(base);
            }
        }
        p
    }

    pub fn unique_name(&self, stem: &str) -> String {
        (1..)
            .map(|i| format!("{stem} {i}"))
            .find(|n| self.objects.iter().all(|o| &o.name != n))
            .unwrap()
    }

    pub fn add(&mut self, shape: Shape) {
        let name = self.unique_name(shape.name());
        let mut o = Object::new(shape, name);
        // Step sideways until the new shape isn't hidden inside another.
        while self.objects.iter().any(|other| (other.pos - o.pos).len() < 1.0) {
            o.pos.x += 5.0;
        }
        self.objects.push(o);
    }
}

/// Turns a user-typed name into a safe file name.
pub fn file_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || "-_ .".contains(c) { c } else { '_' })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() {
        "project".into()
    } else {
        s
    }
}
