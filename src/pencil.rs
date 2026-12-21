//! Grease Pencil: hand-drawn strokes that live in 3D space. Strokes belong to a pencil object
//! (so moving or turning the object moves the drawing) and are grouped into frames, so a
//! drawing can change over time like a flip-book.

use crate::math::V3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Points in the object's own space.
    pub points: Vec<V3>,
    pub color: [u8; 3],
    /// Thickness in world units.
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub time: f32,
    pub strokes: Vec<Stroke>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pencil {
    /// Sorted by time.
    pub frames: Vec<Frame>,
}

impl Pencil {
    /// The drawing shown at `time`: the latest frame that has started, held until the next one.
    pub fn shown(&self, time: f32) -> Option<&Frame> {
        self.frames.iter().rev().find(|f| f.time <= time + 1e-4)
    }

    /// The frame at exactly `time`, made if it doesn't exist yet.
    pub fn frame_at(&mut self, time: f32) -> &mut Frame {
        let at = match self.frames.iter().position(|f| (f.time - time).abs() < 1e-3) {
            Some(i) => i,
            None => {
                let i = self.frames.iter().position(|f| f.time > time).unwrap_or(self.frames.len());
                self.frames.insert(i, Frame { time, strokes: Vec::new() });
                i
            }
        };
        &mut self.frames[at]
    }

    pub fn stroke_count(&self) -> usize {
        self.frames.iter().map(|f| f.strokes.len()).sum()
    }
}
