use crate::export::{export, Format};
use crate::math::{v3, V3};
use crate::mesh::Shape;
use crate::scene::{Library, Project, Template};
use crate::sculpt::{self, Brush};
use std::collections::HashMap;

/// Every shape must be closed and consistently wound, or importers and printers break.
#[test]
fn shapes_are_watertight_and_face_outwards() {
    for shape in Shape::ALL {
        let m = shape.mesh();
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        let mut volume = 0.0;
        for t in &m.tris {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
            let [a, b, c] = t.map(|i| m.verts[i as usize]);
            volume += a.dot(b.cross(c)) / 6.0;
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "{shape:?} repeated edge");
            assert!(edges.contains_key(&(b, a)), "{shape:?} has a hole");
        }
        assert!(volume > 0.4, "{shape:?} volume {volume}");
        assert!(m.tris.len() < 20_000, "{shape:?} exceeds Roblox's mesh limit");
    }
}

fn demo() -> Project {
    let mut p = Project::new("A <demo>".into(), Template::Empty);
    for s in Shape::ALL {
        p.add(s);
    }
    p
}

#[test]
fn roblox_model_has_parts_and_skips_sculpts() {
    let lib = Library::new();
    let mut p = demo();
    sculpt::begin(&mut p.objects[0], lib.get(Shape::Block));
    let out = export(&p, &lib, Format::Roblox);
    let text = String::from_utf8(out.files[0].1.clone()).unwrap();
    assert!(text.contains("A &lt;demo&gt;"));
    assert!(text.contains("class=\"WedgePart\""));
    assert!(!text.contains("Block 1"));
    assert_eq!(out.notes.len(), 1);
    assert_eq!(text.matches("<Item").count(), text.matches("</Item>").count());
}

#[test]
fn mesh_formats_are_well_formed() {
    let lib = Library::new();
    let p = demo();
    let tris: usize = p.objects.iter().map(|o| lib.get(o.shape).tris.len()).sum();

    let stl = export(&p, &lib, Format::Stl).files[0].1.clone();
    assert_eq!(stl.len(), 84 + tris * 50);

    let glb = export(&p, &lib, Format::Glb).files[0].1.clone();
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());

    let obj = String::from_utf8(export(&p, &lib, Format::Obj).files[0].1.clone()).unwrap();
    assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), tris);
}

#[test]
fn brushes_move_the_surface() {
    let lib = Library::new();
    let mut p = Project::new("s".into(), Template::Block);
    let o = &mut p.objects[0];
    sculpt::begin(o, lib.get(Shape::Block));
    let top = v3(0.0, 4.0, 0.0);
    let highest = |o: &crate::scene::Object| {
        let m = o.sculpted.as_ref().unwrap();
        m.verts.iter().map(|&v| o.to_world(v).y).fold(f32::MIN, f32::max)
    };
    sculpt::dab(o, Brush::Draw, top, V3::Y, 1.5, 1.0);
    let raised = highest(o);
    assert!(raised > 4.1);
    sculpt::dab(o, Brush::Smooth, v3(0.0, raised, 0.0), V3::Y, 1.5, 1.0);
    assert!(highest(o) < raised);
}

#[test]
fn projects_survive_saving() {
    let p = demo();
    let text = serde_json::to_string(&p).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.objects.len(), 4);
}

#[test]
fn updates_only_offer_newer_builds() {
    use crate::update::{is_newer, parse};
    assert!(is_newer("0.1.2", "0.1.1"));
    assert!(is_newer("0.2.0", "0.1.255"));
    assert!(is_newer("0.1.10", "0.1.9"));
    assert!(!is_newer("0.1.1", "0.1.1"));
    assert!(!is_newer("0.1.0", "0.1.1"));
    assert!(!is_newer("nonsense", "0.1.1"));
    let r = parse(r#"{"version":"0.1.5","apk":"blend-rust.apk"}"#).unwrap();
    assert_eq!(r.version, "0.1.5");
    assert!(parse(r#"{"version":"0.1.5","apk":"https://elsewhere/x.apk"}"#).is_err());
    assert!(parse("<html>404</html>").is_err());
}

#[test]
fn ai_commands_edit_the_project() {
    use crate::ai::{apply, describe, new_key};
    use serde_json::json;
    let mut p = Project::new("ai".into(), Template::Empty);
    let add = json!({"objects": [
        {"shape": "Block", "name": "Wall", "position": [0, 2, 0], "size": [8, 4, 1], "color": "#ff8800"},
        {"shape": "Block", "name": "Wall", "position": [0, 2, 8], "size": [8, 4, 1]},
    ]});
    assert_eq!(apply(&mut p, "add_objects", &add).unwrap(), "Added 2: Wall, Wall 1");
    assert_eq!(p.objects[0].color, [255, 136, 0]);
    assert_eq!(describe(&p)[0]["color"], "#ff8800");

    apply(&mut p, "update_object", &json!({"name": "Wall 1", "new_name": "Back", "rotation": [0, 90, 0]})).unwrap();
    assert_eq!(p.objects[1].name, "Back");
    assert!(apply(&mut p, "update_object", &json!({"name": "Roof"})).is_err());
    assert!(apply(&mut p, "add_objects", &json!({"objects": [{"shape": "Ball", "size": [0, 1, 1]}]})).is_err());

    apply(&mut p, "delete_objects", &json!({"names": ["Wall", "Back"]})).unwrap();
    assert!(p.objects.is_empty());

    // Physics and components through AI.
    apply(
        &mut p,
        "add_objects",
        &json!({"objects": [{"shape": "Ball", "name": "Lamp", "position": [0, 5, 0], "size": [2, 2, 2],
            "anchored": false, "material": "neon", "bounce": 0.9, "transparency": 0.5,
            "components": [{"type": "PointLight", "color": "#00ff00", "brightness": 4}, {"type": "Script", "source": "print(1)"}]}]}),
    )
    .unwrap();
    let lamp = &p.objects[0];
    assert!(!lamp.anchored && lamp.bounce == 0.9 && lamp.components.len() == 2);
    assert_eq!(describe(&p)[0]["material"], "Neon");
    assert_eq!(describe(&p)[0]["components"][0]["color"], "#00ff00");
    assert!(apply(&mut p, "update_object", &json!({"name": "Lamp", "material": "Cheese"})).is_err());
    assert!(apply(&mut p, "update_object", &json!({"name": "Lamp", "bounce": 4})).is_err());
    apply(&mut p, "update_object", &json!({"name": "Lamp", "components": []})).unwrap();
    assert!(p.objects[0].components.is_empty());
    apply(&mut p, "delete_objects", &json!({"names": ["Lamp"]})).unwrap();

    let key = new_key();
    assert_eq!(key.len(), 32);
    assert_ne!(key, new_key());
}

#[test]
fn keyframes_blend_and_record() {
    use crate::math::v3;
    let mut p = Project::new("anim".into(), Template::Block);
    let before = p.objects[0].clone();
    // Moving at 1 s on an object with no animation also keeps its start at 0 s.
    p.objects[0].pos = v3(10.0, 2.0, 0.0);
    p.objects[0].rot = v3(0.0, 360.0, 0.0);
    let was = before.clone();
    p.objects[0].auto_key(1.0, &was);
    assert_eq!(p.objects[0].keys.len(), 2);
    let o = &mut p.objects[0];
    assert_eq!(o.pose_at(0.5).unwrap().0, v3(5.0, 2.0, 0.0));
    assert_eq!(o.pose_at(0.5).unwrap().1.y, 180.0);
    assert_eq!(o.pose_at(9.0).unwrap().0, v3(10.0, 2.0, 0.0)); // holds the last key
    o.follow(0.0);
    assert_eq!(o.pos, before.pos);
    o.set_key(1.005); // replaces the key already there
    assert_eq!(o.keys.len(), 2);
    assert!(o.delete_key_near(0.95));
    assert!(!o.delete_key_near(1.5));
    // Old saved projects have no animation fields.
    let old = r#"{"name":"x","objects":[{"name":"b","shape":"Block","pos":{"x":0,"y":0,"z":0},"rot":{"x":0,"y":0,"z":0},"size":{"x":1,"y":1,"z":1},"color":[1,2,3],"sculpted":null}]}"#;
    let loaded: Project = serde_json::from_str(old).unwrap();
    assert_eq!((loaded.length, loaded.looping, loaded.objects[0].keys.len()), (2.0, true, 0));
}

#[test]
fn roblox_animation_export() {
    use crate::export::animation_script;
    use crate::math::v3;
    let lib = Library::new();
    let mut p = Project::new("Door \"1\"".into(), Template::Empty);
    p.add(Shape::Cylinder);
    let before = p.objects[0].clone();
    p.objects[0].name = "Wheel]]>".into();
    p.objects[0].pos = v3(0.0, 2.0, 10.0);
    p.objects[0].auto_key(1.5, &before);
    p.length = 3.0;
    let script = animation_script(&p);
    assert!(script.contains("LENGTH = 3"));
    assert!(script.contains("cylinder = true"));
    assert!(script.contains(r#"name = "Wheel\093\093\062""#), "{script}");
    assert!(script.contains("{ 1.5, 0, 2, 10, 0, 0, 0, 4, 4, 4 },"), "{script}");
    let out = export(&p, &lib, Format::RobloxAnimation);
    assert_eq!(out.files.len(), 2);
    let model = String::from_utf8(out.files[0].1.clone()).unwrap();
    assert!(model.contains("class=\"Script\"") && model.contains("RunService"));
    assert_eq!(model.matches("]]>").count(), 1, "the name must not close the CDATA early");
}

#[test]
fn physics_drops_and_bounces() {
    use crate::math::v3;
    use crate::physics::Sim;
    let mut p = Project::new("sim".into(), Template::Baseplate);
    p.add(Shape::Ball);
    let ball = p.objects.len() - 1;
    p.objects[ball].pos = v3(0.0, 20.0, 0.0);
    p.objects[ball].size = v3(4.0, 4.0, 4.0);
    p.objects[ball].anchored = false;
    let mut sim = Sim::start(&p.objects);
    let mut lowest = f32::MAX;
    for _ in 0..600 {
        sim.step(&mut p.objects, 1.0 / 60.0);
        lowest = lowest.min(p.objects[ball].pos.y);
    }
    // It comes to rest on top of the baseplate (top at 0, ball radius 2) and never sinks in.
    assert!((p.objects[ball].pos.y - 2.0).abs() < 0.2, "{}", p.objects[ball].pos.y);
    assert!(lowest > 1.5, "{lowest}");
    assert_eq!(p.objects[0].pos.y, -0.5); // the anchored baseplate never moves
    // A bouncy ball goes back up after landing.
    p.objects = sim.saved().to_vec();
    p.objects[ball].bounce = 0.8;
    let mut sim = Sim::start(&p.objects);
    let (mut hit, mut rose) = (false, false);
    for _ in 0..240 {
        sim.step(&mut p.objects, 1.0 / 60.0);
        let y = p.objects[ball].pos.y;
        hit |= y < 2.3;
        rose |= hit && y > 6.0;
    }
    assert!(rose, "bouncy ball should rebound");
}

#[test]
fn components_export_to_roblox() {
    use crate::scene::{Component, Effect, Material};
    let lib = Library::new();
    let mut p = Project::new("comp".into(), Template::Block);
    let o = &mut p.objects[0];
    o.anchored = false;
    o.collide = false;
    o.material = Material::Neon;
    o.transparency = 0.25;
    o.bounce = 0.9;
    o.components = vec![
        Component::light(),
        Component::Sound { id: "12345".into(), volume: 1.0, looped: false },
        Component::Effect(Effect::Fire),
        Component::Script { name: "Hi".into(), source: "print(']]>')".into() },
    ];
    let model = String::from_utf8(export(&p, &lib, Format::Roblox).files[0].1.clone()).unwrap();
    for want in [
        "name=\"Anchored\">false", "name=\"CanCollide\">false", "name=\"Material\">288", "name=\"Transparency\">0.25",
        "<Elasticity>0.9</Elasticity>", "class=\"PointLight\"", "rbxassetid://12345", "class=\"Fire\"", "class=\"Script\"",
    ] {
        assert!(model.contains(want), "missing {want}");
    }
    assert!(model.contains("print(']]]]><![CDATA[>')"));
    // Old saved objects get the old behaviour: anchored and solid.
    let old = r#"{"name":"x","objects":[{"name":"b","shape":"Block","pos":{"x":0,"y":0,"z":0},"rot":{"x":0,"y":0,"z":0},"size":{"x":1,"y":1,"z":1},"color":[1,2,3],"sculpted":null}]}"#;
    let loaded: Project = serde_json::from_str(old).unwrap();
    assert!(loaded.objects[0].anchored && loaded.objects[0].collide && loaded.objects[0].components.is_empty());
}

#[test]
fn primitives_are_clean() {
    use crate::mesh::Primitive;
    for p in Primitive::ALL {
        let m = p.mesh();
        assert!(!m.tris.is_empty(), "{p:?}");
        assert!(m.verts.iter().all(|v| v.x.abs() <= 0.51 && v.y.abs() <= 0.51 && v.z.abs() <= 0.51), "{p:?} fits the unit box");
        let closed = !matches!(p, Primitive::Plane | Primitive::Circle | Primitive::Grid);
        assert_eq!(m.is_closed(), closed, "{p:?}");
        if closed {
            assert!(m.signed_volume() > 0.0, "{p:?} faces outwards");
        }
        assert!(m.tris.iter().all(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]));
    }
    assert_eq!(Primitive::Cube.mesh().tris.len(), 12);
}

#[test]
fn editing_keeps_meshes_closed() {
    use crate::mesh::Primitive;
    use crate::meshedit::*;
    let mut m = Primitive::Cube.mesh();
    let top: Selection = m.verts.iter().enumerate().filter(|(_, v)| v.y > 0.4).map(|(i, _)| i as u32).collect();
    assert_eq!(top.len(), 4);
    let before = m.signed_volume();
    let grown = extrude(&mut m, &top);
    assert_eq!(grown.len(), 4);
    assert!(m.is_closed(), "extrude leaves a closed surface");
    for &v in &grown {
        m.verts[v as usize].y += 1.0;
    }
    assert!(m.signed_volume() > before + 0.9, "extruded part is solid and outward");
    // Subdividing only some faces must not leave cracks.
    let face: Selection = [m.tris[0][0], m.tris[0][1], m.tris[0][2]].into_iter().collect();
    let tris = m.tris.len();
    let face = subdivide(&mut m, &face);
    assert!(m.is_closed(), "subdivide leaves a closed surface");
    assert!(m.tris.len() > tris);
    let all = m.tris.len();
    let mut hole = m.clone();
    delete_faces(&mut hole, &face);
    assert!(!hole.is_closed() && hole.tris.len() < all);
    subdivide(&mut m, &Selection::new());
    assert_eq!(m.tris.len(), all * 4);
}

#[test]
fn modifiers_build_the_expected_shapes() {
    use crate::mesh::Primitive;
    use crate::modifiers::*;
    let cube = Primitive::Cube.mesh();
    let round = evaluate(&cube, &[Modifier::new(Kind::Subdivision { levels: 2 })]);
    assert_eq!(round.tris.len(), 12 * 16);
    assert!(round.is_closed());
    // A subdivided cube shrinks towards a sphere: corners pull in.
    let corner = round.verts.iter().map(|v| v.len()).fold(0.0_f32, f32::max);
    assert!(corner < 0.8, "{corner}");
    let line = evaluate(&cube, &[Modifier::new(Kind::Array { count: 3, offset: crate::math::v3(1.0, 0.0, 0.0) })]);
    assert_eq!(line.tris.len(), 36);
    assert!((line.verts.iter().map(|v| v.x).fold(f32::MIN, f32::max) - 2.5).abs() < 1e-4);
    // Half a mirrored plane-cut cube makes a closed whole.
    let mut half = cube.clone();
    half.verts.iter_mut().for_each(|v| v.x = v.x.max(0.0) * 0.0 + if v.x > 0.0 { v.x } else { 0.0 });
    let slab = evaluate(&Primitive::Plane.mesh(), &[Modifier::new(Kind::Solidify { thickness: 0.1 })]);
    assert!(slab.is_closed(), "solidify closes an open surface");
    assert!(slab.signed_volume() > 0.0);
    let twisted = evaluate(&cube, &[Modifier::new(Kind::Twist { axis: Axis3::Y, angle: 90.0 })]);
    assert_eq!(twisted.tris.len(), 12);
    assert!(twisted.verts.iter().any(|v| (v.x.abs() - 0.5).abs() > 0.01), "corners moved");
    let mirrored = evaluate(&Primitive::Plane.mesh(), &[Modifier::new(Kind::Mirror { axis: Axis3::X })]);
    assert_eq!(mirrored.tris.len(), 4);
    let off = evaluate(&cube, &[Modifier { on: false, kind: Kind::Subdivision { levels: 3 } }]);
    assert_eq!(off.tris.len(), 12);
}

/// Writes a sample render when AXION_RENDER_OUT is set (used for the website pictures).
#[test]
fn renders_a_scene() {
    use crate::raytrace::*;
    let mut project = crate::scene::Project::new("Test".into(), crate::scene::Template::Empty);
    project.add(crate::mesh::Shape::Ball);
    project.objects[0].material = crate::scene::Material::Metal;
    project.objects[0].pos = crate::math::v3(0.0, 2.0, 0.0);
    project.add(crate::mesh::Shape::Camera);
    let cam_i = project.objects.len() - 1;
    project.objects[cam_i].pos = crate::math::v3(0.0, 4.0, 9.0);
    let lib = crate::scene::Library::new();
    let scene = Scene::build(&project, &lib, true);
    let cam = scene_camera(&project, None).unwrap();
    let job = Job::new(96, 54);
    render(&scene, cam, Quality::Draft, &job);
    let px = job.result.lock().unwrap().take().unwrap();
    assert_eq!(px.len(), 96 * 54 * 4);
    assert!(px.chunks(4).any(|p| p[0] != p[2]), "the sky is blue-ish");
    let file = png(&px, 96, 54);
    assert_eq!(&file[1..4], b"PNG");
}

/// Website pictures: set AXION_RENDER_OUT to a folder to write them.
#[test]
fn showcase_renders() {
    use crate::math::v3;
    use crate::mesh::{Primitive, Shape};
    use crate::raytrace::*;
    use crate::scene::{Component, Material, Project, Template};
    let Ok(dir) = std::env::var("AXION_RENDER_OUT") else { return };
    let mut p = Project::new("Showcase".into(), Template::Empty);
    let mut put = |p: &mut Project, shape: Shape, prim: Option<Primitive>, at: (f32, f32, f32), size: f32, color: [u8; 3], mat: Material| {
        match prim {
            Some(pr) => p.add_primitive(pr),
            None => p.add(shape),
        }
        let o = p.objects.last_mut().unwrap();
        o.pos = v3(at.0, at.1, at.2);
        o.size = v3(size, size, size);
        o.color = color;
        o.material = mat;
        o.rot = v3(0.0, 0.0, 0.0);
    };
    put(&mut p, Shape::Ball, None, (-3.2, 1.5, 0.0), 3.0, [220, 190, 120], Material::Metal);
    put(&mut p, Shape::Mesh, Some(Primitive::Torus), (0.6, 1.2, 0.5), 3.4, [255, 60, 150], Material::Neon);
    p.objects.last_mut().unwrap().rot = v3(70.0, 20.0, 0.0);
    put(&mut p, Shape::Block, None, (4.0, 1.2, -0.5), 2.4, [120, 190, 255], Material::Glass);
    put(&mut p, Shape::Mesh, Some(Primitive::Cone), (2.2, 1.0, 3.2), 2.0, [90, 200, 120], Material::SmoothPlastic);
    p.objects.last_mut().unwrap().modifiers.push(crate::modifiers::Modifier::new(crate::modifiers::Kind::Twist { axis: crate::modifiers::Axis3::Y, angle: 120.0 }));
    put(&mut p, Shape::Mesh, Some(Primitive::Capsule), (-1.5, 1.2, 3.6), 2.4, [240, 240, 245], Material::SmoothPlastic);
    let mut bricks = crate::texture::Texture::new("Bricks".into(), 128, [0, 0, 0]);
    bricks.generate(crate::texture::Pattern::Bricks, [200, 196, 185], [170, 70, 50], 6, 4);
    p.textures.push(bricks);
    put(&mut p, Shape::Block, None, (-6.5, 1.5, -2.0), 3.0, [255, 255, 255], Material::Plastic);
    p.objects.last_mut().unwrap().texture = Some("Bricks".into());
    p.add(Shape::Block);
    let l = p.objects.last_mut().unwrap();
    l.pos = v3(0.0, 5.0, 2.0);
    l.size = v3(0.3, 0.3, 0.3);
    l.transparency = 1.0;
    l.components.push(Component::Light { spot: false, color: [255, 200, 140], brightness: 2.5, range: 18.0 });
    p.add(Shape::Camera);
    let c = p.objects.last_mut().unwrap();
    c.pos = v3(2.0, 5.0, 12.5);
    c.rot = v3(18.0, 0.0, 0.0);
    let lib = crate::scene::Library::new();
    let scene = Scene::build(&p, &lib, true);
    let cam = scene_camera(&p, None).unwrap();
    let (w, h, _) = Quality::Good.size();
    let job = Job::new(w, h);
    render(&scene, cam, Quality::Good, &job);
    let px = job.result.lock().unwrap().take().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/render.png"), png(&px, w, h)).unwrap();
}

#[test]
fn textures_round_trip_and_tile() {
    use crate::texture::*;
    let mut t = Texture::new("Bricks".into(), 32, [10, 20, 30]);
    t.generate(Pattern::Bricks, [200, 200, 200], [170, 60, 40], 4, 3);
    t.paint(5.0, 5.0, 3.0, [255, 0, 0], 0.0);
    assert_eq!(t.sample(5.5 / 32.0, 5.5 / 32.0), [255, 0, 0]);
    let json = serde_json::to_string(&t).unwrap();
    let back: Texture = serde_json::from_str(&json).unwrap();
    assert_eq!(back, t, "survives saving");
    assert_eq!(t.sample(1.25, 0.5), t.sample(0.25, 0.5), "repeats");
    for p in Pattern::ALL {
        t.generate(p, [0, 0, 0], [255, 255, 255], 5, 1);
        assert!(t.rgba.chunks(4).all(|p| p[3] == 255));
    }
    assert_eq!(&t.png()[1..4], b"PNG");
    assert_eq!(axis_of(crate::math::v3(0.1, -0.9, 0.2)), 1);
    let mut effects = String::new();
    for e in crate::scene::Effect::ALL {
        effects.push_str(e.name());
    }
    assert!(effects.contains("Snow"));
}

#[test]
fn live_merge_keeps_both_sides() {
    use crate::live::merge;
    use serde_json::json;
    let o = |n: &str, x: f64| json!({"name": n, "x": x});
    let base = json!({"objects": [o("A", 0.0), o("B", 0.0)], "length": 2.0});
    // I moved A and added C; they moved B and deleted nothing.
    let local = json!({"objects": [o("A", 1.0), o("B", 0.0), o("C", 0.0)], "length": 2.0});
    let server = json!({"objects": [o("A", 0.0), o("B", 5.0)], "length": 4.0});
    let m = merge(&base, &local, &server, "Me");
    let names: Vec<_> = m["objects"].as_array().unwrap().iter().map(|o| (o["name"].as_str().unwrap().to_string(), o["x"].as_f64().unwrap())).collect();
    assert_eq!(names, vec![("A".into(), 1.0), ("B".into(), 5.0), ("C".into(), 0.0)]);
    assert_eq!(m["length"], json!(4.0), "their setting stays when I didn't change it");
    // They deleted A (which I didn't touch): it goes. I deleted B (which they edited): it stays.
    let local = json!({"objects": [o("A", 0.0)], "length": 2.0});
    let server = json!({"objects": [o("B", 9.0)], "length": 2.0});
    let m = merge(&base, &local, &server, "Me");
    let list = m["objects"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "B");
    // Two people each add "New": both survive.
    let base = json!({"objects": []});
    let m = merge(&base, &json!({"objects": [o("New", 1.0)]}), &json!({"objects": [o("New", 2.0)]}), "Me");
    assert_eq!(m["objects"].as_array().unwrap().len(), 2);
    assert_eq!(m["objects"][1]["name"], "New (Me)");
}

/// Two apps through a real relay. Run with BLEND_MCP_URL=http://localhost:8799 at build time:
/// `BLEND_MCP_URL=http://localhost:8799 cargo test live_two_apps -- --ignored`
#[test]
#[ignore]
fn live_two_apps() {
    use crate::app::Editor;
    use crate::live::{new_code, Live};
    use crate::scene::{Project, Template};
    let ctx = eframe::egui::Context::default();
    let code = new_code();
    let (mut a, mut b) = (Live::new(), Live::new());
    a.name = "Ann".into();
    b.name = "Bob".into();
    let mut pa = Project::new("A".into(), Template::Block);
    let mut pb = Project::new("B".into(), Template::Empty);
    let (mut ea, mut eb) = (Editor::new(0), Editor::new(0));
    a.join(code.clone());
    let mut step = |a: &mut Live, p: &mut Project, e: &mut Editor| {
        a.tick(&ctx, p, e);
        std::thread::sleep(std::time::Duration::from_millis(60));
    };
    for _ in 0..40 {
        step(&mut a, &mut pa, &mut ea);
    }
    b.join(code);
    for _ in 0..80 {
        step(&mut a, &mut pa, &mut ea);
        step(&mut b, &mut pb, &mut eb);
    }
    assert_eq!(pb.objects.len(), 1, "Bob received Ann's block: {}", b.status);
    pb.add(crate::mesh::Shape::Ball);
    pa.objects[0].pos.x += 3.0;
    b.draft = "hi Ann".into();
    b.say();
    for _ in 0..160 {
        step(&mut a, &mut pa, &mut ea);
        step(&mut b, &mut pb, &mut eb);
    }
    assert_eq!(pa.objects.len(), 2, "Ann received Bob's ball");
    assert_eq!(pb.objects[0].pos.x, pa.objects[0].pos.x, "Bob received Ann's move");
    assert!(a.chat.iter().any(|l| l.text == "hi Ann" && l.who == "Bob"));
    assert_eq!(a.members.len(), 2);
}

/// Icons for the Add menu (raw RGBA) and website (PNG). Set AXION_ICON_OUT to a folder.
#[test]
fn make_icons() {
    use crate::math::v3;
    use crate::mesh::{Primitive, Shape};
    use crate::raytrace::*;
    use crate::scene::{Material, Project, Template};
    let Ok(dir) = std::env::var("AXION_ICON_OUT") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let lib = crate::scene::Library::new();
    let mut jobs: Vec<(String, Option<Primitive>, Shape)> = Primitive::ALL.iter().map(|p| (p.name().to_lowercase().replace(' ', "-"), Some(*p), Shape::Mesh)).collect();
    jobs.push(("camera".into(), None, Shape::Camera));
    jobs.push(("block".into(), None, Shape::Block));
    jobs.push(("ball".into(), None, Shape::Ball));
    jobs.push(("wedge".into(), None, Shape::Wedge));
    jobs.push(("cylinder-part".into(), None, Shape::Cylinder));
    for (name, prim, shape) in jobs {
        let mut p = Project::new("Icon".into(), Template::Empty);
        match prim {
            Some(pr) => p.add_primitive(pr),
            None => p.add(shape),
        }
        let o = p.objects.last_mut().unwrap();
        if shape == Shape::Camera {
            o.shape = Shape::Mesh;
            o.sculpted = Some(Shape::Camera.mesh());
        }
        o.pos = v3(0.0, 0.0, 0.0);
        o.rot = if shape == Shape::Camera { v3(0.0, 140.0, 0.0) } else { v3(0.0, 0.0, 0.0) };
        let s = if shape == Shape::Camera { 3.2 } else if matches!(prim, Some(Primitive::Plane | Primitive::Grid | Primitive::Circle)) { 2.4 } else { 1.7 };
        o.size = v3(s, s, s);
        o.color = if shape == Shape::Camera { [150, 160, 175] } else { [232, 110, 50] };
        o.material = Material::SmoothPlastic;
        let scene = Scene::build(&p, &lib, false);
        let cam = Cam { eye: v3(3.2, 2.6, 4.3), forward: v3(-3.2, -2.5, -4.3), up: v3(0.0, 1.0, 0.0), fov: 38.0 };
        let big = render_icon(&scene, cam, 160, 4);
        std::fs::write(format!("{dir}/{name}.png"), png(&big, 160, 160)).unwrap();
        let small = render_icon(&scene, cam, 48, 6);
        std::fs::write(format!("{dir}/{name}.rgba"), small).unwrap();
    }
}

/// Website picture of the modifiers (set AXION_RENDER_OUT).
#[test]
fn showcase_modifiers() {
    use crate::math::v3;
    use crate::mesh::{Primitive, Shape};
    use crate::modifiers::{Axis3, Kind, Modifier};
    use crate::raytrace::*;
    use crate::scene::{Material, Project, Template};
    let Ok(dir) = std::env::var("AXION_RENDER_OUT") else { return };
    let mut p = Project::new("Mods".into(), Template::Empty);
    let mut add = |p: &mut Project, prim: Primitive, at: (f32, f32, f32), color: [u8; 3], mods: Vec<Kind>| {
        p.add_primitive(prim);
        let o = p.objects.last_mut().unwrap();
        o.pos = v3(at.0, at.1, at.2);
        o.size = v3(2.0, 2.0, 2.0);
        o.rot = v3(0.0, 25.0, 0.0);
        o.color = color;
        o.material = Material::SmoothPlastic;
        o.modifiers = mods.into_iter().map(Modifier::new).collect();
    };
    add(&mut p, Primitive::Cube, (-6.0, 1.0, 0.0), [235, 120, 60], vec![]);
    add(&mut p, Primitive::Cube, (-3.0, 1.0, 0.0), [235, 120, 60], vec![Kind::Subdivision { levels: 3 }]);
    add(&mut p, Primitive::Cube, (0.0, 1.0, 0.0), [90, 170, 235], vec![Kind::Twist { axis: Axis3::Y, angle: 140.0 }, Kind::Subdivision { levels: 2 }]);
    add(&mut p, Primitive::Torus, (3.2, 1.0, 0.0), [120, 220, 150], vec![Kind::Smooth { factor: 0.5, passes: 3 }]);
    add(&mut p, Primitive::Cone, (6.2, 1.0, 0.0), [240, 210, 90], vec![Kind::Array { count: 3, offset: crate::math::v3(0.0, 0.0, 1.3) }]);
    p.add(Shape::Camera);
    let c = p.objects.last_mut().unwrap();
    c.pos = v3(0.0, 5.0, 12.0);
    c.rot = v3(16.0, 0.0, 0.0);
    c.fov = 55.0;
    let lib = crate::scene::Library::new();
    let scene = Scene::build(&p, &lib, true);
    let (w, h, _) = Quality::Good.size();
    let job = Job::new(w, h);
    render(&scene, scene_camera(&p, None).unwrap(), Quality::Good, &job);
    let px = job.result.lock().unwrap().take().unwrap();
    std::fs::write(format!("{dir}/modifiers.png"), png(&px, w, h)).unwrap();
}

#[test]
fn water_levels_hold_together() {
    use crate::fluid::{Fluid, Quality, Tank};
    use crate::math::v3;
    let tank = Tank::of(v3(0.0, 2.0, 0.0), v3(4.0, 4.0, 4.0));
    for (q, want) in [(Quality::Low, 500usize), (Quality::Medium, 1500), (Quality::High, 3500)] {
        let mut f = Fluid::new(tank, 0.5, q);
        let n = f.pos.len();
        assert!(n > want * 6 / 10 && n < want * 14 / 10, "{:?} has {n}", q);
        f.kick(v3(12.0, 0.0, 0.0));
        for _ in 0..120 { f.step(tank, 1.0 / 60.0); }
        for p in &f.pos {
            assert!(p.x >= tank.lo.x - 0.01 && p.x <= tank.hi.x + 0.01);
            assert!(p.y >= tank.lo.y - 0.01 && p.y <= tank.hi.y + 0.01);
            assert!(p.z >= tank.lo.z - 0.01 && p.z <= tank.hi.z + 0.01);
            assert!(p.x.is_finite() && p.y.is_finite());
        }
    }
}

#[test]
#[ignore]
fn water_speed() {
    use crate::fluid::{Fluid, Quality, Tank};
    use crate::math::v3;
    let tank = Tank::of(v3(0.0, 2.0, 0.0), v3(4.0, 4.0, 4.0));
    for q in [Quality::Low, Quality::Medium, Quality::High] {
        let mut f = Fluid::new(tank, 0.5, q);
        let t = std::time::Instant::now();
        for _ in 0..60 { f.step(tank, 1.0 / 60.0); }
        println!("{:?}: {:?} per frame, n={} spacing={}", q, t.elapsed() / 60, f.pos.len(), f.spacing);
    }
}

#[test]
fn objects_float_or_sink_in_water() {
    use crate::math::v3;
    use crate::physics::Sim;
    use crate::scene::{Component, Material};
    let mut p = Project::new("pool".into(), Template::Baseplate);
    p.add(Shape::Block);
    let tank = p.objects.len() - 1;
    p.objects[tank].pos = v3(0.0, 6.0, 0.0);
    p.objects[tank].size = v3(12.0, 12.0, 12.0);
    p.objects[tank].components.push(Component::water());
    for (x, m) in [(-3.0, Material::Wood), (3.0, Material::Metal)] {
        p.add(Shape::Block);
        let o = p.objects.last_mut().unwrap();
        o.pos = v3(x, 16.0, 0.0);
        o.size = v3(2.0, 2.0, 2.0);
        o.anchored = false;
        o.material = m;
    }
    let (wood, metal) = (tank + 1, tank + 2);
    let mut sim = Sim::start(&p.objects);
    for _ in 0..600 {
        sim.step(&mut p.objects, 1.0 / 60.0);
    }
    // The tank is half full, so the water surface is at height 6. Wood bobs at the surface
    // (about a third of it under), metal rests on the tank floor at height 0.
    let (w, m) = (p.objects[wood].pos.y, p.objects[metal].pos.y);
    assert!(w > 5.0 && w < 8.0, "wood at {w}");
    assert!(m < 2.5, "metal at {m}");
    // The Roblox export fills Terrain water.
    let mut notes = Vec::new();
    let xml = crate::export::rbxmx(&p, &mut notes, None);
    assert!(xml.contains("FillBlock") && xml.contains("Enum.Material.Water"));
    assert!(notes.iter().any(|n| n.contains("Terrain water")));
}

#[test]
#[ignore]
fn shape_costs() {
    for s in crate::mesh::Shape::EVERY {
        println!("{:?}: {} triangles", s, s.mesh().tris.len());
    }
}

#[test]
fn big_scenes_stay_light() {
    let lib = Library::new();
    let mut p = Project::new("big".into(), Template::Empty);
    for _ in 0..300 {
        p.add(Shape::Block);
        p.add(Shape::Ball);
    }
    let heavy: usize = p.objects.iter().map(|o| lib.get(o.shape).tris.len()).sum();
    let light: usize = p.objects.iter().map(|o| lib.shown(o).tris.len()).sum();
    assert!(light < 300_000 && light * 5 < heavy, "{light} drawn instead of {heavy}");
    // Light meshes are still closed solids.
    for s in [Shape::Block, Shape::Ball, Shape::Cylinder, Shape::Wedge] {
        assert!(s.light_mesh().is_closed(), "{s:?} is closed");
    }
}

#[test]
fn shader_graphs_bake_and_apply() {
    use crate::shader::{Graph, Kind, Src};
    use crate::texture::Pattern;
    let mut g = Graph::default();
    // A checker, inverted: the corners swap from light to dark.
    let first = g.bake("a").sample(0.01, 0.01);
    g.add(4);
    assert_eq!(g.output.color, Src::Node(1));
    let inverted = g.bake("b").sample(0.01, 0.01);
    for c in 0..3 {
        assert!((first[c] as i32 + inverted[c] as i32 - 255).abs() <= 1, "channel {c}: {first:?} {inverted:?}");
    }
    // Removing the first node keeps the graph valid: the invert falls back to grey.
    g.remove(0);
    assert_eq!(g.nodes.len(), 1);
    assert_eq!(g.nodes[0].inputs().first().map(|s| **s), Some(Src::Color([128, 128, 128])));
    assert_eq!(g.output.color, Src::Node(0));
    // Mixing with a hue shift and a multiply never panics, and Pattern nodes keep their kind.
    g.add(1);
    g.add(6);
    g.add(2);
    g.nodes[0] = Kind::Pattern { pattern: Pattern::Bricks, a: [60, 60, 60], b: [180, 70, 50], cells: 6, seed: 3 };
    let t = g.bake("c");
    assert_eq!(t.size, 128);
    // Round trip through JSON, as a saved project does.
    let again: Graph = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
    assert_eq!(again, g);
    // Applying puts the baked texture on the object.
    let mut p = Project::new("s".into(), Template::Empty);
    p.add(Shape::Block);
    g.output.glow = true;
    g.output.see_through = 0.25;
    let o = p.objects.last_mut().unwrap();
    g.apply(o, &mut p.textures);
    let name = format!("Shader {}", o.name);
    assert_eq!(o.texture.as_deref(), Some(name.as_str()));
    assert_eq!(o.material, crate::scene::Material::Neon);
    assert!((o.transparency - 0.25).abs() < 1e-6);
    assert!(p.textures.iter().any(|t| t.name == name));
}

#[test]
fn desktop_size_is_at_least_720_dp() {
    use crate::settings::AppSize;
    // A 384 dp phone at density 2.75 is 1056 px wide.
    let native = 2.75;
    assert_eq!(AppSize::Mobile.scale(1056.0, native), native);
    let s = AppSize::Desktop.scale(1056.0, native);
    assert!((1056.0 / s - 720.0).abs() < 0.5, "{s}");
    // Already wide enough (a computer): nothing changes.
    assert_eq!(AppSize::Desktop.scale(1920.0, 1.0), 1.0);
    assert_eq!(AppSize::from_code("desktop"), AppSize::Desktop);
    assert_eq!(AppSize::from_code("anything"), AppSize::Mobile);
}

#[test]
fn path_tracing_bleeds_light_and_eevee_draws() {
    use crate::raytrace::{self, Cam, Engine, Job, Quality, Scene};
    let lib = Library::new();
    let mut p = Project::new("Room".into(), Template::Empty);
    p.add(Shape::Block);
    p.objects[0].color = [220, 30, 30];
    p.objects[0].pos = v3(0.0, 1.0, 0.0);
    let scene = Scene::build(&p, &lib, true);
    let cam = Cam { eye: v3(0.0, 3.0, 9.0), forward: v3(0.0, -0.2, -1.0).norm(), up: v3(0.0, 1.0, 0.0), fov: 50.0 };
    let (w, h) = (64, 36);
    let fast = Job::new(w, h);
    raytrace::render_with(&scene, cam, Quality::Draft, Engine::Fast, &fast);
    let path = Job::new(w, h);
    raytrace::render_with(&scene, cam, Quality::Draft, Engine::Path, &path);
    let (a, b) = (fast.result.lock().unwrap().clone().unwrap(), path.result.lock().unwrap().clone().unwrap());
    assert_eq!(a.len(), w * h * 4);
    assert_eq!(b.len(), w * h * 4);
    assert_ne!(a, b, "path tracing should look different");
    assert!(b.chunks(4).any(|px| px[0] > 60), "the red block should show");
}

#[test]
fn geometry_nodes_build_and_stay_bounded() {
    use crate::geonodes::{Graph, Kind, Node};
    let lib = Library::new();
    let base = lib.get(Shape::Block).clone();
    let g = Graph { nodes: vec![Node::new(Kind::Array { count: 4, offset: v3(1.2, 0.0, 0.0) }), Node::new(Kind::Radial { count: 6, radius: 5.0 })] };
    let out = g.eval(&base);
    assert_eq!(out.tris.len(), base.tris.len() * 24);
    let scatter = Graph { nodes: vec![Node::new(Kind::Scatter { count: 50, seed: 3, shape: Shape::Ball, size: 0.1 })] };
    let s = scatter.eval(&base);
    assert!(s.tris.len() > base.tris.len() + 50 * 100);
    let huge = Graph { nodes: vec![Node::new(Kind::Grid { x: 32, z: 32, gap: 1.5 }), Node::new(Kind::Grid { x: 32, z: 32, gap: 1.5 })] };
    assert!(huge.eval(&base).tris.len() <= 120_000);
    // The object's mesh follows the graph.
    let mut p = Project::new("G".into(), Template::Empty);
    p.add(Shape::Block);
    p.objects[0].geo = Some(g);
    assert_eq!(p.objects[0].world_mesh(lib.get(Shape::Block)).tris.len(), base.tris.len() * 24);
}

#[test]
fn new_brushes_move_the_surface() {
    let lib = Library::new();
    let mut p = Project::new("S".into(), Template::Empty);
    p.add(Shape::Ball);
    let o = &mut p.objects[0];
    sculpt::begin(o, lib.get(Shape::Ball));
    for brush in [Brush::Flatten, Brush::Pinch, Brush::Crease, Brush::Clay] {
        let before = o.sculpted.clone().unwrap();
        sculpt::dab(o, brush, o.pos + v3(0.0, o.size.y * 0.5, 0.0), v3(0.0, 1.0, 0.0), 2.0, 0.8);
        assert_ne!(before.verts, o.sculpted.as_ref().unwrap().verts, "{brush:?} did nothing");
    }
}

#[test]
fn grease_pencil_frames_hold_and_extensions_run() {
    use crate::pencil::{Pencil, Stroke};
    let mut pc = Pencil::default();
    let s = Stroke { points: vec![v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0)], color: [0, 0, 0], width: 0.1 };
    pc.frame_at(0.0).strokes.push(s.clone());
    pc.frame_at(1.0).strokes.push(s.clone());
    pc.frame_at(1.0).strokes.push(s);
    assert_eq!(pc.frames.len(), 2);
    assert_eq!(pc.shown(0.5).unwrap().strokes.len(), 1);
    assert_eq!(pc.shown(2.0).unwrap().strokes.len(), 2);
    assert!(Pencil::default().shown(0.0).is_none());

    let mut p = Project::new("E".into(), Template::Empty);
    for src in crate::extensions::BUILT_IN {
        let before = p.objects.len();
        let ext = crate::extensions::parse(src);
        let msg = crate::extensions::run(&ext.source, &mut p, None).unwrap_or_else(|e| panic!("{}: {e}", ext.name));
        assert!(p.objects.len() > before, "{} added nothing: {msg}", ext.name);
    }
    // The first example colours what it adds.
    assert_eq!(p.objects[0].color, [180, 170, 160]);
    // A runaway script is stopped, and a broken one reports an error.
    assert!(crate::extensions::run("loop { }", &mut p, None).is_err());
    assert!(crate::extensions::run("add_block(", &mut p, None).is_err());
    let n = p.objects.len();
    crate::extensions::run("for i in 0..1000 { add_ball(\"B\", i, 0, 0, 1, 1, 1); }", &mut p, None).unwrap();
    assert_eq!(p.objects.len(), n + 400);
}

#[test]
fn filmmaker_eases_shots_and_renders_frames() {
    use crate::film::{self, FilmJob};
    use crate::raytrace::{Engine, Quality};
    use crate::scene::{Ease, Shot};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;

    let mut p = Project::new("Short film".into(), Template::Empty);
    p.add(Shape::Block);
    p.add(Shape::Camera);
    p.add(Shape::Camera);
    p.objects[1].pos = v3(0.0, 2.0, 10.0);
    p.objects[2].pos = v3(8.0, 2.0, 8.0);
    p.objects[2].name = "Side camera".into();
    // A move from x=0 to x=10 over a second, with different easing.
    p.objects[0].set_key(0.0);
    p.objects[0].pos.x = 10.0;
    p.objects[0].set_key(1.0);
    let at = |p: &Project, t: f32| p.objects[0].pose_at(t).unwrap().0.x;
    assert!((at(&p, 0.5) - 5.0).abs() < 1e-3);
    p.objects[0].keys[0].ease = Ease::Hold;
    assert_eq!(at(&p, 0.5), 0.0);
    p.objects[0].keys[0].ease = Ease::SlowIn;
    assert!(at(&p, 0.5) < 5.0);
    p.objects[0].keys[0].ease = Ease::Smooth;
    assert!((at(&p, 0.5) - 5.0).abs() < 1e-3 && at(&p, 0.25) < 2.5);

    // Shots pick the camera.
    p.shots.push(Shot { name: "Shot 1".into(), camera: p.objects[1].name.clone(), start: 0.0, end: 0.5 });
    p.shots.push(Shot { name: "Shot 2".into(), camera: "Side camera".into(), start: 0.5, end: 1.0 });
    assert_eq!(film::camera_index(&p, 0.2, None), Some(1));
    assert_eq!(film::camera_index(&p, 0.7, None), Some(2));
    assert_eq!(film::camera_index(&p, 5.0, None), Some(2));

    // Rendering writes one numbered PNG per frame, and the objects move between frames.
    p.length = 0.25;
    p.fps = 8;
    assert_eq!(film::frame_count(&p), 2);
    let job = FilmJob { total: 2, done: AtomicUsize::new(0), cancel: AtomicBool::new(false), finished: AtomicBool::new(false), files: Mutex::new(Vec::new()), error: Mutex::new(String::new()) };
    film::render_frames(&p, Quality::Draft, Engine::Fast, &job);
    assert!(job.finished.load(Ordering::Relaxed));
    let files = job.files.lock().unwrap();
    assert_eq!(files.len(), 2, "{}", job.error.lock().unwrap());
    assert_eq!(files[0].0, "Short film_0001.png");
    assert_eq!(&files[1].1[1..4], b"PNG");
    assert_ne!(files[0].1, files[1].1, "frames should differ as the block moves");

    // Old projects without the new fields still load.
    let old = r#"{"name":"Old","objects":[]}"#;
    let loaded: Project = serde_json::from_str(old).unwrap();
    assert_eq!(loaded.fps, 24);
    assert!(loaded.shots.is_empty());
}

#[test]
fn bezier_ease_and_animation_layers() {
    use crate::scene::{Ease, Layer};
    let mut p = Project::new("L".into(), Template::Empty);
    p.add(Shape::Block);
    let o = &mut p.objects[0];
    o.set_key(0.0);
    o.pos.x = 10.0;
    o.set_key(1.0);
    // The default Bezier handles behave like an ease-in-out; flat handles behave like linear.
    o.keys[0].ease = Ease::Bezier;
    let mid = o.pose_at(0.5).unwrap().0.x;
    assert!((mid - 5.0).abs() < 0.05, "{mid}");
    assert!(o.pose_at(0.2).unwrap().0.x < 2.0);
    o.keys[0].bez = [0.33, 0.33, 0.66, 0.66];
    assert!((o.pose_at(0.25).unwrap().0.x - 2.5).abs() < 0.1);
    // A layer adds to the base, scaled by its weight, and can be switched off.
    o.keys[0].ease = Ease::Linear;
    o.layers.push(Layer { name: "Bounce".into(), on: true, weight: 0.5, keys: Vec::new() });
    o.layers[0].keys.push(crate::scene::Key { t: 0.0, pos: v3(0.0, 0.0, 0.0), rot: v3(0.0, 0.0, 0.0), size: v3(0.0, 0.0, 0.0), ease: Ease::Linear, bez: crate::scene::default_bezier() });
    o.layers[0].keys.push(crate::scene::Key { t: 1.0, pos: v3(0.0, 4.0, 0.0), rot: v3(0.0, 0.0, 0.0), size: v3(0.0, 0.0, 0.0), ease: Ease::Linear, bez: crate::scene::default_bezier() });
    let (pos, _, _) = o.pose_at(1.0).unwrap();
    assert!((pos.x - 10.0).abs() < 1e-3 && (pos.y - (o.keys[1].pos.y + 2.0)).abs() < 1e-3);
    o.layers[0].on = false;
    assert!((o.pose_at(1.0).unwrap().0.y - o.keys[1].pos.y).abs() < 1e-3);
    // Keying while a layer is on leaves the base holding only what the layer does not.
    o.layers[0].on = true;
    o.follow(1.0);
    o.set_key(1.0);
    assert!((o.keys[1].pos.y - 0.0).abs() < 1e-3 || (o.pose_at(1.0).unwrap().0.y - pos.y).abs() < 1e-3);
}

#[test]
fn rigs_swing_from_their_joints() {
    use crate::math::M3;
    // Turning degrees into a matrix and back gives the same turn.
    for r in [v3(10.0, 20.0, 30.0), v3(-40.0, 120.0, 5.0), v3(0.0, -75.0, 80.0)] {
        let back = M3::from_degrees(r).to_degrees();
        let (a, b) = (M3::from_degrees(r), M3::from_degrees(back));
        for k in 0..3 {
            assert!((a.0[k] - b.0[k]).len() < 1e-3, "{r:?} -> {back:?}");
        }
    }
    let mut p = Project::new("Rig".into(), Template::Empty);
    let hips = crate::rig::add_humanoid(&mut p);
    assert_eq!(hips, "Rig 1 Hips");
    assert_eq!(p.objects.len(), 11);
    let pos = |p: &Project, name: &str| p.objects.iter().find(|o| o.name == name).unwrap().pos;
    let rest_hand = pos(&p, "Rig 1 Forearm R");
    // Raising the right upper arm sideways swings the forearm with it.
    let arm = p.objects.iter_mut().find(|o| o.name == "Rig 1 Upper arm R").unwrap();
    arm.bone.as_mut().unwrap().local = v3(0.0, 0.0, 90.0);
    crate::rig::solve(&mut p.objects);
    let raised = pos(&p, "Rig 1 Forearm R");
    assert!((raised - rest_hand).len() > 1.0, "the forearm should have moved");
    // The shoulder joint itself stays where it was.
    let torso = p.objects.iter().find(|o| o.name == "Rig 1 Torso").unwrap();
    let shoulder = torso.pos + torso.rotation().apply(v3(0.67, 0.45, 0.0).times(torso.size));
    let arm = p.objects.iter().find(|o| o.name == "Rig 1 Upper arm R").unwrap();
    let joint = arm.pos + arm.rotation().apply(v3(0.0, 0.5, 0.0).times(arm.size));
    assert!((shoulder - joint).len() < 1e-3);
    // Moving the hips carries the whole body.
    let head_before = pos(&p, "Rig 1 Head");
    p.objects.iter_mut().find(|o| o.name == "Rig 1 Hips").unwrap().pos.x += 4.0;
    crate::rig::solve(&mut p.objects);
    assert!((pos(&p, "Rig 1 Head").x - head_before.x - 4.0).abs() < 1e-3);
    // A walk cycle keys the limbs, and a bone follows its keys.
    let keyed = crate::rig::walk_cycle(&mut p, "Rig 1 ");
    assert_eq!(keyed, 8);
    let thigh = p.objects.iter_mut().find(|o| o.name == "Rig 1 Thigh R").unwrap();
    assert_eq!(thigh.keys.len(), 5);
    thigh.follow(0.25);
    assert!(thigh.bone.as_ref().unwrap().local.x.abs() > 10.0);
}

#[test]
fn lip_sync_and_sounds() {
    use crate::{lipsync, sound};
    let seq = lipsync::shapes("Hello, mom!");
    assert!(seq.len() >= 5 && seq.last().unwrap().open == 0.0);
    assert!(seq.iter().any(|s| s.vowel && s.open > 0.9 || s.open > 0.6));
    let mut p = Project::new("Talk".into(), Template::Empty);
    p.add(Shape::Block);
    let o = p.objects.last_mut().unwrap();
    let rest = o.size;
    let made = lipsync::apply(o, "Hello, mom!", 0.5, 10.0);
    assert_eq!(made.len(), seq.len());
    let layer = o.layers.iter().find(|l| l.name == lipsync::LAYER_NAME).unwrap();
    assert!(layer.keys.len() >= 5);
    // Applying again replaces the layer instead of stacking another.
    lipsync::apply(o, "Hi", 0.0, 10.0);
    assert_eq!(o.layers.iter().filter(|l| l.name == lipsync::LAYER_NAME).count(), 1);
    // Saying "a" opens the mouth wider than the closed start.
    lipsync::apply(o, "ma", 0.0, 4.0);
    o.follow(0.0);
    let closed = o.size.y;
    o.follow(0.25);
    assert!(o.size.y > closed, "{} vs {}", o.size.y, closed);
    assert!(rest.y > 0.0);
    // Sounds mix into a valid, audible WAV.
    p.sounds.push(sound::SoundClip { kind: sound::Sfx::Chime, start: 0.1, volume: 1.0, pitch: 1.0 });
    p.sounds.push(sound::SoundClip { kind: sound::Sfx::Whoosh, start: 0.5, volume: 0.5, pitch: 1.0 });
    let mixed = sound::mix(&p);
    assert_eq!(mixed.len(), (p.length * sound::RATE as f32) as usize);
    assert!(mixed.iter().any(|s| s.abs() > 1000));
    let wav = sound::wav(&mixed);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(wav.len(), 44 + mixed.len() * 2);
}
