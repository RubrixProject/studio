//! Handles in the world: arrows to move something, rings to turn it, and squares on its sides to resize it. Here is
//! where they are, which one the pointer is on, and what a drag means. The viewport applies that to what is chosen.

use crate::camera::{Ray, View};
use crate::look::{Look, mix};
use crate::pick::Bounds;
use authoring::Frame;
use egui::{Color32, Painter, Pos2, Shape, Stroke, vec2};
use glam::{Quat, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Move,
    Turn,
    Size,
}

/// A part of the handles that somebody can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// Moves along one axis.
    Axis(usize),
    /// Moves along the two others.
    Plane(usize),
    /// Turns around an axis.
    Ring(usize),
    /// Moves one side of a box, the one with the larger numbers or the other one.
    Side(usize, bool),
    /// Everything at once: moves over whatever is below the pointer, or makes all sides larger.
    Whole,
}

/// Handles around a place.
#[derive(Clone, Copy, Debug)]
pub struct Handles {
    pub tool: Tool,
    pub at: Vec3,
    pub axes: Quat,
    /// The box around it: where it is, and how large it was before that.
    pub sides: Option<(Frame, Bounds)>,
    /// It has no axes of its own, for example because it consists of many things. So all sides grow together.
    pub even: bool,
}

/// Lengths in points, so that handles are the same size at any distance.
const REACH: f32 = 82.0;
const GAP: f32 = 13.0;
const NEAR: f32 = 7.0;
const SQUARE: [f32; 2] = [20.0, 34.0];

/// How a drag moves things.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Shift(Vec3),
    Spin {
        axis: Vec3,
        angle: f32,
    },
    /// One axis of the thing itself becomes longer, and its middle moves.
    Stretch {
        axis: usize,
        factor: f32,
        shift: Vec3,
    },
    /// All axes together, and one place stays where it is.
    Grow {
        factor: f32,
        about: Vec3,
    },
}

impl Motion {
    /// Where something is after it.
    pub fn on(self, frame: Frame, pivot: Vec3) -> Frame {
        let mut to = frame;
        match self {
            Motion::Shift(by) => to.position += by,
            Motion::Spin { axis, angle } => {
                let turn = Quat::from_axis_angle(axis, angle);
                to.position = pivot + turn * (frame.position - pivot);
                to.rotation = (turn * frame.rotation).normalize();
            }
            Motion::Stretch { axis, factor, shift } => {
                to.position += shift;
                to.scale[axis] *= factor;
            }
            Motion::Grow { factor, about } => {
                to.position = about + (frame.position - about) * factor;
                to.scale *= factor;
            }
        }
        to
    }
    pub fn is_nothing(self) -> bool {
        match self {
            Motion::Shift(by) => by == Vec3::ZERO,
            Motion::Spin { angle, .. } => angle == 0.0,
            Motion::Stretch { factor, .. } | Motion::Grow { factor, .. } => factor == 1.0,
        }
    }
}

/// Steps for whoever wants things to fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    /// In metres. Zero for no steps.
    pub length: f32,
    /// In degrees.
    pub angle: f32,
}

fn stepped(value: f32, step: f32) -> f32 {
    if step > 0.0 { (value / step).round() * step } else { value }
}

/// A drag of one handle, from the moment when somebody has taken it.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub handles: Handles,
    pub grip: Grip,
    start: Pos2,
    /// Along the axis, or the place on the plane.
    from: Vec3,
    last: f32,
    turned: f32,
}

fn unit(n: usize) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z][n % 3]
}

impl Handles {
    fn axis(&self, n: usize) -> Vec3 {
        self.axes * unit(n)
    }
    fn reach(&self, view: &View) -> f32 {
        view.metres(self.at) * REACH
    }
    /// An axis that points at the eye cannot be dragged sensibly.
    fn is_steep(&self, view: &View, axis: Vec3) -> bool {
        (self.at - view.eye.at).normalize_or(Vec3::Z).dot(axis).abs() > 0.985
    }
    /// A plane that is seen from its edge neither.
    fn is_flat(&self, view: &View, axis: Vec3) -> bool {
        (self.at - view.eye.at).normalize_or(Vec3::Z).dot(axis).abs() < 0.18
    }
    fn line(&self, view: &View, n: usize) -> Option<[Pos2; 2]> {
        let (axis, reach) = (self.axis(n), self.reach(view));
        if self.is_steep(view, axis) {
            return None;
        }
        view.line(self.at + axis * reach * (GAP / REACH), self.at + axis * reach)
    }
    /// The small square between two arrows, on the side towards the eye.
    fn square(&self, view: &View, n: usize) -> Option<[Pos2; 4]> {
        if self.is_flat(view, self.axis(n)) {
            return None;
        }
        let metres = view.metres(self.at);
        let (a, b) = (self.axis(n + 1), self.axis(n + 2));
        let corner = |x: f32, y: f32| view.project(self.at + (a * x + b * y) * metres);
        let [low, high] = SQUARE;
        Some([corner(low, low)?, corner(high, low)?, corner(high, high)?, corner(low, high)?])
    }
    /// The half of a ring that is closer to the eye.
    fn ring(&self, view: &View, n: usize) -> Vec<Pos2> {
        let axis = self.axis(n);
        let reach = self.reach(view) * 0.94;
        let to_eye = (view.eye.at - self.at).normalize_or(Vec3::Z);
        let across = axis.cross(to_eye).normalize_or(self.axis(n + 1));
        let front = across.cross(axis);
        let whole = axis.dot(to_eye).abs() > 0.985;
        let (from, to) = if whole { (0.0, 360.0f32) } else { (0.0, 180.0) };
        (0..=48)
            .filter_map(|k| {
                let (sin, cos) = (from + (to - from) * k as f32 / 48.0).to_radians().sin_cos();
                view.project(self.at + (across * cos + front * sin) * reach)
            })
            .collect()
    }
    fn side(&self, view: &View, n: usize, far: bool) -> Option<(Vec3, Pos2)> {
        let (frame, form) = self.sides?;
        let mut local = form.centre();
        local[n] = if far { form.high[n] } else { form.low[n] };
        let at = frame.position + frame.rotation * (frame.scale * local);
        // A little outside, so that nobody has to hit an edge.
        let out = frame.rotation * unit(n) * if far { 1.0 } else { -1.0 };
        let place = at + out * view.metres(at) * 13.0;
        Some((at, view.project(place)?))
    }

    /// Where to take each handle, by name. Tests and films work with these.
    pub fn places(&self, view: &View) -> Vec<(String, Pos2)> {
        let middle = view.project(self.at);
        let mut all: Vec<(Grip, String, Vec<Pos2>)> =
            vec![(Grip::Whole, "Middle".into(), middle.into_iter().collect())];
        for (n, name) in ["x", "y", "z"].into_iter().enumerate() {
            let along = self.line(view, n).map(|[a, b]| a + (b - a) * 0.8);
            let square = self.square(view, n).map(|q| q[0] + (q[2] - q[0]) * 0.5);
            all.push((Grip::Axis(n), format!("Arrow {name}"), along.into_iter().collect()));
            all.push((Grip::Plane(n), format!("Square {name}"), square.into_iter().collect()));
            // The middle of a ring lies between the eye and the thing, and there it is easy to turn.
            let mut ring = self.ring(view, n);
            let half = ring.len() / 2;
            ring.rotate_left(half);
            all.push((Grip::Ring(n), format!("Ring {name}"), ring));
            for (far, sign) in [(true, '+'), (false, '-')] {
                let side = self.side(view, n, far).map(|(_, at)| at);
                all.push((Grip::Side(n, far), format!("Side {name}{sign}"), side.into_iter().collect()));
            }
        }
        // Handles can hide each other.
        let free = |(grip, name, places): (Grip, String, Vec<Pos2>)| {
            let place = places.into_iter().find(|p| self.hit(view, *p) == Some(grip))?;
            Some((name, place))
        };
        all.into_iter().filter_map(free).collect()
    }

    /// The handle below the pointer.
    pub fn hit(&self, view: &View, pointer: Pos2) -> Option<Grip> {
        let close =
            |points: &[Pos2]| points.windows(2).map(|w| distance(pointer, w[0], w[1])).fold(f32::INFINITY, f32::min);
        let middle = view.project(self.at)?;
        match self.tool {
            Tool::Select => None,
            Tool::Move => {
                if middle.distance(pointer) < 9.0 {
                    return Some(Grip::Whole);
                }
                let arrows = (0..3).filter_map(|n| Some((n, close(&self.line(view, n)?))));
                let best = arrows.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < NEAR);
                if let Some((n, _)) = best {
                    return Some(Grip::Axis(n));
                }
                (0..3).find(|n| self.square(view, *n).is_some_and(|q| inside(pointer, &q))).map(Grip::Plane)
            }
            Tool::Turn => {
                let rings = (0..3).map(|n| (n, close(&self.ring(view, n))));
                rings.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < NEAR).map(|(n, _)| Grip::Ring(n))
            }
            Tool::Size => {
                if middle.distance(pointer) < 10.0 {
                    return Some(Grip::Whole);
                }
                let sides = (0..6).filter_map(|n| {
                    let (_, at) = self.side(view, n / 2, n % 2 == 0)?;
                    Some((Grip::Side(n / 2, n % 2 == 0), at.distance(pointer)))
                });
                sides.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < 9.0).map(|(grip, _)| grip)
            }
        }
    }

    pub fn paint(&self, painter: &Painter, view: &View, look: &Look, lit: Option<Grip>, held: bool) {
        let Some(middle) = view.project(self.at) else { return };
        // While somebody drags one handle, the others would only be in the way.
        let shown = |grip: Grip| !held || lit == Some(grip);
        let shade = Color32::from_black_alpha(90);
        let colour = |n: usize, grip: Grip| {
            let c = AXES[n];
            if lit == Some(grip) { mix(c, Color32::WHITE, 0.45) } else { c }
        };
        match self.tool {
            Tool::Select => {}
            Tool::Move => {
                for n in 0..3 {
                    let grip = Grip::Plane(n);
                    if let Some(square) = self.square(view, n).filter(|_| shown(grip)) {
                        let c = colour(n, grip);
                        let fill = c.gamma_multiply(if lit == Some(grip) { 0.75 } else { 0.38 });
                        painter.add(Shape::convex_polygon(square.to_vec(), fill, Stroke::new(1.0, c)));
                    }
                }
                let mut order = [0, 1, 2];
                order.sort_by(|a, b| {
                    let depth = |n: usize| view.depth(self.at + self.axis(n));
                    depth(*b).total_cmp(&depth(*a))
                });
                for n in order {
                    let grip = Grip::Axis(n);
                    let Some([a, b]) = self.line(view, n).filter(|_| shown(grip)) else { continue };
                    let c = colour(n, grip);
                    let way = (b - a).normalized();
                    let wide = if lit == Some(grip) { 3.0 } else { 2.0 };
                    painter.line_segment([a, b + way * 3.0], Stroke::new(wide + 2.0, shade));
                    painter.line_segment([a, b], Stroke::new(wide, c));
                    let across = vec2(-way.y, way.x) * 5.0;
                    let head = vec![b + way * 11.0, b + across, b - across];
                    painter.add(Shape::convex_polygon(head, c, Stroke::new(1.0, shade)));
                }
                if shown(Grip::Whole) {
                    let c = if lit == Some(Grip::Whole) { Color32::WHITE } else { Color32::from_gray(225) };
                    painter.circle(middle, 4.5, c, Stroke::new(1.5, look.mark));
                }
            }
            Tool::Turn => {
                for n in 0..3 {
                    let grip = Grip::Ring(n);
                    if shown(grip) {
                        let wide = if lit == Some(grip) { 3.0 } else { 2.0 };
                        let points = self.ring(view, n);
                        painter.add(Shape::line(points.clone(), Stroke::new(wide + 2.0, shade)));
                        painter.add(Shape::line(points, Stroke::new(wide, colour(n, grip))));
                    }
                }
                painter.circle_filled(middle, 2.5, look.mark);
            }
            Tool::Size => {
                if let Some((frame, form)) = self.sides {
                    let corners = form.corners().map(|c| frame.position + frame.rotation * (frame.scale * c));
                    for (a, b) in EDGES {
                        if let Some(line) = view.line(corners[a], corners[b]) {
                            painter.line_segment(line, Stroke::new(1.0, look.mark.gamma_multiply(0.7)));
                        }
                    }
                }
                for n in 0..6 {
                    let grip = Grip::Side(n / 2, n % 2 == 0);
                    let Some((foot, at)) = self.side(view, n / 2, n % 2 == 0).filter(|_| shown(grip)) else { continue };
                    let c = colour(n / 2, grip);
                    if let Some(foot) = view.project(foot) {
                        painter.line_segment([foot, at], Stroke::new(1.5, c));
                    }
                    let half = if lit == Some(grip) { 5.5 } else { 4.5 };
                    let square = egui::Rect::from_center_size(at, egui::Vec2::splat(half * 2.0));
                    painter.rect(square, 1.0, c, Stroke::new(1.0, shade), egui::StrokeKind::Outside);
                }
                if shown(Grip::Whole) {
                    let c = if lit == Some(Grip::Whole) { Color32::WHITE } else { Color32::from_gray(225) };
                    let square = egui::Rect::from_center_size(middle, egui::Vec2::splat(9.0));
                    painter.rect(square, 1.0, c, Stroke::new(1.5, look.mark), egui::StrokeKind::Outside);
                }
            }
        }
    }

    pub fn take(&self, grip: Grip, view: &View, pointer: Pos2) -> Drag {
        let mut drag = Drag { handles: *self, grip, start: pointer, from: self.at, last: 0.0, turned: 0.0 };
        let ray = view.ray(pointer);
        match grip {
            Grip::Axis(n) => drag.last = ray.along(self.at, self.axis(n)).unwrap_or(0.0),
            Grip::Side(n, far) => {
                if let (Some((at, _)), Some((frame, _))) = (self.side(view, n, far), self.sides) {
                    drag.from = at;
                    drag.last = ray.along(at, frame.rotation * unit(n)).unwrap_or(0.0);
                }
            }
            Grip::Plane(n) => drag.from = ray.plane(self.at, self.axis(n)).unwrap_or(self.at),
            Grip::Ring(n) => drag.last = self.angle(ray, n).unwrap_or(0.0),
            Grip::Whole => {}
        }
        drag
    }
    /// Where a ray meets the plane of a ring, as an angle.
    fn angle(&self, ray: Ray, n: usize) -> Option<f32> {
        let way = ray.plane(self.at, self.axis(n))? - self.at;
        Some(way.dot(self.axis(n + 2)).atan2(way.dot(self.axis(n + 1))))
    }
}

/// Between which corners of a box its edges are. The corners count through x first, then y, then z.
pub const EDGES: [(usize, usize); 12] =
    [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];

/// The three directions have the same colours in every theme, because they lie in the world.
pub const AXES: [Color32; 3] =
    [Color32::from_rgb(0xE8, 0x4C, 0x3B), Color32::from_rgb(0x74, 0xB8, 0x3E), Color32::from_rgb(0x3F, 0x86, 0xE8)];

fn distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (way, to) = (b - a, p - a);
    let t = if way.length_sq() > 0.0 { (to.dot(way) / way.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (to - way * t).length()
}

fn inside(p: Pos2, corners: &[Pos2]) -> bool {
    let side = |n: usize| {
        let (a, b) = (corners[n], corners[(n + 1) % corners.len()]);
        (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) > 0.0
    };
    (1..corners.len()).all(|n| side(n) == side(0))
}

impl Drag {
    /// What the drag means now. `both` moves two opposite sides at once, `even` keeps the proportions.
    pub fn motion(&mut self, view: &View, pointer: Pos2, steps: Steps, both: bool, even: bool) -> Option<Motion> {
        let ray = view.ray(pointer);
        let handles = self.handles;
        Some(match self.grip {
            Grip::Axis(n) => {
                let axis = handles.axis(n);
                let by = ray.along(handles.at, axis)? - self.last;
                // Along the world, things fit to its grid. Along their own axes, they go in steps.
                let along_world = handles.axes.angle_between(Quat::IDENTITY) < 1e-4;
                let by = if along_world && steps.length > 0.0 {
                    stepped(handles.at[n] + by, steps.length) - handles.at[n]
                } else {
                    stepped(by, steps.length)
                };
                Motion::Shift(axis * by)
            }
            Grip::Plane(n) => {
                let way = ray.plane(handles.at, handles.axis(n))? - self.from;
                let along_world = handles.axes.angle_between(Quat::IDENTITY) < 1e-4;
                let mut by = Vec3::ZERO;
                for k in [(n + 1) % 3, (n + 2) % 3] {
                    let axis = handles.axis(k);
                    let part = way.dot(axis);
                    let part = if along_world && steps.length > 0.0 {
                        stepped(handles.at[k] + part, steps.length) - handles.at[k]
                    } else {
                        stepped(part, steps.length)
                    };
                    by += axis * part;
                }
                Motion::Shift(by)
            }
            Grip::Ring(n) => {
                let axis = handles.axis(n);
                if handles.is_flat(view, axis) {
                    // The ring is only a line, so follow the pointer along it.
                    let to_eye = (view.eye.at - handles.at).normalize_or(Vec3::Z);
                    let middle = view.project(handles.at)?;
                    let along =
                        view.project(handles.at + axis.cross(to_eye) * view.metres(handles.at) * 10.0)? - middle;
                    self.turned = (pointer - self.start).dot(along.normalized()) / (REACH * 0.94);
                } else {
                    let now = handles.angle(ray, n)?;
                    let tau = std::f32::consts::TAU;
                    self.turned += (now - self.last + tau / 2.0).rem_euclid(tau) - tau / 2.0;
                    self.last = now;
                }
                Motion::Spin { axis, angle: stepped(self.turned.to_degrees(), steps.angle).to_radians() }
            }
            Grip::Side(n, far) => {
                let (frame, form) = handles.sides?;
                let axis = frame.rotation * unit(n);
                let mut by = ray.along(self.from, axis)? - self.last;
                if !far {
                    by = -by;
                }
                let old = form.size()[n] * frame.scale[n];
                let new = old + by * if both { 2.0 } else { 1.0 };
                let new = stepped(new, steps.length).max(if steps.length > 0.0 { steps.length } else { 0.01 });
                let factor = new / old.max(1e-6);
                // The other side stays where it is, or the middle does.
                let fixed = if both {
                    form.centre()[n]
                } else if far {
                    form.low[n]
                } else {
                    form.high[n]
                };
                if even || handles.even {
                    let mut about = form.centre();
                    about[n] = fixed;
                    let about = frame.position + frame.rotation * (frame.scale * about);
                    return Some(Motion::Grow { factor, about });
                }
                let shift = axis * fixed * frame.scale[n] * (1.0 - factor);
                Motion::Stretch { axis: n, factor, shift }
            }
            Grip::Whole => {
                let by = (pointer - self.start).dot(vec2(1.0, -1.0)) / 160.0;
                let factor = 2f32.powf(by);
                let factor = if steps.length > 0.0 { stepped(factor, 0.1).max(0.1) } else { factor };
                Motion::Grow { factor, about: handles.at }
            }
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::camera::Eye;
    use egui::{Rect, pos2};

    const NO_STEPS: Steps = Steps { length: 0.0, angle: 0.0 };

    fn view(scale: f32) -> View {
        let eye = Eye::towards(Vec3::new(6.0, 5.0, 9.0), Vec3::new(0.0, 1.0, 0.0), 55.0);
        View { eye, rect: Rect::from_min_size(pos2(200.0, 40.0), vec2(1000.0, 600.0) / scale) }
    }
    fn handles(tool: Tool) -> Handles {
        Handles { tool, at: Vec3::new(0.0, 1.0, 0.0), axes: Quat::IDENTITY, sides: None, even: false }
    }

    #[test]
    fn an_arrow_moves_along_its_axis_and_nowhere_else() {
        for scale in [1.0, 1.5, 2.0] {
            let view = view(scale);
            let handles = handles(Tool::Move);
            for n in 0..3 {
                let [a, b] = handles.line(&view, n).unwrap();
                let middle = a + (b - a) * 0.7;
                assert_eq!(handles.hit(&view, middle), Some(Grip::Axis(n)));
                let mut drag = handles.take(Grip::Axis(n), &view, middle);
                // The handle follows the pointer: twice as far along the line on the screen is there.
                let to = view.project(view_point(&view, &handles, middle, n) + unit(n) * 2.0).unwrap();
                let Motion::Shift(by) = drag.motion(&view, to, NO_STEPS, false, false).unwrap() else { panic!() };
                assert!((by - unit(n) * 2.0).length() < 0.02, "{by}");
                // Next to the line it is the same, and with steps it lands on the grid.
                let steps = Steps { length: 0.5, angle: 15.0 };
                let near = to + vec2(3.0, 2.0);
                let Motion::Shift(by) = drag.motion(&view, near, steps, false, false).unwrap() else { panic!() };
                assert!((by - unit(n) * 2.0).length() < 1e-5, "{by}");
            }
            assert_eq!(handles.hit(&view, view.project(handles.at).unwrap()), Some(Grip::Whole));
            assert_eq!(handles.hit(&view, pos2(210.0, 50.0)), None);
        }
    }
    fn view_point(view: &View, handles: &Handles, at: Pos2, n: usize) -> Vec3 {
        handles.at + unit(n) * view.ray(at).along(handles.at, unit(n)).unwrap()
    }

    #[test]
    fn a_ring_turns_more_than_once_around() {
        let view = view(1.0);
        let handles = handles(Tool::Turn);
        let ring = handles.ring(&view, 1);
        let start = ring[24];
        assert_eq!(handles.hit(&view, start), Some(Grip::Ring(1)));
        let mut drag = handles.take(Grip::Ring(1), &view, start);
        let first = handles.angle(view.ray(start), 1).unwrap();
        let mut motion = None;
        for step in 0..=50 {
            let angle = first + (step as f32 * 10.0).to_radians();
            // Angles go from the axis behind this one to the next.
            let way = unit(2) * angle.cos() + unit(0) * angle.sin();
            let at = view.project(handles.at + way * 1.3).unwrap();
            motion = drag.motion(&view, at, NO_STEPS, false, false);
        }
        let Some(Motion::Spin { axis, angle }) = motion else { panic!() };
        assert_eq!(axis, Vec3::Y);
        assert!((angle.to_degrees() - 500.0).abs() < 0.5, "{}", angle.to_degrees());
        let end = drag.motion(&view, start, Steps { length: 0.0, angle: 45.0 }, false, false).unwrap();
        let Motion::Spin { angle, .. } = end else { panic!() };
        assert!((angle.to_degrees() / 45.0).fract().abs() < 1e-3);
    }

    #[test]
    fn the_other_side_stays_when_one_is_moved() {
        let view = view(1.0);
        let frame = Frame {
            position: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::from_rotation_y(0.4),
            scale: Vec3::new(3.0, 1.0, 2.0),
        };
        let form = Bounds { low: Vec3::new(-0.5, -0.5, -0.5), high: Vec3::new(0.5, 0.5, 0.7) };
        let handles = Handles { sides: Some((frame, form)), axes: frame.rotation, ..handles(Tool::Size) };
        let place = |frame: Frame, local: Vec3| frame.position + frame.rotation * (frame.scale * local);
        for n in 0..3 {
            for far in [true, false] {
                let (at, _) = handles.side(&view, n, far).unwrap();
                let pointer = view.project(at).unwrap();
                let mut drag = handles.take(Grip::Side(n, far), &view, pointer);
                let out = frame.rotation * unit(n) * if far { 1.0 } else { -1.0 };
                let to = view.project(at + out * 0.8).unwrap();
                let motion = drag.motion(&view, to, NO_STEPS, false, false).unwrap();
                let new = motion.on(frame, handles.at);
                let mut fixed = form.centre();
                fixed[n] = if far { form.low[n] } else { form.high[n] };
                assert!(place(new, fixed).distance(place(frame, fixed)) < 1e-3, "{n} {far}");
                let size = form.size() * new.scale;
                assert!((size[n] - form.size()[n] * frame.scale[n] - 0.8).abs() < 0.01, "{n} {far}: {size}");
                let whole = drag.motion(&view, to, NO_STEPS, false, true).unwrap().on(frame, handles.at);
                assert!(place(whole, fixed).distance(place(frame, fixed)) < 1e-3, "{n} {far}");
                assert!((whole.scale / frame.scale).max_element() - (whole.scale / frame.scale).min_element() < 1e-4);
                // Nothing becomes smaller than nothing, and with steps the size is a round number.
                let inside = view.project(at - out * 9.0).unwrap();
                let Some(Motion::Stretch { factor, .. }) = drag.motion(&view, inside, NO_STEPS, false, false) else {
                    panic!()
                };
                assert!(factor > 0.0);
                let steps = Steps { length: 0.25, angle: 0.0 };
                let new = drag.motion(&view, to, steps, true, false).unwrap().on(frame, handles.at);
                assert!(((form.size() * new.scale)[n] / 0.25).fract().abs() < 1e-3);
            }
        }
    }
}
