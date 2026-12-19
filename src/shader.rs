//! Node shaders: a small graph of colour nodes that is baked into a texture for the object.
//! Nodes are evaluated in order and may only use nodes before them, so there are no loops.

use crate::scene::{Material, Object};
use crate::texture::{Pattern, Texture};
use serde::{Deserialize, Serialize};

/// Size of the baked texture.
pub const SIZE: u32 = 128;

/// Where a node gets a colour from.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Src {
    Node(usize),
    Color([u8; 3]),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Pattern { pattern: Pattern, a: [u8; 3], b: [u8; 3], cells: u32, seed: u32 },
    Mix { a: Src, b: Src, amount: f32 },
    Multiply { a: Src, b: Src },
    Add { a: Src, b: Src },
    Invert { a: Src },
    Brightness { a: Src, amount: f32 },
    Hue { a: Src, degrees: f32 },
}

impl Kind {
    pub const NAMES: [&'static str; 7] = ["Pattern", "Mix", "Multiply", "Add", "Invert", "Brightness", "Hue shift"];

    pub fn name(&self) -> &'static str {
        match self {
            Kind::Pattern { pattern, .. } => pattern.name(),
            Kind::Mix { .. } => "Mix",
            Kind::Multiply { .. } => "Multiply",
            Kind::Add { .. } => "Add",
            Kind::Invert { .. } => "Invert",
            Kind::Brightness { .. } => "Brightness",
            Kind::Hue { .. } => "Hue shift",
        }
    }

    /// A new node of the `n`th kind in `NAMES`, fed by the node before it when there is one.
    pub fn make(n: usize, previous: Option<usize>) -> Kind {
        let a = previous.map_or(Src::Color([200, 200, 200]), Src::Node);
        let b = Src::Color([80, 120, 220]);
        match n {
            0 => Kind::Pattern { pattern: Pattern::Checker, a: [235, 235, 235], b: [40, 40, 50], cells: 8, seed: 1 },
            1 => Kind::Mix { a, b, amount: 0.5 },
            2 => Kind::Multiply { a, b },
            3 => Kind::Add { a, b },
            4 => Kind::Invert { a },
            5 => Kind::Brightness { a, amount: 0.2 },
            _ => Kind::Hue { a, degrees: 90.0 },
        }
    }

    /// The colours this node reads.
    pub fn inputs(&mut self) -> Vec<&mut Src> {
        match self {
            Kind::Pattern { .. } => vec![],
            Kind::Mix { a, b, .. } | Kind::Multiply { a, b } | Kind::Add { a, b } => vec![a, b],
            Kind::Invert { a } | Kind::Brightness { a, .. } | Kind::Hue { a, .. } => vec![a],
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Output {
    pub color: Src,
    /// Makes the object glow, like the Neon material.
    pub glow: bool,
    /// 0 is solid, 1 is invisible.
    pub see_through: f32,
    /// How many times the pattern repeats per 4 studs.
    pub repeats: f32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Kind>,
    pub output: Output,
}

impl Default for Graph {
    fn default() -> Graph {
        Graph {
            nodes: vec![Kind::make(0, None)],
            output: Output { color: Src::Node(0), glow: false, see_through: 0.0, repeats: 1.0 },
        }
    }
}

type Rgb = [f32; 3];

fn rgb(c: [u8; 3]) -> Rgb {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}

fn hue_shift(c: Rgb, degrees: f32) -> Rgb {
    // Rotate around the grey axis.
    let (s, k) = (degrees.to_radians().sin(), degrees.to_radians().cos());
    let third = 1.0 / 3.0;
    let r = (third + (1.0 - third) * k) * c[0] + (third * (1.0 - k) - 0.577_350_3 * s) * c[1] + (third * (1.0 - k) + 0.577_350_3 * s) * c[2];
    let g = (third * (1.0 - k) + 0.577_350_3 * s) * c[0] + (third + (1.0 - third) * k) * c[1] + (third * (1.0 - k) - 0.577_350_3 * s) * c[2];
    let b = (third * (1.0 - k) - 0.577_350_3 * s) * c[0] + (third * (1.0 - k) + 0.577_350_3 * s) * c[1] + (third + (1.0 - third) * k) * c[2];
    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

impl Graph {
    pub fn add(&mut self, kind: usize) {
        let previous = self.nodes.len().checked_sub(1);
        self.nodes.push(Kind::make(kind, previous));
        // The newest node becomes the result, which is what people expect when adding one.
        self.output.color = Src::Node(self.nodes.len() - 1);
    }

    /// Removes a node. Nodes that used it fall back to a grey colour; later ones move up.
    pub fn remove(&mut self, k: usize) {
        if k >= self.nodes.len() {
            return;
        }
        self.nodes.remove(k);
        let fix = |s: &mut Src| {
            if let Src::Node(n) = *s {
                *s = match n.cmp(&k) {
                    std::cmp::Ordering::Equal => Src::Color([128, 128, 128]),
                    std::cmp::Ordering::Greater => Src::Node(n - 1),
                    std::cmp::Ordering::Less => Src::Node(n),
                };
            }
        };
        for node in &mut self.nodes {
            node.inputs().into_iter().for_each(fix);
        }
        fix(&mut self.output.color);
    }

    /// Paints the graph into a texture.
    pub fn bake(&self, name: &str) -> Texture {
        let n = (SIZE * SIZE) as usize;
        let mut results: Vec<Vec<Rgb>> = Vec::with_capacity(self.nodes.len());
        for (i, node) in self.nodes.iter().enumerate() {
            let get = |s: &Src, px: usize| match *s {
                Src::Color(c) => rgb(c),
                // A node that points forward or at nothing is grey, never a crash.
                Src::Node(k) if k < i => results[k][px],
                Src::Node(_) => [0.5; 3],
            };
            let mut out = vec![[0.0; 3]; n];
            if let Kind::Pattern { pattern, a, b, cells, seed } = node {
                let mut t = Texture::new(String::new(), SIZE, [0, 0, 0]);
                t.generate(*pattern, *a, *b, *cells, *seed);
                for (px, o) in out.iter_mut().enumerate() {
                    *o = rgb([t.rgba[px * 4], t.rgba[px * 4 + 1], t.rgba[px * 4 + 2]]);
                }
            } else {
                for (px, o) in out.iter_mut().enumerate() {
                    *o = match node {
                        Kind::Pattern { .. } => [0.0; 3],
                        Kind::Mix { a, b, amount } => {
                            let (x, y) = (get(a, px), get(b, px));
                            let t = amount.clamp(0.0, 1.0);
                            [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t]
                        }
                        Kind::Multiply { a, b } => {
                            let (x, y) = (get(a, px), get(b, px));
                            [x[0] * y[0], x[1] * y[1], x[2] * y[2]]
                        }
                        Kind::Add { a, b } => {
                            let (x, y) = (get(a, px), get(b, px));
                            [(x[0] + y[0]).min(1.0), (x[1] + y[1]).min(1.0), (x[2] + y[2]).min(1.0)]
                        }
                        Kind::Invert { a } => {
                            let x = get(a, px);
                            [1.0 - x[0], 1.0 - x[1], 1.0 - x[2]]
                        }
                        Kind::Brightness { a, amount } => {
                            let x = get(a, px);
                            [(x[0] + amount).clamp(0.0, 1.0), (x[1] + amount).clamp(0.0, 1.0), (x[2] + amount).clamp(0.0, 1.0)]
                        }
                        Kind::Hue { a, degrees } => hue_shift(get(a, px), *degrees),
                    };
                }
            }
            results.push(out);
        }
        let mut tex = Texture::new(name.to_string(), SIZE, [128, 128, 128]);
        for px in 0..n {
            let c = match self.output.color {
                Src::Color(c) => rgb(c),
                Src::Node(k) if k < results.len() => results[k][px],
                Src::Node(_) => [0.5; 3],
            };
            for ch in 0..3 {
                tex.rgba[px * 4 + ch] = (c[ch].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            tex.rgba[px * 4 + 3] = 255;
        }
        tex
    }

    /// Bakes the graph and puts the result on the object.
    pub fn apply(&self, o: &mut Object, textures: &mut Vec<Texture>) {
        let name = format!("Shader {}", o.name);
        let tex = self.bake(&name);
        match textures.iter_mut().find(|t| t.name == name) {
            Some(slot) => *slot = tex,
            None => textures.push(tex),
        }
        o.texture = Some(name);
        o.tex_scale = self.output.repeats;
        o.transparency = self.output.see_through;
        if self.output.glow {
            o.material = Material::Neon;
        } else if o.material == Material::Neon {
            o.material = Material::Plastic;
        }
    }
}
