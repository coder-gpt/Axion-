//! Character rigs: bones hang from joints on their parents, so turning an upper arm swings the
//! forearm and hand with it. Each bone is an ordinary object whose position and turn are worked
//! out from its parent every frame; the turn you pose and key is relative to the parent.

use crate::math::{v3, M3, V3};
use crate::mesh::Shape;
use crate::scene::{Object, Project};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    /// Name of the parent object.
    pub parent: String,
    /// Where the joint is on the parent, in the parent's own units (0.5 is its edge).
    pub attach: V3,
    /// Where the joint is on this bone, in its own units.
    pub pivot: V3,
    /// Turn relative to the parent, in degrees. This is what animation keys hold.
    pub local: V3,
}

/// Works out every bone's world position and turn from its parent's.
pub fn solve(objects: &mut [Object]) {
    if objects.iter().all(|o| o.bone.is_none()) {
        return;
    }
    // Parents can be bones too, so pass over the list until the deepest chain has settled.
    for _ in 0..8 {
        for i in 0..objects.len() {
            let Some(bone) = objects[i].bone.clone() else { continue };
            let Some(p) = objects.iter().position(|o| o.name == bone.parent) else { continue };
            if p == i {
                continue;
            }
            let (ppos, psize, prot) = (objects[p].pos, objects[p].size, objects[p].rotation());
            let joint = ppos + prot.apply(bone.attach.times(psize));
            let world = prot.times(M3::from_degrees(bone.local));
            let o = &mut objects[i];
            o.pos = joint - world.apply(bone.pivot.times(o.size));
            o.rot = world.to_degrees();
        }
    }
}

/// Adds a simple person made of blocks, with a root at the hips. Returns the root's name.
pub fn add_humanoid(project: &mut Project) -> String {
    let n = (1..).find(|n| project.objects.iter().all(|o| !o.name.starts_with(&format!("Rig {n} ")))).unwrap_or(1);
    let name = |part: &str| format!("Rig {n} {part}");
    let skin = [236, 188, 150];
    let shirt = [70, 110, 200];
    let trousers = [60, 62, 74];
    let mut x_shift = 0.0;
    while project.objects.iter().any(|o| (o.pos.x - x_shift).abs() < 3.0 && o.pos.y > 2.0) {
        x_shift += 5.0;
    }
    // (part, parent, attach, pivot, size, colour)
    let top = v3(0.0, 0.5, 0.0);
    let bottom = v3(0.0, -0.5, 0.0);
    let parts: Vec<(&str, Option<&str>, V3, V3, V3, [u8; 3])> = vec![
        ("Hips", None, V3::default(), V3::default(), v3(1.6, 0.8, 0.9), trousers),
        ("Torso", Some("Hips"), top, bottom, v3(1.8, 2.0, 0.9), shirt),
        ("Head", Some("Torso"), top, bottom, v3(1.1, 1.1, 1.1), skin),
        ("Upper arm L", Some("Torso"), v3(-0.67, 0.45, 0.0), top, v3(0.6, 1.3, 0.6), shirt),
        ("Forearm L", Some("Upper arm L"), bottom, top, v3(0.55, 1.2, 0.55), skin),
        ("Upper arm R", Some("Torso"), v3(0.67, 0.45, 0.0), top, v3(0.6, 1.3, 0.6), shirt),
        ("Forearm R", Some("Upper arm R"), bottom, top, v3(0.55, 1.2, 0.55), skin),
        ("Thigh L", Some("Hips"), v3(-0.25, -0.5, 0.0), top, v3(0.75, 1.6, 0.8), trousers),
        ("Shin L", Some("Thigh L"), bottom, top, v3(0.7, 1.5, 0.75), trousers),
        ("Thigh R", Some("Hips"), v3(0.25, -0.5, 0.0), top, v3(0.75, 1.6, 0.8), trousers),
        ("Shin R", Some("Thigh R"), bottom, top, v3(0.7, 1.5, 0.75), trousers),
    ];
    for (part, parent, attach, pivot, size, color) in parts {
        let mut o = Object::new(Shape::Block, name(part));
        o.size = size;
        o.color = color;
        o.pos = v3(x_shift, 3.5, 0.0);
        o.collide = false;
        o.anchored = true;
        o.bone = parent.map(|p| Bone { parent: name(p), attach, pivot, local: V3::default() });
        project.objects.push(o);
    }
    solve(&mut project.objects);
    name("Hips")
}

/// Keys a one second walk on the limbs of the rig whose name starts with `prefix`
/// (like "Rig 1 "). The pose repeats, so the cycle loops cleanly.
pub fn walk_cycle(project: &mut Project, prefix: &str) -> usize {
    let swing = |phase: f32, amount: f32| (phase * std::f32::consts::TAU).sin() * amount;
    let mut keyed = 0;
    for o in project.objects.iter_mut() {
        let Some(part) = o.name.strip_prefix(prefix).map(str::to_string) else { continue };
        let Some(bone) = o.bone.clone() else { continue };
        // Opposite sides swing the other way; knees only bend backwards.
        let side = if part.ends_with(" R") { 1.0 } else if part.ends_with(" L") { -1.0 } else { 0.0 };
        if side == 0.0 {
            continue;
        }
        o.keys.clear();
        for step in 0..=4 {
            let phase = step as f32 / 4.0;
            let x = if part.starts_with("Thigh") {
                swing(phase, 32.0 * side)
            } else if part.starts_with("Shin") {
                -(swing(phase + 0.25 * side.signum(), 22.0 * side).max(0.0)) - 6.0
            } else if part.starts_with("Upper arm") {
                swing(phase, -26.0 * side)
            } else {
                -12.0
            };
            o.bone = Some(Bone { local: v3(x, 0.0, 0.0), ..bone.clone() });
            o.set_key(phase);
        }
        o.bone = Some(bone);
        keyed += 1;
    }
    keyed
}
