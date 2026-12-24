//! The little project that these tests work with, and somebody who works.

use authoring::{Batch, Editor};
use gpu::{Backend, Gpu, Settings};
use scenes::Picture;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use studio::document::Saving;
use studio::harness::Harness;
use studio::prefs::Prefs;

/// A new place for files, below the folder that Cargo has for that.
pub fn folder(name: &str) -> PathBuf {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}-{time}", std::process::id()))
}

pub fn batch(edits: Value) -> Batch {
    serde_json::from_value(json!({"version":0,"label":"Work","edits":edits})).unwrap()
}

/// A small bay with a model, an image, materials, a template with two instances, and lamps.
pub fn bay(name: &str) -> Editor {
    let mut e = Editor::create(&folder(name), "Bay").unwrap();
    let points: Vec<u8> = [[0f32, 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]]
        .concat()
        .iter()
        .flat_map(|f| f.to_le_bytes())
        .collect();
    let triangles: Vec<u8> = [0u16, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3].iter().flat_map(|n| n.to_le_bytes()).collect();
    std::fs::write(e.root().join("rock.bin"), [points, triangles].concat()).unwrap();
    let rock = json!({
        "asset":{"version":"2.0"},"buffers":[{"uri":"rock.bin","byteLength":72}],
        "bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":24}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":12,"type":"SCALAR"}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}],"nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0
    });
    std::fs::write(e.root().join("rock.gltf"), rock.to_string()).unwrap();
    let mut pixels = Picture { width: 16, height: 16, pixels: vec![255; 1024] };
    for (n, p) in pixels.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p[0] = if n / 4 % 2 == 0 { 40 } else { 220 };
    }
    pixels.save(&e.root().join("stripes.png")).unwrap();
    let edits = json!([
        {"op":"scene","id":"1","name":"Bay"},{"op":"import","id":"2","name":"Rock","source":"rock.gltf"},
        {"op":"import","id":"3","name":"Stripes","source":"stripes.png"},
        {"op":"material","id":"4","name":"Paint","paint":{"colour":"#cc7744","roughness":0.6}},
        {"op":"material","id":"5","name":"Cloth","paint":{"texture":"3"}},
        {"op":"prefab","id":"6","name":"Buoy"},
        {"op":"create","id":"7","scene":"6","name":"Float","parts":{"visual":{"shape":"ball","material":"4"}}},
        {"op":"create","id":"8","scene":"6","parent":"7","name":"Light","transform":{"position":[0,1,0]},"parts":{"visual":{"shape":"cone"},"lamp":{"light":[4,3,1],"reach":6}}},
        {"op":"create","id":"10","scene":"1","name":"Ground","transform":{"position":[0,-0.5,0],"scale":[20,1,20]},"parts":{"visual":{"colour":"#7a8b6a"},"body":{}}},
        {"op":"create","id":"11","scene":"1","name":"Pier","transform":{"position":[-2,0.5,1],"rotation":[0,20,0]}},
        {"op":"create","id":"12","scene":"1","parent":"11","name":"Deck","transform":{"position":[0,0.2,0],"scale":[3,0.3,1.4]},"parts":{"visual":{"material":"5"}}},
        {"op":"create","id":"13","scene":"1","parent":"12","name":"Stone","transform":{"position":[0.2,0.6,0],"scale":[0.3,3,0.7]},"parts":{"visual":{"mesh":"2"}}},
        {"op":"instantiate","id":"14","scene":"1","parent":"11","name":"North","prefab":"6","transform":{"position":[3,0.4,-1]}},
        {"op":"instantiate","id":"15","scene":"1","name":"South","prefab":"6","transform":{"position":[2,0.4,3],"rotation":[0,45,10]}},
        {"op":"override","id":"15","child":"7","values":{"visual":{"shape":"capsule","colour":"#ddeeff"}}},
        {"op":"create","id":"16","scene":"1","name":"Lantern","transform":{"position":[0,2.5,0]},"parts":{"lamp":{"light":[3,4,6],"reach":9}}},
    ]);
    e.apply(batch(edits), true).unwrap();
    e.save().unwrap();
    e
}

/// All tests draw with the same device, because WARP does not like many of them in one program.
pub fn card(backend: Backend) -> Arc<Gpu> {
    static OPEN: Mutex<Vec<(Backend, Arc<Gpu>)>> = Mutex::new(Vec::new());
    let mut open = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, gpu)) = open.iter().find(|(b, _)| *b == backend) {
        return gpu.clone();
    }
    let gpu = Arc::new(Gpu::open(&Settings { texture_groups: 32, ..Settings::new(backend) }).unwrap());
    open.push((backend, gpu.clone()));
    gpu
}

pub const SIZE: (u32, u32) = (1100, 820);

/// Somebody in front of Studio, with a project if there is one. Most of these tests are about what gets into the project,
/// and nobody waits for pictures there.
pub fn somebody(project: Option<&Path>) -> Harness {
    // Low enough for every row and every tile of the little project.
    let prefs = Prefs { split: 0.42, ..Prefs::default() };
    let mut hands = Harness::new(card(Backend::Warp), SIZE, 1.0, prefs).unwrap();
    hands.blind = true;
    match project {
        Some(root) => hands.open(root).unwrap(),
        None => hands.settle().unwrap(),
    }
    hands
}

/// Waits until everything is on the disk, and reads it there.
pub fn saved(hands: &mut Harness) -> Vec<u8> {
    hands.until("everything is saved", |s| s.app.work().unwrap().doc.saving == Saving::Saved).unwrap();
    let editor = hands.work().doc.editor();
    let bytes = std::fs::read(editor.root().join("project.json")).unwrap();
    assert!(bytes == editor.bytes().unwrap(), "the file is not what Studio shows");
    bytes
}

/// What the notices say, one after the other.
pub fn said(hands: &Harness) -> String {
    let all: Vec<String> = hands.studio.app.host.notices.iter().map(|n| format!("{} {}", n.text, n.more)).collect();
    all.join(" | ")
}
