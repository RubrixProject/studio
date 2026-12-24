//! The world: looking around in it, choosing things with the pointer, and moving them.
//!
//! Whatever somebody does with the mouse is one [`Doing`], from the press to the release. While it lasts, the project
//! only shows a preview. The end of it makes one step, and Escape leaves everything as it was.

use crate::actions::{self, New};
use crate::camera::{Eye, Ray, View};
use crate::carry::Carry;
use crate::document::Choice;
use crate::gizmo::{AXES, EDGES, Grip, Handles, Steps, Tool};
use crate::look::widgets::{ROUND, context_menu};
use crate::look::{self, Icon, Look, font, mix, places, strong};
use crate::pick::Bounds;
use crate::stage::{Hit, Stage, Target};
use crate::work::{Dragged, Host, Place, Work};
use authoring::{Edit, Frame, Id, Parts, Record, Transform, Visual};
use egui::{
    Align2, Color32, CursorIcon, Key, Modifiers, MouseWheelUnit, Painter, PointerButton, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use glam::{Quat, Vec3};
use renderer::{Grid, Outline};
use std::collections::BTreeSet;

/// A press that has moved further than this is a drag.
const STILL: f32 = 4.0;
/// Radians for each point that the mouse moves.
const TURNING: f32 = 0.0032;
/// Seconds without a key before small steps become one step of the history.
const NUDGING: f64 = 0.7;

#[derive(Default)]
enum Doing {
    #[default]
    Nothing,
    /// A press that has closed a menu or ended something else does nothing here.
    Ignored,
    Pressed {
        at: Pos2,
        hit: Option<Hit>,
        target: Option<Target>,
    },
    Looking {
        moved: f32,
    },
    Panning {
        depth: f32,
    },
    Orbiting {
        about: Vec3,
        at: Pos2,
        moved: f32,
    },
    Moving(Box<Carry>),
    Nudging {
        carry: Box<Carry>,
        until: f64,
    },
    Marking {
        from: Pos2,
        before: Vec<Target>,
        found: BTreeSet<Id>,
    },
    /// The place where players begin.
    Flagging {
        offset: Vec2,
    },
}

/// On the way to another place.
struct Way {
    from: Eye,
    to: Eye,
    since: f64,
}
const WAY: f64 = 0.38;

/// What is known about the chosen things until something changes.
struct Held {
    key: (u64, u64, Option<Id>),
    at: Vec3,
    turn: Quat,
    sides: Option<(Frame, Bounds)>,
    even: bool,
}

/// The mouse and the keys in this frame.
struct Hand {
    at: Option<Pos2>,
    /// The pointer is on the world, and nothing lies above it.
    over: bool,
    moved: Vec2,
    pressed: [bool; 3],
    down: [bool; 3],
    double: bool,
    held: Modifiers,
    escape: bool,
    wheel: f32,
    seconds: f32,
}

/// Something that nobody sees in the game: a lamp or a camera.
struct Sign {
    target: Target,
    at: Pos2,
    icon: Icon,
    colour: Color32,
    /// Too far away for a picture. Many of them would hide the world, so only a dot is left.
    far: bool,
}

/// What outlines and grid depend on: the version of the project, the number of the choice, what lies under the pointer,
/// the scene or template, the colours, and how many pixels a point has.
type Marks = (u64, u64, Option<Target>, Option<Id>, bool, u32);

pub struct Viewport {
    pub eye: Eye,
    pub tool: Tool,
    pub rect: Rect,
    /// What the pointer is on, here or in a list.
    pub pointed: Option<Target>,
    doing: Doing,
    way: Option<Way>,
    /// How far the wheel still moves the eye, and where to.
    glide: (f32, Vec3),
    velocity: Vec3,
    /// Until then, the speed of flying is shown.
    speed_until: f64,
    lit: Option<Grip>,
    flag: bool,
    held: Option<Held>,
    marked: Option<Marks>,
    grid: Option<Grid>,
    placing: bool,
    /// Where the picture of a chosen camera is.
    pub inset: Option<(renderer::Camera, Rect)>,
}

impl Default for Viewport {
    fn default() -> Viewport {
        Viewport {
            eye: Eye::default(),
            tool: Tool::Move,
            rect: Rect::ZERO,
            pointed: None,
            doing: Doing::Nothing,
            way: None,
            glide: (0.0, Vec3::ZERO),
            velocity: Vec3::ZERO,
            speed_until: 0.0,
            lit: None,
            flag: false,
            held: None,
            marked: None,
            grid: None,
            placing: false,
            inset: None,
        }
    }
}

/// Draws the world into the whole place of this `ui`, and does what the mouse wants there.
pub fn show(ui: &mut Ui, work: &mut Work, host: &mut Host) {
    let mut view = std::mem::take(&mut work.view);
    view.frame(ui, work, host);
    work.view = view;
}

impl Viewport {
    fn view(&self) -> View {
        View { eye: self.eye, rect: self.rect }
    }
    pub fn aspect(&self) -> f32 {
        if self.rect.height() > 0.0 { self.rect.width() / self.rect.height() } else { 1.6 }
    }
    /// Is something under way that the keyboard must not disturb?
    pub fn is_busy(&self) -> bool {
        self.placing || !matches!(self.doing, Doing::Nothing | Doing::Ignored | Doing::Nudging { .. })
    }
    /// Is everything still, so that nobody has to draw another picture?
    pub fn rests(&self) -> bool {
        self.way.is_none() && self.glide.0 == 0.0 && self.velocity == Vec3::ZERO
    }

    /// Is there at once, without flying.
    pub fn jump(&mut self, eye: Eye) {
        (self.eye, self.way, self.glide.0) = (eye, None, 0.0);
        (self.held, self.marked, self.pointed) = (None, None, None);
    }
    pub fn fly_to(&mut self, eye: Eye, now: f64) {
        self.way = Some(Way { from: self.eye, to: eye, since: now });
        self.glide.0 = 0.0;
    }
    /// Shows what is chosen, or everything.
    pub fn focus(&mut self, work: &Work, now: f64, all: bool) {
        let (doc, stage) = (&work.doc, work.stage());
        let mut around = Bounds::NOTHING;
        if !all {
            for &target in &doc.choice().objects {
                around = around.with(stage.bounds(doc.editor(), target));
            }
        }
        if around.is_empty() {
            around = stage.whole();
        }
        if !around.is_empty() {
            let radius = (around.size().length() / 2.0).max(if all { 2.0 } else { 0.8 });
            self.fly_to(self.eye.framing(around.centre(), radius, self.aspect()), now);
        }
    }
    /// Looks along an axis at the place that was in the middle.
    pub fn look_along(&mut self, way: Vec3, now: f64) {
        let target = self.eye.target();
        let to = Eye::towards(target - way * self.eye.reach, target, self.eye.fov);
        // From above, north is up.
        let yaw = if way.y.abs() > 0.9 { 0.0 } else { to.yaw };
        self.fly_to(Eye { yaw, ..to }, now);
    }

    fn hand(&self, ui: &Ui, over: bool) -> Hand {
        let ppp = ui.ctx().pixels_per_point();
        ui.input(|i| {
            let all = [PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle];
            let wheel = |event: &egui::Event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => match unit {
                    MouseWheelUnit::Line => delta.y,
                    MouseWheelUnit::Point => delta.y / 60.0,
                    MouseWheelUnit::Page => delta.y * 5.0,
                },
                egui::Event::Zoom(factor) => (factor - 1.0) * 8.0,
                _ => 0.0,
            };
            Hand {
                at: i.pointer.latest_pos(),
                over,
                moved: i.pointer.motion().map_or(i.pointer.delta(), |by| by / ppp),
                pressed: all.map(|b| i.pointer.button_pressed(b)),
                down: all.map(|b| i.pointer.button_down(b)),
                double: i.pointer.button_double_clicked(PointerButton::Primary),
                held: i.modifiers,
                escape: i.key_pressed(Key::Escape),
                wheel: if over { i.events.iter().map(wheel).sum() } else { 0.0 },
                seconds: i.stable_dt.min(0.1),
            }
        })
    }

    fn frame(&mut self, ui: &mut Ui, work: &mut Work, host: &mut Host) {
        let rect = ui.max_rect();
        let look = Look::of(ui);
        self.rect = rect;
        let response = ui.interact(rect, egui::Id::unique("world"), Sense::click_and_drag());
        let hand = self.hand(ui, response.contains_pointer());
        if hand.over && hand.pressed != [false; 3] {
            work.active = Place::World;
            // Whoever clicks into the world has finished writing.
            ui.memory_mut(|m| m.stop_text_input());
        }
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(host.pictures.world, rect, uv, Color32::WHITE);

        self.travel(ui, work, host, &hand);
        let signs = self.signs(work, host);
        let handles = self.handles(work, host);
        self.act(ui, work, host, &hand, &signs, handles);
        self.place(ui, work, host, &hand);
        work.settle();
        self.mark(work, host, &look, ui.ctx().pixels_per_point());

        let painter = ui.painter_at(rect);
        self.paint(&painter, work, host, &look, &signs, &hand);
        self.cursor(ui, work, &hand);
        if response.secondary_clicked()
            && let Some(at) = hand.at
        {
            let (target, _) = self.below(work, &signs, at);
            if let Some(target) = target.filter(|t| !work.doc.choice().has(*t)) {
                work.choose(vec![target]);
            }
        }
        context_menu(&response, 236.0, |ui| crate::panels::menus::object(ui, work, host));
        if !self.rests() || matches!(self.doing, Doing::Looking { .. }) {
            ui.ctx().request_repaint();
        }
    }

    // ---------------------------------------------------------------------------------------------- looking around

    /// Wheel, flying and the way to another place.
    fn travel(&mut self, ui: &Ui, work: &Work, host: &mut Host, hand: &Hand) {
        if let Some(way) = &self.way {
            let t = ((host.now - way.since) / WAY) as f32;
            self.eye = way.from.on_the_way(&way.to, t);
            if t >= 1.0 {
                self.way = None;
            }
        }
        let looking = matches!(self.doing, Doing::Looking { .. });
        if hand.wheel != 0.0 {
            if looking {
                host.prefs.speed = (host.prefs.speed * 1.18f32.powf(hand.wheel)).clamp(0.2, 400.0);
                self.speed_until = host.now + 1.2;
            } else if let Some(at) = hand.at {
                let ray = self.view().ray(at);
                let place = self.surface(work, ray).unwrap_or_else(|| ray.at(self.eye.reach.min(60.0)));
                self.glide = (self.glide.0 + hand.wheel, place);
                self.way = None;
            }
        }
        if self.glide.0 != 0.0 {
            let part = 1.0 - (-hand.seconds * 20.0).exp();
            let step = if self.glide.0.abs() < 0.03 { self.glide.0 } else { self.glide.0 * part };
            self.eye.dolly(step, self.glide.1);
            self.glide.0 = if step == self.glide.0 { 0.0 } else { self.glide.0 - step };
        }
        let mut wanted = Vec3::ZERO;
        if looking {
            let down = |keys: [Key; 2]| f32::from(u8::from(ui.input(|i| keys.iter().any(|k| i.key_down(*k)))));
            wanted = Vec3::new(
                down([Key::D, Key::ArrowRight]) - down([Key::A, Key::ArrowLeft]),
                down([Key::E, Key::PageUp]) - down([Key::Q, Key::PageDown]),
                down([Key::W, Key::ArrowUp]) - down([Key::S, Key::ArrowDown]),
            );
            let times = if hand.held.shift { 4.0 } else { 1.0 } * if hand.held.ctrl { 0.25 } else { 1.0 };
            wanted = wanted.normalize_or_zero() * host.prefs.speed * times;
        }
        // Starts and stops softly, but at once.
        self.velocity += (wanted - self.velocity) * (1.0 - (-hand.seconds * 16.0).exp());
        if wanted == Vec3::ZERO && self.velocity.length() < 0.02 {
            self.velocity = Vec3::ZERO;
        }
        if self.velocity != Vec3::ZERO {
            self.eye.fly(self.velocity * hand.seconds);
            self.way = None;
        }
        if self.speed_until > host.now {
            ui.ctx().request_repaint_after_secs((self.speed_until - host.now) as f32);
        }
    }

    /// Where a ray meets something that can be seen.
    fn surface(&self, work: &Work, ray: Ray) -> Option<Vec3> {
        work.stage().ray(ray, |_| true).map(|hit| hit.point).or_else(|| ray.plane(Vec3::ZERO, Vec3::Y))
    }

    // --------------------------------------------------------------------------------------------------- choosing

    fn signs(&self, work: &Work, host: &Host) -> Vec<Sign> {
        if !host.prefs.signs {
            return Vec::new();
        }
        let view = self.view();
        let near = self.rect.shrink(6.0);
        let place = |at: Vec3| view.project(at).filter(|p| near.contains(*p) && view.depth(at) < 400.0);
        let mut signs = Vec::new();
        let lamps = work.stage().lamps().iter().filter_map(|(target, lamp)| {
            let most = lamp.light.iter().copied().fold(1e-3, f32::max);
            let [r, g, b] = lamp.light.map(|v| ((v / most).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
            let colour = mix(Color32::from_rgb(r, g, b), Color32::WHITE, 0.25);
            let at = Vec3::from(lamp.at);
            Some(Sign { target: *target, at: place(at)?, icon: Icon::Lamp, colour, far: view.depth(at) > 30.0 })
        });
        signs.extend(lamps.take(400));
        let eye = self.eye.at;
        let cameras = work.stage().cameras().iter().filter_map(|(target, camera)| {
            let at = Vec3::from(camera.eye);
            // Whoever stands inside a camera does not want to see it.
            let far = view.depth(at) > 120.0;
            let at = place(at).filter(|_| at.distance(eye) > 0.6)?;
            Some(Sign { target: *target, at, icon: Icon::Camera, colour: Look::INK.text, far })
        });
        signs.extend(cameras.take(400));
        signs
    }

    /// The start of the players, if it can be seen.
    fn start(&self, work: &Work, host: &Host) -> Option<(Vec3, Pos2)> {
        let Some(Record::Scene { spawn, .. }) = work.seen().and_then(|id| work.doc.record(id)) else { return None };
        let at = Vec3::from(*spawn);
        let place = self.view().project(at).filter(|p| self.rect.shrink(6.0).contains(*p));
        place.filter(|_| host.prefs.signs).map(|p| (at, p))
    }

    /// An instance counts as one thing, unless somebody already works inside of it.
    fn as_chosen(work: &Work, target: Target) -> Target {
        let inside = |last: Target| last.part.is_some() && last.object == target.object;
        if work.doc.choice().last().is_some_and(inside) { target } else { Target::object(target.object) }
    }

    /// What a click here would choose.
    fn below(&self, work: &Work, signs: &[Sign], at: Pos2) -> (Option<Target>, Option<Hit>) {
        let near = signs.iter().map(|s| (s, s.at.distance(at))).filter(|(s, d)| *d < if s.far { 6.0 } else { 11.0 });
        let sign = near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| s.target);
        let hit = work.stage().ray(self.view().ray(at), |t| work.is_reachable(t.object));
        match sign.filter(|t| work.is_reachable(t.object)) {
            Some(target) => (Some(Viewport::as_chosen(work, target)), None),
            None => (hit.map(|h| Viewport::as_chosen(work, h.target)), hit),
        }
    }

    /// The next thing behind the one that is chosen now.
    fn behind(&self, work: &Work, at: Pos2) -> Option<Target> {
        let ray = self.view().ray(at);
        let mut all: Vec<Target> = Vec::new();
        while all.len() < 24 {
            let wanted = |t: Target| work.is_reachable(t.object) && !all.contains(&Viewport::as_chosen(work, t));
            let Some(hit) = work.stage().ray(ray, wanted) else { break };
            all.push(Viewport::as_chosen(work, hit.target));
        }
        let now = work.doc.choice().last().and_then(|t| all.iter().position(|a| *a == t));
        all.get(now.map_or(0, |n| (n + 1) % all.len())).copied()
    }

    /// Everything inside a frame in the window.
    fn inside(&self, work: &Work, frame: Rect, whole: bool) -> BTreeSet<Id> {
        let view = self.view();
        let ways = [frame.left_top(), frame.right_top(), frame.right_bottom(), frame.left_bottom()];
        let ways = ways.map(|p| view.ray(p).way);
        let middle = view.ray(frame.center()).way;
        let planes: [(Vec3, f32); 4] = std::array::from_fn(|n| {
            let normal = ways[n].cross(ways[(n + 1) % 4]).normalize_or(Vec3::Y);
            let normal = if normal.dot(middle) < 0.0 { -normal } else { normal };
            (normal, normal.dot(view.eye.at))
        });
        let mut found = work.stage().between(&planes, whole);
        found.retain(|id| work.is_reachable(*id));
        found
    }

    // ------------------------------------------------------------------------------------------------ the handles

    fn handles(&mut self, work: &Work, host: &Host) -> Option<Handles> {
        if let Doing::Moving(carry) | Doing::Nudging { carry, .. } = &self.doing {
            return Some(carry.handles());
        }
        let (doc, stage) = (&work.doc, work.stage());
        let last = doc.choice().last()?;
        let key = (doc.version(), doc.chosen(), stage.of());
        if self.held.as_ref().is_none_or(|h| h.key != key) {
            self.held = look_at_chosen(doc.editor(), stage, &doc.choice().objects, last, key);
        }
        let held = self.held.as_ref()?;
        // Things grow along their own sides, whatever the other handles do.
        let own = host.prefs.own_axes || self.tool == Tool::Size;
        let axes = if own { held.turn } else { Quat::IDENTITY };
        Some(Handles { tool: self.tool, at: held.at, axes, sides: held.sides, even: held.even })
    }

    fn steps(host: &Host, held: Modifiers) -> Steps {
        // Ctrl means the opposite of what is set.
        if host.prefs.snap != held.ctrl {
            Steps { length: host.prefs.step, angle: host.prefs.angle }
        } else {
            Steps { length: 0.0, angle: 0.0 }
        }
    }

    // ------------------------------------------------------------------------------------------------ the gestures

    fn act(
        &mut self,
        ui: &Ui,
        work: &mut Work,
        host: &mut Host,
        hand: &Hand,
        signs: &[Sign],
        handles: Option<Handles>,
    ) {
        let [left, right, middle] = hand.down;
        let at = hand.at.unwrap_or(self.rect.center());
        let stop = hand.escape && !matches!(self.doing, Doing::Nothing | Doing::Ignored);
        if stop {
            // The key has done its work here.
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        host.hold = false;
        self.doing = match std::mem::take(&mut self.doing) {
            Doing::Nothing => self.begin(ui, work, host, hand, signs, handles),
            Doing::Ignored => {
                if left || right || middle {
                    Doing::Ignored
                } else {
                    Doing::Nothing
                }
            }
            Doing::Nudging { carry, until } => {
                if stop {
                    self.drop_it(work, &carry);
                    Doing::Nothing
                } else if host.now > until || hand.pressed != [false; 3] {
                    self.let_go(work, host, &carry);
                    self.begin(ui, work, host, hand, signs, handles)
                } else {
                    ui.ctx().request_repaint_after_secs((until - host.now) as f32 + 0.01);
                    self.nudge(ui, work, host, hand, Some((carry, until)), handles)
                }
            }
            Doing::Pressed { at: from, hit, target } => {
                if stop {
                    Doing::Ignored
                } else if !left {
                    self.click(work, hand, target, from);
                    Doing::Nothing
                } else if at.distance(from) > STILL {
                    self.drag(work, hand, from, hit, target, handles)
                } else {
                    Doing::Pressed { at: from, hit, target }
                }
            }
            Doing::Looking { moved } => {
                let moved = moved + hand.moved.length();
                // Before that, it can still become a click that opens a menu.
                if moved > STILL {
                    host.hold = true;
                    self.eye.look(hand.moved * TURNING * (self.eye.fov / 55.0));
                    self.way = None;
                }
                if right { Doing::Looking { moved } } else { Doing::Nothing }
            }
            Doing::Panning { depth } => {
                self.eye.pan(hand.moved, self.rect.height(), depth);
                if middle { Doing::Panning { depth } } else { Doing::Nothing }
            }
            Doing::Orbiting { about, at: from, moved } => {
                let moved = moved + hand.moved.length();
                if moved > STILL {
                    host.hold = true;
                    self.eye.orbit_around(about, hand.moved * TURNING * 1.6);
                    self.way = None;
                }
                if left {
                    Doing::Orbiting { about, at: from, moved }
                } else {
                    if moved <= STILL {
                        let target = self.behind(work, from);
                        self.click(work, &Hand { held: Modifiers::NONE, double: false, ..*hand }, target, from);
                    }
                    Doing::Nothing
                }
            }
            Doing::Moving(mut carry) => {
                if stop {
                    self.drop_it(work, &carry);
                    Doing::Ignored
                } else {
                    let grip = matches!(carry.grip_in_use(), Some(Grip::Side(..)));
                    // Alt copies while things move, and changes both sides while they grow.
                    let both = grip && hand.held.alt;
                    let steps = Viewport::steps(host, hand.held);
                    if carry.follow(work.stage(), &self.view(), at, steps, [both, hand.held.shift]) {
                        let edits = carry.edits(&work.doc);
                        let _ = work.doc.preview(edits);
                    }
                    if left {
                        Doing::Moving(carry)
                    } else {
                        // Without a motion it was a click, and it means what lies below. The middle covers exactly the
                        // place where people click, and a second click must not end in handles that the first one made.
                        let still = carry.motion.is_none_or(|m| m.is_nothing()) && !carry.is_copying();
                        let middle = matches!(carry.grip_in_use(), None | Some(Grip::Whole));
                        self.let_go(work, host, &carry);
                        if still && (middle || hand.double) {
                            let (target, _) = self.below(work, signs, at);
                            self.click(work, hand, target, at);
                        }
                        Doing::Nothing
                    }
                }
            }
            Doing::Marking { from, before, found: _ } => {
                let found = self.inside(work, Rect::from_two_pos(from, at), !hand.held.alt);
                if stop {
                    work.choose(before);
                    Doing::Ignored
                } else {
                    let mut objects = before.clone();
                    let new = found.iter().map(|id| Target::object(*id)).filter(|t| !before.contains(t));
                    objects.extend(new);
                    work.choose(objects);
                    if left { Doing::Marking { from, before, found } } else { Doing::Nothing }
                }
            }
            Doing::Flagging { offset } => self.flag(work, host, hand, at + offset, offset, stop),
        };
        if !matches!(self.doing, Doing::Nothing | Doing::Nudging { .. }) {
            self.pointed = None;
        }
    }

    /// Nothing is under way, so a press begins something.
    fn begin(
        &mut self,
        ui: &Ui,
        work: &mut Work,
        host: &mut Host,
        hand: &Hand,
        signs: &[Sign],
        handles: Option<Handles>,
    ) -> Doing {
        (self.lit, self.flag, self.pointed) = (None, false, work.explorer.hovered);
        let Some(at) = hand.at.filter(|_| hand.over) else {
            return self.nudge(ui, work, host, hand, None, handles);
        };
        let view = self.view();
        self.lit = handles.and_then(|h| h.hit(&view, at)).filter(|_| self.tool != Tool::Select);
        let start = self.start(work, host).filter(|(_, p)| p.distance(at) < 11.0);
        self.flag = self.lit.is_none() && start.is_some();
        let (target, hit) = if self.lit.is_none() && !self.flag { self.below(work, signs, at) } else { (None, None) };
        self.pointed = target;
        let [left, right, middle] = hand.pressed;
        if left || right || middle {
            if ui.ctx().any_popup_open() {
                return Doing::Ignored;
            }
            if self.way.take().is_some() {
                self.glide.0 = 0.0;
            }
        }
        if right {
            return Doing::Looking { moved: 0.0 };
        }
        if middle {
            let ray = view.ray(at);
            let place = self.surface(work, ray).unwrap_or(self.eye.target());
            return Doing::Panning { depth: view.depth(place).clamp(0.5, 2000.0) };
        }
        if !left {
            return self.nudge(ui, work, host, hand, None, handles);
        }
        if let (Some(grip), Some(handles)) = (self.lit, handles) {
            let (stage, doc) = work.both();
            let Some(mut carry) = Carry::grip(doc, stage, handles, grip, &view, at) else { return Doing::Ignored };
            if hand.held.alt && !matches!(grip, Grip::Side(..)) {
                carry.copy(&mut work.doc);
                work.settle();
            }
            return Doing::Moving(Box::new(carry));
        }
        if let Some((_, place)) = start.filter(|_| self.flag) {
            return Doing::Flagging { offset: place - at };
        }
        if hand.held.alt {
            // Around what is chosen, if it can be seen, or around what is below the pointer.
            let seen = |h: &Handles| view.project(h.at).is_some_and(|p| self.rect.contains(p));
            let about = handles.filter(seen).map(|h| h.at).or_else(|| self.surface(work, view.ray(at)));
            return Doing::Orbiting { about: about.unwrap_or(self.eye.target()), at, moved: 0.0 };
        }
        Doing::Pressed { at, hit, target }
    }

    fn click(&mut self, work: &mut Work, hand: &Hand, target: Option<Target>, at: Pos2) {
        if hand.double {
            // Into the instance, to the part below the pointer.
            let hit = work.stage().ray(self.view().ray(at), |t| work.is_reachable(t.object));
            if let Some(hit) = hit.filter(|h| h.target.part.is_some()) {
                work.choose(vec![hit.target]);
            }
            return;
        }
        match target {
            Some(target) if hand.held.ctrl || hand.held.shift => work.toggle(target),
            Some(target) => work.choose(vec![target]),
            None if hand.held.ctrl || hand.held.shift => {}
            None => work.doc.choose(Choice::default()),
        }
    }

    /// A press on the world itself has become a drag.
    fn drag(
        &mut self,
        work: &mut Work,
        hand: &Hand,
        from: Pos2,
        hit: Option<Hit>,
        target: Option<Target>,
        handles: Option<Handles>,
    ) -> Doing {
        let free = matches!(self.tool, Tool::Select | Tool::Move) && !hand.held.shift && !hand.held.ctrl;
        if free
            && let (Some(hit), Some(target), Some(handles)) = (hit, target, handles)
            && work.doc.choice().has(target)
        {
            let (stage, doc) = work.both();
            if let Some(carry) = Carry::slide(doc, stage, handles, hit.point, &self.view(), from) {
                return Doing::Moving(Box::new(carry));
            }
        }
        let more = hand.held.ctrl || hand.held.shift;
        let before = if more { work.doc.choice().objects.clone() } else { Vec::new() };
        Doing::Marking { from, before, found: BTreeSet::new() }
    }

    /// Makes one step of what somebody has moved.
    fn let_go(&mut self, work: &mut Work, host: &mut Host, carry: &Carry) {
        let edits = carry.edits(&work.doc);
        work.doc.cancel();
        let still = carry.motion.is_none_or(|m| m.is_nothing());
        if edits.is_empty() || still && !carry.is_copying() {
            work.settle();
            return;
        }
        match work.doc.apply(&carry.label, edits) {
            Ok(change) => work.took(&change, carry.before().clone(), carry.is_copying()),
            Err(why) => {
                work.doc.choose(carry.before().clone());
                host.complain(why);
            }
        }
        work.settle();
        self.held = None;
    }
    /// Leaves everything as it was.
    fn drop_it(&mut self, work: &mut Work, carry: &Carry) {
        work.doc.cancel();
        work.doc.choose(carry.before().clone());
        work.settle();
    }

    /// Ends what is under way, because something else begins.
    pub fn finish(&mut self, work: &mut Work, host: &mut Host) {
        match std::mem::take(&mut self.doing) {
            Doing::Nudging { carry, .. } => self.let_go(work, host, &carry),
            Doing::Moving(carry) => self.drop_it(work, &carry),
            Doing::Nothing | Doing::Ignored => {}
            _ => work.doc.cancel(),
        }
    }

    /// Arrow keys move what is chosen in small steps, along the axis that looks most like the arrow.
    fn nudge(
        &mut self,
        ui: &Ui,
        work: &mut Work,
        host: &mut Host,
        hand: &Hand,
        now: Option<(Box<Carry>, f64)>,
        handles: Option<Handles>,
    ) -> Doing {
        let rest = |now: Option<(Box<Carry>, f64)>| {
            now.map_or(Doing::Nothing, |(carry, until)| Doing::Nudging { carry, until })
        };
        let writing = ui.ctx().egui_wants_keyboard_input();
        if work.active != Place::World || writing || work.doc.choice().objects.is_empty() || ui.ctx().any_popup_open() {
            return rest(now);
        }
        let presses = |key: Key| {
            ui.input(|i| {
                let mine = |e: &&egui::Event| matches!(e, egui::Event::Key { key: k, pressed: true, .. } if *k == key);
                i.events.iter().filter(mine).count()
            }) as f32
        };
        let across = presses(Key::ArrowRight) - presses(Key::ArrowLeft);
        let along = presses(Key::ArrowUp) - presses(Key::ArrowDown);
        let up = presses(Key::PageUp) - presses(Key::PageDown);
        if (across, along, up) == (0.0, 0.0, 0.0) {
            return rest(now);
        }
        // The view looks along one of four ways over the ground.
        let quarter = (self.eye.yaw / std::f32::consts::FRAC_PI_2).round() * std::f32::consts::FRAC_PI_2;
        let turn = Quat::from_rotation_y(quarter);
        let step = if host.prefs.snap { host.prefs.step } else { 0.1 } * if hand.held.shift { 0.1 } else { 1.0 };
        let by = (turn * Vec3::new(across, 0.0, -along) + Vec3::Y * up) * step;
        let by = Vec3::from(by.to_array().map(|v| (v * 1e4).round() / 1e4));
        let carry = match now {
            Some((carry, _)) => Some(carry),
            None => {
                let (stage, doc) = work.both();
                handles.and_then(|h| Carry::nudge(doc, stage, h)).map(Box::new)
            }
        };
        let Some(mut carry) = carry else { return Doing::Nothing };
        let so_far = match carry.motion {
            Some(crate::gizmo::Motion::Shift(so_far)) => so_far,
            _ => Vec3::ZERO,
        };
        carry.motion = Some(crate::gizmo::Motion::Shift(so_far + by));
        let edits = carry.edits(&work.doc);
        let _ = work.doc.preview(edits);
        ui.ctx().request_repaint_after_secs(NUDGING as f32 + 0.01);
        Doing::Nudging { carry, until: host.now + NUDGING }
    }

    fn flag(&mut self, work: &mut Work, host: &mut Host, hand: &Hand, at: Pos2, offset: Vec2, stop: bool) -> Doing {
        let Some(scene) = work.seen().filter(|_| !stop) else {
            work.doc.cancel();
            return Doing::Ignored;
        };
        let place = work.stage().ray(self.view().ray(at), |_| true).map(|h| h.point);
        let place = place.or_else(|| self.view().ray(at).plane(Vec3::ZERO, Vec3::Y));
        let edits = place.map(|p| {
            let step = Viewport::steps(host, hand.held).length;
            let fit = |v: f32| if step > 0.0 { (v / step).round() * step } else { v };
            vec![Edit::Spawn { scene, position: actions::tidy(Vec3::new(fit(p.x), p.y, fit(p.z))) }]
        });
        let Some(edits) = edits else { return Doing::Flagging { offset } };
        if hand.down[0] {
            let _ = work.doc.preview(edits);
            return Doing::Flagging { offset };
        }
        work.apply(host, Some(("Move the start".into(), edits)));
        Doing::Nothing
    }

    // -------------------------------------------------------------------------------------- things from the library

    /// Something from the library lies below the pointer, and shows what it would look like here.
    fn place(&mut self, ui: &Ui, work: &mut Work, host: &mut Host, hand: &Hand) {
        let dragged = egui::DragAndDrop::payload::<Dragged>(ui.ctx()).filter(|d| **d != Dragged::Objects);
        let inside = hand.at.filter(|p| self.rect.contains(*p) && hand.over);
        let (Some(dragged), Some(at)) = (dragged, inside) else {
            if std::mem::take(&mut self.placing) {
                work.doc.cancel();
                work.settle();
            }
            return;
        };
        self.placing = true;
        self.pointed = None;
        let done = ui.input(|i| i.pointer.any_released());
        let edits = self.edits_for(work, host, hand, *dragged, at);
        let (label, edits) = edits.unwrap_or_default();
        if done {
            work.doc.cancel();
            egui::DragAndDrop::clear_payload(ui.ctx());
            self.placing = false;
            if !edits.is_empty() {
                let before = work.doc.choice().clone();
                match work.doc.apply(&label, edits) {
                    Ok(change) => work.took(&change, before, true),
                    Err(why) => host.complain(why),
                }
            }
            work.active = Place::World;
        } else if edits.is_empty() {
            work.doc.cancel();
        } else {
            let _ = work.doc.preview(edits);
        }
    }

    fn edits_for(
        &self,
        work: &mut Work,
        host: &Host,
        hand: &Hand,
        dragged: Dragged,
        at: Pos2,
    ) -> Option<(String, Vec<Edit>)> {
        // The preview must not lie on itself.
        work.doc.cancel();
        let ray = self.view().ray(at);
        let first_new = work.doc.project().next;
        let hit = work.stage().ray(ray, |t| t.object < first_new && work.is_reachable(t.object));
        let doc = &work.doc;
        match dragged {
            Dragged::New(new) => {
                let scene = work.stage().of()?;
                let (place, normal) = match hit.filter(|h| h.distance < 400.0) {
                    Some(hit) => (hit.point, if hit.normal.dot(ray.way) > 0.0 { -hit.normal } else { hit.normal }),
                    None => (ray.plane(Vec3::ZERO, Vec3::Y).unwrap_or(ray.at(12.0)), Vec3::Y),
                };
                let step = Viewport::steps(host, hand.held).length;
                let fit = |v: f32| if step > 0.0 { (v / step).round() * step } else { v };
                let position = if normal.y > 0.6 {
                    Vec3::new(fit(place.x), place.y + new.half_height(), fit(place.z))
                } else {
                    place + normal * 0.5
                };
                let transform = Transform { position: actions::tidy(position), ..Transform::default() };
                let edit = new.edit(doc, scene, None, transform);
                Some((format!("Add {}", new.name(doc)), vec![edit]))
            }
            Dragged::Material(material) => {
                let target = hit?.target;
                let old = actions::resolved(doc, target)?.parts.visual?;
                let visual = Some(Visual { material: Some(material), ..old });
                let edit = actions::set_parts(doc, target, Parts { visual, ..Parts::default() })?;
                Some((format!("Paint {} with {}", doc.name(target.source()), doc.name(material)), vec![edit]))
            }
            Dragged::Image(image) => {
                let target = hit?.target;
                let old = actions::resolved(doc, target)?.parts.visual?;
                let paint = authoring::Paint { texture: Some(image), ..Default::default() };
                let material = doc.project().next;
                let visual = Some(Visual { material: Some(material), ..old });
                let set = actions::set_parts(doc, target, Parts { visual, ..Parts::default() })?;
                let new = Edit::Material { id: Some(material), name: doc.name(image).to_owned(), paint };
                Some((format!("Put {} on {}", doc.name(image), doc.name(target.source())), vec![new, set]))
            }
            Dragged::Objects => None,
        }
    }

    /// A place in the middle of the picture where nothing else is yet.
    pub fn free_place(&self, work: &Work, host: &Host, new: New) -> Vec3 {
        let rect = if self.rect.is_positive() { self.rect } else { Rect::from_min_size(Pos2::ZERO, vec2(16.0, 9.0)) };
        let ray = View { eye: self.eye, rect }.ray(rect.center());
        let hit = work.stage().ray(ray, |_| true).filter(|h| h.distance < 80.0).map(|h| h.point);
        let place = hit.or_else(|| ray.plane(Vec3::ZERO, Vec3::Y).filter(|p| p.distance(ray.from) < 80.0));
        let mut place = place.unwrap_or_else(|| ray.at(self.eye.reach.min(10.0)));
        let step = if host.prefs.snap { host.prefs.step } else { 0.0 };
        if step > 0.0 {
            (place.x, place.z) = ((place.x / step).round() * step, (place.z / step).round() * step);
        }
        place.y += new.half_height();
        // Whoever adds three things wants to see three.
        let taken = |at: Vec3| {
            let children = work.seen().map_or(&[][..], |id| work.doc.editor().children(id));
            children.iter().any(|id| work.stage().frame(*id).is_some_and(|f| f.position.distance(at) < 0.05))
        };
        for _ in 0..64 {
            if !taken(place) {
                break;
            }
            place.x += step.max(1.0);
        }
        place
    }

    /// Lets the chosen things fall until something is below them.
    pub fn drop_plan(&self, work: &Work) -> Option<(String, Vec<Edit>)> {
        let (doc, stage) = (&work.doc, work.stage());
        let targets = actions::outermost(doc, &doc.choice().objects);
        let mut edits = Vec::new();
        for &target in targets.iter().filter(|t| t.part.is_none()) {
            let around = stage.bounds(doc.editor(), target);
            if around.is_empty() {
                continue;
            }
            let mut own = std::collections::HashSet::new();
            let mut next = vec![target.object];
            while let Some(id) = next.pop() {
                own.insert(id);
                next.extend(doc.editor().children(id));
            }
            let (low, high, middle) = (around.low, around.high, around.centre());
            let part = |a: f32, b: f32| a + (b - a) * 0.06;
            let places = [
                (middle.x, middle.z),
                (part(low.x, high.x), part(low.z, high.z)),
                (part(high.x, low.x), part(low.z, high.z)),
                (part(low.x, high.x), part(high.z, low.z)),
                (part(high.x, low.x), part(high.z, low.z)),
            ];
            let ground = places.iter().filter_map(|&(x, z)| {
                let ray = Ray { from: Vec3::new(x, high.y, z), way: Vec3::NEG_Y };
                stage.ray(ray, |t| !own.contains(&t.object)).map(|h| h.point.y)
            });
            let Some(ground) = ground.reduce(f32::max) else { continue };
            let by = ground - low.y;
            if by.abs() > 1e-4 {
                edits.push(Edit::Translate { ids: vec![target.object], offset: actions::tidy(Vec3::Y * by) });
            }
        }
        (!edits.is_empty()).then(|| (format!("Drop {}", actions::words(doc, &targets)), edits))
    }

    // ------------------------------------------------------------------------------------------------- the picture

    /// Outlines and the grid belong to the picture of the world.
    fn mark(&mut self, work: &mut Work, host: &Host, look: &Look, points: f32) {
        let pointed = self.pointed.filter(|t| !work.doc.choice().has(*t) && !self.placing);
        let (stage, doc) = work.both();
        let key = (doc.version(), doc.chosen(), pointed, stage.of(), look.dark, points.to_bits());
        if self.marked != Some(key) {
            self.marked = Some(key);
            let rgb = |c: Color32| assets::Srgb([c.r(), c.g(), c.b()]);
            let wide = |points_wide: f32| (points_wide * points).clamp(1.0, Outline::WIDEST);
            // Red on paper stands out from everything, also from a red roof.
            let (light, dark) = ([0xFF, 0xF6, 0xEA], [0x1A, 0x10, 0x0C]);
            let rim = assets::Srgb(light);
            let chosen = Outline { line: rgb(look::RED), rim, width: wide(2.0), behind: 0.32 };
            let quiet = Outline { line: rim, rim: assets::Srgb(dark), width: wide(1.25), behind: 0.7 };
            stage.mark(doc.editor(), &doc.choice().objects, pointed, [chosen, quiet]);
        }
        let grid = host.prefs.grid.then(|| Grid {
            height: 0.0,
            side: if host.prefs.step >= 0.25 { host.prefs.step } else { 0.5 },
            reach: 90.0,
            colour: assets::Srgb([0xF4, 0xEC, 0xE0]),
            strength: 0.17,
            axes: [AXES[0], AXES[2]].map(|c| assets::Srgb([c.r(), c.g(), c.b()])),
        });
        if stage.scene().guides.grid != grid || self.grid != grid {
            self.grid = grid;
            stage.set_grid(grid);
        }
    }

    fn cursor(&self, ui: &Ui, work: &Work, hand: &Hand) {
        let icon = match &self.doing {
            Doing::Looking { moved } if *moved > STILL => CursorIcon::None,
            Doing::Orbiting { moved, .. } if *moved > STILL => CursorIcon::None,
            Doing::Panning { .. } | Doing::Moving(_) | Doing::Flagging { .. } => CursorIcon::Grabbing,
            Doing::Marking { .. } => CursorIcon::Crosshair,
            Doing::Nothing if hand.over && (self.lit.is_some() || self.flag) => CursorIcon::Grab,
            Doing::Nothing if hand.over => {
                let free = matches!(self.tool, Tool::Select | Tool::Move);
                let on_chosen = self.pointed.is_some_and(|t| work.doc.choice().has(t));
                if free && on_chosen && !hand.held.any() { CursorIcon::Move } else { return }
            }
            _ => return,
        };
        ui.ctx().set_cursor_icon(icon);
    }

    fn paint(&mut self, painter: &Painter, work: &Work, host: &Host, look: &Look, signs: &[Sign], hand: &Hand) {
        let view = self.view();
        let choice = work.doc.choice();
        if host.prefs.solids {
            self.paint_solids(painter, work, &view, look);
        }
        self.inset = None;
        if let Some(camera) = choice.last().and_then(|t| work.stage().cameras().get(&t)) {
            self.paint_camera(painter, &view, camera, look, host);
        }
        if let Some(lamp) = choice.last().and_then(|t| work.stage().lamps().get(&t)) {
            ring(painter, &view, lamp.at.into(), lamp.reach, look.mark.gamma_multiply(0.7));
        }
        for sign in signs {
            let chosen = choice.has(Viewport::as_chosen(work, sign.target)) || choice.has(sign.target);
            let pointed = self.pointed.is_some_and(|t| t.object == sign.target.object);
            if sign.far && !chosen && !pointed {
                painter.circle_filled(sign.at, 4.0, Look::INK.panel.gamma_multiply(0.82));
                painter.circle_filled(sign.at, 2.2, sign.colour);
            } else {
                paint_sign(painter, sign.at, sign.icon, sign.colour, chosen, pointed, look);
            }
        }
        if let Some((_, at)) = self.start(work, host) {
            paint_sign(
                painter,
                at,
                Icon::Flag,
                Look::INK.live,
                matches!(self.doing, Doing::Flagging { .. }),
                self.flag,
                look,
            );
        }
        // The handles move with the thing, so they are asked again after the motion.
        let (moving, grip) = match &self.doing {
            Doing::Moving(carry) => (true, carry.grip_in_use()),
            _ => (false, self.lit),
        };
        let quiet = matches!(self.doing, Doing::Looking { .. } | Doing::Marking { .. }) || self.placing;
        if let Some(handles) = self.handles(work, host).filter(|_| !quiet)
            && (!moving || grip.is_some())
        {
            handles.paint(painter, &view, look, grip, moving);
            if places::are_watched() {
                handles
                    .places(&view)
                    .iter()
                    .for_each(|(name, at)| places::note(name, Rect::from_center_size(*at, vec2(6.0, 6.0))));
            }
        }
        match &self.doing {
            Doing::Marking { from, found, .. } => {
                if let Some(at) = hand.at {
                    let frame = Rect::from_two_pos(*from, at);
                    painter.rect_filled(frame, 0.0, look.mark.gamma_multiply(0.10));
                    let line = Stroke::new(1.0, look.mark);
                    if hand.held.alt {
                        let corners = [frame.left_top(), frame.right_top(), frame.right_bottom(), frame.left_bottom()];
                        let round: Vec<Pos2> = corners.into_iter().chain([corners[0]]).collect();
                        painter.extend(Shape::dashed_line(&round, line, 5.0, 4.0));
                    } else {
                        painter.rect_stroke(frame, 0.0, line, StrokeKind::Inside);
                    }
                    if !found.is_empty() {
                        bubble(painter, at + vec2(14.0, 16.0), &found.len().to_string(), look);
                    }
                }
            }
            Doing::Moving(carry) | Doing::Nudging { carry, .. } => {
                let words = carry.words();
                let place = match (&self.doing, hand.at) {
                    (Doing::Moving(_), Some(at)) => Some(at + vec2(16.0, 18.0)),
                    _ => view.project(carry.handles().at).map(|p| p + vec2(14.0, 14.0)),
                };
                if let Some(place) = place.filter(|_| !words.is_empty()) {
                    bubble(painter, place, &words, look);
                }
            }
            Doing::Looking { .. } if self.speed_until > host.now => {
                let speed = crate::look::fields::short(f64::from(host.prefs.speed), 1);
                bubble(painter, self.rect.center_top() + vec2(-40.0, 14.0), &format!("{speed} m/s"), look);
            }
            _ => {}
        }
        if work.stage().is_empty() && !self.placing {
            self.paint_empty(painter, work, look);
        }
    }

    fn paint_empty(&self, painter: &Painter, work: &Work, look: &Look) {
        let middle = self.rect.center();
        let (first, more) = if work.seen().is_none() {
            ("This project has no scene yet", "Add one with the menu Add, or with Ctrl K")
        } else {
            ("Nothing is here yet", "Drag a block from the library into the world, or press Ctrl K")
        };
        let sheet = Rect::from_center_size(middle, vec2(400.0, 132.0));
        painter.rect_filled(sheet, 4.0, look.sheet.gamma_multiply(0.92));
        let sign = Rect::from_center_size(pos2(middle.x, sheet.top() + 40.0), Vec2::splat(46.0));
        crate::brand::first_block(painter, sign, look.text);
        painter.text(pos2(middle.x, sheet.top() + 84.0), Align2::CENTER_CENTER, first, strong(14.0), look.text);
        painter.text(pos2(middle.x, sheet.top() + 106.0), Align2::CENTER_CENTER, more, font(12.5), look.soft);
    }

    /// What a chosen camera sees: lines in the world, and a small picture in the corner.
    fn paint_camera(
        &mut self,
        painter: &Painter,
        view: &View,
        camera: &level_format::Camera,
        look: &Look,
        host: &Host,
    ) {
        let (at, target) = (Vec3::from(camera.eye), Vec3::from(camera.target));
        let eye = Eye::towards(at, target, camera.fov);
        let stroke = Stroke::new(1.0, look.mark.gamma_multiply(0.8));
        let reach = (at.distance(target)).clamp(0.5, 6.0);
        let high = (camera.fov.to_radians() / 2.0).tan() * reach;
        let wide = high * 16.0 / 9.0;
        let corner = |x: f32, y: f32| at + eye.rotation() * Vec3::new(x * wide, y * high, -reach);
        let corners = [corner(-1.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0), corner(-1.0, -1.0)];
        for n in 0..4 {
            for (a, b) in [(at, corners[n]), (corners[n], corners[(n + 1) % 4])] {
                if let Some(line) = view.line(a, b) {
                    painter.line_segment(line, stroke);
                }
            }
        }
        if let Some(line) = view.line(at, target) {
            painter.extend(Shape::dashed_line(&line, stroke, 4.0, 4.0));
        }
        let Ok(shot) = scenes::authored::view(camera) else { return };
        let width = (self.rect.width() * 0.24).clamp(150.0, 320.0).round();
        let size = vec2(width, (width * 9.0 / 16.0).round());
        let frame = Rect::from_min_size(self.rect.right_bottom() - size - vec2(14.0, 14.0), size);
        let points = painter.ctx().pixels_per_point();
        let frame = Rect::from_min_size(
            pos2((frame.left() * points).round() / points, (frame.top() * points).round() / points),
            size,
        );
        self.inset = Some((shot, frame));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.rect_filled(frame.expand(1.0).with_min_y(frame.top() - 21.0), 2.0, look.sheet);
        painter.image(host.pictures.inset, frame, uv, Color32::WHITE);
        painter.text(frame.left_top() + vec2(7.0, -10.0), Align2::LEFT_CENTER, "What it sees", strong(11.5), look.soft);
    }

    /// The forms that players bump into, of what is chosen and of what is near.
    fn paint_solids(&self, painter: &Painter, work: &Work, view: &View, look: &Look) {
        let (doc, stage) = (&work.doc, work.stage());
        let mut near: Vec<(f32, Id)> = Vec::new();
        for piece in stage.pieces().filter(|p| p.target.part.is_none()) {
            let far = piece.pose.at.distance(self.eye.at);
            if far < 45.0 {
                near.push((far, piece.target.object));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.dedup_by_key(|(_, id)| *id);
        let chosen = doc.choice().objects.iter().map(|t| t.object);
        let ids: BTreeSet<Id> = chosen.take(200).chain(near.into_iter().take(260).map(|(_, id)| id)).collect();
        let stroke = Stroke::new(1.0, look.live.gamma_multiply(0.85));
        for id in ids {
            let Some(frame) = stage.frame(id) else { continue };
            let _ = doc.editor().placed(id, frame, &mut |placed| {
                if let Some(solid) = placed.solid() {
                    paint_solid(painter, view, &solid, stroke);
                }
                Ok(())
            });
        }
    }
}

/// Everything about the chosen things that the handles need.
fn look_at_chosen(
    editor: &authoring::Editor,
    stage: &Stage,
    chosen: &[Target],
    last: Target,
    key: (u64, u64, Option<Id>),
) -> Option<Held> {
    let frame = stage.target_frame(editor, last)?;
    let mut around = Bounds::NOTHING;
    for &target in chosen {
        around = around.with(stage.bounds(editor, target));
    }
    if let [one] = chosen {
        let (mut count, mut own) = (0, None);
        stage.each_piece(editor, *one, &mut |piece| {
            count += 1;
            if piece.target == *one {
                own = stage.form(piece.kind).map(|form| form.bounds());
            }
        });
        // Its own middle, unless that is somewhere else entirely.
        let room = around.size() * 0.2 + Vec3::splat(0.5);
        let inside = (frame.position.cmpge(around.low - room) & frame.position.cmple(around.high + room)).all();
        let at = if inside || around.is_empty() { frame.position } else { around.centre() };
        if let (1, Some(form)) = (count, own) {
            return Some(Held { key, at, turn: frame.rotation, sides: Some((frame, form)), even: false });
        }
        let sides = whole_box(around);
        return Some(Held { key, at, turn: frame.rotation, sides, even: true });
    }
    Some(Held { key, at: around.centre(), turn: frame.rotation, sides: whole_box(around), even: true })
}

/// A box along the axes of the world, for things that have no sides of their own.
fn whole_box(around: Bounds) -> Option<(Frame, Bounds)> {
    let half = around.size() / 2.0;
    let frame = Frame { position: around.centre(), ..Frame::from_transform(Transform::default()) };
    (!around.is_empty() && half.max_element() > 1e-3).then_some((frame, Bounds { low: -half, high: half }))
}

/// A few words on dark ground, beside the pointer.
pub fn bubble(painter: &Painter, at: Pos2, text: &str, look: &Look) {
    let words = painter.layout_no_wrap(text.to_owned(), strong(12.0), look.inverse_text);
    let rect = Rect::from_min_size(at, words.size() + vec2(12.0, 5.0));
    painter.rect_filled(rect, ROUND, look.inverse);
    painter.galley(rect.min + vec2(6.0, 2.5), words, look.inverse_text);
}

/// A dark plate, so that the world keeps its colours. It is the same on ink and on paper, because the world is.
fn paint_sign(painter: &Painter, at: Pos2, icon: Icon, ink: Color32, chosen: bool, pointed: bool, look: &Look) {
    let place = Rect::from_center_size(at, Vec2::splat(if chosen || pointed { 20.0 } else { 17.0 }));
    painter.rect_filled(place.expand(1.0), 3.0, Color32::from_black_alpha(60));
    painter.rect_filled(place, 3.0, Look::INK.panel.gamma_multiply(if chosen || pointed { 1.0 } else { 0.82 }));
    if chosen {
        painter.rect_stroke(place, 3.0, Stroke::new(2.0, look.mark), StrokeKind::Outside);
    }
    icon.paint_sized(painter, place, 13.0, ink);
}

/// How far a lamp reaches: a circle over the ground and one towards the eye.
fn ring(painter: &Painter, view: &View, at: Vec3, radius: f32, colour: Color32) {
    let forward = (at - view.eye.at).normalize_or(Vec3::Z);
    let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    for (a, b) in [(Vec3::X, Vec3::Z), (right, right.cross(forward))] {
        let points = (0..=48).map(|n| {
            let (sin, cos) = (n as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
            at + (a * cos + b * sin) * radius
        });
        let points: Vec<Vec3> = points.collect();
        for pair in points.windows(2) {
            if let Some(line) = view.line(pair[0], pair[1]) {
                painter.line_segment(line, Stroke::new(1.0, colour));
            }
        }
    }
}

fn paint_solid(painter: &Painter, view: &View, solid: &level_format::Solid, stroke: Stroke) {
    use level_format::Form;
    let level_format::Pose { at, rotation, scale } = solid.pose;
    let (at, turn, scale) = (Vec3::from(at), Quat::from_array(rotation), Vec3::from(scale));
    let place = |v: Vec3| at + turn * (scale * v);
    let line = |a: Vec3, b: Vec3| {
        if let Some(line) = view.line(place(a), place(b)) {
            painter.line_segment(line, stroke);
        }
    };
    let round = |y: f32, radius: f32| {
        let point = |n: usize| {
            let (sin, cos) = (n as f32 / 20.0 * std::f32::consts::TAU).sin_cos();
            Vec3::new(cos * radius, y, sin * radius)
        };
        (0..20).for_each(|n| line(point(n), point(n + 1)));
    };
    let arc = |side: Vec3, middle: f32, up: f32| {
        let point = |n: usize| {
            let (sin, cos) = (n as f32 / 10.0 * std::f32::consts::PI).sin_cos();
            side * cos * 0.5 + Vec3::Y * (middle + sin * 0.5 * up)
        };
        (0..10).for_each(|n| line(point(n), point(n + 1)));
    };
    let sides = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|v| v * 0.5);
    let upright = |low: f32, high: f32, top: f32| {
        sides.iter().for_each(|side| line(*side + Vec3::Y * low, *side * top + Vec3::Y * high));
    };
    match solid.form {
        Form::Ball => {
            round(0.0, 0.5);
            for side in [Vec3::X, Vec3::Z] {
                arc(side, 0.0, 1.0);
                arc(side, 0.0, -1.0);
            }
        }
        Form::Capsule => {
            round(-0.5, 0.5);
            round(0.5, 0.5);
            upright(-0.5, 0.5, 1.0);
            for side in [Vec3::X, Vec3::Z] {
                arc(side, 0.5, 1.0);
                arc(side, -0.5, -1.0);
            }
        }
        Form::Cylinder => {
            round(-0.5, 0.5);
            round(0.5, 0.5);
            upright(-0.5, 0.5, 1.0);
        }
        Form::Cone => {
            round(-0.5, 0.5);
            upright(-0.5, 0.5, 0.0);
        }
        Form::Block | Form::Plane | Form::Wedge => {
            let mut corners = Bounds { low: Vec3::splat(-0.5), high: Vec3::splat(0.5) }.corners();
            if solid.form == Form::Wedge {
                // Its front side has no height.
                corners.iter_mut().filter(|c| c.z > 0.0).for_each(|c| c.y = -0.5);
            }
            for (a, b) in EDGES {
                line(corners[a], corners[b]);
            }
        }
    }
}
