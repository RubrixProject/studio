//! A long reversible edit sequence, plus the failure boundaries of a real document.
#![allow(clippy::unwrap_used)]
use authoring::{Batch, Editor, Id, storage, world};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

fn project(tag: &str) -> Editor {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "{tag}-{}-{:?}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    Editor::create(&dir, "Test island").unwrap()
}
fn batch(edits: Value) -> Batch {
    serde_json::from_value(json!({"version":0,"label":"Work","edits":edits})).unwrap()
}

#[test]
fn a_thousand_edits_restore_exact_source_and_replay() {
    let mut e = project("history");
    e.apply(batch(json!([{"op":"scene","name":"Bay"},{"op":"grid","scene":"1","name":"Pier","counts":[8,1,6],"step":[2,0,2],"parts":{"visual":{}}}])),false).unwrap();
    let first = e.bytes().unwrap();
    let mut seed = 73u64;
    let began = Instant::now();
    for i in 0..1000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let id = (2 + (seed >> 32) % 48).to_string();
        let change = match seed % 4 {
            0 => json!({"op":"rename","id":id,"name":format!("Stone {i}")}),
            1 => json!({"op":"translate","ids":[id],"offset":[0.25,0,0]}),
            2 => json!({"op":"property","id":id,"key":"visits","value":i}),
            _ => json!({"op":"transform","id":id,"values":{"rotation":[0,i+1,0]}}),
        };
        let delta = e.apply(batch(json!([change])), false).unwrap();
        assert_eq!(delta.records.len(), 1);
    }
    let final_bytes = e.bytes().unwrap();
    let edits = began.elapsed();
    let now = Instant::now();
    for _ in 0..1000 {
        e.undo().unwrap();
    }
    let undo = now.elapsed();
    assert_eq!(first, e.bytes().unwrap());
    assert_ne!(first, final_bytes);
    let now = Instant::now();
    for _ in 0..1000 {
        e.redo().unwrap();
    }
    println!("1000 edits {edits:?}, undo {undo:?}, redo {:?}", now.elapsed());
    assert_eq!(final_bytes, e.bytes().unwrap());
    std::fs::remove_dir_all(e.root()).unwrap();
}

#[test]
fn scene_links_instances_failed_batch_and_concurrent_save() {
    let mut e = project("scene");
    e.apply(batch(json!([
        {"op":"scene","name":"Bay"},
        {"op":"create","scene":"1","name":"Bridge","transform":{"position":[1,1,2],"rotation":[0,90,0]}},
        {"op":"create","scene":"1","name":"Top","parent":"2","transform":{"position":[1,0,0]},"parts":{"visual":{},"body":{}}},
        {"op":"property","id":"2","key":"tip","value":{"link":"3"}},
        {"op":"duplicate","source":"2","name":"Twin"},
        {"op":"capture","source":"2","name":"Span"},
        {"op":"instantiate","scene":"1","name":"Another","prefab":"6"},
        {"op":"override","id":"9","child":"8","values":{"visual":{"colour":"#33ff55"}}}
    ])),false).unwrap();
    assert_eq!(e.inspect(Id(4)).unwrap()["record"]["properties"]["tip"]["link"], "5");
    let at = world(e.project(), Id(3)).unwrap().position;
    assert!((at.z - 1.).abs() < 0.0001);
    e.save().unwrap();
    let before = e.bytes().unwrap();
    let first = e.build(Id(1)).unwrap();
    assert_eq!((first.solids, first.objects), (3, 3));
    let mut reopened = Editor::open(e.root()).unwrap();
    assert_eq!(first.hash, reopened.build(Id(1)).unwrap().hash);
    for invalid in [
        json!({"op":"parent","id":"2","parent":"3"}),
        json!({"op":"delete","id":"3"}),
        json!({"op":"delete","id":"6"}),
        json!({"op":"set","id":"3","parts":{"visual":{"mesh":"9000"}}}),
    ] {
        assert!(e.apply(batch(json!([{"op":"rename","id":"3","name":"Changed"},invalid])), false).is_err());
        assert_eq!(e.bytes().unwrap(), before);
    }
    e.apply(batch(json!([{"op":"parent","id":"3","keep_world":true}])), false).unwrap();
    assert!(at.distance(world(e.project(), Id(3)).unwrap().position) < 0.0001);
    e.save().unwrap();
    assert!(reopened.save().is_err());
    let mut next = Editor::open(e.root()).unwrap();
    next.undo().unwrap();
    next.save().unwrap();
    assert_eq!(Editor::open(e.root()).unwrap().bytes().unwrap(), before);
    assert!(storage::relative("../outside.png").is_err());
    assert!(storage::relative("models/CON.png").is_err());
    let bad = String::from_utf8(before).unwrap().replacen("\"version\": 0", "\"version\": 99", 1);
    storage::write(e.root(), "project.json", bad.as_bytes()).unwrap();
    assert!(Editor::open(e.root()).is_err());
    std::fs::remove_dir_all(e.root()).unwrap();
}

#[test]
fn external_buffers_are_checked_and_reimport_keeps_references() {
    let mut e = project("mesh");
    let file = e.root().join("hull.gltf");
    let bin = e.root().join("hull.bin");
    let source = json!({
        "asset":{"version":"2.0"},"buffers":[{"uri":"hull.bin","byteLength":36}],
        "bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"nodes":[{"mesh":0}],
        "scenes":[{"nodes":[0]}],"scene":0
    });
    let triangle = |size: f32| [0., 0., 0., 1., 0., 0., 0., size, 0.].map(f32::to_le_bytes).concat();
    std::fs::write(&file, source.to_string()).unwrap();
    std::fs::write(&bin, triangle(1.)).unwrap();
    let setup = batch(json!([
        {"op":"scene","name":"One"},{"op":"import","name":"Hull","source":"hull.gltf"},
        {"op":"create","name":"Sail","scene":"1","parts":{"visual":{"mesh":"2"}}}
    ]));
    assert!(e.apply(setup.clone(), false).is_err());
    assert!(e.project().records.is_empty());
    e.apply(setup, true).unwrap();
    let before = e.bytes().unwrap();
    let old = e.build(Id(1)).unwrap().hash;
    let refresh = batch(json!([{"op":"reimport","id":"2"}]));
    e.apply(refresh.clone(), true).unwrap();
    assert_eq!(old, e.build(Id(1)).unwrap().hash);
    std::fs::remove_file(&bin).unwrap();
    assert!(e.validate_sources().unwrap_err().contains("hull.bin"));
    assert!(e.apply(refresh.clone(), true).is_err());
    assert_eq!(before, e.bytes().unwrap());
    std::fs::write(bin, triangle(2.)).unwrap();
    assert!(e.validate_sources().unwrap_err().contains("changed"));
    e.apply(refresh, true).unwrap();
    assert_ne!(old, e.build(Id(1)).unwrap().hash);
    assert_eq!(e.inspect(Id(3)).unwrap()["record"]["parts"]["visual"]["mesh"], "2");
    std::fs::remove_dir_all(e.root()).unwrap();
}

#[test]
fn a_drag_that_somebody_cancels_leaves_nothing_behind() {
    let mut e = project("drag");
    e.apply(batch(json!([
        {"op":"scene","name":"Bay"},
        {"op":"create","scene":"1","name":"Boat","transform":{"position":[1.1,2.2,3.3],"rotation":[10.1,20.2,30.3],"scale":[1.7,1.3,0.9]}},
        {"op":"create","scene":"1","name":"Mast","parent":"2","transform":{"position":[0.1,1.3,0.7],"rotation":[5.5,0,12.7]},"parts":{"visual":{}}},
    ])),false).unwrap();
    let before = e.bytes().unwrap();
    for step in 1..50 {
        let tried = e
            .try_out(batch(json!([
                {"op":"transform","id":"3","values":{"position":[step,5,5]},"world":true},
                {"op":"duplicate","source":"2","name":"Another"},
            ])))
            .unwrap();
        assert_eq!(e.project().records.len(), 5);
        assert_eq!(e.children(Id(1)).len(), 2);
        e.take_back(&tried);
        assert_eq!(e.bytes().unwrap(), before);
        assert_eq!(e.children(Id(1)).len(), 1);
    }
    assert!(e.try_out(batch(json!([{"op":"delete","id":"3"},{"op":"rename","id":"9","name":"No"}]))).is_err());
    assert_eq!((e.bytes().unwrap(), e.history().undo.len(), e.unsaved()), (before, 1, 1));

    // Moving something in the world changes no digit of its rotation and its size.
    e.apply(batch(json!([{"op":"transform","id":"3","values":{"position":[4,5,6]},"world":true}])), false).unwrap();
    let mast = e.inspect(Id(3)).unwrap();
    assert_eq!(mast["record"]["transform"]["rotation"], json!([5.5, 0., 12.7]));
    assert_eq!(mast["record"]["transform"]["scale"], json!([1., 1., 1.]));
    assert!(world(e.project(), Id(3)).unwrap().position.distance([4., 5., 6.].into()) < 1e-5);
    std::fs::remove_dir_all(e.root()).unwrap();
}

#[test]
fn files_from_elsewhere_come_with_everything_they_need() {
    let e = project("bring");
    let outside = e.root().with_extension("outside");
    std::fs::create_dir_all(outside.join("textures")).unwrap();
    let scene = |bin: &str| {
        json!({"buffers":[{"uri":bin}],"images":[{"uri":"textures/old%20wood.png"},{"uri":"data:,x"}]}).to_string()
    };
    std::fs::write(outside.join("Crate.gltf"), scene("crate.bin")).unwrap();
    std::fs::write(outside.join("crate.bin"), [1, 2, 3]).unwrap();
    std::fs::write(outside.join("textures/old wood.png"), [4]).unwrap();
    let bring = |name: &str| storage::bring_in(e.root(), &outside.join(name)).map(|(source, _)| source);
    assert_eq!(bring("Crate.gltf").unwrap(), "assets/Crate/Crate.gltf");
    assert_eq!(storage::read(e.root(), "assets/Crate/textures/old wood.png", 9).unwrap(), [4]);
    // The same again needs no second copy. Something else with the same name replaces nothing.
    assert_eq!(bring("Crate.gltf").unwrap(), "assets/Crate/Crate.gltf");
    std::fs::write(outside.join("crate.bin"), [9]).unwrap();
    assert_eq!(bring("Crate.gltf").unwrap(), "assets/Crate-2/Crate.gltf");
    assert_eq!(storage::read(e.root(), "assets/Crate/crate.bin", 9).unwrap(), [1, 2, 3]);
    assert_eq!(bring("textures/old wood.png").unwrap(), "assets/old wood.png");
    // What is in the project already stays where it is.
    let inside = e.root().join("assets/old wood.png");
    assert_eq!(storage::bring_in(e.root(), &inside).unwrap(), ("assets/old wood.png".to_owned(), Vec::new()));
    std::fs::write(outside.join("Crate.gltf"), scene("../secret.bin")).unwrap();
    assert!(bring("Crate.gltf").unwrap_err().contains("invalid project path"));
    std::fs::write(outside.join("Crate.gltf"), scene("missing.bin")).unwrap();
    assert!(bring("Crate.gltf").unwrap_err().contains("missing.bin"));
    // What cannot be read leaves nothing behind, and takes nothing away that was there before.
    std::fs::write(outside.join("Crate.gltf"), scene("crate.bin")).unwrap();
    std::fs::write(outside.join("crate.bin"), [5]).unwrap();
    for (file, there) in [("Crate.gltf", "Crate-3"), ("crate.bin", "crate.bin"), ("textures/old wood.png", "")] {
        assert!(storage::import_from(e.root(), &outside.join(file)).is_err());
        assert!(there.is_empty() || !e.root().join("assets").join(there).exists(), "{file}");
    }
    assert!(storage::import_from(e.root(), &inside).is_err());
    assert!(inside.is_file() && e.root().join("assets/Crate-2/textures/old wood.png").is_file());
    std::fs::remove_dir_all(outside).unwrap();
    std::fs::remove_dir_all(e.root()).unwrap();
}
