//! What the project has to build with: simple forms, templates, models, materials and images.

use crate::actions::New;
use crate::commands::Command as C;
use crate::look::widgets::{Item, ROUND, clipped, context_menu, divide, icon_button, item, section, tip};
use crate::look::{Icon, Look, fields, font, places, size, strong};
use crate::panels::menus::{self, SHAPES};
use crate::work::{Dragged, Host, Work};
use authoring::{Edit, Id, Parts, Visual};
use egui::{Id as Name, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Default)]
pub struct State {
    pub query: String,
    /// For which choice the list was looked at.
    chosen: u64,
    /// Something that was chosen somewhere else and has to come into sight.
    aim: Option<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Template,
    Model,
    Material,
    Image,
}

impl Kind {
    fn icon(self) -> Icon {
        match self {
            Kind::Template => Icon::Template,
            Kind::Model => Icon::Model,
            Kind::Material => Icon::Material,
            Kind::Image => Icon::Image,
        }
    }
    fn dragged(self, id: Id) -> Dragged {
        match self {
            Kind::Template => Dragged::New(New::Template(id)),
            Kind::Model => Dragged::New(New::Model(id)),
            Kind::Material => Dragged::Material(id),
            Kind::Image => Dragged::Image(id),
        }
    }
}

pub fn show(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let mut state = std::mem::take(&mut work.library);
    let place = ui.available_rect_before_wrap();
    let (rect, _) = ui.allocate_exact_size(vec2(place.width(), size::HEAD + 4.0), Sense::hover());
    let inside = rect.shrink2(vec2(6.0, 4.0));
    let right = Rect::from_min_max(pos2(inside.right() - 24.0, inside.top()), inside.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(right).id_salt("import"));
    if icon_button(&mut child, Icon::Import, "Import files", &C::Import.keys()).clicked() {
        host.command(C::Import);
    }
    let field = Rect::from_min_max(inside.min, pos2(right.left() - 4.0, inside.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field).id_salt("find"));
    let what = "Find in the library";
    crate::look::places::note(what, field);
    fields::search(&mut child, Name::unique("library search"), &mut state.query, what);

    if std::mem::replace(&mut state.chosen, work.doc.chosen()) != work.doc.chosen() {
        state.aim = work.doc.choice().item;
    }
    let query = state.query.trim().to_lowercase();
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ScrollArea::vertical().id_salt("library").auto_shrink(false).show(ui, |ui| {
        if query.is_empty() && section(ui, "Basics", |_| {}) {
            basics(ui, host);
        }
        let all = [
            ("Templates", Kind::Template, work.lists.templates.clone()),
            ("Models", Kind::Model, work.lists.models.clone()),
            ("Materials", Kind::Material, work.lists.materials.clone()),
            ("Images", Kind::Image, work.lists.images.clone()),
        ];
        let mut found = false;
        for (name, kind, mut things) in all {
            if !query.is_empty() {
                things.retain(|(_, name)| name.to_lowercase().contains(&query));
                if things.is_empty() {
                    continue;
                }
            }
            found = true;
            let open = section(ui, name, |ui| {
                if kind == Kind::Material && icon_button(ui, Icon::Plus, "New material", "").clicked() {
                    host.command(C::NewMaterial);
                }
                if things.len() > 9 {
                    let look = Look::of(ui);
                    ui.label(egui::RichText::new(things.len().to_string()).font(font(11.5)).color(look.faint));
                }
            });
            if open {
                if things.is_empty() {
                    hint(ui, kind);
                } else {
                    tiles(ui, work, host, kind, &things, &mut state.aim);
                }
            }
        }
        if !found {
            crate::look::widgets::empty(
                ui,
                Icon::Search,
                "Nothing has this name",
                "Look for a template, model, material or image",
            );
        }
        ui.add_space(10.0);
    });
    work.library = state;
}

/// Says how things get here, where there are none.
fn hint(ui: &mut Ui, kind: Kind) {
    let look = Look::of(ui);
    let text = match kind {
        Kind::Template => "Choose an object and press Ctrl T to use it many times.",
        Kind::Model => "Drop a glTF or GLB file into the window.",
        Kind::Material => "A material gives many things the same colour and shine.",
        Kind::Image => "Drop a PNG or JPEG file into the window.",
    };
    egui::Frame::NONE.inner_margin(egui::Margin { left: 21, right: 10, top: 0, bottom: 8 }).show(ui, |ui| {
        ui.label(egui::RichText::new(text).font(font(12.0)).color(look.faint));
    });
}

/// Forms and lights that every project has. One click adds one, and dragging puts it somewhere.
fn basics(ui: &mut Ui, host: &mut Host) {
    let look = Look::of(ui);
    let all: Vec<New> = SHAPES.map(New::Shape).into_iter().chain([New::Lamp, New::Camera, New::Empty]).collect();
    let across = ((ui.available_width() - 12.0) / 42.0).floor().max(1.0);
    let side = ((ui.available_width() - 12.0) / across).floor();
    let rows = (all.len() as f32 / across).ceil();
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows * 34.0 + 6.0), Sense::hover());
    for (n, new) in all.into_iter().enumerate() {
        let (x, y) = (n as f32 % across, (n as f32 / across).floor());
        let rect = Rect::from_min_size(area.min + vec2(6.0 + x * side, y * 34.0), vec2(side, 34.0)).shrink(1.0);
        let spec = C::Add(new).spec();
        let response = ui.interact(rect, Name::unique("basic").with(spec.name), Sense::click_and_drag());
        if response.hovered() {
            ui.painter().rect_filled(
                rect,
                ROUND,
                if response.is_pointer_button_down_on() { look.press } else { look.hover },
            );
        }
        let ink = if response.hovered() { look.text } else { look.soft };
        menus::icon_of_new(new).paint_sized(ui.painter(), rect, 21.0, ink);
        places::note(spec.name, rect);
        let response = tip(response, spec.name, "", "Click to add it, or drag it into the world");
        if response.clicked() {
            host.command(C::Add(new));
        }
        response.dnd_set_drag_payload(Dragged::New(new));
    }
}

fn tiles(ui: &mut Ui, work: &mut Work, host: &mut Host, kind: Kind, things: &[(Id, String)], aim: &mut Option<Id>) {
    let gap = 5.0;
    let room = ui.available_width() - 16.0;
    let across = ((room + gap) / (58.0 + gap)).floor().max(1.0) as usize;
    let side = ((room + gap) / across as f32 - gap).floor();
    let high = side + 19.0;
    let rows = things.len().div_ceil(across);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * high + 4.0), Sense::hover());
    if let Some(n) = aim.and_then(|id| things.iter().position(|(own, _)| *own == id)) {
        *aim = None;
        let top = area.top() + (n / across) as f32 * high;
        ui.scroll_to_rect(Rect::from_min_size(pos2(area.left(), top), vec2(10.0, high + 4.0)), None);
    }
    let seen = ui.clip_rect();
    let first = ((seen.top() - area.top()) / high).floor().max(0.0) as usize;
    let last = (((seen.bottom() - area.top()) / high).ceil().max(0.0) as usize).min(rows);
    for row in first..last {
        for (n, (id, name)) in things.iter().enumerate().skip(row * across).take(across) {
            let x = area.left() + 8.0 + (n % across) as f32 * (side + gap);
            let rect = Rect::from_min_size(pos2(x, area.top() + row as f32 * high), vec2(side, high - 3.0));
            tile(ui, work, host, kind, (*id, name), rect);
        }
    }
}

fn tile(ui: &mut Ui, work: &mut Work, host: &mut Host, kind: Kind, (id, name): (Id, &str), rect: Rect) {
    let look = Look::of(ui);
    let response = ui.interact(rect, Name::unique("tile").with(id), Sense::click_and_drag());
    places::note(name, rect);
    let chosen = work.doc.choice().item == Some(id);
    let square = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
    ui.painter().rect_filled(square, ROUND, look.field);
    match host.pictures.small(id) {
        Some(picture) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(picture, square, uv, egui::Color32::WHITE);
        }
        None => kind.icon().paint_sized(ui.painter(), square, 20.0, look.faint),
    }
    if chosen {
        ui.painter().rect_stroke(square, ROUND, Stroke::new(2.0, look.rubric), StrokeKind::Inside);
    } else if response.hovered() {
        ui.painter().rect_stroke(square, ROUND, Stroke::new(1.0, look.soft), StrokeKind::Inside);
    }
    let ink = if chosen || response.hovered() { look.text } else { look.soft };
    let words = clipped(ui, name, if chosen { strong(11.5) } else { font(11.5) }, ink, rect.width());
    let cut = words.elided;
    ui.painter().galley(pos2(rect.left() + 1.0, square.bottom() + 1.0), words, ink);
    if response.clicked() {
        work.choose_item(id);
    }
    if response.double_clicked() {
        act(work, host, kind, id);
    }
    if response.secondary_clicked() {
        work.choose_item(id);
    }
    context_menu(&response, 220.0, |ui| menu(ui, work, host, kind, id));
    response.dnd_set_drag_payload(kind.dragged(id));
    if cut {
        explain(response, name);
    }
}

fn explain(response: Response, name: &str) {
    tip(response, name, "", "");
}

/// What a double click means: use it.
fn act(work: &mut Work, host: &mut Host, kind: Kind, id: Id) {
    match kind {
        Kind::Template => work.add(host, New::Template(id)),
        Kind::Model => work.add(host, New::Model(id)),
        Kind::Material => paint_chosen(work, host, id),
        Kind::Image => material_of(work, host, id),
    }
}

/// Gives a material to everything that is chosen.
fn paint_chosen(work: &mut Work, host: &mut Host, material: Id) {
    let doc = &work.doc;
    let edits: Vec<Edit> = doc
        .choice()
        .objects
        .iter()
        .filter_map(|target| {
            let old = crate::actions::resolved(doc, *target)?.parts.visual?;
            let visual = Some(Visual { material: Some(material), ..old });
            crate::actions::set_parts(doc, *target, Parts { visual, ..Parts::default() })
        })
        .collect();
    if edits.is_empty() {
        host.tell("Choose an object first, or drag the material onto one");
        return;
    }
    let label = format!("Paint with {}", doc.name(material));
    work.apply(host, Some((label, edits)));
}

fn material_of(work: &mut Work, host: &mut Host, image: Id) {
    let id = work.doc.project().next;
    let paint = authoring::Paint { texture: Some(image), ..Default::default() };
    let name = work.doc.name(image).to_owned();
    let edit = Edit::Material { id: Some(id), name: name.clone(), paint };
    if work.apply(host, Some((format!("Make a material of {name}"), vec![edit]))).is_some() {
        work.choose_item(id);
    }
}

fn menu(ui: &mut Ui, work: &mut Work, host: &mut Host, kind: Kind, id: Id) {
    let own = match kind {
        Kind::Template | Kind::Model => "Add to the scene",
        Kind::Material => "Paint what is chosen",
        Kind::Image => "Make a material of it",
    };
    if item(ui, Item { icon: Some(kind.icon()), text: own, ..Item::default() }) {
        act(work, host, kind, id);
    }
    if kind == Kind::Template {
        menus::entry(ui, work, host, C::EditTemplate);
    }
    if matches!(kind, Kind::Model | Kind::Image)
        && item(ui, Item { icon: Some(Icon::Again), text: "Import again", ..Item::default() })
    {
        host.reimport.push(id);
    }
    divide(ui);
    menus::entry(ui, work, host, C::Rename);
    menus::entry(ui, work, host, C::Delete);
}
