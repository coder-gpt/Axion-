//! Lip sync from text: each letter of what a character says becomes a mouth shape, and the
//! shapes are keyed on an animation layer of the mouth object, so the base animation stays
//! untouched. A mouth that is a bone opens by turning; any other object opens by stretching.

use crate::math::{v3, V3};
use crate::scene::{default_bezier, Ease, Key, Layer, Object};

pub const LAYER_NAME: &str = "Lip sync";

/// How open (0..1) and how wide (1 is normal) the mouth is for one sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub open: f32,
    pub wide: f32,
    pub vowel: bool,
}

const CLOSED: Shape = Shape { open: 0.0, wide: 0.85, vowel: false };
const REST: Shape = Shape { open: 0.0, wide: 1.0, vowel: false };

/// The mouth shape for a letter, or None if it makes no sound of its own.
fn shape_of(c: char) -> Option<Shape> {
    let s = |open: f32, wide: f32, vowel: bool| Some(Shape { open, wide, vowel });
    match c.to_ascii_lowercase() {
        'a' => s(1.0, 1.0, true),
        'e' => s(0.45, 1.3, true),
        'i' | 'y' => s(0.3, 1.35, true),
        'o' => s(0.65, 0.65, true),
        'u' | 'w' | 'q' => s(0.4, 0.55, true),
        'm' | 'b' | 'p' => Some(CLOSED),
        'f' | 'v' => s(0.12, 1.1, false),
        'l' | 't' | 'd' | 'n' | 's' | 'z' | 'c' | 'j' | 'r' | 'k' | 'g' | 'x' => s(0.22, 1.05, false),
        _ => None,
    }
}

/// The sequence of mouth shapes for a line of dialogue. Silent letters and repeats are skipped,
/// and spaces and punctuation close the mouth.
pub fn shapes(text: &str) -> Vec<Shape> {
    let mut out: Vec<Shape> = Vec::new();
    let mut last_rest = true;
    for c in text.chars() {
        let next = if c.is_alphabetic() { shape_of(c) } else if c.is_whitespace() || c.is_ascii_punctuation() { Some(REST) } else { None };
        let Some(shape) = next else { continue };
        if shape == REST {
            if !last_rest {
                out.push(REST);
            }
            last_rest = true;
            continue;
        }
        last_rest = false;
        if out.last() != Some(&shape) {
            out.push(shape);
        }
    }
    if out.last() != Some(&REST) {
        out.push(REST);
    }
    out
}

/// Times (seconds) at which each shape is reached when speaking `rate` shapes per second.
pub fn times(count: usize, start: f32, rate: f32) -> Vec<f32> {
    let step = 1.0 / rate.max(1.0);
    (0..count).map(|i| start + i as f32 * step).collect()
}

/// Makes or replaces the "Lip sync" layer on `o`, keying `text` from `start`.
/// Returns the shapes and when each starts, so a caller can add sounds to match.
pub fn apply(o: &mut Object, text: &str, start: f32, rate: f32) -> Vec<(f32, Shape)> {
    let seq = shapes(text);
    let at = times(seq.len(), start, rate);
    if o.keys.is_empty() {
        o.set_key(0.0);
    }
    o.layers.retain(|l| l.name != LAYER_NAME);
    let is_bone = o.bone.is_some();
    let (rest_x, rest_y) = (o.size.x, o.size.y);
    let offset = |s: Shape| -> (V3, V3) {
        if is_bone {
            // A jaw swings open about its joint.
            (v3(0.0, 0.0, 0.0), v3(s.open * 24.0, 0.0, 0.0))
        } else {
            (v3(rest_x * (s.wide - 1.0), rest_y * s.open * 0.9, 0.0), v3(0.0, 0.0, 0.0))
        }
    };
    let key = |t: f32, s: Shape| {
        let (size, rot) = offset(s);
        Key { t, pos: V3::default(), rot, size, ease: Ease::Smooth, bez: default_bezier() }
    };
    let mut keys = Vec::new();
    if start > 0.05 {
        keys.push(key(0.0, REST));
    }
    for (&t, &s) in at.iter().zip(&seq) {
        keys.push(key(t, s));
    }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    keys.dedup_by(|b, a| (a.t - b.t).abs() < 0.005);
    o.layers.push(Layer { name: LAYER_NAME.into(), on: true, weight: 1.0, keys });
    at.into_iter().zip(seq).collect()
}
