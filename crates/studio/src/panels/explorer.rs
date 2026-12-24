//! Everything in the scene as a list that opens and closes. It only draws the rows that can be seen, so it does not
//! matter how many there are.

use crate::actions;
use crate::look::fields::{self, Touch};
use crate::look::widgets::{context_menu, empty, focus_ring, icon_button, write, write_right};
use crate::look::{Icon, Look, font, size, strong};
use crate::panels::{icon_of, menus};
use crate::stage::Target;
use crate::work::{Dragged, Host, Place, Work};
use authoring::{Edit, Id};
use egui::{Id as Name, Key, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::collections::HashSet;

struct Row {
    target: Target,
    depth: u16,
    below: bool,
    open: bool,
}

#[derive(Default)]
pub struct State {
    /// The row that the pointer is on. The world marks it.
    pub hovered: Option<Target>,
    pub query: String,
    rows: Vec<Row>,
    /// For which state of the project the rows are right.
    key: Option<(u64, Option<Id>, String)>,
    stale: bool,
    /// Open parts of instances. Those of objects are kept with the project.
    parts: HashSet<Target>,
    chosen: HashSet<Target>,
    chosen_key: u64,
    /// Where the last click was, for choosing a range.
    anchor: Option<Target>,
    pub renaming: Option<Id>,
    offset: f32,
    /// The choice came from this list, so it does not have to jump there.
    own: bool,
    /// A row that has to come into sight, and how often to try. A list that has just grown does not go to its new end
    /// at once.
    aim: Option<(Target, u8)>,
}

const STEP: f32 = 13.0;

impl State {
    /// Looks for the rows again if the project or the filter is different.
    fn build(&mut self, work: &Work) {
        let key = (work.listed, work.seen(), self.query.trim().to_lowercase());
        if !self.stale && self.key.as_ref() == Some(&key) {
            return;
        }
        self.stale = false;
        self.rows.clear();
        let Some(seen) = work.seen() else {
            self.key = Some(key);
            return;
        };
        let editor = work.doc.editor();
        if key.2.is_empty() {
            self.add_below(work, editor.children(seen), None, 0);
        } else {
            // Words such as `lamp` find things by what they are.
            let mut next: Vec<Id> = editor.children(seen).iter().rev().copied().collect();
            while let Some(id) = next.pop() {
                next.extend(editor.children(id).iter().rev());
                let Some(node) = work.doc.node(id) else { continue };
                let kind = format!("{:?}", icon_of(node)).to_lowercase();
                if node.name.to_lowercase().contains(&key.2) || kind == key.2 {
                    self.rows.push(Row { target: Target::object(id), depth: 0, below: false, open: false });
                }
            }
        }
        self.key = Some(key);
    }

    fn add_below(&mut self, work: &Work, ids: &[Id], instance: Option<Id>, depth: u16) {
        let editor = work.doc.editor();
        for &id in ids {
            let target = Target { object: instance.unwrap_or(id), part: instance.map(|_| id) };
            let own = editor.children(id);
            // What an instance shows comes from its template, and lies in front of what somebody has added.
            let template = work.doc.node(id).filter(|_| instance.is_none()).and_then(|n| n.prefab);
            let parts = template.map_or(&[][..], |template| editor.children(template));
            let below = !own.is_empty() || !parts.is_empty();
            let open = below && self.is_open(work, target);
            self.rows.push(Row { target, depth, below, open });
            if open {
                self.add_below(work, parts, Some(id), depth + 1);
                self.add_below(work, own, instance, depth + 1);
            }
        }
    }

    fn is_open(&self, work: &Work, target: Target) -> bool {
        match target.part {
            None => work.doc.desk.open.contains(&target.object),
            Some(_) => self.parts.contains(&target),
        }
    }
    fn set_open(&mut self, work: &mut Work, target: Target, open: bool) {
        match (target.part, open) {
            (None, true) => drop(work.doc.desk.open.insert(target.object)),
            (None, false) => drop(work.doc.desk.open.remove(&target.object)),
            (Some(_), true) => drop(self.parts.insert(target)),
            (Some(_), false) => drop(self.parts.remove(&target)),
        }
        self.stale = true;
    }
    pub fn close_all(&mut self, work: &mut Work) {
        work.doc.desk.open.clear();
        self.parts.clear();
        self.stale = true;
    }

    /// Opens everything above a target.
    fn reveal(&mut self, work: &mut Work, target: Target) {
        let mut next = work.doc.node(target.source()).and_then(|n| n.parent);
        while let Some(id) = next {
            let above = if target.part.is_some() {
                Target { object: target.object, part: Some(id) }
            } else {
                Target::object(id)
            };
            if !self.is_open(work, above) {
                self.set_open(work, above, true);
            }
            next = work.doc.node(id).and_then(|n| n.parent);
        }
        if target.part.is_some() {
            self.reveal(work, Target::object(target.object));
            if !self.is_open(work, Target::object(target.object)) {
                self.set_open(work, Target::object(target.object), true);
            }
        }
    }
}

pub fn show(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let mut state = std::mem::take(&mut work.explorer);
    state.show(ui, work, host);
    // Somebody else may have asked for something in the meantime.
    state.renaming = work.explorer.renaming.take().or(state.renaming);
    work.explorer = state;
}

impl State {
    fn show(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        self.head(ui, work);
        self.hovered = None;
        if self.chosen_key != work.doc.chosen() {
            self.chosen_key = work.doc.chosen();
            self.chosen = work.doc.choice().objects.iter().copied().collect();
            if let Some(last) = work.doc.choice().last().filter(|_| !self.own && self.query.is_empty()) {
                self.reveal(work, last);
                self.aim = Some((last, 4));
            }
            self.own = false;
        }
        self.build(work);
        if self.rows.is_empty() {
            if !self.query.trim().is_empty() {
                empty(ui, Icon::Search, "Nothing has this name", "Kinds work as well, such as lamp or camera");
            } else if work.seen().is_some() {
                empty(ui, Icon::Block, "Nothing is here yet", "Drag something from the library into the world");
            } else {
                empty(ui, Icon::Scene, "No scene", "Add one with the menu Add");
            }
            return;
        }
        let height = ui.available_height();
        let mut area = ScrollArea::vertical().id_salt("rows").auto_shrink(false);
        if let Some((target, tries)) = self.aim.take()
            && let Some(n) = self.rows.iter().position(|r| r.target == target)
        {
            let top = n as f32 * size::ROW;
            if top < self.offset || top + size::ROW > self.offset + height {
                area = area.vertical_scroll_offset((top - height * 0.4).max(0.0));
                self.aim = tries.checked_sub(1).map(|tries| (target, tries));
                ui.ctx().request_repaint();
            }
        }
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let mut wish = None;
        let mut rows = std::mem::take(&mut self.rows);
        // Some empty rows at the end, to let go of everything or to take something out of its group.
        let output = area.show_rows(ui, size::ROW, rows.len() + 3, |ui, range| {
            for row in &rows[range.start.min(rows.len())..range.end.min(rows.len())] {
                let found = self.row(ui, work, host, row);
                wish = wish.take().or(found);
            }
            // The rest of the list takes things out of everything.
            let rest = ui.available_rect_before_wrap();
            if rest.height() > 4.0 {
                let response = ui.interact(rest, Name::unique("explorer rest"), Sense::click());
                if response.clicked() {
                    work.choose(Vec::new());
                }
                if response.dnd_release_payload::<Dragged>().is_some_and(|d| *d == Dragged::Objects) {
                    let plan = actions::hang(&work.doc, &work.doc.choice().objects, None);
                    work.apply(host, plan);
                }
            }
        });
        std::mem::swap(&mut self.rows, &mut rows);
        self.offset = output.state.unclamped_offset().y;
        match wish {
            Some(Wish::Open(target, open)) => self.set_open(work, target, open),
            Some(Wish::Choose(target, held)) => self.choose(work, target, held),
            None => {}
        }
        self.keys(ui, work);
    }

    fn head(&mut self, ui: &mut Ui, work: &mut Work) {
        let place = ui.available_rect_before_wrap();
        let (rect, _) = ui.allocate_exact_size(vec2(place.width(), size::HEAD + 4.0), Sense::hover());
        let inside = rect.shrink2(vec2(6.0, 4.0));
        let right = Rect::from_min_max(pos2(inside.right() - 24.0, inside.top()), inside.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(right));
        if icon_button(&mut child, Icon::BelowSide, "Close all rows", "").clicked() {
            self.close_all(work);
        }
        let field = Rect::from_min_max(inside.min, pos2(right.left() - 4.0, inside.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field).id_salt("find"));
        let hint = match &work.inner {
            Some(_) => "Find in this template",
            None => "Find in this scene",
        };
        crate::look::places::note(hint, field);
        fields::search(&mut child, Name::unique("explorer search"), &mut self.query, hint);
    }

    fn row(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, row: &Row) -> Option<Wish> {
        let look = Look::of(ui);
        let target = row.target;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size::ROW), Sense::hover());
        let name = Name::unique("explorer row").with(target);
        let response = ui.interact(rect, name, Sense::click_and_drag());
        let node = work.doc.node(target.source())?;
        let chosen = self.chosen.contains(&target);
        let hidden = work.doc.desk.hidden.contains(&target.source());
        let locked = work.doc.desk.locked.contains(&target.source());
        let gone = target.part.is_some_and(|part| {
            work.doc.node(target.object).and_then(|n| n.overrides.get(&part)).is_some_and(|o| o.hidden)
        });
        let hovered = response.hovered();
        crate::look::places::note(&node.name, rect);
        if chosen {
            ui.painter().rect_filled(rect, 0.0, look.chosen);
            ui.painter().rect_filled(rect.with_max_x(rect.left() + 2.0), 0.0, look.rubric);
        } else if hovered {
            ui.painter().rect_filled(rect, 0.0, look.hover);
        }
        focus_ring(ui, &response, rect.shrink(1.0));
        let mut wish = None;
        let mut x = rect.left() + 6.0 + STEP * f32::from(row.depth);
        // Lines that lead the eye down from the thing above.
        for depth in 0..row.depth {
            let at = rect.left() + 12.0 + STEP * f32::from(depth);
            ui.painter().vline(at.round() + 0.5, rect.y_range(), look.hair());
        }
        if row.below {
            let arrow = Rect::from_min_size(pos2(x, rect.top()), vec2(13.0, rect.height()));
            let click = ui.interact(arrow.expand2(vec2(2.0, 0.0)), name.with("open"), Sense::click());
            let icon = if row.open { Icon::Down } else { Icon::Right };
            icon.paint_sized(ui.painter(), arrow, 12.0, if click.hovered() { look.text } else { look.faint });
            if click.clicked() {
                wish = Some(Wish::Open(target, !row.open));
            }
        }
        x += 14.0;
        let icon = if target.part.is_some() && node.prefab.is_none() && node.parts == Default::default() {
            Icon::Group
        } else {
            icon_of(node)
        };
        let ink = match (hidden || gone, chosen, target.part.is_some()) {
            (true, ..) => look.off,
            (_, true, _) | (_, _, false) => look.text,
            (_, _, true) => look.soft,
        };
        let sign = Rect::from_min_size(pos2(x, rect.top()), vec2(size::ICON, rect.height()));
        let tint = if hidden || gone { look.off } else { look.soft };
        icon.paint(ui.painter(), sign, tint);
        x += size::ICON + 5.0;

        // Eye and lock only appear where they say something, or where somebody may want them.
        let mut right = rect.right() - 6.0;
        if target.part.is_none() && self.query.trim().is_empty() || hidden || locked {
            let signs = [(locked, Icon::Lock, Icon::Unlock, "Lock", 1u8), (hidden, Icon::EyeOff, Icon::Eye, "Hide", 0)];
            for (on, sign_on, sign_off, words, what) in signs.into_iter().rev() {
                if !on && !hovered && !ui.rect_contains_pointer(rect) {
                    continue;
                }
                let place = Rect::from_min_max(pos2(right - 17.0, rect.top()), pos2(right, rect.bottom()));
                let click = ui.interact(place, name.with(words), Sense::click());
                let colour = if click.hovered() || on { look.text } else { look.faint };
                (if on { sign_on } else { sign_off }).paint_sized(ui.painter(), place, 14.0, colour);
                if click.clicked() {
                    let ids: Vec<Id> = if chosen {
                        work.doc.choice().objects.iter().filter(|t| t.part.is_none()).map(|t| t.object).collect()
                    } else {
                        vec![target.object]
                    };
                    if what == 0 { work.hide(&ids, !hidden) } else { work.lock(&ids, !locked) }
                }
                right -= 18.0;
            }
        }
        let node = work.doc.node(target.source())?;
        let mut words = Rect::from_min_max(pos2(x, rect.top()), pos2(right - 2.0, rect.bottom()));
        if self.renaming == Some(target.source()) {
            let field = Name::unique("rename row");
            if !fields::is_writing(ui.ctx(), field) {
                fields::start_writing(ui.ctx(), field, &node.name);
            }
            let now = node.name.clone();
            let place = words.expand2(vec2(6.0, 0.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("rename"));
            let touch = fields::text(&mut child, field, place.width(), Some(&now), "");
            if let Touch::Done(new) = touch {
                let edit = Edit::Rename { id: target.source(), name: new.trim().to_owned() };
                work.apply(host, Some((format!("Rename {now}"), vec![edit])));
            }
            if !fields::is_writing(ui.ctx(), field) {
                self.renaming = None;
            }
            return wish;
        }
        if !self.query.trim().is_empty()
            && let Some(parent) = node.parent
        {
            let half = Rect::from_min_max(pos2(words.center().x, words.top()), words.max);
            words.max.x -= write_right(ui, half, work.doc.name(parent), font(11.5), look.faint) + 8.0;
        }
        write(ui, words, &node.name, font(13.0), ink);

        if hovered {
            self.hovered = Some(target);
        }
        if response.clicked() && wish.is_none() {
            work.active = Place::Explorer;
            wish = Some(Wish::Choose(target, ui.input(|i| i.modifiers)));
        }
        if response.double_clicked() {
            host.command(crate::commands::Command::Frame);
        }
        if response.secondary_clicked() && !chosen {
            self.own = true;
            work.choose(vec![target]);
        }
        context_menu(&response, 236.0, |ui| menus::object(ui, work, host));
        if response.drag_started() && target.part.is_none() {
            if !chosen {
                self.own = true;
                work.choose(vec![target]);
            }
            egui::DragAndDrop::set_payload(ui.ctx(), Dragged::Objects);
        }
        let above = response.dnd_hover_payload::<Dragged>().is_some_and(|d| *d == Dragged::Objects);
        if above && !chosen && target.part.is_none() {
            ui.painter().rect_stroke(rect.shrink(1.0), 2.0, Stroke::new(1.5, look.rubric), StrokeKind::Inside);
            if response.dnd_release_payload::<Dragged>().is_some() {
                let plan = actions::hang(&work.doc, &work.doc.choice().objects, Some(target.object));
                if work.apply(host, plan).is_some() {
                    self.set_open(work, target, true);
                }
            }
        }
        wish
    }

    fn choose(&mut self, work: &mut Work, target: Target, held: egui::Modifiers) {
        self.own = true;
        let anchor = self.anchor.and_then(|a| self.rows.iter().position(|r| r.target == a));
        let here = self.rows.iter().position(|r| r.target == target);
        match (held.shift, anchor, here) {
            (true, Some(a), Some(b)) => {
                let (from, to) = (a.min(b), a.max(b));
                let mut objects: Vec<Target> = self.rows[from..=to].iter().map(|r| r.target).collect();
                if held.ctrl {
                    let more: HashSet<Target> = objects.iter().copied().collect();
                    let old = work.doc.choice().objects.iter().copied().filter(|t| !more.contains(t));
                    objects = old.chain(objects.iter().copied()).collect();
                }
                if b < a {
                    objects.reverse();
                }
                work.choose(objects);
            }
            _ if held.ctrl => {
                work.toggle(target);
                self.anchor = Some(target);
            }
            _ => {
                work.choose(vec![target]);
                self.anchor = Some(target);
            }
        }
    }

    /// Arrow keys go through the list as long as it was used last.
    fn keys(&mut self, ui: &Ui, work: &mut Work) {
        let busy = work.active != Place::Explorer || ui.ctx().egui_wants_keyboard_input() || ui.ctx().any_popup_open();
        let Some(last) = work.doc.choice().last().filter(|_| !busy) else { return };
        let Some(now) = self.rows.iter().position(|r| r.target == last) else { return };
        let (pressed, held) = ui.input(|i| {
            let keys = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight];
            (keys.map(|k| i.key_pressed(k)), i.modifiers)
        });
        let row = &self.rows[now];
        let (target, below, open) = (row.target, row.below, row.open);
        let mut to = None;
        match pressed {
            [true, ..] => to = now.checked_sub(1),
            [_, true, ..] => to = Some(now + 1).filter(|n| *n < self.rows.len()),
            [_, _, true, _] if open => self.set_open(work, target, false),
            [_, _, true, _] => to = self.rows[..now].iter().rposition(|r| r.depth < self.rows[now].depth),
            [_, _, _, true] if below && !open => self.set_open(work, target, true),
            [_, _, _, true] if below => to = Some(now + 1).filter(|n| *n < self.rows.len()),
            _ => {}
        }
        if let Some(to) = to {
            let target = self.rows[to].target;
            if held.shift {
                self.choose(work, target, egui::Modifiers::SHIFT);
            } else {
                work.choose(vec![target]);
                self.anchor = Some(target);
            }
            // Lets the list follow.
            self.own = false;
        }
    }
}

enum Wish {
    Open(Target, bool),
    Choose(Target, egui::Modifiers),
}

/// What somebody drags, beside the pointer.
pub fn paint_dragged(ui: &Ui, work: &Work) {
    let Some(dragged) = egui::DragAndDrop::payload::<Dragged>(ui.ctx()) else { return };
    let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let look = Look::of(ui);
    let (icon, words) = match *dragged {
        Dragged::Objects => match work.doc.choice().objects[..] {
            [one] => (work.doc.node(one.object).map_or(Icon::Group, icon_of), work.doc.name(one.object).to_owned()),
            ref many => (Icon::Group, format!("{} objects", many.len())),
        },
        Dragged::Material(id) => (Icon::Material, work.doc.name(id).to_owned()),
        Dragged::Image(id) => (Icon::Image, work.doc.name(id).to_owned()),
        Dragged::New(new) => (menus::icon_of_new(new), new.name(&work.doc)),
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Name::unique("dragged")));
    let words = painter.layout_no_wrap(words, strong(12.0), look.inverse_text);
    let rect = Rect::from_min_size(at + vec2(14.0, 10.0), vec2(words.size().x + 30.0, 21.0));
    painter.rect_filled(rect, 2.0, look.inverse);
    icon.paint_sized(
        &painter,
        Rect::from_min_size(rect.min + vec2(5.0, 0.0), vec2(14.0, 21.0)),
        14.0,
        look.inverse_text,
    );
    painter.galley(pos2(rect.left() + 23.0, rect.center().y - words.size().y / 2.0), words, look.inverse_text);
}
