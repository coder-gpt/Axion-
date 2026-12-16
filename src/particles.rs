//! Particle effects. Every particle's position is a pure function of time, so effects play
//! in the viewport without any stored state. They are drawn as soft glowing sprites.

use crate::math::{v3, V3};
use crate::scene::Effect;

pub struct Dot {
    pub pos: V3,
    /// Sprite radius in world units.
    pub radius: f32,
    pub color: [u8; 3],
    pub alpha: f32,
    /// Glowing effects get a halo; smoke does not.
    pub glow: bool,
    /// Rain is drawn as a streak from `pos` to `pos + tail`.
    pub tail: Option<V3>,
}

fn hash(k: u32, salt: u32) -> f32 {
    let mut x = k.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFFFF) as f32 / 65_535.0
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| ((a[i] + (b[i] - a[i]) * t) * 255.0) as u8)
}

/// The particles of `effect` at `time` seconds, for an object at `at` with the given `size`.
pub fn dots(effect: Effect, at: V3, size: V3, time: f32) -> Vec<Dot> {
    let span = size.x.max(size.z).max(0.5);
    let (count, life) = match effect {
        Effect::Fire => (70, 1.1),
        Effect::Smoke => (36, 3.2),
        Effect::Sparkles => (48, 1.3),
        Effect::Particles => (48, 2.0),
        Effect::Magic => (70, 2.6),
        Effect::Rain => (160, 0.75),
        Effect::Snow => (130, 6.0),
    };
    (0..count)
        .map(|k| {
            let phase = (time / life + hash(k, 1)).fract();
            let (a, b, c) = (hash(k, 2), hash(k, 3), hash(k, 4));
            let ring = |r: f32| v3((a * 2.0 - 1.0) * r, 0.0, (b * 2.0 - 1.0) * r);
            match effect {
                Effect::Fire => {
                    let base = at + v3(0.0, size.y * 0.5, 0.0);
                    let sway = (time * 5.0 + a * 20.0).sin() * 0.15 * span;
                    let pos = base + ring(span * 0.38 * (1.0 - phase * 0.8)) + v3(sway * phase, phase * (size.y * 0.9 + span * 1.6), 0.0);
                    let colour = if phase < 0.5 { mix([1.0, 0.85, 0.3], [1.0, 0.4, 0.05], phase * 2.0) } else { mix([1.0, 0.4, 0.05], [0.5, 0.05, 0.02], (phase - 0.5) * 2.0) };
                    Dot { pos, radius: span * (0.22 - 0.15 * phase), color: colour, alpha: (1.0 - phase).powf(0.7), glow: true, tail: None }
                }
                Effect::Smoke => {
                    let base = at + v3(0.0, size.y * 0.5, 0.0);
                    let pos = base + ring(span * 0.3) + v3((time * 0.5 + a * 6.0).sin() * phase * span * 0.6, phase * (size.y + span * 3.0), 0.0);
                    Dot { pos, radius: span * (0.25 + 0.7 * phase), color: [95, 95, 100], alpha: 0.4 * (1.0 - phase), glow: false, tail: None }
                }
                Effect::Sparkles => {
                    let dir = v3(a * 2.0 - 1.0, b * 2.0 - 1.0, c * 2.0 - 1.0).norm();
                    let twinkle = 0.5 + 0.5 * (time * 12.0 + k as f32).sin();
                    Dot { pos: at + dir * (span * 0.6 + phase * span * 1.2), radius: span * 0.07 * (1.0 - phase * 0.5), color: mix([1.0, 0.95, 0.6], [1.0, 1.0, 1.0], twinkle), alpha: (1.0 - phase) * (0.4 + 0.6 * twinkle), glow: true, tail: None }
                }
                Effect::Particles => {
                    let dir = v3(a * 2.0 - 1.0, b * 1.4, c * 2.0 - 1.0).norm();
                    Dot { pos: at + dir * (phase * span * 2.5) + v3(0.0, -phase * phase * span, 0.0), radius: span * 0.1 * (1.0 - phase), color: [235, 235, 240], alpha: 1.0 - phase, glow: true, tail: None }
                }
                Effect::Magic => {
                    let angle = phase * 7.0 + a * std::f32::consts::TAU;
                    let r = span * (0.7 + 0.4 * b) * (1.0 - phase * 0.4);
                    let pos = at + v3(angle.cos() * r, phase * (size.y + span * 2.5) - size.y * 0.3, angle.sin() * r);
                    Dot { pos, radius: span * (0.12 - 0.07 * phase), color: mix([0.8, 0.35, 1.0], [0.3, 0.9, 1.0], phase), alpha: (1.0 - phase * phase), glow: true, tail: None }
                }
                Effect::Rain => {
                    let pos = at + v3((a * 2.0 - 1.0) * (span * 0.5 + 1.0), -phase * 9.0, (b * 2.0 - 1.0) * (size.z.max(0.5) * 0.5 + 1.0));
                    Dot { pos, radius: 0.05, color: [150, 190, 255], alpha: 0.8 * (1.0 - phase * 0.5), glow: false, tail: Some(v3(0.0, 0.7, 0.0)) }
                }
                Effect::Snow => {
                    let sway = (time * 0.8 + a * 9.0).sin() * 0.6;
                    let pos = at + v3((a * 2.0 - 1.0) * (span * 0.5 + 1.5) + sway, -phase * 8.0, (b * 2.0 - 1.0) * (size.z.max(0.5) * 0.5 + 1.5) + (time * 0.6 + b * 7.0).cos() * 0.4);
                    Dot { pos, radius: 0.07 + 0.05 * c, color: [245, 248, 255], alpha: 0.9, glow: true, tail: None }
                }
            }
        })
        .collect()
}
