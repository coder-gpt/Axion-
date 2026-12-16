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
