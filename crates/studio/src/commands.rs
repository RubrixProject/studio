//! Everything that somebody can tell Studio to do. Menus, keys and the search all read this one list, so a command has
//! the same name, sign and keys everywhere.

use crate::actions::New;
use crate::gizmo::Tool;
use crate::look::Icon;
use authoring::Shape;
use egui::{Event, Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    NewProject,
    OpenProject,
    CloseProject,
    Save,
    Export,
    ShowFolder,
    Import,
    Undo,
    Redo,
    Copy,
    Paste,
    Duplicate,
    Delete,
    Rename,
    ChooseAll,
    ChooseNothing,
    ChooseParent,
    ChooseChild,
    Group,
    Ungroup,
    MakeTemplate,
    EditTemplate,
    Leave,
    Drop,
    Hide,
    ShowAll,
    Lock,
    Take(Tool),
    Space,
    Snap,
    Grid,
    Signs,
    Solids,
    Frame,
    FrameAll,
    LeftSide,
    RightSide,
    Drawer,
    Theme,
    Larger,
    Smaller,
    Add(New),
    NewMaterial,
    NewScene,
    Play,
    PlayWindow,
    PlayTogether,
    Stop,
    Restart,
    Pause,
    Step,
    Output,
    Search,
    Keys,
    Settings,
    About,
}

pub struct Spec {
    pub command: Command,
    pub name: &'static str,
    pub keys: &'static str,
    pub icon: Option<Icon>,
    /// A sentence for people who do not know it yet.
    pub more: &'static str,
}

const fn one(command: Command, name: &'static str, keys: &'static str, icon: Option<Icon>, more: &'static str) -> Spec {
    Spec { command, name, keys, icon, more }
}

use Command as C;
pub const ALL: &[Spec] = &[
    one(
        C::NewProject,
        "New project",
        "Ctrl+Shift+N",
        Some(Icon::File),
        "Starts with a ground, a sun and a place to stand",
    ),
    one(C::OpenProject, "Open project", "Ctrl+O", Some(Icon::Folder), "Choose the folder of a project"),
    one(C::CloseProject, "Close project", "", None, "Back to the list of projects"),
    one(C::Save, "Save now", "Ctrl+S", None, "Studio saves by itself. This does not wait for it"),
    one(C::Export, "Export game…", "", Some(Icon::Outside), "Make a signed .rbix file for Rubrix Launcher"),
    one(C::ShowFolder, "Show in file manager", "", Some(Icon::Outside), "Opens the folder of this project"),
    one(C::Import, "Import files", "Ctrl+I", Some(Icon::Import), "Models as glTF or GLB, images as PNG or JPEG"),
    one(C::Undo, "Undo", "Ctrl+Z", Some(Icon::Undo), ""),
    one(C::Redo, "Redo", "Ctrl+Y", Some(Icon::Redo), ""),
    one(C::Copy, "Copy", "Ctrl+C", Some(Icon::Copy), ""),
    one(C::Paste, "Paste", "Ctrl+V", None, "At the same place, into the same scene"),
    one(C::Duplicate, "Duplicate", "Ctrl+D", Some(Icon::Copy), "At the same place. Or hold Alt and drag a handle"),
    one(C::Delete, "Delete", "Delete", Some(Icon::Trash), ""),
    one(C::Rename, "Rename", "F2", Some(Icon::Pencil), ""),
    one(C::ChooseAll, "Choose all", "Ctrl+A", None, "Everything next to what is chosen now"),
    one(C::ChooseNothing, "Choose nothing", "Escape", None, ""),
    one(C::ChooseParent, "Choose what it lies in", "Shift+Enter", None, "One step up in the explorer"),
    one(C::ChooseChild, "Choose what lies in it", "Enter", None, "One step down in the explorer"),
    one(C::Group, "Group", "Ctrl+G", Some(Icon::Group), "Puts the chosen objects into a new one"),
    one(C::Ungroup, "Ungroup", "Ctrl+Shift+G", None, "Takes the group away and leaves what is in it"),
    one(
        C::MakeTemplate,
        "Make a template",
        "Ctrl+T",
        Some(Icon::Template),
        "Then use it many times, and change all of them at once",
    ),
    one(C::EditTemplate, "Edit template", "", Some(Icon::Pencil), "Opens the template of this instance by itself"),
    one(C::Leave, "Back to the scene", "", Some(Icon::Left), "Closes the template"),
    one(C::Drop, "Drop to the ground", "End", Some(Icon::Drop), "Down until something is below"),
    one(C::Hide, "Hide or show", "H", Some(Icon::Eye), "Only for you. The game still has it"),
    one(C::ShowAll, "Show everything", "Shift+H", None, "Whatever was hidden can be seen again"),
    one(C::Lock, "Lock or unlock", "L", Some(Icon::Lock), "A click in the world does not reach it any more"),
    one(C::Take(Tool::Select), "Choose", "Q", Some(Icon::Select), "Without handles. Drag things over the ground"),
    one(C::Take(Tool::Move), "Move", "W", Some(Icon::Move), ""),
    one(C::Take(Tool::Turn), "Turn", "E", Some(Icon::Rotate), ""),
    one(C::Take(Tool::Size), "Resize", "R", Some(Icon::Resize), ""),
    one(C::Space, "World or own axes", "X", Some(Icon::Local), "Which way the handles point"),
    one(C::Snap, "Snap", "S", Some(Icon::Snap), "Move and turn in steps. Hold Ctrl for the opposite"),
    one(C::Grid, "Grid", "G", Some(Icon::Grid), ""),
    one(C::Signs, "Signs of lamps and cameras", "", Some(Icon::Lamp), "Things that nobody sees in the game"),
    one(C::Solids, "Solid forms", "", Some(Icon::Solid), "What players bump into"),
    one(C::Frame, "Look at it", "F", Some(Icon::Focus), "Flies to what is chosen"),
    one(C::FrameAll, "Look at everything", "Shift+F", None, ""),
    one(C::LeftSide, "Explorer and library", "Ctrl+1", Some(Icon::LeftSide), ""),
    one(C::RightSide, "Properties", "Ctrl+2", Some(Icon::RightSide), ""),
    one(C::Drawer, "Output and history", "Ctrl+3", Some(Icon::BelowSide), ""),
    one(C::Theme, "Ink or paper", "", None, "Dark or light"),
    one(C::Larger, "Larger letters", "Ctrl+Plus", None, ""),
    one(C::Smaller, "Smaller letters", "Ctrl+Minus", None, ""),
    one(C::Add(New::Shape(Shape::Block)), "Add a block", "", Some(Icon::Block), ""),
    one(C::Add(New::Shape(Shape::Wedge)), "Add a wedge", "", Some(Icon::Wedge), ""),
    one(C::Add(New::Shape(Shape::Ball)), "Add a ball", "", Some(Icon::Ball), ""),
    one(C::Add(New::Shape(Shape::Cylinder)), "Add a cylinder", "", Some(Icon::Cylinder), ""),
    one(C::Add(New::Shape(Shape::Capsule)), "Add a capsule", "", Some(Icon::Capsule), ""),
    one(C::Add(New::Shape(Shape::Cone)), "Add a cone", "", Some(Icon::Cone), ""),
    one(C::Add(New::Shape(Shape::Plane)), "Add a plane", "", Some(Icon::Plane), ""),
    one(C::Add(New::Lamp), "Add a lamp", "", Some(Icon::Lamp), ""),
    one(C::Add(New::Camera), "Add a camera", "", Some(Icon::Camera), ""),
    one(C::Add(New::Empty), "Add an empty group", "", Some(Icon::Group), ""),
    one(C::NewMaterial, "New material", "", Some(Icon::Material), "Colour, shine and glow that many things share"),
    one(C::NewScene, "New scene", "", Some(Icon::Scene), ""),
    one(C::Play, "Play here", "F5", Some(Icon::Play), "Runs the game in this view. Your project stays as it is"),
    one(C::PlayWindow, "Play in a window", "F6", Some(Icon::Window), "The way players will see it"),
    one(
        C::PlayTogether,
        "Play with two players",
        "F7",
        Some(Icon::People),
        "A room on this computer, and a window for each player",
    ),
    one(C::Stop, "Stop", "Shift+F5", Some(Icon::Stop), "Ends the game, wherever it runs. F5 does it as well"),
    one(
        C::Restart,
        "Start again",
        "Ctrl+F5",
        Some(Icon::Again),
        "The game, with everything that you have changed since",
    ),
    one(C::Pause, "Pause or go on", "F8", Some(Icon::Pause), "Only a game that runs in this view"),
    one(C::Step, "One tick", "F9", Some(Icon::Right), "While the game is paused"),
    one(C::Output, "Show the output", "", Some(Icon::Output), "What the game has written"),
    one(C::Search, "Find or do something", "Ctrl+K", Some(Icon::Search), ""),
    one(C::Keys, "Keys and mouse", "F1", None, "Everything on one page"),
    one(C::Settings, "Settings", "Ctrl+Comma", Some(Icon::Settings), ""),
    one(C::About, "About Rubrix Studio", "", None, ""),
];

impl Command {
    pub fn spec(self) -> &'static Spec {
        const NONE: Spec = one(Command::About, "", "", None, "");
        ALL.iter().find(|s| s.command == self).unwrap_or(&NONE)
    }
    /// The keys as people write them.
    pub fn keys(self) -> String {
        shown(self.spec().keys)
    }
}

pub fn shown(keys: &str) -> String {
    keys.replace("Plus", "+")
        .replace("Minus", "\u{2212}")
        .replace("Comma", ",")
        .replace("Escape", "Esc")
        .replace("Delete", "Del")
}

/// `Ctrl+Shift+G` as modifiers and a key.
pub fn parse(keys: &str) -> Option<(Modifiers, Key)> {
    let mut held = Modifiers::NONE;
    let mut parts = keys.split('+').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return Some((held, Key::from_name(part)?));
        }
        match part {
            "Ctrl" => held.command = true,
            "Shift" => held.shift = true,
            "Alt" => held.alt = true,
            _ => return None,
        }
    }
    None
}

/// Keys that work as well, because other programs have them.
const ALSO: &[(&str, Command)] = &[
    ("Ctrl+Shift+Z", Command::Redo),
    ("Backspace", Command::Delete),
    ("Ctrl+Equals", Command::Larger),
    ("Ctrl+P", Command::Search),
    ("Ctrl+Shift+P", Command::Search),
];

/// The commands whose keys were pressed since the last frame. While somebody writes, only those with Ctrl or a function
/// key count, and the ones that every field of text needs for itself do not.
pub fn pressed(ctx: &egui::Context, writing: bool) -> Vec<Command> {
    static KEYS: std::sync::LazyLock<Vec<(Modifiers, Key, Command)>> = std::sync::LazyLock::new(|| {
        let all = ALL.iter().map(|s| (s.keys, s.command)).chain(ALSO.iter().copied());
        all.filter_map(|(keys, command)| parse(keys).map(|(held, key)| (held, key, command))).collect()
    });
    let mut found = Vec::new();
    ctx.input(|input| {
        for event in &input.events {
            let (key, held, repeat) = match event {
                Event::Key { key, pressed: true, modifiers, repeat, .. } => (*key, *modifiers, *repeat),
                // egui makes these out of the keys, because they mean something else on every system.
                Event::Copy => (Key::C, Modifiers::COMMAND, false),
                Event::Paste(_) => (Key::V, Modifiers::COMMAND, false),
                _ => continue,
            };
            let own = matches!(key, Key::Z | Key::Y | Key::A | Key::C | Key::V | Key::X);
            let function = key.name().starts_with('F') && key.name().len() > 1;
            if writing && (own || !(held.command || function) || key == Key::Escape) {
                continue;
            }
            let same = |m: &Modifiers| m.command == held.command && m.shift == held.shift && m.alt == held.alt;
            if let Some((.., command)) = KEYS.iter().find(|(m, k, _)| *k == key && same(m)) {
                // A key that stays down goes back many steps, but it does not open many windows.
                if !repeat || matches!(command, Command::Undo | Command::Redo) {
                    found.push(*command);
                }
            }
        }
    });
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn no_two_commands_share_keys_and_every_key_exists() {
        let mut seen = std::collections::HashMap::new();
        for (keys, command) in ALL.iter().map(|s| (s.keys, s.command)).chain(ALSO.iter().copied()) {
            if keys.is_empty() {
                continue;
            }
            let (held, key) = parse(keys).unwrap_or_else(|| panic!("{keys} of {command:?}"));
            let old = seen.insert((held.command, held.shift, held.alt, key), command);
            assert_eq!(old, None, "{keys}");
        }
        for spec in ALL {
            assert_eq!(spec.command.spec().name, spec.name);
            assert!(!spec.name.is_empty() && !spec.name.ends_with('.') && !spec.more.ends_with('.'), "{}", spec.name);
        }
    }

    #[test]
    fn keys_belong_to_whoever_writes() {
        let press = |key, held: Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: held,
        };
        let run = |events: Vec<Event>, writing| {
            // Always a new one, because nobody lets go of the keys here.
            let ctx = egui::Context::default();
            let mut found = Vec::new();
            let raw = egui::RawInput { events, ..Default::default() };
            // egui may draw a frame twice, but it tells the keys only once.
            ctx.run_ui(raw, |ui| found.extend(pressed(ui.ctx(), writing))).textures_delta.clear();
            found
        };
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let all = || {
            vec![
                press(Key::W, Modifiers::NONE),
                press(Key::Z, ctrl),
                press(Key::K, ctrl),
                press(Key::F5, Modifiers::NONE),
                press(Key::Delete, Modifiers::NONE),
            ]
        };
        assert_eq!(run(all(), false), [C::Take(Tool::Move), C::Undo, C::Search, C::Play, C::Delete]);
        assert_eq!(run(all(), true), [C::Search, C::Play]);
        assert_eq!(
            run(vec![press(Key::G, ctrl | Modifiers::SHIFT), press(Key::G, ctrl | Modifiers::ALT)], false),
            [C::Ungroup]
        );
    }
}
