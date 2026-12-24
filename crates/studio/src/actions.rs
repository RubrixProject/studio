//! What the commands of Studio mean, as operations of the authoring core. Nothing here changes anything: each function
//! returns the edits, and somebody else applies them as one step.

use crate::document::Document;
use crate::stage::{Stage, Target};
use authoring::{
    Asset, Body, Camera, Edit, Frame, Id, Lamp, Move, Node, Override, Parts, Point, Record, Shape, Transform, Visual,
    world,
};
use glam::Vec3;
use std::collections::BTreeSet;

/// The name of a step, and what it does.
pub type Plan = (String, Vec<Edit>);

/// `3 objects`, or the name of the only one.
pub fn words(doc: &Document, targets: &[Target]) -> String {
    match targets {
        [one] => doc.name(one.source()).to_owned(),
        many => format!("{} objects", many.len()),
    }
}

/// Without everything that lies in something else that is chosen too. It comes along by itself.
pub fn outermost(doc: &Document, targets: &[Target]) -> Vec<Target> {
    let all: BTreeSet<Target> = targets.iter().copied().collect();
    let inner = |target: &Target| {
        if target.part.is_some() && all.contains(&Target::object(target.object)) {
            return true;
        }
        let above = |id: Id| Target {
            part: target.part.map(|_| id),
            object: if target.part.is_some() { target.object } else { id },
        };
        let mut next = doc.node(target.source()).and_then(|n| n.parent);
        while let Some(at) = next {
            if all.contains(&above(at)) {
                return true;
            }
            next = doc.node(at).and_then(|n| n.parent);
        }
        false
    };
    targets.iter().copied().filter(|t| !inner(t)).collect()
}

/// Only real objects, no parts of instances.
fn whole(doc: &Document, targets: &[Target]) -> Vec<Id> {
    outermost(doc, targets).into_iter().filter(|t| t.part.is_none()).map(|t| t.object).collect()
}

/// Numbers in the source stay readable: not finer than a hundredth of a millimetre.
pub fn tidy(value: Vec3) -> Point {
    value.to_array().map(|v| {
        let rounded = ((f64::from(v) * 1e5).round() / 1e5) as f32;
        if rounded == 0.0 { 0.0 } else { rounded }
    })
}

/// Angles for a rotation that lie as close as possible to the former ones, so that `0 170 0` turned a little more is
/// not suddenly `180 10 180`.
pub fn angles_near(rotation: glam::Quat, old: Point) -> Point {
    let (x, y, z) = rotation.to_euler(glam::EulerRot::XYZ);
    let one = [x, y, z].map(f32::to_degrees);
    let two = [one[0] + 180.0, 180.0 - one[1], one[2] + 180.0];
    let near = |angles: Point| -> Point {
        std::array::from_fn(|n| angles[n] + ((old[n] - angles[n]) / 360.0).round() * 360.0)
    };
    let far = |angles: &Point| (0..3).map(|n| (angles[n] - old[n]).abs()).sum::<f32>();
    let (one, two) = (near(one), near(two));
    let best = if far(&two) + 0.01 < far(&one) { two } else { one };
    best.map(|v| {
        let rounded = ((f64::from(v) * 1e4).round() / 1e4) as f32;
        if rounded == 0.0 { 0.0 } else { rounded }
    })
}

/// Gives an object or a part of an instance another place. `values` are local, like in the source.
pub fn transform(doc: &Document, target: Target, values: Move) -> Option<Edit> {
    let Some(part) = target.part else {
        return Some(Edit::Transform { id: target.object, values, world: false });
    };
    let mut changes = doc.node(target.object)?.overrides.get(&part).cloned().unwrap_or_default();
    let mut all = changes.transform.unwrap_or_default();
    all.position = values.position.or(all.position);
    all.rotation = values.rotation.or(all.rotation);
    all.scale = values.scale.or(all.scale);
    changes.transform = Some(all);
    Some(Edit::Override { id: target.object, child: part, values: Some(changes) })
}

/// Changes the parts of an object, or those that an instance shows instead of its template.
pub fn set_parts(doc: &Document, target: Target, parts: Parts) -> Option<Edit> {
    let Some(part) = target.part else { return Some(Edit::Set { id: target.object, parts }) };
    let mut changes = doc.node(target.object)?.overrides.get(&part).cloned().unwrap_or_default();
    changes.visual = parts.visual.or(changes.visual);
    changes.body = parts.body.or(changes.body);
    changes.lamp = parts.lamp.or(changes.lamp);
    Some(Edit::Override { id: target.object, child: part, values: Some(changes) })
}

/// The object as it is there: for a part of an instance, with the changes of that instance.
pub fn resolved(doc: &Document, target: Target) -> Option<Node> {
    let node = doc.node(target.source())?;
    let mut node = node.clone();
    if let Some(part) = target.part
        && let Some(changes) = doc.node(target.object)?.overrides.get(&part)
    {
        authoring::override_node(&mut node, changes);
    }
    Some(node)
}

pub fn delete(doc: &Document, targets: &[Target]) -> Option<Plan> {
    let targets = outermost(doc, targets);
    let mut edits = Vec::new();
    for target in &targets {
        match target.part {
            None => edits.push(Edit::Delete { id: target.object }),
            Some(part) => {
                let mut changes = doc.node(target.object)?.overrides.get(&part).cloned().unwrap_or_default();
                changes.hidden = true;
                edits.push(Edit::Override { id: target.object, child: part, values: Some(changes) });
            }
        }
    }
    (!edits.is_empty()).then(|| (format!("Delete {}", words(doc, &targets)), edits))
}

pub fn duplicate(doc: &Document, targets: &[Target]) -> Option<Plan> {
    let (ids, wanted): (Vec<Id>, Vec<(&str, Id)>) = whole(doc, targets)
        .into_iter()
        .filter_map(|id| doc.node(id).map(|node| (id, (node.name.as_str(), node.parent.unwrap_or(node.scene)))))
        .unzip();
    let names = doc.free_names(&wanted);
    let edits: Vec<Edit> =
        ids.iter().zip(names).map(|(&source, name)| Edit::Duplicate { source, id: None, name, offset: None }).collect();
    let targets: Vec<Target> = ids.into_iter().map(Target::object).collect();
    (!edits.is_empty()).then(|| (format!("Duplicate {}", words(doc, &targets)), edits))
}

/// A new object around the chosen ones. It gets its place in the middle below them, where somebody expects the handles.
pub fn group(doc: &Document, stage: &Stage, targets: &[Target]) -> Option<Plan> {
    let ids = whole(doc, targets);
    let last = doc.node(*ids.last()?)?;
    let (scene, parent) = (last.scene, last.parent);
    let mut around = crate::pick::Bounds::NOTHING;
    for &id in &ids {
        around = around.with(stage.bounds(doc.editor(), Target::object(id)));
    }
    let above = match parent {
        Some(parent) => world(doc.project(), parent).ok()?,
        None => Frame::from_transform(Transform::default()),
    };
    let foot = Vec3::new(around.centre().x, around.low.y, around.centre().z);
    let foot = if around.is_empty() { Vec3::ZERO } else { foot };
    let place = Frame { position: foot, ..above }.relative(above).position;
    let group = doc.project().next;
    let mut edits = Vec::new();
    for &id in &ids {
        if doc.node(id)?.parent != parent {
            edits.push(Edit::Parent { id, parent, keep_world: true });
        }
    }
    let name = doc.free_name("Group", parent.unwrap_or(scene));
    let place = Vec3::from(tidy(place));
    let values = Move { position: Some(place.into()), ..Move::default() };
    edits.extend([
        Edit::Group { id: Some(group), name, ids: ids.clone() },
        Edit::Transform { id: group, values, world: false },
        Edit::Translate { ids: ids.clone(), offset: (-place).into() },
    ]);
    Some((format!("Group {} objects", ids.len()), edits))
}

/// Takes groups away and leaves what is in them where it is.
pub fn ungroup(doc: &Document, targets: &[Target]) -> Option<Plan> {
    let mut edits = Vec::new();
    let mut names = Vec::new();
    for id in whole(doc, targets) {
        let node = doc.node(id)?;
        let below = doc.editor().children(id);
        if below.is_empty() {
            continue;
        }
        names.push(Target::object(id));
        edits.extend(below.iter().map(|&id| Edit::Parent { id, parent: node.parent, keep_world: true }));
        if node.parts == Parts::default() && node.prefab.is_none() {
            edits.push(Edit::Delete { id });
        }
    }
    (!edits.is_empty()).then(|| (format!("Ungroup {}", words(doc, &names)), edits))
}

/// Hangs objects below another one, or below nothing. They stay where they are.
pub fn hang(doc: &Document, targets: &[Target], parent: Option<Id>) -> Option<Plan> {
    let ids: Vec<Id> =
        whole(doc, targets).into_iter().filter(|id| doc.node(*id).is_some_and(|n| n.parent != parent)).collect();
    let edits: Vec<Edit> = ids.iter().map(|&id| Edit::Parent { id, parent, keep_world: true }).collect();
    let targets: Vec<Target> = ids.into_iter().map(Target::object).collect();
    let to = parent.map_or("the scene", |id| doc.name(id));
    (!edits.is_empty()).then(|| (format!("Move {} into {to}", words(doc, &targets)), edits))
}

/// Makes a template of an object, and puts an instance of it where the object was.
pub fn make_template(doc: &Document, target: Target) -> Option<Plan> {
    let node = doc.node(target.object).filter(|_| target.part.is_none())?;
    let template = doc.project().next;
    let taken: BTreeSet<&str> = doc.all("prefab").map(|(_, r)| r.name()).collect();
    let name = (1..)
        .map(|n| if n == 1 { node.name.clone() } else { format!("{} {n}", node.name) })
        .find(|name| !taken.contains(name.as_str()))?;
    let transform = Transform { position: node.transform.position, ..Transform::default() };
    let edits = vec![
        Edit::Capture { id: Some(template), name: name.clone(), source: target.object },
        Edit::Instantiate {
            id: None,
            name: node.name.clone(),
            scene: node.scene,
            parent: node.parent,
            prefab: template,
            transform,
        },
        Edit::Delete { id: target.object },
    ];
    Some((format!("Make a template of {name}"), edits))
}

/// Something new that somebody puts into a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    Shape(Shape),
    Model(Id),
    Template(Id),
    Lamp,
    Camera,
    Empty,
}

impl New {
    pub fn name(self, doc: &Document) -> String {
        match self {
            New::Shape(shape) => format!("{shape:?}"),
            New::Model(id) | New::Template(id) => doc.name(id).to_owned(),
            New::Lamp => "Lamp".into(),
            New::Camera => "Camera".into(),
            New::Empty => "Group".into(),
        }
    }
    /// How large it is and where its middle is, before somebody changes that. Things stand on the ground with that.
    pub fn half_height(self) -> f32 {
        match self {
            New::Shape(Shape::Plane) | New::Template(_) | New::Model(_) | New::Empty => 0.0,
            New::Shape(_) => 0.5,
            New::Lamp => 2.0,
            New::Camera => 1.7,
        }
    }
    /// `at` is the place of the thing itself.
    pub fn edit(self, doc: &Document, scene: Id, parent: Option<Id>, transform: Transform) -> Edit {
        let name = doc.free_name(&self.name(doc), parent.unwrap_or(scene));
        if let New::Template(prefab) = self {
            return Edit::Instantiate { id: None, name, scene, parent, prefab, transform };
        }
        let mut parts = Parts::default();
        match self {
            New::Shape(shape) => {
                parts.visual = Some(Visual { shape, colour: "#c9c4ba".into(), ..Visual::default() });
                // A plane is thin. Things rest on a flat block instead.
                let body = if shape == Shape::Plane {
                    Body { size: [1.0, 0.02, 1.0], offset: [0.0, -0.01, 0.0], ..Body::default() }
                } else {
                    Body { shape, ..Body::default() }
                };
                parts.body = Some(body);
            }
            New::Model(id) => parts.visual = Some(Visual { mesh: Some(id), ..Visual::default() }),
            New::Lamp => parts.lamp = Some(Lamp { light: [6.0, 4.6, 3.0], reach: 12.0 }),
            New::Camera => {
                let at = Vec3::from(transform.position);
                parts.camera = Some(Camera { target: tidy(at + Vec3::new(0.0, -0.4, -4.0)), fov: 55.0 });
            }
            New::Template(_) | New::Empty => {}
        }
        Edit::Create { id: None, name, scene, parent, transform, parts, prefab: None }
    }
}

/// The part of a template that an instance shows differently, or nothing if it is the same again.
pub fn override_or_nothing(id: Id, child: Id, values: Override) -> Edit {
    let values = (values != Override::default()).then_some(values);
    Edit::Override { id, child, values }
}

/// Is it an image, and not a model?
pub fn is_image(record: &Record) -> bool {
    matches!(record, Record::Asset { asset: Asset { width, .. }, .. } if *width > 0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use glam::{EulerRot, Quat};

    #[test]
    fn angles_stay_close_to_what_was_there() {
        let turn = |a: Point| {
            let [x, y, z] = a.map(f32::to_radians);
            Quat::from_euler(EulerRot::XYZ, x, y, z)
        };
        for old in [[0.0, 0.0, 0.0], [0.0, 170.0, 0.0], [10.0, -95.0, 30.0], [0.0, 720.0, 0.0], [90.0, 89.0, -400.0]] {
            for by in [0.0, 4.0, 15.0, -12.0] {
                let new = Quat::from_rotation_y(f32::to_radians(by)) * turn(old);
                let angles = angles_near(new, old);
                assert!(turn(angles).angle_between(new) < 0.002, "{old:?} by {by}: {angles:?}");
                if old[0] == 0.0 && old[2] == 0.0 {
                    assert!((angles[1] - old[1] - by).abs() < 0.01, "{old:?} by {by}: {angles:?}");
                    assert_eq!([angles[0], angles[2]], [0.0; 2]);
                }
            }
        }
        assert_eq!(tidy(Vec3::new(0.1 + 0.2, -0.000_001, 1.0 / 3.0)), [0.3, 0.0, 0.33333]);
    }
}
