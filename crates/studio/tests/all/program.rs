//! The program itself, with its real window. The window is outside of every monitor, so nobody sees it.

use crate::bay::{bay, folder};
use std::process::{Command, Output};

fn start(words: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rubrix-studio")).args(words).output().unwrap()
}

#[test]
fn it_opens_a_project_in_a_window_and_leaves_it_in_order() {
    let root = bay("window").root().to_owned();
    let settings = folder("settings");
    let [project, kept] = [&root, &settings].map(|path| path.to_str().unwrap());
    let before = std::fs::read(root.join("project.json")).unwrap();
    let done = start(&[project, "--away", "1000x640", "--frames", "40", "--backend", "warp", "--settings", kept]);
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    // The next start knows the project, how it was left, and what it looks like.
    let prefs = studio::prefs::Prefs::load(Some(&settings));
    assert_eq!(prefs.recent.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Bay"]);
    let desk = std::fs::read_to_string(root.join(".studio-cache/desk.json")).unwrap();
    assert!(desk.contains(r#""scene":"1""#), "{desk}");
    let cover = scenes::Picture::load(&root.join(".studio-cache/cover.png")).unwrap();
    assert_eq!((cover.width, cover.height), (480, 270));
    let colours: std::collections::BTreeSet<&[u8; 4]> = cover.pixels.as_chunks().0.iter().collect();
    assert!(colours.len() > 100, "the cover shows only {} colours", colours.len());
    assert!(std::fs::read(root.join("project.json")).unwrap() == before);
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(settings).unwrap();
}

#[test]
fn it_says_what_is_wrong_with_its_arguments() {
    for (words, why) in [
        (&["--colour"][..], "--colour"),
        (&["--backend", "metal"], "metal"),
        (&["--away", "wide"], "1280x720"),
        (&["--frames"], "--frames needs a value"),
    ] {
        let done = start(words);
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert_eq!((done.status.code(), said.contains(why)), (Some(2), true), "{words:?}: {said}");
    }
}
