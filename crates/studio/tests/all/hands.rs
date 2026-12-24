//! Somebody works in Studio with the mouse and the keys, and what they did gets into the project.

use crate::bay::{SIZE, bay, folder, said, saved, somebody};
use authoring::{Editor, Id, Record};
use egui::{Pos2, vec2};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use studio::camera::View;
use studio::harness::{Harness, inside};
use studio::stage::Target;
use studio::studio::Studio;
use window::tool::Button;

fn steps(hands: &mut Harness) -> usize {
    hands.work().doc.editor().history().undo.len()
}
fn last_label(hands: &mut Harness) -> String {
    let editor = hands.work().doc.editor();
    editor.history().undo.last().unwrap().label(editor.root()).unwrap()
}
/// The place of an object, or what else its record says.
fn record(hands: &mut Harness, id: u64) -> Value {
    serde_json::to_value(hands.work().doc.node(Id(id)).unwrap()).unwrap()
}
fn chosen(hands: &mut Harness) -> Vec<u64> {
    hands.work().doc.choice().objects.iter().map(|t| t.object.0).collect()
}
/// One of the three numbers in a row of the properties.
fn number(hands: &Harness, row: &str, n: usize) -> Pos2 {
    inside(hands.place(row).unwrap(), (n as f32 + 0.5) / 3.0, 0.5)
}
fn middle(hands: &Harness, name: &str) -> Pos2 {
    hands.place(name).unwrap().center()
}
/// Where a place of the world is in the window.
fn seen(hands: &mut Harness, place: Vec3) -> Pos2 {
    View { eye: hands.work().view.eye, rect: hands.world() }.project(place).unwrap()
}

#[test]
fn a_drag_is_one_step_and_escape_leaves_nothing_behind() {
    let root = bay("drag").root().to_owned();
    let mut hands = somebody(Some(&root));
    let before = saved(&mut hands);
    let count = steps(&mut hands);
    hands.click("Ground").unwrap();
    hands.click("South").unwrap();
    hands.settle().unwrap();
    assert_eq!(chosen(&mut hands), [15]);
    let old = record(&mut hands, 15)["transform"].clone();

    // While somebody drags, the world shows it, and the project does not know anything yet.
    let arrow = middle(&hands, "Arrow x");
    let revision = hands.work().doc.editor().revision().map(str::to_owned);
    hands.point(arrow).frame().unwrap();
    hands.button(Button::Left, true).frame().unwrap();
    let shown = |hands: &mut Harness| hands.work().stage().frame(Id(15)).unwrap().position;
    let from = shown(&mut hands);
    hands.glide(arrow + vec2(60.0, 0.0), 12).unwrap();
    let there = shown(&mut hands);
    assert!(there.x - from.x > 0.4 && (there.y, there.z) == (from.y, from.z), "{from} became {there}");
    assert!(hands.work().doc.is_trying());
    assert_eq!(steps(&mut hands), count);

    // Somebody changes their mind.
    hands.key("Escape").unwrap();
    hands.button(Button::Left, false).frames(3).unwrap();
    assert_eq!((shown(&mut hands), steps(&mut hands)), (from, count));
    assert_eq!((chosen(&mut hands), hands.work().doc.is_trying()), (vec![15], false));
    assert_eq!(hands.work().doc.editor().revision(), revision.as_deref());
    assert!(saved(&mut hands) == before);

    // And now they mean it. Every step of the pointer together is one step in the history.
    hands.drag(arrow, arrow + vec2(60.0, 0.0), 12).unwrap();
    assert_eq!((steps(&mut hands), last_label(&mut hands).as_str()), (count + 1, "Move South"));
    let new = record(&mut hands, 15)["transform"].clone();
    let x = new["position"][0].as_f64().unwrap();
    assert_eq!(x, f64::from(there.x));
    // Half a metre is the step that is set, and the others stay as they were.
    assert_eq!(x * 2.0, (x * 2.0).round());
    assert_eq!((&new["position"][1], &new["position"][2]), (&old["position"][1], &old["position"][2]));
    assert_eq!(new["rotation"], old["rotation"]);
    let after = saved(&mut hands);
    assert!(after != before);

    // The square in the middle takes it along and does not change its size.
    let square = middle(&hands, "Middle");
    hands.drag(square, square + vec2(-70.0, 25.0), 9).unwrap();
    let moved = record(&mut hands, 15)["transform"].clone();
    assert!(moved["position"] != new["position"] && moved["scale"] == new["scale"], "{moved}");
    assert_eq!(steps(&mut hands), count + 2);

    // A click on a handle without moving is no change.
    let ring = {
        hands.key("E").unwrap();
        middle(&hands, "Ring y")
    };
    hands.click_at(ring, Button::Left).unwrap();
    assert_eq!(steps(&mut hands), count + 2);
    hands.drag(ring, ring + vec2(40.0, -6.0), 8).unwrap();
    let turned = record(&mut hands, 15)["transform"].clone();
    assert!(turned["rotation"] != moved["rotation"] && turned["position"] == moved["position"], "{turned}");
    hands.key("R").unwrap();
    let side = middle(&hands, "Side y+");
    hands.drag(side, side + vec2(0.0, -40.0), 8).unwrap();
    assert!(record(&mut hands, 15)["transform"]["scale"] != moved["scale"]);
    assert_eq!((steps(&mut hands), last_label(&mut hands).as_str()), (count + 4, "Resize South"));

    // The way back has the same places, and what was chosen is chosen again.
    hands.click("Ground").unwrap();
    for _ in 0..3 {
        hands.key("Ctrl+Z").unwrap();
    }
    assert!(saved(&mut hands) == after);
    assert_eq!(chosen(&mut hands), [15]);
    hands.key("Ctrl+Z").unwrap();
    assert!(saved(&mut hands) == before);
    hands.key("Ctrl+Y").unwrap();
    assert!(saved(&mut hands) == after);
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

/// The command line tool as it is now. Cargo only builds what belongs to the crate that is tested.
fn kit() -> PathBuf {
    let studio = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut cargo = Command::new("cargo");
    cargo.args(["build", "--quiet", "--workspace", "--bin", "kit"]).current_dir(studio);
    for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("CARGO_PKG_")) {
        cargo.env_remove(name);
    }
    let done = cargo.output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    Path::new(env!("CARGO_BIN_EXE_rubrix-studio")).with_file_name(format!("kit{}", std::env::consts::EXE_SUFFIX))
}

/// Does each batch in a project the way an agent does: one call after the other to a server that keeps running.
fn like_an_agent(kit: &Path, project: &Path, batches: &[Value]) {
    let mut server = Command::new(kit)
        .arg(project)
        .args(["mcp", "--allow", "edit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut lines = BufReader::new(server.stdout.take().unwrap()).lines();
    let mut ask = |id: usize, method: &str, params: Value| {
        writeln!(input, "{}", json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).unwrap();
        let answer: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(answer["id"], id);
        answer["result"].clone()
    };
    let who = json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}});
    assert!(ask(1, "initialize", who)["capabilities"]["tools"].is_object());
    for (n, batch) in batches.iter().enumerate() {
        let answer = ask(n + 2, "tools/call", json!({"name":"run","arguments":{"request":batch}}));
        assert!(answer["structuredContent"]["changed"].as_u64().is_some_and(|n| n > 0), "{batch}: {answer}");
    }
    drop(input);
    assert!(server.wait().unwrap().success());
}

#[test]
fn hands_and_commands_and_agents_write_the_same_file() {
    let roots = ["hands", "commands", "agent"].map(|name| bay(name).root().to_owned());
    let start = roots.each_ref().map(|root| std::fs::read(root.join("project.json")).unwrap());
    assert!(start[0] == start[1] && start[1] == start[2]);
    let mut hands = somebody(Some(&roots[0]));
    let mut all: Vec<Value> = Vec::new();
    let mut same = |edits: Value| all.push(json!({"version":0,"label":"The same","edits":edits}));
    let place = |hands: &mut Harness, id: u64| record(hands, id)["transform"].clone();

    // Something new, by a click in the library. Its place is in the middle of what can be seen.
    hands.click("Add a wedge").unwrap();
    let [ramp] = chosen(&mut hands)[..] else { panic!("nothing new is chosen") };
    let at = place(&mut hands, ramp)["position"].clone();
    same(json!([{"op":"create","name":"Wedge","scene":"1","transform":{"position":at},
        "parts":{"visual":{"shape":"wedge","colour":"#c9c4ba"},"body":{"shape":"wedge"}}}]));

    // Numbers and a name by hand.
    hands.enter_at(number(&hands, "Position", 0), "4").unwrap();
    hands.enter_at(number(&hands, "Position", 2), "-(1 + 1.5) * 2").unwrap();
    hands.enter_at(number(&hands, "Size", 0), "*3").unwrap();
    same(json!([{"op":"transform","id":ramp.to_string(),"values":{"position":[4, at[1], at[2]]}}]));
    same(json!([{"op":"transform","id":ramp.to_string(),"values":{"position":[4, at[1], -5]}}]));
    same(json!([{"op":"transform","id":ramp.to_string(),"values":{"scale":[3, 1, 1]}}]));
    hands.key("F2").unwrap();
    hands.key("Ctrl+A").unwrap();
    hands.write("Ramp").unwrap();
    hands.key("Enter").unwrap();
    same(json!([{"op":"rename","id":ramp.to_string(),"name":"Ramp"}]));

    // Two things turn together around their middle.
    hands.click("Lantern").unwrap();
    hands.hold(false, true, false).click("Ramp").unwrap();
    hands.hold(false, false, false).key("E").unwrap();
    assert_eq!(chosen(&mut hands), [16, ramp]);
    let ring = middle(&hands, "Ring y");
    hands.drag(ring, ring + vec2(50.0, -10.0), 10).unwrap();
    let turned = [16, ramp].map(|id| (id, place(&mut hands, id)));
    assert!(turned[1].1["rotation"] != json!([0.0, 0.0, 0.0]) && turned[0].1["position"][0] != 0.0, "{turned:?}");
    let values = |v: &Value| json!({"position":v["position"],"rotation":v["rotation"],"scale":v["scale"]});
    same(json!(turned.each_ref().map(|(id, v)| json!({"op":"transform","id":id.to_string(),"values":values(v)}))));

    // A group, a copy of it, and the copy somewhere else.
    hands.key("Ctrl+G").unwrap();
    let [group] = chosen(&mut hands)[..] else { panic!("there is no group") };
    let foot = place(&mut hands, group)["position"].clone();
    let back = [0, 1, 2].map(|n| -foot[n].as_f64().unwrap());
    same(json!([
        {"op":"group","id":group.to_string(),"name":"Group","ids":["16", ramp.to_string()]},
        {"op":"transform","id":group.to_string(),"values":{"position":foot}},
        {"op":"translate","ids":["16", ramp.to_string()],"offset":back},
    ]));
    hands.key("Ctrl+D").unwrap();
    let [copy] = chosen(&mut hands)[..] else { panic!("there is no copy") };
    same(json!([{"op":"duplicate","source":group.to_string(),"name":"Group 2"}]));
    hands.key("W").unwrap();
    let arrow = middle(&hands, "Arrow z");
    hands.drag(arrow, arrow + vec2(-40.0, 40.0), 10).unwrap();
    let there = place(&mut hands, copy)["position"].clone();
    assert!(there != foot);
    same(json!([{"op":"transform","id":copy.to_string(),"values":{"position":there}}]));

    // A row onto another one, and a material onto what is seen in the world.
    hands.drag(middle(&hands, "South"), middle(&hands, "Group 2"), 12).unwrap();
    same(json!([{"op":"parent","id":"15","parent":copy.to_string(),"keep_world":true}]));
    hands.key("Escape").unwrap();
    let floor = seen(&mut hands, vec3(-6.0, 0.0, 5.0));
    hands.drag(middle(&hands, "Cloth"), floor, 12).unwrap();
    same(json!([{"op":"set","id":"10","parts":{"visual":{"colour":"#7a8b6a","material":"5"}}}]));

    // A step that somebody takes back leaves nothing in the file.
    let count = steps(&mut hands);
    hands.click("Add a ball").unwrap();
    hands.key("Ctrl+Z").unwrap();
    hands.click("Pier").unwrap();
    hands.key("ArrowRight").unwrap();
    hands.click("Deck").unwrap();
    hands.key("ArrowRight").unwrap();
    hands.click("Stone").unwrap();
    hands.key("Delete").unwrap();
    same(json!([{"op":"delete","id":"13"}]));
    assert_eq!((steps(&mut hands), said(&hands).contains("Undone")), (count + 1, true));
    assert!(hands.work().doc.node(Id(13)).is_none());

    let by_hand = saved(&mut hands);
    assert_eq!(hands.work().doc.editor().history().undo.len(), all.len() + 1, "every action is one step");
    let kit = kit();
    let file = roots[1].join("all.json");
    for batch in &all {
        std::fs::write(&file, batch.to_string()).unwrap();
        let done = Command::new(&kit).arg(&roots[1]).args(["run", &format!("@{}", file.display())]).output().unwrap();
        assert!(done.status.success(), "{batch}: {}", String::from_utf8_lossy(&done.stderr));
    }
    like_an_agent(&kit, &roots[2], &all);
    for root in &roots[1..] {
        let other = std::fs::read(root.join("project.json")).unwrap();
        let [ours, theirs] = [&by_hand, &other].map(|bytes| String::from_utf8_lossy(bytes).into_owned());
        let line = ours.lines().zip(theirs.lines()).find(|(a, b)| a != b);
        assert!(by_hand == other, "{}: {line:?}", root.display());
    }
    hands.studio.end();
    roots.iter().for_each(|root| std::fs::remove_dir_all(root).unwrap());
}

#[test]
fn a_template_changes_everywhere_except_where_somebody_said_otherwise() {
    let root = bay("template").root().to_owned();
    let mut hands = somebody(Some(&root));
    let form = |hands: &mut Harness, object: u64, part: u64| {
        let target = Target { object: Id(object), part: Some(Id(part)) };
        let node = studio::actions::resolved(&hands.work().doc, target).unwrap();
        serde_json::to_value(node.parts.visual.unwrap()).unwrap()
    };
    let before = saved(&mut hands);

    // One part of one instance. Two clicks lead into it, like in the world.
    let south = hands.work().stage().frame(Id(15)).unwrap().position;
    let at = seen(&mut hands, south);
    hands.point(at).frame().unwrap();
    for down in [true, false, true, false] {
        hands.button(Button::Left, down).frame().unwrap();
    }
    hands.settle().unwrap();
    assert_eq!(hands.work().doc.choice().objects, [Target { object: Id(15), part: Some(Id(7)) }]);
    hands.enter_at(number(&hands, "Position", 1), "0.75").unwrap();
    assert_eq!(steps(&mut hands), 2);
    let own = |hands: &mut Harness| record(hands, 15)["overrides"]["7"]["transform"]["position"].clone();
    assert_eq!(own(&mut hands), json!([0.0, 0.75, 0.0]));

    // The template itself, by its button. The scene around it is gone until somebody comes back.
    let eye = hands.work().view.eye;
    hands.click("Edit the template").unwrap();
    hands.settle().unwrap();
    assert_eq!(hands.work().seen(), Some(Id(6)));
    hands.click("Light").unwrap();
    hands.enter_at(number(&hands, "Position", 1), "1.5").unwrap();
    hands.enter_at(number(&hands, "Size", 0), "2").unwrap();
    hands.click("Float").unwrap();
    hands.click("Material").unwrap();
    hands.key("Escape").unwrap();
    hands.click("Back to the scene").unwrap();
    hands.settle().unwrap();
    let work = hands.work();
    assert_eq!((work.seen(), work.view.eye), (Some(Id(1)), eye));
    assert_eq!(work.doc.choice().objects, [Target { object: Id(15), part: Some(Id(7)) }]);
    // Both instances have the new light, and only one of them has its own float.
    let lamps: Vec<_> = work.stage().lamps().iter().filter(|(t, _)| t.part == Some(Id(8))).collect();
    assert_eq!(lamps.len(), 2);
    let part = |work: &mut studio::work::Work, object: u64, part: u64| {
        let (stage, doc) = work.both();
        stage.target_frame(doc.editor(), Target { object: Id(object), part: Some(Id(part)) }).unwrap()
    };
    let work = hands.work();
    let [north, south] = [14, 15].map(|id| (part(work, id, 7).position, part(work, id, 8)));
    assert!((north.0.distance(north.1.position) - 1.5).abs() < 1e-4 && north.1.scale.x == 2.0, "{north:?}");
    assert!((south.0.distance(south.1.position) - 1.5).abs() < 1e-4 && south.1.scale.x == 2.0, "{south:?}");
    let above = |work: &mut studio::work::Work, id: u64| {
        part(work, id, 7).position.distance(work.stage().frame(Id(id)).unwrap().position)
    };
    let work = hands.work();
    assert!(above(work, 14) < 1e-4 && (above(work, 15) - 0.75).abs() < 1e-4);
    assert_eq!(form(&mut hands, 14, 7)["shape"], "ball");
    assert_eq!(form(&mut hands, 15, 7)["shape"], "capsule");

    // Closed and opened again, everything is as somebody left it: the project, the place and the way back.
    let after = saved(&mut hands);
    hands.blind = false;
    hands.point(inside(hands.world(), 0.02, 0.02)).settle().unwrap();
    let left = hands.picture().unwrap();
    let eye = hands.work().view.eye;
    hands.studio.end();
    let mut hands = somebody(Some(&root));
    assert!(saved(&mut hands) == after);
    assert_eq!(hands.work().view.eye, eye);
    hands.work().choose(vec![Target { object: Id(15), part: Some(Id(7)) }]);
    hands.blind = false;
    hands.point(inside(hands.world(), 0.02, 0.02)).settle().unwrap();
    let world = hands.world();
    let [a, b] = [&left, &hands.picture().unwrap()].map(|picture| {
        let rows = world.top() as usize..world.bottom() as usize;
        let start = |y: usize, x: f32| (y * SIZE.0 as usize + x as usize) * 4;
        let line = |y: usize| &picture.pixels[start(y, world.left())..start(y, world.right())];
        rows.flat_map(|y| line(y).to_vec()).collect::<Vec<u8>>()
    });
    assert!(a == b, "the world looks different after opening the project again");
    for _ in 0..3 {
        hands.key("Ctrl+Z").unwrap();
    }
    assert!(saved(&mut hands) == before);
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_files_are_named_and_can_come_back() {
    let root = bay("missing").root().to_owned();
    let mut hands = somebody(Some(&root));
    hands.click("Rock").unwrap();
    hands.settle().unwrap();
    // A file that is gone or broken says what is wrong, and the old model stays.
    let count = steps(&mut hands);
    let bytes = std::fs::read(root.join("rock.gltf")).unwrap();
    for broken in [None, Some(b"nonsense".to_vec())] {
        match broken {
            None => std::fs::remove_file(root.join("rock.gltf")).unwrap(),
            Some(broken) => std::fs::write(root.join("rock.gltf"), broken).unwrap(),
        }
        hands.studio.app.host.notices.clear();
        hands.click("Import again").unwrap();
        hands.until("an answer about the file", |s| !s.app.host.notices.is_empty()).unwrap();
        assert!(said(&hands).starts_with("Rock was not imported: "), "{}", said(&hands));
        assert_eq!(steps(&mut hands), count);
        assert!(hands.work().stage().troubles.is_empty());
    }
    // The next version of the file is one step.
    let larger =
        String::from_utf8(bytes).unwrap().replace(r#""nodes":[{"mesh":0}]"#, r#""nodes":[{"mesh":0,"scale":[2,2,2]}]"#);
    std::fs::write(root.join("rock.gltf"), larger).unwrap();
    let size = |hands: &mut Harness| {
        let (stage, doc) = hands.work().both();
        stage.bounds(doc.editor(), Target::object(Id(13))).size()
    };
    let old = size(&mut hands);
    hands.studio.app.host.notices.clear();
    hands.click("Import again").unwrap();
    hands.until("the new model", |s| !s.app.host.notices.is_empty()).unwrap();
    assert_eq!((said(&hands).starts_with("Rock was read again"), steps(&mut hands)), (true, count + 1));
    assert!((size(&mut hands) - old * 2.0).length() < 1e-3);
    hands.key("Ctrl+Z").unwrap();
    assert!((size(&mut hands) - old).length() < 1e-3);

    // Files from outside are copied into the project. What is no model or image is refused by name.
    let outside = folder("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::copy(root.join("stripes.png"), outside.join("Sail cloth.png")).unwrap();
    std::fs::write(outside.join("notes.txt"), "no picture").unwrap();
    hands.studio.app.host.notices.clear();
    hands.studio.app.import(vec![outside.join("Sail cloth.png"), outside.join("notes.txt")]);
    hands.until("both answers", |s| s.app.host.notices.len() == 2).unwrap();
    assert!(said(&hands).contains("notes was not imported: "), "{}", said(&hands));
    assert!(!root.join("assets/notes.txt").exists());
    let item = hands.work().doc.choice().item.unwrap();
    let Some(Record::Asset { name, asset }) = hands.work().doc.record(item) else { panic!("no image is chosen") };
    assert_eq!((name.as_str(), asset.width), ("Sail cloth", 16));
    assert!(root.join(&asset.source).is_file() && !Path::new(&asset.source).is_absolute(), "{}", asset.source);
    saved(&mut hands);
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[test]
fn a_note_offers_only_what_it_speaks_of() {
    let root = bay("offers").root().to_owned();
    let outside = folder("sail");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::copy(root.join("stripes.png"), outside.join("Sail cloth.png")).unwrap();
    let mut hands = somebody(Some(&root));
    let import = |hands: &mut Harness| {
        hands.studio.app.host.notices.clear();
        hands.studio.app.import(vec![outside.join("Sail cloth.png")]);
        hands.until("the new image", |s| !s.app.host.notices.is_empty()).unwrap();
        assert!(said(hands).starts_with("Sail cloth is in the library now"), "{}", said(hands));
    };
    let count = steps(&mut hands);
    import(&mut hands);
    assert_eq!(steps(&mut hands), count + 1);
    hands.click("Undo").unwrap();
    hands.settle().unwrap();
    assert_eq!(steps(&mut hands), count);

    // Whoever has gone on, or has taken it back already, would lose something else with the same click.
    import(&mut hands);
    hands.work().choose(vec![Target::object(Id(13))]);
    hands.settle().unwrap();
    hands.enter_at(number(&hands, "Position", 1), "3").unwrap();
    assert!(!said(&hands).contains("Sail cloth"), "{}", said(&hands));
    hands.key("Ctrl+Z").unwrap();
    import(&mut hands);
    hands.key("Ctrl+Z").unwrap();
    assert!(!said(&hands).contains("is in the library now"), "{}", said(&hands));

    // A new template opens, whatever else was chosen in the meantime.
    hands.work().choose(vec![Target::object(Id(13))]);
    hands.studio.app.host.notices.clear();
    hands.key("Ctrl+T").unwrap();
    hands.settle().unwrap();
    assert!(said(&hands).contains("is a template"), "{}", said(&hands));
    let instance = Id(chosen(&mut hands)[0]);
    let template = hands.work().doc.node(instance).unwrap().prefab;
    hands.work().choose(vec![Target::object(Id(15))]);
    hands.settle().unwrap();
    hands.click("Edit it").unwrap();
    hands.settle().unwrap();
    assert_eq!(hands.work().seen(), template);
    assert_eq!(said(&hands), "");
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[test]
fn a_project_from_version_control_needs_no_click() {
    let root = bay("fresh").root().to_owned();
    let mut hands = somebody(Some(&root));
    let before = saved(&mut hands);
    let size = |hands: &mut Harness| {
        let (stage, doc) = hands.work().both();
        stage.bounds(doc.editor(), Target::object(Id(13))).size()
    };
    let real = size(&mut hands);
    hands.studio.end();
    // The cache stays at home, and so do its steps. Everything in it can be made again from the files of the project.
    std::fs::remove_dir_all(root.join(".studio-cache")).unwrap();
    let mut hands = somebody(Some(&root));
    hands.until("the models", |s| s.app.work().unwrap().problems().is_empty()).unwrap();
    assert_eq!((size(&mut hands), steps(&mut hands)), (real, 0));
    assert!(saved(&mut hands) == before);
    hands.studio.end();

    // Somebody forgot to add a file. The list of problems says which one, and nothing needs to be done twice.
    std::fs::remove_dir_all(root.join(".studio-cache")).unwrap();
    std::fs::rename(root.join("rock.bin"), root.join("forgotten.bin")).unwrap();
    let mut hands = somebody(Some(&root));
    let named = |(text, id): &(String, Option<Id>)| text.contains("rock.bin") && *id == Some(Id(2));
    let one = |s: &mut Studio| matches!(&s.app.work().unwrap().problems()[..], [one] if named(one));
    hands.until("one problem with the name of the file", one).unwrap();
    std::fs::rename(root.join("forgotten.bin"), root.join("rock.bin")).unwrap();
    hands.click("Rock").unwrap();
    hands.settle().unwrap();
    hands.click("Import again").unwrap();
    hands.until("the model", |s| s.app.work().unwrap().problems().is_empty()).unwrap();
    assert_eq!((size(&mut hands), steps(&mut hands)), (real, 0));
    assert!(saved(&mut hands) == before);
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn another_project_has_its_own_pictures() {
    let roots = ["one", "two"].map(|name| bay(name).root().to_owned());
    let mut hands = somebody(None);
    hands.blind = false;
    let [one, two] = roots.each_ref().map(|root| {
        hands.open(root).unwrap();
        hands.settle().unwrap();
        hands.studio.app.host.pictures.small(Id(2)).unwrap()
    });
    assert_ne!(one, two);
    hands.studio.end();
    roots.into_iter().for_each(|root| std::fs::remove_dir_all(root).unwrap());
}

#[test]
fn an_agent_may_change_the_project_that_somebody_has_open() {
    let root = bay("together").root().to_owned();
    let mut hands = somebody(Some(&root));
    let before = saved(&mut hands);
    hands.click("South").unwrap();
    hands.settle().unwrap();
    let mut agent = kit::actions::App::new(root.clone(), kit::actions::Rights { edit: true, ..Default::default() });
    // In the middle of a drag. It ends, and nothing of it is lost or half done.
    let arrow = middle(&hands, "Arrow x");
    hands.point(arrow).frame().unwrap();
    hands.button(Button::Left, true).frame().unwrap();
    hands.glide(arrow + vec2(50.0, 0.0), 5).unwrap();
    let lamp = json!({"version":0,"label":"Hang a lamp","edits":[
        {"op":"create","name":"Lamp of the agent","scene":"1","transform":{"position":[1,3,1]},"parts":{"lamp":{"light":[5,4,3],"reach":7}}},
        {"op":"rename","id":"15","name":"South buoy"},
    ]});
    agent.execute(lamp).unwrap();
    hands.until("the change of the agent", |s| s.app.work().unwrap().outside.is_some()).unwrap();
    hands.button(Button::Left, false).settle().unwrap();
    let news = hands.work().outside.as_ref().map(|o| (o.label.clone(), o.steps.len(), o.things.len())).unwrap();
    assert_eq!(news, ("Hang a lamp".to_owned(), 1, 2));
    assert_eq!(hands.work().doc.name(Id(15)), "South buoy");
    assert_eq!(hands.work().stage().lamps().len(), 4);
    assert_eq!((chosen(&mut hands), hands.work().doc.is_trying()), (vec![15], false));
    let theirs = saved(&mut hands);

    // Both go on, one after the other, and everybody sees what the other one has done.
    hands.enter_at(number(&hands, "Position", 0), "5").unwrap();
    saved(&mut hands);
    let seen = agent.execute(json!({"op":"inspect","id":"15"})).unwrap().info;
    assert!(seen.to_string().contains(r#""position":[5.0,"#), "{seen}");
    // A step of this person came after theirs, and the button says that it goes along.
    let both = saved(&mut hands);
    hands.click("Undo it and 1 step of yours").unwrap();
    assert!(saved(&mut hands) == before);
    hands.key("Ctrl+Y").unwrap();
    hands.key("Ctrl+Y").unwrap();
    assert!(saved(&mut hands) == both);
    hands.key("Ctrl+Z").unwrap();
    assert!(saved(&mut hands) == theirs);
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn news_about_another_program_goes_away_with_its_steps() {
    let root = bay("news").root().to_owned();
    let mut hands = somebody(Some(&root));
    let before = saved(&mut hands);
    let mut agent = kit::actions::App::new(root.clone(), kit::actions::Rights { edit: true, ..Default::default() });
    let mut rename = |id: u64, name: &str| {
        agent.execute(json!({"version":0,"label":format!("Call it {name}"),"edits":[{"op":"rename","id":id.to_string(),"name":name}]}))
    };
    let shown = |hands: &Harness| hands.place("Undo it").is_ok();
    rename(15, "South buoy").unwrap();
    hands.until("the first change", |s| s.app.work().unwrap().doc.name(Id(15)) == "South buoy").unwrap();
    rename(12, "Planks").unwrap();
    hands.until("the second change", |s| s.app.work().unwrap().doc.name(Id(12)) == "Planks").unwrap();
    hands.settle().unwrap();
    // Two changes, one piece of news. It is there as long as something of it is.
    assert_eq!(hands.work().outside.as_ref().map(|o| (o.steps.len(), o.things.len())), Some((2, 2)));
    assert!(shown(&hands));
    hands.key("Ctrl+Z").unwrap();
    hands.settle().unwrap();
    assert!(shown(&hands) && hands.work().doc.name(Id(15)) == "South buoy");
    hands.key("Ctrl+Z").unwrap();
    hands.settle().unwrap();
    assert!(!shown(&hands), "there is nothing left that could be undone");
    hands.key("Ctrl+Y").unwrap();
    hands.settle().unwrap();
    assert!(shown(&hands));
    hands.click("Undo it").unwrap();
    assert!(saved(&mut hands) == before);
    assert!(hands.work().outside.is_none());

    // An agent knows what somebody has just done, before it is saved, and goes on from there.
    let mut look = |id: &str| agent.execute(json!({"op":"inspect","id":id})).unwrap().info.to_string();
    hands.click("South").unwrap();
    hands.enter_at(number(&hands, "Position", 0), "5").unwrap();
    // Another thread writes the step down, and that takes a moment.
    let began = std::time::Instant::now();
    while !look("15").contains(r#""position":[5.0,"#) {
        assert!(began.elapsed().as_secs() < 20, "the agent hears nothing of it");
    }
    saved(&mut hands);
    let batch = |name: &str| json!({"version":0,"label":"Call it","edits":[{"op":"rename","id":"15","name":name}]});
    agent.execute(batch("Yellow buoy")).unwrap();
    hands.until("the third change", |s| s.app.work().unwrap().doc.name(Id(15)) == "Yellow buoy").unwrap();
    hands.settle().unwrap();
    hands.click("Keep it").unwrap();
    assert!(hands.work().outside.is_none());

    // Somebody who does not look at that changes the same buoy at the same moment. The person keeps what they did,
    // hears of it, and may choose.
    for n in 6.. {
        let mut other = Editor::open(&root).unwrap();
        hands.enter_at(number(&hands, "Position", 0), &n.to_string()).unwrap();
        other.apply(serde_json::from_value(batch("Red buoy")).unwrap(), false).unwrap();
        if other.save().is_ok() {
            break;
        }
        assert!(n < 30, "Studio saves faster than anybody can change something");
        saved(&mut hands);
    }
    hands.until("the news about both", |s| s.app.work().unwrap().outside.as_ref().is_some_and(|o| o.replaced)).unwrap();
    hands.settle().unwrap();
    let mine = record(&mut hands, 15);
    assert!(mine["transform"]["position"][0].as_f64().unwrap() > 5.5);
    assert_eq!(hands.work().doc.name(Id(15)), "Yellow buoy");
    hands.click("Take theirs").unwrap();
    assert_eq!(hands.work().doc.name(Id(15)), "Red buoy");
    assert_ne!(record(&mut hands, 15)["transform"], mine["transform"]);
    hands.key("Ctrl+Y").unwrap();
    assert!(record(&mut hands, 15) == mine);
    saved(&mut hands);
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn refused_edits_say_why_and_change_nothing() {
    let root = bay("refused").root().to_owned();
    let mut hands = somebody(Some(&root));
    let before = saved(&mut hands);
    let count = steps(&mut hands);
    hands.click("Pier").unwrap();
    hands.key("ArrowRight").unwrap();
    // Something into itself, a number that is none, and a name that nobody could read.
    hands.drag(middle(&hands, "Pier"), middle(&hands, "Deck"), 8).unwrap();
    assert!(!said(&hands).is_empty(), "nobody says why this did not work");
    hands.key("Escape").unwrap();
    hands.click("Deck").unwrap();
    hands.enter_at(number(&hands, "Position", 0), "seven").unwrap();
    hands.key("Escape").unwrap();
    hands.enter_at(number(&hands, "Size", 0), "1/0").unwrap();
    hands.key("Escape").unwrap();
    hands.key("F2").unwrap();
    hands.key("Ctrl+A").unwrap();
    hands.key("Delete").unwrap();
    hands.key("Enter").unwrap();
    hands.key("Escape").unwrap();
    assert_eq!((steps(&mut hands), hands.work().doc.name(Id(12))), (count, "Deck"));
    assert!(saved(&mut hands) == before);
    // It still works.
    hands.click("Deck").unwrap();
    hands.enter_at(number(&hands, "Position", 0), "7").unwrap();
    assert_eq!((steps(&mut hands), &record(&mut hands, 12)["transform"]["position"][0]), (count + 1, &json!(7.0)));
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_field_says_only_what_somebody_has_written() {
    let root = bay("fields").root().to_owned();
    let mut hands = somebody(Some(&root));
    let count = steps(&mut hands);
    hands.click("Ground").unwrap();
    hands.settle().unwrap();
    // A click on the digits of a colour is enough to write others. A click somewhere else ends that, and it counts.
    let digits = |hands: &Harness| inside(hands.place("Colour").unwrap(), 0.75, 0.5);
    let colour = |hands: &mut Harness| record(hands, 10)["parts"]["visual"]["colour"].clone();
    hands.enter_at(digits(&hands), "#2f8f6b").unwrap();
    assert_eq!((steps(&mut hands), colour(&mut hands)), (count + 1, json!("#2f8f6b")));
    // The sheet is gone, so the next field below it can be used at once.
    hands.enter_at(inside(hands.place("Friction").unwrap(), 0.9, 0.5), "0.25").unwrap();
    assert_eq!((steps(&mut hands), &record(&mut hands, 10)["parts"]["body"]["friction"]), (count + 2, &json!(0.25)));
    let count = count + 1;
    hands.click_at(digits(&hands), Button::Left).unwrap();
    hands.write("d04").unwrap();
    hands.click("Ground").unwrap();
    hands.settle().unwrap();
    assert_eq!((steps(&mut hands), colour(&mut hands)), (count + 2, json!("#dd0044")));
    hands.click_at(digits(&hands), Button::Left).unwrap();
    hands.click("Ground").unwrap();
    hands.settle().unwrap();
    assert_eq!(steps(&mut hands), count + 2, "nobody has written anything");
    // Digits that somebody has left for the picture of all shades do not come back when the sheet closes.
    hands.click_at(digits(&hands), Button::Left).unwrap();
    hands.write("ffffff").unwrap();
    let shades = hands.place("Shades").unwrap();
    hands.drag(inside(shades, 0.5, 0.5), inside(shades, 0.0, 1.0), 4).unwrap();
    hands.click("Ground").unwrap();
    hands.settle().unwrap();
    assert_eq!((steps(&mut hands), colour(&mut hands)), (count + 3, json!("#000000")));
    let count = count + 1;

    // Somebody else changes the number that is open here. Looking into a field does not bring the old one back.
    saved(&mut hands);
    hands.click_at(number(&hands, "Position", 0), Button::Left).unwrap();
    let mut agent = kit::actions::App::new(root.clone(), kit::actions::Rights { edit: true, ..Default::default() });
    let push = json!({"version":0,"label":"Push","edits":[{"op":"translate","ids":["10"],"offset":[4,0,0]}]});
    agent.execute(push.clone()).unwrap();
    hands.until("the push", |s| s.app.work().unwrap().outside.is_some()).unwrap();
    hands.key("Enter").unwrap();
    hands.settle().unwrap();
    assert_eq!(record(&mut hands, 10)["transform"]["position"][0], json!(4.0));
    assert_eq!(steps(&mut hands), count + 3);
    // The field shows what is there now, so whoever goes on writing goes on from that.
    hands.click_at(number(&hands, "Position", 0), Button::Left).unwrap();
    agent.execute(push).unwrap();
    let far = |s: &mut Studio| s.app.work().unwrap().doc.node(Id(10)).unwrap().transform.position[0] == 8.0;
    hands.until("the second push", far).unwrap();
    hands.key("End").unwrap();
    hands.write("5").unwrap();
    hands.key("Enter").unwrap();
    assert_eq!(record(&mut hands, 10)["transform"]["position"][0], json!(85.0));
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn escape_ends_only_what_is_open() {
    let root = bay("escape").root().to_owned();
    let mut hands = somebody(Some(&root));
    hands.click("South").unwrap();
    hands.settle().unwrap();
    type Open = fn(&mut Harness);
    let open: [(&str, Open); 5] = [
        ("the search", |hands| hands.key("Ctrl+K").unwrap()),
        ("a sheet", |hands| hands.key("F1").unwrap()),
        ("a number", |hands| hands.click_at(number(hands, "Position", 0), Button::Left).unwrap()),
        ("a menu", |hands| hands.right_click("South").unwrap()),
        ("a name", |hands| hands.key("F2").unwrap()),
    ];
    for (name, open) in open {
        open(&mut hands);
        hands.frames(2).unwrap();
        hands.key("Escape").unwrap();
        hands.settle().unwrap();
        assert_eq!(chosen(&mut hands), [15], "after {name}");
    }
    assert_eq!(steps(&mut hands), 1);
    hands.key("Escape").unwrap();
    assert!(chosen(&mut hands).is_empty());
    hands.studio.end();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_new_project_begins_with_something_to_stand_on() {
    let above = folder("new");
    std::fs::create_dir_all(&above).unwrap();
    let mut hands = somebody(None);
    hands.studio.app.host.prefs.recent.clear();
    hands.key("Ctrl+Shift+N").unwrap();
    hands.settle().unwrap();
    // The person chooses a folder, and the window hands on the answer.
    hands.studio.app.answer(studio::work::Question::New, vec![above.clone()]);
    hands.write("Old: lighthouse / 2").unwrap();
    hands.key("Enter").unwrap();
    hands.until("the new project", |s| s.app.work().is_some()).unwrap();
    hands.settle().unwrap();
    let root = hands.work().doc.editor().root().to_owned();
    assert_eq!(root.parent().unwrap(), above.canonicalize().unwrap());
    assert_eq!(hands.work().doc.project().name, "Old: lighthouse / 2");
    let bytes = saved(&mut hands);
    hands.studio.end();
    // The core reads the same, and there is ground below the start of the players.
    let editor = Editor::open(&root).unwrap();
    assert!(editor.bytes().unwrap() == bytes);
    let scene =
        editor.project().records.iter().find(|(_, r)| matches!(r, Record::Scene { .. })).map(|(id, _)| *id).unwrap();
    let build = editor.build(scene).unwrap();
    assert!(build.solids > 0 && build.objects > 0, "there is nothing in the new scene");
    drop(editor);
    std::fs::remove_dir_all(above).unwrap();
}
