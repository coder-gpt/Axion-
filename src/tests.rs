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
