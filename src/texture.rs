//! Textures: small square images that are painted by hand or generated, and wrapped onto
//! objects by projecting along the surface's dominant axis (no UV unwrapping needed).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub name: String,
    /// Width and height in pixels.
    pub size: u32,
    #[serde(serialize_with = "to_b64", deserialize_with = "from_b64")]
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Pattern {
    Checker,
    Stripes,
    Dots,
    Bricks,
    Wood,
    Marble,
    Noise,
    Gradient,
}

impl Pattern {
    pub const ALL: [Pattern; 8] = [Pattern::Checker, Pattern::Stripes, Pattern::Dots, Pattern::Bricks, Pattern::Wood, Pattern::Marble, Pattern::Noise, Pattern::Gradient];

    pub fn name(self) -> &'static str {
        match self {
            Pattern::Checker => "Checker",
            Pattern::Stripes => "Stripes",
            Pattern::Dots => "Dots",
            Pattern::Bricks => "Bricks",
            Pattern::Wood => "Wood",
            Pattern::Marble => "Marble",
            Pattern::Noise => "Noise",
            Pattern::Gradient => "Gradient",
        }
    }
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d) ^ (y as u32).wrapping_mul(0x1656_67b1) ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65_535.0
}

/// Smooth value noise that repeats every `period` cells, so textures tile.
fn noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |dx: i32, dy: i32| hash((xi + dx).rem_euclid(period), (yi + dy).rem_euclid(period), seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * s(fx);
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * s(fx);
    top + (bottom - top) * s(fy)
}

fn fbm(u: f32, v: f32, base: i32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm) = (0.0, 0.5, 0.0);
    for octave in 0..4 {
        sum += amp * noise(u, v, base << octave, seed + octave as u32);
        norm += amp;
        amp *= 0.5;
    }
    sum / norm
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8)
}

impl Texture {
    pub fn new(name: String, size: u32, color: [u8; 3]) -> Self {
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        for _ in 0..size * size {
            rgba.extend([color[0], color[1], color[2], 255]);
        }
        Texture { name, size, rgba }
    }

    /// Colour at (u, v), repeating outside 0..1.
    pub fn sample(&self, u: f32, v: f32) -> [u8; 3] {
        let n = self.size as i32;
        let x = ((u.rem_euclid(1.0) * n as f32) as i32).min(n - 1);
        let y = ((v.rem_euclid(1.0) * n as f32) as i32).min(n - 1);
        let i = ((y * n + x) * 4) as usize;
        match self.rgba.get(i..i + 3) {
            Some(p) => [p[0], p[1], p[2]],
            None => [255, 0, 255],
        }
    }

    /// A round brush dab at pixel (x, y).
    pub fn paint(&mut self, x: f32, y: f32, radius: f32, color: [u8; 3], softness: f32) {
        let n = self.size as i32;
        let r = radius.max(0.5);
        for py in (y - r).floor() as i32..=(y + r).ceil() as i32 {
            for px in (x - r).floor() as i32..=(x + r).ceil() as i32 {
                if px < 0 || py < 0 || px >= n || py >= n {
                    continue;
                }
                let d = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)).sqrt();
                if d > r {
                    continue;
                }
                let strength = if softness > 0.0 { (1.0 - d / r).powf(softness.max(0.1)).clamp(0.0, 1.0) } else { 1.0 };
                let i = ((py * n + px) * 4) as usize;
                let old = [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]];
                let new = mix(old, color, strength);
                self.rgba[i..i + 3].copy_from_slice(&new);
            }
        }
    }

    pub fn fill(&mut self, color: [u8; 3]) {
        for p in self.rgba.chunks_mut(4) {
            p[..3].copy_from_slice(&color);
        }
    }

    /// Fills the whole texture with a pattern. `cells` is how many repeats across.
    pub fn generate(&mut self, pattern: Pattern, a: [u8; 3], b: [u8; 3], cells: u32, seed: u32) {
        let cells = cells.clamp(1, 32) as i32;
        let n = self.size;
        for py in 0..n {
            for px in 0..n {
                let (u, v) = ((px as f32 + 0.5) / n as f32, (py as f32 + 0.5) / n as f32);
                let (cu, cv) = (u * cells as f32, v * cells as f32);
                let c = match pattern {
                    Pattern::Checker => if (cu.floor() as i32 + cv.floor() as i32) % 2 == 0 { a } else { b },
                    Pattern::Stripes => if (cu.floor() as i32) % 2 == 0 { a } else { b },
                    Pattern::Dots => {
                        let (fx, fy) = (cu.fract() - 0.5, cv.fract() - 0.5);
                        if fx * fx + fy * fy < 0.09 { b } else { a }
                    }
                    Pattern::Bricks => {
                        let row = cv.floor() as i32;
                        let shifted = cu * 0.5 + if row % 2 == 0 { 0.0 } else { 0.25 };
                        let brick = shifted.floor() as i32;
                        if cv.fract() < 0.1 || shifted.fract() < 0.05 {
                            a
                        } else {
                            let wobble = hash(brick, row, seed) * 0.35;
                            let tone = mix(b, [0, 0, 0], wobble);
                            let grain = fbm(u, v, 8, seed) * 0.25;
                            mix(tone, [255, 255, 255], grain * 0.3)
                        }
                    }
                    Pattern::Wood => {
                        let warp = fbm(u, v * 0.5, 2, seed) * 0.5;
                        let rings = ((u * cells as f32 + warp * 3.0) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                        let grain = fbm(u, v, 16, seed + 7) * 0.3;
                        mix(a, b, rings * 0.7 + grain)
                    }
                    Pattern::Marble => {
                        let veins = (((u + v) * cells as f32 * 0.5 + fbm(u, v, 4, seed) * 4.0) * std::f32::consts::PI).sin().abs();
                        mix(a, b, 1.0 - veins.powf(0.35))
                    }
                    Pattern::Noise => mix(a, b, fbm(u, v, cells, seed)),
                    Pattern::Gradient => mix(a, b, v),
                };
                let i = ((py * n + px) * 4) as usize;
                self.rgba[i..i + 3].copy_from_slice(&c);
                self.rgba[i + 3] = 255;
            }
        }
    }

    pub fn png(&self) -> Vec<u8> {
        crate::raytrace::png(&self.rgba, self.size as usize, self.size as usize)
    }
}

/// Where a point on an object lands on a texture: project along the surface's main axis.
/// `scale` is repeats per 4 studs.
pub fn uv(p: crate::math::V3, axis: u8, scale: f32) -> (f32, f32) {
    let k = scale / 4.0;
    match axis {
        0 => (p.z * k, -p.y * k),
        1 => (p.x * k, p.z * k),
        _ => (p.x * k, -p.y * k),
    }
}

/// The projection axis (0 = x, 1 = y, 2 = z) that faces `n` best.
pub fn axis_of(n: crate::math::V3) -> u8 {
    let (x, y, z) = (n.x.abs(), n.y.abs(), n.z.abs());
    if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_b64<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    let mut out = String::with_capacity(bytes.len() / 3 * 4 + 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
    }
    s.serialize_str(&out)
}

fn from_b64<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(d)?;
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let Some(v) = ALPHABET.iter().position(|&a| a == c) else { continue };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xff) as u8);
        }
    }
    Ok(out)
}
