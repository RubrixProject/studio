//! Where somebody is in the world while they build it, and what lies where in the picture.

use egui::{Pos2, Rect, Vec2, pos2};
use glam::{EulerRot, Quat, Vec3};
use renderer::{Camera, Position};
use serde::{Deserialize, Serialize};

/// Nothing closer than this is drawn.
pub const NEAR: f32 = 0.05;
const STEEPEST: f32 = 1.553;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "[f32; 7]", into = "[f32; 7]")]
pub struct Eye {
    pub at: Vec3,
    /// Around y. Zero looks along -z, a positive angle turns to the left.
    pub yaw: f32,
    pub pitch: f32,
    /// How far away the place is that one looks at and turns around.
    pub reach: f32,
    /// From the lower to the upper edge, in degrees.
    pub fov: f32,
}

impl From<[f32; 7]> for Eye {
    fn from([x, y, z, yaw, pitch, reach, fov]: [f32; 7]) -> Eye {
        let fair = |v: f32, least: f32, most: f32| if v.is_finite() { v.clamp(least, most) } else { least };
        Eye {
            at: Vec3::new(x, y, z).clamp(Vec3::splat(-1e6), Vec3::splat(1e6)),
            yaw: fair(yaw, 0.0, std::f32::consts::TAU),
            pitch: fair(pitch, -STEEPEST, STEEPEST),
            reach: fair(reach, 0.5, 20_000.0),
            fov: fair(fov, 5.0, 150.0),
        }
    }
}
impl From<Eye> for [f32; 7] {
    fn from(Eye { at, yaw, pitch, reach, fov }: Eye) -> Self {
        [at.x, at.y, at.z, yaw, pitch, reach, fov]
    }
}

impl Default for Eye {
    fn default() -> Eye {
        Eye::towards(Vec3::new(9.0, 7.0, 13.0), Vec3::ZERO, 55.0)
    }
}

impl Eye {
    pub fn towards(at: Vec3, target: Vec3, fov: f32) -> Eye {
        let way = target - at;
        let forward = way.normalize_or(Vec3::NEG_Z);
        let pitch = forward.y.clamp(-1.0, 1.0).asin().clamp(-STEEPEST, STEEPEST);
        let yaw = (-forward.x).atan2(-forward.z).rem_euclid(std::f32::consts::TAU);
        Eye { at, yaw, pitch, reach: way.length().max(0.5), fov }
    }
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
    pub fn forward(&self) -> Vec3 {
        self.rotation() * Vec3::NEG_Z
    }
    pub fn target(&self) -> Vec3 {
        self.at + self.forward() * self.reach
    }
    /// Turns the head.
    pub fn look(&mut self, by: Vec2) {
        self.yaw = (self.yaw - by.x).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - by.y).clamp(-STEEPEST, STEEPEST);
    }
    /// Walks around the target and keeps looking at it.
    pub fn orbit(&mut self, by: Vec2) {
        let target = self.target();
        self.look(by);
        self.at = target - self.forward() * self.reach;
    }
    /// Walks around any place, which stays where it is in the picture.
    pub fn orbit_around(&mut self, place: Vec3, by: Vec2) {
        let before = self.rotation();
        self.look(by);
        self.at = place + self.rotation() * before.conjugate() * (self.at - place);
    }
    /// Moves sideways, so that whatever is `depth` metres away stays below the pointer.
    pub fn pan(&mut self, by: Vec2, height: f32, depth: f32) {
        let metres = 2.0 * (self.fov.to_radians() / 2.0).tan() * depth / height.max(1.0);
        self.at += self.rotation() * Vec3::new(-by.x, by.y, 0.0) * metres;
    }
    /// Goes closer to a place, or away from it. Each step is a part of the way, so one never arrives.
    pub fn dolly(&mut self, steps: f32, towards: Vec3) {
        let way = towards - self.at;
        let part = 1.0 - 0.86f32.powf(steps);
        let by = way * part;
        // Close to a wall, one goes on slowly instead of standing still.
        let least = 0.04 * steps.abs();
        self.at += if by.length() < least { way.normalize_or(self.forward()) * least * steps.signum() } else { by };
        self.reach = (self.reach - by.length() * steps.signum()).clamp(0.5, 5000.0);
    }
    /// Flies: right, up and forward, in metres.
    pub fn fly(&mut self, by: Vec3) {
        self.at += self.rotation() * Vec3::new(by.x, 0.0, -by.z) + Vec3::Y * by.y;
    }
    /// The same direction, but this ball fills the picture.
    pub fn framing(&self, centre: Vec3, radius: f32, aspect: f32) -> Eye {
        let half = (self.fov.to_radians() / 2.0).tan();
        let narrow = half * aspect.min(1.0);
        let reach = (radius.max(0.15) * 1.25 / narrow.atan().sin()).clamp(0.6, 20_000.0);
        Eye { at: centre - self.forward() * reach, reach, ..*self }
    }
    /// On the way from here to there, `t` from 0 to 1.
    pub fn on_the_way(&self, to: &Eye, t: f32) -> Eye {
        // Quick at first and gentle at the end.
        let t = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
        let turn = (to.yaw - self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        Eye {
            at: self.at.lerp(to.at, t),
            yaw: self.yaw + turn * t,
            pitch: self.pitch + (to.pitch - self.pitch) * t,
            reach: self.reach + (to.reach - self.reach) * t,
            fov: self.fov + (to.fov - self.fov) * t,
        }
    }
    pub fn camera(&self) -> Option<Camera> {
        let camera = Camera::new(Position::near(self.at)?);
        Some(Camera { rotation: self.rotation(), field_of_view: self.fov.to_radians(), near: NEAR, ..camera })
    }
}

/// A way through the world. `way` has the length 1.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub from: Vec3,
    pub way: Vec3,
}

impl Ray {
    pub fn at(&self, distance: f32) -> Vec3 {
        self.from + self.way * distance
    }
    /// Where it meets a plane, if that is in front of it.
    pub fn plane(&self, through: Vec3, normal: Vec3) -> Option<Vec3> {
        let steep = self.way.dot(normal);
        if steep.abs() < 1e-4 {
            return None;
        }
        let distance = (through - self.from).dot(normal) / steep;
        (distance > 0.0 && distance < 100_000.0).then(|| self.at(distance))
    }
    /// How far along a line the place is that comes closest to this ray.
    pub fn along(&self, through: Vec3, axis: Vec3) -> Option<f32> {
        let between = through - self.from;
        let b = axis.dot(self.way);
        let bottom = 1.0 - b * b;
        (bottom > 1e-5).then(|| (b * self.way.dot(between) - axis.dot(between)) / bottom)
    }
}

/// An eye and the part of the window that shows what it sees.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub eye: Eye,
    pub rect: Rect,
}

impl View {
    /// Half the height of the picture in points, for something one metre high in a distance of one metre.
    fn lens(&self) -> f32 {
        self.rect.height() / 2.0 / (self.eye.fov.to_radians() / 2.0).tan()
    }
    /// A place as the eye has it before itself: x to the right, y up, and z behind it.
    fn before_eye(&self, point: Vec3) -> Vec3 {
        self.eye.rotation().conjugate() * (point - self.eye.at)
    }
    fn in_picture(&self, v: Vec3) -> Pos2 {
        let lens = self.lens() / -v.z;
        pos2(self.rect.center().x + v.x * lens, self.rect.center().y - v.y * lens)
    }
    /// Where a place is in the window, if it is in front of the eye.
    pub fn project(&self, point: Vec3) -> Option<Pos2> {
        let v = self.before_eye(point);
        (v.z < -NEAR).then(|| self.in_picture(v))
    }
    /// A line, without the part behind the eye.
    pub fn line(&self, a: Vec3, b: Vec3) -> Option<[Pos2; 2]> {
        let (mut a, mut b) = (self.before_eye(a), self.before_eye(b));
        if a.z > -NEAR && b.z > -NEAR {
            return None;
        }
        let cut = |from: Vec3, to: Vec3| from + (to - from) * ((-NEAR - from.z) / (to.z - from.z));
        if a.z > -NEAR {
            a = cut(a, b);
        } else if b.z > -NEAR {
            b = cut(b, a);
        }
        Some([self.in_picture(a), self.in_picture(b)])
    }
    pub fn ray(&self, at: Pos2) -> Ray {
        let lens = self.lens();
        let v = at - self.rect.center();
        let way = self.eye.rotation() * Vec3::new(v.x / lens, -v.y / lens, -1.0).normalize();
        Ray { from: self.eye.at, way }
    }
    pub fn depth(&self, point: Vec3) -> f32 {
        -self.before_eye(point).z
    }
    /// How many metres one point of the window covers at this place.
    pub fn metres(&self, point: Vec3) -> f32 {
        self.depth(point).max(NEAR) / self.lens()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn view() -> View {
        let eye = Eye::towards(Vec3::new(3.0, 5.0, 8.0), Vec3::new(1.0, 1.0, -2.0), 55.0);
        View { eye, rect: Rect::from_min_size(pos2(120.0, 60.0), egui::vec2(900.0, 500.0)) }
    }

    #[test]
    fn a_ray_leads_back_to_where_it_came_from() {
        let view = view();
        assert!(view.project(view.eye.target()).unwrap().distance(view.rect.center()) < 0.01);
        for at in [pos2(130.0, 70.0), pos2(500.0, 200.0), pos2(1000.0, 550.0)] {
            let ray = view.ray(at);
            for distance in [0.3, 7.0, 4000.0] {
                assert!(view.project(ray.at(distance)).unwrap().distance(at) < 0.05);
            }
        }
        assert!(view.project(view.eye.at - view.eye.forward()).is_none());
        // Up is up, and right is right.
        let target = view.eye.target();
        assert!(view.project(target + Vec3::Y).unwrap().y < view.rect.center().y);
        assert!(view.project(target + view.eye.rotation() * Vec3::X).unwrap().x > view.rect.center().x);
        assert!((view.metres(target) * 10.0 - 10.0 * view.eye.reach / view.lens()).abs() < 1e-4);
    }

    #[test]
    fn moving_the_eye_keeps_what_it_should() {
        let mut eye = view().eye;
        let target = eye.target();
        eye.orbit(egui::vec2(0.7, -0.2));
        assert!(eye.target().distance(target) < 1e-4);
        // What is below the pointer stays there.
        let before = View { eye, ..view() };
        let point = before.ray(pos2(300.0, 200.0)).at(9.0);
        let depth = before.depth(point);
        let mut after = before;
        after.eye.pan(egui::vec2(40.0, -25.0), before.rect.height(), depth);
        let moved = after.project(point).unwrap() - before.project(point).unwrap();
        assert!((moved - egui::vec2(40.0, -25.0)).length() < 0.05, "{moved:?}");
        after.eye.dolly(2.0, point);
        assert!(after.project(point).unwrap().distance(pos2(340.0, 175.0)) < 0.05);
        // A ball that shall fill the picture is inside of it completely.
        let whole = View { eye: before.eye.framing(point, 3.0, before.rect.aspect_ratio()), ..before };
        for side in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_ONE.normalize()] {
            assert!(whole.rect.contains(whole.project(point + side * 3.0).unwrap()));
        }
    }

    #[test]
    fn a_ray_finds_places_on_lines_and_planes() {
        let ray = Ray { from: Vec3::new(0.0, 10.0, 0.0), way: Vec3::new(3.0, -4.0, 0.0).normalize() };
        assert!(ray.plane(Vec3::ZERO, Vec3::Y).unwrap().distance(Vec3::new(7.5, 0.0, 0.0)) < 1e-4);
        assert!(ray.plane(Vec3::new(0.0, 20.0, 0.0), Vec3::Y).is_none());
        let along = ray.along(Vec3::new(2.0, 0.0, 1.0), Vec3::X).unwrap();
        let closest = Vec3::new(2.0 + along, 0.0, 1.0);
        // A little to the left or to the right is further away.
        let distance = |p: Vec3| (p - ray.from).cross(ray.way).length();
        assert!(distance(closest) < distance(closest + Vec3::X * 0.01));
        assert!(distance(closest) < distance(closest - Vec3::X * 0.01));
        assert!(ray.along(Vec3::ZERO, ray.way).is_none());
    }
}
