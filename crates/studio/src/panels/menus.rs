//! Lists of commands. Every entry takes its name, sign and keys from [`commands`](crate::commands).

use crate::actions::New;
use crate::commands::Command as C;
use crate::commands::Command;
use crate::gizmo::Tool;
use crate::look::widgets::{Item, caption, divide, item, menu, tip};
use crate::look::{Icon, Look, font, size};
use crate::play::Kind;
use crate::prefs::{ANGLES, Prefs, STEPS};
use crate::stage::{Target, shape_icon};
use crate::work::{Act, Host, Tone, Work};
use authoring::{Id, Shape};
use egui::{Popup, Sense, Ui, pos2, vec2};
use glam::Vec3;

pub const SHAPES: [Shape; 7] =
    [Shape::Block, Shape::Wedge, Shape::Ball, Shape::Cylinder, Shape::Capsule, Shape::Cone, Shape::Plane];

pub fn icon_of_new(new: New) -> Icon {
    match new {
        New::Shape(shape) => shape_icon(shape),
        New::Model(_) => Icon::Model,
        New::Template(_) => Icon::Instance,
        New::Lamp => Icon::Lamp,
        New::Camera => Icon::Camera,
        New::Empty => Icon::Group,
    }
}

/// Does a command mean anything at the moment?
pub fn possible(command: Command, work: &Work) -> bool {
    missing(command, work).is_none()
}

/// What a command waits for. Nothing if somebody can use it.
pub fn missing(command: Command, work: &Work) -> Option<&'static str> {
    let choice = work.doc.choice();
    let whole = choice.objects.iter().filter(|t| t.part.is_none()).count();
    let last = choice.last().and_then(|t| work.doc.node(t.object));
    let history = work.doc.editor().history();
    let (can, wish) = match command {
        C::Undo => (!history.undo.is_empty(), "Nothing was done yet"),
        C::Redo => (!history.redo.is_empty(), "Nothing was taken back"),
        C::Copy | C::Duplicate | C::Lock | C::Hide | C::Drop | C::Group => (whole > 0, "Choose an object first"),
        C::Ungroup => {
            let full = |t: &Target| t.part.is_none() && !work.doc.editor().children(t.object).is_empty();
            (choice.objects.iter().any(full), "Choose a group first")
        }
        C::MakeTemplate => (whole == 1 && choice.objects.len() == 1, "Choose one object first"),
        C::EditTemplate => {
            let prefab = choice.item.and_then(|id| work.doc.record(id)).is_some_and(|r| r.kind() == "prefab");
            (prefab || last.is_some_and(|n| n.prefab.is_some()), "Choose a template or an instance first")
        }
        C::Paste => (work.copied.iter().any(|id| work.doc.node(*id).is_some()), "Nothing was copied"),
        C::Delete | C::ChooseNothing => (!choice.is_empty(), "Nothing is chosen"),
        C::Rename => (choice.item.is_some() || choice.objects.len() == 1, "Choose one thing first"),
        C::ChooseParent => {
            let part = choice.last().is_some_and(|t| t.part.is_some());
            (part || last.is_some_and(|n| n.parent.is_some()), "Choose something in a group first")
        }
        C::ChooseChild => {
            let full = |t: &Target| !work.doc.editor().children(t.source()).is_empty();
            (choice.last().is_some_and(|t| full(&t)), "Choose a group first")
        }
        C::ShowAll => (!work.doc.desk.hidden.is_empty(), "Nothing is hidden"),
        C::Leave => (work.inner.is_some(), "No template is open"),
        C::Stop | C::Restart => (work.plays.is_some(), "No game is running"),
        C::Pause | C::Step => (work.plays == Some(Kind::Here), "No game is running here"),
        C::Add(_) | C::ChooseAll | C::Play | C::PlayWindow | C::PlayTogether => {
            (work.seen().is_some(), "There is no scene")
        }
        _ => (true, ""),
    };
    (!can).then_some(wish)
}

/// Is something on that the command turns on and off?
fn is_on(command: Command, work: &Work, prefs: &Prefs) -> bool {
    match command {
        C::Take(tool) => work.view.tool == tool,
        C::Space => prefs.own_axes,
        C::Snap => prefs.snap,
        C::Grid => prefs.grid,
        C::Signs => prefs.signs,
        C::Solids => prefs.solids,
        C::LeftSide => prefs.left.open,
        C::RightSide => prefs.right.open,
        C::Drawer => prefs.drawer.open,
        _ => false,
    }
}

pub fn entry(ui: &mut Ui, work: &Work, host: &mut Host, command: Command) {
    let mut words = command.spec().name.to_owned();
    // Whoever goes back wants to know where to.
    let history = work.doc.editor().history();
    let step = match command {
        C::Undo => history.undo.last(),
        C::Redo => history.redo.last(),
        _ => None,
    };
    if let Some(change) = step.and_then(|past| past.at_hand()) {
        words = format!("{words}: {}", change.label);
    }
    let keys = command.keys();
    let entry = Item {
        icon: command.spec().icon,
        text: &words,
        keys: &keys,
        wants: missing(command, work).unwrap_or_default(),
        checked: is_on(command, work, &host.prefs),
    };
    if item(ui, entry) {
        host.command(command);
    }
}

fn entries(ui: &mut Ui, work: &Work, host: &mut Host, groups: &[&[Command]]) {
    for (n, group) in groups.iter().enumerate() {
        if n > 0 {
            divide(ui);
        }
        for &command in *group {
            entry(ui, work, host, command);
        }
    }
}

/// `File`, `Edit` and so on. When one of them is open, the pointer opens the others without a click.
pub fn main(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let names = ["File", "Edit", "View", "Add", "Help"];
    let look = Look::of(ui);
    let mut responses = Vec::new();
    for name in names {
        let words = ui.painter().layout_no_wrap(name.to_owned(), font(13.0), look.text);
        let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + 16.0, 24.0), Sense::click());
        crate::look::places::note(name, rect);
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
        if open || response.hovered() {
            ui.painter().rect_filled(rect, 2.0, if open { look.press } else { look.hover });
        }
        let ink = if open || response.hovered() { look.text } else { look.soft };
        ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - words.size().y / 2.0), words, ink);
        responses.push((response, open));
    }
    if responses.iter().any(|(_, open)| *open)
        && let Some((response, _)) = responses.iter().find(|(r, open)| r.hovered() && !open)
    {
        Popup::open_id(ui.ctx(), Popup::default_response_id(response));
    }
    menu(&responses[0].0, 268.0, |ui| {
        entries(
            ui,
            work,
            host,
            &[
                &[C::NewProject, C::OpenProject],
                &[C::Import],
                &[C::Save, C::Export, C::ShowFolder],
                &[C::Settings, C::CloseProject],
            ],
        );
    });
    menu(&responses[1].0, 268.0, |ui| {
        entries(
            ui,
            work,
            host,
            &[
                &[C::Undo, C::Redo],
                &[C::Copy, C::Paste, C::Duplicate, C::Delete, C::Rename],
                &[C::Group, C::Ungroup, C::MakeTemplate],
                &[C::Drop, C::Hide, C::ShowAll, C::Lock],
                &[C::ChooseAll, C::ChooseNothing, C::ChooseParent, C::ChooseChild],
            ],
        );
    });
    menu(&responses[2].0, 268.0, |ui| {
        entries(
            ui,
            work,
            host,
            &[
                &[C::LeftSide, C::RightSide, C::Drawer],
                &[C::Grid, C::Signs, C::Solids],
                &[C::Frame, C::FrameAll],
                &[C::Larger, C::Smaller, C::Theme],
            ],
        );
    });
    menu(&responses[3].0, 232.0, |ui| {
        let shapes = SHAPES.map(|shape| C::Add(New::Shape(shape)));
        entries(
            ui,
            work,
            host,
            &[
                &shapes,
                &[C::Add(New::Lamp), C::Add(New::Camera), C::Add(New::Empty)],
                &[C::NewMaterial, C::NewScene, C::Import],
            ],
        );
    });
    menu(&responses[4].0, 232.0, |ui| entries(ui, work, host, &[&[C::Search, C::Keys], &[C::About]]));
}

/// What can be done with the chosen objects.
pub fn object(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let choice = work.doc.choice();
    let Some(last) = choice.last() else {
        entries(ui, work, host, &[&[C::Paste, C::ChooseAll], &[C::FrameAll, C::ShowAll], &[C::Import]]);
        return;
    };
    caption(ui, &crate::actions::words(&work.doc, &choice.objects));
    let template = work.doc.node(last.object).is_some_and(|n| n.prefab.is_some());
    let own = if template { C::EditTemplate } else { C::MakeTemplate };
    entries(
        ui,
        work,
        host,
        &[
            &[C::Frame, C::Rename],
            &[C::Copy, C::Paste, C::Duplicate, C::Delete],
            &[C::Group, C::Ungroup, own],
            &[C::Drop, C::Hide, C::Lock],
            &[C::ChooseParent],
        ],
    );
}

/// How far things go with each step.
pub fn steps(ui: &mut Ui, host: &mut Host) {
    caption(ui, "Move in steps of");
    for step in STEPS {
        let text = if step < 1.0 { format!("{} cm", (step * 100.0).round()) } else { format!("{step} m") };
        if item(ui, Item { text: &text, checked: host.prefs.step == step, ..Item::default() }) {
            (host.prefs.step, host.prefs.snap) = (step, true);
        }
    }
    caption(ui, "Turn in steps of");
    for angle in ANGLES {
        let text = format!("{angle}\u{b0}");
        if item(ui, Item { text: &text, checked: host.prefs.angle == angle, ..Item::default() }) {
            (host.prefs.angle, host.prefs.snap) = (angle, true);
        }
    }
}

/// Where to look from.
pub fn looking(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    entries(ui, work, host, &[&[C::Frame, C::FrameAll]]);
    divide(ui);
    let ways = [
        ("From above", Vec3::NEG_Y),
        ("From the front", Vec3::NEG_Z),
        ("From the back", Vec3::Z),
        ("From the left", Vec3::X),
        ("From the right", Vec3::NEG_X),
    ];
    for (name, way) in ways {
        if item(ui, Item { text: name, ..Item::default() }) {
            work.view.look_along(way, host.now);
        }
    }
    let cameras: Vec<(Id, level_format::Camera)> =
        work.stage().cameras().iter().take(12).map(|(t, c)| (t.source(), *c)).collect();
    if !cameras.is_empty() {
        caption(ui, "Through a camera");
        for (id, camera) in cameras {
            if item(ui, Item { icon: Some(Icon::Camera), text: work.doc.name(id), ..Item::default() }) {
                let eye = crate::camera::Eye::towards(camera.eye.into(), camera.target.into(), camera.fov);
                work.view.fly_to(eye, host.now);
            }
        }
    }
    caption(ui, "Flying speed");
    ui.horizontal(|ui| {
        ui.add_space(26.0);
        let how = crate::look::fields::Number {
            speed: 0.1,
            digits: 1,
            unit: "m/s",
            range: (0.2, 400.0),
            ..Default::default()
        };
        let touch = crate::look::fields::number(ui, egui::Id::unique("speed"), 110.0, Some(host.prefs.speed), how);
        if let crate::look::fields::Touch::Trying(entry) | crate::look::fields::Touch::Done(entry) = touch {
            host.prefs.speed = entry.on(host.prefs.speed).clamp(0.2, 400.0);
        }
    });
    ui.add_space(4.0);
}

pub fn showing(ui: &mut Ui, work: &Work, host: &mut Host) {
    entries(ui, work, host, &[&[C::Grid, C::Signs, C::Solids], &[C::ShowAll]]);
}

pub fn playing(ui: &mut Ui, work: &Work, host: &mut Host) {
    entries(ui, work, host, &[&[C::Play, C::PlayWindow, C::PlayTogether]]);
}

pub fn tools() -> [(Tool, Icon); 4] {
    [(Tool::Select, Icon::Select), (Tool::Move, Icon::Move), (Tool::Turn, Icon::Rotate), (Tool::Size, Icon::Resize)]
}

/// Notices lie on the world for a moment. Returns what somebody has taken of their offers.
pub fn notices(ui: &mut Ui, host: &mut Host, place: egui::Rect) -> Vec<Act> {
    let look = Look::of(ui);
    let now = host.now;
    let hovered = ui.rect_contains_pointer(place.with_min_y(place.bottom() - 60.0).with_max_x(place.left() + 420.0));
    if !hovered {
        host.notices.retain(|n| n.until > now);
    }
    let mut bottom = place.bottom() - 12.0;
    let mut close = None;
    let mut acts = Vec::new();
    for (n, notice) in host.notices.iter().enumerate().rev() {
        let left = place.left() + 12.0;
        let width = 380f32.min(place.width() - 24.0);
        let ink = if notice.tone == Tone::Bad { look.bad } else { look.text };
        let words = ui.painter().layout(notice.text.clone(), font(13.0), look.text, width - 62.0);
        let more = ui.painter().layout(notice.more.clone(), font(12.0), look.soft, width - 62.0);
        let below = if notice.more.is_empty() { 0.0 } else { more.size().y + 2.0 };
        let buttons = if notice.acts.is_empty() { 0.0 } else { 26.0 };
        let height = words.size().y + below + buttons + 16.0;
        let rect = egui::Rect::from_min_max(pos2(left, bottom - height), pos2(left + width, bottom));
        ui.painter().add(ui.style().visuals.popup_shadow.as_shape(rect, 3.0));
        ui.painter().rect_filled(rect, 3.0, look.sheet);
        let line = if notice.tone == Tone::Bad { look.bad } else { look.edge };
        ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
        let icon = if notice.tone == Tone::Bad { Icon::Problem } else { Icon::Info };
        let sign = egui::Rect::from_min_size(rect.min + vec2(9.0, 8.0), vec2(size::ICON, 17.0));
        icon.paint(ui.painter(), sign, if notice.tone == Tone::Bad { ink } else { look.soft });
        let at = rect.min + vec2(34.0, 8.0);
        let high = words.size().y;
        ui.painter().galley(at, words, look.text);
        ui.painter().galley(at + vec2(0.0, high + 2.0), more, look.soft);
        let cross = egui::Rect::from_min_size(pos2(rect.right() - 25.0, rect.top() + 6.0), vec2(20.0, 20.0));
        let click = ui.interact(cross, egui::Id::unique("notice").with(("close", n)), Sense::click());
        Icon::Close.paint_sized(ui.painter(), cross, 11.0, if click.hovered() { look.text } else { look.faint });
        if click.clicked() {
            close = Some(n);
        }
        if !notice.acts.is_empty() {
            let row = egui::Rect::from_min_max(pos2(at.x - 7.0, rect.bottom() - 30.0), rect.max - vec2(8.0, 5.0));
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(layout).id_salt(("notice", n)));
            for (name, act) in &notice.acts {
                let quiet = crate::look::widgets::Weight::Quiet;
                let response = crate::look::widgets::button(&mut child, None, name, quiet);
                crate::look::places::note(name, response.rect);
                if response.clicked() {
                    acts.push(*act);
                    close = Some(n);
                }
            }
        }
        bottom = rect.top() - 6.0;
    }
    if let Some(n) = close {
        host.notices.remove(n);
    }
    if let Some(next) = host.notices.iter().map(|n| n.until - now).reduce(f64::min) {
        ui.ctx().request_repaint_after_secs(next.max(0.1) as f32);
    }
    acts
}

/// A sign for a command, with its name and keys as an explanation.
pub fn sign(ui: &mut Ui, work: &Work, host: &mut Host, command: Command) {
    let spec = command.spec();
    let Some(icon) = spec.icon else { return };
    let on = is_on(command, work, &host.prefs);
    let response =
        ui.add_enabled_ui(possible(command, work), |ui| crate::look::widgets::icon_toggle(ui, icon, on, "", ""));
    let response = tip(response.inner, spec.name, &command.keys(), spec.more);
    crate::look::places::note(spec.name, response.rect);
    if response.clicked() {
        host.command(command);
    }
}
