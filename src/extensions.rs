//! Extensions: small scripts that add things to a project. A script can build objects
//! (stairs, towns, rings of pillars) and read a little about the project, but it cannot touch
//! files, the network or anything outside the project. Extensions you install are kept on
//! this device and run from the Extensions menu.

use crate::math::{v3, V3};
use crate::mesh::Shape;
use crate::scene::{Material, Project};
use rhai::{Dynamic, Engine};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;

/// A script never adds more than this many objects in one run.
const MAX_ADDED: usize = 400;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extension {
    pub name: String,
    pub about: String,
    pub source: String,
    pub on: bool,
}

/// Reads `// name:` and `// about:` lines at the top of a script.
pub fn parse(source: &str) -> Extension {
    let (mut name, mut about) = (String::new(), String::new());
    for line in source.lines().take(8) {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("// name:") {
            name = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("// about:") {
            about = rest.trim().to_string();
        }
    }
    if name.is_empty() {
        name = "Untitled extension".into();
    }
    Extension { name, about, source: source.to_string(), on: true }
}

pub const BUILT_IN: [&str; 4] = [
    "// name: Staircase\n// about: Twelve steps going up and away.\nfor i in 0..12 {\n    add_block(\"Step\", i * 1.0, i * 0.5 + 0.25, 0.0, 1.0, 0.5, 3.0);\n    color(180, 170, 160);\n}\n",
    "// name: Ring of pillars\n// about: Ten pillars in a circle around the middle.\nlet n = 10;\nfor i in 0..n {\n    let a = i.to_float() / n.to_float() * 2.0 * PI();\n    add_cylinder(\"Pillar\", cos(a) * 8.0, 3.0, sin(a) * 8.0, 1.2, 6.0, 1.2);\n    color(225, 220, 210);\n}\n",
    "// name: Pyramid\n// about: A stepped pyramid made of blocks.\nfor level in 0..6 {\n    let s = 12.0 - level.to_float() * 2.0;\n    add_block(\"Layer\", 0.0, level.to_float() * 1.0 + 0.5, 0.0, s, 1.0, s);\n    color(220, 190, 120);\n}\n",
    "// name: Random city\n// about: A field of towers of different heights.\nfor x in 0..6 {\n    for z in 0..6 {\n        let h = 2.0 + rand() * 12.0;\n        add_block(\"Tower\", x * 4.0 - 10.0, h / 2.0, z * 4.0 - 10.0, 3.0, h, 3.0);\n        color(90.0 + rand() * 120.0, 100.0 + rand() * 100.0, 120.0 + rand() * 100.0);\n    }\n}\n",
];

static STORE: Mutex<Vec<Extension>> = Mutex::new(Vec::new());

/// Loads the saved list, or the built-in examples the first time.
pub fn load(saved: &str) {
    let list: Vec<Extension> = serde_json::from_str(saved).unwrap_or_else(|_| BUILT_IN.iter().map(|s| parse(s)).collect());
    *STORE.lock().unwrap() = list;
}

pub fn save_text() -> String {
    serde_json::to_string(&*STORE.lock().unwrap()).unwrap_or_default()
}

pub fn with<R>(f: impl FnOnce(&mut Vec<Extension>) -> R) -> R {
    f(&mut STORE.lock().unwrap())
}

enum Cmd {
    Add { shape: Shape, name: String, pos: V3, size: V3 },
    Color([u8; 3]),
    Material(Material),
    Rotate(V3),
    Transparency(f32),
    Anchored(bool),
}

fn num(d: &Dynamic) -> f32 {
    d.as_float().map(|f| f as f32).or_else(|_| d.as_int().map(|i| i as f32)).unwrap_or(0.0)
}

fn material(name: &str) -> Option<Material> {
    Some(match name.to_lowercase().replace([' ', '_'], "").as_str() {
        "plastic" => Material::Plastic,
        "smoothplastic" => Material::SmoothPlastic,
        "neon" => Material::Neon,
        "wood" => Material::Wood,
        "concrete" => Material::Concrete,
        "brick" => Material::Brick,
        "metal" => Material::Metal,
        "grass" => Material::Grass,
        "ice" => Material::Ice,
        "glass" => Material::Glass,
        _ => return None,
    })
}

/// Runs a script. Returns what it did, as a short message.
pub fn run(source: &str, project: &mut Project, selected: Option<usize>) -> Result<String, String> {
    let cmds: Rc<RefCell<Vec<Cmd>>> = Rc::default();
    let mut engine = Engine::new();
    engine.set_max_operations(400_000);
    engine.set_max_call_levels(24);
    engine.set_max_expr_depths(64, 32);
    engine.set_max_string_size(2_000);
    engine.set_max_array_size(5_000);

    for (fn_name, shape) in [("add_block", Shape::Block), ("add_ball", Shape::Ball), ("add_cylinder", Shape::Cylinder), ("add_wedge", Shape::Wedge)] {
        let c = cmds.clone();
        engine.register_fn(fn_name, move |name: &str, x: Dynamic, y: Dynamic, z: Dynamic, sx: Dynamic, sy: Dynamic, sz: Dynamic| {
            c.borrow_mut().push(Cmd::Add { shape, name: name.chars().take(40).collect(), pos: v3(num(&x), num(&y), num(&z)), size: v3(num(&sx).max(0.05), num(&sy).max(0.05), num(&sz).max(0.05)) });
        });
    }
    let c = cmds.clone();
    engine.register_fn("color", move |r: Dynamic, g: Dynamic, b: Dynamic| {
        let k = |d: &Dynamic| num(d).clamp(0.0, 255.0) as u8;
        c.borrow_mut().push(Cmd::Color([k(&r), k(&g), k(&b)]));
    });
    let c = cmds.clone();
    engine.register_fn("material", move |name: &str| {
        if let Some(m) = material(name) {
            c.borrow_mut().push(Cmd::Material(m));
        }
    });
    let c = cmds.clone();
    engine.register_fn("rotate", move |x: Dynamic, y: Dynamic, z: Dynamic| c.borrow_mut().push(Cmd::Rotate(v3(num(&x), num(&y), num(&z)))));
    let c = cmds.clone();
    engine.register_fn("transparency", move |t: Dynamic| c.borrow_mut().push(Cmd::Transparency(num(&t).clamp(0.0, 1.0))));
    let c = cmds.clone();
    engine.register_fn("anchored", move |on: bool| c.borrow_mut().push(Cmd::Anchored(on)));

    let seed = Rc::new(RefCell::new(0x1234_5678_u32 ^ project.objects.len() as u32));
    engine.register_fn("rand", move || {
        let mut s = seed.borrow_mut();
        *s ^= *s << 13;
        *s ^= *s >> 17;
        *s ^= *s << 5;
        (*s >> 8) as f64 / 16_777_216.0
    });
    let count = project.objects.len() as i64;
    engine.register_fn("object_count", move || count);
    let at = selected.and_then(|i| project.objects.get(i)).map(|o| (o.pos.x as f64, o.pos.y as f64, o.pos.z as f64));
    engine.register_fn("selected_x", move || at.map_or(0.0, |p| p.0));
    engine.register_fn("selected_y", move || at.map_or(0.0, |p| p.1));
    engine.register_fn("selected_z", move || at.map_or(0.0, |p| p.2));
    engine.register_fn("PI", || std::f64::consts::PI);

    engine.run(source).map_err(|e| e.to_string())?;

    let mut added = 0;
    // Style commands apply to the object added just before them, if there is one.
    let mut last: Option<usize> = None;
    for cmd in cmds.borrow_mut().drain(..) {
        if let Cmd::Add { shape, name, pos, size } = cmd {
            if added >= MAX_ADDED {
                last = None;
                continue;
            }
            let unique = project.unique_name(&name);
            let mut o = crate::scene::Object::new(shape, unique);
            o.pos = pos;
            o.size = size;
            project.objects.push(o);
            last = Some(project.objects.len() - 1);
            added += 1;
            continue;
        }
        let Some(o) = last.and_then(|i| project.objects.get_mut(i)) else { continue };
        match cmd {
            Cmd::Color(c) => o.color = c,
            Cmd::Material(m) => o.material = m,
            Cmd::Rotate(r) => o.rot = r,
            Cmd::Transparency(t) => o.transparency = t,
            Cmd::Anchored(a) => o.anchored = a,
            Cmd::Add { .. } => {}
        }
    }
    Ok(if added >= MAX_ADDED { format!("Added {added} objects (the limit for one run).") } else { format!("Added {added} objects.") })
}
