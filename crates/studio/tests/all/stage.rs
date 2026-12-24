//! The editor shows the same as the game gets, whatever somebody has done before.

use crate::bay::{batch, bay, card};
use authoring::{Editor, Environment, Id, Record};
use gpu::{Backend, Gpu};
use renderer::{Camera, Renderer, Shot};
use scenes::Picture;
use serde_json::json;
use std::collections::BTreeSet;
use studio::stage::{Stage, Touched};

/// Everything that can be seen, as text that can be compared.
fn seen(stage: &Stage) -> Vec<String> {
    let mut all: Vec<String> = stage.pieces().map(|p| format!("{:?} {:?} {:?}", p.target, p.kind, p.pose)).collect();
    all.sort();
    all
}

fn picture(gpu: &Gpu, renderer: &mut Renderer, scene: &mut renderer::Scene, camera: Camera) -> Picture {
    let target = Renderer::picture(gpu, 320, 200).unwrap();
    renderer.load(gpu, scene).unwrap();
    // The second one, because objects that move are in their place from then on.
    for _ in 0..2 {
        let shot = Shot { camera, detail: Default::default(), picture: &target, overlay: false };
        renderer.draw(gpu, scene, &[shot]).unwrap();
    }
    Picture { width: 320, height: 200, pixels: gpu.read_texture(&target).unwrap() }
}

#[test]
fn a_stage_that_follows_shows_the_same_as_a_new_one() {
    let mut e = bay("stage");
    let new = |e: &Editor, of: u64| Stage::new(e, Id(of), BTreeSet::new(), Environment::default()).unwrap();
    let mut stage = new(&e, 1);
    let mut template = new(&e, 6);
    assert_eq!((stage.pieces().count(), template.pieces().count(), stage.count_of(Id(6))), (7, 2, 2));
    let mut seed = 5u64;
    let mut roll = |sides: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % sides
    };
    let mut done = [0; 3];
    for round in 0..600 {
        let ids: Vec<Id> =
            e.project().records.iter().filter(|(_, r)| matches!(r, Record::Object(_))).map(|(id, _)| *id).collect();
        let id = ids[roll(ids.len() as u64) as usize];
        let other = ids[roll(ids.len() as u64) as usize];
        let at = [roll(8) as f32 - 4., roll(4) as f32, roll(8) as f32 - 4.];
        let (shape, paint) = (["block", "ball", "wedge", "plane"][roll(4) as usize], ["4", "5"][roll(2) as usize]);
        let part = ["visual", "lamp"][roll(2) as usize];
        let edit = match roll(14) {
            0 => json!({"op":"transform","id":id,"values":{"position":at}}),
            1 => json!({"op":"transform","id":id,"values":{"rotation":[0,at[0]*20.,at[1]*9.],"scale":[1,1.+at[1],1]}}),
            2 => json!({"op":"parent","id":id,"parent":other,"keep_world":true}),
            3 => json!({"op":"parent","id":id}),
            4 => json!({"op":"duplicate","source":id,"name":"Twin","offset":[1,0,0]}),
            5 => json!({"op":"delete","id":id}),
            6 => json!({"op":"set","id":id,"parts":{"visual":{"shape":shape,"material":paint}}}),
            7 => json!({"op":"set","id":id,"parts":{"visual":{"mesh":"2"}}}),
            8 => json!({"op":"remove","id":id,"part":part}),
            9 => json!({"op":"set","id":id,"parts":{"lamp":{"light":[1.+at[1],2,3],"reach":4}}}),
            10 => json!({"op":"paint","id":"4","paint":{"colour":format!("#{:02x}8040", roll(256))}}),
            11 => {
                json!({"op":"override","id":"15","child":"8","values":{"transform":{"position":at},"hidden":roll(3)==0}})
            }
            12 => json!({"op":"instantiate","scene":"1","name":"More","prefab":"6","transform":{"position":at}}),
            _ => json!({"op":"environment","scene":"1","values":{"fog":at[1]*0.01,"sun":[1,at[1],1]}}),
        };
        let mut touched = Touched::default();
        // Now and then somebody only tries something, or goes back.
        match roll(6) {
            0 => match e.try_out(batch(json!([edit]))) {
                Ok(tried) => {
                    touched.note(&tried);
                    stage.refresh(&e, &touched).unwrap();
                    template.refresh(&e, &touched).unwrap();
                    e.take_back(&tried);
                    done[0] += 1;
                }
                Err(_) => continue,
            },
            // The first step made the bay.
            1 if e.history().undo.len() > 1 => {
                touched.note(&e.undo().unwrap());
                done[1] += 1;
            }
            _ => match e.apply(batch(json!([edit])), false) {
                Ok(change) => {
                    touched.note(&change);
                    done[2] += 1;
                }
                Err(_) => continue,
            },
        }
        stage.refresh(&e, &touched).unwrap();
        template.refresh(&e, &touched).unwrap();
        assert_eq!(seen(&stage), seen(&new(&e, 1)), "round {round}: {edit}");
        assert_eq!(seen(&template), seen(&new(&e, 6)), "round {round}: {edit}");
        if !(15..60).contains(&e.project().records.len()) {
            while e.history().undo.len() > 1 {
                e.undo().unwrap();
            }
            (stage, template) = (new(&e, 1), new(&e, 6));
        }
    }
    println!("{done:?} tried, taken back and done");
    assert!(done.iter().all(|n| *n > 30), "{done:?}");

    let gpu = card(Backend::Warp);
    let mut renderer = Renderer::new(&gpu, &Default::default()).unwrap();
    let build = e.build(Id(1)).unwrap();
    let level = level_format::Level::read(&std::fs::read(build.file).unwrap()).unwrap();
    let mut set = scenes::authored(level, None).unwrap();
    let camera = (set.camera)(0.0);
    let game = picture(&gpu, &mut renderer, &mut set.scene, camera);
    let mine = picture(&gpu, &mut renderer, stage.scene(), camera);
    let difference = game.compare(&mine).unwrap();
    // Nothing is different, except perhaps where two things lie at the same place.
    assert!(difference.is_same(0.002), "{} pixels differ, by {}", difference.clearly, difference.average);
    let colours: BTreeSet<&[u8; 4]> = game.pixels.as_chunks().0.iter().collect();
    assert!(colours.len() > 100, "there is hardly anything to see");
    std::fs::remove_dir_all(e.root()).unwrap();
}
