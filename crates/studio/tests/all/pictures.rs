//! What people see, compared with stored pictures.
//!
//! After a wanted change, `WRITE_REFERENCES=1` replaces them. Look at them before you commit.

use crate::bay::{batch, bay, card};
use ::gpu::Backend;
use authoring::Id;
use scenes::Picture;
use serde_json::json;
use std::path::Path;
use studio::harness::Harness;
use studio::prefs::Prefs;
use studio::stage::Target;

struct Case {
    name: &'static str,
    size: (u32, u32),
    scale: f64,
    ink: bool,
    /// What somebody does before the picture is taken. Without it, no project is open.
    act: Option<fn(&mut Harness)>,
}

impl Case {
    fn draw(&self, backend: Backend) -> Picture {
        let prefs = Prefs { ink: self.ink, split: 0.45, ..Prefs::default() };
        let mut hands = Harness::new(card(backend), self.size, self.scale, prefs).unwrap();
        let root = self.act.map(|act| {
            let mut e = bay(self.name);
            let root = e.root().to_owned();
            // A sky of a single colour, so that the stored pictures stay smaller.
            let sky = json!({"zenith":[0.3,0.4,0.5],"horizon":[0.3,0.4,0.5],"ground":[0.3,0.4,0.5],"fog":0});
            e.apply(batch(json!([{"op":"environment","scene":"1","values":sky}])), true).unwrap();
            e.save().unwrap();
            drop(e);
            hands.open(&root).unwrap();
            act(&mut hands);
            root
        });
        hands.settle().unwrap();
        let picture = hands.picture().unwrap();
        hands.studio.end();
        root.into_iter().for_each(|root| std::fs::remove_dir_all(root).unwrap());
        picture
    }

    fn check(&self, backend: Backend) {
        let got = self.draw(backend);
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let stored = folder.join("tests/references").join(format!("{}.png", self.name));
        if std::env::var_os("WRITE_REFERENCES").is_some() && backend == Backend::Warp {
            got.save(&stored).unwrap();
            let size = std::fs::metadata(&stored).unwrap().len();
            // The world has a fine noise against visible steps between colours. It needs most of the room.
            assert!(size <= 300_000, "{}: the picture has {size} bytes, more than 300 KB", self.name);
        }
        let result = got.compare(&Picture::load(&stored).unwrap()).unwrap();
        println!(
            "{} on {backend}: {:.4} % differ, {:.4} on average",
            self.name,
            result.clearly * 100.0,
            result.average
        );
        // Cards draw the edges in the world a little differently. The panels are the same everywhere.
        let may_differ = if backend == Backend::Warp { 0.0002 } else { 0.004 };
        if !result.is_same(may_differ) {
            let failed = folder.join("../../../build/pictures/failed");
            got.save(&failed.join(format!("studio-{}-{backend}.png", self.name))).unwrap();
            result.difference.save(&failed.join(format!("studio-{}-{backend}-difference.png", self.name))).unwrap();
            panic!(
                "{} on {backend}: {:.3} % of the pixels differ. See build/pictures/failed",
                self.name,
                result.clearly * 100.0
            );
        }
    }
}

const FIRST: Case = Case { name: "first", size: (960, 600), scale: 1.0, ink: true, act: None };
const WORK: Case =
    Case { name: "work", size: (1100, 700), scale: 1.0, ink: true, act: Some(|hands| hands.click("South").unwrap()) };
/// A part of an instance, on paper and on a display with larger points.
const PART: Case = Case {
    name: "part",
    size: (1250, 800),
    scale: 1.25,
    ink: false,
    act: Some(|hands| {
        hands.work().choose(vec![Target { object: Id(15), part: Some(Id(7)) }]);
        hands.key("E").unwrap();
        hands.key("Ctrl+3").unwrap();
        hands.click("Tab History").unwrap();
    }),
};
const SEARCH: Case = Case {
    name: "search",
    size: (960, 600),
    scale: 1.0,
    ink: true,
    act: Some(|hands| {
        hands.key("Ctrl+K").unwrap();
        hands.write("li").unwrap();
    }),
};

macro_rules! cases {
    ($($name:ident: $case:ident;)+) => {
        mod warp {
            $(#[test]
            fn $name() {
                super::$case.check(super::Backend::Warp);
            })+
        }
        mod gpu {
            mod dx12 {
                $(#[test]
                #[ignore = "needs a graphics card: dev test --suite gpu"]
                fn $name() {
                    super::super::$case.check(super::super::Backend::Dx12);
                })+
            }
            mod vulkan {
                $(#[test]
                #[ignore = "needs a graphics card: dev test --suite gpu"]
                fn $name() {
                    super::super::$case.check(super::super::Backend::Vulkan);
                })+
            }
        }
    };
}

cases! {
    first_page: FIRST;
    work: WORK;
    part_on_paper: PART;
    search: SEARCH;
}
