//! Projects and the objects inside them.

use crate::math::{v3, M3, V3};
use crate::mesh::{Mesh, Primitive, Shape};
use crate::modifiers::Modifier;
use crate::texture::Texture;
use serde::{Deserialize, Serialize};

/// One animation keyframe: where the object is at time `t` (seconds).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Key {
    pub t: f32,
    pub pos: V3,
    pub rot: V3,
    pub size: V3,
    /// How the motion eases from this key to the next.
    #[serde(default)]
    pub ease: Ease,
    /// Handles of the Bezier ease: x1, y1, x2, y2 as in a CSS cubic-bezier.
    #[serde(default = "default_bezier")]
    pub bez: [f32; 4],
}

pub fn default_bezier() -> [f32; 4] {
    [0.42, 0.0, 0.58, 1.0]
}

/// Position, rotation and size at `t` from a list of keys, holding the ends.
pub fn pose_of(keys: &[Key], t: f32) -> Option<(V3, V3, V3)> {
    let first = keys.first()?;
    let last = keys.last()?;
    if t <= first.t {
        return Some((first.pos, first.rot, first.size));
    }
    if t >= last.t {
        return Some((last.pos, last.rot, last.size));
    }
    let i = keys.iter().position(|k| k.t >= t)?;
    let (a, b) = (keys[i - 1], keys[i]);
    let k = a.ease.apply((t - a.t) / (b.t - a.t), a.bez);
    let mix = |p: V3, q: V3| p + (q - p) * k;
    Some((mix(a.pos, b.pos), mix(a.rot, b.rot), mix(a.size, b.size)))
}

/// An extra animation added on top of the base one. Its keys are offsets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub on: bool,
    pub weight: f32,
    pub keys: Vec<Key>,
}

/// The shape of the move between two keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ease {
    #[default]
    Linear,
    /// Slow at both ends.
    Smooth,
    SlowIn,
    SlowOut,
    /// Stays put until the next key, then jumps.
    Hold,
    /// A curve shaped by two handles, which the graph editor lets you drag.
    Bezier,
}

impl Ease {
    pub const ALL: [Ease; 6] = [Ease::Linear, Ease::Smooth, Ease::SlowIn, Ease::SlowOut, Ease::Hold, Ease::Bezier];

    pub fn name(self) -> &'static str {
        match self {
            Ease::Linear => "Linear",
            Ease::Smooth => "Smooth",
            Ease::SlowIn => "Slow in",
            Ease::SlowOut => "Slow out",
            Ease::Hold => "Hold",
            Ease::Bezier => "Bezier",
        }
    }

    /// Maps progress 0..1 along the move to how far the value has gone.
    pub fn apply(self, k: f32, bez: [f32; 4]) -> f32 {
        match self {
            Ease::Linear => k,
            Ease::Smooth => k * k * (3.0 - 2.0 * k),
            Ease::SlowIn => k * k,
            Ease::SlowOut => 1.0 - (1.0 - k) * (1.0 - k),
            Ease::Hold => 0.0,
            Ease::Bezier => {
                let [x1, y1, x2, y2] = bez;
                let at = |s: f32, a: f32, b: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
                let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
                for _ in 0..24 {
                    let mid = (lo + hi) * 0.5;
                    if at(mid, x1, x2) < k {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                at((lo + hi) * 0.5, y1, y2)
            }
        }
    }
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
    /// Animation layers added on top of `keys`.
    #[serde(default)]
    pub layers: Vec<Layer>,
    /// Set on rig bones: where they hang from. Their keys hold the turn relative to the parent.
    #[serde(default)]
    pub bone: Option<crate::rig::Bone>,
    /// Anchored objects stay put; the others fall when simulating and in Roblox.
    #[serde(default = "yes")]
    pub anchored: bool,
    #[serde(default = "yes")]
    pub collide: bool,
    #[serde(default)]
    pub material: Material,
    /// 0 is solid, 1 is invisible.
    #[serde(default)]
    pub transparency: f32,
    #[serde(default = "default_bounce")]
    pub bounce: f32,
    #[serde(default = "default_friction")]
    pub friction: f32,
    #[serde(default)]
    pub components: Vec<Component>,
    /// Non-destructive effects, applied in order.
    #[serde(default)]
    pub modifiers: Vec<Modifier>,
    /// Camera objects: vertical field of view in degrees.
    #[serde(default = "default_fov")]
    pub fov: f32,
    /// Name of one of the project's textures.
    #[serde(default)]
    pub texture: Option<String>,
    /// Texture repeats per 4 studs.
    #[serde(default = "default_tex_scale")]
    pub tex_scale: f32,
    /// Node shader that made the object's texture.
    #[serde(default)]
    pub shader: Option<crate::shader::Graph>,
    /// Procedural geometry nodes, run before the modifiers.
    #[serde(default)]
    pub geo: Option<crate::geonodes::Graph>,
    /// Grease Pencil drawing; present on pencil objects.
    #[serde(default)]
    pub pencil: Option<crate::pencil::Pencil>,
}

fn default_tex_scale() -> f32 {
    1.0
}

fn default_fov() -> f32 {
    50.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Material {
    #[default]
    Plastic,
    SmoothPlastic,
    Neon,
    Wood,
    Concrete,
    Brick,
    Metal,
    Grass,
    Ice,
    Glass,
}

impl Material {
    pub const ALL: [Material; 10] = [
        Material::Plastic,
        Material::SmoothPlastic,
        Material::Neon,
        Material::Wood,
        Material::Concrete,
        Material::Brick,
        Material::Metal,
        Material::Grass,
        Material::Ice,
        Material::Glass,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Material::Plastic => "Plastic",
            Material::SmoothPlastic => "Smooth plastic",
            Material::Neon => "Neon",
            Material::Wood => "Wood",
            Material::Concrete => "Concrete",
            Material::Brick => "Brick",
            Material::Metal => "Metal",
            Material::Grass => "Grass",
            Material::Ice => "Ice",
            Material::Glass => "Glass",
        }
    }

    /// Roblox's Enum.Material value.
    pub fn token(self) -> u32 {
        match self {
            Material::Plastic => 256,
            Material::SmoothPlastic => 272,
            Material::Neon => 288,
            Material::Wood => 512,
            Material::Concrete => 816,
            Material::Brick => 848,
            Material::Metal => 1088,
            Material::Grass => 1280,
            Material::Ice => 1536,
            Material::Glass => 1568,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    Fire,
    Smoke,
    Sparkles,
    Particles,
    Magic,
    Rain,
    Snow,
}

impl Effect {
    pub const ALL: [Effect; 7] = [Effect::Fire, Effect::Smoke, Effect::Sparkles, Effect::Particles, Effect::Magic, Effect::Rain, Effect::Snow];

    pub fn name(self) -> &'static str {
        match self {
            Effect::Fire => "Fire",
            Effect::Smoke => "Smoke",
            Effect::Sparkles => "Sparkles",
            Effect::Particles => "Particles",
            Effect::Magic => "Magic",
            Effect::Rain => "Rain",
            Effect::Snow => "Snow",
        }
    }
}

/// Extra behaviour attached to an object. All of these become children of the Roblox part.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Component {
    Light { spot: bool, color: [u8; 3], brightness: f32, range: f32 },
    Sound { id: String, volume: f32, looped: bool },
    Effect(Effect),
    /// Particle water sloshing inside this object's box.
    Water { quality: crate::fluid::Quality, fill: f32 },
    Script { name: String, source: String },
}

impl Component {
    pub fn light() -> Self {
        Component::Light { spot: false, color: [255, 220, 150], brightness: 2.0, range: 16.0 }
    }

    pub fn water() -> Self {
        Component::Water { quality: crate::fluid::Quality::Medium, fill: 0.5 }
    }

    pub fn sound() -> Self {
        Component::Sound { id: String::new(), volume: 0.5, looped: true }
    }

    pub fn script() -> Self {
        Component::Script { name: "Script".into(), source: "print(\"Hello from Axion\")\n".into() }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Component::Light { spot: false, .. } => "Point light",
            Component::Light { .. } => "Spot light",
            Component::Sound { .. } => "Sound",
            Component::Effect(e) => e.name(),
            Component::Water { .. } => "Water",
            Component::Script { .. } => "Script",
        }
    }
}

fn yes() -> bool {
    true
}

fn default_bounce() -> f32 {
    0.3
}

fn default_friction() -> f32 {
    0.5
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
            layers: Vec::new(),
            bone: None,
            anchored: true,
            collide: true,
            material: Material::Plastic,
            transparency: 0.0,
            bounce: default_bounce(),
            friction: default_friction(),
            components: Vec::new(),
            modifiers: Vec::new(),
            fov: default_fov(),
            texture: None,
            tex_scale: 1.0,
            shader: None,
            geo: None,
            pencil: None,
        }
    }

    /// Position, rotation and size at time `t`: the base animation plus every layer on top.
    /// None if the base has no keyframes.
    /// Rotation is blended per angle, so a turn from 0 to 360 spins all the way round.
    pub fn pose_at(&self, t: f32) -> Option<(V3, V3, V3)> {
        let (pos, rot, size) = pose_of(&self.keys, t)?;
        let (p, r, s) = self.layer_offset(t);
        Some((pos + p, rot + r, size + s))
    }

    /// What the layers add to the base animation at time `t`.
    pub fn layer_offset(&self, t: f32) -> (V3, V3, V3) {
        let mut sum = (V3::default(), V3::default(), V3::default());
        for l in self.layers.iter().filter(|l| l.on) {
            if let Some((p, r, s)) = pose_of(&l.keys, t) {
                sum = (sum.0 + p * l.weight, sum.1 + r * l.weight, sum.2 + s * l.weight);
            }
        }
        sum
    }

    /// The keys of the base animation (layer 0) or of a layer (1 and up).
    pub fn keys_ref(&self, layer: usize) -> &Vec<Key> {
        if layer == 0 || layer > self.layers.len() { &self.keys } else { &self.layers[layer - 1].keys }
    }

    pub fn keys_mut(&mut self, layer: usize) -> &mut Vec<Key> {
        if layer == 0 || layer > self.layers.len() { &mut self.keys } else { &mut self.layers[layer - 1].keys }
    }

    /// Moves the object to where its animation has it at time `t`.
    pub fn follow(&mut self, t: f32) {
        if let Some((pos, rot, size)) = self.pose_at(t) {
            self.size = size;
            if let Some(b) = self.bone.as_mut() {
                // A bone's place comes from its parent; only its turn is animated.
                b.local = rot;
            } else {
                self.pos = pos;
                self.rot = rot;
            }
        }
    }

    /// Records the current transform as a keyframe at `t`, replacing one already there.
    pub fn set_key(&mut self, t: f32) {
        // Layers add on top, so the base key holds what is left once they are taken off.
        let (lp, lr, ls) = self.layer_offset(t);
        let turn = self.bone.as_ref().map_or(self.rot, |b| b.local);
        let key = Key { t, pos: self.pos - lp, rot: turn - lr, size: self.size - ls, ease: Ease::default(), bez: default_bezier() };
        match self.keys.iter().position(|k| (k.t - t).abs() < KEY_GAP) {
            Some(i) => self.keys[i] = Key { t: self.keys[i].t, ease: self.keys[i].ease, bez: self.keys[i].bez, ..key },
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
            let (pos, rot, size, bone) = (self.pos, self.rot, self.size, self.bone.clone());
            (self.pos, self.rot, self.size) = (before.pos, before.rot, before.size);
            if let (Some(b), Some(old)) = (self.bone.as_mut(), before.bone.as_ref()) {
                b.local = old.local;
            }
            self.set_key(0.0);
            (self.pos, self.rot, self.size, self.bone) = (pos, rot, size, bone);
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

    /// Position, rotation, size and field of view, for comparing before and after an edit.
    pub fn clone_transform(&self) -> Object {
        let mut o = Object::new(self.shape, String::new());
        (o.pos, o.rot, o.size, o.fov) = (self.pos, self.rot, self.size, self.fov);
        o.keys = self.keys.clone();
        o.bone = self.bone.clone();
        o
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
        self.world_mesh_with(base, true)
    }

    /// `modifiers: false` gives the underlying mesh, which is what Edit mode works on.
    pub fn world_mesh_with(&self, base: &Mesh, modifiers: bool) -> Mesh {
        let (shown, procedural);
        let mut m = self.sculpted.as_ref().unwrap_or(base);
        if modifiers && self.geo.as_ref().is_some_and(|g| g.active()) {
            procedural = self.geo.as_ref().unwrap().eval(m);
            m = &procedural;
        }
        if modifiers && self.modifiers.iter().any(|k| k.on) {
            shown = crate::modifiers::evaluate(m, &self.modifiers);
            m = &shown;
        }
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
pub struct Library([Mesh; 6], [Mesh; 6]);

impl Library {
    pub fn new() -> Self {
        Library(Shape::EVERY.map(Shape::mesh), Shape::EVERY.map(Shape::light_mesh))
    }
    pub fn get(&self, s: Shape) -> &Mesh {
        &self.0[s as usize]
    }

    /// What to draw for an object that hasn't been sculpted: the full mesh only when a
    /// modifier needs the extra triangles.
    pub fn shown(&self, o: &Object) -> &Mesh {
        if o.modifiers.iter().any(|k| k.on) || o.geo.as_ref().is_some_and(|g| g.active()) {
            &self.0[o.shape as usize]
        } else {
            &self.1[o.shape as usize]
        }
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
    #[serde(default)]
    pub textures: Vec<Texture>,
    /// Filmmaker: frames per second of the finished film.
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Filmmaker: which camera shows which part of the film.
    #[serde(default)]
    pub shots: Vec<Shot>,
    /// Filmmaker: sound effects placed on the timeline.
    #[serde(default)]
    pub sounds: Vec<crate::sound::SoundClip>,
}

/// A stretch of the film seen through one camera.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub name: String,
    /// Name of the camera object.
    pub camera: String,
    pub start: f32,
    pub end: f32,
}

fn default_fps() -> u32 {
    24
}

impl Project {
    /// The shot playing at time `t`. Times past the last shot stay on it.
    pub fn shot_at(&self, t: f32) -> Option<&Shot> {
        self.shots.iter().find(|s| t >= s.start && t < s.end).or_else(|| self.shots.iter().rev().find(|s| t >= s.start))
    }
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
        let mut p = Project { name, objects: Vec::new(), length: default_length(), looping: true, textures: Vec::new(), fps: default_fps(), shots: Vec::new(), sounds: Vec::new() };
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

    /// Adds a mesh primitive (Plane, Cube, Torus ...) as an editable object.
    pub fn add_primitive(&mut self, p: Primitive) {
        let name = self.unique_name(p.name());
        let mut o = Object::new(Shape::Mesh, name);
        o.size = v3(3.0, 3.0, 3.0);
        o.sculpted = Some(p.mesh());
        o.rot = V3::default();
        while self.objects.iter().any(|other| (other.pos - o.pos).len() < 1.0) {
            o.pos.x += 5.0;
        }
        self.objects.push(o);
    }

    /// A Grease Pencil object: an invisible marker that holds hand-drawn strokes.
    pub fn add_pencil(&mut self) {
        let name = self.unique_name("Grease Pencil");
        let mut o = Object::new(Shape::Block, name);
        o.size = v3(0.4, 0.4, 0.4);
        o.transparency = 1.0;
        o.collide = false;
        o.pencil = Some(crate::pencil::Pencil::default());
        while self.objects.iter().any(|other| (other.pos - o.pos).len() < 1.0) {
            o.pos.x += 5.0;
        }
        self.objects.push(o);
    }

    pub fn add(&mut self, shape: Shape) {
        let name = self.unique_name(shape.name());
        let mut o = Object::new(shape, name);
        if shape == Shape::Camera {
            o.size = v3(1.5, 1.5, 1.5);
            o.color = [60, 60, 66];
        }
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
