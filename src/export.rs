//! Writers for Roblox (.rbxmx), Wavefront (.obj/.mtl), STL and binary glTF (.glb).

use crate::math::{v3, M3, V3};
use crate::mesh::{Mesh, Shape};
use crate::scene::{file_stem, Component, Effect, Library, Object, Project};
use serde_json::json;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Roblox,
    RobloxAnimation,
    Obj,
    Stl,
    Glb,
    Backup,
}

impl Format {
    pub const ALL: [Format; 6] =
        [Format::Roblox, Format::RobloxAnimation, Format::Obj, Format::Stl, Format::Glb, Format::Backup];

    pub fn label(self) -> &'static str {
        match self {
            Format::Roblox => "Roblox model (.rbxmx)",
            Format::RobloxAnimation => "Roblox model + animation (.rbxmx)",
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
        project
            .objects
            .iter()
            .map(|o| if o.shape == Shape::Camera { Mesh { verts: vec![], tris: vec![] } } else { o.world_mesh(lib.get(o.shape)) })
            .collect()
    };
    let files = match format {
        Format::Roblox => vec![(format!("{stem}.rbxmx"), rbxmx(project, &mut notes, None).into_bytes())],
        Format::RobloxAnimation => {
            if project.objects.iter().all(|o| o.keys.is_empty()) {
                notes.push("Nothing is animated yet. In Animate mode, move the time and drag an object.".into());
            }
            let script = animation_script(project);
            vec![
                (format!("{stem}-animated.rbxmx"), rbxmx(project, &mut notes, Some(&script)).into_bytes()),
                (format!("{stem}-animation.lua"), script.into_bytes()),
            ]
        }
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
            format!("{stem}.axion.json"),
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
pub fn rbxmx(project: &Project, notes: &mut Vec<String>, script: Option<&str>) -> String {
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
        if o.components.iter().any(|c| matches!(c, Component::Water { .. })) {
            notes.push(format!("{}: the water becomes Terrain water when the game runs (a Script does it). Its tank rotation is ignored.", o.name));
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
            Shape::Mesh => continue,
            Shape::Camera => {
                notes.push(format!("{} is a camera and was left out.", o.name));
                continue;
            }
        };

        let _ = write!(out, "<Item class=\"{class}\" referent=\"RBX{}\">\n<Properties>", i + 1);
        let _ = write!(out, "<string name=\"Name\">{}</string><bool name=\"Anchored\">{}</bool><bool name=\"CanCollide\">{}</bool>", xml(&o.name), o.anchored, o.collide);
        let _ = write!(out, "<float name=\"Transparency\">{}</float><token name=\"Material\">{}</token>", o.transparency.clamp(0.0, 1.0), o.material.token());
        if (o.bounce - 0.3).abs() > 1e-3 || (o.friction - 0.5).abs() > 1e-3 {
            let _ = write!(
                out,
                "<PhysicalProperties name=\"CustomPhysicalProperties\"><CustomPhysics>true</CustomPhysics><Density>0.7</Density><Friction>{}</Friction><Elasticity>{}</Elasticity><FrictionWeight>1</FrictionWeight><ElasticityWeight>1</ElasticityWeight></PhysicalProperties>",
                o.friction.clamp(0.0, 2.0),
                o.bounce.clamp(0.0, 1.0)
            );
        }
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
        write_components(&mut out, o, i);
        if sphere_mesh {
            let _ = write!(
                out,
                "<Item class=\"SpecialMesh\" referent=\"RBXM{i}\"><Properties><token name=\"MeshType\">3</token></Properties></Item>\n"
            );
        }
        out.push_str("</Item>\n");
    }
    if let Some(source) = script {
        // A Script inside the model, so Insert from File brings the animation along.
        out.push_str("<Item class=\"Script\" referent=\"RBXS\"><Properties><string name=\"Name\">Animation</string>");
        let _ = write!(out, "<ProtectedString name=\"Source\"><![CDATA[{source}]]></ProtectedString></Properties></Item>\n");
    }
    out.push_str("</Item>\n</roblox>\n");
    out
}

fn color3(out: &mut String, name: &str, c: [u8; 3]) {
    let f = |v: u8| (v as f32 / 255.0 * 1000.0).round() / 1000.0;
    let _ = write!(out, "<Color3 name=\"{name}\"><R>{}</R><G>{}</G><B>{}</B></Color3>", f(c[0]), f(c[1]), f(c[2]));
}

/// A CDATA section that can hold any text, including "]]>".
fn cdata(s: &str) -> String {
    format!("<![CDATA[{}]]>", s.replace("]]>", "]]]]><![CDATA[>"))
}

/// Lights, sounds, effects and scripts become children of the part.
fn write_components(out: &mut String, o: &Object, i: usize) {
    for (j, c) in o.components.iter().enumerate() {
        let referent = format!("RBXC{i}_{j}");
        match c {
            Component::Light { spot, color, brightness, range } => {
                let class = if *spot { "SpotLight" } else { "PointLight" };
                let _ = write!(out, "<Item class=\"{class}\" referent=\"{referent}\"><Properties>");
                color3(out, "Color", *color);
                let _ = write!(
                    out,
                    "<float name=\"Brightness\">{}</float><float name=\"Range\">{}</float>",
                    brightness.clamp(0.0, 20.0),
                    range.clamp(0.0, 60.0)
                );
                out.push_str("</Properties></Item>\n");
            }
            Component::Sound { id, volume, looped } => {
                let id = id.trim();
                let url = if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                    format!("rbxassetid://{id}")
                } else {
                    id.to_string()
                };
                let _ = write!(
                    out,
                    "<Item class=\"Sound\" referent=\"{referent}\"><Properties><string name=\"Name\">Sound</string><Content name=\"SoundId\"><url>{}</url></Content><float name=\"Volume\">{}</float><bool name=\"Looped\">{}</bool><bool name=\"Playing\">true</bool></Properties></Item>\n",
                    xml(&url),
                    volume.clamp(0.0, 10.0),
                    looped
                );
            }
            Component::Effect(e) => {
                let (class, props) = match e {
                    Effect::Fire => ("Fire", String::new()),
                    Effect::Smoke => ("Smoke", String::new()),
                    Effect::Sparkles => ("Sparkles", String::new()),
                    other => ("ParticleEmitter", emitter_properties(*other)),
                };
                let _ = write!(out, "<Item class=\"{class}\" referent=\"{referent}\"><Properties>{props}</Properties></Item>\n");
            }
            // Roblox cannot import a particle fluid, so a Script fills Terrain water instead.
            // Terrain water floats and slows parts by itself, as the Sim preview does.
            Component::Water { fill, .. } => {
                let _ = write!(
                    out,
                    "<Item class=\"Script\" referent=\"{referent}\"><Properties><string name=\"Name\">Water</string><ProtectedString name=\"Source\">{}</ProtectedString></Properties></Item>\n",
                    cdata(&water_script(*fill))
                );
            }
            Component::Script { name, source } => {
                let _ = write!(
                    out,
                    "<Item class=\"Script\" referent=\"{referent}\"><Properties><string name=\"Name\">{}</string><ProtectedString name=\"Source\">{}</ProtectedString></Properties></Item>\n",
                    xml(name),
                    cdata(source)
                );
            }
        }
    }
}

/// Lua that fills the part's lower part with Terrain water when the game starts.
pub fn water_script(fill: f32) -> String {
    format!(
        "-- Made by Axion: fills the bottom of this part with Terrain water.\nlocal part = script.Parent\nlocal fill = {:.3}\nlocal height = part.Size.Y * fill\nlocal size = Vector3.new(part.Size.X, height, part.Size.Z)\nlocal center = part.Position - Vector3.new(0, (part.Size.Y - height) / 2, 0)\nworkspace.Terrain:FillBlock(CFrame.new(center), size, Enum.Material.Water)\n",
        fill.clamp(0.05, 0.95)
    )
}

/// Size as Roblox sees it: its cylinders run along X and are round.
fn roblox_size(o: &Object, size: V3) -> V3 {
    match o.shape {
        Shape::Cylinder => {
            let d = size.x.min(size.z);
            v3(size.y, d, d)
        }
        _ => size,
    }
}

/// A quoted Lua string. Anything unusual is written as a decimal escape, so a name can
/// never break out of the string or the file around it.
fn lua_string(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b' ' || b == b'-' || b == b'_' {
            out.push(b as char);
        } else {
            let _ = write!(out, "\\{b:03}");
        }
    }
    out.push('"');
    out
}

/// A Luau script that plays the keyframes on the parts of the exported model.
/// Plain Lua 5.1 syntax. It finds each part by name inside `script.Parent`.
pub fn animation_script(project: &Project) -> String {
    let number = |n: f32| {
        let r = (n * 10000.0).round() / 10000.0;
        if r == 0.0 { "0".to_string() } else { r.to_string() }
    };
    let mut tracks = String::new();
    for o in project.objects.iter().filter(|o| !o.keys.is_empty() && o.sculpted.is_none()) {
        let _ = write!(tracks, "\t{{ name = {}, cylinder = {}, keys = {{\n", lua_string(&o.name), o.shape == Shape::Cylinder);
        for k in &o.keys {
            let size = roblox_size(o, k.size);
            let values = [k.t, k.pos.x, k.pos.y, k.pos.z, k.rot.x, k.rot.y, k.rot.z, size.x, size.y, size.z];
            let values: Vec<String> = values.into_iter().map(number).collect();
            let _ = writeln!(tracks, "\t\t{{ {} }},", values.join(", "));
        }
        tracks.push_str("\t} },\n");
    }
    format!(
        r#"-- Animation "{name}" made in Axion. Keep this Script inside the model it came with.
local RunService = game:GetService("RunService")
local model = script.Parent

local LENGTH = {length}
local LOOP = {looping}
-- Roblox cylinders lie along X, Axion's along Y.
local CYLINDER = CFrame.new(0, 0, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1)

-- Each key is {{time, x, y, z, rotX, rotY, rotZ, sizeX, sizeY, sizeZ}}, angles in degrees.
local tracks = {{
{tracks}}}

local parts = {{}}
for _, track in ipairs(tracks) do
	local part = model:FindFirstChild(track.name)
	if part then
		table.insert(parts, {{ part = part, track = track }})
	end
end

local function sample(keys, t)
	local first = keys[1]
	local last = keys[#keys]
	if t <= first[1] then return first end
	if t >= last[1] then return last end
	for i = 2, #keys do
		local b = keys[i]
		if t <= b[1] then
			local a = keys[i - 1]
			local k = (t - a[1]) / (b[1] - a[1])
			local out = {{ t }}
			for j = 2, 10 do
				out[j] = a[j] + (b[j] - a[j]) * k
			end
			return out
		end
	end
	return last
end

local function pose(entry, t)
	local v = sample(entry.track.keys, t)
	local frame = CFrame.new(v[2], v[3], v[4])
		* CFrame.fromOrientation(math.rad(v[5]), math.rad(v[6]), math.rad(v[7]))
	if entry.track.cylinder then
		frame = frame * CYLINDER
	end
	entry.part.Size = Vector3.new(v[8], v[9], v[10])
	entry.part.CFrame = frame
end

local clock = 0
RunService.Heartbeat:Connect(function(dt)
	clock = clock + dt
	if clock > LENGTH then
		if LOOP then
			clock = clock % LENGTH
		else
			clock = LENGTH
		end
	end
	for _, entry in ipairs(parts) do
		pose(entry, clock)
	end
end)
"#,
        name = lua_comment(&project.name),
        length = number(project.length),
        looping = project.looping,
        tracks = tracks,
    )
}

/// Text safe to put on a Lua comment line.
fn lua_comment(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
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

    let mut doc = json!({"asset": {"version": "2.0", "generator": "Axion"}, "scene": 0});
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

/// Roblox ParticleEmitter settings that match the viewport preview of each effect.
fn emitter_properties(e: Effect) -> String {
    // (rate, lifetime, speed, light emission, acceleration y, spread, direction token,
    //  colour start, colour end, size start, size end, orientation)
    let (rate, life, speed, glow, accel, spread, dir, from, to, s0, s1, orient) = match e {
        Effect::Magic => (45.0, (1.5, 2.5), (1.0, 3.0), 1.0, 2.0, 180.0, 1, (0.8, 0.35, 1.0), (0.3, 0.9, 1.0), 0.7, 0.0, 0),
        Effect::Rain => (220.0, (1.0, 1.3), (55.0, 65.0), 0.1, -20.0, 4.0, 4, (0.6, 0.75, 1.0), (0.6, 0.75, 1.0), 0.2, 0.2, 2),
        Effect::Snow => (70.0, (6.0, 8.0), (2.0, 4.0), 0.3, -1.0, 25.0, 4, (1.0, 1.0, 1.0), (1.0, 1.0, 1.0), 0.35, 0.35, 0),
        _ => (25.0, (1.0, 2.0), (4.0, 6.0), 0.5, 0.0, 180.0, 1, (1.0, 1.0, 1.0), (1.0, 1.0, 1.0), 1.0, 0.0, 0),
    };
    format!(
        "<float name=\"Rate\">{rate}</float><NumberRange name=\"Lifetime\">{} {} </NumberRange><NumberRange name=\"Speed\">{} {} </NumberRange><float name=\"LightEmission\">{glow}</float><Vector3 name=\"Acceleration\"><X>0</X><Y>{accel}</Y><Z>0</Z></Vector3><Vector2 name=\"SpreadAngle\"><X>{spread}</X><Y>{spread}</Y></Vector2><token name=\"EmissionDirection\">{dir}</token><token name=\"Orientation\">{orient}</token><ColorSequence name=\"Color\">0 {} {} {} 0 1 {} {} {} 0 </ColorSequence><NumberSequence name=\"Size\">0 {s0} 0 1 {s1} 0 </NumberSequence>",
        life.0, life.1, speed.0, speed.1, from.0, from.1, from.2, to.0, to.1, to.2
    )
}
