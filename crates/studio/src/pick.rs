//! Finds out what lies below the pointer. The processor does that with boxes in a tree and the triangles of the finest
//! level, so the answer is there in the same frame, is exact, and needs nothing back from the card.

use crate::camera::Ray;
use glam::{Quat, Vec3};
use std::collections::BTreeSet;

/// One divided by a direction. Never infinite, because zero times infinity is no number.
fn inverse(way: Vec3) -> Vec3 {
    Vec3::select(way.abs().cmplt(Vec3::splat(1e-15)), Vec3::splat(1e15), way.recip())
}

/// Two corners. Nothing is in a box whose first corner is the larger one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub low: Vec3,
    pub high: Vec3,
}

impl Bounds {
    pub const NOTHING: Bounds = Bounds { low: Vec3::INFINITY, high: Vec3::NEG_INFINITY };

    pub fn of(points: impl IntoIterator<Item = Vec3>) -> Bounds {
        points.into_iter().fold(Bounds::NOTHING, |b, p| Bounds { low: b.low.min(p), high: b.high.max(p) })
    }
    pub fn with(self, other: Bounds) -> Bounds {
        Bounds { low: self.low.min(other.low), high: self.high.max(other.high) }
    }
    pub fn is_empty(&self) -> bool {
        self.low.x > self.high.x
    }
    pub fn centre(&self) -> Vec3 {
        (self.low + self.high) / 2.0
    }
    pub fn size(&self) -> Vec3 {
        (self.high - self.low).max(Vec3::ZERO)
    }
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|n| {
            let pick = |bit: usize, low: f32, high: f32| if n & bit == 0 { low } else { high };
            Vec3::new(
                pick(1, self.low.x, self.high.x),
                pick(2, self.low.y, self.high.y),
                pick(4, self.low.z, self.high.z),
            )
        })
    }
    /// Where a ray enters it, if that is closer than `limit`.
    fn enter(&self, from: Vec3, inverse: Vec3, limit: f32) -> Option<f32> {
        let (a, b) = ((self.low - from) * inverse, (self.high - from) * inverse);
        let (near, far) = (a.min(b).max_element().max(0.0), a.max(b).min_element());
        (near <= far && near < limit && !self.is_empty()).then_some(near)
    }
    /// On which side of the planes is it? Nothing if it is completely outside of one, else whether it is inside of all.
    fn beside(&self, planes: &[(Vec3, f32)]) -> Option<bool> {
        if self.is_empty() {
            return None;
        }
        let mut whole = true;
        for (normal, start) in planes {
            let far = Vec3::select(normal.cmpge(Vec3::ZERO), self.high, self.low);
            if normal.dot(far) < *start {
                return None;
            }
            let near = self.low + self.high - far;
            whole &= normal.dot(near) >= *start;
        }
        Some(whole)
    }
}

#[derive(Clone, Copy, Debug)]
struct Knot {
    bounds: Bounds,
    /// The first of two neighbours in the list, or of the things in this leaf.
    first: u32,
    /// How many things are in it. Zero if it is no leaf.
    count: u32,
    above: u32,
}

/// Things with boxes, sorted by where they are.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    boxes: Vec<Bounds>,
    knots: Vec<Knot>,
    order: Vec<u32>,
    /// The leaf of each thing. Whatever came later is in none, and is looked at one by one.
    leaf: Vec<u32>,
    late: BTreeSet<u32>,
    /// Changes since the tree was built. They make it worse.
    changes: usize,
}

const LEAF: usize = 4;
const LATE: usize = 512;
const NOWHERE: u32 = u32::MAX;

impl Tree {
    pub fn new(boxes: Vec<Bounds>) -> Tree {
        let mut tree = Tree { boxes, ..Tree::default() };
        tree.build();
        tree
    }

    fn build(&mut self) {
        self.order = (0..self.boxes.len() as u32).filter(|n| !self.boxes[*n as usize].is_empty()).collect();
        self.leaf = vec![NOWHERE; self.boxes.len()];
        self.late.clear();
        self.knots.clear();
        self.changes = 0;
        if self.order.is_empty() {
            return;
        }
        let whole = self.around(0..self.order.len());
        self.knots.push(Knot { bounds: whole, first: 0, count: self.order.len() as u32, above: NOWHERE });
        let mut todo = vec![0u32];
        while let Some(at) = todo.pop() {
            let Knot { bounds, first, count, .. } = self.knots[at as usize];
            let range = first as usize..(first + count) as usize;
            if count as usize <= LEAF {
                for n in &self.order[range] {
                    self.leaf[*n as usize] = at;
                }
                continue;
            }
            let size = bounds.size();
            let axis = if size.x >= size.y && size.x >= size.z { 0 } else { 1 + usize::from(size.z > size.y) };
            let half = count as usize / 2;
            let boxes = &self.boxes;
            let middle = |n: &u32| boxes[*n as usize].low[axis] + boxes[*n as usize].high[axis];
            self.order[range.clone()].select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
            let next = self.knots.len() as u32;
            for part in [range.start..range.start + half, range.start + half..range.end] {
                let (first, count) = (part.start as u32, part.len() as u32);
                self.knots.push(Knot { bounds: self.around(part), first, count, above: at });
            }
            (self.knots[at as usize].first, self.knots[at as usize].count) = (next, 0);
            todo.extend([next, next + 1]);
        }
    }
    fn around(&self, range: std::ops::Range<usize>) -> Bounds {
        self.order[range].iter().fold(Bounds::NOTHING, |b, n| b.with(self.boxes[*n as usize]))
    }

    pub fn bounds(&self, thing: u32) -> Bounds {
        self.boxes.get(thing as usize).copied().unwrap_or(Bounds::NOTHING)
    }
    /// Around everything.
    pub fn whole(&self) -> Bounds {
        let all = self.knots.first().map_or(Bounds::NOTHING, |k| k.bounds);
        self.late.iter().fold(all, |b, n| b.with(self.bounds(*n)))
    }

    /// Something is somewhere else now, or new, or gone if there is nothing in its box.
    pub fn set(&mut self, thing: u32, bounds: Bounds) {
        let at = thing as usize;
        if at >= self.boxes.len() {
            self.boxes.resize(at + 1, Bounds::NOTHING);
            self.leaf.resize(at + 1, NOWHERE);
        }
        self.boxes[at] = bounds;
        let mut knot = self.leaf[at];
        if knot == NOWHERE {
            if bounds.is_empty() {
                self.late.remove(&thing);
            } else {
                self.late.insert(thing);
            }
            return;
        }
        self.changes += 1;
        while knot != NOWHERE {
            let Knot { first, count, above, bounds } = self.knots[knot as usize];
            let new = if count > 0 {
                self.around(first as usize..(first + count) as usize)
            } else {
                self.knots[first as usize].bounds.with(self.knots[first as usize + 1].bounds)
            };
            if new == bounds {
                break;
            }
            self.knots[knot as usize].bounds = new;
            knot = above;
        }
    }
    /// Sorts everything again if too much has changed. For moments when nobody waits.
    pub fn tidy(&mut self) {
        if self.late.len() > LATE || self.changes > 20_000 + self.boxes.len() * 4 {
            self.build();
        }
    }

    /// Asks for everything whose box a ray meets, the closest ones first. `look` says how far away a thing really is, and
    /// everything behind the closest one is left out.
    pub fn ray(&self, ray: Ray, mut look: impl FnMut(u32, f32) -> Option<f32>) -> Option<(u32, f32)> {
        let inverse = inverse(ray.way);
        let mut limit = f32::INFINITY;
        let mut best = None;
        let mut ask = |thing: u32, limit: &mut f32| {
            if self.bounds(thing).enter(ray.from, inverse, *limit).is_some()
                && let Some(distance) = look(thing, *limit)
                && distance < *limit
            {
                *limit = distance;
                best = Some((thing, distance));
            }
        };
        for &thing in &self.late {
            ask(thing, &mut limit);
        }
        let mut todo = Vec::with_capacity(64);
        if let Some(start) = self.knots.first().and_then(|k| k.bounds.enter(ray.from, inverse, limit)) {
            todo.push((0u32, start));
        }
        while let Some((at, start)) = todo.pop() {
            if start >= limit {
                continue;
            }
            let knot = &self.knots[at as usize];
            if knot.count > 0 {
                for &thing in &self.order[knot.first as usize..(knot.first + knot.count) as usize] {
                    ask(thing, &mut limit);
                }
                continue;
            }
            let [a, b] = [knot.first, knot.first + 1]
                .map(|n| self.knots[n as usize].bounds.enter(ray.from, inverse, limit).map(|start| (n, start)));
            match (a, b) {
                // The closer one is looked at first.
                (Some(a), Some(b)) => todo.extend(if a.1 <= b.1 { [b, a] } else { [a, b] }),
                (a, b) => todo.extend(a.or(b)),
            }
        }
        best
    }

    /// Everything between some planes: those that lie there completely, and those of which only a part may be there.
    pub fn between(&self, planes: &[(Vec3, f32)], mut found: impl FnMut(u32, bool)) {
        let mut ask = |thing: u32| {
            if let Some(whole) = self.bounds(thing).beside(planes) {
                found(thing, whole);
            }
        };
        self.late.iter().for_each(|n| ask(*n));
        let mut todo = if self.knots.is_empty() { Vec::new() } else { vec![0u32] };
        while let Some(at) = todo.pop() {
            let knot = &self.knots[at as usize];
            if knot.bounds.beside(planes).is_none() {
                continue;
            }
            if knot.count > 0 {
                self.order[knot.first as usize..(knot.first + knot.count) as usize].iter().for_each(|n| ask(*n));
            } else {
                todo.extend([knot.first, knot.first + 1]);
            }
        }
    }
}

/// What a mesh looks like to a ray: its triangles, sorted.
#[derive(Clone, Debug, Default)]
pub struct Form {
    corners: Vec<[Vec3; 3]>,
    tree: Tree,
}

impl Form {
    pub fn new(corners: Vec<[Vec3; 3]>) -> Form {
        let tree = Tree::new(corners.iter().map(|t| Bounds::of(*t)).collect());
        Form { corners, tree }
    }
    /// The finest level of a mesh.
    pub fn of(meshes: &[&assets::Mesh]) -> Form {
        let mut corners = Vec::new();
        for mesh in meshes {
            let grid = mesh.grid();
            let place = |n: &u16| {
                let [x, y, z] = mesh.places()[usize::from(*n)].at.map(f32::from);
                grid.origin + Vec3::new(x, y, z) * grid.step
            };
            let Some(level) = mesh.levels().first() else { continue };
            for range in [&level.solid, &level.thin] {
                let (three, _) = mesh.indices()[range.start as usize..range.end as usize].as_chunks::<3>();
                corners.extend(three.iter().map(|t| [place(&t[0]), place(&t[1]), place(&t[2])]));
            }
        }
        Form::new(corners)
    }
    pub fn bounds(&self) -> Bounds {
        self.tree.whole()
    }
    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.corners
    }
    /// Distance and direction of the surface that a ray meets first.
    fn ray(&self, ray: Ray, limit: f32) -> Option<(f32, Vec3)> {
        let (thing, distance) = self
            .tree
            .ray(ray, |n, nearest| meet(&self.corners[n as usize], ray).filter(|d| *d < nearest.min(limit)))?;
        let [a, b, c] = self.corners[thing as usize];
        Some((distance, (b - a).cross(c - a)))
    }
}

/// Where a ray goes through a triangle, from either side.
fn meet([a, b, c]: &[Vec3; 3], ray: Ray) -> Option<f32> {
    let (one, two) = (*b - *a, *c - *a);
    let p = ray.way.cross(two);
    let det = one.dot(p);
    if det == 0.0 {
        return None;
    }
    let s = ray.from - *a;
    let u = s.dot(p) / det;
    let q = s.cross(one);
    let v = ray.way.dot(q) / det;
    let distance = two.dot(q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0).then_some(distance)
}

/// A form at a place, turned and stretched.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub at: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Pose {
    pub fn bounds(&self, form: &Bounds) -> Bounds {
        // The box around a turned box.
        let axes = glam::Mat3::from_quat(self.rotation) * glam::Mat3::from_diagonal(self.scale);
        let centre = self.at + axes * form.centre();
        let half = form.size() / 2.0;
        let reach = axes.x_axis.abs() * half.x + axes.y_axis.abs() * half.y + axes.z_axis.abs() * half.z;
        Bounds { low: centre - reach, high: centre + reach }
    }
    pub fn point(&self, local: Vec3) -> Vec3 {
        self.at + self.rotation * (self.scale * local)
    }
    /// How far a ray goes until it meets the form, and which way the surface looks there: towards the eye.
    pub fn ray(&self, form: &Form, ray: Ray, limit: f32) -> Option<(f32, Vec3)> {
        let back = self.rotation.conjugate();
        let way = (back * ray.way) / self.scale;
        let stretch = way.length();
        let local = Ray { from: (back * (ray.from - self.at)) / self.scale, way: way / stretch };
        let (distance, normal) = form.ray(local, limit * stretch)?;
        let normal = (self.rotation * (normal / self.scale)).normalize_or(Vec3::Y);
        Some((distance / stretch, if normal.dot(ray.way) > 0.0 { -normal } else { normal }))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    struct Dice(u64);
    impl Dice {
        fn roll(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
        fn point(&mut self, reach: f32) -> Vec3 {
            (Vec3::new(self.roll(), self.roll(), self.roll()) * 2.0 - 1.0) * reach
        }
        fn thing(&mut self) -> Bounds {
            let (at, half) = (self.point(50.0), self.point(1.5).abs() + 0.01);
            Bounds { low: at - half, high: at + half }
        }
    }

    /// Whatever happens to the things, the tree finds the same as somebody who looks at all of them.
    #[test]
    fn a_tree_finds_what_a_list_finds() {
        let mut dice = Dice(3);
        let mut list: Vec<Bounds> = (0..3000).map(|_| dice.thing()).collect();
        let mut tree = Tree::new(list.clone());
        let (mut hits, mut inside) = (0, 0);
        for round in 0..400 {
            for _ in 0..20 {
                let n = (dice.roll() * list.len() as f32) as usize;
                let new = if dice.roll() < 0.2 { Bounds::NOTHING } else { dice.thing() };
                list[n] = new;
                tree.set(n as u32, new);
            }
            if round % 3 == 0 {
                list.push(dice.thing());
                tree.set(list.len() as u32 - 1, list[list.len() - 1]);
            }
            if round % 100 == 99 {
                tree.build();
            }
            let from = dice.point(80.0);
            let ray = Ray { from, way: (dice.point(30.0) - from).normalize() };
            let inverse = inverse(ray.way);
            let enter = |b: &Bounds| b.enter(ray.from, inverse, f32::INFINITY);
            let slow = list.iter().filter_map(enter).min_by(f32::total_cmp);
            let fast = tree.ray(ray, |n, _| enter(&list[n as usize])).map(|(_, d)| d);
            assert_eq!(fast, slow, "round {round}");
            hits += usize::from(slow.is_some());

            let planes: Vec<(Vec3, f32)> =
                (0..4).map(|_| (dice.point(1.0).normalize(), dice.roll() * 30.0 - 25.0)).collect();
            let mut fast = Vec::new();
            tree.between(&planes, |n, whole| fast.push((n, whole)));
            fast.sort_unstable();
            let slow: Vec<(u32, bool)> =
                list.iter().enumerate().filter_map(|(n, b)| Some((n as u32, b.beside(&planes)?))).collect();
            assert_eq!(fast, slow, "round {round}");
            inside += slow.iter().filter(|(_, whole)| *whole).count();
        }
        assert!(hits > 100 && inside > 1000, "{hits} hits and {inside} inside");
    }

    #[test]
    fn a_ray_meets_the_surface_of_a_turned_and_stretched_form() {
        let ball = Form::of(&[&assets::shapes::ball().pack().unwrap()]);
        assert!((ball.bounds().size() - Vec3::ONE).abs().max_element() < 0.02);
        let pose = Pose {
            at: Vec3::new(4.0, 1.0, -3.0),
            rotation: Quat::from_rotation_z(0.5),
            scale: Vec3::new(6.0, 2.0, 2.0),
        };
        // Straight at the thin side: a metre away from the middle, whatever the turn.
        let ray = Ray { from: Vec3::new(4.0, 1.0, 20.0), way: Vec3::NEG_Z };
        let (distance, normal) = pose.ray(&ball, ray, f32::INFINITY).unwrap();
        assert!((distance - 22.0).abs() < 0.03, "{distance}");
        assert!(normal.dot(Vec3::Z) > 0.95, "{normal}");
        // Along the long axis it is three metres, and next to it there is nothing, although the box is larger.
        let long = pose.rotation * Vec3::X;
        let (distance, _) = pose.ray(&ball, Ray { from: pose.at - long * 10.0, way: long }, f32::INFINITY).unwrap();
        assert!((distance - 7.0).abs() < 0.05, "{distance}");
        let corner = pose.bounds(&ball.bounds()).high - Vec3::splat(0.05);
        assert!(pose.ray(&ball, Ray { from: corner + Vec3::Z * 9.0, way: Vec3::NEG_Z }, f32::INFINITY).is_none());
        // Something in front of it hides it.
        assert!(pose.ray(&ball, ray, 21.0).is_none());
        let around = pose.bounds(&ball.bounds());
        for triangle in ball.triangles() {
            for corner in triangle {
                let p = pose.point(*corner);
                assert!(p.cmpge(around.low - 1e-3).all() && p.cmple(around.high + 1e-3).all());
            }
        }
    }
}
