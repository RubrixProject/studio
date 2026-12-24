//! Below the world: what the game writes, what has been done, what is wrong, and what a running game holds.

use crate::document::Document;
use crate::look::widgets::{Weight, button, clipped, empty, icon_button, icon_toggle, tabs, tip, write, write_right};
use crate::look::{Icon, Look, fields, font, places, size, strong};
use crate::panels::count;
use crate::play::{self, Play};
use crate::stage::Target;
use crate::work::{Host, Level, Work};
use authoring::{Change, Id, Record};
use egui::{Align, Color32, Id as Name, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Output,
    History,
    Problems,
    /// Only while a game runs.
    Live,
}

#[derive(Default)]
pub struct State {
    pub tab: Tab,
    query: String,
    debug: bool,
    /// The lines that fit to the query, and for which state of the output that is right.
    found: Vec<usize>,
    key: (usize, usize, String, bool),
    /// Names of steps that are only on the disk.
    labels: HashMap<String, String>,
    /// The step that somebody looks at: how many steps lie before it.
    step: Option<usize>,
    /// What it has changed, as text.
    told: Option<(usize, Vec<Told>)>,
    table: usize,
    first: u32,
}

/// One thing that a step has changed.
struct Told {
    id: Id,
    sign: Icon,
    name: String,
    what: String,
}

const LINE: f32 = 19.0;

pub fn show(ui: &mut Ui, work: &mut Work, host: &mut Host, play: Option<&Play>) {
    let mut state = std::mem::take(&mut work.drawer);
    state.show(ui, work, host, play);
    work.drawer = state;
}

impl State {
    /// Opens the history at the step that has so many steps up to itself.
    pub fn look_at_step(&mut self, steps: usize) {
        (self.tab, self.step) = (Tab::History, steps.checked_sub(1));
    }

    fn show(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, play: Option<&Play>) {
        let look = Look::of(ui);
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), size::HEAD), Sense::hover());
        ui.painter().rect_filled(head, 0.0, look.bar);
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, look.hair());
        let layout = Layout::left_to_right(Align::Center);
        let mut left = ui.new_child(UiBuilder::new().max_rect(head).layout(layout).id_salt("tabs"));
        left.spacing_mut().item_spacing.x = 0.0;
        let problems = work.problems();
        let mut all = vec![("Output", 0), ("History", 0), ("Problems", problems.len())];
        if play.is_some() {
            all.push(("Live", 0));
        } else if self.tab == Tab::Live {
            self.tab = Tab::Output;
        }
        let kinds = [Tab::Output, Tab::History, Tab::Problems, Tab::Live];
        for (n, (name, _)) in all.iter().enumerate() {
            // The tabs lie next to each other, and tests find them by a part of the head.
            places::note(
                &format!("Tab {name}"),
                Rect::from_min_size(head.min + vec2(20.0 + 66.0 * n as f32, 8.0), vec2(8.0, 8.0)),
            );
        }
        let now = kinds.iter().position(|k| *k == self.tab).unwrap_or(0);
        if let Some(n) = tabs(&mut left, &all, now) {
            self.tab = kinds[n];
        }
        let end = left.min_rect().right() + 8.0;
        let layout = Layout::right_to_left(Align::Center);
        let place = Rect::from_min_max(pos2(end, head.top()), pos2(head.right() - 6.0, head.bottom()));
        let mut right = ui.new_child(UiBuilder::new().max_rect(place).layout(layout).id_salt("extra"));
        right.spacing_mut().item_spacing.x = 3.0;
        if icon_button(&mut right, Icon::Close, "Close", &crate::commands::Command::Drawer.keys()).clicked() {
            host.prefs.drawer.open = false;
        }
        if self.tab == Tab::Output {
            if icon_button(&mut right, Icon::Trash, "Clear the output", "").clicked() {
                work.lines.clear();
                self.key = Default::default();
            }
            if icon_toggle(&mut right, Icon::More, self.debug, "Lines for debugging", "").clicked() {
                self.debug = !self.debug;
            }
            let wide = right.available_width().min(200.0);
            if wide > 80.0 {
                let place = right.available_rect_before_wrap();
                let field = Rect::from_min_max(
                    pos2(place.right() - wide, head.top() + 3.0),
                    pos2(place.right(), head.bottom() - 3.0),
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(field).id_salt("find"));
                fields::search(&mut child, Name::unique("output search"), &mut self.query, "Find in the output");
            }
        }
        let below = ui.available_rect_before_wrap();
        let mut ui = ui.new_child(UiBuilder::new().max_rect(below).id_salt(("drawer", now)));
        let ui = &mut ui;
        ui.set_clip_rect(below.intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        match (self.tab, play) {
            (Tab::Output, _) => self.output(ui, work),
            (Tab::History, _) => self.history(ui, work, host),
            (Tab::Problems, _) => self.problems(ui, work, host, &problems),
            (Tab::Live, Some(play)) => self.live(ui, play),
            (Tab::Live, None) => {}
        }
        if let Some(play) = play {
            let looks = self.tab == Tab::Live;
            play.look_at(looks.then_some((self.table, self.first)));
        }
    }

    // --------------------------------------------------------------------------------------------------- the output

    fn output(&mut self, ui: &mut Ui, work: &mut Work) {
        let look = Look::of(ui);
        let query = self.query.trim().to_lowercase();
        let key = (work.written, work.lines.len(), query, self.debug);
        if self.key != key {
            let fits = |line: &crate::work::Line| {
                (self.debug || line.level != Level::Debug)
                    && (key.2.is_empty() || line.text.to_lowercase().contains(&key.2))
            };
            self.found.clear();
            self.found.extend(work.lines.iter().enumerate().filter(|(_, line)| fits(line)).map(|(n, _)| n));
            self.key = key;
        }
        if self.found.is_empty() {
            let (title, more) = if work.lines.is_empty() {
                ("Nothing was written yet", "Games write here, and Studio says what it could not do")
            } else {
                ("No line with these words", "Lines for debugging are shown when you ask for them")
            };
            return empty(ui, Icon::Output, title, more);
        }
        let found = &self.found;
        ScrollArea::vertical().id_salt("output").auto_shrink(false).stick_to_bottom(true).show_rows(
            ui,
            LINE,
            found.len(),
            |ui, range| {
                for n in &found[range] {
                    if let Some(line) = work.lines.get(*n) {
                        output_line(ui, line, &look);
                    }
                }
            },
        );
    }

    // -------------------------------------------------------------------------------------------------- the history

    fn history(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let look = Look::of(ui);
        let history = work.doc.editor().history();
        let (undo, redo) = (history.undo.len(), history.redo.len());
        if undo + redo == 0 {
            return empty(ui, Icon::History, "Nothing was done yet", "Every step appears here, also those of agents");
        }
        let place = ui.available_rect_before_wrap();
        let wide = (place.width() * 0.42).clamp(180.0, 420.0);
        let list = place.with_max_x(place.left() + wide);
        let mut go = None;
        let mut left = ui.new_child(UiBuilder::new().max_rect(list).id_salt("steps"));
        let all = undo + redo + 1;
        ScrollArea::vertical().id_salt("steps").auto_shrink(false).stick_to_bottom(true).show_rows(
            &mut left,
            size::ROW,
            all,
            |ui, range| {
                for n in range {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), size::ROW), Sense::click());
                    let now = n == undo;
                    if self.step == n.checked_sub(1) && n > 0 {
                        ui.painter().rect_filled(rect, 0.0, look.press);
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, 0.0, look.hover);
                    }
                    if now {
                        // Here is the project now. Everything below was taken back.
                        ui.painter().rect_filled(rect.with_max_x(rect.left() + 2.0), 0.0, look.rubric);
                        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, look.rubric));
                    }
                    let ink = if n > undo { look.faint } else { look.text };
                    let words = rect.with_min_x(rect.left() + 28.0).with_max_x(rect.right() - 6.0);
                    let sign = Rect::from_min_size(rect.min + vec2(8.0, 0.0), vec2(14.0, rect.height()));
                    if n == 0 {
                        Icon::File.paint_sized(ui.painter(), sign, 13.0, look.faint);
                        write(ui, words, "The beginning", font(12.5), look.soft);
                    } else {
                        let history = work.doc.editor().history();
                        let past = if n <= undo { &history.undo[n - 1] } else { &history.redo[all - 1 - n] };
                        let mut extra = String::new();
                        if let Some(change) = past.at_hand() {
                            extra = count(change.records.len(), "thing", "things");
                        }
                        let foreign = past.key().is_some_and(|key| work.foreign.contains(key));
                        let icon = if foreign {
                            Icon::Agent
                        } else if n > undo {
                            Icon::Redo
                        } else {
                            Icon::Pencil
                        };
                        icon.paint_sized(ui.painter(), sign, 12.0, if foreign { look.rubric } else { look.faint });
                        let label = match past.at_hand() {
                            Some(change) => change.label.as_str(),
                            None => {
                                let key = past.key().unwrap_or_default();
                                if !self.labels.contains_key(key) {
                                    let label = past.label(work.doc.editor().root());
                                    self.labels.insert(key.to_owned(), label.unwrap_or_else(|_| "A step".into()));
                                }
                                &self.labels[key]
                            }
                        };
                        places::note(&format!("Step {label}"), rect);
                        let cut = write_right(ui, words, &extra, font(11.5), look.faint) + 10.0;
                        write(ui, words.with_max_x(words.right() - cut), label, font(12.5), ink);
                    }
                    if response.clicked() && n > 0 {
                        self.step = Some(n - 1);
                    }
                    if response.double_clicked() {
                        go = Some(n);
                    }
                }
            },
        );
        ui.painter().vline(list.right() + 0.5, place.y_range(), look.hair());
        let side = place.with_min_x(list.right() + 1.0);
        let mut right = ui.new_child(UiBuilder::new().max_rect(side).id_salt("step"));
        if let Some(n) = self.step.filter(|n| *n < undo + redo) {
            go = go.or(self.step_details(&mut right, work, n));
        } else {
            empty(
                &mut right,
                Icon::History,
                "Choose a step",
                "Then you see what it has changed. A double click goes there",
            );
        }
        if let Some(to) = go {
            work.travel_to(host, to);
        }
    }

    /// What one step has changed. Returns the place in the history that somebody wants to go to.
    fn step_details(&mut self, ui: &mut Ui, work: &mut Work, n: usize) -> Option<usize> {
        let look = Look::of(ui);
        let history = work.doc.editor().history();
        let undo = history.undo.len();
        let all = undo + history.redo.len();
        let past = if n < undo { &history.undo[n] } else { &history.redo[all - 1 - n] };
        if self.told.as_ref().is_none_or(|(of, _)| *of != n) || past.at_hand().is_some_and(|c| c.records.is_empty()) {
            let told = match past.read(work.doc.editor().root()) {
                Ok(change) => tell(&work.doc, &change),
                Err(why) => {
                    vec![Told { id: Id(0), sign: Icon::Problem, name: "This step cannot be read".into(), what: why }]
                }
            };
            self.told = Some((n, told));
        }
        let mut go = None;
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let mut bar = ui.new_child(
            UiBuilder::new().max_rect(head.shrink2(vec2(8.0, 3.0))).layout(Layout::right_to_left(Align::Center)),
        );
        let (words, to) = if n < undo { ("Go back to before it", n) } else { ("Go to here", n + 1) };
        let response = button(&mut bar, Some(if n < undo { Icon::Undo } else { Icon::Redo }), words, Weight::Plain);
        places::note(words, response.rect);
        if response.clicked() {
            go = Some(to);
        }
        let label = past.label(work.doc.editor().root()).unwrap_or_default();
        let rest = head.with_max_x(bar.min_rect().left() - 8.0).with_min_x(head.left() + 10.0);
        write(ui, rest, &label, strong(12.5), look.text);
        let Some((_, told)) = &self.told else { return go };
        let mut choose = None;
        ScrollArea::vertical().id_salt(("told", n)).auto_shrink(false).show_rows(
            ui,
            LINE + 1.0,
            told.len(),
            |ui, range| {
                for told in &told[range] {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), LINE + 1.0), Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(rect, 0.0, look.hover);
                    }
                    let sign = Rect::from_min_size(rect.min + vec2(9.0, 0.0), vec2(13.0, rect.height()));
                    told.sign.paint_sized(ui.painter(), sign, 12.0, look.faint);
                    let rest = rect.with_min_x(rect.left() + 28.0).with_max_x(rect.right() - 8.0);
                    let wide =
                        write(ui, rest.with_max_x(rest.left() + rest.width() * 0.4), &told.name, font(12.5), look.text);
                    let more = rest.with_min_x(rest.left() + wide.max(110.0) + 12.0);
                    write(ui, more, &told.what, font(12.0), look.soft);
                    if response.clicked() {
                        choose = Some(told.id);
                    }
                    if !told.what.is_empty() {
                        tip(response, &told.name, "", &told.what);
                    }
                }
            },
        );
        if let Some(id) = choose {
            work.show_record(id);
        }
        go
    }

    // ------------------------------------------------------------------------------------------------- the problems

    fn problems(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, all: &[(String, Option<Id>)]) {
        let look = Look::of(ui);
        if all.is_empty() {
            return empty(ui, Icon::Check, "Everything is fine", "Missing files and rejected values appear here");
        }
        ScrollArea::vertical().id_salt("problems").auto_shrink(false).show(ui, |ui| {
            for (text, id) in all {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 0.0, look.hover);
                }
                let sign = Rect::from_min_size(rect.min + vec2(9.0, 0.0), vec2(16.0, rect.height()));
                Icon::Problem.paint_sized(ui.painter(), sign, 14.0, look.bad);
                let mut end = rect.right() - 8.0;
                let asset = id.filter(|id| matches!(work.doc.record(*id), Some(Record::Asset { .. })));
                if let Some(asset) = asset {
                    let place = Rect::from_min_max(pos2(end - 110.0, rect.top() + 1.0), pos2(end, rect.bottom() - 1.0));
                    let layout = Layout::right_to_left(Align::Center);
                    let mut child = ui.new_child(UiBuilder::new().max_rect(place).layout(layout).id_salt(asset));
                    let again = button(&mut child, Some(Icon::Again), "Import again", Weight::Quiet);
                    places::note("Import again", again.rect);
                    if again.clicked() {
                        host.reimport.push(asset);
                    }
                    end = place.left();
                }
                write(
                    ui,
                    Rect::from_min_max(pos2(sign.right() + 8.0, rect.top()), pos2(end, rect.bottom())),
                    text,
                    font(12.5),
                    look.text,
                );
                let response = tip(response, text, "", if id.is_some() { "Click to choose it" } else { "" });
                if let Some(id) = id.filter(|_| response.clicked()) {
                    work.show_record(id);
                }
            }
        });
    }

    // --------------------------------------------------------------------------------------------- the running game

    fn live(&mut self, ui: &mut Ui, play: &Play) {
        let look = Look::of(ui);
        let Some(described) = &play.tables else {
            if play.lines.is_empty() {
                return empty(ui, Icon::Table, "Nothing is known yet", "A room and its players report once a second");
            }
            return connections(ui, play, &look);
        };
        if described.tables.is_empty() {
            return empty(ui, Icon::Table, "This game has no tables", "Whatever a game remembers is in its tables");
        }
        self.table = self.table.min(described.tables.len() - 1);
        let place = ui.available_rect_before_wrap();
        let list = place.with_max_x(place.left() + (place.width() * 0.24).clamp(130.0, 220.0));
        let mut left = ui.new_child(UiBuilder::new().max_rect(list).id_salt("tables"));
        ScrollArea::vertical().id_salt("tables").auto_shrink(false).show_rows(
            &mut left,
            size::ROW,
            described.tables.len(),
            |ui, range| {
                for n in range {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), size::ROW), Sense::click());
                    let on = n == self.table;
                    if on || response.hovered() {
                        ui.painter().rect_filled(rect, 0.0, if on { look.press } else { look.hover });
                    }
                    let inside = rect.shrink2(vec2(9.0, 0.0));
                    let rows = play.counts.get(n).map_or(String::new(), |rows| count(*rows as usize, "", ""));
                    let cut = write_right(ui, inside, rows.trim_end(), font(11.5), look.faint) + 8.0;
                    let name = &described.tables[n].name;
                    places::note(&format!("Table {name}"), rect);
                    write(ui, inside.with_max_x(inside.right() - cut), name, font(12.5), look.text);
                    if response.clicked() {
                        (self.table, self.first) = (n, 0);
                    }
                }
            },
        );
        ui.painter().vline(list.right() + 0.5, place.y_range(), look.hair());
        let side = place.with_min_x(list.right() + 1.0);
        let table = &described.tables[self.table];
        let all = play.counts.get(self.table).copied().unwrap_or(0);
        self.first = self.first.min(all.saturating_sub(1) / 100 * 100);
        let foot = if all > 100 { 26.0 } else { 0.0 };
        let mut grid = ui.new_child(UiBuilder::new().max_rect(side.with_max_y(side.bottom() - foot)).id_salt("rows"));
        if all == 0 || play.page.table != self.table {
            empty(&mut grid, Icon::Table, "No rows", "The game has nothing in this table right now");
        } else {
            rows(&mut grid, table, &play.page.rows, &look);
        }
        if foot > 0.0 {
            let place = side.with_min_y(side.bottom() - foot);
            ui.painter().hline(place.x_range(), place.top() + 0.5, look.hair());
            let layout = Layout::left_to_right(Align::Center);
            let mut child = ui.new_child(UiBuilder::new().max_rect(place.shrink2(vec2(6.0, 1.0))).layout(layout));
            if icon_button(&mut child, Icon::Left, "The rows before", "").clicked() {
                self.first = self.first.saturating_sub(100);
            }
            let last = (self.first + 100).min(all);
            let words = format!("{} to {last} of {}", self.first + 1, count(all as usize, "row", "rows"));
            child.label(egui::RichText::new(words).font(font(12.0)).color(look.soft));
            if icon_button(&mut child, Icon::Right, "The rows after", "").clicked() && last < all {
                self.first += 100;
            }
        }
    }
}

fn colour_of(level: Level, look: &Look) -> Color32 {
    match level {
        Level::Debug => look.faint,
        Level::Plain => look.text,
        Level::Good => look.live,
        Level::Warning => look.warn,
        Level::Bad => look.bad,
    }
}

fn output_line(ui: &mut Ui, line: &crate::work::Line, look: &Look) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, look.hover);
    }
    let ink = colour_of(line.level, look);
    if line.level >= Level::Warning {
        ui.painter().rect_filled(rect.with_max_x(rect.left() + 2.0), 0.0, ink);
    }
    let from = Rect::from_min_size(rect.min + vec2(10.0, 0.0), vec2(58.0, LINE));
    write(ui, from, &line.from, font(11.5), look.faint);
    let tick = Rect::from_min_size(rect.min + vec2(68.0, 0.0), vec2(50.0, LINE));
    if let Some(at) = line.tick {
        write_right(ui, tick, &at.to_string(), font(11.5), look.faint);
    }
    let mut rest = rect.with_min_x(rect.left() + 128.0).with_max_x(rect.right() - 8.0);
    if line.times > 1 {
        rest.max.x -= write_right(ui, rest, &format!("{} times", line.times), font(11.5), look.faint) + 10.0;
    }
    let words = clipped(ui, &line.text, font(12.5), ink, rest.width());
    let cut = words.elided;
    ui.painter().galley(pos2(rest.left(), rest.center().y - words.size().y / 2.0), words, ink);
    let response = if cut { tip(response, "The whole line", "", &line.text) } else { response };
    crate::look::widgets::context_menu(&response, 170.0, |ui| {
        let copy = crate::look::widgets::Item { icon: Some(Icon::Copy), text: "Copy this line", ..Default::default() };
        if crate::look::widgets::item(ui, copy) {
            ui.ctx().copy_text(line.text.clone());
        }
    });
}

/// How the room and its players are connected.
fn connections(ui: &mut Ui, play: &Play, look: &Look) {
    ScrollArea::vertical().id_salt("connections").auto_shrink(false).show(ui, |ui| {
        for line in &play.lines {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, look.hair());
            let icon = if &*line.name == "Room" { Icon::Link } else { Icon::People };
            let sign = Rect::from_min_size(rect.min + vec2(10.0, 0.0), vec2(16.0, rect.height()));
            icon.paint(ui.painter(), sign, if line.gone { look.faint } else { look.live });
            let name = Rect::from_min_size(rect.min + vec2(34.0, 0.0), vec2(80.0, rect.height()));
            write(ui, name, &line.name, strong(12.5), if line.gone { look.faint } else { look.text });
            let mut x = name.right() + 6.0;
            if line.gone {
                write(ui, rect.with_min_x(x), "has left", font(12.5), look.faint);
                continue;
            }
            for (what, value) in &line.facts {
                if x + 112.0 > rect.right() {
                    break;
                }
                let place = Rect::from_min_size(pos2(x, rect.top()), vec2(108.0, rect.height()));
                let wide = write(ui, place, what, font(11.5), look.faint);
                write(ui, place.with_min_x(x + wide + 6.0), value, font(12.5), look.text);
                x += 118.0;
            }
        }
    });
}

/// The rows of a table as a grid. Nothing in it can be changed.
fn rows(ui: &mut Ui, table: &game_interface::description::Table, rows: &supervisor::Rows, look: &Look) {
    use game_interface::description::Kind as Holds;
    let wide = |kind: Holds, name: &str| {
        let least: f32 = match kind {
            Holds::Vec3 | Holds::Text | Holds::Bytes => 150.0,
            Holds::Quat => 190.0,
            Holds::Vec2 => 104.0,
            Holds::U64 | Holds::I64 | Holds::Row | Holds::Asset => 84.0,
            _ => 62.0,
        };
        least.max(name.len() as f32 * 6.6 + 16.0)
    };
    let widths: Vec<f32> = table.columns.iter().map(|c| wide(c.kind, &c.name)).collect();
    let all = widths.iter().sum::<f32>() + 74.0;
    ScrollArea::both().id_salt(("grid", &table.name)).auto_shrink(false).show(ui, |ui| {
        ui.set_min_width(all);
        let (head, _) = ui.allocate_exact_size(vec2(all.max(ui.available_width()), 21.0), Sense::hover());
        let cell = |ui: &Ui, row: Rect, x: f32, width: f32, text: &str, id: egui::FontId, ink: Color32| {
            write(
                ui,
                Rect::from_min_size(pos2(row.left() + x, row.top()), vec2(width - 8.0, row.height())),
                text,
                id,
                ink,
            );
        };
        cell(ui, head, 10.0, 64.0, "Row", strong(11.5), look.soft);
        let mut x = 74.0;
        for (column, width) in table.columns.iter().zip(&widths) {
            cell(ui, head, x, *width, &column.name, strong(11.5), look.soft);
            x += width;
        }
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, look.hair());
        for (n, id) in rows.ids.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(head.width(), LINE), Sense::hover());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, look.hover);
            }
            cell(ui, rect, 10.0, 64.0, &play::row_name(*id), font(12.0), look.faint);
            let mut x = 74.0;
            for (text, width) in play::values(table, rows, n).iter().zip(&widths) {
                cell(ui, rect, x, *width, text, font(12.0), look.text);
                x += width;
            }
        }
    });
}

// ------------------------------------------------------------------------------------------------- steps as sentences

/// What a step has changed, one line for each thing.
fn tell(doc: &Document, change: &Arc<Change>) -> Vec<Told> {
    const MOST: usize = 100;
    let summary = change.summary(0, MOST, false);
    let mut all = Vec::new();
    for entry in summary["entries"].as_array().into_iter().flatten() {
        let id = Id(entry["id"].as_str().and_then(|id| id.parse().ok()).unwrap_or(0));
        let name = entry["name"].as_str().unwrap_or_default().to_owned();
        let sign = match entry["change"].as_str() {
            Some("added") => Icon::Plus,
            Some("removed") => Icon::Minus,
            _ => Icon::Pencil,
        };
        let mut what = Vec::new();
        for (key, pair) in entry["fields"].as_object().into_iter().flatten() {
            match pair.as_array().map(Vec::as_slice) {
                Some([before, after]) => differences(doc, key, before, after, &mut what),
                _ => what.push(format!("{key} is different")),
            }
        }
        all.push(Told { id, sign, name, what: what.join(",  ") });
    }
    let rest = change.records.len().saturating_sub(MOST);
    if rest > 0 {
        let name = count(rest, "more thing", "more things");
        all.push(Told { id: Id(0), sign: Icon::More, name, what: String::new() });
    }
    all
}

/// Looks for the smallest things that are different.
fn differences(doc: &Document, name: &str, before: &Value, after: &Value, all: &mut Vec<String>) {
    if all.len() >= 6 || before == after {
        return;
    }
    if let (Value::Object(a), Value::Object(b)) = (before, after) {
        for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
            let nothing = Value::Null;
            differences(doc, key, a.get(key).unwrap_or(&nothing), b.get(key).unwrap_or(&nothing), all);
        }
        return;
    }
    let words = |value: &Value| -> String {
        match value {
            Value::Null => "nothing".into(),
            Value::String(text) => {
                // Other things are named and not numbered.
                let other = matches!(name, "parent" | "prefab" | "mesh" | "material" | "scene" | "texture");
                let known = text.parse().ok().filter(|_| other).map(|id| doc.name(Id(id)).to_owned());
                known.filter(|name| !name.is_empty()).unwrap_or_else(|| text.clone())
            }
            Value::Array(all) => all.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" "),
            Value::Object(all) if all.is_empty() => "nothing".into(),
            Value::Object(_) => "something".into(),
            other => other.to_string(),
        }
    };
    let name = if name == "parent" { "lies in" } else { name };
    all.push(match (before.is_null(), after.is_null()) {
        (true, _) => format!("{name} {}", words(after)),
        (_, true) => format!("no {name}"),
        _ => format!("{name} {} \u{2192} {}", words(before), words(after)),
    });
}

/// Shows something wherever it can be seen: an object in the world, and other things in the library.
impl Work {
    pub fn show_record(&mut self, id: Id) {
        match self.doc.record(id) {
            Some(Record::Object(node)) => {
                if self.seen() == Some(node.scene) {
                    self.choose(vec![Target::object(id)]);
                }
            }
            Some(Record::Scene { .. }) => drop(self.go_to(id)),
            Some(_) => self.choose_item(id),
            None => {}
        }
    }
}
