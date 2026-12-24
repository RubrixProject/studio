//! Studio as a whole: the page that is shown, where its panels are, and what every command does.
//!
//! It knows neither a window nor a graphics card. Whatever only they can do is an [`Order`], or a field that the core
//! reads after each frame.

use crate::actions;
use crate::camera::Eye;
use crate::commands::{self, Command};
use crate::document::{Choice, Desk, Note, Saving};
use crate::look::{Look, size, widgets};
use crate::panels::{bar, count, drawer, explorer, game, library, menus, palette, properties, sheets, start};
use crate::play::{Kind, Play, Rules, State};
use crate::prefs::{Prefs, ZOOMS};
use crate::stage::Target;
use crate::work::{Act, Host, Left, Level, Order, Outside, Question, Tone, Work, sentence};
use crate::{brand, viewport};
use authoring::{Asset, Batch, Body, Edit, Editor, Id, Parts, Record, Shape, Transform, VERSION, Visual, storage};
use egui::{Context, Key, Rect, Ui, UiBuilder, pos2, vec2};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

pub enum Page {
    Start,
    Opening { name: String, path: PathBuf, project: Receiver<Result<Box<Work>, String>> },
    Work(Box<Work>),
}

/// The place of a file in the project and what is in it, or why it cannot be used.
type Found = Result<(String, Asset), String>;

/// Files that somebody has brought, after a thread has read them.
struct Brought {
    /// Each with its name for people.
    files: Vec<(String, Found)>,
    /// These were in the project already.
    again: Vec<Id>,
}

pub struct App {
    pub host: Host,
    pub page: Page,
    pub play: Option<Play>,
    pub rules: Rules,
    start: start::State,
    palette: Option<palette::Palette>,
    sheet: Option<sheets::Sheet>,
    /// Where the settings live. Nowhere for tests.
    folder: Option<PathBuf>,
    kept: Prefs,
    keep_at: Option<f64>,
    installed: Option<(bool, f32)>,
    /// Somebody was writing at the end of the last frame.
    wrote: bool,
    brought: Option<Receiver<Brought>>,
    /// So many files lie above the window right now.
    pub files_above: usize,
    /// A project that was closed. Its last picture and its last changes still have to get to the disk. The other half
    /// is gone when that is done.
    pub leaving: Option<(Box<Work>, Sender<()>)>,
    closed: Option<Receiver<()>>,
    /// Counts opened projects.
    pub opened: u64,
    /// For threads that nobody listens to any more: what went wrong there.
    pub trouble: Sender<String>,
    troubles: Receiver<String>,
    /// Where the world is, in points.
    pub world: Rect,
    pub quits: bool,
}

/// A piece of the window with panels of its own.
fn part<R>(ui: &mut Ui, rect: Rect, name: &str, show: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    show(&mut child)
}

impl App {
    pub fn new(host: Host, folder: Option<PathBuf>, rules: Rules) -> App {
        let (trouble, troubles) = channel();
        App {
            kept: host.prefs.clone(),
            host,
            page: Page::Start,
            play: None,
            rules,
            start: start::State::default(),
            palette: None,
            sheet: None,
            folder,
            keep_at: None,
            installed: None,
            wrote: false,
            brought: None,
            files_above: 0,
            leaving: None,
            closed: None,
            opened: 0,
            trouble,
            troubles,
            world: Rect::ZERO,
            quits: false,
        }
    }

    pub fn work(&self) -> Option<&Work> {
        if let Page::Work(work) = &self.page { Some(work) } else { None }
    }
    pub fn work_mut(&mut self) -> Option<&mut Work> {
        if let Page::Work(work) = &mut self.page { Some(work) } else { None }
    }

    /// Everything about how it looks has to be told again, because the panels have forgotten it.
    pub fn look_again(&mut self) {
        self.installed = None;
        self.opened += 1;
        self.start.forget();
    }

    /// For the bar of the window.
    pub fn title(&self) -> String {
        match &self.page {
            Page::Start => "Rubrix Studio".into(),
            Page::Opening { name, .. } => format!("{name} \u{b7} Rubrix Studio"),
            Page::Work(work) => format!("{} \u{b7} Rubrix Studio", work.doc.project().name),
        }
    }

    // ------------------------------------------------------------------------------------------------ projects

    /// Opens a project. Its page appears as soon as everything was read.
    pub fn open(&mut self, path: &Path) {
        self.close();
        let name = start::remembered(path, &self.host.prefs.recent);
        let (tell, project) = channel();
        let (root, wake) = (path.to_owned(), self.host.wake.clone());
        let closed = self.closed.take();
        std::thread::spawn(move || {
            // It may be the same project that is on its way to the disk right now. Nobody sends anything, but at the
            // end the other half is gone.
            if let Some(closed) = closed {
                let _ = closed.recv();
            }
            let news = wake.clone();
            let work = Work::open(&root, move || news()).map(Box::new);
            let _ = tell.send(work);
            wake();
        });
        (self.palette, self.sheet) = (None, None);
        self.page = Page::Opening { name, path: path.to_owned(), project };
    }

    /// Leaves the project. The core brings the rest of it to the disk.
    pub fn close(&mut self) {
        self.play = None;
        self.brought = None;
        self.host.hold = false;
        if let Page::Work(mut work) = std::mem::replace(&mut self.page, Page::Start) {
            work.finish(&mut self.host);
            work.leave();
            work.keep_eye();
            let (half, closed) = channel();
            (self.leaving, self.closed) = (Some((work, half)), Some(closed));
        }
        self.host.notices.clear();
        self.start.forget();
    }

    /// Makes a project with a first scene, and opens it.
    fn create(&mut self, name: &str, folder: &Path) -> Result<(), String> {
        let mut editor = Editor::create(folder, name)?;
        let batch =
            Batch { version: VERSION, label: "Begin".into(), edits: first_scene(1), preview: false, expected: None };
        editor.apply(batch, false)?;
        editor.save()?;
        Desk { eyes: [(Id(1), first_look())].into(), ..Desk::default() }.keep(folder)?;
        self.open(folder);
        Ok(())
    }

    /// What somebody has answered to a [`Question`]. Nothing if they have changed their mind.
    pub fn answer(&mut self, question: Question, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else { return };
        match question {
            Question::Open => {
                // Some people choose the file and others its folder.
                let folder = if first.is_file() { first.parent().unwrap_or(first) } else { first };
                self.open(folder);
            }
            Question::New => {
                if let Some(sheets::Sheet::New(new)) = &mut self.sheet {
                    new.place = first.clone();
                }
            }
            Question::Import => self.import(paths),
        }
    }

    // ------------------------------------------------------------------------------------------------- files

    /// Reads files in the background. They become one step when all of them are there.
    pub fn import(&mut self, paths: Vec<PathBuf>) {
        let Page::Work(work) = &self.page else {
            // Whoever drops a project on the first page wants to open it.
            if let Some(path) = paths.first() {
                self.answer(Question::Open, vec![path.clone()]);
            }
            return;
        };
        let root = work.doc.editor().root().to_owned();
        self.bring(move || {
            let read = |path: PathBuf| {
                let name = path.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                (name, storage::import_from(&root, &path))
            };
            Brought { files: paths.into_iter().map(read).collect(), again: Vec::new() }
        });
    }

    fn import_again(&mut self, ids: Vec<Id>) {
        let Page::Work(work) = &self.page else { return };
        let root = work.doc.editor().root().to_owned();
        let sources: Vec<(Id, String, String)> = ids
            .into_iter()
            .filter_map(|id| match work.doc.record(id) {
                Some(Record::Asset { name, asset }) => Some((id, name.clone(), asset.source.clone())),
                _ => None,
            })
            .collect();
        self.bring(move || {
            let again = sources.iter().map(|(id, ..)| *id).collect();
            let files = sources.into_iter().map(|(_, name, source)| {
                let asset = storage::model_asset(&root, &source).map(|asset| (source, asset));
                (name, asset)
            });
            Brought { files: files.collect(), again }
        });
    }

    fn bring(&mut self, read: impl FnOnce() -> Brought + Send + 'static) {
        if self.brought.is_some() {
            return self.host.tell("Other files are still being read. Try again in a moment");
        }
        let (tell, brought) = channel();
        let wake = self.host.wake.clone();
        std::thread::spawn(move || {
            let _ = tell.send(read());
            wake();
        });
        self.brought = Some(brought);
    }

    fn take_files(&mut self) {
        let Some(waiting) = &self.brought else { return };
        let brought = match waiting.try_recv() {
            Ok(brought) => brought,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.brought = None;
                return self.host.complain("Reading the files has failed");
            }
        };
        self.brought = None;
        let Page::Work(work) = &mut self.page else { return };
        let host = &mut self.host;
        let again = !brought.again.is_empty();
        let mut sources = BTreeMap::new();
        let mut edits = Vec::new();
        let mut names = Vec::new();
        let mut read = Vec::new();
        for (n, (name, found)) in brought.files.into_iter().enumerate() {
            match found {
                Ok((source, asset)) => {
                    match brought.again.get(n) {
                        Some(&id) => {
                            edits.push(Edit::Reimport { id });
                            read.push(id);
                        }
                        None => edits.push(Edit::Import { id: None, name: name.clone(), source: source.clone() }),
                    }
                    for note in &asset.notes {
                        work.write("Studio", Level::Warning, format!("{name}: {note}"), None);
                    }
                    sources.insert(source, asset);
                    names.push(name);
                }
                Err(why) => {
                    let why = format!("{name} was not imported: {why}");
                    work.write("Studio", Level::Bad, why.clone(), None);
                    host.notice(Tone::Bad, why, "", vec![("Show the output", Act::Output)]);
                }
            }
        }
        if edits.is_empty() {
            return;
        }
        let what = if let [one] = &names[..] { one.clone() } else { count(names.len(), "file", "files") };
        let label = if again { format!("Import {what} again") } else { format!("Import {what}") };
        work.finish(host);
        let before = work.doc.choice().clone();
        let first_new = work.doc.project().next;
        let done = work.doc.apply_with(&label, edits, &sources);
        if done.is_ok() {
            work.imported(read);
        }
        match done {
            Ok(change) if change.is_nothing() => host.tell(format!("{what} is the same as before")),
            Ok(change) => {
                if !again {
                    work.doc.choose(Choice { objects: Vec::new(), item: Some(first_new) });
                }
                work.took(&change, before, false);
                let words =
                    if again { format!("{what} was read again") } else { format!("{what} is in the library now") };
                host.notice(Tone::Plain, words, "", vec![("Undo", Act::Undo(work.doc.version()))]);
            }
            Err(why) => host.complain(why),
        }
    }

    // ------------------------------------------------------------------------------------------------- hearing news

    /// Hears what the background has done since the last frame.
    pub fn hear(&mut self) {
        while let Ok(why) = self.troubles.try_recv() {
            self.host.complain(why);
        }
        if let Page::Opening { project, path, .. } = &self.page {
            let (heard, path) = (project.try_recv(), path.clone());
            match heard {
                Ok(Ok(mut work)) => {
                    self.host.prefs.opened(&path, &work.doc.project().name);
                    self.host.pictures.start_over();
                    self.opened += 1;
                    work.mend(self.host.wake.clone());
                    self.page = Page::Work(work);
                }
                Ok(Err(why)) => {
                    self.page = Page::Start;
                    self.host.complain(format!("This project does not open: {why}"));
                }
                Err(TryRecvError::Disconnected) => {
                    self.page = Page::Start;
                    self.host.complain("Opening the project has failed");
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        self.take_files();
        let again = std::mem::take(&mut self.host.reimport);
        if !again.is_empty() {
            self.import_again(again);
        }
        let (Page::Work(work), host) = (&mut self.page, &mut self.host) else { return };
        work.hear_of_mended();
        for note in work.doc.notes() {
            match note {
                Note::Outside { change, steps, replaced } => {
                    work.finish(host);
                    if change.records.values().any(|pair| matches!(pair[1], Some(Record::Asset { .. }))) {
                        work.mend(host.wake.clone());
                    }
                    let history = work.doc.editor().history();
                    let last = steps.end.checked_sub(1);
                    let theirs = steps.start..steps.end - usize::from(replaced);
                    let keys = |range: Range<usize>| history.undo[range].iter().filter_map(|past| past.key());
                    work.foreign.extend(keys(theirs.clone()).map(str::to_owned));
                    let mut first = if replaced { theirs.end } else { theirs.start };
                    let mut new: HashSet<String> = keys(first..steps.end).map(str::to_owned).collect();
                    let mut things: BTreeSet<Id> = change.records.keys().copied().collect();
                    // Several changes in a row are one piece of news.
                    let old =
                        work.outside.take().filter(|old| !replaced && !old.replaced && old.left(history).is_some());
                    if let Some(old) = old {
                        first = if old.steps.is_empty() { first } else { old.first };
                        new.extend(old.steps);
                        things.extend(old.things);
                    }
                    let label = last.and_then(|last| history.undo[last].label(work.doc.editor().root()).ok());
                    let label = label.unwrap_or_default();
                    work.outside = Some(Outside { things, steps: new, first, label, replaced });
                }
                Note::Trouble(why) => {
                    work.write("Studio", Level::Bad, sentence(&why), None);
                    host.notice(Tone::Bad, "The project was not saved", &sentence(&why), Vec::new());
                }
                Note::Built(scene, build) => {
                    let Some(play) = self.play.as_mut().filter(|p| p.scene == scene && p.state == State::Building)
                    else {
                        continue;
                    };
                    match build {
                        Ok(build) => {
                            let points = host.points;
                            let size = (self.world.size() * points).round();
                            let title = work.doc.project().name.clone();
                            let root = work.doc.editor().root().to_owned();
                            play.start(&title, &root, &build, (size.x as u32, size.y as u32));
                        }
                        Err(why) => {
                            work.write("Studio", Level::Bad, sentence(&why), None);
                            play.fail(why);
                        }
                    }
                }
            }
        }
        work.settle();
        if let Some(play) = &mut self.play {
            let over = play.think(|from, level, text, tick| work.write(from, level, text, tick));
            if let Some(why) = over {
                work.write("Studio", Level::Plain, why.clone(), None);
                host.tell(why);
                self.play = None;
            }
        }
        // Small pictures wait until a drag is over.
        if !work.doc.is_trying() && !work.restyled.is_empty() {
            let restyled = std::mem::take(&mut work.restyled);
            // Whatever uses a paint or a model looks different too, and nobody keeps a list of that.
            let templates: Vec<Id> = work.lists.templates.iter().map(|(id, _)| *id).collect();
            host.pictures.outdate(restyled.into_iter().chain(templates));
        }
    }

    // ------------------------------------------------------------------------------------------------ one frame

    /// Draws everything, and does what somebody wants.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.host.now = ui.input(|i| i.time);
        self.host.points = ctx.pixels_per_point();
        let wanted = (self.host.prefs.ink, self.host.prefs.zoom);
        if self.installed != Some(wanted) {
            self.installed = Some(wanted);
            if wanted.0 { Look::INK } else { Look::PAPER }.install(&ctx);
            ctx.set_zoom_factor(wanted.1);
            ctx.request_repaint();
        }
        self.hear();
        if let Page::Work(work) = &mut self.page {
            work.plays = self.play.as_ref().map(|play| play.kind);
        }
        // Whoever writes in a field at the beginning of a frame has the keys of this frame. egui has taken the field away
        // already if one of them is Escape, so the end of the last frame counts as well.
        let writing = ctx.text_edit_focused() || self.wrote;
        let popup = egui::Popup::is_any_open(&ctx);
        let covered = self.sheet.is_some() || self.palette.is_some();
        self.host.hold = false;
        let whole = ui.max_rect();
        match &self.page {
            Page::Start => {
                self.world = Rect::ZERO;
                if let Some(path) = self.start.show(ui, &mut self.host) {
                    self.open(&path);
                }
                menus::notices(ui, &mut self.host, whole);
            }
            Page::Opening { name, .. } => {
                let look = Look::of(ui);
                self.world = Rect::ZERO;
                ui.painter().rect_filled(whole, 0.0, look.panel);
                game::waiting(ui, whole, &format!("Opening {name}"));
            }
            Page::Work(_) => self.work_page(ui, whole),
        }
        self.above(ui, whole);
        if !covered {
            self.keys(&ctx, writing, popup);
        }
        for command in std::mem::take(&mut self.host.commands) {
            self.run(command, &ctx);
            ctx.request_repaint();
        }
        if let Page::Work(work) = &mut self.page {
            work.settle();
        }
        self.keep_prefs(&ctx);
        self.wrote = ctx.text_edit_focused();
    }

    fn work_page(&mut self, ui: &mut Ui, whole: Rect) {
        let App { host, page: Page::Work(work), play, .. } = self else { return };
        let look = Look::of(ui);
        ui.painter().rect_filled(whole, 0.0, look.ground);
        let top = whole.with_max_y(whole.top() + size::BAR);
        part(ui, top, "top", |ui| bar::top(ui, work, host, play.as_ref()));
        let foot = whole.with_min_y(whole.bottom() - size::FOOT);
        let hint = hint(work, host, play.as_ref());
        part(ui, foot, "foot", |ui| bar::foot(ui, work, host, hint.as_deref()));
        let mut room = Rect::from_min_max(pos2(whole.left(), top.bottom()), pos2(whole.right(), foot.top()));

        // The world in the middle never gets less than a third of the window.
        let widest = (whole.width() * 0.33).max(170.0);
        if host.prefs.left.open {
            let wide = host.prefs.left.size.clamp(170.0, widest).round();
            let side = room.with_max_x(room.left() + wide);
            ui.painter().rect_filled(side, 0.0, look.panel);
            let high = (side.height() * host.prefs.split).clamp(80.0, (side.height() - 80.0).max(80.0)).round();
            let upper = side.with_max_y(side.top() + high);
            let lower = side.with_min_y(upper.bottom() + 1.0);
            part(ui, upper, "explorer", |ui| explorer::show(ui, work, host));
            part(ui, lower, "library", |ui| library::show(ui, work, host));
            let line = Rect::from_min_max(pos2(side.left(), upper.bottom()), pos2(side.right(), lower.top()));
            let by = widgets::edge(ui, "split of the left side", line, false);
            if by != 0.0 {
                host.prefs.split = ((high + by) / side.height()).clamp(0.1, 0.9);
            }
            let line = Rect::from_min_max(pos2(side.right(), side.top()), pos2(side.right() + 1.0, side.bottom()));
            let by = widgets::edge(ui, "left side", line, true);
            if by != 0.0 {
                host.prefs.left.size = (wide + by).clamp(170.0, widest);
            }
            room.min.x = line.right();
        }
        if host.prefs.right.open {
            let wide = host.prefs.right.size.clamp(210.0, widest.max(210.0)).round();
            let side = room.with_min_x(room.right() - wide);
            ui.painter().rect_filled(side, 0.0, look.panel);
            part(ui, side, "properties", |ui| properties::show(ui, work, host));
            let line = Rect::from_min_max(pos2(side.left() - 1.0, side.top()), pos2(side.left(), side.bottom()));
            let by = widgets::edge(ui, "right side", line, true);
            if by != 0.0 {
                host.prefs.right.size = (wide - by).clamp(210.0, widest.max(210.0));
            }
            room.max.x = line.left();
        }
        if host.prefs.drawer.open {
            let most = (room.height() * 0.6).max(100.0);
            let high = host.prefs.drawer.size.clamp(90.0, most).round();
            let below = room.with_min_y(room.bottom() - high);
            ui.painter().rect_filled(below, 0.0, look.panel);
            part(ui, below, "drawer", |ui| drawer::show(ui, work, host, play.as_ref()));
            let line = Rect::from_min_max(pos2(below.left(), below.top() - 1.0), pos2(below.right(), below.top()));
            let by = widgets::edge(ui, "drawer", line, false);
            if by != 0.0 {
                host.prefs.drawer.size = (high - by).clamp(90.0, most);
            }
            room.max.y = line.top();
        }
        let mut strip = |high: f32| {
            let strip = room.with_max_y(room.top() + high);
            room.min.y = strip.bottom();
            strip
        };
        let here = play.as_ref().is_some_and(Play::is_here);
        if !here {
            let place = strip(size::HEAD + 4.0);
            part(ui, place, "tools", |ui| bar::tools(ui, work, host));
        }
        if let Some(play) = play.as_ref() {
            let place = strip(game::BAR);
            part(ui, place, "play bar", |ui| game::bar(ui, work, host, play));
        }
        if work.inner.is_some() && !here {
            let place = strip(game::BAR);
            part(ui, place, "template bar", |ui| bar::template(ui, work, host));
        }
        // Whoever takes it back in another way does not have to hear of it any more.
        let left = work.outside.as_ref().and_then(|news| news.left(work.doc.editor().history()));
        if let (Some(news), Some(left)) = (&work.outside, left) {
            let place = strip(game::BAR);
            let wish = part(ui, place, "outside", |ui| game::outside(ui, news, left));
            if let Some(wish) = wish {
                about_outside(work, host, wish, left);
            }
        }
        // Pictures are sharp only on whole pixels.
        let points = host.points;
        let even = |v: f32| (v * points).round() / points;
        let world = Rect::from_min_max(
            pos2(even(room.left()), even(room.top())),
            pos2(even(room.right()), even(room.bottom())),
        );
        self.world = world;
        match play.as_mut().filter(|p| p.is_here()) {
            Some(play) => {
                let size = (world.size() * points).round();
                play.resize((size.x.max(1.0) as u32, size.y.max(1.0) as u32));
                part(ui, world, "game", |ui| game::show(ui, host, play));
            }
            None => {
                part(ui, world, "world", |ui| viewport::show(ui, work, host));
                crate::look::places::note("World", world);
            }
        }
        explorer::paint_dragged(ui, work);
        host.notices.retain(|n| n.acts.iter().all(|(_, act)| act.is_open(work)));
        for act in menus::notices(ui, host, world) {
            match act {
                Act::Undo(_) => host.command(Command::Undo),
                Act::Edit(template) => {
                    if let Err(why) = work.enter(template) {
                        host.complain(why);
                    }
                }
                Act::Output => host.command(Command::Output),
            }
        }
    }

    /// Whatever lies on top of all panels.
    fn above(&mut self, ui: &mut Ui, whole: Rect) {
        if let (Some(mut palette), Page::Work(work)) = (self.palette.take(), &mut self.page)
            && palette.show(ui, work, &mut self.host)
        {
            self.palette = Some(palette);
        }
        if let Some(mut sheet) = self.sheet.take() {
            match sheets::show(ui, &mut sheet, &mut self.host) {
                sheets::Wish::Stay => self.sheet = Some(sheet),
                sheets::Wish::Close => {
                    // The key has done its work here.
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
                }
                sheets::Wish::Create(name, folder) => {
                    if let Err(why) = self.create(&name, &folder) {
                        if let sheets::Sheet::New(new) = &mut sheet {
                            new.trouble = sentence(&why);
                        }
                        self.sheet = Some(sheet);
                    }
                }
            }
        }
        if self.files_above > 0 {
            let look = Look::of(ui);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("files")));
            painter.rect_filled(whole, 0.0, look.ground.gamma_multiply(0.72));
            let words = match &self.page {
                Page::Work(_) => format!("Let go to import {}", count(self.files_above, "file", "files")),
                _ => "Let go to open this project".into(),
            };
            let sign = Rect::from_center_size(whole.center() - vec2(0.0, 40.0), vec2(80.0, 80.0));
            brand::first_block(&painter, sign, look.text);
            painter.text(
                whole.center() + vec2(0.0, 26.0),
                egui::Align2::CENTER_CENTER,
                words,
                crate::look::strong(16.0),
                look.text,
            );
        }
    }

    /// Reads the keys that belong to nobody else.
    fn keys(&mut self, ctx: &Context, writing: bool, popup: bool) {
        if self.sheet.is_some() || self.palette.is_some() {
            return;
        }
        let busy = self.work().is_some_and(|work| work.view.is_busy());
        let runs = self.play.as_ref().is_some_and(|play| !matches!(play.state, State::Failed(_)));
        for command in commands::pressed(ctx, writing || busy || ctx.text_edit_focused()) {
            // The key that starts a game ends it as well, like the button. After a failure it tries again.
            let command = if command == Command::Play && runs { Command::Stop } else { command };
            // A menu closes with this key, and nothing else happens.
            let closes = popup && command == Command::ChooseNothing;
            if !busy && !closes {
                self.host.commands.push(command);
            }
        }
    }

    fn keep_prefs(&mut self, ctx: &Context) {
        if self.host.prefs == self.kept {
            self.keep_at = None;
            return;
        }
        let at = *self.keep_at.get_or_insert(self.host.now + 1.0);
        if self.host.now < at {
            return ctx.request_repaint_after_secs((at - self.host.now) as f32 + 0.01);
        }
        self.save_prefs();
    }
    pub fn save_prefs(&mut self) {
        self.keep_at = None;
        self.kept = self.host.prefs.clone();
        if let Err(why) = self.kept.save(self.folder.as_deref()) {
            self.host.complain(format!("Your settings were not saved: {why}"));
        }
    }

    // ------------------------------------------------------------------------------------------------- commands

    pub fn run(&mut self, command: Command, ctx: &Context) {
        use Command as C;
        let host = &mut self.host;
        match command {
            C::NewProject => return self.sheet = Some(sheets::Sheet::New(sheets::NewProject::new(&host.prefs))),
            C::OpenProject => return host.orders.push(Order::Ask(Question::Open)),
            C::Theme => return host.prefs.ink = !host.prefs.ink,
            C::Larger | C::Smaller => {
                return host.prefs.zoom = Prefs::next(&ZOOMS, host.prefs.zoom, command == C::Larger);
            }
            C::Keys => return self.sheet = Some(sheets::Sheet::Keys),
            C::Settings => return self.sheet = Some(sheets::Sheet::Settings),
            C::About => return self.sheet = Some(sheets::Sheet::About),
            C::CloseProject => return self.close(),
            _ => {}
        }
        let Page::Work(work) = &mut self.page else { return };
        if !menus::possible(command, work) {
            return;
        }
        match command {
            C::Search => self.palette = Some(palette::Palette::default()),
            C::Play => self.begin(Kind::Here),
            C::PlayWindow => self.begin(Kind::Window),
            C::PlayTogether => self.begin(Kind::Together),
            C::Stop => self.play = None,
            C::Restart => {
                if let Some(kind) = self.play.as_ref().map(|p| p.kind) {
                    self.begin(kind);
                }
            }
            C::Pause => {
                if let Some(play) = &self.play {
                    play.pause(!play.is_paused());
                }
            }
            C::Step => {
                if let Some(play) = &self.play {
                    play.step();
                }
            }
            C::Import => host.orders.push(Order::Ask(Question::Import)),
            C::Export => {
                if work.doc.saving != Saving::Saved {
                    work.doc.save();
                    host.tell("Wait for Saved, then export again.");
                } else if let Some(scene) = work.scene() {
                    self.sheet = Some(sheets::Sheet::Export(Box::new(sheets::Export::new(work.doc.editor(), scene))));
                } else {
                    host.complain("Open a scene to export a game.");
                }
            }
            C::ShowFolder => host.orders.push(Order::Show(work.doc.editor().root().to_owned())),
            C::LeftSide => host.prefs.left.open ^= true,
            C::RightSide => host.prefs.right.open ^= true,
            C::Drawer => host.prefs.drawer.open ^= true,
            C::Output => {
                work.drawer.tab = drawer::Tab::Output;
                host.prefs.drawer.open = true;
            }
            C::Take(tool) => work.view.tool = tool,
            C::Space => host.prefs.own_axes ^= true,
            C::Snap => host.prefs.snap ^= true,
            C::Grid => host.prefs.grid ^= true,
            C::Signs => host.prefs.signs ^= true,
            C::Solids => host.prefs.solids ^= true,
            C::Frame | C::FrameAll => {
                let mut view = std::mem::take(&mut work.view);
                view.focus(work, host.now, command == C::FrameAll);
                work.view = view;
            }
            _ => edit(command, work, host, ctx),
        }
    }

    /// Begins to play. The level is made in the background, from exactly what can be seen now.
    fn begin(&mut self, kind: Kind) {
        let Page::Work(work) = &mut self.page else { return };
        work.finish(&mut self.host);
        // Only a scene can be played. While somebody edits a template, that is the scene behind it.
        let Some(scene) = work.scene() else { return self.host.tell("Add a scene first") };
        self.play = None;
        self.play = Some(Play::new(kind, scene, work.doc.version(), self.rules.clone(), self.host.wake.clone()));
        let name = work.doc.name(scene).to_owned();
        work.write("Studio", Level::Debug, format!("Playing {name}"), None);
        work.doc.build(scene);
    }

    /// Whether another frame is needed at once, although nobody does anything.
    pub fn is_moving(&self) -> bool {
        matches!(self.page, Page::Opening { .. })
    }
}

/// The commands that change the project, or what is chosen in it.
fn edit(command: Command, work: &mut Work, host: &mut Host, ctx: &Context) {
    use Command as C;
    // Whatever is still under way becomes a step first, so that this one sees it.
    work.finish(host);
    let chosen = work.doc.choice().objects.clone();
    let whole: Vec<Id> = chosen.iter().filter(|t| t.part.is_none()).map(|t| t.object).collect();
    match command {
        C::Save => work.doc.save(),
        C::Undo | C::Redo => drop(work.travel(host, command == C::Redo)),
        C::Copy => {
            host.tell(format!("Copied {}", actions::words(&work.doc, &chosen)));
            work.copied = whole;
        }
        C::Paste => {
            let copied: Vec<Target> = work.copied.iter().map(|id| Target::object(*id)).collect();
            let plan = actions::duplicate(&work.doc, &copied);
            work.apply_new(host, plan);
        }
        C::Duplicate => {
            let plan = actions::duplicate(&work.doc, &chosen);
            work.apply_new(host, plan);
        }
        C::Delete => match work.doc.choice().item {
            Some(item) => {
                let label = format!("Delete {}", work.doc.name(item));
                work.apply(host, Some((label, vec![Edit::Delete { id: item }])));
            }
            None => {
                let plan = actions::delete(&work.doc, &chosen);
                work.apply(host, plan);
            }
        },
        C::Rename => rename(work, host, ctx),
        C::ChooseAll => {
            let above = chosen.last().filter(|t| t.part.is_none()).and_then(|t| work.doc.node(t.object)?.parent);
            let Some(above) = above.or(work.seen()) else { return };
            let all = work.doc.editor().children(above).iter().filter(|id| work.is_reachable(**id));
            let all = all.map(|id| Target::object(*id)).collect();
            work.choose(all);
        }
        C::ChooseNothing => work.doc.choose(Choice::default()),
        C::ChooseParent => {
            let Some(last) = chosen.last() else { return };
            let parent = work.doc.node(last.source()).and_then(|n| n.parent);
            let target = match (last.part, parent) {
                (Some(_), Some(id)) => Target { object: last.object, part: Some(id) },
                (Some(_), None) => Target::object(last.object),
                (None, Some(id)) => Target::object(id),
                (None, None) => return,
            };
            work.choose(vec![target]);
        }
        C::ChooseChild => {
            let Some(last) = chosen.last() else { return };
            let children = work.doc.editor().children(last.source());
            if let Some(first) = children.first() {
                let part = last.part.map(|_| *first);
                work.choose(vec![Target { object: if part.is_some() { last.object } else { *first }, part }]);
            }
        }
        C::Group => {
            let plan = actions::group(&work.doc, work.stage(), &chosen);
            work.apply_new(host, plan);
        }
        C::Ungroup => {
            let below: Vec<Target> =
                whole.iter().flat_map(|id| work.doc.editor().children(*id)).map(|id| Target::object(*id)).collect();
            let plan = actions::ungroup(&work.doc, &chosen);
            if work.apply(host, plan).is_some() {
                work.choose(below);
            }
        }
        C::MakeTemplate => {
            let template = work.doc.project().next;
            let plan = chosen.first().and_then(|target| actions::make_template(&work.doc, *target));
            if let Some(change) = work.apply_new(host, plan) {
                let more = "This one is an instance of it now. Find it in the library to use it again";
                host.notice(
                    Tone::Plain,
                    format!("{} is a template", name_in(&change.label)),
                    more,
                    vec![("Edit it", Act::Edit(template))],
                );
            }
        }
        C::EditTemplate => {
            let item = work.doc.choice().item.filter(|id| matches!(work.doc.record(*id), Some(Record::Prefab { .. })));
            let own = chosen.last().and_then(|t| work.doc.node(t.object)?.prefab);
            if let Some(template) = item.or(own)
                && let Err(why) = work.enter(template)
            {
                host.complain(why);
            }
        }
        C::Leave => work.leave(),
        C::Drop => {
            let plan = work.view.drop_plan(work);
            if plan.is_none() {
                host.tell("There is nothing below, or it stands there already");
            }
            work.apply(host, plan);
        }
        C::Hide => {
            let hidden = whole.iter().all(|id| work.doc.desk.hidden.contains(id));
            work.hide(&whole, !hidden);
        }
        C::ShowAll => {
            let hidden: Vec<Id> = work.doc.desk.hidden.iter().copied().collect();
            work.hide(&hidden, false);
        }
        C::Lock => {
            let locked = whole.iter().all(|id| work.doc.desk.locked.contains(id));
            work.lock(&whole, !locked);
        }
        C::Add(new) => work.add(host, new),
        C::NewMaterial => {
            let id = work.doc.project().next;
            let taken: Vec<&str> = work.lists.materials.iter().map(|(_, name)| name.as_str()).collect();
            let name = free("Material", &taken);
            let edit = Edit::Material { id: Some(id), name: name.clone(), paint: authoring::Paint::default() };
            if work.apply(host, Some((format!("Add {name}"), vec![edit]))).is_some() {
                work.choose_item(id);
                host.prefs.right.open = true;
            }
        }
        C::NewScene => {
            let id = work.doc.project().next;
            if work.apply(host, Some(("Add a scene".into(), first_scene(id.0)))).is_some() {
                work.doc.desk.eyes.insert(id, first_look());
                if let Err(why) = work.go_to(id) {
                    host.complain(why);
                }
            }
        }
        _ => {}
    }
}

/// Lets somebody write a new name where the old one stands.
fn rename(work: &mut Work, host: &mut Host, ctx: &Context) {
    let choice = work.doc.choice();
    let one = if let [one] = choice.objects[..] { Some(one.source()) } else { None };
    if let Some(id) = one.filter(|_| host.prefs.left.open && work.explorer.query.is_empty()) {
        work.explorer.renaming = Some(id);
    } else if let Some(id) = one.or(choice.item) {
        host.prefs.right.open = true;
        let field = egui::Id::unique("property").with("name");
        crate::look::fields::start_writing(ctx, field, work.doc.name(id));
    }
}

/// `Make a template of Post` is about `Post`.
fn name_in(label: &str) -> &str {
    label.strip_prefix("Make a template of ").unwrap_or(label)
}

/// A name that is not taken yet.
fn free(name: &str, taken: &[&str]) -> String {
    let all = (1..).map(|n| if n == 1 { name.to_owned() } else { format!("{name} {n}") });
    all.into_iter().find(|n| !taken.contains(&n.as_str())).unwrap_or_else(|| name.to_owned())
}

fn about_outside(work: &mut Work, host: &mut Host, wish: game::Outcome, left: Left) {
    let Some(news) = work.outside.take() else { return };
    match wish {
        game::Outcome::Keep => {}
        game::Outcome::Undo => {
            work.travel_to(host, news.first);
            let theirs = count(left.theirs, "step of another program", "steps of another program");
            host.tell(match left.mine {
                _ if news.replaced => "This is the version of the other program now".to_owned(),
                0 => format!("Took back {theirs}"),
                mine => format!("Took back {theirs} and {mine} of yours"),
            });
        }
        game::Outcome::Look => {
            let there = |id: &&Id| work.doc.node(**id).is_some_and(|n| Some(n.scene) == work.seen());
            let found: Vec<Target> =
                news.things.iter().filter(there).take(5000).map(|id| Target::object(*id)).collect();
            if !found.is_empty() {
                work.choose(found);
                let mut view = std::mem::take(&mut work.view);
                view.focus(work, host.now, false);
                work.view = view;
            }
            work.drawer.look_at_step(left.last);
            host.prefs.drawer.open = true;
            work.outside = Some(news);
        }
    }
}

/// What somebody could do right now, for the line at the bottom.
fn hint(work: &Work, host: &Host, play: Option<&Play>) -> Option<String> {
    if play.is_some_and(Play::is_here) {
        return None;
    }
    if host.pictures.is_waiting() {
        return None;
    }
    match &work.doc.saving {
        Saving::Trouble(_) => None,
        _ if work.doc.choice().is_empty() => Some("Right button and W A S D to fly".into()),
        _ => None,
    }
}

/// Beside the start of a new scene, with the first block in sight.
fn first_look() -> Eye {
    Eye::towards(glam::vec3(6.0, 3.2, 5.0), glam::vec3(-0.4, 0.7, -3.0), 50.0)
}

/// A ground, a red block and a place to stand. The sky is there without asking.
fn first_scene(id: u64) -> Vec<Edit> {
    let scene = Id(id);
    let solid = |size: [f32; 3], at: [f32; 3], name: &str, colour: &str| Edit::Create {
        id: None,
        name: name.into(),
        scene,
        parent: None,
        transform: Transform { position: at, scale: size, ..Transform::default() },
        parts: Parts {
            visual: Some(Visual { shape: Shape::Block, colour: colour.into(), ..Visual::default() }),
            body: Some(Body::default()),
            ..Parts::default()
        },
        prefab: None,
    };
    vec![
        Edit::Scene { id: Some(scene), name: if id == 1 { "Main".into() } else { "Scene".into() } },
        solid([64.0, 1.0, 64.0], [0.0, -0.5, 0.0], "Ground", "#93a07a"),
        solid([1.0; 3], [0.0, 0.5, -5.0], "First block", "#e2452b"),
        Edit::Spawn { scene, position: [0.0, 0.0, 2.0] },
    ]
}
