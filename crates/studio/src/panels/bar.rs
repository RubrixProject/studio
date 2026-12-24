//! The bars above and below the world.

use crate::brand::{self, Mark};
use crate::commands::Command;
use crate::document::Saving;
use crate::look::widgets::{Item, Weight, button, caption, divide, item, menu, tip, wide_button, write, write_right};
use crate::look::{Icon, Look, font, places, size, strong};
use crate::panels::{count, menus};
use crate::play::Play;
use crate::stage::Target;
use crate::work::{Host, Work};
use authoring::Id;
use egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

fn part(ui: &mut Ui, rect: Rect, name: &str, layout: Layout) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout).id_salt(name));
    child.spacing_mut().item_spacing = vec2(3.0, 0.0);
    child
}

/// Menus, the scene, and the button that starts the game.
pub fn top(ui: &mut Ui, work: &mut Work, host: &mut Host, play: Option<&Play>) {
    let look = Look::of(ui);
    let rect = ui.max_rect();
    let middle = Layout::left_to_right(Align::Center);
    ui.painter().rect_filled(rect, 0.0, if play.is_some() { look.live_ground } else { look.bar });
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, look.hair());
    let mark = Rect::from_min_size(rect.min + vec2(9.0, 0.0), vec2(22.0, rect.height()));
    brand::paint(ui.painter(), Mark::Studio, Rect::from_center_size(mark.center(), Vec2::splat(22.0)), look.text);

    let mut left = part(ui, rect.with_min_x(mark.right() + 7.0), "menus", middle);
    menus::main(&mut left, work, host);
    let left_end = left.min_rect().right();

    let mut right = part(ui, rect.with_max_x(rect.right() - 8.0), "play", Layout::right_to_left(Align::Center));
    if play.is_some() {
        let stop = wide_button(&mut right, Some(Icon::Stop), "Stop", Weight::First, 84.0);
        places::note("Stop", stop.rect);
        if tip(stop, "Stop", &Command::Play.keys(), "").clicked() {
            host.command(Command::Stop);
        }
    } else {
        let more = button(&mut right, Some(Icon::Down), "", Weight::Quiet);
        places::note("Play more", more.rect);
        menu(&more, 262.0, |ui| menus::playing(ui, work, host));
        right.add_space(-2.0);
        let here = wide_button(&mut right, Some(Icon::Play), "Play", Weight::First, 78.0);
        places::note("Play", here.rect);
        let spec = Command::Play.spec();
        if tip(here, spec.name, &Command::Play.keys(), spec.more).clicked() {
            host.command(Command::Play);
        }
    }
    right.add_space(6.0);
    search_field(&mut right, host, &look, rect.width() >= 780.0);
    let right_end = right.min_rect().left();

    // The scene stands in the middle of the window, as long as there is room for it.
    let name = work.scene().map_or("No scene", |id| work.doc.name(id)).to_owned();
    let words = ui.painter().layout_no_wrap(name.clone(), strong(13.0), look.text).size().x.min(260.0);
    let (saved, ink) = match &work.doc.saving {
        Saving::Saved => ("Saved", look.faint),
        Saving::Waiting => ("Saving", look.soft),
        Saving::Trouble(_) => ("Not saved", look.bad),
    };
    let wide = words + 46.0 + 58.0;
    let start = (rect.center().x - (words + 46.0) / 2.0).max(left_end + 14.0).min(right_end - wide - 8.0);
    if start < left_end + 6.0 {
        return;
    }
    let mut centre =
        part(ui, Rect::from_min_max(pos2(start, rect.top()), pos2(right_end - 6.0, rect.bottom())), "scene", middle);
    let (place, response) = centre.allocate_exact_size(vec2(words + 46.0, 24.0), Sense::click());
    places::note("Scenes", place);
    if response.hovered() {
        centre.painter().rect_filled(place, 2.0, look.hover);
    }
    Icon::Scene.paint(centre.painter(), Rect::from_min_size(place.min + vec2(5.0, 0.0), vec2(16.0, 24.0)), look.soft);
    write(&centre, place.shrink2(vec2(26.0, 0.0)).with_max_x(place.right() - 18.0), &name, strong(13.0), look.text);
    let arrow = Rect::from_min_size(pos2(place.right() - 18.0, place.top()), vec2(14.0, 24.0));
    Icon::Down.paint_sized(centre.painter(), arrow, 12.0, look.faint);
    menu(&response, 240.0, |ui| scenes(ui, work, host));
    let (state, response) = centre.allocate_exact_size(vec2(56.0, 24.0), Sense::hover());
    write(&centre, state.with_min_x(state.left() + 4.0), saved, font(12.0), ink);
    let why = match &work.doc.saving {
        Saving::Trouble(why) => why.clone(),
        _ => "Studio saves by itself, a moment after each change.".into(),
    };
    tip(response, saved, "", &why);
}

fn search_field(ui: &mut Ui, host: &mut Host, look: &Look, is_roomy: bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(if is_roomy { 196.0 } else { 26.0 }, 24.0), Sense::click());
    places::note("Find", rect);
    ui.painter().rect_filled(rect, 2.0, if response.hovered() { look.field_hover } else { look.field });
    let line = if response.hovered() { look.edge } else { look.line };
    ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
    let sign = Rect::from_min_size(rect.min + vec2(6.0, 0.0), vec2(14.0, rect.height()));
    Icon::Search.paint_sized(ui.painter(), sign, 14.0, look.faint);
    if is_roomy {
        write(ui, rect.with_min_x(rect.left() + 26.0), "Find or do something", font(12.5), look.soft);
        write_right(ui, rect.with_max_x(rect.right() - 7.0), &Command::Search.keys(), font(11.5), look.faint);
    }
    if response.clicked() {
        host.command(Command::Search);
    }
}

fn scenes(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let mut to: Option<Id> = None;
    caption(ui, work.doc.project().name.as_str());
    for (id, name) in &work.lists.scenes {
        let checked = work.scene() == Some(*id);
        if item(ui, Item { icon: Some(Icon::Scene), text: name, checked, ..Item::default() }) {
            to = Some(*id);
        }
    }
    divide(ui);
    menus::entry(ui, work, host, Command::NewScene);
    if let Some(scene) = to {
        if work.inner.is_some() {
            work.leave();
        }
        if let Err(why) = work.go_to(scene) {
            host.complain(why);
        }
    }
}

/// Above the world: what the mouse does there, and how the world is shown.
pub fn tools(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let look = Look::of(ui);
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, look.panel);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, look.hair());
    let middle = Layout::left_to_right(Align::Center);
    let mut left = part(ui, rect.with_min_x(rect.left() + 6.0), "tools", middle);
    left.spacing_mut().item_spacing.x = 2.0;
    for (tool, _) in menus::tools() {
        menus::sign(&mut left, work, host, Command::Take(tool));
    }
    gap(&mut left, &look);
    // Where the world is narrow, signs have to do without their words, and the least important ones go first.
    let words = |text: &'static str, from: f32| if rect.width() >= from { text } else { "" };
    if rect.width() >= 250.0 {
        let own = host.prefs.own_axes;
        let (icon, name) = if own { (Icon::Local, "Own axes") } else { (Icon::World, "World axes") };
        let axes = button(&mut left, Some(icon), words(name, 485.0), Weight::Quiet);
        places::note("Axes", axes.rect);
        let spec = Command::Space.spec();
        if tip(axes, spec.name, &Command::Space.keys(), spec.more).clicked() {
            host.command(Command::Space);
        }
        gap(&mut left, &look);
    }
    menus::sign(&mut left, work, host, Command::Snap);
    let step = host.prefs.step;
    let length = if step < 1.0 { format!("{} cm", (step * 100.0).round()) } else { format!("{step} m") };
    let both = format!("{length}, {}\u{b0}", host.prefs.angle);
    if rect.width() >= 300.0 {
        let steps = button(&mut left, None, if rect.width() >= 350.0 { &both } else { &length }, Weight::Quiet);
        places::note("Steps", steps.rect);
        let steps = tip(steps, "Steps", "", "How far things move and turn at once while snapping is on");
        menu(&steps, 160.0, |ui| menus::steps(ui, host));
    }

    let mut right = part(ui, rect.with_max_x(rect.right() - 6.0), "look", Layout::right_to_left(Align::Center));
    right.spacing_mut().item_spacing.x = 2.0;
    let shown = button(&mut right, Some(Icon::Eye), words("Show", 415.0), Weight::Quiet);
    places::note("Show", shown.rect);
    let shown = tip(shown, "Show", "", "What helps you to work, and is not in the game");
    menu(&shown, 240.0, |ui| menus::showing(ui, work, host));
    let from = button(&mut right, Some(Icon::Focus), words("Look", 415.0), Weight::Quiet);
    places::note("Look", from.rect);
    let from = tip(from, "Look", "", "At what is chosen, or along an axis");
    menu(&from, 232.0, |ui| menus::looking(ui, work, host));
}

fn gap(ui: &mut Ui, look: &Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 16.0), Sense::hover());
    ui.painter().vline(rect.center().x.round() + 0.5, rect.y_range(), look.hair());
}

/// A template lies on the table instead of the scene. That must not be overlooked.
pub fn template(ui: &mut Ui, work: &Work, host: &mut Host) {
    let Some(inner) = &work.inner else { return };
    let look = Look::of(ui);
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, look.chosen);
    let mut left = part(ui, rect.with_min_x(rect.left() + 6.0), "template", Layout::left_to_right(Align::Center));
    let back = work.scene().map_or("scene", |id| work.doc.name(id)).to_owned();
    let response = button(&mut left, Some(Icon::Left), &back, Weight::Quiet);
    places::note("Back to the scene", response.rect);
    if response.clicked() {
        host.command(Command::Leave);
    }
    left.add_space(8.0);
    let (sign, _) = left.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
    Icon::Template.paint(left.painter(), sign, look.rubric);
    left.label(egui::RichText::new(work.doc.name(inner.id)).font(strong(13.0)).color(look.text));
    let used = count(work.count_of(inner.id), "instance changes with it", "instances change with it");
    let used = left.painter().layout_no_wrap(used, font(12.5), look.soft);
    if left.available_width() > used.size().x + 16.0 {
        left.add_space(6.0);
        let (rect, _) = left.allocate_exact_size(used.size(), Sense::hover());
        left.painter().galley(rect.min, used, look.soft);
    }
}

/// Below everything: where the chosen thing is, and what the mouse can do right now.
pub fn foot(ui: &mut Ui, work: &mut Work, host: &mut Host, hint: Option<&str>) {
    let look = Look::of(ui);
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, look.bar);
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, look.hair());
    let mut right = part(ui, rect.with_max_x(rect.right() - 10.0), "facts", Layout::right_to_left(Align::Center));
    right.spacing_mut().item_spacing.x = 12.0;
    let problems = work.problems().len();
    let quiet = |ui: &mut Ui, text: String| {
        ui.label(egui::RichText::new(text).font(font(12.0)).color(look.faint));
    };
    if problems > 0 {
        let words = count(problems, "problem", "problems");
        let response = button(&mut right, Some(Icon::Warning), &words, Weight::Quiet);
        places::note("Problems", response.rect);
        if response.clicked() {
            work.drawer.tab = crate::panels::drawer::Tab::Problems;
            host.prefs.drawer.open = true;
        }
    }
    quiet(&mut right, count(work.lists.objects, "object", "objects"));
    let chosen = work.doc.choice().objects.len();
    if chosen > 1 {
        quiet(&mut right, format!("{chosen} chosen"));
    }
    if let Some(hint) = hint {
        right.add_space(8.0);
        quiet(&mut right, hint.to_owned());
    }
    let end = right.min_rect().left() - 12.0;

    // The way down to the chosen thing. A click takes something on the way.
    let mut way: Vec<(Target, String)> = Vec::new();
    if let Some(last) = work.doc.choice().last() {
        let mut next = Some(last.source());
        while let Some(id) = next {
            let Some(node) = work.doc.node(id) else { break };
            let target =
                if last.part.is_some() { Target { object: last.object, part: Some(id) } } else { Target::object(id) };
            way.push((target, node.name.clone()));
            next = node.parent;
        }
        if last.part.is_some() {
            way.push((Target::object(last.object), work.doc.name(last.object).to_owned()));
        }
    }
    way.reverse();
    let mut left = part(
        ui,
        Rect::from_min_max(pos2(rect.left() + 6.0, rect.top()), pos2(end.max(rect.left() + 7.0), rect.bottom())),
        "way",
        Layout::left_to_right(Align::Center),
    );
    left.spacing_mut().item_spacing.x = 1.0;
    let mut choose = None;
    let last = way.len().saturating_sub(1);
    let skip = way.len().saturating_sub(5);
    for (n, (target, name)) in way.iter().enumerate().skip(skip) {
        let ink = if n == last { look.text } else { look.soft };
        let words = left.painter().layout_no_wrap(name.clone(), font(12.0), ink);
        if left.available_width() < words.size().x + 24.0 {
            break;
        }
        let (place, response) = left.allocate_exact_size(vec2(words.size().x + 10.0, size::FOOT - 3.0), Sense::click());
        if response.hovered() {
            left.painter().rect_filled(place, 2.0, look.hover);
        }
        left.painter().galley(pos2(place.left() + 5.0, place.center().y - words.size().y / 2.0), words, ink);
        if response.clicked() {
            choose = Some(*target);
        }
        if n != last {
            let (place, _) = left.allocate_exact_size(vec2(8.0, size::FOOT - 3.0), Sense::hover());
            Icon::Right.paint_sized(left.painter(), place, 10.0, look.faint);
        }
    }
    if let Some(target) = choose {
        work.choose(vec![target]);
    }
}
