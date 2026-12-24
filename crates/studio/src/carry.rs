//! Moving what is chosen, from the moment when somebody takes it to the moment when they let go.

use crate::actions;
use crate::camera::{Ray, View};
use crate::document::{Choice, Document, new_roots};
use crate::gizmo::{Drag, Grip, Handles, Motion, Steps, Tool};
use crate::pick::Bounds;
use crate::stage::{Stage, Target};
use authoring::{Camera, Edit, Frame, Id, Move, Parts, Transform};
use egui::{Pos2, Vec2};
use glam::{Quat, Vec3};
use std::collections::HashSet;

/// One of the things that move.
#[derive(Clone, Debug)]
struct Moving {
    target: Target,
    start: Frame,
    above: Frame,
    old: Transform,
    /// Cameras look at a place in the world. It comes along, so that they keep looking the same way.
    camera: Option<Camera>,
}

/// Dragging something over the ground and along walls.
#[derive(Clone, Debug)]
struct Slide {
    /// From the pointer to the foot of the thing, in the window.
    offset: Vec2,
    /// Where somebody has taken it, and which place lay behind its foot then.
    grab: Vec3,
    first: Vec3,
    around: Bounds,
    /// Nobody can put a thing onto itself.
    own: HashSet<Id>,
    /// Not further away than this, or it would be lost at the horizon.
    far: f32,
}

#[derive(Clone, Debug)]
enum How {
    Grip(Box<Drag>),
    Slide(Box<Slide>),
    Nudge,
}

pub struct Carry {
    moving: Vec<Moving>,
    how: How,
    /// Edits that make copies first. Then the copies move.
    copies: Vec<Edit>,
    handles: Handles,
    pub motion: Option<Motion>,
    before: Choice,
    pub label: String,
}

fn nowhere() -> Frame {
    Frame::from_transform(Transform::default())
}

fn moving(doc: &Document, stage: &Stage, targets: &[Target]) -> Vec<Moving> {
    let one = |target: Target| {
        let start = stage.target_frame(doc.editor(), target)?;
        let node = actions::resolved(doc, target)?;
        let above = match (target.part, node.parent) {
            (None, None) => nowhere(),
            (None, Some(parent)) => stage.frame(parent)?,
            (Some(_), None) => stage.frame(target.object)?,
            (Some(_), parent) => stage.target_frame(doc.editor(), Target { object: target.object, part: parent })?,
        };
        Some(Moving { target, start, above, old: node.transform, camera: node.parts.camera })
    };
    targets.iter().filter_map(|t| one(*t)).collect()
}

fn with_everything_below(doc: &Document, id: Id, all: &mut HashSet<Id>) {
    if all.insert(id) {
        doc.editor().children(id).iter().for_each(|id| with_everything_below(doc, *id, all));
    }
}

fn stepped(value: f32, step: f32) -> f32 {
    if step > 0.0 { (value / step).round() * step } else { value }
}

/// Something that can be stood on, and not a wall.
const LEVEL: f32 = 0.6;

impl Slide {
    /// Where the ray meets something else, or the height where the thing was before.
    fn ground(&self, stage: &Stage, ray: Ray) -> Option<(Vec3, Vec3)> {
        let hit = stage.ray(ray, |t| !self.own.contains(&t.object)).filter(|h| h.distance < self.far);
        if let Some(hit) = hit {
            // The back of a surface looks the same as its front.
            let normal = if hit.normal.dot(ray.way) > 0.0 { -hit.normal } else { hit.normal };
            return Some((hit.point, normal));
        }
        let place = ray.plane(self.first, Vec3::Y).filter(|p| p.distance(ray.from) < self.far);
        place.map(|p| (p, Vec3::Y))
    }

    fn motion(&self, stage: &Stage, view: &View, pointer: Pos2, at: Vec3, steps: Steps, level: bool) -> Option<Vec3> {
        let fit = |shift: Vec3, which: [bool; 3]| {
            Vec3::from_array(std::array::from_fn(|n| {
                if which[n] && steps.length > 0.0 { stepped(at[n] + shift[n], steps.length) - at[n] } else { shift[n] }
            }))
        };
        if level {
            let place = view.ray(pointer).plane(self.grab, Vec3::Y).filter(|p| p.distance(view.eye.at) < self.far)?;
            let way = place - self.grab;
            return Some(fit(Vec3::new(way.x, 0.0, way.z), [true, false, true]));
        }
        let (place, normal) = self.ground(stage, view.ray(pointer + self.offset))?;
        let way = place - self.first;
        if normal.y > LEVEL {
            let mut shift = fit(way, [true, false, true]);
            // The steps have moved it a little, and the ground may have another height there.
            let above = Vec3::new(self.first.x + shift.x, place.y + 1.0, self.first.z + shift.z);
            let down = stage.ray(Ray { from: above, way: Vec3::NEG_Y }, |t| !self.own.contains(&t.object));
            if let Some(hit) = down.filter(|h| h.distance < 3.0) {
                shift.y = hit.point.y - self.first.y;
            }
            return Some(shift);
        }
        // At a wall, the box around it touches the wall.
        let half = self.around.size() / 2.0;
        let out = place.dot(normal) + half.dot(normal.abs()) - self.around.centre().dot(normal);
        let shift = way - normal * way.dot(normal) + normal * out;
        Some(fit(shift, normal.to_array().map(|n| n.abs() < 0.3)))
    }
}

impl Carry {
    fn new(doc: &Document, stage: &Stage, handles: Handles, how: How, verb: &str) -> Option<Carry> {
        let targets = actions::outermost(doc, &doc.choice().objects);
        let moving = moving(doc, stage, &targets);
        let label = format!("{verb} {}", actions::words(doc, &targets));
        let before = doc.choice().clone();
        (!moving.is_empty()).then_some(Carry { moving, how, copies: Vec::new(), handles, motion: None, before, label })
    }

    /// Somebody has taken a handle.
    pub fn grip(doc: &Document, stage: &Stage, handles: Handles, grip: Grip, view: &View, at: Pos2) -> Option<Carry> {
        if (handles.tool, grip) == (Tool::Move, Grip::Whole) {
            return Carry::slide(doc, stage, handles, handles.at, view, at);
        }
        let verb = match handles.tool {
            Tool::Turn => "Turn",
            Tool::Size => "Resize",
            Tool::Move | Tool::Select => "Move",
        };
        Carry::new(doc, stage, handles, How::Grip(Box::new(handles.take(grip, view, at))), verb)
    }

    /// Somebody has taken the thing itself, or its middle. `place` is where.
    pub fn slide(doc: &Document, stage: &Stage, handles: Handles, place: Vec3, view: &View, at: Pos2) -> Option<Carry> {
        let mut carry = Carry::new(doc, stage, handles, How::Nudge, "Move")?;
        let mut own = HashSet::new();
        let mut around = Bounds::NOTHING;
        for one in &carry.moving {
            with_everything_below(doc, one.target.object, &mut own);
            around = around.with(stage.bounds(doc.editor(), one.target));
        }
        let foot = Vec3::new(place.x, around.low.y.min(place.y), place.z);
        let offset = view.project(foot).map_or(Vec2::ZERO, |foot| foot - at);
        let far = (place.distance(view.eye.at) * 5.0).max(150.0);
        let mut slide = Slide { offset, grab: place, first: foot, around, own, far };
        if let Some((place, _)) = slide.ground(stage, view.ray(at + offset)) {
            slide.first = place;
        }
        carry.how = How::Slide(Box::new(slide));
        Some(carry)
    }

    /// Small steps with the keyboard.
    pub fn nudge(doc: &Document, stage: &Stage, handles: Handles) -> Option<Carry> {
        Carry::new(doc, stage, handles, How::Nudge, "Move")
    }

    /// Copies move from now on, and the originals stay.
    pub fn copy(&mut self, doc: &mut Document) {
        let targets: Vec<Target> = self.moving.iter().map(|m| m.target).collect();
        if targets.iter().any(|t| t.part.is_some()) {
            return;
        }
        let Some((label, edits)) = actions::duplicate(doc, &targets) else { return };
        // The numbers of the copies follow from the project, so they are the same each time.
        let Ok(change) = doc.preview(edits.clone()) else { return };
        let new = new_roots(&change);
        if new.len() != self.moving.len() {
            doc.cancel();
            return;
        }
        for (one, id) in self.moving.iter_mut().zip(&new) {
            one.target = Target::object(*id);
        }
        (self.label, self.copies) = (label, edits);
        doc.choose(Choice { objects: new.into_iter().map(Target::object).collect(), item: None });
    }

    /// Follows the pointer. Returns whether something is different now.
    pub fn follow(&mut self, stage: &Stage, view: &View, pointer: Pos2, steps: Steps, [both, even]: [bool; 2]) -> bool {
        let motion = match &mut self.how {
            How::Grip(drag) => drag.motion(view, pointer, steps, both, even),
            How::Slide(slide) => slide.motion(stage, view, pointer, self.handles.at, steps, even).map(Motion::Shift),
            How::Nudge => None,
        };
        let new = motion.is_some() && motion != self.motion;
        if new {
            self.motion = motion;
        }
        new
    }

    /// What the motion does to the project.
    pub fn edits(&self, doc: &Document) -> Vec<Edit> {
        let mut edits = self.copies.clone();
        let Some(motion) = self.motion.filter(|m| !m.is_nothing()) else { return edits };
        for one in &self.moving {
            let pivot = self.handles.at;
            let local = motion.on(one.start, pivot).relative(one.above);
            let mut values = Move::default();
            let position = actions::tidy(local.position);
            if position != one.old.position {
                values.position = Some(position);
            }
            match motion {
                Motion::Shift(_) => {}
                Motion::Spin { .. } => values.rotation = Some(actions::angles_near(local.rotation, one.old.rotation)),
                Motion::Stretch { axis, factor, .. } => {
                    let mut scale = Vec3::from(one.old.scale);
                    scale[axis] *= factor;
                    values.scale = Some(actions::tidy(scale));
                }
                Motion::Grow { factor, .. } => {
                    values.scale = Some(actions::tidy(Vec3::from(one.old.scale) * factor));
                }
            }
            if one.target.part.is_none() {
                edits.push(Edit::Transform { id: one.target.object, values, world: false });
            } else {
                edits.extend(actions::transform(doc, one.target, values));
            }
            if let (Some(camera), None) = (one.camera, one.target.part) {
                let there = Vec3::from(camera.target);
                let there = match motion {
                    Motion::Shift(by) => there + by,
                    Motion::Spin { axis, angle } => pivot + Quat::from_axis_angle(axis, angle) * (there - pivot),
                    _ => continue,
                };
                let camera = Some(Camera { target: actions::tidy(there), ..camera });
                edits.push(Edit::Set { id: one.target.object, parts: Parts { camera, ..Parts::default() } });
            }
        }
        edits
    }

    /// The handles go along.
    pub fn handles(&self) -> Handles {
        let mut now = self.handles;
        let Some(motion) = self.motion else { return now };
        let own = now.axes.angle_between(Quat::IDENTITY) > 1e-4;
        match motion {
            Motion::Shift(by) => now.at += by,
            Motion::Spin { axis, angle } if own => {
                now.axes = (Quat::from_axis_angle(axis, angle) * now.axes).normalize();
            }
            _ => {}
        }
        if let Some((frame, _)) = &mut now.sides {
            *frame = motion.on(*frame, self.handles.at);
            if !matches!(motion, Motion::Spin { .. }) {
                now.at = motion.on(Frame { position: self.handles.at, ..nowhere() }, self.handles.at).position;
            }
        }
        now
    }
    pub fn grip_in_use(&self) -> Option<Grip> {
        match &self.how {
            How::Grip(drag) => Some(drag.grip),
            _ => None,
        }
    }
    pub fn is_copying(&self) -> bool {
        !self.copies.is_empty()
    }
    pub fn before(&self) -> &Choice {
        &self.before
    }

    /// The motion in a few words, for a label beside the pointer.
    pub fn words(&self) -> String {
        use crate::look::fields::short;
        let metres = |v: f32| short(f64::from(v), 3);
        match self.motion {
            None => String::new(),
            Some(Motion::Shift(by)) => {
                let parts: Vec<String> = ["X", "Y", "Z"]
                    .iter()
                    .zip(by.to_array())
                    .filter(|(_, v)| v.abs() > 5e-4)
                    .map(|(name, v)| format!("{name} {}{}", if v > 0.0 { "+" } else { "\u{2212}" }, metres(v.abs())))
                    .collect();
                if parts.is_empty() { "0 m".into() } else { format!("{} m", parts.join("  ")) }
            }
            Some(Motion::Spin { angle, .. }) => format!("{}\u{b0}", short(f64::from(angle.to_degrees()), 1)),
            Some(Motion::Stretch { .. } | Motion::Grow { .. }) => match self.handles().sides {
                Some((frame, form)) => {
                    let [x, y, z] = (form.size() * frame.scale).to_array().map(metres);
                    format!("{x} \u{d7} {y} \u{d7} {z} m")
                }
                None => String::new(),
            },
        }
    }
}
