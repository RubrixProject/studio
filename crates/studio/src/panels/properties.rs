//! What is known about the chosen thing, and how to change it. If nothing is chosen, it is about the scene.
//!
//! Fields show what is there. While somebody drags a number or a colour, the world shows what it would be, and one
//! step of the history remains when they let go.

use crate::actions::{self, is_image, override_or_nothing};
use crate::camera::Eye;
use crate::commands::Command as C;
use crate::document::Document;
use crate::look::fields::{self, Entry, Number, Touch};
use crate::look::widgets::{Item, Weight, button, empty, icon_button, item, menu, section, tip, wide_button, write};
use crate::look::{Icon, Look, font, places, size, strong};
use crate::panels::{count, icon_of, menus::SHAPES};
use crate::stage::{Target, shape_icon};
use crate::work::{Host, Work};
use authoring::{
    Body, Camera, Edit, Environment, Id, Lamp, Move, Node, Override, Paint, Part, Parts, Point, Property, Record,
    Shape, Visual,
};
use egui::{Color32, Id as Name, Margin, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use glam::Vec3;

/// So many of the chosen things are looked at. The others get the same changes.
const MOST: usize = 2000;
const LABEL: f32 = 66.0;

#[derive(Default)]
pub struct State {
    key: (u64, u64),
    nodes: Vec<(Target, Node)>,
    /// How many objects use the chosen material or model.
    used: Vec<Target>,
}

pub fn show(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let mut state = std::mem::take(&mut work.properties);
    let key = (work.doc.version(), work.doc.chosen());
    if state.key != key {
        state.key = key;
        state.nodes.clear();
        let doc = &work.doc;
        let targets = doc.choice().objects.iter().take(MOST);
        state.nodes.extend(targets.filter_map(|t| Some((*t, actions::resolved(doc, *t)?))));
        if !doc.is_trying() {
            state.used = doc.choice().item.map_or_else(Vec::new, |id| users(doc, id));
        }
    }
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ScrollArea::vertical().id_salt("properties").auto_shrink(false).show(ui, |ui| {
        if let Some(item) = work.doc.choice().item {
            state.item(ui, work, host, item);
        } else if !state.nodes.is_empty() {
            state.objects(ui, work, host);
        } else if let Some(seen) = work.seen() {
            match work.doc.record(seen) {
                Some(Record::Scene { .. }) => scene(ui, work, host, seen),
                _ => template(ui, work, host, seen),
            }
        } else {
            empty(ui, Icon::Scene, "No scene", "Add one with the menu Add");
        }
        ui.add_space(16.0);
    });
    work.properties = state;
}

/// Objects that show a model or a material.
fn users(doc: &Document, item: Id) -> Vec<Target> {
    let uses = |v: &Option<Visual>| v.as_ref().is_some_and(|v| v.mesh == Some(item) || v.material == Some(item));
    let mut found = Vec::new();
    for (id, record) in &doc.project().records {
        let Record::Object(node) = record else { continue };
        if uses(&node.parts.visual) || node.overrides.values().any(|o| uses(&o.visual)) || node.prefab == Some(item) {
            found.push(Target::object(*id));
        }
    }
    found
}

/// The value that all have, if they all have the same.
fn common<T: PartialEq>(all: impl IntoIterator<Item = T>) -> Option<T> {
    let mut all = all.into_iter();
    let first = all.next()?;
    all.all(|other| other == first).then_some(first)
}
fn each(points: impl Iterator<Item = Point> + Clone) -> [Option<f32>; 3] {
    std::array::from_fn(|n| common(points.clone().map(|p| p[n])))
}

/// The inside of a section.
fn body<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .inner_margin(Margin { left: size::EDGE as i8, right: size::EDGE as i8, top: 1, bottom: 9 })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
            content(ui)
        })
        .inner
}

/// A label and what belongs to it. Returns whether somebody wants the value of the template back.
fn row<R>(ui: &mut Ui, label: &str, mark: bool, field: impl FnOnce(&mut Ui, f32) -> R) -> (bool, R) {
    let shown = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let back = fields::label(ui, LABEL, label, mark);
        let room = ui.available_width();
        (back, field(ui, room))
    });
    let rect = shown.response.rect;
    places::note(label, rect.with_min_x(rect.left() + LABEL));
    shown.inner
}

const METRES: Number<'static> =
    Number { speed: 0.02, digits: 3, unit: "", range: (-1e6, 1e6), label: None, bar: false };
const DEGREES: Number<'static> = Number { speed: 0.5, digits: 2, ..METRES };
const FACTOR: Number<'static> = Number { speed: 0.01, digits: 3, ..METRES };
const PART: Number<'static> = Number { speed: 0.005, digits: 2, range: (0.0, 1.0), bar: true, ..METRES };

fn name_of(part: &str) -> Name {
    Name::unique("property").with(part)
}

/// The colour that light has, and how strong it is.
fn light_of(light: Point) -> ([u8; 3], f32) {
    let most = light.iter().copied().fold(0.0, f32::max);
    if most <= 0.0 {
        return ([255; 3], 0.0);
    }
    (light.map(|v| encode(v / most)), most)
}
fn encode(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round() as u8
}
fn decode(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn light_from(colour: [u8; 3], strength: f32) -> Point {
    colour.map(|c| {
        let v = f64::from(decode(c)) * f64::from(strength);
        ((v * 1e5).round() / 1e5) as f32
    })
}

/// A colour and beside it how bright it is. Light has no upper end, unlike paint.
fn light(ui: &mut Ui, id: Name, room: f32, value: Option<Point>, used: Vec<[u8; 3]>) -> Touch<Point> {
    let known = value.map(light_of);
    ui.spacing_mut().item_spacing.x = 3.0;
    let half = ((room - 3.0) * 0.6).floor();
    let colour = fields::colour(ui, id.with("colour"), half, known.map(|k| k.0), || used);
    let how = Number { speed: 0.02, digits: 2, range: (0.0, 1000.0), ..METRES };
    let strength = fields::number(ui, id.with("strength"), room - 3.0 - half, known.map(|k| k.1), how);
    let (shade, power) = known.unwrap_or(([255; 3], 1.0));
    colour
        .map(|c| light_from(c, if power > 0.0 { power } else { 1.0 }))
        .or(strength.map(|entry| light_from(shade, entry.on(power).max(0.0))))
}

impl State {
    fn targets<'a>(&self, doc: &'a Document) -> &'a [Target] {
        &doc.choice().objects
    }

    /// Changes one part of everything that is chosen.
    fn change(
        &self,
        work: &mut Work,
        host: &mut Host,
        touch: Touch<()>,
        label: &str,
        with: impl Fn(&Document, Target, &Node) -> Option<Edit>,
    ) {
        let targets = self.targets(&work.doc).to_vec();
        work.touch(host, touch, label, |doc, ()| {
            targets.iter().filter_map(|t| with(doc, *t, &actions::resolved(doc, *t)?)).collect()
        });
    }

    fn visual(&self, work: &mut Work, host: &mut Host, touch: Touch<()>, label: &str, with: impl Fn(&mut Visual)) {
        self.change(work, host, touch, label, |doc, target, node| {
            let mut visual = node.parts.visual.clone()?;
            with(&mut visual);
            actions::set_parts(doc, target, Parts { visual: Some(visual), ..Parts::default() })
        });
    }
    fn solid(&self, work: &mut Work, host: &mut Host, touch: Touch<()>, label: &str, with: impl Fn(&mut Body)) {
        self.change(work, host, touch, label, |doc, target, node| {
            let mut body = node.parts.body?;
            with(&mut body);
            actions::set_parts(doc, target, Parts { body: Some(body), ..Parts::default() })
        });
    }
    fn lamp(&self, work: &mut Work, host: &mut Host, touch: Touch<()>, label: &str, with: impl Fn(&mut Lamp)) {
        self.change(work, host, touch, label, |doc, target, node| {
            let mut lamp = node.parts.lamp?;
            with(&mut lamp);
            actions::set_parts(doc, target, Parts { lamp: Some(lamp), ..Parts::default() })
        });
    }
    fn camera(&self, work: &mut Work, host: &mut Host, touch: Touch<()>, label: &str, with: impl Fn(&mut Camera)) {
        self.change(work, host, touch, label, |doc, target, node| {
            let mut camera = node.parts.camera.filter(|_| target.part.is_none())?;
            with(&mut camera);
            actions::set_parts(doc, target, Parts { camera: Some(camera), ..Parts::default() })
        });
    }

    /// What this instance shows differently from its template.
    fn difference(&self, doc: &Document) -> Option<Override> {
        let [(target, _)] = self.nodes[..] else { return None };
        doc.node(target.object)?.overrides.get(&target.part?).cloned()
    }
    /// Takes something of that back.
    fn undo_difference(&self, work: &mut Work, host: &mut Host, with: impl Fn(&mut Override)) {
        let (Some(mut values), Some((target, _))) = (self.difference(&work.doc), self.nodes.first()) else { return };
        let Some(part) = target.part else { return };
        with(&mut values);
        if values.transform.is_some_and(|t| t == Move::default()) {
            values.transform = None;
        }
        let edit = override_or_nothing(target.object, part, values);
        let label = format!("Reset {}", work.doc.name(part));
        work.apply(host, Some((label, vec![edit])));
    }

    fn objects(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        self.head(ui, work, host);
        let own = self.difference(&work.doc).unwrap_or_default();
        self.place(ui, work, host, &own);
        let all = |has: fn(&Parts) -> bool, state: &State| state.nodes.iter().all(|(_, n)| has(&n.parts));
        let part = self.nodes.iter().any(|(t, _)| t.part.is_some());
        if all(|p| p.visual.is_some(), self) {
            self.looks(ui, work, host, &own);
        }
        if all(|p| p.body.is_some(), self) {
            self.solids(ui, work, host, &own);
        }
        if all(|p| p.lamp.is_some(), self) {
            self.lights(ui, work, host, &own);
        }
        if all(|p| p.camera.is_some(), self) && !part {
            self.cameras(ui, work, host);
        }
        self.instance(ui, work, host);
        if !part {
            self.own_values(ui, work, host);
            self.more(ui, work, host);
        }
    }

    /// The name, and in a few words what it is.
    fn head(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let look = Look::of(ui);
        let total = work.doc.choice().objects.len();
        let [(target, node), ..] = &self.nodes[..] else { return };
        let kind = match (total, target.part, node.prefab) {
            (1, Some(_), _) => format!("Part of {}", work.doc.name(target.object)),
            (1, None, Some(prefab)) => format!("Instance of {}", work.doc.name(prefab)),
            (1, None, None) => String::new(),
            _ => "The fields change all of them at once".into(),
        };
        let icon = if total == 1 { icon_of(node) } else { Icon::Group };
        let (id, name) = (target.source(), node.name.clone());
        egui::Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
            ui.horizontal(|ui| {
                let (sign, _) = ui.allocate_exact_size(vec2(18.0, size::FIELD), Sense::hover());
                icon.paint_sized(ui.painter(), sign, 18.0, look.rubric);
                let room = ui.available_width();
                if total == 1 {
                    let touch = fields::text(ui, name_of("name"), room, Some(&name), "No name");
                    if let Touch::Done(new) = touch {
                        let edit = Edit::Rename { id, name: new.trim().to_owned() };
                        work.apply(host, Some((format!("Rename {name}"), vec![edit])));
                    }
                } else {
                    let (place, _) = ui.allocate_exact_size(vec2(room, size::FIELD), Sense::hover());
                    write(ui, place, &count(total, "object", "objects"), strong(13.0), look.text);
                }
            });
            if !kind.is_empty() {
                fields::remark(ui, &kind);
            }
        });
    }

    fn place(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, own: &Override) {
        if !section(ui, "Place", |_| {}) {
            return;
        }
        let transforms = || self.nodes.iter().map(|(_, n)| n.transform);
        let moved = own.transform.unwrap_or_default();
        let rows = [
            ("Position", each(transforms().map(|t| t.position)), moved.position.is_some(), METRES),
            ("Turn", each(transforms().map(|t| t.rotation)), moved.rotation.is_some(), DEGREES),
            ("Size", each(transforms().map(|t| t.scale)), moved.scale.is_some(), FACTOR),
        ];
        body(ui, |ui| {
            for (n, (label, values, mark, how)) in rows.into_iter().enumerate() {
                let (back, touch) = row(ui, label, mark, |ui, _| fields::point(ui, name_of(label), values, how));
                if back {
                    self.undo_difference(work, host, |o| {
                        if let Some(t) = &mut o.transform {
                            match n {
                                0 => t.position = None,
                                1 => t.rotation = None,
                                _ => t.scale = None,
                            }
                        }
                    });
                }
                let targets = self.targets(&work.doc).to_vec();
                let verb = ["Move", "Turn", "Resize"][n];
                let words = format!("{verb} {}", actions::words(&work.doc, &targets));
                work.touch(host, touch, &words, |doc, (axis, entry)| {
                    let one = |target: &Target| {
                        let old = actions::resolved(doc, *target)?.transform;
                        let mut value = [old.position, old.rotation, old.scale][n];
                        value[axis] = entry.on(value[axis]);
                        if n == 2 && value[axis] == 0.0 {
                            value[axis] = 0.001;
                        }
                        let mut values = Move::default();
                        *[&mut values.position, &mut values.rotation, &mut values.scale][n] = Some(value);
                        actions::transform(doc, *target, values)
                    };
                    targets.iter().filter_map(one).collect()
                });
            }
        });
    }

    fn looks(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, own: &Override) {
        let mut remove = false;
        let mark = own.visual.is_some();
        let single = self.nodes.iter().all(|(t, _)| t.part.is_none());
        let open = section(ui, "Look", |ui| {
            remove = single && icon_button(ui, Icon::Close, "Remove the look", "").clicked();
        });
        if remove {
            self.remove(work, host, Part::Visual, "look");
            return;
        }
        if !open {
            return;
        }
        let visuals = || self.nodes.iter().filter_map(|(_, n)| n.parts.visual.as_ref());
        let form = common(visuals().map(|v| v.mesh.ok_or(v.shape)));
        let material = common(visuals().map(|v| v.material));
        let colour = common(visuals().map(|v| v.colour.clone())).and_then(|c| fields::read_hex(&c));
        let own_colours = visuals().all(|v| v.mesh.is_some());
        body(ui, |ui| {
            let mut forms: Vec<(Option<Icon>, String)> =
                SHAPES.iter().map(|s| (Some(shape_icon(*s)), format!("{s:?}"))).collect();
            forms.extend(work.lists.models.iter().map(|(_, name)| (Some(Icon::Model), name.clone())));
            let now = form.and_then(|form| match form {
                Err(shape) => SHAPES.iter().position(|s| *s == shape),
                Ok(mesh) => work.lists.models.iter().position(|(id, _)| *id == mesh).map(|n| n + SHAPES.len()),
            });
            let (back, chosen) =
                row(ui, "Form", mark, |ui, room| fields::choice(ui, name_of("form"), room, now, &forms));
            if back {
                self.undo_difference(work, host, |o| o.visual = None);
            }
            if let Some(n) = chosen {
                let mesh = n.checked_sub(SHAPES.len()).and_then(|n| work.lists.models.get(n)).map(|(id, _)| *id);
                let shape = SHAPES.get(n).copied().unwrap_or_default();
                self.visual(work, host, Touch::Done(()), "Change the form", |v| (v.shape, v.mesh) = (shape, mesh));
            }
            let none = if own_colours { "Its own" } else { "None, only a colour" };
            let mut materials = vec![(None, none.to_owned())];
            materials.extend(work.lists.materials.iter().map(|(_, name)| (Some(Icon::Material), name.clone())));
            let now = material
                .map(|m| m.and_then(|m| work.lists.materials.iter().position(|(id, _)| *id == m)).map_or(0, |n| n + 1));
            let chosen = row(ui, "Material", false, |ui, room| {
                let edit = if material.flatten().is_some() { 26.0 } else { 0.0 };
                let chosen = fields::choice(ui, name_of("material"), room - edit, now, &materials);
                if edit > 0.0 {
                    ui.add_space(2.0);
                    if icon_button(ui, Icon::Pencil, "Edit this material", "").clicked()
                        && let Some(material) = material.flatten()
                    {
                        work.choose_item(material);
                    }
                }
                chosen
            });
            if let Some(n) = chosen.1 {
                let material = n.checked_sub(1).and_then(|n| work.lists.materials.get(n)).map(|(id, _)| *id);
                self.visual(work, host, Touch::Done(()), "Change the material", |v| v.material = material);
            }
            if material == Some(None) && !own_colours {
                let used = || colours(&work.doc);
                let touch =
                    row(ui, "Colour", false, |ui, room| fields::colour(ui, name_of("colour"), room, colour, used));
                let shade = match touch.1 {
                    Touch::Trying(c) | Touch::Done(c) => c,
                    _ => [0; 3],
                };
                let words = fields::hex(shade);
                self.visual(work, host, touch.1.map(|_| ()), "Change the colour", |v| v.colour.clone_from(&words));
            }
        });
    }

    fn solids(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, own: &Override) {
        let mut remove = false;
        let mark = own.body.is_some();
        let single = self.nodes.iter().all(|(t, _)| t.part.is_none());
        let open = section(ui, "Solid", |ui| {
            remove = single && icon_button(ui, Icon::Close, "Players walk through it", "").clicked();
        });
        if remove {
            self.remove(work, host, Part::Body, "solid form");
            return;
        }
        if !open {
            return;
        }
        let bodies = || self.nodes.iter().filter_map(|(_, n)| n.parts.body);
        let shape = common(bodies().map(|b| b.shape));
        let (sizes, offsets) = (each(bodies().map(|b| b.size)), each(bodies().map(|b| b.offset)));
        let (friction, bounce) = (common(bodies().map(|b| b.friction)), common(bodies().map(|b| b.bounce)));
        body(ui, |ui| {
            let forms: Vec<_> = SHAPES.iter().map(|s| (Some(shape_icon(*s)), format!("{s:?}"))).collect();
            let now = shape.and_then(|shape| SHAPES.iter().position(|s| *s == shape));
            let (back, chosen) =
                row(ui, "Form", mark, |ui, room| fields::choice(ui, name_of("solid form"), room, now, &forms));
            if back {
                self.undo_difference(work, host, |o| o.body = None);
            }
            if let Some(shape) = chosen.and_then(|n| SHAPES.get(n).copied()) {
                self.solid(work, host, Touch::Done(()), "Change the solid form", |b| b.shape = shape);
            }
            for (label, values, which) in [("Size", sizes, 0), ("Offset", offsets, 1)] {
                let how = Number { range: (if which == 0 { 0.001 } else { -1e4 }, 1e4), ..FACTOR };
                let touch =
                    row(ui, label, false, |ui, _| fields::point(ui, name_of("solid").with(label), values, how)).1;
                let (axis, entry) = value_of(&touch).unwrap_or((0, Entry::By(0.0)));
                self.solid(work, host, touch.map(|_| ()), "Fit the solid form", |b| {
                    let value = if which == 0 { &mut b.size[axis] } else { &mut b.offset[axis] };
                    *value = entry.on(*value);
                });
            }
            for (label, value, which) in [("Friction", friction, 0), ("Bounce", bounce, 1)] {
                let how = Number { range: (0.0, if which == 0 { 2.0 } else { 1.0 }), ..PART };
                let touch = row(ui, label, false, |ui, room| fields::number(ui, name_of(label), room, value, how)).1;
                let entry = value_of(&touch).unwrap_or(Entry::By(0.0));
                self.solid(work, host, touch.map(|_| ()), &format!("Change the {}", label.to_lowercase()), |b| {
                    let value = if which == 0 { &mut b.friction } else { &mut b.bounce };
                    *value = entry.on(*value);
                });
            }
        });
    }

    fn lights(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, own: &Override) {
        let mut remove = false;
        let mark = own.lamp.is_some();
        let single = self.nodes.iter().all(|(t, _)| t.part.is_none());
        let open = section(ui, "Light", |ui| {
            remove = single && icon_button(ui, Icon::Close, "Remove the light", "").clicked();
        });
        if remove {
            self.remove(work, host, Part::Lamp, "light");
            return;
        }
        if !open {
            return;
        }
        let lamps = || self.nodes.iter().filter_map(|(_, n)| n.parts.lamp);
        let (shine, reach) = (common(lamps().map(|l| l.light)), common(lamps().map(|l| l.reach)));
        body(ui, |ui| {
            let (back, touch) = row(ui, "Light", mark, |ui, room| light(ui, name_of("lamp"), room, shine, Vec::new()));
            if back {
                self.undo_difference(work, host, |o| o.lamp = None);
            }
            let value = value_of(&touch).unwrap_or_default();
            self.lamp(work, host, touch.map(|_| ()), "Change the light", |l| l.light = value);
            let how = Number { speed: 0.05, digits: 2, unit: "m", range: (0.1, 1000.0), ..METRES };
            let touch = row(ui, "Reach", false, |ui, room| fields::number(ui, name_of("reach"), room, reach, how)).1;
            let entry = value_of(&touch).unwrap_or(Entry::By(0.0));
            self.lamp(work, host, touch.map(|_| ()), "Change the reach", |l| l.reach = entry.on(l.reach));
        });
    }

    fn cameras(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let mut remove = false;
        let open = section(ui, "Camera", |ui| {
            remove = icon_button(ui, Icon::Close, "Remove the camera", "").clicked();
        });
        if remove {
            self.remove(work, host, Part::Camera, "camera");
            return;
        }
        if !open {
            return;
        }
        let cameras = || self.nodes.iter().filter_map(|(_, n)| n.parts.camera);
        let (target, fov) = (each(cameras().map(|c| c.target)), common(cameras().map(|c| c.fov)));
        body(ui, |ui| {
            let touch = row(ui, "Looks at", false, |ui, _| fields::point(ui, name_of("looks at"), target, METRES)).1;
            let (axis, entry) = value_of(&touch).unwrap_or((0, Entry::By(0.0)));
            self.camera(work, host, touch.map(|_| ()), "Aim the camera", |c| c.target[axis] = entry.on(c.target[axis]));
            let how = Number { speed: 0.2, digits: 1, unit: "\u{b0}", range: (5.0, 150.0), bar: true, ..METRES };
            let touch = row(ui, "Angle", false, |ui, room| fields::number(ui, name_of("fov"), room, fov, how)).1;
            let entry = value_of(&touch).unwrap_or(Entry::By(0.0));
            self.camera(work, host, touch.map(|_| ()), "Change the angle", |c| c.fov = entry.on(c.fov));
            let [(chosen, _)] = self.nodes[..] else { return };
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.add_space(LABEL);
                ui.spacing_mut().item_spacing.x = 4.0;
                let through = button(ui, None, "Look through", Weight::Plain);
                if tip(through, "Look through", "", "Goes to where the camera is").clicked()
                    && let Some(c) = work.stage().cameras().get(&chosen)
                {
                    work.view.fly_to(Eye::towards(c.eye.into(), c.target.into(), c.fov), host.now);
                }
                let take = button(ui, None, "Take my view", Weight::Plain);
                if tip(take, "Take my view", "", "The camera comes to where you are").clicked() {
                    self.take_view(work, host, chosen);
                }
            });
        });
    }

    fn take_view(&self, work: &mut Work, host: &mut Host, target: Target) {
        let eye = work.view.eye;
        let Some(node) = work.doc.node(target.object) else { return };
        let above = match node.parent.map(|id| authoring::world(work.doc.project(), id)) {
            Some(Ok(frame)) => frame,
            _ => authoring::Frame::from_transform(Default::default()),
        };
        let here = authoring::Frame { position: eye.at, ..above }.relative(above);
        let camera = Camera { target: actions::tidy(eye.at + eye.forward() * 10.0), fov: eye.fov };
        let values = Move { position: Some(actions::tidy(here.position)), ..Move::default() };
        let edits = vec![
            Edit::Transform { id: target.object, values, world: false },
            Edit::Set { id: target.object, parts: Parts { camera: Some(camera), ..Parts::default() } },
        ];
        work.apply(host, Some((format!("Aim {}", node.name), edits)));
    }

    /// Where an instance comes from, and what it shows differently.
    fn instance(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let [(target, node)] = &self.nodes[..] else { return };
        let Some(whole) = work.doc.node(target.object) else { return };
        let Some(prefab) = whole.prefab else { return };
        let (target, node) = (*target, node.clone());
        let look = Look::of(ui);
        if !section(ui, "Template", |_| {}) {
            return;
        }
        body(ui, |ui| {
            row(ui, "From", false, |ui, room| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let (place, _) = ui.allocate_exact_size(vec2(room - 51.0, size::FIELD), Sense::hover());
                write(ui, place.with_min_x(place.left() + 6.0), work.doc.name(prefab), font(12.5), look.text);
                let edit = wide_button(ui, None, "Edit", Weight::Plain, 48.0);
                places::note("Edit the template", edit.rect);
                if tip(edit, "Edit the template", "", "All instances of it change").clicked() {
                    host.command(C::EditTemplate);
                }
            });
            let whole = work.doc.node(target.object).map(|n| n.overrides.clone()).unwrap_or_default();
            if target.part.is_some() || whole.is_empty() {
                if target.part.is_none() && node.overrides.is_empty() {
                    fields::remark(
                        ui,
                        "Shows exactly what the template shows. Double click a part of it to change only this one.",
                    );
                }
                return;
            }
            fields::remark(ui, "Different from the template:");
            let mut back = None;
            for (part, values) in whole.iter().take(40) {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), size::ROW), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 2.0, look.hover);
                }
                let dot = Rect::from_center_size(pos2(rect.left() + 4.0, rect.center().y), vec2(5.0, 5.0));
                ui.painter().rect_filled(dot, 0.0, look.rubric);
                let place = Rect::from_min_max(pos2(rect.right() - 20.0, rect.top()), rect.max);
                let click = ui.interact(place, name_of("reset part").with(part), Sense::click());
                Icon::Reset.paint_sized(
                    ui.painter(),
                    place,
                    13.0,
                    if click.hovered() { look.text } else { look.faint },
                );
                let words = format!("{}: {}", work.doc.name(*part), differences(values));
                let inside =
                    Rect::from_min_max(pos2(rect.left() + 13.0, rect.top()), pos2(place.left(), rect.bottom()));
                write(ui, inside, &words, font(12.5), look.text);
                if tip(click, "Take the template again", "", "").clicked() {
                    back = Some(vec![*part]);
                } else if response.clicked() {
                    work.choose(vec![Target { object: target.object, part: Some(*part) }]);
                }
            }
            if whole.len() > 1 {
                ui.add_space(2.0);
                if button(ui, Some(Icon::Reset), "Take back all", Weight::Plain).clicked() {
                    back = Some(whole.keys().copied().collect());
                }
            }
            if let Some(parts) = back {
                let id = target.object;
                let edits = parts.into_iter().map(|child| Edit::Override { id, child, values: None }).collect();
                work.apply(host, Some((format!("Reset {}", node.name), edits)));
            }
        });
    }

    /// Values that only the game knows the meaning of.
    fn own_values(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let [(target, node)] = &self.nodes[..] else { return };
        let (id, node) = (target.object, node.clone());
        let mut add = false;
        let open = section(ui, "Properties", |ui| {
            let plus = icon_button(ui, Icon::Plus, "New property", "");
            places::note("New property", plus.rect);
            add = plus.clicked();
        });
        if add {
            let taken = |n: &String| node.properties.contains_key(n);
            let name =
                (1..).map(|n| if n == 1 { "value".to_owned() } else { format!("value_{n}") }).find(|n| !taken(n));
            if let Some(key) = name {
                fields::start_writing(ui.ctx(), name_of("key").with(&key), &key);
                let edit = Edit::Property { id, key, value: Some(Property::Number(0.0)) };
                work.apply(host, Some((format!("Add a property to {}", node.name), vec![edit])));
            }
            return;
        }
        if !open {
            return;
        }
        if node.properties.is_empty() {
            body(ui, |ui| {
                fields::remark(ui, "The game can read them, such as the price of a thing or how fast it is.")
            });
            return;
        }
        body(ui, |ui| {
            for (key, value) in &node.properties {
                let set = |value: Property| Edit::Property { id, key: key.clone(), value: Some(value) };
                let label = format!("Change {key} of {}", node.name);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let room = ui.available_width() - 50.0;
                    let half = (room * 0.42).floor();
                    if let Touch::Done(new) = fields::text(ui, name_of("key").with(key), half, Some(key), "") {
                        let new = new.trim().to_owned();
                        let edits = vec![
                            Edit::Property { id, key: key.clone(), value: None },
                            Edit::Property { id, key: new, value: Some(value.clone()) },
                        ];
                        work.apply(host, Some((format!("Rename {key}"), edits)));
                    }
                    let name = name_of("value").with(key);
                    let rest = room - half - 3.0;
                    match value {
                        Property::Number(n) => {
                            let touch = fields::number(ui, name, rest, Some(*n as f32), METRES);
                            let old = *n;
                            work.touch(host, touch, &label, |_, entry| {
                                let new = match entry {
                                    Entry::To(v) => v,
                                    Entry::By(v) => old + v,
                                    Entry::Times(v) => old * v,
                                };
                                vec![set(Property::Number(new))]
                            });
                        }
                        Property::Text(text) => {
                            let touch = fields::text(ui, name, rest, Some(text), "Empty");
                            work.touch(host, touch, &label, |_, text| vec![set(Property::Text(text))]);
                        }
                        Property::Flag(on) => {
                            let clicked = ui
                                .allocate_ui(vec2(rest, size::FIELD), |ui| {
                                    ui.set_min_width(rest);
                                    fields::check(ui, Some(*on), if *on { "Yes" } else { "No" })
                                })
                                .inner;
                            if let Some(on) = clicked {
                                work.apply(host, Some((label.clone(), vec![set(Property::Flag(on))])));
                            }
                        }
                        Property::Point(p) => {
                            let touch = ui
                                .allocate_ui(vec2(rest, size::FIELD), |ui| {
                                    ui.set_max_width(rest);
                                    let how = Number { digits: 2, ..METRES };
                                    fields::point(ui, name, p.map(Some), how)
                                })
                                .inner;
                            let old = *p;
                            work.touch(host, touch, &label, |_, (axis, entry)| {
                                let mut new = old;
                                new[axis] = entry.on(new[axis]);
                                vec![set(Property::Point(new))]
                            });
                        }
                        Property::Link { link } => {
                            let words = work.doc.name(*link).to_owned();
                            if button(ui, Some(Icon::Link), &words, Weight::Quiet).clicked() {
                                work.choose(vec![Target::object(*link)]);
                            }
                        }
                    }
                    let kind = icon_button(ui, Icon::More, "What kind of value", "");
                    menu(&kind, 170.0, |ui| {
                        let kinds = [
                            ("Number", Property::Number(0.0), Icon::Table),
                            ("Text", Property::Text(String::new()), Icon::File),
                            ("Yes or no", Property::Flag(false), Icon::Check),
                            ("Point", Property::Point([0.0; 3]), Icon::Move),
                        ];
                        for (name, new, icon) in kinds {
                            let same = std::mem::discriminant(&new) == std::mem::discriminant(value);
                            if item(ui, Item { icon: Some(icon), text: name, checked: same, ..Item::default() })
                                && !same
                            {
                                work.apply(host, Some((label.clone(), vec![set(new)])));
                            }
                        }
                        // A link points at something that was copied before.
                        let other = work.copied.first().copied().filter(|other| *other != id);
                        let words =
                            other.map_or("Link to what was copied".into(), |o| format!("Link to {}", work.doc.name(o)));
                        let wants = if other.is_none() { "Copy another object first" } else { "" };
                        if item(ui, Item { icon: Some(Icon::Link), text: &words, wants, ..Item::default() })
                            && let Some(link) = other
                        {
                            work.apply(host, Some((label.clone(), vec![set(Property::Link { link })])));
                        }
                    });
                    if icon_button(ui, Icon::Close, "Remove it", "").clicked() {
                        let edit = Edit::Property { id, key: key.clone(), value: None };
                        work.apply(host, Some((format!("Remove {key}"), vec![edit])));
                    }
                });
            }
        });
    }

    /// Parts that an object does not have yet.
    fn more(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let missing = |has: fn(&Parts) -> bool| self.nodes.iter().any(|(_, n)| !has(&n.parts));
        let all: [(&str, Icon, bool, Parts); 4] = [
            (
                "Look",
                Icon::Block,
                missing(|p| p.visual.is_some()),
                Parts { visual: Some(Visual { colour: "#c9c4ba".into(), ..Visual::default() }), ..Parts::default() },
            ),
            (
                "Solid",
                Icon::Solid,
                missing(|p| p.body.is_some()),
                Parts { body: Some(Body::default()), ..Parts::default() },
            ),
            (
                "Light",
                Icon::Lamp,
                missing(|p| p.lamp.is_some()),
                Parts { lamp: Some(Lamp { light: [6.0, 4.6, 3.0], reach: 12.0 }), ..Parts::default() },
            ),
            (
                "Camera",
                Icon::Camera,
                missing(|p| p.camera.is_some()),
                Parts { camera: Some(Camera { target: [0.0; 3], fov: 55.0 }), ..Parts::default() },
            ),
        ];
        if !all.iter().any(|(_, _, missing, _)| *missing) {
            return;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(size::EDGE);
            let more = button(ui, Some(Icon::Plus), "Add a part", Weight::Plain);
            places::note("Add a part", more.rect);
            menu(&more, 180.0, |ui| {
                for (name, icon, missing, parts) in all {
                    if missing && item(ui, Item { icon: Some(icon), text: name, ..Item::default() }) {
                        let label = format!(
                            "Add {} to {}",
                            name.to_lowercase(),
                            actions::words(&work.doc, self.targets(&work.doc))
                        );
                        self.change(work, host, Touch::Done(()), &label, |doc, target, node| {
                            let mut parts = parts.clone();
                            if let Some(camera) = &mut parts.camera {
                                let at = authoring::world(doc.project(), target.object).ok()?.position;
                                camera.target = actions::tidy(at + Vec3::new(0.0, 0.0, -4.0));
                            }
                            if let (Some(body), Some(visual)) = (&mut parts.body, &node.parts.visual) {
                                body.shape = if visual.mesh.is_some() { Shape::Block } else { visual.shape };
                            }
                            actions::set_parts(doc, target, parts)
                        });
                    }
                }
            });
        });
    }

    fn remove(&self, work: &mut Work, host: &mut Host, part: Part, name: &str) {
        let label = format!("Remove the {name}");
        self.change(work, host, Touch::Done(()), &label, |_, target, _| {
            target.part.is_none().then_some(Edit::Remove { id: target.object, part })
        });
    }

    fn item(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host, id: Id) {
        let Some(record) = work.doc.record(id).cloned() else { return };
        let look = Look::of(ui);
        let (icon, kind) = match &record {
            Record::Material { .. } => (Icon::Material, "Material"),
            Record::Asset { .. } if is_image(&record) => (Icon::Image, "Image"),
            Record::Asset { .. } => (Icon::Model, "Model"),
            Record::Prefab { .. } => (Icon::Template, "Template"),
            _ => return,
        };
        egui::Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 10 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
            ui.horizontal(|ui| {
                let (square, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                ui.painter().rect_filled(square, 2.0, look.field);
                match host.pictures.small(id) {
                    Some(picture) => {
                        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        ui.painter().image(picture, square, uv, Color32::WHITE);
                    }
                    None => icon.paint_sized(ui.painter(), square, 24.0, look.faint),
                }
                ui.vertical(|ui| {
                    let room = ui.available_width();
                    let name = record.name().to_owned();
                    if let Touch::Done(new) = fields::text(ui, name_of("name"), room, Some(&name), "No name") {
                        let edit = Edit::Rename { id, name: new.trim().to_owned() };
                        work.apply(host, Some((format!("Rename {name}"), vec![edit])));
                    }
                    // All three lines begin where the name does.
                    let (line, _) = ui.allocate_exact_size(vec2(room, 17.0), Sense::hover());
                    write(ui, line.with_min_x(line.left() + 7.0), kind, font(12.0), look.soft);
                    let users = self.used.len();
                    let words = match (&record, users) {
                        (_, 0) => "Not used yet".to_owned(),
                        (Record::Prefab { .. }, n) => count(n, "instance", "instances"),
                        (_, n) => format!("Used by {}", count(n, "object", "objects")),
                    };
                    let used = button(ui, None, &words, Weight::Quiet);
                    if users > 0 && tip(used, "Choose them", "", "").clicked() {
                        let seen = work.seen();
                        let here = |t: &&Target| work.doc.node(t.object).map(|n| n.scene) == seen;
                        let found: Vec<Target> = self.used.iter().filter(here).copied().collect();
                        if found.is_empty() { host.tell("None of them is in this scene") } else { work.choose(found) }
                    }
                });
            });
        });
        match record {
            Record::Material { paint, .. } => material(ui, work, host, id, &paint),
            Record::Asset { asset, .. } => source(ui, host, id, &asset),
            Record::Prefab { .. } => template(ui, work, host, id),
            _ => {}
        }
    }
}

fn value_of<T: Copy>(touch: &Touch<T>) -> Option<T> {
    match touch {
        Touch::Trying(v) | Touch::Done(v) => Some(*v),
        _ => None,
    }
}

fn differences(values: &Override) -> String {
    let mut words = Vec::new();
    if values.hidden {
        words.push("hidden");
    }
    if let Some(t) = &values.transform {
        words.extend(t.position.map(|_| "place"));
        words.extend(t.rotation.map(|_| "turn"));
        words.extend(t.scale.map(|_| "size"));
    }
    words.extend(values.visual.as_ref().map(|_| "look"));
    words.extend(values.body.map(|_| "solid"));
    words.extend(values.lamp.map(|_| "light"));
    words.join(", ")
}

/// The colours of all materials, because people use the same ones again.
fn colours(doc: &Document) -> Vec<[u8; 3]> {
    let mut all: Vec<[u8; 3]> = Vec::new();
    for record in doc.project().records.values() {
        let colour = match record {
            Record::Material { paint, .. } => &paint.colour,
            Record::Object(node) => match &node.parts.visual {
                Some(visual) if visual.material.is_none() => &visual.colour,
                _ => continue,
            },
            _ => continue,
        };
        if let Some(c) = fields::read_hex(colour).filter(|c| !all.contains(c)) {
            all.push(c);
        }
        if all.len() >= 24 {
            break;
        }
    }
    all
}

fn material(ui: &mut Ui, work: &mut Work, host: &mut Host, id: Id, paint: &Paint) {
    if !section(ui, "Surface", |_| {}) {
        return;
    }
    let label = format!("Change {}", work.doc.name(id));
    body(ui, |ui| {
        let colour = fields::read_hex(&paint.colour);
        let used = || colours(&work.doc);
        let touch = row(ui, "Colour", false, |ui, room| fields::colour(ui, name_of("paint"), room, colour, used)).1;
        work.touch(host, touch, &label, |_, c| {
            vec![Edit::Paint { id, paint: Paint { colour: fields::hex(c), ..paint.clone() } }]
        });
        let mut images = vec![(None, "None".to_owned())];
        images.extend(work.lists.images.iter().map(|(_, name)| (Some(Icon::Image), name.clone())));
        let now =
            paint.texture.map_or(Some(0), |t| work.lists.images.iter().position(|(id, _)| *id == t).map(|n| n + 1));
        if let Some(n) = row(ui, "Image", false, |ui, room| fields::choice(ui, name_of("image"), room, now, &images)).1
        {
            let texture = n.checked_sub(1).and_then(|n| work.lists.images.get(n)).map(|(id, _)| *id);
            let edit = Edit::Paint { id, paint: Paint { texture, ..paint.clone() } };
            work.apply(host, Some((label.clone(), vec![edit])));
        }
        for (name, value, which) in [("Rough", paint.roughness, 0), ("Metal", paint.metal, 1)] {
            let touch = row(ui, name, false, |ui, room| fields::number(ui, name_of(name), room, Some(value), PART)).1;
            work.touch(host, touch, &label, |_, entry| {
                let mut paint = paint.clone();
                let value = if which == 0 { &mut paint.roughness } else { &mut paint.metal };
                *value = entry.on(*value).clamp(0.0, 1.0);
                vec![Edit::Paint { id, paint }]
            });
        }
        let touch = row(ui, "Glow", false, |ui, room| light(ui, name_of("glow"), room, Some(paint.glow), Vec::new())).1;
        work.touch(host, touch, &label, |_, glow| vec![Edit::Paint { id, paint: Paint { glow, ..paint.clone() } }]);
    });
}

fn source(ui: &mut Ui, host: &mut Host, id: Id, asset: &authoring::Asset) {
    if !section(ui, "File", |_| {}) {
        return;
    }
    let bytes = match asset.bytes {
        n if n < 1024 * 1024 => format!("{} KB", n.div_ceil(1024)),
        n => format!("{:.1} MB", n as f64 / 1_048_576.0),
    };
    body(ui, |ui| {
        let mut fact = |name: &str, value: &str| {
            row(ui, name, false, |ui, room| fields::figure(ui, room, value));
        };
        fact("Source", &asset.source);
        fact("Size", &bytes);
        if asset.width > 0 {
            fact("Pixels", &format!("{} \u{d7} {}", asset.width, asset.height));
        } else {
            fact("Triangles", &count(asset.triangles as usize, "", ""));
            fact("Images", &asset.textures.to_string());
        }
        for note in &asset.notes {
            fields::remark(ui, note);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(LABEL);
            let again = button(ui, Some(Icon::Again), "Import again", Weight::Plain);
            places::note("Import again", again.rect);
            if tip(again, "Import again", "", "Reads the file once more, after somebody has changed it").clicked() {
                host.reimport.push(id);
            }
        });
    });
}

fn template(ui: &mut Ui, work: &mut Work, host: &mut Host, id: Id) {
    let look = Look::of(ui);
    if work.seen() == Some(id) {
        egui::Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
            ui.horizontal(|ui| {
                let (sign, _) = ui.allocate_exact_size(vec2(18.0, size::FIELD), Sense::hover());
                Icon::Template.paint_sized(ui.painter(), sign, 18.0, look.rubric);
                let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), size::FIELD), Sense::hover());
                write(ui, place, work.doc.name(id), strong(13.0), look.text);
            });
            fields::remark(ui, "Choose something in it to change it. All instances follow.");
        });
        return;
    }
    body(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let edit = button(ui, Some(Icon::Pencil), "Edit template", Weight::Plain);
            places::note("Edit template", edit.rect);
            if edit.clicked() {
                host.command(C::EditTemplate);
            }
            if button(ui, Some(Icon::Plus), "Add to the scene", Weight::Plain).clicked() {
                work.add(host, actions::New::Template(id));
            }
        });
    });
}

/// Nothing is chosen, so this is about the whole scene.
fn scene(ui: &mut Ui, work: &mut Work, host: &mut Host, id: Id) {
    let Some(Record::Scene { name, environment, spawn, module, argument }) = work.doc.record(id).cloned() else {
        return;
    };
    let look = Look::of(ui);
    egui::Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
        ui.horizontal(|ui| {
            let (sign, _) = ui.allocate_exact_size(vec2(18.0, size::FIELD), Sense::hover());
            Icon::Scene.paint_sized(ui.painter(), sign, 18.0, look.rubric);
            let room = ui.available_width();
            if let Touch::Done(new) = fields::text(ui, name_of("name"), room, Some(&name), "No name") {
                let edit = Edit::Rename { id, name: new.trim().to_owned() };
                work.apply(host, Some((format!("Rename {name}"), vec![edit])));
            }
        });
    });
    if section(ui, "Sun and sky", |_| {}) {
        body(ui, |ui| sky(ui, work, host, id, &environment));
    }
    if section(ui, "Start", |_| {}) {
        body(ui, |ui| {
            let touch =
                row(ui, "Position", false, |ui, _| fields::point(ui, name_of("start"), spawn.map(Some), METRES)).1;
            work.touch(host, touch, "Move the start", |_, (axis, entry)| {
                let mut position = spawn;
                position[axis] = entry.on(position[axis]);
                vec![Edit::Spawn { scene: id, position }]
            });
            fields::remark(ui, "Players begin here. You can drag the flag in the world as well.");
        });
    }
    if section(ui, "Game", |_| {}) {
        body(ui, |ui| {
            let set =
                |module: Option<String>, argument: Option<String>| vec![Edit::Game { scene: id, module, argument }];
            let some = |text: String| Some(text.trim().to_owned()).filter(|t| !t.is_empty());
            let now = module.clone().unwrap_or_default();
            let touch = row(ui, "Module", false, |ui, room| {
                fields::text(ui, name_of("module"), room, Some(&now), "Only walk around")
            });
            work.touch(host, touch.1, "Change the game", |_, text| set(some(text), argument.clone()));
            let now = argument.clone().unwrap_or_default();
            let touch =
                row(ui, "Argument", false, |ui, room| fields::text(ui, name_of("argument"), room, Some(&now), "None"));
            work.touch(host, touch.1, "Change the game", |_, text| set(module.clone(), some(text)));
            fields::remark(ui, "A module is a WebAssembly file inside the project folder.");
        });
    }
}

fn sky(ui: &mut Ui, work: &mut Work, host: &mut Host, scene: Id, now: &Environment) {
    let set = |values: Environment| vec![Edit::Environment { scene, values }];
    let touch = dial(ui, now.direction);
    work.touch(host, touch, "Move the sun", |_, direction| set(Environment { direction, ..now.clone() }));
    ui.add_space(4.0);
    let lights = [("Sun", now.sun), ("Above", now.zenith), ("Horizon", now.horizon), ("Below", now.ground)];
    for (n, (name, value)) in lights.into_iter().enumerate() {
        let touch =
            row(ui, name, false, |ui, room| light(ui, name_of("sky").with(name), room, Some(value), Vec::new())).1;
        work.touch(host, touch, "Change the sky", |_, light| {
            let mut new = now.clone();
            *[&mut new.sun, &mut new.zenith, &mut new.horizon, &mut new.ground][n] = light;
            set(new)
        });
    }
    let haze = Number { speed: 0.02, digits: 2, unit: "\u{2030}", range: (0.0, 100.0), ..METRES };
    let touch =
        row(ui, "Haze", false, |ui, room| fields::number(ui, name_of("haze"), room, Some(now.fog * 1000.0), haze)).1;
    work.touch(host, touch, "Change the haze", |_, entry| {
        let fog = (f64::from(entry.on(now.fog * 1000.0)) * 1e3).round() / 1e6;
        set(Environment { fog: fog.max(0.0) as f32, ..now.clone() })
    });
    let how = Number { speed: 0.01, digits: 2, unit: "\u{d7}", range: (0.05, 20.0), ..METRES };
    let touch =
        row(ui, "Exposure", false, |ui, room| fields::number(ui, name_of("exposure"), room, Some(now.exposure), how)).1;
    work.touch(host, touch, "Change the exposure", |_, entry| {
        set(Environment { exposure: entry.on(now.exposure).max(0.05), ..now.clone() })
    });
}

/// The sky from above. The sun stands where the dot is: in the middle at noon, and at the rim when it sets.
fn dial(ui: &mut Ui, direction: Point) -> Touch<Point> {
    let look = Look::of(ui);
    let side = 104.0;
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
    let middle = pos2(area.left() + LABEL + side / 2.0, area.center().y);
    let radius = side / 2.0 - 3.0;
    let name = name_of("dial");
    let circle = Rect::from_center_size(middle, vec2(side, side));
    places::note("Sun", circle);
    let response = ui.interact(circle, name, Sense::click_and_drag());
    let way = Vec3::from(direction).normalize_or(Vec3::Y);
    let flat = |way: Vec3| {
        let away = way.y.clamp(-1.0, 1.0).acos() / std::f32::consts::FRAC_PI_2;
        let length = way.x.hypot(way.z).max(1e-6);
        vec2(way.x / length, way.z / length) * away.min(1.0) * radius
    };
    let painter = ui.painter();
    painter.circle_filled(middle, radius, look.field);
    painter.circle_stroke(middle, radius, Stroke::new(1.0, if response.hovered() { look.soft } else { look.edge }));
    painter.circle_stroke(middle, radius / 2.0, look.hair());
    painter.hline(middle.x - radius..=middle.x + radius, middle.y.round() + 0.5, look.hair());
    painter.vline(middle.x.round() + 0.5, middle.y - radius..=middle.y + radius, look.hair());
    let sun = middle + flat(way);
    painter.line_segment([middle, sun], Stroke::new(1.0, look.faint));
    Icon::Sun.paint_sized(painter, Rect::from_center_size(sun, vec2(22.0, 22.0)), 20.0, look.rubric);
    let high = way.y.clamp(-1.0, 1.0).asin().to_degrees();
    let heading = way.x.atan2(-way.z).to_degrees().rem_euclid(360.0);
    let beside = Rect::from_min_max(pos2(middle.x + radius + 12.0, area.top()), area.max);
    if beside.width() >= 60.0 {
        write(ui, beside.with_max_y(area.top() + 46.0), &format!("{high:.0}\u{b0} high"), font(12.0), look.soft);
        write(ui, beside.with_max_y(area.top() + 78.0), &format!("{heading:.0}\u{b0} round"), font(12.0), look.soft);
    }
    fields::label(&mut ui.new_child(egui::UiBuilder::new().max_rect(area)), LABEL, "Sun", false);

    let held = name.with("held");
    if response.is_pointer_button_down_on()
        && let Some(at) = response.interact_pointer_pos()
    {
        let by = (at - middle) / radius;
        // Never below the horizon: the lamp of the world would shine from under the ground.
        let away = by.length().min(0.985) * std::f32::consts::FRAC_PI_2;
        let round = if by.length() > 1e-3 { by.normalized() } else { vec2(0.0, 0.0) };
        let way = Vec3::new(round.x * away.sin(), away.cos(), round.y * away.sin());
        let way = Vec3::from(way.to_array().map(|v| (v * 1000.0).round() / 1000.0));
        ui.data_mut(|d| d.insert_temp(held, way.to_array()));
        return Touch::Trying(way.to_array());
    }
    match ui.data_mut(|d| d.remove_temp::<Point>(held)) {
        Some(way) => Touch::Done(way),
        None => Touch::Nothing,
    }
}
