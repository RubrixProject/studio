//! Nothing that somebody has done is lost: neither when a program ends in the middle of its work, nor when two of them
//! work on the same project.
#![allow(clippy::unwrap_used)]
use authoring::{Batch, Editor, Id, Keeper, News, Step, storage, validate};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(20);

fn island(tag: &str) -> Editor {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{tag}-{}-{time}", std::process::id()));
    let mut e = Editor::create(&folder, "Island").unwrap();
    e.apply(
        batch(json!([{"op":"scene","name":"Bay"},{"op":"grid","scene":"1","name":"Pier","counts":[4,1,2],"step":[2,0,2]}])),
        false,
    )
    .unwrap();
    e.save().unwrap();
    e
}
fn batch(edits: Value) -> Batch {
    serde_json::from_value(json!({"version":0,"label":"Work","edits":edits})).unwrap()
}
fn rename(e: &mut Editor, id: u64, name: &str) -> Step {
    Step::Did(e.apply(batch(json!([{"op":"rename","id":id.to_string(),"name":name}])), false).unwrap())
}
fn create(e: &mut Editor, name: &str) -> Step {
    Step::Did(e.apply(batch(json!([{"op":"create","scene":"1","name":name}])), false).unwrap())
}
fn name(e: &Editor, id: u64) -> &str {
    e.project().records.get(&Id(id)).map_or("", |r| r.name())
}
fn journals(root: &Path) -> usize {
    let all = std::fs::read_dir(root.join(storage::CACHE)).unwrap();
    all.filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "journal")).count()
}

#[test]
fn a_program_that_ends_in_the_middle_loses_nothing() {
    let mut e = island("journal");
    let source = std::fs::read(e.root().join("project.json")).unwrap();
    let mut steps = vec![rename(&mut e, 2, "Bollard"), create(&mut e, "Boat"), rename(&mut e, 3, "Net")];
    steps.push(Step::Undid(e.undo().unwrap()));
    steps.push(Step::Undid(e.undo().unwrap()));
    steps.push(Step::Redid(e.redo().unwrap()));
    for step in &steps {
        e.note(step).unwrap();
    }
    assert_eq!(source, std::fs::read(e.root().join("project.json")).unwrap(), "the source waits for a save");
    let (root, wanted, next) = (e.root().to_owned(), e.bytes().unwrap(), e.project().next);
    drop(e);

    let mut again = Editor::open(&root).unwrap();
    assert_eq!((again.bytes().unwrap(), again.unsaved()), (wanted.clone(), 6));
    assert_eq!((name(&again, 2), name(&again, 10), again.project().next), ("Bollard", "Boat", next));
    again.redo().unwrap();
    assert_eq!(name(&again, 3), "Net");
    again.undo().unwrap();

    // The power fails while a line is written, and a step after it never counts.
    let journal = std::fs::read_dir(root.join(storage::CACHE)).unwrap().map(|f| f.unwrap().path());
    let journal = journal.into_iter().find(|f| f.extension().is_some_and(|e| e == "journal")).unwrap();
    let text = std::fs::read_to_string(&journal).unwrap();
    std::fs::write(&journal, format!("{text}did 0123")).unwrap();
    assert_eq!(Editor::open(&root).unwrap().bytes().unwrap(), wanted);
    std::fs::write(&journal, format!("{text}did {}\nundid\n", "7".repeat(64))).unwrap();
    assert_eq!(Editor::open(&root).unwrap().bytes().unwrap(), wanted);

    std::fs::write(&journal, text).unwrap();
    let mut last = Editor::open(&root).unwrap();
    last.save().unwrap();
    assert_eq!((journals(&root), last.unsaved()), (0, 0));
    let fresh = Editor::open(&root).unwrap();
    assert_eq!(fresh.bytes().unwrap(), wanted);
    assert_eq!(std::fs::read(root.join("project.json")).unwrap(), wanted);
    // A list of steps can say their names without reading them.
    let steps = &fresh.history().undo;
    assert!(!steps.is_empty() && steps.iter().all(|p| p.at_hand().is_none() && p.label(&root).unwrap() == "Work"));
    std::fs::remove_dir_all(root).unwrap();
}

/// An agent works on the project while somebody has it open.
#[test]
fn two_editors_share_one_history() {
    let mut mine = island("shared");
    let root = mine.root().to_owned();
    // They change something else than I do, and know what I have done so far.
    let first = rename(&mut mine, 2, "Bollard");
    mine.note(&first).unwrap();
    assert!(mine.is_current());
    let mut theirs = Editor::open(&root).unwrap();
    assert_eq!(name(&theirs, 2), "Bollard");
    rename(&mut theirs, 3, "Theirs");
    theirs.save().unwrap();
    rename(&mut theirs, 4, "Theirs, too");
    theirs.save().unwrap();
    // This step came too late for them.
    let late = rename(&mut mine, 5, "Late");
    mine.note(&late).unwrap();
    assert!(!mine.is_current() && mine.save().unwrap_err().contains("changed on disk"));
    let (change, replaced) = mine.catch_up().unwrap();
    assert_eq!((change.records.keys().map(|id| id.0).collect::<Vec<_>>(), replaced), (vec![3, 4], false));
    assert_eq!([2, 3, 4, 5].map(|id| name(&mine, id)), ["Bollard", "Theirs", "Theirs, too", "Late"]);
    // The step that is not saved is safe again.
    assert_eq!(Editor::open(&root).unwrap().bytes().unwrap(), mine.bytes().unwrap());
    mine.save().unwrap();
    // Everything can be taken back in the order in which it was done.
    for (id, was) in [(5, "Pier 3.0.0"), (4, "Pier 2.0.0"), (3, "Pier 1.0.0"), (2, "Pier 0.0.0")] {
        mine.undo().unwrap();
        assert_eq!(name(&mine, id), was);
    }
    mine.save().unwrap();

    // Both use the next free number for something new. That does not fit together, and nothing is lost either.
    let mut theirs = Editor::open(&root).unwrap();
    create(&mut mine, "My boat");
    create(&mut theirs, "Their boat");
    theirs.save().unwrap();
    let (_, replaced) = mine.catch_up().unwrap();
    assert!(replaced);
    assert_eq!(name(&mine, 10), "My boat");
    mine.undo().unwrap();
    assert_eq!(name(&mine, 10), "Their boat");
    mine.redo().unwrap();
    mine.save().unwrap();
    validate(mine.project()).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

struct Desk {
    editor: Editor,
    keeper: Keeper,
}
impl Desk {
    fn open(root: &Path) -> Desk {
        let keeper = Keeper::new(Editor::open(root).unwrap(), || {}).unwrap();
        Desk { editor: Editor::open(root).unwrap(), keeper }
    }
    fn news(&mut self) -> News {
        let news = self.keeper.wait(LONG).expect("nothing happens");
        match &news {
            News::Saved { revision, steps, .. } => self.editor.was_saved(revision.clone(), *steps),
            News::Changed => self.keeper.catch_up(),
            News::Outside { change, history, revision, unsaved, .. } => {
                self.editor.take_over(change, history.clone(), revision.clone(), *unsaved).unwrap();
            }
            News::Trouble(_) | News::Built(..) => {}
        }
        news
    }
}

#[test]
fn a_keeper_saves_while_somebody_goes_on() {
    let root = island("keeper").root().to_owned();
    let mut desk = Desk::open(&root);
    for n in 0..50 {
        desk.keeper.step(rename(&mut desk.editor, 2, &format!("Post {n}")));
    }
    let undone = desk.editor.undo().unwrap();
    desk.keeper.step(Step::Undid(undone));
    let began = Instant::now();
    assert!(matches!(desk.news(), News::Saved { steps: 51, .. }), "all of them at once");
    assert!(began.elapsed() < Duration::from_secs(5));
    assert_eq!((name(&desk.editor, 2), desk.editor.unsaved()), ("Post 48", 0));
    let wanted = desk.editor.bytes().unwrap();
    assert_eq!(std::fs::read(root.join("project.json")).unwrap(), wanted);
    assert_eq!(desk.editor.revision(), Some(storage::digest(&wanted).as_str()));

    // Somebody else saves. Both copies learn it, and the history belongs to everybody.
    let mut theirs = Editor::open(&root).unwrap();
    theirs.undo().unwrap();
    rename(&mut theirs, 4, "Theirs");
    theirs.save().unwrap();
    assert!(matches!(desk.news(), News::Changed));
    assert!(matches!(desk.news(), News::Outside { replaced: false, unsaved: 0, .. }));
    assert_eq!((name(&desk.editor, 4), name(&desk.editor, 2)), ("Theirs", "Post 47"));
    let back = desk.editor.undo().unwrap();
    desk.keeper.step(Step::Undid(back));
    desk.keeper.build(Id(1));
    assert!(matches!(desk.news(), News::Saved { steps: 1, .. }), "a level is built from what is saved");
    let News::Built(Id(1), Ok(built)) = desk.news() else { panic!("no level") };
    assert_eq!(built.hash, desk.editor.build(Id(1)).unwrap().hash);
    assert_eq!(name(&desk.editor, 4), "Pier 2.0.0");

    // Whoever closes the window does not wait for the clock.
    desk.keeper.step(rename(&mut desk.editor, 5, "Last"));
    let Desk { editor, keeper } = desk;
    keeper.finish().unwrap();
    assert_eq!(std::fs::read(root.join("project.json")).unwrap(), editor.bytes().unwrap());
    assert_eq!(journals(&root), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_one_studio_opens_a_project() {
    let e = island("claimed");
    let claim = storage::claim(e.root()).unwrap();
    assert!(storage::claim(e.root()).unwrap_err().contains("another window"));
    drop(claim);
    storage::claim(e.root()).unwrap();
    std::fs::remove_dir_all(e.root()).unwrap();
}
