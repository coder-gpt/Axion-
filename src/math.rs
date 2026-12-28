//! Small vector and rotation helpers.

use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const X: V3 = v3(1.0, 0.0, 0.0);
    pub const Y: V3 = v3(0.0, 1.0, 0.0);
    pub const Z: V3 = v3(0.0, 0.0, 1.0);

    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-12 {
            self * (1.0 / l)
        } else {
            V3::default()
        }
    }
    /// Component-wise product.
    pub fn times(self, o: V3) -> V3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
    /// Component-wise division.
    pub fn over(self, o: V3) -> V3 {
        v3(self.x / o.x, self.y / o.y, self.z / o.z)
    }
    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, s: f32) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        self * -1.0
    }
}

/// Row-major 3x3 rotation matrix (same layout Roblox uses for CFrame).
#[derive(Clone, Copy, Debug)]
pub struct M3(pub [V3; 3]);

impl M3 {
    /// Rotation from degrees, applied as Ry * Rx * Rz (Roblox "Orientation" order).
    pub fn from_degrees(r: V3) -> M3 {
        let (sx, cx) = r.x.to_radians().sin_cos();
        let (sy, cy) = r.y.to_radians().sin_cos();
        let (sz, cz) = r.z.to_radians().sin_cos();
        let rx = M3([V3::X, v3(0.0, cx, -sx), v3(0.0, sx, cx)]);
        let ry = M3([v3(cy, 0.0, sy), V3::Y, v3(-sy, 0.0, cy)]);
        let rz = M3([v3(cz, -sz, 0.0), v3(sz, cz, 0.0), V3::Z]);
        ry.mul(rx).mul(rz)
    }
    /// The degrees `from_degrees` would turn into this matrix.
    pub fn to_degrees(&self) -> V3 {
        let m = &self.0;
        let x = m[1].z.clamp(-1.0, 1.0).asin();
        if x.cos().abs() > 1e-4 {
            v3(x.to_degrees(), m[0].z.atan2(m[2].z).to_degrees(), -(m[1].x.atan2(m[1].y)).to_degrees())
        } else {
            // Looking straight up or down: fold the turn into Y.
            v3(x.to_degrees(), (-m[2].x).atan2(m[0].x).to_degrees(), 0.0)
        }
    }

    /// The usual matrix product `self * o`, so `a.times(b).apply(v)` turns by `b`, then `a`.
    pub fn times(&self, o: M3) -> M3 {
        let col = |j: usize| v3([o.0[0].x, o.0[0].y, o.0[0].z][j], [o.0[1].x, o.0[1].y, o.0[1].z][j], [o.0[2].x, o.0[2].y, o.0[2].z][j]);
        let (c0, c1, c2) = (col(0), col(1), col(2));
        let row = |r: V3| v3(r.dot(c0), r.dot(c1), r.dot(c2));
        M3([row(self.0[0]), row(self.0[1]), row(self.0[2])])
    }

    pub fn apply(&self, v: V3) -> V3 {
        v3(self.0[0].dot(v), self.0[1].dot(v), self.0[2].dot(v))
    }
    /// Inverse rotation (transpose).
    pub fn unapply(&self, v: V3) -> V3 {
        self.0[0] * v.x + self.0[1] * v.y + self.0[2] * v.z
    }
    pub fn transpose(&self) -> M3 {
        M3([
            self.unapply(V3::X),
            self.unapply(V3::Y),
            self.unapply(V3::Z),
        ])
    }
    pub fn mul(&self, o: M3) -> M3 {
        let t = o.transpose();
        let row = |r: V3| v3(r.dot(t.0[0]), r.dot(t.0[1]), r.dot(t.0[2]));
        M3([row(self.0[0]), row(self.0[1]), row(self.0[2])])
    }
}
