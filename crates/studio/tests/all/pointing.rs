//! The pointer finds exactly what the picture shows at that place: behind other things, along edges, inside of
//! templates, and whatever the display is set to.

use crate::bay::{batch, bay, card};
use authoring::Id;
use egui::pos2;
use glam::vec3;
use gpu::Backend;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use studio::camera::{Eye, View};
use studio::harness::Harness;
use studio::prefs::{Prefs, Side};
use studio::stage::Target;

/// Things that cover each other. Each one shines in a colour of its own, and there is no other light.
fn puzzle() -> authoring::Editor {
    let mut e = bay("puzzle");
    let shine = |n: u64| {
        let part = |at: u64| f64::from([0u8, 1, 4][(n / at % 3) as usize]) / 4.0;
        json!([part(1), part(3), part(9)])
    };
    let mut edits: Vec<Value> = vec![
        json!({"op":"delete","id":"16"}),
        json!({"op":"delete","id":"14"}),
        json!({"op":"remove","id":"8","part":"lamp"}),
        json!({"op":"override","id":"15","child":"7"}),
        json!({"op":"environment","scene":"1","values":{"sun":[0,0,0],"zenith":[0,0,0],"horizon":[0,0,0],"ground":[0,0,0],"fog":0}}),
    ];
    for (n, (id, shape)) in
        [("7", "ball"), ("8", "cone"), ("10", "block"), ("12", "wedge"), ("13", "")].into_iter().enumerate()
    {
        let material = 100 + n as u64;
        edits.push(json!({"op":"material","id":material.to_string(),"name":format!("Glow {n}"),"paint":{"colour":"#000000","roughness":1,"glow":shine(n as u64 + 1)}}));
        let mut visual = json!({"material":material.to_string()});
        if shape.is_empty() {
            visual["mesh"] = json!("2")
        } else {
            visual["shape"] = json!(shape)
        }
        edits.push(json!({"op":"set","id":id,"parts":{"visual":visual}}));
    }
    let more = [
        ("cylinder", [1.5, 1.0, -1.0], [20, 0, 40], [1.0, 2.5, 0.6]),
        ("capsule", [-1.0, 1.0, 3.0], [0, 0, 70], [0.8, 1.2, 0.8]),
        ("cone", [0.6, 0.8, 1.6], [0, 0, 0], [1.4, 1.6, 1.4]),
        ("ball", [3.4, 1.2, 0.5], [0, 30, 0], [2.0, 0.7, 1.2]),
        ("plane", [-3.0, 1.4, -2.0], [70, 20, 0], [3.0, 1.0, 2.0]),
        ("block", [0.0, 0.7, -3.0], [10, 50, 5], [4.0, 1.4, 0.4]),
    ];
    for (n, (shape, at, turn, scale)) in more.into_iter().enumerate() {
        let material = (110 + n).to_string();
        edits.push(json!({"op":"material","id":material,"name":format!("More {n}"),"paint":{"colour":"#000000","roughness":1,"glow":shine(n as u64 + 6)}}));
        edits.push(json!({"op":"create","id":(120 + n).to_string(),"scene":"1","name":format!("Thing {n}"),
            "transform":{"position":at,"rotation":turn,"scale":scale},"parts":{"visual":{"shape":shape,"material":material}}}));
    }
    e.apply(batch(Value::Array(edits)), true).unwrap();
    e.save().unwrap();
    e
}

#[test]
fn the_pointer_finds_what_the_picture_shows() {
    let root = puzzle().root().to_owned();
    let nothing = Side { open: false, size: 200.0 };
    let prefs = Prefs { left: nothing, right: nothing, grid: false, signs: false, ..Prefs::default() };
    let mut hands = Harness::new(card(Backend::Warp), (640, 420), 1.0, prefs).unwrap();
    hands.open(&root).unwrap();
    hands.work().view.jump(Eye::towards(vec3(3.5, 4.0, 8.5), vec3(0.2, 0.4, 0.0), 45.0));
    for (size, scale) in [((640, 420), 1.0), ((701, 501), 1.25), ((760, 560), 1.5), ((840, 640), 2.0)] {
        hands.resize(size, scale).unwrap();
        hands.point(pos2(3.0, 3.0));
        hands.settle().unwrap();
        let picture = hands.picture().unwrap();
        let points = hands.points();
        assert_eq!(points, scale as f32);
        let world = hands.world();
        let view = View { eye: hands.work().view.eye, rect: world };
        let pixel = |x: i32, y: i32| {
            let at = (y as usize * size.0 as usize + x as usize) * 4;
            [0, 1, 2].map(|n| i32::from(picture.pixels[at + n]))
        };
        let same = |a: [i32; 3], b: [i32; 3]| (0..3).all(|n| (a[n] - b[n]).abs() <= 3);
        // All eight neighbours in this distance have the same colour.
        let even = |x: i32, y: i32, far: i32| {
            let own = pixel(x, y);
            [-far, 0, far].iter().all(|dx| [-far, 0, far].iter().all(|dy| same(pixel(x + dx, y + dy), own)))
        };
        let [left, top, right, bottom] =
            [world.left(), world.top(), world.right(), world.bottom()].map(|v| (v * points) as i32);
        let mut colours: BTreeMap<Option<Target>, [i32; 3]> = BTreeMap::new();
        let (mut looked, mut close) = (0, 0);
        for y in top + 4..bottom - 4 {
            for x in left + 4..right - 4 {
                // Everywhere a little, and more often right beside an edge.
                let edge = (x * 7 + y * 3) % 5 == 0 && !even(x, y, 3) && even(x, y, 1);
                if !(edge || x % 19 == 0 && y % 13 == 0 && even(x, y, 1)) {
                    continue;
                }
                let at = pos2((x as f32 + 0.5) / points, (y as f32 + 0.5) / points);
                let found = hands.work().stage().ray(view.ray(at), |_| true).map(|hit| hit.target);
                let colour = pixel(x, y);
                let known = *colours.entry(found).or_insert(colour);
                assert!(
                    same(known, colour),
                    "at {at:?} of {size:?}: {found:?} is {known:?}, and the picture shows {colour:?}"
                );
                looked += 1;
                close += i32::from(edge);
            }
        }
        // The ground, the two objects of the pier, both parts of the instance, the six others, and the sky.
        assert_eq!(colours.len(), 12, "{colours:?}");
        let all: Vec<[i32; 3]> = colours.values().copied().collect();
        for (n, a) in all.iter().enumerate() {
            assert!(all[..n].iter().all(|b| !same(*a, *b)), "two things have the colour {a:?}");
        }
        println!("{size:?} at {scale}: {looked} places, {close} beside an edge");
        assert!(looked > 2000 && close > 800, "looked only at {looked} places, {close} of them beside an edge");

        // A real click finds the same, and an instance counts as one thing.
        for id in [123, 15] {
            let target = Target::object(Id(id));
            let wanted = colours.keys().flatten().find(|t| t.object == Id(id)).copied().unwrap();
            let mut places =
                (top + 4..bottom - 4).step_by(5).flat_map(|y| (left + 4..right - 4).step_by(5).map(move |x| (x, y)));
            let (x, y) = places.find(|&(x, y)| same(pixel(x, y), colours[&Some(wanted)]) && even(x, y, 2)).unwrap();
            hands.click_at(pos2(x as f32 / points, y as f32 / points), window::tool::Button::Left).unwrap();
            assert_eq!(hands.work().doc.choice().objects, [target], "at {x},{y}");
        }
        hands.work().choose(Vec::new());
    }
    drop(hands);
    std::fs::remove_dir_all(root).unwrap();
}
