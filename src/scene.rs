//! Projects and the objects inside them.

use crate::math::{v3, M3, V3};
use crate::mesh::{Mesh, Shape};
use serde::{Deserialize, Serialize};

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
}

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
        let mut p = Project { name, objects: Vec::new() };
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
