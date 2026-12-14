//! Writers for Roblox (.rbxmx), Wavefront (.obj/.mtl), STL and binary glTF (.glb).

use crate::math::{v3, M3, V3};
use crate::mesh::{Mesh, Shape};
use crate::scene::{file_stem, Library, Project};
use serde_json::json;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Roblox,
    Obj,
    Stl,
    Glb,
    Backup,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::Roblox, Format::Obj, Format::Stl, Format::Glb, Format::Backup];

    pub fn label(self) -> &'static str {
        match self {
            Format::Roblox => "Roblox model (.rbxmx)",
            Format::Obj => "OBJ + MTL (Roblox 3D Importer, Blender)",
            Format::Stl => "STL (3D printing)",
            Format::Glb => "glTF binary (.glb)",
            Format::Backup => "Project backup (.json)",
        }
    }
}

pub struct Export {
    pub files: Vec<(String, Vec<u8>)>,
    /// Anything the chosen format could not carry over exactly.
    pub notes: Vec<String>,
}

pub fn export(project: &Project, lib: &Library, format: Format) -> Export {
    let stem = file_stem(&project.name);
    let mut notes = Vec::new();
    let meshes = || -> Vec<Mesh> {
        project.objects.iter().map(|o| o.world_mesh(lib.get(o.shape))).collect()
    };
    let files = match format {
        Format::Roblox => vec![(format!("{stem}.rbxmx"), rbxmx(project, &mut notes).into_bytes())],
        Format::Obj => {
            let (obj, mtl) = obj(project, &meshes(), &format!("{stem}.mtl"));
            vec![
                (format!("{stem}.obj"), obj.into_bytes()),
                (format!("{stem}.mtl"), mtl.into_bytes()),
            ]
        }
        Format::Stl => vec![(format!("{stem}.stl"), stl(&meshes()))],
        Format::Glb => vec![(format!("{stem}.glb"), glb(project, &meshes()))],
        Format::Backup => vec![(
            format!("{stem}.blend.json"),
            serde_json::to_vec(project).unwrap_or_default(),
        )],
    };
    Export { files, notes }
}

fn xml(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn vector3(out: &mut String, name: &str, v: V3) {
    let _ = write!(out, "<Vector3 name=\"{name}\"><X>{}</X><Y>{}</Y><Z>{}</Z></Vector3>", v.x, v.y, v.z);
}

/// Native Roblox parts. Sculpted meshes can't live inside a model file, so they are skipped.
pub fn rbxmx(project: &Project, notes: &mut Vec<String>) -> String {
    let mut out = String::from("<roblox version=\"4\">\n<Item class=\"Model\" referent=\"RBX0\">\n<Properties>");
    let _ = write!(out, "<string name=\"Name\">{}</string></Properties>\n", xml(&project.name));
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;

    for (i, o) in project.objects.iter().enumerate() {
        if o.sculpted.is_some() {
            notes.push(format!(
                "{} is sculpted and was left out. Export OBJ and import it with Studio's 3D Importer.",
                o.name
            ));
            continue;
        }
        let mut rot = o.rotation();
        let mut size = o.size;
        let mut sphere_mesh = false;
        let (class, token) = match o.shape {
            Shape::Block => ("Part", Some(1)),
            Shape::Ball => {
                if close(size.x, size.y) && close(size.y, size.z) {
                    ("Part", Some(0))
                } else {
                    sphere_mesh = true; // stretched ball
                    ("Part", Some(1))
                }
            }
            Shape::Cylinder => {
                // Roblox cylinders run along X; ours run along Y.
                rot = rot.mul(M3([v3(0.0, -1.0, 0.0), V3::X, V3::Z]));
                size = v3(o.size.y, o.size.x, o.size.z);
                if !close(o.size.x, o.size.z) {
                    let d = o.size.x.min(o.size.z);
                    size = v3(o.size.y, d, d);
                    notes.push(format!("{}: Roblox cylinders are round, so it uses width {d}.", o.name));
                }
                ("Part", Some(2))
            }
            Shape::Wedge => ("WedgePart", None),
        };

        let _ = write!(out, "<Item class=\"{class}\" referent=\"RBX{}\">\n<Properties>", i + 1);
        let _ = write!(out, "<string name=\"Name\">{}</string><bool name=\"Anchored\">true</bool>", xml(&o.name));
        if let Some(t) = token {
            let _ = write!(out, "<token name=\"shape\">{t}</token>");
        }
        vector3(&mut out, "size", size);
        let _ = write!(
            out,
            "<CoordinateFrame name=\"CFrame\"><X>{}</X><Y>{}</Y><Z>{}</Z>",
            o.pos.x, o.pos.y, o.pos.z
        );
        for (r, row) in rot.0.iter().enumerate() {
            for (c, value) in row.to_array().iter().enumerate() {
                let _ = write!(out, "<R{r}{c}>{value}</R{r}{c}>");
            }
        }
        let [r, g, b] = o.color;
        let packed = 0xFF00_0000u32 | (r as u32) << 16 | (g as u32) << 8 | b as u32;
        let _ = write!(out, "</CoordinateFrame><Color3uint8 name=\"Color3uint8\">{packed}</Color3uint8></Properties>\n");
        if sphere_mesh {
            let _ = write!(
                out,
                "<Item class=\"SpecialMesh\" referent=\"RBXM{i}\"><Properties><token name=\"MeshType\">3</token></Properties></Item>\n"
            );
        }
        out.push_str("</Item>\n");
    }
    out.push_str("</Item>\n</roblox>\n");
    out
}

pub fn obj(project: &Project, meshes: &[Mesh], mtl_name: &str) -> (String, String) {
    let mut obj = format!("mtllib {mtl_name}\n");
    let mut mtl = String::new();
    let mut base = 1;
    for (i, (o, m)) in project.objects.iter().zip(meshes).enumerate() {
        let c = o.color.map(|c| c as f32 / 255.0);
        let _ = write!(mtl, "newmtl m{i}\nKd {} {} {}\n\n", c[0], c[1], c[2]);
        let _ = write!(obj, "o {}\nusemtl m{i}\n", o.name.replace(char::is_whitespace, "_"));
        for v in &m.verts {
            let _ = writeln!(obj, "v {} {} {}", v.x, v.y, v.z);
        }
        for t in &m.tris {
            let _ = writeln!(obj, "f {} {} {}", t[0] + base, t[1] + base, t[2] + base);
        }
        base += m.verts.len() as u32;
    }
    (obj, mtl)
}

/// Binary STL, turned Z-up as slicers expect.
pub fn stl(meshes: &[Mesh]) -> Vec<u8> {
    let count: usize = meshes.iter().map(|m| m.tris.len()).sum();
    let mut out = vec![0u8; 80];
    out.extend((count as u32).to_le_bytes());
    let up = |v: V3| v3(v.x, -v.z, v.y);
    for m in meshes {
        for t in &m.tris {
            let [a, b, c] = t.map(|i| up(m.verts[i as usize]));
            let n = (b - a).cross(c - a).norm();
            for v in [n, a, b, c] {
                for f in v.to_array() {
                    out.extend(f.to_le_bytes());
                }
            }
            out.extend([0, 0]);
        }
    }
    out
}

pub fn glb(project: &Project, meshes: &[Mesh]) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut gl_meshes, mut materials, mut nodes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for (o, m) in project.objects.iter().zip(meshes) {
        let start = bin.len();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &m.verts {
            for (k, f) in v.to_array().into_iter().enumerate() {
                lo[k] = lo[k].min(f);
                hi[k] = hi[k].max(f);
                bin.extend(f.to_le_bytes());
            }
        }
        let mid = bin.len();
        for i in m.tris.iter().flatten() {
            bin.extend(i.to_le_bytes());
        }
        views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": mid - start, "target": 34962}));
        views.push(json!({"buffer": 0, "byteOffset": mid, "byteLength": bin.len() - mid, "target": 34963}));
        let a = accessors.len();
        accessors.push(json!({"bufferView": views.len() - 2, "componentType": 5126, "count": m.verts.len(), "type": "VEC3", "min": lo, "max": hi}));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5125, "count": m.tris.len() * 3, "type": "SCALAR"}));
        // glTF colours are linear, ours are sRGB.
        let c = o.color.map(|c| (c as f32 / 255.0).powf(2.2));
        materials.push(json!({"pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8}}));
        gl_meshes.push(json!({"primitives": [{"attributes": {"POSITION": a}, "indices": a + 1, "material": materials.len() - 1}]}));
        nodes.push(json!({"name": o.name, "mesh": gl_meshes.len() - 1}));
    }

    let mut doc = json!({"asset": {"version": "2.0", "generator": "Blend-rust"}, "scene": 0});
    if nodes.is_empty() {
        doc["scenes"] = json!([{}]);
    } else {
        doc["scenes"] = json!([{"nodes": (0..nodes.len()).collect::<Vec<_>>()}]);
        doc["nodes"] = json!(nodes);
        doc["meshes"] = json!(gl_meshes);
        doc["materials"] = json!(materials);
        doc["accessors"] = json!(accessors);
        doc["bufferViews"] = json!(views);
        doc["buffers"] = json!([{"byteLength": bin.len()}]);
    }
    let mut text = serde_json::to_vec(&doc).unwrap_or_default();
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    if !bin.is_empty() {
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
    }
    out
}
