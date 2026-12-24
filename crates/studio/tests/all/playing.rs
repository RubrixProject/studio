//! Games that run while Studio is open: in its own view, wrong ones, and a room with players. The programs of the engine
//! are built first, and their windows are where nobody sees them.

mod slow {
    use crate::bay::{batch, bay, saved, somebody};
    use authoring::Id;
    use serde_json::json;
    use std::path::Path;
    use std::sync::OnceLock;
    use studio::harness::Harness;
    use studio::play::State;
    use studio::stage::Target;
    use studio::work::Level;
    use window::tool::Button;

    /// Everything that a game needs lies where the installed Studio has it: beside the program.
    fn prepare() {
        static READY: OnceLock<()> = OnceLock::new();
        READY.get_or_init(|| {
            test_games::sample("explorer");
            for name in ["player", "game-host", "session"] {
                test_games::program(name);
            }
        });
    }

    fn ready(root: &Path) -> Harness {
        prepare();
        let mut hands = somebody(Some(root));
        hands.studio.app.rules.backend = "warp".into();
        hands
    }
    fn state(hands: &Harness) -> State {
        hands.studio.app.play.as_ref().unwrap().state.clone()
    }
    /// What the output says, without what is only of interest for a moment.
    fn output(hands: &mut Harness) -> String {
        let lines = hands.work().lines.iter().filter(|l| l.level != Level::Debug);
        lines.map(|l| format!("{}: {}", l.from, l.text)).collect::<Vec<_>>().join("\n")
    }

    #[test]
    #[ignore = "starts a game: dev test --suite slow"]
    fn a_game_runs_in_the_view_and_gives_the_project_back() {
        let root = bay("play").root().to_owned();
        let mut hands = ready(&root);
        hands.blind = false;
        hands.click("South").unwrap();
        hands.settle().unwrap();
        let before = saved(&mut hands);
        let eye = hands.work().view.eye;

        hands.key("F5").unwrap();
        hands
            .until("a picture of the game", |s| {
                let play = s.app.play.as_ref().unwrap();
                assert!(!matches!(play.state, State::Failed(_)), "{:?}", play.state);
                play.seen
            })
            .unwrap();
        assert_eq!(state(&hands), State::Running);
        // The panels show the values of the running game.
        hands.key("Ctrl+3").unwrap();
        hands.click("Tab Live").unwrap();
        hands.click("Table Visitor").unwrap();
        let place = |hands: &Harness| -> Option<Vec<f32>> {
            let play = hands.studio.app.play.as_ref()?;
            let table = play.tables.as_ref()?.tables.get(play.page.table).filter(|t| t.name == "Visitor")?;
            let column = table.columns.iter().position(|c| c.name == "position")?;
            let row = (!play.page.rows.ids.is_empty()).then(|| studio::play::values(table, &play.page.rows, 0))?;
            Some(row[column].split_whitespace().map(|v| v.parse().unwrap()).collect())
        };
        hands.until("the row of the player", |_| true).unwrap();
        while place(&hands).is_none() {
            hands.until("another look", |_| true).unwrap();
        }
        // Nothing moves before somebody clicks into the game, and then it has the keys and the mouse.
        hands.press("W", true).frames(3).unwrap();
        hands.press("W", false).frame().unwrap();
        assert!(!hands.studio.app.play.as_ref().unwrap().holds);
        let world = hands.world();
        hands.click_at(world.center(), Button::Left).unwrap();
        assert!(hands.studio.app.play.as_ref().unwrap().holds && hands.answer.hold);
        let from = place(&hands).unwrap();
        hands.press("W", true).frame().unwrap();
        let mut there = from.clone();
        while (there[0] - from[0]).hypot(there[2] - from[2]) < 1.5 {
            hands.until("somebody walks", |s| s.app.play.is_some()).unwrap();
            there = place(&hands).unwrap();
        }
        hands.press("W", false).key("Escape").unwrap();
        assert!(!hands.studio.app.play.as_ref().unwrap().holds && !hands.answer.hold);

        // One tick after the other.
        hands.key("F8").unwrap();
        let tick = |s: &studio::studio::Studio| s.app.play.as_ref().unwrap().pulse.tick;
        std::thread::sleep(std::time::Duration::from_millis(1200));
        hands.frames(2).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1200));
        hands.frames(2).unwrap();
        let still = tick(&hands.studio);
        for _ in 0..3 {
            hands.key("F9").unwrap();
        }
        hands.until("three more ticks", |s| tick(s) >= still + 3).unwrap();
        assert_eq!(tick(&hands.studio), still + 3);
        hands.key("F8").unwrap();
        hands.until("it goes on", |s| tick(s) > still + 10).unwrap();

        // Somebody goes on with their work. The game does not notice, and the project does not notice the game.
        hands.key("F2").unwrap();
        hands.key("Ctrl+A").unwrap();
        hands.write("Buoy at the pier").unwrap();
        hands.key("Enter").unwrap();
        assert_eq!((state(&hands), hands.work().doc.name(Id(15))), (State::Running, "Buoy at the pier"));
        // The key that has started the game ends it, like the button.
        hands.key("F5").unwrap();
        hands.settle().unwrap();
        assert!(hands.studio.app.play.is_none());
        let work = hands.work();
        assert_eq!((work.view.eye, &work.doc.choice().objects[..]), (eye, &[Target::object(Id(15))][..]));
        hands.key("Ctrl+Z").unwrap();
        assert!(saved(&mut hands) == before);
        hands.studio.end();
        drop(hands);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "starts games: dev test --suite slow"]
    fn games_that_fail_say_why_and_the_project_goes_on() {
        let root = bay("failing").root().to_owned();
        let module = root.join("game.wasm");
        let mut hands = ready(&root);
        // What the game hears, and what the person reads. The first one gets damaged after the project knows it.
        let cases = [("", "damaged"), ("panic in start", "does not start"), ("panic in tick 40", "times in a row")];
        for (n, (argument, why)) in cases.into_iter().enumerate() {
            std::fs::write(&module, test_games::sample("faulty")).unwrap();
            let edits = batch(json!([{"op":"game","scene":"1","module":"game.wasm","argument":argument}])).edits;
            hands.work().doc.apply("Another game", edits).unwrap();
            if argument.is_empty() {
                std::fs::write(&module, b"\0asm and nothing else").unwrap();
            }
            hands.key("F5").unwrap();
            hands
                .until("the end of the game", |s| matches!(s.app.play.as_ref().unwrap().state, State::Failed(_)))
                .unwrap();
            let State::Failed(said) = state(&hands) else { unreachable!() };
            assert!(said.contains(why), "{argument}: {said}");
            let read = output(&mut hands);
            assert!(read.to_lowercase().contains(&said.to_lowercase()), "{read}");
            // Editing never stopped, and one click leads back.
            hands.click("Ground").unwrap();
            let count = hands.work().doc.editor().history().undo.len();
            hands.key("Ctrl+D").unwrap();
            assert_eq!(hands.work().doc.editor().history().undo.len(), count + 1, "case {n}");
            hands.click("Back to the project").unwrap();
            hands.settle().unwrap();
            assert!(hands.studio.app.play.is_none() && hands.place("World").is_ok());
        }
        // The author reads the words of the panic as well.
        assert!(output(&mut hands).contains("panicked"), "{}", output(&mut hands));
        saved(&mut hands);
        hands.studio.end();
        drop(hands);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "starts a room and two players: dev test --suite slow"]
    fn two_players_meet_in_a_room() {
        let root = bay("room").root().to_owned();
        let mut hands = ready(&root);
        let before = saved(&mut hands);
        hands.key("F7").unwrap();
        // The window goes on while programs start.
        let longest = std::cell::Cell::new(std::time::Duration::ZERO);
        let mut last = std::time::Instant::now();
        let fact = |s: &studio::studio::Studio, name: &str, what: &str| -> u64 {
            let lines = &s.app.play.as_ref().unwrap().lines;
            let line = lines.iter().find(|l| &*l.name == name);
            let value = line.and_then(|l| l.facts.iter().find(|(n, _)| *n == what)).map(|(_, v)| v.clone());
            value.and_then(|v| v.split(' ').next().unwrap().parse().ok()).unwrap_or(0)
        };
        hands
            .until("both players in the room", |s| {
                longest.set(longest.get().max(last.elapsed()));
                last = std::time::Instant::now();
                let play = s.app.play.as_ref().unwrap();
                assert!(!matches!(play.state, State::Failed(_)), "{:?}", play.state);
                fact(s, "Room", "Online") == 2 && fact(s, "Player 1", "Tick") > 30 && fact(s, "Player 2", "Tick") > 30
            })
            .unwrap();
        assert!(longest.get() < std::time::Duration::from_secs(1), "the window stood still for {longest:?}");
        // Both of them see both of them.
        assert_eq!((fact(&hands.studio, "Player 1", "Rows"), fact(&hands.studio, "Player 2", "Rows")), (3, 3));
        hands.key("Shift+F5").unwrap();
        hands.settle().unwrap();
        assert!(hands.studio.app.play.is_none() && saved(&mut hands) == before);
        hands.studio.end();
        drop(hands);
        std::fs::remove_dir_all(root).unwrap();
    }
}
