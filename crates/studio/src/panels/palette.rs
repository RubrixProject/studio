//! One field for everything: commands, objects, things of the library, and the operations that the command line and
//! agents use as well. Those come from the same catalogue, so nothing exists only for one of them.

use crate::commands::{self, Command};
use crate::look::widgets::{ROUND, Weight, button, wide_button, write, write_right};
use crate::look::{Icon, Look, font, places, size, strong};
use crate::panels::{icon_of, menus};
use crate::work::{Host, Work, sentence};
use authoring::{Edit, Id, Record};
use egui::{Id as Name, Key, Modifiers, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};
use kit::actions::{App, Rights, describe, search};
use serde_json::{Map, Value, json};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Debug, PartialEq)]
enum Found {
    Command(Command),
    Object(Id),
    Item(Id),
    Operation(String),
}

pub struct Palette {
    query: String,
    key: Option<(String, u64)>,
    found: Vec<Found>,
    now: usize,
    jump: bool,
    form: Option<Form>,
}

impl Default for Palette {
    fn default() -> Palette {
        Palette { query: String::new(), key: None, found: Vec::new(), now: 0, jump: true, form: None }
    }
}

/// Operations that only read. Studio has commands of its own for all others that change something.
const READ: [&str; 8] = ["summary", "find", "inspect", "changes", "validate", "build", "simulate", "multiplayer"];
/// What they may do. A person who types them here has asked for it.
const MAY: Rights =
    Rights { export: false, edit: false, import: false, render: true, run: true, loopback: true, interactive: false };

/// An operation with everything that it needs to know.
struct Form {
    name: String,
    more: String,
    /// Other things that it can be told.
    also: String,
    text: String,
    edit: bool,
    /// What it answered, and whether that is bad news.
    answer: Option<(String, bool)>,
    waits: Option<Receiver<Result<Value, String>>>,
}

impl Palette {
    /// Returns whether it stays open.
    pub fn show(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) -> bool {
        let look = Look::of(ui);
        let whole = ui.ctx().content_rect();
        let wide = 580f32.min(whole.width() - 40.0);
        let at = pos2((whole.center().x - wide / 2.0).round(), whole.top() + size::BAR + 6.0);
        let area = egui::Area::new(Name::unique("palette")).order(egui::Order::Foreground).fixed_pos(at);
        let mut open = true;
        let shown = area.show(ui.ctx(), |ui| {
            let frame = egui::Frame::NONE
                .fill(look.sheet)
                .stroke(egui::Stroke::new(1.0, look.edge))
                .corner_radius(4.0)
                .shadow(ui.style().visuals.popup_shadow);
            frame.show(ui, |ui| {
                ui.set_width(wide);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                match self.form.take() {
                    Some(form) => self.form = form.show(ui, work, host, &mut open),
                    None => open = self.list(ui, work, host, whole),
                }
            });
        });
        let outside = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.latest_pos().is_some_and(|p| !shown.response.rect.contains(p))
        });
        if outside || ui.input(|i| i.key_pressed(Key::Escape)) {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            open = false;
        }
        if !open {
            work.doc.cancel();
        }
        open
    }

    fn list(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, whole: Rect) -> bool {
        let look = Look::of(ui);
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let sign = Rect::from_min_size(head.min + vec2(12.0, 0.0), vec2(16.0, 40.0));
        Icon::Search.paint(ui.painter(), sign, look.soft);
        let high = ui.fonts_mut(|fonts| fonts.row_height(&font(14.5)));
        let field = head.with_min_x(head.left() + 36.0).with_max_x(head.right() - 12.0);
        let field = Rect::from_center_size(field.center(), vec2(field.width(), high));
        let (up, down, enter) = ui.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key) as isize;
            (count(Key::ArrowUp), count(Key::ArrowDown), count(Key::Enter) > 0)
        });
        let edit = egui::TextEdit::singleline(&mut self.query)
            .id(Name::unique("palette query"))
            .frame(egui::Frame::NONE)
            .font(font(14.5))
            .hint_text(RichText::new("Find a command, an object or something in the library").font(font(14.5)))
            .desired_width(field.width());
        let response = ui.put(field, edit);
        response.request_focus();
        places::note("Palette", field);
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, look.hair());

        let key = (self.query.trim().to_lowercase(), work.listed);
        if self.key.as_ref() != Some(&key) {
            self.found = look_for(work, &key.0);
            self.key = Some(key);
            (self.now, self.jump) = (0, true);
        }
        if up + down != 0 && !self.found.is_empty() {
            let last = self.found.len() as isize - 1;
            self.now = (self.now as isize + down - up).clamp(0, last) as usize;
            self.jump = true;
        }
        if self.found.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            write(ui, rect.shrink2(vec2(14.0, 0.0)), "Nothing has these words", font(13.0), look.faint);
            return true;
        }
        const ROW: f32 = 27.0;
        let most = ((whole.height() - 160.0) / ROW).clamp(4.0, 13.0).floor();
        let mut chosen = enter.then_some(self.now);
        let mut area = ScrollArea::vertical().id_salt("found").max_height(most * ROW).auto_shrink([false, true]);
        if std::mem::take(&mut self.jump) {
            let top = self.now as f32 * ROW;
            let id = Name::unique("palette offset");
            let old: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
            let new = old.clamp(top + ROW - most * ROW, top).max(0.0);
            area = area.vertical_scroll_offset(new);
        }
        let output = area.show_rows(ui, ROW, self.found.len(), |ui, range| {
            for n in range {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                if n == self.now {
                    ui.painter().rect_filled(rect, 0.0, look.chosen);
                    ui.painter().rect_filled(rect.with_max_x(rect.left() + 2.0), 0.0, look.rubric);
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 0.0, look.hover);
                }
                paint_row(ui, work, &self.found[n], rect, &look);
                if response.clicked() {
                    chosen = Some(n);
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(Name::unique("palette offset"), output.state.clamped_offset().y));
        ui.add_space(4.0);
        let Some(found) = chosen.and_then(|n| self.found.get(n)).cloned() else { return true };
        match found {
            Found::Command(command) if !menus::possible(command, work) => return true,
            Found::Command(command) => host.command(command),
            Found::Object(id) => {
                work.show_record(id);
                host.command(Command::Frame);
            }
            Found::Item(id) => {
                work.show_record(id);
                host.prefs.right.open = true;
            }
            Found::Operation(name) => {
                self.form = Form::of(&name, work);
                return self.form.is_some();
            }
        }
        false
    }
}

fn paint_row(ui: &Ui, work: &Work, found: &Found, rect: Rect, look: &Look) {
    let doc = &work.doc;
    let (icon, name, right, keys) = match found {
        Found::Command(command) => (command.spec().icon, command.spec().name, String::new(), command.keys()),
        Found::Object(id) => {
            let node = doc.node(*id);
            let above = node.and_then(|n| n.parent).map_or(String::new(), |id| format!("in {}", doc.name(id)));
            (node.map(icon_of), doc.name(*id), above, String::new())
        }
        Found::Item(id) => {
            let (icon, kind) = match doc.record(*id) {
                Some(Record::Scene { .. }) => (Icon::Scene, "scene"),
                Some(Record::Prefab { .. }) => (Icon::Template, "template"),
                Some(Record::Material { .. }) => (Icon::Material, "material"),
                Some(record) if crate::actions::is_image(record) => (Icon::Image, "image"),
                _ => (Icon::Model, "model"),
            };
            (Some(icon), doc.name(*id), kind.into(), String::new())
        }
        Found::Operation(name) => (Some(Icon::Agent), name.as_str(), "operation".into(), String::new()),
    };
    let wants = match found {
        Found::Command(command) => menus::missing(*command, work),
        _ => None,
    };
    let off = wants.is_some();
    let right = wants.map_or(if keys.is_empty() { right } else { keys }, str::to_owned);
    if let Some(icon) = icon {
        let sign = Rect::from_min_size(rect.min + vec2(12.0, 0.0), vec2(16.0, rect.height()));
        icon.paint(ui.painter(), sign, if off { look.off } else { look.soft });
    }
    let inside = Rect::from_min_max(pos2(rect.left() + 36.0, rect.top()), pos2(rect.right() - 14.0, rect.bottom()));
    let cut = write_right(ui, inside, &right, font(12.0), look.faint) + 12.0;
    write(ui, inside.with_max_x(inside.right() - cut), name, font(13.5), if off { look.off } else { look.text });
}

/// How well a name fits to words. Smaller is better.
fn fit(name: &str, words: &[&str]) -> Option<u32> {
    let mut sum = 0;
    for word in words {
        let at = name.find(word)?;
        let begins = at == 0 || name[..at].ends_with([' ', '_', '-']);
        sum += if at == 0 {
            0
        } else if begins {
            1
        } else {
            4
        };
    }
    Some(sum * 100 + name.len().min(99) as u32)
}

fn look_for(work: &Work, query: &str) -> Vec<Found> {
    let commands = || commands::ALL.iter().filter(|s| s.command != Command::Search);
    if query.is_empty() {
        let (can, cannot): (Vec<_>, Vec<_>) = commands().partition(|s| menus::possible(s.command, work));
        return can.into_iter().chain(cannot).map(|s| Found::Command(s.command)).collect();
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut all: Vec<(u32, u8, Found)> = Vec::new();
    for spec in commands() {
        let name = spec.name.to_lowercase();
        // Whoever remembers another word for it finds it by its explanation.
        let found = fit(&name, &words).or_else(|| fit(&spec.more.to_lowercase(), &words).map(|n| n + 900));
        if let Some(rank) = found {
            let off = !menus::possible(spec.command, work);
            // What waits for something else comes behind what works, but before what only its explanation has found.
            all.push((rank + u32::from(off) * 500, 0, Found::Command(spec.command)));
        }
    }
    let mut objects = Vec::new();
    for (id, record) in &work.doc.project().records {
        let Some(rank) = fit(&record.name().to_lowercase(), &words) else { continue };
        match record {
            // Objects of another scene or template cannot be seen now.
            Record::Object(node) if Some(node.scene) == work.seen() => objects.push((rank, 2, Found::Object(*id))),
            Record::Object(_) => {}
            _ => all.push((rank, 1, Found::Item(*id))),
        }
    }
    objects.sort_by_key(|(rank, ..)| *rank);
    all.extend(objects.into_iter().take(60));
    let known = search("", Rights::terminal());
    for item in known["operations"].as_array().into_iter().flatten() {
        let Some(name) = item["op"].as_str() else { continue };
        if is_offered(name)
            && let Some(rank) = fit(name, &words)
        {
            all.push((rank + 300, 3, Found::Operation(name.to_owned())));
        }
    }
    all.sort_by_key(|(rank, kind, _)| (*rank, *kind));
    all.into_iter().map(|(.., found)| found).collect()
}

fn is_offered(name: &str) -> bool {
    READ.contains(&name) || describe(name).is_ok_and(|d| d["edit"] == true) && !matches!(name, "import" | "reimport")
}

impl Form {
    fn of(name: &str, work: &Work) -> Option<Form> {
        let known = describe(name).ok()?;
        let schema = &known["schema"];
        let properties = schema["properties"].as_object().cloned().unwrap_or_default();
        let needed: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut all = Map::new();
        all.insert("op".into(), name.into());
        for (key, kind) in &properties {
            // Things that are needed, and a few that everybody wants here.
            if key != "op"
                && (needed.contains(&key.as_str()) || matches!(key.as_str(), "position" | "values" | "offset"))
            {
                all.insert(key.clone(), first_value(key, kind, &schema["$defs"], work));
            }
        }
        let also: Vec<&str> =
            properties.keys().map(String::as_str).filter(|key| *key != "op" && !all.contains_key(*key)).collect();
        let text = serde_json::to_string_pretty(&Value::Object(all)).ok()?;
        Some(Form {
            name: name.into(),
            more: schema["description"].as_str().unwrap_or_default().into(),
            also: if also.is_empty() { String::new() } else { format!("It also knows: {}", also.join(", ")) },
            text,
            edit: known["edit"] == true,
            answer: None,
            waits: None,
        })
    }

    /// Returns itself as long as somebody still needs it.
    fn show(mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, open: &mut bool) -> Option<Form> {
        let look = Look::of(ui);
        if let Some(waits) = &self.waits {
            if let Ok(answer) = waits.try_recv() {
                self.answer = Some(match answer {
                    Ok(value) => (serde_json::to_string_pretty(&value).unwrap_or_default(), false),
                    Err(why) => (sentence(&why), true),
                });
                self.waits = None;
            } else {
                ui.ctx().request_repaint_after_secs(0.1);
            }
        }
        let mut keep = true;
        egui::Frame::NONE.inner_margin(egui::Margin::same(14)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.horizontal(|ui| {
                if crate::look::widgets::icon_button(ui, Icon::Left, "Back to the search", "").clicked() {
                    keep = false;
                }
                ui.label(RichText::new(&self.name).font(strong(14.5)).color(look.text));
                ui.label(
                    RichText::new("The same operation that agents and the command line use")
                        .font(font(12.0))
                        .color(look.faint),
                );
            });
            if !self.more.is_empty() {
                ui.label(RichText::new(&self.more).font(font(12.5)).color(look.soft));
            }
            let edit = egui::TextEdit::multiline(&mut self.text)
                .id(Name::unique("operation"))
                .font(font(13.0))
                .desired_width(f32::INFINITY)
                .desired_rows(5)
                .code_editor();
            ScrollArea::vertical().id_salt("operation").max_height(220.0).show(ui, |ui| ui.add(edit));
            if !self.also.is_empty() {
                ui.label(RichText::new(&self.also).font(font(12.0)).color(look.faint));
            }
            if let Some((text, bad)) = &self.answer {
                let ink = if *bad { look.bad } else { look.text };
                ScrollArea::vertical().id_salt("answer").max_height(200.0).show(ui, |ui| {
                    egui::Frame::NONE.fill(look.field).corner_radius(ROUND).inner_margin(8.0).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(text).font(font(12.0)).color(ink)).selectable(true));
                    });
                });
            }
            ui.horizontal(|ui| {
                if self.edit {
                    let done = wide_button(ui, None, "Apply", Weight::First, 74.0);
                    places::note("Apply", done.rect);
                    if done.clicked() {
                        match self.read() {
                            Ok(edit) => {
                                let label = format!("{} by hand", sentence(&self.name));
                                if work.apply_new(host, Some((label, vec![edit]))).is_some() {
                                    *open = false;
                                }
                            }
                            Err(why) => self.answer = Some((why, true)),
                        }
                    }
                    let tried = button(ui, None, "Show what it does", Weight::Plain);
                    places::note("Show what it does", tried.rect);
                    if tried.clicked() {
                        let shown = self.read().and_then(|edit| work.doc.preview(vec![edit]));
                        self.answer = Some(match shown {
                            Ok(change) => {
                                let count =
                                    crate::panels::count(change.records.len(), "thing changes", "things change");
                                (format!("{count}. The world shows it until you close this"), false)
                            }
                            Err(why) => (sentence(&why), true),
                        });
                    }
                } else if self.waits.is_none() {
                    let run = wide_button(ui, None, "Run", Weight::First, 74.0);
                    places::note("Run", run.rect);
                    if run.clicked() {
                        match serde_json::from_str::<Value>(&self.text) {
                            Ok(input) => self.run(input, work, host),
                            Err(why) => self.answer = Some((format!("This is not JSON: {why}"), true)),
                        }
                    }
                } else {
                    ui.label(RichText::new("It is working").font(font(12.5)).color(look.soft));
                }
            });
        });
        if !keep {
            work.doc.cancel();
        }
        keep.then_some(self)
    }

    fn read(&self) -> Result<Edit, String> {
        serde_json::from_str(&self.text).map_err(|why| format!("This does not fit: {why}"))
    }

    /// Runs an operation that only reads, from the project on the disk. Every step is there as soon as it is made.
    fn run(&mut self, input: Value, work: &mut Work, host: &Host) {
        work.doc.cancel();
        let (tell, waits) = channel();
        let (root, wake) = (work.doc.editor().root().to_owned(), host.wake.clone());
        std::thread::spawn(move || {
            let answer = App::new(root, MAY).execute(input).map(|answer| answer.info);
            let _ = tell.send(answer);
            wake();
        });
        (self.waits, self.answer) = (Some(waits), None);
    }
}

/// A value to begin with: what is chosen, where that makes sense.
fn first_value(key: &str, kind: &Value, defs: &Value, work: &Work) -> Value {
    let doc = &work.doc;
    let chosen: Vec<Id> = doc.choice().objects.iter().map(|t| t.object).collect();
    let last = chosen.last().or(doc.choice().item.as_ref()).copied();
    match key {
        "scene" => return work.seen().map_or(json!("1"), |id| json!(id)),
        "id" | "source" | "child" => return last.map_or(json!("1"), |id| json!(id)),
        "ids" => return json!(chosen),
        "name" => return json!("New name"),
        "prefab" => return work.lists.templates.first().map_or(json!("1"), |(id, _)| json!(id)),
        _ => {}
    }
    let kind = match kind["$ref"].as_str().and_then(|name| name.strip_prefix("#/$defs/")) {
        Some(name) => &defs[name],
        None => kind,
    };
    let of = kind["type"].as_str().or_else(|| kind["type"].as_array()?.first()?.as_str());
    match of {
        Some("array") => {
            let n = kind["minItems"].as_u64().unwrap_or(0).min(4);
            json!(vec![0; n as usize])
        }
        Some("number" | "integer") => json!(1),
        Some("boolean") => json!(false),
        Some("string") => json!(""),
        _ => json!({}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_names_come_first() {
        let rank = |name: &str| fit(name, &["la"]);
        assert!(rank("lamp") < rank("the lamp"));
        assert!(rank("the lamp") < rank("island"));
        assert_eq!(rank("sun"), None);
        assert!(fit("harbour lamp 3", &["lamp", "harb"]).is_some());
    }

    #[test]
    fn every_offered_operation_is_in_the_catalogue() {
        for name in READ {
            assert!(describe(name).is_ok(), "{name}");
        }
        assert!(is_offered("grid") && !is_offered("play") && !is_offered("undo") && !is_offered("import"));
    }
}
