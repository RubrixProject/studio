//! Sheets that lie on everything else for a moment: a new project, settings, keys, and who made this.

use crate::brand::{self, Mark};
use crate::commands::{Command as C, shown};
use crate::gizmo::Tool;
use crate::look::widgets::{ROUND, Weight, button, divide, icon_button, key, wide_button, write};
use crate::look::{Icon, Look, fields, font, places, size, strong};
use crate::prefs::{Prefs, Side, ZOOMS};
use crate::work::{Host, Order, Question};
use egui::{Id as Name, Key, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::{Path, PathBuf};

pub enum Sheet {
    New(NewProject),
    Export(Box<Export>),
    Settings,
    Keys,
    About,
}

#[derive(Default)]
pub struct NewProject {
    pub name: String,
    /// The folder in which the folder of the project will be.
    pub place: PathBuf,
    pub trouble: String,
    begun: bool,
}

impl NewProject {
    pub fn new(prefs: &Prefs) -> NewProject {
        let beside = prefs.recent.first().and_then(|r| r.path.parent()).filter(|p| p.is_dir()).map(Path::to_owned);
        NewProject { place: beside.or_else(home).unwrap_or_default(), ..NewProject::default() }
    }
    /// The folder of the project. Letters that a file system does not like are left out, and then there may be no name.
    pub fn folder(&self) -> Option<PathBuf> {
        let name: String = self.name.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
        Some(name.trim()).filter(|name| !name.is_empty()).map(|name| self.place.join(name))
    }
}

/// Where people keep their work.
fn home() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?);
    let documents = base.join("Documents");
    Some(if documents.is_dir() { documents.join("Rubrix") } else { base.join("Rubrix") })
}

/// What a sheet asks for.
pub enum Wish {
    Stay,
    Close,
    /// Make this project.
    Create(String, PathBuf),
}

pub fn show(ui: &mut Ui, sheet: &mut Sheet, host: &mut Host) -> Wish {
    let look = Look::of(ui);
    let (title, wide) = match sheet {
        Sheet::Export(_) => ("Export game", 480.0),
        Sheet::New(_) => ("New project", 440.0),
        Sheet::Settings => ("Settings", 500.0),
        Sheet::Keys => ("Keys and mouse", 980.0),
        Sheet::About => ("About Rubrix Studio", 460.0),
    };
    let frame = egui::Frame::NONE
        .fill(look.sheet)
        .stroke(Stroke::new(1.0, look.edge))
        .corner_radius(4.0)
        .shadow(ui.style().visuals.window_shadow);
    let shade = egui::Color32::from_black_alpha(if look.dark { 110 } else { 60 });
    let wide = f32::min(wide, ui.ctx().content_rect().width() - 32.0);
    let modal = egui::Modal::new(Name::unique("sheet").with(title)).frame(frame).backdrop_color(shade);
    let response = modal.show(ui.ctx(), |ui| {
        ui.set_width(wide);
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let (head, _) = ui.allocate_exact_size(vec2(wide, 38.0), Sense::hover());
        write(ui, head.with_min_x(head.left() + 16.0), title, strong(14.0), look.text);
        let cross = Rect::from_min_size(pos2(head.right() - 33.0, head.top() + 8.0), vec2(24.0, 22.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cross).id_salt("close"));
        let closed = icon_button(&mut child, Icon::Close, "Close", "Esc").clicked();
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, look.hair());
        let inside = egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 12, bottom: 16 });
        let wish = inside.show(ui, |ui| match sheet {
            Sheet::Export(job) => job.show(ui, host),
            Sheet::New(new) => new_project(ui, new, host),
            Sheet::Settings => settings(ui, host),
            Sheet::Keys => keys(ui),
            Sheet::About => about(ui),
        });
        if closed { Wish::Close } else { wish.inner }
    });
    if response.should_close() && matches!(response.inner, Wish::Stay) { Wish::Close } else { response.inner }
}

fn new_project(ui: &mut Ui, new: &mut NewProject, host: &mut Host) -> Wish {
    let look = Look::of(ui);
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    let label = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).font(font(12.5)).color(look.soft));
    label(ui, "What is it called?");
    let edit = egui::TextEdit::singleline(&mut new.name)
        .id(Name::unique("new name"))
        .font(font(15.0))
        .margin(egui::Margin::symmetric(8, 6))
        .hint_text(RichText::new("Any name, such as Old lighthouse").font(font(15.0)))
        .desired_width(f32::INFINITY);
    let response = ui.add(edit);
    places::note("Project name", response.rect);
    if !std::mem::replace(&mut new.begun, true) {
        response.request_focus();
    }
    if response.changed() {
        new.trouble.clear();
    }
    ui.add_space(6.0);
    label(ui, "It gets a folder of its own here");
    ui.horizontal(|ui| {
        let room = ui.available_width() - 96.0;
        let (rect, _) = ui.allocate_exact_size(vec2(room, 24.0), Sense::hover());
        let path = new.folder().unwrap_or_else(|| new.place.join("")).display().to_string();
        write(ui, rect, path.trim_start_matches(r"\\?\"), font(13.0), look.text);
        if wide_button(ui, Some(Icon::Folder), "Change", Weight::Plain, 88.0).clicked() {
            host.orders.push(Order::Ask(Question::New));
        }
    });
    if !new.trouble.is_empty() {
        ui.label(RichText::new(&new.trouble).font(font(12.5)).color(look.bad));
    }
    ui.add_space(8.0);
    let folder = new.folder();
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let mut wish = Wish::Stay;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let ready = folder.is_some();
        let create = ui.add_enabled_ui(ready, |ui| wide_button(ui, None, "Create", Weight::First, 84.0)).inner;
        places::note("Create", create.rect);
        if let Some(folder) = folder.filter(|_| create.clicked() || enter) {
            let taken = folder.read_dir().is_ok_and(|mut files| files.next().is_some());
            if taken {
                new.trouble = "There is something in this folder already. Choose another name".into();
            } else {
                wish = Wish::Create(new.name.trim().to_owned(), folder);
            }
        }
        if button(ui, None, "Cancel", Weight::Quiet).clicked() {
            wish = Wish::Close;
        }
    });
    wish
}

fn settings(ui: &mut Ui, host: &mut Host) -> Wish {
    let look = Look::of(ui);
    ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
    let label = |ui: &mut Ui, text: &str| {
        let (rect, _) = ui.allocate_exact_size(vec2(150.0, 24.0), Sense::hover());
        write(ui, rect, text, font(13.0), look.soft);
    };
    ui.horizontal(|ui| {
        label(ui, "Printed on");
        for (ink, name) in [(true, "Ink"), (false, "Paper")] {
            let (rect, response) = ui.allocate_exact_size(vec2(112.0, 74.0), Sense::click());
            places::note(name, rect);
            sample(ui, rect, if ink { Look::INK } else { Look::PAPER }, name);
            let line = if host.prefs.ink == ink { look.rubric } else { look.edge };
            let thick = if host.prefs.ink == ink { 2.0 } else { 1.0 };
            ui.painter().rect_stroke(rect, ROUND, Stroke::new(thick, line), StrokeKind::Outside);
            if response.clicked() {
                host.prefs.ink = ink;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        label(ui, "Size of everything");
        let all = ZOOMS.map(|z| (None, format!("{:.0} %", z * 100.0)));
        let now = ZOOMS.iter().position(|z| (z - host.prefs.zoom).abs() < 0.01);
        if let Some(n) = fields::choice(ui, Name::unique("zoom"), 112.0, now, &all) {
            host.prefs.zoom = ZOOMS[n];
        }
        ui.label(RichText::new("On top of your display settings").font(font(12.0)).color(look.faint));
    });
    ui.horizontal(|ui| {
        label(ui, "Flying speed");
        let how = fields::Number { speed: 0.1, digits: 1, unit: "m/s", range: (0.2, 400.0), ..Default::default() };
        let touch = fields::number(ui, Name::unique("settings speed"), 112.0, Some(host.prefs.speed), how);
        if let fields::Touch::Trying(entry) | fields::Touch::Done(entry) = touch {
            host.prefs.speed = entry.on(host.prefs.speed).clamp(0.2, 400.0);
        }
        ui.label(RichText::new("Or the wheel while you fly").font(font(12.0)).color(look.faint));
    });
    ui.horizontal(|ui| {
        label(ui, "Panels");
        if button(ui, Some(Icon::Reset), "Put them back", Weight::Plain).clicked() {
            let usual = Prefs::default();
            let Prefs { left, right, drawer, split, .. } = usual;
            (host.prefs.left, host.prefs.right, host.prefs.split) = (left, right, split);
            host.prefs.drawer = Side { open: host.prefs.drawer.open, ..drawer };
        }
    });
    Wish::Stay
}

/// A small window in these colours.
fn sample(ui: &Ui, rect: Rect, look: Look, name: &str) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, ROUND, look.ground);
    painter.rect_filled(rect.with_max_y(rect.top() + 9.0), 0.0, look.bar);
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.left(), rect.top() + 10.0), pos2(rect.left() + 34.0, rect.bottom())),
        0.0,
        look.panel,
    );
    for n in 0..4 {
        let y = rect.top() + 16.0 + 9.0 * n as f32;
        if n == 1 {
            let row = Rect::from_min_size(pos2(rect.left(), y - 2.5), vec2(34.0, 8.0));
            painter.rect_filled(row, 0.0, look.chosen);
            painter.rect_filled(row.with_max_x(row.left() + 1.5), 0.0, look.rubric);
        }
        let line = Rect::from_min_size(pos2(rect.left() + 6.0, y), vec2(if n % 2 == 0 { 20.0 } else { 15.0 }, 2.5));
        painter.rect_filled(line, 0.0, if n == 1 { look.text } else { look.faint });
    }
    painter.text(
        pos2(rect.left() + 73.0, rect.center().y + 5.0),
        egui::Align2::CENTER_CENTER,
        name,
        strong(13.0),
        look.text,
    );
}

const MOUSE: [(&str, &str, &str); 13] = [
    ("Look around", "Right button", ""),
    ("Fly", "Right button", "W A S D, Q down, E up"),
    ("Fly faster or slower", "Right button", "Shift, Ctrl, or the wheel"),
    ("Move sideways", "Middle button", ""),
    ("Nearer or farther", "Wheel", ""),
    ("Go around it", "Alt + left button", ""),
    ("Choose", "Click", "Ctrl or Shift for more"),
    ("Choose what lies behind", "Alt + click", ""),
    ("Into an instance", "Double click", ""),
    ("Choose many", "Drag a frame", "Alt: all that it touches"),
    ("Move over the ground", "Drag it", "Shift keeps its height"),
    ("Move and copy", "Alt + drag a handle", ""),
    ("Steps, or none", "Ctrl while you drag", ""),
];

const NUMBERS: [(&str, &str, &str); 3] = [
    ("Change it", "Drag sideways", "Shift for finer steps"),
    ("Write it", "Click", "12, +2, -=2 or *1.5"),
    ("Leave it as it was", "Esc", ""),
];

const TOOLS: [C; 7] =
    [C::Take(Tool::Select), C::Take(Tool::Move), C::Take(Tool::Turn), C::Take(Tool::Size), C::Space, C::Snap, C::Grid];
const OBJECTS: [C; 12] = [
    C::Duplicate,
    C::Delete,
    C::Rename,
    C::Group,
    C::Ungroup,
    C::MakeTemplate,
    C::Drop,
    C::Hide,
    C::ShowAll,
    C::Lock,
    C::ChooseParent,
    C::ChooseChild,
];
const VIEW: [C; 5] = [C::Frame, C::FrameAll, C::LeftSide, C::RightSide, C::Drawer];
const EVERYTHING: [C; 8] = [C::Search, C::Undo, C::Redo, C::Play, C::PlayWindow, C::PlayTogether, C::Stop, C::Keys];

fn keys(ui: &mut Ui) -> Wish {
    let look = Look::of(ui);
    const GAP: f32 = 28.0;
    let room = ui.available_width();
    // Narrow windows have two columns, and what does not fit is further down.
    let across = if room > 860.0 { 3 } else { 2 };
    let wide = ((room - GAP * (across - 1) as f32) / across as f32).floor();
    let high = (ui.ctx().content_rect().height() - 130.0).clamp(200.0, 520.0);
    let known = |ui: &mut Ui, name: &str, commands: &[C]| {
        head(ui, name, &look);
        for command in commands {
            let spec = command.spec();
            line(ui, wide, spec.name, &shown(spec.keys), "", &look);
        }
    };
    let other = |ui: &mut Ui, name: &str, lines: &[(&str, &str, &str)]| {
        head(ui, name, &look);
        lines.iter().for_each(|(what, with, more)| line(ui, wide, what, with, more, &look));
    };
    ScrollArea::vertical().id_salt("keys").min_scrolled_height(high).max_height(high).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for column in 0..across {
                if column > 0 {
                    ui.add_space(GAP);
                }
                ui.allocate_ui_with_layout(vec2(wide, 10.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(wide);
                    if column == 0 {
                        other(ui, "In the world", &MOUSE);
                        other(ui, "In fields with numbers", &NUMBERS);
                    }
                    if column == 1 {
                        known(ui, "Tools", &TOOLS);
                        known(ui, "Objects", &OBJECTS);
                        line(ui, wide, "A small step", "Arrow keys", "Shift for a tenth of it", &look);
                    }
                    if column + 1 == across {
                        known(ui, "The view", &VIEW);
                        known(ui, "Everything", &EVERYTHING);
                    }
                });
            }
        });
    });
    Wish::Stay
}

fn head(ui: &mut Ui, text: &str, look: &Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::hover());
    write(ui, rect.with_min_y(rect.top() + 5.0), text, strong(12.5), look.rubric);
}

fn line(ui: &mut Ui, width: f32, what: &str, with: &str, more: &str, look: &Look) {
    let high = if more.is_empty() { size::ROW } else { size::ROW + 14.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, high), Sense::hover());
    let first = rect.with_max_y(rect.top() + size::ROW);
    write(ui, first.with_max_x(first.left() + width * 0.52), what, font(13.0), look.text);
    let mut x = rect.left() + width * 0.54;
    for (n, part) in with.split('+').enumerate() {
        // A plus as the last key stands for itself.
        let part = if part.is_empty() { "+" } else { part.trim() };
        if n > 0
            && with.ends_with('+')
            && part == "+"
            && x > rect.left() + width * 0.54
            && with.matches('+').count() < n + 1
        {
            continue;
        }
        x += key(ui, pos2(x, first.center().y - 8.0), part, look) + 4.0;
    }
    if !more.is_empty() {
        let second = Rect::from_min_max(pos2(rect.left() + width * 0.54, first.bottom() - 3.0), rect.max);
        write(ui, second, more, font(12.0), look.faint);
    }
}

fn about(ui: &mut Ui) -> Wish {
    let look = Look::of(ui);
    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
    brand::lockup(ui.painter(), rect.min + vec2(0.0, 6.0), 46.0, &look);
    let text = |ui: &mut Ui, text: &str, ink| ui.label(RichText::new(text).font(font(13.0)).color(ink));
    text(
        ui,
        concat!("Version ", env!("CARGO_PKG_VERSION"), ", before the first release. It will be free and open source."),
        look.text,
    );
    text(ui, "A rubric is the red mark that says where something begins.", look.soft);
    ui.add_space(6.0);
    divide(ui);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        for (mark, name) in
            [(Mark::Project, "Rubrix Project"), (Mark::Studio, "Rubrix Studio"), (Mark::Engine, "Rubrix Engine")]
        {
            let (rect, _) = ui.allocate_exact_size(vec2(130.0, 74.0), Sense::hover());
            let place = Rect::from_center_size(rect.center() - vec2(0.0, 12.0), vec2(42.0, 42.0));
            brand::paint(ui.painter(), mark, place, look.text);
            ui.painter().text(
                pos2(rect.center().x, rect.bottom() - 9.0),
                egui::Align2::CENTER_CENTER,
                name,
                font(12.0),
                look.soft,
            );
        }
    });
    divide(ui);
    text(ui, "Rubrix Project contributors · AGPL-3.0-only · No warranty", look.soft);
    text(ui, "Source and licences: github.com/RubrixProject/studio", look.soft);
    text(ui, "The letters are Hanken Grotesk, under the SIL Open Font License 1.1.", look.soft);
    text(ui, "Made with egui, wgpu, Wasmtime, Rapier and many other open libraries.", look.soft);
    Wish::Stay
}

/// A background export uses exactly the saved revision that was on screen.
pub struct Export {
    root: PathBuf,
    scene: authoring::Id,
    revision: Option<String>,
    title: String,
    creator: String,
    slug: String,
    version: String,
    description: String,
    camera: String,
    work: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    result: Option<Result<String, String>>,
}
impl Export {
    pub fn new(editor: &authoring::Editor, scene: authoring::Id) -> Self {
        let title = editor.project().name.clone();
        Self {
            root: editor.root().into(),
            scene,
            revision: editor.revision().map(str::to_string),
            slug: kit::export::slug(&title),
            title,
            creator: "Independent creator".into(),
            version: "1".into(),
            description: String::new(),
            camera: String::new(),
            work: None,
            result: None,
        }
    }
    fn show(&mut self, ui: &mut Ui, host: &mut Host) -> Wish {
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        if let Some(job) = &self.work {
            use std::sync::mpsc::TryRecvError;
            match job.try_recv() {
                Ok(r) => self.result = Some(r),
                Err(TryRecvError::Disconnected) => self.result = Some(Err("Export stopped. Try again.".into())),
                Err(TryRecvError::Empty) => {
                    ui.label("Checking the game and drawing its cover…");
                    return Wish::Stay;
                }
            }
            self.work = None;
        }
        if let Some(Ok(file)) = &self.result {
            ui.label("Your signed game is ready. Share this file with players.");
            ui.label(file);
            if button(ui, Some(Icon::Folder), "Show exports", Weight::First).clicked() {
                host.orders.push(Order::Show(self.root.join(".studio-cache/exports")));
            }
            return Wish::Stay;
        }
        for (name, value) in [
            ("Game title", &mut self.title),
            ("Creator", &mut self.creator),
            ("Description", &mut self.description),
            ("Game ID  ·  keep this for updates", &mut self.slug),
            ("Release number", &mut self.version),
            ("Cover camera ID  ·  leave empty for an automatic view", &mut self.camera),
        ] {
            ui.label(RichText::new(name).color(Look::of(ui).soft));
            ui.add(
                egui::TextEdit::singleline(value).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(7, 4)),
            );
        }
        ui.add_space(6.);
        ui.label("Studio signs this release with your local creator key. Only the playable scene, game module and cover are included.");
        if let Some(Err(e)) = &self.result {
            ui.colored_label(Look::of(ui).bad, e);
        }
        if button(ui, None, "Export .rbix", Weight::First).clicked() {
            let Ok(version) = self.version.parse() else {
                self.result = Some(Err("Use a positive release number.".into()));
                return Wish::Stay;
            };
            let camera = if self.camera.is_empty() {
                None
            } else if let Ok(id) = self.camera.parse() {
                Some(authoring::Id(id))
            } else {
                self.result = Some(Err("Use a numeric camera ID.".into()));
                return Wish::Stay;
            };
            let options = kit::export::Options {
                slug: Some(self.slug.clone()),
                title: Some(self.title.clone()),
                version: Some(version),
                creator: Some(self.creator.clone()),
                description: self.description.clone(),
                camera,
                folder: false,
            };
            let (send, recv) = std::sync::mpsc::channel();
            self.work = Some(recv);
            let (root, scene, revision, wake) =
                (self.root.clone(), self.scene, self.revision.clone(), host.wake.clone());
            std::thread::spawn(move || {
                let result = authoring::Editor::open(&root).and_then(|editor| {
                    if editor.revision() != revision.as_deref() || editor.unsaved() != 0 {
                        return Err("The project changed. Close this sheet and export again.".into());
                    }
                    let info = kit::export::make(&editor, scene, options)?;
                    Ok(info["file"].as_str().ok_or("Missing export")?.to_owned())
                });
                let _ = send.send(result);
                wake();
            });
        }
        Wish::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_folder() {
        let folder = |name: &str| NewProject { name: name.into(), place: "work".into(), ..Default::default() }.folder();
        let inside = |name: &str| Some(Path::new("work").join(name));
        assert_eq!(folder(" Harbour: at / night? "), inside("Harbour at  night"));
        assert_eq!(folder("../../etc"), inside("etc"));
        assert_eq!(folder("K\u{fc}ste 2"), inside("K\u{fc}ste 2"));
        // Nothing is left that could be a folder. It must not become the one above.
        assert_eq!([folder(" ?! "), folder("")], [None, None]);
    }
}
