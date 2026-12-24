//! The scene as somebody sees it while they build it. It holds the same things as a level that the engine gets, made by
//! the same code, but it knows who they belong to and takes over only what somebody changed.

use crate::camera::Ray;
use crate::pick::{Bounds, Form, Pose, Tree};
use asset_cache::Model;
use assets::{Srgb, shapes};
use authoring::{Change, Editor, Environment, Frame, Id, Record, Result, Shape, surroundings, world};
use level_format::{self as level, Level};
use renderer::{Marked, ObjectId, Outline, Scene};
use scenes::authored::{self, Authored};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Something that can be chosen: an object, or one part of an instance that came from its template.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Target {
    pub object: Id,
    pub part: Option<Id>,
}

impl Target {
    pub fn object(object: Id) -> Target {
        Target { object, part: None }
    }
    /// The record that says what it is.
    pub fn source(self) -> Id {
        self.part.unwrap_or(self.object)
    }
}

/// What has been different since somebody looked for the last time.
#[derive(Clone, Debug, Default)]
pub struct Touched {
    pub objects: BTreeSet<Id>,
    /// Scenes and templates in which something is different.
    pub inside: BTreeSet<Id>,
    pub paints: BTreeSet<Id>,
    pub assets: BTreeSet<Id>,
    /// Scenes and templates themselves.
    pub heads: BTreeSet<Id>,
    /// Something came, went, has another name or another parent. So lists look different.
    pub lists: bool,
}

impl Touched {
    pub fn note(&mut self, change: &Change) {
        for (&id, pair) in &change.records {
            for record in pair.iter().flatten() {
                match record {
                    Record::Object(node) => {
                        self.objects.insert(id);
                        self.inside.insert(node.scene);
                    }
                    Record::Material { .. } => drop(self.paints.insert(id)),
                    Record::Asset { .. } => drop(self.assets.insert(id)),
                    Record::Scene { .. } | Record::Prefab { .. } => drop(self.heads.insert(id)),
                }
            }
            self.lists |= match pair {
                [Some(Record::Object(a)), Some(Record::Object(b))] => {
                    a.name != b.name
                        || (a.parent, a.scene, a.prefab) != (b.parent, b.scene, b.prefab)
                        || !a.overrides.keys().eq(b.overrides.keys())
                }
                [Some(a), Some(b)] => a.name() != b.name(),
                _ => true,
            };
        }
    }
    pub fn is_nothing(&self) -> bool {
        self.objects.is_empty() && self.paints.is_empty() && self.assets.is_empty() && self.heads.is_empty()
    }
}

/// What kind of form something has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Simple(level::Form),
    Model(Id),
}

/// One thing that can be seen.
#[derive(Clone, Debug)]
pub struct Piece {
    pub target: Target,
    pub kind: Kind,
    pub pose: Pose,
    objects: Vec<ObjectId>,
}

/// Everything that one object of the scene has put there.
struct Thing {
    frame: Frame,
    pieces: Vec<u32>,
}

/// What a ray has met.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub target: Target,
    pub distance: f32,
    pub point: glam::Vec3,
    pub normal: glam::Vec3,
}

/// Instead of a model that cannot be shown.
const MISSING: Srgb = Srgb([0xD8, 0x5C, 0x86]);

#[derive(Default)]
pub struct Stage {
    world: Authored,
    /// The scene, or the template that somebody works on.
    of: Option<Id>,
    things: HashMap<Id, Thing>,
    pieces: Vec<Option<Piece>>,
    free: Vec<u32>,
    tree: Tree,
    forms: BTreeMap<Kind, Arc<Form>>,
    paints: HashSet<Id>,
    /// Which objects are instances of a template.
    instances: HashMap<Id, BTreeSet<Id>>,
    lamps: BTreeMap<Target, level::Lamp>,
    cameras: BTreeMap<Target, level::Camera>,
    /// Counts what the picture depends on.
    version: u64,
    /// Nobody sees these and what lies below them.
    hidden: BTreeSet<Id>,
    sky: Environment,
    /// Models and images that cannot be shown, and why.
    pub troubles: BTreeMap<Id, String>,
}

impl Stage {
    /// Shows a scene, or a template under some sky.
    pub fn new(editor: &Editor, of: Id, hidden: BTreeSet<Id>, sky: Environment) -> Result<Stage> {
        let mut stage = Stage { of: Some(of), hidden, sky, ..Stage::default() };
        let mut boxes = Vec::new();
        let hidden = stage.hidden.contains(&of);
        stage.place_below(editor, of, Frame::from_transform(Default::default()), hidden, &mut Some(&mut boxes))?;
        stage.tree = Tree::new(boxes);
        stage.light(editor)?;
        Ok(stage)
    }

    pub fn of(&self) -> Option<Id> {
        self.of
    }
    pub fn scene(&mut self) -> &mut Scene {
        &mut self.world.scene
    }
    /// Another number whenever a picture of it would be different.
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn hidden(&self) -> &BTreeSet<Id> {
        &self.hidden
    }
    pub fn lamps(&self) -> &BTreeMap<Target, level::Lamp> {
        &self.lamps
    }
    pub fn cameras(&self) -> &BTreeMap<Target, level::Camera> {
        &self.cameras
    }
    pub fn pieces(&self) -> impl Iterator<Item = &Piece> {
        self.pieces.iter().flatten()
    }
    /// Where an object of the scene is.
    pub fn frame(&self, id: Id) -> Option<Frame> {
        self.things.get(&id).map(|t| t.frame)
    }
    pub fn form(&self, kind: Kind) -> Option<&Arc<Form>> {
        self.forms.get(&kind)
    }
    /// Around everything.
    pub fn whole(&self) -> Bounds {
        self.tree.whole()
    }
    pub fn is_empty(&self) -> bool {
        self.things.is_empty()
    }

    fn light(&mut self, editor: &Editor) -> Result<()> {
        if let Some(Record::Scene { environment, .. }) = self.of.and_then(|id| editor.project().records.get(&id)) {
            self.sky = environment.clone();
        }
        let level = Level { lamps: self.lamps.values().copied().collect(), ..surroundings(&self.sky) };
        self.world.surroundings(&level).map_err(|e| e.to_string())
    }

    /// Loads a model or an image, or notes why that is impossible and takes a plain block instead.
    fn load(&mut self, editor: &Editor, id: Id) -> Result<()> {
        let read = editor.asset(id).and_then(|bytes| Model::read(&bytes));
        let model = match read {
            Ok(model) => {
                self.troubles.remove(&id);
                model
            }
            Err(why) => {
                self.troubles.insert(id, why);
                let image =
                    matches!(editor.project().records.get(&id), Some(Record::Asset { asset, .. }) if asset.width > 0);
                if image {
                    // Whatever is painted with it keeps its plain colour.
                    return Ok(());
                }
                let block = shapes::block().pack().map_err(|e| e.0)?;
                Model {
                    meshes: vec![(block, vec![0])],
                    materials: vec![assets::Material::plain(MISSING, 0.9)],
                    textures: Vec::new(),
                }
            }
        };
        if !model.meshes.is_empty() {
            let meshes: Vec<&assets::Mesh> = model.meshes.iter().map(|(mesh, _)| mesh).collect();
            self.forms.insert(Kind::Model(id), Arc::new(Form::of(&meshes)));
        }
        self.world.asset(id.0, model).map_err(|e| e.to_string())
    }

    fn paint(&mut self, editor: &Editor, id: Id) -> Result<()> {
        let mut paint = editor.paint(id)?;
        if paint.texture != 0 {
            if !self.world.has_asset(paint.texture) {
                self.load(editor, Id(paint.texture))?;
            }
            if !self.world.has_asset(paint.texture) {
                paint.texture = 0;
            }
        }
        self.paints.insert(id);
        self.world.paint(&paint).map_err(|e| e.to_string())
    }

    /// Puts an object and everything of its template at its place. With `boxes`, nobody has asked the tree yet.
    fn place(
        &mut self,
        editor: &Editor,
        id: Id,
        frame: Frame,
        hidden: bool,
        boxes: &mut Option<&mut Vec<Bounds>>,
    ) -> Result<()> {
        let mut thing = match self.things.remove(&id) {
            Some(thing) => Thing { frame, ..thing },
            None => Thing { frame, pieces: Vec::new() },
        };
        let first = boxes.is_some();
        let mut used = 0;
        forget(&mut self.lamps, id);
        forget(&mut self.cameras, id);
        if let Ok(node) = authoring::node(editor.project(), id)
            && let Some(template) = node.prefab
        {
            self.instances.entry(template).or_default().insert(id);
        }
        let result = editor.placed(id, frame, &mut |placed| {
            if hidden {
                return Ok(());
            }
            let target = Target { object: id, part: placed.instance.map(|_| placed.object) };
            if let Some(lamp) = placed.lamp() {
                self.lamps.insert(target, lamp);
            }
            if let Some(camera) = placed.camera() {
                self.cameras.insert(target, camera);
            }
            let Some(draw) = placed.draw()? else { return Ok(()) };
            let kind = if draw.mesh == 0 { Kind::Simple(draw.form) } else { Kind::Model(Id(draw.mesh)) };
            match kind {
                _ if self.forms.contains_key(&kind) => {}
                Kind::Model(id) => self.load(editor, id)?,
                Kind::Simple(form) => {
                    let mesh = authored::shape(form).pack().map_err(|e| e.0)?;
                    self.forms.insert(kind, Arc::new(Form::of(&[&mesh])));
                }
            }
            if draw.material != 0 && !self.paints.contains(&Id(draw.material)) {
                self.paint(editor, Id(draw.material))?;
            }
            let pose = pose_of(&draw);
            let place = match thing.pieces.get(used) {
                Some(place) => *place,
                None => {
                    let place = self.free.pop().unwrap_or(self.pieces.len() as u32);
                    if place as usize == self.pieces.len() {
                        self.pieces.push(None);
                    }
                    thing.pieces.push(place);
                    place
                }
            };
            used += 1;
            let mut objects = self.pieces[place as usize].take().map_or_else(Vec::new, |old| old.objects);
            self.world.put(&draw, !first, &mut objects).map_err(|e| e.to_string())?;
            let around = self.forms.get(&kind).map_or(Bounds::NOTHING, |form| pose.bounds(&form.bounds()));
            match boxes {
                Some(boxes) => boxes.push(around),
                None => self.tree.set(place, around),
            }
            self.pieces[place as usize] = Some(Piece { target, kind, pose, objects });
            Ok(())
        });
        for place in thing.pieces.split_off(used) {
            self.clear(place);
        }
        self.things.insert(id, thing);
        result
    }

    fn clear(&mut self, place: u32) {
        if let Some(mut piece) = self.pieces[place as usize].take() {
            // Only fails for things that are not there, which is what we want.
            let _ = self.world.take(&mut piece.objects);
        }
        self.tree.set(place, Bounds::NOTHING);
        self.free.push(place);
    }

    fn place_below(
        &mut self,
        editor: &Editor,
        above: Id,
        frame: Frame,
        hidden: bool,
        boxes: &mut Option<&mut Vec<Bounds>>,
    ) -> Result<()> {
        for &id in editor.children(above) {
            let node = authoring::node(editor.project(), id)?;
            let frame = frame.child(Frame::from_transform(node.transform));
            let hidden = hidden || self.hidden.contains(&id);
            self.place(editor, id, frame, hidden, boxes)?;
            self.place_below(editor, id, frame, hidden, boxes)?;
        }
        Ok(())
    }

    fn remove(&mut self, id: Id) {
        if let Some(thing) = self.things.remove(&id) {
            thing.pieces.into_iter().for_each(|place| self.clear(place));
        }
        forget(&mut self.lamps, id);
        forget(&mut self.cameras, id);
        for all in self.instances.values_mut() {
            all.remove(&id);
        }
    }

    fn is_hidden(&self, editor: &Editor, id: Id) -> bool {
        let mut next = Some(id);
        while let Some(at) = next {
            if self.hidden.contains(&at) {
                return true;
            }
            next = authoring::node(editor.project(), at).ok().and_then(|n| n.parent);
        }
        false
    }

    /// Shows or hides something for whoever is building. The game does not notice.
    pub fn hide(&mut self, editor: &Editor, id: Id, hide: bool) -> Result<()> {
        self.version += 1;
        if hide {
            self.hidden.insert(id);
        } else {
            self.hidden.remove(&id);
        }
        let hidden = self.is_hidden(editor, id);
        if let Some(frame) = self.frame(id) {
            self.place(editor, id, frame, hidden, &mut None)?;
            self.place_below(editor, id, frame, hidden, &mut None)?;
            self.light(editor)?;
        }
        Ok(())
    }

    /// Takes over what is different in the project now.
    pub fn refresh(&mut self, editor: &Editor, touched: &Touched) -> Result<()> {
        let Some(of) = self.of else { return Ok(()) };
        self.version += 1;
        let lamps = self.lamps.clone();
        let mut again: BTreeSet<Id> = BTreeSet::new();
        for &id in &touched.assets {
            if !self.world.has_asset(id.0) && !self.troubles.contains_key(&id) {
                continue;
            }
            if editor.project().records.contains_key(&id) {
                self.load(editor, id)?;
            }
            again.extend(self.pieces().filter(|p| p.kind == Kind::Model(id)).map(|p| p.target.object));
            for paint in self.paints.clone() {
                if editor.paint(paint).is_ok_and(|p| p.texture == id.0) {
                    self.paint(editor, paint)?;
                }
            }
        }
        for &id in &touched.paints {
            if self.paints.contains(&id) && editor.project().records.contains_key(&id) {
                self.paint(editor, id)?;
            }
        }
        if touched.inside.contains(&of) {
            for &id in &touched.objects {
                match authoring::node(editor.project(), id) {
                    Ok(node) if node.scene == of => {
                        again.remove(&id);
                        let frame = world(editor.project(), id)?;
                        let old = self.frame(id);
                        let hidden = self.is_hidden(editor, id);
                        if let Some(old) = self.instance_of(id)
                            && node.prefab != Some(old)
                        {
                            self.instances.entry(old).or_default().remove(&id);
                        }
                        self.place(editor, id, frame, hidden, &mut None)?;
                        let same = old.is_some_and(|old| {
                            (old.position, old.rotation, old.scale) == (frame.position, frame.rotation, frame.scale)
                        });
                        if !same {
                            self.place_below(editor, id, frame, hidden, &mut None)?;
                        }
                    }
                    _ => {
                        self.remove(id);
                        again.remove(&id);
                    }
                }
            }
        }
        for template in &touched.inside {
            again.extend(self.instances.get(template).into_iter().flatten());
        }
        for id in again {
            if let Some(frame) = self.frame(id) {
                let hidden = self.is_hidden(editor, id);
                self.place(editor, id, frame, hidden, &mut None)?;
            }
        }
        if lamps != self.lamps || touched.heads.contains(&of) {
            self.light(editor)?;
        }
        Ok(())
    }

    fn instance_of(&self, id: Id) -> Option<Id> {
        self.instances.iter().find(|(_, all)| all.contains(&id)).map(|(template, _)| *template)
    }

    /// How many instances of a template are here.
    pub fn count_of(&self, template: Id) -> usize {
        self.instances.get(&template).map_or(0, BTreeSet::len)
    }

    /// Everything that belongs to a target: its own pieces, and those of whatever lies below it.
    pub fn each_piece(&self, editor: &Editor, target: Target, with: &mut impl FnMut(&Piece)) {
        let own = self.things.get(&target.object).into_iter().flat_map(|t| &t.pieces);
        let own = own.filter_map(|n| self.pieces[*n as usize].as_ref());
        if let Some(part) = target.part {
            let below = |id: Option<Id>| {
                let mut next = id;
                while let Some(at) = next {
                    if at == part {
                        return true;
                    }
                    next = authoring::node(editor.project(), at).ok().and_then(|n| n.parent);
                }
                false
            };
            own.filter(|piece| below(piece.target.part)).for_each(with);
            return;
        }
        own.for_each(&mut *with);
        for &id in editor.children(target.object) {
            self.each_piece(editor, Target::object(id), with);
        }
    }

    /// The box around a target. For something that nobody can see, it is only its place.
    pub fn bounds(&self, editor: &Editor, target: Target) -> Bounds {
        let mut all = Bounds::NOTHING;
        self.each_piece(editor, target, &mut |piece| {
            if let Some(form) = self.forms.get(&piece.kind) {
                all = all.with(piece.pose.bounds(&form.bounds()));
            }
        });
        if all.is_empty()
            && let Some(frame) = self.target_frame(editor, target)
        {
            return Bounds::of([frame.position]);
        }
        all
    }

    /// Where a target is, also for a part of an instance.
    pub fn target_frame(&self, editor: &Editor, target: Target) -> Option<Frame> {
        let frame = self.frame(target.object)?;
        let Some(part) = target.part else { return Some(frame) };
        let mut found = None;
        let _ = editor.placed(target.object, frame, &mut |placed| {
            if placed.instance.is_some() && placed.object == part {
                found = Some(placed.frame);
            }
            Ok(())
        });
        found
    }

    /// Draws outlines around what is chosen and around what the pointer is on.
    pub fn mark(&mut self, editor: &Editor, chosen: &[Target], pointed: Option<Target>, looks: [Outline; 2]) {
        self.version += 1;
        let mut marked = std::mem::take(&mut self.world.scene.guides.marked);
        marked.clear();
        for (targets, chosen) in [(chosen, true), (pointed.as_slice(), false)] {
            for &target in targets {
                self.each_piece(editor, target, &mut |piece| {
                    let Pose { at, rotation, scale } = piece.pose;
                    if let Some(position) = renderer::Position::near(at) {
                        let placement = renderer::Placement { position, rotation, scale };
                        marked.extend(piece.objects.iter().map(|&object| Marked { object, placement, chosen }));
                    }
                });
            }
        }
        let guides = &mut self.world.scene.guides;
        (guides.chosen, guides.pointed) = (looks[0], looks[1]);
        guides.marked = marked;
    }

    pub fn set_grid(&mut self, grid: Option<renderer::Grid>) {
        self.world.scene.guides.grid = grid;
        self.version += 1;
    }

    /// The first thing that a ray meets, without those that somebody does not want.
    pub fn ray(&self, ray: Ray, wanted: impl Fn(Target) -> bool) -> Option<Hit> {
        let mut normal = glam::Vec3::Y;
        let (place, distance) = self.tree.ray(ray, |n, limit| {
            let piece = self.pieces.get(n as usize)?.as_ref().filter(|p| wanted(p.target))?;
            let (distance, up) = piece.pose.ray(self.forms.get(&piece.kind)?, ray, limit)?;
            normal = up;
            Some(distance)
        })?;
        let target = self.pieces[place as usize].as_ref()?.target;
        Some(Hit { target, distance, point: ray.at(distance), normal })
    }

    /// Everything between some planes. `whole` leaves out what is only partly there.
    pub fn between(&self, planes: &[(glam::Vec3, f32)], whole: bool) -> BTreeSet<Id> {
        // An object with several pieces is inside if all of them are.
        let (mut inside, mut outside) = (BTreeSet::new(), BTreeSet::new());
        let mut seen: HashMap<Id, usize> = HashMap::new();
        self.tree.between(planes, |n, _| {
            let Some(piece) = self.pieces.get(n as usize).and_then(Option::as_ref) else { return };
            let Some(form) = self.forms.get(&piece.kind) else { return };
            // The box around a turned box is larger than what is in it.
            let corners = form.bounds().corners().map(|c| piece.pose.point(c));
            let within = |c: &glam::Vec3| planes.iter().all(|(normal, start)| normal.dot(*c) >= *start);
            let all = corners.iter().all(within);
            let some = all || planes.iter().all(|(normal, start)| corners.iter().any(|c| normal.dot(*c) >= *start));
            *seen.entry(piece.target.object).or_default() += 1;
            if if whole { all } else { some } {
                inside.insert(piece.target.object);
            } else {
                outside.insert(piece.target.object);
            }
        });
        if whole {
            inside.retain(|id| {
                !outside.contains(id) && self.things.get(id).is_some_and(|t| seen.get(id) == Some(&t.pieces.len()))
            });
        }
        inside
    }

    /// For moments when nobody waits.
    pub fn tidy(&mut self) {
        self.tree.tidy();
    }
}

fn pose_of(draw: &level::Draw) -> Pose {
    let level::Pose { at, rotation, scale } = draw.pose;
    Pose { at: at.into(), rotation: glam::Quat::from_array(rotation), scale: scale.into() }
}

/// Forgets everything of an object and its parts.
fn forget<T>(all: &mut BTreeMap<Target, T>, object: Id) {
    let own = all.range(Target::object(object)..).take_while(|(t, _)| t.object == object);
    let own: Vec<Target> = own.map(|(t, _)| *t).collect();
    for target in own {
        all.remove(&target);
    }
}

/// The sign for a simple form.
pub fn shape_icon(shape: Shape) -> crate::look::Icon {
    use crate::look::Icon;
    match shape {
        Shape::Block => Icon::Block,
        Shape::Wedge => Icon::Wedge,
        Shape::Ball => Icon::Ball,
        Shape::Cylinder => Icon::Cylinder,
        Shape::Capsule => Icon::Capsule,
        Shape::Cone => Icon::Cone,
        Shape::Plane => Icon::Plane,
    }
}
